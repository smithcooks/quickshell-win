//! GitHub contribution heatmap fetcher (`https://github-contributions-api.jogruber.de/v4/<author>`).

use crate::html::url_encode;
use crate::util::{USER_AGENT, http_agent, read_json_response, today_ymd_utc};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_GITHUB_API_BASE: &str = "https://github-contributions-api.jogruber.de/v4";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContributionDay {
    pub date: String,
    pub count: u32,
    pub level: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GithubHeatmap {
    pub author: String,
    pub total_365: u32,
    pub days: Vec<ContributionDay>,
    pub max_count: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawContributionDay {
    pub date: String,
    pub count: u32,
    #[serde(default)]
    pub level: u8,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct GithubApiResponse {
    contributions: Vec<RawContributionDay>,
}

/// Maps daily commit/contribution count to heatmap level `0..=4`:
/// `0` -> 0, `1..=3` -> 1, `4..=6` -> 2, `7..=9` -> 3, `>=10` -> 4.
pub fn contribution_level(count: u32) -> u8 {
    match count {
        0 => 0,
        1..=3 => 1,
        4..=6 => 2,
        7..=9 => 3,
        _ => 4,
    }
}

/// Computes the 365-day total and last 280 days (with levels `0..=4`) from raw API entries.
/// If `max_date_inclusive` is `Some("YYYY-MM-DD")`, future dates after it are excluded.
pub fn aggregate_contributions(
    author: &str,
    raw: &[RawContributionDay],
    max_date_inclusive: Option<&str>,
) -> GithubHeatmap {
    let mut by_date: BTreeMap<&str, u32> = BTreeMap::new();
    for entry in raw {
        if let Some(max_d) = max_date_inclusive {
            if entry.date.as_str() > max_d {
                continue;
            }
        }
        *by_date.entry(entry.date.as_str()).or_insert(0) += entry.count;
    }

    let sorted: Vec<(&str, u32)> = by_date.into_iter().collect();
    let start_365 = sorted.len().saturating_sub(365);
    let total_365: u32 = sorted[start_365..].iter().map(|&(_, c)| c).sum();

    let start_280 = sorted.len().saturating_sub(280);
    let mut max_count = 0u32;
    let days: Vec<ContributionDay> = sorted[start_280..]
        .iter()
        .map(|&(date, count)| {
            max_count = max_count.max(count);
            ContributionDay {
                date: date.to_string(),
                count,
                level: contribution_level(count),
            }
        })
        .collect();

    GithubHeatmap {
        author: author.to_string(),
        total_365,
        days,
        max_count,
    }
}

#[derive(Debug, Clone)]
pub struct GithubClient {
    base_url: String,
    agent: ureq::Agent,
}

impl Default for GithubClient {
    fn default() -> Self {
        Self::new()
    }
}

impl GithubClient {
    pub fn new() -> Self {
        Self {
            base_url: DEFAULT_GITHUB_API_BASE.to_string(),
            agent: http_agent(15),
        }
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            agent: http_agent(15),
        }
    }

    pub fn fetch_contributions(&self, author: &str) -> ServiceResult<GithubHeatmap> {
        let trimmed = author.trim();
        if trimmed.is_empty() {
            return Err(ServiceError::InvalidArg("GitHub author is empty".into()));
        }
        let url = format!("{}/{}", self.base_url, url_encode(trimmed));
        let resp = self
            .agent
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("GitHub contributions: {e}")))?;
        let parsed: GithubApiResponse = read_json_response(resp, "GitHub contributions")?;
        let today = today_ymd_utc();
        Ok(aggregate_contributions(
            trimmed,
            &parsed.contributions,
            Some(&today),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_match_specification_thresholds() {
        assert_eq!(contribution_level(0), 0);
        assert_eq!(contribution_level(1), 1);
        assert_eq!(contribution_level(3), 1);
        assert_eq!(contribution_level(4), 2);
        assert_eq!(contribution_level(6), 2);
        assert_eq!(contribution_level(7), 3);
        assert_eq!(contribution_level(9), 3);
        assert_eq!(contribution_level(10), 4);
        assert_eq!(contribution_level(42), 4);
    }

    #[test]
    fn aggregates_365_total_and_last_280_days() {
        // Build 400 days: days 0..35 have count=1 (outside 365 window),
        // days 35..120 (85 days) have count=2 (inside 365, outside 280),
        // days 120..400 (280 days) have count=10 (level 4).
        let mut raw = Vec::new();
        for i in 0..400u32 {
            let y = 2025 + i / 365;
            let rem = i % 365;
            let m = rem / 28 + 1;
            let d = rem % 28 + 1;
            let date = format!("{y:04}-{m:02}-{d:02}");
            let count = if i < 35 {
                1
            } else if i < 120 {
                2
            } else {
                10
            };
            raw.push(RawContributionDay {
                date,
                count,
                level: 0,
            });
        }
        let map = aggregate_contributions("dhrruvsharma", &raw, None);
        assert_eq!(map.days.len(), 280);
        assert_eq!(map.total_365, 85 * 2 + 280 * 10);
        assert_eq!(map.max_count, 10);
        assert!(map.days.iter().all(|d| d.level == 4));
    }
}
