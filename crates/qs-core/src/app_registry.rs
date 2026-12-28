//! Windows Application Registry (Start Menu `.lnk`, UWP `Shell:AppsFolder`, PATH apps),
//! exact scoring search, Dewey Decimal / Cutter cataloguing, and usage weighting.

use crate::config::{load_json_or_default, save_json};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppAction {
    pub id: String,
    pub name: String,
    pub exec: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub exec: String,
    pub workdir: String,
    pub icon_path: String,
    pub generic_name: String,
    pub comment: String,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    pub terminal: bool,
    pub actions: Vec<AppAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppUsage {
    pub counts: HashMap<String, u32>,
    pub last: HashMap<String, u64>,
}

impl AppUsage {
    pub fn load(path: &Path) -> Self {
        load_json_or_default(path)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        save_json(path, self)
    }

    pub fn record_launch(&mut self, app_id: &str) {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        *self.counts.entry(app_id.to_string()).or_insert(0) += 1;
        self.last.insert(app_id.to_string(), now_ms);
    }

    pub fn count(&self, app_id: &str) -> u32 {
        self.counts.get(app_id).copied().unwrap_or(0)
    }

    pub fn last_ms(&self, app_id: &str) -> Option<u64> {
        self.last.get(app_id).copied()
    }

    /// Exact usage boost `_lift(app)` from `AppRegistry.qml`.
    pub fn lift(&self, app_id: &str) -> f32 {
        let c = self.count(app_id) as f32;
        let base = (40.0 * (1.0 + c).log2()).min(160.0);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let recent = self
            .last
            .get(app_id)
            .is_some_and(|&t| now_ms.saturating_sub(t) <= 86_400_000);
        base + if recent { 25.0 } else { 0.0 }
    }
}

pub struct AppRegistry {
    pub apps: Vec<AppEntry>,
    pub usage: AppUsage,
}

impl AppRegistry {
    pub fn new(apps: Vec<AppEntry>, usage: AppUsage) -> Self {
        Self { apps, usage }
    }

    /// Scans Windows Start Menu folders (`.lnk`, `.url`, `.exe`) + common dev tools.
    pub fn scan_windows(usage: AppUsage) -> Self {
        let mut seen_names = HashSet::new();
        let mut apps = Vec::new();

        let mut dirs = Vec::new();
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(
                PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            );
        }
        if let Some(progdata) = std::env::var_os("ProgramData") {
            dirs.push(
                PathBuf::from(progdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            );
        }

        for root in dirs {
            collect_shortcuts(&root, &mut seen_names, &mut apps);
        }

        // Built-in Windows power tools & common terminal apps
        for (id, name, exec, generic, term) in [
            ("win-cmd", "Command Prompt", "cmd.exe", "Terminal", true),
            ("win-ps", "Windows PowerShell", "powershell.exe", "Terminal", true),
            ("win-notepad", "Notepad", "notepad.exe", "Text Editor", false),
            ("win-calc", "Calculator", "calc.exe", "Calculator", false),
            ("win-explorer", "File Explorer", "explorer.exe", "File Manager", false),
            ("win-taskmgr", "Task Manager", "taskmgr.exe", "System Monitor", false),
            ("win-settings", "Windows Settings", "ms-settings:", "System Settings", false),
            ("win-control", "Control Panel", "control.exe", "Settings", false),
            ("win-snip", "Snipping Tool", "SnippingTool.exe", "Screenshot", false),
            ("win-paint", "Paint", "mspaint.exe", "Graphics", false),
        ] {
            let key = name.to_ascii_lowercase();
            if seen_names.insert(key) {
                apps.push(AppEntry {
                    id: id.into(),
                    name: name.into(),
                    exec: exec.into(),
                    workdir: String::new(),
                    icon_path: exec.into(),
                    generic_name: generic.into(),
                    comment: String::new(),
                    keywords: vec![generic.to_ascii_lowercase()],
                    categories: vec![if term { "System".into() } else { "Utility".into() }],
                    terminal: term,
                    actions: Vec::new(),
                });
            }
        }

        apps.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        Self { apps, usage }
    }

    pub fn search(&self, query: &str) -> Vec<&AppEntry> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            let mut all: Vec<(&AppEntry, f32)> = self
                .apps
                .iter()
                .map(|a| (a, self.usage.lift(&a.id)))
                .collect();
            all.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.0.name.to_ascii_lowercase().cmp(&b.0.name.to_ascii_lowercase()))
            });
            return all.into_iter().map(|(a, _)| a).collect();
        }

        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut scored = Vec::new();

        for app in &self.apps {
            let mut total_score = 0.0f32;
            let mut matched_all = true;

            for term in &terms {
                let ts = score_term(app, term);
                if ts <= 0.0 {
                    matched_all = false;
                    break;
                }
                total_score += ts;
            }
            if matched_all {
                total_score += self.usage.lift(&app.id);
                scored.push((app, total_score));
            }
        }

        scored.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.name.to_ascii_lowercase().cmp(&b.0.name.to_ascii_lowercase()))
        });
        scored.into_iter().map(|(a, _)| a).collect()
    }
}

fn collect_shortcuts(dir: &Path, seen: &mut HashSet<String>, out: &mut Vec<AppEntry>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_shortcuts(&p, seen, out);
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "lnk" && ext != "exe" && ext != "url" {
            continue;
        }
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .trim();
        if stem.is_empty() {
            continue;
        }
        let lower = stem.to_ascii_lowercase();
        if lower.contains("uninstall") || lower.contains("readme") || lower.contains("help") {
            continue;
        }
        if !seen.insert(lower.clone()) {
            continue;
        }
        let category = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Utility")
            .to_string();
        let path_str = p.to_string_lossy().to_string();
        let terminal = lower.contains("prompt")
            || lower.contains("powershell")
            || lower.contains("terminal")
            || lower.contains("bash");
        out.push(AppEntry {
            id: path_str.clone(),
            name: stem.to_string(),
            exec: path_str.clone(),
            workdir: String::new(),
            icon_path: path_str,
            generic_name: category.clone(),
            comment: String::new(),
            keywords: stem
                .split_whitespace()
                .map(|w| w.to_ascii_lowercase())
                .collect(),
            categories: vec![category],
            terminal,
            actions: Vec::new(),
        });
    }
}

/// Exact scoring weights ported from `AppRegistry.qml`.
fn score_term(app: &AppEntry, t: &str) -> f32 {
    let name = app.name.to_ascii_lowercase();
    if name == t {
        return 1000.0;
    }
    if name.starts_with(t) {
        return 900.0 - name.len() as f32;
    }
    for (i, w) in name.split(|c: char| !c.is_alphanumeric()).enumerate() {
        if i > 0 && !w.is_empty() && w.starts_with(t) {
            return 700.0 - (i as f32) * 10.0;
        }
    }
    if t.len() > 1 {
        let initials: String = name
            .split(|c: char| !c.is_alphanumeric())
            .filter_map(|w| w.chars().next())
            .collect();
        if initials.starts_with(t) {
            return 650.0;
        }
    }
    if let Some(at) = name.find(t) {
        if at > 0 {
            return 500.0 - at as f32;
        }
    }
    if !app.generic_name.is_empty() && app.generic_name.to_ascii_lowercase().contains(t) {
        return 400.0;
    }
    if app
        .keywords
        .iter()
        .any(|k| k.to_ascii_lowercase().starts_with(t))
    {
        return 380.0;
    }
    let exec_base = Path::new(&app.exec)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&app.exec)
        .to_ascii_lowercase();
    if exec_base.contains(t) || app.id.to_ascii_lowercase().contains(t) {
        return 300.0;
    }
    if t.len() > 2 && app.comment.to_ascii_lowercase().contains(t) {
        return 200.0;
    }
    if t.len() >= 2 {
        if let Some((first, last)) = subsequence_span(&name, t) {
            let spread = last - first + 1;
            if spread <= t.len() * 3 {
                return (120.0 - spread as f32 * 4.0 - first as f32).max(1.0);
            }
        }
    }
    0.0
}

fn subsequence_span(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let mut n_iter = needle.chars();
    let mut cur = n_iter.next()?;
    let mut first = None;
    for (idx, ch) in haystack.chars().enumerate() {
        if ch == cur {
            if first.is_none() {
                first = Some(idx);
            }
            if let Some(next) = n_iter.next() {
                cur = next;
            } else {
                return first.map(|f| (f, idx));
            }
        }
    }
    None
}

/// Dewey call number mapping matching `LauncherCatalogue.qml`.
pub fn dewey_call_number(app: &AppEntry) -> String {
    let cats: String = app.categories.join(" ").to_ascii_lowercase();
    let class = if cats.contains("development") || cats.contains("ide") {
        "005"
    } else if cats.contains("network") || cats.contains("internet") || cats.contains("browser") {
        "004"
    } else if cats.contains("system") || cats.contains("admin") {
        "005.4"
    } else if cats.contains("graphics") || cats.contains("art") {
        "700"
    } else if cats.contains("audio") || cats.contains("video") || cats.contains("multimedia") {
        "780"
    } else if cats.contains("game") {
        "794"
    } else if cats.contains("office") || cats.contains("document") {
        "650"
    } else if cats.contains("education") || cats.contains("science") {
        "500"
    } else {
        "000"
    };
    let cutter = cutter_code(&app.name);
    format!("{class} {cutter}")
}

pub fn cutter_code(name: &str) -> String {
    let letters: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase();
    if letters.is_empty() {
        "APP".into()
    } else {
        letters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_exact_over_prefix_and_subsequence() {
        let apps = vec![
            AppEntry {
                id: "1".into(),
                name: "Visual Studio Code".into(),
                exec: "code.exe".into(),
                workdir: String::new(),
                icon_path: String::new(),
                generic_name: "Text Editor".into(),
                comment: String::new(),
                keywords: vec!["editor".into()],
                categories: vec!["Development".into()],
                terminal: false,
                actions: vec![],
            },
            AppEntry {
                id: "2".into(),
                name: "Code".into(),
                exec: "code.exe".into(),
                workdir: String::new(),
                icon_path: String::new(),
                generic_name: String::new(),
                comment: String::new(),
                keywords: vec![],
                categories: vec![],
                terminal: false,
                actions: vec![],
            },
        ];
        let reg = AppRegistry::new(apps, AppUsage::default());
        let res = reg.search("code");
        assert_eq!(res[0].id, "2");
        assert_eq!(res[1].id, "1");
        assert_eq!(dewey_call_number(res[1]), "005 VIS");
    }
}
