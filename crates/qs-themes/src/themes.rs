//! Desktop theme definitions, toned palette formulas, bar typography/shape looks, and window rules.
//!
//! Ported from `quickshell/services/DesktopTheme.qml` (GPL-3.0-or-later).

use crate::lore::Heraldry;
use crate::strip_shape::StripShapeId;
use crate::ThemeId;
use qs_core::color::{Colors, Rgba};
use serde::{Deserialize, Serialize};

/// How a desktop theme transforms the wallpaper's accents (`accentOf` / `accent2Of`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToneKind {
    #[default]
    None,
    Neon,
    Muted,
    Gilt,
    Jewel,
    Print,
    Dusty,
    Brass,
    Lume,
    Temple,
    Heraldic,
    Shinobi,
    Witchfire,
}

impl ToneKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Neon => "neon",
            Self::Muted => "muted",
            Self::Gilt => "gilt",
            Self::Jewel => "jewel",
            Self::Print => "print",
            Self::Dusty => "dusty",
            Self::Brass => "brass",
            Self::Lume => "lume",
            Self::Temple => "temple",
            Self::Heraldic => "heraldic",
            Self::Shinobi => "shinobi",
            Self::Witchfire => "witchfire",
        }
    }
}

/// Font weights matching Qt `Font.Weight` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FontWeight {
    ExtraLight = 200,
    Light = 300,
    #[default]
    Normal = 400,
    Medium = 500,
    DemiBold = 600,
    Bold = 700,
    Black = 900,
}

impl FontWeight {
    pub const fn numeric(self) -> u16 {
        self as u16
    }
}

/// Text capitalization mode used on bars and labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapsMode {
    #[default]
    None,
    AllCaps,
    SmallCaps,
}

/// Color roles referenced by theme bar borders, window glows, and borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorRole {
    Background,
    Primary,
    Tertiary,
    OnSurface,
    Outline,
    OutlineVariant,
    SurfaceContainerHigh,
    SurfaceContainerHighest,
    Accent,
    Accent2,
}

impl ColorRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Primary => "primary",
            Self::Tertiary => "tertiary",
            Self::OnSurface => "on_surface",
            Self::Outline => "outline",
            Self::OutlineVariant => "outline_variant",
            Self::SurfaceContainerHigh => "surface_container_high",
            Self::SurfaceContainerHighest => "surface_container_highest",
            Self::Accent => "accent",
            Self::Accent2 => "accent2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowBorderRule {
    pub active: &'static [ColorRole],
    pub angle: i32,
    pub inactive: ColorRole,
    pub inactive_alpha: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowLookRule {
    pub rounding: i32,
    pub range: i32,
    pub power: i32,
    pub glow: Option<ColorRole>,
    pub glow_alpha: Option<&'static str>,
    pub shadow: Option<&'static str>,
    pub inactive: &'static str,
    pub dim: Option<f32>,
    pub sharp: bool,
    pub offset: Option<[i32; 2]>,
    pub border: Option<WindowBorderRule>,
}

fn parse_rrggbbaa_hex(hex: &str) -> Rgba {
    let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if s.len() == 8 {
        if let (Ok(r), Ok(g), Ok(b), Ok(a)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
            u8::from_str_radix(&s[6..8], 16),
        ) {
            return Rgba::from_rgba_u8(r, g, b, a);
        }
    }
    Rgba::from_hex_or(s, Rgba::BLACK)
}

fn parse_alpha_byte(hex: &str) -> f32 {
    u8::from_str_radix(hex.trim(), 16).unwrap_or(255) as f32 / 255.0
}

impl WindowLookRule {
    /// Resolved active shadow / glow color for `theme_id` and `colors`.
    pub fn active_shadow_color(&self, theme_id: ThemeId, colors: &Colors) -> Rgba {
        if let Some(role) = self.glow {
            let base = role_color_for(theme_id, role, colors);
            let alpha = self.glow_alpha.map(parse_alpha_byte).unwrap_or(1.0);
            base.set_alpha(alpha)
        } else if let Some(shadow_hex) = self.shadow {
            parse_rrggbbaa_hex(shadow_hex)
        } else {
            Rgba::new(0.0, 0.0, 0.0, 0.4)
        }
    }

    /// Resolved inactive shadow color.
    pub fn inactive_shadow_color(&self) -> Rgba {
        parse_rrggbbaa_hex(self.inactive)
    }

    /// Resolved active border gradient stops (1 or 2 colors).
    pub fn active_border_colors(&self, theme_id: ThemeId, colors: &Colors) -> Vec<Rgba> {
        let Some(border) = self.border else {
            return Vec::new();
        };
        border
            .active
            .iter()
            .map(|r| role_color_for(theme_id, *r, colors).set_alpha(1.0))
            .collect()
    }

    /// Resolved inactive border color.
    pub fn inactive_border_color(&self, theme_id: ThemeId, colors: &Colors) -> Option<Rgba> {
        let border = self.border?;
        let base = role_color_for(theme_id, border.inactive, colors);
        Some(base.set_alpha(parse_alpha_byte(border.inactive_alpha)))
    }
}

/// Factors on Wabi-sabi's pebble corner radii, clockwise from top left.
pub const PEBBLE_CORNERS: [f32; 4] = [1.0, 0.5, 1.15, 0.65];

/// Bar surface & typography styling for a desktop theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarLook {
    pub shape: StripShapeId,
    pub font: &'static str,
    pub ui_font: Option<&'static str>,
    pub weight: FontWeight,
    pub size_delta: i32,
    pub letter_spacing: f32,
    pub caps: CapsMode,
    pub border: i32,
    pub border_role: Option<ColorRole>,
    pub border_alpha: Option<f32>,
}

impl BarLook {
    /// Whether this look uses HUD chamfered geometry (`DesktopTheme.hud`).
    pub const fn is_hud(&self) -> bool {
        matches!(self.shape, StripShapeId::Chamfer)
    }

    /// Font used for general panel UI text (`ui_font` falling back to `font`).
    pub const fn panel_font(&self) -> &'static str {
        match self.ui_font {
            Some(f) => f,
            None => self.font,
        }
    }

    /// Corner radius for a bar pill/element given the plain design's `normal` radius and bar height `h`.
    pub fn radius(&self, normal: f32, h: f32) -> f32 {
        match self.shape {
            StripShapeId::Chamfer
            | StripShapeId::Square
            | StripShapeId::Neon
            | StripShapeId::Deco
            | StripShapeId::Cusp
            | StripShapeId::Print
            | StripShapeId::Crenel
            | StripShapeId::Posture => 0.0,
            StripShapeId::Plate | StripShapeId::Thorn => normal.min(2.0),
            StripShapeId::Seal => normal.min(3.0),
            StripShapeId::Scale => normal.min(4.0),
            StripShapeId::Lume => normal.min(8.0),
            StripShapeId::Zari => normal.min(6.0),
            StripShapeId::Soft => normal.min(9.0),
            StripShapeId::Pebble => normal.min(h * 0.42),
            StripShapeId::Pill => h / 2.0,
            StripShapeId::Round => normal,
        }
    }

    /// Individual corner radius (`0`: top-left, `1`: top-right, `2`: bottom-right, `3`: bottom-left).
    pub fn corner(&self, r: f32, index: usize) -> f32 {
        if self.shape == StripShapeId::Pebble {
            r * PEBBLE_CORNERS[index % 4]
        } else {
            r
        }
    }

    /// Corner radius for a panel's outer surface (`DesktopTheme.panelRadius`).
    pub fn panel_radius(&self, normal: f32) -> f32 {
        if self.shape.is_square_shape() {
            0.0
        } else {
            match self.shape {
                StripShapeId::Seal => normal.min(4.0),
                StripShapeId::Plate | StripShapeId::Thorn => normal.min(3.0),
                StripShapeId::Scale => normal.min(10.0),
                StripShapeId::Zari => normal.min(8.0),
                _ => normal,
            }
        }
    }

    /// Corner radius imposed on controls inside panels, or `None` to leave them as designed.
    pub const fn control_radius(&self) -> Option<f32> {
        if self.shape.is_square_shape() {
            Some(0.0)
        } else {
            match self.shape {
                StripShapeId::Seal => Some(3.0),
                StripShapeId::Plate | StripShapeId::Thorn => Some(2.0),
                StripShapeId::Scale => Some(4.0),
                StripShapeId::Zari => Some(5.0),
                _ => None,
            }
        }
    }

    pub const fn round_controls(&self) -> bool {
        matches!(self.shape, StripShapeId::Pill)
    }

    pub const fn borderless(&self) -> bool {
        matches!(self.shape, StripShapeId::Soft)
    }

    /// `normal` squared off, sealed, or rounded further by the theme (`DesktopTheme.rad`).
    pub fn rad(&self, normal: f32) -> f32 {
        if let Some(cr) = self.control_radius() {
            cr
        } else if self.round_controls() {
            (normal * 1.5).round()
        } else {
            normal
        }
    }

    /// Border hairline color for this bar look under `theme_id`.
    pub fn border_color(&self, theme_id: ThemeId, colors: &Colors) -> Rgba {
        if self.border == 0 {
            return Rgba::TRANSPARENT;
        }
        let role = self.border_role.unwrap_or(ColorRole::Primary);
        let alpha = self.border_alpha.unwrap_or(0.4);
        role_color_for(theme_id, role, colors).with_alpha(alpha)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeEffects {
    pub subtle: &'static str,
    pub strong: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeChange {
    pub icon: &'static str,
    pub text: &'static str,
}

/// Full definition of a desktop theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesktopThemeDef {
    pub id: ThemeId,
    pub name: &'static str,
    pub tagline: &'static str,
    pub icon: &'static str,
    pub lock_theme: &'static str,
    pub tone: ToneKind,
    pub description: &'static str,
    pub window_look: WindowLookRule,
    pub bar: BarLook,
    pub effects: ThemeEffects,
    pub changes: &'static [ThemeChange],
}

pub const PLAIN_LOOK: BarLook = BarLook {
    shape: StripShapeId::Round,
    font: "",
    ui_font: None,
    weight: FontWeight::Normal,
    size_delta: 0,
    letter_spacing: 0.0,
    caps: CapsMode::None,
    border: 0,
    border_role: None,
    border_alpha: None,
};

pub const PLAIN_THEME: DesktopThemeDef = DesktopThemeDef {
    id: ThemeId::Plain,
    name: "Default",
    tagline: "Material wallpaper palette",
    icon: "palette",
    lock_theme: "",
    tone: ToneKind::None,
    description: "Clean wallpaper-derived Material 3 palette without a desktop theme.",
    window_look: WindowLookRule {
        rounding: 12,
        range: 24,
        power: 3,
        glow: None,
        glow_alpha: None,
        shadow: Some("00000044"),
        inactive: "00000028",
        dim: None,
        sharp: false,
        offset: None,
        border: None,
    },
    bar: PLAIN_LOOK,
    effects: ThemeEffects { subtle: "", strong: "" },
    changes: &[],
};

pub const THEMES: [DesktopThemeDef; 17] = [
    DesktopThemeDef {
        id: ThemeId::Hud,
        name: "HUD",
        tagline: "Arcade HUD desktop",
        icon: "sports_esports",
        lock_theme: "arcade",
        tone: ToneKind::None,
        description: "Your desktop as a game HUD: sharp windows with an accent glow on the focused one, a chamfered HUD bar, a dot grid and corner brackets over the wallpaper, a stage clock and your player level.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 22,
            power: 2,
            glow: Some(ColorRole::Primary),
            glow_alpha: Some("70"),
            shadow: None,
            inactive: "00000066",
            dim: None,
            sharp: false,
            offset: None,
            border: None,
        },
        bar: BarLook {
            shape: StripShapeId::Chamfer,
            font: "JetBrainsMono Nerd Font",
            ui_font: None,
            weight: FontWeight::DemiBold,
            size_delta: -2,
            letter_spacing: 0.0,
            caps: CapsMode::None,
            border: 0,
            border_role: None,
            border_alpha: None,
        },
        effects: ThemeEffects {
            subtle: "A soft vignette, accent light at the screen edges and a hint of accent in the shadows.",
            strong: "A stronger grade plus faint CRT scanlines over everything.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Sharp window corners; the focused window glows in your accent" },
            ThemeChange { icon: "view_agenda", text: "HUD bar: chamfered tags, mono type, diamond workspace pips" },
            ThemeChange { icon: "grid_4x4", text: "Dot grid, corner brackets and a player readout over the wallpaper" },
            ThemeChange { icon: "timer", text: "Stage clock with a day-progress meter" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Terminal,
        name: "Mainframe",
        tagline: "Phosphor terminal desktop",
        icon: "terminal",
        lock_theme: "terminal",
        tone: ToneKind::None,
        description: "A mainframe console in your accent colour: square windows with a faint phosphor halo, a boxed monospace bar, scanlines and a console frame over the wallpaper, and a shell-prompt clock.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 12,
            power: 3,
            glow: Some(ColorRole::Primary),
            glow_alpha: Some("48"),
            shadow: None,
            inactive: "00000000",
            dim: None,
            sharp: false,
            offset: None,
            border: None,
        },
        bar: BarLook {
            shape: StripShapeId::Square,
            font: "Iosevka Nerd Font",
            ui_font: None,
            weight: FontWeight::Medium,
            size_delta: -1,
            letter_spacing: 0.3,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Primary),
            border_alpha: Some(0.45),
        },
        effects: ThemeEffects {
            subtle: "Fine scanlines and a phosphor tint in the shadows.",
            strong: "Heavier scanlines, phosphor tint across the picture and a darker tube vignette.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Square windows with a faint phosphor halo on the focused one" },
            ThemeChange { icon: "check_box_outline_blank", text: "Boxed monospace bar tags, square workspace pips" },
            ThemeChange { icon: "tv", text: "Scanlines and a console frame over the wallpaper" },
            ThemeChange { icon: "schedule", text: "Shell-prompt clock" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Cosmos,
        name: "Astral",
        tagline: "Deep-space desktop",
        icon: "rocket_launch",
        lock_theme: "cosmos",
        tone: ToneKind::None,
        description: "Space over your wallpaper: a still starfield and nebula in your colours, rounded windows with a soft nebula glow, hairline pills on the bar, and an orbital clock.",
        window_look: WindowLookRule {
            rounding: 18,
            range: 30,
            power: 3,
            glow: Some(ColorRole::Primary),
            glow_alpha: Some("50"),
            shadow: None,
            inactive: "00000059",
            dim: None,
            sharp: false,
            offset: None,
            border: None,
        },
        bar: BarLook {
            shape: StripShapeId::Pill,
            font: "Adwaita Sans",
            ui_font: None,
            weight: FontWeight::Medium,
            size_delta: -1,
            letter_spacing: 0.6,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Primary),
            border_alpha: Some(0.3),
        },
        effects: ThemeEffects {
            subtle: "A deep vignette and nebula-tinted shadows.",
            strong: "A stronger vignette, richer colour and deep-space shadows.",
        },
        changes: &[
            ThemeChange { icon: "rounded_corner", text: "Rounded windows; the focused one has a soft nebula glow" },
            ThemeChange { icon: "radio_button_unchecked", text: "Hairline pill tags with airy type on the bar" },
            ThemeChange { icon: "auto_awesome", text: "A still starfield and nebula over the wallpaper" },
            ThemeChange { icon: "track_changes", text: "Orbital clock: the minutes trace an orbit" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Zen,
        name: "Still",
        tagline: "Quiet, minimal desktop",
        icon: "spa",
        lock_theme: "zen",
        tone: ToneKind::None,
        description: "Calm and uncluttered: soft corners, gentle shadows and slightly dimmed background windows, light type in the bar, and a large, quiet clock.",
        window_look: WindowLookRule {
            rounding: 14,
            range: 34,
            power: 4,
            glow: None,
            glow_alpha: None,
            shadow: Some("0000003a"),
            inactive: "0000002e",
            dim: Some(0.08),
            sharp: false,
            offset: None,
            border: None,
        },
        bar: BarLook {
            shape: StripShapeId::Soft,
            font: "Adwaita Sans",
            ui_font: None,
            weight: FontWeight::Light,
            size_delta: 0,
            letter_spacing: 0.3,
            caps: CapsMode::None,
            border: 0,
            border_role: None,
            border_alpha: None,
        },
        effects: ThemeEffects {
            subtle: "Slightly softened colour with a fine film grain.",
            strong: "A muted, filmic grade with warmer highlights and more grain.",
        },
        changes: &[
            ThemeChange { icon: "rounded_corner", text: "Soft corners and gentle shadows; background windows dim a little" },
            ThemeChange { icon: "text_fields", text: "Light type in the bar" },
            ThemeChange { icon: "blur_on", text: "A faint vignette over the wallpaper, nothing else" },
            ThemeChange { icon: "schedule", text: "A large, quiet clock" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Xianxia,
        name: "Cave Abode",
        tagline: "Ink-wash cultivation desktop",
        icon: "landscape",
        lock_theme: "xianxia",
        tone: ToneKind::None,
        description: "A cultivator's cave abode: mist and ink gathering over the wallpaper, seal-cut serif tags on the bar, windows lit by a spirit glow, and a hanging-scroll clock that tells the double-hour (shichen) and your cultivation realm.",
        window_look: WindowLookRule {
            rounding: 4,
            range: 26,
            power: 3,
            glow: Some(ColorRole::Tertiary),
            glow_alpha: Some("60"),
            shadow: None,
            inactive: "00000055",
            dim: None,
            sharp: false,
            offset: None,
            border: None,
        },
        bar: BarLook {
            shape: StripShapeId::Seal,
            font: "Noto Serif",
            ui_font: None,
            weight: FontWeight::Medium,
            size_delta: -1,
            letter_spacing: 0.4,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Tertiary),
            border_alpha: Some(0.5),
        },
        effects: ThemeEffects {
            subtle: "A light ink-and-paper tone with a darker ink vignette.",
            strong: "A strong ink-wash grade: faded colour, paper grain and heavy ink edges.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Nearly square windows lit by a spirit glow" },
            ThemeChange { icon: "approval", text: "Seal-cut tags with serif type on the bar" },
            ThemeChange { icon: "water", text: "Mist and ink over the wallpaper" },
            ThemeChange { icon: "hourglass_top", text: "Hanging-scroll clock: shichen, date and cultivation realm" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Cyberpunk,
        name: "Neon Noir",
        tagline: "Cyberpunk city desktop",
        icon: "location_city",
        lock_theme: "cyberpunk",
        tone: ToneKind::Neon,
        description: "A rain-slick city at night: your wallpaper's colours pushed to glowing neon, windows edged in a neon duotone, cut-corner tags on the bar, rain and a katakana sign over the wallpaper, your street cred, and a glitching neon-sign clock.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 26,
            power: 2,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("80"),
            shadow: None,
            inactive: "000000aa",
            dim: Some(0.12),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent, ColorRole::Accent2],
                angle: 135,
                inactive: ColorRole::Background,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Neon,
            font: "Fragile Bombers",
            ui_font: Some("Rubik"),
            weight: FontWeight::Normal,
            size_delta: 2,
            letter_spacing: 0.6,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.7),
        },
        effects: ThemeEffects {
            subtle: "Neon split-toning (your second neon in the shadows), a noir vignette and a hint of chromatic aberration at the screen edges.",
            strong: "Deeper split-toning, stronger aberration and a fine neon film grain.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Square windows edged in a neon duotone; the rest sink into the dark" },
            ThemeChange { icon: "sell", text: "Cut-corner neon tags with condensed type on the bar" },
            ThemeChange { icon: "grain", text: "Rain, city haze and a katakana neon sign over the wallpaper" },
            ThemeChange { icon: "schedule", text: "A glitching neon-sign clock" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Wabisabi,
        name: "Wabi-sabi",
        tagline: "Traditional Japanese desktop",
        icon: "brush",
        lock_theme: "wabisabi",
        tone: ToneKind::Muted,
        description: "The beauty of the imperfect and the passing: your wallpaper's colours as muted Edo tones, washi paper and a seam of kintsugi gold over the wallpaper, pebble-shaped tags in Mincho type, and an ensō clock that keeps the old calendar and its 72 micro-seasons.",
        window_look: WindowLookRule {
            rounding: 10,
            range: 30,
            power: 3,
            glow: None,
            glow_alpha: None,
            shadow: Some("140c0655"),
            inactive: "0000002e",
            dim: Some(0.05),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent],
                angle: 45,
                inactive: ColorRole::OutlineVariant,
                inactive_alpha: "66",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Pebble,
            font: "Noto Serif CJK JP",
            ui_font: None,
            weight: FontWeight::Normal,
            size_delta: -1,
            letter_spacing: 0.3,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.35),
        },
        effects: ThemeEffects {
            subtle: "Softly faded, warmer colour with a fine paper grain and gently aged edges.",
            strong: "An old woodblock print: faded colour, warm paper and heavier grain.",
        },
        changes: &[
            ThemeChange { icon: "rounded_corner", text: "Softly rounded windows with quiet, earthy borders" },
            ThemeChange { icon: "text_fields", text: "Pebble-shaped tags in Mincho type: no two corners alike" },
            ThemeChange { icon: "texture", text: "Washi paper and a kintsugi seam over the wallpaper" },
            ThemeChange { icon: "schedule", text: "Ensō clock with the old calendar and the micro-season" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::ArtDeco,
        name: "Art Deco",
        tagline: "Jazz Age skyline desktop",
        icon: "apartment",
        lock_theme: "artdeco",
        tone: ToneKind::Gilt,
        description: "The machine age in black lacquer and gold: your wallpaper's colour set as a jewel in gilt, windows framed in a gold hairline, stepped-corner tags in spaced capitals, a sunburst and a stepped gilt frame over the wallpaper, the floor you've risen to, and an elevator-dial clock.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 26,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("3a"),
            shadow: None,
            inactive: "00000077",
            dim: None,
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent],
                angle: 45,
                inactive: ColorRole::Background,
                inactive_alpha: "dd",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Deco,
            font: "Josefin Sans",
            ui_font: None,
            weight: FontWeight::DemiBold,
            size_delta: -3,
            letter_spacing: 1.2,
            caps: CapsMode::AllCaps,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.8),
        },
        effects: ThemeEffects {
            subtle: "A gilded grade: deeper blacks, a gold sheen in the highlights and a soft vignette.",
            strong: "A black-and-gold poster print: colour drained towards lacquer and gilt, with a fine grain.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Square windows framed in a gold hairline" },
            ThemeChange { icon: "stairs", text: "Stepped-corner gilt tags in spaced capitals on the bar" },
            ThemeChange { icon: "wb_twilight", text: "A sunburst and a stepped gilt frame over the wallpaper" },
            ThemeChange { icon: "elevator", text: "Elevator-dial clock; your level is the floor you've risen to" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Gothic,
        name: "Cathedral",
        tagline: "Gothic stained-glass desktop",
        icon: "church",
        lock_theme: "gothic",
        tone: ToneKind::Jewel,
        description: "A cathedral at vespers: your wallpaper's colours as stained glass, shafts of coloured light and drifting dust over the wallpaper, windows leaded in two jewel tones, cusped blackletter tags on the bar, and a rose-window clock that keeps the canonical hours.",
        window_look: WindowLookRule {
            rounding: 3,
            range: 30,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("50"),
            shadow: None,
            inactive: "000000aa",
            dim: Some(0.1),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent, ColorRole::Accent2],
                angle: 45,
                inactive: ColorRole::SurfaceContainerHighest,
                inactive_alpha: "bb",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Cusp,
            font: "Grenze Gotisch",
            ui_font: Some("Alegreya"),
            weight: FontWeight::Medium,
            size_delta: 0,
            letter_spacing: 0.3,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.55),
        },
        effects: ThemeEffects {
            subtle: "Candlelight and stone: warm highlights, cool shadows and a deeper vignette.",
            strong: "The nave at dusk: darker, with the windows' coloured light pooling in the midtones.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Near-square windows leaded in two jewel tones" },
            ThemeChange { icon: "text_fields", text: "Cusped tags with blackletter type on the bar" },
            ThemeChange { icon: "flare", text: "Shafts of stained-glass light and dust over the wallpaper" },
            ThemeChange { icon: "church", text: "Rose-window clock with the canonical hours and the church year" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Newspaper,
        name: "Broadsheet",
        tagline: "Newsprint desktop",
        icon: "newspaper",
        lock_theme: "newspaper",
        tone: ToneKind::Print,
        description: "The morning paper: your wallpaper printed in halftone on newsprint, windows cut out like clippings with hard offset shadows, ruled small-caps tags on the bar, desktop widgets as clippings of newsprint, cut or torn out and taped up with the back page showing through, and a front-page clock that knows which edition is on the street.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 2,
            power: 1,
            glow: None,
            glow_alpha: None,
            shadow: Some("000000a0"),
            inactive: "00000070",
            dim: None,
            sharp: true,
            offset: Some([7, 7]),
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent2],
                angle: 45,
                inactive: ColorRole::Outline,
                inactive_alpha: "aa",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Print,
            font: "Old Standard TT",
            ui_font: None,
            weight: FontWeight::Bold,
            size_delta: -2,
            letter_spacing: 0.6,
            caps: CapsMode::SmallCaps,
            border: 1,
            border_role: Some(ColorRole::Accent2),
            border_alpha: Some(0.85),
        },
        effects: ThemeEffects {
            subtle: "Newsprint: softened colour, a grey paper tone in the highlights and a fine paper grain.",
            strong: "Yesterday's paper: black-and-white newsprint with inky shadows and a heavier grain.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Square windows cut out like clippings, with hard offset shadows" },
            ThemeChange { icon: "view_week", text: "Ruled small-caps tags in Old Standard on the bar" },
            ThemeChange { icon: "texture", text: "Your wallpaper printed in halftone on newsprint" },
            ThemeChange { icon: "schedule", text: "Front-page clock with the dateline and the edition" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Wasteland,
        name: "Wasteland",
        tagline: "Post-apocalyptic desktop",
        icon: "skull",
        lock_theme: "wasteland",
        tone: ToneKind::Dusty,
        description: "After the fall: your wallpaper's colours as weathered paint under a sky of dust, riveted scrap-metal tags stencilled on the bar, rust, grit and hazard tape over the wallpaper, widgets bolted to salvaged plates, and a survival clock that counts the days without incident.",
        window_look: WindowLookRule {
            rounding: 1,
            range: 18,
            power: 3,
            glow: None,
            glow_alpha: None,
            shadow: Some("0c070399"),
            inactive: "00000066",
            dim: Some(0.06),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent2, ColorRole::Accent],
                angle: 135,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Plate,
            font: "Big Shoulders Stencil",
            ui_font: Some("Barlow Semi Condensed"),
            weight: FontWeight::Bold,
            size_delta: 0,
            letter_spacing: 1.1,
            caps: CapsMode::AllCaps,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.55),
        },
        effects: ThemeEffects {
            subtle: "Dust in the air: a bleached, warm grade with amber highlights and fine grit.",
            strong: "A dust storm: harsh bleach-bypass contrast, a rust-orange cast and heavy grit.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Rough square windows edged from hazard amber to rust" },
            ThemeChange { icon: "hardware", text: "Riveted scrap-metal tags stencilled on the bar" },
            ThemeChange { icon: "warning", text: "Dust, rust and hazard tape over the wallpaper" },
            ThemeChange { icon: "schedule", text: "Survival clock: the day, and the days without incident" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Observatory,
        name: "Observatory",
        tagline: "Ancient observatory desktop",
        icon: "explore",
        lock_theme: "observatory",
        tone: ToneKind::Brass,
        description: "A night at the old observatory: engraved brass with your wallpaper's colour as the enamel of the sky, the real sky over the wallpaper as a copperplate star chart facing the meridian (the stars where they stand right now, with the Moon and the planets among them), graduated tags in Fell type on the bar, and an astrolabe clock whose rete turns with the stars.",
        window_look: WindowLookRule {
            rounding: 8,
            range: 26,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("3c"),
            shadow: None,
            inactive: "00000077",
            dim: Some(0.07),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent, ColorRole::Accent2],
                angle: 90,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Scale,
            font: "IM FELL English SC",
            ui_font: Some("EB Garamond"),
            weight: FontWeight::Normal,
            size_delta: 0,
            letter_spacing: 0.5,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.6),
        },
        effects: ThemeEffects {
            subtle: "Nightfall under the dome: cool, blue shadows, warm lamplight in the highlights and a soft vignette.",
            strong: "An old copperplate plate: colour faded to ink and warm paper, with a fine engraver's hatching in the shadows.",
        },
        changes: &[
            ThemeChange { icon: "rounded_corner", text: "Softly rounded windows edged from brass to the sky's enamel" },
            ThemeChange { icon: "straighten", text: "Graduated brass tags in Fell type on the bar" },
            ThemeChange { icon: "stars", text: "The real sky over the wallpaper, engraved like an old star chart" },
            ThemeChange { icon: "explore", text: "Astrolabe clock: the rete turns with the stars" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Abyss,
        name: "Abyss",
        tagline: "Deep-sea submarine desktop",
        icon: "scuba_diving",
        lock_theme: "abyss",
        tone: ToneKind::Lume,
        description: "The deep, as deep as the hour: your wallpaper sunk under water, sunlit at noon and down in the trenches by midnight, with caustics, marine snow and bioluminescence in its colours; backlit instrument tags on the bar and a dive-watch clock.",
        window_look: WindowLookRule {
            rounding: 14,
            range: 30,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("50"),
            shadow: None,
            inactive: "00060c88",
            dim: Some(0.1),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent2, ColorRole::Accent],
                angle: 270,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "aa",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Lume,
            font: "B612",
            ui_font: None,
            weight: FontWeight::Bold,
            size_delta: -2,
            letter_spacing: 0.8,
            caps: CapsMode::AllCaps,
            border: 1,
            border_role: Some(ColorRole::Accent2),
            border_alpha: Some(0.45),
        },
        effects: ThemeEffects {
            subtle: "Under water: the reds soaked up by the sea, cool blue-green shadows and a dark rim like a porthole's.",
            strong: "The deep: colour drained to blue and green, a hazy veil of water and a heavier porthole rim.",
        },
        changes: &[
            ThemeChange { icon: "rounded_corner", text: "Rounded windows lit by a bioluminescent glow" },
            ThemeChange { icon: "radar", text: "Backlit instrument tags with a light strip on the bar" },
            ThemeChange { icon: "water", text: "Your wallpaper under water: caustics, depth haze and marine snow" },
            ThemeChange { icon: "scuba_diving", text: "Dive-watch clock with the zone of the ocean for the hour" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Devaloka,
        name: "Devaloka",
        tagline: "Indian mythology desktop",
        icon: "temple_hindu",
        lock_theme: "devaloka",
        tone: ToneKind::Temple,
        description: "The realm of the devas in marigold gold, your wallpaper's colour beside it as a painter's pigment: a small yantra seal with today's panchang in the corner, temple-border tags on the bar, and a Konark sun-wheel clock.",
        window_look: WindowLookRule {
            rounding: 6,
            range: 28,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("44"),
            shadow: None,
            inactive: "0c050388",
            dim: Some(0.08),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent, ColorRole::Accent2],
                angle: 90,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Zari,
            font: "Eczar",
            ui_font: Some("Tiro Devanagari Sanskrit"),
            weight: FontWeight::DemiBold,
            size_delta: -1,
            letter_spacing: 0.3,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.6),
        },
        effects: ThemeEffects {
            subtle: "Lamplight in the temple: marigold warmth in the highlights, the shadows deepened towards lac red, and a soft vignette.",
            strong: "An old pattachitra: colour settled into painted pigments on cloth, a fine weave and darkened edges.",
        },
        changes: &[
            ThemeChange { icon: "rounded_corner", text: "Gently rounded windows edged from temple gold to your pigment" },
            ThemeChange { icon: "temple_hindu", text: "Temple-border tags in Eczar on the bar" },
            ThemeChange { icon: "filter_vintage", text: "A yantra seal and today's panchang in the corner of the wallpaper" },
            ThemeChange { icon: "wb_sunny", text: "Konark sun-wheel clock: the prahar, the tithi and the nakshatra" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Siege,
        name: "Siege",
        tagline: "Medieval war desktop",
        icon: "swords",
        lock_theme: "siege",
        tone: ToneKind::Heraldic,
        description: "A castle at war: your wallpaper's colour as a heraldic tincture beside burnished steel, your coat of arms and the day of the siege in the corner, smoke and embers, crenellated tags on the bar, and a sword-and-buckler clock.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 22,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("3a"),
            shadow: None,
            inactive: "0a060488",
            dim: Some(0.08),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent2, ColorRole::Accent],
                angle: 90,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Crenel,
            font: "Germania One",
            ui_font: Some("Texturina"),
            weight: FontWeight::Normal,
            size_delta: -2,
            letter_spacing: 0.5,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.6),
        },
        effects: ThemeEffects {
            subtle: "Smoke over the field: colour dulled towards steel and ash while your tincture keeps its colour like a banner, firelight in the highlights and a dark vignette.",
            strong: "The Bayeux Tapestry: the picture worked in wool on linen, in the few dyes the embroiderers had, with the stitches showing.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Square windows edged from steel to your tincture" },
            ThemeChange { icon: "fort", text: "Crenellated tags in Germania One on the bar" },
            ThemeChange { icon: "shield", text: "Your coat of arms and the day of the siege in the corner of the wallpaper, under smoke and embers" },
            ThemeChange { icon: "swords", text: "Sword-and-buckler clock that keeps the watches of the siege" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Sekiro,
        name: "Sekiro",
        tagline: "Shinobi desktop",
        icon: "sports_martial_arts",
        lock_theme: "sekiro",
        tone: ToneKind::Shinobi,
        description: "Ashina at dusk, after Sekiro: the red of a deathblow beside your wallpaper's colour as the season, the shinobi's HUD in the corners (resurrection nodes, your battery as vitality, the idol you rest at), posture-gauge tags on the bar, and a clock whose posture fills as the hour runs out.",
        window_look: WindowLookRule {
            rounding: 0,
            range: 24,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("3c"),
            shadow: None,
            inactive: "08050488",
            dim: Some(0.1),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent, ColorRole::Accent2],
                angle: 135,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Posture,
            font: "Zen Old Mincho",
            ui_font: None,
            weight: FontWeight::Bold,
            size_delta: -1,
            letter_spacing: 0.4,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.6),
        },
        effects: ThemeEffects {
            subtle: "Ashina at dusk: a painterly grade with cool blue-grey shadows and warm light, the reds of maples and blood kept burning, and a dark vignette.",
            strong: "The path of the Shura: the world as the asura sees it, in blood red and ink black.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Square windows edged from blood red to your season's colour" },
            ThemeChange { icon: "linear_scale", text: "Posture-gauge tags in Zen Old Mincho on the bar" },
            ThemeChange { icon: "local_florist", text: "The shinobi's HUD and the falling season over the wallpaper" },
            ThemeChange { icon: "schedule", text: "Posture clock: the gauge fills as the hour runs out" },
        ],
    },
    DesktopThemeDef {
        id: ThemeId::Grimoire,
        name: "Grimoire",
        tagline: "Dark-magic desktop",
        icon: "candle",
        lock_theme: "grimoire",
        tone: ToneKind::Witchfire,
        description: "A necromancer's grimoire by candlelight: your wallpaper's colour as witchfire (embers, when it has none) against bone and ink, ash drifting over the wallpaper with a black candle burning down as your battery and the moon keeping its phase in the corner, thorned tags in Metamorphous on the bar, and a clock that keeps the hours of the planets, as the old books of magic reckon them.",
        window_look: WindowLookRule {
            rounding: 2,
            range: 26,
            power: 3,
            glow: Some(ColorRole::Accent),
            glow_alpha: Some("48"),
            shadow: None,
            inactive: "060406aa",
            dim: Some(0.14),
            sharp: false,
            offset: None,
            border: Some(WindowBorderRule {
                active: &[ColorRole::Accent, ColorRole::Accent2],
                angle: 270,
                inactive: ColorRole::SurfaceContainerHigh,
                inactive_alpha: "cc",
            }),
        },
        bar: BarLook {
            shape: StripShapeId::Thorn,
            font: "Metamorphous",
            ui_font: Some("Spectral"),
            weight: FontWeight::Normal,
            size_delta: -2,
            letter_spacing: 0.3,
            caps: CapsMode::None,
            border: 1,
            border_role: Some(ColorRole::Accent),
            border_alpha: Some(0.55),
        },
        effects: ThemeEffects {
            subtle: "Candlelight in a crypt: colour drained towards bone and ink but for the witchfire's own, which keeps burning, the shadows deepened and the dark pressing in from the corners.",
            strong: "Witch-sight: the world drained to ink and bone, nothing left burning in it but the witchfire's colour, as through a black scrying glass.",
        },
        changes: &[
            ThemeChange { icon: "crop_square", text: "Near-square windows edged from witchfire to bone; the rest sink into the dark" },
            ThemeChange { icon: "sword_rose", text: "Thorned tags in Metamorphous on the bar" },
            ThemeChange { icon: "candle", text: "Ash over the wallpaper, a black candle burning down as your battery, and the moon" },
            ThemeChange { icon: "routine", text: "Clock of the planetary hours, and what the grimoires bid you do in each" },
        ],
    },
];

pub fn has_theme(id: &str) -> bool {
    ThemeId::from_id(id).is_some_and(ThemeId::is_enabled)
}

/// Resolved lock screen theme id when `match_lock` is active (`DesktopTheme.lockTheme`).
pub fn effective_lock_theme(id: ThemeId, match_lock: bool) -> &'static str {
    if id.is_enabled() && match_lock {
        theme_for(id).lock_theme
    } else {
        ""
    }
}

pub fn theme_for(id: ThemeId) -> &'static DesktopThemeDef {
    match id {
        ThemeId::Plain => &PLAIN_THEME,
        _ => &THEMES[id as usize - 1],
    }
}

pub fn look_for(id: ThemeId) -> &'static BarLook {
    &theme_for(id).bar
}

/// Hue of `c` in `0.0..1.0`, or `None` if it is essentially grey (`s < 0.06`).
fn hue_opt(c: Rgba) -> Option<f32> {
    let (h, s, _) = c.to_hsl();
    if s < 0.06 { None } else { Some(h) }
}

fn hue_or(c: Rgba, fallback: f32) -> f32 {
    hue_opt(c).unwrap_or(fallback)
}

/// Own hue from wallpaper, or `None` if grey or matugen fell back to `#4285f4`.
fn own_hue(colors: &Colors, c: Rgba) -> Option<f32> {
    if colors.source_color.trim().eq_ignore_ascii_case("#4285f4") {
        None
    } else {
        hue_opt(c)
    }
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(1.0 - d)
}

fn neon(h: f32, dark: bool) -> Rgba {
    Rgba::from_hsla(h, 1.0, if dark { 0.62 } else { 0.42 }, 1.0)
}

fn muted(c: Rgba, dark: bool) -> Rgba {
    let (_, sat, _) = c.to_hsl();
    let m = Rgba::from_hsla(
        hue_or(c, 0.08),
        (0.08 + sat * 0.24).min(0.32),
        if dark { 0.66 } else { 0.4 },
        1.0,
    );
    m.tint(Rgba::new(0.62, 0.47, 0.33, 0.14))
}

fn jewel(h: f32, dark: bool) -> Rgba {
    Rgba::from_hsla(h, 0.74, if dark { 0.6 } else { 0.42 }, 1.0)
}

fn weathered(c: Rgba, dark: bool) -> Rgba {
    let (_, sat, _) = c.to_hsl();
    let m = Rgba::from_hsla(
        hue_or(c, 0.07),
        (0.14 + sat * 0.3).min(0.42),
        if dark { 0.58 } else { 0.4 },
        1.0,
    );
    m.tint(Rgba::new(0.75, 0.52, 0.28, 0.22))
}

fn to_sea(h: f32) -> f32 {
    let mut d = 0.5 - h;
    if d > 0.5 {
        d -= 1.0;
    }
    if d < -0.5 {
        d += 1.0;
    }
    if d.abs() > 0.34 {
        h
    } else {
        (h + d * 0.33).rem_euclid(1.0)
    }
}

fn biolum(h: f32, dark: bool) -> Rgba {
    Rgba::from_hsla(h, 0.8, if dark { 0.66 } else { 0.38 }, 1.0)
}

pub fn accent_of(id: ThemeId, colors: &Colors) -> Rgba {
    theme_for(id).accent_of(colors)
}

pub fn accent2_of(id: ThemeId, colors: &Colors) -> Rgba {
    theme_for(id).accent2_of(colors)
}

pub fn role_color_for(id: ThemeId, role: ColorRole, colors: &Colors) -> Rgba {
    match role {
        ColorRole::Accent => accent_of(id, colors),
        ColorRole::Accent2 => accent2_of(id, colors),
        _ => colors.role(role.as_str()),
    }
}

impl DesktopThemeDef {
    pub const fn tone_str(&self) -> &'static str {
        self.tone.as_str()
    }

    /// Feature bullet list filtered by whether compositor window options can be modified.
    pub fn changes_of(&self, can_set_options: bool) -> &'static [ThemeChange] {
        if can_set_options || self.changes.is_empty() {
            self.changes
        } else {
            &self.changes[1..]
        }
    }

    /// Primary themed accent color derived from the wallpaper's Material palette.
    pub fn accent_of(&self, colors: &Colors) -> Rgba {
        let dark = colors.is_dark();
        let primary = colors.role("primary");
        match self.tone {
            ToneKind::Neon => neon(hue_or(primary, 0.86), dark),
            ToneKind::Muted => muted(primary, dark),
            ToneKind::Gilt => Rgba::from_hsla(0.118, 0.62, if dark { 0.62 } else { 0.4 }, 1.0)
                .tint(primary.with_alpha(0.08)),
            ToneKind::Jewel => jewel(hue_or(primary, 0.62), dark),
            ToneKind::Print => Rgba::from_hsla(
                hue_or(primary, 0.0),
                0.66,
                if dark { 0.62 } else { 0.42 },
                1.0,
            ),
            ToneKind::Dusty => weathered(primary, dark),
            ToneKind::Brass => Rgba::from_hsla(0.108, 0.5, if dark { 0.6 } else { 0.36 }, 1.0)
                .tint(primary.with_alpha(0.1)),
            ToneKind::Lume => biolum(to_sea(hue_or(primary, 0.52)), dark),
            ToneKind::Temple => Rgba::from_hsla(0.1, 0.84, if dark { 0.58 } else { 0.4 }, 1.0)
                .tint(primary.with_alpha(0.08)),
            ToneKind::Heraldic => {
                let t = Heraldry::tincture_of(primary);
                Rgba::from_hsla(t.h, t.sat, if dark { 0.6 } else { 0.4 }, 1.0)
            }
            ToneKind::Shinobi => Rgba::from_hsla(0.994, 0.74, if dark { 0.54 } else { 0.4 }, 1.0)
                .tint(primary.with_alpha(0.06)),
            ToneKind::Witchfire => match own_hue(colors, primary) {
                None => Rgba::from_hsla(0.045, 0.86, if dark { 0.57 } else { 0.42 }, 1.0),
                Some(h) => Rgba::from_hsla(h, 0.8, if dark { 0.62 } else { 0.42 }, 1.0),
            },
            ToneKind::None => primary,
        }
    }

    /// Secondary themed accent color derived from the wallpaper's Material palette.
    pub fn accent2_of(&self, colors: &Colors) -> Rgba {
        let dark = colors.is_dark();
        let primary = colors.role("primary");
        let tertiary = colors.role("tertiary");
        match self.tone {
            ToneKind::Neon => {
                let a = hue_or(primary, 0.86);
                let b = hue_or(tertiary, 0.52);
                neon(
                    if hue_gap(a, b) < 0.2 {
                        (a + 0.42).rem_euclid(1.0)
                    } else {
                        b
                    },
                    dark,
                )
            }
            ToneKind::Muted => muted(tertiary, dark),
            ToneKind::Gilt => {
                let golden = |h: f32| h > 0.06 && h < 0.18;
                let h = match (hue_opt(primary), hue_opt(tertiary)) {
                    (Some(p), _) if !golden(p) => p,
                    (_, Some(t)) if !golden(t) => t,
                    _ => 0.47,
                };
                Rgba::from_hsla(h, 0.58, if dark { 0.5 } else { 0.34 }, 1.0)
            }
            ToneKind::Jewel => {
                let g = hue_or(primary, 0.62);
                let b = hue_or(tertiary, 0.95);
                jewel(
                    if hue_gap(g, b) < 0.12 {
                        (g + 0.36).rem_euclid(1.0)
                    } else {
                        b
                    },
                    dark,
                )
            }
            ToneKind::Print => {
                if dark {
                    Rgba::from_rgb_u8(0xec, 0xe6, 0xd6)
                } else {
                    Rgba::from_rgb_u8(0x1c, 0x1b, 0x19)
                }
            }
            ToneKind::Dusty => Rgba::from_hsla(0.118, 0.82, if dark { 0.56 } else { 0.42 }, 1.0)
                .tint(tertiary.with_alpha(0.1)),
            ToneKind::Brass => {
                let golden = |h: f32| h > 0.05 && h < 0.2;
                let h = match (hue_opt(primary), hue_opt(tertiary)) {
                    (Some(p), _) if !golden(p) => p,
                    (_, Some(t)) if !golden(t) => t,
                    _ => 0.62,
                };
                Rgba::from_hsla(h, 0.46, if dark { 0.58 } else { 0.34 }, 1.0)
            }
            ToneKind::Lume => Rgba::from_hsla(0.46, 0.7, if dark { 0.7 } else { 0.34 }, 1.0)
                .tint(tertiary.with_alpha(0.08)),
            ToneKind::Temple => {
                let golden = |h: f32| h > 0.05 && h < 0.17;
                let h = match (hue_opt(primary), hue_opt(tertiary)) {
                    (Some(p), _) if !golden(p) => p,
                    (_, Some(t)) if !golden(t) => t,
                    _ => 0.015,
                };
                Rgba::from_hsla(h, 0.66, if dark { 0.56 } else { 0.4 }, 1.0)
            }
            ToneKind::Heraldic => Rgba::from_hsla(0.6, 0.09, if dark { 0.8 } else { 0.34 }, 1.0)
                .tint(primary.with_alpha(0.06)),
            ToneKind::Shinobi => {
                let reddish = |h: f32| h > 0.93 || h < 0.05;
                let h = match (hue_opt(primary), hue_opt(tertiary)) {
                    (Some(p), _) if !reddish(p) => p,
                    (_, Some(t)) if !reddish(t) => t,
                    _ => 0.115,
                };
                Rgba::from_hsla(h, 0.5, if dark { 0.64 } else { 0.36 }, 1.0)
            }
            ToneKind::Witchfire => Rgba::from_hsla(0.11, 0.26, if dark { 0.8 } else { 0.3 }, 1.0)
                .tint(self.accent_of(colors).with_alpha(0.06)),
            ToneKind::None => tertiary,
        }
    }

    pub fn role_color(&self, role: ColorRole, colors: &Colors) -> Rgba {
        role_color_for(self.id, role, colors)
    }

    pub fn radius(&self, normal: f32, h: f32) -> f32 {
        self.bar.radius(normal, h)
    }

    pub fn corner(&self, r: f32, index: usize) -> f32 {
        self.bar.corner(r, index)
    }

    pub fn panel_radius(&self, normal: f32) -> f32 {
        self.bar.panel_radius(normal)
    }

    pub fn rad(&self, normal: f32) -> f32 {
        self.bar.rad(normal)
    }

    pub fn border_color(&self, colors: &Colors) -> Rgba {
        self.bar.border_color(self.id, colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_17_themes_registered_with_unique_ids() {
        assert_eq!(THEMES.len(), 17);
        for (i, id) in ThemeId::THEMES.iter().enumerate() {
            let def = theme_for(*id);
            assert_eq!(def.id, *id);
            assert_eq!(i + 1, *id as usize);
            assert!(!def.name.is_empty());
            assert!(!def.lock_theme.is_empty());
            assert_eq!(def.changes_of(false).len() + 1, def.changes_of(true).len());
        }
    }

    #[test]
    fn palette_toning_rules_behave_as_specified() {
        let mut colors = Colors::default();
        // Print accent2 switches by scheme darkness
        let press = theme_for(ThemeId::Newspaper);
        assert_eq!(press.accent2_of(&colors).to_hex_rgb(), "#ece6d6");
        colors.background = "#faf7f0".into();
        assert_eq!(press.accent2_of(&colors).to_hex_rgb(), "#1c1b19");

        // Witchfire falls back to embers when source_color is #4285f4
        colors = Colors::default();
        colors.source_color = "#4285f4".into();
        let grim = theme_for(ThemeId::Grimoire);
        let ember = grim.accent_of(&colors);
        let (h, s, _) = ember.to_hsl();
        assert!((h - 0.045).abs() < 0.02);
        assert!(s > 0.8);

        // Neon duotone pushes accent2 away when hues are too close
        colors.primary = "#ff0044".into();
        colors.tertiary = "#ff0055".into();
        let cyber = theme_for(ThemeId::Cyberpunk);
        let (h1, s1, _) = cyber.accent_of(&colors).to_hsl();
        let (h2, s2, _) = cyber.accent2_of(&colors).to_hsl();
        assert!(s1 > 0.95 && s2 > 0.95);
        assert!(hue_gap(h1, h2) >= 0.2 - 1e-3);

        // ArtDeco avoids gold for jewel accent2 when primary/tertiary are golden
        colors.primary = "#d4a63a".into();
        colors.tertiary = "#c89d34".into();
        let deco = theme_for(ThemeId::ArtDeco);
        let (jewel_h, _, _) = deco.accent2_of(&colors).to_hsl();
        assert!((jewel_h - 0.47).abs() < 0.02);
    }

    #[test]
    fn bar_radii_and_borders() {
        let colors = Colors::default();
        let hud = theme_for(ThemeId::Hud);
        assert_eq!(hud.radius(16.0, 42.0), 0.0);
        assert_eq!(hud.panel_radius(20.0), 0.0);
        assert_eq!(hud.bar.rad(12.0), 0.0);
        assert_eq!(hud.border_color(&colors), Rgba::TRANSPARENT);

        let cosmos = theme_for(ThemeId::Cosmos);
        assert_eq!(cosmos.radius(16.0, 42.0), 21.0);
        assert_eq!(cosmos.panel_radius(20.0), 20.0);
        assert_eq!(cosmos.bar.rad(12.0), 18.0);
        assert!(cosmos.border_color(&colors).a > 0.25);

        let seal = theme_for(ThemeId::Xianxia);
        assert_eq!(seal.panel_radius(20.0), 4.0);
        assert_eq!(seal.bar.rad(12.0), 3.0);

        let wabi = theme_for(ThemeId::Wabisabi);
        assert_eq!(wabi.corner(10.0, 2), 11.5);
    }
}
