//! Bar Pet (Mochi) companion state, affection/mood engine, reminders, tricks, and
//! recursive-descent scientific expression parser (`=expr` / bare arithmetic).

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PetSpecies {
    Cat,
    Fox,
    Bunny,
}

impl Default for PetSpecies {
    fn default() -> Self {
        Self::Cat
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetTrick {
    pub label: String,
    pub command: String,
    pub icon: String,
    pub terminal: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetReminder {
    pub id: String,
    pub text: String,
    pub due_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PetState {
    pub name: String,
    pub species: PetSpecies,
    pub fur: String,
    pub chatty: u8,
    pub roam: String,
    pub shown: bool,
    pub sleep_at_night: bool,
    pub affection: u32,
    pub last_fed_ms: u64,
    pub last_greeting: String,
    pub seeded: bool,
    pub tricks: Vec<PetTrick>,
    pub recent: Vec<String>,
    pub reminders: Vec<PetReminder>,
    #[serde(skip)]
    pub happy_until_ms: u64,
    #[serde(skip)]
    pub last_pat_ms: u64,
    #[serde(skip)]
    pub last_play_ms: u64,
    #[serde(skip)]
    pub energy: f32,
    #[serde(skip)]
    pub asleep: bool,
}

impl Default for PetState {
    fn default() -> Self {
        Self {
            name: "Mochi".into(),
            species: PetSpecies::Cat,
            fur: "natural".into(),
            chatty: 1,
            roam: "bar".into(),
            shown: true,
            sleep_at_night: true,
            affection: 12,
            last_fed_ms: now_ms(),
            last_greeting: String::new(),
            seeded: true,
            tricks: default_tricks(),
            recent: Vec::new(),
            reminders: Vec::new(),
            happy_until_ms: 0,
            last_pat_ms: 0,
            last_play_ms: 0,
            energy: 0.85,
            asleep: false,
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn default_tricks() -> Vec<PetTrick> {
    vec![
        PetTrick {
            label: "Terminal".into(),
            command: "powershell.exe".into(),
            icon: "terminal".into(),
            terminal: false,
        },
        PetTrick {
            label: "Files".into(),
            command: "explorer.exe".into(),
            icon: "folder".into(),
            terminal: false,
        },
        PetTrick {
            label: "Screenshot".into(),
            command: "qs ipc call screenshot last".into(),
            icon: "screenshot_monitor".into(),
            terminal: false,
        },
        PetTrick {
            label: "Wallpapers".into(),
            command: "qs ipc call wallpaper toggle".into(),
            icon: "wallpaper".into(),
            terminal: false,
        },
        PetTrick {
            label: "Control".into(),
            command: "qs ipc call controlCenter changeVisible".into(),
            icon: "tune".into(),
            terminal: false,
        },
        PetTrick {
            label: "Clipboard".into(),
            command: "qs ipc call clipboardManager changeVisible".into(),
            icon: "content_paste".into(),
            terminal: false,
        },
        PetTrick {
            label: "Notepad".into(),
            command: "qs ipc call notepad toggle".into(),
            icon: "sticky_note_2".into(),
            terminal: false,
        },
        PetTrick {
            label: "Themes".into(),
            command: "qs ipc call themes desktop".into(),
            icon: "palette".into(),
            terminal: false,
        },
        PetTrick {
            label: "Lock".into(),
            command: "qs ipc call lockscreen lock".into(),
            icon: "lock".into(),
            terminal: false,
        },
        PetTrick {
            label: "Customizer".into(),
            command: "qs ipc call customizer toggle".into(),
            icon: "menu_book".into(),
            terminal: false,
        },
    ]
}

impl PetState {
    pub fn level(&self) -> u32 {
        ((self.affection as f32 / 6.0).sqrt().floor() as u32) + 1
    }

    pub fn bond_title(&self) -> &'static str {
        const BONDS: [&str; 10] = [
            "stranger",
            "acquaintance",
            "chum",
            "pal",
            "buddy",
            "companion",
            "confidant",
            "kindred",
            "devoted",
            "soulmate",
        ];
        let idx = ((self.level().saturating_sub(1)) as usize).min(BONDS.len() - 1);
        BONDS[idx]
    }

    pub fn mood(&self, hour_24: u32, idle_hours: f32) -> &'static str {
        let now = now_ms();
        if self.asleep {
            return "asleep";
        }
        if self.happy_until_ms > now {
            return "happy";
        }
        let hrs_since_fed = (now.saturating_sub(self.last_fed_ms)) as f32 / 3_600_000.0;
        if hrs_since_fed > 8.0 {
            return "hungry";
        }
        let is_night = hour_24 >= 23 || hour_24 < 6;
        if self.energy < 0.3 || (is_night && self.sleep_at_night) {
            return "sleepy";
        }
        if idle_hours > 3.0 {
            return "bored";
        }
        "content"
    }

    pub fn pat(&mut self) -> bool {
        let now = now_ms();
        if now.saturating_sub(self.last_pat_ms) < 2500 {
            return false;
        }
        self.last_pat_ms = now;
        self.affection += 1;
        self.happy_until_ms = now + 120_000;
        self.asleep = false;
        true
    }

    pub fn feed(&mut self) -> bool {
        let now = now_ms();
        if now.saturating_sub(self.last_fed_ms) < 5_400_000 {
            return false;
        }
        self.last_fed_ms = now;
        self.affection += 3;
        self.energy = (self.energy + 0.2).min(1.0);
        self.happy_until_ms = now + 300_000;
        self.asleep = false;
        true
    }

    pub fn play(&mut self) -> bool {
        let now = now_ms();
        if now.saturating_sub(self.last_play_ms) < 30_000 || self.energy < 0.25 {
            return false;
        }
        self.last_play_ms = now;
        self.affection += 2;
        self.energy = (self.energy - 0.12).max(0.0);
        self.happy_until_ms = now + 180_000;
        self.asleep = false;
        true
    }

    pub fn nap(&mut self) {
        self.asleep = true;
    }

    pub fn wake(&mut self) {
        self.asleep = false;
    }

    pub fn push_recent(&mut self, label: String) {
        self.recent.retain(|x| x != &label);
        self.recent.insert(0, label);
        self.recent.truncate(6);
    }

    pub fn add_reminder(&mut self, text: String, delay_secs: u64) {
        let due = now_ms() + delay_secs * 1000;
        let id = format!("rem-{due}");
        self.reminders.push(PetReminder { id, text, due_ms: due });
    }
}

/// Safe recursive-descent mathematical expression evaluator (`+ - * / % ^`, `pi`, `e`,
/// `sqrt/sin/cos/tan/log/ln/abs/round/floor/ceil/exp`).
pub fn eval_math(expr: &str) -> Result<f64, String> {
    let mut p = Parser::new(expr);
    let val = p.parse_expr()?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(format!("Unexpected trailing input at byte {}", p.pos));
    }
    if val.is_finite() {
        Ok(val)
    } else {
        Err("Result is undefined".into())
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            if op == b'+' || op == b'-' {
                self.pos += 1;
                let rhs = self.parse_term()?;
                lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_power()?;
        while let Some(op) = self.peek() {
            if op == b'*' || op == b'/' || op == b'%' {
                self.pos += 1;
                let rhs = self.parse_power()?;
                lhs = match op {
                    b'*' => lhs * rhs,
                    b'/' => lhs / rhs,
                    _ => lhs % rhs,
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self) -> Result<f64, String> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        match self.bytes.get(self.pos).copied() {
            Some(b'(') => {
                self.pos += 1;
                let v = self.parse_expr()?;
                self.skip_ws();
                if self.bytes.get(self.pos).copied() != Some(b')') {
                    return Err("Missing ')'".into());
                }
                self.pos += 1;
                Ok(v)
            }
            Some(c) if c.is_ascii_digit() || c == b'.' => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'.')
                {
                    self.pos += 1;
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "Invalid UTF-8".to_string())?;
                s.parse::<f64>().map_err(|_| format!("Invalid number: {s}"))
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let start = self.pos;
                while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphabetic() {
                    self.pos += 1;
                }
                let ident = std::str::from_utf8(&self.bytes[start..self.pos])
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ident == "pi" {
                    return Ok(std::f64::consts::PI);
                }
                if ident == "e" {
                    return Ok(std::f64::consts::E);
                }
                self.skip_ws();
                if self.bytes.get(self.pos).copied() != Some(b'(') {
                    return Err(format!("Unknown identifier: {ident}"));
                }
                self.pos += 1;
                let arg = self.parse_expr()?;
                self.skip_ws();
                if self.bytes.get(self.pos).copied() != Some(b')') {
                    return Err("Missing ')' after function argument".into());
                }
                self.pos += 1;
                match ident.as_str() {
                    "sqrt" => Ok(arg.sqrt()),
                    "sin" => Ok(arg.sin()),
                    "cos" => Ok(arg.cos()),
                    "tan" => Ok(arg.tan()),
                    "log" => Ok(arg.log10()),
                    "ln" => Ok(arg.ln()),
                    "abs" => Ok(arg.abs()),
                    "round" => Ok(arg.round()),
                    "floor" => Ok(arg.floor()),
                    "ceil" => Ok(arg.ceil()),
                    "exp" => Ok(arg.exp()),
                    _ => Err(format!("Unknown function: {ident}")),
                }
            }
            _ => Err("Expected number or expression".into()),
        }
    }
}

/// Parses `"remind in 10m tea"` or `"in 2 hours stretch"` -> `(delay_secs, text)`.
pub fn parse_reminder(input: &str) -> Option<(u64, String)> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("remind me in ")
        .or_else(|| lower.strip_prefix("remind in "))
        .or_else(|| lower.strip_prefix("in "))?;
    let orig_offset = trimmed.len() - rest.len();
    let mut parts = trimmed[orig_offset..].splitn(2, char::is_whitespace);
    let dur_tok = parts.next()?.trim();
    let mut text = parts.next().unwrap_or("").trim().to_string();

    let (num_str, unit) = if let Some(s) = dur_tok.strip_suffix('s') {
        (s, 1u64)
    } else if let Some(s) = dur_tok.strip_suffix('m') {
        (s, 60u64)
    } else if let Some(s) = dur_tok.strip_suffix('h') {
        (s, 3600u64)
    } else {
        // Handle `"2 hours stretch"`
        let n: u64 = dur_tok.parse().ok()?;
        let mut rest_parts = text.splitn(2, char::is_whitespace);
        let u_word = rest_parts.next().unwrap_or("").to_ascii_lowercase();
        let mult = if u_word.starts_with("sec") {
            1
        } else if u_word.starts_with("min") {
            60
        } else if u_word.starts_with("hour") || u_word.starts_with("hr") {
            3600
        } else {
            return None;
        };
        text = rest_parts.next().unwrap_or("Reminder").trim().to_string();
        return Some((n.saturating_mul(mult).max(1), if text.is_empty() { "Reminder".into() } else { text }));
    };

    let n: u64 = num_str.parse().ok()?;
    Some((
        n.saturating_mul(unit).max(1),
        if text.is_empty() { "Reminder".into() } else { text },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_parser_evaluates_functions_and_precedence() {
        assert!((eval_math("2 + 3 * 4^2").unwrap() - 50.0).abs() < 1e-9);
        assert!((eval_math("sqrt(81) + round(pi)").unwrap() - 12.0).abs() < 1e-9);
    }

    #[test]
    fn reminder_parser_handles_short_and_long_units() {
        let (s1, t1) = parse_reminder("remind in 10m tea").unwrap();
        assert_eq!((s1, t1.as_str()), (600, "tea"));
        let (s2, t2) = parse_reminder("in 2 hours stretch").unwrap();
        assert_eq!((s2, t2.as_str()), (7200, "stretch"));
    }
}
