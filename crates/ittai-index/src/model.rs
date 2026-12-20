//! Shared index types, exclusion rules, MIME guesses and formatting helpers.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Name of the directory under the ittai data dir that holds the index.
pub const INDEX_DIR_NAME: &str = "index";
/// Live index database file name.
pub const INDEX_DB_NAME: &str = "index.db";
/// Temporary build database name in the same directory.
pub const BUILD_DB_NAME: &str = "index.build.db";
/// Status file written by the indexer.
pub const STATUS_FILE: &str = "status.json";
/// Pause control file. When present the indexer pauses.
pub const PAUSE_FILE: &str = "pause";
/// Default maximum size for optional content indexing.
pub const DEFAULT_CONTENT_MAX_BYTES: u64 = 1_048_576;
/// Maximum directory depth walked before skipping deeper folders.
pub const MAX_DEPTH: usize = 48;

/// One file or directory stored in the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    /// Absolute path.
    pub path: PathBuf,
    /// Base name.
    pub name: String,
    /// Parent directory.
    pub dir: PathBuf,
    /// Size in bytes for files; 0 for directories.
    pub size: u64,
    /// Modified time in Unix seconds.
    pub mtime: i64,
    /// Inode number.
    pub inode: u64,
    /// Device id.
    pub device: u64,
    /// Lower-case extension without dot (empty when none).
    pub ext: String,
    /// Guessed MIME type.
    pub mime: String,
    /// True for directories.
    pub is_dir: bool,
}

/// One search hit returned by the file index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHit {
    /// Record.
    pub record: FileRecord,
    /// Match quality score, higher is better.
    pub score: u32,
}

/// Directory totals stored for the Folder Size Analyzer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DirTotals {
    /// Directory path.
    pub path: PathBuf,
    /// Recursive file count.
    pub files: u64,
    /// Recursive child directory count.
    pub dirs: u64,
    /// Recursive total bytes.
    pub bytes: u64,
}

/// Index status written to `status.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexStatus {
    /// `idle`, `building`, `paused`, `ready` or `error`.
    pub phase: String,
    /// Files inserted so far.
    pub files: u64,
    /// Directories inserted so far.
    pub dirs: u64,
    /// Total bytes of indexed files.
    pub bytes: u64,
    /// Roots finished in this build.
    pub roots_done: u64,
    /// Roots in this build.
    pub roots_total: u64,
    /// Current root path.
    pub current_root: String,
    /// Build start time in Unix seconds.
    pub started_unix: u64,
    /// Last update time in Unix seconds.
    pub updated_unix: u64,
    /// Time spent in the last build or delta in milliseconds.
    pub elapsed_ms: u64,
    /// True when content search is on for at least one folder.
    pub content_indexed: bool,
    /// Last error, empty on success.
    pub last_error: String,
}

/// Configuration for an index build or delta scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexConfig {
    /// Root folders to index in order.
    pub roots: Vec<PathBuf>,
    /// Extra excluded paths (prefix match).
    pub excluded_paths: Vec<PathBuf>,
    /// Folders whose text content is indexed when opted in.
    pub content_roots: Vec<PathBuf>,
    /// Maximum file size for content indexing.
    pub content_max_bytes: u64,
    /// Stop when this file exists.
    pub pause_file: PathBuf,
    /// Status file path.
    pub status_file: PathBuf,
}

impl IndexConfig {
    /// Config with default control file paths under `index_dir`.
    pub fn new(index_dir: &Path, roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            excluded_paths: Vec::new(),
            content_roots: Vec::new(),
            content_max_bytes: DEFAULT_CONTENT_MAX_BYTES,
            pause_file: index_dir.join(PAUSE_FILE),
            status_file: index_dir.join(STATUS_FILE),
        }
    }
}

/// Outcome of one build or delta run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildOutcome {
    /// Index built and swapped in.
    Completed(IndexStatus),
    /// Paused by the control file; the old index is unchanged.
    Paused(IndexStatus),
}

/// Last path component of a path as text.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Lower-case extension without the dot.
pub fn extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Guess a MIME type from the file name extension.
pub fn mime_for(name: &str) -> &'static str {
    match extension(name).as_str() {
        "txt" | "log" | "md" | "markdown" => "text/plain",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "zip" => "application/zip",
        "tar" => "application/x-tar",
        "gz" => "application/gzip",
        "xz" => "application/x-xz",
        "7z" => "application/x-7z-compressed",
        "deb" => "application/vnd.debian.binary-package",
        "json" => "application/json",
        "toml" | "yaml" | "yml" => "text/plain",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" | "cjs" => "text/javascript",
        "rs" | "py" | "c" | "h" | "cpp" | "cc" | "go" | "sh" | "bash" | "zsh" | "java" | "ini"
        | "conf" => "text/plain",
        "doc" | "docx" => "application/msword",
        "xls" | "xlsx" => "application/vnd.ms-excel",
        "ppt" | "pptx" => "application/vnd.ms-powerpoint",
        "iso" | "img" => "application/x-iso9660-image",
        "ttf" | "otf" => "font/ttf",
        "db" | "sqlite" | "sqlite3" => "application/vnd.sqlite3",
        _ => "application/octet-stream",
    }
}

/// Directory names that are always skipped.
pub fn is_skipped_dir_name(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | "target"
            | "__pycache__"
            | ".git"
            | ".hg"
            | ".svn"
            | ".cache"
            | "Cache"
            | "CacheStorage"
            | "Code Cache"
            | "GPUCache"
            | "Service Worker"
            | ".ssh"
            | ".gnupg"
            | ".mozilla"
            | ".pki"
            | "Trash"
            | "lost+found"
    )
}

/// File names that are always skipped (password stores, browser secrets).
pub fn is_skipped_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "key4.db"
            | "key3.db"
            | "logins.json"
            | "cookies.sqlite"
            | "places.sqlite"
            | "login data"
            | "network persistent state"
    ) || lower.ends_with(".kdbx")
        || lower.ends_with(".keychain")
        || lower.ends_with(".key")
        || lower.ends_with(".pem")
}

/// Whether a directory name should be skipped inside a scan root.
pub fn skip_directory(name: &str, path: &Path, excluded: &[PathBuf]) -> bool {
    if name.starts_with('.') || name == "." || name == ".." {
        return true;
    }
    if is_skipped_dir_name(name) {
        return true;
    }
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("/.config/google-chrome/")
        || lower.contains("/.config/chromium/")
        || lower.contains("/.config/bravesoftware/")
        || lower.contains("/.mozilla/")
        || lower.contains("/snap/firefox/")
        || lower.contains("/.ssh")
        || lower.contains("/.gnupg")
    {
        return true;
    }
    excluded.iter().any(|excluded| path.starts_with(excluded))
}

/// Whether an entry should be skipped. Hidden files and dirs are skipped
/// except the scan root itself.
pub fn skip_entry(parent: &Path, path: &Path, name: &str, excluded: &[PathBuf]) -> bool {
    if path != parent && name.starts_with('.') {
        return true;
    }
    if is_skipped_dir_name(name) || is_skipped_file_name(name) {
        return true;
    }
    excluded.iter().any(|excluded| path.starts_with(excluded))
}

/// Relative size string such as `1.2 MB`.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Short path for a file row: `~/…/folder/name`.
pub fn short_path(path: &Path, home: Option<&Path>) -> String {
    let display = if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(home)
    {
        format!("~/{}", rest.display())
    } else {
        path.display().to_string()
    };
    let parts: Vec<&str> = display.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() <= 3 {
        return display;
    }
    match display.starts_with("~/") {
        true => format!(
            "{}/…/{}/{}",
            parts[0],
            parts[parts.len() - 2],
            parts[parts.len() - 1]
        ),
        false => format!("/…/{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]),
    }
}

/// Modified time as Unix seconds.
pub fn modified_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Format a Unix time as `YYYY-MM-DD` using UTC days arithmetic.
pub fn format_date(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let days = unix_secs / 86_400;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Human icon glyph for a file or folder.
pub fn glyph_for(record: &FileRecord) -> &'static str {
    if record.is_dir {
        return "folder-open";
    }
    let ext = record.ext.as_str();
    if matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp") {
        "color-picker"
    } else if matches!(
        ext,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "mp4" | "mkv" | "webm" | "mov"
    ) {
        "clock"
    } else if matches!(ext, "pdf" | "doc" | "docx" | "odt" | "txt" | "md") {
        "notes"
    } else if matches!(
        ext,
        "rs" | "py" | "c" | "h" | "cpp" | "js" | "ts" | "sh" | "json" | "toml" | "yaml"
    ) {
        "tools"
    } else if matches!(ext, "zip" | "tar" | "gz" | "xz" | "7z" | "deb") {
        "store"
    } else {
        "search"
    }
}

/// Default scan roots in priority order: user folders first, then home.
pub fn default_roots(home: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for name in [
        "Downloads",
        "Desktop",
        "Documents",
        "Pictures",
        "Videos",
        "Music",
    ] {
        let path = home.join(name);
        if path.is_dir() {
            roots.push(path);
        }
    }
    if home.is_dir() {
        roots.push(home.to_path_buf());
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusion_rules_skip_hidden_caches_and_secrets() {
        let root = Path::new("/home/ada");
        assert!(skip_directory(".cache", root, &[]));
        assert!(skip_directory("node_modules", root, &[]));
        assert!(skip_directory("target", root, &[]));
        assert!(skip_directory(".ssh", root, &[]));
        assert!(skip_entry(
            root,
            &root.join(".hidden.txt"),
            ".hidden.txt",
            &[]
        ));
        assert!(is_skipped_file_name("vault.kdbx"));
        assert!(is_skipped_file_name("key4.db"));
        assert!(!skip_directory("Documents", root, &[]));
        let excluded = vec![PathBuf::from("/home/ada/Private")];
        assert!(skip_directory("Private", &root.join("Private"), &excluded));
        assert!(!skip_entry(
            root,
            &root.join("report.pdf"),
            "report.pdf",
            &[]
        ));
    }

    #[test]
    fn mime_and_formatting_helpers() {
        assert_eq!(mime_for("report.pdf"), "application/pdf");
        assert_eq!(mime_for("PHOTO.JPG"), "image/jpeg");
        assert_eq!(extension("archive.tar.gz"), "gz");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_date(0), "");
        assert_eq!(format_date(1_700_000_000), "2023-11-14");
        assert_eq!(
            short_path(
                Path::new("/home/ada/Documents/work/report.pdf"),
                Some(Path::new("/home/ada"))
            ),
            "~/…/work/report.pdf"
        );
    }
}
