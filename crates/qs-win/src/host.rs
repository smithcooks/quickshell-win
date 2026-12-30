//! Multi-surface DirectComposition / Direct2D / D3D11 host daemon, lazy overlay lifecycle,
//! input translation, IPC bridge, and lockscreen standalone preview runner.

use crate::hotkeys::HotkeyRegistry;
use crate::tray::{HostMsg, SingleInstanceGuard, TrayCommand, TrayHost};
use qs_core::color::Rgba;
use qs_core::config::ScreenEdge;
use qs_core::ipc::{IpcRequest, IpcResponse};
use qs_render::{
    wait_and_pump_events, AppBarEdge, BitmapCache, FontRegistry, FrameScheduler, GpuContext,
    LayerWindow, MouseButton, Point, Rect, RenderError, ShaderRegistry, WindowConfig, WindowEvent,
    WindowRole, ZOrder,
};
use qs_services::ipc_server::IpcServer;
use qs_themes::{strip_style, theme_for, FramePieceRole, ThemeId};
use qs_ui::bar_edge::{
    bar_rect, compute_disc_center, disc_corner_anchor, expanded_strip_rect, indicator_rect,
    BarEdgeController,
};
use qs_ui::book_lock_power::BookLockPowerController;
use qs_ui::desktop_launch::DesktopLaunchController;
use qs_ui::panels_media_ai::PanelsMediaAiController;
use qs_ui::shell_state::{PanelId, ShellAction, ShellState};
use qs_ui::InputSnapshot;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, VK_CONTROL, VK_LBUTTON, VK_MENU, VK_SHIFT,
};

const TRANSIENT_IDLE_TEARDOWN: Duration = Duration::from_millis(600);
const FRAME_ROLE_ORDER: [FramePieceRole; 3] = [
    FramePieceRole::Far,
    FramePieceRole::Start,
    FramePieceRole::End,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IntRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl IntRect {
    fn from_rect(r: Rect, mon_w: f32, mon_h: f32, mon_x: i32, mon_y: i32) -> Self {
        let x0 = r.x.floor().clamp(0.0, (mon_w - 1.0).max(0.0));
        let y0 = r.y.floor().clamp(0.0, (mon_h - 1.0).max(0.0));
        let x1 = r.right().ceil().clamp(x0 + 1.0, mon_w.max(1.0));
        let y1 = r.bottom().ceil().clamp(y0 + 1.0, mon_h.max(1.0));
        Self {
            x: mon_x + x0 as i32,
            y: mon_y + y0 as i32,
            w: ((x1 - x0) as u32).max(1),
            h: ((y1 - y0) as u32).max(1),
        }
    }
}

struct SurfaceSlot {
    window: LayerWindow,
    bounds: IntRect,
    hovered: bool,
    mouse_local: Point,
    prev_mouse_screen: Point,
    left_down: bool,
    left_pressed: bool,
    left_released: bool,
    right_pressed: bool,
    middle_pressed: bool,
    wheel_delta: f32,
    keys_pressed: Vec<u16>,
    chars_typed: Vec<char>,
    needs_redraw: bool,
}

impl SurfaceSlot {
    fn new(gpu: &GpuContext, mut cfg: WindowConfig) -> Result<Self, String> {
        cfg.width = cfg.width.max(1);
        cfg.height = cfg.height.max(1);
        let bounds = IntRect {
            x: cfg.x,
            y: cfg.y,
            w: cfg.width,
            h: cfg.height,
        };
        let window = LayerWindow::new(gpu, cfg).map_err(|e| format!("LayerWindow::new: {e}"))?;
        Ok(Self {
            window,
            bounds,
            hovered: false,
            mouse_local: Point::new(-10_000.0, -10_000.0),
            prev_mouse_screen: Point::new(-10_000.0, -10_000.0),
            left_down: false,
            left_pressed: false,
            left_released: false,
            right_pressed: false,
            middle_pressed: false,
            wheel_delta: 0.0,
            keys_pressed: Vec::new(),
            chars_typed: Vec::new(),
            needs_redraw: true,
        })
    }

    fn sync_bounds(&mut self, next: IntRect) {
        if self.bounds != next {
            if self
                .window
                .set_bounds(next.x, next.y, next.w, next.h)
                .is_ok()
            {
                self.bounds = next;
                self.needs_redraw = true;
            }
        }
    }

    fn clear_edge_inputs(&mut self) {
        self.left_pressed = false;
        self.left_released = false;
        self.right_pressed = false;
        self.middle_pressed = false;
        self.wheel_delta = 0.0;
        self.keys_pressed.clear();
        self.chars_typed.clear();
    }

    /// Accumulates incoming Win32 events without wiping unconsumed clicks/keys.
    fn pump_events(
        &mut self,
        allow_focus_keys: bool,
        bar_reserved_rect: Option<&mut Option<Rect>>,
        mon_x: i32,
        mon_y: i32,
    ) -> (bool, bool, bool) {
        let mut interacted = false;
        let mut display_changed = false;
        let mut close_requested = false;

        if self.left_down && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 } {
            self.left_down = false;
            self.left_released = true;
            interacted = true;
        }

        if self.window.take_needs_redraw() {
            self.needs_redraw = true;
        }

        let mut appbar_ref = bar_reserved_rect;
        for ev in self.window.drain_events() {
            match ev {
                WindowEvent::MouseMove(p) => {
                    self.hovered = true;
                    self.mouse_local = p;
                    interacted = true;
                }
                WindowEvent::MouseLeave => {
                    self.hovered = false;
                    self.mouse_local = Point::new(-10_000.0, -10_000.0);
                    interacted = true;
                }
                WindowEvent::MouseDown { button, pos } => {
                    self.hovered = true;
                    self.mouse_local = pos;
                    interacted = true;
                    match button {
                        MouseButton::Left => {
                            self.left_down = true;
                            self.left_pressed = true;
                            if allow_focus_keys {
                                self.window.focus();
                            }
                        }
                        MouseButton::Right => self.right_pressed = true,
                        MouseButton::Middle => self.middle_pressed = true,
                    }
                }
                WindowEvent::MouseUp { button, pos } => {
                    self.mouse_local = pos;
                    interacted = true;
                    if button == MouseButton::Left {
                        self.left_down = false;
                        self.left_released = true;
                    }
                }
                WindowEvent::MouseWheel { delta, pos } => {
                    self.hovered = true;
                    self.mouse_local = pos;
                    self.wheel_delta += delta;
                    interacted = true;
                }
                WindowEvent::KeyDown(vk) => {
                    self.keys_pressed.push(vk);
                    interacted = true;
                }
                WindowEvent::KeyUp(_) => {
                    interacted = true;
                }
                WindowEvent::Char(ch) => {
                    self.chars_typed.push(ch);
                    interacted = true;
                }
                WindowEvent::Resized(w, h) => {
                    let _ = self.window.resize(w, h);
                    self.bounds.w = w.max(1);
                    self.bounds.h = h.max(1);
                    self.needs_redraw = true;
                }
                WindowEvent::Moved(x, y) => {
                    self.bounds.x = x;
                    self.bounds.y = y;
                }
                WindowEvent::DpiChanged(_) | WindowEvent::DisplayChanged => {
                    display_changed = true;
                    self.needs_redraw = true;
                }
                WindowEvent::AppBarPosChanged => {
                    if let Ok(Some(r)) = self.window.refresh_appbar() {
                        self.bounds = IntRect {
                            x: r.x as i32,
                            y: r.y as i32,
                            w: r.w.max(1.0) as u32,
                            h: r.h.max(1.0) as u32,
                        };
                        if let Some(slot_ref) = appbar_ref.as_deref_mut() {
                            *slot_ref = Some(Rect::new(
                                r.x - mon_x as f32,
                                r.y - mon_y as f32,
                                r.w,
                                r.h,
                            ));
                        }
                    }
                    self.needs_redraw = true;
                }
                WindowEvent::CloseRequested => {
                    close_requested = true;
                }
            }
        }

        if interacted {
            self.needs_redraw = true;
        }
        (interacted, display_changed, close_requested)
    }

    fn build_input(
        &mut self,
        mon_x: i32,
        mon_y: i32,
        mon_w: f32,
        mon_h: f32,
        dt: f32,
        now_secs: f64,
    ) -> InputSnapshot {
        let (mx, my) = if self.hovered || self.left_down {
            (
                (self.bounds.x - mon_x) as f32 + self.mouse_local.x,
                (self.bounds.y - mon_y) as f32 + self.mouse_local.y,
            )
        } else {
            (-10_000.0, -10_000.0)
        };
        let prev = self.prev_mouse_screen;
        self.prev_mouse_screen = Point::new(mx, my);

        let (ctrl, shift, alt) = modifier_state();
        InputSnapshot {
            mouse_x: mx,
            mouse_y: my,
            prev_mouse_x: prev.x,
            prev_mouse_y: prev.y,
            left_down: self.left_down,
            left_pressed: self.left_pressed,
            left_released: self.left_released,
            right_pressed: self.right_pressed,
            middle_pressed: self.middle_pressed,
            wheel_delta: self.wheel_delta,
            keys_pressed: self.keys_pressed.clone(),
            chars_typed: self.chars_typed.clone(),
            ctrl,
            shift,
            alt,
            dt,
            now_secs,
            viewport_w: mon_w,
            viewport_h: mon_h,
        }
    }
}

fn modifier_state() -> (bool, bool, bool) {
    unsafe {
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let alt = GetKeyState(VK_MENU.0 as i32) < 0;
        (ctrl, shift, alt)
    }
}

/// Computes compact screen-space bounds for the corner WorkspaceDisc and hover popup.
/// Uses stable expanded corner bounds while animating/hovered to avoid per-frame ResizeBuffers churn.
pub fn disc_surface_rect(
    state: &ShellState,
    disc: &qs_ui::bar_edge::WorkspaceDiscView,
) -> Rect {
    let s = state.ui_scale.max(0.5);
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let cfg = &state.disc_config;
    let insets = state.reserve_insets();
    let (ax, ay, sx, sy) = disc_corner_anchor(cfg.corner, insets, sw, sh);
    let disc_r = cfg.disc_radius as f32 * s;
    let animating_or_active =
        disc.open_progress > 0.01 || disc.hovered_chamber.is_some() || disc.last_popup_rect.w > 1.0;

    let (min_x, min_y, max_x, max_y) = if animating_or_active {
        let span_x = (disc_r * 2.4 + 260.0 * s).min(sw * 0.6);
        let span_y = (disc_r * 2.4 + 240.0 * s).min(sh * 0.65);
        let rx0 = if sx > 0.0 { ax - 24.0 * s } else { ax - span_x };
        let rx1 = if sx > 0.0 { ax + span_x } else { ax + 24.0 * s };
        let ry0 = if sy > 0.0 { ay - 24.0 * s } else { ay - span_y };
        let ry1 = if sy > 0.0 { ay + span_y } else { ay + 24.0 * s };
        (rx0, ry0, rx1, ry1)
    } else {
        let center =
            compute_disc_center(cfg, insets, sw, sh, s, disc.reveal_progress, disc.open_progress);
        let r_pad = disc_r + 28.0 * s;
        (
            (center.x - r_pad).min(ax - 56.0 * s),
            (center.y - r_pad).min(ay - 56.0 * s),
            (center.x + r_pad).max(ax + 56.0 * s),
            (center.y + r_pad).max(ay + 56.0 * s),
        )
    };

    let mut union = Rect::new(min_x, min_y, max_x - min_x, max_y - min_y);
    if disc.last_popup_rect.w > 1.0 && disc.last_popup_rect.h > 1.0 {
        union = union_rects(union, disc.last_popup_rect.inset(-10.0 * s, -10.0 * s));
    }

    let x = union.x.clamp(0.0, (sw - 32.0).max(0.0));
    let y = union.y.clamp(0.0, (sh - 32.0).max(0.0));
    let right = union.right().clamp(x + 32.0, sw);
    let bottom = union.bottom().clamp(y + 32.0, sh);
    Rect::new(x, y, right - x, bottom - y)
}

/// Computes stable screen-space bounds for EdgeLine without per-frame ResizeBuffers churn during morphing.
pub fn edgeline_surface_rect(
    state: &ShellState,
    edgeline: &qs_ui::bar_edge::EdgeLineView,
) -> Rect {
    let s = state.ui_scale.max(0.5);
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let ind = indicator_rect(state);
    let mut union = ind.inset(-6.0 * s, -6.0 * s);

    if state.edge_line_open || edgeline.open_progress > 0.01 {
        let exp = expanded_strip_rect(state).inset(-14.0 * s, -14.0 * s);
        union = union_rects(union, exp);
    } else if edgeline.peek_progress > 0.01 {
        let peek_box = if edgeline.last_peek_rect.w > 1.0 {
            edgeline.last_peek_rect.inset(-16.0 * s, -16.0 * s)
        } else {
            Rect::new(
                ind.center().x - 140.0 * s,
                ind.center().y - 54.0 * s,
                280.0 * s,
                108.0 * s,
            )
        };
        union = union_rects(union, peek_box);
    }

    let x = union.x.clamp(0.0, (sw - 8.0).max(0.0));
    let y = union.y.clamp(0.0, (sh - 8.0).max(0.0));
    let right = union.right().clamp(x + 8.0, sw);
    let bottom = union.bottom().clamp(y + 8.0, sh);
    Rect::new(x, y, right - x, bottom - y)
}

pub fn osd_surface_rect(state: &ShellState) -> Rect {
    let s = state.ui_scale.max(0.5);
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let (_, bottom_in, _, _) = state.reserve_insets();
    let w = (360.0 * s).min(sw);
    let h = (92.0 * s).min(sh);
    let x = ((sw - w) * 0.5).max(0.0);
    let y = (sh - bottom_in - h - 10.0 * s).clamp(0.0, (sh - h).max(0.0));
    Rect::new(x, y, w, h)
}

pub fn toast_surface_rect(state: &ShellState) -> Rect {
    let s = state.ui_scale.max(0.5);
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let (top_in, _, _, right_in) = state.reserve_insets();
    let count = state.toasts.len().clamp(1, 5) as f32;
    let w = (368.0 * s).min(sw);
    let h = (count * 84.0 * s + 28.0 * s).min(sh);
    let x = (sw - right_in - w).clamp(0.0, (sw - w).max(0.0));
    let y = top_in.clamp(0.0, (sh - h).max(0.0));
    Rect::new(x, y, w, h)
}

pub fn pet_bubble_surface_rect(state: &ShellState) -> Rect {
    let s = state.ui_scale.max(0.5);
    let sw = state.screen_w.max(320.0);
    let sh = state.screen_h.max(240.0);
    let (top, bottom, left, right) = state.reserve_insets();
    let bw = (260.0 * s).min((sw - left - right - 24.0).max(160.0));
    let bh = 64.0 * s;
    let (bx, by) = match state.bar_layout.edge {
        ScreenEdge::Bottom => ((sw * 0.5 - bw * 0.5).max(left + 12.0), sh - bottom - bh - 14.0 * s),
        ScreenEdge::Left => (left + 14.0 * s, sh * 0.45),
        ScreenEdge::Right => (sw - right - bw - 14.0 * s, sh * 0.45),
        ScreenEdge::Top => ((sw * 0.5 - bw * 0.5).max(left + 12.0), top + 14.0 * s),
    };
    let padded = Rect::new(bx, by, bw, bh).inset(-16.0 * s, -16.0 * s);
    let x = padded.x.clamp(0.0, (sw - 32.0).max(0.0));
    let y = padded.y.clamp(0.0, (sh - 32.0).max(0.0));
    Rect::new(x, y, (padded.right() - x).min(sw - x), (padded.bottom() - y).min(sh - y))
}

fn union_rects(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let r = a.right().max(b.right());
    let bot = a.bottom().max(b.bottom());
    Rect::new(x, y, (r - x).max(1.0), (bot - y).max(1.0))
}

struct IpcEnvelope {
    req: IpcRequest,
    reply: mpsc::Sender<IpcResponse>,
}

/// Native Windows desktop shell daemon.
pub fn run_daemon() -> Result<(), String> {
    let Some(_instance_guard) = SingleInstanceGuard::acquire()? else {
        println!("quickshell-win daemon is already running.");
        return Ok(());
    };

    let mut tray = TrayHost::new()?;
    let wake = tray.wake_notifier();
    let hotkeys = HotkeyRegistry::register_all(tray.hwnd_raw());

    let (ipc_tx, ipc_rx) = mpsc::channel::<IpcEnvelope>();
    let _ipc_server = IpcServer::start(move |req| {
        let (reply_tx, reply_rx) = mpsc::channel();
        if ipc_tx.send(IpcEnvelope { req, reply: reply_tx }).is_err() {
            return IpcResponse::err("Daemon UI loop shutting down");
        }
        wake.wake();
        reply_rx
            .recv_timeout(Duration::from_secs(3))
            .unwrap_or_else(|_| IpcResponse::err("IPC request timed out"))
    })
    .map_err(|e| format!("Failed starting Named Pipe IPC server: {e}"))?;

    let mut daemon = ShellDaemon::new()?;
    daemon.run(&mut tray, ipc_rx);
    drop(hotkeys);
    drop(tray);
    Ok(())
}

/// Standalone LockScreen theme preview (`qs-win lock-preview <theme>`).
pub fn run_lock_preview(theme_id: &str) -> Result<(), String> {
    let gpu = GpuContext::new().map_err(|e| format!("GpuContext init failed: {e}"))?;
    let mut fonts = FontRegistry::new(gpu.dwrite_factory()).map_err(|e| e.to_string())?;
    let mut shaders = ShaderRegistry::new(&gpu).map_err(|e| e.to_string())?;
    let mut bitmaps = BitmapCache::new(64);

    let mon = LayerWindow::primary_monitor_bounds();
    let mut state = ShellState::new(mon.w, mon.h);
    let trimmed = theme_id.trim();
    if !trimmed.is_empty() {
        let tid = ThemeId::from_id_or_plain(trimmed);
        if tid.is_enabled() {
            state.desktop_theme.theme = tid.id().to_string();
        }
        state.lock_config.last = format!("__preview:{trimmed}");
    } else {
        let cur = state.lock_config.active.first().cloned().unwrap_or_else(|| "arcade".into());
        state.lock_config.last = format!("__preview:{cur}");
    }
    state.set_panel_open(PanelId::LockScreen, true);

    let cfg = WindowConfig::for_role(
        WindowRole::Panel,
        "quickshell-win lockscreen preview",
        mon.x as i32,
        mon.y as i32,
        mon.w as u32,
        mon.h as u32,
    );
    let mut slot = SurfaceSlot::new(&gpu, cfg)?;
    slot.window.focus();

    let mut blp = BookLockPowerController::new();
    let mut sched = FrameScheduler::new(60.0);
    let mut active_focus: Option<String> = None;
    let mut active_drag: Option<String> = None;
    let start = Instant::now();

    loop {
        let timeout = if sched.is_animating() || sched.should_render() {
            sched.next_wait_timeout_ms()
        } else {
            Some(250)
        };
        if !wait_and_pump_events(timeout) {
            break;
        }

        let (interacted, _disp, close_req) =
            slot.pump_events(true, None, mon.x as i32, mon.y as i32);
        if close_req || slot.keys_pressed.contains(&0x1B) || !state.is_open(PanelId::LockScreen) {
            break;
        }
        if interacted {
            sched.request_redraw();
        }

        if sched.should_render() || slot.needs_redraw {
            let dt = sched.last_dt_secs().clamp(0.001, 0.05);
            let now_secs = start.elapsed().as_secs_f64();
            let input = slot.build_input(mon.x as i32, mon.y as i32, mon.w, mon.h, dt, now_secs);
            slot.clear_edge_inputs();
            let colors = state.colors.clone();
            let theme = state.active_theme_id();
            let accent = state.active_accent();
            let accent2 = state.active_accent2();
            let area = Rect::new(0.0, 0.0, mon.w, mon.h);
            let mut began = false;
            if let Ok(draw) = slot.window.begin_d2d() {
                began = true;
                draw.clear(Rgba::BLACK);
                let mut ui = qs_ui::UiCtx {
                    draw: &draw,
                    fonts: &mut fonts,
                    shaders: &mut shaders,
                    bitmaps: &mut bitmaps,
                    gpu: &gpu,
                    input: &input,
                    colors: &colors,
                    theme,
                    theme_def: theme_for(theme),
                    widget_style: qs_themes::widget_style(theme),
                    accent,
                    accent2,
                    ui_scale: state.ui_scale.max(0.5),
                    active_focus: &mut active_focus,
                    active_drag: &mut active_drag,
                };
                blp.render_lockscreen(&mut ui, &mut state, area);
            }
            if began {
                let _ = slot.window.end_d2d();
                let _ = slot.window.present(true);
                slot.needs_redraw = false;
            }
            state.process_actions();
            let _ = sched.mark_rendered();
        }

        if blp.lockscreen.is_animating() {
            sched.begin_animation();
        } else {
            sched.end_animation();
        }
    }

    Ok(())
}

/// Renders real Direct3D11 + Direct2D + DirectWrite + HLSL PNG screenshots into `out_dir`
/// for visual quality verification of key views on target hardware.
pub fn run_render_previews(out_dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("create_dir_all: {e}"))?;
    let gpu = GpuContext::new().map_err(|e| format!("GpuContext init: {e}"))?;
    let mut fonts = FontRegistry::new(gpu.dwrite_factory()).map_err(|e| e.to_string())?;
    let mut shaders = ShaderRegistry::new(&gpu).map_err(|e| e.to_string())?;
    let mut bitmaps = BitmapCache::new(64);
    let target = gpu
        .create_offscreen_target(1366, 768)
        .map_err(|e| e.to_string())?;

    let mut state = ShellState::new(1366.0, 768.0);
    state.desktop_theme.theme = "xianxia".into();
    let mut bar_ctrl = BarEdgeController::new();
    let mut desktop_ctrl = DesktopLaunchController::new();
    let mut blp_ctrl = BookLockPowerController::new();
    let mut panels_ctrl = PanelsMediaAiController::new();
    let mut af = None;
    let mut ad = None;
    let input = InputSnapshot {
        viewport_w: 1366.0,
        viewport_h: 768.0,
        dt: 1.0 / 60.0,
        now_secs: 2.5,
        ..Default::default()
    };
    let area = Rect::new(0.0, 0.0, 1366.0, 768.0);

    let mut saved = Vec::new();
    let capture = |name: &str, gpu: &GpuContext, target: &qs_render::OffscreenTarget, out: &mut Vec<std::path::PathBuf>| -> Result<(), String> {
        let rgba = gpu.readback_offscreen_rgba(target).map_err(|e| e.to_string())?;
        let p = out_dir.join(name);
        write_rgba_png(&p, target.width, target.height, &rgba)?;
        out.push(p);
        Ok(())
    };

    // Advance initial animations cleanly so cards/book are fully settled & visible in snapshots
    for _ in 0..8 {
        let _ = bar_ctrl.step(&state, 0.04, 2.5);
    }

    // 1. Desktop (Xianxia) + Bar + WorkspaceDisc + EdgeLine indicator
    {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(18, 22, 30));
        {
            let mut ui = qs_ui::UiCtx {
                draw: &draw,
                fonts: &mut fonts,
                shaders: &mut shaders,
                bitmaps: &mut bitmaps,
                gpu: &gpu,
                input: &input,
                colors: &colors,
                theme,
                theme_def: theme_for(theme),
                widget_style: qs_themes::widget_style(theme),
                accent,
                accent2,
                ui_scale: 1.0,
                active_focus: &mut af,
                active_drag: &mut ad,
            };
            desktop_ctrl.render_desktop(&mut ui, &mut state);
            desktop_ctrl.render_desktop_widgets(&mut ui, &mut state);
        }
        bar_ctrl.render_all(&mut state, &draw, &mut fonts, &mut shaders, &mut bitmaps, &gpu, &input);
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
        capture("01_desktop_bar_disc.png", &gpu, &target, &mut saved)?;
    }

    // 2. Launcher (Trie / Dial)
    state.set_panel_open(PanelId::Launcher, true);
    for _ in 0..22 {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(16, 18, 26));
        {
            let mut ui = qs_ui::UiCtx {
                draw: &draw,
                fonts: &mut fonts,
                shaders: &mut shaders,
                bitmaps: &mut bitmaps,
                gpu: &gpu,
                input: &input,
                colors: &colors,
                theme,
                theme_def: theme_for(theme),
                widget_style: qs_themes::widget_style(theme),
                accent,
                accent2,
                ui_scale: 1.0,
                active_focus: &mut af,
                active_drag: &mut ad,
            };
            desktop_ctrl.render_launcher(&mut ui, &mut state);
        }
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
    }
    capture("02_launcher.png", &gpu, &target, &mut saved)?;
    state.set_panel_open(PanelId::Launcher, false);

    // 6. Control Center (captured separately cleanly over desktop)
    state.set_panel_open(PanelId::ControlCenter, true);
    for _ in 0..22 {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(18, 22, 30));
        {
            let mut ui = qs_ui::UiCtx {
                draw: &draw,
                fonts: &mut fonts,
                shaders: &mut shaders,
                bitmaps: &mut bitmaps,
                gpu: &gpu,
                input: &input,
                colors: &colors,
                theme,
                theme_def: theme_for(theme),
                widget_style: qs_themes::widget_style(theme),
                accent,
                accent2,
                ui_scale: 1.0,
                active_focus: &mut af,
                active_drag: &mut ad,
            };
            desktop_ctrl.render_desktop(&mut ui, &mut state);
        }
        panels_ctrl.render_control_center(&mut state, &draw, &mut fonts, &mut shaders, &mut bitmaps, &gpu, &input);
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
    }
    capture("06_control_center.png", &gpu, &target, &mut saved)?;
    state.set_panel_open(PanelId::ControlCenter, false);

    // 7. Wallpaper Picker
    state.set_panel_open(PanelId::Wallpaper, true);
    for _ in 0..22 {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(16, 18, 26));
        {
            let mut ui = qs_ui::UiCtx {
                draw: &draw,
                fonts: &mut fonts,
                shaders: &mut shaders,
                bitmaps: &mut bitmaps,
                gpu: &gpu,
                input: &input,
                colors: &colors,
                theme,
                theme_def: theme_for(theme),
                widget_style: qs_themes::widget_style(theme),
                accent,
                accent2,
                ui_scale: 1.0,
                active_focus: &mut af,
                active_drag: &mut ad,
            };
            desktop_ctrl.render_wallpaper_picker(&mut ui, &mut state);
        }
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
    }
    capture("07_wallpaper_picker.png", &gpu, &target, &mut saved)?;
    state.set_panel_open(PanelId::Wallpaper, false);

    // 3. Customizer 3D Book
    state.set_panel_open(PanelId::Customizer, true);
    for _ in 0..24 {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(14, 15, 22));
        let mut ui = qs_ui::UiCtx {
            draw: &draw,
            fonts: &mut fonts,
            shaders: &mut shaders,
            bitmaps: &mut bitmaps,
            gpu: &gpu,
            input: &input,
            colors: &colors,
            theme,
            theme_def: theme_for(theme),
            widget_style: qs_themes::widget_style(theme),
            accent,
            accent2,
            ui_scale: 1.0,
            active_focus: &mut af,
            active_drag: &mut ad,
        };
        blp_ctrl.render_customizer(&mut ui, &mut state, area);
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
    }
    capture("03_customizer_book.png", &gpu, &target, &mut saved)?;
    state.set_panel_open(PanelId::Customizer, false);

    // 4. LockScreen Arcade Preview
    state.desktop_theme.theme = "cyberpunk".into();
    state.lock_config.last = "__preview:cyberpunk".into();
    state.set_panel_open(PanelId::LockScreen, true);
    for _ in 0..20 {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(10, 10, 16));
        let mut ui = qs_ui::UiCtx {
            draw: &draw,
            fonts: &mut fonts,
            shaders: &mut shaders,
            bitmaps: &mut bitmaps,
            gpu: &gpu,
            input: &input,
            colors: &colors,
            theme,
            theme_def: theme_for(theme),
            widget_style: qs_themes::widget_style(theme),
            accent,
            accent2,
            ui_scale: 1.0,
            active_focus: &mut af,
            active_drag: &mut ad,
        };
        blp_ctrl.render_lockscreen(&mut ui, &mut state, area);
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
    }
    capture("04_lockscreen_cyberpunk.png", &gpu, &target, &mut saved)?;
    state.set_panel_open(PanelId::LockScreen, false);

    // 5. Power Menu (Cyberpunk)
    state.set_panel_open(PanelId::PowerMenu, true);
    for _ in 0..22 {
        let colors = state.colors.clone();
        let theme = state.active_theme_id();
        let accent = state.active_accent();
        let accent2 = state.active_accent2();
        let draw = gpu.begin_offscreen_d2d(&target).map_err(|e| e.to_string())?;
        draw.clear(Rgba::from_rgb_u8(10, 10, 16));
        let mut ui = qs_ui::UiCtx {
            draw: &draw,
            fonts: &mut fonts,
            shaders: &mut shaders,
            bitmaps: &mut bitmaps,
            gpu: &gpu,
            input: &input,
            colors: &colors,
            theme,
            theme_def: theme_for(theme),
            widget_style: qs_themes::widget_style(theme),
            accent,
            accent2,
            ui_scale: 1.0,
            active_focus: &mut af,
            active_drag: &mut ad,
        };
        blp_ctrl.render_power_menu(&mut ui, &mut state, area);
        gpu.end_offscreen_d2d().map_err(|e| e.to_string())?;
    }
    capture("05_power_menu.png", &gpu, &target, &mut saved)?;

    Ok(saved)
}

fn write_rgba_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let m = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & m);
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
    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(payload);
        let mut c = Vec::with_capacity(4 + payload.len());
        c.extend_from_slice(tag);
        c.extend_from_slice(payload);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    }

    let stride = (width as usize) * 4;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter byte 0 (None)
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut offset = 0usize;
    while offset < raw.len() {
        let take = (raw.len() - offset).min(65_535);
        let is_last = offset + take == raw.len();
        zlib.push(u8::from(is_last));
        let len16 = take as u16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&(!len16).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + take]);
        offset += take;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png).map_err(|e| format!("write png: {e}"))
}

struct ShellDaemon {
    gpu: GpuContext,
    fonts: FontRegistry,
    shaders: ShaderRegistry,
    bitmaps: BitmapCache,
    state: ShellState,
    mon_x: i32,
    mon_y: i32,
    bar_ctrl: BarEdgeController,
    desktop_ctrl: DesktopLaunchController,
    blp_ctrl: BookLockPowerController,
    panels_ctrl: PanelsMediaAiController,
    sched: FrameScheduler,
    start: Instant,
    desktop: Option<SurfaceSlot>,
    bar: Option<SurfaceSlot>,
    bar_frames: [Option<SurfaceSlot>; 3],
    disc: Option<SurfaceSlot>,
    edgeline: Option<SurfaceSlot>,
    osd: Option<SurfaceSlot>,
    toasts: Option<SurfaceSlot>,
    pet_bubble: Option<SurfaceSlot>,
    overlay: Option<SurfaceSlot>,
    overlay_idle_since: Option<Instant>,
    osd_idle_since: Option<Instant>,
    bar_appbar_sig: Option<(ScreenEdge, i32, bool, bool)>,
    prev_edge_open: bool,
    prev_overlay_sig: (bool, bool, bool, bool, bool),
    did_startup_trim: bool,
    active_focus: Option<String>,
    active_drag: Option<String>,
}

impl ShellDaemon {
    fn new() -> Result<Self, String> {
        let gpu = GpuContext::new().map_err(|e| format!("GpuContext init failed: {e}"))?;
        let fonts = FontRegistry::new(gpu.dwrite_factory()).map_err(|e| e.to_string())?;
        let shaders = ShaderRegistry::new(&gpu).map_err(|e| e.to_string())?;
        let bitmaps = BitmapCache::new(36);
        let mon = LayerWindow::primary_monitor_bounds();
        let state = ShellState::new(mon.w, mon.h);

        let mut this = Self {
            gpu,
            fonts,
            shaders,
            bitmaps,
            state,
            mon_x: mon.x as i32,
            mon_y: mon.y as i32,
            bar_ctrl: BarEdgeController::new(),
            desktop_ctrl: DesktopLaunchController::new(),
            blp_ctrl: BookLockPowerController::new(),
            panels_ctrl: PanelsMediaAiController::new(),
            sched: FrameScheduler::new(60.0),
            start: Instant::now(),
            desktop: None,
            bar: None,
            bar_frames: [None, None, None],
            disc: None,
            edgeline: None,
            osd: None,
            toasts: None,
            pet_bubble: None,
            overlay: None,
            overlay_idle_since: None,
            osd_idle_since: None,
            bar_appbar_sig: None,
            prev_edge_open: false,
            prev_overlay_sig: (false, false, false, false, false),
            did_startup_trim: false,
            active_focus: None,
            active_drag: None,
        };
        this.sync_surfaces()?;
        Ok(this)
    }

    fn run(&mut self, tray: &mut TrayHost, ipc_rx: mpsc::Receiver<IpcEnvelope>) {
        loop {
            let animating = self.is_any_animating();
            if animating {
                self.sched.begin_animation();
            } else {
                self.sched.end_animation();
            }

            let minimal = self.state.edge_line.enabled && self.state.edge_line.minimal;
            let pet_passive = !minimal
                && self.state.bar_settings.shown("pet")
                && (self.state.bar_layout.left.iter().any(|g| g.iter().any(|w| w == "pet"))
                    || self.state.bar_layout.right.iter().any(|g| g.iter().any(|w| w == "pet")));
            let wait_ms = if animating || self.sched.should_render() {
                self.sched.next_wait_timeout_ms()
            } else if pet_passive {
                Some(120)
            } else {
                Some(350)
            };

            if !wait_and_pump_events(wait_ms) {
                break;
            }

            let mut state_mutated = false;

            // 1. Process incoming Named Pipe IPC requests
            while let Ok(env) = ipc_rx.try_recv() {
                let resp = if self.state.is_open(PanelId::LockScreen)
                    && !matches!(
                        (env.req.target.as_str(), env.req.func.as_str()),
                        ("lockscreen", _) | ("powerMenu", _)
                    ) {
                    IpcResponse::err("Workstation locked")
                } else {
                    self.state.handle_ipc(&env.req)
                };
                self.state.process_actions();
                let _ = env.reply.send(resp);
                state_mutated = true;
            }
            if self.state.quit_requested {
                break;
            }

            // 2. Process Tray commands & Global Hotkeys
            let mut should_quit = false;
            let locked = self.state.is_open(PanelId::LockScreen);
            for msg in tray.drain_messages() {
                match msg {
                    HostMsg::Tray(cmd) => {
                        match cmd {
                            TrayCommand::Quit => should_quit = true,
                            TrayCommand::OpenLockScreen => {
                                self.state.set_panel_open(PanelId::LockScreen, true)
                            }
                            TrayCommand::TogglePowerMenu => {
                                if !locked {
                                    self.state.toggle_panel(PanelId::PowerMenu);
                                }
                            }
                            _ if locked => {}
                            TrayCommand::ToggleLauncher => self.state.toggle_panel(PanelId::Launcher),
                            TrayCommand::ToggleControlCenter => {
                                self.state.toggle_panel(PanelId::ControlCenter)
                            }
                            TrayCommand::ToggleCustomizer => {
                                self.state.toggle_panel(PanelId::Customizer)
                            }
                            TrayCommand::ToggleWallpaper => self.state.toggle_panel(PanelId::Wallpaper),
                            TrayCommand::ToggleEdgeLine => {
                                self.state.edge_line_open = !self.state.edge_line_open
                            }
                            TrayCommand::ToggleMinimalMode => {
                                self.state.edge_line.minimal = !self.state.edge_line.minimal;
                                self.state.actions.push(ShellAction::SaveEdgeLine);
                            }
                            TrayCommand::ToggleUpdates => self.state.toggle_panel(PanelId::Updates),
                            TrayCommand::ToggleKeybinds => self.state.toggle_panel(PanelId::Keybinds),
                        }
                        state_mutated = true;
                    }
                    HostMsg::Hotkey(id) => {
                        if let Some(req) = HotkeyRegistry::ipc_for_hotkey(id) {
                            if !locked
                                || matches!(req.target.as_str(), "lockscreen" | "powerMenu")
                            {
                                let _ = self.state.handle_ipc(&req);
                                self.state.process_actions();
                                state_mutated = true;
                            }
                        }
                    }
                    HostMsg::Wake => {
                        state_mutated = true;
                    }
                }
            }
            if should_quit {
                break;
            }

            // 3. Pump all surface window events
            let (interacted, display_changed) = self.pump_all_surfaces();
            if display_changed {
                let mon = LayerWindow::primary_monitor_bounds();
                self.mon_x = mon.x as i32;
                self.mon_y = mon.y as i32;
                self.state.screen_w = mon.w;
                self.state.screen_h = mon.h;
                self.bar_appbar_sig = None;
                state_mutated = true;
            }

            // 4. Periodic OS / service polling & controller ticks
            let dt = self.sched.last_dt_secs().clamp(0.001, 0.05);
            let now_secs = self.start.elapsed().as_secs_f64();
            let poll_dirty = self.state.poll_tick();
            self.panels_ctrl.tick(&mut self.state);
            let bar_anim = self.bar_ctrl.step(&self.state, dt, now_secs);
            let desktop_ambient = self.desktop_ctrl.desktop_bg.tick_ambient(&self.state, dt);
            if desktop_ambient {
                if let Some(s) = &mut self.desktop {
                    s.needs_redraw = true;
                }
            }
            if poll_dirty || state_mutated {
                self.mark_telemetry_surfaces_dirty();
            }
            if interacted || bar_anim || desktop_ambient || poll_dirty || state_mutated {
                self.sched.request_redraw();
            }

            // 5. Reconcile lazy / compact surfaces & AppBar reservations
            if self.sync_surfaces().is_ok() && self.any_surface_needs_redraw() {
                self.sched.request_redraw();
            }

            // 6. Render frame if animating, dirty, or paced
            let now_animating = self.is_any_animating();
            if now_animating || bar_anim || self.sched.should_render() {
                self.render_dirty_or_animating(dt, now_secs, bar_anim);
                self.state.process_actions();
                if self.state.quit_requested {
                    break;
                }
                if self.sync_surfaces().is_ok() && self.any_surface_needs_redraw() {
                    self.sched.request_redraw();
                }
                if self.is_any_animating() {
                    self.sched.request_redraw();
                }
                let _ = self.sched.mark_rendered();
            }

            if !self.did_startup_trim && self.start.elapsed() >= Duration::from_secs(2) && !self.overlay_needed() {
                self.did_startup_trim = true;
                self.bitmaps.evict_older_than(4);
                self.fonts.shrink_format_cache();
                self.gpu.trim();
            }
        }
    }

    fn mark_telemetry_surfaces_dirty(&mut self) {
        if let Some(s) = &mut self.desktop {
            s.needs_redraw = true;
        }
        if let Some(s) = &mut self.bar {
            s.needs_redraw = true;
        }
        for bf in &mut self.bar_frames {
            if let Some(s) = bf {
                s.needs_redraw = true;
            }
        }
        if let Some(s) = &mut self.disc {
            s.needs_redraw = true;
        }
        if let Some(s) = &mut self.edgeline {
            s.needs_redraw = true;
        }
        if let Some(s) = &mut self.toasts {
            s.needs_redraw = true;
        }
        if let Some(s) = &mut self.pet_bubble {
            s.needs_redraw = true;
        }
        if let Some(s) = &mut self.overlay {
            if s.window.is_visible() {
                s.needs_redraw = true;
            }
        }
    }

    fn any_surface_needs_redraw(&self) -> bool {
        self.desktop.as_ref().is_some_and(|s| s.needs_redraw)
            || self.bar.as_ref().is_some_and(|s| s.needs_redraw)
            || self.bar_frames.iter().flatten().any(|s| s.needs_redraw)
            || self.disc.as_ref().is_some_and(|s| s.needs_redraw)
            || self.edgeline.as_ref().is_some_and(|s| s.needs_redraw)
            || self.osd.as_ref().is_some_and(|s| s.needs_redraw && s.window.is_visible())
            || self.toasts.as_ref().is_some_and(|s| s.needs_redraw)
            || self.pet_bubble.as_ref().is_some_and(|s| s.needs_redraw)
            || self.overlay.as_ref().is_some_and(|s| s.needs_redraw && s.window.is_visible())
    }

    fn blp_active_animating(&self) -> bool {
        (self.state.is_open(PanelId::Customizer) && self.blp_ctrl.customizer.is_animating())
            || (self.state.is_open(PanelId::LockScreen) && self.blp_ctrl.lockscreen.is_animating())
            || (self.state.is_open(PanelId::PowerMenu) && self.blp_ctrl.power.is_animating())
            || (self.state.is_open(PanelId::Panorama) && self.blp_ctrl.panorama.is_animating())
    }

    fn is_any_animating(&self) -> bool {
        let edgeline_opening = self.state.edge_line_open && self.bar_ctrl.edgeline.open_progress < 0.99;
        let edgeline_closing = !self.state.edge_line_open && self.bar_ctrl.edgeline.open_progress > 0.01;
        let edgeline_peeking = self.bar_ctrl.edgeline.peek_progress > 0.01
            && self.bar_ctrl.edgeline.peek_progress < 0.99;

        self.bar_ctrl.bar.is_actively_animating(&self.state)
            || edgeline_opening
            || edgeline_closing
            || edgeline_peeking
            || self.bar_ctrl.disc.rot_vel.abs() > 0.1
            || self.desktop_ctrl.is_animating(&self.state)
            || self.blp_active_animating()
            || self.panels_ctrl.is_animating(&self.state)
            || self.state.recording_active
            || (self.state.cava_vis_enabled && !self.state.cava_snapshot.is_silent)
    }

    fn overlay_needed(&self) -> bool {
        self.state.any_overlay_panel_open()
            || self.desktop_ctrl.launcher.is_animating(&self.state)
            || self.desktop_ctrl.wallpaper_picker.is_animating(&self.state)
            || self.blp_active_animating()
            || self.panels_ctrl.control_center.is_animating()
    }

    fn sync_surfaces(&mut self) -> Result<(), String> {
        let mon_x = self.mon_x;
        let mon_y = self.mon_y;
        let sw = self.state.screen_w.max(320.0);
        let sh = self.state.screen_h.max(240.0);
        let mon_rect = IntRect {
            x: mon_x,
            y: mon_y,
            w: sw as u32,
            h: sh as u32,
        };

        // Desktop surface (persistent at ZOrder::Bottom)
        if let Some(slot) = &mut self.desktop {
            slot.sync_bounds(mon_rect);
        } else {
            let mut cfg = WindowConfig::for_role(
                WindowRole::DesktopWidget,
                "quickshell-win desktop",
                mon_rect.x,
                mon_rect.y,
                mon_rect.w,
                mon_rect.h,
            );
            cfg.z_order = ZOrder::Bottom;
            cfg.no_activate = true;
            self.desktop = Some(SurfaceSlot::new(&self.gpu, cfg)?);
        }

        // Bar surface & AppBar reservation
        let minimal = self.state.edge_line.enabled && self.state.edge_line.minimal;
        if minimal {
            self.bar = None;
            self.bar_appbar_sig = None;
            self.state.bar_reserved_rect = None;
        } else {
            let reserve =
                !matches!(self.state.bar_settings.style, qs_core::config::BarStyle::Floating);
            if !reserve {
                self.state.bar_reserved_rect = None;
            }
            let b_rect = bar_rect(&self.state);
            if b_rect.w <= 1.0 || b_rect.h <= 1.0 {
                self.bar = None;
                self.bar_appbar_sig = None;
            } else {
                let target_bounds = IntRect::from_rect(b_rect, sw, sh, mon_x, mon_y);
                if self.bar.is_none() {
                    let cfg = WindowConfig::for_role(
                        WindowRole::Bar,
                        "quickshell-win bar",
                        target_bounds.x,
                        target_bounds.y,
                        target_bounds.w,
                        target_bounds.h,
                    );
                    self.bar = Some(SurfaceSlot::new(&self.gpu, cfg)?);
                    self.bar_appbar_sig = None;
                }
                if let Some(slot) = &mut self.bar {
                    let edge = self.state.bar_layout.edge;
                    let thickness = (42.0 * self.state.ui_scale.max(0.5)).round() as i32;
                    let sig = (edge, thickness, reserve, minimal);
                    if self.bar_appbar_sig != Some(sig) {
                        if reserve {
                            if let Ok(reserved) =
                                slot.window.reserve_appbar(AppBarEdge::from(edge), thickness)
                            {
                                let rel = Rect::new(
                                    reserved.x - mon_x as f32,
                                    reserved.y - mon_y as f32,
                                    reserved.w,
                                    reserved.h,
                                );
                                self.state.bar_reserved_rect = Some(rel);
                                slot.bounds = IntRect {
                                    x: reserved.x as i32,
                                    y: reserved.y as i32,
                                    w: reserved.w.max(1.0) as u32,
                                    h: reserved.h.max(1.0) as u32,
                                };
                                slot.needs_redraw = true;
                                self.bar_appbar_sig = Some(sig);
                            } else {
                                self.state.bar_reserved_rect = None;
                            }
                        } else {
                            slot.window.release_appbar();
                            self.state.bar_reserved_rect = None;
                            slot.sync_bounds(target_bounds);
                            self.bar_appbar_sig = Some(sig);
                        }
                    } else if !reserve {
                        slot.sync_bounds(target_bounds);
                    }
                }
            }
        }

        // BarFrame 3 perimeter bands (only when BarStyle::Frame & not minimal)
        if !minimal && self.state.bar_settings.is_framed() {
            let theme_def = theme_for(self.state.active_theme_id());
            let strip_st = strip_style(theme_def.bar.shape);
            let edge = self.state.bar_layout.edge;
            let bar_size = (42.0 * self.state.ui_scale).round() as i32;
            let frame_w =
                (self.state.bar_settings.frame_width as f32 * self.state.ui_scale).round() as i32;
            for (idx, role) in FRAME_ROLE_ORDER.iter().enumerate() {
                let piece = strip_st.frame_piece(*role, edge, bar_size, frame_w, true);
                let fr = strip_st.frame_rect(&piece, edge, sw, sh);
                let band = match piece.edge {
                    ScreenEdge::Top => Rect::new(fr.x, fr.y, fr.w, frame_w as f32),
                    ScreenEdge::Bottom => {
                        Rect::new(fr.x, sh - frame_w as f32, fr.w, frame_w as f32)
                    }
                    ScreenEdge::Left => Rect::new(fr.x, fr.y, frame_w as f32, fr.h),
                    ScreenEdge::Right => Rect::new(sw - frame_w as f32, fr.y, frame_w as f32, fr.h),
                };
                let ir = IntRect::from_rect(band, sw, sh, mon_x, mon_y);
                if let Some(slot) = &mut self.bar_frames[idx] {
                    slot.sync_bounds(ir);
                } else {
                    let mut cfg = WindowConfig::for_role(
                        WindowRole::Bar,
                        "quickshell-win frame",
                        ir.x,
                        ir.y,
                        ir.w,
                        ir.h,
                    );
                    cfg.click_through = true;
                    cfg.no_activate = true;
                    self.bar_frames[idx] = Some(SurfaceSlot::new(&self.gpu, cfg)?);
                }
            }
        } else {
            self.bar_frames = [None, None, None];
        }

        // Corner WorkspaceDisc surface (hidden/dropped if visibility == "never" or MinimalMode)
        if !minimal && !self.state.disc_config.visibility.eq_ignore_ascii_case("never") {
            let dr = IntRect::from_rect(
                disc_surface_rect(&self.state, &self.bar_ctrl.disc),
                sw,
                sh,
                mon_x,
                mon_y,
            );
            if let Some(slot) = &mut self.disc {
                slot.sync_bounds(dr);
            } else {
                let cfg = WindowConfig::for_role(
                    WindowRole::WorkspaceDisc,
                    "quickshell-win disc",
                    dr.x,
                    dr.y,
                    dr.w,
                    dr.h,
                );
                self.disc = Some(SurfaceSlot::new(&self.gpu, cfg)?);
            }
        } else {
            self.disc = None;
        }

        // EdgeLine surface (stable bounds during morph; shrinks cleanly only once collapsed)
        if self.state.edge_line.enabled {
            let er = IntRect::from_rect(
                edgeline_surface_rect(&self.state, &self.bar_ctrl.edgeline),
                sw,
                sh,
                mon_x,
                mon_y,
            );
            if let Some(slot) = &mut self.edgeline {
                slot.sync_bounds(er);
                if self.state.edge_line_open != self.prev_edge_open {
                    let _ = slot.window.set_no_activate(!self.state.edge_line_open);
                    if self.state.edge_line_open {
                        slot.window.focus();
                    }
                    self.prev_edge_open = self.state.edge_line_open;
                    slot.needs_redraw = true;
                }
            } else {
                let mut cfg = WindowConfig::for_role(
                    WindowRole::EdgeLine,
                    "quickshell-win edgeline",
                    er.x,
                    er.y,
                    er.w,
                    er.h,
                );
                cfg.no_activate = !self.state.edge_line_open;
                let slot = SurfaceSlot::new(&self.gpu, cfg)?;
                if self.state.edge_line_open {
                    slot.window.focus();
                }
                self.edgeline = Some(slot);
                self.prev_edge_open = self.state.edge_line_open;
            }
        } else {
            self.edgeline = None;
            self.prev_edge_open = false;
        }

        // Lazy OSD surface
        let osd_active =
            self.state.osd_visible_until.is_some() || self.panels_ctrl.osd.is_animating(&self.state);
        if osd_active {
            self.osd_idle_since = None;
            let or = IntRect::from_rect(osd_surface_rect(&self.state), sw, sh, mon_x, mon_y);
            if let Some(slot) = &mut self.osd {
                slot.sync_bounds(or);
                if !slot.window.is_visible() {
                    slot.window.set_visible(true);
                    slot.needs_redraw = true;
                }
            } else {
                let cfg =
                    WindowConfig::for_role(WindowRole::Osd, "quickshell-win osd", or.x, or.y, or.w, or.h);
                self.osd = Some(SurfaceSlot::new(&self.gpu, cfg)?);
            }
        } else if let Some(slot) = &mut self.osd {
            if slot.window.is_visible() {
                slot.window.set_visible(false);
            }
            let since = *self.osd_idle_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= TRANSIENT_IDLE_TEARDOWN {
                self.osd = None;
                self.osd_idle_since = None;
            }
        }

        // Lazy Toast stack surface
        if !self.state.toasts.is_empty() {
            let tr = IntRect::from_rect(toast_surface_rect(&self.state), sw, sh, mon_x, mon_y);
            if let Some(slot) = &mut self.toasts {
                slot.sync_bounds(tr);
            } else {
                let cfg = WindowConfig::for_role(
                    WindowRole::Notification,
                    "quickshell-win toasts",
                    tr.x,
                    tr.y,
                    tr.w,
                    tr.h,
                );
                self.toasts = Some(SurfaceSlot::new(&self.gpu, cfg)?);
            }
        } else {
            self.toasts = None;
        }

        // Lazy Pet Bubble surface
        if self.state.pet_bubble_until.is_some() && !self.state.is_open(PanelId::PetHub) {
            let pr = IntRect::from_rect(pet_bubble_surface_rect(&self.state), sw, sh, mon_x, mon_y);
            if let Some(slot) = &mut self.pet_bubble {
                slot.sync_bounds(pr);
            } else {
                let cfg = WindowConfig::for_role(
                    WindowRole::Notification,
                    "quickshell-win pet-bubble",
                    pr.x,
                    pr.y,
                    pr.w,
                    pr.h,
                );
                self.pet_bubble = Some(SurfaceSlot::new(&self.gpu, cfg)?);
            }
        } else {
            self.pet_bubble = None;
        }

        // Lazy Overlay surface
        let need_overlay = self.overlay_needed();
        if need_overlay {
            self.overlay_idle_since = None;
            let sig = (
                true,
                self.state.is_open(PanelId::LockScreen),
                self.state.is_open(PanelId::PowerMenu),
                self.state.is_open(PanelId::Launcher),
                self.state.is_open(PanelId::Customizer),
            );
            if let Some(slot) = &mut self.overlay {
                slot.sync_bounds(mon_rect);
                if !slot.window.is_visible() {
                    slot.window.set_visible(true);
                    slot.needs_redraw = true;
                }
            } else {
                let mut cfg = WindowConfig::for_role(
                    WindowRole::Panel,
                    "quickshell-win overlay",
                    mon_rect.x,
                    mon_rect.y,
                    mon_rect.w,
                    mon_rect.h,
                );
                cfg.z_order = ZOrder::Overlay;
                cfg.no_activate = false;
                self.overlay = Some(SurfaceSlot::new(&self.gpu, cfg)?);
            }
            if sig != self.prev_overlay_sig {
                if let Some(slot) = &mut self.overlay {
                    slot.window.focus();
                    slot.needs_redraw = true;
                }
                self.prev_overlay_sig = sig;
            }
        } else {
            self.prev_overlay_sig = (false, false, false, false, false);
            if let Some(slot) = &mut self.overlay {
                if slot.window.is_visible() {
                    slot.window.set_visible(false);
                }
                let since = *self.overlay_idle_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= TRANSIENT_IDLE_TEARDOWN {
                    self.overlay = None;
                    self.overlay_idle_since = None;
                    self.blp_ctrl.release_idle_surfaces();
                    self.bitmaps.evict_older_than(4);
                    self.fonts.shrink_format_cache();
                    self.gpu.trim();
                }
            }
        }

        Ok(())
    }

    fn pump_all_surfaces(&mut self) -> (bool, bool) {
        let mut interacted = false;
        let mut display_changed = false;
        let mx = self.mon_x;
        let my = self.mon_y;

        if let Some(slot) = &mut self.overlay {
            let (i, d, _) = slot.pump_events(true, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }
        if let Some(slot) = &mut self.edgeline {
            let (i, d, _) = slot.pump_events(self.state.edge_line_open, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }
        if let Some(slot) = &mut self.bar {
            let (i, d, _) = slot.pump_events(false, Some(&mut self.state.bar_reserved_rect), mx, my);
            interacted |= i;
            display_changed |= d;
        }
        for bf in &mut self.bar_frames {
            if let Some(slot) = bf {
                let (i, d, _) = slot.pump_events(false, None, mx, my);
                interacted |= i;
                display_changed |= d;
            }
        }
        if let Some(slot) = &mut self.disc {
            let (i, d, _) = slot.pump_events(false, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }
        if let Some(slot) = &mut self.osd {
            let (i, d, _) = slot.pump_events(false, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }
        if let Some(slot) = &mut self.toasts {
            let (i, d, _) = slot.pump_events(false, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }
        if let Some(slot) = &mut self.pet_bubble {
            let (i, d, _) = slot.pump_events(false, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }
        if let Some(slot) = &mut self.desktop {
            let (i, d, _) = slot.pump_events(false, None, mx, my);
            interacted |= i;
            display_changed |= d;
        }

        (interacted, display_changed)
    }

    fn present_slot(slot: &mut SurfaceSlot, vsync: &mut bool) {
        let use_vsync = *vsync;
        *vsync = false;
        match slot.window.present(use_vsync) {
            Ok(()) => {
                slot.needs_redraw = false;
            }
            Err(RenderError::DeviceLost) | Err(_) => {
                slot.needs_redraw = true;
            }
        }
    }

    fn render_dirty_or_animating(&mut self, dt: f32, now_secs: f64, bar_anim: bool) {
        self.bitmaps.advance_frame();
        let sw = self.state.screen_w;
        let sh = self.state.screen_h;
        let mx = self.mon_x;
        let my = self.mon_y;
        let ui_scale = self.state.ui_scale.max(0.5);
        // Pace VSync on at most ONE swapchain per frame; secondary swapchains flip immediately (`false`).
        let mut vsync_remaining = true;

        // 1. Overlay first for lowest input latency when visible
        let overlay_anim = self.overlay_needed();
        if let Some(mut slot) = self.overlay.take() {
            if slot.window.is_visible() && (slot.needs_redraw || overlay_anim) {
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let colors = self.state.colors.clone();
                let theme = self.state.active_theme_id();
                let accent = self.state.active_accent();
                let accent2 = self.state.active_accent2();
                let area = Rect::new(0.0, 0.0, sw, sh);

                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    if self.state.is_open(PanelId::LockScreen) {
                        let mut ui = qs_ui::UiCtx {
                            draw: &draw,
                            fonts: &mut self.fonts,
                            shaders: &mut self.shaders,
                            bitmaps: &mut self.bitmaps,
                            gpu: &self.gpu,
                            input: &input,
                            colors: &colors,
                            theme,
                            theme_def: theme_for(theme),
                            widget_style: qs_themes::widget_style(theme),
                            accent,
                            accent2,
                            ui_scale,
                            active_focus: &mut self.active_focus,
                            active_drag: &mut self.active_drag,
                        };
                        self.blp_ctrl.render_lockscreen(&mut ui, &mut self.state, area);
                    } else {
                        {
                            let mut ui = qs_ui::UiCtx {
                                draw: &draw,
                                fonts: &mut self.fonts,
                                shaders: &mut self.shaders,
                                bitmaps: &mut self.bitmaps,
                                gpu: &self.gpu,
                                input: &input,
                                colors: &colors,
                                theme,
                                theme_def: theme_for(theme),
                                widget_style: qs_themes::widget_style(theme),
                                accent,
                                accent2,
                                ui_scale,
                                active_focus: &mut self.active_focus,
                                active_drag: &mut self.active_drag,
                            };

                            if self.state.is_open(PanelId::Expose) {
                                self.blp_ctrl.render_expose(&mut ui, &mut self.state, area);
                            } else if self.state.is_open(PanelId::Panorama) {
                                self.blp_ctrl.render_panorama(&mut ui, &mut self.state, area);
                            }
                            if self.state.is_open(PanelId::WindowSwitcher) {
                                self.blp_ctrl.render_window_switcher(&mut ui, &mut self.state, area);
                            }
                            if self.state.is_open(PanelId::Keybinds) {
                                self.blp_ctrl.render_keybinds(&mut ui, &mut self.state, area);
                            }
                            if self.state.is_open(PanelId::Customizer) {
                                self.blp_ctrl.render_customizer(&mut ui, &mut self.state, area);
                            }
                            if self.state.is_open(PanelId::ThemesDesktop)
                                || self.state.is_open(PanelId::ThemesWidgets)
                                || self.state.is_open(PanelId::ThemesLock)
                            {
                                let box_r = Rect::new(
                                    (sw - 860.0 * ui_scale).max(20.0) * 0.5,
                                    (sh - 580.0 * ui_scale).max(20.0) * 0.5,
                                    (860.0 * ui_scale).min(sw - 40.0),
                                    (580.0 * ui_scale).min(sh - 40.0),
                                );
                                self.blp_ctrl
                                    .render_lock_themes_panel(&mut ui, &mut self.state, box_r);
                            }
                            if self.state.is_open(PanelId::Launcher)
                                || self.desktop_ctrl.launcher.is_animating(&self.state)
                            {
                                self.desktop_ctrl.render_launcher(&mut ui, &mut self.state);
                            }
                            if self.state.is_open(PanelId::Wallpaper)
                                || self.desktop_ctrl.wallpaper_picker.is_animating(&self.state)
                            {
                                self.desktop_ctrl
                                    .render_wallpaper_picker(&mut ui, &mut self.state);
                            }
                        }

                        self.render_open_media_ai_panels(&draw, &input);

                        if self.state.is_open(PanelId::PowerMenu)
                            || self.blp_ctrl.power.is_animating()
                        {
                            let mut ui2 = qs_ui::UiCtx {
                                draw: &draw,
                                fonts: &mut self.fonts,
                                shaders: &mut self.shaders,
                                bitmaps: &mut self.bitmaps,
                                gpu: &self.gpu,
                                input: &input,
                                colors: &colors,
                                theme,
                                theme_def: theme_for(theme),
                                widget_style: qs_themes::widget_style(theme),
                                accent,
                                accent2,
                                ui_scale,
                                active_focus: &mut self.active_focus,
                                active_drag: &mut self.active_drag,
                            };
                            self.blp_ctrl.render_power_menu(&mut ui2, &mut self.state, area);
                        }
                    }
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.overlay = Some(slot);
        }

        // 2. Bar
        if let Some(mut slot) = self.bar.take() {
            if slot.needs_redraw || bar_anim {
                let ox = (mx - slot.bounds.x) as f32;
                let oy = (my - slot.bounds.y) as f32;
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    draw.set_translation(Point::new(ox, oy));
                    self.bar_ctrl.render_bar(
                        &mut self.state,
                        &draw,
                        &mut self.fonts,
                        &mut self.shaders,
                        &mut self.bitmaps,
                        &self.gpu,
                        &input,
                    );
                    draw.clear_translation();
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.bar = Some(slot);
        }

        // 3. BarFrame bands
        for i in 0..3 {
            if let Some(mut slot) = self.bar_frames[i].take() {
                if slot.needs_redraw {
                    let ox = (mx - slot.bounds.x) as f32;
                    let oy = (my - slot.bounds.y) as f32;
                    let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                    slot.clear_edge_inputs();
                    let mut drew = false;
                    if let Ok(draw) = slot.window.begin_d2d() {
                        drew = true;
                        draw.clear(Rgba::TRANSPARENT);
                        draw.set_translation(Point::new(ox, oy));
                        self.bar_ctrl.render_bar_frame(
                            &self.state,
                            &draw,
                            &mut self.fonts,
                            &mut self.shaders,
                            &mut self.bitmaps,
                            &self.gpu,
                            &input,
                        );
                        draw.clear_translation();
                    }
                    if drew && slot.window.end_d2d().is_ok() {
                        Self::present_slot(&mut slot, &mut vsync_remaining);
                    }
                }
                self.bar_frames[i] = Some(slot);
            }
        }

        // 4. Corner WorkspaceDisc
        let disc_anim = self.bar_ctrl.disc.rot_vel.abs() > 0.1;
        if let Some(mut slot) = self.disc.take() {
            if slot.needs_redraw || disc_anim {
                let ox = (mx - slot.bounds.x) as f32;
                let oy = (my - slot.bounds.y) as f32;
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    draw.set_translation(Point::new(ox, oy));
                    self.bar_ctrl.render_disc(
                        &mut self.state,
                        &draw,
                        &mut self.fonts,
                        &mut self.shaders,
                        &mut self.bitmaps,
                        &self.gpu,
                        &input,
                    );
                    draw.clear_translation();
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.disc = Some(slot);
        }

        // 5. EdgeLine
        let edge_anim = (self.state.edge_line_open && self.bar_ctrl.edgeline.open_progress < 0.99)
            || (!self.state.edge_line_open && self.bar_ctrl.edgeline.open_progress > 0.01)
            || (self.bar_ctrl.edgeline.peek_progress > 0.01
                && self.bar_ctrl.edgeline.peek_progress < 0.99);
        if let Some(mut slot) = self.edgeline.take() {
            if slot.needs_redraw || edge_anim {
                let ox = (mx - slot.bounds.x) as f32;
                let oy = (my - slot.bounds.y) as f32;
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    draw.set_translation(Point::new(ox, oy));
                    self.bar_ctrl.render_edgeline(
                        &mut self.state,
                        &draw,
                        &mut self.fonts,
                        &mut self.shaders,
                        &mut self.bitmaps,
                        &self.gpu,
                        &input,
                    );
                    draw.clear_translation();
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.edgeline = Some(slot);
        }

        // 6. Lazy compact Notification Toasts
        if let Some(mut slot) = self.toasts.take() {
            if slot.needs_redraw || !self.state.toasts.is_empty() {
                let ox = (mx - slot.bounds.x) as f32;
                let oy = (my - slot.bounds.y) as f32;
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    draw.set_translation(Point::new(ox, oy));
                    self.panels_ctrl.render_toasts(
                        &mut self.state,
                        &draw,
                        &mut self.fonts,
                        &mut self.shaders,
                        &mut self.bitmaps,
                        &self.gpu,
                        &input,
                    );
                    draw.clear_translation();
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.toasts = Some(slot);
        }

        // 7. Lazy compact OSD pill
        let osd_anim = self.panels_ctrl.osd.is_animating(&self.state);
        if let Some(mut slot) = self.osd.take() {
            if slot.window.is_visible() && (slot.needs_redraw || osd_anim) {
                let ox = (mx - slot.bounds.x) as f32;
                let oy = (my - slot.bounds.y) as f32;
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    draw.set_translation(Point::new(ox, oy));
                    self.panels_ctrl.render_osd(
                        &mut self.state,
                        &draw,
                        &mut self.fonts,
                        &mut self.shaders,
                        &mut self.bitmaps,
                        &self.gpu,
                        &input,
                    );
                    draw.clear_translation();
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.osd = Some(slot);
        }

        // 8. Lazy compact Pet Bubble
        if let Some(mut slot) = self.pet_bubble.take() {
            if slot.needs_redraw {
                let ox = (mx - slot.bounds.x) as f32;
                let oy = (my - slot.bounds.y) as f32;
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::TRANSPARENT);
                    draw.set_translation(Point::new(ox, oy));
                    self.panels_ctrl.render_pet_bubble(
                        &mut self.state,
                        &draw,
                        &mut self.fonts,
                        &mut self.shaders,
                        &mut self.bitmaps,
                        &self.gpu,
                        &input,
                    );
                    draw.clear_translation();
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.pet_bubble = Some(slot);
        }

        // 9. Desktop background + widgets + visualizer
        if let Some(mut slot) = self.desktop.take() {
            let desktop_anim = self.desktop_ctrl.is_animating(&self.state)
                || (self.state.cava_vis_enabled && !self.state.cava_snapshot.is_silent);
            if slot.needs_redraw || desktop_anim {
                let input = slot.build_input(mx, my, sw, sh, dt, now_secs);
                slot.clear_edge_inputs();
                let colors = self.state.colors.clone();
                let theme = self.state.active_theme_id();
                let accent = self.state.active_accent();
                let accent2 = self.state.active_accent2();
                let mut drew = false;
                if let Ok(draw) = slot.window.begin_d2d() {
                    drew = true;
                    draw.clear(Rgba::BLACK);
                    let mut ui = qs_ui::UiCtx {
                        draw: &draw,
                        fonts: &mut self.fonts,
                        shaders: &mut self.shaders,
                        bitmaps: &mut self.bitmaps,
                        gpu: &self.gpu,
                        input: &input,
                        colors: &colors,
                        theme,
                        theme_def: theme_for(theme),
                        widget_style: qs_themes::widget_style(theme),
                        accent,
                        accent2,
                        ui_scale,
                        active_focus: &mut self.active_focus,
                        active_drag: &mut self.active_drag,
                    };
                    self.desktop_ctrl.render_desktop(&mut ui, &mut self.state);
                    self.desktop_ctrl
                        .render_desktop_widgets(&mut ui, &mut self.state);
                    self.desktop_ctrl.render_visualizer(&mut ui, &mut self.state);
                }
                if drew && slot.window.end_d2d().is_ok() {
                    Self::present_slot(&mut slot, &mut vsync_remaining);
                }
            }
            self.desktop = Some(slot);
        }
    }

    fn render_open_media_ai_panels(&mut self, draw: &qs_render::DrawCtx, input: &InputSnapshot) {
        if self.state.is_open(PanelId::ControlCenter)
            || self.panels_ctrl.control_center.is_animating()
        {
            self.panels_ctrl.render_control_center(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::NetworkWifi) || self.state.is_open(PanelId::NetworkBluetooth)
        {
            self.panels_ctrl.render_network(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::System) {
            self.panels_ctrl.render_system(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Updates) {
            self.panels_ctrl.render_updates(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Media) {
            self.panels_ctrl.render_media(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Calendar) {
            self.panels_ctrl.render_calendar(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Github) {
            self.panels_ctrl.render_github(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Notes) {
            self.panels_ctrl.render_notes(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Notepad) {
            self.panels_ctrl.render_notepad(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Clipboard) {
            self.panels_ctrl.render_clipboard(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::SharePicker) {
            self.panels_ctrl.render_share_picker(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::AvatarPicker) {
            self.panels_ctrl.render_avatar_picker(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::PetHub) {
            self.panels_ctrl.render_pet_hub(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Anime) {
            self.panels_ctrl.render_anime(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Manga) {
            self.panels_ctrl.render_manga(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Novel) {
            self.panels_ctrl.render_novel(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Ollama) {
            self.panels_ctrl.render_ollama(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::Aikira) {
            self.panels_ctrl.render_aikira(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
        if self.state.is_open(PanelId::ScreenshotEditor) {
            self.panels_ctrl.render_screenshot_editor(
                &mut self.state,
                draw,
                &mut self.fonts,
                &mut self.shaders,
                &mut self.bitmaps,
                &self.gpu,
                input,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qs_ui::bar_edge::{EdgeLineView, WorkspaceDiscView};

    #[test]
    fn compact_transient_surface_rects_stay_within_screen_and_lean() {
        let mut state = ShellState::new(1366.0, 768.0);
        let disc = WorkspaceDiscView::default();
        let dr = disc_surface_rect(&state, &disc);
        assert!(dr.w < 500.0 && dr.h < 500.0);
        assert!(dr.x >= 0.0 && dr.right() <= 1366.0);
        assert!(dr.y >= 0.0 && dr.bottom() <= 768.0);

        let edge = EdgeLineView::default();
        let er_collapsed = edgeline_surface_rect(&state, &edge);
        assert!(er_collapsed.w * er_collapsed.h < 15_000.0);

        state.edge_line_open = true;
        let er_open = edgeline_surface_rect(&state, &edge);
        assert!(er_open.w > er_collapsed.w && er_open.h > er_collapsed.h);

        let osd_r = osd_surface_rect(&state);
        assert!(osd_r.w <= 400.0 && osd_r.h <= 120.0);
        let pet_r = pet_bubble_surface_rect(&state);
        assert!(pet_r.w <= 320.0 && pet_r.h <= 120.0);
    }
}
