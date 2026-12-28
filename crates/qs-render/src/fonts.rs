//! Font loading (`AddFontResourceExW` + DirectWrite private font collection) and
//! `IDWriteTextFormat` caching with crisp Windows 10 fallbacks.

use crate::Result;
use qs_core::paths::AppPaths;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BLACK, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_EXTRA_BOLD, DWRITE_FONT_WEIGHT_EXTRA_LIGHT, DWRITE_FONT_WEIGHT_LIGHT,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_FONT_WEIGHT_THIN, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_JUSTIFIED, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
    IDWriteFactory, IDWriteFactory2, IDWriteFactory3, IDWriteFactory5, IDWriteFontCollection,
    IDWriteFontFallback, IDWriteTextFormat, IDWriteTextFormat1, IDWriteTextLayout,
};
use windows::Win32::Graphics::Gdi::{AddFontResourceExW, FR_PRIVATE, RemoveFontResourceExW};
use windows_core::{BOOL, HSTRING, Interface, PCWSTR, w};

/// Font weight matching CSS/DirectWrite weights (`100..=900`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    #[default]
    Regular,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
    Black,
}

impl FontWeight {
    pub fn to_dwrite(self) -> DWRITE_FONT_WEIGHT {
        match self {
            Self::Thin => DWRITE_FONT_WEIGHT_THIN,
            Self::ExtraLight => DWRITE_FONT_WEIGHT_EXTRA_LIGHT,
            Self::Light => DWRITE_FONT_WEIGHT_LIGHT,
            Self::Regular => DWRITE_FONT_WEIGHT_NORMAL,
            Self::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
            Self::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            Self::Bold => DWRITE_FONT_WEIGHT_BOLD,
            Self::ExtraBold => DWRITE_FONT_WEIGHT_EXTRA_BOLD,
            Self::Black => DWRITE_FONT_WEIGHT_BLACK,
        }
    }

    pub fn from_numeric(weight: u16) -> Self {
        match weight {
            0..=150 => Self::Thin,
            151..=250 => Self::ExtraLight,
            251..=350 => Self::Light,
            351..=450 => Self::Regular,
            451..=550 => Self::Medium,
            551..=650 => Self::SemiBold,
            651..=750 => Self::Bold,
            751..=850 => Self::ExtraBold,
            _ => Self::Black,
        }
    }
}

/// Horizontal + vertical text alignment inside a layout box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAlign {
    #[default]
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
    Justified,
}

/// Word wrapping mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextWrap {
    #[default]
    Wrap,
    NoWrap,
}

/// Measured text layout dimensions.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub width_including_trailing_whitespace: f32,
    pub height: f32,
    pub line_count: u32,
}

/// Cache key `(family, size, weight, italic)` for [`IDWriteTextFormat`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontKey {
    pub family: String,
    pub size_bits: u32,
    pub weight: FontWeight,
    pub italic: bool,
}

impl FontKey {
    pub fn new(family: impl Into<String>, size: f32, weight: FontWeight, italic: bool) -> Self {
        Self {
            family: family.into(),
            size_bits: size.max(1.0).to_bits(),
            weight,
            italic,
        }
    }
}

/// Private font loader + cached `IDWriteTextFormat` registry with Windows 10 fallbacks.
pub struct FontRegistry {
    factory: IDWriteFactory,
    system_collection: IDWriteFontCollection,
    custom_collection: Option<IDWriteFontCollection>,
    system_fallback: Option<IDWriteFontFallback>,
    loaded_files: Vec<PathBuf>,
    gdi_registered_paths: Vec<HSTRING>,
    format_cache: HashMap<FontKey, IDWriteTextFormat>,
    material_symbols_installed: bool,
}

impl FontRegistry {
    /// Creates a `FontRegistry` and loads private `.ttf`/`.otf`/`.ttc` fonts from
    /// `%LOCALAPPDATA%\quickshell-win\fonts`.
    pub fn new(factory: &IDWriteFactory) -> Result<Self> {
        let fonts_dir = AppPaths::resolve().fonts_dir;
        Self::new_with_dir(factory, Some(&fonts_dir))
    }

    /// Creates a `FontRegistry` scanning an explicit directory (useful for tests or custom bundles).
    pub fn new_with_dir(factory: &IDWriteFactory, fonts_dir: Option<&Path>) -> Result<Self> {
        let mut sys_col: Option<IDWriteFontCollection> = None;
        unsafe { factory.GetSystemFontCollection(&mut sys_col, false)? };
        let system_collection = sys_col.expect("GetSystemFontCollection succeeded");

        let system_fallback = factory
            .cast::<IDWriteFactory2>()
            .ok()
            .and_then(|f2| unsafe { f2.GetSystemFontFallback().ok() });

        let mut loaded_files = Vec::new();
        let mut gdi_registered_paths = Vec::new();

        if let Some(dir) = fonts_dir {
            if dir.is_dir() {
                if let Ok(entries) = std::fs::read_dir(dir) {
                    let mut paths: Vec<PathBuf> = entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && is_font_file(p))
                        .collect();
                    paths.sort();

                    for path in paths {
                        let wide = HSTRING::from(path.as_os_str());
                        let added = unsafe { AddFontResourceExW(&wide, FR_PRIVATE, None) };
                        if added > 0 {
                            gdi_registered_paths.push(wide);
                        }
                        loaded_files.push(path);
                    }
                }
            }
        }

        let custom_collection = build_custom_dwrite_collection(factory, &loaded_files);
        let material_symbols_installed = family_exists_in(&custom_collection, &system_collection, "Material Symbols Rounded");

        Ok(Self {
            factory: factory.clone(),
            system_collection,
            custom_collection,
            system_fallback,
            loaded_files,
            gdi_registered_paths,
            format_cache: HashMap::new(),
            material_symbols_installed,
        })
    }

    pub fn loaded_font_count(&self) -> usize {
        self.loaded_files.len()
    }

    pub fn loaded_files(&self) -> &[PathBuf] {
        &self.loaded_files
    }

    pub fn material_symbols_available(&self) -> bool {
        self.material_symbols_installed
    }

    pub fn has_family(&self, family: &str) -> bool {
        family_exists_in(&self.custom_collection, &self.system_collection, family)
    }

    /// Returns the preferred icon font family (`Material Symbols Rounded` if installed, else `Segoe MDL2 Assets`).
    pub fn preferred_icon_family(&self) -> &'static str {
        if self.material_symbols_installed {
            "Material Symbols Rounded"
        } else {
            "Segoe MDL2 Assets"
        }
    }

    /// Returns a cached [`IDWriteTextFormat`] for `(family, size, weight, italic)` with automatic fallback.
    pub fn get_format(
        &mut self,
        family: &str,
        size: f32,
        weight: FontWeight,
        italic: bool,
    ) -> Result<IDWriteTextFormat> {
        let clamped_size = size.max(1.0);
        let key = FontKey::new(family, clamped_size, weight, italic);
        if let Some(cached) = self.format_cache.get(&key) {
            return Ok(cached.clone());
        }

        let (resolved_family, collection) = self.resolve_family(family);
        let wide_family = HSTRING::from(resolved_family);
        let style = if italic {
            DWRITE_FONT_STYLE_ITALIC
        } else {
            DWRITE_FONT_STYLE_NORMAL
        };

        let format = unsafe {
            self.factory.CreateTextFormat(
                &wide_family,
                collection.as_ref(),
                weight.to_dwrite(),
                style,
                DWRITE_FONT_STRETCH_NORMAL,
                clamped_size,
                w!("en-US"),
            )?
        };

        if let Some(ref fb) = self.system_fallback {
            if let Ok(fmt1) = format.cast::<IDWriteTextFormat1>() {
                let _ = unsafe { fmt1.SetFontFallback(fb) };
            }
        }

        self.format_cache.insert(key, format.clone());
        Ok(format)
    }

    /// Builds an [`IDWriteTextLayout`] ready for rendering or measurement.
    #[allow(clippy::too_many_arguments)]
    pub fn create_text_layout(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        weight: FontWeight,
        italic: bool,
        max_width: f32,
        max_height: f32,
        align: TextAlign,
        wrap: TextWrap,
    ) -> Result<IDWriteTextLayout> {
        let format = self.get_format(family, size, weight, italic)?;
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe {
            self.factory.CreateTextLayout(
                &utf16,
                &format,
                max_width.max(1.0),
                max_height.max(1.0),
            )?
        };

        let (h_align, v_align) = match align {
            TextAlign::TopLeft => (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR),
            TextAlign::TopCenter => (DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR),
            TextAlign::TopRight => (DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR),
            TextAlign::CenterLeft => (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER),
            TextAlign::Center => (DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER),
            TextAlign::CenterRight => (DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER),
            TextAlign::BottomLeft => (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_FAR),
            TextAlign::BottomCenter => (DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR),
            TextAlign::BottomRight => (DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_FAR),
            TextAlign::Justified => (DWRITE_TEXT_ALIGNMENT_JUSTIFIED, DWRITE_PARAGRAPH_ALIGNMENT_NEAR),
        };
        let wrapping = match wrap {
            TextWrap::Wrap => DWRITE_WORD_WRAPPING_WRAP,
            TextWrap::NoWrap => DWRITE_WORD_WRAPPING_NO_WRAP,
        };

        unsafe {
            layout.SetTextAlignment(h_align)?;
            layout.SetParagraphAlignment(v_align)?;
            layout.SetWordWrapping(wrapping)?;
        }
        Ok(layout)
    }

    /// Measures text bounding metrics using DirectWrite.
    #[allow(clippy::too_many_arguments)]
    pub fn measure_text(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        weight: FontWeight,
        italic: bool,
        max_width: f32,
        max_height: f32,
        wrap: TextWrap,
    ) -> Result<TextMetrics> {
        let layout = self.create_text_layout(
            text,
            family,
            size,
            weight,
            italic,
            max_width,
            max_height,
            TextAlign::TopLeft,
            wrap,
        )?;
        let mut raw = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut raw)? };
        Ok(TextMetrics {
            width: raw.width,
            width_including_trailing_whitespace: raw.widthIncludingTrailingWhitespace,
            height: raw.height,
            line_count: raw.lineCount,
        })
    }

    pub fn cached_format_count(&self) -> usize {
        self.format_cache.len()
    }

    pub fn clear_cache(&mut self) {
        self.format_cache.clear();
    }

    fn resolve_family<'a>(&'a self, requested: &'a str) -> (&'a str, Option<IDWriteFontCollection>) {
        if let Some(ref custom) = self.custom_collection {
            if check_collection(custom, requested) {
                return (requested, Some(custom.clone()));
            }
        }
        if check_collection(&self.system_collection, requested) {
            return (requested, None);
        }

        let lower = requested.to_ascii_lowercase();
        let candidates: &[&str] = if lower.contains("symbol") || lower.contains("material") || lower.contains("icon") {
            &[
                "Material Symbols Rounded",
                "Segoe MDL2 Assets",
                "Segoe UI Symbol",
                "Segoe UI",
            ]
        } else if lower.contains("mono")
            || lower.contains("consolas")
            || lower.contains("courier")
            || lower.contains("cascadia")
            || lower.contains("code")
        {
            &[
                "JetBrains Mono",
                "B612 Mono",
                "Consolas",
                "Cascadia Mono",
                "Courier New",
                "Segoe UI",
            ]
        } else if lower.contains("emoji") {
            &["Segoe UI Emoji", "Segoe UI"]
        } else {
            &[
                "Segoe UI",
                "Consolas",
                "Segoe UI Emoji",
                "Segoe MDL2 Assets",
            ]
        };

        for &cand in candidates {
            if let Some(ref custom) = self.custom_collection {
                if check_collection(custom, cand) {
                    return (cand, Some(custom.clone()));
                }
            }
            if check_collection(&self.system_collection, cand) {
                return (cand, None);
            }
        }

        ("Segoe UI", None)
    }
}

impl Drop for FontRegistry {
    fn drop(&mut self) {
        for wide in &self.gdi_registered_paths {
            unsafe {
                let _ = RemoveFontResourceExW(PCWSTR(wide.as_ptr()), FR_PRIVATE.0, None);
            }
        }
    }
}

fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
}

fn check_collection(collection: &IDWriteFontCollection, family: &str) -> bool {
    if family.trim().is_empty() {
        return false;
    }
    let wide = HSTRING::from(family);
    let mut index = 0u32;
    let mut exists = BOOL(0);
    unsafe {
        if collection
            .FindFamilyName(&wide, &mut index, &mut exists)
            .is_err()
        {
            return false;
        }
    }
    exists.as_bool()
}

fn family_exists_in(
    custom: &Option<IDWriteFontCollection>,
    system: &IDWriteFontCollection,
    family: &str,
) -> bool {
    custom
        .as_ref()
        .is_some_and(|c| check_collection(c, family))
        || check_collection(system, family)
}

fn build_custom_dwrite_collection(
    factory: &IDWriteFactory,
    files: &[PathBuf],
) -> Option<IDWriteFontCollection> {
    if files.is_empty() {
        return None;
    }
    let f5 = factory.cast::<IDWriteFactory5>().ok()?;
    let f3 = factory.cast::<IDWriteFactory3>().ok()?;
    let builder = unsafe { f5.CreateFontSetBuilder().ok()? };
    let mut added = 0usize;

    for path in files {
        let wide = HSTRING::from(path.as_os_str());
        if let Ok(font_file) = unsafe { factory.CreateFontFileReference(&wide, None) } {
            if unsafe { builder.AddFontFile(&font_file) }.is_ok() {
                added += 1;
            }
        }
    }
    if added == 0 {
        return None;
    }
    let font_set = unsafe { builder.CreateFontSet().ok()? };
    let col1 = unsafe { f3.CreateFontCollectionFromFontSet(&font_set).ok()? };
    Some(col1.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::GpuContext;

    #[test]
    fn font_registry_caches_and_resolves_fallbacks() {
        let gpu = GpuContext::new().expect("GpuContext");
        let mut fonts = FontRegistry::new(gpu.dwrite_factory()).expect("FontRegistry");

        assert!(fonts.has_family("Segoe UI"));
        assert!(fonts.has_family("Consolas"));
        assert!(fonts.has_family("Segoe UI Emoji"));
        assert!(fonts.has_family("Segoe MDL2 Assets"));

        let f1 = fonts
            .get_format("NonExistentFancyFontXYZ", 14.0, FontWeight::SemiBold, false)
            .expect("fallback format");
        let f2 = fonts
            .get_format("NonExistentFancyFontXYZ", 14.0, FontWeight::SemiBold, false)
            .expect("cached format");
        assert_eq!(f1.as_raw(), f2.as_raw());
        assert_eq!(fonts.cached_format_count(), 1);

        let _mono = fonts
            .get_format("JetBrains Mono", 12.0, FontWeight::Regular, true)
            .expect("mono fallback/custom format");
        let metrics = fonts
            .measure_text(
                "Hello DirectWrite",
                "Segoe UI",
                16.0,
                FontWeight::Regular,
                false,
                400.0,
                100.0,
                TextWrap::NoWrap,
            )
            .expect("measure_text");
        assert!(metrics.width > 20.0);
        assert!(metrics.height > 10.0);
        assert_eq!(metrics.line_count, 1);
    }
}
