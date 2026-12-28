//! Windows Media Session Control (WinRT SMTC), pure-Rust Spotify `sp_dc` TOTP
//! (`RFC 6238 HMAC-SHA1` + `SHA-256`), and LRCLIB synced LRC lyrics parser.

use crate::util::{WinRtGuard, sha256, totp_sha1, url_encode};
use crate::{SysError, SysResult};
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;

const MAX_ALBUM_ART_BYTES: usize = 8 * 1024 * 1024;

// ============================================================================
// WinRT SMTC Media Poller & Controller
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaPlaybackStatus {
    Closed,
    Opened,
    Changing,
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaSessionInfo {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: MediaPlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    #[serde(skip)]
    pub album_art: Option<Vec<u8>>,
}

impl MediaSessionInfo {
    pub fn is_playing(&self) -> bool {
        self.status == MediaPlaybackStatus::Playing
    }
}

pub struct MediaController;

impl MediaController {
    /// Reads the currently active SMTC media session (including album art bytes if available).
    pub fn current_session(include_art: bool) -> SysResult<Option<MediaSessionInfo>> {
        let _winrt = WinRtGuard::init()?;
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| SysError::win32("SMTC RequestAsync", e))?
            .join()
            .map_err(|e| SysError::win32("SMTC RequestAsync::join", e))?;
        let Ok(session) = mgr.GetCurrentSession() else {
            return Ok(None);
        };
        Ok(Some(read_session(&session, include_art)?))
    }

    pub fn play() -> SysResult<bool> {
        with_current_session(|s| Ok(s.TryPlayAsync()?.join()?))
    }

    pub fn pause() -> SysResult<bool> {
        with_current_session(|s| Ok(s.TryPauseAsync()?.join()?))
    }

    pub fn toggle_play_pause() -> SysResult<bool> {
        with_current_session(|s| Ok(s.TryTogglePlayPauseAsync()?.join()?))
    }

    pub fn next() -> SysResult<bool> {
        with_current_session(|s| Ok(s.TrySkipNextAsync()?.join()?))
    }

    pub fn previous() -> SysResult<bool> {
        with_current_session(|s| Ok(s.TrySkipPreviousAsync()?.join()?))
    }

    pub fn seek_ms(position_ms: u64) -> SysResult<bool> {
        let ticks_100ns = (position_ms as i64).saturating_mul(10_000);
        with_current_session(|s| Ok(s.TryChangePlaybackPositionAsync(ticks_100ns)?.join()?))
    }
}

fn with_current_session<F>(f: F) -> SysResult<bool>
where
    F: FnOnce(&GlobalSystemMediaTransportControlsSession) -> windows_core::Result<bool>,
{
    let _winrt = WinRtGuard::init()?;
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
    let session = mgr
        .GetCurrentSession()
        .map_err(|_| SysError::NotFound("No active SMTC media session".into()))?;
    f(&session).map_err(|e| SysError::win32("SMTC command", e))
}

fn read_session(
    session: &GlobalSystemMediaTransportControlsSession,
    include_art: bool,
) -> SysResult<MediaSessionInfo> {
    let app_id = session
        .SourceAppUserModelId()
        .map(|h| h.to_string())
        .unwrap_or_default();

    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = props.Title().map(|h| h.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
    let album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();

    let playback = session.GetPlaybackInfo()?;
    let status = match playback.PlaybackStatus()? {
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed => MediaPlaybackStatus::Closed,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened => MediaPlaybackStatus::Opened,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing => MediaPlaybackStatus::Changing,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped => MediaPlaybackStatus::Stopped,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => MediaPlaybackStatus::Playing,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => MediaPlaybackStatus::Paused,
        _ => MediaPlaybackStatus::Stopped,
    };

    let controls = playback.Controls();
    let (can_play, can_pause, can_next, can_previous) = match controls {
        Ok(c) => (
            c.IsPlayEnabled().unwrap_or(false),
            c.IsPauseEnabled().unwrap_or(false),
            c.IsNextEnabled().unwrap_or(false),
            c.IsPreviousEnabled().unwrap_or(false),
        ),
        Err(_) => (false, false, false, false),
    };

    let (position_ms, duration_ms) = match session.GetTimelineProperties() {
        Ok(tl) => {
            let pos = tl.Position().map(|t| (t.Duration / 10_000).max(0) as u64).unwrap_or(0);
            let end = tl.EndTime().map(|t| (t.Duration / 10_000).max(0) as u64).unwrap_or(0);
            (pos, end)
        }
        Err(_) => (0, 0),
    };

    let album_art = if include_art {
        read_thumbnail_bytes(&props)
    } else {
        None
    };

    Ok(MediaSessionInfo {
        app_id,
        title,
        artist,
        album,
        status,
        position_ms,
        duration_ms,
        can_play,
        can_pause,
        can_next,
        can_previous,
        album_art,
    })
}

fn read_thumbnail_bytes(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > MAX_ALBUM_ART_BYTES {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()? as usize;
    let mut buf = vec![0u8; loaded];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

// ============================================================================
// Synced LRC Lyrics Data & Parser
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LrcLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SyncedLyrics {
    pub lines: Vec<LrcLine>,
    pub plain_text: Option<String>,
    pub source: String,
}

impl SyncedLyrics {
    /// Returns the index of the active line at `position_ms` using binary search.
    pub fn active_line_index(&self, position_ms: u64) -> Option<usize> {
        if self.lines.is_empty() {
            return None;
        }
        let idx = self.lines.partition_point(|l| l.time_ms <= position_ms);
        if idx == 0 { None } else { Some(idx - 1) }
    }
}

/// Parses standard & enhanced LRC timestamps (`[mm:ss.xx]`, `[mm:ss.xxx]`, multi-tag lines, `[offset:...]`).
pub fn parse_lrc(raw: &str, source: &str) -> SyncedLyrics {
    let mut offset_ms: i64 = 0;
    let mut lines: Vec<LrcLine> = Vec::new();
    let mut plain = Vec::new();

    for raw_line in raw.lines() {
        let mut rest = raw_line.trim();
        if rest.is_empty() {
            continue;
        }

        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                timestamps.push(ms);
                rest = rest[close + 1..].trim_start();
            } else if let Some(off_str) = tag.strip_prefix("offset:") {
                if let Ok(off) = off_str.trim().parse::<i64>() {
                    offset_ms = off;
                }
                rest = rest[close + 1..].trim_start();
            } else {
                // Metadata tag such as [ar:...] or [ti:...]
                rest = "";
                break;
            }
        }

        let text = rest.trim().to_string();
        if !timestamps.is_empty() {
            for ts in timestamps {
                let adjusted = (ts as i64 - offset_ms).max(0) as u64;
                lines.push(LrcLine {
                    time_ms: adjusted,
                    text: text.clone(),
                });
            }
            if !text.is_empty() {
                plain.push(text);
            }
        }
    }

    lines.sort_by_key(|l| l.time_ms);
    SyncedLyrics {
        lines,
        plain_text: if plain.is_empty() { None } else { Some(plain.join("\n")) },
        source: source.to_string(),
    }
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (min_s, sec_part) = tag.split_once(':')?;
    let mins = min_s.trim().parse::<u64>().ok()?;
    let (sec_s, frac_ms) = if let Some((s, f)) = sec_part.split_once('.') {
        let sec = s.trim().parse::<u64>().ok()?;
        let digits = f.trim();
        let ms = match digits.len() {
            0 => 0,
            1 => digits.parse::<u64>().ok()? * 100,
            2 => digits.parse::<u64>().ok()? * 10,
            _ => digits[..3].parse::<u64>().ok()?,
        };
        (sec, ms)
    } else {
        (sec_part.trim().parse::<u64>().ok()?, 0)
    };
    Some(mins * 60_000 + sec_s * 1_000 + frac_ms)
}

// ============================================================================
// Pure-Rust Spotify `sp_dc` TOTP (`RFC 6238 HMAC-SHA1` + `SHA-256`)
// ============================================================================

/// Spotify Web Player TOTP ciphered secret (`ver 5`) XOR-transformed with `(idx % 33) + 9`.
const SPOTIFY_TOTP_CIPHER: [u8; 22] = [
    12, 56, 76, 33, 88, 44, 88, 33, 78, 78, 11, 66, 22, 22, 55, 69, 54, 43, 62, 56, 77, 10,
];

/// Derives the Spotify TOTP secret bytes via the XOR cipher transform.
pub fn derive_spotify_totp_secret(cipher: &[u8]) -> Vec<u8> {
    let transformed: String = cipher
        .iter()
        .enumerate()
        .map(|(i, &b)| (b ^ (((i % 33) + 9) as u8)).to_string())
        .collect();
    transformed.into_bytes()
}

/// Generates a 6-digit RFC 6238 HMAC-SHA1 TOTP code for Spotify token authentication.
pub fn generate_spotify_totp(unix_secs: u64) -> String {
    let secret = derive_spotify_totp_secret(&SPOTIFY_TOTP_CIPHER);
    totp_sha1(&secret, unix_secs, 30, 6)
}

/// Computes a stable SHA-256 cache key hex digest for `(artist, title)`.
pub fn lyrics_cache_key_sha256(artist: &str, title: &str) -> String {
    let input = format!(
        "{}::{}",
        artist.trim().to_ascii_lowercase(),
        title.trim().to_ascii_lowercase()
    );
    let hash = sha256(input.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in hash {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

#[derive(Debug, Deserialize)]
struct SpotifyServerTimeResp {
    #[serde(rename = "serverTime")]
    server_time: u64,
}

#[derive(Debug, Deserialize)]
struct SpotifyTokenResp {
    #[serde(rename = "accessToken")]
    access_token: String,
    #[serde(rename = "accessTokenExpirationTimestampMs")]
    expiration_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct SpotifyColorLyricsResp {
    lyrics: Option<SpotifyLyricsBody>,
}

#[derive(Debug, Deserialize)]
struct SpotifyLyricsBody {
    #[serde(rename = "syncType")]
    sync_type: Option<String>,
    lines: Vec<SpotifyLyricLine>,
}

#[derive(Debug, Deserialize)]
struct SpotifyLyricLine {
    #[serde(rename = "startTimeMs")]
    start_time_ms: String,
    words: String,
}

/// Native pure-Rust Spotify color-lyrics client authenticated with `sp_dc` cookie + RFC 6238 TOTP.
pub struct SpotifyLyricsClient {
    sp_dc: String,
    agent: ureq::Agent,
    cached_token: Option<(String, u64)>,
}

impl SpotifyLyricsClient {
    pub fn new(sp_dc: impl Into<String>) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .build();
        Self {
            sp_dc: sp_dc.into(),
            agent: config.into(),
            cached_token: None,
        }
    }

    pub fn is_configured(&self) -> bool {
        !self.sp_dc.trim().is_empty()
    }

    fn server_unix_secs(&self) -> u64 {
        if let Ok(mut resp) = self
            .agent
            .get("https://open.spotify.com/api/server-time")
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call()
        {
            if let Ok(parsed) = read_json_body::<SpotifyServerTimeResp>(&mut resp) {
                return parsed.server_time;
            }
        }
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    pub fn access_token(&mut self) -> SysResult<String> {
        if !self.is_configured() {
            return Err(SysError::InvalidArg("sp_dc cookie is empty".into()));
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        if let Some((tok, exp)) = &self.cached_token {
            if *exp > now_ms + 30_000 {
                return Ok(tok.clone());
            }
        }

        let server_secs = self.server_unix_secs();
        let totp = generate_spotify_totp(server_secs);
        let url = format!(
            "https://open.spotify.com/api/token?reason=transport&productType=web-player&totp={totp}&totpServer={totp}&totpVer=5&sTime={server_secs}&cTime={server_secs}"
        );
        let cookie = format!("sp_dc={}", self.sp_dc.trim());
        let mut resp = self
            .agent
            .get(&url)
            .header("Cookie", &cookie)
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .header("App-Platform", "WebPlayer")
            .call()
            .map_err(|e| SysError::Network(format!("Spotify token: {e}")))?;

        let token_json: SpotifyTokenResp = read_json_body(&mut resp)?;
        let exp = token_json.expiration_ms.unwrap_or(now_ms + 300_000);
        self.cached_token = Some((token_json.access_token.clone(), exp));
        Ok(token_json.access_token)
    }

    pub fn fetch_track_lyrics(&mut self, track_id: &str) -> SysResult<SyncedLyrics> {
        let token = self.access_token()?;
        let url = format!(
            "https://spclient.wg.spotify.com/color-lyrics/v2/track/{}?format=json&market=from_token",
            url_encode(track_id)
        );
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .header("App-Platform", "WebPlayer")
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .call()
            .map_err(|e| SysError::Network(format!("Spotify color-lyrics: {e}")))?;

        let parsed: SpotifyColorLyricsResp = read_json_body(&mut resp)?;
        let body = parsed
            .lyrics
            .ok_or_else(|| SysError::NotFound("No Spotify lyrics for track".into()))?;
        let is_synced = body.sync_type.as_deref() == Some("LINE_SYNCED");
        let mut lines = Vec::new();
        let mut plain = Vec::new();
        for line in body.lines {
            plain.push(line.words.clone());
            if is_synced {
                if let Ok(ms) = line.start_time_ms.parse::<u64>() {
                    lines.push(LrcLine {
                        time_ms: ms,
                        text: line.words,
                    });
                }
            }
        }
        Ok(SyncedLyrics {
            lines,
            plain_text: Some(plain.join("\n")),
            source: "spotify".into(),
        })
    }

    /// Searches Spotify for a track ID matching `artist` + `title`, then fetches synced lyrics.
    pub fn fetch_lyrics_by_query(&mut self, artist: &str, title: &str) -> SysResult<SyncedLyrics> {
        let token = self.access_token()?;
        let q = format!("track:{title} artist:{artist}");
        let url = format!(
            "https://api.spotify.com/v1/search?q={}&type=track&limit=1",
            url_encode(&q)
        );
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|e| SysError::Network(format!("Spotify search: {e}")))?;
        let v: serde_json::Value = read_json_body(&mut resp)?;
        let track_id = v["tracks"]["items"][0]["id"]
            .as_str()
            .ok_or_else(|| SysError::NotFound("Spotify search returned no track".into()))?
            .to_string();
        self.fetch_track_lyrics(&track_id)
    }
}

// ============================================================================
// LRCLIB Client (`https://lrclib.net/api/get` & `/api/search`)
// ============================================================================

#[derive(Debug, Deserialize)]
struct LrclibTrack {
    duration: Option<f64>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

pub struct LrclibClient {
    agent: ureq::Agent,
}

impl Default for LrclibClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LrclibClient {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .build();
        Self {
            agent: config.into(),
        }
    }

    pub fn fetch(
        &self,
        title: &str,
        artist: &str,
        album: Option<&str>,
        duration_secs: Option<u64>,
    ) -> SysResult<SyncedLyrics> {
        let mut get_url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            url_encode(title),
            url_encode(artist)
        );
        if let Some(alb) = album.filter(|s| !s.trim().is_empty()) {
            get_url.push_str("&album_name=");
            get_url.push_str(&url_encode(alb));
        }
        if let Some(dur) = duration_secs.filter(|&d| d > 0) {
            get_url.push_str(&format!("&duration={dur}"));
        }

        if let Ok(mut resp) = self
            .agent
            .get(&get_url)
            .header("User-Agent", "quickshell-win/0.1.0")
            .call()
        {
            if let Ok(track) = read_json_body::<LrclibTrack>(&mut resp) {
                if let Some(lyr) = track_to_synced_lyrics(track) {
                    return Ok(lyr);
                }
            }
        }

        // Fallback to `/api/search`
        let q = format!("{artist} {title}");
        let search_url = format!("https://lrclib.net/api/search?q={}", url_encode(&q));
        let mut resp = self
            .agent
            .get(&search_url)
            .header("User-Agent", "quickshell-win/0.1.0")
            .call()
            .map_err(|e| SysError::Network(format!("LRCLIB search: {e}")))?;

        let mut list: Vec<LrclibTrack> = read_json_body(&mut resp)?;

        if let Some(target_dur) = duration_secs {
            list.sort_by_key(|t| {
                let has_sync = t.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty());
                let diff = t
                    .duration
                    .map(|d| (d - target_dur as f64).abs() as u64)
                    .unwrap_or(999);
                (!has_sync, diff)
            });
        }
        for track in list {
            if let Some(lyr) = track_to_synced_lyrics(track) {
                return Ok(lyr);
            }
        }
        Err(SysError::NotFound("No lyrics found on LRCLIB".into()))
    }
}

fn read_json_body<T: serde::de::DeserializeOwned>(
    resp: &mut ureq::http::Response<ureq::Body>,
) -> SysResult<T> {
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| SysError::Network(format!("HTTP body read: {e}")))?;
    serde_json::from_str(&text).map_err(|e| SysError::Parse(format!("JSON decode: {e}")))
}

fn track_to_synced_lyrics(track: LrclibTrack) -> Option<SyncedLyrics> {
    if let Some(synced) = track.synced_lyrics.filter(|s| !s.trim().is_empty()) {
        let mut parsed = parse_lrc(&synced, "lrclib");
        if parsed.plain_text.is_none() {
            parsed.plain_text = track.plain_lyrics.clone();
        }
        if !parsed.lines.is_empty() || parsed.plain_text.is_some() {
            return Some(parsed);
        }
    }
    track.plain_lyrics.filter(|s| !s.trim().is_empty()).map(|plain| SyncedLyrics {
        lines: Vec::new(),
        plain_text: Some(plain),
        source: "lrclib-plain".into(),
    })
}

/// Fetches synced lyrics, preferring Spotify (`sp_dc`) when provided and falling back to LRCLIB.
pub fn fetch_synced_lyrics(
    sp_dc: Option<&str>,
    title: &str,
    artist: &str,
    album: Option<&str>,
    duration_secs: Option<u64>,
) -> SysResult<SyncedLyrics> {
    if let Some(cookie) = sp_dc.filter(|s| !s.trim().is_empty()) {
        let mut sp = SpotifyLyricsClient::new(cookie);
        if let Ok(lyrics) = sp.fetch_lyrics_by_query(artist, title) {
            if !lyrics.lines.is_empty() {
                return Ok(lyrics);
            }
        }
    }
    LrclibClient::new().fetch(title, artist, album, duration_secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{hmac_sha1, sha1};

    #[test]
    fn rfc_sha1_hmac_sha256_and_totp_vectors() {
        // RFC 3174 SHA-1("abc")
        let s1 = sha1(b"abc");
        let s1_hex: String = s1.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(s1_hex, "a9993e364706816aba3e25717850c26c9cd0d89d");

        // RFC 2202 HMAC-SHA1 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let hm = hmac_sha1(b"Jefe", b"what do ya want for nothing?");
        let hm_hex: String = hm.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hm_hex, "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79");

        // FIPS 180-4 SHA-256("abc")
        assert_eq!(
            sha256(b"abc"),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
                0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
                0xf2, 0x00, 0x15, 0xad
            ]
        );

        // RFC 6238 Appendix B SHA-1 test vector at T=59s (8 digits) => "94287082"
        let rfc_secret = b"12345678901234567890";
        assert_eq!(totp_sha1(rfc_secret, 59, 30, 8), "94287082");
        assert_eq!(generate_spotify_totp(1_700_000_000).len(), 6);
    }

    #[test]
    fn lrc_parser_handles_multi_timestamps_offset_and_lookup() {
        let raw = "[ar:Artist]\n[offset:500]\n[00:10.50][00:30.00]Chorus line\n[00:05.00]Intro";
        let parsed = parse_lrc(raw, "test");
        assert_eq!(parsed.lines.len(), 3);
        assert_eq!(parsed.lines[0].time_ms, 4_500);
        assert_eq!(parsed.lines[0].text, "Intro");
        assert_eq!(parsed.lines[1].time_ms, 10_000);
        assert_eq!(parsed.lines[2].time_ms, 29_500);
        assert_eq!(parsed.active_line_index(4_000), None);
        assert_eq!(parsed.active_line_index(4_500), Some(0));
        assert_eq!(parsed.active_line_index(12_000), Some(1));
    }
}
