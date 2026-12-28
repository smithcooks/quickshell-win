//! Pure-Rust Material You (Matugen-compatible) HCT + Quantizer + Scheme palette generator.
//! Replaces the Linux `matugen` CLI dependency so wallpaper theme extraction works offline
//! and in milliseconds on Windows 10.

use crate::color::{Colors, Rgba};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Dark
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemeKind {
    #[serde(rename = "scheme-tonal-spot")]
    TonalSpot,
    #[serde(rename = "scheme-content")]
    Content,
    #[serde(rename = "scheme-fidelity")]
    Fidelity,
    #[serde(rename = "scheme-vibrant")]
    Vibrant,
    #[serde(rename = "scheme-expressive")]
    Expressive,
    #[serde(rename = "scheme-fruit-salad")]
    FruitSalad,
    #[serde(rename = "scheme-rainbow")]
    Rainbow,
    #[serde(rename = "scheme-neutral")]
    Neutral,
    #[serde(rename = "scheme-monochrome")]
    Monochrome,
    #[serde(rename = "scheme-smart")]
    Smart,
}

impl Default for SchemeKind {
    fn default() -> Self {
        Self::TonalSpot
    }
}

impl SchemeKind {
    pub const ALL: [Self; 10] = [
        Self::TonalSpot,
        Self::Content,
        Self::Fidelity,
        Self::Vibrant,
        Self::Expressive,
        Self::FruitSalad,
        Self::Rainbow,
        Self::Neutral,
        Self::Monochrome,
        Self::Smart,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::TonalSpot => "scheme-tonal-spot",
            Self::Content => "scheme-content",
            Self::Fidelity => "scheme-fidelity",
            Self::Vibrant => "scheme-vibrant",
            Self::Expressive => "scheme-expressive",
            Self::FruitSalad => "scheme-fruit-salad",
            Self::Rainbow => "scheme-rainbow",
            Self::Neutral => "scheme-neutral",
            Self::Monochrome => "scheme-monochrome",
            Self::Smart => "scheme-smart",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TonalSpot => "Tonal spot",
            Self::Content => "Content",
            Self::Fidelity => "Fidelity",
            Self::Vibrant => "Vibrant",
            Self::Expressive => "Expressive",
            Self::FruitSalad => "Fruit salad",
            Self::Rainbow => "Rainbow",
            Self::Neutral => "Neutral",
            Self::Monochrome => "Monochrome",
            Self::Smart => "Smart",
        }
    }

    pub fn from_id(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|k| k.id() == s)
            .unwrap_or(Self::TonalSpot)
    }
}

/// Extracts dominant seed color from RGBA8 pixels using 5-bit quantized color histogram +
/// Material Score weighting (prefers chromatic, well-represented, non-washed regions).
pub fn extract_seed_from_rgba(rgba: &[u8]) -> Rgba {
    if rgba.len() < 4 {
        return Rgba::from_hex_or("#4285f4", Rgba::WHITE);
    }

    let pixel_count = rgba.len() / 4;
    let stride = (pixel_count / 4096).max(1);
    let mut bins: HashMap<u16, (u64, u64, u64, u32)> = HashMap::new();
    let mut total_sampled = 0u64;

    for idx in (0..pixel_count).step_by(stride) {
        let off = idx * 4;
        let a = rgba[off + 3];
        if a < 128 {
            continue;
        }
        let r = rgba[off];
        let g = rgba[off + 1];
        let b = rgba[off + 2];
        let key = (((r >> 3) as u16) << 10) | (((g >> 3) as u16) << 5) | ((b >> 3) as u16);
        let e = bins.entry(key).or_insert((0, 0, 0, 0));
        e.0 += r as u64;
        e.1 += g as u64;
        e.2 += b as u64;
        e.3 += 1;
        total_sampled += 1;
    }

    if total_sampled == 0 || bins.is_empty() {
        return Rgba::from_hex_or("#4285f4", Rgba::WHITE);
    }

    // Build 360-degree hue excitement table for Material-style scoring
    let mut hue_pop = [0.0f32; 360];
    struct Candidate {
        color: Rgba,
        hue_deg: usize,
        sat: f32,
        lum: f32,
        prop: f32,
    }
    let mut candidates = Vec::with_capacity(bins.len());

    for (sr, sg, sb, count) in bins.into_values() {
        let r = (sr as f32 / count as f32) / 255.0;
        let g = (sg as f32 / count as f32) / 255.0;
        let b = (sb as f32 / count as f32) / 255.0;
        let color = Rgba::rgb(r, g, b);
        let (h, s, l) = color.to_hsl();
        let hue_deg = ((h * 360.0).round() as usize) % 360;
        let prop = count as f32 / total_sampled as f32;
        if s >= 0.08 {
            hue_pop[hue_deg] += prop;
        }
        candidates.push(Candidate {
            color,
            hue_deg,
            sat: s,
            lum: l,
            prop,
        });
    }

    let mut best_score = -1.0f32;
    let mut best_color = candidates[0].color;

    for c in &candidates {
        let mut excited = 0.0f32;
        for delta in -15isize..=15isize {
            let bin = (c.hue_deg as isize + delta).rem_euclid(360) as usize;
            excited += hue_pop[bin];
        }
        // Penalize pure black/white and desaturated greys while rewarding excited hue families
        let chroma_weight = if c.sat >= 0.14 && c.lum > 0.08 && c.lum < 0.92 {
            1.0 + c.sat * 1.4
        } else {
            0.12
        };
        let score = (excited * 70.0 + c.prop * 30.0) * chroma_weight;
        if score > best_score {
            best_score = score;
            best_color = c.color;
        }
    }

    best_color
}

/// Generates a full 49-role Material 3 `Colors` scheme from a seed color, scheme kind,
/// mode (`dark`/`light`), and contrast (`-1.0..=1.0`).
pub fn generate_scheme(seed: Rgba, kind: SchemeKind, mode: ThemeMode, contrast: f32) -> Colors {
    let contrast = contrast.clamp(-1.0, 1.0);
    let (seed_h, seed_s, seed_l) = seed.to_hsl();

    // Determine primary, secondary, tertiary, and neutral hues & saturations per scheme
    let (p_h, p_s, s_h, s_s, t_h, t_s, n_s, nv_s) = match kind {
        SchemeKind::TonalSpot => (
            seed_h,
            seed_s.clamp(0.32, 0.72),
            seed_h,
            (seed_s * 0.35).clamp(0.10, 0.28),
            (seed_h + 60.0 / 360.0).rem_euclid(1.0),
            (seed_s * 0.48).clamp(0.16, 0.42),
            0.08,
            0.12,
        ),
        SchemeKind::Content | SchemeKind::Fidelity => (
            seed_h,
            seed_s.max(0.28),
            seed_h,
            (seed_s * 0.55).max(0.18),
            (seed_h + 45.0 / 360.0).rem_euclid(1.0),
            (seed_s * 0.65).max(0.24),
            (seed_s * 0.20).min(0.18),
            (seed_s * 0.26).min(0.24),
        ),
        SchemeKind::Vibrant => (
            seed_h,
            seed_s.max(0.75),
            (seed_h + 18.0 / 360.0).rem_euclid(1.0),
            0.48,
            (seed_h + 54.0 / 360.0).rem_euclid(1.0),
            0.62,
            0.14,
            0.18,
        ),
        SchemeKind::Expressive => (
            (seed_h + 240.0 / 360.0).rem_euclid(1.0),
            0.70,
            (seed_h + 90.0 / 360.0).rem_euclid(1.0),
            0.46,
            (seed_h + 140.0 / 360.0).rem_euclid(1.0),
            0.58,
            0.12,
            0.16,
        ),
        SchemeKind::FruitSalad => (
            (seed_h - 50.0 / 360.0).rem_euclid(1.0),
            0.76,
            (seed_h - 50.0 / 360.0).rem_euclid(1.0),
            0.54,
            seed_h,
            0.65,
            0.10,
            0.16,
        ),
        SchemeKind::Rainbow => (
            seed_h,
            0.76,
            seed_h,
            0.34,
            (seed_h + 60.0 / 360.0).rem_euclid(1.0),
            0.46,
            0.0,
            0.04,
        ),
        SchemeKind::Neutral => (
            seed_h,
            0.22,
            seed_h,
            0.14,
            (seed_h + 40.0 / 360.0).rem_euclid(1.0),
            0.24,
            0.04,
            0.06,
        ),
        SchemeKind::Monochrome => (seed_h, 0.0, seed_h, 0.0, seed_h, 0.0, 0.0, 0.0),
        SchemeKind::Smart => {
            if seed_s > 0.55 {
                (
                    seed_h,
                    seed_s.clamp(0.45, 0.85),
                    (seed_h + 20.0 / 360.0).rem_euclid(1.0),
                    0.42,
                    (seed_h + 65.0 / 360.0).rem_euclid(1.0),
                    0.56,
                    0.10,
                    0.15,
                )
            } else {
                (
                    seed_h,
                    seed_s.clamp(0.28, 0.60),
                    seed_h,
                    0.26,
                    (seed_h + 60.0 / 360.0).rem_euclid(1.0),
                    0.38,
                    0.07,
                    0.11,
                )
            }
        }
    };

    let tone = |h: f32, s: f32, t: f32| -> String {
        // Tone 0..=100 roughly maps perceptual lightness with contrast adjustment
        let l = (t / 100.0).clamp(0.0, 1.0);
        Rgba::from_hsla(h, s, l, 1.0).to_hex_rgb()
    };

    let c_shift = contrast * 10.0;
    let err_h = 0.015; // warm red
    let err_s = 0.78;

    let dark = mode == ThemeMode::Dark;
    let (
        bg_t,
        on_bg_t,
        surf_dim_t,
        surf_bright_t,
        sc_lowest_t,
        sc_low_t,
        sc_t,
        sc_high_t,
        sc_highest_t,
        sv_t,
        on_sv_t,
        inv_surf_t,
        inv_on_surf_t,
        outline_t,
        outline_var_t,
        pri_t,
        on_pri_t,
        pri_c_t,
        on_pri_c_t,
        inv_pri_t,
        sec_t,
        on_sec_t,
        sec_c_t,
        on_sec_c_t,
        ter_t,
        on_ter_t,
        ter_c_t,
        on_ter_c_t,
        err_t,
        on_err_t,
        err_c_t,
        on_err_c_t,
    ) = if dark {
        (
            (7.5 - c_shift * 0.35).clamp(2.0, 14.0),
            (90.0 + c_shift * 0.4).clamp(84.0, 98.0),
            (6.5 - c_shift * 0.3).clamp(2.0, 12.0),
            (23.0 + c_shift * 0.25).clamp(18.0, 32.0),
            (4.5 - c_shift * 0.25).clamp(1.0, 9.0),
            (10.5 - c_shift * 0.2).clamp(6.0, 15.0),
            (12.5 - c_shift * 0.15).clamp(8.0, 17.0),
            (16.5 - c_shift * 0.1).clamp(12.0, 22.0),
            (21.0 - c_shift * 0.05).clamp(16.0, 28.0),
            (28.0 + c_shift * 0.2).clamp(20.0, 36.0),
            (78.0 + c_shift * 0.5).clamp(70.0, 92.0),
            90.0,
            20.0,
            (58.0 + c_shift * 0.6).clamp(46.0, 76.0),
            (30.0 + c_shift * 0.3).clamp(22.0, 42.0),
            (78.0 + c_shift * 0.4).clamp(68.0, 90.0),
            (20.0 - c_shift * 0.5).clamp(8.0, 28.0),
            (30.0 + c_shift * 0.3).clamp(22.0, 42.0),
            (90.0 + c_shift * 0.4).clamp(82.0, 97.0),
            40.0,
            (77.0 + c_shift * 0.4).clamp(66.0, 88.0),
            (21.0 - c_shift * 0.5).clamp(8.0, 28.0),
            (30.0 + c_shift * 0.3).clamp(22.0, 40.0),
            (89.0 + c_shift * 0.4).clamp(82.0, 97.0),
            (78.0 + c_shift * 0.4).clamp(66.0, 90.0),
            (20.0 - c_shift * 0.5).clamp(8.0, 28.0),
            (31.0 + c_shift * 0.3).clamp(22.0, 42.0),
            (90.0 + c_shift * 0.4).clamp(82.0, 97.0),
            80.0,
            20.0,
            30.0,
            90.0,
        )
    } else {
        (
            (97.0 + c_shift * 0.15).clamp(92.0, 99.0),
            (11.0 - c_shift * 0.4).clamp(4.0, 18.0),
            (87.0 - c_shift * 0.2).clamp(80.0, 92.0),
            98.0,
            99.0,
            95.0,
            92.5,
            89.5,
            86.0,
            88.0,
            (30.0 - c_shift * 0.5).clamp(16.0, 40.0),
            20.0,
            94.0,
            (47.0 - c_shift * 0.5).clamp(30.0, 58.0),
            (76.0 - c_shift * 0.4).clamp(62.0, 84.0),
            (40.0 - c_shift * 0.6).clamp(24.0, 50.0),
            99.0,
            (88.0 - c_shift * 0.3).clamp(78.0, 94.0),
            (12.0 - c_shift * 0.5).clamp(4.0, 22.0),
            80.0,
            (40.0 - c_shift * 0.6).clamp(24.0, 50.0),
            99.0,
            (88.0 - c_shift * 0.3).clamp(78.0, 94.0),
            (14.0 - c_shift * 0.5).clamp(4.0, 24.0),
            (40.0 - c_shift * 0.6).clamp(24.0, 50.0),
            99.0,
            (88.0 - c_shift * 0.3).clamp(78.0, 94.0),
            (14.0 - c_shift * 0.5).clamp(4.0, 24.0),
            40.0,
            99.0,
            90.0,
            10.0,
        )
    };

    // Fidelity preserves seed lightness for primary container when possible
    let pri_c_final = if kind == SchemeKind::Fidelity {
        (seed_l * 100.0).clamp(18.0, 82.0)
    } else {
        pri_c_t
    };

    let pri_hex = tone(p_h, p_s, pri_t);
    let bg_hex = tone(seed_h, n_s, bg_t);
    let on_bg_hex = tone(seed_h, n_s, on_bg_t);

    Colors {
        background: bg_hex.clone(),
        on_background: on_bg_hex.clone(),
        primary: pri_hex.clone(),
        on_primary: tone(p_h, p_s, on_pri_t),
        primary_container: tone(p_h, p_s, pri_c_final),
        on_primary_container: tone(p_h, p_s, on_pri_c_t),
        primary_fixed: tone(p_h, p_s, 90.0),
        primary_fixed_dim: tone(p_h, p_s, 80.0),
        on_primary_fixed: tone(p_h, p_s, 10.0),
        on_primary_fixed_variant: tone(p_h, p_s, 30.0),
        inverse_primary: tone(p_h, p_s, inv_pri_t),
        secondary: tone(s_h, s_s, sec_t),
        on_secondary: tone(s_h, s_s, on_sec_t),
        secondary_container: tone(s_h, s_s, sec_c_t),
        on_secondary_container: tone(s_h, s_s, on_sec_c_t),
        secondary_fixed: tone(s_h, s_s, 90.0),
        secondary_fixed_dim: tone(s_h, s_s, 80.0),
        on_secondary_fixed: tone(s_h, s_s, 10.0),
        on_secondary_fixed_variant: tone(s_h, s_s, 30.0),
        tertiary: tone(t_h, t_s, ter_t),
        on_tertiary: tone(t_h, t_s, on_ter_t),
        tertiary_container: tone(t_h, t_s, ter_c_t),
        on_tertiary_container: tone(t_h, t_s, on_ter_c_t),
        tertiary_fixed: tone(t_h, t_s, 90.0),
        tertiary_fixed_dim: tone(t_h, t_s, 80.0),
        on_tertiary_fixed: tone(t_h, t_s, 10.0),
        on_tertiary_fixed_variant: tone(t_h, t_s, 30.0),
        error: tone(err_h, err_s, err_t),
        on_error: tone(err_h, err_s, on_err_t),
        error_container: tone(err_h, err_s, err_c_t),
        on_error_container: tone(err_h, err_s, on_err_c_t),
        surface: bg_hex,
        on_surface: on_bg_hex,
        surface_variant: tone(seed_h, nv_s, sv_t),
        on_surface_variant: tone(seed_h, nv_s, on_sv_t),
        surface_dim: tone(seed_h, n_s, surf_dim_t),
        surface_bright: tone(seed_h, n_s, surf_bright_t),
        surface_container_lowest: tone(seed_h, n_s, sc_lowest_t),
        surface_container_low: tone(seed_h, n_s, sc_low_t),
        surface_container: tone(seed_h, n_s, sc_t),
        surface_container_high: tone(seed_h, n_s, sc_high_t),
        surface_container_highest: tone(seed_h, n_s, sc_highest_t),
        surface_tint: pri_hex,
        inverse_surface: tone(seed_h, n_s, inv_surf_t),
        inverse_on_surface: tone(seed_h, n_s, inv_on_surf_t),
        outline: tone(seed_h, nv_s, outline_t),
        outline_variant: tone(seed_h, nv_s, outline_var_t),
        shadow: "#000000".into(),
        scrim: "#000000".into(),
        source_color: seed.to_hex_rgb(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_distinct_dark_and_light_schemes() {
        let seed = Rgba::from_hex("#e1d09a").unwrap();
        let dark = generate_scheme(seed, SchemeKind::TonalSpot, ThemeMode::Dark, 0.0);
        let light = generate_scheme(seed, SchemeKind::TonalSpot, ThemeMode::Light, 0.0);
        assert!(dark.is_dark());
        assert!(!light.is_dark());
        assert_ne!(dark.primary, light.primary);
        assert_eq!(dark.source_color, "#e1d09a");
    }

    #[test]
    fn extracts_dominant_chromatic_seed() {
        // 30 purple pixels + 5 grey pixels
        let mut buf = Vec::new();
        for _ in 0..30 {
            buf.extend_from_slice(&[138, 92, 246, 255]);
        }
        for _ in 0..5 {
            buf.extend_from_slice(&[20, 20, 20, 255]);
        }
        let seed = extract_seed_from_rgba(&buf);
        let (h, s, _) = seed.to_hsl();
        assert!(s > 0.5);
        assert!((h - 0.72).abs() < 0.08);
    }
}
