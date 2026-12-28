//! AllAnime GraphQL client, ZokoAnime stream resolver (`base64` + XOR `"otaku-embed-v1"`),
//! `.m3u8` master playlist quality parser, `ffplay.exe`/`mpv.exe` launcher, and `anime_library.json`.

use crate::html::resolve_url;
use crate::util::{
    USER_AGENT, base64_decode, base64_encode, http_agent, load_json_or_default,
    read_json_response, read_text_response, save_json_atomic, send_json_post, unix_timestamp_secs,
};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub const ALLANIME_API_URL: &str = "https://api.allanime.day/api";
pub const ALLANIME_REFERER: &str = "https://allmanga.to";
pub const ZOKO_XOR_KEY: &[u8] = b"otaku-embed-v1";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationType {
    Sub,
    Dub,
    Raw,
}

impl Default for TranslationType {
    fn default() -> Self {
        Self::Sub
    }
}

impl TranslationType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sub => "sub",
            Self::Dub => "dub",
            Self::Raw => "raw",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerKind {
    Auto,
    Mpv,
    Ffplay,
}

impl Default for PlayerKind {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AvailableEpisodes {
    pub sub: u32,
    pub dub: u32,
    pub raw: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimeSummary {
    pub id: String,
    pub name: String,
    pub english_name: Option<String>,
    pub native_name: Option<String>,
    pub thumbnail: Option<String>,
    pub score: Option<f32>,
    pub status: Option<String>,
    pub available_episodes: AvailableEpisodes,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimeDetail {
    pub id: String,
    pub name: String,
    pub english_name: Option<String>,
    pub native_name: Option<String>,
    pub thumbnail: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub status: Option<String>,
    pub score: Option<f32>,
    pub sub_episodes: Vec<String>,
    pub dub_episodes: Vec<String>,
    pub raw_episodes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawSourceLink {
    pub source_name: String,
    pub source_url: String,
    pub priority: f64,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedStream {
    pub url: String,
    pub quality: String,
    pub is_m3u8: bool,
    pub referer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamQuality {
    pub label: String,
    pub resolution: Option<(u32, u32)>,
    pub bandwidth: Option<u64>,
    pub codecs: Option<String>,
    pub url: String,
}

/// Decodes AllAnime `--<hex>` obfuscated source URLs (each byte XOR `0x38`).
pub fn decode_allanime_source_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some(hex) = trimmed.strip_prefix("--") else {
        return trimmed.to_string();
    };
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        let hi = hex_nibble(bytes[i]);
        let lo = hex_nibble(bytes[i + 1]);
        if let (Some(h), Some(l)) = (hi, lo) {
            out.push(((h << 4) | l) ^ 0x38);
        }
        i += 2;
    }
    let decoded = String::from_utf8_lossy(&out).into_owned();
    if decoded.starts_with("/apivtwo/clock") {
        let fixed = decoded.replacen("/apivtwo/clock", "/apivtwo/clock.json", 1);
        return format!("https://allanime.day{fixed}");
    }
    if decoded.starts_with('/') {
        return format!("https://allanime.day{decoded}");
    }
    decoded
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Encrypts a plaintext payload with ZokoAnime's XOR `"otaku-embed-v1"` + Base64 scheme.
pub fn obfuscate_zoko_payload(plain: &str) -> String {
    let xored: Vec<u8> = plain
        .as_bytes()
        .iter()
        .enumerate()
        .map(|(i, &b)| b ^ ZOKO_XOR_KEY[i % ZOKO_XOR_KEY.len()])
        .collect();
    base64_encode(&xored)
}

/// Deobfuscates a ZokoAnime Base64 + XOR `"otaku-embed-v1"` payload back to UTF-8 text/JSON.
pub fn deobfuscate_zoko_payload(encoded: &str) -> ServiceResult<String> {
    let raw = base64_decode(encoded.trim())
        .ok_or_else(|| ServiceError::Parse("Invalid Base64 in ZokoAnime payload".into()))?;
    let plain: Vec<u8> = raw
        .into_iter()
        .enumerate()
        .map(|(i, b)| b ^ ZOKO_XOR_KEY[i % ZOKO_XOR_KEY.len()])
        .collect();
    String::from_utf8(plain)
        .map_err(|e| ServiceError::Parse(format!("ZokoAnime payload UTF-8 error: {e}")))
}

/// Parses stream URLs from a deobfuscated ZokoAnime JSON or plain URL payload.
pub fn parse_zoko_streams(payload: &str) -> ServiceResult<Vec<ResolvedStream>> {
    let trimmed = payload.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let is_m3u8 = trimmed.contains(".m3u8");
        return Ok(vec![ResolvedStream {
            url: trimmed.to_string(),
            quality: "auto".into(),
            is_m3u8,
            referer: None,
        }]);
    }
    let v: serde_json::Value = serde_json::from_str(trimmed)
        .map_err(|e| ServiceError::Parse(format!("ZokoAnime JSON: {e}")))?;

    let mut out = Vec::new();
    let referer = v
        .get("referer")
        .or_else(|| v.get("Referer"))
        .and_then(|r| r.as_str())
        .map(|s| s.to_string());

    let push_entry = |entry: &serde_json::Value, acc: &mut Vec<ResolvedStream>| {
        let url = entry
            .get("url")
            .or_else(|| entry.get("file"))
            .or_else(|| entry.get("link"))
            .or_else(|| entry.get("src"))
            .and_then(|u| u.as_str())
            .unwrap_or("")
            .trim();
        if url.is_empty() {
            return;
        }
        let quality = entry
            .get("quality")
            .or_else(|| entry.get("label"))
            .or_else(|| entry.get("resolutionStr"))
            .and_then(|q| q.as_str())
            .unwrap_or("auto")
            .to_string();
        let is_m3u8 = entry
            .get("isM3U8")
            .or_else(|| entry.get("hls"))
            .and_then(|b| b.as_bool())
            .unwrap_or_else(|| url.contains(".m3u8"));
        acc.push(ResolvedStream {
            url: url.to_string(),
            quality,
            is_m3u8,
            referer: referer.clone(),
        });
    };

    if let Some(arr) = v.as_array() {
        for item in arr {
            push_entry(item, &mut out);
        }
    } else if let Some(arr) = v
        .get("sources")
        .or_else(|| v.get("links"))
        .or_else(|| v.get("streams"))
        .and_then(|s| s.as_array())
    {
        for item in arr {
            push_entry(item, &mut out);
        }
    } else {
        push_entry(&v, &mut out);
    }

    if out.is_empty() {
        return Err(ServiceError::NotFound(
            "No playable streams in ZokoAnime payload".into(),
        ));
    }
    Ok(out)
}

/// Parses an HLS `.m3u8` master playlist (or media playlist fallback) into sorted [`StreamQuality`] entries.
pub fn parse_m3u8_master(playlist: &str, base_url: &str) -> Vec<StreamQuality> {
    let mut qualities = Vec::new();
    let lines: Vec<&str> = playlist.lines().map(|l| l.trim()).collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let mut next_uri = None;
            let mut j = i + 1;
            while j < lines.len() {
                let candidate = lines[j];
                if !candidate.is_empty() && !candidate.starts_with('#') {
                    next_uri = Some(candidate);
                    break;
                }
                j += 1;
            }
            if let Some(uri) = next_uri {
                let bandwidth = extract_m3u8_attr(attrs, "BANDWIDTH")
                    .or_else(|| extract_m3u8_attr(attrs, "AVERAGE-BANDWIDTH"))
                    .and_then(|s| s.parse::<u64>().ok());
                let resolution = extract_m3u8_attr(attrs, "RESOLUTION").and_then(|res| {
                    let (w, h) = res.split_once('x')?;
                    Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
                });
                let codecs = extract_m3u8_attr(attrs, "CODECS");
                let explicit_name = extract_m3u8_attr(attrs, "NAME");
                let label = explicit_name
                    .or_else(|| resolution.map(|(_, h)| format!("{h}p")))
                    .or_else(|| bandwidth.map(|b| format!("{} kbps", b / 1000)))
                    .unwrap_or_else(|| "Auto".into());
                qualities.push(StreamQuality {
                    label,
                    resolution,
                    bandwidth,
                    codecs,
                    url: resolve_url(base_url, uri),
                });
                i = j;
            }
        }
        i += 1;
    }

    if qualities.is_empty() && playlist.contains("#EXTINF:") {
        qualities.push(StreamQuality {
            label: "Auto".into(),
            resolution: None,
            bandwidth: None,
            codecs: None,
            url: base_url.to_string(),
        });
    }

    qualities.sort_by(|a, b| {
        let ah = a.resolution.map(|(_, h)| h).unwrap_or(0);
        let bh = b.resolution.map(|(_, h)| h).unwrap_or(0);
        bh.cmp(&ah)
            .then_with(|| b.bandwidth.unwrap_or(0).cmp(&a.bandwidth.unwrap_or(0)))
    });
    qualities
}

fn extract_m3u8_attr(attrs: &str, key: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i] == b',' || bytes[i] == b' ') {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len() && bytes[i] != b'=' && bytes[i] != b',' {
            i += 1;
        }
        let k = attrs[k_start..i].trim();
        let val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            if i < bytes.len() && bytes[i] == b'"' {
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1;
                }
                let v = &attrs[v_start..i];
                if i < bytes.len() {
                    i += 1;
                }
                v
            } else {
                let v_start = i;
                while i < bytes.len() && bytes[i] != b',' {
                    i += 1;
                }
                attrs[v_start..i].trim()
            }
        } else {
            ""
        };
        if k.eq_ignore_ascii_case(key) {
            return Some(val.to_string());
        }
    }
    None
}

/// Builds the executable name and CLI arguments for `mpv.exe` or `ffplay.exe`.
pub fn build_player_args(
    kind: PlayerKind,
    stream_url: &str,
    title: Option<&str>,
    referer: Option<&str>,
) -> (&'static str, Vec<String>) {
    match kind {
        PlayerKind::Ffplay => {
            let mut args = vec![
                "-hide_banner".to_string(),
                "-loglevel".to_string(),
                "warning".to_string(),
            ];
            if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
                args.push("-window_title".into());
                args.push(t.to_string());
            }
            if let Some(r) = referer.filter(|s| !s.trim().is_empty()) {
                args.push("-headers".into());
                args.push(format!("Referer: {r}\r\n"));
            }
            args.push(stream_url.to_string());
            ("ffplay.exe", args)
        }
        PlayerKind::Mpv | PlayerKind::Auto => {
            let mut args = vec!["--force-window=yes".to_string()];
            if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
                args.push(format!("--title={t}"));
                args.push(format!("--force-media-title={t}"));
            }
            if let Some(r) = referer.filter(|s| !s.trim().is_empty()) {
                args.push(format!("--referrer={r}"));
            }
            args.push(stream_url.to_string());
            ("mpv.exe", args)
        }
    }
}

/// Launches `mpv.exe` or `ffplay.exe` detached with `CREATE_NO_WINDOW` to stream `stream_url`.
pub fn launch_player(
    stream_url: &str,
    title: Option<&str>,
    referer: Option<&str>,
    preferred: PlayerKind,
) -> ServiceResult<Child> {
    let order: &[PlayerKind] = match preferred {
        PlayerKind::Auto => &[PlayerKind::Mpv, PlayerKind::Ffplay],
        PlayerKind::Mpv => &[PlayerKind::Mpv],
        PlayerKind::Ffplay => &[PlayerKind::Ffplay],
    };

    let mut last_err = None;
    for &kind in order {
        let (exe, args) = build_player_args(kind, stream_url, title, referer);
        match Command::new(exe)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(child) => return Ok(child),
            Err(e) => last_err = Some((exe, e)),
        }
    }

    let (exe, err) = last_err.unwrap();
    if err.kind() == std::io::ErrorKind::NotFound {
        Err(ServiceError::NotFound(format!(
            "No external video player found ({exe} missing from PATH)"
        )))
    } else {
        Err(ServiceError::Process(format!("Failed launching {exe}: {err}")))
    }
}

#[derive(Debug, Clone)]
pub struct AnimeClient {
    api_url: String,
    agent: ureq::Agent,
}

impl Default for AnimeClient {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimeClient {
    pub fn new() -> Self {
        Self {
            api_url: ALLANIME_API_URL.to_string(),
            agent: http_agent(20),
        }
    }

    pub fn with_api_url(api_url: impl Into<String>) -> Self {
        Self {
            api_url: api_url.into(),
            agent: http_agent(20),
        }
    }

    fn post_graphql(
        &self,
        query: &str,
        variables: serde_json::Value,
    ) -> ServiceResult<serde_json::Value> {
        let body = serde_json::json!({
            "query": query,
            "variables": variables
        });
        let req = self
            .agent
            .post(&self.api_url)
            .header("Referer", ALLANIME_REFERER)
            .header("User-Agent", USER_AGENT);
        let resp = send_json_post(req, &body, "AllAnime GraphQL")?;
        let val: serde_json::Value = read_json_response(resp, "AllAnime GraphQL")?;
        if let Some(errs) = val.get("errors").and_then(|e| e.as_array()) {
            if !errs.is_empty() {
                return Err(ServiceError::Parse(format!("AllAnime GraphQL errors: {errs:?}")));
            }
        }
        Ok(val)
    }

    pub fn popular(&self, page: u32, limit: u32) -> ServiceResult<Vec<AnimeSummary>> {
        const GQL: &str = r#"
            query($type: VaildPopularTypeEnumType!, $size: Int!, $dateRange: Int!, $page: Int!, $allowAdult: Boolean, $allowUnknown: Boolean) {
                queryPopular(type: $type, size: $size, dateRange: $dateRange, page: $page, allowAdult: $allowAdult, allowUnknown: $allowUnknown) {
                    recommendations {
                        anyCard {
                            _id name englishName nativeName thumbnail score status availableEpisodes
                        }
                    }
                }
            }
        "#;
        let vars = serde_json::json!({
            "type": "anime",
            "size": limit.clamp(1, 50),
            "dateRange": 1,
            "page": page.max(1),
            "allowAdult": false,
            "allowUnknown": false
        });
        let v = self.post_graphql(GQL, vars)?;
        Ok(parse_popular_response(&v))
    }

    pub fn latest(&self, page: u32, limit: u32) -> ServiceResult<Vec<AnimeSummary>> {
        self.query_shows(None, "Latest_Update", page, limit)
    }

    pub fn search(&self, query: &str, page: u32, limit: u32) -> ServiceResult<Vec<AnimeSummary>> {
        self.query_shows(Some(query), "Top", page, limit)
    }

    fn query_shows(
        &self,
        query: Option<&str>,
        sort_by: &str,
        page: u32,
        limit: u32,
    ) -> ServiceResult<Vec<AnimeSummary>> {
        const GQL: &str = r#"
            query($search: SearchInput, $limit: Int, $page: Int, $translationType: VaildTranslationTypeEnumType, $countryOrigin: VaildCountryOriginEnumType) {
                shows(search: $search, limit: $limit, page: $page, translationType: $translationType, countryOrigin: $countryOrigin) {
                    edges {
                        _id name englishName nativeName thumbnail score status availableEpisodes
                    }
                }
            }
        "#;
        let mut search = serde_json::json!({
            "sortBy": sort_by,
            "allowAdult": false,
            "allowUnknown": false
        });
        if let Some(q) = query.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            search["query"] = serde_json::Value::String(q.to_string());
        }
        let vars = serde_json::json!({
            "search": search,
            "limit": limit.clamp(1, 50),
            "page": page.max(1),
            "translationType": "sub",
            "countryOrigin": "ALL"
        });
        let v = self.post_graphql(GQL, vars)?;
        Ok(parse_shows_response(&v))
    }

    pub fn episodes(&self, show_id: &str) -> ServiceResult<AnimeDetail> {
        const GQL: &str = r#"
            query($showId: String!) {
                show(_id: $showId) {
                    _id name englishName nativeName thumbnail description genres status score availableEpisodesDetail
                }
            }
        "#;
        let v = self.post_graphql(GQL, serde_json::json!({ "showId": show_id }))?;
        parse_show_detail_response(&v)
    }

    pub fn episode_sources(
        &self,
        show_id: &str,
        episode: &str,
        translation: TranslationType,
    ) -> ServiceResult<Vec<RawSourceLink>> {
        const GQL: &str = r#"
            query($showId: String!, $translationType: VaildTranslationTypeEnumType!, $episodeString: String!) {
                episode(showId: $showId, translationType: $translationType, episodeString: $episodeString) {
                    episodeString sourceUrls
                }
            }
        "#;
        let vars = serde_json::json!({
            "showId": show_id,
            "translationType": translation.as_str(),
            "episodeString": episode
        });
        let v = self.post_graphql(GQL, vars)?;
        Ok(parse_episode_sources_response(&v))
    }

    /// Resolves stream URLs from either a ZokoAnime obfuscated string/endpoint or AllAnime clock.json URL.
    pub fn resolve_stream_source(&self, raw_url_or_payload: &str) -> ServiceResult<Vec<ResolvedStream>> {
        let decoded_url = decode_allanime_source_url(raw_url_or_payload);
        if !decoded_url.starts_with("http://") && !decoded_url.starts_with("https://") {
            let plain = deobfuscate_zoko_payload(&decoded_url)?;
            return parse_zoko_streams(&plain);
        }

        let resp = self
            .agent
            .get(&decoded_url)
            .header("Referer", ALLANIME_REFERER)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("AllAnime stream fetch: {e}")))?;
        let body = read_text_response(resp, "AllAnime stream fetch")?;
        let trimmed = body.trim();

        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            let v: serde_json::Value = serde_json::from_str(trimmed)
                .map_err(|e| ServiceError::Parse(format!("Stream JSON: {e}")))?;
            if let Some(enc) = v
                .get("payload")
                .or_else(|| v.get("data"))
                .or_else(|| v.get("encrypted"))
                .and_then(|x| x.as_str())
            {
                if let Ok(plain) = deobfuscate_zoko_payload(enc) {
                    if let Ok(streams) = parse_zoko_streams(&plain) {
                        return Ok(streams);
                    }
                }
            }
            if let Some(links) = v.get("links").and_then(|l| l.as_array()) {
                let mut out = Vec::new();
                for item in links {
                    if let Some(u) = item.get("link").and_then(|x| x.as_str()) {
                        let q = item
                            .get("resolutionStr")
                            .and_then(|x| x.as_str())
                            .unwrap_or("auto")
                            .to_string();
                        let ref_hdr = item
                            .pointer("/headers/Referer")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string());
                        out.push(ResolvedStream {
                            url: u.to_string(),
                            quality: q,
                            is_m3u8: u.contains(".m3u8") || item.get("hls").and_then(|b| b.as_bool()).unwrap_or(false),
                            referer: ref_hdr,
                        });
                    }
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
            return parse_zoko_streams(trimmed);
        }

        if let Some(b64) = extract_zoko_embedded_payload(trimmed) {
            let plain = deobfuscate_zoko_payload(&b64)?;
            return parse_zoko_streams(&plain);
        }

        let plain = deobfuscate_zoko_payload(trimmed)?;
        parse_zoko_streams(&plain)
    }

    /// Fetches an `.m3u8` playlist and returns parsed [`StreamQuality`] variants.
    pub fn fetch_m3u8_qualities(
        &self,
        m3u8_url: &str,
        referer: Option<&str>,
    ) -> ServiceResult<Vec<StreamQuality>> {
        let mut req = self.agent.get(m3u8_url).header("User-Agent", USER_AGENT);
        if let Some(r) = referer {
            req = req.header("Referer", r);
        }
        let resp = req
            .call()
            .map_err(|e| ServiceError::Network(format!("Fetch m3u8: {e}")))?;
        let text = read_text_response(resp, "m3u8 playlist")?;
        Ok(parse_m3u8_master(&text, m3u8_url))
    }
}

fn extract_zoko_embedded_payload(html_or_js: &str) -> Option<String> {
    for marker in ["data-payload=\"", "data-payload='", "payload:\"", "payload: \""] {
        if let Some(pos) = html_or_js.find(marker) {
            let rest = &html_or_js[pos + marker.len()..];
            let quote = if marker.ends_with('\'') { '\'' } else { '"' };
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

pub fn parse_popular_response(v: &serde_json::Value) -> Vec<AnimeSummary> {
    let Some(recs) = v
        .pointer("/data/queryPopular/recommendations")
        .and_then(|x| x.as_array())
    else {
        return Vec::new();
    };
    recs.iter()
        .filter_map(|r| r.get("anyCard").and_then(parse_anime_summary))
        .collect()
}

pub fn parse_shows_response(v: &serde_json::Value) -> Vec<AnimeSummary> {
    let Some(edges) = v.pointer("/data/shows/edges").and_then(|x| x.as_array()) else {
        return Vec::new();
    };
    edges.iter().filter_map(parse_anime_summary).collect()
}

fn parse_anime_summary(card: &serde_json::Value) -> Option<AnimeSummary> {
    let id = card.get("_id")?.as_str()?.to_string();
    let name = card.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let avail = card.get("availableEpisodes");
    Some(AnimeSummary {
        id,
        name,
        english_name: card.get("englishName").and_then(|x| x.as_str()).map(|s| s.to_string()),
        native_name: card.get("nativeName").and_then(|x| x.as_str()).map(|s| s.to_string()),
        thumbnail: card.get("thumbnail").and_then(|x| x.as_str()).map(|s| s.to_string()),
        score: card.get("score").and_then(|x| x.as_f64()).map(|f| f as f32),
        status: card.get("status").and_then(|x| x.as_str()).map(|s| s.to_string()),
        available_episodes: AvailableEpisodes {
            sub: avail.and_then(|a| a.get("sub")).and_then(|n| n.as_u64()).unwrap_or(0) as u32,
            dub: avail.and_then(|a| a.get("dub")).and_then(|n| n.as_u64()).unwrap_or(0) as u32,
            raw: avail.and_then(|a| a.get("raw")).and_then(|n| n.as_u64()).unwrap_or(0) as u32,
        },
    })
}

pub fn parse_show_detail_response(v: &serde_json::Value) -> ServiceResult<AnimeDetail> {
    let show = v
        .pointer("/data/show")
        .filter(|s| !s.is_null())
        .ok_or_else(|| ServiceError::NotFound("Anime show not found".into()))?;
    let id = show
        .get("_id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let ep_list = |key: &str| -> Vec<String> {
        let mut list: Vec<String> = show
            .pointer(&format!("/availableEpisodesDetail/{key}"))
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| e.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        list.sort_by(|a, b| {
            let fa = a.parse::<f64>().unwrap_or(f64::MAX);
            let fb = b.parse::<f64>().unwrap_or(f64::MAX);
            fa.partial_cmp(&fb).unwrap_or(std::cmp::Ordering::Equal)
        });
        list
    };
    let genres = show
        .get("genres")
        .and_then(|g| g.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.as_str().map(|v| v.to_string()))
                .collect()
        })
        .unwrap_or_default();

    Ok(AnimeDetail {
        id,
        name: show.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        english_name: show.get("englishName").and_then(|x| x.as_str()).map(|s| s.to_string()),
        native_name: show.get("nativeName").and_then(|x| x.as_str()).map(|s| s.to_string()),
        thumbnail: show.get("thumbnail").and_then(|x| x.as_str()).map(|s| s.to_string()),
        description: show.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()),
        genres,
        status: show.get("status").and_then(|x| x.as_str()).map(|s| s.to_string()),
        score: show.get("score").and_then(|x| x.as_f64()).map(|f| f as f32),
        sub_episodes: ep_list("sub"),
        dub_episodes: ep_list("dub"),
        raw_episodes: ep_list("raw"),
    })
}

pub fn parse_episode_sources_response(v: &serde_json::Value) -> Vec<RawSourceLink> {
    let Some(arr) = v
        .pointer("/data/episode/sourceUrls")
        .and_then(|x| x.as_array())
    else {
        return Vec::new();
    };
    let mut links: Vec<RawSourceLink> = arr
        .iter()
        .filter_map(|item| {
            let source_url = item.get("sourceUrl")?.as_str()?.to_string();
            Some(RawSourceLink {
                source_name: item
                    .get("sourceName")
                    .and_then(|s| s.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                source_url: decode_allanime_source_url(&source_url),
                priority: item.get("priority").and_then(|p| p.as_f64()).unwrap_or(0.0),
                kind: item
                    .get("type")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect();
    links.sort_by(|a, b| {
        b.priority
            .partial_cmp(&a.priority)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    links
}

// ============================================================================
// `anime_library.json` Persistence
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimeLibraryEntry {
    pub id: String,
    pub title: String,
    pub thumbnail: Option<String>,
    pub added_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimeWatchProgress {
    pub show_id: String,
    pub title: String,
    pub episode: String,
    pub translation: TranslationType,
    pub position_secs: u64,
    pub watched_episodes: HashSet<String>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimeLibrary {
    pub favorites: Vec<AnimeLibraryEntry>,
    pub history: Vec<AnimeWatchProgress>,
    pub preferred_translation: TranslationType,
    pub preferred_player: PlayerKind,
}

impl AnimeLibrary {
    pub fn load(path: &Path) -> Self {
        load_json_or_default(path)
    }

    pub fn save(&self, path: &Path) -> ServiceResult<()> {
        save_json_atomic(path, self)
    }

    pub fn is_favorite(&self, show_id: &str) -> bool {
        self.favorites.iter().any(|f| f.id == show_id)
    }

    pub fn toggle_favorite(&mut self, id: &str, title: &str, thumbnail: Option<String>) -> bool {
        if let Some(pos) = self.favorites.iter().position(|f| f.id == id) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(AnimeLibraryEntry {
                id: id.to_string(),
                title: title.to_string(),
                thumbnail,
                added_at: unix_timestamp_secs(),
            });
            true
        }
    }

    pub fn record_progress(
        &mut self,
        show_id: &str,
        title: &str,
        episode: &str,
        translation: TranslationType,
        position_secs: u64,
    ) {
        let now = unix_timestamp_secs();
        if let Some(entry) = self.history.iter_mut().find(|h| h.show_id == show_id) {
            entry.title = title.to_string();
            entry.episode = episode.to_string();
            entry.translation = translation;
            entry.position_secs = position_secs;
            entry.watched_episodes.insert(episode.to_string());
            entry.updated_at = now;
        } else {
            let mut watched = HashSet::new();
            watched.insert(episode.to_string());
            self.history.push(AnimeWatchProgress {
                show_id: show_id.to_string(),
                title: title.to_string(),
                episode: episode.to_string(),
                translation,
                position_secs,
                watched_episodes: watched,
                updated_at: now,
            });
        }
        self.history.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoko_xor_deobfuscator_roundtrip_and_stream_parse() {
        let payload_json = r#"{"sources":[{"url":"https://cdn.zoko.example/master.m3u8","quality":"1080p","isM3U8":true}]}"#;
        let obf = obfuscate_zoko_payload(payload_json);
        let decoded = deobfuscate_zoko_payload(&obf).expect("deobfuscate");
        assert_eq!(decoded, payload_json);
        let streams = parse_zoko_streams(&decoded).expect("parse streams");
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].url, "https://cdn.zoko.example/master.m3u8");
        assert!(streams[0].is_m3u8);
    }

    #[test]
    fn m3u8_master_parser_extracts_and_sorts_qualities() {
        let m3u8 = r#"#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360,CODECS="avc1.4d401e"
360/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=4500000,RESOLUTION=1920x1080,CODECS="avc1.640028"
https://edge.cdn/1080/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2200000,RESOLUTION=1280x720
/alt/720/index.m3u8
"#;
        let quals = parse_m3u8_master(m3u8, "https://cdn.example.com/hls/master.m3u8");
        assert_eq!(quals.len(), 3);
        assert_eq!(quals[0].label, "1080p");
        assert_eq!(quals[0].url, "https://edge.cdn/1080/index.m3u8");
        assert_eq!(quals[1].label, "720p");
        assert_eq!(quals[1].url, "https://cdn.example.com/alt/720/index.m3u8");
        assert_eq!(quals[2].label, "360p");
        assert_eq!(quals[2].url, "https://cdn.example.com/hls/360/index.m3u8");
    }

    #[test]
    fn allanime_source_xor38_and_library_persistence() {
        let sample = "https://allanime.day/apivtwo/clock?id=123";
        let hex: String = sample
            .as_bytes()
            .iter()
            .map(|b| format!("{:02x}", b ^ 0x38))
            .collect();
        let decoded = decode_allanime_source_url(&format!("--{hex}"));
        assert_eq!(decoded, sample);

        let tmp = std::env::temp_dir().join(format!("qs_anime_lib_{}.json", std::process::id()));
        let mut lib = AnimeLibrary::default();
        assert!(lib.toggle_favorite("show1", "Frieren", None));
        lib.record_progress("show1", "Frieren", "12", TranslationType::Sub, 420);
        lib.save(&tmp).unwrap();
        let reloaded = AnimeLibrary::load(&tmp);
        assert!(reloaded.is_favorite("show1"));
        assert_eq!(reloaded.history[0].episode, "12");
        let _ = std::fs::remove_file(&tmp);
    }
}
