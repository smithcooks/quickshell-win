//! Wallhaven API v1 search/download client & Steam Workshop Wallpaper Engine scanner.

use crate::html::{build_query_string, url_encode};
use crate::util::{USER_AGENT, http_agent, read_json_response};
use crate::{ServiceError, ServiceResult};
use qs_core::config::SettingsConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_core::PCWSTR;

const WALLHAVEN_API_BASE: &str = "https://wallhaven.cc/api/v1";
const STEAM_WORKSHOP_API: &str =
    "https://api.steampowered.com/IPublishedFileService/QueryFiles/v1/";
pub const WALLPAPER_ENGINE_APP_ID: u32 = 431960;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WallhavenQuery {
    pub q: String,
    pub categories: String,
    pub purity: String,
    pub sorting: String,
    pub order: String,
    pub top_range: String,
    pub atleast: String,
    pub ratios: String,
    pub colors: String,
    pub seed: String,
    pub page: u32,
    pub api_key: String,
}

impl Default for WallhavenQuery {
    fn default() -> Self {
        Self {
            q: String::new(),
            categories: "111".into(),
            purity: "100".into(),
            sorting: "toplist".into(),
            order: "desc".into(),
            top_range: "1M".into(),
            atleast: String::new(),
            ratios: String::new(),
            colors: String::new(),
            seed: String::new(),
            page: 1,
            api_key: String::new(),
        }
    }
}

impl WallhavenQuery {
    pub fn from_settings(settings: &SettingsConfig) -> Self {
        Self {
            categories: if settings.wallhaven_categories.is_empty() {
                "111".into()
            } else {
                settings.wallhaven_categories.clone()
            },
            purity: if settings.wallhaven_purity.is_empty() {
                "100".into()
            } else {
                settings.wallhaven_purity.clone()
            },
            sorting: if settings.wallhaven_sorting.is_empty() {
                "toplist".into()
            } else {
                settings.wallhaven_sorting.clone()
            },
            order: if settings.wallhaven_order.is_empty() {
                "desc".into()
            } else {
                settings.wallhaven_order.clone()
            },
            top_range: if settings.wallhaven_top_range.is_empty() {
                "1M".into()
            } else {
                settings.wallhaven_top_range.clone()
            },
            atleast: settings.wallhaven_atleast.clone(),
            ratios: settings.wallhaven_ratios.clone(),
            api_key: settings.wallhaven_api_key.clone(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WallhavenThumbs {
    pub large: String,
    pub original: String,
    pub small: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WallhavenWallpaper {
    pub id: String,
    pub url: String,
    pub short_url: String,
    pub views: u64,
    pub favorites: u64,
    pub source: String,
    pub purity: String,
    pub category: String,
    pub dimension_x: u32,
    pub dimension_y: u32,
    pub resolution: String,
    pub ratio: String,
    pub file_size: u64,
    pub file_type: String,
    pub created_at: String,
    pub colors: Vec<String>,
    pub path: String,
    pub thumbs: WallhavenThumbs,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WallhavenMeta {
    pub current_page: u32,
    pub last_page: u32,
    pub per_page: u32,
    pub total: u64,
    pub query: Option<serde_json::Value>,
    pub seed: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WallhavenSearchResponse {
    pub data: Vec<WallhavenWallpaper>,
    pub meta: WallhavenMeta,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub fraction: Option<f32>,
}

/// Builds a Wallhaven API v1 search URL from `query`.
pub fn build_search_url(query: &WallhavenQuery) -> String {
    let page_str = query.page.max(1).to_string();
    let mut params: Vec<(&str, &str)> = Vec::new();
    if !query.q.trim().is_empty() {
        params.push(("q", query.q.trim()));
    }
    if !query.categories.trim().is_empty() {
        params.push(("categories", query.categories.trim()));
    }
    if !query.purity.trim().is_empty() {
        params.push(("purity", query.purity.trim()));
    }
    if !query.sorting.trim().is_empty() {
        params.push(("sorting", query.sorting.trim()));
    }
    if !query.order.trim().is_empty() {
        params.push(("order", query.order.trim()));
    }
    if query.sorting == "toplist" && !query.top_range.trim().is_empty() {
        params.push(("topRange", query.top_range.trim()));
    }
    if !query.atleast.trim().is_empty() {
        params.push(("atleast", query.atleast.trim()));
    }
    if !query.ratios.trim().is_empty() {
        params.push(("ratios", query.ratios.trim()));
    }
    let clean_color = query.colors.trim().trim_start_matches('#');
    if !clean_color.is_empty() {
        params.push(("colors", clean_color));
    }
    if !query.seed.trim().is_empty() {
        params.push(("seed", query.seed.trim()));
    }
    params.push(("page", &page_str));
    if !query.api_key.trim().is_empty() {
        params.push(("apikey", query.api_key.trim()));
    }
    format!("{WALLHAVEN_API_BASE}/search?{}", build_query_string(&params))
}

#[derive(Debug, Clone)]
pub struct WallhavenClient {
    agent: ureq::Agent,
}

impl Default for WallhavenClient {
    fn default() -> Self {
        Self::new()
    }
}

impl WallhavenClient {
    pub fn new() -> Self {
        Self {
            agent: http_agent(20),
        }
    }

    pub fn build_url(&self, query: &WallhavenQuery) -> String {
        build_search_url(query)
    }

    pub fn fetch_page(&self, query: &WallhavenQuery) -> ServiceResult<WallhavenSearchResponse> {
        let url = self.build_url(query);
        let resp = self
            .agent
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("Wallhaven fetch_page: {e}")))?;
        read_json_response(resp, "Wallhaven search")
    }

    /// Validates a Wallhaven API key against `/api/v1/settings`. Returns `Ok(false)` on 401/403 or empty key.
    pub fn validate_api_key(&self, api_key: &str) -> ServiceResult<bool> {
        let key = api_key.trim();
        if key.is_empty() {
            return Ok(false);
        }
        let url = format!("{WALLHAVEN_API_BASE}/settings?apikey={}", url_encode(key));
        let resp = self
            .agent
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("Wallhaven validate_api_key: {e}")))?;
        let status = resp.status().as_u16();
        match status {
            200..=299 => Ok(true),
            401 | 403 => Ok(false),
            _ => Err(ServiceError::Http {
                status,
                message: format!("Wallhaven settings check returned HTTP {status}"),
            }),
        }
    }

    /// Downloads `url` atomically via `<dest_path>.part`, invoking `on_progress` as bytes arrive.
    pub fn download_wallpaper<F>(
        &self,
        url: &str,
        dest_path: &Path,
        mut on_progress: F,
    ) -> ServiceResult<PathBuf>
    where
        F: FnMut(DownloadProgress),
    {
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut part_os = dest_path.as_os_str().to_os_string();
        part_os.push(".part");
        let part_path = PathBuf::from(part_os);

        let result: ServiceResult<()> = (|| {
            let mut resp = self
                .agent
                .get(url)
                .header("User-Agent", USER_AGENT)
                .call()
                .map_err(|e| ServiceError::Network(format!("Wallhaven download: {e}")))?;
            let status = resp.status().as_u16();
            if status >= 400 {
                return Err(ServiceError::Http {
                    status,
                    message: format!("Wallhaven download failed with HTTP {status}"),
                });
            }

            let total_bytes = resp
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|&n| n > 0);

            let mut file = File::create(&part_path)?;
            let mut reader = resp.body_mut().as_reader();
            let mut buf = [0u8; 16 * 1024];
            let mut downloaded = 0u64;

            loop {
                let n = reader
                    .read(&mut buf)
                    .map_err(|e| ServiceError::Network(format!("Wallhaven read chunk: {e}")))?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n])?;
                downloaded += n as u64;
                let fraction = total_bytes.map(|t| (downloaded as f32 / t as f32).clamp(0.0, 1.0));
                on_progress(DownloadProgress {
                    downloaded_bytes: downloaded,
                    total_bytes,
                    fraction,
                });
            }
            file.flush()?;
            file.sync_all()?;
            drop(file);

            if dest_path.exists() {
                let _ = fs::remove_file(dest_path);
            }
            fs::rename(&part_path, dest_path)?;
            Ok(())
        })();

        if let Err(e) = result {
            let _ = fs::remove_file(&part_path);
            return Err(e);
        }
        Ok(dest_path.to_path_buf())
    }

    /// Queries the Steam Web API (`IPublishedFileService/QueryFiles/v1/`) for Wallpaper Engine items.
    pub fn query_workshop_api(
        &self,
        api_key: &str,
        query: &SteamWorkshopQuery,
    ) -> ServiceResult<SteamWorkshopSearchResponse> {
        let url = build_workshop_api_url(api_key, query);
        let resp = self
            .agent
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("Steam Workshop API: {e}")))?;
        let raw: SteamQueryEnvelope = read_json_response(resp, "Steam Workshop QueryFiles")?;
        Ok(SteamWorkshopSearchResponse {
            total: raw.response.total,
            items: raw.response.publishedfiledetails,
        })
    }
}

// ============================================================================
// Steam Workshop / Wallpaper Engine Local & Web API Support
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkshopWallpaper {
    pub published_file_id: String,
    pub title: String,
    pub description: String,
    pub item_type: String,
    pub content_rating: String,
    pub tags: Vec<String>,
    pub folder: PathBuf,
    pub file_path: Option<PathBuf>,
    pub preview_path: Option<PathBuf>,
    pub is_video: bool,
}

impl Default for WorkshopWallpaper {
    fn default() -> Self {
        Self {
            published_file_id: String::new(),
            title: String::new(),
            description: String::new(),
            item_type: String::new(),
            content_rating: String::new(),
            tags: Vec::new(),
            folder: PathBuf::new(),
            file_path: None,
            preview_path: None,
            is_video: false,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ProjectJson {
    title: String,
    description: String,
    #[serde(rename = "type")]
    item_type: String,
    file: String,
    preview: String,
    tags: Vec<String>,
    contentrating: String,
}

/// Parses Steam's `libraryfolders.vdf` text and returns every declared library root path.
pub fn parse_library_folders_vdf(vdf: &str) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    for line in vdf.lines() {
        let trimmed = line.trim();
        let tokens = extract_vdf_quoted_tokens(trimmed);
        if tokens.len() >= 2 && tokens[0].eq_ignore_ascii_case("path") {
            let unescaped = tokens[1].replace("\\\\", "\\");
            if !unescaped.is_empty() {
                libs.push(PathBuf::from(unescaped));
            }
        }
    }
    libs
}

fn extract_vdf_quoted_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    break;
                }
                i += 1;
            }
            tokens.push(line[start..i].to_string());
        }
        i += 1;
    }
    tokens
}

fn read_registry_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let value_w: Vec<u16> = value_name.encode_utf16().chain(Some(0)).collect();
    let mut buf = vec![0u16; 512];
    let mut bytes = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    if status.0 != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    if s.is_empty() { None } else { Some(s) }
}

/// Discovers local Steam library root directories using Windows registry, standard paths, and `libraryfolders.vdf`.
pub fn discover_steam_libraries() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = read_registry_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") {
        roots.push(PathBuf::from(p.replace('/', "\\")));
    }
    if let Some(p) = read_registry_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Valve\Steam",
        "InstallPath",
    ) {
        roots.push(PathBuf::from(p));
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        roots.push(PathBuf::from(pf86).join("Steam"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        roots.push(PathBuf::from(pf).join("Steam"));
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));

    let mut all_libs = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(vdf) = fs::read_to_string(&vdf_path) {
            for lib in parse_library_folders_vdf(&vdf) {
                let norm = lib.to_string_lossy().to_ascii_lowercase();
                if seen.insert(norm) {
                    all_libs.push(lib);
                }
            }
        }
        let norm = root.to_string_lossy().to_ascii_lowercase();
        if seen.insert(norm) {
            all_libs.push(root);
        }
    }
    all_libs
}

/// Scans a Wallpaper Engine workshop directory (`.../431960`) or Steam root for local items.
pub fn scan_local_workshop(extra_roots: &[PathBuf]) -> Vec<WorkshopWallpaper> {
    let mut search_dirs = Vec::new();
    let mut libs = discover_steam_libraries();
    libs.extend(extra_roots.iter().cloned());

    for root in libs {
        if root
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "431960")
        {
            search_dirs.push(root);
        } else if root
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("steamapps"))
        {
            search_dirs.push(root.join("workshop").join("content").join("431960"));
        } else {
            search_dirs.push(
                root.join("steamapps")
                    .join("workshop")
                    .join("content")
                    .join("431960"),
            );
            search_dirs.push(root);
        }
    }

    let mut items = Vec::new();
    let mut seen_ids = HashSet::new();
    for dir in search_dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let item_dir = entry.path();
            if !item_dir.is_dir() {
                continue;
            }
            let Some(item) = parse_workshop_item_dir(&item_dir) else {
                continue;
            };
            if seen_ids.insert(item.published_file_id.clone()) {
                items.push(item);
            }
        }
    }
    items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    items
}

pub fn parse_workshop_item_dir(item_dir: &Path) -> Option<WorkshopWallpaper> {
    let project_path = item_dir.join("project.json");
    let raw = fs::read_to_string(&project_path).ok()?;
    let proj: ProjectJson = serde_json::from_str(&raw).ok()?;
    let id = item_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    if id.is_empty() {
        return None;
    }

    let file_path = (!proj.file.trim().is_empty())
        .then(|| item_dir.join(&proj.file))
        .filter(|p| p.exists());
    let preview_path = (!proj.preview.trim().is_empty())
        .then(|| item_dir.join(&proj.preview))
        .filter(|p| p.exists());

    let is_video = proj.item_type.eq_ignore_ascii_case("video")
        || file_path.as_ref().is_some_and(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "webm" | "mkv" | "mov" | "avi"))
        });

    Some(WorkshopWallpaper {
        published_file_id: id,
        title: if proj.title.trim().is_empty() {
            "Untitled Wallpaper".into()
        } else {
            proj.title
        },
        description: proj.description,
        item_type: proj.item_type,
        content_rating: proj.contentrating,
        tags: proj.tags,
        folder: item_dir.to_path_buf(),
        file_path,
        preview_path,
        is_video,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamWorkshopQuery {
    pub search_text: String,
    pub page: u32,
    pub num_per_page: u32,
    pub query_type: u32,
}

impl Default for SteamWorkshopQuery {
    fn default() -> Self {
        Self {
            search_text: String::new(),
            page: 1,
            num_per_page: 20,
            query_type: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamWorkshopTag {
    pub tag: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamWorkshopItem {
    pub publishedfileid: String,
    pub title: String,
    pub short_description: String,
    pub preview_url: String,
    pub file_size: serde_json::Value,
    pub time_updated: u64,
    pub subscriptions: u64,
    pub favorited: u64,
    pub views: u64,
    pub tags: Vec<SteamWorkshopTag>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SteamWorkshopSearchResponse {
    pub total: u64,
    pub items: Vec<SteamWorkshopItem>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SteamQueryEnvelope {
    response: SteamQueryInner,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct SteamQueryInner {
    total: u64,
    publishedfiledetails: Vec<SteamWorkshopItem>,
}

pub fn build_workshop_api_url(api_key: &str, query: &SteamWorkshopQuery) -> String {
    let appid = WALLPAPER_ENGINE_APP_ID.to_string();
    let page = query.page.max(1).to_string();
    let npp = query.num_per_page.clamp(1, 100).to_string();
    let qtype = query.query_type.to_string();
    let mut params: Vec<(&str, &str)> = vec![
        ("key", api_key.trim()),
        ("appid", &appid),
        ("query_type", &qtype),
        ("page", &page),
        ("numperpage", &npp),
        ("return_previews", "true"),
        ("return_tags", "true"),
        ("return_metadata", "true"),
        ("return_short_description", "true"),
    ];
    if !query.search_text.trim().is_empty() {
        params.push(("search_text", query.search_text.trim()));
    }
    format!("{STEAM_WORKSHOP_API}?{}", build_query_string(&params))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallhaven_url_builder_encodes_all_fields() {
        let q = WallhavenQuery {
            q: "cyberpunk city".into(),
            categories: "110".into(),
            purity: "110".into(),
            sorting: "toplist".into(),
            order: "desc".into(),
            top_range: "1w".into(),
            atleast: "1920x1080".into(),
            ratios: "16x9,16x10".into(),
            colors: "#660099".into(),
            seed: String::new(),
            page: 3,
            api_key: "secret123".into(),
        };
        let url = build_search_url(&q);
        assert!(url.starts_with("https://wallhaven.cc/api/v1/search?"));
        assert!(url.contains("q=cyberpunk%20city"));
        assert!(url.contains("categories=110"));
        assert!(url.contains("purity=110"));
        assert!(url.contains("sorting=toplist"));
        assert!(url.contains("topRange=1w"));
        assert!(url.contains("atleast=1920x1080"));
        assert!(url.contains("ratios=16x9%2C16x10"));
        assert!(url.contains("colors=660099"));
        assert!(url.contains("page=3"));
        assert!(url.contains("apikey=secret123"));
    }

    #[test]
    fn parses_steam_library_vdf_and_workshop_folder() {
        let vdf = r#"
            "libraryfolders"
            {
                "0"
                {
                    "path"		"C:\\Program Files (x86)\\Steam"
                }
                "1"
                {
                    "path"		"D:\\Games\\SteamLibrary"
                }
            }
        "#;
        let libs = parse_library_folders_vdf(vdf);
        assert_eq!(libs.len(), 2);
        assert_eq!(libs[0], PathBuf::from(r"C:\Program Files (x86)\Steam"));
        assert_eq!(libs[1], PathBuf::from(r"D:\Games\SteamLibrary"));

        let tmp = std::env::temp_dir().join(format!("qs_we_test_{}", std::process::id()));
        let item_dir = tmp.join("431960").join("2899123456");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&item_dir).unwrap();
        fs::write(item_dir.join("bg.mp4"), b"fakevideo").unwrap();
        fs::write(item_dir.join("preview.jpg"), b"fakeimg").unwrap();
        fs::write(
            item_dir.join("project.json"),
            r#"{"title":"Rainy Tokyo","type":"video","file":"bg.mp4","preview":"preview.jpg","tags":["Cyberpunk","Anime"]}"#,
        )
        .unwrap();

        let found = scan_local_workshop(&[tmp.join("431960")]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].published_file_id, "2899123456");
        assert_eq!(found[0].title, "Rainy Tokyo");
        assert!(found[0].is_video);
        assert!(found[0].file_path.is_some());
        assert!(found[0].preview_path.is_some());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn atomic_part_download_tracks_progress_and_cleans_up_part() {
        use std::io::{Read, Write};
        use std::net::{Shutdown, TcpListener};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = vec![0xABu8; 32 * 1024];
        let payload_srv = payload.clone();

        let srv = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload_srv.len()
            );
            stream.write_all(hdr.as_bytes()).unwrap();
            stream.write_all(&payload_srv).unwrap();
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Both);
        });

        let tmp = std::env::temp_dir().join(format!("qs_wh_dl_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dest = tmp.join("wall.bin");
        let part = tmp.join("wall.bin.part");

        let client = WallhavenClient::new();
        let mut updates = Vec::new();
        let saved = client
            .download_wallpaper(&format!("http://{addr}/wall.bin"), &dest, |p| {
                updates.push(p);
            })
            .expect("atomic download succeeds");

        assert_eq!(saved, dest);
        assert!(dest.exists());
        assert!(!part.exists());
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert!(!updates.is_empty());
        assert_eq!(updates.last().unwrap().downloaded_bytes, payload.len() as u64);
        assert_eq!(updates.last().unwrap().fraction, Some(1.0));

        let _ = srv.join();
        let _ = fs::remove_dir_all(&tmp);
    }
}
