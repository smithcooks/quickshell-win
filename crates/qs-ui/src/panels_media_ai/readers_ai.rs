//! Readers & Local/Companion AI panels:
//! `AnimePanelView`, `MangaReaderView`, `NovelReaderView`, `OllamaChatView`, and `AikiraView`.

use super::{
    anchor_panel, draw_chip, draw_control_card, draw_panel_shell, draw_scrollbar, open_url,
    panel_ink, panel_muted, AsyncSlot, ClipGuard, PanelCorner,
};
use crate::kit::{
    draw_button, draw_spinner, draw_tab_bar, draw_text_field, ScrollState, TextInputState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::color::Rgba;
use qs_render::{FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_services::aikira::{
    build_chat_messages, stream_chat_completion, test_proxy_connectivity, AikiraCharacter,
    AikiraMessage, AikiraProxy, ProxyTestResult,
};
use qs_services::anime::{
    launch_player, AnimeDetail, AnimeSummary, PlayerKind, RawSourceLink, ResolvedStream,
    StreamQuality, TranslationType,
};
use qs_services::manga::{MangaClient, MangaPage, MangaSeriesInfo, MangaSummary};
use qs_services::novel::{
    NovelChapterContent, NovelClient, NovelInfo, NovelProvider, NovelSummary,
};
use qs_services::ollama::{OllamaChatRequest, OllamaMessage, OllamaModel};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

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
// 1. AnimePanelView
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimeTab {
    Trending,
    Search,
    Library,
}

pub struct AnimePanelView {
    pub tab: AnimeTab,
    pub search_input: TextInputState,
    pub selected_detail: Option<AnimeDetail>,
    pub selected_episode: Option<String>,
    pub translation: TranslationType,
    pub resolved_streams: Vec<ResolvedStream>,
    pub qualities: Vec<StreamQuality>,
    pub selected_quality_idx: usize,
    pub status_msg: String,
    pub scroll: ScrollState,
    pub ep_scroll: ScrollState,
    list_slot: AsyncSlot<Result<Vec<AnimeSummary>, String>>,
    detail_slot: AsyncSlot<Result<AnimeDetail, String>>,
    stream_slot: AsyncSlot<Result<(Vec<ResolvedStream>, Vec<StreamQuality>), String>>,
    trending_loaded: bool,
}

impl Default for AnimePanelView {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimePanelView {
    pub fn new() -> Self {
        Self {
            tab: AnimeTab::Trending,
            search_input: TextInputState::with_placeholder("Search anime..."),
            selected_detail: None,
            selected_episode: None,
            translation: TranslationType::Sub,
            resolved_streams: Vec::new(),
            qualities: Vec::new(),
            selected_quality_idx: 0,
            status_msg: String::new(),
            scroll: ScrollState::default(),
            ep_scroll: ScrollState::default(),
            list_slot: AsyncSlot::default(),
            detail_slot: AsyncSlot::default(),
            stream_slot: AsyncSlot::default(),
            trending_loaded: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.list_slot.in_flight || self.detail_slot.in_flight || self.stream_slot.in_flight
    }

    fn poll_workers(&mut self, state: &mut ShellState) {
        if let Some(res) = self.list_slot.poll() {
            match res {
                Ok(list) => {
                    self.status_msg = format!("{} shows", list.len());
                    state.anime_results = list;
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some(res) = self.detail_slot.poll() {
            match res {
                Ok(det) => {
                    self.selected_detail = Some(det);
                    self.selected_episode = None;
                    self.resolved_streams.clear();
                    self.qualities.clear();
                    self.status_msg.clear();
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some(res) = self.stream_slot.poll() {
            match res {
                Ok((streams, quals)) => {
                    self.resolved_streams = streams;
                    self.qualities = quals;
                    self.selected_quality_idx = 0;
                    self.status_msg = format!("{} stream options ready", self.qualities.len().max(self.resolved_streams.len()));
                }
                Err(e) => self.status_msg = e,
            }
        }
    }

    fn fetch_trending(&mut self, state: &ShellState) {
        if self.list_slot.in_flight {
            return;
        }
        let client = state.services.anime.clone();
        self.status_msg = "Loading trending anime...".into();
        self.list_slot.spawn(move || client.popular(1, 24).map_err(|e| e.to_string()));
    }

    fn run_search(&mut self, state: &ShellState) {
        let q = self.search_input.text.trim().to_string();
        if q.is_empty() || self.list_slot.in_flight {
            return;
        }
        let client = state.services.anime.clone();
        self.tab = AnimeTab::Search;
        self.selected_detail = None;
        self.status_msg = format!("Searching '{q}'...");
        self.list_slot.spawn(move || client.search(&q, 1, 24).map_err(|e| e.to_string()));
    }

    fn open_detail(&mut self, state: &ShellState, show_id: String) {
        if self.detail_slot.in_flight {
            return;
        }
        let client = state.services.anime.clone();
        self.status_msg = "Loading episodes...".into();
        self.detail_slot.spawn(move || client.episodes(&show_id).map_err(|e| e.to_string()));
    }

    fn resolve_episode(&mut self, state: &ShellState, show_id: String, ep: String) {
        if self.stream_slot.in_flight {
            return;
        }
        self.selected_episode = Some(ep.clone());
        self.resolved_streams.clear();
        self.qualities.clear();
        let tr = self.translation;
        let client = state.services.anime.clone();
        self.status_msg = format!("Resolving Ep {ep}...");
        self.stream_slot.spawn(move || {
            let raw_links: Vec<RawSourceLink> = client
                .episode_sources(&show_id, &ep, tr)
                .map_err(|e| e.to_string())?;
            let mut all_streams = Vec::new();
            for link in raw_links.into_iter().take(4) {
                if let Ok(mut resolved) = client.resolve_stream_source(&link.source_url) {
                    all_streams.append(&mut resolved);
                }
                if !all_streams.is_empty() {
                    break;
                }
            }
            if all_streams.is_empty() {
                return Err("No playable stream found for this episode".into());
            }
            let mut quals = Vec::new();
            if let Some(first_hls) = all_streams.iter().find(|s| s.is_m3u8) {
                if let Ok(q) = client.fetch_m3u8_qualities(&first_hls.url, first_hls.referer.as_deref()) {
                    quals = q;
                }
            }
            Ok((all_streams, quals))
        });
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(state);
        if !state.is_open(PanelId::Anime) {
            return;
        }
        if !self.trending_loaded {
            self.trending_loaded = true;
            self.translation = state.anime_library.preferred_translation;
            if state.anime_results.is_empty() {
                self.fetch_trending(state);
            }
        }

        let rect = anchor_panel(state, ctx.s(560.0), ctx.s(660.0), PanelCorner::TopLeft);
        let inner = draw_panel_shell(ctx, rect, "Anime Streamer", Some(PanelId::Anime), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let tab_idx = match self.tab {
            AnimeTab::Trending => 0,
            AnimeTab::Search => 1,
            AnimeTab::Library => 2,
        };
        if let Some(t) = draw_tab_bar(
            ctx,
            Rect::new(inner.x, inner.y, inner.w, ctx.s(30.0)),
            &[("Trending", "play_arrow"), ("Search", "search"), ("Library", "widgets")],
            tab_idx,
        ) {
            self.selected_detail = None;
            self.tab = match t {
                0 => {
                    if state.anime_results.is_empty() {
                        self.fetch_trending(state);
                    }
                    AnimeTab::Trending
                }
                1 => AnimeTab::Search,
                _ => AnimeTab::Library,
            };
        }

        let search_y = inner.y + ctx.s(36.0);
        let go_w = ctx.s(68.0);
        let sub = draw_text_field(
            ctx,
            Rect::new(inner.x, search_y, inner.w - go_w - ctx.s(6.0), ctx.s(30.0)),
            &mut self.search_input,
            "anime_search",
        );
        let clk = draw_button(
            ctx,
            Rect::new(inner.right() - go_w, search_y, go_w, ctx.s(30.0)),
            "Find",
            Some("search"),
            false,
        );
        if sub || clk {
            self.run_search(state);
        }

        let body_y = search_y + ctx.s(38.0);
        let body = Rect::new(inner.x, body_y, inner.w, (inner.bottom() - body_y).max(120.0));

        if self.selected_detail.is_some() {
            self.render_detail(ctx, state, body);
            return;
        }

        if self.is_busy() {
            draw_spinner(ctx, Point::new(body.right() - ctx.s(14.0), body.y + ctx.s(10.0)), ctx.s(8.0), ctx.accent);
        }
        if !self.status_msg.is_empty() {
            draw_label(ctx, &self.status_msg, Rect::new(body.x, body.y, body.w - ctx.s(32.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Medium, TextAlign::CenterLeft, muted);
        }

        let vp = Rect::new(body.x, body.y + ctx.s(22.0), body.w, (body.h - ctx.s(22.0)).max(60.0));
        self.scroll.update(vp, ctx.input);

        let card_h = ctx.s(66.0);
        let gap = ctx.s(8.0);
        let mut pick_show: Option<String> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if self.tab == AnimeTab::Library {
                let total = state.anime_library.history.len() + state.anime_library.favorites.len();
                if total == 0 {
                    draw_label(ctx, "No saved anime or watch history yet.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
                } else {
                    let mut row = 0usize;
                    for h in &state.anime_library.history {
                        let cy = vp.y + row as f32 * (card_h + gap) - self.scroll.offset;
                        row += 1;
                        if cy + card_h < vp.y || cy > vp.bottom() {
                            continue;
                        }
                        let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                        draw_control_card(ctx, cr, row, ctx.input.hovered(cr));
                        draw_label(ctx, &h.title, Rect::new(cr.x + ctx.s(10.0), cr.y + ctx.s(10.0), cr.w - ctx.s(20.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                        draw_label(ctx, &format!("Last watched: Ep {} ({})", h.episode, h.translation.as_str()), Rect::new(cr.x + ctx.s(10.0), cr.y + ctx.s(34.0), cr.w - ctx.s(20.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, ctx.accent);
                        if ctx.input.clicked(cr) {
                            pick_show = Some(h.show_id.clone());
                        }
                    }
                    for fav in &state.anime_library.favorites {
                        if state.anime_library.history.iter().any(|h| h.show_id == fav.id) {
                            continue;
                        }
                        let cy = vp.y + row as f32 * (card_h + gap) - self.scroll.offset;
                        row += 1;
                        if cy + card_h < vp.y || cy > vp.bottom() {
                            continue;
                        }
                        let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                        draw_control_card(ctx, cr, row, ctx.input.hovered(cr));
                        draw_label(ctx, &fav.title, Rect::new(cr.x + ctx.s(10.0), cr.y + ctx.s(10.0), cr.w - ctx.s(20.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                        draw_label(ctx, "Favorite", Rect::new(cr.x + ctx.s(10.0), cr.y + ctx.s(34.0), cr.w - ctx.s(20.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, ctx.accent2);
                        if ctx.input.clicked(cr) {
                            pick_show = Some(fav.id.clone());
                        }
                    }
                    self.scroll.content_height = (row as f32 * (card_h + gap)).max(vp.h);
                }
            } else {
                let list = &state.anime_results;
                if list.is_empty() && !self.is_busy() {
                    draw_label(ctx, "Search for an anime above.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
                }
                for (i, show) in list.iter().enumerate() {
                    let cy = vp.y + i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                    let title = show.english_name.as_deref().filter(|s| !s.is_empty()).unwrap_or(&show.name);
                    draw_label(ctx, title, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(8.0), cr.w - ctx.s(24.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                    let score = show.score.map(|s| format!("★ {s:.1}")).unwrap_or_else(|| "★ -".into());
                    let eps = format!("Sub: {}  Dub: {}  {}", show.available_episodes.sub, show.available_episodes.dub, score);
                    draw_label(ctx, &eps, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(34.0), cr.w - ctx.s(24.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, muted);
                    if ctx.input.clicked(cr) {
                        pick_show = Some(show.id.clone());
                    }
                }
                self.scroll.content_height = (list.len() as f32 * (card_h + gap)).max(vp.h);
            }
        }
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(id) = pick_show {
            self.open_detail(state, id);
        }
    }

    fn render_detail(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let Some(det) = self.selected_detail.clone() else {
            return;
        };
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Top nav: Back + Fav + Sub/Dub/Raw
        let row_h = ctx.s(30.0);
        if draw_button(ctx, Rect::new(area.x, area.y, ctx.s(74.0), row_h), "Back", Some("chevron_left"), false) {
            self.selected_detail = None;
            return;
        }
        let is_fav = state.anime_library.is_favorite(&det.id);
        if draw_button(ctx, Rect::new(area.x + ctx.s(80.0), area.y, ctx.s(86.0), row_h), if is_fav { "Saved" } else { "Save" }, None, is_fav) {
            let title = det.english_name.clone().unwrap_or_else(|| det.name.clone());
            state.anime_library.toggle_favorite(&det.id, &title, det.thumbnail.clone());
            let _ = state.anime_library.save(&state.services.anime_library_path());
        }
        let mut tx = area.right() - ctx.s(162.0);
        for (tr, lbl) in [(TranslationType::Sub, "Sub"), (TranslationType::Dub, "Dub"), (TranslationType::Raw, "Raw")] {
            if draw_chip(ctx, Rect::new(tx, area.y, ctx.s(50.0), row_h), lbl, self.translation == tr) {
                self.translation = tr;
                state.anime_library.preferred_translation = tr;
                let _ = state.anime_library.save(&state.services.anime_library_path());
            }
            tx += ctx.s(54.0);
        }

        let mut y = area.y + row_h + ctx.s(8.0);
        let title = det.english_name.as_deref().filter(|s| !s.is_empty()).unwrap_or(&det.name);
        draw_label(ctx, title, Rect::new(area.x, y, area.w, ctx.s(22.0)), ctx.s(14.5), FontWeight::Bold, TextAlign::CenterLeft, ink);
        y += ctx.s(24.0);

        let eps = match self.translation {
            TranslationType::Sub => &det.sub_episodes,
            TranslationType::Dub => &det.dub_episodes,
            TranslationType::Raw => &det.raw_episodes,
        };

        // Stream player / quality bar if an episode is resolved
        let player_bar_h = if self.selected_episode.is_some() { ctx.s(88.0) } else { 0.0 };
        let vp_h = (area.bottom() - y - player_bar_h - ctx.s(8.0)).max(90.0);
        let vp = Rect::new(area.x, y, area.w, vp_h);
        self.ep_scroll.update(vp, ctx.input);

        let watched = state
            .anime_library
            .history
            .iter()
            .find(|h| h.show_id == det.id)
            .map(|h| h.watched_episodes.clone())
            .unwrap_or_default();

        let cols = 5usize;
        let gap = ctx.s(6.0);
        let cell_w = ((vp.w - ctx.s(10.0) - gap * (cols as f32 - 1.0)) / cols as f32).max(ctx.s(52.0));
        let cell_h = ctx.s(34.0);
        let total_rows = eps.len().div_ceil(cols);
        self.ep_scroll.content_height = (total_rows as f32 * (cell_h + gap)).max(vp.h);
        let mut clicked_ep: Option<String> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if eps.is_empty() {
                draw_label(ctx, "No episodes available for this audio type.", vp, ctx.s(12.0), FontWeight::Regular, TextAlign::Center, muted);
            } else {
                for (i, ep) in eps.iter().enumerate() {
                    let r = i / cols;
                    let c = i % cols;
                    let cy = vp.y + r as f32 * (cell_h + gap) - self.ep_scroll.offset;
                    if cy + cell_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let er = Rect::new(vp.x + c as f32 * (cell_w + gap), cy, cell_w, cell_h);
                    let sel = self.selected_episode.as_deref() == Some(ep.as_str());
                    let seen = watched.contains(ep);
                    let lbl = if seen { format!("✓ {ep}") } else { format!("Ep {ep}") };
                    if draw_chip(ctx, er, &lbl, sel) {
                        clicked_ep = Some(ep.clone());
                    }
                }
            }
        }
        draw_scrollbar(ctx, vp, &self.ep_scroll);

        if let Some(ep) = clicked_ep {
            self.resolve_episode(state, det.id.clone(), ep);
        }

        if let Some(ref ep) = self.selected_episode.clone() {
            let p_r = Rect::new(area.x, vp.bottom() + ctx.s(8.0), area.w, player_bar_h);
            draw_control_card(ctx, p_r, 1, !self.resolved_streams.is_empty());
            let pin = p_r.inset(ctx.s(10.0), ctx.s(8.0));

            draw_label(
                ctx,
                &format!("Episode {ep}  ·  {}", self.status_msg),
                Rect::new(pin.x, pin.y, pin.w, ctx.s(18.0)),
                ctx.s(11.5),
                FontWeight::SemiBold,
                TextAlign::CenterLeft,
                ink,
            );

            // Quality pills
            let qy = pin.y + ctx.s(22.0);
            let mut qx = pin.x;
            if !self.qualities.is_empty() {
                for (i, q) in self.qualities.iter().enumerate().take(4) {
                    let qw = ctx.s(60.0);
                    if draw_chip(ctx, Rect::new(qx, qy, qw, ctx.s(24.0)), &q.label, self.selected_quality_idx == i) {
                        self.selected_quality_idx = i;
                    }
                    qx += qw + ctx.s(6.0);
                }
            }

            let play_url = self
                .qualities
                .get(self.selected_quality_idx)
                .map(|q| (q.url.clone(), self.resolved_streams.first().and_then(|s| s.referer.clone())))
                .or_else(|| self.resolved_streams.first().map(|s| (s.url.clone(), s.referer.clone())));

            let by = pin.bottom() - ctx.s(28.0);
            if let Some((url, referer)) = play_url {
                let half = (pin.w - ctx.s(8.0)) * 0.5;
                if draw_button(ctx, Rect::new(pin.x, by, half, ctx.s(28.0)), "Play (mpv / ffplay)", Some("play_arrow"), true) {
                    let show_title = format!("{title} - Ep {ep}");
                    let _ = launch_player(&url, Some(&show_title), referer.as_deref(), PlayerKind::Auto);
                    state.anime_library.record_progress(&det.id, title, ep, self.translation, 0);
                    let _ = state.anime_library.save(&state.services.anime_library_path());
                }
                if draw_button(ctx, Rect::new(pin.x + half + ctx.s(8.0), by, half, ctx.s(28.0)), "Open Stream URL", Some("public"), false) {
                    open_url(&url);
                    state.anime_library.record_progress(&det.id, title, ep, self.translation, 0);
                    let _ = state.anime_library.save(&state.services.anime_library_path());
                }
            }
        }
    }
}

// ============================================================================
// 2. MangaReaderView
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MangaViewMode {
    Search,
    Library,
    Detail,
    Reader,
}

pub struct MangaReaderView {
    pub mode: MangaViewMode,
    pub search_input: TextInputState,
    pub hot_results: Vec<MangaSummary>,
    pub selected_series: Option<MangaSeriesInfo>,
    pub selected_chapter_idx: usize,
    pub pages: Vec<MangaPage>,
    pub current_page: usize,
    pub webtoon_mode: bool,
    pub zoom: f32,
    pub scroll: ScrollState,
    pub reader_scroll: ScrollState,
    pub status_msg: String,
    client: Option<Arc<MangaClient>>,
    list_slot: AsyncSlot<Result<Vec<MangaSummary>, String>>,
    info_slot: AsyncSlot<Result<MangaSeriesInfo, String>>,
    pages_slot: AsyncSlot<Result<Vec<MangaPage>, String>>,
    img_slot: AsyncSlot<(String, Result<Vec<u8>, String>)>,
    prefetch_slot: AsyncSlot<(String, Result<Vec<u8>, String>)>,
    hot_loaded: bool,
    requested_keys: std::collections::HashSet<String>,
}

impl Default for MangaReaderView {
    fn default() -> Self {
        Self::new()
    }
}

impl MangaReaderView {
    pub fn new() -> Self {
        Self {
            mode: MangaViewMode::Search,
            search_input: TextInputState::with_placeholder("Search manga on WeebCentral..."),
            hot_results: Vec::new(),
            selected_series: None,
            selected_chapter_idx: 0,
            pages: Vec::new(),
            current_page: 0,
            webtoon_mode: false,
            zoom: 1.0,
            scroll: ScrollState::default(),
            reader_scroll: ScrollState::default(),
            status_msg: String::new(),
            client: None,
            list_slot: AsyncSlot::default(),
            info_slot: AsyncSlot::default(),
            pages_slot: AsyncSlot::default(),
            img_slot: AsyncSlot::default(),
            prefetch_slot: AsyncSlot::default(),
            hot_loaded: false,
            requested_keys: std::collections::HashSet::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.list_slot.in_flight
            || self.info_slot.in_flight
            || self.pages_slot.in_flight
            || self.img_slot.in_flight
    }

    fn ensure_client(&mut self) -> Arc<MangaClient> {
        self.client
            .get_or_insert_with(|| Arc::new(MangaClient::new()))
            .clone()
    }

    fn poll_workers(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if let Some(res) = self.list_slot.poll() {
            match res {
                Ok(list) => {
                    self.status_msg = format!("{} manga", list.len());
                    self.hot_results = list.clone();
                    state.manga_results = list;
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some(res) = self.info_slot.poll() {
            match res {
                Ok(info) => {
                    self.selected_series = Some(info);
                    self.mode = MangaViewMode::Detail;
                    self.status_msg.clear();
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some(res) = self.pages_slot.poll() {
            match res {
                Ok(pages) => {
                    self.pages = pages;
                    self.current_page = 0;
                    self.requested_keys.clear();
                    self.mode = MangaViewMode::Reader;
                    self.status_msg = format!("{} pages", self.pages.len());
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some((key, res)) = self.img_slot.poll() {
            if let Ok(bytes) = res {
                let _ = ctx.bitmaps.insert_bytes(ctx.gpu, key, &bytes, false);
            }
        }
        if let Some((key, res)) = self.prefetch_slot.poll() {
            if let Ok(bytes) = res {
                let _ = ctx.bitmaps.insert_bytes(ctx.gpu, key, &bytes, false);
            }
        }
    }

    fn request_page_image(&mut self, ctx: &mut UiCtx<'_>, url: &str, prefetch: bool) {
        let key = format!("manga:{url}");
        if ctx.bitmaps.get(&key).is_some() || self.requested_keys.contains(&key) {
            return;
        }
        let in_flight = if prefetch {
            self.prefetch_slot.in_flight
        } else {
            self.img_slot.in_flight
        };
        if in_flight {
            return;
        }
        let client = self.ensure_client();
        self.requested_keys.insert(key.clone());
        let u = url.to_string();
        let slot = if prefetch {
            &mut self.prefetch_slot
        } else {
            &mut self.img_slot
        };
        slot.spawn(move || {
            let res = client.fetch_image_bytes(&u).map_err(|e| e.to_string());
            (key, res)
        });
    }

    pub fn step_page(&mut self, delta: isize, state: &mut ShellState) {
        if self.pages.is_empty() {
            return;
        }
        let max = self.pages.len().saturating_sub(1) as isize;
        self.current_page = (self.current_page as isize + delta).clamp(0, max) as usize;
        self.reader_scroll.offset = 0.0;
        self.reader_scroll.target = 0.0;
        self.persist_progress(state);
    }

    fn persist_progress(&self, state: &mut ShellState) {
        if let Some(ref s) = self.selected_series {
            if let Some(ch) = s.chapters.get(self.selected_chapter_idx) {
                state.manga_library.mark_progress(&s.id, &ch.id, self.current_page);
                let _ = state.manga_library.save(&state.services.manga_library_path());
            }
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(ctx, state);
        if !state.is_open(PanelId::Manga) {
            return;
        }
        if !self.hot_loaded {
            self.hot_loaded = true;
            if state.manga_results.is_empty() && !self.list_slot.in_flight {
                let client = self.ensure_client();
                self.status_msg = "Loading hot manga...".into();
                self.list_slot.spawn(move || client.hot().map_err(|e| e.to_string()));
            }
        }

        let panel_w = if self.mode == MangaViewMode::Reader {
            (state.screen_w - ctx.s(80.0)).min(ctx.s(920.0))
        } else {
            ctx.s(600.0)
        };
        let panel_h = (state.screen_h - ctx.s(40.0)).min(ctx.s(720.0));
        let rect = anchor_panel(state, panel_w, panel_h, PanelCorner::TopLeft);
        let inner = draw_panel_shell(ctx, rect, "Manga Reader", Some(PanelId::Manga), state);

        if self.mode == MangaViewMode::Reader {
            self.render_reader(ctx, state, inner);
            return;
        }

        let tab_idx = if self.mode == MangaViewMode::Library { 1 } else { 0 };
        if let Some(t) = draw_tab_bar(
            ctx,
            Rect::new(inner.x, inner.y, inner.w, ctx.s(30.0)),
            &[("Browse / Search", "search"), ("Library", "widgets")],
            tab_idx,
        ) {
            self.mode = if t == 0 { MangaViewMode::Search } else { MangaViewMode::Library };
        }

        let sy = inner.y + ctx.s(36.0);
        let go_w = ctx.s(68.0);
        let sub = draw_text_field(
            ctx,
            Rect::new(inner.x, sy, inner.w - go_w - ctx.s(6.0), ctx.s(30.0)),
            &mut self.search_input,
            "manga_search",
        );
        let clk = draw_button(
            ctx,
            Rect::new(inner.right() - go_w, sy, go_w, ctx.s(30.0)),
            "Search",
            None,
            false,
        );
        if (sub || clk) && !self.search_input.text.trim().is_empty() && !self.list_slot.in_flight {
            let q = self.search_input.text.trim().to_string();
            let client = self.ensure_client();
            self.mode = MangaViewMode::Search;
            self.status_msg = format!("Searching '{q}'...");
            self.list_slot.spawn(move || client.search(&q, 1).map_err(|e| e.to_string()));
        }

        let body = Rect::new(inner.x, sy + ctx.s(38.0), inner.w, (inner.bottom() - sy - ctx.s(38.0)).max(100.0));
        if self.mode == MangaViewMode::Detail {
            self.render_detail(ctx, state, body);
            return;
        }

        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);
        if !self.status_msg.is_empty() {
            draw_label(ctx, &self.status_msg, Rect::new(body.x, body.y, body.w, ctx.s(18.0)), ctx.s(11.0), FontWeight::Medium, TextAlign::CenterLeft, muted);
        }
        let vp = Rect::new(body.x, body.y + ctx.s(20.0), body.w, (body.h - ctx.s(20.0)).max(60.0));
        self.scroll.update(vp, ctx.input);

        let card_h = ctx.s(64.0);
        let gap = ctx.s(8.0);
        let mut pick_url: Option<String> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if self.mode == MangaViewMode::Library {
                let favs = &state.manga_library.favorites;
                if favs.is_empty() {
                    draw_label(ctx, "No favorite manga yet.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
                }
                for (i, fav) in favs.iter().enumerate() {
                    let cy = vp.y + i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                    draw_label(ctx, &fav.title, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(10.0), cr.w - ctx.s(24.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                    draw_label(ctx, &fav.id, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(34.0), cr.w - ctx.s(24.0), ctx.s(18.0)), ctx.s(10.5), FontWeight::Regular, TextAlign::CenterLeft, muted);
                    if ctx.input.clicked(cr) {
                        pick_url = Some(fav.url.clone());
                    }
                }
                self.scroll.content_height = (favs.len() as f32 * (card_h + gap)).max(vp.h);
            } else {
                let list = if state.manga_results.is_empty() { &self.hot_results } else { &state.manga_results };
                for (i, m) in list.iter().enumerate() {
                    let cy = vp.y + i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                    draw_label(ctx, &m.title, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(10.0), cr.w - ctx.s(24.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                    let sub_t = m.latest_chapter.as_deref().unwrap_or("WeebCentral");
                    draw_label(ctx, sub_t, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(34.0), cr.w - ctx.s(24.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, muted);
                    if ctx.input.clicked(cr) {
                        pick_url = Some(m.url.clone());
                    }
                }
                self.scroll.content_height = (list.len() as f32 * (card_h + gap)).max(vp.h);
            }
        }
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(u) = pick_url {
            if !self.info_slot.in_flight {
                let client = self.ensure_client();
                self.status_msg = "Loading series chapters...".into();
                self.info_slot.spawn(move || client.info(&u).map_err(|e| e.to_string()));
            }
        }
    }

    fn render_detail(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let Some(series) = self.selected_series.clone() else {
            self.mode = MangaViewMode::Search;
            return;
        };
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let row_h = ctx.s(30.0);
        if draw_button(ctx, Rect::new(area.x, area.y, ctx.s(74.0), row_h), "Back", Some("chevron_left"), false) {
            self.mode = MangaViewMode::Search;
            return;
        }
        let is_fav = state.manga_library.is_favorite(&series.id);
        if draw_button(ctx, Rect::new(area.x + ctx.s(80.0), area.y, ctx.s(94.0), row_h), if is_fav { "Favorited" } else { "Favorite" }, None, is_fav) {
            state.manga_library.toggle_favorite(&series.id, &series.title, series.cover_url.clone(), &series.url);
            let _ = state.manga_library.save(&state.services.manga_library_path());
        }

        let mut y = area.y + row_h + ctx.s(8.0);
        draw_label(ctx, &series.title, Rect::new(area.x, y, area.w, ctx.s(22.0)), ctx.s(15.0), FontWeight::Bold, TextAlign::CenterLeft, ink);
        y += ctx.s(24.0);

        let vp = Rect::new(area.x, y, area.w, (area.bottom() - y).max(80.0));
        self.scroll.update(vp, ctx.input);

        let read_chs = state
            .manga_library
            .history
            .iter()
            .find(|h| h.series_id == series.id)
            .map(|h| h.read_chapters.clone())
            .unwrap_or_default();

        let ch_h = ctx.s(36.0);
        let gap = ctx.s(4.0);
        let mut pick_ch: Option<usize> = None;
        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            for (i, ch) in series.chapters.iter().enumerate() {
                let cy = vp.y + i as f32 * (ch_h + gap) - self.scroll.offset;
                if cy + ch_h < vp.y || cy > vp.bottom() {
                    continue;
                }
                let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), ch_h);
                let seen = read_chs.contains(&ch.id);
                draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                let title = if seen { format!("✓ {}", ch.title) } else { ch.title.clone() };
                draw_label(ctx, &title, Rect::new(cr.x + ctx.s(10.0), cr.y, cr.w - ctx.s(20.0), cr.h), ctx.s(12.0), FontWeight::Medium, TextAlign::CenterLeft, if seen { muted } else { ink });
                if ctx.input.clicked(cr) {
                    pick_ch = Some(i);
                }
            }
        }
        self.scroll.content_height = (series.chapters.len() as f32 * (ch_h + gap)).max(vp.h);
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(ci) = pick_ch {
            self.selected_chapter_idx = ci;
            if let Some(ch) = series.chapters.get(ci) {
                let client = self.ensure_client();
                let ch_id = ch.id.clone();
                self.status_msg = format!("Loading {}...", ch.title);
                self.pages_slot.spawn(move || client.pages(&ch_id).map_err(|e| e.to_string()));
            }
        }
    }

    fn render_reader(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        if ctx.active_focus.is_none() {
            if ctx.input.key_pressed(0x25) {
                self.step_page(-1, state);
            } else if ctx.input.key_pressed(0x27) {
                self.step_page(1, state);
            }
        }

        // Toolbar
        let top_h = ctx.s(30.0);
        if draw_button(ctx, Rect::new(area.x, area.y, ctx.s(76.0), top_h), "Chapters", Some("chevron_left"), false) {
            self.mode = MangaViewMode::Detail;
            return;
        }
        if draw_button(ctx, Rect::new(area.x + ctx.s(82.0), area.y, ctx.s(54.0), top_h), "Prev", None, false) {
            self.step_page(-1, state);
        }
        if draw_button(ctx, Rect::new(area.x + ctx.s(140.0), area.y, ctx.s(54.0), top_h), "Next", None, false) {
            self.step_page(1, state);
        }
        let page_str = format!("Page {}/{}", self.current_page + 1, self.pages.len().max(1));
        draw_label(
            ctx,
            &page_str,
            Rect::new(area.x + ctx.s(202.0), area.y, ctx.s(110.0), top_h),
            ctx.s(12.0),
            FontWeight::SemiBold,
            TextAlign::CenterLeft,
            ink,
        );

        let mode_lbl = if self.webtoon_mode { "Webtoon" } else { "Single Fit" };
        if draw_chip(ctx, Rect::new(area.right() - ctx.s(210.0), area.y, ctx.s(92.0), top_h), mode_lbl, self.webtoon_mode) {
            self.webtoon_mode = !self.webtoon_mode;
            self.reader_scroll.offset = 0.0;
            self.reader_scroll.target = 0.0;
        }
        if draw_button(ctx, Rect::new(area.right() - ctx.s(112.0), area.y, ctx.s(32.0), top_h), "-", None, false) {
            self.zoom = (self.zoom - 0.15).max(0.5);
        }
        if draw_button(ctx, Rect::new(area.right() - ctx.s(76.0), area.y, ctx.s(40.0), top_h), &format!("{}%", (self.zoom * 100.0).round() as i32), None, false) {
            self.zoom = 1.0;
        }
        if draw_button(ctx, Rect::new(area.right() - ctx.s(32.0), area.y, ctx.s(32.0), top_h), "+", None, false) {
            self.zoom = (self.zoom + 0.15).min(2.5);
        }

        let vp = Rect::new(area.x, area.y + top_h + ctx.s(8.0), area.w, (area.h - top_h - ctx.s(8.0)).max(120.0));
        draw_control_card(ctx, vp, 0, false);

        if self.pages.is_empty() {
            draw_label(ctx, "Loading pages...", vp, ctx.s(13.0), FontWeight::Regular, TextAlign::Center, muted);
            return;
        }

        if self.webtoon_mode {
            self.reader_scroll.update(vp, ctx.input);
            let target_w = ((vp.w - ctx.s(24.0)) * self.zoom).min(vp.w - ctx.s(12.0));
            let mut y = vp.y + ctx.s(8.0) - self.reader_scroll.offset;
            let mut total_h = ctx.s(16.0);

            {
                let _clip = ClipGuard::push(ctx.draw, vp);
                for i in 0..self.pages.len() {
                    let url = self.pages[i].image_url.clone();
                    let key = format!("manga:{url}");
                    let bmp_opt = ctx.bitmaps.get(&key).cloned();
                    let est_h = if let Some(ref bmp) = bmp_opt {
                        (target_w * (bmp.height as f32 / bmp.width.max(1) as f32)).max(ctx.s(200.0))
                    } else {
                        ctx.s(520.0)
                    };
                    let visible = y + est_h >= vp.y - ctx.s(300.0) && y <= vp.bottom() + ctx.s(300.0);
                    if visible {
                        if let Some(bmp) = bmp_opt {
                            let dr = Rect::new(vp.center().x - target_w * 0.5, y, target_w, est_h);
                            ctx.draw.draw_bitmap(&bmp.bitmap, dr, None, 1.0);
                        } else {
                            self.request_page_image(ctx, &url, false);
                            let dr = Rect::new(vp.center().x - target_w * 0.5, y, target_w, est_h);
                            ctx.draw.fill_rounded_rect(dr, 8.0, 8.0, ctx.colors.role("surface_container_low"));
                            draw_label(ctx, &format!("Loading page {}...", i + 1), dr, ctx.s(12.0), FontWeight::Medium, TextAlign::Center, muted);
                        }
                    }
                    y += est_h + ctx.s(4.0);
                    total_h += est_h + ctx.s(4.0);
                }
            }
            self.reader_scroll.content_height = total_h.max(vp.h);
            draw_scrollbar(ctx, vp, &self.reader_scroll);
        } else {
            let cur_url = self.pages[self.current_page].image_url.clone();
            let key = format!("manga:{cur_url}");
            if let Some(bmp) = ctx.bitmaps.get(&key).cloned() {
                let scale = ((vp.w - ctx.s(16.0)) / bmp.width.max(1) as f32)
                    .min((vp.h - ctx.s(16.0)) / bmp.height.max(1) as f32)
                    * self.zoom;
                let dw = bmp.width as f32 * scale;
                let dh = bmp.height as f32 * scale;
                let dr = Rect::new(vp.center().x - dw * 0.5, vp.center().y - dh * 0.5, dw, dh);
                let _clip = ClipGuard::push(ctx.draw, vp);
                ctx.draw.draw_bitmap(&bmp.bitmap, dr, None, 1.0);
                // Pre-fetch next page in background
                if let Some(next_pg) = self.pages.get(self.current_page + 1) {
                    let nu = next_pg.image_url.clone();
                    self.request_page_image(ctx, &nu, true);
                }
            } else {
                self.request_page_image(ctx, &cur_url, false);
                draw_spinner(ctx, vp.center(), ctx.s(16.0), ctx.accent);
            }
            // Click left/right half of page to navigate
            let left_half = Rect::new(vp.x, vp.y, vp.w * 0.35, vp.h);
            let right_half = Rect::new(vp.x + vp.w * 0.65, vp.y, vp.w * 0.35, vp.h);
            if ctx.input.clicked(left_half) {
                self.step_page(-1, state);
            } else if ctx.input.clicked(right_half) {
                self.step_page(1, state);
            }
        }
    }
}

// ============================================================================
// 3. NovelReaderView
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NovelViewMode {
    Search,
    Library,
    Detail,
    Reader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NovelTheme {
    Paper,
    Dark,
    Sepia,
}

impl NovelTheme {
    pub fn colors(self) -> (Rgba, Rgba) {
        match self {
            Self::Paper => (Rgba::from_rgb_u8(0xf6, 0xf1, 0xe4), Rgba::from_rgb_u8(0x28, 0x22, 0x1a)),
            Self::Dark => (Rgba::from_rgb_u8(0x16, 0x16, 0x1e), Rgba::from_rgb_u8(0xe2, 0xdf, 0xea)),
            Self::Sepia => (Rgba::from_rgb_u8(0xec, 0xdf, 0xc6), Rgba::from_rgb_u8(0x3b, 0x2d, 0x1d)),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Paper => "Paper",
            Self::Dark => "Dark",
            Self::Sepia => "Sepia",
        }
    }
}

pub struct NovelReaderView {
    pub provider: NovelProvider,
    pub mode: NovelViewMode,
    pub reader_theme: NovelTheme,
    pub search_input: TextInputState,
    pub selected_info: Option<NovelInfo>,
    pub selected_chapter_idx: usize,
    pub current_chapter: Option<NovelChapterContent>,
    pub scroll: ScrollState,
    pub reader_scroll: ScrollState,
    pub status_msg: String,
    client: Option<Arc<NovelClient>>,
    list_slot: AsyncSlot<Result<Vec<NovelSummary>, String>>,
    info_slot: AsyncSlot<Result<NovelInfo, String>>,
    chapter_slot: AsyncSlot<Result<NovelChapterContent, String>>,
    hot_loaded: bool,
}

impl Default for NovelReaderView {
    fn default() -> Self {
        Self::new()
    }
}

impl NovelReaderView {
    pub fn new() -> Self {
        Self {
            provider: NovelProvider::FreeWebNovel,
            mode: NovelViewMode::Search,
            reader_theme: NovelTheme::Paper,
            search_input: TextInputState::with_placeholder("Search web novels..."),
            selected_info: None,
            selected_chapter_idx: 0,
            current_chapter: None,
            scroll: ScrollState::default(),
            reader_scroll: ScrollState::default(),
            status_msg: String::new(),
            client: None,
            list_slot: AsyncSlot::default(),
            info_slot: AsyncSlot::default(),
            chapter_slot: AsyncSlot::default(),
            hot_loaded: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.list_slot.in_flight || self.info_slot.in_flight || self.chapter_slot.in_flight
    }

    fn ensure_client(&mut self, state: &ShellState) -> Arc<NovelClient> {
        let dir = state.paths.cache_dir.join("novel_chapters");
        self.client
            .get_or_insert_with(|| Arc::new(NovelClient::new(dir)))
            .clone()
    }

    fn poll_workers(&mut self, state: &mut ShellState) {
        if let Some(res) = self.list_slot.poll() {
            match res {
                Ok(list) => {
                    self.status_msg = format!("{} novels", list.len());
                    state.novel_results = list;
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some(res) = self.info_slot.poll() {
            match res {
                Ok(info) => {
                    self.selected_info = Some(info);
                    self.mode = NovelViewMode::Detail;
                    self.status_msg.clear();
                }
                Err(e) => self.status_msg = e,
            }
        }
        if let Some(res) = self.chapter_slot.poll() {
            match res {
                Ok(ch) => {
                    self.current_chapter = Some(ch);
                    self.reader_scroll.offset = 0.0;
                    self.reader_scroll.target = 0.0;
                    self.mode = NovelViewMode::Reader;
                    self.status_msg.clear();
                }
                Err(e) => self.status_msg = e,
            }
        }
    }

    fn open_chapter(&mut self, state: &ShellState, ch_idx: usize) {
        let Some((prov, nid, url, ch_title)) = self.selected_info.as_ref().and_then(|info| {
            info.chapters
                .get(ch_idx)
                .map(|ch| (info.provider, info.id.clone(), ch.url.clone(), ch.title.clone()))
        }) else {
            return;
        };
        if self.chapter_slot.in_flight {
            return;
        }
        self.selected_chapter_idx = ch_idx;
        let client = self.ensure_client(state);
        self.status_msg = format!("Loading {ch_title}...");
        self.chapter_slot.spawn(move || client.chapter(prov, &nid, &url).map_err(|e| e.to_string()));
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(state);
        if !state.is_open(PanelId::Novel) {
            return;
        }
        if !self.hot_loaded {
            self.hot_loaded = true;
            if state.novel_results.is_empty() && !self.list_slot.in_flight {
                let client = self.ensure_client(state);
                let p = self.provider;
                self.status_msg = "Loading popular novels...".into();
                self.list_slot.spawn(move || client.hot(p, 1).map_err(|e| e.to_string()));
            }
        }

        let panel_w = if self.mode == NovelViewMode::Reader {
            (state.screen_w - ctx.s(120.0)).min(ctx.s(780.0))
        } else {
            ctx.s(600.0)
        };
        let panel_h = (state.screen_h - ctx.s(40.0)).min(ctx.s(720.0));
        let rect = anchor_panel(state, panel_w, panel_h, PanelCorner::TopRight);
        let inner = draw_panel_shell(ctx, rect, "Novel Reader", Some(PanelId::Novel), state);

        if self.mode == NovelViewMode::Reader {
            self.render_reader(ctx, state, inner);
            return;
        }

        let tab_idx = if self.mode == NovelViewMode::Library { 1 } else { 0 };
        if let Some(t) = draw_tab_bar(
            ctx,
            Rect::new(inner.x, inner.y, inner.w, ctx.s(30.0)),
            &[("Browse / Search", "search"), ("Library", "widgets")],
            tab_idx,
        ) {
            self.mode = if t == 0 { NovelViewMode::Search } else { NovelViewMode::Library };
        }

        // Provider chips
        let py = inner.y + ctx.s(36.0);
        let mut px = inner.x;
        for (prov, lbl) in [
            (NovelProvider::FreeWebNovel, "FreeWebNovel"),
            (NovelProvider::Chikari, "Chikari"),
            (NovelProvider::NovelArrow, "NovelArrow"),
        ] {
            let pw = ctx.s(110.0);
            if draw_chip(ctx, Rect::new(px, py, pw, ctx.s(26.0)), lbl, self.provider == prov) {
                self.provider = prov;
                let client = self.ensure_client(state);
                self.status_msg = format!("Loading {lbl}...");
                self.list_slot.spawn(move || client.hot(prov, 1).map_err(|e| e.to_string()));
            }
            px += pw + ctx.s(6.0);
        }

        let sy = py + ctx.s(32.0);
        let go_w = ctx.s(68.0);
        let sub = draw_text_field(
            ctx,
            Rect::new(inner.x, sy, inner.w - go_w - ctx.s(6.0), ctx.s(30.0)),
            &mut self.search_input,
            "novel_search",
        );
        let clk = draw_button(ctx, Rect::new(inner.right() - go_w, sy, go_w, ctx.s(30.0)), "Search", None, false);
        if (sub || clk) && !self.search_input.text.trim().is_empty() && !self.list_slot.in_flight {
            let q = self.search_input.text.trim().to_string();
            let client = self.ensure_client(state);
            let prov = self.provider;
            self.mode = NovelViewMode::Search;
            self.status_msg = format!("Searching '{q}'...");
            self.list_slot.spawn(move || client.search(prov, &q, 1).map_err(|e| e.to_string()));
        }

        let body = Rect::new(inner.x, sy + ctx.s(38.0), inner.w, (inner.bottom() - sy - ctx.s(38.0)).max(100.0));
        if self.mode == NovelViewMode::Detail {
            self.render_detail(ctx, state, body);
            return;
        }

        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);
        if !self.status_msg.is_empty() {
            draw_label(ctx, &self.status_msg, Rect::new(body.x, body.y, body.w, ctx.s(18.0)), ctx.s(11.0), FontWeight::Medium, TextAlign::CenterLeft, muted);
        }
        let vp = Rect::new(body.x, body.y + ctx.s(20.0), body.w, (body.h - ctx.s(20.0)).max(60.0));
        self.scroll.update(vp, ctx.input);

        let card_h = ctx.s(62.0);
        let gap = ctx.s(8.0);
        let mut pick: Option<(NovelProvider, String)> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if self.mode == NovelViewMode::Library {
                let favs = &state.novel_library.favorites;
                if favs.is_empty() {
                    draw_label(ctx, "No favorite novels saved.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
                }
                for (i, fav) in favs.iter().enumerate() {
                    let cy = vp.y + i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                    draw_label(ctx, &fav.title, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(10.0), cr.w - ctx.s(24.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                    draw_label(ctx, fav.provider.id(), Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(34.0), cr.w - ctx.s(24.0), ctx.s(18.0)), ctx.s(10.5), FontWeight::Regular, TextAlign::CenterLeft, ctx.accent);
                    if ctx.input.clicked(cr) {
                        pick = Some((fav.provider, fav.url.clone()));
                    }
                }
                self.scroll.content_height = (favs.len() as f32 * (card_h + gap)).max(vp.h);
            } else {
                for (i, nov) in state.novel_results.iter().enumerate() {
                    let cy = vp.y + i as f32 * (card_h + gap) - self.scroll.offset;
                    if cy + card_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), card_h);
                    draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                    draw_label(ctx, &nov.title, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(10.0), cr.w - ctx.s(24.0), ctx.s(22.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
                    let sub_t = nov.latest_chapter.as_deref().or(nov.author.as_deref()).unwrap_or(nov.provider.id());
                    draw_label(ctx, sub_t, Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(34.0), cr.w - ctx.s(24.0), ctx.s(18.0)), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, muted);
                    if ctx.input.clicked(cr) {
                        pick = Some((nov.provider, nov.url.clone()));
                    }
                }
                self.scroll.content_height = (state.novel_results.len() as f32 * (card_h + gap)).max(vp.h);
            }
        }
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some((prov, url)) = pick {
            if !self.info_slot.in_flight {
                let client = self.ensure_client(state);
                self.status_msg = "Loading chapters...".into();
                self.info_slot.spawn(move || client.info(prov, &url).map_err(|e| e.to_string()));
            }
        }
    }

    fn render_detail(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let Some(info) = self.selected_info.clone() else {
            self.mode = NovelViewMode::Search;
            return;
        };
        let ink = panel_ink(ctx);
        let row_h = ctx.s(30.0);
        if draw_button(ctx, Rect::new(area.x, area.y, ctx.s(74.0), row_h), "Back", Some("chevron_left"), false) {
            self.mode = NovelViewMode::Search;
            return;
        }
        let is_fav = state.novel_library.is_favorite(info.provider, &info.id);
        if draw_button(ctx, Rect::new(area.x + ctx.s(80.0), area.y, ctx.s(94.0), row_h), if is_fav { "Favorited" } else { "Favorite" }, None, is_fav) {
            state.novel_library.toggle_favorite(info.provider, &info.id, &info.title, info.cover_url.clone(), &info.url);
            let _ = state.novel_library.save(&state.services.novel_library_path());
        }

        let mut y = area.y + row_h + ctx.s(8.0);
        draw_label(ctx, &info.title, Rect::new(area.x, y, area.w, ctx.s(22.0)), ctx.s(15.0), FontWeight::Bold, TextAlign::CenterLeft, ink);
        y += ctx.s(26.0);

        let vp = Rect::new(area.x, y, area.w, (area.bottom() - y).max(80.0));
        self.scroll.update(vp, ctx.input);
        let ch_h = ctx.s(34.0);
        let gap = ctx.s(4.0);
        let mut pick_ch: Option<usize> = None;
        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            for (i, ch) in info.chapters.iter().enumerate() {
                let cy = vp.y + i as f32 * (ch_h + gap) - self.scroll.offset;
                if cy + ch_h < vp.y || cy > vp.bottom() {
                    continue;
                }
                let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), ch_h);
                draw_control_card(ctx, cr, i, ctx.input.hovered(cr));
                draw_label(ctx, &ch.title, Rect::new(cr.x + ctx.s(10.0), cr.y, cr.w - ctx.s(20.0), cr.h), ctx.s(12.0), FontWeight::Medium, TextAlign::CenterLeft, ink);
                if ctx.input.clicked(cr) {
                    pick_ch = Some(i);
                }
            }
        }
        self.scroll.content_height = (info.chapters.len() as f32 * (ch_h + gap)).max(vp.h);
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(ci) = pick_ch {
            self.open_chapter(state, ci);
        }
    }

    fn render_reader(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let top_h = ctx.s(30.0);
        if draw_button(ctx, Rect::new(area.x, area.y, ctx.s(76.0), top_h), "Chapters", Some("chevron_left"), false) {
            self.mode = NovelViewMode::Detail;
            return;
        }
        if draw_button(ctx, Rect::new(area.x + ctx.s(82.0), area.y, ctx.s(54.0), top_h), "Prev", None, false)
            && self.selected_chapter_idx > 0
        {
            self.open_chapter(state, self.selected_chapter_idx - 1);
        }
        if draw_button(ctx, Rect::new(area.x + ctx.s(140.0), area.y, ctx.s(54.0), top_h), "Next", None, false) {
            self.open_chapter(state, self.selected_chapter_idx + 1);
        }

        // Theme chips: Paper / Dark / Sepia
        let mut tx = area.x + ctx.s(204.0);
        for nt in [NovelTheme::Paper, NovelTheme::Dark, NovelTheme::Sepia] {
            let tw = ctx.s(54.0);
            if draw_chip(ctx, Rect::new(tx, area.y, tw, top_h), nt.label(), self.reader_theme == nt) {
                self.reader_theme = nt;
            }
            tx += tw + ctx.s(4.0);
        }

        // Font size +/-
        if draw_button(ctx, Rect::new(area.right() - ctx.s(88.0), area.y, ctx.s(40.0), top_h), "A-", None, false) {
            state.novel_library.reader_settings.font_size =
                (state.novel_library.reader_settings.font_size - 1.5).max(12.0);
            let _ = state.novel_library.save(&state.services.novel_library_path());
        }
        if draw_button(ctx, Rect::new(area.right() - ctx.s(44.0), area.y, ctx.s(44.0), top_h), "A+", None, false) {
            state.novel_library.reader_settings.font_size =
                (state.novel_library.reader_settings.font_size + 1.5).min(30.0);
            let _ = state.novel_library.save(&state.services.novel_library_path());
        }

        let vp = Rect::new(area.x, area.y + top_h + ctx.s(10.0), area.w, (area.h - top_h - ctx.s(10.0)).max(120.0));
        let (bg, fg) = self.reader_theme.colors();
        ctx.draw.fill_rounded_rect(vp, ctx.s(12.0), ctx.s(12.0), bg);
        ctx.draw.stroke_rounded_rect(vp, ctx.s(12.0), ctx.s(12.0), fg.with_alpha(0.15), 1.0);

        let Some(ref ch) = self.current_chapter else {
            draw_spinner(ctx, vp.center(), ctx.s(14.0), ctx.accent);
            return;
        };

        let text_vp = vp.inset(ctx.s(20.0), ctx.s(14.0));
        let prev_offset = self.reader_scroll.offset;
        self.reader_scroll.update(text_vp, ctx.input);

        let font_sz = ctx.s(state.novel_library.reader_settings.font_size);
        let fam = state.novel_library.reader_settings.font_family.clone();
        let line_h = font_sz * state.novel_library.reader_settings.line_height.clamp(1.2, 2.2);

        let mut y = text_vp.y - self.reader_scroll.offset;
        let mut total_h = 0.0f32;

        {
            let _clip = ClipGuard::push(ctx.draw, text_vp);
            // Title
            let title_h = ctx.s(36.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &ch.title,
                Rect::new(text_vp.x, y, text_vp.w - ctx.s(10.0), title_h),
                &fam,
                font_sz * 1.25,
                FontWeight::Bold,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                fg,
            );
            y += title_h + ctx.s(12.0);
            total_h += title_h + ctx.s(12.0);

            let paras: Vec<&str> = if ch.paragraphs.is_empty() {
                ch.text.lines().filter(|l| !l.trim().is_empty()).collect()
            } else {
                ch.paragraphs.iter().map(|s| s.as_str()).collect()
            };

            for p in paras {
                let m = ctx
                    .draw
                    .measure_text(
                        ctx.fonts,
                        p,
                        &fam,
                        font_sz,
                        FontWeight::Regular,
                        false,
                        text_vp.w - ctx.s(12.0),
                        2000.0,
                        TextWrap::Wrap,
                    )
                    .unwrap_or_default();
                let ph = m.height.max(line_h);
                if y + ph >= text_vp.y && y <= text_vp.bottom() {
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        p,
                        Rect::new(text_vp.x, y, text_vp.w - ctx.s(12.0), ph + 4.0),
                        &fam,
                        font_sz,
                        FontWeight::Regular,
                        false,
                        TextAlign::TopLeft,
                        TextWrap::Wrap,
                        fg,
                    );
                }
                let step = ph + font_sz * 0.65;
                y += step;
                total_h += step;
            }
        }

        self.reader_scroll.content_height = total_h.max(text_vp.h);
        draw_scrollbar(ctx, text_vp, &self.reader_scroll);

        if (self.reader_scroll.offset - prev_offset).abs() > 12.0 {
            let frac = if self.reader_scroll.max_scroll() > 1.0 {
                self.reader_scroll.offset / self.reader_scroll.max_scroll()
            } else {
                0.0
            };
            state
                .novel_library
                .set_progress(ch.provider, &ch.novel_id, &ch.chapter_id, frac);
            let _ = state.novel_library.save(&state.services.novel_library_path());
        }
    }
}

// ============================================================================
// 4. OllamaChatView
// ============================================================================

#[derive(Debug, Clone)]
enum OllamaStreamEvent {
    Token(String),
    Done,
    Error(String),
}

pub struct OllamaChatView {
    pub selected_model: String,
    pub messages: Vec<OllamaMessage>,
    pub prompt_input: TextInputState,
    pub scroll: ScrollState,
    pub status_msg: String,
    streaming: bool,
    stream_rx: Option<Receiver<OllamaStreamEvent>>,
    cancel_flag: Arc<AtomicBool>,
    models_slot: AsyncSlot<Result<Vec<OllamaModel>, String>>,
    models_loaded: bool,
    auto_scroll: bool,
}

impl Default for OllamaChatView {
    fn default() -> Self {
        Self::new()
    }
}

impl OllamaChatView {
    pub fn new() -> Self {
        Self {
            selected_model: String::new(),
            messages: Vec::new(),
            prompt_input: TextInputState::with_placeholder("Ask local Ollama model..."),
            scroll: ScrollState::default(),
            status_msg: String::new(),
            streaming: false,
            stream_rx: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            models_slot: AsyncSlot::default(),
            models_loaded: false,
            auto_scroll: true,
        }
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming || self.models_slot.in_flight
    }

    pub fn stop_stream(&mut self) {
        self.cancel_flag.store(true, Ordering::Release);
        self.streaming = false;
        self.stream_rx = None;
    }

    pub fn push_user_and_start_placeholder(&mut self, prompt: &str) {
        self.messages.push(OllamaMessage::user(prompt));
        self.messages.push(OllamaMessage::assistant(""));
        self.auto_scroll = true;
    }

    fn poll_workers(&mut self, state: &mut ShellState) {
        if let Some(res) = self.models_slot.poll() {
            match res {
                Ok(models) => {
                    if self.selected_model.is_empty() {
                        if let Some(first) = models.first() {
                            self.selected_model = first.name.clone();
                        }
                    }
                    self.status_msg = format!("{} models online", models.len());
                    state.ollama_models = models;
                }
                Err(e) => self.status_msg = format!("Ollama offline: {e}"),
            }
        }

        if let Some(ref rx) = self.stream_rx {
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(OllamaStreamEvent::Token(tok)) => {
                        if let Some(last) = self.messages.last_mut() {
                            if last.role == "assistant" {
                                last.content.push_str(&tok);
                            }
                        }
                        self.auto_scroll = true;
                    }
                    Ok(OllamaStreamEvent::Done) => {
                        finished = true;
                        self.status_msg = "Done".into();
                        break;
                    }
                    Ok(OllamaStreamEvent::Error(e)) => {
                        finished = true;
                        self.status_msg = e.clone();
                        if let Some(last) = self.messages.last_mut() {
                            if last.role == "assistant" && last.content.is_empty() {
                                last.content = format!("[Error: {e}]");
                            }
                        }
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished = true;
                        break;
                    }
                }
            }
            if finished {
                self.streaming = false;
                self.stream_rx = None;
            }
        }
    }

    fn send_prompt(&mut self, state: &ShellState) {
        let prompt = self.prompt_input.text.trim().to_string();
        if prompt.is_empty() || self.streaming {
            return;
        }
        if self.selected_model.is_empty() {
            self.status_msg = "Select or refresh an Ollama model first.".into();
            return;
        }
        self.prompt_input.clear();
        let req_msgs: Vec<OllamaMessage> = self
            .messages
            .iter()
            .cloned()
            .chain(std::iter::once(OllamaMessage::user(&prompt)))
            .collect();
        self.push_user_and_start_placeholder(&prompt);

        let (tx, rx) = mpsc::channel();
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&self.cancel_flag);
        let client = state.services.ollama.clone();
        let model = self.selected_model.clone();

        self.streaming = true;
        self.stream_rx = Some(rx);
        self.status_msg = format!("Streaming {model}...");

        std::thread::spawn(move || {
            let req = OllamaChatRequest {
                model,
                messages: req_msgs,
                options: None,
                stream: true,
            };
            match client.chat_stream(&req, &cancel, |d| {
                if !d.token.is_empty() {
                    let _ = tx.send(OllamaStreamEvent::Token(d.token.clone()));
                }
            }) {
                Ok(_) => {
                    let _ = tx.send(OllamaStreamEvent::Done);
                }
                Err(e) => {
                    let _ = tx.send(OllamaStreamEvent::Error(e.to_string()));
                }
            }
        });
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(state);
        if !state.is_open(PanelId::Ollama) {
            return;
        }
        if !self.models_loaded && !self.models_slot.in_flight {
            self.models_loaded = true;
            let client = state.services.ollama.clone();
            self.models_slot.spawn(move || client.fetch_models().map_err(|e| e.to_string()));
        }

        let rect = anchor_panel(state, ctx.s(580.0), ctx.s(660.0), PanelCorner::Center);
        let inner = draw_panel_shell(ctx, rect, "Ollama Local Chat", Some(PanelId::Ollama), state);
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Top controls: Refresh + Clear + Copy Last
        let row_h = ctx.s(28.0);
        if draw_button(ctx, Rect::new(inner.x, inner.y, ctx.s(86.0), row_h), "Models", Some("refresh"), self.models_slot.in_flight)
            && !self.models_slot.in_flight
        {
            let client = state.services.ollama.clone();
            self.models_slot.spawn(move || client.fetch_models().map_err(|e| e.to_string()));
        }
        if draw_button(ctx, Rect::new(inner.x + ctx.s(92.0), inner.y, ctx.s(74.0), row_h), "Clear", Some("delete"), false) {
            self.stop_stream();
            self.messages.clear();
        }
        if draw_button(ctx, Rect::new(inner.x + ctx.s(172.0), inner.y, ctx.s(84.0), row_h), "Copy Last", Some("content_copy"), false) {
            if let Some(last) = self.messages.iter().rev().find(|m| m.role == "assistant" && !m.content.is_empty()) {
                state.actions.push(ShellAction::CopyText(last.content.clone()));
            }
        }
        draw_label(
            ctx,
            &self.status_msg,
            Rect::new(inner.x + ctx.s(264.0), inner.y, (inner.w - ctx.s(264.0)).max(60.0), row_h),
            ctx.s(11.0),
            FontWeight::Medium,
            TextAlign::CenterRight,
            muted,
        );

        // Model selector pills
        let mut my = inner.y + row_h + ctx.s(6.0);
        let mut mx = inner.x;
        let pill_h = ctx.s(24.0);
        if state.ollama_models.is_empty() {
            draw_label(ctx, "No models detected at 127.0.0.1:11434", Rect::new(inner.x, my, inner.w, pill_h), ctx.s(11.0), FontWeight::Regular, TextAlign::CenterLeft, muted);
            my += pill_h + ctx.s(6.0);
        } else {
            for m in state.ollama_models.iter().take(6) {
                let mw = (ctx.s(18.0) + m.name.len() as f32 * ctx.s(6.8)).clamp(ctx.s(60.0), ctx.s(160.0));
                if mx + mw > inner.right() {
                    mx = inner.x;
                    my += pill_h + ctx.s(4.0);
                }
                if draw_chip(ctx, Rect::new(mx, my, mw, pill_h), &m.name, self.selected_model == m.name) {
                    self.selected_model = m.name.clone();
                }
                mx += mw + ctx.s(4.0);
            }
            my += pill_h + ctx.s(8.0);
        }

        // Chat transcript viewport
        let input_h = ctx.s(34.0);
        let vp = Rect::new(inner.x, my, inner.w, (inner.bottom() - my - input_h - ctx.s(10.0)).max(120.0));
        self.scroll.update(vp, ctx.input);

        let fam = ctx.font_ui().to_string();
        let mut y = vp.y + ctx.s(6.0) - self.scroll.offset;
        let mut total_h = ctx.s(12.0);
        let mut copy_msg: Option<String> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if self.messages.is_empty() {
                draw_label(ctx, "Start a conversation with your local Ollama model.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
            } else {
                for (i, msg) in self.messages.iter().enumerate() {
                    let is_user = msg.role == "user";
                    let bubble_w = (vp.w * 0.82).max(160.0);
                    let display_txt = if msg.content.is_empty() && self.streaming && i + 1 == self.messages.len() {
                        "..."
                    } else {
                        msg.content.as_str()
                    };
                    let m = ctx
                        .draw
                        .measure_text(
                            ctx.fonts,
                            display_txt,
                            &fam,
                            ctx.s(12.5),
                            FontWeight::Regular,
                            false,
                            bubble_w - ctx.s(22.0),
                            4000.0,
                            TextWrap::Wrap,
                        )
                        .unwrap_or_default();
                    let bh = (m.height + ctx.s(32.0)).max(ctx.s(46.0));
                    let bx = if is_user { vp.right() - bubble_w - ctx.s(8.0) } else { vp.x };
                    let br = Rect::new(bx, y, bubble_w, bh);

                    if y + bh >= vp.y && y <= vp.bottom() {
                        draw_control_card(ctx, br, i, is_user);
                        draw_label(
                            ctx,
                            if is_user { "You" } else { &self.selected_model },
                            Rect::new(br.x + ctx.s(10.0), br.y + ctx.s(4.0), br.w - ctx.s(46.0), ctx.s(16.0)),
                            ctx.s(10.5),
                            FontWeight::Bold,
                            TextAlign::CenterLeft,
                            if is_user { ctx.accent } else { ctx.accent2 },
                        );
                        if !msg.content.is_empty()
                            && draw_button(ctx, Rect::new(br.right() - ctx.s(28.0), br.y + ctx.s(4.0), ctx.s(22.0), ctx.s(18.0)), "", Some("content_copy"), false)
                        {
                            copy_msg = Some(msg.content.clone());
                        }
                        draw_wrapped(
                            ctx,
                            display_txt,
                            Rect::new(br.x + ctx.s(10.0), br.y + ctx.s(22.0), br.w - ctx.s(20.0), bh - ctx.s(26.0)),
                            ctx.s(12.5),
                            FontWeight::Regular,
                            TextAlign::TopLeft,
                            ink,
                        );
                    }
                    y += bh + ctx.s(8.0);
                    total_h += bh + ctx.s(8.0);
                }
            }
        }
        self.scroll.content_height = total_h.max(vp.h);
        if self.auto_scroll {
            self.scroll.target = self.scroll.max_scroll();
            self.scroll.offset = self.scroll.target;
            self.auto_scroll = false;
        }
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(txt) = copy_msg {
            state.actions.push(ShellAction::CopyText(txt));
        }

        // Bottom prompt bar
        let py = inner.bottom() - input_h;
        let act_w = ctx.s(76.0);
        let sub = draw_text_field(
            ctx,
            Rect::new(inner.x, py, inner.w - act_w - ctx.s(6.0), input_h),
            &mut self.prompt_input,
            "ollama_prompt",
        );
        if self.streaming {
            if draw_button(ctx, Rect::new(inner.right() - act_w, py, act_w, input_h), "Stop", Some("close"), true) {
                self.stop_stream();
                self.status_msg = "Stopped".into();
            }
        } else if draw_button(ctx, Rect::new(inner.right() - act_w, py, act_w, input_h), "Send", Some("play_arrow"), false) || sub {
            self.send_prompt(state);
        }
    }
}

// ============================================================================
// 5. AikiraView (Companion / Memory / System Assistant + SSE Chat)
// ============================================================================

#[derive(Debug, Clone)]
enum AikiraStreamEvent {
    Delta(String),
    Done(String),
    Error(String),
}

pub fn handle_aikira_slash_command(cmd: &str, state: &mut ShellState) -> Option<String> {
    let trimmed = cmd.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next().unwrap_or("").to_ascii_lowercase();
    let arg = parts.next().unwrap_or("").trim();

    match head.as_str() {
        "/status" => Some(format!(
            "System Status:\n• CPU: {:.1}%\n• RAM: {:.1} / {:.1} GB\n• Battery: {}% ({})\n• Audio: {}%{}\n• Open Windows: {}",
            state.vitals.cpu_percent,
            state.vitals.ram_used_mb as f32 / 1024.0,
            state.vitals.ram_total_mb as f32 / 1024.0,
            state.battery.percentage,
            if state.battery.ac_online { "AC" } else { "Battery" },
            (state.audio.volume * 100.0).round() as i32,
            if state.audio.muted { " [Muted]" } else { "" },
            state.windows.len(),
        )),
        "/theme" => {
            let def = qs_themes::theme_for(state.active_theme_id());
            let acc = state.active_accent();
            Some(format!(
                "Active Theme: {} ({})\n• Bar: {:?} ({:?})\n• Accent: #{:02X}{:02X}{:02X}",
                def.name,
                def.id.id(),
                state.bar_layout.edge,
                state.bar_settings.style,
                (acc.r * 255.0).round() as u8,
                (acc.g * 255.0).round() as u8,
                (acc.b * 255.0).round() as u8,
            ))
        }
        "/memory" => {
            if let Some(fact) = arg.strip_prefix("add ").map(str::trim).filter(|s| !s.is_empty()) {
                let mut persona = state
                    .aikira_db
                    .personas
                    .iter()
                    .find(|p| p.is_default)
                    .or_else(|| state.aikira_db.personas.first())
                    .cloned()
                    .unwrap_or_default();
                if !persona.description.is_empty() {
                    persona.description.push('\n');
                }
                persona.description.push_str(fact);
                persona.is_default = true;
                let _ = state.services.aikira.upsert_persona(persona);
                state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
                Some(format!("Remembered: \"{fact}\""))
            } else {
                let facts = aikira_memory_facts(state);
                if facts.is_empty() {
                    Some("Memory is empty. Use `/memory add <fact>` or the Memory tab to store facts.".into())
                } else {
                    Some(format!("Stored Memory Facts ({}):\n• {}", facts.len(), facts.join("\n• ")))
                }
            }
        }
        "/help" => Some(
            "Aikira Companion Commands:\n• /status — Live CPU, RAM, battery, audio & windows\n• /theme — Current desktop theme, bar & accent\n• /memory — List stored facts (`/memory add <fact>`)\n• /help — Show command reference\n• Natural queries stream via configured OpenAI/Ollama proxy."
                .into(),
        ),
        _ => Some(format!("Unknown command `{head}`. Try /status, /theme, /memory, or /help.")),
    }
}

pub fn aikira_memory_facts(state: &ShellState) -> Vec<String> {
    state
        .aikira_db
        .personas
        .iter()
        .find(|p| p.is_default)
        .or_else(|| state.aikira_db.personas.first())
        .map(|p| {
            p.description
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub struct AikiraView {
    pub tab: usize, // 0 = Chat, 1 = Memory, 2 = Proxy & Setup
    pub prompt_input: TextInputState,
    pub memory_input: TextInputState,
    pub proxy_url_input: TextInputState,
    pub proxy_model_input: TextInputState,
    pub proxy_key_input: TextInputState,
    pub active_conv_id: Option<String>,
    pub streaming_buffer: String,
    pub status_msg: String,
    pub scroll: ScrollState,
    streaming: bool,
    stream_rx: Option<Receiver<AikiraStreamEvent>>,
    cancel_flag: Arc<AtomicBool>,
    reroll_target_msg_id: Option<String>,
    proxy_test_slot: AsyncSlot<ProxyTestResult>,
    bootstrapped: bool,
    auto_scroll: bool,
}

impl Default for AikiraView {
    fn default() -> Self {
        Self::new()
    }
}

impl AikiraView {
    pub fn new() -> Self {
        let mut key_in = TextInputState::with_placeholder("API Key (optional for local Ollama)");
        key_in.masked = true;
        Self {
            tab: 0,
            prompt_input: TextInputState::with_placeholder("Ask Aikira or try /status, /theme, /memory..."),
            memory_input: TextInputState::with_placeholder("Add persistent memory fact..."),
            proxy_url_input: TextInputState::with_placeholder("http://127.0.0.1:11434/v1"),
            proxy_model_input: TextInputState::with_placeholder("Model (e.g. llama3.2)"),
            proxy_key_input: key_in,
            active_conv_id: None,
            streaming_buffer: String::new(),
            status_msg: String::new(),
            scroll: ScrollState::default(),
            streaming: false,
            stream_rx: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            reroll_target_msg_id: None,
            proxy_test_slot: AsyncSlot::default(),
            bootstrapped: false,
            auto_scroll: true,
        }
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming || self.proxy_test_slot.in_flight
    }

    pub fn ensure_default_conversation(&mut self, state: &mut ShellState) {
        if self.bootstrapped && self.active_conv_id.is_some() {
            return;
        }
        self.bootstrapped = true;

        if state.aikira_db.characters.is_empty() {
            let _ = state.services.aikira.upsert_character(AikiraCharacter {
                name: "Aikira".into(),
                tagline: "Shell Companion".into(),
                description: "Helpful Windows shell companion with persistent user memory.".into(),
                first_message: "Hello {{user}}! I'm {{char}}. Use `/status`, `/theme`, `/memory`, or ask me anything.".into(),
                ..Default::default()
            });
            state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
        }

        if let Some(conv) = state.aikira_db.conversations.first() {
            self.active_conv_id = Some(conv.id.clone());
        } else if let Some(ch) = state.aikira_db.characters.first() {
            let pid = state.aikira_db.personas.first().map(|p| p.id.as_str());
            let prx = state.aikira_db.proxies.first().map(|p| p.id.as_str());
            if let Ok(conv) = state.services.aikira.create_conversation(&ch.id, pid, prx, Some("Companion Chat")) {
                self.active_conv_id = Some(conv.id);
                state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
            }
        }

        if let Some(proxy) = state.aikira_db.proxies.first() {
            if self.proxy_url_input.text.is_empty() {
                self.proxy_url_input.set_text(&proxy.base_url);
                self.proxy_model_input.set_text(&proxy.model);
                self.proxy_key_input.set_text(&proxy.api_key);
            }
        }
    }

    fn poll_workers(&mut self, state: &mut ShellState) {
        if let Some(res) = self.proxy_test_slot.poll() {
            self.status_msg = if res.ok {
                format!("Connected ({} ms) · {} models", res.latency_ms, res.models.len())
            } else {
                format!("Test failed: {}", res.error.unwrap_or_default())
            };
        }

        if let Some(ref rx) = self.stream_rx {
            let mut finished_text: Option<String> = None;
            let mut error_msg: Option<String> = None;
            loop {
                match rx.try_recv() {
                    Ok(AikiraStreamEvent::Delta(tok)) => {
                        self.streaming_buffer.push_str(&tok);
                        self.auto_scroll = true;
                    }
                    Ok(AikiraStreamEvent::Done(full)) => {
                        finished_text = Some(full);
                        break;
                    }
                    Ok(AikiraStreamEvent::Error(e)) => {
                        error_msg = Some(e);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        finished_text = Some(self.streaming_buffer.clone());
                        break;
                    }
                }
            }
            if let Some(full) = finished_text {
                if let Some(ref cid) = self.active_conv_id {
                    if let Some(ref mid) = self.reroll_target_msg_id.take() {
                        let _ = state.services.aikira.add_alternative_to_message(cid, mid, &full);
                    } else {
                        let _ = state.services.aikira.append_message(cid, "assistant", &full);
                    }
                    state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
                }
                self.streaming_buffer.clear();
                self.streaming = false;
                self.stream_rx = None;
                self.status_msg = "Reply saved".into();
            } else if let Some(err) = error_msg {
                self.streaming_buffer.clear();
                self.streaming = false;
                self.stream_rx = None;
                self.reroll_target_msg_id = None;
                self.status_msg = err;
            }
        }
    }

    pub fn submit_query(&mut self, state: &mut ShellState, query: &str) {
        self.ensure_default_conversation(state);
        let trimmed = query.trim();
        if trimmed.is_empty() || self.streaming {
            return;
        }
        let Some(cid) = self.active_conv_id.clone() else { return };

        let _ = state.services.aikira.append_message(&cid, "user", trimmed);
        if let Some(slash_reply) = handle_aikira_slash_command(trimmed, state) {
            let _ = state.services.aikira.append_message(&cid, "assistant", &slash_reply);
            state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
            self.auto_scroll = true;
            return;
        }

        state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
        self.start_generation(state, &cid, None);
    }

    fn start_generation(&mut self, state: &mut ShellState, conv_id: &str, reroll_msg_id: Option<String>) {
        let Some(mut conv) = state.aikira_db.conversations.iter().find(|c| c.id == conv_id).cloned() else {
            return;
        };
        let Some(ch) = state.aikira_db.characters.iter().find(|c| c.id == conv.character_id).cloned() else {
            return;
        };
        let persona = state.aikira_db.personas.iter().find(|p| p.is_default).or_else(|| state.aikira_db.personas.first()).cloned();
        let proxy_opt = state.aikira_db.proxies.iter().find(|p| p.is_default).or_else(|| state.aikira_db.proxies.first()).cloned();

        let Some(proxy) = proxy_opt else {
            let offline_msg = "No LLM proxy configured yet. Open the `Proxy & Setup` tab to connect local Ollama (`http://127.0.0.1:11434/v1`) or an OpenAI-compatible API. Meanwhile, `/status`, `/theme`, `/memory`, and `/help` work offline!";
            let _ = state.services.aikira.append_message(conv_id, "assistant", offline_msg);
            state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
            self.auto_scroll = true;
            return;
        };

        if reroll_msg_id.is_some() {
            if let Some(last) = conv.messages.last() {
                if last.role == "assistant" {
                    conv.messages.pop();
                }
            }
        }
        let openai_msgs = build_chat_messages(&ch, persona.as_ref(), &conv);

        let (tx, rx) = mpsc::channel();
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&self.cancel_flag);
        self.streaming_buffer.clear();
        self.streaming = true;
        self.stream_rx = Some(rx);
        self.reroll_target_msg_id = reroll_msg_id;
        self.status_msg = format!("Streaming via {}...", proxy.model);
        self.auto_scroll = true;

        std::thread::spawn(move || {
            match stream_chat_completion(&proxy, &openai_msgs, &cancel, |d| {
                if !d.content.is_empty() {
                    let _ = tx.send(AikiraStreamEvent::Delta(d.content.clone()));
                }
            }) {
                Ok(full) => {
                    let _ = tx.send(AikiraStreamEvent::Done(full));
                }
                Err(e) => {
                    let _ = tx.send(AikiraStreamEvent::Error(e.to_string()));
                }
            }
        });
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        self.poll_workers(state);
        if !state.is_open(PanelId::Aikira) {
            return;
        }
        self.ensure_default_conversation(state);

        let rect = anchor_panel(state, ctx.s(640.0), ctx.s(660.0), PanelCorner::Center);
        let inner = draw_panel_shell(ctx, rect, "Aikira Companion", Some(PanelId::Aikira), state);

        if let Some(t) = draw_tab_bar(
            ctx,
            Rect::new(inner.x, inner.y, inner.w, ctx.s(30.0)),
            &[("Chat", "edit"), ("Memory", "memory"), ("Proxy & Setup", "settings")],
            self.tab,
        ) {
            self.tab = t;
        }

        let body = Rect::new(inner.x, inner.y + ctx.s(38.0), inner.w, (inner.h - ctx.s(38.0)).max(120.0));
        match self.tab {
            0 => self.render_chat(ctx, state, body),
            1 => self.render_memory(ctx, state, body),
            _ => self.render_proxy(ctx, state, body),
        }
    }

    fn render_chat(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        // Quick prompt pills
        let mut qx = area.x;
        let qh = ctx.s(26.0);
        for cmd in ["/status", "/theme", "/memory", "/help"] {
            let qw = ctx.s(72.0);
            if draw_chip(ctx, Rect::new(qx, area.y, qw, qh), cmd, false) {
                self.submit_query(state, cmd);
            }
            qx += qw + ctx.s(6.0);
        }
        if draw_button(ctx, Rect::new(area.right() - ctx.s(70.0), area.y, ctx.s(70.0), qh), "Clear", None, false)
            && !self.streaming
        {
            if let Some(cid) = self.active_conv_id.clone() {
                let _ = state.services.aikira.delete_conversation(&cid);
                self.active_conv_id = None;
                self.bootstrapped = false;
                state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
                self.ensure_default_conversation(state);
            }
        }

        let vp = Rect::new(area.x, area.y + qh + ctx.s(8.0), area.w, (area.h - qh - ctx.s(50.0)).max(120.0));
        self.scroll.update(vp, ctx.input);

        let msgs: Vec<AikiraMessage> = self
            .active_conv_id
            .as_deref()
            .and_then(|cid| state.aikira_db.conversations.iter().find(|c| c.id == cid))
            .map(|c| c.messages.clone())
            .unwrap_or_default();

        let fam = ctx.font_ui().to_string();
        let mut y = vp.y + ctx.s(6.0) - self.scroll.offset;
        let mut total_h = ctx.s(12.0);
        let mut reroll_id: Option<String> = None;
        let mut cycle_alt: Option<(String, isize)> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            for (i, msg) in msgs.iter().enumerate() {
                let is_user = msg.role == "user";
                let bw = (vp.w * 0.84).max(160.0);
                let m = ctx
                    .draw
                    .measure_text(ctx.fonts, &msg.content, &fam, ctx.s(12.5), FontWeight::Regular, false, bw - ctx.s(22.0), 4000.0, TextWrap::Wrap)
                    .unwrap_or_default();
                let bh = (m.height + ctx.s(36.0)).max(ctx.s(50.0));
                let bx = if is_user { vp.right() - bw - ctx.s(8.0) } else { vp.x };
                let br = Rect::new(bx, y, bw, bh);

                if y + bh >= vp.y && y <= vp.bottom() {
                    draw_control_card(ctx, br, i, is_user);
                    draw_label(
                        ctx,
                        if is_user { "You" } else { "Aikira" },
                        Rect::new(br.x + ctx.s(10.0), br.y + ctx.s(4.0), ctx.s(120.0), ctx.s(16.0)),
                        ctx.s(10.5),
                        FontWeight::Bold,
                        TextAlign::CenterLeft,
                        if is_user { ctx.accent } else { ctx.accent2 },
                    );
                    if !is_user && i + 1 == msgs.len() && !self.streaming {
                        if msg.alternatives.len() > 1 {
                            let alt_lbl = format!("{}/{}", msg.active_alternative + 1, msg.alternatives.len());
                            if draw_button(ctx, Rect::new(br.right() - ctx.s(118.0), br.y + ctx.s(3.0), ctx.s(22.0), ctx.s(18.0)), "<", None, false) {
                                cycle_alt = Some((msg.id.clone(), -1));
                            }
                            draw_label(ctx, &alt_lbl, Rect::new(br.right() - ctx.s(94.0), br.y + ctx.s(3.0), ctx.s(34.0), ctx.s(18.0)), ctx.s(10.0), FontWeight::Medium, TextAlign::Center, muted);
                            if draw_button(ctx, Rect::new(br.right() - ctx.s(58.0), br.y + ctx.s(3.0), ctx.s(22.0), ctx.s(18.0)), ">", None, false) {
                                cycle_alt = Some((msg.id.clone(), 1));
                            }
                        }
                        if draw_button(ctx, Rect::new(br.right() - ctx.s(30.0), br.y + ctx.s(3.0), ctx.s(24.0), ctx.s(18.0)), "", Some("refresh"), false) {
                            reroll_id = Some(msg.id.clone());
                        }
                    }
                    draw_wrapped(
                        ctx,
                        &msg.content,
                        Rect::new(br.x + ctx.s(10.0), br.y + ctx.s(22.0), br.w - ctx.s(20.0), bh - ctx.s(26.0)),
                        ctx.s(12.5),
                        FontWeight::Regular,
                        TextAlign::TopLeft,
                        ink,
                    );
                }
                y += bh + ctx.s(8.0);
                total_h += bh + ctx.s(8.0);
            }

            if self.streaming {
                let bw = (vp.w * 0.84).max(160.0);
                let txt = if self.streaming_buffer.is_empty() { "..." } else { &self.streaming_buffer };
                let m = ctx
                    .draw
                    .measure_text(ctx.fonts, txt, &fam, ctx.s(12.5), FontWeight::Regular, false, bw - ctx.s(22.0), 4000.0, TextWrap::Wrap)
                    .unwrap_or_default();
                let bh = (m.height + ctx.s(36.0)).max(ctx.s(50.0));
                let br = Rect::new(vp.x, y, bw, bh);
                draw_control_card(ctx, br, 9, false);
                draw_label(ctx, "Aikira (streaming)", Rect::new(br.x + ctx.s(10.0), br.y + ctx.s(4.0), ctx.s(160.0), ctx.s(16.0)), ctx.s(10.5), FontWeight::Bold, TextAlign::CenterLeft, ctx.accent2);
                draw_wrapped(ctx, txt, Rect::new(br.x + ctx.s(10.0), br.y + ctx.s(22.0), br.w - ctx.s(20.0), bh - ctx.s(26.0)), ctx.s(12.5), FontWeight::Regular, TextAlign::TopLeft, ink);
                total_h += bh + ctx.s(8.0);
            }
        }
        self.scroll.content_height = total_h.max(vp.h);
        if self.auto_scroll {
            self.scroll.target = self.scroll.max_scroll();
            self.scroll.offset = self.scroll.target;
            self.auto_scroll = false;
        }
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some((mid, delta)) = cycle_alt {
            if let Some(ref cid) = self.active_conv_id {
                let _ = state.services.aikira.cycle_message_alternative(cid, &mid, delta);
                state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
            }
        }
        if let Some(mid) = reroll_id {
            if let Some(cid) = self.active_conv_id.clone() {
                self.start_generation(state, &cid, Some(mid));
            }
        }

        // Bottom prompt bar
        let py = area.bottom() - ctx.s(34.0);
        let btn_w = ctx.s(76.0);
        let sub = draw_text_field(
            ctx,
            Rect::new(area.x, py, area.w - btn_w - ctx.s(6.0), ctx.s(34.0)),
            &mut self.prompt_input,
            "aikira_prompt",
        );
        if self.streaming {
            if draw_button(ctx, Rect::new(area.right() - btn_w, py, btn_w, ctx.s(34.0)), "Stop", Some("close"), true) {
                self.cancel_flag.store(true, Ordering::Release);
                self.streaming = false;
                self.stream_rx = None;
            }
        } else if (draw_button(ctx, Rect::new(area.right() - btn_w, py, btn_w, ctx.s(34.0)), "Send", Some("play_arrow"), false) || sub)
            && !self.prompt_input.text.trim().is_empty()
        {
            let q = self.prompt_input.text.clone();
            self.prompt_input.clear();
            self.submit_query(state, &q);
        }
    }

    fn render_memory(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let add_w = ctx.s(72.0);
        let sub = draw_text_field(ctx, Rect::new(area.x, area.y, area.w - add_w - ctx.s(6.0), ctx.s(32.0)), &mut self.memory_input, "aikira_mem_input");
        let clk = draw_button(ctx, Rect::new(area.right() - add_w, area.y, add_w, ctx.s(32.0)), "Save", Some("add"), false);
        if (sub || clk) && !self.memory_input.text.trim().is_empty() {
            let fact = self.memory_input.text.trim().to_string();
            let cmd = format!("/memory add {fact}");
            let _ = handle_aikira_slash_command(&cmd, state);
            self.memory_input.clear();
        }

        let facts = aikira_memory_facts(state);
        let vp = Rect::new(area.x, area.y + ctx.s(42.0), area.w, (area.h - ctx.s(42.0)).max(60.0));
        self.scroll.update(vp, ctx.input);
        let row_h = ctx.s(36.0);
        let mut remove_idx: Option<usize> = None;

        {
            let _clip = ClipGuard::push(ctx.draw, vp);
            if facts.is_empty() {
                draw_label(ctx, "No persistent memory facts saved yet.", vp, ctx.s(12.5), FontWeight::Regular, TextAlign::Center, muted);
            } else {
                for (i, fact) in facts.iter().enumerate() {
                    let cy = vp.y + i as f32 * (row_h + ctx.s(6.0)) - self.scroll.offset;
                    if cy + row_h < vp.y || cy > vp.bottom() {
                        continue;
                    }
                    let cr = Rect::new(vp.x, cy, vp.w - ctx.s(8.0), row_h);
                    draw_control_card(ctx, cr, i, false);
                    draw_label(ctx, fact, Rect::new(cr.x + ctx.s(10.0), cr.y, (cr.w - ctx.s(44.0)).max(40.0), cr.h), ctx.s(12.0), FontWeight::Regular, TextAlign::CenterLeft, ink);
                    if draw_button(ctx, Rect::new(cr.right() - ctx.s(30.0), cr.y + ctx.s(4.0), ctx.s(26.0), row_h - ctx.s(8.0)), "", Some("delete"), false) {
                        remove_idx = Some(i);
                    }
                }
            }
        }
        self.scroll.content_height = (facts.len() as f32 * (row_h + ctx.s(6.0))).max(vp.h);
        draw_scrollbar(ctx, vp, &self.scroll);

        if let Some(ri) = remove_idx {
            let mut next_facts = facts;
            if ri < next_facts.len() {
                next_facts.remove(ri);
                let mut persona = state
                    .aikira_db
                    .personas
                    .iter()
                    .find(|p| p.is_default)
                    .or_else(|| state.aikira_db.personas.first())
                    .cloned()
                    .unwrap_or_default();
                persona.description = next_facts.join("\n");
                persona.is_default = true;
                let _ = state.services.aikira.upsert_persona(persona);
                state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
            }
        }
    }

    fn render_proxy(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ink = panel_ink(ctx);
        let muted = panel_muted(ctx);

        let card = Rect::new(area.x, area.y, area.w, ctx.s(240.0));
        draw_control_card(ctx, card, 0, false);
        let cin = card.inset(ctx.s(14.0), ctx.s(12.0));
        let mut y = cin.y;

        draw_label(ctx, "OpenAI-Compatible / Local Ollama Proxy", Rect::new(cin.x, y, cin.w, ctx.s(20.0)), ctx.s(13.0), FontWeight::SemiBold, TextAlign::CenterLeft, ink);
        y += ctx.s(28.0);
        draw_text_field(ctx, Rect::new(cin.x, y, cin.w, ctx.s(30.0)), &mut self.proxy_url_input, "aikira_proxy_url");
        y += ctx.s(38.0);
        draw_text_field(ctx, Rect::new(cin.x, y, cin.w, ctx.s(30.0)), &mut self.proxy_model_input, "aikira_proxy_model");
        y += ctx.s(38.0);
        draw_text_field(ctx, Rect::new(cin.x, y, cin.w, ctx.s(30.0)), &mut self.proxy_key_input, "aikira_proxy_key");
        y += ctx.s(42.0);

        let bw = (cin.w - ctx.s(12.0)) / 3.0;
        if draw_button(ctx, Rect::new(cin.x, y, bw, ctx.s(32.0)), "Use Local Ollama", None, false) {
            self.proxy_url_input.set_text("http://127.0.0.1:11434/v1");
            if self.proxy_model_input.text.trim().is_empty() {
                let first = state.ollama_models.first().map(|m| m.name.as_str()).unwrap_or("llama3.2");
                self.proxy_model_input.set_text(first);
            }
        }
        if draw_button(ctx, Rect::new(cin.x + bw + ctx.s(6.0), y, bw, ctx.s(32.0)), "Save Proxy", Some("check"), true) {
            let existing_id = state.aikira_db.proxies.first().map(|p| p.id.clone()).unwrap_or_default();
            let proxy = AikiraProxy {
                id: existing_id,
                name: "Primary Proxy".into(),
                base_url: self.proxy_url_input.text.trim().to_string(),
                api_key: self.proxy_key_input.text.trim().to_string(),
                model: self.proxy_model_input.text.trim().to_string(),
                is_default: true,
                ..Default::default()
            };
            let _ = state.services.aikira.upsert_proxy(proxy);
            state.aikira_db = state.services.aikira.snapshot().unwrap_or_default();
            self.status_msg = "Proxy saved".into();
        }
        if draw_button(ctx, Rect::new(cin.x + 2.0 * (bw + ctx.s(6.0)), y, bw, ctx.s(32.0)), "Test Latency", Some("refresh"), self.proxy_test_slot.in_flight)
            && !self.proxy_test_slot.in_flight
        {
            let proxy = AikiraProxy {
                base_url: self.proxy_url_input.text.trim().to_string(),
                api_key: self.proxy_key_input.text.trim().to_string(),
                model: self.proxy_model_input.text.trim().to_string(),
                ..Default::default()
            };
            self.status_msg = "Testing proxy...".into();
            self.proxy_test_slot.spawn(move || test_proxy_connectivity(&proxy));
        }

        if !self.status_msg.is_empty() {
            draw_label(
                ctx,
                &self.status_msg,
                Rect::new(area.x, card.bottom() + ctx.s(12.0), area.w, ctx.s(22.0)),
                ctx.s(12.0),
                FontWeight::Medium,
                TextAlign::CenterLeft,
                muted,
            );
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
    fn anime_manga_novel_busy_and_state_transitions() {
        let anime = AnimePanelView::new();
        assert!(!anime.is_busy());
        assert_eq!(anime.tab, AnimeTab::Trending);

        let mut manga = MangaReaderView::new();
        assert!(!manga.is_busy());
        manga.pages = vec![
            MangaPage { index: 0, image_url: "https://example.com/1.jpg".into() },
            MangaPage { index: 1, image_url: "https://example.com/2.jpg".into() },
        ];
        let mut state = ShellState::new(1366.0, 768.0);
        manga.step_page(1, &mut state);
        assert_eq!(manga.current_page, 1);
        manga.step_page(5, &mut state);
        assert_eq!(manga.current_page, 1);
        manga.step_page(-5, &mut state);
        assert_eq!(manga.current_page, 0);

        let mut novel = NovelReaderView::new();
        assert!(!novel.is_busy());
        assert_eq!(novel.reader_theme, NovelTheme::Paper);
        novel.reader_theme = NovelTheme::Sepia;
        assert_eq!(novel.reader_theme.label(), "Sepia");
    }

    #[test]
    fn ollama_and_aikira_chat_and_slash_memory_transitions() {
        let mut ollama = OllamaChatView::new();
        assert!(!ollama.is_streaming());
        ollama.push_user_and_start_placeholder("Hello");
        assert_eq!(ollama.messages.len(), 2);
        assert_eq!(ollama.messages[0].role, "user");
        assert_eq!(ollama.messages[1].role, "assistant");

        let mut state = ShellState::new(1366.0, 768.0);
        let status = handle_aikira_slash_command("/status", &mut state).unwrap();
        assert!(status.contains("System Status:"));
        let theme = handle_aikira_slash_command("/theme", &mut state).unwrap();
        assert!(theme.contains("Active Theme:"));
        let help = handle_aikira_slash_command("/help", &mut state).unwrap();
        assert!(help.contains("/memory"));
        assert!(handle_aikira_slash_command("normal question", &mut state).is_none());

        let mut aikira = AikiraView::new();
        assert!(!aikira.is_streaming());
        aikira.submit_query(&mut state, "/status");
        assert!(aikira.active_conv_id.is_some());
    }
}
