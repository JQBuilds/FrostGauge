//! DeepSeek Harness. Only the unmodified official CLI queries the account.
//! Session analytics are independent of login and use the default JSONL store.
use crate::node_cli;
use crate::pty_quota::{AccountBalance, QuotaSnapshot};
use crate::storage::PROVIDER_DSH;
use crate::token_usage::{pretty_model_name, TokenTotals, UsageEvent};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub const LOCAL_SOURCE: &str = "official_dsh_cli_local";
const ACCOUNT_FILE: &str = ".credentials.yaml";

fn home() -> Option<PathBuf> {
    std::env::var("DSH_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| crate::codebuddy_quota::expand_tilde(&s))
        .or_else(|| dirs::home_dir().map(|p| p.join(".dsh")))
}

pub fn sessions_dir() -> Option<PathBuf> {
    home().map(|p| p.join("sessions"))
}

pub fn find_dsh_binary(custom: Option<&str>) -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    if custom.is_none_or(|s| s.trim().is_empty()) {
        // Desktop ships a self-contained CLI even before the optional PATH link is installed.
        let bundled =
            Path::new("/Applications/DeepSeek Harness.app/Contents/Resources/runtime/cli/bin/dsh");
        if crate::codebuddy_quota::is_executable_file(bundled) {
            return Ok(bundled.to_owned());
        }
    }
    node_cli::find_binary("dsh", custom)
}

// credentials-local can migrate a document or expire a login during startup.
// Its writeFileAtomic contract replaces the *directory entry* by rename.
// Link only the file into a private disposable home: lock, temporary file and
// replacement all stay there, even if the account service rejects the issuer.
// VibeBar never opens or copies the document. Never fall back to the real home.
fn link_account_file(home: &Path, dir: &Path) -> io::Result<()> {
    let source = std::path::absolute(home.join(ACCOUNT_FILE))?;
    let target = dir.join(ACCOUNT_FILE);
    match fs::metadata(&source) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(io::Error::other("Invalid Harness account file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(source, target);
    #[cfg(windows)]
    // Creating a symlink can require Developer Mode. A same-volume file link
    // has the same atomic replacement semantics on NTFS.
    return std::os::windows::fs::symlink_file(&source, &target)
        .or_else(|_| fs::hard_link(source, target));
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::other("Cannot isolate Harness account"))
}

// No built-in balance subcommand. Load only the official services and the
// one-shot getBalance consumer. The CLI defaults to the disposable DSH_HOME.
fn write_profile(dir: &Path, home: &Path, legacy: bool) -> io::Result<()> {
    link_account_file(home, dir)?;
    let profile = dir.join("profiles/vibebar");
    fs::create_dir_all(&profile)?;
    fs::write(
        profile.join("package.json"),
        r#"{"name":"vibebar","private":true,"dsh":{"profile":{"bundles":[]}}}"#,
    )?;
    let plugin = profile.join("balance.mjs");
    fs::write(&plugin, include_str!("dsh_balance.mjs"))?;
    let entry = serde_json::to_string(&plugin)?;
    let suffix = if legacy { "-platform" } else { "" };
    fs::write(
        profile.join("cordis.patch.yml"),
        format!(
            r#"- insert:
    - name: '@deepseek-ai/dsh-credentials-local'
      config:
        watch: false
    - name: '@deepseek-ai/dsh-authorization'
    - name: '@deepseek-ai/dsh-deepseek-account{suffix}'
    - name: {entry}
"#
        ),
    )
}

fn parse_balance(out: &str) -> Result<Option<AccountBalance>, String> {
    let failed = "DeepSeek Harness balance unavailable. Retry or update dsh.";
    let line = out
        .lines()
        .find_map(|l| l.strip_prefix("VIBEBAR_DSH="))
        .ok_or(failed)?;
    let value: serde_json::Value = serde_json::from_str(line).map_err(|_| failed)?;
    match value["status"].as_str() {
        Some("signed-out") => return Ok(None),
        Some("ready") => {}
        _ => return Err(failed.into()),
    }
    let balance: AccountBalance = serde_json::from_value(value).map_err(|_| failed)?;
    // The platform also returns ready for an account with no wallets yet.
    if !balance.recharge.iter().chain(&balance.bonus).all(|w| {
        matches!(w.currency.as_str(), "CNY" | "USD")
            && w.balance.len() <= 80
            && w.balance.parse::<f64>().is_ok_and(f64::is_finite)
    }) {
        return Err(failed.into());
    }
    Ok(Some(balance))
}

pub fn fetch_dsh_quota(custom: Option<&str>, timeout: Duration) -> Result<QuotaSnapshot, String> {
    let original = home().ok_or("Cannot locate DeepSeek Harness home.")?;
    fetch_from_home(custom, timeout, &original)
}

fn fetch_from_home(
    custom: Option<&str>,
    timeout: Duration,
    original: &Path,
) -> Result<QuotaSnapshot, String> {
    let mut snapshot = QuotaSnapshot {
        provider: PROVIDER_DSH.into(),
        source: LOCAL_SOURCE.into(),
        agy_binary: String::new(),
        cli_version: None,
        account: None,
        balance: None,
        plan: None,
        fetched_at: Utc::now().to_rfc3339(),
        cached: false,
        groups: vec![],
    };
    let binary = match find_dsh_binary(custom) {
        Ok(path) => path,
        Err(_) if custom.is_none() && original.join("sessions").is_dir() => return Ok(snapshot),
        Err(e) => return Err(e),
    };
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let temp = builder
        .prefix("vibebar-dsh-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let proxy = crate::cli_proxy::resolve_cli_proxy_plan();
    let start = Instant::now();
    let run = |args: &[&str], version: &str, limit: Duration| {
        node_cli::run("dsh", &binary, args, limit, &proxy, |cmd| {
            cmd.current_dir(temp.path())
                .env("DSH_HOME", temp.path())
                .env("VIBEBAR_DSH_VERSION", version);
        })
    };
    let (code, stdout, _) = run(&["--version"], "", timeout.min(Duration::from_secs(5)))?;
    let version = stdout.trim().trim_start_matches('v');
    if code != 0 || semver::Version::parse(version).is_err() {
        return Err("Cannot identify the official DeepSeek Harness CLI (dsh).".into());
    }
    write_profile(temp.path(), original, version.starts_with("0.1."))
        .map_err(|_| "Cannot isolate the DeepSeek Harness account for balance lookup.")?;
    let (code, out, _) = run(
        &["--profile", "vibebar"],
        version,
        timeout.saturating_sub(start.elapsed()),
    )?;
    if code != 0 {
        return Err("DeepSeek Harness account service unavailable. Check your dsh version.".into());
    }
    snapshot.cli_version = Some(version.to_owned());
    snapshot.agy_binary = binary.to_string_lossy().into_owned();
    snapshot.balance = parse_balance(&out)?;
    if snapshot.balance.is_some() {
        snapshot.source = "official_dsh_cli".into();
        snapshot.plan = Some("API Balance".into());
    }
    snapshot.fetched_at = Utc::now().to_rfc3339();
    Ok(snapshot)
}

fn generation(name: &str) -> Option<u32> {
    let base = name
        .strip_suffix(".zstd")
        .unwrap_or(name)
        .strip_suffix(".jsonl")?;
    if base == "session" {
        return Some(0);
    }
    let n = base.strip_prefix("session.v")?;
    if n.starts_with('0') || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

fn directories(root: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
}

/// One current artifact per project/session. Migration keeps older generations
/// beside it. Select the highest canonical generation *before* filtering on mtime.
pub fn candidates(root: &Path, cutoff: SystemTime) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for project in directories(root) {
        for dir in directories(&project) {
            let newest = fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let version = generation(e.file_name().to_str()?)?;
                    e.file_type().ok()?.is_file().then(|| (version, e.path()))
                })
                .max();
            if let Some((_, path)) = newest {
                if fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t >= cutoff)
                {
                    paths.push(path);
                }
            }
        }
    }
    paths.sort_unstable();
    paths
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sample {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    cache_write_tokens: Option<u64>,
    #[serde(default)]
    reasoning_tokens: u64,
}

impl Sample {
    fn totals(&self) -> Option<TokenTotals> {
        // DSH token-meter uses disjoint prompt buckets. Reasoning is already
        // included in outputTokens. VibeBar reports it in its own bucket.
        let input_tokens = self
            .input_tokens
            .checked_add(self.cache_write_tokens.unwrap_or(0))?;
        let cached_input_tokens = self.cache_read_tokens.unwrap_or(0);
        let known = input_tokens
            .checked_add(cached_input_tokens)?
            .checked_add(self.output_tokens)?;
        // Harness allows a precise total with incomplete cache details. Keep
        // that total without inventing a cache hit or write for the difference.
        let total_tokens = self.total_tokens.unwrap_or(known);
        if !(1..=1_000_000_000).contains(&total_tokens)
            || total_tokens < known
            || (self.cache_read_tokens.is_some()
                && self.cache_write_tokens.is_some()
                && total_tokens != known)
        {
            return None;
        }
        Some(TokenTotals {
            input_tokens,
            cached_input_tokens,
            output_tokens: self.output_tokens.checked_sub(self.reasoning_tokens)?,
            reasoning_tokens: self.reasoning_tokens,
            total_tokens,
            turns: 1,
        })
    }
}

// Deserialize metadata only. Text, reasoning, tool arguments and results never
// enter the index or IPC payload.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Data {
    model: Option<String>,
    compaction_id: Option<String>,
    llm_stream_call: Option<bool>,
    inherited: bool,
    message: Option<Message>,
    usage: Option<Sample>,
    stream: Vec<StreamRecord>,
    turn: Option<u64>,
    step: Option<u64>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    source: Option<Route>,
}

#[derive(Deserialize)]
struct Route {
    model: Option<String>,
}

#[derive(Deserialize)]
struct StreamRecord {
    chunk: Option<Chunk>,
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(rename = "type")]
    kind: String,
    usage: Option<Sample>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    time: i64,
    seq: Option<u64>,
    data: Data,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyHeader {
    seed_length: Option<u64>,
}

pub struct Turn {
    pub id: String,
    pub cache_writes: Option<u64>,
    pub has_cache_read: bool,
    pub ts_ms: i64,
    pub start_ms: Option<i64>,
    pub event: UsageEvent,
}

#[derive(Default)]
pub struct ParsedSession {
    pub turns: Vec<Turn>,
    // Keep inherited requests for cross-file deduplication when the parent
    // has been removed. Only local activity counts towards active sessions.
    inherited_count: usize,
}

impl ParsedSession {
    pub fn latest_own_date(&self) -> Option<NaiveDate> {
        self.turns
            .iter()
            .skip(self.inherited_count)
            .map(|t| t.event.local_date)
            .max()
    }
}

pub fn parse_file(path: &Path) -> ParsedSession {
    try_parse_file(path).unwrap_or_default()
}

pub(crate) fn try_parse_file(path: &Path) -> io::Result<ParsedSession> {
    let file = File::open(path)?;
    if path.extension().is_some_and(|ext| ext == "zstd") {
        let reader = zstd::stream::read::Decoder::new(file)?;
        parse_session(BufReader::new(reader))
    } else {
        parse_session(BufReader::new(file))
    }
}

#[cfg(test)]
fn parse(reader: impl BufRead) -> ParsedSession {
    parse_session(reader).unwrap()
}

fn parse_session(mut reader: impl BufRead) -> io::Result<ParsedSession> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut line = Vec::new();
    let mut turns = Vec::new();
    let mut model = String::new();
    let mut last: Option<((u64, u64), usize)> = None;
    let mut step_start = None;
    let mut inherited_count = 0;
    let mut legacy_cut = None;
    let mut first_line = true;
    loop {
        line.clear();
        match reader.by_ref().take(LIMIT).read_until(b'\n', &mut line)? {
            0 => break,
            n if n as u64 == LIMIT && !line.ends_with(b"\n") => {
                reader.skip_until(b'\n')?;
                continue;
            }
            _ => {}
        }
        if first_line {
            first_line = false;
            // Older formats put the inherited event count in the header.
            legacy_cut = serde_json::from_slice::<LegacyHeader>(&line)
                .ok()
                .and_then(|h| h.seed_length);
        }
        // Skip the many legacy streaming rows and tool payloads cheaply.
        const TYPE_PREFIX: &[u8] = br#"{"type":""#;
        if line.starts_with(TYPE_PREFIX)
            && ![
                b"assistant/message".as_slice(),
                b"assistant/attempt",
                b"compaction/summary",
                b"session/end-seed",
                b"request/context",
                b"step/start",
                b"llm/retry-started",
            ]
            .iter()
            .any(|k| line[TYPE_PREFIX.len()..].starts_with(k))
        {
            continue;
        }
        let Ok(Event {
            kind,
            time,
            seq,
            data,
        }) = serde_json::from_slice::<Event>(&line)
        else {
            continue;
        };
        let slot = data.turn.zip(data.step);
        match kind.as_str() {
            "request/context" => {
                model = data.model.unwrap_or_default();
                continue;
            }
            "step/start" => {
                step_start = slot.map(|key| (key, time));
                continue;
            }
            "llm/retry-started" => {
                // A step may span several attempts and retry delays. Never
                // present that whole interval as the final request latency.
                step_start = None;
                if last.map(|(key, _)| key) == slot {
                    last = None;
                }
                continue;
            }
            "session/end-seed" => {
                if data.inherited {
                    inherited_count = turns.len();
                }
                last = None;
                step_start = None;
                continue;
            }
            // Older logs can omit both llmStreamCall and compactionId. Only
            // actual usage qualifies, never shadowedTokenCount or text length.
            "compaction/summary" if data.llm_stream_call != Some(false) && data.usage.is_some() => {
            }
            "assistant/message" | "assistant/attempt" => {}
            _ => continue,
        }
        let summary = kind == "compaction/summary";
        let sample = data.usage.or_else(|| {
            data.stream
                .into_iter()
                .rev()
                .filter_map(|r| r.chunk)
                .find(|c| c.kind == "usage")?
                .usage
        });
        let Some(sample) = sample else {
            continue;
        };
        let Some(totals) = sample.totals() else {
            continue;
        };
        let Some(date) = DateTime::from_timestamp_millis(time) else {
            continue;
        };
        let route = data
            .message
            .as_ref()
            .and_then(|m| m.source.as_ref())
            .and_then(|s| s.model.as_deref())
            .or(data.model.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&model);
        let route = pretty_model_name(if route.is_empty() {
            "dsh-unknown"
        } else {
            route
        });
        let id = if summary {
            data.compaction_id
                .filter(|id| !id.is_empty())
                .map(|id| format!("summary:{id}"))
                .unwrap_or_else(|| format!("summary:{time}:{route}:{}", totals.total_tokens))
        } else {
            data.message
                .and_then(|m| m.id)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    format!("attempt:{time}:{slot:?}:{route}:{}", totals.total_tokens)
                })
        };
        let turn = Turn {
            id,
            // A reported total is checked against the buckets again before pricing.
            // Otherwise keep the write count only if the read split is also known.
            cache_writes: (sample.total_tokens.is_some()
                || (sample.cache_read_tokens.is_some() && sample.cache_write_tokens.is_some()))
            .then_some(sample.cache_write_tokens.unwrap_or(0)),
            has_cache_read: sample.cache_read_tokens.is_some(),
            ts_ms: time,
            start_ms: step_start
                .filter(|(key, _)| !summary && Some(*key) == slot)
                .map(|(_, start)| start),
            event: UsageEvent {
                local_date: date.with_timezone(&Local).date_naive(),
                source: PROVIDER_DSH,
                model: route,
                totals,
            },
        };
        // A summary is a separate model call. It cannot close or replace
        // the assistant's pending attempt, even in the middle of a retry.
        if !summary {
            if let Some((key, i)) = last {
                if Some(key) == slot {
                    turns[i] = turn;
                    continue;
                }
            }
            last = slot.map(|key| (key, turns.len()));
        }
        turns.push(turn);
        if seq.zip(legacy_cut).is_some_and(|(n, cut)| n < cut) {
            inherited_count = turns.len();
        }
    }
    Ok(ParsedSession {
        turns,
        inherited_count,
    })
}

pub fn scan_local_usage(cutoff_date: NaiveDate, cutoff: SystemTime) -> (u64, Vec<UsageEvent>) {
    let Some(root) = sessions_dir() else {
        return (0, vec![]);
    };
    scan_sessions(&root, cutoff_date, cutoff)
}

fn scan_sessions(
    root: &Path,
    cutoff_date: NaiveDate,
    cutoff: SystemTime,
) -> (u64, Vec<UsageEvent>) {
    let mut seen = HashSet::new();
    let mut events = Vec::new();
    let mut sessions = 0;
    for path in candidates(root, cutoff) {
        let session = parse_file(&path);
        sessions += u64::from(session.latest_own_date().is_some_and(|d| d >= cutoff_date));
        for turn in session.turns {
            if turn.event.local_date >= cutoff_date && seen.insert(turn.id) {
                events.push(turn.event);
            }
        }
    }
    (sessions, events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_replacement_stays_inside_the_probe_home() {
        let original = tempfile::tempdir().unwrap();
        let probe = tempfile::tempdir().unwrap();
        let source = original.path().join(ACCOUNT_FILE);
        fs::write(&source, "fixture").unwrap();
        write_profile(probe.path(), original.path(), false).unwrap();
        let isolated = probe.path().join(ACCOUNT_FILE);
        assert!(isolated.is_file());
        let config =
            fs::read_to_string(probe.path().join("profiles/vibebar/cordis.patch.yml")).unwrap();
        assert!(!config.contains("dshHome") && !config.contains("VIBEBAR_DSH_HOME"));

        // Model the official CLI's atomic replacement on issuer mismatch.
        let next = probe.path().join("next");
        fs::write(&next, "signed out").unwrap();
        fs::rename(next, isolated).unwrap();
        assert_eq!(fs::read_to_string(source).unwrap(), "fixture");
    }

    #[test]
    #[ignore = "requires an installed official dsh, uses a disposable synthetic login"]
    fn live_dsh_private_issuer_preserves_original_login() {
        let original = tempfile::tempdir().unwrap();
        let path = original.path().join(ACCOUNT_FILE);
        let fixture = "version: 1\nrecords:\n  deepseek-account-platform/default:\n    kind: grant\n    payload:\n      version: 1\n      token: fixture-only\n      issuer: https://review.invalid\n";
        fs::write(&path, fixture).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let snap = fetch_from_home(None, Duration::from_secs(22), original.path()).unwrap();
        assert_eq!(snap.source, LOCAL_SOURCE);
        assert!(snap.balance.is_none());
        assert_eq!(fs::read_to_string(path).unwrap(), fixture);
        assert_eq!(fs::read_dir(original.path()).unwrap().count(), 1);
    }

    #[test]
    fn uses_exact_total_with_incomplete_cache_details_and_rejects_contradictions() {
        let session = parse(concat!(
            r#"{"type":"assistant/message","time":1000,"data":{"turn":1,"step":1,"usage":{"inputTokens":100,"outputTokens":20,"totalTokens":175,"cacheReadTokens":50,"cacheWriteTokens":5,"reasoningTokens":2}}}"#, "\n",
            r#"{"type":"assistant/message","time":1100,"data":{"turn":1,"step":2,"usage":{"inputTokens":100,"outputTokens":20,"totalTokens":170}}}"#, "\n",
            r#"{"type":"assistant/message","time":1200,"data":{"usage":{"inputTokens":100,"outputTokens":20,"totalTokens":119}}}"#, "\n",
            r#"{"type":"assistant/message","time":1300,"data":{"usage":{"inputTokens":100,"outputTokens":20,"totalTokens":171,"cacheReadTokens":50,"cacheWriteTokens":0}}}"#,
        ).as_bytes());
        assert_eq!(session.turns.len(), 2);
        let mut totals = TokenTotals::default();
        for t in session.turns {
            totals.add(&t.event.totals);
        }
        assert_eq!(totals.total_tokens, 345);
        assert_eq!(totals.cached_input_tokens, 50);
        assert_eq!(totals.input_tokens, 205);
    }

    #[test]
    fn summary_is_independent_of_assistant_settlement_and_shadow_estimates() {
        let session = parse(concat!(
            r#"{"type":"step/start","time":500,"data":{"turn":1,"step":1}}"#, "\n",
            r#"{"type":"assistant/attempt","time":700,"data":{"turn":1,"step":1,"usage":{"inputTokens":15,"outputTokens":5}}}"#, "\n",
            r#"{"type":"compaction/summary","time":800,"data":{"llmStreamCall":true,"compactionId":"sum-1","model":"summary-model","usage":{"inputTokens":80000,"outputTokens":500},"shadowedTokenCount":66000}}"#, "\n",
            r#"{"type":"compaction/summary","time":900,"data":{"compactionId":"sum-2","shadowedTokenCount":70000}}"#, "\n",
            r#"{"type":"assistant/message","time":1000,"data":{"turn":1,"step":1,"usage":{"inputTokens":155,"outputTokens":20}}}"#,
        ).as_bytes());
        assert_eq!(session.turns.len(), 2);
        assert_eq!(session.turns[0].event.totals.total_tokens, 175);
        assert_eq!(session.turns[0].start_ms, Some(500));
        let summary = &session.turns[1];
        assert_eq!(summary.event.totals.total_tokens, 80500);
        assert_eq!(summary.id, "summary:sum-1");
        assert_eq!(summary.event.model, "summary-model");
        assert_eq!(summary.start_ms, None);
    }

    #[test]
    fn legacy_seed_and_nested_forks_do_not_create_local_activity() {
        let row = r#"{"type":"assistant/message","seq":1,"time":1000,"data":{"message":{"id":"inherited"},"usage":{"inputTokens":15,"outputTokens":5}}}"#;
        let marker = r#"{"type":"session/end-seed","time":2000,"data":{"inherited":true}}"#;
        let legacy = parse(format!("{{\"type\":\"session\",\"seedLength\":2}}\n{row}").as_bytes());
        assert_eq!(legacy.latest_own_date(), None);
        assert_eq!(legacy.turns.len(), 1);
        let nested = parse(format!("{row}\n{marker}\n{row}\n{marker}").as_bytes());
        assert_eq!(nested.latest_own_date(), None);
        assert_eq!(nested.turns.len(), 2);
    }

    #[test]
    fn direct_and_indexed_scans_count_forks_independently_of_directory_order() {
        use crate::token_index::{ScanRoots, TokenIndexManager};
        let time = Utc::now().timestamp_millis() - 1000;
        let shared = serde_json::json!({
            "type": "assistant/message", "time": time,
            "data": {"message":{"id":"shared"}, "usage":{"inputTokens":80,"outputTokens":20}}
        });
        let marker = serde_json::json!({
            "type":"session/end-seed","time":time,"data":{"inherited":true}
        });
        let own = serde_json::json!({
            "type":"assistant/message","time":time,
            "data":{"message":{"id":"fork"}, "usage":{"inputTokens":80,"outputTokens":20}}
        });
        for (parent, child) in [("a", "b"), ("b", "a")] {
            let home = tempfile::tempdir().unwrap();
            let root = home.path().join(".dsh/sessions");
            for (id, log) in [
                (parent, format!("{shared}\n")),
                (child, format!("{shared}\n{marker}\n{own}\n")),
                ("seed-only", format!("{shared}\n{marker}\n")),
            ] {
                let dir = root.join("project").join(id);
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("session.v4.jsonl"), log).unwrap();
            }
            let (count, events) = scan_sessions(&root, NaiveDate::MIN, SystemTime::UNIX_EPOCH);
            assert_eq!((count, events.len()), (2, 2));
            let index = TokenIndexManager::with_config(
                home.path().join("index.zst"),
                Some(ScanRoots::under_home(home.path())),
                Duration::ZERO,
            );
            let (report, _) = index.local_token_usage(Some("dsh"), true);
            assert_eq!(report.dsh_sessions, 2);
            assert_eq!(report.last_7d.dsh.total_tokens, 200);
        }
    }

    #[test]
    fn balance_keeps_wallets_separate_and_rejects_incomplete_responses() {
        let parsed = parse_balance(concat!(
            "other output\n",
            r#"VIBEBAR_DSH={"status":"ready","recharge":[{"currency":"CNY","balance":"0E-16"},{"currency":"USD","balance":"1.23"}],"bonus":[{"currency":"CNY","balance":"5.0000000000000000"}]}"#
        )).unwrap().unwrap();
        assert_eq!(parsed.recharge[0].balance, "0E-16");
        assert_eq!(parsed.recharge[1].currency, "USD");
        assert_eq!(parsed.bonus[0].balance, "5.0000000000000000");
        assert_eq!(
            parse_balance(r#"VIBEBAR_DSH={"status":"signed-out"}"#).unwrap(),
            None
        );
        let empty = parse_balance(r#"VIBEBAR_DSH={"status":"ready","recharge":[],"bonus":[]}"#)
            .unwrap()
            .unwrap();
        assert!(empty.recharge.is_empty() && empty.bonus.is_empty());
        for invalid in [
            r#"{"status":"failed"}"#,
            r#"{"status":"ready","recharge":[{"currency":"CNY","balance":"NaN"}],"bonus":[]}"#,
            r#"{"status":"ready","recharge":[{"currency":"CNY","balance":"1"}]}"#,
        ] {
            assert!(parse_balance(&format!("VIBEBAR_DSH={invalid}")).is_err());
        }
    }

    #[test]
    fn follows_token_meter_replacements_retries_and_cache_buckets() {
        let events = concat!(
            r#"{"type":"request/context","time":1000,"data":{"model":"deepseek-flash"}}"#,
            "\n",
            r#"{"type":"step/start","time":1020,"data":{"turn":1,"step":1}}"#,
            "\n",
            r#"{"type":"assistant/chunk","time":1050,"data":{"usage":{"inputTokens":300,"outputTokens":600}}}"#,
            "\n",
            r#"{"type":"assistant/attempt","time":1100,"data":{"turn":1,"step":1,"stream":[{"type":"chunk","chunk":{"type":"usage","usage":{"inputTokens":80,"outputTokens":2}}},{"type":"chunk","chunk":{"type":"usage","usage":{"inputTokens":90,"outputTokens":4}}}]}}"#,
            "\n",
            r#"{"type":"llm/retry-started","time":1120,"data":{"turn":1,"step":1}}"#,
            "\n",
            r#"{"type":"assistant/attempt","time":1200,"data":{"turn":1,"step":1,"stream":[{"type":"chunk","chunk":{"type":"usage","usage":{"inputTokens":99,"outputTokens":1}}}]}}"#,
            "\n",
            r#"{"type":"assistant/message","time":1300,"data":{"turn":1,"step":1,"message":{"id":"abc","source":{"model":"deepseek-pro"}},"usage":{"inputTokens":12,"cacheReadTokens":50,"cacheWriteTokens":8,"outputTokens":20,"reasoningTokens":7,"totalTokens":90}}}"#,
            "\n",
            r#"{"type":"compaction/summary","time":1400,"data":{"usage":{"inputTokens":500,"outputTokens":300}}}"#,
            "\n",
            r#"{"type":"assistant/message","time":1500,"data":{"usage":{"inputTokens":100,"outputTokens":1,"reasoningTokens":3}}}"#,
            "\n",
            r#"{"type":"assistant/message","time":"#,
        );
        let turns = parse(events.as_bytes()).turns;
        assert_eq!(turns.len(), 3);
        assert_eq!(turns[2].event.totals.total_tokens, 800);
        assert!(turns[2].id.starts_with("summary:"));
        assert_eq!(turns[0].event.model, "deepseek-flash");
        assert_eq!(turns[0].event.totals.total_tokens, 94);
        assert_eq!(turns[1].event.model, "deepseek-pro");
        assert_eq!(turns[1].id, "abc");
        assert_eq!(turns[1].start_ms, None);
        assert_eq!(
            turns[1].event.totals,
            TokenTotals {
                input_tokens: 20,
                cached_input_tokens: 50,
                output_tokens: 13,
                reasoning_tokens: 7,
                total_tokens: 90,
                turns: 1,
            }
        );
    }

    #[test]
    #[ignore = "requires local Harness sessions and a signed-in official dsh"]
    fn live_dsh_balance_and_sessions() {
        let snap = fetch_dsh_quota(None, Duration::from_secs(22)).unwrap();
        assert!(snap.balance.is_some());
        let today = Local::now().date_naive();
        let (sessions, events) = scan_local_usage(
            today - chrono::Duration::days(29),
            SystemTime::now() - Duration::from_secs(31 * 86400),
        );
        println!("Harness sessions in 30 days: {sessions}");
        for days in [1, 7, 30] {
            let summary = crate::token_usage::aggregate_range(&events, today, days);
            println!("DSH {days}d: {:?}", summary.dsh);
            assert_eq!(summary.dsh, summary.totals);
        }
        assert!(!events.is_empty());
        let temp = tempfile::tempdir().unwrap();
        let index = crate::token_index::TokenIndexManager::with_config(
            temp.path().join("index.zst"),
            None,
            Duration::ZERO,
        );
        let (report, _) = index.local_token_usage(Some("dsh"), true);
        assert_eq!(report.dsh_sessions, sessions);
        assert_eq!(
            report.last_30d.dsh,
            crate::token_usage::aggregate_range(&events, today, 30).totals
        );
    }
}
