//! Shared internal helpers: COM/WinRT RAII guards, UTF-16 conversion, hidden process runner,
//! pure-Rust SHA-1 / HMAC-SHA1 / SHA-256 / TOTP / Base64 / URL / XML utilities, and WMI COM client.

use crate::{SysError, SysResult};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::process::{Command, Output};
use windows_core::{BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, CoTaskMemFree, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4, VT_LPWSTR, VT_UI1, VT_UI4, VariantClear};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

/// RAII COM apartment guard. Handles `RPC_E_CHANGED_MODE` gracefully without unbalanced `CoUninitialize`.
pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub fn init_mta() -> SysResult<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { should_uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self { should_uninit: false })
        } else {
            Err(SysError::win32("CoInitializeEx", windows_core::Error::from_hresult(hr)))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// RAII WinRT apartment guard.
pub struct WinRtGuard {
    should_uninit: bool,
}

impl WinRtGuard {
    pub fn init() -> SysResult<Self> {
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => Ok(Self { should_uninit: true }),
            Err(e) if e.code() == RPC_E_CHANGED_MODE => Ok(Self { should_uninit: false }),
            Err(e) => Err(SysError::win32("RoInitialize", e)),
        }
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { RoUninitialize() };
        }
    }
}

/// RAII guard for `VARIANT` ensuring `VariantClear` on drop.
pub struct VariantGuard(pub VARIANT);

impl VariantGuard {
    pub fn new() -> Self {
        Self(VARIANT::default())
    }
}

impl Drop for VariantGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

/// RAII guard for `PROPVARIANT` ensuring `PropVariantClear` on drop.
pub struct PropVariantGuard(pub PROPVARIANT);

impl PropVariantGuard {
    pub fn as_string(&self) -> Option<String> {
        unsafe {
            let inner = &*self.0.Anonymous.Anonymous;
            if inner.vt == VT_LPWSTR {
                let ptr = inner.Anonymous.pwszVal;
                if !ptr.0.is_null() {
                    return Some(pwstr_to_string(ptr));
                }
            } else if inner.vt == VT_BSTR {
                let s = &*inner.Anonymous.bstrVal;
                return Some(String::from_utf16_lossy(s));
            }
        }
        None
    }
}

impl Drop for PropVariantGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = PropVariantClear(&mut self.0);
        }
    }
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_slice_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

/// Reads a NUL-terminated UTF-16 `PWSTR` without freeing it.
pub unsafe fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.0.add(len) != 0 {
            len += 1;
            if len > 32768 {
                break;
            }
        }
        let slice = std::slice::from_raw_parts(ptr.0, len);
        String::from_utf16_lossy(slice)
    }
}

/// Reads and frees a COM-allocated `PWSTR` via `CoTaskMemFree`.
pub unsafe fn take_cotask_pwstr(ptr: PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    let s = unsafe { pwstr_to_string(ptr) };
    unsafe { CoTaskMemFree(Some(ptr.0 as *const c_void)) };
    s
}

/// Runs a subprocess completely hidden (`CREATE_NO_WINDOW`) so console windows never flash.
pub fn run_hidden(program: &str, args: &[&str]) -> SysResult<Output> {
    Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                SysError::NotFound(format!("{program} not found"))
            } else {
                SysError::Io(format!("{program}: {e}"))
            }
        })
}

// ============================================================================
// Pure-Rust Cryptographic Primitives & Text Encodings (SHA-1, HMAC-SHA1, SHA-256, TOTP, Base64)
// ============================================================================

/// Pure-Rust RFC 3174 SHA-1 implementation.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Pure-Rust RFC 2104 HMAC-SHA1.
pub fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1(key);
        key_block[..20].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    for &b in &key_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(message);
    let inner_hash = sha1(&inner);

    let mut outer = [0u8; 64 + 20];
    for (i, &b) in key_block.iter().enumerate() {
        outer[i] = b ^ 0x5C;
    }
    outer[64..].copy_from_slice(&inner_hash);
    sha1(&outer)
}

/// Pure-Rust FIPS 180-4 SHA-256 implementation.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
        0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
        0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
        0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
        0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
        0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
        0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
        0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// RFC 6238 TOTP using HMAC-SHA1 with configurable period and digit count.
pub fn totp_sha1(secret: &[u8], unix_secs: u64, period_secs: u64, digits: u32) -> String {
    let counter = unix_secs / period_secs.max(1);
    let digest = hmac_sha1(secret, &counter.to_be_bytes());
    let offset = (digest[19] & 0x0f) as usize;
    let bin = ((digest[offset] as u32 & 0x7f) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    let modulo = 10u32.pow(digits.clamp(1, 9));
    let code = bin % modulo;
    format!("{:0width$}", code, width = digits as usize)
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    const TABLE: [i8; 256] = {
        let mut t = [-1i8; 256];
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut i = 0;
        while i < alpha.len() {
            t[alpha[i] as usize] = i as i8;
            i += 1;
        }
        t
    };

    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if i < 2 {
                    return None;
                }
                pad += 1;
                vals[i] = 0;
            } else {
                if pad > 0 {
                    return None;
                }
                let v = TABLE[b as usize];
                if v < 0 {
                    return None;
                }
                vals[i] = v as u8;
            }
        }
        let n = ((vals[0] as u32) << 18)
            | ((vals[1] as u32) << 12)
            | ((vals[2] as u32) << 6)
            | (vals[3] as u32);
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad == 0 {
            out.push(n as u8);
        }
    }
    Some(out)
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push('%');
            out.push(char::from_digit((b >> 4) as u32, 16).unwrap().to_ascii_uppercase());
            out.push(char::from_digit((b & 0x0f) as u32, 16).unwrap().to_ascii_uppercase());
        }
    }
    out
}

pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

// ============================================================================
// Minimal In-Process WMI COM Client (avoids Win32_System_Wmi feature dependency & PowerShell)
// ============================================================================

const CLSID_WBEM_LOCATOR: GUID = GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
const IID_IWBEM_LOCATOR: GUID = GUID::from_u128(0xdc12a687_737f_11cf_884d_00aa004b2e24);

#[repr(C)]
struct IWbemLocatorVtbl {
    base: windows_core::IUnknown_Vtbl,
    connect_server: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        i32,
        *const u16,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
}

#[repr(C)]
struct IWbemServicesVtbl {
    base: windows_core::IUnknown_Vtbl,
    open_namespace: usize,
    cancel_async_call: usize,
    query_object_sink: usize,
    get_object: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        i32,
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    get_object_async: usize,
    put_class: usize,
    put_class_async: usize,
    delete_class: usize,
    delete_class_async: usize,
    create_class_enum: usize,
    create_class_enum_async: usize,
    put_instance: usize,
    put_instance_async: usize,
    delete_instance: usize,
    delete_instance_async: usize,
    create_instance_enum: usize,
    create_instance_enum_async: usize,
    exec_query: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const u16,
        i32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    exec_query_async: usize,
    exec_notification_query: usize,
    exec_notification_query_async: usize,
    exec_method: unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const u16,
        i32,
        *mut c_void,
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
}

#[repr(C)]
struct IEnumWbemClassObjectVtbl {
    base: windows_core::IUnknown_Vtbl,
    reset: usize,
    next: unsafe extern "system" fn(
        *mut c_void,
        i32,
        u32,
        *mut *mut c_void,
        *mut u32,
    ) -> HRESULT,
}

#[repr(C)]
struct IWbemClassObjectVtbl {
    base: windows_core::IUnknown_Vtbl,
    get_qualifier_set: usize,
    get: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        i32,
        *mut VARIANT,
        *mut i32,
        *mut i32,
    ) -> HRESULT,
    put: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        i32,
        *const VARIANT,
        i32,
    ) -> HRESULT,
    delete: usize,
    get_names: usize,
    begin_enumeration: usize,
    next: usize,
    end_enumeration: usize,
    get_property_qualifier_set: usize,
    clone: usize,
    get_object_text: usize,
    spawn_derived_class: usize,
    spawn_instance: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> HRESULT,
    compare_to: usize,
    get_property_origin: usize,
    inherits_from: usize,
    get_method: unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        i32,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
}

#[repr(transparent)]
#[derive(Clone)]
pub struct WbemServices(IUnknown);

#[repr(transparent)]
#[derive(Clone)]
pub struct WbemObject(IUnknown);

impl WbemObject {
    pub fn get_u32(&self, prop: &str) -> Option<u32> {
        let wide = to_wide_null(prop);
        let mut vg = VariantGuard::new();
        unsafe {
            let vtbl = &*(self.0.as_raw() as *const *const IWbemClassObjectVtbl).read();
            let hr = (vtbl.get)(
                self.0.as_raw(),
                PCWSTR(wide.as_ptr()),
                0,
                &mut vg.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if hr.is_err() {
                return None;
            }
            let inner = &*vg.0.Anonymous.Anonymous;
            if inner.vt == VT_I4 {
                u32::try_from(inner.Anonymous.lVal).ok()
            } else if inner.vt == VT_UI4 {
                Some(inner.Anonymous.ulVal)
            } else if inner.vt == VT_UI1 {
                Some(inner.Anonymous.bVal as u32)
            } else {
                None
            }
        }
    }

    pub fn get_string(&self, prop: &str) -> Option<String> {
        let wide = to_wide_null(prop);
        let mut vg = VariantGuard::new();
        unsafe {
            let vtbl = &*(self.0.as_raw() as *const *const IWbemClassObjectVtbl).read();
            let hr = (vtbl.get)(
                self.0.as_raw(),
                PCWSTR(wide.as_ptr()),
                0,
                &mut vg.0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if hr.is_err() {
                return None;
            }
            let inner = &*vg.0.Anonymous.Anonymous;
            if inner.vt == VT_BSTR {
                let s = &*inner.Anonymous.bstrVal;
                Some(String::from_utf16_lossy(s))
            } else {
                None
            }
        }
    }

    pub fn put_i32(&self, prop: &str, value: i32) -> SysResult<()> {
        let wide = to_wide_null(prop);
        let mut vg = VariantGuard::new();
        unsafe {
            let inner = &mut *vg.0.Anonymous.Anonymous;
            inner.vt = VT_I4;
            inner.Anonymous.lVal = value;
            let vtbl = &*(self.0.as_raw() as *const *const IWbemClassObjectVtbl).read();
            (vtbl.put)(self.0.as_raw(), PCWSTR(wide.as_ptr()), 0, &vg.0, 0)
                .ok()
                .map_err(|e| SysError::win32("IWbemClassObject::Put", e))
        }
    }

    pub fn put_u8(&self, prop: &str, value: u8) -> SysResult<()> {
        let wide = to_wide_null(prop);
        let mut vg = VariantGuard::new();
        unsafe {
            let inner = &mut *vg.0.Anonymous.Anonymous;
            inner.vt = VT_UI1;
            inner.Anonymous.bVal = value;
            let vtbl = &*(self.0.as_raw() as *const *const IWbemClassObjectVtbl).read();
            (vtbl.put)(self.0.as_raw(), PCWSTR(wide.as_ptr()), 0, &vg.0, 0)
                .ok()
                .map_err(|e| SysError::win32("IWbemClassObject::Put", e))
        }
    }
}

pub fn wmi_connect(namespace: &str) -> SysResult<WbemServices> {
    let mut loc_raw: *mut c_void = std::ptr::null_mut();
    unsafe {
        let unk: IUnknown = CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| SysError::win32("CoCreateInstance(WbemLocator)", e))?;
        let hr = unk.query(&IID_IWBEM_LOCATOR, &mut loc_raw);
        if hr.is_err() || loc_raw.is_null() {
            return Err(SysError::win32(
                "QueryInterface(IWbemLocator)",
                windows_core::Error::from_hresult(hr),
            ));
        }
        let locator = IUnknown::from_raw(loc_raw);
        let ns_bstr = BSTR::from(namespace);
        let mut svc_raw: *mut c_void = std::ptr::null_mut();
        let vtbl = &*(locator.as_raw() as *const *const IWbemLocatorVtbl).read();
        let hr = (vtbl.connect_server)(
            locator.as_raw(),
            ns_bstr.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut svc_raw,
        );
        if hr.is_err() || svc_raw.is_null() {
            return Err(SysError::win32(
                "IWbemLocator::ConnectServer",
                windows_core::Error::from_hresult(hr),
            ));
        }
        let svc = IUnknown::from_raw(svc_raw);
        let _ = CoSetProxyBlanket(
            &svc,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Ok(WbemServices(svc))
    }
}

impl WbemServices {
    pub fn exec_query(&self, wql: &str) -> SysResult<Vec<WbemObject>> {
        let lang = BSTR::from("WQL");
        let query = BSTR::from(wql);
        // WBEM_FLAG_FORWARD_ONLY (0x20) | WBEM_FLAG_RETURN_IMMEDIATELY (0x10)
        const FLAGS: i32 = 0x30;
        let mut enum_raw: *mut c_void = std::ptr::null_mut();
        unsafe {
            let vtbl = &*(self.0.as_raw() as *const *const IWbemServicesVtbl).read();
            let hr = (vtbl.exec_query)(
                self.0.as_raw(),
                lang.as_ptr(),
                query.as_ptr(),
                FLAGS,
                std::ptr::null_mut(),
                &mut enum_raw,
            );
            if hr.is_err() || enum_raw.is_null() {
                return Err(SysError::win32(
                    "IWbemServices::ExecQuery",
                    windows_core::Error::from_hresult(hr),
                ));
            }
            let enumerator = IUnknown::from_raw(enum_raw);
            let enum_vtbl = &*(enumerator.as_raw() as *const *const IEnumWbemClassObjectVtbl).read();
            let mut results = Vec::new();
            for _ in 0..64 {
                let mut obj_raw: *mut c_void = std::ptr::null_mut();
                let mut returned: u32 = 0;
                // 2000ms timeout avoids hanging indefinitely on stalled WMI providers
                let hr = (enum_vtbl.next)(enumerator.as_raw(), 2000, 1, &mut obj_raw, &mut returned);
                if hr.is_err() || returned == 0 || obj_raw.is_null() {
                    break;
                }
                results.push(WbemObject(IUnknown::from_raw(obj_raw)));
            }
            Ok(results)
        }
    }

    pub fn exec_method_with_in_params<F>(
        &self,
        class_name: &str,
        object_path: &str,
        method_name: &str,
        fill_params: F,
    ) -> SysResult<()>
    where
        F: FnOnce(&WbemObject) -> SysResult<()>,
    {
        let cls_bstr = BSTR::from(class_name);
        let path_bstr = BSTR::from(object_path);
        let method_bstr = BSTR::from(method_name);
        let method_wide = to_wide_null(method_name);

        unsafe {
            let vtbl = &*(self.0.as_raw() as *const *const IWbemServicesVtbl).read();
            let mut cls_raw: *mut c_void = std::ptr::null_mut();
            let hr = (vtbl.get_object)(
                self.0.as_raw(),
                cls_bstr.as_ptr(),
                0,
                std::ptr::null_mut(),
                &mut cls_raw,
                std::ptr::null_mut(),
            );
            if hr.is_err() || cls_raw.is_null() {
                return Err(SysError::win32(
                    "IWbemServices::GetObject",
                    windows_core::Error::from_hresult(hr),
                ));
            }
            let cls_obj = IUnknown::from_raw(cls_raw);
            let obj_vtbl = &*(cls_obj.as_raw() as *const *const IWbemClassObjectVtbl).read();

            let mut in_sig_raw: *mut c_void = std::ptr::null_mut();
            let hr = (obj_vtbl.get_method)(
                cls_obj.as_raw(),
                PCWSTR(method_wide.as_ptr()),
                0,
                &mut in_sig_raw,
                std::ptr::null_mut(),
            );
            if hr.is_err() || in_sig_raw.is_null() {
                return Err(SysError::win32(
                    "IWbemClassObject::GetMethod",
                    windows_core::Error::from_hresult(hr),
                ));
            }
            let in_sig = IUnknown::from_raw(in_sig_raw);
            let sig_vtbl = &*(in_sig.as_raw() as *const *const IWbemClassObjectVtbl).read();

            let mut in_inst_raw: *mut c_void = std::ptr::null_mut();
            let hr = (sig_vtbl.spawn_instance)(in_sig.as_raw(), 0, &mut in_inst_raw);
            if hr.is_err() || in_inst_raw.is_null() {
                return Err(SysError::win32(
                    "IWbemClassObject::SpawnInstance",
                    windows_core::Error::from_hresult(hr),
                ));
            }
            let in_inst = WbemObject(IUnknown::from_raw(in_inst_raw));
            fill_params(&in_inst)?;

            let hr = (vtbl.exec_method)(
                self.0.as_raw(),
                path_bstr.as_ptr(),
                method_bstr.as_ptr(),
                0,
                std::ptr::null_mut(),
                in_inst.0.as_raw(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            hr.ok()
                .map_err(|e| SysError::win32("IWbemServices::ExecMethod", e))
        }
    }
}
