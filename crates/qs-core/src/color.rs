use serde::{Deserialize, Serialize};

/// RGBA color stored as linear/sRGB `0.0..=1.0` channels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);

    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub fn from_rgb_u8(r: u8, g: u8, b: u8) -> Self {
        Self::rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
    }

    pub fn from_rgba_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::new(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }

    /// Parses `#rgb`, `#rrggbb`, or `#aarrggbb` / `#rrggbbaa` (supports optional `#`).
    pub fn from_hex(hex: &str) -> Option<Self> {
        let s = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        match s.len() {
            3 => {
                let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
                Some(Self::from_rgb_u8(r, g, b))
            }
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(Self::from_rgb_u8(r, g, b))
            }
            8 => {
                // QML `#aarrggbb` convention
                let a = u8::from_str_radix(&s[0..2], 16).ok()?;
                let r = u8::from_str_radix(&s[2..4], 16).ok()?;
                let g = u8::from_str_radix(&s[4..6], 16).ok()?;
                let b = u8::from_str_radix(&s[6..8], 16).ok()?;
                Some(Self::from_rgba_u8(r, g, b, a))
            }
            _ => None,
        }
    }

    pub fn from_hex_or(hex: &str, fallback: Self) -> Self {
        Self::from_hex(hex).unwrap_or(fallback)
    }

    pub fn to_hex_rgb(self) -> String {
        let r = (self.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (self.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (self.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    pub fn to_hex_argb(self) -> String {
        let a = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
        let r = (self.r.clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (self.g.clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (self.b.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{a:02x}{r:02x}{g:02x}{b:02x}")
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }

    pub fn with_alpha(self, alpha: f32) -> Self {
        Self {
            a: (self.a * alpha).clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn set_alpha(self, alpha: f32) -> Self {
        Self {
            a: alpha.clamp(0.0, 1.0),
            ..self
        }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    /// Qt-style `Qt.tint(base, tint)`: blends `tint` over `base` weighted by `tint.a`.
    pub fn tint(self, tint: Self) -> Self {
        let ta = tint.a.clamp(0.0, 1.0);
        Self {
            r: self.r * (1.0 - ta) + tint.r * ta,
            g: self.g * (1.0 - ta) + tint.g * ta,
            b: self.b * (1.0 - ta) + tint.b * ta,
            a: self.a,
        }
    }

    /// Returns `(h, s, l)` each in `0.0..=1.0`.
    pub fn to_hsl(self) -> (f32, f32, f32) {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let l = (max + min) * 0.5;
        let d = max - min;
        if d < 1e-6 {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - self.r).abs() < 1e-6 {
            (self.g - self.b) / d + if self.g < self.b { 6.0 } else { 0.0 }
        } else if (max - self.g).abs() < 1e-6 {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        h /= 6.0;
        (h.rem_euclid(1.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
    }

    pub fn from_hsla(h: f32, s: f32, l: f32, a: f32) -> Self {
        let h = h.rem_euclid(1.0);
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        if s < 1e-6 {
            return Self::new(l, l, l, a.clamp(0.0, 1.0));
        }
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let hue2rgb = |mut t: f32| -> f32 {
            t = t.rem_euclid(1.0);
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        Self::new(
            hue2rgb(h + 1.0 / 3.0),
            hue2rgb(h),
            hue2rgb(h - 1.0 / 3.0),
            a.clamp(0.0, 1.0),
        )
    }

    pub fn lighter(self, factor: f32) -> Self {
        let (h, s, l) = self.to_hsl();
        let new_l = if factor >= 1.0 {
            (l * factor).min(1.0)
        } else {
            l
        };
        Self::from_hsla(h, s, new_l, self.a)
    }

    pub fn darker(self, factor: f32) -> Self {
        let (h, s, l) = self.to_hsl();
        let div = if factor <= 0.0 { 1.0 } else { factor };
        Self::from_hsla(h, s, (l / div).clamp(0.0, 1.0), self.a)
    }

    pub fn relative_luminance(self) -> f32 {
        let lin = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    pub fn wcag_contrast(self, other: Self) -> f32 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }
}

/// Complete 49 Material 3 color roles from `colors/Colors.qml` & `matugen/quickshell.json.hbs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub background: String,
    pub on_background: String,
    pub primary: String,
    pub on_primary: String,
    pub primary_container: String,
    pub on_primary_container: String,
    pub primary_fixed: String,
    pub primary_fixed_dim: String,
    pub on_primary_fixed: String,
    pub on_primary_fixed_variant: String,
    pub inverse_primary: String,
    pub secondary: String,
    pub on_secondary: String,
    pub secondary_container: String,
    pub on_secondary_container: String,
    pub secondary_fixed: String,
    pub secondary_fixed_dim: String,
    pub on_secondary_fixed: String,
    pub on_secondary_fixed_variant: String,
    pub tertiary: String,
    pub on_tertiary: String,
    pub tertiary_container: String,
    pub on_tertiary_container: String,
    pub tertiary_fixed: String,
    pub tertiary_fixed_dim: String,
    pub on_tertiary_fixed: String,
    pub on_tertiary_fixed_variant: String,
    pub error: String,
    pub on_error: String,
    pub error_container: String,
    pub on_error_container: String,
    pub surface: String,
    pub on_surface: String,
    pub surface_variant: String,
    pub on_surface_variant: String,
    pub surface_dim: String,
    pub surface_bright: String,
    pub surface_container_lowest: String,
    pub surface_container_low: String,
    pub surface_container: String,
    pub surface_container_high: String,
    pub surface_container_highest: String,
    pub surface_tint: String,
    pub inverse_surface: String,
    pub inverse_on_surface: String,
    pub outline: String,
    pub outline_variant: String,
    pub shadow: String,
    pub scrim: String,
    pub source_color: String,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            background: "#141218".into(),
            on_background: "#e6e0e9".into(),
            primary: "#d0bcfe".into(),
            on_primary: "#36265d".into(),
            primary_container: "#4d3d75".into(),
            on_primary_container: "#e9ddff".into(),
            primary_fixed: "#e9ddff".into(),
            primary_fixed_dim: "#d0bcfe".into(),
            on_primary_fixed: "#210f47".into(),
            on_primary_fixed_variant: "#4d3d75".into(),
            inverse_primary: "#65558f".into(),
            secondary: "#ccc2db".into(),
            on_secondary: "#332d41".into(),
            secondary_container: "#4a4458".into(),
            on_secondary_container: "#e8def8".into(),
            secondary_fixed: "#e8def8".into(),
            secondary_fixed_dim: "#ccc2db".into(),
            on_secondary_fixed: "#1e192b".into(),
            on_secondary_fixed_variant: "#4a4458".into(),
            tertiary: "#efb8c7".into(),
            on_tertiary: "#4a2532".into(),
            tertiary_container: "#633b48".into(),
            on_tertiary_container: "#ffd9e2".into(),
            tertiary_fixed: "#ffd9e2".into(),
            tertiary_fixed_dim: "#efb8c7".into(),
            on_tertiary_fixed: "#31101d".into(),
            on_tertiary_fixed_variant: "#633b48".into(),
            error: "#ffb4ab".into(),
            on_error: "#690005".into(),
            error_container: "#93000a".into(),
            on_error_container: "#ffdad6".into(),
            surface: "#141218".into(),
            on_surface: "#e6e0e9".into(),
            surface_variant: "#49454e".into(),
            on_surface_variant: "#cac4cf".into(),
            surface_dim: "#141218".into(),
            surface_bright: "#3b383e".into(),
            surface_container_lowest: "#0f0d13".into(),
            surface_container_low: "#1d1b20".into(),
            surface_container: "#211f24".into(),
            surface_container_high: "#2b292f".into(),
            surface_container_highest: "#36343a".into(),
            surface_tint: "#d0bcfe".into(),
            inverse_surface: "#e6e0e9".into(),
            inverse_on_surface: "#322f35".into(),
            outline: "#948f99".into(),
            outline_variant: "#49454e".into(),
            shadow: "#000000".into(),
            scrim: "#000000".into(),
            source_color: "#8a5cf6".into(),
        }
    }
}

impl Colors {
    pub fn role(&self, name: &str) -> Rgba {
        let hex = match name {
            "background" | "bg" => &self.background,
            "on_background" => &self.on_background,
            "primary" | "accent" => &self.primary,
            "on_primary" | "onAccent" => &self.on_primary,
            "primary_container" => &self.primary_container,
            "on_primary_container" => &self.on_primary_container,
            "primary_fixed" => &self.primary_fixed,
            "primary_fixed_dim" => &self.primary_fixed_dim,
            "on_primary_fixed" => &self.on_primary_fixed,
            "on_primary_fixed_variant" => &self.on_primary_fixed_variant,
            "inverse_primary" => &self.inverse_primary,
            "secondary" => &self.secondary,
            "on_secondary" => &self.on_secondary,
            "secondary_container" => &self.secondary_container,
            "on_secondary_container" => &self.on_secondary_container,
            "secondary_fixed" => &self.secondary_fixed,
            "secondary_fixed_dim" => &self.secondary_fixed_dim,
            "on_secondary_fixed" => &self.on_secondary_fixed,
            "on_secondary_fixed_variant" => &self.on_secondary_fixed_variant,
            "tertiary" => &self.tertiary,
            "on_tertiary" => &self.on_tertiary,
            "tertiary_container" => &self.tertiary_container,
            "on_tertiary_container" => &self.on_tertiary_container,
            "tertiary_fixed" => &self.tertiary_fixed,
            "tertiary_fixed_dim" => &self.tertiary_fixed_dim,
            "on_tertiary_fixed" => &self.on_tertiary_fixed,
            "on_tertiary_fixed_variant" => &self.on_tertiary_fixed_variant,
            "error" => &self.error,
            "on_error" => &self.on_error,
            "error_container" => &self.error_container,
            "on_error_container" => &self.on_error_container,
            "surface" => &self.surface,
            "on_surface" | "text" => &self.on_surface,
            "surface_variant" => &self.surface_variant,
            "on_surface_variant" => &self.on_surface_variant,
            "surface_dim" => &self.surface_dim,
            "surface_bright" => &self.surface_bright,
            "surface_container_lowest" => &self.surface_container_lowest,
            "surface_container_low" => &self.surface_container_low,
            "surface_container" => &self.surface_container,
            "surface_container_high" | "surfaceHigh" => &self.surface_container_high,
            "surface_container_highest" => &self.surface_container_highest,
            "surface_tint" => &self.surface_tint,
            "inverse_surface" => &self.inverse_surface,
            "inverse_on_surface" => &self.inverse_on_surface,
            "outline" => &self.outline,
            "outline_variant" => &self.outline_variant,
            "shadow" => &self.shadow,
            "scrim" => &self.scrim,
            "source_color" => &self.source_color,
            _ => &self.primary,
        };
        Rgba::from_hex_or(hex, Rgba::WHITE)
    }

    pub fn is_dark(&self) -> bool {
        let (_, _, l) = self.role("background").to_hsl();
        l < 0.5
    }

    pub fn accent(&self) -> Rgba {
        self.role("primary")
    }

    pub fn on_accent(&self) -> Rgba {
        self.role("on_primary")
    }

    pub fn surface_high(&self) -> Rgba {
        self.role("surface_container_high")
    }

    pub fn text(&self) -> Rgba {
        self.role("on_surface")
    }

    pub fn bg(&self) -> Rgba {
        self.role("background")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip_and_contrast() {
        let c = Rgba::from_hex("#d0bcfe").unwrap();
        assert_eq!(c.to_hex_rgb(), "#d0bcfe");
        let (h, s, l) = c.to_hsl();
        let back = Rgba::from_hsla(h, s, l, 1.0);
        assert_eq!(back.to_hex_rgb(), "#d0bcfe");
        assert!(Rgba::WHITE.wcag_contrast(Rgba::BLACK) > 20.9);
    }
}
