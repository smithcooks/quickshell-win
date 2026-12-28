//! Native Wi-Fi (`wlanapi.dll`), live RX/TX throughput (`GetIfTable2`),
//! and Bluetooth (`bluetoothapis.dll` + WinRT `Windows.Devices.Bluetooth`).

use crate::util::{WinRtGuard, to_wide_null, wide_slice_to_string, xml_escape};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;
use windows_core::{BOOL, GUID, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothConnectionStatus, BluetoothDevice};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, SYSTEMTIME};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_80211_SHARED_KEY, DOT11_AUTH_ALGO_OWE,
    DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA,
    DOT11_AUTH_ALGO_WPA_NONE, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3,
    DOT11_AUTH_ALGO_WPA3_ENT, DOT11_AUTH_ALGO_WPA3_SAE, DOT11_SSID, WLAN_BSS_ENTRY,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_ADHOC_PROFILES,
    WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES, WLAN_AVAILABLE_NETWORK_LIST,
    WLAN_BSS_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle,
    WlanConnect, WlanDeleteProfile, WlanDisconnect, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanGetNetworkBssList, WlanOpenHandle, WlanScan, WlanSetProfile,
    dot11_BSS_type_any, dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
    wlan_interface_state_connected,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;

// ============================================================================
// Wi-Fi (`wlanapi.dll`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiBand {
    Band24GHz,
    Band5GHz,
    Band6GHz,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WifiSecurity {
    Open,
    Wep,
    Wpa,
    Wpa2,
    Wpa3,
    Enterprise,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WifiInterface {
    pub guid: String,
    pub description: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub ssid: String,
    pub bssid: String,
    pub signal_percent: u8,
    pub rssi_dbm: i32,
    pub channel: u32,
    pub freq_mhz: u32,
    pub band: WifiBand,
    pub security: WifiSecurity,
    pub saved: bool,
    pub connected: bool,
    pub profile_name: String,
}

/// Converts Wi-Fi center frequency (MHz) to `(channel, WifiBand)`.
pub fn freq_mhz_to_channel_and_band(freq_mhz: u32) -> (u32, WifiBand) {
    match freq_mhz {
        2412..=2472 => (((freq_mhz - 2412) / 5) + 1, WifiBand::Band24GHz),
        2484 => (14, WifiBand::Band24GHz),
        5180..=5885 => (((freq_mhz - 5000) / 5), WifiBand::Band5GHz),
        5955..=7115 => (((freq_mhz - 5950) / 5), WifiBand::Band6GHz),
        _ => (0, WifiBand::Unknown),
    }
}

fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn parse_guid(s: &str) -> Option<GUID> {
    let hex: String = s
        .trim()
        .trim_matches(|c| c == '{' || c == '}')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    if hex.len() != 32 {
        return None;
    }
    let val = u128::from_str_radix(&hex, 16).ok()?;
    Some(GUID::from_u128(val))
}

struct WlanHandle(HANDLE);

impl WlanHandle {
    fn open() -> SysResult<Self> {
        let mut neg = 0u32;
        let mut handle = HANDLE::default();
        let code = unsafe { WlanOpenHandle(2, None, &mut neg, &mut handle) };
        if code != 0 {
            return Err(SysError::win32_code("WlanOpenHandle", code));
        }
        Ok(Self(handle))
    }
}

impl Drop for WlanHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = WlanCloseHandle(self.0, None);
            }
        }
    }
}

struct WlanMemGuard(*mut std::ffi::c_void);

impl Drop for WlanMemGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WlanFreeMemory(self.0) };
        }
    }
}

pub struct WifiManager;

impl WifiManager {
    pub fn list_interfaces() -> SysResult<Vec<WifiInterface>> {
        let wlan = WlanHandle::open()?;
        let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let code = unsafe { WlanEnumInterfaces(wlan.0, None, &mut list_ptr) };
        if code != 0 || list_ptr.is_null() {
            return Err(SysError::win32_code("WlanEnumInterfaces", code));
        }
        let _mem = WlanMemGuard(list_ptr.cast());
        let count = unsafe { (*list_ptr).dwNumberOfItems } as usize;
        let items = unsafe { std::slice::from_raw_parts((*list_ptr).InterfaceInfo.as_ptr(), count) };

        Ok(items
            .iter()
            .map(|info| WifiInterface {
                guid: guid_to_string(&info.InterfaceGuid),
                description: wide_slice_to_string(&info.strInterfaceDescription),
                connected: info.isState == wlan_interface_state_connected,
            })
            .collect())
    }

    pub fn trigger_scan(interface_guid: &str) -> SysResult<()> {
        let guid = parse_guid(interface_guid)
            .ok_or_else(|| SysError::InvalidArg("Invalid interface GUID".into()))?;
        let wlan = WlanHandle::open()?;
        let code = unsafe { WlanScan(wlan.0, &guid, None, None, None) };
        if code != 0 {
            return Err(SysError::win32_code("WlanScan", code));
        }
        Ok(())
    }

    /// Enumerates visible Wi-Fi networks enriched with BSSID, channel, band, and RSSI from BSS entries.
    pub fn list_networks(interface_guid: &str) -> SysResult<Vec<WifiNetwork>> {
        let guid = parse_guid(interface_guid)
            .ok_or_else(|| SysError::InvalidArg("Invalid interface GUID".into()))?;
        let wlan = WlanHandle::open()?;

        // Collect best BSS metadata per SSID (BSSID, center freq, RSSI)
        let mut bss_map: HashMap<String, (String, u32, i32)> = HashMap::new();
        let mut bss_ptr: *mut WLAN_BSS_LIST = std::ptr::null_mut();
        let bss_code = unsafe {
            WlanGetNetworkBssList(wlan.0, &guid, None, dot11_BSS_type_any, false, None, &mut bss_ptr)
        };
        if bss_code == 0 && !bss_ptr.is_null() {
            let _bss_mem = WlanMemGuard(bss_ptr.cast());
            let bss_count = unsafe { (*bss_ptr).dwNumberOfItems } as usize;
            let entries: &[WLAN_BSS_ENTRY] =
                unsafe { std::slice::from_raw_parts((*bss_ptr).wlanBssEntries.as_ptr(), bss_count) };
            for entry in entries {
                let ssid = ssid_to_string(&entry.dot11Ssid);
                if ssid.is_empty() {
                    continue;
                }
                let bssid = format!(
                    "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                    entry.dot11Bssid[0],
                    entry.dot11Bssid[1],
                    entry.dot11Bssid[2],
                    entry.dot11Bssid[3],
                    entry.dot11Bssid[4],
                    entry.dot11Bssid[5]
                );
                let freq_mhz = entry.ulChCenterFrequency / 1000;
                let replace = bss_map
                    .get(&ssid)
                    .map(|(_, _, prev_rssi)| entry.lRssi > *prev_rssi)
                    .unwrap_or(true);
                if replace {
                    bss_map.insert(ssid, (bssid, freq_mhz, entry.lRssi));
                }
            }
        }

        let mut net_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        let flags = WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_ADHOC_PROFILES
            | WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES;
        let code = unsafe { WlanGetAvailableNetworkList(wlan.0, &guid, flags, None, &mut net_ptr) };
        if code != 0 || net_ptr.is_null() {
            return Err(SysError::win32_code("WlanGetAvailableNetworkList", code));
        }
        let _net_mem = WlanMemGuard(net_ptr.cast());
        let count = unsafe { (*net_ptr).dwNumberOfItems } as usize;
        let nets: &[WLAN_AVAILABLE_NETWORK] =
            unsafe { std::slice::from_raw_parts((*net_ptr).Network.as_ptr(), count) };

        let mut dedup: HashMap<String, WifiNetwork> = HashMap::new();
        for net in nets {
            let ssid = ssid_to_string(&net.dot11Ssid);
            if ssid.is_empty() {
                continue;
            }
            let connected = (net.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED) != 0;
            let saved = (net.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE) != 0;
            let profile_name = wide_slice_to_string(&net.strProfileName);
            let signal_percent = net.wlanSignalQuality.min(100) as u8;
            let security = map_auth_security(net);
            let (bssid, freq_mhz, rssi_dbm) = bss_map
                .get(&ssid)
                .cloned()
                .unwrap_or_else(|| (String::new(), 0, -100 + (signal_percent as i32 / 2)));
            let (channel, band) = freq_mhz_to_channel_and_band(freq_mhz);

            let candidate = WifiNetwork {
                ssid: ssid.clone(),
                bssid,
                signal_percent,
                rssi_dbm,
                channel,
                freq_mhz,
                band,
                security,
                saved,
                connected,
                profile_name,
            };

            let replace = match dedup.get(&ssid) {
                None => true,
                Some(existing) => {
                    (candidate.connected && !existing.connected)
                        || (candidate.connected == existing.connected
                            && candidate.signal_percent > existing.signal_percent)
                }
            };
            if replace {
                dedup.insert(ssid, candidate);
            }
        }

        let mut list: Vec<WifiNetwork> = dedup.into_values().collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.saved.cmp(&a.saved))
                .then_with(|| b.signal_percent.cmp(&a.signal_percent))
                .then_with(|| a.ssid.cmp(&b.ssid))
        });
        Ok(list)
    }

    /// Connects to `ssid`. If `password` is `Some`, creates/overwrites a WPA2-PSK profile first.
    pub fn connect(interface_guid: &str, ssid: &str, password: Option<&str>) -> SysResult<()> {
        let guid = parse_guid(interface_guid)
            .ok_or_else(|| SysError::InvalidArg("Invalid interface GUID".into()))?;
        let wlan = WlanHandle::open()?;

        if let Some(psk) = password {
            let xml = build_wpa2_profile_xml(ssid, psk);
            let xml_wide = to_wide_null(&xml);
            let mut reason = 0u32;
            let code = unsafe {
                WlanSetProfile(
                    wlan.0,
                    &guid,
                    0,
                    PCWSTR(xml_wide.as_ptr()),
                    PCWSTR::null(),
                    true,
                    None,
                    &mut reason,
                )
            };
            if code != 0 {
                return Err(SysError::win32_code("WlanSetProfile", code));
            }
        }

        let profile_wide = to_wide_null(ssid);
        let mut dot11_ssid = DOT11_SSID::default();
        let bytes = ssid.as_bytes();
        let len = bytes.len().min(32);
        dot11_ssid.uSSIDLength = len as u32;
        dot11_ssid.ucSSID[..len].copy_from_slice(&bytes[..len]);

        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(profile_wide.as_ptr()),
            pDot11Ssid: &mut dot11_ssid,
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        let code = unsafe { WlanConnect(wlan.0, &guid, &params, None) };
        if code != 0 {
            return Err(SysError::win32_code("WlanConnect", code));
        }
        Ok(())
    }

    pub fn disconnect(interface_guid: &str) -> SysResult<()> {
        let guid = parse_guid(interface_guid)
            .ok_or_else(|| SysError::InvalidArg("Invalid interface GUID".into()))?;
        let wlan = WlanHandle::open()?;
        let code = unsafe { WlanDisconnect(wlan.0, &guid, None) };
        if code != 0 {
            return Err(SysError::win32_code("WlanDisconnect", code));
        }
        Ok(())
    }

    pub fn forget(interface_guid: &str, profile_name: &str) -> SysResult<()> {
        let guid = parse_guid(interface_guid)
            .ok_or_else(|| SysError::InvalidArg("Invalid interface GUID".into()))?;
        let wlan = WlanHandle::open()?;
        let wide = to_wide_null(profile_name);
        let code = unsafe { WlanDeleteProfile(wlan.0, &guid, PCWSTR(wide.as_ptr()), None) };
        if code != 0 {
            return Err(SysError::win32_code("WlanDeleteProfile", code));
        }
        Ok(())
    }
}

fn ssid_to_string(ssid: &DOT11_SSID) -> String {
    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
    String::from_utf8_lossy(&ssid.ucSSID[..len]).to_string()
}

fn map_auth_security(net: &WLAN_AVAILABLE_NETWORK) -> WifiSecurity {
    if !net.bSecurityEnabled.as_bool() || net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_80211_OPEN
    {
        return WifiSecurity::Open;
    }
    let auth = net.dot11DefaultAuthAlgorithm;
    if auth == DOT11_AUTH_ALGO_80211_SHARED_KEY {
        WifiSecurity::Wep
    } else if auth == DOT11_AUTH_ALGO_WPA || auth == DOT11_AUTH_ALGO_WPA_PSK || auth == DOT11_AUTH_ALGO_WPA_NONE {
        WifiSecurity::Wpa
    } else if auth == DOT11_AUTH_ALGO_RSNA_PSK {
        WifiSecurity::Wpa2
    } else if auth == DOT11_AUTH_ALGO_WPA3_SAE || auth == DOT11_AUTH_ALGO_OWE {
        WifiSecurity::Wpa3
    } else if auth == DOT11_AUTH_ALGO_RSNA || auth == DOT11_AUTH_ALGO_WPA3 || auth == DOT11_AUTH_ALGO_WPA3_ENT {
        WifiSecurity::Enterprise
    } else {
        WifiSecurity::Unknown
    }
}

pub fn build_wpa2_profile_xml(ssid: &str, password: &str) -> String {
    let esc_ssid = xml_escape(ssid);
    let esc_psk = xml_escape(password);
    let hex_ssid: String = ssid.as_bytes().iter().map(|b| format!("{b:02X}")).collect();
    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{esc_ssid}</name>
  <SSIDConfig>
    <SSID>
      <hex>{hex_ssid}</hex>
      <name>{esc_ssid}</name>
    </SSID>
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>WPA2PSK</authentication>
        <encryption>AES</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
      <sharedKey>
        <keyType>passPhrase</keyType>
        <protected>false</protected>
        <keyMaterial>{esc_psk}</keyMaterial>
      </sharedKey>
    </security>
  </MSM>
</WLANProfile>"#
    )
}

// ============================================================================
// Live RX/TX Throughput (`GetIfTable2`)
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetThroughput {
    pub rx_bytes_per_sec: u64,
    pub tx_bytes_per_sec: u64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
    pub active_interface: String,
}

#[derive(Debug, Default)]
pub struct ThroughputTracker {
    prev_rx: u64,
    prev_tx: u64,
    prev_at: Option<Instant>,
}

impl ThroughputTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self) -> SysResult<NetThroughput> {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        let err = unsafe { GetIfTable2(&mut table_ptr) };
        if err.is_err() || table_ptr.is_null() {
            return Err(SysError::win32("GetIfTable2", windows_core::Error::from_hresult(err.to_hresult())));
        }

        let (total_rx, total_tx, active_interface) = unsafe {
            let num = (*table_ptr).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), num);
            let mut rx_sum = 0u64;
            let mut tx_sum = 0u64;
            let mut best_name = String::new();
            let mut best_octets = 0u64;

            for row in rows {
                if row.OperStatus != IfOperStatusUp {
                    continue;
                }
                if row.Type == IF_TYPE_SOFTWARE_LOOPBACK || row.Type == IF_TYPE_TUNNEL {
                    continue;
                }
                // HardwareInterface (0x01) && !FilterInterface (0x02) prevents double-counting filter layers
                let flags = row.InterfaceAndOperStatusFlags._bitfield;
                if (flags & 0x01) == 0 || (flags & 0x02) != 0 {
                    continue;
                }
                rx_sum = rx_sum.saturating_add(row.InOctets);
                tx_sum = tx_sum.saturating_add(row.OutOctets);
                let combined = row.InOctets.saturating_add(row.OutOctets);
                if combined >= best_octets {
                    best_octets = combined;
                    best_name = wide_slice_to_string(&row.Alias);
                }
            }
            FreeMibTable(table_ptr.cast());
            (rx_sum, tx_sum, best_name)
        };

        let now = Instant::now();
        let (rx_rate, tx_rate) = match self.prev_at {
            Some(prev_t) => {
                let dt = now.duration_since(prev_t).as_secs_f64();
                if dt > 0.05 {
                    let drx = total_rx.saturating_sub(self.prev_rx) as f64 / dt;
                    let dtx = total_tx.saturating_sub(self.prev_tx) as f64 / dt;
                    (drx.round() as u64, dtx.round() as u64)
                } else {
                    (0, 0)
                }
            }
            None => (0, 0),
        };

        self.prev_rx = total_rx;
        self.prev_tx = total_tx;
        self.prev_at = Some(now);

        Ok(NetThroughput {
            rx_bytes_per_sec: rx_rate,
            tx_bytes_per_sec: tx_rate,
            total_rx_bytes: total_rx,
            total_tx_bytes: total_tx,
            active_interface,
        })
    }
}

// ============================================================================
// Bluetooth (`bluetoothapis.dll` + WinRT `Windows.Devices.Bluetooth`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
struct BluetoothFindRadioParams {
    dw_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BluetoothDeviceSearchParams {
    dw_size: u32,
    f_return_authenticated: BOOL,
    f_return_remembered: BOOL,
    f_return_unknown: BOOL,
    f_return_connected: BOOL,
    f_issue_inquiry: BOOL,
    c_timeout_multiplier: u8,
    h_radio: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy)]
union BluetoothAddressRaw {
    ull_long: u64,
    rg_bytes: [u8; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BluetoothDeviceInfoRaw {
    dw_size: u32,
    address: BluetoothAddressRaw,
    ul_class_of_device: u32,
    f_connected: BOOL,
    f_remembered: BOOL,
    f_authenticated: BOOL,
    st_last_seen: SYSTEMTIME,
    st_last_used: SYSTEMTIME,
    sz_name: [u16; 248],
}

impl Default for BluetoothDeviceInfoRaw {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

type FnBtFindFirstRadio = unsafe extern "system" fn(*const BluetoothFindRadioParams, *mut HANDLE) -> HANDLE;
type FnBtFindNextRadio = unsafe extern "system" fn(HANDLE, *mut HANDLE) -> BOOL;
type FnBtFindRadioClose = unsafe extern "system" fn(HANDLE) -> BOOL;
type FnBtFindFirstDevice =
    unsafe extern "system" fn(*const BluetoothDeviceSearchParams, *mut BluetoothDeviceInfoRaw) -> HANDLE;
type FnBtFindNextDevice =
    unsafe extern "system" fn(HANDLE, *mut BluetoothDeviceInfoRaw) -> BOOL;
type FnBtFindDeviceClose = unsafe extern "system" fn(HANDLE) -> BOOL;
type FnBtGetDeviceInfo = unsafe extern "system" fn(HANDLE, *mut BluetoothDeviceInfoRaw) -> u32;
type FnBtIsConnectable = unsafe extern "system" fn(HANDLE) -> BOOL;

struct BluetoothApi {
    _module: HMODULE,
    find_first_radio: FnBtFindFirstRadio,
    find_next_radio: FnBtFindNextRadio,
    find_radio_close: FnBtFindRadioClose,
    find_first_device: FnBtFindFirstDevice,
    find_next_device: FnBtFindNextDevice,
    find_device_close: FnBtFindDeviceClose,
    get_device_info: FnBtGetDeviceInfo,
    is_connectable: FnBtIsConnectable,
}

impl BluetoothApi {
    fn load() -> Option<Self> {
        let dll = to_wide_null("bluetoothapis.dll");
        let module = unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())) }
            .or_else(|_| {
                let cpl = to_wide_null("bthprops.cpl");
                unsafe { LoadLibraryW(PCWSTR(cpl.as_ptr())) }
            })
            .ok()?;

        unsafe {
            Some(Self {
                _module: module,
                find_first_radio: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothFindFirstRadio"))?),
                find_next_radio: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothFindNextRadio"))?),
                find_radio_close: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothFindRadioClose"))?),
                find_first_device: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothFindFirstDevice"))?),
                find_next_device: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothFindNextDevice"))?),
                find_device_close: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothFindDeviceClose"))?),
                get_device_info: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothGetDeviceInfo"))?),
                is_connectable: std::mem::transmute(GetProcAddress(module, windows_core::s!("BluetoothIsConnectable"))?),
            })
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothRadioInfo {
    pub present: bool,
    pub connectable: bool,
    pub address: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothDeviceInfo {
    pub name: String,
    pub address: String,
    pub address_u64: u64,
    pub connected: bool,
    pub paired: bool,
    pub remembered: bool,
    pub category: String,
}

pub struct BluetoothManager;

impl BluetoothManager {
    pub fn radio_status() -> BluetoothRadioInfo {
        let mut present = false;
        let mut connectable = false;
        let mut address = None;

        if let Some(api) = BluetoothApi::load() {
            let params = BluetoothFindRadioParams {
                dw_size: std::mem::size_of::<BluetoothFindRadioParams>() as u32,
            };
            let mut radio = HANDLE::default();
            let find = unsafe { (api.find_first_radio)(&params, &mut radio) };
            if !find.is_invalid() {
                present = true;
                if !radio.is_invalid() {
                    connectable = unsafe { (api.is_connectable)(radio) }.as_bool();
                    unsafe {
                        let _ = CloseHandle(radio);
                    }
                }
                while unsafe { (api.find_next_radio)(find, &mut radio) }.as_bool() {
                    if !radio.is_invalid() {
                        connectable |= unsafe { (api.is_connectable)(radio) }.as_bool();
                        unsafe {
                            let _ = CloseHandle(radio);
                        }
                    }
                }
                unsafe {
                    let _ = (api.find_radio_close)(find);
                }
            }
        }

        if let Ok(_winrt) = WinRtGuard::init() {
            if let Ok(op) = BluetoothAdapter::GetDefaultAsync() {
                if let Ok(adapter) = op.join() {
                    present = true;
                    if let Ok(addr) = adapter.BluetoothAddress() {
                        address = Some(format_bt_addr(addr));
                    }
                }
            }
        }

        BluetoothRadioInfo {
            present,
            connectable,
            address,
        }
    }

    /// Lists paired/remembered (and optionally freshly discovered) Bluetooth devices via Win32 + WinRT verification.
    pub fn list_devices(issue_inquiry: bool) -> SysResult<Vec<BluetoothDeviceInfo>> {
        let Some(api) = BluetoothApi::load() else {
            return Err(SysError::NotFound("bluetoothapis.dll not available".into()));
        };

        let mut devices = Vec::new();
        let search = BluetoothDeviceSearchParams {
            dw_size: std::mem::size_of::<BluetoothDeviceSearchParams>() as u32,
            f_return_authenticated: BOOL(1),
            f_return_remembered: BOOL(1),
            f_return_unknown: BOOL(if issue_inquiry { 1 } else { 0 }),
            f_return_connected: BOOL(1),
            f_issue_inquiry: BOOL(if issue_inquiry { 1 } else { 0 }),
            c_timeout_multiplier: if issue_inquiry { 2 } else { 0 },
            h_radio: HANDLE::default(),
        };

        let mut raw = BluetoothDeviceInfoRaw {
            dw_size: std::mem::size_of::<BluetoothDeviceInfoRaw>() as u32,
            ..Default::default()
        };

        let find = unsafe { (api.find_first_device)(&search, &mut raw) };
        if find.is_invalid() {
            return Ok(devices);
        }

        let _winrt = WinRtGuard::init().ok();
        loop {
            let _ = unsafe { (api.get_device_info)(HANDLE::default(), &mut raw) };
            let addr_u64 = unsafe { raw.address.ull_long };
            let mut connected = raw.f_connected.as_bool();
            let paired = raw.f_authenticated.as_bool();
            let remembered = raw.f_remembered.as_bool();
            let mut name = wide_slice_to_string(&raw.sz_name);

            if _winrt.is_some() && addr_u64 != 0 {
                if let Ok(op) = BluetoothDevice::FromBluetoothAddressAsync(addr_u64) {
                    if let Ok(bt_dev) = op.join() {
                        if let Ok(status) = bt_dev.ConnectionStatus() {
                            connected = status == BluetoothConnectionStatus::Connected;
                        }
                        if name.is_empty() {
                            if let Ok(wname) = bt_dev.Name() {
                                name = wname.to_string();
                            }
                        }
                    }
                }
            }

            let addr_str = format_bt_addr(addr_u64);
            if name.is_empty() {
                name = addr_str.clone();
            }
            devices.push(BluetoothDeviceInfo {
                name,
                address: addr_str,
                address_u64: addr_u64,
                connected,
                paired,
                remembered,
                category: classify_bt_cod(raw.ul_class_of_device).to_string(),
            });

            raw = BluetoothDeviceInfoRaw {
                dw_size: std::mem::size_of::<BluetoothDeviceInfoRaw>() as u32,
                ..Default::default()
            };
            if !unsafe { (api.find_next_device)(find, &mut raw) }.as_bool() {
                break;
            }
        }
        unsafe {
            let _ = (api.find_device_close)(find);
        }

        devices.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.cmp(&b.name)));
        Ok(devices)
    }
}

fn format_bt_addr(addr: u64) -> String {
    let b = addr.to_le_bytes();
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        b[5], b[4], b[3], b[2], b[1], b[0]
    )
}

fn classify_bt_cod(cod: u32) -> &'static str {
    let major = (cod >> 8) & 0x1F;
    match major {
        0x01 => "Computer",
        0x02 => "Phone",
        0x04 => "Audio",
        0x05 => "Peripheral",
        0x06 => "Imaging",
        0x07 => "Wearable",
        _ => "Bluetooth",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_frequency_band_and_channel_mapping() {
        assert_eq!(freq_mhz_to_channel_and_band(2412), (1, WifiBand::Band24GHz));
        assert_eq!(freq_mhz_to_channel_and_band(2437), (6, WifiBand::Band24GHz));
        assert_eq!(freq_mhz_to_channel_and_band(5180), (36, WifiBand::Band5GHz));
        assert_eq!(freq_mhz_to_channel_and_band(5955), (1, WifiBand::Band6GHz));
    }

    #[test]
    fn throughput_and_bt_status_do_not_panic() {
        let mut tracker = ThroughputTracker::new();
        let _ = tracker.sample();
        let _ = BluetoothManager::radio_status();
    }
}
