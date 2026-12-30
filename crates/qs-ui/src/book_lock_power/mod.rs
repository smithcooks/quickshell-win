//! Customizer 3D Book (17 spreads), LockScreen (17 themes) + LockThemesPanel,
//! PowerMenu (18 scenes), Panorama, Expose, WindowSwitcher, and KeybindsPanel.

pub mod customizer;
pub mod lockscreen;
pub mod power;
pub mod workspaces_view;

pub use customizer::{
    ChapterDef, CustomizerView, SpreadDef, CUSTOMIZER_CHAPTERS, CUSTOMIZER_SPREADS,
};
pub use lockscreen::{LockScreenView, LockThemesPanel, TrophyDef, TROPHY_DEFS};
pub use power::PowerMenuView;
pub use workspaces_view::{
    ExposeView, KeybindsPanel, KeycapDef, KeybindEntry, PanoramaView, WindowSwitcherView,
};

use crate::kit::UiCtx;
use crate::shell_state::{PanelId, ShellState};
use qs_core::color::{Colors, Rgba};
use qs_core::paths::AppPaths;
use qs_render::{
    ConstantBuffer, GpuContext, GridMesh, OffscreenTarget, Rect, ShaderRegistry,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1, ID2D1DeviceContext,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows_core::Interface;

/// Shared offscreen D3D11 + Direct2D target pairing `OffscreenTarget` (RTV/SRV/target) with a
/// source-drawable `ID2D1Bitmap1` (`D2D1_BITMAP_OPTIONS_NONE`) for zero-copy compositing in `DrawCtx`.
pub(crate) struct ShaderSurface {
    pub target: OffscreenTarget,
    pub drawable: ID2D1Bitmap1,
}

/// Manages cached GPU offscreen targets, constant buffers, the `44×6` page-turn `GridMesh`,
/// fallback wallpaper SRV, and a scratch D2D context for rendering offscreen card/page textures.
pub(crate) struct ShaderSurfacePool {
    surfaces: HashMap<String, ShaderSurface>,
    cbuffers: HashMap<&'static str, ConstantBuffer>,
    page_turn_mesh: Option<GridMesh>,
    scratch_d2d: Option<ID2D1DeviceContext>,
    scratch_brush: Option<ID2D1SolidColorBrush>,
    fallback_wall: Option<(
        windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
        ID3D11ShaderResourceView,
        String,
    )>,
    failed_shaders: HashSet<String>,
}

impl Default for ShaderSurfacePool {
    fn default() -> Self {
        Self::new()
    }
}

impl ShaderSurfacePool {
    pub fn new() -> Self {
        Self {
            surfaces: HashMap::new(),
            cbuffers: HashMap::new(),
            page_turn_mesh: None,
            scratch_d2d: None,
            scratch_brush: None,
            fallback_wall: None,
            failed_shaders: HashSet::new(),
        }
    }

    /// Compiles a single shader file on demand (`<stem>.hlsl`), caching missing/broken stems
    /// so we never stall the UI thread compiling all 87 shaders at once.
    pub fn clear(&mut self) {
        self.surfaces.clear();
        self.cbuffers.clear();
        self.page_turn_mesh = None;
        self.scratch_d2d = None;
        self.scratch_brush = None;
        self.fallback_wall = None;
    }

    pub fn ensure_shader_file(
        &mut self,
        shaders: &mut ShaderRegistry,
        paths: &AppPaths,
        stem: &str,
        needs_vs: bool,
    ) -> bool {
        if shaders.has_ps(stem) && (!needs_vs || shaders.has_vs(stem)) {
            return true;
        }
        if self.failed_shaders.contains(stem) {
            return false;
        }
        let candidate_dirs = [
            paths.assets_dir.join("shaders"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("assets")
                .join("shaders"),
        ];
        let fname = format!("{stem}.hlsl");
        for dir in candidate_dirs {
            let path = dir.join(&fname);
            if path.is_file() {
                let res = if needs_vs {
                    shaders.load_shader_pair(stem, &path)
                } else {
                    shaders.load_ps_file(stem, &path, "PSMain")
                };
                if res.is_ok() {
                    return true;
                }
            }
        }
        self.failed_shaders.insert(stem.to_string());
        false
    }

    pub fn ensure_shaders(&mut self, shaders: &mut ShaderRegistry, paths: &AppPaths) {
        let _ = self.ensure_shader_file(shaders, paths, "book_paper", false);
        let _ = self.ensure_shader_file(shaders, paths, "page_turn", true);
    }

    pub fn ensure_surface(
        &mut self,
        gpu: &GpuContext,
        slot: &str,
        width: u32,
        height: u32,
    ) -> Option<&ShaderSurface> {
        let w = width.max(1);
        let h = height.max(1);
        let needs_create = match self.surfaces.get(slot) {
            Some(s) => s.target.width != w || s.target.height != h,
            None => true,
        };
        if needs_create {
            let target = gpu.create_offscreen_target(w, h).ok()?;
            let dxgi_surface: IDXGISurface = target.texture.cast().ok()?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: Default::default(),
            };
            let drawable = unsafe {
                gpu.d2d_context()
                    .CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&props))
                    .ok()?
            };
            self.surfaces
                .insert(slot.to_string(), ShaderSurface { target, drawable });
        }
        self.surfaces.get(slot)
    }

    pub fn get_surface(&self, slot: &str) -> Option<&ShaderSurface> {
        self.surfaces.get(slot)
    }

    pub fn ensure_cbuffer<T: Copy>(
        &mut self,
        gpu: &GpuContext,
        key: &'static str,
        data: &T,
    ) -> Option<&ConstantBuffer> {
        let size = std::mem::size_of::<T>() as u32;
        let aligned = ((size.max(16) + 15) / 16) * 16;
        let needs_new = match self.cbuffers.get(key) {
            Some(cb) => cb.byte_width() < aligned,
            None => true,
        };
        if needs_new {
            let cb = ConstantBuffer::new(gpu.d3d_device(), aligned).ok()?;
            self.cbuffers.insert(key, cb);
        }
        let cb = self.cbuffers.get(key)?;
        cb.update(gpu.d3d_context(), data).ok()?;
        Some(cb)
    }

    pub fn ensure_page_turn_mesh(&mut self, gpu: &GpuContext) -> Option<&GridMesh> {
        if self.page_turn_mesh.is_none() {
            self.page_turn_mesh = GridMesh::page_turn(gpu.d3d_device()).ok();
        }
        self.page_turn_mesh.as_ref()
    }

    /// Ensures a procedural 64×64 gradient wallpaper SRV when no wallpaper image file is loaded.
    pub fn fallback_wall_srv(
        &mut self,
        gpu: &GpuContext,
        colors: &Colors,
    ) -> Option<ID3D11ShaderResourceView> {
        let sig = format!("{}:{}", colors.background, colors.primary_container);
        let rebuild = match &self.fallback_wall {
            Some((_, _, prev)) => prev != &sig,
            None => true,
        };
        if rebuild {
            let bg = colors.role("surface_container_lowest");
            let mid = colors.role("primary_container");
            let hi = colors.role("tertiary_container");
            let w = 64u32;
            let h = 64u32;
            let mut pixels = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                let fy = y as f32 / (h - 1) as f32;
                for x in 0..w {
                    let fx = x as f32 / (w - 1) as f32;
                    let c = bg.lerp(mid, (fx * 0.6 + fy * 0.4).clamp(0.0, 1.0))
                        .lerp(hi, ((1.0 - fx) * fy * 0.45).clamp(0.0, 1.0));
                    pixels.push((c.b.clamp(0.0, 1.0) * 255.0) as u8);
                    pixels.push((c.g.clamp(0.0, 1.0) * 255.0) as u8);
                    pixels.push((c.r.clamp(0.0, 1.0) * 255.0) as u8);
                    pixels.push(255);
                }
            }
            let decoded = qs_render::DecodedImage {
                width: w,
                height: h,
                stride: w * 4,
                pixels,
            };
            let (tex, srv) = gpu.srv_from_decoded(&decoded).ok()?;
            self.fallback_wall = Some((tex, srv, sig));
        }
        self.fallback_wall.as_ref().map(|(_, s, _)| s.clone())
    }

    pub fn resolve_wallpaper_srv(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
    ) -> Option<ID3D11ShaderResourceView> {
        let ptr_path = state.paths.current_wallpaper_pointer();
        if let Ok(raw) = std::fs::read_to_string(&ptr_path) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let wp_path = PathBuf::from(trimmed);
                if wp_path.is_file() {
                    if let Ok(entry) = ctx.bitmaps.get_or_load_file_with_srv(ctx.gpu, &wp_path) {
                        if let Some(srv) = &entry.srv {
                            return Some(srv.clone());
                        }
                    }
                }
            }
        }
        if let Some(first) = state.local_wallpapers.first() {
            if let Ok(entry) = ctx.bitmaps.get_or_load_file_with_srv(ctx.gpu, first) {
                if let Some(srv) = &entry.srv {
                    return Some(srv.clone());
                }
            }
        }
        self.fallback_wall_srv(ctx.gpu, &state.colors)
    }

    /// Runs a fullscreen pixel shader into `slot` and draws the result into `ctx.draw` at `dst_rect`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_shader_quad<T: Copy>(
        &mut self,
        ctx: &mut UiCtx<'_>,
        paths: &AppPaths,
        slot: &str,
        cb_key: &'static str,
        dst_rect: Rect,
        ps_name: &str,
        uniforms: &T,
        srvs: &[Option<&ID3D11ShaderResourceView>],
        opacity: f32,
    ) -> bool {
        if dst_rect.w < 2.0 || dst_rect.h < 2.0 || opacity <= 0.005 {
            return false;
        }
        if !self.ensure_shader_file(ctx.shaders, paths, ps_name, false) {
            return false;
        }
        let w = dst_rect.w.round().clamp(4.0, 2048.0) as u32;
        let h = dst_rect.h.round().clamp(4.0, 2048.0) as u32;
        if self.ensure_surface(ctx.gpu, slot, w, h).is_none() {
            return false;
        }
        if self.ensure_cbuffer(ctx.gpu, cb_key, uniforms).is_none() {
            return false;
        }
        let rtv = self.surfaces[slot].target.rtv.clone();
        let cb = self.cbuffers[cb_key].clone();
        ctx.shaders.clear_rtv(&rtv, Rgba::TRANSPARENT);
        if ctx
            .shaders
            .draw_fullscreen_quad(&rtv, (w as f32, h as f32), None, ps_name, Some(&cb), srvs, true)
            .is_err()
        {
            return false;
        }
        ctx.draw
            .draw_bitmap(&self.surfaces[slot].drawable, dst_rect, None, opacity);
        true
    }

    /// Runs a fullscreen pixel shader into `slot` WITHOUT compositing onto `ctx.draw`, leaving the
    /// `OffscreenTarget` ready for downstream passes (e.g. `frontTex`/`backTex` for `page_turn.hlsl`).
    pub fn render_shader_offscreen<T: Copy>(
        &mut self,
        ctx: &mut UiCtx<'_>,
        paths: &AppPaths,
        slot: &str,
        cb_key: &'static str,
        width: u32,
        height: u32,
        ps_name: &str,
        uniforms: &T,
        srvs: &[Option<&ID3D11ShaderResourceView>],
    ) -> bool {
        if !self.ensure_shader_file(ctx.shaders, paths, ps_name, false) {
            return false;
        }
        if self.ensure_surface(ctx.gpu, slot, width, height).is_none() {
            return false;
        }
        if self.ensure_cbuffer(ctx.gpu, cb_key, uniforms).is_none() {
            return false;
        }
        let rtv = self.surfaces[slot].target.rtv.clone();
        let cb = self.cbuffers[cb_key].clone();
        ctx.shaders.clear_rtv(&rtv, Rgba::TRANSPARENT);
        ctx.shaders
            .draw_fullscreen_quad(
                &rtv,
                (width.max(1) as f32, height.max(1) as f32),
                None,
                ps_name,
                Some(&cb),
                srvs,
                true,
            )
            .is_ok()
    }

    /// Paints simple rectangles and text onto an offscreen surface via a dedicated D2D context
    /// so D3D11 shaders like `page_turn.hlsl` and `panorama.hlsl` sample rich UI cards.
    pub fn paint_surface_d2d<F>(&mut self, gpu: &GpuContext, slot: &str, paint: F) -> bool
    where
        F: FnOnce(&ID2D1DeviceContext, &ID2D1SolidColorBrush, f32, f32),
    {
        let Some(surf) = self.surfaces.get(slot) else {
            return false;
        };
        let target_bmp = surf.target.d2d_bitmap.clone();
        let w = surf.target.width as f32;
        let h = surf.target.height as f32;

        if self.scratch_d2d.is_none() {
            let Ok(d2d) = gpu.create_d2d_context() else {
                return false;
            };
            let white = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            };
            let Ok(brush) = (unsafe { d2d.CreateSolidColorBrush(&white, None) }) else {
                return false;
            };
            self.scratch_d2d = Some(d2d);
            self.scratch_brush = Some(brush);
        }

        let (Some(d2d), Some(brush)) = (&self.scratch_d2d, &self.scratch_brush) else {
            return false;
        };
        unsafe {
            d2d.SetTarget(&target_bmp);
            d2d.BeginDraw();
            paint(d2d, brush, w, h);
            let res = d2d.EndDraw(None, None);
            d2d.SetTarget(None);
            res.is_ok()
        }
    }
}

pub(crate) fn d2d_fill_rect(
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    r: Rect,
    c: Rgba,
) {
    if r.w <= 0.0 || r.h <= 0.0 || c.a <= 0.001 {
        return;
    }
    let col = D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    };
    let dr = D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    };
    unsafe {
        brush.SetColor(&col);
        d2d.FillRectangle(&dr, brush);
    }
}

pub(crate) fn d2d_stroke_rect(
    d2d: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    r: Rect,
    c: Rgba,
    stroke: f32,
) {
    if r.w <= 0.0 || r.h <= 0.0 || c.a <= 0.001 {
        return;
    }
    let col = D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    };
    let dr = D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    };
    unsafe {
        brush.SetColor(&col);
        d2d.DrawRectangle(&dr, brush, stroke, None);
    }
}

/// Top-level controller coordinating Customizer Book, LockScreen + LockThemesPanel,
/// PowerMenu, Panorama, Expose, WindowSwitcher, and KeybindsPanel.
pub struct BookLockPowerController {
    pool: ShaderSurfacePool,
    pub customizer: CustomizerView,
    pub lockscreen: LockScreenView,
    pub lock_themes: LockThemesPanel,
    pub power: PowerMenuView,
    pub panorama: PanoramaView,
    pub expose: ExposeView,
    pub window_switcher: WindowSwitcherView,
    pub keybinds: KeybindsPanel,
}

impl Default for BookLockPowerController {
    fn default() -> Self {
        Self::new()
    }
}

impl BookLockPowerController {
    pub fn new() -> Self {
        Self {
            pool: ShaderSurfacePool::new(),
            customizer: CustomizerView::new(),
            lockscreen: LockScreenView::new(),
            lock_themes: LockThemesPanel::new(),
            power: PowerMenuView::new(),
            panorama: PanoramaView::new(),
            expose: ExposeView::new(),
            window_switcher: WindowSwitcherView::new(),
            keybinds: KeybindsPanel::new(),
        }
    }

    pub fn is_animating(&self) -> bool {
        self.customizer.is_animating()
            || self.lockscreen.is_animating()
            || self.power.is_animating()
            || self.panorama.is_animating()
    }

    pub fn render_customizer(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        self.customizer.render(ctx, state, &mut self.pool, area);
    }

    pub fn render_lockscreen(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        self.lockscreen.render(ctx, state, &mut self.pool, area);
    }

    pub fn render_lock_themes_panel(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        if state.is_open(PanelId::ThemesLock) {
            self.lock_themes.sync_from_open_panels(state);
        } else if state.is_open(PanelId::ThemesWidgets) {
            self.lock_themes.sync_from_open_panels(state);
        } else if state.is_open(PanelId::ThemesDesktop) {
            self.lock_themes.sync_from_open_panels(state);
        }
        self.lock_themes.render(ctx, state, &mut self.pool, area);
    }

    pub fn render_power_menu(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        self.power.render(ctx, state, &mut self.pool, area);
    }

    pub fn render_panorama(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        if state.panorama_cfg.view == "grid" {
            self.expose.render(ctx, state, area);
        } else {
            self.panorama.render(ctx, state, &mut self.pool, area);
        }
    }

    pub fn render_expose(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        self.expose.render(ctx, state, area);
    }

    pub fn release_idle_surfaces(&mut self) {
        self.pool.clear();
    }

    pub fn render_window_switcher(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        self.window_switcher.render(ctx, state, area);
    }

    pub fn render_keybinds(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
    ) {
        self.keybinds.render(ctx, state, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::InputSnapshot;
    use qs_render::{BitmapCache, FontRegistry, LayerWindow, WindowConfig, WindowRole};
    use qs_themes::{theme_for, widget_style};

    #[test]
    fn book_lock_power_controller_smoke_renders_all_views_on_gpu() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut fonts = FontRegistry::new(gpu.dwrite_factory()).expect("FontRegistry");
        let mut shaders = ShaderRegistry::new(&gpu).expect("ShaderRegistry");
        let mut bitmaps = BitmapCache::new(16);
        let mut state = ShellState::new(1366.0, 768.0);
        let mut ctrl = BookLockPowerController::new();

        let mut wcfg = WindowConfig::for_role(WindowRole::Overlay, "qs-blp-smoke", 0, 0, 1366, 768);
        wcfg.visible = false;
        let win = LayerWindow::new(&gpu, wcfg).expect("LayerWindow");

        let input = InputSnapshot {
            viewport_w: 1366.0,
            viewport_h: 768.0,
            dt: 1.0 / 60.0,
            now_secs: 1.25,
            ..Default::default()
        };
        let area = Rect::new(0.0, 0.0, 1366.0, 768.0);

        {
            let draw = win.begin_d2d().expect("begin_d2d");
            let mut active_focus = None;
            let mut active_drag = None;
            let colors = state.colors.clone();
            let theme = state.active_theme_id();
            let accent = state.active_accent();
            let accent2 = state.active_accent2();
            let mut ui = UiCtx {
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
                accent,
                accent2,
                ui_scale: 1.0,
                active_focus: &mut active_focus,
                active_drag: &mut active_drag,
            };

            ctrl.render_customizer(&mut ui, &mut state, area);
            ctrl.render_lock_themes_panel(&mut ui, &mut state, Rect::new(120.0, 80.0, 820.0, 560.0));
            ctrl.render_lockscreen(&mut ui, &mut state, area);
            ctrl.render_power_menu(&mut ui, &mut state, area);
            ctrl.render_panorama(&mut ui, &mut state, area);
            ctrl.render_expose(&mut ui, &mut state, area);
            ctrl.render_window_switcher(&mut ui, &mut state, area);
            ctrl.render_keybinds(&mut ui, &mut state, area);
        }
        win.end_d2d().expect("end_d2d");
        win.present(false).expect("present");
    }
}
