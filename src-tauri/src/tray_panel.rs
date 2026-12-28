//! Data payload and layout helpers for the click-to-open tray panel (menu bar / taskbar flyout).
//!
//! The panel is a compact glass popover anchored to the tray icon that summarizes the
//! multi-account pool: remaining weekly / 5-hour quota and reset countdowns per account,
//! pool health counters, and a "Details" button that opens the full FrostGauge window.

use crate::pty_quota::{AccountBalance, QuotaGroup, QuotaSnapshot, QuotaWindow};
use crate::storage::AccountProfile;
use serde::Serialize;

/// Fixed logical width of the tray panel window.
pub const TRAY_PANEL_WIDTH: f64 = 420.0;
pub const TRAY_PANEL_MIN_HEIGHT: f64 = 160.0;
pub const TRAY_PANEL_MAX_HEIGHT: f64 = 620.0;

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
pub struct TrayPanelPayload {
    pub seq: u64,
    pub language: String,
    pub theme: String,
    pub resolved_theme: String,
    pub frosted: bool,
    pub updated_at: Option<String>,
    pub next_refresh_at: Option<String>,
    pub auto_refresh_minutes: u32,
    pub today_tokens: Option<u64>,
    pub today_tokens_formatted: Option<String>,
    pub today_turns: Option<u64>,
    pub today_cache_hit_percent: Option<f64>,
    pub today_cache_hit_formatted: Option<String>,
    pub accounts: Vec<TrayPanelAccount>,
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
}
