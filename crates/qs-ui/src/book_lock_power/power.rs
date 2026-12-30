// SPDX-License-Identifier: GPL-3.0-or-later
//! 18-theme PowerMenuView (`POWER_SCENES`), GPU shader grades/warps (`power_grade.hlsl`,
//! `power_ink.hlsl`, `power_warp.hlsl` + theme scene shaders), keyboard navigation, and
//! hold/click confirmation safety countdown for Lock, Sleep, Hibernate, Log Off, Restart, Shutdown.

use super::ShaderSurfacePool;
use crate::kit::{draw_button, draw_progress_bar, format_uptime, theme_chrome, UiCtx};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::{ease_in_out_cubic, ease_out_cubic};
use qs_core::color::Rgba;
use qs_render::{FontWeight, Rect, TextAlign, TextWrap};
use qs_sys::input_power::PowerAction;
use qs_themes::lore::{
    current_hostname, current_username, Deco, Deep, Deva, Gothic, Hex, Neon, Press, Shinobi, Sky,
    Wabi, War, Waste, Xian,
};
use qs_themes::{
    accent2_of, accent_of, power_scene, theme_for, PowerActionId, PowerRiteMessage,
    PowerSceneSpec, ThemeId,
};

// ── HLSL Constant Buffer Structs ─────────────────────────────────────────────

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerGradeUniforms {
    shadow_color: [f32; 4],
    light_color: [f32; 4],
    tint_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    amount: f32,
    saturation: f32,
    brightness: f32,
    contrast: f32,
    duo: f32,
    tint: f32,
    vignette: f32,
    scan: f32,
    scan_px: f32,
    grain: f32,
    time: f32,
    opacity: f32,
    _pad0: f32,
    _pad1: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerInkUniforms {
    ink_color: [f32; 4],
    mist_color: [f32; 4],
    gold_color: [f32; 4],
    mote_color: [f32; 4],
    origin: [f32; 2],
    item_width: f32,
    item_height: f32,
    amount: f32,
    dissolve: f32,
    time: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerWarpUniforms {
    glow_color: [f32; 4],
    center: [f32; 2],
    item_width: f32,
    item_height: f32,
    progress: f32,
    opacity: f32,
    _pad0: f32,
    _pad1: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerBackdropUniforms {
    tint_color: [f32; 4],
    dot_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    grid_size: f32,
    dot_alpha: f32,
    scan_alpha: f32,
    tint_alpha: f32,
    vignette: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerSpaceUniforms {
    base_color: [f32; 4],
    tint_a: [f32; 4],
    tint_b: [f32; 4],
    item_width: f32,
    item_height: f32,
    time: f32,
    nebula: f32,
    opacity: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerAshinaUniforms {
    moon_color: [f32; 4],
    blood_color: [f32; 4],
    moon_pos: [f32; 2],
    item_width: f32,
    item_height: f32,
    moon_r: f32,
    night: f32,
    death: f32,
    hurt: f32,
    flash: f32,
    opacity: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerSusukiUniforms {
    stalk_color: [f32; 4],
    plume_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    time: f32,
    rise: f32,
    wind: f32,
    gust: f32,
    unit: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PowerGlassUniforms {
    glass_a: [f32; 4],
    glass_b: [f32; 4],
    glass_c: [f32; 4],
    glass_d: [f32; 4],
    stone_color: [f32; 4],
    candle_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    light: f32,
    line_scale: f32,
    opacity: f32,
    _pad: [f32; 3],
}

// ── Action Mapping ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerPhase {
    Intro,
    Open,
    Rite,
    Closing,
}

#[derive(Debug, Clone)]
pub struct ResolvedPowerItem {
    pub index: usize,
    pub action: PowerAction,
    pub title: &'static str,
    pub symbol: &'static str,
    pub gloss: &'static str,
    pub icon: &'static str,
    pub key_hint: &'static str,
    pub quick: bool,
}

pub fn build_power_items(spec: &PowerSceneSpec) -> Vec<ResolvedPowerItem> {
    let mut items = Vec::with_capacity(6);
    for (idx, a) in spec.actions.iter().enumerate() {
        let (action, key_hint) = match a.id {
            PowerActionId::Lock => (PowerAction::Lock, "L"),
            PowerActionId::Sleep => (PowerAction::Sleep, "S"),
            PowerActionId::Logout => (PowerAction::LogOff, "O"),
            PowerActionId::Reboot => (PowerAction::Restart, "R"),
            PowerActionId::Poweroff => (PowerAction::Shutdown, "P"),
        };
        items.push(ResolvedPowerItem {
            index: idx,
            action,
            title: a.title,
            symbol: a.symbol,
            gloss: a.gloss,
            icon: a.icon,
            key_hint,
            quick: a.quick,
        });
    }
    // 6th action: Windows Hibernate
    let (h_title, h_sym, h_gloss) = match spec.theme {
        ThemeId::Hud => ("HIBERNATE", "H", "Save session to disk and power down."),
        ThemeId::Terminal => ("hibernate", "H", "shutdown /h"),
        ThemeId::Cosmos => ("STASIS", "H", "deep stasis · hibernate"),
        ThemeId::Xianxia => ("Deep slumber", "蛰", "Hibernate"),
        ThemeId::Cyberpunk => ("HIBERNATE", "冬眠", "冬眠"),
        ThemeId::ArtDeco => ("DEEP STORAGE", "VI", "hibernate"),
        ThemeId::Grimoire => ("The Star", "XVII", "sleep beneath the earth · hibernate"),
        _ => ("Hibernate", "H", "Save state to disk"),
    };
    items.push(ResolvedPowerItem {
        index: 5,
        action: PowerAction::Hibernate,
        title: h_title,
        symbol: h_sym,
        gloss: h_gloss,
        icon: "bedtime",
        key_hint: "H",
        quick: true,
    });
    items
}

fn grade_preset_for_theme(theme: ThemeId, accent: Rgba, accent2: Rgba) -> (Rgba, Rgba, Rgba, f32, f32, f32, f32, f32, f32, f32, f32) {
    // Returns (shadow, light, tint, sat, bright, contrast, duo, tint_amt, vig, scan, grain)
    match theme {
        ThemeId::Hud => (
            Rgba::from_rgb_u8(8, 10, 18),
            accent,
            accent,
            0.12,
            0.36,
            1.05,
            0.0,
            0.08,
            0.55,
            0.22,
            0.05,
        ),
        ThemeId::Terminal => (
            Rgba::from_rgb_u8(4, 10, 6),
            accent,
            accent,
            0.08,
            0.30,
            1.15,
            0.42,
            0.14,
            0.65,
            0.32,
            0.08,
        ),
        ThemeId::Cosmos => (
            Rgba::from_rgb_u8(6, 8, 22),
            accent2,
            accent,
            0.45,
            0.38,
            1.10,
            0.25,
            0.12,
            0.68,
            0.0,
            0.04,
        ),
        ThemeId::Cyberpunk => (
            Rgba::from_rgb_u8(8, 6, 20),
            accent,
            accent2,
            0.75,
            0.40,
            1.20,
            0.45,
            0.15,
            0.62,
            0.16,
            0.10,
        ),
        ThemeId::Wabisabi | ThemeId::Newspaper => (
            Rgba::from_rgb_u8(36, 30, 24),
            Rgba::from_rgb_u8(232, 224, 206),
            accent,
            0.28,
            0.55,
            0.96,
            0.42,
            0.12,
            0.52,
            0.0,
            0.14,
        ),
        ThemeId::ArtDeco => (
            Rgba::from_rgb_u8(10, 9, 12),
            Rgba::from_rgb_u8(224, 180, 84),
            accent,
            0.18,
            0.34,
            1.22,
            0.55,
            0.10,
            0.70,
            0.0,
            0.08,
        ),
        ThemeId::Gothic => (
            Rgba::from_rgb_u8(12, 8, 18),
            accent,
            accent2,
            0.50,
            0.36,
            1.15,
            0.38,
            0.14,
            0.72,
            0.0,
            0.06,
        ),
        ThemeId::Wasteland => (
            Rgba::from_rgb_u8(26, 20, 14),
            Rgba::from_rgb_u8(212, 166, 82),
            accent,
            0.25,
            0.42,
            1.18,
            0.50,
            0.16,
            0.65,
            0.12,
            0.18,
        ),
        ThemeId::Abyss => (
            Rgba::from_rgb_u8(4, 16, 26),
            accent2,
            accent,
            0.38,
            0.34,
            1.12,
            0.55,
            0.20,
            0.74,
            0.0,
            0.05,
        ),
        ThemeId::Grimoire => (
            Rgba::from_rgb_u8(10, 6, 12),
            accent,
            accent2,
            0.22,
            0.32,
            1.18,
            0.48,
            0.12,
            0.76,
            0.0,
            0.10,
        ),
        _ => (
            Rgba::from_rgb_u8(10, 12, 18),
            accent,
            accent2,
            0.42,
            0.42,
            1.04,
            0.15,
            0.10,
            0.56,
            0.0,
            0.04,
        ),
    }
}

// ── PowerMenuView ────────────────────────────────────────────────────────────

pub struct PowerMenuView {
    phase: PowerPhase,
    current: isize,
    chosen: Option<usize>,
    intro: f32,
    rite: f32,
    time: f32,
    was_open: bool,
    hold_idx: Option<usize>,
    hold_time: f32,
}

impl Default for PowerMenuView {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerMenuView {
    pub fn new() -> Self {
        Self {
            phase: PowerPhase::Open,
            current: 0,
            chosen: None,
            intro: 1.0,
            rite: 0.0,
            time: 0.0,
            was_open: false,
            hold_idx: None,
            hold_time: 0.0,
        }
    }

    pub fn phase(&self) -> PowerPhase {
        self.phase
    }

    pub fn selected_index(&self) -> isize {
        self.current
    }

    pub fn chosen_index(&self) -> Option<usize> {
        self.chosen
    }

    pub fn is_animating(&self) -> bool {
        self.phase != PowerPhase::Open || self.hold_idx.is_some()
    }

    pub fn trigger_action(&mut self, idx: usize) {
        if idx < 6 {
            self.current = idx as isize;
            self.chosen = Some(idx);
            self.rite = 0.0;
            self.phase = PowerPhase::Rite;
        }
    }

    pub fn cancel_rite(&mut self) {
        if self.phase == PowerPhase::Rite {
            self.phase = PowerPhase::Open;
            self.chosen = None;
            self.rite = 0.0;
        }
    }

    fn dispatch_action(state: &mut ShellState, item: &ResolvedPowerItem) {
        state.actions.push(ShellAction::ClosePanel(PanelId::PowerMenu));
        match item.action {
            PowerAction::Lock => {
                state.actions.push(ShellAction::OpenPanel(PanelId::LockScreen));
            }
            PowerAction::Sleep | PowerAction::Hibernate => {
                state.actions.push(ShellAction::ExecutePower(item.action));
            }
            PowerAction::LogOff | PowerAction::Restart | PowerAction::Shutdown => {
                state.actions.push(ShellAction::ExecutePower(item.action));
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
        let theme = state.active_theme_id();
        let spec = power_scene(theme);
        let items = build_power_items(spec);

        let is_open = state.is_open(PanelId::PowerMenu);
        if is_open && !self.was_open {
            self.phase = PowerPhase::Intro;
            self.intro = 0.0;
            self.rite = 0.0;
            self.chosen = None;
            self.current = spec.default_current as isize;
            if self.current < 0 {
                self.current = 0;
            }
        } else if !is_open && !self.was_open {
            // Direct smoke/headless render
            self.intro = 1.0;
            if self.phase == PowerPhase::Closing {
                self.phase = PowerPhase::Open;
            }
        }
        self.was_open = is_open;

        let dt = ctx.input.dt.clamp(0.001, 0.05);
        self.time += dt;

        match self.phase {
            PowerPhase::Intro => {
                let dur = (spec.intro_ms.max(200) as f32) / 1000.0;
                self.intro = (self.intro + dt / dur).min(1.0);
                if self.intro >= 1.0 {
                    self.phase = PowerPhase::Open;
                }
            }
            PowerPhase::Open => {}
            PowerPhase::Rite => {
                if let Some(cidx) = self.chosen {
                    let item = &items[cidx];
                    let dur_ms = if item.quick {
                        spec.quick_ms.max(120)
                    } else {
                        spec.rite_ms.max(800)
                    };
                    let speed_mult = if self.hold_idx == Some(cidx) && ctx.input.left_down {
                        2.5
                    } else {
                        1.0
                    };
                    self.rite = (self.rite + (dt * speed_mult) / (dur_ms as f32 / 1000.0)).min(1.0);
                    if self.rite >= 1.0 {
                        Self::dispatch_action(state, item);
                        self.phase = PowerPhase::Open;
                        self.chosen = None;
                        self.rite = 0.0;
                        return;
                    }
                } else {
                    self.phase = PowerPhase::Open;
                }
            }
            PowerPhase::Closing => {
                let dur = (spec.outro_ms.max(140) as f32) / 1000.0;
                self.intro = (self.intro - dt / dur).max(0.0);
                if self.intro <= 0.0 {
                    self.phase = PowerPhase::Open;
                    state.actions.push(ShellAction::ClosePanel(PanelId::PowerMenu));
                    return;
                }
            }
        }

        // Keyboard Navigation
        let n = items.len() as isize;
        if ctx.input.key_pressed(0x1B) {
            if self.phase == PowerPhase::Rite {
                self.cancel_rite();
            } else {
                self.phase = PowerPhase::Closing;
            }
        } else if self.phase == PowerPhase::Intro || self.phase == PowerPhase::Open {
            if ctx.input.key_pressed(0x26)
                || ctx.input.key_pressed(0x25)
                || (ctx.input.key_pressed(0x09) && ctx.input.shift)
            {
                self.current = if self.current <= 0 { n - 1 } else { self.current - 1 };
            } else if ctx.input.key_pressed(0x28)
                || ctx.input.key_pressed(0x27)
                || (ctx.input.key_pressed(0x09) && !ctx.input.shift)
            {
                self.current = (self.current + 1) % n;
            } else if ctx.input.key_pressed(0x24) {
                self.current = 0;
            } else if ctx.input.key_pressed(0x23) {
                self.current = n - 1;
            } else if ctx.input.key_pressed(0x0D) || ctx.input.key_pressed(0x20) {
                if self.current >= 0 && (self.current as usize) < items.len() {
                    self.trigger_action(self.current as usize);
                }
            } else {
                for idx in 0..6u16 {
                    if ctx.input.key_pressed(0x31 + idx) {
                        self.trigger_action(idx as usize);
                        break;
                    }
                }
                if !ctx.input.ctrl && !ctx.input.alt {
                    let shortcuts = [
                        (b'L' as u16, 0usize),
                        (b'S' as u16, 1usize),
                        (b'O' as u16, 2usize),
                        (b'R' as u16, 3usize),
                        (b'P' as u16, 4usize),
                        (b'H' as u16, 5usize),
                    ];
                    for (vk, idx) in shortcuts {
                        if ctx.input.key_pressed(vk) {
                            self.trigger_action(idx);
                            break;
                        }
                    }
                }
            }
        } else if self.phase == PowerPhase::Rite && ctx.input.key_pressed(0x0D) {
            // Second Enter accelerates rite completion
            if let Some(cidx) = self.chosen {
                Self::dispatch_action(state, &items[cidx]);
                self.phase = PowerPhase::Open;
                self.chosen = None;
                self.rite = 0.0;
                return;
            }
        }

        // 1. Render GPU Shader Scene Background + contrast scrim for bright wallpapers
        self.render_shader_backdrop(ctx, state, pool, area, theme, &items);

        let intro_e = ease_out_cubic(self.intro);
        let accent = accent_of(theme, &state.colors);
        let accent2 = accent2_of(theme, &state.colors);
        let is_light = matches!(theme, ThemeId::Wabisabi | ThemeId::Newspaper);
        ctx.draw.fill_rect(
            area,
            if is_light {
                Rgba::from_rgba_u8(244, 238, 224, (44.0 * intro_e) as u8)
            } else {
                Rgba::from_rgba_u8(6, 8, 14, (112.0 * intro_e) as u8)
            },
        );
        let ink = if is_light {
            Rgba::from_rgb_u8(24, 22, 20)
        } else {
            Rgba::from_rgb_u8(244, 246, 250)
        };
        let dim = ink.with_alpha(0.68);
        let card_fill = if is_light {
            Rgba::from_rgba_u8(240, 232, 214, 228)
        } else {
            Rgba::from_rgba_u8(16, 18, 26, 218)
        };

        // 2. If in destructive Rite countdown, render Ceremony Overlay + Confirm/Cancel buttons
        if self.phase == PowerPhase::Rite {
            if let Some(cidx) = self.chosen {
                let item = &items[cidx];
                if !item.quick {
                    self.render_rite_overlay(ctx, state, area, spec, item, card_fill, ink, accent, accent2);
                    return;
                }
            }
        }

        // 3. Theme-flavored Scene Header & Action Layout
        let user = current_username("Operator");
        let host = current_hostname("WINDOWS-10");
        let uptime = format_uptime(state.vitals.uptime_secs);
        let def = theme_for(theme);

        let (hdr_title, hdr_sub) = self.scene_header(theme, state, &user, &host, &uptime, def.name);
        let fam_disp = ctx.font_display().to_string();
        let fam_mono = ctx.font_mono().to_string();

        let hdr_r = Rect::new(
            area.x + ctx.s(48.0),
            area.y + ctx.s(38.0) - (1.0 - intro_e) * ctx.s(20.0),
            area.w - ctx.s(96.0),
            ctx.s(76.0),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr_title,
            Rect::new(hdr_r.x, hdr_r.y, hdr_r.w, ctx.s(42.0)),
            &fam_disp,
            ctx.s(32.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink.with_alpha(intro_e),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr_sub,
            Rect::new(hdr_r.x, hdr_r.y + ctx.s(44.0), hdr_r.w, ctx.s(24.0)),
            &fam_mono,
            ctx.s(12.0),
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            accent.with_alpha(intro_e),
        );

        // Action cards: 2x3 themed grid or vertical pause-menu list for HUD/Sekiro/Terminal
        let use_list_layout = matches!(theme, ThemeId::Hud | ThemeId::Terminal | ThemeId::Sekiro);
        if use_list_layout {
            let list_x = area.x + ctx.s(72.0);
            let list_y = hdr_r.bottom() + ctx.s(28.0);
            let row_w = (area.w * 0.46).clamp(380.0, 560.0);
            let row_h = ctx.s(58.0);
            let gap = ctx.s(10.0);
            for (i, item) in items.iter().enumerate() {
                let row_e = ease_out_cubic(((self.intro - i as f32 * 0.06) / 0.65).clamp(0.0, 1.0));
                let lit = self.current == i as isize;
                let r = Rect::new(
                    list_x - (1.0 - row_e) * ctx.s(40.0) + if lit { ctx.s(10.0) } else { 0.0 },
                    list_y + i as f32 * (row_h + gap),
                    row_w,
                    row_h,
                );
                self.draw_action_card(ctx, state, r, item, lit, theme, card_fill, ink, dim, accent, accent2, row_e);
            }
            // Right-hand telemetry/lore summary card
            let side_x = list_x + row_w + ctx.s(48.0);
            let side_w = (area.right() - side_x - ctx.s(64.0)).max(240.0);
            let side_r = Rect::new(side_x, list_y, side_w, ctx.s(310.0));
            let chrome = theme_chrome(theme, &state.colors, card_fill.with_alpha(intro_e), 14.0);
            let _ = qs_render::draw_chrome_frame(ctx.draw, side_r, &chrome);
            self.draw_side_card(ctx, state, side_r, theme, &user, &uptime, ink, dim, accent, accent2);
        } else {
            let cols = 3usize;
            let gap = ctx.s(18.0);
            let grid_w = (area.w - ctx.s(140.0)).clamp(540.0, 960.0);
            let cw = (grid_w - gap * (cols as f32 - 1.0)) / cols as f32;
            let ch = ctx.s(156.0);
            let gx = area.center().x - grid_w * 0.5;
            let gy = area.center().y - ch - gap * 0.5 + ctx.s(12.0);
            for (i, item) in items.iter().enumerate() {
                let col = i % cols;
                let row = i / cols;
                let card_e = ease_out_cubic(((self.intro - i as f32 * 0.06) / 0.65).clamp(0.0, 1.0));
                let r = Rect::new(
                    gx + col as f32 * (cw + gap),
                    gy + row as f32 * (ch + gap) + (1.0 - card_e) * ctx.s(26.0),
                    cw,
                    ch,
                );
                let lit = self.current == i as isize;
                self.draw_action_card(ctx, state, r, item, lit, theme, card_fill, ink, dim, accent, accent2, card_e);
            }
        }

        // Bottom hint & Cancel button
        let hint_r = Rect::new(area.x + ctx.s(48.0), area.bottom() - ctx.s(54.0), area.w - ctx.s(96.0), ctx.s(32.0));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("↑↓←→ Navigate  ·  1–6 / L S O R P H Trigger  ·  Hold or Click to Confirm  ·  {}", spec.esc_hint),
            hint_r,
            &fam_mono,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            dim.with_alpha(intro_e),
        );
        let cancel_btn = Rect::new(area.right() - ctx.s(138.0), area.bottom() - ctx.s(56.0), ctx.s(102.0), ctx.s(32.0));
        if draw_button(ctx, cancel_btn, "Cancel", Some("close"), false) {
            self.phase = PowerPhase::Closing;
        }
    }

    fn render_shader_backdrop(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        pool: &mut ShaderSurfacePool,
        area: Rect,
        theme: ThemeId,
        items: &[ResolvedPowerItem],
    ) {
        let accent = accent_of(theme, &state.colors);
        let accent2 = accent2_of(theme, &state.colors);
        let wall_srv = pool.resolve_wallpaper_srv(ctx, state);
        let dissolve = if self.phase == PowerPhase::Rite && !self.chosen.is_some_and(|i| items[i].quick) {
            ease_in_out_cubic(self.rite)
        } else {
            0.0
        };

        // Xianxia uses `power_ink.hlsl`; Cosmos overlays `power_warp.hlsl` on rite; all others use `power_grade.hlsl`
        if theme == ThemeId::Xianxia {
            if let Some(ws) = wall_srv.as_ref() {
                let piu = PowerInkUniforms {
                    ink_color: Rgba::from_rgb_u8(10, 12, 16).to_array(),
                    mist_color: accent2.lerp(Rgba::WHITE, 0.45).to_array(),
                    gold_color: Rgba::from_rgb_u8(226, 182, 82).to_array(),
                    mote_color: accent.to_array(),
                    origin: [0.5, 0.45],
                    item_width: area.w,
                    item_height: area.h,
                    amount: self.intro,
                    dissolve,
                    time: self.time,
                    opacity: 1.0,
                };
                if pool.draw_shader_quad(
                    ctx, &state.paths, "power_ink_bg", "power_ink_cb", area, "power_ink", &piu,
                    &[Some(ws)], 1.0,
                ) {
                    return;
                }
            }
        }

        if theme == ThemeId::Cosmos && dissolve > 0.01 {
            if let Some(ws) = wall_srv.as_ref() {
                let wu = PowerWarpUniforms {
                    glow_color: accent.to_array(),
                    center: [0.5, 0.48],
                    item_width: area.w,
                    item_height: area.h,
                    progress: dissolve,
                    opacity: 1.0,
                    _pad0: 0.0,
                    _pad1: 0.0,
                };
                if pool.draw_shader_quad(
                    ctx, &state.paths, "power_warp_bg", "power_warp_cb", area, "power_warp", &wu,
                    &[Some(ws)], 1.0,
                ) {
                    return;
                }
            }
        }

        let (shadow, light, tint, sat, bright, contrast, duo, tint_amt, vig, scan, grain) =
            grade_preset_for_theme(theme, accent, accent2);
        let pgu = PowerGradeUniforms {
            shadow_color: shadow.to_array(),
            light_color: light.to_array(),
            tint_color: tint.to_array(),
            item_width: area.w,
            item_height: area.h,
            amount: self.intro,
            saturation: sat,
            brightness: bright,
            contrast,
            duo,
            tint: tint_amt,
            vignette: vig,
            scan,
            scan_px: 3.0,
            grain,
            time: self.time,
            opacity: 1.0,
            _pad0: 0.0,
            _pad1: 0.0,
        };
        let graded = if let Some(ws) = wall_srv.as_ref() {
            pool.draw_shader_quad(
                ctx, &state.paths, "power_grade_bg", "power_grade_cb", area, "power_grade", &pgu,
                &[Some(ws)], 1.0,
            )
        } else {
            false
        };
        if !graded {
            ctx.draw.fill_rect(area, shadow.with_alpha(0.92 * self.intro));
        }

        // Theme-specific secondary atmospheric layer
        match theme {
            ThemeId::Hud => {
                let bu = PowerBackdropUniforms {
                    tint_color: Rgba::TRANSPARENT.to_array(),
                    dot_color: accent.to_array(),
                    item_width: area.w,
                    item_height: area.h,
                    grid_size: 30.0,
                    dot_alpha: 0.22 * self.intro,
                    scan_alpha: 0.0,
                    tint_alpha: 0.0,
                    vignette: 0.0,
                    opacity: self.intro,
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, "power_hud_dots", "power_hud_cb", area, "lock_backdrop", &bu, &[],
                    self.intro,
                );
            }
            ThemeId::Cosmos | ThemeId::Observatory => {
                let su = PowerSpaceUniforms {
                    base_color: Rgba::from_rgb_u8(6, 10, 20).to_array(),
                    tint_a: accent.to_array(),
                    tint_b: accent2.to_array(),
                    item_width: area.w,
                    item_height: area.h,
                    time: self.time,
                    nebula: 0.65,
                    opacity: 0.68 * self.intro,
                    _pad: [0.0; 3],
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, "power_space_fx", "power_space_cb", area, "lock_space", &su, &[],
                    0.68 * self.intro,
                );
            }
            ThemeId::Sekiro => {
                if let Some(ws) = wall_srv.as_ref() {
                    let au = PowerAshinaUniforms {
                        moon_color: Rgba::from_rgb_u8(218, 224, 238).to_array(),
                        blood_color: Rgba::from_rgb_u8(192, 26, 28).to_array(),
                        moon_pos: [area.w * 0.8, area.h * 0.24],
                        item_width: area.w,
                        item_height: area.h,
                        moon_r: 96.0,
                        night: self.intro * 0.9,
                        death: dissolve * 0.6,
                        hurt: 0.0,
                        flash: 0.0,
                        opacity: 1.0,
                        _pad: [0.0; 2],
                    };
                    pool.draw_shader_quad(
                        ctx, &state.paths, "power_sekiro_bg", "power_sekiro_cb", area, "lock_ashina", &au,
                        &[Some(ws)], 1.0,
                    );
                }
                let grass_r = Rect::new(area.x, area.bottom() - area.h * 0.22, area.w, area.h * 0.22);
                let su = PowerSusukiUniforms {
                    stalk_color: Rgba::from_rgb_u8(10, 13, 20).to_array(),
                    plume_color: Rgba::from_rgb_u8(154, 165, 184).to_array(),
                    item_width: grass_r.w,
                    item_height: grass_r.h,
                    time: self.time,
                    rise: self.intro,
                    wind: 1.0,
                    gust: dissolve * 0.8,
                    unit: 1.0,
                    opacity: 1.0,
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, "power_susuki_fx", "power_susuki_cb", grass_r, "susuki", &su, &[],
                    1.0,
                );
            }
            ThemeId::Gothic => {
                let gu = PowerGlassUniforms {
                    glass_a: accent.to_array(),
                    glass_b: accent2.to_array(),
                    glass_c: state.colors.role("tertiary").to_array(),
                    glass_d: state.colors.role("primary").to_array(),
                    stone_color: Rgba::from_rgb_u8(12, 10, 14).to_array(),
                    candle_color: Rgba::from_rgb_u8(244, 178, 86).to_array(),
                    item_width: area.w,
                    item_height: area.h,
                    light: self.intro,
                    line_scale: 1.0,
                    opacity: 0.72 * self.intro,
                    _pad: [0.0; 3],
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, "power_gothic_fx", "power_gothic_cb", area, "desktop_glass", &gu,
                    &[], 0.72 * self.intro,
                );
            }
            _ => {}
        }
    }

    fn scene_header(
        &self,
        theme: ThemeId,
        state: &ShellState,
        user: &str,
        host: &str,
        uptime: &str,
        name: &str,
    ) -> (String, String) {
        let dt = state.now_local;
        match theme {
            ThemeId::Hud => (
                "PAUSED".to_string(),
                format!("PLAYER 1: {}  ·  PLAYTIME {}  ·  LV.{}", user.to_uppercase(), uptime, state.lock_stats.level()),
            ),
            ThemeId::Terminal => (
                format!("{user}@{host} — powerctl"),
                format!("up {uptime}  ·  systemd/win32 target menu"),
            ),
            ThemeId::Xianxia => {
                let sc = Xian::shichen(dt);
                (
                    format!("洞府 · Cave Abode — {}", sc.zh),
                    format!("{}  ·  seclusion {}", sc.en, uptime),
                )
            }
            ThemeId::Cyberpunk => (
                "NEON // SESSION CONTROL".to_string(),
                format!("{}  ·  {}  ·  UP {}", Neon::WEEKDAYS[dt.weekday as usize % 7], Neon::shift(dt), uptime),
            ),
            ThemeId::Wabisabi => (
                format!("{} · {}", Wabi::era_year(dt), Wabi::date(dt)),
                format!("{}  ·  awake {}", Wabi::season72(dt).en, uptime),
            ),
            ThemeId::ArtDeco => (
                "THE GRAND LOBBY — ELEVATOR CONTROL".to_string(),
                format!("FLOOR {} ({})  ·  {}", state.lock_stats.level(), Deco::floor_name(state.lock_stats.level()), Deco::hour(dt)),
            ),
            ThemeId::Gothic => {
                let ch = Gothic::canonical_hour(dt);
                (
                    format!("{} · {}", ch.en, ch.la),
                    format!("{}  ·  {}  ·  vigil {}", Gothic::season(dt).en, Gothic::year(dt), uptime),
                )
            }
            ThemeId::Newspaper => (
                Press::paper_name(user),
                format!("{}  ·  {}  ·  IN PRINT {}", Press::edition(dt), Press::dateline(dt), uptime),
            ),
            ThemeId::Wasteland => (
                "BUNKER 7 // POWER BREAKER".to_string(),
                format!("{}  ·  SURVIVED {}", Waste::watch(dt), uptime),
            ),
            ThemeId::Observatory => (
                format!("OBSERVATORY · {}", Sky::current_site().name),
                format!("OBSERVING {}  ·  {}", uptime, Sky::phase_name(&Sky::moon(dt))),
            ),
            ThemeId::Abyss => {
                let d = Deep::depth_at(dt);
                (
                    "ENGINE ROOM TELEGRAPH".to_string(),
                    format!("{} ({})  ·  SUBMERGED {}", Deep::zone_at(d).name, Deep::metres(d), uptime),
                )
            }
            ThemeId::Devaloka => {
                let p = Deva::panchang(dt, &Sky::current_site());
                (
                    "देवलोक · TEMPLE THRESHOLD".to_string(),
                    format!("{} · {}  ·  तपस् {}", p.masa_name, p.tithi_line, uptime),
                )
            }
            ThemeId::Siege => (
                format!("HOLD OF {}", War::hold_name().to_uppercase()),
                format!("{}  ·  {}  ·  WATCH {}", War::watch(dt).name, War::truce_line(dt), uptime),
            ),
            ThemeId::Sekiro => {
                let st = Shinobi::stretch(dt);
                (
                    format!("{} Sculptor's Idol — {}", Shinobi::IDOL_KANJI, st.idol),
                    format!("{}  ·  {}  ·  undying {}", st.area, Shinobi::rank(state.lock_stats.level()), uptime),
                )
            }
            ThemeId::Grimoire => {
                let h = Hex::hour_at(dt, &Sky::current_site());
                (
                    "THE MAJOR ARCANA".to_string(),
                    format!("{}  ·  {}  ·  risen {}", Hex::hour_name(&h), Hex::witching(dt), uptime),
                )
            }
            _ => (
                format!("{name} Power Menu"),
                format!("{user}@{host}  ·  up {uptime}"),
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_action_card(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        r: Rect,
        item: &ResolvedPowerItem,
        lit: bool,
        theme: ThemeId,
        card_fill: Rgba,
        ink: Rgba,
        dim: Rgba,
        accent: Rgba,
        accent2: Rgba,
        alpha: f32,
    ) {
        let hovered = ctx.input.hovered(r);
        if hovered {
            self.current = item.index as isize;
        }
        if ctx.input.clicked(r) {
            self.hold_idx = Some(item.index);
            self.hold_time = 0.0;
        }
        if self.hold_idx == Some(item.index) {
            if ctx.input.left_down {
                self.hold_time += ctx.input.dt;
                if self.hold_time >= 0.42 {
                    self.hold_idx = None;
                    self.trigger_action(item.index);
                }
            } else {
                // Click triggers action (quick pulse or rite safety countdown)
                self.hold_idx = None;
                self.trigger_action(item.index);
            }
        }

        let is_danger = matches!(item.action, PowerAction::Shutdown | PowerAction::Restart);
        let hue = if is_danger {
            Rgba::from_rgb_u8(232, 82, 86)
        } else if item.index % 2 == 1 {
            accent2
        } else {
            accent
        };

        let bg = if lit || hovered {
            card_fill.tint(hue.with_alpha(0.24)).with_alpha(alpha)
        } else {
            card_fill.with_alpha(alpha)
        };
        let mut chrome = theme_chrome(theme, &state.colors, bg, 14.0);
        chrome.border = if lit { hue.with_alpha(0.95 * alpha) } else { ink.with_alpha(0.22 * alpha) };
        chrome.border_width = if lit { 2.0 } else { 1.0 };
        chrome.opacity = alpha;
        let _ = qs_render::draw_chrome_frame(ctx.draw, r, &chrome);

        if self.hold_idx == Some(item.index) && self.hold_time > 0.01 {
            let frac = (self.hold_time / 0.42).clamp(0.0, 1.0);
            ctx.draw.fill_rounded_rect(
                Rect::new(r.x, r.y, r.w * frac, r.h),
                8.0,
                8.0,
                hue.with_alpha(0.28),
            );
        }

        let fam_disp = ctx.font_display().to_string();
        let fam_mono = ctx.font_mono().to_string();
        let fam_ui = ctx.font_ui().to_string();

        if r.h < 90.0 {
            // Compact list row layout
            let ic_r = Rect::new(r.x + ctx.s(14.0), r.y, ctx.s(28.0), r.h);
            let _ = ctx.draw.draw_icon(ctx.fonts, item.icon, ic_r, ctx.s(22.0), if lit { hue } else { ink });
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &item.title.replace('\n', " "),
                Rect::new(ic_r.right() + ctx.s(12.0), r.y, r.w - ctx.s(120.0), r.h),
                &fam_disp,
                ctx.s(17.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                if lit { hue.lerp(ink, 0.35) } else { ink },
            );
            let badge = if !item.symbol.is_empty() { item.symbol } else { item.key_hint };
            let cap_r = Rect::new(r.right() - ctx.s(54.0), r.center().y - ctx.s(13.0), ctx.s(38.0), ctx.s(26.0));
            ctx.draw.fill_rounded_rect(cap_r, 6.0, 6.0, hue.with_alpha(0.18));
            ctx.draw.stroke_rounded_rect(cap_r, 6.0, 6.0, hue.with_alpha(0.6), 1.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                badge,
                cap_r,
                &fam_mono,
                ctx.s(11.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                hue,
            );
        } else {
            // Grid card layout
            let pad = ctx.s(16.0);
            let ic_r = Rect::new(r.x + pad, r.y + pad, ctx.s(36.0), ctx.s(36.0));
            ctx.draw.fill_rounded_rect(ic_r, 10.0, 10.0, hue.with_alpha(0.18));
            let _ = ctx.draw.draw_icon(ctx.fonts, item.icon, ic_r, ctx.s(22.0), hue);

            let badge = if !item.symbol.is_empty() {
                format!("{} · {}", item.symbol, item.key_hint)
            } else {
                format!("[{}]", item.key_hint)
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &badge,
                Rect::new(ic_r.right() + ctx.s(8.0), r.y + pad, r.right() - ic_r.right() - pad * 1.5, ctx.s(24.0)),
                &fam_mono,
                ctx.s(11.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                hue,
            );

            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &item.title.replace('\n', " "),
                Rect::new(r.x + pad, ic_r.bottom() + ctx.s(14.0), r.w - pad * 2.0, ctx.s(28.0)),
                &fam_disp,
                ctx.s(18.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink,
            );
            let sub = if !item.gloss.is_empty() {
                item.gloss
            } else if item.quick {
                "Instant session transition"
            } else {
                "Hold or confirm ceremony"
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                sub,
                Rect::new(r.x + pad, ic_r.bottom() + ctx.s(44.0), r.w - pad * 2.0, ctx.s(36.0)),
                &fam_ui,
                ctx.s(11.5),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                dim,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_side_card(
        &self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        r: Rect,
        theme: ThemeId,
        user: &str,
        uptime: &str,
        ink: Rgba,
        dim: Rgba,
        accent: Rgba,
        accent2: Rgba,
    ) {
        let pad = ctx.s(20.0);
        let fam_disp = ctx.font_display().to_string();
        let fam_mono = ctx.font_mono().to_string();
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{}  ·  LV.{} {}", user.to_uppercase(), state.lock_stats.level(), state.lock_stats.rank_name()),
            Rect::new(r.x + pad, r.y + pad, r.w - pad * 2.0, ctx.s(26.0)),
            &fam_disp,
            ctx.s(15.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            accent,
        );
        let rows = [
            ("UPTIME", uptime.to_string()),
            ("CPU / RAM", format!("{:.0}% / {:.0}%", state.vitals.cpu_percent, state.vitals.ram_percent)),
            ("BATTERY", if state.battery.present { format!("{}%", state.battery.percentage) } else { "AC Power".into() }),
            ("XP / STREAK", format!("{} XP · {}-day", state.lock_stats.xp, state.lock_stats.streak)),
            ("PROFILE", state.power_profile.label().to_string()),
        ];
        for (i, (k, v)) in rows.iter().enumerate() {
            let ry = r.y + ctx.s(64.0) + i as f32 * ctx.s(38.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                k,
                Rect::new(r.x + pad, ry, ctx.s(120.0), ctx.s(24.0)),
                &fam_mono,
                ctx.s(11.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                dim,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                v,
                Rect::new(r.x + pad + ctx.s(120.0), ry, r.w - pad * 2.0 - ctx.s(120.0), ctx.s(24.0)),
                &fam_mono,
                ctx.s(12.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ink,
            );
        }
        if theme == ThemeId::Sekiro {
            let vit = if state.battery.present {
                (state.battery.percentage as f32 / 100.0).clamp(0.0, 1.0)
            } else {
                1.0
            };
            draw_progress_bar(
                ctx,
                Rect::new(r.x + pad, r.bottom() - ctx.s(34.0), r.w - pad * 2.0, ctx.s(8.0)),
                vit,
                accent2,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_rite_overlay(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        area: Rect,
        spec: &PowerSceneSpec,
        item: &ResolvedPowerItem,
        card_fill: Rgba,
        ink: Rgba,
        accent: Rgba,
        accent2: Rgba,
    ) {
        let _ = accent2;
        ctx.draw.fill_rect(area, Rgba::new(0.01, 0.01, 0.02, 0.65 * self.rite.clamp(0.25, 1.0)));

        let action_id = match item.action {
            PowerAction::LogOff => PowerActionId::Logout,
            PowerAction::Restart => PowerActionId::Reboot,
            _ => PowerActionId::Poweroff,
        };
        let rite_msg = spec.rite_for(action_id).unwrap_or(PowerRiteMessage {
            symbol: "",
            title: item.title,
            subtitle: "Proceeding…",
        });
        let user = current_username("Operator");
        let host = current_hostname("WINDOWS-10");
        let (sym, title, sub) = PowerSceneSpec::format_rite(rite_msg, &user, &host);

        let box_w = ctx.s(540.0);
        let box_h = ctx.s(260.0);
        let box_r = Rect::new(area.center().x - box_w * 0.5, area.center().y - box_h * 0.5, box_w, box_h);
        let chrome = theme_chrome(spec.theme, &state.colors, card_fill, 18.0);
        let _ = qs_render::draw_chrome_frame(ctx.draw, box_r, &chrome);

        let fam_disp = ctx.font_display().to_string();
        let fam_ui = ctx.font_ui().to_string();
        let fam_mono = ctx.font_mono().to_string();

        if !sym.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &sym,
                Rect::new(box_r.x, box_r.y + ctx.s(20.0), box_w, ctx.s(36.0)),
                &fam_disp,
                ctx.s(26.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                accent,
            );
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &title,
            Rect::new(box_r.x + ctx.s(24.0), box_r.y + ctx.s(64.0), box_w - ctx.s(48.0), ctx.s(42.0)),
            &fam_disp,
            ctx.s(24.0),
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ink,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &sub,
            Rect::new(box_r.x + ctx.s(24.0), box_r.y + ctx.s(110.0), box_w - ctx.s(48.0), ctx.s(26.0)),
            &fam_ui,
            ctx.s(13.0),
            FontWeight::Regular,
            true,
            TextAlign::Center,
            TextWrap::NoWrap,
            ink.with_alpha(0.76),
        );

        let bar_r = Rect::new(box_r.x + ctx.s(44.0), box_r.y + ctx.s(154.0), box_w - ctx.s(88.0), ctx.s(10.0));
        draw_progress_bar(ctx, bar_r, self.rite, accent);

        let rem_secs = ((1.0 - self.rite) * (spec.rite_ms as f32 / 1000.0)).max(0.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("Executing in {:.1}s…", rem_secs),
            Rect::new(box_r.x, bar_r.bottom() + ctx.s(8.0), box_w, ctx.s(20.0)),
            &fam_mono,
            ctx.s(11.0),
            FontWeight::Medium,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            ink.with_alpha(0.7),
        );

        let btn_y = box_r.bottom() - ctx.s(52.0);
        let bw = ctx.s(160.0);
        let cancel_r = Rect::new(box_r.center().x - bw - ctx.s(10.0), btn_y, bw, ctx.s(36.0));
        let confirm_r = Rect::new(box_r.center().x + ctx.s(10.0), btn_y, bw, ctx.s(36.0));
        if draw_button(ctx, cancel_r, "Cancel (Esc)", Some("close"), false) {
            self.cancel_rite();
        }
        if draw_button(ctx, confirm_r, "Confirm Now", Some("check"), true) {
            Self::dispatch_action(state, item);
            self.phase = PowerPhase::Open;
            self.chosen = None;
            self.rite = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_18_power_scenes_map_to_six_actions() {
        for tid in ThemeId::ALL {
            let spec = power_scene(tid);
            let items = build_power_items(spec);
            assert_eq!(items.len(), 6);
            assert_eq!(items[0].action, PowerAction::Lock);
            assert_eq!(items[1].action, PowerAction::Sleep);
            assert_eq!(items[2].action, PowerAction::LogOff);
            assert_eq!(items[3].action, PowerAction::Restart);
            assert_eq!(items[4].action, PowerAction::Shutdown);
            assert_eq!(items[5].action, PowerAction::Hibernate);
        }
    }

    #[test]
    fn power_menu_confirmation_and_cancel_flow() {
        let mut menu = PowerMenuView::new();
        assert_eq!(menu.phase(), PowerPhase::Open);
        menu.trigger_action(4); // Shutdown
        assert_eq!(menu.phase(), PowerPhase::Rite);
        assert_eq!(menu.chosen_index(), Some(4));
        assert!(menu.is_animating());

        menu.cancel_rite();
        assert_eq!(menu.phase(), PowerPhase::Open);
        assert_eq!(menu.chosen_index(), None);
        assert!(!menu.is_animating());
    }
}
