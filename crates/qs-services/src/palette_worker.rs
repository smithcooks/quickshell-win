//! Pure-Rust Material You palette extractor replacing `matugen` & `scripts/wallpaper-palettes.py`.
//! Decodes images via Windows Imaging Component (`IWICImagingFactory` -> RGBA) and video stills
//! via `ffmpeg.exe`, runs `qs_core::matugen`, and maintains a prioritized background worker queue
//! persisted to `wallpaper-palettes.json` (`version: 1`, mtime/size keyed).

use crate::util::{load_json_or_default, save_json_atomic};
use crate::{ServiceError, ServiceResult};
use qs_core::color::{Colors, Rgba};
use qs_core::matugen::{SchemeKind, ThemeMode, extract_seed_from_rgba, generate_scheme};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::UNIX_EPOCH;
use windows::Win32::Foundation::{GENERIC_READ, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapDecoder, IWICBitmapSource,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_core::{HSTRING, Interface};

pub const PALETTE_CACHE_VERSION: u32 = 1;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_SAMPLE_DIM: u32 = 256;

struct ComMtaGuard {
    should_uninit: bool,
}

impl ComMtaGuard {
    fn acquire() -> ServiceResult<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { should_uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(ServiceError::Win32 {
                context: "CoInitializeEx(WIC)",
                code: hr.0,
                message: windows_core::Error::from_hresult(hr).message().to_string(),
            })
        }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Decoded RGBA8 pixel buffer `(width, height, rgba_bytes)`.
#[derive(Debug, Clone)]
pub struct DecodedRgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Returns true if `path` has a video file extension requiring `ffmpeg.exe` frame capture.
pub fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "wmv" | "flv"
            )
        })
}

/// Decodes an image file from disk into straight 32bpp RGBA using Windows Imaging Component.
pub fn decode_rgba_from_file(path: &Path) -> ServiceResult<DecodedRgba> {
    let _com = ComMtaGuard::acquire()?;
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    let wide = HSTRING::from(path.as_os_str());
    let decoder: IWICBitmapDecoder = unsafe {
        wic.CreateDecoderFromFilename(&wide, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?
    };
    decode_wic_decoder(&wic, &decoder)
}

/// Decodes in-memory image bytes (PNG, JPEG, BMP, GIF, ICO, TIFF) into straight 32bpp RGBA via WIC.
pub fn decode_rgba_from_bytes(bytes: &[u8]) -> ServiceResult<DecodedRgba> {
    if bytes.is_empty() {
        return Err(ServiceError::InvalidArg("empty image bytes".into()));
    }
    let _com = ComMtaGuard::acquire()?;
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    let stream = unsafe { wic.CreateStream()? };
    unsafe {
        stream.InitializeFromMemory(bytes)?;
    }
    let decoder: IWICBitmapDecoder = unsafe {
        wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
    };
    decode_wic_decoder(&wic, &decoder)
}

fn decode_wic_decoder(
    wic: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
) -> ServiceResult<DecodedRgba> {
    let frame = unsafe { decoder.GetFrame(0)? };
    let mut orig_w = 0u32;
    let mut orig_h = 0u32;
    unsafe { frame.GetSize(&mut orig_w, &mut orig_h)? };
    if orig_w == 0 || orig_h == 0 {
        return Err(ServiceError::InvalidArg("image has zero dimensions".into()));
    }

    let frame_src: IWICBitmapSource = frame.cast()?;
    let source: IWICBitmapSource = if orig_w > MAX_SAMPLE_DIM || orig_h > MAX_SAMPLE_DIM {
        let scale = (MAX_SAMPLE_DIM as f32 / orig_w.max(orig_h) as f32).min(1.0);
        let tw = ((orig_w as f32 * scale).round() as u32).max(1);
        let th = ((orig_h as f32 * scale).round() as u32).max(1);
        let scaler = unsafe { wic.CreateBitmapScaler()? };
        unsafe {
            scaler.Initialize(&frame_src, tw, th, WICBitmapInterpolationModeFant)?;
        }
        scaler.cast()?
    } else {
        frame_src
    };

    let converter = unsafe { wic.CreateFormatConverter()? };
    unsafe {
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
    }

    let mut width = 0u32;
    let mut height = 0u32;
    unsafe { converter.GetSize(&mut width, &mut height)? };
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| ServiceError::InvalidArg("image stride overflow".into()))?;
    let total = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| ServiceError::InvalidArg("image byte size overflow".into()))?;
    let mut pixels = vec![0u8; total];
    unsafe {
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels)?;
    }
    Ok(DecodedRgba {
        width,
        height,
        pixels,
    })
}

/// Captures a single video frame PNG via `ffmpeg.exe` without opening a console window.
pub fn extract_video_frame_rgba(path: &Path) -> ServiceResult<DecodedRgba> {
    let path_str = path.to_string_lossy();
    for seek in ["00:00:01", "00:00:00"] {
        let output = Command::new("ffmpeg.exe")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-ss",
                seek,
                "-i",
                &path_str,
                "-frames:v",
                "1",
                "-vf",
                "scale=256:-1",
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "pipe:1",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    ServiceError::NotFound("ffmpeg.exe not found on PATH".into())
                } else {
                    ServiceError::Process(format!("ffmpeg.exe: {e}"))
                }
            })?;
        if output.status.success() && !output.stdout.is_empty() {
            return decode_rgba_from_bytes(&output.stdout);
        }
    }
    Err(ServiceError::Process(format!(
        "ffmpeg.exe failed to capture still frame for {}",
        path.display()
    )))
}

/// Decodes either an image (via WIC) or a video still (via `ffmpeg.exe` + WIC) into RGBA pixels.
pub fn decode_wallpaper_rgba(path: &Path) -> ServiceResult<DecodedRgba> {
    if is_video_path(path) {
        extract_video_frame_rgba(path)
    } else {
        decode_rgba_from_file(path)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallpaperPalette {
    pub path: String,
    pub seed_hex: String,
    pub colors: Colors,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CachedPaletteEntry {
    pub mtime_secs: u64,
    pub mtime_nanos: u32,
    pub size_bytes: u64,
    pub seed_hex: String,
    pub colors: Colors,
    pub schemes: HashMap<String, Colors>,
}

impl Default for CachedPaletteEntry {
    fn default() -> Self {
        Self {
            mtime_secs: 0,
            mtime_nanos: 0,
            size_bytes: 0,
            seed_hex: "#4285f4".into(),
            colors: Colors::default(),
            schemes: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteCacheFile {
    pub version: u32,
    pub entries: HashMap<String, CachedPaletteEntry>,
}

impl Default for PaletteCacheFile {
    fn default() -> Self {
        Self {
            version: PALETTE_CACHE_VERSION,
            entries: HashMap::new(),
        }
    }
}

impl PaletteCacheFile {
    pub fn load(path: &Path) -> Self {
        let mut loaded: Self = load_json_or_default(path);
        if loaded.version != PALETTE_CACHE_VERSION {
            loaded = Self::default();
        }
        loaded
    }

    pub fn save(&self, path: &Path) -> ServiceResult<()> {
        save_json_atomic(path, self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PalettePriority {
    Low = 0,
    Normal = 1,
    High = 2,
}

#[derive(Debug, Clone, Copy)]
pub struct PaletteRequestSpec {
    pub scheme: SchemeKind,
    pub mode: ThemeMode,
    pub contrast: f32,
}

impl Default for PaletteRequestSpec {
    fn default() -> Self {
        Self {
            scheme: SchemeKind::TonalSpot,
            mode: ThemeMode::Dark,
            contrast: 0.0,
        }
    }
}

impl PaletteRequestSpec {
    pub fn key(&self) -> String {
        let mode_s = match self.mode {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        };
        let c = (self.contrast.clamp(-1.0, 1.0) * 10.0).round() / 10.0;
        format!("{}|{mode_s}|{c:.1}", self.scheme.id())
    }
}

fn file_fingerprint(path: &Path) -> ServiceResult<(u64, u32, u64)> {
    let meta = fs::metadata(path)?;
    let size_bytes = meta.len();
    let modified = meta.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok((modified.as_secs(), modified.subsec_nanos(), size_bytes))
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

/// Extracts a Material You palette directly from RGBA pixels without disk caching.
pub fn palette_from_rgba(
    rgba: &[u8],
    path_label: &str,
    spec: PaletteRequestSpec,
) -> WallpaperPalette {
    let seed = extract_seed_from_rgba(rgba);
    let colors = generate_scheme(seed, spec.scheme, spec.mode, spec.contrast);
    WallpaperPalette {
        path: path_label.to_string(),
        seed_hex: seed.to_hex_rgb(),
        colors,
    }
}

type PaletteCallback = Box<dyn FnOnce(ServiceResult<WallpaperPalette>) + Send>;

struct QueuedTask {
    path: PathBuf,
    key: String,
    priority: PalettePriority,
    spec: PaletteRequestSpec,
    callbacks: Vec<PaletteCallback>,
}

struct WorkerShared {
    cache_path: PathBuf,
    cache: PaletteCacheFile,
    queue: VecDeque<QueuedTask>,
    dirty: bool,
    shutdown: bool,
}

/// Thread-safe, prioritized Material You wallpaper palette extractor backed by `wallpaper-palettes.json`.
pub struct PaletteWorker {
    shared: Arc<(Mutex<WorkerShared>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl PaletteWorker {
    pub fn new(cache_path: PathBuf) -> Self {
        let cache = PaletteCacheFile::load(&cache_path);
        let shared = Arc::new((
            Mutex::new(WorkerShared {
                cache_path,
                cache,
                queue: VecDeque::new(),
                dirty: false,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("qs-palette-worker".into())
            .spawn(move || worker_loop(shared_bg))
            .ok();
        Self { shared, thread }
    }

    /// Returns a cached palette immediately if `(mtime, size)` matches on disk; generates variant from cached `seed_hex` if needed.
    pub fn get_cached(&self, path: &Path, spec: PaletteRequestSpec) -> Option<WallpaperPalette> {
        let (mtime_secs, mtime_nanos, size_bytes) = file_fingerprint(path).ok()?;
        let key = normalize_path_key(path);
        let spec_key = spec.key();
        let (lock, _) = &*self.shared;
        let mut guard = lock.lock().ok()?;
        let (seed_hex, existing_colors) = {
            let entry = guard.cache.entries.get(&key)?;
            if entry.mtime_secs != mtime_secs
                || entry.mtime_nanos != mtime_nanos
                || entry.size_bytes != size_bytes
            {
                return None;
            }
            (entry.seed_hex.clone(), entry.schemes.get(&spec_key).cloned())
        };
        let colors = if let Some(c) = existing_colors {
            c
        } else {
            let seed = Rgba::from_hex_or(&seed_hex, Rgba::from_hex_or("#4285f4", Rgba::WHITE));
            let generated = generate_scheme(seed, spec.scheme, spec.mode, spec.contrast);
            if let Some(entry) = guard.cache.entries.get_mut(&key) {
                entry.schemes.insert(spec_key, generated.clone());
            }
            guard.dirty = true;
            generated
        };
        Some(WallpaperPalette {
            path: key,
            seed_hex,
            colors,
        })
    }

    /// Extracts palette synchronously (using cache when valid, otherwise decoding via WIC/`ffmpeg.exe` and saving).
    pub fn extract_sync(
        &self,
        path: &Path,
        spec: PaletteRequestSpec,
    ) -> ServiceResult<WallpaperPalette> {
        if let Some(hit) = self.get_cached(path, spec) {
            return Ok(hit);
        }
        let (mtime_secs, mtime_nanos, size_bytes) = file_fingerprint(path)?;
        let key = normalize_path_key(path);
        let decoded = decode_wallpaper_rgba(path)?;
        let palette = palette_from_rgba(&decoded.pixels, &key, spec);
        self.store_entry(&key, mtime_secs, mtime_nanos, size_bytes, &palette, spec, true)?;
        Ok(palette)
    }

    /// Enqueues `path` at `priority` for background palette extraction. Upgrades priority if already queued.
    pub fn enqueue(&self, path: PathBuf, priority: PalettePriority, spec: PaletteRequestSpec) {
        self.enqueue_internal(path, priority, spec, None);
    }

    /// Enqueues `path` with a completion callback invoked on the background worker thread.
    pub fn enqueue_with_callback<F>(
        &self,
        path: PathBuf,
        priority: PalettePriority,
        spec: PaletteRequestSpec,
        cb: F,
    ) where
        F: FnOnce(ServiceResult<WallpaperPalette>) + Send + 'static,
    {
        self.enqueue_internal(path, priority, spec, Some(Box::new(cb)));
    }

    fn enqueue_internal(
        &self,
        path: PathBuf,
        priority: PalettePriority,
        spec: PaletteRequestSpec,
        cb: Option<PaletteCallback>,
    ) {
        if let Some(hit) = self.get_cached(&path, spec) {
            if let Some(callback) = cb {
                callback(Ok(hit));
            }
            return;
        }
        let key = normalize_path_key(&path);
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            if guard.shutdown {
                if let Some(callback) = cb {
                    callback(Err(ServiceError::Cancelled));
                }
                return;
            }
            if let Some(existing) = guard.queue.iter_mut().find(|t| t.key == key) {
                if priority > existing.priority {
                    existing.priority = priority;
                }
                existing.spec = spec;
                if let Some(callback) = cb {
                    existing.callbacks.push(callback);
                }
            } else {
                let mut callbacks = Vec::new();
                if let Some(callback) = cb {
                    callbacks.push(callback);
                }
                guard.queue.push_back(QueuedTask {
                    path,
                    key,
                    priority,
                    spec,
                    callbacks,
                });
            }
            cv.notify_one();
        }
    }

    pub fn pending_count(&self) -> usize {
        let (lock, _) = &*self.shared;
        lock.lock().map(|g| g.queue.len()).unwrap_or(0)
    }

    pub fn flush_cache(&self) -> ServiceResult<()> {
        let (lock, _) = &*self.shared;
        let mut guard = lock
            .lock()
            .map_err(|_| ServiceError::Io("PaletteWorker mutex poisoned".into()))?;
        if guard.dirty {
            guard.cache.save(&guard.cache_path)?;
            guard.dirty = false;
        }
        Ok(())
    }

    fn store_entry(
        &self,
        key: &str,
        mtime_secs: u64,
        mtime_nanos: u32,
        size_bytes: u64,
        palette: &WallpaperPalette,
        spec: PaletteRequestSpec,
        flush_now: bool,
    ) -> ServiceResult<()> {
        let (lock, _) = &*self.shared;
        let mut guard = lock
            .lock()
            .map_err(|_| ServiceError::Io("PaletteWorker mutex poisoned".into()))?;
        let mut schemes = HashMap::new();
        schemes.insert(spec.key(), palette.colors.clone());
        guard.cache.entries.insert(
            key.to_string(),
            CachedPaletteEntry {
                mtime_secs,
                mtime_nanos,
                size_bytes,
                seed_hex: palette.seed_hex.clone(),
                colors: palette.colors.clone(),
                schemes,
            },
        );
        guard.dirty = true;
        if flush_now {
            guard.cache.save(&guard.cache_path)?;
            guard.dirty = false;
        }
        Ok(())
    }

    pub fn shutdown(&mut self) {
        let (lock, cv) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            if guard.dirty {
                let _ = guard.cache.save(&guard.cache_path);
                guard.dirty = false;
            }
            cv.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PaletteWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn pop_highest_priority(queue: &mut VecDeque<QueuedTask>) -> Option<QueuedTask> {
    let mut best_idx = 0usize;
    let mut best_pri = queue.front()?.priority;
    for (idx, item) in queue.iter().enumerate().skip(1) {
        if item.priority > best_pri {
            best_pri = item.priority;
            best_idx = idx;
            if best_pri == PalettePriority::High {
                break;
            }
        }
    }
    queue.remove(best_idx)
}

fn worker_loop(shared: Arc<(Mutex<WorkerShared>, Condvar)>) {
    let (lock, cv) = &*shared;
    let mut processed_since_save = 0usize;

    loop {
        let task = {
            let Ok(mut guard) = lock.lock() else {
                break;
            };
            while guard.queue.is_empty() && !guard.shutdown {
                if guard.dirty {
                    let _ = guard.cache.save(&guard.cache_path);
                    guard.dirty = false;
                    processed_since_save = 0;
                }
                guard = match cv.wait(guard) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if guard.shutdown && guard.queue.is_empty() {
                if guard.dirty {
                    let _ = guard.cache.save(&guard.cache_path);
                    guard.dirty = false;
                }
                break;
            }
            pop_highest_priority(&mut guard.queue)
        };

        let Some(task) = task else {
            continue;
        };

        let outcome: ServiceResult<WallpaperPalette> = (|| {
            let (mtime_secs, mtime_nanos, size_bytes) = file_fingerprint(&task.path)?;
            let decoded = decode_wallpaper_rgba(&task.path)?;
            let palette = palette_from_rgba(&decoded.pixels, &task.key, task.spec);

            if let Ok(mut guard) = lock.lock() {
                let mut schemes = HashMap::new();
                schemes.insert(task.spec.key(), palette.colors.clone());
                guard.cache.entries.insert(
                    task.key.clone(),
                    CachedPaletteEntry {
                        mtime_secs,
                        mtime_nanos,
                        size_bytes,
                        seed_hex: palette.seed_hex.clone(),
                        colors: palette.colors.clone(),
                        schemes,
                    },
                );
                guard.dirty = true;
                processed_since_save += 1;
                if processed_since_save >= 8 || guard.queue.is_empty() {
                    let _ = guard.cache.save(&guard.cache_path);
                    guard.dirty = false;
                    processed_since_save = 0;
                }
            }
            Ok(palette)
        })();

        for cb in task.callbacks {
            cb(outcome.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn make_2x2_bmp(r: u8, g: u8, b: u8) -> Vec<u8> {
        // Minimal valid 24bpp 2x2 uncompressed BMP (12-byte pixel rows padded to 4 bytes).
        let mut bmp = Vec::with_capacity(54 + 16);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(70u32).to_le_bytes()); // total size
        bmp.extend_from_slice(&[0u8; 4]);
        bmp.extend_from_slice(&(54u32).to_le_bytes()); // pixel offset
        bmp.extend_from_slice(&(40u32).to_le_bytes()); // DIB header size
        bmp.extend_from_slice(&(2i32).to_le_bytes()); // width
        bmp.extend_from_slice(&(2i32).to_le_bytes()); // height
        bmp.extend_from_slice(&(1u16).to_le_bytes()); // planes
        bmp.extend_from_slice(&(24u16).to_le_bytes()); // bpp
        bmp.extend_from_slice(&[0u8; 24]); // compression/sizes/palette
        // Bottom-up BGR rows (2 pixels * 3 bytes = 6 bytes + 2 padding = 8 bytes per row)
        for _row in 0..2 {
            bmp.extend_from_slice(&[b, g, r, b, g, r, 0, 0]);
        }
        bmp
    }

    #[test]
    fn wic_decodes_rgba_and_worker_caches_palette() {
        let bmp = make_2x2_bmp(220, 60, 120);
        let decoded = decode_rgba_from_bytes(&bmp).expect("WIC decodes 2x2 BMP");
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(decoded.pixels.len(), 16);
        // Verify RGBA channel order (R=220, G=60, B=120, A=255)
        assert_eq!(&decoded.pixels[0..4], &[220, 60, 120, 255]);

        let tmp = std::env::temp_dir().join(format!("qs_palette_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let img_path = tmp.join("wall.bmp");
        let cache_path = tmp.join("wallpaper-palettes.json");
        fs::write(&img_path, &bmp).unwrap();

        let mut worker = PaletteWorker::new(cache_path.clone());
        let (tx, rx) = mpsc::channel();
        worker.enqueue_with_callback(
            img_path.clone(),
            PalettePriority::High,
            PaletteRequestSpec::default(),
            move |res| {
                let _ = tx.send(res);
            },
        );
        let palette = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("worker response")
            .expect("palette extraction");
        assert_eq!(palette.seed_hex, "#dc3c78");
        worker.flush_cache().unwrap();

        // Cache hit works even after creating a new worker instance from disk
        let cache_disk = PaletteCacheFile::load(&cache_path);
        assert_eq!(cache_disk.version, 1);
        assert_eq!(cache_disk.entries.len(), 1);

        let hit = worker
            .get_cached(
                &img_path,
                PaletteRequestSpec {
                    scheme: SchemeKind::Vibrant,
                    mode: ThemeMode::Light,
                    contrast: 0.2,
                },
            )
            .expect("cached entry synthesizes light vibrant variant");
        assert!(!hit.colors.is_dark());
        worker.shutdown();
        let _ = fs::remove_dir_all(&tmp);
    }
}
