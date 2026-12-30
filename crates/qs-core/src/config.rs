//! Complete persistent schemas and algorithms matching every JSON/conf file in `quickshell/`.

use crate::color::Rgba;
use crate::matugen::{SchemeKind, ThemeMode};
use crate::paths::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

pub fn load_json_or_default<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_json<T: Serialize>(path: &Path, val: &T) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(val)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_atomic(path, text.as_bytes())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsConfig {
    pub matugen_scheme: String,
    pub matugen_theme: String,
    pub music_vis_on: bool,
    pub first_color: String,
    pub second_color: String,
    pub third_color: String,
    pub pinned_apps: Vec<String>,
    pub dock: bool,
    pub dock_auto_hide: bool,
    pub dock_music_player: bool,
    pub wallpaper_dir: String,
    pub wallpaper_command: String,
    pub wallpaper_live_preview: bool,
    pub wallpaper_animate_choice: bool,
    pub wallpaper_picker_design: String,
    pub wallpaper_fan_hub_x: f32,
    pub wallpaper_fan_hub_y: f32,
    pub wallpaper_set_style: String,
    pub wallhaven_api_key: String,
    pub wallhaven_categories: String,
    pub wallhaven_purity: String,
    pub wallhaven_sorting: String,
    pub wallhaven_order: String,
    pub wallhaven_top_range: String,
    pub wallhaven_atleast: String,
    pub wallhaven_ratios: String,
    pub app_grid: bool,
    pub avatar_dir: String,
}

impl Default for SettingsConfig {
    fn default() -> Self {
        Self {
            matugen_scheme: "scheme-content".into(),
            matugen_theme: "Light".into(),
            music_vis_on: true,
            first_color: "#ffffff".into(),
            second_color: "#ffffff".into(),
            third_color: "#ffffff".into(),
            pinned_apps: Vec::new(),
            dock: true,
            dock_auto_hide: true,
            dock_music_player: true,
            wallpaper_dir: "~/Pictures/wallpapers".into(),
            wallpaper_command: String::new(),
            wallpaper_live_preview: false,
            wallpaper_animate_choice: true,
            wallpaper_picker_design: "deck".into(),
            wallpaper_fan_hub_x: 1.0,
            wallpaper_fan_hub_y: 0.5,
            wallpaper_set_style: String::new(),
            wallhaven_api_key: String::new(),
            wallhaven_categories: "111".into(),
            wallhaven_purity: "100".into(),
            wallhaven_sorting: "toplist".into(),
            wallhaven_order: "desc".into(),
            wallhaven_top_range: "1M".into(),
            wallhaven_atleast: String::new(),
            wallhaven_ratios: String::new(),
            app_grid: false,
            avatar_dir: "~/Pictures/avatars".into(),
        }
    }
}

impl SettingsConfig {
    pub fn effective_choice_style(&self) -> &str {
        if self.wallpaper_set_style.is_empty() {
            if self.wallpaper_animate_choice {
                "grow"
            } else {
                "stay"
            }
        } else {
            &self.wallpaper_set_style
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SchemeConfig {
    pub mode: ThemeMode,
    pub scheme: SchemeKind,
    pub contrast: f32,
}

impl Default for SchemeConfig {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            scheme: SchemeKind::TonalSpot,
            contrast: 0.0,
        }
    }
}

impl SchemeConfig {
    pub fn clamp(&mut self) {
        self.contrast = (self.contrast.clamp(-1.0, 1.0) * 10.0).round() / 10.0;
    }

    pub fn is_custom(&self) -> bool {
        self.mode != ThemeMode::Dark
            || self.scheme != SchemeKind::TonalSpot
            || self.contrast.abs() > 0.01
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenEdge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Default for ScreenEdge {
    fn default() -> Self {
        Self::Top
    }
}

impl ScreenEdge {
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

pub const BAR_KNOWN_WIDGET_IDS: [&str; 10] = [
    "cpu", "battery", "clock", "bluetooth", "network", "volume", "temp", "memory", "updates",
    "settings",
];

pub const BAR_ALL_WIDGET_IDS: [&str; 13] = [
    "cpu", "battery", "clock", "bluetooth", "network", "volume", "temp", "memory", "updates",
    "settings", "media", "tray", "pet",
];

pub const BAR_SIZED_WIDGET_IDS: [&str; 11] = [
    "cpu", "battery", "clock", "bluetooth", "network", "volume", "temp", "memory", "updates",
    "settings", "media",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BarLayoutConfig {
    pub edge: ScreenEdge,
    pub left: Vec<Vec<String>>,
    pub right: Vec<Vec<String>>,
}

impl Default for BarLayoutConfig {
    fn default() -> Self {
        Self {
            edge: ScreenEdge::Top,
            left: vec![
                vec!["cpu".into()],
                vec!["battery".into()],
                vec!["clock".into()],
                vec!["bluetooth".into()],
            ],
            right: vec![
                vec!["updates".into()],
                vec!["network".into()],
                vec!["volume".into()],
                vec!["temp".into()],
                vec!["memory".into()],
                vec!["settings".into()],
            ],
        }
    }
}

impl BarLayoutConfig {
    pub fn ensure_settings(&mut self) {
        let has_settings = self
            .left
            .iter()
            .chain(self.right.iter())
            .flatten()
            .any(|id| id == "settings");
        if !has_settings {
            self.right.push(vec!["settings".into()]);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarStyle {
    Pills,
    Strip,
    Floating,
    Frame,
}

impl Default for BarStyle {
    fn default() -> Self {
        Self::Pills
    }
}

impl BarStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Pills => Self::Strip,
            Self::Strip => Self::Floating,
            Self::Floating => Self::Frame,
            Self::Frame => Self::Pills,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pills" => Some(Self::Pills),
            "strip" => Some(Self::Strip),
            "floating" => Some(Self::Floating),
            "frame" => Some(Self::Frame),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pills => "pills",
            Self::Strip => "strip",
            Self::Floating => "floating",
            Self::Frame => "frame",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BarSettingsConfig {
    pub hidden: Vec<String>,
    pub style: BarStyle,
    pub float_inset: i32,
    pub frame_width: i32,
    pub color_mode: String,
    pub tone: String,
    pub custom_color: String,
    pub text_mode: String,
    pub text_tone: String,
    pub custom_text: String,
    pub transparency: f32,
    pub outline: bool,
    pub widths: HashMap<String, i32>,
    pub overflow: String,
    pub scroll_speed: String,
}

impl Default for BarSettingsConfig {
    fn default() -> Self {
        Self {
            hidden: Vec::new(),
            style: BarStyle::Pills,
            float_inset: 20,
            frame_width: 10,
            color_mode: "wallpaper".into(),
            tone: "default".into(),
            custom_color: String::new(),
            text_mode: "wallpaper".into(),
            text_tone: "auto".into(),
            custom_text: String::new(),
            transparency: 0.0,
            outline: false,
            widths: HashMap::new(),
            overflow: "hover".into(),
            scroll_speed: "normal".into(),
        }
    }
}

impl BarSettingsConfig {
    pub fn clamp(&mut self) {
        self.float_inset = self.float_inset.clamp(4, 120);
        self.frame_width = self.frame_width.clamp(2, 42);
        self.transparency = (self.transparency.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        for w in self.widths.values_mut() {
            if *w > 0 {
                *w = (*w).clamp(24, 480);
            }
        }
    }

    pub fn shown(&self, id: &str) -> bool {
        !self.hidden.iter().any(|h| h == id)
    }

    pub fn toggle_widget(&mut self, id: &str) {
        if let Some(pos) = self.hidden.iter().position(|h| h == id) {
            self.hidden.remove(pos);
        } else {
            self.hidden.push(id.to_string());
        }
    }

    pub fn is_flat(&self) -> bool {
        self.style != BarStyle::Pills
    }

    pub fn is_framed(&self) -> bool {
        self.style == BarStyle::Frame
    }

    pub fn scroll_px_per_sec(&self) -> f32 {
        match self.scroll_speed.as_str() {
            "slow" => 30.0,
            "fast" => 90.0,
            _ => 50.0,
        }
    }

    pub fn resolved_width(&self, id: &str) -> Option<i32> {
        match self.widths.get(id).copied() {
            Some(w) if w > 0 => Some(w),
            _ if id == "media" => Some(200),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiscCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Default for DiscCorner {
    fn default() -> Self {
        Self::BottomLeft
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiscSkin {
    Default,
    Waterwheel,
    Gris,
}

impl Default for DiscSkin {
    fn default() -> Self {
        Self::Default
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkspaceDiscConfig {
    pub work_space_amount: i32,
    pub min_work_space_amount: i32,
    pub disc_radius: i32,
    pub chamber_radius: i32,
    pub chamber_size: i32,
    pub peek_offset: i32,
    pub tooth_width: i32,
    pub valley_depth: i32,
    pub expressive: bool,
    pub skin: DiscSkin,
    pub corner: DiscCorner,
    pub visibility: String,
    pub hide_after: i32,
    pub reveal_on_switch: bool,
    pub reveal_on_hover: bool,
    pub open_on_switch: bool,
}

impl Default for WorkspaceDiscConfig {
    fn default() -> Self {
        Self {
            work_space_amount: 6,
            min_work_space_amount: 1,
            disc_radius: 55,
            chamber_radius: 30,
            chamber_size: 26,
            peek_offset: 16,
            tooth_width: 40,
            valley_depth: 28,
            expressive: true,
            skin: DiscSkin::Default,
            corner: DiscCorner::BottomLeft,
            visibility: "always".into(),
            hide_after: 4,
            reveal_on_switch: true,
            reveal_on_hover: true,
            open_on_switch: false,
        }
    }
}

impl WorkspaceDiscConfig {
    pub fn clamp(&mut self) {
        self.work_space_amount = self.work_space_amount.clamp(3, 10);
        self.min_work_space_amount = self.min_work_space_amount.clamp(1, 10);
        self.disc_radius = self.disc_radius.clamp(36, 96);
        self.chamber_radius = self.chamber_radius.clamp(16, 70);
        self.chamber_size = self.chamber_size.clamp(14, 40);
        self.peek_offset = self.peek_offset.clamp(6, 48);
        self.tooth_width = self.tooth_width.clamp(0, 100);
        self.valley_depth = self.valley_depth.clamp(0, 100);
        self.hide_after = self.hide_after.clamp(1, 120);
    }

    pub fn set_size(&mut self, radius: i32) {
        let r = radius.clamp(36, 96);
        self.disc_radius = r;
        self.chamber_radius = ((r as f32 * 30.0 / 55.0).round() as i32).clamp(16, 70);
        self.chamber_size = ((r as f32 * 26.0 / 55.0).round() as i32).clamp(14, 40);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum BentoTree {
    Leaf { panel: String },
    Split {
        dir: String, // "row" | "col"
        a: Box<BentoTree>,
        b: Box<BentoTree>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EdgeTabConfig {
    pub name: String,
    pub icon: String,
    pub panels: Vec<String>,
    pub layout: Option<serde_json::Value>,
}

impl Default for EdgeTabConfig {
    fn default() -> Self {
        Self {
            name: "Tab".into(),
            icon: "dashboard".into(),
            panels: Vec::new(),
            layout: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EdgeLineConfig {
    pub enabled: bool,
    pub minimal: bool,
    pub edge: ScreenEdge,
    pub pos: f32,
    pub length: i32,
    pub peek: bool,
    pub close_on_leave: bool,
    pub close_delay: i32,
    pub active_tab: usize,
    pub known: Vec<String>,
    pub tabs: Vec<EdgeTabConfig>,
}

impl Default for EdgeLineConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            minimal: false,
            edge: ScreenEdge::Bottom,
            pos: 0.5,
            length: 120,
            peek: true,
            close_on_leave: true,
            close_delay: 900,
            active_tab: 0,
            known: Vec::new(),
            tabs: vec![
                EdgeTabConfig {
                    name: "Overview".into(),
                    icon: "dashboard".into(),
                    panels: vec!["workspaces".into(), "calendar".into(), "notifications".into()],
                    layout: None,
                },
                EdgeTabConfig {
                    name: "Connect".into(),
                    icon: "wifi".into(),
                    panels: vec!["wifi".into(), "bluetooth".into(), "dns".into(), "vpn".into()],
                    layout: None,
                },
                EdgeTabConfig {
                    name: "Listen".into(),
                    icon: "music_note".into(),
                    panels: vec!["media".into(), "sound".into()],
                    layout: None,
                },
                EdgeTabConfig {
                    name: "System".into(),
                    icon: "monitor_heart".into(),
                    panels: vec!["system".into(), "tray".into(), "commands".into()],
                    layout: None,
                },
                EdgeTabConfig {
                    name: "Notes".into(),
                    icon: "edit_note".into(),
                    panels: vec!["notes".into()],
                    layout: None,
                },
            ],
        }
    }
}

pub fn panel_guess_size(id: &str) -> (i32, i32) {
    match id {
        "workspaces" => (316, 176),
        "calendar" => (296, 330),
        "media" => (316, 176),
        "wifi" => (304, 330),
        "bluetooth" => (296, 196),
        "dns" => (304, 400),
        "vpn" => (304, 200),
        "sound" => (316, 124),
        "system" => (316, 290),
        "notes" => (300, 200),
        "notifications" => (336, 300),
        "tray" => (244, 96),
        "commands" => (316, 250),
        _ => (280, 180),
    }
}

/// Exhaustive order-preserving collage partition minimizing area waste and overflow (`EdgeLineView.qml`).
#[derive(Debug, Clone)]
pub struct BentoBox {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub fn compute_bento(panels: &[String], max_w: i32, max_h: i32, flat: bool, gap: i32) -> (i32, i32, Vec<BentoBox>) {
    if panels.is_empty() {
        return (0, 0, Vec::new());
    }
    #[derive(Clone)]
    struct Node {
        w: i32,
        h: i32,
        boxes: Vec<BentoBox>,
    }

    fn solve(panels: &[String], max_w: i32, max_h: i32, flat: bool, gap: i32) -> Vec<Node> {
        if panels.len() == 1 {
            let (w, h) = panel_guess_size(&panels[0]);
            return vec![Node {
                w,
                h,
                boxes: vec![BentoBox {
                    id: panels[0].clone(),
                    x: 0,
                    y: 0,
                    w,
                    h,
                }],
            }];
        }
        let mut results = Vec::new();
        for split in 1..panels.len() {
            let left = solve(&panels[..split], max_w, max_h, flat, gap);
            let right = solve(&panels[split..], max_w, max_h, flat, gap);
            for a in &left {
                for b in &right {
                    // Horizontal (side by side)
                    let rw = a.w + gap + b.w;
                    let rh = a.h.max(b.h);
                    let mut r_boxes = a.boxes.clone();
                    for bx in &b.boxes {
                        let mut nb = bx.clone();
                        nb.x += a.w + gap;
                        r_boxes.push(nb);
                    }
                    results.push(Node { w: rw, h: rh, boxes: r_boxes });

                    // Vertical (stacked)
                    let cw = a.w.max(b.w);
                    let ch = a.h + gap + b.h;
                    let mut c_boxes = a.boxes.clone();
                    for bx in &b.boxes {
                        let mut nb = bx.clone();
                        nb.y += a.h + gap;
                        c_boxes.push(nb);
                    }
                    results.push(Node { w: cw, h: ch, boxes: c_boxes });
                }
            }
        }
        // Keep only best ~8 Pareto/lowest-cost nodes so N<=5 stays instant
        results.sort_by_key(|n| {
            let over = ((n.w - max_w).max(0) + (n.h - max_h).max(0)) as i64;
            let area: i64 = n.boxes.iter().map(|b| b.w as i64 * b.h as i64).sum();
            let waste = n.w as i64 * n.h as i64 - area;
            let aspect = if flat { n.h as i64 } else { n.w as i64 };
            over * 1_000_000 + waste + aspect * 200
        });
        results.truncate(8);
        results
    }

    let best = solve(panels, max_w, max_h, flat, gap);
    if let Some(top) = best.into_iter().next() {
        (top.w, top.h, top.boxes)
    } else {
        (0, 0, Vec::new())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OpeningConfig {
    pub launcher: String, // "hover" | "click"
    pub notes: String,
    pub github: String,
    pub bar: String,
    pub bar_delay: i32,
    pub close_on_leave: bool,
    pub close_delay: i32,
}

impl Default for OpeningConfig {
    fn default() -> Self {
        Self {
            launcher: "hover".into(),
            notes: "click".into(),
            github: "hover".into(),
            bar: "click".into(),
            bar_delay: 300,
            close_on_leave: true,
            close_delay: 600,
        }
    }
}

impl OpeningConfig {
    pub fn clamp(&mut self) {
        self.bar_delay = self.bar_delay.clamp(0, 1500);
        self.close_delay = self.close_delay.clamp(150, 3000);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DesktopThemeConfig {
    pub applied_theme: String,
    pub last_theme: String,
    pub match_lock: bool,
    pub screen_effect: String, // "off" | "subtle" | "strong"
    pub theme: String,
}

impl Default for DesktopThemeConfig {
    fn default() -> Self {
        Self {
            applied_theme: "xianxia".into(),
            last_theme: "xianxia".into(),
            match_lock: true,
            screen_effect: "subtle".into(),
            theme: "xianxia".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetPos {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopWidgetsConfig {
    pub on: HashMap<String, bool>,
    pub positions: HashMap<String, WidgetPos>,
}

impl Default for DesktopWidgetsConfig {
    fn default() -> Self {
        let mut on = HashMap::new();
        for id in ["clock", "music", "sysmon", "quote", "lyrics"] {
            on.insert(id.into(), true);
        }
        let mut positions = HashMap::new();
        positions.insert("clock".into(), WidgetPos { x: 0.0258, y: 0.0603 });
        positions.insert("lyrics".into(), WidgetPos { x: 0.5, y: 0.94 });
        positions.insert("music".into(), WidgetPos { x: 0.9419, y: 0.0607 });
        positions.insert("quote".into(), WidgetPos { x: 0.0258, y: 0.755 });
        positions.insert("sysmon".into(), WidgetPos { x: 0.9274, y: 0.7614 });
        Self { on, positions }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CavaWidgetConfig {
    pub enabled: bool,
    pub pos_x: i32,
    pub pos_y: i32,
    pub box_width: i32,
    pub box_height: i32,
    pub skew: f32,
    pub rotation: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub accent_color: String,
    pub orientation: i32,
    pub style: i32,
    pub flip: i32,
    pub bezier_enabled: bool,
    pub bezier_fit: bool,
    pub bezier_y0: f32,
    pub bezier_y1: f32,
    pub bezier_y2: f32,
    pub bezier_y3: f32,
}

impl Default for CavaWidgetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            pos_x: 84,
            pos_y: 520,
            box_width: 207,
            box_height: 174,
            skew: 0.0135,
            rotation: 0.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            accent_color: String::new(),
            orientation: 0,
            style: 0,
            flip: 0,
            bezier_enabled: true,
            bezier_fit: false,
            bezier_y0: 0.0,
            bezier_y1: 0.0,
            bezier_y2: 0.0,
            bezier_y3: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LockScreenConfig {
    pub active: Vec<String>,
    pub shuffle: bool,
    pub last: String,
}

impl Default for LockScreenConfig {
    fn default() -> Self {
        Self {
            active: vec!["arcade".into()],
            shuffle: false,
            last: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotificationsConfig {
    pub dnd: bool,
    pub toast_seconds: i32,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            dnd: false,
            toast_seconds: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NightLightConfig {
    pub enabled: bool,
    pub temperature: i32,
}

impl Default for NightLightConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            temperature: 4500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenRecordConfig {
    pub sound: bool,
}

impl Default for ScreenRecordConfig {
    fn default() -> Self {
        Self { sound: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PanoramaConfig {
    pub switching: String, // "panorama" | "windows" | "off"
    pub transitions: bool,
    pub gestures: bool,
    pub view: String, // "panorama" | "grid"
    pub duration: i32,
    pub curve: f32,
    pub depth: f32,
}

impl Default for PanoramaConfig {
    fn default() -> Self {
        Self {
            switching: "panorama".into(),
            transitions: true,
            gestures: true,
            view: "panorama".into(),
            duration: 650,
            curve: 1.0,
            depth: 0.45,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub style: String, // "dial" | "trie" | "catalogue"
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            style: "trie".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WindowLookConfig {
    pub overrides: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DnsConfig {
    pub labels: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinnedIpcCommand {
    pub target: String,
    #[serde(rename = "fn")]
    pub func: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EdgeCommandsConfig {
    pub commands: Vec<PinnedIpcCommand>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WallpaperFavoritesConfig {
    pub favorites: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GithubConfig {
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LyricsConfig {
    pub sp_dc: String,
}

/// Bar color computation matching `BarSettings.qml` exact contrast checks.
#[derive(Debug, Clone, Copy)]
pub struct BarResolvedPalette {
    pub fill: Rgba,
    pub group: Rgba,
    pub ink: Rgba,
    pub outline: Rgba,
    pub wash: Rgba,
    pub divider: Rgba,
    pub glyph: Rgba,
    pub lit: Rgba,
    pub highlight: Rgba,
}

pub fn resolve_bar_palette(
    colors: &crate::color::Colors,
    theme_accent: Rgba,
    settings: &BarSettingsConfig,
) -> BarResolvedPalette {
    let base_fill = if settings.color_mode == "custom" {
        Rgba::from_hex_or(&settings.custom_color, colors.role("surface_container"))
    } else {
        match settings.tone.as_str() {
            "deep" => colors.role("surface_container_lowest"),
            "raised" => colors.role("surface_container_high"),
            "primary" => colors.role("primary_container"),
            "secondary" => colors.role("secondary_container"),
            "tertiary" => colors.role("tertiary_container"),
            "vivid" => colors.role("primary"),
            _ => colors.role("surface_container"),
        }
    };

    let alpha = (1.0 - settings.transparency).clamp(0.0, 1.0);
    let fill = base_fill.set_alpha(alpha);
    let auto_ink = if base_fill.relative_luminance() > 0.35 {
        Rgba::from_rgb_u8(20, 20, 24)
    } else {
        colors.role("on_surface")
    };

    let ink = if settings.text_mode == "custom" {
        Rgba::from_hex_or(&settings.custom_text, auto_ink)
    } else {
        match settings.text_tone.as_str() {
            "primary" => colors.role("primary"),
            "secondary" => colors.role("secondary"),
            "tertiary" => colors.role("tertiary"),
            _ => auto_ink,
        }
    };

    let group = base_fill.tint(ink.with_alpha(0.08)).set_alpha(alpha);
    let glyph = if theme_accent.wcag_contrast(base_fill) >= 3.0 {
        theme_accent
    } else if colors.role("primary").wcag_contrast(base_fill) >= 3.0 {
        colors.role("primary")
    } else {
        ink.with_alpha(0.7)
    };
    let highlight = if colors.role("primary").wcag_contrast(base_fill) >= 2.6 {
        colors.role("primary")
    } else {
        ink
    };

    BarResolvedPalette {
        fill,
        group,
        ink,
        outline: ink.with_alpha(0.30),
        wash: ink.with_alpha(0.10),
        divider: ink.with_alpha(0.24),
        glyph,
        lit: glyph.with_alpha(0.22),
        highlight,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bento_packs_overview_cleanly() {
        let panels = vec![
            "workspaces".to_string(),
            "calendar".to_string(),
            "notifications".to_string(),
        ];
        let (w, h, boxes) = compute_bento(&panels, 1200, 600, true, 12);
        assert_eq!(boxes.len(), 3);
        assert!(w <= 1200 && h <= 600);
    }
}
