//! Index builder and delta scanner with atomic swap, pause control and status.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::db::{FileIndex, create_schema};
use crate::model::{
    BUILD_DB_NAME, BuildOutcome, DirTotals, FileRecord, INDEX_DB_NAME, IndexConfig, IndexStatus,
    MAX_DEPTH, STATUS_FILE, extension, file_name, is_skipped_dir_name, is_skipped_file_name,
    mime_for, modified_secs,
};

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn dir_mtime_nanos(meta: &fs::Metadata) -> i64 {
    meta.mtime()
        .saturating_mul(1_000_000_000)
        .saturating_add(meta.mtime_nsec())
}

fn timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn set_private(path: &Path) {
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

/// Write status atomically with mode 0600.
pub fn write_status(path: &Path, status: &IndexStatus) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(text) = serde_json::to_string_pretty(status) else {
        return;
    };
    let temp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    if fs::write(&temp, text).is_ok() {
        set_private(&temp);
        let _ = fs::rename(&temp, path);
        set_private(path);
    }
}

/// Read the status file if it exists.
pub fn read_status(index_dir: &Path) -> Option<IndexStatus> {
    let path = index_dir.join(STATUS_FILE);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Live index database path under an index directory.
pub fn index_db_path(index_dir: &Path) -> PathBuf {
    index_dir.join(INDEX_DB_NAME)
}

/// Write the pause control file.
pub fn set_paused(index_dir: &Path, paused: bool) -> Result<(), String> {
    let file = index_dir.join(crate::model::PAUSE_FILE);
    if paused {
        fs::create_dir_all(index_dir).map_err(|error| error.to_string())?;
        fs::write(&file, b"paused\n").map_err(|error| error.to_string())?;
        set_private(&file);
    } else if file.exists() {
        fs::remove_file(&file).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Whether the pause control file exists.
pub fn is_paused(index_dir: &Path) -> bool {
    index_dir.join(crate::model::PAUSE_FILE).exists()
}

/// Remove the index database, status and build files.
pub fn wipe_index(index_dir: &Path) -> Result<(), String> {
    if !index_dir.exists() {
        return Ok(());
    }
    for name in [
        INDEX_DB_NAME,
        BUILD_DB_NAME,
        STATUS_FILE,
        "index.db-wal",
        "index.db-shm",
        "index.build.db-wal",
        "index.build.db-shm",
    ] {
        let path = index_dir.join(name);
        if path.exists() {
            fs::remove_file(&path).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// Total size of index files on disk in bytes.
pub fn index_size_bytes(index_dir: &Path) -> u64 {
    let mut total = 0;
    for name in [INDEX_DB_NAME, BUILD_DB_NAME, STATUS_FILE] {
        let path = index_dir.join(name);
        if let Ok(meta) = fs::metadata(path) {
            total += meta.len();
        }
    }
    total
}

struct ScanCtx<'a> {
    conn: &'a Connection,
    config: &'a IndexConfig,
    root_dev: u64,
    status: &'a mut IndexStatus,
    started: Instant,
    last_status: Instant,
    content_roots: &'a [PathBuf],
    content_max_bytes: u64,
    content_indexed: bool,
}

fn should_flush(ctx: &ScanCtx<'_>) -> bool {
    ctx.last_status.elapsed() >= Duration::from_millis(250)
}

fn flush_status(ctx: &mut ScanCtx<'_>, write: bool) {
    ctx.status.elapsed_ms = ctx.started.elapsed().as_millis() as u64;
    ctx.status.updated_unix = now_unix();
    if write {
        write_status(&ctx.config.status_file, ctx.status);
        ctx.last_status = Instant::now();
    }
}

fn under_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "py"
            | "c"
            | "h"
            | "cpp"
            | "cc"
            | "go"
            | "sh"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "ini"
            | "conf"
            | "css"
            | "js"
            | "ts"
            | "html"
            | "xml"
            | "csv"
    )
}

fn upsert_record(
    conn: &Connection,
    record: &FileRecord,
    content: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO files(path, name, dir, size, mtime, inode, device, ext, mime, is_dir)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(path) DO UPDATE SET
           name = excluded.name, dir = excluded.dir, size = excluded.size,
           mtime = excluded.mtime, inode = excluded.inode, device = excluded.device,
           ext = excluded.ext, mime = excluded.mime, is_dir = excluded.is_dir",
        params![
            record.path.to_string_lossy(),
            record.name,
            record.dir.to_string_lossy(),
            record.size as i64,
            record.mtime,
            record.inode as i64,
            record.device as i64,
            record.ext,
            record.mime,
            if record.is_dir { 1_i64 } else { 0_i64 },
        ],
    )
    .map_err(|error| error.to_string())?;
    if let Some(content) = content {
        conn.execute(
            "DELETE FROM content_fts WHERE path = ?1",
            params![record.path.to_string_lossy()],
        )
        .map_err(|error| error.to_string())?;
        conn.execute(
            "INSERT INTO content_fts(path, content) VALUES (?1, ?2)",
            params![record.path.to_string_lossy(), content],
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn delete_subtree(conn: &Connection, path: &Path) -> Result<(), String> {
    let text = path.to_string_lossy().trim_end_matches('/').to_string();
    let prefix = format!("{text}/");
    conn.execute(
        "DELETE FROM files WHERE path = ?1 OR substr(path, 1, length(?2)) = ?2",
        params![text, prefix],
    )
    .map_err(|error| error.to_string())?;
    conn.execute(
        "DELETE FROM dir_state WHERE path = ?1 OR substr(path, 1, length(?2)) = ?2",
        params![text, prefix],
    )
    .map_err(|error| error.to_string())?;
    conn.execute(
        "DELETE FROM dir_totals WHERE path = ?1 OR substr(path, 1, length(?2)) = ?2",
        params![text, prefix],
    )
    .map_err(|error| error.to_string())?;
    conn.execute(
        "DELETE FROM content_fts WHERE path = ?1 OR substr(path, 1, length(?2)) = ?2",
        params![text, prefix],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// Recursively scan one directory, returning its recursive totals.
/// `Ok(None)` means the pause file was seen and the scan must stop.
fn scan_directory(
    ctx: &mut ScanCtx<'_>,
    dir: &Path,
    depth: usize,
) -> Result<Option<DirTotals>, String> {
    if depth > MAX_DEPTH {
        return Ok(Some(DirTotals {
            path: dir.to_path_buf(),
            ..Default::default()
        }));
    }
    if ctx.config.pause_file.exists() {
        return Ok(None);
    }
    let dir_meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(_) => {
            return Ok(Some(DirTotals {
                path: dir.to_path_buf(),
                ..Default::default()
            }));
        }
    };
    let dir_mtime = dir_mtime_nanos(&dir_meta);
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => {
            // Permission errors are tolerated and do not abort the scan.
            return Ok(Some(DirTotals {
                path: dir.to_path_buf(),
                ..Default::default()
            }));
        }
    };
    let mut totals = DirTotals {
        path: dir.to_path_buf(),
        ..Default::default()
    };
    let mut records: Vec<(FileRecord, Option<String>)> = Vec::new();
    let mut children: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.starts_with('.') || is_skipped_dir_name(&name) || is_skipped_file_name(&name) {
            continue;
        }
        if ctx
            .config
            .excluded_paths
            .iter()
            .any(|excluded| path.starts_with(excluded))
        {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            // Never follow symlinks, so loops cannot occur.
            continue;
        }
        if meta.is_dir() {
            if meta.dev() != ctx.root_dev {
                // Skip network and removable mounts.
                continue;
            }
            let DirTotals {
                files, dirs, bytes, ..
            } = match scan_directory(ctx, &path, depth + 1)? {
                Some(child) => child,
                None => return Ok(None),
            };
            totals.files += files;
            totals.dirs += dirs + 1;
            totals.bytes += bytes;
            records.push((
                FileRecord {
                    path: path.clone(),
                    name: name.clone(),
                    dir: dir.to_path_buf(),
                    size: 0,
                    mtime: modified_secs(&meta),
                    inode: meta.ino(),
                    device: meta.dev(),
                    ext: String::new(),
                    mime: "inode/directory".into(),
                    is_dir: true,
                },
                None,
            ));
            children.push(path);
        } else if meta.is_file() {
            let ext = extension(&name);
            let size = meta.len();
            let content = if ctx.content_indexed
                && size <= ctx.content_max_bytes
                && under_any(&path, ctx.content_roots)
                && is_text_extension(&ext)
            {
                fs::read(&path)
                    .ok()
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            } else {
                None
            };
            totals.files += 1;
            totals.bytes += size;
            ctx.status.files += 1;
            records.push((
                FileRecord {
                    path,
                    name: name.clone(),
                    dir: dir.to_path_buf(),
                    size,
                    mtime: modified_secs(&meta),
                    inode: meta.ino(),
                    device: meta.dev(),
                    ext,
                    mime: mime_for(&name).to_string(),
                    is_dir: false,
                },
                content,
            ));
        }
        if should_flush(ctx) {
            flush_status(ctx, true);
        }
    }
    // Insert the direct records for this directory.
    for (record, content) in &records {
        upsert_record(ctx.conn, record, content.as_deref())?;
    }
    ctx.conn
        .execute(
            "INSERT OR REPLACE INTO dir_state(path, mtime) VALUES (?1, ?2)",
            params![dir.to_string_lossy(), dir_mtime],
        )
        .map_err(|error| error.to_string())?;
    ctx.conn
        .execute(
            "INSERT OR REPLACE INTO dir_totals(path, files, dirs, bytes) VALUES (?1, ?2, ?3, ?4)",
            params![
                dir.to_string_lossy(),
                totals.files as i64,
                totals.dirs as i64,
                totals.bytes as i64
            ],
        )
        .map_err(|error| error.to_string())?;
    if !records.is_empty() || !children.is_empty() {
        ctx.status.dirs += 1;
    }
    ctx.status.bytes = totals.bytes;
    Ok(Some(totals))
}

fn finalize_counts(conn: &Connection) -> Result<(u64, u64, u64), String> {
    let files: u64 = conn
        .query_row("SELECT COUNT(*) FROM files WHERE is_dir = 0", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| error.to_string())? as u64;
    let dirs: u64 = conn
        .query_row("SELECT COUNT(*) FROM files WHERE is_dir = 1", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| error.to_string())? as u64;
    let bytes: u64 = conn
        .query_row(
            "SELECT COALESCE(SUM(size), 0) FROM files WHERE is_dir = 0",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|error| error.to_string())? as u64;
    Ok((files, dirs, bytes))
}

fn load_completed(conn: &Connection) -> Vec<String> {
    conn.query_row(
        "SELECT value FROM meta WHERE key = 'completed_roots'",
        [],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|text| serde_json::from_str(&text).ok())
    .unwrap_or_default()
}

fn save_completed(conn: &Connection, completed: &[String]) {
    if let Ok(text) = serde_json::to_string(completed) {
        let _ = conn.execute(
            "INSERT INTO meta(key, value) VALUES ('completed_roots', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![text],
        );
    }
}

/// Build or resume the index. The live database is replaced atomically only
/// after the full build succeeds.
pub fn build_index(
    index_dir: &Path,
    config: &IndexConfig,
    resume: bool,
) -> Result<BuildOutcome, String> {
    fs::create_dir_all(index_dir).map_err(|error| error.to_string())?;
    let temp = index_dir.join(BUILD_DB_NAME);
    let final_db = index_db_path(index_dir);
    let started = Instant::now();
    let resumed = resume && temp.is_file();
    if !resumed && temp.exists() {
        let _ = fs::remove_file(&temp);
    }
    let conn = Connection::open(&temp).map_err(|error| error.to_string())?;
    create_schema(&conn)?;
    let mut completed: Vec<String> = if resumed {
        load_completed(&conn)
    } else {
        Vec::new()
    };
    if !resumed {
        conn.execute_batch("DELETE FROM files; DELETE FROM dir_state; DELETE FROM dir_totals; DELETE FROM content_fts;")
            .map_err(|error| error.to_string())?;
        save_completed(&conn, &[]);
    }
    let started_unix = now_unix();
    let content_roots: Vec<PathBuf> = config
        .content_roots
        .iter()
        .filter(|path| path.is_dir())
        .cloned()
        .collect();
    let content_indexed = !content_roots.is_empty();
    let mut status = IndexStatus {
        phase: "building".into(),
        roots_total: config.roots.len() as u64,
        roots_done: completed.len() as u64,
        started_unix,
        updated_unix: started_unix,
        content_indexed,
        ..Default::default()
    };
    // Resume counters from the partial build.
    if resumed {
        let (files, dirs, bytes) = finalize_counts(&conn)?;
        status.files = files;
        status.dirs = dirs;
        status.bytes = bytes;
    }
    write_status(&config.status_file, &status);
    for root in &config.roots {
        let root_key = root.to_string_lossy().trim_end_matches('/').to_string();
        if completed.iter().any(|done| done == &root_key) {
            continue;
        }
        if config.pause_file.exists() {
            save_completed(&conn, &completed);
            status.phase = "paused".into();
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            write_status(&config.status_file, &status);
            return Ok(BuildOutcome::Paused(status));
        }
        // Remove rows from a previous partial attempt at this root.
        delete_subtree(&conn, root)?;
        status.current_root = root.display().to_string();
        write_status(&config.status_file, &status);
        let Ok(root_meta) = fs::symlink_metadata(root) else {
            completed.push(root_key);
            save_completed(&conn, &completed);
            continue;
        };
        if !root_meta.is_dir() {
            completed.push(root_key);
            save_completed(&conn, &completed);
            continue;
        }
        let root_dev = root_meta.dev();
        let result = {
            let mut ctx = ScanCtx {
                conn: &conn,
                config,
                root_dev,
                status: &mut status,
                started,
                last_status: Instant::now(),
                content_roots: &content_roots,
                content_max_bytes: config.content_max_bytes,
                content_indexed,
            };
            let result = scan_directory(&mut ctx, root, 0)?;
            flush_status(&mut ctx, result.is_some());
            result
        };
        if result.is_none() {
            save_completed(&conn, &completed);
            status.phase = "paused".into();
            status.elapsed_ms = started.elapsed().as_millis() as u64;
            write_status(&config.status_file, &status);
            return Ok(BuildOutcome::Paused(status));
        }
        completed.push(root_key);
        save_completed(&conn, &completed);
        status.roots_done = completed.len() as u64;
        write_status(&config.status_file, &status);
    }
    let (files, dirs, bytes) = finalize_counts(&conn)?;
    status.files = files;
    status.dirs = dirs;
    status.bytes = bytes;
    status.phase = "ready".into();
    status.current_root.clear();
    let updated = now_unix();
    status.updated_unix = updated;
    status.elapsed_ms = started.elapsed().as_millis() as u64;
    for (key, value) in [
        ("phase", status.phase.clone()),
        ("files", files.to_string()),
        ("dirs", dirs.to_string()),
        ("bytes", bytes.to_string()),
        ("roots_done", status.roots_done.to_string()),
        ("roots_total", status.roots_total.to_string()),
        ("started_unix", started_unix.to_string()),
        ("updated_unix", updated.to_string()),
        ("elapsed_ms", status.elapsed_ms.to_string()),
        (
            "content_indexed",
            if content_indexed { "1" } else { "0" }.to_string(),
        ),
        ("last_error", String::new()),
    ] {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|error| error.to_string())?;
    }
    conn.execute("DELETE FROM meta WHERE key = 'completed_roots'", [])
        .map_err(|error| error.to_string())?;
    drop(conn);
    set_private(&temp);
    fs::rename(&temp, &final_db).map_err(|error| error.to_string())?;
    set_private(&final_db);
    write_status(&config.status_file, &status);
    let _ = timestamp_ms();
    Ok(BuildOutcome::Completed(status))
}

fn recompute_dir_totals(conn: &Connection) -> Result<(), String> {
    let mut direct: HashMap<String, (u64, u64)> = HashMap::new();
    let mut stmt = conn
        .prepare(
            "SELECT dir, COUNT(*), COALESCE(SUM(size), 0) FROM files WHERE is_dir = 0 GROUP BY dir",
        )
        .map_err(|error| error.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)? as u64,
                row.get::<_, i64>(2)? as u64,
            ))
        })
        .map_err(|error| error.to_string())?;
    for row in rows {
        let (dir, count, bytes) = row.map_err(|error| error.to_string())?;
        direct.insert(dir, (count, bytes));
    }
    drop(stmt);
    let mut dirs: HashSet<String> = HashSet::new();
    let mut dir_stmt = conn
        .prepare("SELECT path FROM dir_state")
        .map_err(|error| error.to_string())?;
    let dir_rows = dir_stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| error.to_string())?;
    for row in dir_rows {
        dirs.insert(row.map_err(|error| error.to_string())?);
    }
    drop(dir_stmt);
    let mut totals: HashMap<String, DirTotals> = HashMap::new();
    for dir in &dirs {
        let (files, bytes) = direct.get(dir).copied().unwrap_or((0, 0));
        totals.insert(
            dir.clone(),
            DirTotals {
                path: PathBuf::from(dir),
                files,
                dirs: 0,
                bytes,
            },
        );
    }
    let mut sorted: Vec<String> = dirs.iter().cloned().collect();
    sorted.sort_by_key(|path| std::cmp::Reverse(path.matches('/').count()));
    for path in &sorted {
        let Some((files, bytes, subdirs)) = totals
            .get(path)
            .map(|value| (value.files, value.bytes, value.dirs))
        else {
            continue;
        };
        if let Some(parent) = Path::new(path).parent() {
            let parent_key = parent.to_string_lossy().to_string();
            if let Some(parent_totals) = totals.get_mut(&parent_key) {
                parent_totals.files += files;
                parent_totals.bytes += bytes;
                parent_totals.dirs += 1 + subdirs;
            }
        }
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| error.to_string())?;
    tx.execute("DELETE FROM dir_totals", [])
        .map_err(|error| error.to_string())?;
    for totals in totals.values() {
        tx.execute(
            "INSERT INTO dir_totals(path, files, dirs, bytes) VALUES (?1, ?2, ?3, ?4)",
            params![
                totals.path.to_string_lossy(),
                totals.files as i64,
                totals.dirs as i64,
                totals.bytes as i64
            ],
        )
        .map_err(|error| error.to_string())?;
    }
    tx.commit().map_err(|error| error.to_string())?;
    Ok(())
}

fn reconcile_directory(
    conn: &Connection,
    config: &IndexConfig,
    dir: &Path,
    root_dev: u64,
    changed: &mut u64,
) -> Result<(), String> {
    if config.pause_file.exists() {
        return Err("paused".into());
    }
    let Ok(dir_meta) = fs::symlink_metadata(dir) else {
        return Ok(());
    };
    let mtime = dir_mtime_nanos(&dir_meta);
    let key = dir.to_string_lossy().to_string();
    let stored_mtime: Option<i64> = conn
        .query_row(
            "SELECT mtime FROM dir_state WHERE path = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())?;
    if stored_mtime == Some(mtime) {
        // Still walk known child directories so nested changes are found.
        let mut children: Vec<String> = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT path FROM files WHERE dir = ?1 AND is_dir = 1")
                .map_err(|error| error.to_string())?;
            let rows = stmt
                .query_map(params![key], |row| row.get::<_, String>(0))
                .map_err(|error| error.to_string())?;
            for row in rows {
                children.push(row.map_err(|error| error.to_string())?);
            }
        }
        for child in children {
            reconcile_directory(conn, config, Path::new(&child), root_dev, changed)?;
        }
        return Ok(());
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut child_dirs: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.starts_with('.') || is_skipped_dir_name(&name) || is_skipped_file_name(&name) {
            continue;
        }
        if config.excluded_paths.iter().any(|ex| path.starts_with(ex)) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() && meta.dev() != root_dev {
            continue;
        }
        if !meta.is_dir() && !meta.is_file() {
            continue;
        }
        let path_text = path.to_string_lossy().to_string();
        seen.insert(path_text.clone());
        let ext = if meta.is_dir() {
            String::new()
        } else {
            extension(&name)
        };
        let record = FileRecord {
            path: path.clone(),
            name: name.clone(),
            dir: dir.to_path_buf(),
            size: if meta.is_dir() { 0 } else { meta.len() },
            mtime: modified_secs(&meta),
            inode: meta.ino(),
            device: meta.dev(),
            ext,
            mime: if meta.is_dir() {
                "inode/directory".into()
            } else {
                mime_for(&name).to_string()
            },
            is_dir: meta.is_dir(),
        };
        let existed = conn
            .query_row(
                "SELECT 1 FROM files WHERE path = ?1",
                params![path_text],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(|error| error.to_string())?
            .is_some();
        let old_mtime: Option<(i64, u64)> = conn
            .query_row(
                "SELECT mtime, size FROM files WHERE path = ?1",
                params![path_text],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? as u64)),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        let changed_record = old_mtime != Some((record.mtime, record.size)) || !existed;
        if changed_record {
            upsert_record(conn, &record, None)?;
            *changed += 1;
        }
        if meta.is_dir() {
            child_dirs.push(path);
        }
    }
    // Delete direct children that disappeared, and removed subtrees.
    let mut existing: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT path FROM files WHERE dir = ?1")
            .map_err(|error| error.to_string())?;
        let rows = stmt
            .query_map(params![key], |row| row.get::<_, String>(0))
            .map_err(|error| error.to_string())?;
        for row in rows {
            existing.push(row.map_err(|error| error.to_string())?);
        }
    }
    for path in existing {
        if !seen.contains(&path) {
            delete_subtree(conn, Path::new(&path))?;
            *changed += 1;
        }
    }
    conn.execute(
        "INSERT INTO dir_state(path, mtime) VALUES (?1, ?2)
         ON CONFLICT(path) DO UPDATE SET mtime = excluded.mtime",
        params![key, mtime],
    )
    .map_err(|error| error.to_string())?;
    for child in child_dirs {
        reconcile_directory(conn, config, &child, root_dev, changed)?;
    }
    Ok(())
}

/// Delta scan: walk roots but skip directories whose mtime did not change.
pub fn delta_scan(index_dir: &Path, config: &IndexConfig) -> Result<IndexStatus, String> {
    let db_path = index_db_path(index_dir);
    if !db_path.is_file() {
        return Err("index is not built yet".into());
    }
    let started = Instant::now();
    let index = FileIndex::open_writable(&db_path)?;
    let conn = index.connection();
    let mut changed = 0u64;
    for root in &config.roots {
        let Ok(meta) = fs::symlink_metadata(root) else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        reconcile_directory(conn, config, root, meta.dev(), &mut changed)?;
    }
    if changed > 0 {
        recompute_dir_totals(conn)?;
    }
    let (files, dirs, bytes) = finalize_counts(conn)?;
    let updated = now_unix();
    for (key, value) in [
        ("phase", "ready".to_string()),
        ("files", files.to_string()),
        ("dirs", dirs.to_string()),
        ("bytes", bytes.to_string()),
        ("updated_unix", updated.to_string()),
        ("elapsed_ms", started.elapsed().as_millis().to_string()),
    ] {
        conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|error| error.to_string())?;
    }
    let status = IndexStatus {
        phase: "ready".into(),
        files,
        dirs,
        bytes,
        updated_unix: updated,
        elapsed_ms: started.elapsed().as_millis() as u64,
        ..index.status()
    };
    write_status(&config.status_file, &status);
    Ok(status)
}

/// Update the index after an ittai tool changed files through ittai-fileops.
/// Removes missing paths and upserts existing ones with a fresh stat.
pub fn apply_file_changes(index_dir: &Path, paths: &[PathBuf]) -> Result<usize, String> {
    let db_path = index_db_path(index_dir);
    if !db_path.is_file() {
        return Ok(0);
    }
    let index = FileIndex::open_writable(&db_path)?;
    let conn = index.connection();
    let mut changed = 0;
    for path in paths {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                let name = file_name(path);
                let record = FileRecord {
                    path: path.clone(),
                    name: name.clone(),
                    dir: path.parent().unwrap_or(Path::new("/")).to_path_buf(),
                    size: if meta.is_dir() { 0 } else { meta.len() },
                    mtime: modified_secs(&meta),
                    inode: meta.ino(),
                    device: meta.dev(),
                    ext: if meta.is_dir() {
                        String::new()
                    } else {
                        extension(&name)
                    },
                    mime: if meta.is_dir() {
                        "inode/directory".into()
                    } else {
                        mime_for(&name).to_string()
                    },
                    is_dir: meta.is_dir(),
                };
                upsert_record(conn, &record, None)?;
                changed += 1;
            }
            Err(_) => {
                delete_subtree(conn, path)?;
                // Also remove the entry from its parent directory listing.
                let name = file_name(path);
                let parent = path.parent().unwrap_or(Path::new("/"));
                let _ = (name, parent);
                changed += 1;
            }
        }
    }
    if changed > 0 {
        recompute_dir_totals(conn)?;
    }
    Ok(changed)
}

/// Check whether the index is fresh enough for direct tool reads.
pub fn is_fresh(index_dir: &Path, max_age_secs: u64) -> bool {
    let Some(status) = read_status(index_dir) else {
        return false;
    };
    if status.phase != "ready" {
        return false;
    }
    let age = now_unix().saturating_sub(status.updated_unix);
    age <= max_age_secs
}

/// Open a read-only index if it exists.
pub fn open_index(index_dir: &Path) -> Option<FileIndex> {
    let path = index_db_path(index_dir);
    if path.is_file() {
        FileIndex::open(&path).ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BuildOutcome;

    fn temp_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("ittai-index-scan-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn skips_exclusions_symlink_loops_and_permission_errors() {
        let root = temp_root("exclusions");
        let home = root.join("home");
        fs::create_dir_all(home.join("Documents/ok")).unwrap();
        fs::create_dir_all(home.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(home.join(".hidden")).unwrap();
        fs::create_dir_all(home.join("locked")).unwrap();
        fs::write(home.join("Documents/ok/file.txt"), b"hello").unwrap();
        fs::write(home.join("node_modules/pkg/big.js"), b"x").unwrap();
        fs::write(home.join(".hidden/secret.txt"), b"x").unwrap();
        fs::write(home.join("locked/private.txt"), b"x").unwrap();
        fs::write(home.join("vault.kdbx"), b"x").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&home, home.join("Documents/loop")).unwrap();
            fs::set_permissions(home.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
        }
        let index_dir = root.join("index");
        let config = IndexConfig::new(&index_dir, vec![home.clone()]);
        let outcome = build_index(&index_dir, &config, false).unwrap();
        assert!(matches!(outcome, BuildOutcome::Completed(_)));
        let index = FileIndex::open(&index_db_path(&index_dir)).unwrap();
        assert_eq!(index.search("file", 10).unwrap().len(), 1);
        assert!(index.search("big", 10).unwrap().is_empty());
        assert!(index.search("secret", 10).unwrap().is_empty());
        assert!(index.search("private", 10).unwrap().is_empty());
        assert!(index.search("vault", 10).unwrap().is_empty());
        #[cfg(unix)]
        fs::set_permissions(home.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn delta_scan_tracks_create_rename_and_delete() {
        let root = temp_root("delta");
        let home = root.join("home");
        fs::create_dir_all(home.join("Documents")).unwrap();
        fs::write(home.join("Documents/keep.txt"), b"keep").unwrap();
        let index_dir = root.join("index");
        let config = IndexConfig::new(&index_dir, vec![home.clone()]);
        build_index(&index_dir, &config, false).unwrap();
        let index = FileIndex::open(&index_db_path(&index_dir)).unwrap();
        assert_eq!(index.search("keep", 10).unwrap().len(), 1);
        drop(index);

        fs::write(home.join("Documents/new.md"), b"new").unwrap();
        fs::rename(
            home.join("Documents/keep.txt"),
            home.join("Documents/renamed.txt"),
        )
        .unwrap();
        delta_scan(&index_dir, &config).unwrap();
        let index = FileIndex::open(&index_db_path(&index_dir)).unwrap();
        assert_eq!(index.search("new", 10).unwrap()[0].record.name, "new.md");
        assert_eq!(
            index.search("renamed", 10).unwrap()[0].record.name,
            "renamed.txt"
        );
        assert!(index.search("keep", 10).unwrap().is_empty());
        drop(index);

        fs::remove_file(home.join("Documents/new.md")).unwrap();
        delta_scan(&index_dir, &config).unwrap();
        let index = FileIndex::open(&index_db_path(&index_dir)).unwrap();
        assert!(index.search("new", 10).unwrap().is_empty());
        assert_eq!(
            index
                .dir_totals(&home.join("Documents"))
                .unwrap()
                .unwrap()
                .files,
            1
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn paused_build_keeps_old_index_and_swap_is_atomic() {
        let root = temp_root("atomic");
        let home = root.join("home");
        fs::create_dir_all(home.join("Documents")).unwrap();
        fs::write(home.join("Documents/first.txt"), b"first").unwrap();
        let index_dir = root.join("index");
        let config = IndexConfig::new(&index_dir, vec![home.clone()]);
        build_index(&index_dir, &config, false).unwrap();
        fs::write(home.join("Documents/second.txt"), b"second").unwrap();
        let pause = index_dir.join(crate::model::PAUSE_FILE);
        fs::write(&pause, b"paused").unwrap();
        let outcome = build_index(&index_dir, &config, false).unwrap();
        assert!(matches!(outcome, BuildOutcome::Paused(_)));
        let index = FileIndex::open(&index_db_path(&index_dir)).unwrap();
        assert_eq!(index.search("first", 10).unwrap().len(), 1);
        assert!(index.search("second", 10).unwrap().is_empty());
        drop(index);
        fs::remove_file(&pause).unwrap();
        let outcome = build_index(&index_dir, &config, true).unwrap();
        assert!(matches!(outcome, BuildOutcome::Completed(_)));
        let index = FileIndex::open(&index_db_path(&index_dir)).unwrap();
        assert_eq!(index.search("second", 10).unwrap().len(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(index_db_path(&index_dir))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(root);
    }
}
