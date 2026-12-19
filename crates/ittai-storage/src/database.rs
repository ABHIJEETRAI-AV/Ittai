//! SQLite helper with versioned migrations tracked in `PRAGMA user_version`.

use std::path::Path;

use rusqlite::Connection;

use ittai_core::search::ToolUsage;

use crate::StorageError;

/// One schema migration. Versions must be positive and unique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    /// Schema version after this migration runs.
    pub version: i64,
    /// Short name for logs and debugging.
    pub name: &'static str,
    /// SQL statements to run inside one transaction.
    pub sql: &'static str,
}

/// The migrations shipped with ittai, in order.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "initial",
        sql: "
        CREATE TABLE favorites (
            tool_id TEXT PRIMARY KEY NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE activity (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            tool_id TEXT NOT NULL,
            action TEXT NOT NULL,
            detail TEXT,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX idx_activity_created_at ON activity (created_at DESC);
    ",
    },
    Migration {
        version: 2,
        name: "tool_usage",
        sql: "
        CREATE TABLE tool_usage (
            tool_id TEXT PRIMARY KEY NOT NULL,
            use_count INTEGER NOT NULL DEFAULT 0,
            last_used_at INTEGER NOT NULL DEFAULT 0
        );
    ",
    },
];

/// A SQLite connection with migration support.
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open or create a database file and enable foreign keys.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let conn = Connection::open(path)?;
        let database = Self { conn };
        database.enable_foreign_keys()?;
        Ok(database)
    }

    /// Open an in-memory database with foreign keys enabled.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let database = Self { conn };
        database.enable_foreign_keys()?;
        Ok(database)
    }

    /// Access the underlying connection.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    fn enable_foreign_keys(&self) -> Result<(), StorageError> {
        self.conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(())
    }

    /// The current schema version (`PRAGMA user_version`).
    pub fn schema_version(&self) -> Result<i64, StorageError> {
        let version = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
        Ok(version)
    }

    /// Apply the built-in migrations. Returns the number of migrations applied.
    pub fn migrate(&mut self) -> Result<u32, StorageError> {
        self.apply_migrations(MIGRATIONS)
    }

    /// Record a tool launch and update its use count and timestamp.
    pub fn record_tool_launch(&self, tool_id: &str, now_unix: u64) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO tool_usage (tool_id, use_count, last_used_at)
             VALUES (?1, 1, ?2)
             ON CONFLICT(tool_id) DO UPDATE SET
                 use_count = use_count + 1,
                 last_used_at = excluded.last_used_at",
            rusqlite::params![tool_id, i64::try_from(now_unix).unwrap_or(i64::MAX)],
        )?;
        Ok(())
    }

    /// Return the most recently used tools first, with their counters.
    pub fn recent_tool_usage(&self, limit: u32) -> Result<Vec<(String, ToolUsage)>, StorageError> {
        let mut statement = self.conn.prepare(
            "SELECT tool_id, use_count, last_used_at FROM tool_usage
             ORDER BY last_used_at DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            let id: String = row.get(0)?;
            let use_count: i64 = row.get(1)?;
            let last_used_at: i64 = row.get(2)?;
            Ok((
                id,
                ToolUsage {
                    use_count: u64::try_from(use_count).unwrap_or(0),
                    last_used_at: u64::try_from(last_used_at).unwrap_or(0),
                },
            ))
        })?;
        let mut recent = Vec::new();
        for row in rows {
            recent.push(row?);
        }
        Ok(recent)
    }

    /// Read usage counters for search frecency.
    pub fn tool_usage(&self) -> Result<std::collections::HashMap<String, ToolUsage>, StorageError> {
        let mut statement = self
            .conn
            .prepare("SELECT tool_id, use_count, last_used_at FROM tool_usage")?;
        let rows = statement.query_map([], |row| {
            let id: String = row.get(0)?;
            let use_count: i64 = row.get(1)?;
            let last_used_at: i64 = row.get(2)?;
            Ok((
                id,
                ToolUsage {
                    use_count: u64::try_from(use_count).unwrap_or(0),
                    last_used_at: u64::try_from(last_used_at).unwrap_or(0),
                },
            ))
        })?;
        let mut usage = std::collections::HashMap::new();
        for row in rows {
            let (id, stats) = row?;
            usage.insert(id, stats);
        }
        Ok(usage)
    }

    /// Return favorite tool ids, newest first.
    pub fn favorites(&self) -> Result<Vec<String>, StorageError> {
        let mut statement = self
            .conn
            .prepare("SELECT tool_id FROM favorites ORDER BY created_at DESC")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut favorites = Vec::new();
        for row in rows {
            favorites.push(row?);
        }
        Ok(favorites)
    }

    /// Add or remove a favorite tool id.
    pub fn set_favorite(
        &self,
        tool_id: &str,
        favorite: bool,
        now_unix: u64,
    ) -> Result<(), StorageError> {
        if favorite {
            self.conn.execute(
                "INSERT INTO favorites (tool_id, created_at) VALUES (?1, ?2)
                 ON CONFLICT(tool_id) DO NOTHING",
                rusqlite::params![tool_id, i64::try_from(now_unix).unwrap_or(i64::MAX)],
            )?;
        } else {
            self.conn
                .execute("DELETE FROM favorites WHERE tool_id = ?1", [tool_id])?;
        }
        Ok(())
    }

    /// Apply a custom ordered migration list. Each migration runs in its own
    /// transaction and updates `PRAGMA user_version`.
    pub fn apply_migrations(&mut self, migrations: &[Migration]) -> Result<u32, StorageError> {
        let mut current = self.schema_version()?;
        let mut migrations: Vec<&Migration> = migrations.iter().collect();
        migrations.sort_by_key(|migration| migration.version);

        let mut applied = 0;
        for migration in migrations {
            if migration.version <= current {
                continue;
            }
            let tx = self.conn.transaction()?;
            tx.execute_batch(migration.sql)?;
            tx.pragma_update(None, "user_version", migration.version)?;
            tx.commit()?;
            current = migration.version;
            applied += 1;
        }
        Ok(applied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ittai-db-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fresh_database_runs_builtin_migrations() {
        let mut db = Database::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), 0);
        assert_eq!(db.migrate().unwrap(), 2);
        assert_eq!(db.schema_version().unwrap(), 2);

        let count: i64 = db
            .connection()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('favorites', 'activity', 'tool_usage')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 3);

        // Running migrations again is a no-op.
        assert_eq!(db.migrate().unwrap(), 0);
        assert_eq!(db.schema_version().unwrap(), 2);
    }

    #[test]
    fn tables_accept_rows() {
        let mut db = Database::open_in_memory().unwrap();
        db.migrate().unwrap();
        db.connection()
            .execute(
                "INSERT INTO favorites (tool_id, created_at) VALUES (?1, ?2)",
                ("pdf-merge", 1_700_000_000_i64),
            )
            .unwrap();
        let stored: String = db
            .connection()
            .query_row("SELECT tool_id FROM favorites", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stored, "pdf-merge");
    }

    #[test]
    fn applies_migrations_step_by_step() {
        let mut db = Database::open_in_memory().unwrap();
        let migrations = [
            Migration {
                version: 1,
                name: "one",
                sql: "CREATE TABLE a (id INTEGER PRIMARY KEY);",
            },
            Migration {
                version: 3,
                name: "three",
                sql: "CREATE TABLE c (id INTEGER PRIMARY KEY);",
            },
            Migration {
                version: 2,
                name: "two",
                sql: "CREATE TABLE b (id INTEGER PRIMARY KEY);",
            },
        ];
        // Unsorted input is sorted before applying.
        assert_eq!(db.apply_migrations(&migrations).unwrap(), 3);
        assert_eq!(db.schema_version().unwrap(), 3);
        assert_eq!(db.apply_migrations(&migrations).unwrap(), 0);
    }

    #[test]
    fn failed_migration_does_not_advance_version() {
        let mut db = Database::open_in_memory().unwrap();
        let bad = [Migration {
            version: 1,
            name: "bad",
            sql: "CREATE TABLE broken (id INTEGER; THIS IS NOT SQL;",
        }];
        assert!(db.apply_migrations(&bad).is_err());
        assert_eq!(db.schema_version().unwrap(), 0);
    }

    #[test]
    fn file_database_persists_version() {
        let dir = temp_dir("persist");
        let path = dir.join("ittai.db");
        {
            let mut db = Database::open(&path).unwrap();
            db.migrate().unwrap();
        }
        {
            let db = Database::open(&path).unwrap();
            assert_eq!(db.schema_version().unwrap(), 2);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn records_launches_lazily() {
        let mut db = Database::open_in_memory().unwrap();
        db.migrate().unwrap();
        db.record_tool_launch("about", 1_000).unwrap();
        db.record_tool_launch("about", 2_000).unwrap();
        db.record_tool_launch("pdf-merge", 1_500).unwrap();

        let usage = db.tool_usage().unwrap();
        assert_eq!(
            usage.get("about"),
            Some(&ToolUsage {
                use_count: 2,
                last_used_at: 2_000,
            })
        );
        assert_eq!(
            usage.get("pdf-merge"),
            Some(&ToolUsage {
                use_count: 1,
                last_used_at: 1_500,
            })
        );

        let recent = db.recent_tool_usage(10).unwrap();
        assert_eq!(recent[0].0, "about");
        assert_eq!(recent[1].0, "pdf-merge");
        assert_eq!(db.recent_tool_usage(1).unwrap().len(), 1);
    }

    #[test]
    fn foreign_keys_are_enabled() {
        let db = Database::open_in_memory().unwrap();
        let enabled: i64 = db
            .connection()
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(enabled, 1);
    }
}
