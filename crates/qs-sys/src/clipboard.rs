//! Windows clipboard text/image read & write plus zero-overhead sequence watcher (`GetClipboardSequenceNumber`).

use crate::compositor::CapturedImage;
use crate::util::{to_wide_null, wide_slice_to_string};
use crate::{SysError, SysResult};
use std::ffi::c_void;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::{BI_BITFIELDS, BI_RGB, BITMAPINFOHEADER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};

#[derive(Debug, Clone)]
pub enum ClipboardContent {
    Empty,
    Text(String),
    Image(CapturedImage),
}

#[derive(Debug, Clone)]
pub struct ClipboardEvent {
    pub sequence_number: u32,
    pub content: ClipboardContent,
}

struct ClipboardLock;

impl ClipboardLock {
    fn open() -> SysResult<Self> {
        for attempt in 0..6 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if attempt < 5 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        Err(SysError::Unsupported(
            "OpenClipboard failed (clipboard busy)".into(),
        ))
    }
}

impl Drop for ClipboardLock {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn read_text() -> SysResult<Option<String>> {
    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32) }.is_err() {
        return Ok(None);
    }
    let _lock = ClipboardLock::open()?;
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT.0 as u32) }
        .map_err(|e| SysError::win32("GetClipboardData(CF_UNICODETEXT)", e))?;
    let hglobal = HGLOBAL(handle.0);
    let byte_len = unsafe { GlobalSize(hglobal) };
    if byte_len < 2 {
        return Ok(Some(String::new()));
    }
    let ptr = unsafe { GlobalLock(hglobal) } as *const u16;
    if ptr.is_null() {
        return Err(SysError::Unsupported("GlobalLock failed".into()));
    }
    let wlen = byte_len / 2;
    let slice = unsafe { std::slice::from_raw_parts(ptr, wlen) };
    let text = wide_slice_to_string(slice);
    unsafe {
        let _ = GlobalUnlock(hglobal);
    }
    Ok(Some(text))
}

pub fn write_text(text: &str) -> SysResult<()> {
    let wide = to_wide_null(text);
    let bytes = wide.len() * 2;
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
        .map_err(|e| SysError::win32("GlobalAlloc", e))?;
    let dst = unsafe { GlobalLock(hmem) } as *mut u16;
    if dst.is_null() {
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(SysError::Unsupported("GlobalLock failed".into()));
    }
    unsafe {
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        let _ = GlobalUnlock(hmem);
    }

    let _lock = match ClipboardLock::open() {
        Ok(l) => l,
        Err(e) => {
            unsafe {
                let _ = GlobalFree(Some(hmem));
            }
            return Err(e);
        }
    };
    if let Err(e) = unsafe { EmptyClipboard() } {
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(SysError::win32("EmptyClipboard", e));
    }
    if let Err(e) = unsafe { SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hmem.0))) } {
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(SysError::win32("SetClipboardData(CF_UNICODETEXT)", e));
    }
    // Ownership transfers to Windows on SetClipboardData success.
    Ok(())
}

pub fn read_image_bgra() -> SysResult<Option<CapturedImage>> {
    if unsafe { IsClipboardFormatAvailable(CF_DIB.0 as u32) }.is_err() {
        return Ok(None);
    }
    let _lock = ClipboardLock::open()?;
    let handle = unsafe { GetClipboardData(CF_DIB.0 as u32) }
        .map_err(|e| SysError::win32("GetClipboardData(CF_DIB)", e))?;
    let hglobal = HGLOBAL(handle.0);
    let size = unsafe { GlobalSize(hglobal) };
    if size < std::mem::size_of::<BITMAPINFOHEADER>() {
        return Ok(None);
    }
    let ptr = unsafe { GlobalLock(hglobal) } as *const u8;
    if ptr.is_null() {
        return Err(SysError::Unsupported("GlobalLock(CF_DIB) failed".into()));
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, size) };
    let decoded = dib_bytes_to_bgra(bytes);
    unsafe {
        let _ = GlobalUnlock(hglobal);
    }
    Ok(decoded)
}

pub fn write_image_bgra(width: u32, height: u32, bgra: &[u8]) -> SysResult<()> {
    let dib = bgra_to_dib_bytes(width, height, bgra)?;
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, dib.len()) }
        .map_err(|e| SysError::win32("GlobalAlloc(CF_DIB)", e))?;
    let dst = unsafe { GlobalLock(hmem) } as *mut u8;
    if dst.is_null() {
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(SysError::Unsupported("GlobalLock failed".into()));
    }
    unsafe {
        std::ptr::copy_nonoverlapping(dib.as_ptr(), dst, dib.len());
        let _ = GlobalUnlock(hmem);
    }

    let _lock = match ClipboardLock::open() {
        Ok(l) => l,
        Err(e) => {
            unsafe {
                let _ = GlobalFree(Some(hmem));
            }
            return Err(e);
        }
    };
    if let Err(e) = unsafe { EmptyClipboard() } {
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(SysError::win32("EmptyClipboard", e));
    }
    if let Err(e) = unsafe { SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(hmem.0))) } {
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(SysError::win32("SetClipboardData(CF_DIB)", e));
    }
    Ok(())
}

pub fn read_any() -> SysResult<ClipboardContent> {
    if let Some(txt) = read_text()? {
        return Ok(ClipboardContent::Text(txt));
    }
    if let Some(img) = read_image_bgra()? {
        return Ok(ClipboardContent::Image(img));
    }
    Ok(ClipboardContent::Empty)
}

pub fn bgra_to_dib_bytes(width: u32, height: u32, bgra: &[u8]) -> SysResult<Vec<u8>> {
    let expected = (width as usize) * (height as usize) * 4;
    if width == 0 || height == 0 || bgra.len() < expected {
        return Err(SysError::InvalidArg("Invalid BGRA dimensions or buffer length".into()));
    }
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let mut out = vec![0u8; hdr_size + expected];
    let hdr = BITMAPINFOHEADER {
        biSize: hdr_size as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: expected as u32,
        ..Default::default()
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&hdr as *const BITMAPINFOHEADER) as *const u8,
            out.as_mut_ptr(),
            hdr_size,
        );
    }
    out[hdr_size..].copy_from_slice(&bgra[..expected]);
    Ok(out)
}

pub fn dib_bytes_to_bgra(bytes: &[u8]) -> Option<CapturedImage> {
    if bytes.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let hdr = unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const BITMAPINFOHEADER) };
    let hdr_size = hdr.biSize as usize;
    if hdr_size < std::mem::size_of::<BITMAPINFOHEADER>() || hdr_size > bytes.len() {
        return None;
    }
    if hdr.biWidth <= 0 || hdr.biHeight == 0 {
        return None;
    }
    let width = hdr.biWidth as u32;
    let top_down = hdr.biHeight < 0;
    let height = hdr.biHeight.unsigned_abs();
    let bpp = hdr.biBitCount;
    if bpp != 24 && bpp != 32 {
        return None;
    }
    let extra_masks = if hdr.biCompression == BI_BITFIELDS.0 && hdr_size == 40 {
        12usize
    } else {
        0usize
    };
    let pixel_offset = hdr_size + extra_masks;
    if pixel_offset > bytes.len() {
        return None;
    }

    let stride = (((width as usize * bpp as usize) + 31) / 32) * 4;
    let needed = stride.checked_mul(height as usize)?;
    if bytes.len() - pixel_offset < needed {
        return None;
    }

    let pixels = &bytes[pixel_offset..];
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..(height as usize) {
        let src_y = if top_down { y } else { (height as usize) - 1 - y };
        let src_row = &pixels[src_y * stride..src_y * stride + width as usize * (bpp as usize / 8)];
        let dst_row = &mut bgra[y * width as usize * 4..(y + 1) * width as usize * 4];
        if bpp == 32 {
            dst_row.copy_from_slice(src_row);
        } else {
            for (x, rgb) in src_row.chunks_exact(3).enumerate() {
                dst_row[x * 4] = rgb[0];
                dst_row[x * 4 + 1] = rgb[1];
                dst_row[x * 4 + 2] = rgb[2];
                dst_row[x * 4 + 3] = 255;
            }
        }
    }

    Some(CapturedImage {
        width,
        height,
        bgra,
    })
}

/// Zero-overhead clipboard sequence monitor. Only touches `OpenClipboard` when sequence number changes.
#[derive(Debug)]
pub struct ClipboardWatcher {
    last_seq: u32,
}

impl Default for ClipboardWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardWatcher {
    pub fn new() -> Self {
        Self {
            last_seq: sequence_number(),
        }
    }

    pub fn last_sequence(&self) -> u32 {
        self.last_seq
    }

    pub fn poll(&mut self) -> Option<ClipboardEvent> {
        let seq = sequence_number();
        if seq == 0 || seq == self.last_seq {
            return None;
        }
        self.last_seq = seq;
        let content = read_any().unwrap_or(ClipboardContent::Empty);
        Some(ClipboardEvent {
            sequence_number: seq,
            content,
        })
    }
}

// Keep unused `c_void` import silence-free if needed
const _: fn(*mut c_void) = |_| {};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dib_roundtrip_preserves_dimensions_and_pixels() {
        let src = vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 1, 2, 3, 255];
        let dib = bgra_to_dib_bytes(2, 2, &src).unwrap();
        let decoded = dib_bytes_to_bgra(&dib).unwrap();
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(decoded.bgra, src);
    }

    #[test]
    fn clipboard_sequence_watcher_is_non_panicking() {
        let mut w = ClipboardWatcher::new();
        assert!(w.poll().is_none() || w.last_sequence() != 0);
    }
}
