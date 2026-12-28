//! Data stores for NotesDrawer, Notepad stickies, CalendarNotes, LockStats XP/trophies,
//! Quotes, Emoji (15,573 entries), and Kaomoji (1,206 entries).

use crate::config::{load_json_or_default, save_json};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawerNote {
    pub id: String,
    pub text: String,
    pub subtext: String,
    pub time: u64,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesStore {
    pub notes: Vec<DrawerNote>,
    pub categories: Vec<String>,
    pub category_commands: HashMap<String, String>,
    pub category_keep_open: HashMap<String, bool>,
    pub sort_descending: bool,
}

impl Default for NotesStore {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            categories: vec!["notes".into()],
            category_commands: HashMap::new(),
            category_keep_open: HashMap::new(),
            sort_descending: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StickyNote {
    pub id: String,
    pub text: String,
    pub time: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NotepadStore {
    pub notes: Vec<StickyNote>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarNote {
    pub id: String,
    pub text: String,
    pub time: u64,
    pub repeat: String, // "none" | "yearly"
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CalendarNotesStore {
    /// Keyed by `"YYYY-MM-DD"`.
    pub by_date: HashMap<String, Vec<CalendarNote>>,
}

impl CalendarNotesStore {
    pub fn notes_for(&self, date_key: &str) -> Vec<CalendarNote> {
        let mut out = self.by_date.get(date_key).cloned().unwrap_or_default();
        if date_key.len() >= 10 {
            let mm_dd = &date_key[4..]; // "-MM-DD"
            for (k, list) in &self.by_date {
                if k != date_key && k.ends_with(mm_dd) {
                    for item in list {
                        if item.repeat == "yearly" {
                            out.push(item.clone());
                        }
                    }
                }
            }
        }
        out.sort_by_key(|n| n.time);
        out
    }
}

/// LockScreen XP, ranks, streak multiplier, and 16 achievements matching `LockStats.qml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LockStats {
    pub xp: u64,
    pub unlocks: u32,
    pub streak: u32,
    pub last_unlock_day: String,
    pub best_kps: f32,
    pub achievements: Vec<String>,
}

impl Default for LockStats {
    fn default() -> Self {
        Self {
            xp: 0,
            unlocks: 0,
            streak: 0,
            last_unlock_day: String::new(),
            best_kps: 0.0,
            achievements: Vec::new(),
        }
    }
}

impl LockStats {
    pub fn load(path: &Path) -> Self {
        load_json_or_default(path)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        save_json(path, self)
    }

    pub fn xp_for_level(level: u32) -> u64 {
        let l = level as u64;
        50 * l * l.saturating_sub(1)
    }

    pub fn level(&self) -> u32 {
        let val = 1.0 + (1.0 + 0.08 * (self.xp as f64)).sqrt();
        ((val / 2.0).floor() as u32).max(1)
    }

    pub fn rank_name(&self) -> &'static str {
        let lvl = self.level();
        const RANKS: &[(u32, &str)] = &[
            (50, "MYTHIC"),
            (40, "SOVEREIGN"),
            (30, "GRANDMASTER"),
            (25, "WARDEN"),
            (20, "SENTINEL"),
            (16, "CIPHER"),
            (12, "VANGUARD"),
            (8, "CODEBREAKER"),
            (5, "OPERATOR"),
            (3, "RUNNER"),
            (1, "ROOKIE"),
        ];
        RANKS
            .iter()
            .find(|(min_lvl, _)| lvl >= *min_lvl)
            .map(|(_, name)| *name)
            .unwrap_or("ROOKIE")
    }

    pub fn streak_multiplier(&self) -> f32 {
        1.0 + ((self.streak.saturating_sub(1)).min(10) as f32) * 0.05
    }

    pub fn record_unlock(&mut self, day_key: &str, kps: f32, flawless: bool, rested_secs: u64) -> u64 {
        if self.last_unlock_day != day_key {
            self.streak = self.streak.saturating_add(1);
            self.last_unlock_day = day_key.to_string();
        }
        self.unlocks += 1;
        let mut base = 20u64;
        if flawless {
            base += 10;
        }
        if kps >= 8.0 {
            base += 15;
        } else if kps >= 5.0 {
            base += 8;
        }
        if kps > self.best_kps {
            self.best_kps = kps;
            base += 10;
        }
        if rested_secs >= 7200 {
            base += 30;
        } else if rested_secs >= 1800 {
            base += 12;
        }
        let gained = ((base as f32) * self.streak_multiplier()).round() as u64;
        self.xp += gained;
        gained
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmojiMeta {
    pub name: String,
    pub group: String,
}

#[derive(Debug, Clone)]
pub struct EmojiEntry {
    pub glyph: String,
    pub name: String,
    pub group: String,
}

pub fn load_emojis(path: &Path) -> Vec<EmojiEntry> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, EmojiMeta>>(&text) else {
        return Vec::new();
    };
    let mut out: Vec<EmojiEntry> = map
        .into_iter()
        .map(|(glyph, m)| EmojiEntry {
            glyph,
            name: m.name,
            group: m.group,
        })
        .collect();
    out.sort_by(|a, b| a.group.cmp(&b.group).then_with(|| a.name.cmp(&b.name)));
    out
}

#[derive(Debug, Clone, Deserialize)]
pub struct KaomojiCategory {
    pub name: String,
    pub emoticons: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KaomojiGroup {
    pub name: String,
    pub categories: Vec<KaomojiCategory>,
}

pub fn load_kaomoji(path: &Path) -> Vec<KaomojiGroup> {
    load_json_or_default(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_stats_xp_curve_matches_qml() {
        let mut st = LockStats::default();
        assert_eq!(st.level(), 1);
        assert_eq!(LockStats::xp_for_level(8), 2800);
        st.xp = 3302;
        assert_eq!(st.level(), 8);
        assert_eq!(st.rank_name(), "CODEBREAKER");
    }
}
