//! Display & radio backends:
//! - `BrightnessController`: DXVA2 DDC/CI (`dxva2.dll`) + WMI `WmiMonitorBrightness` fallback.
//! - `NightLightController`: `SetDeviceGammaRamp` (`gdi32.dll`) with Kelvin (`2500..=6500`K) blackbody curve & instant restore.
//! - `RadioController`: WinRT `Windows::Devices::Radios::Radio` + registry/netsh fallback for Airplane Mode, Wi-Fi, and Bluetooth.

use crate::util::{ComGuard, WinRtGuard, run_hidden, wmi_connect};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_core::{BOOL, HSTRING, PCWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::{HANDLE, HMODULE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetDC, HDC, HMONITOR, ReleaseDC};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};

#[link(name = "gdi32")]
unsafe extern "system" {
    fn SetDeviceGammaRamp(hdc: HDC, lpramp: *const c_void) -> BOOL;
    fn GetDeviceGammaRamp(hdc: HDC, lpramp: *mut c_void) -> BOOL;
}

// ============================================================================
// BrightnessController (DXVA2 DDC/CI + WMI Laptop Panel Fallback)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
struct PhysicalMonitor {
    handle: HANDLE,
    description: [u16; 128],
}

impl Default for PhysicalMonitor {
    fn default() -> Self {
        Self {
            handle: HANDLE(std::ptr::null_mut()),
            description: [0; 128],
        }
    }
}

type FnGetNumPhys = unsafe extern "system" fn(HMONITOR, *mut u32) -> BOOL;
type FnGetPhys = unsafe extern "system" fn(HMONITOR, u32, *mut PhysicalMonitor) -> BOOL;
type FnGetBright = unsafe extern "system" fn(HANDLE, *mut u32, *mut u32, *mut u32) -> BOOL;
type FnSetBright = unsafe extern "system" fn(HANDLE, u32) -> BOOL;
type FnDestroyPhys = unsafe extern "system" fn(u32, *const PhysicalMonitor) -> BOOL;

struct Dxva2Api {
    _module: HMODULE,
    get_num: FnGetNumPhys,
    get_phys: FnGetPhys,
    get_bright: FnGetBright,
    set_bright: FnSetBright,
    destroy_phys: FnDestroyPhys,
}

impl Dxva2Api {
    fn load() -> Option<Self> {
        let name = crate::util::to_wide_null("dxva2.dll");
        let module = unsafe { LoadLibraryW(PCWSTR(name.as_ptr())) }.ok()?;
        unsafe {
            let p1 = GetProcAddress(module, windows_core::s!("GetNumberOfPhysicalMonitorsFromHMONITOR"))?;
            let p2 = GetProcAddress(module, windows_core::s!("GetPhysicalMonitorsFromHMONITOR"))?;
            let p3 = GetProcAddress(module, windows_core::s!("GetMonitorBrightness"))?;
            let p4 = GetProcAddress(module, windows_core::s!("SetMonitorBrightness"))?;
            let p5 = GetProcAddress(module, windows_core::s!("DestroyPhysicalMonitors"))?;
            Some(Self {
                _module: module,
                get_num: std::mem::transmute(p1),
                get_phys: std::mem::transmute(p2),
                get_bright: std::mem::transmute(p3),
                set_bright: std::mem::transmute(p4),
                destroy_phys: std::mem::transmute(p5),
            })
        }
    }
}

unsafe extern "system" fn collect_hmonitors(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = unsafe { &mut *(lparam.0 as *mut Vec<HMONITOR>) };
    list.push(hmon);
    BOOL(1)
}

fn enumerate_hmonitors() -> Vec<HMONITOR> {
    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_hmonitors),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors
}

#[derive(Debug, Default)]
pub struct BrightnessController;

impl BrightnessController {
    pub fn new() -> Self {
        Self
    }

    /// Reads monitor brightness (`0..=100`), trying WMI internal display first or DXVA2 DDC/CI.
    pub fn get_brightness(&self) -> Option<u8> {
        if let Some(pct) = dxva2_get_brightness() {
            return Some(pct);
        }
        wmi_get_brightness()
    }

    /// Sets monitor brightness (`0..=100`) via DXVA2 DDC/CI and/or WMI `WmiSetBrightness`.
    pub fn set_brightness(&self, percent: u8) -> SysResult<()> {
        let pct = percent.min(100);
        let dxva_ok = dxva2_set_brightness(pct);
        let wmi_res = wmi_set_brightness(pct);
        if dxva_ok || wmi_res.is_ok() {
            Ok(())
        } else {
            wmi_res
        }
    }
}

fn dxva2_get_brightness() -> Option<u8> {
    let api = Dxva2Api::load()?;
    for hmon in enumerate_hmonitors() {
        let mut count = 0u32;
        if !unsafe { (api.get_num)(hmon, &mut count) }.as_bool() || count == 0 {
            continue;
        }
        let mut phys = vec![PhysicalMonitor::default(); count as usize];
        if !unsafe { (api.get_phys)(hmon, count, phys.as_mut_ptr()) }.as_bool() {
            continue;
        }
        let mut result = None;
        for pm in &phys {
            let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 0u32);
            if unsafe { (api.get_bright)(pm.handle, &mut min_b, &mut cur_b, &mut max_b) }.as_bool()
                && max_b > min_b
            {
                let pct = (((cur_b.saturating_sub(min_b)) as f32 / (max_b - min_b) as f32) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u8;
                result = Some(pct);
                break;
            }
        }
        unsafe {
            let _ = (api.destroy_phys)(count, phys.as_ptr());
        }
        if result.is_some() {
            return result;
        }
    }
    None
}

fn dxva2_set_brightness(pct: u8) -> bool {
    let Some(api) = Dxva2Api::load() else {
        return false;
    };
    let mut any_ok = false;
    for hmon in enumerate_hmonitors() {
        let mut count = 0u32;
        if !unsafe { (api.get_num)(hmon, &mut count) }.as_bool() || count == 0 {
            continue;
        }
        let mut phys = vec![PhysicalMonitor::default(); count as usize];
        if !unsafe { (api.get_phys)(hmon, count, phys.as_mut_ptr()) }.as_bool() {
            continue;
        }
        for pm in &phys {
            let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 0u32);
            if unsafe { (api.get_bright)(pm.handle, &mut min_b, &mut cur_b, &mut max_b) }.as_bool()
                && max_b > min_b
            {
                let target = min_b + (((max_b - min_b) as f32 * pct as f32) / 100.0).round() as u32;
                if unsafe { (api.set_bright)(pm.handle, target.clamp(min_b, max_b)) }.as_bool() {
                    any_ok = true;
                }
            }
        }
        unsafe {
            let _ = (api.destroy_phys)(count, phys.as_ptr());
        }
    }
    any_ok
}

fn wmi_get_brightness() -> Option<u8> {
    let _com = ComGuard::init_mta().ok()?;
    let svc = wmi_connect(r"ROOT\WMI").ok()?;
    let objs = svc
        .exec_query("SELECT CurrentBrightness FROM WmiMonitorBrightness")
        .ok()?;
    for obj in objs {
        if let Some(val) = obj.get_u32("CurrentBrightness") {
            return Some(val.min(100) as u8);
        }
    }
    None
}

fn wmi_set_brightness(pct: u8) -> SysResult<()> {
    let _com = ComGuard::init_mta()?;
    let svc = wmi_connect(r"ROOT\WMI")?;
    let objs = svc.exec_query("SELECT InstanceName FROM WmiMonitorBrightnessMethods")?;
    if objs.is_empty() {
        return Err(SysError::Unsupported(
            "No WMI or DDC/CI brightness-capable monitor found".into(),
        ));
    }
    let mut set_any = false;
    for obj in objs {
        if let Some(inst) = obj.get_string("InstanceName") {
            let escaped = inst.replace('\\', "\\\\").replace('"', "\\\"");
            let path = format!("WmiMonitorBrightnessMethods.InstanceName=\"{escaped}\"");
            if svc
                .exec_method_with_in_params(
                    "WmiMonitorBrightnessMethods",
                    &path,
                    "WmiSetBrightness",
                    |p| {
                        p.put_i32("Timeout", 1)?;
                        p.put_u8("Brightness", pct)?;
                        Ok(())
                    },
                )
                .is_ok()
            {
                set_any = true;
            }
        }
    }
    if set_any {
        Ok(())
    } else {
        Err(SysError::Unsupported("WmiSetBrightness failed".into()))
    }
}

// ============================================================================
// NightLightController (`SetDeviceGammaRamp` + Blackbody Kelvin 2500..=6500K)
// ============================================================================

/// Converts color temperature (`2500..=6500` K) to normalized `[r, g, b]` gamma scales (`1.0` at 6500K).
pub fn kelvin_to_rgb_scale(kelvin: u32) -> [f32; 3] {
    let k = (kelvin.clamp(2500, 6500) as f32) / 100.0;
    let r = if k <= 66.0 {
        1.0
    } else {
        (329.69873 * (k - 60.0).powf(-0.13320476) / 255.0).clamp(0.0, 1.0)
    };
    let g = if k <= 66.0 {
        ((99.4708 * k.ln() - 161.11957) / 255.0).clamp(0.0, 1.0)
    } else {
        (288.12216 * (k - 60.0).powf(-0.075514846) / 255.0).clamp(0.0, 1.0)
    };
    let b = if k >= 66.0 {
        1.0
    } else if k <= 19.0 {
        0.0
    } else {
        ((138.51773 * (k - 10.0).ln() - 305.0448) / 255.0).clamp(0.0, 1.0)
    };
    // Normalize relative to 6500K reference so 6500K is exact identity [1.0, 1.0, 1.0]
    let ref_g = (99.4708 * 65.0f32.ln() - 161.11957) / 255.0;
    let ref_b = (138.51773 * (65.0f32 - 10.0).ln() - 305.0448) / 255.0;
    [
        r.clamp(0.25, 1.0),
        (g / ref_g).clamp(0.25, 1.0),
        (b / ref_b).clamp(0.25, 1.0),
    ]
}

fn identity_gamma_ramp() -> [u16; 256 * 3] {
    let mut ramp = [0u16; 256 * 3];
    for ch in 0..3 {
        for i in 0..256 {
            ramp[ch * 256 + i] = (i * 256).min(65535) as u16;
        }
    }
    ramp
}

/// Manages GDI hardware gamma ramp Night Light with saved baseline & instant restore.
pub struct NightLightController {
    enabled: bool,
    temperature_k: u32,
    saved_ramp: [u16; 256 * 3],
}

impl Default for NightLightController {
    fn default() -> Self {
        Self::new()
    }
}

impl NightLightController {
    pub fn new() -> Self {
        let saved_ramp = read_current_gamma_ramp().unwrap_or_else(identity_gamma_ramp);
        Self {
            enabled: false,
            temperature_k: 4500,
            saved_ramp,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn temperature_k(&self) -> u32 {
        self.temperature_k
    }

    pub fn set_temperature(&mut self, kelvin: u32) -> SysResult<()> {
        self.temperature_k = kelvin.clamp(2500, 6500);
        if self.enabled {
            self.apply_kelvin(self.temperature_k)?;
        }
        Ok(())
    }

    pub fn set_enabled(&mut self, enabled: bool) -> SysResult<()> {
        if enabled {
            if !self.enabled {
                if let Some(current) = read_current_gamma_ramp() {
                    self.saved_ramp = current;
                }
            }
            self.apply_kelvin(self.temperature_k)?;
            self.enabled = true;
        } else {
            self.restore()?;
        }
        Ok(())
    }

    pub fn toggle(&mut self) -> SysResult<bool> {
        let next = !self.enabled;
        self.set_enabled(next)?;
        Ok(self.enabled)
    }

    pub fn restore(&mut self) -> SysResult<()> {
        let res = apply_gamma_ramp(&self.saved_ramp);
        self.enabled = false;
        res
    }

    fn apply_kelvin(&self, kelvin: u32) -> SysResult<()> {
        let scales = kelvin_to_rgb_scale(kelvin);
        let mut ramp = [0u16; 256 * 3];
        for ch in 0..3 {
            let scale = scales[ch];
            for i in 0..256 {
                let base = self.saved_ramp[ch * 256 + i] as f32;
                let scaled = (base * scale).round().clamp(0.0, 65535.0) as u16;
                ramp[ch * 256 + i] = scaled;
            }
        }
        apply_gamma_ramp(&ramp)
    }
}

impl Drop for NightLightController {
    fn drop(&mut self) {
        if self.enabled {
            let _ = apply_gamma_ramp(&self.saved_ramp);
        }
    }
}

fn read_current_gamma_ramp() -> Option<[u16; 256 * 3]> {
    let hdc = unsafe { GetDC(None) };
    if hdc.is_invalid() {
        return None;
    }
    let mut ramp = [0u16; 256 * 3];
    let ok = unsafe { GetDeviceGammaRamp(hdc, ramp.as_mut_ptr() as *mut c_void) }.as_bool();
    unsafe { ReleaseDC(None, hdc) };
    ok.then_some(ramp)
}

fn apply_gamma_ramp(ramp: &[u16; 256 * 3]) -> SysResult<()> {
    let hdc = unsafe { GetDC(None) };
    if hdc.is_invalid() {
        return Err(SysError::Win32 {
            context: "GetDC(None)",
            code: -1,
            message: "Failed to acquire desktop DC".into(),
        });
    }
    let ok = unsafe { SetDeviceGammaRamp(hdc, ramp.as_ptr() as *const c_void) }.as_bool();
    unsafe { ReleaseDC(None, hdc) };
    if ok {
        Ok(())
    } else {
        Err(SysError::Unsupported(
            "SetDeviceGammaRamp rejected by display driver (or unsupported in session)".into(),
        ))
    }
}

// ============================================================================
// RadioController (WinRT Windows.Devices.Radios + netsh/Registry fallback)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioKindType {
    Wifi,
    Bluetooth,
    MobileBroadband,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadioInfo {
    pub name: String,
    pub kind: RadioKindType,
    pub enabled: bool,
}

pub struct RadioController;

static WARNED_RADIO_ACCESS: AtomicBool = AtomicBool::new(false);

impl RadioController {
    pub fn list_radios() -> SysResult<Vec<RadioInfo>> {
        let _winrt = WinRtGuard::init()?;
        if let Ok(access) = Radio::RequestAccessAsync().and_then(|op| op.join()) {
            if access != RadioAccessStatus::Allowed && !WARNED_RADIO_ACCESS.swap(true, Ordering::Relaxed) {
                // Continue anyway because `GetRadiosAsync` can still read states on desktop Win10.
            }
        }
        let radios = Radio::GetRadiosAsync()
            .map_err(|e| SysError::win32("Radio::GetRadiosAsync", e))?
            .join()
            .map_err(|e| SysError::win32("Radio::GetRadiosAsync::join", e))?;

        let count = radios.Size().unwrap_or(0);
        let mut list = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(r) = radios.GetAt(i) {
                let name = r.Name().map(|h| h.to_string()).unwrap_or_default();
                let kind = match r.Kind().unwrap_or(RadioKind::Other) {
                    RadioKind::WiFi => RadioKindType::Wifi,
                    RadioKind::Bluetooth => RadioKindType::Bluetooth,
                    RadioKind::MobileBroadband => RadioKindType::MobileBroadband,
                    _ => RadioKindType::Other,
                };
                let enabled = r.State().map(|s| s == RadioState::On).unwrap_or(false);
                list.push(RadioInfo { name, kind, enabled });
            }
        }
        Ok(list)
    }

    pub fn set_kind_enabled(kind: RadioKindType, enabled: bool) -> SysResult<()> {
        let _winrt = WinRtGuard::init()?;
        let access = Radio::RequestAccessAsync()
            .map_err(|e| SysError::win32("Radio::RequestAccessAsync", e))?
            .join()
            .map_err(|e| SysError::win32("Radio::RequestAccessAsync::join", e))?;
        if access == RadioAccessStatus::Allowed {
            let radios = Radio::GetRadiosAsync()?.join()?;
            let target_state = if enabled { RadioState::On } else { RadioState::Off };
            let target_kind = match kind {
                RadioKindType::Wifi => RadioKind::WiFi,
                RadioKindType::Bluetooth => RadioKind::Bluetooth,
                RadioKindType::MobileBroadband => RadioKind::MobileBroadband,
                RadioKindType::Other => RadioKind::Other,
            };
            let mut matched = false;
            for i in 0..radios.Size().unwrap_or(0) {
                if let Ok(r) = radios.GetAt(i) {
                    if r.Kind().ok() == Some(target_kind) {
                        matched = true;
                        let status = r.SetStateAsync(target_state)?.join()?;
                        if status != RadioAccessStatus::Allowed {
                            return Err(SysError::Unsupported(format!(
                                "Radio state change denied ({status:?})"
                            )));
                        }
                    }
                }
            }
            if matched {
                return Ok(());
            }
        }

        // Fallback via netsh for Wi-Fi adapters
        if kind == RadioKindType::Wifi {
            let state = if enabled { "enabled" } else { "disabled" };
            let out = run_hidden(
                "netsh",
                &["interface", "set", "interface", "Wi-Fi", state],
            )?;
            if out.status.success() {
                return Ok(());
            }
        }
        Err(SysError::Unsupported(format!(
            "Unable to change {kind:?} radio state"
        )))
    }

    pub fn is_airplane_mode() -> bool {
        if let Some(val) = read_system_radio_state_reg() {
            return val != 0;
        }
        Self::list_radios()
            .map(|r| !r.is_empty() && r.iter().all(|x| !x.enabled))
            .unwrap_or(false)
    }

    pub fn set_airplane_mode(enabled: bool) -> SysResult<()> {
        let _winrt = WinRtGuard::init()?;
        let _ = Radio::RequestAccessAsync().and_then(|op| op.join());
        let radios = Radio::GetRadiosAsync()?.join()?;
        let target = if enabled { RadioState::Off } else { RadioState::On };
        let mut any_ok = false;
        for i in 0..radios.Size().unwrap_or(0) {
            if let Ok(r) = radios.GetAt(i) {
                if let Ok(op) = r.SetStateAsync(target) {
                    if op.join().ok() == Some(RadioAccessStatus::Allowed) {
                        any_ok = true;
                    }
                }
            }
        }
        if any_ok {
            Ok(())
        } else {
            Err(SysError::Unsupported(
                "Airplane mode radio toggle requires desktop permission".into(),
            ))
        }
    }
}

fn read_system_radio_state_reg() -> Option<u32> {
    let subkey = crate::util::to_wide_null(
        r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState",
    );
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
    };
    if status.0 != 0 {
        return None;
    }
    let mut val = 0u32;
    let mut val_type = REG_DWORD;
    let mut size = std::mem::size_of::<u32>() as u32;
    let empty_name = HSTRING::new();
    let q = unsafe {
        RegQueryValueExW(
            hkey,
            &empty_name,
            None,
            Some(&mut val_type),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if q.0 == 0 { Some(val) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kelvin_curve_is_identity_at_6500k_and_warm_at_2500k() {
        let neutral = kelvin_to_rgb_scale(6500);
        assert!((neutral[0] - 1.0).abs() < 0.01);
        assert!((neutral[1] - 1.0).abs() < 0.01);
        assert!((neutral[2] - 1.0).abs() < 0.01);

        let warm = kelvin_to_rgb_scale(2500);
        assert!((warm[0] - 1.0).abs() < 0.01);
        assert!(warm[1] < 0.75 && warm[1] > 0.45);
        assert!(warm[2] < 0.45 && warm[2] >= 0.25);
    }

    #[test]
    fn radio_and_brightness_queries_do_not_panic() {
        let _ = BrightnessController::new().get_brightness();
        let _ = RadioController::list_radios();
        let _ = RadioController::is_airplane_mode();
    }
}
