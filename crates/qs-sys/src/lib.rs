//! Native Windows 10 OS subsystems for `quickshell-win`:
//! Core Audio, WASAPI Loopback FFT, DXVA2/WMI/GDI display & radio,
//! `wlanapi.dll` Wi-Fi & Bluetooth, UDP/53 & Schannel DoT/853 DNS + WireGuard,
//! WinRT SMTC + Spotify TOTP / LRCLIB synced lyrics, Win32/DWM/DXGI window & screen capture,
//! Clipboard monitor, Global hotkeys, `winget`, `ffmpeg`, power actions, private fonts, and toast bus.

#![allow(clippy::too_many_arguments)]

mod util;

pub mod audio;
pub mod cava;
pub mod clipboard;
pub mod compositor;
pub mod display;
pub mod dns_vpn;
pub mod input_power;
pub mod media;
pub mod network;
pub mod system;

use std::fmt;

/// Unified error type returned across `qs-sys` OS integration boundaries.
#[derive(Debug, Clone)]
pub enum SysError {
    Win32 { context: &'static str, code: i32, message: String },
    Io(String),
    Network(String),
    Parse(String),
    NotFound(String),
    Unsupported(String),
    InvalidArg(String),
}

impl SysError {
    pub fn win32(context: &'static str, err: windows_core::Error) -> Self {
        Self::Win32 {
            context,
            code: err.code().0,
            message: err.message().to_string(),
        }
    }

    pub fn win32_code(context: &'static str, code: u32) -> Self {
        let err = windows_core::Error::from_hresult(windows_core::HRESULT::from_win32(code));
        Self::Win32 {
            context,
            code: code as i32,
            message: err.message().to_string(),
        }
    }
}

impl fmt::Display for SysError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Win32 { context, code, message } => {
                write!(f, "{context}: {message} (0x{code:08x})")
            }
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::Network(msg) => write!(f, "Network error: {msg}"),
            Self::Parse(msg) => write!(f, "Parse error: {msg}"),
            Self::NotFound(msg) => write!(f, "Not found: {msg}"),
            Self::Unsupported(msg) => write!(f, "Unsupported: {msg}"),
            Self::InvalidArg(msg) => write!(f, "Invalid argument: {msg}"),
        }
    }
}

impl std::error::Error for SysError {}

impl From<std::io::Error> for SysError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<windows_core::Error> for SysError {
    fn from(e: windows_core::Error) -> Self {
        Self::Win32 {
            context: "Windows API",
            code: e.code().0,
            message: e.message().to_string(),
        }
    }
}

pub type SysResult<T> = Result<T, SysError>;

pub fn sys_ready() -> bool {
    true
}
