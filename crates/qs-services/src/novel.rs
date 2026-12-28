//! Multi-provider Novel client (`FreeWebNovel`, `Chikari`, `NovelArrow`),
//! disk chapter-list cache, offline chapter downloader, and `novel_library.json`.

use crate::html::{
    TagIter, clean_prose, clean_text, extract_attr, extract_blocks, find_by_class, find_by_id,
    resolve_url, url_encode,
};
use crate::util::{
    USER_AGENT, http_agent, load_json_or_default, read_text_response, sanitize_filename,
    save_json_atomic, unix_timestamp_secs,
};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const DEFAULT_CHAPTER_CACHE_TTL_SECS: u64 = 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NovelProvider {
    FreeWebNovel,
    Chikari,
    NovelArrow,
}

impl Default for NovelProvider {
    fn default() -> Self {
        Self::FreeWebNovel
    }
}

impl NovelProvider {
    pub fn id(self) -> &'static str {
        match self {
            Self::FreeWebNovel => "freewebnovel",
            Self::Chikari => "chikari",
            Self::NovelArrow => "novelarrow",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::FreeWebNovel => "https://freewebnovel.com",
            Self::Chikari => "https://chikarinovel.com",
            Self::NovelArrow => "https://novelarrow.com",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelSummary {
    pub provider: NovelProvider,
    pub id: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub latest_chapter: Option<String>,
    pub author: Option<String>,
}

impl Default for NovelSummary {
    fn default() -> Self {
        Self {
            provider: NovelProvider::FreeWebNovel,
            id: String::new(),
            title: String::new(),
            url: String::new(),
            cover_url: None,
            latest_chapter: None,
            author: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelChapterRef {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelInfo {
    pub provider: NovelProvider,
    pub id: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub author: Option<String>,
    pub status: Option<String>,
    pub genres: Vec<String>,
    pub summary: String,
    pub chapters: Vec<NovelChapterRef>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelChapterContent {
    pub provider: NovelProvider,
    pub novel_id: String,
    pub chapter_id: String,
    pub title: String,
    pub url: String,
    pub paragraphs: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct ChapterListDiskCache {
    pub cached_at_secs: u64,
    pub chapters: Vec<NovelChapterRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NovelFavorite {
    pub provider: NovelProvider,
    pub id: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub url: String,
    pub added_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NovelReadProgress {
    pub novel_key: String,
    pub chapter_id: String,
    pub scroll_fraction: f32,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelReaderSettings {
    pub font_size: f32,
    pub line_height: f32,
    pub font_family: String,
}

impl Default for NovelReaderSettings {
    fn default() -> Self {
        Self {
            font_size: 18.0,
            line_height: 1.7,
            font_family: "Georgia".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelLibrary {
    pub favorites: Vec<NovelFavorite>,
    pub progress: Vec<NovelReadProgress>,
    pub downloaded: HashMap<String, Vec<String>>,
    pub reader_settings: NovelReaderSettings,
}

impl NovelLibrary {
    pub fn load(path: &Path) -> Self {
        load_json_or_default(path)
    }

    pub fn save(&self, path: &Path) -> ServiceResult<()> {
        save_json_atomic(path, self)
    }

    pub fn key(provider: NovelProvider, novel_id: &str) -> String {
        format!("{}:{novel_id}", provider.id())
    }

    pub fn is_favorite(&self, provider: NovelProvider, novel_id: &str) -> bool {
        self.favorites
            .iter()
            .any(|f| f.provider == provider && f.id == novel_id)
    }

    pub fn toggle_favorite(
        &mut self,
        provider: NovelProvider,
        id: &str,
        title: &str,
        cover_url: Option<String>,
        url: &str,
    ) -> bool {
        if let Some(pos) = self
            .favorites
            .iter()
            .position(|f| f.provider == provider && f.id == id)
        {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(NovelFavorite {
                provider,
                id: id.to_string(),
                title: title.to_string(),
                cover_url,
                url: url.to_string(),
                added_at: unix_timestamp_secs(),
            });
            true
        }
    }

    pub fn set_progress(
        &mut self,
        provider: NovelProvider,
        novel_id: &str,
        chapter_id: &str,
        scroll_fraction: f32,
    ) {
        let key = Self::key(provider, novel_id);
        let now = unix_timestamp_secs();
        if let Some(p) = self.progress.iter_mut().find(|p| p.novel_key == key) {
            p.chapter_id = chapter_id.to_string();
            p.scroll_fraction = scroll_fraction.clamp(0.0, 1.0);
            p.updated_at = now;
        } else {
            self.progress.push(NovelReadProgress {
                novel_key: key,
                chapter_id: chapter_id.to_string(),
                scroll_fraction: scroll_fraction.clamp(0.0, 1.0),
                updated_at: now,
            });
        }
        self.progress.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    }

    pub fn mark_downloaded(&mut self, provider: NovelProvider, novel_id: &str, chapter_id: &str) {
        let key = Self::key(provider, novel_id);
        let list = self.downloaded.entry(key).or_default();
        if !list.iter().any(|id| id == chapter_id) {
            list.push(chapter_id.to_string());
        }
    }
}

pub struct NovelClient {
    base_urls: HashMap<NovelProvider, String>,
    chapter_cache_dir: PathBuf,
    cache_ttl_secs: u64,
    agent: ureq::Agent,
}

impl NovelClient {
    pub fn new(chapter_cache_dir: PathBuf) -> Self {
        let mut base_urls = HashMap::new();
        for p in [
            NovelProvider::FreeWebNovel,
            NovelProvider::Chikari,
            NovelProvider::NovelArrow,
        ] {
            base_urls.insert(p, p.default_base_url().to_string());
        }
        Self {
            base_urls,
            chapter_cache_dir,
            cache_ttl_secs: DEFAULT_CHAPTER_CACHE_TTL_SECS,
            agent: http_agent(20),
        }
    }

    pub fn set_base_url(&mut self, provider: NovelProvider, base_url: impl Into<String>) {
        self.base_urls
            .insert(provider, base_url.into().trim_end_matches('/').to_string());
    }

    pub fn base_url(&self, provider: NovelProvider) -> &str {
        self.base_urls
            .get(&provider)
            .map(|s| s.as_str())
            .unwrap_or_else(|| provider.default_base_url())
    }

    fn get_html(&self, url: &str, referer: &str) -> ServiceResult<String> {
        let resp = self
            .agent
            .get(url)
            .header("User-Agent", USER_AGENT)
            .header("Referer", referer)
            .call()
            .map_err(|e| ServiceError::Network(format!("Novel GET {url}: {e}")))?;
        read_text_response(resp, "Novel GET")
    }

    pub fn hot(&self, provider: NovelProvider, page: u32) -> ServiceResult<Vec<NovelSummary>> {
        let base = self.base_url(provider);
        let p = page.max(1);
        let url = match provider {
            NovelProvider::FreeWebNovel => format!("{base}/sort/most-popular/{p}"),
            NovelProvider::Chikari => format!("{base}/novel/page/{p}/?m_orderby=views"),
            NovelProvider::NovelArrow => format!("{base}/sort/popular?page={p}"),
        };
        let html = self.get_html(&url, base)?;
        Ok(parse_novel_list(provider, &html, base))
    }

    pub fn latest(&self, provider: NovelProvider, page: u32) -> ServiceResult<Vec<NovelSummary>> {
        let base = self.base_url(provider);
        let p = page.max(1);
        let url = match provider {
            NovelProvider::FreeWebNovel => format!("{base}/sort/latest-release/{p}"),
            NovelProvider::Chikari => format!("{base}/novel/page/{p}/?m_orderby=latest"),
            NovelProvider::NovelArrow => format!("{base}/sort/latest?page={p}"),
        };
        let html = self.get_html(&url, base)?;
        Ok(parse_novel_list(provider, &html, base))
    }

    pub fn search(
        &self,
        provider: NovelProvider,
        query: &str,
        page: u32,
    ) -> ServiceResult<Vec<NovelSummary>> {
        let base = self.base_url(provider);
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let html = match provider {
            NovelProvider::FreeWebNovel => {
                let resp = self
                    .agent
                    .post(&format!("{base}/search/"))
                    .header("User-Agent", USER_AGENT)
                    .header("Referer", base)
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .send(format!("searchkey={}", url_encode(q)))
                    .map_err(|e| ServiceError::Network(format!("FreeWebNovel search: {e}")))?;
                read_text_response(resp, "FreeWebNovel search")?
            }
            NovelProvider::Chikari => {
                let url = format!(
                    "{base}/page/{}/?s={}&post_type=wp-manga",
                    page.max(1),
                    url_encode(q)
                );
                self.get_html(&url, base)?
            }
            NovelProvider::NovelArrow => {
                let url = format!("{base}/search?keyword={}&page={}", url_encode(q), page.max(1));
                self.get_html(&url, base)?
            }
        };
        Ok(parse_novel_list(provider, &html, base))
    }

    pub fn info(&self, provider: NovelProvider, id_or_url: &str) -> ServiceResult<NovelInfo> {
        let base = self.base_url(provider);
        let url = if id_or_url.starts_with("http") {
            id_or_url.to_string()
        } else {
            let slug = id_or_url.trim_matches('/');
            match provider {
                NovelProvider::FreeWebNovel => format!("{base}/novel/{slug}"),
                NovelProvider::Chikari => format!("{base}/novel/{slug}/"),
                NovelProvider::NovelArrow => format!("{base}/novel/{slug}"),
            }
        };
        let html = self.get_html(&url, base)?;
        let info = parse_novel_info(provider, &html, &url, base);
        let _ = self.write_chapter_cache(provider, &info.id, &info.chapters);
        Ok(info)
    }

    pub fn chapter(
        &self,
        provider: NovelProvider,
        novel_id: &str,
        chapter_id_or_url: &str,
    ) -> ServiceResult<NovelChapterContent> {
        let base = self.base_url(provider);
        let url = if chapter_id_or_url.starts_with("http") {
            chapter_id_or_url.to_string()
        } else {
            let ch = chapter_id_or_url.trim_matches('/');
            match provider {
                NovelProvider::FreeWebNovel => format!("{base}/{novel_id}/{ch}"),
                NovelProvider::Chikari => format!("{base}/novel/{novel_id}/{ch}/"),
                NovelProvider::NovelArrow => format!("{base}/novel/{novel_id}/{ch}"),
            }
        };
        let html = self.get_html(&url, base)?;
        Ok(parse_novel_chapter(provider, novel_id, &url, &html))
    }

    fn cache_path(&self, provider: NovelProvider, novel_id: &str) -> PathBuf {
        self.chapter_cache_dir.join(format!(
            "{}_{}.json",
            provider.id(),
            sanitize_filename(novel_id)
        ))
    }

    pub fn write_chapter_cache(
        &self,
        provider: NovelProvider,
        novel_id: &str,
        chapters: &[NovelChapterRef],
    ) -> ServiceResult<()> {
        if chapters.is_empty() {
            return Ok(());
        }
        let cache = ChapterListDiskCache {
            cached_at_secs: unix_timestamp_secs(),
            chapters: chapters.to_vec(),
        };
        save_json_atomic(&self.cache_path(provider, novel_id), &cache)
    }

    pub fn read_chapter_cache(
        &self,
        provider: NovelProvider,
        novel_id: &str,
    ) -> Option<Vec<NovelChapterRef>> {
        let path = self.cache_path(provider, novel_id);
        let raw = fs::read_to_string(&path).ok()?;
        let cache: ChapterListDiskCache = serde_json::from_str(&raw).ok()?;
        let age = unix_timestamp_secs().saturating_sub(cache.cached_at_secs);
        if age <= self.cache_ttl_secs && !cache.chapters.is_empty() {
            Some(cache.chapters)
        } else {
            None
        }
    }

    /// Returns cached chapters from disk if fresh (`<= ttl`), otherwise fetches `info` and refreshes cache.
    pub fn get_chapters_cached(
        &self,
        provider: NovelProvider,
        novel_id: &str,
        force_refresh: bool,
    ) -> ServiceResult<Vec<NovelChapterRef>> {
        if !force_refresh {
            if let Some(cached) = self.read_chapter_cache(provider, novel_id) {
                return Ok(cached);
            }
        }
        let info = self.info(provider, novel_id)?;
        Ok(info.chapters)
    }

    /// Downloads selected chapters offline to `<download_root>/<provider>/<novel_id>/<idx>_<ch_id>.json`.
    pub fn download_chapters<F>(
        &self,
        provider: NovelProvider,
        novel_id: &str,
        chapters: &[NovelChapterRef],
        download_root: &Path,
        mut on_progress: F,
    ) -> ServiceResult<Vec<PathBuf>>
    where
        F: FnMut(usize, usize),
    {
        let dir = download_root
            .join(provider.id())
            .join(sanitize_filename(novel_id));
        fs::create_dir_all(&dir)?;

        let total = chapters.len();
        let mut saved = Vec::with_capacity(total);
        for (i, ch) in chapters.iter().enumerate() {
            let content = self.chapter(provider, novel_id, &ch.url)?;
            let out_path = dir.join(format!(
                "{:04}_{}.json",
                ch.index + 1,
                sanitize_filename(&ch.id)
            ));
            save_json_atomic(&out_path, &content)?;
            saved.push(out_path);
            on_progress(i + 1, total);
        }
        Ok(saved)
    }

    pub fn load_downloaded_chapter(path: &Path) -> ServiceResult<NovelChapterContent> {
        let text = fs::read_to_string(path)?;
        serde_json::from_str(&text)
            .map_err(|e| ServiceError::Parse(format!("Novel chapter JSON: {e}")))
    }
}

// ============================================================================
// Pure HTML Parsers per Provider (testable without network)
// ============================================================================

fn extract_slug(url: &str) -> String {
    url.split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string()
}

pub fn parse_novel_list(
    provider: NovelProvider,
    html: &str,
    base_url: &str,
) -> Vec<NovelSummary> {
    let cards = match provider {
        NovelProvider::FreeWebNovel => {
            let li = find_by_class(html, "div", "li-row");
            if li.is_empty() {
                find_by_class(html, "div", "li")
            } else {
                li
            }
        }
        NovelProvider::Chikari => {
            let items = find_by_class(html, "div", "page-item-detail");
            if items.is_empty() {
                find_by_class(html, "div", "c-tabs-item__content")
            } else {
                items
            }
        }
        NovelProvider::NovelArrow => find_by_class(html, "div", "novel-item"),
    };

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for card in cards {
        let links = extract_blocks(card.inner_html, "a", false, |t| {
            extract_attr(t.raw_attrs, "href").is_some()
        });
        let primary_link = links
            .iter()
            .find(|a| {
                let h = extract_attr(a.raw_attrs, "href").unwrap_or_default();
                !h.contains("chapter") && (!clean_text(a.inner_html).is_empty() || extract_attr(a.raw_attrs, "title").is_some())
            })
            .or_else(|| links.first());
        let Some(link) = primary_link else {
            continue;
        };
        let href = extract_attr(link.raw_attrs, "href").unwrap_or_default();
        let id = extract_slug(&href);
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let title = extract_attr(link.raw_attrs, "title")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| clean_text(link.inner_html));
        let cover_url = TagIter::new(card.inner_html)
            .find(|t| !t.is_closing && t.name == "img")
            .and_then(|img| {
                extract_attr(img.raw_attrs, "data-src")
                    .or_else(|| extract_attr(img.raw_attrs, "src"))
            })
            .map(|u| resolve_url(base_url, &u));
        let latest_chapter = links
            .iter()
            .find(|a| {
                extract_attr(a.raw_attrs, "href")
                    .is_some_and(|h| h.contains("chapter") || h.contains("/c-"))
            })
            .map(|a| clean_text(a.inner_html))
            .filter(|s| !s.is_empty());

        out.push(NovelSummary {
            provider,
            id,
            title,
            url: resolve_url(base_url, &href),
            cover_url,
            latest_chapter,
            author: None,
        });
    }
    out
}

pub fn parse_novel_info(
    provider: NovelProvider,
    html: &str,
    novel_url: &str,
    base_url: &str,
) -> NovelInfo {
    let id = extract_slug(novel_url);
    let title = extract_blocks(html, "h1", false, |_| true)
        .into_iter()
        .map(|h| clean_text(h.inner_html))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| id.clone());

    let cover_url = match provider {
        NovelProvider::FreeWebNovel => find_by_class(html, "div", "pic")
            .into_iter()
            .chain(find_by_class(html, "div", "m-imgtxt"))
            .flat_map(|b| {
                TagIter::new(b.inner_html)
                    .filter(|t| !t.is_closing && t.name == "img")
                    .filter_map(|t| {
                        extract_attr(t.raw_attrs, "data-src")
                            .or_else(|| extract_attr(t.raw_attrs, "src"))
                    })
                    .collect::<Vec<_>>()
            })
            .next(),
        NovelProvider::Chikari => find_by_class(html, "div", "summary_image")
            .into_iter()
            .flat_map(|b| {
                TagIter::new(b.inner_html)
                    .filter(|t| !t.is_closing && t.name == "img")
                    .filter_map(|t| {
                        extract_attr(t.raw_attrs, "data-src")
                            .or_else(|| extract_attr(t.raw_attrs, "src"))
                    })
                    .collect::<Vec<_>>()
            })
            .next(),
        NovelProvider::NovelArrow => find_by_class(html, "div", "book")
            .into_iter()
            .flat_map(|b| {
                TagIter::new(b.inner_html)
                    .filter(|t| !t.is_closing && t.name == "img")
                    .filter_map(|t| {
                        extract_attr(t.raw_attrs, "data-src")
                            .or_else(|| extract_attr(t.raw_attrs, "src"))
                    })
                    .collect::<Vec<_>>()
            })
            .next(),
    }
    .map(|u| resolve_url(base_url, &u));

    let summary = find_by_class(html, "div", "inner")
        .into_iter()
        .chain(find_by_class(html, "div", "summary__content"))
        .chain(find_by_class(html, "div", "desc-text"))
        .map(|b| clean_prose(b.inner_html))
        .find(|s| !s.is_empty())
        .unwrap_or_default();

    let chapter_container = match provider {
        NovelProvider::FreeWebNovel => find_by_id(html, "idData")
            .or_else(|| find_by_class(html, "ul", "ul-list5").into_iter().next())
            .map(|b| b.inner_html)
            .unwrap_or(html),
        NovelProvider::Chikari => find_by_class(html, "ul", "main")
            .into_iter()
            .chain(find_by_class(html, "div", "listing-chapters_wrap"))
            .map(|b| b.inner_html)
            .next()
            .unwrap_or(html),
        NovelProvider::NovelArrow => find_by_class(html, "ul", "list-chapter")
            .into_iter()
            .map(|b| b.inner_html)
            .next()
            .unwrap_or(html),
    };

    let mut chapters = Vec::new();
    let mut seen = HashSet::new();
    for a in extract_blocks(chapter_container, "a", false, |t| {
        extract_attr(t.raw_attrs, "href").is_some()
    }) {
        let href = extract_attr(a.raw_attrs, "href").unwrap_or_default();
        if href.starts_with('#') || href.starts_with("javascript:") {
            continue;
        }
        let ch_id = extract_slug(&href);
        if ch_id.is_empty() || !seen.insert(ch_id.clone()) {
            continue;
        }
        let ch_title = extract_attr(a.raw_attrs, "title")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| clean_text(a.inner_html));
        chapters.push(NovelChapterRef {
            id: ch_id,
            index: chapters.len(),
            title: ch_title,
            url: resolve_url(base_url, &href),
        });
    }

    NovelInfo {
        provider,
        id,
        title,
        url: novel_url.to_string(),
        cover_url,
        author: None,
        status: None,
        genres: Vec::new(),
        summary,
        chapters,
    }
}

pub fn parse_novel_chapter(
    provider: NovelProvider,
    novel_id: &str,
    chapter_url: &str,
    html: &str,
) -> NovelChapterContent {
    let ch_id = extract_slug(chapter_url);
    let title = find_by_class(html, "span", "chapter")
        .into_iter()
        .chain(extract_blocks(html, "h1", false, |_| true))
        .chain(extract_blocks(html, "h2", false, |_| true))
        .map(|b| clean_text(b.inner_html))
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| ch_id.clone());

    let content_html = match provider {
        NovelProvider::FreeWebNovel => find_by_id(html, "article")
            .or_else(|| find_by_class(html, "div", "txt").into_iter().next())
            .map(|b| b.inner_html)
            .unwrap_or(""),
        NovelProvider::Chikari => find_by_class(html, "div", "reading-content")
            .into_iter()
            .chain(find_by_class(html, "div", "text-left"))
            .chain(find_by_class(html, "div", "entry-content"))
            .map(|b| b.inner_html)
            .next()
            .unwrap_or(""),
        NovelProvider::NovelArrow => find_by_id(html, "chapter-content")
            .or_else(|| find_by_class(html, "div", "chapter-c").into_iter().next())
            .map(|b| b.inner_html)
            .unwrap_or(""),
    };

    let text = clean_prose(content_html);
    let paragraphs: Vec<String> = text
        .split("\n\n")
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();

    NovelChapterContent {
        provider,
        novel_id: novel_id.to_string(),
        chapter_id: ch_id,
        title,
        url: chapter_url.to_string(),
        paragraphs,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_three_novel_providers_and_disk_cache() {
        let fwn_list = r#"
            <div class="li-row">
                <div class="pic"><img src="/cover/lotm.jpg" /></div>
                <h3 class="tit"><a href="/novel/lord-of-mysteries" title="Lord of the Mysteries">Lord of the Mysteries</a></h3>
                <a href="/lord-of-mysteries/chapter-1432">Chapter 1432</a>
            </div>
        "#;
        let fwn_items = parse_novel_list(NovelProvider::FreeWebNovel, fwn_list, "https://freewebnovel.com");
        assert_eq!(fwn_items.len(), 1);
        assert_eq!(fwn_items[0].title, "Lord of the Mysteries");
        assert_eq!(fwn_items[0].latest_chapter.as_deref(), Some("Chapter 1432"));

        let chikari_info = r#"
            <h1>Shadow Slave</h1>
            <div class="summary_image"><img data-src="https://chikarinovel.com/img/ss.jpg" /></div>
            <div class="summary__content"><p>Nightmare Spell awaits.</p></div>
            <div class="listing-chapters_wrap">
                <ul class="main">
                    <li><a href="https://chikarinovel.com/novel/shadow-slave/chapter-1/">Chapter 1: Nightmare</a></li>
                </ul>
            </div>
        "#;
        let info = parse_novel_info(
            NovelProvider::Chikari,
            chikari_info,
            "https://chikarinovel.com/novel/shadow-slave/",
            "https://chikarinovel.com",
        );
        assert_eq!(info.title, "Shadow Slave");
        assert_eq!(info.chapters.len(), 1);
        assert_eq!(info.chapters[0].id, "chapter-1");

        let arrow_ch = r#"
            <h1>Chapter 5: The Arrow</h1>
            <div id="chapter-content">
                <p>First paragraph &mdash; crisp prose.</p>
                <p>Second paragraph.</p>
            </div>
        "#;
        let content = parse_novel_chapter(
            NovelProvider::NovelArrow,
            "some-novel",
            "https://novelarrow.com/novel/some-novel/chapter-5",
            arrow_ch,
        );
        assert_eq!(content.title, "Chapter 5: The Arrow");
        assert_eq!(content.paragraphs.len(), 2);
        assert!(content.paragraphs[0].contains('\u{2014}'));

        let tmp = std::env::temp_dir().join(format!("qs_novel_cache_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let client = NovelClient::new(tmp.clone());
        client
            .write_chapter_cache(NovelProvider::Chikari, "shadow-slave", &info.chapters)
            .unwrap();
        let cached = client
            .read_chapter_cache(NovelProvider::Chikari, "shadow-slave")
            .expect("disk chapter cache hit");
        assert_eq!(cached.len(), 1);
        let _ = fs::remove_dir_all(&tmp);
    }
}
