//! Desktop widget & control center visual tokens and per-theme wording.
//!
//! Ported from `quickshell/modules/desktopwidgets/WidgetStyle.qml` and
//! `quickshell/modules/control/ControlStyle.qml` (GPL-3.0-or-later).

use crate::themes::{accent2_of, role_color_for, ColorRole, FontWeight, PEBBLE_CORNERS};
use crate::ThemeId;
use qs_core::color::{Colors, Rgba};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetFrameKind {
    #[default]
    Card,
    Chamfer,
    Console,
    Glass,
    Bare,
    Scroll,
    Neon,
    Washi,
    Gilt,
    Lancet,
    Clipping,
    Scrap,
    Brass,
    Instrument,
    Patta,
    Banner,
    Sumi,
    Codex,
}

impl WidgetFrameKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Chamfer => "chamfer",
            Self::Console => "console",
            Self::Glass => "glass",
            Self::Bare => "bare",
            Self::Scroll => "scroll",
            Self::Neon => "neon",
            Self::Washi => "washi",
            Self::Gilt => "gilt",
            Self::Lancet => "lancet",
            Self::Clipping => "clipping",
            Self::Scrap => "scrap",
            Self::Brass => "brass",
            Self::Instrument => "instrument",
            Self::Patta => "patta",
            Self::Banner => "banner",
            Self::Sumi => "sumi",
            Self::Codex => "codex",
        }
    }

    /// Frames painted dark whatever the wallpaper scheme (`ControlStyle.darkFrame`).
    pub const fn is_dark_frame(self) -> bool {
        matches!(
            self,
            Self::Gilt
                | Self::Lancet
                | Self::Scrap
                | Self::Brass
                | Self::Instrument
                | Self::Patta
                | Self::Banner
                | Self::Sumi
                | Self::Codex
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetBarKind {
    #[default]
    Line,
    Segments,
    Ascii,
    Orbit,
    Hairline,
    Brush,
    Neon,
    Ink,
    Deco,
    Glass,
    Rule,
    Hazard,
    Vernier,
    Sonar,
    Mala,
    Sword,
    Posture,
    Drip,
}

impl WidgetBarKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Segments => "segments",
            Self::Ascii => "ascii",
            Self::Orbit => "orbit",
            Self::Hairline => "hairline",
            Self::Brush => "brush",
            Self::Neon => "neon",
            Self::Ink => "ink",
            Self::Deco => "deco",
            Self::Glass => "glass",
            Self::Rule => "rule",
            Self::Hazard => "hazard",
            Self::Vernier => "vernier",
            Self::Sonar => "sonar",
            Self::Mala => "mala",
            Self::Sword => "sword",
            Self::Posture => "posture",
            Self::Drip => "drip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetArtKind {
    #[default]
    Rounded,
    Chamfer,
    Square,
    Circle,
    Soft,
    Seal,
    Neon,
    Pebble,
    Deco,
    Arch,
    Halftone,
    Taped,
    Medallion,
    Porthole,
    Prabha,
    Heater,
    Tsuba,
    Briar,
}

impl WidgetArtKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rounded => "rounded",
            Self::Chamfer => "chamfer",
            Self::Square => "square",
            Self::Circle => "circle",
            Self::Soft => "soft",
            Self::Seal => "seal",
            Self::Neon => "neon",
            Self::Pebble => "pebble",
            Self::Deco => "deco",
            Self::Arch => "arch",
            Self::Halftone => "halftone",
            Self::Taped => "taped",
            Self::Medallion => "medallion",
            Self::Porthole => "porthole",
            Self::Prabha => "prabha",
            Self::Heater => "heater",
            Self::Tsuba => "tsuba",
            Self::Briar => "briar",
        }
    }

    /// How far the artwork frame reaches outside its bounding box (`ControlStyle.artBleed`).
    pub const fn bleed(self) -> f32 {
        match self {
            Self::Circle => 6.0,
            Self::Medallion | Self::Porthole => 9.0,
            Self::Prabha => 13.0,
            Self::Taped => 6.0,
            Self::Neon => 3.0,
            Self::Tsuba | Self::Briar => 10.0,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LabelCase {
    #[default]
    None,
    Upper,
    Lower,
    Small,
}

impl LabelCase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::Small => "small",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetColorRole {
    OnSurfaceVariant,
    Primary,
    Tertiary,
    Accent,
    Accent2,
    Ink,
}

impl WidgetColorRole {
    fn resolve(self, theme: ThemeId, colors: &Colors, paper_ink: Rgba) -> Rgba {
        match self {
            Self::OnSurfaceVariant => colors.role("on_surface_variant"),
            Self::Primary => role_color_for(theme, ColorRole::Primary, colors),
            Self::Tertiary => role_color_for(theme, ColorRole::Tertiary, colors),
            Self::Accent => role_color_for(theme, ColorRole::Accent, colors),
            Self::Accent2 => role_color_for(theme, ColorRole::Accent2, colors),
            Self::Ink => paper_ink,
        }
    }
}

/// Visual tokens for desktop widgets & control center under a given `ThemeId`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetStyleDef {
    pub theme: ThemeId,
    pub frame: WidgetFrameKind,
    pub font: &'static str,
    pub display: &'static str,
    pub mono: &'static str,
    pub ui: Option<&'static str>,
    pub cjk: Option<&'static str>,
    pub weight: FontWeight,
    pub label_case: LabelCase,
    pub label_spacing: f32,
    pub label_role: WidgetColorRole,
    pub accent_role: WidgetColorRole,
    pub bar: WidgetBarKind,
    pub art: WidgetArtKind,
    pub pad: i32,
    pub paper: bool,
}

pub const WIDGET_STYLES: [WidgetStyleDef; 18] = [
    WidgetStyleDef {
        theme: ThemeId::Plain,
        frame: WidgetFrameKind::Card,
        font: "",
        display: "",
        mono: "JetBrainsMono Nerd Font",
        ui: None,
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 0.4,
        label_role: WidgetColorRole::OnSurfaceVariant,
        accent_role: WidgetColorRole::Primary,
        bar: WidgetBarKind::Line,
        art: WidgetArtKind::Rounded,
        pad: 18,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Hud,
        frame: WidgetFrameKind::Chamfer,
        font: "JetBrainsMono Nerd Font",
        display: "Orbitron",
        mono: "JetBrainsMono Nerd Font",
        ui: None,
        cjk: None,
        weight: FontWeight::Medium,
        label_case: LabelCase::Upper,
        label_spacing: 3.5,
        label_role: WidgetColorRole::Primary,
        accent_role: WidgetColorRole::Primary,
        bar: WidgetBarKind::Segments,
        art: WidgetArtKind::Chamfer,
        pad: 18,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Terminal,
        frame: WidgetFrameKind::Console,
        font: "Iosevka Nerd Font",
        display: "Iosevka Nerd Font",
        mono: "Iosevka Nerd Font",
        ui: None,
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::Lower,
        label_spacing: 0.5,
        label_role: WidgetColorRole::Primary,
        accent_role: WidgetColorRole::Primary,
        bar: WidgetBarKind::Ascii,
        art: WidgetArtKind::Square,
        pad: 16,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Cosmos,
        frame: WidgetFrameKind::Glass,
        font: "Adwaita Sans",
        display: "ESPACION",
        mono: "JetBrainsMono Nerd Font",
        ui: None,
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::Upper,
        label_spacing: 3.0,
        label_role: WidgetColorRole::OnSurfaceVariant,
        accent_role: WidgetColorRole::Primary,
        bar: WidgetBarKind::Orbit,
        art: WidgetArtKind::Circle,
        pad: 20,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Zen,
        frame: WidgetFrameKind::Bare,
        font: "Adwaita Sans",
        display: "Adwaita Sans",
        mono: "Adwaita Sans",
        ui: None,
        cjk: None,
        weight: FontWeight::Light,
        label_case: LabelCase::Lower,
        label_spacing: 0.6,
        label_role: WidgetColorRole::OnSurfaceVariant,
        accent_role: WidgetColorRole::Primary,
        bar: WidgetBarKind::Hairline,
        art: WidgetArtKind::Soft,
        pad: 8,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Xianxia,
        frame: WidgetFrameKind::Scroll,
        font: "Noto Serif",
        display: "Noto Serif",
        mono: "Noto Serif",
        ui: None,
        cjk: Some("Noto Serif CJK SC"),
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 1.0,
        label_role: WidgetColorRole::Tertiary,
        accent_role: WidgetColorRole::Tertiary,
        bar: WidgetBarKind::Brush,
        art: WidgetArtKind::Seal,
        pad: 18,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Cyberpunk,
        frame: WidgetFrameKind::Neon,
        font: "Rubik",
        display: "KogniGear",
        mono: "JetBrainsMono Nerd Font",
        ui: Some("Fragile Bombers"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::Upper,
        label_spacing: 2.5,
        label_role: WidgetColorRole::Accent2,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Neon,
        art: WidgetArtKind::Neon,
        pad: 18,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Wabisabi,
        frame: WidgetFrameKind::Washi,
        font: "Noto Serif CJK JP",
        display: "Noto Serif CJK JP",
        mono: "Noto Serif CJK JP",
        ui: None,
        cjk: Some("Noto Serif CJK JP"),
        weight: FontWeight::Light,
        label_case: LabelCase::Lower,
        label_spacing: 0.8,
        label_role: WidgetColorRole::Accent,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Ink,
        art: WidgetArtKind::Pebble,
        pad: 20,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::ArtDeco,
        frame: WidgetFrameKind::Gilt,
        font: "Josefin Sans",
        display: "Poiret One",
        mono: "Josefin Sans",
        ui: None,
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::Upper,
        label_spacing: 3.0,
        label_role: WidgetColorRole::Accent,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Deco,
        art: WidgetArtKind::Deco,
        pad: 22,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Gothic,
        frame: WidgetFrameKind::Lancet,
        font: "Alegreya",
        display: "UnifrakturMaguntia",
        mono: "Alegreya",
        ui: Some("Grenze Gotisch"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 0.4,
        label_role: WidgetColorRole::Accent,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Glass,
        art: WidgetArtKind::Arch,
        pad: 20,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Newspaper,
        frame: WidgetFrameKind::Clipping,
        font: "Old Standard TT",
        display: "Playfair Display",
        mono: "Old Standard TT",
        ui: None,
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::Small,
        label_spacing: 1.0,
        label_role: WidgetColorRole::Ink,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Rule,
        art: WidgetArtKind::Halftone,
        pad: 18,
        paper: true,
    },
    WidgetStyleDef {
        theme: ThemeId::Wasteland,
        frame: WidgetFrameKind::Scrap,
        font: "Barlow Semi Condensed",
        display: "Stardos Stencil",
        mono: "Barlow Condensed",
        ui: Some("Big Shoulders Stencil"),
        cjk: None,
        weight: FontWeight::Medium,
        label_case: LabelCase::Upper,
        label_spacing: 1.5,
        label_role: WidgetColorRole::Accent2,
        accent_role: WidgetColorRole::Accent2,
        bar: WidgetBarKind::Hazard,
        art: WidgetArtKind::Taped,
        pad: 22,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Observatory,
        frame: WidgetFrameKind::Brass,
        font: "EB Garamond",
        display: "IM FELL English",
        mono: "EB Garamond",
        ui: Some("IM FELL English SC"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 1.2,
        label_role: WidgetColorRole::Accent,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Vernier,
        art: WidgetArtKind::Medallion,
        pad: 22,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Abyss,
        frame: WidgetFrameKind::Instrument,
        font: "B612",
        display: "Michroma",
        mono: "B612 Mono",
        ui: Some("B612"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::Upper,
        label_spacing: 2.2,
        label_role: WidgetColorRole::Accent2,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Sonar,
        art: WidgetArtKind::Porthole,
        pad: 20,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Devaloka,
        frame: WidgetFrameKind::Patta,
        font: "Tiro Devanagari Sanskrit",
        display: "Eczar",
        mono: "Tiro Devanagari Sanskrit",
        ui: Some("Eczar"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 0.6,
        label_role: WidgetColorRole::Accent,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Mala,
        art: WidgetArtKind::Prabha,
        pad: 22,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Siege,
        frame: WidgetFrameKind::Banner,
        font: "Texturina",
        display: "Germania One",
        mono: "Texturina",
        ui: Some("Germania One"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 0.6,
        label_role: WidgetColorRole::Accent2,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Sword,
        art: WidgetArtKind::Heater,
        pad: 22,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Sekiro,
        frame: WidgetFrameKind::Sumi,
        font: "Zen Old Mincho",
        display: "Zen Antique",
        mono: "Zen Old Mincho",
        ui: Some("Zen Old Mincho"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 0.6,
        label_role: WidgetColorRole::Accent2,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Posture,
        art: WidgetArtKind::Tsuba,
        pad: 20,
        paper: false,
    },
    WidgetStyleDef {
        theme: ThemeId::Grimoire,
        frame: WidgetFrameKind::Codex,
        font: "Spectral",
        display: "Pirata One",
        mono: "Spectral",
        ui: Some("Metamorphous"),
        cjk: None,
        weight: FontWeight::Normal,
        label_case: LabelCase::None,
        label_spacing: 0.5,
        label_role: WidgetColorRole::Accent2,
        accent_role: WidgetColorRole::Accent,
        bar: WidgetBarKind::Drip,
        art: WidgetArtKind::Briar,
        pad: 22,
        paper: false,
    },
];

pub fn widget_style(id: ThemeId) -> &'static WidgetStyleDef {
    &WIDGET_STYLES[id as usize]
}

impl WidgetStyleDef {
    /// Printer's ink on paper clippings (`#1b1a17`) or `Colors.on_surface`.
    pub fn ink(&self, colors: &Colors) -> Rgba {
        if self.paper {
            Rgba::from_rgb_u8(0x1b, 0x1a, 0x17)
        } else {
            colors.role("on_surface")
        }
    }

    /// Widget accent color (`WidgetStyle.accent`).
    pub fn accent(&self, colors: &Colors) -> Rgba {
        let a = self.accent_role.resolve(self.theme, colors, self.ink(colors));
        if self.paper {
            let (h, _, _) = a.to_hsl();
            Rgba::from_hsla(h.max(0.0), 0.68, 0.4, 1.0)
        } else {
            a
        }
    }

    /// Widget label color (`WidgetStyle.labelColor`).
    pub fn label_color(&self, colors: &Colors) -> Rgba {
        self.label_role.resolve(self.theme, colors, self.ink(colors))
    }

    pub fn format_label(&self, text: &str) -> String {
        match self.label_case {
            LabelCase::Upper => text.to_uppercase(),
            LabelCase::Lower => text.to_lowercase(),
            LabelCase::None | LabelCase::Small => text.to_string(),
        }
    }

    /// Control center UI font (`ControlStyle.ui`).
    pub fn control_ui_font(&self) -> &'static str {
        if let Some(u) = self.ui {
            u
        } else if let Some(c) = self.cjk {
            c
        } else if self.frame == WidgetFrameKind::Chamfer {
            self.mono
        } else {
            self.font
        }
    }

    /// Control center ink (`ControlStyle.ink`).
    pub fn control_ink(&self, colors: &Colors) -> Rgba {
        if self.paper {
            Rgba::from_rgb_u8(0x1b, 0x1a, 0x17)
        } else if self.frame.is_dark_frame() && !colors.is_dark() {
            colors.role("inverse_on_surface")
        } else {
            colors.role("on_surface")
        }
    }

    /// Control center secondary accent (`ControlStyle.accent2`).
    pub fn control_accent2(&self, colors: &Colors) -> Rgba {
        if self.paper {
            self.accent(colors)
        } else {
            accent2_of(self.theme, colors)
        }
    }

    /// Control center label color (`ControlStyle.labelColor`).
    pub fn control_label_color(&self, colors: &Colors) -> Rgba {
        if self.paper {
            self.control_ink(colors)
        } else {
            self.label_color(colors)
        }
    }

    /// Control center radius (`ControlStyle.radius`).
    pub fn control_radius(&self, normal: f32) -> f32 {
        match self.frame {
            WidgetFrameKind::Chamfer
            | WidgetFrameKind::Console
            | WidgetFrameKind::Neon
            | WidgetFrameKind::Gilt
            | WidgetFrameKind::Clipping
            | WidgetFrameKind::Sumi => 0.0,
            WidgetFrameKind::Banner => 1.0,
            WidgetFrameKind::Scrap | WidgetFrameKind::Codex => 2.0,
            WidgetFrameKind::Scroll | WidgetFrameKind::Lancet | WidgetFrameKind::Brass => {
                normal.min(4.0)
            }
            WidgetFrameKind::Patta => normal.min(5.0),
            WidgetFrameKind::Glass => (normal * 1.4).round(),
            _ => normal,
        }
    }

    /// Individual corner radius for control center cards (`ControlStyle.corner`).
    pub fn control_corner(&self, normal: f32, index: usize) -> f32 {
        let r = self.control_radius(normal);
        if self.frame == WidgetFrameKind::Washi {
            r * PEBBLE_CORNERS[index % 4]
        } else {
            r
        }
    }
}

/// Keys into `WidgetStyle.words`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WidgetWordKey {
    Music,
    MusicIdle,
    Sysmon,
    Quote,
    Cpu,
    Ram,
    Temp,
    Disk,
    Uptime,
    Notifications,
    NotifyIdle,
    Launcher,
    LauncherSearch,
    LauncherEmpty,
}

pub struct WidgetWords;

impl WidgetWords {
    pub const fn word(key: WidgetWordKey, theme: ThemeId) -> &'static str {
        let i = theme as usize;
        match key {
            WidgetWordKey::Music => MUSIC[i],
            WidgetWordKey::MusicIdle => MUSIC_IDLE[i],
            WidgetWordKey::Sysmon => SYSMON[i],
            WidgetWordKey::Quote => QUOTE[i],
            WidgetWordKey::Cpu => CPU[i],
            WidgetWordKey::Ram => RAM[i],
            WidgetWordKey::Temp => TEMP[i],
            WidgetWordKey::Disk => DISK[i],
            WidgetWordKey::Uptime => UPTIME[i],
            WidgetWordKey::Notifications => NOTIFICATIONS[i],
            WidgetWordKey::NotifyIdle => NOTIFY_IDLE[i],
            WidgetWordKey::Launcher => LAUNCHER[i],
            WidgetWordKey::LauncherSearch => LAUNCHER_SEARCH[i],
            WidgetWordKey::LauncherEmpty => LAUNCHER_EMPTY[i],
        }
    }

    /// Same as `word()`, substituting `%u` (used in `NotifyIdle`) with `user`.
    pub fn word_for_user(key: WidgetWordKey, theme: ThemeId, user: &str) -> String {
        let u = if user.is_empty() { "you" } else { user };
        Self::word(key, theme).replace("%u", u)
    }
}

// Indexed by `ThemeId as usize` (0..18: Plain, Hud, Terminal, Cosmos, Zen, Xianxia, Cyberpunk,
// Wabisabi, ArtDeco, Gothic, Newspaper, Wasteland, Observatory, Abyss, Devaloka, Siege, Sekiro, Grimoire).
const MUSIC: [&str; 18] = [
    "Now playing",
    "Now playing",
    "~/music $ playerctl status",
    "Transmission",
    "listening",
    "琴音 · Qin melody",
    "Now playing // 再生中",
    "音 · sound",
    "On the gramophone",
    "The choir sings",
    "Topping the charts",
    "Salvaged radio",
    "Music of the spheres",
    "Hydrophone",
    "गान · The Gandharvas sing",
    "The minstrels play",
    "笛 · A mournful whistle",
    "Danse macabre",
];

const MUSIC_IDLE: [&str; 18] = [
    "Nothing playing",
    "No signal",
    "no players found",
    "Silence between stars",
    "quiet",
    "琴弦静 · The strings are still",
    "Dead air",
    "静寂 · stillness",
    "The band is taking five",
    "The choir is silent",
    "No music news today",
    "Static on every frequency",
    "The spheres are silent",
    "Only whale song",
    "The veena rests",
    "The minstrels rest",
    "Only the wind in the silver grass",
    "The dead are quiet tonight",
];

const SYSMON: [&str; 18] = [
    "System",
    "System status",
    "~ $ top -b -n1",
    "Ship systems",
    "",
    "气海 · Sea of Qi",
    "Cyberdeck // 電脳",
    "炉 · the hearth",
    "The engine room",
    "The workings",
    "Market report",
    "Rig status",
    "The orrery",
    "Boat systems",
    "यन्त्र · The yantra",
    "The garrison",
    "忍義手 · The Shinobi Prosthetic",
    "The cauldron",
];

const QUOTE: [&str; 18] = [
    "Dad joke",
    "Side quest",
    "~ $ fortune",
    "Incoming signal",
    "a thought",
    "箴言 · Proverb",
    "Street talk // 噂",
    "言の葉 · words",
    "Overheard at the speakeasy",
    "From the scriptorium",
    "Funny pages",
    "Scrawled on the wall",
    "From the almanac",
    "Overheard in the mess",
    "नारद उवाच · Narada said",
    "Round the campfire",
    "Hanbei the Undying says",
    "From beyond the veil",
];

const CPU: [&str; 18] = [
    "CPU",
    "CPU",
    "cpu",
    "Reactor",
    "mind",
    "灵力 Spirit",
    "Neural core",
    "火 fire",
    "Dynamo",
    "The great wheel",
    "Processor index",
    "Engine",
    "Clockwork",
    "Propulsion",
    "प्राण Prana",
    "Siege engines",
    "体幹 Posture",
    "Witchfire",
];

const RAM: [&str; 18] = [
    "Memory",
    "MEM",
    "mem",
    "Memory core",
    "memory",
    "神识 Sense",
    "RAM",
    "水 water",
    "Ledger",
    "The library",
    "Memory futures",
    "Supplies",
    "Tables",
    "Ballast",
    "स्मृति Smriti",
    "Provisions",
    "Memories",
    "Spirits bound",
];

const TEMP: [&str; 18] = [
    "Temperature",
    "TEMP",
    "tmp",
    "Hull temp",
    "warmth",
    "丹火 Pill fire",
    "Heat",
    "湯 heat",
    "Boiler",
    "The forge",
    "Weather",
    "Heat",
    "The lamp",
    "Coolant",
    "अग्नि Agni",
    "Boiling oil",
    "Flame Vent",
    "Brimstone",
];

const DISK: [&str; 18] = [
    "Disk",
    "DISK",
    "dsk",
    "Cargo",
    "space",
    "储物 Storage",
    "Shards",
    "蔵 storehouse",
    "Vault",
    "The crypt",
    "Archives",
    "Stash",
    "Star catalogue",
    "Hold",
    "कोश Kosha",
    "The armoury",
    "Healing Gourd",
    "The ossuary",
];

const UPTIME: [&str; 18] = [
    "Up",
    "UPTIME",
    "up",
    "Mission time",
    "awake",
    "闭关 Seclusion",
    "Jacked in",
    "時 hours",
    "Open since",
    "Vigil",
    "In print",
    "Survived",
    "Observing",
    "Submerged",
    "तपस् Tapas",
    "Under siege",
    "Undying",
    "Risen",
];

const NOTIFICATIONS: [&str; 18] = [
    "Notifications",
    "Quest log",
    "~ $ mail",
    "Incoming transmissions",
    "messages",
    "传书 · Flying letters",
    "Incoming // 着信",
    "便り · letters",
    "Telegrams",
    "Tidings",
    "Stop press",
    "Radio chatter",
    "Correspondence",
    "Radio room",
    "मेघदूत · The cloud messenger",
    "Dispatches",
    "書状 · Missives",
    "Omens",
];

const NOTIFY_IDLE: [&str; 18] = [
    "You're all caught up",
    "No active quests",
    "No mail for %u",
    "Only the hum of the void",
    "nothing to attend to",
    "清静 · All is still",
    "No new messages // 着信なし",
    "便りのないのは良い便り · no news is good news",
    "No telegrams this evening",
    "The bell is silent",
    "Nothing fit to print",
    "Nobody's out there",
    "Nothing by the evening post",
    "Only static from the surface",
    "शान्तिः · All is at peace",
    "No riders at the gate",
    "No word from the castle",
    "The bones say nothing, %u",
];

const LAUNCHER: [&str; 18] = [
    "Applications",
    "Inventory",
    "~ $ ls /usr/share/applications",
    "Launch bay",
    "tools",
    "法宝 · Treasures",
    "Programs // プログラム",
    "道具 · tools",
    "The directory",
    "The reliquary",
    "Classifieds",
    "Salvage",
    "Instruments",
    "Equipment locker",
    "अस्त्र · The astras",
    "The arsenal",
    "忍具 · Shinobi Tools",
    "Spells",
];

const LAUNCHER_SEARCH: [&str; 18] = [
    "Search apps",
    "Search inventory",
    "find -iname …",
    "Set a course",
    "seek",
    "Call a treasure by name",
    "Query // 検索",
    "探す · seek",
    "Which floor?",
    "Seek, and ye shall find",
    "Search the classifieds",
    "Rummage through the scrap",
    "Find it in the catalogue",
    "Ping for a contact",
    "मन्त्र · Speak its mantra",
    "Name your weapon",
    "Choose a tool",
    "Speak the incantation",
];

const LAUNCHER_EMPTY: [&str; 18] = [
    "No apps match",
    "Item not found",
    "find: no matches",
    "Nothing on the scanners",
    "nothing here",
    "无 · Nothing answers the call",
    "No signal // 該当なし",
    "無 · nothing",
    "There's no such floor",
    "It is written nowhere",
    "No such listing",
    "Nothing worth salvaging",
    "No such star in the catalogue",
    "No contact",
    "Not even Narada has heard of it",
    "No such weapon in the arsenal",
    "Nothing but ash",
    "No such spell is written here",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_18_widget_styles_and_words() {
        assert_eq!(WIDGET_STYLES.len(), 18);
        let colors = Colors::default();
        for id in ThemeId::ALL {
            let st = widget_style(id);
            assert_eq!(st.theme, id);
            assert!(!WidgetWords::word(WidgetWordKey::Music, id).is_empty());
            assert!(!WidgetWords::word(WidgetWordKey::Launcher, id).is_empty());
            let _ = st.accent(&colors);
            let _ = st.label_color(&colors);
            let _ = st.control_ink(&colors);
        }

        let news = widget_style(ThemeId::Newspaper);
        assert!(news.paper);
        assert_eq!(news.ink(&colors).to_hex_rgb(), "#1b1a17");
        assert_eq!(news.label_color(&colors).to_hex_rgb(), "#1b1a17");

        assert_eq!(
            WidgetWords::word_for_user(WidgetWordKey::NotifyIdle, ThemeId::Terminal, "alice"),
            "No mail for alice"
        );
        assert_eq!(
            WidgetWords::word_for_user(WidgetWordKey::NotifyIdle, ThemeId::Grimoire, "bob"),
            "The bones say nothing, bob"
        );
    }
}
