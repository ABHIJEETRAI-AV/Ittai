//! Duplicate File Finder logic: group by size, partial hash and full blake3
//! hash with a worker thread cap, real progress, cancel and permission errors
//! that do not abort the scan.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use ittai_fileops::{Journal, Operation, Plan, apply::ApplyOptions, apply_plan};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Bytes read for the partial hash.
pub const PARTIAL_HASH_BYTES: usize = 4096;
/// Bytes per read for the full hash.
const FULL_HASH_CHUNK: usize = 64 * 1024;
/// Upper limit on worker threads.
pub const MAX_THREADS: usize = 16;

/// Scan options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateOptions {
    /// Files smaller than this are ignored. Default 1 skips zero-byte files.
    pub min_size: u64,
    /// Worker thread cap.
    pub threads: usize,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        let available = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        Self {
            min_size: 1,
            threads: available.clamp(1, 4),
        }
    }
}

/// One duplicate file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DupFile {
    /// File path.
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
    /// Modified time in unix seconds.
    pub modified: i64,
}

/// One group of identical files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateGroup {
    /// Full blake3 hash.
    pub hash: String,
    /// File size in bytes.
    pub size: u64,
    /// Identical copies.
    pub files: Vec<DupFile>,
}

impl DuplicateGroup {
    /// Bytes that can be reclaimed by keeping one copy.
    pub fn reclaimable(&self) -> u64 {
        self.size
            .saturating_mul(self.files.len().saturating_sub(1) as u64)
    }
}

/// Scan result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanResult {
    /// Duplicate groups, largest first.
    pub groups: Vec<DuplicateGroup>,
    /// Regular files considered after ignoring symlinks, hardlinks and small files.
    pub files_scanned: usize,
    /// Total bytes that can be reclaimed.
    pub reclaimable: u64,
    /// Non-fatal errors such as unreadable folders or files.
    pub warnings: Vec<String>,
    /// True when the scan was cancelled and groups may be incomplete.
    pub cancelled: bool,
}

/// Progress callback payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanProgress {
    /// Files finished.
    pub done: usize,
    /// Files to hash.
    pub total: usize,
    /// Current phase label.
    pub phase: &'static str,
}

#[derive(Debug, Clone)]
struct FileEntry {
    path: PathBuf,
    size: u64,
    modified: i64,
}

fn modified_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Size groups from the fresh file index, verified with a fresh stat. Returns
/// None when no fresh index exists so the caller walks the folder.
fn index_candidates(folder: &Path, min_size: u64) -> Option<Vec<FileEntry>> {
    if !folder.is_dir() {
        return None;
    }
    let index = crate::index_support::open_fresh_index()?;
    let records = index.files_by_size(Some(folder), min_size, 500_000).ok()?;
    if records.is_empty() {
        return None;
    }
    let mut seen_inodes = HashSet::new();
    let mut files = Vec::new();
    for record in records {
        if record.is_dir {
            continue;
        }
        let Some(meta) =
            crate::index_support::verify_record(&record.path, record.size, record.mtime)
        else {
            continue;
        };
        use std::os::unix::fs::MetadataExt;
        if !seen_inodes.insert((meta.dev(), meta.ino())) {
            continue;
        }
        files.push(FileEntry {
            path: record.path,
            size: record.size,
            modified: record.mtime,
        });
    }
    Some(files)
}

fn collect_candidates(
    folder: &Path,
    min_size: u64,
    warnings: &mut Vec<String>,
) -> Result<Vec<FileEntry>, String> {
    if !folder.is_dir() {
        return Err(format!("not a folder: {}", folder.display()));
    }
    let mut stack = vec![folder.to_path_buf()];
    let mut seen_inodes: HashSet<(u64, u64)> = HashSet::new();
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) => {
                warnings.push(format!("cannot read folder {}: {error}", dir.display()));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    warnings.push(format!(
                        "cannot read an entry in {}: {error}",
                        dir.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(error) => {
                    warnings.push(format!("cannot read {}: {error}", path.display()));
                    continue;
                }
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
            if meta.len() < min_size {
                continue;
            }
            {
                use std::os::unix::fs::MetadataExt;
                let inode = (meta.dev(), meta.ino());
                if !seen_inodes.insert(inode) {
                    // Hardlinks are one file.
                    continue;
                }
            }
            files.push(FileEntry {
                path,
                size: meta.len(),
                modified: modified_secs(&meta),
            });
        }
    }
    Ok(files)
}

fn hash_prefix(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    let mut buffer = vec![0u8; PARTIAL_HASH_BYTES];
    let mut read_total = 0usize;
    while read_total < buffer.len() {
        let read = file
            .read(&mut buffer[read_total..])
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        read_total += read;
    }
    Ok(blake3::hash(&buffer[..read_total]).to_hex().to_string())
}

fn hash_full(path: &Path, cancel: Option<&AtomicBool>) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; FULL_HASH_CHUNK];
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err("cancelled".into());
        }
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Scan a folder for duplicate files. Never modifies anything.
pub fn scan(
    folder: &Path,
    options: &DuplicateOptions,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<ScanResult, String> {
    let mut warnings = Vec::new();
    progress(ScanProgress {
        done: 0,
        total: 0,
        phase: "scanning",
    });
    let started = std::time::Instant::now();
    let mut indexed = false;
    let files = match index_candidates(folder, options.min_size) {
        Some(files) => {
            indexed = true;
            files
        }
        None => collect_candidates(folder, options.min_size, &mut warnings)?,
    };
    let files_scanned = files.len();
    crate::index_support::record_run(
        "duplicate-finder",
        indexed,
        started.elapsed().as_millis().max(1) as u64,
        files_scanned,
    );
    let mut by_size: BTreeMap<u64, Vec<FileEntry>> = BTreeMap::new();
    for file in files {
        by_size.entry(file.size).or_default().push(file);
    }
    // Partial hash for same-size candidates.
    let mut by_partial: HashMap<(u64, String), Vec<FileEntry>> = HashMap::new();
    let total_size_candidates: usize = by_size
        .values()
        .filter(|group| group.len() > 1)
        .map(Vec::len)
        .sum();
    let mut done = 0usize;
    for (size, group) in &by_size {
        if group.len() < 2 {
            continue;
        }
        for file in group {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Ok(ScanResult {
                    groups: Vec::new(),
                    files_scanned,
                    reclaimable: 0,
                    warnings,
                    cancelled: true,
                });
            }
            match hash_prefix(&file.path) {
                Ok(partial) => {
                    by_partial
                        .entry((*size, partial))
                        .or_default()
                        .push(file.clone());
                }
                Err(error) => warnings.push(error),
            }
            done += 1;
            if done.is_multiple_of(16) || done == total_size_candidates {
                progress(ScanProgress {
                    done,
                    total: total_size_candidates,
                    phase: "partial hash",
                });
            }
        }
    }
    let mut full_candidates: Vec<FileEntry> = Vec::new();
    for group in by_partial.into_values() {
        if group.len() > 1 {
            full_candidates.extend(group);
        }
    }
    if full_candidates.is_empty() {
        progress(ScanProgress {
            done: 0,
            total: 0,
            phase: "done",
        });
        return Ok(ScanResult {
            groups: Vec::new(),
            files_scanned,
            reclaimable: 0,
            warnings,
            cancelled: false,
        });
    }
    // Full hash with a bounded worker pool.
    let threads = options
        .threads
        .clamp(1, MAX_THREADS)
        .min(full_candidates.len());
    let chunk_size = full_candidates.len().div_ceil(threads);
    let done_counter = AtomicUsize::new(0);
    let results: Vec<Vec<(usize, Result<String, String>)>> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (chunk_index, chunk) in full_candidates.chunks(chunk_size).enumerate() {
            let start = chunk_index * chunk_size;
            let done_ref = &done_counter;
            handles.push(scope.spawn(move || {
                let mut out = Vec::with_capacity(chunk.len());
                for (offset, file) in chunk.iter().enumerate() {
                    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                        break;
                    }
                    let hash = hash_full(&file.path, cancel);
                    out.push((start + offset, hash));
                    done_ref.fetch_add(1, Ordering::Relaxed);
                }
                out
            }));
        }
        loop {
            let finished = done_counter.load(Ordering::Relaxed);
            progress(ScanProgress {
                done: finished,
                total: full_candidates.len(),
                phase: "full hash",
            });
            if handles.iter().all(|handle| handle.is_finished()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or_default())
            .collect()
    });
    let cancelled_during_hash = cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
    let mut by_hash: HashMap<String, Vec<DupFile>> = HashMap::new();
    for batch in results {
        for (index, result) in batch {
            let file = &full_candidates[index];
            match result {
                Ok(hash) => {
                    by_hash.entry(hash).or_default().push(DupFile {
                        path: file.path.clone(),
                        size: file.size,
                        modified: file.modified,
                    });
                }
                Err(error) => {
                    if error != "cancelled" {
                        warnings.push(error);
                    }
                }
            }
        }
    }
    let mut groups: Vec<DuplicateGroup> = by_hash
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(hash, mut files)| {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            let size = files.first().map(|file| file.size).unwrap_or(0);
            DuplicateGroup { hash, size, files }
        })
        .collect();
    groups.sort_by(|a, b| {
        b.reclaimable()
            .cmp(&a.reclaimable())
            .then_with(|| a.hash.cmp(&b.hash))
    });
    let reclaimable = groups.iter().map(DuplicateGroup::reclaimable).sum();
    progress(ScanProgress {
        done: full_candidates.len(),
        total: full_candidates.len(),
        phase: "done",
    });
    Ok(ScanResult {
        groups,
        files_scanned,
        reclaimable,
        warnings,
        cancelled: cancelled_during_hash,
    })
}

/// Which copy to keep in a group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepRule {
    /// Keep the newest modified copy.
    Newest,
    /// Keep the oldest modified copy.
    Oldest,
    /// Keep copies inside this folder and remove copies outside it.
    InFolder(PathBuf),
}

/// Selection split for one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// Copies that stay.
    pub keep: Vec<PathBuf>,
    /// Copies to move to the Trash.
    pub trash: Vec<PathBuf>,
}

/// True when a selection is safe: never every copy.
pub fn selection_is_safe(total_copies: usize, trash_count: usize) -> bool {
    total_copies > 0 && trash_count < total_copies
}

/// Choose copies to keep and trash for one group. Never selects every copy.
pub fn select_group(group: &DuplicateGroup, rule: &KeepRule) -> Result<Selection, String> {
    if group.files.is_empty() {
        return Err("empty duplicate group".into());
    }
    let mut keep = Vec::new();
    let mut trash = Vec::new();
    match rule {
        KeepRule::Newest | KeepRule::Oldest => {
            let newest = matches!(rule, KeepRule::Newest);
            let chosen = group
                .files
                .iter()
                .max_by(|a, b| {
                    let order = a
                        .modified
                        .cmp(&b.modified)
                        .then_with(|| b.path.cmp(&a.path));
                    if newest { order } else { order.reverse() }
                })
                .map(|file| file.path.clone());
            for file in &group.files {
                if Some(&file.path) == chosen.as_ref() {
                    keep.push(file.path.clone());
                } else {
                    trash.push(file.path.clone());
                }
            }
        }
        KeepRule::InFolder(folder) => {
            let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.clone());
            for file in &group.files {
                let absolute =
                    std::path::absolute(&file.path).unwrap_or_else(|_| file.path.clone());
                if absolute.starts_with(&folder) {
                    keep.push(file.path.clone());
                } else {
                    trash.push(file.path.clone());
                }
            }
            if keep.is_empty() {
                // No copy is in the folder: keep everything in this group.
                keep = group.files.iter().map(|file| file.path.clone()).collect();
                trash.clear();
            }
        }
    }
    if !selection_is_safe(group.files.len(), trash.len()) {
        return Err(format!(
            "selection would trash every copy of {}",
            group.files[0].path.display()
        ));
    }
    Ok(Selection { keep, trash })
}

/// Build a Trash plan for every group with the given keep rule.
pub fn plan_trash(result: &ScanResult, rule: &KeepRule) -> Result<Plan, String> {
    let mut seen = HashSet::new();
    let mut operations = Vec::new();
    for group in &result.groups {
        let selection = select_group(group, rule)?;
        for path in selection.trash {
            if seen.insert(path.clone()) {
                operations.push(Operation::Trash { path });
            }
        }
    }
    Ok(Plan { operations })
}

/// Tool spec for Duplicate File Finder.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "duplicate-finder".into(),
        name: "Duplicate File Finder".into(),
        short_description: "Find identical files and reclaim space safely".into(),
        long_description: "Finds duplicate files by size, partial hash and full blake3 hash. Skips symlinks, treats hardlinks as one file and ignores zero-byte files by default. Shows groups with sizes and reclaimable space, offers keep-newest, keep-oldest and keep-in-folder rules, never trashes every copy, and removes files to the Trash through ittai-fileops with preview and Undo.".into(),
        category: ToolCategory::Files,
        keywords: vec![
            "duplicate".into(),
            "duplicates".into(),
            "dedupe".into(),
            "space".into(),
            "cleanup".into(),
        ],
        icon: "duplicates".into(),
        launch: LaunchTarget {
            binary: "ittai".into(),
            args: vec!["tool".into(), "duplicate-finder".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

fn parse_keep(flags: &[String]) -> Result<KeepRule, String> {
    match crate::flag_value(flags, "keep").as_deref() {
        None | Some("newest") => Ok(KeepRule::Newest),
        Some("oldest") => Ok(KeepRule::Oldest),
        Some("folder") => {
            let folder = crate::flag_value(flags, "keep-folder")
                .ok_or("--keep=folder needs --keep-folder=<path>")?;
            Ok(KeepRule::InFolder(PathBuf::from(folder)))
        }
        Some(other) => Err(format!("unknown --keep value `{other}`")),
    }
}

/// Headless JSON mode. Flags: `--folder=`, `--min-size=`, `--threads=`,
/// `--keep=newest|oldest|folder`, `--keep-folder=`, `--apply`,
/// `--undo=<plan id>`, `--journal=<path>`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let journal_path = crate::journal_path(flags)?;
    if let Some(plan_id) = crate::flag_value(flags, "undo") {
        let plan_id: i64 = plan_id
            .parse()
            .map_err(|_| "--undo must be a plan id".to_string())?;
        let journal = Journal::open(&journal_path)?;
        let report = journal.undo(plan_id, &mut |_| {}, None)?;
        return Ok(json!({ "tool": "duplicate-finder", "undo": report }));
    }
    let folder =
        PathBuf::from(crate::flag_value(flags, "folder").ok_or("--folder=<path> is required")?);
    let default_options = DuplicateOptions::default();
    let options = DuplicateOptions {
        min_size: crate::flag_value(flags, "min-size")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "--min-size must be a number".to_string())
            })
            .transpose()?
            .unwrap_or(default_options.min_size),
        threads: crate::flag_value(flags, "threads")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "--threads must be a number".to_string())
            })
            .transpose()?
            .unwrap_or(default_options.threads),
    };
    let confirm = crate::has_flag(flags, "apply");
    let rule = parse_keep(flags)?;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = scan(&folder, &options, Some(&cancel), &mut |_| {})?;
    let plan = plan_trash(&result, &rule)?;
    let issues = plan.validate();
    let blocking: Vec<String> = issues
        .iter()
        .filter(|issue| issue.blocking)
        .map(|issue| issue.message.clone())
        .collect();
    let mut value = json!({
        "tool": "duplicate-finder",
        "folder": folder,
        "min_size": options.min_size,
        "threads": options.threads,
        "files_scanned": result.files_scanned,
        "group_count": result.groups.len(),
        "reclaimable": result.reclaimable,
        "reclaimable_human": crate::format_size(result.reclaimable),
        "groups": result.groups,
        "warnings": result.warnings,
        "cancelled": result.cancelled,
        "operations": plan.operations.iter().map(|operation| json!({
            "from": operation.source(),
        })).collect::<Vec<_>>(),
        "blocking": blocking,
        "issues": issues,
    });
    if confirm {
        if !blocking.is_empty() {
            return Err(blocking.join("; "));
        }
        let mut progress = |_| {};
        let report = apply_plan(
            &plan,
            &mut ApplyOptions {
                journal_path: &journal_path,
                title: "Remove duplicate files",
                confirmed: true,
                cancel: &cancel,
                progress: &mut progress,
            },
        )?;
        value["apply"] = serde_json::to_value(report).unwrap_or(JsonValue::Null);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = crate::test_temp_dir("duplicates", name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "duplicate-finder");
        assert_eq!(spec.icon, "duplicates");
    }

    #[test]
    fn groups_identical_files_and_ignores_hardlinks_symlinks_and_empty() {
        let dir = temp_dir("groups");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "same content").unwrap();
        std::fs::write(dir.join("sub/b.txt"), "same content").unwrap();
        std::fs::write(dir.join("other.txt"), "different!!!").unwrap();
        std::fs::write(dir.join("zero1"), "").unwrap();
        std::fs::write(dir.join("zero2"), "").unwrap();
        std::fs::hard_link(dir.join("a.txt"), dir.join("a-link.txt")).unwrap();
        std::os::unix::fs::symlink(dir.join("a.txt"), dir.join("symlink.txt")).unwrap();
        let mut progress_calls = 0usize;
        let result = scan(&dir, &DuplicateOptions::default(), None, &mut |_| {
            progress_calls += 1
        })
        .unwrap();
        assert_eq!(result.groups.len(), 1);
        assert_eq!(result.groups[0].files.len(), 2);
        assert_eq!(result.groups[0].size, "same content".len() as u64);
        assert_eq!(result.reclaimable, "same content".len() as u64);
        assert_eq!(result.files_scanned, 3); // a, b, other; hardlink and symlink skipped, zero ignored
        assert!(progress_calls > 0);
        // Zero-byte files can be included with min_size 0, but hardlinks stay one.
        let result = scan(
            &dir,
            &DuplicateOptions {
                min_size: 0,
                ..Default::default()
            },
            None,
            &mut |_| {},
        )
        .unwrap();
        assert!(result.groups.len() >= 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_size_different_content_needs_full_hash() {
        let dir = temp_dir("fullhash");
        std::fs::write(dir.join("a.bin"), "AAAA1111").unwrap();
        std::fs::write(dir.join("b.bin"), "AAAA2222").unwrap();
        std::fs::write(dir.join("c.bin"), "AAAA1111").unwrap();
        let result = scan(&dir, &DuplicateOptions::default(), None, &mut |_| {}).unwrap();
        assert_eq!(result.files_scanned, 3);
        assert_eq!(result.groups.len(), 1);
        let paths: Vec<_> = result.groups[0]
            .files
            .iter()
            .map(|file| {
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(paths, vec!["a.bin", "c.bin"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn permission_errors_are_warnings_not_aborts() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("permission");
        std::fs::write(dir.join("a.txt"), "dup").unwrap();
        std::fs::write(dir.join("b.txt"), "dup").unwrap();
        let locked = dir.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = scan(&dir, &DuplicateOptions::default(), None, &mut |_| {}).unwrap();
        assert_eq!(result.groups.len(), 1);
        assert!(!result.warnings.is_empty());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_never_trashes_every_copy() {
        let group = DuplicateGroup {
            hash: "h".into(),
            size: 10,
            files: vec![
                DupFile {
                    path: PathBuf::from("/keep/a.txt"),
                    size: 10,
                    modified: 100,
                },
                DupFile {
                    path: PathBuf::from("/other/b.txt"),
                    size: 10,
                    modified: 200,
                },
                DupFile {
                    path: PathBuf::from("/other/c.txt"),
                    size: 10,
                    modified: 300,
                },
            ],
        };
        let newest = select_group(&group, &KeepRule::Newest).unwrap();
        assert_eq!(newest.keep, vec![PathBuf::from("/other/c.txt")]);
        assert_eq!(newest.trash.len(), 2);
        let oldest = select_group(&group, &KeepRule::Oldest).unwrap();
        assert_eq!(oldest.keep, vec![PathBuf::from("/keep/a.txt")]);
        let in_folder = select_group(&group, &KeepRule::InFolder(PathBuf::from("/keep"))).unwrap();
        assert_eq!(in_folder.keep, vec![PathBuf::from("/keep/a.txt")]);
        assert_eq!(in_folder.trash.len(), 2);
        let none_inside =
            select_group(&group, &KeepRule::InFolder(PathBuf::from("/nowhere"))).unwrap();
        assert!(none_inside.trash.is_empty());
        assert_eq!(none_inside.keep.len(), 3);
        for selection in [&newest, &oldest, &in_folder, &none_inside] {
            assert!(selection_is_safe(group.files.len(), selection.trash.len()));
            assert!(!selection.keep.is_empty());
        }
        assert!(!selection_is_safe(3, 3));
    }

    #[test]
    fn cancel_stops_the_scan() {
        let dir = temp_dir("cancel");
        for index in 0..8 {
            std::fs::write(dir.join(format!("f{index}.bin")), vec![b'x'; 8192]).unwrap();
        }
        let cancel = AtomicBool::new(true);
        let result = scan(
            &dir,
            &DuplicateOptions::default(),
            Some(&cancel),
            &mut |_| {},
        )
        .unwrap();
        assert!(result.cancelled);
        assert!(result.groups.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_lists_groups_and_plan() {
        let dir = temp_dir("headless");
        std::fs::write(dir.join("a.txt"), "duplicate body").unwrap();
        std::fs::write(dir.join("b.txt"), "duplicate body").unwrap();
        let flags = vec![
            format!("--folder={}", dir.display()),
            "--min-size=1".into(),
            "--threads=2".into(),
        ];
        let value = run_headless(&flags).unwrap();
        assert_eq!(value["tool"], "duplicate-finder");
        assert_eq!(value["group_count"], 1);
        assert_eq!(value["operations"].as_array().unwrap().len(), 1);
        assert!(run_headless(&["--folder=/nonexistent/xyz".into()]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
