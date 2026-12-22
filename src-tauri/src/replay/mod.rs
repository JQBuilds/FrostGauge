//! Read-only, on-demand calendar year replay. Only statistics cross IPC.
mod pricing;
mod stories;

use crate::{
    storage::ALL_PROVIDERS,
    token_index::{RequestDetail, TokenIndexManager},
    token_usage::TokenTotals,
};
use chrono::{Datelike, Local, NaiveDate};
use serde::{Serialize, Serializer};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::State;

pub(super) fn decimal<T: ToString, S: Serializer>(n: &T, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(&n.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    year: i32,
    through: NaiveDate,
    first: Option<NaiveDate>,
    last: Option<NaiveDate>,
    pub active_days: usize,
    pub totals: TokenTotals,
    #[serde(serialize_with = "decimal")]
    exact_tokens: u64,
    months: [u64; 12],
    peak: Option<(NaiveDate, u64)>,
    sources: Vec<Source>,
    models: Vec<RankedModel>,
    rate_date: &'static str,
    estimate: pricing::Estimate,
    moments: stories::Moments,
    incomplete: bool,
    read_issues: Vec<ReadIssue>,
}

#[derive(Serialize, Copy, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReadProblem {
    UsageFile,
    Discovery,
    StoryFile,
    StoryLine,
}

#[derive(Serialize)]
struct ReadIssue {
    source: &'static str,
    kind: ReadProblem,
    count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    id: &'static str,
    active_days: usize,
    tokens: u64,
}

#[derive(Serialize)]
struct RankedModel {
    model: String,
    source: &'static str,
    #[serde(serialize_with = "decimal")]
    tokens: u64,
    rank: usize,
}

// Antigravity stores display labels in the tier field. Only collapse known
// reasoning levels for exact models. Never turn arbitrary text into a model ID.
fn antigravity_id(label: &str) -> Option<&'static str> {
    let model = match label.rsplit_once(" (") {
        Some((name, "low)" | "medium)" | "high)" | "xhigh)" | "max)")) => name,
        _ => match label.rsplit_once('-') {
            Some((name, "low" | "medium" | "high" | "xhigh" | "max")) => name,
            _ => label,
        },
    };
    Some(match model {
        "gemini 4 neon" | "gemini-4-neon" => "gemini-4-neon",
        "gemini 4 carbon" | "gemini-4-carbon" => "gemini-4-carbon",
        "gemini 4 argon" | "gemini-4-argon" => "gemini-4-argon",
        "gemini 4 hydrogen" | "gemini-4-hydrogen" => "gemini-4-hydrogen",
        "gemini 3.8 flash"
        | "gemini-3.8-flash"
        | "gemini-3.8-flash-n"
        | "gemini-3.8-flash-tiered" => "gemini-3.8-flash",
        "claude-opus-4-6-thinking" => "claude-opus-4-6",
        "claude opus 5.5" => "claude-opus-5-5",
        "claude sonnet 5.5" => "claude-sonnet-5-5",
        _ => return None,
    })
}

// Only display model identifiers. Keep paths, unlabelled usage and provider
// placeholders in annual totals, never promote them to the winning model.
fn model_id(source: &str, raw: &str) -> Option<String> {
    let raw = raw.trim().to_ascii_lowercase();
    if source == "antigravity" {
        if let Some(name) = antigravity_id(&raw) {
            return Some(name.into());
        }
    }
    // Kimi Code also uses short IDs in Claude Code responses. Never infer
    // their vendor from a suffix or from an unrelated provider's namespace.
    // https://www.kimi.com/code/docs/en/kimi-code/models
    let kimi = raw.starts_with("kimi-code/")
        || (matches!(source, "kimi" | "claude") && !raw.contains('/'));
    let id = match raw.split_once('/') {
        Some((
            "openai" | "anthropic" | "google" | "models" | "kimi-code" | "xai" | "deepseek"
            | "deepseek-ai" | "minimax" | "qwen" | "openrouter",
            id,
        )) => id,
        Some(("moonshotai", id @ ("kimi-k3" | "kimi-k3.1-pro" | "kimi-k3.1-pro-highspeed"))) => id,
        Some(("stepfun", id @ ("step-5-preview" | "step-5"))) => id,
        Some(("tencent", id @ ("hy4" | "hy4-preview" | "hy4-flash-free"))) => id,
        Some(("opencode-go", id)) => id,
        Some(("opencode", id)) => id,
        Some(("devin", id)) if id.starts_with("claude-") => id,
        Some(_) => return None,
        None => &raw,
    };
    let id = match id {
        "claude-opus-5.5" => "claude-opus-5-5",
        "claude-sonnet-5.5" => "claude-sonnet-5-5",
        "k3" | "k3[1m]" if kimi => "kimi-k3",
        "k3-256k" if kimi => "kimi-k3-256k",
        "k3.1-pro" | "k3.1-pro[1m]" if kimi => "kimi-k3.1-pro",
        "k3.1-pro-highspeed" | "k3.1-pro-highspeed[1m]" if kimi => "kimi-k3.1-pro-highspeed",
        // https://platform.qianwenai.com/docs/resources/evaluation-model-local-agent
        "qwen4.0-max-preview" | "qwen-latest-series-invite-1102" => "qwen4-max-preview",
        "qwen4-35b-a3b[1m]" if source == "claude" => "qwen4-35b-a3b",
        "glm-x-preview[1m]" if source == "claude" => "glm-x-preview",
        _ => id,
    };
    if id.is_empty()
        || id.len() > 80
        || id.starts_with("model_placeholder_")
        || id.ends_with("-unknown")
        || id.starts_with("sk-")
        || id.starts_with("xai-")
        || matches!(
            id,
            "unknown" | "default" | "auto" | "other" | "gemini" | "claude-code" | "kimi-code"
        )
        || ALL_PROVIDERS.contains(&id)
        || !id.as_bytes()[0].is_ascii_alphanumeric()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:[]".contains(&b))
    {
        return None;
    }
    Some(id.to_owned())
}

fn rank_models(counts: BTreeMap<String, BTreeMap<&'static str, u64>>) -> Vec<RankedModel> {
    let mut models: Vec<_> = counts
        .into_iter()
        .map(|(model, by_source)| RankedModel {
            model,
            // Use the most active source's logo when multiple clients share a model.
            source: by_source.iter().max_by_key(|(_, n)| **n).unwrap().0,
            tokens: by_source.values().sum(),
            rank: 0,
        })
        .collect();
    models.sort_by_key(|m| std::cmp::Reverse(m.tokens));
    let mut rank = 0;
    let mut prev = 0;
    for (i, row) in models.iter_mut().enumerate() {
        if row.tokens != prev {
            rank = i + 1;
        }
        row.rank = rank;
        prev = row.tokens;
    }
    models
}

pub(crate) struct Scan {
    models: BTreeMap<String, BTreeMap<&'static str, u64>>,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub estimate: pricing::Estimate,
    pub moments: stories::Moments,
    pub stories: bool,
    read_issues: Vec<ReadIssue>,
    days: BTreeMap<NaiveDate, u64>,
    sources: BTreeMap<&'static str, BTreeMap<NaiveDate, u64>>,
    totals: TokenTotals,
    cancelled: Arc<AtomicBool>,
}

impl Scan {
    fn new(
        year: i32,
        today: NaiveDate,
        stories: bool,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        if !(2022..=today.year()).contains(&year) {
            return Err("Invalid replay year".into());
        }
        Ok(Self {
            start: NaiveDate::from_ymd_opt(year, 1, 1).unwrap(),
            end: today.min(NaiveDate::from_ymd_opt(year, 12, 31).unwrap()),
            estimate: Default::default(),
            moments: Default::default(),
            days: Default::default(),
            sources: Default::default(),
            models: Default::default(),
            totals: Default::default(),
            read_issues: Vec::new(),
            stories,
            cancelled,
        })
    }

    pub fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err("Cancelled".into())
        } else {
            Ok(())
        }
    }

    pub fn note_issue(&mut self, source: &'static str, kind: ReadProblem) {
        if let Some(item) = self
            .read_issues
            .iter_mut()
            .find(|p| p.source == source && p.kind == kind)
        {
            item.count += 1;
        } else {
            self.read_issues.push(ReadIssue {
                source,
                kind,
                count: 1,
            });
        }
    }

    pub fn record(
        &mut self,
        date: NaiveDate,
        source: &'static str,
        model: &str,
        tokens: &TokenTotals,
    ) {
        self.record_usage(date, source, model, tokens, RequestDetail::Missing);
    }

    pub fn record_usage(
        &mut self,
        date: NaiveDate,
        source: &'static str,
        model: &str,
        tokens: &TokenTotals,
        detail: RequestDetail,
    ) {
        if !(self.start..=self.end).contains(&date) || tokens.total_tokens == 0 {
            return;
        }
        let id = model_id(source, model);
        self.estimate.record(source, id.as_deref(), tokens, detail);
        if let Some(id) = id {
            *self
                .models
                .entry(id)
                .or_default()
                .entry(source)
                .or_default() += tokens.total_tokens;
        }
        *self.days.entry(date).or_default() += tokens.total_tokens;
        *self
            .sources
            .entry(source)
            .or_default()
            .entry(date)
            .or_default() += tokens.total_tokens;
        self.totals.add(tokens);
    }

    fn finish(mut self) -> Report {
        self.estimate.finish();
        let mut sources: Vec<_> = self
            .sources
            .into_iter()
            .map(|(id, days)| Source {
                id,
                active_days: days.len(),
                tokens: days.values().sum(),
            })
            .collect();
        sources.sort_by_key(|s| std::cmp::Reverse((s.active_days, s.tokens)));
        let mut months = [0; 12];
        for (day, tokens) in &self.days {
            months[day.month0() as usize] += tokens;
        }
        Report {
            year: self.start.year(),
            through: self.end,
            first: self.days.keys().next().copied(),
            last: self.days.keys().next_back().copied(),
            active_days: self.days.len(),
            exact_tokens: self.totals.total_tokens,
            totals: self.totals,
            months,
            peak: self.days.into_iter().max_by_key(|(_, tokens)| *tokens),
            sources,
            models: rank_models(self.models),
            rate_date: pricing::AS_OF,
            estimate: self.estimate,
            moments: self.moments,
            incomplete: self
                .read_issues
                .iter()
                .any(|p| matches!(p.kind, ReadProblem::UsageFile | ReadProblem::Discovery)),
            read_issues: self.read_issues,
        }
    }
}

#[derive(Default, Clone)]
pub(crate) struct ReplayControl(Arc<Mutex<Option<Arc<AtomicBool>>>>);

#[tauri::command]
pub(crate) fn cancel_replay(control: State<'_, ReplayControl>) {
    if let Some(flag) = control.0.lock().unwrap().as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub(crate) async fn build_replay(
    year: i32,
    providers: Vec<String>,
    stories: bool,
    manager: State<'_, TokenIndexManager>,
    control: State<'_, ReplayControl>,
) -> Result<Report, String> {
    let selected = selected_sources(&providers)?;
    let flag = Arc::new(AtomicBool::new(false));
    let mut scan = Scan::new(year, Local::now().date_naive(), stories, flag.clone())?;
    let manager = manager.inner().clone();
    let control = control.inner().clone();
    {
        let mut running = control.0.lock().unwrap();
        if running.is_some() {
            return Err("Busy".into());
        }
        *running = Some(flag);
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        manager.scan_replay(&mut scan, &selected)?;
        scan.check()?;
        Ok(scan.finish())
    })
    .await;
    control.0.lock().unwrap().take();
    result.map_err(|_| "Replay worker failed".to_string())?
}

fn selected_sources(providers: &[String]) -> Result<Vec<&'static str>, String> {
    if providers.is_empty()
        || providers
            .iter()
            .any(|p| !ALL_PROVIDERS.contains(&p.as_str()))
    {
        return Err("Invalid replay sources".into());
    }
    Ok(ALL_PROVIDERS
        .iter()
        .copied()
        .filter(|id| providers.iter().any(|p| p == id))
        .collect())
}

const MAX_VIDEO: usize = 256 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct ReplayVideo {
    pending: Mutex<Option<Upload>>,
    saved: Mutex<Option<(String, PathBuf)>>,
}

struct Upload {
    id: String,
    total: usize,
    bytes: Vec<u8>,
}

impl ReplayVideo {
    // The webview may fall back to JSON IPC. Keep at most one bounded upload,
    // and never create a file until every byte has arrived in order.
    fn append(
        &self,
        id: &str,
        offset: usize,
        total: usize,
        chunk: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        if !(32..=MAX_VIDEO).contains(&total)
            || id.is_empty()
            || id.len() > 64
            || chunk.len() > 1024 * 1024
        {
            return Err("Invalid video size or ID".into());
        }
        let data = crate::decode_base64_bytes(chunk)?;
        if data.is_empty() || data.len() > total.saturating_sub(offset) {
            return Err("Invalid video chunk".into());
        }
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| "Video buffer unavailable")?;
        if offset == 0 {
            *pending = Some(Upload {
                id: id.to_owned(),
                total,
                bytes: Vec::new(),
            });
        }
        let upload = pending
            .as_mut()
            .filter(|u| u.id == id && u.total == total && u.bytes.len() == offset)
            .ok_or("Out-of-order video chunk")?;
        upload.bytes.extend_from_slice(&data);
        if upload.bytes.len() == total {
            Ok(pending.take().map(|u| u.bytes))
        } else {
            Ok(None)
        }
    }

    // Only the native save operation supplies a path. A stale button must
    // never reveal a different export or open an arbitrary webview path.
    fn saved_path(&self, id: &str) -> Result<PathBuf, String> {
        self.saved
            .lock()
            .map_err(|_| "Video state unavailable")?
            .as_ref()
            .filter(|(saved_id, _)| saved_id == id)
            .map(|(_, path)| path.clone())
            .ok_or_else(|| "Missing".into())
    }
}

fn save_video(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let ext = match bytes.len() {
        32..=MAX_VIDEO if &bytes[4..8] == b"ftyp" => "mp4",
        32..=MAX_VIDEO if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) => "webm",
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid replay video",
            ))
        }
    };
    fs::create_dir_all(dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    for i in 1..=999 {
        let path = dir.join(format!("FrostGauge-Replay-{stamp}-{i}.{ext}"));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error);
        }
        return Ok(path);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Replay exists",
    ))
}

#[tauri::command]
pub(crate) async fn save_replay_video(
    video: State<'_, ReplayVideo>,
    upload_id: String,
    offset: usize,
    total: usize,
    chunk: String,
) -> Result<Option<String>, String> {
    let Some(bytes) = video.append(&upload_id, offset, total, &chunk)? else {
        return Ok(None);
    };
    let path = tauri::async_runtime::spawn_blocking(move || {
        let dir = dirs::download_dir()
            .or_else(dirs::desktop_dir)
            .ok_or("Downloads unavailable")?;
        save_video(&dir, &bytes).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "Video worker failed")??;
    let display = path.to_string_lossy().into_owned();
    *video.saved.lock().map_err(|_| "Video state unavailable")? = Some((upload_id, path));
    Ok(Some(display))
}

fn reveal_command(path: &Path) -> Result<Command, String> {
    if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
        return Err("Missing".into());
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-R").arg(path);
        Ok(command)
    }
    #[cfg(windows)]
    {
        let mut command = Command::new("explorer.exe");
        command.arg("/select,").arg(path);
        Ok(command)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let mut command = crate::linux_env::host_command("xdg-open");
        command.arg(path.parent().ok_or("Missing")?);
        Ok(command)
    }
}

#[tauri::command]
pub(crate) async fn reveal_replay_video(
    video: State<'_, ReplayVideo>,
    upload_id: String,
) -> Result<(), String> {
    let path = video.saved_path(&upload_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut command = reveal_command(&path)?;
        // Explorer can outlive the request and doesn't reliably return zero.
        #[cfg(windows)]
        command.spawn().map_err(|e| e.to_string())?;
        #[cfg(not(windows))]
        if !command.status().map_err(|e| e.to_string())?.success() {
            return Err("Could not open file manager".to_owned());
        }
        Ok(())
    })
    .await
    .map_err(|_| "Video worker failed")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token_index::ScanRoots;
    use chrono::TimeZone;
    use serde_json::json;
    use std::time::Duration;

    fn time(y: i32, m: u32, d: u32, h: u32) -> String {
        Local
            .with_ymd_and_hms(y, m, d, h, 17, 0)
            .earliest()
            .unwrap()
            .to_rfc3339()
    }

    fn scan(stories: bool) -> Scan {
        Scan::new(
            2024,
            NaiveDate::from_ymd_opt(2025, 1, 12).unwrap(),
            stories,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap()
    }

    #[test]
    fn replay_merges_harness_and_desktop_usage_and_excludes_inherited_prompts() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let roots = ScanRoots::under_home(home);
        let sessions = home.join(".dsh/sessions/project");
        let main = sessions.join("main");
        let child = sessions.join("child");
        let work = home.join(".workbuddy/projects/test");
        let captured = roots.desktop.capture_path.clone();
        for dir in [&main, &child, &work, captured.parent().unwrap()] {
            fs::create_dir_all(dir).unwrap();
        }
        let ms = |year, hour| {
            Local
                .with_ymd_and_hms(year, 1, 1, hour, 17, 0)
                .earliest()
                .unwrap()
                .timestamp_millis()
        };
        let prompt = |year, hour, kind| {
            json!({
                "type":"user/message", "time":ms(year, hour),
                "data":{"role":"user", "source":{"kind":kind}, "content":"private prompt"}
            })
        };
        let request = |year, id| {
            json!({
                "type":"assistant/message", "time":ms(year, 11),
                "data":{"message":{"id":id, "source":{"model":"deepseek-flash"}},
                "usage":{"inputTokens":100,"cacheReadTokens":50,"cacheWriteTokens":10,
                    "outputTokens":40,"reasoningTokens":12,"totalTokens":200}}
            })
        };
        let shared = request(2024, "shared");
        let lines = [
            json!({"type":"session","parentSession":"parent","isSeeded":true}),
            prompt(2024, 4, "user"),
            json!({"type":"session/end-seed","time":ms(2024, 1),"data":{"inherited":true}}),
            prompt(2024, 2, "user"),
            prompt(2024, 4, "plugin"),
            prompt(2024, 4, "subagent-settled"),
            prompt(2024, 10, "user"),
            shared.clone(),
            prompt(2025, 4, "user"),
            request(2025, "next"),
        ]
        .map(|row| row.to_string())
        .join("\n");
        fs::write(
            main.join("session.v4.jsonl.zstd"),
            zstd::encode_all(lines.as_bytes(), 1).unwrap(),
        )
        .unwrap();
        fs::write(
            main.join("session.jsonl"),
            request(2024, "obsolete").to_string(),
        )
        .unwrap();
        let sub = json!({"type":"session","parentSession":"main","origin":"subagent"});
        let assigned = prompt(2024, 4, "user");
        fs::write(
            child.join("session.jsonl"),
            format!("{sub}\n{assigned}\n{assigned}\n{assigned}\n{shared}"),
        )
        .unwrap();
        let row = json!({"id":"wb","timestamp":ms(2024, 12),"type":"message",
            "message":{"model":"DeepSeek/DeepSeek-Flash","usage":{
                "input_tokens":100,"cache_read_input_tokens":60,"output_tokens":30}}});
        fs::write(work.join("copy.jsonl"), format!("{row}\n{row}")).unwrap();
        rusqlite::Connection::open(&captured).unwrap().execute_batch(&format!(
            "CREATE TABLE usage(id TEXT,session TEXT,ts_ms INTEGER,model TEXT,input INTEGER);
            INSERT INTO usage VALUES('a','s',{},'doubao-model-38',80),('b','s',{},'doubao-unknown',25);",
            ms(2024, 13), ms(2024, 14)
        )).unwrap();
        let db_before = fs::read(&captured).unwrap();
        let path = home.join("index.zst");
        let manager = TokenIndexManager::with_config(path.clone(), Some(roots), Duration::ZERO);
        let mut full = scan(true);
        manager
            .scan_replay(&mut full, &["dsh", "workbuddy", "doubaowork"])
            .unwrap();
        let report = full.finish();
        assert_eq!(report.exact_tokens, 435);
        assert_eq!(report.months[0], 435);
        assert_eq!(report.active_days, 1);
        assert_eq!(report.totals.cached_input_tokens, 110);
        assert_eq!(report.totals.reasoning_tokens, 12);
        assert_eq!(report.models.len(), 2);
        assert_eq!(report.models[0].model, "deepseek-flash");
        assert_eq!(report.models[0].source, "dsh");
        assert_eq!(report.models[0].tokens, 330);
        assert_eq!(report.models[1].tokens, 80);
        assert_eq!(report.estimate.priced_tokens, 330);
        assert_eq!(report.estimate.low_nanos, 150 * 150 + 110 * 3 + 70 * 600);
        assert_eq!(report.estimate.high_nanos, 2 * report.estimate.low_nanos);
        let wire = serde_json::to_value(&report).unwrap();
        assert_eq!(wire["moments"]["night"]["time"], "02:17");
        assert_eq!(
            wire["moments"]["longest"],
            json!({"source":"dsh","messages":2})
        );
        assert!(!wire.to_string().contains("private"));
        let mut only = scan(false);
        manager.scan_replay(&mut only, &["dsh"]).unwrap();
        let only = only.finish();
        assert_eq!(only.exact_tokens, 200);
        assert_eq!(
            serde_json::to_value(only).unwrap()["moments"],
            json!({"night":null,"longest":null})
        );
        assert_eq!(fs::read(captured).unwrap(), db_before);
        assert!(!path.exists());
    }

    #[test]
    fn harness_replay_distinguishes_live_incomplete_retained_and_replaced_requests() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join(".dsh/sessions/project");
        let dir = root.join("original");
        fs::create_dir_all(&dir).unwrap();
        let old = Local::now() - chrono::Duration::days(26);
        let ts = old.timestamp_millis();
        let marker = json!({"type":"session/end-seed","time":ts,"seq":0,"data":{"inherited":true}});
        let inherited = json!({"type":"user/message","time":ts,"seq":1,"data":{"role":"user","source":{"kind":"user"}}});
        let own = json!({"type":"user/message","time":ts,"seq":2,"data":{"role":"user","source":{"kind":"user"}}});
        let exact = json!({"type":"assistant/message","time":ts,"data":{"model":"deepseek-flash",
            "message":{"id":"shared"},"usage":{"inputTokens":100,"cacheReadTokens":50,"cacheWriteTokens":0,"outputTokens":20}}});
        let partial = json!({"type":"assistant/message","time":ts,"data":{"model":"deepseek-flash",
            "message":{"id":"partial"},"usage":{"inputTokens":100,"outputTokens":20}}});
        let raw = dir.join("session.jsonl");
        let header = json!({"type":"session","seedLength":2});
        fs::write(
            &raw,
            format!("{header}\n{marker}\n{inherited}\n{own}\n{exact}\n{partial}"),
        )
        .unwrap();
        fs::File::options()
            .write(true)
            .open(&raw)
            .unwrap()
            .set_modified(old.into())
            .unwrap();
        let manager = || {
            TokenIndexManager::with_config(
                tmp.path().join("index.zst"),
                Some(ScanRoots::under_home(tmp.path())),
                Duration::ZERO,
            )
        };
        let replay = |index: &TokenIndexManager| {
            let mut s = Scan::new(
                old.year(),
                Local::now().date_naive(),
                true,
                Arc::new(AtomicBool::new(false)),
            )
            .unwrap();
            index.scan_replay(&mut s, &["dsh"]).unwrap();
            s.finish()
        };
        let index = manager();
        index.local_token_usage(Some("dsh"), false);
        let live = replay(&index);
        assert_eq!((live.exact_tokens, live.estimate.priced_tokens), (290, 170));
        assert_eq!(
            serde_json::to_value(live).unwrap()["moments"]["longest"]["messages"],
            1
        );

        fs::remove_file(raw).unwrap();
        for cached in [replay(&index), replay(&manager())] {
            assert_eq!(
                (cached.exact_tokens, cached.estimate.priced_tokens),
                (290, 170)
            );
            assert_eq!(cached.estimate.recorded_only_tokens, 170);
        }
        // A corrupt generation must neither erase the last known usage nor
        // look like a successful rewind to an empty session.
        let broken = dir.join("session.v4.jsonl.zstd");
        fs::write(&broken, b"not a zstd stream").unwrap();
        let fallback = replay(&index);
        assert_eq!(fallback.exact_tokens, 290);
        assert!(fallback.incomplete);
        assert!(matches!(
            fallback.read_issues[0].kind,
            ReadProblem::UsageFile
        ));
        fs::remove_file(broken).unwrap();
        // A live fork restores complete pricing details for the matching request.
        let fork = root.join("z-fork");
        fs::create_dir_all(&fork).unwrap();
        fs::write(fork.join("session.jsonl"), exact.to_string()).unwrap();
        let merged = replay(&index);
        assert_eq!(
            (merged.exact_tokens, merged.estimate.priced_tokens),
            (290, 170)
        );
        assert_eq!(merged.estimate.recorded_only_tokens, 0);
        // The latest generation supersedes all old requests, even if empty.
        fs::write(dir.join("session.v5.jsonl"), r#"{"type":"session"}"#).unwrap();
        assert_eq!(replay(&index).exact_tokens, 170);
    }

    #[test]
    fn minimax_keeps_explicit_zero_and_positive_writes_separate_from_unknown_writes() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join(".minimax/v2/sqlite/runtime-state.sqlite");
        fs::create_dir_all(db.parent().unwrap()).unwrap();
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE local_runtime_token_usage (
                session_id TEXT, turn_id TEXT, model TEXT, ts INTEGER,
                input_tokens INTEGER, output_tokens INTEGER, reasoning_tokens INTEGER,
                cache_read_tokens INTEGER, cache_write_tokens INTEGER
            );",
        )
        .unwrap();
        let ts = Local
            .with_ymd_and_hms(2024, 2, 1, 12, 0, 0)
            .unwrap()
            .timestamp_millis();
        for (id, writes) in [("1", Some(100)), ("2", Some(0)), ("3", None)] {
            conn.execute(
                "INSERT INTO local_runtime_token_usage VALUES
                 ('s',?1,'MiniMax-M2.7-Highspeed',?2,100,0,0,0,?3)",
                rusqlite::params![id, ts, writes],
            )
            .unwrap();
        }
        drop(conn);
        let index = TokenIndexManager::with_config(
            tmp.path().join("index.zst"),
            Some(ScanRoots::under_home(tmp.path())),
            Duration::ZERO,
        );
        let mut s = scan(false);
        index.scan_replay(&mut s, &["minimax"]).unwrap();
        let report = s.finish();
        let e = report.estimate;
        assert_eq!(report.exact_tokens, 400);
        assert_eq!(e.priced_tokens, 400);
        assert_eq!(e.bounded_tokens, 100);
        assert_eq!(e.low_nanos, 200 * 600 + 200 * 375);
        assert_eq!(e.high_nanos, 300 * 600 + 100 * 375);
    }

    #[test]
    fn kimi_uses_recorded_writes_then_retains_daily_totals_after_rotation() {
        let tmp = tempfile::tempdir().unwrap();
        let wire = tmp
            .path()
            .join(".kimi-code/sessions/wd/sess/agents/main/wire.jsonl");
        fs::create_dir_all(wire.parent().unwrap()).unwrap();
        let old = Local::now() - chrono::Duration::days(26);
        let event = json!({"type":"usage.record","model":"kimi-code/k3","time":old.timestamp_millis(),
            "usage":{"inputOther":2000,"output":300,"inputCacheRead":8000,"inputCacheCreation":0}});
        fs::write(&wire, event.to_string()).unwrap();
        fs::File::options()
            .write(true)
            .open(&wire)
            .unwrap()
            .set_modified(old.into())
            .unwrap();
        let index = TokenIndexManager::with_config(
            tmp.path().join("index.zst"),
            Some(ScanRoots::under_home(tmp.path())),
            Duration::ZERO,
        );
        let replay = || {
            let mut s = Scan::new(
                old.year(),
                Local::now().date_naive(),
                false,
                Default::default(),
            )
            .unwrap();
            index.scan_replay(&mut s, &["kimi"]).unwrap();
            s.finish()
        };
        index.local_token_usage(Some("kimi"), false);
        let live = replay();
        assert_eq!(live.exact_tokens, 10_300);
        assert_eq!(live.estimate.low_nanos, 12_900_000);
        assert_eq!(live.estimate.high_nanos, live.estimate.low_nanos);
        fs::remove_file(wire).unwrap();
        let archived = replay();
        assert_eq!(archived.exact_tokens, 10_300);
        assert_eq!(archived.estimate.bounded_tokens, 10_300);
        assert_eq!(archived.estimate.low_nanos, live.estimate.low_nanos);
    }

    #[test]
    fn older_harness_distinguishes_zero_hits_from_unreported_reads() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(".dsh/sessions/wd/sess");
        fs::create_dir_all(&dir).unwrap();
        let now = Local::now();
        let mut row = json!({"type":"assistant/message","time":now.timestamp_millis(),
            "data":{"model":"deepseek-v4-flash","message":{"id":"no-hits"},
            "usage":{"inputTokens":100,"outputTokens":20,"cacheReadTokens":0}}});
        let first = row.to_string();
        row["data"]["message"]["id"] = json!("missing");
        row["data"]["usage"]
            .as_object_mut()
            .unwrap()
            .remove("cacheReadTokens");
        fs::write(dir.join("session.jsonl"), format!("{first}\n{row}")).unwrap();
        let index = TokenIndexManager::with_config(
            tmp.path().join("index.zst"),
            Some(ScanRoots::under_home(tmp.path())),
            Duration::ZERO,
        );
        let mut s = Scan::new(now.year(), now.date_naive(), false, Default::default()).unwrap();
        index.scan_replay(&mut s, &["dsh"]).unwrap();
        let report = s.finish();
        assert_eq!(report.exact_tokens, 240);
        assert_eq!(report.estimate.priced_tokens, 120);
        assert_eq!(report.estimate.recorded_only_tokens, 120);
    }

    #[test]
    fn calendar_year_uses_deduplicated_requests_and_excludes_unpriced_cost() {
        let home = std::env::temp_dir().join(format!("vibebar-replay-{}", std::process::id()));
        let codex = home.join(".codex/sessions");
        let archive = home.join(".codex/archived_sessions");
        let claude = home.join(".claude/projects/test");
        for dir in [&codex, &archive, &claude] {
            fs::create_dir_all(dir).unwrap();
        }
        let first = time(2024, 1, 1, 3);
        let last = time(2024, 12, 31, 10);
        let future = time(2025, 1, 1, 10);
        let previous = time(2023, 12, 31, 23);
        let context =
            json!({"timestamp":first,"type":"turn_context","payload":{"model":"gpt-5.4"}});
        let request = |ts: &str, id: &str| {
            json!({"type":"token_usage_record","timestamp":ts,"payload":{"response_id":id,
            "usage":{"input_tokens":2000,"cached_input_tokens":1000,"output_tokens":300,"reasoning_output_tokens":120,"total_tokens":2300}}})
        };
        let user = json!({"type":"event_msg","timestamp":first,"payload":{"type":"user_message","message":"private text"}});
        let raw = format!(
            "{context}\n{user}\n{}\n{}\n{}\n{}\n",
            request(&previous, "old"),
            request(&first, "first"),
            request(&last, "last"),
            request(&future, "next")
        );
        fs::write(codex.join("rollout-x.jsonl"), &raw).unwrap();
        fs::write(
            archive.join("rollout-x.jsonl.zst"),
            zstd::encode_all(raw.as_bytes(), 1).unwrap(),
        )
        .unwrap();
        fs::write(
            archive.join("copy.jsonl"),
            format!("{context}\n{}\n", request(&first, "first")),
        )
        .unwrap();
        let cumulative = json!({"type":"event_msg","timestamp":last,"payload":{"type":"token_count",
            "info":{"total_token_usage":{"input_tokens":300000,"output_tokens":100,"total_tokens":300100}}}});
        fs::write(
            codex.join("rollout-cumulative.jsonl"),
            format!("{context}\n{cumulative}\n"),
        )
        .unwrap();
        let assistant = |ts: &str, id: &str, model: &str| {
            json!({"timestamp":ts,"type":"assistant","message":{
            "id":id,"role":"assistant","model":model,"usage":{"input_tokens":100,"cache_creation_input_tokens":400,
            "cache_creation":{"ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":300},
            "cache_read_input_tokens":50,"output_tokens":60,"output_tokens_details":{"thinking_tokens":20}}}})
        };
        let response = assistant(&last, "msg", "claude-sonnet-4-6");
        fs::write(
            claude.join("a.jsonl"),
            format!(
                "{}\n{}\n{response}\n{response}\n{}\n",
                assistant(&previous, "cross", "private model"),
                assistant(&first, "cross", "private model"),
                assistant(&time(2024, 2, 29, 12), "unknown", "private model")
            ),
        )
        .unwrap();
        let index_path = home.join("index.zst");
        let manager = TokenIndexManager::with_config(
            index_path.clone(),
            Some(ScanRoots::under_home(&home)),
            Duration::ZERO,
        );
        let mut full = scan(true);
        manager
            .scan_replay(&mut full, &["codex", "claude"])
            .unwrap();
        let report = full.finish();
        assert_eq!(report.active_days, 3);
        assert_eq!(report.models[0].tokens, 4600 + 300100);
        assert_eq!(report.models[1].tokens, 610);
        assert_eq!(report.months[0], 2300);
        assert_eq!(report.months[1], 610);
        assert_eq!(report.months[11], 2300 + 300100 + 610);
        assert_eq!(report.totals.total_tokens, 4600 + 1220 + 300100);
        assert_eq!(report.estimate.priced_tokens, 4600 + 610);
        assert_eq!(report.estimate.unmatched_tokens, 610);
        assert_eq!(
            report.estimate.low_nanos,
            2 * 7_250_000 + 300_000 + 375_000 + 1_800_000 + 15_000 + 900_000
        );
        assert_eq!(report.estimate.low_nanos, report.estimate.high_nanos);
        let wire = serde_json::to_string(&report).unwrap();
        assert!(wire.contains("03:17") && wire.contains("305920"));
        assert!(!wire.contains("private") && !wire.contains("rollout"));
        let mut limited = scan(false);
        manager.scan_replay(&mut limited, &["codex"]).unwrap();
        let limited = limited.finish();
        assert_eq!(limited.exact_tokens, 4600 + 300100);
        assert!(!serde_json::to_string(&limited).unwrap().contains("03:17"));
        let trae = home.join(".trae/cli/sessions");
        fs::create_dir_all(&trae).unwrap();
        fs::write(
            trae.join("rollout-measured.jsonl"),
            format!("{context}\n{}\n", request(&first, "measured")),
        )
        .unwrap();
        fs::write(
            trae.join("rollout-cumulative.jsonl"),
            format!("{context}\n{cumulative}\n"),
        )
        .unwrap();
        let mut other = scan(false);
        manager.scan_replay(&mut other, &["trae"]).unwrap();
        let other = other.finish();
        assert_eq!(other.exact_tokens, 2300 + 300100);
        assert_eq!(other.estimate.priced_tokens, 2300);
        assert_eq!(other.estimate.low_nanos, 7_250_000);
        assert!(!index_path.exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn retained_summary_survives_missing_raw_but_live_transcript_wins() {
        use crate::token_index::{DailyModelTotals, IndexedEntry, IndexedPayload, TokenIndex};
        let home =
            std::env::temp_dir().join(format!("vibebar-archived-replay-{}", std::process::id()));
        let dir = home.join(".claude/projects/renamed");
        fs::create_dir_all(&dir).unwrap();
        let mut index = TokenIndex::default();
        let rows = &mut index.providers.get_mut("claude").unwrap().entries;
        for key in [
            "moved.jsonl",
            "gone.jsonl",
            "empty.jsonl",
            "session-a/subagents/agent-1.jsonl",
        ] {
            rows.insert(
                format!("old/{key}"),
                IndexedEntry {
                    stamp: vec![],
                    mtime_secs: 1,
                    mtime_nanos: 0,
                    hot_on_last_scan: false,
                    payload: IndexedPayload::CompactedDaily {
                        source: "claude".into(),
                        session_key: key.into(),
                        daily: vec![DailyModelTotals {
                            cache_writes: None,
                            local_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                            model: "claude-sonnet-4-6".into(),
                            totals: TokenTotals {
                                input_tokens: 500,
                                total_tokens: 500,
                                turns: 1,
                                ..Default::default()
                            },
                        }],
                    },
                },
            );
        }
        let data = serde_json::to_vec(&index).unwrap();
        let path = home.join("index.zst");
        let compressed = zstd::encode_all(data.as_slice(), 1).unwrap();
        fs::write(&path, &compressed).unwrap();
        let live = json!({"timestamp":time(2024,1,1,11),"type":"assistant","message":{"id":"move","role":"assistant",
            "model":"claude-sonnet-4-6","usage":{"input_tokens":800,"output_tokens":30}}});
        fs::write(dir.join("moved.jsonl"), live.to_string()).unwrap();
        fs::write(dir.join("empty.jsonl"), "").unwrap();
        let other = dir.join("session-b/subagents");
        fs::create_dir_all(&other).unwrap();
        let mut agent = live;
        agent["message"]["id"] = json!("another");
        fs::write(other.join("agent-1.jsonl"), agent.to_string()).unwrap();
        let manager = TokenIndexManager::with_config(
            path.clone(),
            Some(ScanRoots::under_home(&home)),
            Duration::ZERO,
        );
        let mut replay = scan(false);
        manager.scan_replay(&mut replay, &["claude"]).unwrap();
        let report = replay.finish();
        assert_eq!(report.exact_tokens, 3 * 500 + 2 * 830);
        assert_eq!(report.estimate.priced_tokens, 3 * 500 + 2 * 830);
        assert_eq!(report.estimate.bounded_tokens, 3 * 500);
        assert_eq!(
            report.estimate.high_nanos - report.estimate.low_nanos,
            1500 * (6000 - 3000)
        );
        assert_eq!(report.estimate.unmatched_tokens, 0);
        assert_eq!(fs::read(&path).unwrap(), compressed);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn kimi_short_ids_combine_across_clients_without_guessing_other_namespaces() {
        let mut s = scan(false);
        for (source, raw) in [
            ("claude", "K3"),
            ("claude", "k3[1m]"),
            ("kimi", "kimi-code/k3"),
            ("kimi", "kimi-k3"),
        ] {
            s.record(
                s.start,
                source,
                raw,
                &TokenTotals {
                    input_tokens: 10,
                    total_tokens: 10,
                    turns: 1,
                    ..Default::default()
                },
            );
        }
        let report = s.finish();
        assert_eq!(report.models.len(), 1);
        assert_eq!(report.models[0].model, "kimi-k3");
        assert_eq!(report.models[0].tokens, 40);
        assert_eq!(report.estimate.priced_tokens, 40);
        assert_eq!(report.estimate.reference_tokens, 0);
        for (source, raw, expected) in [
            ("claude", "k3.1-pro", "kimi-k3.1-pro"),
            ("claude", "k3.1-pro-highspeed", "kimi-k3.1-pro-highspeed"),
            ("kimi", "k3-256k", "kimi-k3-256k"),
            ("codex", "kimi-code/k3", "kimi-k3"),
            ("claude", "moonshotai/kimi-k3", "kimi-k3"),
            ("claude", "stepfun/step-5-preview", "step-5-preview"),
            ("workbuddy", "tencent/hy4-preview", "hy4-preview"),
            ("claude", "opencode-go/space-bunny", "space-bunny"),
            ("claude", "opencode/space-bunny-free", "space-bunny-free"),
            ("codex", "k3", "k3"),
            ("claude", "openai/k3", "k3"),
            ("claude", "k3-dev", "k3-dev"),
            ("claude", "qwen/qwen4-35b-a3b[1M]", "qwen4-35b-a3b"),
            ("claude", "qwen4.0-max-preview", "qwen4-max-preview"),
            (
                "claude",
                "qwen-latest-series-invite-1102",
                "qwen4-max-preview",
            ),
            ("antigravity", "gemini-3.8-flash-n", "gemini-3.8-flash"),
            ("antigravity", "gemini-3.8-flash-tiered", "gemini-3.8-flash"),
            ("claude", "gemini-3.8-flash-n", "gemini-3.8-flash-n"),
        ] {
            assert_eq!(model_id(source, raw).as_deref(), Some(expected));
        }
        assert_eq!(model_id("claude", "stepfun/k3"), None);
    }

    #[test]
    fn ranks_across_agents_before_pricing_and_keeps_unidentified_usage_in_total() {
        let mut s = scan(false);
        for (source, model, n) in [
            ("codex", "GPT-5.4", 150),
            ("trae", "openai/gpt-5.4", 80),
            ("claude", "claude-opus-4-6", 190),
            ("kimi", "kimi-k2", 190),
            ("grok", "grok-4", 20),
            ("codex", "codex", 900),
            ("codex", "Unknown", 130),
            ("trae", "trae-unknown", 300),
            ("commandcode", "commandcode-unknown", 400),
            ("claude", "/tmp/private", 10),
        ] {
            s.record(
                s.start,
                source,
                model,
                &TokenTotals {
                    total_tokens: n,
                    ..Default::default()
                },
            );
        }
        let report = s.finish();
        assert_eq!(report.exact_tokens, 2370);
        let rows = report
            .models
            .iter()
            .map(|r| (r.model.as_str(), r.tokens, r.rank))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            vec![
                ("gpt-5.4", 230, 1),
                ("claude-opus-4-6", 190, 2),
                ("kimi-k2", 190, 2),
                ("grok-4", 20, 4)
            ]
        );
        assert_eq!(report.models[0].source, "codex");
        assert_eq!(report.estimate.priced_tokens, 0);
    }

    #[test]
    fn validates_scope_and_cancellation_and_transmits_exact_large_totals() {
        assert!(selected_sources(&[]).is_err());
        assert!(selected_sources(&["other".into()]).is_err());
        assert_eq!(
            selected_sources(&["codex".into(), "codex".into()]).unwrap(),
            vec!["codex"]
        );
        let mut scan = scan(false);
        scan.record(
            scan.start,
            "codex",
            "gpt-5.4",
            &TokenTotals {
                total_tokens: 9_007_199_254_740_993,
                ..Default::default()
            },
        );
        scan.cancelled.store(true, Ordering::Relaxed);
        assert!(scan.check().is_err());
        assert_eq!(
            serde_json::to_value(scan.finish()).unwrap()["exactTokens"],
            "9007199254740993"
        );
    }

    #[test]
    fn video_chunks_are_bounded_ordered_and_isolated_by_upload() {
        let video = ReplayVideo::default();
        let chunk = "YWJj".repeat(6);
        let append = |id: &str, offset, total| video.append(id, offset, total, &chunk);
        assert!(append("a", 0, MAX_VIDEO + 1).is_err());
        assert!(append("a", 0, 36).unwrap().is_none());
        assert!(append("a", 17, 36).is_err());
        assert!(append("a", 18, 35).is_err());
        assert!(append("b", 0, 36).unwrap().is_none());
        assert!(append("a", 18, 36).is_err());
        assert_eq!(append("b", 18, 36).unwrap().unwrap(), b"abc".repeat(12));
        assert!(append("b", 18, 36).is_err());
    }

    #[test]
    fn reveal_targets_only_the_matching_completed_video() {
        let dir = std::env::temp_dir().join(format!("VibeBar 下载 {}", std::process::id()));
        let video = ReplayVideo::default();
        assert!(video.saved_path("current").is_err());
        let mut bytes = [0u8; 64];
        bytes[4..8].copy_from_slice(b"ftyp");
        let path = save_video(&dir, &bytes).unwrap();
        *video.saved.lock().unwrap() = Some(("current".into(), path.clone()));
        assert!(video.saved_path("previous").is_err());
        assert!(video.saved_path(&path.to_string_lossy()).is_err());
        let saved = video.saved_path("current").unwrap();
        assert_eq!(saved, path);
        let command = reveal_command(&saved).unwrap();
        let args: Vec<_> = command.get_args().collect();
        #[cfg(target_os = "macos")]
        assert_eq!(args, [std::ffi::OsStr::new("-R"), path.as_os_str()]);
        #[cfg(windows)]
        assert_eq!(args, [std::ffi::OsStr::new("/select,"), path.as_os_str()]);
        #[cfg(not(any(target_os = "macos", windows)))]
        assert_eq!(args, [dir.as_os_str()]);
        fs::remove_file(&path).unwrap();
        assert_eq!(reveal_command(&saved).unwrap_err(), "Missing");
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn video_save_rejects_invalid_bytes_and_never_replaces_an_existing_file() {
        let dir = std::env::temp_dir().join(format!("vibebar-film-{}", std::process::id()));
        assert!(save_video(&dir, b"not a movie").is_err());
        let mut video = [0u8; 64];
        video[4..8].copy_from_slice(b"ftyp");
        let a = save_video(&dir, &video).unwrap();
        let b = save_video(&dir, &video).unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read(a).unwrap(), video);
        video[..8].copy_from_slice(&[0x1a, 0x45, 0xdf, 0xa3, 0, 0, 0, 0]);
        assert_eq!(
            save_video(&dir, &video).unwrap().extension().unwrap(),
            "webm"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
