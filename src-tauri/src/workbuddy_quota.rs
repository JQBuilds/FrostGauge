//! WorkBuddy Desktop is independent of CodeBuddy Code. Its message.usage input
//! already includes cache hits. session_usage.used/size is a context gauge,
//! not a request or a subscription quota, so only join session model metadata.
use crate::codebuddy_quota::{
    collect_codebuddy_jsonl_candidates, parse_timestamp_ms, usage_totals,
};
use crate::desktop_usage::{digest, Record, SourceFile};
use crate::token_usage::TokenTotals;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::BufReader,
    path::Path,
    time::SystemTime,
};

#[derive(Debug)]
pub struct SessionModels {
    fallback_stamp: u64,
    by_id: BTreeMap<String, String>,
}

fn fingerprint(value: &impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

impl SessionModels {
    // A copy or a subagent can include other sessions even when its filename
    // happens to match a real DB row. Preserve this fact across index reloads.
    pub fn stamp_for(&self, path: &Path, multiple: bool) -> u64 {
        if multiple {
            return self.fallback_stamp;
        }
        let id = path.file_stem().and_then(|s| s.to_str());
        fingerprint(&id.and_then(|id| self.by_id.get(id)))
    }
}

fn session_models(db: &Path) -> Option<BTreeMap<String, String>> {
    // Plain read-only SQLite can still create -wal/-shm next to a closed
    // WAL-mode DB. Only join an existing live WAL when both sidecars exist.
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let live = db.with_extension("db-wal").is_file() && db.with_extension("db-shm").is_file();
    let conn = if live {
        Connection::open_with_flags(db, flags)
    } else {
        let uri = crate::token_usage::encode_sqlite_file_uri(&std::path::absolute(db).ok()?)?;
        Connection::open_with_flags(uri, flags | OpenFlags::SQLITE_OPEN_URI)
    }
    .ok()?;
    conn.busy_timeout(std::time::Duration::from_millis(100))
        .ok()?;
    let mut stmt = conn
        .prepare("SELECT id, model FROM sessions WHERE length(model) BETWEEN 1 AND 200")
        .ok()?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .ok()?;
    rows.collect::<rusqlite::Result<_>>().ok()
}

pub fn files(dir: &Path, cutoff: SystemTime) -> Vec<SourceFile> {
    let paths = collect_codebuddy_jsonl_candidates(&[dir.join("projects")], cutoff);
    if paths.is_empty() {
        return Vec::new();
    }
    let by_id = session_models(&dir.join("workbuddy.db")).unwrap_or_default();
    let models = std::sync::Arc::new(SessionModels {
        fallback_stamp: fingerprint(&by_id),
        by_id,
    });
    paths
        .into_iter()
        .map(|path| SourceFile {
            path,
            models: Some(models.clone()),
        })
        .collect()
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn parse_line(line: &str, fallback_session: &str, models: &SessionModels) -> Option<Record> {
    if !line.contains("\"usage\"") && !line.contains("\"rawUsage\"") {
        return None;
    }
    let item: Value = serde_json::from_str(line).ok()?;
    if !matches!(
        text(&item["type"]),
        None | Some("message" | "function_call" | "assistant" | "reasoning")
    ) || matches!(text(&item["role"]), Some("user" | "system" | "tool"))
    {
        return None;
    }
    let pd = &item["providerData"];
    let id = text(&item["id"])
        .or_else(|| text(&item["message"]["id"]))
        .or_else(|| text(&pd["messageId"]))?;
    let session = text(&item["sessionId"]).unwrap_or(fallback_session);
    let ts_ms = parse_timestamp_ms(item.get("timestamp")?)?;
    let u = &item["message"]["usage"];
    let model = [
        text(&pd["model"]),
        text(&pd["requestModelId"]),
        text(&item["message"]["model"]),
        text(&item["model"]),
        models.by_id.get(session).map(String::as_str),
    ]
    .into_iter()
    .flatten()
    .find(|s| s.len() <= 200 && !s.eq_ignore_ascii_case("unknown"))
    .unwrap_or("workbuddy-unknown")
    .to_owned();

    let count = |key: &str| -> Option<u64> {
        match u.get(key) {
            None | Some(Value::Null) => Some(0),
            Some(value) => value.as_u64().filter(|&n| n <= 1_000_000_000),
        }
    };
    let input = count("input_tokens")?;
    let output = count("output_tokens")?;
    let totals = if input + output > 0 {
        let cached = count("cache_read_input_tokens")?.min(input);
        TokenTotals {
            input_tokens: input - cached,
            cached_input_tokens: cached,
            output_tokens: output,
            reasoning_tokens: 0,
            total_tokens: input + output,
            turns: 1,
        }
    } else {
        // An empty message.usage can be a placeholder for the raw response.
        let normalized = pd["usage"].as_object();
        usage_totals(pd["rawUsage"].as_object().or(normalized)?, normalized)?
    };
    Some(Record {
        id: digest(id),
        session: digest(session),
        model,
        ts_ms,
        totals,
    })
}

pub fn parse_file(path: &Path, models: &SessionModels) -> Option<Vec<Record>> {
    let mut reader = BufReader::new(File::open(path).ok()?);
    let mut buf = Vec::new();
    let mut rows = Vec::new();
    let session = crate::codebuddy_quota::codebuddy_session_key(path);
    let fallback = session.file_name()?.to_string_lossy();
    while let Some(valid) = crate::request_metrics::read_capped_line(&mut reader, &mut buf) {
        if !valid {
            continue;
        }
        if let Some(row) = std::str::from_utf8(&buf)
            .ok()
            .and_then(|l| parse_line(l, &fallback, models))
        {
            rows.push(row);
        }
    }
    Some(rows)
}
