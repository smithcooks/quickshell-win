//! Borderless Win32 + DirectComposition + Direct2D 1.3 + D3D11 RTV layered windows
//! with `SHAppBarMessage` screen-edge reservation and 0%-CPU idle message pumping.

use crate::canvas::DrawCtx;
use crate::device::GpuContext;
use crate::{Point, Rect, RenderError, Result};
use qs_core::config::ScreenEdge;
use std::collections::VecDeque;
use std::sync::OnceLock;
use windows::Win32::Foundation::{
    DXGI_STATUS_OCCLUDED, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromWindow, PAINTSTRUCT, ScreenToClient, ValidateRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS,
    ABN_POSCHANGED, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_EXSTYLE, GWLP_USERDATA,
    GetSystemMetrics, GetWindowLongPtrW, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
    LoadCursorW, MA_NOACTIVATE, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    WHEEL_DELTA, WINDOW_EX_STYLE,
    WINDOWPOS, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_PAINT, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SIZE, WM_USER, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_VISIBLE,
};
use windows_core::{HSTRING, Interface, w};

const WM_APPBAR_NOTIFY: u32 = WM_USER + 42;
const D2DERR_RECREATE_TARGET_CODE: i32 = 0x8899000C_u32 as i32;

/// Semantic role of a shell layer window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowRole {
    Wallpaper,
    DesktopWidget,
    Bar,
    Dock,
    Panel,
    EdgeLine,
    WorkspaceDisc,
    Osd,
    Notification,
    Launcher,
    Overlay,
}

/// Stacking layer for [`LayerWindow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ZOrder {
    Bottom,
    #[default]
    Normal,
    Top,
    Overlay,
}

/// Screen edge for `SHAppBarMessage` space reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppBarEdge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl AppBarEdge {
    fn to_u32(self) -> u32 {
        match self {
            Self::Top => ABE_TOP,
            Self::Bottom => ABE_BOTTOM,
            Self::Left => ABE_LEFT,
            Self::Right => ABE_RIGHT,
        }
    }
}

impl From<ScreenEdge> for AppBarEdge {
    fn from(edge: ScreenEdge) -> Self {
        match edge {
            ScreenEdge::Top => Self::Top,
            ScreenEdge::Bottom => Self::Bottom,
            ScreenEdge::Left => Self::Left,
            ScreenEdge::Right => Self::Right,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Input and lifecycle events queued by [`LayerWindow`]'s `WndProc`.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowEvent {
    Resized(u32, u32),
    Moved(i32, i32),
    MouseMove(Point),
    MouseLeave,
    MouseDown { button: MouseButton, pos: Point },
    MouseUp { button: MouseButton, pos: Point },
    MouseWheel { delta: f32, pos: Point },
    KeyDown(u16),
    KeyUp(u16),
    Char(char),
    DpiChanged(u32),
    DisplayChanged,
    AppBarPosChanged,
    CloseRequested,
}

/// Construction parameters for [`LayerWindow`].
#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    pub role: WindowRole,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub z_order: ZOrder,
    pub click_through: bool,
    pub no_activate: bool,
    pub visible: bool,
}

impl WindowConfig {
    pub fn for_role(
        role: WindowRole,
        title: impl Into<String>,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Self {
        let (z_order, click_through, no_activate) = match role {
            WindowRole::Wallpaper => (ZOrder::Bottom, true, true),
            WindowRole::DesktopWidget => (ZOrder::Bottom, false, true),
            WindowRole::Bar | WindowRole::Dock | WindowRole::EdgeLine | WindowRole::WorkspaceDisc => {
                (ZOrder::Top, false, true)
            }
            WindowRole::Osd => (ZOrder::Overlay, true, true),
            WindowRole::Notification => (ZOrder::Overlay, false, true),
            WindowRole::Panel | WindowRole::Launcher => (ZOrder::Top, false, false),
            WindowRole::Overlay => (ZOrder::Overlay, false, true),
        };
        Self {
            title: title.into(),
            role,
            x,
            y,
            width: width.max(1),
            height: height.max(1),
            z_order,
            click_through,
            no_activate,
            visible: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveAppBar {
    edge: AppBarEdge,
    thickness_px: i32,
}

struct WindowSharedState {
    events: VecDeque<WindowEvent>,
    needs_redraw: bool,
    tracking_mouse: bool,
    z_order: ZOrder,
    no_activate: bool,
}

/// Borderless DirectComposition + Direct2D + D3D11 RTV layered Win32 window.
pub struct LayerWindow {
    hwnd: HWND,
    role: WindowRole,
    width: u32,
    height: u32,
    dpi: u32,
    z_order: ZOrder,
    click_through: bool,
    no_activate: bool,
    visible: bool,
    appbar: Option<ActiveAppBar>,

    d3d_device: ID3D11Device,
    d2d_factory: ID2D1Factory1,
    d2d_context: ID2D1DeviceContext,
    dcomp: IDCompositionDevice,
    dcomp_target: IDCompositionTarget,
    dcomp_visual: IDCompositionVisual,
    swapchain: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    target_bitmap: Option<ID2D1Bitmap1>,

    // Pinned heap state referenced via GWLP_USERDATA; freed after DestroyWindow in Drop.
    state: Box<WindowSharedState>,
}

impl LayerWindow {
    pub fn new(gpu: &GpuContext, config: WindowConfig) -> Result<Self> {
        let class_name = ensure_window_class()?;
        let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();

        let w = config.width.max(1);
        let h = config.height.max(1);

        let mut ex_style = WS_EX_TOOLWINDOW.0 | WS_EX_NOREDIRECTIONBITMAP.0;
        if matches!(config.z_order, ZOrder::Top | ZOrder::Overlay) {
            ex_style |= WS_EX_TOPMOST.0;
        }
        if config.no_activate {
            ex_style |= WS_EX_NOACTIVATE.0;
        }
        if config.click_through {
            ex_style |= WS_EX_TRANSPARENT.0;
        }
        let mut style = WS_POPUP.0;
        if config.visible {
            style |= WS_VISIBLE.0;
        }

        let mut state = Box::new(WindowSharedState {
            events: VecDeque::new(),
            needs_redraw: true,
            tracking_mouse: false,
            z_order: config.z_order,
            no_activate: config.no_activate,
        });

        let title = HSTRING::from(config.title.as_str());
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(ex_style),
                class_name,
                &title,
                windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style),
                config.x,
                config.y,
                w as i32,
                h as i32,
                None,
                None,
                Some(hinstance),
                None,
            )?
        };

        unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&mut *state as *mut WindowSharedState) as isize,
            );
        }

        // Apply exact Z-order (including HWND_BOTTOM for Wallpaper / DesktopWidget).
        apply_z_order(hwnd, config.z_order)?;
        if config.visible {
            unsafe {
                let _ = ShowWindow(
                    hwnd,
                    if config.no_activate {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_SHOW
                    },
                );
            }
        }

        let dpi = unsafe {
            let d = GetDpiForWindow(hwnd);
            if d == 0 { 96 } else { d }
        };

        let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };

        let swapchain = unsafe {
            gpu.dxgi_factory()
                .CreateSwapChainForComposition(gpu.d3d_device(), &sc_desc, None)?
        };

        let dcomp_target = unsafe { gpu.dcomp().CreateTargetForHwnd(hwnd, true)? };
        let dcomp_visual = unsafe { gpu.dcomp().CreateVisual()? };
        unsafe {
            dcomp_visual.SetContent(&swapchain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            gpu.dcomp().Commit()?;
        }

        let d2d_context = gpu.d2d_context().clone();

        let mut win = Self {
            hwnd,
            role: config.role,
            width: w,
            height: h,
            dpi,
            z_order: config.z_order,
            click_through: config.click_through,
            no_activate: config.no_activate,
            visible: config.visible,
            appbar: None,
            d3d_device: gpu.d3d_device().clone(),
            d2d_factory: gpu.d2d_factory().clone(),
            d2d_context,
            dcomp: gpu.dcomp().clone(),
            dcomp_target,
            dcomp_visual,
            swapchain,
            rtv: None,
            target_bitmap: None,
            state,
        };
        win.bind_backbuffer_targets()?;
        Ok(win)
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn role(&self) -> WindowRole {
        self.role
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn rect_local(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width as f32, self.height as f32)
    }

    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    pub fn dpi_scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    pub fn d2d_context(&self) -> &ID2D1DeviceContext {
        &self.d2d_context
    }

    pub fn rtv(&self) -> Option<&ID3D11RenderTargetView> {
        self.rtv.as_ref()
    }

    pub fn swapchain(&self) -> &IDXGISwapChain1 {
        &self.swapchain
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_click_through(&self) -> bool {
        self.click_through
    }

    pub fn z_order(&self) -> ZOrder {
        self.z_order
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        unsafe {
            let cmd = if !visible {
                SW_HIDE
            } else if self.no_activate {
                SW_SHOWNOACTIVATE
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(self.hwnd, cmd);
        }
        if visible {
            self.state.needs_redraw = true;
        }
    }

    pub fn set_click_through(&mut self, enabled: bool) -> Result<()> {
        if self.click_through == enabled {
            return Ok(());
        }
        self.click_through = enabled;
        unsafe {
            let cur = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let next = if enabled {
                cur | (WS_EX_TRANSPARENT.0 as isize)
            } else {
                cur & !(WS_EX_TRANSPARENT.0 as isize)
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )?;
        }
        Ok(())
    }

    pub fn set_no_activate(&mut self, enabled: bool) -> Result<()> {
        if self.no_activate == enabled {
            return Ok(());
        }
        self.no_activate = enabled;
        self.state.no_activate = enabled;
        unsafe {
            let cur = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let next = if enabled {
                cur | (WS_EX_NOACTIVATE.0 as isize)
            } else {
                cur & !(WS_EX_NOACTIVATE.0 as isize)
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )?;
        }
        Ok(())
    }

    pub fn focus(&self) {
        if !self.no_activate && self.visible {
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn set_z_order(&mut self, z_order: ZOrder) -> Result<()> {
        self.z_order = z_order;
        self.state.z_order = z_order;
        apply_z_order(self.hwnd, z_order)
    }

    /// Moves and resizes both the Win32 HWND and the DXGI swapchain backbuffers.
    pub fn set_bounds(&mut self, x: i32, y: i32, width: u32, height: u32) -> Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                w as i32,
                h as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        self.resize(w, h)
    }

    /// Resizes the DXGI swapchain and rebinds both the D3D11 RTV and Direct2D target bitmap.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        if w == self.width && h == self.height && self.target_bitmap.is_some() {
            return Ok(());
        }
        unsafe { self.d2d_context.SetTarget(None) };
        self.target_bitmap = None;
        self.rtv = None;

        unsafe {
            self.swapchain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
        }
        self.width = w;
        self.height = h;
        self.bind_backbuffer_targets()?;
        self.state.needs_redraw = true;
        Ok(())
    }

    /// Reserves desktop work-area space on `edge` using Win32 `SHAppBarMessage` and repositions
    /// the window into the reserved strip. Automatically released on [`Drop`].
    pub fn reserve_appbar(&mut self, edge: AppBarEdge, thickness_px: i32) -> Result<Rect> {
        let thickness = thickness_px.max(1);
        let mon = self.monitor_bounds();

        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: WM_APPBAR_NOTIFY,
            uEdge: edge.to_u32(),
            rc: RECT {
                left: mon.x as i32,
                top: mon.y as i32,
                right: mon.right() as i32,
                bottom: mon.bottom() as i32,
            },
            lParam: LPARAM(0),
        };

        if self.appbar.is_none() {
            unsafe {
                SHAppBarMessage(ABM_NEW, &mut abd);
            }
        }

        match edge {
            AppBarEdge::Top => abd.rc.bottom = abd.rc.top + thickness,
            AppBarEdge::Bottom => abd.rc.top = abd.rc.bottom - thickness,
            AppBarEdge::Left => abd.rc.right = abd.rc.left + thickness,
            AppBarEdge::Right => abd.rc.left = abd.rc.right - thickness,
        }

        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        }
        match edge {
            AppBarEdge::Top => abd.rc.bottom = abd.rc.top + thickness,
            AppBarEdge::Bottom => abd.rc.top = abd.rc.bottom - thickness,
            AppBarEdge::Left => abd.rc.right = abd.rc.left + thickness,
            AppBarEdge::Right => abd.rc.left = abd.rc.right - thickness,
        }
        unsafe {
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }

        self.appbar = Some(ActiveAppBar {
            edge,
            thickness_px: thickness,
        });

        let w = (abd.rc.right - abd.rc.left).max(1) as u32;
        let h = (abd.rc.bottom - abd.rc.top).max(1) as u32;
        self.set_bounds(abd.rc.left, abd.rc.top, w, h)?;

        Ok(Rect::new(
            abd.rc.left as f32,
            abd.rc.top as f32,
            w as f32,
            h as f32,
        ))
    }

    /// Re-queries the AppBar slot after an `ABN_POSCHANGED` notification.
    pub fn refresh_appbar(&mut self) -> Result<Option<Rect>> {
        if let Some(ab) = self.appbar {
            let r = self.reserve_appbar(ab.edge, ab.thickness_px)?;
            Ok(Some(r))
        } else {
            Ok(None)
        }
    }

    /// Unregisters any active `SHAppBarMessage` screen-edge reservation.
    pub fn release_appbar(&mut self) {
        if self.appbar.take().is_some() {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
        }
    }

    /// Returns the bounds (in physical pixels) of the monitor hosting this window.
    pub fn monitor_bounds(&self) -> Rect {
        unsafe {
            let hmon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let r = mi.rcMonitor;
                return Rect::new(
                    r.left as f32,
                    r.top as f32,
                    (r.right - r.left).max(1) as f32,
                    (r.bottom - r.top).max(1) as f32,
                );
            }
            Self::primary_monitor_bounds()
        }
    }

    pub fn primary_monitor_bounds() -> Rect {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN).max(1);
            let h = GetSystemMetrics(SM_CYSCREEN).max(1);
            Rect::new(0.0, 0.0, w as f32, h as f32)
        }
    }

    /// Drains all queued input/lifecycle events and updates internal DPI/pending resize state.
    pub fn drain_events(&mut self) -> Vec<WindowEvent> {
        let mut out = Vec::with_capacity(self.state.events.len());
        while let Some(ev) = self.state.events.pop_front() {
            if let WindowEvent::DpiChanged(new_dpi) = ev {
                self.dpi = new_dpi.max(96);
            }
            out.push(ev);
        }
        out
    }

    pub fn take_needs_redraw(&mut self) -> bool {
        let v = self.state.needs_redraw;
        self.state.needs_redraw = false;
        v
    }

    /// Begins a Direct2D drawing batch targeting this window's swapchain backbuffer and returns [`DrawCtx`].
    pub fn begin_d2d(&self) -> Result<DrawCtx> {
        if let Some(ref target_bitmap) = self.target_bitmap {
            unsafe {
                self.d2d_context.SetTarget(target_bitmap);
                self.d2d_context.SetDpi(96.0, 96.0);
            }
        }
        unsafe { self.d2d_context.BeginDraw() };
        DrawCtx::new(self.d2d_context.clone(), self.d2d_factory.clone())
    }

    /// Ends the Direct2D drawing batch (flushing commands to the swapchain backbuffer).
    pub fn end_d2d(&self) -> Result<()> {
        let res = unsafe { self.d2d_context.EndDraw(None, None) };
        unsafe { self.d2d_context.SetTarget(None) };
        match res {
            Ok(()) => Ok(()),
            Err(e) if e.code().0 == D2DERR_RECREATE_TARGET_CODE => Err(RenderError::DeviceLost),
            Err(e) => Err(e.into()),
        }
    }

    /// Presents the swapchain (`sync_interval = 1` for 60Hz VSync or `0` for immediate) and commits
    /// DirectComposition state.
    pub fn present(&self, vsync: bool) -> Result<()> {
        let sync = if vsync { 1 } else { 0 };
        let hr = unsafe { self.swapchain.Present(sync, DXGI_PRESENT(0)) };
        if hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET {
            return Err(RenderError::DeviceLost);
        }
        if hr.is_err() && hr != DXGI_STATUS_OCCLUDED {
            return Err(windows_core::Error::from_hresult(hr).into());
        }
        unsafe { self.dcomp.Commit()? };
        Ok(())
    }

    fn bind_backbuffer_targets(&mut self) -> Result<()> {
        let backbuffer: ID3D11Texture2D = unsafe { self.swapchain.GetBuffer(0)? };

        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe {
            self.d3d_device
                .CreateRenderTargetView(&backbuffer, None, Some(&mut rtv))?;
        }
        self.rtv = rtv;

        let dxgi_surface: IDXGISurface = backbuffer.cast()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: Default::default(),
        };
        let target_bitmap = unsafe {
            self.d2d_context
                .CreateBitmapFromDxgiSurface(&dxgi_surface, Some(&props))?
        };
        self.target_bitmap = Some(target_bitmap);
        Ok(())
    }
}

impl Drop for LayerWindow {
    fn drop(&mut self) {
        self.release_appbar();
        unsafe {
            self.d2d_context.SetTarget(None);
        }
        self.target_bitmap = None;
        self.rtv = None;
        unsafe {
            let _ = self.dcomp_visual.SetContent(None);
            let _ = self.dcomp_target.SetRoot(None);
            let _ = self.dcomp.Commit();
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Non-blocking Win32 message drain. Returns `false` if `WM_QUIT` was received.
pub fn pump_events() -> bool {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

/// Drains queued Win32 messages, or sleeps via `MsgWaitForMultipleObjectsEx` until input arrives
/// or `timeout_ms` elapses (`None` = `INFINITE` -> **0% CPU** while idle). Returns `false` on `WM_QUIT`.
pub fn wait_and_pump_events(timeout_ms: Option<u32>) -> bool {
    if !pump_events() {
        return false;
    }
    let timeout = timeout_ms.unwrap_or(INFINITE);
    if timeout > 0 {
        unsafe {
            MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    pump_events()
}

fn apply_z_order(hwnd: HWND, z: ZOrder) -> Result<()> {
    let after = match z {
        ZOrder::Bottom => HWND_BOTTOM,
        ZOrder::Normal => HWND_NOTOPMOST,
        ZOrder::Top | ZOrder::Overlay => HWND_TOPMOST,
    };
    unsafe {
        SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

fn ensure_window_class() -> Result<windows_core::PCWSTR> {
    static CLASS_INIT: OnceLock<u16> = OnceLock::new();
    let class_name = w!("QuickshellWinLayerWnd");
    let atom = *CLASS_INIT.get_or_init(|| unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: Default::default(),
            lpfnWndProc: Some(layer_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: Default::default(),
            hCursor: cursor,
            hbrBackground: Default::default(),
            lpszMenuName: windows_core::PCWSTR::null(),
            lpszClassName: class_name,
            hIconSm: Default::default(),
        };
        RegisterClassExW(&wc)
    });
    if atom == 0 {
        return Err(windows_core::Error::from_thread().into());
    }
    Ok(class_name)
}

#[inline]
fn signed_x_lparam(lparam: LPARAM) -> i32 {
    (lparam.0 as i16) as i32
}

#[inline]
fn signed_y_lparam(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) as i16) as i32
}

unsafe extern "system" fn layer_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowSharedState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe {
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                let _ = ValidateRect(Some(hwnd), None);
            }
            state.needs_redraw = true;
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => {
            if state.no_activate {
                return LRESULT(MA_NOACTIVATE as isize);
            }
        }
        WM_WINDOWPOSCHANGING => {
            if state.z_order == ZOrder::Bottom && lparam.0 != 0 {
                let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
                pos.hwndInsertAfter = HWND_BOTTOM;
            }
        }
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            state.events.push_back(WindowEvent::Resized(w, h));
            state.needs_redraw = true;
            return LRESULT(0);
        }
        WM_MOVE => {
            state.events.push_back(WindowEvent::Moved(
                signed_x_lparam(lparam),
                signed_y_lparam(lparam),
            ));
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if !state.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme).is_ok() } {
                    state.tracking_mouse = true;
                }
            }
            state.events.push_back(WindowEvent::MouseMove(Point::new(
                signed_x_lparam(lparam) as f32,
                signed_y_lparam(lparam) as f32,
            )));
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            state.events.push_back(WindowEvent::MouseLeave);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            state.events.push_back(WindowEvent::MouseDown {
                button: MouseButton::Left,
                pos: Point::new(
                    signed_x_lparam(lparam) as f32,
                    signed_y_lparam(lparam) as f32,
                ),
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            state.events.push_back(WindowEvent::MouseUp {
                button: MouseButton::Left,
                pos: Point::new(
                    signed_x_lparam(lparam) as f32,
                    signed_y_lparam(lparam) as f32,
                ),
            });
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            state.events.push_back(WindowEvent::MouseDown {
                button: MouseButton::Right,
                pos: Point::new(
                    signed_x_lparam(lparam) as f32,
                    signed_y_lparam(lparam) as f32,
                ),
            });
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            state.events.push_back(WindowEvent::MouseUp {
                button: MouseButton::Right,
                pos: Point::new(
                    signed_x_lparam(lparam) as f32,
                    signed_y_lparam(lparam) as f32,
                ),
            });
            return LRESULT(0);
        }
        WM_MBUTTONDOWN => {
            state.events.push_back(WindowEvent::MouseDown {
                button: MouseButton::Middle,
                pos: Point::new(
                    signed_x_lparam(lparam) as f32,
                    signed_y_lparam(lparam) as f32,
                ),
            });
            return LRESULT(0);
        }
        WM_MBUTTONUP => {
            state.events.push_back(WindowEvent::MouseUp {
                button: MouseButton::Middle,
                pos: Point::new(
                    signed_x_lparam(lparam) as f32,
                    signed_y_lparam(lparam) as f32,
                ),
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) as i16) as f32;
            let mut pt = windows::Win32::Foundation::POINT {
                x: signed_x_lparam(lparam),
                y: signed_y_lparam(lparam),
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            state.events.push_back(WindowEvent::MouseWheel {
                delta: raw_delta / WHEEL_DELTA as f32,
                pos: Point::new(pt.x as f32, pt.y as f32),
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            state.events.push_back(WindowEvent::KeyDown(wparam.0 as u16));
            return LRESULT(0);
        }
        WM_KEYUP => {
            state.events.push_back(WindowEvent::KeyUp(wparam.0 as u16));
            return LRESULT(0);
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                state.events.push_back(WindowEvent::Char(ch));
            }
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            state.events.push_back(WindowEvent::DpiChanged(new_dpi));
            state.needs_redraw = true;
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE => {
            state.events.push_back(WindowEvent::DisplayChanged);
            state.needs_redraw = true;
        }
        WM_APPBAR_NOTIFY => {
            if wparam.0 as u32 == ABN_POSCHANGED {
                state.events.push_back(WindowEvent::AppBarPosChanged);
                state.needs_redraw = true;
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            state.events.push_back(WindowEvent::CloseRequested);
            return LRESULT(0);
        }
        WM_DESTROY => {
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qs_core::color::Rgba;

    #[test]
    fn layer_window_creates_resizes_draws_and_presents_hidden() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut cfg = WindowConfig::for_role(WindowRole::Osd, "qs-render-smoke", 0, 0, 320, 120);
        cfg.visible = false;

        let mut win = LayerWindow::new(&gpu, cfg).expect("LayerWindow::new");
        assert_eq!(win.size(), (320, 120));
        assert!(win.rtv().is_some());
        assert!(win.is_click_through());

        win.set_click_through(false).expect("toggle click-through off");
        assert!(!win.is_click_through());

        win.set_z_order(ZOrder::Bottom).expect("z_order Bottom");
        assert_eq!(win.z_order(), ZOrder::Bottom);
        win.set_z_order(ZOrder::Overlay).expect("z_order Overlay");
        assert_eq!(win.z_order(), ZOrder::Overlay);

        win.resize(400, 160).expect("resize swapchain");
        assert_eq!(win.size(), (400, 160));
        assert!(win.rtv().is_some());

        {
            let ctx = win.begin_d2d().expect("begin_d2d");
            ctx.clear(Rgba::TRANSPARENT);
            ctx.fill_rounded_rect(
                Rect::new(8.0, 8.0, 384.0, 144.0),
                12.0,
                12.0,
                Rgba::from_rgba_u8(20, 20, 30, 220),
            );
        }
        win.end_d2d().expect("end_d2d");
        win.present(false).expect("present");
        assert!(pump_events());
    }
}
