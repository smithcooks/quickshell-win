//! Win32 window enumeration (`DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`),
//! window control, DWM live thumbnails (`DwmRegisterThumbnail`), `SHAppBarMessage` screen reserve,
//! and fast DXGI Desktop Duplication / GDI `CreateDIBSection` screen & region capture.

use crate::util::{ComGuard, wide_slice_to_string};
use crate::{SysError, SysResult};
use qs_core::config::ScreenEdge;
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::PathBuf;
use windows_core::{BOOL, GUID, Interface, PCWSTR, w};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter, IDXGIDevice, IDXGIOutput,
    IDXGIOutput1, IDXGIResource,
};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_VISIBLE, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn ProcessIdToSessionId(dw_process_id: u32, p_session_id: *mut u32) -> i32;
}
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_CONTROL, VK_LEFT, VK_LWIN, VK_RIGHT,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    APPBARDATA, IVirtualDesktopManager, SHAppBarMessage, VirtualDesktopManager,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
    PostMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SPI_GETDESKWALLPAPER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RectI32 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI32 {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn from_xywh(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }

    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub const fn to_win32(self) -> RECT {
        RECT {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }

    pub const fn from_win32(r: RECT) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe_name: String,
    pub pid: u32,
    pub rect: RectI32,
    pub extended_rect: RectI32,
    pub is_visible: bool,
    pub is_iconic: bool,
    pub is_maximized: bool,
    pub is_cloaked: bool,
    pub workspace_index: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct VirtualDesktopState {
    pub count: usize,
    pub active_index: usize,
    pub desktop_guids: Vec<[u8; 16]>,
}

fn reg_read_binary(subkey: PCWSTR, value_name: PCWSTR) -> Option<Vec<u8>> {
    let mut hkey = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey) };
    if ok.is_err() {
        return None;
    }
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut reg_type),
            None,
            Some(&mut len),
        )
    };
    if q1.is_err() || reg_type != REG_BINARY || len == 0 || len > 64 * 1024 {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q2.is_err() {
        return None;
    }
    buf.truncate(len as usize);
    Some(buf)
}

fn guid_to_bytes(g: &GUID) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&g.data1.to_le_bytes());
    out[4..6].copy_from_slice(&g.data2.to_le_bytes());
    out[6..8].copy_from_slice(&g.data3.to_le_bytes());
    out[8..16].copy_from_slice(&g.data4);
    out
}

/// Queries active Windows 10 Virtual Desktop count, ordered GUID list, and active index.
pub fn virtual_desktop_state() -> VirtualDesktopState {
    let ids_raw = reg_read_binary(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops"),
        w!("VirtualDesktopIDs"),
    )
    .unwrap_or_default();

    let mut desktop_guids = Vec::new();
    for chunk in ids_raw.chunks_exact(16) {
        let mut g = [0u8; 16];
        g.copy_from_slice(chunk);
        desktop_guids.push(g);
    }

    let mut sid = 0u32;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) };
    let session_subkey: Vec<u16> = format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo\\{sid}\\VirtualDesktops"
    )
    .encode_utf16()
    .chain(std::iter::once(0))
    .collect();

    let cur_raw = reg_read_binary(PCWSTR(session_subkey.as_ptr()), w!("CurrentVirtualDesktop"))
        .or_else(|| {
            reg_read_binary(
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops"),
                w!("CurrentVirtualDesktop"),
            )
        });

    let active_index = if let Some(cur) = cur_raw.filter(|b| b.len() >= 16) {
        desktop_guids
            .iter()
            .position(|g| g[..] == cur[..16])
            .unwrap_or(0)
    } else {
        0
    };

    let count = desktop_guids.len().max(1);
    VirtualDesktopState {
        count,
        active_index: active_index.min(count - 1),
        desktop_guids,
    }
}

/// Switches Windows 10 Virtual Desktops via synthesized `Ctrl+Win+Left`/`Right` steps.
pub fn switch_virtual_desktop(current_idx: usize, target_idx: usize) -> SysResult<()> {
    if current_idx == target_idx {
        return Ok(());
    }
    let arrow = if target_idx > current_idx {
        VK_RIGHT
    } else {
        VK_LEFT
    };
    let steps = current_idx.abs_diff(target_idx).min(12);
    let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    for _ in 0..steps {
        let seq = [
            make_key(VK_CONTROL, false),
            make_key(VK_LWIN, false),
            make_key(arrow, false),
            make_key(arrow, true),
            make_key(VK_LWIN, true),
            make_key(VK_CONTROL, true),
        ];
        unsafe {
            SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        }
    }
    Ok(())
}

/// Queries Windows's current desktop wallpaper path (or `%APPDATA%\...\TranscodedWallpaper`).
pub fn windows_system_wallpaper() -> Option<PathBuf> {
    let mut buf = [0u16; 520];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr().cast()),
            Default::default(),
        )
    };
    if ok.is_ok() {
        let path_str = wide_slice_to_string(&buf);
        if !path_str.is_empty() {
            let p = PathBuf::from(path_str);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let transcoded = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Themes")
            .join("TranscodedWallpaper");
        if transcoded.is_file() {
            return Some(transcoded);
        }
    }
    None
}

struct EnumCtx {
    include_cloaked: bool,
    desktop_guids: Vec<[u8; 16]>,
    vdm: Option<IVirtualDesktopManager>,
    windows: Vec<WindowInfo>,
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx) };
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }

    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
        return BOOL(1);
    }

    let mut cloaked_val: u32 = 0;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked_val as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    let is_cloaked = cloaked_val != 0;
    if is_cloaked && !ctx.include_cloaked {
        return BOOL(1);
    }

    let mut title_buf = [0u16; 512];
    let tlen = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    if tlen <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);

    let mut raw_rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut raw_rect) }.is_err() {
        return BOOL(1);
    }
    let mut ext_rect = raw_rect;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut ext_rect as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let exe_name = process_exe_name(pid).unwrap_or_default();
    let workspace_index = ctx.vdm.as_ref().and_then(|mgr| {
        unsafe { mgr.GetWindowDesktopId(hwnd) }
            .ok()
            .and_then(|guid| {
                let bytes = guid_to_bytes(&guid);
                ctx.desktop_guids.iter().position(|g| *g == bytes)
            })
    });

    ctx.windows.push(WindowInfo {
        hwnd: hwnd.0 as isize,
        title,
        exe_name,
        pid,
        rect: RectI32::from_win32(raw_rect),
        extended_rect: RectI32::from_win32(ext_rect),
        is_visible: true,
        is_iconic: unsafe { IsIconic(hwnd) }.as_bool(),
        is_maximized: unsafe { IsZoomed(hwnd) }.as_bool(),
        is_cloaked,
        workspace_index,
    });
    BOOL(1)
}

fn process_exe_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_FORMAT(0),
            windows_core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
    };
    unsafe {
        let _ = CloseHandle(proc_handle);
    }
    if !ok || len == 0 {
        return None;
    }
    let full = wide_slice_to_string(&buf[..len as usize]);
    let name = std::path::Path::new(&full)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&full)
        .to_string();
    Some(name)
}

pub fn enumerate_windows(include_cloaked: bool) -> Vec<WindowInfo> {
    let _com = if include_cloaked { ComGuard::init_mta().ok() } else { None };
    let vds = if include_cloaked {
        virtual_desktop_state()
    } else {
        VirtualDesktopState::default()
    };
    let vdm = if include_cloaked {
        unsafe { CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok()
    } else {
        None
    };
    let mut ctx = EnumCtx {
        include_cloaked,
        desktop_guids: vds.desktop_guids,
        vdm,
        windows: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_window_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.windows
}

/// Enumerates visible windows plus cloaked windows belonging to real Windows 10 Virtual Desktops.
pub fn enumerate_workspace_windows() -> Vec<WindowInfo> {
    enumerate_windows(true)
        .into_iter()
        .filter(|w| !w.is_cloaked || w.workspace_index.is_some())
        .collect()
}

fn hwnd_from_isize(hwnd: isize) -> SysResult<HWND> {
    if hwnd == 0 {
        Err(SysError::InvalidArg("Invalid null HWND".into()))
    } else {
        Ok(HWND(hwnd as *mut c_void))
    }
}

pub fn focus_window(hwnd: isize) -> SysResult<()> {
    let h = hwnd_from_isize(hwnd)?;
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let ok = SetForegroundWindow(h).as_bool();
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
        if ok {
            Ok(())
        } else {
            Err(SysError::Unsupported("SetForegroundWindow denied by OS".into()))
        }
    }
}

pub fn minimize_window(hwnd: isize) -> SysResult<()> {
    let h = hwnd_from_isize(hwnd)?;
    unsafe {
        let _ = ShowWindow(h, SW_MINIMIZE);
    }
    Ok(())
}

pub fn maximize_or_restore_window(hwnd: isize) -> SysResult<()> {
    let h = hwnd_from_isize(hwnd)?;
    unsafe {
        let cmd = if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
        let _ = ShowWindow(h, cmd);
    }
    Ok(())
}

pub fn close_window(hwnd: isize) -> SysResult<()> {
    let h = hwnd_from_isize(hwnd)?;
    unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))? };
    Ok(())
}

pub fn move_resize_window(hwnd: isize, x: i32, y: i32, width: i32, height: i32) -> SysResult<()> {
    let h = hwnd_from_isize(hwnd)?;
    unsafe {
        SetWindowPos(
            h,
            None,
            x,
            y,
            width.max(64),
            height.max(48),
            SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

// ============================================================================
// DWM Live Thumbnail Binding
// ============================================================================

#[derive(Debug)]
pub struct DwmThumbnail {
    handle: isize,
}

impl DwmThumbnail {
    pub fn register(dest_hwnd: isize, src_hwnd: isize) -> SysResult<Self> {
        let dst = hwnd_from_isize(dest_hwnd)?;
        let src = hwnd_from_isize(src_hwnd)?;
        let handle = unsafe { DwmRegisterThumbnail(dst, src) }
            .map_err(|e| SysError::win32("DwmRegisterThumbnail", e))?;
        Ok(Self { handle })
    }

    pub fn update(
        &self,
        dest_rect: RectI32,
        src_rect: Option<RectI32>,
        opacity: u8,
        visible: bool,
    ) -> SysResult<()> {
        let mut flags = DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE;
        if src_rect.is_some() {
            flags |= DWM_TNP_RECTSOURCE;
        }
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: flags,
            rcDestination: dest_rect.to_win32(),
            rcSource: src_rect.unwrap_or_default().to_win32(),
            opacity,
            fVisible: BOOL(if visible { 1 } else { 0 }),
            fSourceClientAreaOnly: BOOL(0),
        };
        unsafe { DwmUpdateThumbnailProperties(self.handle, &props) }
            .map_err(|e| SysError::win32("DwmUpdateThumbnailProperties", e))
    }

    pub fn query_source_size(&self) -> SysResult<(i32, i32)> {
        let sz = unsafe { DwmQueryThumbnailSourceSize(self.handle) }
            .map_err(|e| SysError::win32("DwmQueryThumbnailSourceSize", e))?;
        Ok((sz.cx, sz.cy))
    }
}

impl Drop for DwmThumbnail {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
        }
    }
}

// ============================================================================
// `SHAppBarMessage` Work-Area Reservation Helper
// ============================================================================

pub struct AppBarReserve {
    hwnd: HWND,
    registered: bool,
}

impl AppBarReserve {
    pub fn register(
        hwnd: isize,
        edge: ScreenEdge,
        thickness_px: i32,
        monitor_rect: RectI32,
        callback_msg: u32,
    ) -> SysResult<(Self, RectI32)> {
        let h = hwnd_from_isize(hwnd)?;
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: h,
            uCallbackMessage: callback_msg,
            ..Default::default()
        };
        let created = unsafe { SHAppBarMessage(ABM_NEW, &mut abd) };
        if created == 0 {
            return Err(SysError::Unsupported("SHAppBarMessage(ABM_NEW) failed".into()));
        }
        let mut bar = Self {
            hwnd: h,
            registered: true,
        };
        let rect = bar.update_pos(edge, thickness_px, monitor_rect);
        Ok((bar, rect))
    }

    pub fn update_pos(
        &mut self,
        edge: ScreenEdge,
        thickness_px: i32,
        monitor_rect: RectI32,
    ) -> RectI32 {
        let desired = compute_appbar_rect(edge, thickness_px.max(1), monitor_rect);
        let u_edge = match edge {
            ScreenEdge::Left => ABE_LEFT,
            ScreenEdge::Top => ABE_TOP,
            ScreenEdge::Right => ABE_RIGHT,
            ScreenEdge::Bottom => ABE_BOTTOM,
        };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: u_edge,
            rc: desired.to_win32(),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            // Re-enforce thickness after OS adjusts colliding appbars
            match edge {
                ScreenEdge::Top => abd.rc.bottom = abd.rc.top + thickness_px.max(1),
                ScreenEdge::Bottom => abd.rc.top = abd.rc.bottom - thickness_px.max(1),
                ScreenEdge::Left => abd.rc.right = abd.rc.left + thickness_px.max(1),
                ScreenEdge::Right => abd.rc.left = abd.rc.right - thickness_px.max(1),
            }
            let _ = SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
        RectI32::from_win32(abd.rc)
    }

    pub fn unregister(&mut self) {
        if self.registered {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            unsafe {
                let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.registered = false;
        }
    }
}

impl Drop for AppBarReserve {
    fn drop(&mut self) {
        self.unregister();
    }
}

pub fn compute_appbar_rect(edge: ScreenEdge, thickness_px: i32, monitor: RectI32) -> RectI32 {
    match edge {
        ScreenEdge::Top => RectI32::new(monitor.left, monitor.top, monitor.right, monitor.top + thickness_px),
        ScreenEdge::Bottom => RectI32::new(monitor.left, monitor.bottom - thickness_px, monitor.right, monitor.bottom),
        ScreenEdge::Left => RectI32::new(monitor.left, monitor.top, monitor.left + thickness_px, monitor.bottom),
        ScreenEdge::Right => RectI32::new(monitor.right - thickness_px, monitor.top, monitor.right, monitor.bottom),
    }
}

// ============================================================================
// Screen & Region Capture (DXGI Desktop Duplication + Fast GDI CreateDIBSection)
// ============================================================================

#[derive(Debug, Clone)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl CapturedImage {
    /// Converts top-down BGRA8888 pixels to RGBA8888.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(self.bgra.len());
        for px in self.bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        rgba
    }

    /// Encodes top-down BGRA image as an uncompressed 32-bit Windows BMP.
    pub fn encode_bmp(&self) -> Vec<u8> {
        let pixel_bytes = (self.width as usize) * (self.height as usize) * 4;
        let file_size = 54 + pixel_bytes;
        let mut out = Vec::with_capacity(file_size);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(file_size as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER size
        out.extend_from_slice(&(self.width as i32).to_le_bytes());
        out.extend_from_slice(&(-(self.height as i32)).to_le_bytes()); // top-down
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 16]);
        out.extend_from_slice(&self.bgra[..pixel_bytes.min(self.bgra.len())]);
        out
    }
}

/// Captures an arbitrary virtual-screen rectangle as top-down BGRA8888 using GDI `CreateDIBSection` + `BitBlt`.
pub fn capture_region_bgra(x: i32, y: i32, width: i32, height: i32) -> SysResult<CapturedImage> {
    if width <= 0 || height <= 0 {
        return Err(SysError::InvalidArg("Capture width/height must be > 0".into()));
    }
    let w = width as u32;
    let h = height as u32;

    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return Err(SysError::Unsupported("GetDC(None) failed".into()));
    }
    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    if mem_dc.is_invalid() {
        unsafe { ReleaseDC(None, screen_dc) };
        return Err(SysError::Unsupported("CreateCompatibleDC failed".into()));
    }

    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height, // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };

    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let hbmp = unsafe {
        CreateDIBSection(
            Some(mem_dc),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        )
    };

    let Ok(hbmp) = hbmp else {
        unsafe {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
        }
        return Err(SysError::Unsupported("CreateDIBSection failed".into()));
    };

    let old_obj = unsafe { SelectObject(mem_dc, hbmp.into()) };
    let blit_res = unsafe {
        BitBlt(
            mem_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            x,
            y,
            SRCCOPY | CAPTUREBLT,
        )
    };

    let byte_len = (w as usize) * (h as usize) * 4;
    let mut bgra = vec![0u8; byte_len];
    if blit_res.is_ok() && !bits_ptr.is_null() {
        unsafe {
            std::ptr::copy_nonoverlapping(bits_ptr as *const u8, bgra.as_mut_ptr(), byte_len);
            // Ensure alpha channel is opaque for GDI captures
            for px in bgra.chunks_exact_mut(4) {
                if px[3] == 0 {
                    px[3] = 255;
                }
            }
        }
    }

    unsafe {
        let _ = SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }

    blit_res.map_err(|e| SysError::win32("BitBlt", e))?;
    Ok(CapturedImage {
        width: w,
        height: h,
        bgra,
    })
}

/// Captures the screen (or virtual desktop) trying DXGI Desktop Duplication first and falling back to GDI.
pub fn capture_screen_bgra(region: Option<RectI32>) -> SysResult<CapturedImage> {
    if region.is_none() {
        if let Ok(img) = capture_primary_dxgi_duplication() {
            return Ok(img);
        }
    }
    let rect = region.unwrap_or_else(|| unsafe {
        RectI32::from_xywh(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    });
    capture_region_bgra(rect.left, rect.top, rect.width(), rect.height())
}

fn capture_primary_dxgi_duplication() -> SysResult<CapturedImage> {
    let _com = ComGuard::init_mta()?;
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let levels = [D3D_FEATURE_LEVEL_11_0];
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .map_err(|e| SysError::win32("D3D11CreateDevice", e))?;
    }

    let device = device.ok_or_else(|| SysError::Unsupported("No D3D11 device".into()))?;
    let context = context.ok_or_else(|| SysError::Unsupported("No D3D11 context".into()))?;
    let dxgi_dev: IDXGIDevice = device.cast()?;
    let adapter: IDXGIAdapter = unsafe { dxgi_dev.GetAdapter()? };
    let output: IDXGIOutput = unsafe { adapter.EnumOutputs(0)? };
    let output1: IDXGIOutput1 = output.cast()?;
    let dupl = unsafe { output1.DuplicateOutput(&device)? };

    let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
    let mut desktop_res: Option<IDXGIResource> = None;
    // Try up to 3 quick frames (DXGI often returns wait timeout before first desktop flip)
    let mut acquired = false;
    for _ in 0..3 {
        match unsafe { dupl.AcquireNextFrame(120, &mut frame_info, &mut desktop_res) } {
            Ok(()) => {
                acquired = true;
                break;
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
            Err(e) => return Err(SysError::win32("AcquireNextFrame", e)),
        }
    }
    if !acquired {
        return Err(SysError::Unsupported("DXGI duplication timed out".into()));
    }

    let res = (|| -> SysResult<CapturedImage> {
        let tex_src: ID3D11Texture2D = desktop_res
            .ok_or_else(|| SysError::Unsupported("Empty DXGI frame".into()))?
            .cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex_src.GetDesc(&mut desc) };

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: desc.Width,
            Height: desc.Height,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: desc.SampleDesc,
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut staging))? };
        let staging = staging.ok_or_else(|| SysError::Unsupported("Staging texture nil".into()))?;
        unsafe { context.CopyResource(&staging, &tex_src) };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))? };
        let row_bytes = (desc.Width as usize) * 4;
        let mut bgra = vec![0u8; row_bytes * (desc.Height as usize)];
        unsafe {
            let src = mapped.pData as *const u8;
            let pitch = mapped.RowPitch as usize;
            for y in 0..(desc.Height as usize) {
                std::ptr::copy_nonoverlapping(
                    src.add(y * pitch),
                    bgra.as_mut_ptr().add(y * row_bytes),
                    row_bytes,
                );
            }
            context.Unmap(&staging, 0);
        }
        Ok(CapturedImage {
            width: desc.Width,
            height: desc.Height,
            bgra,
        })
    })();

    unsafe {
        let _ = dupl.ReleaseFrame();
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appbar_rect_calculation_matches_edges() {
        let mon = RectI32::new(0, 0, 1920, 1080);
        assert_eq!(
            compute_appbar_rect(ScreenEdge::Top, 40, mon),
            RectI32::new(0, 0, 1920, 40)
        );
        assert_eq!(
            compute_appbar_rect(ScreenEdge::Bottom, 40, mon),
            RectI32::new(0, 1040, 1920, 1080)
        );
        assert_eq!(
            compute_appbar_rect(ScreenEdge::Left, 48, mon),
            RectI32::new(0, 0, 48, 1080)
        );
    }

    #[test]
    fn enumerate_windows_and_gdi_region_capture_work() {
        let _wins = enumerate_windows(false);
        let vds = virtual_desktop_state();
        assert!(vds.count >= 1);
        assert!(vds.active_index < vds.count);
        if let Ok(img) = capture_region_bgra(0, 0, 16, 16) {
            assert_eq!(img.width, 16);
            assert_eq!(img.height, 16);
            assert_eq!(img.bgra.len(), 16 * 16 * 4);
            let bmp = img.encode_bmp();
            assert_eq!(&bmp[..2], b"BM");
        }
    }
}
