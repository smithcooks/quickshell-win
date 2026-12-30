// SPDX-License-Identifier: GPL-3.0-or-later
//! 3-mode application launcher (`Dial` / `Trie` / `Catalogue`) with 18 themed dial faces,
//! 4 trie branch styles, `!cmd` shell execution, live `=expr` calculator evaluation,
//! Windows shell icon caching, and persistent app pinning.
//!
//! Ported from `modules/launcher/Launcher*.qml` & `*Face.qml` (`dhrruvsharma/shell`).

use crate::kit::{
    draw_button, draw_text_field, theme_chrome, AxisClipGuard, ScrollState, TextInputState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::{ease_out_cubic, Spring};
use qs_core::app_registry::{dewey_call_number, AppEntry};
use qs_core::app_trie::{TrieRowKind, TrieViewRow};
use qs_core::color::Rgba;
use qs_core::config::save_json;
use qs_render::{DrawCtx, FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_themes::lore::{Heraldry, Sky, Xian};
use qs_themes::{ThemeId, WidgetWordKey, WidgetWords};
use std::collections::HashSet;
use std::f32::consts::{PI, TAU};
use std::path::Path;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
use windows_core::PCWSTR;

const SEARCH_FOCUS_ID: &str = "launcher-search";

// ── Public Enums ─────────────────────────────────────────────────────────────

/// The 18 themed rotary dial faces matching `DialFace.qml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialFace {
    Plain,
    Hud,
    Reel,
    Orrery,
    Garden,
    Luopan,
    Neon,
    Enso,
    Sunburst,
    Rose,
    Phone,
    Valve,
    Astrolabe,
    Sonar,
    Konark,
    Shield,
    Tsuba,
    Circle,
}

impl DialFace {
    pub const ALL: [Self; 18] = [
        Self::Plain,
        Self::Hud,
        Self::Reel,
        Self::Orrery,
        Self::Garden,
        Self::Luopan,
        Self::Neon,
        Self::Enso,
        Self::Sunburst,
        Self::Rose,
        Self::Phone,
        Self::Valve,
        Self::Astrolabe,
        Self::Sonar,
        Self::Konark,
        Self::Shield,
        Self::Tsuba,
        Self::Circle,
    ];

    pub const fn for_theme(theme: ThemeId) -> Self {
        match theme {
            ThemeId::Plain => Self::Plain,
            ThemeId::Hud => Self::Hud,
            ThemeId::Terminal => Self::Reel,
            ThemeId::Cosmos => Self::Orrery,
            ThemeId::Zen => Self::Garden,
            ThemeId::Xianxia => Self::Luopan,
            ThemeId::Cyberpunk => Self::Neon,
            ThemeId::Wabisabi => Self::Enso,
            ThemeId::ArtDeco => Self::Sunburst,
            ThemeId::Gothic => Self::Rose,
            ThemeId::Newspaper => Self::Phone,
            ThemeId::Wasteland => Self::Valve,
            ThemeId::Observatory => Self::Astrolabe,
            ThemeId::Abyss => Self::Sonar,
            ThemeId::Devaloka => Self::Konark,
            ThemeId::Siege => Self::Shield,
            ThemeId::Sekiro => Self::Tsuba,
            ThemeId::Grimoire => Self::Circle,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Plain => "Standard Dial",
            Self::Hud => "HUD Reticle",
            Self::Reel => "Tape Reel",
            Self::Orrery => "Solar Orrery",
            Self::Garden => "Zen Garden",
            Self::Luopan => "Geomancer Luopan",
            Self::Neon => "Neon Ring",
            Self::Enso => "Sumi Enso",
            Self::Sunburst => "Deco Sunburst",
            Self::Rose => "Rose Window",
            Self::Phone => "Rotary Dial",
            Self::Valve => "Vault Valve",
            Self::Astrolabe => "Astrolabe",
            Self::Sonar => "Abyss Sonar",
            Self::Konark => "Konark Wheel",
            Self::Shield => "War Shield",
            Self::Tsuba => "Iron Tsuba",
            Self::Circle => "Summoning Circle",
        }
    }
}

/// Launcher presentation mode (`Ctrl+Tab` or header switch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LauncherStyle {
    Dial,
    #[default]
    Trie,
    Catalogue,
}

impl LauncherStyle {
    pub const ALL: [Self; 3] = [Self::Dial, Self::Trie, Self::Catalogue];

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "dial" => Self::Dial,
            "catalogue" | "catalog" => Self::Catalogue,
            _ => Self::Trie,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dial => "dial",
            Self::Trie => "trie",
            Self::Catalogue => "catalogue",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dial => "Dial",
            Self::Trie => "Trie",
            Self::Catalogue => "Catalogue",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Dial => "schedule",
            Self::Trie => "public",
            Self::Catalogue => "dashboard",
        }
    }

    pub const fn cycle(self) -> Self {
        match self {
            Self::Dial => Self::Trie,
            Self::Trie => Self::Catalogue,
            Self::Catalogue => Self::Dial,
        }
    }
}

/// Visual geometry style for branches & knots in `Trie` mode (`LauncherTrie.qml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TrieBranchStyle {
    #[default]
    Organic,
    Circuit,
    Chart,
    Constellation,
}

impl TrieBranchStyle {
    pub const fn for_theme(theme: ThemeId) -> Self {
        match theme {
            ThemeId::Hud | ThemeId::Terminal | ThemeId::Cyberpunk | ThemeId::ArtDeco => {
                Self::Circuit
            }
            ThemeId::Gothic | ThemeId::Newspaper | ThemeId::Wasteland | ThemeId::Siege => {
                Self::Chart
            }
            ThemeId::Cosmos | ThemeId::Observatory | ThemeId::Abyss => Self::Constellation,
            ThemeId::Plain
            | ThemeId::Zen
            | ThemeId::Xianxia
            | ThemeId::Wabisabi
            | ThemeId::Devaloka
            | ThemeId::Sekiro
            | ThemeId::Grimoire => Self::Organic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CatalogueCategory {
    All,
    Pinned,
    Utilities,
    Dev,
    Media,
    Games,
    System,
}

impl CatalogueCategory {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Pinned,
        Self::Utilities,
        Self::Dev,
        Self::Media,
        Self::Games,
        Self::System,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Pinned => "Pinned",
            Self::Utilities => "Utilities",
            Self::Dev => "Dev",
            Self::Media => "Media",
            Self::Games => "Games",
            Self::System => "System",
        }
    }

    fn matches(self, app: &AppEntry, pinned: &[String]) -> bool {
        match self {
            Self::All => true,
            Self::Pinned => pinned.iter().any(|id| id == &app.id),
            Self::Utilities => has_any_cat(app, &["utility", "utilities", "office", "accessory", "tools"]),
            Self::Dev => {
                app.terminal
                    || has_any_cat(app, &["development", "ide", "programming", "code", "editor", "terminal"])
            }
            Self::Media => has_any_cat(app, &["audio", "video", "multimedia", "music", "graphics", "photo"]),
            Self::Games => has_any_cat(app, &["game", "games", "steam"]),
            Self::System => has_any_cat(app, &["system", "settings", "admin", "network", "monitor"]),
        }
    }
}

fn has_any_cat(app: &AppEntry, needles: &[&str]) -> bool {
    let hay = format!(
        "{} {} {}",
        app.categories.join(" "),
        app.generic_name,
        app.keywords.join(" ")
    )
    .to_ascii_lowercase();
    needles.iter().any(|n| hay.contains(n))
}

// ── Prefix Command & Live Calculator ─────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum SpecialQuery {
    Command { cmd: String, hold_terminal: bool },
    Math { expr: String, formatted: String },
}

fn parse_special_query(raw: &str, shift_held: bool) -> Option<SpecialQuery> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('!') {
        let (hold, cmd) = if let Some(inner) = rest.strip_prefix('!') {
            (true, inner.trim())
        } else {
            (shift_held, rest.trim())
        };
        return Some(SpecialQuery::Command {
            cmd: cmd.to_string(),
            hold_terminal: hold,
        });
    }
    if let Some(rest) = trimmed.strip_prefix('=') {
        let expr = rest.trim();
        if let Some(val) = evaluate_math(expr) {
            return Some(SpecialQuery::Math {
                expr: expr.to_string(),
                formatted: format_math_result(val),
            });
        }
        return None;
    }
    // Also recognize bare arithmetic expressions containing an operator or parens
    let has_op = trimmed
        .chars()
        .any(|c| matches!(c, '+' | '*' | '/' | '%' | '^' | '('))
        || (trimmed.len() > 2 && trimmed[1..].contains('-'));
    if has_op {
        if let Some(val) = evaluate_math(trimmed) {
            return Some(SpecialQuery::Math {
                expr: trimmed.to_string(),
                formatted: format_math_result(val),
            });
        }
    }
    None
}

/// Evaluates an arithmetic expression (`+ - * / % ^`, parentheses, `pi`, `e`, `sqrt`, `sin`, `cos`, etc.).
pub fn evaluate_math(expr: &str) -> Option<f64> {
    let tokens = tokenize_math(expr)?;
    if tokens.is_empty() {
        return None;
    }
    let mut parser = MathParser {
        tokens: &tokens,
        pos: 0,
    };
    let val = parser.parse_expr()?;
    if parser.pos != tokens.len() || !val.is_finite() {
        return None;
    }
    Some(val)
}

pub fn format_math_result(val: f64) -> String {
    if val.abs() < 1e-12 {
        return "0".to_string();
    }
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        return format!("{}", val.round() as i64);
    }
    let s = format!("{val:.8}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Debug, Clone, PartialEq)]
enum MathTok {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
    Comma,
}

fn tokenize_math(input: &str) -> Option<Vec<MathTok>> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            let mut dots = if ch == '.' { 1 } else { 0 };
            i += 1;
            while i < bytes.len() {
                let c = bytes[i] as char;
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && dots == 0 {
                    dots += 1;
                    i += 1;
                } else if (c == 'e' || c == 'E') && i + 1 < bytes.len() {
                    i += 1;
                    if bytes[i] == b'+' || bytes[i] == b'-' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            let num = input[start..i].parse::<f64>().ok()?;
            out.push(MathTok::Num(num));
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            i += 1;
            while i < bytes.len() && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push(MathTok::Ident(input[start..i].to_ascii_lowercase()));
            continue;
        }
        match ch {
            '+' | '-' | '*' | '/' | '%' | '^' => {
                out.push(MathTok::Op(ch));
                i += 1;
            }
            '(' => {
                out.push(MathTok::LParen);
                i += 1;
            }
            ')' => {
                out.push(MathTok::RParen);
                i += 1;
            }
            ',' => {
                out.push(MathTok::Comma);
                i += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}

struct MathParser<'a> {
    tokens: &'a [MathTok],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn peek(&self) -> Option<&MathTok> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&MathTok> {
        let t = self.tokens.get(self.pos);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(MathTok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.next();
            let rhs = self.parse_term()?;
            lhs = if op == '+' { lhs + rhs } else { lhs - rhs };
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(MathTok::Op(op @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.next();
            let rhs = self.parse_power()?;
            lhs = match op {
                '*' => lhs * rhs,
                '/' => {
                    if rhs.abs() < 1e-15 {
                        return None;
                    }
                    lhs / rhs
                }
                '%' => {
                    if rhs.abs() < 1e-15 {
                        return None;
                    }
                    lhs % rhs
                }
                _ => unreachable!(),
            };
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if let Some(MathTok::Op('^')) = self.peek() {
            self.next();
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek().cloned() {
            Some(MathTok::Op('-')) => {
                self.next();
                Some(-self.parse_unary()?)
            }
            Some(MathTok::Op('+')) => {
                self.next();
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.next()?.clone() {
            MathTok::Num(n) => Some(n),
            MathTok::LParen => {
                let v = self.parse_expr()?;
                match self.next() {
                    Some(MathTok::RParen) => Some(v),
                    _ => None,
                }
            }
            MathTok::Ident(name) => {
                if matches!(self.peek(), Some(MathTok::LParen)) {
                    self.next();
                    let mut args = vec![self.parse_expr()?];
                    while matches!(self.peek(), Some(MathTok::Comma)) {
                        self.next();
                        args.push(self.parse_expr()?);
                    }
                    if !matches!(self.next(), Some(MathTok::RParen)) {
                        return None;
                    }
                    eval_math_fn(&name, &args)
                } else {
                    match name.as_str() {
                        "pi" => Some(std::f64::consts::PI),
                        "tau" => Some(std::f64::consts::TAU),
                        "e" => Some(std::f64::consts::E),
                        _ => None,
                    }
                }
            }
            _ => None,
        }
    }
}

fn eval_math_fn(name: &str, args: &[f64]) -> Option<f64> {
    match (name, args) {
        ("sqrt", [x]) if *x >= 0.0 => Some(x.sqrt()),
        ("abs", [x]) => Some(x.abs()),
        ("sin", [x]) => Some(x.sin()),
        ("cos", [x]) => Some(x.cos()),
        ("tan", [x]) => Some(x.tan()),
        ("ln", [x]) if *x > 0.0 => Some(x.ln()),
        ("log" | "log10", [x]) if *x > 0.0 => Some(x.log10()),
        ("log2", [x]) if *x > 0.0 => Some(x.log2()),
        ("floor", [x]) => Some(x.floor()),
        ("ceil", [x]) => Some(x.ceil()),
        ("round", [x]) => Some(x.round()),
        ("pow", [a, b]) => Some(a.powf(*b)),
        ("min", [a, b]) => Some(a.min(*b)),
        ("max", [a, b]) => Some(a.max(*b)),
        _ => None,
    }
}

// ── Launcher View ────────────────────────────────────────────────────────────

pub struct LauncherView {
    search: TextInputState,
    was_open: bool,
    open_anim: f32,
    dial_roll: f32,
    dial_shown: f32,
    dial_pos: Spring,
    dial_dragging: bool,
    dial_drag_start_y: f32,
    dial_drag_start_pos: f32,
    dial_action_idx: isize,
    last_query: String,

    trie_selected_idx: usize,
    trie_action_idx: isize,
    trie_scroll: f32,

    cat_selected: CatalogueCategory,
    cat_scroll: ScrollState,
    cat_selected_idx: usize,

    icon_attempted: HashSet<String>,
    icon_budget_this_frame: usize,
}

impl Default for LauncherView {
    fn default() -> Self {
        Self::new()
    }
}

impl LauncherView {
    pub fn new() -> Self {
        Self {
            search: TextInputState::with_placeholder("Search apps, =calc, !cmd..."),
            was_open: false,
            open_anim: 0.0,
            dial_roll: 0.0,
            dial_shown: 0.0,
            dial_pos: Spring::new(0.0, 260.0, 24.0),
            dial_dragging: false,
            dial_drag_start_y: 0.0,
            dial_drag_start_pos: 0.0,
            dial_action_idx: -1,
            last_query: String::new(),
            trie_selected_idx: 0,
            trie_action_idx: -1,
            trie_scroll: 0.0,
            cat_selected: CatalogueCategory::All,
            cat_scroll: ScrollState::default(),
            cat_selected_idx: 0,
            icon_attempted: HashSet::new(),
            icon_budget_this_frame: 0,
        }
    }

    pub fn is_animating(&self, state: &ShellState) -> bool {
        let open = state.is_open(PanelId::Launcher);
        let target = if open { 1.0 } else { 0.0 };
        (self.open_anim - target).abs() > 0.005
            || (open && ((self.dial_roll - 1.0).abs() > 0.005 || !self.dial_pos.is_settled()))
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let open = state.is_open(PanelId::Launcher);
        if open && !self.was_open {
            self.search.clear();
            self.last_query.clear();
            self.dial_pos.snap(0.0);
            self.dial_action_idx = -1;
            self.trie_selected_idx = 0;
            self.trie_action_idx = -1;
            self.cat_selected_idx = 0;
            self.cat_scroll.offset = 0.0;
            self.cat_scroll.target = 0.0;
            *ctx.active_focus = Some(SEARCH_FOCUS_ID.to_string());
        }
        self.was_open = open;

        let dt = ctx.input.dt.clamp(0.001, 0.05);
        let step_k = (dt * 6.5).clamp(0.01, 1.0);
        if open {
            self.open_anim = (self.open_anim + step_k).min(1.0);
            self.dial_roll = (self.dial_roll + dt * 3.4).min(1.0);
            if self.dial_roll > 0.25 {
                self.dial_shown = (self.dial_shown + dt * 4.5).min(1.0);
            }
        } else {
            self.open_anim = (self.open_anim - dt * 5.0).max(0.0);
            self.dial_roll = (self.dial_roll - dt * 4.5).max(0.0);
            self.dial_shown = (self.dial_shown - dt * 6.0).max(0.0);
        }

        if self.open_anim <= 0.001 && !open {
            return;
        }

        self.icon_budget_this_frame = 2;

        let sw = ctx.input.viewport_w.max(320.0);
        let sh = ctx.input.viewport_h.max(240.0);
        let full_screen = Rect::new(0.0, 0.0, sw, sh);

        // Darkened backdrop scrim
        let scrim_alpha = 0.64 * ease_out_cubic(self.open_anim);
        ctx.draw
            .fill_rect(full_screen, ctx.colors.role("scrim").set_alpha(scrim_alpha));

        let mut style = LauncherStyle::from_str(&state.launcher_cfg.style);
        let theme = state.active_theme_id();
        self.search.placeholder =
            WidgetWords::word(WidgetWordKey::LauncherSearch, theme).to_string();

        // Global keys when launcher is active
        let mut close_requested = false;
        if open {
            if ctx.input.ctrl && ctx.input.key_pressed(0x09) {
                style = style.cycle();
                set_launcher_style(state, style);
            } else if ctx.input.key_pressed(0x1B) {
                if !self.search.text.is_empty() {
                    self.search.clear();
                } else {
                    close_requested = true;
                }
            } else if *ctx.active_focus == Some(SEARCH_FOCUS_ID.to_string())
                || ctx.active_focus.is_none()
            {
                let mut filtered_input = ctx.input.clone();
                // Prevent navigation keys from duplicating or stalling search text
                filtered_input
                    .keys_pressed
                    .retain(|&vk| !matches!(vk, 0x09 | 0x26 | 0x28 | 0x21 | 0x22));
                if self.search.text.is_empty() {
                    filtered_input
                        .keys_pressed
                        .retain(|&vk| !matches!(vk, 0x25 | 0x27));
                }
                self.search.handle_input(&filtered_input);
            }
        }

        if self.search.text != self.last_query {
            self.last_query = self.search.text.clone();
            self.dial_pos.snap(0.0);
            self.dial_action_idx = -1;
            self.trie_selected_idx = 0;
            self.trie_action_idx = -1;
            self.cat_selected_idx = 0;
            self.cat_scroll.target = 0.0;
        }

        let special = parse_special_query(&self.search.text, ctx.input.shift);

        match style {
            LauncherStyle::Dial => {
                if self.render_dial(ctx, state, open, special.as_ref()) {
                    close_requested = true;
                }
            }
            LauncherStyle::Trie => {
                if self.render_trie(ctx, state, open, special.as_ref()) {
                    close_requested = true;
                }
            }
            LauncherStyle::Catalogue => {
                if self.render_catalogue(ctx, state, open, special.as_ref()) {
                    close_requested = true;
                }
            }
        }

        // Top-right style switcher pills (Dial / Trie / Catalogue)
        let (r_top, _, _, r_right) = state.reserve_insets();
        let pill_w = ctx.s(104.0);
        let switch_w = pill_w * 3.0 + ctx.s(12.0);
        let switch_h = ctx.s(34.0);
        let switch_rect = Rect::new(
            (sw - r_right - switch_w - ctx.s(28.0)).max(ctx.s(12.0)),
            r_top + ctx.s(20.0),
            switch_w,
            switch_h,
        );
        let switch_chrome = theme_chrome(
            theme,
            ctx.colors,
            ctx.colors
                .role("surface_container_high")
                .with_alpha(0.92 * self.open_anim),
            ctx.s(12.0),
        );
        let _ = qs_render::draw_chrome_frame(ctx.draw, switch_rect, &switch_chrome);
        for (i, candidate) in LauncherStyle::ALL.iter().enumerate() {
            let br = Rect::new(
                switch_rect.x + ctx.s(4.0) + i as f32 * (pill_w + ctx.s(2.0)),
                switch_rect.y + ctx.s(3.0),
                pill_w - ctx.s(2.0),
                switch_h - ctx.s(6.0),
            );
            if open && draw_button(ctx, br, candidate.label(), Some(candidate.icon()), *candidate == style)
            {
                set_launcher_style(state, *candidate);
            }
        }

        if close_requested && open {
            state.actions.push(ShellAction::ClosePanel(PanelId::Launcher));
        }
    }

    // ── Dial Mode ────────────────────────────────────────────────────────────

    fn render_dial(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        open: bool,
        special: Option<&SpecialQuery>,
    ) -> bool {
        let mut close_req = false;
        let theme = state.active_theme_id();
        let face = DialFace::for_theme(theme);
        let sw = ctx.input.viewport_w.max(320.0);
        let sh = ctx.input.viewport_h.max(240.0);
        let (ins_t, ins_b, ins_l, ins_r) = state.reserve_insets();
        let free_h = (sh - ins_t - ins_b).max(200.0);
        let ui_fam = ui_font(ctx);
        let disp_fam = display_font(ctx);
        let mono_fam = mono_font(ctx);

        let roll = ease_out_cubic(self.dial_roll);
        let shown = ease_out_cubic(self.dial_shown);
        let radius = (free_h * 0.44).clamp(150.0, 480.0);
        let track = radius + ctx.s(48.0);
        let step_deg = 12.0f32;
        let cx = ins_l - radius * 0.24 - (1.0 - roll) * radius * 1.35;
        let cy = ins_t + free_h * 0.5;
        let spin_deg = (1.0 - roll) * -150.0;

        // Gather filtered apps (pinned boosted lightly when query empty)
        let results: Vec<AppEntry> = filtered_apps_with_pins(state, &self.search.text);
        let count = results.len();
        let wraps = count > 14;

        // Wheel / Keyboard / Drag navigation
        if open && count > 0 {
            if ctx.input.wheel_delta.abs() > 0.01 {
                let delta = if ctx.input.wheel_delta > 0.0 { -1.0 } else { 1.0 };
                let mut next = self.dial_pos.target.round() + delta;
                if !wraps {
                    next = next.clamp(0.0, (count - 1) as f32);
                }
                self.dial_pos.set_target(next);
                self.dial_action_idx = -1;
            }
            let step_by = if ctx.input.key_pressed(0x26)
                || (self.search.text.is_empty() && ctx.input.key_pressed(0x25))
            {
                -1
            } else if ctx.input.key_pressed(0x28)
                || (self.search.text.is_empty() && ctx.input.key_pressed(0x27))
            {
                1
            } else if ctx.input.key_pressed(0x21) {
                -6
            } else if ctx.input.key_pressed(0x22) {
                6
            } else {
                0
            };
            if step_by != 0 {
                let mut next = self.dial_pos.target.round() + step_by as f32;
                if !wraps {
                    next = next.clamp(0.0, (count - 1) as f32);
                }
                self.dial_pos.set_target(next);
                self.dial_action_idx = -1;
            }
        }

        self.dial_pos.step(ctx.input.dt);

        let current_idx = if count > 0 {
            Some(wrap_index(self.dial_pos.target.round() as isize, count))
        } else {
            None
        };
        let selected_app = current_idx.map(|i| results[i].clone());

        if open && ctx.input.key_pressed(0x09) && !ctx.input.ctrl {
            if let Some(app) = &selected_app {
                let n = app.actions.len().min(4) as isize;
                if n > 0 {
                    let dir = if ctx.input.shift { -1 } else { 1 };
                    self.dial_action_idx =
                        (self.dial_action_idx + 1 + dir + n + 1).rem_euclid(n + 1) - 1;
                }
            }
        }

        // Handle drag on dial rim
        let dx_m = ctx.input.mouse_x - cx;
        let dy_m = ctx.input.mouse_y - cy;
        let dist_m = (dx_m * dx_m + dy_m * dy_m).sqrt();
        let over_wheel = dist_m < track + ctx.s(46.0);
        if open && ctx.input.left_pressed && over_wheel {
            self.dial_dragging = true;
            self.dial_drag_start_y = ctx.input.mouse_y;
            self.dial_drag_start_pos = self.dial_pos.value;
        }
        if self.dial_dragging {
            if ctx.input.left_down {
                let per_px = 180.0 / (PI * track.max(1.0) * step_deg);
                let delta_apps = -(ctx.input.mouse_y - self.dial_drag_start_y) * per_px;
                let mut next = self.dial_drag_start_pos + delta_apps;
                if !wraps && count > 0 {
                    next = next.clamp(0.0, (count - 1) as f32);
                }
                self.dial_pos.snap(next);
            } else {
                self.dial_dragging = false;
                let mut target = self.dial_pos.value.round();
                if !wraps && count > 0 {
                    target = target.clamp(0.0, (count - 1) as f32);
                }
                self.dial_pos.set_target(target);
            }
        }

        // Draw bespoke theme dial face
        let dial_turn_deg = -self.dial_pos.value * step_deg + spin_deg;
        draw_dial_face(
            ctx,
            face,
            theme,
            Point::new(cx, cy),
            radius,
            dial_turn_deg,
            shown,
            ctx.input.now_secs,
        );

        // Info panel beside pointer (at 3 o'clock)
        let info_x = (ins_l - radius * 0.24 + track + ctx.s(155.0))
            .min(sw * 0.56)
            .max(cx + radius + ctx.s(64.0))
            + (1.0 - shown) * ctx.s(36.0);
        let info_w = (sw - ins_r - info_x - ctx.s(36.0)).max(ctx.s(260.0));
        let info_h = ctx.s(330.0);
        let info_y = (cy - ctx.s(138.0)).clamp(ins_t + ctx.s(56.0), (sh - info_h - ctx.s(32.0)).max(ins_t));
        let info_rect = Rect::new(info_x, info_y, info_w, info_h);

        // Draw rim app icons & detect clicks
        let mut clicked_rim_idx: Option<usize> = None;
        let mut right_clicked_app: Option<AppEntry> = None;
        for (i, app) in results.iter().enumerate() {
            let mut d = i as f32 - self.dial_pos.value;
            if wraps && count > 0 {
                let cf = count as f32;
                d = ((d % cf) + cf) % cf;
                if d > cf * 0.5 {
                    d -= cf;
                }
            }
            let angle_deg = d * step_deg + spin_deg;
            let away = angle_deg.abs();
            if away > 94.0 {
                continue;
            }
            let rad = angle_deg.to_radians();
            let near = (1.0 - away / (step_deg * 1.7)).clamp(0.0, 1.0);
            let icon_sz = ctx.s(34.0 + 36.0 * near);
            let ix = cx + track * rad.cos() - icon_sz * 0.5;
            let iy = cy + track * rad.sin() - icon_sz * 0.5;
            let icon_rect = Rect::new(ix, iy, icon_sz, icon_sz);
            let opacity = ((92.0 - away) / 34.0).clamp(0.0, 1.0) * shown;
            let hovered = ctx.input.hovered(icon_rect);
            let is_cur = current_idx == Some(i);
            let is_pinned = state.settings.pinned_apps.iter().any(|id| id == &app.id);

            self.draw_app_icon(ctx, app, icon_rect, opacity, is_cur || hovered, is_pinned);

            // Initial letter guide on inner band when query is empty
            if self.search.text.is_empty() {
                let initial = app.name.chars().next().unwrap_or('#').to_ascii_uppercase();
                let prev_initial = i
                    .checked_sub(1)
                    .and_then(|pi| results.get(pi))
                    .and_then(|pa| pa.name.chars().next())
                    .map(|c| c.to_ascii_uppercase());
                if prev_initial != Some(initial) {
                    let r_band = radius + ctx.s(18.0);
                    let lx = cx + r_band * rad.cos() - ctx.s(10.0);
                    let ly = cy + r_band * rad.sin() - ctx.s(10.0);
                    let mut buf = [0u8; 4];
                    let s = initial.encode_utf8(&mut buf);
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        s,
                        Rect::new(lx, ly, ctx.s(20.0), ctx.s(20.0)),
                        ui_fam,
                        ctx.s(11.5),
                        FontWeight::SemiBold,
                        false,
                        TextAlign::Center,
                        TextWrap::NoWrap,
                        ctx.accent.with_alpha(0.9 * opacity),
                    );
                }
            }

            // Label beside non-selected apps away from 3 o'clock
            if away > 18.0 {
                let lbl_alpha = ((away - 18.0) / 12.0).clamp(0.0, 1.0) * opacity * if hovered { 1.0 } else { 0.72 };
                let lbl_r = Rect::new(
                    icon_rect.right() + ctx.s(10.0),
                    icon_rect.y,
                    ctx.s(210.0),
                    icon_rect.h,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &app.name,
                    lbl_r,
                    ui_fam,
                    ctx.s(13.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.colors.role("on_surface").with_alpha(lbl_alpha),
                );
            }

            if open && hovered {
                if ctx.input.left_pressed && (self.dial_drag_start_y - ctx.input.mouse_y).abs() < 5.0 {
                    clicked_rim_idx = Some(i);
                } else if ctx.input.right_pressed {
                    right_clicked_app = Some(app.clone());
                }
            }
        }

        // Pointer beam reaching from dial rim to info panel
        if shown > 0.05 {
            let rim_x = cx + radius;
            let beam_end = (info_x - ctx.s(14.0)).max(rim_x + ctx.s(12.0));
            ctx.draw.draw_line(
                Point::new(rim_x, cy),
                Point::new(beam_end, cy),
                ctx.accent.with_alpha(0.85 * shown),
                ctx.s(2.0),
            );
            ctx.draw
                .draw_circle(Point::new(beam_end, cy), ctx.s(3.5), ctx.accent.with_alpha(shown));
        }

        // Info card backdrop (newspaper uses broadsheet clipping!)
        let info_alpha = shown;
        let card_fill = if theme == ThemeId::Newspaper {
            Rgba::from_hex_or("#f2ecdf", Rgba::WHITE).with_alpha(0.95 * info_alpha)
        } else {
            ctx.colors
                .role("surface_container")
                .with_alpha(0.86 * info_alpha)
        };
        let ink = if theme == ThemeId::Newspaper {
            Rgba::from_hex_or("#1b1a17", Rgba::BLACK)
        } else {
            ctx.colors.role("on_surface")
        };
        let info_chrome = theme_chrome(theme, ctx.colors, card_fill, ctx.s(16.0));
        let _ = qs_render::draw_chrome_frame(ctx.draw, info_rect, &info_chrome);

        // Search box inside info panel
        let prompt_r = Rect::new(
            info_rect.x + ctx.s(18.0),
            info_rect.y + ctx.s(16.0),
            info_rect.w - ctx.s(36.0),
            ctx.s(36.0),
        );
        let prompt_prefix = if theme == ThemeId::Terminal { "$" } else { "›" };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            prompt_prefix,
            Rect::new(prompt_r.x, prompt_r.y, ctx.s(20.0), prompt_r.h),
            mono_fam,
            ctx.s(20.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.accent.with_alpha(info_alpha),
        );
        let field_r = Rect::new(
            prompt_r.x + ctx.s(24.0),
            prompt_r.y,
            (prompt_r.w - ctx.s(24.0)).max(60.0),
            prompt_r.h,
        );
        draw_text_field(ctx, field_r, &mut self.search, SEARCH_FOCUS_ID);

        let meta_y = prompt_r.bottom() + ctx.s(12.0);
        let meta_str = format!(
            "{}  ·  {}  ·  {}",
            WidgetWords::word(WidgetWordKey::Launcher, theme),
            face.label(),
            if count > 0 {
                format!("{} / {}", current_idx.map(|i| i + 1).unwrap_or(0), count)
            } else {
                "0".into()
            }
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &meta_str,
            Rect::new(prompt_r.x, meta_y, prompt_r.w, ctx.s(18.0)),
            ui_fam,
            ctx.s(11.5),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.accent.with_alpha(0.92 * info_alpha),
        );

        // Special (!cmd / =expr) OR Selected App details
        let body_y = meta_y + ctx.s(22.0);
        let mut trigger_special = false;
        if let Some(sp) = special {
            let sp_rect = Rect::new(prompt_r.x, body_y, prompt_r.w, ctx.s(132.0));
            if draw_special_banner(ctx, sp_rect, sp, ink, info_alpha)
                || (open && ctx.input.key_pressed(0x0D))
            {
                trigger_special = true;
            }
            if trigger_special && open {
                execute_special_query(state, sp);
                close_req = true;
            }
        } else if let Some(app) = &selected_app {
            let is_pinned = state.settings.pinned_apps.iter().any(|id| id == &app.id);
            let title_r = Rect::new(prompt_r.x, body_y, prompt_r.w - ctx.s(38.0), ctx.s(54.0));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &app.name,
                title_r,
                disp_fam,
                ctx.s(34.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink.with_alpha(info_alpha),
            );
            let pin_r = Rect::new(title_r.right() + ctx.s(4.0), body_y + ctx.s(10.0), ctx.s(30.0), ctx.s(30.0));
            if open && draw_button(ctx, pin_r, if is_pinned { "★" } else { "☆" }, None, is_pinned) {
                toggle_pin_app(state, &app.id);
            }
            if open && ctx.input.right_pressed && ctx.input.hovered(info_rect) {
                right_clicked_app = Some(app.clone());
            }

            let subtitle = if !app.comment.is_empty() {
                app.comment.as_str()
            } else if !app.generic_name.is_empty() {
                app.generic_name.as_str()
            } else {
                app.exec.as_str()
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                subtitle,
                Rect::new(prompt_r.x, title_r.bottom() + ctx.s(2.0), prompt_r.w, ctx.s(22.0)),
                ui_fam,
                ctx.s(14.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink.with_alpha(0.72 * info_alpha),
            );

            // Sub-actions & Terminal pill
            let chips_y = title_r.bottom() + ctx.s(32.0);
            let mut cx_chip = prompt_r.x;
            if app.terminal {
                let tw = ctx.s(86.0);
                let tr = Rect::new(cx_chip, chips_y, tw, ctx.s(26.0));
                let _ = draw_button(ctx, tr, "Terminal", Some("terminal"), true);
                cx_chip += tw + ctx.s(8.0);
            }
            for (ai, act) in app.actions.iter().take(4).enumerate() {
                let aw = (act.name.len() as f32 * ctx.s(7.5) + ctx.s(22.0)).clamp(ctx.s(72.0), ctx.s(160.0));
                if cx_chip + aw > prompt_r.right() {
                    break;
                }
                let ar = Rect::new(cx_chip, chips_y, aw, ctx.s(26.0));
                let active_act = self.dial_action_idx == ai as isize;
                if open && draw_button(ctx, ar, &act.name, None, active_act) {
                    launch_with_action(state, app, Some(act.exec.clone()));
                    close_req = true;
                }
                cx_chip += aw + ctx.s(8.0);
            }

            if open
                && (ctx.input.key_pressed(0x0D)
                    || (ctx.input.clicked(title_r) && !ctx.input.hovered(pin_r)))
            {
                let chosen_act = if self.dial_action_idx >= 0 {
                    app.actions
                        .get(self.dial_action_idx as usize)
                        .map(|a| a.exec.clone())
                } else {
                    None
                };
                launch_with_action(state, app, chosen_act);
                close_req = true;
            }
        } else {
            let empty_msg = WidgetWords::word(WidgetWordKey::LauncherEmpty, theme);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                empty_msg,
                Rect::new(prompt_r.x, body_y, prompt_r.w, ctx.s(42.0)),
                disp_fam,
                ctx.s(22.0),
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink.with_alpha(0.6 * info_alpha),
            );
        }

        // Key hints footer inside info panel
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "↑↓/Wheel Turn  ·  ↵ Launch  ·  Right-Click Pin  ·  Ctrl+Tab Style  ·  Esc Close",
            Rect::new(
                prompt_r.x,
                info_rect.bottom() - ctx.s(30.0),
                prompt_r.w,
                ctx.s(20.0),
            ),
            ui_fam,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink.with_alpha(0.48 * info_alpha),
        );

        if let Some(app) = right_clicked_app {
            toggle_pin_app(state, &app.id);
        }

        if let Some(idx) = clicked_rim_idx {
            if current_idx == Some(idx) {
                if let Some(app) = results.get(idx) {
                    launch_with_action(state, app, None);
                    close_req = true;
                }
            } else if count > 0 {
                let cur_wrapped = wrap_index(self.dial_pos.target.round() as isize, count);
                let mut diff = idx as isize - cur_wrapped as isize;
                if wraps {
                    let half = (count / 2) as isize;
                    if diff > half {
                        diff -= count as isize;
                    } else if diff < -half {
                        diff += count as isize;
                    }
                }
                self.dial_pos.set_target(self.dial_pos.target.round() + diff as f32);
            }
        }

        // Backdrop click closes launcher
        if open
            && ctx.input.left_pressed
            && !over_wheel
            && !ctx.input.hovered(info_rect)
            && clicked_rim_idx.is_none()
            && ctx.input.mouse_y > ins_t + ctx.s(64.0)
        {
            close_req = true;
        }

        close_req
    }

    // ── Trie Mode ────────────────────────────────────────────────────────────

    fn render_trie(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        open: bool,
        special: Option<&SpecialQuery>,
    ) -> bool {
        let mut close_req = false;
        let theme = state.active_theme_id();
        let branch_style = TrieBranchStyle::for_theme(theme);
        let sw = ctx.input.viewport_w.max(320.0);
        let sh = ctx.input.viewport_h.max(240.0);
        let (ins_t, ins_b, ins_l, ins_r) = state.reserve_insets();
        let free_w = (sw - ins_l - ins_r).max(240.0);
        let free_h = (sh - ins_t - ins_b).max(220.0);
        let alpha = ease_out_cubic(self.open_anim);
        let cy = ins_t + free_h * 0.5;
        let ink = ctx.colors.role("on_surface");

        // Top-left header + search box
        let header_r = Rect::new(ins_l + ctx.s(32.0), ins_t + ctx.s(22.0), ctx.s(420.0).min(free_w * 0.55), ctx.s(36.0));
        draw_text_field(ctx, header_r, &mut self.search, SEARCH_FOCUS_ID);

        // If special (!cmd / =expr), draw banner right below search
        if let Some(sp) = special {
            let sp_r = Rect::new(header_r.x, header_r.bottom() + ctx.s(14.0), header_r.w, ctx.s(110.0));
            if draw_special_banner(ctx, sp_r, sp, ink, alpha)
                || (open && ctx.input.key_pressed(0x0D))
            {
                execute_special_query(state, sp);
                return true;
            }
        }

        // Walk state.app_trie using typed query
        let (walk_node, typed, matched) = state.app_trie.walk(&self.search.text);
        let typed_chars: Vec<char> = typed.chars().collect();
        let rows: Vec<TrieViewRow> = state.app_trie.view(walk_node, matched, 24);
        let dead = matched < typed_chars.len() || rows.is_empty();

        let grafts: Vec<AppEntry> = if dead && !self.search.text.trim().is_empty() {
            state
                .app_registry
                .search(&self.search.text)
                .into_iter()
                .take(10)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let row_count = if dead { grafts.len() } else { rows.len() };
        if row_count > 0 {
            self.trie_selected_idx = self.trie_selected_idx.min(row_count - 1);
        } else {
            self.trie_selected_idx = 0;
        }

        // Keyboard / Wheel navigation in Trie
        if open && row_count > 0 {
            if ctx.input.key_pressed(0x28) || ctx.input.wheel_delta < -0.01 {
                self.trie_selected_idx = (self.trie_selected_idx + 1).min(row_count - 1);
                self.trie_action_idx = -1;
            } else if ctx.input.key_pressed(0x26) || ctx.input.wheel_delta > 0.01 {
                self.trie_selected_idx = self.trie_selected_idx.saturating_sub(1);
                self.trie_action_idx = -1;
            } else if ctx.input.key_pressed(0x22) {
                self.trie_selected_idx = (self.trie_selected_idx + 6).min(row_count - 1);
            } else if ctx.input.key_pressed(0x21) {
                self.trie_selected_idx = self.trie_selected_idx.saturating_sub(6);
            }
        }

        // Trunk geometry from left seed
        let s38 = ctx.s(38.0);
        let s7 = ctx.s(7.0);
        let seed_x = ins_l + ctx.s(54.0) - (1.0 - alpha) * ctx.s(120.0);
        let step_x = (free_w * 0.22 / (typed_chars.len().max(1) as f32)).clamp(ctx.s(20.0), ctx.s(36.0));
        let knot_x = |i: usize| seed_x + s38 + i as f32 * step_x;
        let knot_y = |i: usize| {
            if i < matched {
                cy
            } else {
                cy + ((i - matched + 1) as f32).powf(1.35) * s7
            }
        };

        // Draw alive trunk segment
        let alive_end_x = if matched > 0 {
            knot_x(matched - 1)
        } else {
            seed_x + ctx.s(12.0)
        };
        ctx.draw.draw_line(
            Point::new(seed_x + ctx.s(12.0), cy),
            Point::new(alive_end_x, cy),
            ctx.accent.with_alpha(alpha),
            ctx.s(3.5),
        );

        // Draw dead drooping twig if typed past trie
        if matched < typed_chars.len() {
            let err_col = ctx.colors.role("error").with_alpha(0.8 * alpha);
            let mut prev = Point::new(alive_end_x, cy);
            for i in matched..typed_chars.len() {
                let next = Point::new(knot_x(i), knot_y(i));
                super::draw_dashed_line(ctx.draw, prev, next, err_col, ctx.s(2.4), ctx.s(5.0), ctx.s(4.0));
                prev = next;
            }
        }

        // Draw seed node
        draw_trie_knot(
            ctx.draw,
            Point::new(seed_x, cy),
            ctx.s(12.0),
            branch_style,
            ctx.accent.with_alpha(alpha),
            true,
        );
        if open && ctx.input.clicked(Rect::new(seed_x - ctx.s(16.0), cy - ctx.s(16.0), ctx.s(32.0), ctx.s(32.0))) {
            self.search.clear();
        }

        // Draw letter knots along trunk
        for (i, ch) in typed_chars.iter().enumerate() {
            let kx = knot_x(i);
            let ky = knot_y(i);
            let alive = i < matched;
            let kcol = if alive {
                ctx.accent.with_alpha(alpha)
            } else {
                ctx.colors.role("error").with_alpha(0.85 * alpha)
            };
            draw_trie_knot(ctx.draw, Point::new(kx, ky), ctx.s(4.5), branch_style, kcol, false);
            let disp = if *ch == ' ' {
                "␣".to_string()
            } else {
                ch.to_string()
            };
            let knot_fam = if branch_style == TrieBranchStyle::Circuit {
                mono_font(ctx)
            } else {
                display_font(ctx)
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &disp,
                Rect::new(kx - ctx.s(12.0), ky - ctx.s(32.0), ctx.s(24.0), ctx.s(24.0)),
                knot_fam,
                ctx.s(20.0),
                FontWeight::SemiBold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                if alive { ink.with_alpha(alpha) } else { kcol },
            );
            if open
                && ctx.input.clicked(Rect::new(
                    kx - step_x * 0.5,
                    ky - ctx.s(36.0),
                    step_x,
                    ctx.s(44.0),
                ))
            {
                let truncated: String = typed_chars[..=i].iter().collect();
                self.search.set_text(truncated);
            }
        }

        // Branch origin point
        let origin_x = if typed_chars.is_empty() {
            seed_x
        } else {
            knot_x(typed_chars.len() - 1)
        };
        let origin_y = if dead && !typed_chars.is_empty() {
            knot_y(typed_chars.len() - 1)
        } else {
            cy
        };

        // Smooth scroll so selected row stays centered near cy
        let row_h = ctx.s(48.0);
        let sel_offset = self.trie_selected_idx as f32 * row_h;
        let target_scroll = sel_offset - (row_count.saturating_sub(1) as f32 * row_h * 0.5);
        self.trie_scroll += (target_scroll - self.trie_scroll) * (ctx.input.dt * 12.0).clamp(0.05, 1.0);

        let branch_col_w = ctx.s(150.0);
        let node_x = (origin_x + branch_col_w).min(sw * 0.45);
        let base_y = cy - (row_count.saturating_sub(1) as f32 * row_h * 0.5) - self.trie_scroll;

        // Keyboard fork/expand actions (Right/Tab expands bud, Left climbs fork)
        if open && !ctx.input.ctrl {
            if ctx.input.key_pressed(0x09) || (ctx.input.key_pressed(0x27) && !dead) {
                if let Some(row) = rows.get(self.trie_selected_idx) {
                    if !row.label.is_empty() {
                        let next_q = format!("{typed}{}", row.label);
                        self.search.set_text(next_q);
                    }
                }
            } else if ctx.input.key_pressed(0x25) && !typed_chars.is_empty() {
                if dead && matched < typed_chars.len() {
                    let trimmed: String = typed_chars[..matched].iter().collect();
                    self.search.set_text(trimmed);
                } else {
                    let up_node = state.app_trie.fork_above(walk_node);
                    let up_len = node_depth(&state.app_trie, up_node);
                    let next_q: String = typed_chars[..up_len.min(typed_chars.len())].iter().collect();
                    self.search.set_text(next_q);
                }
            }
        }

        let mut clicked_any_row = false;
        let clip_rect = Rect::new(
            ins_l,
            header_r.bottom() + ctx.s(8.0),
            free_w,
            (sh - ins_b - header_r.bottom() - ctx.s(42.0)).max(80.0),
        );
        {
            let _clip = AxisClipGuard::push(ctx.draw, clip_rect);
            if dead {
                for (idx, app) in grafts.iter().enumerate() {
                    let ry = base_y + idx as f32 * row_h;
                    if ry + row_h < clip_rect.y || ry > clip_rect.bottom() {
                        continue;
                    }
                    let sel = idx == self.trie_selected_idx;
                    draw_trie_branch_curve(
                        ctx.draw,
                        branch_style,
                        Point::new(origin_x, origin_y),
                        Point::new(node_x, ry),
                        if sel {
                            ctx.accent.with_alpha(alpha)
                        } else {
                            ink.with_alpha(0.32 * alpha)
                        },
                        if sel { ctx.s(2.4) } else { ctx.s(1.4) },
                        true,
                    );
                    let row_w = (sw - node_x - ins_r - ctx.s(48.0)).clamp(180.0, ctx.s(460.0));
                    let row_r = Rect::new(node_x + ctx.s(8.0), ry - ctx.s(20.0), row_w, ctx.s(40.0));
                    let is_pinned = state.settings.pinned_apps.iter().any(|id| id == &app.id);
                    if self.draw_trie_app_row(ctx, app, row_r, sel, is_pinned, alpha, open) {
                        clicked_any_row = true;
                        launch_with_action(state, app, None);
                        close_req = true;
                    }
                    if open && ctx.input.right_pressed && ctx.input.hovered(row_r) {
                        toggle_pin_app(state, &app.id);
                    }
                }
                if grafts.is_empty() && !self.search.text.is_empty() && special.is_none() {
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        WidgetWords::word(WidgetWordKey::LauncherEmpty, theme),
                        Rect::new(origin_x + ctx.s(28.0), origin_y - ctx.s(18.0), ctx.s(340.0), ctx.s(36.0)),
                        ui_font(ctx),
                        ctx.s(16.0),
                        FontWeight::Medium,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        ink.with_alpha(0.6 * alpha),
                    );
                }
            } else {
                for (idx, row) in rows.iter().enumerate() {
                    let ry = base_y + idx as f32 * row_h;
                    if ry + row_h < clip_rect.y || ry > clip_rect.bottom() {
                        continue;
                    }
                    let sel = idx == self.trie_selected_idx;
                    let col = if sel {
                        ctx.accent.with_alpha(alpha)
                    } else {
                        ink.with_alpha((0.25 + 0.35 * (row.weight / 6.0).min(1.0)) * alpha)
                    };
                    let width = if sel { ctx.s(2.8) } else { ctx.s(1.3) };
                    draw_trie_branch_curve(
                        ctx.draw,
                        branch_style,
                        Point::new(origin_x, origin_y),
                        Point::new(node_x, ry),
                        col,
                        width,
                        false,
                    );
                    if !row.label.is_empty() {
                        let lbl_fam = if branch_style == TrieBranchStyle::Circuit {
                            mono_font(ctx)
                        } else {
                            ui_font(ctx)
                        };
                        let _ = ctx.draw.draw_text(
                            ctx.fonts,
                            &row.label,
                            Rect::new(node_x - ctx.s(110.0), ry - ctx.s(22.0), ctx.s(100.0), ctx.s(20.0)),
                            lbl_fam,
                            ctx.s(13.0),
                            if sel { FontWeight::SemiBold } else { FontWeight::Regular },
                            branch_style == TrieBranchStyle::Chart,
                            TextAlign::CenterRight,
                            TextWrap::NoWrap,
                            if sel { ctx.accent.with_alpha(alpha) } else { ink.with_alpha(0.65 * alpha) },
                        );
                    }

                    let row_w = (sw - node_x - ins_r - ctx.s(48.0)).clamp(180.0, ctx.s(460.0));
                    let row_r = Rect::new(
                        node_x + ctx.s(8.0),
                        ry - ctx.s(20.0),
                        row_w,
                        ctx.s(40.0),
                    );
                    match &row.kind {
                        TrieRowKind::Leaf { app_idx } => {
                            if let Some(app) = state.app_trie.apps.get(*app_idx).cloned() {
                                let is_pinned = state.settings.pinned_apps.iter().any(|id| id == &app.id);
                                if self.draw_trie_app_row(ctx, &app, row_r, sel, is_pinned, alpha, open)
                                {
                                    clicked_any_row = true;
                                    launch_with_action(state, &app, None);
                                    close_req = true;
                                }
                                if open && ctx.input.right_pressed && ctx.input.hovered(row_r) {
                                    toggle_pin_app(state, &app.id);
                                }
                            }
                        }
                        TrieRowKind::Bud { app_indices } => {
                            draw_trie_knot(
                                ctx.draw,
                                Point::new(node_x, ry),
                                ctx.s(5.5),
                                branch_style,
                                if sel { ctx.accent.with_alpha(alpha) } else { ink.with_alpha(0.7 * alpha) },
                                false,
                            );
                            let preview_names: Vec<&str> = app_indices
                                .iter()
                                .take(3)
                                .filter_map(|&ai| state.app_trie.apps.get(ai).map(|a| a.name.as_str()))
                                .collect();
                            let bud_label = format!(
                                "{} apps  ({})",
                                app_indices.len(),
                                preview_names.join(", ")
                            );
                            let bud_r = Rect::new(row_r.x, row_r.y + ctx.s(4.0), row_r.w.min(ctx.s(380.0)), ctx.s(32.0));
                            if open && draw_button(ctx, bud_r, &bud_label, Some("chevron_right"), sel) {
                                clicked_any_row = true;
                                let next_q = format!("{typed}{}", row.label);
                                self.search.set_text(next_q);
                            }
                        }
                    }
                }
            }
        }

        // Keyboard Enter launches selected leaf or opens selected bud
        if open && ctx.input.key_pressed(0x0D) && special.is_none() && row_count > 0 {
            if dead {
                if let Some(app) = grafts.get(self.trie_selected_idx) {
                    launch_with_action(state, app, None);
                    close_req = true;
                }
            } else if let Some(row) = rows.get(self.trie_selected_idx) {
                match &row.kind {
                    TrieRowKind::Leaf { app_idx } => {
                        if let Some(app) = state.app_trie.apps.get(*app_idx).cloned() {
                            launch_with_action(state, &app, None);
                            close_req = true;
                        }
                    }
                    TrieRowKind::Bud { .. } => {
                        if !row.label.is_empty() {
                            let next_q = format!("{typed}{}", row.label);
                            self.search.set_text(next_q);
                        }
                    }
                }
            }
        }

        // Footer key hints
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Type to walk trie  ·  ↑↓ Select  ·  Tab/→ Expand  ·  ← Back  ·  ↵ Open  ·  Right-Click Pin  ·  Ctrl+Tab Style",
            Rect::new(ins_l + ctx.s(32.0), sh - ins_b - ctx.s(30.0), free_w - ctx.s(64.0), ctx.s(20.0)),
            ui_font(ctx),
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink.with_alpha(0.5 * alpha),
        );

        if open
            && ctx.input.left_pressed
            && !clicked_any_row
            && !ctx.input.hovered(header_r)
            && ctx.input.mouse_y > ins_t + ctx.s(64.0)
        {
            close_req = true;
        }

        close_req
    }

    fn draw_trie_app_row(
        &mut self,
        ctx: &mut UiCtx<'_>,
        app: &AppEntry,
        rect: Rect,
        selected: bool,
        pinned: bool,
        alpha: f32,
        open: bool,
    ) -> bool {
        let hovered = ctx.input.hovered(rect);
        let bg = if selected {
            ctx.accent.with_alpha(0.24 * alpha)
        } else if hovered {
            ctx.colors.role("surface_container_high").with_alpha(0.75 * alpha)
        } else {
            Rgba::TRANSPARENT
        };
        if bg.a > 0.01 {
            ctx.draw.fill_rounded_rect(rect, ctx.s(10.0), ctx.s(10.0), bg);
            if selected {
                ctx.draw.stroke_rounded_rect(
                    rect,
                    ctx.s(10.0),
                    ctx.s(10.0),
                    ctx.accent.with_alpha(0.7 * alpha),
                    1.2,
                );
            }
        }
        let icon_sz = if selected { ctx.s(32.0) } else { ctx.s(26.0) };
        let icon_r = Rect::new(
            rect.x + ctx.s(8.0),
            rect.y + (rect.h - icon_sz) * 0.5,
            icon_sz,
            icon_sz,
        );
        self.draw_app_icon(ctx, app, icon_r, alpha, selected || hovered, pinned);

        let text_r = Rect::new(
            icon_r.right() + ctx.s(10.0),
            rect.y,
            (rect.w - icon_sz - ctx.s(24.0)).max(40.0),
            rect.h,
        );
        let row_fam = if selected { display_font(ctx) } else { ui_font(ctx) };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &app.name,
            text_r,
            row_fam,
            if selected { ctx.s(17.0) } else { ctx.s(14.5) },
            if selected { FontWeight::SemiBold } else { FontWeight::Regular },
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface").with_alpha(alpha),
        );
        open && ctx.input.clicked(rect)
    }

    // ── Catalogue Mode ───────────────────────────────────────────────────────

    fn render_catalogue(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        open: bool,
        special: Option<&SpecialQuery>,
    ) -> bool {
        let mut close_req = false;
        let theme = state.active_theme_id();
        let sw = ctx.input.viewport_w.max(320.0);
        let sh = ctx.input.viewport_h.max(240.0);
        let (ins_t, ins_b, ins_l, ins_r) = state.reserve_insets();
        let free_w = (sw - ins_l - ins_r).max(260.0);
        let free_h = (sh - ins_t - ins_b).max(220.0);
        let alpha = ease_out_cubic(self.open_anim);

        let panel_w = (free_w * 0.84).clamp(300.0, ctx.s(980.0));
        let panel_h = (free_h * 0.82).clamp(240.0, ctx.s(640.0));
        let slide_y = (1.0 - alpha) * ctx.s(32.0);
        let panel_r = Rect::new(
            ins_l + (free_w - panel_w) * 0.5,
            ins_t + (free_h - panel_h) * 0.5 + slide_y,
            panel_w,
            panel_h,
        );

        let panel_fill = if theme == ThemeId::Newspaper {
            Rgba::from_hex_or("#f2ecdf", Rgba::WHITE).with_alpha(0.96 * alpha)
        } else {
            ctx.colors.role("surface_container").with_alpha(0.94 * alpha)
        };
        let ink = if theme == ThemeId::Newspaper {
            Rgba::from_hex_or("#1b1a17", Rgba::BLACK)
        } else {
            ctx.colors.role("on_surface")
        };
        let panel_chrome = theme_chrome(theme, ctx.colors, panel_fill, ctx.s(18.0));
        let _ = qs_render::draw_chrome_frame(ctx.draw, panel_r, &panel_chrome);

        // Top search bar + title
        let pad = ctx.s(18.0);
        let search_r = Rect::new(
            panel_r.x + pad,
            panel_r.y + pad,
            (panel_r.w - pad * 2.0 - ctx.s(150.0)).max(140.0),
            ctx.s(38.0),
        );
        draw_text_field(ctx, search_r, &mut self.search, SEARCH_FOCUS_ID);

        let title_r = Rect::new(
            search_r.right() + ctx.s(12.0),
            search_r.y,
            ctx.s(138.0),
            search_r.h,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            WidgetWords::word(WidgetWordKey::Launcher, theme),
            title_r,
            ui_font(ctx),
            ctx.s(12.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ctx.accent.with_alpha(alpha),
        );

        // Category pills
        let cat_y = search_r.bottom() + ctx.s(12.0);
        let cat_h = ctx.s(30.0);
        let mut cx_tab = panel_r.x + pad;
        for cat in CatalogueCategory::ALL {
            let tw = (cat.label().len() as f32 * ctx.s(8.0) + ctx.s(26.0)).max(ctx.s(56.0));
            if cx_tab + tw > panel_r.right() - pad {
                break;
            }
            let tab_r = Rect::new(cx_tab, cat_y, tw, cat_h);
            if open && draw_button(ctx, tab_r, cat.label(), None, self.cat_selected == cat) {
                self.cat_selected = cat;
                self.cat_selected_idx = 0;
                self.cat_scroll.target = 0.0;
            }
            cx_tab += tw + ctx.s(6.0);
        }

        // Special banner (!cmd / =expr)
        let mut grid_top = cat_y + cat_h + ctx.s(14.0);
        if let Some(sp) = special {
            let sp_r = Rect::new(panel_r.x + pad, grid_top, panel_r.w - pad * 2.0, ctx.s(92.0));
            if draw_special_banner(ctx, sp_r, sp, ink, alpha)
                || (open && ctx.input.key_pressed(0x0D))
            {
                execute_special_query(state, sp);
                return true;
            }
            grid_top = sp_r.bottom() + ctx.s(12.0);
        }

        // Filtered app list for selected category
        let apps: Vec<AppEntry> = filtered_apps_with_pins(state, &self.search.text)
            .into_iter()
            .filter(|a| self.cat_selected.matches(a, &state.settings.pinned_apps))
            .collect();

        let grid_r = Rect::new(
            panel_r.x + pad,
            grid_top,
            (panel_r.w - pad * 2.0).max(120.0),
            (panel_r.bottom() - pad - ctx.s(22.0) - grid_top).max(60.0),
        );

        let cols = ((grid_r.w / ctx.s(210.0)).floor() as usize).clamp(1, 4);
        let gap = ctx.s(12.0);
        let card_w = ((grid_r.w - gap * (cols as f32 - 1.0)) / cols as f32).max(ctx.s(120.0));
        let card_h = ctx.s(106.0);
        let total_rows = apps.len().div_ceil(cols);
        self.cat_scroll.content_height =
            (total_rows as f32 * (card_h + gap)).max(grid_r.h);
        self.cat_scroll.update(grid_r, ctx.input);

        if !apps.is_empty() {
            self.cat_selected_idx = self.cat_selected_idx.min(apps.len() - 1);
            if open {
                if ctx.input.key_pressed(0x28) {
                    self.cat_selected_idx = (self.cat_selected_idx + cols).min(apps.len() - 1);
                } else if ctx.input.key_pressed(0x26) {
                    self.cat_selected_idx = self.cat_selected_idx.saturating_sub(cols);
                } else if self.search.text.is_empty() && ctx.input.key_pressed(0x27) {
                    self.cat_selected_idx = (self.cat_selected_idx + 1).min(apps.len() - 1);
                } else if self.search.text.is_empty() && ctx.input.key_pressed(0x25) {
                    self.cat_selected_idx = self.cat_selected_idx.saturating_sub(1);
                } else if ctx.input.key_pressed(0x09) && !ctx.input.ctrl {
                    let idx = CatalogueCategory::ALL
                        .iter()
                        .position(|c| *c == self.cat_selected)
                        .unwrap_or(0);
                    let next = if ctx.input.shift {
                        (idx + CatalogueCategory::ALL.len() - 1) % CatalogueCategory::ALL.len()
                    } else {
                        (idx + 1) % CatalogueCategory::ALL.len()
                    };
                    self.cat_selected = CatalogueCategory::ALL[next];
                    self.cat_selected_idx = 0;
                    self.cat_scroll.target = 0.0;
                }
            }
        } else {
            self.cat_selected_idx = 0;
        }

        let mut launch_req: Option<AppEntry> = None;
        let mut pin_req: Option<String> = None;

        {
            let _clip = AxisClipGuard::push(ctx.draw, grid_r);
            for (idx, app) in apps.iter().enumerate() {
                let col = idx % cols;
                let row = idx / cols;
                let cx = grid_r.x + col as f32 * (card_w + gap);
                let cy = grid_r.y + row as f32 * (card_h + gap) - self.cat_scroll.offset;
                if cy + card_h < grid_r.y || cy > grid_r.bottom() {
                    continue;
                }
                let card_r = Rect::new(cx, cy, card_w, card_h);
                let hovered = ctx.input.hovered(card_r);
                let selected = idx == self.cat_selected_idx;
                let pinned = state.settings.pinned_apps.iter().any(|id| id == &app.id);

                let card_bg = if selected {
                    ctx.accent.with_alpha(0.18 * alpha)
                } else if hovered {
                    ctx.colors
                        .role("surface_container_highest")
                        .with_alpha(0.95 * alpha)
                } else {
                    ctx.colors
                        .role("surface_container_high")
                        .with_alpha(0.88 * alpha)
                };
                let c_chrome = theme_chrome(theme, ctx.colors, card_bg, ctx.s(12.0));
                let _ = qs_render::draw_chrome_frame(ctx.draw, card_r, &c_chrome);
                if selected {
                    ctx.draw.stroke_rounded_rect(
                        card_r,
                        ctx.s(12.0),
                        ctx.s(12.0),
                        ctx.accent.with_alpha(0.85 * alpha),
                        1.5,
                    );
                }

                let icon_sz = ctx.s(40.0);
                let icon_r = Rect::new(card_r.x + ctx.s(12.0), card_r.y + ctx.s(12.0), icon_sz, icon_sz);
                self.draw_app_icon(ctx, app, icon_r, alpha, selected || hovered, pinned);

                // Dewey catalogue call number + pin button
                let call_no = dewey_call_number(app);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &call_no,
                    Rect::new(
                        icon_r.right() + ctx.s(8.0),
                        card_r.y + ctx.s(10.0),
                        (card_r.w - icon_sz - ctx.s(54.0)).max(30.0),
                        ctx.s(16.0),
                    ),
                    mono_font(ctx),
                    ctx.s(10.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.accent.with_alpha(0.82 * alpha),
                );

                let pin_btn = Rect::new(
                    card_r.right() - ctx.s(30.0),
                    card_r.y + ctx.s(8.0),
                    ctx.s(22.0),
                    ctx.s(22.0),
                );
                let pin_clicked = open
                    && draw_button(ctx, pin_btn, if pinned { "★" } else { "☆" }, None, pinned);
                if pin_clicked {
                    pin_req = Some(app.id.clone());
                }

                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &app.name,
                    Rect::new(
                        icon_r.right() + ctx.s(8.0),
                        card_r.y + ctx.s(28.0),
                        (card_r.w - icon_sz - ctx.s(26.0)).max(40.0),
                        ctx.s(24.0),
                    ),
                    ui_font(ctx),
                    ctx.s(14.0),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink.with_alpha(alpha),
                );

                let sub = if !app.generic_name.is_empty() {
                    &app.generic_name
                } else {
                    &app.exec
                };
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    sub,
                    Rect::new(
                        card_r.x + ctx.s(12.0),
                        card_r.bottom() - ctx.s(34.0),
                        card_r.w - ctx.s(24.0),
                        ctx.s(22.0),
                    ),
                    ui_font(ctx),
                    ctx.s(11.5),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink.with_alpha(0.65 * alpha),
                );

                if open && hovered && !pin_clicked {
                    if ctx.input.left_pressed {
                        launch_req = Some(app.clone());
                    } else if ctx.input.right_pressed {
                        pin_req = Some(app.id.clone());
                    }
                }
            }

            if apps.is_empty() && special.is_none() {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    WidgetWords::word(WidgetWordKey::LauncherEmpty, theme),
                    grid_r,
                    display_font(ctx),
                    ctx.s(20.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    ink.with_alpha(0.6 * alpha),
                );
            }
        }

        if let Some(id) = pin_req {
            toggle_pin_app(state, &id);
        }
        if let Some(app) = launch_req {
            launch_with_action(state, &app, None);
            close_req = true;
        } else if open && ctx.input.key_pressed(0x0D) && special.is_none() {
            if let Some(app) = apps.get(self.cat_selected_idx) {
                launch_with_action(state, app, None);
                close_req = true;
            }
        }

        // Footer hint
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Tab Category  ·  ↵ Launch  ·  Right-Click / ★ Pin  ·  Ctrl+Tab Style  ·  Esc Close",
            Rect::new(
                panel_r.x + pad,
                panel_r.bottom() - ctx.s(24.0),
                panel_r.w - pad * 2.0,
                ctx.s(18.0),
            ),
            ui_font(ctx),
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink.with_alpha(0.5 * alpha),
        );

        if open
            && ctx.input.left_pressed
            && !ctx.input.hovered(panel_r)
            && ctx.input.mouse_y > ins_t + ctx.s(64.0)
        {
            close_req = true;
        }

        close_req
    }

    // ── App Icon Rendering & Shell Cache ─────────────────────────────────────

    fn draw_app_icon(
        &mut self,
        ctx: &mut UiCtx<'_>,
        app: &AppEntry,
        rect: Rect,
        opacity: f32,
        highlight: bool,
        pinned: bool,
    ) {
        let key = format!("app-icon:{}", app.id);
        if ctx.bitmaps.get(&key).is_none()
            && !self.icon_attempted.contains(&key)
            && self.icon_budget_this_frame > 0
        {
            self.icon_budget_this_frame -= 1;
            let source = if !app.icon_path.is_empty() {
                &app.icon_path
            } else {
                &app.exec
            };
            if let Some(bmp_bytes) = extract_app_icon_bmp(source) {
                if ctx.bitmaps.insert_bytes(ctx.gpu, key.clone(), &bmp_bytes, false).is_err() {
                    self.icon_attempted.insert(key.clone());
                }
            } else {
                self.icon_attempted.insert(key.clone());
            }
        }

        if let Some(cached) = ctx.bitmaps.get(&key) {
            ctx.draw.draw_bitmap(&cached.bitmap, rect, None, opacity);
        } else {
            // Crisp themed monogram badge
            let r = ctx.theme_def.rad(rect.w * 0.28);
            let bg = if highlight {
                ctx.accent.with_alpha(0.32 * opacity)
            } else {
                ctx.colors
                    .role("surface_container_highest")
                    .with_alpha(0.92 * opacity)
            };
            ctx.draw.fill_rounded_rect(rect, r, r, bg);
            ctx.draw.stroke_rounded_rect(
                rect,
                r,
                r,
                ctx.accent.with_alpha((if highlight { 0.85 } else { 0.35 }) * opacity),
                1.2,
            );
            let initials: String = app
                .name
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .collect::<String>()
                .to_ascii_uppercase();
            let mono = if initials.is_empty() { "AP" } else { &initials };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                mono,
                rect,
                display_font(ctx),
                (rect.h * 0.42).max(10.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface").with_alpha(opacity),
            );
        }

        if app.terminal {
            let b_sz = (rect.w * 0.36).clamp(11.0, 20.0);
            let br = Rect::new(rect.right() - b_sz * 0.85, rect.bottom() - b_sz * 0.85, b_sz, b_sz);
            ctx.draw.fill_rounded_rect(
                br,
                b_sz * 0.25,
                b_sz * 0.25,
                ctx.colors.role("surface_container_highest").with_alpha(opacity),
            );
            ctx.draw.stroke_rounded_rect(
                br,
                b_sz * 0.25,
                b_sz * 0.25,
                ctx.accent.with_alpha(opacity),
                1.0,
            );
            let _ = ctx.draw.draw_icon(ctx.fonts, "terminal", br, b_sz * 0.68, ctx.accent.with_alpha(opacity));
        }

        if pinned {
            let star_r = Rect::new(rect.right() - ctx.s(12.0), rect.y - ctx.s(3.0), ctx.s(14.0), ctx.s(14.0));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "★",
                star_r,
                ui_font(ctx),
                ctx.s(11.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.accent.with_alpha(opacity),
            );
        }
    }
}

// ── Shared Helpers ───────────────────────────────────────────────────────────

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

fn wrap_index(idx: isize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        idx.rem_euclid(len as isize) as usize
    }
}

fn node_depth(trie: &qs_core::app_trie::AppTrie, mut node_id: usize) -> usize {
    let mut depth = 0;
    while let Some(p) = trie.nodes.get(node_id).and_then(|n| n.parent) {
        depth += 1;
        node_id = p;
    }
    depth
}

fn filtered_apps_with_pins(state: &ShellState, query: &str) -> Vec<AppEntry> {
    let raw = state.app_registry.search(query);
    if query.trim().is_empty() && !state.settings.pinned_apps.is_empty() {
        let mut pinned = Vec::new();
        let mut rest = Vec::new();
        for a in raw {
            if state.settings.pinned_apps.iter().any(|id| id == &a.id) {
                pinned.push(a.clone());
            } else {
                rest.push(a.clone());
            }
        }
        pinned.extend(rest);
        pinned
    } else {
        raw.into_iter().cloned().collect()
    }
}

fn set_launcher_style(state: &mut ShellState, style: LauncherStyle) {
    state.launcher_cfg.style = style.as_str().to_string();
    let _ = save_json(&state.paths.config_dir.join("launcher.json"), &state.launcher_cfg);
}

fn toggle_pin_app(state: &mut ShellState, app_id: &str) {
    if let Some(pos) = state.settings.pinned_apps.iter().position(|id| id == app_id) {
        state.settings.pinned_apps.remove(pos);
    } else {
        state.settings.pinned_apps.push(app_id.to_string());
    }
    let _ = save_json(&state.paths.cache_dir.join("settings.json"), &state.settings);
}

fn launch_with_action(state: &mut ShellState, app: &AppEntry, action_exec: Option<String>) {
    state.actions.push(ShellAction::LaunchApp {
        app: app.clone(),
        action_exec,
    });
}

fn execute_special_query(state: &mut ShellState, sp: &SpecialQuery) {
    match sp {
        SpecialQuery::Command { cmd, hold_terminal } => {
            if !cmd.is_empty() {
                state.actions.push(ShellAction::RunShellCommand {
                    command: cmd.clone(),
                    hold_terminal: *hold_terminal,
                });
            }
        }
        SpecialQuery::Math { expr, formatted } => {
            state.actions.push(ShellAction::CopyText(formatted.clone()));
            state.actions.push(ShellAction::Notify {
                title: "Calculator".into(),
                body: format!("{expr} = {formatted} (copied)"),
                critical: false,
            });
        }
    }
}

fn draw_special_banner(
    ctx: &mut UiCtx<'_>,
    rect: Rect,
    sp: &SpecialQuery,
    ink: Rgba,
    alpha: f32,
) -> bool {
    let chrome = theme_chrome(
        ctx.theme,
        ctx.colors,
        ctx.accent.with_alpha(0.16 * alpha),
        ctx.s(12.0),
    );
    let _ = qs_render::draw_chrome_frame(ctx.draw, rect, &chrome);

    let (badge, title, hint) = match sp {
        SpecialQuery::Command { cmd, hold_terminal } => (
            if *hold_terminal {
                "SHELL (HOLD TERMINAL)"
            } else {
                "SHELL COMMAND"
            },
            if cmd.is_empty() {
                "Type a command after !".to_string()
            } else {
                cmd.clone()
            },
            "Enter to run  ·  !! or Shift+Enter keeps PowerShell open".to_string(),
        ),
        SpecialQuery::Math { expr, formatted } => (
            "CALCULATOR",
            format!("= {formatted}"),
            format!("{expr}   ·   Enter or click to copy"),
        ),
    };

    let _ = ctx.draw.draw_text(
        ctx.fonts,
        badge,
        Rect::new(rect.x + ctx.s(14.0), rect.y + ctx.s(8.0), rect.w - ctx.s(28.0), ctx.s(16.0)),
        ui_font(ctx),
        ctx.s(10.5),
        FontWeight::Bold,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        ctx.accent.with_alpha(alpha),
    );
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        &title,
        Rect::new(rect.x + ctx.s(14.0), rect.y + ctx.s(26.0), rect.w - ctx.s(28.0), ctx.s(40.0)),
        mono_font(ctx),
        ctx.s(24.0),
        FontWeight::Bold,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        ink.with_alpha(alpha),
    );
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        &hint,
        Rect::new(rect.x + ctx.s(14.0), rect.bottom() - ctx.s(24.0), rect.w - ctx.s(28.0), ctx.s(18.0)),
        ui_font(ctx),
        ctx.s(11.0),
        FontWeight::Regular,
        false,
        TextAlign::CenterLeft,
        TextWrap::NoWrap,
        ink.with_alpha(0.68 * alpha),
    );

    ctx.input.clicked(rect)
}

// ── Trie Branch & Knot Drawing ───────────────────────────────────────────────

fn draw_trie_knot(
    draw: &DrawCtx,
    center: Point,
    radius: f32,
    style: TrieBranchStyle,
    color: Rgba,
    filled: bool,
) {
    match style {
        TrieBranchStyle::Organic => {
            if filled {
                draw.draw_circle(center, radius, color.with_alpha(0.25));
            }
            draw.stroke_circle(center, radius, color, 1.8);
        }
        TrieBranchStyle::Circuit => {
            let pts = [
                Point::new(center.x, center.y - radius),
                Point::new(center.x + radius, center.y),
                Point::new(center.x, center.y + radius),
                Point::new(center.x - radius, center.y),
            ];
            if filled {
                draw.fill_polygon(&pts, color.with_alpha(0.25));
            }
            draw.stroke_polygon(&pts, color, 1.8, true);
        }
        TrieBranchStyle::Chart => {
            let r = Rect::new(center.x - radius, center.y - radius, radius * 2.0, radius * 2.0);
            if filled {
                draw.fill_rect(r, color.with_alpha(0.25));
            }
            draw.stroke_rect(r, color, 1.6);
        }
        TrieBranchStyle::Constellation => {
            let r = radius * 1.15;
            draw.draw_line(Point::new(center.x - r, center.y), Point::new(center.x + r, center.y), color, 1.5);
            draw.draw_line(Point::new(center.x, center.y - r), Point::new(center.x, center.y + r), color, 1.5);
            draw.draw_circle(center, radius * 0.35, color);
        }
    }
}

fn draw_trie_branch_curve(
    draw: &DrawCtx,
    style: TrieBranchStyle,
    p0: Point,
    p1: Point,
    color: Rgba,
    width: f32,
    dashed: bool,
) {
    if dashed {
        let mid_x = p0.x + (p1.x - p0.x) * 0.45;
        super::draw_dashed_bezier(
            draw,
            p0,
            Point::new(mid_x, p0.y),
            Point::new(mid_x, p1.y),
            p1,
            color,
            width,
            10,
        );
        return;
    }
    match style {
        TrieBranchStyle::Organic => {
            let dx = (p1.x - p0.x) * 0.52;
            draw.draw_bezier(
                p0,
                Point::new(p0.x + dx, p0.y),
                Point::new(p1.x - dx, p1.y),
                p1,
                color,
                width,
            );
        }
        TrieBranchStyle::Circuit => {
            let dy = (p1.y - p0.y).abs();
            let elbow_x = (p0.x + dy * 0.42).min(p1.x - 16.0).max(p0.x + 8.0);
            draw.draw_line(p0, Point::new(elbow_x, p1.y), color, width);
            draw.draw_line(Point::new(elbow_x, p1.y), p1, color, width);
        }
        TrieBranchStyle::Chart => {
            let mid_x = p0.x + (p1.x - p0.x) * 0.38;
            draw.draw_line(p0, Point::new(mid_x, p0.y), color, width);
            draw.draw_line(Point::new(mid_x, p0.y), Point::new(mid_x, p1.y), color, width);
            draw.draw_line(Point::new(mid_x, p1.y), p1, color, width);
        }
        TrieBranchStyle::Constellation => {
            draw.draw_line(p0, p1, color, width);
        }
    }
}

// ── 18 Bespoke Dial Faces ────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn draw_dial_face(
    ctx: &mut UiCtx<'_>,
    face: DialFace,
    theme: ThemeId,
    c: Point,
    r: f32,
    turn_deg: f32,
    opacity: f32,
    now_secs: f64,
) {
    if r <= 8.0 || opacity <= 0.01 {
        return;
    }
    let accent = ctx.accent.with_alpha(opacity);
    let accent2 = ctx.accent2.with_alpha(opacity);
    let surf = ctx.colors.role("surface_container").with_alpha(0.92 * opacity);
    let surf_low = ctx.colors.role("surface_container_lowest").with_alpha(0.94 * opacity);
    let ink = ctx.colors.role("on_surface").with_alpha(opacity);
    let turn_rad = turn_deg.to_radians();

    match face {
        DialFace::Plain => {
            ctx.draw.draw_circle(c, r, surf);
            ctx.draw.stroke_circle(c, r, accent.with_alpha(0.65 * opacity), 2.0);
            ctx.draw.stroke_circle(c, r * 0.72, ink.with_alpha(0.18 * opacity), 1.0);
            draw_rotary_ticks(ctx.draw, c, r * 0.94, r * 0.88, 36, 3, turn_rad, ink.with_alpha(0.45 * opacity), 1.2);
            ctx.draw.draw_circle(c, r * 0.16, accent.with_alpha(0.25 * opacity));
        }
        DialFace::Hud => {
            ctx.draw.draw_circle(c, r, surf_low);
            ctx.draw.stroke_circle(c, r, accent, 2.2);
            ctx.draw.stroke_circle(c, r * 0.82, accent.with_alpha(0.45 * opacity), 1.0);
            ctx.draw.stroke_circle(c, r * 0.56, accent2.with_alpha(0.35 * opacity), 1.0);
            draw_rotary_ticks(ctx.draw, c, r * 0.96, r * 0.88, 72, 6, turn_rad, accent, 1.4);
            for k in 0..4 {
                let a = turn_rad + k as f32 * PI * 0.5;
                ctx.draw.draw_line(
                    Point::new(c.x + r * 0.2 * a.cos(), c.y + r * 0.2 * a.sin()),
                    Point::new(c.x + r * 0.54 * a.cos(), c.y + r * 0.54 * a.sin()),
                    accent.with_alpha(0.55 * opacity),
                    1.5,
                );
            }
        }
        DialFace::Reel => {
            // Magnetic tape reel with 3 spoked flanges
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(24, 26, 30).with_alpha(0.95 * opacity));
            ctx.draw.stroke_circle(c, r, accent, 2.0);
            ctx.draw.stroke_circle(c, r * 0.86, ink.with_alpha(0.25 * opacity), 8.0);
            for k in 0..3 {
                let a = turn_rad + k as f32 * TAU / 3.0;
                let hx = c.x + r * 0.54 * a.cos();
                let hy = c.y + r * 0.54 * a.sin();
                ctx.draw.draw_circle(Point::new(hx, hy), r * 0.2, surf_low);
                ctx.draw.stroke_circle(Point::new(hx, hy), r * 0.2, accent.with_alpha(0.65 * opacity), 1.5);
            }
            ctx.draw.draw_circle(c, r * 0.18, accent.with_alpha(0.28 * opacity));
            ctx.draw.stroke_circle(c, r * 0.18, accent, 1.8);
        }
        DialFace::Orrery => {
            // Planetary orrery with live planet positions
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(12, 16, 26).with_alpha(0.95 * opacity));
            ctx.draw.stroke_circle(c, r, accent, 1.8);
            let planets = Sky::planets(qs_themes::lore::DateTime::now_local());
            for (i, orbit_f) in [0.28f32, 0.44, 0.60, 0.76, 0.90].iter().enumerate() {
                ctx.draw.stroke_circle(c, r * orbit_f, ink.with_alpha(0.22 * opacity), 1.0);
                let lon_rad = planets
                    .get(i)
                    .map(|p| p.lon as f32)
                    .unwrap_or(i as f32 * 67.0)
                    .to_radians()
                    + turn_rad;
                let px = c.x + r * orbit_f * lon_rad.cos();
                let py = c.y + r * orbit_f * lon_rad.sin();
                ctx.draw.draw_circle(Point::new(px, py), 4.5 + (i % 2) as f32 * 2.0, if i % 2 == 0 { accent } else { accent2 });
            }
            ctx.draw.draw_circle(c, r * 0.11, Rgba::from_rgb_u8(245, 200, 95).with_alpha(opacity));
        }
        DialFace::Garden => {
            // Zen raked sand ripples + river stones
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(28, 30, 29).with_alpha(0.92 * opacity));
            for k in 1..=8 {
                let rf = r * (0.18 + k as f32 * 0.095);
                ctx.draw.stroke_circle(c, rf, ink.with_alpha(0.18 * opacity), 1.2);
            }
            for (ang, dist, sr) in [(0.4f32, 0.48f32, 16.0f32), (2.5, 0.62, 12.0), (-1.1, 0.42, 10.0)] {
                let a = ang + turn_rad;
                ctx.draw.draw_circle(
                    Point::new(c.x + r * dist * a.cos(), c.y + r * dist * a.sin()),
                    sr,
                    Rgba::from_rgb_u8(70, 74, 72).with_alpha(opacity),
                );
            }
            ctx.draw.stroke_circle(c, r, accent.with_alpha(0.55 * opacity), 1.5);
        }
        DialFace::Luopan => {
            // Lacquer rim + gilded plate + 24 mountains & trigrams
            let lacquer = Rgba::from_rgb_u8(42, 20, 10).with_alpha(0.96 * opacity);
            let gold = Rgba::from_rgb_u8(218, 178, 86).with_alpha(0.94 * opacity);
            let dark_ink = Rgba::from_rgb_u8(29, 19, 10).with_alpha(opacity);
            let vermilion = Rgba::from_rgb_u8(179, 38, 30).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, lacquer);
            ctx.draw.draw_circle(c, r * 0.94, gold);
            for f in [0.82, 0.68, 0.50] {
                ctx.draw.stroke_circle(c, r * f, dark_ink, 1.2);
            }
            draw_rotary_ticks(ctx.draw, c, r * 0.94, r * 0.82, 24, 3, turn_rad, dark_ink, 1.1);
            draw_rotary_ticks(ctx.draw, c, r * 0.82, r * 0.68, 8, 1, turn_rad, vermilion, 1.5);
            let shichen = Xian::shichen(qs_themes::lore::DateTime::now_local());
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &shichen.zh,
                Rect::new(c.x - r * 0.35, c.y - 16.0, r * 0.7, 32.0),
                display_font(ctx),
                12.0,
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                dark_ink,
            );
            ctx.draw.draw_line(
                Point::new(c.x, c.y - r * 0.25),
                Point::new(c.x, c.y + r * 0.25),
                vermilion,
                2.5,
            );
        }
        DialFace::Neon => {
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(10, 12, 20).with_alpha(0.95 * opacity));
            ctx.draw.stroke_circle(c, r, accent.with_alpha(0.35 * opacity), 7.0);
            ctx.draw.stroke_circle(c, r, accent, 2.2);
            ctx.draw.stroke_circle(c, r * 0.78, accent2, 2.0);
            for k in 0..6 {
                let start = (turn_deg + k as f32 * 60.0) % 360.0;
                ctx.draw.draw_arc(c, r * 0.62, r * 0.62, start, 34.0, accent, 3.0);
            }
            draw_rotary_ticks(ctx.draw, c, r * 0.92, r * 0.84, 36, 3, turn_rad, accent2, 1.5);
        }
        DialFace::Enso => {
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(20, 19, 18).with_alpha(0.9 * opacity));
            let kintsugi = Rgba::from_rgb_u8(212, 174, 88).with_alpha(opacity);
            ctx.draw.draw_arc(c, r * 0.88, r * 0.88, turn_deg - 20.0, 315.0, ink, 14.0);
            ctx.draw.draw_arc(c, r * 0.89, r * 0.89, turn_deg + 10.0, 260.0, ink.with_alpha(0.45 * opacity), 22.0);
            ctx.draw.draw_line(
                Point::new(c.x + r * 0.74 * turn_rad.cos(), c.y + r * 0.74 * turn_rad.sin()),
                Point::new(c.x + r * 0.95 * turn_rad.cos(), c.y + r * 0.95 * turn_rad.sin()),
                kintsugi,
                2.5,
            );
        }
        DialFace::Sunburst => {
            let brass = Rgba::from_rgb_u8(214, 172, 92).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(18, 17, 22).with_alpha(0.96 * opacity));
            for k in 0..24 {
                let a = turn_rad + k as f32 * TAU / 24.0;
                let inner = if k % 2 == 0 { 0.25 } else { 0.45 };
                ctx.draw.draw_line(
                    Point::new(c.x + r * inner * a.cos(), c.y + r * inner * a.sin()),
                    Point::new(c.x + r * 0.92 * a.cos(), c.y + r * 0.92 * a.sin()),
                    brass.with_alpha(if k % 2 == 0 { 0.85 } else { 0.35 } * opacity),
                    if k % 2 == 0 { 2.2 } else { 1.0 },
                );
            }
            ctx.draw.stroke_circle(c, r, brass, 2.5);
            ctx.draw.stroke_circle(c, r * 0.94, brass.with_alpha(0.5 * opacity), 1.2);
        }
        DialFace::Rose => {
            // Cathedral rose window with 12 pointed lancets
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(16, 14, 20).with_alpha(0.96 * opacity));
            let stone = Rgba::from_rgb_u8(140, 134, 128).with_alpha(0.85 * opacity);
            let cols = [accent, accent2, Rgba::from_rgb_u8(170, 52, 68), Rgba::from_rgb_u8(62, 114, 176)];
            for k in 0..12 {
                let a = turn_rad + k as f32 * TAU / 12.0;
                let px = c.x + r * 0.62 * a.cos();
                let py = c.y + r * 0.62 * a.sin();
                let glass = cols[k % cols.len()].with_alpha(0.45 * opacity);
                ctx.draw.draw_circle(Point::new(px, py), r * 0.14, glass);
                ctx.draw.stroke_circle(Point::new(px, py), r * 0.14, stone, 1.5);
                ctx.draw.draw_line(
                    c,
                    Point::new(c.x + r * 0.92 * a.cos(), c.y + r * 0.92 * a.sin()),
                    stone,
                    1.6,
                );
            }
            ctx.draw.stroke_circle(c, r, stone, 3.0);
            ctx.draw.stroke_circle(c, r * 0.34, stone, 2.0);
        }
        DialFace::Phone => {
            // Rotary telephone dial with 10 finger holes
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(232, 224, 206).with_alpha(0.95 * opacity));
            let ink_p = Rgba::from_rgb_u8(28, 26, 23).with_alpha(opacity);
            ctx.draw.stroke_circle(c, r, ink_p, 2.5);
            ctx.draw.draw_circle(c, r * 0.88, Rgba::from_rgb_u8(28, 26, 23).with_alpha(0.14 * opacity));
            for k in 0..10 {
                let a = turn_rad + (-70.0 + k as f32 * 25.0).to_radians();
                let hx = c.x + r * 0.68 * a.cos();
                let hy = c.y + r * 0.68 * a.sin();
                ctx.draw.draw_circle(Point::new(hx, hy), r * 0.11, surf_low);
                ctx.draw.stroke_circle(Point::new(hx, hy), r * 0.11, ink_p, 1.4);
            }
            // Finger stop hook at 4 o'clock
            let stop_a = 28.0f32.to_radians();
            ctx.draw.draw_line(
                Point::new(c.x + r * 0.55 * stop_a.cos(), c.y + r * 0.55 * stop_a.sin()),
                Point::new(c.x + r * 0.96 * stop_a.cos(), c.y + r * 0.96 * stop_a.sin()),
                accent,
                4.0,
            );
        }
        DialFace::Valve => {
            // Vault steel handwheel with 5 spokes & brass rivets
            let steel = Rgba::from_rgb_u8(54, 58, 62).with_alpha(0.96 * opacity);
            let brass = Rgba::from_rgb_u8(204, 152, 68).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, surf_low);
            ctx.draw.stroke_circle(c, r * 0.88, steel, 16.0);
            ctx.draw.stroke_circle(c, r * 0.88, brass.with_alpha(0.65 * opacity), 2.0);
            for k in 0..5 {
                let a = turn_rad + k as f32 * TAU / 5.0;
                ctx.draw.draw_line(
                    c,
                    Point::new(c.x + r * 0.86 * a.cos(), c.y + r * 0.86 * a.sin()),
                    steel,
                    12.0,
                );
                let rx = c.x + r * 0.88 * a.cos();
                let ry = c.y + r * 0.88 * a.sin();
                ctx.draw.draw_circle(Point::new(rx, ry), 4.0, brass);
            }
            ctx.draw.draw_circle(c, r * 0.22, brass);
        }
        DialFace::Astrolabe => {
            let brass = Rgba::from_rgb_u8(204, 168, 92).with_alpha(opacity);
            let enamel = Rgba::from_rgb_u8(16, 22, 34).with_alpha(0.96 * opacity);
            ctx.draw.draw_circle(c, r, enamel);
            ctx.draw.stroke_circle(c, r, brass, 3.0);
            ctx.draw.stroke_circle(c, r * 0.88, brass.with_alpha(0.75 * opacity), 1.4);
            draw_rotary_ticks(ctx.draw, c, r * 0.98, r * 0.88, 72, 6, turn_rad, brass, 1.2);
            // Off-center ecliptic ring
            let off_r = r * 0.16;
            let ecl_c = Point::new(c.x + off_r * turn_rad.cos(), c.y + off_r * turn_rad.sin());
            ctx.draw.stroke_circle(ecl_c, r * 0.54, brass, 2.4);
            ctx.draw.stroke_circle(c, r * 0.62, brass.with_alpha(0.35 * opacity), 1.0);
        }
        DialFace::Sonar => {
            let phos = Rgba::from_rgb_u8(84, 232, 206).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(8, 22, 28).with_alpha(0.95 * opacity));
            for f in [0.25, 0.5, 0.75, 1.0] {
                ctx.draw.stroke_circle(c, r * f, phos.with_alpha(0.32 * opacity), 1.1);
            }
            let sweep_deg = ((now_secs * 55.0) % 360.0) as f32;
            ctx.draw.draw_arc(c, r * 0.95, r * 0.95, sweep_deg, 38.0, phos.with_alpha(0.45 * opacity), 8.0);
            let sr = sweep_deg.to_radians();
            ctx.draw.draw_line(
                c,
                Point::new(c.x + r * 0.96 * sr.cos(), c.y + r * 0.96 * sr.sin()),
                phos,
                2.0,
            );
            draw_rotary_ticks(ctx.draw, c, r * 0.98, r * 0.91, 36, 3, turn_rad, phos.with_alpha(0.7 * opacity), 1.2);
        }
        DialFace::Konark => {
            let gold = Rgba::from_rgb_u8(218, 174, 82).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(28, 18, 14).with_alpha(0.96 * opacity));
            ctx.draw.stroke_circle(c, r, gold, 3.0);
            ctx.draw.stroke_circle(c, r * 0.84, gold.with_alpha(0.6 * opacity), 1.5);
            for k in 0..8 {
                let a = turn_rad + k as f32 * TAU / 8.0;
                ctx.draw.draw_line(
                    c,
                    Point::new(c.x + r * 0.84 * a.cos(), c.y + r * 0.84 * a.sin()),
                    gold,
                    4.5,
                );
                let a_sub = a + TAU / 16.0;
                ctx.draw.draw_line(
                    c,
                    Point::new(c.x + r * 0.84 * a_sub.cos(), c.y + r * 0.84 * a_sub.sin()),
                    gold.with_alpha(0.65 * opacity),
                    1.6,
                );
            }
            ctx.draw.draw_circle(c, r * 0.22, gold);
        }
        DialFace::Shield => {
            let tinc = Heraldry::tincture_of(ctx.accent);
            let field = Rgba::from_hsla(tinc.h, tinc.sat, 0.36, 0.94 * opacity);
            let metal = Rgba::from_rgb_u8(232, 224, 208).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, field);
            // Cross/chief ordinary
            ctx.draw.draw_line(
                Point::new(c.x - r * turn_rad.cos(), c.y - r * turn_rad.sin()),
                Point::new(c.x + r * turn_rad.cos(), c.y + r * turn_rad.sin()),
                metal,
                r * 0.14,
            );
            ctx.draw.draw_line(
                Point::new(c.x + r * turn_rad.sin(), c.y - r * turn_rad.cos()),
                Point::new(c.x - r * turn_rad.sin(), c.y + r * turn_rad.cos()),
                metal,
                r * 0.14,
            );
            ctx.draw.stroke_circle(c, r, Rgba::from_rgb_u8(168, 174, 182).with_alpha(opacity), 5.0);
            ctx.draw.draw_circle(c, r * 0.2, Rgba::from_rgb_u8(168, 174, 182).with_alpha(opacity));
        }
        DialFace::Tsuba => {
            // Iron tsuba + gold inlay + two hitsu-ana cutouts + crimson brush feel
            let iron = Rgba::from_rgb_u8(42, 36, 38).with_alpha(0.96 * opacity);
            let gold = Rgba::from_rgb_u8(201, 165, 92).with_alpha(opacity);
            ctx.draw.draw_circle(c, r, iron);
            ctx.draw.stroke_circle(c, r - 4.0, Rgba::from_rgb_u8(14, 10, 11).with_alpha(opacity), 8.0);
            ctx.draw.stroke_circle(c, r * 0.85, gold.with_alpha(0.65 * opacity), 1.6);
            for sign in [-1.0f32, 1.0] {
                let a = turn_rad + sign * PI * 0.5;
                let hx = c.x + r * 0.45 * a.cos();
                let hy = c.y + r * 0.45 * a.sin();
                ctx.draw.draw_circle(Point::new(hx, hy), r * 0.13, Rgba::from_rgb_u8(12, 10, 12).with_alpha(opacity));
                ctx.draw.stroke_circle(Point::new(hx, hy), r * 0.13, gold.with_alpha(0.45 * opacity), 1.2);
            }
            ctx.draw.stroke_circle(c, r * 0.16, gold, 1.5);
        }
        DialFace::Circle => {
            // Summoning circle with hexagram + sigil rings
            ctx.draw.draw_circle(c, r, Rgba::from_rgb_u8(15, 11, 22).with_alpha(0.96 * opacity));
            ctx.draw.stroke_circle(c, r, accent, 2.0);
            ctx.draw.stroke_circle(c, r * 0.86, accent.with_alpha(0.75 * opacity), 1.2);
            ctx.draw.stroke_circle(c, r * 0.68, accent2.with_alpha(0.6 * opacity), 1.2);
            for offset in [0.0f32, PI / 3.0] {
                let pts: Vec<Point> = (0..3)
                    .map(|k| {
                        let a = turn_rad + offset + k as f32 * TAU / 3.0;
                        Point::new(c.x + r * 0.68 * a.cos(), c.y + r * 0.68 * a.sin())
                    })
                    .collect();
                ctx.draw.stroke_polygon(&pts, accent.with_alpha(0.75 * opacity), 1.5, true);
            }
        }
    }
    let _ = theme;
}

fn draw_rotary_ticks(
    draw: &DrawCtx,
    c: Point,
    r_outer: f32,
    r_inner: f32,
    count: usize,
    major_every: usize,
    turn_rad: f32,
    color: Rgba,
    width: f32,
) {
    for i in 0..count {
        let a = turn_rad + (i as f32 / count as f32) * TAU;
        let ri = if major_every > 0 && i % major_every == 0 {
            r_inner - (r_outer - r_inner) * 0.45
        } else {
            r_inner
        };
        draw.draw_line(
            Point::new(c.x + ri * a.cos(), c.y + ri * a.sin()),
            Point::new(c.x + r_outer * a.cos(), c.y + r_outer * a.sin()),
            color,
            width,
        );
    }
}

// ── Windows Shell App Icon Extraction ────────────────────────────────────────

fn extract_app_icon_bmp(path_or_exec: &str) -> Option<Vec<u8>> {
    let trimmed = path_or_exec.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.starts_with("ms-") {
        return None;
    }
    let wide: Vec<u16> = trimmed.encode_utf16().chain(Some(0)).collect();
    let mut sfi = SHFILEINFOW::default();
    let flags = if Path::new(trimmed).exists() {
        SHGFI_ICON | SHGFI_LARGEICON
    } else {
        SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES
    };
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if ok == 0 || sfi.hIcon.is_invalid() {
        return None;
    }
    let bmp = hicon_to_bmp_bytes(sfi.hIcon);
    unsafe {
        let _ = DestroyIcon(sfi.hIcon);
    }
    bmp
}

fn hicon_to_bmp_bytes(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(hicon, &mut info).ok()? };
    let hbm_color = info.hbmColor;
    let hbm_mask = info.hbmMask;

    let result = (|| {
        if hbm_color.is_invalid() {
            return None;
        }
        let mut bm = BITMAP::default();
        if unsafe {
            GetObjectW(
                hbm_color.into(),
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut _ as *mut _),
            )
        } == 0
        {
            return None;
        }
        let w = bm.bmWidth.max(1) as u32;
        let h = bm.bmHeight.max(1) as u32;
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let lines = unsafe {
            GetDIBits(
                dc,
                hbm_color,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
        if !has_alpha && !hbm_mask.is_invalid() {
            let mut mask = vec![0u8; (w * h * 4) as usize];
            let mask_lines = unsafe {
                GetDIBits(
                    dc,
                    hbm_mask,
                    0,
                    h,
                    Some(mask.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            };
            if mask_lines != 0 {
                for (px, m) in bgra.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                    // Mask is 0 where opaque, 255 where transparent
                    px[3] = if m[0] == 0 { 255 } else { 0 };
                }
            } else {
                for px in bgra.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }
        unsafe {
            let _ = DeleteDC(dc);
        }
        if lines == 0 {
            return None;
        }
        // Encode 32-bpp BGRA top-down BMP
        let total = 54 + bgra.len();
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
        out.extend_from_slice(&bgra);
        Some(out)
    })();

    unsafe {
        if !hbm_color.is_invalid() {
            let _ = DeleteObject(hbm_color.into());
        }
        if !hbm_mask.is_invalid() {
            let _ = DeleteObject(hbm_mask.into());
        }
    }
    result
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn dial_face_covers_all_18_themes_uniquely() {
        let mut seen = HashSet::new();
        for theme in ThemeId::ALL {
            let face = DialFace::for_theme(theme);
            assert!(seen.insert(face), "duplicate DialFace for {theme:?}");
            assert!(!face.label().is_empty());
        }
        assert_eq!(seen.len(), 18);
        assert_eq!(DialFace::ALL.len(), 18);
    }

    #[test]
    fn launcher_style_and_trie_branch_style_mappings() {
        assert_eq!(LauncherStyle::Dial.cycle(), LauncherStyle::Trie);
        assert_eq!(LauncherStyle::Trie.cycle(), LauncherStyle::Catalogue);
        assert_eq!(LauncherStyle::Catalogue.cycle(), LauncherStyle::Dial);
        assert_eq!(LauncherStyle::from_str("dial"), LauncherStyle::Dial);
        assert_eq!(LauncherStyle::from_str("catalogue"), LauncherStyle::Catalogue);
        assert_eq!(LauncherStyle::from_str("unknown"), LauncherStyle::Trie);

        assert_eq!(TrieBranchStyle::for_theme(ThemeId::Cyberpunk), TrieBranchStyle::Circuit);
        assert_eq!(TrieBranchStyle::for_theme(ThemeId::Gothic), TrieBranchStyle::Chart);
        assert_eq!(TrieBranchStyle::for_theme(ThemeId::Cosmos), TrieBranchStyle::Constellation);
        assert_eq!(TrieBranchStyle::for_theme(ThemeId::Sekiro), TrieBranchStyle::Organic);
    }

    #[test]
    fn math_evaluator_and_special_queries() {
        assert_eq!(evaluate_math("2 + 3 * 4"), Some(14.0));
        assert_eq!(evaluate_math("(1920 - 160) / 2"), Some(880.0));
        assert_eq!(evaluate_math("2 ^ 10"), Some(1024.0));
        assert!((evaluate_math("sqrt(144) + pow(2, 3)").unwrap() - 20.0).abs() < 1e-9);
        assert_eq!(evaluate_math("10 / 0"), None);
        assert_eq!(evaluate_math("not math"), None);
        assert_eq!(format_math_result(14.0), "14");
        assert_eq!(format_math_result(3.5), "3.5");

        assert_eq!(
            parse_special_query("=2+2", false),
            Some(SpecialQuery::Math {
                expr: "2+2".into(),
                formatted: "4".into()
            })
        );
        assert_eq!(
            parse_special_query("!dir", false),
            Some(SpecialQuery::Command {
                cmd: "dir".into(),
                hold_terminal: false
            })
        );
        assert_eq!(
            parse_special_query("!!ipconfig", false),
            Some(SpecialQuery::Command {
                cmd: "ipconfig".into(),
                hold_terminal: true
            })
        );
    }

    #[test]
    fn catalogue_category_filtering_and_wrap_index() {
        let app_dev = AppEntry {
            id: "vscode".into(),
            name: "Visual Studio Code".into(),
            exec: "code.exe".into(),
            workdir: String::new(),
            icon_path: String::new(),
            generic_name: "Code Editor".into(),
            comment: String::new(),
            keywords: vec!["ide".into()],
            categories: vec!["Development".into()],
            terminal: false,
            actions: vec![],
        };
        let app_game = AppEntry {
            id: "steam-game".into(),
            name: "Hades".into(),
            exec: "hades.exe".into(),
            workdir: String::new(),
            icon_path: String::new(),
            generic_name: "Game".into(),
            comment: String::new(),
            keywords: vec![],
            categories: vec!["Game".into()],
            terminal: false,
            actions: vec![],
        };
        let pins = vec!["vscode".to_string()];
        assert!(CatalogueCategory::All.matches(&app_dev, &pins));
        assert!(CatalogueCategory::Pinned.matches(&app_dev, &pins));
        assert!(!CatalogueCategory::Pinned.matches(&app_game, &pins));
        assert!(CatalogueCategory::Dev.matches(&app_dev, &pins));
        assert!(!CatalogueCategory::Dev.matches(&app_game, &pins));
        assert!(CatalogueCategory::Games.matches(&app_game, &pins));

        assert_eq!(wrap_index(-1, 5), 4);
        assert_eq!(wrap_index(5, 5), 0);
        assert_eq!(wrap_index(0, 0), 0);
    }
}
