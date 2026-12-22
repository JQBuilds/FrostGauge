//! Manual GitHub Releases update entry + OS proxy detection helpers for FrostGauge (霜仪).
//!
//! Automatic in-app downloading, upstream release endpoints, and signed self-replacement are
//! intentionally disabled. Updates are always manual via JQBuilds/FrostGauge Releases.

use chrono::Utc;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime};
use url::Url;

pub const GITHUB_RELEASES_LATEST_URL: &str = "https://github.com/JQBuilds/FrostGauge/releases";

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatusSnapshot {
    pub current_version: String,
    /// Always "manual_only" in FrostGauge (in-app auto-replace is disabled).
    pub status: String,
    pub available_version: Option<String>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub can_auto_install: bool,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub last_checked_at: Option<String>,
    pub last_error: Option<String>,
    pub detected_system_proxy: Option<String>,
    pub effective_proxy: Option<String>,
    pub skipped: bool,
    pub pubkey_configured: bool,
}

#[derive(Default)]
struct UpdaterInner {
    last_checked_at: Option<String>,
}

#[derive(Clone, Default)]
pub struct UpdateManager {
    inner: Arc<Mutex<UpdaterInner>>,
}

impl UpdateManager {
    pub fn snapshot<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        _skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        let last_checked_at = self.inner.lock().unwrap().last_checked_at.clone();
        UpdateStatusSnapshot {
            current_version: app.package_info().version.to_string(),
            status: "manual_only".to_string(),
            available_version: None,
            notes: None,
            pub_date: None,
            can_auto_install: false,
            downloaded_bytes: 0,
            total_bytes: None,
            last_checked_at,
            last_error: None,
            detected_system_proxy: None,
            effective_proxy: None,
            skipped: false,
            pubkey_configured: false,
        }
    }

    pub async fn snapshot_async<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        self.snapshot(app, skipped_version)
    }

    pub async fn check_for_updates<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        _proxy_mode: &str,
        _custom_proxy: Option<&str>,
        skipped_version: Option<&str>,
    ) -> UpdateStatusSnapshot {
        {
            let mut guard = self.inner.lock().unwrap();
            guard.last_checked_at = Some(Utc::now().to_rfc3339());
        }
        let snap = self.snapshot(app, skipped_version);
        let _ = app.emit_to("main", "update-status-changed", &snap);
        snap
    }

    pub async fn download_and_install<R: Runtime>(
        &self,
        _app: &AppHandle<R>,
        _proxy_mode: &str,
        _custom_proxy: Option<&str>,
        _skipped_version: Option<&str>,
    ) -> Result<UpdateStatusSnapshot, String> {
        Err(format!(
            "Automatic in-app replacement is disabled in FrostGauge. Please download releases manually from {GITHUB_RELEASES_LATEST_URL}."
        ))
    }
}

pub fn normalize_proxy_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Proxy URL is empty".to_string());
    }
    let candidate = if let Some(rest) = trimmed
        .strip_prefix("socks://")
        .or_else(|| trimmed.strip_prefix("SOCKS://"))
    {
        format!("socks5h://{rest}")
    } else if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let parsed = Url::parse(&candidate).map_err(|e| format!("Invalid proxy URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" | "socks5" | "socks5h" => {
            if parsed.host_str().is_none() || parsed.path().starts_with("//") {
                return Err("Invalid proxy URL host".to_string());
            }
            Ok(parsed)
        }
        other => Err(format!("Unsupported proxy scheme: {other}")),
    }
}

#[allow(dead_code)]
fn format_host_port(host: &str, port: &str) -> String {
    let host = host.trim();
    let port = port.trim();
    if host.contains(':') && !host.starts_with('[') && !host.ends_with(']') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[allow(dead_code)]
fn normalize_no_proxy_entries<'a>(raw_entries: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut cleaned: Vec<String> = Vec::new();
    for raw in raw_entries {
        for part in raw.split([',', ';']) {
            for token in part.split_whitespace() {
                let trimmed = token.trim();
                if trimmed.is_empty()
                    || trimmed == "*"
                    || trimmed.eq_ignore_ascii_case("<local>")
                {
                    continue;
                }
                if !cleaned
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(trimmed))
                {
                    cleaned.push(trimmed.to_string());
                }
            }
        }
    }
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.join(","))
    }
}

#[allow(dead_code)]
pub fn parse_macos_scutil_proxy(output: &str) -> Option<String> {
    let mut https_enabled = false;
    let mut https_host = String::new();
    let mut https_port = String::new();
    let mut http_enabled = false;
    let mut http_host = String::new();
    let mut http_port = String::new();
    let mut socks_enabled = false;
    let mut socks_host = String::new();
    let mut socks_port = String::new();

    for line in output.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "HTTPSEnable" => https_enabled = val == "1",
            "HTTPSProxy" => https_host = val.to_string(),
            "HTTPSPort" => https_port = val.to_string(),
            "HTTPEnable" => http_enabled = val == "1",
            "HTTPProxy" => http_host = val.to_string(),
            "HTTPPort" => http_port = val.to_string(),
            "SOCKSEnable" => socks_enabled = val == "1",
            "SOCKSProxy" => socks_host = val.to_string(),
            "SOCKSPort" => socks_port = val.to_string(),
            _ => {}
        }
    }

    if https_enabled && !https_host.is_empty() && !https_port.is_empty() {
        let candidate = format!("http://{}", format_host_port(&https_host, &https_port));
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    if http_enabled && !http_host.is_empty() && !http_port.is_empty() {
        let candidate = format!("http://{}", format_host_port(&http_host, &http_port));
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    if socks_enabled && !socks_host.is_empty() && !socks_port.is_empty() {
        let candidate = format!("socks5h://{}", format_host_port(&socks_host, &socks_port));
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    None
}

#[allow(dead_code)]
pub fn parse_macos_scutil_no_proxy(output: &str) -> Option<String> {
    let mut in_exceptions = false;
    let mut items: Vec<&str> = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if !in_exceptions {
            if let Some((k, v)) = trimmed.split_once(':') {
                if k.trim() == "ExceptionsList" && v.contains('{') {
                    in_exceptions = true;
                }
            }
            continue;
        }

        if trimmed.starts_with('}') {
            in_exceptions = false;
            continue;
        }

        if let Some((idx, val)) = trimmed.split_once(':') {
            let idx = idx.trim();
            if !idx.is_empty() && idx.chars().all(|c| c.is_ascii_digit()) {
                items.push(val.trim());
            }
        }
    }

    normalize_no_proxy_entries(items)
}

#[allow(dead_code)]
pub fn parse_windows_proxy_override(raw: &str) -> Option<String> {
    normalize_no_proxy_entries(std::iter::once(raw))
}

#[allow(dead_code)]
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return normalize_proxy_url(trimmed).ok().map(|u| u.to_string());
    }

    let mut https_val = None;
    let mut http_val = None;
    let mut socks_val = None;
    for part in trimmed.split(';') {
        let Some((scheme, addr)) = part.split_once('=') else {
            continue;
        };
        let addr = addr.trim();
        if addr.is_empty() {
            continue;
        }
        let formatted = |default_prefix: &str| {
            if addr.contains("://") {
                addr.to_string()
            } else {
                format!("{default_prefix}://{addr}")
            }
        };
        match scheme.trim().to_ascii_lowercase().as_str() {
            "https" => https_val = Some(formatted("http")),
            "http" => http_val = Some(formatted("http")),
            "socks" | "socks5" => socks_val = Some(formatted("socks5h")),
            _ => {}
        }
    }

    for candidate in [https_val, http_val, socks_val].into_iter().flatten() {
        if let Ok(url) = normalize_proxy_url(&candidate) {
            return Some(url.to_string());
        }
    }
    None
}

#[cfg(target_os = "macos")]
pub fn detect_os_system_proxy() -> Option<String> {
    if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(proxy) = parse_macos_scutil_proxy(&text) {
                return Some(proxy);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub fn detect_os_system_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    if let Ok(out) = out {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut enabled = false;
            let mut server = String::new();
            for line in text.lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 3 {
                    match cols[0] {
                        "ProxyEnable" => {
                            enabled = cols[2].eq_ignore_ascii_case("0x1") || cols[2] == "1";
                        }
                        "ProxyServer" => {
                            server = cols[2..].join(" ");
                        }
                        _ => {}
                    }
                }
            }
            if enabled {
                if let Some(proxy) = parse_windows_proxy_server(&server) {
                    return Some(proxy);
                }
            }
        }
    }
    None
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn detect_os_system_proxy() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
pub fn detect_os_system_no_proxy() -> Option<String> {
    if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            return parse_macos_scutil_no_proxy(&text);
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub fn detect_os_system_no_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    if let Ok(out) = out {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut enabled = false;
            let mut override_raw = String::new();
            for line in text.lines() {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 3 {
                    match cols[0] {
                        "ProxyEnable" => {
                            enabled = cols[2].eq_ignore_ascii_case("0x1") || cols[2] == "1";
                        }
                        "ProxyOverride" => {
                            override_raw = cols[2..].join(" ");
                        }
                        _ => {}
                    }
                }
            }
            if enabled {
                return parse_windows_proxy_override(&override_raw);
            }
        }
    }
    None
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn detect_os_system_no_proxy() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_url_points_only_to_frostgauge_repo() {
        assert_eq!(
            GITHUB_RELEASES_LATEST_URL,
            "https://github.com/JQBuilds/FrostGauge/releases"
        );
        assert!(!GITHUB_RELEASES_LATEST_URL.contains("NanmiCoder"));
        assert!(!GITHUB_RELEASES_LATEST_URL.contains("VibeBar"));
    }

    #[test]
    fn normalizes_proxy_urls() {
        assert_eq!(
            normalize_proxy_url("127.0.0.1:7897").unwrap().as_str(),
            "http://127.0.0.1:7897/"
        );
        assert_eq!(
            normalize_proxy_url("socks://127.0.0.1:1080").unwrap().as_str(),
            "socks5h://127.0.0.1:1080"
        );
    }
}
