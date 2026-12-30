//! Direct3D 11 + Direct2D 1.3 + DirectComposition + DirectWrite + WIC + HLSL rendering engine
//! tuned for Windows 10 (`1366x768 @ 60Hz`, Intel HD Graphics 4000, Feature Level `11_0`).

pub mod canvas;
pub mod device;
pub mod fonts;
pub mod shader;
pub mod window;

pub use canvas::{DrawCtx, draw_chrome_frame};
pub use device::{DecodedImage, GpuContext, OffscreenTarget};
pub use fonts::{FontKey, FontRegistry, FontWeight, TextAlign, TextMetrics, TextWrap};
pub use shader::{ConstantBuffer, GridMesh, GridVertex, ShaderRegistry};
pub use window::{
    AppBarEdge, LayerWindow, MouseButton, WindowConfig, WindowEvent, WindowRole, ZOrder,
    pump_events, wait_and_pump_events,
};

use qs_core::color::Rgba;
use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D};

/// Identifies the active hardware-accelerated rendering backend.
pub fn render_backend() -> &'static str {
    "Direct3D11 + Direct2D + DirectComposition"
}

pub type Result<T> = std::result::Result<T, RenderError>;

/// Unified error type for `qs-render`.
#[derive(Debug)]
pub enum RenderError {
    Win32(windows_core::Error),
    ShaderCompile { target: String, message: String },
    Io(std::io::Error),
    InvalidArg(String),
    DeviceLost,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Win32(e) => write!(f, "Win32 graphics error: {e}"),
            Self::ShaderCompile { target, message } => {
                write!(f, "HLSL compile error ({target}): {message}")
            }
            Self::Io(e) => write!(f, "I/O error: {e}"),
            Self::InvalidArg(msg) => write!(f, "invalid argument: {msg}"),
            Self::DeviceLost => write!(f, "DXGI/Direct2D device lost or reset"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Win32(e) => Some(e),
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<windows_core::Error> for RenderError {
    fn from(err: windows_core::Error) -> Self {
        Self::Win32(err)
    }
}

impl From<std::io::Error> for RenderError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// 2D point in logical/pixel coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// 2D size in logical/pixel dimensions.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

impl Size {
    pub const ZERO: Self = Self { w: 0.0, h: 0.0 };

    pub const fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }
}

/// Axis-aligned rectangle `(x, y, w, h)`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            x: left,
            y: top,
            w: (right - left).max(0.0),
            h: (bottom - top).max(0.0),
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center(self) -> Point {
        Point::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn inset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }

    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }
}

/// Which bar/screen edge a flared popout bubble attaches flush against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PopoutSide {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

/// Concave outward flare descriptor for edge-attached `Popout` bubbles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopoutFlair {
    pub side: PopoutSide,
    pub flare_radius: f32,
}

impl Default for PopoutFlair {
    fn default() -> Self {
        Self {
            side: PopoutSide::Top,
            flare_radius: 14.0,
        }
    }
}

/// Container silhouette shape across all desktop themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CornerShape {
    #[default]
    Rounded,
    Square,
    Chamfered,
    Stepped,
    PointedArch,
    Crenelated,
    Flared {
        side: PopoutSide,
        flare: u16,
    },
}

/// Decorative border/ornament style paired with [`CornerShape`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TrimStyle {
    #[default]
    None,
    Solid,
    DoubleRule,
    Battlements,
    Thorns,
    GothicArch,
    TempleZari,
    BrassRivets,
    VernierTicks,
    Luminous,
    BrushStroke,
    HudBrackets,
    DecoSunburst,
}

/// Complete visual specification for [`draw_chrome_frame`].
#[derive(Debug, Clone)]
pub struct FrameChrome {
    pub corner_shape: CornerShape,
    pub trim: TrimStyle,
    pub radius: f32,
    pub chamfer: f32,
    pub border_width: f32,
    pub fill: Rgba,
    pub fill_secondary: Option<Rgba>,
    pub border: Rgba,
    pub accent: Rgba,
    pub glow: Option<Rgba>,
    pub popout: Option<PopoutFlair>,
    pub shadow_alpha: f32,
    pub opacity: f32,
}

impl Default for FrameChrome {
    fn default() -> Self {
        Self {
            corner_shape: CornerShape::Rounded,
            trim: TrimStyle::Solid,
            radius: 12.0,
            chamfer: 10.0,
            border_width: 1.0,
            fill: Rgba::from_rgba_u8(29, 27, 32, 235),
            fill_secondary: None,
            border: Rgba::from_rgba_u8(73, 69, 78, 220),
            accent: Rgba::from_rgb_u8(208, 188, 254),
            glow: None,
            popout: None,
            shadow_alpha: 0.28,
            opacity: 1.0,
        }
    }
}

impl FrameChrome {
    /// Builds a flared edge popout chrome attached to `side`.
    pub fn popout(side: PopoutSide, radius: f32, flare_radius: f32) -> Self {
        Self {
            corner_shape: CornerShape::Flared {
                side,
                flare: flare_radius.round().clamp(0.0, u16::MAX as f32) as u16,
            },
            radius,
            popout: Some(PopoutFlair { side, flare_radius }),
            ..Default::default()
        }
    }
}

/// Cached GPU texture entry usable from both Direct2D (`ID2D1Bitmap1`) and D3D11 HLSL shaders.
#[derive(Clone)]
pub struct CachedBitmap {
    pub bitmap: ID2D1Bitmap1,
    pub texture: Option<ID3D11Texture2D>,
    pub srv: Option<ID3D11ShaderResourceView>,
    pub width: u32,
    pub height: u32,
    pub last_used_frame: u64,
}

/// Frame-aware GPU bitmap and shader resource cache keyed by path or synthetic key.
pub struct BitmapCache {
    entries: HashMap<String, CachedBitmap>,
    current_frame: u64,
    max_entries: usize,
}

impl Default for BitmapCache {
    fn default() -> Self {
        Self::new(256)
    }
}

impl BitmapCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            current_frame: 0,
            max_entries: max_entries.max(8),
        }
    }

    pub fn advance_frame(&mut self) -> u64 {
        self.current_frame = self.current_frame.wrapping_add(1);
        self.current_frame
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn remove(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    pub fn get(&mut self, key: &str) -> Option<&CachedBitmap> {
        let frame = self.current_frame;
        let entry = self.entries.get_mut(key)?;
        entry.last_used_frame = frame;
        Some(entry)
    }

    pub fn cover_cache_key(path: &Path, target_w: u32, target_h: u32) -> String {
        format!("{}@cover:{}x{}", path.to_string_lossy(), target_w, target_h)
    }

    pub fn get_or_load_file_cover(
        &mut self,
        gpu: &GpuContext,
        path: &Path,
        target_w: u32,
        target_h: u32,
        need_srv: bool,
    ) -> Result<&CachedBitmap> {
        let key = Self::cover_cache_key(path, target_w, target_h);
        let needs_load = match self.entries.get(&key) {
            Some(existing) => need_srv && existing.srv.is_none(),
            None => true,
        };
        if needs_load {
            let decoded = gpu.decode_wic_file_pbgra_cover(path, target_w, target_h)?;
            let bitmap = gpu.bitmap_from_decoded(&decoded)?;
            let (texture, srv) = if need_srv {
                let (t, s) = gpu.srv_from_decoded(&decoded)?;
                (Some(t), Some(s))
            } else {
                (None, None)
            };
            self.evict_if_full();
            self.entries.insert(
                key.clone(),
                CachedBitmap {
                    bitmap,
                    texture,
                    srv,
                    width: decoded.width,
                    height: decoded.height,
                    last_used_frame: self.current_frame,
                },
            );
        }
        let frame = self.current_frame;
        let entry = self.entries.get_mut(&key).expect("just inserted");
        entry.last_used_frame = frame;
        Ok(entry)
    }

    pub fn get_or_load_file(&mut self, gpu: &GpuContext, path: &Path) -> Result<&CachedBitmap> {
        self.load_file_inner(gpu, path, false)
    }

    pub fn get_or_load_file_with_srv(
        &mut self,
        gpu: &GpuContext,
        path: &Path,
    ) -> Result<&CachedBitmap> {
        self.load_file_inner(gpu, path, true)
    }

    fn load_file_inner(
        &mut self,
        gpu: &GpuContext,
        path: &Path,
        need_srv: bool,
    ) -> Result<&CachedBitmap> {
        let key = path.to_string_lossy().into_owned();
        let needs_load = match self.entries.get(&key) {
            Some(existing) => need_srv && existing.srv.is_none(),
            None => true,
        };
        if needs_load {
            let decoded = gpu.decode_wic_file_pbgra(path)?;
            let bitmap = gpu.bitmap_from_decoded(&decoded)?;
            let (texture, srv) = if need_srv {
                let (t, s) = gpu.srv_from_decoded(&decoded)?;
                (Some(t), Some(s))
            } else {
                (None, None)
            };
            self.evict_if_full();
            self.entries.insert(
                key.clone(),
                CachedBitmap {
                    bitmap,
                    texture,
                    srv,
                    width: decoded.width,
                    height: decoded.height,
                    last_used_frame: self.current_frame,
                },
            );
        }
        let frame = self.current_frame;
        let entry = self.entries.get_mut(&key).expect("just inserted");
        entry.last_used_frame = frame;
        Ok(entry)
    }

    pub fn insert_bytes(
        &mut self,
        gpu: &GpuContext,
        key: impl Into<String>,
        bytes: &[u8],
        with_srv: bool,
    ) -> Result<&CachedBitmap> {
        let key = key.into();
        let decoded = gpu.decode_wic_bytes_pbgra(bytes)?;
        let bitmap = gpu.bitmap_from_decoded(&decoded)?;
        let (texture, srv) = if with_srv {
            let (t, s) = gpu.srv_from_decoded(&decoded)?;
            (Some(t), Some(s))
        } else {
            (None, None)
        };
        self.evict_if_full();
        self.entries.insert(
            key.clone(),
            CachedBitmap {
                bitmap,
                texture,
                srv,
                width: decoded.width,
                height: decoded.height,
                last_used_frame: self.current_frame,
            },
        );
        Ok(self.entries.get(&key).expect("just inserted"))
    }

    /// Evicts entries untouched for more than `max_age_frames`.
    pub fn evict_older_than(&mut self, max_age_frames: u64) -> usize {
        let now = self.current_frame;
        let before = self.entries.len();
        self.entries
            .retain(|_, v| now.saturating_sub(v.last_used_frame) <= max_age_frames);
        before - self.entries.len()
    }

    fn evict_if_full(&mut self) {
        if self.entries.len() < self.max_entries {
            return;
        }
        if let Some(oldest_key) = self
            .entries
            .iter()
            .min_by_key(|(_, v)| v.last_used_frame)
            .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest_key);
        }
    }
}

/// 60 Hz frame pacing & idle sleep controller.
///
/// When neither dirty nor animating, [`FrameScheduler::next_wait_timeout_ms`] returns `None`
/// so [`wait_and_pump_events`] sleeps on `MsgWaitForMultipleObjectsEx(..., INFINITE, ...)` at 0% CPU.
#[derive(Debug, Clone)]
pub struct FrameScheduler {
    frame_interval: Duration,
    last_frame: Instant,
    frame_count: u64,
    dirty: bool,
    active_animations: u32,
    last_dt_secs: f32,
}

impl Default for FrameScheduler {
    fn default() -> Self {
        Self::new(60.0)
    }
}

impl FrameScheduler {
    pub fn new(target_fps: f32) -> Self {
        let fps = target_fps.clamp(1.0, 240.0);
        Self {
            frame_interval: Duration::from_secs_f64(1.0 / fps as f64),
            last_frame: Instant::now(),
            frame_count: 0,
            dirty: true,
            active_animations: 0,
            last_dt_secs: 1.0 / fps,
        }
    }

    pub fn request_redraw(&mut self) {
        self.dirty = true;
    }

    pub fn set_animating(&mut self, animating: bool) {
        self.active_animations = if animating { 1 } else { 0 };
        if animating {
            self.dirty = true;
        }
    }

    pub fn begin_animation(&mut self) {
        self.active_animations = self.active_animations.saturating_add(1);
    }

    pub fn end_animation(&mut self) {
        self.active_animations = self.active_animations.saturating_sub(1);
    }

    pub fn is_animating(&self) -> bool {
        self.active_animations > 0
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    pub fn last_dt_secs(&self) -> f32 {
        self.last_dt_secs
    }

    pub fn should_render(&self) -> bool {
        if self.dirty {
            return true;
        }
        if self.active_animations > 0 {
            return self.last_frame.elapsed() >= self.frame_interval;
        }
        false
    }

    /// Returns `None` when completely idle (meaning `INFINITE` OS wait -> 0% CPU),
    /// `Some(0)` if a redraw is pending immediately, or `Some(ms)` until the next 60 Hz frame.
    pub fn next_wait_timeout_ms(&self) -> Option<u32> {
        if self.dirty {
            return Some(0);
        }
        if self.active_animations == 0 {
            return None;
        }
        let elapsed = self.last_frame.elapsed();
        if elapsed >= self.frame_interval {
            Some(0)
        } else {
            let rem = self.frame_interval - elapsed;
            Some((rem.as_millis() as u32).max(1))
        }
    }

    /// Marks a frame as rendered and returns clamped delta time in seconds (`0.001..=0.05`).
    pub fn mark_rendered(&mut self) -> f32 {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.dirty = false;
        self.frame_count = self.frame_count.wrapping_add(1);
        self.last_dt_secs = raw_dt.clamp(0.001, 0.05);
        self.last_dt_secs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_scheduler_idle_vs_animating() {
        let mut sched = FrameScheduler::new(60.0);
        assert!(sched.should_render());
        assert_eq!(sched.next_wait_timeout_ms(), Some(0));

        let dt = sched.mark_rendered();
        assert!((0.001..=0.05).contains(&dt));
        assert!(!sched.should_render());
        assert_eq!(sched.next_wait_timeout_ms(), None);

        sched.begin_animation();
        assert!(sched.is_animating());
        assert!(sched.next_wait_timeout_ms().is_some());
        sched.end_animation();
        assert!(!sched.is_animating());
        assert_eq!(sched.next_wait_timeout_ms(), None);
    }

    #[test]
    fn rect_geometry_helpers() {
        let r = Rect::new(10.0, 20.0, 100.0, 50.0);
        assert_eq!(r.right(), 110.0);
        assert_eq!(r.bottom(), 70.0);
        assert_eq!(r.center(), Point::new(60.0, 45.0));
        assert!(r.contains(Point::new(50.0, 40.0)));
        assert!(!r.contains(Point::new(5.0, 40.0)));
        let inner = r.inset(5.0, 10.0);
        assert_eq!(inner, Rect::new(15.0, 30.0, 90.0, 30.0));
    }

    fn build_1x1_rgba_png(r: u8, g: u8, b: u8, a: u8) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &byte in data {
                crc ^= byte as u32;
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }
        fn adler32(data: &[u8]) -> u32 {
            let (mut s1, mut s2) = (1u32, 0u32);
            for &b in data {
                s1 = (s1 + b as u32) % 65521;
                s2 = (s2 + s1) % 65521;
            }
            (s2 << 16) | s1
        }
        fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(payload);
            let mut crc_in = Vec::with_capacity(4 + payload.len());
            crc_in.extend_from_slice(kind);
            crc_in.extend_from_slice(payload);
            out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
        }

        let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        push_chunk(&mut png, b"IHDR", &ihdr);

        let raw = [0u8, r, g, b, a]; // filter 0 + 1 RGBA pixel
        let len = raw.len() as u16;
        let mut zlib = vec![0x78, 0x01, 0x01]; // stored zlib block
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw);
        zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
        push_chunk(&mut png, b"IDAT", &zlib);
        push_chunk(&mut png, b"IEND", &[]);
        png
    }

    #[test]
    fn bitmap_cache_loads_png_with_srv_and_evicts_old_entries() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut cache = BitmapCache::new(8);
        let png = build_1x1_rgba_png(255, 128, 64, 128);

        let entry = cache
            .insert_bytes(&gpu, "test:png", &png, true)
            .expect("insert PNG into BitmapCache");
        assert_eq!(entry.width, 1);
        assert_eq!(entry.height, 1);
        assert!(entry.srv.is_some());
        assert_eq!(cache.len(), 1);

        for _ in 0..10 {
            cache.advance_frame();
        }
        assert_eq!(cache.evict_older_than(5), 1);
        assert!(cache.is_empty());
    }
}
