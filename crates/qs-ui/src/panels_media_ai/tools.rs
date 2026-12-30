//! Productivity, Capture, Sharing, Avatar & Companion panels:
//! `CalendarView`, `GhPopoutView` (+ integrated Focus Timer), `NotesDrawerView`, `NotepadView`,
//! `ClipboardView` (History / 15.5k Emoji / Kaomoji), `ScreenshotEditorView` (11 tools + PNG export),
//! `SharePickerView` (pure-Rust QR + ephemeral LAN HTTP share), `AvatarPickerView`,
//! `PetHubView`, and `PetBubbleView`.

use super::{
    anchor_panel, draw_chip, draw_control_card, draw_panel_shell, draw_scrollbar,
    get_or_upload_bgra, open_url, panel_ink, panel_muted, AsyncSlot, ClipGuard, PanelCorner,
};
use crate::kit::{
    draw_button, draw_progress_bar, draw_spinner, draw_tab_bar, draw_text_field,
    format_duration_mmss, ScrollState, TextInputState, UiCtx,
};
use crate::shell_state::{ClipboardHistoryItem, PanelId, ShellAction, ShellState};
use qs_core::color::Rgba;
use qs_core::config::save_json;
use qs_core::pet::{eval_math, now_ms, parse_reminder, PetSpecies};
use qs_core::stores::{CalendarNote, DrawerNote, StickyNote};
use qs_render::{FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_services::github::GithubHeatmap;
use qs_themes::lore::{
    DateTime, Deco, Deva, Gothic, Hex, Neon, Press, Shinobi, Sky, Wabi, War, Xian,
};
use qs_themes::ThemeId;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// ============================================================================
// Shared Small Helpers
// ============================================================================

fn format_rel_time(ts_ms: u64) -> String {
    let now = now_ms();
    let diff_secs = now.saturating_sub(ts_ms) / 1000;
    if diff_secs < 60 {
        "just now".into()
    } else if diff_secs < 3600 {
        format!("{}m ago", diff_secs / 60)
    } else if diff_secs < 86400 {
        format!("{}h ago", diff_secs / 3600)
    } else {
        format!("{}d ago", diff_secs / 86400)
    }
}

fn draw_label(
    ctx: &mut UiCtx<'_>,
    text: &str,
    rect: Rect,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    color: Rgba,
) {
    let fam = ctx.font_ui().to_string();
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        text,
        rect,
        &fam,
        size,
        weight,
        false,
        align,
        TextWrap::NoWrap,
        color,
    );
}

fn draw_wrapped(
    ctx: &mut UiCtx<'_>,
    text: &str,
    rect: Rect,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    color: Rgba,
) {
    let fam = ctx.font_ui().to_string();
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        text,
        rect,
        &fam,
        size,
        weight,
        false,
        align,
        TextWrap::Wrap,
        color,
    );
}

// ============================================================================
// 1. CalendarView
// ============================================================================

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Returns `0..=6` where Monday = 0 and Sunday = 6.
pub fn first_weekday_monday_offset(year: i32, month: u32) -> u32 {
    let dt = DateTime::from_local(year, month.clamp(1, 12), 1, 12, 0, 0, 0);
    (dt.weekday + 6) % 7
}

pub fn format_date_key(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn month_grid_cells(year: i32, month: u32) -> Vec<Option<u32>> {
    let offset = first_weekday_monday_offset(year, month) as usize;
    let total = days_in_month(year, month) as usize;
    let mut cells = Vec::with_capacity(42);
    cells.resize(offset, None);
    for d in 1..=total {
        cells.push(Some(d as u32));
    }
    while cells.len() % 7 != 0 {
        cells.push(None);
    }
    cells
}

pub fn localized_calendar_banner(theme: ThemeId, dt: DateTime) -> (String, String) {
    let std_title = format!("{} {}", dt.month_name(), dt.year);
    match theme {
        ThemeId::Xianxia => (
            std_title,
            format!("{} · {}", Xian::chinese_date(dt), Xian::shichen(dt).zh),
        ),
        ThemeId::Wabisabi => {
            let ko = Wabi::season72(dt);
            let m = Wabi::MONTHS[(dt.month.saturating_sub(1) as usize) % 12];
            (
                format!("{} · {}", m.0, dt.year),
                format!("{} · {}", Wabi::era_year(dt), ko.ja),
            )
        }
        ThemeId::ArtDeco => (std_title, Deco::date(dt)),
        ThemeId::Gothic => (
            std_title,
            format!("{} · {}", Gothic::season(dt).en, Gothic::date(dt)),
        ),
        ThemeId::Newspaper => (std_title, Press::dateline(dt)),
        ThemeId::Observatory => {
            let site = Sky::current_site();
            let moon = Sky::moon(dt);
            (std_title, format!("{} · {}", Sky::phase_name(&moon), Sky::culminating(dt, &site)))
        }
        ThemeId::Devaloka => {
            let site = Sky::current_site();
            let pan = Deva::panchang(dt, &site);
            (std_title, format!("{} · {}", pan.masa, pan.tithi))
        }
        ThemeId::Grimoire => {
            let moon = Hex::moon_at(dt);
            (std_title, format!("{} · {}", Hex::date(dt), moon.name))
        }
        ThemeId::Sekiro => {
            let s = Shinobi::season(dt);
            (std_title, format!("{} · {}", Shinobi::date(dt), s.name))
        }
        ThemeId::Siege => {
            let s = War::season(dt);
            (std_title, format!("{} · {}", War::date(dt), s.name))
        }
        ThemeId::Cyberpunk => (
            std_title,
            format!("{} // {}", Neon::WEEKDAYS[dt.weekday as usize % 7], Neon::shift(dt)),
        ),
        _ => (
            std_title,
            format!("{} · {}", dt.weekday_name(), format_date_key(dt.year, dt.month, dt.day)),
        ),
    }
}

pub fn localized_weekday_headers(theme: ThemeId) -> [&'static str; 7] {
    match theme {
        ThemeId::Wabisabi | ThemeId::Sekiro => ["月", "火", "水", "木", "金", "土", "日"],
        ThemeId::Xianxia => ["一", "二", "三", "四", "五", "六", "日"],
        ThemeId::Devaloka => ["सो", "मं", "बु", "गु", "शु", "श", "र"],
        _ => ["M", "T", "W", "T", "F", "S", "S"],
    }
}

pub struct CalendarView {
    pub disp_year: i32,
    pub disp_month: u32,
    pub selected_year: i32,
    pub selected_month: u32,
    pub selected_day: u32,
    pub note_input: TextInputState,
    pub repeat_yearly: bool,
    pub notes_scroll: ScrollState,
    initialized: bool,
}

impl Default for CalendarView {
    fn default() -> Self {
        Self::new()
    }
}

impl CalendarView {
    pub fn new() -> Self {
        let now = DateTime::now_local();
        Self {
            disp_year: now.year,
            disp_month: now.month,
            selected_year: now.year,
            selected_month: now.month,
            selected_day: now.day,
            note_input: TextInputState::with_placeholder("Add note for selected day..."),
            repeat_yearly: false,
            notes_scroll: ScrollState::default(),
            initialized: false,
        }
    }

    pub fn step_month(&mut self, delta: i32) {
        let total_months = self.disp_year * 12 + (self.disp_month as i32 - 1) + delta;
        self.disp_year = total_months.div_euclid(12);
        self.disp_month = (total_months.rem_euclid(12) + 1) as u32;
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::Calendar) {
            self.initialized = false;
            return;
        }
        if !self.initialized {
            self.initialized = true;
            let now = state.now_local;
            self.disp_year = now.year;
            self.disp_month = now.month;
            self.selected_year = now.year;
            self.selected_month = now.month;
            self.selected_day = now.day;
        }

        let rect = anchor_panel(state, ctx.s(374.0), ctx.s(590.0), PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "Calendar & Notes", Some(PanelId::Calendar), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let disp_dt = DateTime::from_local(self.disp_year, self.disp_month, 1, 12, 0, 0, 0);
        let sel_dt = DateTime::from_local(
            self.selected_year,
            self.selected_month,
            self.selected_day.min(days_in_month(self.selected_year, self.selected_month)),
            12,
            0,
            0,
            0,
        );
        let (month_title, lore_sub) = localized_calendar_banner(ctx.theme, sel_dt);

        // Month navigation row
        let nav_h = ctx.s(34.0);
        let btn_w = ctx.s(34.0);
        let today_w = ctx.s(54.0);
        if draw_button(ctx, Rect::new(inner.x, inner.y, btn_w, nav_h), "", Some("chevron_left"), false) {
            self.step_month(-1);
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - btn_w, inner.y, btn_w, nav_h),
            "",
            Some("chevron_right"),
            false,
        ) {
            self.step_month(1);
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - btn_w - today_w - ctx.s(4.0), inner.y, today_w, nav_h),
            "Today",
            None,
            false,
        ) {
            let now = state.now_local;
            self.disp_year = now.year;
            self.disp_month = now.month;
            self.selected_year = now.year;
            self.selected_month = now.month;
            self.selected_day = now.day;
        }
        let header_title = format!("{} {}", disp_dt.month_name(), disp_dt.year);
        let title_r = Rect::new(
            inner.x + btn_w + ctx.s(6.0),
            inner.y,
            (inner.w - btn_w * 2.0 - today_w - ctx.s(16.0)).max(60.0),
            nav_h,
        );
        draw_label(ctx, &header_title, title_r, ctx.s(14.5), FontWeight::Bold, TextAlign::CenterLeft, ink);

        let mut y = inner.y + nav_h + ctx.s(4.0);
        draw_label(
            ctx,
            &format!("{month_title}  ·  {lore_sub}"),
            Rect::new(inner.x, y, inner.w, ctx.s(16.0)),
            ctx.s(11.0),
            FontWeight::Medium,
            TextAlign::CenterLeft,
            ctx.accent2,
        );
        y += ctx.s(20.0);

        // Weekday headers
        let gap = ctx.s(4.0);
        let cell_w = (inner.w - gap * 6.0) / 7.0;
        let wd_h = ctx.s(22.0);
        let headers = localized_weekday_headers(ctx.theme);
        for (i, h) in headers.iter().enumerate() {
            let r = Rect::new(inner.x + i as f32 * (cell_w + gap), y, cell_w, wd_h);
            let col = if i >= 5 { ctx.accent2 } else { muted };
            draw_label(ctx, h, r, ctx.s(11.5), FontWeight::SemiBold, TextAlign::Center, col);
        }
        y += wd_h + ctx.s(4.0);

        // Day grid
        let cells = month_grid_cells(self.disp_year, self.disp_month);
        let rows = (cells.len() / 7) as f32;
        let cell_h = ctx.s(36.0);
        let today = state.now_local;

        for (idx, cell) in cells.iter().enumerate() {
            let Some(day) = *cell else { continue };
            let r_idx = (idx / 7) as f32;
            let c_idx = (idx % 7) as f32;
            let cell_r = Rect::new(
                inner.x + c_idx * (cell_w + gap),
                y + r_idx * (cell_h + gap),
                cell_w,
                cell_h,
            );
            let is_today = today.year == self.disp_year && today.month == self.disp_month && today.day == day;
            let is_sel = self.selected_year == self.disp_year
                && self.selected_month == self.disp_month
                && self.selected_day == day;
            let key = format_date_key(self.disp_year, self.disp_month, day);
            let has_notes = !state.calendar_notes.notes_for(&key).is_empty();
            let hovered = ctx.input.hovered(cell_r);

            let rad = ctx.widget_style.control_radius(10.0);
            if is_today {
                ctx.draw.fill_rounded_rect(cell_r, rad, rad, ctx.accent);
            } else if hovered {
                ctx.draw.fill_rounded_rect(cell_r, rad, rad, ctx.colors.role("surface_container_highest"));
            }
            if is_sel && !is_today {
                ctx.draw.stroke_rounded_rect(cell_r, rad, rad, ctx.accent, 1.5);
            }

            let fg = if is_today {
                ctx.colors.role("on_primary")
            } else if is_sel {
                ctx.accent
            } else if idx % 7 >= 5 {
                muted
            } else {
                ink
            };
            draw_label(
                ctx,
                &day.to_string(),
                cell_r,
                ctx.s(12.5),
                if is_today || is_sel { FontWeight::Bold } else { FontWeight::Regular },
                TextAlign::Center,
                fg,
            );

            if has_notes {
                let dot_col = if is_today { ctx.colors.role("on_primary") } else { ctx.accent2 };
                ctx.draw.draw_circle(
                    Point::new(cell_r.center().x, cell_r.bottom() - ctx.s(5.0)),
                    ctx.s(2.4),
                    dot_col,
                );
            }

            if ctx.input.clicked(cell_r) {
                self.selected_year = self.disp_year;
                self.selected_month = self.disp_month;
                self.selected_day = day;
            }
        }
        y += rows * (cell_h + gap) + ctx.s(8.0);

        // Selected day notes panel
        let selected_key = format_date_key(self.selected_year, self.selected_month, self.selected_day);
        let notes_card = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(80.0));
        draw_control_card(ctx, notes_card, 1, false);
        let n_in = notes_card.inset(ctx.s(10.0), ctx.s(8.0));
        draw_label(
            ctx,
            &format!("Notes for {selected_key}"),
            Rect::new(n_in.x, n_in.y, n_in.w, ctx.s(20.0)),
            ctx.s(12.0),
            FontWeight::SemiBold,
            TextAlign::CenterLeft,
            ink,
        );

        let add_row_h = ctx.s(30.0);
        let yr_w = ctx.s(56.0);
        let add_w = ctx.s(44.0);
        let field_w = (n_in.w - yr_w - add_w - ctx.s(8.0)).max(80.0);
        let add_y = n_in.y + ctx.s(24.0);
        let submitted = draw_text_field(
            ctx,
            Rect::new(n_in.x, add_y, field_w, add_row_h),
            &mut self.note_input,
            "cal_note_input",
        );
        if draw_chip(
            ctx,
            Rect::new(n_in.x + field_w + ctx.s(4.0), add_y, yr_w, add_row_h),
            "Yearly",
            self.repeat_yearly,
        ) {
            self.repeat_yearly = !self.repeat_yearly;
        }
        let add_clicked = draw_button(
            ctx,
            Rect::new(n_in.right() - add_w, add_y, add_w, add_row_h),
            "",
            Some("add"),
            false,
        );
        if (submitted || add_clicked) && !self.note_input.text.trim().is_empty() {
            let txt = self.note_input.text.trim().to_string();
            let now = now_ms();
            let item = CalendarNote {
                id: format!("cn-{now}"),
                text: txt,
                time: now,
                repeat: if self.repeat_yearly { "yearly" } else { "none" }.into(),
            };
            state.calendar_notes.by_date.entry(selected_key.clone()).or_default().push(item);
            self.note_input.clear();
            self.repeat_yearly = false;
            state.actions.push(ShellAction::SaveCalendarNotes);
        }

        let list_vp = Rect::new(
            n_in.x,
            add_y + add_row_h + ctx.s(6.0),
            n_in.w,
            (n_in.bottom() - (add_y + add_row_h + ctx.s(6.0))).max(24.0),
        );
        self.notes_scroll.update(list_vp, ctx.input);
        let items = state.calendar_notes.notes_for(&selected_key);
        let row_h = ctx.s(28.0);
        let mut del_id: Option<String> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, list_vp);
            if items.is_empty() {
                draw_label(
                    ctx,
                    "No notes on this date.",
                    list_vp,
                    ctx.s(11.5),
                    FontWeight::Regular,
                    TextAlign::Center,
                    muted,
                );
            } else {
                for (i, item) in items.iter().enumerate() {
                    let ry = list_vp.y + i as f32 * (row_h + ctx.s(4.0)) - self.notes_scroll.offset;
                    if ry + row_h < list_vp.y || ry > list_vp.bottom() {
                        continue;
                    }
                    let rr = Rect::new(list_vp.x, ry, list_vp.w - ctx.s(6.0), row_h);
                    ctx.draw.fill_rounded_rect(rr, ctx.s(6.0), ctx.s(6.0), ctx.colors.role("surface_container_low"));
                    let prefix = if item.repeat == "yearly" { "↻ " } else { "• " };
                    let del_w = ctx.s(24.0);
                    draw_label(
                        ctx,
                        &format!("{prefix}{}", item.text),
                        Rect::new(rr.x + ctx.s(6.0), rr.y, (rr.w - del_w - ctx.s(10.0)).max(20.0), rr.h),
                        ctx.s(11.5),
                        FontWeight::Regular,
                        TextAlign::CenterLeft,
                        ink,
                    );
                    if draw_button(
                        ctx,
                        Rect::new(rr.right() - del_w - ctx.s(2.0), rr.y + ctx.s(2.0), del_w, rr.h - ctx.s(4.0)),
                        "",
                        Some("delete"),
                        false,
                    ) {
                        del_id = Some(item.id.clone());
                    }
                }
            }
        }
        self.notes_scroll.content_height = (items.len() as f32 * (row_h + ctx.s(4.0))).max(list_vp.h);
        draw_scrollbar(ctx, list_vp, &self.notes_scroll);

        if let Some(id) = del_id {
            for list in state.calendar_notes.by_date.values_mut() {
                list.retain(|n| n.id != id);
            }
            state.calendar_notes.by_date.retain(|_, list| !list.is_empty());
            state.actions.push(ShellAction::SaveCalendarNotes);
        }
    }
}

// ============================================================================
// 2. GhPopoutView (GitHub Heatmap + Integrated Focus Timer)
// ============================================================================

pub struct GhPopoutView {
    pub active_tab: usize,
    pub timer_running: bool,
    pub timer_finished: bool,
    pub timer_total_secs: u64,
    pub timer_remaining_secs: u64,
    pub username_input: TextInputState,
    pub custom_mins_input: TextInputState,
    pub timer_msg_input: TextInputState,
    pub gh_status: String,
    pub hovered_day_info: String,
    fetch_slot: AsyncSlot<Result<GithubHeatmap, String>>,
    auto_fetched: bool,
    last_tick: Option<Instant>,
    accum_secs: f64,
}

impl Default for GhPopoutView {
    fn default() -> Self {
        Self::new()
    }
}

impl GhPopoutView {
    pub fn new() -> Self {
        Self {
            active_tab: 0,
            timer_running: false,
            timer_finished: false,
            timer_total_secs: 25 * 60,
            timer_remaining_secs: 25 * 60,
            username_input: TextInputState::with_placeholder("GitHub username (e.g. torvalds)"),
            custom_mins_input: TextInputState::with_placeholder("Mins"),
            timer_msg_input: TextInputState::with_placeholder("Notification message..."),
            gh_status: String::new(),
            hovered_day_info: String::new(),
            fetch_slot: AsyncSlot::default(),
            auto_fetched: false,
            last_tick: None,
            accum_secs: 0.0,
        }
    }

    pub fn start_preset(&mut self, minutes: u64) {
        let secs = minutes.max(1) * 60;
        self.timer_total_secs = secs;
        self.timer_remaining_secs = secs;
        self.timer_finished = false;
        self.timer_running = true;
        self.last_tick = Some(Instant::now());
        self.accum_secs = 0.0;
    }

    pub fn reset_timer(&mut self) {
        self.timer_running = false;
        self.timer_finished = false;
        self.timer_remaining_secs = self.timer_total_secs;
        self.last_tick = None;
        self.accum_secs = 0.0;
    }

    pub fn advance_timer_secs(&mut self, elapsed_secs: u64, state: &mut ShellState) {
        if !self.timer_running || elapsed_secs == 0 {
            return;
        }
        if self.timer_remaining_secs > elapsed_secs {
            self.timer_remaining_secs -= elapsed_secs;
        } else {
            self.timer_remaining_secs = 0;
            self.timer_running = false;
            self.timer_finished = true;
            let body = if self.timer_msg_input.text.trim().is_empty() {
                "Focus timer finished!".to_string()
            } else {
                self.timer_msg_input.text.trim().to_string()
            };
            state.actions.push(ShellAction::Notify {
                title: "Focus Timer Done".into(),
                body,
                critical: false,
            });
        }
    }

    pub fn tick_timer(&mut self, state: &mut ShellState) {
        if !self.timer_running {
            self.last_tick = None;
            self.accum_secs = 0.0;
            return;
        }
        let now = Instant::now();
        if let Some(prev) = self.last_tick {
            self.accum_secs += now.duration_since(prev).as_secs_f64();
            if self.accum_secs >= 1.0 {
                let whole = self.accum_secs.floor() as u64;
                self.accum_secs -= whole as f64;
                self.advance_timer_secs(whole, state);
            }
        }
        self.last_tick = Some(now);
    }

    fn trigger_fetch(&mut self, state: &ShellState) {
        let user = state.github_cfg.username.trim().to_string();
        if user.is_empty() || self.fetch_slot.in_flight {
            return;
        }
        let client = state.services.github.clone();
        self.gh_status = format!("Fetching @{user}...");
        self.fetch_slot.spawn(move || client.fetch_contributions(&user).map_err(|e| e.to_string()));
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if let Some(res) = self.fetch_slot.poll() {
            match res {
                Ok(map) => {
                    self.gh_status = format!("@{} · {} contributions (365d)", map.author, map.total_365);
                    state.github_heatmap = Some(map);
                }
                Err(e) => self.gh_status = e,
            }
        }

        if !state.is_open(PanelId::Github) {
            return;
        }
        if !self.auto_fetched {
            self.auto_fetched = true;
            if self.username_input.text.is_empty() && !state.github_cfg.username.is_empty() {
                self.username_input.set_text(&state.github_cfg.username);
            }
            if state.github_heatmap.is_none() && !state.github_cfg.username.trim().is_empty() {
                self.trigger_fetch(state);
            }
        }

        let rect = anchor_panel(state, ctx.s(740.0), ctx.s(430.0), PanelCorner::BottomRight);
        let inner = draw_panel_shell(ctx, rect, "GitHub & Focus Timer", Some(PanelId::Github), state);

        let tab_r = Rect::new(inner.x, inner.y, ctx.s(260.0), ctx.s(32.0));
        if let Some(t) = draw_tab_bar(
            ctx,
            tab_r,
            &[("GitHub", "public"), ("Focus Timer", "schedule")],
            self.active_tab,
        ) {
            self.active_tab = t;
        }

        let body = Rect::new(
            inner.x,
            tab_r.bottom() + ctx.s(10.0),
            inner.w,
            (inner.bottom() - tab_r.bottom() - ctx.s(10.0)).max(80.0),
        );

        if self.active_tab == 0 {
            self.render_github_tab(ctx, state, body);
        } else {
            self.render_timer_tab(ctx, state, body);
        }
    }

    fn render_github_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // User input + Refresh button
        let row_h = ctx.s(32.0);
        let ref_w = ctx.s(104.0);
        let prof_w = ctx.s(90.0);
        let field_w = (area.w - ref_w - prof_w - ctx.s(12.0)).max(120.0);
        let submitted = draw_text_field(
            ctx,
            Rect::new(area.x, area.y, field_w, row_h),
            &mut self.username_input,
            "gh_username_input",
        );
        let ref_clicked = draw_button(
            ctx,
            Rect::new(area.x + field_w + ctx.s(6.0), area.y, ref_w, row_h),
            "Refresh",
            Some("refresh"),
            self.fetch_slot.in_flight,
        );
        if submitted || ref_clicked {
            let trimmed = self.username_input.text.trim().to_string();
            if !trimmed.is_empty() {
                state.github_cfg.username = trimmed;
                let _ = save_json(&state.paths.data_dir.join("github.json"), &state.github_cfg);
                self.trigger_fetch(state);
            }
        }
        if draw_button(
            ctx,
            Rect::new(area.right() - prof_w, area.y, prof_w, row_h),
            "Profile",
            Some("public"),
            false,
        ) {
            let u = state.github_cfg.username.trim();
            if !u.is_empty() {
                open_url(&format!("https://github.com/{u}"));
            }
        }

        let stats_y = area.y + row_h + ctx.s(10.0);
        let stats_h = ctx.s(54.0);
        let stats_r = Rect::new(area.x, stats_y, area.w, stats_h);
        draw_control_card(ctx, stats_r, 0, false);

        if self.fetch_slot.in_flight {
            draw_spinner(
                ctx,
                Point::new(stats_r.right() - ctx.s(22.0), stats_r.center().y),
                ctx.s(9.0),
                ctx.accent,
            );
        }

        let (headline, subline) = if let Some(ref map) = state.github_heatmap {
            (
                format!("@{}  ·  {} contributions in the last year", map.author, map.total_365),
                format!("Peak day: {}  ·  {} days tracked  {}", map.max_count, map.days.len(), self.hovered_day_info),
            )
        } else if !self.gh_status.is_empty() {
            (self.gh_status.clone(), "Enter your GitHub handle above and click Refresh.".into())
        } else {
            (
                "No GitHub heatmap loaded".into(),
                "Enter a GitHub username above and click Refresh.".into(),
            )
        };
        draw_label(
            ctx,
            &headline,
            Rect::new(stats_r.x + ctx.s(12.0), stats_r.y + ctx.s(6.0), stats_r.w - ctx.s(44.0), ctx.s(22.0)),
            ctx.s(13.5),
            FontWeight::SemiBold,
            TextAlign::CenterLeft,
            ink,
        );
        draw_label(
            ctx,
            &subline,
            Rect::new(stats_r.x + ctx.s(12.0), stats_r.y + ctx.s(28.0), stats_r.w - ctx.s(24.0), ctx.s(18.0)),
            ctx.s(11.5),
            FontWeight::Regular,
            TextAlign::CenterLeft,
            muted,
        );

        // 52-week contribution heatmap grid
        let grid_card = Rect::new(
            area.x,
            stats_r.bottom() + ctx.s(10.0),
            area.w,
            (area.bottom() - stats_r.bottom() - ctx.s(10.0)).max(80.0),
        );
        draw_control_card(ctx, grid_card, 1, false);
        let g_in = grid_card.inset(ctx.s(12.0), ctx.s(12.0));

        let cols = 52usize;
        let rows = 7usize;
        let spacing = ctx.s(2.0);
        let cell_sz = (((g_in.w - spacing * (cols as f32 - 1.0)) / cols as f32)
            .min((g_in.h - ctx.s(24.0) - spacing * (rows as f32 - 1.0)) / rows as f32))
        .clamp(4.0, ctx.s(14.0));
        let grid_w = cols as f32 * (cell_sz + spacing) - spacing;
        let start_x = g_in.x + (g_in.w - grid_w) * 0.5;
        let start_y = g_in.y + ctx.s(4.0);

        let days = state.github_heatmap.as_ref().map(|h| h.days.as_slice()).unwrap_or(&[]);
        let total_slots = cols * rows; // 364 cells
        let pad_front = total_slots.saturating_sub(days.len());

        let palette = [
            ctx.colors.role("surface_container_low"),
            Rgba::from_rgb_u8(0x0e, 0x44, 0x29),
            Rgba::from_rgb_u8(0x00, 0x6d, 0x32),
            Rgba::from_rgb_u8(0x26, 0xa6, 0x41),
            Rgba::from_rgb_u8(0x39, 0xd3, 0x53),
        ];

        self.hovered_day_info.clear();
        for slot in 0..total_slots {
            let col = slot / rows;
            let row = slot % rows;
            let cr = Rect::new(
                start_x + col as f32 * (cell_sz + spacing),
                start_y + row as f32 * (cell_sz + spacing),
                cell_sz,
                cell_sz,
            );
            let day_opt = if slot >= pad_front {
                days.get(slot - pad_front)
            } else {
                None
            };
            let level = day_opt.map(|d| (d.level as usize).min(4)).unwrap_or(0);
            let hovered = ctx.input.hovered(cr);
            let fill = if hovered { ctx.accent } else { palette[level] };
            ctx.draw.fill_rounded_rect(cr, ctx.s(2.0), ctx.s(2.0), fill);
            if level == 0 {
                ctx.draw.stroke_rounded_rect(cr, ctx.s(2.0), ctx.s(2.0), ink.with_alpha(0.08), 0.7);
            }
            if hovered {
                if let Some(d) = day_opt {
                    self.hovered_day_info = format!("·  {}: {} commits", d.date, d.count);
                }
            }
        }

        // Legend at bottom of grid card
        let leg_y = g_in.bottom() - ctx.s(16.0);
        let mut lx = g_in.right() - ctx.s(130.0);
        draw_label(ctx, "Less", Rect::new(lx, leg_y, ctx.s(30.0), ctx.s(14.0)), ctx.s(10.0), FontWeight::Regular, TextAlign::CenterRight, muted);
        lx += ctx.s(34.0);
        for c in palette {
            ctx.draw.fill_rounded_rect(Rect::new(lx, leg_y + ctx.s(2.0), ctx.s(10.0), ctx.s(10.0)), 2.0, 2.0, c);
            lx += ctx.s(13.0);
        }
        draw_label(ctx, "More", Rect::new(lx + ctx.s(2.0), leg_y, ctx.s(32.0), ctx.s(14.0)), ctx.s(10.0), FontWeight::Regular, TextAlign::CenterLeft, muted);
    }

    fn render_timer_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let card = Rect::new(area.x, area.y, area.w, area.h);
        draw_control_card(ctx, card, 0, self.timer_finished);
        let in_r = card.inset(ctx.s(16.0), ctx.s(16.0));

        // Left circular progress dial
        let dial_sz = ctx.s(190.0).min(in_r.h);
        let dial_center = Point::new(in_r.x + dial_sz * 0.5 + ctx.s(10.0), in_r.center().y);
        let radius = dial_sz * 0.44;
        ctx.draw.stroke_circle(dial_center, radius, ctx.colors.role("surface_container_highest"), ctx.s(7.0));

        let frac = if self.timer_total_secs > 0 {
            1.0 - (self.timer_remaining_secs as f32 / self.timer_total_secs as f32)
        } else {
            0.0
        };
        let ring_col = if self.timer_finished { ctx.accent2 } else { ctx.accent };
        if self.timer_finished {
            ctx.draw.draw_arc(dial_center, radius, radius, -90.0, 360.0, ring_col, ctx.s(8.0));
        } else if frac > 0.005 {
            ctx.draw.draw_arc(dial_center, radius, radius, -90.0, 360.0 * frac, ring_col, ctx.s(7.0));
        }

        let rem = self.timer_remaining_secs;
        let h = rem / 3600;
        let m = (rem % 3600) / 60;
        let s = rem % 60;
        let time_str = format!("{h:02}:{m:02}:{s:02}");
        let fam_mono = ctx.font_mono().to_string();
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &time_str,
            Rect::new(dial_center.x - radius, dial_center.y - ctx.s(18.0), radius * 2.0, ctx.s(36.0)),
            &fam_mono,
            ctx.s(26.0),
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            if self.timer_finished { ctx.accent2 } else { ink },
        );
        if self.timer_finished {
            draw_label(
                ctx,
                "DONE",
                Rect::new(dial_center.x - ctx.s(40.0), dial_center.y + ctx.s(22.0), ctx.s(80.0), ctx.s(20.0)),
                ctx.s(11.0),
                FontWeight::Bold,
                TextAlign::Center,
                ctx.accent2,
            );
        }

        // Right side controls
        let rx = in_r.x + dial_sz + ctx.s(32.0);
        let rw = (in_r.right() - rx).max(160.0);
        let mut ry = in_r.y + ctx.s(10.0);

        draw_label(ctx, "POMODORO & FOCUS TIMER", Rect::new(rx, ry, rw, ctx.s(18.0)), ctx.s(11.0), FontWeight::Bold, TextAlign::CenterLeft, ctx.accent);
        ry += ctx.s(26.0);

        // Preset chips + Custom mins
        let preset_w = ctx.s(64.0);
        let gap = ctx.s(8.0);
        for (i, mins) in [15u64, 25, 45].iter().enumerate() {
            let pr = Rect::new(rx + i as f32 * (preset_w + gap), ry, preset_w, ctx.s(32.0));
            let active = self.timer_total_secs == mins * 60;
            if draw_chip(ctx, pr, &format!("{mins}m"), active) {
                self.start_preset(*mins);
            }
        }
        let custom_x = rx + 3.0 * (preset_w + gap);
        let custom_w = (rx + rw - custom_x - ctx.s(48.0)).max(50.0);
        let sub_m = draw_text_field(
            ctx,
            Rect::new(custom_x, ry, custom_w, ctx.s(32.0)),
            &mut self.custom_mins_input,
            "gh_timer_mins",
        );
        let set_m = draw_button(ctx, Rect::new(rx + rw - ctx.s(44.0), ry, ctx.s(44.0), ctx.s(32.0)), "Set", None, false);
        if (sub_m || set_m) && !self.custom_mins_input.text.trim().is_empty() {
            if let Ok(m) = self.custom_mins_input.text.trim().parse::<u64>() {
                if m > 0 {
                    self.start_preset(m.min(600));
                }
            }
        }
        ry += ctx.s(46.0);

        draw_label(ctx, "Completion Alert", Rect::new(rx, ry, rw, ctx.s(16.0)), ctx.s(11.0), FontWeight::Medium, TextAlign::CenterLeft, muted);
        ry += ctx.s(20.0);
        draw_text_field(ctx, Rect::new(rx, ry, rw, ctx.s(32.0)), &mut self.timer_msg_input, "gh_timer_msg");
        ry += ctx.s(46.0);

        // Start / Pause / Reset
        let half_w = (rw - gap) * 0.5;
        let toggle_lbl = if self.timer_running { "Pause" } else { "Start" };
        let toggle_ico = if self.timer_running { "pause" } else { "play_arrow" };
        if draw_button(ctx, Rect::new(rx, ry, half_w, ctx.s(36.0)), toggle_lbl, Some(toggle_ico), self.timer_running) {
            if self.timer_running {
                self.timer_running = false;
                self.last_tick = None;
            } else {
                if self.timer_remaining_secs == 0 {
                    self.timer_remaining_secs = self.timer_total_secs.max(60);
                }
                self.timer_finished = false;
                self.timer_running = true;
                self.last_tick = Some(Instant::now());
            }
        }
        if draw_button(ctx, Rect::new(rx + half_w + gap, ry, half_w, ctx.s(36.0)), "Reset", Some("restart_alt"), false) {
            self.reset_timer();
        }
        let _ = state;
    }
}

// ============================================================================
// 3. NotesDrawerView
// ============================================================================

pub struct NotesDrawerView {
    pub active_category: String,
    pub search_input: TextInputState,
    pub add_input: TextInputState,
    pub cat_input: TextInputState,
    pub scroll: ScrollState,
    pub adding_cat: bool,
}

impl Default for NotesDrawerView {
    fn default() -> Self {
        Self::new()
    }
}

impl NotesDrawerView {
    pub fn new() -> Self {
        Self {
            active_category: "notes".into(),
            search_input: TextInputState::with_placeholder("Filter notes..."),
            add_input: TextInputState::with_placeholder("Write a quick note and press Enter..."),
            cat_input: TextInputState::with_placeholder("New category..."),
            scroll: ScrollState::default(),
            adding_cat: false,
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::Notes) {
            return;
        }
        if state.notes.categories.is_empty() {
            state.notes.categories.push("notes".into());
        }
        if !state.notes.categories.contains(&self.active_category) {
            self.active_category = state.notes.categories[0].clone();
        }

        let rect = anchor_panel(state, ctx.s(680.0), ctx.s(540.0), PanelCorner::Center);
        let inner = draw_panel_shell(ctx, rect, "Quick Notes Drawer", Some(PanelId::Notes), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Top search + sort + add category
        let row_h = ctx.s(32.0);
        let sort_w = ctx.s(94.0);
        let cat_btn_w = ctx.s(82.0);
        let search_w = (inner.w - sort_w - cat_btn_w - ctx.s(12.0)).max(120.0);
        draw_text_field(
            ctx,
            Rect::new(inner.x, inner.y, search_w, row_h),
            &mut self.search_input,
            "notes_search",
        );
        let sort_lbl = if state.notes.sort_descending { "Newest" } else { "Oldest" };
        if draw_button(
            ctx,
            Rect::new(inner.x + search_w + ctx.s(6.0), inner.y, sort_w, row_h),
            sort_lbl,
            Some("refresh"),
            false,
        ) {
            state.notes.sort_descending = !state.notes.sort_descending;
            state.actions.push(ShellAction::SaveNotes);
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - cat_btn_w, inner.y, cat_btn_w, row_h),
            "Category",
            Some("add"),
            self.adding_cat,
        ) {
            self.adding_cat = !self.adding_cat;
        }

        let mut y = inner.y + row_h + ctx.s(8.0);
        if self.adding_cat {
            let add_cat_w = ctx.s(68.0);
            let sub = draw_text_field(
                ctx,
                Rect::new(inner.x, y, inner.w - add_cat_w - ctx.s(6.0), row_h),
                &mut self.cat_input,
                "notes_cat_input",
            );
            let ok = draw_button(
                ctx,
                Rect::new(inner.right() - add_cat_w, y, add_cat_w, row_h),
                "Create",
                None,
                false,
            );
            if (sub || ok) && !self.cat_input.text.trim().is_empty() {
                let name = self.cat_input.text.trim().to_string();
                if !state.notes.categories.contains(&name) {
                    state.notes.categories.push(name.clone());
                }
                self.active_category = name;
                self.cat_input.clear();
                self.adding_cat = false;
                state.actions.push(ShellAction::SaveNotes);
            }
            y += row_h + ctx.s(8.0);
        }

        // Category pills
        let mut cx = inner.x;
        let pill_h = ctx.s(28.0);
        let cats = state.notes.categories.clone();
        let mut del_cat: Option<String> = None;
        for cat in &cats {
            let pw = (ctx.s(24.0) + cat.len() as f32 * ctx.s(7.5)).clamp(ctx.s(62.0), ctx.s(150.0));
            if cx + pw > inner.right() {
                cx = inner.x;
                y += pill_h + ctx.s(6.0);
            }
            let pr = Rect::new(cx, y, pw, pill_h);
            let active = *cat == self.active_category;
            if draw_chip(ctx, pr, cat, active) {
                self.active_category = cat.clone();
            }
            if cat != "notes" && active {
                let xr = Rect::new(pr.right() - ctx.s(18.0), pr.y + ctx.s(4.0), ctx.s(16.0), pill_h - ctx.s(8.0));
                if draw_button(ctx, xr, "", Some("close"), false) {
                    del_cat = Some(cat.clone());
                }
            }
            cx += pw + ctx.s(6.0);
        }
        if let Some(dc) = del_cat {
            state.notes.categories.retain(|c| c != &dc);
            state.notes.notes.retain(|n| n.category != dc);
            self.active_category = "notes".into();
            state.actions.push(ShellAction::SaveNotes);
        }
        y += pill_h + ctx.s(10.0);

        // Add note field
        let add_btn_w = ctx.s(78.0);
        let sub_note = draw_text_field(
            ctx,
            Rect::new(inner.x, y, inner.w - add_btn_w - ctx.s(6.0), row_h),
            &mut self.add_input,
            "notes_add_input",
        );
        let clk_note = draw_button(
            ctx,
            Rect::new(inner.right() - add_btn_w, y, add_btn_w, row_h),
            "Add",
            Some("add"),
            false,
        );
        if (sub_note || clk_note) && !self.add_input.text.trim().is_empty() {
            let now = now_ms();
            state.notes.notes.push(DrawerNote {
                id: format!("dn-{now}"),
                text: self.add_input.text.trim().to_string(),
                subtext: String::new(),
                time: now,
                category: self.active_category.clone(),
            });
            self.add_input.clear();
            state.actions.push(ShellAction::SaveNotes);
        }
        y += row_h + ctx.s(10.0);

        // Filtered notes list
        let vp = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(40.0));
        self.scroll.update(vp, ctx.input);

        let q = self.search_input.text.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = state
            .notes
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.category == self.active_category
                    && (q.is_empty()
                        || n.text.to_ascii_lowercase().contains(&q)
                        || n.subtext.to_ascii_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        if state.notes.sort_descending {
            indices.sort_by(|&a, &b| state.notes.notes[b].time.cmp(&state.notes.notes[a].time));
        } else {
            indices.sort_by(|&a, &b| state.notes.notes[a].time.cmp(&state.notes.notes[b].time));
        }

        let card_h = ctx.s(54.0);
        let gap = ctx.s(8.0);
        let mut toggle_idx: Option<usize> = None;
        let mut delete_idx: Option<usize> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if indices.is_empty() {
                draw_label(
                    ctx,
                    "No notes in this category yet.",
                    vp,
                    ctx.s(12.5),
                    FontWeight::Regular,
                    TextAlign::Center,
                    muted,
                );
            } else {
                for (vis_i, &idx) in indices.iter().enumerate() {
                    let cy = vp.y + vis_i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let note = &state.notes.notes[idx];
                    let done = note.subtext == "done";
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, vis_i, done);

                    let chk_r = Rect::new(cr.x + ctx.s(10.0), cr.y + (card_h - ctx.s(26.0)) * 0.5, ctx.s(26.0), ctx.s(26.0));
                    if draw_button(ctx, chk_r, "", Some("check"), done) {
                        toggle_idx = Some(idx);
                    }

                    let act_w = ctx.s(60.0);
                    let tx = chk_r.right() + ctx.s(10.0);
                    let tw = (cr.right() - act_w - tx - ctx.s(8.0)).max(40.0);
                    draw_label(
                        ctx,
                        &note.text,
                        Rect::new(tx, cr.y + ctx.s(8.0), tw, ctx.s(20.0)),
                        ctx.s(13.0),
                        FontWeight::Medium,
                        TextAlign::CenterLeft,
                        if done { muted } else { ink },
                    );
                    draw_label(
                        ctx,
                        &format!("{}  ·  {}", note.category, format_rel_time(note.time)),
                        Rect::new(tx, cr.y + ctx.s(28.0), tw, ctx.s(18.0)),
                        ctx.s(10.5),
                        FontWeight::Regular,
                        TextAlign::CenterLeft,
                        muted,
                    );

                    let cp_r = Rect::new(cr.right() - ctx.s(62.0), cr.y + ctx.s(13.0), ctx.s(26.0), ctx.s(26.0));
                    if draw_button(ctx, cp_r, "", Some("content_copy"), false) {
                        state.actions.push(ShellAction::CopyText(note.text.clone()));
                    }
                    let del_r = Rect::new(cr.right() - ctx.s(32.0), cr.y + ctx.s(13.0), ctx.s(26.0), ctx.s(26.0));
                    if draw_button(ctx, del_r, "", Some("delete"), false) {
                        delete_idx = Some(idx);
                    }
                }
            }
        }
        self.scroll.content_height = (indices.len() as f32 * (card_h + gap)).max(vp.h);
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(i) = toggle_idx {
            let n = &mut state.notes.notes[i];
            n.subtext = if n.subtext == "done" { String::new() } else { "done".into() };
            state.actions.push(ShellAction::SaveNotes);
        }
        if let Some(i) = delete_idx {
            state.notes.notes.remove(i);
            state.actions.push(ShellAction::SaveNotes);
        }
    }
}

// ============================================================================
// 4. NotepadView (Tabbed Scratchpad with Multiline Editor)
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct MultilineEditorState {
    pub text: String,
    pub cursor: usize,
    pub scroll: ScrollState,
}

impl MultilineEditorState {
    pub fn set_text(&mut self, s: &str) {
        self.text = s.to_string();
        self.cursor = self.text.len();
    }

    pub fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }

    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    pub fn line_count(&self) -> usize {
        self.text.split('\n').count().max(1)
    }

    pub fn handle_input(&mut self, input: &crate::kit::InputSnapshot) -> bool {
        let mut changed = false;
        self.cursor = self.cursor.min(self.text.len());
        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }

        for &vk in &input.keys_pressed {
            match vk {
                0x0D => {
                    self.text.insert(self.cursor, '\n');
                    self.cursor += 1;
                    changed = true;
                }
                0x08 => {
                    if self.cursor > 0 {
                        let mut prev = self.cursor - 1;
                        while prev > 0 && !self.text.is_char_boundary(prev) {
                            prev -= 1;
                        }
                        self.text.drain(prev..self.cursor);
                        self.cursor = prev;
                        changed = true;
                    }
                }
                0x2E => {
                    if self.cursor < self.text.len() {
                        let mut next = self.cursor + 1;
                        while next < self.text.len() && !self.text.is_char_boundary(next) {
                            next += 1;
                        }
                        self.text.drain(self.cursor..next);
                        changed = true;
                    }
                }
                0x25 => {
                    if self.cursor > 0 {
                        self.cursor -= 1;
                        while self.cursor > 0 && !self.text.is_char_boundary(self.cursor) {
                            self.cursor -= 1;
                        }
                    }
                }
                0x27 => {
                    if self.cursor < self.text.len() {
                        self.cursor += 1;
                        while self.cursor < self.text.len() && !self.text.is_char_boundary(self.cursor) {
                            self.cursor += 1;
                        }
                    }
                }
                0x26 => {
                    // Up arrow: move to previous line same column
                    let before = &self.text[..self.cursor];
                    if let Some(cur_line_start) = before.rfind('\n') {
                        let col = before[cur_line_start + 1..].chars().count();
                        let prev_slice = &before[..cur_line_start];
                        let prev_start = prev_slice.rfind('\n').map(|p| p + 1).unwrap_or(0);
                        let target_col = prev_slice[prev_start..]
                            .char_indices()
                            .nth(col)
                            .map(|(i, _)| prev_start + i)
                            .unwrap_or(cur_line_start);
                        self.cursor = target_col;
                    }
                }
                0x28 => {
                    // Down arrow: move to next line same column
                    let before = &self.text[..self.cursor];
                    let line_start = before.rfind('\n').map(|p| p + 1).unwrap_or(0);
                    let col = before[line_start..].chars().count();
                    if let Some(nl_rel) = self.text[self.cursor..].find('\n') {
                        let next_start = self.cursor + nl_rel + 1;
                        let next_end = self.text[next_start..]
                            .find('\n')
                            .map(|p| next_start + p)
                            .unwrap_or(self.text.len());
                        self.cursor = self.text[next_start..next_end]
                            .char_indices()
                            .nth(col)
                            .map(|(i, _)| next_start + i)
                            .unwrap_or(next_end);
                    }
                }
                0x24 => {
                    let line_start = self.text[..self.cursor].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    self.cursor = line_start;
                }
                0x23 => {
                    self.cursor = self.text[self.cursor..]
                        .find('\n')
                        .map(|p| self.cursor + p)
                        .unwrap_or(self.text.len());
                }
                _ => {}
            }
        }

        if input.ctrl {
            if input.key_pressed(b'V' as u16) {
                if let Ok(Some(clip)) = qs_sys::clipboard::read_text() {
                    let clean = clip.replace('\r', "");
                    self.text.insert_str(self.cursor, &clean);
                    self.cursor += clean.len();
                    changed = true;
                }
            } else if input.key_pressed(b'C' as u16) {
                let _ = qs_sys::clipboard::write_text(&self.text);
            }
            return changed;
        }

        for &ch in &input.chars_typed {
            if !ch.is_control() {
                self.text.insert(self.cursor, ch);
                self.cursor += ch.len_utf8();
                changed = true;
            }
        }
        changed
    }
}

pub struct NotepadView {
    pub active_tab: usize,
    pub editor: MultilineEditorState,
    synced_id: String,
}

impl Default for NotepadView {
    fn default() -> Self {
        Self::new()
    }
}

impl NotepadView {
    pub fn new() -> Self {
        Self {
            active_tab: 0,
            editor: MultilineEditorState::default(),
            synced_id: String::new(),
        }
    }

    fn ensure_tab_synced(&mut self, state: &mut ShellState) {
        if state.notepad.notes.is_empty() {
            let now = now_ms();
            state.notepad.notes.push(StickyNote {
                id: format!("sp-{now}"),
                text: String::new(),
                time: now,
            });
            self.active_tab = 0;
        }
        self.active_tab = self.active_tab.min(state.notepad.notes.len() - 1);
        let note = &state.notepad.notes[self.active_tab];
        if self.synced_id != note.id {
            self.synced_id = note.id.clone();
            self.editor.set_text(&note.text);
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::Notepad) {
            return;
        }
        self.ensure_tab_synced(state);

        let rect = anchor_panel(state, ctx.s(720.0), ctx.s(520.0), PanelCorner::Center);
        let inner = draw_panel_shell(ctx, rect, "Scratchpad", Some(PanelId::Notepad), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Tab strip
        let tab_h = ctx.s(30.0);
        let new_w = ctx.s(64.0);
        let mut tx = inner.x;
        let max_tabs_right = inner.right() - new_w - ctx.s(8.0);
        let mut close_tab_idx: Option<usize> = None;
        let mut switch_tab_idx: Option<usize> = None;
        let tab_count = state.notepad.notes.len();

        for i in 0..tab_count {
            let title: String = state.notepad.notes[i]
                .text
                .lines()
                .next()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .map(|l| l.chars().take(12).collect())
                .unwrap_or_else(|| format!("Tab {}", i + 1));
            let tw = (ctx.s(36.0) + title.chars().count() as f32 * ctx.s(7.0)).clamp(ctx.s(74.0), ctx.s(132.0));
            if tx + tw > max_tabs_right {
                break;
            }
            let active = i == self.active_tab;
            let tr = Rect::new(tx, inner.y, tw, tab_h);
            let close_r = Rect::new(tr.right() - ctx.s(20.0), tr.y + ctx.s(4.0), ctx.s(18.0), tab_h - ctx.s(8.0));
            let clicked_close = tab_count > 1 && draw_button(ctx, close_r, "", Some("close"), false);
            if clicked_close {
                close_tab_idx = Some(i);
            } else if draw_chip(ctx, tr, &title, active) {
                switch_tab_idx = Some(i);
            }
            tx += tw + ctx.s(6.0);
        }
        if let Some(si) = switch_tab_idx {
            self.active_tab = si;
            self.synced_id.clear();
            self.ensure_tab_synced(state);
        }

        if draw_button(
            ctx,
            Rect::new(inner.right() - new_w, inner.y, new_w, tab_h),
            "Tab",
            Some("add"),
            false,
        ) {
            let now = now_ms();
            state.notepad.notes.push(StickyNote {
                id: format!("sp-{now}"),
                text: String::new(),
                time: now,
            });
            self.active_tab = state.notepad.notes.len() - 1;
            self.synced_id.clear();
            self.ensure_tab_synced(state);
            state.actions.push(ShellAction::SaveNotepad);
        }

        if let Some(ci) = close_tab_idx {
            state.notepad.notes.remove(ci);
            self.synced_id.clear();
            self.ensure_tab_synced(state);
            state.actions.push(ShellAction::SaveNotepad);
        }

        // Multiline editor area
        let footer_h = ctx.s(34.0);
        let ed_r = Rect::new(
            inner.x,
            inner.y + tab_h + ctx.s(8.0),
            inner.w,
            (inner.h - tab_h - footer_h - ctx.s(16.0)).max(120.0),
        );
        draw_control_card(ctx, ed_r, 0, ctx.active_focus.as_deref() == Some("notepad_editor"));
        let ed_in = ed_r.inset(ctx.s(12.0), ctx.s(10.0));

        if ctx.input.clicked(ed_r) {
            *ctx.active_focus = Some("notepad_editor".into());
        }
        let focused = ctx.active_focus.as_deref() == Some("notepad_editor");
        if focused && self.editor.handle_input(ctx.input) {
            if let Some(note) = state.notepad.notes.get_mut(self.active_tab) {
                note.text = self.editor.text.clone();
                note.time = now_ms();
                state.actions.push(ShellAction::SaveNotepad);
            }
        }

        self.editor.scroll.update(ed_in, ctx.input);
        let fam_mono = ctx.font_mono().to_string();
        let line_h = ctx.s(20.0);
        let lines: Vec<&str> = self.editor.text.split('\n').collect();

        // Find cursor line & col
        let safe_cur = self.editor.cursor.min(self.editor.text.len());
        let before_cur = &self.editor.text[..safe_cur];
        let cur_line_idx = before_cur.matches('\n').count();
        let cur_line_start = before_cur.rfind('\n').map(|p| p + 1).unwrap_or(0);
        let cur_prefix = &before_cur[cur_line_start..];

        {
            let _clip = ClipGuard::push(ctx.draw, ed_in);
            if self.editor.text.is_empty() {
                draw_label(
                    ctx,
                    "Click here and start typing notes...",
                    Rect::new(ed_in.x, ed_in.y, ed_in.w, line_h),
                    ctx.s(13.0),
                    FontWeight::Regular,
                    TextAlign::CenterLeft,
                    muted,
                );
            }
            for (li, line) in lines.iter().enumerate() {
                let ly = ed_in.y + li as f32 * line_h - self.editor.scroll.offset;
                if ly + line_h < ed_in.y || ly > ed_in.bottom() {
                    continue;
                }
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    line,
                    Rect::new(ed_in.x, ly, ed_in.w - ctx.s(8.0), line_h),
                    &fam_mono,
                    ctx.s(13.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                if focused && li == cur_line_idx && ((ctx.input.now_secs * 2.0) as i64 % 2 == 0) {
                    let m = ctx
                        .draw
                        .measure_text(
                            ctx.fonts,
                            cur_prefix,
                            &fam_mono,
                            ctx.s(13.0),
                            FontWeight::Regular,
                            false,
                            ed_in.w,
                            line_h,
                            TextWrap::NoWrap,
                        )
                        .unwrap_or_default();
                    let cx = (ed_in.x + m.width_including_trailing_whitespace).min(ed_in.right() - 2.0);
                    ctx.draw.draw_line(
                        Point::new(cx, ly + ctx.s(2.0)),
                        Point::new(cx, ly + line_h - ctx.s(2.0)),
                        ctx.accent,
                        1.5,
                    );
                }
            }
        }
        self.editor.scroll.content_height = (lines.len() as f32 * line_h).max(ed_in.h);
        draw_scrollbar(ctx, ed_in, &self.editor.scroll);

        // Footer bar: counts + Copy / Clear / Save
        let fy = inner.bottom() - footer_h;
        let stats = format!(
            "Words: {}   ·   Chars: {}   ·   Lines: {}",
            self.editor.word_count(),
            self.editor.char_count(),
            self.editor.line_count()
        );
        draw_label(
            ctx,
            &stats,
            Rect::new(inner.x, fy, inner.w - ctx.s(220.0), footer_h),
            ctx.s(11.5),
            FontWeight::Medium,
            TextAlign::CenterLeft,
            muted,
        );
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(210.0), fy + ctx.s(2.0), ctx.s(66.0), footer_h - ctx.s(4.0)),
            "Copy",
            Some("content_copy"),
            false,
        ) {
            state.actions.push(ShellAction::CopyText(self.editor.text.clone()));
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(138.0), fy + ctx.s(2.0), ctx.s(66.0), footer_h - ctx.s(4.0)),
            "Clear",
            Some("delete"),
            false,
        ) {
            self.editor.set_text("");
            if let Some(note) = state.notepad.notes.get_mut(self.active_tab) {
                note.text.clear();
                note.time = now_ms();
                state.actions.push(ShellAction::SaveNotepad);
            }
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(66.0), fy + ctx.s(2.0), ctx.s(66.0), footer_h - ctx.s(4.0)),
            "Save",
            Some("check"),
            false,
        ) {
            state.actions.push(ShellAction::SaveNotepad);
        }
    }
}

// ============================================================================
// 5. ClipboardView (History + 15.5k Viewport-Culled Emoji + Kaomoji)
// ============================================================================

/// Pure helper computing `[first_row, end_row_exclusive)` for fast O(visible) emoji paging.
pub fn visible_grid_row_range(
    scroll_offset: f32,
    viewport_h: f32,
    row_height: f32,
    total_rows: usize,
) -> (usize, usize) {
    if total_rows == 0 || row_height <= 0.1 {
        return (0, 0);
    }
    let first = ((scroll_offset.max(0.0) / row_height).floor() as usize).min(total_rows);
    let end = (((scroll_offset.max(0.0) + viewport_h.max(0.0)) / row_height).ceil() as usize + 1)
        .min(total_rows);
    (first, end.max(first))
}

pub struct ClipboardView {
    pub tab: usize, // 0 = History, 1 = Emoji, 2 = Kaomoji
    pub search_input: TextInputState,
    pub pinned_ids: HashSet<u64>,
    pub scroll: ScrollState,
    pub selected_emoji_group: String,
    pub selected_kao_group: String,
    pub hovered_hint: String,
    filtered_emoji_indices: Vec<usize>,
    last_emoji_query: String,
    last_emoji_group: String,
    last_emoji_total: usize,
}

impl Default for ClipboardView {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardView {
    pub fn new() -> Self {
        Self {
            tab: 0,
            search_input: TextInputState::with_placeholder("Search clipboard, emoji, kaomoji..."),
            pinned_ids: HashSet::new(),
            scroll: ScrollState::default(),
            selected_emoji_group: "All".into(),
            selected_kao_group: "All".into(),
            hovered_hint: String::new(),
            filtered_emoji_indices: Vec::new(),
            last_emoji_query: "\u{0}".into(),
            last_emoji_group: "\u{0}".into(),
            last_emoji_total: usize::MAX,
        }
    }

    fn refresh_emoji_cache(&mut self, state: &ShellState) {
        let q = self.search_input.text.trim().to_ascii_lowercase();
        if q == self.last_emoji_query
            && self.selected_emoji_group == self.last_emoji_group
            && state.emojis.len() == self.last_emoji_total
        {
            return;
        }
        self.last_emoji_query = q.clone();
        self.last_emoji_group = self.selected_emoji_group.clone();
        self.last_emoji_total = state.emojis.len();
        self.filtered_emoji_indices.clear();

        let filter_group = self.selected_emoji_group != "All";
        for (i, e) in state.emojis.iter().enumerate() {
            if filter_group && e.group != self.selected_emoji_group {
                continue;
            }
            if !q.is_empty()
                && !e.name.to_ascii_lowercase().contains(&q)
                && !e.group.to_ascii_lowercase().contains(&q)
                && e.glyph != q
            {
                continue;
            }
            self.filtered_emoji_indices.push(i);
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::Clipboard) {
            return;
        }
        state.ensure_clipboard_catalogs();
        let rect = anchor_panel(state, ctx.s(440.0), ctx.s(640.0), PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "Clipboard & Symbols", Some(PanelId::Clipboard), state);

        let tab_r = Rect::new(inner.x, inner.y, inner.w, ctx.s(32.0));
        if let Some(t) = draw_tab_bar(
            ctx,
            tab_r,
            &[("History", "content_paste"), ("Emoji", "palette"), ("Kaomoji", "edit")],
            self.tab,
        ) {
            self.tab = t;
            self.scroll.offset = 0.0;
            self.scroll.target = 0.0;
        }

        let search_y = tab_r.bottom() + ctx.s(8.0);
        let search_h = ctx.s(32.0);
        draw_text_field(
            ctx,
            Rect::new(inner.x, search_y, inner.w, search_h),
            &mut self.search_input,
            "clip_search",
        );

        let body = Rect::new(
            inner.x,
            search_y + search_h + ctx.s(8.0),
            inner.w,
            (inner.bottom() - (search_y + search_h + ctx.s(8.0))).max(80.0),
        );

        match self.tab {
            0 => self.render_history(ctx, state, body),
            1 => self.render_emojis(ctx, state, body),
            _ => self.render_kaomoji(ctx, state, body),
        }
    }

    fn render_history(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let top_h = ctx.s(28.0);
        draw_label(
            ctx,
            &format!("{} items", state.clipboard_history.len()),
            Rect::new(area.x, area.y, area.w - ctx.s(86.0), top_h),
            ctx.s(11.5),
            FontWeight::Medium,
            TextAlign::CenterLeft,
            muted,
        );
        if draw_button(
            ctx,
            Rect::new(area.right() - ctx.s(82.0), area.y, ctx.s(82.0), top_h),
            "Clear",
            Some("delete"),
            false,
        ) {
            let pins = &self.pinned_ids;
            state.clipboard_history.retain(|item| pins.contains(&item.id));
        }

        let vp = Rect::new(area.x, area.y + top_h + ctx.s(6.0), area.w, (area.h - top_h - ctx.s(6.0)).max(40.0));
        self.scroll.update(vp, ctx.input);

        let q = self.search_input.text.trim().to_ascii_lowercase();
        let mut indices: Vec<usize> = state
            .clipboard_history
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                if q.is_empty() {
                    return true;
                }
                item.text
                    .as_deref()
                    .map(|t| t.to_ascii_lowercase().contains(&q))
                    .unwrap_or_else(|| "image".contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        indices.sort_by_key(|&i| !self.pinned_ids.contains(&state.clipboard_history[i].id));

        let card_h = ctx.s(70.0);
        let gap = ctx.s(8.0);
        let mut copy_text_item: Option<String> = None;
        let mut copy_img_item: Option<(u32, u32, Vec<u8>)> = None;
        let mut toggle_pin: Option<u64> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if indices.is_empty() {
                draw_label(
                    ctx,
                    "Clipboard history is empty.",
                    vp,
                    ctx.s(12.5),
                    FontWeight::Regular,
                    TextAlign::Center,
                    muted,
                );
            } else {
                for (vis_i, &idx) in indices.iter().enumerate() {
                    let cy = vp.y + vis_i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let item: &ClipboardHistoryItem = &state.clipboard_history[idx];
                    let pinned = self.pinned_ids.contains(&item.id);
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, vis_i, pinned);

                    let pin_r = Rect::new(cr.right() - ctx.s(34.0), cr.y + ctx.s(8.0), ctx.s(26.0), ctx.s(26.0));
                    let pin_clicked = draw_button(ctx, pin_r, if pinned { "★" } else { "☆" }, None, pinned);
                    if pin_clicked {
                        toggle_pin = Some(item.id);
                    }

                    if let (Some(bgra), true) = (item.bgra.as_ref(), item.width > 0 && item.height > 0) {
                        let thumb_r = Rect::new(cr.x + ctx.s(8.0), cr.y + ctx.s(8.0), ctx.s(84.0), card_h - ctx.s(16.0));
                        let key = format!("clip_img_{}", item.id);
                        if let Some(bmp) = get_or_upload_bgra(ctx.bitmaps, ctx.gpu, &key, item.width, item.height, bgra) {
                            ctx.draw.draw_bitmap(&bmp.bitmap, thumb_r, None, 1.0);
                        }
                        draw_label(
                            ctx,
                            &format!("Image {}×{}", item.width, item.height),
                            Rect::new(thumb_r.right() + ctx.s(10.0), cr.y + ctx.s(10.0), cr.w - ctx.s(140.0), ctx.s(22.0)),
                            ctx.s(12.5),
                            FontWeight::Medium,
                            TextAlign::CenterLeft,
                            ink,
                        );
                        draw_label(
                            ctx,
                            &format_rel_time(item.timestamp),
                            Rect::new(thumb_r.right() + ctx.s(10.0), cr.y + ctx.s(34.0), cr.w - ctx.s(140.0), ctx.s(18.0)),
                            ctx.s(10.5),
                            FontWeight::Regular,
                            TextAlign::CenterLeft,
                            muted,
                        );
                        if !pin_clicked && ctx.input.clicked(cr) {
                            copy_img_item = Some((item.width, item.height, bgra.clone()));
                        }
                    } else if let Some(ref txt) = item.text {
                        let preview: String = txt.split_whitespace().collect::<Vec<_>>().join(" ");
                        let clip_preview: String = preview.chars().take(120).collect();
                        draw_wrapped(
                            ctx,
                            &clip_preview,
                            Rect::new(cr.x + ctx.s(10.0), cr.y + ctx.s(8.0), cr.w - ctx.s(50.0), ctx.s(38.0)),
                            ctx.s(12.0),
                            FontWeight::Regular,
                            TextAlign::TopLeft,
                            ink,
                        );
                        draw_label(
                            ctx,
                            &format!("{} chars  ·  {}", txt.chars().count(), format_rel_time(item.timestamp)),
                            Rect::new(cr.x + ctx.s(10.0), cr.bottom() - ctx.s(20.0), cr.w - ctx.s(50.0), ctx.s(16.0)),
                            ctx.s(10.0),
                            FontWeight::Regular,
                            TextAlign::CenterLeft,
                            muted,
                        );
                        if !pin_clicked && ctx.input.clicked(cr) {
                            copy_text_item = Some(txt.clone());
                        }
                    }
                }
            }
        }
        self.scroll.content_height = (indices.len() as f32 * (card_h + gap)).max(vp.h);
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(id) = toggle_pin {
            if !self.pinned_ids.remove(&id) {
                self.pinned_ids.insert(id);
            }
        }
        if let Some(txt) = copy_text_item {
            state.actions.push(ShellAction::CopyText(txt));
        }
        if let Some((w, h, bgra)) = copy_img_item {
            let _ = qs_sys::clipboard::write_image_bgra(w, h, &bgra);
            state.actions.push(ShellAction::Notify {
                title: "Clipboard".into(),
                body: format!("Copied {w}×{h} image to clipboard"),
                critical: false,
            });
        }
    }

    fn render_emojis(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        self.refresh_emoji_cache(state);
        let muted = panel_muted(ctx);

        // Quick group filter chips
        let groups = ["All", "Smileys & Emotion", "People & Body", "Animals & Nature", "Food & Drink", "Objects", "Symbols"];
        let mut gx = area.x;
        let mut gy = area.y;
        let chip_h = ctx.s(24.0);
        for grp in groups {
            let short = grp.split(" & ").next().unwrap_or(grp);
            let cw = (ctx.s(18.0) + short.len() as f32 * ctx.s(6.8)).clamp(ctx.s(42.0), ctx.s(110.0));
            if gx + cw > area.right() {
                gx = area.x;
                gy += chip_h + ctx.s(4.0);
            }
            if draw_chip(ctx, Rect::new(gx, gy, cw, chip_h), short, self.selected_emoji_group == grp) {
                self.selected_emoji_group = grp.to_string();
                self.scroll.offset = 0.0;
                self.scroll.target = 0.0;
            }
            gx += cw + ctx.s(4.0);
        }
        gy += chip_h + ctx.s(6.0);

        let footer_h = ctx.s(22.0);
        let vp = Rect::new(area.x, gy, area.w, (area.bottom() - gy - footer_h - ctx.s(4.0)).max(60.0));
        self.scroll.update(vp, ctx.input);

        let cols = 7usize;
        let gap = ctx.s(4.0);
        let cell_sz = ((vp.w - ctx.s(10.0) - gap * (cols as f32 - 1.0)) / cols as f32).max(ctx.s(32.0));
        let row_h = cell_sz + gap;
        let total = self.filtered_emoji_indices.len();
        let total_rows = total.div_ceil(cols);
        self.scroll.content_height = (total_rows as f32 * row_h).max(vp.h);

        let (first_row, end_row) = visible_grid_row_range(self.scroll.offset, vp.h, row_h, total_rows);
        self.hovered_hint = format!("{total} emojis");

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if total == 0 {
                draw_label(ctx, "No matching emojis.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
            } else {
                for row in first_row..end_row {
                    let y = vp.y + row as f32 * row_h - self.scroll.offset;
                    for col in 0..cols {
                        let pos = row * cols + col;
                        if pos >= total {
                            break;
                        }
                        let entry = &state.emojis[self.filtered_emoji_indices[pos]];
                        let cr = Rect::new(vp.x + col as f32 * (cell_sz + gap), y, cell_sz, cell_sz);
                        let hov = ctx.input.hovered(cr);
                        if hov {
                            ctx.draw.fill_rounded_rect(cr, ctx.s(8.0), ctx.s(8.0), ctx.accent.with_alpha(0.22));
                            self.hovered_hint = format!("{} {}  ({})", entry.glyph, entry.name, entry.group);
                        }
                        let _ = ctx.draw.draw_text(
                            ctx.fonts,
                            &entry.glyph,
                            cr,
                            "Segoe UI Emoji",
                            ctx.s(22.0),
                            FontWeight::Regular,
                            false,
                            TextAlign::Center,
                            TextWrap::NoWrap,
                            panel_ink(ctx),
                        );
                        if ctx.input.clicked(cr) {
                            state.actions.push(ShellAction::CopyText(entry.glyph.clone()));
                        }
                    }
                }
            }
        }
        draw_scrollbar(ctx, vp, &self.scroll);
        draw_label(
            ctx,
            &self.hovered_hint,
            Rect::new(area.x, area.bottom() - footer_h, area.w, footer_h),
            ctx.s(11.0),
            FontWeight::Regular,
            TextAlign::CenterLeft,
            muted,
        );
    }

    fn render_kaomoji(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Group chips
        let mut gx = area.x;
        let mut gy = area.y;
        let chip_h = ctx.s(24.0);
        if draw_chip(ctx, Rect::new(gx, gy, ctx.s(42.0), chip_h), "All", self.selected_kao_group == "All") {
            self.selected_kao_group = "All".into();
        }
        gx += ctx.s(46.0);
        for grp in &state.kaomoji {
            let cw = (ctx.s(18.0) + grp.name.len() as f32 * ctx.s(6.8)).clamp(ctx.s(48.0), ctx.s(120.0));
            if gx + cw > area.right() {
                gx = area.x;
                gy += chip_h + ctx.s(4.0);
            }
            if draw_chip(ctx, Rect::new(gx, gy, cw, chip_h), &grp.name, self.selected_kao_group == grp.name) {
                self.selected_kao_group = grp.name.clone();
                self.scroll.offset = 0.0;
                self.scroll.target = 0.0;
            }
            gx += cw + ctx.s(4.0);
        }
        gy += chip_h + ctx.s(8.0);

        let q = self.search_input.text.trim().to_ascii_lowercase();
        let mut entries: Vec<(&str, &str)> = Vec::new();
        for grp in &state.kaomoji {
            if self.selected_kao_group != "All" && grp.name != self.selected_kao_group {
                continue;
            }
            for cat in &grp.categories {
                for emo in &cat.emoticons {
                    if q.is_empty()
                        || emo.to_ascii_lowercase().contains(&q)
                        || cat.name.to_ascii_lowercase().contains(&q)
                        || grp.name.to_ascii_lowercase().contains(&q)
                    {
                        entries.push((emo.as_str(), cat.name.as_str()));
                    }
                }
            }
        }

        let vp = Rect::new(area.x, gy, area.w, (area.bottom() - gy).max(60.0));
        self.scroll.update(vp, ctx.input);

        let cols = 3usize;
        let gap = ctx.s(6.0);
        let cell_w = ((vp.w - ctx.s(10.0) - gap * (cols as f32 - 1.0)) / cols as f32).max(ctx.s(80.0));
        let cell_h = ctx.s(40.0);
        let row_h = cell_h + gap;
        let total_rows = entries.len().div_ceil(cols);
        self.scroll.content_height = (total_rows as f32 * row_h).max(vp.h);

        let (first_row, end_row) = visible_grid_row_range(self.scroll.offset, vp.h, row_h, total_rows);
        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if entries.is_empty() {
                draw_label(ctx, "No matching kaomoji.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
            } else {
                for row in first_row..end_row {
                    let y = vp.y + row as f32 * row_h - self.scroll.offset;
                    for col in 0..cols {
                        let pos = row * cols + col;
                        if pos >= entries.len() {
                            break;
                        }
                        let (kao, _cat) = entries[pos];
                        let cr = Rect::new(vp.x + col as f32 * (cell_w + gap), y, cell_w, cell_h);
                        draw_control_card(ctx, cr, pos, ctx.input.hovered(cr));
                        draw_label(ctx, kao, cr, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, ink);
                        if ctx.input.clicked(cr) {
                            state.actions.push(ShellAction::CopyText(kao.to_string()));
                        }
                    }
                }
            }
        }
        draw_scrollbar(ctx, vp, &self.scroll);
    }
}

// ============================================================================
// 6. ScreenshotEditorView (11 Annotation Tools + Undo/Redo + Crop + PNG/Copy)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationTool {
    Select,
    Freehand,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Blur,
    Highlight,
    Text,
    StepNumber,
    Crop,
}

impl AnnotationTool {
    pub const ALL: [Self; 11] = [
        Self::Select,
        Self::Freehand,
        Self::Line,
        Self::Arrow,
        Self::Rect,
        Self::Ellipse,
        Self::Blur,
        Self::Highlight,
        Self::Text,
        Self::StepNumber,
        Self::Crop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Freehand => "Pen",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
            Self::Rect => "Rect",
            Self::Ellipse => "Ellipse",
            Self::Blur => "Blur",
            Self::Highlight => "Mark",
            Self::Text => "Text",
            Self::StepNumber => "Step",
            Self::Crop => "Crop",
        }
    }
}

#[derive(Debug, Clone)]
pub enum MarkShape {
    Freehand(Vec<Point>),
    Line(Point, Point),
    Arrow(Point, Point),
    Rect(Rect),
    Ellipse(Rect),
    Blur(Rect),
    Highlight(Vec<Point>),
    Text { pos: Point, text: String },
    StepNumber { pos: Point, num: u32 },
}

#[derive(Debug, Clone)]
pub struct Annotation {
    pub id: u64,
    pub shape: MarkShape,
    pub color: Rgba,
    pub stroke_width: f32,
    pub filled: bool,
}

#[derive(Debug, Clone)]
struct EditorSnapshot {
    annotations: Vec<Annotation>,
    crop: Option<Rect>,
    next_step: u32,
}

pub struct ScreenshotEditorView {
    pub tool: AnnotationTool,
    pub color: Rgba,
    pub stroke_width: f32,
    pub filled: bool,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub annotations: Vec<Annotation>,
    pub selected_id: Option<u64>,
    pub crop_rect: Option<Rect>,
    pub next_step: u32,
    pub text_input: TextInputState,
    pending_text_pos: Option<Point>,
    undo_stack: Vec<EditorSnapshot>,
    redo_stack: Vec<EditorSnapshot>,
    active_draft: Option<Annotation>,
    dragging_move_last: Option<Point>,
    panning_last: Option<Point>,
    loaded_path: Option<PathBuf>,
    img_w: u32,
    img_h: u32,
    source_pbgra: Option<Vec<u8>>,
    next_mark_id: u64,
    status_msg: String,
}

impl Default for ScreenshotEditorView {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenshotEditorView {
    pub fn new() -> Self {
        Self {
            tool: AnnotationTool::Arrow,
            color: Rgba::from_rgb_u8(0xff, 0x3b, 0x30),
            stroke_width: 4.0,
            filled: false,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            annotations: Vec::new(),
            selected_id: None,
            crop_rect: None,
            next_step: 1,
            text_input: TextInputState::with_placeholder("Type annotation text + Enter..."),
            pending_text_pos: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            active_draft: None,
            dragging_move_last: None,
            panning_last: None,
            loaded_path: None,
            img_w: 0,
            img_h: 0,
            source_pbgra: None,
            next_mark_id: 1,
            status_msg: String::new(),
        }
    }

    pub fn push_undo(&mut self) {
        self.undo_stack.push(EditorSnapshot {
            annotations: self.annotations.clone(),
            crop: self.crop_rect,
            next_step: self.next_step,
        });
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(EditorSnapshot {
            annotations: self.annotations.clone(),
            crop: self.crop_rect,
            next_step: self.next_step,
        });
        self.annotations = prev.annotations;
        self.crop_rect = prev.crop;
        self.next_step = prev.next_step;
        self.selected_id = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(EditorSnapshot {
            annotations: self.annotations.clone(),
            crop: self.crop_rect,
            next_step: self.next_step,
        });
        self.annotations = next.annotations;
        self.crop_rect = next.crop;
        self.next_step = next.next_step;
        self.selected_id = None;
        true
    }

    pub fn add_annotation(&mut self, mut ann: Annotation) -> u64 {
        self.push_undo();
        let id = self.next_mark_id;
        self.next_mark_id += 1;
        ann.id = id;
        self.annotations.push(ann);
        id
    }

    fn ensure_loaded(&mut self, ctx: &mut UiCtx<'_>, state: &ShellState) {
        let Some(ref path) = state.active_screenshot_path else {
            return;
        };
        if self.loaded_path.as_ref() == Some(path) && self.img_w > 0 {
            return;
        }
        self.loaded_path = Some(path.clone());
        self.annotations.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.crop_rect = None;
        self.next_step = 1;
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.status_msg.clear();

        if let Ok(dec) = ctx.gpu.decode_wic_file_pbgra(path) {
            self.img_w = dec.width;
            self.img_h = dec.height;
            self.source_pbgra = Some(dec.pixels);
        } else {
            self.img_w = 0;
            self.img_h = 0;
            self.source_pbgra = None;
        }
        let _ = ctx.bitmaps.get_or_load_file(ctx.gpu, path);
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::ScreenshotEditor) {
            return;
        }
        self.ensure_loaded(ctx, state);

        // Keyboard shortcuts
        if ctx.active_focus.as_deref() != Some("shot_text_input") {
            if ctx.input.ctrl && ctx.input.key_pressed(b'Z' as u16) {
                if ctx.input.shift {
                    self.redo();
                } else {
                    self.undo();
                }
            } else if ctx.input.ctrl && ctx.input.key_pressed(b'Y' as u16) {
                self.redo();
            } else if ctx.input.key_pressed(0x2E) {
                if let Some(sid) = self.selected_id.take() {
                    self.push_undo();
                    self.annotations.retain(|a| a.id != sid);
                }
            }
        }

        let rect = anchor_panel(
            state,
            (state.screen_w - ctx.s(40.0)).min(ctx.s(1120.0)),
            (state.screen_h - ctx.s(40.0)).min(ctx.s(700.0)),
            PanelCorner::Center,
        );
        let inner = draw_panel_shell(ctx, rect, "Screenshot Editor", Some(PanelId::ScreenshotEditor), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Top action bar
        let top_h = ctx.s(32.0);
        let mut bx = inner.x;
        let btn_h = top_h;
        if draw_button(ctx, Rect::new(bx, inner.y, ctx.s(92.0), btn_h), "Capture", Some("screenshot"), false) {
            state.actions.push(ShellAction::TakeScreenshotRegion);
        }
        bx += ctx.s(98.0);
        if draw_button(ctx, Rect::new(bx, inner.y, ctx.s(64.0), btn_h), "Undo", None, false) {
            self.undo();
        }
        bx += ctx.s(70.0);
        if draw_button(ctx, Rect::new(bx, inner.y, ctx.s(64.0), btn_h), "Redo", None, false) {
            self.redo();
        }
        bx += ctx.s(70.0);
        if draw_button(ctx, Rect::new(bx, inner.y, ctx.s(54.0), btn_h), "100%", None, false) {
            self.zoom = 1.0;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
        }
        bx += ctx.s(62.0);
        if !self.status_msg.is_empty() {
            draw_label(
                ctx,
                &self.status_msg,
                Rect::new(bx, inner.y, (inner.right() - ctx.s(196.0) - bx).max(60.0), btn_h),
                ctx.s(11.5),
                FontWeight::Medium,
                TextAlign::CenterLeft,
                ctx.accent,
            );
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(186.0), inner.y, ctx.s(88.0), btn_h),
            "Copy",
            Some("content_copy"),
            false,
        ) {
            if let Some((w, h, bgra)) = self.rasterize_output() {
                if qs_sys::clipboard::write_image_bgra(w, h, &bgra).is_ok() {
                    self.status_msg = format!("Copied {w}×{h} to clipboard");
                }
            }
        }
        if draw_button(
            ctx,
            Rect::new(inner.right() - ctx.s(92.0), inner.y, ctx.s(92.0), btn_h),
            "Save PNG",
            Some("download"),
            false,
        ) {
            if let Some((w, h, bgra)) = self.rasterize_output() {
                let rgba = pbgra_to_rgba(&bgra);
                let png = encode_rgba_png(w, h, &rgba);
                let out = state.paths.screenshots_dir.join(format!(
                    "edited_{:04}{:02}{:02}_{:02}{:02}{:02}.png",
                    state.now_local.year,
                    state.now_local.month,
                    state.now_local.day,
                    state.now_local.hour,
                    state.now_local.minute,
                    state.now_local.second
                ));
                if std::fs::write(&out, &png).is_ok() {
                    self.status_msg = format!("Saved {}", out.file_name().and_then(|s| s.to_str()).unwrap_or("PNG"));
                    state.actions.push(ShellAction::Notify {
                        title: "Screenshot Saved".into(),
                        body: out.to_string_lossy().into_owned(),
                        critical: false,
                    });
                }
            }
        }

        // Bottom toolbar: 11 tools + swatches + width + fill
        let bot_h = ctx.s(74.0);
        let canvas_r = Rect::new(
            inner.x,
            inner.y + top_h + ctx.s(8.0),
            inner.w,
            (inner.h - top_h - bot_h - ctx.s(18.0)).max(160.0),
        );
        self.render_canvas(ctx, state, canvas_r);

        // Text prompt bar if pending
        let tb_y = canvas_r.bottom() + ctx.s(8.0);
        if let Some(pos) = self.pending_text_pos {
            let ok_w = ctx.s(64.0);
            let sub = draw_text_field(
                ctx,
                Rect::new(inner.x, tb_y, inner.w - ok_w - ctx.s(6.0), ctx.s(30.0)),
                &mut self.text_input,
                "shot_text_input",
            );
            let clk = draw_button(
                ctx,
                Rect::new(inner.right() - ok_w, tb_y, ok_w, ctx.s(30.0)),
                "Place",
                Some("check"),
                false,
            );
            if (sub || clk) && !self.text_input.text.trim().is_empty() {
                let txt = self.text_input.text.trim().to_string();
                self.add_annotation(Annotation {
                    id: 0,
                    shape: MarkShape::Text { pos, text: txt },
                    color: self.color,
                    stroke_width: self.stroke_width,
                    filled: self.filled,
                });
                self.text_input.clear();
                self.pending_text_pos = None;
            }
            return;
        }

        // Row 1 of bottom toolbar: 11 tools
        let tool_gap = ctx.s(4.0);
        let tool_w = ((inner.w - tool_gap * 10.0) / 11.0).max(ctx.s(46.0));
        let tool_h = ctx.s(30.0);
        for (i, &tl) in AnnotationTool::ALL.iter().enumerate() {
            let tr = Rect::new(inner.x + i as f32 * (tool_w + tool_gap), tb_y, tool_w, tool_h);
            if draw_chip(ctx, tr, tl.label(), self.tool == tl) {
                self.tool = tl;
            }
        }

        // Row 2: Color swatches + Stroke width + Fill + Reset Crop
        let row2_y = tb_y + tool_h + ctx.s(8.0);
        let swatches = [
            Rgba::from_rgb_u8(0xff, 0x3b, 0x30),
            Rgba::from_rgb_u8(0xff, 0x95, 0x00),
            Rgba::from_rgb_u8(0xff, 0xcc, 0x00),
            Rgba::from_rgb_u8(0x34, 0xc7, 0x59),
            Rgba::from_rgb_u8(0x0a, 0x84, 0xff),
            Rgba::from_rgb_u8(0xbf, 0x5a, 0xf2),
            Rgba::from_rgb_u8(0xff, 0xff, 0xff),
            Rgba::from_rgb_u8(0x18, 0x18, 0x1b),
        ];
        let mut sx = inner.x;
        let sw_sz = ctx.s(24.0);
        for c in swatches {
            let sr = Rect::new(sx, row2_y + ctx.s(3.0), sw_sz, sw_sz);
            ctx.draw.draw_circle(sr.center(), sw_sz * 0.44, c);
            let active = (c.r - self.color.r).abs() < 0.02
                && (c.g - self.color.g).abs() < 0.02
                && (c.b - self.color.b).abs() < 0.02;
            if active {
                ctx.draw.stroke_circle(sr.center(), sw_sz * 0.5, ink, 2.0);
            }
            if ctx.input.clicked(sr) {
                self.color = c;
            }
            sx += sw_sz + ctx.s(6.0);
        }

        sx += ctx.s(12.0);
        for (lbl, w) in [("S", 2.0f32), ("M", 4.0), ("L", 8.0)] {
            let wr = Rect::new(sx, row2_y, ctx.s(34.0), ctx.s(28.0));
            if draw_chip(ctx, wr, lbl, (self.stroke_width - w).abs() < 0.5) {
                self.stroke_width = w;
            }
            sx += ctx.s(38.0);
        }
        if draw_chip(ctx, Rect::new(sx + ctx.s(6.0), row2_y, ctx.s(54.0), ctx.s(28.0)), "Fill", self.filled) {
            self.filled = !self.filled;
        }
        if self.crop_rect.is_some()
            && draw_button(
                ctx,
                Rect::new(inner.right() - ctx.s(96.0), row2_y, ctx.s(96.0), ctx.s(28.0)),
                "Clear Crop",
                None,
                false,
            )
        {
            self.push_undo();
            self.crop_rect = None;
        }
        let _ = muted;
    }

    fn render_canvas(&mut self, ctx: &mut UiCtx<'_>, state: &ShellState, canvas_r: Rect) {
        draw_control_card(ctx, canvas_r, 0, false);
        let _clip = ClipGuard::push(ctx.draw, canvas_r);

        if self.img_w == 0 || self.img_h == 0 {
            draw_label(
                ctx,
                "No screenshot loaded. Click Capture above.",
                canvas_r,
                ctx.s(13.5),
                FontWeight::Medium,
                TextAlign::Center,
                panel_muted(ctx),
            );
            return;
        }

        // Zoom & Pan
        if ctx.input.hovered(canvas_r) && ctx.input.wheel_delta.abs() > 0.001 {
            let factor = if ctx.input.wheel_delta > 0.0 { 1.12 } else { 0.89 };
            self.zoom = (self.zoom * factor).clamp(0.25, 4.0);
        }
        if ctx.input.middle_pressed && ctx.input.hovered(canvas_r) {
            self.panning_last = Some(ctx.input.mouse_pos());
        }
        if let Some(prev) = self.panning_last {
            if ctx.input.left_down || ctx.input.middle_pressed {
                self.pan_x += ctx.input.mouse_x - prev.x;
                self.pan_y += ctx.input.mouse_y - prev.y;
                self.panning_last = Some(ctx.input.mouse_pos());
            } else {
                self.panning_last = None;
            }
        }

        let iw = self.img_w as f32;
        let ih = self.img_h as f32;
        let base_scale = ((canvas_r.w - ctx.s(20.0)) / iw).min((canvas_r.h - ctx.s(20.0)) / ih).max(0.05);
        let scale = base_scale * self.zoom;
        let dst_w = iw * scale;
        let dst_h = ih * scale;
        let dst_r = Rect::new(
            canvas_r.center().x - dst_w * 0.5 + self.pan_x,
            canvas_r.center().y - dst_h * 0.5 + self.pan_y,
            dst_w,
            dst_h,
        );

        if let Some(path) = state.active_screenshot_path.as_ref().and_then(|p| {
            let key = p.to_string_lossy();
            ctx.bitmaps.get(&key).cloned()
        }) {
            ctx.draw.draw_bitmap(&path.bitmap, dst_r, None, 1.0);
        }

        let to_img = |p: Point| -> Point {
            Point::new(((p.x - dst_r.x) / scale).clamp(0.0, iw), ((p.y - dst_r.y) / scale).clamp(0.0, ih))
        };
        let to_scr = |p: Point| -> Point { Point::new(dst_r.x + p.x * scale, dst_r.y + p.y * scale) };
        let rect_to_scr = |r: Rect| -> Rect {
            Rect::new(dst_r.x + r.x * scale, dst_r.y + r.y * scale, r.w * scale, r.h * scale)
        };

        // Mouse interactions for drawing / selecting / moving / cropping
        if ctx.input.clicked(canvas_r) {
            let pt = to_img(ctx.input.mouse_pos());
            match self.tool {
                AnnotationTool::Select => {
                    self.selected_id = self
                        .annotations
                        .iter()
                        .rev()
                        .find(|a| annotation_hit_test(a, pt))
                        .map(|a| a.id);
                    if self.selected_id.is_some() {
                        self.push_undo();
                        self.dragging_move_last = Some(pt);
                    }
                }
                AnnotationTool::StepNumber => {
                    let num = self.next_step;
                    self.next_step += 1;
                    self.add_annotation(Annotation {
                        id: 0,
                        shape: MarkShape::StepNumber { pos: pt, num },
                        color: self.color,
                        stroke_width: self.stroke_width,
                        filled: true,
                    });
                }
                AnnotationTool::Text => {
                    self.pending_text_pos = Some(pt);
                    self.text_input.clear();
                    *ctx.active_focus = Some("shot_text_input".into());
                }
                AnnotationTool::Freehand => {
                    self.active_draft = Some(Annotation {
                        id: 0,
                        shape: MarkShape::Freehand(vec![pt]),
                        color: self.color,
                        stroke_width: self.stroke_width,
                        filled: false,
                    });
                }
                AnnotationTool::Highlight => {
                    self.active_draft = Some(Annotation {
                        id: 0,
                        shape: MarkShape::Highlight(vec![pt]),
                        color: self.color.with_alpha(0.35),
                        stroke_width: self.stroke_width * 3.5,
                        filled: false,
                    });
                }
                AnnotationTool::Line => {
                    self.active_draft = Some(Annotation {
                        id: 0,
                        shape: MarkShape::Line(pt, pt),
                        color: self.color,
                        stroke_width: self.stroke_width,
                        filled: false,
                    });
                }
                AnnotationTool::Arrow => {
                    self.active_draft = Some(Annotation {
                        id: 0,
                        shape: MarkShape::Arrow(pt, pt),
                        color: self.color,
                        stroke_width: self.stroke_width,
                        filled: false,
                    });
                }
                AnnotationTool::Rect | AnnotationTool::Ellipse | AnnotationTool::Blur | AnnotationTool::Crop => {
                    let shape = match self.tool {
                        AnnotationTool::Ellipse => MarkShape::Ellipse(Rect::new(pt.x, pt.y, 1.0, 1.0)),
                        AnnotationTool::Blur => MarkShape::Blur(Rect::new(pt.x, pt.y, 1.0, 1.0)),
                        _ => MarkShape::Rect(Rect::new(pt.x, pt.y, 1.0, 1.0)),
                    };
                    self.active_draft = Some(Annotation {
                        id: 0,
                        shape,
                        color: self.color,
                        stroke_width: self.stroke_width,
                        filled: self.filled,
                    });
                    self.dragging_move_last = Some(pt);
                }
            }
        }

        if ctx.input.left_down {
            let pt = to_img(ctx.input.mouse_pos());
            if self.tool == AnnotationTool::Select {
                if let (Some(sid), Some(prev)) = (self.selected_id, self.dragging_move_last) {
                    let dx = pt.x - prev.x;
                    let dy = pt.y - prev.y;
                    if let Some(a) = self.annotations.iter_mut().find(|a| a.id == sid) {
                        translate_annotation(a, dx, dy);
                    }
                    self.dragging_move_last = Some(pt);
                }
            } else if let Some(ref mut draft) = self.active_draft {
                match &mut draft.shape {
                    MarkShape::Freehand(pts) | MarkShape::Highlight(pts) => {
                        if pts.last().map(|l| (l.x - pt.x).hypot(l.y - pt.y) > 2.0).unwrap_or(true) {
                            pts.push(pt);
                        }
                    }
                    MarkShape::Line(_, p1) | MarkShape::Arrow(_, p1) => *p1 = pt,
                    MarkShape::Rect(r) | MarkShape::Ellipse(r) | MarkShape::Blur(r) => {
                        if let Some(anchor) = self.dragging_move_last {
                            *r = Rect::from_ltrb(
                                anchor.x.min(pt.x),
                                anchor.y.min(pt.y),
                                anchor.x.max(pt.x),
                                anchor.y.max(pt.y),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        if ctx.input.left_released {
            if self.tool == AnnotationTool::Select {
                self.dragging_move_last = None;
            } else if let Some(draft) = self.active_draft.take() {
                self.dragging_move_last = None;
                if self.tool == AnnotationTool::Crop {
                    if let MarkShape::Rect(r) = draft.shape {
                        if r.w >= 8.0 && r.h >= 8.0 {
                            self.push_undo();
                            self.crop_rect = Some(r);
                        }
                    }
                } else {
                    self.add_annotation(draft);
                }
            }
        }

        // Draw all committed + draft annotations
        let mut draw_mark = |ann: &Annotation, selected: bool| {
            let sw = (ann.stroke_width * scale).max(1.2);
            match &ann.shape {
                MarkShape::Freehand(pts) | MarkShape::Highlight(pts) => {
                    let spts: Vec<Point> = pts.iter().map(|&p| to_scr(p)).collect();
                    ctx.draw.stroke_polygon(&spts, ann.color, sw, false);
                }
                MarkShape::Line(a, b) => {
                    ctx.draw.draw_line(to_scr(*a), to_scr(*b), ann.color, sw);
                }
                MarkShape::Arrow(a, b) => {
                    let sa = to_scr(*a);
                    let sb = to_scr(*b);
                    ctx.draw.draw_line(sa, sb, ann.color, sw);
                    let ang = (sb.y - sa.y).atan2(sb.x - sa.x);
                    let head = (sw * 3.5).clamp(8.0, 22.0);
                    let p1 = Point::new(sb.x - head * (ang - 0.45).cos(), sb.y - head * (ang - 0.45).sin());
                    let p2 = Point::new(sb.x - head * (ang + 0.45).cos(), sb.y - head * (ang + 0.45).sin());
                    ctx.draw.fill_polygon(&[sb, p1, p2], ann.color);
                }
                MarkShape::Rect(r) => {
                    let sr = rect_to_scr(*r);
                    if ann.filled {
                        ctx.draw.fill_rect(sr, ann.color.with_alpha(0.32));
                    }
                    ctx.draw.stroke_rect(sr, ann.color, sw);
                }
                MarkShape::Ellipse(r) => {
                    let sr = rect_to_scr(*r);
                    let c = sr.center();
                    let rx = (sr.w * 0.5).max(1.0);
                    let ry = (sr.h * 0.5).max(1.0);
                    ctx.draw.draw_arc(c, rx, ry, 0.0, 360.0, ann.color, sw);
                }
                MarkShape::Blur(r) => {
                    let sr = rect_to_scr(*r);
                    let cell = ctx.s(8.0).max(4.0);
                    let cols = (sr.w / cell).ceil() as usize;
                    let rows = (sr.h / cell).ceil() as usize;
                    for ry in 0..rows {
                        for rx in 0..cols {
                            let checker = ((rx + ry) % 2) == 0;
                            let shade = if checker {
                                Rgba::from_rgba_u8(30, 30, 38, 220)
                            } else {
                                Rgba::from_rgba_u8(65, 65, 78, 220)
                            };
                            ctx.draw.fill_rect(
                                Rect::new(
                                    sr.x + rx as f32 * cell,
                                    sr.y + ry as f32 * cell,
                                    cell.min(sr.right() - (sr.x + rx as f32 * cell)),
                                    cell.min(sr.bottom() - (sr.y + ry as f32 * cell)),
                                ),
                                shade,
                            );
                        }
                    }
                    ctx.draw.stroke_rect(sr, Rgba::WHITE.with_alpha(0.5), 1.0);
                }
                MarkShape::Text { pos, text } => {
                    let sp = to_scr(*pos);
                    let tw = (text.chars().count() as f32 * ctx.s(9.5) + ctx.s(16.0)).max(ctx.s(40.0));
                    let tr = Rect::new(sp.x, sp.y - ctx.s(12.0), tw, ctx.s(24.0));
                    if ann.filled {
                        ctx.draw.fill_rounded_rect(tr, 4.0, 4.0, ann.color);
                    }
                    let fam = ctx.font_ui().to_string();
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        text,
                        tr,
                        &fam,
                        ctx.s(14.0),
                        FontWeight::Bold,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        if ann.filled { Rgba::WHITE } else { ann.color },
                    );
                }
                MarkShape::StepNumber { pos, num } => {
                    let sp = to_scr(*pos);
                    let rad = ctx.s(13.0);
                    ctx.draw.draw_circle(sp, rad, ann.color);
                    ctx.draw.stroke_circle(sp, rad, Rgba::WHITE, 1.5);
                    let fam = ctx.font_ui().to_string();
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &num.to_string(),
                        Rect::new(sp.x - rad, sp.y - rad, rad * 2.0, rad * 2.0),
                        &fam,
                        ctx.s(12.5),
                        FontWeight::Bold,
                        false,
                        TextAlign::Center,
                        TextWrap::NoWrap,
                        Rgba::WHITE,
                    );
                }
            }
            if selected {
                let b = rect_to_scr(annotation_bounds(ann)).inset(-4.0, -4.0);
                ctx.draw.stroke_rect(b, ctx.accent, 1.5);
            }
        };

        for ann in &self.annotations {
            draw_mark(ann, self.selected_id == Some(ann.id));
        }
        if let Some(ref draft) = self.active_draft {
            draw_mark(draft, false);
        }
        if let Some(crop) = self.crop_rect {
            let sr = rect_to_scr(crop);
            ctx.draw.stroke_rect(sr, ctx.accent2, 2.0);
        }
    }

    /// Rasterizes base pixels + pixelate + annotations + crop into top-down BGRA bytes.
    pub fn rasterize_output(&self) -> Option<(u32, u32, Vec<u8>)> {
        let base = self.source_pbgra.as_ref()?;
        if self.img_w == 0 || self.img_h == 0 || base.len() < (self.img_w as usize * self.img_h as usize * 4) {
            return None;
        }
        let mut buf = base[..(self.img_w as usize * self.img_h as usize * 4)].to_vec();
        let w = self.img_w;
        let h = self.img_h;

        for ann in &self.annotations {
            rasterize_annotation(&mut buf, w, h, ann);
        }

        if let Some(crop) = self.crop_rect {
            let x0 = (crop.x.round() as i32).clamp(0, w as i32 - 1) as u32;
            let y0 = (crop.y.round() as i32).clamp(0, h as i32 - 1) as u32;
            let x1 = (crop.right().round() as i32).clamp(x0 as i32 + 1, w as i32) as u32;
            let y1 = (crop.bottom().round() as i32).clamp(y0 as i32 + 1, h as i32) as u32;
            let cw = x1 - x0;
            let ch = y1 - y0;
            let mut cropped = vec![0u8; (cw * ch * 4) as usize];
            for row in 0..ch {
                let src_off = ((y0 + row) * w + x0) as usize * 4;
                let dst_off = (row * cw) as usize * 4;
                cropped[dst_off..dst_off + cw as usize * 4]
                    .copy_from_slice(&buf[src_off..src_off + cw as usize * 4]);
            }
            return Some((cw, ch, cropped));
        }

        Some((w, h, buf))
    }
}

fn annotation_bounds(ann: &Annotation) -> Rect {
    match &ann.shape {
        MarkShape::Freehand(pts) | MarkShape::Highlight(pts) => {
            if pts.is_empty() {
                return Rect::ZERO;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in pts {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
            Rect::from_ltrb(x0, y0, x1, y1)
        }
        MarkShape::Line(a, b) | MarkShape::Arrow(a, b) => {
            Rect::from_ltrb(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
        }
        MarkShape::Rect(r) | MarkShape::Ellipse(r) | MarkShape::Blur(r) => *r,
        MarkShape::Text { pos, text } => Rect::new(pos.x, pos.y - 12.0, (text.len() as f32 * 9.0).max(40.0), 24.0),
        MarkShape::StepNumber { pos, .. } => Rect::new(pos.x - 14.0, pos.y - 14.0, 28.0, 28.0),
    }
}

fn annotation_hit_test(ann: &Annotation, pt: Point) -> bool {
    annotation_bounds(ann).inset(-8.0, -8.0).contains(pt)
}

fn translate_annotation(ann: &mut Annotation, dx: f32, dy: f32) {
    match &mut ann.shape {
        MarkShape::Freehand(pts) | MarkShape::Highlight(pts) => {
            for p in pts {
                p.x += dx;
                p.y += dy;
            }
        }
        MarkShape::Line(a, b) | MarkShape::Arrow(a, b) => {
            a.x += dx;
            a.y += dy;
            b.x += dx;
            b.y += dy;
        }
        MarkShape::Rect(r) | MarkShape::Ellipse(r) | MarkShape::Blur(r) => {
            r.x += dx;
            r.y += dy;
        }
        MarkShape::Text { pos, .. } | MarkShape::StepNumber { pos, .. } => {
            pos.x += dx;
            pos.y += dy;
        }
    }
}

fn blend_pixel(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, col: Rgba) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = (y as u32 * w + x as u32) as usize * 4;
    let a = col.a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let sr = (col.r * 255.0).clamp(0.0, 255.0);
    let sg = (col.g * 255.0).clamp(0.0, 255.0);
    let sb = (col.b * 255.0).clamp(0.0, 255.0);
    buf[idx] = (sb * a + buf[idx] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    buf[idx + 1] = (sg * a + buf[idx + 1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    buf[idx + 2] = (sr * a + buf[idx + 2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    buf[idx + 3] = 255;
}

fn draw_thick_line_cpu(buf: &mut [u8], w: u32, h: u32, p0: Point, p1: Point, radius: f32, col: Rgba) {
    let steps = ((p1.x - p0.x).hypot(p1.y - p0.y).ceil() as i32).max(1);
    let r_i = (radius * 0.5).ceil() as i32;
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = (p0.x + (p1.x - p0.x) * t).round() as i32;
        let cy = (p0.y + (p1.y - p0.y) * t).round() as i32;
        for dy in -r_i..=r_i {
            for dx in -r_i..=r_i {
                if (dx * dx + dy * dy) as f32 <= (r_i as f32 + 0.4).powi(2) {
                    blend_pixel(buf, w, h, cx + dx, cy + dy, col);
                }
            }
        }
    }
}

fn rasterize_annotation(buf: &mut [u8], w: u32, h: u32, ann: &Annotation) {
    match &ann.shape {
        MarkShape::Freehand(pts) | MarkShape::Highlight(pts) => {
            for win in pts.windows(2) {
                draw_thick_line_cpu(buf, w, h, win[0], win[1], ann.stroke_width, ann.color);
            }
        }
        MarkShape::Line(a, b) => draw_thick_line_cpu(buf, w, h, *a, *b, ann.stroke_width, ann.color),
        MarkShape::Arrow(a, b) => {
            draw_thick_line_cpu(buf, w, h, *a, *b, ann.stroke_width, ann.color);
            let ang = (b.y - a.y).atan2(b.x - a.x);
            let head = (ann.stroke_width * 3.5).clamp(10.0, 26.0);
            let p1 = Point::new(b.x - head * (ang - 0.45).cos(), b.y - head * (ang - 0.45).sin());
            let p2 = Point::new(b.x - head * (ang + 0.45).cos(), b.y - head * (ang + 0.45).sin());
            draw_thick_line_cpu(buf, w, h, *b, p1, ann.stroke_width, ann.color);
            draw_thick_line_cpu(buf, w, h, *b, p2, ann.stroke_width, ann.color);
        }
        MarkShape::Rect(r) => {
            if ann.filled {
                let fill = ann.color.with_alpha(0.32);
                for y in (r.y.max(0.0) as u32)..(r.bottom().min(h as f32) as u32) {
                    for x in (r.x.max(0.0) as u32)..(r.right().min(w as f32) as u32) {
                        blend_pixel(buf, w, h, x as i32, y as i32, fill);
                    }
                }
            }
            let tl = Point::new(r.x, r.y);
            let tr = Point::new(r.right(), r.y);
            let br = Point::new(r.right(), r.bottom());
            let bl = Point::new(r.x, r.bottom());
            draw_thick_line_cpu(buf, w, h, tl, tr, ann.stroke_width, ann.color);
            draw_thick_line_cpu(buf, w, h, tr, br, ann.stroke_width, ann.color);
            draw_thick_line_cpu(buf, w, h, br, bl, ann.stroke_width, ann.color);
            draw_thick_line_cpu(buf, w, h, bl, tl, ann.stroke_width, ann.color);
        }
        MarkShape::Ellipse(r) => {
            let cx = r.center().x;
            let cy = r.center().y;
            let rx = (r.w * 0.5).max(1.0);
            let ry = (r.h * 0.5).max(1.0);
            let steps = ((rx + ry) * 2.5).ceil().max(24.0) as usize;
            let mut prev = Point::new(cx + rx, cy);
            for i in 1..=steps {
                let ang = (i as f32 / steps as f32) * std::f32::consts::TAU;
                let cur = Point::new(cx + rx * ang.cos(), cy + ry * ang.sin());
                draw_thick_line_cpu(buf, w, h, prev, cur, ann.stroke_width, ann.color);
                prev = cur;
            }
        }
        MarkShape::Blur(r) => {
            let block = 12u32;
            let x0 = (r.x.max(0.0) as u32).min(w);
            let y0 = (r.y.max(0.0) as u32).min(h);
            let x1 = (r.right().ceil().max(0.0) as u32).min(w);
            let y1 = (r.bottom().ceil().max(0.0) as u32).min(h);
            let mut by = y0;
            while by < y1 {
                let mut bx = x0;
                while bx < x1 {
                    let bw = block.min(x1 - bx);
                    let bh = block.min(y1 - by);
                    let (mut sb, mut sg, mut sr, mut cnt) = (0u64, 0u64, 0u64, 0u64);
                    for py in by..by + bh {
                        for px in bx..bx + bw {
                            let idx = (py * w + px) as usize * 4;
                            sb += buf[idx] as u64;
                            sg += buf[idx + 1] as u64;
                            sr += buf[idx + 2] as u64;
                            cnt += 1;
                        }
                    }
                    if cnt > 0 {
                        let ab = (sb / cnt) as u8;
                        let ag = (sg / cnt) as u8;
                        let ar = (sr / cnt) as u8;
                        for py in by..by + bh {
                            for px in bx..bx + bw {
                                let idx = (py * w + px) as usize * 4;
                                buf[idx] = ab;
                                buf[idx + 1] = ag;
                                buf[idx + 2] = ar;
                                buf[idx + 3] = 255;
                            }
                        }
                    }
                    bx += block;
                }
                by += block;
            }
        }
        MarkShape::StepNumber { pos, .. } => {
            let rad = 14;
            let cx = pos.x.round() as i32;
            let cy = pos.y.round() as i32;
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    if dx * dx + dy * dy <= rad * rad {
                        blend_pixel(buf, w, h, cx + dx, cy + dy, ann.color);
                    }
                }
            }
        }
        MarkShape::Text { pos, text } => {
            let bw = (text.len() as i32 * 8 + 12).max(32);
            for dy in -10..12 {
                for dx in 0..bw {
                    blend_pixel(buf, w, h, pos.x as i32 + dx, pos.y as i32 + dy, ann.color.with_alpha(0.75));
                }
            }
        }
    }
}

pub fn pbgra_to_rgba(pbgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pbgra.len());
    for px in pbgra.chunks_exact(4) {
        let a = px[3];
        if a == 0 || a == 255 {
            out.extend_from_slice(&[px[2], px[1], px[0], a]);
        } else {
            let r = ((px[2] as u16 * 255) / a as u16).min(255) as u8;
            let g = ((px[1] as u16 * 255) / a as u16).min(255) as u8;
            let b = ((px[0] as u16 * 255) / a as u16).min(255) as u8;
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    out
}

/// Pure-Rust lossless PNG encoder (stored DEFLATE blocks + IEEE CRC32 + Adler32).
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row_bytes = width as usize * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter type None
        let start = y * row_bytes;
        if start + row_bytes <= rgba.len() {
            raw.extend_from_slice(&rgba[start..start + row_bytes]);
        } else {
            raw.resize(raw.len() + row_bytes, 0);
        }
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut pos = 0usize;
    while pos < raw.len() || (raw.is_empty() && pos == 0) {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_final = pos + chunk_len >= raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len16 = chunk_len as u16;
        let nlen16 = !len16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&nlen16.to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
        if raw.is_empty() {
            break;
        }
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(zlib.len() + 80);
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &zlib);
    write_png_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let crc = crc32(tag, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

fn crc32(tag: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in tag.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

// ============================================================================
// 7. SharePickerView (Pure-Rust QR Encoder v1..v5 + Local LAN HTTP Server)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules.get(y * self.size + x).copied().unwrap_or(false)
    }
}

/// Pure-Rust ISO-18004 QR Code Byte-mode encoder (Versions 1..=5, ECC Level L, up to 106 bytes).
pub fn encode_qr_matrix(input: &[u8]) -> Option<QrMatrix> {
    // (version, size, total_codewords, data_codewords, ec_codewords, align_pos)
    const SPECS: [(usize, usize, usize, usize, usize, Option<usize>); 5] = [
        (1, 21, 26, 19, 7, None),
        (2, 25, 44, 34, 10, Some(18)),
        (3, 29, 70, 55, 15, Some(22)),
        (4, 33, 100, 80, 20, Some(26)),
        (5, 37, 134, 108, 26, Some(30)),
    ];

    let max_bytes = input.len().min(106);
    let data = &input[..max_bytes];
    let spec = SPECS.iter().find(|&&(_, _, _, dc, _, _)| max_bytes + 2 <= dc)?;
    let (_ver, size, _total_cw, data_cw, ec_cw, align_opt) = *spec;

    // 1. Encode bit stream: Mode 0100 (Byte), 8-bit length, payload, terminator, pad bytes
    let mut bits: Vec<u8> = Vec::with_capacity(data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, data.len() as u32, 8);
    for &b in data {
        push_bits(&mut bits, b as u32, 8);
    }
    let rem_term = (data_cw * 8).saturating_sub(bits.len()).min(4);
    push_bits(&mut bits, 0, rem_term);
    while bits.len() % 8 != 0 {
        bits.push(0);
    }
    let mut pad_toggle = false;
    while bits.len() < data_cw * 8 {
        push_bits(&mut bits, if pad_toggle { 0x11 } else { 0xEC }, 8);
        pad_toggle = !pad_toggle;
    }

    let mut codewords = Vec::with_capacity(data_cw + ec_cw);
    for chunk in bits.chunks_exact(8) {
        let mut b = 0u8;
        for &bit in chunk {
            b = (b << 1) | bit;
        }
        codewords.push(b);
    }
    let ecc = rs_compute_ecc(&codewords, ec_cw);
    codewords.extend_from_slice(&ecc);

    // 2. Place function patterns
    let mut modules = vec![false; size * size];
    let mut reserved = vec![false; size * size];
    place_finder(&mut modules, &mut reserved, size, 0, 0);
    place_finder(&mut modules, &mut reserved, size, size - 7, 0);
    place_finder(&mut modules, &mut reserved, size, 0, size - 7);
    if let Some(ap) = align_opt {
        place_alignment(&mut modules, &mut reserved, size, ap, ap);
    }
    for i in 8..size - 8 {
        let dark = (i % 2) == 0;
        modules[6 * size + i] = dark;
        reserved[6 * size + i] = true;
        modules[i * size + 6] = dark;
        reserved[i * size + 6] = true;
    }
    modules[(size - 8) * size + 8] = true;
    reserved[(size - 8) * size + 8] = true;
    // Reserve format information areas
    for i in 0..=8 {
        if i < size {
            reserved[8 * size + i] = true;
            reserved[i * size + 8] = true;
        }
    }
    for i in 0..8 {
        reserved[8 * size + (size - 1 - i)] = true;
        reserved[(size - 1 - i) * size + 8] = true;
    }

    // 3. Place data bits in standard upward/downward zig-zag
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut col = (size as isize) - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in [0isize, -1] {
                let x = (col + dx) as usize;
                let idx = y * size + x;
                if !reserved[idx] {
                    let dark = if bit_idx < total_bits {
                        ((codewords[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0
                    } else {
                        false
                    };
                    modules[idx] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        col -= 2;
    }

    // 4. Pick mask 0..=7 minimizing penalty
    let mut best_modules = modules.clone();
    let mut best_score = u32::MAX;
    for mask in 0..8u8 {
        let mut cand = modules.clone();
        for y in 0..size {
            for x in 0..size {
                let idx = y * size + x;
                if !reserved[idx] && qr_mask_bit(mask, x, y) {
                    cand[idx] = !cand[idx];
                }
            }
        }
        place_format_bits(&mut cand, size, mask);
        let score = qr_penalty(&cand, size);
        if score < best_score {
            best_score = score;
            best_modules = cand;
        }
    }

    Some(QrMatrix {
        size,
        modules: best_modules,
    })
}

fn push_bits(out: &mut Vec<u8>, val: u32, count: usize) {
    for i in (0..count).rev() {
        out.push(((val >> i) & 1) as u8);
    }
}

fn place_finder(m: &mut [bool], r: &mut [bool], size: usize, ox: usize, oy: usize) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let x = ox as isize + dx;
            let y = oy as isize + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let ux = x as usize;
            let uy = y as usize;
            let dark = dx >= 0
                && dx <= 6
                && dy >= 0
                && dy <= 6
                && (dx == 0 || dx == 6 || dy == 0 || dy == 6 || (dx >= 2 && dx <= 4 && dy >= 2 && dy <= 4));
            m[uy * size + ux] = dark;
            r[uy * size + ux] = true;
        }
    }
}

fn place_alignment(m: &mut [bool], r: &mut [bool], size: usize, cx: usize, cy: usize) {
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let ux = (cx as isize + dx) as usize;
            let uy = (cy as isize + dy) as usize;
            let dark = dx.abs() == 2 || dy.abs() == 2 || (dx == 0 && dy == 0);
            m[uy * size + ux] = dark;
            r[uy * size + ux] = true;
        }
    }
}

fn qr_mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (y + x) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (y + x) % 3 == 0,
        4 => ((y / 2) + (x / 3)) % 2 == 0,
        5 => ((y * x) % 2) + ((y * x) % 3) == 0,
        6 => (((y * x) % 2) + ((y * x) % 3)) % 2 == 0,
        _ => (((y + x) % 2) + ((y * x) % 3)) % 2 == 0,
    }
}

fn place_format_bits(m: &mut [bool], size: usize, mask: u8) {
    // ECC Level L = 01
    let fmt5 = (0b01u32 << 3) | (mask as u32 & 0x7);
    let mut rem = fmt5 << 10;
    let poly = 0x537u32;
    for shift in (0..=4).rev() {
        if ((rem >> (shift + 10)) & 1) != 0 {
            rem ^= poly << shift;
        }
    }
    let bits15 = ((fmt5 << 10) | rem) ^ 0x5412;
    let bit = |i: usize| ((bits15 >> i) & 1) != 0;

    // Copy 1 around top-left finder
    let coords1 = [
        (0, 8), (1, 8), (2, 8), (3, 8), (4, 8), (5, 8), (7, 8), (8, 8),
        (8, 7), (8, 5), (8, 4), (8, 3), (8, 2), (8, 1), (8, 0),
    ];
    for (idx, (x, y)) in coords1.iter().enumerate() {
        m[y * size + x] = bit(14 - idx);
    }
    // Copy 2 split between bottom-left and top-right
    for i in 0..7 {
        m[(size - 1 - i) * size + 8] = bit(i);
    }
    for i in 0..8 {
        m[8 * size + (size - 8 + i)] = bit(7 + i);
    }
}

fn qr_penalty(m: &[bool], size: usize) -> u32 {
    let mut score = 0u32;
    for y in 0..size {
        let mut run = 1u32;
        for x in 1..size {
            if m[y * size + x] == m[y * size + x - 1] {
                run += 1;
            } else {
                if run >= 5 {
                    score += run - 2;
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += run - 2;
        }
    }
    for x in 0..size {
        let mut run = 1u32;
        for y in 1..size {
            if m[y * size + x] == m[(y - 1) * size + x] {
                run += 1;
            } else {
                if run >= 5 {
                    score += run - 2;
                }
                run = 1;
            }
        }
        if run >= 5 {
            score += run - 2;
        }
    }
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = m[y * size + x];
            if c == m[y * size + x + 1] && c == m[(y + 1) * size + x] && c == m[(y + 1) * size + x + 1] {
                score += 3;
            }
        }
    }
    score
}

fn rs_compute_ecc(data: &[u8], ec_len: usize) -> Vec<u8> {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut v = 1u16;
    for i in 0..255 {
        exp[i] = v as u8;
        exp[i + 255] = v as u8;
        log[v as usize] = i as u8;
        v <<= 1;
        if v & 0x100 != 0 {
            v ^= 0x11d;
        }
    }
    let gf_mul = |a: u8, b: u8| -> u8 {
        if a == 0 || b == 0 {
            0
        } else {
            exp[(log[a as usize] as usize + log[b as usize] as usize) % 255]
        }
    };

    let mut poly = vec![1u8];
    for i in 0..ec_len {
        let root = exp[i];
        let mut next = vec![0u8; poly.len() + 1];
        for (j, &g) in poly.iter().enumerate() {
            next[j] ^= g;
            next[j + 1] ^= gf_mul(g, root);
        }
        poly = next;
    }

    let mut rem = vec![0u8; ec_len];
    for &d in data {
        let factor = d ^ rem[0];
        rem.rotate_left(1);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(poly[j + 1], factor);
        }
    }
    rem
}

fn detect_lan_ipv4() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if !addr.ip().is_loopback() {
                    return addr.ip().to_string();
                }
            }
        }
    }
    "127.0.0.1".into()
}

pub struct SharePickerView {
    pub payload_input: TextInputState,
    pub qr_cache_key: String,
    pub qr_matrix: Option<QrMatrix>,
    pub lan_url: Option<String>,
    pub lan_status: String,
    server_stop: Option<Arc<AtomicBool>>,
    server_thread: Option<std::thread::JoinHandle<()>>,
    recent_files: Vec<PathBuf>,
    recent_scanned: bool,
}

impl Default for SharePickerView {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SharePickerView {
    fn drop(&mut self) {
        self.stop_lan_server();
    }
}

impl SharePickerView {
    pub fn new() -> Self {
        Self {
            payload_input: TextInputState::with_placeholder("File path, URL, or text to share..."),
            qr_cache_key: String::new(),
            qr_matrix: None,
            lan_url: None,
            lan_status: String::new(),
            server_stop: None,
            server_thread: None,
            recent_files: Vec::new(),
            recent_scanned: false,
        }
    }

    pub fn stop_lan_server(&mut self) {
        if let Some(flag) = self.server_stop.take() {
            flag.store(true, Ordering::Release);
        }
        if let Some(handle) = self.server_thread.take() {
            // Unblock accept quickly by dropping state or waking loopback if bound
            let _ = handle;
        }
        self.lan_url = None;
    }

    fn start_lan_server(&mut self, payload: String) {
        self.stop_lan_server();
        let Ok(listener) = TcpListener::bind("0.0.0.0:0") else {
            self.lan_status = "Failed to bind local HTTP port".into();
            return;
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let _ = listener.set_nonblocking(true);

        let path = PathBuf::from(payload.trim().trim_matches('"'));
        let is_file = path.is_file();
        let file_name = if is_file {
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("shared.bin")
                .to_string()
        } else {
            "note.txt".to_string()
        };

        let ip = detect_lan_ipv4();
        let url = if is_file {
            format!("http://{ip}:{port}/{}", file_name.replace(' ', "%20"))
        } else {
            format!("http://{ip}:{port}/")
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let file_path = if is_file { Some(path) } else { None };
        let text_body = payload;
        let fname_hdr = file_name;

        let handle = std::thread::spawn(move || {
            let mut req_buf = [0u8; 1024];
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.read(&mut req_buf);
                        if let Some(ref fp) = file_path {
                            if let Ok(bytes) = std::fs::read(fp) {
                                let hdr = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"{fname_hdr}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    bytes.len()
                                );
                                let _ = stream.write_all(hdr.as_bytes());
                                let _ = stream.write_all(&bytes);
                            } else {
                                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                            }
                        } else {
                            let hdr = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                text_body.len()
                            );
                            let _ = stream.write_all(hdr.as_bytes());
                            let _ = stream.write_all(text_body.as_bytes());
                        }
                        let _ = stream.flush();
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    Err(_) => break,
                }
            }
        });

        self.server_stop = Some(stop);
        self.server_thread = Some(handle);
        self.lan_url = Some(url);
        self.lan_status = format!("Serving on port {port}");
    }

    fn update_qr(&mut self) {
        let target = self
            .lan_url
            .as_deref()
            .unwrap_or_else(|| self.payload_input.text.trim());
        if target != self.qr_cache_key {
            self.qr_cache_key = target.to_string();
            self.qr_matrix = if target.is_empty() {
                None
            } else {
                encode_qr_matrix(target.as_bytes())
            };
        }
    }

    fn scan_recent(&mut self, state: &ShellState) {
        if self.recent_scanned {
            return;
        }
        self.recent_scanned = true;
        self.recent_files.clear();
        if let Some(ref p) = state.active_screenshot_path {
            if p.is_file() {
                self.recent_files.push(p.clone());
            }
        }
        if let Ok(rd) = std::fs::read_dir(&state.paths.screenshots_dir) {
            for e in rd.flatten().take(6) {
                let p = e.path();
                if p.is_file() && !self.recent_files.contains(&p) {
                    self.recent_files.push(p);
                }
            }
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::SharePicker) {
            self.recent_scanned = false;
            return;
        }
        self.scan_recent(state);
        if self.payload_input.text.is_empty() {
            if let Some(ref p) = state.active_screenshot_path {
                self.payload_input.set_text(p.to_string_lossy());
            }
        }
        self.update_qr();

        let rect = anchor_panel(state, ctx.s(540.0), ctx.s(560.0), PanelCorner::Center);
        let inner = draw_panel_shell(ctx, rect, "Share & QR Transfer", Some(PanelId::SharePicker), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Input field + Quick presets
        let row_h = ctx.s(32.0);
        draw_text_field(
            ctx,
            Rect::new(inner.x, inner.y, inner.w, row_h),
            &mut self.payload_input,
            "share_input",
        );

        let mut y = inner.y + row_h + ctx.s(8.0);
        let qbtn_h = ctx.s(28.0);
        let mut qx = inner.x;
        if draw_chip(ctx, Rect::new(qx, y, ctx.s(96.0), qbtn_h), "From Clip", false) {
            if let Ok(Some(t)) = qs_sys::clipboard::read_text() {
                self.payload_input.set_text(t.trim());
            }
        }
        qx += ctx.s(102.0);
        if let Some(p) = state.active_screenshot_path.clone() {
            if draw_chip(ctx, Rect::new(qx, y, ctx.s(110.0), qbtn_h), "Screenshot", false) {
                self.payload_input.set_text(p.to_string_lossy());
            }
            qx += ctx.s(116.0);
        }
        for file in self.recent_files.clone().into_iter().take(2) {
            let fname = file.file_name().and_then(|s| s.to_str()).unwrap_or("File");
            let short: String = fname.chars().take(12).collect();
            let cw = ctx.s(16.0) + short.len() as f32 * ctx.s(6.8);
            if qx + cw <= inner.right() {
                if draw_chip(ctx, Rect::new(qx, y, cw, qbtn_h), &short, false) {
                    self.payload_input.set_text(file.to_string_lossy());
                }
                qx += cw + ctx.s(6.0);
            }
        }
        y += qbtn_h + ctx.s(12.0);

        // QR Code Card
        let qr_card_h = ctx.s(264.0);
        let qr_card = Rect::new(inner.x, y, inner.w, qr_card_h);
        draw_control_card(ctx, qr_card, 0, false);

        if let Some(ref qr) = self.qr_matrix {
            let qr_box_sz = ctx.s(216.0);
            let qr_box = Rect::new(
                qr_card.x + ctx.s(16.0),
                qr_card.center().y - qr_box_sz * 0.5,
                qr_box_sz,
                qr_box_sz,
            );
            ctx.draw.fill_rounded_rect(qr_box, ctx.s(10.0), ctx.s(10.0), Rgba::WHITE);
            let quiet = 2usize;
            let mod_px = qr_box_sz / (qr.size + quiet * 2) as f32;
            for my in 0..qr.size {
                for mx in 0..qr.size {
                    if qr.get(mx, my) {
                        ctx.draw.fill_rect(
                            Rect::new(
                                qr_box.x + (mx + quiet) as f32 * mod_px,
                                qr_box.y + (my + quiet) as f32 * mod_px,
                                mod_px + 0.35,
                                mod_px + 0.35,
                            ),
                            Rgba::from_rgb_u8(16, 16, 20),
                        );
                    }
                }
            }

            let info_x = qr_box.right() + ctx.s(16.0);
            let info_w = (qr_card.right() - info_x - ctx.s(12.0)).max(80.0);
            draw_label(
                ctx,
                &format!("QR v{} ({}×{})", (qr.size - 17) / 4, qr.size, qr.size),
                Rect::new(info_x, qr_box.y + ctx.s(6.0), info_w, ctx.s(20.0)),
                ctx.s(13.0),
                FontWeight::SemiBold,
                TextAlign::CenterLeft,
                ink,
            );
            let target = self.lan_url.as_deref().unwrap_or(self.payload_input.text.trim());
            draw_wrapped(
                ctx,
                target,
                Rect::new(info_x, qr_box.y + ctx.s(30.0), info_w, ctx.s(120.0)),
                ctx.s(11.5),
                FontWeight::Regular,
                TextAlign::TopLeft,
                muted,
            );
            if !self.lan_status.is_empty() {
                draw_label(
                    ctx,
                    &self.lan_status,
                    Rect::new(info_x, qr_box.bottom() - ctx.s(26.0), info_w, ctx.s(20.0)),
                    ctx.s(11.5),
                    FontWeight::SemiBold,
                    TextAlign::CenterLeft,
                    ctx.accent,
                );
            }
        } else {
            draw_label(
                ctx,
                "Enter a path, URL, or text (<= 106 bytes) to render a scannable QR code.",
                qr_card,
                ctx.s(12.5),
                FontWeight::Regular,
                TextAlign::Center,
                muted,
            );
        }

        // Action Buttons
        let act_y = qr_card.bottom() + ctx.s(14.0);
        let btn_w = (inner.w - ctx.s(8.0)) * 0.5;
        let btn_h = ctx.s(36.0);

        let lan_active = self.lan_url.is_some();
        let lan_lbl = if lan_active { "Stop LAN Server" } else { "Start LAN HTTP Share" };
        if draw_button(ctx, Rect::new(inner.x, act_y, btn_w, btn_h), lan_lbl, Some("public"), lan_active) {
            if lan_active {
                self.stop_lan_server();
                self.lan_status = "LAN server stopped".into();
            } else if !self.payload_input.text.trim().is_empty() {
                let p = self.payload_input.text.trim().to_string();
                self.start_lan_server(p);
            }
        }
        if draw_button(
            ctx,
            Rect::new(inner.x + btn_w + ctx.s(8.0), act_y, btn_w, btn_h),
            "Copy LAN URL / Text",
            Some("content_copy"),
            false,
        ) {
            let txt = self
                .lan_url
                .clone()
                .unwrap_or_else(|| self.payload_input.text.trim().to_string());
            if !txt.is_empty() {
                state.actions.push(ShellAction::CopyText(txt));
            }
        }

        let row2_y = act_y + btn_h + ctx.s(8.0);
        if draw_button(
            ctx,
            Rect::new(inner.x, row2_y, inner.w, btn_h),
            "Open Share Sheet / Reveal in Explorer",
            Some("folder"),
            false,
        ) {
            let trimmed = self.payload_input.text.trim().trim_matches('"');
            let p = Path::new(trimmed);
            if p.exists() {
                let _ = std::process::Command::new("explorer.exe")
                    .arg(format!("/select,{}", p.display()))
                    .spawn();
            } else if !trimmed.is_empty() {
                open_url(trimmed);
            }
        }
    }
}

// ============================================================================
// 8. AvatarPickerView
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetAvatarKind {
    MochiCat,
    KitsuneFox,
    MoonOrb,
    CyberHex,
    SolarSun,
    LotusSeal,
}

impl PresetAvatarKind {
    const ALL: [Self; 6] = [
        Self::MochiCat,
        Self::KitsuneFox,
        Self::MoonOrb,
        Self::CyberHex,
        Self::SolarSun,
        Self::LotusSeal,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::MochiCat => "Mochi",
            Self::KitsuneFox => "Kitsune",
            Self::MoonOrb => "Crescent",
            Self::CyberHex => "Cyber",
            Self::SolarSun => "Solaris",
            Self::LotusSeal => "Lotus",
        }
    }
}

pub struct AvatarPickerView {
    pub selected_preset: Option<PresetAvatarKind>,
    pub selected_file: Option<PathBuf>,
    pub path_input: TextInputState,
    pub local_images: Vec<PathBuf>,
    pub scroll: ScrollState,
    pub status: String,
    scanned: bool,
}

impl Default for AvatarPickerView {
    fn default() -> Self {
        Self::new()
    }
}

impl AvatarPickerView {
    pub fn new() -> Self {
        Self {
            selected_preset: Some(PresetAvatarKind::MochiCat),
            selected_file: None,
            path_input: TextInputState::with_placeholder("Custom avatar folder or image path..."),
            local_images: Vec::new(),
            scroll: ScrollState::default(),
            status: String::new(),
            scanned: false,
        }
    }

    fn scan_folders(&mut self, state: &ShellState) {
        self.local_images.clear();
        let mut dirs = vec![state.paths.avatars_dir.clone()];
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            dirs.push(home.join("Pictures"));
        }
        let custom = self.path_input.text.trim();
        if !custom.is_empty() {
            let p = PathBuf::from(custom);
            if p.is_file() {
                self.local_images.push(p.clone());
                self.selected_file = Some(p);
                self.selected_preset = None;
            } else if p.is_dir() {
                dirs.insert(0, p);
            }
        }
        for dir in dirs {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_file() {
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") && !self.local_images.contains(&p) {
                    self.local_images.push(p);
                }
                if self.local_images.len() >= 36 {
                    break;
                }
            }
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::AvatarPicker) {
            self.scanned = false;
            return;
        }
        if !self.scanned {
            self.scanned = true;
            self.scan_folders(state);
        }

        let rect = anchor_panel(state, ctx.s(500.0), ctx.s(540.0), PanelCorner::BottomRight);
        let inner = draw_panel_shell(ctx, rect, "Avatar Picker", Some(PanelId::AvatarPicker), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Preview card
        let prev_h = ctx.s(96.0);
        let prev_card = Rect::new(inner.x, inner.y, inner.w, prev_h);
        draw_control_card(ctx, prev_card, 0, false);

        let orb_sz = ctx.s(72.0);
        let orb_r = Rect::new(prev_card.x + ctx.s(14.0), prev_card.center().y - orb_sz * 0.5, orb_sz, orb_sz);
        if let Some(ref p) = self.selected_file {
            if let Ok(bmp) = ctx.bitmaps.get_or_load_file(ctx.gpu, p) {
                ctx.draw.draw_bitmap(&bmp.bitmap, orb_r, None, 1.0);
                ctx.draw.stroke_rounded_rect(orb_r, orb_sz * 0.5, orb_sz * 0.5, ctx.accent, 2.0);
            }
        } else if let Some(preset) = self.selected_preset {
            draw_preset_avatar(ctx, orb_r, preset, ctx.accent, ctx.accent2);
        }

        let info_x = orb_r.right() + ctx.s(14.0);
        let apply_w = ctx.s(96.0);
        let info_w = (prev_card.right() - info_x - apply_w - ctx.s(18.0)).max(80.0);
        let sel_name = self
            .selected_file
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .map(String::from)
            .or_else(|| self.selected_preset.map(|p| format!("Preset: {}", p.label())))
            .unwrap_or_else(|| "None".into());
        draw_label(ctx, &sel_name, Rect::new(info_x, prev_card.y + ctx.s(18.0), info_w, ctx.s(22.0)), ctx.s(13.5), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
        let sub = if self.status.is_empty() {
            "Saved to current avatar pointer"
        } else {
            &self.status
        };
        draw_label(ctx, sub, Rect::new(info_x, prev_card.y + ctx.s(44.0), info_w, ctx.s(18.0)), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, muted);

        if draw_button(
            ctx,
            Rect::new(prev_card.right() - apply_w - ctx.s(12.0), prev_card.center().y - ctx.s(18.0), apply_w, ctx.s(36.0)),
            "Apply",
            Some("check"),
            true,
        ) {
            if let Some(ref p) = self.selected_file {
                let _ = std::fs::write(
                    state.paths.current_avatar_pointer(),
                    p.to_string_lossy().as_bytes(),
                );
                self.status = "Applied!".into();
                state.actions.push(ShellAction::Notify {
                    title: "Avatar Updated".into(),
                    body: sel_name,
                    critical: false,
                });
            } else if let Some(preset) = self.selected_preset {
                let out = state.paths.avatars_dir.join(format!("preset_{}.png", preset.label().to_lowercase()));
                let png = render_preset_avatar_png(preset, ctx.accent, ctx.accent2, 192);
                if std::fs::write(&out, &png).is_ok() {
                    let _ = std::fs::write(
                        state.paths.current_avatar_pointer(),
                        out.to_string_lossy().as_bytes(),
                    );
                    self.status = "Preset saved & applied!".into();
                    state.actions.push(ShellAction::Notify {
                        title: "Avatar Updated".into(),
                        body: format!("Preset {} applied", preset.label()),
                        critical: false,
                    });
                }
            }
        }

        // Preset row
        let mut y = prev_card.bottom() + ctx.s(10.0);
        draw_label(ctx, "PRESET EMBLEMS", Rect::new(inner.x, y, inner.w, ctx.s(16.0)), ctx.s(10.5), FontWeight::Bold, TextAlign::CenterLeft, muted);
        y += ctx.s(20.0);

        let p_gap = ctx.s(8.0);
        let p_w = (inner.w - p_gap * 5.0) / 6.0;
        let p_h = ctx.s(66.0);
        for (i, &preset) in PresetAvatarKind::ALL.iter().enumerate() {
            let pr = Rect::new(inner.x + i as f32 * (p_w + p_gap), y, p_w, p_h);
            let active = self.selected_preset == Some(preset);
            draw_control_card(ctx, pr, i, active);
            let icon_sz = ctx.s(36.0);
            draw_preset_avatar(
                ctx,
                Rect::new(pr.center().x - icon_sz * 0.5, pr.y + ctx.s(6.0), icon_sz, icon_sz),
                preset,
                ctx.accent,
                ctx.accent2,
            );
            draw_label(
                ctx,
                preset.label(),
                Rect::new(pr.x + 2.0, pr.bottom() - ctx.s(20.0), pr.w - 4.0, ctx.s(16.0)),
                ctx.s(10.0),
                FontWeight::Medium,
                TextAlign::Center,
                ink,
            );
            if ctx.input.clicked(pr) {
                self.selected_preset = Some(preset);
                self.selected_file = None;
            }
        }
        y += p_h + ctx.s(12.0);

        // Local path + Scan
        let scan_w = ctx.s(74.0);
        let row_h = ctx.s(30.0);
        let sub = draw_text_field(
            ctx,
            Rect::new(inner.x, y, inner.w - scan_w - ctx.s(6.0), row_h),
            &mut self.path_input,
            "avatar_path_input",
        );
        let clk = draw_button(
            ctx,
            Rect::new(inner.right() - scan_w, y, scan_w, row_h),
            "Scan",
            Some("refresh"),
            false,
        );
        if sub || clk {
            self.scan_folders(state);
        }
        y += row_h + ctx.s(10.0);

        // Local images grid
        let vp = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(60.0));
        self.scroll.update(vp, ctx.input);

        let cols = 5usize;
        let gap = ctx.s(8.0);
        let cell = ((vp.w - ctx.s(10.0) - gap * (cols as f32 - 1.0)) / cols as f32).max(ctx.s(48.0));
        let row_h = cell + gap;
        let total_rows = self.local_images.len().div_ceil(cols);
        self.scroll.content_height = (total_rows as f32 * row_h).max(vp.h);
        let (first_r, end_r) = visible_grid_row_range(self.scroll.offset, vp.h, row_h, total_rows);

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if self.local_images.is_empty() {
                draw_label(
                    ctx,
                    "No local pictures found in Pictures or avatars folder.",
                    vp,
                    ctx.s(12.0),
                    FontWeight::Regular,
                    TextAlign::Center,
                    muted,
                );
            } else {
                for r in first_r..end_r {
                    let cy = vp.y + r as f32 * row_h - self.scroll.offset;
                    for c in 0..cols {
                        let idx = r * cols + c;
                        if idx >= self.local_images.len() {
                            break;
                        }
                        let path = &self.local_images[idx];
                        let cr = Rect::new(vp.x + c as f32 * (cell + gap), cy, cell, cell);
                        let active = self.selected_file.as_ref() == Some(path);
                        if let Ok(bmp) = ctx.bitmaps.get_or_load_file(ctx.gpu, path) {
                            ctx.draw.draw_bitmap(&bmp.bitmap, cr, None, 1.0);
                        } else {
                            ctx.draw.fill_rounded_rect(cr, 8.0, 8.0, ctx.colors.role("surface_container_high"));
                        }
                        ctx.draw.stroke_rounded_rect(
                            cr,
                            8.0,
                            8.0,
                            if active { ctx.accent } else { ink.with_alpha(0.15) },
                            if active { 2.5 } else { 1.0 },
                        );
                        if ctx.input.clicked(cr) {
                            self.selected_file = Some(path.clone());
                            self.selected_preset = None;
                        }
                    }
                }
            }
        }
        draw_scrollbar(ctx, vp, &self.scroll);
    }
}

fn draw_preset_avatar(ctx: &UiCtx<'_>, rect: Rect, kind: PresetAvatarKind, accent: Rgba, accent2: Rgba) {
    let c = rect.center();
    let rad = rect.w.min(rect.h) * 0.48;
    ctx.draw.draw_circle(c, rad, accent.with_alpha(0.24));
    ctx.draw.stroke_circle(c, rad, accent, 1.8);
    match kind {
        PresetAvatarKind::MochiCat => {
            ctx.draw.fill_polygon(
                &[
                    Point::new(c.x - rad * 0.55, c.y - rad * 0.1),
                    Point::new(c.x - rad * 0.45, c.y - rad * 0.72),
                    Point::new(c.x - rad * 0.08, c.y - rad * 0.35),
                ],
                accent,
            );
            ctx.draw.fill_polygon(
                &[
                    Point::new(c.x + rad * 0.55, c.y - rad * 0.1),
                    Point::new(c.x + rad * 0.45, c.y - rad * 0.72),
                    Point::new(c.x + rad * 0.08, c.y - rad * 0.35),
                ],
                accent,
            );
            ctx.draw.draw_circle(Point::new(c.x, c.y + rad * 0.08), rad * 0.45, accent2);
        }
        PresetAvatarKind::KitsuneFox => {
            ctx.draw.fill_polygon(
                &[
                    Point::new(c.x - rad * 0.6, c.y - rad * 0.7),
                    Point::new(c.x + rad * 0.6, c.y - rad * 0.7),
                    Point::new(c.x, c.y + rad * 0.6),
                ],
                accent2,
            );
        }
        PresetAvatarKind::MoonOrb => {
            ctx.draw.draw_circle(c, rad * 0.55, accent2);
            ctx.draw.draw_circle(Point::new(c.x + rad * 0.22, c.y - rad * 0.12), rad * 0.42, Rgba::from_rgb_u8(20, 20, 28));
        }
        PresetAvatarKind::CyberHex => {
            let mut pts = Vec::with_capacity(6);
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::TAU / 6.0;
                pts.push(Point::new(c.x + rad * 0.6 * a.cos(), c.y + rad * 0.6 * a.sin()));
            }
            ctx.draw.stroke_polygon(&pts, accent2, 2.2, true);
        }
        PresetAvatarKind::SolarSun => {
            ctx.draw.draw_circle(c, rad * 0.35, accent2);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::TAU / 8.0;
                ctx.draw.draw_line(
                    Point::new(c.x + rad * 0.46 * a.cos(), c.y + rad * 0.46 * a.sin()),
                    Point::new(c.x + rad * 0.75 * a.cos(), c.y + rad * 0.75 * a.sin()),
                    accent,
                    2.0,
                );
            }
        }
        PresetAvatarKind::LotusSeal => {
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::TAU / 6.0;
                ctx.draw.draw_circle(
                    Point::new(c.x + rad * 0.3 * a.cos(), c.y + rad * 0.3 * a.sin()),
                    rad * 0.22,
                    accent2.with_alpha(0.75),
                );
            }
        }
    }
}

fn render_preset_avatar_png(kind: PresetAvatarKind, accent: Rgba, accent2: Rgba, size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 * 0.5;
    let r_max = c * 0.92;
    let bg = Rgba::from_rgb_u8(24, 24, 34);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = dx.hypot(dy);
            let idx = (y * size + x) as usize * 4;
            if dist > r_max {
                rgba[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let ring = dist > r_max * 0.88;
            let shape = match kind {
                PresetAvatarKind::MochiCat | PresetAvatarKind::MoonOrb => dist < r_max * 0.46,
                PresetAvatarKind::KitsuneFox => dx.abs() < (c - y as f32 * 0.4) * 0.45 && dy.abs() < r_max * 0.5,
                PresetAvatarKind::CyberHex => dx.abs().max(dy.abs() * 0.86) < r_max * 0.55,
                PresetAvatarKind::SolarSun | PresetAvatarKind::LotusSeal => (dx * dx + dy * dy).sqrt() < r_max * 0.4,
            };
            let col = if ring {
                accent
            } else if shape {
                accent2
            } else {
                bg
            };
            rgba[idx] = (col.r * 255.0) as u8;
            rgba[idx + 1] = (col.g * 255.0) as u8;
            rgba[idx + 2] = (col.b * 255.0) as u8;
            rgba[idx + 3] = 255;
        }
    }
    encode_rgba_png(size, size, &rgba)
}

// ============================================================================
// 9. PetHubView & 10. PetBubbleView
// ============================================================================

pub struct PetHubView {
    pub cmd_input: TextInputState,
    pub reminder_input: TextInputState,
    pub reminder_mins: u64,
    pub scroll: ScrollState,
    pub status_line: String,
    anim_time: f32,
}

impl Default for PetHubView {
    fn default() -> Self {
        Self::new()
    }
}

impl PetHubView {
    pub fn new() -> Self {
        Self {
            cmd_input: TextInputState::with_placeholder("Math (=2^10), command, or 'in 10m tea'..."),
            reminder_input: TextInputState::with_placeholder("Reminder note..."),
            reminder_mins: 15,
            scroll: ScrollState::default(),
            status_line: String::new(),
            anim_time: 0.0,
        }
    }

    pub fn check_due_reminders(&mut self, state: &mut ShellState) {
        if state.pet.reminders.is_empty() {
            return;
        }
        let now = now_ms();
        let mut fired = Vec::new();
        state.pet.reminders.retain(|r| {
            if r.due_ms <= now {
                fired.push(r.text.clone());
                false
            } else {
                true
            }
        });
        if !fired.is_empty() {
            for text in &fired {
                state.actions.push(ShellAction::Notify {
                    title: format!("{} Reminder", state.pet.name),
                    body: text.clone(),
                    critical: false,
                });
            }
            state.pet_bubble_text = fired.join(" · ");
            state.pet_bubble_until = Some(Instant::now() + Duration::from_secs(6));
            state.actions.push(ShellAction::SavePet);
        }
    }

    fn say(&mut self, state: &mut ShellState, msg: impl Into<String>) {
        let s = msg.into();
        self.status_line = s.clone();
        state.pet_bubble_text = s;
        state.pet_bubble_until = Some(Instant::now() + Duration::from_secs(5));
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.is_open(PanelId::PetHub) {
            return;
        }
        self.anim_time += ctx.input.dt.clamp(0.001, 0.05);

        let rect = anchor_panel(state, ctx.s(580.0), ctx.s(640.0), PanelCorner::TopLeft);
        let title = format!("{} Companion Hub", state.pet.name);
        let inner = draw_panel_shell(ctx, rect, &title, Some(PanelId::PetHub), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Portrait + Bond + Stats Header
        let head_h = ctx.s(132.0);
        let head_card = Rect::new(inner.x, inner.y, inner.w, head_h);
        draw_control_card(ctx, head_card, 0, false);

        let port_sz = ctx.s(108.0);
        let port_r = Rect::new(head_card.x + ctx.s(12.0), head_card.center().y - port_sz * 0.5, port_sz, port_sz);
        ctx.draw.fill_rounded_rect(port_r, ctx.s(16.0), ctx.s(16.0), ctx.colors.role("surface_container_low"));
        draw_pet_portrait(ctx, port_r, state.pet.species, &state.pet.fur, state.pet.asleep, self.anim_time);
        if ctx.input.clicked(port_r) {
            let ok = state.pet.pat();
            self.say(state, if ok { "*purrs happily!*" } else { "Mochi smiles at you." });
            state.actions.push(ShellAction::SavePet);
        }

        let sx = port_r.right() + ctx.s(14.0);
        let sw = (head_card.right() - sx - ctx.s(12.0)).max(120.0);
        let mood = state.pet.mood(state.now_local.hour, 0.0);
        let lvl = state.pet.level();
        let bond = state.pet.bond_title();
        draw_label(
            ctx,
            &format!("{}  ·  Lv.{lvl} ({bond})", state.pet.name),
            Rect::new(sx, head_card.y + ctx.s(10.0), sw, ctx.s(22.0)),
            ctx.s(15.0),
            FontWeight::Bold,
            TextAlign::CenterLeft,
            ink,
        );
        draw_label(
            ctx,
            &format!("Mood: {mood}  ·  Affection: {}", state.pet.affection),
            Rect::new(sx, head_card.y + ctx.s(32.0), sw, ctx.s(18.0)),
            ctx.s(11.5),
            FontWeight::Medium,
            TextAlign::CenterLeft,
            ctx.accent,
        );

        // Hunger, Happiness, Energy, XP bars
        let hrs_since_fed = (now_ms().saturating_sub(state.pet.last_fed_ms)) as f32 / 3_600_000.0;
        let fullness = (1.0 - (hrs_since_fed / 10.0)).clamp(0.05, 1.0);
        let happiness = if state.pet.happy_until_ms > now_ms() { 0.95 } else { 0.65 };
        let energy = state.pet.energy.clamp(0.0, 1.0);
        let next_lvl_aff = lvl * lvl * 6;
        let xp_frac = ((state.pet.affection as f32) / (next_lvl_aff as f32).max(1.0)).clamp(0.0, 1.0);

        let bars = [
            ("Hunger", fullness, ctx.accent),
            ("Happy", happiness, ctx.accent2),
            ("Energy", energy, Rgba::from_rgb_u8(0x34, 0xc7, 0x59)),
            ("Bond XP", xp_frac, Rgba::from_rgb_u8(0xff, 0xb7, 0x4d)),
        ];
        for (i, (lbl, val, col)) in bars.iter().enumerate() {
            let by = head_card.y + ctx.s(56.0) + i as f32 * ctx.s(17.0);
            draw_label(ctx, lbl, Rect::new(sx, by, ctx.s(54.0), ctx.s(14.0)), ctx.s(10.0), FontWeight::Medium, TextAlign::CenterLeft, muted);
            draw_progress_bar(
                ctx,
                Rect::new(sx + ctx.s(58.0), by + ctx.s(4.0), (sw - ctx.s(60.0)).max(40.0), ctx.s(7.0)),
                *val,
                *col,
            );
        }

        let mut y = head_card.bottom() + ctx.s(10.0);

        // Species + Fur switcher
        let sp_w = ctx.s(78.0);
        let mut cx = inner.x;
        for (sp, lbl) in [
            (PetSpecies::Cat, "Cat"),
            (PetSpecies::Fox, "Kitsune"),
            (PetSpecies::Bunny, "Capybara"),
        ] {
            if draw_chip(ctx, Rect::new(cx, y, sp_w, ctx.s(28.0)), lbl, state.pet.species == sp) {
                state.pet.species = sp;
                state.actions.push(ShellAction::SavePet);
            }
            cx += sp_w + ctx.s(6.0);
        }
        for fur in ["natural", "cream", "obsidian", "sakura"] {
            let fw = ctx.s(66.0);
            if cx + fw <= inner.right() {
                if draw_chip(ctx, Rect::new(cx, y, fw, ctx.s(28.0)), fur, state.pet.fur == fur) {
                    state.pet.fur = fur.into();
                    state.actions.push(ShellAction::SavePet);
                }
                cx += fw + ctx.s(4.0);
            }
        }
        y += ctx.s(36.0);

        // Care actions: Feed, Play, Rest/Wake, Pet, Customizer
        let c_gap = ctx.s(6.0);
        let c_w = (inner.w - c_gap * 4.0) / 5.0;
        let c_h = ctx.s(32.0);
        if draw_button(ctx, Rect::new(inner.x, y, c_w, c_h), "Feed", None, false) {
            let ok = state.pet.feed();
            self.say(state, if ok { "Yum! Full belly!" } else { "Not hungry yet." });
            state.actions.push(ShellAction::SavePet);
        }
        if draw_button(ctx, Rect::new(inner.x + (c_w + c_gap), y, c_w, c_h), "Play", None, false) {
            let ok = state.pet.play();
            self.say(state, if ok { "Playtime!" } else { "Too tired to play right now." });
            state.actions.push(ShellAction::SavePet);
        }
        let nap_lbl = if state.pet.asleep { "Wake" } else { "Rest" };
        if draw_button(ctx, Rect::new(inner.x + 2.0 * (c_w + c_gap), y, c_w, c_h), nap_lbl, None, state.pet.asleep) {
            if state.pet.asleep {
                state.pet.wake();
                self.say(state, "Yawn... awake now!");
            } else {
                state.pet.nap();
                self.say(state, "Zzz...");
            }
            state.actions.push(ShellAction::SavePet);
        }
        if draw_button(ctx, Rect::new(inner.x + 3.0 * (c_w + c_gap), y, c_w, c_h), "Pet", None, false) {
            state.pet.pat();
            self.say(state, "Happy purrs!");
            state.actions.push(ShellAction::SavePet);
        }
        if draw_button(ctx, Rect::new(inner.x + 4.0 * (c_w + c_gap), y, c_w, c_h), "Customize", Some("tune"), false) {
            state.actions.push(ShellAction::OpenCustomizerAt("pet".into()));
        }
        y += c_h + ctx.s(12.0);

        // Quick calculator / command / reminder parser
        let run_w = ctx.s(64.0);
        let sub_cmd = draw_text_field(
            ctx,
            Rect::new(inner.x, y, inner.w - run_w - ctx.s(6.0), ctx.s(30.0)),
            &mut self.cmd_input,
            "pet_cmd_input",
        );
        let clk_cmd = draw_button(ctx, Rect::new(inner.right() - run_w, y, run_w, ctx.s(30.0)), "Run", None, false);
        if (sub_cmd || clk_cmd) && !self.cmd_input.text.trim().is_empty() {
            let raw = self.cmd_input.text.trim().to_string();
            if let Some((secs, text)) = parse_reminder(&raw) {
                state.pet.add_reminder(text.clone(), secs);
                self.say(state, format!("Reminder set: {text} in {secs}s"));
                state.actions.push(ShellAction::SavePet);
            } else if let Ok(val) = eval_math(raw.strip_prefix('=').unwrap_or(&raw)) {
                self.say(state, format!("= {val}"));
            } else {
                state.actions.push(ShellAction::RunShellCommand {
                    command: raw,
                    hold_terminal: false,
                });
                state.actions.push(ShellAction::ClosePanel(PanelId::PetHub));
            }
            self.cmd_input.clear();
        }
        y += ctx.s(38.0);

        // Reminders section
        let rem_card = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(110.0));
        draw_control_card(ctx, rem_card, 1, false);
        let r_in = rem_card.inset(ctx.s(12.0), ctx.s(10.0));

        draw_label(ctx, "REMINDERS", Rect::new(r_in.x, r_in.y, ctx.s(110.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Bold, TextAlign::CenterLeft, muted);
        if !self.status_line.is_empty() {
            draw_label(ctx, &self.status_line, Rect::new(r_in.x + ctx.s(100.0), r_in.y, r_in.w - ctx.s(100.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Medium, TextAlign::CenterRight, ctx.accent);
        }

        let add_y = r_in.y + ctx.s(22.0);
        let min_w = ctx.s(44.0);
        let add_w = ctx.s(54.0);
        let mins_total_w = min_w * 3.0 + ctx.s(8.0);
        let rfield_w = (r_in.w - mins_total_w - add_w - ctx.s(12.0)).max(80.0);
        let sub_rem = draw_text_field(ctx, Rect::new(r_in.x, add_y, rfield_w, ctx.s(30.0)), &mut self.reminder_input, "pet_rem_text");
        for (i, m) in [5u64, 15, 30].iter().enumerate() {
            let mr = Rect::new(r_in.x + rfield_w + ctx.s(6.0) + i as f32 * (min_w + ctx.s(4.0)), add_y, min_w, ctx.s(30.0));
            if draw_chip(ctx, mr, &format!("{m}m"), self.reminder_mins == *m) {
                self.reminder_mins = *m;
            }
        }
        let clk_rem = draw_button(ctx, Rect::new(r_in.right() - add_w, add_y, add_w, ctx.s(30.0)), "", Some("add"), false);
        if (sub_rem || clk_rem) && !self.reminder_input.text.trim().is_empty() {
            let txt = self.reminder_input.text.trim().to_string();
            state.pet.add_reminder(txt, self.reminder_mins * 60);
            self.reminder_input.clear();
            state.actions.push(ShellAction::SavePet);
        }

        let list_vp = Rect::new(r_in.x, add_y + ctx.s(38.0), r_in.w, (r_in.bottom() - (add_y + ctx.s(38.0))).max(30.0));
        self.scroll.update(list_vp, ctx.input);

        let now = now_ms();
        let row_h = ctx.s(30.0);
        let mut del_rem_id: Option<String> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, list_vp);
            if state.pet.reminders.is_empty() {
                draw_label(ctx, "No active reminders.", list_vp, ctx.s(11.5), FontWeight::Regular, TextAlign::Center, muted);
            } else {
                for (i, rem) in state.pet.reminders.iter().enumerate() {
                    let ry = list_vp.y + i as f32 * (row_h + ctx.s(4.0)) - self.scroll.offset;
                    if ry + row_h < list_vp.y || ry > list_vp.bottom() {
                        continue;
                    }
                    let rr = Rect::new(list_vp.x, ry, list_vp.w - ctx.s(6.0), row_h);
                    ctx.draw.fill_rounded_rect(rr, ctx.s(6.0), ctx.s(6.0), ctx.colors.role("surface_container_low"));
                    let rem_secs = rem.due_ms.saturating_sub(now) / 1000;
                    draw_label(
                        ctx,
                        &format!("{}  (in {})", rem.text, format_duration_mmss(rem_secs)),
                        Rect::new(rr.x + ctx.s(8.0), rr.y, (rr.w - ctx.s(36.0)).max(40.0), rr.h),
                        ctx.s(11.5),
                        FontWeight::Regular,
                        TextAlign::CenterLeft,
                        ink,
                    );
                    if draw_button(ctx, Rect::new(rr.right() - ctx.s(26.0), rr.y + ctx.s(2.0), ctx.s(24.0), rr.h - ctx.s(4.0)), "", Some("delete"), false) {
                        del_rem_id = Some(rem.id.clone());
                    }
                }
            }
        }
        self.scroll.content_height = (state.pet.reminders.len() as f32 * (row_h + ctx.s(4.0))).max(list_vp.h);
        draw_scrollbar(ctx, list_vp, &self.scroll);

        if let Some(id) = del_rem_id {
            state.pet.reminders.retain(|r| r.id != id);
            state.actions.push(ShellAction::SavePet);
        }
    }
}

fn draw_pet_portrait(
    ctx: &UiCtx<'_>,
    rect: Rect,
    species: PetSpecies,
    fur: &str,
    asleep: bool,
    anim_time: f32,
) {
    let (main_col, belly_col, ear_col) = match fur {
        "cream" => (
            Rgba::from_rgb_u8(244, 232, 210),
            Rgba::from_rgb_u8(255, 250, 240),
            Rgba::from_rgb_u8(236, 175, 178),
        ),
        "obsidian" => (
            Rgba::from_rgb_u8(46, 44, 54),
            Rgba::from_rgb_u8(88, 84, 98),
            Rgba::from_rgb_u8(204, 130, 150),
        ),
        "sakura" => (
            Rgba::from_rgb_u8(246, 206, 218),
            Rgba::from_rgb_u8(255, 240, 245),
            Rgba::from_rgb_u8(225, 125, 150),
        ),
        _ => match species {
            PetSpecies::Cat => (
                Rgba::from_rgb_u8(228, 178, 132),
                Rgba::from_rgb_u8(250, 238, 222),
                Rgba::from_rgb_u8(230, 152, 160),
            ),
            PetSpecies::Fox => (
                Rgba::from_rgb_u8(228, 128, 72),
                Rgba::from_rgb_u8(252, 242, 228),
                Rgba::from_rgb_u8(90, 56, 44),
            ),
            PetSpecies::Bunny => (
                Rgba::from_rgb_u8(168, 124, 92),
                Rgba::from_rgb_u8(226, 202, 178),
                Rgba::from_rgb_u8(140, 96, 70),
            ),
        },
    };

    let c = rect.center();
    let bob = if asleep { 0.0 } else { (anim_time * 2.8).sin() * 2.2 };
    let head_r = rect.w.min(rect.h) * 0.28;
    let hc = Point::new(c.x, c.y - head_r * 0.2 + bob);

    // Body
    let body = Rect::new(c.x - head_r * 0.95, hc.y + head_r * 0.55, head_r * 1.9, head_r * 1.15);
    ctx.draw.fill_rounded_rect(body, head_r * 0.65, head_r * 0.65, main_col);
    ctx.draw.fill_rounded_rect(
        Rect::new(c.x - head_r * 0.5, hc.y + head_r * 0.72, head_r, head_r * 0.7),
        head_r * 0.4,
        head_r * 0.4,
        belly_col,
    );

    // Ears
    match species {
        PetSpecies::Cat | PetSpecies::Fox => {
            for sign in [-1.0f32, 1.0] {
                let outer = [
                    Point::new(hc.x + sign * head_r * 0.85, hc.y - head_r * 0.25),
                    Point::new(hc.x + sign * head_r * 0.65, hc.y - head_r * 1.35),
                    Point::new(hc.x + sign * head_r * 0.15, hc.y - head_r * 0.72),
                ];
                ctx.draw.fill_polygon(&outer, main_col);
                let inner = [
                    Point::new(hc.x + sign * head_r * 0.72, hc.y - head_r * 0.38),
                    Point::new(hc.x + sign * head_r * 0.6, hc.y - head_r * 1.08),
                    Point::new(hc.x + sign * head_r * 0.28, hc.y - head_r * 0.66),
                ];
                ctx.draw.fill_polygon(&inner, ear_col);
            }
        }
        PetSpecies::Bunny => {
            // Capybara/round low-set ears
            for sign in [-1.0f32, 1.0] {
                ctx.draw.draw_circle(
                    Point::new(hc.x + sign * head_r * 0.78, hc.y - head_r * 0.68),
                    head_r * 0.28,
                    main_col,
                );
                ctx.draw.draw_circle(
                    Point::new(hc.x + sign * head_r * 0.78, hc.y - head_r * 0.68),
                    head_r * 0.15,
                    ear_col,
                );
            }
        }
    }

    // Head
    ctx.draw.draw_circle(hc, head_r, main_col);
    let eye_col = Rgba::from_rgb_u8(28, 24, 32);
    for sign in [-1.0f32, 1.0] {
        let ex = hc.x + sign * head_r * 0.36;
        let ey = hc.y - head_r * 0.08;
        if asleep {
            ctx.draw.draw_line(Point::new(ex - 4.0, ey), Point::new(ex + 4.0, ey), eye_col, 1.6);
        } else {
            ctx.draw.draw_circle(Point::new(ex, ey), head_r * 0.12, eye_col);
            ctx.draw.draw_circle(Point::new(ex - 1.2, ey - 1.2), head_r * 0.04, Rgba::WHITE);
        }
    }
    ctx.draw.draw_circle(Point::new(hc.x, hc.y + head_r * 0.16), head_r * 0.1, Rgba::from_rgb_u8(230, 118, 134));
}

pub struct PetBubbleView;

impl Default for PetBubbleView {
    fn default() -> Self {
        Self::new()
    }
}

impl PetBubbleView {
    pub fn new() -> Self {
        Self
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let Some(until) = state.pet_bubble_until else {
            return;
        };
        if Instant::now() >= until || state.pet_bubble_text.trim().is_empty() || state.is_open(PanelId::PetHub) {
            return;
        }

        let (top, bottom, left, right) = state.reserve_insets();
        let bw = ctx.s(260.0).min((state.screen_w - left - right - 24.0).max(160.0));
        let bh = ctx.s(64.0);
        let (bx, by) = match state.bar_layout.edge {
            qs_core::config::ScreenEdge::Bottom => (
                (state.screen_w * 0.5 - bw * 0.5).max(left + 12.0),
                state.screen_h - bottom - bh - ctx.s(14.0),
            ),
            qs_core::config::ScreenEdge::Left => (left + ctx.s(14.0), state.screen_h * 0.45),
            qs_core::config::ScreenEdge::Right => (state.screen_w - right - bw - ctx.s(14.0), state.screen_h * 0.45),
            qs_core::config::ScreenEdge::Top => (
                (state.screen_w * 0.5 - bw * 0.5).max(left + 12.0),
                top + ctx.s(14.0),
            ),
        };
        let bubble = Rect::new(bx, by, bw, bh);
        draw_control_card(ctx, bubble, 0, true);

        // Speech tail pointing toward the pet/bar
        let tail_center_x = bubble.center().x;
        let tail_pts = match state.bar_layout.edge {
            qs_core::config::ScreenEdge::Bottom => [
                Point::new(tail_center_x - 8.0, bubble.bottom() - 1.0),
                Point::new(tail_center_x + 8.0, bubble.bottom() - 1.0),
                Point::new(tail_center_x, bubble.bottom() + 9.0),
            ],
            _ => [
                Point::new(tail_center_x - 8.0, bubble.y + 1.0),
                Point::new(tail_center_x + 8.0, bubble.y + 1.0),
                Point::new(tail_center_x, bubble.y - 9.0),
            ],
        };
        ctx.draw.fill_polygon(&tail_pts, ctx.accent.with_alpha(0.32));

        draw_wrapped(
            ctx,
            &format!("{}: {}", state.pet.name, state.pet_bubble_text),
            bubble.inset(ctx.s(12.0), ctx.s(8.0)),
            ctx.s(12.0),
            FontWeight::Medium,
            TextAlign::Center,
            panel_ink(ctx),
        );

        if ctx.input.clicked(bubble) {
            state.pet_bubble_until = None;
            state.pet_bubble_text.clear();
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_days_and_leap_years_match_gregorian_rules() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2025, 2), 28);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        // 2026-01-01 was a Thursday -> Monday-based offset is 3 (Mon=0, Tue=1, Wed=2, Thu=3)
        assert_eq!(first_weekday_monday_offset(2026, 1), 3);
        let cells = month_grid_cells(2026, 1);
        assert_eq!(cells.len() % 7, 0);
        assert_eq!(cells[0], None);
        assert_eq!(cells[3], Some(1));
        assert_eq!(cells[3 + 30], Some(31));
    }

    #[test]
    fn gh_timer_tick_counts_down_and_emits_notification_at_zero() {
        let mut view = GhPopoutView::new();
        let mut state = ShellState::new(1366.0, 768.0);
        view.timer_msg_input.set_text("Pomodoro done!");
        view.start_preset(1);
        assert!(view.timer_running);
        assert_eq!(view.timer_remaining_secs, 60);

        view.advance_timer_secs(25, &mut state);
        assert_eq!(view.timer_remaining_secs, 35);
        assert!(view.timer_running);
        assert!(!view.timer_finished);

        view.advance_timer_secs(35, &mut state);
        assert_eq!(view.timer_remaining_secs, 0);
        assert!(!view.timer_running);
        assert!(view.timer_finished);
        assert!(state.actions.iter().any(|a| matches!(
            a,
            ShellAction::Notify { title, body, .. }
            if title == "Focus Timer Done" && body == "Pomodoro done!"
        )));
    }

    #[test]
    fn clipboard_emoji_paging_culls_to_viewport_window() {
        let (first, end) = visible_grid_row_range(0.0, 300.0, 40.0, 2225);
        assert_eq!(first, 0);
        assert!(end <= 10);

        let (first2, end2) = visible_grid_row_range(4000.0, 300.0, 40.0, 2225);
        assert_eq!(first2, 100);
        assert!(end2 <= 110);
        assert_eq!(visible_grid_row_range(0.0, 300.0, 40.0, 0), (0, 0));
    }

    #[test]
    fn screenshot_undo_redo_and_png_encoding_work() {
        let mut ed = ScreenshotEditorView::new();
        ed.img_w = 4;
        ed.img_h = 4;
        ed.source_pbgra = Some(vec![255u8; 4 * 4 * 4]);

        let id1 = ed.add_annotation(Annotation {
            id: 0,
            shape: MarkShape::Rect(Rect::new(0.0, 0.0, 3.0, 3.0)),
            color: Rgba::from_rgb_u8(255, 0, 0),
            stroke_width: 1.0,
            filled: true,
        });
        assert_eq!(ed.annotations.len(), 1);
        assert_eq!(ed.annotations[0].id, id1);

        assert!(ed.undo());
        assert!(ed.annotations.is_empty());
        assert!(!ed.undo());

        assert!(ed.redo());
        assert_eq!(ed.annotations.len(), 1);
        let (w, h, bgra) = ed.rasterize_output().unwrap();
        assert_eq!((w, h), (4, 4));
        let png = encode_rgba_png(w, h, &pbgra_to_rgba(&bgra));
        assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert!(png.windows(4).any(|w| w == b"IHDR"));
        assert!(png.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn qr_matrix_generation_produces_valid_finders_and_sizing() {
        let short = encode_qr_matrix(b"https://quickshell.local").expect("v2 QR");
        assert_eq!(short.size, 25);
        assert_eq!(short.modules.len(), 25 * 25);
        // Top-left finder corners and center must be dark
        assert!(short.get(0, 0));
        assert!(short.get(6, 0));
        assert!(short.get(0, 6));
        assert!(short.get(3, 3));
        assert!(!short.get(1, 1));
        // Top-right finder
        assert!(short.get(short.size - 1, 0));
        assert!(short.get(short.size - 4, 3));
        // Bottom-left finder
        assert!(short.get(0, short.size - 1));
        assert!(short.get(3, short.size - 4));
        // Dark module above bottom-left separator
        assert!(short.get(8, short.size - 8));

        let long_url = b"http://192.168.1.105:51234/edited_20261229_screenshot_capture_long_name.png";
        let qr = encode_qr_matrix(long_url).expect("v4/v5 QR");
        assert!(qr.size >= 33);
    }

    #[test]
    fn pet_due_reminders_trigger_toast_and_bubble() {
        let mut hub = PetHubView::new();
        let mut state = ShellState::new(1366.0, 768.0);
        state.pet.reminders.push(qs_core::pet::PetReminder {
            id: "due1".into(),
            text: "Drink water".into(),
            due_ms: 1,
        });
        hub.check_due_reminders(&mut state);
        assert!(state.pet.reminders.is_empty());
        assert_eq!(state.pet_bubble_text, "Drink water");
        assert!(state.pet_bubble_until.is_some());
        assert!(state.actions.iter().any(|a| matches!(
            a,
            ShellAction::Notify { body, .. } if body == "Drink water"
        )));
    }
}
