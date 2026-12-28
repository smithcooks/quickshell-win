//! Network services, media/reader scrapers, Material You palette worker,
//! Ollama/Aikira backends, Wallhaven/Steam Workshop, and Windows Named Pipe IPC.

#![allow(clippy::too_many_arguments)]

mod util;

pub mod aikira;
pub mod anime;
pub mod dadjoke;
pub mod github;
pub mod html;
pub mod ipc_server;
pub mod manga;
pub mod novel;
pub mod ollama;
pub mod palette_worker;
pub mod wallhaven;

use qs_core::paths::AppPaths;
use std::fmt;

/// Unified error type returned by all services in `qs-services`.
#[derive(Debug, Clone)]
pub enum ServiceError {
    Io(String),
    Network(String),
    Http { status: u16, message: String },
    Parse(String),
    NotFound(String),
    Cancelled,
    InvalidArg(String),
    Process(String),
    Win32 { context: &'static str, code: i32, message: String },
    Sys(qs_sys::SysError),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::Network(msg) => write!(f, "Network error: {msg}"),
            Self::Http { status, message } => write!(f, "HTTP {status}: {message}"),
            Self::Parse(msg) => write!(f, "Parse error: {msg}"),
            Self::NotFound(msg) => write!(f, "Not found: {msg}"),
            Self::Cancelled => write!(f, "Operation cancelled"),
            Self::InvalidArg(msg) => write!(f, "Invalid argument: {msg}"),
            Self::Process(msg) => write!(f, "Process error: {msg}"),
            Self::Win32 {
                context,
                code,
                message,
            } => write!(f, "{context}: {message} (0x{code:08x})"),
            Self::Sys(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<std::io::Error> for ServiceError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<serde_json::Error> for ServiceError {
    fn from(e: serde_json::Error) -> Self {
        Self::Parse(e.to_string())
    }
}

impl From<windows_core::Error> for ServiceError {
    fn from(e: windows_core::Error) -> Self {
        Self::Win32 {
            context: "Windows API",
            code: e.code().0,
            message: e.message().to_string(),
        }
    }
}

impl From<qs_sys::SysError> for ServiceError {
    fn from(e: qs_sys::SysError) -> Self {
        Self::Sys(e)
    }
}

pub type ServiceResult<T> = Result<T, ServiceError>;

pub fn services_ready() -> bool {
    true
}

/// Centralized coordinator owning all `qs-services` clients and persisted backing files.
pub struct ServiceHub {
    pub paths: AppPaths,
    pub wallhaven: wallhaven::WallhavenClient,
    pub palette_worker: palette_worker::PaletteWorker,
    pub github: github::GithubClient,
    pub dadjoke: dadjoke::DadJokeClient,
    pub anime: anime::AnimeClient,
    pub manga: manga::MangaClient,
    pub novel: novel::NovelClient,
    pub ollama: ollama::OllamaClient,
    pub aikira: aikira::AikiraBackend,
}

impl ServiceHub {
    pub fn new(paths: AppPaths) -> ServiceResult<Self> {
        paths.ensure_all()?;
        let palette_cache = paths.cache_dir.join("wallpaper-palettes.json");
        let quotes_fallback = paths.assets_dir.join("data").join("quotes.txt");
        let novel_cache_dir = paths.cache_dir.join("novel_chapters");
        let aikira_db = paths.data_dir.join("aikira_db.json");

        Ok(Self {
            wallhaven: wallhaven::WallhavenClient::new(),
            palette_worker: palette_worker::PaletteWorker::new(palette_cache),
            github: github::GithubClient::new(),
            dadjoke: dadjoke::DadJokeClient::new(quotes_fallback),
            anime: anime::AnimeClient::new(),
            manga: manga::MangaClient::new(),
            novel: novel::NovelClient::new(novel_cache_dir),
            ollama: ollama::OllamaClient::new(),
            aikira: aikira::AikiraBackend::open(aikira_db),
            paths,
        })
    }

    pub fn from_default_paths() -> ServiceResult<Self> {
        Self::new(AppPaths::resolve())
    }

    pub fn anime_library_path(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("anime_library.json")
    }

    pub fn manga_library_path(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("manga_library.json")
    }

    pub fn novel_library_path(&self) -> std::path::PathBuf {
        self.paths.data_dir.join("novel_library.json")
    }
}
