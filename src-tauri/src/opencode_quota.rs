//! OpenCode CLI & Desktop shared local SQLite token scanner + OpenCode Go official quota adapter.
//!
//! Local token analytics stay zero-network / zero-OAuth:
//! - OpenCode CLI and OpenCode Desktop share one local SQLite store:
//!   `$XDG_DATA_HOME/opencode/opencode.db` or `~/.local/share/opencode/opencode.db`.
//! - The database is opened strictly read-only. A live WAL/SHM pair is read through
//!   SQLite's read-only connection. A database with an active WAL but no SHM sidecar
//!   cannot be read safely without creating sidecars, so it is skipped and reported.
//! - Only assistant token records and their model/provider/timestamp metadata are
//!   projected through SQLite JSON extraction. The full message `data` blob, prompts,
//!   credentials, message text, tool content and `part` rows are never selected or read.
//! - Token buckets are normalized to VibeBar's disjoint invariant:
//!   `input_tokens + cached_input_tokens + output_tokens + reasoning_tokens == total_tokens`.
//!   OpenCode's `input` excludes cache reads/writes, so cache writes are folded into
//!   `input_tokens` (matching VibeBar's input-including-writes convention), while
//!   cache reads are reported separately as `cached_input_tokens`.
//!
//! OpenCode Go quota uses only the unmodified official `opencode` CLI:
//! - Spawns `opencode api --standalone get /api/experimental/usage/limits` with a bounded timeout
//!   (avoiding leaving a background `opencode serve --service` daemon running).
//! - Never reads credentials, cookies, Keychain, account details, or conversation text,
//!   and never calls vendor HTTP endpoints directly.
//! - Only `data.go.rolling` (5-hour) and `data.go.weekly` (weekly) `percent` + `resetsAt`
//!   are parsed. Monthly quota, Console budgets and workspace/account metadata are ignored.
//!   The official CLI reports used percent (0..=100), so VibeBar exposes remaining percent.
//! - When no CLI is installed, the CLI is an older version without this route, or the user is
//!   not signed in to Console / not subscribed to Go, VibeBar degrades cleanly to `LOCAL_SOURCE`
//!   so local SQLite token analytics continue working without fake 0% quotas or false login errors.

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::node_cli;
use crate::pty_quota::{QuotaGroup, QuotaSnapshot, QuotaWindow};

pub const LOCAL_SOURCE: &str = "official_opencode_cli_local";
pub const OFFICIAL_SOURCE: &str = "official_opencode_cli";
const USAGE_LIMITS_PATH: &str = "/api/experimental/usage/limits";
const OPENCODE_GO_GROUP: &str = "OpenCode Go";
const LOCAL_TOKENS_PLAN: &str = "Local Tokens";
const CLI_NOT_FOUND_ERR: &str =
    "Official OpenCode CLI not found (`opencode`). Install OpenCode CLI or Desktop to check OpenCode Go quota.";
const UNSUPPORTED_CLI_ERR: &str =
    "OpenCode Go quota unavailable: installed `opencode` CLI does not support `/api/experimental/usage/limits`. Update OpenCode to v2.6+ or select the Desktop CLI path in Settings.";
const INVALID_RESPONSE_ERR: &str =
    "OpenCode Go quota unavailable: response omitted required Go quota fields.";
const DEFAULT_MODEL: &str = "opencode-unknown";
const MAX_SANITY_TOKENS: u64 = 1_000_000_000;
const MAX_MODEL_LEN: usize = 200;
const BUSY_TIMEOUT: Duration = Duration::from_millis(250);
const EPOCH_SECONDS_UPPER_BOUND: i64 = 100_000_000_000;

#[derive(Debug, Clone)]
pub struct OpenCodeUsageRecord {
    pub session_id: String,
    pub msg_id: Option<String>,
    pub ts_ms: i64,
    pub local_date: NaiveDate,
    pub model: String,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub total_tokens: u64,
    pub cache_writes: Option<u64>,
    pub turns: u64,
}

pub fn db_path_under_data_home(data_home: &Path) -> PathBuf {
    data_home.join("opencode").join("opencode.db")
}

pub fn db_path_under_home(home: &Path) -> PathBuf {
    db_path_under_data_home(&home.join(".local").join("share"))
}

pub fn default_db_path() -> Option<PathBuf> {
    if let Some(raw) = env::var_os("XDG_DATA_HOME") {
        let trimmed = raw.to_string_lossy();
        let trimmed = trimmed.trim();
        if !trimmed.is_empty() {
            let xdg_path = Path::new(&raw);
            if xdg_path.is_absolute() {
                return Some(db_path_under_data_home(xdg_path));
            }
        }
    }
    dirs::home_dir().map(|home| db_path_under_home(&home))
}

pub fn has_local_opencode_db() -> bool {
    default_db_path().is_some_and(|path| path.is_file())
}

fn push_unique_executable(out: &mut Vec<PathBuf>, candidate: PathBuf) {
    if crate::codebuddy_quota::is_executable_file(&candidate) && !out.contains(&candidate) {
        out.push(candidate);
    }
}

/// Collect installed official OpenCode CLI candidates (PATH/Node locations first,
/// followed by install-script locations and bundled Desktop app binaries).
fn candidate_opencode_binaries() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(found) = node_cli::find_binary("opencode", None) {
        out.push(found);
    }
    if let Some(home) = dirs::home_dir() {
        #[cfg(windows)]
        {
            push_unique_executable(
                &mut out,
                home.join(".opencode").join("bin").join("opencode.exe"),
            );
            push_unique_executable(
                &mut out,
                home.join(".opencode").join("bin").join("opencode.cmd"),
            );
            push_unique_executable(
                &mut out,
                home.join(".local").join("bin").join("opencode.exe"),
            );
            push_unique_executable(
                &mut out,
                home.join(".local").join("bin").join("opencode.cmd"),
            );
        }
        push_unique_executable(&mut out, home.join(".opencode").join("bin").join("opencode"));
        push_unique_executable(&mut out, home.join(".local").join("bin").join("opencode"));
        #[cfg(target_os = "macos")]
        {
            push_unique_executable(
                &mut out,
                PathBuf::from("/Applications/OpenCode.app/Contents/Resources/opencode-cli"),
            );
            push_unique_executable(
                &mut out,
                home.join("Applications/OpenCode.app/Contents/Resources/opencode-cli"),
            );
        }
    } else {
        #[cfg(target_os = "macos")]
        push_unique_executable(
            &mut out,
            PathBuf::from("/Applications/OpenCode.app/Contents/Resources/opencode-cli"),
        );
    }
    #[cfg(windows)]
    if let Some(local_appdata) = env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_appdata);
        push_unique_executable(
            &mut out,
            base.join("Programs")
                .join("ai.opencode.desktop")
                .join("resources")
                .join("opencode-cli.exe"),
        );
        push_unique_executable(
            &mut out,
            base.join("OpenCode")
                .join("resources")
                .join("opencode-cli.exe"),
        );
    }
    out
}

/// Locate the unmodified official OpenCode CLI without reading any credential files.
/// Explicit `custom_path` overrides auto-detection with no fallback.
fn find_opencode_binary(custom_path: Option<&str>) -> Result<PathBuf, String> {
    if let Some(trimmed) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        return node_cli::find_binary("opencode", Some(trimmed));
    }
    candidate_opencode_binaries()
        .into_iter()
        .next()
        .ok_or_else(|| CLI_NOT_FOUND_ERR.to_string())
}

/// Path shown by provider detection: the official CLI binary (matching `dsh_quota.rs`).
/// Local-DB-only installs are handled by `has_local_opencode_db()` + `is_provider_refreshable`.
pub fn detect_provider_path(custom_path: Option<&str>) -> Option<PathBuf> {
    find_opencode_binary(custom_path).ok()
}

fn parse_resets_at_ms(value: &JsonValue) -> Option<i64> {
    let ms = match value {
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                i
            } else {
                let f = n.as_f64()?;
                if !f.is_finite() || f <= 0.0 {
                    return None;
                }
                f as i64
            }
        }
        JsonValue::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Ok(n) = trimmed.parse::<i64>() {
                n
            } else {
                return DateTime::parse_from_rfc3339(trimmed)
                    .ok()
                    .map(|dt| dt.timestamp_millis())
                    .filter(|&ts| ts > 0);
            }
        }
        _ => return None,
    };
    if ms <= 0 || DateTime::from_timestamp_millis(ms).is_none() {
        return None;
    }
    Some(ms)
}

fn format_resets_in_ms(resets_at_ms: i64, now_ms: i64) -> String {
    let diff_secs = resets_at_ms.saturating_sub(now_ms) / 1000;
    if diff_secs < 60 {
        return "< 1m".to_string();
    }
    let total_mins = diff_secs / 60;
    let days = total_mins / (24 * 60);
    let hours = (total_mins % (24 * 60)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        }
    } else {
        format!("{mins}m")
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn parse_go_meter(meter: &JsonValue, now_ms: i64) -> Result<QuotaWindow, String> {
    let obj = meter
        .as_object()
        .ok_or_else(|| INVALID_RESPONSE_ERR.to_string())?;
    let used_raw = obj
        .get("percent")
        .and_then(JsonValue::as_f64)
        .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
        .ok_or_else(|| INVALID_RESPONSE_ERR.to_string())?;
    let used_percent = round2(used_raw.clamp(0.0, 100.0));
    let remaining_percent = round2((100.0 - used_percent).clamp(0.0, 100.0));
    let resets_at_ms = obj
        .get("resetsAt")
        .and_then(parse_resets_at_ms)
        .ok_or_else(|| INVALID_RESPONSE_ERR.to_string())?;
    let resets_in = format_resets_in_ms(resets_at_ms, now_ms);
    let status_text = format!("Resets in {resets_in}");
    Ok(QuotaWindow {
        remaining_percent,
        used_percent,
        status_text,
        resets_in: Some(resets_in),
    })
}

#[derive(Debug, Clone)]
enum UsageLimitsOutcome {
    Go(QuotaGroup),
    NoGoQuota,
}

fn parse_usage_limits_outcome(raw: &str, now_ms: i64) -> Result<UsageLimitsOutcome, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(
            "OpenCode Go quota unavailable: official `opencode` CLI returned no response."
                .to_string(),
        );
    }
    let root: JsonValue = serde_json::from_str(trimmed).map_err(|_| {
        "OpenCode Go quota unavailable: official `opencode` CLI returned invalid JSON.".to_string()
    })?;
    let data = root
        .get("data")
        .ok_or_else(|| INVALID_RESPONSE_ERR.to_string())?;
    if data.is_null() {
        return Ok(UsageLimitsOutcome::NoGoQuota);
    }
    let Some(data_obj) = data.as_object() else {
        return Err(INVALID_RESPONSE_ERR.to_string());
    };
    let go = match data_obj.get("go") {
        None | Some(JsonValue::Null) => return Ok(UsageLimitsOutcome::NoGoQuota),
        Some(v) if v.is_object() => v,
        Some(_) => return Err(INVALID_RESPONSE_ERR.to_string()),
    };
    let rolling = go
        .get("rolling")
        .ok_or_else(|| INVALID_RESPONSE_ERR.to_string())?;
    let weekly = go
        .get("weekly")
        .ok_or_else(|| INVALID_RESPONSE_ERR.to_string())?;
    let five_hour = parse_go_meter(rolling, now_ms)?;
    let weekly = parse_go_meter(weekly, now_ms)?;
    Ok(UsageLimitsOutcome::Go(QuotaGroup {
        name: OPENCODE_GO_GROUP.to_string(),
        models: Vec::new(),
        weekly: Some(weekly),
        five_hour: Some(five_hour),
    }))
}

#[cfg(test)]
fn parse_usage_limits_group(raw: &str, now_ms: i64) -> Result<QuotaGroup, String> {
    match parse_usage_limits_outcome(raw, now_ms)? {
        UsageLimitsOutcome::Go(group) => Ok(group),
        UsageLimitsOutcome::NoGoQuota => Err(INVALID_RESPONSE_ERR.to_string()),
    }
}

fn build_opencode_local_snapshot(source_path: String) -> QuotaSnapshot {
    QuotaSnapshot {
        provider: "opencode".to_string(),
        source: LOCAL_SOURCE.to_string(),
        agy_binary: source_path,
        cli_version: None,
        account: None,
        balance: None,
        plan: Some(LOCAL_TOKENS_PLAN.to_string()),
        fetched_at: Utc::now().to_rfc3339(),
        cached: false,
        groups: Vec::new(),
    }
}

fn build_opencode_go_snapshot(group: QuotaGroup, binary_display: String) -> QuotaSnapshot {
    QuotaSnapshot {
        provider: "opencode".to_string(),
        source: OFFICIAL_SOURCE.to_string(),
        agy_binary: binary_display,
        cli_version: None,
        account: None,
        balance: None,
        plan: Some(OPENCODE_GO_GROUP.to_string()),
        fetched_at: Utc::now().to_rfc3339(),
        cached: false,
        groups: vec![group],
    }
}

fn looks_like_unsupported_cli(lower: &str) -> bool {
    [
        "opencode completion",
        "start opencode tui",
        "unknown command",
        "http 404",
        "404 not found",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn looks_like_network_failure(lower: &str) -> bool {
    [
        "fetch failed",
        "econnrefused",
        "econnreset",
        "etimedout",
        "enotfound",
        "eai_again",
        "getaddrinfo",
        "dns lookup",
        "network error",
        "proxy",
        "timed out",
        "timeout",
        "socket hang up",
        "connection refused",
        "connection reset",
        "tls",
        "ssl",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

enum BinaryFetchError {
    Unsupported(String),
    Other(String),
}

impl BinaryFetchError {
    fn into_string(self) -> String {
        match self {
            Self::Unsupported(msg) | Self::Other(msg) => msg,
        }
    }
}

fn fetch_opencode_quota_from_binary_inner(
    binary: &Path,
    timeout: Duration,
) -> Result<QuotaSnapshot, BinaryFetchError> {
    let proxy_plan = crate::cli_proxy::resolve_cli_proxy_plan();
    let (code, stdout, stderr) = node_cli::run(
        "opencode",
        binary,
        &["api", "--standalone", "get", USAGE_LIMITS_PATH],
        timeout,
        &proxy_plan,
        |_| {},
    )
    .map_err(BinaryFetchError::Other)?;
    if code != 0 {
        let failure_text = format!("{stderr}\n{stdout}").to_ascii_lowercase();
        if looks_like_unsupported_cli(&failure_text) {
            return Err(BinaryFetchError::Unsupported(
                UNSUPPORTED_CLI_ERR.to_string(),
            ));
        }
        if looks_like_network_failure(&failure_text) {
            return Err(BinaryFetchError::Other(
                "OpenCode Go quota unavailable: official `opencode` CLI could not reach the OpenCode service. Check network or proxy settings."
                    .to_string(),
            ));
        }
        return Err(BinaryFetchError::Other(format!(
            "OpenCode Go quota unavailable: official `opencode` CLI exited with status {code}."
        )));
    }
    let binary_display = binary.to_string_lossy().into_owned();
    match parse_usage_limits_outcome(&stdout, Utc::now().timestamp_millis())
        .map_err(BinaryFetchError::Other)?
    {
        UsageLimitsOutcome::Go(group) => Ok(build_opencode_go_snapshot(group, binary_display)),
        UsageLimitsOutcome::NoGoQuota => Ok(build_opencode_local_snapshot(binary_display)),
    }
}

fn fetch_opencode_quota_from_binary(
    binary: &Path,
    timeout: Duration,
) -> Result<QuotaSnapshot, String> {
    fetch_opencode_quota_from_binary_inner(binary, timeout).map_err(BinaryFetchError::into_string)
}

/// Query OpenCode Go weekly + 5-hour quota strictly through the logged-in,
/// unmodified official `opencode` CLI. Degrades cleanly to `LOCAL_SOURCE` when no
/// CLI is installed (and local `opencode.db` exists), when all detected CLIs predate
/// `/api/experimental/usage/limits`, or when the user is not signed in to Console /
/// not subscribed to Go. Returns `Err` (never a fake 0%) on network/timeout/malformed Go errors.
pub fn fetch_opencode_quota(
    custom_path: Option<&str>,
    timeout: Duration,
) -> Result<QuotaSnapshot, String> {
    if let Some(trimmed) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let binary = node_cli::find_binary("opencode", Some(trimmed))?;
        return fetch_opencode_quota_from_binary(&binary, timeout);
    }
    let candidates = candidate_opencode_binaries();
    if candidates.is_empty() {
        if let Some(db) = default_db_path().filter(|p| p.is_file()) {
            return Ok(build_opencode_local_snapshot(
                db.to_string_lossy().into_owned(),
            ));
        }
        return Err(CLI_NOT_FOUND_ERR.to_string());
    }
    let mut last_unsupported: Option<String> = None;
    for binary in candidates {
        match fetch_opencode_quota_from_binary_inner(&binary, timeout) {
            Ok(snap) => return Ok(snap),
            Err(BinaryFetchError::Unsupported(msg)) => {
                last_unsupported = Some(msg);
            }
            Err(BinaryFetchError::Other(msg)) => return Err(msg),
        }
    }
    if let Some(db) = default_db_path().filter(|p| p.is_file()) {
        return Ok(build_opencode_local_snapshot(
            db.to_string_lossy().into_owned(),
        ));
    }
    Err(last_unsupported.unwrap_or_else(|| CLI_NOT_FOUND_ERR.to_string()))
}

fn sibling_path(path: &Path, suffix: &str) -> PathBuf {
    let mut raw = path.as_os_str().to_os_string();
    raw.push(suffix);
    PathBuf::from(raw)
}

fn encode_sqlite_immutable_ro_uri(abs_path: &Path) -> Option<String> {
    let raw = abs_path.to_str()?;
    let normalized = raw.replace('\\', "/");
    let mut uri = String::from("file://");
    if !normalized.starts_with('/') {
        uri.push('/');
    }
    for byte in normalized.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                uri.push(byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    Some(uri)
}

fn sqlite_is_readable(conn: &Connection) -> bool {
    conn.prepare("SELECT 1 FROM sqlite_master LIMIT 1").is_ok()
}

fn sidecar_state(db_path: &Path) -> (bool, bool) {
    let wal_path = sibling_path(db_path, "-wal");
    let shm_path = sibling_path(db_path, "-shm");
    let wal_nonempty = fs::metadata(&wal_path)
        .map(|m| m.is_file() && m.len() > 0)
        .unwrap_or(false);
    let shm_exists = shm_path.is_file();
    (wal_nonempty, shm_exists)
}

fn is_sqlite_retryable_err(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    [
        "corrupt",
        "not a database",
        "busy",
        "locked",
        "cantopen",
        "unable to open",
        "malformed",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Open the OpenCode database strictly read-only without modifying the source or creating sidecars.
/// Returns `(connection, used_immutable)`.
/// When no non-empty `-wal` exists (even if a stale `-shm` is present), always open with
/// `immutable=1` so SQLite never creates a persistent `-wal` sidecar or rewrites `-shm`.
pub(crate) fn open_opencode_readonly(db_path: &Path) -> Result<(Connection, bool), String> {
    if !db_path.is_file() {
        return Err(format!(
            "OpenCode SQLite database not found: {}",
            db_path.display()
        ));
    }
    let canonical = fs::canonicalize(db_path).ok().filter(|p| p != db_path);
    let (wal_a, shm_a) = sidecar_state(db_path);
    let (wal_b, shm_b) = canonical
        .as_deref()
        .map(sidecar_state)
        .unwrap_or((false, false));
    let wal_nonempty = wal_a || wal_b;
    let shm_exists = shm_a || shm_b;
    let target_path = canonical.as_deref().unwrap_or(db_path);
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;

    if !wal_nonempty {
        let abs = std::path::absolute(target_path).unwrap_or_else(|_| target_path.to_path_buf());
        let uri = encode_sqlite_immutable_ro_uri(&abs).ok_or_else(|| {
            format!(
                "OpenCode SQLite path is not valid UTF-8: {}",
                db_path.display()
            )
        })?;
        let conn =
            Connection::open_with_flags(&uri, flags | OpenFlags::SQLITE_OPEN_URI).map_err(|e| {
                format!(
                    "Failed to open OpenCode SQLite DB {}: {e}",
                    db_path.display()
                )
            })?;
        let _ = conn.busy_timeout(Duration::ZERO);
        if !sqlite_is_readable(&conn) {
            return Err(format!(
                "OpenCode SQLite DB is not readable: {}",
                db_path.display()
            ));
        }
        return Ok((conn, true));
    }

    if !shm_exists {
        return Err(format!(
            "OpenCode SQLite WAL found without -shm sidecar ({}); skipping read to avoid modifying source",
            db_path.display()
        ));
    }

    // Active non-empty WAL with existing SHM: read live snapshot through a read-only connection.
    let conn = Connection::open_with_flags(target_path, flags).map_err(|e| {
        format!(
            "Failed to open OpenCode live-WAL SQLite DB {}: {e}",
            db_path.display()
        )
    })?;
    let _ = conn.busy_timeout(BUSY_TIMEOUT);
    if !sqlite_is_readable(&conn) {
        return Err(format!(
            "OpenCode live-WAL SQLite DB is not readable: {}",
            db_path.display()
        ));
    }
    Ok((conn, false))
}

/// Run a read-only query against `db_path`, retrying once if an `immutable=1` open races
/// against a concurrent OpenCode startup/write transition.
pub(crate) fn with_opencode_readonly_retry<T, F>(db_path: &Path, mut f: F) -> Result<T, String>
where
    F: FnMut(&Connection) -> Result<T, String>,
{
    let (conn, used_immutable) = open_opencode_readonly(db_path)?;
    match f(&conn) {
        Ok(val) => Ok(val),
        Err(err) if used_immutable && is_sqlite_retryable_err(&err) => {
            drop(conn);
            let (conn_retry, _) = open_opencode_readonly(db_path)?;
            f(&conn_retry)
        }
        Err(err) => Err(err),
    }
}

/// Build `LEFT JOIN` and `WHERE` predicates to exclude historical assistant messages
/// copied into forked OpenCode sessions (`session_v2.fork_session_id` / v1 `session.parent_id`).
pub(crate) fn fork_filter_join_and_where(
    conn: &Connection,
    table: &str,
    alias: &str,
) -> (String, Vec<String>) {
    let mut joins = Vec::new();
    let mut preds = Vec::new();
    let has_all = |tbl: &str, required: &[&str]| {
        table_columns(conn, tbl)
            .ok()
            .is_some_and(|cols| required.iter().all(|c| cols.iter().any(|x| x == c)))
    };

    if table == "session_message" {
        if has_all("session_v2", &["id", "fork_session_id", "time_created"]) {
            joins.push(format!(
                "LEFT JOIN \"session_v2\" AS __oc_s2 ON __oc_s2.\"id\" = {alias}.\"session_id\""
            ));
            preds.push(format!(
                "(__oc_s2.\"fork_session_id\" IS NULL OR {alias}.\"time_created\" >= __oc_s2.\"time_created\")"
            ));
        }
    } else if table == "message" {
        if has_all("session", &["id", "parent_id", "time_created"]) {
            joins.push(format!(
                "LEFT JOIN \"session\" AS __oc_s1 ON __oc_s1.\"id\" = {alias}.\"session_id\""
            ));
            preds.push(format!(
                "(__oc_s1.\"parent_id\" IS NULL OR __oc_s1.\"time_created\" IS NULL OR {alias}.\"time_created\" IS NULL OR {alias}.\"time_created\" >= __oc_s1.\"time_created\")"
            ));
        }
        if has_all("session_v2", &["id", "fork_session_id", "time_created"]) {
            joins.push(format!(
                "LEFT JOIN \"session_v2\" AS __oc_s2 ON __oc_s2.\"id\" = {alias}.\"session_id\""
            ));
            preds.push(format!(
                "(__oc_s2.\"fork_session_id\" IS NULL OR {alias}.\"time_created\" IS NULL OR {alias}.\"time_created\" >= __oc_s2.\"time_created\")"
            ));
        }
    }
    (joins.join(" "), preds)
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\")"))
        .map_err(|e| format!("Failed to inspect OpenCode table {table}: {e}"))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Failed to inspect OpenCode columns {table}: {e}"))?;
    let mut cols = Vec::new();
    for row in rows {
        cols.push(
            row.map_err(|e| format!("Failed to read OpenCode column info {table}: {e}"))?
                .to_ascii_lowercase(),
        );
    }
    Ok(cols)
}

struct RawMessageRow {
    id: Option<String>,
    session_id: Option<String>,
    time_created: Option<i64>,
    kind: Option<String>,
    role: Option<String>,
    msg_type: Option<String>,
    provider: Option<String>,
    model: Option<String>,
    json_time: Option<i64>,
    input: Option<u64>,
    output: Option<u64>,
    reasoning: Option<u64>,
    cache_read: Option<u64>,
    cache_write: Option<u64>,
}

fn sql_value_text(value: SqlValue) -> Option<String> {
    match value {
        SqlValue::Null => None,
        SqlValue::Text(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        SqlValue::Integer(n) => Some(n.to_string()),
        SqlValue::Real(f) if f.is_finite() => Some(f.to_string()),
        _ => None,
    }
}

fn sql_value_u64(value: SqlValue) -> Option<u64> {
    match value {
        SqlValue::Integer(n) if n >= 0 => (n as u64 <= MAX_SANITY_TOKENS).then_some(n as u64),
        SqlValue::Real(f) if f.is_finite() && f >= 0.0 => {
            let n = f.trunc() as u64;
            (n <= MAX_SANITY_TOKENS).then_some(n)
        }
        SqlValue::Text(text) => text
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|&n| n <= MAX_SANITY_TOKENS),
        _ => None,
    }
}

fn normalize_timestamp_ms(raw: i64) -> Option<i64> {
    if raw <= 0 {
        return None;
    }
    // OpenCode stores epoch milliseconds. Accept epoch seconds defensively for
    // old/imported rows without mistaking plausible millisecond dates.
    if raw < 100_000_000_000 {
        raw.checked_mul(1000)
    } else {
        Some(raw)
    }
}

fn parse_timestamp_str(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(n) = trimmed.parse::<i64>() {
        if let Some(ms) = normalize_timestamp_ms(n) {
            return Some(ms);
        }
    }
    if let Ok(n) = trimmed.parse::<f64>() {
        if n.is_finite() && n > 0.0 {
            let ms = if n < 100_000_000_000.0 {
                (n * 1000.0) as i64
            } else {
                n as i64
            };
            if ms > 0 {
                return Some(ms);
            }
        }
    }
    DateTime::parse_from_rfc3339(trimmed)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

fn parse_sqlite_timestamp(value: SqlValue) -> Option<i64> {
    match value {
        SqlValue::Integer(n) => normalize_timestamp_ms(n),
        SqlValue::Real(f) if f.is_finite() && f > 0.0 => {
            normalize_timestamp_ms(if f < 100_000_000_000.0 {
                (f * 1000.0) as i64
            } else {
                f as i64
            })
        }
        SqlValue::Text(text) => parse_timestamp_str(&text),
        _ => None,
    }
}

fn local_midnight_ms(date: NaiveDate) -> Option<i64> {
    date.and_hms_opt(0, 0, 0)
        .and_then(|naive| Local.from_local_datetime(&naive).earliest())
        .map(|dt| dt.with_timezone(&Utc).timestamp_millis())
}

fn json_extract_expr(path: &str) -> String {
    format!("CASE WHEN json_valid(\"m\".\"data\") THEN json_extract(\"m\".\"data\", '{path}') END")
}

fn json_text_expr(path: &str) -> String {
    format!(
        "CASE WHEN json_valid(\"m\".\"data\") AND json_type(\"m\".\"data\", '{path}') = 'text' THEN json_extract(\"m\".\"data\", '{path}') END"
    )
}

fn coalesce_json(paths: &[&str]) -> String {
    let exprs: Vec<String> = paths.iter().map(|path| json_extract_expr(path)).collect();
    format!("COALESCE({})", exprs.join(", "))
}

fn coalesce_json_text(paths: &[&str]) -> String {
    let exprs: Vec<String> = paths.iter().map(|path| json_text_expr(path)).collect();
    format!("COALESCE({})", exprs.join(", "))
}

fn coalesce_json_model(paths: &[&str], text_paths: &[&str]) -> String {
    let mut exprs: Vec<String> = paths.iter().map(|path| json_extract_expr(path)).collect();
    exprs.extend(text_paths.iter().map(|path| json_text_expr(path)));
    format!("COALESCE({})", exprs.join(", "))
}

fn query_table_rows(
    conn: &Connection,
    table: &str,
    query_cutoff_ms: Option<i64>,
) -> Result<Vec<RawMessageRow>, String> {
    let cols = table_columns(conn, table)?;
    if cols.is_empty() || !cols.iter().any(|c| c == "data") {
        return Ok(Vec::new());
    }
    let has = |name: &str| cols.iter().any(|c| c == name);
    let col = |name: &str| {
        if has(name) {
            format!("\"m\".\"{name}\"")
        } else {
            "NULL".to_string()
        }
    };
    let kind_col = if has("type") {
        "\"m\".\"type\""
    } else if has("role") {
        "\"m\".\"role\""
    } else {
        "NULL"
    };
    let role_expr = coalesce_json_text(&["$.role", "$.info.role"]);
    let type_expr = coalesce_json_text(&["$.type", "$.info.type"]);
    let provider_expr = coalesce_json_text(&[
        "$.providerID",
        "$.provider_id",
        "$.provider",
        "$.model.providerID",
        "$.model.provider_id",
        "$.model.provider",
        "$.info.providerID",
        "$.info.provider_id",
        "$.info.provider",
        "$.info.model.providerID",
        "$.info.model.provider_id",
        "$.info.model.provider",
    ]);
    let model_expr = coalesce_json_model(
        &[
            "$.modelID",
            "$.model_id",
            "$.model.id",
            "$.model.modelID",
            "$.model.model_id",
            "$.model.name",
            "$.info.modelID",
            "$.info.model_id",
            "$.info.model.id",
            "$.info.model.modelID",
            "$.info.model.model_id",
        ],
        &["$.model", "$.info.model"],
    );
    let time_expr = coalesce_json(&[
        "$.time.created",
        "$.createdAt",
        "$.timestamp",
        "$.info.time.created",
    ]);
    let input_expr = coalesce_json(&[
        "$.tokens.input",
        "$.tokens.input_tokens",
        "$.tokens.inputTokens",
        "$.info.tokens.input",
        "$.info.tokens.input_tokens",
        "$.info.tokens.inputTokens",
    ]);
    let output_expr = coalesce_json(&[
        "$.tokens.output",
        "$.tokens.output_tokens",
        "$.tokens.outputTokens",
        "$.info.tokens.output",
        "$.info.tokens.output_tokens",
        "$.info.tokens.outputTokens",
    ]);
    let reasoning_expr = coalesce_json(&[
        "$.tokens.reasoning",
        "$.tokens.reasoning_tokens",
        "$.tokens.reasoningTokens",
        "$.info.tokens.reasoning",
        "$.info.tokens.reasoning_tokens",
        "$.info.tokens.reasoningTokens",
    ]);
    let cache_read_expr = coalesce_json(&[
        "$.tokens.cache.read",
        "$.tokens.cacheRead",
        "$.tokens.cache_read",
        "$.tokens.cache_read_input_tokens",
        "$.tokens.cacheReadInputTokens",
        "$.tokens.cache_read_tokens",
        "$.tokens.cacheReadTokens",
        "$.info.tokens.cache.read",
        "$.info.tokens.cacheRead",
        "$.info.tokens.cache_read",
        "$.info.tokens.cache_read_input_tokens",
        "$.info.tokens.cacheReadInputTokens",
    ]);
    let cache_write_expr = coalesce_json(&[
        "$.tokens.cache.write",
        "$.tokens.cacheWrite",
        "$.tokens.cache_write",
        "$.tokens.cache_write_input_tokens",
        "$.tokens.cacheWriteInputTokens",
        "$.tokens.cache_creation_input_tokens",
        "$.tokens.cacheCreationInputTokens",
        "$.tokens.cache_write_tokens",
        "$.tokens.cacheWriteTokens",
        "$.info.tokens.cache.write",
        "$.info.tokens.cacheWrite",
        "$.info.tokens.cache_write",
        "$.info.tokens.cache_write_input_tokens",
        "$.info.tokens.cacheWriteInputTokens",
    ]);

    let select_exprs = [
        col("id"),
        col("session_id"),
        col("time_created"),
        kind_col.to_string(),
        role_expr,
        type_expr,
        provider_expr,
        model_expr,
        time_expr,
        input_expr,
        output_expr,
        reasoning_expr,
        cache_read_expr,
        cache_write_expr,
    ];
    let (join_sql, mut conditions) = if has("session_id") {
        fork_filter_join_and_where(conn, table, "\"m\"")
    } else {
        (String::new(), Vec::new())
    };
    let mut sql = format!("SELECT {} FROM \"{}\" AS \"m\"", select_exprs.join(", "), table);
    if !join_sql.is_empty() {
        sql.push(' ');
        sql.push_str(&join_sql);
    }
    let mut params: Vec<i64> = Vec::new();
    if table == "session_message" && has("type") {
        conditions.push("LOWER(TRIM(\"m\".\"type\")) = 'assistant'".to_string());
    }
    if has("time_created") {
        if let Some(cutoff_ms) = query_cutoff_ms {
            conditions.push(format!(
                "(\"m\".\"time_created\" IS NULL OR \"m\".\"time_created\" >= ?1 OR (\"m\".\"time_created\" > 0 AND \"m\".\"time_created\" < {EPOCH_SECONDS_UPPER_BOUND} AND \"m\".\"time_created\" >= ?2))"
            ));
            params.push(cutoff_ms);
            params.push(cutoff_ms.div_euclid(1000));
        }
    }
    conditions.push("json_valid(\"m\".\"data\")".to_string());
    sql.push_str(" WHERE ");
    sql.push_str(&conditions.join(" AND "));

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Failed to query OpenCode table {table}: {e}"))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params), |row| {
            Ok(RawMessageRow {
                id: sql_value_text(row.get::<_, SqlValue>(0)?),
                session_id: sql_value_text(row.get::<_, SqlValue>(1)?),
                time_created: parse_sqlite_timestamp(row.get::<_, SqlValue>(2)?),
                kind: sql_value_text(row.get::<_, SqlValue>(3)?),
                role: sql_value_text(row.get::<_, SqlValue>(4)?),
                msg_type: sql_value_text(row.get::<_, SqlValue>(5)?),
                provider: sql_value_text(row.get::<_, SqlValue>(6)?),
                model: sql_value_text(row.get::<_, SqlValue>(7)?),
                json_time: parse_sqlite_timestamp(row.get::<_, SqlValue>(8)?),
                input: sql_value_u64(row.get::<_, SqlValue>(9)?),
                output: sql_value_u64(row.get::<_, SqlValue>(10)?),
                reasoning: sql_value_u64(row.get::<_, SqlValue>(11)?),
                cache_read: sql_value_u64(row.get::<_, SqlValue>(12)?),
                cache_write: sql_value_u64(row.get::<_, SqlValue>(13)?),
            })
        })
        .map_err(|e| format!("Failed to query OpenCode table {table}: {e}"))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| format!("Failed to read OpenCode table {table}: {e}"))?);
    }
    Ok(out)
}

fn clean_model_part(raw: Option<&str>) -> String {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    trimmed
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

pub(crate) fn normalized_model(provider: Option<&str>, model: Option<&str>) -> String {
    let provider = clean_model_part(provider);
    let model = clean_model_part(model);
    let base = if model.is_empty() {
        DEFAULT_MODEL.to_string()
    } else if provider.is_empty()
        || model.eq_ignore_ascii_case(&provider)
        || model
            .to_ascii_lowercase()
            .starts_with(&format!("{}/", provider.to_ascii_lowercase()))
    {
        model
    } else {
        format!("{provider}/{model}")
    };
    base.chars()
        .take(MAX_MODEL_LEN)
        .collect::<String>()
        .trim()
        .to_string()
}

fn is_assistant_message(row: &RawMessageRow) -> bool {
    let kind = row
        .kind
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref kind) = kind {
        if kind != "assistant" {
            return false;
        }
    }
    let role = row
        .role
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref role) = role {
        if role != "assistant" {
            return false;
        }
    }
    let msg_type = row
        .msg_type
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    if let Some(ref kind) = msg_type {
        if matches!(
            kind.as_str(),
            "user"
                | "system"
                | "tool"
                | "synthetic"
                | "shell"
                | "compaction"
                | "idle"
                | "agent-switched"
                | "model-switched"
                | "location-switched"
                | "skill"
        ) {
            return false;
        }
    }
    kind.as_deref() == Some("assistant")
        || role.as_deref() == Some("assistant")
        || msg_type.as_deref() == Some("assistant")
}

fn parse_row(row: RawMessageRow, cutoff_date: NaiveDate) -> Option<OpenCodeUsageRecord> {
    if !is_assistant_message(&row) {
        return None;
    }
    let input_raw = row.input.unwrap_or(0);
    let cache_write = row.cache_write.unwrap_or(0);
    let cache_read = row.cache_read.unwrap_or(0);
    let output_tokens = row.output.unwrap_or(0);
    let reasoning_tokens = row.reasoning.unwrap_or(0);
    let input_tokens = input_raw.saturating_add(cache_write);
    let cached_input_tokens = cache_read;
    let total_tokens = input_tokens
        .saturating_add(cached_input_tokens)
        .saturating_add(output_tokens)
        .saturating_add(reasoning_tokens);
    if total_tokens == 0 {
        return None;
    }

    let ts_ms = row.json_time.or(row.time_created)?;
    let local_date = DateTime::from_timestamp_millis(ts_ms)?
        .with_timezone(&Local)
        .date_naive();
    if local_date < cutoff_date {
        return None;
    }

    let model = normalized_model(row.provider.as_deref(), row.model.as_deref());
    let msg_id = row
        .id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());
    let session_id = row
        .session_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .unwrap_or_default();

    Some(OpenCodeUsageRecord {
        session_id,
        msg_id,
        ts_ms,
        local_date,
        model,
        input_tokens,
        cached_input_tokens,
        output_tokens,
        reasoning_tokens,
        total_tokens,
        cache_writes: row.cache_write,
        turns: 1,
    })
}

fn record_wins(candidate: &OpenCodeUsageRecord, existing: &OpenCodeUsageRecord) -> bool {
    let new_out = candidate
        .output_tokens
        .saturating_add(candidate.reasoning_tokens);
    let old_out = existing
        .output_tokens
        .saturating_add(existing.reasoning_tokens);
    new_out > old_out
        || (new_out == old_out && candidate.total_tokens > existing.total_tokens)
        || (new_out == old_out
            && candidate.total_tokens == existing.total_tokens
            && candidate.ts_ms > existing.ts_ms)
}

fn parse_conn_rows(
    conn: &Connection,
    cutoff_date: NaiveDate,
) -> Result<Vec<OpenCodeUsageRecord>, String> {
    let query_cutoff_ms = if cutoff_date == NaiveDate::MIN {
        None
    } else {
        local_midnight_ms(cutoff_date).map(|ms| ms.saturating_sub(3 * 86_400_000))
    };
    let mut by_id: HashMap<String, OpenCodeUsageRecord> = HashMap::new();
    let mut unkeyed: Vec<OpenCodeUsageRecord> = Vec::new();
    for table in ["message", "session_message"] {
        for row in query_table_rows(conn, table, query_cutoff_ms)? {
            let Some(record) = parse_row(row, cutoff_date) else {
                continue;
            };
            if let Some(ref id) = record.msg_id {
                let keep_existing = by_id
                    .get(id)
                    .is_some_and(|existing| !record_wins(&record, existing));
                if !keep_existing {
                    by_id.insert(id.clone(), record);
                }
            } else {
                unkeyed.push(record);
            }
        }
    }
    let mut out: Vec<OpenCodeUsageRecord> = by_id.into_values().collect();
    out.extend(unkeyed);
    out.sort_by(|a, b| {
        a.ts_ms
            .cmp(&b.ts_ms)
            .then_with(|| a.session_id.cmp(&b.session_id))
            .then_with(|| a.msg_id.cmp(&b.msg_id))
            .then_with(|| a.model.cmp(&b.model))
    });
    Ok(out)
}

/// Pure read-only scan of OpenCode's shared CLI/Desktop SQLite database for
/// assistant usage rows on/after `cutoff_date`.
pub(crate) fn parse_usage_rows(
    db_path: &Path,
    cutoff_date: NaiveDate,
) -> Result<Vec<OpenCodeUsageRecord>, String> {
    with_opencode_readonly_retry(db_path, |conn| parse_conn_rows(conn, cutoff_date))
}

pub fn scan_local_usage(
    cutoff_date: NaiveDate,
    _cutoff_sys: SystemTime,
) -> (u64, Vec<OpenCodeUsageRecord>) {
    let Some(path) = default_db_path().filter(|path| path.is_file()) else {
        return (0, Vec::new());
    };
    let Ok(rows) = parse_usage_rows(&path, cutoff_date) else {
        return (0, Vec::new());
    };
    let mut sessions = std::collections::HashSet::new();
    for row in &rows {
        if !row.session_id.is_empty() {
            sessions.insert(row.session_id.clone());
        }
    }
    (sessions.len() as u64, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, Utc};
    use rusqlite::Connection;
    use serde_json::{json, Value};
    use std::fs;
    use std::path::Path;

    fn make_db(path: &Path) -> Connection {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, time_created INTEGER, time_updated INTEGER);
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn respects_xdg_data_home_and_default_path() {
        let tmp = tempfile::tempdir().unwrap();
        let xdg = tmp.path().join("xdg");
        assert_eq!(
            db_path_under_data_home(&xdg),
            xdg.join("opencode").join("opencode.db")
        );
        assert_eq!(
            db_path_under_home(tmp.path()),
            tmp.path().join(".local/share/opencode/opencode.db")
        );
    }

    #[test]
    fn parses_assistant_rows_without_double_counting_and_dedups_ids() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = make_db(&db);
        let today = Local::now().date_naive();
        let ts = Utc::now().timestamp_millis();
        fn insert(conn: &Connection, id: &str, session: &str, data: Value, created: i64) {
            conn.execute(
                "INSERT INTO message(id, session_id, time_created, time_updated, data) VALUES (?1,?2,?3,?3,?4)",
                rusqlite::params![id, session, created, data.to_string()],
            )
            .unwrap();
        }
        insert(
            &conn,
            "msg_1",
            "ses_1",
            json!({
                "role":"assistant","modelID":"deepseek-v4.1-flash","providerID":"opencode-go",
                "time":{"created":ts},
                "tokens":{"input":100,"output":20,"reasoning":5,"cache":{"read":50,"write":10}}
            }),
            ts,
        );
        // Same message id projected in the secondary table with better usage wins
        // and is not counted twice.
        conn.execute_batch(
            "CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_message VALUES ('msg_1','ses_1','assistant',1,?1,?1,?2)",
            rusqlite::params![
                ts + 1,
                json!({
                    "type":"assistant","modelID":"deepseek-v4.1-flash","providerID":"opencode-go",
                    "time":{"created":ts},
                    "tokens":{"input":100,"output":30,"reasoning":5,"cache":{"read":50,"write":10}}
                })
                .to_string()
            ],
        )
        .unwrap();
        insert(
            &conn,
            "msg_2",
            "ses_1",
            json!({
                "role":"assistant","modelID":"deepseek-v4.1-flash-fast","providerID":"opencode-go",
                "time":{"created":ts},
                "tokens":{"input":10,"output":4,"reasoning":1,"cache":{"read":0,"write":0}}
            }),
            ts,
        );
        insert(
            &conn,
            "msg_3",
            "ses_2",
            json!({
                "role":"assistant","modelID":"deepseek-v4.1-flash","providerID":"deepseek",
                "time":{"created":ts},
                "tokens":{"input":7,"output":3,"reasoning":0,"cache":{"read":5,"write":0}}
            }),
            ts,
        );
        insert(
            &conn,
            "msg_user",
            "ses_2",
            json!({"role":"user","time":{"created":ts},"tokens":{"input":999,"output":999}}),
            ts,
        );
        insert(
            &conn,
            "msg_zero",
            "ses_2",
            json!({"role":"assistant","time":{"created":ts},"tokens":{"input":0,"output":0}}),
            ts,
        );
        drop(conn);

        let rows = parse_usage_rows(&db, today).unwrap();
        assert_eq!(rows.len(), 3);
        let go = rows
            .iter()
            .find(|r| r.msg_id.as_deref() == Some("msg_1"))
            .unwrap();
        assert_eq!(go.model, "opencode-go/deepseek-v4.1-flash");
        assert_eq!(go.input_tokens, 110); // 100 uncached + 10 cache write
        assert_eq!(go.cached_input_tokens, 50);
        assert_eq!(go.output_tokens, 30);
        assert_eq!(go.reasoning_tokens, 5);
        assert_eq!(go.total_tokens, 195);
        assert_eq!(go.turns, 1);

        let fast = rows
            .iter()
            .find(|r| r.msg_id.as_deref() == Some("msg_2"))
            .unwrap();
        assert_eq!(fast.model, "opencode-go/deepseek-v4.1-flash-fast");
        let official = rows
            .iter()
            .find(|r| r.msg_id.as_deref() == Some("msg_3"))
            .unwrap();
        assert_eq!(official.model, "deepseek/deepseek-v4.1-flash");
        let mut sessions: Vec<_> = rows.iter().map(|r| r.session_id.as_str()).collect();
        sessions.sort();
        sessions.dedup();
        assert_eq!(sessions, vec!["ses_1", "ses_2"]);
    }

    #[test]
    fn malformed_rows_missing_fields_and_unknown_schema_are_safe() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = make_db(&db);
        let today = Local::now().date_naive();
        let ts = Utc::now().timestamp_millis();
        conn.execute(
            "INSERT INTO message(id, session_id, time_created, time_updated, data) VALUES ('bad','s',?1,?1,'{not json')",
            rusqlite::params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO message(id, session_id, time_created, time_updated, data) VALUES ('bad2','s',?1,?1,?2)",
            rusqlite::params![
                ts,
                json!({"role":"assistant","time":{"created":ts},"tokens":{"input":"oops"}}).to_string()
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO message(id, session_id, time_created, time_updated, data) VALUES ('missing','s',?1,?1,?2)",
            rusqlite::params![
                ts,
                json!({"role":"assistant","modelID":"deepseek-v4.1-flash","time":{"created":ts},"tokens":{}}).to_string()
            ],
        )
        .unwrap();
        drop(conn);
        let rows = parse_usage_rows(&db, today).unwrap();
        assert!(rows.is_empty());

        // A database without message/session_message tables must not fail.
        let other = tmp.path().join("other.db");
        Connection::open(&other)
            .unwrap()
            .execute_batch("CREATE TABLE part (id TEXT PRIMARY KEY, data TEXT);")
            .unwrap();
        assert!(parse_usage_rows(&other, today).unwrap().is_empty());
    }

    #[test]
    fn reads_live_wal_without_rewriting_source_or_creating_sidecars() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        let today = Local::now().date_naive();
        let ts = Utc::now().timestamp_millis();
        let data = json!({
            "role":"assistant","modelID":"deepseek-v4.1-flash","providerID":"opencode-go",
            "time":{"created":ts},
            "tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":2,"write":1}}
        });
        conn.execute(
            "INSERT INTO message(id, session_id, time_created, time_updated, data) VALUES ('m1','s1',?1,?1,?2)",
            rusqlite::params![ts, data.to_string()],
        )
        .unwrap();
        let wal = tmp.path().join("opencode.db-wal");
        assert!(tmp.path().join("opencode.db-shm").is_file());
        let wal_before = fs::read(&wal).unwrap();
        let db_before = fs::read(&db).unwrap();

        let rows = parse_usage_rows(&db, today).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].input_tokens, 11);
        assert_eq!(rows[0].cached_input_tokens, 2);
        assert_eq!(rows[0].total_tokens, 18);
        assert_eq!(fs::read(&wal).unwrap(), wal_before);
        assert_eq!(fs::read(&db).unwrap(), db_before);

        drop(conn);
        let wal_after_conn = wal.exists();
        let shm_after_conn = tmp.path().join("opencode.db-shm").exists();
        let rows = parse_usage_rows(&db, today).unwrap();
        assert_eq!(rows.len(), 1);
        if !wal_after_conn {
            assert!(!wal.exists());
        }
        if !shm_after_conn {
            assert!(!tmp.path().join("opencode.db-shm").exists());
        }
    }

    #[test]
    fn skips_leftover_wal_without_shm_and_never_copies_or_mutates_source() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = make_db(&db);
        let today = Local::now().date_naive();
        let ts = Utc::now().timestamp_millis();
        conn.execute(
            "INSERT INTO message(id, session_id, time_created, time_updated, data) VALUES ('m1','s1',?1,?1,?2)",
            rusqlite::params![
                ts,
                json!({
                    "role":"assistant","modelID":"deepseek-v4.1-flash","providerID":"opencode-go",
                    "time":{"created":ts},
                    "tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":2,"write":1}}
                })
                .to_string()
            ],
        )
        .unwrap();
        drop(conn);
        let db_before = fs::read(&db).unwrap();
        let wal = tmp.path().join("opencode.db-wal");
        let shm = tmp.path().join("opencode.db-shm");
        fs::write(&wal, b"stale-wal-without-shm").unwrap();
        let wal_before = fs::read(&wal).unwrap();

        let err = parse_usage_rows(&db, today).unwrap_err();
        assert!(err.contains("WAL found without -shm"));
        assert_eq!(fs::read(&db).unwrap(), db_before);
        assert_eq!(fs::read(&wal).unwrap(), wal_before);
        assert!(!shm.exists(), "must not create -shm or copy the database");
    }

    #[test]
    fn reads_secondary_session_message_schema_and_ignores_non_assistant_types() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        let today = Local::now().date_naive();
        let ts = Utc::now().timestamp_millis();
        conn.execute(
            "INSERT INTO session_message VALUES ('m1','s1','assistant',1,?1,?1,?2)",
            rusqlite::params![
                ts,
                json!({
                    "type":"assistant","model":{"id":"glm-5.3-flash","providerID":"opencode-go"},
                    "time":{"created":ts},
                    "tokens":{"input":20,"output":4,"reasoning":1,"cache":{"read":6,"write":2}}
                })
                .to_string()
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_message VALUES ('m2','s1','user',2,?1,?1,?2)",
            rusqlite::params![
                ts,
                json!({"type":"user","tokens":{"input":999,"output":0}}).to_string()
            ],
        )
        .unwrap();
        drop(conn);
        let rows = parse_usage_rows(&db, today).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "opencode-go/glm-5.3-flash");
        assert_eq!(rows[0].input_tokens, 22);
        assert_eq!(rows[0].cached_input_tokens, 6);
        assert_eq!(rows[0].total_tokens, 33);
    }

    fn go_limits_payload(now_ms: i64, rolling_used: f64, weekly_used: f64) -> Value {
        json!({
            "location": {"directory": "/tmp/redacted"},
            "data": {
                "workspace": {
                    "id": "wrk_redacted",
                    "name": "Redacted Workspace",
                    "usageURL": "https://example.invalid/usage"
                },
                "go": {
                    "rolling": {
                        "percent": rolling_used,
                        "limited": false,
                        "resetsAt": now_ms + (2 * 3600 + 15 * 60) * 1000
                    },
                    "weekly": {
                        "percent": weekly_used,
                        "limited": true,
                        "resetsAt": now_ms + (3 * 86_400 + 4 * 3600) * 1000
                    },
                    "monthly": {
                        "percent": 0.0,
                        "limited": false,
                        "resetsAt": now_ms + 20 * 86_400 * 1000
                    }
                },
                "budgets": [
                    {"id": "budget_redacted", "limit": 100, "spent": 10}
                ]
            }
        })
    }

    #[test]
    fn parses_official_go_meters_as_remaining_percent_and_reset_time() {
        let now_ms = DateTime::parse_from_rfc3339("2026-12-18T12:00:00Z")
            .unwrap()
            .timestamp_millis();
        let raw = go_limits_payload(now_ms, 27.5, 99.9).to_string();
        let group = parse_usage_limits_group(&raw, now_ms).unwrap();
        assert_eq!(group.name, "OpenCode Go");
        assert!(group.models.is_empty());

        let five_hour = group.five_hour.as_ref().expect("5h window");
        assert_eq!(five_hour.used_percent, 27.5);
        assert_eq!(five_hour.remaining_percent, 72.5);
        assert_eq!(five_hour.resets_in.as_deref(), Some("2h 15m"));
        assert_eq!(five_hour.status_text, "Resets in 2h 15m");

        let weekly = group.weekly.as_ref().expect("weekly window");
        assert_eq!(weekly.used_percent, 99.9);
        assert_eq!(weekly.remaining_percent, 0.1);
        assert_eq!(weekly.resets_in.as_deref(), Some("3d 4h"));
        assert_eq!(weekly.status_text, "Resets in 3d 4h");

        let snap = build_opencode_go_snapshot(group, "/opt/opencode".to_string());
        assert_eq!(snap.provider, "opencode");
        assert_eq!(snap.source, OFFICIAL_SOURCE);
        assert_eq!(snap.plan.as_deref(), Some("OpenCode Go"));
        assert!(snap.account.is_none());
        assert!(snap.balance.is_none());
        assert!(snap.cli_version.is_none());
        assert_eq!(snap.groups.len(), 1);
        assert!(snap.groups[0].models.is_empty());
        assert!(snap.groups[0].weekly.is_some());
        assert!(snap.groups[0].five_hour.is_some());
    }

    #[test]
    fn preserves_real_exhausted_zero_and_full_remaining_percentages() {
        let now_ms = 1_800_000_000_000i64;
        let exhausted =
            parse_usage_limits_group(&go_limits_payload(now_ms, 100.0, 100.0).to_string(), now_ms)
                .unwrap();
        assert_eq!(exhausted.five_hour.as_ref().unwrap().remaining_percent, 0.0);
        assert_eq!(exhausted.weekly.as_ref().unwrap().remaining_percent, 0.0);
        assert_eq!(
            exhausted.weekly.as_ref().unwrap().resets_in.as_deref(),
            Some("3d 4h")
        );

        let untouched =
            parse_usage_limits_group(&go_limits_payload(now_ms, 0.0, 0.0).to_string(), now_ms)
                .unwrap();
        assert_eq!(
            untouched.five_hour.as_ref().unwrap().remaining_percent,
            100.0
        );
        assert_eq!(untouched.weekly.as_ref().unwrap().remaining_percent, 100.0);
    }

    #[test]
    fn formats_reset_durations_from_epoch_millis() {
        let now = 1_800_000_000_000i64;
        assert_eq!(format_resets_in_ms(now + 30_000, now), "< 1m");
        assert_eq!(format_resets_in_ms(now - 1_000, now), "< 1m");
        assert_eq!(format_resets_in_ms(now + 12 * 60_000, now), "12m");
        assert_eq!(format_resets_in_ms(now + 2 * 3_600_000, now), "2h");
        assert_eq!(
            format_resets_in_ms(now + (2 * 3_600 + 15 * 60) * 1000, now),
            "2h 15m"
        );
        assert_eq!(format_resets_in_ms(now + 3 * 86_400_000, now), "3d");
        assert_eq!(
            format_resets_in_ms(now + (3 * 86_400 + 4 * 3600) * 1000, now),
            "3d 4h"
        );
    }

    #[test]
    fn rejects_null_workspace_missing_fields_and_malformed_meters() {
        let now_ms = 1_800_000_000_000i64;
        let resets = now_ms + 3_600_000;
        let base = || {
            json!({
                "location": {"directory": "/tmp/redacted"},
                "data": {
                    "workspace": {"id": "wrk_redacted", "name": "Redacted"},
                    "go": {
                        "rolling": {"percent": 10.0, "limited": false, "resetsAt": resets},
                        "weekly": {"percent": 20.0, "limited": false, "resetsAt": resets}
                    },
                    "budgets": []
                }
            })
        };
        let mut cases: Vec<(&str, Value)> = Vec::new();

        let mut v = base();
        v.as_object_mut().unwrap().remove("data");
        cases.push(("missing data wrapper field", v));
        let mut v = base();
        v["data"] = json!("unexpected");
        cases.push(("non-object data wrapper field", v));
        let mut v = base();
        v["data"]["go"] = json!([]);
        cases.push(("non-object go field", v));
        let mut v = base();
        v["data"]["go"].as_object_mut().unwrap().remove("rolling");
        cases.push(("missing rolling meter", v));
        let mut v = base();
        v["data"]["go"].as_object_mut().unwrap().remove("weekly");
        cases.push(("missing weekly meter", v));
        let mut v = base();
        v["data"]["go"]["rolling"]
            .as_object_mut()
            .unwrap()
            .remove("percent");
        cases.push(("missing percent", v));
        let mut v = base();
        v["data"]["go"]["rolling"]["percent"] = Value::Null;
        cases.push(("null percent", v));
        let mut v = base();
        v["data"]["go"]["rolling"]["percent"] = json!(-0.1);
        cases.push(("negative percent", v));
        let mut v = base();
        v["data"]["go"]["rolling"]["percent"] = json!(100.1);
        cases.push(("percent above 100", v));
        let mut v = base();
        v["data"]["go"]["rolling"]["percent"] = json!("50");
        cases.push(("string percent", v));
        let mut v = base();
        v["data"]["go"]["weekly"]
            .as_object_mut()
            .unwrap()
            .remove("resetsAt");
        cases.push(("missing resetsAt", v));
        let mut v = base();
        v["data"]["go"]["weekly"]["resetsAt"] = Value::Null;
        cases.push(("null resetsAt", v));
        let mut v = base();
        v["data"]["go"]["weekly"]["resetsAt"] = json!(0);
        cases.push(("zero resetsAt", v));
        let mut v = base();
        v["data"]["go"]["weekly"]["resetsAt"] = json!("not-a-timestamp");
        cases.push(("invalid resetsAt string", v));
        let mut v = base();
        v["data"]["go"]["rolling"] = json!([]);
        cases.push(("non-object meter", v));

        for (name, payload) in cases {
            let err = parse_usage_limits_group(&payload.to_string(), now_ms).expect_err(name);
            assert!(err.contains("unavailable"), "{name}: {err}");
            assert!(!err.contains("0%"), "{name}: must not invent 0% ({err})");
        }

        for (name, raw) in [
            ("empty stdout", ""),
            ("invalid json", "not-json"),
            ("json array", "[]"),
            ("missing required field error", "{}"),
        ] {
            let err = parse_usage_limits_group(raw, now_ms).expect_err(name);
            assert!(err.contains("unavailable"), "{name}: {err}");
            assert!(!err.contains("0%"), "{name}: must not invent 0% ({err})");
        }
    }

    #[cfg(unix)]
    fn write_test_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        fs::write(&path, body).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn official_cli_failures_and_timeouts_degrade_without_fake_zero() {
        let tmp = tempfile::tempdir().unwrap();

        let null_data = write_test_script(
            tmp.path(),
            "null-data.sh",
            "#!/bin/sh\nprintf '%s' '{\"location\":{\"directory\":\"/tmp\"},\"data\":null}'\n",
        );
        let snap = fetch_opencode_quota_from_binary(&null_data, Duration::from_secs(5)).unwrap();
        assert_eq!(snap.source, LOCAL_SOURCE);
        assert_eq!(snap.plan.as_deref(), Some(LOCAL_TOKENS_PLAN));
        assert!(snap.groups.is_empty());

        let no_go = write_test_script(
            tmp.path(),
            "no-go.sh",
            "#!/bin/sh\nprintf '%s' '{\"location\":{\"directory\":\"/tmp\"},\"data\":{\"workspace\":{\"id\":\"wrk_1\",\"usageURL\":\"https://example.invalid\"},\"budgets\":[]}}'\n",
        );
        let snap = fetch_opencode_quota_from_binary(&no_go, Duration::from_secs(5)).unwrap();
        assert_eq!(snap.source, LOCAL_SOURCE);
        assert!(snap.groups.is_empty());

        let v1_help = write_test_script(
            tmp.path(),
            "v1-help.sh",
            "#!/bin/sh\nprintf 'opencode completion\\n  --mdns  enable mDNS service discovery\\n' >&2\nexit 1\n",
        );
        let err = fetch_opencode_quota_from_binary(&v1_help, Duration::from_secs(5)).unwrap_err();
        assert!(err.contains("does not support"), "got: {err}");
        assert!(!err.to_ascii_lowercase().contains("could not reach"), "got: {err}");
        assert!(!err.to_ascii_lowercase().contains("sign in"), "got: {err}");

        let check_standalone = write_test_script(
            tmp.path(),
            "check-standalone.sh",
            "#!/bin/sh\nif [ \"$1\" = \"api\" ] && [ \"$2\" = \"--standalone\" ] && [ \"$3\" = \"get\" ]; then\n  printf '%s' '{\"location\":{\"directory\":\"/tmp\"},\"data\":null}'\nelse\n  exit 42\nfi\n",
        );
        let snap =
            fetch_opencode_quota_from_binary(&check_standalone, Duration::from_secs(5)).unwrap();
        assert_eq!(snap.source, LOCAL_SOURCE);

        let bad_json =
            write_test_script(tmp.path(), "bad-json.sh", "#!/bin/sh\nprintf 'not-json'\n");
        let err = fetch_opencode_quota_from_binary(&bad_json, Duration::from_secs(5)).unwrap_err();
        assert!(err.contains("invalid JSON"), "got: {err}");

        let network_fail = write_test_script(
            tmp.path(),
            "network-fail.sh",
            "#!/bin/sh\nprintf 'fetch failed: connect ECONNREFUSED\n' >&2\nexit 1\n",
        );
        let err =
            fetch_opencode_quota_from_binary(&network_fail, Duration::from_secs(5)).unwrap_err();
        assert!(err.contains("could not reach"), "got: {err}");

        let exit_fail = write_test_script(tmp.path(), "exit-fail.sh", "#!/bin/sh\nexit 7\n");
        let err = fetch_opencode_quota_from_binary(&exit_fail, Duration::from_secs(5)).unwrap_err();
        assert!(err.contains("status 7"), "got: {err}");
        assert!(!err.contains("0%"));

        let slow = write_test_script(tmp.path(), "slow.sh", "#!/bin/sh\nsleep 5\n");
        let started = std::time::Instant::now();
        let err = fetch_opencode_quota_from_binary(&slow, Duration::from_millis(150)).unwrap_err();
        assert!(err.to_ascii_lowercase().contains("timed out"), "got: {err}");
        assert!(started.elapsed() < Duration::from_secs(2));

        let missing = tmp.path().join("does-not-exist");
        let err = fetch_opencode_quota_from_binary(&missing, Duration::from_secs(1)).unwrap_err();
        assert!(!err.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn official_cli_success_builds_quota_snapshot() {
        let now_ms = Utc::now().timestamp_millis();
        let payload = go_limits_payload(now_ms, 25.0, 40.0).to_string();
        let escaped = payload.replace('\'', "'\\''");
        let script = format!("#!/bin/sh\nprintf '%s' '{}'\n", escaped);
        let tmp = tempfile::tempdir().unwrap();
        let bin = write_test_script(tmp.path(), "ok-quota.sh", &script);
        let snap = fetch_opencode_quota_from_binary(&bin, Duration::from_secs(5)).unwrap();
        assert_eq!(snap.provider, "opencode");
        assert_eq!(snap.source, OFFICIAL_SOURCE);
        assert_eq!(snap.plan.as_deref(), Some("OpenCode Go"));
        assert_eq!(snap.groups.len(), 1);
        let group = &snap.groups[0];
        assert_eq!(group.name, "OpenCode Go");
        assert_eq!(group.five_hour.as_ref().unwrap().remaining_percent, 75.0);
        assert_eq!(group.weekly.as_ref().unwrap().remaining_percent, 60.0);
        assert!(group.five_hour.as_ref().unwrap().resets_in.is_some());
        assert!(group.weekly.as_ref().unwrap().resets_in.is_some());
        assert!(snap.account.is_none());
        assert!(snap.balance.is_none());
    }

    #[test]
    fn no_wal_with_stale_shm_uses_immutable_without_creating_wal() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        let today = Local::now().date_naive();
        let ts = Utc::now().timestamp_millis();
        conn.execute(
            "INSERT INTO message VALUES ('m1','s1',?1,?1,?2)",
            rusqlite::params![
                ts,
                json!({
                    "role":"assistant","modelID":"deepseek-v4.1-flash","providerID":"opencode-go",
                    "time":{"created":ts},
                    "tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":2}}
                })
                .to_string()
            ],
        )
        .unwrap();
        drop(conn);
        let wal = tmp.path().join("opencode.db-wal");
        let shm = tmp.path().join("opencode.db-shm");
        let _ = fs::remove_file(&wal);
        fs::write(&shm, vec![0u8; 32768]).unwrap();
        let shm_before = fs::read(&shm).unwrap();

        let rows = parse_usage_rows(&db, today).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].cache_writes, None, "missing cache.write must stay None");
        assert!(!wal.exists(), "must not create -wal sidecar");
        assert_eq!(fs::read(&shm).unwrap(), shm_before, "must not mutate -shm");
    }

    #[test]
    fn filters_forked_sessions_object_provider_and_epoch_seconds() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("opencode.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, fork_session_id TEXT, time_created INTEGER NOT NULL);
             CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, type TEXT NOT NULL, seq INTEGER NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);",
        )
        .unwrap();
        let today = Local::now().date_naive();
        let now_ms = Utc::now().timestamp_millis();
        let now_s = now_ms / 1000;
        let fork_created = now_ms - 10_000;
        conn.execute("INSERT INTO session_v2 VALUES ('orig', NULL, ?1)", rusqlite::params![now_ms - 60_000]).unwrap();
        conn.execute("INSERT INTO session_v2 VALUES ('forked', 'orig', ?1)", rusqlite::params![fork_created]).unwrap();
        // Original message
        conn.execute(
            "INSERT INTO session_message VALUES ('m_orig','orig','assistant',1,?1,?1,?2)",
            rusqlite::params![
                now_ms - 30_000,
                json!({
                    "provider":{"nested":true},
                    "model":{"providerID":"opencode-go","id":"glm-5.3-flash"},
                    "time":{"created":now_ms - 30_000},
                    "tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":0}}
                })
                .to_string()
            ],
        )
        .unwrap();
        // Inherited copy in forked session (older time_created than fork_created) -> excluded
        conn.execute(
            "INSERT INTO session_message VALUES ('m_fork_copy','forked','assistant',1,?1,?1,?2)",
            rusqlite::params![
                now_ms - 30_000,
                json!({
                    "model":{"providerID":"opencode-go","id":"glm-5.3-flash"},
                    "time":{"created":now_ms - 30_000},
                    "tokens":{"input":99,"output":99,"reasoning":0,"cache":{"read":0}}
                })
                .to_string()
            ],
        )
        .unwrap();
        // New message after fork -> included
        conn.execute(
            "INSERT INTO session_message VALUES ('m_fork_new','forked','assistant',2,?1,?1,?2)",
            rusqlite::params![
                fork_created + 1_000,
                json!({
                    "model":{"providerID":"opencode","id":"opencode"},
                    "time":{"created":fork_created + 1_000},
                    "tokens":{"input":20,"output":3,"reasoning":0,"cache":{"read":0,"write":2}}
                })
                .to_string()
            ],
        )
        .unwrap();
        // Epoch seconds row -> included without SQL cutoff dropping it
        conn.execute(
            "INSERT INTO session_message VALUES ('m_sec','orig','assistant',2,?1,?1,?2)",
            rusqlite::params![
                now_s,
                json!({
                    "model":{"providerID":"opencode-go","id":"deepseek-v4.1-flash"},
                    "tokens":{"input":7,"output":3,"reasoning":0,"cache":{"read":1,"write":0}}
                })
                .to_string()
            ],
        )
        .unwrap();
        drop(conn);

        let rows = parse_usage_rows(&db, today).unwrap();
        assert_eq!(rows.len(), 3);
        let orig = rows.iter().find(|r| r.msg_id.as_deref() == Some("m_orig")).unwrap();
        assert_eq!(orig.model, "opencode-go/glm-5.3-flash");
        assert_eq!(orig.cache_writes, None);
        let fork_new = rows.iter().find(|r| r.msg_id.as_deref() == Some("m_fork_new")).unwrap();
        assert_eq!(fork_new.model, "opencode");
        assert_eq!(fork_new.cache_writes, Some(2));
        assert!(rows.iter().all(|r| r.msg_id.as_deref() != Some("m_fork_copy")));
        assert!(rows.iter().any(|r| r.msg_id.as_deref() == Some("m_sec")));
    }

    #[test]
    fn no_go_and_null_data_return_local_outcome_and_not_found_has_no_sign_in() {
        let now_ms = 1_800_000_000_000i64;
        assert!(matches!(
            parse_usage_limits_outcome(r#"{"data":null}"#, now_ms).unwrap(),
            UsageLimitsOutcome::NoGoQuota
        ));
        assert!(matches!(
            parse_usage_limits_outcome(r#"{"data":{"workspace":{"id":"w"},"budgets":[]}}"#, now_ms)
                .unwrap(),
            UsageLimitsOutcome::NoGoQuota
        ));
        assert!(matches!(
            parse_usage_limits_outcome(
                r#"{"data":{"workspace":{"id":"w"},"go":null,"budgets":[]}}"#,
                now_ms
            )
            .unwrap(),
            UsageLimitsOutcome::NoGoQuota
        ));
        assert!(!CLI_NOT_FOUND_ERR.to_ascii_lowercase().contains("sign in"));
        assert!(!looks_like_network_failure("--mdns enable mdns service discovery"));
        assert!(looks_like_network_failure("getaddrinfo enotfound opencode.ai"));
    }
}
