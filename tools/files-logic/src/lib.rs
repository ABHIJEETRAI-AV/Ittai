//! GUI-free logic for the files tool pack: bulk renamer, smart organizer,
//! duplicate finder and folder size analyzer. All file changes go through
//! `ittai-fileops` plans.

pub mod duplicates;
pub mod finders;
pub mod folder_size;
pub mod index_support;
pub mod media;
pub mod organizer;
pub mod renamer;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ittai_core::tool::ToolSpec;

/// Tool specs for this pack.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        renamer::spec(),
        organizer::spec(),
        duplicates::spec(),
        folder_size::spec(),
        finders::large_spec(),
        finders::old_spec(),
    ]
}

/// Current unix time in seconds.
pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Human-readable byte size.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// User's Downloads folder. Reads `user-dirs.dirs`, otherwise `~/Downloads`.
pub fn downloads_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    if let Ok(text) = std::fs::read_to_string(config.join("user-dirs.dirs")) {
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("XDG_DOWNLOAD_DIR=") {
                let value = rest.trim().trim_matches('"');
                let expanded = value.replace("$HOME", &home.to_string_lossy());
                if !expanded.is_empty() {
                    return PathBuf::from(expanded);
                }
            }
        }
    }
    home.join("Downloads")
}

/// Read `--flag=value` style arguments.
pub fn flag_value(flags: &[String], name: &str) -> Option<String> {
    let prefix = format!("--{name}=");
    flags
        .iter()
        .find_map(|flag| flag.strip_prefix(&prefix).map(str::to_string))
}

/// True when a boolean flag like `--apply` is present.
pub fn has_flag(flags: &[String], name: &str) -> bool {
    let flag = format!("--{name}");
    flags.iter().any(|item| item == &flag)
}

/// List regular files directly inside a folder, sorted by path. Symlinks and
/// subfolders are skipped.
pub fn folder_files(folder: &std::path::Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(folder)
        .map_err(|error| format!("cannot read folder {}: {error}", folder.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read folder entry: {error}"))?;
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_file() && !meta.file_type().is_symlink() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Absolute journal path override from `--journal=<path>`, otherwise default.
pub fn journal_path(flags: &[String]) -> Result<PathBuf, String> {
    match flag_value(flags, "journal") {
        Some(path) => Ok(PathBuf::from(path)),
        None => ittai_fileops::Journal::default_path(),
    }
}

/// Temp folder under the workspace `target/tmp` (on the project filesystem,
/// needed for GIO Trash in integration runs).
#[cfg(test)]
pub(crate) fn test_temp_dir(kind: &str, name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(kind)
        .join(format!("{name}-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_flag_parsing() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KiB");
        assert_eq!(format_size(1024 * 1024 * 3 / 2), "1.5 MiB");
        let flags = vec!["--folder=/tmp/x".to_string(), "--apply".to_string()];
        assert_eq!(flag_value(&flags, "folder").as_deref(), Some("/tmp/x"));
        assert!(has_flag(&flags, "apply"));
        assert!(!has_flag(&flags, "undo"));
    }
}
