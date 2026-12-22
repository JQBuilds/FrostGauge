//! Official Alibaba Qoder & Qoder CN CLI (`qodercli` / `qoderclicn` / `qodercn` / `qoder`)
//! detector, `status -o json` / PTY `/usage` Credits quota fetcher & offline local JSONL token scanner.
//!
//! Zero-OAuth / zero-HTTP design:
//! - Account status, plan tier & live Credits quota are fetched strictly by invoking the user's
//!   unmodified local Qoder CLI binary (`qodercli` / `qoderclicn` via `status -o json` and PTY `/usage`),
//!   never reading auth tokens or calling provider APIs.
//! - Token analytics is scanned purely offline from:
//!   - `$QODERCN_CONFIG_DIR/projects/` and `~/.qoder-cn/projects/` (Qoder CN)
//!   - `$QODER_CONFIG_DIR/projects/` and `~/.qoder/projects/` (Qoder International)
//!   including nested subagent transcripts (`<sessionId>/subagents/agent-*.jsonl`).
//! - When using BYOK/custom models or `QODER_EXPOSE_TOKEN_USAGE=1` / `QODERCN_EXPOSE_TOKEN_USAGE=1`,
//!   authoritative token counts (`input_tokens`, `output_tokens`, `cache_read_input_tokens`,
//!   `cache_creation_input_tokens`) are recorded verbatim under VibeBar's 4-part sum invariant.
//! - When Qoder's managed models scrub usage fields to zero (or omit `usage` on older builds),
//!   this scanner falls back to content-based token estimation (~4 UTF-8 bytes/token, zero
//!   fabricated cache hits) while consulting Qoder Desktop's read-only `sessionMigration.sqlite`
//!   ledger so transcripts imported from external CLIs (e.g. Codex, Cursor, Kiro, WorkBuddy) are
//!   never double-counted.

use chrono::{DateTime, FixedOffset, Local, NaiveDate, TimeZone, Utc};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::codebuddy_quota::{
    candidate_install_dirs, expand_tilde, find_in_path, is_executable_file, parse_timestamp_ms,
    probe_cli_version_with_env,
};
use crate::pty_quota::{QuotaGroup, QuotaSnapshot, QuotaWindow};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PTY_ROWS: u16 = 50;
const PTY_COLS: u16 = 160;
const MAX_STATUS_OUTPUT_BYTES: usize = 64 * 1024;
const STATUS_TIMEOUT_CAP: Duration = Duration::from_secs(10);
const PTY_USAGE_RETRY_MS: u64 = 1800;
const PTY_SETTLE_MS: u64 = 300;
const MAX_JSONL_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_SANITY_TOKENS: u64 = 1_000_000_000;
const MAX_SCAN_DEPTH: usize = 6;
/// Cap accumulated context estimation at 2 MiB (~500K tokens) to avoid runaway estimates on huge tool logs.
const MAX_ESTIMATED_CONTEXT_BYTES: usize = 2 * 1024 * 1024;
const MIGRATION_SQLITE_BUSY_TIMEOUT: Duration = Duration::from_millis(1500);

pub const QODER_LOCAL_SOURCE: &str = "official_qoder_cli_local";
pub const QODER_OFFICIAL_SOURCE: &str = "official_qoder_cli";
const DEFAULT_MODEL_NAME: &str = "auto";
const CLI_NOT_FOUND_ERR: &str = "Official Qoder CLI (`qodercli` / `qoderclicn`) not found. Install via `curl -fsSL https://qoder.com/install | bash` or set its path in Settings.";

#[derive(Debug, Clone)]
pub struct QoderUsageRecord {
    pub local_date: NaiveDate,
    pub model: String,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub total_tokens: u64,
    pub turns: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct QoderMigrationImport {
    imported_at_ms: i64,
    emitted_line_count: usize,
    is_final_imported: bool,
}

impl QoderMigrationImport {
    fn supersedes(&self, existing: &Self) -> bool {
        (
            self.is_final_imported,
            self.imported_at_ms,
            self.emitted_line_count,
        ) > (
            existing.is_final_imported,
            existing.imported_at_ms,
            existing.emitted_line_count,
        )
    }
}

/// Read-only index of external-client imports loaded from Qoder Desktop's
/// `sessionMigration.sqlite` (`migration_ledger` table).
#[derive(Debug, Clone, Default)]
pub struct QoderMigrationLedger {
    by_path: HashMap<String, QoderMigrationImport>,
    by_session_id: HashMap<String, QoderMigrationImport>,
}

impl QoderMigrationLedger {
    /// Strict read-only loader that surfaces transient SQLite lock/busy/I/O errors so callers
    /// (such as `TokenIndex` and `RequestMetrics`) can mark Qoder incomplete and preserve cached
    /// data instead of mistakenly double-counting migrated external sessions as native Qoder turns.
    pub fn try_load(db_paths: &[PathBuf]) -> Result<Self, String> {
        let mut ledger = Self::default();
        for db_path in db_paths {
            if !db_path.is_file() {
                continue;
            }
            let conn = Connection::open_with_flags(
                db_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|e| format!("open {}: {e}", db_path.display()))?;
            let _ = conn.busy_timeout(MIGRATION_SQLITE_BUSY_TIMEOUT);
            let mut stmt = match conn.prepare(
                "SELECT source_product, target_session_id, target_jsonl_path, imported_at, status, emitted_line_count FROM migration_ledger",
            ) {
                Ok(s) => s,
                Err(e) => {
                    if e.to_string().to_ascii_lowercase().contains("no such table") {
                        continue;
                    }
                    return Err(format!("prepare {}: {e}", db_path.display()));
                }
            };
            let rows = stmt
                .query_map([], |row| {
                    let source_product: String = row.get(0)?;
                    let target_session_id: String = row.get(1)?;
                    let target_jsonl_path: String = row.get(2)?;
                    let imported_at: i64 = row.get(3).unwrap_or(0);
                    let status: String = row.get(4).unwrap_or_default();
                    let emitted_line_count: i64 = row.get(5).unwrap_or(0);
                    Ok((
                        source_product,
                        target_session_id,
                        target_jsonl_path,
                        imported_at,
                        status,
                        emitted_line_count,
                    ))
                })
                .map_err(|e| format!("query {}: {e}", db_path.display()))?;

            for row_res in rows {
                let (source_product, session_id, target_path, imported_at_raw, status, emitted_raw) =
                    row_res.map_err(|e| format!("read {}: {e}", db_path.display()))?;
                if !is_external_migration_source(&source_product) {
                    continue;
                }
                let status_lower = status.trim().to_ascii_lowercase();
                if matches!(
                    status_lower.as_str(),
                    "failed" | "skipped" | "cancelled" | "emptyhistory"
                ) {
                    continue;
                }
                let import = QoderMigrationImport {
                    imported_at_ms: normalize_migration_ts_ms(imported_at_raw),
                    emitted_line_count: emitted_raw.max(0) as usize,
                    is_final_imported: status_lower == "imported" || status_lower == "completed",
                };
                if let Some(norm_path) = normalize_path_key(&target_path) {
                    ledger.record_path(norm_path, import.clone());
                }
                let sid = session_id.trim();
                if !sid.is_empty() {
                    ledger.record_session_id(sid.to_string(), import);
                }
            }
        }
        Ok(ledger)
    }

    pub fn load(db_paths: &[PathBuf]) -> Self {
        Self::try_load(db_paths).unwrap_or_default()
    }

    /// Per-file migration ledger fingerprint `(imported_at_ms, emitted_line_count, is_final_imported)`
    /// so incremental indexes only invalidate the specific JSONL whose `migration_ledger` row changed,
    /// avoiding full-corpus cache thrashing when unrelated Qoder Desktop SQLite tables write to `-wal`.
    pub(crate) fn entry_fingerprint(&self, path: &Path) -> Option<(i64, u64, u64)> {
        self.lookup_for_path(path).map(|imp| {
            (
                imp.imported_at_ms,
                imp.emitted_line_count as u64,
                u64::from(imp.is_final_imported),
            )
        })
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty() && self.by_session_id.is_empty()
    }

    fn record_path(&mut self, key: String, import: QoderMigrationImport) {
        match self.by_path.get_mut(&key) {
            Some(existing) => {
                if import.supersedes(existing) {
                    *existing = import;
                }
            }
            None => {
                self.by_path.insert(key, import);
            }
        }
    }

    fn record_session_id(&mut self, sid: String, import: QoderMigrationImport) {
        match self.by_session_id.get_mut(&sid) {
            Some(existing) => {
                if import.supersedes(existing) {
                    *existing = import;
                }
            }
            None => {
                self.by_session_id.insert(sid, import);
            }
        }
    }

    fn lookup_for_path(&self, path: &Path) -> Option<&QoderMigrationImport> {
        if self.is_empty() {
            return None;
        }
        if let Some(key) = normalize_path_key(&path.to_string_lossy()) {
            if let Some(rec) = self.by_path.get(&key) {
                return Some(rec);
            }
        }
        if let Ok(canon) = fs::canonicalize(path) {
            if let Some(key) = normalize_path_key(&canon.to_string_lossy()) {
                if let Some(rec) = self.by_path.get(&key) {
                    return Some(rec);
                }
            }
        }
        if !is_qoder_subagent_path(path) {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if let Some(rec) = self.by_session_id.get(stem) {
                    return Some(rec);
                }
            }
        }
        None
    }
}

fn is_external_migration_source(source_product: &str) -> bool {
    matches!(
        source_product.trim().to_ascii_lowercase().as_str(),
        "codex" | "cursor" | "kiroide" | "kiro" | "workbuddy" | "claude" | "claudecode"
    )
}

fn normalize_migration_ts_ms(raw: i64) -> i64 {
    if raw <= 0 {
        0
    } else if raw > 10_000_000_000 {
        raw
    } else {
        raw.saturating_mul(1000)
    }
}

fn normalize_path_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.replace('\\', "/");
    #[cfg(any(target_os = "macos", windows))]
    let normalized = normalized.to_ascii_lowercase();
    Some(normalized)
}

fn is_qoder_subagent_path(path: &Path) -> bool {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("subagents"))
        {
            return true;
        }
        cur = dir.parent();
    }
    false
}

/// Discover Qoder Desktop `sessionMigration.sqlite` ledgers across macOS, Windows, and Linux.
pub(crate) fn default_qoder_migration_dbs() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        #[cfg(target_os = "macos")]
        roots.push(home.join("Library").join("Application Support"));
        #[cfg(target_os = "linux")]
        {
            if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
                roots.push(PathBuf::from(xdg));
            }
            roots.push(home.join(".config"));
        }
        #[cfg(windows)]
        {
            if let Some(appdata) = env::var_os("APPDATA").filter(|v| !v.is_empty()) {
                roots.push(PathBuf::from(appdata));
            }
            let _ = home;
        }
    }
    discover_qoder_migration_dbs_in_roots(&roots)
}

pub(crate) fn discover_qoder_migration_dbs_in_roots(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.starts_with("com.qoder.") && !name.starts_with("com.qodercn.") {
                continue;
            }
            let db = entry.path().join("sessionMigration.sqlite");
            if db.is_file() {
                let key = fs::canonicalize(&db).unwrap_or_else(|_| db.clone());
                if seen.insert(key) {
                    out.push(db);
                }
            }
        }
    }
    out.sort();
    out
}

fn qoder_extra_bin_dirs() -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    if let Some(home) = dirs::home_dir() {
        // Official Qoder / Qoder CN CLI private install directories (per Qoder's own
        // command dispatcher). Intentionally excludes `~/.qoder*/entry/` which holds the
        // Desktop IDE dispatcher scripts (`qodercn` / `qoder`) that exit 127 when CLI is absent.
        dirs_out.push(home.join(".qoder-cn").join("bin").join("qoderclicn"));
        dirs_out.push(home.join(".qoder").join("bin").join("qodercli"));
        dirs_out.push(home.join(".qoder-cn").join("bin"));
        dirs_out.push(home.join(".qoder").join("bin"));
        #[cfg(windows)]
        {
            if let Some(local_appdata) = env::var_os("LOCALAPPDATA") {
                let base = PathBuf::from(local_appdata);
                dirs_out.push(base.join("qoder-cn").join("bin").join("qoderclicn"));
                dirs_out.push(base.join("qoder").join("bin").join("qodercli"));
                dirs_out.push(base.join("qoder").join("bin"));
                dirs_out.push(base.join("qoder-cn").join("bin"));
            }
        }
    }
    dirs_out
}

/// Collect all installed official Qoder / Qoder CN CLI binaries (`qodercli`, `qoderclicn`)
/// in discovery order, deduplicated by canonical path. Bare `qoder` / `qodercn` names and
/// IDE `entry/` dispatcher dirs are excluded.
fn candidate_qoder_binaries() -> Vec<PathBuf> {
    const NAMES: &[&str] = &["qodercli", "qoderclicn"];
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if is_executable_file(&p) {
            let key = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if seen.insert(key) {
                out.push(p);
            }
        }
    };

    for name in NAMES {
        if let Some(found) = find_in_path(name) {
            push(found);
        }
    }

    let mut search_dirs = qoder_extra_bin_dirs();
    search_dirs.extend(candidate_install_dirs());
    for dir in search_dirs {
        for name in NAMES {
            #[cfg(windows)]
            {
                for ext in ["exe", "cmd", "bat"] {
                    push(dir.join(format!("{name}.{ext}")));
                }
            }
            push(dir.join(name));
        }
    }
    out
}

/// Locate the user's official Qoder / Qoder CN CLI binary (`qodercli`, `qoderclicn`).
/// Bare `qoder` / `qodercn` names are excluded from auto-detection because Qoder Desktop IDE
/// installs dispatcher scripts under those names even when Qoder CLI is not installed.
pub fn find_qoder_binary(custom_path: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = expand_tilde(raw);
        if is_executable_file(&p) {
            return Ok(p);
        }
        return Err(format!(
            "Custom qodercli path does not exist or is not executable: {}",
            p.display()
        ));
    }

    candidate_qoder_binaries()
        .into_iter()
        .next()
        .ok_or_else(|| CLI_NOT_FOUND_ERR.to_string())
}

#[cfg(test)]
pub fn parse_qoder_version(raw: &str) -> Option<String> {
    crate::codebuddy_quota::parse_codebuddy_version(raw)
}

/// Return all local Qoder & Qoder CN project session directories to scan
/// (`$QODERCN_CONFIG_DIR/projects`, `~/.qoder-cn/projects`, `$QODER_CONFIG_DIR/projects`,
/// `~/.qoder/projects`), deduplicated by canonical path.
pub(crate) fn default_qoder_projects_dirs() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();

    let mut push_root = |base: PathBuf| {
        let projects = base.join("projects");
        let key = fs::canonicalize(&projects).unwrap_or_else(|_| projects.clone());
        if seen.insert(key) {
            roots.push(projects);
        }
    };

    for env_key in ["QODERCN_CONFIG_DIR", "QODER_CONFIG_DIR"] {
        if let Ok(custom_dir) = env::var(env_key) {
            let trimmed = custom_dir.trim();
            if !trimmed.is_empty() {
                push_root(expand_tilde(trimmed));
            }
        }
    }

    if let Some(home) = dirs::home_dir() {
        push_root(home.join(".qoder-cn"));
        push_root(home.join(".qoder"));
    }

    roots
}

fn dir_has_any_jsonl(dir: &Path, depth: usize) -> bool {
    if depth > 3 {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_file() {
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
            {
                return true;
            }
        } else if ft.is_dir() && dir_has_any_jsonl(&path, depth + 1) {
            return true;
        }
    }
    false
}

/// Fast check for whether local Qoder / Qoder CN session logs exist on disk.
pub fn has_local_qoder_logs() -> bool {
    default_qoder_projects_dirs()
        .iter()
        .any(|root| root.is_dir() && dir_has_any_jsonl(root, 0))
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
struct QoderStatusJson {
    #[serde(default)]
    logged_in: bool,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    account_type: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    login_method: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    user_type: Option<String>,
    #[serde(default)]
    plan: Option<String>,
    #[serde(default)]
    principal_id: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    org_id: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    auth_error_message: Option<String>,
}

fn non_empty_trimmed(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("n/a"))
        .map(str::to_string)
}

fn extract_qoder_status_account(st: &QoderStatusJson) -> Option<String> {
    non_empty_trimmed(st.email.as_deref())
        .or_else(|| non_empty_trimmed(st.username.as_deref()))
        .or_else(|| non_empty_trimmed(st.principal_id.as_deref()))
        .or_else(|| {
            st.account_type
                .as_deref()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("service_account"))
                .then(|| "Service Account".to_string())
        })
}

fn normalize_qoder_plan(raw: Option<&str>) -> Option<String> {
    let trimmed = non_empty_trimmed(raw)?;
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "n/a" | "unknown" | "user") {
        return None;
    }
    let label = match lower.as_str() {
        "free" => "Free",
        "lite" => "Lite",
        "pro" | "professional" | "personal_professional" => "Pro",
        "personal_professional_trial" | "pro_trial" => "Pro Trial",
        "pro+" | "pro_plus" | "pro plus" => "Pro+",
        "ultra" => "Ultra",
        "teams" | "team" => "Teams",
        "enterprise" => "Enterprise",
        "service_account" => "Service Account",
        _ => return Some(trimmed),
    };
    Some(label.to_string())
}

fn extract_qoder_status_plan(st: &QoderStatusJson) -> Option<String> {
    normalize_qoder_plan(st.plan.as_deref())
        .or_else(|| normalize_qoder_plan(st.user_type.as_deref()))
        .or_else(|| normalize_qoder_plan(st.account_type.as_deref()))
}

fn parse_qoder_status_json(raw: &str) -> Option<QoderStatusJson> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = serde_json::from_str::<QoderStatusJson>(trimmed) {
        return Some(parsed);
    }
    // Tolerate incidental log lines before/after the JSON object.
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end < start {
        return None;
    }
    serde_json::from_str::<QoderStatusJson>(&trimmed[start..=end]).ok()
}

fn qoder_sandbox_dir() -> PathBuf {
    let dir = dirs::config_dir()
        .unwrap_or_else(env::temp_dir)
        .join("vibebar")
        .join("qoder-sandbox");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn augmented_path_env(binary: &Path) -> String {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut push_unique = |dir: PathBuf| {
        if !dir.as_os_str().is_empty() && !paths.contains(&dir) {
            paths.push(dir);
        }
    };
    if let Some(parent) = binary.parent() {
        push_unique(parent.to_path_buf());
    }
    if let Ok(canon) = fs::canonicalize(binary) {
        if let Some(parent) = canon.parent() {
            push_unique(parent.to_path_buf());
        }
    }
    if let Some(existing) = env::var_os("PATH") {
        for dir in env::split_paths(&existing) {
            push_unique(dir);
        }
    }
    for dir in qoder_extra_bin_dirs() {
        if dir.is_dir() {
            push_unique(dir);
        }
    }
    for dir in candidate_install_dirs() {
        if dir.is_dir() {
            push_unique(dir);
        }
    }
    env::join_paths(paths)
        .map(|os| os.to_string_lossy().into_owned())
        .unwrap_or_default()
}

struct StdChildGuard {
    child: Child,
    #[cfg_attr(not(any(unix, windows)), allow(dead_code))]
    pid: u32,
}

impl StdChildGuard {
    fn new(child: Child) -> Self {
        let pid = child.id();
        Self { child, pid }
    }

    fn force_kill(&mut self) {
        #[cfg(windows)]
        if self.pid > 0 {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill")
                .args(["/PID", &self.pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        let _ = self.child.kill();
        #[cfg(unix)]
        if self.pid > 1 {
            unsafe {
                libc::kill(-(self.pid as i32), libc::SIGKILL);
            }
        }
        let _ = self.child.wait();
    }
}

impl Drop for StdChildGuard {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.force_kill();
        }
    }
}

struct PtyChildGuard {
    master: Option<Box<dyn portable_pty::MasterPty + Send>>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    pid: Option<u32>,
}

impl PtyChildGuard {
    fn new(
        master: Box<dyn portable_pty::MasterPty + Send>,
        child: Box<dyn portable_pty::Child + Send + Sync>,
    ) -> Self {
        let pid = child.process_id();
        Self {
            master: Some(master),
            child,
            pid,
        }
    }

    fn force_kill(&mut self) {
        // Close master PTY FD before waiting so macOS XNU `tty_close()` never blocks.
        let _ = self.master.take();
        #[cfg(windows)]
        if let Some(pid) = self.pid {
            if pid > 0 {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
            }
        }
        let _ = self.child.kill();
        #[cfg(unix)]
        if let Some(pid) = self.pid {
            if pid > 1 {
                unsafe {
                    libc::kill(-(pid as i32), libc::SIGKILL);
                    libc::kill(pid as i32, libc::SIGKILL);
                }
            }
        }
        let reap_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < reap_deadline {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => thread::sleep(Duration::from_millis(15)),
            }
        }
    }
}

impl Drop for PtyChildGuard {
    fn drop(&mut self) {
        let _ = self.master.take();
        if let Ok(None) = self.child.try_wait() {
            self.force_kill();
        }
    }
}

fn extract_dsr_count(buf: &mut Vec<u8>, chunk: &[u8]) -> usize {
    buf.extend_from_slice(chunk);
    let mut count = 0;
    let mut start = 0;
    const DSR: &[u8] = b"\x1b[6n";
    while start + DSR.len() <= buf.len() {
        if &buf[start..start + DSR.len()] == DSR {
            count += 1;
            start += DSR.len();
        } else {
            start += 1;
        }
    }
    if start > 0 {
        buf.drain(..start);
    } else if buf.len() > 64 {
        let keep = buf.len() - 3;
        buf.drain(..keep);
    }
    count
}

enum StatusProbeResult {
    Json(QoderStatusJson),
    VersionOnly(String),
    Failed,
}

fn probe_qoder_status(
    binary: &Path,
    timeout: Duration,
    proxy_plan: &crate::cli_proxy::CliProxyPlan,
) -> StatusProbeResult {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let is_batch = matches!(
            binary
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("cmd" | "bat")
        );
        let mut c = if is_batch {
            let comspec = env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
            let mut inner = Command::new(comspec);
            let raw_cmd = crate::pty_quota::format_windows_cmd_c_raw_arg(
                &binary.to_string_lossy(),
                &["status", "-o", "json"],
            );
            inner.args(["/D", "/S", "/C"]).raw_arg(raw_cmd);
            inner
        } else {
            let mut inner = Command::new(binary);
            inner.args(["status", "-o", "json"]);
            inner
        };
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };

    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(binary);
        c.args(["status", "-o", "json"]);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        c
    };

    let path_env = augmented_path_env(binary);
    if !path_env.is_empty() {
        cmd.env("PATH", path_env);
    }
    cmd.env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    proxy_plan.apply_to_std_command(&mut cmd);

    if let Ok(mut child) = cmd.spawn() {
        let stdout_pipe = child.stdout.take();
        let buf = Arc::new(Mutex::new(Vec::new()));
        let buf_clone = Arc::clone(&buf);
        let (eof_tx, eof_rx) = mpsc::channel::<()>();
        if let Some(mut pipe) = stdout_pipe {
            thread::spawn(move || {
                let mut chunk = [0u8; 2048];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            if let Ok(mut g) = buf_clone.lock() {
                                if g.len() < MAX_STATUS_OUTPUT_BYTES {
                                    let take = n.min(MAX_STATUS_OUTPUT_BYTES - g.len());
                                    g.extend_from_slice(&chunk[..take]);
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let _ = eof_tx.send(());
            });
        } else {
            let _ = eof_tx.send(());
        }

        let mut guard = StdChildGuard::new(child);
        let deadline = Instant::now() + timeout.min(STATUS_TIMEOUT_CAP);
        let status = loop {
            match guard.child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) => {
                    if Instant::now() >= deadline {
                        guard.force_kill();
                        break None;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                Err(_) => {
                    guard.force_kill();
                    break None;
                }
            }
        };
        let _ = eof_rx.recv_timeout(Duration::from_millis(300));
        if status.is_some_and(|st| st.success()) {
            let raw = buf
                .lock()
                .map(|g| String::from_utf8_lossy(&g).into_owned())
                .unwrap_or_default();
            if let Some(parsed) = parse_qoder_status_json(&raw) {
                return StatusProbeResult::Json(parsed);
            }
        }
    }

    // Legacy CLI fallback: older `qodercli` builds without `status -o json` still work in Local Token Mode.
    let ver_timeout = timeout.min(Duration::from_secs(3));
    if let Some(ver) = probe_cli_version_with_env(binary, ver_timeout, &[]) {
        StatusProbeResult::VersionOnly(ver)
    } else {
        StatusProbeResult::Failed
    }
}

#[derive(Debug, Clone, PartialEq)]
enum QoderUsageOutcome {
    Quota {
        plan: Option<String>,
        resets_in: Option<String>,
        plan_credits: Option<(f64, f64)>,
        addon_credits: Option<(f64, f64)>,
        org_credits: Option<(f64, f64)>,
    },
    Enterprise {
        plan: Option<String>,
    },
    NoCreditPool {
        plan: Option<String>,
    },
    NotLoggedIn,
    Error(String),
}

fn clean_box_line(line: &str) -> String {
    line.trim()
        .trim_matches(|c: char| matches!(c, '│' | '╭' | '╮' | '╰' | '╯' | '─' | '├' | '┤'))
        .trim()
        .to_string()
}

fn parse_credit_ratio(raw: &str) -> Option<(f64, f64)> {
    static RE_RATIO: OnceLock<Regex> = OnceLock::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("n/a") || trimmed == "--" {
        return None;
    }
    let re = RE_RATIO.get_or_init(|| {
        Regex::new(r"^([0-9][0-9,]*(?:\.[0-9]+)?)\s*/\s*([0-9][0-9,]*(?:\.[0-9]+)?)").unwrap()
    });
    let caps = re.captures(trimmed)?;
    let used: f64 = caps.get(1)?.as_str().replace(',', "").parse().ok()?;
    let total: f64 = caps.get(2)?.as_str().replace(',', "").parse().ok()?;
    if !used.is_finite() || !total.is_finite() || used < 0.0 || total <= 0.0 {
        return None;
    }
    Some((used, total))
}

fn format_credit_num(v: f64) -> String {
    let clamped = v.max(0.0);
    if (clamped - clamped.round()).abs() < 0.005 {
        format!("{:.0}", clamped.round())
    } else {
        format!("{clamped:.1}")
    }
}

fn format_remaining_duration(secs: i64) -> Option<String> {
    if secs <= 0 {
        return None;
    }
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    if days > 0 {
        Some(format!("{days}d {hours}h"))
    } else if hours > 0 {
        Some(format!("{hours}h {mins}m"))
    } else {
        Some(format!("{}m", mins.max(1)))
    }
}

fn parse_qoder_expires_at(raw: &str, now: DateTime<Utc>) -> Option<String> {
    static RE_GMT_OFFSET: OnceLock<Regex> = OnceLock::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("n/a") || trimmed == "--" {
        return None;
    }

    let dt_utc = if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        Some(dt.with_timezone(&Utc))
    } else if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        date.and_hms_opt(0, 0, 0)
            .map(|naive| Utc.from_utc_datetime(&naive))
    } else {
        let re = RE_GMT_OFFSET.get_or_init(|| {
            Regex::new(r"(?i)\s+(?:GMT([+-])(\d{1,2})(?::?(\d{2}))?|GMT|UTC)$").unwrap()
        });
        if let Some(caps) = re.captures(trimmed) {
            let offset_secs = if let (Some(sign_m), Some(h_m)) = (caps.get(1), caps.get(2)) {
                let sign: i32 = if sign_m.as_str() == "-" { -1 } else { 1 };
                let hours: i32 = h_m.as_str().parse().ok()?;
                let mins: i32 = caps
                    .get(3)
                    .and_then(|m| m.as_str().parse().ok())
                    .unwrap_or(0);
                sign * (hours * 3600 + mins * 60)
            } else {
                0
            };
            let full_match = caps.get(0)?;
            let prefix = trimmed[..full_match.start()].trim();
            let offset = FixedOffset::east_opt(offset_secs)?;
            let normalized = format!("{prefix} {}", offset);
            DateTime::parse_from_str(&normalized, "%b %e, %Y, %H:%M:%S %:z")
                .or_else(|_| DateTime::parse_from_str(&normalized, "%b %e, %Y %H:%M:%S %:z"))
                .ok()
                .map(|dt| dt.with_timezone(&Utc))
        } else {
            None
        }
    }?;

    let secs = (dt_utc - now).num_seconds();
    format_remaining_duration(secs)
}

fn is_qoder_not_logged_in_screen(lower: &str) -> bool {
    lower.contains("not login please auth")
        || lower.contains("sign in to continue")
        || lower.contains("api not available. set")
        || lower.contains("not logged in")
}

fn parse_qoder_usage_screen(screen: &str, now: DateTime<Utc>) -> Option<QoderUsageOutcome> {
    static RE_ROW: OnceLock<Regex> = OnceLock::new();
    let re_row = RE_ROW.get_or_init(|| {
        Regex::new(
            r"(?i)^(qoder(?:\s*cn)?\s+plan|plan\s+expires\s+at|plan\s+credits\s+used|add-on\s+credits\s+used|org\s+resource\s+package)\s*:\s*(.+)$",
        )
        .unwrap()
    });

    let lower = screen.to_ascii_lowercase();
    if is_qoder_not_logged_in_screen(&lower) {
        return Some(QoderUsageOutcome::NotLoggedIn);
    }

    let mut plan: Option<String> = None;
    let mut expires_raw: Option<String> = None;
    let mut plan_credits: Option<(f64, f64)> = None;
    let mut addon_credits: Option<(f64, f64)> = None;
    let mut org_credits: Option<(f64, f64)> = None;
    let mut saw_any_row = false;

    for raw_line in screen.lines() {
        let cleaned = clean_box_line(raw_line);
        if cleaned.is_empty() {
            continue;
        }
        if let Some(caps) = re_row.captures(&cleaned) {
            saw_any_row = true;
            let key = caps.get(1).map(|m| m.as_str().to_ascii_lowercase()).unwrap_or_default();
            let val = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            if key.ends_with("plan") {
                plan = normalize_qoder_plan(Some(val));
            } else if key.starts_with("plan expires") {
                expires_raw = non_empty_trimmed(Some(val));
            } else if key.starts_with("plan credits") {
                plan_credits = parse_credit_ratio(val);
            } else if key.starts_with("add-on credits") {
                addon_credits = parse_credit_ratio(val);
            } else if key.starts_with("org resource") {
                org_credits = parse_credit_ratio(val);
            }
        }
    }

    if plan_credits.is_some() || addon_credits.is_some() || org_credits.is_some() {
        let resets_in = expires_raw.as_deref().and_then(|s| parse_qoder_expires_at(s, now));
        return Some(QoderUsageOutcome::Quota {
            plan,
            resets_in,
            plan_credits,
            addon_credits,
            org_credits,
        });
    }

    if lower.contains("usage is managed by alibaba enterprise intelligence") {
        return Some(QoderUsageOutcome::Enterprise { plan });
    }

    if screen.contains("用量信息暂时不可用")
        || saw_any_row
        || lower.contains("api quota and session token usage")
    {
        return Some(QoderUsageOutcome::NoCreditPool { plan });
    }

    if lower.contains("unknown command") && lower.contains("usage") {
        return Some(QoderUsageOutcome::NoCreditPool { plan: None });
    }

    if !lower.contains("loading...") {
        for raw_line in screen.lines() {
            let cleaned = clean_box_line(raw_line);
            if let Some(rest) = cleaned.strip_prefix("Error:").or_else(|| cleaned.strip_prefix("error:")) {
                let detail: String = rest.trim().chars().take(240).collect();
                if !detail.is_empty() {
                    return Some(QoderUsageOutcome::Error(format!(
                        "Qoder CLI error: {detail}"
                    )));
                }
            }
        }
    }

    None
}

fn build_credit_group(
    name: &str,
    model_label: &str,
    prefix: &str,
    used: f64,
    total: f64,
    resets_in: Option<String>,
) -> QuotaGroup {
    let used_pct = ((used / total) * 100.0).clamp(0.0, 100.0);
    let rem_pct = (100.0 - used_pct).clamp(0.0, 100.0);
    let rem = (total - used).max(0.0);
    QuotaGroup {
        name: name.to_string(),
        models: vec![model_label.to_string()],
        weekly: Some(QuotaWindow {
            remaining_percent: rem_pct,
            used_percent: used_pct,
            status_text: format!(
                "{prefix} · {}/{} left",
                format_credit_num(rem),
                format_credit_num(total)
            ),
            resets_in,
        }),
        five_hour: None,
    }
}

fn build_qoder_quota_groups(
    plan_credits: Option<(f64, f64)>,
    addon_credits: Option<(f64, f64)>,
    org_credits: Option<(f64, f64)>,
    resets_in: Option<String>,
) -> Vec<QuotaGroup> {
    let mut groups = Vec::new();
    if let Some((used, total)) = plan_credits {
        groups.push(build_credit_group(
            "QODER CREDITS",
            "Plan Credits",
            "Monthly Plan Credits",
            used,
            total,
            resets_in,
        ));
    }
    if let Some((used, total)) = addon_credits {
        groups.push(build_credit_group(
            "ADD-ON CREDITS",
            "Add-on Credits",
            "Add-on Credits",
            used,
            total,
            None,
        ));
    }
    if let Some((used, total)) = org_credits {
        groups.push(build_credit_group(
            "ORG RESOURCE PACKAGE",
            "Org Resource Package",
            "Org Package",
            used,
            total,
            None,
        ));
    }
    groups
}

fn fetch_qoder_pty_usage(
    binary: &Path,
    timeout: Duration,
    proxy_plan: &crate::cli_proxy::CliProxyPlan,
) -> Result<QoderUsageOutcome, String> {
    let sandbox = qoder_sandbox_dir();
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: PTY_ROWS,
            cols: PTY_COLS,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("Failed to open PTY for Qoder CLI: {e}"))?;

    #[cfg(windows)]
    let mut cmd = {
        let is_batch = matches!(
            binary
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("cmd" | "bat")
        );
        if is_batch {
            let comspec = env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
            let mut c = CommandBuilder::new(comspec);
            c.env("VIBEBAR_PTY_BIN", binary);
            c.arg("/D");
            c.arg("/C");
            c.arg("call \"%VIBEBAR_PTY_BIN%\"");
            c
        } else {
            CommandBuilder::new(binary)
        }
    };
    #[cfg(not(windows))]
    let mut cmd = CommandBuilder::new(binary);

    cmd.cwd(&sandbox);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("NO_COLOR", "1");
    let path_env = augmented_path_env(binary);
    if !path_env.is_empty() {
        cmd.env("PATH", path_env);
    }
    proxy_plan.apply_to_pty_command(&mut cmd);

    let child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| format!("Failed to spawn official Qoder CLI: {e}"))?;
    drop(pair.slave);

    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| format!("Failed to clone Qoder PTY reader: {e}"))?;
    let writer_raw = pair
        .master
        .take_writer()
        .map_err(|e| format!("Failed to open Qoder PTY writer: {e}"))?;
    let mut child_guard = PtyChildGuard::new(pair.master, child);
    let mut writer = writer_raw;

    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut parser = vt100::Parser::new(
        std::num::NonZeroU16::new(PTY_ROWS).expect("non-zero rows"),
        std::num::NonZeroU16::new(PTY_COLS).expect("non-zero cols"),
        0,
    );
    let mut dsr_tail: Vec<u8> = Vec::new();
    let deadline = Instant::now() + timeout;
    let mut trust_accepted = false;
    let mut usage_sent = false;
    let mut usage_sent_at: Option<Instant> = None;
    let mut retry_enter_sent = false;
    let mut first_content_at: Option<Instant> = None;
    let mut settled_outcome: Option<(QoderUsageOutcome, Instant)> = None;
    let mut final_outcome: Option<QoderUsageOutcome> = None;

    while Instant::now() < deadline {
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(120));
        match rx.recv_timeout(wait) {
            Ok(chunk) => {
                let dsr_hits = extract_dsr_count(&mut dsr_tail, &chunk);
                for _ in 0..dsr_hits {
                    let _ = writer.write_all(b"\x1b[1;1R");
                    let _ = writer.flush();
                }
                parser.process(&chunk);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        let screen = parser.screen().contents();
        let lower = screen.to_ascii_lowercase();

        if !screen.trim().is_empty() && first_content_at.is_none() {
            first_content_at = Some(Instant::now());
        }

        if is_qoder_not_logged_in_screen(&lower) {
            final_outcome = Some(QoderUsageOutcome::NotLoggedIn);
            break;
        }

        if !trust_accepted && lower.contains("do you trust the files in this folder") {
            let _ = writer.write_all(b"\r");
            let _ = writer.flush();
            trust_accepted = true;
            continue;
        }

        if !usage_sent
            && (lower.contains("tips for getting started")
                || lower.contains("/help for more information")
                || first_content_at
                    .is_some_and(|seen| seen.elapsed() >= Duration::from_millis(2200)))
        {
            let _ = writer.write_all(b"/usage");
            let _ = writer.flush();
            thread::sleep(Duration::from_millis(260));
            let _ = writer.write_all(b"\r");
            let _ = writer.flush();
            usage_sent = true;
            usage_sent_at = Some(Instant::now());
            continue;
        }

        if usage_sent {
            if let Some(outcome) = parse_qoder_usage_screen(&screen, Utc::now()) {
                match (&outcome, &settled_outcome) {
                    (QoderUsageOutcome::Quota { .. }, Some((_, seen_at)))
                    | (QoderUsageOutcome::NoCreditPool { .. }, Some((_, seen_at)))
                    | (QoderUsageOutcome::Enterprise { .. }, Some((_, seen_at))) => {
                        if seen_at.elapsed() >= Duration::from_millis(PTY_SETTLE_MS) {
                            final_outcome = Some(outcome);
                            break;
                        }
                        settled_outcome = Some((outcome, *seen_at));
                    }
                    (QoderUsageOutcome::Quota { .. }, None)
                    | (QoderUsageOutcome::NoCreditPool { .. }, None)
                    | (QoderUsageOutcome::Enterprise { .. }, None) => {
                        settled_outcome = Some((outcome, Instant::now()));
                    }
                    _ => {
                        final_outcome = Some(outcome);
                        break;
                    }
                }
            } else if !retry_enter_sent
                && !lower.contains("loading...")
                && usage_sent_at
                    .is_some_and(|sent| sent.elapsed() >= Duration::from_millis(PTY_USAGE_RETRY_MS))
            {
                let _ = writer.write_all(b"\r");
                let _ = writer.flush();
                retry_enter_sent = true;
            }
        }
    }

    // Attempt graceful dialog close & exit before hard process-group teardown.
    let _ = writer.write_all(b"\x1b");
    let _ = writer.flush();
    let _ = writer.write_all(b"\x03\x03");
    let _ = writer.flush();
    drop(writer);
    child_guard.force_kill();

    if let Some(outcome) = final_outcome.or_else(|| settled_outcome.map(|(o, _)| o)) {
        Ok(outcome)
    } else {
        Err("Timed out waiting for Qoder CLI `/usage` response.".to_string())
    }
}

fn local_qoder_snapshot(
    agy_binary: String,
    cli_version: Option<String>,
    account: Option<String>,
    plan: Option<String>,
) -> QuotaSnapshot {
    QuotaSnapshot {
        provider: "qoder".to_string(),
        source: QODER_LOCAL_SOURCE.to_string(),
        agy_binary,
        balance: None,
        cli_version,
        account,
        plan,
        fetched_at: Utc::now().to_rfc3339(),
        cached: false,
        groups: Vec::new(),
    }
}

fn fetch_qoder_quota_from_candidates(
    candidates: &[PathBuf],
    has_custom: bool,
    timeout: Duration,
) -> Result<QuotaSnapshot, String> {
    let deadline = Instant::now() + timeout;
    let proxy_plan = crate::cli_proxy::resolve_cli_proxy_plan();
    if candidates.is_empty() {
        if !has_custom && has_local_qoder_logs() {
            return Ok(local_qoder_snapshot(
                String::new(),
                None,
                None,
                Some("Local Tokens".to_string()),
            ));
        }
        return Err(CLI_NOT_FOUND_ERR.to_string());
    }

    let mut chosen_logged_in: Option<(PathBuf, QoderStatusJson)> = None;
    let mut first_working_fallback: Option<(PathBuf, Option<String>)> = None;

    for binary in candidates {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match probe_qoder_status(binary, remaining, &proxy_plan) {
            StatusProbeResult::Json(st) => {
                let ver = non_empty_trimmed(st.version.as_deref());
                if st.logged_in {
                    chosen_logged_in = Some((binary.clone(), st));
                    break;
                }
                if first_working_fallback.is_none() {
                    first_working_fallback = Some((binary.clone(), ver));
                }
            }
            StatusProbeResult::VersionOnly(ver) => {
                if first_working_fallback.is_none() {
                    first_working_fallback = Some((binary.clone(), Some(ver)));
                }
            }
            StatusProbeResult::Failed => {}
        }
    }

    let Some((binary, status)) = chosen_logged_in else {
        if let Some((binary, cli_version)) = first_working_fallback {
            return Ok(local_qoder_snapshot(
                binary.to_string_lossy().into_owned(),
                cli_version,
                None,
                Some("Local Tokens".to_string()),
            ));
        }
        if !has_custom && has_local_qoder_logs() {
            return Ok(local_qoder_snapshot(
                String::new(),
                None,
                None,
                Some("Local Tokens".to_string()),
            ));
        }
        let binary_display = candidates[0].to_string_lossy();
        return Err(format!(
            "Qoder CLI failed to execute (`{binary_display} status -o json` / `--version`). Verify the installed CLI binary or custom path in Settings."
        ));
    };

    let binary_display = binary.to_string_lossy().into_owned();
    let cli_version = non_empty_trimmed(status.version.as_deref());
    let account = extract_qoder_status_account(&status);
    let status_plan = extract_qoder_status_plan(&status);

    let pty_budget = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_secs(1));
    match fetch_qoder_pty_usage(&binary, pty_budget, &proxy_plan)? {
        QoderUsageOutcome::Quota {
            plan,
            resets_in,
            plan_credits,
            addon_credits,
            org_credits,
        } => {
            let groups = build_qoder_quota_groups(plan_credits, addon_credits, org_credits, resets_in);
            Ok(QuotaSnapshot {
                provider: "qoder".to_string(),
                source: QODER_OFFICIAL_SOURCE.to_string(),
                agy_binary: binary_display,
                balance: None,
                cli_version,
                account,
                plan: plan.or(status_plan),
                fetched_at: Utc::now().to_rfc3339(),
                cached: false,
                groups,
            })
        }
        QoderUsageOutcome::Enterprise { plan } => Ok(local_qoder_snapshot(
            binary_display,
            cli_version,
            account,
            plan.or(status_plan).or_else(|| Some("Enterprise".to_string())),
        )),
        QoderUsageOutcome::NoCreditPool { plan } => Ok(local_qoder_snapshot(
            binary_display,
            cli_version,
            account,
            plan.or(status_plan)
                .or_else(|| Some("Local Tokens".to_string())),
        )),
        QoderUsageOutcome::NotLoggedIn => Ok(local_qoder_snapshot(
            binary_display,
            cli_version,
            None,
            Some("Local Tokens".to_string()),
        )),
        QoderUsageOutcome::Error(msg) => Err(msg),
    }
}

/// Probe the official Qoder / Qoder CN CLI (`status -o json` + PTY `/usage`) with zero OAuth reads
/// and zero direct vendor HTTP requests. Falls back cleanly to Local Token Mode when signed out,
/// on legacy CLIs, on Enterprise/no-credit accounts, or when only Desktop logs exist.
pub fn fetch_qoder_quota(
    custom_path: Option<&str>,
    timeout: Duration,
) -> Result<QuotaSnapshot, String> {
    if let Some(raw) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = expand_tilde(raw);
        if !is_executable_file(&p) {
            return Err(format!(
                "Custom qodercli path does not exist or is not executable: {}",
                p.display()
            ));
        }
        return fetch_qoder_quota_from_candidates(&[p], true, timeout);
    }
    let candidates = candidate_qoder_binaries();
    fetch_qoder_quota_from_candidates(&candidates, false, timeout)
}

fn collect_jsonl_in_dir(
    dir: &Path,
    depth: usize,
    cutoff_mtime: SystemTime,
    out: &mut Vec<PathBuf>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            let name = entry.file_name();
            let name_lossy = name.to_string_lossy();
            if matches!(
                name_lossy.as_ref(),
                "tool-results" | "blobs" | "logs" | "node_modules" | ".git" | "tmp"
            ) {
                continue;
            }
            collect_jsonl_in_dir(&path, depth + 1, cutoff_mtime, out);
        } else if ft.is_file() {
            let is_jsonl = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"));
            if !is_jsonl {
                continue;
            }
            let modified_ok = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .map(|m| m >= cutoff_mtime)
                .unwrap_or(true);
            if modified_ok {
                out.push(path);
            }
        }
    }
}

pub(crate) fn collect_qoder_jsonl_candidates(
    roots: &[PathBuf],
    cutoff_mtime: SystemTime,
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut part = Vec::new();
        collect_jsonl_in_dir(root, 0, cutoff_mtime, &mut part);
        for path in part {
            let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.insert(key) {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

fn sane_tok(v: Option<u64>) -> u64 {
    v.filter(|&n| n <= MAX_SANITY_TOKENS).unwrap_or(0)
}

fn value_as_u64(v: &Value) -> Option<u64> {
    if let Some(u) = v.as_u64() {
        return Some(u);
    }
    if let Some(i) = v.as_i64() {
        return (i >= 0).then_some(i as u64);
    }
    if let Some(f) = v.as_f64() {
        if f.is_finite() && f >= 0.0 && f <= (MAX_SANITY_TOKENS as f64) {
            return Some(f.round() as u64);
        }
    }
    None
}

fn non_empty_str(val: Option<&Value>) -> Option<&str> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn normalize_qoder_model(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("<synthetic>")
        || trimmed.eq_ignore_ascii_case("unknown")
    {
        return String::new();
    }
    if let Some((prefix, rest)) = trimmed.split_once('/') {
        if prefix.eq_ignore_ascii_case("qoder") || prefix.eq_ignore_ascii_case("qoder-cn") {
            let bare = rest.trim();
            if !bare.is_empty() {
                return bare.to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Estimate tokens from UTF-8 byte length (~4 bytes per token: ~4 ASCII chars or ~1.33 CJK chars).
fn estimate_tokens_from_bytes(bytes: usize) -> u64 {
    if bytes == 0 {
        0
    } else {
        (bytes as u64).div_ceil(4)
    }
}

/// Count UTF-8 bytes in a message `content` field, returning `(regular_bytes, reasoning_bytes)`.
fn count_content_bytes(content: Option<&Value>) -> (usize, usize) {
    let Some(content) = content else {
        return (0, 0);
    };
    match content {
        Value::String(s) => (s.len(), 0),
        Value::Array(items) => {
            let mut regular = 0usize;
            let mut reasoning = 0usize;
            for item in items {
                let Some(obj) = item.as_object() else {
                    if let Some(s) = item.as_str() {
                        regular = regular.saturating_add(s.len());
                    }
                    continue;
                };
                match obj.get("type").and_then(Value::as_str).unwrap_or("") {
                    "thinking" | "reasoning" => {
                        if let Some(t) = obj
                            .get("thinking")
                            .or_else(|| obj.get("text"))
                            .and_then(Value::as_str)
                        {
                            reasoning = reasoning.saturating_add(t.len());
                        }
                    }
                    "text" | "output_text" | "input_text" => {
                        if let Some(t) = obj.get("text").and_then(Value::as_str) {
                            regular = regular.saturating_add(t.len());
                        }
                    }
                    "tool_use" => {
                        if let Some(name) = obj.get("name").and_then(Value::as_str) {
                            regular = regular.saturating_add(name.len());
                        }
                        if let Some(input) = obj.get("input") {
                            let serialized_len = match input {
                                Value::String(s) => s.len(),
                                other => other.to_string().len(),
                            };
                            regular = regular.saturating_add(serialized_len);
                        }
                    }
                    "tool_result" => {
                        let (r, th) = count_content_bytes(obj.get("content"));
                        regular = regular.saturating_add(r);
                        reasoning = reasoning.saturating_add(th);
                    }
                    _ => {
                        if let Some(t) = obj.get("text").and_then(Value::as_str) {
                            regular = regular.saturating_add(t.len());
                        }
                    }
                }
            }
            (regular, reasoning)
        }
        Value::Object(_) => (content.to_string().len(), 0),
        _ => (0, 0),
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct AuthoritativeUsage {
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
    reasoning_tokens: u64,
}

impl AuthoritativeUsage {
    fn total(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.cached_input_tokens)
            .saturating_add(self.output_tokens)
            .saturating_add(self.reasoning_tokens)
    }

    fn merge_max(&mut self, other: &Self) {
        self.input_tokens = self.input_tokens.max(other.input_tokens);
        self.cached_input_tokens = self.cached_input_tokens.max(other.cached_input_tokens);
        self.output_tokens = self.output_tokens.max(other.output_tokens);
        self.reasoning_tokens = self.reasoning_tokens.max(other.reasoning_tokens);
    }
}

fn extract_authoritative_usage(usage: &Value) -> Option<AuthoritativeUsage> {
    let obj = usage.as_object()?;

    // 1. Gemini / Qwen-style usageMetadata
    if obj.contains_key("promptTokenCount") || obj.contains_key("candidatesTokenCount") {
        let prompt = sane_tok(obj.get("promptTokenCount").and_then(value_as_u64));
        let candidates = sane_tok(obj.get("candidatesTokenCount").and_then(value_as_u64));
        let thoughts = sane_tok(obj.get("thoughtsTokenCount").and_then(value_as_u64));
        let cache_read = sane_tok(obj.get("cachedContentTokenCount").and_then(value_as_u64));
        let total_hint = obj.get("totalTokenCount").and_then(value_as_u64);

        if prompt == 0 && candidates == 0 && thoughts == 0 && cache_read == 0 {
            return None;
        }
        let input_tokens = prompt.saturating_sub(cache_read.min(prompt));
        let thoughts_in_candidates = thoughts > 0
            && match total_hint {
                Some(t) if t > 0 => t == prompt.saturating_add(candidates),
                _ => false,
            };
        let (output_tokens, reasoning_tokens) = if thoughts_in_candidates {
            let r = thoughts.min(candidates);
            (candidates.saturating_sub(r), r)
        } else {
            (candidates, thoughts)
        };
        let parsed = AuthoritativeUsage {
            input_tokens,
            cached_input_tokens: cache_read,
            output_tokens,
            reasoning_tokens,
        };
        return (parsed.total() > 0).then_some(parsed);
    }

    // 2. Anthropic / OpenAI / Qoder standard usage object
    let raw_input = [
        "input_tokens",
        "inputTokens",
        "prompt_tokens",
        "promptTokens",
    ]
    .iter()
    .find_map(|k| obj.get(*k).and_then(value_as_u64))
    .map(|n| sane_tok(Some(n)))
    .unwrap_or(0);

    let raw_output = [
        "output_tokens",
        "outputTokens",
        "completion_tokens",
        "completionTokens",
    ]
    .iter()
    .find_map(|k| obj.get(*k).and_then(value_as_u64))
    .map(|n| sane_tok(Some(n)))
    .unwrap_or(0);

    let cache_read = [
        sane_tok(obj.get("cache_read_input_tokens").and_then(value_as_u64)),
        sane_tok(obj.get("cacheReadInputTokens").and_then(value_as_u64)),
        sane_tok(obj.get("cache_read_tokens").and_then(value_as_u64)),
        sane_tok(
            obj.get("prompt_tokens_details")
                .and_then(Value::as_object)
                .and_then(|d| d.get("cached_tokens"))
                .and_then(value_as_u64),
        ),
        sane_tok(
            obj.get("input_tokens_details")
                .and_then(Value::as_object)
                .and_then(|d| d.get("cached_tokens"))
                .and_then(value_as_u64),
        ),
        sane_tok(obj.get("prompt_cache_hit_tokens").and_then(value_as_u64)),
    ]
    .into_iter()
    .find(|&n| n > 0)
    .unwrap_or(0);

    let cache_write_nested = obj
        .get("cache_creation")
        .and_then(Value::as_object)
        .map(|cc| {
            let w5 = sane_tok(cc.get("ephemeral_5m_input_tokens").and_then(value_as_u64));
            let w1 = sane_tok(cc.get("ephemeral_1h_input_tokens").and_then(value_as_u64));
            w5.saturating_add(w1)
        })
        .unwrap_or(0);

    let cache_write_top = [
        sane_tok(
            obj.get("cache_creation_input_tokens")
                .and_then(value_as_u64),
        ),
        sane_tok(obj.get("cacheCreationInputTokens").and_then(value_as_u64)),
        sane_tok(obj.get("cache_write_tokens").and_then(value_as_u64)),
        sane_tok(obj.get("prompt_cache_write_tokens").and_then(value_as_u64)),
    ]
    .into_iter()
    .find(|&n| n > 0)
    .unwrap_or(0);
    let cache_write = cache_write_top.max(cache_write_nested);

    let raw_reasoning = [
        sane_tok(
            obj.get("output_tokens_details")
                .and_then(Value::as_object)
                .and_then(|d| d.get("reasoning_tokens"))
                .and_then(value_as_u64),
        ),
        sane_tok(
            obj.get("completion_tokens_details")
                .and_then(Value::as_object)
                .and_then(|d| d.get("reasoning_tokens"))
                .and_then(value_as_u64),
        ),
        sane_tok(obj.get("reasoning_tokens").and_then(value_as_u64)),
        sane_tok(obj.get("reasoningTokens").and_then(value_as_u64)),
        sane_tok(obj.get("thinking_tokens").and_then(value_as_u64)),
    ]
    .into_iter()
    .find(|&n| n > 0)
    .unwrap_or(0);

    let is_inclusive_input = obj.contains_key("prompt_tokens")
        || obj.contains_key("prompt_tokens_details")
        || obj.contains_key("prompt_cache_hit_tokens")
        || obj.contains_key("prompt_cache_miss_tokens");

    let net_input = if is_inclusive_input {
        raw_input.saturating_sub(cache_read.saturating_add(cache_write))
    } else {
        raw_input
    };
    let input_tokens = net_input.saturating_add(cache_write);
    let reasoning_tokens = raw_reasoning.min(raw_output);
    let output_tokens = raw_output.saturating_sub(reasoning_tokens);

    let parsed = AuthoritativeUsage {
        input_tokens,
        cached_input_tokens: cache_read,
        output_tokens,
        reasoning_tokens,
    };
    (parsed.total() > 0).then_some(parsed)
}

pub(crate) fn qoder_record_wins(candidate: &QoderUsageRecord, existing: &QoderUsageRecord) -> bool {
    let new_combined_out = candidate
        .output_tokens
        .saturating_add(candidate.reasoning_tokens);
    let old_combined_out = existing
        .output_tokens
        .saturating_add(existing.reasoning_tokens);
    new_combined_out > old_combined_out
        || (new_combined_out == old_combined_out && candidate.total_tokens > existing.total_tokens)
}

struct AssembledQoderTurn {
    dedup_key: Option<String>,
    ts_ms: i64,
    local_date: NaiveDate,
    model: String,
    authoritative: Option<AuthoritativeUsage>,
    context_bytes_at_turn: usize,
    output_bytes: usize,
    reasoning_bytes: usize,
}

impl AssembledQoderTurn {
    fn into_record(self) -> Option<(Option<String>, i64, QoderUsageRecord)> {
        let (input_tokens, cached_input_tokens, output_tokens, reasoning_tokens) =
            if let Some(auth) = self.authoritative {
                (
                    auth.input_tokens,
                    auth.cached_input_tokens,
                    auth.output_tokens,
                    auth.reasoning_tokens,
                )
            } else {
                let est_in = estimate_tokens_from_bytes(self.context_bytes_at_turn);
                let est_out = estimate_tokens_from_bytes(self.output_bytes);
                let est_reason = estimate_tokens_from_bytes(self.reasoning_bytes);
                (est_in, 0, est_out, est_reason)
            };

        let total_tokens = input_tokens
            .saturating_add(cached_input_tokens)
            .saturating_add(output_tokens)
            .saturating_add(reasoning_tokens);
        if total_tokens == 0 {
            return None;
        }

        Some((
            self.dedup_key,
            self.ts_ms,
            QoderUsageRecord {
                local_date: self.local_date,
                model: self.model,
                input_tokens,
                cached_input_tokens,
                output_tokens,
                reasoning_tokens,
                total_tokens,
                turns: 1,
            },
        ))
    }
}

/// Core per-file parser for Qoder & Qoder CN JSONL transcripts, returning
/// `(dedup_key, ts_ms, QoderUsageRecord)` records for both incremental token indexing and
/// per-request telemetry.
pub(crate) fn parse_qoder_jsonl_file_with_ts(
    path: &Path,
    cutoff_date: Option<NaiveDate>,
    cutoff_ms: Option<i64>,
    ledger: &QoderMigrationLedger,
) -> Vec<(Option<String>, i64, QoderUsageRecord)> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    let migration_import = ledger.lookup_for_path(path);
    let fallback_ts_ms = fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|st| st.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(|| Utc::now().timestamp_millis());

    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut raw_line = Vec::new();

    let mut current_model = DEFAULT_MODEL_NAME.to_string();
    let mut accumulated_context_bytes: usize = 0;
    let mut emitted_message_lines: usize = 0;
    let mut exited_migration_prefix = migration_import.is_none();

    let mut turns: Vec<AssembledQoderTurn> = Vec::new();
    let mut turn_idx_by_key: HashMap<String, usize> = HashMap::new();

    loop {
        raw_line.clear();
        let Ok(n) = (&mut reader)
            .take((MAX_JSONL_LINE_BYTES + 1) as u64)
            .read_until(b'\n', &mut raw_line)
        else {
            break;
        };
        if n == 0 {
            break;
        }
        if raw_line.len() > MAX_JSONL_LINE_BYTES {
            while !raw_line.ends_with(b"\n") {
                raw_line.clear();
                match (&mut reader).take(64 * 1024).read_until(b'\n', &mut raw_line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            continue;
        }
        let Ok(line) = std::str::from_utf8(&raw_line) else {
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(obj) = v.as_object() else {
            continue;
        };

        let entry_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
        let ts_ms = obj
            .get("timestamp")
            .or_else(|| obj.get("ts"))
            .or_else(|| obj.get("createdAt"))
            .and_then(parse_timestamp_ms);

        // Always keep track of runtime-config model hints even inside migrated prefix.
        if entry_type == "runtime-config" {
            if let Some(m) = non_empty_str(obj.get("model")).map(normalize_qoder_model) {
                if !m.is_empty() {
                    current_model = m;
                }
            }
            continue;
        }

        // Skip API error stub lines (no inference usage occurred).
        if obj
            .get("isApiErrorMessage")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }

        let is_msg_line = entry_type == "user" || entry_type == "assistant";
        if is_msg_line {
            emitted_message_lines = emitted_message_lines.saturating_add(1);
        }

        // Skip imported external-client prefix lines recorded in Qoder Desktop's
        // `sessionMigration.sqlite`, while preserving any native Qoder turns appended after import.
        if !exited_migration_prefix {
            if let Some(import) = migration_import {
                let past_timestamp = import.imported_at_ms > 0
                    && ts_ms.is_some_and(|t| t > import.imported_at_ms.saturating_add(60_000));
                let past_count =
                    import.emitted_line_count > 0 && emitted_message_lines > import.emitted_line_count;
                if past_timestamp || past_count {
                    exited_migration_prefix = true;
                } else {
                    // Still accumulate context bytes so native Qoder turns appended later
                    // have realistic prompt context size.
                    if let Some(msg) = obj.get("message").and_then(Value::as_object) {
                        let (reg, reason) = count_content_bytes(msg.get("content"));
                        accumulated_context_bytes = accumulated_context_bytes
                            .saturating_add(reg)
                            .saturating_add(reason)
                            .min(MAX_ESTIMATED_CONTEXT_BYTES);
                    }
                    continue;
                }
            }
        }

        match entry_type {
            "user" => {
                if let Some(msg) = obj.get("message").and_then(Value::as_object) {
                    let (reg, reason) = count_content_bytes(msg.get("content"));
                    accumulated_context_bytes = accumulated_context_bytes
                        .saturating_add(reg)
                        .saturating_add(reason)
                        .min(MAX_ESTIMATED_CONTEXT_BYTES);
                } else {
                    let (reg, reason) = count_content_bytes(obj.get("content"));
                    accumulated_context_bytes = accumulated_context_bytes
                        .saturating_add(reg)
                        .saturating_add(reason)
                        .min(MAX_ESTIMATED_CONTEXT_BYTES);
                }
            }
            "summary" | "compaction" => {
                let summary_len = obj
                    .get("summary")
                    .and_then(Value::as_str)
                    .map(str::len)
                    .unwrap_or(0);
                accumulated_context_bytes = summary_len.min(MAX_ESTIMATED_CONTEXT_BYTES);
            }
            "system" => {
                if obj.get("subtype").and_then(Value::as_str) == Some("compact_boundary") {
                    let post_tokens = obj
                        .get("compact_metadata")
                        .or_else(|| obj.get("compactMetadata"))
                        .and_then(Value::as_object)
                        .and_then(|meta| {
                            meta.get("post_tokens")
                                .or_else(|| meta.get("postTokens"))
                                .and_then(Value::as_u64)
                        })
                        .unwrap_or(0);
                    accumulated_context_bytes = (post_tokens as usize)
                        .saturating_mul(4)
                        .min(MAX_ESTIMATED_CONTEXT_BYTES);
                }
            }
            "assistant" => {
                let msg = obj.get("message").and_then(Value::as_object);
                let line_model = msg
                    .and_then(|m| non_empty_str(m.get("model")))
                    .or_else(|| non_empty_str(obj.get("model")))
                    .map(normalize_qoder_model)
                    .filter(|s| !s.is_empty());
                if let Some(ref m) = line_model {
                    current_model = m.clone();
                }

                let usage_val = msg
                    .and_then(|m| m.get("usage"))
                    .filter(|u| !u.is_null())
                    .or_else(|| obj.get("usage").filter(|u| !u.is_null()));
                let auth_usage = usage_val.and_then(extract_authoritative_usage);

                let (out_bytes, reason_bytes) =
                    count_content_bytes(msg.and_then(|m| m.get("content")).or_else(|| obj.get("content")));

                // Skip empty assistant shells that carry neither authoritative usage nor content.
                if auth_usage.is_none() && out_bytes == 0 && reason_bytes == 0 {
                    continue;
                }

                let effective_ts = ts_ms.unwrap_or(fallback_ts_ms);
                let Some(local_date) = Utc
                    .timestamp_millis_opt(effective_ts)
                    .single()
                    .map(|dt: DateTime<Utc>| dt.with_timezone(&Local).date_naive())
                else {
                    continue;
                };

                // Turn grouping key: Qoder splits thinking / text / tool_use chunks across multiple
                // `assistant` lines sharing the same `message.id` or `requestTokenAnchor.requestId`.
                let req_anchor_id = obj
                    .get("requestTokenAnchor")
                    .and_then(Value::as_object)
                    .and_then(|a| non_empty_str(a.get("requestId")));
                let usage_req_id = usage_val
                    .and_then(Value::as_object)
                    .and_then(|u| non_empty_str(u.get("request_id")));
                let msg_id = msg.and_then(|m| non_empty_str(m.get("id")));
                let uuid = non_empty_str(obj.get("uuid"));

                let dedup_key = msg_id
                    .or(req_anchor_id)
                    .or(usage_req_id)
                    .or(uuid)
                    .map(str::to_string);

                let model_for_turn = line_model.unwrap_or_else(|| current_model.clone());

                if let Some(ref key) = dedup_key {
                    if let Some(&idx) = turn_idx_by_key.get(key) {
                        let turn = &mut turns[idx];
                        if effective_ts > turn.ts_ms {
                            turn.ts_ms = effective_ts;
                            turn.local_date = local_date;
                        }
                        if turn.model == DEFAULT_MODEL_NAME && model_for_turn != DEFAULT_MODEL_NAME {
                            turn.model = model_for_turn;
                        }
                        if let Some(auth) = auth_usage {
                            match turn.authoritative.as_mut() {
                                Some(existing) => existing.merge_max(&auth),
                                None => turn.authoritative = Some(auth),
                            }
                        }
                        turn.output_bytes = turn.output_bytes.saturating_add(out_bytes);
                        turn.reasoning_bytes = turn.reasoning_bytes.saturating_add(reason_bytes);
                    } else {
                        turn_idx_by_key.insert(key.clone(), turns.len());
                        turns.push(AssembledQoderTurn {
                            dedup_key: Some(key.clone()),
                            ts_ms: effective_ts,
                            local_date,
                            model: model_for_turn,
                            authoritative: auth_usage,
                            context_bytes_at_turn: accumulated_context_bytes,
                            output_bytes: out_bytes,
                            reasoning_bytes: reason_bytes,
                        });
                    }
                } else {
                    turns.push(AssembledQoderTurn {
                        dedup_key: None,
                        ts_ms: effective_ts,
                        local_date,
                        model: model_for_turn,
                        authoritative: auth_usage,
                        context_bytes_at_turn: accumulated_context_bytes,
                        output_bytes: out_bytes,
                        reasoning_bytes: reason_bytes,
                    });
                }

                // Append assistant output into accumulated context for subsequent turns in this session.
                accumulated_context_bytes = accumulated_context_bytes
                    .saturating_add(out_bytes)
                    .min(MAX_ESTIMATED_CONTEXT_BYTES);
            }
            _ => {}
        }
    }

    let mut out = Vec::with_capacity(turns.len());
    for turn in turns {
        if let Some(min_date) = cutoff_date {
            if turn.local_date < min_date {
                continue;
            }
        }
        if let Some(min_ms) = cutoff_ms {
            if turn.ts_ms < min_ms {
                continue;
            }
        }
        if let Some(rec) = turn.into_record() {
            out.push(rec);
        }
    }
    out
}

pub(crate) fn parse_qoder_jsonl_file(
    path: &Path,
    cutoff_date: NaiveDate,
    ledger: &QoderMigrationLedger,
) -> Vec<(Option<String>, QoderUsageRecord)> {
    parse_qoder_jsonl_file_with_ts(path, Some(cutoff_date), None, ledger)
        .into_iter()
        .map(|(id, _ts, rec)| (id, rec))
        .collect()
}

/// Collapse `<project>/<sessionId>.jsonl` and `<project>/<sessionId>/subagents/agent-*.jsonl`
/// into a single logical session key.
pub(crate) fn qoder_session_key(path: &Path) -> PathBuf {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("subagents"))
        {
            if let Some(parent_session_dir) = dir.parent() {
                return parent_session_dir.to_path_buf();
            }
        }
        cur = dir.parent();
    }
    path.with_extension("")
}

pub fn scan_local_usage_in_dirs(
    roots: &[PathBuf],
    migration_dbs: &[PathBuf],
    cutoff_date: NaiveDate,
    cutoff_mtime: SystemTime,
) -> (u64, Vec<QoderUsageRecord>) {
    let files = collect_qoder_jsonl_candidates(roots, cutoff_mtime);
    if files.is_empty() {
        return (0, Vec::new());
    }
    let ledger = QoderMigrationLedger::load(migration_dbs);

    let mut seen_sessions: HashSet<PathBuf> = HashSet::new();
    let mut records: Vec<QoderUsageRecord> = Vec::new();
    let mut id_to_idx: HashMap<String, usize> = HashMap::new();

    for path in files {
        let parsed = parse_qoder_jsonl_file(&path, cutoff_date, &ledger);
        let mut file_has_usage = false;
        for (msg_id, record) in parsed {
            if let Some(id) = msg_id {
                if let Some(&idx) = id_to_idx.get(&id) {
                    if qoder_record_wins(&record, &records[idx]) {
                        records[idx] = record;
                    }
                } else {
                    id_to_idx.insert(id, records.len());
                    records.push(record);
                    file_has_usage = true;
                }
            } else {
                records.push(record);
                file_has_usage = true;
            }
        }
        if file_has_usage {
            seen_sessions.insert(qoder_session_key(&path));
        }
    }

    (seen_sessions.len() as u64, records)
}

pub fn scan_local_usage(
    cutoff_date: NaiveDate,
    cutoff_mtime: SystemTime,
) -> (u64, Vec<QoderUsageRecord>) {
    let roots = default_qoder_projects_dirs();
    let dbs = default_qoder_migration_dbs();
    scan_local_usage_in_dirs(&roots, &dbs, cutoff_date, cutoff_mtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_test_dir(tag: &str) -> PathBuf {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "vibebar-qoder-test-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_authoritative_qoder_cn_usage_with_cache_and_subagents() {
        let dir = temp_test_dir("auth");
        let proj = dir.join(".qoder-cn/projects/demo");
        let sub = proj.join("sess-1/subagents");
        fs::create_dir_all(&sub).unwrap();

        let ts = Utc::now().to_rfc3339();
        let main_file = proj.join("sess-1.jsonl");
        let main_content = format!(
            concat!(
                r#"{{"type":"assistant","uuid":"u1","timestamp":"{ts}","message":{{"id":"msg_1","role":"assistant","model":"qoder-cn/qwen3.8-max","content":[{{"type":"text","text":"hi"}}],"usage":{{"input_tokens":1200,"cache_creation_input_tokens":300,"cache_read_input_tokens":4500,"output_tokens":500}}}}}}"#,
                "\n",
                r#"{{"type":"assistant","uuid":"u2","timestamp":"{ts}","message":{{"id":"msg_1","role":"assistant","model":"qoder-cn/qwen3.8-max","content":[{{"type":"text","text":"hi done"}}],"usage":{{"input_tokens":1200,"cache_creation_input_tokens":300,"cache_read_input_tokens":4500,"output_tokens":800}}}}}}"#,
                "\n"
            ),
            ts = ts
        );
        fs::write(&main_file, main_content).unwrap();

        let sub_file = sub.join("agent-a.jsonl");
        let sub_content = format!(
            r#"{{"type":"assistant","uuid":"u3","timestamp":"{ts}","message":{{"id":"msg_sub_1","role":"assistant","model":"claude-sonnet-4-5","content":[{{"type":"text","text":"sub"}}],"usage":{{"input_tokens":400,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":200}}}}}}"#,
            ts = ts
        );
        fs::write(&sub_file, sub_content).unwrap();

        let cutoff_date = Local::now().date_naive() - chrono::Duration::days(7);
        let cutoff_mtime = SystemTime::now() - Duration::from_secs(3600);
        let (sessions, records) =
            scan_local_usage_in_dirs(&[dir.join(".qoder-cn/projects")], &[], cutoff_date, cutoff_mtime);

        assert_eq!(sessions, 1, "main + subagent must collapse to 1 session");
        assert_eq!(records.len(), 2);

        let main_rec = records.iter().find(|r| r.model == "qwen3.8-max").unwrap();
        assert_eq!(main_rec.input_tokens, 1500); // 1200 + 300 cache_creation
        assert_eq!(main_rec.cached_input_tokens, 4500);
        assert_eq!(main_rec.output_tokens, 800);
        assert_eq!(main_rec.total_tokens, 6800);

        let sub_rec = records
            .iter()
            .find(|r| r.model == "claude-sonnet-4-5")
            .unwrap();
        assert_eq!(sub_rec.input_tokens, 500);
        assert_eq!(sub_rec.cached_input_tokens, 1000);
        assert_eq!(sub_rec.output_tokens, 200);
        assert_eq!(sub_rec.total_tokens, 1700);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn falls_back_to_content_estimation_when_qoder_scrubs_managed_usage_to_zero() {
        let dir = temp_test_dir("scrubbed");
        let proj = dir.join(".qoder-cn/projects/managed");
        fs::create_dir_all(&proj).unwrap();

        let ts = Utc::now().to_rfc3339();
        let prompt = "a".repeat(400); // 100 est input tokens
        let thinking = "b".repeat(200); // 50 est reasoning tokens
        let reply = "c".repeat(600); // 150 est output tokens
        let file = proj.join("sess-scrub.jsonl");
        let content = format!(
            concat!(
                r#"{{"type":"runtime-config","model":"lmodel"}}"#,
                "\n",
                r#"{{"type":"user","uuid":"u-1","timestamp":"{ts}","message":{{"role":"user","content":"{prompt}"}}}}"#,
                "\n",
                r#"{{"type":"assistant","uuid":"a-1","timestamp":"{ts}","requestTokenAnchor":{{"requestId":"req-1"}},"message":{{"id":"msg-1","role":"assistant","model":"lmodel","content":[{{"type":"thinking","thinking":"{thinking}"}}]}}}}"#,
                "\n",
                r#"{{"type":"assistant","uuid":"a-2","timestamp":"{ts}","requestTokenAnchor":{{"requestId":"req-1"}},"message":{{"id":"msg-1","role":"assistant","model":"lmodel","content":[{{"type":"text","text":"{reply}"}}],"usage":{{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"credits":12.5,"billable":true}}}}}}"#,
                "\n"
            ),
            ts = ts,
            prompt = prompt,
            thinking = thinking,
            reply = reply
        );
        fs::write(&file, content).unwrap();

        let cutoff_date = Local::now().date_naive() - chrono::Duration::days(7);
        let records = parse_qoder_jsonl_file(&file, cutoff_date, &QoderMigrationLedger::default());
        assert_eq!(records.len(), 1, "multi-block assistant turn should merge");
        let (_, rec) = &records[0];
        assert_eq!(rec.model, "lmodel");
        assert_eq!(rec.input_tokens, 100);
        assert_eq!(rec.cached_input_tokens, 0);
        assert_eq!(rec.output_tokens, 150);
        assert_eq!(rec.reasoning_tokens, 50);
        assert_eq!(rec.total_tokens, 300);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skips_migrated_codex_prefix_using_session_migration_sqlite_and_keeps_native_append() {
        let dir = temp_test_dir("migration");
        let proj = dir.join(".qoder/projects/migrated");
        let app_dir = dir.join("com.qoder.app.stable");
        fs::create_dir_all(&proj).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let session_file = proj.join("migrated-sess.jsonl");
        let imported_at_ms = (Utc::now() - chrono::Duration::hours(2)).timestamp_millis();
        let old_ts = (Utc::now() - chrono::Duration::hours(3)).to_rfc3339();
        let new_ts = Utc::now().to_rfc3339();

        // 2 imported message lines (user + assistant from codex) followed by 2 native Qoder lines
        let content = format!(
            concat!(
                r#"{{"type":"user","uuid":"imp-u","timestamp":"{old_ts}","message":{{"role":"user","content":"imported codex prompt text that should be skipped"}}}}"#,
                "\n",
                r#"{{"type":"assistant","uuid":"imp-a","timestamp":"{old_ts}","message":{{"id":"imp_msg","role":"assistant","model":"auto","content":[{{"type":"text","text":"imported codex reply that must NOT be double counted"}}]}}}}"#,
                "\n",
                r#"{{"type":"user","uuid":"nat-u","timestamp":"{new_ts}","message":{{"role":"user","content":"native follow-up"}}}}"#,
                "\n",
                r#"{{"type":"assistant","uuid":"nat-a","timestamp":"{new_ts}","message":{{"id":"nat_msg","role":"assistant","model":"cmodel","content":[{{"type":"text","text":"native qoder reply"}}],"usage":{{"input_tokens":900,"output_tokens":300,"cache_read_input_tokens":100,"cache_creation_input_tokens":0}}}}}}"#,
                "\n"
            ),
            old_ts = old_ts,
            new_ts = new_ts
        );
        fs::write(&session_file, content).unwrap();

        let db_path = app_dir.join("sessionMigration.sqlite");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE migration_ledger (
                source_product TEXT NOT NULL,
                source_ref TEXT NOT NULL,
                target_session_id TEXT NOT NULL,
                target_jsonl_path TEXT NOT NULL,
                imported_at INTEGER NOT NULL,
                status TEXT NOT NULL,
                emitted_line_count INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO migration_ledger VALUES ('codex', 'src-1', 'migrated-sess', ?1, ?2, 'imported', 2)",
            rusqlite::params![session_file.to_string_lossy().as_ref(), imported_at_ms],
        )
        .unwrap();
        drop(conn);

        let cutoff_date = Local::now().date_naive() - chrono::Duration::days(7);
        let cutoff_mtime = SystemTime::now() - Duration::from_secs(3600);
        let (sessions, records) = scan_local_usage_in_dirs(
            &[dir.join(".qoder/projects")],
            &[db_path],
            cutoff_date,
            cutoff_mtime,
        );

        assert_eq!(sessions, 1);
        assert_eq!(records.len(), 1, "imported codex turn must be skipped");
        assert_eq!(records[0].model, "cmodel");
        assert_eq!(records[0].total_tokens, 1300);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_qoder_version_strings() {
        assert_eq!(parse_qoder_version("qodercli 1.1.109\n"), Some("1.1.109".into()));
        assert_eq!(parse_qoder_version("v1.1.79-hotfix.19\n"), Some("1.1.79-hotfix.19".into()));
        assert_eq!(parse_qoder_version(""), None);
    }

    #[test]
    fn qoder_extra_bin_dirs_excludes_ide_entry_and_includes_nested_cli_bins() {
        let dirs_out = qoder_extra_bin_dirs();
        assert!(
            dirs_out.iter().all(|d| d.file_name().and_then(|s| s.to_str()) != Some("entry")),
            "qoder_extra_bin_dirs must never include IDE entry/ dispatcher dirs"
        );
        assert!(
            dirs_out.iter().any(|d| d.ends_with(".qoder-cn/bin/qoderclicn")),
            "expected nested ~/.qoder-cn/bin/qoderclicn install directory"
        );
        assert!(
            dirs_out.iter().any(|d| d.ends_with(".qoder/bin/qodercli")),
            "expected nested ~/.qoder/bin/qodercli install directory"
        );
    }

    #[cfg(unix)]
    #[test]
    fn fetch_qoder_quota_rejects_failing_dispatcher_script() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_test_dir("bad-dispatcher");
        let fake_dispatcher = dir.join("qodercn");
        fs::write(
            &fake_dispatcher,
            "#!/bin/sh\necho 'QoderCN CLI is not installed.'\nexit 127\n",
        )
        .unwrap();
        fs::set_permissions(&fake_dispatcher, fs::Permissions::from_mode(0o755)).unwrap();

        let res = fetch_qoder_quota(
            Some(fake_dispatcher.to_string_lossy().as_ref()),
            Duration::from_secs(3),
        );
        assert!(
            res.is_err(),
            "failing --version probe on dispatcher/broken binary must return Err, not fake Ok"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_ledger_ignores_emptyhistory_and_compact_boundary_resets_context() {
        let dir = temp_test_dir("emptyhistory-compact");
        let proj = dir.join(".qoder/projects/proj-c");
        fs::create_dir_all(&proj).unwrap();

        let now = Utc::now();
        let ts = now.to_rfc3339();
        let imported_at_ms = now.timestamp_millis();

        let big_user = "x".repeat(4000); // ~1000 estimated input tokens if not compacted
        let file = proj.join("sess-compact.jsonl");
        let body = format!(
            concat!(
                r#"{{"type":"user","uuid":"u1","timestamp":"{ts}","message":{{"role":"user","content":"{big_user}"}}}}"#,
                "\n",
                r#"{{"type":"system","subtype":"compact_boundary","uuid":"cb1","timestamp":"{ts}","compactMetadata":{{"postTokens":50}}}}"#,
                "\n",
                r#"{{"type":"assistant","uuid":"a1","timestamp":"{ts}","message":{{"id":"m1","role":"assistant","model":"auto","content":[{{"type":"text","text":"short answer"}}],"usage":{{"input_tokens":0,"output_tokens":0}}}}}}"#,
                "\n"
            ),
            ts = ts,
            big_user = big_user
        );
        fs::write(&file, body).unwrap();

        let db_path = dir.join("sessionMigration.sqlite");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE migration_ledger (
                source_product TEXT NOT NULL,
                source_ref TEXT NOT NULL,
                target_session_id TEXT NOT NULL,
                target_jsonl_path TEXT NOT NULL,
                imported_at INTEGER NOT NULL,
                status TEXT NOT NULL,
                emitted_line_count INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )
        .unwrap();
        // `emptyHistory` is a real Qoder Desktop status for empty sessions and must NOT suppress native turns.
        conn.execute(
            "INSERT INTO migration_ledger VALUES ('codex', 's-empty', 'sess-compact', ?1, ?2, 'emptyHistory', 0)",
            rusqlite::params![file.to_string_lossy().as_ref(), imported_at_ms],
        )
        .unwrap();
        drop(conn);

        let ledger = QoderMigrationLedger::try_load(&[db_path]).expect("try_load should succeed");
        assert!(
            ledger.entry_fingerprint(&file).is_none(),
            "emptyHistory rows must be ignored by QoderMigrationLedger"
        );

        let cutoff_date = Local::now().date_naive() - chrono::Duration::days(7);
        let records = parse_qoder_jsonl_file(&file, cutoff_date, &ledger);
        assert_eq!(records.len(), 1, "native turn must be counted");
        // After compact_boundary(postTokens=50 -> 200 bytes), estimated input should be ~50 tokens,
        // NOT ~1000 tokens from the 4000-byte pre-compaction user prompt.
        assert!(
            records[0].1.input_tokens <= 60,
            "compact_boundary must reset accumulated_context_bytes (got input_tokens={})",
            records[0].1.input_tokens
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migration_ledger_try_load_errors_on_corrupt_or_locked_db_and_ok_when_missing() {
        let dir = temp_test_dir("try-load-err");
        let missing = dir.join("does-not-exist.sqlite");
        assert!(QoderMigrationLedger::try_load(&[missing]).unwrap().is_empty());

        // DB without `migration_ledger` table -> Ok(empty)
        let empty_db = dir.join("empty.sqlite");
        {
            let conn = Connection::open(&empty_db).unwrap();
            conn.execute("CREATE TABLE unrelated (id INTEGER)", []).unwrap();
        }
        assert!(QoderMigrationLedger::try_load(&[empty_db]).unwrap().is_empty());

        // Corrupt/non-SQLite file -> Err
        let corrupt = dir.join("corrupt.sqlite");
        fs::write(&corrupt, b"not a valid sqlite file at all").unwrap();
        assert!(
            QoderMigrationLedger::try_load(&[corrupt]).is_err(),
            "corrupt SQLite migration DB must return Err, never silently default to empty"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_qoder_status_json_variants() {
        let logged_out = parse_qoder_status_json(r#"{"logged_in":false,"version":"1.2.1","allow_byok":0}"#).unwrap();
        assert!(!logged_out.logged_in);
        assert_eq!(logged_out.version.as_deref(), Some("1.2.1"));
        assert_eq!(extract_qoder_status_account(&logged_out), None);
        assert_eq!(extract_qoder_status_plan(&logged_out), None);

        let user = parse_qoder_status_json(
            r#"{"logged_in":true,"version":"1.2.1","account_type":"user","login_method":"browser","username":"alice","email":"alice@example.com","plan":"pro","allow_byok":1}"#,
        )
        .unwrap();
        assert!(user.logged_in);
        assert_eq!(extract_qoder_status_account(&user).as_deref(), Some("alice@example.com"));
        assert_eq!(extract_qoder_status_plan(&user).as_deref(), Some("Pro"));

        let legacy_trial = parse_qoder_status_json(
            r#"{"logged_in":true,"account_type":"personal_professional_trial","username":"bob","version":"1.1.105"}"#,
        )
        .unwrap();
        assert_eq!(extract_qoder_status_account(&legacy_trial).as_deref(), Some("bob"));
        assert_eq!(extract_qoder_status_plan(&legacy_trial).as_deref(), Some("Pro Trial"));

        let svc = parse_qoder_status_json(
            r#"noise line
{"logged_in":true,"account_type":"service_account","principal_id":"sa-123","org_id":"org-1","version":"1.2.1"}"#,
        )
        .unwrap();
        assert_eq!(extract_qoder_status_account(&svc).as_deref(), Some("sa-123"));
        assert_eq!(extract_qoder_status_plan(&svc).as_deref(), Some("Service Account"));
    }

    #[test]
    fn parses_qoder_usage_panel_variants() {
        let now = DateTime::parse_from_rfc3339("2026-05-05T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let global_screen = r#"
│ API quota and session token usage for the current conversation. │
│ Qoder Plan                : Pro                                 │
│ Plan Expires At           : May 19, 2026, 00:00:00 GMT+8        │
│ Plan Credits Used         : 450/2000                            │
│ Add-on Credits Used       : 100/500                             │
│ Org Resource Package      : N/A                                 │
"#;
        match parse_qoder_usage_screen(global_screen, now).unwrap() {
            QoderUsageOutcome::Quota {
                plan,
                resets_in,
                plan_credits,
                addon_credits,
                org_credits,
            } => {
                assert_eq!(plan.as_deref(), Some("Pro"));
                assert_eq!(resets_in.as_deref(), Some("13d 16h"));
                assert_eq!(plan_credits, Some((450.0, 2000.0)));
                assert_eq!(addon_credits, Some((100.0, 500.0)));
                assert_eq!(org_credits, None);
                let groups = build_qoder_quota_groups(plan_credits, addon_credits, org_credits, resets_in);
                assert_eq!(groups.len(), 2);
                assert_eq!(groups[0].name, "QODER CREDITS");
                assert!((groups[0].weekly.as_ref().unwrap().remaining_percent - 77.5).abs() < 0.01);
                assert_eq!(
                    groups[0].weekly.as_ref().unwrap().status_text,
                    "Monthly Plan Credits · 1550/2000 left"
                );
                assert_eq!(groups[1].name, "ADD-ON CREDITS");
                assert!((groups[1].weekly.as_ref().unwrap().remaining_percent - 80.0).abs() < 0.01);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        let cn_screen = r#"
│ QoderCN Plan              : Ultra                               │
│ Plan Expires At           : 2026-05-06                          │
│ Plan Credits Used         : 12.5/1000                           │
│ Add-on Credits Used       : N/A                                 │
│ Org Resource Package      : 200/1000                            │
"#;
        match parse_qoder_usage_screen(cn_screen, now).unwrap() {
            QoderUsageOutcome::Quota {
                plan,
                resets_in,
                plan_credits,
                addon_credits,
                org_credits,
            } => {
                assert_eq!(plan.as_deref(), Some("Ultra"));
                assert_eq!(resets_in.as_deref(), Some("1d 0h"));
                assert_eq!(plan_credits, Some((12.5, 1000.0)));
                assert_eq!(addon_credits, None);
                assert_eq!(org_credits, Some((200.0, 1000.0)));
                let groups = build_qoder_quota_groups(plan_credits, addon_credits, org_credits, resets_in);
                assert_eq!(groups.len(), 2);
                assert_eq!(
                    groups[0].weekly.as_ref().unwrap().status_text,
                    "Monthly Plan Credits · 987.5/1000 left"
                );
                assert_eq!(groups[1].name, "ORG RESOURCE PACKAGE");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        let exhausted_screen = r#"
│ Qoder Plan                : Pro                                 │
│ Plan Credits Used         : 2000/2000                           │
"#;
        match parse_qoder_usage_screen(exhausted_screen, now).unwrap() {
            QoderUsageOutcome::Quota { plan_credits, .. } => {
                let groups = build_qoder_quota_groups(plan_credits, None, None, None);
                assert_eq!(groups[0].weekly.as_ref().unwrap().remaining_percent, 0.0);
                assert_eq!(groups[0].weekly.as_ref().unwrap().used_percent, 100.0);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }

        let free_screen = r#"
│ Qoder Plan                : Free                                │
│ Plan Expires At           : N/A                                 │
│ Plan Credits Used         : N/A                                 │
│ Add-on Credits Used       : N/A                                 │
│ Org Resource Package      : N/A                                 │
"#;
        assert_eq!(
            parse_qoder_usage_screen(free_screen, now),
            Some(QoderUsageOutcome::NoCreditPool {
                plan: Some("Free".to_string())
            })
        );

        let ent_screen = "Usage is managed by Alibaba Enterprise Intelligence.\n";
        assert_eq!(
            parse_qoder_usage_screen(ent_screen, now),
            Some(QoderUsageOutcome::Enterprise { plan: None })
        );

        let unavailable_screen = "用量信息暂时不可用。";
        assert_eq!(
            parse_qoder_usage_screen(unavailable_screen, now),
            Some(QoderUsageOutcome::NoCreditPool { plan: None })
        );

        let err_screen = "│ Error: Failed to load data │";
        assert_eq!(
            parse_qoder_usage_screen(err_screen, now),
            Some(QoderUsageOutcome::Error("Qoder CLI error: Failed to load data".to_string()))
        );
    }

    #[cfg(unix)]
    #[test]
    fn multi_candidate_prefers_logged_in_cli_and_handles_logged_out_gracefully() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_test_dir("multi-cand");
        let logged_out_bin = dir.join("qodercli");
        fs::write(
            &logged_out_bin,
            "#!/bin/sh\nif [ \"$1\" = \"status\" ]; then\n  echo '{\"logged_in\":false,\"version\":\"1.2.1\",\"allow_byok\":0}'\n  exit 0\nfi\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&logged_out_bin, fs::Permissions::from_mode(0o755)).unwrap();

        let logged_in_bin = dir.join("qoderclicn");
        fs::write(
            &logged_in_bin,
            r#"#!/bin/sh
if [ "$1" = "status" ]; then
  echo '{"logged_in":true,"version":"1.2.1","account_type":"user","username":"cn-user","plan":"pro"}'
  exit 0
fi
printf '\033[2J\033[H'
printf 'Tips for getting started\r\n'
IFS= read -r _cmd
printf '\r\n│ QoderCN Plan              : Pro                         │\r\n'
printf '│ Plan Expires At           : N/A                         │\r\n'
printf '│ Plan Credits Used         : 500/2000                    │\r\n'
printf '│ Add-on Credits Used       : 50/200                      │\r\n'
printf '│ Org Resource Package      : N/A                         │\r\n'
sleep 5
"#,
        )
        .unwrap();
        fs::set_permissions(&logged_in_bin, fs::Permissions::from_mode(0o755)).unwrap();

        // Only logged-out binary -> degrades gracefully to Local Token Mode (no error).
        let snap_out =
            fetch_qoder_quota_from_candidates(&[logged_out_bin.clone()], false, Duration::from_secs(6))
                .expect("logged-out CLI should succeed in local mode");
        assert_eq!(snap_out.source, QODER_LOCAL_SOURCE);
        assert_eq!(snap_out.cli_version.as_deref(), Some("1.2.1"));
        assert!(snap_out.groups.is_empty());

        // Unauthenticated qodercli + authenticated qoderclicn -> picks qoderclicn & parses Credits!
        let snap_in = fetch_qoder_quota_from_candidates(
            &[logged_out_bin, logged_in_bin.clone()],
            false,
            Duration::from_secs(12),
        )
        .expect("should pick authenticated qoderclicn and parse /usage");
        assert_eq!(snap_in.source, QODER_OFFICIAL_SOURCE);
        assert_eq!(snap_in.agy_binary, logged_in_bin.to_string_lossy());
        assert_eq!(snap_in.account.as_deref(), Some("cn-user"));
        assert_eq!(snap_in.plan.as_deref(), Some("Pro"));
        assert_eq!(snap_in.groups.len(), 2);
        assert!((snap_in.groups[0].weekly.as_ref().unwrap().remaining_percent - 75.0).abs() < 0.01);
        assert!((snap_in.groups[1].weekly.as_ref().unwrap().remaining_percent - 75.0).abs() < 0.01);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "runs against real local `qodercli` / `qoderclicn` CLIs"]
    fn live_smoke_fetch_qoder_cli() {
        let snap = fetch_qoder_quota(None, Duration::from_secs(20)).expect("live qoder probe");
        println!("QODER LIVE SNAPSHOT: {snap:#?}");
        assert_eq!(snap.provider, "qoder");
        assert!(snap.cli_version.is_some(), "expected detected CLI version");
    }
}
