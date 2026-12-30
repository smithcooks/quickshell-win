//! Named Pipe IPC protocol (`\\.\pipe\quickshell-win`) mirroring all 38 `IpcHandler` targets
//! and functions from `shell.qml`, `ExposeState.qml`, `Github.qml`, and `SystemPanel.qml`.

use serde::{Deserialize, Serialize};

pub const PIPE_NAME: &str = r"\\.\pipe\quickshell-win";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcRequest {
    pub target: String,
    pub func: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub ok: bool,
    pub output: String,
    pub error: Option<String>,
}

impl IpcResponse {
    pub fn ok(output: impl Into<String>) -> Self {
        Self {
            ok: true,
            output: output.into(),
            error: None,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            output: String::new(),
            error: Some(msg.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcCommandSpec {
    pub target: String,
    pub func: String,
    pub arg_types: Vec<String>,
    pub description: String,
}

/// Complete catalogue of all IPC commands supported by `quickshell-win` (used by CommandsPane & CLI).
pub fn all_ipc_commands() -> Vec<IpcCommandSpec> {
    let entries: &[(&str, &str, &[&str], &str)] = &[
        ("launcherWindow", "toggle", &[], "Toggle app launcher"),
        ("launcherWindow", "cycleStyle", &[], "Cycle launcher style (dial/trie/catalogue)"),
        ("launcherWindow", "style", &["string"], "Set launcher style"),
        ("controlCenter", "changeVisible", &[], "Toggle control center"),
        ("networkPanel", "changeVisible", &["string"], "Toggle network panel (wifi|bluetooth)"),
        ("mediaPanel", "toggle", &[], "Toggle media & CAVA panel"),
        ("calendarWindow", "toggle", &[], "Toggle calendar popup"),
        ("systemPanel", "toggle", &[], "Toggle system & screen tools popup"),
        ("updatesPanel", "toggle", &[], "Toggle updates panel"),
        ("updatesPanel", "refresh", &[], "Refresh winget updates"),
        ("customizer", "toggle", &[], "Toggle Customizer book"),
        ("customizer", "open", &["string"], "Open Customizer at chapter"),
        ("customizer", "close", &[], "Close Customizer book"),
        ("barSettings", "toggle", &[], "Open Customizer at Bar chapter"),
        ("barSettings", "toggleStyle", &[], "Cycle bar style (pills/strip/floating/frame)"),
        ("barSettings", "setStyle", &["string"], "Set bar style"),
        ("barSettings", "setInset", &["int"], "Set floating pill inset px"),
        ("barSettings", "setFrame", &["int"], "Set frame thickness px"),
        ("barSettings", "toggleWidget", &["string"], "Show/hide a bar widget"),
        ("barSettings", "setTransparency", &["int"], "Set bar transparency 0-100"),
        ("barSettings", "resetLook", &[], "Reset bar look"),
        ("barSettings", "resetWidths", &[], "Reset bar widget widths"),
        ("barLayout", "toggleEdge", &[], "Move bar to opposite edge"),
        ("barLayout", "setEdge", &["string"], "Set bar edge (top|bottom|left|right)"),
        ("barLayout", "reset", &[], "Reset bar layout"),
        ("edgeLine", "toggle", &[], "Toggle Edge Line"),
        ("edgeLine", "open", &[], "Open Edge Line"),
        ("edgeLine", "close", &[], "Close Edge Line"),
        ("edgeLine", "minimal", &[], "Toggle Minimal Mode"),
        ("edgeLine", "tab", &["int"], "Open Edge Line tab (1-based)"),
        ("edgeLine", "panel", &["string"], "Open Edge Line panel"),
        ("edgeLine", "reset", &[], "Reset Edge Line"),
        ("wallpaper", "toggle", &[], "Toggle wallpaper picker"),
        ("wallpaper", "wallhaven", &[], "Open Wallhaven browser"),
        ("wallpaper", "set", &["string"], "Set wallpaper file"),
        ("themes", "toggle", &[], "Toggle themes & lockscreen panel"),
        ("themes", "desktop", &[], "Open Desktop Themes tab"),
        ("themes", "lockscreen", &[], "Open Lock Screen tab"),
        ("themes", "widgets", &[], "Open Desktop Widgets tab"),
        ("desktopTheme", "toggle", &[], "Toggle active desktop theme"),
        ("desktopTheme", "set", &["string"], "Set desktop theme by id"),
        ("desktopTheme", "screenEffect", &["string"], "Set screen effect (off|subtle|strong)"),
        ("widgets", "toggle", &[], "Toggle desktop widgets selector"),
        ("widgets", "enable", &["string"], "Enable desktop widget"),
        ("widgets", "disable", &["string"], "Disable desktop widget"),
        ("widgets", "reset", &[], "Reset desktop widget positions"),
        ("lockscreen", "toggle", &[], "Toggle lock themes panel"),
        ("lockscreen", "lock", &[], "Lock workstation / showcase"),
        ("lockscreen", "preview", &["string"], "Preview lock theme"),
        ("powerMenu", "toggle", &[], "Toggle themed Power Menu"),
        ("clipboardManager", "changeVisible", &[], "Toggle clipboard / emoji / kaomoji manager"),
        ("notepad", "toggle", &[], "Toggle sticky notepad board"),
        ("notes", "toggle", &[], "Toggle bottom notes drawer"),
        ("keybinds", "toggle", &[], "Toggle interactive keybinds panel"),
        ("avatarPicker", "toggle", &[], "Toggle avatar wheel picker"),
        ("panorama", "overview", &[], "Toggle 3D workspace panorama overview"),
        ("expose", "toggle", &[], "Toggle Expose workspace grid"),
        ("cavaWidget", "toggle", &[], "Toggle desktop CAVA visualizer widget"),
        ("cavaWidget", "edit", &[], "Edit CAVA widget position/bezier"),
        ("cavaWidget", "reset", &[], "Reset CAVA widget geometry"),
        ("visBottom", "toggle", &[], "Toggle fullscreen edge CAVA waves"),
        ("notifications", "toggleDnd", &[], "Toggle Do Not Disturb"),
        ("notifications", "clear", &[], "Clear all notifications"),
        ("nightLight", "toggle", &[], "Toggle Night Light"),
        ("nightLight", "setTemperature", &["int"], "Set Night Light Kelvin (2500-6500)"),
        ("screenshot", "last", &[], "Open latest screenshot in editor"),
        ("screenshot", "edit", &["string"], "Edit image in screenshot editor"),
        ("screenRecord", "toggle", &[], "Toggle screen recording"),
        ("screenRecord", "sound", &["bool"], "Include system audio in recording"),
        ("pet", "toggle", &[], "Toggle Pet Hub (Mochi)"),
        ("pet", "pat", &[], "Pat pet"),
        ("pet", "feed", &[], "Feed pet"),
        ("pet", "play", &[], "Play with pet"),
        ("animePlayer", "toggle", &[], "Toggle Anime panel"),
        ("mangaReader", "toggle", &[], "Toggle Manga reader"),
        ("novelReader", "toggle", &[], "Toggle Novel reader"),
        ("ollamaChat", "changeVisible", &[], "Toggle Ollama local AI chat"),
        ("aikiraChat", "changeVisible", &[], "Toggle Aikira AI character chat"),
        ("github", "refresh", &[], "Refresh GitHub contribution heatmap"),
        ("github", "setUser", &["string"], "Set GitHub username"),
        ("daemon", "quit", &[], "Quit the running quickshell-win daemon"),
    ];

    entries
        .iter()
        .map(|(t, f, a, d)| IpcCommandSpec {
            target: (*t).to_string(),
            func: (*f).to_string(),
            arg_types: a.iter().map(|s| (*s).to_string()).collect(),
            description: (*d).to_string(),
        })
        .collect()
}

/// Maps IPC target strings to Material Symbols icon names (matching `IpcCommands.qml`).
pub fn icon_for_target(target: &str) -> &'static str {
    let t = target.to_ascii_lowercase();
    if t.contains("launcher") {
        "apps"
    } else if t.contains("control") {
        "tune"
    } else if t.contains("network") {
        "wifi"
    } else if t.contains("media") || t.contains("cava") || t.contains("vis") {
        "music_note"
    } else if t.contains("calendar") {
        "calendar_month"
    } else if t.contains("system") {
        "monitor_heart"
    } else if t.contains("update") {
        "system_update"
    } else if t.contains("customizer") {
        "menu_book"
    } else if t.contains("bar") {
        "toolbar"
    } else if t.contains("edgeline") {
        "horizontal_rule"
    } else if t.contains("wallpaper") {
        "wallpaper"
    } else if t.contains("theme") || t.contains("widget") {
        "palette"
    } else if t.contains("lock") {
        "lock"
    } else if t.contains("power") {
        "power_settings_new"
    } else if t.contains("clipboard") {
        "content_paste"
    } else if t.contains("note") {
        "sticky_note_2"
    } else if t.contains("keybind") {
        "keyboard"
    } else if t.contains("avatar") {
        "account_circle"
    } else if t.contains("panorama") || t.contains("expose") {
        "view_carousel"
    } else if t.contains("notif") {
        "notifications"
    } else if t.contains("night") {
        "nightlight"
    } else if t.contains("screenshot") {
        "screenshot_monitor"
    } else if t.contains("record") {
        "videocam"
    } else if t.contains("pet") {
        "pets"
    } else if t.contains("anime") {
        "movie"
    } else if t.contains("manga") || t.contains("novel") {
        "auto_stories"
    } else if t.contains("ollama") || t.contains("aikira") {
        "smart_toy"
    } else if t.contains("github") {
        "code"
    } else {
        "terminal"
    }
}
