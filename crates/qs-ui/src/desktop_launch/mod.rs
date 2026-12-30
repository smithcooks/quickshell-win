//! WallpaperLayer, 17 ThemeLayers + 18 screen shaders, DesktopWidgets + 18 clock faces,
//! CavaWidget + fullscreen Visualizer waves, Launcher (Dial / Trie / Catalogue),
//! and Wallpaper Picker (Deck / Fan / Carousel + Local / Favorites / Wallhaven / Workshop).

pub mod desktop;
pub mod launcher;
pub mod wallpaper;

pub use desktop::{
    ClockFace, DesktopWidgets, WallpaperLayer, build_ascii_sparkline, transition_mode_for_theme,
    transition_mode_from_style,
};
pub use launcher::{DialFace, LauncherStyle, LauncherView, TrieBranchStyle};
pub use wallpaper::{PickerDesign, PickerSource, WallpaperPickerView};

use crate::kit::UiCtx;
use crate::shell_state::ShellState;
use qs_core::color::Rgba;
use qs_core::paths::AppPaths;
use qs_render::{
    ConstantBuffer, DecodedImage, DrawCtx, FontWeight, GpuContext, Point, Rect, RenderError,
    Result, ShaderRegistry,
};
use std::path::PathBuf;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows_core::Interface;

/// Top-level controller owning desktop background/transitions, desktop widgets,
/// fullscreen audio visualizer waves, the 3-mode launcher, and the 3-design wallpaper picker.
pub struct DesktopLaunchController {
    pub desktop_bg: WallpaperLayer,
    pub widgets: DesktopWidgets,
    pub launcher: LauncherView,
    pub wallpaper_picker: WallpaperPickerView,
}

impl Default for DesktopLaunchController {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopLaunchController {
    pub fn new() -> Self {
        Self {
            desktop_bg: WallpaperLayer::new(),
            widgets: DesktopWidgets::new(),
            launcher: LauncherView::new(),
            wallpaper_picker: WallpaperPickerView::new(),
        }
    }

    /// Renders the wallpaper layer, crossfade transitions, `*_screen.hlsl` post-process grade,
    /// and active `desktop_*.hlsl` / theme overlay.
    pub fn render_desktop(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.desktop_bg.render(ctx, state);
    }

    /// Renders draggable/toggleable desktop widgets (`ClockWidget` with 18 faces, `MusicWidget`,
    /// `LyricsWidget`, `SysmonWidget`, `QuoteWidget`, and `CavaWidget` with Bezier edit pucks).
    pub fn render_desktop_widgets(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.widgets.render(ctx, state);
    }

    /// Renders fullscreen top & bottom audio visualizer waves (`cava.hlsl`).
    pub fn render_visualizer(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.widgets.render_visualizer(ctx, state);
    }

    /// Renders the interactive launcher (`Dial` / `Trie` / `Catalogue`, `Ctrl+Tab` cycles).
    pub fn render_launcher(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.launcher.render(ctx, state);
    }

    /// Renders the wallpaper picker (`Deck` / `Fan` / `Carousel`, `D` cycles;
    /// `Local` / `Favorites` / `Wallhaven` / `Workshop`; `PickerSettings` popover).
    pub fn render_wallpaper_picker(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.wallpaper_picker.render(ctx, state);
    }

    /// Returns `true` while any transition, wheel inertia, cava wave, or picker spring is active.
    pub fn is_animating(&self, state: &ShellState) -> bool {
        self.desktop_bg.is_animating(state)
            || self.widgets.is_animating(state)
            || self.launcher.is_animating(state)
            || self.wallpaper_picker.is_animating(state)
    }
}

/// Offscreen GPU surface renderable by D3D11 HLSL shaders (`rtv`) and directly drawable
/// inside Direct2D (`bitmap`) or bound as an input texture (`srv`).
pub(crate) struct ShaderSurface {
    #[allow(dead_code)]
    pub texture: ID3D11Texture2D,
    pub rtv: ID3D11RenderTargetView,
    pub srv: ID3D11ShaderResourceView,
    pub bitmap: ID2D1Bitmap1,
    pub width: u32,
    pub height: u32,
}

impl ShaderSurface {
    pub fn new(gpu: &GpuContext, width: u32, height: u32) -> Result<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe { gpu.d3d_device().CreateTexture2D(&desc, None, Some(&mut tex))? };
        let texture =
            tex.ok_or_else(|| RenderError::InvalidArg("CreateTexture2D returned null".into()))?;

        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe {
            gpu.d3d_device()
                .CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
        }
        let rtv = rtv.ok_or_else(|| {
            RenderError::InvalidArg("CreateRenderTargetView returned null".into())
        })?;

        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            gpu.d3d_device()
                .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
        }
        let srv = srv.ok_or_else(|| {
            RenderError::InvalidArg("CreateShaderResourceView returned null".into())
        })?;

        let surface: IDXGISurface = texture.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: Default::default(),
        };
        let bitmap = unsafe {
            gpu.d2d_context()
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?
        };

        Ok(Self {
            texture,
            rtv,
            srv,
            bitmap,
            width: w,
            height: h,
        })
    }
}

pub(crate) fn ensure_shader_surface<'a>(
    slot: &'a mut Option<ShaderSurface>,
    gpu: &GpuContext,
    width: u32,
    height: u32,
) -> Result<&'a ShaderSurface> {
    let w = width.max(1);
    let h = height.max(1);
    let recreate = match slot {
        Some(existing) => existing.width != w || existing.height != h,
        None => true,
    };
    if recreate {
        *slot = Some(ShaderSurface::new(gpu, w, h)?);
    }
    Ok(slot.as_ref().expect("shader surface initialized"))
}

pub(crate) fn ensure_fallback_srv(
    gpu: &GpuContext,
    slot: &mut Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    bgra: [u8; 4],
) -> Option<ID3D11ShaderResourceView> {
    if slot.is_none() {
        let img = DecodedImage {
            width: 1,
            height: 1,
            stride: 4,
            pixels: bgra.to_vec(),
        };
        if let Ok(pair) = gpu.srv_from_decoded(&img) {
            *slot = Some(pair);
        }
    }
    slot.as_ref().map(|(_, srv)| srv.clone())
}

pub(crate) fn resolve_shader_path(paths: &AppPaths, stem: &str) -> Option<PathBuf> {
    let file_name = format!("{stem}.hlsl");
    let candidates = [
        paths.assets_dir.join("shaders").join(&file_name),
        PathBuf::from("assets").join("shaders").join(&file_name),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("shaders")
            .join(&file_name),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

pub(crate) fn ensure_ps_shader(
    shaders: &mut ShaderRegistry,
    paths: &AppPaths,
    stem: &str,
) -> bool {
    if shaders.has_ps(stem) {
        return true;
    }
    let Some(path) = resolve_shader_path(paths, stem) else {
        return false;
    };
    shaders.load_ps_file(stem, &path, "PSMain").is_ok()
}

pub(crate) fn run_ps_pass<T: Copy>(
    shaders: &ShaderRegistry,
    gpu: &GpuContext,
    target: &ShaderSurface,
    ps_name: &str,
    uniforms: &T,
    srvs: &[Option<&ID3D11ShaderResourceView>],
    clear_transparent: bool,
    premul_blend: bool,
) -> Result<()> {
    let cb = ConstantBuffer::new_typed(gpu.d3d_device(), gpu.d3d_context(), uniforms)?;
    if clear_transparent {
        shaders.clear_rtv(&target.rtv, Rgba::TRANSPARENT);
    }
    shaders.draw_fullscreen_quad(
        &target.rtv,
        (target.width as f32, target.height as f32),
        None,
        ps_name,
        Some(&cb),
        srvs,
        premul_blend,
    )
}

#[allow(dead_code)]
pub(crate) fn flush_d2d(draw: &DrawCtx) {
    unsafe {
        let _ = draw.raw().Flush(None, None);
    }
}

/// Normalized `(u, v, w, h)` crop box mimicking Qt `PreserveAspectCrop`.
pub fn preserve_aspect_crop_uv(img_w: u32, img_h: u32, dst_w: f32, dst_h: f32) -> [f32; 4] {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let img_ar = iw / ih;
    let dst_ar = dst_w.max(1.0) / dst_h.max(1.0);
    if img_ar > dst_ar {
        let u_w = (dst_ar / img_ar).clamp(0.01, 1.0);
        let u_x = (1.0 - u_w) * 0.5;
        [u_x, 0.0, u_w, 1.0]
    } else {
        let u_h = (img_ar / dst_ar).clamp(0.01, 1.0);
        let u_y = (1.0 - u_h) * 0.5;
        [0.0, u_y, 1.0, u_h]
    }
}

/// Source pixel rect inside an image of `(img_w, img_h)` for `PreserveAspectCrop` onto `(dst_w, dst_h)`.
pub fn preserve_aspect_crop_src_rect(img_w: u32, img_h: u32, dst_w: f32, dst_h: f32) -> Rect {
    let uv = preserve_aspect_crop_uv(img_w, img_h, dst_w, dst_h);
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    Rect::new(uv[0] * iw, uv[1] * ih, uv[2] * iw, uv[3] * ih)
}

#[inline]
pub(crate) fn rgba_arr(c: Rgba) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

#[inline]
pub(crate) fn to_render_weight(w: qs_themes::FontWeight) -> FontWeight {
    FontWeight::from_numeric(w.numeric())
}

pub(crate) fn draw_dashed_line(
    draw: &DrawCtx,
    p0: Point,
    p1: Point,
    color: Rgba,
    stroke_width: f32,
    dash_len: f32,
    gap_len: f32,
) {
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.5 || dash_len <= 0.2 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let step = dash_len + gap_len.max(0.5);
    let mut dist = 0.0f32;
    while dist < len {
        let end = (dist + dash_len).min(len);
        draw.draw_line(
            Point::new(p0.x + ux * dist, p0.y + uy * dist),
            Point::new(p0.x + ux * end, p0.y + uy * end),
            color,
            stroke_width,
        );
        dist += step;
    }
}

pub(crate) fn draw_dashed_bezier(
    draw: &DrawCtx,
    p0: Point,
    p1: Point,
    p2: Point,
    p3: Point,
    color: Rgba,
    stroke_width: f32,
    segments: usize,
) {
    let n = segments.max(6);
    let mut prev = p0;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let omt = 1.0 - t;
        let cur = Point::new(
            omt * omt * omt * p0.x
                + 3.0 * omt * omt * t * p1.x
                + 3.0 * omt * t * t * p2.x
                + t * t * t * p3.x,
            omt * omt * omt * p0.y
                + 3.0 * omt * omt * t * p1.y
                + 3.0 * omt * t * t * p2.y
                + t * t * t * p3.y,
        );
        if i % 2 == 1 {
            draw.draw_line(prev, cur, color, stroke_width);
        }
        prev = cur;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::InputSnapshot;
    use crate::shell_state::PanelId;
    use qs_core::app_registry::AppEntry;
    use qs_core::color::Colors;
    use qs_render::{
        BitmapCache, FontRegistry, LayerWindow, ShaderRegistry, WindowConfig, WindowRole,
    };
    use qs_themes::{theme_for, widget_style, ThemeId};

    #[test]
    fn preserve_aspect_crop_centers_cleanly() {
        // 16:9 image into 4:3 screen -> crops horizontally
        let uv = preserve_aspect_crop_uv(1920, 1080, 1024.0, 768.0);
        assert!(uv[0] > 0.0 && uv[2] < 1.0);
        assert!((uv[1] - 0.0).abs() < 1e-5);
        assert!((uv[3] - 1.0).abs() < 1e-5);
        assert!((uv[0] * 2.0 + uv[2] - 1.0).abs() < 1e-4);

        // 1:1 image into 16:9 screen -> crops vertically
        let uv2 = preserve_aspect_crop_uv(1000, 1000, 1600.0, 900.0);
        assert!((uv2[0] - 0.0).abs() < 1e-5);
        assert!(uv2[1] > 0.0 && uv2[3] < 1.0);
        assert!((uv2[1] * 2.0 + uv2[3] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn controller_gpu_smoke_renders_all_five_entry_points() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut fonts = FontRegistry::new(gpu.dwrite_factory()).expect("FontRegistry");
        let mut shaders = ShaderRegistry::new(&gpu).expect("ShaderRegistry");
        let mut bitmaps = BitmapCache::new(32);

        let mut cfg = WindowConfig::for_role(WindowRole::Overlay, "qs-dl-smoke", 0, 0, 640, 360);
        cfg.visible = false;
        let win = LayerWindow::new(&gpu, cfg).expect("LayerWindow");

        let mut state = ShellState::new(640.0, 360.0);
        state.cava_vis_enabled = true;
        state.cava_edit_mode = true;
        state.set_panel_open(PanelId::Launcher, true);
        state.set_panel_open(PanelId::Wallpaper, true);
        state.app_registry.apps.push(AppEntry {
            id: "smoke-code".into(),
            name: "Visual Studio Code".into(),
            exec: "code.exe".into(),
            workdir: String::new(),
            icon_path: String::new(),
            generic_name: "Code Editor".into(),
            comment: "Editor".into(),
            keywords: vec!["ide".into()],
            categories: vec!["Development".into()],
            terminal: false,
            actions: vec![],
        });

        let mut ctrl = DesktopLaunchController::new();
        let colors = Colors::default();
        let input = InputSnapshot {
            viewport_w: 640.0,
            viewport_h: 360.0,
            dt: 0.016,
            now_secs: 1.5,
            ..Default::default()
        };
        let mut active_focus = None;
        let mut active_drag = None;

        for theme in [ThemeId::Plain, ThemeId::Cyberpunk, ThemeId::Sekiro, ThemeId::Grimoire] {
            state.desktop_theme.theme = theme.id().to_string();
            let draw = win.begin_d2d().expect("begin_d2d");
            draw.clear(Rgba::TRANSPARENT);
            let mut ctx = UiCtx {
                draw: &draw,
                fonts: &mut fonts,
                shaders: &mut shaders,
                bitmaps: &mut bitmaps,
                gpu: &gpu,
                input: &input,
                colors: &colors,
                theme,
                theme_def: theme_for(theme),
                widget_style: widget_style(theme),
                accent: theme_for(theme).accent_of(&colors),
                accent2: theme_for(theme).accent2_of(&colors),
                ui_scale: 1.0,
                active_focus: &mut active_focus,
                active_drag: &mut active_drag,
            };

            ctrl.render_desktop(&mut ctx, &mut state);
            ctrl.render_visualizer(&mut ctx, &mut state);
            ctrl.render_desktop_widgets(&mut ctx, &mut state);
            ctrl.render_launcher(&mut ctx, &mut state);
            ctrl.render_wallpaper_picker(&mut ctx, &mut state);

            win.end_d2d().expect("end_d2d");
            win.present(false).expect("present");
        }
    }
}
