// SPDX-License-Identifier: GPL-3.0-or-later
//! LockScreenView (all 17 themed lock screens with HLSL shaders, Windows `LogonUserW`
//! verification, XP/streak/trophy progression, media card, status badges, and power menu)
//! and LockThemesPanel (Desktop / Widgets / Lock Screen tabs + Trophy Cabinet).

use super::ShaderSurfacePool;
use crate::kit::{
    draw_button, draw_progress_bar, draw_text_field, draw_toggle, AxisClipGuard, ScrollState,
    TextInputState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::{ease_in_out_cubic, ease_out_back, ease_out_cubic};
use qs_core::color::Rgba;
use qs_core::config::{save_json, DesktopWidgetsConfig};
use qs_core::stores::LockStats;
use qs_render::{FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_sys::input_power::PowerAction;
use qs_sys::media::MediaController;
use qs_themes::lore::{
    current_username, Clocks, DateTime, Deco, Deep, Deva, Gothic, Heraldry, Hex, Neon, Press,
    Shinobi, Sky, Wabi, War, Waste, Xian,
};
use qs_themes::{
    accent2_of, accent_of, active_lock_ids, effective_lock_theme, lock_theme, pick_lock_theme,
    theme_for, LockThemeSpec, ThemeId, LOCK_THEMES,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

// ── Trophies (`LockStats.qml`) ───────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrophyDef {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub icon: &'static str,
}

pub const TROPHY_DEFS: &[TrophyDef] = &[
    TrophyDef { id: "player_one",    name: "Player One",      desc: "Unlock for the first time",                icon: "sports_esports" },
    TrophyDef { id: "night_owl",     name: "Night Owl",       desc: "Unlock between midnight and 5 AM",         icon: "nightlight" },
    TrophyDef { id: "early_bird",    name: "Early Bird",      desc: "Unlock between 5 and 7 AM",                icon: "wb_twilight" },
    TrophyDef { id: "weekend",       name: "Weekend Warrior", desc: "Unlock on a Saturday or Sunday",           icon: "weekend" },
    TrophyDef { id: "blink",         name: "Changed My Mind", desc: "Unlock within 10 seconds of locking",      icon: "timer" },
    TrophyDef { id: "well_rested",   name: "Well Rested",     desc: "Come back after 2+ hours away",            icon: "bedtime" },
    TrophyDef { id: "speed_demon",   name: "Speed Demon",     desc: "Type your passcode at 8+ keys per second", icon: "bolt" },
    TrophyDef { id: "clutch",        name: "Clutch",          desc: "Unlock with a single life left",           icon: "favorite" },
    TrophyDef { id: "perfectionist", name: "Perfectionist",   desc: "10 flawless unlocks in a row",             icon: "verified" },
    TrophyDef { id: "on_fire",       name: "On Fire",         desc: "Reach a 7-day unlock streak",              icon: "local_fire_department" },
    TrophyDef { id: "unstoppable",   name: "Unstoppable",     desc: "Reach a 30-day unlock streak",             icon: "all_inclusive" },
    TrophyDef { id: "centurion",     name: "Centurion",       desc: "Unlock 100 times",                         icon: "military_tech" },
    TrophyDef { id: "gatekeeper",    name: "Gatekeeper",      desc: "Unlock 1,000 times",                       icon: "shield" },
    TrophyDef { id: "double_digits", name: "Double Digits",   desc: "Reach level 10",                           icon: "stars" },
    TrophyDef { id: "veteran",       name: "Veteran",         desc: "Reach level 25",                           icon: "workspace_premium" },
    TrophyDef { id: "legend",        name: "Legend",          desc: "Reach level 50",                           icon: "diamond" },
];

pub fn trophy_by_id(id: &str) -> Option<&'static TrophyDef> {
    TROPHY_DEFS.iter().find(|t| t.id == id)
}

fn trophy_earned(
    id: &str,
    stats: &LockStats,
    now: &DateTime,
    away_secs: u64,
    kps: f32,
    clutch: bool,
    flawless_streak: u32,
) -> bool {
    let lvl = stats.level();
    match id {
        "player_one" => stats.unlocks >= 1,
        "night_owl" => now.hour < 5,
        "early_bird" => (5..7).contains(&now.hour),
        "weekend" => now.weekday == 0 || now.weekday == 6,
        "blink" => away_secs < 10,
        "well_rested" => away_secs >= 7200,
        "speed_demon" => kps >= 8.0,
        "clutch" => clutch,
        "perfectionist" => flawless_streak >= 10,
        "on_fire" => stats.streak >= 7,
        "unstoppable" => stats.streak >= 30,
        "centurion" => stats.unlocks >= 100,
        "gatekeeper" => stats.unlocks >= 1000,
        "double_digits" => lvl >= 10,
        "veteran" => lvl >= 25,
        "legend" => lvl >= 50,
        _ => false,
    }
}

pub fn evaluate_trophies(
    stats: &mut LockStats,
    now: &DateTime,
    away_secs: u64,
    kps: f32,
    clutch: bool,
    flawless_streak: u32,
) -> Vec<&'static TrophyDef> {
    let mut newly = Vec::new();
    for def in TROPHY_DEFS {
        if !stats.achievements.iter().any(|a| a == def.id)
            && trophy_earned(def.id, stats, now, away_secs, kps, clutch, flawless_streak)
        {
            stats.achievements.push(def.id.to_string());
            stats.xp += 40;
            newly.push(def);
        }
    }
    newly
}

// ── HLSL Constant Buffer Structs (16-byte aligned) ───────────────────────────

#[repr(C)]
#[derive(Clone, Copy)]
struct LockBackdropUniforms {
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
struct LockInkBackdropUniforms {
    ink_color: [f32; 4],
    mist_color: [f32; 4],
    gold_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    time: f32,
    motes: f32,
    opacity: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockCrtUniforms {
    item_width: f32,
    item_height: f32,
    crt: f32,
    bloom: f32,
    squash_x: f32,
    squash_y: f32,
    flash: f32,
    glitch: f32,
    time: f32,
    opacity: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockSpaceUniforms {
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
struct LockNeonCityUniforms {
    night_color: [f32; 4],
    neon_a: [f32; 4],
    neon_b: [f32; 4],
    item_width: f32,
    item_height: f32,
    time: f32,
    rain: f32,
    opacity: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockWashiUniforms {
    paper_color: [f32; 4],
    ink_color: [f32; 4],
    age_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    time: f32,
    season: f32,
    ink_print: f32,
    opacity: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EnsoUniforms {
    crack_at: [f32; 4],
    ink_color: [f32; 4],
    gold_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    sweep: f32,
    start: f32,
    thickness: f32,
    ghost: f32,
    bleed: f32,
    cracks: f32,
    gold: f32,
    seed: f32,
    opacity: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockDecoDoorUniforms {
    gold_color: [f32; 4],
    jewel_color: [f32; 4],
    lacquer_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    screen_width: f32,
    closed_x: f32,
    mirror: f32,
    ui_scale: f32,
    flash: f32,
    alarm: f32,
    opacity: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopGlassUniforms {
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

#[repr(C)]
#[derive(Clone, Copy)]
struct RoseUniforms {
    cracks: [f32; 4],
    glass_a: [f32; 4],
    glass_b: [f32; 4],
    glass_c: [f32; 4],
    glass_d: [f32; 4],
    lead_color: [f32; 4],
    stone_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    lit: f32,
    lit_inner: f32,
    glow: f32,
    bloom: f32,
    wall_mix: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NewsprintUniforms {
    paper: [f32; 4],
    shade: [f32; 4],
    ink: [f32; 4],
    torn: [f32; 4],
    item_width: f32,
    item_height: f32,
    bleed: f32,
    render_pass: f32,
    seed: f32,
    age: f32,
    show: f32,
    fold_x: f32,
    fold_y: f32,
    lift: f32,
    lift_corner: f32,
    wobble: f32,
    skew: f32,
    shadow: f32,
    tape: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockShutterUniforms {
    steel_color: [f32; 4],
    rust_color: [f32; 4],
    hazard_color: [f32; 4],
    grime_color: [f32; 4],
    paint_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    ui_scale: f32,
    mural: f32,
    rail: f32,
    opacity: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AstrolabeUniforms {
    lit_a: [f32; 4],
    lit_b: [f32; 4],
    lit_c: [f32; 4],
    brass_color: [f32; 4],
    enamel_color: [f32; 4],
    lamp_color: [f32; 4],
    cloud_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    rete: f32,
    rule: f32,
    lat: f32,
    lit_signs: f32,
    glow: f32,
    bloom: f32,
    cloud: f32,
    drift: f32,
    fine: f32,
    inset: f32,
    opacity: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AbyssViewUniforms {
    wall_rect: [f32; 4],
    glow_color: [f32; 4],
    lume_color: [f32; 4],
    water_color: [f32; 4],
    time: f32,
    lit: f32,
    ping: f32,
    rise: f32,
    leak: f32,
    shade: f32,
    opacity: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ManthanUniforms {
    gold_color: [f32; 4],
    pigment_color: [f32; 4],
    poison_color: [f32; 4],
    amrita_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    time: f32,
    churn: f32,
    pull: f32,
    splash: f32,
    poison: f32,
    amrita: f32,
    mx: f32,
    opacity: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockGatehouseUniforms {
    stone_color: [f32; 4],
    oak_color: [f32; 4],
    iron_color: [f32; 4],
    fire_color: [f32; 4],
    moon_color: [f32; 4],
    torch_a: [f32; 2],
    torch_b: [f32; 2],
    item_width: f32,
    item_height: f32,
    ui_scale: f32,
    frame: f32,
    drop: f32,
    lift: f32,
    light: f32,
    reach: f32,
    opacity: f32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockAshinaUniforms {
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
struct SusukiUniforms {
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
struct LockTransitionUniforms {
    edge_color: [f32; 4],
    origin: [f32; 2],
    item_width: f32,
    item_height: f32,
    progress: f32,
    desat: f32,
    tile_size: f32,
    inward: f32,
    edge_strength: f32,
    opacity: f32,
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LockBurnUniforms {
    fire_color: [f32; 4],
    hot_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    progress: f32,
    opacity: f32,
}

// ── Windows Credential & Caps Helpers ────────────────────────────────────────

#[cfg(windows)]
fn is_caps_lock_on() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
    unsafe { (GetKeyState(VK_CAPITAL.0 as i32) & 1) != 0 }
}

#[cfg(not(windows))]
fn is_caps_lock_on() -> bool {
    false
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthOutcome {
    Accepted,
    Denied(&'static str),
}

#[cfg(windows)]
fn verify_windows_logon(username: &str, password: &str) -> AuthOutcome {
    use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
    use windows_core::{BOOL, PCWSTR};

    const LOGON32_LOGON_INTERACTIVE: u32 = 2;
    const LOGON32_LOGON_UNLOCK: u32 = 7;
    const LOGON32_PROVIDER_DEFAULT: u32 = 0;
    const ERROR_LOGON_FAILURE: u32 = 1326;
    const ERROR_ACCOUNT_RESTRICTION: u32 = 1327;
    const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn LogonUserW(
            lpsz_username: PCWSTR,
            lpsz_domain: PCWSTR,
            lpsz_password: PCWSTR,
            dw_logon_type: u32,
            dw_logon_provider: u32,
            ph_token: *mut HANDLE,
        ) -> BOOL;
    }

    let to_w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let u_w = to_w(username);
    let d_w = to_w(".");
    let p_w = to_w(password);

    for logon_type in [LOGON32_LOGON_INTERACTIVE, LOGON32_LOGON_UNLOCK] {
        let mut token = HANDLE::default();
        let ok = unsafe {
            LogonUserW(
                PCWSTR(u_w.as_ptr()),
                PCWSTR(d_w.as_ptr()),
                PCWSTR(p_w.as_ptr()),
                logon_type,
                LOGON32_PROVIDER_DEFAULT,
                &mut token,
            )
        };
        if ok.as_bool() {
            if !token.is_invalid() {
                unsafe {
                    let _ = CloseHandle(token);
                }
            }
            return AuthOutcome::Accepted;
        }
        let err = unsafe { GetLastError().0 };
        if err == ERROR_ACCOUNT_RESTRICTION && password.is_empty() {
            return AuthOutcome::Accepted;
        }
        if err == ERROR_LOGON_FAILURE {
            return AuthOutcome::Denied("Incorrect password or PIN");
        }
        if err != ERROR_PRIVILEGE_NOT_HELD {
            break;
        }
    }
    AuthOutcome::Denied("Windows credential check failed")
}

#[cfg(not(windows))]
fn verify_windows_logon(_username: &str, password: &str) -> AuthOutcome {
    if password == "wrong" {
        AuthOutcome::Denied("Incorrect password")
    } else {
        AuthOutcome::Accepted
    }
}

// ── Shared 17-Theme Background + Centerpiece Renderer ────────────────────────

#[derive(Clone, Copy)]
struct ThemeRenderParams {
    time: f32,
    intro: f32,
    cells: usize,
    lives: u8,
    alarm: f32,
    flash: f32,
    is_thumb: bool,
    slot_prefix: &'static str,
}

#[allow(clippy::too_many_arguments)]
fn render_lock_theme_surface(
    ctx: &mut UiCtx<'_>,
    state: &ShellState,
    pool: &mut ShaderSurfacePool,
    spec: &LockThemeSpec,
    rect: Rect,
    params: ThemeRenderParams,
) {
    let tid = spec.desktop_theme;
    let accent = accent_of(tid, &state.colors);
    let accent2 = accent2_of(tid, &state.colors);
    let bg_base = state.colors.role("surface_container_lowest");
    let ink = state.colors.role("on_surface");
    let wall_srv = pool.resolve_wallpaper_srv(ctx, state);
    let scale = (rect.w / 1366.0).clamp(0.18, 1.5);
    let slot_bg = format!("{}_{}_bg", params.slot_prefix, spec.id);
    let slot_fx = format!("{}_{}_fx", params.slot_prefix, spec.id);

    match spec.id {
        "arcade" => {
            let u = LockBackdropUniforms {
                tint_color: Rgba::from_rgb_u8(10, 12, 20).to_array(),
                dot_color: accent.to_array(),
                item_width: rect.w,
                item_height: rect.h,
                grid_size: (32.0 * scale).max(8.0),
                dot_alpha: 0.24,
                scan_alpha: 0.16,
                tint_alpha: 0.94,
                vignette: 0.62,
                opacity: 1.0,
            };
            if !pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_backdrop_cb", rect, "lock_backdrop", &u, &[], 1.0,
            ) {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(10, 12, 20));
            }
            if params.intro < 0.96 {
                if let Some(ws) = wall_srv.as_ref() {
                    let tu = LockTransitionUniforms {
                        edge_color: accent.to_array(),
                        origin: [0.5, 0.5],
                        item_width: rect.w,
                        item_height: rect.h,
                        progress: params.intro,
                        desat: 0.85,
                        tile_size: (64.0 * scale).max(16.0),
                        inward: 0.0,
                        edge_strength: 0.85,
                        opacity: 1.0,
                        _pad: [0.0; 2],
                    };
                    pool.draw_shader_quad(
                        ctx, &state.paths, &slot_fx, "lock_trans_cb", rect, "lock_transition", &tu,
                        &[Some(ws)], 1.0,
                    );
                }
            }
        }
        "xianxia" => {
            let u = LockInkBackdropUniforms {
                ink_color: Rgba::from_rgb_u8(12, 14, 18).to_array(),
                mist_color: accent2.lerp(Rgba::WHITE, 0.45).to_array(),
                gold_color: Rgba::from_rgb_u8(230, 186, 88).to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                motes: 0.9,
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            let drawn = if let Some(ws) = wall_srv.as_ref() {
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_ink_cb", rect, "lock_ink_backdrop", &u,
                    &[Some(ws)], 1.0,
                )
            } else {
                false
            };
            if !drawn {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(14, 16, 20));
            }
            // Golden formation rings
            let c = Point::new(rect.center().x, rect.center().y - rect.h * 0.05);
            let fr = rect.h * (if params.is_thumb { 0.32 } else { 0.28 });
            let gold = Rgba::from_rgb_u8(230, 186, 88);
            ctx.draw.stroke_circle(c, fr, gold.with_alpha(0.35), 1.5);
            ctx.draw.stroke_circle(c, fr * 0.84, gold.with_alpha(0.22), 1.0);
            let rot = params.time * 0.3 + params.cells as f32 * 0.4;
            for i in 0..8 {
                let a = rot + (i as f32) * std::f32::consts::FRAC_PI_4;
                let p0 = Point::new(c.x + a.cos() * fr * 0.84, c.y + a.sin() * fr * 0.84);
                let p1 = Point::new(c.x + a.cos() * fr, c.y + a.sin() * fr);
                ctx.draw.draw_line(p0, p1, gold.with_alpha(0.45), 1.2);
            }
        }
        "terminal" => {
            ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(6, 12, 8));
            let bu = LockBackdropUniforms {
                tint_color: Rgba::from_rgb_u8(6, 14, 9).to_array(),
                dot_color: accent.to_array(),
                item_width: rect.w,
                item_height: rect.h,
                grid_size: (28.0 * scale).max(8.0),
                dot_alpha: 0.08,
                scan_alpha: 0.26,
                tint_alpha: 0.96,
                vignette: 0.72,
                opacity: 1.0,
            };
            pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_term_bg_cb", rect, "lock_backdrop", &bu, &[], 1.0,
            );
            if let Some(ws) = wall_srv.as_ref() {
                let squash = if params.is_thumb {
                    1.0
                } else {
                    (0.15 + 0.85 * ease_out_cubic(params.intro)).clamp(0.08, 1.0)
                };
                let cu = LockCrtUniforms {
                    item_width: rect.w,
                    item_height: rect.h,
                    crt: 1.0,
                    bloom: 0.55,
                    squash_x: 1.0,
                    squash_y: squash,
                    flash: params.flash,
                    glitch: params.alarm * 0.8,
                    time: params.time,
                    opacity: if params.is_thumb { 0.22 } else { 0.16 },
                    _pad: [0.0; 2],
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_fx, "lock_crt_cb", rect, "lock_crt", &cu, &[Some(ws)],
                    if params.is_thumb { 0.28 } else { 0.22 },
                );
            }
        }
        "cosmos" => {
            let su = LockSpaceUniforms {
                base_color: Rgba::from_rgb_u8(8, 10, 20).to_array(),
                tint_a: accent.to_array(),
                tint_b: accent2.to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                nebula: 0.95,
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            if !pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_space_cb", rect, "lock_space", &su, &[], 1.0,
            ) {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(8, 10, 20));
            }
            // Constellation nodes for typed passcode length
            let pts = params.cells.clamp(0, 12);
            let mut prev: Option<Point> = None;
            for i in 0..pts {
                let ang = i as f32 * 0.95 + 0.4;
                let r = (rect.h * 0.08) + (i as f32 * rect.h * 0.022);
                let pt = Point::new(
                    rect.center().x + ang.cos() * r * 1.3,
                    rect.center().y - rect.h * 0.08 + ang.sin() * r * 0.7,
                );
                if let Some(p0) = prev {
                    ctx.draw.draw_line(p0, pt, accent.with_alpha(0.55), 1.4);
                }
                ctx.draw.draw_circle(pt, (3.5 * scale).max(2.0), accent2);
                prev = Some(pt);
            }
        }
        "zen" => {
            ctx.draw.fill_rect(rect, bg_base);
            if let Some(ws) = wall_srv.as_ref() {
                let bu = LockBackdropUniforms {
                    tint_color: bg_base.to_array(),
                    dot_color: accent.to_array(),
                    item_width: rect.w,
                    item_height: rect.h,
                    grid_size: 40.0,
                    dot_alpha: 0.0,
                    scan_alpha: 0.0,
                    tint_alpha: 0.65,
                    vignette: 0.45,
                    opacity: 1.0,
                };
                let tu = LockTransitionUniforms {
                    edge_color: accent.to_array(),
                    origin: [0.5, 0.5],
                    item_width: rect.w,
                    item_height: rect.h,
                    progress: 0.0,
                    desat: 0.35,
                    tile_size: 64.0,
                    inward: 0.0,
                    edge_strength: 0.0,
                    opacity: 0.45,
                    _pad: [0.0; 2],
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_fx, "lock_zen_w_cb", rect, "lock_transition", &tu,
                    &[Some(ws)], 0.55,
                );
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_zen_bg_cb", rect, "lock_backdrop", &bu, &[],
                    0.85,
                );
            }
        }
        "cyberpunk" => {
            let nu = LockNeonCityUniforms {
                night_color: Rgba::from_rgb_u8(8, 7, 16).to_array(),
                neon_a: accent.to_array(),
                neon_b: accent2.to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                rain: 1.0,
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            let drawn = if let Some(ws) = wall_srv.as_ref() {
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_neon_cb", rect, "lock_neon_city", &nu,
                    &[Some(ws)], 1.0,
                )
            } else {
                false
            };
            if !drawn {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(10, 8, 22));
            }
        }
        "wabisabi" => {
            let season = Wabi::season(state.now_local) as f32;
            let wu = LockWashiUniforms {
                paper_color: Rgba::from_rgb_u8(236, 228, 210).to_array(),
                ink_color: Rgba::from_rgb_u8(36, 32, 28).to_array(),
                age_color: Rgba::from_rgb_u8(155, 118, 78).to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                season,
                ink_print: 0.25,
                opacity: 1.0,
                _pad: [0.0; 2],
            };
            let drawn = if let Some(ws) = wall_srv.as_ref() {
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_washi_cb", rect, "lock_washi", &wu,
                    &[Some(ws)], 1.0,
                )
            } else {
                false
            };
            if !drawn {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(236, 228, 210));
            }
            let enso_sz = rect.h * 0.56;
            let enso_r = Rect::new(
                rect.center().x - enso_sz * 0.5,
                rect.center().y - enso_sz * 0.56,
                enso_sz,
                enso_sz,
            );
            let failures = 3u8.saturating_sub(params.lives).min(3) as f32;
            let sweep = if params.is_thumb {
                0.86
            } else {
                (0.2 + (params.cells as f32) * 0.1).clamp(0.2, 0.96)
            };
            let eu = EnsoUniforms {
                crack_at: [0.22, 0.48, 0.74, 0.9],
                ink_color: Rgba::from_rgb_u8(32, 29, 27).to_array(),
                gold_color: Rgba::from_rgb_u8(218, 172, 68).to_array(),
                item_width: enso_r.w,
                item_height: enso_r.h,
                sweep,
                start: 0.08,
                thickness: 0.13,
                ghost: 0.55,
                bleed: 0.65,
                cracks: failures,
                gold: if params.flash > 0.1 { 1.0 } else { 0.35 },
                seed: 2.3,
                opacity: 1.0,
                _pad0: 0.0,
            };
            pool.draw_shader_quad(
                ctx, &state.paths, &slot_fx, "lock_enso_cb", enso_r, "enso", &eu, &[], 1.0,
            );
        }
        "artdeco" => {
            ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(12, 11, 14));
            let gold = accent.lerp(Rgba::from_rgb_u8(218, 176, 84), 0.7);
            let lacquer = Rgba::from_rgb_u8(16, 15, 20);
            if let Some(ws) = wall_srv.as_ref() {
                let half_w = rect.w * 0.5;
                let slide = if params.is_thumb { 0.0 } else { (1.0 - ease_out_cubic(params.intro)) * half_w };
                let left_r = Rect::new(rect.x - slide, rect.y, half_w, rect.h);
                let right_r = Rect::new(rect.x + half_w + slide, rect.y, half_w, rect.h);
                let lu = LockDecoDoorUniforms {
                    gold_color: gold.to_array(),
                    jewel_color: accent2.to_array(),
                    lacquer_color: lacquer.to_array(),
                    item_width: half_w,
                    item_height: rect.h,
                    screen_width: rect.w,
                    closed_x: 0.0,
                    mirror: 0.0,
                    ui_scale: scale,
                    flash: params.flash,
                    alarm: params.alarm,
                    opacity: 1.0,
                    _pad: [0.0; 3],
                };
                let ru = LockDecoDoorUniforms {
                    closed_x: half_w,
                    mirror: 1.0,
                    ..lu
                };
                let slot_l = format!("{slot_bg}_l");
                let slot_r = format!("{slot_bg}_r");
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_l, "lock_deco_l_cb", left_r, "lock_deco_door", &lu,
                    &[Some(ws)], 1.0,
                );
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_r, "lock_deco_r_cb", right_r, "lock_deco_door", &ru,
                    &[Some(ws)], 1.0,
                );
            }
        }
        "gothic" => {
            ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(14, 12, 18));
            let gu = DesktopGlassUniforms {
                glass_a: accent.to_array(),
                glass_b: accent2.to_array(),
                glass_c: state.colors.role("tertiary").to_array(),
                glass_d: state.colors.role("primary").to_array(),
                stone_color: Rgba::from_rgb_u8(14, 12, 16).to_array(),
                candle_color: Rgba::from_rgb_u8(245, 178, 86).to_array(),
                item_width: rect.w,
                item_height: rect.h,
                light: 0.9,
                line_scale: if params.is_thumb { 1.6 } else { 1.0 },
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_gothic_bg_cb", rect, "desktop_glass", &gu, &[],
                1.0,
            );
            if let Some(ws) = wall_srv.as_ref() {
                let rose_sz = rect.h * 0.62;
                let rose_r = Rect::new(
                    rect.center().x - rose_sz * 0.5,
                    rect.y + rect.h * 0.06,
                    rose_sz,
                    rose_sz,
                );
                let ru = RoseUniforms {
                    cracks: [-1.0; 4],
                    glass_a: accent.to_array(),
                    glass_b: accent2.to_array(),
                    glass_c: state.colors.role("tertiary").to_array(),
                    glass_d: Rgba::from_rgb_u8(212, 162, 66).to_array(),
                    lead_color: Rgba::from_rgb_u8(18, 16, 20).to_array(),
                    stone_color: Rgba::from_rgb_u8(36, 32, 38).to_array(),
                    item_width: rose_r.w,
                    item_height: rose_r.h,
                    lit: (params.cells as f32).clamp(2.0, 12.0),
                    lit_inner: 12.0,
                    glow: 0.9,
                    bloom: params.flash * 0.7,
                    wall_mix: 0.45,
                    opacity: 0.92,
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_fx, "lock_rose_cb", rose_r, "rose", &ru, &[Some(ws)],
                    0.92,
                );
            }
        }
        "newspaper" => {
            let npu = NewsprintUniforms {
                paper: Rgba::from_rgb_u8(236, 230, 214).to_array(),
                shade: Rgba::from_rgb_u8(182, 170, 146).to_array(),
                ink: Rgba::from_rgb_u8(26, 24, 22).to_array(),
                torn: [0.0; 4],
                item_width: rect.w,
                item_height: rect.h,
                bleed: 0.0,
                render_pass: 0.0,
                seed: 3.7,
                age: 0.55,
                show: 0.42,
                fold_x: 0.5,
                fold_y: 0.5,
                lift: 0.0,
                lift_corner: 0.0,
                wobble: 0.0,
                skew: 0.0,
                shadow: 0.0,
                tape: 0.0,
                opacity: 1.0,
            };
            if !pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_news_cb", rect, "newsprint", &npu, &[], 1.0,
            ) {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(236, 230, 214));
            }
            // Masthead rules
            let m_ink = Rgba::from_rgb_u8(24, 22, 20);
            ctx.draw.draw_line(
                Point::new(rect.x + rect.w * 0.06, rect.y + rect.h * 0.14),
                Point::new(rect.right() - rect.w * 0.06, rect.y + rect.h * 0.14),
                m_ink,
                2.5,
            );
            ctx.draw.draw_line(
                Point::new(rect.x + rect.w * 0.06, rect.y + rect.h * 0.155),
                Point::new(rect.right() - rect.w * 0.06, rect.y + rect.h * 0.155),
                m_ink,
                1.0,
            );
        }
        "wasteland" => {
            if let Some(ws) = wall_srv.as_ref() {
                let shu = LockShutterUniforms {
                    steel_color: Rgba::from_rgb_u8(74, 78, 72).to_array(),
                    rust_color: Rgba::from_rgb_u8(122, 56, 30).to_array(),
                    hazard_color: accent.lerp(Rgba::from_rgb_u8(235, 176, 40), 0.7).to_array(),
                    grime_color: Rgba::from_rgb_u8(28, 26, 22).to_array(),
                    paint_color: accent.to_array(),
                    item_width: rect.w,
                    item_height: rect.h,
                    ui_scale: scale,
                    mural: 0.72,
                    rail: (38.0 * scale).max(12.0),
                    opacity: 1.0,
                    _pad: [0.0; 2],
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_shutter_cb", rect, "lock_shutter", &shu,
                    &[Some(ws)], 1.0,
                );
            } else {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(48, 50, 46));
            }
        }
        "observatory" => {
            let su = LockSpaceUniforms {
                base_color: Rgba::from_rgb_u8(10, 14, 28).to_array(),
                tint_a: accent.to_array(),
                tint_b: Rgba::from_rgb_u8(210, 176, 102).to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                nebula: 0.65,
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            if !pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_obs_bg_cb", rect, "lock_space", &su, &[], 1.0,
            ) {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(10, 14, 28));
            }
            let astro_sz = rect.h * 0.66;
            let astro_r = Rect::new(
                rect.center().x - astro_sz * 0.5,
                rect.center().y - astro_sz * 0.56,
                astro_sz,
                astro_sz,
            );
            let au = AstrolabeUniforms {
                lit_a: [1.0, 1.0, 1.0, 1.0],
                lit_b: [if params.cells > 4 { 1.0 } else { 0.3 }; 4],
                lit_c: [if params.cells > 8 { 1.0 } else { 0.3 }; 4],
                brass_color: Rgba::from_rgb_u8(204, 168, 92).to_array(),
                enamel_color: Rgba::from_rgb_u8(18, 28, 52).to_array(),
                lamp_color: accent.to_array(),
                cloud_color: Rgba::from_rgb_u8(48, 56, 76).to_array(),
                item_width: astro_r.w,
                item_height: astro_r.h,
                rete: (params.time * 4.0) % 360.0,
                rule: (params.cells as f32 * 22.0 + 35.0) % 360.0,
                lat: Sky::current_site().lat as f32,
                lit_signs: (params.cells as f32).clamp(2.0, 12.0),
                glow: 0.85,
                bloom: params.flash * 0.6,
                cloud: params.alarm * 0.6,
                drift: params.time * 0.08,
                fine: if params.is_thumb { 0.0 } else { 1.0 },
                inset: 1.05,
                opacity: 0.92,
                _pad: [0.0; 3],
            };
            pool.draw_shader_quad(
                ctx, &state.paths, &slot_fx, "lock_astro_cb", astro_r, "astrolabe", &au, &[], 0.92,
            );
        }
        "abyss" => {
            ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(6, 14, 22));
            if let Some(ws) = wall_srv.as_ref() {
                let sz = rect.h * 0.72;
                let port = Rect::new(
                    rect.center().x - sz * 0.5,
                    rect.center().y - sz * 0.54,
                    sz,
                    sz,
                );
                let depth_m = Deep::depth_at(state.now_local);
                let avu = AbyssViewUniforms {
                    wall_rect: [0.0, 0.0, 1.0, 1.0],
                    glow_color: accent.to_array(),
                    lume_color: accent2.to_array(),
                    water_color: Rgba::from_rgb_u8(8, 36, 54).to_array(),
                    time: params.time,
                    lit: (params.cells as f32 + 4.0).clamp(4.0, 16.0),
                    ping: (params.time * 0.35).fract(),
                    rise: params.flash,
                    leak: params.alarm * 0.8,
                    shade: Deep::shade(depth_m) as f32,
                    opacity: 1.0,
                    _pad0: 0.0,
                };
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_abyss_cb", port, "abyss_view", &avu,
                    &[Some(ws)], 1.0,
                );
                ctx.draw.stroke_circle(
                    port.center(),
                    sz * 0.5,
                    Rgba::from_rgb_u8(74, 88, 96),
                    (8.0 * scale).max(2.0),
                );
            }
        }
        "devaloka" => {
            let mu = ManthanUniforms {
                gold_color: Rgba::from_rgb_u8(232, 184, 72).to_array(),
                pigment_color: accent.to_array(),
                poison_color: Rgba::from_rgb_u8(74, 48, 128).to_array(),
                amrita_color: Rgba::from_rgb_u8(255, 232, 168).to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                churn: params.time * 0.8 + params.cells as f32 * 0.6,
                pull: (params.time * 1.4).sin() * 0.5,
                splash: (params.time * 0.5).fract(),
                poison: params.alarm * 0.7 + (3u8.saturating_sub(params.lives) as f32 * 0.2),
                amrita: 0.25 + params.flash * 0.75,
                mx: 0.5,
                opacity: 1.0,
                _pad: [0.0; 2],
            };
            if !pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_manthan_cb", rect, "manthan", &mu, &[], 1.0,
            ) {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(20, 14, 28));
            }
        }
        "siege" => {
            ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(12, 14, 22));
            let gu = LockGatehouseUniforms {
                stone_color: Rgba::from_rgb_u8(88, 86, 84).to_array(),
                oak_color: Rgba::from_rgb_u8(94, 62, 38).to_array(),
                iron_color: Rgba::from_rgb_u8(54, 58, 66).to_array(),
                fire_color: Rgba::from_rgb_u8(246, 148, 46).to_array(),
                moon_color: Rgba::from_rgb_u8(146, 174, 214).to_array(),
                torch_a: [rect.w * 0.12, rect.h * 0.34],
                torch_b: [rect.w * 0.88, rect.h * 0.34],
                item_width: rect.w,
                item_height: rect.h,
                ui_scale: scale,
                frame: 1.0,
                drop: 0.92,
                lift: (params.cells as f32 * 18.0 * scale) + params.flash * 120.0 * scale,
                light: 0.9 + 0.1 * (params.time * 5.0).sin(),
                reach: rect.h * 0.38,
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_gate_cb", rect, "lock_gatehouse", &gu, &[], 1.0,
            );
        }
        "sekiro" => {
            let moon_pos = [rect.w * 0.78, rect.h * 0.24];
            let au = LockAshinaUniforms {
                moon_color: Rgba::from_rgb_u8(218, 224, 238).to_array(),
                blood_color: Rgba::from_rgb_u8(192, 26, 28).to_array(),
                moon_pos,
                item_width: rect.w,
                item_height: rect.h,
                moon_r: (86.0 * scale).max(16.0),
                night: 0.92,
                death: if params.lives == 0 { 0.85 } else { 0.0 },
                hurt: params.alarm,
                flash: params.flash,
                opacity: 1.0,
                _pad: [0.0; 2],
            };
            let drawn = if let Some(ws) = wall_srv.as_ref() {
                pool.draw_shader_quad(
                    ctx, &state.paths, &slot_bg, "lock_ashina_cb", rect, "lock_ashina", &au,
                    &[Some(ws)], 1.0,
                )
            } else {
                false
            };
            if !drawn {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(10, 14, 24));
            }
            let grass_r = Rect::new(rect.x, rect.bottom() - rect.h * 0.24, rect.w, rect.h * 0.24);
            let su = SusukiUniforms {
                stalk_color: Rgba::from_rgb_u8(12, 16, 22).to_array(),
                plume_color: Rgba::from_rgb_u8(168, 178, 198).to_array(),
                item_width: grass_r.w,
                item_height: grass_r.h,
                time: params.time,
                rise: 1.0,
                wind: 0.85,
                gust: params.flash * 0.7,
                unit: scale,
                opacity: 1.0,
            };
            pool.draw_shader_quad(
                ctx, &state.paths, &slot_fx, "lock_susuki_cb", grass_r, "susuki", &su, &[], 1.0,
            );
        }
        "grimoire" => {
            let su = LockSpaceUniforms {
                base_color: Rgba::from_rgb_u8(10, 6, 12).to_array(),
                tint_a: accent.to_array(),
                tint_b: accent2.to_array(),
                item_width: rect.w,
                item_height: rect.h,
                time: params.time,
                nebula: 0.45,
                opacity: 1.0,
                _pad: [0.0; 3],
            };
            if !pool.draw_shader_quad(
                ctx, &state.paths, &slot_bg, "lock_grim_bg_cb", rect, "lock_space", &su, &[], 1.0,
            ) {
                ctx.draw.fill_rect(rect, Rgba::from_rgb_u8(10, 6, 12));
            }
            if params.intro < 0.96 {
                if let Some(ws) = wall_srv.as_ref() {
                    let bu = LockBurnUniforms {
                        fire_color: accent.to_array(),
                        hot_color: Rgba::from_rgb_u8(255, 220, 140).to_array(),
                        item_width: rect.w,
                        item_height: rect.h,
                        progress: params.intro,
                        opacity: 1.0,
                    };
                    pool.draw_shader_quad(
                        ctx, &state.paths, &slot_fx, "lock_burn_cb", rect, "lock_burn", &bu,
                        &[Some(ws)], 1.0,
                    );
                }
            }
            // Occult summoning circle + 7 planetary points
            let c = Point::new(rect.center().x, rect.center().y - rect.h * 0.04);
            let r = rect.h * 0.30;
            ctx.draw.stroke_circle(c, r, accent.with_alpha(0.5), 1.5);
            ctx.draw.stroke_circle(c, r * 0.86, accent2.with_alpha(0.35), 1.0);
            let pts = 7usize;
            for i in 0..pts {
                let a0 = -std::f32::consts::FRAC_PI_2 + (i as f32 / pts as f32) * std::f32::consts::TAU + params.time * 0.08;
                let a1 = -std::f32::consts::FRAC_PI_2 + (((i + 3) % pts) as f32 / pts as f32) * std::f32::consts::TAU + params.time * 0.08;
                let p0 = Point::new(c.x + a0.cos() * r * 0.86, c.y + a0.sin() * r * 0.86);
                let p1 = Point::new(c.x + a1.cos() * r * 0.86, c.y + a1.sin() * r * 0.86);
                let lit = i < params.cells || params.is_thumb;
                ctx.draw.draw_line(p0, p1, accent.with_alpha(if lit { 0.65 } else { 0.2 }), 1.2);
                ctx.draw.draw_circle(p0, (4.0 * scale).max(2.0), if lit { accent } else { ink.with_alpha(0.3) });
            }
        }
        _ => {
            ctx.draw.fill_rect(rect, bg_base);
        }
    }
}

fn lock_theme_lore_lines(spec: &LockThemeSpec, state: &ShellState, pass_len: usize) -> (String, String) {
    let dt = state.now_local;
    let lvl = state.lock_stats.level();
    match spec.id {
        "xianxia" => {
            let sc = Xian::shichen(dt);
            let r = Xian::realm(lvl);
            (
                format!("{} · {} · {}", Xian::chinese_date(dt), sc.zh, sc.en),
                format!("{} {} · {} {}", r.zh, r.stage_zh, r.en, r.stage_en),
            )
        }
        "terminal" => (
            format!("{}@{}:~# authenticate --tty=win10", current_username("operator"), qs_themes::lore::current_hostname("mainframe")),
            format!("buffer={} chars · level {} {}", pass_len, lvl, state.lock_stats.rank_name()),
        ),
        "cosmos" => {
            let moon = Sky::moon(dt);
            (
                format!("ORBITAL {} · {}", Sky::phase_name(&moon).to_uppercase(), Sky::site_line(&Sky::current_site())),
                format!("LUMINOUS {:.0}% · CONSTELLATION NODES {}", moon.illum * 100.0, pass_len),
            )
        }
        "zen" => (
            format!("{}, {} {} {}", dt.weekday_name(), dt.day, dt.month_name(), dt.year),
            "breathe · enter passphrase to return".to_string(),
        ),
        "cyberpunk" => (
            format!("{} // {} // BLACK ICE v4.2", Neon::WEEKDAYS[dt.weekday as usize % 7], Neon::shift(dt)),
            format!("STREET CRED LV.{} · TRACE {}%", lvl, (pass_len * 8).min(96)),
        ),
        "wabisabi" => {
            let ms = Wabi::season72(dt);
            let g = Wabi::grade(lvl);
            (
                format!("{} · {} · {}", Wabi::era_year(dt), Wabi::date(dt), ms.ja),
                format!("{} ({}) · {}", ms.en, ms.sekki.en, g.en),
            )
        }
        "artdeco" => (
            format!("{} · {}", Deco::date(dt), Deco::hour(dt)),
            format!("FLOOR {} — {} · GOING UP", lvl, Deco::floor_name(lvl)),
        ),
        "gothic" => {
            let ch = Gothic::canonical_hour(dt);
            let sea = Gothic::season(dt);
            (
                format!("{} · {} ({})", Gothic::date(dt), ch.en, ch.la),
                format!("{} · {} · {}", sea.en, Gothic::year(dt), Gothic::rank(lvl)),
            )
        }
        "newspaper" => (
            format!("{} · {} · {}", Press::paper_name(&current_username("Reader")), Press::volume(dt), Press::number(dt)),
            format!("{} · {} · {}", Press::dateline(dt), Press::edition(dt), Press::career(lvl)),
        ),
        "wasteland" => (
            format!("BUNKER 7 // {} // RADS NOMINAL", Waste::watch(dt)),
            format!("RANK: {} · DAY {}", Waste::rank(lvl), Clocks::day_of_year(dt)),
        ),
        "observatory" => {
            let site = Sky::current_site();
            let star = Sky::culminating(dt, &site);
            (
                Sky::site_line(&site),
                format!(
                    "Culminating: {} · {} · {}",
                    if star.is_empty() { "Polaris" } else { star },
                    Sky::phase_name(&Sky::moon(dt)),
                    Sky::rank(lvl)
                ),
            )
        }
        "abyss" => {
            let d = Deep::depth_at(dt);
            let z = Deep::zone_at(d);
            (
                format!("{} ({}) · {}", z.name, z.latin, Deep::metres(d)),
                format!("{:.1}°C · {:.1} atm · {}", Deep::temperature(d), Deep::pressure(d), Deep::rank(lvl)),
            )
        }
        "devaloka" => {
            let site = Sky::current_site();
            let p = Deva::panchang(dt, &site);
            let pr = Deva::prahar(dt);
            (
                format!("{} · {} · {}", p.masa_name, p.tithi_line, p.nakshatra_name),
                format!("{} ({}) · {} · Vikram {}", pr.line, pr.raga, Deva::rank(lvl), p.vikram),
            )
        }
        "siege" => {
            let arms = Heraldry::arms_for_current_user(accent_of(ThemeId::Siege, &state.colors));
            let w = War::watch(dt);
            (
                format!("{} · {} · {}", War::hold_name(), w.name, War::truce_line(dt)),
                format!("{} — \"{}\"", arms.blazon, arms.motto),
            )
        }
        "sekiro" => {
            let st = Shinobi::stretch(dt);
            let s = Shinobi::season(dt);
            (
                format!("{} {} · {} · {}", Shinobi::IDOL_KANJI, st.idol, st.area, s.kanji),
                format!("{} · {} · {}", Shinobi::rank(lvl), s.name, Shinobi::MOTTO),
            )
        }
        "grimoire" => {
            let site = Sky::current_site();
            let h = Hex::hour_at(dt, &site);
            let ruler = Hex::PLANETS[h.ruler];
            let moon = Hex::moon_at(dt);
            (
                format!("{} {} · Hour of {} ({})", ruler.glyph, Hex::hour_name(&h), ruler.name, ruler.metal),
                format!("{} · {} · {}", Hex::witching(dt), moon.name, Hex::rank(lvl)),
            )
        }
        _ => (
            format!("{}, {} {} · {}", dt.weekday_name(), dt.day, dt.month_name(), dt.year),
            format!("LEVEL {} · {} · {} XP", lvl, state.lock_stats.rank_name(), state.lock_stats.xp),
        ),
    }
}

fn format_clock_text(dt: DateTime) -> String {
    format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)
}

fn draw_badge_icon(ctx: &mut UiCtx<'_>, icon: &str, rect: Rect, size: f32, color: Rgba) {
    if ctx.fonts.material_symbols_available() {
        let _ = ctx.draw.draw_icon(ctx.fonts, icon, rect, size, color);
        return;
    }
    let fallback = match icon {
        "sports_esports" => "🎮",
        "nightlight" => "🌙",
        "wb_twilight" => "🌅",
        "weekend" => "★",
        "timer" => "⏱",
        "bedtime" => "☾",
        "bolt" => "⚡",
        "favorite" => "♥",
        "verified" => "✓",
        "local_fire_department" => "🔥",
        "all_inclusive" => "∞",
        "military_tech" => "🏅",
        "shield" => "🛡",
        "stars" => "✦",
        "workspace_premium" => "♛",
        "diamond" => "◆",
        "emoji_events" => "🏆",
        "logout" => "↪",
        _ => {
            let _ = ctx.draw.draw_icon(ctx.fonts, icon, rect, size, color);
            return;
        }
    };
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        fallback,
        rect,
        "Segoe UI Emoji",
        size * 0.9,
        FontWeight::Regular,
        false,
        TextAlign::Center,
        TextWrap::NoWrap,
        color,
    );
}

// ── LockScreenView ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockPhase {
    Intro,
    Ready,
    Granted,
    Exiting,
}

#[derive(Debug, Clone)]
struct UnlockReward {
    xp_before: u64,
    xp_after: u64,
    gained: u64,
    level_before: u32,
    level_after: u32,
    new_trophies: Vec<&'static TrophyDef>,
}

pub struct LockScreenView {
    phase: LockPhase,
    active_theme_id: String,
    preview_mode: bool,
    was_open: bool,
    locked_at: Option<Instant>,
    intro_progress: f32,
    granted_elapsed: f32,
    exiting_progress: f32,
    ambient_time: f32,
    pass_input: TextInputState,
    lives: u8,
    max_lives: u8,
    failures: u32,
    flawless_streak: u32,
    first_key_at: Option<Instant>,
    backspaces: u32,
    prev_len: usize,
    denying_timer: f32,
    flash_timer: f32,
    error_msg: String,
    lockout_until: Option<Instant>,
    sys_menu_open: bool,
    sys_hold_idx: Option<usize>,
    sys_hold_progress: f32,
    last_reward: Option<UnlockReward>,
    trophy_toast_timer: f32,
    recent_trophies: Vec<&'static TrophyDef>,
}

impl Default for LockScreenView {
    fn default() -> Self {
        Self::new()
    }
}

impl LockScreenView {
    pub fn new() -> Self {
        let mut pass_input = TextInputState::with_placeholder("Passphrase or PIN");
        pass_input.masked = true;
        Self {
            phase: LockPhase::Ready,
            active_theme_id: "arcade".to_string(),
            preview_mode: false,
            was_open: false,
            locked_at: None,
            intro_progress: 1.0,
            granted_elapsed: 0.0,
            exiting_progress: 0.0,
            ambient_time: 0.0,
            pass_input,
            lives: 3,
            max_lives: 3,
            failures: 0,
            flawless_streak: 0,
            first_key_at: None,
            backspaces: 0,
            prev_len: 0,
            denying_timer: 0.0,
            flash_timer: 0.0,
            error_msg: String::new(),
            lockout_until: None,
            sys_menu_open: false,
            sys_hold_idx: None,
            sys_hold_progress: 0.0,
            last_reward: None,
            trophy_toast_timer: 0.0,
            recent_trophies: Vec::new(),
        }
    }

    pub fn active_theme_spec(&self) -> &'static LockThemeSpec {
        lock_theme(&self.active_theme_id)
    }

    pub fn set_preview_theme(&mut self, theme_id: &str) {
        self.active_theme_id = lock_theme(theme_id).id.to_string();
        self.preview_mode = true;
        self.reset_session(true);
    }

    fn reset_session(&mut self, play_intro: bool) {
        self.phase = if play_intro {
            LockPhase::Intro
        } else {
            LockPhase::Ready
        };
        self.intro_progress = if play_intro { 0.0 } else { 1.0 };
        self.granted_elapsed = 0.0;
        self.exiting_progress = 0.0;
        self.locked_at = Some(Instant::now());
        self.pass_input.clear();
        self.lives = self.max_lives;
        self.failures = 0;
        self.first_key_at = None;
        self.backspaces = 0;
        self.prev_len = 0;
        self.denying_timer = 0.0;
        self.flash_timer = 0.0;
        self.error_msg.clear();
        self.lockout_until = None;
        self.sys_menu_open = false;
        self.sys_hold_idx = None;
        self.sys_hold_progress = 0.0;
        self.last_reward = None;
    }

    pub fn is_animating(&self) -> bool {
        let spec = self.active_theme_spec();
        spec.ambient
            || self.phase != LockPhase::Ready
            || self.denying_timer > 0.0
            || self.flash_timer > 0.0
            || self.trophy_toast_timer > 0.0
            || self.sys_hold_idx.is_some()
            || self.lockout_until.is_some()
    }

    fn pick_active_theme(&mut self, state: &mut ShellState) {
        if let Some(preview_id) = state.lock_config.last.strip_prefix("__preview:").map(str::to_string) {
            self.active_theme_id = lock_theme(&preview_id).id.to_string();
            state.lock_config.last = self.active_theme_id.clone();
            self.preview_mode = true;
            return;
        }
        self.preview_mode = false;
        let matched = effective_lock_theme(state.active_theme_id(), state.desktop_theme.match_lock);
        if !matched.is_empty() {
            self.active_theme_id = matched.to_string();
        } else {
            let rand_idx = (state.now_local.unix_ms.abs() as usize) % 97;
            let picked = pick_lock_theme(
                &state.lock_config.active,
                state.lock_config.shuffle,
                &state.lock_config.last,
                rand_idx,
            );
            self.active_theme_id = picked.to_string();
            state.lock_config.last = self.active_theme_id.clone();
        }
    }

    /// Verifies `passcode` against preview rules / `state.lock_config` / Windows `LogonUserW`,
    /// updates `state.lock_stats` & `TROPHY_DEFS`, and returns `true` on unlock.
    pub fn verify_passcode(&mut self, state: &mut ShellState, passcode: &str) -> bool {
        if let Some(until) = self.lockout_until {
            if Instant::now() < until {
                self.error_msg = "Locked out — please wait".into();
                return false;
            }
            self.lockout_until = None;
            self.lives = self.max_lives;
        }

        let user = current_username("user");
        let outcome = if self.preview_mode {
            if passcode.eq_ignore_ascii_case("wrong") {
                AuthOutcome::Denied("Demo rejected 'wrong'")
            } else {
                AuthOutcome::Accepted
            }
        } else if passcode.is_empty() && state.lock_config.active.is_empty() {
            AuthOutcome::Accepted
        } else {
            verify_windows_logon(&user, passcode)
        };

        match outcome {
            AuthOutcome::Accepted => {
                let away_secs = self
                    .locked_at
                    .map(|t| t.elapsed().as_secs())
                    .unwrap_or(0);
                let type_secs = self
                    .first_key_at
                    .map(|t| t.elapsed().as_secs_f32().max(0.1))
                    .unwrap_or(1.0);
                let char_len = passcode.chars().count();
                let kps = if char_len >= 4 {
                    char_len as f32 / type_secs
                } else {
                    0.0
                };
                let flawless = self.failures == 0 && self.backspaces == 0;
                if flawless {
                    self.flawless_streak += 1;
                } else {
                    self.flawless_streak = 0;
                }
                let clutch = self.failures > 0 && self.max_lives > 1 && self.lives <= 1;

                let day_key = format!(
                    "{:04}-{:02}-{:02}",
                    state.now_local.year, state.now_local.month, state.now_local.day
                );
                let xp_before = state.lock_stats.xp;
                let lvl_before = state.lock_stats.level();
                let mut gained = if self.preview_mode {
                    20
                } else {
                    state
                        .lock_stats
                        .record_unlock(&day_key, kps, flawless, away_secs)
                };
                let new_trophies = if self.preview_mode {
                    Vec::new()
                } else {
                    let t = evaluate_trophies(
                        &mut state.lock_stats,
                        &state.now_local,
                        away_secs,
                        kps,
                        clutch,
                        self.flawless_streak,
                    );
                    gained += (t.len() as u64) * 40;
                    let _ = state
                        .lock_stats
                        .save(&state.paths.cache_dir.join("lockstats.json"));
                    t
                };

                for t in &new_trophies {
                    state.actions.push(ShellAction::Notify {
                        title: format!("Trophy Unlocked: {}", t.name),
                        body: format!("{} (+40 XP)", t.desc),
                        critical: false,
                    });
                }
                if !new_trophies.is_empty() {
                    self.recent_trophies = new_trophies.clone();
                    self.trophy_toast_timer = 5.0;
                }

                self.last_reward = Some(UnlockReward {
                    xp_before,
                    xp_after: state.lock_stats.xp,
                    gained,
                    level_before: lvl_before,
                    level_after: state.lock_stats.level(),
                    new_trophies,
                });
                self.flash_timer = 0.65;
                self.error_msg.clear();
                self.pass_input.clear();
                self.phase = LockPhase::Granted;
                self.granted_elapsed = 0.0;
                true
            }
            AuthOutcome::Denied(msg) => {
                self.failures += 1;
                self.flawless_streak = 0;
                self.lives = self.lives.saturating_sub(1);
                self.denying_timer = 0.7;
                self.pass_input.clear();
                self.first_key_at = None;
                self.backspaces = 0;
                self.prev_len = 0;
                if self.lives == 0 {
                    let wait = if self.preview_mode { 3 } else { 15 };
                    self.lockout_until = Some(Instant::now() + Duration::from_secs(wait));
                    self.error_msg = format!("Too many failed attempts — locked for {wait}s");
                } else {
                    self.error_msg = format!("{msg} ({} left)", self.lives);
                }
                false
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
        let is_open = state.is_open(PanelId::LockScreen);
        if is_open && !self.was_open {
            self.pick_active_theme(state);
            self.reset_session(true);
            *ctx.active_focus = Some("lockscreen_pass".into());
        } else if !is_open && !self.was_open {
            // Direct headless/smoke render when panel was not explicitly opened
            if let Some(preview_id) = state.lock_config.last.strip_prefix("__preview:").map(str::to_string) {
                self.active_theme_id = lock_theme(&preview_id).id.to_string();
                self.preview_mode = true;
            } else {
                let matched =
                    effective_lock_theme(state.active_theme_id(), state.desktop_theme.match_lock);
                self.active_theme_id = if !matched.is_empty() {
                    matched.to_string()
                } else {
                    lock_theme(
                        state
                            .lock_config
                            .active
                            .first()
                            .map(String::as_str)
                            .unwrap_or("arcade"),
                    )
                    .id
                    .to_string()
                };
            }
            self.phase = LockPhase::Ready;
            self.intro_progress = 1.0;
        }
        self.was_open = is_open;

        let dt = ctx.input.dt.clamp(0.001, 0.05);
        self.ambient_time += dt;
        if self.denying_timer > 0.0 {
            self.denying_timer = (self.denying_timer - dt).max(0.0);
        }
        if self.flash_timer > 0.0 {
            self.flash_timer = (self.flash_timer - dt).max(0.0);
        }
        if self.trophy_toast_timer > 0.0 {
            self.trophy_toast_timer = (self.trophy_toast_timer - dt).max(0.0);
        }

        let spec = self.active_theme_spec();
        match self.phase {
            LockPhase::Intro => {
                let step = dt / (spec.intro_ms.max(200) as f32 / 1000.0);
                self.intro_progress = (self.intro_progress + step).min(1.0);
                if self.intro_progress >= 1.0 {
                    self.phase = LockPhase::Ready;
                }
            }
            LockPhase::Ready => {}
            LockPhase::Granted => {
                self.granted_elapsed += dt;
                let skip = ctx.input.key_pressed(0x0D)
                    || ctx.input.key_pressed(0x20)
                    || ctx.input.key_pressed(0x1B);
                let hold_s = if self.preview_mode {
                    0.55
                } else {
                    (spec.reward_base_ms.clamp(250, 1400) as f32) / 1000.0
                };
                if skip || self.granted_elapsed >= hold_s {
                    self.phase = LockPhase::Exiting;
                    self.exiting_progress = 0.0;
                }
            }
            LockPhase::Exiting => {
                let step = dt / (spec.outro_ms.max(180) as f32 / 1000.0);
                self.exiting_progress = (self.exiting_progress + step).min(1.0);
                if self.exiting_progress >= 1.0 {
                    self.phase = LockPhase::Ready;
                    self.preview_mode = false;
                    state.actions.push(ShellAction::ClosePanel(PanelId::LockScreen));
                    return;
                }
            }
        }

        // Handle lockout countdown
        if let Some(until) = self.lockout_until {
            if Instant::now() >= until {
                self.lockout_until = None;
                self.lives = self.max_lives;
                self.error_msg.clear();
            }
        }

        // Keep focus on passphrase field while Ready unless another click happened
        if self.phase == LockPhase::Ready && ctx.active_focus.is_none() {
            *ctx.active_focus = Some("lockscreen_pass".into());
        }

        // Esc clears input or closes System menu (or exits Preview mode)
        if ctx.input.key_pressed(0x1B) {
            if self.sys_menu_open {
                self.sys_menu_open = false;
            } else if !self.pass_input.text.is_empty() {
                self.pass_input.clear();
            } else if self.preview_mode {
                self.preview_mode = false;
                state.actions.push(ShellAction::ClosePanel(PanelId::LockScreen));
                return;
            }
        }

        let fade_out = if self.phase == LockPhase::Exiting {
            1.0 - ease_in_out_cubic(self.exiting_progress)
        } else {
            1.0
        };
        let alarm = (self.denying_timer / 0.7).clamp(0.0, 1.0);
        let flash = (self.flash_timer / 0.65).clamp(0.0, 1.0);

        // 1. Render GPU-accelerated themed lock surface
        render_lock_theme_surface(
            ctx,
            state,
            pool,
            spec,
            area,
            ThemeRenderParams {
                time: self.ambient_time,
                intro: self.intro_progress,
                cells: self.pass_input.text.chars().count(),
                lives: self.lives,
                alarm,
                flash,
                is_thumb: false,
                slot_prefix: "lock",
            },
        );

        let hud_alpha = fade_out * ease_out_cubic(((self.intro_progress - 0.15) / 0.85).clamp(0.0, 1.0));
        if hud_alpha <= 0.02 {
            return;
        }

        let theme_id = spec.desktop_theme;
        let accent = accent_of(theme_id, &state.colors);
        let accent2 = accent2_of(theme_id, &state.colors);
        let is_light_theme = matches!(spec.id, "wabisabi" | "newspaper");
        let panel_bg = if is_light_theme {
            Rgba::from_rgba_u8(244, 236, 220, 225)
        } else {
            Rgba::from_rgba_u8(16, 18, 26, 212)
        }
        .with_alpha(hud_alpha);
        let text_ink = if is_light_theme {
            Rgba::from_rgb_u8(24, 22, 20)
        } else {
            Rgba::from_rgb_u8(242, 244, 250)
        }
        .with_alpha(hud_alpha);
        let text_dim = text_ink.with_alpha(0.68 * hud_alpha);
        let border_col = accent.with_alpha(0.55 * hud_alpha);
        let fam_disp = ctx.font_display().to_string();
        let fam_ui = ctx.font_ui().to_string();
        let fam_mono = ctx.font_mono().to_string();

        // 2. Top-left session badge + Preview exit pill
        let top_y = area.y + ctx.s(24.0);
        let edge_x = area.x + ctx.s(36.0);
        let session_r = Rect::new(edge_x, top_y, ctx.s(310.0), ctx.s(42.0));
        ctx.draw.fill_rounded_rect(session_r, 8.0, 8.0, panel_bg);
        ctx.draw.stroke_rounded_rect(session_r, 8.0, 8.0, border_col, 1.0);
        let sess_label = if self.preview_mode {
            format!("PREVIEW: {} · ESC TO EXIT", spec.title.to_uppercase())
        } else {
            format!("{} · {}", spec.title.to_uppercase(), spec.subtitle.to_uppercase())
        };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &sess_label,
            session_r.inset(12.0, 0.0),
            &fam_mono,
            ctx.s(11.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            accent.with_alpha(hud_alpha),
        );
        if self.preview_mode {
            let exit_btn = Rect::new(session_r.right() + ctx.s(10.0), top_y, ctx.s(110.0), ctx.s(42.0));
            if draw_button(ctx, exit_btn, "Exit Preview", Some("close"), false) {
                self.preview_mode = false;
                state.actions.push(ShellAction::ClosePanel(PanelId::LockScreen));
                return;
            }
        }

        // 3. Top-right system status badge (Battery, Wi-Fi, CapsLock)
        let status_w = ctx.s(310.0);
        let status_r = Rect::new(area.right() - ctx.s(36.0) - status_w, top_y, status_w, ctx.s(42.0));
        ctx.draw.fill_rounded_rect(status_r, 8.0, 8.0, panel_bg);
        ctx.draw.stroke_rounded_rect(status_r, 8.0, 8.0, border_col, 1.0);
        let bat_str = if state.battery.present {
            format!(
                "{}%{}",
                state.battery.percentage,
                if state.battery.charging { "⚡" } else { "" }
            )
        } else {
            "AC".into()
        };
        let net_str = if state.airplane_mode {
            "AIRPLANE".into()
        } else if let Some(w) = state.wifi_networks.iter().find(|n| n.connected) {
            w.ssid.clone()
        } else {
            "ONLINE".into()
        };
        let caps_str = if is_caps_lock_on() { " · CAPS" } else { "" };
        let status_text = format!("BAT {bat_str}  ·  NET {net_str}{caps_str}");
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &status_text,
            status_r.inset(12.0, 0.0),
            &fam_mono,
            ctx.s(11.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            text_ink,
        );

        // 4. Center Clock, Lore, User Avatar Card + XP Ring, Passphrase Field & Unlock Button
        let cx = area.center().x;
        let cy = area.center().y - ctx.s(26.0);

        let clock_r = Rect::new(cx - ctx.s(320.0), cy - ctx.s(225.0), ctx.s(640.0), ctx.s(94.0));
        let clock_str = format_clock_text(state.now_local);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &clock_str,
            clock_r,
            &fam_disp,
            ctx.s(72.0),
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            text_ink,
        );

        let (lore_top, lore_bot) = lock_theme_lore_lines(spec, state, self.pass_input.text.len());
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &lore_top,
            Rect::new(cx - ctx.s(380.0), clock_r.bottom(), ctx.s(760.0), ctx.s(24.0)),
            &fam_ui,
            ctx.s(13.0),
            FontWeight::SemiBold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            accent.with_alpha(hud_alpha),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &lore_bot,
            Rect::new(cx - ctx.s(380.0), clock_r.bottom() + ctx.s(22.0), ctx.s(760.0), ctx.s(22.0)),
            &fam_ui,
            ctx.s(11.5),
            FontWeight::Regular,
            true,
            TextAlign::Center,
            TextWrap::NoWrap,
            text_dim,
        );

        // Player / User Identity Card
        let card_w = ctx.s(540.0);
        let card_h = ctx.s(136.0);
        let card_r = Rect::new(cx - card_w * 0.5, cy - ctx.s(64.0), card_w, card_h);
        ctx.draw.fill_rounded_rect(card_r, 14.0, 14.0, panel_bg);
        ctx.draw.stroke_rounded_rect(card_r, 14.0, 14.0, border_col, 1.4);

        // Avatar + XP progress ring
        let ring_center = Point::new(card_r.x + ctx.s(68.0), card_r.center().y);
        let ring_r = ctx.s(44.0);
        let cur_lvl = state.lock_stats.level();
        let floor_xp = LockStats::xp_for_level(cur_lvl);
        let ceil_xp = LockStats::xp_for_level(cur_lvl + 1);
        let xp_frac = if ceil_xp > floor_xp {
            (state.lock_stats.xp.saturating_sub(floor_xp) as f32) / ((ceil_xp - floor_xp) as f32)
        } else {
            1.0
        };
        ctx.draw.stroke_circle(ring_center, ring_r, text_ink.with_alpha(0.16), 4.0);
        if xp_frac > 0.01 {
            ctx.draw.draw_arc(
                ring_center,
                ring_r,
                ring_r,
                -90.0,
                360.0 * xp_frac.clamp(0.0, 1.0),
                accent2.with_alpha(hud_alpha),
                4.5,
            );
        }
        let av_r = ctx.s(36.0);
        let av_box = Rect::new(ring_center.x - av_r, ring_center.y - av_r, av_r * 2.0, av_r * 2.0);
        let mut drew_avatar = false;
        if let Ok(ptr) = std::fs::read_to_string(state.paths.current_avatar_pointer()) {
            let av_path = PathBuf::from(ptr.trim());
            if av_path.is_file() {
                if let Ok(entry) = ctx.bitmaps.get_or_load_file(ctx.gpu, &av_path) {
                    let _av_clip = AxisClipGuard::push(ctx.draw, av_box);
                    ctx.draw.draw_bitmap(&entry.bitmap, av_box, None, hud_alpha);
                    drew_avatar = true;
                }
            }
        }
        if !drew_avatar {
            ctx.draw.draw_circle(ring_center, av_r, accent.with_alpha(0.22 * hud_alpha));
            let _ = ctx.draw.draw_icon(ctx.fonts, "person", av_box, ctx.s(32.0), text_ink);
        }

        // User name, rank, level, streak & lives
        let info_x = ring_center.x + ring_r + ctx.s(20.0);
        let info_w = card_r.right() - info_x - ctx.s(18.0);
        let uname = current_username("Operator").to_uppercase();
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &uname,
            Rect::new(info_x, card_r.y + ctx.s(16.0), info_w - ctx.s(68.0), ctx.s(28.0)),
            &fam_disp,
            ctx.s(21.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            text_ink,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("LV.{}", cur_lvl),
            Rect::new(card_r.right() - ctx.s(86.0), card_r.y + ctx.s(16.0), ctx.s(68.0), ctx.s(28.0)),
            &fam_disp,
            ctx.s(20.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            accent2.with_alpha(hud_alpha),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!(
                "{}  ·  {} UNLOCKS  ·  {}-DAY STREAK",
                state.lock_stats.rank_name(),
                state.lock_stats.unlocks,
                state.lock_stats.streak
            ),
            Rect::new(info_x, card_r.y + ctx.s(46.0), info_w, ctx.s(18.0)),
            &fam_mono,
            ctx.s(10.5),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            accent.with_alpha(hud_alpha),
        );

        let bar_r = Rect::new(info_x, card_r.y + ctx.s(72.0), info_w, ctx.s(7.0));
        draw_progress_bar(ctx, bar_r, xp_frac, accent2.with_alpha(hud_alpha));

        // Lives & XP footer inside card
        let xp_lbl = format!(
            "{} / {} XP ({:.0}%)",
            state.lock_stats.xp.saturating_sub(floor_xp),
            ceil_xp.saturating_sub(floor_xp).max(1),
            xp_frac * 100.0
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &xp_lbl,
            Rect::new(info_x, card_r.y + ctx.s(88.0), info_w - ctx.s(78.0), ctx.s(20.0)),
            &fam_mono,
            ctx.s(10.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            text_dim,
        );
        let hearts: String = (0..self.max_lives)
            .map(|i| if i < self.lives { "♥ " } else { "♡ " })
            .collect();
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            hearts.trim(),
            Rect::new(card_r.right() - ctx.s(96.0), card_r.y + ctx.s(88.0), ctx.s(78.0), ctx.s(20.0)),
            "Segoe UI Symbol",
            ctx.s(13.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            if self.lives <= 1 {
                Rgba::from_rgb_u8(232, 74, 82)
            } else {
                accent.with_alpha(hud_alpha)
            },
        );

        // Passcode input row or Granted reward banner
        let input_row = Rect::new(card_r.x, card_r.bottom() + ctx.s(16.0), card_w, ctx.s(46.0));
        if self.phase == LockPhase::Granted {
            ctx.draw.fill_rounded_rect(input_row, 10.0, 10.0, accent.with_alpha(0.26));
            ctx.draw.stroke_rounded_rect(input_row, 10.0, 10.0, accent2, 1.5);
            let msg = if let Some(rw) = &self.last_reward {
                let trophy_note = if rw.new_trophies.is_empty() {
                    String::new()
                } else {
                    format!(" · {} new trophy", rw.new_trophies.len())
                };
                if rw.level_after > rw.level_before {
                    format!(
                        "ACCESS GRANTED · +{} XP · LEVEL UP {} -> {}!{trophy_note}",
                        rw.gained, rw.level_before, rw.level_after
                    )
                } else {
                    format!(
                        "ACCESS GRANTED · +{} XP ({} -> {}){trophy_note}",
                        rw.gained, rw.xp_before, rw.xp_after
                    )
                }
            } else {
                "ACCESS GRANTED".to_string()
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                input_row,
                &fam_disp,
                ctx.s(14.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                text_ink,
            );
        } else {
            let shake_x = if self.denying_timer > 0.0 {
                (self.denying_timer * 42.0).sin() * ctx.s(7.0)
            } else {
                0.0
            };
            let btn_w = ctx.s(112.0);
            let field_r = Rect::new(
                input_row.x + shake_x,
                input_row.y,
                input_row.w - btn_w - ctx.s(10.0),
                input_row.h,
            );
            let prev_len = self.prev_len;
            let submitted = draw_text_field(ctx, field_r, &mut self.pass_input, "lockscreen_pass");
            let new_len = self.pass_input.text.chars().count();
            if new_len > prev_len {
                if prev_len == 0 {
                    self.first_key_at = Some(Instant::now());
                }
                self.error_msg.clear();
            } else if new_len < prev_len {
                self.backspaces += 1;
            }
            self.prev_len = new_len;

            let unlock_r = Rect::new(input_row.right() - btn_w, input_row.y, btn_w, input_row.h);
            let clicked_unlock = draw_button(ctx, unlock_r, "Unlock", Some("lock_open"), true);
            if submitted || clicked_unlock {
                let pass = self.pass_input.text.clone();
                self.verify_passcode(state, &pass);
            }

            if !self.error_msg.is_empty() {
                let err_r = Rect::new(input_row.x, input_row.bottom() + ctx.s(8.0), card_w, ctx.s(22.0));
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &self.error_msg,
                    err_r,
                    &fam_ui,
                    ctx.s(12.0),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    Rgba::from_rgb_u8(242, 92, 96),
                );
            }
        }

        // 5. Bottom-left Media Controls Card (shown when a session exists)
        let bot_y = area.bottom() - ctx.s(112.0);
        if let Some(media) = state.media.clone() {
            let m_rect = Rect::new(edge_x, bot_y, ctx.s(360.0), ctx.s(84.0));
            ctx.draw.fill_rounded_rect(m_rect, 12.0, 12.0, panel_bg);
            ctx.draw.stroke_rounded_rect(m_rect, 12.0, 12.0, border_col, 1.0);

            let art_r = Rect::new(m_rect.x + ctx.s(10.0), m_rect.y + ctx.s(10.0), ctx.s(64.0), ctx.s(64.0));
            ctx.draw.fill_rounded_rect(art_r, 8.0, 8.0, accent.with_alpha(0.16));
            let _ = ctx.draw.draw_icon(ctx.fonts, "music_note", art_r, ctx.s(26.0), accent);

            let tx = art_r.right() + ctx.s(12.0);
            let tw = m_rect.right() - tx - ctx.s(12.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                if media.title.is_empty() { "Active Media" } else { &media.title },
                Rect::new(tx, m_rect.y + ctx.s(10.0), tw, ctx.s(20.0)),
                &fam_ui,
                ctx.s(13.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                text_ink,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &media.artist,
                Rect::new(tx, m_rect.y + ctx.s(30.0), tw, ctx.s(16.0)),
                &fam_ui,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                text_dim,
            );
            let ctrl_y = m_rect.y + ctx.s(50.0);
            let prev_r = Rect::new(tx, ctrl_y, ctx.s(30.0), ctx.s(26.0));
            let play_r = Rect::new(tx + ctx.s(36.0), ctrl_y, ctx.s(32.0), ctx.s(26.0));
            let next_r = Rect::new(tx + ctx.s(74.0), ctrl_y, ctx.s(30.0), ctx.s(26.0));
            if draw_button(ctx, prev_r, "", Some("skip_previous"), false) {
                let _ = MediaController::previous();
            }
            let pp_icon = if media.is_playing() { "pause" } else { "play_arrow" };
            if draw_button(ctx, play_r, "", Some(pp_icon), media.is_playing()) {
                let _ = MediaController::toggle_play_pause();
            }
            if draw_button(ctx, next_r, "", Some("skip_next"), false) {
                let _ = MediaController::next();
            }
        }

        // 6. Bottom-right Trophy strip + Quick Power/Suspend Menu
        let pwr_btn = Rect::new(
            area.right() - ctx.s(36.0) - ctx.s(46.0),
            area.bottom() - ctx.s(72.0),
            ctx.s(46.0),
            ctx.s(46.0),
        );
        if draw_button(ctx, pwr_btn, "", Some("power_settings_new"), self.sys_menu_open) {
            self.sys_menu_open = !self.sys_menu_open;
        }

        // Trophy strip beside power button
        let recent_count = state.lock_stats.achievements.len();
        let trophy_r = Rect::new(pwr_btn.x - ctx.s(220.0), pwr_btn.y, ctx.s(208.0), ctx.s(46.0));
        ctx.draw.fill_rounded_rect(trophy_r, 10.0, 10.0, panel_bg);
        ctx.draw.stroke_rounded_rect(trophy_r, 10.0, 10.0, border_col, 1.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("TROPHIES  {}/{}", recent_count, TROPHY_DEFS.len()),
            Rect::new(trophy_r.x + ctx.s(12.0), trophy_r.y + ctx.s(4.0), ctx.s(140.0), ctx.s(18.0)),
            &fam_mono,
            ctx.s(10.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            accent2.with_alpha(hud_alpha),
        );
        for slot in 0..5usize {
            let ic_r = Rect::new(
                trophy_r.x + ctx.s(12.0) + slot as f32 * ctx.s(36.0),
                trophy_r.y + ctx.s(22.0),
                ctx.s(22.0),
                ctx.s(20.0),
            );
            if let Some(id) = state.lock_stats.achievements.iter().rev().nth(slot) {
                if let Some(def) = trophy_by_id(id) {
                    draw_badge_icon(ctx, def.icon, ic_r, ctx.s(15.0), accent2);
                }
            } else {
                let _ = ctx.draw.draw_icon(ctx.fonts, "lock", ic_r, ctx.s(12.0), text_dim);
            }
        }

        // Collapsible quick Power/Suspend menu
        if self.sys_menu_open {
            let menu_w = ctx.s(236.0);
            let menu_h = ctx.s(164.0);
            let menu_r = Rect::new(pwr_btn.right() - menu_w, pwr_btn.y - menu_h - ctx.s(10.0), menu_w, menu_h);
            ctx.draw.fill_rounded_rect(menu_r, 12.0, 12.0, panel_bg);
            ctx.draw.stroke_rounded_rect(menu_r, 12.0, 12.0, border_col, 1.2);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "SYSTEM POWER (HOLD OR CLICK)",
                Rect::new(menu_r.x + ctx.s(12.0), menu_r.y + ctx.s(8.0), menu_w - ctx.s(24.0), ctx.s(18.0)),
                &fam_mono,
                ctx.s(10.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                accent,
            );
            let quick_actions = [
                ("Sleep", "bedtime", PowerAction::Sleep),
                ("Restart", "restart_alt", PowerAction::Restart),
                ("Shut down", "power_settings_new", PowerAction::Shutdown),
            ];
            for (idx, (lbl, icon, p_act)) in quick_actions.iter().enumerate() {
                let br = Rect::new(
                    menu_r.x + ctx.s(10.0),
                    menu_r.y + ctx.s(32.0) + idx as f32 * ctx.s(40.0),
                    menu_w - ctx.s(20.0),
                    ctx.s(34.0),
                );
                if ctx.input.clicked(br) {
                    self.sys_hold_idx = Some(idx);
                    self.sys_hold_progress = 0.0;
                }
                if self.sys_hold_idx == Some(idx) {
                    if ctx.input.left_down {
                        self.sys_hold_progress = (self.sys_hold_progress + dt * 1.4).min(1.0);
                        if self.sys_hold_progress >= 1.0 {
                            self.sys_hold_idx = None;
                            self.sys_menu_open = false;
                            state.actions.push(ShellAction::ExecutePower(*p_act));
                        }
                    } else {
                        // Single quick click also triggers Sleep safely; Restart/Shutdown need hold or double confirm
                        if idx == 0 {
                            state.actions.push(ShellAction::ExecutePower(*p_act));
                            self.sys_menu_open = false;
                        }
                        self.sys_hold_idx = None;
                        self.sys_hold_progress = 0.0;
                    }
                }
                draw_button(ctx, br, lbl, Some(icon), self.sys_hold_idx == Some(idx));
                if self.sys_hold_idx == Some(idx) && self.sys_hold_progress > 0.01 {
                    ctx.draw.fill_rounded_rect(
                        Rect::new(br.x, br.y, br.w * self.sys_hold_progress, br.h),
                        6.0,
                        6.0,
                        accent.with_alpha(0.35),
                    );
                }
            }
        }

        // 7. Trophy unlock toast notification overlay
        if self.trophy_toast_timer > 0.0 {
            if let Some(first) = self.recent_trophies.first() {
                let tw = ctx.s(340.0);
                let th = ctx.s(64.0);
                let toast_r = Rect::new(area.right() - tw - ctx.s(36.0), status_r.bottom() + ctx.s(14.0), tw, th);
                ctx.draw.fill_rounded_rect(toast_r, 12.0, 12.0, panel_bg);
                ctx.draw.stroke_rounded_rect(toast_r, 12.0, 12.0, accent2, 1.6);
                let ic_r = Rect::new(toast_r.x + ctx.s(12.0), toast_r.y + ctx.s(12.0), ctx.s(40.0), ctx.s(40.0));
                draw_badge_icon(ctx, first.icon, ic_r, ctx.s(26.0), accent2);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("TROPHY UNLOCKED: {}", first.name.to_uppercase()),
                    Rect::new(ic_r.right() + ctx.s(10.0), toast_r.y + ctx.s(10.0), tw - ctx.s(74.0), ctx.s(20.0)),
                    &fam_disp,
                    ctx.s(12.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent2,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    first.desc,
                    Rect::new(ic_r.right() + ctx.s(10.0), toast_r.y + ctx.s(32.0), tw - ctx.s(74.0), ctx.s(20.0)),
                    &fam_ui,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    text_ink,
                );
            }
        }
    }
}

// ── LockThemesPanel ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeGalleryTab {
    Desktop,
    Widgets,
    Lock,
}

pub struct LockThemesPanel {
    tab: ThemeGalleryTab,
    desk_cursor: usize,
    widget_cursor: usize,
    lock_cursor: usize,
    scroll: ScrollState,
    show_trophies: bool,
    dragging_widget: Option<String>,
    last_open_triple: (bool, bool, bool),
    open_anim: f32,
}

impl Default for LockThemesPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl LockThemesPanel {
    pub fn new() -> Self {
        Self {
            tab: ThemeGalleryTab::Lock,
            desk_cursor: 0,
            widget_cursor: 0,
            lock_cursor: 0,
            scroll: ScrollState::default(),
            show_trophies: false,
            dragging_widget: None,
            last_open_triple: (false, false, false),
            open_anim: 1.0,
        }
    }

    pub fn active_tab(&self) -> ThemeGalleryTab {
        self.tab
    }

    pub fn sync_from_open_panels(&mut self, state: &ShellState) {
        let triple = (
            state.is_open(PanelId::ThemesDesktop),
            state.is_open(PanelId::ThemesWidgets),
            state.is_open(PanelId::ThemesLock),
        );
        if triple != self.last_open_triple {
            if triple.0 && !self.last_open_triple.0 {
                self.tab = ThemeGalleryTab::Desktop;
                self.scroll.target = 0.0;
                self.open_anim = 0.0;
            } else if triple.1 && !self.last_open_triple.1 {
                self.tab = ThemeGalleryTab::Widgets;
                self.scroll.target = 0.0;
                self.open_anim = 0.0;
            } else if triple.2 && !self.last_open_triple.2 {
                self.tab = ThemeGalleryTab::Lock;
                self.scroll.target = 0.0;
                self.open_anim = 0.0;
            }
            self.last_open_triple = triple;
        }
    }

    fn close_all_theme_panels(state: &mut ShellState) {
        for p in [
            PanelId::ThemesDesktop,
            PanelId::ThemesWidgets,
            PanelId::ThemesLock,
        ] {
            state.actions.push(ShellAction::ClosePanel(p));
        }
    }

    pub(crate) fn render(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        pool: &mut ShaderSurfacePool,
        area: Rect,
    ) {
        let dt = ctx.input.dt.clamp(0.001, 0.05);
        self.open_anim = (self.open_anim + dt * 3.8).min(1.0);
        let pop = ease_out_back(self.open_anim, 0.7);

        // Backdrop scrim
        ctx.draw.fill_rect(area, Rgba::new(0.02, 0.02, 0.04, 0.55 * self.open_anim));

        let panel_w = (area.w * 0.88).clamp(680.0, 1180.0);
        let panel_h = (area.h * 0.88).clamp(480.0, 740.0);
        let scale_f = 0.94 + 0.06 * pop;
        let pw = panel_w * scale_f;
        let ph = panel_h * scale_f;
        let panel = Rect::new(area.center().x - pw * 0.5, area.center().y - ph * 0.5, pw, ph);

        if ctx.input.key_pressed(0x1B)
            || (ctx.input.left_pressed && !panel.contains(ctx.input.mouse_pos()))
        {
            Self::close_all_theme_panels(state);
            return;
        }
        if ctx.input.key_pressed(0x09) {
            self.tab = match self.tab {
                ThemeGalleryTab::Desktop => ThemeGalleryTab::Widgets,
                ThemeGalleryTab::Widgets => ThemeGalleryTab::Lock,
                ThemeGalleryTab::Lock => ThemeGalleryTab::Desktop,
            };
            self.scroll.target = 0.0;
            self.scroll.offset = 0.0;
        }

        let chrome = state.active_chrome(state.colors.role("surface_container_lowest"), 24.0);
        let _ = qs_render::draw_chrome_frame(ctx.draw, panel, &chrome);

        let inner = panel.inset(ctx.s(22.0), ctx.s(18.0));
        let accent = state.active_accent();
        let on_surf = state.colors.role("on_surface");
        let on_var = state.colors.role("on_surface_variant");
        let fam_disp = ctx.font_display().to_string();
        let fam_mono = ctx.font_mono().to_string();

        // Header
        let hdr_h = ctx.s(46.0);
        let hdr_r = Rect::new(inner.x, inner.y, inner.w, hdr_h);
        let title_icon = match self.tab {
            ThemeGalleryTab::Desktop => "palette",
            ThemeGalleryTab::Widgets => "widgets",
            ThemeGalleryTab::Lock => "lock",
        };
        let _ = ctx.draw.draw_icon(
            ctx.fonts,
            title_icon,
            Rect::new(hdr_r.x, hdr_r.y, ctx.s(32.0), hdr_h),
            ctx.s(22.0),
            accent,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Theme Gallery",
            Rect::new(hdr_r.x + ctx.s(36.0), hdr_r.y, ctx.s(190.0), hdr_h),
            &fam_disp,
            ctx.s(20.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            on_surf,
        );

        // Tabs: Desktop | Widgets | Lock screen
        let tab_bar_w = ctx.s(360.0);
        let tab_bar = Rect::new(
            hdr_r.center().x - tab_bar_w * 0.5,
            hdr_r.y + ctx.s(4.0),
            tab_bar_w,
            hdr_h - ctx.s(8.0),
        );
        let tabs = [
            ("Desktop", "palette"),
            ("Widgets", "widgets"),
            ("Lock Screen", "lock"),
        ];
        let cur_tab_idx = match self.tab {
            ThemeGalleryTab::Desktop => 0,
            ThemeGalleryTab::Widgets => 1,
            ThemeGalleryTab::Lock => 2,
        };
        if let Some(picked) = crate::kit::draw_tab_bar(ctx, tab_bar, &tabs, cur_tab_idx) {
            self.tab = match picked {
                0 => ThemeGalleryTab::Desktop,
                1 => ThemeGalleryTab::Widgets,
                _ => ThemeGalleryTab::Lock,
            };
            self.scroll.target = 0.0;
            self.scroll.offset = 0.0;
        }

        // Right-side header actions (Shuffle / Lock now / Close)
        let close_r = Rect::new(hdr_r.right() - ctx.s(36.0), hdr_r.y + ctx.s(5.0), ctx.s(36.0), ctx.s(36.0));
        if draw_button(ctx, close_r, "", Some("close"), false) {
            Self::close_all_theme_panels(state);
            return;
        }
        if self.tab == ThemeGalleryTab::Lock {
            let lock_now_r = Rect::new(close_r.x - ctx.s(112.0), close_r.y, ctx.s(104.0), ctx.s(36.0));
            if draw_button(ctx, lock_now_r, "Lock now", Some("lock"), true) {
                Self::close_all_theme_panels(state);
                state.actions.push(ShellAction::OpenPanel(PanelId::LockScreen));
            }
            let shuf_r = Rect::new(lock_now_r.x - ctx.s(116.0), close_r.y, ctx.s(108.0), ctx.s(36.0));
            if draw_button(ctx, shuf_r, "Shuffle", Some("refresh"), state.lock_config.shuffle)
                || ctx.input.key_pressed(b'S' as u16)
            {
                state.lock_config.shuffle = !state.lock_config.shuffle;
                let _ = save_json(&state.paths.config_dir.join("lockscreen.json"), &state.lock_config);
            }
            if ctx.input.key_pressed(b'L' as u16) {
                Self::close_all_theme_panels(state);
                state.actions.push(ShellAction::OpenPanel(PanelId::LockScreen));
            }
        }

        // Footer bar (shared XP, streak, trophy drawer toggle)
        let foot_h = ctx.s(42.0);
        let foot_r = Rect::new(inner.x, inner.bottom() - foot_h, inner.w, foot_h);
        ctx.draw.fill_rounded_rect(foot_r, 12.0, 12.0, state.colors.role("surface_container"));
        let stats_str = format!(
            "Lv.{} {}  ·  {} XP  ·  {}-day streak  ·  {}/{} trophies",
            state.lock_stats.level(),
            state.lock_stats.rank_name(),
            state.lock_stats.xp,
            state.lock_stats.streak,
            state.lock_stats.achievements.len(),
            TROPHY_DEFS.len()
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &stats_str,
            Rect::new(foot_r.x + ctx.s(14.0), foot_r.y, foot_r.w - ctx.s(190.0), foot_h),
            &fam_mono,
            ctx.s(11.5),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            on_surf,
        );
        let tr_btn = Rect::new(foot_r.right() - ctx.s(164.0), foot_r.y + ctx.s(5.0), ctx.s(154.0), foot_h - ctx.s(10.0));
        if draw_button(
            ctx,
            tr_btn,
            if self.show_trophies { "Hide Trophies" } else { "Trophy Cabinet" },
            None,
            self.show_trophies,
        ) {
            self.show_trophies = !self.show_trophies;
        }

        let body_r = Rect::new(
            inner.x,
            hdr_r.bottom() + ctx.s(14.0),
            inner.w,
            (foot_r.y - hdr_r.bottom() - ctx.s(26.0)).max(120.0),
        );

        if self.show_trophies {
            self.render_trophy_cabinet(ctx, state, body_r);
            return;
        }

        match self.tab {
            ThemeGalleryTab::Desktop => self.render_desktop_tab(ctx, state, body_r),
            ThemeGalleryTab::Widgets => self.render_widgets_tab(ctx, state, body_r),
            ThemeGalleryTab::Lock => self.render_lock_tab(ctx, state, pool, body_r),
        }
        let _ = on_var;
    }

    fn render_trophy_cabinet(&mut self, ctx: &mut UiCtx<'_>, state: &ShellState, area: Rect) {
        self.scroll.update(area, ctx.input);
        let _clip = AxisClipGuard::push(ctx.draw, area);
        let cols = if area.w > 900.0 { 4 } else { 2 };
        let gap = ctx.s(12.0);
        let cw = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = ctx.s(76.0);
        let start_y = area.y - self.scroll.offset;
        let accent = state.active_accent();
        let gold = Rgba::from_rgb_u8(232, 184, 72);
        let fam_ui = ctx.font_ui().to_string();

        for (i, t) in TROPHY_DEFS.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = Rect::new(
                area.x + col as f32 * (cw + gap),
                start_y + row as f32 * (ch + gap),
                cw,
                ch,
            );
            let unlocked = state.lock_stats.achievements.iter().any(|a| a == t.id);
            let bg = if unlocked {
                gold.with_alpha(0.16)
            } else {
                state.colors.role("surface_container")
            };
            ctx.draw.fill_rounded_rect(r, 12.0, 12.0, bg);
            ctx.draw.stroke_rounded_rect(
                r,
                12.0,
                12.0,
                if unlocked { gold } else { state.colors.role("outline_variant") },
                if unlocked { 1.5 } else { 1.0 },
            );
            let ic_r = Rect::new(r.x + ctx.s(10.0), r.y + ctx.s(14.0), ctx.s(36.0), ctx.s(44.0));
            if unlocked {
                draw_badge_icon(ctx, t.icon, ic_r, ctx.s(24.0), gold);
            } else {
                let _ = ctx.draw.draw_icon(
                    ctx.fonts,
                    "lock",
                    ic_r,
                    ctx.s(20.0),
                    state.colors.role("on_surface_variant").with_alpha(0.5),
                );
            }
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                t.name,
                Rect::new(ic_r.right() + ctx.s(8.0), r.y + ctx.s(12.0), cw - ctx.s(62.0), ctx.s(20.0)),
                &fam_ui,
                ctx.s(13.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                if unlocked { gold.lerp(Rgba::WHITE, 0.35) } else { state.colors.role("on_surface") },
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                t.desc,
                Rect::new(ic_r.right() + ctx.s(8.0), r.y + ctx.s(34.0), cw - ctx.s(62.0), ctx.s(32.0)),
                &fam_ui,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                state.colors.role("on_surface_variant"),
            );
        }
        let rows = (TROPHY_DEFS.len() + cols - 1) / cols;
        self.scroll.content_height = (rows as f32 * (ch + gap)).max(area.h);
        let _ = accent;
    }

    fn render_desktop_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let all = ThemeId::ALL;
        let strip_h = ctx.s(120.0);
        let cols = 6usize;
        let gap = ctx.s(8.0);
        let cw = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = ((strip_h - gap * 2.0) / 3.0).max(ctx.s(32.0));
        let active_id = state.active_theme_id();
        let fam_disp = ctx.font_display().to_string();
        let fam_ui = ctx.font_ui().to_string();
        let fam_mono = ctx.font_mono().to_string();

        if ctx.input.key_pressed(0x27) {
            self.desk_cursor = (self.desk_cursor + 1) % all.len();
        } else if ctx.input.key_pressed(0x25) {
            self.desk_cursor = (self.desk_cursor + all.len() - 1) % all.len();
        } else if ctx.input.key_pressed(0x28) {
            self.desk_cursor = (self.desk_cursor + cols).min(all.len() - 1);
        } else if ctx.input.key_pressed(0x26) {
            self.desk_cursor = self.desk_cursor.saturating_sub(cols);
        } else if ctx.input.key_pressed(0x0D) || ctx.input.key_pressed(0x20) {
            state.actions.push(ShellAction::SwitchTheme(all[self.desk_cursor]));
        }

        for (i, tid) in all.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cr = Rect::new(
                area.x + col as f32 * (cw + gap),
                area.y + row as f32 * (ch + gap),
                cw,
                ch,
            );
            let def = theme_for(*tid);
            let a1 = accent_of(*tid, &state.colors);
            let is_active = *tid == active_id;
            let is_sel = i == self.desk_cursor;
            let bg = if is_active {
                a1.with_alpha(0.24)
            } else if is_sel || ctx.input.hovered(cr) {
                state.colors.role("surface_container_high")
            } else {
                state.colors.role("surface_container")
            };
            ctx.draw.fill_rounded_rect(cr, 10.0, 10.0, bg);
            ctx.draw.stroke_rounded_rect(
                cr,
                10.0,
                10.0,
                if is_sel || is_active { a1 } else { state.colors.role("outline_variant") },
                if is_sel || is_active { 1.6 } else { 1.0 },
            );
            ctx.draw.draw_circle(Point::new(cr.x + ctx.s(14.0), cr.center().y), ctx.s(5.0), a1);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                if *tid == ThemeId::Plain { "Off (Plain)" } else { def.name },
                Rect::new(cr.x + ctx.s(26.0), cr.y, cw - ctx.s(32.0), ch),
                &fam_ui,
                ctx.s(11.5),
                if is_active { FontWeight::Bold } else { FontWeight::Medium },
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                state.colors.role("on_surface"),
            );
            if ctx.input.clicked(cr) {
                self.desk_cursor = i;
                state.actions.push(ShellAction::SwitchTheme(*tid));
            }
        }

        // Preview + Controls below strip
        let lower_y = area.y + strip_h + ctx.s(14.0);
        let lower_h = (area.bottom() - lower_y).max(120.0);
        let mock_w = (area.w * 0.54).min(lower_h * 1.6);
        let mock_h = mock_w * 10.0 / 16.0;
        let mock_r = Rect::new(area.x, lower_y, mock_w, mock_h);

        let sel_tid = all[self.desk_cursor];
        let sel_def = theme_for(sel_tid);
        let sel_a1 = accent_of(sel_tid, &state.colors);
        let sel_a2 = accent2_of(sel_tid, &state.colors);

        // Live miniature desktop preview
        ctx.draw.fill_rounded_rect(mock_r, 14.0, 14.0, state.colors.role("surface_container_lowest"));
        let _ = ctx.draw.draw_linear_gradient(
            mock_r,
            Point::new(mock_r.x, mock_r.y),
            Point::new(mock_r.right(), mock_r.bottom()),
            &[(0.0, sel_a1.with_alpha(0.28)), (1.0, sel_a2.with_alpha(0.18))],
            14.0,
        );
        // Mock bar
        let bar_r = Rect::new(mock_r.x + 12.0, mock_r.y + 8.0, mock_r.w - 24.0, 20.0);
        let bar_rad = sel_def.bar.radius(8.0, 20.0);
        ctx.draw.fill_rounded_rect(bar_r, bar_rad, bar_rad, state.colors.role("surface_container"));
        ctx.draw.stroke_rounded_rect(bar_r, bar_rad, bar_rad, sel_a1.with_alpha(0.6), 1.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("◆ 1  2  3     {}     BAT {}%", sel_def.name, state.battery.percentage),
            bar_r.inset(10.0, 0.0),
            &fam_mono,
            ctx.s(9.5),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );

        // Mock windows
        let wr = sel_def.window_look.rounding as f32 * 0.6;
        let w1 = Rect::new(mock_r.x + mock_r.w * 0.14, mock_r.y + mock_r.h * 0.24, mock_r.w * 0.36, mock_r.h * 0.50);
        let w2 = Rect::new(mock_r.x + mock_r.w * 0.44, mock_r.y + mock_r.h * 0.34, mock_r.w * 0.40, mock_r.h * 0.52);
        ctx.draw.fill_rounded_rect(w1, wr, wr, state.colors.role("surface_container").with_alpha(0.88));
        ctx.draw.stroke_rounded_rect(w1, wr, wr, state.colors.role("outline_variant"), 1.0);
        ctx.draw.fill_rounded_rect(w2, wr, wr, state.colors.role("surface_container_high").with_alpha(0.96));
        ctx.draw.stroke_rounded_rect(w2, wr, wr, sel_a1, 2.0);
        ctx.draw.stroke_rounded_rect(mock_r, 14.0, 14.0, state.colors.role("outline_variant"), 1.0);

        // Right-side controls column
        let ctrl_r = Rect::new(mock_r.right() + ctx.s(20.0), lower_y, area.right() - mock_r.right() - ctx.s(20.0), lower_h);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("{} — {}", sel_def.name, sel_def.tagline),
            Rect::new(ctrl_r.x, ctrl_r.y, ctrl_r.w, ctx.s(26.0)),
            &fam_disp,
            ctx.s(17.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            sel_def.description,
            Rect::new(ctrl_r.x, ctrl_r.y + ctx.s(30.0), ctrl_r.w, ctx.s(64.0)),
            &fam_ui,
            ctx.s(11.5),
            FontWeight::Regular,
            false,
            TextAlign::TopLeft,
            TextWrap::Wrap,
            state.colors.role("on_surface_variant"),
        );

        let use_btn = Rect::new(ctrl_r.x, ctrl_r.y + ctx.s(100.0), ctrl_r.w, ctx.s(36.0));
        let is_in_use = sel_tid == active_id;
        if draw_button(
            ctx,
            use_btn,
            if is_in_use { "Active Theme" } else { "Apply Desktop Theme" },
            Some("check"),
            is_in_use,
        ) && !is_in_use
        {
            state.actions.push(ShellAction::SwitchTheme(sel_tid));
        }

        // Screen effect selector
        let eff_y = use_btn.bottom() + ctx.s(14.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Screen Effect:",
            Rect::new(ctrl_r.x, eff_y, ctx.s(104.0), ctx.s(28.0)),
            &fam_ui,
            ctx.s(12.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );
        let modes = ["off", "subtle", "strong"];
        let mw = ((ctrl_r.w - ctx.s(108.0) - 12.0) / 3.0).max(48.0);
        for (i, m) in modes.iter().enumerate() {
            let mr = Rect::new(ctrl_r.x + ctx.s(108.0) + i as f32 * (mw + 6.0), eff_y, mw, ctx.s(28.0));
            if draw_button(ctx, mr, m, None, state.desktop_theme.screen_effect == *m) {
                state.desktop_theme.screen_effect = (*m).to_string();
                let _ = save_json(
                    &state.paths.config_dir.join("desktoptheme.json"),
                    &state.desktop_theme,
                );
            }
        }

        // Match lockscreen toggle
        let ml_y = eff_y + ctx.s(38.0);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Match Lock Screen to Desktop Theme",
            Rect::new(ctrl_r.x, ml_y, ctrl_r.w - ctx.s(56.0), ctx.s(26.0)),
            &fam_ui,
            ctx.s(12.0),
            FontWeight::Medium,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            state.colors.role("on_surface"),
        );
        if draw_toggle(
            ctx,
            Rect::new(ctrl_r.right() - ctx.s(46.0), ml_y + ctx.s(2.0), ctx.s(46.0), ctx.s(22.0)),
            state.desktop_theme.match_lock,
        ) {
            state.desktop_theme.match_lock = !state.desktop_theme.match_lock;
            let _ = save_json(
                &state.paths.config_dir.join("desktoptheme.json"),
                &state.desktop_theme,
            );
        }

        // Key theme changes list
        for (idx, ch) in sel_def.changes.iter().take(3).enumerate() {
            let cy = ml_y + ctx.s(34.0) + idx as f32 * ctx.s(22.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("• {}", ch.text),
                Rect::new(ctrl_r.x, cy, ctrl_r.w, ctx.s(20.0)),
                &fam_ui,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                state.colors.role("on_surface_variant"),
            );
        }
    }

    fn render_widgets_tab(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let fam_ui = ctx.font_ui().to_string();
        let fam_mono = ctx.font_mono().to_string();
        let widgets = [
            ("clock", "Desktop Clock", "Themed 18-face clock & lore"),
            ("music", "Music Widget", "Active SMTC track & album art"),
            ("sysmon", "System Monitor", "CPU, RAM & thermal readout"),
            ("quote", "Daily Quote", "Curated thought & wisdom"),
            ("lyrics", "Synced Lyrics", "Line-by-line LRCLIB lyrics"),
        ];
        if ctx.input.key_pressed(0x28) {
            self.widget_cursor = (self.widget_cursor + 1) % widgets.len();
        } else if ctx.input.key_pressed(0x26) {
            self.widget_cursor = (self.widget_cursor + widgets.len() - 1) % widgets.len();
        } else if ctx.input.key_pressed(0x0D) || ctx.input.key_pressed(0x20) {
            let id = widgets[self.widget_cursor].0;
            let cur = state.desktop_widgets.on.get(id).copied().unwrap_or(true);
            state.desktop_widgets.on.insert(id.into(), !cur);
            state.actions.push(ShellAction::SaveDesktopWidgets);
        } else if ctx.input.key_pressed(b'R' as u16) {
            state.desktop_widgets.positions = DesktopWidgetsConfig::default().positions;
            state.actions.push(ShellAction::SaveDesktopWidgets);
        }

        let mock_w = (area.w * 0.56).min(area.h * 1.6);
        let mock_h = mock_w * 10.0 / 16.0;
        let mock_r = Rect::new(area.x, area.y, mock_w, mock_h);
        let accent = state.active_accent();
        ctx.draw.fill_rounded_rect(mock_r, 14.0, 14.0, state.colors.role("surface_container_lowest"));
        ctx.draw.stroke_rounded_rect(mock_r, 14.0, 14.0, state.colors.role("outline_variant"), 1.0);

        for (id, _, _) in widgets {
            let on = state.desktop_widgets.on.get(id).copied().unwrap_or(true);
            let pos = state.desktop_widgets.positions.get(id).cloned().unwrap_or_default();
            let bw = ctx.s(82.0);
            let bh = ctx.s(30.0);
            let bx = mock_r.x + pos.x.clamp(0.04, 0.88) * (mock_r.w - bw);
            let by = mock_r.y + pos.y.clamp(0.05, 0.88) * (mock_r.h - bh);
            let wr = Rect::new(bx, by, bw, bh);
            if ctx.input.clicked(wr) {
                self.dragging_widget = Some(id.to_string());
            }
            if self.dragging_widget.as_deref() == Some(id) {
                if ctx.input.left_down {
                    let nx = ((ctx.input.mouse_x - mock_r.x - bw * 0.5) / (mock_r.w - bw).max(1.0)).clamp(0.02, 0.94);
                    let ny = ((ctx.input.mouse_y - mock_r.y - bh * 0.5) / (mock_r.h - bh).max(1.0)).clamp(0.02, 0.94);
                    if let Some(p) = state.desktop_widgets.positions.get_mut(id) {
                        p.x = nx;
                        p.y = ny;
                    }
                } else {
                    self.dragging_widget = None;
                    state.actions.push(ShellAction::SaveDesktopWidgets);
                }
            }
            ctx.draw.fill_rounded_rect(
                wr,
                8.0,
                8.0,
                if on { accent.with_alpha(0.28) } else { state.colors.role("surface_container").with_alpha(0.5) },
            );
            ctx.draw.stroke_rounded_rect(
                wr,
                8.0,
                8.0,
                if on { accent } else { state.colors.role("outline_variant") },
                1.2,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                id,
                wr,
                &fam_mono,
                ctx.s(11.0),
                FontWeight::SemiBold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                state.colors.role("on_surface"),
            );
        }

        // Right-side widget toggle list
        let list_x = mock_r.right() + ctx.s(20.0);
        let list_w = area.right() - list_x;
        for (i, (id, title, desc)) in widgets.iter().enumerate() {
            let row_r = Rect::new(list_x, area.y + i as f32 * ctx.s(62.0), list_w, ctx.s(54.0));
            let on = state.desktop_widgets.on.get(*id).copied().unwrap_or(true);
            ctx.draw.fill_rounded_rect(
                row_r,
                12.0,
                12.0,
                if on { accent.with_alpha(0.16) } else { state.colors.role("surface_container") },
            );
            ctx.draw.stroke_rounded_rect(
                row_r,
                12.0,
                12.0,
                if i == self.widget_cursor { accent } else { state.colors.role("outline_variant") },
                1.0,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                title,
                Rect::new(row_r.x + ctx.s(14.0), row_r.y + ctx.s(6.0), list_w - ctx.s(76.0), ctx.s(22.0)),
                &fam_ui,
                ctx.s(13.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                state.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                desc,
                Rect::new(row_r.x + ctx.s(14.0), row_r.y + ctx.s(28.0), list_w - ctx.s(76.0), ctx.s(18.0)),
                &fam_ui,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                state.colors.role("on_surface_variant"),
            );
            let tog_r = Rect::new(row_r.right() - ctx.s(56.0), row_r.center().y - ctx.s(12.0), ctx.s(44.0), ctx.s(24.0));
            if draw_toggle(ctx, tog_r, on) || (ctx.input.clicked(row_r) && !ctx.input.clicked(tog_r)) {
                self.widget_cursor = i;
                state.desktop_widgets.on.insert((*id).to_string(), !on);
                state.actions.push(ShellAction::SaveDesktopWidgets);
            }
        }
        let reset_r = Rect::new(list_x, area.y + widgets.len() as f32 * ctx.s(62.0) + ctx.s(6.0), ctx.s(190.0), ctx.s(34.0));
        if draw_button(ctx, reset_r, "Reset positions (R)", Some("restart_alt"), false) {
            state.desktop_widgets.positions = DesktopWidgetsConfig::default().positions;
            state.actions.push(ShellAction::SaveDesktopWidgets);
        }
    }

    fn render_lock_tab(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        pool: &mut ShaderSurfacePool,
        area: Rect,
    ) {
        let cols = if area.w > 900.0 { 3 } else { 2 };
        let gap = ctx.s(14.0);
        let cw = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let thumb_h = (cw - ctx.s(16.0)) * 9.0 / 16.0;
        let ch = thumb_h + ctx.s(82.0);
        let rows = (LOCK_THEMES.len() + cols - 1) / cols;

        if ctx.input.key_pressed(0x27) {
            self.lock_cursor = (self.lock_cursor + 1) % LOCK_THEMES.len();
        } else if ctx.input.key_pressed(0x25) {
            self.lock_cursor = (self.lock_cursor + LOCK_THEMES.len() - 1) % LOCK_THEMES.len();
        } else if ctx.input.key_pressed(0x28) {
            self.lock_cursor = (self.lock_cursor + cols).min(LOCK_THEMES.len() - 1);
        } else if ctx.input.key_pressed(0x26) {
            self.lock_cursor = self.lock_cursor.saturating_sub(cols);
        } else if ctx.input.key_pressed(0x0D) || ctx.input.key_pressed(0x20) {
            Self::toggle_or_select_lock(state, LOCK_THEMES[self.lock_cursor].id);
        } else if ctx.input.key_pressed(b'P' as u16) {
            Self::launch_preview(state, LOCK_THEMES[self.lock_cursor].id);
        }

        self.scroll.update(area, ctx.input);
        let _clip = AxisClipGuard::push(ctx.draw, area);
        let start_y = area.y - self.scroll.offset;
        let active_set = active_lock_ids(&state.lock_config.active);
        let primary_id = active_set[0];
        let accent = state.active_accent();
        let fam_ui = ctx.font_ui().to_string();

        for (i, spec) in LOCK_THEMES.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let card = Rect::new(
                area.x + col as f32 * (cw + gap),
                start_y + row as f32 * (ch + gap),
                cw,
                ch,
            );
            if card.bottom() < area.y - 20.0 || card.y > area.bottom() + 20.0 {
                continue;
            }
            let chosen = if state.lock_config.shuffle {
                active_set.contains(&spec.id)
            } else {
                spec.id == primary_id
            };
            let focused = i == self.lock_cursor;
            let card_bg = if focused || ctx.input.hovered(card) {
                state.colors.role("surface_container_high")
            } else {
                state.colors.role("surface_container")
            };
            ctx.draw.fill_rounded_rect(card, 16.0, 16.0, card_bg);
            ctx.draw.stroke_rounded_rect(
                card,
                16.0,
                16.0,
                if chosen { accent } else if focused { accent.with_alpha(0.5) } else { state.colors.role("outline_variant") },
                if chosen { 2.0 } else { 1.0 },
            );

            let thumb_r = Rect::new(card.x + ctx.s(8.0), card.y + ctx.s(8.0), cw - ctx.s(16.0), thumb_h);
            {
                let _thumb_clip = AxisClipGuard::push(ctx.draw, thumb_r);
                render_lock_theme_surface(
                    ctx,
                    state,
                    pool,
                    spec,
                    thumb_r,
                    ThemeRenderParams {
                        time: ctx.input.now_secs as f32,
                        intro: 1.0,
                        cells: 5,
                        lives: 3,
                        alarm: 0.0,
                        flash: 0.0,
                        is_thumb: true,
                        slot_prefix: "lt_thumb",
                    },
                );
            }

            // Active / In Rotation badge
            if chosen {
                let b_r = Rect::new(thumb_r.right() - ctx.s(92.0), thumb_r.y + ctx.s(6.0), ctx.s(86.0), ctx.s(22.0));
                ctx.draw.fill_rounded_rect(b_r, 11.0, 11.0, accent);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    if state.lock_config.shuffle { "In rotation" } else { "Active" },
                    b_r,
                    &fam_ui,
                    ctx.s(10.5),
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    state.colors.role("on_primary"),
                );
            }

            // Preview pill button
            let prev_btn = Rect::new(thumb_r.x + ctx.s(8.0), thumb_r.bottom() - ctx.s(30.0), ctx.s(84.0), ctx.s(24.0));
            let prev_clicked = draw_button(ctx, prev_btn, "Preview", Some("play_arrow"), false);
            if prev_clicked {
                Self::launch_preview(state, spec.id);
            } else if ctx.input.clicked(card) {
                self.lock_cursor = i;
                Self::toggle_or_select_lock(state, spec.id);
            }

            let title_y = thumb_r.bottom() + ctx.s(8.0);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{}  ·  {}", spec.title, spec.subtitle),
                Rect::new(card.x + ctx.s(12.0), title_y, cw - ctx.s(24.0), ctx.s(20.0)),
                &fam_ui,
                ctx.s(13.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                state.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                spec.description,
                Rect::new(card.x + ctx.s(12.0), title_y + ctx.s(22.0), cw - ctx.s(24.0), ctx.s(38.0)),
                &fam_ui,
                ctx.s(11.0),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                state.colors.role("on_surface_variant"),
            );
        }

        self.scroll.content_height = (rows as f32 * (ch + gap)).max(area.h);
    }

    fn toggle_or_select_lock(state: &mut ShellState, id: &str) {
        if state.lock_config.shuffle {
            if let Some(pos) = state.lock_config.active.iter().position(|x| x == id) {
                if state.lock_config.active.len() > 1 {
                    state.lock_config.active.remove(pos);
                }
            } else {
                state.lock_config.active.push(id.to_string());
            }
        } else {
            state.lock_config.active = vec![id.to_string()];
        }
        let _ = save_json(&state.paths.config_dir.join("lockscreen.json"), &state.lock_config);
    }

    fn launch_preview(state: &mut ShellState, id: &str) {
        state.lock_config.last = format!("__preview:{id}");
        Self::close_all_theme_panels(state);
        state.actions.push(ShellAction::OpenPanel(PanelId::LockScreen));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qs_themes::has_lock_theme;

    #[test]
    fn trophy_defs_and_unlock_progression_work() {
        assert_eq!(TROPHY_DEFS.len(), 16);
        assert!(trophy_by_id("player_one").is_some());
        assert!(trophy_by_id("legend").is_some());

        let mut stats = LockStats::default();
        stats.unlocks = 1;
        stats.streak = 7;
        stats.xp = 3302; // level 8
        let night = DateTime::from_local(2026, 6, 14, 2, 15, 0, 0); // Sunday 02:15 AM
        let earned = evaluate_trophies(&mut stats, &night, 5, 9.2, true, 10);
        let ids: Vec<&str> = earned.iter().map(|t| t.id).collect();
        for req in [
            "player_one",
            "night_owl",
            "weekend",
            "blink",
            "speed_demon",
            "clutch",
            "perfectionist",
            "on_fire",
        ] {
            assert!(ids.contains(&req), "missing expected trophy {req}");
        }
    }

    #[test]
    fn lock_theme_lookup_and_preview_verification_work() {
        assert_eq!(LOCK_THEMES.len(), 17);
        for spec in &LOCK_THEMES {
            assert!(has_lock_theme(spec.id));
            assert_eq!(lock_theme(spec.id).id, spec.id);
        }
        assert_eq!(lock_theme("nonexistent").id, "arcade");

        let mut state = ShellState::new(1366.0, 768.0);
        let mut view = LockScreenView::new();
        view.set_preview_theme("sekiro");
        assert_eq!(view.active_theme_spec().id, "sekiro");
        assert!(!view.verify_passcode(&mut state, "wrong"));
        assert_eq!(view.lives, 2);
        assert!(view.verify_passcode(&mut state, "ok"));
        assert_eq!(view.phase, LockPhase::Granted);
    }

    #[test]
    fn lock_themes_panel_syncs_tabs_from_open_panels() {
        let mut state = ShellState::new(1366.0, 768.0);
        let mut panel = LockThemesPanel::new();

        state.set_panel_open(PanelId::ThemesDesktop, true);
        panel.sync_from_open_panels(&state);
        assert_eq!(panel.active_tab(), ThemeGalleryTab::Desktop);

        state.set_panel_open(PanelId::ThemesWidgets, true);
        panel.sync_from_open_panels(&state);
        assert_eq!(panel.active_tab(), ThemeGalleryTab::Widgets);

        state.set_panel_open(PanelId::ThemesLock, true);
        panel.sync_from_open_panels(&state);
        assert_eq!(panel.active_tab(), ThemeGalleryTab::Lock);
    }
}
