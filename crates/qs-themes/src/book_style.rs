//! Customizer book binding definitions and Edge Line localized pane titles.
//!
//! Ported from `quickshell/modules/customizer/BookStyle.qml` and
//! `quickshell/modules/edgeline/EdgeWords.qml` (GPL-3.0-or-later).

use crate::lore::Clocks;
use crate::themes::accent_of;
use crate::themes::accent2_of;
use crate::widget_style::LabelCase;
use crate::ThemeId;
use qs_core::color::{Colors, Rgba};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PaperKind {
    #[default]
    Scheme,
    Night,
    Stock(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookMark {
    #[default]
    Ring,
    Box,
    Underline,
    Brush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookRule {
    #[default]
    Single,
    Double,
    Thick,
    Dashed,
    None,
    Gold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookPattern {
    #[default]
    None,
    Dots,
    Scanlines,
    Stars,
    Rain,
    Sonar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BookCover {
    #[default]
    None,
    Scheme,
    Color(&'static str),
}

/// Book binding style tokens for the Customizer handbook under a `ThemeId`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BookStyleDef {
    pub theme: ThemeId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub paper: PaperKind,
    pub ink: Option<&'static str>,
    pub display: &'static str,
    pub numeral: Option<&'static str>,
    pub body: &'static str,
    pub ui: &'static str,
    pub cjk: Option<&'static str>,
    pub mark: BookMark,
    pub rule: BookRule,
    pub folio_fmt: &'static str,
    pub lower: bool,
    pub fleuron: &'static str,
    pub radius: i32,
    pub grain: f32,
    pub fibres: f32,
    pub age: f32,
    pub pattern: BookPattern,
    pub drop_cap: bool,
    pub light: bool,
    pub cover: BookCover,
    pub gold: Option<&'static str>,
}

pub const BOOK_STYLES: [BookStyleDef; 18] = [
    BookStyleDef {
        theme: ThemeId::Plain,
        title: "Customize",
        subtitle: "A handbook for your desktop",
        paper: PaperKind::Scheme,
        ink: None,
        display: "Playfair Display",
        numeral: None,
        body: "EB Garamond",
        ui: "EB Garamond",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Single,
        folio_fmt: "— %n —",
        lower: true,
        fleuron: "❦",
        radius: 6,
        grain: 0.45,
        fibres: 0.35,
        age: 0.12,
        pattern: BookPattern::None,
        drop_cap: false,
        light: false,
        cover: BookCover::Scheme,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Hud,
        title: "INSTRUCTION MANUAL",
        subtitle: "Read this before you play",
        paper: PaperKind::Night,
        ink: None,
        display: "Orbitron",
        numeral: None,
        body: "JetBrainsMono Nerd Font",
        ui: "JetBrainsMono Nerd Font",
        cjk: None,
        mark: BookMark::Box,
        rule: BookRule::Dashed,
        folio_fmt: "PAGE %n",
        lower: false,
        fleuron: "◆",
        radius: 0,
        grain: 0.18,
        fibres: 0.0,
        age: 0.0,
        pattern: BookPattern::Dots,
        drop_cap: false,
        light: false,
        cover: BookCover::None,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Terminal,
        title: "QUICKSHELL(7)",
        subtitle: "Quickshell Programmer's Manual",
        paper: PaperKind::Night,
        ink: None,
        display: "Iosevka Nerd Font",
        numeral: None,
        body: "Iosevka Nerd Font",
        ui: "Iosevka Nerd Font",
        cjk: None,
        mark: BookMark::Box,
        rule: BookRule::Dashed,
        folio_fmt: "%n",
        lower: true,
        fleuron: "--",
        radius: 0,
        grain: 0.1,
        fibres: 0.0,
        age: 0.0,
        pattern: BookPattern::Scanlines,
        drop_cap: false,
        light: false,
        cover: BookCover::None,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Cosmos,
        title: "STAR ATLAS",
        subtitle: "Charts of your desktop",
        paper: PaperKind::Night,
        ink: None,
        display: "ESPACION",
        numeral: None,
        body: "Adwaita Sans",
        ui: "Adwaita Sans",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Single,
        folio_fmt: "✦ %n ✦",
        lower: false,
        fleuron: "✦",
        radius: 12,
        grain: 0.15,
        fibres: 0.0,
        age: 0.0,
        pattern: BookPattern::Stars,
        drop_cap: false,
        light: false,
        cover: BookCover::None,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Zen,
        title: "stillness",
        subtitle: "a small book of settings",
        paper: PaperKind::Scheme,
        ink: None,
        display: "Adwaita Sans",
        numeral: None,
        body: "Adwaita Sans",
        ui: "Adwaita Sans",
        cjk: None,
        mark: BookMark::Underline,
        rule: BookRule::None,
        folio_fmt: "%n",
        lower: true,
        fleuron: "·",
        radius: 4,
        grain: 0.12,
        fibres: 0.1,
        age: 0.0,
        pattern: BookPattern::None,
        drop_cap: false,
        light: true,
        cover: BookCover::None,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Xianxia,
        title: "秘笈",
        subtitle: "The Secret Manual of the Cave Abode",
        paper: PaperKind::Stock("#efe5cf"),
        ink: Some("#2a221b"),
        display: "Noto Serif",
        numeral: None,
        body: "Noto Serif",
        ui: "Noto Serif",
        cjk: Some("Ma Shan Zheng"),
        mark: BookMark::Ring,
        rule: BookRule::Double,
        folio_fmt: "· %n ·",
        lower: true,
        fleuron: "❀",
        radius: 3,
        grain: 0.6,
        fibres: 0.8,
        age: 0.35,
        pattern: BookPattern::None,
        drop_cap: false,
        light: false,
        cover: BookCover::Color("#3b2a22"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Cyberpunk,
        title: "BLACK ICE",
        subtitle: "// field manual · 現場マニュアル",
        paper: PaperKind::Night,
        ink: None,
        display: "Fragile Bombers",
        numeral: Some("Rubik"),
        body: "Rubik",
        ui: "Rubik",
        cjk: None,
        mark: BookMark::Box,
        rule: BookRule::Single,
        folio_fmt: "// %n",
        lower: false,
        fleuron: "//",
        radius: 0,
        grain: 0.2,
        fibres: 0.0,
        age: 0.0,
        pattern: BookPattern::Rain,
        drop_cap: false,
        light: false,
        cover: BookCover::None,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Wabisabi,
        title: "手引",
        subtitle: "tebiki · a guide, worn by use",
        paper: PaperKind::Stock("#ece4d5"),
        ink: Some("#2b2520"),
        display: "Noto Serif CJK JP",
        numeral: None,
        body: "Noto Serif CJK JP",
        ui: "Noto Serif CJK JP",
        cjk: Some("Noto Serif CJK JP"),
        mark: BookMark::Brush,
        rule: BookRule::None,
        folio_fmt: "%n",
        lower: true,
        fleuron: "〇",
        radius: 4,
        grain: 0.7,
        fibres: 1.0,
        age: 0.25,
        pattern: BookPattern::None,
        drop_cap: false,
        light: true,
        cover: BookCover::Color("#4a4038"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::ArtDeco,
        title: "THE GRAND DIRECTORY",
        subtitle: "of the Desktop Hotel · every floor",
        paper: PaperKind::Stock("#f0e8d5"),
        ink: Some("#1d1a16"),
        display: "Poiret One",
        numeral: None,
        body: "Josefin Sans",
        ui: "Josefin Sans",
        cjk: None,
        mark: BookMark::Box,
        rule: BookRule::Double,
        folio_fmt: "— %n —",
        lower: false,
        fleuron: "◆",
        radius: 0,
        grain: 0.3,
        fibres: 0.2,
        age: 0.12,
        pattern: BookPattern::None,
        drop_cap: false,
        light: false,
        cover: BookCover::Color("#16130f"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Gothic,
        title: "The Book of Hours",
        subtitle: "of the desktop, set down by hand",
        paper: PaperKind::Stock("#ebdcbd"),
        ink: Some("#241b12"),
        display: "UnifrakturMaguntia",
        numeral: Some("Alegreya"),
        body: "Alegreya",
        ui: "Alegreya",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Double,
        folio_fmt: "· %n ·",
        lower: true,
        fleuron: "❧",
        radius: 0,
        grain: 0.6,
        fibres: 0.45,
        age: 0.55,
        pattern: BookPattern::None,
        drop_cap: true,
        light: false,
        cover: BookCover::Color("#2b1712"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Newspaper,
        title: "The Style Book",
        subtitle: "Rules of the house · printed for the desk",
        paper: PaperKind::Stock("#ebe5d4"),
        ink: Some("#1b1a17"),
        display: "Playfair Display",
        numeral: None,
        body: "Old Standard TT",
        ui: "Old Standard TT",
        cjk: None,
        mark: BookMark::Underline,
        rule: BookRule::Thick,
        folio_fmt: "Page %n",
        lower: true,
        fleuron: "★",
        radius: 0,
        grain: 0.85,
        fibres: 0.3,
        age: 0.28,
        pattern: BookPattern::None,
        drop_cap: true,
        light: false,
        cover: BookCover::Color("#1f1d1a"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Wasteland,
        title: "SURVIVAL MANUAL",
        subtitle: "Field Manual FM 26 · keep this book dry",
        paper: PaperKind::Stock("#d8c9a2"),
        ink: Some("#1e1a14"),
        display: "Stardos Stencil",
        numeral: None,
        body: "Special Elite",
        ui: "Barlow Condensed",
        cjk: None,
        mark: BookMark::Box,
        rule: BookRule::Dashed,
        folio_fmt: "FM 26 · %n",
        lower: false,
        fleuron: "▲",
        radius: 2,
        grain: 0.75,
        fibres: 0.3,
        age: 0.75,
        pattern: BookPattern::None,
        drop_cap: false,
        light: false,
        cover: BookCover::Color("#3d3a2c"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Observatory,
        title: "The Almanack",
        subtitle: "of the desktop, calculated for this year of grace",
        paper: PaperKind::Stock("#e8dec4"),
        ink: Some("#221a11"),
        display: "IM FELL English",
        numeral: None,
        body: "EB Garamond",
        ui: "IM FELL English SC",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Double,
        folio_fmt: "%n",
        lower: true,
        fleuron: "☉",
        radius: 4,
        grain: 0.6,
        fibres: 0.5,
        age: 0.6,
        pattern: BookPattern::None,
        drop_cap: true,
        light: false,
        cover: BookCover::Color("#1f2a33"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Abyss,
        title: "SHIP'S MANUAL",
        subtitle: "Bathysphere · operating instructions",
        paper: PaperKind::Night,
        ink: None,
        display: "Michroma",
        numeral: None,
        body: "B612",
        ui: "B612",
        cjk: None,
        mark: BookMark::Box,
        rule: BookRule::Single,
        folio_fmt: "— %n —",
        lower: false,
        fleuron: "◉",
        radius: 8,
        grain: 0.15,
        fibres: 0.0,
        age: 0.0,
        pattern: BookPattern::Sonar,
        drop_cap: false,
        light: false,
        cover: BookCover::None,
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Devaloka,
        title: "शास्त्र",
        subtitle: "Shastra · the treatise of the desktop",
        paper: PaperKind::Stock("#e6d2a3"),
        ink: Some("#2a1b0f"),
        display: "Eczar",
        numeral: None,
        body: "Tiro Devanagari Sanskrit",
        ui: "Eczar",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Double,
        folio_fmt: "॥ %n ॥",
        lower: true,
        fleuron: "✿",
        radius: 6,
        grain: 0.5,
        fibres: 0.9,
        age: 0.4,
        pattern: BookPattern::None,
        drop_cap: false,
        light: false,
        cover: BookCover::Color("#5a1d14"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Siege,
        title: "The Book of Arms",
        subtitle: "a chronicle kept at the keep",
        paper: PaperKind::Stock("#e6d9b9"),
        ink: Some("#1f1913"),
        display: "Germania One",
        numeral: None,
        body: "Texturina",
        ui: "Texturina",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Double,
        folio_fmt: "· %n ·",
        lower: false,
        fleuron: "✠",
        radius: 1,
        grain: 0.6,
        fibres: 0.4,
        age: 0.5,
        pattern: BookPattern::None,
        drop_cap: true,
        light: false,
        cover: BookCover::Color("#2a2522"),
        gold: None,
    },
    BookStyleDef {
        theme: ThemeId::Sekiro,
        title: "忍びの書",
        subtitle: "The Shinobi's Book",
        paper: PaperKind::Night,
        ink: Some("#e8dfcc"),
        display: "Zen Antique",
        numeral: None,
        body: "Zen Old Mincho",
        ui: "Zen Old Mincho",
        cjk: Some("Zen Antique"),
        mark: BookMark::Brush,
        rule: BookRule::Gold,
        folio_fmt: "— %n —",
        lower: true,
        fleuron: "◆",
        radius: 0,
        grain: 0.3,
        fibres: 0.45,
        age: 0.15,
        pattern: BookPattern::None,
        drop_cap: false,
        light: false,
        cover: BookCover::Color("#0d0b0b"),
        gold: Some("#c9a35b"),
    },
    BookStyleDef {
        theme: ThemeId::Grimoire,
        title: "Liber Umbrarum",
        subtitle: "the book of shadows of this desktop, kept by candlelight",
        paper: PaperKind::Night,
        ink: Some("#e6dccb"),
        display: "Pirata One",
        numeral: Some("Spectral"),
        body: "Spectral",
        ui: "Metamorphous",
        cjk: None,
        mark: BookMark::Ring,
        rule: BookRule::Double,
        folio_fmt: "☽ %n ☾",
        lower: true,
        fleuron: "†",
        radius: 0,
        grain: 0.35,
        fibres: 0.3,
        age: 0.2,
        pattern: BookPattern::None,
        drop_cap: true,
        light: false,
        cover: BookCover::Color("#0c0a0b"),
        gold: None,
    },
];

pub fn book_style(id: ThemeId) -> &'static BookStyleDef {
    &BOOK_STYLES[id as usize]
}

impl BookStyleDef {
    pub fn light_paper(&self, colors: &Colors) -> bool {
        match self.paper {
            PaperKind::Scheme => !colors.is_dark(),
            PaperKind::Night => false,
            PaperKind::Stock(_) => true,
        }
    }

    /// Stock paper tinted slightly toward the wallpaper (`BookStyle.paper`).
    pub fn resolved_paper(&self, colors: &Colors) -> Rgba {
        let primary = colors.role("primary");
        match self.paper {
            PaperKind::Scheme => {
                if colors.is_dark() {
                    colors
                        .role("surface_container_low")
                        .tint(primary.with_alpha(0.03))
                } else {
                    colors
                        .role("surface_container_lowest")
                        .tint(primary.with_alpha(0.04))
                }
            }
            PaperKind::Night => match self.theme {
                ThemeId::Sekiro => Rgba::from_rgb_u8(0x15, 0x12, 0x11)
                    .tint(accent_of(self.theme, colors).with_alpha(0.04)),
                ThemeId::Grimoire => Rgba::from_rgb_u8(0x14, 0x10, 0x12)
                    .tint(accent_of(self.theme, colors).with_alpha(0.04)),
                _ => colors
                    .role("surface_container_lowest")
                    .tint(primary.with_alpha(0.05)),
            },
            PaperKind::Stock(hex) => {
                Rgba::from_hex_or(hex, Rgba::WHITE).tint(primary.with_alpha(0.06))
            }
        }
    }

    pub fn resolved_shade(&self, colors: &Colors) -> Rgba {
        if self.light_paper(colors) {
            self.resolved_paper(colors).darker(2.4)
        } else {
            Rgba::BLACK
        }
    }

    pub fn resolved_ink(&self, colors: &Colors) -> Rgba {
        if let Some(hex) = self.ink {
            Rgba::from_hex_or(hex, Rgba::BLACK)
        } else if self.light_paper(colors) && self.paper != PaperKind::Scheme {
            Rgba::from_rgb_u8(0x1c, 0x19, 0x14)
        } else {
            colors.role("on_surface")
        }
    }

    pub fn resolved_ink_soft(&self, colors: &Colors) -> Rgba {
        self.resolved_ink(colors).with_alpha(0.66)
    }

    pub fn resolved_ink_faint(&self, colors: &Colors) -> Rgba {
        self.resolved_ink(colors).with_alpha(0.42)
    }

    pub fn resolved_line(&self, colors: &Colors) -> Rgba {
        let a = if self.light_paper(colors) { 0.26 } else { 0.2 };
        self.resolved_ink(colors).with_alpha(a)
    }

    pub fn resolved_well(&self, colors: &Colors) -> Rgba {
        let a = if self.light_paper(colors) { 0.06 } else { 0.055 };
        self.resolved_ink(colors).with_alpha(a)
    }

    pub fn resolved_well_hover(&self, colors: &Colors) -> Rgba {
        let a = if self.light_paper(colors) { 0.1 } else { 0.09 };
        self.resolved_ink(colors).with_alpha(a)
    }

    pub fn resolved_accent(&self, colors: &Colors) -> Rgba {
        let paper = self.resolved_paper(colors);
        Self::readable(accent_of(self.theme, colors), paper, 3.2)
    }

    pub fn resolved_accent2(&self, colors: &Colors) -> Rgba {
        let paper = self.resolved_paper(colors);
        Self::readable(accent2_of(self.theme, colors), paper, 3.0)
    }

    pub fn resolved_gold(&self, colors: &Colors) -> Rgba {
        match self.gold {
            Some(hex) => {
                let paper = self.resolved_paper(colors);
                Self::readable(Rgba::from_hex_or(hex, Rgba::WHITE), paper, 2.6)
            }
            None => self.resolved_accent(colors),
        }
    }

    pub fn resolved_on_accent(&self, colors: &Colors) -> Rgba {
        Self::ink_on(self.resolved_accent(colors))
    }

    pub fn resolved_cover(&self, colors: &Colors) -> Rgba {
        match self.cover {
            BookCover::None | BookCover::Scheme => {
                if self.paper == PaperKind::Night {
                    colors.role("surface_container_lowest").darker(1.25)
                } else {
                    colors.role("primary_container")
                }
            }
            BookCover::Color(hex) => Rgba::from_hex_or(hex, Rgba::BLACK)
                .tint(accent_of(self.theme, colors).with_alpha(0.08)),
        }
    }

    pub fn resolved_cover_ink(&self, colors: &Colors) -> Rgba {
        if self.cover == BookCover::Scheme
            || (self.cover == BookCover::None && self.paper != PaperKind::Night)
        {
            return colors.role("on_primary_container");
        }
        let target = if self.theme == ThemeId::Sekiro {
            self.gold
                .map(|h| Rgba::from_hex_or(h, Rgba::WHITE))
                .unwrap_or_else(|| accent_of(self.theme, colors))
        } else {
            accent_of(self.theme, colors)
        };
        Self::readable(target, self.resolved_cover(colors), 3.5)
    }

    pub fn resolved_edge(&self, colors: &Colors) -> Rgba {
        match self.theme {
            ThemeId::ArtDeco | ThemeId::Gothic | ThemeId::Observatory | ThemeId::Devaloka => {
                accent_of(self.theme, colors)
            }
            ThemeId::Sekiro => Rgba::from_rgb_u8(0x8e, 0x1f, 0x1c),
            ThemeId::Grimoire => Rgba::from_rgb_u8(0x5e, 0x12, 0x14),
            _ => {
                let factor = if self.light_paper(colors) { 1.12 } else { 0.8 };
                self.resolved_paper(colors).darker(factor)
            }
        }
    }

    pub fn resolved_ribbon(&self, colors: &Colors) -> Rgba {
        match self.theme {
            ThemeId::Sekiro | ThemeId::Gothic | ThemeId::Siege | ThemeId::Grimoire => {
                Rgba::from_rgb_u8(0x8f, 0x1d, 0x1d)
            }
            _ => Self::readable(
                accent_of(self.theme, colors),
                self.resolved_paper(colors),
                2.2,
            ),
        }
    }

    pub const fn label_caps(&self) -> LabelCase {
        match self.theme {
            ThemeId::Newspaper | ThemeId::Observatory => LabelCase::Small,
            ThemeId::Hud
            | ThemeId::Cyberpunk
            | ThemeId::Abyss
            | ThemeId::Wasteland
            | ThemeId::ArtDeco => LabelCase::Upper,
            _ => LabelCase::None,
        }
    }

    pub const fn label_spacing(&self) -> f32 {
        match self.theme {
            ThemeId::Hud
            | ThemeId::Cyberpunk
            | ThemeId::Abyss
            | ThemeId::ArtDeco
            | ThemeId::Wasteland => 1.4,
            _ => 0.3,
        }
    }

    pub fn body_size(&self) -> i32 {
        match self.body {
            "Josefin Sans"
            | "Special Elite"
            | "IM FELL English"
            | "Alegreya"
            | "EB Garamond"
            | "Texturina" => 15,
            _ => 14,
        }
    }

    pub const fn effective_numeral_font(&self) -> &'static str {
        match self.numeral {
            Some(n) => n,
            None => self.display,
        }
    }

    pub const fn effective_cjk_font(&self) -> &'static str {
        match self.cjk {
            Some(c) => c,
            None => self.display,
        }
    }

    pub fn roman(&self, n: u32) -> String {
        let r = Clocks::roman(n);
        if self.lower {
            r.to_lowercase()
        } else {
            r
        }
    }

    pub fn folio(&self, n: u32) -> String {
        self.folio_fmt.replace("%n", &self.roman(n))
    }

    /// Adjust `c` lightness while keeping hue & saturation until WCAG contrast on `bg` reaches `ratio`.
    pub fn readable(c: Rgba, bg: Rgba, ratio: f32) -> Rgba {
        let mut q = c;
        let darken = bg.relative_luminance() > 0.4;
        let (h, s, mut l) = q.to_hsl();
        for _ in 0..24 {
            if q.wcag_contrast(bg) >= ratio {
                break;
            }
            l = if darken {
                (l - 0.04).max(0.0)
            } else {
                (l + 0.04).min(1.0)
            };
            q = Rgba::from_hsla(h.max(0.0), s, l, 1.0);
        }
        q
    }

    pub fn ink_on(c: Rgba) -> Rgba {
        if c.relative_luminance() > 0.35 {
            Rgba::from_rgb_u8(0x16, 0x13, 0x0f)
        } else {
            Rgba::from_rgb_u8(0xfb, 0xf8, 0xf3)
        }
    }
}

/// Keys for Edge Line localized pane titles (`EdgeWords.qml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeWordKey {
    Workspaces,
    Calendar,
    Network,
    Bluetooth,
    Dns,
    Vpn,
    Sound,
    Notes,
    Commands,
    Tray,
}

pub struct EdgeWords;

impl EdgeWords {
    pub const fn word(key: EdgeWordKey, theme: ThemeId) -> &'static str {
        Self::word_for(key, theme, false)
    }

    pub const fn word_for(key: EdgeWordKey, theme: ThemeId, is_niri: bool) -> &'static str {
        let i = theme as usize;
        match key {
            EdgeWordKey::Workspaces => {
                if matches!(theme, ThemeId::Terminal) && is_niri {
                    "~ $ niri msg workspaces"
                } else {
                    WORKSPACES[i]
                }
            }
            EdgeWordKey::Calendar => CALENDAR[i],
            EdgeWordKey::Network => NETWORK[i],
            EdgeWordKey::Bluetooth => BLUETOOTH[i],
            EdgeWordKey::Dns => DNS[i],
            EdgeWordKey::Vpn => VPN[i],
            EdgeWordKey::Sound => SOUND[i],
            EdgeWordKey::Notes => NOTES[i],
            EdgeWordKey::Commands => COMMANDS[i],
            EdgeWordKey::Tray => TRAY[i],
        }
    }
}

const WORKSPACES: [&str; 18] = [
    "Workspaces",
    "Sectors",
    "~ $ hyprctl workspaces",
    "Orbits",
    "spaces",
    "洞府 · Cave chambers",
    "Districts // 地区",
    "間 · rooms",
    "The floors",
    "The chapels",
    "Departments",
    "Outposts",
    "The houses",
    "Compartments",
    "लोक · Realms",
    "The keeps",
    "Regions",
    "Sanctums",
];

const CALENDAR: [&str; 18] = [
    "Calendar",
    "Mission clock",
    "~ $ cal",
    "Star date",
    "today",
    "历 · Almanac",
    "Timeline // 時間",
    "暦 · the days",
    "The engagement book",
    "Book of hours",
    "Dateline",
    "Logbook",
    "The almanac",
    "Dive log",
    "पञ्चाङ्ग · Panchang",
    "The siege diary",
    "暦 · Seasons",
    "Moons and days",
];

const NETWORK: [&str; 18] = [
    "Wi-Fi",
    "Comms",
    "~ $ nmcli",
    "Relays",
    "connection",
    "传音 · Sound transmission",
    "Net // ネット",
    "縁 · ties",
    "The wireless",
    "The bell tower",
    "The wire",
    "Radio",
    "The aether",
    "Surface link",
    "आकाश · Ether",
    "Beacons",
    "Messengers",
    "Ravens",
];

const BLUETOOTH: [&str; 18] = [
    "Bluetooth",
    "Paired gear",
    "~ $ bluetoothctl",
    "Docked craft",
    "nearby",
    "法器 · Bound artifacts",
    "Linked chrome // 接続",
    "近く · nearby",
    "The valet",
    "The vestry",
    "Correspondents",
    "Salvage",
    "Instruments",
    "Sonar contacts",
    "वाहन · Vahanas",
    "The retinue",
    "Prosthetic tools",
    "Familiars",
];

const DNS: [&str; 18] = [
    "DNS",
    "Resolver",
    "~ $ cat /etc/resolv.conf",
    "Star catalogue",
    "names",
    "问路 · Asking the way",
    "Resolver // 名前解決",
    "名 · names",
    "The switchboard",
    "The parish register",
    "Who's who",
    "Signposts",
    "The catalogue",
    "Chart room",
    "नाम · Names",
    "The heralds",
    "道標 · Signposts",
    "True names",
];

const VPN: [&str; 18] = [
    "VPN",
    "Secure channel",
    "~ $ nmcli con up",
    "Wormholes",
    "tunnel",
    "密道 · Secret passage",
    "Tunnel // トンネル",
    "隠れ道 · hidden path",
    "The private line",
    "The secret stair",
    "Off the record",
    "Smuggler's run",
    "The hidden passage",
    "Silent running",
    "गुप्तमार्ग · Hidden way",
    "The postern gate",
    "隠し通路 · Hidden path",
    "Through the veil",
];

const SOUND: [&str; 18] = [
    "Sound",
    "Audio",
    "~ $ wpctl status",
    "Comms volume",
    "sound",
    "音 · Resonance",
    "Audio // 音",
    "響 · echo",
    "The orchestra",
    "The organ",
    "Wireless set",
    "Noise",
    "The music of the spheres",
    "Hydrophone",
    "नाद · Nada",
    "The war drums",
    "笛 · The flute",
    "Whispers",
];

const NOTES: [&str; 18] = [
    "Notes",
    "Mission notes",
    "~ $ cat notes.txt",
    "Captain's log",
    "notes",
    "玉简 · Jade slips",
    "Memos // メモ",
    "覚書 · jottings",
    "The notepad",
    "Marginalia",
    "Notebook",
    "Scrawls",
    "Observations",
    "Logbook",
    "पत्र · Palm leaves",
    "Dispatches",
    "Scrolls",
    "Marginalia",
];

const COMMANDS: [&str; 18] = [
    "Commands",
    "Command line",
    "~ $ qs ipc call",
    "Mission control",
    "at hand",
    "符箓 · Talismans",
    "Macros // マクロ",
    "道具 · tools",
    "The bell pulls",
    "The incantations",
    "Standing orders",
    "Jury-rigs",
    "The levers",
    "Controls",
    "मन्त्र · Mantras",
    "Orders of the day",
    "忍具 · Shinobi tools",
    "Incantations",
];

const TRAY: [&str; 18] = [
    "Tray",
    "Background tasks",
    "~ $ jobs",
    "Satellites",
    "in the background",
    "随身 · Carried along",
    "Daemons // デーモン",
    "棚 · the shelf",
    "The cloakroom",
    "The cloister",
    "In brief",
    "Stowed",
    "Satellites",
    "Ballast",
    "गण · Attendants",
    "The baggage train",
    "Pouch",
    "Charms",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_18_book_styles_and_edge_words() {
        assert_eq!(BOOK_STYLES.len(), 18);
        let colors = Colors::default();
        for id in ThemeId::ALL {
            let b = book_style(id);
            assert_eq!(b.theme, id);
            assert!(!b.title.is_empty());
            assert!(!b.folio(4).is_empty());
            let paper = b.resolved_paper(&colors);
            let accent = b.resolved_accent(&colors);
            assert!(accent.wcag_contrast(paper) >= 3.0 || b.theme == ThemeId::Plain);
            assert!(!EdgeWords::word(EdgeWordKey::Workspaces, id).is_empty());
            assert!(!EdgeWords::word(EdgeWordKey::Tray, id).is_empty());
        }

        let grimoire = book_style(ThemeId::Grimoire);
        assert_eq!(grimoire.folio(4), "☽ iv ☾");
        assert_eq!(grimoire.body_size(), 14);
        assert_eq!(book_style(ThemeId::ArtDeco).body_size(), 15);
        assert_eq!(book_style(ThemeId::Hud).folio(4), "PAGE IV");
        assert_eq!(
            EdgeWords::word_for(EdgeWordKey::Workspaces, ThemeId::Terminal, true),
            "~ $ niri msg workspaces"
        );
    }
}
