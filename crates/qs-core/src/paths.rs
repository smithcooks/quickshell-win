//! Standard Windows 10 paths and first-launch seeding from bundled defaults.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub fonts_dir: PathBuf,
    pub wallpapers_dir: PathBuf,
    pub avatars_dir: PathBuf,
    pub screenshots_dir: PathBuf,
    pub recordings_dir: PathBuf,
    pub assets_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"));
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Roaming"));
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"));

        let pictures = home.join("Pictures");
        let videos = home.join("Videos");

        let config_dir = appdata.join("quickshell-win");
        let data_dir = local.join("quickshell-win").join("data");
        let cache_dir = local.join("quickshell-win").join("cache");
        let fonts_dir = local.join("quickshell-win").join("fonts");

        let assets_dir = find_assets_dir();

        Self {
            config_dir,
            data_dir,
            cache_dir,
            fonts_dir,
            wallpapers_dir: pictures.join("wallpapers"),
            avatars_dir: pictures.join("avatars"),
            screenshots_dir: std::env::var_os("SCREENSHOT_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| pictures.join("Screenshots")),
            recordings_dir: std::env::var_os("RECORDING_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| videos.join("recordings")),
            assets_dir,
        }
    }

    pub fn ensure_all(&self) -> std::io::Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.cache_dir,
            &self.fonts_dir,
            &self.wallpapers_dir,
            &self.avatars_dir,
            &self.screenshots_dir,
            &self.recordings_dir,
            &self.config_dir.join("colors"),
            &self.config_dir.join("config"),
            &self.cache_dir.join("screenshots"),
            &self.cache_dir.join("clip-drag"),
            &self.cache_dir.join("icons"),
            &self.data_dir.join("manga").join("downloads"),
            &self.data_dir.join("novel").join("downloads"),
        ] {
            fs::create_dir_all(dir)?;
        }
        self.seed_defaults();
        Ok(())
    }

    fn seed_defaults(&self) {
        let defaults_dir = self.assets_dir.join("defaults");
        if !defaults_dir.is_dir() {
            return;
        }
        copy_missing_recursive(&defaults_dir, &self.config_dir);
    }

    pub fn expand_tilde(&self, raw: &str) -> PathBuf {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
            let home = std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"));
            home.join(rest)
        } else {
            PathBuf::from(trimmed)
        }
    }

    pub fn colors_file(&self) -> PathBuf {
        self.config_dir.join("colors").join("Colors.json")
    }

    pub fn current_wallpaper_pointer(&self) -> PathBuf {
        self.cache_dir.join("current_wallpaper.txt")
    }

    pub fn current_avatar_pointer(&self) -> PathBuf {
        self.cache_dir.join("current_avatar.txt")
    }
}

fn find_assets_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let beside = parent.join("assets");
            if beside.is_dir() {
                return beside;
            }
            // Cargo workspace `target/{debug,release}/qs-win.exe` -> ../../assets
            if let Some(repo) = parent.parent().and_then(|p| p.parent()) {
                let candidate = repo.join("assets");
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }
    let cwd = PathBuf::from("assets");
    if cwd.is_dir() {
        return cwd;
    }
    PathBuf::from(r"C:\Users\smith\Documents\quickshell-win\assets")
}

fn copy_missing_recursive(src: &Path, dst: &Path) {
    let Ok(entries) = fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            let _ = fs::create_dir_all(&target);
            copy_missing_recursive(&p, &target);
        } else if !target.exists() {
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(&p, &target);
        }
    }
}

/// Writes `bytes` atomically via a sibling `.tmp` file then rename/replace.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}
