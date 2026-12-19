//! Applying a plan: explicit confirmation, real progress, cancel, partial
//! state reporting and durable undo journal steps.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::journal::{AppliedStep, Journal};
use crate::plan::{Plan, ScheduledStep, schedule_plan, validate_plan};
use crate::trash;

/// Progress callback payload for apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyProgress {
    /// Steps finished before the current step.
    pub done: usize,
    /// Total scheduled physical steps.
    pub total: usize,
    /// Human-readable current step.
    pub label: String,
}

/// Progress callback payload for undo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoProgress {
    /// Steps reversed so far.
    pub done: usize,
    /// Total steps to reverse.
    pub total: usize,
    /// Human-readable current step.
    pub label: String,
}

/// Options for applying a plan.
pub struct ApplyOptions<'a> {
    /// Path of the SQLite undo journal.
    pub journal_path: &'a Path,
    /// Title shown in the undo UI.
    pub title: &'a str,
    /// Must be true. The UI sets this only after the user confirms the preview.
    pub confirmed: bool,
    /// Checked between steps and during chunked copies.
    pub cancel: &'a AtomicBool,
    /// Receives real progress for each step.
    pub progress: &'a mut dyn FnMut(ApplyProgress),
}

/// Outcome of an apply run. A partial run still has a journal plan id that
/// can be undone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    /// Journal plan id.
    pub plan_id: i64,
    /// Steps that completed and were recorded.
    pub applied: Vec<AppliedStep>,
    /// Planned physical steps.
    pub total_steps: usize,
    /// True when every step completed.
    pub complete: bool,
    /// True when the user cancelled.
    pub cancelled: bool,
    /// Error that stopped apply, if any.
    pub error: Option<String>,
    /// Clear summary of partial state.
    pub partial_state: String,
}

/// Apply a validated plan. Requires explicit confirmation. Stops cleanly on
/// the first error or cancel and records every completed step in the journal.
pub fn apply_plan(plan: &Plan, options: &mut ApplyOptions<'_>) -> Result<ApplyReport, String> {
    if !options.confirmed {
        return Err("the plan is not confirmed; review the preview and confirm first".into());
    }
    let issues = validate_plan(plan);
    let blocking: Vec<String> = issues
        .iter()
        .filter(|issue| issue.blocking)
        .map(|issue| issue.message.clone())
        .collect();
    if !blocking.is_empty() {
        return Err(blocking.join("; "));
    }
    if plan.is_empty() {
        return Err("the plan has no operations".into());
    }
    let steps = schedule_plan(plan);
    let total = steps.len();
    let journal = Journal::open(options.journal_path)?;
    let plan_id = journal.begin(options.title)?;
    let mut applied = Vec::new();
    let mut cancelled = false;
    let mut error: Option<String> = None;
    let mut seq = 0i64;

    for (index, step) in steps.iter().enumerate() {
        if options.cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        let label = match step {
            ScheduledStep::Rename { from, to } => {
                format!("Rename {} to {}", from.display(), to.display())
            }
            ScheduledStep::Copy { from, to } => {
                format!("Copy {} to {}", from.display(), to.display())
            }
            ScheduledStep::Trash { path } => format!("Move {} to Trash", path.display()),
            ScheduledStep::CreateDir { path } => format!("Create folder {}", path.display()),
        };
        (options.progress)(ApplyProgress {
            done: index,
            total,
            label,
        });
        let result: Result<Option<PathBuf>, String> = match step {
            ScheduledStep::Rename { from, to } => rename_step(from, to).map(|()| None),
            ScheduledStep::Copy { from, to } => copy_step(from, to, options.cancel).map(|()| None),
            ScheduledStep::Trash { path } => trash::trash_path(path).map(Some),
            ScheduledStep::CreateDir { path } => {
                create_dir_step(path).map(|created| created.then(PathBuf::new))
            }
        };
        match result {
            Ok(trashed) => {
                if let ScheduledStep::CreateDir { .. } = step
                    && trashed.is_none()
                {
                    // Folder was already there; nothing new to journal.
                } else {
                    seq += 1;
                    let record = AppliedStep::from_scheduled(seq, step, trashed.as_deref());
                    journal.record_step(plan_id, &record)?;
                    applied.push(record);
                }
                (options.progress)(ApplyProgress {
                    done: index + 1,
                    total,
                    label: String::new(),
                });
            }
            Err(message) => {
                error = Some(message);
                break;
            }
        }
    }

    let complete = error.is_none() && !cancelled && applied.len() == total;
    let status = if complete { "applied" } else { "partial" };
    journal.finish(plan_id, status)?;
    let partial_state = if complete {
        format!("All {total} steps completed.")
    } else {
        format!(
            "{} of {total} steps completed. The rest of the plan was not applied. Undo plan {plan_id} to restore the original state.",
            applied.len()
        )
    };
    Ok(ApplyReport {
        plan_id,
        applied,
        total_steps: total,
        complete,
        cancelled,
        error,
        partial_state,
    })
}

fn create_dir_step(path: &Path) -> Result<bool, String> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.is_dir() {
            return Ok(false);
        }
        return Err(format!("a file already exists at {}", path.display()));
    }
    std::fs::create_dir(path)
        .map_err(|error| format!("cannot create folder {}: {error}", path.display()))?;
    Ok(true)
}

fn rename_step(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(from).is_err() {
        return Err(format!("source is missing: {}", from.display()));
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(format!("destination already exists: {}", to.display()));
    }
    if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        return Err(format!(
            "destination folder is missing: {}",
            parent.display()
        ));
    }
    std::fs::rename(from, to).map_err(|error| {
        format!(
            "cannot move {} to {}: {error}",
            from.display(),
            to.display()
        )
    })
}

fn unique_copy_temp(parent: &Path) -> PathBuf {
    for counter in 0..100_000u64 {
        let candidate = parent.join(format!(".ittai-copy-{}-{counter}", std::process::id()));
        if std::fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    parent.join(format!(".ittai-copy-{}", std::process::id()))
}

fn copy_step(from: &Path, to: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let source_meta = std::fs::symlink_metadata(from)
        .map_err(|error| format!("source is missing: {}: {error}", from.display()))?;
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(format!("destination already exists: {}", to.display()));
    }
    let parent = to
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let temp = unique_copy_temp(parent);
    let result = copy_entry(from, &temp, &source_meta, cancel, 0).and_then(|()| {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        std::fs::rename(&temp, to)
            .map_err(|error| format!("cannot finish copy to {}: {error}", to.display()))
    });
    if result.is_err() {
        match std::fs::symlink_metadata(&temp) {
            Ok(meta) if meta.is_dir() => {
                let _ = std::fs::remove_dir_all(&temp);
            }
            Ok(_) => {
                let _ = std::fs::remove_file(&temp);
            }
            Err(_) => {}
        }
    }
    result
}

const MAX_COPY_DEPTH: usize = 64;

fn copy_entry(
    from: &Path,
    to: &Path,
    meta: &std::fs::Metadata,
    cancel: &AtomicBool,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_COPY_DEPTH {
        return Err(format!("folder nesting is too deep at {}", from.display()));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        let target = std::fs::read_link(from)
            .map_err(|error| format!("cannot read link {}: {error}", from.display()))?;
        std::os::unix::fs::symlink(&target, to)
            .map_err(|error| format!("cannot create link {}: {error}", to.display()))?;
        return Ok(());
    }
    if file_type.is_dir() {
        std::fs::create_dir(to)
            .map_err(|error| format!("cannot create folder {}: {error}", to.display()))?;
        let entries = std::fs::read_dir(from)
            .map_err(|error| format!("cannot read folder {}: {error}", from.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let child_meta = std::fs::symlink_metadata(entry.path())
                .map_err(|error| format!("cannot read {}: {error}", entry.path().display()))?;
            copy_entry(
                &entry.path(),
                &to.join(entry.file_name()),
                &child_meta,
                cancel,
                depth + 1,
            )?;
        }
        let _ = std::fs::set_permissions(to, meta.permissions());
        return Ok(());
    }
    if file_type.is_file() {
        let mut input = std::fs::File::open(from)
            .map_err(|error| format!("cannot open {}: {error}", from.display()))?;
        let mut output = std::fs::File::create(to)
            .map_err(|error| format!("cannot create {}: {error}", to.display()))?;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let read = input
                .read(&mut buffer)
                .map_err(|error| format!("cannot read {}: {error}", from.display()))?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|error| format!("cannot write {}: {error}", to.display()))?;
        }
        output
            .sync_all()
            .map_err(|error| format!("cannot sync {}: {error}", to.display()))?;
        let _ = std::fs::set_permissions(to, meta.permissions());
        return Ok(());
    }
    Err(format!("unsupported file type: {}", from.display()))
}
