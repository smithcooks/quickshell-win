//! Unified reactive shell state, configuration persistence, OS telemetry polls,
//! panel visibility/lazy-loading lifecycle, and IPC dispatcher.

use crate::kit::theme_chrome;
use qs_core::app_registry::{AppEntry, AppRegistry, AppUsage};
use qs_core::app_trie::AppTrie;
use qs_core::color::{Colors, Rgba};
use qs_core::config::{
    load_json_or_default, save_json, BarLayoutConfig, BarSettingsConfig, BarStyle,
    CavaWidgetConfig, DesktopThemeConfig, DesktopWidgetsConfig, DnsConfig, EdgeCommandsConfig,
    EdgeLineConfig, GithubConfig, LauncherConfig, LockScreenConfig, LyricsConfig, NightLightConfig,
    NotificationsConfig, OpeningConfig, PanoramaConfig, PinnedIpcCommand, SchemeConfig, ScreenEdge,
    ScreenRecordConfig, SettingsConfig, WallpaperFavoritesConfig, WindowLookConfig,
    WorkspaceDiscConfig,
};
use qs_core::ipc::{IpcRequest, IpcResponse};
use qs_core::paths::AppPaths;
use qs_core::pet::PetState;
use qs_core::stores::{
    load_emojis, load_kaomoji, CalendarNotesStore, EmojiEntry, KaomojiGroup, LockStats,
    NotepadStore, NotesStore,
};
use qs_services::aikira::AikiraDb;
use qs_services::anime::{AnimeLibrary, AnimeSummary};
use qs_services::github::GithubHeatmap;
use qs_services::manga::{MangaLibrary, MangaSummary};
use qs_services::novel::{NovelLibrary, NovelSummary};
use qs_services::ollama::OllamaModel;
use qs_services::palette_worker::WallpaperPalette;
use qs_services::wallhaven::WallhavenWallpaper;
use qs_services::ServiceHub;
use qs_sys::audio::{AudioController, AudioState};
use qs_sys::cava::{CavaConfig, CavaEngine, CavaSnapshot};
use qs_sys::clipboard::ClipboardWatcher;
use qs_sys::compositor::{
    enumerate_workspace_windows, focus_window, switch_virtual_desktop, virtual_desktop_state,
    windows_system_wallpaper, WindowInfo,
};
use qs_sys::display::{BrightnessController, NightLightController, RadioController};
use qs_sys::input_power::{
    execute_power_action, list_notifications, PowerAction, ScreenRecorder, SystemNotification,
    WingetPackage,
};
use qs_sys::media::{MediaController, MediaSessionInfo, SyncedLyrics};
use qs_sys::network::{BluetoothDeviceInfo, NetThroughput, ThroughputTracker, WifiNetwork};
use qs_sys::system::{
    active_power_profile, read_battery, set_power_profile, BatteryStatus, PowerProfile,
    SystemMonitor, SystemVitals,
};
use qs_render::Rect;
use qs_themes::lore::DateTime;
use qs_themes::{accent2_of, accent_of, ThemeId};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    Launcher,
    ControlCenter,
    NetworkWifi,
    NetworkBluetooth,
    Media,
    Calendar,
    System,
    Updates,
    Customizer,
    Wallpaper,
    ThemesDesktop,
    ThemesWidgets,
    ThemesLock,
    Clipboard,
    Notepad,
    Notes,
    PowerMenu,
    LockScreen,
    Keybinds,
    AvatarPicker,
    PetHub,
    Github,
    Panorama,
    Expose,
    WindowSwitcher,
    ScreenshotEditor,
    SharePicker,
    Anime,
    Manga,
    Novel,
    Ollama,
    Aikira,
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub critical: bool,
    pub created: Instant,
    pub duration_secs: f32,
}

#[derive(Debug, Clone)]
pub struct ClipboardHistoryItem {
    pub id: u64,
    pub text: Option<String>,
    pub width: u32,
    pub height: u32,
    pub bgra: Option<Vec<u8>>,
    pub timestamp: u64,
}

#[derive(Debug, Clone)]
pub enum ShellAction {
    TogglePanel(PanelId),
    OpenPanel(PanelId),
    ClosePanel(PanelId),
    CloseAllPopouts,
    LaunchApp { app: AppEntry, action_exec: Option<String> },
    RunShellCommand { command: String, hold_terminal: bool },
    SetWallpaper(PathBuf),
    SwitchTheme(ThemeId),
    SetVolume(f32),
    ToggleMute,
    SetAudioSink(String),
    SetBrightness(u8),
    ToggleNightLight,
    SetNightLightTemp(u32),
    ToggleAirplane,
    CyclePowerProfile,
    ExecutePower(PowerAction),
    ToggleRecord,
    TakeScreenshotRegion,
    TakeScreenshotFull,
    CopyText(String),
    SetBarEdge(ScreenEdge),
    SetBarStyle(BarStyle),
    FocusWindow(isize),
    MinimizeWindow(isize),
    CloseWindow(isize),
    GoToWorkspace(usize),
    Notify { title: String, body: String, critical: bool },
    SaveAllConfigs,
    SaveDesktopWidgets,
    SaveBarSettings,
    SaveBarLayout,
    SaveEdgeLine,
    SaveWorkspaceDisc,
    SavePet,
    SaveNotes,
    SaveNotepad,
    SaveCalendarNotes,
    OpenCustomizerAt(String),
    ShowOsdVolume(f32),
    ShowOsdBrightness(u8),
    RunIpc(IpcRequest),
    QuitDaemon,
}

pub struct ShellState {
    pub paths: AppPaths,
    pub services: ServiceHub,
    pub colors: Colors,
    pub settings: SettingsConfig,
    pub scheme: SchemeConfig,
    pub bar_layout: BarLayoutConfig,
    pub bar_settings: BarSettingsConfig,
    pub disc_config: WorkspaceDiscConfig,
    pub edge_line: EdgeLineConfig,
    pub opening: OpeningConfig,
    pub desktop_theme: DesktopThemeConfig,
    pub desktop_widgets: DesktopWidgetsConfig,
    pub cava_config: CavaWidgetConfig,
    pub lock_config: LockScreenConfig,
    pub notifications_cfg: NotificationsConfig,
    pub night_light_cfg: NightLightConfig,
    pub screen_record_cfg: ScreenRecordConfig,
    pub panorama_cfg: PanoramaConfig,
    pub window_look: WindowLookConfig,
    pub launcher_cfg: LauncherConfig,
    pub dns_cfg: DnsConfig,
    pub edge_commands: EdgeCommandsConfig,
    pub wallpaper_favorites: WallpaperFavoritesConfig,
    pub github_cfg: GithubConfig,
    pub lyrics_cfg: LyricsConfig,

    // User data stores
    pub app_registry: AppRegistry,
    pub app_trie: AppTrie,
    pub pet: PetState,
    pub notes: NotesStore,
    pub notepad: NotepadStore,
    pub calendar_notes: CalendarNotesStore,
    pub lock_stats: LockStats,
    pub emojis: Vec<EmojiEntry>,
    pub kaomoji: Vec<KaomojiGroup>,

    // Live OS controllers & snapshots
    pub sys_mon: SystemMonitor,
    pub vitals: SystemVitals,
    pub cpu_history: VecDeque<f32>,
    pub battery: BatteryStatus,
    pub power_profile: PowerProfile,
    pub audio_ctrl: AudioController,
    pub audio: AudioState,
    pub brightness_ctrl: BrightnessController,
    pub brightness: u8,
    pub night_light_ctrl: NightLightController,
    pub airplane_mode: bool,
    pub media: Option<MediaSessionInfo>,
    pub lyrics: Option<SyncedLyrics>,
    pub cava_engine: Option<CavaEngine>,
    pub cava_snapshot: CavaSnapshot,
    pub cava_vis_enabled: bool,
    pub cava_edit_mode: bool,
    pub wifi_networks: Vec<WifiNetwork>,
    pub bt_devices: Vec<BluetoothDeviceInfo>,
    pub throughput_tracker: ThroughputTracker,
    pub throughput: NetThroughput,
    pub rx_history: VecDeque<f32>,
    pub tx_history: VecDeque<f32>,
    pub windows: Vec<WindowInfo>,
    pub current_workspace: usize,
    pub clipboard_watcher: ClipboardWatcher,
    pub clipboard_history: Vec<ClipboardHistoryItem>,
    pub winget_updates: Vec<WingetPackage>,
    pub screen_recorder: ScreenRecorder,
    pub recording_active: bool,
    pub recording_started: Option<Instant>,
    pub system_notifications: Vec<SystemNotification>,
    pub toasts: Vec<ToastItem>,
    pub dad_joke: String,
    pub github_heatmap: Option<GithubHeatmap>,

    // Wallpapers & readers & AI cached state
    pub local_wallpapers: Vec<PathBuf>,
    pub wallpaper_palettes: HashMap<String, WallpaperPalette>,
    pub wallhaven_results: Vec<WallhavenWallpaper>,
    pub anime_results: Vec<AnimeSummary>,
    pub anime_library: AnimeLibrary,
    pub manga_results: Vec<MangaSummary>,
    pub manga_library: MangaLibrary,
    pub novel_results: Vec<NovelSummary>,
    pub novel_library: NovelLibrary,
    pub ollama_models: Vec<OllamaModel>,
    pub aikira_db: AikiraDb,

    // Panel visibility & animations
    pub open_panels: HashMap<PanelId, bool>,
    pub panel_last_closed: HashMap<PanelId, Instant>,
    pub osd_visible_until: Option<Instant>,
    pub osd_kind: &'static str, // "volume" | "brightness"
    pub customizer_chapter: String,
    pub edge_line_open: bool,
    pub edge_line_peek: bool,
    pub pet_bubble_text: String,
    pub pet_bubble_until: Option<Instant>,
    pub active_screenshot_path: Option<PathBuf>,

    // Timing & actions
    pub bar_reserved_rect: Option<Rect>,
    pub actions: Vec<ShellAction>,
    winget_rx: Option<Receiver<Vec<WingetPackage>>>,
    github_rx: Option<Receiver<Result<GithubHeatmap, String>>>,
    last_fast_poll: Instant,
    last_slow_poll: Instant,
    last_wifi_poll: Instant,
    last_os_workspace: usize,
    next_id: u64,
    pub screen_w: f32,
    pub screen_h: f32,
    pub ui_scale: f32,
    pub now_local: DateTime,
    pub quit_requested: bool,
}

impl ShellState {
    pub fn new(screen_w: f32, screen_h: f32) -> Self {
        let paths = AppPaths::resolve();
        let _ = paths.ensure_all();
        let services = ServiceHub::new(paths.clone()).expect("ServiceHub initialization");

        let mut colors: Colors = load_json_or_default(&paths.colors_file());
        let settings: SettingsConfig = load_json_or_default(&paths.cache_dir.join("settings.json"));
        let mut scheme: SchemeConfig = load_json_or_default(&paths.config_dir.join("palette.json"));
        scheme.clamp();
        let mut bar_layout: BarLayoutConfig =
            load_json_or_default(&paths.config_dir.join("barlayout.json"));
        bar_layout.ensure_settings();
        let mut bar_settings: BarSettingsConfig =
            load_json_or_default(&paths.config_dir.join("barsettings.json"));
        bar_settings.clamp();
        let mut disc_config: WorkspaceDiscConfig =
            load_json_or_default(&paths.config_dir.join("config").join("workspacedisc.json"));
        disc_config.clamp();
        let edge_line: EdgeLineConfig =
            load_json_or_default(&paths.config_dir.join("edgeline.json"));
        let mut opening: OpeningConfig =
            load_json_or_default(&paths.config_dir.join("opening.json"));
        opening.clamp();
        let desktop_theme: DesktopThemeConfig =
            load_json_or_default(&paths.config_dir.join("desktoptheme.json"));
        let desktop_widgets: DesktopWidgetsConfig =
            load_json_or_default(&paths.config_dir.join("desktopwidgets.json"));
        let cava_config: CavaWidgetConfig =
            load_json_or_default(&paths.config_dir.join("cavawidget.json"));
        let lock_config: LockScreenConfig =
            load_json_or_default(&paths.config_dir.join("lockscreen.json"));
        let notifications_cfg: NotificationsConfig =
            load_json_or_default(&paths.config_dir.join("notifications.json"));
        let night_light_cfg: NightLightConfig =
            load_json_or_default(&paths.config_dir.join("nightlight.json"));
        let screen_record_cfg: ScreenRecordConfig =
            load_json_or_default(&paths.config_dir.join("screenrecord.json"));
        let panorama_cfg: PanoramaConfig =
            load_json_or_default(&paths.config_dir.join("panorama.json"));
        let window_look: WindowLookConfig =
            load_json_or_default(&paths.config_dir.join("windowlook.json"));
        let launcher_cfg: LauncherConfig =
            load_json_or_default(&paths.config_dir.join("launcher.json"));
        let dns_cfg: DnsConfig = load_json_or_default(&paths.config_dir.join("dns.json"));
        let edge_commands: EdgeCommandsConfig =
            load_json_or_default(&paths.config_dir.join("edgecommands.json"));
        let wallpaper_favorites: WallpaperFavoritesConfig =
            load_json_or_default(&paths.cache_dir.join("wallpaper-favorites.json"));
        let github_cfg: GithubConfig = load_json_or_default(&paths.data_dir.join("github.json"));
        let lyrics_cfg: LyricsConfig =
            load_json_or_default(&paths.config_dir.join("lyrics.json"));

        let usage = AppUsage::load(&paths.cache_dir.join("appusage.json"));
        let app_registry = AppRegistry::scan_windows(usage);
        let weights: Vec<f32> = app_registry
            .apps
            .iter()
            .map(|a| 1.0 + app_registry.usage.lift(&a.id) / 40.0)
            .collect();
        let app_trie = AppTrie::build(app_registry.apps.clone(), weights);

        let pet: PetState = load_json_or_default(&paths.config_dir.join("pet.json"));
        let notes: NotesStore = load_json_or_default(&paths.config_dir.join("notes.json"));
        let notepad: NotepadStore = load_json_or_default(&paths.config_dir.join("notepad.json"));
        let calendar_notes: CalendarNotesStore =
            load_json_or_default(&paths.config_dir.join("calendar_notes.json"));
        let lock_stats = LockStats::load(&paths.cache_dir.join("lockstats.json"));

        let emojis = Vec::new();
        let kaomoji = Vec::new();

        let mut sys_mon = SystemMonitor::new();
        let vitals = sys_mon.sample();
        let battery = read_battery();
        let power_profile = active_power_profile().unwrap_or(PowerProfile::Balanced);
        let mut audio_ctrl = AudioController::new();
        let audio = audio_ctrl.get_state().unwrap_or_default();
        let brightness_ctrl = BrightnessController::new();
        let brightness = brightness_ctrl.get_brightness().unwrap_or(80);
        let mut night_light_ctrl = NightLightController::new();
        if night_light_cfg.enabled {
            let _ = night_light_ctrl.set_temperature(night_light_cfg.temperature as u32);
            let _ = night_light_ctrl.set_enabled(true);
        }

        let anime_library = AnimeLibrary::load(&services.anime_library_path());
        let manga_library = MangaLibrary::load(&services.manga_library_path());
        let novel_library = NovelLibrary::load(&services.novel_library_path());
        let aikira_db = services.aikira.snapshot().unwrap_or_default();

        let wp_dir = paths.expand_tilde(&settings.wallpaper_dir);
        let mut local_wallpapers = scan_local_wallpapers(&wp_dir);
        let ptr_file = paths.current_wallpaper_pointer();
        if !ptr_file.is_file() || std::fs::read_to_string(&ptr_file).is_ok_and(|s| s.trim().is_empty()) {
            if let Some(sys_wp) = windows_system_wallpaper() {
                if !local_wallpapers.contains(&sys_wp) {
                    local_wallpapers.push(sys_wp.clone());
                }
                let _ = std::fs::write(&ptr_file, sys_wp.to_string_lossy().as_bytes());
                if !paths.colors_file().is_file() {
                    if let Ok(pal) = services.palette_worker.extract_sync(
                        &sys_wp,
                        qs_services::palette_worker::PaletteRequestSpec {
                            mode: scheme.mode,
                            scheme: scheme.scheme,
                            contrast: scheme.contrast,
                        },
                    ) {
                        colors = pal.colors;
                        let _ = save_json(&paths.colors_file(), &colors);
                    }
                }
            }
        }

        let mut cpu_history = VecDeque::with_capacity(48);
        cpu_history.push_back(vitals.cpu_percent);
        let cava_engine = if cava_config.enabled {
            Some(CavaEngine::start(CavaConfig::default()))
        } else {
            None
        };

        let dad_joke = services
            .dadjoke
            .pick_fallback()
            .map(|q| q.text)
            .unwrap_or_else(|_| "Ready on Windows 10.".into());

        let vds = virtual_desktop_state();
        if (disc_config.work_space_amount as usize) < vds.count {
            disc_config.work_space_amount = vds.count.min(10) as i32;
        }
        let current_workspace = vds
            .active_index
            .min(disc_config.work_space_amount.max(1) as usize - 1);
        let windows = enumerate_workspace_windows();

        Self {
            paths,
            services,
            colors,
            settings,
            scheme,
            bar_layout,
            bar_settings,
            disc_config,
            edge_line,
            opening,
            desktop_theme,
            desktop_widgets,
            cava_config,
            lock_config,
            notifications_cfg,
            night_light_cfg,
            screen_record_cfg,
            panorama_cfg,
            window_look,
            launcher_cfg,
            dns_cfg,
            edge_commands,
            wallpaper_favorites,
            github_cfg,
            lyrics_cfg,
            app_registry,
            app_trie,
            pet,
            notes,
            notepad,
            calendar_notes,
            lock_stats,
            emojis,
            kaomoji,
            sys_mon,
            vitals,
            cpu_history,
            battery,
            power_profile,
            audio_ctrl,
            audio,
            brightness_ctrl,
            brightness,
            night_light_ctrl,
            airplane_mode: RadioController::is_airplane_mode(),
            media: MediaController::current_session(false).ok().flatten(),
            lyrics: None,
            cava_engine,
            cava_snapshot: CavaSnapshot::default(),
            cava_vis_enabled: false,
            cava_edit_mode: false,
            wifi_networks: Vec::new(),
            bt_devices: Vec::new(),
            throughput_tracker: ThroughputTracker::new(),
            throughput: NetThroughput::default(),
            rx_history: VecDeque::with_capacity(60),
            tx_history: VecDeque::with_capacity(60),
            windows,
            current_workspace,
            clipboard_watcher: ClipboardWatcher::new(),
            clipboard_history: Vec::new(),
            winget_updates: Vec::new(),
            screen_recorder: ScreenRecorder::new(),
            recording_active: false,
            recording_started: None,
            system_notifications: Vec::new(),
            toasts: Vec::new(),
            dad_joke,
            github_heatmap: None,
            local_wallpapers,
            wallpaper_palettes: HashMap::new(),
            wallhaven_results: Vec::new(),
            anime_results: Vec::new(),
            anime_library,
            manga_results: Vec::new(),
            manga_library,
            novel_results: Vec::new(),
            novel_library,
            ollama_models: Vec::new(),
            aikira_db,
            open_panels: HashMap::new(),
            panel_last_closed: HashMap::new(),
            osd_visible_until: None,
            osd_kind: "volume",
            customizer_chapter: String::new(),
            edge_line_open: false,
            edge_line_peek: false,
            pet_bubble_text: String::new(),
            pet_bubble_until: None,
            active_screenshot_path: None,
            bar_reserved_rect: None,
            actions: Vec::new(),
            winget_rx: None,
            github_rx: None,
            last_fast_poll: Instant::now(),
            last_slow_poll: Instant::now() - Duration::from_secs(60),
            last_wifi_poll: Instant::now() - Duration::from_secs(60),
            last_os_workspace: current_workspace,
            next_id: 1,
            screen_w,
            screen_h,
            ui_scale: 1.0,
            now_local: DateTime::now_local(),
            quit_requested: false,
        }
    }

    pub fn active_theme_id(&self) -> ThemeId {
        ThemeId::from_id_or_plain(&self.desktop_theme.theme)
    }

    pub fn ensure_clipboard_catalogs(&mut self) {
        if self.emojis.is_empty() {
            self.emojis = load_emojis(&self.paths.assets_dir.join("data").join("emoji.json"));
        }
        if self.kaomoji.is_empty() {
            self.kaomoji = load_kaomoji(&self.paths.assets_dir.join("data").join("kaomoji.json"));
        }
    }

    pub fn release_idle_caches(&mut self) {
        if !self.is_open(PanelId::Clipboard) && (!self.emojis.is_empty() || !self.kaomoji.is_empty())
        {
            self.emojis = Vec::new();
            self.kaomoji = Vec::new();
        }
    }

    pub fn active_accent(&self) -> Rgba {
        accent_of(self.active_theme_id(), &self.colors)
    }

    pub fn active_accent2(&self) -> Rgba {
        accent2_of(self.active_theme_id(), &self.colors)
    }

    pub fn active_chrome(&self, fill: Rgba, radius: f32) -> qs_render::FrameChrome {
        theme_chrome(self.active_theme_id(), &self.colors, fill, radius)
    }

    pub fn is_open(&self, id: PanelId) -> bool {
        self.open_panels.get(&id).copied().unwrap_or(false)
    }

    pub fn any_panel_open(&self) -> bool {
        self.open_panels.values().any(|&v| v) || self.edge_line_open
    }

    pub fn any_overlay_panel_open(&self) -> bool {
        self.open_panels.values().any(|&v| v)
    }

    pub fn set_panel_open(&mut self, id: PanelId, open: bool) {
        if open {
            // Mutually close incompatible full-screen overlays when opening another modal
            if matches!(
                id,
                PanelId::Launcher
                    | PanelId::Customizer
                    | PanelId::Wallpaper
                    | PanelId::PowerMenu
                    | PanelId::LockScreen
                    | PanelId::Keybinds
                    | PanelId::Panorama
            ) {
                for other in [
                    PanelId::Launcher,
                    PanelId::Customizer,
                    PanelId::Wallpaper,
                    PanelId::PowerMenu,
                    PanelId::LockScreen,
                    PanelId::Keybinds,
                    PanelId::Panorama,
                ] {
                    if other != id {
                        self.open_panels.insert(other, false);
                    }
                }
            }
            self.open_panels.insert(id, true);
        } else {
            self.open_panels.insert(id, false);
            self.panel_last_closed.insert(id, Instant::now());
        }
    }

    pub fn toggle_panel(&mut self, id: PanelId) {
        let cur = self.is_open(id);
        self.set_panel_open(id, !cur);
    }

    pub fn reserve_insets(&self) -> (f32, f32, f32, f32) {
        // Returns (top, bottom, left, right) px reserved by Bar/BarFrame
        if self.edge_line.enabled && self.edge_line.minimal {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let bar_size = 42.0 * self.ui_scale;
        let frame = if self.bar_settings.is_framed() {
            self.bar_settings.frame_width as f32 * self.ui_scale
        } else {
            0.0
        };
        if self.bar_settings.style != BarStyle::Floating {
            if let Some(r) = self.bar_reserved_rect {
                if r.w > 1.0 && r.h > 1.0 {
                    return match self.bar_layout.edge {
                        ScreenEdge::Top => (r.bottom().max(bar_size), frame, frame, frame),
                        ScreenEdge::Bottom => {
                            (frame, (self.screen_h - r.y).max(bar_size), frame, frame)
                        }
                        ScreenEdge::Left => (frame, frame, r.right().max(bar_size), frame),
                        ScreenEdge::Right => {
                            (frame, frame, frame, (self.screen_w - r.x).max(bar_size))
                        }
                    };
                }
            }
        }
        match self.bar_layout.edge {
            ScreenEdge::Top => (bar_size, frame, frame, frame),
            ScreenEdge::Bottom => (frame, bar_size, frame, frame),
            ScreenEdge::Left => (frame, frame, bar_size, frame),
            ScreenEdge::Right => (frame, frame, frame, bar_size),
        }
    }

    pub fn poll_tick(&mut self) -> bool {
        let mut dirty = false;
        let prev_min = (self.now_local.hour, self.now_local.minute);
        self.now_local = DateTime::now_local();
        if (self.now_local.hour, self.now_local.minute) != prev_min {
            dirty = true;
        }
        if let Some(eng) = &self.cava_engine {
            self.cava_snapshot = eng.snapshot();
        }
        if let Some(rx) = &self.winget_rx {
            if let Ok(pkgs) = rx.try_recv() {
                self.winget_updates = pkgs;
                self.winget_rx = None;
                dirty = true;
            }
        }
        if let Some(rx) = &self.github_rx {
            match rx.try_recv() {
                Ok(Ok(hm)) => {
                    self.github_heatmap = Some(hm);
                    self.github_rx = None;
                    dirty = true;
                }
                Ok(Err(e)) => {
                    self.github_rx = None;
                    self.push_toast("GitHub Refresh Failed", e, false);
                    dirty = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.github_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let fast_interval = if self.is_open(PanelId::System)
            || self.is_open(PanelId::Media)
            || self.edge_line_open
        {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(1000)
        };
        if self.last_fast_poll.elapsed() >= fast_interval {
            let prev_cpu = self.vitals.cpu_percent.round() as i32;
            let prev_mem = self.vitals.ram_used_mb / 64;
            let prev_bat = (self.battery.percentage, self.battery.charging, self.battery.ac_online);
            let prev_vol = (self.audio.volume.round() as i32, self.audio.muted);
            let prev_rec = self.recording_active;
            let prev_media_sig = self
                .media
                .as_ref()
                .map(|m| (m.title.clone(), m.artist.clone(), m.status, m.position_ms / 1000));

            self.last_fast_poll = Instant::now();
            self.vitals = self.sys_mon.sample();
            self.cpu_history.push_back(self.vitals.cpu_percent);
            while self.cpu_history.len() > 40 {
                self.cpu_history.pop_front();
            }
            self.battery = read_battery();
            if let Ok(tp) = self.throughput_tracker.sample() {
                self.rx_history.push_back(tp.rx_bytes_per_sec as f32);
                self.tx_history.push_back(tp.tx_bytes_per_sec as f32);
                while self.rx_history.len() > 60 {
                    self.rx_history.pop_front();
                }
                while self.tx_history.len() > 60 {
                    self.tx_history.pop_front();
                }
                self.throughput = tp;
            }
            if let Ok(st) = self.audio_ctrl.get_state() {
                self.audio = st;
            }
            if let Ok(sess) = MediaController::current_session(false) {
                self.media = sess;
            }
            let mut clip_changed = false;
            if let Some(ev) = self.clipboard_watcher.poll() {
                let id = self.next_id;
                self.next_id += 1;
                match ev.content {
                    qs_sys::clipboard::ClipboardContent::Text(txt) => {
                        if !txt.trim().is_empty() {
                            clip_changed = true;
                            self.clipboard_history.insert(
                                0,
                                ClipboardHistoryItem {
                                    id,
                                    text: Some(txt),
                                    width: 0,
                                    height: 0,
                                    bgra: None,
                                    timestamp: qs_core::pet::now_ms(),
                                },
                            );
                        }
                    }
                    qs_sys::clipboard::ClipboardContent::Image(img) => {
                        clip_changed = true;
                        self.clipboard_history.insert(
                            0,
                            ClipboardHistoryItem {
                                id,
                                text: None,
                                width: img.width,
                                height: img.height,
                                bgra: Some(img.bgra),
                                timestamp: qs_core::pet::now_ms(),
                            },
                        );
                    }
                    qs_sys::clipboard::ClipboardContent::Empty => {}
                }
                self.clipboard_history.truncate(50);
            }
            self.recording_active = self.screen_recorder.is_recording();

            let cur_media_sig = self
                .media
                .as_ref()
                .map(|m| (m.title.clone(), m.artist.clone(), m.status, m.position_ms / 1000));
            let sysmon_changed = (self.vitals.cpu_percent.round() as i32) != prev_cpu
                || (self.vitals.ram_used_mb / 64) != prev_mem;
            let live_panel = self.is_open(PanelId::System)
                || self.is_open(PanelId::Media)
                || self.edge_line_open
                || self.desktop_widgets.on.get("sysmon").copied().unwrap_or(true);
            if (live_panel && sysmon_changed)
                || (self.battery.percentage, self.battery.charging, self.battery.ac_online) != prev_bat
                || (self.audio.volume.round() as i32, self.audio.muted) != prev_vol
                || self.recording_active != prev_rec
                || cur_media_sig != prev_media_sig
                || clip_changed
            {
                dirty = true;
            }
        }

        if self.last_slow_poll.elapsed() >= Duration::from_secs(3) {
            self.last_slow_poll = Instant::now();
            let prev_win_count = self.windows.len();
            let prev_ws = self.current_workspace;
            let prev_notifs = self.system_notifications.len();
            self.windows = enumerate_workspace_windows();
            let vds = virtual_desktop_state();
            if vds.active_index != self.last_os_workspace {
                self.last_os_workspace = vds.active_index;
                self.current_workspace = vds
                    .active_index
                    .min(self.disc_config.work_space_amount.max(1) as usize - 1);
            }
            if let Ok(notifs) = list_notifications() {
                self.system_notifications = notifs;
            }
            if self.windows.len() != prev_win_count
                || self.current_workspace != prev_ws
                || self.system_notifications.len() != prev_notifs
            {
                dirty = true;
            }
        }

        if (self.is_open(PanelId::NetworkWifi) || self.edge_line_open)
            && self.last_wifi_poll.elapsed() >= Duration::from_secs(5)
        {
            dirty = true;
            self.last_wifi_poll = Instant::now();
            if let Ok(ifaces) = qs_sys::network::WifiManager::list_interfaces() {
                if let Some(first) = ifaces.first() {
                    if let Ok(nets) = qs_sys::network::WifiManager::list_networks(&first.guid) {
                        self.wifi_networks = nets;
                    }
                }
            }
            if let Ok(devs) = qs_sys::network::BluetoothManager::list_devices(false) {
                self.bt_devices = devs;
            }
        }

        // Expire toasts & OSD & pet bubble
        let now = Instant::now();
        let before_toasts = self.toasts.len();
        self.toasts
            .retain(|t| now.duration_since(t.created).as_secs_f32() < t.duration_secs);
        if self.toasts.len() != before_toasts {
            dirty = true;
        }
        if self.osd_visible_until.is_some_and(|u| now >= u) {
            self.osd_visible_until = None;
            dirty = true;
        }
        if self.pet_bubble_until.is_some_and(|u| now >= u) {
            self.pet_bubble_until = None;
            self.pet_bubble_text.clear();
            dirty = true;
        }
        dirty
    }

    pub fn push_toast(&mut self, title: impl Into<String>, body: impl Into<String>, critical: bool) {
        if self.notifications_cfg.dnd && !critical {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.toasts.insert(
            0,
            ToastItem {
                id,
                title: title.into(),
                body: body.into(),
                critical,
                created: Instant::now(),
                duration_secs: self.notifications_cfg.toast_seconds.clamp(2, 60) as f32,
            },
        );
        self.toasts.truncate(6);
    }

    pub fn process_actions(&mut self) {
        let actions = std::mem::take(&mut self.actions);
        for action in actions {
            match action {
                ShellAction::TogglePanel(p) => self.toggle_panel(p),
                ShellAction::OpenPanel(p) => self.set_panel_open(p, true),
                ShellAction::ClosePanel(p) => self.set_panel_open(p, false),
                ShellAction::CloseAllPopouts => {
                    for v in self.open_panels.values_mut() {
                        *v = false;
                    }
                    self.edge_line_open = false;
                }
                ShellAction::LaunchApp { app, action_exec } => {
                    self.app_registry.usage.record_launch(&app.id);
                    let _ = self
                        .app_registry
                        .usage
                        .save(&self.paths.cache_dir.join("appusage.json"));
                    let target = action_exec.as_deref().unwrap_or(&app.exec);
                    launch_windows_app(target, &app.workdir, app.terminal);
                }
                ShellAction::RunShellCommand {
                    command,
                    hold_terminal,
                } => {
                    run_windows_command(&command, hold_terminal);
                }
                ShellAction::SetWallpaper(path) => {
                    let _ = std::fs::write(
                        self.paths.current_wallpaper_pointer(),
                        path.to_string_lossy().as_bytes(),
                    );
                    if let Ok(pal) = self.services.palette_worker.extract_sync(
                        &path,
                        qs_services::palette_worker::PaletteRequestSpec {
                            mode: self.scheme.mode,
                            scheme: self.scheme.scheme,
                            contrast: self.scheme.contrast,
                        },
                    ) {
                        self.colors = pal.colors;
                        let _ = save_json(&self.paths.colors_file(), &self.colors);
                    }
                }
                ShellAction::SwitchTheme(t) => {
                    self.desktop_theme.theme = t.id().to_string();
                    if t.is_enabled() {
                        self.desktop_theme.last_theme = t.id().to_string();
                    }
                    self.desktop_theme.applied_theme = t.id().to_string();
                    let _ = save_json(
                        &self.paths.config_dir.join("desktoptheme.json"),
                        &self.desktop_theme,
                    );
                }
                ShellAction::SetVolume(v) => {
                    if let Ok(nv) = self.audio_ctrl.set_volume(v) {
                        self.audio.volume = nv;
                        self.osd_kind = "volume";
                        self.osd_visible_until = Some(Instant::now() + Duration::from_millis(1700));
                    }
                }
                ShellAction::ToggleMute => {
                    if let Ok(m) = self.audio_ctrl.toggle_mute() {
                        self.audio.muted = m;
                        self.osd_kind = "volume";
                        self.osd_visible_until = Some(Instant::now() + Duration::from_millis(1700));
                    }
                }
                ShellAction::SetAudioSink(id) => {
                    let _ = self.audio_ctrl.set_default_device(&id);
                    if let Ok(st) = self.audio_ctrl.get_state() {
                        self.audio = st;
                    }
                }
                ShellAction::SetBrightness(pct) => {
                    let _ = self.brightness_ctrl.set_brightness(pct);
                    self.brightness = pct.clamp(1, 100);
                    self.osd_kind = "brightness";
                    self.osd_visible_until = Some(Instant::now() + Duration::from_millis(1700));
                }
                ShellAction::ToggleNightLight => {
                    if let Ok(en) = self.night_light_ctrl.toggle() {
                        self.night_light_cfg.enabled = en;
                        let _ = save_json(
                            &self.paths.config_dir.join("nightlight.json"),
                            &self.night_light_cfg,
                        );
                    }
                }
                ShellAction::SetNightLightTemp(k) => {
                    self.night_light_cfg.temperature = k.clamp(2500, 6500) as i32;
                    let _ = self.night_light_ctrl.set_temperature(k);
                    let _ = save_json(
                        &self.paths.config_dir.join("nightlight.json"),
                        &self.night_light_cfg,
                    );
                }
                ShellAction::ToggleAirplane => {
                    let next = !self.airplane_mode;
                    let _ = RadioController::set_airplane_mode(next);
                    self.airplane_mode = next;
                }
                ShellAction::CyclePowerProfile => {
                    let next = self.power_profile.next();
                    if set_power_profile(next).is_ok() {
                        self.power_profile = next;
                    }
                }
                ShellAction::ExecutePower(act) => {
                    if let Err(e) = execute_power_action(act) {
                        self.push_toast("Power action failed", e.to_string(), true);
                    }
                }
                ShellAction::ToggleRecord => {
                    if self.screen_recorder.is_recording() {
                        match self.screen_recorder.stop() {
                            Ok(p) => {
                                self.recording_active = false;
                                self.recording_started = None;
                                self.push_toast(
                                    "Screen Recording Saved",
                                    p.to_string_lossy().to_string(),
                                    false,
                                );
                            }
                            Err(e) => {
                                self.push_toast("Recording Stop Failed", e.to_string(), true);
                            }
                        }
                    } else {
                        let out = self.paths.recordings_dir.join(format!(
                            "recording_{:04}{:02}{:02}_{:02}{:02}{:02}.mp4",
                            self.now_local.year,
                            self.now_local.month,
                            self.now_local.day,
                            self.now_local.hour,
                            self.now_local.minute,
                            self.now_local.second
                        ));
                        match self
                            .screen_recorder
                            .start(&out, self.screen_record_cfg.sound, None, 30)
                        {
                            Ok(()) => {
                                self.recording_active = true;
                                self.recording_started = Some(Instant::now());
                            }
                            Err(e) => self.push_toast("Recording Failed", e.to_string(), true),
                        }
                    }
                }
                ShellAction::TakeScreenshotFull | ShellAction::TakeScreenshotRegion => {
                    if let Ok(img) = qs_sys::compositor::capture_screen_bgra(None) {
                        let bmp = img.encode_bmp();
                        let out = self.paths.screenshots_dir.join(format!(
                            "screenshot_{:04}{:02}{:02}_{:02}{:02}{:02}.bmp",
                            self.now_local.year,
                            self.now_local.month,
                            self.now_local.day,
                            self.now_local.hour,
                            self.now_local.minute,
                            self.now_local.second
                        ));
                        if std::fs::write(&out, &bmp).is_ok() {
                            self.active_screenshot_path = Some(out.clone());
                            self.set_panel_open(PanelId::ScreenshotEditor, true);
                            self.push_toast(
                                "Screenshot Captured",
                                out.to_string_lossy().to_string(),
                                false,
                            );
                        }
                    }
                }
                ShellAction::CopyText(s) => {
                    let _ = qs_sys::clipboard::write_text(&s);
                }
                ShellAction::SetBarEdge(e) => {
                    self.bar_layout.edge = e;
                    let _ = save_json(&self.paths.config_dir.join("barlayout.json"), &self.bar_layout);
                }
                ShellAction::SetBarStyle(s) => {
                    self.bar_settings.style = s;
                    let _ = save_json(&self.paths.config_dir.join("barsettings.json"), &self.bar_settings);
                }
                ShellAction::FocusWindow(hwnd) => {
                    let _ = focus_window(hwnd);
                }
                ShellAction::MinimizeWindow(hwnd) => {
                    let _ = qs_sys::compositor::minimize_window(hwnd);
                }
                ShellAction::CloseWindow(hwnd) => {
                    let _ = qs_sys::compositor::close_window(hwnd);
                }
                ShellAction::GoToWorkspace(idx) => {
                    let target = idx.min(self.disc_config.work_space_amount.max(1) as usize - 1);
                    if cfg!(not(test)) {
                        let vds = virtual_desktop_state();
                        if target < vds.count && vds.active_index != target {
                            let _ = switch_virtual_desktop(vds.active_index, target);
                            self.last_os_workspace = target;
                        }
                    }
                    self.current_workspace = target;
                }
                ShellAction::Notify { title, body, critical } => {
                    self.push_toast(title, body, critical);
                }
                ShellAction::SaveAllConfigs => {
                    let _ = save_json(&self.paths.cache_dir.join("settings.json"), &self.settings);
                    let _ = save_json(&self.paths.config_dir.join("palette.json"), &self.scheme);
                    let _ = save_json(&self.paths.config_dir.join("opening.json"), &self.opening);
                    let _ = save_json(&self.paths.config_dir.join("desktoptheme.json"), &self.desktop_theme);
                    let _ = save_json(&self.paths.config_dir.join("barsettings.json"), &self.bar_settings);
                    let _ = save_json(&self.paths.config_dir.join("barlayout.json"), &self.bar_layout);
                    let _ = save_json(&self.paths.config_dir.join("edgeline.json"), &self.edge_line);
                    let _ = save_json(
                        &self.paths.config_dir.join("config").join("workspacedisc.json"),
                        &self.disc_config,
                    );
                    let _ = save_json(&self.paths.config_dir.join("desktopwidgets.json"), &self.desktop_widgets);
                    let _ = save_json(&self.paths.config_dir.join("pet.json"), &self.pet);
                }
                ShellAction::SaveDesktopWidgets => {
                    let _ = save_json(&self.paths.config_dir.join("desktopwidgets.json"), &self.desktop_widgets);
                }
                ShellAction::SaveBarSettings => {
                    let _ = save_json(&self.paths.config_dir.join("barsettings.json"), &self.bar_settings);
                }
                ShellAction::SaveBarLayout => {
                    let _ = save_json(&self.paths.config_dir.join("barlayout.json"), &self.bar_layout);
                }
                ShellAction::SaveEdgeLine => {
                    let _ = save_json(&self.paths.config_dir.join("edgeline.json"), &self.edge_line);
                }
                ShellAction::SaveWorkspaceDisc => {
                    let _ = save_json(
                        &self.paths.config_dir.join("config").join("workspacedisc.json"),
                        &self.disc_config,
                    );
                }
                ShellAction::SavePet => {
                    let _ = save_json(&self.paths.config_dir.join("pet.json"), &self.pet);
                }
                ShellAction::SaveNotes => {
                    let _ = save_json(&self.paths.config_dir.join("notes.json"), &self.notes);
                }
                ShellAction::SaveNotepad => {
                    let _ = save_json(&self.paths.config_dir.join("notepad.json"), &self.notepad);
                }
                ShellAction::SaveCalendarNotes => {
                    let _ = save_json(
                        &self.paths.config_dir.join("calendar_notes.json"),
                        &self.calendar_notes,
                    );
                }
                ShellAction::OpenCustomizerAt(ch) => {
                    self.customizer_chapter = ch;
                    self.set_panel_open(PanelId::Customizer, true);
                }
                ShellAction::ShowOsdVolume(v) => {
                    self.audio.volume = v;
                    self.osd_kind = "volume";
                    self.osd_visible_until = Some(Instant::now() + Duration::from_millis(1700));
                }
                ShellAction::ShowOsdBrightness(b) => {
                    self.brightness = b;
                    self.osd_kind = "brightness";
                    self.osd_visible_until = Some(Instant::now() + Duration::from_millis(1700));
                }
                ShellAction::RunIpc(req) => {
                    let _ = self.handle_ipc(&req);
                }
                ShellAction::QuitDaemon => {
                    self.quit_requested = true;
                }
            }
        }
    }

    pub fn handle_ipc(&mut self, req: &IpcRequest) -> IpcResponse {
        let a0 = req.args.first().map(|s| s.as_str()).unwrap_or("");
        match (req.target.as_str(), req.func.as_str()) {
            ("launcherWindow", "toggle") => self.toggle_panel(PanelId::Launcher),
            ("launcherWindow", "style") => {
                if matches!(a0, "dial" | "trie" | "catalogue") {
                    self.launcher_cfg.style = a0.to_string();
                    let _ = save_json(&self.paths.config_dir.join("launcher.json"), &self.launcher_cfg);
                } else {
                    return IpcResponse::err(format!("Invalid launcher style '{a0}' (expected dial|trie|catalogue)"));
                }
            }
            ("launcherWindow", "cycleStyle") => {
                self.launcher_cfg.style = match self.launcher_cfg.style.as_str() {
                    "dial" => "trie",
                    "trie" => "catalogue",
                    _ => "dial",
                }
                .to_string();
                let _ = save_json(&self.paths.config_dir.join("launcher.json"), &self.launcher_cfg);
            }
            ("controlCenter", "changeVisible") => self.toggle_panel(PanelId::ControlCenter),
            ("networkPanel", "changeVisible") => {
                let p = if a0 == "bluetooth" {
                    PanelId::NetworkBluetooth
                } else {
                    PanelId::NetworkWifi
                };
                self.toggle_panel(p);
            }
            ("mediaPanel", "toggle") => self.toggle_panel(PanelId::Media),
            ("calendarWindow", "toggle") => self.toggle_panel(PanelId::Calendar),
            ("systemPanel", "toggle") => self.toggle_panel(PanelId::System),
            ("updatesPanel", "toggle") => self.toggle_panel(PanelId::Updates),
            ("updatesPanel", "refresh") => {
                if self.winget_rx.is_none() {
                    let (tx, rx) = mpsc::channel();
                    self.winget_rx = Some(rx);
                    std::thread::spawn(move || {
                        if let Ok(u) = qs_sys::input_power::check_winget_updates() {
                            let _ = tx.send(u);
                        }
                    });
                }
                return IpcResponse::ok("refreshing");
            }
            ("customizer", "toggle") => self.toggle_panel(PanelId::Customizer),
            ("customizer", "open") => {
                self.customizer_chapter = a0.to_string();
                self.set_panel_open(PanelId::Customizer, true);
            }
            ("customizer", "close") => self.set_panel_open(PanelId::Customizer, false),
            ("barSettings", "toggle") => {
                self.customizer_chapter = "bar".into();
                self.toggle_panel(PanelId::Customizer);
            }
            ("barSettings", "toggleStyle") => {
                self.bar_settings.style = self.bar_settings.style.next();
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "setStyle") => {
                let Some(s) = BarStyle::from_str(a0) else {
                    return IpcResponse::err(format!("Invalid bar style '{a0}'"));
                };
                self.bar_settings.style = s;
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "setInset") => {
                let Ok(v) = a0.parse::<i32>() else {
                    return IpcResponse::err(format!("Invalid integer inset '{a0}'"));
                };
                self.bar_settings.float_inset = v;
                self.bar_settings.clamp();
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "setFrame") => {
                let Ok(v) = a0.parse::<i32>() else {
                    return IpcResponse::err(format!("Invalid integer frame '{a0}'"));
                };
                self.bar_settings.frame_width = v;
                self.bar_settings.clamp();
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "style") => return IpcResponse::ok(self.bar_settings.style.as_str()),
            ("barSettings", "toggleWidget") => {
                self.bar_settings.toggle_widget(a0);
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "setTransparency") => {
                let Ok(pct) = a0.parse::<i32>() else {
                    return IpcResponse::err(format!("Invalid transparency percentage '{a0}'"));
                };
                self.bar_settings.transparency = (pct.clamp(0, 100) as f32) / 100.0;
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "resetLook") => {
                let hidden = self.bar_settings.hidden.clone();
                let widths = self.bar_settings.widths.clone();
                self.bar_settings = BarSettingsConfig::default();
                self.bar_settings.hidden = hidden;
                self.bar_settings.widths = widths;
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barSettings", "resetWidths") => {
                self.bar_settings.widths.clear();
                self.actions.push(ShellAction::SaveBarSettings);
            }
            ("barLayout", "toggleEdge") => {
                self.bar_layout.edge = self.bar_layout.edge.opposite();
                self.actions.push(ShellAction::SaveBarLayout);
            }
            ("barLayout", "setEdge") => {
                let Some(e) = ScreenEdge::from_str(a0) else {
                    return IpcResponse::err(format!("Invalid bar edge '{a0}'"));
                };
                self.bar_layout.edge = e;
                self.actions.push(ShellAction::SaveBarLayout);
            }
            ("barLayout", "edge") => return IpcResponse::ok(self.bar_layout.edge.as_str()),
            ("barLayout", "reset") => {
                self.bar_layout = BarLayoutConfig::default();
                self.actions.push(ShellAction::SaveBarLayout);
            }
            ("edgeLine", "toggle") => self.edge_line_open = !self.edge_line_open,
            ("edgeLine", "open") => self.edge_line_open = true,
            ("edgeLine", "close") => self.edge_line_open = false,
            ("edgeLine", "minimal") => {
                self.edge_line.minimal = !self.edge_line.minimal;
                self.actions.push(ShellAction::SaveEdgeLine);
            }
            ("edgeLine", "tab") => {
                let Ok(n) = a0.parse::<usize>() else {
                    return IpcResponse::err(format!("Invalid tab number '{a0}'"));
                };
                if n >= 1 && n <= self.edge_line.tabs.len() {
                    self.edge_line.active_tab = n - 1;
                    self.edge_line_open = true;
                } else {
                    return IpcResponse::err(format!("Tab {n} out of range"));
                }
            }
            ("edgeLine", "panel") => {
                let Some((tab_idx, _)) = self
                    .edge_line
                    .tabs
                    .iter()
                    .enumerate()
                    .find(|(_, t)| t.panels.iter().any(|p| p == a0))
                else {
                    return IpcResponse::err(format!("Unknown EdgeLine panel '{a0}'"));
                };
                self.edge_line.active_tab = tab_idx;
                self.edge_line_open = true;
            }
            ("edgeLine", "reset") => {
                self.edge_line = EdgeLineConfig::default();
                self.actions.push(ShellAction::SaveEdgeLine);
            }
            ("wallpaper", "toggle") | ("wallpaper", "wallhaven") => self.toggle_panel(PanelId::Wallpaper),
            ("wallpaper", "set") if !a0.is_empty() => {
                self.actions.push(ShellAction::SetWallpaper(PathBuf::from(a0)));
            }
            ("themes", "toggle") | ("themes", "desktop") => self.toggle_panel(PanelId::ThemesDesktop),
            ("themes", "lockscreen") | ("lockscreen", "toggle") => {
                self.toggle_panel(PanelId::ThemesLock);
            }
            ("themes", "widgets") | ("widgets", "toggle") => {
                self.toggle_panel(PanelId::ThemesWidgets);
            }
            ("desktopTheme", "set") => {
                let tid = ThemeId::from_id_or_plain(a0);
                self.actions.push(ShellAction::SwitchTheme(tid));
            }
            ("desktopTheme", "toggle") => {
                let next = if self.active_theme_id().is_enabled() {
                    ThemeId::Plain
                } else {
                    ThemeId::from_id_or_plain(&self.desktop_theme.last_theme)
                };
                self.actions.push(ShellAction::SwitchTheme(next));
            }
            ("desktopTheme", "screenEffect") => {
                if matches!(a0, "off" | "subtle" | "strong") {
                    self.desktop_theme.screen_effect = a0.to_string();
                    let _ = save_json(
                        &self.paths.config_dir.join("desktoptheme.json"),
                        &self.desktop_theme,
                    );
                } else {
                    return IpcResponse::err(format!("Invalid screenEffect '{a0}' (expected off|subtle|strong)"));
                }
            }
            ("widgets", "enable") if !a0.is_empty() => {
                self.desktop_widgets.on.insert(a0.to_string(), true);
                self.actions.push(ShellAction::SaveDesktopWidgets);
            }
            ("widgets", "disable") if !a0.is_empty() => {
                self.desktop_widgets.on.insert(a0.to_string(), false);
                self.actions.push(ShellAction::SaveDesktopWidgets);
            }
            ("widgets", "reset") => {
                self.desktop_widgets = DesktopWidgetsConfig::default();
                self.actions.push(ShellAction::SaveDesktopWidgets);
            }
            ("lockscreen", "lock") => self.set_panel_open(PanelId::LockScreen, true),
            ("lockscreen", "preview") => {
                let theme_key = if a0.is_empty() { "arcade" } else { a0 };
                self.lock_config.last = format!("__preview:{theme_key}");
                self.set_panel_open(PanelId::LockScreen, true);
            }
            ("powerMenu", "toggle") => self.toggle_panel(PanelId::PowerMenu),
            ("clipboardManager", "changeVisible") => self.toggle_panel(PanelId::Clipboard),
            ("notepad", "toggle") => self.toggle_panel(PanelId::Notepad),
            ("notes", "toggle") => self.toggle_panel(PanelId::Notes),
            ("keybinds", "toggle") => self.toggle_panel(PanelId::Keybinds),
            ("avatarPicker", "toggle") => self.toggle_panel(PanelId::AvatarPicker),
            ("panorama", "overview") => self.toggle_panel(PanelId::Panorama),
            ("expose", "toggle") => self.toggle_panel(PanelId::Expose),
            ("windowSwitcher", "toggle") => self.toggle_panel(PanelId::WindowSwitcher),
            ("cavaWidget", "toggle") => {
                self.cava_config.enabled = !self.cava_config.enabled;
            }
            ("cavaWidget", "edit") => self.cava_edit_mode = !self.cava_edit_mode,
            ("cavaWidget", "reset") => {
                self.cava_config = CavaWidgetConfig::default();
            }
            ("visBottom", "toggle") => self.cava_vis_enabled = !self.cava_vis_enabled,
            ("notifications", "toggleDnd") => self.notifications_cfg.dnd = !self.notifications_cfg.dnd,
            ("notifications", "clear") => self.system_notifications.clear(),
            ("nightLight", "toggle") => self.actions.push(ShellAction::ToggleNightLight),
            ("nightLight", "setTemperature") => {
                let Ok(k) = a0.parse::<u32>() else {
                    return IpcResponse::err(format!("Invalid Kelvin temperature '{a0}'"));
                };
                self.actions.push(ShellAction::SetNightLightTemp(k));
            }
            ("screenshot", "last") => self.actions.push(ShellAction::TakeScreenshotFull),
            ("screenshot", "edit") => {
                if a0.is_empty() {
                    return IpcResponse::err("Missing screenshot path argument");
                }
                self.active_screenshot_path = Some(PathBuf::from(a0));
                self.set_panel_open(PanelId::ScreenshotEditor, true);
            }
            ("screenRecord", "toggle") => self.actions.push(ShellAction::ToggleRecord),
            ("screenRecord", "sound") => {
                let enable = matches!(a0, "1" | "true" | "on" | "yes");
                self.screen_record_cfg.sound = enable;
                let _ = save_json(
                    &self.paths.config_dir.join("screenrecord.json"),
                    &self.screen_record_cfg,
                );
            }
            ("pet", "toggle") => self.toggle_panel(PanelId::PetHub),
            ("pet", "pat") => {
                self.pet.pat();
            }
            ("pet", "feed") => {
                self.pet.feed();
            }
            ("pet", "play") => {
                self.pet.play();
            }
            ("pet", "say") => {
                self.pet_bubble_text = a0.to_string();
                self.pet_bubble_until = Some(Instant::now() + Duration::from_secs(5));
            }
            ("animePlayer", "toggle") => self.toggle_panel(PanelId::Anime),
            ("mangaReader", "toggle") => self.toggle_panel(PanelId::Manga),
            ("novelReader", "toggle") => self.toggle_panel(PanelId::Novel),
            ("ollamaChat", "changeVisible") => self.toggle_panel(PanelId::Ollama),
            ("aikiraChat", "changeVisible") => self.toggle_panel(PanelId::Aikira),
            ("github", "refresh") => {
                let user = self.github_cfg.username.trim().to_string();
                if user.is_empty() {
                    return IpcResponse::err("GitHub username not configured");
                }
                if self.github_rx.is_none() {
                    let client = self.services.github.clone();
                    let (tx, rx) = mpsc::channel();
                    self.github_rx = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(client.fetch_contributions(&user).map_err(|e| e.to_string()));
                    });
                }
                return IpcResponse::ok("refreshing");
            }
            ("github", "setUser") => {
                self.github_cfg.username = a0.trim().to_string();
                let _ = save_json(&self.paths.data_dir.join("github.json"), &self.github_cfg);
            }
            ("daemon", "quit") => {
                self.quit_requested = true;
            }
            _ => return IpcResponse::err(format!("Unknown IPC call: {}.{}", req.target, req.func)),
        }
        IpcResponse::ok("ok")
    }
}

fn scan_local_wallpapers(dir: &PathBuf) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "mp4" | "webm" | "mkv"
        ) {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn launch_windows_app(exec: &str, workdir: &str, terminal: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let trimmed = exec.trim();
    if trimmed.is_empty() {
        return;
    }
    if terminal {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/C", "start", "cmd.exe", "/K", trimmed]);
        if !workdir.is_empty() {
            cmd.current_dir(workdir);
        }
        let _ = cmd.spawn();
    } else if trimmed.ends_with(".lnk") || trimmed.ends_with(".url") || trimmed.starts_with("ms-") {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/C", "start", "", trimmed])
            .creation_flags(0x0800_0000 | CREATE_NEW_PROCESS_GROUP);
        let _ = cmd.spawn();
    } else {
        let mut cmd = std::process::Command::new(trimmed);
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
        if !workdir.is_empty() {
            cmd.current_dir(workdir);
        }
        if cmd.spawn().is_err() {
            let _ = std::process::Command::new("cmd.exe")
                .args(["/C", "start", "", trimmed])
                .creation_flags(0x0800_0000)
                .spawn();
        }
    }
}

fn run_windows_command(command: &str, hold_terminal: bool) {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("cmd.exe");
    if hold_terminal {
        cmd.args(["/C", "start", "powershell.exe", "-NoExit", "-Command", command]);
    } else {
        cmd.args(["/C", command]).creation_flags(0x0800_0000);
    }
    let _ = cmd.spawn();
}

pub fn run_pinned_command_to_ipc(cmd: &PinnedIpcCommand) -> IpcRequest {
    IpcRequest {
        target: cmd.target.clone(),
        func: cmd.func.clone(),
        args: cmd.args.clone(),
    }
}
