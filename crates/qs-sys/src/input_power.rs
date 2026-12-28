//! Input, Updates, Screen Recording, Power Actions, Private Fonts, and Notification Bus:
//! - Global hotkeys (`RegisterHotKey` + standalone message-only `HWND_MESSAGE` service)
//! - `winget upgrade` output parser & runner
//! - `ffmpeg.exe` (`gdigrab` + optional WASAPI/DirectShow audio) screen recorder controller
//! - Power actions (`LockWorkStation`, `SetSuspendState`, `ExitWindowsEx` with `SeShutdownPrivilege`)
//! - Private font loader (`AddFontResourceExW` `FR_PRIVATE`)
//! - Notification bus (`ToastNotification` via WinRT + `UserNotificationListener` reader)

use crate::compositor::RectI32;
use crate::util::{WinRtGuard, run_hidden, to_wide_null, xml_escape};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{NotificationKinds, ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE, RemoveFontResourceExW};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    EWX_FORCEIFHUNG, EWX_LOGOFF, EWX_REBOOT, EWX_SHUTDOWN, ExitWindowsEx, LockWorkStation,
    SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, OpenProcessToken};
use windows::Win32::System::WinRT::{RoActivateInstance, RoGetActivationFactory};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
    PostThreadMessageW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WM_HOTKEY, WM_QUIT,
    WNDCLASSW, WS_OVERLAPPED,
};

// ============================================================================
// Global Hotkeys (`RegisterHotKey`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeySpec {
    pub id: i32,
    pub modifiers: u32,
    pub vk: u32,
}

/// Parses human-readable shortcut strings like `"Ctrl+Alt+Space"`, `"Super+Shift+S"`, `"Win+K"`.
pub fn parse_hotkey(id: i32, combo: &str) -> SysResult<HotkeySpec> {
    let mut mods = MOD_NOREPEAT.0;
    let mut vk: Option<u32> = None;

    for part in combo.split('+').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "alt" => mods |= MOD_ALT.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" => mods |= MOD_WIN.0,
            _ => {
                vk = Some(parse_vk_code(&lower).ok_or_else(|| {
                    SysError::InvalidArg(format!("Unknown hotkey key: {part}"))
                })?);
            }
        }
    }
    let vk = vk.ok_or_else(|| SysError::InvalidArg(format!("Hotkey missing main key: {combo}")))?;
    Ok(HotkeySpec {
        id,
        modifiers: mods,
        vk,
    })
}

fn parse_vk_code(lower: &str) -> Option<u32> {
    if lower.len() == 1 {
        let b = lower.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return Some(b.to_ascii_uppercase() as u32);
        }
    }
    match lower {
        "space" => Some(0x20),
        "enter" | "return" => Some(0x0D),
        "tab" => Some(0x09),
        "esc" | "escape" => Some(0x1B),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "insert" | "ins" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "print" | "printscreen" | "prtsc" => Some(0x2C),
        _ if lower.starts_with('f') => {
            let num: u32 = lower[1..].parse().ok()?;
            if (1..=24).contains(&num) {
                Some(0x70 + num - 1)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn register_hotkey(hwnd: isize, spec: HotkeySpec) -> SysResult<()> {
    let h = if hwnd == 0 {
        None
    } else {
        Some(HWND(hwnd as *mut c_void))
    };
    unsafe { RegisterHotKey(h, spec.id, HOT_KEY_MODIFIERS(spec.modifiers), spec.vk) }
        .map_err(|e| SysError::win32("RegisterHotKey", e))
}

pub fn unregister_hotkey(hwnd: isize, id: i32) -> SysResult<()> {
    let h = if hwnd == 0 {
        None
    } else {
        Some(HWND(hwnd as *mut c_void))
    };
    unsafe { UnregisterHotKey(h, id) }.map_err(|e| SysError::win32("UnregisterHotKey", e))
}

/// Self-contained background message-only hotkey service receiving `id` events on `Receiver<i32>`.
pub struct GlobalHotkeyService {
    thread_id: u32,
    events: Receiver<i32>,
    worker: Option<JoinHandle<()>>,
}

impl GlobalHotkeyService {
    pub fn start(specs: Vec<HotkeySpec>) -> SysResult<Self> {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<SysResult<u32>>();

        let worker = std::thread::Builder::new()
            .name("qs-hotkeys".into())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                let class_name = to_wide_null("QsHotkeyMsgWnd");
                let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(hotkey_wnd_proc),
                    hInstance: hmod.into(),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                unsafe {
                    let _ = RegisterClassW(&wc);
                }
                let hwnd = unsafe {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        PCWSTR(class_name.as_ptr()),
                        PCWSTR::null(),
                        WS_OVERLAPPED,
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        Some(hmod.into()),
                        None,
                    )
                };
                let Ok(hwnd) = hwnd else {
                    let _ = ready_tx.send(Err(SysError::Unsupported(
                        "Failed to create message-only hotkey window".into(),
                    )));
                    return;
                };

                let mut registered_ids = Vec::new();
                for spec in specs {
                    if unsafe {
                        RegisterHotKey(
                            Some(hwnd),
                            spec.id,
                            HOT_KEY_MODIFIERS(spec.modifiers),
                            spec.vk,
                        )
                    }
                    .is_ok()
                    {
                        registered_ids.push(spec.id);
                    }
                }
                let _ = ready_tx.send(Ok(tid));

                let mut msg = MSG::default();
                while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
                    if msg.message == WM_HOTKEY {
                        let _ = tx.send(msg.wParam.0 as i32);
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                for id in registered_ids {
                    unsafe {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                }
            })
            .map_err(|e| SysError::Io(e.to_string()))?;

        let thread_id = ready_rx
            .recv()
            .map_err(|_| SysError::Unsupported("Hotkey thread exited prematurely".into()))??;

        Ok(Self {
            thread_id,
            events: rx,
            worker: Some(worker),
        })
    }

    pub fn try_recv(&self) -> Option<i32> {
        self.events.try_recv().ok()
    }
}

impl Drop for GlobalHotkeyService {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

unsafe extern "system" fn hotkey_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

// ============================================================================
// `winget upgrade` Parser & Runner
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingetPackage {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
    pub source: String,
}

/// Parses `winget upgrade` tabular output safely across spinners, CR lines, and Unicode ellipses.
pub fn parse_winget_upgrade_output(stdout: &str) -> Vec<WingetPackage> {
    let lines: Vec<&str> = stdout
        .lines()
        .map(|l| l.rsplit('\r').next().unwrap_or(l).trim_end())
        .collect();

    let Some(sep_idx) = lines.iter().position(|l| {
        let trimmed = l.trim();
        trimmed.len() >= 10 && trimmed.chars().all(|c| c == '-')
    }) else {
        return Vec::new();
    };
    if sep_idx == 0 {
        return Vec::new();
    }

    let header = lines[sep_idx - 1];
    let col_positions = locate_winget_columns(header);
    let mut pkgs = Vec::new();

    for &line in &lines[sep_idx + 1..] {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("The following")
            || trimmed.ends_with("upgrades available.")
            || trimmed.ends_with("upgrade available.")
        {
            continue;
        }
        if let Some(pkg) = parse_winget_row(line, &col_positions) {
            pkgs.push(pkg);
        }
    }
    pkgs
}

fn locate_winget_columns(header: &str) -> Vec<usize> {
    let cols = ["Name", "Id", "Version", "Available", "Source"];
    let mut positions = Vec::new();
    for c in cols {
        if let Some(byte_idx) = header.find(c) {
            let char_idx = header[..byte_idx].chars().count();
            positions.push(char_idx);
        }
    }
    positions
}

fn slice_chars(line: &str, start_char: usize, end_char: Option<usize>) -> String {
    let chars: Vec<char> = line.chars().collect();
    if start_char >= chars.len() {
        return String::new();
    }
    let end = end_char.unwrap_or(chars.len()).min(chars.len());
    if end <= start_char {
        return String::new();
    }
    chars[start_char..end].iter().collect::<String>().trim().to_string()
}

fn parse_winget_row(line: &str, cols: &[usize]) -> Option<WingetPackage> {
    if cols.len() >= 4 {
        let name = slice_chars(line, cols[0], Some(cols[1]));
        let id = slice_chars(line, cols[1], Some(cols[2]));
        let version = slice_chars(line, cols[2], Some(cols[3]));
        let available = if cols.len() >= 5 {
            slice_chars(line, cols[3], Some(cols[4]))
        } else {
            slice_chars(line, cols[3], None)
        };
        let source = if cols.len() >= 5 {
            slice_chars(line, cols[4], None)
        } else {
            "winget".into()
        };
        if !id.is_empty() && !available.is_empty() {
            return Some(WingetPackage {
                name,
                id,
                version,
                available,
                source,
            });
        }
    }
    None
}

pub fn check_winget_updates() -> SysResult<Vec<WingetPackage>> {
    let out = run_hidden(
        "winget",
        &[
            "upgrade",
            "--include-unknown",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    )?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_winget_upgrade_output(&stdout))
}

pub fn upgrade_winget_package(package_id: &str) -> SysResult<()> {
    let out = run_hidden(
        "winget",
        &[
            "upgrade",
            "--id",
            package_id,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ],
    )?;
    if out.status.success() {
        Ok(())
    } else {
        Err(SysError::Io(
            String::from_utf8_lossy(&out.stdout).trim().to_string(),
        ))
    }
}

// ============================================================================
// `ffmpeg.exe` Screen Recorder Controller (`gdigrab` + optional audio)
// ============================================================================

#[derive(Debug)]
pub struct ScreenRecorder {
    child: Option<Child>,
    output_path: Option<PathBuf>,
}

impl Default for ScreenRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenRecorder {
    pub fn new() -> Self {
        Self {
            child: None,
            output_path: None,
        }
    }

    pub fn build_ffmpeg_args(
        output_path: &Path,
        include_audio: bool,
        region: Option<RectI32>,
        fps: u32,
    ) -> Vec<String> {
        let mut args = vec![
            "-y".into(),
            "-f".into(),
            "gdigrab".into(),
            "-framerate".into(),
            fps.clamp(10, 120).to_string(),
        ];
        if let Some(r) = region {
            let w = (r.width() & !1).max(2);
            let h = (r.height() & !1).max(2);
            args.extend([
                "-offset_x".into(),
                r.left.to_string(),
                "-offset_y".into(),
                r.top.to_string(),
                "-video_size".into(),
                format!("{w}x{h}"),
            ]);
        }
        args.extend(["-i".into(), "desktop".into()]);
        if include_audio {
            // Standard Windows loopback virtual-audio-capturer / WASAPI input when compiled
            args.extend(["-f".into(), "wasapi".into(), "-i".into(), "default".into()]);
        }
        args.extend([
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "ultrafast".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ]);
        if include_audio {
            args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "160k".into()]);
        }
        args.push(output_path.to_string_lossy().to_string());
        args
    }

    pub fn is_recording(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => true,
            _ => {
                self.child = None;
                false
            }
        }
    }

    pub fn start(
        &mut self,
        output_path: &Path,
        include_audio: bool,
        region: Option<RectI32>,
        fps: u32,
    ) -> SysResult<()> {
        if self.is_recording() {
            return Err(SysError::InvalidArg("Recording already in progress".into()));
        }
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let args = Self::build_ffmpeg_args(output_path, include_audio, region, fps);
        use std::os::windows::process::CommandExt;
        let child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(crate::util::CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    SysError::NotFound("ffmpeg.exe not found on PATH".into())
                } else {
                    SysError::Io(e.to_string())
                }
            })?;
        self.child = Some(child);
        self.output_path = Some(output_path.to_path_buf());
        Ok(())
    }

    /// Gracefully sends `q\n` to `ffmpeg` so MP4 moov atoms finalize cleanly.
    pub fn stop(&mut self) -> SysResult<PathBuf> {
        let mut child = self
            .child
            .take()
            .ok_or_else(|| SysError::InvalidArg("No active recording".into()))?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }
        for _ in 0..30 {
            if let Ok(Some(_)) = child.try_wait() {
                return Ok(self.output_path.take().unwrap_or_default());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        Ok(self.output_path.take().unwrap_or_default())
    }
}

impl Drop for ScreenRecorder {
    fn drop(&mut self) {
        if self.is_recording() {
            let _ = self.stop();
        }
    }
}

// ============================================================================
// Power Actions (`LockWorkStation`, `SetSuspendState`, `ExitWindowsEx`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerAction {
    Lock,
    Sleep,
    Hibernate,
    Restart,
    Shutdown,
    LogOff,
}

pub fn lock_workstation() -> SysResult<()> {
    unsafe { LockWorkStation() }.map_err(|e| SysError::win32("LockWorkStation", e))
}

pub fn sleep(hibernate: bool) -> SysResult<()> {
    let ok = unsafe { SetSuspendState(hibernate, false, false) };
    if ok {
        Ok(())
    } else {
        Err(SysError::Unsupported("SetSuspendState failed".into()))
    }
}

pub fn log_off() -> SysResult<()> {
    unsafe { ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_MAJOR_OTHER) }
        .map_err(|e| SysError::win32("ExitWindowsEx(EWX_LOGOFF)", e))
}

pub fn shutdown(reboot: bool, force: bool) -> SysResult<()> {
    enable_shutdown_privilege()?;
    let mut flags = if reboot { EWX_REBOOT } else { EWX_SHUTDOWN };
    if force {
        flags |= EWX_FORCEIFHUNG;
    }
    unsafe { ExitWindowsEx(flags, SHTDN_REASON_MAJOR_OTHER) }
        .map_err(|e| SysError::win32("ExitWindowsEx", e))
}

pub fn execute_power_action(action: PowerAction) -> SysResult<()> {
    match action {
        PowerAction::Lock => lock_workstation(),
        PowerAction::Sleep => sleep(false),
        PowerAction::Hibernate => sleep(true),
        PowerAction::Restart => shutdown(true, false),
        PowerAction::Shutdown => shutdown(false, false),
        PowerAction::LogOff => log_off(),
    }
}

fn enable_shutdown_privilege() -> SysResult<()> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .map_err(|e| SysError::win32("OpenProcessToken", e))?;
    }
    let mut luid = windows::Win32::Foundation::LUID::default();
    let res = unsafe { LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut luid) };
    if let Err(e) = res {
        unsafe {
            let _ = CloseHandle(token);
        }
        return Err(SysError::win32("LookupPrivilegeValueW(SeShutdown)", e));
    }
    let tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let adj = unsafe { AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None) };
    unsafe {
        let _ = CloseHandle(token);
    }
    adj.map_err(|e| SysError::win32("AdjustTokenPrivileges", e))
}

// ============================================================================
// Private Font Loader (`AddFontResourceExW` `FR_PRIVATE`)
// ============================================================================

pub fn load_private_font(path: &Path) -> SysResult<usize> {
    if !path.is_file() {
        return Err(SysError::NotFound(format!("Font file not found: {}", path.display())));
    }
    let wide = to_wide_null(&path.to_string_lossy());
    let added = unsafe { AddFontResourceExW(PCWSTR(wide.as_ptr()), FR_PRIVATE, None) };
    if added == 0 {
        Err(SysError::Unsupported(format!(
            "AddFontResourceExW failed for {}",
            path.display()
        )))
    } else {
        Ok(added as usize)
    }
}

pub fn load_private_fonts_in_dir(dir: &Path) -> Vec<PathBuf> {
    let mut loaded = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return loaded;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc")) && load_private_font(&p).is_ok() {
            loaded.push(p);
        }
    }
    loaded
}

pub fn unload_private_font(path: &Path) -> bool {
    let wide = to_wide_null(&path.to_string_lossy());
    unsafe { RemoveFontResourceExW(PCWSTR(wide.as_ptr()), FR_PRIVATE.0, None) }.as_bool()
}

// ============================================================================
// Notification Bus (`ToastNotification` + WinRT `UserNotificationListener`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationAccessState {
    Unspecified,
    Allowed,
    Denied,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemNotification {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub timestamp_100ns: i64,
}

const IID_IXML_DOCUMENT_IO: GUID = GUID::from_u128(0x6cd0e74e_ee65_4489_9ebf_ca43e87ba637);
const IID_ITOAST_NOTIFICATION_FACTORY: GUID =
    GUID::from_u128(0x04124b20_82c6_4229_b109_fd9ed4662b53);

#[repr(C)]
struct IXmlDocumentIOVtbl {
    base: windows_core::IInspectable_Vtbl,
    load_xml: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IToastNotificationFactoryVtbl {
    base: windows_core::IInspectable_Vtbl,
    create_toast_notification:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT,
}

/// Dispatches a native Windows Toast notification via WinRT `XmlDocument` + `ToastNotificationManager`.
pub fn send_toast(app_id: &str, title: &str, body: &str) -> SysResult<()> {
    let _winrt = WinRtGuard::init()?;
    let xml_str = format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        xml_escape(title),
        xml_escape(body)
    );

    let xml_class = HSTRING::from("Windows.Data.Xml.Dom.XmlDocument");
    let xml_insp = unsafe { RoActivateInstance(&xml_class) }
        .map_err(|e| SysError::win32("RoActivateInstance(XmlDocument)", e))?;

    let mut io_raw: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { xml_insp.query(&IID_IXML_DOCUMENT_IO, &mut io_raw) };
    if hr.is_err() || io_raw.is_null() {
        return Err(SysError::win32(
            "QueryInterface(IXmlDocumentIO)",
            windows_core::Error::from_hresult(hr),
        ));
    }
    let xml_io = unsafe { IUnknown::from_raw(io_raw) };
    let xml_hstr = HSTRING::from(xml_str);
    unsafe {
        let vtbl = &*(xml_io.as_raw() as *const *const IXmlDocumentIOVtbl).read();
        let hr = (vtbl.load_xml)(xml_io.as_raw(), std::mem::transmute_copy(&xml_hstr));
        if hr.is_err() {
            return Err(SysError::win32(
                "IXmlDocumentIO::LoadXml",
                windows_core::Error::from_hresult(hr),
            ));
        }
    }

    let toast_class = HSTRING::from("Windows.UI.Notifications.ToastNotification");
    let activation_factory: IUnknown = unsafe { RoGetActivationFactory(&toast_class) }
        .map_err(|e| SysError::win32("RoGetActivationFactory(ToastNotification)", e))?;
    let mut factory_raw: *mut c_void = std::ptr::null_mut();
    let hr_fac = unsafe { activation_factory.query(&IID_ITOAST_NOTIFICATION_FACTORY, &mut factory_raw) };
    if hr_fac.is_err() || factory_raw.is_null() {
        return Err(SysError::win32(
            "QueryInterface(IToastNotificationFactory)",
            windows_core::Error::from_hresult(hr_fac),
        ));
    }
    let factory_unk = unsafe { IUnknown::from_raw(factory_raw) };
    let mut toast_raw: *mut c_void = std::ptr::null_mut();
    unsafe {
        let vtbl = &*(factory_unk.as_raw() as *const *const IToastNotificationFactoryVtbl).read();
        let hr = (vtbl.create_toast_notification)(
            factory_unk.as_raw(),
            xml_insp.as_raw(),
            &mut toast_raw,
        );
        if hr.is_err() || toast_raw.is_null() {
            return Err(SysError::win32(
                "IToastNotificationFactory::CreateToastNotification",
                windows_core::Error::from_hresult(hr),
            ));
        }
    }
    let toast = unsafe { ToastNotification::from_raw(toast_raw) };
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))
        .map_err(|e| SysError::win32("CreateToastNotifierWithId", e))?;
    notifier
        .Show(&toast)
        .map_err(|e| SysError::win32("ToastNotifier::Show", e))?;
    Ok(())
}

pub fn check_notification_listener(request_if_unspecified: bool) -> SysResult<NotificationAccessState> {
    let _winrt = WinRtGuard::init()?;
    let listener = UserNotificationListener::Current()
        .map_err(|e| SysError::win32("UserNotificationListener::Current", e))?;
    let mut status = listener
        .GetAccessStatus()
        .map_err(|e| SysError::win32("GetAccessStatus", e))?;
    if request_if_unspecified && status == UserNotificationListenerAccessStatus::Unspecified {
        if let Ok(op) = listener.RequestAccessAsync() {
            if let Ok(new_status) = op.join() {
                status = new_status;
            }
        }
    }
    Ok(match status {
        UserNotificationListenerAccessStatus::Allowed => NotificationAccessState::Allowed,
        UserNotificationListenerAccessStatus::Denied => NotificationAccessState::Denied,
        _ => NotificationAccessState::Unspecified,
    })
}

pub fn list_notifications() -> SysResult<Vec<SystemNotification>> {
    let _winrt = WinRtGuard::init()?;
    let listener = UserNotificationListener::Current()
        .map_err(|e| SysError::win32("UserNotificationListener::Current", e))?;
    if listener.GetAccessStatus()? != UserNotificationListenerAccessStatus::Allowed {
        return Ok(Vec::new());
    }
    let items = listener
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .join()?;
    let count = items.Size().unwrap_or(0);
    let mut out = Vec::with_capacity(count as usize);

    for i in 0..count {
        let Ok(un) = items.GetAt(i) else {
            continue;
        };
        let id = un.Id().unwrap_or(0);
        let timestamp_100ns = un.CreationTime().map(|dt| dt.UniversalTime).unwrap_or(0);
        let mut texts = Vec::new();
        if let Ok(notif) = un.Notification() {
            if let Ok(vis) = notif.Visual() {
                if let Ok(bindings) = vis.Bindings() {
                    if let Ok(b) = bindings.GetAt(0) {
                        if let Ok(elems) = b.GetTextElements() {
                            for j in 0..elems.Size().unwrap_or(0) {
                                if let Ok(el) = elems.GetAt(j) {
                                    if let Ok(t) = el.Text() {
                                        let s = t.to_string();
                                        if !s.is_empty() {
                                            texts.push(s);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let title = texts.first().cloned().unwrap_or_default();
        let body = if texts.len() > 1 {
            texts[1..].join(" ")
        } else {
            String::new()
        };
        out.push(SystemNotification {
            id,
            title,
            body,
            timestamp_100ns,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_parser_parses_modifiers_and_keys() {
        let hk = parse_hotkey(1, "Ctrl+Alt+Space").unwrap();
        assert_eq!(hk.id, 1);
        assert_eq!(hk.vk, 0x20);
        assert_ne!(hk.modifiers & MOD_CONTROL.0, 0);
        assert_ne!(hk.modifiers & MOD_ALT.0, 0);

        let f12 = parse_hotkey(2, "Win+Shift+F12").unwrap();
        assert_eq!(f12.vk, 0x7B);
        assert_ne!(f12.modifiers & MOD_WIN.0, 0);
        assert!(parse_hotkey(3, "Ctrl+").is_err());
    }

    #[test]
    fn winget_upgrade_output_parses_cleanly() {
        let sample = "\r   - \r   \\ \rName                          Id                             Version  Available Source\n-------------------------------------------------------------------------------------------------\nGit                           Git.Git                        2.45.0   2.47.1    winget\nMozilla Firefox (x64 en-US)   Mozilla.Firefox                130.0    132.0.1   winget\n2 upgrades available.\n";
        let pkgs = parse_winget_upgrade_output(sample);
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].id, "Git.Git");
        assert_eq!(pkgs[0].version, "2.45.0");
        assert_eq!(pkgs[0].available, "2.47.1");
        assert_eq!(pkgs[1].name, "Mozilla Firefox (x64 en-US)");
    }

    #[test]
    fn ffmpeg_args_builder_includes_region_and_audio() {
        let args = ScreenRecorder::build_ffmpeg_args(
            Path::new("C:\\temp\\out.mp4"),
            true,
            Some(RectI32::from_xywh(100, 200, 1281, 720)),
            60,
        );
        assert!(args.contains(&"gdigrab".to_string()));
        assert!(args.contains(&"1280x720".to_string())); // rounded even width for libx264
        assert!(args.contains(&"wasapi".to_string()));
    }
}
