//! Shared internal helpers for `qs-services`: HTTP agent, error mapping, Base64, time, and atomic JSON I/O.

use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const USER_AGENT: &str = "quickshell-win/0.1.0 (Windows NT 10.0; Win64; x64)";

/// Builds a `ureq::Agent` configured with `timeout_secs` and explicit HTTP status inspection.
pub fn http_agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs.max(1))))
        .http_status_as_error(false)
        .build();
    config.into()
}

/// Builds a `ureq::Agent` where streaming responses should not be capped by a short total request timeout.
pub fn streaming_http_agent(connect_timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(connect_timeout_secs.max(1))))
        .timeout_recv_body(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .build();
    config.into()
}

/// Checks HTTP status on a `ureq` response; reads a short snippet on `>= 400` and returns `ServiceError::Http`.
pub fn ensure_http_ok(
    resp: &mut ureq::http::Response<ureq::Body>,
    context: &str,
) -> ServiceResult<u16> {
    let status = resp.status().as_u16();
    if status < 400 {
        return Ok(status);
    }
    let mut snippet = String::new();
    let _ = resp
        .body_mut()
        .as_reader()
        .take(2048)
        .read_to_string(&mut snippet);
    let detail = snippet.trim();
    let msg = if detail.is_empty() {
        format!("{context}: HTTP {status}")
    } else {
        format!("{context}: HTTP {status}: {detail}")
    };
    Err(ServiceError::Http {
        status,
        message: msg,
    })
}

pub fn send_json_post(
    req: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &impl Serialize,
    context: &str,
) -> ServiceResult<ureq::http::Response<ureq::Body>> {
    let bytes = serde_json::to_vec(body)
        .map_err(|e| ServiceError::Parse(format!("{context} JSON serialize: {e}")))?;
    req.header("Content-Type", "application/json")
        .send(bytes)
        .map_err(|e| ServiceError::Network(format!("{context}: {e}")))
}

pub fn read_text_response(
    mut resp: ureq::http::Response<ureq::Body>,
    context: &str,
) -> ServiceResult<String> {
    ensure_http_ok(&mut resp, context)?;
    resp.body_mut()
        .read_to_string()
        .map_err(|e| ServiceError::Network(format!("{context} body read: {e}")))
}

pub fn read_json_response<T: for<'de> Deserialize<'de>>(
    mut resp: ureq::http::Response<ureq::Body>,
    context: &str,
) -> ServiceResult<T> {
    ensure_http_ok(&mut resp, context)?;
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| ServiceError::Network(format!("{context} body read: {e}")))?;
    serde_json::from_str(&text)
        .map_err(|e| ServiceError::Parse(format!("{context} JSON parse: {e}")))
}

pub fn read_bytes_response(
    mut resp: ureq::http::Response<ureq::Body>,
    context: &str,
    max_bytes: usize,
) -> ServiceResult<Vec<u8>> {
    ensure_http_ok(&mut resp, context)?;
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| ServiceError::Network(format!("{context} bytes read: {e}")))?;
    if buf.len() > max_bytes {
        return Err(ServiceError::Network(format!(
            "{context}: response exceeded {max_bytes} bytes"
        )));
    }
    Ok(buf)
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHA[((n >> 18) & 0x3f) as usize] as char);
        out.push(ALPHA[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHA[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHA[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decodes standard or URL-safe Base64, ignoring whitespace and tolerating omitted `=` padding.
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    const TABLE: [i8; 256] = {
        let mut t = [-1i8; 256];
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut i = 0;
        while i < alpha.len() {
            t[alpha[i] as usize] = i as i8;
            i += 1;
        }
        t[b'-' as usize] = 62;
        t[b'_' as usize] = 63;
        t
    };

    let mut clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.is_empty() {
        return Some(Vec::new());
    }
    while clean.len() % 4 != 0 {
        clean.push(b'=');
    }

    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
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

pub fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn unix_timestamp_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Converts Unix seconds to `(year, month, day)` in UTC using Howard Hinnant's civil algorithm.
pub fn unix_secs_to_ymd_utc(secs: u64) -> (i32, u32, u32) {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

pub fn today_ymd_utc() -> String {
    let (y, m, d) = unix_secs_to_ymd_utc(unix_timestamp_secs());
    format!("{y:04}-{m:02}-{d:02}")
}

/// Sanitizes an arbitrary identifier/title for safe Windows filenames.
pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim().trim_end_matches(['.', ' ']).to_string();
    let candidate = if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed
    };
    let upper = candidate.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or(&upper);
    let reserved = matches!(
        stem,
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        format!("_{candidate}")
    } else {
        candidate
    }
}

pub fn load_json_or_default<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_json_atomic<T: Serialize>(path: &Path, value: &T) -> ServiceResult<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| ServiceError::Parse(format!("JSON serialize {}: {e}", path.display())))?;
    write_bytes_atomic(path, text.as_bytes())
}

pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> ServiceResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data");
    let tmp_path = path.with_file_name(format!(".{file_name}.{pid}.{nanos}.tmp"));
    if let Err(e) = fs::write(&tmp_path, bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.into());
    }
    Ok(())
}

/// Guesses an image file extension from magic bytes or URL fallback.
pub fn detect_image_extension(bytes: &[u8], url_hint: &str) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return "png";
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return "jpg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "gif";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "webp";
    }
    if bytes.starts_with(b"BM") {
        return "bmp";
    }
    let lower = url_hint.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    if lower.ends_with(".png") {
        "png"
    } else if lower.ends_with(".webp") {
        "webp"
    } else if lower.ends_with(".gif") {
        "gif"
    } else if lower.ends_with(".bmp") {
        "bmp"
    } else {
        "jpg"
    }
}
