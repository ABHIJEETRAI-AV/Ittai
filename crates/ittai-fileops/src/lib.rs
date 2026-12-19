//! Safe file operations for destructive tools.
//!
//! Build a [`Plan`] without touching the disk, validate it with
//! [`validate_plan`], show a preview, apply it with [`apply_plan`] only after
//! explicit confirmation, and undo the whole plan through the SQLite journal
//! in [`Journal`]. Removal always goes to the Trash through gio.

pub mod apply;
pub mod journal;
pub mod plan;
pub mod trash;

pub use apply::{ApplyOptions, ApplyProgress, ApplyReport, UndoProgress, apply_plan};
pub use journal::{AppliedKind, AppliedStep, Journal, PlanRecord, UndoReport};
pub use plan::{
    Issue, IssueKind, MAX_NAME_BYTES, Operation, Plan, ScheduledStep, schedule_plan, validate_plan,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    fn temp_dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("ittai-fileops-unit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn apply(dir: &Path, plan: &Plan) -> (Journal, PlanRecord) {
        let journal_path = dir.join("journal.db");
        let cancel = AtomicBool::new(false);
        let mut progress_calls = 0usize;
        let mut options = ApplyOptions {
            journal_path: &journal_path,
            title: "test plan",
            confirmed: true,
            cancel: &cancel,
            progress: &mut |progress| {
                progress_calls += 1;
                assert!(progress.done <= progress.total);
            },
        };
        let report = apply_plan(plan, &mut options).unwrap();
        assert!(report.complete, "apply failed: {:?}", report.error);
        assert!(progress_calls > 0);
        let journal = Journal::open(&journal_path).unwrap();
        let record = journal.plan(report.plan_id).unwrap().unwrap();
        (journal, record)
    }

    #[test]
    fn rename_move_swap_and_chain_apply_and_undo() {
        let dir = temp_dir("rename");
        let root = dir.join("tree");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.txt"), "a").unwrap();
        std::fs::write(root.join("b.txt"), "b").unwrap();
        std::fs::write(root.join("c.txt"), "c").unwrap();
        std::fs::write(root.join("d1.txt"), "d1").unwrap();
        std::fs::write(root.join("sub").join("d.txt"), "d").unwrap();
        let plan = Plan {
            operations: vec![
                Operation::Rename {
                    from: root.join("a.txt"),
                    to: root.join("b.txt"),
                },
                Operation::Rename {
                    from: root.join("b.txt"),
                    to: root.join("a.txt"),
                },
                Operation::Move {
                    from: root.join("c.txt"),
                    to: root.join("sub").join("c2.txt"),
                },
                Operation::Rename {
                    from: root.join("d1.txt"),
                    to: root.join("D1.TXT"),
                },
            ],
        };
        let issues = plan.validate();
        assert!(!issues.iter().any(|issue| issue.blocking), "{issues:?}");
        let (journal, record) = apply(&dir, &plan);
        assert_eq!(record.status, "applied");
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "b");
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "a");
        assert_eq!(
            std::fs::read_to_string(root.join("sub").join("c2.txt")).unwrap(),
            "c"
        );
        assert_eq!(std::fs::read_to_string(root.join("D1.TXT")).unwrap(), "d1");
        assert_eq!(
            std::fs::read_to_string(root.join("sub").join("d.txt")).unwrap(),
            "d"
        );
        let cancel = AtomicBool::new(false);
        let report = journal.undo(record.id, &mut |_| {}, Some(&cancel)).unwrap();
        assert!(report.complete, "{:?}", report.errors);
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(root.join("b.txt")).unwrap(), "b");
        assert_eq!(std::fs::read_to_string(root.join("c.txt")).unwrap(), "c");
        assert_eq!(std::fs::read_to_string(root.join("d1.txt")).unwrap(), "d1");
        assert!(std::fs::symlink_metadata(root.join("D1.TXT")).is_err());
        assert!(std::fs::symlink_metadata(root.join("sub").join("c2.txt")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cycle_rename_uses_temp_and_undo_restores() {
        let dir = temp_dir("cycle");
        let root = dir.join("tree");
        std::fs::create_dir_all(&root).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(root.join(name), name).unwrap();
        }
        let plan = Plan {
            operations: vec![
                Operation::Rename {
                    from: root.join("a"),
                    to: root.join("b"),
                },
                Operation::Rename {
                    from: root.join("b"),
                    to: root.join("c"),
                },
                Operation::Rename {
                    from: root.join("c"),
                    to: root.join("a"),
                },
            ],
        };
        let (journal, record) = apply(&dir, &plan);
        assert_eq!(std::fs::read_to_string(root.join("a")).unwrap(), "c");
        assert_eq!(std::fs::read_to_string(root.join("b")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(root.join("c")).unwrap(), "b");
        assert!(
            record
                .steps
                .iter()
                .any(|step| step.kind == AppliedKind::Rename)
        );
        let report = journal.undo(record.id, &mut |_| {}, None).unwrap();
        assert!(report.complete);
        assert_eq!(std::fs::read_to_string(root.join("a")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(root.join("b")).unwrap(), "b");
        assert_eq!(std::fs::read_to_string(root.join("c")).unwrap(), "c");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unconfirmed_plan_and_blocking_issues_are_refused() {
        let dir = temp_dir("refuse");
        let a = dir.join("a.txt");
        std::fs::write(&a, "a").unwrap();
        let plan = Plan {
            operations: vec![Operation::Rename {
                from: a.clone(),
                to: dir.join("b.txt"),
            }],
        };
        let cancel = AtomicBool::new(false);
        let journal_path = dir.join("journal.db");
        let mut options = ApplyOptions {
            journal_path: &journal_path,
            title: "unconfirmed",
            confirmed: false,
            cancel: &cancel,
            progress: &mut |_| {},
        };
        assert!(
            apply_plan(&plan, &mut options)
                .unwrap_err()
                .contains("not confirmed")
        );
        assert!(std::fs::symlink_metadata(a.as_path()).is_ok());
        let bad = Plan {
            operations: vec![Operation::Rename {
                from: dir.join("missing"),
                to: dir.join("x"),
            }],
        };
        let mut options = ApplyOptions {
            journal_path: &journal_path,
            title: "bad",
            confirmed: true,
            cancel: &cancel,
            progress: &mut |_| {},
        };
        assert!(
            apply_plan(&bad, &mut options)
                .unwrap_err()
                .contains("does not exist")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_reports_partial_state_and_undo_restores() {
        let dir = temp_dir("cancel");
        let root = dir.join("tree");
        std::fs::create_dir_all(&root).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(root.join(name), name).unwrap();
        }
        let plan = Plan {
            operations: vec![
                Operation::Rename {
                    from: root.join("a"),
                    to: root.join("a2"),
                },
                Operation::Rename {
                    from: root.join("b"),
                    to: root.join("b2"),
                },
                Operation::Rename {
                    from: root.join("c"),
                    to: root.join("c2"),
                },
            ],
        };
        let journal_path = dir.join("journal.db");
        let cancel = AtomicBool::new(false);
        let mut options = ApplyOptions {
            journal_path: &journal_path,
            title: "cancel test",
            confirmed: true,
            cancel: &cancel,
            progress: &mut |progress| {
                if progress.done >= 1 {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            },
        };
        let report = apply_plan(&plan, &mut options).unwrap();
        assert!(!report.complete);
        assert!(report.cancelled);
        assert_eq!(report.applied.len(), 1);
        assert!(report.partial_state.contains("1 of 3"));
        assert!(root.join("a2").exists());
        assert!(root.join("b").exists());
        let journal = Journal::open(&journal_path).unwrap();
        let undo = journal.undo(report.plan_id, &mut |_| {}, None).unwrap();
        assert!(undo.complete);
        assert!(root.join("a").exists());
        assert!(!root.join("a2").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
