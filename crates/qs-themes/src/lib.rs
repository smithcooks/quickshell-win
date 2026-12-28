//! Desktop themes, strip shapes, widget styles, book styles, astronomy, panchang,
//! heraldry, lockscreen & power themes for `quickshell-win`.
//!
//! Ported from `dhrruvsharma/shell` (GPL-3.0-or-later).

pub mod book_style;
pub mod lock_power;
pub mod lore;
pub mod strip_shape;
pub mod themes;
pub mod widget_style;

pub use book_style::{
    book_style, BookCover, BookMark, BookPattern, BookRule, BookStyleDef, EdgeWordKey, EdgeWords,
    PaperKind, BOOK_STYLES,
};
pub use lock_power::{
    active_lock_ids, has_lock_theme, lock_theme, lock_theme_for, pick_lock_theme, power_scene,
    FontManifestEntry, LockThemeSpec, PowerActionId, PowerActionSpec, PowerRiteMessage,
    PowerSceneSpec, DEFAULT_LOCK_THEME_ID, LOCK_THEMES, POWER_SCENES, SYMBOLS_FONT,
    THEME_FONT_MANIFEST,
};
pub use lore::{
    current_hostname, current_username, local_timezone_name, local_utc_offset_mins, AltAz,
    AshinaStretch, CanonicalHour, Clocks, CoatOfArms, ConstellationFigure, CultivationRealm,
    DateTime, Deco, Deep, Deva, Gothic, GrimoireMoon, Heraldry, Hex, KnightMuster,
    LiturgicalSeason, MicroSeason, MoonPos, Muhurta, Neon, ObservingSite, OceanZone, Panchang,
    PlanetPos, PlanetaryHour, PlanetaryRuler, Prahar, Press, ResolvedTincture, SekiroSeason,
    SekkiTerm, Shichen, Shinobi, SiegeSeason, SiegeWatch, Sky, StarData, SunEvents, SunPos,
    TinctureDef, Wabi, WabiGrade, War, Waste, Xian,
};
pub use strip_shape::{
    strip_style, trace_svg, turn_svg, CornerKind, FramePiece, FramePieceRole, FrameRect,
    StripJoin, StripShapeId, StripStyleDef, TracePoint, TrimKind, STRIP_STYLES,
};
pub use themes::{
    accent2_of, accent_of, effective_lock_theme, has_theme, look_for, role_color_for, theme_for,
    BarLook, CapsMode, ColorRole, DesktopThemeDef, FontWeight, ThemeChange, ThemeEffects,
    ToneKind, WindowBorderRule, WindowLookRule, PEBBLE_CORNERS, PLAIN_LOOK, PLAIN_THEME, THEMES,
};
pub use widget_style::{
    widget_style, LabelCase, WidgetArtKind, WidgetBarKind, WidgetColorRole, WidgetFrameKind,
    WidgetStyleDef, WidgetWordKey, WidgetWords, WIDGET_STYLES,
};

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// All supported desktop theme identifiers: `Plain` (no theme) plus the 17 desktop themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ThemeId {
    #[default]
    #[serde(rename = "")]
    Plain,
    #[serde(rename = "hud")]
    Hud,
    #[serde(rename = "terminal")]
    Terminal,
    #[serde(rename = "cosmos")]
    Cosmos,
    #[serde(rename = "zen")]
    Zen,
    #[serde(rename = "xianxia")]
    Xianxia,
    #[serde(rename = "cyberpunk")]
    Cyberpunk,
    #[serde(rename = "wabisabi")]
    Wabisabi,
    #[serde(rename = "artdeco")]
    ArtDeco,
    #[serde(rename = "gothic")]
    Gothic,
    #[serde(rename = "newspaper")]
    Newspaper,
    #[serde(rename = "wasteland")]
    Wasteland,
    #[serde(rename = "observatory")]
    Observatory,
    #[serde(rename = "abyss")]
    Abyss,
    #[serde(rename = "devaloka")]
    Devaloka,
    #[serde(rename = "siege")]
    Siege,
    #[serde(rename = "sekiro")]
    Sekiro,
    #[serde(rename = "grimoire")]
    Grimoire,
}

impl ThemeId {
    /// The 17 active desktop themes (excluding `Plain`).
    pub const THEMES: [Self; 17] = [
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

    /// All 18 entries (`Plain` + 17 themes), ordered identically to style lookup tables.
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

    pub const fn id(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Hud => "hud",
            Self::Terminal => "terminal",
            Self::Cosmos => "cosmos",
            Self::Zen => "zen",
            Self::Xianxia => "xianxia",
            Self::Cyberpunk => "cyberpunk",
            Self::Wabisabi => "wabisabi",
            Self::ArtDeco => "artdeco",
            Self::Gothic => "gothic",
            Self::Newspaper => "newspaper",
            Self::Wasteland => "wasteland",
            Self::Observatory => "observatory",
            Self::Abyss => "abyss",
            Self::Devaloka => "devaloka",
            Self::Siege => "siege",
            Self::Sekiro => "sekiro",
            Self::Grimoire => "grimoire",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "plain" | "none" => Some(Self::Plain),
            "hud" => Some(Self::Hud),
            "terminal" => Some(Self::Terminal),
            "cosmos" => Some(Self::Cosmos),
            "zen" => Some(Self::Zen),
            "xianxia" => Some(Self::Xianxia),
            "cyberpunk" => Some(Self::Cyberpunk),
            "wabisabi" => Some(Self::Wabisabi),
            "artdeco" => Some(Self::ArtDeco),
            "gothic" => Some(Self::Gothic),
            "newspaper" => Some(Self::Newspaper),
            "wasteland" => Some(Self::Wasteland),
            "observatory" => Some(Self::Observatory),
            "abyss" => Some(Self::Abyss),
            "devaloka" => Some(Self::Devaloka),
            "siege" => Some(Self::Siege),
            "sekiro" => Some(Self::Sekiro),
            "grimoire" => Some(Self::Grimoire),
            _ => None,
        }
    }

    pub fn from_id_or_plain(s: &str) -> Self {
        Self::from_id(s).unwrap_or(Self::Plain)
    }

    pub const fn is_enabled(self) -> bool {
        !matches!(self, Self::Plain)
    }
}

impl fmt::Display for ThemeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for ThemeId {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_id(s).ok_or(())
    }
}

pub fn theme_count() -> usize {
    ThemeId::THEMES.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_id_roundtrip_and_serde() {
        assert_eq!(theme_count(), 17);
        assert_eq!(ThemeId::ALL.len(), 18);
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::from_id(id.id()), Some(id));
            let json = serde_json::to_string(&id).unwrap();
            let back: ThemeId = serde_json::from_str(&json).unwrap();
            assert_eq!(back, id);
        }
        assert!(!ThemeId::Plain.is_enabled());
        assert!(ThemeId::Sekiro.is_enabled());
    }
}
