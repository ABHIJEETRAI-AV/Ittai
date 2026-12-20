//! SQLite storage and query API for the file index.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::model::{DirTotals, FileHit, FileRecord, IndexStatus};

fn map_err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

pub(crate) fn create_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "PRAGMA journal_mode=OFF;
         PRAGMA synchronous=OFF;
         PRAGMA temp_store=MEMORY;
         PRAGMA cache_size=-32000;
         CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS files (
             id INTEGER PRIMARY KEY,
             path TEXT NOT NULL UNIQUE,
             name TEXT NOT NULL,
             dir TEXT NOT NULL,
             size INTEGER NOT NULL,
             mtime INTEGER NOT NULL,
             inode INTEGER NOT NULL,
             device INTEGER NOT NULL,
             ext TEXT NOT NULL,
             mime TEXT NOT NULL,
             is_dir INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_files_size ON files(size);
         CREATE INDEX IF NOT EXISTS idx_files_mtime ON files(mtime);
         CREATE INDEX IF NOT EXISTS idx_files_dir ON files(dir);
         CREATE INDEX IF NOT EXISTS idx_files_name ON files(name);
         CREATE TABLE IF NOT EXISTS dir_state (path TEXT PRIMARY KEY, mtime INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS dir_totals (
             path TEXT PRIMARY KEY,
             files INTEGER NOT NULL,
             dirs INTEGER NOT NULL,
             bytes INTEGER NOT NULL
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
             name, path, content='files', content_rowid='id', tokenize='trigram'
         );
         CREATE TRIGGER IF NOT EXISTS files_ai AFTER INSERT ON files BEGIN
             INSERT INTO files_fts(rowid, name, path) VALUES (new.id, new.name, new.path);
         END;
         CREATE TRIGGER IF NOT EXISTS files_ad AFTER DELETE ON files BEGIN
             INSERT INTO files_fts(files_fts, rowid, name, path)
             VALUES ('delete', old.id, old.name, old.path);
         END;
         CREATE TRIGGER IF NOT EXISTS files_au AFTER UPDATE ON files BEGIN
             INSERT INTO files_fts(files_fts, rowid, name, path)
             VALUES ('delete', old.id, old.name, old.path);
             INSERT INTO files_fts(rowid, name, path) VALUES (new.id, new.name, new.path);
         END;
         CREATE VIRTUAL TABLE IF NOT EXISTS content_fts USING fts5(
             path UNINDEXED, content, tokenize='trigram'
         );
        ",
    )
    .map_err(map_err)
}

/// Open the live index read-only for queries.
pub struct FileIndex {
    conn: Connection,
    path: PathBuf,
}

impl FileIndex {
    /// Open an existing index file for queries.
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(map_err)?;
        conn.busy_timeout(Duration::from_millis(250))
            .map_err(map_err)?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
        })
    }

    /// Open for delta updates. Creates the schema when missing.
    pub fn open_writable(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(map_err)?;
        conn.busy_timeout(Duration::from_millis(500))
            .map_err(map_err)?;
        conn.execute_batch("PRAGMA synchronous=NORMAL;")
            .map_err(map_err)?;
        create_schema(&conn)?;
        Ok(Self {
            conn,
            path: path.to_path_buf(),
        })
    }

    /// Index file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Underlying connection for build and delta code in this crate.
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Read a metadata value.
    pub fn meta(&self, key: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Read the stored status.
    pub fn status(&self) -> IndexStatus {
        IndexStatus {
            phase: self.meta("phase").unwrap_or_else(|| "ready".into()),
            files: self
                .meta("files")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            dirs: self
                .meta("dirs")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            bytes: self
                .meta("bytes")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            roots_done: self
                .meta("roots_done")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            roots_total: self
                .meta("roots_total")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            current_root: String::new(),
            started_unix: self
                .meta("started_unix")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            updated_unix: self
                .meta("updated_unix")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            elapsed_ms: self
                .meta("elapsed_ms")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
            content_indexed: self.meta("content_indexed").as_deref() == Some("1"),
            last_error: self.meta("last_error").unwrap_or_default(),
        }
    }

    /// Search file and directory names and paths. Results are ranked by match
    /// quality and boosted for Downloads, Documents and recent files.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<FileHit>, String> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|token| token.to_ascii_lowercase())
            .filter(|token| !token.is_empty())
            .collect();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let matchable: Vec<&str> = tokens
            .iter()
            .map(String::as_str)
            .filter(|token| token.chars().count() >= 3)
            .collect();
        let fetch = (limit.saturating_mul(10)).max(40);
        let mut records: Vec<FileRecord> = Vec::new();
        if matchable.is_empty() {
            let like = format!("%{}%", escape_like(&tokens[0]));
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT path, name, dir, size, mtime, inode, device, ext, mime, is_dir
                     FROM files WHERE lower(name) LIKE ?1 ESCAPE '\\' OR lower(path) LIKE ?1 ESCAPE '\\'
                     LIMIT ?2",
                )
                .map_err(map_err)?;
            let rows = stmt
                .query_map(params![like, fetch as i64], row_record)
                .map_err(map_err)?;
            for row in rows {
                records.push(row.map_err(map_err)?);
            }
        } else {
            let fts_query = matchable
                .iter()
                .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(" AND ");
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT f.path, f.name, f.dir, f.size, f.mtime, f.inode, f.device, f.ext,
                            f.mime, f.is_dir
                     FROM files_fts JOIN files f ON f.id = files_fts.rowid
                     WHERE files_fts MATCH ?1 LIMIT ?2",
                )
                .map_err(map_err)?;
            let rows = stmt
                .query_map(params![fts_query, fetch as i64], row_record)
                .map_err(map_err)?;
            for row in rows {
                records.push(row.map_err(map_err)?);
            }
            // Short tokens that the trigram tokenizer cannot index are
            // filtered in Rust so every token must match.
            records.retain(|record| {
                let haystack =
                    format!("{} {}", record.name, record.path.display()).to_ascii_lowercase();
                tokens.iter().all(|token| haystack.contains(token))
            });
        }
        let now = now_unix();
        let mut hits: Vec<FileHit> = records
            .into_iter()
            .map(|record| {
                let score = score_record(&record, &tokens, now);
                FileHit { record, score }
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.record.path.cmp(&b.record.path))
        });
        hits.truncate(limit);
        Ok(hits)
    }

    /// Search opted-in text content. Returns file records that match content.
    pub fn search_content(&self, query: &str, limit: usize) -> Result<Vec<FileHit>, String> {
        let query = query.trim();
        if query.chars().count() < 3 || limit == 0 {
            return Ok(Vec::new());
        }
        let fts_query = format!("\"{}\"", query.replace('"', "\"\""));
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.path, f.name, f.dir, f.size, f.mtime, f.inode, f.device, f.ext,
                        f.mime, f.is_dir
                 FROM content_fts c JOIN files f ON f.path = c.path
                 WHERE content_fts MATCH ?1 LIMIT ?2",
            )
            .map_err(map_err)?;
        let rows = stmt
            .query_map(params![fts_query, (limit * 4) as i64], row_record)
            .map_err(map_err)?;
        let mut hits = Vec::new();
        for row in rows {
            let record = row.map_err(map_err)?;
            hits.push(FileHit {
                score: 300 + score_record(&record, &[query.to_ascii_lowercase()], now_unix()),
                record,
            });
        }
        hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
        hits.truncate(limit);
        Ok(hits)
    }

    /// Files at or above a minimum size, used by Duplicate Finder.
    pub fn files_by_size(
        &self,
        folder: Option<&Path>,
        min_size: u64,
        limit: usize,
    ) -> Result<Vec<FileRecord>, String> {
        let folder_sql = match folder {
            Some(_) => " AND (path = ?3 OR substr(path, 1, length(?3) + 1) = ?3 || '/')",
            None => "",
        };
        let sql = format!(
            "SELECT path, name, dir, size, mtime, inode, device, ext, mime, is_dir
             FROM files WHERE is_dir = 0 AND size >= ?1{folder_sql}
             ORDER BY size DESC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(map_err)?;
        let folder_text = folder
            .map(|path| path.to_string_lossy().trim_end_matches('/').to_string())
            .unwrap_or_default();
        let rows = if folder.is_some() {
            stmt.query_map(
                params![min_size as i64, limit as i64, folder_text],
                row_record,
            )
            .map_err(map_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_err)?
        } else {
            stmt.query_map(params![min_size as i64, limit as i64], row_record)
                .map_err(map_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_err)?
        };
        Ok(rows)
    }

    /// Files modified before a Unix time, used by Old File Finder.
    pub fn files_older_than(
        &self,
        folder: Option<&Path>,
        before_unix: i64,
        limit: usize,
    ) -> Result<Vec<FileRecord>, String> {
        let folder_sql = match folder {
            Some(_) => " AND (path = ?3 OR substr(path, 1, length(?3) + 1) = ?3 || '/')",
            None => "",
        };
        let sql = format!(
            "SELECT path, name, dir, size, mtime, inode, device, ext, mime, is_dir
             FROM files WHERE is_dir = 0 AND mtime > 0 AND mtime < ?1{folder_sql}
             ORDER BY mtime ASC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(map_err)?;
        let folder_text = folder
            .map(|path| path.to_string_lossy().trim_end_matches('/').to_string())
            .unwrap_or_default();
        if folder.is_some() {
            let rows = stmt
                .query_map(params![before_unix, limit as i64, folder_text], row_record)
                .map_err(map_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_err)?;
            Ok(rows)
        } else {
            let rows = stmt
                .query_map(params![before_unix, limit as i64], row_record)
                .map_err(map_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_err)?;
            Ok(rows)
        }
    }

    /// Files with an extension, largest first.
    pub fn files_by_extension(
        &self,
        extension: &str,
        folder: Option<&Path>,
        limit: usize,
    ) -> Result<Vec<FileRecord>, String> {
        let ext = extension.trim_start_matches('.').to_ascii_lowercase();
        let folder_sql = match folder {
            Some(_) => " AND (path = ?3 OR substr(path, 1, length(?3) + 1) = ?3 || '/')",
            None => "",
        };
        let sql = format!(
            "SELECT path, name, dir, size, mtime, inode, device, ext, mime, is_dir
             FROM files WHERE is_dir = 0 AND ext = ?1{folder_sql}
             ORDER BY size DESC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(map_err)?;
        let folder_text = folder
            .map(|path| path.to_string_lossy().trim_end_matches('/').to_string())
            .unwrap_or_default();
        if folder.is_some() {
            let rows = stmt
                .query_map(params![ext, limit as i64, folder_text], row_record)
                .map_err(map_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_err)?;
            Ok(rows)
        } else {
            let rows = stmt
                .query_map(params![ext, limit as i64], row_record)
                .map_err(map_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_err)?;
            Ok(rows)
        }
    }

    /// Recursive totals for one directory.
    pub fn dir_totals(&self, path: &Path) -> Result<Option<DirTotals>, String> {
        let key = path.to_string_lossy().trim_end_matches('/').to_string();
        self.conn
            .query_row(
                "SELECT path, files, dirs, bytes FROM dir_totals WHERE path = ?1",
                params![key],
                |row| {
                    Ok(DirTotals {
                        path: PathBuf::from(row.get::<_, String>(0)?),
                        files: row.get::<_, i64>(1)? as u64,
                        dirs: row.get::<_, i64>(2)? as u64,
                        bytes: row.get::<_, i64>(3)? as u64,
                    })
                },
            )
            .optional()
            .map_err(map_err)
    }

    /// Immediate child directories with their recursive totals.
    pub fn child_dirs(&self, path: &Path) -> Result<Vec<DirTotals>, String> {
        let key = path.to_string_lossy().trim_end_matches('/').to_string();
        let prefix = format!("{key}/");
        let mut stmt = self
            .conn
            .prepare(
                "SELECT path, files, dirs, bytes FROM dir_totals
                 WHERE substr(path, 1, length(?1)) = ?1
                   AND instr(substr(path, length(?1) + 1), '/') = 0
                 ORDER BY bytes DESC",
            )
            .map_err(map_err)?;
        let rows = stmt
            .query_map(params![prefix], |row| {
                Ok(DirTotals {
                    path: PathBuf::from(row.get::<_, String>(0)?),
                    files: row.get::<_, i64>(1)? as u64,
                    dirs: row.get::<_, i64>(2)? as u64,
                    bytes: row.get::<_, i64>(3)? as u64,
                })
            })
            .map_err(map_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(map_err)
    }

    /// Direct file children of a directory, largest first.
    pub fn direct_files(&self, path: &Path, limit: usize) -> Result<Vec<FileRecord>, String> {
        let key = path.to_string_lossy().trim_end_matches('/').to_string();
        let mut stmt = self
            .conn
            .prepare(
                "SELECT path, name, dir, size, mtime, inode, device, ext, mime, is_dir
                 FROM files WHERE is_dir = 0 AND dir = ?1 ORDER BY size DESC LIMIT ?2",
            )
            .map_err(map_err)?;
        let rows = stmt
            .query_map(params![key, limit as i64], row_record)
            .map_err(map_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(map_err)
    }

    /// Count files in the index.
    pub fn file_count(&self) -> u64 {
        self.conn
            .query_row("SELECT COUNT(*) FROM files WHERE is_dir = 0", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap_or(0) as u64
    }
}

fn row_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<FileRecord> {
    Ok(FileRecord {
        path: PathBuf::from(row.get::<_, String>(0)?),
        name: row.get(1)?,
        dir: PathBuf::from(row.get::<_, String>(2)?),
        size: row.get::<_, i64>(3)? as u64,
        mtime: row.get(4)?,
        inode: row.get::<_, i64>(5)? as u64,
        device: row.get::<_, i64>(6)? as u64,
        ext: row.get(7)?,
        mime: row.get(8)?,
        is_dir: row.get::<_, i64>(9)? != 0,
    })
}

pub(crate) fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Score a file record against lower-case query tokens.
pub fn score_record(record: &FileRecord, tokens: &[String], now: i64) -> u32 {
    let name = record.name.to_ascii_lowercase();
    let path = record.path.display().to_string().to_ascii_lowercase();
    let joined = tokens.join(" ");
    let mut score: u32 = 0;
    if name == joined {
        score += 1000;
    } else if name.starts_with(&joined) {
        score += 780;
    } else if name.contains(&joined) {
        score += 600;
    } else if path.contains(&joined) {
        score += 320;
    }
    for token in tokens {
        if name == *token {
            score += 180;
        } else if name.starts_with(token) {
            score += 120;
        } else if name.contains(token) {
            score += 70;
        } else if path.contains(token) {
            score += 25;
        }
    }
    if path.contains("/downloads/") {
        score += 160;
    }
    if path.contains("/documents/") {
        score += 110;
    }
    let age = now.saturating_sub(record.mtime);
    if record.mtime > 0 {
        if age <= 7 * 86_400 {
            score += 100;
        } else if age <= 30 * 86_400 {
            score += 50;
        }
    }
    if record.is_dir {
        score += 10;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::IndexConfig;
    use crate::scan::build_index;
    use std::fs;

    #[test]
    fn search_and_aggregate_queries_work() {
        let dir = std::env::temp_dir().join(format!("ittai-index-db-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("home");
        fs::create_dir_all(root.join("Documents/work")).unwrap();
        fs::create_dir_all(root.join("Downloads")).unwrap();
        fs::write(root.join("Documents/work/report.pdf"), b"%PDF-1.4").unwrap();
        fs::write(root.join("Documents/notes.md"), b"# notes\n").unwrap();
        fs::write(root.join("Downloads/photo.jpg"), vec![0_u8; 2048]).unwrap();
        let index_dir = dir.join("index");
        let mut config = IndexConfig::new(&index_dir, vec![root.clone()]);
        config.excluded_paths.clear();
        let outcome = build_index(&index_dir, &config, false).unwrap();
        assert!(matches!(outcome, crate::model::BuildOutcome::Completed(_)));
        let index = FileIndex::open(&index_dir.join("index.db")).unwrap();
        let hits = index.search("report", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].record.name, "report.pdf");
        assert!(index.search("zzzz", 10).unwrap().is_empty());
        let by_size = index.files_by_size(None, 1000, 10).unwrap();
        assert_eq!(by_size.len(), 1);
        assert_eq!(by_size[0].name, "photo.jpg");
        let encoded = index
            .files_by_size(Some(&root.join("Documents")), 1, 10)
            .unwrap();
        assert_eq!(encoded.len(), 2);
        let old = index.files_older_than(None, i64::MAX, 10).unwrap();
        assert_eq!(old.len(), 3);
        let pdf = index.files_by_extension("pdf", None, 10).unwrap();
        assert_eq!(pdf.len(), 1);
        let totals = index.dir_totals(&root).unwrap().unwrap();
        assert_eq!(totals.files, 3);
        assert_eq!(totals.dirs, 3);
        assert!(totals.bytes >= 2048);
        let children = index.child_dirs(&root).unwrap();
        assert_eq!(children.len(), 2);
        let direct = index.direct_files(&root.join("Documents"), 10).unwrap();
        assert_eq!(direct.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }
}
