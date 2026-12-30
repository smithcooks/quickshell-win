//! Desktop wallpaper layer (`wallpaper_transition.hlsl` across 18 modes, 17 `*_screen.hlsl`
//! post-process grades, 14 `desktop_*.hlsl` overlays + theme HUDs) and draggable/toggleable
//! DesktopWidgets (`ClockWidget` with all 18 clock faces, `MusicWidget`, `LyricsWidget`,
//! `SysmonWidget` with 40-pt sparkline + Terminal ASCII blocks, `QuoteWidget`, `CavaWidget`
//! with Bezier edit pucks, and fullscreen top/bottom `Visualizer` waves).

use super::{
    ensure_fallback_srv, ensure_ps_shader, ensure_shader_surface,
    preserve_aspect_crop_src_rect, preserve_aspect_crop_uv, rgba_arr, run_ps_pass,
    to_render_weight, ShaderSurface,
};
use crate::kit::{
    clamp_rect_to_screen, draw_button, draw_progress_bar, draw_widget_meter, format_duration_mmss,
    format_uptime, theme_chrome, UiCtx,
};
use crate::shell_state::{ShellAction, ShellState};
use qs_core::anim::ease_out_cubic;
use qs_core::color::Rgba;
use qs_core::config::{save_json, WidgetPos};
use qs_render::{
    BitmapCache, CornerShape, FontWeight, Point, Rect, TextAlign, TextWrap, TrimStyle,
};
use qs_sys::cava::CAVA_BARS;
use qs_sys::media::MediaController;
use qs_themes::lore::{
    current_username, Clocks, DateTime, Deco, Deep, Deva, Gothic, Heraldry, Hex, Neon, Press,
    Shinobi, Sky, Wabi, War, Waste, Xian,
};
use qs_themes::{ThemeId, WidgetFrameKind, WidgetWordKey, WidgetWords};
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D};

const TRANSITION_DURATION_SECS: f32 = 0.95;

// ── HLSL Constant Buffer Layouts (exact 16-byte aligned matches) ─────────────

#[repr(C)]
#[derive(Clone, Copy)]
struct WallpaperTransitionUniforms {
    edge_color: [f32; 4],
    from_rect: [f32; 4],
    to_rect: [f32; 4],
    progress: f32,
    mode: f32,
    aspect: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ScreenEffectUniforms {
    accent: [f32; 4],
    accent2: [f32; 4],
    strength: f32,
    strong_flag: f32,
    scanlines: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopStarsUniforms {
    veil_color: [f32; 4],
    tint_a: [f32; 4],
    tint_b: [f32; 4],
    item_width: f32,
    item_height: f32,
    star_scale: f32,
    veil: f32,
    nebula: f32,
    vignette: f32,
    opacity: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopInkUniforms {
    ink_color: [f32; 4],
    mist_color: [f32; 4],
    mote_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    ink: f32,
    mist: f32,
    motes: f32,
    mote_scale: f32,
    opacity: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopNeonUniforms {
    night_color: [f32; 4],
    neon_a: [f32; 4],
    neon_b: [f32; 4],
    item_width: f32,
    item_height: f32,
    shade: f32,
    spill: f32,
    haze: f32,
    rain: f32,
    line_scale: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopWashiUniforms {
    paper_color: [f32; 4],
    age_color: [f32; 4],
    gold_color: [f32; 4],
    gold_hi: [f32; 4],
    item_width: f32,
    item_height: f32,
    paper: f32,
    age: f32,
    seam: f32,
    line_scale: f32,
    opacity: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopDecoUniforms {
    gold_color: [f32; 4],
    jewel_color: [f32; 4],
    night_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    rise: f32,
    line_scale: f32,
    opacity: f32,
    _pad0: [f32; 3],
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
    _pad0: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopPressUniforms {
    paper_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    press: f32,
    cell: f32,
    fold: f32,
    opacity: f32,
    _pad0: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopDustUniforms {
    dust_color: [f32; 4],
    rust_color: [f32; 4],
    hazard_color: [f32; 4],
    grime_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    storm: f32,
    line_scale: f32,
    opacity: f32,
    _pad0: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct StarChartUniforms {
    ink_color: [f32; 4],
    brass_color: [f32; 4],
    sky_color: [f32; 4],
    milk_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    lst: f32,
    lat: f32,
    facing: f32,
    night: f32,
    boot: f32,
    line_scale: f32,
    veil: f32,
    strength: f32,
    opacity: f32,
    _pad0: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopAbyssUniforms {
    glow_color: [f32; 4],
    lume_color: [f32; 4],
    water_color: [f32; 4],
    sun_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    depth: f32,
    flood: f32,
    line_scale: f32,
    opacity: f32,
    _pad0: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopYantraUniforms {
    gold_color: [f32; 4],
    pigment_color: [f32; 4],
    ground_color: [f32; 4],
    bind_color: [f32; 4],
    centre: [f32; 2],
    item_width: f32,
    item_height: f32,
    boot: f32,
    line_scale: f32,
    strength: f32,
    size: f32,
    halo: f32,
    opacity: f32,
    _pad0: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopSiegeUniforms {
    smoke_color: [f32; 4],
    fire_color: [f32; 4],
    ember_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    boot: f32,
    line_scale: f32,
    opacity: f32,
    _pad0: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopSekiroUniforms {
    mist_color: [f32; 4],
    tint_a: [f32; 4],
    tint_b: [f32; 4],
    item_width: f32,
    item_height: f32,
    boot: f32,
    line_scale: f32,
    fall: f32,
    drift: f32,
    chrome: f32,
    unit: f32,
    opacity: f32,
    _pad0: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DesktopGrimoireUniforms {
    ash_color: [f32; 4],
    fire_color: [f32; 4],
    smoke_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    boot: f32,
    line_scale: f32,
    drift: f32,
    chrome: f32,
    unit: f32,
    opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CavaUniforms {
    accent_color: [f32; 4],
    item_width: f32,
    item_height: f32,
    opacity: f32,
    gap_px: f32,
    line_width_px: f32,
    bez_y0: f32,
    bez_y1: f32,
    bez_y2: f32,
    bez_y3: f32,
    bar_count: i32,
    style_mode: i32,
    orientation: i32,
    flip: i32,
    bez_enabled: i32,
    bez_fit: i32,
    _pad0: i32,
}

/// Maps each of the 18 desktop themes (`Plain` + 17 themes) to its `wallpaper_transition.hlsl` mode (`0..=17`).
pub const fn transition_mode_for_theme(theme: ThemeId) -> u32 {
    match theme {
        ThemeId::Plain => 0,       // grow
        ThemeId::Hud => 1,         // tiles
        ThemeId::Terminal => 2,    // scan
        ThemeId::Cosmos => 3,      // warp
        ThemeId::Zen => 4,         // fade
        ThemeId::Xianxia => 5,     // ink
        ThemeId::Cyberpunk => 6,   // glitch
        ThemeId::Wabisabi => 7,    // fusuma
        ThemeId::ArtDeco => 8,     // fan
        ThemeId::Gothic => 9,      // glass
        ThemeId::Newspaper => 10,  // press
        ThemeId::Wasteland => 11,  // dust
        ThemeId::Observatory => 12,// rule
        ThemeId::Abyss => 13,      // tide
        ThemeId::Devaloka => 14,   // lotus
        ThemeId::Siege => 15,      // fire
        ThemeId::Sekiro => 16,     // slash
        ThemeId::Grimoire => 17,   // smoke
    }
}

/// Resolves a wallpaper transition style name (`""`/`"theme"`, `"stay"`, or one of the 18 mode names).
pub fn transition_mode_from_style(style: &str, theme: ThemeId) -> Option<u32> {
    match style.trim().to_ascii_lowercase().as_str() {
        "stay" | "none" | "instant" => None,
        "" | "theme" | "auto" => Some(transition_mode_for_theme(theme)),
        "grow" => Some(0),
        "tiles" => Some(1),
        "scan" => Some(2),
        "warp" => Some(3),
        "fade" => Some(4),
        "ink" => Some(5),
        "glitch" => Some(6),
        "fusuma" => Some(7),
        "fan" => Some(8),
        "glass" => Some(9),
        "press" => Some(10),
        "dust" => Some(11),
        "rule" => Some(12),
        "tide" => Some(13),
        "lotus" => Some(14),
        "fire" => Some(15),
        "slash" => Some(16),
        "smoke" => Some(17),
        _ => Some(transition_mode_for_theme(theme)),
    }
}

fn screen_shader_name(theme: ThemeId) -> Option<&'static str> {
    match theme {
        ThemeId::Plain => None,
        ThemeId::Hud => Some("hud_screen"),
        ThemeId::Terminal => Some("terminal_screen"),
        ThemeId::Cosmos => Some("cosmos_screen"),
        ThemeId::Zen => Some("zen_screen"),
        ThemeId::Xianxia => Some("xianxia_screen"),
        ThemeId::Cyberpunk => Some("cyberpunk_screen"),
        ThemeId::Wabisabi => Some("wabisabi_screen"),
        ThemeId::ArtDeco => Some("artdeco_screen"),
        ThemeId::Gothic => Some("gothic_screen"),
        ThemeId::Newspaper => Some("newspaper_screen"),
        ThemeId::Wasteland => Some("wasteland_screen"),
        ThemeId::Observatory => Some("observatory_screen"),
        ThemeId::Abyss => Some("abyss_screen"),
        ThemeId::Devaloka => Some("devaloka_screen"),
        ThemeId::Siege => Some("siege_screen"),
        ThemeId::Sekiro => Some("sekiro_screen"),
        ThemeId::Grimoire => Some("grimoire_screen"),
    }
}

// ── WallpaperLayer ───────────────────────────────────────────────────────────

/// Renders the wallpaper background, `wallpaper_transition.hlsl` crossfades, `*_screen.hlsl`
/// post-processing grades, and active `desktop_*.hlsl` + theme HUD overlays.
pub struct WallpaperLayer {
    current_path: Option<PathBuf>,
    prev_path: Option<PathBuf>,
    transition_progress: f32,
    transition_active: bool,
    transition_mode: u32,
    last_theme: Option<ThemeId>,
    theme_boot: f32,
    pointer_poll_accum: f32,
    ambient_accum: f32,
    wall_surface: Option<ShaderSurface>,
    screen_surface: Option<ShaderSurface>,
    overlay_surface: Option<ShaderSurface>,
    baked_screen_sig: Option<String>,
    baked_overlay_sig: Option<String>,
    fallback_srv: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
}

impl Default for WallpaperLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl WallpaperLayer {
    pub fn new() -> Self {
        Self {
            current_path: None,
            prev_path: None,
            transition_progress: 1.0,
            transition_active: false,
            transition_mode: 0,
            last_theme: None,
            theme_boot: 1.0,
            pointer_poll_accum: 1.0,
            ambient_accum: 0.0,
            wall_surface: None,
            screen_surface: None,
            overlay_surface: None,
            baked_screen_sig: None,
            baked_overlay_sig: None,
            fallback_srv: None,
        }
    }

    pub fn current_path(&self) -> Option<&PathBuf> {
        self.current_path.as_ref()
    }

    pub fn transition_progress(&self) -> f32 {
        self.transition_progress
    }

    pub fn is_animating(&self, state: &ShellState) -> bool {
        let _ = state;
        self.transition_active || self.theme_boot < 0.999
    }

    pub fn tick_ambient(&mut self, state: &ShellState, dt: f32) -> bool {
        let has_ambient = matches!(
            state.active_theme_id(),
            ThemeId::Sekiro | ThemeId::Grimoire | ThemeId::Siege | ThemeId::Abyss
        );
        if !has_ambient {
            return false;
        }
        self.ambient_accum += dt.max(0.0);
        if self.ambient_accum >= 0.085 {
            self.ambient_accum = 0.0;
            true
        } else {
            false
        }
    }

    /// Triggers an explicit wallpaper change using `style` (`"stay"`, `"theme"`, or mode name).
    pub fn trigger_transition(&mut self, next_path: PathBuf, style: &str, theme: ThemeId) {
        if self.current_path.as_ref() == Some(&next_path) {
            return;
        }
        let had_prev = self.current_path.is_some();
        self.prev_path = self.current_path.take();
        self.current_path = Some(next_path);
        if had_prev {
            if let Some(mode) = transition_mode_from_style(style, theme) {
                self.transition_mode = mode;
                self.transition_progress = 0.0;
                self.transition_active = true;
                return;
            }
        }
        self.transition_progress = 1.0;
        self.transition_active = false;
    }

    fn sync_wallpaper_pointer(&mut self, state: &ShellState, dt: f32) {
        self.pointer_poll_accum += dt;
        if self.pointer_poll_accum < 0.15 && self.current_path.is_some() {
            return;
        }
        self.pointer_poll_accum = 0.0;
        let ptr_file = state.paths.current_wallpaper_pointer();
        let disk_path = std::fs::read_to_string(&ptr_file)
            .ok()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| !p.as_os_str().is_empty() && p.is_file())
            .or_else(|| state.local_wallpapers.first().cloned());

        if let Some(next) = disk_path {
            if self.current_path.as_ref() != Some(&next) {
                let style = state.settings.effective_choice_style();
                self.trigger_transition(next, style, state.active_theme_id());
            }
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let dt = ctx.input.dt.clamp(0.001, 0.05);
        self.sync_wallpaper_pointer(state, dt);

        if self.last_theme != Some(ctx.theme) {
            self.last_theme = Some(ctx.theme);
            self.theme_boot = 0.0;
        }
        if self.theme_boot < 1.0 {
            self.theme_boot = (self.theme_boot + dt * 1.4).min(1.0);
        }

        if self.transition_active {
            self.transition_progress += dt / TRANSITION_DURATION_SECS;
            if self.transition_progress >= 1.0 {
                self.transition_progress = 1.0;
                self.transition_active = false;
                self.prev_path = None;
            }
        }

        let sw = ctx.input.viewport_w.max(1.0);
        let sh = ctx.input.viewport_h.max(1.0);
        let full_rect = Rect::new(0.0, 0.0, sw, sh);
        let w_u32 = sw.round().max(1.0) as u32;
        let h_u32 = sh.round().max(1.0) as u32;

        // 1. Base wallpaper + transition + *_screen.hlsl post-process
        let screen_mode = state.desktop_theme.screen_effect.as_str();
        let want_screen_fx = screen_mode != "off" && ctx.theme.is_enabled();
        let screen_shader = if want_screen_fx {
            screen_shader_name(ctx.theme)
                .filter(|name| ensure_ps_shader(ctx.shaders, &state.paths, name))
        } else {
            None
        };

        let mut drew_via_gpu = false;
        let cur_path = self.current_path.clone();
        if let Some(ref cur) = cur_path {
            if self.transition_active {
                self.baked_screen_sig = None;
            }
            let screen_sig = if !self.transition_active {
                screen_shader.map(|sc| {
                    format!(
                        "{}|{}|{}|{}|{:?}|{:?}|{}x{}",
                        cur.display(),
                        ctx.theme.id(),
                        sc,
                        screen_mode,
                        ctx.accent.to_array(),
                        ctx.accent2.to_array(),
                        w_u32,
                        h_u32
                    )
                })
            } else {
                None
            };

            if let Some(ref sig) = screen_sig {
                if self.baked_screen_sig.as_deref() == Some(sig.as_str())
                    && self.screen_surface.is_some()
                {
                    self.wall_surface = None;
                    if let Some(sc_surf) = &self.screen_surface {
                        ctx.draw.draw_bitmap(&sc_surf.bitmap, full_rect, None, 1.0);
                        drew_via_gpu = true;
                    }
                }
            }

            if !drew_via_gpu && (self.transition_active || screen_shader.is_some()) {
                if ensure_ps_shader(ctx.shaders, &state.paths, "wallpaper_transition") {
                    let cur_key = BitmapCache::cover_cache_key(cur, w_u32, h_u32);
                    let cur_entry = ctx
                        .bitmaps
                        .get_or_load_file_cover(ctx.gpu, cur, w_u32, h_u32, true)
                        .ok()
                        .map(|e| (e.srv.clone(), e.width, e.height));
                    let prev_entry = self
                        .prev_path
                        .as_ref()
                        .and_then(|p| {
                            ctx.bitmaps
                                .get_or_load_file_cover(ctx.gpu, p, w_u32, h_u32, true)
                                .ok()
                        })
                        .map(|e| (e.srv.clone(), e.width, e.height));

                    let fallback = ensure_fallback_srv(
                        ctx.gpu,
                        &mut self.fallback_srv,
                        [18, 16, 22, 255],
                    );

                    let mut drop_wall_surface = false;
                    if let (Some((Some(to_srv), tw, th)), Ok(wall_surf)) = (
                        cur_entry,
                        ensure_shader_surface(&mut self.wall_surface, ctx.gpu, w_u32, h_u32),
                    ) {
                        let (from_srv, fw, fh) = match prev_entry {
                            Some((Some(s), w, h)) if self.transition_active => (s, w, h),
                            _ => (to_srv.clone(), tw, th),
                        };
                        let from_srv_ref = if self.transition_active {
                            from_srv
                        } else {
                            to_srv.clone()
                        };
                        let progress = if self.transition_active {
                            ease_out_cubic(self.transition_progress)
                        } else {
                            1.0
                        };
                        let mode = if self.transition_active {
                            self.transition_mode as f32
                        } else {
                            4.0
                        };
                        let uni = WallpaperTransitionUniforms {
                            edge_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                            from_rect: preserve_aspect_crop_uv(fw, fh, sw, sh),
                            to_rect: preserve_aspect_crop_uv(tw, th, sw, sh),
                            progress,
                            mode,
                            aspect: sw / sh,
                            opacity: 1.0,
                        };
                        let srvs = [Some(&from_srv_ref), Some(&to_srv)];
                        if run_ps_pass(
                            ctx.shaders,
                            ctx.gpu,
                            wall_surf,
                            "wallpaper_transition",
                            &uni,
                            &srvs,
                            true,
                            false,
                        )
                        .is_ok()
                        {
                            if let Some(sc_name) = screen_shader {
                                if let Ok(sc_surf) = ensure_shader_surface(
                                    &mut self.screen_surface,
                                    ctx.gpu,
                                    w_u32,
                                    h_u32,
                                ) {
                                    let strong = if screen_mode == "strong" { 1.0 } else { 0.0 };
                                    let sc_uni = ScreenEffectUniforms {
                                        accent: rgba_arr(ctx.accent),
                                        accent2: rgba_arr(ctx.accent2),
                                        strength: 1.0,
                                        strong_flag: strong,
                                        scanlines: strong,
                                        _pad0: 0.0,
                                    };
                                    let sc_srvs = [Some(&wall_surf.srv)];
                                    if run_ps_pass(
                                        ctx.shaders,
                                        ctx.gpu,
                                        sc_surf,
                                        sc_name,
                                        &sc_uni,
                                        &sc_srvs,
                                        false,
                                        false,
                                    )
                                    .is_ok()
                                    {
                                        ctx.draw.draw_bitmap(&sc_surf.bitmap, full_rect, None, 1.0);
                                        drew_via_gpu = true;
                                        if let Some(sig) = screen_sig {
                                            self.baked_screen_sig = Some(sig);
                                            drop_wall_surface = true;
                                            ctx.bitmaps.remove(&cur_key);
                                        }
                                    }
                                }
                            }
                            if !drew_via_gpu {
                                ctx.draw.draw_bitmap(&wall_surf.bitmap, full_rect, None, 1.0);
                                drew_via_gpu = true;
                            }
                        }
                    } else if let Some(fb) = fallback {
                        let _ = fb;
                    }
                    if drop_wall_surface {
                        self.wall_surface = None;
                    }
                }
            } else if !drew_via_gpu {
                if let Ok(cached) = ctx.bitmaps.get_or_load_file_cover(ctx.gpu, cur, w_u32, h_u32, false) {
                    self.baked_screen_sig = None;
                    self.wall_surface = None;
                    self.screen_surface = None;
                    let src = preserve_aspect_crop_src_rect(cached.width, cached.height, sw, sh);
                    ctx.draw.draw_bitmap(&cached.bitmap, full_rect, Some(src), 1.0);
                    drew_via_gpu = true;
                }
            }
        }

        if !drew_via_gpu {
            let bg = ctx.colors.role("background");
            let c2 = bg.tint(ctx.accent.with_alpha(0.24));
            let _ = ctx.draw.draw_linear_gradient(
                full_rect,
                Point::new(0.0, 0.0),
                Point::new(sw, sh),
                &[(0.0, bg), (1.0, c2)],
                0.0,
            );
        }

        // 2. Active `desktop_*.hlsl` shader overlay + D2D theme overlays
        self.render_theme_overlay(ctx, state, full_rect);
    }

    fn render_theme_overlay(&mut self, ctx: &mut UiCtx<'_>, state: &ShellState, full_rect: Rect) {
        if !ctx.theme.is_enabled() {
            self.overlay_surface = None;
            self.baked_overlay_sig = None;
            return;
        }
        let sw = full_rect.w;
        let sh = full_rect.h;
        let w_u32 = sw.round().max(1.0) as u32;
        let h_u32 = sh.round().max(1.0) as u32;
        let boot = ease_out_cubic(self.theme_boot);
        let now = state.now_local;

        // Try loading & drawing the theme's `desktop_*.hlsl` (or `star_chart.hlsl` for Observatory)
        let ps_drawn = self.draw_desktop_shader_overlay(ctx, state, w_u32, h_u32, boot, now);
        if ps_drawn {
            if let Some(surf) = &self.overlay_surface {
                ctx.draw.draw_bitmap(&surf.bitmap, full_rect, None, 1.0);
            }
        }

        // Complementary vector/HUD desktop overlays matching DesktopTheme definitions
        draw_theme_desktop_hud(ctx, state, full_rect, boot, now);
    }

    fn draw_desktop_shader_overlay(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        w_u32: u32,
        h_u32: u32,
        boot: f32,
        now: DateTime,
    ) -> bool {
        let sw = w_u32 as f32;
        let sh = h_u32 as f32;
        let t = ctx.input.now_secs as f32;
        let strong = state.desktop_theme.screen_effect == "strong";
        let opacity = if state.desktop_theme.screen_effect == "off" {
            0.55
        } else {
            0.95
        };

        let surf_ok = ensure_shader_surface(&mut self.overlay_surface, ctx.gpu, w_u32, h_u32).is_ok();
        if !surf_ok {
            return false;
        }

        let ps_stem = match ctx.theme {
            ThemeId::Cosmos => "desktop_stars",
            ThemeId::Xianxia => "desktop_ink",
            ThemeId::Cyberpunk => "desktop_neon",
            ThemeId::Wabisabi => "desktop_washi",
            ThemeId::ArtDeco => "desktop_deco",
            ThemeId::Gothic => "desktop_glass",
            ThemeId::Newspaper => "desktop_press",
            ThemeId::Wasteland => "desktop_dust",
            ThemeId::Observatory => "star_chart",
            ThemeId::Abyss => "desktop_abyss",
            ThemeId::Devaloka => "desktop_yantra",
            ThemeId::Siege => "desktop_siege",
            ThemeId::Sekiro => "desktop_sekiro",
            ThemeId::Grimoire => "desktop_grimoire",
            _ => {
                self.overlay_surface = None;
                self.baked_overlay_sig = None;
                return false;
            }
        };

        let is_dynamic = matches!(
            ctx.theme,
            ThemeId::Abyss
                | ThemeId::Observatory
                | ThemeId::Sekiro
                | ThemeId::Grimoire
                | ThemeId::Siege
        ) || boot < 0.999;

        let overlay_sig = if !is_dynamic {
            Some(format!(
                "{}|{}|{:?}|{:?}|{}x{}",
                ps_stem,
                state.desktop_theme.screen_effect,
                ctx.accent.to_array(),
                ctx.accent2.to_array(),
                w_u32,
                h_u32
            ))
        } else {
            None
        };

        if let Some(ref sig) = overlay_sig {
            if self.baked_overlay_sig.as_deref() == Some(sig.as_str()) {
                return true;
            }
        }

        if !ensure_ps_shader(ctx.shaders, &state.paths, ps_stem) {
            return false;
        }
        let surf = self.overlay_surface.as_ref().expect("overlay surface");

        let res = match ctx.theme {
            ThemeId::Cosmos => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_stars",
                &DesktopStarsUniforms {
                    veil_color: rgba_arr(Rgba::from_rgb_u8(6, 8, 18).set_alpha(1.0)),
                    tint_a: rgba_arr(ctx.accent.set_alpha(1.0)),
                    tint_b: rgba_arr(ctx.accent2.set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    star_scale: 1.0,
                    veil: if strong { 0.48 } else { 0.32 } * boot,
                    nebula: 0.72 * boot,
                    vignette: 0.65 * boot,
                    opacity,
                    _pad0: 0.0,
                },
                &[],
                true,
                true,
            ),
            ThemeId::Xianxia => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_ink",
                &DesktopInkUniforms {
                    ink_color: rgba_arr(Rgba::from_rgb_u8(10, 12, 16).set_alpha(1.0)),
                    mist_color: rgba_arr(ctx.colors.role("surface_bright").set_alpha(1.0)),
                    mote_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    ink: 0.62 * boot,
                    mist: 0.52 * boot,
                    motes: 0.68 * boot,
                    mote_scale: 1.0,
                    opacity,
                    _pad0: 0.0,
                },
                &[],
                true,
                true,
            ),
            ThemeId::Cyberpunk => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_neon",
                &DesktopNeonUniforms {
                    night_color: rgba_arr(Rgba::from_rgb_u8(8, 6, 18).set_alpha(1.0)),
                    neon_a: rgba_arr(ctx.accent.set_alpha(1.0)),
                    neon_b: rgba_arr(ctx.accent2.set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    shade: if strong { 0.42 } else { 0.25 } * boot,
                    spill: 0.65 * boot,
                    haze: 0.55 * boot,
                    rain: 0.58 * boot,
                    line_scale: 1.0,
                    opacity,
                },
                &[],
                true,
                true,
            ),
            ThemeId::Wabisabi => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_washi",
                &DesktopWashiUniforms {
                    paper_color: rgba_arr(Rgba::from_rgb_u8(236, 228, 210).set_alpha(1.0)),
                    age_color: rgba_arr(Rgba::from_rgb_u8(120, 92, 62).set_alpha(1.0)),
                    gold_color: rgba_arr(Rgba::from_rgb_u8(212, 168, 72).set_alpha(1.0)),
                    gold_hi: rgba_arr(Rgba::from_rgb_u8(255, 228, 150).set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    paper: 0.26 * boot,
                    age: 0.45 * boot,
                    seam: 0.85 * boot,
                    line_scale: 1.0,
                    opacity,
                    _pad0: 0.0,
                },
                &[],
                true,
                true,
            ),
            ThemeId::ArtDeco => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_deco",
                &DesktopDecoUniforms {
                    gold_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                    jewel_color: rgba_arr(ctx.accent2.set_alpha(1.0)),
                    night_color: rgba_arr(Rgba::from_rgb_u8(10, 10, 14).set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    rise: boot,
                    line_scale: 1.0,
                    opacity,
                    _pad0: [0.0; 3],
                },
                &[],
                true,
                true,
            ),
            ThemeId::Gothic => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_glass",
                &DesktopGlassUniforms {
                    glass_a: rgba_arr(ctx.accent.set_alpha(1.0)),
                    glass_b: rgba_arr(ctx.accent2.set_alpha(1.0)),
                    glass_c: rgba_arr(ctx.colors.role("primary").set_alpha(1.0)),
                    glass_d: rgba_arr(ctx.colors.role("tertiary").set_alpha(1.0)),
                    stone_color: rgba_arr(Rgba::from_rgb_u8(22, 18, 26).set_alpha(1.0)),
                    candle_color: rgba_arr(Rgba::from_rgb_u8(255, 198, 120).set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    light: if strong { 0.88 } else { 0.65 } * boot,
                    line_scale: 1.0,
                    opacity,
                    _pad0: [0.0; 3],
                },
                &[],
                true,
                true,
            ),
            ThemeId::Newspaper => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_press",
                &DesktopPressUniforms {
                    paper_color: rgba_arr(Rgba::from_rgb_u8(236, 230, 214).set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    press: boot,
                    cell: 5.5,
                    fold: 0.72 * boot,
                    opacity: opacity * 0.42,
                    _pad0: [0.0; 2],
                },
                &[],
                true,
                true,
            ),
            ThemeId::Wasteland => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_dust",
                &DesktopDustUniforms {
                    dust_color: rgba_arr(Rgba::from_rgb_u8(192, 148, 96).set_alpha(1.0)),
                    rust_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                    hazard_color: rgba_arr(ctx.accent2.set_alpha(1.0)),
                    grime_color: rgba_arr(Rgba::from_rgb_u8(36, 28, 20).set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    storm: if strong { 0.8 } else { 0.52 } * boot,
                    line_scale: 1.0,
                    opacity,
                    _pad0: [0.0; 3],
                },
                &[],
                true,
                true,
            ),
            ThemeId::Observatory => {
                let site = Sky::current_site();
                let lst = Sky::lst(now, site.lon) as f32;
                let sun = Sky::sun(now);
                let alt = Sky::alt_az(sun.ra, sun.dec, lst as f64, site.lat).alt;
                let night = ((-alt - 2.0) / 14.0).clamp(0.15, 1.0) as f32;
                run_ps_pass(
                    ctx.shaders,
                    ctx.gpu,
                    surf,
                    "star_chart",
                    &StarChartUniforms {
                        ink_color: rgba_arr(ctx.accent.with_alpha(0.55)),
                        brass_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                        sky_color: rgba_arr(Rgba::from_rgb_u8(8, 12, 24).set_alpha(1.0)),
                        milk_color: rgba_arr(ctx.accent2.with_alpha(0.35)),
                        item_width: sw,
                        item_height: sh,
                        lst,
                        lat: site.lat as f32,
                        facing: 180.0,
                        night,
                        boot,
                        line_scale: 1.0,
                        veil: 0.35,
                        strength: 0.82,
                        opacity,
                        _pad0: 0.0,
                    },
                    &[],
                    true,
                    true,
                )
            }
            ThemeId::Abyss => {
                let depth_m = Deep::depth_at(now);
                let shade = Deep::shade(depth_m) as f32;
                run_ps_pass(
                    ctx.shaders,
                    ctx.gpu,
                    surf,
                    "desktop_abyss",
                    &DesktopAbyssUniforms {
                        glow_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                        lume_color: rgba_arr(ctx.accent2.set_alpha(1.0)),
                        water_color: rgba_arr(Rgba::from_rgb_u8(6, 28, 46).set_alpha(1.0)),
                        sun_color: rgba_arr(Rgba::from_rgb_u8(120, 210, 230).set_alpha(1.0)),
                        item_width: sw,
                        item_height: sh,
                        depth: shade,
                        flood: boot,
                        line_scale: 1.0,
                        opacity,
                        _pad0: [0.0; 2],
                    },
                    &[],
                    true,
                    true,
                )
            }
            ThemeId::Devaloka => {
                let size = (sw.min(sh) * 0.14).clamp(64.0, 140.0);
                run_ps_pass(
                    ctx.shaders,
                    ctx.gpu,
                    surf,
                    "desktop_yantra",
                    &DesktopYantraUniforms {
                        gold_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                        pigment_color: rgba_arr(ctx.accent2.set_alpha(1.0)),
                        ground_color: rgba_arr(Rgba::from_rgb_u8(18, 10, 8).set_alpha(0.85)),
                        bind_color: rgba_arr(Rgba::from_rgb_u8(245, 200, 90).set_alpha(1.0)),
                        centre: [sw - size - 48.0, size + 68.0],
                        item_width: sw,
                        item_height: sh,
                        boot,
                        line_scale: 1.0,
                        strength: 0.9,
                        size,
                        halo: 0.72,
                        opacity,
                        _pad0: [0.0; 2],
                    },
                    &[],
                    true,
                    true,
                )
            }
            ThemeId::Siege => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_siege",
                &DesktopSiegeUniforms {
                    smoke_color: rgba_arr(Rgba::from_rgb_u8(24, 22, 24).set_alpha(1.0)),
                    fire_color: rgba_arr(Rgba::from_rgb_u8(235, 110, 32).set_alpha(1.0)),
                    ember_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    boot,
                    line_scale: 1.0,
                    opacity,
                    _pad0: [0.0; 3],
                },
                &[],
                true,
                true,
            ),
            ThemeId::Sekiro => {
                let season = Shinobi::season(now);
                run_ps_pass(
                    ctx.shaders,
                    ctx.gpu,
                    surf,
                    "desktop_sekiro",
                    &DesktopSekiroUniforms {
                        mist_color: rgba_arr(Rgba::from_rgb_u8(20, 22, 28).set_alpha(1.0)),
                        tint_a: rgba_arr(ctx.accent2.set_alpha(1.0)),
                        tint_b: rgba_arr(ctx.accent.set_alpha(1.0)),
                        item_width: sw,
                        item_height: sh,
                        boot,
                        line_scale: 1.0,
                        fall: season.fall as f32,
                        drift: t * 28.0,
                        chrome: 1.0,
                        unit: 1.0,
                        opacity,
                        _pad0: [0.0; 3],
                    },
                    &[],
                    true,
                    true,
                )
            }
            ThemeId::Grimoire => run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                surf,
                "desktop_grimoire",
                &DesktopGrimoireUniforms {
                    ash_color: rgba_arr(ctx.accent2.set_alpha(1.0)),
                    fire_color: rgba_arr(ctx.accent.set_alpha(1.0)),
                    smoke_color: rgba_arr(Rgba::from_rgb_u8(12, 8, 14).set_alpha(1.0)),
                    item_width: sw,
                    item_height: sh,
                    boot,
                    line_scale: 1.0,
                    drift: t * 22.0,
                    chrome: 1.0,
                    unit: 1.0,
                    opacity,
                },
                &[],
                true,
                true,
            ),
            _ => return false,
        };
        if res.is_ok() {
            self.baked_overlay_sig = overlay_sig;
            true
        } else {
            self.baked_overlay_sig = None;
            false
        }
    }
}

fn draw_theme_desktop_hud(
    ctx: &mut UiCtx<'_>,
    state: &ShellState,
    rect: Rect,
    boot: f32,
    now: DateTime,
) {
    let sw = rect.w;
    let sh = rect.h;
    let fam = ctx.font_ui().to_string();
    let mono = ctx.font_mono().to_string();
    let a = boot.clamp(0.0, 1.0);

    match ctx.theme {
        ThemeId::Hud => {
            // Dot grid + glowing corner brackets + player level badge
            let dot_col = ctx.accent.with_alpha(0.14 * a);
            let step = 48.0;
            let mut y = 64.0;
            while y < sh - 48.0 {
                let mut x = 48.0;
                while x < sw - 48.0 {
                    ctx.draw.draw_circle(Point::new(x, y), 1.0, dot_col);
                    x += step;
                }
                y += step;
            }
            let arm = 26.0;
            let m = 18.0;
            let bc = ctx.accent.with_alpha(0.7 * a);
            for (cx, cy, sx, sy) in [
                (m, m + 42.0, 1.0, 1.0),
                (sw - m, m + 42.0, -1.0, 1.0),
                (m, sh - m, 1.0, -1.0),
                (sw - m, sh - m, -1.0, -1.0),
            ] {
                ctx.draw.draw_line(Point::new(cx, cy), Point::new(cx + sx * arm, cy), bc, 2.0);
                ctx.draw.draw_line(Point::new(cx, cy), Point::new(cx, cy + sy * arm), bc, 2.0);
            }
            let lvl = state.lock_stats.level();
            let badge = format!("P1 // LV {:02} {}", lvl, state.lock_stats.rank_name());
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &badge,
                Rect::new(m + 8.0, m + 46.0, 260.0, 22.0),
                &mono,
                11.0,
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent.with_alpha(0.85 * a),
            );
        }
        ThemeId::Terminal => {
            let m = 18.0;
            let frame = Rect::new(m, m + 42.0, sw - m * 2.0, sh - m * 2.0 - 42.0);
            ctx.draw
                .stroke_rect(frame, ctx.accent.with_alpha(0.32 * a), 1.0);
            let hdr = format!(
                "{}@{} :: tty1 :: up {}",
                current_username("op"),
                qs_themes::lore::current_hostname("win10"),
                format_uptime(state.vitals.uptime_secs)
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &hdr,
                Rect::new(frame.x + 10.0, frame.y + 6.0, 420.0, 20.0),
                &mono,
                11.0,
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent.with_alpha(0.75 * a),
            );
        }
        ThemeId::Zen => {
            let edge = ctx.colors.role("scrim").with_alpha(0.18 * a);
            ctx.draw.stroke_rect(rect.inset(6.0, 6.0), edge, 12.0);
        }
        ThemeId::Cyberpunk => {
            let sign = format!("電脳都市 // {}", Neon::shift(now));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &sign,
                Rect::new(sw - 290.0, 56.0, 265.0, 24.0),
                &mono,
                12.0,
                FontWeight::Bold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ctx.accent2.with_alpha(0.85 * a),
            );
        }
        ThemeId::Observatory => {
            let site = Sky::current_site();
            let star = Sky::culminating(now, &site);
            let msg = if star.is_empty() {
                Sky::site_line(&site)
            } else {
                format!("{}  ·  Culminating: {}", Sky::site_line(&site), star)
            };
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                Rect::new(sw - 420.0, sh - 34.0, 396.0, 22.0),
                &fam,
                11.5,
                FontWeight::Regular,
                true,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ctx.accent.with_alpha(0.8 * a),
            );
        }
        ThemeId::Abyss => {
            let depth = Deep::depth_at(now);
            let zone = Deep::zone_at(depth);
            let msg = format!(
                "{} ({})  ·  {}  ·  {:.1} bar",
                zone.name.to_uppercase(),
                zone.latin,
                Deep::metres(depth),
                Deep::pressure(depth)
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                Rect::new(24.0, sh - 34.0, 420.0, 22.0),
                &mono,
                11.0,
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent.with_alpha(0.85 * a),
            );
        }
        ThemeId::Devaloka => {
            let site = Sky::current_site();
            let p = Deva::panchang(now, &site);
            let msg = format!("{}  ·  {}  ·  {}", p.tithi_line, p.nakshatra_name, p.ritu_name);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                Rect::new(sw - 340.0, 210.0, 316.0, 24.0),
                &fam,
                11.5,
                FontWeight::Medium,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ctx.accent.with_alpha(0.88 * a),
            );
        }
        ThemeId::Siege => {
            let arms = Heraldry::arms_for_current_user(ctx.accent);
            let msg = format!(
                "{}  ·  Day {} of Siege  ·  {}",
                War::hold_name(),
                War::siege_day(now),
                arms.motto
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                Rect::new(24.0, sh - 34.0, 520.0, 22.0),
                &fam,
                11.5,
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent2.with_alpha(0.88 * a),
            );
        }
        ThemeId::Sekiro => {
            let stretch = Shinobi::stretch(now);
            let vit_frac = if state.battery.present {
                (state.battery.percentage as f32 / 100.0).clamp(0.0, 1.0)
            } else {
                (1.0 - state.vitals.cpu_percent / 100.0).clamp(0.15, 1.0)
            };
            let vit_bar = Rect::new(28.0, sh - 46.0, 180.0, 8.0);
            ctx.draw.fill_rect(vit_bar, Rgba::from_rgba_u8(20, 16, 16, 190));
            ctx.draw.fill_rect(
                Rect::new(vit_bar.x, vit_bar.y, vit_bar.w * vit_frac, vit_bar.h),
                ctx.accent.with_alpha(0.92 * a),
            );
            ctx.draw
                .stroke_rect(vit_bar, ctx.accent2.with_alpha(0.65 * a), 1.0);
            // Two resurrection nodes above vitality bar
            for i in 0..2 {
                let nc = Point::new(38.0 + i as f32 * 20.0, sh - 60.0);
                ctx.draw.draw_circle(nc, 6.0, ctx.accent.with_alpha(0.85 * a));
                ctx.draw.stroke_circle(nc, 6.0, ctx.accent2.with_alpha(0.9 * a), 1.0);
            }
            let place = format!("{}  ·  {}", Shinobi::IDOL_KANJI, Shinobi::place(&stretch));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &place,
                Rect::new(28.0, sh - 32.0, 360.0, 20.0),
                &fam,
                11.0,
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent2.with_alpha(0.88 * a),
            );
        }
        ThemeId::Grimoire => {
            let moon = Hex::moon_at(now);
            let msg = format!(
                "{}  ·  {} ({:.0}% lit)  ·  {}",
                Hex::witching(now),
                moon.name,
                moon.illum * 100.0,
                Hex::MOTTO
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &msg,
                Rect::new(24.0, sh - 34.0, 520.0, 22.0),
                &fam,
                11.5,
                FontWeight::Regular,
                true,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent2.with_alpha(0.85 * a),
            );
        }
        _ => {}
    }
}

// ── Clock Faces (All 18) ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClockFace {
    Plain,
    Hud,
    Terminal,
    Cosmos,
    Zen,
    Xianxia,
    Cyberpunk,
    Wabisabi,
    ArtDeco,
    Gothic,
    Newspaper,
    Wasteland,
    Observatory,
    Abyss,
    Devaloka,
    Siege,
    Sekiro,
    Grimoire,
}

impl ClockFace {
    pub const ALL: [Self; 18] = [
        Self::Plain,
        Self::Hud,
        Self::Terminal,
        Self::Cosmos,
        Self::Zen,
        Self::Xianxia,
        Self::Cyberpunk,
        Self::Wabisabi,
        Self::ArtDeco,
        Self::Gothic,
        Self::Newspaper,
        Self::Wasteland,
        Self::Observatory,
        Self::Abyss,
        Self::Devaloka,
        Self::Siege,
        Self::Sekiro,
        Self::Grimoire,
    ];

    pub const fn from_theme(theme: ThemeId) -> Self {
        match theme {
            ThemeId::Plain => Self::Plain,
            ThemeId::Hud => Self::Hud,
            ThemeId::Terminal => Self::Terminal,
            ThemeId::Cosmos => Self::Cosmos,
            ThemeId::Zen => Self::Zen,
            ThemeId::Xianxia => Self::Xianxia,
            ThemeId::Cyberpunk => Self::Cyberpunk,
            ThemeId::Wabisabi => Self::Wabisabi,
            ThemeId::ArtDeco => Self::ArtDeco,
            ThemeId::Gothic => Self::Gothic,
            ThemeId::Newspaper => Self::Newspaper,
            ThemeId::Wasteland => Self::Wasteland,
            ThemeId::Observatory => Self::Observatory,
            ThemeId::Abyss => Self::Abyss,
            ThemeId::Devaloka => Self::Devaloka,
            ThemeId::Siege => Self::Siege,
            ThemeId::Sekiro => Self::Sekiro,
            ThemeId::Grimoire => Self::Grimoire,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Plain => "Default",
            Self::Hud => "Stage",
            Self::Terminal => "Prompt",
            Self::Cosmos => "Orbital",
            Self::Zen => "Still",
            Self::Xianxia => "Scroll",
            Self::Cyberpunk => "Neon",
            Self::Wabisabi => "Enso",
            Self::ArtDeco => "Elevator",
            Self::Gothic => "Rose",
            Self::Newspaper => "Broadsheet",
            Self::Wasteland => "Survival",
            Self::Observatory => "Astrolabe",
            Self::Abyss => "Dive Watch",
            Self::Devaloka => "Konark",
            Self::Siege => "Buckler",
            Self::Sekiro => "Posture",
            Self::Grimoire => "Planetary",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

/// Builds a compact Unicode block sparkline string (e.g. `▁▃▅█`) for `Terminal` SysmonWidget.
pub fn build_ascii_sparkline(samples: &[f32], max_points: usize) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    if samples.is_empty() || max_points == 0 {
        return String::new();
    }
    let start = samples.len().saturating_sub(max_points);
    samples[start..]
        .iter()
        .map(|&v| {
            let idx = ((v.clamp(0.0, 100.0) / 100.0) * 7.0).round() as usize;
            BLOCKS[idx.min(7)]
        })
        .collect()
}

// ── DesktopWidgets ───────────────────────────────────────────────────────────

/// Renders and manages all draggable/toggleable desktop widgets (`ClockWidget`, `MusicWidget`,
/// `LyricsWidget`, `SysmonWidget`, `QuoteWidget`, `CavaWidget`, and fullscreen `Visualizer`).
pub struct DesktopWidgets {
    pub clock_face_override: Option<ClockFace>,
    drag_offset: Point,
    active_cava_puck: Option<usize>,
    cava_data_tex: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    cava_widget_surface: Option<ShaderSurface>,
    vis_top_surface: Option<ShaderSurface>,
    vis_bot_surface: Option<ShaderSurface>,
    album_art_key: String,
}

impl Default for DesktopWidgets {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopWidgets {
    pub fn new() -> Self {
        Self {
            clock_face_override: None,
            drag_offset: Point::ZERO,
            active_cava_puck: None,
            cava_data_tex: None,
            cava_widget_surface: None,
            vis_top_surface: None,
            vis_bot_surface: None,
            album_art_key: String::new(),
        }
    }

    pub fn is_animating(&self, state: &ShellState) -> bool {
        (state.cava_config.enabled || state.cava_vis_enabled) && !state.cava_snapshot.is_silent
    }

    pub fn is_widget_enabled(state: &ShellState, id: &str) -> bool {
        state.desktop_widgets.on.get(id).copied().unwrap_or(true)
    }

    pub fn set_widget_enabled(state: &mut ShellState, id: &str, on: bool) {
        state.desktop_widgets.on.insert(id.to_string(), on);
        state.actions.push(ShellAction::SaveDesktopWidgets);
    }

    pub fn toggle_widget(state: &mut ShellState, id: &str) -> bool {
        let next = !Self::is_widget_enabled(state, id);
        Self::set_widget_enabled(state, id, next);
        next
    }

    /// Computes and updates a draggable widget rect from normalized `DesktopWidgetsConfig.positions`.
    pub fn resolve_and_drag_widget(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        id: &str,
        w: f32,
        h: f32,
        suppress_drag: bool,
    ) -> Rect {
        let (top_in, bot_in, left_in, right_in) = state.reserve_insets();
        let sw = ctx.input.viewport_w.max(w + 24.0);
        let sh = ctx.input.viewport_h.max(h + 24.0);
        let margin = 14.0;
        let min_x = left_in + margin;
        let min_y = top_in + margin;
        let avail_w = (sw - left_in - right_in - margin * 2.0 - w).max(1.0);
        let avail_h = (sh - top_in - bot_in - margin * 2.0 - h).max(1.0);

        let pos = state
            .desktop_widgets
            .positions
            .get(id)
            .cloned()
            .unwrap_or(WidgetPos { x: 0.5, y: 0.5 });
        let mut rect = Rect::new(
            min_x + pos.x.clamp(0.0, 1.0) * avail_w,
            min_y + pos.y.clamp(0.0, 1.0) * avail_h,
            w,
            h,
        );

        let drag_key = format!("desktop-widget:{id}");
        if !suppress_drag && ctx.input.clicked(rect) {
            *ctx.active_drag = Some(drag_key.clone());
            self.drag_offset = Point::new(ctx.input.mouse_x - rect.x, ctx.input.mouse_y - rect.y);
        }
        if ctx.active_drag.as_deref() == Some(drag_key.as_str()) {
            if ctx.input.left_down {
                let raw_x = ctx.input.mouse_x - self.drag_offset.x;
                let raw_y = ctx.input.mouse_y - self.drag_offset.y;
                rect = clamp_rect_to_screen(
                    Rect::new(raw_x, raw_y, w, h),
                    sw - right_in,
                    sh - bot_in,
                    min_x.max(min_y),
                );
                let nx = ((rect.x - min_x) / avail_w).clamp(0.0, 1.0);
                let ny = ((rect.y - min_y) / avail_h).clamp(0.0, 1.0);
                state
                    .desktop_widgets
                    .positions
                    .insert(id.to_string(), WidgetPos { x: nx, y: ny });
            } else {
                *ctx.active_drag = None;
                state.actions.push(ShellAction::SaveDesktopWidgets);
            }
        } else if !state.disc_config.visibility.eq_ignore_ascii_case("never") {
            let disc_r = state.disc_config.disc_radius as f32 * ctx.ui_scale;
            let guard = disc_r * 1.45 + ctx.s(20.0);
            let corner_zone = match state.disc_config.corner {
                qs_core::config::DiscCorner::BottomLeft => {
                    Rect::new(left_in, sh - bot_in - guard, guard, guard)
                }
                qs_core::config::DiscCorner::BottomRight => {
                    Rect::new(sw - right_in - guard, sh - bot_in - guard, guard, guard)
                }
                qs_core::config::DiscCorner::TopLeft => Rect::new(left_in, top_in, guard, guard),
                qs_core::config::DiscCorner::TopRight => {
                    Rect::new(sw - right_in - guard, top_in, guard, guard)
                }
            };
            let overlaps_disc = rect.x < corner_zone.right()
                && rect.right() > corner_zone.x
                && rect.y < corner_zone.bottom()
                && rect.bottom() > corner_zone.y;
            if overlaps_disc {
                rect.y = match state.disc_config.corner {
                    qs_core::config::DiscCorner::BottomLeft
                    | qs_core::config::DiscCorner::BottomRight => {
                        (corner_zone.y - h - margin).max(min_y)
                    }
                    qs_core::config::DiscCorner::TopLeft
                    | qs_core::config::DiscCorner::TopRight => {
                        (corner_zone.bottom() + margin).min(min_y + avail_h)
                    }
                };
            }
        }
        rect
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if Self::is_widget_enabled(state, "clock") {
            self.draw_clock_widget(ctx, state);
        }
        if Self::is_widget_enabled(state, "music") {
            self.draw_music_widget(ctx, state);
        }
        if Self::is_widget_enabled(state, "lyrics") {
            self.draw_lyrics_widget(ctx, state);
        }
        if Self::is_widget_enabled(state, "sysmon") {
            self.draw_sysmon_widget(ctx, state);
        }
        if Self::is_widget_enabled(state, "quote") {
            self.draw_quote_widget(ctx, state);
        }
        if state.cava_config.enabled {
            self.draw_cava_widget(ctx, state);
        }

        // Floating compact widget toggle strip in top-right corner when hovered or in Cava edit mode
        self.draw_widget_toggle_bar(ctx, state);
    }

    fn draw_widget_toggle_bar(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let (top_in, _, _, right_in) = state.reserve_insets();
        let sw = ctx.input.viewport_w;
        let pill_w = 248.0 * ctx.ui_scale;
        let pill_h = 28.0 * ctx.ui_scale;
        let zone = Rect::new(
            sw - right_in - pill_w - 16.0,
            top_in + 8.0,
            pill_w,
            pill_h + 12.0,
        );
        if !ctx.input.hovered(zone) && !state.cava_edit_mode {
            return;
        }
        let bar = Rect::new(zone.x, zone.y, pill_w, pill_h);
        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").with_alpha(0.88),
            12.0,
        );
        let _ = qs_render::draw_chrome_frame(ctx.draw, bar, &chrome);

        let items = [
            ("clock", "schedule"),
            ("music", "music_note"),
            ("lyrics", "lyrics"),
            ("sysmon", "memory"),
            ("quote", "format_quote"),
            ("cava", "graphic_eq"),
        ];
        let bw = (bar.w - 8.0) / items.len() as f32;
        for (i, (id, icon)) in items.iter().enumerate() {
            let br = Rect::new(bar.x + 4.0 + i as f32 * bw, bar.y + 3.0, bw - 2.0, bar.h - 6.0);
            let active = if *id == "cava" {
                state.cava_config.enabled
            } else {
                Self::is_widget_enabled(state, id)
            };
            if draw_button(ctx, br, "", Some(icon), active) {
                if *id == "cava" {
                    state.cava_config.enabled = !state.cava_config.enabled;
                    let _ = save_json(
                        &state.paths.config_dir.join("cavawidget.json"),
                        &state.cava_config,
                    );
                } else {
                    Self::toggle_widget(state, id);
                }
            }
        }
    }

    fn draw_widget_surface(&self, ctx: &UiCtx<'_>, rect: Rect) {
        if ctx.widget_style.frame == WidgetFrameKind::Bare {
            if ctx.input.hovered(rect) {
                ctx.draw.fill_rounded_rect(
                    rect,
                    8.0,
                    8.0,
                    ctx.colors.role("surface").with_alpha(0.25),
                );
            }
            return;
        }
        let fill = if ctx.widget_style.paper {
            Rgba::from_rgb_u8(0xEC, 0xE6, 0xD6).with_alpha(0.95)
        } else if ctx.widget_style.frame.is_dark_frame() {
            Rgba::from_rgba_u8(16, 15, 20, 218)
        } else {
            ctx.colors.role("surface_container").with_alpha(0.84)
        };
        let mut chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            fill,
            ctx.widget_style.control_radius(14.0),
        );
        if ctx.widget_style.paper {
            chrome.border = Rgba::from_rgb_u8(0x1B, 0x1A, 0x17).with_alpha(0.8);
            chrome.corner_shape = CornerShape::Square;
            chrome.trim = TrimStyle::DoubleRule;
        }
        let _ = qs_render::draw_chrome_frame(ctx.draw, rect, &chrome);
    }

    fn widget_ink(&self, ctx: &UiCtx<'_>) -> (Rgba, Rgba, Rgba) {
        let ink = ctx.widget_style.ink(ctx.colors);
        let accent = ctx.widget_style.accent(ctx.colors);
        let label = ctx.widget_style.label_color(ctx.colors);
        (ink, accent, label)
    }

    fn draw_clock_widget(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let face = self
            .clock_face_override
            .unwrap_or_else(|| ClockFace::from_theme(ctx.theme));
        let (w, h) = match face {
            ClockFace::Newspaper => (336.0, 150.0),
            ClockFace::Cosmos
            | ClockFace::Observatory
            | ClockFace::Gothic
            | ClockFace::Devaloka
            | ClockFace::Abyss
            | ClockFace::Siege
            | ClockFace::Wabisabi
            | ClockFace::ArtDeco => (310.0, 142.0),
            _ => (290.0, 132.0),
        };
        let w = ctx.s(w);
        let h = ctx.s(h);

        // Compute provisional rect first to check hover actions before drag
        let (top_in, bot_in, left_in, right_in) = state.reserve_insets();
        let sw = ctx.input.viewport_w.max(w + 24.0);
        let sh = ctx.input.viewport_h.max(h + 24.0);
        let pos = state
            .desktop_widgets
            .positions
            .get("clock")
            .cloned()
            .unwrap_or(WidgetPos { x: 0.0258, y: 0.0603 });
        let prov = Rect::new(
            left_in + 14.0 + pos.x * (sw - left_in - right_in - 28.0 - w).max(1.0),
            top_in + 14.0 + pos.y * (sh - top_in - bot_in - 28.0 - h).max(1.0),
            w,
            h,
        );
        let cycle_btn = Rect::new(prov.right() - ctx.s(26.0), prov.y + ctx.s(6.0), ctx.s(20.0), ctx.s(20.0));
        let suppress_drag = ctx.input.hovered(cycle_btn);
        let rect = self.resolve_and_drag_widget(ctx, state, "clock", w, h, suppress_drag);

        self.draw_widget_surface(ctx, rect);
        self.render_clock_face(ctx, state, rect, face);

        if ctx.input.hovered(rect) {
            let b = Rect::new(rect.right() - ctx.s(26.0), rect.y + ctx.s(6.0), ctx.s(20.0), ctx.s(20.0));
            if draw_button(ctx, b, "", Some("palette"), self.clock_face_override.is_some()) {
                self.clock_face_override = Some(face.next());
            }
        }
    }

    fn render_clock_face(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &ShellState,
        rect: Rect,
        face: ClockFace,
    ) {
        let now = state.now_local;
        let (ink, accent, label_col) = self.widget_ink(ctx);
        let disp = ctx.font_display().to_string();
        let ui_f = ctx.font_ui().to_string();
        let mono = ctx.font_mono().to_string();
        let wt = to_render_weight(ctx.widget_style.weight);
        let lvl = state.lock_stats.level();
        let pad = ctx.s(ctx.widget_style.pad as f32).min(ctx.s(18.0));
        let inner = rect.inset(pad, ctx.s(12.0));
        let hhmm = format!("{:02}:{:02}", now.hour, now.minute);
        let hhmmss = format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second);

        match face {
            ClockFace::Plain => {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(inner.x, inner.y, inner.w, inner.h * 0.62),
                    &disp,
                    ctx.s(42.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let sub = format!(
                    "{}, {} {}  ·  :{:02}",
                    now.weekday_name(),
                    now.month_short(),
                    now.day,
                    now.second
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &sub,
                    Rect::new(inner.x, inner.y + inner.h * 0.64, inner.w, inner.h * 0.34),
                    &ui_f,
                    ctx.s(13.0),
                    wt,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Hud => {
                let day_frac = ((now.hour * 3600 + now.minute * 60 + now.second) as f32) / 86_400.0;
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("STAGE // LV {lvl:02}"),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(16.0)),
                    &mono,
                    ctx.s(10.5),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmmss,
                    Rect::new(inner.x, inner.y + ctx.s(16.0), inner.w, ctx.s(46.0)),
                    &disp,
                    ctx.s(32.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                draw_widget_meter(
                    ctx,
                    Rect::new(inner.x, inner.bottom() - ctx.s(26.0), inner.w, ctx.s(8.0)),
                    day_frac,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} {}  //  DAY {:.0}%", now.weekday_short().to_uppercase(), now.day, day_frac * 100.0),
                    Rect::new(inner.x, inner.bottom() - ctx.s(16.0), inner.w, ctx.s(16.0)),
                    &mono,
                    ctx.s(10.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Terminal => {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    "$ date +\"%H:%M:%S\"",
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
                    &mono,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{hhmmss} █"),
                    Rect::new(inner.x, inner.y + ctx.s(22.0), inner.w, ctx.s(42.0)),
                    &mono,
                    ctx.s(28.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let sub = format!(
                    "{:04}-{:02}-{:02}  W{:02}  d{:03}",
                    now.year,
                    now.month,
                    now.day,
                    Clocks::iso_week(now),
                    Clocks::day_of_year(now)
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &sub,
                    Rect::new(inner.x, inner.bottom() - ctx.s(22.0), inner.w, ctx.s(20.0)),
                    &mono,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Cosmos => {
                let dc = Point::new(inner.x + ctx.s(48.0), inner.center().y);
                let r = ctx.s(40.0);
                ctx.draw.stroke_circle(dc, r, accent.with_alpha(0.35), 1.5);
                ctx.draw.stroke_circle(dc, r * 0.62, ctx.accent2.with_alpha(0.3), 1.0);
                let min_ang = ((now.minute as f32 + now.second as f32 / 60.0) / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let sat = Point::new(dc.x + r * min_ang.cos(), dc.y + r * min_ang.sin());
                ctx.draw.draw_circle(dc, ctx.s(6.0), accent);
                ctx.draw.draw_circle(sat, ctx.s(4.5), ctx.accent2);
                let text_x = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - text_x).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(text_x, inner.y + ctx.s(8.0), tw, ctx.s(42.0)),
                    &disp,
                    ctx.s(32.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let site = Sky::current_site();
                let lst = Sky::hm(Sky::lst(now, site.lon));
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} {} · LST {}", now.month_short(), now.day, lst),
                    Rect::new(text_x, inner.y + ctx.s(58.0), tw, ctx.s(32.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::TopLeft,
                    TextWrap::Wrap,
                    label_col,
                );
            }
            ClockFace::Zen => {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(58.0)),
                    &disp,
                    ctx.s(46.0),
                    FontWeight::Light,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                ctx.draw.draw_line(
                    Point::new(inner.x, inner.y + ctx.s(62.0)),
                    Point::new(inner.x + ctx.s(72.0), inner.y + ctx.s(62.0)),
                    accent.with_alpha(0.55),
                    1.0,
                );
                let sub = format!("{} · {} {}", now.weekday_name().to_lowercase(), now.month_name().to_lowercase(), now.day);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &sub,
                    Rect::new(inner.x, inner.y + ctx.s(68.0), inner.w, ctx.s(26.0)),
                    &ui_f,
                    ctx.s(13.0),
                    FontWeight::Light,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Xianxia => {
                let shichen = Xian::shichen(now);
                let realm = Xian::realm(lvl);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{}  ·  {}", shichen.zh, shichen.en),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(20.0)),
                    &ui_f,
                    ctx.s(12.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(inner.x, inner.y + ctx.s(20.0), inner.w, ctx.s(46.0)),
                    &disp,
                    ctx.s(36.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let sub = format!(
                    "{} · {} {} ({})",
                    Xian::chinese_date(now),
                    realm.zh,
                    realm.stage_zh,
                    realm.en
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &sub,
                    Rect::new(inner.x, inner.bottom() - ctx.s(26.0), inner.w, ctx.s(24.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Cyberpunk => {
                let glitch = if (ctx.input.now_secs * 7.0) as u64 % 29 == 0 {
                    ctx.s(3.0)
                } else {
                    0.0
                };
                if glitch > 0.0 {
                    let _ = ctx.draw.draw_text(
                        ctx.fonts,
                        &hhmmss,
                        Rect::new(inner.x - glitch, inner.y + ctx.s(14.0), inner.w, ctx.s(42.0)),
                        &disp,
                        ctx.s(32.0),
                        FontWeight::Bold,
                        false,
                        TextAlign::CenterLeft,
                        TextWrap::NoWrap,
                        ctx.accent2.with_alpha(0.65),
                    );
                }
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} // {}", Neon::WEEKDAYS[now.weekday as usize % 7], Neon::shift(now)),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(16.0)),
                    &mono,
                    ctx.s(10.5),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.accent2,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmmss,
                    Rect::new(inner.x + glitch, inner.y + ctx.s(14.0), inner.w, ctx.s(42.0)),
                    &disp,
                    ctx.s(32.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let code = Neon::code(now.second as usize, ctx.input.now_secs.floor());
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("NC-{code} // {:04}.{:02}.{:02}", now.year, now.month, now.day),
                    Rect::new(inner.x, inner.bottom() - ctx.s(22.0), inner.w, ctx.s(20.0)),
                    &mono,
                    ctx.s(11.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
            }
            ClockFace::Wabisabi => {
                let dc = Point::new(inner.x + ctx.s(44.0), inner.center().y);
                let r = ctx.s(36.0);
                ctx.draw.draw_arc(dc, r, r, -80.0, 325.0, ink.with_alpha(0.8), 4.5);
                ctx.draw.draw_arc(dc, r, r, 210.0, 14.0, accent, 2.5);
                let ko = Wabi::season72(now);
                let tx = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(tx, inner.y + ctx.s(4.0), tw, ctx.s(40.0)),
                    &disp,
                    ctx.s(32.0),
                    FontWeight::Light,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} · {} ({})", Wabi::era_year(now), Wabi::date(now), ko.ja),
                    Rect::new(tx, inner.y + ctx.s(48.0), tw, ctx.s(20.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    ko.en,
                    Rect::new(tx, inner.y + ctx.s(70.0), tw, ctx.s(32.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Regular,
                    true,
                    TextAlign::TopLeft,
                    TextWrap::Wrap,
                    label_col,
                );
            }
            ClockFace::ArtDeco => {
                // Elevator semicircle dial
                let dc = Point::new(inner.x + ctx.s(48.0), inner.bottom() - ctx.s(12.0));
                let r = ctx.s(42.0);
                ctx.draw.draw_arc(dc, r, r, 180.0, 180.0, accent, 2.2);
                ctx.draw.draw_arc(dc, r * 0.78, r * 0.78, 180.0, 180.0, accent.with_alpha(0.45), 1.0);
                let h_frac = ((now.hour % 12) as f32 + now.minute as f32 / 60.0) / 12.0;
                let ang = std::f32::consts::PI * (1.0 - h_frac);
                let tip = Point::new(dc.x + (r - 6.0) * ang.cos(), dc.y - (r - 6.0) * ang.sin());
                ctx.draw.draw_line(dc, tip, accent, 2.4);
                let tx = dc.x + r + ctx.s(16.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("FL {:02} · {}", lvl, Deco::floor_name(lvl)),
                    Rect::new(tx, inner.y, tw, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(10.0),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(tx, inner.y + ctx.s(20.0), tw, ctx.s(44.0)),
                    &disp,
                    ctx.s(34.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    Deco::hour(now),
                    Rect::new(tx, inner.bottom() - ctx.s(22.0), tw, ctx.s(20.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Gothic => {
                let dc = Point::new(inner.x + ctx.s(44.0), inner.center().y);
                let r = ctx.s(38.0);
                ctx.draw.stroke_circle(dc, r, accent, 1.8);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    ctx.draw.draw_line(
                        dc,
                        Point::new(dc.x + r * a.cos(), dc.y + r * a.sin()),
                        ctx.accent2.with_alpha(0.55),
                        1.0,
                    );
                }
                let ch = Gothic::canonical_hour(now);
                let sea = Gothic::season(now);
                let tx = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} · {}", ch.en, ch.la),
                    Rect::new(tx, inner.y, tw, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(tx, inner.y + ctx.s(20.0), tw, ctx.s(42.0)),
                    &disp,
                    ctx.s(34.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} · {}", sea.en, Gothic::year(now)),
                    Rect::new(tx, inner.bottom() - ctx.s(24.0), tw, ctx.s(22.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Regular,
                    true,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Newspaper => {
                let user = current_username("Reader");
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &Press::paper_name(&user).to_uppercase(),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
                    &disp,
                    ctx.s(12.5),
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    ink,
                );
                ctx.draw.draw_line(
                    Point::new(inner.x, inner.y + ctx.s(20.0)),
                    Point::new(inner.right(), inner.y + ctx.s(20.0)),
                    ink,
                    1.2,
                );
                let meta = format!("{}  ·  {}  ·  {}", Press::volume(now), Press::number(now), Press::edition(now));
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &meta,
                    Rect::new(inner.x, inner.y + ctx.s(22.0), inner.w, ctx.s(16.0)),
                    &ui_f,
                    ctx.s(9.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    ink.with_alpha(0.8),
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &Press::time(now),
                    Rect::new(inner.x, inner.y + ctx.s(42.0), inner.w, ctx.s(46.0)),
                    &disp,
                    ctx.s(36.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &Press::dateline(now),
                    Rect::new(inner.x, inner.bottom() - ctx.s(18.0), inner.w, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(9.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    accent,
                );
            }
            ClockFace::Wasteland => {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    Waste::watch(now),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
                    &mono,
                    ctx.s(10.5),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmmss,
                    Rect::new(inner.x, inner.y + ctx.s(20.0), inner.w, ctx.s(44.0)),
                    &disp,
                    ctx.s(34.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let days = Clocks::day_of_year(now);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("DAY {days:03} WITHOUT INCIDENT · {}", Waste::rank(lvl)),
                    Rect::new(inner.x, inner.bottom() - ctx.s(22.0), inner.w, ctx.s(20.0)),
                    &mono,
                    ctx.s(10.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Observatory => {
                let site = Sky::current_site();
                let sun = Sky::sun(now);
                let sign = Sky::sign_of(sun.lon);
                let dc = Point::new(inner.x + ctx.s(44.0), inner.center().y);
                let r = ctx.s(38.0);
                ctx.draw.stroke_circle(dc, r, accent, 1.6);
                let lst_deg = Sky::lst(now, site.lon) as f32;
                let rete_center = Point::new(
                    dc.x + 8.0 * lst_deg.to_radians().cos(),
                    dc.y + 8.0 * lst_deg.to_radians().sin(),
                );
                ctx.draw.stroke_circle(rete_center, r * 0.56, ctx.accent2, 1.3);
                let rule_rad = ((now.hour as f32 + now.minute as f32 / 60.0) / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                ctx.draw.draw_line(
                    dc,
                    Point::new(dc.x + r * rule_rad.cos(), dc.y + r * rule_rad.sin()),
                    accent,
                    2.0,
                );
                let tx = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("LST {}", Sky::hm(lst_deg as f64)),
                    Rect::new(tx, inner.y, tw, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(tx, inner.y + ctx.s(20.0), tw, ctx.s(42.0)),
                    &disp,
                    ctx.s(32.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} {} · {}", sign.1, sign.0, site.name),
                    Rect::new(tx, inner.bottom() - ctx.s(24.0), tw, ctx.s(22.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Regular,
                    true,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Abyss => {
                let depth = Deep::depth_at(now);
                let zone = Deep::zone_at(depth);
                let dc = Point::new(inner.x + ctx.s(44.0), inner.center().y);
                let r = ctx.s(38.0);
                ctx.draw.stroke_circle(dc, r, accent, 2.6);
                ctx.draw.draw_arc(dc, r * 0.78, r * 0.78, -90.0, (now.minute as f32 / 60.0) * 360.0, ctx.accent2, 3.0);
                let h_rad = (((now.hour % 12) as f32 + now.minute as f32 / 60.0) / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                ctx.draw.draw_line(dc, Point::new(dc.x + r * 0.52 * h_rad.cos(), dc.y + r * 0.52 * h_rad.sin()), ink, 2.5);
                let tx = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} // {}", zone.name.to_uppercase(), Deep::metres(depth)),
                    Rect::new(tx, inner.y, tw, ctx.s(18.0)),
                    &mono,
                    ctx.s(10.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmmss,
                    Rect::new(tx, inner.y + ctx.s(20.0), tw, ctx.s(40.0)),
                    &disp,
                    ctx.s(26.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{:.1}°C  ·  {:.1} bar", Deep::temperature(depth), Deep::pressure(depth)),
                    Rect::new(tx, inner.bottom() - ctx.s(22.0), tw, ctx.s(20.0)),
                    &mono,
                    ctx.s(10.5),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Devaloka => {
                let site = Sky::current_site();
                let pan = Deva::panchang(now, &site);
                let prahar = Deva::prahar(now);
                let dc = Point::new(inner.x + ctx.s(44.0), inner.center().y);
                let r = ctx.s(38.0);
                ctx.draw.stroke_circle(dc, r, accent, 2.2);
                ctx.draw.stroke_circle(dc, r * 0.65, accent.with_alpha(0.55), 1.0);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    ctx.draw.draw_line(
                        Point::new(dc.x + r * 0.28 * a.cos(), dc.y + r * 0.28 * a.sin()),
                        Point::new(dc.x + r * 0.92 * a.cos(), dc.y + r * 0.92 * a.sin()),
                        accent,
                        1.4,
                    );
                }
                let tx = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{}  ·  {}", prahar.line, prahar.raga),
                    Rect::new(tx, inner.y, tw, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &Deva::numerals(&hhmm),
                    Rect::new(tx, inner.y + ctx.s(18.0), tw, ctx.s(44.0)),
                    &disp,
                    ctx.s(32.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} · {}", pan.tithi_line, pan.nakshatra_name),
                    Rect::new(tx, inner.bottom() - ctx.s(26.0), tw, ctx.s(24.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Siege => {
                let watch = War::watch(now);
                let dc = Point::new(inner.x + ctx.s(44.0), inner.center().y);
                let r = ctx.s(36.0);
                // Buckler + crossed blade
                ctx.draw.stroke_circle(dc, r, ctx.accent2, 2.5);
                ctx.draw.draw_circle(dc, ctx.s(10.0), accent);
                ctx.draw.draw_line(Point::new(dc.x - r * 0.85, dc.y + r * 0.85), Point::new(dc.x + r * 0.85, dc.y - r * 0.85), ctx.accent2, 2.2);
                let tx = dc.x + r + ctx.s(14.0);
                let tw = (inner.right() - tx).max(40.0);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    watch.name,
                    Rect::new(tx, inner.y, tw, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::SemiBold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(tx, inner.y + ctx.s(20.0), tw, ctx.s(42.0)),
                    &disp,
                    ctx.s(34.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("Day {} · {}", War::siege_day(now), War::truce_line(now)),
                    Rect::new(tx, inner.bottom() - ctx.s(22.0), tw, ctx.s(20.0)),
                    &ui_f,
                    ctx.s(10.5),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Sekiro => {
                let stretch = Shinobi::stretch(now);
                let sea = Shinobi::season(now);
                let posture = (now.minute as f32 + now.second as f32 / 60.0) / 60.0;
                let pcol = Shinobi::posture_color(posture);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{}  ·  {}", sea.kanji, stretch.area),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ctx.accent2,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(inner.x, inner.y + ctx.s(18.0), inner.w, ctx.s(44.0)),
                    &disp,
                    ctx.s(34.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                // Symmetrical posture bar growing outward from center
                let bar = Rect::new(inner.x, inner.bottom() - ctx.s(26.0), inner.w, ctx.s(8.0));
                ctx.draw.fill_rect(bar, Rgba::from_rgba_u8(20, 14, 14, 210));
                let half_w = bar.w * 0.5 * posture;
                ctx.draw.fill_rect(
                    Rect::new(bar.center().x - half_w, bar.y, half_w * 2.0, bar.h),
                    pcol,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} · {}", stretch.idol, Shinobi::MOTTO),
                    Rect::new(inner.x, inner.bottom() - ctx.s(16.0), inner.w, ctx.s(16.0)),
                    &ui_f,
                    ctx.s(10.0),
                    FontWeight::Regular,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    label_col,
                );
            }
            ClockFace::Grimoire => {
                let site = Sky::current_site();
                let ph = Hex::hour_at(now, &site);
                let ruler = Hex::PLANETS[ph.ruler];
                let moon = Hex::moon_at(now);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("{} Hour of {} ({})", ruler.glyph, ruler.the, ruler.metal),
                    Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
                    &ui_f,
                    ctx.s(11.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    accent,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &hhmm,
                    Rect::new(inner.x, inner.y + ctx.s(18.0), inner.w, ctx.s(42.0)),
                    &disp,
                    ctx.s(34.0),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    ink,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &format!("For {} · {}", ruler.works, moon.name),
                    Rect::new(inner.x, inner.bottom() - ctx.s(26.0), inner.w, ctx.s(24.0)),
                    &ui_f,
                    ctx.s(10.0),
                    FontWeight::Regular,
                    true,
                    TextAlign::TopLeft,
                    TextWrap::Wrap,
                    label_col,
                );
            }
        }
    }

    fn draw_music_widget(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let w = ctx.s(320.0);
        let h = ctx.s(124.0);
        let (top_in, bot_in, left_in, right_in) = state.reserve_insets();
        let sw = ctx.input.viewport_w.max(w + 24.0);
        let sh = ctx.input.viewport_h.max(h + 24.0);
        let pos = state
            .desktop_widgets
            .positions
            .get("music")
            .cloned()
            .unwrap_or(WidgetPos { x: 0.9419, y: 0.0607 });
        let prov = Rect::new(
            left_in + 14.0 + pos.x * (sw - left_in - right_in - 28.0 - w).max(1.0),
            top_in + 14.0 + pos.y * (sh - top_in - bot_in - 28.0 - h).max(1.0),
            w,
            h,
        );
        let ctrl_strip = Rect::new(prov.x + ctx.s(86.0), prov.bottom() - ctx.s(38.0), prov.w - ctx.s(98.0), ctx.s(30.0));
        let suppress = ctx.input.hovered(ctrl_strip);
        let rect = self.resolve_and_drag_widget(ctx, state, "music", w, h, suppress);
        self.draw_widget_surface(ctx, rect);

        let (ink, accent, label_col) = self.widget_ink(ctx);
        let ui_f = ctx.font_ui().to_string();
        let pad = ctx.s(12.0);
        let art_r = Rect::new(rect.x + pad, rect.y + pad, ctx.s(76.0), ctx.s(76.0));

        // Album art or themed music emblem
        let mut drew_art = false;
        if let Some(media) = &state.media {
            if let Some(bytes) = &media.album_art {
                let key = format!("media-art:{}:{}", media.artist, media.title);
                if self.album_art_key != key {
                    let _ = ctx.bitmaps.insert_bytes(ctx.gpu, &key, bytes, false);
                    self.album_art_key = key.clone();
                }
                if let Some(bmp) = ctx.bitmaps.get(&key) {
                    let src = preserve_aspect_crop_src_rect(bmp.width, bmp.height, art_r.w, art_r.h);
                    let handle = bmp.bitmap.clone();
                    let _clip = crate::kit::AxisClipGuard::push(ctx.draw, art_r);
                    ctx.draw.draw_bitmap(&handle, art_r, Some(src), 1.0);
                    drew_art = true;
                }
            }
        }
        if !drew_art {
            ctx.draw.fill_rounded_rect(art_r, ctx.s(8.0), ctx.s(8.0), accent.with_alpha(0.18));
            let _ = ctx.draw.draw_icon(ctx.fonts, "music_note", art_r, ctx.s(30.0), accent);
        }
        ctx.draw.stroke_rounded_rect(art_r, ctx.s(8.0), ctx.s(8.0), accent.with_alpha(0.45), 1.0);

        let tx = art_r.right() + ctx.s(12.0);
        let tw = (rect.right() - tx - pad).max(40.0);

        let header_key = if state.media.is_some() {
            WidgetWordKey::Music
        } else {
            WidgetWordKey::MusicIdle
        };
        let hdr = ctx
            .widget_style
            .format_label(WidgetWords::word(header_key, ctx.theme));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr,
            Rect::new(tx, rect.y + pad, tw, ctx.s(16.0)),
            &ui_f,
            ctx.s(10.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            label_col,
        );

        let (title, artist, playing, frac, pos_txt) = match &state.media {
            Some(m) => {
                let title = if m.title.is_empty() { "Unknown Track" } else { &m.title };
                let artist = if m.artist.is_empty() { "Unknown Artist" } else { &m.artist };
                let frac = if m.duration_ms > 0 {
                    (m.position_ms as f32 / m.duration_ms as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let time_s = format!(
                    "{} / {}",
                    format_duration_mmss(m.position_ms / 1000),
                    format_duration_mmss(m.duration_ms / 1000)
                );
                (title.to_string(), artist.to_string(), m.is_playing(), frac, time_s)
            }
            None => (
                WidgetWords::word(WidgetWordKey::MusicIdle, ctx.theme).to_string(),
                "Open any player or Spotify".to_string(),
                false,
                0.0,
                "00:00 / 00:00".to_string(),
            ),
        };

        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &title,
            Rect::new(tx, rect.y + pad + ctx.s(17.0), tw, ctx.s(22.0)),
            &ui_f,
            ctx.s(13.5),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ink,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &artist,
            Rect::new(tx, rect.y + pad + ctx.s(39.0), tw, ctx.s(18.0)),
            &ui_f,
            ctx.s(11.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            label_col,
        );

        let meter_r = Rect::new(tx, rect.y + pad + ctx.s(60.0), tw, ctx.s(6.0));
        draw_widget_meter(ctx, meter_r, frac, accent);

        let btn_y = rect.bottom() - ctx.s(32.0);
        let b_sz = ctx.s(24.0);
        if draw_button(ctx, Rect::new(tx, btn_y, b_sz, b_sz), "", Some("skip_previous"), false) {
            let _ = MediaController::previous();
        }
        if draw_button(
            ctx,
            Rect::new(tx + b_sz + ctx.s(6.0), btn_y, b_sz, b_sz),
            "",
            Some(if playing { "pause" } else { "play_arrow" }),
            playing,
        ) {
            let _ = MediaController::toggle_play_pause();
        }
        if draw_button(
            ctx,
            Rect::new(tx + (b_sz + ctx.s(6.0)) * 2.0, btn_y, b_sz, b_sz),
            "",
            Some("skip_next"),
            false,
        ) {
            let _ = MediaController::next();
        }
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &pos_txt,
            Rect::new(tx + (b_sz + ctx.s(6.0)) * 3.0, btn_y, (tw - (b_sz + ctx.s(6.0)) * 3.0).max(20.0), b_sz),
            ctx.font_mono().to_string().as_str(),
            ctx.s(10.0),
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            label_col,
        );
    }

    fn draw_lyrics_widget(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let w = ctx.s(460.0);
        let h = ctx.s(84.0);
        let rect = self.resolve_and_drag_widget(ctx, state, "lyrics", w, h, false);
        self.draw_widget_surface(ctx, rect);

        let (ink, accent, label_col) = self.widget_ink(ctx);
        let ui_f = ctx.font_ui().to_string();
        let inner = rect.inset(ctx.s(14.0), ctx.s(8.0));

        let (prev_line, cur_line, next_line) = match (&state.lyrics, &state.media) {
            (Some(lyr), Some(m)) if !lyr.lines.is_empty() => {
                let idx = lyr.active_line_index(m.position_ms).unwrap_or(0);
                let prev = idx
                    .checked_sub(1)
                    .and_then(|i| lyr.lines.get(i))
                    .map(|l| l.text.as_str())
                    .unwrap_or("");
                let cur = lyr.lines.get(idx).map(|l| l.text.as_str()).unwrap_or("");
                let next = lyr.lines.get(idx + 1).map(|l| l.text.as_str()).unwrap_or("");
                (prev, cur, next)
            }
            (Some(lyr), None) if !lyr.lines.is_empty() => {
                ("", lyr.lines[0].text.as_str(), lyr.lines.get(1).map(|l| l.text.as_str()).unwrap_or(""))
            }
            _ => ("", "♪  No synced lyrics loaded", "Play music to fetch LRCLIB / Spotify lyrics"),
        };

        let _ = ctx.draw.draw_text(
            ctx.fonts,
            prev_line,
            Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
            &ui_f,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            label_col.with_alpha(0.65),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            cur_line,
            Rect::new(inner.x, inner.y + ctx.s(20.0), inner.w, ctx.s(26.0)),
            &ui_f,
            ctx.s(14.5),
            FontWeight::Bold,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            if state.lyrics.is_some() { accent } else { ink },
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            next_line,
            Rect::new(inner.x, inner.y + ctx.s(48.0), inner.w, ctx.s(18.0)),
            &ui_f,
            ctx.s(11.0),
            FontWeight::Regular,
            false,
            TextAlign::Center,
            TextWrap::NoWrap,
            label_col.with_alpha(0.72),
        );
    }

    fn draw_sysmon_widget(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let w = ctx.s(296.0);
        let h = ctx.s(210.0);
        let rect = self.resolve_and_drag_widget(ctx, state, "sysmon", w, h, false);
        self.draw_widget_surface(ctx, rect);

        let (ink, accent, label_col) = self.widget_ink(ctx);
        let ui_f = ctx.font_ui().to_string();
        let mono = ctx.font_mono().to_string();
        let inner = rect.inset(ctx.s(14.0), ctx.s(12.0));

        let title = ctx
            .widget_style
            .format_label(WidgetWords::word(WidgetWordKey::Sysmon, ctx.theme));
        let title_str = if title.is_empty() { "system" } else { &title };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            title_str,
            Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0)),
            &ui_f,
            ctx.s(11.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            label_col,
        );

        let v = &state.vitals;
        let rows = [
            (
                WidgetWords::word(WidgetWordKey::Cpu, ctx.theme),
                (v.cpu_percent / 100.0).clamp(0.0, 1.0),
                format!("{:.0}%", v.cpu_percent),
            ),
            (
                WidgetWords::word(WidgetWordKey::Ram, ctx.theme),
                (v.ram_percent / 100.0).clamp(0.0, 1.0),
                format!("{:.1}G", v.ram_used_mb as f32 / 1024.0),
            ),
            (
                WidgetWords::word(WidgetWordKey::Disk, ctx.theme),
                (v.disk_percent / 100.0).clamp(0.0, 1.0),
                format!("{:.0}%", v.disk_percent),
            ),
        ];

        let mut y = inner.y + ctx.s(24.0);
        for (lbl, frac, val) in rows {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                lbl,
                Rect::new(inner.x, y, ctx.s(64.0), ctx.s(18.0)),
                &ui_f,
                ctx.s(11.5),
                FontWeight::Medium,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ink,
            );
            let meter = Rect::new(inner.x + ctx.s(68.0), y + ctx.s(4.0), inner.w - ctx.s(118.0), ctx.s(10.0));
            draw_widget_meter(ctx, meter, frac, accent);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &val,
                Rect::new(inner.right() - ctx.s(46.0), y, ctx.s(46.0), ctx.s(18.0)),
                &mono,
                ctx.s(11.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ink,
            );
            y += ctx.s(26.0);
        }

        // 40-pt CPU history sparkline (ASCII blocks on Terminal, smooth vector curve otherwise)
        let spark_r = Rect::new(inner.x, y + ctx.s(4.0), inner.w, ctx.s(54.0));
        ctx.draw.fill_rounded_rect(
            spark_r,
            ctx.s(6.0),
            ctx.s(6.0),
            ctx.colors.role("surface_container_lowest").with_alpha(0.55),
        );
        let hist: Vec<f32> = state.cpu_history.iter().copied().collect();
        if ctx.theme == ThemeId::Terminal {
            let padded = if hist.is_empty() { vec![v.cpu_percent] } else { hist };
            let blocks = build_ascii_sparkline(&padded, 40);
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &blocks,
                spark_r.inset(ctx.s(6.0), ctx.s(4.0)),
                &mono,
                ctx.s(13.0),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                accent,
            );
        } else if hist.len() >= 2 {
            let inner_sp = spark_r.inset(ctx.s(6.0), ctx.s(6.0));
            let step = inner_sp.w / (39.0f32).max((hist.len() - 1) as f32);
            let mut pts = Vec::with_capacity(hist.len());
            for (i, &cpu) in hist.iter().rev().take(40).collect::<Vec<_>>().into_iter().rev().enumerate() {
                let px = inner_sp.x + i as f32 * step;
                let py = inner_sp.bottom() - (cpu.clamp(0.0, 100.0) / 100.0) * inner_sp.h;
                pts.push(Point::new(px, py));
            }
            ctx.draw.stroke_polygon(&pts, accent, 1.8, false);
            if let Some(last) = pts.last() {
                ctx.draw.draw_circle(*last, 3.0, accent);
            }
        } else {
            draw_progress_bar(
                ctx,
                Rect::new(spark_r.x + 8.0, spark_r.center().y - 3.0, spark_r.w - 16.0, 6.0),
                v.cpu_percent / 100.0,
                accent,
            );
        }

        let temp_txt = v
            .temp_celsius
            .map(|t| format!("{t:.0}°C"))
            .unwrap_or_else(|| "--°C".into());
        let footer = format!(
            "{}: {}   ·   {}: {}",
            WidgetWords::word(WidgetWordKey::Temp, ctx.theme),
            temp_txt,
            WidgetWords::word(WidgetWordKey::Uptime, ctx.theme),
            format_uptime(v.uptime_secs)
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &footer,
            Rect::new(inner.x, inner.bottom() - ctx.s(20.0), inner.w, ctx.s(20.0)),
            &mono,
            ctx.s(10.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            label_col,
        );
    }

    fn draw_quote_widget(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let w = ctx.s(340.0);
        let h = ctx.s(104.0);
        let (top_in, bot_in, left_in, right_in) = state.reserve_insets();
        let sw = ctx.input.viewport_w.max(w + 24.0);
        let sh = ctx.input.viewport_h.max(h + 24.0);
        let pos = state
            .desktop_widgets
            .positions
            .get("quote")
            .cloned()
            .unwrap_or(WidgetPos { x: 0.0258, y: 0.755 });
        let prov = Rect::new(
            left_in + 14.0 + pos.x * (sw - left_in - right_in - 28.0 - w).max(1.0),
            top_in + 14.0 + pos.y * (sh - top_in - bot_in - 28.0 - h).max(1.0),
            w,
            h,
        );
        let refresh_zone = Rect::new(prov.right() - ctx.s(54.0), prov.y + ctx.s(6.0), ctx.s(48.0), ctx.s(22.0));
        let rect = self.resolve_and_drag_widget(ctx, state, "quote", w, h, ctx.input.hovered(refresh_zone));
        self.draw_widget_surface(ctx, rect);

        let (ink, accent, label_col) = self.widget_ink(ctx);
        let ui_f = ctx.font_ui().to_string();
        let inner = rect.inset(ctx.s(14.0), ctx.s(10.0));
        let hdr = ctx
            .widget_style
            .format_label(WidgetWords::word(WidgetWordKey::Quote, ctx.theme));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr,
            Rect::new(inner.x, inner.y, inner.w - ctx.s(52.0), ctx.s(16.0)),
            &ui_f,
            ctx.s(10.0),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            accent,
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &state.dad_joke,
            Rect::new(inner.x, inner.y + ctx.s(20.0), inner.w, inner.h - ctx.s(22.0)),
            &ui_f,
            ctx.s(12.0),
            FontWeight::Regular,
            true,
            TextAlign::TopLeft,
            TextWrap::Wrap,
            ink,
        );
        if ctx.input.hovered(rect) {
            let ref_btn = Rect::new(rect.right() - ctx.s(50.0), rect.y + ctx.s(6.0), ctx.s(20.0), ctx.s(20.0));
            let copy_btn = Rect::new(rect.right() - ctx.s(26.0), rect.y + ctx.s(6.0), ctx.s(20.0), ctx.s(20.0));
            if draw_button(ctx, ref_btn, "", Some("refresh"), false) {
                if let Ok(q) = state.services.dadjoke.pick_fallback() {
                    state.dad_joke = q.text;
                }
            }
            if draw_button(ctx, copy_btn, "", Some("content_copy"), false) {
                state.actions.push(ShellAction::CopyText(state.dad_joke.clone()));
            }
        }
        let _ = label_col;
    }

    fn ensure_cava_srv(&mut self, ctx: &UiCtx<'_>, state: &ShellState) -> Option<ID3D11ShaderResourceView> {
        let mut bytes = [0u8; CAVA_BARS];
        for (i, &v) in state.cava_snapshot.values.iter().enumerate() {
            bytes[i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        if self.cava_data_tex.is_none() {
            if let Ok(pair) = ctx.gpu.create_1d_data_srv(&bytes) {
                self.cava_data_tex = Some(pair);
            }
        } else if let Some((tex, _)) = &self.cava_data_tex {
            let _ = ctx.gpu.update_1d_data_texture(tex, &bytes);
        }
        self.cava_data_tex.as_ref().map(|(_, s)| s.clone())
    }

    fn draw_cava_widget(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        let bw = state.cava_config.box_width.max(80) as f32;
        let bh = state.cava_config.box_height.max(60) as f32;
        let sw = ctx.input.viewport_w.max(bw + 16.0);
        let sh = ctx.input.viewport_h.max(bh + 16.0);
        let mut box_r = clamp_rect_to_screen(
            Rect::new(
                state.cava_config.pos_x as f32,
                state.cava_config.pos_y as f32,
                bw,
                bh,
            ),
            sw,
            sh,
            8.0,
        );

        // Handle Bezier puck drags BEFORE box drag when in edit mode
        let mut puck_active = false;
        if state.cava_edit_mode {
            let cross_xs = [
                box_r.x,
                box_r.x + box_r.w / 3.0,
                box_r.x + box_r.w * 2.0 / 3.0,
                box_r.right(),
            ];
            let ys = [
                state.cava_config.bezier_y0,
                state.cava_config.bezier_y1,
                state.cava_config.bezier_y2,
                state.cava_config.bezier_y3,
            ];
            for (idx, (&px, &yf)) in cross_xs.iter().zip(ys.iter()).enumerate() {
                let py = box_r.bottom() - yf.clamp(0.0, 0.9) * box_r.h;
                let puck_r = Rect::new(px - 10.0, py - 10.0, 20.0, 20.0);
                let drag_id = format!("cava-bez-{idx}");
                if ctx.input.clicked(puck_r) {
                    *ctx.active_drag = Some(drag_id.clone());
                    self.active_cava_puck = Some(idx);
                }
                if ctx.active_drag.as_deref() == Some(drag_id.as_str()) {
                    puck_active = true;
                    if ctx.input.left_down {
                        let next_y = ((box_r.bottom() - ctx.input.mouse_y) / box_r.h).clamp(0.0, 0.85);
                        match idx {
                            0 => state.cava_config.bezier_y0 = next_y,
                            1 => state.cava_config.bezier_y1 = next_y,
                            2 => state.cava_config.bezier_y2 = next_y,
                            _ => state.cava_config.bezier_y3 = next_y,
                        }
                    } else {
                        *ctx.active_drag = None;
                        self.active_cava_puck = None;
                        let _ = save_json(
                            &state.paths.config_dir.join("cavawidget.json"),
                            &state.cava_config,
                        );
                    }
                }
            }
        }

        // Toolbar interaction check
        let bar_rect = Rect::new(box_r.x, (box_r.y - 28.0).max(4.0), box_r.w.max(216.0), 24.0);
        let suppress_box_drag = puck_active || (state.cava_edit_mode && ctx.input.hovered(bar_rect));
        if !suppress_box_drag && ctx.input.clicked(box_r) {
            *ctx.active_drag = Some("cava-widget-box".into());
            self.drag_offset = Point::new(ctx.input.mouse_x - box_r.x, ctx.input.mouse_y - box_r.y);
        }
        if ctx.active_drag.as_deref() == Some("cava-widget-box") {
            if ctx.input.left_down {
                box_r = clamp_rect_to_screen(
                    Rect::new(
                        ctx.input.mouse_x - self.drag_offset.x,
                        ctx.input.mouse_y - self.drag_offset.y,
                        bw,
                        bh,
                    ),
                    sw,
                    sh,
                    8.0,
                );
                state.cava_config.pos_x = box_r.x.round() as i32;
                state.cava_config.pos_y = box_r.y.round() as i32;
            } else {
                *ctx.active_drag = None;
                let _ = save_json(
                    &state.paths.config_dir.join("cavawidget.json"),
                    &state.cava_config,
                );
            }
        }

        let accent = if !state.cava_config.accent_color.trim().is_empty() {
            Rgba::from_hex_or(&state.cava_config.accent_color, ctx.accent)
        } else {
            ctx.accent
        };

        // Render via cava.hlsl into dedicated surface
        if ensure_ps_shader(ctx.shaders, &state.paths, "cava") {
            if let Some(data_srv) = self.ensure_cava_srv(ctx, state) {
                if let Ok(surf) = ensure_shader_surface(
                    &mut self.cava_widget_surface,
                    ctx.gpu,
                    bw.round() as u32,
                    bh.round() as u32,
                ) {
                    let uni = CavaUniforms {
                        accent_color: rgba_arr(accent),
                        item_width: bw,
                        item_height: bh,
                        opacity: 0.95,
                        gap_px: 2.0,
                        line_width_px: 2.0,
                        bez_y0: state.cava_config.bezier_y0,
                        bez_y1: state.cava_config.bezier_y1,
                        bez_y2: state.cava_config.bezier_y2,
                        bez_y3: state.cava_config.bezier_y3,
                        bar_count: CAVA_BARS as i32,
                        style_mode: state.cava_config.style,
                        orientation: state.cava_config.orientation,
                        flip: state.cava_config.flip,
                        bez_enabled: if state.cava_config.bezier_enabled { 1 } else { 0 },
                        bez_fit: if state.cava_config.bezier_fit { 1 } else { 0 },
                        _pad0: 0,
                    };
                    if run_ps_pass(
                        ctx.shaders,
                        ctx.gpu,
                        surf,
                        "cava",
                        &uni,
                        &[Some(&data_srv)],
                        true,
                        true,
                    )
                    .is_ok()
                    {
                        if state.cava_config.rotation.abs() > 0.05 {
                            ctx.draw.set_rotation(box_r.center(), state.cava_config.rotation);
                        }
                        ctx.draw.draw_bitmap(&surf.bitmap, box_r, None, 1.0);
                        if state.cava_config.rotation.abs() > 0.05 {
                            ctx.draw.reset_transform();
                        }
                    }
                }
            }
        }

        // Draw Bezier edit pucks & controls when `cava_edit_mode` is active
        if state.cava_edit_mode {
            ctx.draw.stroke_rect(box_r, accent.with_alpha(0.75), 1.2);
            let p0 = Point::new(box_r.x, box_r.bottom() - state.cava_config.bezier_y0 * box_r.h);
            let p1 = Point::new(
                box_r.x + box_r.w / 3.0,
                box_r.bottom() - state.cava_config.bezier_y1 * box_r.h,
            );
            let p2 = Point::new(
                box_r.x + box_r.w * 2.0 / 3.0,
                box_r.bottom() - state.cava_config.bezier_y2 * box_r.h,
            );
            let p3 = Point::new(box_r.right(), box_r.bottom() - state.cava_config.bezier_y3 * box_r.h);
            ctx.draw
                .draw_bezier(p0, p1, p2, p3, ctx.accent2.with_alpha(0.9), 1.8);
            super::draw_dashed_line(ctx.draw, p0, p1, ctx.colors.role("outline"), 1.0, 4.0, 4.0);
            super::draw_dashed_line(ctx.draw, p2, p3, ctx.colors.role("outline"), 1.0, 4.0, 4.0);

            for (idx, pt) in [p0, p1, p2, p3].into_iter().enumerate() {
                let active = self.active_cava_puck == Some(idx);
                ctx.draw.draw_circle(
                    pt,
                    if active { 7.5 } else { 5.5 },
                    if active { ctx.accent2 } else { accent },
                );
                ctx.draw.stroke_circle(pt, 6.0, ctx.colors.role("surface"), 1.5);
            }

            let buttons = [
                (if state.cava_config.style == 1 { "Area" } else { "Bars" }, "style"),
                ("Bez", "bez"),
                ("Fit", "fit"),
                ("Flip", "flip"),
                ("Done", "done"),
            ];
            let cw = bar_rect.w / buttons.len() as f32;
            for (i, (lbl, act)) in buttons.iter().enumerate() {
                let br = Rect::new(bar_rect.x + i as f32 * cw + 1.0, bar_rect.y, cw - 2.0, bar_rect.h);
                let on = match *act {
                    "style" => state.cava_config.style == 1,
                    "bez" => state.cava_config.bezier_enabled,
                    "fit" => state.cava_config.bezier_fit,
                    "flip" => state.cava_config.flip != 0,
                    _ => false,
                };
                if draw_button(ctx, br, lbl, None, on) {
                    match *act {
                        "style" => state.cava_config.style = if state.cava_config.style == 0 { 1 } else { 0 },
                        "bez" => state.cava_config.bezier_enabled = !state.cava_config.bezier_enabled,
                        "fit" => state.cava_config.bezier_fit = !state.cava_config.bezier_fit,
                        "flip" => state.cava_config.flip = if state.cava_config.flip == 0 { 1 } else { 0 },
                        "done" => state.cava_edit_mode = false,
                        _ => {}
                    }
                    let _ = save_json(
                        &state.paths.config_dir.join("cavawidget.json"),
                        &state.cava_config,
                    );
                }
            }
        }
    }

    /// Renders fullscreen top & bottom `cava.hlsl` area wave visualizers when `state.cava_vis_enabled`.
    pub fn render_visualizer(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState) {
        if !state.cava_vis_enabled {
            return;
        }
        if !ensure_ps_shader(ctx.shaders, &state.paths, "cava") {
            return;
        }
        let Some(data_srv) = self.ensure_cava_srv(ctx, state) else {
            return;
        };

        let sw = ctx.input.viewport_w.max(64.0);
        let sh = ctx.input.viewport_h.max(64.0);
        let wave_h = (sh * 0.16).clamp(84.0, 180.0);
        let w_u32 = sw.round() as u32;
        let h_u32 = wave_h.round() as u32;

        // Bottom edge wave (orientation = 0)
        if let Ok(bot_surf) =
            ensure_shader_surface(&mut self.vis_bot_surface, ctx.gpu, w_u32, h_u32)
        {
            let bot_uni = CavaUniforms {
                accent_color: rgba_arr(ctx.accent),
                item_width: sw,
                item_height: wave_h,
                opacity: 0.72,
                gap_px: 0.0,
                line_width_px: 2.2,
                bez_y0: 0.0,
                bez_y1: 0.0,
                bez_y2: 0.0,
                bez_y3: 0.0,
                bar_count: CAVA_BARS as i32,
                style_mode: 1,
                orientation: 0,
                flip: 0,
                bez_enabled: 0,
                bez_fit: 0,
                _pad0: 0,
            };
            if run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                bot_surf,
                "cava",
                &bot_uni,
                &[Some(&data_srv)],
                true,
                true,
            )
            .is_ok()
            {
                ctx.draw.draw_bitmap(
                    &bot_surf.bitmap,
                    Rect::new(0.0, sh - wave_h, sw, wave_h),
                    None,
                    1.0,
                );
            }
        }

        // Top edge wave (orientation = 1, flipped)
        if let Ok(top_surf) =
            ensure_shader_surface(&mut self.vis_top_surface, ctx.gpu, w_u32, h_u32)
        {
            let top_uni = CavaUniforms {
                accent_color: rgba_arr(ctx.accent2),
                item_width: sw,
                item_height: wave_h,
                opacity: 0.58,
                gap_px: 0.0,
                line_width_px: 2.0,
                bez_y0: 0.0,
                bez_y1: 0.0,
                bez_y2: 0.0,
                bez_y3: 0.0,
                bar_count: CAVA_BARS as i32,
                style_mode: 1,
                orientation: 1,
                flip: 1,
                bez_enabled: 0,
                bez_fit: 0,
                _pad0: 0,
            };
            if run_ps_pass(
                ctx.shaders,
                ctx.gpu,
                top_surf,
                "cava",
                &top_uni,
                &[Some(&data_srv)],
                true,
                true,
            )
            .is_ok()
            {
                ctx.draw.draw_bitmap(
                    &top_surf.bitmap,
                    Rect::new(0.0, 0.0, sw, wave_h),
                    None,
                    1.0,
                );
            }
        }
    }
}

/// Ensures unused `Path` import doesn't trigger warnings when compiled cleanly.
#[allow(dead_code)]
fn _path_helper(p: &Path) -> bool {
    p.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_18_transition_modes_and_clock_faces_map_uniquely() {
        let mut seen_modes = std::collections::HashSet::new();
        let mut seen_faces = std::collections::HashSet::new();
        for theme in ThemeId::ALL {
            let m = transition_mode_for_theme(theme);
            assert!(m <= 17);
            assert!(seen_modes.insert(m));
            let f = ClockFace::from_theme(theme);
            assert!(seen_faces.insert(f));
            assert!(!f.label().is_empty());
        }
        assert_eq!(transition_mode_from_style("stay", ThemeId::Sekiro), None);
        assert_eq!(transition_mode_from_style("slash", ThemeId::Plain), Some(16));
        assert_eq!(transition_mode_from_style("", ThemeId::Grimoire), Some(17));
        assert_eq!(ClockFace::Plain.next(), ClockFace::Hud);
    }

    #[test]
    fn ascii_sparkline_maps_0_to_100_range() {
        let s = build_ascii_sparkline(&[0.0, 15.0, 50.0, 85.0, 100.0], 40);
        assert_eq!(s.chars().count(), 5);
        assert_eq!(s.chars().next(), Some('▁'));
        assert_eq!(s.chars().last(), Some('█'));
    }
}
