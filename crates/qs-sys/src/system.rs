//! Windows 10 system vitals (CPU, RAM, disk, uptime, non-blocking thermal reader),
//! battery status (`GetSystemPowerStatus`), and power profiles (`PowerGetActiveScheme` / `PowerSetActiveScheme`).

use crate::util::{ComGuard, to_wide_null, wmi_connect};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_core::{GUID, PCWSTR};
use windows::Win32::Foundation::{FILETIME, HLOCAL, LocalFree};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerSetActiveScheme, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;

/// Power Saver (`a1841308-3541-4fab-bc81-f71556f20b4a`)
const GUID_POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
/// Balanced (`381b4222-f694-41f0-9685-ff5bb260df2e`)
const GUID_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
/// High Performance (`8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c`)
const GUID_HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemVitals {
    pub cpu_percent: f32,
    pub ram_percent: f32,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub disk_percent: f32,
    pub temp_celsius: Option<f32>,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryStatus {
    pub present: bool,
    pub percentage: u8,
    pub charging: bool,
    pub full: bool,
    pub ac_online: bool,
    pub time_remaining_secs: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerProfile {
    PowerSaver,
    Balanced,
    Performance,
}

impl PowerProfile {
    pub fn guid(self) -> GUID {
        match self {
            Self::PowerSaver => GUID_POWER_SAVER,
            Self::Balanced => GUID_BALANCED,
            Self::Performance => GUID_HIGH_PERFORMANCE,
        }
    }

    pub fn from_guid(guid: GUID) -> Option<Self> {
        if guid == GUID_POWER_SAVER {
            Some(Self::PowerSaver)
        } else if guid == GUID_BALANCED {
            Some(Self::Balanced)
        } else if guid == GUID_HIGH_PERFORMANCE {
            Some(Self::Performance)
        } else {
            None
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::PowerSaver => Self::Balanced,
            Self::Balanced => Self::Performance,
            Self::Performance => Self::PowerSaver,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Power Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> Option<CpuTimes> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    Some(CpuTimes {
        idle: filetime_to_u64(idle),
        kernel: filetime_to_u64(kernel),
        user: filetime_to_u64(user),
    })
}

/// Computes CPU usage percentage between two `GetSystemTimes` snapshots.
/// Note: on Windows, `kernel` includes `idle`.
fn compute_cpu_percent(prev: CpuTimes, curr: CpuTimes) -> f32 {
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    let kernel_delta = curr.kernel.saturating_sub(prev.kernel);
    let user_delta = curr.user.saturating_sub(prev.user);
    let total = kernel_delta.saturating_add(user_delta);
    if total == 0 {
        return 0.0;
    }
    let busy = total.saturating_sub(idle_delta);
    ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

/// Stateful, non-blocking system monitor (tracks CPU tick deltas and refreshes thermal sensors asynchronously).
pub struct SystemMonitor {
    prev_cpu: Option<CpuTimes>,
    drive_root: Vec<u16>,
    cached_temp: Arc<Mutex<Option<f32>>>,
    temp_in_flight: Arc<AtomicBool>,
    last_temp_trigger: Option<Instant>,
    temp_refresh_interval: Duration,
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemMonitor {
    pub fn new() -> Self {
        let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        let root = if sys_drive.ends_with('\\') {
            sys_drive
        } else {
            format!("{sys_drive}\\")
        };
        Self {
            prev_cpu: read_cpu_times(),
            drive_root: to_wide_null(&root),
            cached_temp: Arc::new(Mutex::new(None)),
            temp_in_flight: Arc::new(AtomicBool::new(false)),
            last_temp_trigger: None,
            temp_refresh_interval: Duration::from_secs(5),
        }
    }

    /// Reads all system vitals immediately without blocking on WMI thermal sensors.
    pub fn sample(&mut self) -> SystemVitals {
        let cpu_percent = match (self.prev_cpu, read_cpu_times()) {
            (Some(prev), Some(curr)) => {
                self.prev_cpu = Some(curr);
                compute_cpu_percent(prev, curr)
            }
            (None, Some(curr)) => {
                self.prev_cpu = Some(curr);
                0.0
            }
            _ => 0.0,
        };

        let (ram_percent, ram_used_mb, ram_total_mb) = read_memory_mb();
        let disk_percent = read_disk_percent(&self.drive_root);
        let uptime_secs = unsafe { GetTickCount64() / 1000 };

        self.maybe_refresh_thermal_async();
        let temp_celsius = self.cached_temp.lock().ok().and_then(|g| *g);

        SystemVitals {
            cpu_percent,
            ram_percent,
            ram_used_mb,
            ram_total_mb,
            disk_percent,
            temp_celsius,
            uptime_secs,
        }
    }

    fn maybe_refresh_thermal_async(&mut self) {
        let due = self
            .last_temp_trigger
            .map(|t| t.elapsed() >= self.temp_refresh_interval)
            .unwrap_or(true);
        if !due || self.temp_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_temp_trigger = Some(Instant::now());
        let cache = Arc::clone(&self.cached_temp);
        let flag = Arc::clone(&self.temp_in_flight);
        let spawned = std::thread::Builder::new()
            .name("qs-thermal".into())
            .spawn(move || {
                let reading = read_thermal_wmi();
                if let Ok(mut guard) = cache.lock() {
                    *guard = reading;
                }
                flag.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            self.temp_in_flight.store(false, Ordering::Release);
        }
    }
}

fn read_memory_mb() -> (f32, u64, u64) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_err() || mem.ullTotalPhys == 0 {
        return (0.0, 0, 0);
    }
    let total_mb = mem.ullTotalPhys / (1024 * 1024);
    let used_bytes = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
    let used_mb = used_bytes / (1024 * 1024);
    let pct = ((used_bytes as f64 / mem.ullTotalPhys as f64) * 100.0).clamp(0.0, 100.0) as f32;
    (pct, used_mb, total_mb)
}

fn read_disk_percent(drive_root_wide: &[u16]) -> f32 {
    let mut free_avail = 0u64;
    let mut total_bytes = 0u64;
    let mut total_free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(drive_root_wide.as_ptr()),
            Some(&mut free_avail),
            Some(&mut total_bytes),
            Some(&mut total_free),
        )
        .is_ok()
    };
    if !ok || total_bytes == 0 {
        return 0.0;
    }
    let used = total_bytes.saturating_sub(total_free);
    ((used as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32
}

/// Queries ACPI thermal zone via in-process WMI (`tenths of Kelvin` -> Celsius).
/// Fails gracefully to `None` when thermal zones require elevation or aren't exposed.
fn read_thermal_wmi() -> Option<f32> {
    let _com = ComGuard::init_mta().ok()?;
    let svc = wmi_connect(r"ROOT\WMI").ok()?;
    let objs = svc
        .exec_query("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature")
        .ok()?;
    let mut max_c: Option<f32> = None;
    for obj in objs {
        if let Some(dk) = obj.get_u32("CurrentTemperature") {
            let celsius = (dk as f32 / 10.0) - 273.15;
            if (-20.0..=130.0).contains(&celsius) {
                max_c = Some(max_c.map_or(celsius, |m| m.max(celsius)));
            }
        }
    }
    max_c
}

/// Reads battery status via `GetSystemPowerStatus`.
pub fn read_battery() -> BatteryStatus {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut sps) }.is_err() {
        return BatteryStatus::default();
    }
    let present = sps.BatteryFlag != 255 && (sps.BatteryFlag & 128) == 0;
    let ac_online = sps.ACLineStatus == 1;
    let percentage = if !present || sps.BatteryLifePercent == 255 {
        0
    } else {
        sps.BatteryLifePercent.min(100)
    };
    let charging = present && ((sps.BatteryFlag & 8) != 0 || (ac_online && percentage < 100));
    let full = present && ac_online && percentage >= 100;
    let time_remaining_secs = if present && sps.BatteryLifeTime != u32::MAX {
        Some(sps.BatteryLifeTime)
    } else {
        None
    };

    BatteryStatus {
        present,
        percentage,
        charging,
        full,
        ac_online,
        time_remaining_secs,
    }
}

/// Reads the active Windows power scheme GUID and maps it to `PowerProfile`.
pub fn active_power_profile() -> SysResult<PowerProfile> {
    let mut guid_ptr: *mut GUID = std::ptr::null_mut();
    let err = unsafe { PowerGetActiveScheme(None, &mut guid_ptr) };
    if err.0 != 0 {
        return Err(SysError::win32_code("PowerGetActiveScheme", err.0));
    }
    if guid_ptr.is_null() {
        return Ok(PowerProfile::Balanced);
    }
    let guid = unsafe { *guid_ptr };
    unsafe {
        let _ = LocalFree(Some(HLOCAL(guid_ptr as _)));
    }
    Ok(PowerProfile::from_guid(guid).unwrap_or(PowerProfile::Balanced))
}

/// Switches the active Windows power scheme via `PowerSetActiveScheme`.
pub fn set_power_profile(profile: PowerProfile) -> SysResult<()> {
    let guid = profile.guid();
    let err = unsafe { PowerSetActiveScheme(None, Some(&guid)) };
    if err.0 != 0 {
        return Err(SysError::win32_code("PowerSetActiveScheme", err.0));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_delta_excludes_idle_correctly() {
        let prev = CpuTimes {
            idle: 1000,
            kernel: 1500, // kernel includes idle (1000 idle + 500 kernel busy)
            user: 500,
        };
        let curr = CpuTimes {
            idle: 1200,   // +200 idle
            kernel: 1900, // +400 kernel (200 idle + 200 busy)
            user: 700,    // +200 user busy => total 600, busy 400 => 66.67%
        };
        let pct = compute_cpu_percent(prev, curr);
        assert!((pct - 66.666).abs() < 0.1, "got {pct}");
    }

    #[test]
    fn power_profile_guid_roundtrip() {
        for p in [
            PowerProfile::PowerSaver,
            PowerProfile::Balanced,
            PowerProfile::Performance,
        ] {
            assert_eq!(PowerProfile::from_guid(p.guid()), Some(p));
        }
        assert_eq!(PowerProfile::PowerSaver.next(), PowerProfile::Balanced);
    }

    #[test]
    fn system_monitor_sample_and_battery_do_not_panic() {
        let mut mon = SystemMonitor::new();
        let vitals = mon.sample();
        assert!(vitals.ram_total_mb > 0);
        assert!(vitals.ram_percent >= 0.0 && vitals.ram_percent <= 100.0);
        assert!(vitals.disk_percent >= 0.0 && vitals.disk_percent <= 100.0);
        let _bat = read_battery();
        let _prof = active_power_profile();
    }
}
