//! Offline desktop sources share one record format across token, replay and request indexes.
//! No executable, account, auth store, or quota endpoint is needed.
use crate::pty_quota::QuotaSnapshot;
use crate::storage::{self, PROVIDER_DOUBAOWORK, PROVIDER_WORKBUDDY};
use crate::token_usage::TokenTotals;
use crate::{doubaowork_quota, workbuddy_quota};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    pub session: String,
    pub ts_ms: i64,
    pub model: String,
    pub totals: TokenTotals,
}

impl Record {
    pub fn date(&self) -> Option<NaiveDate> {
        Some(
            DateTime::from_timestamp_millis(self.ts_ms)?
                .with_timezone(&Local)
                .date_naive(),
        )
    }
}

pub fn digest(value: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(32);
    for byte in &Sha256::digest(value.as_bytes())[..16] {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

#[derive(Debug, Clone)]
pub struct SourceFile {
    pub path: PathBuf,
    pub models: Option<std::sync::Arc<workbuddy_quota::SessionModels>>,
}

impl SourceFile {
    pub fn read(&self, provider: &str) -> Option<Vec<Record>> {
        match provider {
            PROVIDER_WORKBUDDY => workbuddy_quota::parse_file(&self.path, self.models.as_deref()?),
            PROVIDER_DOUBAOWORK => doubaowork_quota::read_captured(&self.path).ok(),
            _ => None,
        }
    }

    // A model supplied by the desktop DB may change without a JSONL write.
    // The low bit remembers whether a copy/subagent referenced any session
    // other than its filename. Only those files depend on the whole map.
    pub fn model_stamp(&self, previous: u64) -> u64 {
        self.models.as_ref().map_or(0, |m| {
            let mixed = previous & 1;
            (m.stamp_for(&self.path, mixed != 0) << 1) | mixed
        })
    }

    pub fn parsed_model_stamp(&self, rows: &[Record]) -> u64 {
        let stem = digest(&self.path.file_stem().unwrap_or_default().to_string_lossy());
        self.model_stamp(u64::from(rows.iter().any(|r| r.session != stem)))
    }
}

#[derive(Debug, Clone)]
pub struct Roots {
    pub workbuddy: Option<PathBuf>,
    pub doubao: Vec<PathBuf>,
    pub capture_path: PathBuf,
}

impl Roots {
    pub fn from_env() -> Self {
        Self::new(
            dirs::home_dir().as_deref(),
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .as_deref(),
            &storage::app_data_dir(),
        )
    }

    pub fn new(home: Option<&Path>, local: Option<&Path>, data: &Path) -> Self {
        let mut doubao = Vec::new();
        if let Some(home) = home {
            doubao.push(home.join("Library/Application Support/DoubaoWork"));
        }
        if let Some(local) = local {
            doubao.push(local.join("DoubaoWork/User Data"));
        }
        Self {
            workbuddy: home.map(|home| {
                let lower = home.join(".workbuddy");
                let mixed = home.join(".WorkBuddy");
                if !lower.is_dir() && mixed.is_dir() {
                    mixed
                } else {
                    lower
                }
            }),
            doubao,
            capture_path: data.join("doubaowork-usage.sqlite"),
        }
    }

    pub fn detected_path(&self, provider: &str) -> Option<PathBuf> {
        match provider {
            PROVIDER_WORKBUDDY => self
                .workbuddy
                .clone()
                .filter(|p| p.join("projects").is_dir() || p.join("workbuddy.db").is_file()),
            PROVIDER_DOUBAOWORK => self
                .doubao
                .iter()
                .find(|p| doubaowork_quota::stores(p).next().is_some())
                .cloned()
                .or_else(|| {
                    self.capture_path
                        .is_file()
                        .then(|| self.capture_path.clone())
                }),
            _ => None,
        }
    }

    pub fn snapshot(&self, provider: &str) -> Result<QuotaSnapshot, String> {
        let path = self
            .detected_path(provider)
            .ok_or_else(|| format!("No local {provider} desktop logs found"))?;
        Ok(QuotaSnapshot {
            provider: provider.into(),
            source: format!("{provider}_desktop_local"),
            agy_binary: path.to_string_lossy().into_owned(),
            cli_version: None,
            balance: None,
            account: None,
            plan: Some("Local Tokens".into()),
            fetched_at: Utc::now().to_rfc3339(),
            cached: false,
            groups: Vec::new(),
        })
    }

    pub fn files(&self, provider: &str, cutoff: SystemTime) -> Vec<SourceFile> {
        match provider {
            PROVIDER_WORKBUDDY => self
                .workbuddy
                .as_deref()
                .map(|dir| workbuddy_quota::files(dir, cutoff))
                .unwrap_or_default(),
            PROVIDER_DOUBAOWORK => {
                doubaowork_quota::refresh(self);
                if self.capture_path.is_file() {
                    vec![SourceFile {
                        path: self.capture_path.clone(),
                        models: None,
                    }]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }
}

// Both indexes compare this tuple in the same order. Equal-sized rewrites
// may supply a previously missing model or cache breakdown.
pub fn record_rank(
    output: u64,
    reasoning: u64,
    total: u64,
    model: &str,
    cached: u64,
    ts_ms: i64,
) -> [u64; 5] {
    [
        output.saturating_add(reasoning),
        total,
        u64::from(model != "workbuddy-unknown"),
        cached,
        ts_ms.max(0) as u64,
    ]
}

/// Keep the most complete rewrite for each ID before applying the date filter.
pub fn project<'a>(
    provider: &'static str,
    records: impl Iterator<Item = &'a Record>,
    cutoff: NaiveDate,
    events: &mut Vec<crate::token_usage::UsageEvent>,
) -> u64 {
    let mut unique = std::collections::BTreeMap::new();
    for r in records {
        let rank = |row: &Record| {
            let t = &row.totals;
            record_rank(
                t.output_tokens,
                t.reasoning_tokens,
                t.total_tokens,
                &row.model,
                t.cached_input_tokens,
                row.ts_ms,
            )
        };
        let best = unique.entry(&r.id).or_insert(r);
        if rank(r) > rank(best) {
            *best = r;
        }
    }
    let mut sessions = std::collections::HashSet::new();
    for r in unique.into_values() {
        let Some(local_date) = r.date().filter(|d| *d >= cutoff) else {
            continue;
        };
        sessions.insert(&r.session);
        events.push(crate::token_usage::UsageEvent {
            local_date,
            source: provider,
            model: crate::token_usage::pretty_model_name(&r.model),
            totals: r.totals.clone(),
        });
    }
    sessions.len() as u64
}

pub fn scan(
    filter: &str,
    date: NaiveDate,
    cutoff: SystemTime,
    events: &mut Vec<crate::token_usage::UsageEvent>,
) -> [u64; 2] {
    let roots = Roots::from_env();
    [PROVIDER_WORKBUDDY, PROVIDER_DOUBAOWORK].map(|provider| {
        if filter != "all" && filter != provider {
            return 0;
        }
        let rows: Vec<_> = roots
            .files(provider, cutoff)
            .into_iter()
            .filter_map(|f| f.read(provider))
            .flatten()
            .collect();
        project(provider, rows.iter(), date, events)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request_metrics::{RequestMetricsManager, RequestMetricsQuery};
    use crate::token_index::{ScanRoots, TokenIndexManager};
    use rusqlite::Connection;
    use serde_json::json;
    use std::{fs, io::Write, time::Duration};

    fn query(home: &Path, provider: &str) -> crate::request_metrics::RequestMetricsReport {
        RequestMetricsManager::with_config(
            home.join("requests.sqlite"),
            ScanRoots::under_home(home),
        )
        .query(&RequestMetricsQuery {
            provider: Some(provider.into()),
            range: Some("7d".into()),
            force: true,
            ..Default::default()
        })
        .unwrap()
    }

    fn index(home: &Path) -> TokenIndexManager {
        TokenIndexManager::with_config(
            home.join("tokens.zst"),
            Some(ScanRoots::under_home(home)),
            Duration::ZERO,
        )
    }

    #[test]
    fn workbuddy_independent_ids_cache_and_db_model_survive_duplicate_removal() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let roots = ScanRoots::under_home(home);
        assert!(roots.desktop.snapshot(PROVIDER_WORKBUDDY).is_err());
        let wb = home.join(".workbuddy");
        let proj = wb.join("projects/p");
        fs::create_dir_all(proj.join("session/subagents")).unwrap();
        let db = wb.join("workbuddy.db");
        Connection::open(&db)
            .unwrap()
            .execute_batch(
                "CREATE TABLE sessions (id TEXT,model TEXT);
             INSERT INTO sessions VALUES ('real-id','hy4dev'),('copy','wrong');
             CREATE TABLE session_usage (session_id TEXT,used INTEGER,size INTEGER);
             INSERT INTO session_usage VALUES ('real-id',94000,960000);",
            )
            .unwrap();
        let before = fs::read(&db).unwrap();
        let ts = Utc::now().timestamp_millis();
        let row = |output| {
            json!({"id":"same","sessionId":"real-id","timestamp":ts,"type":"function_call",
            "message":{"usage":{"input_tokens":1000,"output_tokens":output,"cache_read_input_tokens":600}}}).to_string()
        };
        let main = proj.join("original.jsonl");
        let copy = proj.join("session/subagents/copy.jsonl");
        fs::write(&main, format!("{}\n{}\n", row(50), row(100))).unwrap();
        fs::write(&copy, format!("not json\n{}\n{{", row(50))).unwrap();
        let old = SystemTime::now() - Duration::from_secs(10);
        for p in [&main, &copy] {
            fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let cb = home.join(".codebuddy/projects/p/other.jsonl");
        fs::create_dir_all(cb.parent().unwrap()).unwrap();
        fs::write(
            cb,
            json!({"id":"same","type":"message","timestamp":ts,"providerData":{
            "model":"cb-model","rawUsage":{"prompt_tokens":15,"completion_tokens":5}}})
            .to_string(),
        )
        .unwrap();
        let snap = roots.desktop.snapshot(PROVIDER_WORKBUDDY).unwrap();
        assert!(snap.groups.is_empty() && snap.account.is_none());
        assert_eq!(
            crate::hover_preview::classify_empty_groups_mode(&snap),
            Some("local_only")
        );
        let mgr = index(home);
        let (all, _) = mgr.local_token_usage(None, true);
        assert_eq!(all.today.totals.total_tokens, 1120);
        assert_eq!(all.today.codebuddy.total_tokens, 20);
        assert_eq!(all.workbuddy_sessions, 1);
        let (only, _) = mgr.local_token_usage(Some("workbuddy"), true);
        assert_eq!(only.today.totals, only.today.workbuddy);
        assert_eq!(only.today.workbuddy.input_tokens, 400);
        assert_eq!(only.today.workbuddy.cached_input_tokens, 600);
        assert_eq!(only.today.workbuddy.output_tokens, 100);
        assert_eq!(only.today.daily.last().unwrap().workbuddy_tokens, 1100);
        let requests = query(home, "workbuddy");
        assert_eq!(requests.total_rows, 1);
        assert_eq!(requests.rows[0].model, "hy4dev");
        assert_eq!(requests.rows[0].total_tokens, 1100);
        assert_eq!(query(home, "all").total_rows, 2);
        assert_eq!(fs::read(db).unwrap(), before);
        fs::remove_file(main).unwrap();
        let after = query(home, "workbuddy");
        assert_eq!(after.total_rows, 1);
        assert_eq!(after.rows[0].total_tokens, 1050);
        assert_eq!(
            mgr.local_token_usage(Some("workbuddy"), true)
                .0
                .today
                .totals
                .total_tokens,
            1050
        );
    }

    #[test]
    fn workbuddy_works_without_db_and_only_invalidates_changed_session_models() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let wb = home.join(".WorkBuddy");
        let proj = wb.join("projects/p");
        fs::create_dir_all(&proj).unwrap();
        let ts = Utc::now().timestamp_millis();
        let mut row = json!({"id":"turn","type":"message","timestamp":ts,
            "message":{"usage":{"input_tokens":94,"cache_read_input_tokens":120,"output_tokens":2}}});
        let mut lines = vec![row.to_string()];
        row["type"] = json!("model-usage");
        row["id"] = json!("billing");
        lines.push(row.to_string());
        lines.push(json!({"id":"raw","type":"message","timestamp":ts,
            "providerData":{"model":"hy-model","rawUsage":{"prompt_tokens":15,"completion_tokens":5}}}).to_string());
        fs::write(proj.join("s1.jsonl"), lines.join("\n")).unwrap();
        let db = wb.join("workbuddy.db");
        let requests = query(home, "workbuddy");
        assert_eq!(requests.total_rows, 2);
        assert!(requests.rows.iter().any(|r| r.model == "workbuddy-unknown"
            && r.input_tokens == 0
            && r.cached_input_tokens == 94
            && r.total_tokens == 96));
        assert!(requests
            .rows
            .iter()
            .any(|r| r.model == "hy-model" && r.total_tokens == 20));
        assert!(!db.exists());
        let conn = Connection::open(db).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT,model TEXT);
            INSERT INTO sessions VALUES ('s1','hy4dev');",
        )
        .unwrap();
        let stamp = || workbuddy_quota::files(&wb, SystemTime::UNIX_EPOCH)[0].model_stamp(0);
        let first = stamp();
        conn.execute_batch("INSERT INTO sessions VALUES ('other','unrelated');")
            .unwrap();
        assert_eq!(first, stamp());
        conn.execute_batch("UPDATE sessions SET model='hy-new' WHERE id='s1';")
            .unwrap();
        assert_ne!(first, stamp());
        let changed = query(home, "workbuddy");
        assert!(changed.rows.iter().any(|r| r.model == "hy-new"));
    }

    fn varint(mut n: usize, out: &mut Vec<u8>) {
        while n >= 128 {
            out.push((n as u8) | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }

    // Encode just the structured clone types used in the desktop fixtures.
    fn write_v8(out: &mut Vec<u8>, value: &serde_json::Value) {
        match value {
            serde_json::Value::String(s) => {
                assert!(s.is_ascii());
                out.push(b'"');
                varint(s.len(), out);
                out.extend_from_slice(s.as_bytes());
            }
            serde_json::Value::Number(n) => {
                out.push(b'N');
                out.extend_from_slice(&n.as_f64().unwrap().to_le_bytes());
            }
            serde_json::Value::Null => out.push(b'0'),
            serde_json::Value::Object(o) => {
                out.push(b'o');
                for (k, v) in o {
                    write_v8(out, &json!(k));
                    write_v8(out, v);
                }
                out.push(b'{');
                varint(o.len(), out);
            }
            _ => panic!("unsupported fixture value"),
        }
    }

    // V8 v15 structured clone with Blink trailer.
    fn value(ts: i64, messages: u32) -> Vec<u8> {
        let mut v = vec![0xff, 15];
        let usage = json!({
            "system_prompt":20, "messages":messages, "skills":2,
            "tools":3, "total_window_size":256000
        });
        write_v8(
            &mut v,
            &json!({"extra":{
                "conversation_id":"private-session","message_id":"private-message",
                "create_time_ms":null,"create_time":ts,
                "ext":{"model_id":"38","context_window_usage":usage.to_string()}
            }}),
        );
        let mut blink = vec![0xff, 21, 0xfe];
        blink.extend_from_slice(&(15 + v.len() as u64).to_be_bytes());
        blink.extend_from_slice(&3u32.to_be_bytes());
        blink.extend(v);
        blink.extend([1, 2, 3]);
        let mut out = vec![1, 0xff, 17, 2];
        out.extend(snap::raw::Encoder::new().compress_vec(&blink).unwrap());
        out
    }

    fn checksum(data: &[u8]) -> [u8; 4] {
        crc32c::crc32c(data)
            .rotate_right(15)
            .wrapping_add(0xa282ead8)
            .to_le_bytes()
    }

    fn wal(value: &[u8]) -> Vec<u8> {
        let mut batch = vec![0; 8];
        batch.extend(1u32.to_le_bytes());
        batch.push(1);
        varint(32730, &mut batch);
        batch.resize(batch.len() + 32730, 1);
        varint(value.len(), &mut batch);
        batch.extend(value);
        let mut out = vec![];
        for (kind, part) in [(2, &batch[..32761]), (4, &batch[32761..])] {
            let mut data = vec![kind];
            data.extend_from_slice(part);
            out.extend(checksum(&data));
            out.extend((part.len() as u16).to_le_bytes());
            out.extend(data);
        }
        out
    }

    fn sstable(value: &[u8]) -> Vec<u8> {
        fn block(data: &[u8], out: &mut Vec<u8>) -> Vec<u8> {
            let mut b = vec![0, 1];
            varint(data.len(), &mut b);
            b.push(b'k');
            b.extend(data);
            b.extend(0u32.to_le_bytes());
            b.extend(1u32.to_le_bytes());
            let mut compressed = snap::raw::Encoder::new().compress_vec(&b).unwrap();
            let mut handle = Vec::new();
            varint(out.len(), &mut handle);
            varint(compressed.len(), &mut handle);
            compressed.push(1);
            out.extend(&compressed);
            out.extend(checksum(&compressed));
            handle
        }
        let mut out = Vec::new();
        let h = block(value, &mut out);
        let index = block(&h, &mut out);
        let mut footer = vec![0, 0];
        footer.extend(index);
        footer.resize(40, 0);
        out.extend(footer);
        out.extend(0xdb4775248b80fb57u64.to_le_bytes());
        out
    }

    #[test]
    fn doubao_live_wal_resume_tables_profiles_and_deleted_history() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let roots = ScanRoots::under_home(home);
        let desktop = &roots.desktop;
        assert!(desktop.snapshot(PROVIDER_DOUBAOWORK).is_err());
        let db = |root: &Path, profile: &str| {
            root.join(profile)
                .join("IndexedDB/chrome_doubaowork-chat_0.indexeddb.leveldb")
        };
        let mac = db(
            &home.join("Library/Application Support/DoubaoWork"),
            "Profile 2",
        );
        let win = db(&home.join("AppData/Local/DoubaoWork/User Data"), "Default");
        let ts = Utc::now().timestamp_millis();
        fs::create_dir_all(&win).unwrap();
        assert!(desktop
            .snapshot(PROVIDER_DOUBAOWORK)
            .unwrap()
            .groups
            .is_empty());
        let log = win.join("000001.log");
        let bytes = wal(&value(ts, 75));
        let cut = bytes.len() - 8;
        fs::write(&log, &bytes[..cut]).unwrap();
        doubaowork_quota::refresh(desktop);
        assert!(!desktop.capture_path.exists());
        fs::OpenOptions::new()
            .append(true)
            .open(&log)
            .unwrap()
            .write_all(&bytes[cut..])
            .unwrap();
        let (live, incomplete) = doubaowork_quota::replay_records(desktop);
        assert!(!incomplete);
        assert_eq!(live.len(), 1);
        assert!(!desktop.capture_path.exists());
        doubaowork_quota::refresh(desktop);
        assert_eq!(
            doubaowork_quota::read_captured(&desktop.capture_path)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(fs::read(&log).unwrap(), bytes);
        fs::create_dir_all(&mac).unwrap();
        fs::write(mac.join("000001.ldb"), sstable(&value(ts, 75))).unwrap();
        fs::write(mac.join("000002.sst"), sstable(&value(ts, 125))).unwrap();
        let before_replay = fs::read(&desktop.capture_path).unwrap();
        let (merged, incomplete) = doubaowork_quota::replay_records(desktop);
        assert!(!incomplete);
        assert_eq!(merged.len(), 2);
        assert_eq!(fs::read(&desktop.capture_path).unwrap(), before_replay);
        let mut bad = wal(&value(ts, 999));
        bad[0] ^= 1;
        fs::write(mac.join("000003.log"), bad).unwrap();
        let other = mac.with_file_name("chrome_other_0.indexeddb.leveldb");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("000001.log"), wal(&value(ts, 888))).unwrap();
        let mgr = index(home);
        let (all, _) = mgr.local_token_usage(None, true);
        assert_eq!(all.today.totals.total_tokens, 250);
        assert_eq!(all.doubaowork_sessions, 1);
        assert_eq!(all.today.doubaowork.turns, 2);
        assert_eq!(all.today.doubaowork.output_tokens, 0);
        assert_eq!(all.today.doubaowork.cached_input_tokens, 0);
        fs::remove_dir_all(mac).unwrap();
        fs::remove_dir_all(win).unwrap();
        let fresh = index(home);
        assert_eq!(
            fresh
                .local_token_usage(Some("doubaowork"), true)
                .0
                .today
                .totals
                .input_tokens,
            250
        );
        assert_eq!(
            fresh
                .heatmap_token_usage(true, |_| {})
                .0
                .daily
                .last()
                .unwrap()
                .doubaowork
                .total_tokens,
            250
        );
        let requests = query(home, "doubaowork");
        assert_eq!(requests.total_rows, 2);
        assert_eq!(requests.summary.timed_requests, 0);
        assert!(requests
            .rows
            .iter()
            .all(|r| r.model == "doubao-model-38" && r.output_tokens == 0));
        let raw = fs::read(&desktop.capture_path).unwrap();
        assert!(!raw.windows(8).any(|s| s == b"private-"));
    }

    #[test]
    fn doubao_external_blob_is_deduplicated_against_table_data() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = ScanRoots::under_home(tmp.path());
        let desktop = &roots.desktop;
        let db =
            desktop.doubao[0].join("Default/IndexedDB/chrome_doubaowork-chat_0.indexeddb.leveldb");
        fs::create_dir_all(&db).unwrap();
        let blob = db.with_extension("blob").join("1/00");
        fs::create_dir_all(&blob).unwrap();
        let bytes = value(Utc::now().timestamp_millis(), 75);
        fs::write(blob.join("2"), &bytes[1..]).unwrap();
        doubaowork_quota::refresh(desktop);
        let captured = doubaowork_quota::read_captured(&desktop.capture_path).unwrap();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].totals.input_tokens, 100);
        fs::write(db.join("000002.ldb"), sstable(&bytes)).unwrap();
        doubaowork_quota::refresh(desktop);
        assert_eq!(
            doubaowork_quota::read_captured(&desktop.capture_path).unwrap(),
            captured
        );
    }

    #[test]
    #[ignore = "read-only smoke on a machine with desktop app history"]
    fn desktop_log_smoke() {
        let tmp = tempfile::tempdir().unwrap();
        let mut roots = Roots::from_env();
        roots.capture_path = tmp.path().join("capture.sqlite");
        for id in [PROVIDER_WORKBUDDY, PROVIDER_DOUBAOWORK] {
            let files = roots.files(id, SystemTime::UNIX_EPOCH);
            let mut rows = Vec::new();
            for file in &files {
                rows.extend(file.read(id).unwrap());
            }
            let mut events = Vec::new();
            let sessions = project(id, rows.iter(), NaiveDate::MIN, &mut events);
            eprintln!(
                "{id}: files={} sessions={sessions} requests={} tokens={}",
                files.len(),
                events.len(),
                events.iter().map(|r| r.totals.total_tokens).sum::<u64>()
            );
            for e in events {
                assert_eq!(
                    e.totals.total_tokens,
                    e.totals.input_tokens
                        + e.totals.cached_input_tokens
                        + e.totals.output_tokens
                        + e.totals.reasoning_tokens
                );
            }
        }
    }

    fn aged_write(path: &Path, data: String, age: u64) {
        fs::write(path, data).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
    }

    #[test]
    fn workbuddy_larger_rewrite_restores_unchanged_sibling() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let proj = home.join(".workbuddy/projects/p");
        fs::create_dir_all(&proj).unwrap();
        let a = proj.join("a.jsonl");
        let b = proj.join("b.jsonl");
        let ts = Utc::now().timestamp_millis();
        let row = |id: &str, output| {
            json!({"id":id,"sessionId":"s","type":"message","timestamp":ts,"message":{"model":"test","usage":{"input_tokens":100,"output_tokens":output}}}).to_string()
        };
        aged_write(&a, row("shared", 50), 40);
        aged_write(&b, row("shared", 25), 40);
        assert_eq!(query(home, "workbuddy").rows[0].total_tokens, 150);
        aged_write(
            &a,
            format!("{}\n{}\n", row("new1", 20), row("new2", 30)),
            15,
        );
        let r = query(home, "workbuddy");
        let t = index(home)
            .local_token_usage(Some("workbuddy"), true)
            .0
            .today
            .totals;
        assert_eq!((t.turns, t.total_tokens), (3, 375));
        assert_eq!(r.rows.len() as u64, t.turns);
        assert_eq!(
            r.rows.iter().map(|e| e.total_tokens).sum::<u64>(),
            t.total_tokens
        );
    }

    #[test]
    fn workbuddy_model_cache_follows_session_id_in_copied_transcripts() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let wb = home.join(".workbuddy");
        let proj = wb.join("projects/p");
        fs::create_dir_all(&proj).unwrap();
        let db = wb.join("workbuddy.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions(id TEXT, model TEXT);
             INSERT INTO sessions VALUES('copy','different'),('real','model-1');",
        )
        .unwrap();
        let row = json!({"id":"m","sessionId":"real","type":"message",
            "timestamp":Utc::now().timestamp_millis(),
            "message":{"usage":{"input_tokens":100,"output_tokens":20}}});
        aged_write(&proj.join("copy.jsonl"), row.to_string(), 40);
        let assert_model = |expected: &str| {
            assert_eq!(query(home, "workbuddy").rows[0].model, expected);
            let tokens = index(home).local_token_usage(Some("workbuddy"), true).0;
            assert_eq!(tokens.today.models[0].model, expected);
        };
        assert_model("model-1");
        conn.execute_batch("UPDATE sessions SET model='model-2' WHERE id='real'")
            .unwrap();
        assert_model("model-2");
    }

    #[test]
    fn workbuddy_reads_live_wal_without_creating_sidecars_on_closed_db() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let wb = home.join(".workbuddy");
        let proj = wb.join("projects/p");
        fs::create_dir_all(&proj).unwrap();
        let db = wb.join("workbuddy.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE sessions(id TEXT,model TEXT);
             INSERT INTO sessions VALUES('s','model-1');",
        )
        .unwrap();
        let row = json!({"id":"m","type":"message","timestamp":Utc::now().timestamp_millis(),
            "message":{"usage":{"input_tokens":10}}});
        fs::write(proj.join("s.jsonl"), row.to_string()).unwrap();
        let read = || {
            let files = workbuddy_quota::files(&wb, SystemTime::UNIX_EPOCH);
            assert_eq!(
                files[0].read(PROVIDER_WORKBUDDY).unwrap()[0].model,
                "model-1"
            );
        };
        let wal = wb.join("workbuddy.db-wal");
        let before = fs::read(&wal).unwrap();
        read();
        assert_eq!(fs::read(&wal).unwrap(), before);
        drop(conn);
        let before = fs::read(&db).unwrap();
        read();
        assert_eq!(fs::read(&db).unwrap(), before);
        assert!(!wal.exists() && !wb.join("workbuddy.db-shm").exists());
    }

    #[test]
    fn upgrade_reassigns_only_workbuddy_aliases_and_preserves_codebuddy_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let proj = home.join(".workbuddy/projects/p");
        fs::create_dir_all(&proj).unwrap();
        let ts = (Utc::now() - chrono::Duration::days(26)).timestamp_millis();
        let mut t = json!({"id":"m","sessionId":"s","timestamp":ts,"type":"message",
            "providerData":{"model":"hy-model"},
            "message":{"usage":{"input_tokens":90,"output_tokens":10}}});
        aged_write(&proj.join("s.jsonl"), t.to_string(), 26 * 86400);
        let other = home.join(".codebuddy/projects/p/other.jsonl");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        t["id"] = json!("unrelated");
        t["message"]["usage"]["input_tokens"] = json!(10);
        aged_write(&other, t.to_string(), 26 * 86400);
        let mut old = ScanRoots::under_home(home);
        old.codebuddy_projects_dirs
            .push(home.join(".workbuddy/projects"));
        old.desktop.workbuddy = None;
        let legacy =
            TokenIndexManager::with_config(home.join("tokens.zst"), Some(old), Duration::ZERO);
        let first = legacy.local_token_usage(None, true).0;
        assert_eq!(first.last_30d.codebuddy.total_tokens, 120);
        drop(legacy);
        fs::remove_file(other).unwrap();
        let upgraded = index(home).local_token_usage(None, true).0;
        assert_eq!(upgraded.last_30d.workbuddy.total_tokens, 100);
        assert_eq!(upgraded.last_30d.codebuddy.total_tokens, 20);
        assert_eq!(upgraded.last_30d.totals.total_tokens, 120);
    }

    #[test]
    fn workbuddy_raw_usage_handles_missing_models_and_zero_placeholders() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let wb = home.join(".workbuddy");
        let proj = wb.join("projects/p");
        fs::create_dir_all(&proj).unwrap();
        let conn = Connection::open(wb.join("workbuddy.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions(id TEXT, model TEXT);
             INSERT INTO sessions VALUES('s','hy-model');",
        )
        .unwrap();
        let t = json!({"id":"m","sessionId":"s","timestamp":Utc::now().timestamp_millis(),
            "type":"message","providerData":{"rawUsage":{"prompt_tokens":90,"completion_tokens":10}}});
        let mut placeholder = t.clone();
        placeholder["id"] = json!("other");
        placeholder["message"] = json!({"usage":{"input_tokens":0,"output_tokens":0}});
        aged_write(&proj.join("s.jsonl"), format!("{t}\n{placeholder}"), 30);
        let a = index(home).local_token_usage(Some("workbuddy"), true).0;
        assert_eq!(a.today.totals.total_tokens, 200);
        assert_eq!(a.today.models[0].model, "hy-model");
        let requests = query(home, "workbuddy");
        assert_eq!(requests.total_rows, 2);
        assert!(requests
            .rows
            .iter()
            .all(|r| r.model == "hy-model" && r.total_tokens == 100));
    }

    #[test]
    fn workbuddy_equal_totals_prefer_model_and_cache_breakdown() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let proj = home.join(".workbuddy/projects/p");
        fs::create_dir_all(&proj).unwrap();
        let ts = Utc::now().timestamp_millis();
        let a = json!({"id":"m","sessionId":"s","timestamp":ts,"type":"message","message":{"usage":{"input_tokens":1000,"output_tokens":100}}});
        let mut b = a.clone();
        b["providerData"] = json!({"model":"hy4dev"});
        b["message"]["usage"]["cache_read_input_tokens"] = json!(600);
        aged_write(&proj.join("s.jsonl"), format!("{a}\n{b}\n{a}\n"), 20);
        let r = query(home, "workbuddy");
        let t = index(home)
            .local_token_usage(Some("workbuddy"), true)
            .0
            .today;
        assert_eq!(t.totals.cached_input_tokens, 600);
        assert_eq!(t.models[0].model, "hy4dev");
        assert_eq!(r.rows[0].cached_input_tokens, t.totals.cached_input_tokens);
        assert_eq!(r.rows[0].model, t.models[0].model);
    }

    fn usage_wal(fields: serde_json::Value) -> Vec<u8> {
        let root = json!({"state":{"mainTaskDataMap":{"task":{"receivedMessages":{"m":{"extra":fields}}}}}});
        let mut out = vec![1, 0xff, 21, 0xfe];
        out.resize(16, 0);
        out.extend([0xff, 15]);
        write_v8(&mut out, &root);
        wal(&out)
    }

    fn doubao_ingest(values: &[serde_json::Value], origin: &str) -> u64 {
        let tmp = tempfile::tempdir().unwrap();
        let roots = ScanRoots::under_home(tmp.path());
        let db = roots.desktop.doubao[0]
            .join("Profile 2/IndexedDB")
            .join(format!("{origin}.indexeddb.leveldb"));
        fs::create_dir_all(&db).unwrap();
        for (i, data) in values.iter().enumerate() {
            fs::write(db.join(format!("{i:06}.log")), usage_wal(data.clone())).unwrap();
            doubaowork_quota::refresh(&roots.desktop);
        }
        index(tmp.path())
            .local_token_usage(Some("doubaowork"), true)
            .0
            .today
            .totals
            .input_tokens
    }

    const WORK_ORIGIN: &str = "chrome_doubaowork-chat_0";

    #[test]
    fn doubao_stream_uses_stable_identity_across_updates() {
        let ts = Utc::now().timestamp_millis();
        let values: Vec<_> = (0..3)
            .map(|i| {
                json!({
                    "conversation_id":"c", "update_time_ms":ts-i,
                    "ext":{"context_window_usage":{"messages":100}}
                })
            })
            .collect();
        let mut ctrl = values.clone();
        for v in &mut ctrl {
            v["message_id"] = json!("m");
        }
        let known = doubao_ingest(&ctrl, WORK_ORIGIN);
        let no_id = doubao_ingest(&values, WORK_ORIGIN);
        assert_eq!(known, 100);
        assert_eq!(no_id, 100);
        let mut pending = values[0].clone();
        pending["local_message_id"] = json!("local");
        let mut sent = pending.clone();
        sent["message_id"] = json!("server");
        assert_eq!(doubao_ingest(&[pending, sent], WORK_ORIGIN), 100);
    }

    #[test]
    fn doubao_optional_fields_match_in_object_and_string_usage() {
        let usage =
            json!({"system_prompt":20,"messages":75,"tools":null,"skills":2,"total_tokens":97});
        let ts = Utc::now().timestamp_millis();
        let make = |v| json!({"conversation_id":"c","message_id":"m","create_time":ts,"ext":{"context_window_usage":v}});
        let string = doubao_ingest(&[make(json!(usage.to_string()))], WORK_ORIGIN);
        let object = doubao_ingest(&[make(usage)], WORK_ORIGIN);
        assert_eq!(object, 97);
        assert_eq!(string, object);
    }

    #[test]
    fn doubao_work_accepts_both_indexeddb_origins() {
        let v = [
            json!({"conversation_id":"c","message_id":"m","create_time":Utc::now().timestamp_millis(),"ext":{"context_window_usage":{"messages":100}}}),
        ];
        let standard = doubao_ingest(&v, WORK_ORIGIN);
        let reference = doubao_ingest(&v, "chrome_doubao-chat_0");
        assert_eq!(standard, 100);
        assert_eq!(reference, standard);
    }
}
