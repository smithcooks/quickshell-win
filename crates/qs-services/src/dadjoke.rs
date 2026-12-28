//! Dad Joke / Quote fetcher (`https://icanhazdadjoke.com/`) with local `assets/data/quotes.txt` fallback.

use crate::util::{USER_AGENT, http_agent, read_text_response, unix_timestamp_millis};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const ICHANHAZ_URL: &str = "https://icanhazdadjoke.com/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuoteSource {
    Online,
    LocalFallback,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteResult {
    pub text: String,
    pub source: QuoteSource,
}

/// Loads fallback quotes from `assets/data/quotes.txt`, trimming whitespace and trailing `;`.
pub fn load_fallback_quotes(path: &Path) -> ServiceResult<Vec<String>> {
    let raw = fs::read_to_string(path)?;
    let quotes: Vec<String> = raw
        .lines()
        .map(|l| l.trim().trim_end_matches(';').trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    if quotes.is_empty() {
        return Err(ServiceError::NotFound(format!(
            "No quotes found in {}",
            path.display()
        )));
    }
    Ok(quotes)
}

#[derive(Debug)]
pub struct DadJokeClient {
    endpoint: String,
    fallback_path: PathBuf,
    agent: ureq::Agent,
    counter: AtomicUsize,
}

impl DadJokeClient {
    pub fn new(fallback_path: PathBuf) -> Self {
        Self {
            endpoint: ICHANHAZ_URL.to_string(),
            fallback_path,
            agent: http_agent(8),
            counter: AtomicUsize::new(0),
        }
    }

    pub fn with_endpoint(endpoint: impl Into<String>, fallback_path: PathBuf) -> Self {
        Self {
            endpoint: endpoint.into(),
            fallback_path,
            agent: http_agent(8),
            counter: AtomicUsize::new(0),
        }
    }

    /// Fetches a dad joke online (`Accept: text/plain`); falls back to `quotes.txt` on any error.
    pub fn fetch_or_fallback(&self) -> ServiceResult<QuoteResult> {
        if let Ok(text) = self.fetch_online() {
            return Ok(QuoteResult {
                text,
                source: QuoteSource::Online,
            });
        }
        self.pick_fallback()
    }

    pub fn fetch_online(&self) -> ServiceResult<String> {
        let resp = self
            .agent
            .get(&self.endpoint)
            .header("Accept", "text/plain")
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("icanhazdadjoke: {e}")))?;
        let text = read_text_response(resp, "icanhazdadjoke")?;
        let cleaned = text.trim().to_string();
        if cleaned.is_empty() {
            return Err(ServiceError::Parse("icanhazdadjoke returned empty body".into()));
        }
        Ok(cleaned)
    }

    pub fn pick_fallback(&self) -> ServiceResult<QuoteResult> {
        let quotes = load_fallback_quotes(&self.fallback_path)?;
        let step = self.counter.fetch_add(1, Ordering::Relaxed) as u64;
        let idx = ((unix_timestamp_millis().wrapping_add(step)) as usize) % quotes.len();
        Ok(QuoteResult {
            text: quotes[idx].clone(),
            source: QuoteSource::LocalFallback,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_repo_quotes_txt_and_falls_back_when_offline() {
        let quotes_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("data")
            .join("quotes.txt");
        let list = load_fallback_quotes(&quotes_path).expect("assets/data/quotes.txt loads");
        assert!(list.len() >= 5);
        assert!(list.iter().all(|q| !q.ends_with(';')));

        // Unreachable local closed port triggers local fallback cleanly
        let client = DadJokeClient::with_endpoint("http://127.0.0.1:9/unreachable", quotes_path);
        let q = client.fetch_or_fallback().expect("fallback succeeds");
        assert_eq!(q.source, QuoteSource::LocalFallback);
        assert!(!q.text.is_empty());
    }
}
