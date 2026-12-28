//! WeebCentral manga client (`https://weebcentral.com`), bounded in-memory image cache,
//! offline chapter downloader, favorites tracker, and `manga_library.json` persistence.

use crate::html::{
    TagIter, clean_text, extract_attr, extract_blocks, find_by_class, resolve_url, url_encode,
};
use crate::util::{
    USER_AGENT, detect_image_extension, http_agent, load_json_or_default, read_bytes_response,
    read_text_response, sanitize_filename, save_json_atomic, unix_timestamp_secs,
    write_bytes_atomic,
};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const WEEBCENTRAL_BASE: &str = "https://weebcentral.com";
const DEFAULT_IMAGE_CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaSummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub latest_chapter: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaChapter {
    pub id: String,
    pub title: String,
    pub url: String,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaSeriesInfo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub description: String,
    pub authors: Vec<String>,
    pub tags: Vec<String>,
    pub status: Option<String>,
    pub chapters: Vec<MangaChapter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaPage {
    pub index: usize,
    pub image_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedMangaChapter {
    pub series_id: String,
    pub series_title: String,
    pub chapter_id: String,
    pub chapter_title: String,
    pub folder: PathBuf,
    pub files: Vec<PathBuf>,
    pub downloaded_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaFavorite {
    pub id: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub url: String,
    pub added_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaReadProgress {
    pub series_id: String,
    pub chapter_id: String,
    pub page_index: usize,
    pub read_chapters: HashSet<String>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaLibrary {
    pub favorites: Vec<MangaFavorite>,
    pub history: Vec<MangaReadProgress>,
    pub downloaded: Vec<DownloadedMangaChapter>,
}

impl MangaLibrary {
    pub fn load(path: &Path) -> Self {
        load_json_or_default(path)
    }

    pub fn save(&self, path: &Path) -> ServiceResult<()> {
        save_json_atomic(path, self)
    }

    pub fn is_favorite(&self, series_id: &str) -> bool {
        self.favorites.iter().any(|f| f.id == series_id)
    }

    pub fn toggle_favorite(
        &mut self,
        id: &str,
        title: &str,
        cover_url: Option<String>,
        url: &str,
    ) -> bool {
        if let Some(pos) = self.favorites.iter().position(|f| f.id == id) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(MangaFavorite {
                id: id.to_string(),
                title: title.to_string(),
                cover_url,
                url: url.to_string(),
                added_at: unix_timestamp_secs(),
            });
            true
        }
    }

    pub fn mark_progress(&mut self, series_id: &str, chapter_id: &str, page_index: usize) {
        let now = unix_timestamp_secs();
        if let Some(entry) = self.history.iter_mut().find(|h| h.series_id == series_id) {
            entry.chapter_id = chapter_id.to_string();
            entry.page_index = page_index;
            entry.read_chapters.insert(chapter_id.to_string());
            entry.updated_at = now;
        } else {
            let mut read_chapters = HashSet::new();
            read_chapters.insert(chapter_id.to_string());
            self.history.push(MangaReadProgress {
                series_id: series_id.to_string(),
                chapter_id: chapter_id.to_string(),
                page_index,
                read_chapters,
                updated_at: now,
            });
        }
        self.history.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    }

    pub fn is_chapter_downloaded(&self, series_id: &str, chapter_id: &str) -> bool {
        self.downloaded
            .iter()
            .any(|d| d.series_id == series_id && d.chapter_id == chapter_id)
    }
}

struct ImageMemCache {
    max_bytes: usize,
    cur_bytes: usize,
    order: VecDeque<String>,
    map: HashMap<String, Vec<u8>>,
}

impl ImageMemCache {
    fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            cur_bytes: 0,
            order: VecDeque::new(),
            map: HashMap::new(),
        }
    }

    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.map.get(key).cloned()
    }

    fn insert(&mut self, key: String, data: Vec<u8>) {
        if data.len() > self.max_bytes {
            return;
        }
        if let Some(old) = self.map.remove(&key) {
            self.cur_bytes = self.cur_bytes.saturating_sub(old.len());
            self.order.retain(|k| k != &key);
        }
        while self.cur_bytes + data.len() > self.max_bytes {
            let Some(evict_key) = self.order.pop_front() else {
                break;
            };
            if let Some(evicted) = self.map.remove(&evict_key) {
                self.cur_bytes = self.cur_bytes.saturating_sub(evicted.len());
            }
        }
        self.cur_bytes += data.len();
        self.order.push_back(key.clone());
        self.map.insert(key, data);
    }
}

pub struct MangaClient {
    base_url: String,
    agent: ureq::Agent,
    image_cache: Mutex<ImageMemCache>,
}

impl Default for MangaClient {
    fn default() -> Self {
        Self::new()
    }
}

impl MangaClient {
    pub fn new() -> Self {
        Self::with_base_url(WEEBCENTRAL_BASE)
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            agent: http_agent(20),
            image_cache: Mutex::new(ImageMemCache::new(DEFAULT_IMAGE_CACHE_BYTES)),
        }
    }

    fn fetch_html(&self, url: &str) -> ServiceResult<String> {
        let resp = self
            .agent
            .get(url)
            .header("User-Agent", USER_AGENT)
            .header("Referer", &format!("{}/", self.base_url))
            .call()
            .map_err(|e| ServiceError::Network(format!("WeebCentral GET {url}: {e}")))?;
        read_text_response(resp, "WeebCentral")
    }

    pub fn hot(&self) -> ServiceResult<Vec<MangaSummary>> {
        let html = self.fetch_html(&format!("{}/hot-updates", self.base_url))?;
        Ok(parse_weebcentral_cards(&html, &self.base_url))
    }

    pub fn latest(&self, page: u32) -> ServiceResult<Vec<MangaSummary>> {
        let html = self.fetch_html(&format!("{}/latest-updates/{}", self.base_url, page.max(1)))?;
        Ok(parse_weebcentral_cards(&html, &self.base_url))
    }

    pub fn search(&self, query: &str, page: u32) -> ServiceResult<Vec<MangaSummary>> {
        let limit = 32u32;
        let offset = page.saturating_sub(1) * limit;
        let url = format!(
            "{}/search/data?text={}&limit={limit}&offset={offset}&display_mode=Full%20Display",
            self.base_url,
            url_encode(query.trim())
        );
        let html = self.fetch_html(&url)?;
        Ok(parse_weebcentral_cards(&html, &self.base_url))
    }

    pub fn info(&self, series_id_or_url: &str) -> ServiceResult<MangaSeriesInfo> {
        let series_url = if series_id_or_url.starts_with("http") {
            series_id_or_url.to_string()
        } else {
            format!("{}/series/{}", self.base_url, series_id_or_url.trim_start_matches('/'))
        };
        let html = self.fetch_html(&series_url)?;
        let mut info = parse_weebcentral_series_info(&html, &series_url, &self.base_url);
        if info.chapters.is_empty() || html.contains("full-chapter-list") {
            let list_url = format!("{}/series/{}/full-chapter-list", self.base_url, info.id);
            if let Ok(ch_html) = self.fetch_html(&list_url) {
                let full_chapters = parse_weebcentral_chapters(&ch_html, &self.base_url);
                if !full_chapters.is_empty() {
                    info.chapters = full_chapters;
                }
            }
        }
        Ok(info)
    }

    pub fn pages(&self, chapter_id_or_url: &str) -> ServiceResult<Vec<MangaPage>> {
        let ch_id = extract_chapter_id(chapter_id_or_url);
        let url = format!(
            "{}/chapters/{}/images?is_prev=False&reading_style=long_strip",
            self.base_url, ch_id
        );
        let html = self.fetch_html(&url)?;
        Ok(parse_weebcentral_pages(&html, &self.base_url))
    }

    /// Fetches image bytes with a bounded thread-safe in-memory cache.
    pub fn fetch_image_bytes(&self, image_url: &str) -> ServiceResult<Vec<u8>> {
        if let Ok(guard) = self.image_cache.lock() {
            if let Some(hit) = guard.get(image_url) {
                return Ok(hit);
            }
        }
        let resp = self
            .agent
            .get(image_url)
            .header("User-Agent", USER_AGENT)
            .header("Referer", &format!("{}/", self.base_url))
            .call()
            .map_err(|e| ServiceError::Network(format!("Manga image GET: {e}")))?;
        let bytes = read_bytes_response(resp, "Manga image", MAX_IMAGE_BYTES)?;
        if let Ok(mut guard) = self.image_cache.lock() {
            guard.insert(image_url.to_string(), bytes.clone());
        }
        Ok(bytes)
    }

    pub fn cached_image_count(&self) -> usize {
        self.image_cache.lock().map(|g| g.map.len()).unwrap_or(0)
    }

    /// Downloads all pages of `chapter` into `<download_root>/<series_id>/<chapter_id>/` atomically.
    pub fn download_chapter<F>(
        &self,
        series_id: &str,
        series_title: &str,
        chapter: &MangaChapter,
        download_root: &Path,
        mut on_progress: F,
    ) -> ServiceResult<DownloadedMangaChapter>
    where
        F: FnMut(usize, usize),
    {
        let pages = self.pages(&chapter.id)?;
        if pages.is_empty() {
            return Err(ServiceError::NotFound(format!(
                "No pages found for chapter {}",
                chapter.id
            )));
        }
        let folder = download_root
            .join(sanitize_filename(series_id))
            .join(sanitize_filename(&chapter.id));
        fs::create_dir_all(&folder)?;

        let total = pages.len();
        let mut files = Vec::with_capacity(total);
        for (idx, page) in pages.iter().enumerate() {
            let bytes = self.fetch_image_bytes(&page.image_url)?;
            let ext = detect_image_extension(&bytes, &page.image_url);
            let file_path = folder.join(format!("{:03}.{ext}", idx + 1));
            write_bytes_atomic(&file_path, &bytes)?;
            files.push(file_path);
            on_progress(idx + 1, total);
        }

        let record = DownloadedMangaChapter {
            series_id: series_id.to_string(),
            series_title: series_title.to_string(),
            chapter_id: chapter.id.clone(),
            chapter_title: chapter.title.clone(),
            folder: folder.clone(),
            files,
            downloaded_at: unix_timestamp_secs(),
        };
        save_json_atomic(&folder.join("chapter.json"), &record)?;
        Ok(record)
    }
}

pub fn extract_series_id(url_or_id: &str) -> String {
    if let Some(pos) = url_or_id.find("/series/") {
        let rest = &url_or_id[pos + "/series/".len()..];
        rest.split(['/', '?', '#']).next().unwrap_or("").to_string()
    } else {
        url_or_id.trim_matches('/').to_string()
    }
}

pub fn extract_chapter_id(url_or_id: &str) -> String {
    if let Some(pos) = url_or_id.find("/chapters/") {
        let rest = &url_or_id[pos + "/chapters/".len()..];
        rest.split(['/', '?', '#']).next().unwrap_or("").to_string()
    } else {
        url_or_id.trim_matches('/').to_string()
    }
}

/// Parses WeebCentral manga cards from hot/latest/search HTML fragments.
pub fn parse_weebcentral_cards(html: &str, base_url: &str) -> Vec<MangaSummary> {
    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();

    let articles = extract_blocks(html, "article", false, |_| true);
    let blocks = if articles.is_empty() {
        extract_blocks(html, "a", false, |t| {
            extract_attr(t.raw_attrs, "href").is_some_and(|h| h.contains("/series/"))
        })
    } else {
        articles
    };

    for block in blocks {
        let mut href = extract_attr(block.raw_attrs, "href")
            .filter(|h| h.contains("/series/"));
        let mut title = String::new();
        let mut cover_url = None;
        let mut latest_chapter = None;

        for tok in TagIter::new(block.inner_html) {
            if tok.is_closing {
                continue;
            }
            if tok.name == "a" {
                if let Some(h) = extract_attr(tok.raw_attrs, "href") {
                    if h.contains("/series/") && href.is_none() {
                        href = Some(h);
                    } else if h.contains("/chapters/") && latest_chapter.is_none() {
                        // Extract chapter anchor text quickly if available
                    }
                }
            } else if tok.name == "img" && cover_url.is_none() {
                cover_url = extract_attr(tok.raw_attrs, "data-src")
                    .or_else(|| extract_attr(tok.raw_attrs, "src"))
                    .map(|u| resolve_url(base_url, &u));
                if title.is_empty() {
                    if let Some(alt) = extract_attr(tok.raw_attrs, "alt") {
                        title = alt.replace(" cover", "").trim().to_string();
                    }
                }
            }
        }

        if let Some(ch_link) = extract_blocks(block.inner_html, "a", false, |t| {
            extract_attr(t.raw_attrs, "href").is_some_and(|h| h.contains("/chapters/"))
        })
        .into_iter()
        .next()
        {
            let t = clean_text(ch_link.inner_html);
            if !t.is_empty() {
                latest_chapter = Some(t);
            }
        }

        if let Some(series_link) = extract_blocks(block.outer_html, "a", false, |t| {
            extract_attr(t.raw_attrs, "href").is_some_and(|h| h.contains("/series/"))
        })
        .into_iter()
        .find(|b| !clean_text(b.inner_html).is_empty())
        {
            let t = clean_text(series_link.inner_html);
            if !t.is_empty() {
                title = t;
            }
        }

        let Some(href_val) = href else {
            continue;
        };
        let id = extract_series_id(&href_val);
        if id.is_empty() || !seen_ids.insert(id.clone()) {
            continue;
        }
        if title.is_empty() {
            title = clean_text(block.inner_html);
        }

        results.push(MangaSummary {
            id,
            title,
            url: resolve_url(base_url, &href_val),
            cover_url,
            latest_chapter,
            status: None,
        });
    }
    results
}

/// Parses a WeebCentral series page into [`MangaSeriesInfo`].
pub fn parse_weebcentral_series_info(
    html: &str,
    series_url: &str,
    base_url: &str,
) -> MangaSeriesInfo {
    let id = extract_series_id(series_url);
    let title = extract_blocks(html, "h1", false, |_| true)
        .into_iter()
        .map(|b| clean_text(b.inner_html))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| id.clone());

    let cover_url = TagIter::new(html)
        .filter(|t| !t.is_closing && t.name == "img")
        .find_map(|t| {
            let src = extract_attr(t.raw_attrs, "src")
                .or_else(|| extract_attr(t.raw_attrs, "data-src"))?;
            if src.contains("cover") || src.contains("manga") || extract_attr(t.raw_attrs, "alt").is_some() {
                Some(resolve_url(base_url, &src))
            } else {
                None
            }
        });

    let description = extract_blocks(html, "p", false, |t| {
        extract_attr(t.raw_attrs, "class").is_some_and(|c| c.contains("whitespace-pre-line"))
    })
    .into_iter()
    .map(|b| clean_text(b.inner_html))
    .find(|s| !s.is_empty())
    .or_else(|| {
        find_by_class(html, "section", "description")
            .into_iter()
            .map(|b| clean_text(b.inner_html))
            .next()
    })
    .unwrap_or_default();

    let mut authors = Vec::new();
    let mut tags = Vec::new();
    for a in extract_blocks(html, "a", false, |_| true) {
        let Some(href) = extract_attr(a.raw_attrs, "href") else {
            continue;
        };
        let label = clean_text(a.inner_html);
        if label.is_empty() {
            continue;
        }
        if href.contains("author=") {
            authors.push(label);
        } else if href.contains("included_tag=") {
            tags.push(label);
        }
    }

    let chapters = parse_weebcentral_chapters(html, base_url);

    MangaSeriesInfo {
        id,
        title,
        url: series_url.to_string(),
        cover_url,
        description,
        authors,
        tags,
        status: None,
        chapters,
    }
}

/// Parses chapter links (`/chapters/<id>`) from WeebCentral series or full-chapter-list HTML.
pub fn parse_weebcentral_chapters(html: &str, base_url: &str) -> Vec<MangaChapter> {
    let mut chapters = Vec::new();
    let mut seen = HashSet::new();

    for a in extract_blocks(html, "a", false, |t| {
        extract_attr(t.raw_attrs, "href").is_some_and(|h| h.contains("/chapters/"))
    }) {
        let Some(href) = extract_attr(a.raw_attrs, "href") else {
            continue;
        };
        let id = extract_chapter_id(&href);
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let published_at = extract_blocks(a.inner_html, "time", false, |_| true)
            .into_iter()
            .find_map(|t| extract_attr(t.raw_attrs, "datetime").or_else(|| Some(clean_text(t.inner_html))));
        let title = extract_blocks(a.inner_html, "span", false, |t| {
            extract_attr(t.raw_attrs, "class").is_none_or(|c| !c.contains("hidden"))
        })
        .into_iter()
        .map(|s| clean_text(s.inner_html))
        .find(|s| !s.is_empty() && Some(s) != published_at.as_ref())
        .unwrap_or_else(|| clean_text(a.inner_html));

        chapters.push(MangaChapter {
            id,
            title,
            url: resolve_url(base_url, &href),
            published_at,
        });
    }
    chapters
}

/// Parses chapter page image URLs from WeebCentral `/chapters/{id}/images` HTML.
pub fn parse_weebcentral_pages(html: &str, base_url: &str) -> Vec<MangaPage> {
    let mut pages = Vec::new();
    for tok in TagIter::new(html) {
        if tok.is_closing || tok.name != "img" {
            continue;
        }
        let Some(src) = extract_attr(tok.raw_attrs, "src")
            .or_else(|| extract_attr(tok.raw_attrs, "data-src"))
        else {
            continue;
        };
        if src.trim().is_empty() {
            continue;
        }
        pages.push(MangaPage {
            index: pages.len(),
            image_url: resolve_url(base_url, &src),
        });
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weebcentral_parsers_extract_cards_info_chapters_and_pages() {
        let cards_html = r#"
        <section>
            <article>
                <a href="/series/01J7ABC123/Solo-Leveling">
                    <img src="https://temp.compsci88.com/cover/normal/01J7ABC123.webp" alt="Solo Leveling cover"/>
                    <div class="font-semibold">Solo Leveling</div>
                </a>
                <a href="/chapters/01J7CH999">Chapter 200</a>
            </article>
        </section>
        "#;
        let cards = parse_weebcentral_cards(cards_html, WEEBCENTRAL_BASE);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].id, "01J7ABC123");
        assert_eq!(cards[0].title, "Solo Leveling");
        assert_eq!(cards[0].latest_chapter.as_deref(), Some("Chapter 200"));

        let series_html = r#"
            <h1>Solo Leveling</h1>
            <img src="https://temp.compsci88.com/cover/normal/01J7ABC123.webp" alt="Solo Leveling cover"/>
            <p class="whitespace-pre-line">Arise from the shadows.</p>
            <a href="/search?author=Chugong">Chugong</a>
            <a href="/search?included_tag=Action">Action</a>
            <a href="/chapters/01J7CH200"><span>Chapter 200</span><time datetime="2025-01-02">Jan 2</time></a>
            <a href="/chapters/01J7CH199"><span>Chapter 199</span></a>
        "#;
        let info = parse_weebcentral_series_info(
            series_html,
            "https://weebcentral.com/series/01J7ABC123/Solo-Leveling",
            WEEBCENTRAL_BASE,
        );
        assert_eq!(info.title, "Solo Leveling");
        assert_eq!(info.authors, vec!["Chugong"]);
        assert_eq!(info.tags, vec!["Action"]);
        assert_eq!(info.chapters.len(), 2);
        assert_eq!(info.chapters[0].id, "01J7CH200");

        let pages_html = r#"
            <section>
                <img src="https://official.lowee.us/manga/Solo-Leveling/0200-001.png" />
                <img data-src="/assets/0200-002.png" />
            </section>
        "#;
        let pages = parse_weebcentral_pages(pages_html, WEEBCENTRAL_BASE);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].image_url, "https://weebcentral.com/assets/0200-002.png");
    }
}
