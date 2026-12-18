//! SQLite helper with versioned migrations tracked in `PRAGMA user_version`.

use std::path::Path;

use rusqlite::Connection;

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
pub const MIGRATIONS: &[Migration] = &[Migration {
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
}];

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
        assert_eq!(db.migrate().unwrap(), 1);
        assert_eq!(db.schema_version().unwrap(), 1);

        let count: i64 = db
            .connection()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('favorites', 'activity')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);

        // Running migrations again is a no-op.
        assert_eq!(db.migrate().unwrap(), 0);
        assert_eq!(db.schema_version().unwrap(), 1);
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
            assert_eq!(db.schema_version().unwrap(), 1);
        }
        fs::remove_dir_all(dir).unwrap();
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
