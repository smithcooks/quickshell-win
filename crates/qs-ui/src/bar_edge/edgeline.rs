//! `EdgeLineView`: 3px screen-edge indicator (workspace highlight, recording breathing pulse,
//! notification flash), hover `PeekFace` (`shot`/`record`/`sound`), morphing `EdgeStrip` +
//! `compute_bento` collage + `ArrangeLayer` drag-to-rearrange, `MinimalMode` toggle, and all 13
//! localized panes (`workspaces`, `calendar`, `media`, `wifi`, `bluetooth`, `dns`, `vpn`, `sound`,
//! `system`, `notes`, `notifications`, `tray`, `commands`).

use crate::bar_edge::{format_rate, ClipGuard};
use crate::kit::{
    clamp_rect_to_screen, draw_button, draw_progress_bar, draw_slider, draw_text_field,
    draw_toggle, format_duration_mmss, format_uptime, theme_chrome, ScrollState,
    TextInputState, UiCtx,
};
use crate::shell_state::{run_pinned_command_to_ipc, PanelId, ShellAction, ShellState};
use qs_core::anim::ease_out_cubic;
use qs_core::color::Rgba;
use qs_core::config::{compute_bento, BentoBox, EdgeTabConfig, PinnedIpcCommand, ScreenEdge};
use qs_core::ipc::{all_ipc_commands, icon_for_target, IpcRequest};
use qs_core::pet::now_ms;
use qs_core::stores::{CalendarNote, DrawerNote};
use qs_render::{draw_chrome_frame, FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_sys::display::{RadioController, RadioKindType};
use qs_sys::dns_vpn::{
    reset_interface_dns_dhcp, set_interface_dns, DnsProbeResult, DnsResolver, WireGuardManager,
    WireGuardProfileInfo,
};
use qs_sys::media::{MediaController, MediaPlaybackStatus};
use qs_sys::network::{BluetoothDeviceInfo, BluetoothManager, WifiManager, WifiNetwork};
use qs_themes::lore::{Clocks, DateTime, Deva, Sky};
use qs_themes::{
    EdgeWordKey, EdgeWords, ThemeId, WidgetWordKey, WidgetWords,
};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const ALL_EDGE_PANES: [&str; 13] = [
    "workspaces",
    "calendar",
    "media",
    "wifi",
    "bluetooth",
    "dns",
    "vpn",
    "sound",
    "system",
    "notes",
    "notifications",
    "tray",
    "commands",
];

#[derive(Debug, Clone)]
pub struct EdgeLineView {
    pub open_progress: f32,
    pub peek_progress: f32,
    pub dragging_pos: bool,
    pub leave_since_secs: Option<f64>,
    pub prev_notif_count: usize,
    pub notif_flash_until: f64,
    pub last_strip_rect: Rect,
    pub last_peek_rect: Rect,

    // ArrangeLayer drag-to-rearrange
    pub arrange_mode: bool,
    pub dragging_pane: Option<usize>,

    // Per-pane interactive state & background results
    pub wifi_password_ssid: Option<String>,
    pub wifi_password_input: TextInputState,
    pub wifi_pending: Arc<Mutex<Option<Result<Vec<WifiNetwork>, String>>>>,
    pub wifi_status: Arc<Mutex<Option<String>>>,

    pub bt_pending: Arc<Mutex<Option<Result<Vec<BluetoothDeviceInfo>, String>>>>,
    pub bt_scanning: Arc<Mutex<bool>>,

    pub dns_iface: String,
    pub dns_probe_results: Arc<Mutex<HashMap<String, DnsProbeResult>>>,
    pub dns_probing: Arc<Mutex<bool>>,
    pub dns_status: Arc<Mutex<Option<String>>>,

    pub vpn_profiles: Vec<WireGuardProfileInfo>,
    pub vpn_last_refresh: f64,
    pub vpn_status: Arc<Mutex<Option<String>>>,

    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_selected_day: u32,
    pub cal_note_input: TextInputState,

    pub note_input: TextInputState,
    pub note_category_idx: usize,
    pub cmd_search_input: TextInputState,
    pub pane_scrolls: HashMap<String, ScrollState>,
}

impl Default for EdgeLineView {
    fn default() -> Self {
        let now = DateTime::now_local();
        Self {
            open_progress: 0.0,
            peek_progress: 0.0,
            dragging_pos: false,
            leave_since_secs: None,
            prev_notif_count: 0,
            notif_flash_until: 0.0,
            last_strip_rect: Rect::ZERO,
            last_peek_rect: Rect::ZERO,
            arrange_mode: false,
            dragging_pane: None,
            wifi_password_ssid: None,
            wifi_password_input: TextInputState::with_placeholder("Wi-Fi password…"),
            wifi_pending: Arc::new(Mutex::new(None)),
            wifi_status: Arc::new(Mutex::new(None)),
            bt_pending: Arc::new(Mutex::new(None)),
            bt_scanning: Arc::new(Mutex::new(false)),
            dns_iface: "Wi-Fi".to_string(),
            dns_probe_results: Arc::new(Mutex::new(HashMap::new())),
            dns_probing: Arc::new(Mutex::new(false)),
            dns_status: Arc::new(Mutex::new(None)),
            vpn_profiles: Vec::new(),
            vpn_last_refresh: -100.0,
            vpn_status: Arc::new(Mutex::new(None)),
            cal_year: now.year,
            cal_month: now.month,
            cal_selected_day: now.day,
            cal_note_input: TextInputState::with_placeholder("Add calendar note…"),
            note_input: TextInputState::with_placeholder("Quick note…"),
            note_category_idx: 0,
            cmd_search_input: TextInputState::with_placeholder("Filter commands…"),
            pane_scrolls: HashMap::new(),
        }
    }
}

impl EdgeLineView {
    pub fn step(&mut self, state: &ShellState, dt: f32, now_secs: f64) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        let notif_total = state.system_notifications.len() + state.toasts.len();
        if notif_total > self.prev_notif_count {
            self.notif_flash_until = now_secs + 1.8;
        }
        self.prev_notif_count = notif_total;

        let target_open = if state.edge_line_open { 1.0 } else { 0.0 };
        let k = (1.0 - (-16.0 * dt).exp()).clamp(0.0, 1.0);
        let old_open = self.open_progress;
        self.open_progress += (target_open - self.open_progress) * k;
        if (target_open - self.open_progress).abs() < 0.005 {
            self.open_progress = target_open;
        }

        let target_peek = if state.edge_line_peek && !state.edge_line_open { 1.0 } else { 0.0 };
        self.peek_progress += (target_peek - self.peek_progress) * k;
        if (target_peek - self.peek_progress).abs() < 0.005 {
            self.peek_progress = target_peek;
        }

        state.recording_active
            || now_secs < self.notif_flash_until
            || (self.open_progress - old_open).abs() > 1e-4
            || (self.open_progress > 0.0 && self.open_progress < 1.0)
            || (self.peek_progress > 0.0 && self.peek_progress < 1.0)
    }

    fn drain_async_results(&mut self, state: &mut ShellState) {
        if let Ok(mut guard) = self.wifi_pending.try_lock() {
            if let Some(res) = guard.take() {
                match res {
                    Ok(nets) => state.wifi_networks = nets,
                    Err(err) => {
                        if let Ok(mut st) = self.wifi_status.lock() {
                            *st = Some(err);
                        }
                    }
                }
            }
        }
        if let Ok(mut guard) = self.bt_pending.try_lock() {
            if let Some(res) = guard.take() {
                if let Ok(devs) = res {
                    state.bt_devices = devs;
                }
            }
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.edge_line.enabled {
            self.last_strip_rect = Rect::ZERO;
            self.last_peek_rect = Rect::ZERO;
            return;
        }

        self.drain_async_results(state);
        self.step(state, ctx.input.dt, ctx.input.now_secs);

        let scale = ctx.ui_scale;
        let ind_r = indicator_rect(state);
        let hit_pad = 14.0 * scale;
        let ind_hit = Rect::new(
            ind_r.x - hit_pad,
            ind_r.y - hit_pad,
            ind_r.w + hit_pad * 2.0,
            ind_r.h + hit_pad * 2.0,
        );

        // 1. Render 3px edge indicator (workspace highlight, recording pulse, notification flash)
        self.render_indicator(ctx, state, ind_r);

        // 2. Drag indicator along edge
        if !state.edge_line_open && ctx.input.left_pressed && ctx.input.hovered(ind_hit) {
            self.dragging_pos = true;
        }
        if self.dragging_pos {
            let vertical = state.edge_line.edge.is_vertical();
            let raw_pos = if vertical {
                ctx.input.mouse_y / state.screen_h.max(1.0)
            } else {
                ctx.input.mouse_x / state.screen_w.max(1.0)
            };
            state.edge_line.pos = raw_pos.clamp(0.08, 0.92);
            if ctx.input.left_released || !ctx.input.left_down {
                self.dragging_pos = false;
                if (ctx.input.mouse_x - ctx.input.prev_mouse_x).hypot(ctx.input.mouse_y - ctx.input.prev_mouse_y) < 3.0 {
                    state.edge_line_open = true;
                }
                state.actions.push(ShellAction::SaveEdgeLine);
            }
        }

        // 3. Hover PeekFace state & rendering
        let peek_hovered = self.last_peek_rect.w > 0.0 && ctx.input.hovered(self.last_peek_rect);
        state.edge_line_peek = state.edge_line.peek
            && !state.edge_line_open
            && (ctx.input.hovered(ind_hit) || peek_hovered);

        if self.peek_progress > 0.02 && !state.edge_line_open {
            self.render_peek_face(ctx, state, ind_r);
        } else if !state.edge_line_peek {
            self.last_peek_rect = Rect::ZERO;
        }

        // 4. Close-on-leave logic for expanded EdgeStrip
        if state.edge_line_open && state.edge_line.close_on_leave && !self.arrange_mode && self.dragging_pane.is_none() {
            let inside_strip = self.last_strip_rect.w > 0.0 && ctx.input.hovered(self.last_strip_rect);
            if inside_strip || ctx.input.hovered(ind_hit) || ctx.active_focus.is_some() {
                self.leave_since_secs = None;
            } else {
                let since = *self.leave_since_secs.get_or_insert(ctx.input.now_secs);
                if (ctx.input.now_secs - since) * 1000.0 >= state.edge_line.close_delay as f64 {
                    state.edge_line_open = false;
                    self.leave_since_secs = None;
                }
            }
        } else {
            self.leave_since_secs = None;
        }

        // 5. Morphing EdgeStrip + compute_bento collage + ArrangeLayer + 13 panes
        if self.open_progress > 0.01 {
            self.render_edge_strip(ctx, state, ind_r);
        } else {
            self.last_strip_rect = Rect::ZERO;
        }
    }

    fn render_indicator(&self, ctx: &UiCtx<'_>, state: &ShellState, ind_r: Rect) {
        let s = ctx.ui_scale;
        let vertical = state.edge_line.edge.is_vertical();
        let rad = 1.5 * s;
        ctx.draw.fill_rounded_rect(
            ind_r,
            rad,
            rad,
            ctx.colors.role("surface_container_highest").with_alpha(0.75),
        );

        // Workspace segments along indicator
        let ws_count = state.disc_config.work_space_amount.max(1) as usize;
        let active_ws = state.current_workspace.min(ws_count - 1);
        let seg_len = if vertical { ind_r.h } else { ind_r.w } / ws_count as f32;
        let active_r = if vertical {
            Rect::new(ind_r.x, ind_r.y + active_ws as f32 * seg_len, ind_r.w, seg_len.max(4.0))
        } else {
            Rect::new(ind_r.x + active_ws as f32 * seg_len, ind_r.y, seg_len.max(4.0), ind_r.h)
        };
        ctx.draw.fill_rounded_rect(active_r, rad, rad, ctx.accent);

        // Notification flash pulse
        if ctx.input.now_secs < self.notif_flash_until {
            let rem = ((self.notif_flash_until - ctx.input.now_secs) / 1.8) as f32;
            let wave = (0.5 + 0.5 * (ctx.input.now_secs * 10.0).sin()) as f32;
            ctx.draw.fill_rounded_rect(
                ind_r.inset(-1.0, -1.0),
                rad + 1.0,
                rad + 1.0,
                ctx.accent2.with_alpha((rem * wave * 0.9).clamp(0.0, 1.0)),
            );
        }

        // Screen recording breathing pulse
        if state.recording_active {
            let pulse = (0.5 + 0.5 * (ctx.input.now_secs * 4.0).sin()) as f32;
            let rec_col = Rgba::from_rgb_u8(239, 68, 68).with_alpha(0.4 + 0.6 * pulse);
            ctx.draw.fill_rounded_rect(ind_r.inset(-1.5, -1.5), rad + 1.5, rad + 1.5, rec_col);
        }
    }

    fn render_peek_face(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, ind_r: Rect) {
        let s = ctx.ui_scale;
        let w = 248.0 * s;
        let h = 42.0 * s;
        let gap = 8.0 * s;
        let raw_r = match state.edge_line.edge {
            ScreenEdge::Bottom => Rect::new(ind_r.center().x - w * 0.5, ind_r.y - h - gap, w, h),
            ScreenEdge::Top => Rect::new(ind_r.center().x - w * 0.5, ind_r.bottom() + gap, w, h),
            ScreenEdge::Left => Rect::new(ind_r.right() + gap, ind_r.center().y - h * 0.5, w, h),
            ScreenEdge::Right => Rect::new(ind_r.x - w - gap, ind_r.center().y - h * 0.5, w, h),
        };
        let peek_r = clamp_rect_to_screen(raw_r, state.screen_w, state.screen_h, 8.0 * s);
        self.last_peek_rect = peek_r;

        let alpha = self.peek_progress.clamp(0.0, 1.0);
        let mut chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container_high").set_alpha(0.95),
            12.0 * s,
        );
        chrome.opacity = alpha;
        let _ = draw_chrome_frame(ctx.draw, peek_r, &chrome);

        let fam = ctx.font_ui().to_string();
        let time_str = format!("{:02}:{:02}", state.now_local.hour, state.now_local.minute);
        let time_r = Rect::new(peek_r.x + 10.0 * s, peek_r.y, 48.0 * s, peek_r.h);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &time_str,
            time_r,
            &fam,
            13.0 * s,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );

        let bat_txt = if state.battery.present {
            format!("{}%", state.battery.percentage)
        } else {
            "AC".to_string()
        };
        let bat_r = Rect::new(time_r.right() + 2.0 * s, peek_r.y, 40.0 * s, peek_r.h);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &bat_txt,
            bat_r,
            &fam,
            11.5 * s,
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant").with_alpha(alpha),
        );

        // Notification badge
        let notif_n = state.system_notifications.len() + state.toasts.len();
        let notif_r = Rect::new(bat_r.right() + 2.0 * s, peek_r.y + 9.0 * s, 26.0 * s, 24.0 * s);
        let _ = ctx.draw.draw_icon(
            ctx.fonts,
            if state.notifications_cfg.dnd { "notifications_off" } else { "notifications" },
            notif_r,
            14.0 * s,
            if notif_n > 0 { ctx.accent } else { ctx.colors.role("on_surface_variant") }.with_alpha(alpha),
        );
        if notif_n > 0 {
            ctx.draw.draw_circle(
                Point::new(notif_r.right() - 4.0 * s, notif_r.y + 4.0 * s),
                6.5 * s,
                ctx.accent.with_alpha(alpha),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{}", notif_n.min(99)),
                Rect::new(notif_r.right() - 10.5 * s, notif_r.y - 2.5 * s, 13.0 * s, 13.0 * s),
                &fam,
                8.5 * s,
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_primary").with_alpha(alpha),
            );
        }

        // 3 quick tool buttons: shot, record, sound
        let btn_w = 28.0 * s;
        let btn_y = peek_r.y + (peek_r.h - btn_w) * 0.5;
        let shot_r = Rect::new(peek_r.right() - btn_w * 3.0 - 14.0 * s, btn_y, btn_w, btn_w);
        let rec_r = Rect::new(peek_r.right() - btn_w * 2.0 - 10.0 * s, btn_y, btn_w, btn_w);
        let snd_r = Rect::new(peek_r.right() - btn_w - 6.0 * s, btn_y, btn_w, btn_w);

        let mut hit_tool = false;
        if draw_button(ctx, shot_r, "", Some("screenshot"), false) {
            state.actions.push(ShellAction::TakeScreenshotRegion);
            hit_tool = true;
        }
        if draw_button(ctx, rec_r, "", Some("videocam"), state.recording_active) {
            state.actions.push(ShellAction::ToggleRecord);
            hit_tool = true;
        }
        let snd_icon = if state.audio.muted { "volume_off" } else { "volume_up" };
        if draw_button(ctx, snd_r, "", Some(snd_icon), !state.audio.muted) {
            state.actions.push(ShellAction::ToggleMute);
            hit_tool = true;
        }
        if ctx.input.hovered(snd_r) && ctx.input.wheel_delta.abs() > 0.001 {
            let next = (state.audio.volume + ctx.input.wheel_delta * 0.05).clamp(0.0, 1.5);
            state.actions.push(ShellAction::SetVolume(next));
        }

        // Clicking peek body opens full EdgeStrip
        if !hit_tool && ctx.input.clicked(peek_r) {
            state.edge_line_open = true;
        }
    }

    fn render_edge_strip(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, ind_r: Rect) {
        let s = ctx.ui_scale;
        let target_r = expanded_strip_rect(state);
        let t = ease_out_cubic(self.open_progress);
        let morphed = Rect::new(
            ind_r.x + (target_r.x - ind_r.x) * t,
            ind_r.y + (target_r.y - ind_r.y) * t,
            ind_r.w + (target_r.w - ind_r.w) * t,
            ind_r.h + (target_r.h - ind_r.h) * t,
        );
        self.last_strip_rect = morphed;

        let mut chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").set_alpha(0.96),
            16.0 * s,
        );
        chrome.opacity = t;
        let _ = draw_chrome_frame(ctx.draw, morphed, &chrome);

        if t < 0.35 || morphed.w < 120.0 || morphed.h < 90.0 {
            return;
        }

        let _clip = ClipGuard::push(ctx.draw, morphed.inset(2.0, 2.0));
        let pad = 12.0 * s;
        let header_h = 34.0 * s;
        let header_r = Rect::new(morphed.x + pad, morphed.y + pad, morphed.w - pad * 2.0, header_h);

        // Ensure active_tab is valid
        if state.edge_line.tabs.is_empty() {
            state.edge_line.tabs.push(EdgeTabConfig::default());
        }
        if state.edge_line.active_tab >= state.edge_line.tabs.len() {
            state.edge_line.active_tab = 0;
        }

        // Right-side control buttons: MinimalMode, Arrange, Add Tab, Close
        let btn_h = 28.0 * s;
        let close_r = Rect::new(header_r.right() - 28.0 * s, header_r.y + 3.0 * s, 28.0 * s, btn_h);
        let min_r = Rect::new(close_r.x - 82.0 * s, header_r.y + 3.0 * s, 76.0 * s, btn_h);
        let arr_r = Rect::new(min_r.x - 82.0 * s, header_r.y + 3.0 * s, 76.0 * s, btn_h);
        let add_tab_r = Rect::new(arr_r.x - 32.0 * s, header_r.y + 3.0 * s, 26.0 * s, btn_h);

        if draw_button(ctx, close_r, "", Some("close"), false) {
            state.edge_line_open = false;
            self.arrange_mode = false;
        }
        if draw_button(ctx, min_r, "Minimal", None, state.edge_line.minimal) {
            state.edge_line.minimal = !state.edge_line.minimal;
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        if draw_button(ctx, arr_r, "Arrange", None, self.arrange_mode) {
            self.arrange_mode = !self.arrange_mode;
            self.dragging_pane = None;
        }
        if draw_button(ctx, add_tab_r, "+", None, false) {
            let n = state.edge_line.tabs.len() + 1;
            state.edge_line.tabs.push(EdgeTabConfig {
                name: format!("Tab {n}"),
                icon: "dashboard".into(),
                panels: vec!["notes".into()],
                layout: None,
            });
            state.edge_line.active_tab = state.edge_line.tabs.len() - 1;
            state.actions.push(ShellAction::SaveEdgeLine);
        }

        // Tab pills on left of header
        let tabs_avail_w = (add_tab_r.x - header_r.x - 8.0 * s).max(40.0);
        let tab_count = state.edge_line.tabs.len().max(1);
        let tab_w = (tabs_avail_w / tab_count as f32).min(112.0 * s);
        let mut tab_rects = Vec::with_capacity(tab_count);
        for i in 0..tab_count {
            let tr = Rect::new(header_r.x + i as f32 * tab_w, header_r.y + 3.0 * s, tab_w - 4.0 * s, btn_h);
            let name = state.edge_line.tabs[i].name.clone();
            let icon = state.edge_line.tabs[i].icon.clone();
            let active = i == state.edge_line.active_tab;
            if draw_button(ctx, tr, &name, Some(&icon), active) {
                state.edge_line.active_tab = i;
                self.dragging_pane = None;
            }
            tab_rects.push(tr);
        }

        // Bento Collage area
        let add_strip_h = if self.arrange_mode { 34.0 * s } else { 0.0 };
        let body_r = Rect::new(
            morphed.x + pad,
            header_r.bottom() + 8.0 * s,
            morphed.w - pad * 2.0,
            (morphed.bottom() - pad - header_r.bottom() - 8.0 * s - add_strip_h).max(40.0),
        );

        let active_tab = state.edge_line.active_tab;
        let panels = state.edge_line.tabs[active_tab].panels.clone();
        let flat = !state.edge_line.edge.is_vertical();
        let gap = (10.0 * s).round() as i32;
        let (bw, bh, boxes) = compute_bento(
            &panels,
            body_r.w.round() as i32,
            body_r.h.round() as i32,
            flat,
            gap,
        );

        let sx = if bw as f32 > body_r.w && bw > 0 {
            body_r.w / bw as f32
        } else {
            1.0
        };
        let sy = if bh as f32 > body_r.h && bh > 0 {
            body_r.h / bh as f32
        } else {
            1.0
        };
        let fit = sx.min(sy);
        let ox = body_r.x + (body_r.w - bw as f32 * fit).max(0.0) * 0.5;
        let oy = body_r.y + (body_r.h - bh as f32 * fit).max(0.0) * 0.5;

        let scaled_boxes: Vec<(usize, BentoBox, Rect)> = boxes
            .into_iter()
            .enumerate()
            .map(|(idx, b)| {
                let r = Rect::new(
                    ox + b.x as f32 * fit,
                    oy + b.y as f32 * fit,
                    (b.w as f32 * fit).max(40.0),
                    (b.h as f32 * fit).max(40.0),
                );
                (idx, b, r)
            })
            .collect();

        // Render each pane inside its BentoBox
        for (idx, b, pane_r) in &scaled_boxes {
            let p_chrome = theme_chrome(
                ctx.theme,
                ctx.colors,
                ctx.colors.role("surface_container_low"),
                12.0 * s,
            );
            let _ = draw_chrome_frame(ctx.draw, *pane_r, &p_chrome);

            let title = pane_title(&b.id, ctx.theme);
            let title_h = 26.0 * s;
            let title_r = Rect::new(pane_r.x + 10.0 * s, pane_r.y + 4.0 * s, pane_r.w - 20.0 * s, title_h);
            let fam = ctx.font_display().to_string();
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &title,
                title_r,
                &fam,
                12.0 * s,
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent,
            );

            let inner_r = Rect::new(
                pane_r.x + 8.0 * s,
                pane_r.y + title_h + 4.0 * s,
                (pane_r.w - 16.0 * s).max(16.0),
                (pane_r.h - title_h - 12.0 * s).max(16.0),
            );

            if !self.arrange_mode {
                let _pclip = ClipGuard::push(ctx.draw, inner_r);
                self.render_pane_body(ctx, state, &b.id, inner_r);
            } else {
                self.render_arrange_overlay(ctx, state, active_tab, *idx, &b.id, *pane_r);
            }
        }

        // ArrangeLayer drag-and-drop finalization & Add Pane shelf
        if self.arrange_mode {
            self.handle_arrange_drag_and_shelf(ctx, state, active_tab, &scaled_boxes, &tab_rects, morphed, pad);
        }
    }

    fn render_arrange_overlay(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        active_tab: usize,
        idx: usize,
        id: &str,
        pane_r: Rect,
    ) {
        let s = ctx.ui_scale;
        let is_dragged = self.dragging_pane == Some(idx);
        let hovered = ctx.input.hovered(pane_r);
        let overlay_col = if is_dragged {
            ctx.accent.with_alpha(0.28)
        } else if hovered {
            ctx.accent.with_alpha(0.14)
        } else {
            ctx.colors.role("surface_variant").with_alpha(0.22)
        };
        ctx.draw.fill_rounded_rect(pane_r, 10.0 * s, 10.0 * s, overlay_col);
        ctx.draw.stroke_rounded_rect(
            pane_r,
            10.0 * s,
            10.0 * s,
            if is_dragged || hovered { ctx.accent } else { ctx.colors.role("outline") },
            1.6,
        );

        let rm_r = Rect::new(pane_r.right() - 28.0 * s, pane_r.y + 4.0 * s, 24.0 * s, 24.0 * s);
        if draw_button(ctx, rm_r, "", Some("close"), false) {
            if idx < state.edge_line.tabs[active_tab].panels.len() {
                state.edge_line.tabs[active_tab].panels.remove(idx);
                state.actions.push(ShellAction::SaveEdgeLine);
            }
            return;
        }

        let fam = ctx.font_ui().to_string();
        let hint = format!("#{}  {}  (drag to reorder)", idx + 1, id);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hint,
            pane_r.inset(10.0 * s, 10.0 * s),
            &fam,
            12.0 * s,
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::Wrap,
            ctx.colors.role("on_surface"),
        );

        if ctx.input.left_pressed && hovered && !ctx.input.hovered(rm_r) {
            self.dragging_pane = Some(idx);
        }
    }

    fn handle_arrange_drag_and_shelf(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        active_tab: usize,
        boxes: &[(usize, BentoBox, Rect)],
        tab_rects: &[Rect],
        morphed: Rect,
        pad: f32,
    ) {
        let s = ctx.ui_scale;
        let mx = ctx.input.mouse_x;
        let my = ctx.input.mouse_y;

        if let Some(src_idx) = self.dragging_pane {
            let ghost = Rect::new(mx - 54.0 * s, my - 18.0 * s, 108.0 * s, 36.0 * s);
            ctx.draw.fill_rounded_rect(ghost, 8.0 * s, 8.0 * s, ctx.accent.with_alpha(0.85));
            let fam = ctx.font_ui().to_string();
            let lbl = state.edge_line.tabs[active_tab]
                .panels
                .get(src_idx)
                .map(String::as_str)
                .unwrap_or("pane");
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                lbl,
                ghost,
                &fam,
                12.0 * s,
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_primary"),
            );

            if ctx.input.left_released || !ctx.input.left_down {
                if let Some((dst_idx, _, _)) = boxes.iter().find(|(i, _, r)| *i != src_idx && r.contains(Point::new(mx, my))) {
                    if reorder_tab_panel(&mut state.edge_line.tabs[active_tab].panels, src_idx, *dst_idx) {
                        state.actions.push(ShellAction::SaveEdgeLine);
                    }
                } else if let Some((dst_tab, _)) = tab_rects.iter().enumerate().find(|(ti, r)| *ti != active_tab && r.contains(Point::new(mx, my))) {
                    if move_pane_to_tab(&mut state.edge_line.tabs, active_tab, src_idx, dst_tab) {
                        state.actions.push(ShellAction::SaveEdgeLine);
                    }
                }
                self.dragging_pane = None;
            }
        }

        // Bottom shelf: add missing panes to active tab
        let cur = &state.edge_line.tabs[active_tab].panels;
        let missing: Vec<&str> = ALL_EDGE_PANES
            .iter()
            .copied()
            .filter(|id| !cur.iter().any(|p| p == id))
            .collect();
        if !missing.is_empty() {
            let shelf_y = morphed.bottom() - pad - 28.0 * s;
            let mut sx = morphed.x + pad;
            let chip_h = 26.0 * s;
            for id in missing {
                let cw = (id.len() as f32 * 7.2 + 24.0) * s;
                if sx + cw > morphed.right() - pad {
                    break;
                }
                let cr = Rect::new(sx, shelf_y, cw, chip_h);
                if draw_button(ctx, cr, &format!("+{id}"), None, false) {
                    state.edge_line.tabs[active_tab].panels.push(id.to_string());
                    state.actions.push(ShellAction::SaveEdgeLine);
                }
                sx += cw + 4.0 * s;
            }
        }
    }

    fn render_pane_body(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        id: &str,
        rect: Rect,
    ) {
        match id {
            "workspaces" => self.pane_workspaces(ctx, state, rect),
            "calendar" => self.pane_calendar(ctx, state, rect),
            "media" => self.pane_media(ctx, state, rect),
            "wifi" => self.pane_wifi(ctx, state, rect),
            "bluetooth" => self.pane_bluetooth(ctx, state, rect),
            "dns" => self.pane_dns(ctx, state, rect),
            "vpn" => self.pane_vpn(ctx, state, rect),
            "sound" => self.pane_sound(ctx, state, rect),
            "system" => self.pane_system(ctx, state, rect),
            "notes" => self.pane_notes(ctx, state, rect),
            "notifications" => self.pane_notifications(ctx, state, rect),
            "tray" => self.pane_tray(ctx, state, rect),
            "commands" => self.pane_commands(ctx, state, rect),
            _ => {}
        }
    }

    // ── Pane 1: Workspaces ────────────────────────────────────────────────────
    fn pane_workspaces(&self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let count = state.disc_config.work_space_amount.max(1) as usize;
        let cols = count.min(5);
        let btn_w = (r.w / cols as f32) - 4.0 * s;
        let btn_h = 30.0 * s;

        for i in 0..count {
            let col = i % cols;
            let row = i / cols;
            let br = Rect::new(
                r.x + col as f32 * (btn_w + 4.0 * s),
                r.y + row as f32 * (btn_h + 4.0 * s),
                btn_w,
                btn_h,
            );
            if draw_button(ctx, br, &format!("WS {}", i + 1), None, i == state.current_workspace) {
                state.actions.push(ShellAction::GoToWorkspace(i));
            }
        }

        let rows_used = (count + cols - 1) / cols;
        let mut wy = r.y + rows_used as f32 * (btn_h + 4.0 * s) + 6.0 * s;
        let fam = ctx.font_ui().to_string();
        for w in state.windows.iter().filter(|w| w.is_visible && !w.title.is_empty()).take(4) {
            if wy + 22.0 * s > r.bottom() {
                break;
            }
            let row_r = Rect::new(r.x, wy, r.w - 24.0 * s, 20.0 * s);
            let close_r = Rect::new(r.right() - 20.0 * s, wy, 20.0 * s, 20.0 * s);
            if draw_button(ctx, row_r, &w.title, None, false) {
                state.actions.push(ShellAction::FocusWindow(w.hwnd));
            }
            if draw_button(ctx, close_r, "×", None, false) {
                state.actions.push(ShellAction::CloseWindow(w.hwnd));
            }
            let _ = &fam;
            wy += 22.0 * s;
        }
    }

    // ── Pane 2: Calendar ──────────────────────────────────────────────────────
    fn pane_calendar(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let nav_h = 24.0 * s;
        let prev_r = Rect::new(r.x, r.y, 26.0 * s, nav_h);
        let next_r = Rect::new(r.right() - 26.0 * s, r.y, 26.0 * s, nav_h);
        if draw_button(ctx, prev_r, "", Some("chevron_left"), false) {
            if self.cal_month == 1 {
                self.cal_month = 12;
                self.cal_year -= 1;
            } else {
                self.cal_month -= 1;
            }
        }
        if draw_button(ctx, next_r, "", Some("chevron_right"), false) {
            if self.cal_month == 12 {
                self.cal_month = 1;
                self.cal_year += 1;
            } else {
                self.cal_month += 1;
            }
        }

        let month_dt = DateTime::from_local(self.cal_year, self.cal_month, 1, 12, 0, 0, state.now_local.utc_offset_mins);
        let hdr = format!("{} {}  ·  W{}", month_dt.month_name(), self.cal_year, Clocks::iso_week(state.now_local));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr,
            Rect::new(prev_r.right() + 4.0 * s, r.y, next_r.x - prev_r.right() - 8.0 * s, nav_h),
            &fam,
            12.0 * s,
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );

        let lore_y = r.y + nav_h + 2.0 * s;
        let lore_txt = match ctx.theme {
            ThemeId::Devaloka => {
                let p = Deva::panchang(state.now_local, &Sky::current_site());
                format!("{} · {}", p.tithi_line, p.nakshatra_name)
            }
            ThemeId::Grimoire | ThemeId::Observatory => {
                let m = Sky::moon(state.now_local);
                format!("{} · {:.0}% lit", Sky::phase_name(&m), m.illum * 100.0)
            }
            _ => format!("Day {} of year", Clocks::day_of_year(state.now_local)),
        };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &lore_txt,
            Rect::new(r.x, lore_y, r.w, 16.0 * s),
            &fam,
            10.5 * s,
            FontWeight::Regular,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant"),
        );

        let col_w = r.w / 7.0;
        let wd_y = lore_y + 18.0 * s;
        for (i, wd) in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].iter().enumerate() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                wd,
                Rect::new(r.x + i as f32 * col_w, wd_y, col_w, 16.0 * s),
                &fam,
                10.0 * s,
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
        }

        let start_wd = month_dt.weekday as usize;
        let dim = days_in_month(self.cal_year, self.cal_month);
        let grid_y = wd_y + 18.0 * s;
        let cell_h = 22.0 * s;
        for day in 1..=dim {
            let slot = start_wd + (day as usize - 1);
            let gx = slot % 7;
            let gy = slot / 7;
            let cr = Rect::new(r.x + gx as f32 * col_w + 1.0, grid_y + gy as f32 * cell_h, col_w - 2.0, cell_h - 2.0);
            let is_today = self.cal_year == state.now_local.year
                && self.cal_month == state.now_local.month
                && day == state.now_local.day;
            let is_sel = day == self.cal_selected_day;
            let date_key = format!("{:04}-{:02}-{:02}", self.cal_year, self.cal_month, day);
            let has_note = !state.calendar_notes.notes_for(&date_key).is_empty();

            if is_today || is_sel {
                ctx.draw.fill_rounded_rect(
                    cr,
                    6.0 * s,
                    6.0 * s,
                    if is_today { ctx.accent } else { ctx.accent.with_alpha(0.28) },
                );
            }
            if ctx.input.clicked(cr) {
                self.cal_selected_day = day;
            }
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{day}"),
                cr,
                &fam,
                11.0 * s,
                if is_today { FontWeight::Bold } else { FontWeight::Regular },
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                if is_today { ctx.colors.role("on_primary") } else { ctx.colors.role("on_surface") },
            );
            if has_note {
                ctx.draw.draw_circle(
                    Point::new(cr.center().x, cr.bottom() - 2.5 * s),
                    1.8 * s,
                    if is_today { ctx.colors.role("on_primary") } else { ctx.accent },
                );
            }
        }

        // Selected day note entry
        let note_y = grid_y + 6.0 * cell_h + 4.0 * s;
        if note_y + 52.0 * s <= r.bottom() {
            let key = format!("{:04}-{:02}-{:02}", self.cal_year, self.cal_month, self.cal_selected_day.min(dim));
            let day_notes = state.calendar_notes.notes_for(&key);
            let preview = day_notes.first().map(|n| n.text.as_str()).unwrap_or("No notes for day");
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                preview,
                Rect::new(r.x, note_y, r.w, 18.0 * s),
                &fam,
                11.0 * s,
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
            let inp_r = Rect::new(r.x, note_y + 20.0 * s, r.w - 34.0 * s, 26.0 * s);
            let add_r = Rect::new(inp_r.right() + 4.0 * s, note_y + 20.0 * s, 30.0 * s, 26.0 * s);
            let submitted = draw_text_field(ctx, inp_r, &mut self.cal_note_input, "edgeline_cal_note");
            if (submitted || draw_button(ctx, add_r, "+", None, false)) && !self.cal_note_input.text.trim().is_empty() {
                let text = self.cal_note_input.text.trim().to_string();
                let entry = CalendarNote {
                    id: format!("cn-{}", now_ms()),
                    text,
                    time: now_ms(),
                    repeat: "none".into(),
                };
                state.calendar_notes.by_date.entry(key).or_default().push(entry);
                self.cal_note_input.clear();
                state.actions.push(ShellAction::SaveCalendarNotes);
            }
        }
    }

    // ── Pane 3: Media + CAVA ──────────────────────────────────────────────────
    fn pane_media(&self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let (title, artist, playing, pos_ms, dur_ms) = match &state.media {
            Some(m) => (
                if m.title.is_empty() { "No track".to_string() } else { m.title.clone() },
                m.artist.clone(),
                m.status == MediaPlaybackStatus::Playing,
                m.position_ms,
                m.duration_ms.max(1),
            ),
            None => (
                WidgetWords::word(WidgetWordKey::MusicIdle, ctx.theme).to_string(),
                String::new(),
                false,
                0,
                1,
            ),
        };

        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &title,
            Rect::new(r.x, r.y, r.w, 20.0 * s),
            &fam,
            13.0 * s,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &artist,
            Rect::new(r.x, r.y + 20.0 * s, r.w, 16.0 * s),
            &fam,
            11.5 * s,
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant"),
        );

        let prog_r = Rect::new(r.x, r.y + 42.0 * s, r.w, 6.0 * s);
        let frac = (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0);
        draw_progress_bar(ctx, prog_r, frac, ctx.accent);
        if ctx.input.clicked(prog_r.inset(-2.0, -4.0)) && dur_ms > 1 {
            let f = ((ctx.input.mouse_x - prog_r.x) / prog_r.w.max(1.0)).clamp(0.0, 1.0);
            let _ = MediaController::seek_ms((dur_ms as f32 * f) as u64);
        }

        let time_str = format!(
            "{} / {}",
            format_duration_mmss(pos_ms / 1000),
            format_duration_mmss(dur_ms / 1000)
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &time_str,
            Rect::new(r.x, r.y + 52.0 * s, r.w, 14.0 * s),
            &fam,
            10.0 * s,
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant"),
        );

        // Transport controls
        let btn_y = r.y + 70.0 * s;
        let btn_w = 34.0 * s;
        let cx = r.center().x;
        let prev_r = Rect::new(cx - btn_w * 1.7, btn_y, btn_w, 28.0 * s);
        let play_r = Rect::new(cx - btn_w * 0.5, btn_y, btn_w, 28.0 * s);
        let next_r = Rect::new(cx + btn_w * 0.7, btn_y, btn_w, 28.0 * s);

        if draw_button(ctx, prev_r, "", Some("skip_previous"), false) {
            let _ = MediaController::previous();
        }
        if draw_button(ctx, play_r, "", Some(if playing { "pause" } else { "play_arrow" }), playing) {
            let _ = MediaController::toggle_play_pause();
        }
        if draw_button(ctx, next_r, "", Some("skip_next"), false) {
            let _ = MediaController::next();
        }

        // Mini CAVA spectrum
        let spec_y = btn_y + 34.0 * s;
        let spec_h = (r.bottom() - spec_y).max(10.0);
        if spec_h >= 12.0 {
            let bars = 16usize;
            let gap = 3.0 * s;
            let bw = ((r.w - gap * (bars as f32 - 1.0)) / bars as f32).max(2.0);
            for i in 0..bars {
                let v = state.cava_snapshot.values[i * 2].clamp(0.05, 1.0);
                let bh = (spec_h * v).max(2.0);
                let br = Rect::new(r.x + i as f32 * (bw + gap), r.bottom() - bh, bw, bh);
                ctx.draw.fill_rounded_rect(br, bw * 0.5, bw * 0.5, ctx.accent.with_alpha(0.75));
            }
        }
    }

    // ── Pane 4: Wi-Fi ─────────────────────────────────────────────────────────
    fn pane_wifi(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let scan_r = Rect::new(r.x, r.y, 76.0 * s, 26.0 * s);
        let air_r = Rect::new(scan_r.right() + 6.0 * s, r.y, 88.0 * s, 26.0 * s);

        if draw_button(ctx, scan_r, "Scan", Some("refresh"), false) {
            let slot = Arc::clone(&self.wifi_pending);
            std::thread::spawn(move || {
                let res = WifiManager::list_interfaces()
                    .and_then(|ifaces| {
                        let first = ifaces.first().ok_or_else(|| {
                            qs_sys::SysError::NotFound("No Wi-Fi interface".into())
                        })?;
                        let _ = WifiManager::trigger_scan(&first.guid);
                        WifiManager::list_networks(&first.guid)
                    })
                    .map_err(|e| e.to_string());
                if let Ok(mut g) = slot.lock() {
                    *g = Some(res);
                }
            });
        }
        if draw_button(ctx, air_r, "Airplane", None, state.airplane_mode) {
            state.actions.push(ShellAction::ToggleAirplane);
        }

        let mut list_top = r.y + 32.0 * s;
        if let Some(ssid) = self.wifi_password_ssid.clone() {
            let inp_r = Rect::new(r.x, list_top, r.w - 64.0 * s, 26.0 * s);
            let ok_r = Rect::new(inp_r.right() + 4.0 * s, list_top, 60.0 * s, 26.0 * s);
            self.wifi_password_input.masked = true;
            let submit = draw_text_field(ctx, inp_r, &mut self.wifi_password_input, "edgeline_wifi_psk");
            if (submit || draw_button(ctx, ok_r, "Join", None, true)) && !self.wifi_password_input.text.is_empty() {
                let psk = self.wifi_password_input.text.clone();
                let st_slot = Arc::clone(&self.wifi_status);
                let pending_slot = Arc::clone(&self.wifi_pending);
                self.wifi_password_ssid = None;
                self.wifi_password_input.clear();
                std::thread::spawn(move || {
                    if let Ok(ifaces) = WifiManager::list_interfaces() {
                        if let Some(first) = ifaces.first() {
                            let res = WifiManager::connect(&first.guid, &ssid, Some(&psk));
                            if let Ok(mut st) = st_slot.lock() {
                                *st = Some(match &res {
                                    Ok(()) => format!("Connected to {ssid}"),
                                    Err(e) => e.to_string(),
                                });
                            }
                            if let Ok(nets) = WifiManager::list_networks(&first.guid) {
                                if let Ok(mut g) = pending_slot.lock() {
                                    *g = Some(Ok(nets));
                                }
                            }
                        }
                    }
                });
            }
            list_top += 32.0 * s;
        }

        let list_r = Rect::new(r.x, list_top, r.w, (r.bottom() - list_top).max(24.0));
        let row_h = 28.0 * s;
        let scroll = self.pane_scrolls.entry("wifi".into()).or_default();
        scroll.content_height = state.wifi_networks.len() as f32 * row_h;
        scroll.update(list_r, ctx.input);
        let offset = scroll.offset;

        let _lclip = ClipGuard::push(ctx.draw, list_r);
        let nets = state.wifi_networks.clone();
        if nets.is_empty() {
            let msg = self
                .wifi_status
                .try_lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_else(|| "Click Scan to list Wi-Fi networks".into());
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                list_r,
                &fam,
                11.5 * s,
                FontWeight::Regular,
                true,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }

        for (i, net) in nets.iter().enumerate() {
            let y = list_r.y + i as f32 * row_h - offset;
            if y + row_h < list_r.y || y > list_r.bottom() {
                continue;
            }
            let rr = Rect::new(list_r.x, y, list_r.w, row_h - 3.0 * s);
            let label = format!("{}  ({}%)", net.ssid, net.signal_percent);
            if draw_button(ctx, rr, &label, Some(if net.connected { "check" } else { "wifi" }), net.connected) {
                let ssid = net.ssid.clone();
                if net.connected {
                    let pending_slot = Arc::clone(&self.wifi_pending);
                    std::thread::spawn(move || {
                        if let Ok(ifaces) = WifiManager::list_interfaces() {
                            if let Some(first) = ifaces.first() {
                                let _ = WifiManager::disconnect(&first.guid);
                                if let Ok(nets) = WifiManager::list_networks(&first.guid) {
                                    if let Ok(mut g) = pending_slot.lock() {
                                        *g = Some(Ok(nets));
                                    }
                                }
                            }
                        }
                    });
                } else if net.saved || net.security == qs_sys::network::WifiSecurity::Open {
                    let pending_slot = Arc::clone(&self.wifi_pending);
                    std::thread::spawn(move || {
                        if let Ok(ifaces) = WifiManager::list_interfaces() {
                            if let Some(first) = ifaces.first() {
                                let _ = WifiManager::connect(&first.guid, &ssid, None);
                                if let Ok(nets) = WifiManager::list_networks(&first.guid) {
                                    if let Ok(mut g) = pending_slot.lock() {
                                        *g = Some(Ok(nets));
                                    }
                                }
                            }
                        }
                    });
                } else {
                    self.wifi_password_ssid = Some(ssid);
                }
            }
        }
    }

    // ── Pane 5: Bluetooth ─────────────────────────────────────────────────────
    fn pane_bluetooth(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let radio = BluetoothManager::radio_status();
        let scanning = self.bt_scanning.try_lock().map(|g| *g).unwrap_or(false);

        let scan_r = Rect::new(r.x, r.y, 92.0 * s, 26.0 * s);
        let tog_r = Rect::new(scan_r.right() + 6.0 * s, r.y, 88.0 * s, 26.0 * s);

        if draw_button(ctx, scan_r, if scanning { "Scanning…" } else { "Discover" }, Some("bluetooth"), scanning)
            && !scanning
        {
            let pending = Arc::clone(&self.bt_pending);
            let flag = Arc::clone(&self.bt_scanning);
            if let Ok(mut f) = flag.lock() {
                *f = true;
            }
            std::thread::spawn(move || {
                let res = BluetoothManager::list_devices(true).map_err(|e| e.to_string());
                if let Ok(mut g) = pending.lock() {
                    *g = Some(res);
                }
                if let Ok(mut f) = flag.lock() {
                    *f = false;
                }
            });
        }
        if draw_button(ctx, tog_r, if radio.connectable { "BT On" } else { "BT Off" }, None, radio.connectable) {
            let _ = RadioController::set_kind_enabled(RadioKindType::Bluetooth, !radio.connectable);
        }

        let list_r = Rect::new(r.x, r.y + 32.0 * s, r.w, (r.bottom() - r.y - 32.0 * s).max(20.0));
        let row_h = 26.0 * s;
        let scroll = self.pane_scrolls.entry("bluetooth".into()).or_default();
        scroll.content_height = state.bt_devices.len() as f32 * row_h;
        scroll.update(list_r, ctx.input);
        let offset = scroll.offset;

        let _lclip = ClipGuard::push(ctx.draw, list_r);
        if state.bt_devices.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                if radio.present { "No paired Bluetooth devices" } else { "No Bluetooth adapter detected" },
                list_r,
                &fam,
                11.5 * s,
                FontWeight::Regular,
                true,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }
        for (i, dev) in state.bt_devices.iter().enumerate() {
            let y = list_r.y + i as f32 * row_h - offset;
            if y + row_h < list_r.y || y > list_r.bottom() {
                continue;
            }
            let rr = Rect::new(list_r.x, y, list_r.w, row_h - 3.0 * s);
            let status = if dev.connected { "Connected" } else if dev.paired { "Paired" } else { &dev.category };
            let txt = format!("{}  ·  {}", dev.name, status);
            let _ = draw_button(ctx, rr, &txt, Some("bluetooth"), dev.connected);
        }
    }

    // ── Pane 6: DNS ───────────────────────────────────────────────────────────
    fn pane_dns(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let presets: [(&str, &str, &str); 4] = [
            ("Cloudflare", "1.1.1.1", "cloudflare-dns.com"),
            ("Quad9", "9.9.9.9", "dns.quad9.net"),
            ("Google", "8.8.8.8", "dns.google"),
            ("AdGuard", "94.140.14.14", "dns.adguard-dns.com"),
        ];

        let probing = self.dns_probing.try_lock().map(|g| *g).unwrap_or(false);
        let probe_btn = Rect::new(r.x, r.y, 118.0 * s, 26.0 * s);
        let dhcp_btn = Rect::new(probe_btn.right() + 6.0 * s, r.y, 100.0 * s, 26.0 * s);

        if draw_button(ctx, probe_btn, if probing { "Probing…" } else { "Probe DoT/UDP" }, Some("dns"), probing)
            && !probing
        {
            let map_arc = Arc::clone(&self.dns_probe_results);
            let flag = Arc::clone(&self.dns_probing);
            if let Ok(mut f) = flag.lock() {
                *f = true;
            }
            std::thread::spawn(move || {
                for (_, ip_s, sni) in presets {
                    if let Ok(ip) = ip_s.parse::<IpAddr>() {
                        let res = DnsResolver::probe_server(ip, sni, "example.com", Duration::from_millis(1200));
                        if let Ok(mut m) = map_arc.lock() {
                            m.insert(ip_s.to_string(), res);
                        }
                    }
                }
                if let Ok(mut f) = flag.lock() {
                    *f = false;
                }
            });
        }
        if draw_button(ctx, dhcp_btn, "Reset DHCP", None, false) {
            let iface = self.dns_iface.clone();
            let st_arc = Arc::clone(&self.dns_status);
            std::thread::spawn(move || {
                let res = reset_interface_dns_dhcp(&iface);
                if let Ok(mut g) = st_arc.lock() {
                    *g = Some(match res {
                        Ok(()) => format!("Reset {iface} to DHCP"),
                        Err(e) => e.to_string(),
                    });
                }
            });
        }

        let results = self.dns_probe_results.try_lock().map(|g| g.clone()).unwrap_or_default();
        let row_h = 34.0 * s;
        for (i, (default_name, ip_s, _)) in presets.iter().enumerate() {
            let y = r.y + 34.0 * s + i as f32 * row_h;
            if y + row_h > r.bottom() - 20.0 * s {
                break;
            }
            let name = state.dns_cfg.labels.get(*ip_s).map(String::as_str).unwrap_or(*default_name);
            let metrics = match results.get(*ip_s) {
                Some(p) => {
                    let udp = p.udp_latency_ms.map(|ms| format!("{ms}ms")).unwrap_or_else(|| "--".into());
                    let dot = p.dot_latency_ms.map(|ms| format!("{ms}ms")).unwrap_or_else(|| "--".into());
                    let hij = if p.udp_intercepted { " [HIJACK!]" } else { "" };
                    format!("{name} ({ip_s})  UDP:{udp} DoT:{dot}{hij}")
                }
                None => format!("{name} ({ip_s})"),
            };
            let btn_r = Rect::new(r.x, y, r.w, row_h - 4.0 * s);
            if draw_button(ctx, btn_r, &metrics, Some("public"), false) {
                let iface = self.dns_iface.clone();
                let ip = ip_s.to_string();
                let st_arc = Arc::clone(&self.dns_status);
                std::thread::spawn(move || {
                    let res = set_interface_dns(&iface, &ip, None);
                    if let Ok(mut g) = st_arc.lock() {
                        *g = Some(match res {
                            Ok(()) => format!("Set {iface} DNS -> {ip}"),
                            Err(e) => e.to_string(),
                        });
                    }
                });
            }
        }

        if let Ok(g) = self.dns_status.try_lock() {
            if let Some(msg) = &*g {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    msg,
                    Rect::new(r.x, r.bottom() - 18.0 * s, r.w, 18.0 * s),
                    &fam,
                    10.5 * s,
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.colors.role("on_surface_variant"),
                );
            }
        }
    }

    // ── Pane 7: VPN (WireGuard) ───────────────────────────────────────────────
    fn pane_vpn(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        if ctx.input.now_secs - self.vpn_last_refresh > 8.0 {
            self.vpn_last_refresh = ctx.input.now_secs;
            self.vpn_profiles = WireGuardManager::list_profiles(Some(&state.paths.config_dir));
        }

        let refresh_r = Rect::new(r.x, r.y, 92.0 * s, 26.0 * s);
        if draw_button(ctx, refresh_r, "Refresh", Some("refresh"), false) {
            self.vpn_profiles = WireGuardManager::list_profiles(Some(&state.paths.config_dir));
        }

        let mut y = r.y + 32.0 * s;
        if self.vpn_profiles.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "No WireGuard .conf tunnels found",
                Rect::new(r.x, y, r.w, 40.0 * s),
                &fam,
                11.5 * s,
                FontWeight::Regular,
                true,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }
        for prof in &self.vpn_profiles {
            if y + 28.0 * s > r.bottom() {
                break;
            }
            let lbl = if prof.active {
                format!("{}  (Active)", prof.name)
            } else if let Some(ep) = &prof.endpoint {
                format!("{}  ·  {ep}", prof.name)
            } else {
                prof.name.clone()
            };
            let rr = Rect::new(r.x, y, r.w, 26.0 * s);
            if draw_button(ctx, rr, &lbl, Some("vpn_lock"), prof.active) {
                let path = prof.path.clone();
                let name = prof.name.clone();
                let active = prof.active;
                let st_arc = Arc::clone(&self.vpn_status);
                std::thread::spawn(move || {
                    let res = if active {
                        WireGuardManager::disconnect(&name)
                    } else {
                        WireGuardManager::connect(&path)
                    };
                    if let Ok(mut g) = st_arc.lock() {
                        *g = Some(match res {
                            Ok(()) => format!("{} tunnel {name}", if active { "Stopped" } else { "Started" }),
                            Err(e) => e.to_string(),
                        });
                    }
                });
            }
            y += 30.0 * s;
        }
        if let Ok(g) = self.vpn_status.try_lock() {
            if let Some(msg) = &*g {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    msg,
                    Rect::new(r.x, r.bottom() - 18.0 * s, r.w, 18.0 * s),
                    &fam,
                    10.5 * s,
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.colors.role("on_surface_variant"),
                );
            }
        }
    }

    // ── Pane 8: Sound ─────────────────────────────────────────────────────────
    fn pane_sound(&self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let mute_r = Rect::new(r.x, r.y, 32.0 * s, 28.0 * s);
        let slider_r = Rect::new(mute_r.right() + 8.0 * s, r.y, (r.w - 88.0 * s).max(40.0), 28.0 * s);
        let pct_r = Rect::new(slider_r.right() + 4.0 * s, r.y, 44.0 * s, 28.0 * s);

        if draw_button(ctx, mute_r, "", Some(if state.audio.muted { "volume_off" } else { "volume_up" }), state.audio.muted) {
            state.actions.push(ShellAction::ToggleMute);
        }
        let mut vol = state.audio.volume;
        if draw_slider(ctx, slider_r, &mut vol, 0.0, 1.5, "edgeline_sound_vol") {
            state.actions.push(ShellAction::SetVolume(vol));
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{:.0}%", vol * 100.0),
            pct_r,
            &fam,
            11.5 * s,
            FontWeight::SemiBold,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );

        let mut dy = r.y + 34.0 * s;
        for dev in state.audio.devices.iter().take(4) {
            if dy + 24.0 * s > r.bottom() {
                break;
            }
            let dr = Rect::new(r.x, dy, r.w, 22.0 * s);
            if draw_button(ctx, dr, &dev.name, Some(if dev.is_default { "check" } else { "volume_up" }), dev.is_default) {
                state.actions.push(ShellAction::SetAudioSink(dev.id.clone()));
            }
            dy += 25.0 * s;
        }
    }

    // ── Pane 9: System ────────────────────────────────────────────────────────
    fn pane_system(&self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let rows: [(&str, String, f32); 3] = [
            (
                WidgetWords::word(WidgetWordKey::Cpu, ctx.theme),
                format!("{:.0}%", state.vitals.cpu_percent),
                (state.vitals.cpu_percent / 100.0).clamp(0.0, 1.0),
            ),
            (
                WidgetWords::word(WidgetWordKey::Ram, ctx.theme),
                format!("{:.0}% ({}M)", state.vitals.ram_percent, state.vitals.ram_used_mb),
                (state.vitals.ram_percent / 100.0).clamp(0.0, 1.0),
            ),
            (
                WidgetWords::word(WidgetWordKey::Disk, ctx.theme),
                format!("{:.0}%", state.vitals.disk_percent),
                (state.vitals.disk_percent / 100.0).clamp(0.0, 1.0),
            ),
        ];

        let mut y = r.y;
        for (lbl, val, frac) in rows {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                lbl,
                Rect::new(r.x, y, r.w * 0.5, 16.0 * s),
                &fam,
                11.0 * s,
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &val,
                Rect::new(r.x + r.w * 0.5, y, r.w * 0.5, 16.0 * s),
                &fam,
                11.0 * s,
                FontWeight::SemiBold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            draw_progress_bar(ctx, Rect::new(r.x, y + 18.0 * s, r.w, 6.0 * s), frac, ctx.accent);
            y += 30.0 * s;
        }

        let temp_str = state
            .vitals
            .temp_celsius
            .map(|t| format!("{t:.0}°C"))
            .unwrap_or_else(|| "--°C".into());
        let info = format!(
            "{}: {}   ·   {}: {}   ·   ↓{} ↑{}",
            WidgetWords::word(WidgetWordKey::Temp, ctx.theme),
            temp_str,
            WidgetWords::word(WidgetWordKey::Uptime, ctx.theme),
            format_uptime(state.vitals.uptime_secs),
            format_rate(state.throughput.rx_bytes_per_sec),
            format_rate(state.throughput.tx_bytes_per_sec),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &info,
            Rect::new(r.x, y + 4.0 * s, r.w, 28.0 * s),
            &fam,
            10.5 * s,
            FontWeight::Regular,
            false,
            TextAlign::TopLeft,
            TextWrap::Wrap,
            ctx.colors.role("on_surface_variant"),
        );

        let prof_r = Rect::new(r.x, r.bottom() - 28.0 * s, r.w, 26.0 * s);
        if draw_button(
            ctx,
            prof_r,
            &format!("Power: {}", state.power_profile.label()),
            Some("speed"),
            false,
        ) {
            state.actions.push(ShellAction::CyclePowerProfile);
        }
    }

    // ── Pane 10: Notes ────────────────────────────────────────────────────────
    fn pane_notes(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let inp_r = Rect::new(r.x, r.y, (r.w - 34.0 * s).max(40.0), 26.0 * s);
        let add_r = Rect::new(inp_r.right() + 4.0 * s, r.y, 30.0 * s, 26.0 * s);
        let submitted = draw_text_field(ctx, inp_r, &mut self.note_input, "edgeline_notes_input");
        let cat = state
            .notes
            .categories
            .get(self.note_category_idx)
            .cloned()
            .unwrap_or_else(|| "notes".into());

        if (submitted || draw_button(ctx, add_r, "+", None, false)) && !self.note_input.text.trim().is_empty() {
            let txt = self.note_input.text.trim().to_string();
            state.notes.notes.insert(
                0,
                DrawerNote {
                    id: format!("note-{}", now_ms()),
                    text: txt,
                    subtext: String::new(),
                    time: now_ms(),
                    category: cat.clone(),
                },
            );
            self.note_input.clear();
            state.actions.push(ShellAction::SaveNotes);
        }

        let list_r = Rect::new(r.x, r.y + 32.0 * s, r.w, (r.bottom() - r.y - 32.0 * s).max(20.0));
        let row_h = 26.0 * s;
        let scroll = self.pane_scrolls.entry("notes".into()).or_default();
        scroll.content_height = state.notes.notes.len() as f32 * row_h;
        scroll.update(list_r, ctx.input);
        let offset = scroll.offset;

        let _lclip = ClipGuard::push(ctx.draw, list_r);
        let mut remove_idx = None;
        for (i, n) in state.notes.notes.iter().enumerate() {
            let y = list_r.y + i as f32 * row_h - offset;
            if y + row_h < list_r.y || y > list_r.bottom() {
                continue;
            }
            let rr = Rect::new(list_r.x, y, list_r.w - 26.0 * s, row_h - 3.0 * s);
            let del_r = Rect::new(rr.right() + 2.0 * s, y, 24.0 * s, row_h - 3.0 * s);
            if draw_button(ctx, rr, &n.text, None, false) {
                state.actions.push(ShellAction::CopyText(n.text.clone()));
            }
            if draw_button(ctx, del_r, "×", None, false) {
                remove_idx = Some(i);
            }
        }
        if let Some(ri) = remove_idx {
            state.notes.notes.remove(ri);
            state.actions.push(ShellAction::SaveNotes);
        }
    }

    // ── Pane 11: Notifications ────────────────────────────────────────────────
    fn pane_notifications(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let fam = ctx.font_ui().to_string();
        let dnd_lbl = Rect::new(r.x, r.y, 44.0 * s, 24.0 * s);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "DND",
            dnd_lbl,
            &fam,
            11.5 * s,
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );
        let tog_r = Rect::new(dnd_lbl.right(), r.y + 2.0 * s, 38.0 * s, 20.0 * s);
        if draw_toggle(ctx, tog_r, state.notifications_cfg.dnd) {
            state.notifications_cfg.dnd = !state.notifications_cfg.dnd;
        }
        let clr_r = Rect::new(r.right() - 64.0 * s, r.y, 64.0 * s, 24.0 * s);
        if draw_button(ctx, clr_r, "Clear", None, false) {
            state.toasts.clear();
            state.system_notifications.clear();
        }

        let list_r = Rect::new(r.x, r.y + 30.0 * s, r.w, (r.bottom() - r.y - 30.0 * s).max(20.0));
        let mut items: Vec<(String, String)> = state
            .toasts
            .iter()
            .map(|t| (t.title.clone(), t.body.clone()))
            .collect();
        for sn in &state.system_notifications {
            items.push((sn.title.clone(), sn.body.clone()));
        }

        if items.is_empty() {
            let idle = WidgetWords::word_for_user(
                WidgetWordKey::NotifyIdle,
                ctx.theme,
                &qs_themes::current_username("you"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &idle,
                list_r,
                &fam,
                11.5 * s,
                FontWeight::Regular,
                true,
                TextAlign::Center,
                TextWrap::Wrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }

        let row_h = 38.0 * s;
        let scroll = self.pane_scrolls.entry("notifications".into()).or_default();
        scroll.content_height = items.len() as f32 * row_h;
        scroll.update(list_r, ctx.input);
        let offset = scroll.offset;

        let _lclip = ClipGuard::push(ctx.draw, list_r);
        for (i, (title, body)) in items.iter().enumerate() {
            let y = list_r.y + i as f32 * row_h - offset;
            if y + row_h < list_r.y || y > list_r.bottom() {
                continue;
            }
            let rr = Rect::new(list_r.x, y, list_r.w, row_h - 4.0 * s);
            ctx.draw.fill_rounded_rect(rr, 8.0 * s, 8.0 * s, ctx.colors.role("surface_container_high"));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                title,
                Rect::new(rr.x + 8.0 * s, rr.y + 2.0 * s, rr.w - 16.0 * s, 16.0 * s),
                &fam,
                11.5 * s,
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                body,
                Rect::new(rr.x + 8.0 * s, rr.y + 17.0 * s, rr.w - 16.0 * s, 15.0 * s),
                &fam,
                10.5 * s,
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
        }
    }

    // ── Pane 12: Tray ─────────────────────────────────────────────────────────
    fn pane_tray(&self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let items: [(&str, &str, bool, ShellAction); 4] = [
            (
                if state.recording_active { "Stop Rec" } else { "Record" },
                "videocam",
                state.recording_active,
                ShellAction::ToggleRecord,
            ),
            (
                "Night",
                "nightlight",
                state.night_light_cfg.enabled,
                ShellAction::ToggleNightLight,
            ),
            (
                "Shot",
                "screenshot",
                false,
                ShellAction::TakeScreenshotFull,
            ),
            (
                "Settings",
                "settings",
                state.is_open(PanelId::ControlCenter),
                ShellAction::TogglePanel(PanelId::ControlCenter),
            ),
        ];

        let cols = 2usize;
        let cw = (r.w - 6.0 * s) / cols as f32;
        let ch = ((r.h - 6.0 * s) / 2.0).min(30.0 * s);
        for (idx, (lbl, ic, active, act)) in items.into_iter().enumerate() {
            let gx = (idx % cols) as f32;
            let gy = (idx / cols) as f32;
            let br = Rect::new(r.x + gx * (cw + 6.0 * s), r.y + gy * (ch + 6.0 * s), cw, ch);
            if draw_button(ctx, br, lbl, Some(ic), active) {
                state.actions.push(act);
            }
        }
    }

    // ── Pane 13: Commands ─────────────────────────────────────────────────────
    fn pane_commands(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, r: Rect) {
        let s = ctx.ui_scale;
        let search_r = Rect::new(r.x, r.y, r.w, 26.0 * s);
        let _ = draw_text_field(ctx, search_r, &mut self.cmd_search_input, "edgeline_cmd_search");
        let query = self.cmd_search_input.text.trim().to_ascii_lowercase();

        let list_r = Rect::new(r.x, r.y + 32.0 * s, r.w, (r.bottom() - r.y - 32.0 * s).max(20.0));
        let mut entries: Vec<(String, String, IpcRequest, bool)> = Vec::new();

        for pinned in &state.edge_commands.commands {
            if query.is_empty() || pinned.name.to_ascii_lowercase().contains(&query) {
                entries.push((
                    pinned.name.clone(),
                    icon_for_target(&pinned.target).to_string(),
                    run_pinned_command_to_ipc(pinned),
                    true,
                ));
            }
        }
        for spec in all_ipc_commands() {
            if !spec.arg_types.is_empty() {
                continue;
            }
            let match_str = format!("{} {} {}", spec.target, spec.func, spec.description).to_ascii_lowercase();
            if query.is_empty() || match_str.contains(&query) {
                entries.push((
                    spec.description,
                    icon_for_target(&spec.target).to_string(),
                    IpcRequest {
                        target: spec.target,
                        func: spec.func,
                        args: Vec::new(),
                    },
                    false,
                ));
            }
        }

        let row_h = 26.0 * s;
        let scroll = self.pane_scrolls.entry("commands".into()).or_default();
        scroll.content_height = entries.len() as f32 * row_h;
        scroll.update(list_r, ctx.input);
        let offset = scroll.offset;

        let _lclip = ClipGuard::push(ctx.draw, list_r);
        for (i, (label, ic, req, pinned)) in entries.into_iter().enumerate() {
            let y = list_r.y + i as f32 * row_h - offset;
            if y + row_h < list_r.y || y > list_r.bottom() {
                continue;
            }
            let rr = Rect::new(list_r.x, y, list_r.w - 28.0 * s, row_h - 3.0 * s);
            let pin_r = Rect::new(rr.right() + 2.0 * s, y, 26.0 * s, row_h - 3.0 * s);
            if draw_button(ctx, rr, &label, Some(&ic), pinned) {
                state.actions.push(ShellAction::RunIpc(req.clone()));
            }
            if draw_button(ctx, pin_r, if pinned { "★" } else { "☆" }, None, pinned) {
                if pinned {
                    state.edge_commands.commands.retain(|c| c.target != req.target || c.func != req.func);
                } else {
                    state.edge_commands.commands.push(PinnedIpcCommand {
                        target: req.target,
                        func: req.func,
                        args: req.args,
                        name: label,
                    });
                }
            }
        }
    }
}

/// Localized pane title via `EdgeWords` (and `WidgetWords` for `media`/`system`/`notifications`).
pub fn pane_title(id: &str, theme: ThemeId) -> String {
    match id {
        "workspaces" => EdgeWords::word(EdgeWordKey::Workspaces, theme).to_string(),
        "calendar" => EdgeWords::word(EdgeWordKey::Calendar, theme).to_string(),
        "media" => {
            let w = WidgetWords::word(WidgetWordKey::Music, theme);
            if w.is_empty() { "Media".to_string() } else { w.to_string() }
        }
        "wifi" => EdgeWords::word(EdgeWordKey::Network, theme).to_string(),
        "bluetooth" => EdgeWords::word(EdgeWordKey::Bluetooth, theme).to_string(),
        "dns" => EdgeWords::word(EdgeWordKey::Dns, theme).to_string(),
        "vpn" => EdgeWords::word(EdgeWordKey::Vpn, theme).to_string(),
        "sound" => EdgeWords::word(EdgeWordKey::Sound, theme).to_string(),
        "system" => {
            let w = WidgetWords::word(WidgetWordKey::Sysmon, theme);
            if w.is_empty() { "System".to_string() } else { w.to_string() }
        }
        "notes" => EdgeWords::word(EdgeWordKey::Notes, theme).to_string(),
        "notifications" => {
            let w = WidgetWords::word(WidgetWordKey::Notifications, theme);
            if w.is_empty() { "Notifications".to_string() } else { w.to_string() }
        }
        "tray" => EdgeWords::word(EdgeWordKey::Tray, theme).to_string(),
        "commands" => EdgeWords::word(EdgeWordKey::Commands, theme).to_string(),
        other => other.to_string(),
    }
}

/// Computes the 3px indicator rectangle along `state.edge_line.edge`.
pub fn indicator_rect(state: &ShellState) -> Rect {
    let s = state.ui_scale;
    let sw = state.screen_w;
    let sh = state.screen_h;
    let len = (state.edge_line.length.clamp(48, 360) as f32 * s).min(if state.edge_line.edge.is_vertical() {
        sh * 0.6
    } else {
        sw * 0.6
    });
    let thick = 3.0 * s;
    let pos = state.edge_line.pos.clamp(0.05, 0.95);

    match state.edge_line.edge {
        ScreenEdge::Bottom => {
            let x = (sw * pos - len * 0.5).clamp(8.0 * s, (sw - len - 8.0 * s).max(8.0 * s));
            Rect::new(x, sh - thick, len, thick)
        }
        ScreenEdge::Top => {
            let x = (sw * pos - len * 0.5).clamp(8.0 * s, (sw - len - 8.0 * s).max(8.0 * s));
            Rect::new(x, 0.0, len, thick)
        }
        ScreenEdge::Left => {
            let y = (sh * pos - len * 0.5).clamp(8.0 * s, (sh - len - 8.0 * s).max(8.0 * s));
            Rect::new(0.0, y, thick, len)
        }
        ScreenEdge::Right => {
            let y = (sh * pos - len * 0.5).clamp(8.0 * s, (sh - len - 8.0 * s).max(8.0 * s));
            Rect::new(sw - thick, y, thick, len)
        }
    }
}

/// Computes the expanded `EdgeStrip` rectangle anchored cleanly at `state.edge_line.edge`.
pub fn expanded_strip_rect(state: &ShellState) -> Rect {
    let s = state.ui_scale;
    let sw = state.screen_w;
    let sh = state.screen_h;
    let active_tab = state.edge_line.active_tab.min(state.edge_line.tabs.len().saturating_sub(1));
    let panels = state
        .edge_line
        .tabs
        .get(active_tab)
        .map(|t| t.panels.as_slice())
        .unwrap_or(&[]);

    let flat = !state.edge_line.edge.is_vertical();
    let max_w = ((sw - 48.0 * s).min(1080.0 * s)).max(340.0 * s) as i32;
    let max_h = ((sh - 120.0 * s).min(600.0 * s)).max(240.0 * s) as i32;
    let (bw, bh, _) = compute_bento(panels, max_w, max_h, flat, (10.0 * s).round() as i32);

    let pad = 24.0 * s;
    let header_extra = 52.0 * s;
    let strip_w = ((bw as f32 + pad).max(460.0 * s)).min(sw - 24.0 * s);
    let strip_h = ((bh as f32 + pad + header_extra).max(240.0 * s)).min(sh - 64.0 * s);
    let margin = 12.0 * s;
    let ind = indicator_rect(state);

    let raw = match state.edge_line.edge {
        ScreenEdge::Bottom => Rect::new(ind.center().x - strip_w * 0.5, sh - strip_h - margin, strip_w, strip_h),
        ScreenEdge::Top => Rect::new(ind.center().x - strip_w * 0.5, margin, strip_w, strip_h),
        ScreenEdge::Left => Rect::new(margin, ind.center().y - strip_h * 0.5, strip_w, strip_h),
        ScreenEdge::Right => Rect::new(sw - strip_w - margin, ind.center().y - strip_h * 0.5, strip_w, strip_h),
    };
    clamp_rect_to_screen(raw, sw, sh, margin)
}

pub fn reorder_tab_panel(panels: &mut Vec<String>, from: usize, to: usize) -> bool {
    if from >= panels.len() || to >= panels.len() || from == to {
        return false;
    }
    let item = panels.remove(from);
    panels.insert(to, item);
    true
}

pub fn move_pane_to_tab(
    tabs: &mut [EdgeTabConfig],
    from_tab: usize,
    pane_idx: usize,
    to_tab: usize,
) -> bool {
    if from_tab >= tabs.len() || to_tab >= tabs.len() || from_tab == to_tab {
        return false;
    }
    if pane_idx >= tabs[from_tab].panels.len() {
        return false;
    }
    let id = tabs[from_tab].panels.remove(pane_idx);
    if !tabs[to_tab].panels.contains(&id) {
        tabs[to_tab].panels.push(id);
    }
    true
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_13_panes_have_non_empty_localized_titles() {
        assert_eq!(ALL_EDGE_PANES.len(), 13);
        for theme in ThemeId::ALL {
            for id in ALL_EDGE_PANES {
                assert!(!pane_title(id, theme).is_empty(), "empty title for {id} in {theme}");
            }
        }
        assert_eq!(pane_title("workspaces", ThemeId::Cyberpunk), "Districts // 地区");
        assert_eq!(pane_title("dns", ThemeId::Terminal), "~ $ cat /etc/resolv.conf");
    }

    #[test]
    fn arrange_reorder_and_tab_move_work_cleanly() {
        let mut tabs = qs_core::config::EdgeLineConfig::default().tabs;
        assert!(reorder_tab_panel(&mut tabs[0].panels, 0, 2));
        assert_eq!(tabs[0].panels[2], "workspaces");

        let old_len = tabs[0].panels.len();
        assert!(move_pane_to_tab(&mut tabs, 0, 2, 1));
        assert_eq!(tabs[0].panels.len(), old_len - 1);
        assert!(tabs[1].panels.contains(&"workspaces".to_string()));
    }

    #[test]
    fn indicator_and_bento_geometry_fit_screen() {
        let mut panels = vec!["workspaces".into(), "calendar".into(), "notifications".into()];
        let (w, h, boxes) = compute_bento(&panels, 1200, 600, true, 10);
        assert_eq!(boxes.len(), 3);
        assert!(w <= 1200 && h <= 600);
        panels.clear();
        let (ew, eh, eboxes) = compute_bento(&panels, 1200, 600, true, 10);
        assert_eq!((ew, eh, eboxes.len()), (0, 0, 0));
    }
}
