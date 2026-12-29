//! Read-only public Radar feed client for FrostGauge (霜仪).
//!
//! Fetches a single static aggregated JSON document from the repository's own
//! `radar-data` branch (`raw.githubusercontent.com/JQBuilds/FrostGauge/radar-data/radar.json`)
//! using the system `curl` binary and the same proxy settings as `updater.rs`.
//! Zero OAuth, zero API keys, zero keychain reads, and zero direct vendor API calls.

use crate::storage;
use crate::updater;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use url::Url;

pub const RADAR_FEED_URL: &str =
    "https://raw.githubusercontent.com/JQBuilds/FrostGauge/radar-data/radar.json";
const RADAR_SCHEMA_VERSION: u32 = 1;
const RADAR_USER_AGENT: &str = "FrostGauge-Desktop-Radar";
const RADAR_CACHE_FILE: &str = "radar-cache.json";
const RADAR_MAX_BODY_BYTES: usize = 512 * 1024;
const RADAR_DEFAULT_UNREAD_DAYS: i64 = 7;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarSource {
    pub id: String,
    pub name: String,
    pub url: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarForecast {
    pub provider: String,
    pub prob_24h: Option<u32>,
    pub prob_48h: Option<u32>,
    pub confidence: Option<String>,
    pub last_reset_at: Option<String>,
    pub median_days: Option<f64>,
    #[serde(default)]
    pub accelerating: bool,
    pub time_window: Option<String>,
    pub source_name: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarProviderStatus {
    pub provider: String,
    pub indicator: String,
    pub description: String,
    pub updated_at: Option<String>,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarItem {
    pub id: String,
    #[serde(default)]
    pub source_id: String,
    /// "reset" | "release" | "incident"
    pub category: String,
    pub provider: String,
    /// "reset" | "banked_reset" | "policy" | "model" | "cli" | "incident"
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub published_at: String,
    pub usable_until: Option<String>,
    pub scope: Option<String>,
    pub url: Option<String>,
    pub source_name: String,
    pub source_url: String,
    /// "official" | "community"
    #[serde(default = "default_trust")]
    pub trust: String,
}

fn default_trust() -> String {
    "community".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarFeed {
    pub schema_version: u32,
    pub generated_at: String,
    #[serde(default)]
    pub sources: Vec<RadarSource>,
    #[serde(default)]
    pub forecasts: Vec<RadarForecast>,
    #[serde(default)]
    pub provider_status: Vec<RadarProviderStatus>,
    #[serde(default)]
    pub items: Vec<RadarItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RadarSnapshot {
    pub enabled: bool,
    /// "idle" | "refreshing" | "ok" | "error" | "disabled"
    pub status: String,
    pub last_fetched_at: Option<String>,
    pub last_error: Option<String>,
    pub last_seen_at: Option<String>,
    pub unread_count: usize,
    pub feed_url: String,
    pub feed: Option<RadarFeed>,
}

#[derive(Default)]
struct RadarInner {
    feed: Option<RadarFeed>,
    last_fetched_at: Option<String>,
    last_error: Option<String>,
    refreshing: bool,
}

#[derive(Clone, Default)]
pub struct RadarManager {
    inner: Arc<Mutex<RadarInner>>,
    persist_cache: bool,
}

pub fn validate_external_https_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() {
        return Err("Only https:// links are allowed".to_string());
    }
    Ok(parsed.to_string())
}

fn sanitize_https_opt(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| validate_external_https_url(&s).ok())
}

fn sanitize_feed(mut feed: RadarFeed) -> Result<RadarFeed, String> {
    if feed.schema_version != RADAR_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported radar schema version: {}",
            feed.schema_version
        ));
    }
    feed.sources.retain_mut(|s| {
        if let Ok(u) = validate_external_https_url(&s.url) {
            s.url = u;
            true
        } else {
            false
        }
    });
    feed.forecasts.retain_mut(|f| {
        if let Ok(u) = validate_external_https_url(&f.source_url) {
            f.source_url = u;
            true
        } else {
            false
        }
    });
    feed.provider_status.retain_mut(|st| {
        if let Ok(u) = validate_external_https_url(&st.source_url) {
            st.source_url = u;
            true
        } else {
            false
        }
    });
    feed.items.retain_mut(|it| {
        let Ok(src_url) = validate_external_https_url(&it.source_url) else {
            return false;
        };
        it.source_url = src_url;
        it.url = sanitize_https_opt(it.url.take());
        !it.id.trim().is_empty() && !it.title.trim().is_empty() && !it.published_at.trim().is_empty()
    });
    Ok(feed)
}

pub fn parse_radar_feed(raw: &str) -> Result<RadarFeed, String> {
    if raw.len() > RADAR_MAX_BODY_BYTES {
        return Err("Radar feed exceeds maximum allowed size".to_string());
    }
    let parsed: RadarFeed =
        serde_json::from_str(raw).map_err(|e| format!("Invalid radar feed JSON: {e}"))?;
    sanitize_feed(parsed)
}

fn cache_path() -> PathBuf {
    storage::app_data_dir().join(RADAR_CACHE_FILE)
}

fn load_cache_from(path: &Path) -> Option<RadarFeed> {
    let raw = fs::read_to_string(path).ok()?;
    parse_radar_feed(&raw).ok()
}

fn save_cache_to(path: &Path, feed: &RadarFeed) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(bytes) = serde_json::to_vec(feed) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

fn parse_rfc3339(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn compute_unread_count(
    feed: Option<&RadarFeed>,
    last_seen_at: Option<&str>,
    now: DateTime<Utc>,
) -> usize {
    let Some(feed) = feed else {
        return 0;
    };
    let cutoff = last_seen_at
        .and_then(parse_rfc3339)
        .unwrap_or_else(|| now - ChronoDuration::days(RADAR_DEFAULT_UNREAD_DAYS));
    feed.items
        .iter()
        .filter(|item| parse_rfc3339(&item.published_at).is_some_and(|dt| dt > cutoff))
        .count()
}

pub fn latest_item_timestamp(feed: Option<&RadarFeed>) -> Option<String> {
    feed?
        .items
        .iter()
        .filter_map(|i| parse_rfc3339(&i.published_at).map(|dt| (dt, i.published_at.clone())))
        .max_by_key(|(dt, _)| *dt)
        .map(|(_, iso)| iso)
}

impl RadarManager {
    pub fn new_default() -> Self {
        let cached = load_cache_from(&cache_path());
        let last_fetched_at = cached.as_ref().map(|f| f.generated_at.clone());
        Self {
            inner: Arc::new(Mutex::new(RadarInner {
                feed: cached,
                last_fetched_at,
                last_error: None,
                refreshing: false,
            })),
            persist_cache: true,
        }
    }

    pub fn new_demo(feed: RadarFeed) -> Self {
        let last_fetched_at = Some(feed.generated_at.clone());
        Self {
            inner: Arc::new(Mutex::new(RadarInner {
                feed: Some(feed),
                last_fetched_at,
                last_error: None,
                refreshing: false,
            })),
            persist_cache: false,
        }
    }

    pub fn snapshot(&self, enabled: bool, last_seen_at: Option<&str>) -> RadarSnapshot {
        let inner = self.inner.lock().unwrap();
        let status = if !enabled {
            "disabled".to_string()
        } else if inner.refreshing {
            "refreshing".to_string()
        } else if inner.last_error.is_some() {
            "error".to_string()
        } else if inner.feed.is_some() {
            "ok".to_string()
        } else {
            "idle".to_string()
        };
        let unread_count = if enabled {
            compute_unread_count(inner.feed.as_ref(), last_seen_at, Utc::now())
        } else {
            0
        };
        RadarSnapshot {
            enabled,
            status,
            last_fetched_at: inner.last_fetched_at.clone(),
            last_error: inner.last_error.clone(),
            last_seen_at: last_seen_at.map(str::to_string),
            unread_count,
            feed_url: RADAR_FEED_URL.to_string(),
            feed: inner.feed.clone(),
        }
    }

    pub fn mark_refreshing(&self, refreshing: bool) {
        self.inner.lock().unwrap().refreshing = refreshing;
    }

    pub fn latest_seen_candidate(&self) -> Option<String> {
        let inner = self.inner.lock().unwrap();
        latest_item_timestamp(inner.feed.as_ref()).or_else(|| Some(Utc::now().to_rfc3339()))
    }

    pub fn refresh_blocking(
        &self,
        enabled: bool,
        last_seen_at: Option<&str>,
        proxy_mode: &str,
        custom_proxy: Option<&str>,
    ) -> RadarSnapshot {
        if !enabled {
            return self.snapshot(false, last_seen_at);
        }
        let proxy = updater::resolve_proxy(proxy_mode, custom_proxy);
        let mut args = vec![
            "-fsSL".to_string(),
            "--connect-timeout".to_string(),
            "10".to_string(),
            "--max-time".to_string(),
            "20".to_string(),
            "-H".to_string(),
            "Accept: application/json".to_string(),
            "-H".to_string(),
            format!("User-Agent: {RADAR_USER_AGENT}"),
        ];
        args.extend(proxy.args);
        args.push(RADAR_FEED_URL.to_string());

        let result = updater::run_curl(&args).and_then(|out| {
            if !out.status.success() {
                Err(updater::curl_error_message(&out))
            } else {
                let text = String::from_utf8_lossy(&out.stdout);
                parse_radar_feed(&text)
            }
        });

        let now_iso = Utc::now().to_rfc3339();
        let to_save = {
            let mut inner = self.inner.lock().unwrap();
            inner.refreshing = false;
            match result {
                Ok(feed) => {
                    inner.last_fetched_at = Some(now_iso);
                    inner.last_error = None;
                    inner.feed = Some(feed.clone());
                    Some(feed)
                }
                Err(err) => {
                    inner.last_error = Some(err);
                    None
                }
            }
        };
        if self.persist_cache {
            if let Some(feed) = to_save.as_ref() {
                save_cache_to(&cache_path(), feed);
            }
        }
        self.snapshot(enabled, last_seen_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_feed_json() -> &'static str {
        r#"{
          "schema_version": 1,
          "generated_at": "2026-12-28T23:00:00Z",
          "sources": [
            { "id": "codex-reset", "name": "codex-reset.com", "url": "https://codex-reset.com/", "ok": true },
            { "id": "bad", "name": "bad", "url": "javascript:alert(1)", "ok": true }
          ],
          "forecasts": [
            {
              "provider": "codex",
              "prob_24h": 11,
              "prob_48h": 21,
              "confidence": "medium",
              "last_reset_at": "2026-12-28T22:00:00Z",
              "median_days": 1.1,
              "accelerating": true,
              "time_window": "10 PM - 1 AM UTC",
              "source_name": "codex-reset.com",
              "source_url": "https://codex-reset.com/"
            }
          ],
          "provider_status": [
            {
              "provider": "claude",
              "indicator": "none",
              "description": "All Systems Operational",
              "updated_at": "2026-12-28T22:00:00Z",
              "source_url": "https://status.claude.com/"
            }
          ],
          "items": [
            {
              "id": "r1",
              "source_id": "codex-reset",
              "category": "reset",
              "provider": "codex",
              "kind": "reset",
              "title": "Codex reset",
              "summary": "Reset shipped",
              "published_at": "2026-12-28T22:00:00Z",
              "usable_until": null,
              "scope": "all",
              "url": "https://x.com/thsottiaux/status/1",
              "source_name": "codex-reset.com",
              "source_url": "https://codex-reset.com/",
              "trust": "community"
            },
            {
              "id": "r2",
              "source_id": "claude-resets",
              "category": "reset",
              "provider": "claude",
              "kind": "policy",
              "title": "Bad link sanitized",
              "summary": "Promo",
              "published_at": "2026-12-20T00:00:00Z",
              "usable_until": "2027-01-03T23:59:00Z",
              "scope": "paid plans",
              "url": "file:///etc/passwd",
              "source_name": "claude-resets.com",
              "source_url": "https://claude-resets.com/",
              "trust": "community"
            }
          ]
        }"#
    }

    #[test]
    fn parses_valid_feed_and_strips_non_https_urls() {
        let feed = parse_radar_feed(sample_feed_json()).expect("valid feed");
        assert_eq!(feed.sources.len(), 1);
        assert_eq!(feed.items.len(), 2);
        assert_eq!(
            feed.items[0].url.as_deref(),
            Some("https://x.com/thsottiaux/status/1")
        );
        assert!(feed.items[1].url.is_none());
        assert!(validate_external_https_url("http://example.com").is_err());
        assert!(validate_external_https_url("javascript:alert(1)").is_err());
        assert!(validate_external_https_url("https://codex-reset.com/").is_ok());
    }

    #[test]
    fn unread_count_respects_last_seen_and_default_window() {
        let feed = parse_radar_feed(sample_feed_json()).unwrap();
        let now = parse_rfc3339("2026-12-28T23:30:00Z").unwrap();
        assert_eq!(compute_unread_count(Some(&feed), None, now), 1);
        assert_eq!(
            compute_unread_count(Some(&feed), Some("2026-12-19T00:00:00Z"), now),
            2
        );
        assert_eq!(
            compute_unread_count(Some(&feed), Some("2026-12-28T22:00:00Z"), now),
            0
        );
        assert_eq!(
            latest_item_timestamp(Some(&feed)).as_deref(),
            Some("2026-12-28T22:00:00Z")
        );
    }

    #[test]
    fn rejects_unsupported_schema_version() {
        let bad = r#"{"schema_version": 99, "generated_at": "2026-12-28T00:00:00Z"}"#;
        assert!(parse_radar_feed(bad).is_err());
    }
}
