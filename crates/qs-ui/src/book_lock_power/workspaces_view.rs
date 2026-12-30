// SPDX-License-Identifier: GPL-3.0-or-later
//! Workspace switcher & keyboard overlays:
//! - `PanoramaView`: concave cylindrical 3D workspace carousel (`panorama.hlsl` + `PanoramaProjection`)
//! - `ExposeView`: responsive multi-workspace window overview grid (`state.windows`)
//! - `WindowSwitcherView`: compact Alt+Tab HUD row with cyclic Tab/Arrow & Alt-release activation
//! - `KeybindsPanel`: interactive Tenkeyless ANSI keyboard (`KeycapDef`) + searchable `KeybindEntry` cheatsheet

use super::{d2d_fill_rect, d2d_stroke_rect, ShaderSurfacePool};
use crate::kit::{
    draw_button, draw_tab_bar, draw_text_field, theme_chrome, AxisClipGuard, ScrollState,
    TextInputState, UiCtx,
};
use crate::shell_state::{PanelId, ShellAction, ShellState};
use qs_core::anim::{ease_out_cubic, hermite, hermite_slope, PanoramaProjection};
use qs_core::color::Rgba;
use qs_render::{draw_chrome_frame, FontWeight, Point, Rect, TextAlign, TextWrap};
use qs_sys::compositor::WindowInfo;
use qs_sys::media::MediaController;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;

// ── Panorama Shader Uniforms (must match assets/shaders/panorama.hlsl cbuffer) ─

#[repr(C)]
#[derive(Clone, Copy)]
struct PanoramaUniforms {
    accent: [f32; 4],
    bg_rect: [f32; 4],
    resolution: [f32; 2],
    scroll: f32,
    kappa: f32,
    dist: f32,
    zoom: f32,
    card_w: f32,
    card_h: f32,
    pitch: f32,
    count: f32,
    radius: f32,
    depth_fade: f32,
    blank_mask: f32,
    lit: f32,
    glow: f32,
    veil: f32,
    opacity: f32,
    _pad0: [f32; 3],
}

// ── Keycap & Keybind Definitions ──────────────────────────────────────────────

pub const BOARD_WIDTH_UNITS: f32 = 18.25;
pub const EXTRAS_Y_UNITS: f32 = 6.6;
pub const EXTRAS_HEIGHT_UNITS: f32 = 0.82;
pub const BOARD_HEIGHT_UNITS: f32 = EXTRAS_Y_UNITS + EXTRAS_HEIGHT_UNITS;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeycapDef {
    pub name: &'static str,
    pub legend: &'static str,
    pub icon: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub mod_name: &'static str,
    pub is_extra: bool,
    pub group: &'static str,
    pub vk: u16,
}

const fn key(name: &'static str, legend: &'static str, x: f32, y: f32, w: f32, vk: u16) -> KeycapDef {
    KeycapDef {
        name,
        legend,
        icon: "",
        x,
        y,
        w,
        h: 1.0,
        mod_name: "",
        is_extra: false,
        group: "board",
        vk,
    }
}

const fn mod_key(
    name: &'static str,
    legend: &'static str,
    x: f32,
    y: f32,
    w: f32,
    mod_name: &'static str,
    vk: u16,
) -> KeycapDef {
    KeycapDef {
        name,
        legend,
        icon: "",
        x,
        y,
        w,
        h: 1.0,
        mod_name,
        is_extra: false,
        group: "board",
        vk,
    }
}

const fn extra_key(
    name: &'static str,
    legend: &'static str,
    icon: &'static str,
    x: f32,
    w: f32,
    group: &'static str,
    vk: u16,
) -> KeycapDef {
    KeycapDef {
        name,
        legend,
        icon,
        x,
        y: EXTRAS_Y_UNITS,
        w,
        h: EXTRAS_HEIGHT_UNITS,
        mod_name: "",
        is_extra: true,
        group,
        vk,
    }
}

/// Tenkeyless ANSI keyboard geometry plus media & mouse extra row (matching KeyData.qml).
pub const KEYCAP_DEFS: &[KeycapDef] = &[
    // Row 0: Function & System
    key("Escape", "Esc", 0.0, 0.0, 1.0, 0x1B),
    key("F1", "F1", 2.0, 0.0, 1.0, 0x70),
    key("F2", "F2", 3.0, 0.0, 1.0, 0x71),
    key("F3", "F3", 4.0, 0.0, 1.0, 0x72),
    key("F4", "F4", 5.0, 0.0, 1.0, 0x73),
    key("F5", "F5", 6.5, 0.0, 1.0, 0x74),
    key("F6", "F6", 7.5, 0.0, 1.0, 0x75),
    key("F7", "F7", 8.5, 0.0, 1.0, 0x76),
    key("F8", "F8", 9.5, 0.0, 1.0, 0x77),
    key("F9", "F9", 11.0, 0.0, 1.0, 0x78),
    key("F10", "F10", 12.0, 0.0, 1.0, 0x79),
    key("F11", "F11", 13.0, 0.0, 1.0, 0x7A),
    key("F12", "F12", 14.0, 0.0, 1.0, 0x7B),
    key("Print", "PrtSc", 15.25, 0.0, 1.0, 0x2C),
    key("Scroll_Lock", "ScrLk", 16.25, 0.0, 1.0, 0x91),
    key("Pause", "Pause", 17.25, 0.0, 1.0, 0x13),
    // Row 1: Number row + Navigation top
    key("grave", "`", 0.0, 1.25, 1.0, 0xC0),
    key("1", "1", 1.0, 1.25, 1.0, b'1' as u16),
    key("2", "2", 2.0, 1.25, 1.0, b'2' as u16),
    key("3", "3", 3.0, 1.25, 1.0, b'3' as u16),
    key("4", "4", 4.0, 1.25, 1.0, b'4' as u16),
    key("5", "5", 5.0, 1.25, 1.0, b'5' as u16),
    key("6", "6", 6.0, 1.25, 1.0, b'6' as u16),
    key("7", "7", 7.0, 1.25, 1.0, b'7' as u16),
    key("8", "8", 8.0, 1.25, 1.0, b'8' as u16),
    key("9", "9", 9.0, 1.25, 1.0, b'9' as u16),
    key("0", "0", 10.0, 1.25, 1.0, b'0' as u16),
    key("minus", "-", 11.0, 1.25, 1.0, 0xBD),
    key("equal", "=", 12.0, 1.25, 1.0, 0xBB),
    key("BackSpace", "Backspace", 13.0, 1.25, 2.0, 0x08),
    key("Insert", "Ins", 15.25, 1.25, 1.0, 0x2D),
    key("Home", "Home", 16.25, 1.25, 1.0, 0x24),
    key("Prior", "PgUp", 17.25, 1.25, 1.0, 0x21),
    // Row 2: QWERTY + Navigation bottom
    key("Tab", "Tab", 0.0, 2.25, 1.5, 0x09),
    key("Q", "Q", 1.5, 2.25, 1.0, b'Q' as u16),
    key("W", "W", 2.5, 2.25, 1.0, b'W' as u16),
    key("E", "E", 3.5, 2.25, 1.0, b'E' as u16),
    key("R", "R", 4.5, 2.25, 1.0, b'R' as u16),
    key("T", "T", 5.5, 2.25, 1.0, b'T' as u16),
    key("Y", "Y", 6.5, 2.25, 1.0, b'Y' as u16),
    key("U", "U", 7.5, 2.25, 1.0, b'U' as u16),
    key("I", "I", 8.5, 2.25, 1.0, b'I' as u16),
    key("O", "O", 9.5, 2.25, 1.0, b'O' as u16),
    key("P", "P", 10.5, 2.25, 1.0, b'P' as u16),
    key("bracketleft", "[", 11.5, 2.25, 1.0, 0xDB),
    key("bracketright", "]", 12.5, 2.25, 1.0, 0xDD),
    key("backslash", "\\", 13.5, 2.25, 1.5, 0xDC),
    key("Delete", "Del", 15.25, 2.25, 1.0, 0x2E),
    key("End", "End", 16.25, 2.25, 1.0, 0x23),
    key("Next", "PgDn", 17.25, 2.25, 1.0, 0x22),
    // Row 3: Home row
    key("Caps_Lock", "Caps", 0.0, 3.25, 1.75, 0x14),
    key("A", "A", 1.75, 3.25, 1.0, b'A' as u16),
    key("S", "S", 2.75, 3.25, 1.0, b'S' as u16),
    key("D", "D", 3.75, 3.25, 1.0, b'D' as u16),
    key("F", "F", 4.75, 3.25, 1.0, b'F' as u16),
    key("G", "G", 5.75, 3.25, 1.0, b'G' as u16),
    key("H", "H", 6.75, 3.25, 1.0, b'H' as u16),
    key("J", "J", 7.75, 3.25, 1.0, b'J' as u16),
    key("K", "K", 8.75, 3.25, 1.0, b'K' as u16),
    key("L", "L", 9.75, 3.25, 1.0, b'L' as u16),
    key("semicolon", ";", 10.75, 3.25, 1.0, 0xBA),
    key("apostrophe", "'", 11.75, 3.25, 1.0, 0xDE),
    key("Return", "Enter", 12.75, 3.25, 2.25, 0x0D),
    // Row 4: Shift row + Up arrow
    mod_key("Shift_L", "Shift", 0.0, 4.25, 2.25, "SHIFT", 0xA0),
    key("Z", "Z", 2.25, 4.25, 1.0, b'Z' as u16),
    key("X", "X", 3.25, 4.25, 1.0, b'X' as u16),
    key("C", "C", 4.25, 4.25, 1.0, b'C' as u16),
    key("V", "V", 5.25, 4.25, 1.0, b'V' as u16),
    key("B", "B", 6.25, 4.25, 1.0, b'B' as u16),
    key("N", "N", 7.25, 4.25, 1.0, b'N' as u16),
    key("M", "M", 8.25, 4.25, 1.0, b'M' as u16),
    key("comma", ",", 9.25, 4.25, 1.0, 0xBC),
    key("period", ".", 10.25, 4.25, 1.0, 0xBE),
    key("slash", "/", 11.25, 4.25, 1.0, 0xBF),
    mod_key("Shift_R", "Shift", 12.25, 4.25, 2.75, "SHIFT", 0xA1),
    key("up", "↑", 16.25, 4.25, 1.0, 0x26),
    // Row 5: Bottom modifiers + Space + Arrow cluster
    mod_key("Control_L", "Ctrl", 0.0, 5.25, 1.25, "CTRL", 0xA2),
    mod_key("Super_L", "Super", 1.25, 5.25, 1.25, "SUPER", 0x5B),
    mod_key("Alt_L", "Alt", 2.5, 5.25, 1.25, "ALT", 0xA4),
    key("space", "Space", 3.75, 5.25, 6.25, 0x20),
    mod_key("Alt_R", "Alt", 10.0, 5.25, 1.25, "ALT", 0xA5),
    mod_key("Super_R", "Super", 11.25, 5.25, 1.25, "SUPER", 0x5C),
    key("Menu", "Menu", 12.5, 5.25, 1.25, 0x5D),
    mod_key("Control_R", "Ctrl", 13.75, 5.25, 1.25, "CTRL", 0xA3),
    key("left", "←", 15.25, 5.25, 1.0, 0x25),
    key("down", "↓", 16.25, 5.25, 1.0, 0x28),
    key("right", "→", 17.25, 5.25, 1.0, 0x27),
    // Extras row: Media keys (left) & Mouse buttons (right)
    extra_key("XF86AudioMute", "Mute", "volume_off", 0.0, 1.1, "media", 0xAD),
    extra_key("XF86AudioLowerVolume", "Vol-", "volume_down", 1.1, 1.1, "media", 0xAE),
    extra_key("XF86AudioRaiseVolume", "Vol+", "volume_up", 2.2, 1.1, "media", 0xAF),
    extra_key("XF86AudioMicMute", "Mic", "mic_off", 3.3, 1.1, "media", 0),
    extra_key("XF86MonBrightnessDown", "Bri-", "brightness_low", 4.4, 1.1, "media", 0),
    extra_key("XF86MonBrightnessUp", "Bri+", "brightness_high", 5.5, 1.1, "media", 0),
    extra_key("XF86AudioPrev", "Prev", "skip_previous", 6.6, 1.1, "media", 0xB1),
    extra_key("XF86AudioPlay", "Play", "play_arrow", 7.7, 1.1, "media", 0xB3),
    extra_key("XF86AudioPause", "Pause", "pause", 8.8, 1.1, "media", 0),
    extra_key("XF86AudioNext", "Next", "skip_next", 9.9, 1.1, "media", 0xB0),
    extra_key("mouse:272", "L", "", 12.75, 1.1, "mouse", 0),
    extra_key("mouse:274", "M", "", 13.85, 1.1, "mouse", 0),
    extra_key("mouse:273", "R", "", 14.95, 1.1, "mouse", 0),
    extra_key("mouse_up", "Scr↑", "keyboard_arrow_up", 16.05, 1.1, "mouse", 0),
    extra_key("mouse_down", "Scr↓", "keyboard_arrow_down", 17.15, 1.1, "mouse", 0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindTrigger {
    Panel(PanelId),
    Workspace(usize),
    ToggleRecord,
    ScreenshotFull,
    ScreenshotRegion,
    ToggleNightLight,
    ToggleMute,
    VolumeStep(i32),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindEntry {
    pub id: &'static str,
    pub category: &'static str,
    pub mods: &'static [&'static str],
    pub key: &'static str,
    pub combo_label: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub trigger: KeybindTrigger,
}

impl KeybindEntry {
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.title.to_ascii_lowercase().contains(&q)
            || self.description.to_ascii_lowercase().contains(&q)
            || self.category.to_ascii_lowercase().contains(&q)
            || self.combo_label.to_ascii_lowercase().contains(&q)
            || self.key.to_ascii_lowercase().contains(&q)
    }

    pub fn matches_layer(&self, active_layer: &str) -> bool {
        match active_layer {
            "" | "ALL" => true,
            "NONE" => self.mods.is_empty(),
            m => self.mods.iter().any(|item| item.eq_ignore_ascii_case(m)),
        }
    }

    pub fn emit_action(&self, state: &mut ShellState) {
        match self.trigger {
            KeybindTrigger::Panel(panel) => state.actions.push(ShellAction::OpenPanel(panel)),
            KeybindTrigger::Workspace(ws) => state.actions.push(ShellAction::GoToWorkspace(ws)),
            KeybindTrigger::ToggleRecord => state.actions.push(ShellAction::ToggleRecord),
            KeybindTrigger::ScreenshotFull => state.actions.push(ShellAction::TakeScreenshotFull),
            KeybindTrigger::ScreenshotRegion => {
                state.actions.push(ShellAction::TakeScreenshotRegion);
            }
            KeybindTrigger::ToggleNightLight => state.actions.push(ShellAction::ToggleNightLight),
            KeybindTrigger::ToggleMute => state.actions.push(ShellAction::ToggleMute),
            KeybindTrigger::VolumeStep(delta) => {
                let next = (state.audio.volume + delta as f32 / 100.0).clamp(0.0, 1.0);
                state.actions.push(ShellAction::SetVolume(next));
            }
            KeybindTrigger::MediaPrev => {
                let _ = MediaController::previous();
            }
            KeybindTrigger::MediaPlayPause => {
                let _ = MediaController::toggle_play_pause();
            }
            KeybindTrigger::MediaNext => {
                let _ = MediaController::next();
            }
            KeybindTrigger::None => {}
        }
    }
}

pub const KEYBIND_ENTRIES: &[KeybindEntry] = &[
    KeybindEntry {
        id: "launcher-r",
        category: "Shell",
        mods: &["SUPER"],
        key: "R",
        combo_label: "Super + R",
        title: "Open App Launcher",
        description: "Launch apps, run commands, calculator & web search",
        trigger: KeybindTrigger::Panel(PanelId::Launcher),
    },
    KeybindEntry {
        id: "launcher-space",
        category: "Shell",
        mods: &["SUPER"],
        key: "space",
        combo_label: "Super + Space",
        title: "Spotlight Search",
        description: "Toggle the quick launcher and fuzzy command palette",
        trigger: KeybindTrigger::Panel(PanelId::Launcher),
    },
    KeybindEntry {
        id: "control-center",
        category: "Shell",
        mods: &["SUPER"],
        key: "I",
        combo_label: "Super + I",
        title: "Control Center",
        description: "Quick toggles for audio, display, Wi-Fi, Bluetooth & power profile",
        trigger: KeybindTrigger::Panel(PanelId::ControlCenter),
    },
    KeybindEntry {
        id: "system-panel",
        category: "Shell",
        mods: &["SUPER"],
        key: "B",
        combo_label: "Super + B",
        title: "System Monitor & Bar",
        description: "Open live CPU/GPU/memory gauges and throughput graphs",
        trigger: KeybindTrigger::Panel(PanelId::System),
    },
    KeybindEntry {
        id: "calendar-notif",
        category: "Shell",
        mods: &["SUPER"],
        key: "N",
        combo_label: "Super + N",
        title: "Calendar & Notifications",
        description: "View monthly agenda, calendar notes & notification history",
        trigger: KeybindTrigger::Panel(PanelId::Calendar),
    },
    KeybindEntry {
        id: "wallpaper-picker",
        category: "Customization",
        mods: &["SUPER"],
        key: "W",
        combo_label: "Super + W",
        title: "Wallpaper Gallery",
        description: "Browse local & Wallhaven wallpapers and sync dynamic palette",
        trigger: KeybindTrigger::Panel(PanelId::Wallpaper),
    },
    KeybindEntry {
        id: "themes-desktop",
        category: "Customization",
        mods: &["SUPER"],
        key: "T",
        combo_label: "Super + T",
        title: "Desktop Themes",
        description: "Switch between the 17 themed shell & lockscreen worlds",
        trigger: KeybindTrigger::Panel(PanelId::ThemesDesktop),
    },
    KeybindEntry {
        id: "panorama-carousel",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "P",
        combo_label: "Super + P",
        title: "Panorama Carousel",
        description: "Open 3D curved cylindrical workspace panorama & live window strip",
        trigger: KeybindTrigger::Panel(PanelId::Panorama),
    },
    KeybindEntry {
        id: "customizer-book",
        category: "Customization",
        mods: &["SUPER"],
        key: "grave",
        combo_label: "Super + `",
        title: "Customizer Book",
        description: "Open tactile page-turn shell customizer for bar, edge, disc & lock",
        trigger: KeybindTrigger::Panel(PanelId::Customizer),
    },
    KeybindEntry {
        id: "keybinds-help",
        category: "Shell",
        mods: &["SUPER"],
        key: "slash",
        combo_label: "Super + /",
        title: "Keybinds Cheatsheet",
        description: "Interactive visual keyboard & shortcut reference",
        trigger: KeybindTrigger::Panel(PanelId::Keybinds),
    },
    KeybindEntry {
        id: "clipboard-history",
        category: "Shell",
        mods: &["SUPER"],
        key: "V",
        combo_label: "Super + V",
        title: "Clipboard History",
        description: "Inspect recent text & image clipboard entries",
        trigger: KeybindTrigger::Panel(PanelId::Clipboard),
    },
    KeybindEntry {
        id: "lockscreen",
        category: "Power",
        mods: &["SUPER"],
        key: "L",
        combo_label: "Super + L",
        title: "Lock Screen",
        description: "Engage themed GPU shader lock screen & XP streak tracker",
        trigger: KeybindTrigger::Panel(PanelId::LockScreen),
    },
    KeybindEntry {
        id: "power-menu",
        category: "Power",
        mods: &["SUPER"],
        key: "X",
        combo_label: "Super + X",
        title: "Power Menu",
        description: "Themed lock, sleep, hibernate, restart & shutdown dial",
        trigger: KeybindTrigger::Panel(PanelId::PowerMenu),
    },
    KeybindEntry {
        id: "pet-hub",
        category: "Companions",
        mods: &["ALT", "SHIFT"],
        key: "C",
        combo_label: "Alt + Shift + C",
        title: "Desktop Pet Hub",
        description: "Open companion pet customization, mood & AI talk bubble",
        trigger: KeybindTrigger::Panel(PanelId::PetHub),
    },
    KeybindEntry {
        id: "quick-notes",
        category: "Shell",
        mods: &["ALT", "SHIFT"],
        key: "N",
        combo_label: "Alt + Shift + N",
        title: "Quick Notes & Scratchpad",
        description: "Open pinned markdown notes & persistent scratchpad",
        trigger: KeybindTrigger::Panel(PanelId::Notes),
    },
    KeybindEntry {
        id: "expose-grid",
        category: "Workspaces",
        mods: &["ALT"],
        key: "H",
        combo_label: "Alt + H",
        title: "Expose Window Grid",
        description: "Spread all open windows across a searchable multi-workspace grid",
        trigger: KeybindTrigger::Panel(PanelId::Expose),
    },
    KeybindEntry {
        id: "night-light",
        category: "Capture & Display",
        mods: &["ALT", "SHIFT"],
        key: "H",
        combo_label: "Alt + Shift + H",
        title: "Toggle Night Light",
        description: "Warm display color temperature using Windows gamma ramp",
        trigger: KeybindTrigger::ToggleNightLight,
    },
    KeybindEntry {
        id: "widgets-theme",
        category: "Customization",
        mods: &["ALT", "SHIFT"],
        key: "W",
        combo_label: "Alt + Shift + W",
        title: "Widget Styles Gallery",
        description: "Switch desktop bar & HUD frame trim geometry",
        trigger: KeybindTrigger::Panel(PanelId::ThemesWidgets),
    },
    KeybindEntry {
        id: "window-switcher",
        category: "Windows",
        mods: &["ALT"],
        key: "Tab",
        combo_label: "Alt + Tab",
        title: "Window Switcher HUD",
        description: "Cycle between active windows with keyboard or mouse click",
        trigger: KeybindTrigger::Panel(PanelId::WindowSwitcher),
    },
    KeybindEntry {
        id: "screen-record",
        category: "Capture & Display",
        mods: &["SUPER", "SHIFT"],
        key: "R",
        combo_label: "Super + Shift + R",
        title: "Toggle Screen Recording",
        description: "Start or stop DXGI Desktop Duplication MP4 capture",
        trigger: KeybindTrigger::ToggleRecord,
    },
    KeybindEntry {
        id: "screenshot-full",
        category: "Capture & Display",
        mods: &[],
        key: "Print",
        combo_label: "Print",
        title: "Fullscreen Screenshot",
        description: "Capture display frame and open annotation editor",
        trigger: KeybindTrigger::ScreenshotFull,
    },
    KeybindEntry {
        id: "screenshot-region",
        category: "Capture & Display",
        mods: &["SHIFT"],
        key: "Print",
        combo_label: "Shift + Print",
        title: "Region Screenshot",
        description: "Capture screen crop and open annotation tools",
        trigger: KeybindTrigger::ScreenshotRegion,
    },
    KeybindEntry {
        id: "ws-1",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "1",
        combo_label: "Super + 1",
        title: "Workspace 1",
        description: "Switch directly to Workspace 1",
        trigger: KeybindTrigger::Workspace(0),
    },
    KeybindEntry {
        id: "ws-2",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "2",
        combo_label: "Super + 2",
        title: "Workspace 2",
        description: "Switch directly to Workspace 2",
        trigger: KeybindTrigger::Workspace(1),
    },
    KeybindEntry {
        id: "ws-3",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "3",
        combo_label: "Super + 3",
        title: "Workspace 3",
        description: "Switch directly to Workspace 3",
        trigger: KeybindTrigger::Workspace(2),
    },
    KeybindEntry {
        id: "ws-4",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "4",
        combo_label: "Super + 4",
        title: "Workspace 4",
        description: "Switch directly to Workspace 4",
        trigger: KeybindTrigger::Workspace(3),
    },
    KeybindEntry {
        id: "ws-5",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "5",
        combo_label: "Super + 5",
        title: "Workspace 5",
        description: "Switch directly to Workspace 5",
        trigger: KeybindTrigger::Workspace(4),
    },
    KeybindEntry {
        id: "ws-6",
        category: "Workspaces",
        mods: &["SUPER"],
        key: "6",
        combo_label: "Super + 6",
        title: "Workspace 6",
        description: "Switch directly to Workspace 6",
        trigger: KeybindTrigger::Workspace(5),
    },
    KeybindEntry {
        id: "media-mute",
        category: "Media",
        mods: &[],
        key: "XF86AudioMute",
        combo_label: "Mute",
        title: "Toggle Audio Mute",
        description: "Mute or unmute default WASAPI output endpoint",
        trigger: KeybindTrigger::ToggleMute,
    },
    KeybindEntry {
        id: "media-vol-down",
        category: "Media",
        mods: &[],
        key: "XF86AudioLowerVolume",
        combo_label: "Vol-",
        title: "Volume Down",
        description: "Decrease system output volume by 5%",
        trigger: KeybindTrigger::VolumeStep(-5),
    },
    KeybindEntry {
        id: "media-vol-up",
        category: "Media",
        mods: &[],
        key: "XF86AudioRaiseVolume",
        combo_label: "Vol+",
        title: "Volume Up",
        description: "Increase system output volume by 5%",
        trigger: KeybindTrigger::VolumeStep(5),
    },
    KeybindEntry {
        id: "media-prev",
        category: "Media",
        mods: &[],
        key: "XF86AudioPrev",
        combo_label: "Prev Track",
        title: "Previous Media Track",
        description: "Send Previous Track via Windows GSMTC media controller",
        trigger: KeybindTrigger::MediaPrev,
    },
    KeybindEntry {
        id: "media-play",
        category: "Media",
        mods: &[],
        key: "XF86AudioPlay",
        combo_label: "Play / Pause",
        title: "Play or Pause Media",
        description: "Toggle active GSMTC playback session",
        trigger: KeybindTrigger::MediaPlayPause,
    },
    KeybindEntry {
        id: "media-next",
        category: "Media",
        mods: &[],
        key: "XF86AudioNext",
        combo_label: "Next Track",
        title: "Next Media Track",
        description: "Skip to next track via Windows GSMTC",
        trigger: KeybindTrigger::MediaNext,
    },
];

// ── Shared Workspace-Window Helpers ───────────────────────────────────────────

/// Deterministically associates windows with workspace indices (`0..ws_count`).
/// Non-cloaked windows live on `current_workspace`; cloaked windows are distributed
/// across non-current workspaces so multi-workspace previews show active desktop separation.
pub fn workspace_of_window(idx: usize, w: &WindowInfo, current_ws: usize, ws_count: usize) -> usize {
    let n = ws_count.clamp(1, 10);
    if let Some(real_ws) = w.workspace_index {
        return real_ws.min(n - 1);
    }
    let cur = current_ws.min(n - 1);
    if !w.is_cloaked || n <= 1 {
        cur
    } else {
        let offset = 1 + (idx % (n - 1));
        (cur + offset) % n
    }
}

fn collect_workspace_windows(state: &ShellState, ws_idx: usize, ws_count: usize) -> Vec<WindowInfo> {
    state
        .windows
        .iter()
        .enumerate()
        .filter(|(i, w)| {
            !w.title.trim().is_empty()
                && workspace_of_window(*i, w, state.current_workspace, ws_count) == ws_idx
        })
        .map(|(_, w)| w.clone())
        .collect()
}

fn window_matches(w: &WindowInfo, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    w.title.to_ascii_lowercase().contains(&q) || w.exe_name.to_ascii_lowercase().contains(&q)
}

fn window_color(idx: usize, exe: &str, accent: Rgba, accent2: Rgba) -> Rgba {
    let lower = exe.to_ascii_lowercase();
    if lower.contains("code") || lower.contains("wt") || lower.contains("terminal") {
        accent
    } else if lower.contains("firefox") || lower.contains("chrome") || lower.contains("edge") {
        accent2
    } else {
        let palette = [
            Rgba::from_rgb_u8(98, 160, 234),
            Rgba::from_rgb_u8(134, 198, 146),
            Rgba::from_rgb_u8(232, 168, 96),
            Rgba::from_rgb_u8(192, 132, 224),
            Rgba::from_rgb_u8(224, 118, 142),
        ];
        palette[idx % palette.len()]
    }
}

fn short_exe_label(exe: &str) -> &str {
    let trimmed = exe.trim();
    if trimmed.is_empty() {
        return "App";
    }
    trimmed.strip_suffix(".exe").or_else(|| trimmed.strip_suffix(".EXE")).unwrap_or(trimmed)
}

fn draw_window_preview_art(
    ctx: &mut UiCtx<'_>,
    preview_rect: Rect,
    win: &WindowInfo,
    idx: usize,
) {
    let c_bg = ctx.colors.role("surface_container_low");
    let c_bar = ctx.colors.role("surface_container_highest");
    let tint = window_color(idx, &win.exe_name, ctx.accent, ctx.accent2);

    ctx.draw.fill_rounded_rect(preview_rect, 8.0, 8.0, c_bg);
    // Miniature tinted backdrop & window mockup
    let mock = Rect::new(
        preview_rect.x + preview_rect.w * 0.10,
        preview_rect.y + preview_rect.h * 0.14,
        preview_rect.w * 0.80,
        preview_rect.h * 0.72,
    );
    ctx.draw
        .fill_rounded_rect(mock, 6.0, 6.0, ctx.colors.role("surface_container"));
    ctx.draw
        .stroke_rounded_rect(mock, 6.0, 6.0, tint.with_alpha(0.65), 1.2);
    let titlebar = Rect::new(mock.x, mock.y, mock.w, (mock.h * 0.22).clamp(12.0, 22.0));
    ctx.draw.fill_rounded_rect(titlebar, 6.0, 6.0, c_bar);
    ctx.draw
        .fill_rect(Rect::new(mock.x, titlebar.y, 4.0, mock.h), tint);

    // Content placeholder lines
    let body_y = titlebar.bottom() + 8.0;
    for line in 0..3 {
        let lw = mock.w * (0.68 - line as f32 * 0.15);
        let ly = body_y + line as f32 * 9.0;
        if ly + 4.0 < mock.bottom() - 6.0 {
            ctx.draw.fill_rounded_rect(
                Rect::new(mock.x + 12.0, ly, lw.max(18.0), 4.0),
                2.0,
                2.0,
                ctx.colors.role("on_surface_variant").with_alpha(0.22),
            );
        }
    }

    // Center monogram
    let initial = short_exe_label(&win.exe_name)
        .chars()
        .next()
        .unwrap_or('W')
        .to_ascii_uppercase()
        .to_string();
    let fam = ctx.font_display().to_string();
    let _ = ctx.draw.draw_text(
        ctx.fonts,
        &initial,
        mock,
        &fam,
        ctx.s(20.0),
        FontWeight::Bold,
        false,
        TextAlign::Center,
        TextWrap::NoWrap,
        tint.with_alpha(0.85),
    );
}

// ── PanoramaView ──────────────────────────────────────────────────────────────

pub struct PanoramaView {
    initialized: bool,
    selected_ws: usize,
    scroll_px: f32,
    start_scroll_px: f32,
    target_scroll_px: f32,
    anim_t: f32,
    glow: f32,
    search: TextInputState,
    drag_start_x: f32,
    drag_start_scroll: f32,
    dragged_dist: f32,
}

impl Default for PanoramaView {
    fn default() -> Self {
        Self::new()
    }
}

impl PanoramaView {
    pub fn new() -> Self {
        Self {
            initialized: false,
            selected_ws: 0,
            scroll_px: 0.0,
            start_scroll_px: 0.0,
            target_scroll_px: 0.0,
            anim_t: 1.0,
            glow: 1.0,
            search: TextInputState::with_placeholder("Filter workspace windows (/ to focus)..."),
            drag_start_x: 0.0,
            drag_start_scroll: 0.0,
            dragged_dist: 0.0,
        }
    }

    pub fn is_animating(&self) -> bool {
        (self.scroll_px - self.target_scroll_px).abs() > 0.35 || self.anim_t < 1.0
    }

    pub fn projection_for(
        area: Rect,
        ws_count: usize,
        scroll_px: f32,
        curve: f32,
    ) -> PanoramaProjection {
        let count = ws_count.clamp(1, 10);
        let aspect = (area.w / area.h.max(1.0)).clamp(1.25, 2.2);
        let card_w = (area.w * 0.72).max(260.0);
        let card_h = (card_w / aspect).min(area.h * 0.72).max(160.0);
        let pitch = card_w * 1.10;
        let zoom = if area.w < 960.0 { 0.62 } else { 0.68 };
        PanoramaProjection {
            width: area.w.max(1.0),
            height: area.h.max(1.0),
            dist: 1500.0,
            zoom,
            kappa: (0.00055 * curve.clamp(0.0, 2.5)).max(0.0),
            scroll: scroll_px,
            pitch,
            card_w,
            card_h,
            count,
        }
    }

    fn set_target_ws(&mut self, ws_idx: usize, ws_count: usize, pitch: f32, animate: bool) {
        let n = ws_count.clamp(1, 10);
        self.selected_ws = ws_idx.min(n - 1);
        let target = self.selected_ws as f32 * pitch;
        if !animate {
            self.scroll_px = target;
            self.start_scroll_px = target;
            self.target_scroll_px = target;
            self.anim_t = 1.0;
        } else {
            self.start_scroll_px = self.scroll_px;
            self.target_scroll_px = target;
            self.anim_t = 0.0;
        }
    }

    fn update_animation(&mut self, dt: f32, duration_ms: i32, transitions: bool) {
        if !transitions || duration_ms <= 0 {
            self.scroll_px = self.target_scroll_px;
            self.anim_t = 1.0;
            return;
        }
        if self.anim_t < 1.0 {
            let dur = (duration_ms.clamp(120, 1200) as f32) / 1000.0;
            self.anim_t = (self.anim_t + dt / dur).min(1.0);
            let h = hermite(self.start_scroll_px, 0.0, self.target_scroll_px, self.anim_t);
            let _slope = hermite_slope(self.start_scroll_px, 0.0, self.target_scroll_px, self.anim_t);
            self.scroll_px = h;
        } else {
            self.scroll_px = self.target_scroll_px;
        }
    }

    fn paint_workspace_cards(
        &mut self,
        ctx: &UiCtx<'_>,
        state: &ShellState,
        pool: &mut ShaderSurfacePool,
        ws_count: usize,
    ) -> u32 {
        let mut blank_mask: u32 = 0;
        let sw = state.screen_w.max(640.0);
        let sh = state.screen_h.max(360.0);
        let card_px_w = 512u32;
        let card_px_h = 288u32;

        for ws in 0..ws_count.min(10) {
            let slot = format!("pano_ws_{ws}");
            if pool.ensure_surface(ctx.gpu, &slot, card_px_w, card_px_h).is_none() {
                blank_mask |= 1u32 << ws;
                continue;
            }
            let wins = collect_workspace_windows(state, ws, ws_count);
            let filtered: Vec<WindowInfo> = wins
                .into_iter()
                .filter(|w| window_matches(w, &self.search.text))
                .collect();

            if filtered.is_empty() && self.search.text.trim().is_empty() {
                blank_mask |= 1u32 << ws;
            }

            let c_frame = ctx.colors.role("surface_container");
            let c_bar = ctx.colors.role("surface_container_highest");
            let c_border = ctx.colors.role("outline_variant");
            let accent = ctx.accent;
            let accent2 = ctx.accent2;
            let is_current = ws == state.current_workspace;

            pool.paint_surface_d2d(ctx.gpu, &slot, |d2d, brush, w, h| {
                unsafe {
                    d2d.Clear(Some(&D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }));
                }
                if filtered.is_empty() {
                    // Leave transparent for blankMask workspaces, or faint tint when filtered empty.
                    if !self.search.text.trim().is_empty() {
                        d2d_fill_rect(
                            d2d,
                            brush,
                            Rect::new(0.0, 0.0, w, h),
                            Rgba::from_rgb_u8(10, 12, 18).with_alpha(0.55),
                        );
                    }
                    return;
                }

                for (wi, win) in filtered.iter().enumerate() {
                    let sx = ((win.rect.left as f32 / sw) * w).clamp(10.0, w - 70.0);
                    let sy = ((win.rect.top as f32 / sh) * h).clamp(14.0, h - 54.0);
                    let rw = ((win.rect.width() as f32 / sw) * w).clamp(56.0, w - sx - 8.0);
                    let rh = ((win.rect.height() as f32 / sh) * h).clamp(40.0, h - sy - 8.0);
                    let wr = Rect::new(sx, sy, rw, rh);
                    let col = window_color(wi, &win.exe_name, accent, accent2);
                    // Shadow + window card + header
                    d2d_fill_rect(
                        d2d,
                        brush,
                        wr.offset(3.0, 4.0),
                        Rgba::BLACK.with_alpha(0.32),
                    );
                    d2d_fill_rect(d2d, brush, wr, c_frame.with_alpha(0.92));
                    let th = (rh * 0.16).clamp(8.0, 18.0);
                    d2d_fill_rect(d2d, brush, Rect::new(wr.x, wr.y, wr.w, th), c_bar);
                    d2d_fill_rect(d2d, brush, Rect::new(wr.x, wr.y, wr.w, 3.0), col);
                    d2d_stroke_rect(
                        d2d,
                        brush,
                        wr,
                        if is_current { accent } else { c_border },
                        1.2,
                    );
                }
            });
        }
        blank_mask
    }

    pub(crate) fn render(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        pool: &mut ShaderSurfacePool,
        area: Rect,
    ) {
        let ws_count = (state.disc_config.work_space_amount.clamp(3, 10)) as usize;
        let top_h = ctx.s(54.0);
        let bottom_h = ctx.s(132.0);
        let top_bar = Rect::new(area.x + ctx.s(16.0), area.y + ctx.s(10.0), area.w - ctx.s(32.0), top_h);
        let carousel_rect = Rect::new(
            area.x,
            top_bar.bottom() + ctx.s(4.0),
            area.w,
            (area.h - top_h - bottom_h - ctx.s(26.0)).max(220.0),
        );
        let strip_rect = Rect::new(
            area.x + ctx.s(24.0),
            carousel_rect.bottom() + ctx.s(4.0),
            area.w - ctx.s(48.0),
            bottom_h - ctx.s(8.0),
        );

        let proj_base = Self::projection_for(
            carousel_rect,
            ws_count,
            self.scroll_px,
            state.panorama_cfg.curve,
        );
        if !self.initialized {
            self.initialized = true;
            self.set_target_ws(
                state.current_workspace.min(ws_count - 1),
                ws_count,
                proj_base.pitch,
                false,
            );
        }

        // Backdrop scrim
        ctx.draw
            .fill_rect(area, ctx.colors.role("scrim").with_alpha(0.72));

        // Keyboard navigation (unless search field owns focus)
        let search_id = "pano_search";
        let search_focused = ctx.active_focus.as_deref() == Some(search_id);

        if ctx.input.key_pressed(0xBF) && !search_focused {
            *ctx.active_focus = Some(search_id.to_string());
        } else if ctx.input.key_pressed(0x1B) {
            if !self.search.text.is_empty() {
                self.search.clear();
            } else if search_focused {
                *ctx.active_focus = None;
            } else {
                state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
            }
        } else if !search_focused {
            if ctx.input.key_pressed(0x25) {
                let prev = (self.selected_ws + ws_count - 1) % ws_count;
                self.set_target_ws(prev, ws_count, proj_base.pitch, state.panorama_cfg.transitions);
            } else if ctx.input.key_pressed(0x27) {
                let next = (self.selected_ws + 1) % ws_count;
                self.set_target_ws(next, ws_count, proj_base.pitch, state.panorama_cfg.transitions);
            } else if ctx.input.key_pressed(b'G' as u16) {
                state.panorama_cfg.view = "grid".to_string();
                state.actions.push(ShellAction::SaveAllConfigs);
            } else if ctx.input.key_pressed(0x0D) {
                state.actions.push(ShellAction::GoToWorkspace(self.selected_ws));
                state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
            } else {
                for d in 0..ws_count.min(10) {
                    let vk = if d == 9 { b'0' as u16 } else { (b'1' as u16) + d as u16 };
                    if ctx.input.key_pressed(vk) {
                        self.set_target_ws(
                            d,
                            ws_count,
                            proj_base.pitch,
                            state.panorama_cfg.transitions,
                        );
                    }
                }
            }
        }

        // Mouse wheel turns the cylinder
        if ctx.input.hovered(carousel_rect) && ctx.input.wheel_delta.abs() > 0.01 {
            let dir: isize = if ctx.input.wheel_delta < 0.0 { 1 } else { -1 };
            let next = ((self.selected_ws as isize + dir).rem_euclid(ws_count as isize)) as usize;
            self.set_target_ws(next, ws_count, proj_base.pitch, state.panorama_cfg.transitions);
        }

        // Horizontal drag gesture scrubbing
        let drag_id = "pano_carousel_drag";
        if state.panorama_cfg.gestures {
            if ctx.input.clicked(carousel_rect) {
                *ctx.active_drag = Some(drag_id.to_string());
                self.drag_start_x = ctx.input.mouse_x;
                self.drag_start_scroll = self.scroll_px;
                self.dragged_dist = 0.0;
            }
            if ctx.active_drag.as_deref() == Some(drag_id) {
                if ctx.input.left_down {
                    let dx = ctx.input.mouse_x - self.drag_start_x;
                    self.dragged_dist = dx.abs();
                    self.scroll_px = self.drag_start_scroll - dx * 1.35;
                    self.target_scroll_px = self.scroll_px;
                    self.anim_t = 1.0;
                    let idx = (self.scroll_px / proj_base.pitch).round() as isize;
                    self.selected_ws = idx.rem_euclid(ws_count as isize) as usize;
                } else {
                    *ctx.active_drag = None;
                    let snap = (self.scroll_px / proj_base.pitch).round() as isize;
                    let ws = snap.rem_euclid(ws_count as isize) as usize;
                    self.set_target_ws(ws, ws_count, proj_base.pitch, state.panorama_cfg.transitions);
                }
            }
        }

        self.update_animation(ctx.input.dt, state.panorama_cfg.duration, state.panorama_cfg.transitions);

        let proj = Self::projection_for(
            carousel_rect,
            ws_count,
            self.scroll_px,
            state.panorama_cfg.curve,
        );
        self.glow = (self.glow + (1.0 - self.glow) * (ctx.input.dt * 10.0).min(1.0)).clamp(0.0, 1.0);

        // 1. Paint D2D miniature cards into offscreen surfaces & draw panorama.hlsl cylinder
        let blank_mask = self.paint_workspace_cards(ctx, state, pool, ws_count);
        let wall_srv = pool.resolve_wallpaper_srv(ctx, state);
        let mut fallback_srvs: [Option<ID3D11ShaderResourceView>; 10] = std::array::from_fn(|_| None);
        for i in 0..10 {
            let slot_name = format!("pano_ws_{i}");
            if let Some(s) = pool.get_surface(&slot_name) {
                fallback_srvs[i] = Some(s.target.srv.clone());
            } else {
                fallback_srvs[i] = wall_srv.clone();
            }
        }
        let srv_refs: [Option<&ID3D11ShaderResourceView>; 11] = [
            fallback_srvs[0].as_ref(),
            fallback_srvs[1].as_ref(),
            fallback_srvs[2].as_ref(),
            fallback_srvs[3].as_ref(),
            fallback_srvs[4].as_ref(),
            fallback_srvs[5].as_ref(),
            fallback_srvs[6].as_ref(),
            fallback_srvs[7].as_ref(),
            fallback_srvs[8].as_ref(),
            fallback_srvs[9].as_ref(),
            wall_srv.as_ref(),
        ];

        let uniforms = PanoramaUniforms {
            accent: ctx.accent.to_array(),
            bg_rect: [0.0, 0.0, 1.0, 1.0],
            resolution: [carousel_rect.w.max(1.0), carousel_rect.h.max(1.0)],
            scroll: proj.scroll,
            kappa: proj.kappa,
            dist: proj.dist,
            zoom: proj.zoom,
            card_w: proj.card_w,
            card_h: proj.card_h,
            pitch: proj.pitch,
            count: ws_count as f32,
            radius: ctx.s(14.0),
            depth_fade: state.panorama_cfg.depth.clamp(0.0, 1.0),
            blank_mask: blank_mask as f32,
            lit: self.selected_ws as f32,
            glow: self.glow,
            veil: 0.72,
            opacity: 1.0,
            _pad0: [0.0; 3],
        };

        let shader_ok = pool.draw_shader_quad(
            ctx,
            &state.paths,
            "panorama_main",
            "panorama_cb",
            carousel_rect,
            "panorama",
            &uniforms,
            &srv_refs,
            1.0,
        );

        if !shader_ok {
            // CPU/D2D fallback if GPU shader hasn't compiled or fails in a headless slice
            for i in 0..ws_count {
                if let Some(pt) = proj.forward(i as f32 * proj.pitch, 0.0) {
                    let cw = (proj.card_w * pt.scale).clamp(60.0, carousel_rect.w * 0.7);
                    let ch = (proj.card_h * pt.scale).clamp(40.0, carousel_rect.h * 0.8);
                    let card = Rect::new(
                        carousel_rect.x + pt.x - cw * 0.5,
                        carousel_rect.y + pt.y - ch * 0.5,
                        cw,
                        ch,
                    );
                    let sel = i == self.selected_ws;
                    ctx.draw.fill_rounded_rect(
                        card,
                        10.0,
                        10.0,
                        ctx.colors.role("surface_container"),
                    );
                    ctx.draw.stroke_rounded_rect(
                        card,
                        10.0,
                        10.0,
                        if sel { ctx.accent } else { ctx.colors.role("outline") },
                        if sel { 2.5 } else { 1.0 },
                    );
                }
            }
        }

        // Click on projected cards inside carousel (when not dragging)
        if ctx.input.left_released
            && ctx.input.hovered(carousel_rect)
            && self.dragged_dist < 8.0
        {
            let local_x = ctx.input.mouse_x - carousel_rect.x;
            let local_y = ctx.input.mouse_y - carousel_rect.y;
            if let Some(hit) = proj.hit(local_x, local_y) {
                if hit.inside {
                    let hit_ws = hit.index.rem_euclid(ws_count as isize) as usize;
                    if hit_ws == self.selected_ws {
                        state.actions.push(ShellAction::GoToWorkspace(hit_ws));
                        state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
                    } else {
                        self.set_target_ws(
                            hit_ws,
                            ws_count,
                            proj.pitch,
                            state.panorama_cfg.transitions,
                        );
                    }
                }
            }
        }

        // 2. Projected floating workspace pill labels beneath each card
        let fam_ui = ctx.font_ui().to_string();
        let fam_disp = ctx.font_display().to_string();
        for i in 0..ws_count {
            let center_ws = (self.scroll_px / proj.pitch).round();
            let mut ring_i = i as f32;
            let half = ws_count as f32 * 0.5;
            while ring_i - center_ws > half {
                ring_i -= ws_count as f32;
            }
            while ring_i - center_ws < -half {
                ring_i += ws_count as f32;
            }
            if let Some(pt) = proj.forward(ring_i * proj.pitch, proj.card_h * 0.5 + 20.0) {
                let px = carousel_rect.x + pt.x;
                let py = (carousel_rect.y + pt.y).min(carousel_rect.bottom() - ctx.s(26.0));
                if px < carousel_rect.x + 20.0 || px > carousel_rect.right() - 20.0 {
                    continue;
                }
                let wins_n = collect_workspace_windows(state, i, ws_count).len();
                let is_sel = i == self.selected_ws;
                let is_cur = i == state.current_workspace;
                let pill_w = ctx.s(132.0);
                let pill_h = ctx.s(24.0);
                let pill = Rect::new(px - pill_w * 0.5, py - pill_h * 0.5, pill_w, pill_h);
                let bg = if is_sel {
                    ctx.accent
                } else {
                    ctx.colors.role("surface_container_high").with_alpha(0.9)
                };
                let fg = if is_sel {
                    ctx.colors.role("on_primary")
                } else {
                    ctx.colors.role("on_surface")
                };
                ctx.draw.fill_rounded_rect(pill, pill_h * 0.5, pill_h * 0.5, bg);
                if is_cur && !is_sel {
                    ctx.draw
                        .stroke_rounded_rect(pill, pill_h * 0.5, pill_h * 0.5, ctx.accent, 1.4);
                }
                let label = format!("WS {} ({})", i + 1, wins_n);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &label,
                    pill,
                    &fam_ui,
                    ctx.s(11.5),
                    if is_sel { FontWeight::Bold } else { FontWeight::Medium },
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    fg,
                );
                if ctx.input.clicked(pill) {
                    self.set_target_ws(i, ws_count, proj.pitch, state.panorama_cfg.transitions);
                }
            }
        }

        // 3. Top bar: Title + workspace pills + search + Grid toggle + Close
        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").with_alpha(0.92),
            ctx.theme_def.rad(12.0),
        );
        let _ = draw_chrome_frame(ctx.draw, top_bar, &chrome);
        let title_r = Rect::new(top_bar.x + ctx.s(14.0), top_bar.y, ctx.s(160.0), top_bar.h);
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Panorama",
            title_r,
            &fam_disp,
            ctx.s(16.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );

        let pills_x = title_r.right() + ctx.s(8.0);
        let pill_sz = ctx.s(28.0);
        let mut cursor_x = pills_x;
        for ws in 0..ws_count {
            let r = Rect::new(cursor_x, top_bar.y + (top_bar.h - pill_sz) * 0.5, pill_sz, pill_sz);
            let lbl = format!("{}", ws + 1);
            if draw_button(ctx, r, &lbl, None, ws == self.selected_ws) {
                self.set_target_ws(ws, ws_count, proj.pitch, state.panorama_cfg.transitions);
            }
            cursor_x += pill_sz + ctx.s(4.0);
        }

        let close_w = ctx.s(36.0);
        let grid_w = ctx.s(96.0);
        let close_r = Rect::new(
            top_bar.right() - close_w - ctx.s(8.0),
            top_bar.y + ctx.s(9.0),
            close_w,
            top_bar.h - ctx.s(18.0),
        );
        let grid_r = Rect::new(
            close_r.x - grid_w - ctx.s(8.0),
            top_bar.y + ctx.s(9.0),
            grid_w,
            top_bar.h - ctx.s(18.0),
        );
        let search_r = Rect::new(
            (cursor_x + ctx.s(10.0)).min(grid_r.x - ctx.s(160.0)),
            top_bar.y + ctx.s(9.0),
            (grid_r.x - ctx.s(12.0) - (cursor_x + ctx.s(10.0))).clamp(ctx.s(140.0), ctx.s(280.0)),
            top_bar.h - ctx.s(18.0),
        );
        if search_r.w >= ctx.s(120.0) {
            let _ = draw_text_field(ctx, search_r, &mut self.search, search_id);
        }
        if draw_button(ctx, grid_r, "Grid (G)", Some("dashboard"), false) {
            state.panorama_cfg.view = "grid".to_string();
            state.actions.push(ShellAction::SaveAllConfigs);
        }
        if draw_button(ctx, close_r, "", Some("close"), false) {
            state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
        }

        // 4. Bottom strip: live window cards on the selected workspace
        let _ = draw_chrome_frame(ctx.draw, strip_rect, &chrome);
        let sel_wins: Vec<WindowInfo> = collect_workspace_windows(state, self.selected_ws, ws_count)
            .into_iter()
            .filter(|w| window_matches(w, &self.search.text))
            .collect();

        let strip_hdr = Rect::new(
            strip_rect.x + ctx.s(14.0),
            strip_rect.y + ctx.s(8.0),
            strip_rect.w - ctx.s(28.0),
            ctx.s(24.0),
        );
        let switch_btn = Rect::new(
            strip_rect.right() - ctx.s(146.0),
            strip_rect.y + ctx.s(6.0),
            ctx.s(134.0),
            ctx.s(26.0),
        );
        let hdr_text = if self.selected_ws == state.current_workspace {
            format!("Workspace {} · Active · {} windows", self.selected_ws + 1, sel_wins.len())
        } else {
            format!("Workspace {} · {} windows", self.selected_ws + 1, sel_wins.len())
        };
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &hdr_text,
            strip_hdr,
            &fam_ui,
            ctx.s(12.5),
            FontWeight::SemiBold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );
        if draw_button(ctx, switch_btn, "Enter Workspace", None, true) {
            state.actions.push(ShellAction::GoToWorkspace(self.selected_ws));
            state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
        }

        let cards_area = Rect::new(
            strip_rect.x + ctx.s(14.0),
            strip_hdr.bottom() + ctx.s(6.0),
            strip_rect.w - ctx.s(28.0),
            (strip_rect.bottom() - strip_hdr.bottom() - ctx.s(14.0)).max(36.0),
        );
        if sel_wins.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "Empty workspace — press Enter or click \"Enter Workspace\" to switch.",
                cards_area,
                &fam_ui,
                ctx.s(12.5),
                FontWeight::Regular,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
        } else {
            let _clip = AxisClipGuard::push(ctx.draw, cards_area);
            let card_w = ctx.s(210.0);
            let gap = ctx.s(10.0);
            let max_vis = ((cards_area.w + gap) / (card_w + gap)).floor().max(1.0) as usize;
            for (idx, win) in sel_wins.iter().take(max_vis).enumerate() {
                let cr = Rect::new(
                    cards_area.x + idx as f32 * (card_w + gap),
                    cards_area.y,
                    card_w,
                    cards_area.h,
                );
                let hov = ctx.input.hovered(cr);
                let bg = if hov {
                    ctx.colors.role("surface_container_highest")
                } else {
                    ctx.colors.role("surface_container_high")
                };
                let tint = window_color(idx, &win.exe_name, ctx.accent, ctx.accent2);
                ctx.draw.fill_rounded_rect(cr, 8.0, 8.0, bg);
                ctx.draw.fill_rounded_rect(
                    Rect::new(cr.x, cr.y, ctx.s(4.0), cr.h),
                    2.0,
                    2.0,
                    tint,
                );
                ctx.draw.stroke_rounded_rect(
                    cr,
                    8.0,
                    8.0,
                    if hov { ctx.accent } else { ctx.colors.role("outline_variant") },
                    if hov { 1.4 } else { 1.0 },
                );
                let exe_r = Rect::new(cr.x + ctx.s(12.0), cr.y + ctx.s(6.0), cr.w - ctx.s(20.0), ctx.s(16.0));
                let title_r = Rect::new(
                    cr.x + ctx.s(12.0),
                    exe_r.bottom() + ctx.s(2.0),
                    cr.w - ctx.s(20.0),
                    (cr.h - ctx.s(28.0)).max(16.0),
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    short_exe_label(&win.exe_name),
                    exe_r,
                    &fam_ui,
                    ctx.s(10.5),
                    FontWeight::Bold,
                    false,
                    TextAlign::CenterLeft,
                    TextWrap::NoWrap,
                    tint,
                );
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    &win.title,
                    title_r,
                    &fam_ui,
                    ctx.s(12.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::TopLeft,
                    TextWrap::Wrap,
                    ctx.colors.role("on_surface"),
                );
                if ctx.input.clicked(cr) {
                    state.actions.push(ShellAction::GoToWorkspace(self.selected_ws));
                    state.actions.push(ShellAction::FocusWindow(win.hwnd));
                    state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
                }
            }
        }
    }
}

// ── ExposeView ────────────────────────────────────────────────────────────────

pub struct ExposeView {
    workspace_filter: Option<usize>, // None = All workspaces
    selected_idx: usize,
    search: TextInputState,
    scroll: ScrollState,
}

impl Default for ExposeView {
    fn default() -> Self {
        Self::new()
    }
}

impl ExposeView {
    pub fn new() -> Self {
        Self {
            workspace_filter: None,
            selected_idx: 0,
            search: TextInputState::with_placeholder("Filter open windows by title or app..."),
            scroll: ScrollState::default(),
        }
    }

    pub fn grid_columns(width: f32) -> usize {
        ((width / 310.0).floor() as usize).clamp(1, 5)
    }

    pub fn filtered_windows(
        state: &ShellState,
        ws_filter: Option<usize>,
        query: &str,
        ws_count: usize,
    ) -> Vec<(usize, WindowInfo)> {
        state
            .windows
            .iter()
            .enumerate()
            .filter(|(i, w)| {
                if w.title.trim().is_empty() {
                    return false;
                }
                if let Some(ws) = ws_filter {
                    if workspace_of_window(*i, w, state.current_workspace, ws_count) != ws {
                        return false;
                    }
                }
                window_matches(w, query)
            })
            .map(|(i, w)| (i, w.clone()))
            .collect()
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let ws_count = (state.disc_config.work_space_amount.clamp(3, 10)) as usize;
        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container_low").with_alpha(0.95),
            ctx.theme_def.rad(14.0),
        );
        ctx.draw
            .fill_rect(area, ctx.colors.role("scrim").with_alpha(0.76));

        let panel = area.inset(ctx.s(20.0), ctx.s(18.0));
        let _ = draw_chrome_frame(ctx.draw, panel, &chrome);

        let search_id = "expose_search";
        let search_focused = ctx.active_focus.as_deref() == Some(search_id);

        if ctx.input.key_pressed(0xBF) && !search_focused {
            *ctx.active_focus = Some(search_id.to_string());
        } else if ctx.input.key_pressed(0x1B) {
            if !self.search.text.is_empty() {
                self.search.clear();
            } else if search_focused {
                *ctx.active_focus = None;
            } else {
                state.actions.push(ShellAction::ClosePanel(PanelId::Expose));
                state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
            }
        } else if !search_focused && ctx.input.key_pressed(b'P' as u16) {
            state.panorama_cfg.view = "panorama".to_string();
            state.actions.push(ShellAction::SaveAllConfigs);
        }

        // Top header bar
        let hdr = Rect::new(
            panel.x + ctx.s(16.0),
            panel.y + ctx.s(12.0),
            panel.w - ctx.s(32.0),
            ctx.s(42.0),
        );
        let fam_disp = ctx.font_display().to_string();
        let fam_ui = ctx.font_ui().to_string();

        let filtered =
            Self::filtered_windows(state, self.workspace_filter, &self.search.text, ws_count);
        if !filtered.is_empty() {
            self.selected_idx = self.selected_idx.min(filtered.len() - 1);
        } else {
            self.selected_idx = 0;
        }

        let title_str = format!("Expose Overview ({} windows)", filtered.len());
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &title_str,
            Rect::new(hdr.x, hdr.y, ctx.s(260.0), hdr.h),
            &fam_disp,
            ctx.s(17.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );

        let close_r = Rect::new(hdr.right() - ctx.s(36.0), hdr.y + ctx.s(4.0), ctx.s(36.0), hdr.h - ctx.s(8.0));
        let pano_r = Rect::new(close_r.x - ctx.s(124.0), hdr.y + ctx.s(4.0), ctx.s(116.0), hdr.h - ctx.s(8.0));
        let search_r = Rect::new(
            (hdr.x + ctx.s(270.0)).min(pano_r.x - ctx.s(190.0)),
            hdr.y + ctx.s(4.0),
            (pano_r.x - ctx.s(12.0) - (hdr.x + ctx.s(270.0))).clamp(ctx.s(160.0), ctx.s(320.0)),
            hdr.h - ctx.s(8.0),
        );
        let _ = draw_text_field(ctx, search_r, &mut self.search, search_id);
        if draw_button(ctx, pano_r, "Panorama (P)", Some("dashboard"), false) {
            state.panorama_cfg.view = "panorama".to_string();
            state.actions.push(ShellAction::SaveAllConfigs);
        }
        if draw_button(ctx, close_r, "", Some("close"), false) {
            state.actions.push(ShellAction::ClosePanel(PanelId::Expose));
            state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
        }

        // Workspace filter pills row
        let pills_row = Rect::new(
            panel.x + ctx.s(16.0),
            hdr.bottom() + ctx.s(8.0),
            panel.w - ctx.s(32.0),
            ctx.s(32.0),
        );
        let mut px = pills_row.x;
        let all_r = Rect::new(px, pills_row.y, ctx.s(84.0), pills_row.h);
        if draw_button(ctx, all_r, "All WS", None, self.workspace_filter.is_none()) {
            self.workspace_filter = None;
        }
        px += all_r.w + ctx.s(6.0);
        for ws in 0..ws_count {
            let count = Self::filtered_windows(state, Some(ws), &self.search.text, ws_count).len();
            let lbl = format!("WS {} ({count})", ws + 1);
            let wr = Rect::new(px, pills_row.y, ctx.s(76.0), pills_row.h);
            if wr.right() > pills_row.right() {
                break;
            }
            if draw_button(ctx, wr, &lbl, None, self.workspace_filter == Some(ws)) {
                self.workspace_filter = Some(ws);
            }
            px += wr.w + ctx.s(6.0);
        }

        // Keyboard grid navigation
        let grid_rect = Rect::new(
            panel.x + ctx.s(16.0),
            pills_row.bottom() + ctx.s(12.0),
            panel.w - ctx.s(32.0),
            (panel.bottom() - pills_row.bottom() - ctx.s(26.0)).max(120.0),
        );
        let cols = Self::grid_columns(grid_rect.w);

        if !search_focused && !filtered.is_empty() {
            if ctx.input.key_pressed(0x27) {
                self.selected_idx = (self.selected_idx + 1) % filtered.len();
            } else if ctx.input.key_pressed(0x25) {
                self.selected_idx = (self.selected_idx + filtered.len() - 1) % filtered.len();
            } else if ctx.input.key_pressed(0x28) {
                self.selected_idx = (self.selected_idx + cols).min(filtered.len() - 1);
            } else if ctx.input.key_pressed(0x26) {
                self.selected_idx = self.selected_idx.saturating_sub(cols);
            } else if ctx.input.key_pressed(0x0D) {
                let (orig_i, win) = &filtered[self.selected_idx];
                let ws = workspace_of_window(*orig_i, win, state.current_workspace, ws_count);
                state.actions.push(ShellAction::GoToWorkspace(ws));
                state.actions.push(ShellAction::FocusWindow(win.hwnd));
                state.actions.push(ShellAction::ClosePanel(PanelId::Expose));
                state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
            }
        }

        if filtered.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "No open windows match the current filter.",
                grid_rect,
                &fam_ui,
                ctx.s(14.0),
                FontWeight::Regular,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }

        let gap = ctx.s(12.0);
        let card_w = (grid_rect.w - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
        let card_h = ctx.s(210.0);
        let rows = filtered.len().div_ceil(cols);
        self.scroll.content_height = rows as f32 * (card_h + gap);
        let _ = self.scroll.update(grid_rect, ctx.input);

        let _clip = AxisClipGuard::push(ctx.draw, grid_rect);
        for (vis_idx, (orig_idx, win)) in filtered.iter().enumerate() {
            let col = vis_idx % cols;
            let row = vis_idx / cols;
            let cx = grid_rect.x + col as f32 * (card_w + gap);
            let cy = grid_rect.y + row as f32 * (card_h + gap) - self.scroll.offset;
            if cy + card_h < grid_rect.y || cy > grid_rect.bottom() {
                continue;
            }
            let card = Rect::new(cx, cy, card_w, card_h);
            let hov = ctx.input.hovered(card);
            let sel = vis_idx == self.selected_idx;
            let bg = if hov || sel {
                ctx.colors.role("surface_container_highest")
            } else {
                ctx.colors.role("surface_container")
            };
            ctx.draw.fill_rounded_rect(card, 10.0, 10.0, bg);
            ctx.draw.stroke_rounded_rect(
                card,
                10.0,
                10.0,
                if sel {
                    ctx.accent
                } else if hov {
                    ctx.accent.with_alpha(0.7)
                } else {
                    ctx.colors.role("outline_variant")
                },
                if sel { 2.0 } else { 1.0 },
            );

            // Action buttons at card top-right (Minimize + Close)
            let btn_sz = ctx.s(26.0);
            let close_btn = Rect::new(card.right() - btn_sz - ctx.s(8.0), card.y + ctx.s(8.0), btn_sz, btn_sz);
            let min_btn = Rect::new(close_btn.x - btn_sz - ctx.s(4.0), card.y + ctx.s(8.0), btn_sz, btn_sz);
            let ws_of_win = workspace_of_window(*orig_idx, win, state.current_workspace, ws_count);
            let ws_badge = format!(
                "WS {} · {}",
                ws_of_win + 1,
                if win.is_iconic {
                    "Min"
                } else if win.is_maximized {
                    "Max"
                } else {
                    "Active"
                }
            );
            let badge_r = Rect::new(
                card.x + ctx.s(10.0),
                card.y + ctx.s(10.0),
                (min_btn.x - card.x - ctx.s(14.0)).max(60.0),
                ctx.s(20.0),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &ws_badge,
                badge_r,
                &fam_ui,
                ctx.s(10.5),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent,
            );

            let mut acted = false;
            if draw_button(ctx, min_btn, "", Some("remove"), false) {
                state.actions.push(ShellAction::MinimizeWindow(win.hwnd));
                acted = true;
            }
            if draw_button(ctx, close_btn, "", Some("close"), false) {
                state.actions.push(ShellAction::CloseWindow(win.hwnd));
                acted = true;
            }

            let preview = Rect::new(
                card.x + ctx.s(10.0),
                card.y + ctx.s(38.0),
                card.w - ctx.s(20.0),
                card.h - ctx.s(98.0),
            );
            draw_window_preview_art(ctx, preview, win, *orig_idx);

            let title_r = Rect::new(
                card.x + ctx.s(10.0),
                preview.bottom() + ctx.s(8.0),
                card.w - ctx.s(20.0),
                ctx.s(22.0),
            );
            let meta_r = Rect::new(
                card.x + ctx.s(10.0),
                title_r.bottom() + ctx.s(2.0),
                card.w - ctx.s(20.0),
                ctx.s(18.0),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &win.title,
                title_r,
                &fam_ui,
                ctx.s(12.5),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            let meta_text = format!(
                "{} · {}x{}",
                short_exe_label(&win.exe_name),
                win.rect.width().max(0),
                win.rect.height().max(0)
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &meta_text,
                meta_r,
                &fam_ui,
                ctx.s(10.5),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );

            if !acted && ctx.input.clicked(card) {
                self.selected_idx = vis_idx;
                state.actions.push(ShellAction::GoToWorkspace(ws_of_win));
                state.actions.push(ShellAction::FocusWindow(win.hwnd));
                state.actions.push(ShellAction::ClosePanel(PanelId::Expose));
                state.actions.push(ShellAction::ClosePanel(PanelId::Panorama));
            }
        }
    }
}

// ── WindowSwitcherView ────────────────────────────────────────────────────────

pub struct WindowSwitcherView {
    selected_idx: usize,
    was_alt_down: bool,
    anim_in: f32,
}

impl Default for WindowSwitcherView {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowSwitcherView {
    pub fn new() -> Self {
        Self {
            selected_idx: 0,
            was_alt_down: false,
            anim_in: 0.0,
        }
    }

    pub fn cycle_index(current: usize, len: usize, forward: bool) -> usize {
        if len == 0 {
            return 0;
        }
        if forward {
            (current + 1) % len
        } else {
            (current + len - 1) % len
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        self.anim_in = (self.anim_in + ctx.input.dt * 7.5).clamp(0.0, 1.0);
        let alpha = ease_out_cubic(self.anim_in);
        let mut chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container").with_alpha(0.95 * alpha),
            ctx.theme_def.rad(14.0),
        );
        chrome.border = ctx.accent.with_alpha(0.7 * alpha);
        chrome.border_width = 1.5;
        let fam_ui = ctx.font_ui().to_string();
        let fam_disp = ctx.font_display().to_string();

        let candidates: Vec<(usize, WindowInfo)> = state
            .windows
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.title.trim().is_empty())
            .map(|(i, w)| (i, w.clone()))
            .collect();

        if !candidates.is_empty() {
            self.selected_idx = self.selected_idx.min(candidates.len() - 1);
        } else {
            self.selected_idx = 0;
        }

        // Keyboard cycling
        if ctx.input.key_pressed(0x1B) {
            self.was_alt_down = false;
            state.actions.push(ShellAction::ClosePanel(PanelId::WindowSwitcher));
        } else if !candidates.is_empty() {
            let tab_pressed = ctx.input.key_pressed(0x09);
            if (tab_pressed && !ctx.input.shift)
                || ctx.input.key_pressed(0x27)
                || ctx.input.key_pressed(0x28)
            {
                self.selected_idx = Self::cycle_index(self.selected_idx, candidates.len(), true);
            } else if (tab_pressed && ctx.input.shift)
                || ctx.input.key_pressed(0x25)
                || ctx.input.key_pressed(0x26)
            {
                self.selected_idx = Self::cycle_index(self.selected_idx, candidates.len(), false);
            } else if ctx.input.key_pressed(0x0D) {
                let (_, win) = &candidates[self.selected_idx];
                state.actions.push(ShellAction::FocusWindow(win.hwnd));
                state.actions.push(ShellAction::ClosePanel(PanelId::WindowSwitcher));
            }
        }

        // Alt-release confirms only if Alt was observed pressed while the switcher was open.
        if ctx.input.alt {
            self.was_alt_down = true;
        } else if self.was_alt_down {
            self.was_alt_down = false;
            if let Some((_, win)) = candidates.get(self.selected_idx) {
                state.actions.push(ShellAction::FocusWindow(win.hwnd));
            }
            state.actions.push(ShellAction::ClosePanel(PanelId::WindowSwitcher));
        }

        // Layout centered HUD pill
        let card_w = ctx.s(154.0);
        let card_h = ctx.s(124.0);
        let gap = ctx.s(10.0);
        let max_cards = ((area.w - ctx.s(64.0)) / (card_w + gap)).floor().clamp(1.0, 8.0) as usize;
        let vis_count = candidates.len().clamp(1, max_cards);
        let hud_w = (vis_count as f32 * card_w
            + vis_count.saturating_sub(1) as f32 * gap
            + ctx.s(36.0))
        .clamp(ctx.s(300.0), area.w - ctx.s(24.0));
        let hud_h = (card_h + ctx.s(76.0)).min(area.h - ctx.s(16.0));
        let hud = Rect::new(
            area.x + (area.w - hud_w) * 0.5,
            area.y + (area.h - hud_h) * 0.5,
            hud_w,
            hud_h,
        );

        let _ = draw_chrome_frame(ctx.draw, hud, &chrome);

        let title_r = Rect::new(hud.x + ctx.s(18.0), hud.y + ctx.s(10.0), hud.w - ctx.s(72.0), ctx.s(24.0));
        let hint_r = Rect::new(hud.right() - ctx.s(200.0), hud.y + ctx.s(10.0), ctx.s(182.0), ctx.s(24.0));
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Switch Window",
            title_r,
            &fam_disp,
            ctx.s(14.5),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            "Tab / Arrows · Enter · Esc",
            hint_r,
            &fam_ui,
            ctx.s(10.5),
            FontWeight::Regular,
            false,
            TextAlign::CenterRight,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface_variant"),
        );

        let row = Rect::new(
            hud.x + ctx.s(18.0),
            title_r.bottom() + ctx.s(8.0),
            hud.w - ctx.s(36.0),
            card_h,
        );
        if candidates.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "No visible windows to switch to.",
                row,
                &fam_ui,
                ctx.s(13.0),
                FontWeight::Regular,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }

        // Keep selected card inside the visible horizontal window
        let half = max_cards / 2;
        let start = if candidates.len() <= max_cards {
            0
        } else {
            self.selected_idx
                .saturating_sub(half)
                .min(candidates.len() - max_cards)
        };
        let end = (start + max_cards).min(candidates.len());

        for (slot, vis_i) in (start..end).enumerate() {
            let (orig_i, win) = &candidates[vis_i];
            let orig_i = *orig_i;
            let cr = Rect::new(row.x + slot as f32 * (card_w + gap), row.y, card_w, card_h);
            let sel = vis_i == self.selected_idx;
            let hov = ctx.input.hovered(cr);
            ctx.draw.fill_rounded_rect(
                cr,
                10.0,
                10.0,
                if sel {
                    ctx.colors.role("primary_container").with_alpha(0.65)
                } else if hov {
                    ctx.colors.role("surface_container_highest")
                } else {
                    ctx.colors.role("surface_container_high")
                },
            );
            ctx.draw.stroke_rounded_rect(
                cr,
                10.0,
                10.0,
                if sel { ctx.accent } else { ctx.colors.role("outline_variant") },
                if sel { 2.2 } else { 1.0 },
            );

            let thumb = Rect::new(cr.x + ctx.s(8.0), cr.y + ctx.s(8.0), cr.w - ctx.s(16.0), cr.h - ctx.s(54.0));
            draw_window_preview_art(ctx, thumb, win, orig_i);

            let label_r = Rect::new(cr.x + ctx.s(8.0), thumb.bottom() + ctx.s(6.0), cr.w - ctx.s(16.0), ctx.s(18.0));
            let exe_r = Rect::new(cr.x + ctx.s(8.0), label_r.bottom() + ctx.s(1.0), cr.w - ctx.s(16.0), ctx.s(15.0));
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &win.title,
                label_r,
                &fam_ui,
                ctx.s(11.5),
                if sel { FontWeight::Bold } else { FontWeight::Medium },
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                short_exe_label(&win.exe_name),
                exe_r,
                &fam_ui,
                ctx.s(10.0),
                FontWeight::Regular,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                if sel { ctx.accent } else { ctx.colors.role("on_surface_variant") },
            );

            if ctx.input.clicked(cr) {
                self.selected_idx = vis_i;
                state.actions.push(ShellAction::FocusWindow(win.hwnd));
                state.actions.push(ShellAction::ClosePanel(PanelId::WindowSwitcher));
            }
        }
    }
}

// ── KeybindsPanel ─────────────────────────────────────────────────────────────

pub struct KeybindsPanel {
    layer_idx: usize, // 0=ALL, 1=SUPER, 2=CTRL, 3=ALT, 4=SHIFT, 5=NONE(Media/Print)
    selected_key: Option<&'static str>,
    selected_bind_id: Option<&'static str>,
    search: TextInputState,
    list_scroll: ScrollState,
}

impl Default for KeybindsPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl KeybindsPanel {
    pub fn new() -> Self {
        Self {
            layer_idx: 0,
            selected_key: Some("space"),
            selected_bind_id: Some("launcher-space"),
            search: TextInputState::with_placeholder("Search shortcuts, keys, or actions (/ to focus)..."),
            list_scroll: ScrollState::default(),
        }
    }

    pub fn layer_name(idx: usize) -> &'static str {
        match idx {
            1 => "SUPER",
            2 => "CTRL",
            3 => "ALT",
            4 => "SHIFT",
            5 => "NONE",
            _ => "ALL",
        }
    }

    pub fn keybinds_for_key<'a>(
        key_name: &str,
        layer: &str,
        query: &str,
    ) -> Vec<&'a KeybindEntry> {
        KEYBIND_ENTRIES
            .iter()
            .filter(|e| {
                e.key.eq_ignore_ascii_case(key_name)
                    && e.matches_layer(layer)
                    && e.matches_query(query)
            })
            .collect()
    }

    fn effective_layer(&self, ctx: &UiCtx<'_>) -> &'static str {
        if ctx.input.ctrl && ctx.input.shift {
            "SHIFT"
        } else if ctx.input.ctrl {
            "CTRL"
        } else if ctx.input.alt {
            "ALT"
        } else if ctx.input.shift && ctx.active_focus.as_deref() != Some("keybinds_search") {
            "SHIFT"
        } else {
            Self::layer_name(self.layer_idx)
        }
    }

    pub fn render(&mut self, ctx: &mut UiCtx<'_>, state: &mut ShellState, area: Rect) {
        let chrome = theme_chrome(
            ctx.theme,
            ctx.colors,
            ctx.colors.role("surface_container_low").with_alpha(0.96),
            ctx.theme_def.rad(14.0),
        );
        let fam_disp = ctx.font_display().to_string();
        let fam_ui = ctx.font_ui().to_string();

        ctx.draw
            .fill_rect(area, ctx.colors.role("scrim").with_alpha(0.68));
        let panel = area.inset(ctx.s(18.0), ctx.s(16.0));
        let _ = draw_chrome_frame(ctx.draw, panel, &chrome);

        let search_id = "keybinds_search";
        let search_focused = ctx.active_focus.as_deref() == Some(search_id);
        if ctx.input.key_pressed(0xBF) && !search_focused {
            *ctx.active_focus = Some(search_id.to_string());
        } else if ctx.input.key_pressed(0x1B) {
            if !self.search.text.is_empty() {
                self.search.clear();
            } else if search_focused {
                *ctx.active_focus = None;
            } else {
                state.actions.push(ShellAction::ClosePanel(PanelId::Keybinds));
            }
        }

        // Top bar: Title + layer tabs + search + Close
        let top_bar = Rect::new(
            panel.x + ctx.s(16.0),
            panel.y + ctx.s(12.0),
            panel.w - ctx.s(32.0),
            ctx.s(40.0),
        );
        let _ = ctx.draw.draw_text(
            ctx.fonts,
            &format!("Keybinds ({} active)", KEYBIND_ENTRIES.len()),
            Rect::new(top_bar.x, top_bar.y, ctx.s(210.0), top_bar.h),
            &fam_disp,
            ctx.s(17.0),
            FontWeight::Bold,
            false,
            TextAlign::CenterLeft,
            TextWrap::NoWrap,
            ctx.colors.role("on_surface"),
        );

        let close_r = Rect::new(
            top_bar.right() - ctx.s(36.0),
            top_bar.y + ctx.s(3.0),
            ctx.s(36.0),
            top_bar.h - ctx.s(6.0),
        );
        let search_r = Rect::new(
            close_r.x - ctx.s(280.0),
            top_bar.y + ctx.s(3.0),
            ctx.s(270.0),
            top_bar.h - ctx.s(6.0),
        );
        let tabs_r = Rect::new(
            top_bar.x + ctx.s(214.0),
            top_bar.y + ctx.s(3.0),
            (search_r.x - top_bar.x - ctx.s(226.0)).max(ctx.s(240.0)),
            top_bar.h - ctx.s(6.0),
        );
        let tabs = [
            ("All", ""),
            ("Super", ""),
            ("Ctrl", ""),
            ("Alt", ""),
            ("Shift", ""),
            ("Direct", ""),
        ];
        if let Some(next_tab) = draw_tab_bar(ctx, tabs_r, &tabs, self.layer_idx) {
            self.layer_idx = next_tab;
        }
        let _ = draw_text_field(ctx, search_r, &mut self.search, search_id);
        if draw_button(ctx, close_r, "", Some("close"), false) {
            state.actions.push(ShellAction::ClosePanel(PanelId::Keybinds));
        }

        let active_layer = self.effective_layer(ctx);

        // Upper Visual Tenkeyless ANSI Keyboard Map
        let kb_container = Rect::new(
            panel.x + ctx.s(16.0),
            top_bar.bottom() + ctx.s(10.0),
            panel.w - ctx.s(32.0),
            (panel.h * 0.44).clamp(ctx.s(190.0), ctx.s(300.0)),
        );
        ctx.draw.fill_rounded_rect(
            kb_container,
            10.0,
            10.0,
            ctx.colors.role("surface_container"),
        );
        ctx.draw.stroke_rounded_rect(
            kb_container,
            10.0,
            10.0,
            ctx.colors.role("outline_variant"),
            1.0,
        );

        let kb_inner = kb_container.inset(ctx.s(14.0), ctx.s(10.0));
        let unit = (kb_inner.w / BOARD_WIDTH_UNITS)
            .min(kb_inner.h / BOARD_HEIGHT_UNITS)
            .max(12.0);
        let board_w = BOARD_WIDTH_UNITS * unit;
        let board_h = BOARD_HEIGHT_UNITS * unit;
        let board_x = kb_inner.x + (kb_inner.w - board_w) * 0.5;
        let board_y = kb_inner.y + (kb_inner.h - board_h) * 0.5;

        let mut hovered_cap: Option<&KeycapDef> = None;
        for cap in KEYCAP_DEFS {
            let pad = (unit * 0.06).clamp(1.5, 3.5);
            let r = Rect::new(
                board_x + cap.x * unit + pad,
                board_y + cap.y * unit + pad,
                cap.w * unit - pad * 2.0,
                cap.h * unit - pad * 2.0,
            );
            let binds = Self::keybinds_for_key(cap.name, active_layer, &self.search.text);
            let has_bind = !binds.is_empty();
            let is_mod_active = !cap.mod_name.is_empty() && cap.mod_name == active_layer;
            let is_selected = self
                .selected_key
                .is_some_and(|sk| sk.eq_ignore_ascii_case(cap.name));
            let hov = ctx.input.hovered(r);
            if hov {
                hovered_cap = Some(cap);
            }

            let fill = if is_selected {
                ctx.accent
            } else if is_mod_active {
                ctx.accent2.with_alpha(0.85)
            } else if has_bind {
                ctx.colors.role("primary_container").with_alpha(if hov { 0.9 } else { 0.65 })
            } else if hov {
                ctx.colors.role("surface_container_highest")
            } else {
                ctx.colors.role("surface_container_high")
            };
            let border = if is_selected {
                ctx.accent
            } else if has_bind {
                ctx.accent.with_alpha(0.8)
            } else {
                ctx.colors.role("outline_variant")
            };
            let text_col = if is_selected || is_mod_active {
                ctx.colors.role("on_primary")
            } else {
                ctx.colors.role("on_surface")
            };

            let rad = if cap.is_extra { 5.0 } else { 6.0 };
            ctx.draw.fill_rounded_rect(r, rad, rad, fill);
            ctx.draw
                .stroke_rounded_rect(r, rad, rad, border, if has_bind || is_selected { 1.4 } else { 0.9 });

            let font_sz = if cap.legend.len() > 3 {
                (unit * 0.22).clamp(8.5, 11.5)
            } else {
                (unit * 0.28).clamp(9.5, 13.0)
            };
            if !cap.icon.is_empty() && cap.legend.len() <= 5 {
                let icon_r = Rect::new(r.x, r.y + 2.0, r.w, r.h * 0.56);
                let lbl_r = Rect::new(r.x, r.y + r.h * 0.52, r.w, r.h * 0.44);
                let _ = ctx
                    .draw
                    .draw_icon(ctx.fonts, cap.icon, icon_r, (unit * 0.34).clamp(11.0, 16.0), text_col);
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    cap.legend,
                    lbl_r,
                    &fam_ui,
                    (unit * 0.19).clamp(7.5, 10.0),
                    FontWeight::Medium,
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    text_col,
                );
            } else {
                let _ = ctx.draw.draw_text(
                    ctx.fonts,
                    cap.legend,
                    r,
                    &fam_ui,
                    font_sz,
                    if has_bind { FontWeight::Bold } else { FontWeight::Medium },
                    false,
                    TextAlign::Center,
                    TextWrap::NoWrap,
                    text_col,
                );
            }

            if has_bind && !is_selected {
                ctx.draw.draw_circle(
                    Point::new(r.right() - 5.0, r.y + 5.0),
                    2.6,
                    ctx.accent,
                );
            }

            if ctx.input.clicked(r) {
                self.selected_key = Some(cap.name);
                if !cap.mod_name.is_empty() {
                    self.layer_idx = match cap.mod_name {
                        "SUPER" => 1,
                        "CTRL" => 2,
                        "ALT" => 3,
                        "SHIFT" => 4,
                        _ => 0,
                    };
                } else if let Some(first) = binds.first() {
                    self.selected_bind_id = Some(first.id);
                }
            }
        }

        // Bottom two-column split: Detail Card (left) + Categorized Cheatsheet List (right)
        let lower = Rect::new(
            panel.x + ctx.s(16.0),
            kb_container.bottom() + ctx.s(12.0),
            panel.w - ctx.s(32.0),
            (panel.bottom() - kb_container.bottom() - ctx.s(26.0)).max(120.0),
        );
        let detail_w = (lower.w * 0.36).clamp(ctx.s(260.0), ctx.s(390.0));
        let detail_r = Rect::new(lower.x, lower.y, detail_w, lower.h);
        let list_r = Rect::new(
            detail_r.right() + ctx.s(12.0),
            lower.y,
            (lower.w - detail_w - ctx.s(12.0)).max(ctx.s(220.0)),
            lower.h,
        );

        self.render_detail_card(ctx, state, detail_r, active_layer, hovered_cap, &fam_disp, &fam_ui);
        self.render_cheatsheet_list(ctx, state, list_r, active_layer, &fam_disp, &fam_ui);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_detail_card(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        rect: Rect,
        active_layer: &str,
        hovered_cap: Option<&KeycapDef>,
        fam_disp: &str,
        fam_ui: &str,
    ) {
        ctx.draw
            .fill_rounded_rect(rect, 10.0, 10.0, ctx.colors.role("surface_container"));
        ctx.draw
            .stroke_rounded_rect(rect, 10.0, 10.0, ctx.colors.role("outline_variant"), 1.0);

        let inner = rect.inset(ctx.s(14.0), ctx.s(12.0));
        let active_bind = self
            .selected_bind_id
            .and_then(|id| KEYBIND_ENTRIES.iter().find(|b| b.id == id))
            .or_else(|| {
                hovered_cap
                    .and_then(|cap| KEYBIND_ENTRIES.iter().find(|b| b.key.eq_ignore_ascii_case(cap.name)))
            })
            .or_else(|| {
                self.selected_key.and_then(|k| {
                    Self::keybinds_for_key(k, active_layer, &self.search.text)
                        .into_iter()
                        .next()
                        .or_else(|| KEYBIND_ENTRIES.iter().find(|b| b.key.eq_ignore_ascii_case(k)))
                })
            });

        if let Some(bind) = active_bind {
            let cat_r = Rect::new(inner.x, inner.y, inner.w, ctx.s(18.0));
            let combo_r = Rect::new(inner.x, cat_r.bottom() + ctx.s(6.0), inner.w, ctx.s(28.0));
            let title_r = Rect::new(inner.x, combo_r.bottom() + ctx.s(4.0), inner.w, ctx.s(24.0));
            let desc_r = Rect::new(
                inner.x,
                title_r.bottom() + ctx.s(6.0),
                inner.w,
                (inner.h - ctx.s(132.0)).max(ctx.s(36.0)),
            );

            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{} · Layer: {}", bind.category, active_layer),
                cat_r,
                &fam_ui,
                ctx.s(11.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.accent,
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                bind.combo_label,
                combo_r,
                fam_disp,
                ctx.s(19.0),
                FontWeight::Bold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                bind.title,
                title_r,
                &fam_ui,
                ctx.s(14.0),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                bind.description,
                desc_r,
                &fam_ui,
                ctx.s(12.0),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                ctx.colors.role("on_surface_variant"),
            );

            let btn_r = Rect::new(
                inner.x,
                inner.bottom() - ctx.s(34.0),
                ctx.s(148.0),
                ctx.s(34.0),
            );
            if bind.trigger != KeybindTrigger::None
                && draw_button(ctx, btn_r, "Run Action", Some("play_arrow"), true)
            {
                bind.emit_action(state);
            }
        } else {
            let cap_label = hovered_cap
                .or_else(|| {
                    self.selected_key
                        .and_then(|sk| KEYCAP_DEFS.iter().find(|c| c.name.eq_ignore_ascii_case(sk)))
                })
                .map(|c| format!("Key \"{}\" ({})", c.legend, c.name))
                .unwrap_or_else(|| "Select a key or shortcut row".to_string());
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                &format!("{cap_label}\n\nNo shortcut bound on layer {active_layer}. Click All or another modifier chip to inspect."),
                inner,
                fam_ui,
                ctx.s(12.5),
                FontWeight::Regular,
                false,
                TextAlign::TopLeft,
                TextWrap::Wrap,
                ctx.colors.role("on_surface_variant"),
            );
        }
    }

    fn render_cheatsheet_list(
        &mut self,
        ctx: &mut UiCtx<'_>,
        state: &mut ShellState,
        rect: Rect,
        active_layer: &str,
        fam_disp: &str,
        fam_ui: &str,
    ) {
        ctx.draw
            .fill_rounded_rect(rect, 10.0, 10.0, ctx.colors.role("surface_container"));
        ctx.draw
            .stroke_rounded_rect(rect, 10.0, 10.0, ctx.colors.role("outline_variant"), 1.0);

        let entries: Vec<&KeybindEntry> = KEYBIND_ENTRIES
            .iter()
            .filter(|e| e.matches_layer(active_layer) && e.matches_query(&self.search.text))
            .collect();

        let inner = rect.inset(ctx.s(10.0), ctx.s(10.0));
        if entries.is_empty() {
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                "No shortcuts match this layer and filter.",
                inner,
                fam_ui,
                ctx.s(13.0),
                FontWeight::Regular,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
            return;
        }

        let row_h = ctx.s(42.0);
        let gap = ctx.s(6.0);
        self.list_scroll.content_height = entries.len() as f32 * (row_h + gap);
        let _ = self.list_scroll.update(inner, ctx.input);

        let _clip = AxisClipGuard::push(ctx.draw, inner);
        for (i, entry) in entries.iter().enumerate() {
            let y = inner.y + i as f32 * (row_h + gap) - self.list_scroll.offset;
            if y + row_h < inner.y || y > inner.bottom() {
                continue;
            }
            let r = Rect::new(inner.x, y, inner.w, row_h);
            let sel = self.selected_bind_id == Some(entry.id);
            let hov = ctx.input.hovered(r);
            ctx.draw.fill_rounded_rect(
                r,
                8.0,
                8.0,
                if sel {
                    ctx.colors.role("primary_container").with_alpha(0.6)
                } else if hov {
                    ctx.colors.role("surface_container_highest")
                } else {
                    ctx.colors.role("surface_container_high")
                },
            );
            ctx.draw.stroke_rounded_rect(
                r,
                8.0,
                8.0,
                if sel { ctx.accent } else { ctx.colors.role("outline_variant") },
                if sel { 1.4 } else { 0.8 },
            );

            let badge_w = ctx.s(132.0);
            let cat_w = ctx.s(108.0);
            let run_w = ctx.s(54.0);
            let badge_r = Rect::new(r.x + ctx.s(8.0), r.y + ctx.s(7.0), badge_w, r.h - ctx.s(14.0));
            ctx.draw.fill_rounded_rect(
                badge_r,
                6.0,
                6.0,
                if sel { ctx.accent } else { ctx.colors.role("surface_container") },
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                entry.combo_label,
                badge_r,
                fam_ui,
                ctx.s(11.0),
                FontWeight::Bold,
                false,
                TextAlign::Center,
                TextWrap::NoWrap,
                if sel {
                    ctx.colors.role("on_primary")
                } else {
                    ctx.accent
                },
            );

            let cat_r = Rect::new(
                r.right() - run_w - cat_w - ctx.s(16.0),
                r.y + ctx.s(7.0),
                cat_w,
                r.h - ctx.s(14.0),
            );
            let title_r = Rect::new(
                badge_r.right() + ctx.s(10.0),
                r.y + ctx.s(4.0),
                (cat_r.x - badge_r.right() - ctx.s(16.0)).max(80.0),
                ctx.s(18.0),
            );
            let desc_r = Rect::new(
                title_r.x,
                title_r.bottom(),
                title_r.w,
                ctx.s(16.0),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                entry.title,
                title_r,
                fam_disp,
                ctx.s(12.5),
                FontWeight::SemiBold,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                entry.description,
                desc_r,
                fam_ui,
                ctx.s(10.5),
                FontWeight::Regular,
                false,
                TextAlign::CenterLeft,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );
            let _ = ctx.draw.draw_text(
                ctx.fonts,
                entry.category,
                cat_r,
                fam_ui,
                ctx.s(10.5),
                FontWeight::Medium,
                false,
                TextAlign::CenterRight,
                TextWrap::NoWrap,
                ctx.colors.role("on_surface_variant"),
            );

            let run_r = Rect::new(r.right() - run_w - ctx.s(8.0), r.y + ctx.s(7.0), run_w, r.h - ctx.s(14.0));
            let mut ran = false;
            if entry.trigger != KeybindTrigger::None && draw_button(ctx, run_r, "Go", None, false) {
                entry.emit_action(state);
                ran = true;
            }

            if !ran && ctx.input.clicked(r) {
                self.selected_bind_id = Some(entry.id);
                self.selected_key = Some(entry.key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qs_sys::compositor::RectI32;

    fn sample_window(hwnd: isize, title: &str, exe: &str, cloaked: bool) -> WindowInfo {
        WindowInfo {
            hwnd,
            title: title.to_string(),
            exe_name: exe.to_string(),
            pid: hwnd as u32,
            rect: RectI32::from_xywh(40, 40, 800, 600),
            extended_rect: RectI32::from_xywh(40, 40, 800, 600),
            is_visible: !cloaked,
            is_iconic: false,
            is_maximized: false,
            is_cloaked: cloaked,
            workspace_index: None,
        }
    }

    #[test]
    fn panorama_projection_roundtrip_and_bounds() {
        let area = Rect::new(0.0, 0.0, 1366.0, 560.0);
        let proj = PanoramaView::projection_for(area, 5, 0.0, 1.0);
        let pt = proj.forward(0.0, 0.0).expect("forward center point");
        let hit = proj.hit(pt.x, pt.y).expect("hit test");
        assert_eq!(hit.index, 0);
        assert!(hit.inside);

        let mut view = PanoramaView::new();
        view.set_target_ws(3, 5, proj.pitch, true);
        assert!(view.is_animating());
        view.update_animation(1.0, 300, true);
        assert!(!view.is_animating());
        assert!((view.scroll_px - 3.0 * proj.pitch).abs() < 1e-3);
    }

    #[test]
    fn expose_grid_columns_and_window_filtering() {
        assert_eq!(ExposeView::grid_columns(1300.0), 4);
        assert_eq!(ExposeView::grid_columns(700.0), 2);
        assert_eq!(ExposeView::grid_columns(250.0), 1);

        let w1 = sample_window(101, "Quickshell Main", "code.exe", false);
        let w2 = sample_window(102, "Firefox Docs", "firefox.exe", true);
        assert!(window_matches(&w1, "code"));
        assert!(!window_matches(&w1, "firefox"));
        assert_eq!(workspace_of_window(0, &w1, 1, 5), 1);
        assert_ne!(workspace_of_window(1, &w2, 1, 5), 1);
    }

    #[test]
    fn window_switcher_cycles_forward_and_backward() {
        assert_eq!(WindowSwitcherView::cycle_index(0, 4, true), 1);
        assert_eq!(WindowSwitcherView::cycle_index(3, 4, true), 0);
        assert_eq!(WindowSwitcherView::cycle_index(0, 4, false), 3);
        assert_eq!(WindowSwitcherView::cycle_index(0, 0, true), 0);
    }

    #[test]
    fn keybinds_and_tkl_keycaps_cover_windows_hotkeys() {
        assert!(KEYCAP_DEFS.len() >= 90);
        // Every KeybindEntry key must exist on the interactive keyboard + extras row
        for entry in KEYBIND_ENTRIES {
            assert!(
                KEYCAP_DEFS.iter().any(|k| k.name.eq_ignore_ascii_case(entry.key)),
                "missing KeycapDef for keybind '{}' key '{}'",
                entry.id,
                entry.key
            );
        }

        // Verify essential Windows hotkeys requested are present & searchable
        for expected in [
            "Super + R",
            "Super + Space",
            "Super + I",
            "Super + B",
            "Super + N",
            "Super + W",
            "Super + T",
            "Super + P",
            "Super + `",
            "Alt + Shift + C",
            "Alt + Shift + N",
            "Alt + H",
            "Alt + Shift + H",
            "Alt + Shift + W",
            "Alt + Tab",
            "Print",
            "Shift + Print",
        ] {
            assert!(
                KEYBIND_ENTRIES.iter().any(|e| e.combo_label == expected),
                "missing expected hotkey {expected}"
            );
        }

        let print_matches = KeybindsPanel::keybinds_for_key("Print", "ALL", "");
        assert_eq!(print_matches.len(), 2);
        let shift_print = KeybindsPanel::keybinds_for_key("Print", "SHIFT", "");
        assert_eq!(shift_print.len(), 1);
        assert_eq!(shift_print[0].id, "screenshot-region");
    }
}
