//! SQLite undo journal for applied plans and whole-plan Undo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::apply::UndoProgress;
use crate::plan::ScheduledStep;
use crate::trash;

/// Kind of a recorded physical step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppliedKind {
    /// Rename or same-volume move.
    Rename,
    /// Copy made by a cross-volume move. Undo moves the copy to the Trash.
    Copy,
    /// Move to Trash. Undo restores the trashed file.
    Trash,
    /// Create a folder. Undo removes it when empty.
    CreateDir,
}

impl AppliedKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Rename => "rename",
            Self::Copy => "copy",
            Self::Trash => "trash",
            Self::CreateDir => "create-dir",
        }
    }

    fn from_str(value: &str) -> Option<Self> {
        match value {
            "rename" => Some(Self::Rename),
            "copy" => Some(Self::Copy),
            "trash" => Some(Self::Trash),
            "create-dir" => Some(Self::CreateDir),
            _ => None,
        }
    }
}

/// One applied step stored in the journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedStep {
    /// Order inside the plan, starting at 1.
    pub seq: i64,
    /// Step kind.
    pub kind: AppliedKind,
    /// Source path or original path for Trash steps.
    pub from: String,
    /// Destination path or located Trash copy for Trash steps.
    pub to: String,
}

impl AppliedStep {
    /// Convert a scheduled step with an extra sequence number.
    pub fn from_scheduled(seq: i64, step: &ScheduledStep, trashed: Option<&Path>) -> Self {
        match step {
            ScheduledStep::Rename { from, to } => Self {
                seq,
                kind: AppliedKind::Rename,
                from: from.to_string_lossy().into_owned(),
                to: to.to_string_lossy().into_owned(),
            },
            ScheduledStep::Copy { from, to } => Self {
                seq,
                kind: AppliedKind::Copy,
                from: from.to_string_lossy().into_owned(),
                to: to.to_string_lossy().into_owned(),
            },
            ScheduledStep::Trash { path } => Self {
                seq,
                kind: AppliedKind::Trash,
                from: path.to_string_lossy().into_owned(),
                to: trashed
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            },
            ScheduledStep::CreateDir { path } => Self {
                seq,
                kind: AppliedKind::CreateDir,
                from: path.to_string_lossy().into_owned(),
                to: String::new(),
            },
        }
    }
}

/// Stored plan record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRecord {
    /// Plan id.
    pub id: i64,
    /// Title for the Undo UI.
    pub title: String,
    /// `applying`, `applied`, `partial`, `undone` or `undo-partial`.
    pub status: String,
    /// Creation time in unix seconds.
    pub created_unix: i64,
    /// Applied steps in sequence order.
    pub steps: Vec<AppliedStep>,
}

/// Result of undoing a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoReport {
    /// Plan id.
    pub plan_id: i64,
    /// Steps reversed.
    pub undone_steps: usize,
    /// Errors that prevented complete undo.
    pub errors: Vec<String>,
    /// True when the whole tree was restored.
    pub complete: bool,
}

/// SQLite journal of applied steps.
pub struct Journal {
    connection: Connection,
}

impl Journal {
    /// Default journal path: `$XDG_DATA_HOME/ittai/fileops/journal.db`.
    pub fn default_path() -> Result<PathBuf, String> {
        ittai_storage::Paths::from_env()
            .map(|paths| paths.data_dir.join("fileops").join("journal.db"))
            .map_err(|error| format!("cannot locate data directory: {error}"))
    }

    /// Open or create the journal database at `path`.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let connection =
            Connection::open(path).map_err(|error| format!("cannot open undo journal: {error}"))?;
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = FULL;
                 CREATE TABLE IF NOT EXISTS plans (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     title TEXT NOT NULL,
                     status TEXT NOT NULL,
                     created_unix INTEGER NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS steps (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     plan_id INTEGER NOT NULL,
                     seq INTEGER NOT NULL,
                     kind TEXT NOT NULL,
                     from_path TEXT NOT NULL,
                     to_path TEXT NOT NULL,
                     FOREIGN KEY(plan_id) REFERENCES plans(id)
                 );
                 CREATE INDEX IF NOT EXISTS steps_plan ON steps(plan_id, seq);",
            )
            .map_err(|error| format!("cannot prepare undo journal: {error}"))?;
        Ok(Self { connection })
    }

    /// Start a plan record and return its id.
    pub fn begin(&self, title: &str) -> Result<i64, String> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        self.connection
            .execute(
                "INSERT INTO plans (title, status, created_unix) VALUES (?1, 'applying', ?2)",
                params![title, now],
            )
            .map_err(|error| format!("cannot start journal entry: {error}"))?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Record one applied step. The step is durable before apply moves on.
    pub fn record_step(&self, plan_id: i64, step: &AppliedStep) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO steps (plan_id, seq, kind, from_path, to_path) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![plan_id, step.seq, step.kind.as_str(), step.from, step.to],
            )
            .map_err(|error| format!("cannot record undo step: {error}"))?;
        Ok(())
    }

    /// Mark the plan status.
    pub fn finish(&self, plan_id: i64, status: &str) -> Result<(), String> {
        self.connection
            .execute(
                "UPDATE plans SET status = ?2 WHERE id = ?1",
                params![plan_id, status],
            )
            .map_err(|error| format!("cannot update undo journal: {error}"))?;
        Ok(())
    }

    /// Read a plan record.
    pub fn plan(&self, plan_id: i64) -> Result<Option<PlanRecord>, String> {
        let row = self
            .connection
            .query_row(
                "SELECT id, title, status, created_unix FROM plans WHERE id = ?1",
                params![plan_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                },
            )
            .ok();
        let Some((id, title, status, created_unix)) = row else {
            return Ok(None);
        };
        Ok(Some(PlanRecord {
            id,
            title,
            status,
            created_unix,
            steps: self.steps(plan_id)?,
        }))
    }

    /// Read steps in ascending order.
    pub fn steps(&self, plan_id: i64) -> Result<Vec<AppliedStep>, String> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT seq, kind, from_path, to_path FROM steps WHERE plan_id = ?1 ORDER BY seq ASC",
            )
            .map_err(|error| format!("cannot read undo journal: {error}"))?;
        let rows = statement
            .query_map(params![plan_id], |row| {
                let seq: i64 = row.get(0)?;
                let kind: String = row.get(1)?;
                let from: String = row.get(2)?;
                let to: String = row.get(3)?;
                Ok((seq, kind, from, to))
            })
            .map_err(|error| format!("cannot read undo steps: {error}"))?;
        let mut steps = Vec::new();
        for row in rows.flatten() {
            let (seq, kind, from, to) = row;
            if let Some(kind) = AppliedKind::from_str(&kind) {
                steps.push(AppliedStep {
                    seq,
                    kind,
                    from,
                    to,
                });
            }
        }
        Ok(steps)
    }

    /// Latest plan that can still be undone (applied, partial or interrupted).
    pub fn latest_undoable(&self) -> Result<Option<PlanRecord>, String> {
        let id: Option<i64> = self
            .connection
            .query_row(
                "SELECT id FROM plans WHERE status IN ('applied', 'partial', 'applying') ORDER BY id DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .ok();
        match id {
            Some(id) => self.plan(id),
            None => Ok(None),
        }
    }

    /// Undo every applied step of a plan in reverse order.
    pub fn undo(
        &self,
        plan_id: i64,
        progress: &mut dyn FnMut(UndoProgress),
        cancel: Option<&AtomicBool>,
    ) -> Result<UndoReport, String> {
        let Some(record) = self.plan(plan_id)? else {
            return Err(format!("plan {plan_id} is not in the undo journal"));
        };
        if record.status == "undone" {
            return Err("this plan has already been undone".into());
        }
        let mut steps = record.steps.clone();
        steps.sort_by_key(|step| std::cmp::Reverse(step.seq));
        let total = steps.len();
        let mut undone = 0usize;
        let mut errors = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                errors.push("Undo was cancelled".into());
                break;
            }
            let from = Path::new(&step.from);
            let to = Path::new(&step.to);
            let result = match step.kind {
                AppliedKind::Rename => undo_rename(to, from),
                AppliedKind::Copy => {
                    if std::fs::symlink_metadata(to).is_ok() {
                        trash::trash_path(to).map(|_| ())
                    } else {
                        Err(format!("copy to undo is missing: {}", to.display()))
                    }
                }
                AppliedKind::Trash => {
                    if to.as_os_str().is_empty() {
                        Err(format!("no Trash location recorded for {}", from.display()))
                    } else {
                        trash::restore_from_trash(to, from)
                    }
                }
                AppliedKind::CreateDir => {
                    if std::fs::symlink_metadata(from).is_err() {
                        Ok(())
                    } else if std::fs::read_dir(from)
                        .map(|mut entries| entries.next().is_none())
                        .unwrap_or(false)
                    {
                        std::fs::remove_dir(from)
                            .map_err(|error| format!("cannot remove {}: {error}", from.display()))
                    } else {
                        Err(format!(
                            "created folder {} is no longer empty; left in place",
                            from.display()
                        ))
                    }
                }
            };
            match result {
                Ok(()) => undone += 1,
                Err(message) => errors.push(message),
            }
            progress(UndoProgress {
                done: index + 1,
                total,
                label: format!("Undo {}", from.display()),
            });
        }
        let complete = errors.is_empty() && undone == total;
        self.finish(plan_id, if complete { "undone" } else { "undo-partial" })?;
        Ok(UndoReport {
            plan_id,
            undone_steps: undone,
            errors,
            complete,
        })
    }
}

fn undo_rename(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(from).is_err() {
        return Err(format!("step output is missing: {}", from.display()));
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(format!(
            "cannot restore {}: path already exists",
            to.display()
        ));
    }
    if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        return Err(format!("original folder is missing: {}", parent.display()));
    }
    std::fs::rename(from, to).map_err(|error| {
        format!(
            "cannot move {} back to {}: {error}",
            from.display(),
            to.display()
        )
    })
}
