// SPDX-License-Identifier: GPL-3.0-or-later
//! 3D Customizer Book (`CustomizerView`) with opening cover swing, leather boards,
//! `book_paper.hlsl` + `page_turn.hlsl` 44×6 mesh curl animation, left/right thumb index tabs,
//! `BookStyle` per theme, Roman folios, interactive left-page live preview figures,
//! and right-page controls for all 17 spreads across 10 chapters.

use super::{d2d_fill_rect, d2d_stroke_rect, ShaderSurfacePool};
use crate::kit::{draw_text_field, ScrollState, TextInputState, UiCtx};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::{ease_in_out_cubic, ease_out_cubic, PanoramaProjection};
use qs_core::color::Rgba;
use qs_core::config::{
    compute_bento, resolve_bar_palette, save_json, BarStyle, DiscCorner, DiscSkin, EdgeTabConfig,
    ScreenEdge, BAR_ALL_WIDGET_IDS, BAR_SIZED_WIDGET_IDS,
};
use qs_core::matugen::{generate_scheme, SchemeKind, ThemeMode};
use qs_core::pet::PetSpecies;
use qs_render::{FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_themes::{
    accent_of, book_style, theme_for, BookMark, BookPattern, BookRule, BookStyleDef, ThemeId,
};

#[derive(Debug, Clone, Copy)]
pub struct ChapterDef {
    pub id: &'static str,
    pub numeral: &'static str,
    pub label: &'static str,
    pub first_spread: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct SpreadDef {
    pub id: &'static str,
    pub chapter: usize,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub figure: &'static str,
}

pub const CUSTOMIZER_CHAPTERS: [ChapterDef; 10] = [
    ChapterDef { id: "contents", numeral: "I",   label: "Contents",  first_spread: 0 },
    ChapterDef { id: "opening",  numeral: "II",  label: "Opening",   first_spread: 1 },
    ChapterDef { id: "bar",      numeral: "III", label: "Bar",       first_spread: 2 },
    ChapterDef { id: "disc",     numeral: "IV",  label: "Disc",      first_spread: 5 },
    ChapterDef { id: "space",    numeral: "V",   label: "Space",     first_spread: 7 },
    ChapterDef { id: "style",    numeral: "VI",  label: "Style",     first_spread: 9 },
    ChapterDef { id: "desktop",  numeral: "VII", label: "Desktop",   first_spread: 11 },
    ChapterDef { id: "pet",      numeral: "VIII",label: "Pet",       first_spread: 13 },
    ChapterDef { id: "edge",     numeral: "IX",  label: "Edge",      first_spread: 14 },
    ChapterDef { id: "panorama", numeral: "X",   label: "Panorama",  first_spread: 16 },
];

pub const CUSTOMIZER_SPREADS: [SpreadDef; 17] = [
    SpreadDef { id: "contents",  chapter: 0, title: "Table of Contents",       subtitle: "Every chapter of the desktop handbook",         figure: "Frontispiece" },
    SpreadDef { id: "opening",   chapter: 1, title: "Opening & Behaviour",     subtitle: "Hover triggers, bar delays & leave timers",     figure: "Open Mechanics" },
    SpreadDef { id: "bar",       chapter: 2, title: "The Bar",                 subtitle: "Screen edge, strip style & visible modules",    figure: "BarFigure" },
    SpreadDef { id: "barColour", chapter: 2, title: "Bar Colour & Ink",        subtitle: "Tone, custom HSV surface swatch & text ink",    figure: "BarFigure" },
    SpreadDef { id: "barWidths", chapter: 2, title: "Bar Module Widths",       subtitle: "Per-widget pill widths & auto sizing",          figure: "BarFigure" },
    SpreadDef { id: "disc",      chapter: 3, title: "Workspace Disc",          subtitle: "Chamber count, screen corner & auto-reveal",    figure: "DiscFigure" },
    SpreadDef { id: "discForm",  chapter: 3, title: "Disc Geometry & Skin",    subtitle: "Radius, teeth, valleys & Waterwheel/Gris skin", figure: "DiscFigure" },
    SpreadDef { id: "gaps",      chapter: 4, title: "Gaps, Frame & Dock",      subtitle: "Floating insets, border frame & dock flags",    figure: "Space Blueprint" },
    SpreadDef { id: "glass",     chapter: 4, title: "Glass & Visualizer",      subtitle: "Bar translucency, outline & Cava audio waves",  figure: "Glass Specimen" },
    SpreadDef { id: "theme",     chapter: 5, title: "Desktop Theme",           subtitle: "18 thematic worlds, lock sync & screen grade",  figure: "ThemeShelfFigure" },
    SpreadDef { id: "palette",   chapter: 5, title: "Material Palette",        subtitle: "Light/dark mode, 10 schemes & contrast curve",  figure: "PaletteFigure" },
    SpreadDef { id: "desktop",   chapter: 6, title: "Desktop & Night Light",   subtitle: "Canvas widgets, positions & colour warmth",     figure: "DesktopFigure" },
    SpreadDef { id: "notices",   chapter: 6, title: "Notices & Recording",     subtitle: "Do-not-disturb, toast lifetime & capture audio",figure: "Notice Preview" },
    SpreadDef { id: "pet",       chapter: 7, title: "Bar Pet Companion",       subtitle: "Species, fur, chatter & care actions",          figure: "PetFigure" },
    SpreadDef { id: "edgeline",  chapter: 8, title: "Edge Line Drawer",        subtitle: "Anchor edge, minimal mode & auto-close delay",  figure: "EdgeTabsFigure" },
    SpreadDef { id: "edgeTabs",  chapter: 8, title: "Edge Tabs & Collages",    subtitle: "Manage bento drawer tabs and panel members",   figure: "EdgeTabsFigure" },
    SpreadDef { id: "panorama",  chapter: 9, title: "Panorama & Switcher",     subtitle: "Concave cylinder curve, depth & switcher mode", figure: "PanoramaFigure" },
];

#[repr(C)]
#[derive(Clone, Copy)]
struct BookPaperUniforms {
    paper: [f32; 4],
    shade: [f32; 4],
    ink: [f32; 4],
    item_width: f32,
    item_height: f32,
    spine_side: f32,
    grain: f32,
    fibres: f32,
    age: f32,
    gutter: f32,
    seed: f32,
    pattern: f32,
    opacity: f32,
    _pad0: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PageTurnUniforms {
    mvp: [f32; 16],
    opacity: f32,
    page_w: f32,
    page_h: f32,
    spine_x: f32,
    dir: f32,
    spine_angle: f32,
    edge_angle: f32,
    eye: f32,
}

pub struct CustomizerView {
    spread_idx: usize,
    open_progress: f32,
    turn_active: bool,
    turn_progress: f32,
    turn_dir: f32,
    turn_from: usize,
    turn_to: usize,
    scroll_right: ScrollState,
    hsv_h: f32,
    hsv_s: f32,
    hsv_v: f32,
    hsv_synced_hex: String,
    pet_name_input: TextInputState,
    pet_name_synced: String,
    disc_preview_spin: f32,
    dragging_widget: Option<String>,
    last_theme_id: Option<ThemeId>,
}

impl Default for CustomizerView {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomizerView {
    pub fn new() -> Self {
        Self {
            spread_idx: 0,
            open_progress: 0.0,
            turn_active: false,
            turn_progress: 0.0,
            turn_dir: 1.0,
            turn_from: 0,
            turn_to: 0,
            scroll_right: ScrollState::default(),
            hsv_h: 0.72,
            hsv_s: 0.55,
            hsv_v: 0.85,
            hsv_synced_hex: String::new(),
            pet_name_input: TextInputState::with_placeholder("Mochi"),
            pet_name_synced: String::new(),
            disc_preview_spin: 0.0,
            dragging_widget: None,
            last_theme_id: None,
        }
    }

    pub fn spread_count() -> usize {
        CUSTOMIZER_SPREADS.len()
    }

    pub fn chapter_count() -> usize {
        CUSTOMIZER_CHAPTERS.len()
    }

    pub fn current_spread_id(&self) -> &'static str {
        CUSTOMIZER_SPREADS[self.spread_idx].id
    }

    pub fn current_spread_index(&self) -> usize {
        self.spread_idx
    }

    pub fn is_animating(&self) -> bool {
        self.open_progress < 0.999 || self.turn_active
    }

    pub fn reset_cover_swing(&mut self) {
        self.open_progress = 0.0;
    }

    pub fn go_to_spread(&mut self, id: &str) {
        if let Some(idx) = CUSTOMIZER_SPREADS
            .iter()
            .position(|s| s.id.eq_ignore_ascii_case(id))
        {
            self.start_turn(idx);
        }
    }

    pub fn start_turn(&mut self, target: usize) {
        let target = target.min(CUSTOMIZER_SPREADS.len() - 1);
        if target == self.spread_idx && !self.turn_active {
            return;
        }
        let from = self.spread_idx;
        self.turn_dir = if target >= from { 1.0 } else { -1.0 };
        self.turn_from = from;
        self.turn_to = target;
        self.turn_progress = 0.0;
        self.turn_active = true;
        self.spread_idx = target;
        self.scroll_right.target = 0.0;
        self.scroll_right.offset = 0.0;
    }

    pub fn step_animations(&mut self, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);
        if self.open_progress < 1.0 {
            self.open_progress = (self.open_progress + dt * 2.4).min(1.0);
        }
        if self.turn_active {
            self.turn_progress += dt * 2.6;
            if self.turn_progress >= 1.0 {
                self.turn_progress = 1.0;
                self.turn_active = false;
            }
        }
    }

    pub(crate) fn render(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        pool: &mut ShaderSurfacePool,
        area: Rect,
    ) {
        if !state.customizer_chapter.is_empty() {
            let req = std::mem::take(&mut state.customizer_chapter);
            self.go_to_spread(&req);
        }

        // Sync inputs cleanly from state
        if self.pet_name_synced != state.pet.name {
            self.pet_name_input.set_text(&state.pet.name);
            self.pet_name_synced = state.pet.name.clone();
        }
        if !state.bar_settings.custom_color.is_empty()
            && self.hsv_synced_hex != state.bar_settings.custom_color
        {
            if let Some(c) = Rgba::from_hex(&state.bar_settings.custom_color) {
                let (h, s, v) = rgba_to_hsv(c);
                self.hsv_h = h;
                self.hsv_s = s;
                self.hsv_v = v;
            }
            self.hsv_synced_hex = state.bar_settings.custom_color.clone();
        }

        // Keyboard navigation (Esc closes, Left/Right turns pages when no field focused)
        if ctx.input.key_pressed(0x1B) {
            state.actions.push(ShellAction::ClosePanel(PanelId::Customizer));
            return;
        }
        if ctx.active_focus.is_none() {
            if ctx.input.key_pressed(0x25) && self.spread_idx > 0 {
                self.start_turn(self.spread_idx - 1);
            } else if ctx.input.key_pressed(0x27) && self.spread_idx + 1 < CUSTOMIZER_SPREADS.len() {
                self.start_turn(self.spread_idx + 1);
            }
        }

        self.step_animations(ctx.input.dt);

        let theme = state.active_theme_id();
        self.last_theme_id = Some(theme);
        let bs = book_style(theme);

        // Backdrop scrim
        ctx.draw.fill_rect(area, Rgba::new(0.02, 0.02, 0.03, 0.56));

        // Compute centered open book geometry with headroom for close control and hanging ribbon
        let max_w = (area.w - ctx.s(120.0)).clamp(620.0, 1140.0);
        let max_h = (area.h - ctx.s(96.0)).clamp(440.0, 700.0);
        let book_w = max_w.min(max_h * 1.56);
        let book_h = (book_w / 1.56).min(max_h);
        let open_e = ease_out_cubic(self.open_progress);

        // During cover swing (open_e < 1), slide book center smoothly from closed right-cover to open center
        let closed_shift = (1.0 - open_e) * book_w * 0.24;
        let book_rect = Rect::new(
            area.center().x - book_w * 0.5 + closed_shift,
            area.center().y - book_h * 0.5,
            book_w,
            book_h,
        );

        let cover_col = bs.resolved_cover(&state.colors);
        let cover_ink = bs.resolved_cover_ink(&state.colors);
        let edge_col = bs.resolved_edge(&state.colors);
        let ribbon_col = bs.resolved_ribbon(&state.colors);
        let board_pad = ctx.s(11.0);
        let board_r = (bs.radius as f32 + 4.0).max(2.0);
        let board_rect = Rect::new(
            book_rect.x - board_pad,
            book_rect.y - board_pad,
            book_rect.w + board_pad * 2.0,
            book_rect.h + board_pad * 2.0,
        );

        // Outer soft drop shadow & leather boards
        ctx.draw.fill_rounded_rect(
            board_rect.offset(0.0, ctx.s(10.0)),
            board_r,
            board_r,
            Rgba::new(0.0, 0.0, 0.0, 0.45),
        );
        ctx.draw.fill_rounded_rect(board_rect, board_r, board_r, cover_col);
        ctx.draw.stroke_rounded_rect(
            board_rect,
            board_r,
            board_r,
            cover_ink.with_alpha(0.35),
            1.5,
        );
        // Leather board inner blind-tooling border
        ctx.draw.stroke_rounded_rect(
            board_rect.inset(4.0, 4.0),
            (board_r - 2.0).max(1.0),
            (board_r - 2.0).max(1.0),
            cover_ink.with_alpha(0.22),
            1.0,
        );

        // Hanging ribbon bookmark below spine
        let spine_x = book_rect.center().x;
        let rib_w = ctx.s(14.0);
        let rib_rect = Rect::new(
            spine_x - rib_w * 0.5,
            book_rect.bottom() - ctx.s(2.0),
            rib_w,
            ctx.s(28.0),
        );
        let rib_pts = [
            Point::new(rib_rect.x, rib_rect.y),
            Point::new(rib_rect.right(), rib_rect.y),
            Point::new(rib_rect.right(), rib_rect.bottom()),
            Point::new(spine_x, rib_rect.bottom() - ctx.s(7.0)),
            Point::new(rib_rect.x, rib_rect.bottom()),
        ];
        ctx.draw.fill_polygon(&rib_pts, ribbon_col);

        // Fore-edge page block thickness along outer left/right edges
        let edge_w = ctx.s(5.0);
        ctx.draw.fill_rect(
            Rect::new(book_rect.x - edge_w, book_rect.y + 3.0, edge_w, book_rect.h - 6.0),
            edge_col,
        );
        ctx.draw.fill_rect(
            Rect::new(book_rect.right(), book_rect.y + 3.0, edge_w, book_rect.h - 6.0),
            edge_col,
        );

        // Thumb index tabs along left and right outer leather borders
        self.render_thumb_tabs(ctx, state, bs, board_rect);

        // Page halves
        let page_w = book_rect.w * 0.5;
        let left_page = Rect::new(book_rect.x, book_rect.y, page_w, book_rect.h);
        let right_page = Rect::new(book_rect.x + page_w, book_rect.y, page_w, book_rect.h);

        // Render left & right paper via HLSL `book_paper.hlsl`
        self.draw_paper_sheet(ctx, state, pool, bs, left_page, 0.0, "book_left_paper", "book_left_cb", 1.0);
        self.draw_paper_sheet(ctx, state, pool, bs, right_page, 1.0, "book_right_paper", "book_right_cb", 1.0);

        // Spine crease line
        ctx.draw.draw_line(
            Point::new(spine_x, book_rect.y + 2.0),
            Point::new(spine_x, book_rect.bottom() - 2.0),
            bs.resolved_shade(&state.colors).with_alpha(0.45),
            2.0,
        );

        // Render page contents
        if open_e > 0.35 {
            let content_alpha = ((open_e - 0.35) / 0.65).clamp(0.0, 1.0);
            if content_alpha > 0.05 {
                let spread = CUSTOMIZER_SPREADS[self.spread_idx];
                self.render_left_page(ctx, state, bs, left_page, spread);
                self.render_right_page(ctx, state, bs, right_page, spread);
            }
        }

        // Opening leather front cover swing leaf (covers left half while open_progress < 1.0)
        if self.open_progress < 0.995 {
            self.render_opening_cover_swing(ctx, state, bs, book_rect, open_e);
        }

        // Animated 44×6 HLSL `page_turn.hlsl` leaf curl overlay during spread transition
        if self.turn_active {
            self.render_page_turn_curl(ctx, state, pool, bs, book_rect);
        }

        // Top-right close button kept inside viewport bounds above leather board
        let close_y = (board_rect.y - ctx.s(32.0)).max(area.y + ctx.s(8.0));
        let close_btn = Rect::new(board_rect.right() - ctx.s(36.0), close_y, ctx.s(36.0), ctx.s(26.0));
        ctx.draw.fill_rounded_rect(close_btn, 6.0, 6.0, cover_col);
        ctx.draw.stroke_rounded_rect(close_btn, 6.0, 6.0, cover_ink.with_alpha(0.4), 1.0);
        let _ = ctx.draw.draw_icon(ctx.fonts, "close", close_btn, ctx.s(15.0), cover_ink);
        if ctx.input.clicked(close_btn) {
            state.actions.push(ShellAction::ClosePanel(PanelId::Customizer));
        }
    }

    fn render_opening_cover_swing(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        book_rect: Rect,
        open_e: f32,
    ) {
        let cover_col = bs.resolved_cover(&state.colors);
        let cover_ink = bs.resolved_cover_ink(&state.colors);
        let spine_x = book_rect.center().x;
        let half_w = book_rect.w * 0.5;
        let angle = open_e * std::f32::consts::PI;
        let cos_a = angle.cos(); // +1 closed (over right half), 0 edge-on, -1 open (over left half)
        let w = (half_w * cos_a.abs()).max(4.0);
        let x = if cos_a >= 0.0 { spine_x } else { spine_x - w };
        let swing_rect = Rect::new(x, book_rect.y - 4.0, w, book_rect.h + 8.0);
        let alpha = (1.0 - (open_e - 0.82).max(0.0) / 0.18).clamp(0.0, 1.0);

        ctx.draw.fill_rounded_rect(swing_rect, 4.0, 4.0, cover_col.with_alpha(alpha));
        ctx.draw.stroke_rounded_rect(swing_rect, 4.0, 4.0, cover_ink.with_alpha(0.55 * alpha), 1.5);
        if cos_a > 0.18 && w > 60.0 {
            let fam = bs.display;
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                bs.title,
                Rect::new(swing_rect.x + 12.0, swing_rect.y + swing_rect.h * 0.34, w - 24.0, 48.0),
                fam,
                ctx.s(26.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::Wrap,
                cover_ink.with_alpha(alpha),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                bs.subtitle,
                Rect::new(swing_rect.x + 12.0, swing_rect.y + swing_rect.h * 0.48, w - 24.0, 36.0),
                bs.body,
                ctx.s(13.0),
                FontWeight::Regular,
                true,
                TextAlign::Center,
                TextWrap::Wrap,
                cover_ink.with_alpha(0.8 * alpha),
            );
        }
    }

    fn render_thumb_tabs(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        board_rect: Rect,
    ) {
        let cur_ch = CUSTOMIZER_SPREADS[self.spread_idx].chapter;
        let tab_w = ctx.s(58.0);
        let tab_h = ((board_rect.h - ctx.s(36.0)) / CUSTOMIZER_CHAPTERS.len() as f32).clamp(22.0, 42.0);
        let paper = bs.resolved_paper(&state.colors);
        let ink = bs.resolved_ink(&state.colors);
        let accent = bs.resolved_accent(&state.colors);

        for (i, ch) in CUSTOMIZER_CHAPTERS.iter().enumerate() {
            let on_left = i < cur_ch;
            let is_cur = i == cur_ch;
            let y = board_rect.y + ctx.s(18.0) + i as f32 * tab_h;
            let x = if on_left {
                board_rect.x - tab_w + ctx.s(6.0)
            } else {
                board_rect.right() - ctx.s(6.0)
            };
            let r = Rect::new(x, y + 2.0, tab_w, tab_h - 4.0);
            let hovered = ctx.input.hovered(r);
            let bg = if is_cur {
                accent
            } else if hovered {
                bs.resolved_well_hover(&state.colors).tint(paper.with_alpha(0.75))
            } else {
                paper.darker(if bs.light_paper(&state.colors) { 1.07 } else { 0.85 })
            };
            let fg = if is_cur { bs.resolved_on_accent(&state.colors) } else { ink };
            ctx.draw.fill_rounded_rect(r, 4.0, 4.0, bg);
            ctx.draw.stroke_rounded_rect(r, 4.0, 4.0, bs.resolved_line(&state.colors), 1.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                ch.label,
                r.inset(4.0, 0.0),
                bs.ui,
                ctx.s(10.5),
                if is_cur { FontWeight::Bold } else { FontWeight::Medium },
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                fg,
            );
            if ctx.input.clicked(r) {
                self.start_turn(ch.first_spread);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_paper_sheet(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        pool: &mut ShaderSurfacePool,
        bs: &BookStyleDef,
        rect: Rect,
        spine_side: f32,
        slot: &str,
        cb_key: &'static str,
        opacity: f32,
    ) {
        let paper = bs.resolved_paper(&state.colors);
        let shade = bs.resolved_shade(&state.colors);
        let ink = bs.resolved_ink(&state.colors);
        let pat_idx = match bs.pattern {
            BookPattern::None => 0.0,
            BookPattern::Dots => 1.0,
            BookPattern::Scanlines => 2.0,
            BookPattern::Stars => 3.0,
            BookPattern::Rain => 4.0,
            BookPattern::Sonar => 5.0,
        };
        let u = BookPaperUniforms {
            paper: paper.to_array(),
            shade: shade.to_array(),
            ink: ink.to_array(),
            item_width: rect.w,
            item_height: rect.h,
            spine_side,
            grain: bs.grain,
            fibres: bs.fibres,
            age: bs.age,
            gutter: 1.0,
            seed: 1.0 + spine_side * 13.7,
            pattern: pat_idx,
            opacity,
            _pad0: [0.0; 2],
        };
        if !pool.draw_shader_quad(ctx, &state.paths, slot, cb_key, rect, "book_paper", &u, &[], opacity) {
            ctx.draw.fill_rect(rect, paper.with_alpha(opacity));
        }
    }

    fn render_page_turn_curl(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        pool: &mut ShaderSurfacePool,
        bs: &BookStyleDef,
        book_rect: Rect,
    ) {
        pool.ensure_shaders(ctx.shaders, &state.paths);
        if !ctx.shaders.has_vs("page_turn") || !ctx.shaders.has_ps("page_turn") {
            return;
        }
        let pw = (book_rect.w * 0.5).round().max(16.0) as u32;
        let ph = book_rect.h.round().max(16.0) as u32;
        let bw = book_rect.w.round().max(32.0) as u32;

        let paper = bs.resolved_paper(&state.colors);
        let shade = bs.resolved_shade(&state.colors);
        let ink = bs.resolved_ink(&state.colors);
        let accent = bs.resolved_accent(&state.colors);
        let pat_idx = match bs.pattern {
            BookPattern::None => 0.0,
            BookPattern::Dots => 1.0,
            BookPattern::Scanlines => 2.0,
            BookPattern::Stars => 3.0,
            BookPattern::Rain => 4.0,
            BookPattern::Sonar => 5.0,
        };

        let make_u = |spine_side: f32, seed: f32| BookPaperUniforms {
            paper: paper.to_array(),
            shade: shade.to_array(),
            ink: ink.to_array(),
            item_width: pw as f32,
            item_height: ph as f32,
            spine_side,
            grain: bs.grain,
            fibres: bs.fibres,
            age: bs.age,
            gutter: 1.0,
            seed,
            pattern: pat_idx,
            opacity: 1.0,
            _pad0: [0.0; 2],
        };

        let front_side = if self.turn_dir > 0.0 { 1.0 } else { 0.0 };
        let back_side = 1.0 - front_side;
        if !pool.render_shader_offscreen(
            ctx,
            &state.paths,
            "page_turn_front",
            "page_turn_front_cb",
            pw,
            ph,
            "book_paper",
            &make_u(front_side, 3.1 + self.turn_from as f32),
            &[],
        ) {
            return;
        }
        if !pool.render_shader_offscreen(
            ctx,
            &state.paths,
            "page_turn_back",
            "page_turn_back_cb",
            pw,
            ph,
            "book_paper",
            &make_u(back_side, 7.4 + self.turn_to as f32),
            &[],
        ) {
            return;
        }

        // Paint crisp rule & accent header strip onto front & back leaves so text curl is legible
        for (slot, s_idx) in [
            ("page_turn_front", self.turn_from),
            ("page_turn_back", self.turn_to),
        ] {
            let line_col = bs.resolved_line(&state.colors);
            pool.paint_surface_d2d(ctx.gpu, slot, |d2d, brush, w, h| {
                d2d_stroke_rect(d2d, brush, Rect::new(22.0, 22.0, w - 44.0, h - 44.0), line_col, 1.0);
                d2d_fill_rect(d2d, brush, Rect::new(36.0, 44.0, w * 0.45, 5.0), accent.with_alpha(0.65));
                for row in 0..8 {
                    let y = 78.0 + row as f32 * 30.0;
                    let lw = ((w - 84.0) * (0.55 + ((s_idx + row) % 4) as f32 * 0.1)).min(w - 84.0);
                    d2d_fill_rect(d2d, brush, Rect::new(36.0, y, lw, 3.0), ink.with_alpha(0.18));
                }
            });
        }

        if pool.ensure_surface(ctx.gpu, "page_turn_out", bw, ph).is_none() {
            return;
        }
        if pool.ensure_page_turn_mesh(ctx.gpu).is_none() {
            return;
        }

        let e = ease_in_out_cubic(self.turn_progress);
        let spine_angle = e * std::f32::consts::PI;
        let edge_angle = (spine_angle + 0.42 * (e * std::f32::consts::PI).sin())
            .min(std::f32::consts::PI);
        let pt_u = PageTurnUniforms {
            mvp: [
                2.0 / bw as f32, 0.0, 0.0, 0.0,
                0.0, -2.0 / ph as f32, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                -1.0, 1.0, 0.0, 1.0,
            ],
            opacity: 1.0,
            page_w: pw as f32,
            page_h: ph as f32,
            spine_x: bw as f32 * 0.5,
            dir: self.turn_dir,
            spine_angle,
            edge_angle,
            eye: (pw as f32 * 2.4).max(700.0),
        };
        if pool.ensure_cbuffer(ctx.gpu, "page_turn_cb", &pt_u).is_none() {
            return;
        }

        let front_srv = pool.get_surface("page_turn_front").unwrap().target.srv.clone();
        let back_srv = pool.get_surface("page_turn_back").unwrap().target.srv.clone();
        let out_rtv = pool.get_surface("page_turn_out").unwrap().target.rtv.clone();
        let cb = pool.cbuffers["page_turn_cb"].clone();
        let mesh = pool.page_turn_mesh.as_ref().unwrap().clone();

        ctx.shaders.clear_rtv(&out_rtv, Rgba::TRANSPARENT);
        if ctx
            .shaders
            .draw_grid_mesh(
                &out_rtv,
                (bw as f32, ph as f32),
                &mesh,
                "page_turn",
                "page_turn",
                Some(&cb),
                &[Some(&front_srv), Some(&back_srv)],
                true,
            )
            .is_ok()
        {
            let drawable = pool.get_surface("page_turn_out").unwrap().drawable.clone();
            ctx.draw.draw_bitmap(&drawable, book_rect, None, 1.0);
        }
    }

    fn render_left_page(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        page: Rect,
        spread: SpreadDef,
    ) {
        let margin = ctx.s(26.0);
        let inner = page.inset(margin, ctx.s(22.0));
        let ink = bs.resolved_ink(&state.colors);
        let soft = bs.resolved_ink_soft(&state.colors);
        let accent = bs.resolved_accent(&state.colors);
        let line = bs.resolved_line(&state.colors);
        let ch = CUSTOMIZER_CHAPTERS[spread.chapter];

        // Running header
        let hdr_rect = Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0));
        let running = format!("{}  ·  CHAPTER {}", bs.title, ch.numeral);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &running,
            hdr_rect,
            bs.ui,
            ctx.s(10.0),
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            soft,
        );
        draw_book_rule(ctx, bs, state, Point::new(inner.x, hdr_rect.bottom() + 4.0), inner.w);

        // Spread Title & Subtitle
        let title_r = Rect::new(inner.x, hdr_rect.bottom() + ctx.s(10.0), inner.w, ctx.s(30.0));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            spread.title,
            title_r,
            bs.display,
            ctx.s(20.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink,
        );
        let sub_r = Rect::new(inner.x, title_r.bottom(), inner.w, ctx.s(18.0));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            spread.subtitle,
            sub_r,
            bs.body,
            ctx.s(12.0),
            FontWeight::Regular,
            true,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            soft,
        );

        // Interactive figure canvas on left page
        let fig_rect = Rect::new(
            inner.x,
            sub_r.bottom() + ctx.s(12.0),
            inner.w,
            (inner.bottom() - sub_r.bottom() - ctx.s(44.0)).max(120.0),
        );
        ctx.draw.fill_rounded_rect(
            fig_rect,
            bs.radius as f32,
            bs.radius as f32,
            bs.resolved_well(&state.colors),
        );
        ctx.draw.stroke_rounded_rect(
            fig_rect,
            bs.radius as f32,
            bs.radius as f32,
            line,
            1.0,
        );

        let fig_inner = fig_rect.inset(ctx.s(12.0), ctx.s(12.0));
        match spread.id {
            "contents" => self.draw_contents_figure(ctx, state, bs, fig_inner),
            "opening" => self.draw_opening_figure(ctx, state, bs, fig_inner),
            "bar" | "barColour" | "barWidths" => self.draw_bar_figure(ctx, state, bs, fig_inner),
            "disc" | "discForm" => self.draw_disc_figure(ctx, state, bs, fig_inner),
            "gaps" => self.draw_gaps_figure(ctx, state, bs, fig_inner),
            "glass" => self.draw_glass_figure(ctx, state, bs, fig_inner),
            "theme" => self.draw_theme_shelf_figure(ctx, state, bs, fig_inner),
            "palette" => self.draw_palette_figure(ctx, state, bs, fig_inner),
            "desktop" => self.draw_desktop_figure(ctx, state, bs, fig_inner),
            "notices" => self.draw_notices_figure(ctx, state, bs, fig_inner),
            "pet" => self.draw_pet_figure(ctx, state, bs, fig_inner),
            "edgeline" | "edgeTabs" => self.draw_edge_tabs_figure(ctx, state, bs, fig_inner),
            "panorama" => self.draw_panorama_figure(ctx, state, bs, fig_inner),
            _ => {}
        }

        // Left folio & Prev page button
        let footer_y = inner.bottom() - ctx.s(22.0);
        let prev_btn = Rect::new(inner.x, footer_y, ctx.s(74.0), ctx.s(22.0));
        if self.spread_idx > 0
            && book_chip(ctx, bs, state, prev_btn, "‹ Prev", false)
        {
            self.start_turn(self.spread_idx - 1);
        }
        let folio_str = bs.folio((self.spread_idx as u32) * 2 + 1);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &folio_str,
            Rect::new(inner.x, footer_y, inner.w, ctx.s(22.0)),
            bs.effective_numeral_font(),
            ctx.s(11.5),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent,
        );
    }

    fn render_right_page(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        page: Rect,
        spread: SpreadDef,
    ) {
        let margin = ctx.s(26.0);
        let inner = page.inset(margin, ctx.s(22.0));
        let soft = bs.resolved_ink_soft(&state.colors);
        let accent = bs.resolved_accent(&state.colors);

        // Running header
        let hdr_rect = Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0));
        let hdr_text = format!("{}  {}  {}", bs.fleuron, spread.title, bs.fleuron);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr_text,
            hdr_rect,
            bs.ui,
            ctx.s(10.5),
            FontWeight::Medium,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            soft,
        );
        draw_book_rule(ctx, bs, state, Point::new(inner.x, hdr_rect.bottom() + 4.0), inner.w);

        let body_rect = Rect::new(
            inner.x,
            hdr_rect.bottom() + ctx.s(12.0),
            inner.w,
            (inner.bottom() - hdr_rect.bottom() - ctx.s(42.0)).max(120.0),
        );
        self.scroll_right.update(body_rect, ctx.input);

        let _clip = crate::kit::AxisClipGuard::push(ctx.draw, body_rect);
        let start_y = body_rect.y - self.scroll_right.offset;
        let end_y = match spread.id {
            "contents" => self.controls_contents(ctx, state, bs, body_rect, start_y),
            "opening" => self.controls_opening(ctx, state, bs, body_rect, start_y),
            "bar" => self.controls_bar(ctx, state, bs, body_rect, start_y),
            "barColour" => self.controls_bar_colour(ctx, state, bs, body_rect, start_y),
            "barWidths" => self.controls_bar_widths(ctx, state, bs, body_rect, start_y),
            "disc" => self.controls_disc(ctx, state, bs, body_rect, start_y),
            "discForm" => self.controls_disc_form(ctx, state, bs, body_rect, start_y),
            "gaps" => self.controls_gaps(ctx, state, bs, body_rect, start_y),
            "glass" => self.controls_glass(ctx, state, bs, body_rect, start_y),
            "theme" => self.controls_theme(ctx, state, bs, body_rect, start_y),
            "palette" => self.controls_palette(ctx, state, bs, body_rect, start_y),
            "desktop" => self.controls_desktop(ctx, state, bs, body_rect, start_y),
            "notices" => self.controls_notices(ctx, state, bs, body_rect, start_y),
            "pet" => self.controls_pet(ctx, state, bs, body_rect, start_y),
            "edgeline" => self.controls_edgeline(ctx, state, bs, body_rect, start_y),
            "edgeTabs" => self.controls_edge_tabs(ctx, state, bs, body_rect, start_y),
            "panorama" => self.controls_panorama(ctx, state, bs, body_rect, start_y),
            _ => start_y,
        };
        drop(_clip);
        self.scroll_right.content_height = (end_y - start_y).max(body_rect.h);

        // Right folio & Next page button
        let footer_y = inner.bottom() - ctx.s(22.0);
        let folio_str = bs.folio((self.spread_idx as u32) * 2 + 2);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &folio_str,
            Rect::new(inner.x, footer_y, inner.w, ctx.s(22.0)),
            bs.effective_numeral_font(),
            ctx.s(11.5),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent,
        );
        let next_btn = Rect::new(inner.right() - ctx.s(74.0), footer_y, ctx.s(74.0), ctx.s(22.0));
        if self.spread_idx + 1 < CUSTOMIZER_SPREADS.len()
            && book_chip(ctx, bs, state, next_btn, "Next ›", false)
        {
            self.start_turn(self.spread_idx + 1);
        }
    }

    // ── Left-Page Interactive Live Preview Figures ───────────────────────────

    fn draw_contents_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let accent2 = bs.resolved_accent2(&state.colors);
        let ink = bs.resolved_ink(&state.colors);
        let soft = bs.resolved_ink_soft(&state.colors);
        let c = r.center();
        ctx.draw.stroke_circle(c, (r.w.min(r.h) * 0.34).max(40.0), accent.with_alpha(0.35), 1.5);
        ctx.draw.stroke_circle(c, (r.w.min(r.h) * 0.28).max(32.0), accent2.with_alpha(0.3), 1.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            bs.fleuron,
            Rect::new(c.x - 40.0, r.y + r.h * 0.14, 80.0, 44.0),
            bs.display,
            ctx.s(30.0),
            FontWeight::Regular,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            bs.title,
            Rect::new(r.x + 12.0, c.y - 22.0, r.w - 24.0, 38.0),
            bs.display,
            ctx.s(24.0),
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::Wrap,
            ink,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            bs.subtitle,
            Rect::new(r.x + 16.0, c.y + 22.0, r.w - 32.0, 34.0),
            bs.body,
            ctx.s(13.0),
            FontWeight::Regular,
            true,
            TextAlign::Center,
            TextWrap::Wrap,
            soft,
        );
        let info = format!(
            "Theme: {}  ·  {} chapters  ·  {} spreads",
            theme_for(state.active_theme_id()).name,
            CUSTOMIZER_CHAPTERS.len(),
            CUSTOMIZER_SPREADS.len()
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &info,
            Rect::new(r.x + 8.0, r.bottom() - 28.0, r.w - 16.0, 22.0),
            bs.ui,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent,
        );
    }

    fn draw_opening_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let ink = bs.resolved_ink(&state.colors);
        let accent = bs.resolved_accent(&state.colors);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Click cards to toggle Hover / Click trigger mode:",
            Rect::new(r.x, r.y, r.w, 20.0),
            bs.ui,
            ctx.s(11.5),
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            bs.resolved_ink_soft(&state.colors),
        );
        let cards = [
            ("Launcher", state.opening.launcher.clone()),
            ("Notes", state.opening.notes.clone()),
            ("GitHub", state.opening.github.clone()),
            ("Bar Popouts", state.opening.bar.clone()),
        ];
        let cw = (r.w - 10.0) * 0.5;
        let ch = ((r.h - 40.0) * 0.5).min(78.0);
        for (i, (name, mode)) in cards.iter().enumerate() {
            let cx = r.x + (i % 2) as f32 * (cw + 10.0);
            let cy = r.y + 28.0 + (i / 2) as f32 * (ch + 10.0);
            let cr = Rect::new(cx, cy, cw, ch);
            let is_hover = mode == "hover";
            if book_chip(ctx, bs, state, cr, &format!("{name}\n{mode}"), is_hover) {
                let next = if is_hover { "click" } else { "hover" }.to_string();
                match i {
                    0 => state.opening.launcher = next,
                    1 => state.opening.notes = next,
                    2 => state.opening.github = next,
                    _ => state.opening.bar = next,
                }
                state.actions.push(ShellAction::SaveAllConfigs);
            }
        }
        let summary = format!(
            "Bar delay: {} ms  ·  Auto-close: {} ({} ms)",
            state.opening.bar_delay,
            if state.opening.close_on_leave { "on" } else { "off" },
            state.opening.close_delay
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &summary,
            Rect::new(r.x, r.bottom() - 24.0, r.w, 22.0),
            bs.ui,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ink.with_alpha(0.75),
        );
        let _ = accent;
    }

    fn draw_bar_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let pal = resolve_bar_palette(&state.colors, bs.resolved_accent(&state.colors), &state.bar_settings);
        let screen = Rect::new(r.x + 8.0, r.y + 4.0, r.w - 16.0, (r.h - 42.0).max(120.0));
        ctx.draw.fill_rounded_rect(screen, 8.0, 8.0, state.colors.role("surface_container_lowest"));
        ctx.draw.stroke_rounded_rect(screen, 8.0, 8.0, bs.resolved_line(&state.colors), 1.0);

        let inset = if state.bar_settings.style == BarStyle::Floating {
            (state.bar_settings.float_inset as f32 * 0.25).clamp(3.0, 14.0)
        } else {
            0.0
        };
        let bar_h = 24.0;
        let bar_rect = match state.bar_layout.edge {
            ScreenEdge::Top => Rect::new(screen.x + inset, screen.y + inset, screen.w - inset * 2.0, bar_h),
            ScreenEdge::Bottom => Rect::new(screen.x + inset, screen.bottom() - bar_h - inset, screen.w - inset * 2.0, bar_h),
            ScreenEdge::Left => Rect::new(screen.x + inset, screen.y + inset, bar_h, screen.h - inset * 2.0),
            ScreenEdge::Right => Rect::new(screen.right() - bar_h - inset, screen.y + inset, bar_h, screen.h - inset * 2.0),
        };
        if state.bar_settings.is_framed() {
            let fw = (state.bar_settings.frame_width as f32 * 0.35).max(2.0);
            ctx.draw.stroke_rounded_rect(screen.inset(fw * 0.5, fw * 0.5), 8.0, 8.0, pal.fill, fw);
        }
        let rad = if state.bar_settings.style == BarStyle::Pills { 12.0 } else { 4.0 };
        ctx.draw.fill_rounded_rect(bar_rect, rad, rad, pal.fill);
        if state.bar_settings.outline {
            ctx.draw.stroke_rounded_rect(bar_rect, rad, rad, pal.outline, 1.0);
        }

        // Draw live sample widget pills inside bar preview
        let vertical = state.bar_layout.edge.is_vertical();
        let shown: Vec<&str> = BAR_ALL_WIDGET_IDS
            .iter()
            .copied()
            .filter(|id| state.bar_settings.shown(id))
            .take(6)
            .collect();
        for (i, id) in shown.iter().enumerate() {
            let slot = if vertical {
                Rect::new(bar_rect.x + 3.0, bar_rect.y + 6.0 + i as f32 * 24.0, bar_rect.w - 6.0, 18.0)
            } else {
                let w = ((bar_rect.w - 14.0) / shown.len().max(1) as f32).min(54.0);
                Rect::new(bar_rect.x + 5.0 + i as f32 * (w + 2.0), bar_rect.y + 3.0, w, bar_rect.h - 6.0)
            };
            ctx.draw.fill_rounded_rect(slot, rad * 0.6, rad * 0.6, pal.group);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                if vertical { &id[..id.len().min(2)] } else { *id },
                slot,
                bs.ui,
                ctx.s(8.5),
                FontWeight::Medium,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                pal.ink,
            );
        }

        // Interactive quick edge selector row beneath live bar monitor
        let row_y = screen.bottom() + 8.0;
        let edges = [
            (ScreenEdge::Top, "Top"),
            (ScreenEdge::Bottom, "Bottom"),
            (ScreenEdge::Left, "Left"),
            (ScreenEdge::Right, "Right"),
        ];
        let bw = (r.w - 18.0) / 4.0;
        for (i, (edge, lbl)) in edges.iter().enumerate() {
            let br = Rect::new(r.x + i as f32 * (bw + 6.0), row_y, bw, ctx.s(24.0));
            if book_chip(ctx, bs, state, br, lbl, state.bar_layout.edge == *edge) {
                state.actions.push(ShellAction::SetBarEdge(*edge));
            }
        }
    }

    fn draw_disc_figure(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let accent2 = bs.resolved_accent2(&state.colors);
        let ink = bs.resolved_ink(&state.colors);
        let c = Point::new(r.center().x, r.center().y - ctx.s(12.0));
        let scale = (r.w.min(r.h) / 190.0).clamp(0.7, 1.45);
        let disc_r = state.disc_config.disc_radius as f32 * scale * 1.15;
        let chamber_orbit = state.disc_config.chamber_radius as f32 * scale * 1.15;
        let chamber_sz = (state.disc_config.chamber_size as f32 * scale * 0.45).max(8.0);
        let n = state.disc_config.work_space_amount.clamp(3, 10) as usize;

        if ctx.input.hovered(r) && ctx.input.wheel_delta.abs() > 0.01 {
            self.disc_preview_spin += ctx.input.wheel_delta * 0.35;
        }
        let step_k = (1.0 - (-8.0 * ctx.input.dt).exp()).clamp(0.0, 1.0);
        self.disc_preview_spin += (0.0 - self.disc_preview_spin) * step_k * 0.15;

        // Outer disc body (skin-aware)
        match state.disc_config.skin {
            DiscSkin::Default => {
                ctx.draw.draw_circle(c, disc_r, state.colors.role("surface_container_high"));
                let teeth = (n * 2).max(6);
                let tooth_len = (state.disc_config.valley_depth as f32 * 0.14).max(2.0);
                for t in 0..teeth {
                    let ang = (t as f32 / teeth as f32) * std::f32::consts::TAU + self.disc_preview_spin;
                    let p0 = Point::new(c.x + ang.cos() * (disc_r - 2.0), c.y + ang.sin() * (disc_r - 2.0));
                    let p1 = Point::new(c.x + ang.cos() * (disc_r + tooth_len), c.y + ang.sin() * (disc_r + tooth_len));
                    ctx.draw.draw_line(p0, p1, accent.with_alpha(0.55), (state.disc_config.tooth_width as f32 * 0.08).clamp(1.5, 6.0));
                }
            }
            DiscSkin::Waterwheel => {
                ctx.draw.stroke_circle(c, disc_r, accent, 3.0);
                ctx.draw.stroke_circle(c, disc_r * 0.65, accent2.with_alpha(0.6), 1.5);
                for i in 0..n {
                    let ang = (i as f32 / n as f32) * std::f32::consts::TAU + self.disc_preview_spin;
                    ctx.draw.draw_line(
                        c,
                        Point::new(c.x + ang.cos() * disc_r, c.y + ang.sin() * disc_r),
                        ink.with_alpha(0.3),
                        1.5,
                    );
                }
            }
            DiscSkin::Gris => {
                ctx.draw.stroke_circle(c, disc_r, ink.with_alpha(0.45), 1.5);
                ctx.draw.stroke_circle(c, disc_r * 0.85, accent.with_alpha(0.4), 1.0);
            }
        }

        // Chambers around orbit (click any chamber to preview switching workspace)
        for i in 0..n {
            let ang = -std::f32::consts::FRAC_PI_2
                + (i as f32 / n as f32) * std::f32::consts::TAU
                + self.disc_preview_spin;
            let pt = Point::new(c.x + ang.cos() * chamber_orbit, c.y + ang.sin() * chamber_orbit);
            let active = i == state.current_workspace;
            let col = if active { accent } else { state.colors.role("surface_container_lowest") };
            ctx.draw.draw_circle(pt, chamber_sz, col);
            ctx.draw.stroke_circle(pt, chamber_sz, accent.with_alpha(0.6), 1.0);
            let num_r = Rect::new(pt.x - chamber_sz, pt.y - chamber_sz, chamber_sz * 2.0, chamber_sz * 2.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{}", i + 1),
                num_r,
                bs.ui,
                ctx.s(10.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                if active { bs.resolved_on_accent(&state.colors) } else { state.colors.role("on_surface") },
            );
            if ctx.input.clicked(num_r) {
                state.actions.push(ShellAction::GoToWorkspace(i));
            }
        }

        let cap = format!(
            "Skin: {:?} · Corner: {:?} · Scroll wheel to spin",
            state.disc_config.skin, state.disc_config.corner
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &cap,
            Rect::new(r.x, r.bottom() - 22.0, r.w, 20.0),
            bs.ui,
            ctx.s(10.5),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            bs.resolved_ink_soft(&state.colors),
        );
    }

    fn draw_gaps_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let screen = Rect::new(r.x + 12.0, r.y + 8.0, r.w - 24.0, r.h - 40.0);
        ctx.draw.fill_rounded_rect(screen, 8.0, 8.0, state.colors.role("surface_container_lowest"));
        let fw = (state.bar_settings.frame_width as f32 * 0.4).clamp(2.0, 18.0);
        ctx.draw.stroke_rounded_rect(screen.inset(fw * 0.5, fw * 0.5), 8.0, 8.0, accent.with_alpha(0.35), fw);

        let inset = (state.bar_settings.float_inset as f32 * 0.32).clamp(4.0, 32.0);
        let win_box = screen.inset(inset + fw, inset + fw + 20.0);
        ctx.draw.fill_rounded_rect(win_box, 6.0, 6.0, state.colors.role("surface_container_high"));
        ctx.draw.stroke_rounded_rect(win_box, 6.0, 6.0, accent, 1.5);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("Inset {}px · Frame {}px", state.bar_settings.float_inset, state.bar_settings.frame_width),
            win_box,
            bs.ui,
            ctx.s(11.5),
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );
        if state.settings.dock {
            let dock = Rect::new(screen.center().x - 58.0, screen.bottom() - 22.0, 116.0, 16.0);
            ctx.draw.fill_rounded_rect(dock, 8.0, 8.0, accent.with_alpha(0.8));
        }
    }

    fn draw_glass_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let bg = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, r.h - 16.0);
        ctx.draw.draw_linear_gradient(
            bg,
            Point::new(bg.x, bg.y),
            Point::new(bg.right(), bg.bottom()),
            &[(0.0, accent.with_alpha(0.45)), (1.0, bs.resolved_accent2(&state.colors).with_alpha(0.45))],
            8.0,
        ).ok();

        let alpha = (1.0 - state.bar_settings.transparency).clamp(0.05, 1.0);
        let glass_bar = Rect::new(bg.x + 16.0, bg.y + 24.0, bg.w - 32.0, 34.0);
        ctx.draw.fill_rounded_rect(
            glass_bar,
            12.0,
            12.0,
            state.colors.role("surface_container").set_alpha(alpha),
        );
        if state.bar_settings.outline {
            ctx.draw.stroke_rounded_rect(glass_bar, 12.0, 12.0, accent, 1.5);
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("Opacity {:.0}%  ·  Cava {}", alpha * 100.0, if state.cava_config.enabled { "ON" } else { "OFF" }),
            glass_bar,
            bs.ui,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );

        // Live Cava wave specimen
        let bars = 18usize;
        let bw = (bg.w - 40.0) / bars as f32;
        for i in 0..bars {
            let phase = (ctx.input.now_secs as f32 * 3.0 + i as f32 * 0.45).sin() * 0.5 + 0.5;
            let amp = if state.cava_config.enabled {
                state.cava_snapshot.values.get(i).copied().unwrap_or(phase * 0.7)
            } else {
                0.08
            };
            let bh = (amp.clamp(0.05, 1.0) * 56.0).max(4.0);
            let br = Rect::new(bg.x + 20.0 + i as f32 * bw, bg.bottom() - 24.0 - bh, (bw - 3.0).max(2.0), bh);
            ctx.draw.fill_rounded_rect(br, 2.0, 2.0, accent);
        }
    }

    fn draw_theme_shelf_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let active = state.active_theme_id();
        let cols = 3usize;
        let rows = 6usize;
        let gap = 6.0;
        let cw = (r.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = ((r.h - gap * (rows as f32 - 1.0)) / rows as f32).max(26.0);
        for (i, tid) in ThemeId::ALL.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cr = Rect::new(r.x + col as f32 * (cw + gap), r.y + row as f32 * (ch + gap), cw, ch);
            let def = theme_for(*tid);
            let a1 = accent_of(*tid, &state.colors);
            let is_sel = *tid == active;
            let bg = if is_sel { a1.with_alpha(0.24) } else { bs.resolved_well(&state.colors) };
            ctx.draw.fill_rounded_rect(cr, 4.0, 4.0, bg);
            ctx.draw.stroke_rounded_rect(
                cr,
                4.0,
                4.0,
                if is_sel { a1 } else { bs.resolved_line(&state.colors) },
                if is_sel { 1.5 } else { 0.8 },
            );
            ctx.draw.draw_circle(Point::new(cr.x + 10.0, cr.center().y), 4.5, a1);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                def.name,
                Rect::new(cr.x + 18.0, cr.y, cr.w - 22.0, cr.h),
                bs.ui,
                ctx.s(10.0),
                if is_sel { FontWeight::Bold } else { FontWeight::Medium },
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                bs.resolved_ink(&state.colors),
            );
            if ctx.input.clicked(cr) {
                state.actions.push(ShellAction::SwitchTheme(*tid));
            }
        }
    }

    fn draw_palette_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let swatches = [
            ("primary", state.colors.role("primary"), state.colors.role("on_primary")),
            ("primary_container", state.colors.role("primary_container"), state.colors.role("on_primary_container")),
            ("secondary", state.colors.role("secondary"), state.colors.role("on_secondary")),
            ("tertiary", state.colors.role("tertiary"), state.colors.role("on_tertiary")),
            ("surface_high", state.colors.role("surface_container_high"), state.colors.role("on_surface")),
            ("error", state.colors.role("error"), state.colors.role("on_error")),
        ];
        let cols = 2usize;
        let gap = 8.0;
        let cw = (r.w - gap) / cols as f32;
        let ch = ((r.h - 36.0) / 3.0).clamp(38.0, 62.0);
        for (i, (name, bg, fg)) in swatches.iter().enumerate() {
            let sr = Rect::new(r.x + (i % 2) as f32 * (cw + gap), r.y + (i / 2) as f32 * (ch + gap), cw, ch);
            ctx.draw.fill_rounded_rect(sr, 6.0, 6.0, *bg);
            ctx.draw.stroke_rounded_rect(sr, 6.0, 6.0, bs.resolved_line(&state.colors), 0.8);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{name}\n{}", bg.to_hex_rgb()),
                sr.inset(8.0, 4.0),
                bs.ui,
                ctx.s(10.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::Wrap,
                *fg,
            );
        }
        let mode_lbl = format!(
            "Mode: {:?}  ·  Scheme: {}  ·  Contrast: {:.1}",
            state.scheme.mode,
            state.scheme.scheme.label(),
            state.scheme.contrast
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &mode_lbl,
            Rect::new(r.x, r.bottom() - 22.0, r.w, 20.0),
            bs.ui,
            ctx.s(10.5),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            bs.resolved_ink_soft(&state.colors),
        );
    }

    fn draw_desktop_figure(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let mon = Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 28.0);
        ctx.draw.fill_rounded_rect(mon, 8.0, 8.0, state.colors.role("surface_container_lowest"));
        ctx.draw.stroke_rounded_rect(mon, 8.0, 8.0, bs.resolved_line(&state.colors), 1.0);

        let ids = ["clock", "music", "sysmon", "quote", "lyrics"];
        for id in ids {
            let on = state.desktop_widgets.on.get(id).copied().unwrap_or(true);
            let pos = state.desktop_widgets.positions.get(id).cloned().unwrap_or_default();
            let wx = mon.x + pos.x.clamp(0.05, 0.90) * (mon.w - 58.0);
            let wy = mon.y + pos.y.clamp(0.05, 0.88) * (mon.h - 24.0);
            let wr = Rect::new(wx, wy, 56.0, 22.0);
            if ctx.input.clicked(wr) {
                self.dragging_widget = Some(id.to_string());
            }
            if self.dragging_widget.as_deref() == Some(id) {
                if ctx.input.left_down {
                    let nx = ((ctx.input.mouse_x - mon.x - 28.0) / (mon.w - 58.0).max(1.0)).clamp(0.02, 0.95);
                    let ny = ((ctx.input.mouse_y - mon.y - 11.0) / (mon.h - 24.0).max(1.0)).clamp(0.02, 0.95);
                    if let Some(entry) = state.desktop_widgets.positions.get_mut(id) {
                        entry.x = nx;
                        entry.y = ny;
                    }
                } else {
                    self.dragging_widget = None;
                    state.actions.push(ShellAction::SaveDesktopWidgets);
                }
            }
            let bg = if on { accent.with_alpha(0.28) } else { state.colors.role("surface_container_high").with_alpha(0.4) };
            ctx.draw.fill_rounded_rect(wr, 4.0, 4.0, bg);
            ctx.draw.stroke_rounded_rect(wr, 4.0, 4.0, if on { accent } else { bs.resolved_line(&state.colors) }, 1.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                id,
                wr,
                bs.ui,
                ctx.s(9.5),
                FontWeight::SemiBold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                state.colors.role("on_surface"),
            );
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Drag desktop widget badges to reposition",
            Rect::new(r.x, r.bottom() - 20.0, r.w, 18.0),
            bs.ui,
            ctx.s(10.0),
            FontWeight::Regular,
            true,
            TextAlign::Center,
            TextWrap::NoWrap,
            bs.resolved_ink_soft(&state.colors),
        );
    }

    fn draw_notices_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let toast = Rect::new(r.x + 16.0, r.y + 30.0, r.w - 32.0, 72.0);
        ctx.draw.fill_rounded_rect(toast, 10.0, 10.0, state.colors.role("surface_container_high"));
        ctx.draw.stroke_rounded_rect(toast, 10.0, 10.0, accent, 1.5);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            if state.notifications_cfg.dnd { "Do Not Disturb is ON" } else { "Sample Notification Toast" },
            Rect::new(toast.x + 12.0, toast.y + 10.0, toast.w - 24.0, 22.0),
            bs.ui,
            ctx.s(13.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("Visible for {}s  ·  Recorder audio: {}", state.notifications_cfg.toast_seconds, if state.screen_record_cfg.sound { "ON" } else { "OFF" }),
            Rect::new(toast.x + 12.0, toast.y + 36.0, toast.w - 24.0, 22.0),
            bs.ui,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            state.colors.role("on_surface_variant"),
        );
    }

    fn draw_pet_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let c = Point::new(r.center().x, r.y + r.h * 0.36);
        let fur_col = match state.pet.fur.as_str() {
            "cream" => Rgba::from_rgb_u8(242, 228, 198),
            "midnight" => Rgba::from_rgb_u8(52, 54, 68),
            "ginger" => Rgba::from_rgb_u8(224, 134, 64),
            _ => accent.lerp(Rgba::WHITE, 0.35),
        };
        // Vector silhouette by PetSpecies (Cat / Fox / Bunny)
        match state.pet.species {
            PetSpecies::Cat | PetSpecies::Fox => {
                let ear_h = if state.pet.species == PetSpecies::Fox { 32.0 } else { 24.0 };
                let l_ear = [Point::new(c.x - 24.0, c.y - 10.0), Point::new(c.x - 30.0, c.y - ear_h - 14.0), Point::new(c.x - 6.0, c.y - 22.0)];
                let r_ear = [Point::new(c.x + 24.0, c.y - 10.0), Point::new(c.x + 30.0, c.y - ear_h - 14.0), Point::new(c.x + 6.0, c.y - 22.0)];
                ctx.draw.fill_polygon(&l_ear, fur_col);
                ctx.draw.fill_polygon(&r_ear, fur_col);
            }
            PetSpecies::Bunny => {
                ctx.draw.fill_rounded_rect(Rect::new(c.x - 18.0, c.y - 54.0, 12.0, 34.0), 6.0, 6.0, fur_col);
                ctx.draw.fill_rounded_rect(Rect::new(c.x + 6.0, c.y - 54.0, 12.0, 34.0), 6.0, 6.0, fur_col);
            }
        }
        ctx.draw.draw_circle(c, 28.0, fur_col);
        ctx.draw.draw_circle(Point::new(c.x - 10.0, c.y - 4.0), 3.0, Rgba::from_rgb_u8(26, 22, 24));
        ctx.draw.draw_circle(Point::new(c.x + 10.0, c.y - 4.0), 3.0, Rgba::from_rgb_u8(26, 22, 24));
        ctx.draw.draw_circle(Point::new(c.x, c.y + 4.0), 2.2, accent);

        let mood = state.pet.mood(state.now_local.hour, 0.2);
        let status = format!(
            "{} ({:?}) · Lv.{} {} · mood: {}",
            state.pet.name,
            state.pet.species,
            state.pet.level(),
            state.pet.bond_title(),
            mood
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &status,
            Rect::new(r.x, c.y + 38.0, r.w, 22.0),
            bs.ui,
            ctx.s(11.5),
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            bs.resolved_ink(&state.colors),
        );

        let bw = (r.w - 16.0) / 3.0;
        let by = r.bottom() - ctx.s(28.0);
        if book_chip(ctx, bs, state, Rect::new(r.x, by, bw, ctx.s(26.0)), "Pat", false) {
            state.actions.push(ShellAction::RunIpc(qs_core::ipc::IpcRequest {
                target: "pet".into(),
                func: "pat".into(),
                args: vec![],
            }));
        }
        if book_chip(ctx, bs, state, Rect::new(r.x + bw + 8.0, by, bw, ctx.s(26.0)), "Feed", false) {
            state.actions.push(ShellAction::RunIpc(qs_core::ipc::IpcRequest {
                target: "pet".into(),
                func: "feed".into(),
                args: vec![],
            }));
        }
        if book_chip(ctx, bs, state, Rect::new(r.x + (bw + 8.0) * 2.0, by, bw, ctx.s(26.0)), "Play", false) {
            state.actions.push(ShellAction::RunIpc(qs_core::ipc::IpcRequest {
                target: "pet".into(),
                func: "play".into(),
                args: vec![],
            }));
        }
    }

    fn draw_edge_tabs_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let tab_count = state.edge_line.tabs.len().max(1);
        let tw = (r.w - (tab_count as f32 - 1.0) * 4.0) / tab_count as f32;
        for (i, tab) in state.edge_line.tabs.iter().enumerate() {
            let tr = Rect::new(r.x + i as f32 * (tw + 4.0), r.y, tw, ctx.s(24.0));
            if book_chip(ctx, bs, state, tr, &tab.name, i == state.edge_line.active_tab) {
                state.edge_line.active_tab = i;
            }
        }
        let bento_area = Rect::new(r.x, r.y + ctx.s(32.0), r.w, (r.h - ctx.s(40.0)).max(80.0));
        if let Some(tab) = state.edge_line.tabs.get(state.edge_line.active_tab) {
            let (bw, bh, boxes) = compute_bento(&tab.panels, 1000, 620, true, 12);
            let scale = (bento_area.w / bw.max(1) as f32)
                .min(bento_area.h / bh.max(1) as f32)
                .min(1.0);
            let ox = bento_area.x + (bento_area.w - bw as f32 * scale) * 0.5;
            let oy = bento_area.y + (bento_area.h - bh as f32 * scale) * 0.5;
            for b in boxes {
                let br = Rect::new(ox + b.x as f32 * scale, oy + b.y as f32 * scale, b.w as f32 * scale, b.h as f32 * scale);
                ctx.draw.fill_rounded_rect(br, 4.0, 4.0, state.colors.role("surface_container_high"));
                ctx.draw.stroke_rounded_rect(br, 4.0, 4.0, accent.with_alpha(0.7), 1.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &b.id,
                    br,
                    bs.ui,
                    ctx.s(9.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    state.colors.role("on_surface"),
                );
            }
        }
    }

    fn draw_panorama_figure(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
    ) {
        let accent = bs.resolved_accent(&state.colors);
        let n = state.disc_config.work_space_amount.clamp(3, 10) as usize;
        let proj = PanoramaProjection {
            width: r.w,
            height: r.h,
            dist: 320.0,
            zoom: 0.72,
            kappa: state.panorama_cfg.curve * 0.0022,
            scroll: state.current_workspace as f32 * 110.0,
            pitch: 110.0,
            card_w: 92.0,
            card_h: 56.0,
            count: n,
        };
        for i in 0..n {
            let us = i as f32 * proj.pitch;
            if let Some(p) = proj.forward(us, 0.0) {
                let cw = proj.card_w * p.scale;
                let ch = proj.card_h * p.scale;
                let cr = Rect::new(r.x + p.x - cw * 0.5, r.y + p.y - ch * 0.5, cw, ch);
                if cr.right() < r.x || cr.x > r.right() {
                    continue;
                }
                let active = i == state.current_workspace;
                ctx.draw.fill_rounded_rect(
                    cr,
                    6.0,
                    6.0,
                    if active { accent.with_alpha(0.32) } else { state.colors.role("surface_container_high") },
                );
                ctx.draw.stroke_rounded_rect(
                    cr,
                    6.0,
                    6.0,
                    if active { accent } else { bs.resolved_line(&state.colors) },
                    if active { 1.8 } else { 1.0 },
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("WS {}", i + 1),
                    cr,
                    bs.ui,
                    ctx.s(10.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    state.colors.role("on_surface"),
                );
            }
        }
    }

    // ── Right-Page Controls for All 17 Spreads ───────────────────────────────

    fn controls_contents(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        for (i, sp) in CUSTOMIZER_SPREADS.iter().enumerate().skip(1) {
            let row = Rect::new(r.x, y, r.w, ctx.s(26.0));
            let ch = CUSTOMIZER_CHAPTERS[sp.chapter];
            let label = format!("{:>3}.  {}  —  {}", ch.numeral, sp.title, sp.figure);
            if book_chip(ctx, bs, state, row, &label, false) {
                self.start_turn(i);
            }
            y += ctx.s(29.0);
        }
        y
    }

    fn controls_opening(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Open on Hover vs Click");
        let items = [
            ("Launcher trigger", 0usize),
            ("Notes drawer", 1usize),
            ("GitHub drawer", 2usize),
            ("Bar popouts", 3usize),
        ];
        for (lbl, idx) in items {
            let cur = match idx {
                0 => state.opening.launcher.as_str(),
                1 => state.opening.notes.as_str(),
                2 => state.opening.github.as_str(),
                _ => state.opening.bar.as_str(),
            };
            if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(28.0)), &format!("{lbl} (hover)"), cur == "hover") {
                let next = if cur == "hover" { "click" } else { "hover" }.to_string();
                match idx {
                    0 => state.opening.launcher = next,
                    1 => state.opening.notes = next,
                    2 => state.opening.github = next,
                    _ => state.opening.bar = next,
                }
                state.actions.push(ShellAction::SaveAllConfigs);
            }
            y += ctx.s(32.0);
        }
        let mut bd = state.opening.bar_delay as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(38.0)), "Bar hover delay", &format!("{} ms", state.opening.bar_delay), &mut bd, 0.0, 1500.0, "cust_bar_delay") {
            state.opening.bar_delay = bd.round() as i32;
            state.opening.clamp();
            state.actions.push(ShellAction::SaveAllConfigs);
        }
        y += ctx.s(42.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(28.0)), "Close popouts on mouse leave", state.opening.close_on_leave) {
            state.opening.close_on_leave = !state.opening.close_on_leave;
            state.actions.push(ShellAction::SaveAllConfigs);
        }
        y += ctx.s(32.0);
        let mut cd = state.opening.close_delay as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(38.0)), "Close grace delay", &format!("{} ms", state.opening.close_delay), &mut cd, 150.0, 3000.0, "cust_close_delay") {
            state.opening.close_delay = cd.round() as i32;
            state.opening.clamp();
            state.actions.push(ShellAction::SaveAllConfigs);
        }
        y + ctx.s(44.0)
    }

    fn controls_bar(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Bar Edge & Style");
        let bw = (r.w - 18.0) / 4.0;
        for (i, (edge, lbl)) in [
            (ScreenEdge::Top, "Top"),
            (ScreenEdge::Bottom, "Bottom"),
            (ScreenEdge::Left, "Left"),
            (ScreenEdge::Right, "Right"),
        ]
        .iter()
        .enumerate()
        {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (bw + 6.0), y, bw, ctx.s(26.0)), lbl, state.bar_layout.edge == *edge) {
                state.actions.push(ShellAction::SetBarEdge(*edge));
            }
        }
        y += ctx.s(32.0);
        for (i, (style, lbl)) in [
            (BarStyle::Pills, "Pills"),
            (BarStyle::Strip, "Strip"),
            (BarStyle::Floating, "Floating"),
            (BarStyle::Frame, "Frame"),
        ]
        .iter()
        .enumerate()
        {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (bw + 6.0), y, bw, ctx.s(26.0)), lbl, state.bar_settings.style == *style) {
                state.actions.push(ShellAction::SetBarStyle(*style));
            }
        }
        y += ctx.s(36.0);
        y = book_section(ctx, bs, state, r.x, y, r.w, "Visible Bar Widgets");
        let cols = 3usize;
        let ww = (r.w - 12.0) / cols as f32;
        for (i, id) in BAR_ALL_WIDGET_IDS.iter().enumerate() {
            let cr = Rect::new(r.x + (i % cols) as f32 * (ww + 6.0), y + (i / cols) as f32 * ctx.s(28.0), ww, ctx.s(24.0));
            if book_chip(ctx, bs, state, cr, id, state.bar_settings.shown(id)) {
                state.bar_settings.toggle_widget(id);
                state.actions.push(ShellAction::SaveBarSettings);
            }
        }
        y += ((BAR_ALL_WIDGET_IDS.len() + cols - 1) / cols) as f32 * ctx.s(28.0) + ctx.s(8.0);
        y = book_section(ctx, bs, state, r.x, y, r.w, "Overflow & Scroll Speed");
        let hw = (r.w - 6.0) * 0.5;
        for (i, m) in ["hover", "scroll"].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (hw + 6.0), y, hw, ctx.s(24.0)), m, state.bar_settings.overflow == *m) {
                state.bar_settings.overflow = (*m).into();
                state.actions.push(ShellAction::SaveBarSettings);
            }
        }
        y + ctx.s(30.0)
    }

    fn controls_bar_colour(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Bar Surface Colour & Tone");
        let hw = (r.w - 6.0) * 0.5;
        for (i, m) in ["wallpaper", "custom"].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (hw + 6.0), y, hw, ctx.s(24.0)), m, state.bar_settings.color_mode == *m) {
                state.bar_settings.color_mode = (*m).into();
                if *m == "custom" && state.bar_settings.custom_color.is_empty() {
                    state.bar_settings.custom_color = hsv_to_rgba(self.hsv_h, self.hsv_s, self.hsv_v).to_hex_rgb();
                }
                state.actions.push(ShellAction::SaveBarSettings);
            }
        }
        y += ctx.s(30.0);
        let tones = ["default", "deep", "raised", "primary", "secondary", "tertiary", "vivid"];
        let tw = (r.w - 18.0) / 4.0;
        for (i, t) in tones.iter().enumerate() {
            let tr = Rect::new(r.x + (i % 4) as f32 * (tw + 6.0), y + (i / 4) as f32 * ctx.s(26.0), tw, ctx.s(22.0));
            if book_chip(ctx, bs, state, tr, t, state.bar_settings.tone == *t && state.bar_settings.color_mode == "wallpaper") {
                state.bar_settings.color_mode = "wallpaper".into();
                state.bar_settings.tone = (*t).into();
                state.actions.push(ShellAction::SaveBarSettings);
            }
        }
        y += ctx.s(58.0);

        // Interactive HSV Square + Hue Strip
        y = book_section(ctx, bs, state, r.x, y, r.w, "Custom HSV Picker (Saturation × Value + Hue)");
        let hue_w = ctx.s(22.0);
        let sv_size = (r.w - hue_w - ctx.s(12.0)).min(ctx.s(158.0));
        let sv_rect = Rect::new(r.x, y, sv_size, sv_size);
        let hue_rect = Rect::new(sv_rect.right() + ctx.s(10.0), y, hue_w, sv_size);

        let pure_hue = hsv_to_rgba(self.hsv_h, 1.0, 1.0);
        let _ = ctx.draw.draw_linear_gradient(
            sv_rect,
            Point::new(sv_rect.x, sv_rect.y),
            Point::new(sv_rect.right(), sv_rect.y),
            &[(0.0, Rgba::WHITE), (1.0, pure_hue)],
            4.0,
        );
        let _ = ctx.draw.draw_linear_gradient(
            sv_rect,
            Point::new(sv_rect.x, sv_rect.y),
            Point::new(sv_rect.x, sv_rect.bottom()),
            &[(0.0, Rgba::TRANSPARENT), (1.0, Rgba::BLACK)],
            4.0,
        );
        ctx.draw.stroke_rounded_rect(sv_rect, 4.0, 4.0, bs.resolved_line(&state.colors), 1.0);

        let hue_stops = [
            (0.0 / 6.0, Rgba::rgb(1.0, 0.0, 0.0)),
            (1.0 / 6.0, Rgba::rgb(1.0, 1.0, 0.0)),
            (2.0 / 6.0, Rgba::rgb(0.0, 1.0, 0.0)),
            (3.0 / 6.0, Rgba::rgb(0.0, 1.0, 1.0)),
            (4.0 / 6.0, Rgba::rgb(0.0, 0.0, 1.0)),
            (5.0 / 6.0, Rgba::rgb(1.0, 0.0, 1.0)),
            (1.0,       Rgba::rgb(1.0, 0.0, 0.0)),
        ];
        let _ = ctx.draw.draw_linear_gradient(
            hue_rect,
            Point::new(hue_rect.x, hue_rect.y),
            Point::new(hue_rect.x, hue_rect.bottom()),
            &hue_stops,
            4.0,
        );
        ctx.draw.stroke_rounded_rect(hue_rect, 4.0, 4.0, bs.resolved_line(&state.colors), 1.0);

        if ctx.input.clicked(sv_rect) {
            *ctx.active_drag = Some("cust_hsv_sv".into());
        }
        if ctx.input.clicked(hue_rect) {
            *ctx.active_drag = Some("cust_hsv_hue".into());
        }
        let mut hsv_changed = false;
        if ctx.active_drag.as_deref() == Some("cust_hsv_sv") {
            if ctx.input.left_down {
                self.hsv_s = ((ctx.input.mouse_x - sv_rect.x) / sv_rect.w.max(1.0)).clamp(0.0, 1.0);
                self.hsv_v = (1.0 - (ctx.input.mouse_y - sv_rect.y) / sv_rect.h.max(1.0)).clamp(0.0, 1.0);
                hsv_changed = true;
            } else {
                *ctx.active_drag = None;
            }
        } else if ctx.active_drag.as_deref() == Some("cust_hsv_hue") {
            if ctx.input.left_down {
                self.hsv_h = ((ctx.input.mouse_y - hue_rect.y) / hue_rect.h.max(1.0)).clamp(0.0, 0.999);
                hsv_changed = true;
            } else {
                *ctx.active_drag = None;
            }
        }
        let picked = hsv_to_rgba(self.hsv_h, self.hsv_s, self.hsv_v);
        if hsv_changed {
            let hex = picked.to_hex_rgb();
            state.bar_settings.color_mode = "custom".into();
            state.bar_settings.custom_color = hex.clone();
            self.hsv_synced_hex = hex;
            state.actions.push(ShellAction::SaveBarSettings);
        }

        // Picker reticles & hex preview
        let pt_sv = Point::new(sv_rect.x + self.hsv_s * sv_rect.w, sv_rect.y + (1.0 - self.hsv_v) * sv_rect.h);
        ctx.draw.stroke_circle(pt_sv, 5.5, Rgba::WHITE, 2.0);
        ctx.draw.stroke_circle(pt_sv, 6.5, Rgba::BLACK, 1.0);
        let hy = hue_rect.y + self.hsv_h * hue_rect.h;
        ctx.draw.fill_rect(Rect::new(hue_rect.x - 2.0, hy - 2.0, hue_rect.w + 4.0, 4.0), Rgba::WHITE);

        let info_x = hue_rect.right() + ctx.s(10.0);
        let info_w = (r.right() - info_x).max(40.0);
        ctx.draw.fill_rounded_rect(Rect::new(info_x, y, info_w, ctx.s(36.0)), 6.0, 6.0, picked);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{}\nH {:.0}° S {:.0}%\nV {:.0}%", picked.to_hex_rgb(), self.hsv_h * 360.0, self.hsv_s * 100.0, self.hsv_v * 100.0),
            Rect::new(info_x, y + ctx.s(42.0), info_w, ctx.s(64.0)),
            bs.ui,
            ctx.s(10.5),
            FontWeight::Medium,
            false,
            TextAlign::TopLeft,
            TextWrap::Wrap,
            bs.resolved_ink(&state.colors),
        );
        y += sv_size + ctx.s(14.0);

        // Text ink tone
        y = book_section(ctx, bs, state, r.x, y, r.w, "Bar Ink Tone");
        let itw = (r.w - 18.0) / 4.0;
        for (i, t) in ["auto", "primary", "secondary", "tertiary"].iter().enumerate() {
            let tr = Rect::new(r.x + i as f32 * (itw + 6.0), y, itw, ctx.s(22.0));
            if book_chip(ctx, bs, state, tr, t, state.bar_settings.text_tone == *t) {
                state.bar_settings.text_mode = "wallpaper".into();
                state.bar_settings.text_tone = (*t).into();
                state.actions.push(ShellAction::SaveBarSettings);
            }
        }
        y + ctx.s(30.0)
    }

    fn controls_bar_widths(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Per-Widget Pill Widths");
        for id in BAR_SIZED_WIDGET_IDS {
            let cur = state.bar_settings.widths.get(id).copied().unwrap_or(0);
            let mut val = if cur > 0 { cur as f32 } else { 0.0 };
            let readout = if cur > 0 { format!("{cur} px") } else { "auto".into() };
            let drag_key = format!("bw_{id}");
            if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w - ctx.s(46.0), ctx.s(30.0)), id, &readout, &mut val, 0.0, 320.0, &drag_key) {
                let iv = val.round() as i32;
                if iv < 24 {
                    state.bar_settings.widths.remove(id);
                } else {
                    state.bar_settings.widths.insert(id.to_string(), iv);
                }
                state.bar_settings.clamp();
                state.actions.push(ShellAction::SaveBarSettings);
            }
            if book_chip(ctx, bs, state, Rect::new(r.right() - ctx.s(42.0), y + 4.0, ctx.s(42.0), ctx.s(22.0)), "Auto", cur == 0) {
                state.bar_settings.widths.remove(id);
                state.actions.push(ShellAction::SaveBarSettings);
            }
            y += ctx.s(32.0);
        }
        y
    }

    fn controls_disc(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Workspaces & Placement");
        let mut amt = state.disc_config.work_space_amount as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(36.0)), "Workspace chambers", &format!("{}", state.disc_config.work_space_amount), &mut amt, 3.0, 10.0, "disc_amt") {
            state.disc_config.work_space_amount = amt.round() as i32;
            state.disc_config.clamp();
            state.actions.push(ShellAction::SaveWorkspaceDisc);
        }
        y += ctx.s(40.0);
        let bw = (r.w - 18.0) / 4.0;
        for (i, (c, lbl)) in [
            (DiscCorner::TopLeft, "TL"),
            (DiscCorner::TopRight, "TR"),
            (DiscCorner::BottomLeft, "BL"),
            (DiscCorner::BottomRight, "BR"),
        ]
        .iter()
        .enumerate()
        {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (bw + 6.0), y, bw, ctx.s(24.0)), lbl, state.disc_config.corner == *c) {
                state.disc_config.corner = *c;
                state.actions.push(ShellAction::SaveWorkspaceDisc);
            }
        }
        y += ctx.s(32.0);
        let vw = (r.w - 12.0) / 3.0;
        for (i, v) in ["always", "auto", "hover"].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (vw + 6.0), y, vw, ctx.s(24.0)), v, state.disc_config.visibility == *v) {
                state.disc_config.visibility = (*v).into();
                state.actions.push(ShellAction::SaveWorkspaceDisc);
            }
        }
        y += ctx.s(32.0);
        for (lbl, flag) in [
            ("Reveal on workspace switch", 0usize),
            ("Reveal on edge hover", 1usize),
            ("Open radial picker on switch", 2usize),
        ] {
            let cur = match flag {
                0 => state.disc_config.reveal_on_switch,
                1 => state.disc_config.reveal_on_hover,
                _ => state.disc_config.open_on_switch,
            };
            if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), lbl, cur) {
                match flag {
                    0 => state.disc_config.reveal_on_switch = !cur,
                    1 => state.disc_config.reveal_on_hover = !cur,
                    _ => state.disc_config.open_on_switch = !cur,
                }
                state.actions.push(ShellAction::SaveWorkspaceDisc);
            }
            y += ctx.s(30.0);
        }
        y
    }

    fn controls_disc_form(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Disc Skin & Proportions");
        let sw = (r.w - 12.0) / 3.0;
        for (i, (skin, lbl)) in [
            (DiscSkin::Default, "Gear"),
            (DiscSkin::Waterwheel, "Waterwheel"),
            (DiscSkin::Gris, "Gris"),
        ]
        .iter()
        .enumerate()
        {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (sw + 6.0), y, sw, ctx.s(24.0)), lbl, state.disc_config.skin == *skin) {
                state.disc_config.skin = *skin;
                state.actions.push(ShellAction::SaveWorkspaceDisc);
            }
        }
        y += ctx.s(32.0);
        let mut rad = state.disc_config.disc_radius as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Disc radius", &format!("{} px", state.disc_config.disc_radius), &mut rad, 36.0, 96.0, "disc_rad") {
            state.disc_config.set_size(rad.round() as i32);
            state.actions.push(ShellAction::SaveWorkspaceDisc);
        }
        y += ctx.s(36.0);
        let mut tw = state.disc_config.tooth_width as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Tooth width", &format!("{}", state.disc_config.tooth_width), &mut tw, 0.0, 100.0, "disc_tw") {
            state.disc_config.tooth_width = tw.round() as i32;
            state.disc_config.clamp();
            state.actions.push(ShellAction::SaveWorkspaceDisc);
        }
        y += ctx.s(36.0);
        let mut vd = state.disc_config.valley_depth as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Valley depth", &format!("{}", state.disc_config.valley_depth), &mut vd, 0.0, 100.0, "disc_vd") {
            state.disc_config.valley_depth = vd.round() as i32;
            state.disc_config.clamp();
            state.actions.push(ShellAction::SaveWorkspaceDisc);
        }
        y += ctx.s(36.0);
        let mut pk = state.disc_config.peek_offset as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Peek offset", &format!("{} px", state.disc_config.peek_offset), &mut pk, 6.0, 48.0, "disc_pk") {
            state.disc_config.peek_offset = pk.round() as i32;
            state.disc_config.clamp();
            state.actions.push(ShellAction::SaveWorkspaceDisc);
        }
        y += ctx.s(38.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Expressive gear silhouette", state.disc_config.expressive) {
            state.disc_config.expressive = !state.disc_config.expressive;
            state.actions.push(ShellAction::SaveWorkspaceDisc);
        }
        y + ctx.s(30.0)
    }

    fn controls_gaps(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Margins, Frame & Dock");
        let mut fi = state.bar_settings.float_inset as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(36.0)), "Floating bar inset", &format!("{} px", state.bar_settings.float_inset), &mut fi, 4.0, 120.0, "gap_fi") {
            state.bar_settings.float_inset = fi.round() as i32;
            state.bar_settings.clamp();
            state.actions.push(ShellAction::SaveBarSettings);
        }
        y += ctx.s(40.0);
        let mut fw = state.bar_settings.frame_width as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(36.0)), "Screen frame width", &format!("{} px", state.bar_settings.frame_width), &mut fw, 2.0, 42.0, "gap_fw") {
            state.bar_settings.frame_width = fw.round() as i32;
            state.bar_settings.clamp();
            state.actions.push(ShellAction::SaveBarSettings);
        }
        y += ctx.s(42.0);
        for (lbl, idx) in [
            ("Bottom App Dock", 0usize),
            ("Dock auto-hide", 1usize),
            ("Dock mini media player", 2usize),
            ("App Launcher grid view", 3usize),
        ] {
            let cur = match idx {
                0 => state.settings.dock,
                1 => state.settings.dock_auto_hide,
                2 => state.settings.dock_music_player,
                _ => state.settings.app_grid,
            };
            if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), lbl, cur) {
                match idx {
                    0 => state.settings.dock = !cur,
                    1 => state.settings.dock_auto_hide = !cur,
                    2 => state.settings.dock_music_player = !cur,
                    _ => state.settings.app_grid = !cur,
                }
                state.actions.push(ShellAction::SaveAllConfigs);
            }
            y += ctx.s(30.0);
        }
        y
    }

    fn controls_glass(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Glass & Audio Spectrum");
        let mut tr = state.bar_settings.transparency;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(36.0)), "Bar transparency", &format!("{:.0}%", state.bar_settings.transparency * 100.0), &mut tr, 0.0, 0.9, "glass_tr") {
            state.bar_settings.transparency = tr;
            state.bar_settings.clamp();
            state.actions.push(ShellAction::SaveBarSettings);
        }
        y += ctx.s(40.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Bar crisp outline", state.bar_settings.outline) {
            state.bar_settings.outline = !state.bar_settings.outline;
            state.actions.push(ShellAction::SaveBarSettings);
        }
        y += ctx.s(32.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Desktop Cava visualizer", state.cava_config.enabled) {
            state.cava_config.enabled = !state.cava_config.enabled;
            let _ = save_json(&state.paths.config_dir.join("cavawidget.json"), &state.cava_config);
        }
        y += ctx.s(32.0);
        let hw = (r.w - 6.0) * 0.5;
        for (i, (st, lbl)) in [(0, "Bars"), (1, "Area Curve")].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (hw + 6.0), y, hw, ctx.s(24.0)), lbl, state.cava_config.style == *st) {
                state.cava_config.style = *st;
                let _ = save_json(&state.paths.config_dir.join("cavawidget.json"), &state.cava_config);
            }
        }
        y += ctx.s(30.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Bezier baseline warp", state.cava_config.bezier_enabled) {
            state.cava_config.bezier_enabled = !state.cava_config.bezier_enabled;
            let _ = save_json(&state.paths.config_dir.join("cavawidget.json"), &state.cava_config);
        }
        y + ctx.s(32.0)
    }

    fn controls_theme(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Active Desktop Theme");
        let cur = state.active_theme_id();
        let def = theme_for(cur);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{} — {}", def.name, def.tagline),
            Rect::new(r.x, y, r.w, ctx.s(22.0)),
            bs.display,
            ctx.s(14.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            bs.resolved_accent(&state.colors),
        );
        y += ctx.s(24.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            def.description,
            Rect::new(r.x, y, r.w, ctx.s(54.0)),
            bs.body,
            ctx.s(11.5),
            FontWeight::Regular,
            false,
            TextAlign::TopLeft,
            TextWrap::Wrap,
            bs.resolved_ink_soft(&state.colors),
        );
        y += ctx.s(58.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Sync lock screen to desktop theme", state.desktop_theme.match_lock) {
            state.desktop_theme.match_lock = !state.desktop_theme.match_lock;
            let _ = save_json(&state.paths.config_dir.join("desktoptheme.json"), &state.desktop_theme);
        }
        y += ctx.s(32.0);
        y = book_section(ctx, bs, state, r.x, y, r.w, "Screen Post-Processing Grade");
        let sw = (r.w - 12.0) / 3.0;
        for (i, eff) in ["off", "subtle", "strong"].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (sw + 6.0), y, sw, ctx.s(24.0)), eff, state.desktop_theme.screen_effect == *eff) {
                state.desktop_theme.screen_effect = (*eff).into();
                let _ = save_json(&state.paths.config_dir.join("desktoptheme.json"), &state.desktop_theme);
            }
        }
        y + ctx.s(32.0)
    }

    fn controls_palette(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Theme Polarity & Contrast");
        let mut regen = false;
        let hw = (r.w - 6.0) * 0.5;
        for (i, (m, lbl)) in [(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (hw + 6.0), y, hw, ctx.s(26.0)), lbl, state.scheme.mode == *m) {
                state.scheme.mode = *m;
                regen = true;
            }
        }
        y += ctx.s(32.0);
        let mut ct = state.scheme.contrast;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Contrast", &format!("{:.1}", state.scheme.contrast), &mut ct, -1.0, 1.0, "pal_contrast") {
            state.scheme.contrast = ct;
            state.scheme.clamp();
            regen = true;
        }
        y += ctx.s(40.0);
        y = book_section(ctx, bs, state, r.x, y, r.w, "Matugen Scheme Algorithm");
        let cw = (r.w - 6.0) * 0.5;
        for (i, kind) in SchemeKind::ALL.iter().enumerate() {
            let kr = Rect::new(r.x + (i % 2) as f32 * (cw + 6.0), y + (i / 2) as f32 * ctx.s(26.0), cw, ctx.s(22.0));
            if book_chip(ctx, bs, state, kr, kind.label(), state.scheme.scheme == *kind) {
                state.scheme.scheme = *kind;
                regen = true;
            }
        }
        if regen {
            let seed = Rgba::from_hex_or(&state.colors.source_color, state.colors.role("primary"));
            state.colors = generate_scheme(seed, state.scheme.scheme, state.scheme.mode, state.scheme.contrast);
            let _ = save_json(&state.paths.config_dir.join("palette.json"), &state.scheme);
            let _ = save_json(&state.paths.colors_file(), &state.colors);
        }
        y + 5.0 * ctx.s(26.0) + ctx.s(8.0)
    }

    fn controls_desktop(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Desktop Canvas Widgets");
        for id in ["clock", "music", "sysmon", "quote", "lyrics"] {
            let on = state.desktop_widgets.on.get(id).copied().unwrap_or(true);
            if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), &format!("Show {id} widget"), on) {
                state.desktop_widgets.on.insert(id.into(), !on);
                state.actions.push(ShellAction::SaveDesktopWidgets);
            }
            y += ctx.s(29.0);
        }
        if book_chip(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Reset Widget Positions to Default", false) {
            state.desktop_widgets.positions = qs_core::config::DesktopWidgetsConfig::default().positions;
            state.actions.push(ShellAction::SaveDesktopWidgets);
        }
        y += ctx.s(36.0);
        y = book_section(ctx, bs, state, r.x, y, r.w, "Display Night Light");
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Night Light warm tint", state.night_light_cfg.enabled) {
            state.actions.push(ShellAction::ToggleNightLight);
        }
        y += ctx.s(30.0);
        let mut temp = state.night_light_cfg.temperature as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Colour temperature", &format!("{} K", state.night_light_cfg.temperature), &mut temp, 2500.0, 6500.0, "nl_temp") {
            state.actions.push(ShellAction::SetNightLightTemp(temp.round() as u32));
        }
        y + ctx.s(38.0)
    }

    fn controls_notices(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Notifications & Screen Capture");
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Do Not Disturb (silence toasts)", state.notifications_cfg.dnd) {
            state.notifications_cfg.dnd = !state.notifications_cfg.dnd;
            let _ = save_json(&state.paths.config_dir.join("notifications.json"), &state.notifications_cfg);
        }
        y += ctx.s(32.0);
        let mut sec = state.notifications_cfg.toast_seconds as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(36.0)), "Toast duration", &format!("{} s", state.notifications_cfg.toast_seconds), &mut sec, 2.0, 30.0, "toast_sec") {
            state.notifications_cfg.toast_seconds = sec.round() as i32;
            let _ = save_json(&state.paths.config_dir.join("notifications.json"), &state.notifications_cfg);
        }
        y += ctx.s(42.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Include system audio in recordings", state.screen_record_cfg.sound) {
            state.screen_record_cfg.sound = !state.screen_record_cfg.sound;
            let _ = save_json(&state.paths.config_dir.join("screenrecord.json"), &state.screen_record_cfg);
        }
        y += ctx.s(34.0);
        if book_chip(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(28.0)), "Send Preview Notification Toast", false) {
            state.actions.push(ShellAction::Notify {
                title: bs.title.into(),
                body: "Desktop handbook test notification.".into(),
                critical: false,
            });
        }
        y + ctx.s(36.0)
    }

    fn controls_pet(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Companion Settings");
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Show pet on bar", state.pet.shown) {
            state.pet.shown = !state.pet.shown;
            state.actions.push(ShellAction::SavePet);
        }
        y += ctx.s(30.0);
        let name_rect = Rect::new(r.x, y, r.w, ctx.s(28.0));
        if draw_text_field(ctx, name_rect, &mut self.pet_name_input, "cust_pet_name")
            || self.pet_name_input.text != self.pet_name_synced
        {
            if !self.pet_name_input.text.trim().is_empty() {
                state.pet.name = self.pet_name_input.text.clone();
                self.pet_name_synced = state.pet.name.clone();
                state.actions.push(ShellAction::SavePet);
            }
        }
        y += ctx.s(34.0);
        let sw = (r.w - 12.0) / 3.0;
        for (i, (sp, lbl)) in [
            (PetSpecies::Cat, "Cat"),
            (PetSpecies::Fox, "Fox"),
            (PetSpecies::Bunny, "Bunny"),
        ]
        .iter()
        .enumerate()
        {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (sw + 6.0), y, sw, ctx.s(24.0)), lbl, state.pet.species == *sp) {
                state.pet.species = *sp;
                state.actions.push(ShellAction::SavePet);
            }
        }
        y += ctx.s(30.0);
        let fw = (r.w - 18.0) / 4.0;
        for (i, fur) in ["natural", "cream", "midnight", "ginger"].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (fw + 6.0), y, fw, ctx.s(22.0)), fur, state.pet.fur == *fur) {
                state.pet.fur = (*fur).into();
                state.actions.push(ShellAction::SavePet);
            }
        }
        y += ctx.s(30.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Sleep at night (23:00–06:00)", state.pet.sleep_at_night) {
            state.pet.sleep_at_night = !state.pet.sleep_at_night;
            state.actions.push(ShellAction::SavePet);
        }
        y += ctx.s(30.0);
        let mut ch = state.pet.chatty as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Chattiness", &format!("{}", state.pet.chatty), &mut ch, 0.0, 2.0, "pet_chat") {
            state.pet.chatty = ch.round() as u8;
            state.actions.push(ShellAction::SavePet);
        }
        y + ctx.s(38.0)
    }

    fn controls_edgeline(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Edge Line Drawer");
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Enable Edge Line handle", state.edge_line.enabled) {
            state.edge_line.enabled = !state.edge_line.enabled;
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        y += ctx.s(30.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Minimal mode (hide bar)", state.edge_line.minimal) {
            state.edge_line.minimal = !state.edge_line.minimal;
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        y += ctx.s(30.0);
        let bw = (r.w - 18.0) / 4.0;
        for (i, (edge, lbl)) in [
            (ScreenEdge::Top, "Top"),
            (ScreenEdge::Bottom, "Bottom"),
            (ScreenEdge::Left, "Left"),
            (ScreenEdge::Right, "Right"),
        ]
        .iter()
        .enumerate()
        {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (bw + 6.0), y, bw, ctx.s(24.0)), lbl, state.edge_line.edge == *edge) {
                state.edge_line.edge = *edge;
                state.actions.push(ShellAction::SaveEdgeLine);
            }
        }
        y += ctx.s(32.0);
        let mut pos = state.edge_line.pos;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Handle position", &format!("{:.0}%", state.edge_line.pos * 100.0), &mut pos, 0.1, 0.9, "edge_pos") {
            state.edge_line.pos = pos;
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        y += ctx.s(36.0);
        let mut len = state.edge_line.length as f32;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Handle length", &format!("{} px", state.edge_line.length), &mut len, 48.0, 260.0, "edge_len") {
            state.edge_line.length = len.round() as i32;
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        y += ctx.s(36.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Peek on hover", state.edge_line.peek) {
            state.edge_line.peek = !state.edge_line.peek;
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        y + ctx.s(30.0)
    }

    fn controls_edge_tabs(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Active Edge Tab Panels");
        let idx = state.edge_line.active_tab.min(state.edge_line.tabs.len().saturating_sub(1));
        state.edge_line.active_tab = idx;
        let all_panels = [
            "workspaces", "calendar", "notifications", "wifi", "bluetooth", "dns", "vpn",
            "media", "sound", "system", "tray", "commands", "notes",
        ];
        if idx < state.edge_line.tabs.len() {
            let mut panels = state.edge_line.tabs[idx].panels.clone();
            let cols = 3usize;
            let pw = (r.w - 12.0) / cols as f32;
            let mut changed = false;
            for (i, pid) in all_panels.iter().enumerate() {
                let pr = Rect::new(r.x + (i % cols) as f32 * (pw + 6.0), y + (i / cols) as f32 * ctx.s(26.0), pw, ctx.s(22.0));
                let has = panels.iter().any(|p| p == pid);
                if book_chip(ctx, bs, state, pr, pid, has) {
                    if has {
                        panels.retain(|p| p != pid);
                    } else {
                        panels.push((*pid).into());
                    }
                    changed = true;
                }
            }
            if changed {
                state.edge_line.tabs[idx].panels = panels;
                state.actions.push(ShellAction::SaveEdgeLine);
            }
            y += ((all_panels.len() + cols - 1) / cols) as f32 * ctx.s(26.0) + ctx.s(10.0);
        }
        let hw = (r.w - 6.0) * 0.5;
        if book_chip(ctx, bs, state, Rect::new(r.x, y, hw, ctx.s(26.0)), "+ Add Tab", false) {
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
        if state.edge_line.tabs.len() > 1
            && book_chip(ctx, bs, state, Rect::new(r.x + hw + 6.0, y, hw, ctx.s(26.0)), "- Remove Tab", false)
        {
            state.edge_line.tabs.remove(idx);
            state.edge_line.active_tab = idx.min(state.edge_line.tabs.len() - 1);
            state.actions.push(ShellAction::SaveEdgeLine);
        }
        y + ctx.s(34.0)
    }

    fn controls_panorama(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        bs: &BookStyleDef,
        r: Rect,
        mut y: f32,
    ) -> f32 {
        y = book_section(ctx, bs, state, r.x, y, r.w, "Panorama & Overview Mode");
        let sw = (r.w - 12.0) / 3.0;
        for (i, m) in ["panorama", "windows", "off"].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (sw + 6.0), y, sw, ctx.s(24.0)), m, state.panorama_cfg.switching == *m) {
                state.panorama_cfg.switching = (*m).into();
                let _ = save_json(&state.paths.config_dir.join("panorama.json"), &state.panorama_cfg);
            }
        }
        y += ctx.s(30.0);
        let hw = (r.w - 6.0) * 0.5;
        for (i, (v, lbl)) in [("panorama", "Cylinder"), ("grid", "Grid Expose")].iter().enumerate() {
            if book_chip(ctx, bs, state, Rect::new(r.x + i as f32 * (hw + 6.0), y, hw, ctx.s(24.0)), lbl, state.panorama_cfg.view == *v) {
                state.panorama_cfg.view = (*v).into();
                let _ = save_json(&state.paths.config_dir.join("panorama.json"), &state.panorama_cfg);
            }
        }
        y += ctx.s(32.0);
        let mut curve = state.panorama_cfg.curve;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Cylinder curvature", &format!("{:.2}", state.panorama_cfg.curve), &mut curve, 0.0, 2.0, "pano_curve") {
            state.panorama_cfg.curve = curve;
            let _ = save_json(&state.paths.config_dir.join("panorama.json"), &state.panorama_cfg);
        }
        y += ctx.s(36.0);
        let mut depth = state.panorama_cfg.depth;
        if book_slider_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(34.0)), "Depth perspective", &format!("{:.2}", state.panorama_cfg.depth), &mut depth, 0.0, 1.0, "pano_depth") {
            state.panorama_cfg.depth = depth;
            let _ = save_json(&state.paths.config_dir.join("panorama.json"), &state.panorama_cfg);
        }
        y += ctx.s(38.0);
        if book_toggle_row(ctx, bs, state, Rect::new(r.x, y, r.w, ctx.s(26.0)), "Animate workspace transitions", state.panorama_cfg.transitions) {
            state.panorama_cfg.transitions = !state.panorama_cfg.transitions;
            let _ = save_json(&state.paths.config_dir.join("panorama.json"), &state.panorama_cfg);
        }
        y + ctx.s(32.0)
    }
}

// ── Book-styled Local Helper Widgets ─────────────────────────────────────────

fn draw_book_rule(
    ctx: &UiCtx<'_>,
    bs: &BookStyleDef,
    state: &ShellState,
    origin: Point,
    width: f32,
) {
    let col = match bs.rule {
        BookRule::None => return,
        BookRule::Gold => bs.resolved_gold(&state.colors),
        _ => bs.resolved_line(&state.colors),
    };
    let end = Point::new(origin.x + width, origin.y);
    match bs.rule {
        BookRule::Double => {
            ctx.draw.draw_line(origin, end, col, 1.0);
            ctx.draw.draw_line(Point::new(origin.x, origin.y + 3.0), Point::new(end.x, end.y + 3.0), col, 0.8);
        }
        BookRule::Thick => ctx.draw.draw_line(origin, end, col, 2.2),
        BookRule::Dashed => {
            let mut x = origin.x;
            while x < end.x {
                ctx.draw.draw_line(Point::new(x, origin.y), Point::new((x + 6.0).min(end.x), origin.y), col, 1.0);
                x += 10.0;
            }
        }
        _ => ctx.draw.draw_line(origin, end, col, 1.0),
    }
}

fn book_section(
    ctx: &mut UiCtx<'_>,
    bs: &BookStyleDef,
    state: &ShellState,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
) -> f32 {
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        title,
        Rect::new(x, y, w, ctx.s(18.0)),
        bs.ui,
        ctx.s(11.5),
        FontWeight::Bold,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        bs.resolved_accent(&state.colors),
    );
    y + ctx.s(20.0)
}

fn book_chip(
    ctx: &mut UiCtx<'_>,
    bs: &BookStyleDef,
    state: &ShellState,
    rect: Rect,
    label: &str,
    active: bool,
) -> bool {
    let hovered = ctx.input.hovered(rect);
    let clicked = ctx.input.clicked(rect);
    let accent = bs.resolved_accent(&state.colors);
    let ink = bs.resolved_ink(&state.colors);
    let bg = if active {
        accent
    } else if hovered {
        bs.resolved_well_hover(&state.colors)
    } else {
        bs.resolved_well(&state.colors)
    };
    let fg = if active { bs.resolved_on_accent(&state.colors) } else { ink };
    let r = (bs.radius as f32).min(rect.h * 0.45);
    ctx.draw.fill_rounded_rect(rect, r, r, bg);
    if !active || bs.mark == BookMark::Box {
        ctx.draw.stroke_rounded_rect(rect, r, r, if active { accent } else { bs.resolved_line(&state.colors) }, 1.0);
    }
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        label,
        rect.inset(4.0, 1.0),
        bs.ui,
        ctx.s(11.0),
        if active { FontWeight::Bold } else { FontWeight::Medium },
        false,
        TextAlign::Center,
        TextWrap::Wrap,
        fg,
    );
    clicked
}

fn book_toggle_row(
    ctx: &mut UiCtx<'_>,
    bs: &BookStyleDef,
    state: &ShellState,
    rect: Rect,
    label: &str,
    on: bool,
) -> bool {
    let clicked = ctx.input.clicked(rect);
    let accent = bs.resolved_accent(&state.colors);
    let ink = bs.resolved_ink(&state.colors);
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        label,
        Rect::new(rect.x, rect.y, (rect.w - ctx.s(42.0)).max(20.0), rect.h),
        bs.body,
        ctx.s(12.0),
        FontWeight::Regular,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        ink,
    );
    let sw = Rect::new(rect.right() - ctx.s(36.0), rect.y + (rect.h - ctx.s(18.0)) * 0.5, ctx.s(34.0), ctx.s(18.0));
    ctx.draw.fill_rounded_rect(sw, 9.0, 9.0, if on { accent } else { bs.resolved_well(&state.colors) });
    ctx.draw.stroke_rounded_rect(sw, 9.0, 9.0, bs.resolved_line(&state.colors), 1.0);
    let kx = if on { sw.right() - ctx.s(9.0) } else { sw.x + ctx.s(9.0) };
    ctx.draw.draw_circle(Point::new(kx, sw.center().y), ctx.s(6.5), if on { bs.resolved_on_accent(&state.colors) } else { ink.with_alpha(0.65) });
    clicked
}

#[allow(clippy::too_many_arguments)]
fn book_slider_row(
    ctx: &mut UiCtx<'_>,
    bs: &BookStyleDef,
    state: &ShellState,
    rect: Rect,
    label: &str,
    readout: &str,
    val: &mut f32,
    min: f32,
    max: f32,
    drag_id: &str,
) -> bool {
    let ink = bs.resolved_ink(&state.colors);
    let accent = bs.resolved_accent(&state.colors);
    let hdr = Rect::new(rect.x, rect.y, rect.w, ctx.s(16.0));
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        label,
        hdr,
        bs.body,
        ctx.s(11.5),
        FontWeight::Regular,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        ink,
    );
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        readout,
        hdr,
        bs.ui,
        ctx.s(10.5),
        FontWeight::SemiBold,
        false,
        TextAlign::CenterRight,
        TextWrap::NoWrap,
        accent,
    );
    let track_r = Rect::new(rect.x, hdr.bottom() + ctx.s(2.0), rect.w, (rect.h - ctx.s(18.0)).max(12.0));
    let mut changed = false;
    if ctx.input.clicked(track_r) {
        *ctx.active_drag = Some(drag_id.to_string());
    }
    if ctx.active_drag.as_deref() == Some(drag_id) {
        if ctx.input.left_down {
            let frac = ((ctx.input.mouse_x - track_r.x) / track_r.w.max(1.0)).clamp(0.0, 1.0);
            let next = min + (max - min) * frac;
            if (next - *val).abs() > 1e-4 {
                *val = next;
                changed = true;
            }
        } else {
            *ctx.active_drag = None;
        }
    }
    let frac = ((*val - min) / (max - min).max(1e-5)).clamp(0.0, 1.0);
    let bar = Rect::new(track_r.x, track_r.center().y - 2.0, track_r.w, 4.0);
    ctx.draw.fill_rounded_rect(bar, 2.0, 2.0, bs.resolved_well(&state.colors));
    ctx.draw.fill_rounded_rect(Rect::new(bar.x, bar.y, bar.w * frac, 4.0), 2.0, 2.0, accent);
    ctx.draw.draw_circle(Point::new(bar.x + bar.w * frac, bar.center().y), ctx.s(5.5), accent);
    changed
}

pub fn hsv_to_rgba(h: f32, s: f32, v: f32) -> Rgba {
    let h = h.rem_euclid(1.0) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Rgba::rgb(r, g, b)
}

pub fn rgba_to_hsv(c: Rgba) -> (f32, f32, f32) {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let d = max - min;
    let v = max;
    let s = if max <= 1e-5 { 0.0 } else { d / max };
    let h = if d <= 1e-5 {
        0.0
    } else if (max - c.r).abs() <= 1e-5 {
        ((c.g - c.b) / d).rem_euclid(6.0) / 6.0
    } else if (max - c.g).abs() <= 1e-5 {
        ((c.b - c.r) / d + 2.0) / 6.0
    } else {
        ((c.r - c.g) / d + 4.0) / 6.0
    };
    (h.rem_euclid(1.0), s.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn customizer_has_all_17_spreads_and_10_chapters() {
        assert_eq!(CUSTOMIZER_CHAPTERS.len(), 10);
        assert_eq!(CUSTOMIZER_SPREADS.len(), 17);
        let expected = [
            "contents", "opening", "bar", "barColour", "barWidths", "disc", "discForm", "gaps",
            "glass", "theme", "palette", "desktop", "notices", "pet", "edgeline", "edgeTabs",
            "panorama",
        ];
        for (i, id) in expected.iter().enumerate() {
            assert_eq!(CUSTOMIZER_SPREADS[i].id, *id);
        }
    }

    #[test]
    fn page_turn_and_hsv_roundtrip() {
        let mut view = CustomizerView::new();
        assert_eq!(view.current_spread_id(), "contents");
        view.go_to_spread("barColour");
        assert_eq!(view.current_spread_id(), "barColour");
        assert!(view.is_animating());
        for _ in 0..80 {
            view.step_animations(1.0 / 60.0);
        }
        assert!(!view.is_animating());

        let rgb = hsv_to_rgba(0.6, 0.75, 0.9);
        let (h, s, v) = rgba_to_hsv(rgb);
        assert!((h - 0.6).abs() < 1e-3);
        assert!((s - 0.75).abs() < 1e-3);
        assert!((v - 0.9).abs() < 1e-3);
        assert_eq!(std::mem::size_of::<BookPaperUniforms>() % 16, 0);
        assert_eq!(std::mem::size_of::<PageTurnUniforms>() % 16, 0);
    }
}
