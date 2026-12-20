//! Large File Finder and Old File Finder. Both read the file index when it is
//! fresh, verify every row with a fresh stat, and fall back to a directory
//! walk when the index is missing or stale.

use std::path::{Path, PathBuf};

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// One found file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundFile {
    /// File path.
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
    /// Modified time in Unix seconds.
    pub modified: i64,
}

fn walk_files(folder: &Path, warnings: &mut Vec<String>) -> Vec<FoundFile> {
    let mut stack = vec![folder.to_path_buf()];
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                warnings.push(format!("cannot read folder {}: {error}", dir.display()));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_secs() as i64)
                .unwrap_or(0);
            files.push(FoundFile {
                path,
                size: meta.len(),
                modified,
            });
        }
    }
    files
}

fn index_ready() -> bool {
    crate::index_support::open_fresh_index().is_some()
}

/// Find files at or above `min_size` bytes, largest first.
pub fn find_large(
    folder: &Path,
    min_size: u64,
    limit: usize,
    warnings: &mut Vec<String>,
) -> Result<Vec<FoundFile>, String> {
    if !folder.is_dir() {
        return Err(format!("not a folder: {}", folder.display()));
    }
    if let Some(index) = crate::index_support::open_fresh_index()
        && let Ok(records) =
            index.files_by_size(Some(folder), min_size, limit.saturating_mul(4).max(limit))
    {
        let mut found: Vec<FoundFile> = records
            .into_iter()
            .filter(|record| {
                crate::index_support::verify_record(&record.path, record.size, record.mtime)
                    .is_some()
            })
            .map(|record| FoundFile {
                path: record.path,
                size: record.size,
                modified: record.mtime,
            })
            .collect();
        found.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
        found.truncate(limit);
        if !found.is_empty() || min_size > 0 {
            return Ok(found);
        }
    }
    let mut files = walk_files(folder, warnings);
    files.retain(|file| file.size >= min_size);
    files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    files.truncate(limit);
    Ok(files)
}

/// Find files modified before `before_unix`, oldest first.
pub fn find_old(
    folder: &Path,
    before_unix: i64,
    limit: usize,
    warnings: &mut Vec<String>,
) -> Result<Vec<FoundFile>, String> {
    if !folder.is_dir() {
        return Err(format!("not a folder: {}", folder.display()));
    }
    if let Some(index) = crate::index_support::open_fresh_index()
        && let Ok(records) = index.files_older_than(
            Some(folder),
            before_unix,
            limit.saturating_mul(4).max(limit),
        )
    {
        let mut found: Vec<FoundFile> = records
            .into_iter()
            .filter(|record| {
                crate::index_support::verify_record(&record.path, record.size, record.mtime)
                    .is_some()
            })
            .map(|record| FoundFile {
                path: record.path,
                size: record.size,
                modified: record.mtime,
            })
            .collect();
        found.sort_by_key(|file| file.modified);
        found.truncate(limit);
        if !found.is_empty() {
            return Ok(found);
        }
    }
    let mut files = walk_files(folder, warnings);
    files.retain(|file| file.modified > 0 && file.modified < before_unix);
    files.sort_by_key(|file| file.modified);
    files.truncate(limit);
    Ok(files)
}

/// Run a finder and record the measured saving in the ledger.
pub fn run_finder(
    tool: &str,
    folder: &Path,
    kind: FinderKind,
    threshold: u64,
    limit: usize,
) -> Result<(Vec<FoundFile>, bool, Vec<String>), String> {
    let indexed = index_ready();
    let mut warnings = Vec::new();
    let found = crate::index_support::timed(tool, indexed, 0, || match kind {
        FinderKind::Large => find_large(folder, threshold, limit, &mut warnings),
        FinderKind::Old => find_old(folder, threshold as i64, limit, &mut warnings),
    })?;
    Ok((found, indexed, warnings))
}

/// Which finder to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinderKind {
    /// Files above a size threshold.
    Large,
    /// Files older than a date.
    Old,
}

fn parse_flags(flags: &[String]) -> (Option<PathBuf>, Option<u64>, Option<i64>, usize) {
    let folder = crate::flag_value(flags, "folder")
        .or_else(|| crate::flag_value(flags, "path"))
        .map(PathBuf::from);
    let limit = crate::flag_value(flags, "limit")
        .and_then(|value| value.parse().ok())
        .unwrap_or(100);
    let min_size = crate::flag_value(flags, "min-size")
        .or_else(|| crate::flag_value(flags, "min-bytes"))
        .and_then(|value| value.parse().ok());
    let before_days =
        crate::flag_value(flags, "before-days").and_then(|value| value.parse::<i64>().ok());
    let before = crate::flag_value(flags, "before")
        .and_then(|value| value.parse::<i64>().ok())
        .or_else(|| before_days.map(|days| crate::now_unix() - days.saturating_mul(86_400)));
    (folder, min_size, before, limit)
}

/// Headless large file finder.
pub fn run_large_headless(flags: &[String]) -> Result<JsonValue, String> {
    let (folder, min_size, _, limit) = parse_flags(flags);
    let folder = folder.unwrap_or_else(crate::downloads_dir);
    let (found, indexed, warnings) = run_finder(
        "large-file-finder",
        &folder,
        FinderKind::Large,
        min_size.unwrap_or(10 * 1024 * 1024),
        limit,
    )?;
    Ok(json!({
        "tool": "large-file-finder",
        "folder": folder,
        "indexed": indexed,
        "count": found.len(),
        "files": found,
        "warnings": warnings,
    }))
}

/// Headless old file finder.
pub fn run_old_headless(flags: &[String]) -> Result<JsonValue, String> {
    let (folder, _, before, limit) = parse_flags(flags);
    let folder = folder.unwrap_or_else(crate::downloads_dir);
    let before = before.unwrap_or_else(|| crate::now_unix() - 365 * 86_400);
    let (found, indexed, warnings) = run_finder(
        "old-file-finder",
        &folder,
        FinderKind::Old,
        before as u64,
        limit,
    )?;
    Ok(json!({
        "tool": "old-file-finder",
        "folder": folder,
        "before_unix": before,
        "indexed": indexed,
        "count": found.len(),
        "files": found,
        "warnings": warnings,
    }))
}

/// Human-readable date for an old-file row.
pub fn format_modified(unix: i64) -> String {
    if unix <= 0 {
        return "-".into();
    }
    let Ok(ts) = jiff::Timestamp::from_second(unix) else {
        return unix.to_string();
    };
    ts.to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d %H:%M")
        .to_string()
}

/// Spec for the large file finder.
pub fn large_spec() -> ToolSpec {
    ToolSpec {
        id: "large-file-finder".into(),
        name: "Large File Finder".into(),
        short_description: "Find the largest files in a folder".into(),
        long_description: "Reads the local file index when it is fresh, checks each row with a fresh stat, and walks the folder when the index is missing or stale. Lists largest files first with size and path.".into(),
        category: ToolCategory::Files,
        keywords: vec!["large".into(), "big".into(), "disk".into(), "space".into(), "files".into()],
        icon: "folder-size".into(),
        launch: LaunchTarget {
            binary: "ittai".into(),
            args: vec!["tool".into(), "large-file-finder".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities {
            portals: vec![],
            binaries: vec![],
        },
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Spec for the old file finder.
pub fn old_spec() -> ToolSpec {
    ToolSpec {
        id: "old-file-finder".into(),
        name: "Old File Finder".into(),
        short_description: "Find files you have not changed in a long time".into(),
        long_description: "Reads the local file index when it is fresh, checks each row with a fresh stat, and walks the folder when the index is missing or stale. Lists the oldest files first with modified date and path.".into(),
        category: ToolCategory::Files,
        keywords: vec!["old".into(), "stale".into(), "archive".into(), "cleanup".into(), "files".into()],
        icon: "clock".into(),
        launch: LaunchTarget {
            binary: "ittai".into(),
            args: vec!["tool".into(), "old-file-finder".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities {
            portals: vec![],
            binaries: vec![],
        },
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = crate::test_temp_dir("finders", name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn specs_validate_and_fallback_walk_finds_files() {
        large_spec().validate().unwrap();
        old_spec().validate().unwrap();
        let dir = temp_dir("walk");
        std::fs::write(dir.join("big.bin"), vec![0u8; 5000]).unwrap();
        std::fs::write(dir.join("small.bin"), vec![0u8; 10]).unwrap();
        let mut warnings = Vec::new();
        let large = find_large(&dir, 1000, 10, &mut warnings).unwrap();
        assert_eq!(large.len(), 1);
        assert_eq!(large[0].path, dir.join("big.bin"));
        let old = find_old(&dir, i64::MAX, 10, &mut warnings).unwrap();
        assert!(!old.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
