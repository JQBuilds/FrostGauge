//! Doubao Work deletes completed tasks from Chromium IndexedDB. Capture
//! transient usage while VibeBar is running, independently of tray settings.
//! The only writable database here belongs to VibeBar and contains no text
//! from the conversation, raw keys, or profile paths.
mod context;
mod leveldb;

use crate::desktop_usage::{Record, Roots};
use crate::token_usage::TokenTotals;
use rusqlite::{params, Connection, OpenFlags};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

const DATABASES: [&str; 2] = [
    "chrome_doubaowork-chat_0.indexeddb.leveldb",
    "chrome_doubao-chat_0.indexeddb.leveldb",
];
const MAX_FILE_SIZE: u64 = 64 * 1024 * 1024;

pub fn stores(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let idb = entry.path().join("IndexedDB");
            idb.symlink_metadata().ok()?.is_dir().then_some(idb)
        })
        .flat_map(|idb| DATABASES.map(|name| idb.join(name)))
        .filter(|db| db.symlink_metadata().is_ok_and(|m| m.is_dir()))
}

fn files(dir: &Path, depth: usize, blob: bool, paths: &mut Vec<(PathBuf, bool)>) {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = e.file_type() else {
            continue;
        };
        let path = e.path();
        if kind.is_dir() && depth > 0 {
            files(&path, depth - 1, blob, paths);
        }
        if kind.is_file()
            && (blob
                || matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("log" | "ldb" | "sst")
                ))
        {
            paths.push((path, blob));
        }
    }
}

#[derive(Clone, Copy)]
struct Cursor {
    modified: SystemTime,
    len: u64,
    offset: u64,
    first: [u8; 7],
}

fn scan(
    path: &Path,
    blob: bool,
    old: Option<Cursor>,
    rows: &mut HashMap<String, Record>,
) -> io::Result<Cursor> {
    let meta = path.symlink_metadata()?;
    let len = meta.len();
    if !meta.is_file() || len > MAX_FILE_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let modified = meta.modified()?;
    if let Some(prev) = old {
        if (prev.modified, prev.len) == (modified, len) {
            return Ok(prev);
        }
    }
    let mut file = File::open(path)?;
    let mut cursor = Cursor {
        modified,
        len,
        offset: 0,
        first: [0; 7],
    };
    let mut emit = |v: &[u8]| context::decode(v, rows);
    if !blob && path.extension().is_some_and(|e| e == "log") {
        if len >= 7 {
            file.read_exact(&mut cursor.first)?;
        }
        let offset = old
            .filter(|c| c.len < len && c.first == cursor.first)
            .map_or(0, |c| c.offset);
        cursor.offset = leveldb::wal(&mut file, offset, len, &mut emit)?;
    } else {
        let mut bytes = Vec::new();
        file.take(len).read_to_end(&mut bytes)?;
        if blob {
            leveldb::value(&bytes, true, &mut emit);
        } else {
            leveldb::table(&bytes, &mut emit);
        }
    }
    Ok(cursor)
}

fn save(path: &Path, rows: &HashMap<String, Record>) -> rusqlite::Result<()> {
    let mut conn = Connection::open(path)?;
    let tx = conn.transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS usage (
        id TEXT PRIMARY KEY, session TEXT NOT NULL, ts_ms INTEGER NOT NULL,
        model TEXT NOT NULL, input INTEGER NOT NULL
    ) WITHOUT ROWID",
    )?;
    {
        let mut stmt = tx.prepare("INSERT OR IGNORE INTO usage VALUES (?1,?2,?3,?4,?5)")?;
        for row in rows.values() {
            stmt.execute(params![
                row.id,
                row.session,
                row.ts_ms,
                row.model,
                row.totals.input_tokens
            ])?;
        }
    }
    tx.commit()
}

pub fn read_captured(path: &Path) -> rusqlite::Result<Vec<Record>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = conn.prepare("SELECT id,session,ts_ms,model,input FROM usage")?;
    let records = stmt.query_map([], |r| {
        let input_tokens = r.get(4)?;
        Ok(Record {
            id: r.get(0)?,
            session: r.get(1)?,
            ts_ms: r.get(2)?,
            model: r.get(3)?,
            totals: TokenTotals {
                input_tokens,
                total_tokens: input_tokens,
                turns: 1,
                ..Default::default()
            },
        })
    })?;
    records.collect()
}

type Cursors = HashMap<PathBuf, Cursor>;
// One writer for the background sampler, manual refresh and both indexes.
static SCANS: LazyLock<Mutex<HashMap<PathBuf, Cursors>>> = LazyLock::new(Default::default);

fn source_paths(roots: &Roots) -> Vec<(PathBuf, bool)> {
    let mut paths = Vec::new();
    for db in roots.doubao.iter().flat_map(|p| stores(p)) {
        files(&db, 0, false, &mut paths);
        files(&db.with_extension("blob"), 3, true, &mut paths);
    }
    paths
}

// Replay is a read-only snapshot. Include live tasks even between watcher
// ticks, without advancing its cursors or creating/updating the capture DB.
#[allow(dead_code)]
pub fn replay_records(roots: &Roots) -> (Vec<Record>, bool) {
    let mut incomplete = false;
    let mut rows = HashMap::new();
    if roots.capture_path.is_file() {
        match read_captured(&roots.capture_path) {
            Ok(captured) => rows.extend(captured.into_iter().map(|r| (r.id.clone(), r))),
            Err(_) => incomplete = true,
        }
    }
    for (path, blob) in source_paths(roots) {
        incomplete |= scan(&path, blob, None, &mut rows).is_err();
    }
    (rows.into_values().collect(), incomplete)
}

pub fn refresh(roots: &Roots) {
    let mut scans = SCANS.lock().unwrap_or_else(|e| e.into_inner());
    let paths = source_paths(roots);
    if paths.is_empty() {
        scans.remove(&roots.capture_path);
        return;
    }
    let previous = scans.entry(roots.capture_path.clone()).or_default();
    let mut next = Cursors::new();
    let mut rows = HashMap::new();
    for (path, blob) in paths {
        if let Ok(cursor) = scan(&path, blob, previous.get(&path).copied(), &mut rows) {
            next.insert(path, cursor);
        }
    }
    // Never advance a WAL cursor past data we couldn't persist.
    if !rows.is_empty() {
        let Some(dir) = roots.capture_path.parent() else {
            return;
        };
        if fs::create_dir_all(dir).is_err() || save(&roots.capture_path, &rows).is_err() {
            return;
        }
    }
    *previous = next;
}

pub fn start_watcher() {
    let roots = Roots::from_env();
    std::thread::spawn(move || loop {
        let active = roots.doubao.iter().any(|d| d.is_dir());
        if active {
            refresh(&roots);
        }
        std::thread::sleep(Duration::from_secs(if active { 3 } else { 30 }));
    });
}
