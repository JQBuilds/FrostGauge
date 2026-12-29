//! Deterministic synthetic dataset for FrostGauge Demo / QA mode (`FROSTGAUGE_DEMO=1` or `--demo`).
//!
//! When demo mode is active, FrostGauge never spawns external CLIs, never reads OS Keychains,
//! never scans real user session logs or SQLite databases, and never writes to the user's real
//! configuration directory. All accounts, paths, quotas, token counts, and request timings are
//! 100% synthetic and deterministic.

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, Utc};
#[cfg(test)]
use chrono::TimeZone;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::pty_quota::{AccountBalance, QuotaGroup, QuotaSnapshot, QuotaWindow, Wallet};
use crate::request_metrics::{
    ModelSpeedSummary, RequestLogRow, RequestMetricsQuery, RequestMetricsReport,
    RequestMetricsSummary, RequestSpeedBucket, PRECISION_ESTIMATED, PRECISION_EXACT,
    PRECISION_MIXED, SPEED_MODE_DECODE, SPEED_MODE_E2E,
};
use crate::retention_audit::CliRetentionStatus;
use crate::storage::{
    self, AppSettings, ALL_PROVIDERS, PROVIDER_ANTIGRAVITY, PROVIDER_CLAUDE, PROVIDER_CODEX,
    PROVIDER_DSH, PROVIDER_GROK, PROVIDER_KIMI, PROVIDER_OPENCODE,
};
use crate::token_usage::{
    DailyUsagePoint, HeatmapDayPoint, HeatmapUsageReport, LocalTokenRangeReport,
    LocalTokenUsageReport, ModelUsageRow, RangeUsageSummary, TokenTotals, HEATMAP_SCAN_DAYS,
    HEATMAP_SCHEMA_VERSION,
};

const DEMO_PROVIDERS: &[&str] = &[
    PROVIDER_ANTIGRAVITY,
    PROVIDER_CODEX,
    PROVIDER_CLAUDE,
    PROVIDER_DSH,
    PROVIDER_GROK,
    PROVIDER_KIMI,
    PROVIDER_OPENCODE,
];

/// Returns `true` when FrostGauge was launched in isolated synthetic Demo/QA mode via
/// `FROSTGAUGE_DEMO=1` (or `true`/`yes`) or the `--demo` CLI flag.
pub fn is_demo_mode() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        if std::env::args().any(|a| a == "--demo" || a == "--qa-demo") {
            return true;
        }
        std::env::var("FROSTGAUGE_DEMO")
            .ok()
            .map(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
            .unwrap_or(false)
    })
}

/// Optional deterministic startup hint for QA/demo screenshots (`FROSTGAUGE_START_VIEW`).
pub fn demo_start_view() -> Option<String> {
    if !is_demo_mode() {
        return None;
    }
    std::env::var("FROSTGAUGE_START_VIEW")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
}

/// Returns an isolated per-process temp directory for demo mode so real settings are never touched.
pub fn demo_ephemeral_data_dir() -> std::path::PathBuf {
    static DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("frostgauge-demo-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

/// Deterministic initial settings for Demo/QA launches, with optional env overrides for
/// automated visual verification (`FROSTGAUGE_DEMO_LANG`, `FROSTGAUGE_DEMO_THEME`,
/// `FROSTGAUGE_DEMO_FROSTED`).
pub fn build_demo_settings() -> AppSettings {
    let mut settings = AppSettings::default();
    settings.active_provider = PROVIDER_ANTIGRAVITY.to_string();
    settings.show_tray_title = true;
    settings.show_tray_tokens = true;
    settings.tray_quota_providers = vec![
        PROVIDER_ANTIGRAVITY.to_string(),
        PROVIDER_CLAUDE.to_string(),
    ];
    settings.tray_quota_metric = storage::TRAY_METRIC_WEEKLY.to_string();
    settings.auto_check_updates = false;
    settings.hidden_providers = ALL_PROVIDERS
        .iter()
        .copied()
        .filter(|p| !DEMO_PROVIDERS.contains(p))
        .map(str::to_string)
        .collect();

    if let Ok(lang) = std::env::var("FROSTGAUGE_DEMO_LANG") {
        if !lang.trim().is_empty() {
            settings.language = lang;
        }
    }
    if let Ok(theme) = std::env::var("FROSTGAUGE_DEMO_THEME") {
        if !theme.trim().is_empty() {
            settings.theme = theme;
        }
    }
    if let Ok(frosted) = std::env::var("FROSTGAUGE_DEMO_FROSTED") {
        match frosted.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "off" | "no" => settings.frosted_glass = false,
            "1" | "true" | "on" | "yes" => settings.frosted_glass = true,
            _ => {}
        }
    }
    if let Ok(aurora) = std::env::var("FROSTGAUGE_DEMO_AURORA") {
        match aurora.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "off" | "no" => settings.aurora_enabled = false,
            "1" | "true" | "on" | "yes" => settings.aurora_enabled = true,
            _ => {}
        }
    }
    if let Ok(tray_preset) = std::env::var("FROSTGAUGE_DEMO_TRAY") {
        match tray_preset.trim().to_ascii_lowercase().as_str() {
            "dsh-only" => {
                settings.show_tray_title = true;
                settings.show_tray_tokens = false;
                settings.tray_quota_providers = vec![PROVIDER_DSH.to_string()];
            }
            "dsh-tokens" => {
                settings.show_tray_title = true;
                settings.show_tray_tokens = true;
                settings.tray_quota_providers = vec![PROVIDER_DSH.to_string()];
            }
            "mixed" => {
                settings.show_tray_title = true;
                settings.show_tray_tokens = true;
                settings.tray_quota_providers = vec![
                    PROVIDER_ANTIGRAVITY.to_string(),
                    PROVIDER_CLAUDE.to_string(),
                    PROVIDER_DSH.to_string(),
                ];
            }
            "dsh-follow" => {
                settings.active_provider = PROVIDER_DSH.to_string();
                settings.show_tray_title = true;
                settings.show_tray_tokens = false;
                settings.tray_quota_providers = vec![];
            }
            _ => {}
        }
    }

    settings.sanitize()
}

pub fn demo_detected_path(provider: &str) -> Option<String> {
    match provider {
        PROVIDER_ANTIGRAVITY => Some("/usr/local/bin/agy".to_string()),
        PROVIDER_CODEX => Some("/usr/local/bin/codex".to_string()),
        PROVIDER_CLAUDE => Some("/usr/local/bin/claude".to_string()),
        PROVIDER_DSH => Some("/usr/local/bin/dsh".to_string()),
        PROVIDER_GROK => Some("/usr/local/bin/grok".to_string()),
        PROVIDER_KIMI => Some("/usr/local/bin/kimi".to_string()),
        PROVIDER_OPENCODE => Some("/usr/local/bin/opencode".to_string()),
        _ => None,
    }
}

fn make_window(remaining: f64, resets_in: &str, status: &str) -> QuotaWindow {
    QuotaWindow {
        remaining_percent: remaining,
        used_percent: (100.0 - remaining).clamp(0.0, 100.0),
        status_text: status.to_string(),
        resets_in: Some(resets_in.to_string()),
    }
}

pub fn build_demo_snapshots() -> BTreeMap<String, QuotaSnapshot> {
    let fetched_at = Utc::now().to_rfc3339();
    let mut map = BTreeMap::new();

    map.insert(
        PROVIDER_ANTIGRAVITY.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_ANTIGRAVITY.to_string(),
            source: "official_agy_cli".to_string(),
            agy_binary: "/usr/local/bin/agy".to_string(),
            cli_version: Some("1.9.4".to_string()),
            account: Some("demo@frostgauge.local".to_string()),
            plan: Some("AI Ultra".to_string()),
            balance: None,
            fetched_at: fetched_at.clone(),
            cached: false,
            groups: vec![
                QuotaGroup {
                    name: "Gemini 2.5 Pro Pool".to_string(),
                    models: vec![
                        "gemini-2.5-pro".to_string(),
                        "gemini-2.5-flash".to_string(),
                    ],
                    weekly: Some(make_window(78.0, "4d 6h", "Healthy · Weekly")),
                    five_hour: Some(make_window(86.0, "2h 18m", "Healthy · 5h")),
                },
                QuotaGroup {
                    name: "Claude / Partner Pool".to_string(),
                    models: vec!["claude-sonnet-4-5".to_string()],
                    weekly: Some(make_window(64.0, "4d 6h", "Healthy · Weekly")),
                    five_hour: Some(make_window(72.0, "2h 18m", "Healthy · 5h")),
                },
            ],
        },
    );

    map.insert(
        PROVIDER_CODEX.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_CODEX.to_string(),
            source: "official_codex_cli".to_string(),
            agy_binary: "/usr/local/bin/codex".to_string(),
            cli_version: Some("0.42.0".to_string()),
            account: Some("builder@frostgauge.local".to_string()),
            plan: Some("Plus".to_string()),
            balance: None,
            fetched_at: fetched_at.clone(),
            cached: false,
            groups: vec![
                QuotaGroup {
                    name: "Codex Core".to_string(),
                    models: vec!["gpt-5-codex".to_string(), "o4-mini".to_string()],
                    weekly: Some(make_window(62.0, "3d 14h", "Active · Weekly")),
                    five_hour: Some(make_window(74.0, "1h 45m", "Active · 5h")),
                },
                QuotaGroup {
                    name: "Codex Spark".to_string(),
                    models: vec!["gpt-5-codex-mini".to_string()],
                    weekly: Some(make_window(91.0, "3d 14h", "Healthy · Weekly")),
                    five_hour: Some(make_window(96.0, "1h 45m", "Healthy · 5h")),
                },
            ],
        },
    );

    map.insert(
        PROVIDER_CLAUDE.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_CLAUDE.to_string(),
            source: "official_claude_cli".to_string(),
            agy_binary: "/usr/local/bin/claude".to_string(),
            cli_version: Some("2.1.18".to_string()),
            account: Some("studio@frostgauge.local".to_string()),
            plan: Some("Max 5x".to_string()),
            balance: None,
            fetched_at: fetched_at.clone(),
            cached: false,
            groups: vec![
                QuotaGroup {
                    name: "Claude All Models".to_string(),
                    models: vec![
                        "claude-opus-4-1".to_string(),
                        "claude-sonnet-4-5".to_string(),
                        "claude-haiku-4-5".to_string(),
                    ],
                    weekly: Some(make_window(41.0, "2d 19h", "Moderate · Weekly")),
                    five_hour: Some(make_window(55.0, "3h 05m", "Active · 5h")),
                },
                QuotaGroup {
                    name: "Sonnet Priority".to_string(),
                    models: vec!["claude-sonnet-4-5".to_string()],
                    weekly: Some(make_window(68.0, "2d 19h", "Healthy · Weekly")),
                    five_hour: Some(make_window(79.0, "3h 05m", "Healthy · 5h")),
                },
            ],
        },
    );

    map.insert(
        PROVIDER_GROK.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_GROK.to_string(),
            source: "official_grok_cli".to_string(),
            agy_binary: "/usr/local/bin/grok".to_string(),
            cli_version: Some("0.9.3".to_string()),
            account: Some("demo@frostgauge.local".to_string()),
            plan: Some("SuperGrok".to_string()),
            balance: None,
            fetched_at: fetched_at.clone(),
            cached: false,
            groups: vec![QuotaGroup {
                name: "Grok Code".to_string(),
                models: vec!["grok-code-fast-1".to_string(), "grok-4".to_string()],
                weekly: Some(make_window(88.0, "5d 11h", "Healthy · Weekly")),
                five_hour: Some(make_window(92.0, "4h 12m", "Healthy · 5h")),
            }],
        },
    );

    map.insert(
        PROVIDER_KIMI.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_KIMI.to_string(),
            source: "official_kimi_cli".to_string(),
            agy_binary: "/usr/local/bin/kimi".to_string(),
            cli_version: Some("1.3.0".to_string()),
            account: Some("demo@frostgauge.local".to_string()),
            plan: Some("Pro".to_string()),
            balance: None,
            fetched_at: fetched_at.clone(),
            cached: false,
            groups: vec![QuotaGroup {
                name: "Kimi Code".to_string(),
                models: vec!["kimi-k2-thinking".to_string(), "kimi-k2-turbo".to_string()],
                weekly: Some(make_window(19.0, "1d 4h", "Low · Weekly")),
                five_hour: Some(make_window(34.0, "1h 10m", "Active · 5h")),
            }],
        },
    );

    map.insert(
        PROVIDER_OPENCODE.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_OPENCODE.to_string(),
            source: "official_opencode_cli".to_string(),
            agy_binary: "/usr/local/bin/opencode".to_string(),
            cli_version: Some("1.2.6".to_string()),
            account: Some("demo@frostgauge.local".to_string()),
            plan: Some("Zen".to_string()),
            balance: None,
            fetched_at: fetched_at.clone(),
            cached: false,
            groups: vec![QuotaGroup {
                name: "OpenCode Zen".to_string(),
                models: vec!["opencode-big-pickle".to_string()],
                weekly: Some(make_window(94.0, "6d 2h", "Healthy · Weekly")),
                five_hour: Some(make_window(100.0, "5h 00m", "Ready · 5h")),
            }],
        },
    );

    map.insert(
        PROVIDER_DSH.to_string(),
        QuotaSnapshot {
            provider: PROVIDER_DSH.to_string(),
            source: "official_dsh_cli_local".to_string(),
            agy_binary: "/usr/local/bin/dsh".to_string(),
            cli_version: Some("0.3.0".to_string()),
            account: None,
            plan: None,
            balance: Some(AccountBalance {
                recharge: vec![Wallet {
                    currency: "CNY".to_string(),
                    balance: "10.00".to_string(),
                }],
                bonus: vec![Wallet {
                    currency: "CNY".to_string(),
                    balance: "2.34".to_string(),
                }],
            }),
            fetched_at,
            cached: false,
            groups: vec![],
        },
    );

    map
}

fn make_totals(input: u64, cached: u64, output: u64, reasoning: u64, turns: u64) -> TokenTotals {
    TokenTotals {
        input_tokens: input,
        cached_input_tokens: cached,
        output_tokens: output,
        reasoning_tokens: reasoning,
        total_tokens: input + cached + output + reasoning,
        turns,
    }
}

fn demo_day_multiplier(date: NaiveDate) -> f64 {
    let day_num = date.num_days_from_ce() as u64;
    let hash = (day_num.wrapping_mul(2654435761) ^ (day_num >> 3)) % 100;
    let weekday = date.weekday().num_days_from_monday();
    let weekend_scale = if weekday >= 5 { 0.58 } else { 1.0 };
    let wave = 0.55 + (hash as f64 / 100.0) * 1.15;
    wave * weekend_scale
}

fn build_day_point(date: NaiveDate, filter: &str) -> DailyUsagePoint {
    let m = demo_day_multiplier(date);
    let agy = make_totals(
        (240_000.0 * m) as u64,
        (690_000.0 * m) as u64,
        (68_000.0 * m) as u64,
        (24_000.0 * m) as u64,
        (16.0 * m).max(3.0) as u64,
    );
    let codex = make_totals(
        (195_000.0 * m) as u64,
        (540_000.0 * m) as u64,
        (52_000.0 * m) as u64,
        (19_000.0 * m) as u64,
        (13.0 * m).max(2.0) as u64,
    );
    let claude = make_totals(
        (285_000.0 * m) as u64,
        (820_000.0 * m) as u64,
        (76_000.0 * m) as u64,
        (31_000.0 * m) as u64,
        (19.0 * m).max(4.0) as u64,
    );
    let grok = make_totals(
        (72_000.0 * m) as u64,
        (150_000.0 * m) as u64,
        (21_000.0 * m) as u64,
        (8_000.0 * m) as u64,
        (5.0 * m).max(1.0) as u64,
    );
    let kimi = make_totals(
        (110_000.0 * m) as u64,
        (275_000.0 * m) as u64,
        (34_000.0 * m) as u64,
        (15_000.0 * m) as u64,
        (8.0 * m).max(1.0) as u64,
    );
    let opencode = make_totals(
        (64_000.0 * m) as u64,
        (140_000.0 * m) as u64,
        (18_000.0 * m) as u64,
        (5_000.0 * m) as u64,
        (4.0 * m).max(1.0) as u64,
    );

    let mut totals = TokenTotals::default();
    let include = |id: &str| filter == "all" || filter == id;
    if include(PROVIDER_ANTIGRAVITY) {
        totals.add(&agy);
    }
    if include(PROVIDER_CODEX) {
        totals.add(&codex);
    }
    if include(PROVIDER_CLAUDE) {
        totals.add(&claude);
    }
    if include(PROVIDER_GROK) {
        totals.add(&grok);
    }
    if include(PROVIDER_KIMI) {
        totals.add(&kimi);
    }
    if include(PROVIDER_OPENCODE) {
        totals.add(&opencode);
    }

    let z = TokenTotals::default();
    DailyUsagePoint {
        date: date.format("%Y-%m-%d").to_string(),
        total_tokens: totals.total_tokens,
        antigravity_tokens: if include(PROVIDER_ANTIGRAVITY) {
            agy.total_tokens
        } else {
            0
        },
        gemini_tokens: 0,
        codex_tokens: if include(PROVIDER_CODEX) {
            codex.total_tokens
        } else {
            0
        },
        claude_tokens: if include(PROVIDER_CLAUDE) {
            claude.total_tokens
        } else {
            0
        },
        grok_tokens: if include(PROVIDER_GROK) {
            grok.total_tokens
        } else {
            0
        },
        kimi_tokens: if include(PROVIDER_KIMI) {
            kimi.total_tokens
        } else {
            0
        },
        minimax_tokens: 0,
        codebuddy_tokens: 0,
        qoder_tokens: 0,
        trae_tokens: 0,
        commandcode_tokens: 0,
        workbuddy_tokens: 0,
        doubaowork_tokens: 0,
        dsh_tokens: 0,
        opencode_tokens: if include(PROVIDER_OPENCODE) {
            opencode.total_tokens
        } else {
            0
        },
        totals,
        antigravity: if include(PROVIDER_ANTIGRAVITY) {
            agy
        } else {
            z.clone()
        },
        gemini: z.clone(),
        codex: if include(PROVIDER_CODEX) {
            codex
        } else {
            z.clone()
        },
        claude: if include(PROVIDER_CLAUDE) {
            claude
        } else {
            z.clone()
        },
        grok: if include(PROVIDER_GROK) {
            grok
        } else {
            z.clone()
        },
        kimi: if include(PROVIDER_KIMI) {
            kimi
        } else {
            z.clone()
        },
        minimax: z.clone(),
        codebuddy: z.clone(),
        qoder: z.clone(),
        trae: z.clone(),
        commandcode: z.clone(),
        workbuddy: z.clone(),
        doubaowork: z.clone(),
        dsh: z.clone(),
        opencode: if include(PROVIDER_OPENCODE) {
            opencode
        } else {
            z
        },
    }
}

fn build_demo_models_for(scale: f64, filter: &str) -> Vec<ModelUsageRow> {
    let all = vec![
        (
            "claude-sonnet-4-5",
            PROVIDER_CLAUDE,
            make_totals(
                (1_840_000.0 * scale) as u64,
                (5_320_000.0 * scale) as u64,
                (485_000.0 * scale) as u64,
                (195_000.0 * scale) as u64,
                (128.0 * scale).max(6.0) as u64,
            ),
        ),
        (
            "gemini-2.5-pro",
            PROVIDER_ANTIGRAVITY,
            make_totals(
                (1_520_000.0 * scale) as u64,
                (4_410_000.0 * scale) as u64,
                (412_000.0 * scale) as u64,
                (156_000.0 * scale) as u64,
                (104.0 * scale).max(5.0) as u64,
            ),
        ),
        (
            "gpt-5-codex",
            PROVIDER_CODEX,
            make_totals(
                (1_260_000.0 * scale) as u64,
                (3_490_000.0 * scale) as u64,
                (338_000.0 * scale) as u64,
                (122_000.0 * scale) as u64,
                (86.0 * scale).max(4.0) as u64,
            ),
        ),
        (
            "kimi-k2-thinking",
            PROVIDER_KIMI,
            make_totals(
                (680_000.0 * scale) as u64,
                (1_710_000.0 * scale) as u64,
                (215_000.0 * scale) as u64,
                (94_000.0 * scale) as u64,
                (52.0 * scale).max(3.0) as u64,
            ),
        ),
        (
            "gemini-2.5-flash",
            PROVIDER_ANTIGRAVITY,
            make_totals(
                (540_000.0 * scale) as u64,
                (1_290_000.0 * scale) as u64,
                (148_000.0 * scale) as u64,
                (42_000.0 * scale) as u64,
                (44.0 * scale).max(2.0) as u64,
            ),
        ),
        (
            "grok-code-fast-1",
            PROVIDER_GROK,
            make_totals(
                (420_000.0 * scale) as u64,
                (910_000.0 * scale) as u64,
                (126_000.0 * scale) as u64,
                (48_000.0 * scale) as u64,
                (31.0 * scale).max(2.0) as u64,
            ),
        ),
        (
            "opencode-big-pickle",
            PROVIDER_OPENCODE,
            make_totals(
                (360_000.0 * scale) as u64,
                (790_000.0 * scale) as u64,
                (98_000.0 * scale) as u64,
                (30_000.0 * scale) as u64,
                (24.0 * scale).max(2.0) as u64,
            ),
        ),
    ];

    let mut rows: Vec<ModelUsageRow> = all
        .into_iter()
        .filter(|(_, src, _)| filter == "all" || filter == *src)
        .map(|(model, source, totals)| ModelUsageRow {
            model: model.to_string(),
            source: source.to_string(),
            totals,
        })
        .collect();
    rows.sort_by(|a, b| b.totals.total_tokens.cmp(&a.totals.total_tokens));
    rows
}

fn build_range_summary(today: NaiveDate, days: i64, filter: &str) -> RangeUsageSummary {
    let mut daily = Vec::with_capacity(days as usize);
    let mut totals = TokenTotals::default();
    let mut agy = TokenTotals::default();
    let mut codex = TokenTotals::default();
    let mut claude = TokenTotals::default();
    let mut grok = TokenTotals::default();
    let mut kimi = TokenTotals::default();
    let mut opencode = TokenTotals::default();

    for offset in (0..days).rev() {
        let d = today - ChronoDuration::days(offset);
        let pt = build_day_point(d, filter);
        totals.add(&pt.totals);
        agy.add(&pt.antigravity);
        codex.add(&pt.codex);
        claude.add(&pt.claude);
        grok.add(&pt.grok);
        kimi.add(&pt.kimi);
        opencode.add(&pt.opencode);
        daily.push(pt);
    }

    let scale = (days as f64) / 7.0;
    let z = TokenTotals::default();
    RangeUsageSummary {
        totals,
        antigravity: agy,
        gemini: z.clone(),
        codex,
        claude,
        grok,
        kimi,
        minimax: z.clone(),
        codebuddy: z.clone(),
        qoder: z.clone(),
        trae: z.clone(),
        commandcode: z.clone(),
        workbuddy: z.clone(),
        doubaowork: z.clone(),
        dsh: z.clone(),
        opencode,
        models: build_demo_models_for(scale, filter),
        daily,
    }
}

fn normalize_filter(provider: Option<&str>) -> String {
    match provider.map(str::trim).filter(|s| !s.is_empty()) {
        None => "all".to_string(),
        Some(p) if p.eq_ignore_ascii_case("all") => "all".to_string(),
        Some(p) => storage::normalize_provider(p).to_string(),
    }
}

pub fn build_demo_local_token_usage(provider: Option<&str>) -> LocalTokenUsageReport {
    let filter = normalize_filter(provider);
    let today = Local::now().date_naive();
    LocalTokenUsageReport {
        provider_filter: filter.clone(),
        scanned_at: Utc::now().to_rfc3339(),
        scan_duration_ms: 8,
        antigravity_sessions: 28,
        gemini_sessions: 0,
        codex_sessions: 21,
        claude_sessions: 34,
        grok_sessions: 9,
        kimi_sessions: 14,
        minimax_sessions: 0,
        codebuddy_sessions: 0,
        qoder_sessions: 0,
        trae_sessions: 0,
        commandcode_sessions: 0,
        workbuddy_sessions: 0,
        doubaowork_sessions: 0,
        dsh_sessions: 0,
        opencode_sessions: 8,
        today: build_range_summary(today, 1, &filter),
        last_7d: build_range_summary(today, 7, &filter),
        last_30d: build_range_summary(today, 30, &filter),
    }
}

pub fn build_demo_token_usage_range(
    provider: Option<&str>,
    days: Option<i64>,
) -> LocalTokenRangeReport {
    let filter = normalize_filter(provider);
    let clamped = days.unwrap_or(30).clamp(1, 180);
    let today = Local::now().date_naive();
    LocalTokenRangeReport {
        provider_filter: filter.clone(),
        days: clamped as u32,
        scanned_at: Utc::now().to_rfc3339(),
        scan_duration_ms: 6,
        summary: build_range_summary(today, clamped, &filter),
    }
}

pub fn build_demo_heatmap_usage() -> HeatmapUsageReport {
    let today = Local::now().date_naive();
    let mut daily = Vec::with_capacity(HEATMAP_SCAN_DAYS as usize);
    for offset in (0..HEATMAP_SCAN_DAYS).rev() {
        let d = today - ChronoDuration::days(offset);
        let pt = build_day_point(d, "all");
        daily.push(HeatmapDayPoint {
            date: pt.date,
            totals: pt.totals,
            antigravity: pt.antigravity,
            gemini: pt.gemini,
            codex: pt.codex,
            claude: pt.claude,
            grok: pt.grok,
            kimi: pt.kimi,
            minimax: pt.minimax,
            codebuddy: pt.codebuddy,
            qoder: pt.qoder,
            trae: pt.trae,
            commandcode: pt.commandcode,
            workbuddy: pt.workbuddy,
            doubaowork: pt.doubaowork,
            dsh: pt.dsh,
            opencode: pt.opencode,
        });
    }

    HeatmapUsageReport {
        schema_version: HEATMAP_SCHEMA_VERSION,
        today: today.format("%Y-%m-%d").to_string(),
        days_scanned: HEATMAP_SCAN_DAYS as u32,
        scanned_at: Utc::now().to_rfc3339(),
        scan_duration_ms: 9,
        daily,
        models_30d: build_demo_models_for(4.2, "all"),
        models_90d: build_demo_models_for(12.6, "all"),
        models_180d: build_demo_models_for(24.5, "all"),
    }
}

pub fn build_demo_request_metrics(query: &RequestMetricsQuery) -> RequestMetricsReport {
    let provider_filter = normalize_filter(query.provider.as_deref());
    let range = query
        .range
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("24h")
        .to_ascii_lowercase();
    let speed_mode = match query.speed_mode.as_deref().map(str::trim) {
        Some(m) if m.eq_ignore_ascii_case(SPEED_MODE_DECODE) => SPEED_MODE_DECODE.to_string(),
        _ => SPEED_MODE_E2E.to_string(),
    };

    let now_local = Local::now();
    let now_ms = now_local.timestamp_millis();

    let catalog: &[(&str, &str, f64, f64, u64, &str)] = &[
        (
            PROVIDER_ANTIGRAVITY,
            "gemini-2.5-pro",
            82.4,
            96.8,
            640,
            PRECISION_EXACT,
        ),
        (
            PROVIDER_CLAUDE,
            "claude-sonnet-4-5",
            68.2,
            79.5,
            820,
            PRECISION_ESTIMATED,
        ),
        (
            PROVIDER_CODEX,
            "gpt-5-codex",
            74.6,
            88.1,
            710,
            PRECISION_ESTIMATED,
        ),
        (
            PROVIDER_KIMI,
            "kimi-k2-thinking",
            61.5,
            76.4,
            910,
            PRECISION_EXACT,
        ),
        (
            PROVIDER_GROK,
            "grok-code-fast-1",
            94.1,
            108.4,
            490,
            PRECISION_ESTIMATED,
        ),
        (
            PROVIDER_OPENCODE,
            "opencode-big-pickle",
            71.8,
            83.0,
            680,
            PRECISION_ESTIMATED,
        ),
    ];

    let mut all_rows: Vec<RequestLogRow> = Vec::with_capacity(42);
    for idx in 0..42usize {
        let (prov, model, base_e2e, base_dec, base_ttft, prec) = catalog[idx % catalog.len()];
        let jitter = ((idx * 17) % 11) as f64 - 5.0;
        let e2e_tps = (base_e2e + jitter * 1.4).max(24.0);
        let decode_tps = (base_dec + jitter * 1.6).max(30.0);
        let ttft_ms = (base_ttft as i64 + (idx as i64 % 5 - 2) * 85).max(220) as u64;
        let output_tokens = 420 + ((idx as u64 * 293) % 2100);
        let reasoning_tokens = if idx % 3 == 0 { output_tokens / 3 } else { 0 };
        let gen_tokens = output_tokens + reasoning_tokens;
        let decode_ms = ((gen_tokens as f64 / decode_tps) * 1000.0).round() as u64;
        let latency_ms = ttft_ms + decode_ms;
        let input_tokens = 2_400 + ((idx as u64 * 719) % 11_500);
        let cached_input_tokens = (input_tokens * (58 + (idx as u64 * 7) % 28)) / 100;
        let total_tokens = input_tokens + cached_input_tokens + gen_tokens;
        let ts_ms = now_ms - (idx as i64 * 27 * 60 * 1000) - 90_000;
        let active_tps = if speed_mode == SPEED_MODE_DECODE {
            if prec == PRECISION_EXACT {
                Some(decode_tps)
            } else {
                Some(e2e_tps)
            }
        } else {
            Some(e2e_tps)
        };
        let cache_hit_rate = Some(
            ((cached_input_tokens as f64) / ((input_tokens + cached_input_tokens).max(1) as f64))
                * 100.0,
        );

        all_rows.push(RequestLogRow {
            request_id: format!("fg-demo-req-{idx:03}"),
            provider: prov.to_string(),
            source: prov.to_string(),
            model: model.to_string(),
            ts_ms,
            input_tokens,
            cached_input_tokens,
            output_tokens,
            reasoning_tokens,
            total_tokens,
            latency_ms: Some(latency_ms),
            ttft_ms: Some(ttft_ms),
            decode_ms: Some(decode_ms),
            tps: active_tps,
            decode_tps: Some(decode_tps),
            e2e_tps: Some(e2e_tps),
            tps_precision: prec.to_string(),
            timing_precision: prec.to_string(),
            model_calls: 1,
            cache_hit_rate,
        });
    }

    let mut filtered: Vec<RequestLogRow> = all_rows
        .into_iter()
        .filter(|r| provider_filter == "all" || r.provider == provider_filter)
        .filter(|r| {
            query
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|m| r.model == m)
                .unwrap_or(true)
        })
        .collect();

    if let Some(preset) = query.preset.as_deref().map(str::trim) {
        match preset {
            "slow_ttft" => filtered.retain(|r| r.ttft_ms.unwrap_or(0) >= 800),
            "slow_speed" => filtered.retain(|r| r.tps.unwrap_or(999.0) < 68.0),
            "large_output" => filtered.retain(|r| r.output_tokens >= 1400),
            "low_cache" => filtered.retain(|r| r.cache_hit_rate.unwrap_or(100.0) < 42.0),
            _ => {}
        }
    }

    let sort_by = query.sort_by.as_deref().unwrap_or("time");
    let asc = query
        .sort_dir
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case("asc"))
        .unwrap_or(false);
    filtered.sort_by(|a, b| {
        let ord = match sort_by {
            "speed" => a
                .tps
                .unwrap_or(0.0)
                .partial_cmp(&b.tps.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal),
            "ttft" => a.ttft_ms.unwrap_or(0).cmp(&b.ttft_ms.unwrap_or(0)),
            "latency" => a.latency_ms.unwrap_or(0).cmp(&b.latency_ms.unwrap_or(0)),
            "output" => a.output_tokens.cmp(&b.output_tokens),
            "total" => a.total_tokens.cmp(&b.total_tokens),
            _ => a.ts_ms.cmp(&b.ts_ms),
        };
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });

    let total_rows = filtered.len() as u64;
    let total_out: u64 = filtered
        .iter()
        .map(|r| r.output_tokens + r.reasoning_tokens)
        .sum();
    let vis_out: u64 = filtered.iter().map(|r| r.output_tokens).sum();
    let reason_out: u64 = filtered.iter().map(|r| r.reasoning_tokens).sum();
    let avg_e2e = if filtered.is_empty() {
        None
    } else {
        Some(filtered.iter().filter_map(|r| r.e2e_tps).sum::<f64>() / filtered.len() as f64)
    };
    let avg_dec = if filtered.is_empty() {
        None
    } else {
        Some(filtered.iter().filter_map(|r| r.decode_tps).sum::<f64>() / filtered.len() as f64)
    };
    let active_avg = if speed_mode == SPEED_MODE_DECODE {
        avg_dec
    } else {
        avg_e2e
    };
    let mut ttfts: Vec<u64> = filtered.iter().filter_map(|r| r.ttft_ms).collect();
    ttfts.sort_unstable();
    let ttft_p50 = ttfts.get(ttfts.len() / 2).copied();
    let ttft_p95 = ttfts.get((ttfts.len() * 95) / 100).copied();
    let mut lats: Vec<u64> = filtered.iter().filter_map(|r| r.latency_ms).collect();
    lats.sort_unstable();
    let lat_p50 = lats.get(lats.len() / 2).copied();
    let exact_cnt = filtered
        .iter()
        .filter(|r| r.timing_precision == PRECISION_EXACT)
        .count() as u64;
    let est_cnt = total_rows.saturating_sub(exact_cnt);
    let total_in: u64 = filtered.iter().map(|r| r.input_tokens).sum();
    let total_cached: u64 = filtered.iter().map(|r| r.cached_input_tokens).sum();

    let summary = RequestMetricsSummary {
        speed_mode: speed_mode.clone(),
        total_requests: total_rows,
        timed_requests: total_rows,
        speed_samples: total_rows,
        exact_speed_samples: exact_cnt,
        estimated_speed_samples: est_cnt,
        tps: active_avg,
        tps_precision: if exact_cnt > 0 && est_cnt > 0 {
            PRECISION_MIXED.to_string()
        } else if exact_cnt > 0 {
            PRECISION_EXACT.to_string()
        } else {
            PRECISION_ESTIMATED.to_string()
        },
        exact_tps: avg_dec,
        estimated_tps: avg_e2e,
        decode_tps: avg_dec,
        decode_speed_samples: total_rows,
        e2e_tps: avg_e2e,
        e2e_speed_samples: total_rows,
        recent_tps: active_avg.map(|v| v + 3.2),
        recent_samples: total_rows.min(12),
        recent_window: "15m".to_string(),
        ttft_samples: total_rows,
        exact_ttft_samples: exact_cnt,
        estimated_ttft_samples: est_cnt,
        ttft_p50_ms: ttft_p50,
        ttft_p95_ms: ttft_p95,
        ttft_precision: PRECISION_MIXED.to_string(),
        exact_ttft_p50_ms: ttft_p50,
        estimated_ttft_p50_ms: ttft_p50.map(|v| v + 40),
        latency_p50_ms: lat_p50,
        latency_precision: PRECISION_MIXED.to_string(),
        total_output_tokens: total_out,
        visible_output_tokens: vis_out,
        reasoning_tokens: reason_out,
        cache_hit_rate: Some(
            (total_cached as f64 / (total_in + total_cached).max(1) as f64) * 100.0,
        ),
    };

    let bucket_count: i64 = match range.as_str() {
        "7d" => 7,
        "30d" => 14,
        _ => 12,
    };
    let mut buckets = Vec::with_capacity(bucket_count as usize);
    for i in (0..bucket_count).rev() {
        let is_daily = matches!(range.as_str(), "7d" | "30d");
        let (key, label) = if is_daily {
            let d = now_local.date_naive() - ChronoDuration::days(i);
            (d.format("%Y-%m-%d").to_string(), d.format("%m/%d").to_string())
        } else {
            let dt = now_local - ChronoDuration::hours(i * 2);
            (
                dt.format("%Y-%m-%d-%H").to_string(),
                dt.format("%H:00").to_string(),
            )
        };
        let wave = ((i * 7 + 3) % 9) as f64;
        let base_tps = active_avg.unwrap_or(74.0) - 9.0 + wave * 2.4;
        buckets.push(RequestSpeedBucket {
            key,
            label,
            requests: 2 + ((i as u64 * 3) % 6),
            speed_samples: 2 + ((i as u64 * 3) % 6),
            exact_speed_samples: 1 + ((i as u64) % 3),
            estimated_speed_samples: 1 + ((i as u64 * 2) % 3),
            tps: Some(base_tps.max(36.0)),
            tps_precision: PRECISION_MIXED.to_string(),
            ttft_samples: 2 + ((i as u64 * 3) % 6),
            ttft_p50_ms: Some(540 + ((i as u64 * 57) % 310)),
            ttft_precision: PRECISION_MIXED.to_string(),
            output_tokens: 1_800 + ((i as u64 * 491) % 3_200),
        });
    }

    let models: Vec<ModelSpeedSummary> = catalog
        .iter()
        .filter(|(prov, _, _, _, _, _)| provider_filter == "all" || *prov == provider_filter)
        .map(|(prov, model, e2e, dec, ttft, prec)| ModelSpeedSummary {
            provider: (*prov).to_string(),
            source: (*prov).to_string(),
            model: (*model).to_string(),
            requests: 7,
            output_tokens: 8_400,
            visible_output_tokens: 6_800,
            reasoning_tokens: 1_600,
            speed_samples: 7,
            exact_speed_samples: if *prec == PRECISION_EXACT { 7 } else { 0 },
            estimated_speed_samples: if *prec == PRECISION_EXACT { 0 } else { 7 },
            tps: Some(if speed_mode == SPEED_MODE_DECODE {
                *dec
            } else {
                *e2e
            }),
            estimated_tps: Some(*e2e),
            decode_tps: Some(*dec),
            decode_samples: 7,
            e2e_tps: Some(*e2e),
            e2e_samples: 7,
            tps_precision: (*prec).to_string(),
            ttft_samples: 7,
            ttft_p50_ms: Some(*ttft),
            ttft_p95_ms: Some(*ttft + 290),
            ttft_precision: (*prec).to_string(),
            latency_p50_ms: Some(*ttft + 11_200),
            latency_precision: (*prec).to_string(),
        })
        .collect();

    let page_size = query.page_size.unwrap_or(50).min(100);
    let page = query.page.unwrap_or(0);
    let offset = query.offset.unwrap_or(page * page_size);
    let page_rows = if page_size == 0 {
        Vec::new()
    } else {
        filtered
            .into_iter()
            .skip(offset)
            .take(page_size)
            .collect::<Vec<_>>()
    };
    let has_more = (offset + page_rows.len()) < total_rows as usize;
    let next_cursor_ts_ms = page_rows.last().map(|r| r.ts_ms);
    let next_cursor_request_id = page_rows.last().map(|r| r.request_id.clone());

    RequestMetricsReport {
        scanned_at: Utc::now().to_rfc3339(),
        scan_duration_ms: 5,
        cached: false,
        provider: provider_filter,
        range,
        speed_mode,
        model_filter: query.model.clone(),
        bucket_key: query.bucket_key.clone(),
        preset: query.preset.clone(),
        summary,
        buckets,
        models,
        page,
        page_size,
        total_rows,
        has_more,
        next_cursor_ts_ms,
        next_cursor_request_id,
        rows: page_rows,
    }
}

pub fn build_demo_retention_audit() -> Vec<CliRetentionStatus> {
    vec![
        CliRetentionStatus {
            id: "claude".to_string(),
            provider_id: PROVIDER_CLAUDE.to_string(),
            label: "Claude Code".to_string(),
            installed_or_present: true,
            settings_path: "/Users/demo/.claude/settings.json".to_string(),
            display_path: "~/.claude/settings.json".to_string(),
            settings_exists: true,
            status: "extended".to_string(),
            effective_days: Some(180),
            needs_attention: false,
            config_key: "cleanupPeriodDays".to_string(),
            snippet_json: "{\n  \"cleanupPeriodDays\": 180\n}".to_string(),
            cli_command: None,
        },
        CliRetentionStatus {
            id: "gemini".to_string(),
            provider_id: PROVIDER_ANTIGRAVITY.to_string(),
            label: "Gemini CLI".to_string(),
            installed_or_present: true,
            settings_path: "/Users/demo/.gemini/settings.json".to_string(),
            display_path: "~/.gemini/settings.json".to_string(),
            settings_exists: true,
            status: "limited_default".to_string(),
            effective_days: Some(30),
            needs_attention: true,
            config_key: "general.sessionRetention".to_string(),
            snippet_json: "{\n  \"general\": {\n    \"sessionRetention\": {\n      \"enabled\": true,\n      \"maxAge\": \"180d\"\n    }\n  }\n}".to_string(),
            cli_command: None,
        },
    ]
}

/// Deterministic timestamp helper used by unit tests.
#[cfg(test)]
fn _demo_timestamp_for_test(date: NaiveDate) -> i64 {
    Local
        .from_local_datetime(&date.and_hms_opt(12, 0, 0).unwrap())
        .unwrap()
        .timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_snapshots_contain_only_synthetic_accounts() {
        let snaps = build_demo_snapshots();
        assert!(snaps.len() >= 5);
        for snap in snaps.values() {
            if let Some(acct) = &snap.account {
                assert!(
                    acct.ends_with("@frostgauge.local"),
                    "unexpected non-synthetic demo account: {acct}"
                );
            }
            assert!(!snap.groups.is_empty() || snap.balance.is_some());
        }
    }

    #[test]
    fn demo_token_and_request_reports_are_populated() {
        let usage = build_demo_local_token_usage(None);
        assert!(usage.today.totals.total_tokens > 0);
        assert!(usage.last_7d.daily.len() == 7);
        assert!(!usage.last_7d.models.is_empty());

        let metrics = build_demo_request_metrics(&RequestMetricsQuery::default());
        assert!(metrics.total_rows > 0);
        assert!(!metrics.rows.is_empty());
        assert!(!metrics.buckets.is_empty());
        assert!(metrics.summary.tps.is_some());
        let summary_hit = metrics.summary.cache_hit_rate.expect("summary cache hit rate");
        assert!(
            (10.0..=95.0).contains(&summary_hit),
            "expected percentage 0..100 cache_hit_rate, got {summary_hit}"
        );
        for row in &metrics.rows {
            if let Some(hit) = row.cache_hit_rate {
                assert!(
                    (0.0..=100.0).contains(&hit) && hit > 1.0,
                    "expected row percentage 0..100 cache_hit_rate, got {hit}"
                );
            }
        }
        let _ = _demo_timestamp_for_test(Local::now().date_naive());
    }
}

pub fn build_demo_radar_feed() -> crate::radar::RadarFeed {
    use crate::radar::{
        RadarFeed, RadarForecast, RadarItem, RadarProviderStatus, RadarSource,
    };
    let now = chrono::Utc::now();
    let iso_ago = |hours: i64| (now - chrono::Duration::hours(hours)).to_rfc3339();
    let iso_ahead = |days: i64| (now + chrono::Duration::days(days)).to_rfc3339();
    RadarFeed {
        schema_version: 1,
        generated_at: iso_ago(0),
        sources: vec![
            RadarSource {
                id: "codex-reset".to_string(),
                name: "codex-reset.com".to_string(),
                url: "https://codex-reset.com/".to_string(),
                ok: true,
            },
            RadarSource {
                id: "claude-resets".to_string(),
                name: "claude-resets.com".to_string(),
                url: "https://claude-resets.com/".to_string(),
                ok: true,
            },
            RadarSource {
                id: "models-dev".to_string(),
                name: "models.dev".to_string(),
                url: "https://models.dev/".to_string(),
                ok: true,
            },
        ],
        forecasts: vec![RadarForecast {
            provider: "codex".to_string(),
            prob_24h: Some(14),
            prob_48h: Some(28),
            confidence: Some("medium".to_string()),
            last_reset_at: Some(iso_ago(2)),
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
                description: "All Systems Operational".to_string(),
                updated_at: Some(iso_ago(1)),
                source_url: "https://status.openai.com/".to_string(),
            },
            RadarProviderStatus {
                provider: "claude".to_string(),
                indicator: "none".to_string(),
                description: "All Systems Operational".to_string(),
                updated_at: Some(iso_ago(1)),
                source_url: "https://status.claude.com/".to_string(),
            },
            RadarProviderStatus {
                provider: "dsh".to_string(),
                indicator: "none".to_string(),
                description: "Operational".to_string(),
                updated_at: Some(iso_ago(3)),
                source_url: "https://status.deepseek.com/".to_string(),
            },
            RadarProviderStatus {
                provider: "grok".to_string(),
                indicator: "minor".to_string(),
                description: "Degraded agent latency".to_string(),
                updated_at: Some(iso_ago(2)),
                source_url: "https://status.x.ai/".to_string(),
            },
        ],
        items: vec![
            RadarItem {
                id: "demo:codex-reset".to_string(),
                source_id: "codex-reset".to_string(),
                category: "reset".to_string(),
                provider: "codex".to_string(),
                kind: "reset".to_string(),
                title: "Codex global usage reset (synthetic demo)".to_string(),
                summary: "Demo announcement mirroring codex-reset.com feed structure.".to_string(),
                published_at: iso_ago(2),
                usable_until: None,
                scope: Some("Plus / Pro".to_string()),
                url: Some("https://codex-reset.com/".to_string()),
                source_name: "codex-reset.com".to_string(),
                source_url: "https://codex-reset.com/".to_string(),
                trust: "community".to_string(),
            },
            RadarItem {
                id: "demo:claude-promo".to_string(),
                source_id: "claude-resets".to_string(),
                category: "reset".to_string(),
                provider: "claude".to_string(),
                kind: "policy".to_string(),
                title: "Claude holiday 2x usage promotion (demo)".to_string(),
                summary: "Usage counts at half rate toward 5-hour and weekly limits.".to_string(),
                published_at: iso_ago(18),
                usable_until: Some(iso_ahead(6)),
                scope: Some("Pro, Max, Ultra + Team".to_string()),
                url: Some("https://claude-resets.com/".to_string()),
                source_name: "claude-resets.com".to_string(),
                source_url: "https://claude-resets.com/".to_string(),
                trust: "community".to_string(),
            },
            RadarItem {
                id: "demo:model-drop".to_string(),
                source_id: "models-dev".to_string(),
                category: "release".to_string(),
                provider: "antigravity".to_string(),
                kind: "model".to_string(),
                title: "Gemini Demo Ultra".to_string(),
                summary: "1M ctx · $2/$10 per 1M · Synthetic demo model launch".to_string(),
                published_at: iso_ago(30),
                usable_until: None,
                scope: Some("gemini".to_string()),
                url: Some("https://models.dev/".to_string()),
                source_name: "models.dev".to_string(),
                source_url: "https://models.dev/".to_string(),
                trust: "community".to_string(),
            },
            RadarItem {
                id: "demo:cli-release".to_string(),
                source_id: "gh-claude-code".to_string(),
                category: "release".to_string(),
                provider: "claude".to_string(),
                kind: "cli".to_string(),
                title: "Claude Code v2.x Demo Release".to_string(),
                summary: "Improved context management and tool latency.".to_string(),
                published_at: iso_ago(40),
                usable_until: None,
                scope: None,
                url: Some("https://github.com/anthropics/claude-code/releases".to_string()),
                source_name: "Claude Code Releases".to_string(),
                source_url: "https://github.com/anthropics/claude-code/releases".to_string(),
                trust: "official".to_string(),
            },
        ],
    }
}
