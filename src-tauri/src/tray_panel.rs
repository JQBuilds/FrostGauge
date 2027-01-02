//! Data payload and layout helpers for the click-to-open tray panel (menu bar / taskbar flyout).
//!
//! The panel is a compact glass popover anchored to the tray icon that summarizes the
//! multi-account pool: remaining weekly / 5-hour quota and reset countdowns per account,
//! pool health counters, and a "Details" button that opens the full FrostGauge window.

use crate::pty_quota::{AccountBalance, QuotaGroup, QuotaSnapshot, QuotaWindow};
use crate::radar::RadarSnapshot;
use crate::storage::AccountProfile;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::Serialize;

/// Fixed logical width of the tray panel window. Kept compact so the account name and
/// paired quota meters sit close together without a wide blank band in the middle.
pub const TRAY_PANEL_WIDTH: f64 = 376.0;
pub const TRAY_PANEL_MIN_HEIGHT: f64 = 160.0;
/// Fixed-mode height cap (the panel scrolls its account list beyond this).
pub const TRAY_PANEL_MAX_HEIGHT: f64 = 620.0;
/// Auto-fit mode safety cap, even on very tall displays.
pub const TRAY_PANEL_AUTO_HEIGHT_CAP: f64 = 2000.0;
/// Breathing room kept between the panel bottom and the monitor work-area edge.
pub const TRAY_PANEL_BOTTOM_MARGIN: f64 = 10.0;

/// Resolve the maximum logical height of the tray panel for the selected height mode.
/// `available_work_height` is the logical height of the monitor work area under the tray icon
/// (used only by auto-fit mode; `None` falls back to the fixed cap).
pub fn resolve_panel_max_height(mode: &str, available_work_height: Option<f64>) -> f64 {
    if mode == crate::storage::TRAY_PANEL_HEIGHT_FIXED {
        return TRAY_PANEL_MAX_HEIGHT;
    }
    match available_work_height.filter(|h| h.is_finite() && *h > 0.0) {
        Some(height) => (height - TRAY_PANEL_BOTTOM_MARGIN)
            .clamp(TRAY_PANEL_MIN_HEIGHT, TRAY_PANEL_AUTO_HEIGHT_CAP),
        None => TRAY_PANEL_MAX_HEIGHT,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TrayPanelWindow {
    pub remaining_percent: f64,
    pub resets_in: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrayPanelAccount {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub config_dir: String,
    pub enabled: bool,
    pub main: bool,
    /// True for the provider's default (system login) account rather than a pool folder.
    pub is_default: bool,
    pub refreshing: bool,
    pub last_error: Option<String>,
    pub last_attempt_at: Option<String>,
    pub fetched_at: Option<String>,
    pub weekly: Option<TrayPanelWindow>,
    pub five_hour: Option<TrayPanelWindow>,
    pub balance: Option<AccountBalance>,
    /// Snapshot account identifier (email); used only for de-duplication, never sent to the UI.
    #[serde(skip)]
    pub account_email: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrayPanelRadarForecast {
    pub provider: String,
    pub prob_24h: Option<u32>,
    pub prob_48h: Option<u32>,
    pub confidence: Option<String>,
    pub last_reset_at: Option<String>,
    pub median_days: Option<f64>,
    pub accelerating: bool,
    pub time_window: Option<String>,
    pub source_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrayPanelRadarHighlight {
    pub category: String,
    pub provider: String,
    pub kind: String,
    pub title: String,
    pub published_at: String,
    pub usable_until: Option<String>,
    pub source_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrayPanelRadarSummary {
    pub unread_count: usize,
    pub healthy_count: usize,
    pub issue_count: usize,
    pub forecast: Option<TrayPanelRadarForecast>,
    pub highlight: Option<TrayPanelRadarHighlight>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrayPanelPayload {
    pub seq: u64,
    pub language: String,
    pub theme: String,
    pub resolved_theme: String,
    pub frosted: bool,
    pub reduce_transparency: bool,
    pub native_liquid_glass: bool,
    pub aurora_enabled: bool,
    pub updated_at: Option<String>,
    pub next_refresh_at: Option<String>,
    pub auto_refresh_minutes: u32,
    /// "auto" (fit content up to `max_height`) or "fixed" (620px cap with internal scrolling).
    pub height_mode: String,
    /// Maximum logical height the native panel window may take in the current mode.
    pub max_height: f64,
    pub today_tokens: Option<u64>,
    pub today_tokens_formatted: Option<String>,
    pub today_turns: Option<u64>,
    pub today_cache_hit_percent: Option<f64>,
    pub today_cache_hit_formatted: Option<String>,
    pub radar: Option<TrayPanelRadarSummary>,
    pub accounts: Vec<TrayPanelAccount>,
}

fn parse_radar_ts(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

/// Distill the public Radar snapshot into a compact key-signal summary for the tray flyout:
/// reset probability forecast, overall health counts, and the single highest-priority message
/// (active incident -> active claimable promo/banked reset -> recent reset -> recent release).
pub fn build_tray_panel_radar_summary(
    snap: &RadarSnapshot,
    hidden_providers: &[String],
    now: DateTime<Utc>,
) -> Option<TrayPanelRadarSummary> {
    if !snap.enabled {
        return None;
    }
    let feed = snap.feed.as_ref()?;
    let healthy_count = feed
        .provider_status
        .iter()
        .filter(|s| s.indicator == "none")
        .count();
    let issue_count = feed.provider_status.len().saturating_sub(healthy_count);

    let forecast = feed.forecasts.first().map(|fc| TrayPanelRadarForecast {
        provider: fc.provider.clone(),
        prob_24h: fc.prob_24h,
        prob_48h: fc.prob_48h,
        confidence: fc.confidence.clone(),
        last_reset_at: fc.last_reset_at.clone(),
        median_days: fc.median_days,
        accelerating: fc.accelerating,
        time_window: fc.time_window.clone(),
        source_name: fc.source_name.clone(),
    });

    let visible_items: Vec<_> = feed
        .items
        .iter()
        .filter(|it| !hidden_providers.iter().any(|h| h == &it.provider))
        .collect();
    let pool = if visible_items.is_empty() {
        feed.items.iter().collect::<Vec<_>>()
    } else {
        visible_items
    };

    let incident_cutoff = now - ChronoDuration::hours(24);
    let reset_cutoff = now - ChronoDuration::hours(72);
    let release_cutoff = now - ChronoDuration::days(7);

    let picked = pool
        .iter()
        .copied()
        .find(|it| {
            it.category == "incident"
                && parse_radar_ts(&it.published_at).is_some_and(|dt| dt >= incident_cutoff)
        })
        .or_else(|| {
            pool.iter().copied().find(|it| {
                it.usable_until
                    .as_deref()
                    .and_then(parse_radar_ts)
                    .is_some_and(|dl| dl > now)
            })
        })
        .or_else(|| {
            pool.iter().copied().find(|it| {
                it.category == "reset"
                    && parse_radar_ts(&it.published_at).is_some_and(|dt| dt >= reset_cutoff)
            })
        })
        .or_else(|| {
            pool.iter().copied().find(|it| {
                it.category == "release"
                    && parse_radar_ts(&it.published_at).is_some_and(|dt| dt >= release_cutoff)
            })
        })
        .or_else(|| pool.first().copied());

    let highlight = picked.map(|it| TrayPanelRadarHighlight {
        category: it.category.clone(),
        provider: it.provider.clone(),
        kind: it.kind.clone(),
        title: it.title.clone(),
        published_at: it.published_at.clone(),
        usable_until: it.usable_until.clone(),
        source_name: it.source_name.clone(),
    });

    if forecast.is_none() && highlight.is_none() && healthy_count + issue_count == 0 {
        return None;
    }

    Some(TrayPanelRadarSummary {
        unread_count: snap.unread_count,
        healthy_count,
        issue_count,
        forecast,
        highlight,
    })
}

/// Compute prompt cache hit rate matching `ui/app.js::computeCacheHitRate`:
/// `cached_input_tokens / (input_tokens + cached_input_tokens) * 100`.
pub fn compute_cache_hit_percent(input_tokens: u64, cached_input_tokens: u64) -> Option<f64> {
    let prompt_total = input_tokens.saturating_add(cached_input_tokens);
    if prompt_total == 0 {
        return None;
    }
    let pct = (cached_input_tokens as f64 / prompt_total as f64) * 100.0;
    Some(pct.clamp(0.0, 100.0))
}

/// Format cache hit rate identically to `ui/app.js::formatCacheHitPct`.
pub fn format_cache_hit_percent(rate: f64) -> String {
    let n = rate.clamp(0.0, 100.0);
    if n <= 0.0 {
        "0%".to_string()
    } else if n >= 100.0 {
        "100%".to_string()
    } else if n > 99.9 {
        "99.9%".to_string()
    } else if n < 0.1 {
        "<0.1%".to_string()
    } else {
        format!("{n:.1}%")
    }
}

pub struct TrayPanelAccountInput<'a> {
    pub profile: &'a AccountProfile,
    pub snapshot: Option<&'a QuotaSnapshot>,
    pub refreshing: bool,
    pub last_error: Option<&'a str>,
    pub last_attempt_at: Option<String>,
}

/// Pick the primary quota group for the three pool providers, mirroring the dashboard's
/// `getPrimaryGroup` / `select_primary_group` preference order.
fn pick_primary_group<'a>(provider: &str, snapshot: &'a QuotaSnapshot) -> Option<&'a QuotaGroup> {
    let groups = &snapshot.groups;
    if groups.is_empty() {
        return None;
    }
    let find_contains = |needle: &str| {
        groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains(needle))
    };
    match provider {
        "antigravity" => find_contains("GEMINI").or_else(|| groups.first()),
        "codex" => find_contains("CODEX").or_else(|| groups.first()),
        "claude" => groups
            .iter()
            .find(|g| {
                let u = g.name.to_ascii_uppercase();
                u.contains("ALL MODELS") || u == "CLAUDE MODELS" || u == "CLAUDE"
            })
            .or_else(|| find_contains("CLAUDE"))
            .or_else(|| groups.first()),
        "grok" => find_contains("GROK").or_else(|| groups.first()),
        "kimi" => find_contains("KIMI").or_else(|| groups.first()),
        "minimax" => find_contains("GENERAL").or_else(|| groups.first()),
        "qoder" => groups
            .iter()
            .find(|g| {
                let u = g.name.to_ascii_uppercase();
                u.contains("QODER") || u.contains("PLAN")
            })
            .or_else(|| groups.first()),
        _ => groups.first(),
    }
}

fn window_metric(win: Option<&QuotaWindow>) -> Option<TrayPanelWindow> {
    let w = win?;
    if !w.remaining_percent.is_finite() {
        return None;
    }
    let resets_in = w
        .resets_in
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some(TrayPanelWindow {
        remaining_percent: w.remaining_percent.clamp(0.0, 100.0),
        resets_in,
    })
}

pub fn build_tray_panel_account(input: TrayPanelAccountInput<'_>) -> TrayPanelAccount {
    let profile = input.profile;
    let mut weekly = None;
    let mut five_hour = None;
    let mut balance = None;
    let mut fetched_at = None;
    if let Some(snap) = input.snapshot {
        fetched_at = Some(snap.fetched_at.clone());
        balance = snap.balance.clone();
        if let Some(group) = pick_primary_group(&profile.provider, snap) {
            weekly = window_metric(group.weekly.as_ref());
            five_hour = window_metric(group.five_hour.as_ref());
        }
    }
    let account_email = input
        .snapshot
        .and_then(|snap| snap.account.clone())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    TrayPanelAccount {
        id: profile.id.clone(),
        provider: profile.provider.clone(),
        label: profile.label.clone(),
        config_dir: profile.config_dir.clone(),
        enabled: profile.enabled,
        main: profile.main,
        is_default: false,
        refreshing: input.refreshing,
        last_error: input.last_error.map(str::to_string),
        last_attempt_at: input.last_attempt_at,
        fetched_at,
        weekly,
        five_hour,
        balance,
        account_email,
    }
}

/// True when a provider snapshot carries something worth showing in the tray panel:
/// a weekly / 5-hour quota window or a wallet balance (e.g. DeepSeek Harness).
pub fn snapshot_has_panel_quota(provider: &str, snapshot: &QuotaSnapshot) -> bool {
    if let Some(group) = pick_primary_group(provider, snapshot) {
        if window_metric(group.weekly.as_ref()).is_some()
            || window_metric(group.five_hour.as_ref()).is_some()
        {
            return true;
        }
    }
    snapshot
        .balance
        .as_ref()
        .is_some_and(|b| !b.recharge.is_empty() || !b.bonus.is_empty())
}

/// Build a panel row for a provider's default (system login) account so every logged-in
/// provider — not just the multi-account pool — appears in the tray flyout.
pub fn build_default_provider_account(
    provider: &str,
    snapshot: &QuotaSnapshot,
    refreshing: bool,
    last_error: Option<&str>,
) -> TrayPanelAccount {
    let mut weekly = None;
    let mut five_hour = None;
    if let Some(group) = pick_primary_group(provider, snapshot) {
        weekly = window_metric(group.weekly.as_ref());
        five_hour = window_metric(group.five_hour.as_ref());
    }
    let account_email = snapshot
        .account
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    TrayPanelAccount {
        id: format!("provider:{provider}"),
        provider: provider.to_string(),
        label: String::new(),
        config_dir: String::new(),
        enabled: true,
        main: false,
        is_default: true,
        refreshing,
        last_error: last_error.map(str::to_string),
        last_attempt_at: None,
        fetched_at: Some(snapshot.fetched_at.clone()),
        weekly,
        five_hour,
        balance: snapshot.balance.clone(),
        account_email,
    }
}

/// Parse a reset countdown such as "2d 23h", "1h 20m", "45m" or "< 1m" into minutes.
fn parse_resets_minutes(raw: Option<&str>) -> Option<i64> {
    let text = raw?.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    if text.starts_with('<') {
        return Some(0);
    }
    let mut total = 0i64;
    let mut num = 0i64;
    let mut has_num = false;
    let mut matched = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            num = num.saturating_mul(10).saturating_add(i64::from(c as u8 - b'0'));
            has_num = true;
            continue;
        }
        if !has_num {
            continue;
        }
        let mut unit = String::new();
        if c.is_ascii_alphabetic() {
            unit.push(c);
        }
        while let Some(&next) = chars.peek() {
            if next.is_ascii_alphabetic() {
                unit.push(next);
                chars.next();
            } else {
                break;
            }
        }
        let mult = match unit.as_str() {
            "d" | "day" | "days" => Some(24 * 60),
            "h" | "hr" | "hrs" | "hour" | "hours" => Some(60),
            "m" | "min" | "mins" | "minute" | "minutes" => Some(1),
            _ => None,
        };
        if let Some(mult) = mult {
            total = total.saturating_add(num.saturating_mul(mult));
            matched = true;
        }
        num = 0;
        has_num = false;
    }
    matched.then_some(total)
}

fn window_fingerprint_matches(a: Option<&TrayPanelWindow>, b: Option<&TrayPanelWindow>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            if (x.remaining_percent - y.remaining_percent).abs() > 2.0 {
                return false;
            }
            match (
                parse_resets_minutes(x.resets_in.as_deref()),
                parse_resets_minutes(y.resets_in.as_deref()),
            ) {
                (Some(mx), Some(my)) => (mx - my).abs() <= 120,
                (None, None) => true,
                _ => false,
            }
        }
        _ => false,
    }
}

/// True when a provider's default (system login) row and one of its enabled pool rows
/// describe the same underlying login, so the flyout can hide the redundant default row.
/// Emails are authoritative when both rows report one (case-insensitive); otherwise — e.g.
/// Antigravity's `agy usage --json` omits the email — fall back to matching the paired quota
/// windows (same weekly / 5h percentages within 2pp and reset countdowns within 2h).
pub fn accounts_represent_same_login(
    default_row: &TrayPanelAccount,
    pool_row: &TrayPanelAccount,
) -> bool {
    if default_row.provider != pool_row.provider || !pool_row.enabled {
        return false;
    }
    let norm = |raw: Option<&str>| {
        raw.map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    };
    let a = norm(default_row.account_email.as_deref());
    let b = norm(pool_row.account_email.as_deref());
    if let (Some(x), Some(y)) = (&a, &b) {
        return x == y;
    }
    let has_windows = default_row.weekly.is_some() || default_row.five_hour.is_some();
    if !has_windows {
        return false;
    }
    window_fingerprint_matches(default_row.weekly.as_ref(), pool_row.weekly.as_ref())
        && window_fingerprint_matches(default_row.five_hour.as_ref(), pool_row.five_hour.as_ref())
}

/// Rough initial window height from account/group counts; the panel page reports its exact
/// measured height through `resize_tray_panel` once rendered.
pub fn compute_tray_panel_height(account_count: usize, group_count: usize) -> f64 {
    if account_count == 0 {
        return 328.0;
    }
    let base = 76.0 + 55.0 + 16.0; // today usage strip + footer + list paddings
    let rows = account_count as f64 * 61.0;
    let groups = group_count as f64 * 40.0;
    (base + rows + groups).clamp(TRAY_PANEL_MIN_HEIGHT, TRAY_PANEL_MAX_HEIGHT)
}

/// Count distinct providers (pool accounts and default provider rows) present in the panel.
pub fn count_provider_groups(accounts: &[TrayPanelAccount]) -> usize {
    let mut seen: Vec<&str> = Vec::new();
    for acc in accounts {
        let provider = acc.provider.as_str();
        if !seen.contains(&provider) {
            seen.push(provider);
        }
    }
    seen.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_snapshot(weekly: Option<f64>, five: Option<f64>) -> QuotaSnapshot {
        let win = |pct: f64, reset: &str| QuotaWindow {
            remaining_percent: pct,
            used_percent: 100.0 - pct,
            status_text: String::new(),
            resets_in: Some(reset.to_string()),
        };
        QuotaSnapshot {
            provider: "claude".to_string(),
            source: "official_cli".to_string(),
            agy_binary: String::new(),
            cli_version: None,
            account: Some("demo@example.com".to_string()),
            plan: Some("Pro".to_string()),
            balance: None,
            fetched_at: "2026-12-28T07:00:00Z".to_string(),
            cached: false,
            groups: vec![QuotaGroup {
                name: "Claude Models".to_string(),
                models: vec![],
                weekly: weekly.map(|p| win(p, "3d 4h")),
                five_hour: five.map(|p| win(p, "1h 20m")),
            }],
        }
    }

    fn profile(provider: &str, id: &str) -> AccountProfile {
        AccountProfile {
            id: id.to_string(),
            provider: provider.to_string(),
            label: "Work".to_string(),
            config_dir: "/tmp/account".to_string(),
            enabled: true,
            main: true,
        }
    }

    #[test]
    fn builds_dual_window_account_payload_with_resets() {
        let prof = profile("claude", "claude:work");
        let snap = mk_snapshot(Some(82.0), Some(12.5));
        let account = build_tray_panel_account(TrayPanelAccountInput {
            profile: &prof,
            snapshot: Some(&snap),
            refreshing: false,
            last_error: None,
            last_attempt_at: Some("2026-12-28T07:00:00Z".to_string()),
        });
        let weekly = account.weekly.expect("weekly window");
        let five = account.five_hour.expect("5h window");
        assert_eq!(weekly.remaining_percent, 82.0);
        assert_eq!(weekly.resets_in.as_deref(), Some("3d 4h"));
        assert_eq!(five.remaining_percent, 12.5);
        assert_eq!(five.resets_in.as_deref(), Some("1h 20m"));
        assert_eq!(account.fetched_at.as_deref(), Some("2026-12-28T07:00:00Z"));
        assert!(account.main);
    }

    #[test]
    fn weekly_only_account_leaves_five_hour_empty() {
        let prof = profile("codex", "codex:personal");
        let mut snap = mk_snapshot(Some(60.0), None);
        snap.provider = "codex".to_string();
        snap.groups[0].name = "Codex".to_string();
        let account = build_tray_panel_account(TrayPanelAccountInput {
            profile: &prof,
            snapshot: Some(&snap),
            refreshing: false,
            last_error: None,
            last_attempt_at: None,
        });
        assert!(account.weekly.is_some());
        assert!(account.five_hour.is_none());
    }

    #[test]
    fn picks_gemini_group_for_antigravity_and_preserves_balance() {
        let prof = profile("antigravity", "antigravity:agy");
        let mut snap = mk_snapshot(Some(10.0), None);
        snap.provider = "antigravity".to_string();
        snap.groups = vec![
            QuotaGroup {
                name: "Other".to_string(),
                models: vec![],
                weekly: None,
                five_hour: None,
            },
            QuotaGroup {
                name: "Gemini 4".to_string(),
                models: vec![],
                weekly: Some(QuotaWindow {
                    remaining_percent: 78.0,
                    used_percent: 22.0,
                    status_text: String::new(),
                    resets_in: Some("4d 6h".to_string()),
                }),
                five_hour: Some(QuotaWindow {
                    remaining_percent: 84.0,
                    used_percent: 16.0,
                    status_text: String::new(),
                    resets_in: Some("2h 15m".to_string()),
                }),
            },
        ];
        let account = build_tray_panel_account(TrayPanelAccountInput {
            profile: &prof,
            snapshot: Some(&snap),
            refreshing: true,
            last_error: Some("boom"),
            last_attempt_at: None,
        });
        assert_eq!(account.weekly.unwrap().remaining_percent, 78.0);
        assert_eq!(account.five_hour.unwrap().remaining_percent, 84.0);
        assert!(account.refreshing);
        assert_eq!(account.last_error.as_deref(), Some("boom"));

        // Snapshot with only balance and no groups keeps the balance amount.
        let mut bal_snap = mk_snapshot(None, None);
        bal_snap.groups.clear();
        bal_snap.balance = Some(AccountBalance {
            recharge: vec![crate::pty_quota::Wallet {
                currency: "CNY".to_string(),
                balance: "12.50".to_string(),
            }],
            bonus: vec![],
        });
        let balance_account = build_tray_panel_account(TrayPanelAccountInput {
            profile: &prof,
            snapshot: Some(&bal_snap),
            refreshing: false,
            last_error: None,
            last_attempt_at: None,
        });
        assert!(balance_account.weekly.is_none());
        assert!(balance_account.five_hour.is_none());
        assert!(balance_account.balance.is_some());
    }

    #[test]
    fn default_provider_rows_cover_balance_and_quota_snapshots() {
        let prof = profile("claude", "claude:work");
        let acc = build_tray_panel_account(TrayPanelAccountInput {
            profile: &prof,
            snapshot: Some(&mk_snapshot(Some(82.0), Some(12.5))),
            refreshing: false,
            last_error: None,
            last_attempt_at: None,
        });
        assert!(!acc.is_default);
        assert_eq!(acc.account_email.as_deref(), Some("demo@example.com"));

        // DeepSeek Harness: balance-only snapshot with no quota groups.
        let mut dsh = mk_snapshot(None, None);
        dsh.provider = "dsh".to_string();
        dsh.groups.clear();
        dsh.balance = Some(AccountBalance {
            recharge: vec![crate::pty_quota::Wallet {
                currency: "CNY".to_string(),
                balance: "7.87".to_string(),
            }],
            bonus: vec![],
        });
        assert!(snapshot_has_panel_quota("dsh", &dsh));
        let row = build_default_provider_account("dsh", &dsh, false, None);
        assert!(row.is_default);
        assert_eq!(row.id, "provider:dsh");
        assert_eq!(row.provider, "dsh");
        assert!(row.weekly.is_none());
        assert!(row.five_hour.is_none());
        assert!(row.balance.is_some());
        assert!(row.fetched_at.is_some());

        // Quota provider default row keeps its weekly / 5h windows.
        let snap = mk_snapshot(Some(70.0), Some(40.0));
        assert!(snapshot_has_panel_quota("claude", &snap));
        let claude_row = build_default_provider_account("claude", &snap, true, Some("boom"));
        assert_eq!(claude_row.weekly.unwrap().remaining_percent, 70.0);
        assert_eq!(claude_row.five_hour.unwrap().remaining_percent, 40.0);
        assert!(claude_row.refreshing);
        assert_eq!(claude_row.last_error.as_deref(), Some("boom"));

        // Empty snapshot (no windows, no balance) is skipped by the panel.
        let empty = mk_snapshot(None, None);
        assert!(!snapshot_has_panel_quota("claude", &empty));
    }

    #[test]
    fn default_row_is_deduped_against_matching_pool_rows() {
        #[allow(clippy::too_many_arguments)]
        fn mk(
            provider: &str,
            id: &str,
            enabled: bool,
            weekly: Option<(f64, &str)>,
            five: Option<(f64, &str)>,
            email: Option<&str>,
        ) -> TrayPanelAccount {
            let win = |(pct, reset): (f64, &str)| TrayPanelWindow {
                remaining_percent: pct,
                resets_in: Some(reset.to_string()),
            };
            TrayPanelAccount {
                id: id.to_string(),
                provider: provider.to_string(),
                label: id.to_string(),
                config_dir: String::new(),
                enabled,
                main: false,
                is_default: id.starts_with("provider:"),
                refreshing: false,
                last_error: None,
                last_attempt_at: None,
                fetched_at: Some("2026-12-28T07:00:00Z".to_string()),
                weekly: weekly.map(win),
                five_hour: five.map(win),
                balance: None,
                account_email: email.map(str::to_string),
            }
        }
        // Antigravity headless JSON omits the email: identical windows identify the same login.
        let default_row = mk(
            "antigravity",
            "provider:antigravity",
            true,
            Some((17.0, "2d 23h")),
            Some((100.0, "5h")),
            None,
        );
        let same_login = mk(
            "antigravity",
            "antigravity:jqundefined",
            true,
            Some((17.0, "2d 23h")),
            Some((100.0, "5h")),
            None,
        );
        let slightly_stale = mk(
            "antigravity",
            "antigravity:stale",
            true,
            Some((18.2, "2d 22h")),
            Some((100.0, "4h 55m")),
            None,
        );
        let other_login = mk(
            "antigravity",
            "antigravity:jqbuilds",
            true,
            Some((73.0, "5d 12h")),
            Some((100.0, "5h")),
            None,
        );
        let different_reset = mk(
            "antigravity",
            "antigravity:other",
            true,
            Some((17.0, "1d 2h")),
            Some((100.0, "5h")),
            None,
        );
        let no_five = mk(
            "antigravity",
            "antigravity:nofive",
            true,
            Some((17.0, "2d 23h")),
            None,
            None,
        );
        assert!(accounts_represent_same_login(&default_row, &same_login));
        assert!(accounts_represent_same_login(&default_row, &slightly_stale));
        assert!(!accounts_represent_same_login(&default_row, &other_login));
        assert!(!accounts_represent_same_login(&default_row, &different_reset));
        assert!(!accounts_represent_same_login(&default_row, &no_five));

        // Emails are authoritative when both rows report one (case/space insensitive).
        let with_email = mk(
            "claude",
            "provider:claude",
            true,
            Some((82.0, "3d 4h")),
            Some((12.0, "1h 20m")),
            Some("Demo@Example.com"),
        );
        let same_email = mk(
            "claude",
            "claude:work",
            true,
            Some((82.0, "3d 4h")),
            Some((12.0, "1h 20m")),
            Some(" demo@example.com "),
        );
        let diff_email = mk(
            "claude",
            "claude:other",
            true,
            Some((82.0, "3d 4h")),
            Some((12.0, "1h 20m")),
            Some("other@example.com"),
        );
        assert!(accounts_represent_same_login(&with_email, &same_email));
        assert!(!accounts_represent_same_login(&with_email, &diff_email));

        // Disabled pool rows never hide the live default row.
        let disabled_same = mk(
            "antigravity",
            "antigravity:jqundefined",
            false,
            Some((17.0, "2d 23h")),
            Some((100.0, "5h")),
            None,
        );
        assert!(!accounts_represent_same_login(&default_row, &disabled_same));
    }

    #[test]
    fn panel_height_mode_resolves_auto_and_fixed_caps() {
        assert_eq!(
            resolve_panel_max_height(crate::storage::TRAY_PANEL_HEIGHT_FIXED, Some(1200.0)),
            TRAY_PANEL_MAX_HEIGHT
        );
        assert_eq!(
            resolve_panel_max_height(crate::storage::TRAY_PANEL_HEIGHT_AUTO, Some(900.0)),
            890.0
        );
        // Auto mode without a monitor report falls back to the fixed cap.
        assert_eq!(
            resolve_panel_max_height(crate::storage::TRAY_PANEL_HEIGHT_AUTO, None),
            TRAY_PANEL_MAX_HEIGHT
        );
        // Tiny work areas still respect the minimum panel height.
        assert_eq!(
            resolve_panel_max_height(crate::storage::TRAY_PANEL_HEIGHT_AUTO, Some(120.0)),
            TRAY_PANEL_MIN_HEIGHT
        );
        // Very tall displays are bounded by the safety cap.
        assert_eq!(
            resolve_panel_max_height(crate::storage::TRAY_PANEL_HEIGHT_AUTO, Some(5000.0)),
            TRAY_PANEL_AUTO_HEIGHT_CAP
        );
    }

    #[test]
    fn tray_panel_width_stays_compact() {
        assert!(
            (340.0..=384.0).contains(&TRAY_PANEL_WIDTH),
            "tray panel should stay narrow enough to avoid a wide empty middle: {}",
            TRAY_PANEL_WIDTH
        );
    }

    #[test]
    fn height_and_group_helpers_stay_within_bounds() {
        assert_eq!(compute_tray_panel_height(0, 0), 328.0);
        let h1 = compute_tray_panel_height(1, 1);
        assert!((TRAY_PANEL_MIN_HEIGHT..=TRAY_PANEL_MAX_HEIGHT).contains(&h1));
        let h_many = compute_tray_panel_height(20, 3);
        assert_eq!(h_many, TRAY_PANEL_MAX_HEIGHT);
        let prof = profile("claude", "claude:a");
        let acc = build_tray_panel_account(TrayPanelAccountInput {
            profile: &prof,
            snapshot: None,
            refreshing: false,
            last_error: None,
            last_attempt_at: None,
        });
        assert_eq!(count_provider_groups(std::slice::from_ref(&acc)), 1);
        assert_eq!(count_provider_groups(&[]), 0);
        // Default provider rows for other providers count as their own groups.
        let mut dsh_snap = mk_snapshot(None, None);
        dsh_snap.provider = "dsh".to_string();
        dsh_snap.groups.clear();
        dsh_snap.balance = Some(AccountBalance {
            recharge: vec![crate::pty_quota::Wallet {
                currency: "CNY".to_string(),
                balance: "7.87".to_string(),
            }],
            bonus: vec![],
        });
        let dsh_row = build_default_provider_account("dsh", &dsh_snap, false, None);
        assert_eq!(count_provider_groups(&[acc, dsh_row]), 2);
    }

    #[test]
    fn cache_hit_rate_matches_dashboard_formula_and_formatting() {
        assert_eq!(compute_cache_hit_percent(0, 0), None);
        assert_eq!(compute_cache_hit_percent(1000, 0), Some(0.0));
        assert_eq!(format_cache_hit_percent(0.0), "0%");
        assert_eq!(compute_cache_hit_percent(0, 5000), Some(100.0));
        assert_eq!(format_cache_hit_percent(100.0), "100%");

        let rate = compute_cache_hit_percent(250, 750).unwrap();
        assert!((rate - 75.0).abs() < 1e-6);
        assert_eq!(format_cache_hit_percent(rate), "75.0%");
        assert_eq!(format_cache_hit_percent(99.96), "99.9%");
        assert_eq!(format_cache_hit_percent(0.04), "<0.1%");
    }

    #[test]
    fn radar_summary_prioritizes_incident_then_active_promo_then_reset_and_respects_disabled() {
        use crate::radar::{RadarFeed, RadarForecast, RadarItem, RadarProviderStatus};

        let now = parse_radar_ts("2026-12-28T23:00:00Z").unwrap();
        let make_item = |id: &str, cat: &str, prov: &str, pub_at: &str, dl: Option<&str>| {
            RadarItem {
                id: id.to_string(),
                source_id: "src".to_string(),
                category: cat.to_string(),
                provider: prov.to_string(),
                kind: cat.to_string(),
                title: format!("title:{id}"),
                summary: String::new(),
                published_at: pub_at.to_string(),
                usable_until: dl.map(str::to_string),
                scope: None,
                url: None,
                source_name: "codex-reset.com".to_string(),
                source_url: "https://codex-reset.com/".to_string(),
                trust: "community".to_string(),
            }
        };
        let feed = RadarFeed {
            schema_version: 1,
            generated_at: "2026-12-28T23:00:00Z".to_string(),
            sources: vec![],
            forecasts: vec![RadarForecast {
                provider: "codex".to_string(),
                prob_24h: Some(18),
                prob_48h: Some(36),
                confidence: Some("medium".to_string()),
                last_reset_at: Some("2026-12-28T20:00:00Z".to_string()),
                median_days: Some(1.1),
                accelerating: true,
                time_window: Some("10 PM - 1 AM UTC".to_string()),
                source_name: "codex-reset.com".to_string(),
                source_url: "https://codex-reset.com/".to_string(),
            }],
            provider_status: vec![
                RadarProviderStatus {
                    provider: "codex".to_string(),
                    indicator: "none".to_string(),
                    description: "Operational".to_string(),
                    updated_at: None,
                    source_url: "https://status.openai.com/".to_string(),
                },
                RadarProviderStatus {
                    provider: "grok".to_string(),
                    indicator: "minor".to_string(),
                    description: "Latency".to_string(),
                    updated_at: None,
                    source_url: "https://status.x.ai/".to_string(),
                },
            ],
            items: vec![
                make_item("reset1", "reset", "codex", "2026-12-28T21:00:00Z", None),
                make_item(
                    "promo1",
                    "reset",
                    "claude",
                    "2026-12-21T00:00:00Z",
                    Some("2027-01-03T00:00:00Z"),
                ),
                make_item("inc1", "incident", "grok", "2026-12-28T22:00:00Z", None),
            ],
        };
        let mut snap = RadarSnapshot {
            enabled: true,
            status: "ok".to_string(),
            last_fetched_at: None,
            last_error: None,
            last_seen_at: None,
            unread_count: 3,
            feed_url: String::new(),
            feed: Some(feed),
        };

        // Visible incident wins over promo & reset.
        let s1 = build_tray_panel_radar_summary(&snap, &[], now).expect("summary");
        assert_eq!(s1.unread_count, 3);
        assert_eq!(s1.healthy_count, 1);
        assert_eq!(s1.issue_count, 1);
        assert_eq!(s1.forecast.as_ref().unwrap().prob_24h, Some(18));
        assert_eq!(s1.highlight.as_ref().unwrap().title, "title:inc1");

        // Hiding grok falls through to the active promo with future deadline.
        let s2 =
            build_tray_panel_radar_summary(&snap, &["grok".to_string()], now).expect("summary");
        assert_eq!(s2.highlight.as_ref().unwrap().title, "title:promo1");

        // Disabled radar returns None.
        snap.enabled = false;
        assert!(build_tray_panel_radar_summary(&snap, &[], now).is_none());
    }
}
