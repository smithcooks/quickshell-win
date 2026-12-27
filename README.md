# quickshell-win

A complete, native Rust Windows 10 port of [dhrruvsharma/shell](https://github.com/dhrruvsharma/shell) (Quickshell for Hyprland / niri), rebuilt without Electron, Chromium/WebView2, or Qt for low memory footprint and smooth 60 FPS animations on Intel HD Graphics 4000 (Direct3D 11 + Direct2D + DirectComposition + DirectWrite + HLSL shaders).

## Architecture

- **`qs-core`**: Configuration schemas, Material You (`matugen`-compatible) pure-Rust HCT palette generator, Material 3 animation curves/springs, Windows app indexing (`Start Menu` + `Shell:AppsFolder` + icon cache), `AppTrie` & Dewey decimal `Catalogue`, Pet state & math parser, Notes/Notepad/Calendar/LockStats, Named Pipe IPC protocol.
- **`qs-themes`**: All 18 desktop themes + Plain (`hud`, `terminal`, `cosmos`, `zen`, `xianxia`, `cyberpunk`, `wabisabi`, `artdeco`, `gothic`, `newspaper`, `wasteland`, `observatory`, `abyss`, `devaloka`, `siege`, `sekiro`, `grimoire`), `StripShape` (18 container geometries), `WidgetStyle`, `BookStyle`, `Heraldry`, `Sky` astronomical engine, `Deva` Panchang, `Hex` Chaldean hours, Lock Screen & Power Menu definitions.
- **`qs-sys`**: Native Windows 10 OS backends — Core Audio volume/sinks, WASAPI loopback + real-time FFT visualizer, WMI/DDC brightness, GDI/DXGI Night Light, `wlanapi.dll` Wi-Fi fan & connection manager, Bluetooth, UDP/53 & DoT/853 DNS probe, WireGuard VPN, WinRT SMTC media + Spotify/LRCLIB synced lyrics, Virtual Desktops + DWM Thumbnails + DXGI Desktop Duplication, clipboard monitor, global hotkeys, `winget` updates, screenshot/FFmpeg screen recorder, power actions.
- **`qs-render`**: Direct3D 11 / Direct2D 1.3 / DirectComposition / DirectWrite / WIC rendering engine, `D3DCompile` HLSL shader runtime, zero-idle VSync frame scheduler.
- **`qs-services`**: Pure-Rust background services for Wallhaven, Steam Workshop wallpapers, GitHub contributions, Anime (AllAnime), Manga (WeebCentral), Novel (FreeWebNovel/Chikari/NovelArrow), Ollama streaming chat, and embedded Aikira AI character/persona/proxy chat.
- **`qs-ui`**: Complete shell UI — Bar (`pills`/`strip`/`floating`/`frame` + `BarFrame` + 13 bar widgets + `BarPet`), `WorkspaceDisc` (3 skins), `EdgeLine` + `MinimalMode` + 13 panes, `Customizer` 3D page-turning book (17 spreads), Launchers (`Dial` with 18 theme faces, `Trie`, `Catalogue`), `Wallpaper` picker (`Deck`, `Fan`, `Carousel`), `ControlCenter`, `OSD`, 18 `PowerMenu` scenes, 17 `LockScreen` surfaces, `Panorama`, `Expose`, `WindowSwitcher`, `KeybindsPanel`, `ScreenshotEditor` (11 tools), `SharePicker`, `ClipboardManager`, `NotesDrawer`, `NotepadPanel`, `CalendarWindow`, `GhPopout`, `AvatarPicker`, `PetHub`, `SystemPanel`, `UpdatesPanel`, `NetworkPanel`, `MediaPanel`, `AnimePanel`, `MangaReader`, `NovelReader`, `OllamaChat`, and `Aikira`.
- **`qs-win`**: Main executable & `qs` IPC CLI.

## Building (Windows 10)

```powershell
./scripts/build.ps1 -Action release
```

## Credits & License

Ported from [dhrruvsharma/shell](https://github.com/dhrruvsharma/shell) (GPL-3.0-or-later), which incorporates work from:
- [zesis-shell](https://github.com/zesis-shell/zesis) by Squirrel Modeller (GPL-3.0-or-later)
- [Panaroma Workspace Switcher](https://github.com/hawike22405/Panaroma-Workspace-Switcher) by hawike22405 (MIT)
- [skwd-wall](https://github.com/liixini/skwd-wall) by liixini (MIT)
- [Wallestile](https://github.com/coderPriyanshu007/Wallestile) by coderPriyanshu007
- [lnreader-plugins](https://github.com/LNReader/lnreader-plugins) by LNReader (MIT)

Licensed under the **GNU General Public License v3.0 or later** — see [LICENSE](LICENSE).
