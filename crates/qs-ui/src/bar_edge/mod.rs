//! Bar, BarFrame, 13 bar widgets, BarPet, WorkspaceDisc, and EdgeLine + 13 panes.

pub mod bar;
pub mod disc;
pub mod edgeline;

pub use bar::{
    edge_from_cursor, group_atom, move_atom_to_new_island, render_bar_frame, reorder_island,
    widget_icon, widget_panel_for, AtomHit, AtomLoc, BarDragState, BarPet, BarSide, BarView,
    IslandHit, PetPose,
};
pub use disc::{
    compute_disc_center, corner_hover_zone, corner_inward_angle_deg, disc_corner_anchor,
    gear_cog_points, gris_ring_points, shortest_angle_delta, target_rotation_deg,
    WorkspaceDiscView,
};
pub use edgeline::{
    expanded_strip_rect, indicator_rect, move_pane_to_tab, pane_title, reorder_tab_panel,
    EdgeLineView, ALL_EDGE_PANES,
};

pub(crate) use crate::kit::AxisClipGuard as ClipGuard;

use crate::kit::{InputSnapshot, UiCtx};
use crate::shell_state::ShellState;
use qs_core::config::{BarStyle, ScreenEdge};
use qs_render::{BitmapCache, DrawCtx, FontRegistry, GpuContext, Rect, ShaderRegistry};
use qs_themes::{theme_for, widget_style, CapsMode};

/// Applies the theme's bar capitalization mode to a widget label.
pub fn apply_caps(text: &str, caps: CapsMode) -> String {
    match caps {
        CapsMode::None => text.to_string(),
        CapsMode::AllCaps | CapsMode::SmallCaps => text.to_uppercase(),
    }
}

/// Formats byte/sec throughput compactly for bar and edge-line network displays.
pub fn format_rate(bps: u64) -> String {
    if bps >= 1_048_576 {
        format!("{:.1}M", bps as f64 / 1_048_576.0)
    } else if bps >= 1024 {
        format!("{:.0}K", bps as f64 / 1024.0)
    } else {
        format!("{bps}B")
    }
}

/// Computes the outer Bar surface rectangle on screen for the active edge and `BarStyle`.
pub fn bar_rect(state: &ShellState) -> Rect {
    if state.edge_line.enabled && state.edge_line.minimal {
        return Rect::ZERO;
    }
    if state.bar_settings.style != BarStyle::Floating {
        if let Some(r) = state.bar_reserved_rect {
            if r.w > 1.0 && r.h > 1.0 {
                return r;
            }
        }
    }

    let s = state.ui_scale.max(0.5);
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let bar_size = 42.0 * s;

    if state.bar_settings.style == BarStyle::Floating {
        let inset = (state.bar_settings.float_inset as f32 * s)
            .min(sw * 0.25)
            .min(sh * 0.25);
        let gap = 8.0 * s;
        return match state.bar_layout.edge {
            ScreenEdge::Top => Rect::new(inset, gap, (sw - 2.0 * inset).max(160.0), bar_size),
            ScreenEdge::Bottom => {
                Rect::new(inset, sh - bar_size - gap, (sw - 2.0 * inset).max(160.0), bar_size)
            }
            ScreenEdge::Left => Rect::new(gap, inset, bar_size, (sh - 2.0 * inset).max(160.0)),
            ScreenEdge::Right => {
                Rect::new(sw - bar_size - gap, inset, bar_size, (sh - 2.0 * inset).max(160.0))
            }
        };
    }

    match state.bar_layout.edge {
        ScreenEdge::Top => Rect::new(0.0, 0.0, sw, bar_size),
        ScreenEdge::Bottom => Rect::new(0.0, sh - bar_size, sw, bar_size),
        ScreenEdge::Left => Rect::new(0.0, 0.0, bar_size, sh),
        ScreenEdge::Right => Rect::new(sw - bar_size, 0.0, bar_size, sh),
    }
}

/// Top-level coordinator for Bar, BarFrame, WorkspaceDisc, and EdgeLine surfaces.
#[derive(Debug, Default)]
pub struct BarEdgeController {
    pub bar: BarView,
    pub disc: WorkspaceDiscView,
    pub edgeline: EdgeLineView,
    pub active_focus: Option<String>,
    pub active_drag: Option<String>,
}

impl BarEdgeController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances all bar, workspace-disc, and edge-line animations. Returns `true` if redraw is needed.
    pub fn step(&mut self, state: &ShellState, dt: f32, now_secs: f64) -> bool {
        let b = self.bar.step(state, dt);
        let d = self.disc.step(state, dt, now_secs);
        let e = self.edgeline.step(state, dt, now_secs);
        b || d || e
    }

    fn make_ctx<'a>(
        active_focus: &'a mut Option<String>,
        active_drag: &'a mut Option<String>,
        colors: &'a qs_core::color::Colors,
        theme: qs_themes::ThemeId,
        accent: qs_core::color::Rgba,
        accent2: qs_core::color::Rgba,
        ui_scale: f32,
        draw: &'a DrawCtx,
        fonts: &'a mut FontRegistry,
        shaders: &'a mut ShaderRegistry,
        bitmaps: &'a mut BitmapCache,
        gpu: &'a GpuContext,
        input: &'a InputSnapshot,
    ) -> UiCtx<'a> {
        UiCtx {
            draw,
            fonts,
            shaders,
            bitmaps,
            gpu,
            input,
            colors,
            theme,
            theme_def: theme_for(theme),
            widget_style: widget_style(theme),
            accent,
            accent2,
            ui_scale: ui_scale.max(0.5),
            active_focus,
            active_drag,
        }
    }

    pub fn render_bar(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        let mut ctx = Self::make_ctx(
            &mut self.active_focus,
            &mut self.active_drag,
            &colors,
            theme,
            accent,
            accent2,
            ui_scale,
            draw,
            fonts,
            shaders,
            bitmaps,
            gpu,
            input,
        );
        self.bar.render(&mut ctx, state);
    }

    pub fn render_bar_frame(
        &mut self,
        state: &ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let theme = state.active_theme_id();
        let mut ctx = Self::make_ctx(
            &mut self.active_focus,
            &mut self.active_drag,
            &state.colors,
            theme,
            state.active_accent(),
            state.active_accent2(),
            state.ui_scale,
            draw,
            fonts,
            shaders,
            bitmaps,
            gpu,
            input,
        );
        render_bar_frame(&mut ctx, state);
    }

    pub fn render_disc(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        let mut ctx = Self::make_ctx(
            &mut self.active_focus,
            &mut self.active_drag,
            &colors,
            theme,
            accent,
            accent2,
            ui_scale,
            draw,
            fonts,
            shaders,
            bitmaps,
            gpu,
            input,
        );
        self.disc.render(&mut ctx, state);
    }

    pub fn render_edgeline(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let ui_scale = state.ui_scale;
        let mut ctx = Self::make_ctx(
            &mut self.active_focus,
            &mut self.active_drag,
            &colors,
            theme,
            accent,
            accent2,
            ui_scale,
            draw,
            fonts,
            shaders,
            bitmaps,
            gpu,
            input,
        );
        self.edgeline.render(&mut ctx, state);
    }

    pub fn render_all(
        &mut self,
        state: &mut ShellState,
        draw: &DrawCtx,
        fonts: &mut FontRegistry,
        shaders: &mut ShaderRegistry,
        bitmaps: &mut BitmapCache,
        gpu: &GpuContext,
        input: &InputSnapshot,
    ) {
        self.render_bar_frame(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_bar(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_disc(state, draw, fonts, shaders, bitmaps, gpu, input);
        self.render_edgeline(state, draw, fonts, shaders, bitmaps, gpu, input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qs_core::config::BarStyle;
    use qs_render::BitmapCache;

    #[test]
    fn bar_rect_respects_edge_and_floating_and_minimal() {
        let mut state = ShellState::new(1366.0, 768.0);
        state.bar_settings.style = BarStyle::Strip;
        state.bar_layout.edge = ScreenEdge::Top;
        let r = bar_rect(&state);
        assert_eq!(r.y, 0.0);
        assert_eq!(r.w, 1366.0);
        assert!(r.h > 30.0);

        state.bar_settings.style = BarStyle::Floating;
        let rf = bar_rect(&state);
        assert!(rf.x > 0.0 && rf.w < 1366.0 && rf.y > 0.0);

        state.edge_line.enabled = true;
        state.edge_line.minimal = true;
        assert_eq!(bar_rect(&state), Rect::ZERO);
    }

    #[test]
    fn caps_and_rate_formatting() {
        assert_eq!(apply_caps("Sys", CapsMode::None), "Sys");
        assert_eq!(apply_caps("Sys", CapsMode::AllCaps), "SYS");
        assert_eq!(apply_caps("Sys", CapsMode::SmallCaps), "SYS");
        assert_eq!(format_rate(512), "512B");
        assert_eq!(format_rate(4096), "4K");
        assert_eq!(format_rate(2_097_152), "2.0M");
    }

    #[test]
    fn bar_edge_controller_smoke_renders_on_gpu() {
        use qs_render::{LayerWindow, WindowConfig, WindowRole};

        let gpu = GpuContext::new().expect("GpuContext::new");
        let mut fonts = FontRegistry::new(gpu.dwrite_factory()).expect("FontRegistry");
        let mut shaders = ShaderRegistry::new(&gpu).expect("ShaderRegistry");
        let mut bitmaps = BitmapCache::new(16);
        let mut ctrl = BarEdgeController::new();
        let mut state = ShellState::new(1366.0, 768.0);
        state.edge_line_open = true;
        state.bar_settings.style = BarStyle::Frame;
        let _ = ctrl.step(&state, 0.016, 1.0);
        let input = InputSnapshot {
            viewport_w: 1366.0,
            viewport_h: 768.0,
            dt: 0.016,
            now_secs: 1.0,
            ..Default::default()
        };

        let mut wcfg = WindowConfig::for_role(WindowRole::Overlay, "qs-bar-smoke", 0, 0, 1366, 768);
        wcfg.visible = false;
        let win = LayerWindow::new(&gpu, wcfg).expect("LayerWindow");
        {
            let draw = win.begin_d2d().expect("begin_d2d");
            draw.clear(qs_core::color::Rgba::TRANSPARENT);
            ctrl.render_all(&mut state, &draw, &mut fonts, &mut shaders, &mut bitmaps, &gpu, &input);
        }
        win.end_d2d().expect("end_d2d");
        win.present(false).expect("present");
    }
}
