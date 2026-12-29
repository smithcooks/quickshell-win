//! Single-instance daemon mutex, Win32 system tray icon (`Shell_NotifyIconW`),
//! context popup menu, and wake/hotkey dispatch message window.

use std::collections::VecDeque;
use std::sync::OnceLock;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, GetCursorPos, GetWindowLongPtrW, GWLP_USERDATA, HICON, IDC_ARROW,
    LoadCursorW, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassExW, RegisterWindowMessageW,
    SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TrackPopupMenu, WINDOW_EX_STYLE, WM_APP, WM_HOTKEY, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSEXW, WS_POPUP,
};
use windows_core::{PCWSTR, w};

pub const WM_APP_TRAY: u32 = WM_APP + 10;
pub const WM_APP_WAKE: u32 = WM_APP + 11;

const MENU_LAUNCHER: usize = 1001;
const MENU_CONTROL_CENTER: usize = 1002;
const MENU_CUSTOMIZER: usize = 1003;
const MENU_WALLPAPER: usize = 1004;
const MENU_EDGELINE: usize = 1005;
const MENU_MINIMAL: usize = 1006;
const MENU_UPDATES: usize = 1007;
const MENU_KEYBINDS: usize = 1008;
const MENU_LOCKSCREEN: usize = 1009;
const MENU_POWER: usize = 1010;
const MENU_QUIT: usize = 1099;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleLauncher,
    ToggleControlCenter,
    ToggleCustomizer,
    ToggleWallpaper,
    ToggleEdgeLine,
    ToggleMinimalMode,
    ToggleUpdates,
    ToggleKeybinds,
    OpenLockScreen,
    TogglePowerMenu,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostMsg {
    Tray(TrayCommand),
    Hotkey(i32),
    Wake,
}

/// Ensures only one `quickshell-win` daemon runs per Windows logon session.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Result<Option<Self>, String> {
        let h = unsafe { CreateMutexW(None, false, w!("Local\\QuickshellWinDaemon")) }
            .map_err(|e| format!("CreateMutexW failed: {e}"))?;
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already {
            unsafe {
                let _ = CloseHandle(h);
            }
            return Ok(None);
        }
        Ok(Some(Self { handle: h }))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

struct TrayShared {
    events: VecDeque<HostMsg>,
    taskbar_created_msg: u32,
    nid: NOTIFYICONDATAW,
    tray_added: bool,
}

struct IconGuard(HICON);

impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

/// Hidden top-level Win32 message host owning the system tray icon, popup menu, and hotkeys.
pub struct TrayHost {
    hwnd: HWND,
    _icon: IconGuard,
    shared: Box<TrayShared>,
}

impl TrayHost {
    pub fn new() -> Result<Self, String> {
        let class_name = ensure_tray_class()?;
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .map_err(|e| e.to_string())?
            .into();
        let icon = IconGuard(create_tray_icon(hinst)?);
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

        let mut shared = Box::new(TrayShared {
            events: VecDeque::new(),
            taskbar_created_msg,
            nid: NOTIFYICONDATAW::default(),
            tray_added: false,
        });

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                w!("quickshell-win-tray"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|e| format!("Tray CreateWindowExW failed: {e}"))?;

        unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&mut *shared as *mut TrayShared) as isize,
            );
        }

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: icon.0,
            ..Default::default()
        };
        let tip: Vec<u16> = "quickshell-win — Desktop Shell".encode_utf16().collect();
        let copy_len = tip.len().min(nid.szTip.len().saturating_sub(1));
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        shared.nid = nid;

        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &shared.nid).as_bool() {
                shared.tray_added = true;
            }
        }

        Ok(Self {
            hwnd,
            _icon: icon,
            shared,
        })
    }

    pub fn hwnd_raw(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Returns a thread-safe wake callback for background IPC/service threads.
    pub fn wake_notifier(&self) -> WakeNotifier {
        WakeNotifier {
            hwnd_raw: self.hwnd.0 as isize,
        }
    }

    pub fn drain_messages(&mut self) -> Vec<HostMsg> {
        self.shared.events.drain(..).collect()
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        if self.shared.tray_added {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.shared.nid);
            }
            self.shared.tray_added = false;
        }
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Clone, Copy)]
pub struct WakeNotifier {
    hwnd_raw: isize,
}

impl WakeNotifier {
    pub fn wake(&self) {
        if self.hwnd_raw != 0 {
            let hwnd = HWND(self.hwnd_raw as *mut std::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn ensure_tray_class() -> Result<PCWSTR, String> {
    static CLASS_INIT: OnceLock<u16> = OnceLock::new();
    let class_name = w!("QuickshellWinTrayWnd");
    let atom = *CLASS_INIT.get_or_init(|| unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinst,
            hCursor: cursor,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc)
    });
    if atom == 0 {
        return Err("Failed registering tray window class".into());
    }
    Ok(class_name)
}

/// Generates a 16x16 32bpp procedural orb/diamond icon for the Windows tray without `.ico` assets.
fn create_tray_icon(hinst: HINSTANCE) -> Result<HICON, String> {
    let w = 16i32;
    let h = 16i32;
    let mut and_mask = [0u8; 32]; // 16 rows * 2 bytes/row (DWORD-aligned 1bpp)
    let mut xor_bgra = [0u8; 16 * 16 * 4];

    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 - 7.5;
            let dy = y as f32 - 7.5;
            let r = (dx * dx + dy * dy).sqrt();
            let diamond = dx.abs() + dy.abs();
            let idx = ((y * w + x) * 4) as usize;
            if diamond <= 4.1 {
                // Warm pearl core
                xor_bgra[idx] = 250;
                xor_bgra[idx + 1] = 245;
                xor_bgra[idx + 2] = 235;
                xor_bgra[idx + 3] = 255;
            } else if r <= 7.2 {
                // Radiant teal-indigo gradient ring
                let t = ((x + y) as f32 / 30.0).clamp(0.0, 1.0);
                xor_bgra[idx] = (235.0 - t * 35.0) as u8;     // B
                xor_bgra[idx + 1] = (170.0 - t * 65.0) as u8; // G
                xor_bgra[idx + 2] = (90.0 + t * 140.0) as u8; // R
                xor_bgra[idx + 3] = 255;
            } else {
                // Transparent pixel: set bit in AND mask (16-bit WORD-aligned rows per CreateIcon).
                let byte_i = (y as usize) * 2 + ((x as usize) >> 3);
                let bit = 0x80u8 >> (x & 7);
                and_mask[byte_i] |= bit;
            }
        }
    }

    unsafe { CreateIcon(Some(hinst), w, h, 1, 32, and_mask.as_ptr(), xor_bgra.as_ptr()) }
        .map_err(|e| format!("CreateIcon failed: {e}"))
}

unsafe fn show_tray_menu(hwnd: HWND) -> Option<TrayCommand> {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return None;
    };
    let items: &[(usize, PCWSTR)] = &[
        (MENU_LAUNCHER, w!("Launcher\tAlt+Space")),
        (MENU_CONTROL_CENTER, w!("Control Center\tAlt+Shift+I")),
        (MENU_CUSTOMIZER, w!("Customizer Book\tAlt+Shift+T")),
        (MENU_WALLPAPER, w!("Wallpaper Picker\tAlt+Shift+W")),
        (MENU_EDGELINE, w!("Edge Line\tAlt+Shift+B")),
        (MENU_MINIMAL, w!("Toggle Minimal Mode")),
        (0, PCWSTR::null()),
        (MENU_UPDATES, w!("Winget Updates")),
        (MENU_KEYBINDS, w!("Keybinds & Cheatsheet\tAlt+Shift+K")),
        (0, PCWSTR::null()),
        (MENU_LOCKSCREEN, w!("Lock Screen\tAlt+Shift+L")),
        (MENU_POWER, w!("Power Menu\tAlt+Shift+P")),
        (0, PCWSTR::null()),
        (MENU_QUIT, w!("Exit Quickshell-Win")),
    ];
    for &(id, text) in items {
        if id == 0 {
            let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, None) };
        } else {
            let _ = unsafe { AppendMenuW(menu, MF_STRING, id, text) };
        }
    }

    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let _ = unsafe { SetForegroundWindow(hwnd) };
    let cmd = unsafe {
        TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        )
    };
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    let _ = unsafe { DestroyMenu(menu) };

    match cmd.0 as usize {
        MENU_LAUNCHER => Some(TrayCommand::ToggleLauncher),
        MENU_CONTROL_CENTER => Some(TrayCommand::ToggleControlCenter),
        MENU_CUSTOMIZER => Some(TrayCommand::ToggleCustomizer),
        MENU_WALLPAPER => Some(TrayCommand::ToggleWallpaper),
        MENU_EDGELINE => Some(TrayCommand::ToggleEdgeLine),
        MENU_MINIMAL => Some(TrayCommand::ToggleMinimalMode),
        MENU_UPDATES => Some(TrayCommand::ToggleUpdates),
        MENU_KEYBINDS => Some(TrayCommand::ToggleKeybinds),
        MENU_LOCKSCREEN => Some(TrayCommand::OpenLockScreen),
        MENU_POWER => Some(TrayCommand::TogglePowerMenu),
        MENU_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayShared;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let taskbar_created_msg = unsafe { (*ptr).taskbar_created_msg };
    if msg == taskbar_created_msg && taskbar_created_msg != 0 {
        unsafe {
            let shared = &mut *ptr;
            shared.tray_added = Shell_NotifyIconW(NIM_ADD, &shared.nid).as_bool();
        }
        return LRESULT(0);
    }

    match msg {
        WM_APP_TRAY => {
            let sub = lparam.0 as u32;
            if sub == WM_LBUTTONUP {
                unsafe {
                    (*ptr)
                        .events
                        .push_back(HostMsg::Tray(TrayCommand::ToggleLauncher));
                }
            } else if sub == WM_RBUTTONUP {
                // Keep zero `&mut TrayShared` live across modal `TrackPopupMenu` re-entrancy.
                if let Some(chosen) = unsafe { show_tray_menu(hwnd) } {
                    let after_ptr =
                        unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut TrayShared;
                    if !after_ptr.is_null() {
                        unsafe {
                            (*after_ptr).events.push_back(HostMsg::Tray(chosen));
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_APP_WAKE => {
            unsafe { (*ptr).events.push_back(HostMsg::Wake) };
            LRESULT(0)
        }
        WM_HOTKEY => {
            unsafe { (*ptr).events.push_back(HostMsg::Hotkey(wparam.0 as i32)) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
