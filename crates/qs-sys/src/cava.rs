//! Real-time WASAPI Loopback audio capture (`IAudioClient` + `AUDCLNT_STREAMFLAGS_LOOPBACK`)
//! with pure-Rust Cooley-Tukey Radix-2 FFT, Hanning window, 32 log-spaced bands (`50Hz..10kHz`),
//! Monstercat smoothing, noise reduction, and silence detection.

use crate::util::ComGuard;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_core::GUID;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
    eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};

pub const CAVA_BARS: usize = 32;
pub const FFT_SIZE: usize = 2048;

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CavaSnapshot {
    pub values: [f32; CAVA_BARS],
    pub is_silent: bool,
    pub sample_rate: u32,
}

impl Default for CavaSnapshot {
    fn default() -> Self {
        Self {
            values: [0.0; CAVA_BARS],
            is_silent: true,
            sample_rate: 48_000,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CavaConfig {
    pub min_freq_hz: f32,
    pub max_freq_hz: f32,
    pub monstercat: bool,
    pub noise_reduction: f32,
    pub silence_threshold: f32,
    pub silence_hold_ms: u64,
}

impl Default for CavaConfig {
    fn default() -> Self {
        Self {
            min_freq_hz: 50.0,
            max_freq_hz: 10_000.0,
            monstercat: true,
            noise_reduction: 0.77,
            silence_threshold: 1e-4,
            silence_hold_ms: 450,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

impl Complex {
    #[inline]
    pub const fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    #[inline]
    pub fn mag(self) -> f32 {
        (self.re * self.re + self.im * self.im).sqrt()
    }
}

/// Computes a Hanning window of length `n`.
pub fn hanning_window(n: usize) -> Vec<f32> {
    if n <= 1 {
        return vec![1.0; n];
    }
    let denom = (n - 1) as f32;
    (0..n)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / denom).cos()))
        .collect()
}

/// Pure-Rust in-place iterative Cooley-Tukey Radix-2 FFT.
/// `buf.len()` MUST be a power of two.
pub fn fft_radix2(buf: &mut [Complex]) {
    let n = buf.len();
    if n <= 1 || !n.is_power_of_two() {
        return;
    }

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    // Butterfly stages
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle_step = -2.0 * PI / (len as f32);
        let wlen = Complex::new(angle_step.cos(), angle_step.sin());
        for start in (0..n).step_by(len) {
            let mut w = Complex::new(1.0, 0.0);
            for k in 0..half {
                let u = buf[start + k];
                let v_raw = buf[start + k + half];
                let v = Complex::new(
                    v_raw.re * w.re - v_raw.im * w.im,
                    v_raw.re * w.im + v_raw.im * w.re,
                );
                buf[start + k] = Complex::new(u.re + v.re, u.im + v.im);
                buf[start + k + half] = Complex::new(u.re - v.re, u.im - v.im);
                w = Complex::new(
                    w.re * wlen.re - w.im * wlen.im,
                    w.re * wlen.im + w.im * wlen.re,
                );
            }
        }
        len <<= 1;
    }
}

/// Pure-Rust DSP processor turning PCM mono frames into 32 CAVA-style smoothed bars.
pub struct CavaProcessor {
    config: CavaConfig,
    window: Vec<f32>,
    ring: Vec<f32>,
    ring_pos: usize,
    fft_buf: Vec<Complex>,
    prev_bars: [f32; CAVA_BARS],
    peak_hold: [f32; CAVA_BARS],
    fall_vel: [f32; CAVA_BARS],
    agc_gain: f32,
    sample_rate: u32,
    last_sound: Instant,
    has_seen_sound: bool,
}

impl CavaProcessor {
    pub fn new(config: CavaConfig, sample_rate: u32) -> Self {
        Self {
            config,
            window: hanning_window(FFT_SIZE),
            ring: vec![0.0; FFT_SIZE],
            ring_pos: 0,
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            prev_bars: [0.0; CAVA_BARS],
            peak_hold: [0.0; CAVA_BARS],
            fall_vel: [0.0; CAVA_BARS],
            agc_gain: 1.0,
            sample_rate: sample_rate.max(8_000),
            last_sound: Instant::now(),
            has_seen_sound: false,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        if sample_rate >= 8_000 {
            self.sample_rate = sample_rate;
        }
    }

    /// Pushes mono PCM samples into the ring buffer and runs FFT + band extraction + smoothing.
    pub fn process_samples(&mut self, samples: &[f32]) -> CavaSnapshot {
        if samples.is_empty() {
            return self.tick_silence(0.016);
        }

        let mut max_abs = 0.0f32;
        for &s in samples {
            let clean = if s.is_finite() { s } else { 0.0 };
            max_abs = max_abs.max(clean.abs());
            self.ring[self.ring_pos] = clean;
            self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;
        }

        if max_abs > self.config.silence_threshold {
            self.last_sound = Instant::now();
            self.has_seen_sound = true;
        }

        // Fill FFT buffer in chronological order with Hanning window
        for i in 0..FFT_SIZE {
            let idx = (self.ring_pos + i) % FFT_SIZE;
            self.fft_buf[i] = Complex::new(self.ring[idx] * self.window[i], 0.0);
        }
        fft_radix2(&mut self.fft_buf);

        let raw_bands = self.extract_log_bands();
        self.apply_smoothing(raw_bands, max_abs <= self.config.silence_threshold)
    }

    /// Advances smooth decay when no audio packets are arriving from WASAPI loopback.
    pub fn tick_silence(&mut self, dt_secs: f32) -> CavaSnapshot {
        let decay = (dt_secs * 7.5).clamp(0.02, 0.5);
        for i in 0..CAVA_BARS {
            self.prev_bars[i] = (self.prev_bars[i] * (1.0 - decay) - 0.004).max(0.0);
            self.peak_hold[i] = self.prev_bars[i];
            self.fall_vel[i] = 0.0;
        }
        let is_silent = !self.has_seen_sound
            || self.last_sound.elapsed() >= Duration::from_millis(self.config.silence_hold_ms);
        CavaSnapshot {
            values: self.prev_bars,
            is_silent,
            sample_rate: self.sample_rate,
        }
    }

    fn extract_log_bands(&self) -> [f32; CAVA_BARS] {
        let mut bands = [0.0f32; CAVA_BARS];
        let half = FFT_SIZE / 2;
        let hz_per_bin = self.sample_rate as f32 / FFT_SIZE as f32;
        let f_min = self.config.min_freq_hz.max(20.0);
        let f_max = self
            .config
            .max_freq_hz
            .min((self.sample_rate as f32) * 0.48)
            .max(f_min + 100.0);
        let ratio = f_max / f_min;
        let norm_scale = 2.0 / (FFT_SIZE as f32 * 0.5);

        for b in 0..CAVA_BARS {
            let f0 = f_min * ratio.powf(b as f32 / CAVA_BARS as f32);
            let f1 = f_min * ratio.powf((b + 1) as f32 / CAVA_BARS as f32);
            let bin0 = ((f0 / hz_per_bin).floor() as usize).clamp(1, half - 1);
            let bin1 = ((f1 / hz_per_bin).ceil() as usize).clamp(bin0, half - 1);

            let mut sum_sq = 0.0f32;
            let mut count = 0usize;
            for k in bin0..=bin1 {
                let mag = self.fft_buf[k].mag() * norm_scale;
                sum_sq += mag * mag;
                count += 1;
            }
            let rms = if count > 0 {
                (sum_sq / count as f32).sqrt()
            } else {
                0.0
            };
            // Perceptual high-frequency tilt compensation so treble bars remain lively
            let tilt = 1.0 + (b as f32 / CAVA_BARS as f32) * 1.6;
            bands[b] = (rms * tilt * 3.5).max(0.0);
        }
        bands
    }

    fn apply_smoothing(&mut self, mut bars: [f32; CAVA_BARS], frame_quiet: bool) -> CavaSnapshot {
        // Automatic sensitivity gain (prevents clipping while lifting quiet mixes)
        let frame_max = bars.iter().copied().fold(0.0f32, f32::max);
        if frame_max > 1.0 {
            self.agc_gain = (self.agc_gain * 0.92).max(0.25 / frame_max.max(0.25));
        } else if frame_max > 0.01 && frame_max * self.agc_gain < 0.75 {
            self.agc_gain = (self.agc_gain * 1.015).min(4.0);
        }
        for v in &mut bars {
            *v = (*v * self.agc_gain).clamp(0.0, 1.0);
        }

        // Monstercat spatial smoothing across neighbors
        if self.config.monstercat {
            let k = 1.5f32;
            for i in 1..CAVA_BARS {
                bars[i] = bars[i].max(bars[i - 1] / k);
            }
            for i in (0..CAVA_BARS - 1).rev() {
                bars[i] = bars[i].max(bars[i + 1] / k);
            }
        }

        // Integral + gravity noise-reduction temporal smoothing
        let nr = self.config.noise_reduction.clamp(0.0, 0.98);
        let integral = 1.0 - nr * 0.75;
        for i in 0..CAVA_BARS {
            let mut val = bars[i];
            if val < self.prev_bars[i] {
                self.fall_vel[i] += 0.018 * (1.0 - nr * 0.5);
                val = (self.prev_bars[i] - self.fall_vel[i]).max(val);
            } else {
                self.fall_vel[i] = 0.0;
                val = self.prev_bars[i] + (val - self.prev_bars[i]) * integral.max(0.35);
            }
            val = val.clamp(0.0, 1.0);
            if val < 0.004 {
                val = 0.0;
            }
            self.prev_bars[i] = val;
            self.peak_hold[i] = self.peak_hold[i].max(val);
        }

        let is_silent = frame_quiet
            && (!self.has_seen_sound
                || self.last_sound.elapsed() >= Duration::from_millis(self.config.silence_hold_ms));

        CavaSnapshot {
            values: self.prev_bars,
            is_silent,
            sample_rate: self.sample_rate,
        }
    }
}

/// Real-time background WASAPI loopback visualizer engine.
pub struct CavaEngine {
    snapshot: Arc<Mutex<CavaSnapshot>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl CavaEngine {
    pub fn start(config: CavaConfig) -> Self {
        let snapshot = Arc::new(Mutex::new(CavaSnapshot::default()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let snap_clone = Arc::clone(&snapshot);
        let stop_clone = Arc::clone(&stop_flag);

        let worker = std::thread::Builder::new()
            .name("qs-cava-wasapi".into())
            .spawn(move || {
                run_wasapi_loop(config, snap_clone, stop_clone);
            })
            .ok();

        Self {
            snapshot,
            stop_flag,
            worker,
        }
    }

    pub fn snapshot(&self) -> CavaSnapshot {
        self.snapshot
            .lock()
            .map(|g| *g)
            .unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CavaEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone, Copy)]
enum SampleFmt {
    F32,
    I16,
    I32,
}

#[repr(C, packed)]
struct WaveFormatExtensibleRaw {
    format: WAVEFORMATEX,
    valid_bits_per_sample: u16,
    channel_mask: u32,
    sub_format: GUID,
}

fn detect_sample_format(wf_ptr: *const WAVEFORMATEX) -> Option<(u32, u16, SampleFmt)> {
    if wf_ptr.is_null() {
        return None;
    }
    unsafe {
        let wf = std::ptr::read_unaligned(wf_ptr);
        let sample_rate = wf.nSamplesPerSec;
        let channels = wf.nChannels.max(1);
        let bits = wf.wBitsPerSample;
        let tag = wf.wFormatTag;

        let fmt = if tag == WAVE_FORMAT_IEEE_FLOAT && bits == 32 {
            SampleFmt::F32
        } else if tag == WAVE_FORMAT_PCM && bits == 16 {
            SampleFmt::I16
        } else if tag == WAVE_FORMAT_PCM && bits == 32 {
            SampleFmt::I32
        } else if tag == WAVE_FORMAT_EXTENSIBLE {
            let ext = std::ptr::read_unaligned(wf_ptr as *const WaveFormatExtensibleRaw);
            let sub = ext.sub_format;
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
                SampleFmt::F32
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
                SampleFmt::I16
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 {
                SampleFmt::I32
            } else {
                return None;
            }
        } else {
            return None;
        };
        Some((sample_rate, channels, fmt))
    }
}

fn decode_to_mono(
    data: *const u8,
    frames: u32,
    channels: u16,
    fmt: SampleFmt,
    out: &mut Vec<f32>,
) {
    out.clear();
    let ch = channels as usize;
    let total_samples = frames as usize * ch;
    out.reserve(frames as usize);
    unsafe {
        match fmt {
            SampleFmt::F32 => {
                let slice = std::slice::from_raw_parts(data as *const u8, total_samples * 4);
                for frame in slice.chunks_exact(4 * ch) {
                    let mut sum = 0.0f32;
                    for c in frame.chunks_exact(4) {
                        sum += f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                    }
                    out.push(sum / ch as f32);
                }
            }
            SampleFmt::I16 => {
                let slice = std::slice::from_raw_parts(data as *const u8, total_samples * 2);
                for frame in slice.chunks_exact(2 * ch) {
                    let mut sum = 0.0f32;
                    for c in frame.chunks_exact(2) {
                        sum += i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
                    }
                    out.push(sum / ch as f32);
                }
            }
            SampleFmt::I32 => {
                let slice = std::slice::from_raw_parts(data as *const u8, total_samples * 4);
                for frame in slice.chunks_exact(4 * ch) {
                    let mut sum = 0.0f32;
                    for c in frame.chunks_exact(4) {
                        sum += i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0;
                    }
                    out.push(sum / ch as f32);
                }
            }
        }
    }
}

fn run_wasapi_loop(
    config: CavaConfig,
    snapshot: Arc<Mutex<CavaSnapshot>>,
    stop_flag: Arc<AtomicBool>,
) {
    let _com = ComGuard::init_mta();
    let mut processor = CavaProcessor::new(config, 48_000);
    let mut mono_buf = Vec::with_capacity(4096);

    while !stop_flag.load(Ordering::Acquire) {
        if let Err(()) = run_single_wasapi_session(&mut processor, &mut mono_buf, &snapshot, &stop_flag) {
            // Gracefully emit decaying silence when no audio endpoint is present
            let snap = processor.tick_silence(0.05);
            if let Ok(mut guard) = snapshot.lock() {
                *guard = snap;
            }
            for _ in 0..10 {
                if stop_flag.load(Ordering::Acquire) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn run_single_wasapi_session(
    processor: &mut CavaProcessor,
    mono_buf: &mut Vec<f32>,
    snapshot: &Arc<Mutex<CavaSnapshot>>,
    stop_flag: &Arc<AtomicBool>,
) -> Result<(), ()> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|_| ())?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.map_err(|_| ())?;
    let audio_client: IAudioClient =
        unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|_| ())?;

    let mix_fmt = unsafe { audio_client.GetMixFormat() }.map_err(|_| ())?;
    let parsed_fmt = detect_sample_format(mix_fmt);

    let init_res = unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            200_000, // 20 ms
            0,
            mix_fmt,
            None,
        )
    };
    unsafe { CoTaskMemFree(Some(mix_fmt as *const _)) };
    init_res.map_err(|_| ())?;

    let (sample_rate, channels, sample_fmt) = parsed_fmt.ok_or(())?;
    processor.set_sample_rate(sample_rate);

    let capture_client: IAudioCaptureClient =
        unsafe { audio_client.GetService() }.map_err(|_| ())?;
    unsafe { audio_client.Start() }.map_err(|_| ())?;

    let mut last_packet = Instant::now();
    while !stop_flag.load(Ordering::Acquire) {
        let mut had_data = false;
        loop {
            let packet_len = match unsafe { capture_client.GetNextPacketSize() } {
                Ok(n) => n,
                Err(_) => {
                    let _ = unsafe { audio_client.Stop() };
                    return Err(());
                }
            };
            if packet_len == 0 {
                break;
            }
            had_data = true;
            last_packet = Instant::now();

            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames_avail: u32 = 0;
            let mut flags: u32 = 0;
            let hr = unsafe {
                capture_client.GetBuffer(
                    &mut data_ptr,
                    &mut frames_avail,
                    &mut flags,
                    None,
                    None,
                )
            };
            if hr.is_err() {
                let _ = unsafe { audio_client.Stop() };
                return Err(());
            }

            if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null() {
                mono_buf.clear();
                mono_buf.resize(frames_avail as usize, 0.0);
            } else {
                decode_to_mono(data_ptr, frames_avail, channels, sample_fmt, mono_buf);
            }
            let _ = unsafe { capture_client.ReleaseBuffer(frames_avail) };

            let snap = processor.process_samples(mono_buf);
            if let Ok(mut guard) = snapshot.lock() {
                *guard = snap;
            }
        }

        if !had_data {
            if last_packet.elapsed() >= Duration::from_millis(25) {
                let snap = processor.tick_silence(0.016);
                if let Ok(mut guard) = snapshot.lock() {
                    *guard = snap;
                }
            }
            std::thread::sleep(Duration::from_millis(12));
        }
    }

    let _ = unsafe { audio_client.Stop() };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_exact_sine_peak() {
        let n = 1024usize;
        let bin_target = 32usize;
        let mut buf: Vec<Complex> = (0..n)
            .map(|i| {
                let angle = 2.0 * PI * (bin_target as f32) * (i as f32) / (n as f32);
                Complex::new(angle.cos(), 0.0)
            })
            .collect();
        fft_radix2(&mut buf);

        let (peak_bin, peak_mag) = buf[..n / 2]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.mag().total_cmp(&b.1.mag()))
            .map(|(idx, c)| (idx, c.mag()))
            .unwrap();

        assert_eq!(peak_bin, bin_target);
        assert!((peak_mag - (n as f32 / 2.0)).abs() < 1e-2);
    }

    #[test]
    fn cava_processor_separates_bass_and_detects_silence() {
        let mut proc = CavaProcessor::new(CavaConfig::default(), 48_000);
        // Feed 100 Hz sine wave -> should energize low bars much more than high bars
        let sine: Vec<f32> = (0..4096)
            .map(|i| 0.5 * (2.0 * PI * 100.0 * i as f32 / 48_000.0).sin())
            .collect();
        let active = proc.process_samples(&sine);
        assert!(!active.is_silent);
        assert!(active.values[2] > active.values[28]);

        // Silence decay
        let mut silent_snap = active;
        for _ in 0..80 {
            silent_snap = proc.tick_silence(0.05);
        }
        assert!(silent_snap.values.iter().all(|&v| v < 0.01));
    }

    #[test]
    fn cava_engine_starts_polls_and_stops_cleanly() {
        let mut engine = CavaEngine::start(CavaConfig::default());
        std::thread::sleep(Duration::from_millis(60));
        let snap = engine.snapshot();
        assert_eq!(snap.values.len(), CAVA_BARS);
        engine.stop();
    }
}
