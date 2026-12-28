//! Lock screen theme specifications, themed power menu scenes, and theme font manifest.
//!
//! Ported from `quickshell/services/LockScreen.qml`, `quickshell/modules/power/*Power.qml`,
//! and `quickshell/install.sh` (GPL-3.0-or-later).

use crate::ThemeId;
use serde::{Deserialize, Serialize};

/// Specification for one of the 17 lock screen themes (`LockScreen.qml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockThemeSpec {
    pub id: &'static str,
    pub desktop_theme: ThemeId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub description: &'static str,
    pub intro_ms: u32,
    pub outro_ms: u32,
    pub reward_base_ms: u32,
    pub reward_level_up_ms: u32,
    pub reward_achievement_ms: u32,
    pub ambient: bool,
}

pub const DEFAULT_LOCK_THEME_ID: &str = "arcade";

pub const LOCK_THEMES: [LockThemeSpec; 17] = [
    LockThemeSpec {
        id: "arcade",
        desktop_theme: ThemeId::Hud,
        title: "Pause Menu",
        subtitle: "Arcade HUD",
        description: "Sci-fi game HUD with XP, ranks, combos, lives and trophies. Tiles fly away on lock; an XP read-out on unlock.",
        intro_ms: 1250,
        outro_ms: 900,
        reward_base_ms: 1150,
        reward_level_up_ms: 900,
        reward_achievement_ms: 450,
        ambient: false,
    },
    LockThemeSpec {
        id: "xianxia",
        desktop_theme: ThemeId::Xianxia,
        title: "Sealed Cave Abode",
        subtitle: "Xianxia · 洞府封印",
        description: "Your wallpaper as a moonlit ink painting, sealed by a golden formation. Incense sticks are lives; unlocking is a breakthrough.",
        intro_ms: 1700,
        outro_ms: 1150,
        reward_base_ms: 1400,
        reward_level_up_ms: 1000,
        reward_achievement_ms: 450,
        ambient: true,
    },
    LockThemeSpec {
        id: "terminal",
        desktop_theme: ThemeId::Terminal,
        title: "Mainframe",
        subtitle: "Phosphor CRT terminal",
        description: "A glowing CRT console: the desktop collapses to a line and a dot, and you log in like it's 1985.",
        intro_ms: 1350,
        outro_ms: 1050,
        reward_base_ms: 1500,
        reward_level_up_ms: 500,
        reward_achievement_ms: 350,
        ambient: true,
    },
    LockThemeSpec {
        id: "cosmos",
        desktop_theme: ThemeId::Cosmos,
        title: "Astral",
        subtitle: "Deep space",
        description: "The desktop spirals into a singularity; your passcode charts a constellation across a living starfield.",
        intro_ms: 1600,
        outro_ms: 1100,
        reward_base_ms: 1300,
        reward_level_up_ms: 900,
        reward_achievement_ms: 450,
        ambient: true,
    },
    LockThemeSpec {
        id: "zen",
        desktop_theme: ThemeId::Zen,
        title: "Still",
        subtitle: "Minimal glass",
        description: "Just the time, a soft focus pull and a glass field. The quickest unlock of the set.",
        intro_ms: 900,
        outro_ms: 520,
        reward_base_ms: 280,
        reward_level_up_ms: 0,
        reward_achievement_ms: 0,
        ambient: false,
    },
    LockThemeSpec {
        id: "cyberpunk",
        desktop_theme: ThemeId::Cyberpunk,
        title: "Black ICE",
        subtitle: "Cyberpunk · 攻性防壁",
        description: "Your deck behind black ICE in a rain-slick neon city. The desktop glitches out, your passcode is a breach, wrong ones raise the trace, and getting in pays street cred.",
        intro_ms: 1250,
        outro_ms: 950,
        reward_base_ms: 1350,
        reward_level_up_ms: 900,
        reward_achievement_ms: 450,
        ambient: true,
    },
    LockThemeSpec {
        id: "wabisabi",
        desktop_theme: ThemeId::Wabisabi,
        title: "Ensō",
        subtitle: "Wabi-sabi · 円相",
        description: "The desktop yellows into old washi paper. Each keystroke moves the brush around an ensō; mistakes crack it, and coming home mends the cracks with gold.",
        intro_ms: 1500,
        outro_ms: 1100,
        reward_base_ms: 1350,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
    LockThemeSpec {
        id: "artdeco",
        desktop_theme: ThemeId::ArtDeco,
        title: "Express Elevator",
        subtitle: "Art Deco · Going up",
        description: "A 1920s skyscraper's lift: gold-and-lacquer doors engraved with your wallpaper slide shut. Each keystroke takes you up a floor; a wrong floor drops you to the lobby, and the right one rings the bell for the penthouse.",
        intro_ms: 1400,
        outro_ms: 1100,
        reward_base_ms: 1500,
        reward_level_up_ms: 800,
        reward_achievement_ms: 400,
        ambient: false,
    },
    LockThemeSpec {
        id: "gothic",
        desktop_theme: ThemeId::Gothic,
        title: "Rose Window",
        subtitle: "Cathedral · Fenestra rosea",
        description: "The desktop turns to leaded glass and falls away into a candlelit nave. Each keystroke lights a pane of a rose window glazed in your wallpaper's colours; a wrong one cracks the glass and snuffs a candle, and coming home floods it with light.",
        intro_ms: 1450,
        outro_ms: 1150,
        reward_base_ms: 1500,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
    LockThemeSpec {
        id: "newspaper",
        desktop_theme: ThemeId::Newspaper,
        title: "Extra! Extra!",
        subtitle: "Broadsheet · Stop the press",
        description: "Your desktop becomes the front-page photograph of your own paper. The passcode fills today's crossword, wrong ones print corrections, too many halt the presses, and getting in spins an EXTRA edition onto the screen.",
        intro_ms: 1300,
        outro_ms: 1150,
        reward_base_ms: 1600,
        reward_level_up_ms: 800,
        reward_achievement_ms: 400,
        ambient: false,
    },
    LockThemeSpec {
        id: "wasteland",
        desktop_theme: ThemeId::Wasteland,
        title: "Blast Door",
        subtitle: "Wasteland · Bunker 7",
        description: "A rusted blast shutter slams down over the desktop in a cloud of dust. Each keystroke lights a code lamp; wrong codes rattle the door and push the Geiger counter up, and the right one rolls the shutter back up.",
        intro_ms: 1250,
        outro_ms: 1100,
        reward_base_ms: 1450,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: false,
    },
    LockThemeSpec {
        id: "observatory",
        desktop_theme: ThemeId::Observatory,
        title: "Astrolabe",
        subtitle: "Observatory · Stellae fixae",
        description: "Night falls on the desktop and the dome opens on tonight's sky. An astrolabe set for your latitude turns with the stars: each keystroke sights one on the rete, a wrong one clouds the sky and brings an eclipse closer, and the right one clears the heavens.",
        intro_ms: 1550,
        outro_ms: 1200,
        reward_base_ms: 1450,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: false,
    },
    LockThemeSpec {
        id: "abyss",
        desktop_theme: ThemeId::Abyss,
        title: "Bathysphere",
        subtitle: "Abyss · Half a mile down",
        description: "The desktop floods and sinks into the deep, and you're watching the dark through a bathysphere's porthole. Each keystroke pings the sonar and wakes a light in the water; wrong ones spring a leak and cost you air, and the right one blows the ballast and brings you back up.",
        intro_ms: 1450,
        outro_ms: 1250,
        reward_base_ms: 1450,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
    LockThemeSpec {
        id: "devaloka",
        desktop_theme: ThemeId::Devaloka,
        title: "Samudra Manthan",
        subtitle: "Devaloka · समुद्र मन्थन",
        description: "The desktop is churned into the ocean of milk. Mount Mandara turns in the serpent Vasuki's coils: each keystroke brings a treasure up out of the sea, a wrong one raises the Halahala poison and spoils a kalash of amrita, and the right one brings up the amrita itself.",
        intro_ms: 1450,
        outro_ms: 1200,
        reward_base_ms: 1450,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
    LockThemeSpec {
        id: "siege",
        desktop_theme: ThemeId::Siege,
        title: "Portcullis",
        subtitle: "Siege · hold the gate",
        description: "Night falls and the portcullis crashes down over the desktop, torches in the gatehouse and your banner on the lintel. Each letter of the watchword winches the gate up a notch and calls a knight to the muster; a false one drops it with a crash and strikes one of your banners, the true one lets you in.",
        intro_ms: 1600,
        outro_ms: 1250,
        reward_base_ms: 1450,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
    LockThemeSpec {
        id: "sekiro",
        desktop_theme: ThemeId::Sekiro,
        title: "Deathblow",
        subtitle: "Sekiro · 忍殺",
        description: "Night falls on Ashina, a great moon over the desktop and the silver grass rising. Your passcode is a duel: each keystroke deflects a blow and fills the foe's posture, a wrong one is a perilous attack that strikes out a resurrection node (spend them all and it's 死 until you rise again), and the right one is the deathblow: 忍殺.",
        intro_ms: 1500,
        outro_ms: 1250,
        reward_base_ms: 1600,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
    LockThemeSpec {
        id: "grimoire",
        desktop_theme: ThemeId::Grimoire,
        title: "Summoning",
        subtitle: "Grimoire · the witching hour",
        description: "The desktop burns away like a page held to a candle, leaving a summoning circle chalked in the dark with ash on the air. Each keystroke lights a candle at a point of the star of the planets, then burns one of its lines, then wakes one of the names round its ring; a wrong password blows the flames low and closes one of the eyes that watch over you (spend them all and the circle breaks until it mends), and the right one seals the pact.",
        intro_ms: 1500,
        outro_ms: 1150,
        reward_base_ms: 1600,
        reward_level_up_ms: 850,
        reward_achievement_ms: 400,
        ambient: true,
    },
];

pub fn has_lock_theme(id: &str) -> bool {
    LOCK_THEMES.iter().any(|t| t.id == id)
}

pub fn lock_theme(id: &str) -> &'static LockThemeSpec {
    LOCK_THEMES
        .iter()
        .find(|t| t.id == id)
        .unwrap_or(&LOCK_THEMES[0])
}

pub fn lock_theme_for(theme: ThemeId) -> &'static LockThemeSpec {
    if theme == ThemeId::Plain {
        return &LOCK_THEMES[0];
    }
    LOCK_THEMES
        .iter()
        .find(|t| t.desktop_theme == theme)
        .unwrap_or(&LOCK_THEMES[0])
}

/// Filter and deduplicate active lock theme ids, falling back to `["arcade"]`.
pub fn active_lock_ids(active: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for id in active {
        if let Some(spec) = LOCK_THEMES.iter().find(|t| t.id == id.as_str()) {
            if !out.contains(&spec.id) {
                out.push(spec.id);
            }
        }
    }
    if out.is_empty() {
        out.push(DEFAULT_LOCK_THEME_ID);
    }
    out
}

/// Pick the next lock theme id (`LockScreen.pick()`), avoiding repeating `last` when possible.
pub fn pick_lock_theme(active: &[String], shuffle: bool, last: &str, rand_index: usize) -> &'static str {
    let ids = active_lock_ids(active);
    if !shuffle || ids.len() == 1 {
        return ids[0];
    }
    let fresh: Vec<&'static str> = ids.iter().copied().filter(|&id| id != last).collect();
    let pool = if fresh.is_empty() { &ids } else { &fresh };
    pool[rand_index % pool.len()]
}

// ── Power Menu (`modules/power/PowerMenu.qml` & `*Power.qml`) ────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerActionId {
    Lock,
    Sleep,
    Logout,
    Reboot,
    Poweroff,
}

impl PowerActionId {
    pub const ALL: [Self; 5] = [
        Self::Lock,
        Self::Sleep,
        Self::Logout,
        Self::Reboot,
        Self::Poweroff,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Sleep => "sleep",
            Self::Logout => "logout",
            Self::Reboot => "reboot",
            Self::Poweroff => "poweroff",
        }
    }

    pub const fn is_quick(self) -> bool {
        matches!(self, Self::Lock | Self::Sleep)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerActionSpec {
    pub id: PowerActionId,
    pub title: &'static str,
    pub symbol: &'static str,
    pub gloss: &'static str,
    pub icon: &'static str,
    pub quick: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerRiteMessage {
    pub symbol: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
}

/// Complete scene specification for each of the 18 power menu themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerSceneSpec {
    pub theme: ThemeId,
    pub intro_ms: u32,
    pub outro_ms: u32,
    pub rite_ms: u32,
    pub quick_ms: u32,
    pub ambient: bool,
    pub default_current: i8,
    pub esc_hint: &'static str,
    pub actions: [PowerActionSpec; 5],
    pub logout_rite: PowerRiteMessage,
    pub reboot_rite: PowerRiteMessage,
    pub poweroff_rite: PowerRiteMessage,
}

impl PowerSceneSpec {
    pub const fn rite_for(&self, id: PowerActionId) -> Option<PowerRiteMessage> {
        match id {
            PowerActionId::Logout => Some(self.logout_rite),
            PowerActionId::Reboot => Some(self.reboot_rite),
            PowerActionId::Poweroff => Some(self.poweroff_rite),
            PowerActionId::Lock | PowerActionId::Sleep => None,
        }
    }

    /// Format a rite message replacing `{user}`, `{USER}`, `{User}`, `{host}`, `{hold}` placeholders.
    pub fn format_rite(msg: PowerRiteMessage, user: &str, host: &str) -> (String, String, String) {
        let u = if user.is_empty() { "you" } else { user };
        let mut chars = u.chars();
        let u_cap = match chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        };
        let u_upper = u.to_uppercase();
        let h = if host.is_empty() { "mainframe" } else { host };
        let mut h_chars = h.chars();
        let hold = match h_chars.next() {
            Some(c) => c.to_uppercase().collect::<String>() + h_chars.as_str(),
            None => u_cap.clone(),
        };
        let sub = |s: &str| -> String {
            s.replace("{user}", u)
                .replace("{User}", &u_cap)
                .replace("{USER}", &u_upper)
                .replace("{host}", h)
                .replace("{hold}", &hold)
        };
        (sub(msg.symbol), sub(msg.title), sub(msg.subtitle))
    }
}

pub const POWER_SCENES: [PowerSceneSpec; 18] = [
    // 0: Plain (`PlainPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Plain,
        intro_ms: 620,
        outro_ms: 320,
        rite_ms: 1500,
        quick_ms: 300,
        ambient: false,
        default_current: -1,
        esc_hint: "Esc to go back",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "Lock",      symbol: "", gloss: "", icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "Sleep",     symbol: "", gloss: "", icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "Log out",   symbol: "", gloss: "", icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "Restart",   symbol: "", gloss: "", icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Shut down", symbol: "", gloss: "", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "Logging out…",   subtitle: "See you soon, {User}" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "Restarting…",    subtitle: "Back in a moment" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "Shutting down…", subtitle: "Good night, {User}" },
    },
    // 1: HUD (`HudPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Hud,
        intro_ms: 720,
        outro_ms: 320,
        rite_ms: 2500,
        quick_ms: 300,
        ambient: true,
        default_current: 0,
        esc_hint: "RESUME",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "LOCK",          symbol: "L", gloss: "Lock the screen. Everything stays as you left it.", icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "SLEEP",         symbol: "S", gloss: "Save to memory and rest. Any key wakes it.",       icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "QUIT TO TITLE", symbol: "O", gloss: "End the session and return to the login screen.",  icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "RESTART",       symbol: "R", gloss: "Reboot the machine. Continue from the title screen.", icon: "restart_alt",      quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "QUIT GAME",     symbol: "P", gloss: "Shut down the machine. Thanks for playing!",       icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "PLAYER 1 HAS LEFT THE GAME", subtitle: "PRESS START" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "CONTINUE?",                  subtitle: "LOADING" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "GAME OVER",                  subtitle: "THANKS FOR PLAYING, {USER}" },
    },
    // 2: Terminal (`TerminalPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Terminal,
        intro_ms: 820,
        outro_ms: 300,
        rite_ms: 3000,
        quick_ms: 300,
        ambient: true,
        default_current: 0,
        esc_hint: "< Cancel >",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "lock",     symbol: "L", gloss: "loginctl lock-session",        icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "suspend",  symbol: "S", gloss: "systemctl suspend",            icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "logout",   symbol: "O", gloss: "loginctl terminate-user",      icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "reboot",   symbol: "R", gloss: "systemctl reboot",             icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "poweroff", symbol: "P", gloss: "systemctl poweroff",           icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "OK", title: "Stopped Session 1 of User {user}.", subtitle: "Connection to {host} closed." },
        reboot_rite:   PowerRiteMessage { symbol: "OK", title: "Finished System Reboot.",          subtitle: "Rebooting." },
        poweroff_rite: PowerRiteMessage { symbol: "OK", title: "Finished System Power Off.",       subtitle: "Powering off." },
    },
    // 3: Cosmos (`CosmosPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Cosmos,
        intro_ms: 950,
        outro_ms: 360,
        rite_ms: 2800,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "ESC  ·  STAY IN ORBIT",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "AIRLOCK",   symbol: "", gloss: "seal the hatch  ·  lock", icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "HIBERNATE", symbol: "", gloss: "cryosleep  ·  sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "EJECT",     symbol: "", gloss: "leave orbit  ·  log out", icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "RELAUNCH",  symbol: "", gloss: "restart",                 icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "GO DARK",   symbol: "", gloss: "shut down",               icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "UNDOCKED",         subtitle: "SAFE TRAVELS, {USER}" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "JUMP COMPLETE",    subtitle: "SEE YOU ON THE OTHER SIDE" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "ALL SYSTEMS DARK", subtitle: "GOOD NIGHT, COMMANDER" },
    },
    // 4: Zen (`ZenPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Zen,
        intro_ms: 1100,
        outro_ms: 420,
        rite_ms: 2600,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "esc  ·  stay",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "lock",      symbol: "", gloss: "", icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "sleep",     symbol: "", gloss: "", icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "sign out",  symbol: "", gloss: "", icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "restart",   symbol: "", gloss: "", icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "shut down", symbol: "", gloss: "", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "until next time", subtitle: "" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "begin again",     subtitle: "" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "goodnight",       subtitle: "" },
    },
    // 5: Xianxia (`XianxiaPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Xianxia,
        intro_ms: 950,
        outro_ms: 380,
        rite_ms: 2800,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · remain in seclusion",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "Seal the abode",     symbol: "封", gloss: "Lock",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "Rest a while",       symbol: "眠", gloss: "Sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "Leave the mountain", symbol: "离", gloss: "Log out",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "Rebirth",            symbol: "轮", gloss: "Restart",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Nirvana",            symbol: "寂", gloss: "Shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "离", title: "Leave the mountain", subtitle: "The mountain gate opens before you" },
        reboot_rite:   PowerRiteMessage { symbol: "轮", title: "Rebirth",            subtitle: "The wheel turns · return renewed" },
        poweroff_rite: PowerRiteMessage { symbol: "寂", title: "Nirvana",            subtitle: "Stillness · the abode sleeps" },
    },
    // 6: Cyberpunk (`NeonPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Cyberpunk,
        intro_ms: 900,
        outro_ms: 340,
        rite_ms: 2600,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "ESC  //  STAY JACKED IN",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "LOCK",    symbol: "ロック",     gloss: "ロック",     icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "SLEEP",   symbol: "スリープ",   gloss: "スリープ",   icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "LOG OUT", symbol: "ログアウト", gloss: "ログアウト", icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "REBOOT",  symbol: "再起動",     gloss: "再起動",     icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "HALT",    symbol: "電源オフ",   gloss: "電源オフ",   icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "切断",     title: "切断",     subtitle: "CONNECTION TERMINATED" },
        reboot_rite:   PowerRiteMessage { symbol: "再起動中", title: "再起動中", subtitle: "REBOOTING  //  BACK ONLINE SOON" },
        poweroff_rite: PowerRiteMessage { symbol: "おやすみ", title: "おやすみ", subtitle: "GOOD NIGHT, {USER}" },
    },
    // 7: Wabisabi (`WabiPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Wabisabi,
        intro_ms: 1000,
        outro_ms: 380,
        rite_ms: 3000,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "esc  ·  stay a while",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "close",      symbol: "閉", gloss: "lock",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "sleep",      symbol: "眠", gloss: "sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "leave",      symbol: "去", gloss: "log out",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "come round", symbol: "巡", gloss: "restart",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "end",        symbol: "終", gloss: "shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "去", title: "またね",         subtitle: "until we meet again" },
        reboot_rite:   PowerRiteMessage { symbol: "巡", title: "また巡る",       subtitle: "and round again" },
        poweroff_rite: PowerRiteMessage { symbol: "終", title: "おやすみなさい", subtitle: "rest well" },
    },
    // 8: ArtDeco (`DecoPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::ArtDeco,
        intro_ms: 950,
        outro_ms: 380,
        rite_ms: 3000,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "ESC  ·  STAY ON THIS FLOOR",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "DO NOT DISTURB", symbol: "I",   gloss: "lock",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "TURN-DOWN",      symbol: "II",  gloss: "sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "CHECK OUT",      symbol: "III", gloss: "log out",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "ENCORE",         symbol: "IV",  gloss: "restart",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "LIGHTS OUT",     symbol: "V",   gloss: "shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "III", title: "CHECKED OUT", subtitle: "thank you for staying with us" },
        reboot_rite:   PowerRiteMessage { symbol: "IV",  title: "GOING UP",    subtitle: "back in a moment" },
        poweroff_rite: PowerRiteMessage { symbol: "V",   title: "GOOD NIGHT",  subtitle: "the building is closed" },
    },
    // 9: Gothic (`GothicPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Gothic,
        intro_ms: 1000,
        outro_ms: 380,
        rite_ms: 3200,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · remain at prayer",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "Sanctuary",     symbol: "", gloss: "bar the doors · lock",          icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "Rest",          symbol: "", gloss: "sleep",                         icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "Ite, missa est", symbol: "", gloss: "go in peace · log out",        icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "Toll again",    symbol: "", gloss: "restart",                       icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Compline",      symbol: "", gloss: "the close of day · shut down",  icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "Ite, missa est",      subtitle: "go forth, the office is ended" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "The bell tolls again", subtitle: "until the next hour" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "Compline",             subtitle: "the day is done · go in peace" },
    },
    // 10: Newspaper (`BroadsheetPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Newspaper,
        intro_ms: 950,
        outro_ms: 360,
        rite_ms: 3000,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc to hold the front page  ·  continued on page A2",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "DESK LEFT UNATTENDED", symbol: "HOLD",        gloss: "lock",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "CITY SLEEPS",          symbol: "AFTER HOURS", gloss: "sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "RESIDENT SIGNS OFF",   symbol: "FILED",       gloss: "log out",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "SECOND EDITION ROLLS", symbol: "REPRINT",     gloss: "restart",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "PRESSES HALTED",       symbol: "-30-",        gloss: "shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "FILED",   title: "— 30 —",                 subtitle: "{User} has signed off for the day." },
        reboot_rite:   PowerRiteMessage { symbol: "REPRINT", title: "EXTRA! MACHINE RESTARTS", subtitle: "Back on the street in minutes, editors promise" },
        poweroff_rite: PowerRiteMessage { symbol: "-30-",    title: "— 30 —",                 subtitle: "Good night from the newsroom." },
    },
    // 11: Wasteland (`WastelandPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Wasteland,
        intro_ms: 900,
        outro_ms: 360,
        rite_ms: 3000,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "ESC · STAY PUT",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "BAR THE DOOR", symbol: "", gloss: "LOCK",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "LIE LOW",      symbol: "", gloss: "SLEEP",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "HIT THE ROAD", symbol: "", gloss: "LOG OUT",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "JUMP-START",   symbol: "", gloss: "RESTART",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "KILL SWITCH",  symbol: "", gloss: "SHUT DOWN", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "GONE SCAVENGING", subtitle: "back when the dust settles" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "BACK BY SUNDOWN", subtitle: "rig restarting" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "NOBODY HOME",     subtitle: "lights out till sunrise" },
    },
    // 12: Observatory (`ObservatoryPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Observatory,
        intro_ms: 1000,
        outro_ms: 380,
        rite_ms: 3000,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · keep observing",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "Cap the lens",   symbol: "", gloss: "lock",      icon: "camera",      quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "Rest",           symbol: "", gloss: "sleep",     icon: "bedtime",     quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "Sign the log",   symbol: "", gloss: "log out",   icon: "history_edu", quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "Turn again",     symbol: "", gloss: "restart",   icon: "autorenew",   quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Close the dome", symbol: "", gloss: "shut down", icon: "roofing",     quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "Signed out of the log",  subtitle: "clear skies, {user}" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "The heavens turn again", subtitle: "back by the next transit" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "The dome is closed",     subtitle: "clear skies, {user}" },
    },
    // 13: Abyss (`AbyssPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Abyss,
        intro_ms: 1000,
        outro_ms: 380,
        rite_ms: 3200,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "ESC  ·  MAINTAIN COURSE",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "SEAL\nHATCH",   symbol: "", gloss: "lock",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "HOLD\nDEPTH",   symbol: "", gloss: "sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "SURFACE",       symbol: "", gloss: "log out",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "DIVE\nAGAIN",   symbol: "", gloss: "restart",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "ABANDON\nSHIP", symbol: "", gloss: "shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "SURFACED",               subtitle: "fair winds, {user}" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "DIVING AGAIN",           subtitle: "back on station shortly" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "ALL HANDS ABANDON SHIP", subtitle: "the boat goes dark" },
    },
    // 14: Devaloka (`DevalokaPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Devaloka,
        intro_ms: 1000,
        outro_ms: 380,
        rite_ms: 3200,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · remain in the temple",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "raksha",     symbol: "रक्षा",     gloss: "protection · lock", icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "nidra",      symbol: "निद्रा",     gloss: "sleep",             icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "vidā",       symbol: "विदा",       gloss: "farewell · log out", icon: "logout",            quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "punarjanma", symbol: "पुनर्जन्म", gloss: "rebirth · restart", icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "moksha",     symbol: "मोक्ष",     gloss: "release · shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "विदा",       title: "विदा",       subtitle: "go well, {user}" },
        reboot_rite:   PowerRiteMessage { symbol: "पुनर्जन्म", title: "पुनर्जन्म", subtitle: "the wheel turns, and all returns" },
        poweroff_rite: PowerRiteMessage { symbol: "मोक्ष",     title: "मोक्ष",     subtitle: "the lamps are at rest" },
    },
    // 15: Siege (`SiegePower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Siege,
        intro_ms: 1000,
        outro_ms: 380,
        rite_ms: 3200,
        quick_ms: 300,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · hold the walls",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "Raise the drawbridge", symbol: "", gloss: "lock",      icon: "key",     quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "Stand down",           symbol: "", gloss: "sleep",     icon: "bedtime", quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "Ride out",             symbol: "", gloss: "log out",   icon: "♞",       quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "Regroup",              symbol: "", gloss: "restart",   icon: "swords",  quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Strike camp",          symbol: "", gloss: "shut down", icon: "camping", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "", title: "Ride out",               subtitle: "Godspeed, {hold}" },
        reboot_rite:   PowerRiteMessage { symbol: "", title: "Regroup at first light", subtitle: "the host will muster again" },
        poweroff_rite: PowerRiteMessage { symbol: "", title: "The host strikes camp",  subtitle: "the watch passes to the night" },
    },
    // 16: Sekiro (`SekiroPower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Sekiro,
        intro_ms: 950,
        outro_ms: 380,
        rite_ms: 3000,
        quick_ms: 320,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · leave the idol",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "Rest",               symbol: "", gloss: "lock",      icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "Meditate",           symbol: "", gloss: "sleep",     icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "Return",             symbol: "", gloss: "log out",   icon: "logout",             quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "Resurrect",          symbol: "", gloss: "restart",   icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Immortal Severance", symbol: "", gloss: "shut down", icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "竜の帰郷", title: "RETURN",             subtitle: "the Divine Heir goes home to the West" },
        reboot_rite:   PowerRiteMessage { symbol: "回生",     title: "RESURRECTION",       subtitle: "shadows die twice" },
        poweroff_rite: PowerRiteMessage { symbol: "不死断ち", title: "IMMORTAL SEVERANCE", subtitle: "hesitation is defeat" },
    },
    // 17: Grimoire (`GrimoirePower.qml`)
    PowerSceneSpec {
        theme: ThemeId::Grimoire,
        intro_ms: 1100,
        outro_ms: 420,
        rite_ms: 2600,
        quick_ms: 320,
        ambient: true,
        default_current: -1,
        esc_hint: "Esc · leave the cards be",
        actions: [
            PowerActionSpec { id: PowerActionId::Lock,     title: "The High Priestess", symbol: "II",    gloss: "keep your secrets · lock",       icon: "lock",               quick: true },
            PowerActionSpec { id: PowerActionId::Sleep,    title: "The Moon",           symbol: "XVIII", gloss: "dream a while · sleep",          icon: "bedtime",            quick: true },
            PowerActionSpec { id: PowerActionId::Logout,   title: "The Hermit",         symbol: "IX",    gloss: "go off with your lamp · log out", icon: "logout",            quick: false },
            PowerActionSpec { id: PowerActionId::Reboot,   title: "The Wheel",          symbol: "X",     gloss: "turn again · restart",           icon: "restart_alt",        quick: false },
            PowerActionSpec { id: PowerActionId::Poweroff, title: "Death",              symbol: "XIII",  gloss: "the end of things · shut down",  icon: "power_settings_new", quick: false },
        ],
        logout_rite:   PowerRiteMessage { symbol: "IX",   title: "The Hermit goes", subtitle: "taking his lamp with him · logging out" },
        reboot_rite:   PowerRiteMessage { symbol: "X",    title: "The wheel turns", subtitle: "what ends begins again · restarting" },
        poweroff_rite: PowerRiteMessage { symbol: "XIII", title: "Death",           subtitle: "the candle is put out · shutting down" },
    },
];

pub fn power_scene(theme: ThemeId) -> &'static PowerSceneSpec {
    &POWER_SCENES[theme as usize]
}

// ── Theme Font Manifest (`install.sh` lines 51-96) ───────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontManifestEntry {
    pub family: &'static str,
    pub filename: &'static str,
    pub repo_path: &'static str,
    pub url: &'static str,
}

macro_rules! gf {
    ($family:expr, $file:expr, $path:expr, $url_path:expr) => {
        FontManifestEntry {
            family: $family,
            filename: $file,
            repo_path: $path,
            url: concat!("https://raw.githubusercontent.com/google/fonts/main/", $url_path),
        }
    };
}

pub const SYMBOLS_FONT: FontManifestEntry = FontManifestEntry {
    family: "Material Symbols Rounded",
    filename: "MaterialSymbolsRounded.ttf",
    repo_path: "variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf",
    url: "https://raw.githubusercontent.com/google/material-design-icons/master/variablefont/MaterialSymbolsRounded%5BFILL,GRAD,opsz,wght%5D.ttf",
};

/// Complete Google Fonts manifest required across all 17 themes & customizer book bindings.
pub const THEME_FONT_MANIFEST: &[FontManifestEntry] = &[
    gf!("Limelight", "Limelight-Regular.ttf", "ofl/limelight/Limelight-Regular.ttf", "ofl/limelight/Limelight-Regular.ttf"),
    gf!("Poiret One", "PoiretOne-Regular.ttf", "ofl/poiretone/PoiretOne-Regular.ttf", "ofl/poiretone/PoiretOne-Regular.ttf"),
    gf!("Josefin Sans", "JosefinSans[wght].ttf", "ofl/josefinsans/JosefinSans[wght].ttf", "ofl/josefinsans/JosefinSans%5Bwght%5D.ttf"),
    gf!("Josefin Sans", "JosefinSans-Italic[wght].ttf", "ofl/josefinsans/JosefinSans-Italic[wght].ttf", "ofl/josefinsans/JosefinSans-Italic%5Bwght%5D.ttf"),
    gf!("UnifrakturMaguntia", "UnifrakturMaguntia-Book.ttf", "ofl/unifrakturmaguntia/UnifrakturMaguntia-Book.ttf", "ofl/unifrakturmaguntia/UnifrakturMaguntia-Book.ttf"),
    gf!("Grenze Gotisch", "GrenzeGotisch[wght].ttf", "ofl/grenzegotisch/GrenzeGotisch[wght].ttf", "ofl/grenzegotisch/GrenzeGotisch%5Bwght%5D.ttf"),
    gf!("Cinzel", "Cinzel[wght].ttf", "ofl/cinzel/Cinzel[wght].ttf", "ofl/cinzel/Cinzel%5Bwght%5D.ttf"),
    gf!("Alegreya", "Alegreya[wght].ttf", "ofl/alegreya/Alegreya[wght].ttf", "ofl/alegreya/Alegreya%5Bwght%5D.ttf"),
    gf!("Alegreya", "Alegreya-Italic[wght].ttf", "ofl/alegreya/Alegreya-Italic[wght].ttf", "ofl/alegreya/Alegreya-Italic%5Bwght%5D.ttf"),
    gf!("Playfair Display", "PlayfairDisplay[wght].ttf", "ofl/playfairdisplay/PlayfairDisplay[wght].ttf", "ofl/playfairdisplay/PlayfairDisplay%5Bwght%5D.ttf"),
    gf!("Playfair Display", "PlayfairDisplay-Italic[wght].ttf", "ofl/playfairdisplay/PlayfairDisplay-Italic[wght].ttf", "ofl/playfairdisplay/PlayfairDisplay-Italic%5Bwght%5D.ttf"),
    gf!("Old Standard TT", "OldStandard-Regular.ttf", "ofl/oldstandardtt/OldStandard-Regular.ttf", "ofl/oldstandardtt/OldStandard-Regular.ttf"),
    gf!("Old Standard TT", "OldStandard-Bold.ttf", "ofl/oldstandardtt/OldStandard-Bold.ttf", "ofl/oldstandardtt/OldStandard-Bold.ttf"),
    gf!("Old Standard TT", "OldStandard-Italic.ttf", "ofl/oldstandardtt/OldStandard-Italic.ttf", "ofl/oldstandardtt/OldStandard-Italic.ttf"),
    gf!("Anton", "Anton-Regular.ttf", "ofl/anton/Anton-Regular.ttf", "ofl/anton/Anton-Regular.ttf"),
    gf!("Stardos Stencil", "StardosStencil-Regular.ttf", "ofl/stardosstencil/StardosStencil-Regular.ttf", "ofl/stardosstencil/StardosStencil-Regular.ttf"),
    gf!("Stardos Stencil", "StardosStencil-Bold.ttf", "ofl/stardosstencil/StardosStencil-Bold.ttf", "ofl/stardosstencil/StardosStencil-Bold.ttf"),
    gf!("Big Shoulders Stencil", "BigShouldersStencil[opsz,wght].ttf", "ofl/bigshouldersstencil/BigShouldersStencil[opsz,wght].ttf", "ofl/bigshouldersstencil/BigShouldersStencil%5Bopsz,wght%5D.ttf"),
    gf!("Barlow Condensed", "BarlowCondensed-Regular.ttf", "ofl/barlowcondensed/BarlowCondensed-Regular.ttf", "ofl/barlowcondensed/BarlowCondensed-Regular.ttf"),
    gf!("Barlow Condensed", "BarlowCondensed-Medium.ttf", "ofl/barlowcondensed/BarlowCondensed-Medium.ttf", "ofl/barlowcondensed/BarlowCondensed-Medium.ttf"),
    gf!("Barlow Condensed", "BarlowCondensed-SemiBold.ttf", "ofl/barlowcondensed/BarlowCondensed-SemiBold.ttf", "ofl/barlowcondensed/BarlowCondensed-SemiBold.ttf"),
    gf!("Barlow Condensed", "BarlowCondensed-Bold.ttf", "ofl/barlowcondensed/BarlowCondensed-Bold.ttf", "ofl/barlowcondensed/BarlowCondensed-Bold.ttf"),
    gf!("Barlow Semi Condensed", "BarlowSemiCondensed-Regular.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Regular.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Regular.ttf"),
    gf!("Barlow Semi Condensed", "BarlowSemiCondensed-Medium.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Medium.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Medium.ttf"),
    gf!("Barlow Semi Condensed", "BarlowSemiCondensed-SemiBold.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-SemiBold.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-SemiBold.ttf"),
    gf!("Barlow Semi Condensed", "BarlowSemiCondensed-Bold.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Bold.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Bold.ttf"),
    gf!("Barlow Semi Condensed", "BarlowSemiCondensed-Italic.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Italic.ttf", "ofl/barlowsemicondensed/BarlowSemiCondensed-Italic.ttf"),
    gf!("Special Elite", "SpecialElite-Regular.ttf", "apache/specialelite/SpecialElite-Regular.ttf", "apache/specialelite/SpecialElite-Regular.ttf"),
    gf!("IM FELL English", "IMFeENrm28P.ttf", "ofl/imfellenglish/IMFeENrm28P.ttf", "ofl/imfellenglish/IMFeENrm28P.ttf"),
    gf!("IM FELL English", "IMFeENit28P.ttf", "ofl/imfellenglish/IMFeENit28P.ttf", "ofl/imfellenglish/IMFeENit28P.ttf"),
    gf!("IM FELL English SC", "IMFeENsc28P.ttf", "ofl/imfellenglishsc/IMFeENsc28P.ttf", "ofl/imfellenglishsc/IMFeENsc28P.ttf"),
    gf!("EB Garamond", "EBGaramond[wght].ttf", "ofl/ebgaramond/EBGaramond[wght].ttf", "ofl/ebgaramond/EBGaramond%5Bwght%5D.ttf"),
    gf!("EB Garamond", "EBGaramond-Italic[wght].ttf", "ofl/ebgaramond/EBGaramond-Italic[wght].ttf", "ofl/ebgaramond/EBGaramond-Italic%5Bwght%5D.ttf"),
    gf!("Marcellus SC", "MarcellusSC-Regular.ttf", "ofl/marcellussc/MarcellusSC-Regular.ttf", "ofl/marcellussc/MarcellusSC-Regular.ttf"),
    gf!("Michroma", "Michroma-Regular.ttf", "ofl/michroma/Michroma-Regular.ttf", "ofl/michroma/Michroma-Regular.ttf"),
    gf!("B612", "B612-Regular.ttf", "ofl/b612/B612-Regular.ttf", "ofl/b612/B612-Regular.ttf"),
    gf!("B612", "B612-Bold.ttf", "ofl/b612/B612-Bold.ttf", "ofl/b612/B612-Bold.ttf"),
    gf!("B612", "B612-Italic.ttf", "ofl/b612/B612-Italic.ttf", "ofl/b612/B612-Italic.ttf"),
    gf!("B612 Mono", "B612Mono-Regular.ttf", "ofl/b612mono/B612Mono-Regular.ttf", "ofl/b612mono/B612Mono-Regular.ttf"),
    gf!("B612 Mono", "B612Mono-Bold.ttf", "ofl/b612mono/B612Mono-Bold.ttf", "ofl/b612mono/B612Mono-Bold.ttf"),
    gf!("Eczar", "Eczar[wght].ttf", "ofl/eczar/Eczar[wght].ttf", "ofl/eczar/Eczar%5Bwght%5D.ttf"),
    gf!("Tiro Devanagari Sanskrit", "TiroDevanagariSanskrit-Regular.ttf", "ofl/tirodevanagarisanskrit/TiroDevanagariSanskrit-Regular.ttf", "ofl/tirodevanagarisanskrit/TiroDevanagariSanskrit-Regular.ttf"),
    gf!("Tiro Devanagari Sanskrit", "TiroDevanagariSanskrit-Italic.ttf", "ofl/tirodevanagarisanskrit/TiroDevanagariSanskrit-Italic.ttf", "ofl/tirodevanagarisanskrit/TiroDevanagariSanskrit-Italic.ttf"),
    gf!("Germania One", "GermaniaOne-Regular.ttf", "ofl/germaniaone/GermaniaOne-Regular.ttf", "ofl/germaniaone/GermaniaOne-Regular.ttf"),
    gf!("Texturina", "Texturina[opsz,wght].ttf", "ofl/texturina/Texturina[opsz,wght].ttf", "ofl/texturina/Texturina%5Bopsz,wght%5D.ttf"),
    gf!("Texturina", "Texturina-Italic[opsz,wght].ttf", "ofl/texturina/Texturina-Italic[opsz,wght].ttf", "ofl/texturina/Texturina-Italic%5Bopsz,wght%5D.ttf"),
    gf!("Ma Shan Zheng", "MaShanZheng-Regular.ttf", "ofl/mashanzheng/MaShanZheng-Regular.ttf", "ofl/mashanzheng/MaShanZheng-Regular.ttf"),
    gf!("Yuji Syuku", "YujiSyuku-Regular.ttf", "ofl/yujisyuku/YujiSyuku-Regular.ttf", "ofl/yujisyuku/YujiSyuku-Regular.ttf"),
    gf!("Zen Old Mincho", "ZenOldMincho-Regular.ttf", "ofl/zenoldmincho/ZenOldMincho-Regular.ttf", "ofl/zenoldmincho/ZenOldMincho-Regular.ttf"),
    gf!("Zen Old Mincho", "ZenOldMincho-Bold.ttf", "ofl/zenoldmincho/ZenOldMincho-Bold.ttf", "ofl/zenoldmincho/ZenOldMincho-Bold.ttf"),
    gf!("Zen Antique", "ZenAntique-Regular.ttf", "ofl/zenantique/ZenAntique-Regular.ttf", "ofl/zenantique/ZenAntique-Regular.ttf"),
    gf!("Yuji Boku", "YujiBoku-Regular.ttf", "ofl/yujiboku/YujiBoku-Regular.ttf", "ofl/yujiboku/YujiBoku-Regular.ttf"),
    gf!("Pirata One", "PirataOne-Regular.ttf", "ofl/pirataone/PirataOne-Regular.ttf", "ofl/pirataone/PirataOne-Regular.ttf"),
    gf!("Metamorphous", "Metamorphous-Regular.ttf", "ofl/metamorphous/Metamorphous-Regular.ttf", "ofl/metamorphous/Metamorphous-Regular.ttf"),
    gf!("Spectral", "Spectral-Light.ttf", "ofl/spectral/Spectral-Light.ttf", "ofl/spectral/Spectral-Light.ttf"),
    gf!("Spectral", "Spectral-Regular.ttf", "ofl/spectral/Spectral-Regular.ttf", "ofl/spectral/Spectral-Regular.ttf"),
    gf!("Spectral", "Spectral-Italic.ttf", "ofl/spectral/Spectral-Italic.ttf", "ofl/spectral/Spectral-Italic.ttf"),
    gf!("Spectral", "Spectral-Medium.ttf", "ofl/spectral/Spectral-Medium.ttf", "ofl/spectral/Spectral-Medium.ttf"),
    gf!("Spectral", "Spectral-SemiBold.ttf", "ofl/spectral/Spectral-SemiBold.ttf", "ofl/spectral/Spectral-SemiBold.ttf"),
    gf!("Spectral", "Spectral-Bold.ttf", "ofl/spectral/Spectral-Bold.ttf", "ofl/spectral/Spectral-Bold.ttf"),
    gf!("Spectral SC", "SpectralSC-Regular.ttf", "ofl/spectralsc/SpectralSC-Regular.ttf", "ofl/spectralsc/SpectralSC-Regular.ttf"),
    gf!("Spectral SC", "SpectralSC-Medium.ttf", "ofl/spectralsc/SpectralSC-Medium.ttf", "ofl/spectralsc/SpectralSC-Medium.ttf"),
    gf!("Spectral SC", "SpectralSC-SemiBold.ttf", "ofl/spectralsc/SpectralSC-SemiBold.ttf", "ofl/spectralsc/SpectralSC-SemiBold.ttf"),
    gf!("Orbitron", "Orbitron[wght].ttf", "ofl/orbitron/Orbitron[wght].ttf", "ofl/orbitron/Orbitron%5Bwght%5D.ttf"),
    gf!("Rubik", "Rubik[wght].ttf", "ofl/rubik/Rubik[wght].ttf", "ofl/rubik/Rubik%5Bwght%5D.ttf"),
    gf!("Rubik", "Rubik-Italic[wght].ttf", "ofl/rubik/Rubik-Italic[wght].ttf", "ofl/rubik/Rubik-Italic%5Bwght%5D.ttf"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_themes_and_picker() {
        assert_eq!(LOCK_THEMES.len(), 17);
        for spec in LOCK_THEMES {
            assert_eq!(lock_theme(spec.id).id, spec.id);
            assert_eq!(lock_theme_for(spec.desktop_theme).id, spec.id);
            assert!(spec.intro_ms > 0 && spec.outro_ms > 0);
        }
        assert_eq!(lock_theme_for(ThemeId::Plain).id, "arcade");

        let active = vec!["arcade".into(), "sekiro".into()];
        assert_eq!(pick_lock_theme(&active, false, "arcade", 0), "arcade");
        assert_eq!(pick_lock_theme(&active, true, "arcade", 0), "sekiro");
        assert_eq!(pick_lock_theme(&[], true, "", 0), "arcade");
    }

    #[test]
    fn power_scenes_and_font_manifest() {
        assert_eq!(POWER_SCENES.len(), 18);
        for id in ThemeId::ALL {
            let scene = power_scene(id);
            assert_eq!(scene.theme, id);
            assert!(scene.intro_ms > 0 && scene.rite_ms > 0);
            for (i, act_id) in PowerActionId::ALL.iter().enumerate() {
                assert_eq!(scene.actions[i].id, *act_id);
                assert!(!scene.actions[i].title.is_empty());
                assert!(!scene.actions[i].icon.is_empty());
            }
        }

        let (_, title, sub) = PowerSceneSpec::format_rite(
            power_scene(ThemeId::Hud).poweroff_rite,
            "smith",
            "win10",
        );
        assert_eq!(title, "GAME OVER");
        assert_eq!(sub, "THANKS FOR PLAYING, SMITH");

        assert_eq!(THEME_FONT_MANIFEST.len(), 66);
        for f in THEME_FONT_MANIFEST {
            assert!(f.url.starts_with("https://"));
            assert!(!f.url.contains('[') && !f.url.contains(']'));
        }
    }
}
