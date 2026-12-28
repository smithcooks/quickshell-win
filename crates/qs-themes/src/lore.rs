//! Theme lore, astronomy, Hindu panchang, Chaldean planetary hours, heraldry, and calendars.
//!
//! Ported from:
//! - `quickshell/services/Heraldry.qml`
//! - `quickshell/modules/desktoptheme/Clocks.qml`
//! - `quickshell/modules/lock/themes/observatory/Sky.qml`
//! - `quickshell/modules/lock/themes/devaloka/Deva.qml`
//! - `quickshell/modules/lock/themes/grimoire/Hex.qml`
//! - `quickshell/modules/lock/themes/{xianxia/Xian,cyberpunk/Neon,wabisabi/Wabi,artdeco/Deco,gothic/Gothic,newspaper/Press,wasteland/Waste,abyss/Deep,siege/War,sekiro/Shinobi}.qml`
//! (GPL-3.0-or-later).

use qs_core::color::Rgba;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::time::{SystemTime, UNIX_EPOCH};

// ── Time & Windows Timezone Helpers ──────────────────────────────────────────

const MS_PER_DAY: i64 = 86_400_000;

/// Civil date-time broken down in a local offset (`utc_offset_mins` east of UTC),
/// carrying UTC `unix_ms` matching JS `Date.getTime()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateTime {
    pub unix_ms: i64,
    /// Minutes east of UTC (e.g. `+330` for UTC+05:30, `-300` for UTC-05:00).
    pub utc_offset_mins: i32,
    pub year: i32,
    /// 1..=12
    pub month: u32,
    /// 1..=31
    pub day: u32,
    /// 0..=23
    pub hour: u32,
    /// 0..=59
    pub minute: u32,
    /// 0..=59
    pub second: u32,
    /// 0..=999
    pub millisecond: u32,
    /// 0 = Sunday .. 6 = Saturday (matching JS `Date.getDay()`).
    pub weekday: u32,
}

/// Howard Hinnant's `days_from_civil`: days since `1970-01-01`.
const fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant's `civil_from_days`: returns `(year, month 1..=12, day 1..=31)`.
const fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

impl DateTime {
    pub fn from_unix_ms(unix_ms: i64, utc_offset_mins: i32) -> Self {
        let local_ms = unix_ms + (utc_offset_mins as i64) * 60_000;
        let days = local_ms.div_euclid(MS_PER_DAY);
        let day_ms = local_ms.rem_euclid(MS_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        let total_secs = day_ms / 1000;
        let millisecond = (day_ms % 1000) as u32;
        let hour = (total_secs / 3600) as u32;
        let minute = ((total_secs / 60) % 60) as u32;
        let second = (total_secs % 60) as u32;
        // 1970-01-01 was Thursday (4)
        let weekday = (days + 4).rem_euclid(7) as u32;
        Self {
            unix_ms,
            utc_offset_mins,
            year,
            month,
            day,
            hour,
            minute,
            second,
            millisecond,
            weekday,
        }
    }

    pub fn from_local(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
        utc_offset_mins: i32,
    ) -> Self {
        let days = days_from_civil(year, month, day);
        let local_ms = days * MS_PER_DAY
            + (hour as i64) * 3_600_000
            + (minute as i64) * 60_000
            + (second as i64) * 1_000;
        let unix_ms = local_ms - (utc_offset_mins as i64) * 60_000;
        Self::from_unix_ms(unix_ms, utc_offset_mins)
    }

    pub fn from_utc(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Self {
        Self::from_local(year, month, day, hour, minute, second, 0)
    }

    pub fn now_local() -> Self {
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Self::from_unix_ms(unix_ms, local_utc_offset_mins())
    }

    pub fn now_utc() -> Self {
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Self::from_unix_ms(unix_ms, 0)
    }

    pub fn with_offset(self, utc_offset_mins: i32) -> Self {
        Self::from_unix_ms(self.unix_ms, utc_offset_mins)
    }

    pub fn add_days(self, delta_days: i32) -> Self {
        Self::from_local(
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            self.utc_offset_mins,
        )
        .shift_ms((delta_days as i64) * MS_PER_DAY)
    }

    pub fn shift_ms(self, delta_ms: i64) -> Self {
        Self::from_unix_ms(self.unix_ms + delta_ms, self.utc_offset_mins)
    }

    pub fn start_of_day(self) -> Self {
        Self::from_local(self.year, self.month, self.day, 0, 0, 0, self.utc_offset_mins)
    }

    /// Day serial (`days_from_civil`) in local calendar for exact date comparisons.
    pub const fn civil_days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// Equivalent to JS `Date.getTimezoneOffset()` (minutes west of UTC).
    pub const fn js_timezone_offset(self) -> i32 {
        -self.utc_offset_mins
    }

    pub fn weekday_name(self) -> &'static str {
        WEEKDAY_NAMES[self.weekday as usize % 7]
    }

    pub fn weekday_short(self) -> &'static str {
        WEEKDAY_SHORT[self.weekday as usize % 7]
    }

    pub fn month_name(self) -> &'static str {
        MONTH_NAMES[(self.month.saturating_sub(1) as usize) % 12]
    }

    pub fn month_short(self) -> &'static str {
        MONTH_SHORT[(self.month.saturating_sub(1) as usize) % 12]
    }
}

const WEEKDAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[cfg(windows)]
mod win_tz {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SystemTimeWin {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DynamicTimeZoneInfo {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTimeWin,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTimeWin,
        daylight_bias: i32,
        time_zone_key_name: [u16; 128],
        dynamic_daylight_time_disabled: u8,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDynamicTimeZoneInformation(lp_time_zone_information: *mut DynamicTimeZoneInfo) -> u32;
    }

    pub fn query() -> (i32, Option<String>) {
        // SAFETY: `info` is zero-initialized POD and `GetDynamicTimeZoneInformation` writes to it.
        unsafe {
            let mut info: DynamicTimeZoneInfo = std::mem::zeroed();
            let id = GetDynamicTimeZoneInformation(&mut info);
            if id == 0xFFFF_FFFF {
                return (0, None);
            }
            let extra_bias = match id {
                1 => info.standard_bias,
                2 => info.daylight_bias,
                _ => 0,
            };
            let utc_offset_mins = -(info.bias + extra_bias);
            let len = info
                .time_zone_key_name
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.time_zone_key_name.len());
            let key = String::from_utf16_lossy(&info.time_zone_key_name[..len]);
            let key_opt = if !key.is_empty() {
                Some(key)
            } else {
                let std_len = info
                    .standard_name
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.standard_name.len());
                let std_key = String::from_utf16_lossy(&info.standard_name[..std_len]);
                if std_key.is_empty() { None } else { Some(std_key) }
            };
            (utc_offset_mins, key_opt)
        }
    }
}

/// Current local UTC offset in minutes east of UTC (positive = east, e.g. +330 for IST).
pub fn local_utc_offset_mins() -> i32 {
    #[cfg(windows)]
    {
        win_tz::query().0
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Current Windows timezone key name (or `TZ` environment variable if set).
pub fn local_timezone_name() -> Option<String> {
    if let Ok(tz) = std::env::var("TZ") {
        let trimmed = tz.trim().trim_start_matches(':');
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    #[cfg(windows)]
    {
        win_tz::query().1
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Current user name (`%USERNAME%` on Windows, then `$USER`, then `fallback`).
pub fn current_username(fallback: &str) -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// Current host name (`%COMPUTERNAME%` on Windows, then `HOSTNAME`, stripped of domain).
pub fn current_hostname(fallback: &str) -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().split('.').next().unwrap_or("").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn format_us_int(n: i64) -> String {
    let neg = n < 0;
    let s = n.abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 1);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

// ── Clocks (`modules/desktoptheme/Clocks.qml`) ───────────────────────────────

pub struct Clocks;

impl Clocks {
    pub fn day_of_year(d: DateTime) -> u32 {
        let start = days_from_civil(d.year, 1, 1);
        (d.civil_days() - start) as u32 + 1
    }

    pub fn iso_week(d: DateTime) -> u32 {
        let mut t = d.civil_days();
        t += 3 - ((d.weekday as i64 + 6) % 7);
        let (wy, _, _) = civil_from_days(t);
        let week1 = days_from_civil(wy, 1, 4);
        let week1_wd = (week1 + 4).rem_euclid(7);
        (1 + ((t - week1) - 3 + (week1_wd + 6) % 7) / 7) as u32
    }

    pub fn year_fraction(d: DateTime) -> f64 {
        let start = DateTime::from_local(d.year, 1, 1, 0, 0, 0, d.utc_offset_mins).unix_ms;
        let end = DateTime::from_local(d.year + 1, 1, 1, 0, 0, 0, d.utc_offset_mins).unix_ms;
        (d.unix_ms - start) as f64 / (end - start) as f64
    }

    pub fn roman(n: u32) -> String {
        const TABLE: &[(u32, &str)] = &[
            (1000, "M"),
            (900, "CM"),
            (500, "D"),
            (400, "CD"),
            (100, "C"),
            (90, "XC"),
            (50, "L"),
            (40, "XL"),
            (10, "X"),
            (9, "IX"),
            (5, "V"),
            (4, "IV"),
            (1, "I"),
        ];
        let mut out = String::new();
        let mut v = n;
        for &(val, sym) in TABLE {
            while v >= val {
                out.push_str(sym);
                v -= val;
            }
        }
        out
    }

    pub fn ordinal(n: u32) -> String {
        let t = n % 100;
        let suffix = if (11..=13).contains(&t) {
            "th"
        } else {
            match n % 10 {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            }
        };
        format!("{n}{suffix}")
    }
}

// ── Heraldry (`services/Heraldry.qml`) ───────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TinctureDef {
    pub name: &'static str,
    pub hue: f32,
    pub sat: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedTincture {
    pub name: &'static str,
    pub sat: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoatOfArms {
    pub ordinary: u8,
    pub ordinary_name: &'static str,
    pub charge: u8,
    pub blazon: String,
    pub motto: &'static str,
    pub motto_gloss: &'static str,
}

pub struct Heraldry;

impl Heraldry {
    pub const TINCTURES: [TinctureDef; 6] = [
        TinctureDef { name: "Gules", hue: 0.995, sat: 0.7 },
        TinctureDef { name: "Tenné", hue: 0.07, sat: 0.62 },
        TinctureDef { name: "Vert", hue: 0.37, sat: 0.5 },
        TinctureDef { name: "Azure", hue: 0.6, sat: 0.62 },
        TinctureDef { name: "Purpure", hue: 0.79, sat: 0.42 },
        TinctureDef { name: "Murrey", hue: 0.9, sat: 0.46 },
    ];

    pub const ORDINARIES: [(u8, &'static str, usize); 7] = [
        (1, "chevron", 3),
        (2, "bend", 2),
        (3, "fess", 3),
        (4, "pale", 2),
        (5, "cross", 4),
        (6, "saltire", 4),
        (7, "chief", 3),
    ];

    pub const CHARGES: [(u8, &'static str, &'static str); 5] = [
        (1, "mullet", "mullets"),
        (2, "roundel", "roundels"),
        (3, "crescent", "crescents"),
        (4, "annulet", "annulets"),
        (5, "lozenge", "lozenges"),
    ];

    pub const NUMBERS: [&'static str; 5] = ["", "one", "two", "three", "four"];

    pub const MOTTOS: [(&'static str, &'static str); 10] = [
        ("Vincit qui patitur", "he conquers who endures"),
        ("Audentes fortuna iuvat", "fortune favours the bold"),
        ("Si vis pacem, para bellum", "if you want peace, prepare for war"),
        ("Nec aspera terrent", "hardships do not daunt us"),
        ("Fortis et fidelis", "brave and faithful"),
        ("Virtute et armis", "by courage and by arms"),
        ("Semper paratus", "always ready"),
        ("Per ardua ad alta", "through hardship to the heights"),
        ("Fide et fortitudine", "by faith and by fortitude"),
        ("Dum spiro spero", "while I breathe, I hope"),
    ];

    fn gap(a: f32, b: f32) -> f32 {
        let d = (a - b).abs();
        d.min(1.0 - d)
    }

    pub fn tincture_of(c: Rgba) -> ResolvedTincture {
        let (hue, sat, _) = c.to_hsl();
        if sat < 0.06 {
            let g = Self::TINCTURES[0];
            return ResolvedTincture { name: g.name, sat: g.sat, h: g.hue };
        }
        let mut best = Self::TINCTURES[0];
        for &t in &Self::TINCTURES[1..] {
            if Self::gap(hue, t.hue) < Self::gap(hue, best.hue) {
                best = t;
            }
        }
        let mut d = best.hue - hue;
        if d > 0.5 {
            d -= 1.0;
        }
        if d < -0.5 {
            d += 1.0;
        }
        ResolvedTincture {
            name: best.name,
            sat: best.sat,
            h: (hue + d * 0.7).rem_euclid(1.0),
        }
    }

    /// 32-bit FNV-1a over UTF-16 code units, matching `Heraldry.qml`.
    pub fn hash(s: &str) -> u32 {
        let mut h: u32 = 2_166_136_261;
        for cu in s.encode_utf16() {
            h ^= cu as u32;
            h = h.wrapping_mul(16_777_619);
        }
        h
    }

    pub fn user_name() -> String {
        current_username("knight")
    }

    fn roundel_name(tincture: &str) -> &'static str {
        match tincture {
            "Or" => "bezants",
            "argent" => "plates",
            "Gules" => "torteaux",
            "Azure" => "hurts",
            "Vert" => "pommes",
            "Purpure" => "golps",
            "Tenné" => "oranges",
            "Murrey" => "roundels murrey",
            _ => "roundels",
        }
    }

    pub fn arms_for(user_name: &str, primary: Rgba) -> CoatOfArms {
        let seed = Self::hash(user_name) as usize;
        let o = Self::ORDINARIES[seed % Self::ORDINARIES.len()];
        let c = Self::CHARGES[(seed / Self::ORDINARIES.len()) % Self::CHARGES.len()];
        let m = Self::MOTTOS[(seed / (Self::ORDINARIES.len() * Self::CHARGES.len())) % Self::MOTTOS.len()];
        let field = Self::tincture_of(primary).name;
        let blazon = if o.1 == "chief" {
            let what = if c.0 == 2 {
                Self::roundel_name(field).to_string()
            } else {
                format!("{} of the field", c.2)
            };
            format!("{field}, on a chief argent three {what}")
        } else {
            let what = if c.0 == 2 {
                Self::roundel_name("Or").to_string()
            } else {
                format!("{} Or", c.2)
            };
            format!("{field}, a {} argent between {} {what}", o.1, Self::NUMBERS[o.2])
        };
        CoatOfArms {
            ordinary: o.0,
            ordinary_name: o.1,
            charge: c.0,
            blazon,
            motto: m.0,
            motto_gloss: m.1,
        }
    }

    pub fn arms_for_current_user(primary: Rgba) -> CoatOfArms {
        Self::arms_for(&Self::user_name(), primary)
    }
}

// ── Sky / Observatory (`modules/lock/themes/observatory/Sky.qml`) ────────────

#[derive(Debug, Clone, PartialEq)]
pub struct ObservingSite {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunPos {
    pub lon: f64,
    pub lat: f64,
    pub r: f64,
    pub ra: f64,
    pub dec: f64,
    pub mean_anomaly: f64,
    pub mean_lon: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonPos {
    pub lon: f64,
    pub lat: f64,
    pub ra: f64,
    pub dec: f64,
    pub dist: f64,
    pub illum: f64,
    pub waxing: bool,
    pub age: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanetPos {
    pub key: &'static str,
    pub name: &'static str,
    pub glyph: &'static str,
    pub lon: f64,
    pub lat: f64,
    pub ra: f64,
    pub dec: f64,
    pub dist: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AltAz {
    pub alt: f64,
    pub az: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StarData {
    pub key: &'static str,
    pub name: &'static str,
    pub ra_hours: f64,
    pub dec_deg: f64,
    pub mag: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstellationFigure {
    pub name: &'static str,
    pub lines: &'static [(&'static str, &'static str)],
}

pub struct Sky;

impl Sky {
    pub const D2R: f64 = PI / 180.0;

    pub const SITES: [(&'static str, &'static str, f64, f64); 65] = [
        ("Asia/Kolkata", "Jantar Mantar, Jaipur", 26.924, 75.824),
        ("Asia/Calcutta", "Jantar Mantar, Jaipur", 26.924, 75.824),
        ("Asia/Karachi", "Karachi", 24.86, 67.01),
        ("Asia/Dhaka", "Dhaka", 23.81, 90.41),
        ("Asia/Kathmandu", "Kathmandu", 27.72, 85.32),
        ("Asia/Colombo", "Colombo", 6.93, 79.85),
        ("Asia/Dubai", "Dubai", 25.2, 55.27),
        ("Asia/Tehran", "Maragheh Observatory", 37.39, 46.22),
        ("Asia/Baghdad", "House of Wisdom, Baghdad", 33.31, 44.37),
        ("Asia/Samarkand", "Ulugh Beg's Observatory, Samarkand", 39.67, 66.98),
        ("Asia/Tashkent", "Ulugh Beg's Observatory, Samarkand", 39.67, 66.98),
        ("Asia/Shanghai", "Ancient Observatory, Beijing", 39.9, 116.43),
        ("Asia/Hong_Kong", "Hong Kong", 22.32, 114.17),
        ("Asia/Taipei", "Taipei", 25.03, 121.57),
        ("Asia/Seoul", "Cheomseongdae, Gyeongju", 35.83, 129.22),
        ("Asia/Tokyo", "Tokyo", 35.68, 139.69),
        ("Asia/Singapore", "Singapore", 1.35, 103.82),
        ("Asia/Bangkok", "Bangkok", 13.75, 100.5),
        ("Asia/Jakarta", "Jakarta", -6.2, 106.85),
        ("Asia/Manila", "Manila", 14.6, 120.98),
        ("Europe/London", "Royal Observatory, Greenwich", 51.477, 0.0),
        ("Europe/Dublin", "Dunsink Observatory", 53.39, -6.34),
        ("Europe/Paris", "Paris Observatory", 48.836, 2.336),
        ("Europe/Copenhagen", "Uraniborg, Hven", 55.908, 12.696),
        ("Europe/Stockholm", "Stockholm", 59.33, 18.07),
        ("Europe/Oslo", "Oslo", 59.91, 10.75),
        ("Europe/Helsinki", "Helsinki", 60.17, 24.94),
        ("Europe/Berlin", "Berlin", 52.52, 13.4),
        ("Europe/Amsterdam", "Leiden Observatory", 52.155, 4.484),
        ("Europe/Prague", "The Astronomical Clock, Prague", 50.087, 14.421),
        ("Europe/Vienna", "Vienna", 48.21, 16.37),
        ("Europe/Warsaw", "Frombork", 54.357, 19.681),
        ("Europe/Rome", "Rome", 41.9, 12.5),
        ("Europe/Madrid", "Madrid", 40.42, -3.7),
        ("Europe/Lisbon", "Lisbon", 38.72, -9.14),
        ("Europe/Athens", "Athens", 37.98, 23.73),
        ("Europe/Istanbul", "Taqi ad-Din's Observatory, Istanbul", 41.03, 28.98),
        ("Europe/Moscow", "Moscow", 55.75, 37.62),
        ("Europe/Kyiv", "Kyiv", 50.45, 30.52),
        ("Africa/Cairo", "Alexandria", 31.2, 29.92),
        ("Africa/Lagos", "Lagos", 6.52, 3.38),
        ("Africa/Nairobi", "Nairobi", -1.29, 36.82),
        ("Africa/Johannesburg", "Johannesburg", -26.2, 28.05),
        ("Australia/Sydney", "Sydney Observatory", -33.86, 151.2),
        ("Australia/Melbourne", "Melbourne", -37.81, 144.96),
        ("Australia/Brisbane", "Brisbane", -27.47, 153.03),
        ("Australia/Adelaide", "Adelaide", -34.93, 138.6),
        ("Australia/Perth", "Perth", -31.95, 115.86),
        ("Pacific/Auckland", "Auckland", -36.85, 174.76),
        ("America/New_York", "New York", 40.71, -74.0),
        ("America/Toronto", "Toronto", 43.65, -79.38),
        ("America/Chicago", "Yerkes Observatory", 42.57, -88.56),
        ("America/Denver", "Denver", 39.74, -104.99),
        ("America/Phoenix", "Lowell Observatory, Flagstaff", 35.2, -111.66),
        ("America/Los_Angeles", "Mount Wilson Observatory", 34.22, -118.06),
        ("America/Vancouver", "Vancouver", 49.28, -123.12),
        ("America/Mexico_City", "Mexico City", 19.43, -99.13),
        ("America/Merida", "El Caracol, Chichén Itzá", 20.68, -88.57),
        ("America/Bogota", "Bogotá", 4.71, -74.07),
        ("America/Lima", "Lima", -12.05, -77.04),
        ("America/Santiago", "Santiago", -33.45, -70.67),
        ("America/Sao_Paulo", "São Paulo", -23.55, -46.63),
        ("America/Argentina/Buenos_Aires", "Buenos Aires", -34.6, -58.38),
        ("UTC", "Greenwich", 51.477, 0.0),
        ("Etc/UTC", "Greenwich", 51.477, 0.0),
    ];

    /// Maps Windows `TimeZoneKeyName` values to canonical IANA identifiers in `SITES`.
    pub fn windows_tz_to_iana(win_name: &str) -> Option<&'static str> {
        match win_name.trim() {
            "India Standard Time" => Some("Asia/Kolkata"),
            "Pakistan Standard Time" => Some("Asia/Karachi"),
            "Bangladesh Standard Time" => Some("Asia/Dhaka"),
            "Nepal Standard Time" => Some("Asia/Kathmandu"),
            "Sri Lanka Standard Time" => Some("Asia/Colombo"),
            "Arabian Standard Time" => Some("Asia/Dubai"),
            "Iran Standard Time" => Some("Asia/Tehran"),
            "Arabic Standard Time" => Some("Asia/Baghdad"),
            "West Asia Standard Time" => Some("Asia/Tashkent"),
            "China Standard Time" => Some("Asia/Shanghai"),
            "Taipei Standard Time" => Some("Asia/Taipei"),
            "Korea Standard Time" => Some("Asia/Seoul"),
            "Tokyo Standard Time" => Some("Asia/Tokyo"),
            "Singapore Standard Time" => Some("Asia/Singapore"),
            "SE Asia Standard Time" => Some("Asia/Bangkok"),
            "GMT Standard Time" => Some("Europe/London"),
            "Romance Standard Time" => Some("Europe/Paris"),
            "W. Europe Standard Time" => Some("Europe/Berlin"),
            "Central Europe Standard Time" => Some("Europe/Prague"),
            "Central European Standard Time" => Some("Europe/Warsaw"),
            "GTB Standard Time" => Some("Europe/Athens"),
            "Turkey Standard Time" => Some("Europe/Istanbul"),
            "Russian Standard Time" => Some("Europe/Moscow"),
            "FLE Standard Time" => Some("Europe/Kyiv"),
            "Egypt Standard Time" => Some("Africa/Cairo"),
            "W. Central Africa Standard Time" => Some("Africa/Lagos"),
            "E. Africa Standard Time" => Some("Africa/Nairobi"),
            "South Africa Standard Time" => Some("Africa/Johannesburg"),
            "AUS Eastern Standard Time" => Some("Australia/Sydney"),
            "E. Australia Standard Time" => Some("Australia/Brisbane"),
            "Cen. Australia Standard Time" => Some("Australia/Adelaide"),
            "W. Australia Standard Time" => Some("Australia/Perth"),
            "New Zealand Standard Time" => Some("Pacific/Auckland"),
            "Eastern Standard Time" => Some("America/New_York"),
            "Central Standard Time" => Some("America/Chicago"),
            "Mountain Standard Time" => Some("America/Denver"),
            "US Mountain Standard Time" => Some("America/Phoenix"),
            "Pacific Standard Time" => Some("America/Los_Angeles"),
            "Central Standard Time (Mexico)" => Some("America/Mexico_City"),
            "SA Pacific Standard Time" => Some("America/Bogota"),
            "Pacific SA Standard Time" => Some("America/Santiago"),
            "E. South America Standard Time" => Some("America/Sao_Paulo"),
            "Argentina Standard Time" => Some("America/Argentina/Buenos_Aires"),
            "UTC" => Some("UTC"),
            _ => None,
        }
    }

    pub fn site_for_zone(zone: &str, utc_offset_mins: i32) -> ObservingSite {
        let stripped = zone
            .find("zoneinfo/")
            .map(|i| &zone[i + 9..])
            .unwrap_or(zone)
            .trim();
        let canonical = Self::windows_tz_to_iana(stripped).unwrap_or(stripped);
        if let Some(&(_, name, lat, lon)) = Self::SITES.iter().find(|s| s.0 == canonical) {
            return ObservingSite {
                name: name.to_string(),
                lat,
                lon,
            };
        }
        ObservingSite {
            name: "your meridian".to_string(),
            lat: 35.0,
            lon: utc_offset_mins as f64 / 4.0,
        }
    }

    pub fn current_site() -> ObservingSite {
        let offset = local_utc_offset_mins();
        let zone = local_timezone_name().unwrap_or_default();
        Self::site_for_zone(&zone, offset)
    }

    pub fn dms(v: f64, pos: &str, neg: &str) -> String {
        let a = v.abs();
        let d = a.floor() as i32;
        let m = ((a - d as f64) * 60.0).round() as i32;
        let (dd, mm) = if m == 60 { (d + 1, 0) } else { (d, m) };
        let hemi = if v >= 0.0 { pos } else { neg };
        format!("{dd}°{mm:02}′ {hemi}")
    }

    pub fn site_line(site: &ObservingSite) -> String {
        format!(
            "{}  ·  {}  {}",
            site.name,
            Self::dms(site.lat, "N", "S"),
            Self::dms(site.lon, "E", "W")
        )
    }

    pub fn count(n: f64) -> String {
        format_us_int(n.round() as i64)
    }

    pub fn rev(x: f64) -> f64 {
        x - (x / 360.0).floor() * 360.0
    }

    pub fn jd(d: DateTime) -> f64 {
        d.unix_ms as f64 / 86_400_000.0 + 2_440_587.5
    }

    pub fn gmst(d: DateTime) -> f64 {
        Self::rev(280.46061837 + 360.98564736629 * (Self::jd(d) - 2_451_545.0))
    }

    pub fn lst(d: DateTime, site_lon: f64) -> f64 {
        Self::rev(Self::gmst(d) + site_lon)
    }

    pub fn hm(deg: f64) -> String {
        let m = (Self::rev(deg) * 4.0).floor() as i32;
        format!("{}ʰ {:02}ᵐ", m / 60, m % 60)
    }

    fn day(d: DateTime) -> f64 {
        Self::jd(d) - 2_451_543.5
    }

    fn kepler(m_deg: f64, e: f64) -> f64 {
        let mut big_e =
            m_deg + (e / Self::D2R) * (m_deg * Self::D2R).sin() * (1.0 + e * (m_deg * Self::D2R).cos());
        for _ in 0..6 {
            big_e -= (big_e - (e / Self::D2R) * (big_e * Self::D2R).sin() - m_deg)
                / (1.0 - e * (big_e * Self::D2R).cos());
        }
        big_e
    }

    fn to_equatorial(lon: f64, lat: f64, d: f64) -> (f64, f64) {
        let ecl = (23.4393 - 3.563e-7 * d) * Self::D2R;
        let x = (lon * Self::D2R).cos() * (lat * Self::D2R).cos();
        let y = (lon * Self::D2R).sin() * (lat * Self::D2R).cos();
        let z = (lat * Self::D2R).sin();
        let ye = y * ecl.cos() - z * ecl.sin();
        let ze = y * ecl.sin() + z * ecl.cos();
        (
            Self::rev(ye.atan2(x) / Self::D2R),
            ze.atan2((x * x + ye * ye).sqrt()) / Self::D2R,
        )
    }

    fn sin_d(x: f64) -> f64 {
        (x * Self::D2R).sin()
    }

    fn cos_d(x: f64) -> f64 {
        (x * Self::D2R).cos()
    }

    pub fn sun(date: DateTime) -> SunPos {
        let d = Self::day(date);
        let w = 282.9404 + 4.70935e-5 * d;
        let e = 0.016709 - 1.151e-9 * d;
        let m = Self::rev(356.047 + 0.9856002585 * d);
        let big_e = Self::kepler(m, e);
        let xv = (big_e * Self::D2R).cos() - e;
        let yv = (1.0 - e * e).sqrt() * (big_e * Self::D2R).sin();
        let lon = Self::rev(yv.atan2(xv) / Self::D2R + w);
        let r = (xv * xv + yv * yv).sqrt();
        let (ra, dec) = Self::to_equatorial(lon, 0.0, d);
        SunPos {
            lon,
            lat: 0.0,
            r,
            ra,
            dec,
            mean_anomaly: m,
            mean_lon: Self::rev(m + w),
            x: r * (lon * Self::D2R).cos(),
            y: r * (lon * Self::D2R).sin(),
        }
    }

    pub fn moon(date: DateTime) -> MoonPos {
        let d = Self::day(date);
        let n = Self::rev(125.1228 - 0.0529538083 * d);
        let i = 5.1454;
        let w = Self::rev(318.0634 + 0.1643573223 * d);
        let a = 60.2666;
        let e = 0.0549;
        let m = Self::rev(115.3654 + 13.0649929509 * d);
        let big_e = Self::kepler(m, e);
        let xv = a * (Self::cos_d(big_e) - e);
        let yv = a * (1.0 - e * e).sqrt() * Self::sin_d(big_e);
        let v = yv.atan2(xv) / Self::D2R;
        let r = (xv * xv + yv * yv).sqrt();
        let xh = r * (Self::cos_d(n) * Self::cos_d(v + w) - Self::sin_d(n) * Self::sin_d(v + w) * Self::cos_d(i));
        let yh = r * (Self::sin_d(n) * Self::cos_d(v + w) + Self::cos_d(n) * Self::sin_d(v + w) * Self::cos_d(i));
        let zh = r * Self::sin_d(v + w) * Self::sin_d(i);
        let mut lon = yh.atan2(xh) / Self::D2R;
        let mut lat = zh.atan2((xh * xh + yh * yh).sqrt()) / Self::D2R;

        let s = Self::sun(date);
        let ms = s.mean_anomaly;
        let mm = m;
        let lm = Self::rev(n + w + m);
        let big_d = Self::rev(lm - s.mean_lon);
        let big_f = Self::rev(lm - n);

        lon += -1.274 * Self::sin_d(mm - 2.0 * big_d)
            + 0.658 * Self::sin_d(2.0 * big_d)
            - 0.186 * Self::sin_d(ms)
            - 0.059 * Self::sin_d(2.0 * mm - 2.0 * big_d)
            - 0.057 * Self::sin_d(mm - 2.0 * big_d + ms)
            + 0.053 * Self::sin_d(mm + 2.0 * big_d)
            + 0.046 * Self::sin_d(2.0 * big_d - ms)
            + 0.041 * Self::sin_d(mm - ms)
            - 0.035 * Self::sin_d(big_d)
            - 0.031 * Self::sin_d(mm + ms)
            - 0.015 * Self::sin_d(2.0 * big_f - 2.0 * big_d)
            + 0.011 * Self::sin_d(mm - 4.0 * big_d);
        lat += -0.173 * Self::sin_d(big_f - 2.0 * big_d)
            - 0.055 * Self::sin_d(mm - big_f - 2.0 * big_d)
            - 0.046 * Self::sin_d(mm + big_f - 2.0 * big_d)
            + 0.033 * Self::sin_d(big_f + 2.0 * big_d)
            + 0.017 * Self::sin_d(2.0 * mm + big_f);
        lon = Self::rev(lon);

        let (ra, dec) = Self::to_equatorial(lon, lat, d);
        let el = Self::rev(lon - s.lon);
        let cos_elong = Self::cos_d(lon - s.lon) * Self::cos_d(lat);
        MoonPos {
            lon,
            lat,
            ra,
            dec,
            dist: r - 0.58 * Self::cos_d(mm - 2.0 * big_d) - 0.46 * Self::cos_d(2.0 * big_d),
            illum: (1.0 - cos_elong) / 2.0,
            waxing: el < 180.0,
            age: el / 360.0 * 29.530588,
        }
    }

    const PLANET_ELEMENTS: [(&'static str, &'static str, &'static str, [f64; 11]); 5] = [
        ("mercury", "Mercury", "☿\u{FE0E}", [48.3313, 3.24587e-5, 7.0047, 5.0e-8, 29.1241, 1.01444e-5, 0.387098, 0.205635, 5.59e-10, 168.6562, 4.0923344368]),
        ("venus",   "Venus",   "♀\u{FE0E}", [76.6799, 2.4659e-5, 3.3946, 2.75e-8, 54.891, 1.38374e-5, 0.72333, 0.006773, -1.302e-9, 48.0052, 1.6021302244]),
        ("mars",    "Mars",    "♂\u{FE0E}", [49.5574, 2.11081e-5, 1.8497, -1.78e-8, 286.5016, 2.92961e-5, 1.523688, 0.093405, 2.516e-9, 18.6021, 0.5240207766]),
        ("jupiter", "Jupiter", "♃\u{FE0E}", [100.4542, 2.76854e-5, 1.303, -1.557e-7, 273.8777, 1.64505e-5, 5.20256, 0.048498, 4.469e-9, 19.895, 0.0830853001]),
        ("saturn",  "Saturn",  "♄\u{FE0E}", [113.6634, 2.3898e-5, 2.4886, -1.081e-7, 339.3939, 2.97661e-5, 9.55475, 0.055546, -9.499e-9, 316.967, 0.0334442282]),
    ];

    pub fn planets(date: DateTime) -> [PlanetPos; 5] {
        let d = Self::day(date);
        let s = Self::sun(date);
        let mj = Self::rev(19.895 + 0.0830853001 * d);
        let msat = Self::rev(316.967 + 0.0334442282 * d);

        let mut out = [PlanetPos {
            key: "",
            name: "",
            glyph: "",
            lon: 0.0,
            lat: 0.0,
            ra: 0.0,
            dec: 0.0,
            dist: 0.0,
        }; 5];

        for (k, (key, name, glyph, q)) in Self::PLANET_ELEMENTS.iter().enumerate() {
            let n = q[0] + q[1] * d;
            let i = q[2] + q[3] * d;
            let w = q[4] + q[5] * d;
            let a = q[6];
            let e = q[7] + q[8] * d;
            let m = Self::rev(q[9] + q[10] * d);
            let big_e = Self::kepler(m, e);
            let xv = a * (Self::cos_d(big_e) - e);
            let yv = a * (1.0 - e * e).sqrt() * Self::sin_d(big_e);
            let v = yv.atan2(xv) / Self::D2R;
            let r = (xv * xv + yv * yv).sqrt();
            let mut xh = r * (Self::cos_d(n) * Self::cos_d(v + w) - Self::sin_d(n) * Self::sin_d(v + w) * Self::cos_d(i));
            let mut yh = r * (Self::sin_d(n) * Self::cos_d(v + w) + Self::cos_d(n) * Self::sin_d(v + w) * Self::cos_d(i));
            let mut zh = r * Self::sin_d(v + w) * Self::sin_d(i);

            if *key == "jupiter" || *key == "saturn" {
                let mut lon = yh.atan2(xh) / Self::D2R;
                let mut lat = zh.atan2((xh * xh + yh * yh).sqrt()) / Self::D2R;
                if *key == "jupiter" {
                    lon += -0.332 * Self::sin_d(2.0 * mj - 5.0 * msat - 67.6)
                        - 0.056 * Self::sin_d(2.0 * mj - 2.0 * msat + 21.0)
                        + 0.042 * Self::sin_d(3.0 * mj - 5.0 * msat + 21.0)
                        - 0.036 * Self::sin_d(mj - 2.0 * msat)
                        + 0.022 * Self::cos_d(mj - msat)
                        + 0.023 * Self::sin_d(2.0 * mj - 3.0 * msat + 52.0)
                        - 0.016 * Self::sin_d(mj - 5.0 * msat - 69.0);
                } else {
                    lon += 0.812 * Self::sin_d(2.0 * mj - 5.0 * msat - 67.6)
                        - 0.229 * Self::cos_d(2.0 * mj - 4.0 * msat - 2.0)
                        + 0.119 * Self::sin_d(mj - 2.0 * msat - 3.0)
                        + 0.046 * Self::sin_d(2.0 * mj - 6.0 * msat - 69.0)
                        + 0.014 * Self::sin_d(mj - 3.0 * msat + 32.0);
                    lat += -0.02 * Self::cos_d(2.0 * mj - 4.0 * msat - 2.0)
                        + 0.018 * Self::sin_d(2.0 * mj - 6.0 * msat - 49.0);
                }
                xh = r * Self::cos_d(lon) * Self::cos_d(lat);
                yh = r * Self::sin_d(lon) * Self::cos_d(lat);
                zh = r * Self::sin_d(lat);
            }

            let xg = xh + s.x;
            let yg = yh + s.y;
            let zg = zh;
            let glon = Self::rev(yg.atan2(xg) / Self::D2R);
            let glat = zg.atan2((xg * xg + yg * yg).sqrt()) / Self::D2R;
            let (ra, dec) = Self::to_equatorial(glon, glat, d);
            out[k] = PlanetPos {
                key,
                name,
                glyph,
                lon: glon,
                lat: glat,
                ra,
                dec,
                dist: (xg * xg + yg * yg + zg * zg).sqrt(),
            };
        }
        out
    }

    pub fn alt_az(ra: f64, dec: f64, lst_deg: f64, site_lat: f64) -> AltAz {
        let h = (lst_deg - ra) * Self::D2R;
        let d = dec * Self::D2R;
        let p = site_lat * Self::D2R;
        let alt = (d.sin() * p.sin() + d.cos() * p.cos() * h.cos()).asin();
        let x = -d.cos() * h.sin();
        let y = d.sin() * p.cos() - d.cos() * p.sin() * h.cos();
        AltAz {
            alt: alt / Self::D2R,
            az: Self::rev(x.atan2(y) / Self::D2R),
        }
    }

    pub const ZODIAC: [(&'static str, &'static str); 12] = [
        ("Aries", "♈\u{FE0E}"),
        ("Taurus", "♉\u{FE0E}"),
        ("Gemini", "♊\u{FE0E}"),
        ("Cancer", "♋\u{FE0E}"),
        ("Leo", "♌\u{FE0E}"),
        ("Virgo", "♍\u{FE0E}"),
        ("Libra", "♎\u{FE0E}"),
        ("Scorpio", "♏\u{FE0E}"),
        ("Sagittarius", "♐\u{FE0E}"),
        ("Capricorn", "♑\u{FE0E}"),
        ("Aquarius", "♒\u{FE0E}"),
        ("Pisces", "♓\u{FE0E}"),
    ];

    pub fn sign_of(lon: f64) -> (&'static str, &'static str) {
        Self::ZODIAC[((Self::rev(lon) / 30.0).floor() as usize) % 12]
    }

    pub fn phase_name(m: &MoonPos) -> &'static str {
        let a = m.age;
        if a < 1.85 {
            "New Moon"
        } else if a < 5.54 {
            "Waxing Crescent"
        } else if a < 9.23 {
            "First Quarter"
        } else if a < 12.92 {
            "Waxing Gibbous"
        } else if a < 16.61 {
            "Full Moon"
        } else if a < 20.3 {
            "Waning Gibbous"
        } else if a < 23.99 {
            "Last Quarter"
        } else if a < 27.68 {
            "Waning Crescent"
        } else {
            "New Moon"
        }
    }

    pub const STARS: [StarData; 176] = [
        StarData { key: "betelgeuse", name: "Betelgeuse", ra_hours: 5.9195, dec_deg: 7.4071, mag: 0.5 },
        StarData { key: "rigel", name: "Rigel", ra_hours: 5.2423, dec_deg: -8.2016, mag: 0.13 },
        StarData { key: "bellatrix", name: "Bellatrix", ra_hours: 5.4189, dec_deg: 6.3497, mag: 1.64 },
        StarData { key: "mintaka", name: "", ra_hours: 5.5334, dec_deg: -0.2991, mag: 2.23 },
        StarData { key: "alnilam", name: "", ra_hours: 5.6036, dec_deg: -1.2019, mag: 1.69 },
        StarData { key: "alnitak", name: "", ra_hours: 5.6793, dec_deg: -1.9426, mag: 1.77 },
        StarData { key: "saiph", name: "", ra_hours: 5.7959, dec_deg: -9.6696, mag: 2.09 },
        StarData { key: "meissa", name: "", ra_hours: 5.5856, dec_deg: 9.9342, mag: 3.39 },
        StarData { key: "aldebaran", name: "Aldebaran", ra_hours: 4.5987, dec_deg: 16.5093, mag: 0.86 },
        StarData { key: "elnath", name: "Elnath", ra_hours: 5.4382, dec_deg: 28.6075, mag: 1.65 },
        StarData { key: "tianguan", name: "", ra_hours: 5.6275, dec_deg: 21.1426, mag: 3.0 },
        StarData { key: "ain", name: "", ra_hours: 4.4769, dec_deg: 19.1804, mag: 3.53 },
        StarData { key: "primahyadum", name: "", ra_hours: 4.33, dec_deg: 15.6276, mag: 3.65 },
        StarData { key: "delta1tau", name: "", ra_hours: 4.3822, dec_deg: 17.5425, mag: 3.76 },
        StarData { key: "lambdatau", name: "", ra_hours: 4.0114, dec_deg: 12.4903, mag: 3.47 },
        StarData { key: "alcyone", name: "Pleiades", ra_hours: 3.7914, dec_deg: 24.1051, mag: 2.87 },
        StarData { key: "castor", name: "Castor", ra_hours: 7.5767, dec_deg: 31.8883, mag: 1.58 },
        StarData { key: "pollux", name: "Pollux", ra_hours: 7.7553, dec_deg: 28.0262, mag: 1.14 },
        StarData { key: "alhena", name: "", ra_hours: 6.6285, dec_deg: 16.3993, mag: 1.93 },
        StarData { key: "mebsuta", name: "", ra_hours: 6.7322, dec_deg: 25.1311, mag: 2.98 },
        StarData { key: "tejat", name: "", ra_hours: 6.3827, dec_deg: 22.5136, mag: 2.87 },
        StarData { key: "wasat", name: "", ra_hours: 7.3353, dec_deg: 21.9823, mag: 3.53 },
        StarData { key: "propus", name: "", ra_hours: 6.2479, dec_deg: 22.5068, mag: 3.3 },
        StarData { key: "sirius", name: "Sirius", ra_hours: 6.7525, dec_deg: -16.7161, mag: -1.46 },
        StarData { key: "mirzam", name: "", ra_hours: 6.3783, dec_deg: -17.9559, mag: 1.98 },
        StarData { key: "adhara", name: "Adhara", ra_hours: 6.9771, dec_deg: -28.9721, mag: 1.5 },
        StarData { key: "wezen", name: "", ra_hours: 7.1399, dec_deg: -26.3932, mag: 1.83 },
        StarData { key: "aludra", name: "", ra_hours: 7.4016, dec_deg: -29.3031, mag: 2.45 },
        StarData { key: "furud", name: "", ra_hours: 6.3386, dec_deg: -30.0634, mag: 3.02 },
        StarData { key: "procyon", name: "Procyon", ra_hours: 7.655, dec_deg: 5.225, mag: 0.34 },
        StarData { key: "gomeisa", name: "", ra_hours: 7.4525, dec_deg: 8.2893, mag: 2.89 },
        StarData { key: "capella", name: "Capella", ra_hours: 5.2782, dec_deg: 45.998, mag: 0.08 },
        StarData { key: "menkalinan", name: "", ra_hours: 5.9921, dec_deg: 44.9474, mag: 1.9 },
        StarData { key: "mahasim", name: "", ra_hours: 5.9954, dec_deg: 37.2126, mag: 2.62 },
        StarData { key: "hassaleh", name: "", ra_hours: 4.9499, dec_deg: 33.1661, mag: 2.69 },
        StarData { key: "regulus", name: "Regulus", ra_hours: 10.1395, dec_deg: 11.9672, mag: 1.35 },
        StarData { key: "denebola", name: "Denebola", ra_hours: 11.8177, dec_deg: 14.5721, mag: 2.13 },
        StarData { key: "algieba", name: "", ra_hours: 10.3329, dec_deg: 19.8415, mag: 2.08 },
        StarData { key: "zosma", name: "", ra_hours: 11.2351, dec_deg: 20.5237, mag: 2.56 },
        StarData { key: "chertan", name: "", ra_hours: 11.2373, dec_deg: 15.4296, mag: 3.33 },
        StarData { key: "etaleo", name: "", ra_hours: 10.1222, dec_deg: 16.7627, mag: 3.49 },
        StarData { key: "adhafera", name: "", ra_hours: 10.2782, dec_deg: 23.4173, mag: 3.44 },
        StarData { key: "rasalas", name: "", ra_hours: 9.8794, dec_deg: 26.007, mag: 3.88 },
        StarData { key: "epsleo", name: "", ra_hours: 9.7642, dec_deg: 23.7743, mag: 2.98 },
        StarData { key: "spica", name: "Spica", ra_hours: 13.4199, dec_deg: -11.1613, mag: 0.97 },
        StarData { key: "porrima", name: "", ra_hours: 12.6944, dec_deg: -1.4494, mag: 2.74 },
        StarData { key: "vindemiatrix", name: "", ra_hours: 13.0363, dec_deg: 10.9592, mag: 2.83 },
        StarData { key: "minelauva", name: "", ra_hours: 12.9267, dec_deg: 3.3975, mag: 3.38 },
        StarData { key: "zavijava", name: "", ra_hours: 11.8449, dec_deg: 1.7647, mag: 3.6 },
        StarData { key: "heze", name: "", ra_hours: 13.5783, dec_deg: -0.5958, mag: 3.37 },
        StarData { key: "arcturus", name: "Arcturus", ra_hours: 14.261, dec_deg: 19.1824, mag: -0.05 },
        StarData { key: "izar", name: "", ra_hours: 14.7498, dec_deg: 27.0742, mag: 2.37 },
        StarData { key: "muphrid", name: "", ra_hours: 13.9114, dec_deg: 18.3977, mag: 2.68 },
        StarData { key: "seginus", name: "", ra_hours: 14.5347, dec_deg: 38.3083, mag: 3.03 },
        StarData { key: "nekkar", name: "", ra_hours: 15.0324, dec_deg: 40.3906, mag: 3.5 },
        StarData { key: "deltaboo", name: "", ra_hours: 15.2584, dec_deg: 33.3148, mag: 3.47 },
        StarData { key: "rhoboo", name: "", ra_hours: 14.5306, dec_deg: 30.3714, mag: 3.58 },
        StarData { key: "alphecca", name: "Alphecca", ra_hours: 15.5781, dec_deg: 26.7147, mag: 2.23 },
        StarData { key: "antares", name: "Antares", ra_hours: 16.4901, dec_deg: -26.432, mag: 0.96 },
        StarData { key: "dschubba", name: "", ra_hours: 16.0056, dec_deg: -22.6217, mag: 2.29 },
        StarData { key: "acrab", name: "", ra_hours: 16.0907, dec_deg: -19.8054, mag: 2.62 },
        StarData { key: "fang", name: "", ra_hours: 15.9809, dec_deg: -26.1141, mag: 2.89 },
        StarData { key: "alniyat", name: "", ra_hours: 16.3531, dec_deg: -25.5928, mag: 2.89 },
        StarData { key: "tausco", name: "", ra_hours: 16.598, dec_deg: -28.216, mag: 2.82 },
        StarData { key: "larawag", name: "", ra_hours: 16.8361, dec_deg: -34.2932, mag: 2.29 },
        StarData { key: "mu1sco", name: "", ra_hours: 16.8645, dec_deg: -38.0474, mag: 3.0 },
        StarData { key: "zeta2sco", name: "", ra_hours: 16.9097, dec_deg: -42.3614, mag: 3.62 },
        StarData { key: "etasco", name: "", ra_hours: 17.2025, dec_deg: -43.2392, mag: 3.33 },
        StarData { key: "sargas", name: "", ra_hours: 17.6219, dec_deg: -42.9978, mag: 1.86 },
        StarData { key: "iota1sco", name: "", ra_hours: 17.7931, dec_deg: -40.127, mag: 3.0 },
        StarData { key: "girtab", name: "", ra_hours: 17.7081, dec_deg: -39.03, mag: 2.39 },
        StarData { key: "shaula", name: "Shaula", ra_hours: 17.5601, dec_deg: -37.1038, mag: 1.62 },
        StarData { key: "kausaustralis", name: "", ra_hours: 18.4029, dec_deg: -34.3846, mag: 1.85 },
        StarData { key: "nunki", name: "Nunki", ra_hours: 18.9211, dec_deg: -26.2967, mag: 2.05 },
        StarData { key: "ascella", name: "", ra_hours: 19.0435, dec_deg: -29.8801, mag: 2.6 },
        StarData { key: "kausmedia", name: "", ra_hours: 18.3499, dec_deg: -29.8281, mag: 2.7 },
        StarData { key: "kausborealis", name: "", ra_hours: 18.4662, dec_deg: -25.4217, mag: 2.8 },
        StarData { key: "alnasl", name: "", ra_hours: 18.0968, dec_deg: -30.4241, mag: 2.98 },
        StarData { key: "phisgr", name: "", ra_hours: 18.7609, dec_deg: -26.9908, mag: 3.17 },
        StarData { key: "tausgr", name: "", ra_hours: 19.1156, dec_deg: -27.6704, mag: 3.3 },
        StarData { key: "vega", name: "Vega", ra_hours: 18.6156, dec_deg: 38.7837, mag: 0.03 },
        StarData { key: "sheliak", name: "", ra_hours: 18.8347, dec_deg: 33.3627, mag: 3.5 },
        StarData { key: "sulafat", name: "", ra_hours: 18.9824, dec_deg: 32.6896, mag: 3.25 },
        StarData { key: "zetalyr", name: "", ra_hours: 18.7462, dec_deg: 37.6051, mag: 4.3 },
        StarData { key: "delta2lyr", name: "", ra_hours: 18.9083, dec_deg: 36.8986, mag: 4.3 },
        StarData { key: "deneb", name: "Deneb", ra_hours: 20.6905, dec_deg: 45.2803, mag: 1.25 },
        StarData { key: "sadr", name: "", ra_hours: 20.3705, dec_deg: 40.2567, mag: 2.23 },
        StarData { key: "albireo", name: "Albireo", ra_hours: 19.512, dec_deg: 27.9597, mag: 3.05 },
        StarData { key: "aljanah", name: "", ra_hours: 20.7702, dec_deg: 33.9703, mag: 2.48 },
        StarData { key: "fawaris", name: "", ra_hours: 19.7495, dec_deg: 45.1308, mag: 2.87 },
        StarData { key: "zetacyg", name: "", ra_hours: 21.2156, dec_deg: 30.2269, mag: 3.2 },
        StarData { key: "altair", name: "Altair", ra_hours: 19.8464, dec_deg: 8.8683, mag: 0.76 },
        StarData { key: "tarazed", name: "", ra_hours: 19.771, dec_deg: 10.6133, mag: 2.72 },
        StarData { key: "alshain", name: "", ra_hours: 19.9219, dec_deg: 6.4068, mag: 3.71 },
        StarData { key: "okab", name: "", ra_hours: 19.0902, dec_deg: 13.8635, mag: 2.99 },
        StarData { key: "deltaaql", name: "", ra_hours: 19.4249, dec_deg: 3.1148, mag: 3.36 },
        StarData { key: "lambdaaql", name: "", ra_hours: 19.1041, dec_deg: -4.8826, mag: 3.43 },
        StarData { key: "thetaaql", name: "", ra_hours: 20.1884, dec_deg: -0.8215, mag: 3.24 },
        StarData { key: "dubhe", name: "Dubhe", ra_hours: 11.0621, dec_deg: 61.7508, mag: 1.79 },
        StarData { key: "merak", name: "", ra_hours: 11.0307, dec_deg: 56.3824, mag: 2.37 },
        StarData { key: "phecda", name: "", ra_hours: 11.8972, dec_deg: 53.6948, mag: 2.44 },
        StarData { key: "megrez", name: "", ra_hours: 12.2571, dec_deg: 57.0326, mag: 3.31 },
        StarData { key: "alioth", name: "Alioth", ra_hours: 12.9005, dec_deg: 55.9598, mag: 1.77 },
        StarData { key: "mizar", name: "", ra_hours: 13.3988, dec_deg: 54.9254, mag: 2.23 },
        StarData { key: "alkaid", name: "Alkaid", ra_hours: 13.7923, dec_deg: 49.3133, mag: 1.86 },
        StarData { key: "polaris", name: "Polaris", ra_hours: 2.5303, dec_deg: 89.2641, mag: 1.98 },
        StarData { key: "kochab", name: "Kochab", ra_hours: 14.8451, dec_deg: 74.1555, mag: 2.08 },
        StarData { key: "pherkad", name: "", ra_hours: 15.3455, dec_deg: 71.834, mag: 3.0 },
        StarData { key: "yildun", name: "", ra_hours: 17.5369, dec_deg: 86.5865, mag: 4.35 },
        StarData { key: "epsumi", name: "", ra_hours: 16.7661, dec_deg: 82.0373, mag: 4.2 },
        StarData { key: "zetaumi", name: "", ra_hours: 15.7343, dec_deg: 77.7945, mag: 4.3 },
        StarData { key: "etaumi", name: "", ra_hours: 16.2918, dec_deg: 75.7553, mag: 4.95 },
        StarData { key: "caph", name: "", ra_hours: 0.153, dec_deg: 59.1498, mag: 2.28 },
        StarData { key: "schedar", name: "Schedar", ra_hours: 0.6751, dec_deg: 56.5373, mag: 2.24 },
        StarData { key: "navi", name: "", ra_hours: 0.9451, dec_deg: 60.7167, mag: 2.15 },
        StarData { key: "ruchbah", name: "", ra_hours: 1.4302, dec_deg: 60.2353, mag: 2.66 },
        StarData { key: "segin", name: "", ra_hours: 1.9066, dec_deg: 63.6701, mag: 3.35 },
        StarData { key: "mirfak", name: "Mirfak", ra_hours: 3.4054, dec_deg: 49.8612, mag: 1.79 },
        StarData { key: "algol", name: "Algol", ra_hours: 3.1361, dec_deg: 40.9556, mag: 2.1 },
        StarData { key: "deltaper", name: "", ra_hours: 3.7154, dec_deg: 47.7876, mag: 3.0 },
        StarData { key: "epsper", name: "", ra_hours: 3.9642, dec_deg: 40.0102, mag: 2.9 },
        StarData { key: "gammaper", name: "", ra_hours: 3.0799, dec_deg: 53.5064, mag: 2.9 },
        StarData { key: "zetaper", name: "", ra_hours: 3.9022, dec_deg: 31.8836, mag: 2.85 },
        StarData { key: "alpheratz", name: "Alpheratz", ra_hours: 0.1398, dec_deg: 29.0904, mag: 2.06 },
        StarData { key: "deltaand", name: "", ra_hours: 0.6555, dec_deg: 30.861, mag: 3.27 },
        StarData { key: "mirach", name: "", ra_hours: 1.1622, dec_deg: 35.6206, mag: 2.07 },
        StarData { key: "almach", name: "", ra_hours: 2.065, dec_deg: 42.3297, mag: 2.1 },
        StarData { key: "markab", name: "Markab", ra_hours: 23.0794, dec_deg: 15.2053, mag: 2.49 },
        StarData { key: "scheat", name: "", ra_hours: 23.0629, dec_deg: 28.0828, mag: 2.42 },
        StarData { key: "algenib", name: "", ra_hours: 0.2206, dec_deg: 15.1836, mag: 2.83 },
        StarData { key: "enif", name: "Enif", ra_hours: 21.7364, dec_deg: 9.875, mag: 2.39 },
        StarData { key: "homam", name: "", ra_hours: 22.691, dec_deg: 10.8314, mag: 3.4 },
        StarData { key: "biham", name: "", ra_hours: 22.17, dec_deg: 6.1979, mag: 3.53 },
        StarData { key: "hamal", name: "Hamal", ra_hours: 2.1196, dec_deg: 23.4624, mag: 2.0 },
        StarData { key: "sheratan", name: "", ra_hours: 1.9107, dec_deg: 20.808, mag: 2.64 },
        StarData { key: "mesarthim", name: "", ra_hours: 1.8922, dec_deg: 19.2939, mag: 3.9 },
        StarData { key: "acrux", name: "Acrux", ra_hours: 12.4433, dec_deg: -63.099, mag: 0.76 },
        StarData { key: "mimosa", name: "Mimosa", ra_hours: 12.7954, dec_deg: -59.6888, mag: 1.25 },
        StarData { key: "gacrux", name: "", ra_hours: 12.5194, dec_deg: -57.1132, mag: 1.63 },
        StarData { key: "imai", name: "", ra_hours: 12.2524, dec_deg: -58.7489, mag: 2.79 },
        StarData { key: "rigilkent", name: "Rigil Kentaurus", ra_hours: 14.66, dec_deg: -60.835, mag: -0.27 },
        StarData { key: "hadar", name: "Hadar", ra_hours: 14.0637, dec_deg: -60.373, mag: 0.61 },
        StarData { key: "menkent", name: "", ra_hours: 14.1114, dec_deg: -36.37, mag: 2.06 },
        StarData { key: "canopus", name: "Canopus", ra_hours: 6.3992, dec_deg: -52.6957, mag: -0.74 },
        StarData { key: "miaplacidus", name: "", ra_hours: 9.22, dec_deg: -69.7172, mag: 1.68 },
        StarData { key: "avior", name: "", ra_hours: 8.3752, dec_deg: -59.5095, mag: 1.86 },
        StarData { key: "regor", name: "", ra_hours: 8.1589, dec_deg: -47.3366, mag: 1.83 },
        StarData { key: "deltavel", name: "", ra_hours: 8.7451, dec_deg: -54.7088, mag: 1.96 },
        StarData { key: "suhail", name: "", ra_hours: 9.1333, dec_deg: -43.4326, mag: 2.2 },
        StarData { key: "markeb", name: "", ra_hours: 9.3686, dec_deg: -55.0107, mag: 2.47 },
        StarData { key: "achernar", name: "Achernar", ra_hours: 1.6286, dec_deg: -57.2367, mag: 0.46 },
        StarData { key: "fomalhaut", name: "Fomalhaut", ra_hours: 22.9608, dec_deg: -29.6222, mag: 1.16 },
        StarData { key: "alphard", name: "Alphard", ra_hours: 9.4598, dec_deg: -8.6586, mag: 1.98 },
        StarData { key: "rasalhague", name: "Rasalhague", ra_hours: 17.5822, dec_deg: 12.56, mag: 2.07 },
        StarData { key: "kornephoros", name: "", ra_hours: 16.5037, dec_deg: 21.4896, mag: 2.77 },
        StarData { key: "zetaher", name: "", ra_hours: 16.6881, dec_deg: 31.6019, mag: 2.81 },
        StarData { key: "piher", name: "", ra_hours: 17.2507, dec_deg: 36.8092, mag: 3.16 },
        StarData { key: "etaher", name: "", ra_hours: 16.7149, dec_deg: 38.9223, mag: 3.48 },
        StarData { key: "epsher", name: "", ra_hours: 17.0048, dec_deg: 30.9264, mag: 3.92 },
        StarData { key: "eltanin", name: "Eltanin", ra_hours: 17.9434, dec_deg: 51.4889, mag: 2.24 },
        StarData { key: "rastaban", name: "", ra_hours: 17.5072, dec_deg: 52.3014, mag: 2.79 },
        StarData { key: "thuban", name: "Thuban", ra_hours: 14.0731, dec_deg: 64.3758, mag: 3.65 },
        StarData { key: "alnair", name: "Alnair", ra_hours: 22.1372, dec_deg: -46.9611, mag: 1.74 },
        StarData { key: "peacock", name: "Peacock", ra_hours: 20.4275, dec_deg: -56.7351, mag: 1.94 },
        StarData { key: "atria", name: "Atria", ra_hours: 16.8111, dec_deg: -69.0277, mag: 1.91 },
        StarData { key: "gienahcrv", name: "", ra_hours: 12.2634, dec_deg: -17.5419, mag: 2.59 },
        StarData { key: "kraz", name: "", ra_hours: 12.5731, dec_deg: -23.3968, mag: 2.65 },
        StarData { key: "algorab", name: "", ra_hours: 12.4977, dec_deg: -16.5154, mag: 2.95 },
        StarData { key: "minkar", name: "", ra_hours: 12.1683, dec_deg: -22.6198, mag: 3.0 },
        StarData { key: "zubenelgenubi", name: "", ra_hours: 14.848, dec_deg: -16.0418, mag: 2.75 },
        StarData { key: "zubeneschamali", name: "", ra_hours: 15.2835, dec_deg: -9.3829, mag: 2.61 },
        StarData { key: "denebalgedi", name: "", ra_hours: 21.784, dec_deg: -16.1273, mag: 2.87 },
        StarData { key: "dabih", name: "", ra_hours: 20.3502, dec_deg: -14.7814, mag: 3.08 },
        StarData { key: "sadalsuud", name: "", ra_hours: 21.526, dec_deg: -5.5712, mag: 2.9 },
        StarData { key: "sadalmelik", name: "", ra_hours: 22.0964, dec_deg: -0.3198, mag: 2.95 },
        StarData { key: "alderamin", name: "Alderamin", ra_hours: 21.3097, dec_deg: 62.5856, mag: 2.45 },
    ];

    pub const FIGURES: [ConstellationFigure; 30] = [
        ConstellationFigure { name: "Orion", lines: &[("meissa", "betelgeuse"), ("meissa", "bellatrix"), ("betelgeuse", "alnitak"), ("bellatrix", "mintaka"), ("mintaka", "alnilam"), ("alnilam", "alnitak"), ("alnitak", "saiph"), ("mintaka", "rigel")] },
        ConstellationFigure { name: "Taurus", lines: &[("primahyadum", "delta1tau"), ("delta1tau", "ain"), ("ain", "elnath"), ("primahyadum", "aldebaran"), ("aldebaran", "tianguan"), ("primahyadum", "lambdatau")] },
        ConstellationFigure { name: "Gemini", lines: &[("castor", "pollux"), ("castor", "mebsuta"), ("mebsuta", "tejat"), ("tejat", "propus"), ("pollux", "wasat"), ("wasat", "alhena")] },
        ConstellationFigure { name: "Canis Major", lines: &[("mirzam", "sirius"), ("sirius", "wezen"), ("wezen", "adhara"), ("wezen", "aludra"), ("adhara", "furud")] },
        ConstellationFigure { name: "Canis Minor", lines: &[("procyon", "gomeisa")] },
        ConstellationFigure { name: "Auriga", lines: &[("capella", "menkalinan"), ("menkalinan", "mahasim"), ("mahasim", "elnath"), ("elnath", "hassaleh"), ("hassaleh", "capella")] },
        ConstellationFigure { name: "Leo", lines: &[("regulus", "etaleo"), ("etaleo", "algieba"), ("algieba", "adhafera"), ("adhafera", "rasalas"), ("rasalas", "epsleo"), ("algieba", "zosma"), ("zosma", "denebola"), ("denebola", "chertan"), ("chertan", "regulus"), ("zosma", "chertan")] },
        ConstellationFigure { name: "Virgo", lines: &[("zavijava", "porrima"), ("porrima", "spica"), ("porrima", "minelauva"), ("minelauva", "vindemiatrix"), ("minelauva", "heze"), ("heze", "spica")] },
        ConstellationFigure { name: "Boötes", lines: &[("arcturus", "izar"), ("izar", "deltaboo"), ("deltaboo", "nekkar"), ("nekkar", "seginus"), ("seginus", "rhoboo"), ("rhoboo", "arcturus"), ("arcturus", "muphrid")] },
        ConstellationFigure { name: "Scorpius", lines: &[("acrab", "dschubba"), ("dschubba", "fang"), ("dschubba", "alniyat"), ("alniyat", "antares"), ("antares", "tausco"), ("tausco", "larawag"), ("larawag", "mu1sco"), ("mu1sco", "zeta2sco"), ("zeta2sco", "etasco"), ("etasco", "sargas"), ("sargas", "iota1sco"), ("iota1sco", "girtab"), ("girtab", "shaula")] },
        ConstellationFigure { name: "Sagittarius", lines: &[("alnasl", "kausmedia"), ("kausmedia", "kausaustralis"), ("kausaustralis", "alnasl"), ("kausmedia", "kausborealis"), ("kausborealis", "phisgr"), ("phisgr", "kausmedia"), ("phisgr", "nunki"), ("nunki", "tausgr"), ("tausgr", "ascella"), ("ascella", "phisgr"), ("ascella", "kausaustralis")] },
        ConstellationFigure { name: "Lyra", lines: &[("vega", "zetalyr"), ("zetalyr", "delta2lyr"), ("delta2lyr", "sulafat"), ("sulafat", "sheliak"), ("sheliak", "zetalyr")] },
        ConstellationFigure { name: "Cygnus", lines: &[("deneb", "sadr"), ("sadr", "albireo"), ("fawaris", "sadr"), ("sadr", "aljanah"), ("aljanah", "zetacyg")] },
        ConstellationFigure { name: "Aquila", lines: &[("okab", "tarazed"), ("tarazed", "altair"), ("altair", "alshain"), ("alshain", "thetaaql"), ("altair", "deltaaql"), ("deltaaql", "lambdaaql")] },
        ConstellationFigure { name: "Ursa Major", lines: &[("dubhe", "merak"), ("merak", "phecda"), ("phecda", "megrez"), ("megrez", "dubhe"), ("megrez", "alioth"), ("alioth", "mizar"), ("mizar", "alkaid")] },
        ConstellationFigure { name: "Ursa Minor", lines: &[("polaris", "yildun"), ("yildun", "epsumi"), ("epsumi", "zetaumi"), ("zetaumi", "kochab"), ("kochab", "pherkad"), ("pherkad", "etaumi"), ("etaumi", "zetaumi")] },
        ConstellationFigure { name: "Cassiopeia", lines: &[("caph", "schedar"), ("schedar", "navi"), ("navi", "ruchbah"), ("ruchbah", "segin")] },
        ConstellationFigure { name: "Perseus", lines: &[("gammaper", "mirfak"), ("mirfak", "deltaper"), ("deltaper", "epsper"), ("epsper", "zetaper"), ("mirfak", "algol")] },
        ConstellationFigure { name: "Andromeda", lines: &[("alpheratz", "deltaand"), ("deltaand", "mirach"), ("mirach", "almach")] },
        ConstellationFigure { name: "Pegasus", lines: &[("markab", "scheat"), ("scheat", "alpheratz"), ("alpheratz", "algenib"), ("algenib", "markab"), ("markab", "homam"), ("homam", "biham"), ("biham", "enif")] },
        ConstellationFigure { name: "Aries", lines: &[("hamal", "sheratan"), ("sheratan", "mesarthim")] },
        ConstellationFigure { name: "Crux", lines: &[("acrux", "gacrux"), ("mimosa", "imai")] },
        ConstellationFigure { name: "Centaurus", lines: &[("rigilkent", "hadar"), ("hadar", "menkent")] },
        ConstellationFigure { name: "Vela", lines: &[("regor", "deltavel"), ("deltavel", "markeb"), ("markeb", "suhail"), ("suhail", "regor")] },
        ConstellationFigure { name: "Corvus", lines: &[("gienahcrv", "algorab"), ("algorab", "kraz"), ("kraz", "minkar"), ("minkar", "gienahcrv")] },
        ConstellationFigure { name: "Libra", lines: &[("zubenelgenubi", "zubeneschamali")] },
        ConstellationFigure { name: "Hercules", lines: &[("zetaher", "etaher"), ("etaher", "piher"), ("piher", "epsher"), ("epsher", "zetaher"), ("zetaher", "kornephoros")] },
        ConstellationFigure { name: "Draco", lines: &[("eltanin", "rastaban")] },
        ConstellationFigure { name: "Capricornus", lines: &[("dabih", "denebalgedi")] },
        ConstellationFigure { name: "Aquarius", lines: &[("sadalsuud", "sadalmelik")] },
    ];

    pub fn star_by_key(key: &str) -> Option<&'static StarData> {
        Self::STARS.iter().find(|s| s.key == key)
    }

    pub fn culminating(date: DateTime, site: &ObservingSite) -> &'static str {
        let l = Self::lst(date, site.lon);
        let mut best = "";
        let mut best_h = 99.0_f64;
        for s in &Self::STARS {
            if s.name.is_empty() || s.mag > 1.7 {
                continue;
            }
            let aa = Self::alt_az(s.ra_hours * 15.0, s.dec_deg, l, site.lat);
            if aa.alt < 12.0 {
                continue;
            }
            let h = ((l - s.ra_hours * 15.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
            if h < best_h {
                best_h = h;
                best = s.name;
            }
        }
        best
    }

    pub const RETE_STARS: [(&'static str, f64, f64); 12] = [
        ("Alpheratz", 0.1398, 29.0904),
        ("Algol", 3.1361, 40.9556),
        ("Aldebaran", 4.5987, 16.5093),
        ("Sirius", 6.7525, -16.7161),
        ("Regulus", 10.1395, 11.9672),
        ("Dubhe", 11.0621, 61.7508),
        ("Spica", 13.4199, -11.1613),
        ("Arcturus", 14.261, 19.1824),
        ("Rasalhague", 17.5822, 12.56),
        ("Vega", 18.6156, 38.7837),
        ("Deneb", 20.6905, 45.2803),
        ("Markab", 23.0794, 15.2053),
    ];

    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "Stargazer"),
        (3, "Apprentice"),
        (5, "Calculator of Tables"),
        (8, "Observer"),
        (12, "Instrument Maker"),
        (16, "Cartographer of the Heavens"),
        (20, "Master of the Astrolabe"),
        (25, "Astronomer"),
        (30, "Keeper of the Observatory"),
        (40, "Astronomer Royal"),
        (50, "Master of the Heavens"),
    ];

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }
}

// ── Deva / Devaloka (`modules/lock/themes/devaloka/Deva.qml`) ────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunEvents {
    pub rise_ms: i64,
    pub noon_ms: i64,
    pub set_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Panchang {
    pub tithi: u32,
    pub tithi_index: usize,
    pub paksha: usize,
    pub elongation: f64,
    pub tithi_name: &'static str,
    pub tithi_dev: &'static str,
    pub paksha_name: &'static str,
    pub paksha_dev: &'static str,
    pub tithi_line: String,
    pub tithi_line_dev: String,
    pub nakshatra: usize,
    pub nakshatra_name: &'static str,
    pub nakshatra_dev: &'static str,
    pub yoga: usize,
    pub yoga_name: &'static str,
    pub yoga_dev: &'static str,
    pub karana: usize,
    pub karana_name: &'static str,
    pub karana_dev: &'static str,
    pub vara: usize,
    pub vara_name: &'static str,
    pub vara_dev: &'static str,
    pub vara_lord: &'static str,
    pub masa: usize,
    pub adhika: bool,
    pub masa_name: String,
    pub masa_dev: String,
    pub ritu: usize,
    pub ritu_name: &'static str,
    pub ritu_dev: &'static str,
    pub ritu_english: &'static str,
    pub moon_rashi: usize,
    pub sun_rashi: usize,
    pub uttarayana: bool,
    pub vikram: i32,
    pub shaka: i32,
    pub kali: i32,
    pub illum: f64,
    pub waxing: bool,
    pub sunrise_ms: i64,
    pub sunset_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Muhurta {
    pub index: usize,
    pub name: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prahar {
    pub index: usize,
    pub night: bool,
    pub line: String,
    pub raga: &'static str,
}

pub struct Deva;

impl Deva {
    pub fn numerals(s: &str) -> String {
        s.chars()
            .map(|c| {
                if let Some(d) = c.to_digit(10) {
                    char::from_u32(0x0966 + d).unwrap_or(c)
                } else {
                    c
                }
            })
            .collect()
    }

    /// Indian grouping: `123456 -> "1,23,456"`.
    pub fn count(n: f64) -> String {
        let s = (n.round().max(0.0) as u64).to_string();
        if s.len() <= 3 {
            return s;
        }
        let split = s.len() - 3;
        let head = &s[..split];
        let tail = &s[split..];
        let mut grouped = String::with_capacity(head.len() + head.len() / 2);
        for (i, ch) in head.chars().rev().enumerate() {
            if i > 0 && i % 2 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        let head_fmt: String = grouped.chars().rev().collect();
        format!("{head_fmt},{tail}")
    }

    pub fn ordinal(n: u32) -> String {
        Clocks::ordinal(n)
    }

    pub fn ayanamsa(d: DateTime) -> f64 {
        23.8531 + (Sky::jd(d) - 2_451_545.0) / 365.25 * 0.0139694
    }

    pub fn sidereal(lon: f64, d: DateTime) -> f64 {
        Sky::rev(lon - Self::ayanamsa(d))
    }

    pub fn elongation(d: DateTime) -> f64 {
        Sky::rev(Sky::moon(d).lon - Sky::sun(d).lon)
    }

    pub fn new_moon(d: DateTime, dir: i32) -> DateTime {
        let e = Self::elongation(d);
        let shift_deg = if dir < 0 { -e } else { 360.0 - e };
        let mut t = d.unix_ms as f64 + shift_deg / 12.19 * 86_400_000.0;
        for _ in 0..5 {
            let mut x = Self::elongation(DateTime::from_unix_ms(t.round() as i64, d.utc_offset_mins));
            if x > 180.0 {
                x -= 360.0;
            }
            t -= x / 12.19 * 86_400_000.0;
        }
        DateTime::from_unix_ms(t.round() as i64, d.utc_offset_mins)
    }

    pub fn sun_events(date: DateTime, site: &ObservingSite) -> SunEvents {
        let base = DateTime::from_local(
            date.year,
            date.month,
            date.day,
            12,
            0,
            0,
            date.utc_offset_mins,
        );
        let mut t = base.unix_ms as f64
            - (site.lon / 15.0 + base.js_timezone_offset() as f64 / 60.0) * 3_600_000.0;
        let mut rise = t - 6.0 * 3_600_000.0;
        let mut set = t + 6.0 * 3_600_000.0;
        for _ in 0..2 {
            let dt = DateTime::from_unix_ms(t.round() as i64, date.utc_offset_mins);
            let s = Sky::sun(dt);
            let mut h = Sky::rev(Sky::gmst(dt) + site.lon - s.ra);
            if h > 180.0 {
                h -= 360.0;
            }
            t -= h / 360.98564736629 * 86_400_000.0;
            let dt2 = DateTime::from_unix_ms(t.round() as i64, date.utc_offset_mins);
            let s2 = Sky::sun(dt2);
            let phi = site.lat * Sky::D2R;
            let dec = s2.dec * Sky::D2R;
            let cos_h = ((-0.833 * Sky::D2R).sin() - phi.sin() * dec.sin()) / (phi.cos() * dec.cos());
            let half = cos_h.clamp(-1.0, 1.0).acos() / Sky::D2R / 360.98564736629 * 86_400_000.0;
            rise = t - half;
            set = t + half;
        }
        SunEvents {
            rise_ms: rise.round() as i64,
            noon_ms: t.round() as i64,
            set_ms: set.round() as i64,
        }
    }

    pub const TITHIS: [(&'static str, &'static str); 16] = [
        ("Pratipada", "प्रतिपदा"),
        ("Dwitiya", "द्वितीया"),
        ("Tritiya", "तृतीया"),
        ("Chaturthi", "चतुर्थी"),
        ("Panchami", "पञ्चमी"),
        ("Shashthi", "षष्ठी"),
        ("Saptami", "सप्तमी"),
        ("Ashtami", "अष्टमी"),
        ("Navami", "नवमी"),
        ("Dashami", "दशमी"),
        ("Ekadashi", "एकादशी"),
        ("Dwadashi", "द्वादशी"),
        ("Trayodashi", "त्रयोदशी"),
        ("Chaturdashi", "चतुर्दशी"),
        ("Purnima", "पूर्णिमा"),
        ("Amavasya", "अमावस्या"),
    ];

    pub const PAKSHAS: [(&'static str, &'static str); 2] = [("Shukla", "शुक्ल"), ("Krishna", "कृष्ण")];

    pub const VARAS: [(&'static str, &'static str, &'static str); 7] = [
        ("Ravivara", "रविवार", "Surya"),
        ("Somavara", "सोमवार", "Chandra"),
        ("Mangalavara", "मङ्गलवार", "Mangala"),
        ("Budhavara", "बुधवार", "Budha"),
        ("Guruvara", "गुरुवार", "Brihaspati"),
        ("Shukravara", "शुक्रवार", "Shukra"),
        ("Shanivara", "शनिवार", "Shani"),
    ];

    pub const NAKSHATRAS: [(&'static str, &'static str); 27] = [
        ("Ashvini", "अश्विनी"),
        ("Bharani", "भरणी"),
        ("Krittika", "कृत्तिका"),
        ("Rohini", "रोहिणी"),
        ("Mrigashira", "मृगशिरा"),
        ("Ardra", "आर्द्रा"),
        ("Punarvasu", "पुनर्वसु"),
        ("Pushya", "पुष्य"),
        ("Ashlesha", "आश्लेषा"),
        ("Magha", "मघा"),
        ("Purva Phalguni", "पूर्व फाल्गुनी"),
        ("Uttara Phalguni", "उत्तर फाल्गुनी"),
        ("Hasta", "हस्त"),
        ("Chitra", "चित्रा"),
        ("Swati", "स्वाति"),
        ("Vishakha", "विशाखा"),
        ("Anuradha", "अनुराधा"),
        ("Jyeshtha", "ज्येष्ठा"),
        ("Mula", "मूल"),
        ("Purva Ashadha", "पूर्वाषाढा"),
        ("Uttara Ashadha", "उत्तराषाढा"),
        ("Shravana", "श्रवण"),
        ("Dhanishtha", "धनिष्ठा"),
        ("Shatabhisha", "शतभिषा"),
        ("Purva Bhadrapada", "पूर्व भाद्रपद"),
        ("Uttara Bhadrapada", "उत्तर भाद्रपद"),
        ("Revati", "रेवती"),
    ];

    pub const YOGAS: [(&'static str, &'static str); 27] = [
        ("Vishkambha", "विष्कम्भ"),
        ("Priti", "प्रीति"),
        ("Ayushman", "आयुष्मान्"),
        ("Saubhagya", "सौभाग्य"),
        ("Shobhana", "शोभन"),
        ("Atiganda", "अतिगण्ड"),
        ("Sukarma", "सुकर्मा"),
        ("Dhriti", "धृति"),
        ("Shula", "शूल"),
        ("Ganda", "गण्ड"),
        ("Vriddhi", "वृद्धि"),
        ("Dhruva", "ध्रुव"),
        ("Vyaghata", "व्याघात"),
        ("Harshana", "हर्षण"),
        ("Vajra", "वज्र"),
        ("Siddhi", "सिद्धि"),
        ("Vyatipata", "व्यतीपात"),
        ("Variyana", "वरीयान्"),
        ("Parigha", "परिघ"),
        ("Shiva", "शिव"),
        ("Siddha", "सिद्ध"),
        ("Sadhya", "साध्य"),
        ("Shubha", "शुभ"),
        ("Shukla", "शुक्ल"),
        ("Brahma", "ब्रह्म"),
        ("Indra", "ऐन्द्र"),
        ("Vaidhriti", "वैधृति"),
    ];

    pub const KARANAS: [(&'static str, &'static str); 11] = [
        ("Bava", "बव"),
        ("Balava", "बालव"),
        ("Kaulava", "कौलव"),
        ("Taitila", "तैतिल"),
        ("Gara", "गर"),
        ("Vanija", "वणिज"),
        ("Vishti", "विष्टि"),
        ("Shakuni", "शकुनि"),
        ("Chatushpada", "चतुष्पाद"),
        ("Naga", "नाग"),
        ("Kimstughna", "किंस्तुघ्न"),
    ];

    pub const MASAS: [(&'static str, &'static str); 12] = [
        ("Chaitra", "चैत्र"),
        ("Vaishakha", "वैशाख"),
        ("Jyeshtha", "ज्येष्ठ"),
        ("Ashadha", "आषाढ"),
        ("Shravana", "श्रावण"),
        ("Bhadrapada", "भाद्रपद"),
        ("Ashvin", "आश्विन"),
        ("Kartika", "कार्तिक"),
        ("Margashirsha", "मार्गशीर्ष"),
        ("Pausha", "पौष"),
        ("Magha", "माघ"),
        ("Phalguna", "फाल्गुन"),
    ];

    pub const RITUS: [(&'static str, &'static str, &'static str); 6] = [
        ("Vasanta", "वसन्त", "spring"),
        ("Grishma", "ग्रीष्म", "summer"),
        ("Varsha", "वर्षा", "the rains"),
        ("Sharad", "शरद्", "autumn"),
        ("Hemanta", "हेमन्त", "the cool season"),
        ("Shishira", "शिशिर", "winter"),
    ];

    pub const RASHIS: [(&'static str, &'static str); 12] = [
        ("Mesha", "मेष"),
        ("Vrishabha", "वृषभ"),
        ("Mithuna", "मिथुन"),
        ("Karka", "कर्क"),
        ("Simha", "सिंह"),
        ("Kanya", "कन्या"),
        ("Tula", "तुला"),
        ("Vrishchika", "वृश्चिक"),
        ("Dhanu", "धनु"),
        ("Makara", "मकर"),
        ("Kumbha", "कुम्भ"),
        ("Meena", "मीन"),
    ];

    pub fn panchang(date: DateTime, site: &ObservingSite) -> Panchang {
        let s = Sky::sun(date);
        let m = Sky::moon(date);
        let e = Sky::rev(m.lon - s.lon);
        let t = (e / 12.0).floor() as usize;
        let paksha = if t < 15 { 0 } else { 1 };
        let t_idx = if t == 14 {
            14
        } else if t == 29 {
            15
        } else {
            t % 15
        };
        let ms = Self::sidereal(m.lon, date);
        let ss = Self::sidereal(s.lon, date);
        let nak = ((ms / (360.0 / 27.0)).floor() as usize) % 27;
        let yoga = ((Sky::rev(ms + ss) / (360.0 / 27.0)).floor() as usize) % 27;
        let k = (e / 6.0).floor() as usize;
        let karana = if k == 0 {
            10
        } else if k >= 57 {
            7 + (k - 57)
        } else {
            (k - 1) % 7
        };

        let nm0 = Self::new_moon(date, -1);
        let nm1 = Self::new_moon(date, 1);
        let r0 = ((Self::sidereal(Sky::sun(nm0).lon, nm0) / 30.0).floor() as usize) % 12;
        let r1 = ((Self::sidereal(Sky::sun(nm1).lon, nm1) / 30.0).floor() as usize) % 12;
        let amanta = (r0 + 1) % 12;
        let adhika = r0 == r1;
        let masa = if adhika || paksha == 0 {
            amanta
        } else {
            (amanta + 1) % 12
        };

        let ev = Self::sun_events(date, site);
        let mut day = date.start_of_day();
        if date.unix_ms < ev.rise_ms {
            day = day.add_days(-1);
        }
        let vara = day.weekday as usize % 7;

        let ritu = (((ss / 30.0).floor() as usize + 1) % 12) / 2;
        let month0 = date.month - 1;
        let vikram = date.year + if amanta >= 9 && month0 <= 4 { 56 } else { 57 };

        let tithi_line = if t_idx >= 14 {
            Self::TITHIS[t_idx].0.to_string()
        } else {
            format!("{} {}", Self::PAKSHAS[paksha].0, Self::TITHIS[t_idx].0)
        };
        let tithi_line_dev = if t_idx >= 14 {
            Self::TITHIS[t_idx].1.to_string()
        } else {
            format!("{} {}", Self::PAKSHAS[paksha].1, Self::TITHIS[t_idx].1)
        };

        let masa_name = format!(
            "{}{}",
            if adhika { "Adhika " } else { "" },
            Self::MASAS[masa].0
        );
        let masa_dev = format!(
            "{}{}",
            if adhika { "अधिक " } else { "" },
            Self::MASAS[masa].1
        );

        Panchang {
            tithi: (t + 1) as u32,
            tithi_index: t_idx,
            paksha,
            elongation: e,
            tithi_name: Self::TITHIS[t_idx].0,
            tithi_dev: Self::TITHIS[t_idx].1,
            paksha_name: Self::PAKSHAS[paksha].0,
            paksha_dev: Self::PAKSHAS[paksha].1,
            tithi_line,
            tithi_line_dev,
            nakshatra: nak,
            nakshatra_name: Self::NAKSHATRAS[nak].0,
            nakshatra_dev: Self::NAKSHATRAS[nak].1,
            yoga,
            yoga_name: Self::YOGAS[yoga].0,
            yoga_dev: Self::YOGAS[yoga].1,
            karana,
            karana_name: Self::KARANAS[karana].0,
            karana_dev: Self::KARANAS[karana].1,
            vara,
            vara_name: Self::VARAS[vara].0,
            vara_dev: Self::VARAS[vara].1,
            vara_lord: Self::VARAS[vara].2,
            masa,
            adhika,
            masa_name,
            masa_dev,
            ritu,
            ritu_name: Self::RITUS[ritu].0,
            ritu_dev: Self::RITUS[ritu].1,
            ritu_english: Self::RITUS[ritu].2,
            moon_rashi: ((ms / 30.0).floor() as usize) % 12,
            sun_rashi: ((ss / 30.0).floor() as usize) % 12,
            uttarayana: !(90.0..270.0).contains(&ss),
            vikram,
            shaka: vikram - 135,
            kali: vikram + 3044,
            illum: (1.0 - (e * Sky::D2R).cos()) / 2.0,
            waxing: e < 180.0,
            sunrise_ms: ev.rise_ms,
            sunset_ms: ev.set_ms,
        }
    }

    pub const MUHURTAS: [&'static str; 30] = [
        "Rudra", "Ahi", "Mitra", "Pitri", "Vasu", "Varaha", "Vishvedeva", "Abhijit", "Satamukhi", "Puruhuta",
        "Vahini", "Naktanakara", "Varuna", "Aryaman", "Bhaga", "Girisha", "Ajapada", "Ahirbudhnya", "Pushya", "Ashvini",
        "Yama", "Agni", "Vidhatri", "Kanda", "Aditi", "Amrita", "Vishnu", "Dyumadgadyuti", "Brahma", "Samudra",
    ];

    pub fn muhurta(date: DateTime, site: &ObservingSite) -> Muhurta {
        let today = Self::sun_events(date, site);
        let (from, to, base) = if date.unix_ms >= today.rise_ms && date.unix_ms < today.set_ms {
            (today.rise_ms, today.set_ms, 0)
        } else if date.unix_ms >= today.set_ms {
            let tomorrow = Self::sun_events(date.add_days(1), site);
            (today.set_ms, tomorrow.rise_ms, 15)
        } else {
            let yesterday = Self::sun_events(date.add_days(-1), site);
            (yesterday.set_ms, today.rise_ms, 15)
        };
        let span = (to - from).max(1) as f64;
        let frac = ((date.unix_ms - from) as f64 / span * 15.0).floor() as isize;
        let i = base + frac.clamp(0, 14) as usize;
        Muhurta {
            index: i,
            name: Self::MUHURTAS[i],
        }
    }

    pub const RAGAS: [&'static str; 8] = [
        "Bhairav", "Bilawal", "Sarang", "Multani", "Yaman", "Bihag", "Darbari", "Lalit",
    ];

    pub fn prahar(date: DateTime) -> Prahar {
        let h = date.hour as f64 + date.minute as f64 / 60.0;
        let i = ((((h - 6.0 + 24.0) % 24.0) / 3.0).floor() as usize) % 8;
        let q = ["first", "second", "third", "fourth"][i % 4];
        let half = if i >= 4 { "night" } else { "day" };
        Prahar {
            index: i,
            night: i >= 4,
            line: format!("{q} prahar of the {half}"),
            raga: Self::RAGAS[i],
        }
    }

    pub fn day_part(date: DateTime) -> (&'static str, &'static str) {
        let h = date.hour;
        if (4..12).contains(&h) {
            ("pratah", "प्रातः")
        } else if (12..16).contains(&h) {
            ("aparahna", "अपराह्न")
        } else if (16..20).contains(&h) {
            ("sayam", "सायं")
        } else {
            ("ratri", "रात्रि")
        }
    }

    pub const RATNAS: [(&'static str, &'static str, &'static str); 12] = [
        ("Chandra", "चन्द्र", "#eef1ff"),
        ("Kaustubha", "कौस्तुभ", "#e8374b"),
        ("Kamadhenu", "कामधेनु", "#f6dcaa"),
        ("Kalpavriksha", "कल्पवृक्ष", "#3fbf73"),
        ("Uchchaihshravas", "उच्चैःश्रवा", "#b9d3f5"),
        ("Parijata", "पारिजात", "#ff9b54"),
        ("Airavata", "ऐरावत", "#d6cff2"),
        ("Varuni", "वारुणी", "#9b5ce6"),
        ("Shankha", "शङ्ख", "#ffd9cf"),
        ("Rambha", "रम्भा", "#f07fb4"),
        ("Sharanga", "शार्ङ्ग", "#e0a040"),
        ("Lakshmi", "लक्ष्मी", "#ff6f91"),
    ];

    pub const RATNA_LINES: [&'static str; 12] = [
        "the Moon",
        "the jewel",
        "the wish-granting cow",
        "the wishing tree",
        "the seven-headed horse",
        "the flower of heaven",
        "the white elephant",
        "the goddess of wine",
        "the conch",
        "the apsara",
        "the bow of Vishnu",
        "the goddess of fortune",
    ];

    pub const RANKS: [(u32, &'static str, &'static str); 11] = [
        (1, "Shishya", "शिष्य"),
        (3, "Brahmachari", "ब्रह्मचारी"),
        (5, "Sadhaka", "साधक"),
        (8, "Yogi", "योगी"),
        (12, "Tapasvi", "तपस्वी"),
        (16, "Muni", "मुनि"),
        (20, "Rishi", "ऋषि"),
        (25, "Rajarshi", "राजर्षि"),
        (30, "Maharshi", "महर्षि"),
        (40, "Brahmarshi", "ब्रह्मर्षि"),
        (50, "Devarshi", "देवर्षि"),
    ];

    pub fn rank_entry(level: u32) -> (u32, &'static str, &'static str) {
        let mut entry = Self::RANKS[0];
        for &r in &Self::RANKS {
            if level >= r.0 {
                entry = r;
            }
        }
        entry
    }

    pub fn rank(level: u32) -> &'static str {
        Self::rank_entry(level).1
    }

    pub fn rank_dev(level: u32) -> &'static str {
        Self::rank_entry(level).2
    }
}

// ── Hex / Grimoire (`modules/lock/themes/grimoire/Hex.qml`) ──────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanetaryRuler {
    pub name: &'static str,
    pub the: &'static str,
    pub glyph: &'static str,
    pub metal: &'static str,
    pub works: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanetaryHour {
    pub index: usize,
    pub daytime: bool,
    pub ruler: usize,
    pub day_ruler: usize,
    pub weekday: u32,
    pub frac: f64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub rise_ms: i64,
    pub set_ms: i64,
    pub next_rise_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrimoireMoon {
    pub age: f64,
    pub illum: f64,
    pub waxing: bool,
    pub name: &'static str,
}

pub struct Hex;

impl Hex {
    pub const ORDINALS: [&'static str; 12] = [
        "first", "second", "third", "fourth", "fifth", "sixth",
        "seventh", "eighth", "ninth", "tenth", "eleventh", "twelfth",
    ];

    pub const PLANETS: [PlanetaryRuler; 7] = [
        PlanetaryRuler { name: "Saturn",  the: "Saturn",      glyph: "♄\u{FE0E}", metal: "lead",        works: "bindings, curses and the dead" },
        PlanetaryRuler { name: "Jupiter", the: "Jupiter",     glyph: "♃\u{FE0E}", metal: "tin",         works: "riches, honour and favour" },
        PlanetaryRuler { name: "Mars",    the: "Mars",        glyph: "♂\u{FE0E}", metal: "iron",        works: "war, wrath and enmity" },
        PlanetaryRuler { name: "Sun",     the: "the Sun",     glyph: "☉\u{FE0E}", metal: "gold",        works: "power, glory and fortune" },
        PlanetaryRuler { name: "Venus",   the: "Venus",       glyph: "♀\u{FE0E}", metal: "copper",      works: "love, beauty and friendship" },
        PlanetaryRuler { name: "Mercury", the: "Mercury",     glyph: "☿\u{FE0E}", metal: "quicksilver", works: "knowledge, eloquence and secrets" },
        PlanetaryRuler { name: "Moon",    the: "the Moon",    glyph: "☽\u{FE0E}", metal: "silver",      works: "visions, journeys and dreams" },
    ];

    /// Weekday (0=Sunday .. 6=Saturday) -> index into `PLANETS`.
    pub const DAY_RULERS: [usize; 7] = [3, 6, 2, 5, 1, 4, 0];

    pub const MOTTO: &'static str = "Memento mori.";

    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "Initiate"),
        (3, "Acolyte"),
        (5, "Hedge-witch"),
        (8, "Diviner"),
        (12, "Hexer"),
        (16, "Warlock"),
        (20, "Sorcerer"),
        (25, "Necromancer"),
        (30, "Magus"),
        (40, "Archmage"),
        (50, "Lich"),
    ];

    pub fn count(n: f64) -> String {
        format_us_int(n.round().max(0.0) as i64)
    }

    pub fn hour_at(date: DateTime, site: &ObservingSite) -> PlanetaryHour {
        let t = date.unix_ms as f64;
        let mut day = DateTime::from_local(
            date.year,
            date.month,
            date.day,
            12,
            0,
            0,
            date.utc_offset_mins,
        );
        let mut ev = Deva::sun_events(day, site);
        if date.unix_ms < ev.rise_ms {
            day = day.add_days(-1);
            ev = Deva::sun_events(day, site);
        }
        let next = day.add_days(1);
        let rise = ev.rise_ms as f64;
        let set = ev.set_ms as f64;
        let rise2 = Deva::sun_events(next, site).rise_ms as f64;
        let daytime = t < set;
        let from = if daytime { rise } else { set };
        let span = (((if daytime { set } else { rise2 }) - from) / 12.0).max(60_000.0);
        let k = ((t - from) / span).floor().clamp(0.0, 11.0) as usize;
        let index = if daytime { 0 } else { 12 } + k;
        let day_ruler = Self::DAY_RULERS[day.weekday as usize % 7];
        PlanetaryHour {
            index,
            daytime,
            ruler: (day_ruler + index) % 7,
            day_ruler,
            weekday: day.weekday,
            frac: ((t - from - k as f64 * span) / span).clamp(0.0, 1.0),
            start_ms: (from + k as f64 * span).round() as i64,
            end_ms: (from + (k + 1) as f64 * span).round() as i64,
            rise_ms: ev.rise_ms,
            set_ms: ev.set_ms,
            next_rise_ms: rise2.round() as i64,
        }
    }

    pub const fn ruler_of(day_ruler: usize, index: usize) -> usize {
        (day_ruler + index) % 7
    }

    pub fn hour_name(h: &PlanetaryHour) -> String {
        format!(
            "the {} hour of the {}",
            Self::ORDINALS[h.index % 12],
            if h.daytime { "day" } else { "night" }
        )
    }

    pub fn moon_at(date: DateTime) -> GrimoireMoon {
        let m = Sky::moon(date);
        GrimoireMoon {
            age: m.age,
            illum: m.illum,
            waxing: m.waxing,
            name: Sky::phase_name(&m),
        }
    }

    pub fn witching(date: DateTime) -> String {
        if date.hour == 0 {
            return "It is the witching hour".to_string();
        }
        let next_midnight = DateTime::from_local(
            date.year,
            date.month,
            date.day,
            0,
            0,
            0,
            date.utc_offset_mins,
        )
        .add_days(1);
        let mins = ((next_midnight.unix_ms - date.unix_ms) as f64 / 60_000.0).ceil() as i64;
        let h = mins / 60;
        let m = mins % 60;
        if h > 0 {
            format!("The witching hour strikes in {h} h {m} m")
        } else {
            format!("The witching hour strikes in {m} m")
        }
    }

    pub fn date(d: DateTime) -> String {
        format!(
            "{}, the {} of {}",
            d.weekday_name(),
            Clocks::ordinal(d.day),
            d.month_name()
        )
    }

    pub fn user_name() -> String {
        current_username("magus")
    }

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }
}

// ── Xian (`modules/lock/themes/xianxia/Xian.qml`) ────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shichen {
    pub zh: String,
    pub en: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealmTier {
    pub from: u32,
    pub to: u32,
    pub zh: &'static str,
    pub en: &'static str,
    pub layered: bool,
    pub open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CultivationRealm {
    pub zh: &'static str,
    pub en: &'static str,
    pub stage_zh: String,
    pub stage_en: String,
}

pub struct Xian;

impl Xian {
    pub const DIGITS: [&'static str; 10] = ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    pub const BRANCHES: [&'static str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
    pub const ANIMALS: [&'static str; 12] = [
        "Rat", "Ox", "Tiger", "Rabbit", "Dragon", "Snake",
        "Horse", "Goat", "Monkey", "Rooster", "Dog", "Pig",
    ];

    pub const REALMS: [RealmTier; 10] = [
        RealmTier { from: 1,  to: 9,       zh: "练气", en: "Qi Refining",              layered: true,  open: false },
        RealmTier { from: 10, to: 12,      zh: "筑基", en: "Foundation Establishment", layered: false, open: false },
        RealmTier { from: 13, to: 15,      zh: "金丹", en: "Golden Core",              layered: false, open: false },
        RealmTier { from: 16, to: 18,      zh: "元婴", en: "Nascent Soul",             layered: false, open: false },
        RealmTier { from: 19, to: 21,      zh: "化神", en: "Spirit Transformation",    layered: false, open: false },
        RealmTier { from: 22, to: 24,      zh: "炼虚", en: "Void Refinement",          layered: false, open: false },
        RealmTier { from: 25, to: 27,      zh: "合体", en: "Body Integration",         layered: false, open: false },
        RealmTier { from: 28, to: 30,      zh: "大乘", en: "Great Vehicle",            layered: false, open: false },
        RealmTier { from: 31, to: 39,      zh: "渡劫", en: "Tribulation",              layered: true,  open: false },
        RealmTier { from: 40, to: 100_000, zh: "真仙", en: "True Immortal",            layered: false, open: true },
    ];

    pub fn numeral(n: u32) -> String {
        if n < 10 {
            return Self::DIGITS[n as usize].to_string();
        }
        if n < 20 {
            let ones = if n % 10 != 0 { Self::DIGITS[(n % 10) as usize] } else { "" };
            return format!("十{ones}");
        }
        let tens = Self::DIGITS[((n / 10) as usize).min(9)];
        let ones = if n % 10 != 0 { Self::DIGITS[(n % 10) as usize] } else { "" };
        format!("{tens}十{ones}")
    }

    pub fn chinese_date(d: DateTime) -> String {
        format!("{}月{}日", Self::numeral(d.month), Self::numeral(d.day))
    }

    pub fn shichen(d: DateTime) -> Shichen {
        let i = ((d.hour + 1) % 24 / 2) as usize;
        Shichen {
            zh: format!("{}时", Self::BRANCHES[i]),
            en: format!("Hour of the {}", Self::ANIMALS[i]),
        }
    }

    pub fn realm(level: u32) -> CultivationRealm {
        let r = Self::REALMS
            .iter()
            .find(|x| level >= x.from && level <= x.to)
            .unwrap_or(&Self::REALMS[Self::REALMS.len() - 1]);
        let i = level.saturating_sub(r.from) as usize;
        if r.layered {
            CultivationRealm {
                zh: r.zh,
                en: r.en,
                stage_zh: format!("第{}层", Self::numeral(i as u32 + 1)),
                stage_en: format!("Layer {}", i + 1),
            }
        } else if r.open {
            CultivationRealm {
                zh: r.zh,
                en: r.en,
                stage_zh: String::new(),
                stage_en: String::new(),
            }
        } else {
            const STAGES: [(&str, &str); 3] = [("初期", "Early"), ("中期", "Middle"), ("后期", "Late")];
            let st = STAGES[i.min(2)];
            CultivationRealm {
                zh: r.zh,
                en: r.en,
                stage_zh: st.0.to_string(),
                stage_en: st.1.to_string(),
            }
        }
    }
}

// ── Neon (`modules/lock/themes/cyberpunk/Neon.qml`) ──────────────────────────

pub struct Neon;

impl Neon {
    pub const WEEKDAYS: [&'static str; 7] = [
        "日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日",
    ];

    pub const CODES: [&'static str; 6] = ["1C", "55", "BD", "E9", "7A", "FF"];

    pub fn shift(d: DateTime) -> &'static str {
        let h = d.hour;
        if h < 5 {
            "DEAD HOURS"
        } else if h < 9 {
            "MORNING SHIFT"
        } else if h < 17 {
            "DAY CYCLE"
        } else if h < 21 {
            "PRIME TIME"
        } else {
            "NIGHT SHIFT"
        }
    }

    pub fn code(i: usize, seed: f64) -> &'static str {
        let h = ((i + 1) as f64 * 12.9898 + seed * 78.233).sin() * 43_758.5453;
        let idx = ((h - h.floor()) * Self::CODES.len() as f64).floor() as usize;
        Self::CODES[idx % Self::CODES.len()]
    }
}

// ── Wabi (`modules/lock/themes/wabisabi/Wabi.qml`) ────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SekkiTerm {
    pub ja: &'static str,
    pub en: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicroSeason {
    pub ja: &'static str,
    pub en: &'static str,
    pub sekki: SekkiTerm,
    pub index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WabiGrade {
    pub ja: String,
    pub en: String,
}

pub struct Wabi;

impl Wabi {
    pub const DIGITS: [&'static str; 10] = ["〇", "一", "二", "三", "四", "五", "六", "七", "八", "九"];

    pub const MONTHS: [(&'static str, &'static str); 12] = [
        ("睦月", "Mutsuki"),
        ("如月", "Kisaragi"),
        ("弥生", "Yayoi"),
        ("卯月", "Uzuki"),
        ("皐月", "Satsuki"),
        ("水無月", "Minazuki"),
        ("文月", "Fumizuki"),
        ("葉月", "Hazuki"),
        ("長月", "Nagatsuki"),
        ("神無月", "Kannazuki"),
        ("霜月", "Shimotsuki"),
        ("師走", "Shiwasu"),
    ];

    pub const WEEKDAYS: [&'static str; 7] = [
        "日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日",
    ];

    pub const SEKKI: [SekkiTerm; 24] = [
        SekkiTerm { ja: "立春", en: "Spring begins" },
        SekkiTerm { ja: "雨水", en: "Rain water" },
        SekkiTerm { ja: "啓蟄", en: "Insects awaken" },
        SekkiTerm { ja: "春分", en: "Spring equinox" },
        SekkiTerm { ja: "清明", en: "Pure and clear" },
        SekkiTerm { ja: "穀雨", en: "Grain rain" },
        SekkiTerm { ja: "立夏", en: "Summer begins" },
        SekkiTerm { ja: "小満", en: "Lesser ripening" },
        SekkiTerm { ja: "芒種", en: "Grain in ear" },
        SekkiTerm { ja: "夏至", en: "Summer solstice" },
        SekkiTerm { ja: "小暑", en: "Lesser heat" },
        SekkiTerm { ja: "大暑", en: "Greater heat" },
        SekkiTerm { ja: "立秋", en: "Autumn begins" },
        SekkiTerm { ja: "処暑", en: "Heat retreats" },
        SekkiTerm { ja: "白露", en: "White dew" },
        SekkiTerm { ja: "秋分", en: "Autumn equinox" },
        SekkiTerm { ja: "寒露", en: "Cold dew" },
        SekkiTerm { ja: "霜降", en: "Frost falls" },
        SekkiTerm { ja: "立冬", en: "Winter begins" },
        SekkiTerm { ja: "小雪", en: "Lesser snow" },
        SekkiTerm { ja: "大雪", en: "Greater snow" },
        SekkiTerm { ja: "冬至", en: "Winter solstice" },
        SekkiTerm { ja: "小寒", en: "Lesser cold" },
        SekkiTerm { ja: "大寒", en: "Greater cold" },
    ];

    pub const KO: [(u32, u32, &'static str, &'static str); 72] = [
        (2, 4, "東風解凍", "East wind melts the ice"),
        (2, 9, "黄鶯睍睆", "Bush warblers sing in the mountains"),
        (2, 14, "魚上氷", "Fish rise from the ice"),
        (2, 19, "土脉潤起", "Rain moistens the soil"),
        (2, 24, "霞始靆", "Mist starts to linger"),
        (3, 1, "草木萌動", "Grass sprouts, trees bud"),
        (3, 6, "蟄虫啓戸", "Hibernating insects surface"),
        (3, 11, "桃始笑", "First peach blossoms"),
        (3, 16, "菜虫化蝶", "Caterpillars become butterflies"),
        (3, 21, "雀始巣", "Sparrows start to nest"),
        (3, 26, "桜始開", "First cherry blossoms"),
        (3, 31, "雷乃発声", "Distant thunder"),
        (4, 5, "玄鳥至", "Swallows return"),
        (4, 10, "鴻雁北", "Wild geese fly north"),
        (4, 15, "虹始見", "First rainbows"),
        (4, 20, "葭始生", "First reeds sprout"),
        (4, 25, "霜止出苗", "Last frost, rice seedlings grow"),
        (4, 30, "牡丹華", "Peonies bloom"),
        (5, 5, "蛙始鳴", "Frogs start singing"),
        (5, 10, "蚯蚓出", "Worms surface"),
        (5, 15, "竹笋生", "Bamboo shoots sprout"),
        (5, 21, "蚕起食桑", "Silkworms feast on mulberry leaves"),
        (5, 26, "紅花栄", "Safflowers bloom"),
        (5, 31, "麦秋至", "Wheat ripens"),
        (6, 6, "蟷螂生", "Praying mantises hatch"),
        (6, 11, "腐草為螢", "Rotten grass becomes fireflies"),
        (6, 16, "梅子黄", "Plums turn yellow"),
        (6, 21, "乃東枯", "Self-heal withers"),
        (6, 27, "菖蒲華", "Irises bloom"),
        (7, 2, "半夏生", "Crow-dipper sprouts"),
        (7, 7, "温風至", "Warm winds blow"),
        (7, 12, "蓮始開", "First lotus blossoms"),
        (7, 17, "鷹乃学習", "Hawks learn to fly"),
        (7, 23, "桐始結花", "Paulownia trees bear seeds"),
        (7, 29, "土潤溽暑", "Earth is damp, air is humid"),
        (8, 3, "大雨時行", "Great rains sometimes fall"),
        (8, 8, "涼風至", "Cool winds blow"),
        (8, 13, "寒蝉鳴", "Evening cicadas sing"),
        (8, 18, "蒙霧升降", "Thick fog descends"),
        (8, 23, "綿柎開", "Cotton flowers bloom"),
        (8, 28, "天地始粛", "Heat starts to die down"),
        (9, 2, "禾乃登", "Rice ripens"),
        (9, 8, "草露白", "Dew glistens white on grass"),
        (9, 13, "鶺鴒鳴", "Wagtails sing"),
        (9, 18, "玄鳥去", "Swallows leave"),
        (9, 23, "雷乃収声", "Thunder ceases"),
        (9, 28, "蟄虫坏戸", "Insects hole up underground"),
        (10, 3, "水始涸", "Farmers drain the fields"),
        (10, 8, "鴻雁来", "Wild geese return"),
        (10, 13, "菊花開", "Chrysanthemums bloom"),
        (10, 18, "蟋蟀在戸", "Crickets chirp by the door"),
        (10, 23, "霜始降", "First frost"),
        (10, 28, "霎時施", "Light rains sometimes fall"),
        (11, 2, "楓蔦黄", "Maple leaves and ivy turn yellow"),
        (11, 7, "山茶始開", "Camellias bloom"),
        (11, 12, "地始凍", "The land starts to freeze"),
        (11, 17, "金盞香", "Daffodils bloom"),
        (11, 22, "虹蔵不見", "Rainbows hide"),
        (11, 27, "朔風払葉", "North wind strips the leaves"),
        (12, 2, "橘始黄", "Tachibana citrus turns yellow"),
        (12, 7, "閉塞成冬", "Cold sets in, winter begins"),
        (12, 12, "熊蟄穴", "Bears start hibernating"),
        (12, 16, "鱖魚群", "Salmon gather and swim upstream"),
        (12, 21, "乃東生", "Self-heal sprouts"),
        (12, 26, "麋角解", "Deer shed their antlers"),
        (12, 31, "雪下出麦", "Wheat sprouts under the snow"),
        (1, 5, "芹乃栄", "Parsley flourishes"),
        (1, 10, "水泉動", "Springs thaw"),
        (1, 15, "雉始雊", "Pheasants start to call"),
        (1, 20, "款冬華", "Butterburs bud"),
        (1, 25, "水沢腹堅", "Ice thickens on the streams"),
        (1, 30, "鶏始乳", "Hens start laying eggs"),
    ];

    pub fn numeral(n: u32) -> String {
        if n < 10 {
            return Self::DIGITS[n as usize].to_string();
        }
        if n < 20 {
            let ones = if n % 10 != 0 { Self::DIGITS[(n % 10) as usize] } else { "" };
            return format!("十{ones}");
        }
        if n < 100 {
            let ones = if n % 10 != 0 { Self::DIGITS[(n % 10) as usize] } else { "" };
            return format!("{}十{ones}", Self::DIGITS[(n / 10) as usize]);
        }
        n.to_string()
    }

    pub fn era_year(d: DateTime) -> String {
        let reiwa = d.civil_days() >= days_from_civil(2019, 5, 1);
        let n = (d.year - if reiwa { 2018 } else { 1988 }).max(1) as u32;
        format!(
            "{}{}年",
            if reiwa { "令和" } else { "平成" },
            if n == 1 { "元".to_string() } else { Self::numeral(n) }
        )
    }

    pub fn date(d: DateTime) -> String {
        format!(
            "{}{}日",
            Self::MONTHS[(d.month.saturating_sub(1) as usize) % 12].0,
            Self::numeral(d.day)
        )
    }

    /// `0` spring, `1` summer, `2` autumn, `3` winter.
    pub fn season(d: DateTime) -> usize {
        (((d.month - 1 + 10) % 12) / 3) as usize
    }

    pub fn season72(d: DateTime) -> MicroSeason {
        let at = d.month * 32 + d.day;
        let mut best: Option<usize> = None;
        let mut best_at = 0u32;
        let mut last = 0usize;
        let mut last_at = 0u32;
        for (i, &(m, day, _, _)) in Self::KO.iter().enumerate() {
            let k = m * 32 + day;
            if k <= at && (best.is_none() || k > best_at) {
                best = Some(i);
                best_at = k;
            }
            if k > last_at {
                last = i;
                last_at = k;
            }
        }
        let i = best.unwrap_or(last);
        MicroSeason {
            ja: Self::KO[i].2,
            en: Self::KO[i].3,
            sekki: Self::SEKKI[i / 3],
            index: i,
        }
    }

    pub fn grade(level: u32) -> WabiGrade {
        if level < 10 {
            let k = 10 - level;
            WabiGrade {
                ja: format!("{}級", Self::numeral(k)),
                en: format!("{} kyū", Clocks::ordinal(k)),
            }
        } else if level == 10 {
            WabiGrade {
                ja: "初段".to_string(),
                en: "Shodan".to_string(),
            }
        } else if level < 20 {
            let d = level - 9;
            WabiGrade {
                ja: format!("{}段", Self::numeral(d)),
                en: format!("{} dan", Clocks::ordinal(d)),
            }
        } else if level < 30 {
            WabiGrade {
                ja: "師範".to_string(),
                en: "Shihan, master".to_string(),
            }
        } else if level < 40 {
            WabiGrade {
                ja: "名人".to_string(),
                en: "Meijin, virtuoso".to_string(),
            }
        } else {
            WabiGrade {
                ja: "宗匠".to_string(),
                en: "Sōshō, grand master".to_string(),
            }
        }
    }
}

// ── Deco (`modules/lock/themes/artdeco/Deco.qml`) ────────────────────────────

pub struct Deco;

impl Deco {
    pub const FLOORS: [(u32, &'static str); 11] = [
        (1, "LOBBY"),
        (3, "MEZZANINE"),
        (5, "GRAND BALLROOM"),
        (8, "SUPPER CLUB"),
        (12, "EXECUTIVE SUITES"),
        (16, "BOARDROOM"),
        (20, "SKY LOUNGE"),
        (25, "PENTHOUSE"),
        (30, "OBSERVATION DECK"),
        (40, "THE SPIRE"),
        (50, "THE MOORING MAST"),
    ];

    pub fn floor_name(level: u32) -> &'static str {
        let mut name = Self::FLOORS[0].1;
        for &(min_lvl, floor) in &Self::FLOORS {
            if level >= min_lvl {
                name = floor;
            }
        }
        name
    }

    pub fn hour(d: DateTime) -> &'static str {
        let h = d.hour;
        if h < 6 {
            "AFTER HOURS"
        } else if h < 10 {
            "MORNING RUSH"
        } else if h < 12 {
            "COFFEE SERVICE"
        } else if h < 15 {
            "LUNCHEON"
        } else if h < 17 {
            "TEA DANCE"
        } else if h < 19 {
            "COCKTAIL HOUR"
        } else if h < 23 {
            "DINNER & DANCING"
        } else {
            "AFTER HOURS"
        }
    }

    pub fn date(d: DateTime) -> String {
        format!(
            "{}  ·  {} {}  ·  {}",
            d.weekday_name().to_uppercase(),
            d.day,
            d.month_name().to_uppercase(),
            d.year
        )
    }
}

// ── Gothic (`modules/lock/themes/gothic/Gothic.qml`) ──────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanonicalHour {
    pub en: &'static str,
    pub la: &'static str,
    pub gloss: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiturgicalSeason {
    pub en: &'static str,
    pub la: &'static str,
}

pub struct Gothic;

impl Gothic {
    pub const HOURS: [CanonicalHour; 8] = [
        CanonicalHour { en: "Matins",   la: "Matutinum",    gloss: "the night office" },
        CanonicalHour { en: "Lauds",    la: "Laudes",       gloss: "praise at dawn" },
        CanonicalHour { en: "Prime",    la: "Prima",        gloss: "the first hour" },
        CanonicalHour { en: "Terce",    la: "Tertia",       gloss: "the third hour" },
        CanonicalHour { en: "Sext",     la: "Sexta",        gloss: "the sixth hour" },
        CanonicalHour { en: "None",     la: "Nona",         gloss: "the ninth hour" },
        CanonicalHour { en: "Vespers",  la: "Vesperae",     gloss: "the evening office" },
        CanonicalHour { en: "Compline", la: "Completorium", gloss: "the close of day" },
    ];

    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "Quarryman"),
        (3, "Apprentice"),
        (5, "Rough Mason"),
        (8, "Journeyman"),
        (12, "Setter"),
        (16, "Carver"),
        (20, "Master Mason"),
        (25, "Master Carver"),
        (30, "Warden of the Lodge"),
        (40, "Master of the Works"),
        (50, "Master Builder"),
    ];

    pub fn canonical_hour(d: DateTime) -> CanonicalHour {
        Self::HOURS[(d.hour / 3) as usize % 8]
    }

    /// Anonymous Gregorian Easter algorithm, returning `(month 1..=12, day 1..=31)`.
    pub fn easter_ymd(y: i32) -> (u32, u32) {
        let a = y % 19;
        let b = y.div_euclid(100);
        let c = y % 100;
        let d = b.div_euclid(4);
        let e = b % 4;
        let f = (b + 8).div_euclid(25);
        let g = (b - f + 1).div_euclid(3);
        let h = (19 * a + b - d - g + 15) % 30;
        let i = c.div_euclid(4);
        let k = c % 4;
        let l = (32 + 2 * e + 2 * i - h - k) % 7;
        let m = (a + 11 * h + 22 * l).div_euclid(451);
        let month = (h + l - 7 * m + 114).div_euclid(31) as u32;
        let day = ((h + l - 7 * m + 114) % 31) as u32 + 1;
        (month, day)
    }

    pub fn easter_days(y: i32) -> i64 {
        let (m, d) = Self::easter_ymd(y);
        days_from_civil(y, m, d)
    }

    pub fn advent_days(y: i32) -> i64 {
        let xmas = days_from_civil(y, 12, 25);
        let xmas_wd = (xmas + 4).rem_euclid(7);
        xmas - (if xmas_wd == 0 { 7 } else { xmas_wd }) - 21
    }

    pub fn season(now: DateTime) -> LiturgicalSeason {
        let d = now.civil_days();
        let y = now.year;
        let e = Self::easter_days(y);
        let adv = Self::advent_days(y);
        let xmas = days_from_civil(y, 12, 25);
        let epiphany = days_from_civil(y, 1, 6);
        let ash = e - 46;
        let palm = e - 7;
        let pentecost = e + 49;

        if d >= adv && d < xmas {
            LiturgicalSeason { en: "Advent", la: "Tempus Adventus" }
        } else if d >= xmas || d < epiphany {
            LiturgicalSeason { en: "Christmastide", la: "Tempus Nativitatis" }
        } else if d >= ash && d < palm {
            LiturgicalSeason { en: "Lent", la: "Tempus Quadragesimae" }
        } else if d >= palm && d < e {
            LiturgicalSeason { en: "Holy Week", la: "Hebdomada Sancta" }
        } else if d >= e && d <= pentecost {
            LiturgicalSeason { en: "Eastertide", la: "Tempus Paschale" }
        } else {
            LiturgicalSeason { en: "Ordinary Time", la: "Tempus per annum" }
        }
    }

    pub fn date(d: DateTime) -> String {
        format!(
            "{}, the {} of {}",
            d.weekday_name(),
            Clocks::ordinal(d.day),
            d.month_name()
        )
    }

    pub fn year(d: DateTime) -> String {
        format!("Anno Domini {}", Clocks::roman(d.year.max(0) as u32))
    }

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }
}

// ── Press / Broadsheet (`modules/lock/themes/newspaper/Press.qml`) ───────────

pub struct Press;

impl Press {
    pub const CAREERS: [(u32, &'static str); 11] = [
        (1, "Copy Runner"),
        (3, "Cub Reporter"),
        (5, "Stringer"),
        (8, "Staff Writer"),
        (12, "Correspondent"),
        (16, "Columnist"),
        (20, "Desk Editor"),
        (25, "Managing Editor"),
        (30, "Editor-in-Chief"),
        (40, "Publisher"),
        (50, "Press Baron"),
    ];

    pub fn paper_name(user: &str) -> String {
        let u = if user.trim().is_empty() { "Desktop" } else { user.trim() };
        format!("The Daily {}", capitalize(u))
    }

    pub fn dateline(d: DateTime) -> String {
        format!(
            "{}, {} {}, {}",
            d.weekday_name().to_uppercase(),
            d.month_name().to_uppercase(),
            d.day,
            d.year
        )
    }

    pub fn volume(d: DateTime) -> String {
        format!("VOL. {}", Clocks::roman((d.year - 1969).max(1) as u32))
    }

    pub fn number(d: DateTime) -> String {
        let days = d.civil_days() - days_from_civil(1970, 1, 1) + 1;
        format!("No. {}", format_us_int(days))
    }

    pub fn edition(d: DateTime) -> &'static str {
        let h = d.hour;
        if h < 5 {
            "LATE CITY FINAL"
        } else if h < 11 {
            "MORNING EDITION"
        } else if h < 15 {
            "NOON EDITION"
        } else if h < 19 {
            "AFTERNOON EDITION"
        } else if h < 23 {
            "EVENING EDITION"
        } else {
            "LATE CITY FINAL"
        }
    }

    pub fn career(level: u32) -> &'static str {
        let mut name = Self::CAREERS[0].1;
        for &(min_lvl, r) in &Self::CAREERS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }

    pub fn count(n: f64) -> String {
        format_us_int(n.round() as i64)
    }

    pub fn time(d: DateTime) -> String {
        let h12 = (d.hour + 11) % 12 + 1;
        let ampm = if d.hour < 12 { "a.m." } else { "p.m." };
        format!("{h12}:{:02} {ampm}", d.minute)
    }
}

// ── Waste (`modules/lock/themes/wasteland/Waste.qml`) ────────────────────────

pub struct Waste;

impl Waste {
    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "STRAGGLER"),
        (3, "SCAVENGER"),
        (5, "DRIFTER"),
        (8, "SURVIVOR"),
        (12, "TINKERER"),
        (16, "TRACKER"),
        (20, "ROAD WARDEN"),
        (25, "RANGER"),
        (30, "WARLORD"),
        (40, "WASTELAND LEGEND"),
        (50, "THE LAST ONE STANDING"),
    ];

    pub fn watch(d: DateTime) -> &'static str {
        let h = d.hour;
        if h < 5 {
            "NIGHT WATCH"
        } else if h < 8 {
            "DAWN PATROL"
        } else if h < 12 {
            "SCAVENGING HOURS"
        } else if h < 16 {
            "HIGH SUN · STAY IN THE SHADE"
        } else if h < 19 {
            "DUST HOUR"
        } else if h < 22 {
            "DUSK · BAR THE DOORS"
        } else {
            "NIGHT WATCH"
        }
    }

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }

    pub fn count(n: f64) -> String {
        format_us_int(n.round() as i64)
    }
}

// ── Deep / Abyss (`modules/lock/themes/abyss/Deep.qml`) ─────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OceanZone {
    pub floor: f64,
    pub name: &'static str,
    pub latin: &'static str,
}

pub struct Deep;

impl Deep {
    pub const DEEPEST: f64 = 10_994.0;
    pub const PERISCOPE: f64 = 18.0;

    pub const ZONES: [OceanZone; 5] = [
        OceanZone { floor: 200.0,   name: "Sunlight Zone", latin: "Epipelagic" },
        OceanZone { floor: 1000.0,  name: "Twilight Zone", latin: "Mesopelagic" },
        OceanZone { floor: 4000.0,  name: "Midnight Zone", latin: "Bathypelagic" },
        OceanZone { floor: 6000.0,  name: "The Abyss",     latin: "Abyssopelagic" },
        OceanZone { floor: 1e9,     name: "The Trenches",  latin: "Hadal" },
    ];

    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "Landlubber"),
        (3, "Deckhand"),
        (5, "Able Seaman"),
        (8, "Sonar Operator"),
        (12, "Helmsman"),
        (16, "Diving Officer"),
        (20, "Navigator"),
        (25, "Chief of the Boat"),
        (30, "Executive Officer"),
        (40, "Captain"),
        (50, "Admiral of the Deep"),
    ];

    pub fn count(n: f64) -> String {
        format_us_int(n.round() as i64)
    }

    pub fn depth_at(d: DateTime) -> f64 {
        let h = d.hour as f64 + d.minute as f64 / 60.0;
        Self::PERISCOPE + (Self::DEEPEST - Self::PERISCOPE) * ((h - 12.0).abs() / 12.0).powi(4)
    }

    pub fn shade(m: f64) -> f64 {
        (1.0 + m.max(0.0) / 50.0).ln() / (1.0 + Self::DEEPEST / 50.0).ln()
    }

    pub fn zone_at(m: f64) -> OceanZone {
        for z in Self::ZONES {
            if m < z.floor {
                return z;
            }
        }
        Self::ZONES[Self::ZONES.len() - 1]
    }

    pub fn temperature(m: f64) -> f64 {
        2.0 + 24.0 * (-m / 260.0).exp()
    }

    pub fn pressure(m: f64) -> f64 {
        1.0 + m / 10.06
    }

    pub fn metres(m: f64) -> String {
        format!("{} m", Self::count(m))
    }

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }
}

// ── War / Siege (`modules/lock/themes/siege/War.qml`) ────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiegeWatch {
    pub name: &'static str,
    pub deed: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiegeSeason {
    pub name: &'static str,
    pub deed: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnightMuster {
    pub name: &'static str,
    pub field: &'static str,
    pub ordinary: u8,
    pub tincture: &'static str,
}

pub struct War;

impl War {
    pub const WATCHES: [SiegeWatch; 8] = [
        SiegeWatch { name: "The middle watch", deed: "sentries walk the walls" },
        SiegeWatch { name: "The dawn watch",   deed: "the garrison stands to before first light" },
        SiegeWatch { name: "The muster",       deed: "the host is called to arms" },
        SiegeWatch { name: "The advance",      deed: "banners forward" },
        SiegeWatch { name: "The assault",      deed: "ladders against the walls" },
        SiegeWatch { name: "The rally",        deed: "the knights rally to the standard" },
        SiegeWatch { name: "The campfires",    deed: "the wounded are tended" },
        SiegeWatch { name: "The first watch",  deed: "beacons burn on the towers" },
    ];

    pub const PAINTS: [(&'static str, &'static str); 8] = [
        ("gules", "#b3261e"),
        ("azure", "#26489a"),
        ("vert", "#2e7a3e"),
        ("purpure", "#6b3a86"),
        ("sable", "#1d1b1c"),
        ("tenné", "#b5622a"),
        ("or", "#e3b24a"),
        ("argent", "#e4e6e6"),
    ];

    pub const KNIGHTS: [KnightMuster; 12] = [
        KnightMuster { name: "Sir Gawain",   field: "gules",   ordinary: 0, tincture: "or" },
        KnightMuster { name: "Sir Galahad",  field: "argent",  ordinary: 5, tincture: "gules" },
        KnightMuster { name: "Sir Lancelot", field: "argent",  ordinary: 2, tincture: "gules" },
        KnightMuster { name: "Sir Percival", field: "purpure", ordinary: 5, tincture: "or" },
        KnightMuster { name: "Sir Tristan",  field: "vert",    ordinary: 3, tincture: "or" },
        KnightMuster { name: "Sir Kay",      field: "azure",   ordinary: 4, tincture: "argent" },
        KnightMuster { name: "Sir Bedivere", field: "azure",   ordinary: 1, tincture: "or" },
        KnightMuster { name: "Sir Gareth",   field: "sable",   ordinary: 6, tincture: "argent" },
        KnightMuster { name: "Sir Bors",     field: "gules",   ordinary: 7, tincture: "argent" },
        KnightMuster { name: "Sir Lamorak",  field: "tenné",   ordinary: 3, tincture: "argent" },
        KnightMuster { name: "Sir Gaheris",  field: "or",      ordinary: 1, tincture: "azure" },
        KnightMuster { name: "Sir Ywain",    field: "or",      ordinary: 2, tincture: "sable" },
    ];

    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "Levy"),
        (3, "Bowman"),
        (5, "Man-at-arms"),
        (8, "Serjeant"),
        (12, "Squire"),
        (16, "Knight"),
        (20, "Knight banneret"),
        (25, "Castellan"),
        (30, "Marshal"),
        (40, "Constable"),
        (50, "Warlord"),
    ];

    pub fn paint_hex(name: &str) -> &'static str {
        Self::PAINTS
            .iter()
            .find(|p| p.0 == name)
            .map(|p| p.1)
            .unwrap_or("#b3261e")
    }

    pub fn hold_name() -> String {
        let host = current_hostname("");
        if !host.is_empty() {
            capitalize(&host)
        } else {
            capitalize(&Heraldry::user_name())
        }
    }

    pub fn watch(d: DateTime) -> SiegeWatch {
        Self::WATCHES[(d.hour / 3) as usize % 8]
    }

    pub fn siege_day(d: DateTime) -> u32 {
        Clocks::day_of_year(d)
    }

    pub fn season(d: DateTime) -> SiegeSeason {
        let m = d.month - 1;
        if m >= 10 || m <= 1 {
            SiegeSeason {
                name: "Winter quarters",
                deed: "the armies sit out the winter",
            }
        } else if m <= 3 {
            SiegeSeason {
                name: "The spring muster",
                deed: "vassals are called up for their forty days",
            }
        } else if m <= 7 {
            SiegeSeason {
                name: "The campaigning season",
                deed: "the roads are dry and the war is on",
            }
        } else {
            SiegeSeason {
                name: "The harvest",
                deed: "the levies go home to bring it in",
            }
        }
    }

    pub fn truce(d: DateTime) -> bool {
        let s = Gothic::season(d).en;
        if matches!(s, "Advent" | "Christmastide" | "Lent" | "Holy Week") {
            return true;
        }
        let day = d.weekday;
        let h = d.hour;
        (day == 3 && h >= 18) || day == 4 || day == 5 || day == 6 || day == 0 || (day == 1 && h < 6)
    }

    pub fn truce_line(d: DateTime) -> &'static str {
        if Self::truce(d) {
            "The Truce of God holds"
        } else {
            "A day of war"
        }
    }

    pub fn date(d: DateTime) -> String {
        Gothic::date(d)
    }

    pub fn year(d: DateTime) -> String {
        Gothic::year(d)
    }

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }
}

// ── Shinobi / Sekiro (`modules/lock/themes/sekiro/Shinobi.qml`) ──────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AshinaStretch {
    pub area: &'static str,
    pub idol: &'static str,
    pub deed: &'static str,
    pub foe: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SekiroSeason {
    pub name: &'static str,
    pub line: &'static str,
    pub kanji: &'static str,
    pub fall: u8,
}

pub struct Shinobi;

impl Shinobi {
    pub const MOTTO: &'static str = "Hesitation is defeat.";
    pub const DEATH: &'static str = "死";
    pub const EXECUTION: &'static str = "忍殺";
    pub const RESURRECTION: &'static str = "回生";
    pub const PERIL: &'static str = "危";
    pub const IDOL_KANJI: &'static str = "鬼仏";
    pub const WOLF_KANJI: &'static str = "隻狼";

    pub const STRETCHES: [AshinaStretch; 12] = [
        AshinaStretch { area: "Ashina Depths",           idol: "Hidden Forest",               deed: "the mist hides the way",                  foe: "Headless Ape" },
        AshinaStretch { area: "Mibu Village",            idol: "Wedding Cave Door",           deed: "the villagers tend crops no one can see", foe: "Corrupted Monk" },
        AshinaStretch { area: "Dilapidated Temple",      idol: "Dilapidated Temple",          deed: "the Sculptor carves by the fire",         foe: "Demon of Hatred" },
        AshinaStretch { area: "Ashina Outskirts",        idol: "Outskirts Wall – Stairway",   deed: "the soldiers stand to on the walls",      foe: "Gyoubu Masataka Oniwa" },
        AshinaStretch { area: "Ashina Castle",           idol: "Ashina Castle Gate",          deed: "the gate opens on the day",               foe: "Genichiro Ashina" },
        AshinaStretch { area: "Ashina Castle",           idol: "Upper Tower – Ashina Dojo",   deed: "swordsmen drill in the dojo",             foe: "Emma, the Gentle Blade" },
        AshinaStretch { area: "Senpou Temple, Mt. Kongo", idol: "Main Hall",                  deed: "the monks seek the waters of life",       foe: "Folding Screen Monkeys" },
        AshinaStretch { area: "Sunken Valley",           idol: "Gun Fort",                    deed: "musketeers watch the cliffs",             foe: "Guardian Ape" },
        AshinaStretch { area: "Ashina Castle",           idol: "Castle Tower Lookout",        deed: "the sun goes down behind the keep",       foe: "Great Shinobi Owl" },
        AshinaStretch { area: "Hirata Estate",           idol: "Bamboo Thicket Slope",        deed: "the estate burns, in a memory",           foe: "Lady Butterfly" },
        AshinaStretch { area: "Fountainhead Palace",     idol: "Flower Viewing Stage",        deed: "petals fall in the divine realm",         foe: "Divine Dragon" },
        AshinaStretch { area: "Ashina Reservoir",        idol: "Ashina Reservoir",            deed: "the Sword Saint waits in the silver grass", foe: "Isshin, the Sword Saint" },
    ];

    pub const RANKS: [(u32, &'static str); 11] = [
        (1, "Nameless orphan"),
        (3, "Wolf"),
        (5, "Shinobi"),
        (8, "Nightjar"),
        (12, "Lone Shadow"),
        (16, "Sekiro"),
        (20, "Ashina Elite"),
        (25, "One of the Seven Spears"),
        (30, "Great Shinobi"),
        (40, "Sword Saint"),
        (50, "Shura"),
    ];

    pub fn posture_color(v: f32) -> Rgba {
        let g = Rgba::from_rgb_u8(0xe6, 0xb2, 0x3c);
        let o = Rgba::from_rgb_u8(0xee, 0x7a, 0x24);
        let r = Rgba::from_rgb_u8(0xe8, 0x45, 0x2c);
        let a = ((v - 0.45) / 0.4).clamp(0.0, 1.0);
        let b = ((v - 0.9) / 0.1).clamp(0.0, 1.0);
        g.lerp(o, a).lerp(r, b)
    }

    pub fn user_name() -> String {
        current_username("wolf")
    }

    pub fn hold_name() -> String {
        let host = current_hostname("");
        if !host.is_empty() {
            capitalize(&host)
        } else {
            capitalize(&Self::user_name())
        }
    }

    pub fn stretch(d: DateTime) -> AshinaStretch {
        Self::STRETCHES[(d.hour / 2) as usize % 12]
    }

    pub fn place(s: &AshinaStretch) -> String {
        if s.idol == s.area {
            s.area.to_string()
        } else {
            format!("{}  ·  {}", s.area, s.idol)
        }
    }

    pub fn season(d: DateTime) -> SekiroSeason {
        let m = d.month - 1;
        if (2..=4).contains(&m) {
            SekiroSeason {
                name: "Sakura season",
                line: "petals fall at the Fountainhead",
                kanji: "桜",
                fall: 0,
            }
        } else if (5..=7).contains(&m) {
            SekiroSeason {
                name: "Green summer",
                line: "fireflies over the Sunken Valley",
                kanji: "蛍",
                fall: 1,
            }
        } else if (8..=10).contains(&m) {
            SekiroSeason {
                name: "Momiji season",
                line: "the maples of Ashina burn red",
                kanji: "紅葉",
                fall: 2,
            }
        } else {
            SekiroSeason {
                name: "Snow on Ashina",
                line: "snow lies on the castle roofs",
                kanji: "雪",
                fall: 3,
            }
        }
    }

    pub fn date(d: DateTime) -> String {
        Gothic::date(d)
    }

    pub fn rank(level: u32) -> &'static str {
        let mut name = Self::RANKS[0].1;
        for &(min_lvl, r) in &Self::RANKS {
            if level >= min_lvl {
                name = r;
            }
        }
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datetime_civil_roundtrip_and_clocks() {
        let dt = DateTime::from_local(2026, 9, 27, 14, 30, 0, 330);
        assert_eq!(dt.year, 2026);
        assert_eq!(dt.month, 9);
        assert_eq!(dt.day, 27);
        assert_eq!(dt.hour, 14);
        assert_eq!(dt.minute, 30);
        assert_eq!(dt.weekday, 0); // Sunday
        assert_eq!(Clocks::roman(2026), "MMXXVI");
        assert_eq!(Clocks::ordinal(1), "1st");
        assert_eq!(Clocks::ordinal(11), "11th");
        assert_eq!(Clocks::ordinal(22), "22nd");
        assert_eq!(Clocks::day_of_year(DateTime::from_utc(2026, 3, 1, 0, 0, 0)), 60);
        let _ = DateTime::now_local();
    }

    #[test]
    fn heraldry_fnv1a_and_coat_of_arms() {
        // Exact FNV-1a test vector
        assert_eq!(Heraldry::hash(""), 2_166_136_261);
        assert_eq!(Heraldry::hash("foobar"), 0xbf9c_f968);
        let arms = Heraldry::arms_for("knight", Rgba::from_hex("#2266cc").unwrap());
        assert!(arms.blazon.starts_with("Azure"));
        assert!(!arms.motto.is_empty());
        let current = Heraldry::arms_for_current_user(Rgba::from_hex("#cc3322").unwrap());
        assert!(!current.blazon.is_empty());
    }

    #[test]
    fn sky_astronomy_j2000_sun_moon_planets_and_catalog() {
        assert_eq!(Sky::SITES.len(), 65);
        assert_eq!(Sky::STARS.len(), 176);
        assert_eq!(Sky::FIGURES.len(), 30);

        // Every star key referenced by a constellation figure must exist in STARS.
        for fig in &Sky::FIGURES {
            for &(a, b) in fig.lines {
                assert!(Sky::star_by_key(a).is_some(), "missing star {a} in {}", fig.name);
                assert!(Sky::star_by_key(b).is_some(), "missing star {b} in {}", fig.name);
            }
        }

        // J2000.0 epoch: 2000-01-01 12:00 UTC -> JD 2451545.0
        let j2000 = DateTime::from_utc(2000, 1, 1, 12, 0, 0);
        assert!((Sky::jd(j2000) - 2_451_545.0).abs() < 1e-9);
        assert!((Sky::gmst(j2000) - 280.46061837).abs() < 1e-6);

        // Sun in January should be in Capricorn (lon ~ 280 deg)
        let sun = Sky::sun(j2000);
        assert!(sun.lon > 278.0 && sun.lon < 283.0);
        assert_eq!(Sky::sign_of(sun.lon).0, "Capricorn");

        let moon = Sky::moon(j2000);
        assert!(moon.age >= 0.0 && moon.age < 29.6);
        assert!(moon.illum >= 0.0 && moon.illum <= 1.0);

        let planets = Sky::planets(j2000);
        assert_eq!(planets[0].key, "mercury");
        assert_eq!(planets[4].key, "saturn");

        let jaipur = Sky::site_for_zone("India Standard Time", 330);
        assert_eq!(jaipur.name, "Jantar Mantar, Jaipur");
        assert!(!Sky::culminating(j2000, &jaipur).is_empty());

        // Fallback meridian for unknown zone
        let unknown = Sky::site_for_zone("Custom/Unknown", 330);
        assert_eq!(unknown.name, "your meridian");
        assert!((unknown.lon - 82.5).abs() < 1e-6);
    }

    #[test]
    fn hex_before_sunrise_uses_previous_magical_day() {
        let london = Sky::site_for_zone("Europe/London", 0);
        // 02:00 on Monday 2026-09-28 is before sunrise -> still Sunday night!
        let pre_dawn = DateTime::from_utc(2026, 9, 28, 2, 0, 0);
        let h = Hex::hour_at(pre_dawn, &london);
        assert!(!h.daytime);
        assert_eq!(h.weekday, 0); // Sunday
        assert_eq!(h.day_ruler, 3); // Sun
        assert!(h.index >= 12);
    }

    #[test]
    fn windows_tz_and_heraldry_chief_blazon() {
        let offset = local_utc_offset_mins();
        assert!((-720..=840).contains(&offset));
        // Find a username whose FNV-1a seed hits `ordinary = chief` (index 6 mod 7).
        let chief_user = (0..200)
            .map(|i| format!("user{i}"))
            .find(|u| Heraldry::hash(u) as usize % 7 == 6)
            .expect("chief user seed");
        let arms = Heraldry::arms_for(&chief_user, Rgba::from_hex("#22aa44").unwrap());
        assert_eq!(arms.ordinary_name, "chief");
        assert!(arms.blazon.contains("on a chief argent"));
    }

    #[test]
    fn deva_panchang_muhurta_prahar_and_ratnas() {
        let jaipur = Sky::site_for_zone("Asia/Kolkata", 330);
        let dt = DateTime::from_local(2026, 9, 27, 10, 45, 0, 330);
        let p = Deva::panchang(dt, &jaipur);
        assert!((1..=30).contains(&p.tithi));
        assert!(p.sunrise_ms < p.sunset_ms);
        assert_eq!(Deva::numerals("10:45"), "१०:४५");
        assert_eq!(Deva::count(123_456.0), "1,23,456");
        let m = Deva::muhurta(dt, &jaipur);
        assert!(m.index < 15);
        assert_eq!(Deva::prahar(dt).raga, "Bilawal");
        assert_eq!(Deva::RATNAS.len(), 12);
        assert_eq!(Deva::rank(20), "Rishi");
    }

    #[test]
    fn hex_planetary_hours_and_witching() {
        let london = Sky::site_for_zone("Europe/London", 0);
        // Sunday noon -> Day ruler = Sun (3)
        let sunday_noon = DateTime::from_utc(2026, 9, 27, 12, 0, 0);
        let h = Hex::hour_at(sunday_noon, &london);
        assert!(h.daytime);
        assert_eq!(h.day_ruler, 3);
        assert!(h.index < 12);
        assert_eq!(Hex::ruler_of(3, 0), 3);
        assert_eq!(Hex::witching(DateTime::from_utc(2026, 9, 27, 0, 30, 0)), "It is the witching hour");
        assert_eq!(Hex::witching(DateTime::from_utc(2026, 9, 27, 23, 15, 0)), "The witching hour strikes in 45 m");
        assert_eq!(Hex::rank(50), "Lich");
    }

    #[test]
    fn theme_calendars_ranks_and_helpers() {
        let d = DateTime::from_utc(2026, 9, 27, 14, 10, 0);
        // Xianxia
        assert_eq!(Xian::chinese_date(d), "九月二十七日");
        assert_eq!(Xian::shichen(d).zh, "未时");
        assert_eq!(Xian::realm(5).stage_en, "Layer 5");
        assert_eq!(Xian::realm(14).stage_en, "Middle");

        // Wabisabi
        assert_eq!(Wabi::KO.len(), 72);
        assert_eq!(Wabi::era_year(d), "令和八年");
        assert_eq!(Wabi::season72(DateTime::from_utc(2026, 1, 2, 0, 0, 0)).ja, "雪下出麦");
        assert_eq!(Wabi::grade(10).en, "Shodan");

        // Deco
        assert_eq!(Deco::floor_name(25), "PENTHOUSE");
        assert_eq!(Deco::hour(d), "LUNCHEON");

        // Gothic & War
        assert_eq!(Gothic::easter_ymd(2026), (4, 5));
        assert_eq!(Gothic::season(DateTime::from_utc(2026, 4, 5, 12, 0, 0)).en, "Eastertide");
        assert_eq!(Gothic::year(d), "Anno Domini MMXXVI");
        assert!(War::truce(d)); // Sunday
        assert_eq!(War::KNIGHTS.len(), 12);

        // Press, Waste, Deep, Sekiro
        assert_eq!(Press::paper_name("igris"), "The Daily Igris");
        assert_eq!(Press::time(DateTime::from_utc(2026, 9, 27, 21, 41, 0)), "9:41 p.m.");
        assert_eq!(Waste::watch(d), "HIGH SUN · STAY IN THE SHADE");
        assert_eq!(Deep::zone_at(Deep::depth_at(DateTime::from_utc(2026, 9, 27, 12, 0, 0))).name, "Sunlight Zone");
        assert_eq!(Deep::zone_at(Deep::depth_at(DateTime::from_utc(2026, 9, 27, 0, 0, 0))).name, "The Trenches");
        assert_eq!(Shinobi::season(d).fall, 2);
        assert_eq!(Shinobi::rank(40), "Sword Saint");
        assert_eq!(Neon::shift(d), "DAY CYCLE");
    }
}
