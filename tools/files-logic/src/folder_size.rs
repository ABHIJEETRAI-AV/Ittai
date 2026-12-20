//! Folder Size Analyzer logic: parallel walk with a thread cap, optional
//! one-filesystem limit, hidden-file toggle, progress, cancel and treemap
//! children loaded on demand.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Maximum worker threads for scanning.
pub const MAX_SCAN_THREADS: usize = 16;
/// Largest directories kept in the summary.
pub const TOP_DIRS: usize = 50;
/// Largest files kept in the summary.
pub const TOP_FILES: usize = 200;
const WORKER_FILE_LIMIT: usize = 500;

/// Scan options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSizeOptions {
    /// Worker thread cap.
    pub threads: usize,
    /// Stay on the root filesystem and skip mount points on other devices.
    pub same_filesystem: bool,
    /// Include hidden files and folders.
    pub include_hidden: bool,
}

impl Default for FolderSizeOptions {
    fn default() -> Self {
        let available = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        Self {
            threads: available.clamp(1, 4),
            same_filesystem: false,
            include_hidden: true,
        }
    }
}

/// One directory size entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirStat {
    /// Folder path.
    pub path: PathBuf,
    /// Total bytes inside the folder including subfolders.
    pub size: u64,
}

/// One file size entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStat {
    /// File path.
    pub path: PathBuf,
    /// Size in bytes.
    pub size: u64,
}

/// One treemap cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreemapChild {
    /// Full path.
    pub path: PathBuf,
    /// Base name.
    pub name: String,
    /// Total size in bytes.
    pub size: u64,
    /// True for a subfolder, false for a file.
    pub is_dir: bool,
}

/// Progress callback payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanProgress {
    /// Files seen.
    pub files: u64,
    /// Folders seen.
    pub dirs: u64,
    /// Bytes seen.
    pub bytes: u64,
    /// Folder being read.
    pub current: PathBuf,
}

/// Result of a folder scan.
#[derive(Debug, Clone)]
pub struct FolderSizeSummary {
    /// Root folder.
    pub root: PathBuf,
    /// Total bytes of all files.
    pub total_size: u64,
    /// Number of files.
    pub file_count: u64,
    /// Number of folders, including the root.
    pub dir_count: u64,
    /// Largest folders (root excluded), largest first.
    pub largest_dirs: Vec<DirStat>,
    /// Largest files, largest first.
    pub largest_files: Vec<FileStat>,
    /// Every folder's total size.
    pub dir_sizes: HashMap<PathBuf, u64>,
    /// Non-fatal errors.
    pub warnings: Vec<String>,
    /// True when the scan was cancelled; totals are partial.
    pub cancelled: bool,
    /// Whether hidden entries were included.
    pub include_hidden: bool,
}

/// Paint-ready totals from the fresh file index. Returns None when the index is
/// missing, stale, or when hidden files are requested (the index skips them).
pub fn index_summary(folder: &Path, options: &FolderSizeOptions) -> Option<FolderSizeSummary> {
    if options.include_hidden {
        return None;
    }
    let index = crate::index_support::open_fresh_index()?;
    let totals = index.dir_totals(folder).ok()??;
    let children = index.child_dirs(folder).ok()?;
    let largest_dirs = children
        .iter()
        .take(TOP_DIRS)
        .map(|child| DirStat {
            path: child.path.clone(),
            size: child.bytes,
        })
        .collect();
    let mut dir_sizes = HashMap::new();
    dir_sizes.insert(folder.to_path_buf(), totals.bytes);
    for child in &children {
        dir_sizes.insert(child.path.clone(), child.bytes);
    }
    let largest_files = index
        .files_by_size(Some(folder), 1, TOP_FILES)
        .ok()?
        .into_iter()
        .map(|record| FileStat {
            path: record.path,
            size: record.size,
        })
        .collect();
    Some(FolderSizeSummary {
        root: folder.to_path_buf(),
        total_size: totals.bytes,
        file_count: totals.files,
        dir_count: totals.dirs + 1,
        largest_dirs,
        largest_files,
        dir_sizes,
        warnings: Vec::new(),
        cancelled: false,
        include_hidden: false,
    })
}

/// Parallel scan of a folder. Never modifies anything.
pub fn scan(
    folder: &Path,
    options: &FolderSizeOptions,
    cancel: Option<&AtomicBool>,
    progress: &mut dyn FnMut(ScanProgress),
) -> Result<FolderSizeSummary, String> {
    let root = std::path::absolute(folder).map_err(|error| error.to_string())?;
    let root_meta = std::fs::metadata(&root)
        .map_err(|error| format!("cannot read {}: {error}", root.display()))?;
    if !root_meta.is_dir() {
        return Err(format!("not a folder: {}", root.display()));
    }
    use std::os::unix::fs::MetadataExt;
    let root_dev = root_meta.dev();
    let queue = Mutex::new(VecDeque::from([root.clone()]));
    let active = AtomicU64::new(1);
    let files_counter = AtomicU64::new(0);
    let dirs_counter = AtomicU64::new(1);
    let bytes_counter = AtomicU64::new(0);
    let current_path = Mutex::new(root.clone());
    let threads = options.threads.clamp(1, MAX_SCAN_THREADS);
    let include_hidden = options.include_hidden;
    let same_filesystem = options.same_filesystem;

    struct WorkerOutput {
        direct: Vec<(PathBuf, u64)>,
        dirs: Vec<PathBuf>,
        files: Vec<FileStat>,
        warnings: Vec<String>,
    }

    let factory = || -> WorkerOutput {
        WorkerOutput {
            direct: Vec::new(),
            dirs: Vec::new(),
            files: Vec::new(),
            warnings: Vec::new(),
        }
    };
    // Shared work loop closure cannot capture mutable output per worker, so
    // each worker runs its own loop.
    let worker = |output: &mut WorkerOutput| {
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                break;
            }
            let next = {
                let mut guard = queue.lock().unwrap_or_else(|poison| poison.into_inner());
                guard.pop_front()
            };
            let Some(dir) = next else {
                break;
            };
            if let Ok(mut current) = current_path.lock() {
                *current = dir.clone();
            }
            let mut direct_bytes = 0u64;
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) => {
                    output
                        .warnings
                        .push(format!("cannot read folder {}: {error}", dir.display()));
                    active.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
            };
            for entry in entries {
                if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                    break;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        output.warnings.push(format!(
                            "cannot read an entry in {}: {error}",
                            dir.display()
                        ));
                        continue;
                    }
                };
                let name = entry.file_name();
                if !include_hidden && name.to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let meta = match std::fs::symlink_metadata(&path) {
                    Ok(meta) => meta,
                    Err(error) => {
                        output
                            .warnings
                            .push(format!("cannot read {}: {error}", path.display()));
                        continue;
                    }
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    if same_filesystem && meta.dev() != root_dev {
                        continue;
                    }
                    files_counter.fetch_add(0, Ordering::Relaxed);
                    dirs_counter.fetch_add(1, Ordering::Relaxed);
                    output.dirs.push(path.clone());
                    {
                        let mut guard = queue.lock().unwrap_or_else(|poison| poison.into_inner());
                        guard.push_back(path);
                    }
                    active.fetch_add(1, Ordering::Relaxed);
                } else if meta.is_file() {
                    let size = meta.len();
                    direct_bytes = direct_bytes.saturating_add(size);
                    output.files.push(FileStat { path, size });
                    files_counter.fetch_add(1, Ordering::Relaxed);
                    bytes_counter.fetch_add(size, Ordering::Relaxed);
                }
            }
            output.direct.push((dir, direct_bytes));
            if output.files.len() > WORKER_FILE_LIMIT {
                output
                    .files
                    .sort_by_key(|file| std::cmp::Reverse(file.size));
                output.files.truncate(WORKER_FILE_LIMIT);
            }
            active.fetch_sub(1, Ordering::Relaxed);
        }
    };

    let outputs: Vec<WorkerOutput> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..threads {
            let worker_ref = &worker;
            handles.push(scope.spawn(move || {
                let mut output = factory();
                worker_ref(&mut output);
                output
            }));
        }
        loop {
            let current = current_path
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_else(|_| root.clone());
            progress(ScanProgress {
                files: files_counter.load(Ordering::Relaxed),
                dirs: dirs_counter.load(Ordering::Relaxed),
                bytes: bytes_counter.load(Ordering::Relaxed),
                current,
            });
            let cancelled = cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
            if cancelled
                || (handles.iter().all(|handle| handle.is_finished())
                    && active.load(Ordering::Relaxed) == 0)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or_else(|_| factory()))
            .collect()
    });
    let cancelled = cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));

    let mut dir_totals: HashMap<PathBuf, u64> = HashMap::new();
    let mut all_dirs: Vec<PathBuf> = vec![root.clone()];
    let mut largest_files: Vec<FileStat> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    for output in outputs {
        for (dir, bytes) in output.direct {
            *dir_totals.entry(dir).or_insert(0) += bytes;
        }
        for dir in output.dirs {
            all_dirs.push(dir);
        }
        largest_files.extend(output.files);
        warnings.extend(output.warnings);
    }
    // Every directory needs an entry, even when it has no direct files.
    for dir in &all_dirs {
        dir_totals.entry(dir.clone()).or_insert(0);
    }
    all_dirs.sort();
    all_dirs.dedup();
    // Aggregate subfolder sizes into parents, deepest first.
    let mut by_depth: Vec<PathBuf> = all_dirs.clone();
    by_depth.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for dir in &by_depth {
        if dir == &root {
            continue;
        }
        let size = dir_totals.get(dir).copied().unwrap_or(0);
        if let Some(parent) = dir.parent()
            && dir_totals.contains_key(parent)
        {
            *dir_totals.entry(parent.to_path_buf()).or_insert(0) += size;
        } else {
            // Mount point skipped or parent outside the scan: add to root.
            *dir_totals.entry(root.clone()).or_insert(0) += size;
        }
    }
    let total_size = dir_totals.get(&root).copied().unwrap_or(0);
    let mut largest_dirs: Vec<DirStat> = all_dirs
        .iter()
        .filter(|path| *path != &root)
        .map(|path| DirStat {
            path: path.clone(),
            size: dir_totals.get(path).copied().unwrap_or(0),
        })
        .collect();
    largest_dirs.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    largest_dirs.truncate(TOP_DIRS);
    largest_files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    largest_files.truncate(TOP_FILES);
    warnings.sort();
    warnings.dedup();
    progress(ScanProgress {
        files: files_counter.load(Ordering::Relaxed),
        dirs: dirs_counter.load(Ordering::Relaxed),
        bytes: bytes_counter.load(Ordering::Relaxed),
        current: root.clone(),
    });
    Ok(FolderSizeSummary {
        root,
        total_size,
        file_count: files_counter.load(Ordering::Relaxed),
        dir_count: all_dirs.len() as u64,
        largest_dirs,
        largest_files,
        dir_sizes: dir_totals,
        warnings,
        cancelled,
        include_hidden,
    })
}

/// Children of a folder for the treemap: immediate subfolders and direct
/// files, largest first. Reads only one folder level so huge trees stay fast.
pub fn treemap_children(summary: &FolderSizeSummary, dir: &Path) -> Vec<TreemapChild> {
    let mut children = Vec::new();
    for (path, size) in &summary.dir_sizes {
        if path.parent() == Some(dir) && path != dir {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            children.push(TreemapChild {
                path: path.clone(),
                name,
                size: *size,
                is_dir: true,
            });
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !summary.include_hidden && name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            // Avoid counting a file that is already listed as a directory.
            if summary.dir_sizes.contains_key(&path) {
                continue;
            }
            children.push(TreemapChild {
                path,
                name: name.to_string_lossy().into_owned(),
                size: meta.len(),
                is_dir: false,
            });
        }
    }
    children.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    children
}

/// One treemap cell in pixel space.
#[derive(Debug, Clone, PartialEq)]
pub struct TreemapRect {
    /// Index into the input children.
    pub index: usize,
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Cell width.
    pub width: f64,
    /// Cell height.
    pub height: f64,
}

/// Squarified-style slice-and-dice layout: split the area along the longer
/// side in proportion to child sizes. Pure math so it is testable headless.
pub fn layout_treemap(children: &[TreemapChild], width: f64, height: f64) -> Vec<TreemapRect> {
    let total: u64 = children.iter().map(|child| child.size.max(1)).sum();
    if total == 0 || width <= 0.0 || height <= 0.0 || children.is_empty() {
        return Vec::new();
    }
    let mut rects = Vec::with_capacity(children.len());
    let mut x = 0.0;
    let mut y = 0.0;
    let mut remaining_width = width;
    let mut remaining_height = height;
    let mut remaining_total = total as f64;
    for (index, child) in children.iter().enumerate() {
        let fraction = child.size.max(1) as f64 / remaining_total;
        let (w, h) = if remaining_width >= remaining_height {
            let w = remaining_width * fraction;
            (w, remaining_height)
        } else {
            (remaining_width, remaining_height * fraction)
        };
        rects.push(TreemapRect {
            index,
            x,
            y,
            width: w,
            height: h,
        });
        if remaining_width >= remaining_height {
            x += w;
            remaining_width = (remaining_width - w).max(0.0);
        } else {
            y += h;
            remaining_height = (remaining_height - h).max(0.0);
        }
        remaining_total = (remaining_total - child.size.max(1) as f64).max(0.0001);
    }
    rects
}

/// Tool spec for Folder Size Analyzer.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "folder-size".into(),
        name: "Folder Size Analyzer".into(),
        short_description: "Largest folders, largest files and a treemap".into(),
        long_description: "Walks a folder with a capped worker pool and optional one-filesystem limit, with a hidden-file toggle, real progress, cancel and rescan. Shows largest directories, largest files and a drawn treemap with hover details and click-to-drill-down. Open in file manager and Move to Trash (through ittai-fileops with preview and Undo) are available for a selected item.".into(),
        category: ToolCategory::Files,
        keywords: vec![
            "folder".into(),
            "size".into(),
            "disk".into(),
            "space".into(),
            "treemap".into(),
        ],
        icon: "folder-size".into(),
        launch: LaunchTarget {
            binary: "ittai".into(),
            args: vec!["tool".into(), "folder-size".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless JSON mode. Flags: `--folder=`, `--same-fs`, `--no-hidden`,
/// `--threads=`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let folder =
        PathBuf::from(crate::flag_value(flags, "folder").ok_or("--folder=<path> is required")?);
    let defaults = FolderSizeOptions::default();
    let options = FolderSizeOptions {
        threads: crate::flag_value(flags, "threads")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "--threads must be a number".to_string())
            })
            .transpose()?
            .unwrap_or(defaults.threads),
        same_filesystem: crate::has_flag(flags, "same-fs"),
        include_hidden: !crate::has_flag(flags, "no-hidden"),
    };
    let cancel = AtomicBool::new(false);
    let summary = scan(&folder, &options, Some(&cancel), &mut |_| {})?;
    Ok(json!({
        "tool": "folder-size",
        "root": summary.root,
        "total_size": summary.total_size,
        "total_human": crate::format_size(summary.total_size),
        "file_count": summary.file_count,
        "dir_count": summary.dir_count,
        "largest_dirs": summary.largest_dirs,
        "largest_files": summary.largest_files,
        "warnings": summary.warnings,
        "cancelled": summary.cancelled,
        "include_hidden": summary.include_hidden,
        "same_filesystem": options.same_filesystem,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = crate::test_temp_dir("folder-size", name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "folder-size");
        assert_eq!(spec.icon, "folder-size");
    }

    #[test]
    fn totals_largest_lists_and_treemap_children() {
        let dir = temp_dir("totals");
        std::fs::create_dir_all(dir.join("big/nested")).unwrap();
        std::fs::create_dir_all(dir.join("small")).unwrap();
        std::fs::write(dir.join("big/a.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(dir.join("big/nested/b.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(dir.join("small/c.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(dir.join("root.txt"), vec![0u8; 50]).unwrap();
        std::fs::write(dir.join(".hidden"), vec![0u8; 700]).unwrap();
        let mut progress_calls = 0usize;
        let summary = scan(&dir, &FolderSizeOptions::default(), None, &mut |_| {
            progress_calls += 1
        })
        .unwrap();
        assert!(!summary.cancelled);
        assert!(progress_calls > 0);
        assert_eq!(summary.total_size, 1000 + 3000 + 100 + 50 + 700);
        assert_eq!(summary.file_count, 5);
        assert_eq!(summary.largest_files[0].path, dir.join("big/nested/b.bin"));
        assert_eq!(summary.largest_dirs[0].path, dir.join("big"));
        assert_eq!(summary.largest_dirs[0].size, 4000);
        let children = treemap_children(&summary, &dir.join("big"));
        assert_eq!(children.len(), 2);
        assert!(children[0].is_dir);
        assert_eq!(children[0].name, "nested");
        assert_eq!(children[0].size, 3000);
        assert_eq!(children[1].name, "a.bin");
        let top = treemap_children(&summary, &dir);
        assert!(top.iter().any(|child| child.name == "big" && child.is_dir));
        assert!(
            top.iter()
                .any(|child| child.name == "root.txt" && !child.is_dir)
        );

        // Hidden files excluded.
        let options = FolderSizeOptions {
            include_hidden: false,
            ..Default::default()
        };
        let summary = scan(&dir, &options, None, &mut |_| {}).unwrap();
        assert_eq!(summary.total_size, 1000 + 3000 + 100 + 50);
        assert_eq!(summary.file_count, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn treemap_layout_covers_the_area() {
        let children = vec![
            TreemapChild {
                path: PathBuf::from("/a"),
                name: "a".into(),
                size: 60,
                is_dir: true,
            },
            TreemapChild {
                path: PathBuf::from("/b"),
                name: "b".into(),
                size: 30,
                is_dir: false,
            },
            TreemapChild {
                path: PathBuf::from("/c"),
                name: "c".into(),
                size: 10,
                is_dir: false,
            },
        ];
        let rects = layout_treemap(&children, 400.0, 200.0);
        assert_eq!(rects.len(), 3);
        let area: f64 = rects.iter().map(|rect| rect.width * rect.height).sum();
        assert!((area - 400.0 * 200.0).abs() < 0.01, "area {area}");
        assert!(
            rects
                .iter()
                .all(|rect| rect.width > 0.0 && rect.height > 0.0)
        );
        assert!(layout_treemap(&children, 0.0, 100.0).is_empty());
        assert!(layout_treemap(&[], 100.0, 100.0).is_empty());
    }

    #[test]
    fn permission_errors_are_warnings_and_cancel_works() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perm");
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let locked = dir.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let summary = scan(&dir, &FolderSizeOptions::default(), None, &mut |_| {}).unwrap();
        assert_eq!(summary.total_size, 1);
        assert!(!summary.warnings.is_empty());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();

        let cancel = AtomicBool::new(true);
        let summary = scan(
            &dir,
            &FolderSizeOptions::default(),
            Some(&cancel),
            &mut |_| {},
        )
        .unwrap();
        assert!(summary.cancelled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_reports_summary_and_errors() {
        let dir = temp_dir("headless");
        std::fs::write(dir.join("a.txt"), "abc").unwrap();
        let flags = vec![
            format!("--folder={}", dir.display()),
            "--threads=2".into(),
            "--same-fs".into(),
        ];
        let value = run_headless(&flags).unwrap();
        assert_eq!(value["tool"], "folder-size");
        assert_eq!(value["total_size"], 3);
        assert_eq!(value["file_count"], 1);
        assert!(run_headless(&["--folder=/nonexistent/xyz".into()]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
