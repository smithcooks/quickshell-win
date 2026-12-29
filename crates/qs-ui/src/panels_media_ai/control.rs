//! ControlCenter (468px themed panel), NotificationToasts stack, and morphing Bead-to-Pill OSD.

use super::{
    anchor_panel, draw_control_card, panel_fill, panel_ink, panel_muted, AsyncSlot, ClipGuard,
    PanelCorner,
};
use crate::kit::{
    draw_button, draw_slider, draw_widget_meter, format_duration_mmss, format_uptime,
    theme_chrome, ScrollState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::Spring;
use qs_core::color::Rgba;
use qs_render::{
    draw_chrome_frame, FontWeight, Point, Rect, TextAlign, TextWrap,
};
use qs_sys::display::{RadioController, RadioInfo, RadioKindType};
use qs_sys::input_power::PowerAction;
use qs_sys::media::MediaController;
use qs_themes::lore::{
    current_hostname, current_username, Clocks, DateTime, Deco, Deep, Deva, Gothic, Hex, Neon,
    Press, Shinobi, Sky, Wabi, War, Waste, Xian,
};
use qs_themes::{ThemeId, WidgetWordKey, WidgetWords};
use std::f32::consts::PI;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const POWER_CONFIRM_TIMEOUT: Duration = Duration::from_secs(4);

/// 2-click safety latch for destructive power actions (`LogOff`, `Restart`, `Shutdown`).
#[derive(Debug, Clone, Default)]
pub struct PowerConfirmState {
    pub armed: Option<PowerAction>,
    pub armed_at: Option<Instant>,
}

impl PowerConfirmState {
    pub fn requires_confirm(action: PowerAction) -> bool {
        matches!(
            action,
            PowerAction::LogOff | PowerAction::Restart | PowerAction::Shutdown
        )
    }

    pub fn expire_if_needed(&mut self, now: Instant) {
        if let Some(t) = self.armed_at {
            if now.duration_since(t) >= POWER_CONFIRM_TIMEOUT {
                self.armed = None;
                self.armed_at = None;
            }
        }
    }

    /// Handles a click on `action`. Returns `Some(action)` when confirmed/safe to execute.
    pub fn click(&mut self, action: PowerAction, now: Instant) -> Option<PowerAction> {
        self.expire_if_needed(now);
        if !Self::requires_confirm(action) {
            self.armed = None;
            self.armed_at = None;
            return Some(action);
        }
        if self.armed == Some(action) {
            self.armed = None;
            self.armed_at = None;
            Some(action)
        } else {
            self.armed = Some(action);
            self.armed_at = Some(now);
            None
        }
    }

    pub fn is_armed(&self, action: PowerAction) -> bool {
        self.armed == Some(action)
    }
}

/// Returns theme-localized `(clock_text, date_text, watch_text)` for the Control Center Masthead.
pub fn masthead_strings(theme: ThemeId, now: DateTime) -> (String, String, String) {
    let time_24 = format!("{:02}:{:02}", now.hour, now.minute);
    let std_date = format!(
        "{}, {} {} {}",
        now.weekday_short(),
        now.month_short(),
        now.day,
        now.year
    );
    match theme {
        ThemeId::Xianxia => {
            let sh = Xian::shichen(now);
            (
                sh.zh,
                Xian::chinese_date(now),
                format!("{} · {}", sh.en, time_24),
            )
        }
        ThemeId::Cyberpunk => (
            format!("{time_24}:{:02}", now.second),
            format!("{} // {std_date}", Neon::WEEKDAYS[now.weekday as usize % 7]),
            Neon::shift(now).to_string(),
        ),
        ThemeId::Wabisabi => {
            let k = Wabi::season72(now);
            (
                time_24,
                format!("{} · {}", Wabi::era_year(now), Wabi::date(now)),
                format!("{} · {}", k.ja, k.en),
            )
        }
        ThemeId::ArtDeco => (
            time_24,
            Deco::date(now),
            Deco::hour(now).to_string(),
        ),
        ThemeId::Gothic => {
            let ch = Gothic::canonical_hour(now);
            let s = Gothic::season(now);
            (
                format!("{} ({time_24})", ch.en),
                Gothic::date(now),
                format!("{} · {}", s.en, ch.la),
            )
        }
        ThemeId::Newspaper => (
            Press::time(now),
            Press::dateline(now),
            format!("{} · {}", Press::edition(now), Press::number(now)),
        ),
        ThemeId::Wasteland => (
            time_24,
            Press::dateline(now),
            Waste::watch(now).to_string(),
        ),
        ThemeId::Observatory => {
            let site = Sky::current_site();
            let moon = Sky::moon(now);
            (
                time_24,
                Sky::site_line(&site),
                format!(
                    "{} · {}",
                    Sky::phase_name(&moon),
                    Sky::culminating(now, &site)
                ),
            )
        }
        ThemeId::Abyss => {
            let d = Deep::depth_at(now);
            let z = Deep::zone_at(d);
            (
                time_24,
                std_date,
                format!("{} · {}", Deep::metres(d), z.name),
            )
        }
        ThemeId::Devaloka => {
            let site = Sky::current_site();
            let pr = Deva::prahar(now);
            let mh = Deva::muhurta(now, &site);
            (
                time_24,
                std_date,
                format!("{} · {} ({})", pr.raga, mh.name, pr.line),
            )
        }
        ThemeId::Siege => {
            let w = War::watch(now);
            (
                time_24,
                War::date(now),
                format!("{} · {}", w.name, War::truce_line(now)),
            )
        }
        ThemeId::Sekiro => {
            let st = Shinobi::stretch(now);
            let s = Shinobi::season(now);
            (
                time_24,
                Shinobi::date(now),
                format!("{} · {}", st.area, s.name),
            )
        }
        ThemeId::Grimoire => {
            let site = Sky::current_site();
            let h = Hex::hour_at(now, &site);
            let m = Hex::moon_at(now);
            (
                time_24,
                Hex::date(now),
                format!("{} · {}", Hex::hour_name(&h), m.name),
            )
        }
        _ => (
            time_24,
            std_date,
            format!(
                "Wk {} · Day {}",
                Clocks::iso_week(now),
                Clocks::day_of_year(now)
            ),
        ),
    }
}

pub struct ControlCenterView {
    pub scroll: ScrollState,
    pub open_anim: Spring,
    pub sink_picker_open: bool,
    pub power_confirm: PowerConfirmState,
    pub wifi_enabled: bool,
    pub bt_enabled: bool,
    radios_loaded: bool,
    radio_slot: AsyncSlot<Vec<RadioInfo>>,
    radio_toggle_slot: AsyncSlot<Result<(), String>>,
    last_media_cmd: Option<Instant>,
}

impl Default for ControlCenterView {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlCenterView {
    pub fn new() -> Self {
        Self {
            scroll: ScrollState::default(),
            open_anim: Spring::new(0.0, 260.0, 26.0),
            sink_picker_open: false,
            power_confirm: PowerConfirmState::default(),
            wifi_enabled: true,
            bt_enabled: false,
            radios_loaded: false,
            radio_slot: AsyncSlot::default(),
            radio_toggle_slot: AsyncSlot::default(),
            last_media_cmd: None,
        }
    }

    pub fn is_animating(&self) -> bool {
        !self.open_anim.is_settled()
            || self.scroll.offset != self.scroll.target
            || self.radio_slot.in_flight
            || self.radio_toggle_slot.in_flight
    }

    fn poll_radios(&mut self, state: &ShellState) {
        if let Some(radios) = self.radio_slot.poll() {
            self.wifi_enabled = radios
                .iter()
                .any(|r| r.kind == RadioKindType::Wifi && r.enabled);
            self.bt_enabled = radios
                .iter()
                .any(|r| r.kind == RadioKindType::Bluetooth && r.enabled);
        }
        if let Some(res) = self.radio_toggle_slot.poll() {
            if res.is_ok() {
                self.radio_slot
                    .spawn(|| RadioController::list_radios().unwrap_or_default());
            }
        }
        if state.is_open(PanelId::ControlCenter) && !self.radios_loaded && !self.radio_slot.in_flight
        {
            self.radios_loaded = true;
            self.radio_slot
                .spawn(|| RadioController::list_radios().unwrap_or_default());
        }
        if !state.is_open(PanelId::ControlCenter) {
            self.radios_loaded = false;
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let is_open = state.is_open(PanelId::ControlCenter);
        self.open_anim.set_target(if is_open { 1.0 } else { 0.0 });
        self.open_anim.step(ctx.input.dt);
        self.poll_radios(state);
        self.power_confirm.expire_if_needed(Instant::now());

        if !is_open && self.open_anim.value <= 0.02 {
            return;
        }

        let t = self.open_anim.value.clamp(0.0, 1.0);
        let panel_w = ctx.s(468.0);
        let max_h = (state.screen_h - 48.0).clamp(320.0, 820.0);
        let base_rect = anchor_panel(state, panel_w, max_h, PanelCorner::TopRight);
        let slide_dx = (1.0 - t) * ctx.s(28.0);
        let panel_rect = base_rect.offset(slide_dx, 0.0);

        let fill = panel_fill(ctx).with_alpha(t);
        let r = ctx.widget_style.control_radius(16.0);
        let mut chrome = theme_chrome(ctx.theme, ctx.colors, fill, r);
        chrome.opacity = t;
        let _ = draw_chrome_frame(ctx.draw, panel_rect, &chrome);

        if !is_open {
            return;
        }

        let pad = ctx.s(14.0);
        let viewport = panel_rect.inset(pad, pad);
        self.scroll.update(viewport, ctx.input);

        let content_top = viewport.y - self.scroll.offset;
        let mut y = content_top;
        let w = viewport.w;
        let gap = ctx.s(10.0);

        {
            let _clip = ClipGuard::push(ctx.draw, viewport);

            // 1. Masthead
            let mast_h = ctx.s(74.0);
            self.render_masthead(ctx, state, Rect::new(viewport.x, y, w, mast_h));
            y += mast_h + gap;

            // 2. Quick Toggles (2x4)
            let toggles_h = self.render_toggles(ctx, state, viewport.x, y, w);
            y += toggles_h + gap;

            // 3. Levels (Volume + Sink Picker, Brightness, Night Light Kelvin)
            let levels_h = self.render_levels(ctx, state, viewport.x, y, w);
            y += levels_h + gap;

            // 4. Now Playing (seekable)
            let np_h = self.render_now_playing(ctx, state, viewport.x, y, w);
            y += np_h + gap;

            // 5. Notification List
            let notif_h = self.render_notifications(ctx, state, viewport.x, y, w);
            y += notif_h + gap;

            // 6. Vitals
            let vitals_h = self.render_vitals(ctx, state, viewport.x, y, w);
            y += vitals_h + gap;

            // 7. PowerRow (2-click safety)
            let power_h = self.render_power_row(ctx, state, viewport.x, y, w);
            y += power_h;
        }

        self.scroll.content_height = (y - content_top).max(viewport.h);
        super::draw_scrollbar(ctx, viewport, &self.scroll);
    }

    fn render_masthead(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, rect: Rect) {
        draw_control_card(ctx, rect, 0, false);
        let pad = ctx.s(10.0);
        let avatar_sz = ctx.s(50.0);
        let avatar_r = Rect::new(
            rect.x + pad,
            rect.y + (rect.h - avatar_sz) * 0.5,
            avatar_sz,
            avatar_sz,
        );

        let avatar_path = std::fs::read_to_string(state.paths.current_avatar_pointer())
            .ok()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| p.is_file());

        let mut drew_avatar = false;
        if let Some(ref p) = avatar_path {
            if let Ok(bmp) = ctx.bitmaps.get_or_load_file(ctx.gpu, p) {
                ctx.draw.draw_bitmap(&bmp.bitmap, avatar_r, None, 1.0);
                ctx.draw.stroke_rounded_rect(
                    avatar_r,
                    ctx.s(10.0),
                    ctx.s(10.0),
                    ctx.accent.with_alpha(0.75),
                    1.5,
                );
                drew_avatar = true;
            }
        }
        if !drew_avatar {
            let center = avatar_r.center();
            ctx.draw
                .draw_circle(center, avatar_sz * 0.5, ctx.accent.with_alpha(0.24));
            ctx.draw
                .stroke_circle(center, avatar_sz * 0.5, ctx.accent, 1.5);
            let user = current_username("U");
            let init = user
                .chars()
                .next()
                .unwrap_or('U')
                .to_uppercase()
                .to_string();
            let fam = ctx.font_display().to_string();
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &init,
                avatar_r,
                &fam,
                ctx.s(18.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.accent,
            );
        }

        if ctx.input.clicked(avatar_r) {
            state.actions.push(ShellAction::TogglePanel(PanelId::AvatarPicker));
        }

        let (clock_txt, date_txt, watch_txt) = masthead_strings(ctx.theme, state.now_local);
        let text_x = avatar_r.right() + ctx.s(12.0);
        let close_sz = ctx.s(28.0);
        let text_w = (rect.right() - close_sz - pad - text_x).max(40.0);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);
        let fam_disp = ctx.font_display().to_string();
        let fam_ui = ctx.font_ui().to_string();

        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &clock_txt,
            Rect::new(text_x, rect.y + ctx.s(6.0), text_w, ctx.s(24.0)),
            &fam_disp,
            ctx.s(18.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{date_txt}  ·  {}@{}", current_username("user"), current_hostname("win10")),
            Rect::new(text_x, rect.y + ctx.s(30.0), text_w, ctx.s(18.0)),
            &fam_ui,
            ctx.s(11.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            muted,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &watch_txt,
            Rect::new(text_x, rect.y + ctx.s(48.0), text_w, ctx.s(18.0)),
            &fam_ui,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.widget_style.control_accent2(ctx.colors),
        );

        let close_r = Rect::new(
            rect.right() - pad - close_sz,
            rect.y + ctx.s(8.0),
            close_sz,
            close_sz,
        );
        if draw_button(ctx, close_r, "", Some("close"), false) {
            state
                .actions
                .push(ShellAction::ClosePanel(PanelId::ControlCenter));
        }
    }

    fn render_toggles(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, x: f32, y: f32, w: f32) -> f32 {
        let cols = 2usize;
        let gap = ctx.s(8.0);
        let tile_w = (w - gap) / cols as f32;
        let tile_h = ctx.s(48.0);

        let wifi_sub = state
            .wifi_networks
            .iter()
            .find(|n| n.connected)
            .map(|n| n.ssid.as_str())
            .unwrap_or(if self.wifi_enabled { "On" } else { "Off" });
        let bt_count = state.bt_devices.iter().filter(|d| d.connected).count();
        let bt_sub = if bt_count > 0 {
            format!("{bt_count} connected")
        } else if self.bt_enabled {
            "On".to_string()
        } else {
            "Off".to_string()
        };

        let theme_label = if ctx.theme.is_enabled() {
            ctx.theme_def.name
        } else {
            "Plain"
        };

        let tiles = [
            ("wifi", "Wi-Fi", wifi_sub.to_string(), self.wifi_enabled && !state.airplane_mode, true),
            ("bluetooth", "Bluetooth", bt_sub, self.bt_enabled && !state.airplane_mode, true),
            ("notifications_off", "Do Not Disturb", if state.notifications_cfg.dnd { "Muted".into() } else { "Off".into() }, state.notifications_cfg.dnd, false),
            ("bedtime", "Night Light", format!("{}K", state.night_light_cfg.temperature), state.night_light_cfg.enabled, false),
            ("airplanemode_active", "Airplane", if state.airplane_mode { "Active".into() } else { "Off".into() }, state.airplane_mode, false),
            ("speed", "Power Profile", state.power_profile.label().to_string(), true, false),
            ("palette", "Desktop Theme", theme_label.to_string(), ctx.theme.is_enabled(), true),
            ("menu_book", "Customizer", "Themes & Shell".into(), state.is_open(PanelId::Customizer), false),
        ];

        for (i, (icon, title, sub, active, has_chevron)) in tiles.iter().enumerate() {
            let row = i / cols;
            let col = i % cols;
            let r = Rect::new(
                x + col as f32 * (tile_w + gap),
                y + row as f32 * (tile_h + gap),
                tile_w,
                tile_h,
            );
            draw_control_card(ctx, r, i, *active);

            let pad = ctx.s(10.0);
            let icon_r = Rect::new(r.x + pad, r.y, ctx.s(22.0), r.h);
            let fg = if *active { ctx.accent } else { panel_ink(ctx) };
            let _ = ctx.draw.draw_icon(ctx.fonts, icon, icon_r, ctx.s(18.0), fg);

            let chev_w = if *has_chevron { ctx.s(26.0) } else { 0.0 };
            let tx = icon_r.right() + ctx.s(6.0);
            let tw = (r.right() - chev_w - pad - tx).max(20.0);
            let fam = ctx.font_ui().to_string();
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                title,
                Rect::new(tx, r.y + ctx.s(6.0), tw, ctx.s(18.0)),
                &fam,
                ctx.s(12.5),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_ink(ctx),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                sub,
                Rect::new(tx, r.y + ctx.s(24.0), tw, ctx.s(16.0)),
                &fam,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_muted(ctx),
            );

            let mut chevron_clicked = false;
            if *has_chevron {
                let cr = Rect::new(r.right() - chev_w - ctx.s(4.0), r.y + ctx.s(9.0), chev_w, r.h - ctx.s(18.0));
                if draw_button(ctx, cr, "", Some("chevron_right"), false) {
                    chevron_clicked = true;
                    match i {
                        0 => state.actions.push(ShellAction::OpenPanel(PanelId::NetworkWifi)),
                        1 => state.actions.push(ShellAction::OpenPanel(PanelId::NetworkBluetooth)),
                        6 => state.actions.push(ShellAction::OpenPanel(PanelId::ThemesDesktop)),
                        _ => {}
                    }
                }
            }

            if !chevron_clicked && ctx.input.clicked(r) {
                match i {
                    0 => {
                        let next = !self.wifi_enabled;
                        self.wifi_enabled = next;
                        self.radio_toggle_slot.spawn(move || {
                            RadioController::set_kind_enabled(RadioKindType::Wifi, next)
                                .map_err(|e| e.to_string())
                        });
                    }
                    1 => {
                        let next = !self.bt_enabled;
                        self.bt_enabled = next;
                        self.radio_toggle_slot.spawn(move || {
                            RadioController::set_kind_enabled(RadioKindType::Bluetooth, next)
                                .map_err(|e| e.to_string())
                        });
                    }
                    2 => {
                        state.notifications_cfg.dnd = !state.notifications_cfg.dnd;
                        let _ = qs_core::config::save_json(
                            &state.paths.config_dir.join("notifications.json"),
                            &state.notifications_cfg,
                        );
                    }
                    3 => state.actions.push(ShellAction::ToggleNightLight),
                    4 => state.actions.push(ShellAction::ToggleAirplane),
                    5 => state.actions.push(ShellAction::CyclePowerProfile),
                    6 => {
                        let next = if ctx.theme.is_enabled() {
                            ThemeId::Plain
                        } else {
                            ThemeId::from_id_or_plain(&state.desktop_theme.last_theme)
                        };
                        state.actions.push(ShellAction::SwitchTheme(next));
                    }
                    7 => state.actions.push(ShellAction::TogglePanel(PanelId::Customizer)),
                    _ => {}
                }
            }
        }

        let rows = (tiles.len() + cols - 1) / cols;
        rows as f32 * tile_h + (rows.saturating_sub(1)) as f32 * gap
    }

    fn render_levels(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, x: f32, y: f32, w: f32) -> f32 {
        let sink_rows = if self.sink_picker_open {
            state.audio.devices.len().max(1)
        } else {
            0
        };
        let sink_row_h = ctx.s(28.0);
        let base_h = ctx.s(136.0);
        let total_h = base_h + if sink_rows > 0 { sink_rows as f32 * sink_row_h + ctx.s(8.0) } else { 0.0 };
        let rect = Rect::new(x, y, w, total_h);
        draw_control_card(ctx, rect, 1, false);

        let pad = ctx.s(12.0);
        let mut cy = rect.y + ctx.s(10.0);
        let row_h = ctx.s(30.0);
        let fam = ctx.font_ui().to_string();
        let ink = panel_ink(ctx);

        // Volume + Mute + Sink Picker toggle
        let mute_btn = Rect::new(rect.x + pad, cy, ctx.s(30.0), row_h);
        let vol_icon = if state.audio.muted || state.audio.volume <= 0.01 {
            "volume_off"
        } else if state.audio.volume < 0.5 {
            "volume_down"
        } else {
            "volume_up"
        };
        if draw_button(ctx, mute_btn, "", Some(vol_icon), state.audio.muted) {
            state.actions.push(ShellAction::ToggleMute);
        }

        let sink_btn = Rect::new(rect.right() - pad - ctx.s(30.0), cy, ctx.s(30.0), row_h);
        if draw_button(
            ctx,
            sink_btn,
            "",
            Some(if self.sink_picker_open { "expand_less" } else { "expand_more" }),
            self.sink_picker_open,
        ) {
            self.sink_picker_open = !self.sink_picker_open;
        }

        let pct_w = ctx.s(46.0);
        let vol_slider = Rect::new(
            mute_btn.right() + ctx.s(8.0),
            cy,
            (sink_btn.x - mute_btn.right() - pct_w - ctx.s(14.0)).max(40.0),
            row_h,
        );
        let mut vol = state.audio.volume;
        if draw_slider(ctx, vol_slider, &mut vol, 0.0, 1.5, "cc_volume") {
            state.actions.push(ShellAction::SetVolume(vol));
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{}%", (vol * 100.0).round() as i32),
            Rect::new(vol_slider.right() + ctx.s(4.0), cy, pct_w, row_h),
            &fam,
            ctx.s(11.5),
            FontWeight::Medium,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ink,
        );
        cy += row_h + ctx.s(4.0);

        if self.sink_picker_open {
            if state.audio.devices.is_empty() {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "No active audio output devices",
                    Rect::new(rect.x + pad, cy, w - pad * 2.0, sink_row_h),
                    &fam,
                    ctx.s(11.5),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    panel_muted(ctx),
                );
                cy += sink_row_h;
            } else {
                let devs = state.audio.devices.clone();
                for dev in devs {
                    let dr = Rect::new(rect.x + pad + ctx.s(6.0), cy, w - pad * 2.0 - ctx.s(6.0), sink_row_h - 2.0);
                    let ic = if dev.is_default { Some("check") } else { Some("volume_up") };
                    if draw_button(ctx, dr, &dev.name, ic, dev.is_default) {
                        state.actions.push(ShellAction::SetAudioSink(dev.id));
                    }
                    cy += sink_row_h;
                }
            }
            cy += ctx.s(6.0);
        }

        // Brightness
        let bri_icon = Rect::new(rect.x + pad, cy, ctx.s(30.0), row_h);
        let _ = ctx.draw.draw_icon(ctx.fonts, "brightness_high", bri_icon, ctx.s(17.0), ink);
        let bri_slider = Rect::new(
            bri_icon.right() + ctx.s(8.0),
            cy,
            (rect.right() - pad - pct_w - bri_icon.right() - ctx.s(12.0)).max(40.0),
            row_h,
        );
        let mut bri = state.brightness as f32;
        if draw_slider(ctx, bri_slider, &mut bri, 1.0, 100.0, "cc_brightness") {
            state
                .actions
                .push(ShellAction::SetBrightness(bri.round().clamp(1.0, 100.0) as u8));
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{}%", state.brightness),
            Rect::new(bri_slider.right() + ctx.s(4.0), cy, pct_w, row_h),
            &fam,
            ctx.s(11.5),
            FontWeight::Medium,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ink,
        );
        cy += row_h + ctx.s(8.0);

        // Night Light Kelvin
        let nl_icon = Rect::new(rect.x + pad, cy, ctx.s(30.0), row_h);
        let _ = ctx.draw.draw_icon(
            ctx.fonts,
            "thermostat",
            nl_icon,
            ctx.s(17.0),
            if state.night_light_cfg.enabled { ctx.accent } else { ink },
        );
        let nl_slider = Rect::new(
            nl_icon.right() + ctx.s(8.0),
            cy,
            (rect.right() - pad - pct_w - nl_icon.right() - ctx.s(12.0)).max(40.0),
            row_h,
        );
        let mut kelvin = state.night_light_cfg.temperature as f32;
        if draw_slider(ctx, nl_slider, &mut kelvin, 2500.0, 6500.0, "cc_kelvin") {
            state
                .actions
                .push(ShellAction::SetNightLightTemp(kelvin.round() as u32));
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{}K", state.night_light_cfg.temperature),
            Rect::new(nl_slider.right() + ctx.s(4.0), cy, pct_w, row_h),
            &fam,
            ctx.s(11.5),
            FontWeight::Medium,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ink,
        );

        total_h
    }

    fn render_now_playing(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, x: f32, y: f32, w: f32) -> f32 {
        let has_media = state.media.is_some();
        let h = if has_media { ctx.s(126.0) } else { ctx.s(64.0) };
        let rect = Rect::new(x, y, w, h);
        draw_control_card(ctx, rect, 2, false);

        let pad = ctx.s(12.0);
        let fam = ctx.font_ui().to_string();
        let header = if has_media {
            WidgetWords::word(WidgetWordKey::Music, ctx.theme)
        } else {
            WidgetWords::word(WidgetWordKey::MusicIdle, ctx.theme)
        };

        let open_media_btn = Rect::new(rect.right() - pad - ctx.s(28.0), rect.y + ctx.s(8.0), ctx.s(28.0), ctx.s(24.0));
        if draw_button(ctx, open_media_btn, "", Some("music_note"), false) {
            state.actions.push(ShellAction::OpenPanel(PanelId::Media));
        }

        let _ = ctx.draw.draw_text(
            ctx.fonts,
            header,
            Rect::new(rect.x + pad, rect.y + ctx.s(8.0), w - pad * 2.0 - ctx.s(34.0), ctx.s(22.0)),
            &fam,
            ctx.s(12.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.widget_style.control_label_color(ctx.colors),
        );

        let Some(media) = state.media.clone() else {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "Open Media Panel for Cava + Synced Lyrics",
                Rect::new(rect.x + pad, rect.y + ctx.s(32.0), w - pad * 2.0, ctx.s(20.0)),
                &fam,
                ctx.s(11.5),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_muted(ctx),
            );
            return h;
        };

        let title = if media.title.is_empty() { "Untitled Track" } else { &media.title };
        let artist = if media.artist.is_empty() { "Unknown Artist" } else { &media.artist };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            title,
            Rect::new(rect.x + pad, rect.y + ctx.s(32.0), w - pad * 2.0 - ctx.s(108.0), ctx.s(20.0)),
            &fam,
            ctx.s(13.5),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_ink(ctx),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            artist,
            Rect::new(rect.x + pad, rect.y + ctx.s(52.0), w - pad * 2.0 - ctx.s(108.0), ctx.s(18.0)),
            &fam,
            ctx.s(11.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        // Transport buttons
        let btn_sz = ctx.s(28.0);
        let bx = rect.right() - pad - btn_sz * 3.0 - ctx.s(8.0);
        let by = rect.y + ctx.s(38.0);
        let can_cmd = self
            .last_media_cmd
            .map(|t| t.elapsed() > Duration::from_millis(120))
            .unwrap_or(true);
        if draw_button(ctx, Rect::new(bx, by, btn_sz, btn_sz), "", Some("skip_previous"), false) && can_cmd {
            self.last_media_cmd = Some(Instant::now());
            std::thread::spawn(|| { let _ = MediaController::previous(); });
        }
        let play_icon = if media.is_playing() { "pause" } else { "play_arrow" };
        if draw_button(ctx, Rect::new(bx + btn_sz + ctx.s(4.0), by, btn_sz, btn_sz), "", Some(play_icon), media.is_playing()) && can_cmd {
            self.last_media_cmd = Some(Instant::now());
            std::thread::spawn(|| { let _ = MediaController::toggle_play_pause(); });
        }
        if draw_button(ctx, Rect::new(bx + (btn_sz + ctx.s(4.0)) * 2.0, by, btn_sz, btn_sz), "", Some("skip_next"), false) && can_cmd {
            self.last_media_cmd = Some(Instant::now());
            std::thread::spawn(|| { let _ = MediaController::next(); });
        }

        // Seek slider
        let dur_ms = media.duration_ms.max(1) as f32;
        let mut pos_ms = (media.position_ms as f32).min(dur_ms);
        let seek_r = Rect::new(rect.x + pad, rect.y + ctx.s(76.0), w - pad * 2.0, ctx.s(22.0));
        if draw_slider(ctx, seek_r, &mut pos_ms, 0.0, dur_ms, "cc_media_seek") && can_cmd {
            self.last_media_cmd = Some(Instant::now());
            let target = pos_ms.round() as u64;
            std::thread::spawn(move || { let _ = MediaController::seek_ms(target); });
        }

        let pos_s = format_duration_mmss(media.position_ms / 1000);
        let dur_s = format_duration_mmss(media.duration_ms / 1000);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &pos_s,
            Rect::new(rect.x + pad, rect.y + ctx.s(100.0), ctx.s(60.0), ctx.s(16.0)),
            &fam,
            ctx.s(10.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &dur_s,
            Rect::new(rect.right() - pad - ctx.s(60.0), rect.y + ctx.s(100.0), ctx.s(60.0), ctx.s(16.0)),
            &fam,
            ctx.s(10.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );

        h
    }

    fn render_notifications(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, x: f32, y: f32, w: f32) -> f32 {
        let count = state.system_notifications.len().min(5);
        let row_h = ctx.s(42.0);
        let header_h = ctx.s(34.0);
        let body_h = if count == 0 {
            ctx.s(30.0)
        } else {
            count as f32 * row_h + ctx.s(6.0)
        };
        let h = header_h + body_h + ctx.s(8.0);
        let rect = Rect::new(x, y, w, h);
        draw_control_card(ctx, rect, 3, false);

        let pad = ctx.s(12.0);
        let fam = ctx.font_ui().to_string();
        let heading = format!(
            "{} ({})",
            WidgetWords::word(WidgetWordKey::Notifications, ctx.theme),
            state.system_notifications.len()
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &heading,
            Rect::new(rect.x + pad, rect.y + ctx.s(8.0), w - pad * 2.0 - ctx.s(66.0), ctx.s(22.0)),
            &fam,
            ctx.s(12.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.widget_style.control_label_color(ctx.colors),
        );

        if !state.system_notifications.is_empty() {
            let clr = Rect::new(rect.right() - pad - ctx.s(60.0), rect.y + ctx.s(7.0), ctx.s(60.0), ctx.s(24.0));
            if draw_button(ctx, clr, "Clear", None, false) {
                state.system_notifications.clear();
            }
        }

        let mut ny = rect.y + header_h;
        if count == 0 {
            let user = current_username("you");
            let idle = WidgetWords::word_for_user(WidgetWordKey::NotifyIdle, ctx.theme, &user);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &idle,
                Rect::new(rect.x + pad, ny, w - pad * 2.0, ctx.s(22.0)),
                &fam,
                ctx.s(11.5),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_muted(ctx),
            );
        } else {
            for notif in state.system_notifications.iter().take(5) {
                let row_r = Rect::new(rect.x + pad, ny, w - pad * 2.0, row_h - ctx.s(4.0));
                ctx.draw.fill_rounded_rect(
                    row_r,
                    ctx.s(8.0),
                    ctx.s(8.0),
                    ctx.colors.role("surface_container_low").with_alpha(0.6),
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &notif.title,
                    Rect::new(row_r.x + ctx.s(8.0), row_r.y + ctx.s(3.0), row_r.w - ctx.s(16.0), ctx.s(17.0)),
                    &fam,
                    ctx.s(12.0),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    panel_ink(ctx),
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &notif.body,
                    Rect::new(row_r.x + ctx.s(8.0), row_r.y + ctx.s(19.0), row_r.w - ctx.s(16.0), ctx.s(16.0)),
                    &fam,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    panel_muted(ctx),
                );
                ny += row_h;
            }
        }
        h
    }

    fn render_vitals(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, x: f32, y: f32, w: f32) -> f32 {
        let h = ctx.s(116.0);
        let rect = Rect::new(x, y, w, h);
        draw_control_card(ctx, rect, 0, false);

        let pad = ctx.s(12.0);
        let fam = ctx.font_ui().to_string();
        let up_label = format!(
            "{} {} {}",
            WidgetWords::word(WidgetWordKey::Uptime, ctx.theme),
            format_uptime(state.vitals.uptime_secs),
            if state.battery.present {
                format!("· {}%{}", state.battery.percentage, if state.battery.charging { "⚡" } else { "" })
            } else {
                String::new()
            }
        );

        let header_r = Rect::new(rect.x + pad, rect.y + ctx.s(8.0), w - pad * 2.0, ctx.s(22.0));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            WidgetWords::word(WidgetWordKey::Sysmon, ctx.theme),
            header_r,
            &fam,
            ctx.s(12.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.widget_style.control_label_color(ctx.colors),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &up_label,
            header_r,
            &fam,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            panel_muted(ctx),
        );
        if ctx.input.clicked(header_r) {
            state.actions.push(ShellAction::OpenPanel(PanelId::System));
        }

        let col_w = (w - pad * 2.0 - ctx.s(14.0)) * 0.5;
        let temp_val = state.vitals.temp_celsius.unwrap_or(0.0);
        let meters = [
            (
                WidgetWords::word(WidgetWordKey::Cpu, ctx.theme),
                format!("{:.0}%", state.vitals.cpu_percent),
                state.vitals.cpu_percent / 100.0,
                ctx.accent,
            ),
            (
                WidgetWords::word(WidgetWordKey::Ram, ctx.theme),
                format!("{:.0}%", state.vitals.ram_percent),
                state.vitals.ram_percent / 100.0,
                ctx.accent2,
            ),
            (
                WidgetWords::word(WidgetWordKey::Temp, ctx.theme),
                state.vitals.temp_celsius.map(|t| format!("{t:.0}°C")).unwrap_or_else(|| "--".into()),
                (temp_val / 100.0).clamp(0.0, 1.0),
                if temp_val >= 80.0 { ctx.colors.role("error") } else { ctx.accent },
            ),
            (
                WidgetWords::word(WidgetWordKey::Disk, ctx.theme),
                format!("{:.0}%", state.vitals.disk_percent),
                state.vitals.disk_percent / 100.0,
                ctx.accent2,
            ),
        ];

        for (i, (label, val_str, frac, col)) in meters.iter().enumerate() {
            let r = i / 2;
            let c = i % 2;
            let mx = rect.x + pad + c as f32 * (col_w + ctx.s(14.0));
            let my = rect.y + ctx.s(36.0) + r as f32 * ctx.s(38.0);
            let label_r = Rect::new(mx, my, col_w, ctx.s(16.0));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                label,
                label_r,
                &fam,
                ctx.s(11.0),
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                panel_ink(ctx),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                val_str,
                label_r,
                &fam,
                ctx.s(11.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                *col,
            );
            draw_widget_meter(
                ctx,
                Rect::new(mx, my + ctx.s(19.0), col_w, ctx.s(8.0)),
                *frac,
                *col,
            );
        }
        h
    }

    fn render_power_row(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, x: f32, y: f32, w: f32) -> f32 {
        let h = ctx.s(54.0);
        let rect = Rect::new(x, y, w, h);
        draw_control_card(ctx, rect, 1, false);

        let pad = ctx.s(8.0);
        let gap = ctx.s(6.0);
        let items = [
            (PowerAction::Lock, "lock", "Lock"),
            (PowerAction::Sleep, "bedtime", "Sleep"),
            (PowerAction::LogOff, "logout", "Logout"),
            (PowerAction::Restart, "restart_alt", "Restart"),
            (PowerAction::Shutdown, "power_settings_new", "Shutdown"),
        ];
        let bw = (w - pad * 2.0 - gap * (items.len() as f32 - 1.0)) / items.len() as f32;
        let bh = ctx.s(36.0);
        let by = rect.y + (h - bh) * 0.5;
        let now = Instant::now();

        for (i, (act, icon, label)) in items.iter().enumerate() {
            let br = Rect::new(rect.x + pad + i as f32 * (bw + gap), by, bw, bh);
            let armed = self.power_confirm.is_armed(*act);
            let text = if armed { "Confirm?" } else { *label };
            if armed {
                ctx.draw.fill_rounded_rect(
                    br,
                    ctx.s(8.0),
                    ctx.s(8.0),
                    ctx.colors.role("error").with_alpha(0.28),
                );
            }
            if draw_button(ctx, br, text, Some(icon), armed) {
                if let Some(confirmed) = self.power_confirm.click(*act, now) {
                    state.actions.push(ShellAction::ExecutePower(confirmed));
                }
            }
        }
        h
    }
}

/// Top-right ephemeral notification toast stack.
pub struct NotificationToastsView {
    pub dismiss_ids: Vec<u64>,
}

impl Default for NotificationToastsView {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationToastsView {
    pub fn new() -> Self {
        Self {
            dismiss_ids: Vec::new(),
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if state.toasts.is_empty() {
            return;
        }
        let (top_in, _, _, right_in) = state.reserve_insets();
        let w = ctx.s(336.0);
        let pad = ctx.s(12.0);
        let toast_h = ctx.s(76.0);
        let gap = ctx.s(8.0);
        let start_x = state.screen_w - right_in - pad - w;
        let mut y = top_in + pad;
        let now = Instant::now();
        let fam = ctx.font_ui().to_string();

        for toast in state.toasts.iter().take(5) {
            let age = now.duration_since(toast.created).as_secs_f32();
            let remain = (1.0 - age / toast.duration_secs.max(0.5)).clamp(0.0, 1.0);
            let alpha = ((age * 5.0).min(1.0) * (remain * 4.0).min(1.0)).clamp(0.0, 1.0);

            let rect = Rect::new(start_x, y, w, toast_h);
            let fill = if toast.critical {
                ctx.colors.role("error_container").with_alpha(0.95 * alpha)
            } else {
                panel_fill(ctx).with_alpha(0.95 * alpha)
            };
            let mut chrome = theme_chrome(
                ctx.theme,
                ctx.colors,
                fill,
                ctx.widget_style.control_radius(12.0),
            );
            chrome.opacity = alpha;
            if toast.critical {
                chrome.border = ctx.colors.role("error");
            }
            let _ = draw_chrome_frame(ctx.draw, rect, &chrome);

            let ink = if toast.critical {
                ctx.colors.role("on_error_container")
            } else {
                panel_ink(ctx)
            };
            let accent_col = if toast.critical {
                ctx.colors.role("error")
            } else {
                ctx.accent
            };

            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &toast.title,
                Rect::new(rect.x + ctx.s(12.0), rect.y + ctx.s(8.0), rect.w - ctx.s(44.0), ctx.s(20.0)),
                &fam,
                ctx.s(13.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &toast.body,
                Rect::new(rect.x + ctx.s(12.0), rect.y + ctx.s(29.0), rect.w - ctx.s(24.0), ctx.s(34.0)),
                &fam,
                ctx.s(11.5),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                ink.with_alpha(0.84),
            );

            // Remaining progress bar
            let bar = Rect::new(rect.x + ctx.s(10.0), rect.bottom() - ctx.s(6.0), (rect.w - ctx.s(20.0)) * remain, ctx.s(3.0));
            ctx.draw.fill_rounded_rect(bar, 1.5, 1.5, accent_col.with_alpha(0.85 * alpha));

            let close_r = Rect::new(rect.right() - ctx.s(30.0), rect.y + ctx.s(8.0), ctx.s(22.0), ctx.s(22.0));
            if draw_button(ctx, close_r, "", Some("close"), false) || ctx.input.clicked(rect) {
                self.dismiss_ids.push(toast.id);
            }

            y += toast_h + gap;
        }

        if !self.dismiss_ids.is_empty() {
            let ids = std::mem::take(&mut self.dismiss_ids);
            state.toasts.retain(|t| !ids.contains(&t.id));
        }
    }
}

/// Morphing bead-to-pill OSD with vector `SpeakerGlyph` + 32-bar `WaveMeter`
/// and `SunGlyph` crescent moon + `DaylightMeter` 12 stars.
pub struct OsdView {
    pub morph: Spring,
    pub visibility: Spring,
}

impl Default for OsdView {
    fn default() -> Self {
        Self::new()
    }
}

impl OsdView {
    pub fn new() -> Self {
        Self {
            morph: Spring::new(0.0, 280.0, 24.0),
            visibility: Spring::new(0.0, 300.0, 26.0),
        }
    }

    pub fn is_animating(&self, state: &ShellState) -> bool {
        state.osd_visible_until.is_some()
            || !self.morph.is_settled()
            || !self.visibility.is_settled()
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let active = state.osd_visible_until.is_some();
        self.visibility.set_target(if active { 1.0 } else { 0.0 });
        self.morph.set_target(if active { 1.0 } else { 0.0 });
        self.visibility.step(ctx.input.dt);
        self.morph.step(ctx.input.dt);

        let alpha = self.visibility.value.clamp(0.0, 1.0);
        if alpha <= 0.015 {
            return;
        }

        let m = self.morph.value.clamp(0.0, 1.0);
        let (_, bottom_in, _, _) = state.reserve_insets();
        let bead_w = ctx.s(46.0);
        let pill_w = ctx.s(328.0);
        let pill_h = ctx.s(54.0);
        let w = bead_w + (pill_w - bead_w) * m;
        let h = bead_w + (pill_h - bead_w) * m;
        let cx = state.screen_w * 0.5;
        let cy = state.screen_h - bottom_in - ctx.s(44.0) - (1.0 - alpha) * ctx.s(14.0);
        let rect = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);

        let fill = panel_fill(ctx).with_alpha(0.95 * alpha);
        let mut chrome = theme_chrome(ctx.theme, ctx.colors, fill, h * 0.5);
        chrome.opacity = alpha;
        chrome.border = ctx.accent.with_alpha(0.55 * alpha);
        let _ = draw_chrome_frame(ctx.draw, rect, &chrome);

        if m < 0.25 {
            return;
        }

        let content_alpha = ((m - 0.25) / 0.75).clamp(0.0, 1.0) * alpha;
        let glyph_rect = Rect::new(rect.x + ctx.s(12.0), rect.y + ctx.s(9.0), ctx.s(36.0), ctx.s(36.0));
        let pct_w = ctx.s(46.0);
        let meter_rect = Rect::new(
            glyph_rect.right() + ctx.s(10.0),
            rect.y + ctx.s(11.0),
            (rect.right() - ctx.s(12.0) - pct_w - glyph_rect.right() - ctx.s(16.0)).max(40.0),
            ctx.s(32.0),
        );
        let pct_rect = Rect::new(rect.right() - ctx.s(12.0) - pct_w, rect.y, pct_w, rect.h);
        let fam = ctx.font_ui().to_string();
        let ink = panel_ink(ctx).with_alpha(content_alpha);

        if state.osd_kind == "brightness" {
            let frac = (state.brightness as f32 / 100.0).clamp(0.0, 1.0);
            draw_sun_glyph(ctx, glyph_rect.center(), ctx.s(14.0), frac, ctx.accent.with_alpha(content_alpha), fill);
            draw_daylight_meter(
                ctx,
                meter_rect,
                frac,
                ctx.accent.with_alpha(content_alpha),
                ink.with_alpha(0.24 * content_alpha),
                ctx.input.now_secs as f32,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{}%", state.brightness),
                pct_rect,
                &fam,
                ctx.s(13.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ink,
            );
        } else {
            let vol = state.audio.volume.clamp(0.0, 1.5);
            let eff = if state.audio.muted { 0.0 } else { vol };
            draw_speaker_glyph(
                ctx,
                glyph_rect.center(),
                ctx.s(14.0),
                eff,
                state.audio.muted,
                ctx.accent.with_alpha(content_alpha),
                ctx.colors.role("error").with_alpha(content_alpha),
            );
            draw_wave_meter(
                ctx,
                meter_rect,
                eff,
                ctx.accent.with_alpha(content_alpha),
                ctx.accent2.with_alpha(content_alpha),
                ink.with_alpha(0.18 * content_alpha),
                ctx.input.now_secs as f32,
            );
            let label = if state.audio.muted {
                "Mute".to_string()
            } else {
                format!("{}%", (vol * 100.0).round() as i32)
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &label,
                pct_rect,
                &fam,
                ctx.s(12.5),
                FontWeight::Bold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ink,
            );
        }
    }
}

/// Vector speaker cone + acoustic arcs or mute slash.
pub fn draw_speaker_glyph(
    ctx: &UiCtx<'_>,
    center: Point,
    r: f32,
    volume: f32,
    muted: bool,
    color: Rgba,
    mute_color: Rgba,
) {
    let cone = [
        Point::new(center.x - r * 0.72, center.y - r * 0.30),
        Point::new(center.x - r * 0.32, center.y - r * 0.30),
        Point::new(center.x + r * 0.08, center.y - r * 0.65),
        Point::new(center.x + r * 0.08, center.y + r * 0.65),
        Point::new(center.x - r * 0.32, center.y + r * 0.30),
        Point::new(center.x - r * 0.72, center.y + r * 0.30),
    ];
    ctx.draw.fill_polygon(&cone, color);

    if muted || volume <= 0.005 {
        ctx.draw.draw_line(
            Point::new(center.x + r * 0.25, center.y - r * 0.35),
            Point::new(center.x + r * 0.85, center.y + r * 0.35),
            mute_color,
            2.2,
        );
        ctx.draw.draw_line(
            Point::new(center.x + r * 0.85, center.y - r * 0.35),
            Point::new(center.x + r * 0.25, center.y + r * 0.35),
            mute_color,
            2.2,
        );
    } else {
        let rings = if volume > 0.85 {
            3
        } else if volume > 0.35 {
            2
        } else {
            1
        };
        for i in 1..=rings {
            let rad = r * (0.32 + i as f32 * 0.22);
            ctx.draw.draw_arc(
                Point::new(center.x + r * 0.12, center.y),
                rad,
                rad,
                -42.0,
                84.0,
                color,
                1.8,
            );
        }
    }
}

/// 32-bar animated WaveMeter for volume OSD (supports 0.0..=1.5 overdrive highlight).
pub fn draw_wave_meter(
    ctx: &UiCtx<'_>,
    rect: Rect,
    volume: f32,
    accent: Rgba,
    boost_accent: Rgba,
    track: Rgba,
    time_s: f32,
) {
    let bars = 32usize;
    let gap = 2.0;
    let bw = ((rect.w - gap * (bars as f32 - 1.0)) / bars as f32).max(1.5);
    let norm = (volume / 1.0).clamp(0.0, 1.5);
    let lit = (norm.min(1.0) * bars as f32).round() as usize;
    let boost_bars = if norm > 1.0 {
        ((norm - 1.0) / 0.5 * bars as f32).round() as usize
    } else {
        0
    };

    for i in 0..bars {
        let x = rect.x + i as f32 * (bw + gap);
        let wave = 0.72 + 0.28 * (time_s * 6.0 + i as f32 * 0.42).sin().abs();
        let active = i < lit;
        let boosted = i < boost_bars;
        let bh = if active {
            (rect.h * (0.38 + 0.56 * wave)).max(4.0)
        } else {
            rect.h * 0.26
        };
        let col = if boosted {
            boost_accent
        } else if active {
            accent
        } else {
            track
        };
        let r = Rect::new(x, rect.y + (rect.h - bh) * 0.5, bw, bh);
        ctx.draw.fill_rounded_rect(r, bw * 0.5, bw * 0.5, col);
    }
}

/// Vector SunGlyph morphing from crescent moon (low brightness) to full radiant sun (high brightness).
pub fn draw_sun_glyph(
    ctx: &UiCtx<'_>,
    center: Point,
    r: f32,
    frac: f32,
    color: Rgba,
    bg_cutout: Rgba,
) {
    let frac = frac.clamp(0.0, 1.0);
    let core_r = r * (0.46 + 0.14 * frac);
    ctx.draw.draw_circle(center, core_r, color);

    // Crescent moon cutout at low brightness fading away smoothly above 0.45
    if frac < 0.5 {
        let moon_t = 1.0 - (frac / 0.5);
        let offset = core_r * (0.55 + (1.0 - moon_t) * 0.9);
        ctx.draw.draw_circle(
            Point::new(center.x + offset * 0.7, center.y - offset * 0.45),
            core_r * 0.88,
            bg_cutout,
        );
    }

    // 8 solar rays growing outward with brightness
    if frac > 0.15 {
        let ray_scale = ((frac - 0.15) / 0.85).clamp(0.0, 1.0);
        let rot = frac * 0.6;
        for i in 0..8 {
            let ang = rot + (i as f32) * (PI * 0.25);
            let (s, c) = ang.sin_cos();
            let r0 = core_r + r * 0.18;
            let r1 = r0 + r * 0.30 * ray_scale;
            ctx.draw.draw_line(
                Point::new(center.x + c * r0, center.y + s * r0),
                Point::new(center.x + c * r1, center.y + s * r1),
                color,
                1.8,
            );
        }
    }
}

/// 12-star DaylightMeter for brightness OSD.
pub fn draw_daylight_meter(
    ctx: &UiCtx<'_>,
    rect: Rect,
    frac: f32,
    lit_color: Rgba,
    dim_color: Rgba,
    time_s: f32,
) {
    let stars = 12usize;
    let step = rect.w / stars as f32;
    let lit_count = (frac.clamp(0.0, 1.0) * stars as f32).round() as usize;
    let cy = rect.y + rect.h * 0.5;

    for i in 0..stars {
        let cx = rect.x + step * (i as f32 + 0.5);
        let is_lit = i < lit_count;
        let pulse = if is_lit {
            1.0 + 0.08 * (time_s * 5.0 + i as f32 * 0.5).sin()
        } else {
            0.78
        };
        let outer_r = (step * 0.32).min(rect.h * 0.38) * pulse;
        let inner_r = outer_r * 0.44;
        let pts = star_polygon_points(Point::new(cx, cy), outer_r, inner_r, 5);
        if is_lit {
            ctx.draw.fill_polygon(&pts, lit_color);
        } else {
            ctx.draw.stroke_polygon(&pts, dim_color, 1.2, true);
        }
    }
}

pub fn star_polygon_points(center: Point, outer_r: f32, inner_r: f32, points: usize) -> Vec<Point> {
    let n = points.max(3) * 2;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        let ang = -PI * 0.5 + (i as f32) * (PI / points.max(3) as f32);
        out.push(Point::new(center.x + r * ang.cos(), center.y + r * ang.sin()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_confirm_requires_two_clicks_for_destructive_actions() {
        let mut p = PowerConfirmState::default();
        let t0 = Instant::now();

        // Non-destructive Lock executes immediately
        assert_eq!(p.click(PowerAction::Lock, t0), Some(PowerAction::Lock));

        // Destructive Shutdown requires 2 clicks
        assert_eq!(p.click(PowerAction::Shutdown, t0), None);
        assert!(p.is_armed(PowerAction::Shutdown));
        assert_eq!(
            p.click(PowerAction::Shutdown, t0 + Duration::from_secs(1)),
            Some(PowerAction::Shutdown)
        );
        assert!(!p.is_armed(PowerAction::Shutdown));

        // Clicking a different destructive action switches armed target
        assert_eq!(p.click(PowerAction::Restart, t0), None);
        assert_eq!(p.click(PowerAction::LogOff, t0), None);
        assert!(p.is_armed(PowerAction::LogOff));

        // Timeout expires confirmation
        assert_eq!(
            p.click(PowerAction::LogOff, t0 + Duration::from_secs(5)),
            None
        );
        assert!(p.is_armed(PowerAction::LogOff));
    }

    #[test]
    fn masthead_produces_strings_for_all_18_themes() {
        let dt = DateTime::from_local(2026, 4, 15, 20, 30, 0, 330);
        for theme in ThemeId::ALL {
            let (clk, date, watch) = masthead_strings(theme, dt);
            assert!(!clk.is_empty(), "empty clock for {theme:?}");
            assert!(!date.is_empty(), "empty date for {theme:?}");
            assert!(!watch.is_empty(), "empty watch for {theme:?}");
        }
    }

    #[test]
    fn star_polygon_generates_expected_vertices() {
        let pts = star_polygon_points(Point::new(10.0, 10.0), 10.0, 4.0, 5);
        assert_eq!(pts.len(), 10);
        assert!((pts[0].x - 10.0).abs() < 1e-4);
        assert!((pts[0].y - 0.0).abs() < 1e-4);
    }
}
