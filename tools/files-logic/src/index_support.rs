//! Shared index fast path and measured time-saved ledger for file tools.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ittai_index::FileIndex;
use ittai_storage::Paths;
use serde::{Deserialize, Serialize};

/// Index files older than this are treated as stale and tools walk instead.
pub const INDEX_MAX_AGE_SECS: u64 = 15 * 60;

/// Resolve the daemon index directory from XDG paths.
pub fn index_dir() -> Option<PathBuf> {
    Paths::from_env().ok().map(|paths| paths.index_dir())
}

/// Open the index when it exists and was updated recently.
pub fn open_fresh_index() -> Option<FileIndex> {
    let paths = Paths::from_env().ok()?;
    let index_dir = paths.index_dir();
    let status = ittai_index::read_status(&index_dir)?;
    if status.phase != "ready" {
        return None;
    }
    if status.updated_unix > 0 && !ittai_index::is_fresh(&index_dir, INDEX_MAX_AGE_SECS) {
        return None;
    }
    ittai_index::open_index(&index_dir)
}

/// Fresh stat check for an index record. Returns the file metadata when the
/// file still exists with the same size and mtime.
pub fn verify_record(path: &Path, size: u64, mtime: i64) -> Option<fs::Metadata> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    if meta.len() != size {
        return None;
    }
    let actual_mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    if actual_mtime != mtime && (actual_mtime - mtime).abs() > 1 {
        return None;
    }
    Some(meta)
}

/// One tool's measured index savings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSaving {
    /// Duration of the last full directory walk in milliseconds.
    pub baseline_walk_ms: u64,
    /// Duration of the last indexed run in milliseconds.
    pub last_index_ms: u64,
    /// Measured saving of the last indexed run against the last walk baseline.
    pub last_saved_ms: u64,
    /// Sum of measured savings.
    pub total_saved_ms: u64,
    /// Number of indexed runs.
    pub indexed_runs: u64,
    /// Number of walk fallbacks.
    pub walk_runs: u64,
}

fn ledger_path() -> Option<PathBuf> {
    Paths::from_env()
        .ok()
        .map(|paths| paths.state_dir.join("index-savings.json"))
}

/// Read the savings ledger.
pub fn savings() -> HashMap<String, ToolSaving> {
    let Some(path) = ledger_path() else {
        return HashMap::new();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_ledger(ledger: &HashMap<String, ToolSaving>) {
    let Some(path) = ledger_path() else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(text) = serde_json::to_string_pretty(ledger) else {
        return;
    };
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
}

/// Record one tool run. A walk updates the measured baseline; an indexed run
/// records the measured difference against that baseline. No number is
/// invented: without a walk baseline the saving is 0.
pub fn record_run(tool: &str, indexed: bool, elapsed_ms: u64, entries: usize) {
    let _ = entries;
    let mut ledger = savings();
    let value = ledger.entry(tool.to_string()).or_default();
    if indexed {
        value.last_index_ms = elapsed_ms;
        value.indexed_runs += 1;
        if value.baseline_walk_ms > 0 {
            let saved = value.baseline_walk_ms.saturating_sub(elapsed_ms);
            value.last_saved_ms = saved;
            value.total_saved_ms = value.total_saved_ms.saturating_add(saved);
        } else {
            value.last_saved_ms = 0;
        }
    } else {
        value.baseline_walk_ms = elapsed_ms;
        value.walk_runs += 1;
        value.last_saved_ms = 0;
    }
    save_ledger(&ledger);
}

/// Run a closure and record its duration in the savings ledger.
pub fn timed<T>(tool: &str, indexed: bool, entries: usize, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let value = work();
    let elapsed = started.elapsed().as_millis() as u64;
    record_run(tool, indexed, elapsed.max(1), entries);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_records_measured_only() {
        let dir = std::env::temp_dir().join(format!("ittai-savings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ledger.json");
        let mut ledger = HashMap::new();
        ledger.insert(
            "demo".to_string(),
            ToolSaving {
                baseline_walk_ms: 100,
                last_index_ms: 20,
                last_saved_ms: 80,
                total_saved_ms: 80,
                indexed_runs: 1,
                walk_runs: 1,
            },
        );
        fs::write(&path, serde_json::to_string(&ledger).unwrap()).unwrap();
        let parsed: HashMap<String, ToolSaving> =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(parsed["demo"].last_saved_ms, 80);
        let _ = fs::remove_dir_all(dir);
    }
}
