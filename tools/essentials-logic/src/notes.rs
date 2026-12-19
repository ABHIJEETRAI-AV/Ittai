//! Quick Notes logic: SQLite storage with FTS5 search, pin, 30-day trash,
//! Markdown folder export and import. GUI-free.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ittai_core::tool::{
    LaunchTarget, QuickAction, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec,
};
use ittai_storage::Paths;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Autosave debounce and maximum delay in milliseconds.
pub const AUTOSAVE_INTERVAL_MS: u64 = 700;
/// Days that deleted notes stay in the in-app trash.
pub const TRASH_RETENTION_DAYS: i64 = 30;
/// Maximum imported file size in bytes.
pub const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum number of files imported in one folder import.
pub const MAX_IMPORT_FILES: usize = 5000;

/// Tool spec for Quick Notes.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "quick-notes".into(),
        name: "Quick Notes".into(),
        short_description: "Private Markdown notes with search and trash".into(),
        long_description: "Write Markdown notes with live styling, search with SQLite FTS5, pin notes, move them to a 30-day in-app trash, and export or import a folder of Markdown files. Notes stay on this device.".into(),
        category: ToolCategory::Text,
        keywords: vec![
            "notes".into(),
            "note".into(),
            "notepad".into(),
            "markdown".into(),
            "journal".into(),
            "memo".into(),
        ],
        icon: "notes".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-essentials".into(),
            args: vec!["run".into(), "quick-notes".into()],
        },
        file_types: vec!["text/markdown".into(), ".md".into(), "text/plain".into()],
        quick_actions: vec![QuickAction {
            id: "new-note".into(),
            label: "New note".into(),
            arguments: vec!["--new".into()],
        }],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// A note row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Row id.
    pub id: i64,
    /// Optional title.
    pub title: String,
    /// Markdown body.
    pub body: String,
    /// Pinned flag.
    pub pinned: bool,
    /// Created Unix time.
    pub created_at: i64,
    /// Updated Unix time.
    pub updated_at: i64,
    /// Trash time, when the note is in the trash.
    pub deleted_at: Option<i64>,
}

impl Note {
    /// Title shown in lists: title, else first non-empty body line, else
    /// `Untitled`.
    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.trim().to_string();
        }
        if let Some(line) = self
            .body
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
        {
            let clean = line.trim_start_matches('#').trim();
            if !clean.is_empty() {
                return clean.chars().take(80).collect();
            }
        }
        "Untitled".into()
    }

    /// Short single-line preview of the body.
    pub fn preview(&self) -> String {
        let mut lines = self
            .body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let first = lines.next().unwrap_or("");
        let second = lines.next().unwrap_or("");
        for candidate in [first, second] {
            let clean = candidate.trim_start_matches('#').trim();
            if !clean.is_empty()
                && clean.chars().take(80).collect::<String>() != self.display_title()
            {
                return clean.chars().take(90).collect();
            }
        }
        String::new()
    }
}

/// Current Unix time in seconds.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Default notes database path.
pub fn default_db_path() -> PathBuf {
    match Paths::from_env() {
        Ok(paths) => paths.data_dir.join("notes.db"),
        Err(_) => std::env::temp_dir().join("ittai-notes.db"),
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL DEFAULT '',
    pinned INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_notes_deleted ON notes (deleted_at);
CREATE INDEX IF NOT EXISTS idx_notes_updated ON notes (updated_at DESC);
CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
    title, body, content='notes', content_rowid='id'
);
CREATE TRIGGER IF NOT EXISTS notes_ai AFTER INSERT ON notes BEGIN
    INSERT INTO notes_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
END;
CREATE TRIGGER IF NOT EXISTS notes_ad AFTER DELETE ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, body)
    VALUES ('delete', old.id, old.title, old.body);
END;
CREATE TRIGGER IF NOT EXISTS notes_au AFTER UPDATE ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, body)
    VALUES ('delete', old.id, old.title, old.body);
    INSERT INTO notes_fts(rowid, title, body) VALUES (new.id, new.title, new.body);
END;
";

/// Notes database.
pub struct NotesStore {
    conn: Connection,
    path: PathBuf,
}

impl NotesStore {
    /// Open or create the database file. FTS5 is required and checked here.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let conn = Connection::open(&path).map_err(db_error)?;
        let store = Self::from_connection(conn, path)?;
        Ok(store)
    }

    /// Open an in-memory database for tests.
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(db_error)?;
        Self::from_connection(conn, PathBuf::from(":memory:"))
    }

    fn from_connection(conn: Connection, path: PathBuf) -> Result<Self, String> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;",
        )
        .map_err(db_error)?;
        conn.execute_batch(SCHEMA).map_err(|error| {
            format!(
                "cannot open notes database with FTS5 support (SQLite must be built with FTS5): {error}"
            )
        })?;
        Ok(Self { conn, path })
    }

    /// Database file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// True when FTS5 is available in this SQLite build.
    pub fn fts5_available(&self) -> bool {
        let created = self
            .conn
            .execute_batch("CREATE VIRTUAL TABLE temp.ittai_fts5_check USING fts5(x);")
            .is_ok();
        let _ = self
            .conn
            .execute_batch("DROP TABLE IF EXISTS temp.ittai_fts5_check;");
        created
    }

    /// Create an empty note immediately and return its id.
    pub fn create_note(&self, now: i64) -> Result<i64, String> {
        self.conn
            .execute(
                "INSERT INTO notes (title, body, pinned, created_at, updated_at) VALUES ('', '', 0, ?1, ?1)",
                params![now],
            )
            .map_err(db_error)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Create a note with title and body.
    pub fn create_with_content(&self, title: &str, body: &str, now: i64) -> Result<i64, String> {
        self.conn
            .execute(
                "INSERT INTO notes (title, body, pinned, created_at, updated_at) VALUES (?1, ?2, 0, ?3, ?3)",
                params![title, body, now],
            )
            .map_err(db_error)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Save title and body. Used by debounced autosave and save on close.
    pub fn save_note(&self, id: i64, title: &str, body: &str, now: i64) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET title = ?1, body = ?2, updated_at = ?3 WHERE id = ?4",
                params![title, body, now, id],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err(format!("note {id} does not exist"));
        }
        Ok(())
    }

    /// Read one note.
    pub fn get_note(&self, id: i64) -> Result<Option<Note>, String> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, title, body, pinned, created_at, updated_at, deleted_at FROM notes WHERE id = ?1",
            )
            .map_err(db_error)?;
        let note = statement
            .query_row(params![id], map_note)
            .optional()
            .map_err(db_error)?;
        Ok(note)
    }

    /// List notes that are not in the trash, pinned first then most recently
    /// updated. A non-empty query searches title and body with FTS5.
    pub fn list_notes(&self, query: &str) -> Result<Vec<Note>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut statement = self
                .conn
                .prepare(
                    "SELECT id, title, body, pinned, created_at, updated_at, deleted_at
                     FROM notes WHERE deleted_at IS NULL
                     ORDER BY pinned DESC, updated_at DESC, id DESC",
                )
                .map_err(db_error)?;
            let rows = statement.query_map([], map_note).map_err(db_error)?;
            let mut notes = Vec::new();
            for row in rows {
                notes.push(row.map_err(db_error)?);
            }
            return Ok(notes);
        }

        let fts_query_text = fts_query(trimmed);
        let mut statement = self
            .conn
            .prepare(
                "SELECT n.id, n.title, n.body, n.pinned, n.created_at, n.updated_at, n.deleted_at
                 FROM notes n JOIN notes_fts f ON f.rowid = n.id
                 WHERE notes_fts MATCH ?1 AND n.deleted_at IS NULL
                 ORDER BY n.pinned DESC, n.updated_at DESC, n.id DESC",
            )
            .map_err(db_error)?;
        let rows = statement
            .query_map(params![fts_query_text], map_note)
            .map_err(db_error)?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row.map_err(db_error)?);
        }
        Ok(notes)
    }

    /// Pin or unpin a note.
    pub fn set_pinned(&self, id: i64, pinned: bool, now: i64) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET pinned = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![i64::from(pinned), now, id],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err(format!("note {id} does not exist"));
        }
        Ok(())
    }

    /// Move a note to the in-app trash. Nothing is deleted immediately.
    pub fn trash_note(&self, id: i64, now: i64) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET deleted_at = ?1, pinned = 0, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, id],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err(format!("note {id} is not active"));
        }
        Ok(())
    }

    /// Purge trashed notes older than the retention period. Returns the count.
    pub fn purge_trash(&self, now: i64) -> Result<usize, String> {
        let cutoff = now - TRASH_RETENTION_DAYS * 86_400;
        let removed = self
            .conn
            .execute(
                "DELETE FROM notes WHERE deleted_at IS NOT NULL AND deleted_at <= ?1",
                params![cutoff],
            )
            .map_err(db_error)?;
        Ok(removed)
    }

    /// List the trash after purging expired entries.
    pub fn list_trash(&self, now: i64) -> Result<Vec<Note>, String> {
        self.purge_trash(now)?;
        let mut statement = self
            .conn
            .prepare(
                "SELECT id, title, body, pinned, created_at, updated_at, deleted_at
                 FROM notes WHERE deleted_at IS NOT NULL
                 ORDER BY deleted_at DESC, id DESC",
            )
            .map_err(db_error)?;
        let rows = statement.query_map([], map_note).map_err(db_error)?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row.map_err(db_error)?);
        }
        Ok(notes)
    }

    /// Restore a note from the trash.
    pub fn restore_note(&self, id: i64, now: i64) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![now, id],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err(format!("note {id} is not in the trash"));
        }
        Ok(())
    }

    /// Permanently delete a note that is already in the trash.
    pub fn delete_forever(&self, id: i64) -> Result<(), String> {
        let changed = self
            .conn
            .execute(
                "DELETE FROM notes WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![id],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err(format!("note {id} is not in the trash"));
        }
        Ok(())
    }

    /// Export every active note to a Markdown file in `dir`. Existing files
    /// are never overwritten; a numbered suffix is added instead.
    pub fn export_all(&self, dir: &Path) -> Result<usize, String> {
        std::fs::create_dir_all(dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
        let notes = self.list_notes("")?;
        let mut written = 0;
        for note in notes {
            let base = sanitize_filename(&note.display_title())
                .unwrap_or_else(|| format!("note-{}", note.id));
            let path = unique_path(dir, &base, "md");
            let text = if note.title.trim().is_empty() {
                note.body.clone()
            } else {
                format!("# {}\n\n{}", note.title.trim(), note.body)
            };
            atomic_write(&path, text.as_bytes())?;
            written += 1;
        }
        Ok(written)
    }

    /// Import `.md` files from `dir`. Each file becomes a new note. Existing
    /// notes are never changed.
    pub fn import_dir(&self, dir: &Path, now: i64) -> Result<usize, String> {
        let entries = std::fs::read_dir(dir)
            .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            {
                files.push(path);
            }
        }
        files.sort();
        let mut imported = 0;
        for path in files.into_iter().take(MAX_IMPORT_FILES) {
            let metadata = std::fs::metadata(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            if metadata.len() > MAX_IMPORT_BYTES {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            let (title, body) = split_markdown(&text, &path);
            self.create_with_content(&title, &body, now)?;
            imported += 1;
        }
        Ok(imported)
    }
}

fn db_error(error: rusqlite::Error) -> String {
    format!("notes database error: {error}")
}

fn map_note(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    let pinned: i64 = row.get(3)?;
    Ok(Note {
        id: row.get(0)?,
        title: row.get(1)?,
        body: row.get(2)?,
        pinned: pinned != 0,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        deleted_at: row.get(6)?,
    })
}

fn fts_query(input: &str) -> String {
    input
        .split_whitespace()
        .filter(|term| !term.is_empty())
        .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn sanitize_filename(title: &str) -> Option<String> {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in title.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 60 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn unique_path(dir: &Path, base: &str, extension: &str) -> PathBuf {
    let first = dir.join(format!("{base}.{extension}"));
    if !first.exists() {
        return first;
    }
    for index in 2..10_000 {
        let candidate = dir.join(format!("{base}-{index}.{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{base}-{}.{extension}", std::process::id()))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "note".to_string());
    let temp = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    let write = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = write {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("cannot write {}: {error}", temp.display()));
    }
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("cannot replace {}: {error}", path.display()));
    }
    Ok(())
}

fn split_markdown(text: &str, path: &Path) -> (String, String) {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    if let Some(title) = first.strip_prefix("# ") {
        let rest: String = lines.collect::<Vec<_>>().join("\n");
        (
            title.trim().to_string(),
            rest.trim_start_matches('\n').to_string(),
        )
    } else {
        let title = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Imported note")
            .to_string();
        (title, text.to_string())
    }
}

/// True when `elapsed` since the first unsaved change reached the autosave
/// interval. UI timers call this to bound data loss on a hard kill.
pub fn autosave_due(elapsed: Duration) -> bool {
    elapsed >= Duration::from_millis(AUTOSAVE_INTERVAL_MS)
}

/// Run headless `--json`: list active notes as JSON.
pub fn run_headless(db_path: Option<&Path>, query: &str) -> Result<serde_json::Value, String> {
    let path = db_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_db_path);
    let store = NotesStore::open(&path)?;
    let notes = store.list_notes(query)?;
    let items: Vec<serde_json::Value> = notes
        .iter()
        .map(|note| {
            serde_json::json!({
                "id": note.id,
                "title": note.display_title(),
                "pinned": note.pinned,
                "updated_at": note.updated_at,
            })
        })
        .collect();
    Ok(serde_json::json!({
        "tool": "quick-notes",
        "database": path.display().to_string(),
        "fts5": store.fts5_available(),
        "notes": items,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ittai-notes-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn spec_is_valid_and_has_new_note_quick_action() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "quick-notes");
        assert_eq!(spec.quick_actions[0].id, "new-note");
        assert_eq!(spec.quick_actions[0].arguments, vec!["--new"]);
    }

    #[test]
    fn sqlite_build_has_fts5() {
        let store = NotesStore::open_in_memory().unwrap();
        assert!(store.fts5_available());
    }

    #[test]
    fn create_save_search_pin_and_order() {
        let store = NotesStore::open_in_memory().unwrap();
        let first = store
            .create_with_content("Shopping", "milk and eggs", 100)
            .unwrap();
        let second = store
            .create_with_content("Project", "Rust notes about markdown", 200)
            .unwrap();
        let empty = store.create_note(300).unwrap();

        let notes = store.list_notes("").unwrap();
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].id, empty);
        assert_eq!(notes[0].display_title(), "Untitled");

        // Save an empty note later with content.
        store
            .save_note(first, "Shopping", "milk, eggs and bread", 400)
            .unwrap();
        assert_eq!(
            store.get_note(first).unwrap().unwrap().body,
            "milk, eggs and bread"
        );

        // FTS5 search and prefix search.
        let found = store.list_notes("bread").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, first);
        let prefix = store.list_notes("proj").unwrap();
        assert_eq!(prefix.len(), 1);
        assert_eq!(prefix[0].id, second);
        // Special characters do not break search.
        let _ = store.list_notes("\" ( ) *").unwrap();

        // Pinned notes come first.
        store.set_pinned(first, true, 500).unwrap();
        let notes = store.list_notes("").unwrap();
        assert_eq!(notes[0].id, first);
        assert!(notes[0].pinned);
        assert_eq!(notes[1].id, empty);
    }

    #[test]
    fn trash_restore_and_30_day_purge() {
        let store = NotesStore::open_in_memory().unwrap();
        let keep = store.create_with_content("Keep", "active", 100).unwrap();
        let old = store.create_with_content("Old", "old", 100).unwrap();
        let recent = store.create_with_content("Recent", "recent", 100).unwrap();
        let day = 86_400_i64;
        let now = 100 * day;
        store.trash_note(old, now - 31 * day).unwrap();
        store.trash_note(recent, now - 10 * day).unwrap();

        // Trashed notes leave the active list.
        let active = store.list_notes("").unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, keep);
        assert!(store.trash_note(keep, now).is_ok());
        store.restore_note(keep, now).unwrap();
        assert_eq!(store.list_notes("").unwrap().len(), 1);

        // Old trash is purged, recent trash is kept.
        let trash = store.list_trash(now).unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, recent);
        assert!(store.get_note(old).unwrap().is_none());
        store.restore_note(recent, now).unwrap();
        assert_eq!(store.list_notes("").unwrap().len(), 2);
    }

    #[test]
    fn export_import_roundtrip_never_overwrites() {
        let dir = temp_dir("export");
        let export_dir = dir.join("out");
        let import_dir = dir.join("in");
        let db_path = dir.join("notes.db");
        let store = NotesStore::open(&db_path).unwrap();
        store
            .create_with_content("Trip Plan", "# packing\n- socks\n- map", 100)
            .unwrap();
        store.create_note(200).unwrap();
        store.trash_note(1 + 1, 300).unwrap();

        let exported = store.export_all(&export_dir).unwrap();
        assert_eq!(exported, 1);
        let files: Vec<PathBuf> = std::fs::read_dir(&export_dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("trip-plan.md"));
        let content = std::fs::read_to_string(&files[0]).unwrap();
        assert!(content.starts_with("# Trip Plan\n\n# packing"));

        // Exporting again does not overwrite the first file.
        store.export_all(&export_dir).unwrap();
        assert_eq!(std::fs::read_dir(&export_dir).unwrap().count(), 2);

        // Import into a fresh database.
        std::fs::create_dir_all(&import_dir).unwrap();
        std::fs::copy(&files[0], import_dir.join("trip-plan.md")).unwrap();
        std::fs::write(import_dir.join("plain.md"), "Just a plain note").unwrap();
        std::fs::write(import_dir.join("skip.txt"), "not markdown").unwrap();
        let target = NotesStore::open(dir.join("imported.db")).unwrap();
        let imported = target.import_dir(&import_dir, 500).unwrap();
        assert_eq!(imported, 2);
        let notes = target.list_notes("").unwrap();
        assert_eq!(notes.len(), 2);
        let titles: Vec<String> = notes.iter().map(Note::display_title).collect();
        assert!(titles.contains(&"Trip Plan".to_string()));
        assert!(titles.contains(&"plain".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn autosave_interval_is_bounded_and_title_falls_back() {
        assert!(!autosave_due(Duration::from_millis(
            AUTOSAVE_INTERVAL_MS - 1
        )));
        assert!(autosave_due(Duration::from_millis(AUTOSAVE_INTERVAL_MS)));
        let store = NotesStore::open_in_memory().unwrap();
        let id = store
            .create_with_content("", "First line\nsecond line", 1)
            .unwrap();
        let note = store.get_note(id).unwrap().unwrap();
        assert_eq!(note.display_title(), "First line");
    }

    #[test]
    fn headless_lists_notes_json() {
        let dir = temp_dir("headless");
        let db = dir.join("notes.db");
        {
            let store = NotesStore::open(&db).unwrap();
            store.create_with_content("Hello", "world", 10).unwrap();
        }
        let value = run_headless(Some(&db), "world").unwrap();
        assert_eq!(value["tool"], "quick-notes");
        assert_eq!(value["fts5"], true);
        assert_eq!(value["notes"][0]["title"], "Hello");
        let _ = std::fs::remove_dir_all(dir);
    }
}
