# quickshell-win

A complete, native Rust Windows 10 port of [dhrruvsharma/shell](https://github.com/dhrruvsharma/shell) (Quickshell for Hyprland / niri), rebuilt without Electron, Chromium/WebView2, or Qt for low memory footprint and smooth 60 FPS animations on Intel HD Graphics 4000 (Direct3D 11 + Direct2D + DirectComposition + DirectWrite + HLSL shaders).

## Architecture

- **`qs-core`**: Configuration schemas, Material You (`matugen`-compatible) pure-Rust HCT palette generator, Material 3 animation curves/springs, Windows app indexing (`Start Menu` + `Shell:AppsFolder` + icon cache), `AppTrie` & Dewey decimal `Catalogue`, Pet state & math parser, Notes/Notepad/Calendar/LockStats, Named Pipe IPC protocol.
- **`qs-themes`**: All 18 desktop themes + Plain (`hud`, `terminal`, `cosmos`, `zen`, `xianxia`, `cyberpunk`, `wabisabi`, `artdeco`, `gothic`, `newspaper`, `wasteland`, `observatory`, `abyss`, `devaloka`, `siege`, `sekiro`, `grimoire`), `StripShape` (18 container geometries), `WidgetStyle`, `BookStyle`, `Heraldry`, `Sky` astronomical engine, `Deva` Panchang, `Hex` Chaldean hours, Lock Screen & Power Menu definitions.
- **`qs-sys`**: Native Windows 10 OS backends — Core Audio volume/sinks, WASAPI loopback + real-time FFT visualizer, WMI/DDC brightness, GDI/DXGI Night Light, `wlanapi.dll` Wi-Fi fan & connection manager, Bluetooth, UDP/53 & DoT/853 DNS probe, WireGuard VPN, WinRT SMTC media + Spotify/LRCLIB synced lyrics, native Windows 10 Virtual Desktops (`IVirtualDesktopManagerInternal` discovery/switching) + DWM Thumbnails + DXGI Desktop Duplication, clipboard monitor, global hotkeys, `winget` updates, screenshot/FFmpeg screen recorder, power actions.
- **`qs-render`**: Direct3D 11 / Direct2D 1.3 / DirectComposition / DirectWrite / WIC rendering engine, `D3DCompile` HLSL shader runtime, zero-idle VSync frame scheduler.
- **`qs-services`**: Pure-Rust background services for Wallhaven, Steam Workshop wallpapers, GitHub contributions, Anime (AllAnime), Manga (WeebCentral), Novel (FreeWebNovel/Chikari/NovelArrow), Ollama streaming chat, and embedded Aikira AI character/persona/proxy chat.
- **`qs-ui`**: Complete shell UI — Bar (`pills`/`strip`/`floating`/`frame` + `BarFrame` + 13 bar widgets + `BarPet`), `WorkspaceDisc` (3 skins), `EdgeLine` + `MinimalMode` + 13 panes, `Customizer` 3D page-turning book (17 spreads), Launchers (`Dial` with 18 theme faces, `Trie`, `Catalogue`), `Wallpaper` picker (`Deck`, `Fan`, `Carousel`), `ControlCenter`, `OSD`, 18 `PowerMenu` scenes, 17 `LockScreen` surfaces, `Panorama`, `Expose`, `WindowSwitcher`, `KeybindsPanel`, `ScreenshotEditor` (11 tools), `SharePicker`, `ClipboardManager`, `NotesDrawer`, `NotepadPanel`, `CalendarWindow`, `GhPopout`, `AvatarPicker`, `PetHub`, `SystemPanel`, `UpdatesPanel`, `NetworkPanel`, `MediaPanel`, `AnimePanel`, `MangaReader`, `NovelReader`, `OllamaChat`, and `Aikira`.
- **`qs-win`**: Main executable, silent Explorer startup (`FreeConsole()` when launched outside a console/CLI), system tray menu, & `qs` IPC CLI.

## Building, Packaging & Running (Windows 10)

```powershell
# Optional: download all 62 theme fonts + Material Symbols Rounded into %LOCALAPPDATA%\quickshell-win\fonts
.\scripts\install-fonts.ps1

# Run full test suite (all 7 crates)
.\scripts\build.ps1 -Action test

# Build optimized release binary (target\release\qs-win.exe)
.\scripts\build.ps1 -Action release

# Create portable distribution folder + ZIP archive in .\dist\
.\scripts\package.ps1

# Register or remove silent Windows logon autostart (Registry Run + Start Menu shortcut)
.\scripts\install-autostart.ps1

# Start the desktop shell daemon (or pass no arguments)
.\target\release\qs-win.exe daemon
```

### CLI & Named Pipe IPC

```powershell
# List all supported IPC targets & functions
.\target\release\qs-win.exe ipc show

# Control the running shell from scripts or external hotkeys
.\target\release\qs-win.exe ipc call launcherWindow toggle
.\target\release\qs-win.exe ipc call customizer toggle
.\target\release\qs-win.exe ipc call desktopTheme set cyberpunk
.\target\release\qs-win.exe ipc call barLayout setEdge bottom

# Preview any lockscreen theme safely without locking your session
.\target\release\qs-win.exe lock-preview arcade

# Render offscreen GPU snapshots of key shell overlays to PNG files
.\target\release\qs-win.exe render-previews .\previews
```

### Default Global Hotkeys

| Shortcut | Action |
|---|---|
| `Alt+Space` / `Ctrl+Alt+Space` / `Alt+Shift+R` | Toggle App Launcher (`Dial` / `Trie` / `Catalogue`) |
| `Alt+Shift+I` / `Win+I` | Toggle Control Center |
| `Alt+Shift+W` / `Win+W` | Toggle Wallpaper Picker (`Deck` / `Fan` / `Carousel`) |
| `Alt+Shift+T` / `Win+T` | Toggle Customizer 3D Book |
| `Alt+Shift+B` / `Win+B` | Toggle Edge Line |
| `Alt+Shift+` ` / `Win+` ` | Toggle Minimal Mode |
| `Alt+Shift+P` / `Win+P` | Toggle Power Menu |
| `Alt+Shift+L` | Lock Screen Showcase |
| `Alt+Shift+C` | Clipboard / Emoji / Kaomoji Manager |
| `Alt+Shift+N` / `Win+N` | Toggle Notes Drawer |
| `Ctrl+Alt+H` | Workspace Panorama Overview |
| `Alt+Shift+H` | Expose Window Grid |
| `Ctrl+Alt+Tab` | Window Switcher |
| `Alt+Shift+K` / `Win+/` | Interactive Keybinds & Cheatsheet |
| `Alt+Shift+M` | Media & CAVA Panel |
| `Alt+Shift+O` | Ollama AI Chat |
| `Alt+Shift+A` | Aikira Companion Chat |
| `Ctrl+Alt+S` / `Ctrl+Shift+PrtScr` | Screenshot & 11-Tool Editor |
| `Ctrl+Alt+Shift+R` | Toggle FFmpeg Screen Recording |

### Measured Release Performance (Windows 10 Pro Build 19045, i5-3360M, Intel HD 4000)

- Release binary size: ~6.0 MB (`qs-win.exe`), portable ZIP bundle ~2.8 MB
- Idle daemon telemetry (with active `3840×1200` desktop wallpaper cover-scaled to `1366×768`, shared Direct2D context, baked HLSL shaders, and warm DXBC cache): **~49.2 MB Working Set** (**~27.0 MB private commit**), **0.39% CPU** (adaptive sleep matching `BarPet` pose cadence + change-driven telemetry)
- Active overlay telemetry (`Launcher` + `Customizer` 3D book open simultaneously): ~62.2 MB Working Set (~35.3 MB private commit)
- Lazy overlay surfaces automatically release DXGI swapchain buffers, transient shader pools (`scratch_d2d` / `surfaces`), lazy clipboard catalogs, stale icon bitmaps, and run `IDXGIDevice3::Trim()` + `HeapCompact` after 600 ms idle

## Credits & License

Ported from [dhrruvsharma/shell](https://github.com/dhrruvsharma/shell) (GPL-3.0-or-later), which incorporates work from:
- [zesis-shell](https://github.com/zesis-shell/zesis) by Squirrel Modeller (GPL-3.0-or-later)
- [Panaroma Workspace Switcher](https://github.com/hawike22405/Panaroma-Workspace-Switcher) by hawike22405 (MIT)
- [skwd-wall](https://github.com/liixini/skwd-wall) by liixini (MIT)
- [Wallestile](https://github.com/coderPriyanshu007/Wallestile) by coderPriyanshu007
- [lnreader-plugins](https://github.com/LNReader/lnreader-plugins) by LNReader (MIT)

Licensed under the **GNU General Public License v3.0 or later** — see [LICENSE](LICENSE).
