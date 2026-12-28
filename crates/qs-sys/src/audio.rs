//! Windows Core Audio (`IMMDeviceEnumerator`, `IAudioEndpointVolume`) volume, mute,
//! active render device enumeration, and default audio endpoint switching.

use crate::util::{ComGuard, PropVariantGuard, take_cotask_pwstr, to_wide_null};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use windows_core::{GUID, HRESULT, IUnknown, Interface, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

/// `PKEY_Device_FriendlyName` (`{a45c254e-df1c-4efd-8020-67d146a850e0}`, pid 14).
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
const IID_IPOLICY_CONFIG_WIN10: GUID = GUID::from_u128(0x6be54be8_a068_4875_a49d_0c2966473b11);

#[repr(C)]
struct IPolicyConfigVtbl {
    base: windows_core::IUnknown_Vtbl,
    get_mix_format: usize,
    get_device_format: usize,
    reset_device_format: usize,
    set_device_format: usize,
    get_processing_period: usize,
    set_processing_period: usize,
    get_share_mode: usize,
    set_share_mode: usize,
    get_property_value: usize,
    set_property_value: usize,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
    set_endpoint_visibility: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioState {
    pub volume: f32,
    pub muted: bool,
    pub devices: Vec<AudioDevice>,
    pub default_device_name: String,
}

/// Core Audio controller supporting 0.0..=1.5 display volume (endpoint clamped 0.0..=1.0),
/// mute toggling, active render endpoint enumeration, and default device switching.
#[derive(Debug, Default)]
pub struct AudioController {
    boosted_volume: Option<f32>,
}

impl AudioController {
    pub fn new() -> Self {
        Self { boosted_volume: None }
    }

    pub fn get_state(&mut self) -> SysResult<AudioState> {
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        let devices = list_render_devices_with_enum(&enumerator)?;
        let default_device_name = devices
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.clone())
            .unwrap_or_default();

        let (volume, muted) = match default_endpoint_volume(&enumerator) {
            Ok(ep) => {
                let hw = unsafe { ep.GetMasterVolumeLevelScalar()? };
                let muted = unsafe { ep.GetMute()?.as_bool() };
                let effective = self.resolve_effective_volume(hw);
                (effective, muted)
            }
            Err(_) => (0.0, false),
        };

        Ok(AudioState {
            volume,
            muted,
            devices,
            default_device_name,
        })
    }

    pub fn get_volume(&mut self) -> SysResult<f32> {
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        let ep = default_endpoint_volume(&enumerator)?;
        let hw = unsafe { ep.GetMasterVolumeLevelScalar()? };
        Ok(self.resolve_effective_volume(hw))
    }

    /// Sets volume in `0.0..=1.5`, clamping hardware endpoint to `0.0..=1.0` while preserving
    /// boost display state when above `1.0`.
    pub fn set_volume(&mut self, volume: f32) -> SysResult<f32> {
        let clamped = volume.clamp(0.0, 1.5);
        let hw_scalar = clamped.clamp(0.0, 1.0);
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        let ep = default_endpoint_volume(&enumerator)?;
        unsafe { ep.SetMasterVolumeLevelScalar(hw_scalar, std::ptr::null())? };
        self.boosted_volume = if clamped > 1.001 { Some(clamped) } else { None };
        Ok(clamped)
    }

    pub fn is_muted(&self) -> SysResult<bool> {
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        let ep = default_endpoint_volume(&enumerator)?;
        Ok(unsafe { ep.GetMute()?.as_bool() })
    }

    pub fn set_muted(&self, muted: bool) -> SysResult<()> {
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        let ep = default_endpoint_volume(&enumerator)?;
        unsafe { ep.SetMute(muted, std::ptr::null())? };
        Ok(())
    }

    pub fn toggle_mute(&self) -> SysResult<bool> {
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        let ep = default_endpoint_volume(&enumerator)?;
        let next = !unsafe { ep.GetMute()?.as_bool() };
        unsafe { ep.SetMute(next, std::ptr::null())? };
        Ok(next)
    }

    pub fn list_devices(&self) -> SysResult<Vec<AudioDevice>> {
        let _com = ComGuard::init_mta()?;
        let enumerator = create_enumerator()?;
        list_render_devices_with_enum(&enumerator)
    }

    /// Switches the Windows default playback device across `eConsole`, `eMultimedia`, and `eCommunications`.
    pub fn set_default_device(&self, device_id: &str) -> SysResult<()> {
        if device_id.trim().is_empty() {
            return Err(SysError::InvalidArg("device_id cannot be empty".into()));
        }
        let _com = ComGuard::init_mta()?;
        let wide_id = to_wide_null(device_id);
        let unk: IUnknown = unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
            .map_err(|e| SysError::win32("CoCreateInstance(PolicyConfig)", e))?;
        let mut raw_policy: *mut c_void = std::ptr::null_mut();
        let mut hr = unsafe { unk.query(&IID_IPOLICY_CONFIG, &mut raw_policy) };
        if hr.is_err() || raw_policy.is_null() {
            hr = unsafe { unk.query(&IID_IPOLICY_CONFIG_WIN10, &mut raw_policy) };
        }
        if hr.is_err() || raw_policy.is_null() {
            return Err(SysError::win32(
                "QueryInterface(IPolicyConfig)",
                windows_core::Error::from_hresult(hr),
            ));
        }

        let policy = unsafe { IUnknown::from_raw(raw_policy) };
        let vtbl = unsafe { &*(policy.as_raw() as *const *const IPolicyConfigVtbl).read() };
        for role in [eConsole, eMultimedia, eCommunications] {
            let hr = unsafe {
                (vtbl.set_default_endpoint)(policy.as_raw(), PCWSTR(wide_id.as_ptr()), role)
            };
            if hr.is_err() {
                return Err(SysError::win32(
                    "IPolicyConfig::SetDefaultEndpoint",
                    windows_core::Error::from_hresult(hr),
                ));
            }
        }
        Ok(())
    }

    fn resolve_effective_volume(&mut self, hw_scalar: f32) -> f32 {
        if hw_scalar < 0.995 {
            self.boosted_volume = None;
            hw_scalar
        } else if let Some(boost) = self.boosted_volume {
            boost
        } else {
            hw_scalar
        }
    }
}

fn create_enumerator() -> SysResult<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| SysError::win32("MMDeviceEnumerator", e))
}

fn default_endpoint_volume(enumerator: &IMMDeviceEnumerator) -> SysResult<IAudioEndpointVolume> {
    let device: IMMDevice = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| SysError::win32("GetDefaultAudioEndpoint", e))?;
    unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }
        .map_err(|e| SysError::win32("Activate(IAudioEndpointVolume)", e))
}

fn list_render_devices_with_enum(enumerator: &IMMDeviceEnumerator) -> SysResult<Vec<AudioDevice>> {
    let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .ok()
        .and_then(|d| unsafe { d.GetId().ok() })
        .map(|pw| unsafe { take_cotask_pwstr(pw) })
        .unwrap_or_default();

    let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
        .map_err(|e| SysError::win32("EnumAudioEndpoints", e))?;
    let count = unsafe { collection.GetCount()? };

    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let Ok(dev) = (unsafe { collection.Item(i) }) else {
            continue;
        };
        let Ok(id_pw) = (unsafe { dev.GetId() }) else {
            continue;
        };
        let id = unsafe { take_cotask_pwstr(id_pw) };
        let name = read_device_friendly_name(&dev).unwrap_or_else(|| id.clone());
        let is_default = !default_id.is_empty() && id == default_id;
        out.push(AudioDevice { id, name, is_default });
    }
    Ok(out)
}

fn read_device_friendly_name(dev: &IMMDevice) -> Option<String> {
    let store: IPropertyStore = unsafe { dev.OpenPropertyStore(STGM_READ) }.ok()?;
    let pv = PropVariantGuard(unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) }.ok()?);
    pv.as_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boost_volume_logic_resets_when_hardware_drops() {
        let mut ctrl = AudioController::new();
        ctrl.boosted_volume = Some(1.35);
        assert!((ctrl.resolve_effective_volume(1.0) - 1.35).abs() < 1e-4);
        assert!((ctrl.resolve_effective_volume(0.6) - 0.6).abs() < 1e-4);
        assert!(ctrl.boosted_volume.is_none());
    }

    #[test]
    fn enumerate_audio_does_not_panic() {
        let mut ctrl = AudioController::new();
        match ctrl.get_state() {
            Ok(state) => {
                assert!(state.volume >= 0.0 && state.volume <= 1.5);
            }
            Err(_) => {
                // Acceptable on headless environments without an active audio endpoint.
            }
        }
    }
}
