// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive 3-design Wallpaper Picker (`Deck` / `Fan` / `Carousel`),
//! 4 sources (`Local` / `Favorites` / `Wallhaven` / `Workshop`),
//! `SpectrumRibbon`, `PickerSettings` popover (scheme variant, polarity, contrast, folder rescan),
//! and non-blocking `mpsc` thumbnail, search, download, and Material You palette workers.
//!
//! Ported from `modules/wallpaper/Wallpaper.qml`, `SwatchCard.qml`, `FanHub.qml`,
//! `FanWedge.qml`, `CarouselCard.qml`, `SpectrumRibbon.qml`, and `PickerSettings.qml` (`dhrruvsharma/shell`).

use super::preserve_aspect_crop_src_rect;
use crate::kit::{
    draw_button, draw_progress_bar, draw_slider, draw_tab_bar, draw_text_field, draw_toggle,
    theme_chrome, AxisClipGuard, TextInputState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::{ease_out_cubic, Spring};
use qs_core::color::{Colors, Rgba};
use qs_core::config::save_json;
use qs_core::matugen::{generate_scheme, SchemeKind, ThemeMode};
use qs_render::{DrawCtx, FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_services::palette_worker::{
    decode_wallpaper_rgba, is_video_path, PalettePriority, PaletteRequestSpec, WallpaperPalette,
};
use qs_services::wallhaven::{
    scan_local_workshop, SteamWorkshopItem, SteamWorkshopQuery, WallhavenClient, WallhavenQuery,
    WallhavenWallpaper, WorkshopWallpaper,
};
use std::collections::HashSet;
use std::f32::consts::PI;
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BRUSH_PROPERTIES, D2D1_ELLIPSE,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, ID2D1Geometry,
};

const SEARCH_FOCUS_ID: &str = "wp-search";
const WH_KEY_FOCUS_ID: &str = "wp-wh-key";
const CONTRAST_DRAG_ID: &str = "wp-contrast";
const MAX_UPLOADS_PER_FRAME: usize = 3;

// ── Public Enums ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PickerDesign {
    #[default]
    Deck,
    Fan,
    Carousel,
}

impl PickerDesign {
    pub const ALL: [Self; 3] = [Self::Deck, Self::Fan, Self::Carousel];

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fan" => Self::Fan,
            "carousel" => Self::Carousel,
            _ => Self::Deck,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Deck => "deck",
            Self::Fan => "fan",
            Self::Carousel => "carousel",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Deck => "Deck",
            Self::Fan => "Fan",
            Self::Carousel => "Carousel",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Deck => Self::Fan,
            Self::Fan => Self::Carousel,
            Self::Carousel => Self::Deck,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PickerSource {
    #[default]
    Local,
    Favorites,
    Wallhaven,
    Workshop,
}

impl PickerSource {
    pub const ALL: [Self; 4] = [
        Self::Local,
        Self::Favorites,
        Self::Wallhaven,
        Self::Workshop,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Favorites => "Favorites",
            Self::Wallhaven => "Wallhaven",
            Self::Workshop => "Workshop",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Local => "wallpaper",
            Self::Favorites => "home",
            Self::Wallhaven => "public",
            Self::Workshop => "folder",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Local => Self::Favorites,
            Self::Favorites => Self::Wallhaven,
            Self::Wallhaven => Self::Workshop,
            Self::Workshop => Self::Local,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum LocalSort {
    #[default]
    Name,
    Color,
    Newest,
}

impl LocalSort {
    const ALL: [Self; 3] = [Self::Name, Self::Color, Self::Newest];

    const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Color => "Color",
            Self::Newest => "Newest",
        }
    }
}

// ── Unified Picker Entry ─────────────────────────────────────────────────────

#[derive(Debug, Clone)]
struct PickerEntry {
    id: String,
    fav_key: String,
    title: String,
    meta: String,
    thumb_key: String,
    local_path: Option<PathBuf>,
    preview_path: Option<PathBuf>,
    remote_thumb_url: Option<String>,
    remote_full_url: Option<String>,
    wallhaven_item: Option<WallhavenWallpaper>,
    workshop_id: Option<String>,
    swatch_colors: Vec<Rgba>,
    palette: Option<WallpaperPalette>,
    is_video: bool,
    is_active: bool,
    is_fav: bool,
    #[allow(dead_code)]
    is_saved: bool,
}

// ── Background Worker Messages ───────────────────────────────────────────────

enum ThumbReq {
    LocalFile {
        key: String,
        path: PathBuf,
        max_dim: u32,
    },
    RemoteUrl {
        key: String,
        url: String,
        cache_path: PathBuf,
    },
}

enum ThumbMsg {
    Ready { key: String, bmp_bytes: Vec<u8> },
    Failed { key: String },
}

enum SearchReq {
    Wallhaven {
        query: WallhavenQuery,
        append: bool,
    },
    Workshop {
        api_key: String,
        query: SteamWorkshopQuery,
    },
}

enum SearchMsg {
    Wallhaven {
        items: Vec<WallhavenWallpaper>,
        last_page: u32,
        page: u32,
        append: bool,
        error: Option<String>,
    },
    Workshop {
        local: Vec<WorkshopWallpaper>,
        remote: Vec<SteamWorkshopItem>,
        error: Option<String>,
    },
}

struct DownloadReq {
    id: String,
    url: String,
    dest_path: PathBuf,
}

enum DownloadMsg {
    Progress { id: String, frac: f32 },
    Finished { #[allow(dead_code)] id: String, path: PathBuf },
    Failed { #[allow(dead_code)] id: String, error: String },
}

// ── WallpaperPickerView ──────────────────────────────────────────────────────

pub struct WallpaperPickerView {
    was_open: bool,
    open_anim: f32,
    deal_anim: f32,
    design: PickerDesign,
    source: PickerSource,
    sort: LocalSort,
    search: TextInputState,
    wh_key_input: TextInputState,
    settings_open: bool,
    peek_kept: bool,
    peek_anim: f32,

    pos: Spring,
    current_idx: usize,
    shine_phase: f32,

    // Fan hub placement (fraction of viewport, synced to SettingsConfig)
    hub_frac_x: f32,
    hub_frac_y: f32,
    hub_dragging: bool,
    hub_spin: f32,
    fan_drag_active: bool,
    fan_drag_start_y: f32,
    fan_drag_start_pos: f32,

    // Wallhaven / Workshop state
    wh_page: u32,
    wh_last_page: u32,
    wh_fetching: bool,
    wh_error: String,
    ws_local: Vec<WorkshopWallpaper>,
    ws_remote: Vec<SteamWorkshopItem>,
    ws_fetching: bool,
    ws_scanned_once: bool,

    // Active download state
    downloading_id: Option<String>,
    download_progress: f32,

    // Active wallpaper path cache
    current_wallpaper_path: Option<PathBuf>,
    last_checked_pointer_frame: u64,

    // Background worker channels
    thumb_tx: Option<Sender<ThumbReq>>,
    thumb_rx: Option<Receiver<ThumbMsg>>,
    thumb_in_flight: HashSet<String>,
    thumb_failed: HashSet<String>,

    search_tx: Option<Sender<SearchReq>>,
    search_rx: Option<Receiver<SearchMsg>>,

    dl_tx: Option<Sender<DownloadReq>>,
    dl_rx: Option<Receiver<DownloadMsg>>,

    palette_tx: Sender<WallpaperPalette>,
    palette_rx: Receiver<WallpaperPalette>,
    palette_queued: HashSet<String>,
}

impl Default for WallpaperPickerView {
    fn default() -> Self {
        Self::new()
    }
}

impl WallpaperPickerView {
    pub fn new() -> Self {
        let (palette_tx, palette_rx) = mpsc::channel();
        Self {
            was_open: false,
            open_anim: 0.0,
            deal_anim: 0.0,
            design: PickerDesign::Deck,
            source: PickerSource::Local,
            sort: LocalSort::Name,
            search: TextInputState::with_placeholder("Filter or press Enter to search online..."),
            wh_key_input: TextInputState::with_placeholder("Wallhaven API key (optional)"),
            settings_open: false,
            peek_kept: false,
            peek_anim: 0.0,
            pos: Spring::new(0.0, 220.0, 24.0),
            current_idx: 0,
            shine_phase: -0.3,
            hub_frac_x: 1.0,
            hub_frac_y: 0.5,
            hub_dragging: false,
            hub_spin: 0.0,
            fan_drag_active: false,
            fan_drag_start_y: 0.0,
            fan_drag_start_pos: 0.0,
            wh_page: 1,
            wh_last_page: 1,
            wh_fetching: false,
            wh_error: String::new(),
            ws_local: Vec::new(),
            ws_remote: Vec::new(),
            ws_fetching: false,
            ws_scanned_once: false,
            downloading_id: None,
            download_progress: 0.0,
            current_wallpaper_path: None,
            last_checked_pointer_frame: 0,
            thumb_tx: None,
            thumb_rx: None,
            thumb_in_flight: HashSet::new(),
            thumb_failed: HashSet::new(),
            search_tx: None,
            search_rx: None,
            dl_tx: None,
            dl_rx: None,
            palette_tx,
            palette_rx,
            palette_queued: HashSet::new(),
        }
    }

    pub fn is_animating(&self, state: &ShellState) -> bool {
        let open = state.is_open(PanelId::Wallpaper);
        let open_target = if open { 1.0 } else { 0.0 };
        let peek_target = if self.peek_kept { 1.0 } else { 0.0 };
        (self.open_anim - open_target).abs() > 0.005
            || (open
                && ((self.deal_anim - 1.0).abs() > 0.005
                    || (self.peek_anim - peek_target).abs() > 0.005
                    || !self.pos.is_settled()
                    || self.wh_fetching
                    || self.ws_fetching
                    || self.downloading_id.is_some()))
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(ctx, state);

        let open = state.is_open(PanelId::Wallpaper);
        if open && !self.was_open {
            self.design = PickerDesign::from_str(&state.settings.wallpaper_picker_design);
            self.hub_frac_x = state.settings.wallpaper_fan_hub_x;
            self.hub_frac_y = state.settings.wallpaper_fan_hub_y;
            self.wh_key_input.set_text(&state.settings.wallhaven_api_key);
            self.wh_key_input.masked = true;
            self.settings_open = false;
            self.peek_kept = false;
            self.deal_anim = 0.0;
            self.refresh_active_wallpaper_path(state);
            if state.local_wallpapers.is_empty() {
                rescan_local_wallpapers(state);
            }
            if !self.ws_scanned_once {
                self.ws_scanned_once = true;
                self.trigger_workshop_search(state);
            }
            // Jump cleanly to current wallpaper on open
            let entries = self.build_entries(state);
            if let Some(pos_idx) = entries.iter().position(|e| e.is_active) {
                self.current_idx = pos_idx;
                self.pos.snap(pos_idx as f32);
            } else {
                self.current_idx = 0;
                self.pos.snap(0.0);
            }
        }
        self.was_open = open;

        let dt = ctx.input.dt.clamp(0.001, 0.05);
        if open {
            self.open_anim = (self.open_anim + dt * 5.0).min(1.0);
            self.deal_anim = (self.deal_anim + dt * 3.4).min(1.0);
        } else {
            self.open_anim = (self.open_anim - dt * 5.5).max(0.0);
            self.deal_anim = (self.deal_anim - dt * 5.5).max(0.0);
        }

        if self.open_anim <= 0.001 && !open {
            return;
        }

        let peek_target = if self.peek_kept { 1.0 } else { 0.0 };
        self.peek_anim += (peek_target - self.peek_anim) * (dt * 10.0).clamp(0.02, 1.0);
        self.shine_phase = ((ctx.input.now_secs * 0.45) % 1.8) as f32 - 0.4;

        let sw = ctx.input.viewport_w.max(360.0);
        let sh = ctx.input.viewport_h.max(260.0);
        let u = (sw / 1366.0).min(sh / 768.0).clamp(0.65, 1.35);
        let (ins_t, ins_b, ins_l, ins_r) = state.reserve_insets();

        // Periodically refresh current wallpaper pointer
        if self.last_checked_pointer_frame % 20 == 0 {
            self.refresh_active_wallpaper_path(state);
        }
        self.last_checked_pointer_frame = self.last_checked_pointer_frame.wrapping_add(1);

        let entries = self.build_entries(state);
        let count = entries.len();
        if count > 0 {
            self.current_idx = self.current_idx.min(count - 1);
            if self.pos.target > (count - 1) as f32 {
                self.pos.set_target((count - 1) as f32);
            }
        } else {
            self.current_idx = 0;
            self.pos.snap(0.0);
        }
        self.pos.step(dt);

        // Request thumbnails & palettes for visible neighborhood around current_idx
        self.enqueue_visible_assets(state, &entries);

        let active_entry = entries.get(self.current_idx);
        let try_accent = active_entry
            .and_then(|e| e.swatch_colors.first().copied())
            .unwrap_or(ctx.accent);

        let open_alpha = ease_out_cubic(self.open_anim);
        let ui_alpha = open_alpha * (1.0 - self.peek_anim * 0.92);

        // 1. Fullscreen live preview backdrop
        self.draw_fullscreen_backdrop(ctx, active_entry, sw, sh, open_alpha, self.peek_anim);

        // 2. Design geometry: Deck / Fan / Carousel
        let mut clicked_apply: Option<PickerEntry> = None;
        let mut close_req = false;
        let header_h = 56.0 * u;
        let header_rect = Rect::new(
            ins_l + 20.0 * u,
            ins_t + 14.0 * u,
            (sw - ins_l - ins_r - 40.0 * u).max(280.0),
            header_h,
        );

        match self.design {
            PickerDesign::Deck => {
                if let Some(applied) = self.render_deck(
                    ctx,
                    state,
                    &entries,
                    sw,
                    sh,
                    u,
                    ui_alpha,
                    try_accent,
                    open,
                ) {
                    clicked_apply = Some(applied);
                }
            }
            PickerDesign::Fan => {
                if let Some(applied) = self.render_fan(
                    ctx,
                    state,
                    &entries,
                    sw,
                    sh,
                    u,
                    open_alpha,
                    try_accent,
                    open,
                ) {
                    clicked_apply = Some(applied);
                }
            }
            PickerDesign::Carousel => {
                if let Some(applied) = self.render_carousel(
                    ctx,
                    state,
                    &entries,
                    sw,
                    sh,
                    u,
                    ui_alpha,
                    try_accent,
                    open,
                ) {
                    clicked_apply = Some(applied);
                }
            }
        }

        // 3. Header toolbar + SpectrumRibbon (fades out when peeking)
        let mut header_interacted = ctx.input.hovered(header_rect);
        if ui_alpha > 0.04 {
            let ribbon_rect = Rect::new(
                header_rect.x + 12.0 * u,
                header_rect.bottom() + 8.0 * u,
                (header_rect.w - 24.0 * u).max(160.0),
                24.0 * u,
            );
            header_interacted |= ctx.input.hovered(ribbon_rect);
            self.render_header(ctx, state, header_rect, u, ui_alpha, try_accent, open);
            if matches!(self.source, PickerSource::Local | PickerSource::Favorites) && count > 1 {
                self.render_spectrum_ribbon(ctx, &entries, ribbon_rect, u, ui_alpha, try_accent, open);
            }
        }

        // 4. PickerSettings Popover
        let settings_rect = Rect::new(
            (header_rect.right() - 440.0 * u).max(ins_l + 16.0 * u),
            header_rect.bottom() + 10.0 * u,
            (440.0 * u).min(sw - ins_l - ins_r - 32.0 * u),
            (470.0 * u).min(sh - ins_t - ins_b - 90.0 * u),
        );
        if self.settings_open {
            header_interacted |= ctx.input.hovered(settings_rect);
            self.render_settings_popover(ctx, state, settings_rect, u, open_alpha, try_accent, open);
        }

        // 5. Keyboard shortcuts
        let search_focused = ctx.active_focus.as_deref() == Some(SEARCH_FOCUS_ID)
            || ctx.active_focus.as_deref() == Some(WH_KEY_FOCUS_ID);

        if open {
            if ctx.input.key_pressed(0x1B) {
                if self.settings_open {
                    self.settings_open = false;
                } else if search_focused {
                    *ctx.active_focus = None;
                } else {
                    close_req = true;
                }
            } else if !search_focused {
                if ctx.input.key_pressed(b'D' as u16) {
                    self.cycle_design(state);
                } else if ctx.input.key_pressed(b'F' as u16) {
                    if let Some(e) = entries.get(self.current_idx) {
                        toggle_favorite(state, &e.fav_key);
                    }
                } else if ctx.input.key_pressed(b'R' as u16) && count > 1 {
                    let jump = ((ctx.input.now_secs * 1000.0) as usize % (count - 1)) + 1;
                    self.go_to((self.current_idx + jump) % count, count);
                } else if ctx.input.key_pressed(b'S' as u16)
                    && matches!(self.source, PickerSource::Local | PickerSource::Favorites)
                {
                    let idx = LocalSort::ALL
                        .iter()
                        .position(|s| *s == self.sort)
                        .unwrap_or(0);
                    self.sort = LocalSort::ALL[(idx + 1) % LocalSort::ALL.len()];
                } else if ctx.input.key_pressed(0x20) {
                    self.peek_kept = !self.peek_kept;
                } else if ctx.input.key_pressed(0x09) && !ctx.input.ctrl {
                    self.switch_source(state, self.source.next());
                } else if ctx.input.key_pressed(0xBF) {
                    *ctx.active_focus = Some(SEARCH_FOCUS_ID.to_string());
                } else if count > 0 {
                    if ctx.input.key_pressed(0x25) || ctx.input.key_pressed(0x26) {
                        self.step(-1, count);
                    } else if ctx.input.key_pressed(0x27) || ctx.input.key_pressed(0x28) {
                        self.step(1, count);
                    } else if ctx.input.key_pressed(0x21) {
                        self.step(-5, count);
                    } else if ctx.input.key_pressed(0x22) {
                        self.step(5, count);
                    } else if ctx.input.key_pressed(0x24) {
                        self.go_to(0, count);
                    } else if ctx.input.key_pressed(0x23) {
                        self.go_to(count - 1, count);
                    } else if ctx.input.key_pressed(0x0D) {
                        if let Some(e) = entries.get(self.current_idx) {
                            clicked_apply = Some(e.clone());
                        }
                    }
                }
            } else if ctx.input.ctrl && ctx.input.key_pressed(b'D' as u16) {
                self.cycle_design(state);
            }
        }

        // Scroll wheel navigates cards unless hovering settings
        if open && !self.settings_open && count > 0 && ctx.input.wheel_delta.abs() > 0.01 {
            let dir = if ctx.input.wheel_delta > 0.0 { -1 } else { 1 };
            self.step(dir, count);
        }

        // Prefetch next Wallhaven page near end of list
        if open
            && self.source == PickerSource::Wallhaven
            && !self.wh_fetching
            && count > 0
            && self.current_idx + 4 >= count
            && self.wh_page < self.wh_last_page
        {
            self.trigger_wallhaven_search(state, self.wh_page + 1, true);
        }

        // Apply chosen wallpaper (local immediately, Wallhaven downloads off-thread!)
        if let Some(entry) = clicked_apply {
            self.apply_entry(state, &entry);
        }

        // Blur search when clicking elsewhere
        if open && ctx.input.left_pressed && !header_interacted {
            *ctx.active_focus = None;
        }

        if close_req && open {
            state.actions.push(ShellAction::ClosePanel(PanelId::Wallpaper));
        }
    }

    // ── Header & Spectrum Ribbon ─────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_header(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        rect: Rect,
        u: f32,
        alpha: f32,
        accent: Rgba,
        open: bool,
    ) {
        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").with_alpha(0.88 * alpha),
            16.0 * u,
        );
        let _ = qs_render::draw_chrome_frame(ctx.draw, rect, &chrome);

        let pad = 10.0 * u;
        let btn_h = rect.h - pad * 1.4;
        let btn_y = rect.y + (rect.h - btn_h) * 0.5;

        // Source tabs on left
        let tab_w = (408.0 * u).min(rect.w * 0.42);
        let tabs_r = Rect::new(rect.x + pad, btn_y, tab_w, btn_h);
        let tabs = [
            ("Local", "wallpaper"),
            ("Favs", "home"),
            ("Wallhaven", "public"),
            ("Workshop", "folder"),
        ];
        let cur_tab = PickerSource::ALL
            .iter()
            .position(|s| *s == self.source)
            .unwrap_or(0);
        if let Some(picked) = draw_tab_bar(ctx, tabs_r, &tabs, cur_tab) {
            if open {
                self.switch_source(state, PickerSource::ALL[picked]);
            }
        }

        // Search field in center
        let right_controls_w = 278.0 * u;
        let search_x = tabs_r.right() + 10.0 * u;
        let search_w = (rect.right() - right_controls_w - search_x - 10.0 * u).max(110.0 * u);
        let search_r = Rect::new(search_x, btn_y, search_w, btn_h);
        if draw_text_field(ctx, search_r, &mut self.search, SEARCH_FOCUS_ID) && open {
            match self.source {
                PickerSource::Wallhaven => self.trigger_wallhaven_search(state, 1, false),
                PickerSource::Workshop => self.trigger_workshop_search(state),
                _ => {}
            }
        }

        // Right toolbar controls: Sort (local) or Fetch (online), Design switcher, Fav heart, Peek, Settings gear
        let mut rx = search_r.right() + 8.0 * u;

        if matches!(self.source, PickerSource::Local | PickerSource::Favorites) {
            let sort_w = 72.0 * u;
            let sort_r = Rect::new(rx, btn_y, sort_w, btn_h);
            if open && draw_button(ctx, sort_r, self.sort.label(), None, false) {
                let idx = LocalSort::ALL
                    .iter()
                    .position(|s| *s == self.sort)
                    .unwrap_or(0);
                self.sort = LocalSort::ALL[(idx + 1) % LocalSort::ALL.len()];
            }
            rx += sort_w + 6.0 * u;
        } else {
            let go_w = 72.0 * u;
            let go_r = Rect::new(rx, btn_y, go_w, btn_h);
            let fetching = self.wh_fetching || self.ws_fetching;
            if open && draw_button(ctx, go_r, if fetching { "..." } else { "Search" }, Some("search"), fetching) {
                match self.source {
                    PickerSource::Wallhaven => self.trigger_wallhaven_search(state, 1, false),
                    PickerSource::Workshop => self.trigger_workshop_search(state),
                    _ => {}
                }
            }
            rx += go_w + 6.0 * u;
        }

        // Design switcher
        let des_w = 78.0 * u;
        let des_r = Rect::new(rx, btn_y, des_w, btn_h);
        if open && draw_button(ctx, des_r, self.design.label(), Some("dashboard"), false) {
            self.cycle_design(state);
        }
        rx += des_w + 6.0 * u;

        // Peek toggle
        let icon_btn_w = 34.0 * u;
        let peek_r = Rect::new(rx, btn_y, icon_btn_w, btn_h);
        if open && draw_button(ctx, peek_r, "", Some("brightness_high"), self.peek_kept) {
            self.peek_kept = !self.peek_kept;
        }
        rx += icon_btn_w + 6.0 * u;

        // Settings gear
        let gear_r = Rect::new(rx, btn_y, icon_btn_w, btn_h);
        if open && draw_button(ctx, gear_r, "", Some("settings"), self.settings_open) {
            self.settings_open = !self.settings_open;
        }

        // Close button
        let close_r = Rect::new(
            (rect.right() - pad - icon_btn_w).max(gear_r.right() + 4.0),
            btn_y,
            icon_btn_w,
            btn_h,
        );
        if open && draw_button(ctx, close_r, "", Some("close"), false) {
            state.actions.push(ShellAction::ClosePanel(PanelId::Wallpaper));
        }

        let _ = accent;
    }

    #[allow(clippy::too_many_arguments)]
    fn render_spectrum_ribbon(
        &mut self,
        ctx: &mut UiCtx<'_>,
        entries: &[PickerEntry],
        rect: Rect,
        u: f32,
        alpha: f32,
        accent: Rgba,
        open: bool,
    ) {
        let count = entries.len();
        if count == 0 || rect.w <= 8.0 {
            return;
        }
        let seg = rect.w / count as f32;
        let track_h = if ctx.input.hovered(rect) { 11.0 * u } else { 7.0 * u };
        let track_y = rect.y + (rect.h - track_h) * 0.5;
        let fallback = ctx.colors.role("on_surface").with_alpha(0.16 * alpha);

        for (i, e) in entries.iter().enumerate() {
            let col = e
                .swatch_colors
                .first()
                .map(|c| c.with_alpha(alpha))
                .unwrap_or(fallback);
            let sr = Rect::new(rect.x + i as f32 * seg, track_y, seg + 0.8, track_h);
            ctx.draw.fill_rect(sr, col);
            if e.is_fav {
                ctx.draw.fill_circle_dot(
                    Point::new(sr.center().x, track_y - 3.5 * u),
                    1.6 * u,
                    Rgba::from_rgb_u8(255, 122, 147).with_alpha(alpha),
                );
            }
            if e.is_active {
                ctx.draw.fill_circle_dot(
                    Point::new(sr.center().x, track_y + track_h + 4.0 * u),
                    2.0 * u,
                    ctx.colors.role("on_surface").with_alpha(alpha),
                );
            }
        }

        // Active marker
        let cur_x = rect.x + (self.pos.value + 0.5) * seg;
        let marker_r = Rect::new(
            cur_x - 2.5 * u,
            track_y - 4.0 * u,
            5.0 * u,
            track_h + 8.0 * u,
        );
        ctx.draw
            .fill_rounded_rect(marker_r, 2.5 * u, 2.5 * u, accent.with_alpha(alpha));

        // Click / drag scrub
        if open && ctx.input.hovered(rect) && (ctx.input.left_pressed || ctx.input.left_down) {
            let frac = ((ctx.input.mouse_x - rect.x) / rect.w.max(1.0)).clamp(0.0, 0.9999);
            let idx = (frac * count as f32) as usize;
            self.go_to(idx, count);
        }
    }

    // ── Fullscreen Backdrop ──────────────────────────────────────────────────

    fn draw_fullscreen_backdrop(
        &mut self,
        ctx: &mut UiCtx<'_>,
        entry: Option<&PickerEntry>,
        sw: f32,
        sh: f32,
        open_alpha: f32,
        peek: f32,
    ) {
        let full = Rect::new(0.0, 0.0, sw, sh);
        ctx.draw
            .fill_rect(full, ctx.colors.role("scrim").set_alpha(0.86 * open_alpha));

        if let Some(e) = entry {
            if let Some(cached) = ctx.bitmaps.get(&e.thumb_key) {
                let src = preserve_aspect_crop_src_rect(cached.width, cached.height, sw, sh);
                ctx.draw.draw_bitmap(&cached.bitmap, full, Some(src), open_alpha);
            }
        }

        // Subtle dark veil while browsing, lifting cleanly when peeking
        let veil = (0.38 * (1.0 - peek)).clamp(0.0, 0.5) * open_alpha;
        if veil > 0.005 {
            ctx.draw
                .fill_rect(full, Rgba::new(0.04, 0.04, 0.06, veil));
        }
    }

    // ── Design 1: Deck of Swatch Cards ───────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_deck(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        entries: &[PickerEntry],
        sw: f32,
        sh: f32,
        u: f32,
        alpha: f32,
        accent: Rgba,
        open: bool,
    ) -> Option<PickerEntry> {
        let count = entries.len();
        if count == 0 {
            self.draw_empty_state(ctx, sw, sh, u, alpha);
            return None;
        }

        let deal = ease_out_cubic(self.deal_anim);
        let card_w = (206.0 * u).clamp(130.0, 260.0);
        let thumb_h = ((card_w - 16.0 * u) * 10.0 / 16.0).round();
        let chip_h = 20.0 * u;
        let card_h = 8.0 * u + thumb_h + 8.0 * u + chip_h * 5.0 + 48.0 * u;
        let pivot_x = sw * 0.5;
        let pivot_y = sh + 1650.0 * u;
        let hand_r = pivot_y - (sh - 175.0 * u);
        let lift = 56.0 * u;
        let step1 = 200.0 * u / hand_r.max(1.0);
        let step_n = 128.0 * u / hand_r.max(1.0);

        let side = 6isize;
        let center_i = self.pos.value.round() as isize;

        // Paint outer cards back-to-front so front card sits crisp on top
        let mut offsets: Vec<isize> = (-side..=side).collect();
        offsets.sort_by_key(|d| -d.abs());

        let mut clicked_card: Option<usize> = None;
        let mut fav_toggle_key: Option<String> = None;
        let mut apply_entry: Option<PickerEntry> = None;

        for d in offsets {
            let idx_isize = center_i + d;
            if idx_isize < 0 || idx_isize >= count as isize {
                continue;
            }
            let idx = idx_isize as usize;
            let entry = &entries[idx];
            let delta = idx as f32 - self.pos.value;
            let abs_d = delta.abs();
            let front = (1.0 - abs_d).clamp(0.0, 1.0);

            let angle = if abs_d <= 1.0 {
                delta * step1
            } else {
                delta.signum() * (step1 + (abs_d - 1.0) * step_n)
            };
            let scale = 1.0 + 0.20 * front;
            let w = card_w * scale;
            let h = card_h * scale;
            let rise = lift * front - (1.0 - deal) * (160.0 * u + abs_d * 24.0 * u);
            let cx = pivot_x + hand_r * angle.sin();
            let cy = pivot_y - hand_r * angle.cos() - rise;
            let card_rect = Rect::new(cx - w * 0.5, cy - h * 0.5, w, h);

            let card_alpha = alpha * (1.0 - (abs_d - side as f32 + 1.0).max(0.0) * 0.5).clamp(0.0, 1.0);
            if card_alpha <= 0.02 {
                continue;
            }

            let hovered = ctx.input.hovered(card_rect);
            let dim = ((abs_d * 0.14).clamp(0.0, 0.55)) * if hovered { 0.0 } else { 1.0 };

            // Card dress from Material You palette or Wallhaven colors
            let (surf_col, raised_col, ink_col, muted_col, card_accent) =
                swatch_card_dress(entry, ctx.colors, accent);

            let card_r = ctx.theme_def.rad(14.0 * u) * scale;
            ctx.draw.set_rotation(card_rect.center(), angle.to_degrees() * 0.85);

            // Drop shadow
            ctx.draw.fill_rounded_rect(
                Rect::new(card_rect.x, card_rect.y + 8.0 * u, card_rect.w, card_rect.h),
                card_r,
                card_r,
                Rgba::new(0.0, 0.0, 0.0, (0.42 + 0.18 * front) * card_alpha),
            );
            // Card body
            ctx.draw
                .fill_rounded_rect(card_rect, card_r, card_r, surf_col.with_alpha(card_alpha));
            ctx.draw.stroke_rounded_rect(
                card_rect,
                card_r,
                card_r,
                if front > 0.5 {
                    card_accent.with_alpha(0.9 * card_alpha)
                } else {
                    ctx.colors.role("outline_variant").with_alpha(0.65 * card_alpha)
                },
                (1.0 + front * 0.8) * u,
            );

            let pad = 8.0 * u * scale;
            let tw = (card_rect.w - pad * 2.0).max(20.0);
            let th = (thumb_h * scale).max(20.0);
            let thumb_r = Rect::new(card_rect.x + pad, card_rect.y + pad, tw, th);
            let tr_rad = ctx.theme_def.rad(9.0 * u) * scale;

            // Thumbnail box
            ctx.draw.fill_rounded_rect(
                thumb_r,
                tr_rad,
                tr_rad,
                raised_col.with_alpha(card_alpha),
            );
            if let Some(cached) = ctx.bitmaps.get(&entry.thumb_key) {
                let src = preserve_aspect_crop_src_rect(cached.width, cached.height, tw, th);
                if let Some(_clip) = GeometryLayerGuard::push_rounded(ctx.draw, thumb_r, tr_rad, tr_rad) {
                    ctx.draw.draw_bitmap(&cached.bitmap, thumb_r, Some(src), card_alpha);
                }
            } else {
                let _ = ctx.draw.draw_icon(
                    ctx.fonts,
                    if entry.is_video { "play_arrow" } else { "wallpaper" },
                    thumb_r,
                    22.0 * u,
                    muted_col.with_alpha(0.55 * card_alpha),
                );
            }

            // Badges on thumbnail (current, favorite, saved)
            if entry.is_active {
                let tag_r = Rect::new(thumb_r.x + 6.0 * u, thumb_r.bottom() - 22.0 * u, 56.0 * u, 16.0 * u);
                ctx.draw.fill_rounded_rect(tag_r, 8.0 * u, 8.0 * u, card_accent.with_alpha(card_alpha));
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "CURRENT",
                    tag_r,
                    ui_font(ctx),
                    8.5 * u * scale,
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    contrast_ink(card_accent).with_alpha(card_alpha),
                );
            }

            let fav_btn = Rect::new(thumb_r.right() - 24.0 * u, thumb_r.y + 5.0 * u, 19.0 * u, 19.0 * u);
            ctx.draw.fill_circle_dot(
                fav_btn.center(),
                9.5 * u,
                Rgba::new(0.0, 0.0, 0.0, 0.48 * card_alpha),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                if entry.is_fav { "♥" } else { "♡" },
                fav_btn,
                ui_font(ctx),
                11.0 * u,
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                if entry.is_fav {
                    Rgba::from_rgb_u8(255, 92, 122).with_alpha(card_alpha)
                } else {
                    Rgba::WHITE.with_alpha(0.8 * card_alpha)
                },
            );

            if self.downloading_id.as_deref() == Some(entry.id.as_str()) {
                let prog_r = Rect::new(thumb_r.x, thumb_r.bottom() - 4.0 * u, thumb_r.w, 4.0 * u);
                draw_progress_bar(ctx, prog_r, self.download_progress, card_accent);
            }

            // 5 Swatch chips with role labels + hex codes
            let chips_y = thumb_r.bottom() + 7.0 * u * scale;
            let ch_h = chip_h * scale;
            let chip_specs = swatch_chip_specs(entry, raised_col);
            for (ci, (lbl, fill)) in chip_specs.iter().enumerate() {
                let cr = Rect::new(card_rect.x + pad, chips_y + ci as f32 * ch_h, tw, ch_h);
                ctx.draw.fill_rect(cr, fill.with_alpha(card_alpha));
                let chip_ink = contrast_ink(*fill).with_alpha(card_alpha);
                if !lbl.is_empty() {
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        lbl,
                        Rect::new(cr.x + 6.0 * u, cr.y, tw * 0.48, ch_h),
                        ui_font(ctx),
                        (7.8 * u * scale).max(7.0),
                        FontWeight::Bold,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        chip_ink.with_alpha(0.84 * card_alpha),
                    );
                }
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &fill.to_hex_rgb().to_ascii_uppercase(),
                    Rect::new(cr.x + tw * 0.42, cr.y, tw * 0.58 - 6.0 * u, ch_h),
                    mono_font(ctx),
                    (8.5 * u * scale).max(7.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterRight,
                    TextWrap::NoWrap,
                    chip_ink,
                );
            }

            // Title & Meta
            let title_y = chips_y + 5.0 * ch_h + 7.0 * u * scale;
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &entry.title,
                Rect::new(card_rect.x + pad, title_y, tw, 18.0 * u * scale),
                ui_font(ctx),
                12.0 * u * scale,
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink_col.with_alpha(card_alpha),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &entry.meta,
                Rect::new(card_rect.x + pad, title_y + 17.0 * u * scale, tw, 15.0 * u * scale),
                ui_font(ctx),
                9.5 * u * scale,
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                muted_col.with_alpha(card_alpha),
            );

            if dim > 0.01 {
                ctx.draw.fill_rounded_rect(
                    card_rect,
                    card_r,
                    card_r,
                    Rgba::new(0.0, 0.0, 0.0, dim * card_alpha),
                );
            }

            ctx.draw.reset_transform();

            if open && hovered && ctx.input.left_pressed {
                if ctx.input.hovered(fav_btn) {
                    fav_toggle_key = Some(entry.fav_key.clone());
                } else {
                    clicked_card = Some(idx);
                }
            }
        }

        // Prev / Next chevrons
        let prev_r = Rect::new(26.0 * u, sh * 0.5 - 24.0 * u, 42.0 * u, 48.0 * u);
        let next_r = Rect::new(sw - 68.0 * u, sh * 0.5 - 24.0 * u, 42.0 * u, 48.0 * u);
        if open && draw_button(ctx, prev_r, "", Some("chevron_left"), false) {
            self.step(-1, count);
        }
        if open && draw_button(ctx, next_r, "", Some("chevron_right"), false) {
            self.step(1, count);
        }

        if let Some(fk) = fav_toggle_key {
            toggle_favorite(state, &fk);
        }
        if let Some(idx) = clicked_card {
            if idx == self.current_idx {
                if let Some(e) = entries.get(idx) {
                    apply_entry = Some(e.clone());
                }
            } else {
                self.go_to(idx, count);
            }
        }

        apply_entry
    }

    // ── Design 2: Radial Wedge Fan + Draggable FanHub ────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_fan(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        entries: &[PickerEntry],
        sw: f32,
        sh: f32,
        u: f32,
        alpha: f32,
        accent: Rgba,
        open: bool,
    ) -> Option<PickerEntry> {
        let count = entries.len();
        if count == 0 {
            self.draw_empty_state(ctx, sw, sh, u, alpha);
            return None;
        }

        let fold = ease_out_cubic(self.deal_anim) * (1.0 - self.peek_anim);
        let (hub_x, hub_y) = clamp_hub_to_track(self.hub_frac_x * sw, self.hub_frac_y * sh, sw, sh, u);
        let fan_aim = (sh * 0.5 - hub_y).atan2(hub_x - sw * 0.5);
        let fan_max = 88.0f32.to_radians();
        let ray_len = ray_exit_dist(hub_x, hub_y, fan_aim, sw, sh).max(1.0);
        let fan_focus = (0.55 * sw.min(sh) / ray_len).atan().min(0.6 * fan_max);
        let side = 8isize;

        let mut offsets: Vec<isize> = (-side..=side).collect();
        offsets.sort_by_key(|d| -d.abs());

        let center_i = self.pos.value.round() as isize;
        let mut clicked_blade: Option<usize> = None;

        if fold > 0.02 {
            for d in offsets {
                let idx_i = center_i + d;
                if idx_i < 0 || idx_i >= count as isize {
                    continue;
                }
                let idx = idx_i as usize;
                let t = idx as f32 - self.pos.value;
                let a0 = fan_aim + fan_angle(t - 0.5, fan_focus, fan_max, 0.68, side as f32) * fold;
                let a1 = fan_aim + fan_angle(t + 0.5, fan_focus, fan_max, 0.68, side as f32) * fold;
                let poly = build_fan_wedge_polygon(hub_x, hub_y, a0, a1, sw, sh);
                if poly.len() < 3 {
                    continue;
                }

                let entry = &entries[idx];
                let abs_d = t.abs();
                let is_front = abs_d < 0.5;
                let blade_alpha = alpha * (1.0 - (abs_d - side as f32 + 1.0).max(0.0) * 0.45).clamp(0.0, 1.0);
                let dim = (abs_d * 0.11).clamp(0.0, 0.58);

                // Clip wallpaper bitmap to exact wedge polygon
                if let Some(guard) = GeometryLayerGuard::push_polygon(ctx.draw, &poly, sw, sh) {
                    if let Some(cached) = ctx.bitmaps.get(&entry.thumb_key) {
                        let full = Rect::new(0.0, 0.0, sw, sh);
                        let src = preserve_aspect_crop_src_rect(cached.width, cached.height, sw, sh);
                        ctx.draw.draw_bitmap(&cached.bitmap, full, Some(src), blade_alpha);
                    } else {
                        let fallback = entry
                            .swatch_colors
                            .first()
                            .copied()
                            .unwrap_or(ctx.colors.role("surface_container_high"));
                        ctx.draw.fill_rect(Rect::new(0.0, 0.0, sw, sh), fallback.with_alpha(blade_alpha));
                    }
                    if dim > 0.01 {
                        ctx.draw.fill_rect(
                            Rect::new(0.0, 0.0, sw, sh),
                            Rgba::new(0.0, 0.0, 0.0, dim * blade_alpha),
                        );
                    }
                    drop(guard);
                }

                // Crisp edge light lines along wedge rays
                let p_hub = Point::new(hub_x, hub_y);
                let p_a0 = ray_exit_point(hub_x, hub_y, a0, sw, sh);
                let p_a1 = ray_exit_point(hub_x, hub_y, a1, sw, sh);
                let line_col = if is_front {
                    accent.with_alpha(0.95 * blade_alpha)
                } else {
                    Rgba::WHITE.with_alpha(0.32 * blade_alpha)
                };
                let lw = if is_front { 2.0 * u } else { 1.1 * u };
                ctx.draw.draw_line(p_hub, p_a0, line_col, lw);
                ctx.draw.draw_line(p_hub, p_a1, line_col, lw);

                // Hit-test blade via point-in-polygon when not over hub
                if open && ctx.input.left_pressed && point_in_polygon(ctx.input.mouse_pos(), &poly) {
                    clicked_blade = Some(idx);
                }
            }
        }

        // Hub dial
        let hub_r = 46.0 * u;
        let hub_rect = Rect::new(hub_x - hub_r, hub_y - hub_r, hub_r * 2.0, hub_r * 2.0);
        let hub_hovered = ctx.input.hovered(hub_rect);
        self.hub_spin = -self.pos.value * 18.0;

        if open && ctx.input.left_pressed && hub_hovered {
            self.hub_dragging = true;
            clicked_blade = None;
        }
        if self.hub_dragging {
            if ctx.input.left_down {
                let (nx, ny) = clamp_hub_to_track(ctx.input.mouse_x, ctx.input.mouse_y, sw, sh, u);
                self.hub_frac_x = (nx / sw).clamp(0.0, 1.0);
                self.hub_frac_y = (ny / sh).clamp(0.0, 1.0);
            } else {
                self.hub_dragging = false;
                state.settings.wallpaper_fan_hub_x = self.hub_frac_x;
                state.settings.wallpaper_fan_hub_y = self.hub_frac_y;
                let _ = save_json(&state.paths.cache_dir.join("settings.json"), &state.settings);
            }
        } else if open && ctx.input.right_pressed && hub_hovered {
            // Right-click hub resets to default right-center
            self.hub_frac_x = 1.0;
            self.hub_frac_y = 0.5;
            state.settings.wallpaper_fan_hub_x = 1.0;
            state.settings.wallpaper_fan_hub_y = 0.5;
            let _ = save_json(&state.paths.cache_dir.join("settings.json"), &state.settings);
        }

        // Draw FanHub ticks + circle + aim diamond
        let hub_c = Point::new(hub_x, hub_y);
        for i in 0..60 {
            let ang = (i as f32 * 6.0 + self.hub_spin).to_radians();
            let major = i % 5 == 0;
            let r0 = hub_r + 3.0 * u;
            let r1 = r0 + if major { 7.0 * u } else { 4.0 * u };
            ctx.draw.draw_line(
                Point::new(hub_c.x + r0 * ang.cos(), hub_c.y + r0 * ang.sin()),
                Point::new(hub_c.x + r1 * ang.cos(), hub_c.y + r1 * ang.sin()),
                ctx.colors
                    .role("on_surface")
                    .with_alpha((if major { 0.72 } else { 0.35 }) * alpha),
                if major { 1.6 * u } else { 1.0 * u },
            );
        }
        ctx.draw.draw_circle(
            hub_c,
            hub_r,
            ctx.colors.role("surface_container_low").with_alpha(0.92 * alpha),
        );
        ctx.draw.stroke_circle(
            hub_c,
            hub_r,
            accent.with_alpha((if self.hub_dragging { 0.95 } else { 0.65 }) * alpha),
            if self.hub_dragging { 2.2 * u } else { 1.4 * u },
        );
        // Aim diamond on hub rim pointing into the front blade
        let aim_dx = -fan_aim.cos();
        let aim_dy = fan_aim.sin();
        let ptr_c = Point::new(hub_c.x + aim_dx * hub_r, hub_c.y + aim_dy * hub_r);
        let d_sz = 6.0 * u;
        ctx.draw.fill_polygon(
            &[
                Point::new(ptr_c.x, ptr_c.y - d_sz),
                Point::new(ptr_c.x + d_sz, ptr_c.y),
                Point::new(ptr_c.x, ptr_c.y + d_sz),
                Point::new(ptr_c.x - d_sz, ptr_c.y),
            ],
            accent.with_alpha(alpha),
        );

        let num_str = format!("{:02}", self.current_idx + 1);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &num_str,
            Rect::new(hub_c.x - hub_r, hub_c.y - 26.0 * u, hub_r * 2.0, 32.0 * u),
            display_font(ctx),
            24.0 * u,
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            self.source.label(),
            Rect::new(hub_c.x - hub_r, hub_c.y + 4.0 * u, hub_r * 2.0, 14.0 * u),
            ui_font(ctx),
            8.0 * u,
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant").with_alpha(alpha),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("/ {count}"),
            Rect::new(hub_c.x - hub_r, hub_c.y + 18.0 * u, hub_r * 2.0, 16.0 * u),
            mono_font(ctx),
            9.5 * u,
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent.with_alpha(alpha),
        );

        // Footer caption + Set button on opposite side of hub
        let active = &entries[self.current_idx];
        let foot_x = if hub_x < sw * 0.5 && hub_y > sh * 0.55 {
            sw - 390.0 * u
        } else {
            28.0 * u
        };
        let foot_r = Rect::new(foot_x, sh - 86.0 * u, 360.0 * u, 60.0 * u);
        let foot_chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").with_alpha(0.9 * alpha),
            12.0 * u,
        );
        let _ = qs_render::draw_chrome_frame(ctx.draw, foot_r, &foot_chrome);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &active.title,
            Rect::new(foot_r.x + 12.0 * u, foot_r.y + 8.0 * u, 240.0 * u, 22.0 * u),
            ui_font(ctx),
            14.0 * u,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &active.meta,
            Rect::new(foot_r.x + 12.0 * u, foot_r.y + 32.0 * u, 240.0 * u, 18.0 * u),
            ui_font(ctx),
            10.5 * u,
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant").with_alpha(alpha),
        );
        let apply_r = Rect::new(foot_r.right() - 88.0 * u, foot_r.y + 13.0 * u, 76.0 * u, 34.0 * u);
        if open && draw_button(ctx, apply_r, "Apply", Some("check"), true) {
            return Some(active.clone());
        }

        // Drag vertically anywhere outside hub to turn fan
        if open && !self.hub_dragging && !ctx.input.hovered(foot_r) && !hub_hovered {
            if ctx.input.left_pressed {
                self.fan_drag_active = true;
                self.fan_drag_start_y = ctx.input.mouse_y;
                self.fan_drag_start_pos = self.pos.value;
            }
        }
        if self.fan_drag_active {
            if ctx.input.left_down {
                let delta = -(ctx.input.mouse_y - self.fan_drag_start_y) / (95.0 * u);
                if delta.abs() > 0.05 {
                    let next = (self.fan_drag_start_pos + delta).clamp(0.0, (count - 1) as f32);
                    self.pos.snap(next);
                    self.current_idx = next.round() as usize;
                    clicked_blade = None;
                }
            } else {
                self.fan_drag_active = false;
                self.go_to(self.pos.value.round() as usize, count);
            }
        }

        if let Some(idx) = clicked_blade {
            if idx == self.current_idx {
                return Some(entries[idx].clone());
            } else {
                self.go_to(idx, count);
            }
        }
        None
    }

    // ── Design 3: 3D Curved Carousel + Palette Swatches ──────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_carousel(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        entries: &[PickerEntry],
        sw: f32,
        sh: f32,
        u: f32,
        alpha: f32,
        accent: Rgba,
        open: bool,
    ) -> Option<PickerEntry> {
        let count = entries.len();
        if count == 0 {
            self.draw_empty_state(ctx, sw, sh, u, alpha);
            return None;
        }

        let deal = ease_out_cubic(self.deal_anim);
        let base_w = (460.0 * u).clamp(220.0, sw * 0.56);
        let base_h = (base_w * sh / sw.max(1.0)).clamp(140.0, sh * 0.44);
        let ring_r = 880.0 * u;
        let ring_step = (2.0 * PI) / 14.0;
        let ring_focal = 2.4 * ring_r;
        let ring_cx = sw * 0.5;
        let ring_cy = sh * 0.45 + (1.0 - deal) * 80.0 * u;

        let side = 5isize;
        let center_i = self.pos.value.round() as isize;
        let mut offsets: Vec<isize> = (-side..=side).collect();
        // Sort back-to-front by angular distance from front
        offsets.sort_by_key(|d| -d.abs());

        let mut clicked_card: Option<usize> = None;

        for d in offsets {
            let idx_i = center_i + d;
            if idx_i < 0 || idx_i >= count as isize {
                continue;
            }
            let idx = idx_i as usize;
            let entry = &entries[idx];
            let delta = idx as f32 - self.pos.value;
            let theta = delta * ring_step;
            let cos_t = theta.cos();
            let sin_t = theta.sin();

            let z_world = ring_r * (1.0 - cos_t);
            let persp = ring_focal / (ring_focal + z_world).max(1.0);
            let x_screen = ring_cx + ring_r * sin_t * persp * 0.85;
            let y_screen = ring_cy + z_world * 0.14;

            let foreshorten = cos_t.abs().max(0.28);
            let card_w = (base_w * persp * foreshorten).max(40.0);
            let card_h = (base_h * persp).max(30.0);
            let rect = Rect::new(
                x_screen - card_w * 0.5,
                y_screen - card_h * 0.5,
                card_w,
                card_h,
            );

            let front = (1.0 - delta.abs()).clamp(0.0, 1.0);
            let dim = (delta.abs() * 0.16).clamp(0.0, 0.65);
            let card_alpha = alpha * (1.0 - (delta.abs() - side as f32 + 1.0).max(0.0) * 0.5).clamp(0.0, 1.0);
            let rad = ctx.theme_def.rad(14.0 * u) * persp;

            // Shadow
            ctx.draw.fill_rounded_rect(
                Rect::new(rect.x, rect.y + 12.0 * u, rect.w, rect.h),
                rad,
                rad,
                Rgba::new(0.0, 0.0, 0.0, 0.5 * (1.0 - dim) * card_alpha),
            );

            // Card thumbnail
            ctx.draw.fill_rounded_rect(
                rect,
                rad,
                rad,
                ctx.colors.role("surface_container_high").with_alpha(card_alpha),
            );
            if let Some(cached) = ctx.bitmaps.get(&entry.thumb_key) {
                let src = preserve_aspect_crop_src_rect(cached.width, cached.height, rect.w, rect.h);
                if let Some(_clip) = GeometryLayerGuard::push_rounded(ctx.draw, rect, rad, rad) {
                    ctx.draw.draw_bitmap(&cached.bitmap, rect, Some(src), card_alpha);
                    if front > 0.7 && self.shine_phase > -0.25 && self.shine_phase < 1.25 {
                        let sx = rect.x + self.shine_phase * rect.w;
                        let band = Rect::new(sx - 24.0 * u, rect.y, 48.0 * u, rect.h);
                        ctx.draw
                            .fill_rect(band, Rgba::new(1.0, 1.0, 1.0, 0.14 * front * card_alpha));
                    }
                }
            }

            // Bottom gradient + title on card
            let grad_r = Rect::new(rect.x, rect.y + rect.h * 0.58, rect.w, rect.h * 0.42);
            let _ = ctx.draw.draw_linear_gradient(
                grad_r,
                Point::new(grad_r.x, grad_r.y),
                Point::new(grad_r.x, grad_r.bottom()),
                &[
                    (0.0, Rgba::TRANSPARENT),
                    (1.0, Rgba::new(0.0, 0.0, 0.0, 0.72 * card_alpha)),
                ],
                rad * 0.4,
            );
            if dim > 0.01 {
                ctx.draw.fill_rounded_rect(
                    rect,
                    rad,
                    rad,
                    Rgba::new(0.0, 0.0, 0.0, dim * card_alpha),
                );
            }
            ctx.draw.stroke_rounded_rect(
                rect,
                rad,
                rad,
                if front > 0.5 {
                    accent.with_alpha(0.95 * card_alpha)
                } else {
                    Rgba::WHITE.with_alpha(0.24 * card_alpha)
                },
                (1.0 + 1.4 * front) * u,
            );

            if front > 0.4 {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &entry.title,
                    Rect::new(rect.x + 14.0 * u, rect.bottom() - 40.0 * u, rect.w - 28.0 * u, 20.0 * u),
                    ui_font(ctx),
                    15.0 * u,
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    Rgba::WHITE.with_alpha(card_alpha),
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &entry.meta,
                    Rect::new(rect.x + 14.0 * u, rect.bottom() - 20.0 * u, rect.w - 28.0 * u, 16.0 * u),
                    ui_font(ctx),
                    10.5 * u,
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    Rgba::WHITE.with_alpha(0.75 * card_alpha),
                );
            }

            // Subtle reflection under front card
            if front > 0.75 {
                let ref_r = Rect::new(rect.x, rect.bottom() + 6.0 * u, rect.w, 16.0 * u);
                let _ = ctx.draw.draw_linear_gradient(
                    ref_r,
                    Point::new(ref_r.x, ref_r.y),
                    Point::new(ref_r.x, ref_r.bottom()),
                    &[
                        (0.0, accent.with_alpha(0.22 * front * card_alpha)),
                        (1.0, Rgba::TRANSPARENT),
                    ],
                    4.0 * u,
                );
            }

            if open && ctx.input.clicked(rect) {
                clicked_card = Some(idx);
            }
        }

        // Material You palette swatches preview tray under front card
        let active = &entries[self.current_idx];
        let swatch_w = (460.0 * u).clamp(240.0, sw - 48.0 * u);
        let swatch_r = Rect::new(
            (sw - swatch_w) * 0.5,
            (ring_cy + base_h * 0.5 + 30.0 * u).min(sh - 108.0 * u),
            swatch_w,
            82.0 * u,
        );
        let tray_chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").with_alpha(0.92 * alpha),
            14.0 * u,
        );
        let _ = qs_render::draw_chrome_frame(ctx.draw, swatch_r, &tray_chrome);

        let chips = swatch_chip_specs(active, ctx.colors.role("surface_container_high"));
        let chip_gap = 6.0 * u;
        let cw = ((swatch_r.w - 110.0 * u - chip_gap * 4.0) / 5.0).max(24.0);
        for (ci, (lbl, col)) in chips.iter().enumerate() {
            let cr = Rect::new(
                swatch_r.x + 12.0 * u + ci as f32 * (cw + chip_gap),
                swatch_r.y + 12.0 * u,
                cw,
                40.0 * u,
            );
            ctx.draw.fill_rounded_rect(cr, 7.0 * u, 7.0 * u, col.with_alpha(alpha));
            ctx.draw.stroke_rounded_rect(
                cr,
                7.0 * u,
                7.0 * u,
                ctx.colors.role("outline_variant").with_alpha(0.45 * alpha),
                1.0,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &col.to_hex_rgb().to_ascii_uppercase(),
                Rect::new(cr.x, cr.bottom() + 4.0 * u, cr.w, 16.0 * u),
                mono_font(ctx),
                8.5 * u,
                FontWeight::Medium,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant").with_alpha(alpha),
            );
            if !lbl.is_empty() {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    lbl,
                    cr,
                    ui_font(ctx),
                    7.5 * u,
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    contrast_ink(*col).with_alpha(alpha),
                );
            }
        }

        let set_btn = Rect::new(swatch_r.right() - 88.0 * u, swatch_r.y + 22.0 * u, 76.0 * u, 36.0 * u);
        if open && draw_button(ctx, set_btn, "Apply", Some("check"), true) {
            return Some(active.clone());
        }

        if let Some(idx) = clicked_card {
            if idx == self.current_idx {
                return Some(entries[idx].clone());
            } else {
                self.go_to(idx, count);
            }
        }
        let _ = state;
        None
    }

    fn draw_empty_state(&self, ctx: &mut UiCtx<'_>, sw: f32, sh: f32, u: f32, alpha: f32) {
        let msg = if self.wh_fetching || self.ws_fetching {
            "Searching online wallpapers..."
        } else if !self.wh_error.is_empty() && self.source == PickerSource::Wallhaven {
            &self.wh_error
        } else {
            match self.source {
                PickerSource::Local => "No wallpapers found in folder. Open Settings to rescan.",
                PickerSource::Favorites => "No favorite wallpapers yet. Press F on any wallpaper!",
                PickerSource::Wallhaven => "Press Enter or click Search to browse Wallhaven.",
                PickerSource::Workshop => "No local Wallpaper Engine items found.",
            }
        };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            msg,
            Rect::new(sw * 0.15, sh * 0.44, sw * 0.7, 50.0 * u),
            display_font(ctx),
            18.0 * u,
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::Wrap,
            ctx.colors.role("on_surface").with_alpha(0.82 * alpha),
        );
    }

    // ── PickerSettings Popover ───────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_settings_popover(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        rect: Rect,
        u: f32,
        alpha: f32,
        accent: Rgba,
        open: bool,
    ) {
        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container_low").with_alpha(0.97 * alpha),
            18.0 * u,
        );
        let _ = qs_render::draw_chrome_frame(ctx.draw, rect, &chrome);
        let _clip = AxisClipGuard::push(ctx.draw, rect);

        let pad = 16.0 * u;
        let inner_w = (rect.w - pad * 2.0).max(120.0);
        let mut y = rect.y + pad;

        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Picker Settings",
            Rect::new(rect.x + pad, y, inner_w - 34.0 * u, 24.0 * u),
            ui_font(ctx),
            15.0 * u,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );
        let close_r = Rect::new(rect.right() - pad - 28.0 * u, y - 2.0 * u, 28.0 * u, 28.0 * u);
        if open && draw_button(ctx, close_r, "", Some("close"), false) {
            self.settings_open = false;
        }
        y += 32.0 * u;

        // 1. Design Look (Deck / Fan / Carousel)
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "PICKER DESIGN",
            Rect::new(rect.x + pad, y, inner_w, 16.0 * u),
            ui_font(ctx),
            10.0 * u,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant").with_alpha(alpha),
        );
        y += 18.0 * u;
        let dw = (inner_w - 12.0 * u) / 3.0;
        for (i, d) in PickerDesign::ALL.iter().enumerate() {
            let dr = Rect::new(rect.x + pad + i as f32 * (dw + 6.0 * u), y, dw, 28.0 * u);
            if open && draw_button(ctx, dr, d.label(), None, self.design == *d) {
                self.design = *d;
                state.settings.wallpaper_picker_design = d.as_str().to_string();
                let _ = save_json(&state.paths.cache_dir.join("settings.json"), &state.settings);
            }
        }
        y += 36.0 * u;

        // 2. Material You Scheme Variant (all 9 requested schemes)
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "PALETTE SCHEME VARIANT",
            Rect::new(rect.x + pad, y, inner_w, 16.0 * u),
            ui_font(ctx),
            10.0 * u,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant").with_alpha(alpha),
        );
        y += 18.0 * u;

        let schemes = [
            SchemeKind::TonalSpot,
            SchemeKind::Vibrant,
            SchemeKind::Expressive,
            SchemeKind::Content,
            SchemeKind::Monochrome,
            SchemeKind::Neutral,
            SchemeKind::FruitSalad,
            SchemeKind::Rainbow,
            SchemeKind::Fidelity,
        ];
        let mut scheme_changed = false;
        let sw_pill = (inner_w - 12.0 * u) / 3.0;
        for (i, sk) in schemes.iter().enumerate() {
            let col = i % 3;
            let row = i / 3;
            let sr = Rect::new(
                rect.x + pad + col as f32 * (sw_pill + 6.0 * u),
                y + row as f32 * 30.0 * u,
                sw_pill,
                26.0 * u,
            );
            if open && draw_button(ctx, sr, sk.label(), None, state.scheme.scheme == *sk) {
                state.scheme.scheme = *sk;
                scheme_changed = true;
            }
        }
        y += 96.0 * u;

        // 3. Dark / Light Polarity Toggle
        let is_dark = state.scheme.mode == ThemeMode::Dark;
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            if is_dark { "Polarity: Dark Mode" } else { "Polarity: Light Mode" },
            Rect::new(rect.x + pad, y, inner_w - 56.0 * u, 26.0 * u),
            ui_font(ctx),
            12.0 * u,
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );
        let tog_r = Rect::new(rect.right() - pad - 46.0 * u, y + 2.0 * u, 46.0 * u, 22.0 * u);
        if open && draw_toggle(ctx, tog_r, is_dark) {
            state.scheme.mode = if is_dark {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            };
            scheme_changed = true;
        }
        y += 32.0 * u;

        // 4. Contrast Slider (-1.0 .. 1.0)
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("Contrast: {:.1}", state.scheme.contrast),
            Rect::new(rect.x + pad, y, inner_w * 0.4, 22.0 * u),
            ui_font(ctx),
            12.0 * u,
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );
        let sl_r = Rect::new(rect.x + pad + inner_w * 0.42, y, inner_w * 0.58, 22.0 * u);
        let mut cval = state.scheme.contrast;
        if open && draw_slider(ctx, sl_r, &mut cval, -1.0, 1.0, CONTRAST_DRAG_ID) {
            state.scheme.contrast = cval;
            scheme_changed = true;
        }
        y += 32.0 * u;

        if scheme_changed {
            state.scheme.clamp();
            let _ = save_json(&state.paths.config_dir.join("palette.json"), &state.scheme);
            recompute_active_colors(state);
        }

        // 5. Wallhaven API Key
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "WALLHAVEN API KEY",
            Rect::new(rect.x + pad, y, inner_w, 16.0 * u),
            ui_font(ctx),
            10.0 * u,
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant").with_alpha(alpha),
        );
        y += 18.0 * u;
        let key_r = Rect::new(rect.x + pad, y, inner_w - 40.0 * u, 32.0 * u);
        if draw_text_field(ctx, key_r, &mut self.wh_key_input, WH_KEY_FOCUS_ID) && open {
            state.settings.wallhaven_api_key = self.wh_key_input.text.trim().to_string();
            let _ = save_json(&state.paths.cache_dir.join("settings.json"), &state.settings);
        }
        let eye_r = Rect::new(key_r.right() + 6.0 * u, y, 34.0 * u, 32.0 * u);
        if open && draw_button(ctx, eye_r, if self.wh_key_input.masked { "Show" } else { "Hide" }, None, false) {
            self.wh_key_input.masked = !self.wh_key_input.masked;
        }
        y += 42.0 * u;

        // 6. Rescan Folders button + Folder summary
        let rescan_r = Rect::new(rect.x + pad, y, inner_w, 34.0 * u);
        let rescan_lbl = format!(
            "Rescan Wallpaper & Workshop Folders ({})",
            state.local_wallpapers.len()
        );
        if open && draw_button(ctx, rescan_r, &rescan_lbl, Some("refresh"), false) {
            rescan_local_wallpapers(state);
            self.trigger_workshop_search(state);
        }

        let _ = accent;
    }

    // ── Entry List Construction & Filtering ──────────────────────────────────

    fn build_entries(&self, state: &ShellState) -> Vec<PickerEntry> {
        let q = self.search.text.trim().to_ascii_lowercase();
        let active_name = self
            .current_wallpaper_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();

        match self.source {
            PickerSource::Local | PickerSource::Favorites => {
                let fav_only = self.source == PickerSource::Favorites;
                let mut list: Vec<PickerEntry> = state
                    .local_wallpapers
                    .iter()
                    .filter_map(|path| {
                        let fname = path.file_name()?.to_string_lossy().to_string();
                        let is_fav = state.wallpaper_favorites.favorites.iter().any(|f| f == &fname);
                        if fav_only && !is_fav {
                            return None;
                        }
                        if !q.is_empty() && !fname.to_ascii_lowercase().contains(&q) {
                            return None;
                        }
                        let key_str = normalize_path_key(path);
                        let palette = state.wallpaper_palettes.get(&key_str).cloned();
                        let swatch_colors = palette
                            .as_ref()
                            .map(palette_swatch_colors)
                            .unwrap_or_default();
                        let is_vid = is_video_path(path);
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("IMG")
                            .to_ascii_uppercase();
                        let size_kb = std::fs::metadata(path).map(|m| m.len() / 1024).unwrap_or(0);
                        Some(PickerEntry {
                            id: fname.clone(),
                            fav_key: fname.clone(),
                            title: path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&fname)
                                .to_string(),
                            meta: if size_kb > 0 {
                                format!("{ext}  ·  {}", format_bytes(size_kb * 1024))
                            } else {
                                ext
                            },
                            thumb_key: format!("wp-thumb:{key_str}"),
                            local_path: Some(path.clone()),
                            preview_path: Some(path.clone()),
                            remote_thumb_url: None,
                            remote_full_url: None,
                            wallhaven_item: None,
                            workshop_id: None,
                            swatch_colors,
                            palette,
                            is_video: is_vid,
                            is_active: !active_name.is_empty() && active_name == fname,
                            is_fav,
                            is_saved: true,
                        })
                    })
                    .collect();

                match self.sort {
                    LocalSort::Name => list.sort_by(|a, b| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase())),
                    LocalSort::Newest => list.sort_by(|a, b| {
                        let ma = a.local_path.as_ref().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
                        let mb = b.local_path.as_ref().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
                        mb.cmp(&ma).then_with(|| a.title.cmp(&b.title))
                    }),
                    LocalSort::Color => list.sort_by(|a, b| {
                        let ha = a.swatch_colors.first().map(|c| c.to_hsl().0).unwrap_or(9.0);
                        let hb = b.swatch_colors.first().map(|c| c.to_hsl().0).unwrap_or(9.0);
                        ha.partial_cmp(&hb)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| a.title.cmp(&b.title))
                    }),
                }
                list
            }
            PickerSource::Wallhaven => {
                let wp_dir = state.paths.expand_tilde(&state.settings.wallpaper_dir);
                state
                    .wallhaven_results
                    .iter()
                    .map(|w| {
                        let fav_key = format!("wallhaven-{}", w.id);
                        let is_fav = state.wallpaper_favorites.favorites.iter().any(|f| f == &fav_key);
                        let dest = wallhaven_dest_path(&wp_dir, w);
                        let is_saved = dest.is_file();
                        let swatch_colors: Vec<Rgba> = w
                            .colors
                            .iter()
                            .filter_map(|hex| Rgba::from_hex(hex))
                            .collect();
                        PickerEntry {
                            id: w.id.clone(),
                            fav_key,
                            title: format!("wallhaven {}", w.id),
                            meta: format!(
                                "{}  ·  ♥ {}  ·  {}",
                                w.resolution,
                                w.favorites,
                                format_bytes(w.file_size)
                            ),
                            thumb_key: format!("wp-wh:{}", w.id),
                            local_path: is_saved.then_some(dest),
                            preview_path: None,
                            remote_thumb_url: (!w.thumbs.large.is_empty())
                                .then(|| w.thumbs.large.clone())
                                .or_else(|| (!w.thumbs.small.is_empty()).then(|| w.thumbs.small.clone())),
                            remote_full_url: (!w.path.is_empty()).then(|| w.path.clone()),
                            wallhaven_item: Some(w.clone()),
                            workshop_id: None,
                            swatch_colors,
                            palette: None,
                            is_video: false,
                            is_active: false,
                            is_fav,
                            is_saved,
                        }
                    })
                    .collect()
            }
            PickerSource::Workshop => {
                let mut list: Vec<PickerEntry> = self
                    .ws_local
                    .iter()
                    .filter(|w| q.is_empty() || w.title.to_ascii_lowercase().contains(&q))
                    .map(|w| {
                        let fav_key = format!("workshop-{}", w.published_file_id);
                        let is_fav = state.wallpaper_favorites.favorites.iter().any(|f| f == &fav_key);
                        let thumb_src = w.preview_path.clone().or_else(|| {
                            (!w.is_video).then(|| w.file_path.clone()).flatten()
                        });
                        PickerEntry {
                            id: w.published_file_id.clone(),
                            fav_key,
                            title: w.title.clone(),
                            meta: format!(
                                "{}  ·  Installed",
                                if w.item_type.is_empty() { "Scene" } else { &w.item_type }
                            ),
                            thumb_key: format!("wp-ws:{}", w.published_file_id),
                            local_path: w.file_path.clone().or_else(|| w.preview_path.clone()),
                            preview_path: thumb_src,
                            remote_thumb_url: None,
                            remote_full_url: None,
                            wallhaven_item: None,
                            workshop_id: Some(w.published_file_id.clone()),
                            swatch_colors: Vec::new(),
                            palette: None,
                            is_video: w.is_video,
                            is_active: false,
                            is_fav,
                            is_saved: true,
                        }
                    })
                    .collect();

                for rw in &self.ws_remote {
                    if self.ws_local.iter().any(|lw| lw.published_file_id == rw.publishedfileid) {
                        continue;
                    }
                    let fav_key = format!("workshop-{}", rw.publishedfileid);
                    let is_fav = state.wallpaper_favorites.favorites.iter().any(|f| f == &fav_key);
                    list.push(PickerEntry {
                        id: rw.publishedfileid.clone(),
                        fav_key,
                        title: rw.title.clone(),
                        meta: format!("Workshop  ·  ♥ {}", rw.favorited),
                        thumb_key: format!("wp-ws-rem:{}", rw.publishedfileid),
                        local_path: None,
                        preview_path: None,
                        remote_thumb_url: (!rw.preview_url.is_empty()).then(|| rw.preview_url.clone()),
                        remote_full_url: None,
                        wallhaven_item: None,
                        workshop_id: Some(rw.publishedfileid.clone()),
                        swatch_colors: Vec::new(),
                        palette: None,
                        is_video: false,
                        is_active: false,
                        is_fav,
                        is_saved: false,
                    });
                }
                list
            }
        }
    }

    // ── Actions & Navigation ─────────────────────────────────────────────────

    fn step(&mut self, delta: isize, count: usize) {
        if count == 0 {
            return;
        }
        let target = clamp_page_index(self.current_idx as isize + delta, count);
        self.go_to(target, count);
    }

    fn go_to(&mut self, idx: usize, count: usize) {
        if count == 0 {
            return;
        }
        let clamped = idx.min(count - 1);
        self.current_idx = clamped;
        if (clamped as f32 - self.pos.value).abs() > 9.0 {
            let sign = (clamped as f32 - self.pos.value).signum();
            self.pos.value = clamped as f32 - sign * 3.0;
        }
        self.pos.set_target(clamped as f32);
    }

    fn cycle_design(&mut self, state: &mut ShellState) {
        self.design = self.design.next();
        state.settings.wallpaper_picker_design = self.design.as_str().to_string();
        let _ = save_json(&state.paths.cache_dir.join("settings.json"), &state.settings);
    }

    fn switch_source(&mut self, state: &mut ShellState, next: PickerSource) {
        if self.source == next {
            return;
        }
        self.source = next;
        self.current_idx = 0;
        self.pos.snap(0.0);
        if next == PickerSource::Wallhaven && state.wallhaven_results.is_empty() && !self.wh_fetching {
            self.trigger_wallhaven_search(state, 1, false);
        } else if next == PickerSource::Workshop {
            self.trigger_workshop_search(state);
        }
    }

    fn apply_entry(&mut self, state: &mut ShellState, entry: &PickerEntry) {
        if let Some(p) = &entry.local_path {
            if p.is_file() {
                if is_video_path(p) {
                    if let Some(prev) = &entry.preview_path {
                        if !is_video_path(prev) && prev.is_file() {
                            state.actions.push(ShellAction::SetWallpaper(prev.clone()));
                            return;
                        }
                    }
                }
                state.actions.push(ShellAction::SetWallpaper(p.clone()));
                return;
            }
        }
        if let Some(wh) = &entry.wallhaven_item {
            if let Some(url) = &entry.remote_full_url {
                let wp_dir = state.paths.expand_tilde(&state.settings.wallpaper_dir);
                let dest = wallhaven_dest_path(&wp_dir, wh);
                self.start_download(wh.id.clone(), url.clone(), dest);
                return;
            }
        }
        if let Some(ws_id) = &entry.workshop_id {
            // Open Steam Workshop page in Steam / browser if remote item not subscribed locally
            state.actions.push(ShellAction::RunShellCommand {
                command: format!("start steam://url/CommunityFilePage/{ws_id}"),
                hold_terminal: false,
            });
            state.actions.push(ShellAction::Notify {
                title: "Steam Workshop".into(),
                body: format!("Opening Workshop item {ws_id} in Steam..."),
                critical: false,
            });
        }
    }

    fn refresh_active_wallpaper_path(&mut self, state: &ShellState) {
        if let Ok(raw) = std::fs::read_to_string(state.paths.current_wallpaper_pointer()) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.current_wallpaper_path = Some(PathBuf::from(trimmed));
            }
        }
    }

    // ── Background Workers Dispatch & Polling ────────────────────────────────

    fn ensure_thumb_worker(&mut self) {
        if self.thumb_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<ThumbReq>();
        let (res_tx, res_rx) = mpsc::channel::<ThumbMsg>();
        std::thread::Builder::new()
            .name("qs-wp-thumbs".into())
            .spawn(move || {
                let client = WallhavenClient::new();
                while let Ok(req) = req_rx.recv() {
                    let msg = match req {
                        ThumbReq::LocalFile { key, path, max_dim } => {
                            let _ = max_dim;
                            match decode_wallpaper_rgba(&path) {
                                Ok(dec) => ThumbMsg::Ready {
                                    key,
                                    bmp_bytes: encode_rgba_to_bmp(dec.width, dec.height, &dec.pixels),
                                },
                                Err(_) => ThumbMsg::Failed { key },
                            }
                        }
                        ThumbReq::RemoteUrl {
                            key,
                            url,
                            cache_path,
                        } => {
                            let ok = if cache_path.is_file() {
                                true
                            } else {
                                client.download_wallpaper(&url, &cache_path, |_| {}).is_ok()
                            };
                            if ok {
                                match std::fs::read(&cache_path) {
                                    Ok(bytes) if !bytes.is_empty() => ThumbMsg::Ready {
                                        key,
                                        bmp_bytes: bytes,
                                    },
                                    _ => ThumbMsg::Failed { key },
                                }
                            } else {
                                ThumbMsg::Failed { key }
                            }
                        }
                    };
                    if res_tx.send(msg).is_err() {
                        break;
                    }
                }
            })
            .ok();
        self.thumb_tx = Some(req_tx);
        self.thumb_rx = Some(res_rx);
    }

    fn ensure_search_worker(&mut self) {
        if self.search_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<SearchReq>();
        let (res_tx, res_rx) = mpsc::channel::<SearchMsg>();
        std::thread::Builder::new()
            .name("qs-wp-search".into())
            .spawn(move || {
                let client = WallhavenClient::new();
                while let Ok(req) = req_rx.recv() {
                    let msg = match req {
                        SearchReq::Wallhaven { query, append } => match client.fetch_page(&query) {
                            Ok(resp) => SearchMsg::Wallhaven {
                                items: resp.data,
                                last_page: resp.meta.last_page.max(1),
                                page: resp.meta.current_page.max(1),
                                append,
                                error: None,
                            },
                            Err(e) => SearchMsg::Wallhaven {
                                items: Vec::new(),
                                last_page: 1,
                                page: query.page,
                                append,
                                error: Some(e.to_string()),
                            },
                        },
                        SearchReq::Workshop { api_key, query } => {
                            let local = scan_local_workshop(&[]);
                            let (remote, error) = if !api_key.trim().is_empty() {
                                match client.query_workshop_api(&api_key, &query) {
                                    Ok(r) => (r.items, None),
                                    Err(e) => (Vec::new(), Some(e.to_string())),
                                }
                            } else {
                                (Vec::new(), None)
                            };
                            SearchMsg::Workshop {
                                local,
                                remote,
                                error,
                            }
                        }
                    };
                    if res_tx.send(msg).is_err() {
                        break;
                    }
                }
            })
            .ok();
        self.search_tx = Some(req_tx);
        self.search_rx = Some(res_rx);
    }

    fn ensure_dl_worker(&mut self) {
        if self.dl_tx.is_some() {
            return;
        }
        let (req_tx, req_rx) = mpsc::channel::<DownloadReq>();
        let (res_tx, res_rx) = mpsc::channel::<DownloadMsg>();
        std::thread::Builder::new()
            .name("qs-wp-download".into())
            .spawn(move || {
                let client = WallhavenClient::new();
                while let Ok(req) = req_rx.recv() {
                    let id = req.id.clone();
                    let tx_prog = res_tx.clone();
                    let res = client.download_wallpaper(&req.url, &req.dest_path, |p| {
                        if let Some(frac) = p.fraction {
                            let _ = tx_prog.send(DownloadMsg::Progress {
                                id: id.clone(),
                                frac,
                            });
                        }
                    });
                    let msg = match res {
                        Ok(saved) => DownloadMsg::Finished {
                            id: req.id,
                            path: saved,
                        },
                        Err(e) => DownloadMsg::Failed {
                            id: req.id,
                            error: e.to_string(),
                        },
                    };
                    if res_tx.send(msg).is_err() {
                        break;
                    }
                }
            })
            .ok();
        self.dl_tx = Some(req_tx);
        self.dl_rx = Some(res_rx);
    }

    fn trigger_wallhaven_search(&mut self, state: &ShellState, page: u32, append: bool) {
        self.ensure_search_worker();
        let mut q = WallhavenQuery::from_settings(&state.settings);
        q.q = self.search.text.trim().to_string();
        q.page = page.max(1);
        self.wh_fetching = true;
        self.wh_error.clear();
        if let Some(tx) = &self.search_tx {
            let _ = tx.send(SearchReq::Wallhaven { query: q, append });
        }
    }

    fn trigger_workshop_search(&mut self, state: &ShellState) {
        self.ensure_search_worker();
        self.ws_fetching = true;
        let query = SteamWorkshopQuery {
            search_text: self.search.text.trim().to_string(),
            page: 1,
            num_per_page: 24,
            query_type: 0,
        };
        if let Some(tx) = &self.search_tx {
            let _ = tx.send(SearchReq::Workshop {
                api_key: String::new(),
                query,
            });
        }
        let _ = state;
    }

    fn start_download(&mut self, id: String, url: String, dest_path: PathBuf) {
        self.ensure_dl_worker();
        self.downloading_id = Some(id.clone());
        self.download_progress = 0.02;
        if let Some(tx) = &self.dl_tx {
            let _ = tx.send(DownloadReq { id, url, dest_path });
        }
    }

    fn enqueue_visible_assets(&mut self, state: &ShellState, entries: &[PickerEntry]) {
        if entries.is_empty() {
            return;
        }
        self.ensure_thumb_worker();
        let thumb_cache_dir = state.paths.cache_dir.join("wallthumbs");
        let spec = PaletteRequestSpec {
            scheme: state.scheme.scheme,
            mode: state.scheme.mode,
            contrast: state.scheme.contrast,
        };

        let start = self.current_idx.saturating_sub(7);
        let end = (self.current_idx + 8).min(entries.len());
        for i in start..end {
            let entry = &entries[i];

            // Thumbnail enqueue
            if !self.thumb_in_flight.contains(&entry.thumb_key)
                && !self.thumb_failed.contains(&entry.thumb_key)
            {
                if let Some(path) = &entry.preview_path {
                    if path.is_file() {
                        self.thumb_in_flight.insert(entry.thumb_key.clone());
                        if let Some(tx) = &self.thumb_tx {
                            let _ = tx.send(ThumbReq::LocalFile {
                                key: entry.thumb_key.clone(),
                                path: path.clone(),
                                max_dim: 256,
                            });
                        }
                    }
                } else if let Some(url) = &entry.remote_thumb_url {
                    let cache_path = thumb_cache_dir.join(format!("{}.img", sanitize_filename(&entry.thumb_key)));
                    self.thumb_in_flight.insert(entry.thumb_key.clone());
                    if let Some(tx) = &self.thumb_tx {
                        let _ = tx.send(ThumbReq::RemoteUrl {
                            key: entry.thumb_key.clone(),
                            url: url.clone(),
                            cache_path,
                        });
                    }
                }
            }

            // Material You Palette enqueue for local files
            if let Some(path) = &entry.local_path {
                if entry.palette.is_none() && path.is_file() {
                    let key_str = normalize_path_key(path);
                    if !self.palette_queued.contains(&key_str) {
                        if let Some(hit) = state.services.palette_worker.get_cached(path, spec) {
                            let _ = self.palette_tx.send(hit);
                        } else {
                            self.palette_queued.insert(key_str);
                            let tx = self.palette_tx.clone();
                            let pri = if i == self.current_idx {
                                PalettePriority::High
                            } else {
                                PalettePriority::Normal
                            };
                            state.services.palette_worker.enqueue_with_callback(
                                path.clone(),
                                pri,
                                spec,
                                move |res| {
                                    if let Ok(pal) = res {
                                        let _ = tx.send(pal);
                                    }
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    fn poll_workers(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        // 1. Drain up to MAX_UPLOADS_PER_FRAME decoded thumbnails into GPU BitmapCache
        if let Some(rx) = &self.thumb_rx {
            let mut uploaded = 0usize;
            while uploaded < MAX_UPLOADS_PER_FRAME {
                match rx.try_recv() {
                    Ok(ThumbMsg::Ready { key, bmp_bytes }) => {
                        self.thumb_in_flight.remove(&key);
                        if ctx.bitmaps.insert_bytes(ctx.gpu, key.clone(), &bmp_bytes, false).is_err() {
                            self.thumb_failed.insert(key);
                        }
                        uploaded += 1;
                    }
                    Ok(ThumbMsg::Failed { key }) => {
                        self.thumb_in_flight.remove(&key);
                        self.thumb_failed.insert(key);
                    }
                    Err(_) => break,
                }
            }
        }

        // 2. Drain search results
        if let Some(rx) = &self.search_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    SearchMsg::Wallhaven {
                        items,
                        last_page,
                        page,
                        append,
                        error,
                    } => {
                        self.wh_fetching = false;
                        self.wh_last_page = last_page;
                        self.wh_page = page;
                        if let Some(err) = error {
                            self.wh_error = err;
                        } else if append {
                            state.wallhaven_results.extend(items);
                        } else {
                            state.wallhaven_results = items;
                            self.current_idx = 0;
                            self.pos.snap(0.0);
                        }
                    }
                    SearchMsg::Workshop {
                        local,
                        remote,
                        error,
                    } => {
                        self.ws_fetching = false;
                        self.ws_local = local;
                        self.ws_remote = remote;
                        if let Some(err) = error {
                            state.actions.push(ShellAction::Notify {
                                title: "Workshop Refresh".into(),
                                body: err,
                                critical: false,
                            });
                        }
                    }
                }
            }
        }

        // 3. Drain download progress / completion
        if let Some(rx) = &self.dl_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    DownloadMsg::Progress { id, frac } => {
                        if self.downloading_id.as_deref() == Some(id.as_str()) {
                            self.download_progress = frac;
                        }
                    }
                    DownloadMsg::Finished { id: _, path } => {
                        self.downloading_id = None;
                        self.download_progress = 0.0;
                        if !state.local_wallpapers.contains(&path) {
                            state.local_wallpapers.push(path.clone());
                            state.local_wallpapers.sort();
                        }
                        state.actions.push(ShellAction::SetWallpaper(path.clone()));
                        state.actions.push(ShellAction::Notify {
                            title: "Wallpaper Downloaded".into(),
                            body: path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            critical: false,
                        });
                    }
                    DownloadMsg::Failed { id: _, error } => {
                        self.downloading_id = None;
                        self.download_progress = 0.0;
                        state.actions.push(ShellAction::Notify {
                            title: "Download Failed".into(),
                            body: error,
                            critical: true,
                        });
                    }
                }
            }
        }

        // 4. Drain Material You palettes
        while let Ok(pal) = self.palette_rx.try_recv() {
            state.wallpaper_palettes.insert(pal.path.clone(), pal);
        }
    }
}

// ── Geometry & Palette Helpers ───────────────────────────────────────────────

fn ui_font(ctx: &UiCtx<'_>) -> &'static str {
    if let Some(f) = ctx.theme_def.bar.ui_font {
        if !f.is_empty() {
            return f;
        }
    }
    if !ctx.theme_def.bar.font.is_empty() {
        ctx.theme_def.bar.font
    } else {
        "Segoe UI"
    }
}

fn display_font(ctx: &UiCtx<'_>) -> &'static str {
    if !ctx.widget_style.display.is_empty() {
        ctx.widget_style.display
    } else {
        ui_font(ctx)
    }
}

fn mono_font(ctx: &UiCtx<'_>) -> &'static str {
    if !ctx.widget_style.mono.is_empty() {
        ctx.widget_style.mono
    } else {
        "Consolas"
    }
}

struct GeometryLayerGuard<'a> {
    draw: &'a DrawCtx,
}

impl<'a> GeometryLayerGuard<'a> {
    fn push_polygon(draw: &'a DrawCtx, points: &[Point], sw: f32, sh: f32) -> Option<Self> {
        if points.len() < 3 || sw <= 1.0 || sh <= 1.0 {
            return None;
        }
        let path = unsafe { draw.factory().CreatePathGeometry().ok()? };
        let sink = unsafe { path.Open().ok()? };
        let d2d_pts: Vec<_> = points
            .iter()
            .map(|p| {
                let mut pt = D2D1_ELLIPSE::default().point;
                pt.X = p.x;
                pt.Y = p.y;
                pt
            })
            .collect();
        unsafe {
            sink.BeginFigure(d2d_pts[0], D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&d2d_pts[1..]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
        }
        let geom: ID2D1Geometry = path.into();
        Self::push_geometry(draw, geom, Rect::new(0.0, 0.0, sw, sh))
    }

    fn push_rounded(draw: &'a DrawCtx, rect: Rect, rx: f32, ry: f32) -> Option<Self> {
        if rect.w <= 1.0 || rect.h <= 1.0 {
            return None;
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            radiusX: rx.clamp(0.0, rect.w * 0.5),
            radiusY: ry.clamp(0.0, rect.h * 0.5),
        };
        let geom: ID2D1Geometry = unsafe { draw.factory().CreateRoundedRectangleGeometry(&rr).ok()? }.into();
        Self::push_geometry(draw, geom, rect)
    }

    fn push_geometry(draw: &'a DrawCtx, geom: ID2D1Geometry, bounds: Rect) -> Option<Self> {
        let mut mat = D2D1_BRUSH_PROPERTIES::default().transform;
        mat.M11 = 1.0;
        mat.M22 = 1.0;
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: bounds.x,
                top: bounds.y,
                right: bounds.right(),
                bottom: bounds.bottom(),
            },
            geometricMask: ManuallyDrop::new(Some(geom)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: mat,
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            draw.raw().PushLayer(&params, None);
        }
        let mut params = params;
        unsafe { ManuallyDrop::drop(&mut params.geometricMask) };
        Some(Self { draw })
    }
}

impl Drop for GeometryLayerGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.draw.raw().PopLayer();
        }
    }
}

pub fn clamp_page_index(idx: isize, count: usize) -> usize {
    if count == 0 {
        0
    } else {
        idx.clamp(0, (count - 1) as isize) as usize
    }
}

pub fn clamp_hub_to_track(x: f32, y: f32, sw: f32, sh: f32, u: f32) -> (f32, f32) {
    let inset = 54.0 * u;
    let top = (140.0 * u).min(sh * 0.5);
    let l = inset;
    let r = (sw - inset).max(l);
    let t = top;
    let b = (sh - inset).max(t);
    let cx = x.clamp(l, r);
    let cy = y.clamp(t, b);
    let dl = cx - l;
    let dr = r - cx;
    let dt = cy - t;
    let db = b - cy;
    let m = dl.min(dr).min(dt).min(db);
    if (m - dr).abs() < 1e-4 {
        (r, cy)
    } else if (m - dl).abs() < 1e-4 {
        (l, cy)
    } else if (m - db).abs() < 1e-4 {
        (cx, b)
    } else {
        (cx, t)
    }
}

pub fn fan_angle(t: f32, fan_focus: f32, fan_max: f32, ratio: f32, side: f32) -> f32 {
    let a = t.abs();
    let r = if a <= 0.5 {
        2.0 * fan_focus * a
    } else {
        let denom = (1.0 - ratio.powf(side.max(1.0))).max(1e-4);
        fan_focus + (fan_max - fan_focus) * (1.0 - ratio.powf(a - 0.5)) / denom
    };
    r.min(fan_max) * if t < 0.0 { -1.0 } else { 1.0 }
}

fn ray_exit_dist(hx: f32, hy: f32, angle: f32, sw: f32, sh: f32) -> f32 {
    let dx = -angle.cos();
    let dy = angle.sin();
    let mut t = 1e6f32;
    if dx < -1e-5 {
        t = t.min(hx / -dx);
    } else if dx > 1e-5 {
        t = t.min((sw - hx) / dx);
    }
    if dy < -1e-5 {
        t = t.min(hy / -dy);
    } else if dy > 1e-5 {
        t = t.min((sh - hy) / dy);
    }
    t.max(0.0)
}

fn ray_exit_point(hx: f32, hy: f32, angle: f32, sw: f32, sh: f32) -> Point {
    let t = ray_exit_dist(hx, hy, angle, sw, sh);
    Point::new(hx - angle.cos() * t, hy + angle.sin() * t)
}

pub fn build_fan_wedge_polygon(
    hx: f32,
    hy: f32,
    a0: f32,
    a1: f32,
    sw: f32,
    sh: f32,
) -> Vec<Point> {
    let (lo, hi) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
    let mut pts = vec![
        Point::new(hx, hy),
        ray_exit_point(hx, hy, lo, sw, sh),
    ];
    let am = 0.5 * (lo + hi);
    let corners = [
        Point::new(0.0, 0.0),
        Point::new(sw, 0.0),
        Point::new(sw, sh),
        Point::new(0.0, sh),
    ];
    let mut inside_corners: Vec<(f32, Point)> = Vec::new();
    for c in corners {
        let raw = (c.y - hy).atan2(hx - c.x) - am;
        let psi = raw.sin().atan2(raw.cos());
        if psi > lo - am && psi < hi - am {
            inside_corners.push((psi, c));
        }
    }
    inside_corners.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, c) in inside_corners {
        pts.push(c);
    }
    pts.push(ray_exit_point(hx, hy, hi, sw, sh));
    pts
}

fn point_in_polygon(p: Point, poly: &[Point]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let pi = poly[i];
        let pj = poly[j];
        let intersects = ((pi.y > p.y) != (pj.y > p.y))
            && (p.x < (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y + 1e-6) + pi.x);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn palette_swatch_colors(pal: &WallpaperPalette) -> Vec<Rgba> {
    vec![
        pal.colors.role("primary"),
        pal.colors.role("secondary"),
        pal.colors.role("tertiary"),
        pal.colors.role("primary_container"),
        pal.colors.role("surface_container_highest"),
    ]
}

fn swatch_card_dress(
    entry: &PickerEntry,
    fallback_colors: &Colors,
    fallback_accent: Rgba,
) -> (Rgba, Rgba, Rgba, Rgba, Rgba) {
    if let Some(pal) = &entry.palette {
        (
            pal.colors.role("surface_container"),
            pal.colors.role("surface_container_high"),
            pal.colors.role("on_surface"),
            pal.colors.role("on_surface_variant"),
            pal.colors.role("primary"),
        )
    } else if !entry.swatch_colors.is_empty() {
        let base = entry.swatch_colors[0];
        let surf = Rgba::rgb(0.11, 0.11, 0.14).tint(base.with_alpha(0.14));
        let raised = surf.lighter(1.25);
        (
            surf,
            raised,
            Rgba::WHITE,
            Rgba::new(0.85, 0.85, 0.88, 0.72),
            base,
        )
    } else {
        (
            fallback_colors.role("surface_container"),
            fallback_colors.role("surface_container_high"),
            fallback_colors.role("on_surface"),
            fallback_colors.role("on_surface_variant"),
            fallback_accent,
        )
    }
}

fn swatch_chip_specs(entry: &PickerEntry, fallback: Rgba) -> [(&'static str, Rgba); 5] {
    if let Some(pal) = &entry.palette {
        [
            ("PRIMARY", pal.colors.role("primary")),
            ("SECONDARY", pal.colors.role("secondary")),
            ("TERTIARY", pal.colors.role("tertiary")),
            ("CONTAINER", pal.colors.role("primary_container")),
            ("SURFACE", pal.colors.role("surface_container_highest")),
        ]
    } else if !entry.swatch_colors.is_empty() {
        let mut out = [("", fallback); 5];
        for (i, slot) in out.iter_mut().enumerate() {
            if let Some(c) = entry.swatch_colors.get(i) {
                slot.1 = *c;
            } else {
                slot.1 = fallback.lighter(1.0 + i as f32 * 0.08);
            }
        }
        out
    } else {
        [
            ("", fallback.lighter(1.08)),
            ("", fallback.lighter(1.04)),
            ("", fallback),
            ("", fallback.darker(1.08)),
            ("", fallback.darker(1.16)),
        ]
    }
}

fn contrast_ink(bg: Rgba) -> Rgba {
    if bg.relative_luminance() > 0.36 {
        Rgba::new(0.08, 0.08, 0.1, 0.88)
    } else {
        Rgba::new(1.0, 1.0, 1.0, 0.92)
    }
}

fn toggle_favorite(state: &mut ShellState, key: &str) {
    if key.is_empty() {
        return;
    }
    if let Some(pos) = state.wallpaper_favorites.favorites.iter().position(|k| k == key) {
        state.wallpaper_favorites.favorites.remove(pos);
    } else {
        state.wallpaper_favorites.favorites.push(key.to_string());
    }
    let _ = save_json(
        &state.paths.cache_dir.join("wallpaper-favorites.json"),
        &state.wallpaper_favorites,
    );
}

fn rescan_local_wallpapers(state: &mut ShellState) {
    let dir = state.paths.expand_tilde(&state.settings.wallpaper_dir);
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "mp4" | "webm" | "mkv"
            ) {
                out.push(p);
            }
        }
    }
    out.sort();
    state.local_wallpapers = out;
}

fn recompute_active_colors(state: &mut ShellState) {
    if let Ok(raw) = std::fs::read_to_string(state.paths.current_wallpaper_pointer()) {
        let path = PathBuf::from(raw.trim());
        if path.is_file() {
            let key = normalize_path_key(&path);
            let seed = state
                .wallpaper_palettes
                .get(&key)
                .and_then(|p| Rgba::from_hex(&p.seed_hex))
                .unwrap_or_else(|| state.colors.role("source_color"));
            let new_colors = generate_scheme(seed, state.scheme.scheme, state.scheme.mode, state.scheme.contrast);
            state.colors = new_colors;
            let _ = save_json(&state.paths.colors_file(), &state.colors);
        }
    }
}

fn wallhaven_dest_path(wp_dir: &Path, w: &WallhavenWallpaper) -> PathBuf {
    let ext = Path::new(&w.path)
        .extension()
        .and_then(|s| s.to_str())
        .filter(|e| !e.is_empty())
        .unwrap_or(if w.file_type.contains("png") { "png" } else { "jpg" });
    wp_dir.join(format!("wallhaven-{}.{ext}", w.id))
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn format_bytes(n: u64) -> String {
    if n >= 1_048_576 {
        format!("{:.1} MB", n as f64 / 1_048_576.0)
    } else {
        format!("{} KB", (n / 1024).max(1))
    }
}

fn encode_rgba_to_bmp(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let w = w.max(1);
    let h = h.max(1);
    let expected = (w * h * 4) as usize;
    let total = 54 + expected;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(54u32).to_le_bytes());
    out.extend_from_slice(&(40u32).to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&(1u16).to_le_bytes());
    out.extend_from_slice(&(32u16).to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for px in rgba.chunks_exact(4).take((w * h) as usize) {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    while out.len() < total {
        out.push(0);
    }
    out
}

trait FillDotExt {
    fn fill_circle_dot(&self, c: Point, r: f32, col: Rgba);
}

impl FillDotExt for DrawCtx {
    fn fill_circle_dot(&self, c: Point, r: f32, col: Rgba) {
        self.draw_circle(c, r, col);
    }
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_design_and_source_cycling() {
        assert_eq!(PickerDesign::Deck.next(), PickerDesign::Fan);
        assert_eq!(PickerDesign::Fan.next(), PickerDesign::Carousel);
        assert_eq!(PickerDesign::Carousel.next(), PickerDesign::Deck);
        assert_eq!(PickerDesign::from_str("fan"), PickerDesign::Fan);
        assert_eq!(PickerDesign::from_str("carousel"), PickerDesign::Carousel);
        assert_eq!(PickerDesign::from_str("other"), PickerDesign::Deck);

        assert_eq!(PickerSource::Local.next(), PickerSource::Favorites);
        assert_eq!(PickerSource::Favorites.next(), PickerSource::Wallhaven);
        assert_eq!(PickerSource::Wallhaven.next(), PickerSource::Workshop);
        assert_eq!(PickerSource::Workshop.next(), PickerSource::Local);
    }

    #[test]
    fn fan_geometry_and_hub_clamping() {
        let (hx, hy) = clamp_hub_to_track(2000.0, 384.0, 1366.0, 768.0, 1.0);
        assert!((hx - (1366.0 - 54.0)).abs() < 1e-3);
        assert!((hy - 384.0).abs() < 1e-3);

        let a_center = fan_angle(0.0, 0.5, 1.5, 0.68, 8.0);
        assert!((a_center - 0.0).abs() < 1e-5);
        let a_neg = fan_angle(-0.5, 0.5, 1.5, 0.68, 8.0);
        let a_pos = fan_angle(0.5, 0.5, 1.5, 0.68, 8.0);
        assert!((a_neg + 0.5).abs() < 1e-5);
        assert!((a_pos - 0.5).abs() < 1e-5);

        let poly = build_fan_wedge_polygon(hx, hy, -0.35, 0.35, 1366.0, 768.0);
        assert!(poly.len() >= 3);
        assert!(point_in_polygon(Point::new(400.0, 384.0), &poly));
    }

    #[test]
    fn pagination_and_clamping() {
        assert_eq!(clamp_page_index(-5, 10), 0);
        assert_eq!(clamp_page_index(0, 10), 0);
        assert_eq!(clamp_page_index(12, 10), 9);
        assert_eq!(clamp_page_index(3, 0), 0);
    }

    #[test]
    fn bmp_encoding_has_valid_header_and_pixel_order() {
        let bmp = encode_rgba_to_bmp(2, 2, &[10, 20, 30, 255, 40, 50, 60, 255, 0, 0, 0, 0, 255, 255, 255, 255]);
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(bmp.len(), 54 + 16);
        // First pixel RGBA(10,20,30,255) -> BGRA(30,20,10,255)
        assert_eq!(&bmp[54..58], &[30, 20, 10, 255]);
    }
}
