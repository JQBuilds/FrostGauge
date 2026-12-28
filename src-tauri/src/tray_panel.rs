//! Data payload and layout helpers for the click-to-open tray panel (menu bar / taskbar flyout).
//!
//! The panel is a compact glass popover anchored to the tray icon that summarizes the
//! multi-account pool: remaining weekly / 5-hour quota and reset countdowns per account,
//! pool health counters, and a "Details" button that opens the full FrostGauge window.

use crate::pty_quota::{AccountBalance, QuotaGroup, QuotaSnapshot, QuotaWindow};
use crate::storage::{AccountProfile, ACCOUNT_PROVIDERS};
use serde::Serialize;

/// Fixed logical width of the tray panel window.
pub const TRAY_PANEL_WIDTH: f64 = 372.0;
pub const TRAY_PANEL_MIN_HEIGHT: f64 = 180.0;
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
    pub refreshing: bool,
    pub last_error: Option<String>,
    pub last_attempt_at: Option<String>,
    pub fetched_at: Option<String>,
    pub weekly: Option<TrayPanelWindow>,
    pub five_hour: Option<TrayPanelWindow>,
    pub balance: Option<AccountBalance>,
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
    pub accounts: Vec<TrayPanelAccount>,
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
    TrayPanelAccount {
        id: profile.id.clone(),
        provider: profile.provider.clone(),
        label: profile.label.clone(),
        config_dir: profile.config_dir.clone(),
        enabled: profile.enabled,
        main: profile.main,
        refreshing: input.refreshing,
        last_error: input.last_error.map(str::to_string),
        last_attempt_at: input.last_attempt_at,
        fetched_at,
        weekly,
        five_hour,
        balance,
    }
}

/// Rough initial window height from account/group counts; the panel page reports its exact
/// measured height through `resize_tray_panel` once rendered.
pub fn compute_tray_panel_height(account_count: usize, group_count: usize) -> f64 {
    if account_count == 0 {
        return 236.0;
    }
    let base = 47.0 + 47.0 + 12.0; // header + footer + paddings
    let rows = account_count as f64 * 56.0;
    let groups = group_count as f64 * 28.0;
    (base + rows + groups).clamp(TRAY_PANEL_MIN_HEIGHT, TRAY_PANEL_MAX_HEIGHT)
}

/// Count distinct account providers (claude/codex/antigravity) present in the pool.
pub fn count_provider_groups(accounts: &[TrayPanelAccount]) -> usize {
    ACCOUNT_PROVIDERS
        .iter()
        .filter(|pid| accounts.iter().any(|a| a.provider == **pid))
        .count()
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
    fn height_and_group_helpers_stay_within_bounds() {
        assert_eq!(compute_tray_panel_height(0, 0), 236.0);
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
    }
}
