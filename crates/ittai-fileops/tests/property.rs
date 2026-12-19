//! Property tests: random plans applied then undone must restore the tree
//! exactly. Trash plans run in a child process with a temporary XDG_DATA_HOME
//! so the real user Trash is never touched.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use ittai_fileops::{ApplyOptions, Journal, Operation, Plan, apply_plan};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Dir,
    File(Vec<u8>),
    Link(PathBuf),
}

fn snapshot(root: &Path) -> BTreeMap<String, Entry> {
    fn walk(root: &Path, current: &Path, out: &mut BTreeMap<String, Entry>) {
        let Ok(entries) = std::fs::read_dir(current) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let key = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                let target = std::fs::read_link(&path).unwrap_or_default();
                out.insert(key, Entry::Link(target));
            } else if meta.is_dir() {
                out.insert(key, Entry::Dir);
                walk(root, &path, out);
            } else {
                let bytes = std::fs::read(&path).unwrap_or_default();
                out.insert(key, Entry::File(bytes));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() as usize) % limit.max(1)
    }
}

fn unique_dir(tag: &str, seed: u64) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fileops-property");
    let dir = base.join(format!("{tag}-{seed}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn build_tree(root: &Path, rng: &mut Rng) {
    for dir in ["alpha", "beta", "beta/nested"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let folders = ["", "alpha", "beta", "beta/nested"];
    for file_index in 0..10 {
        let folder = folders[rng.below(folders.len())];
        let name = format!("file-{file_index}-{}.dat", rng.below(100));
        let path = if folder.is_empty() {
            root.join(name)
        } else {
            root.join(folder).join(name)
        };
        if !path.exists() {
            let len = 1 + rng.below(64);
            let content: Vec<u8> = (0..len).map(|_| (rng.next() % 251) as u8).collect();
            std::fs::write(path, content).unwrap();
        }
    }
}

fn current_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".ittai-"))
            {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    walk(root, &mut files);
    files.sort();
    files
}

fn generate_plan(root: &Path, rng: &mut Rng, allow_trash: bool) -> Plan {
    let files = current_files(root);
    let mut used_sources: BTreeSet<PathBuf> = BTreeSet::new();
    let mut used_destinations: BTreeSet<PathBuf> = BTreeSet::new();
    let mut operations = Vec::new();
    let count = 1 + rng.below(6);
    let mut counter = 0u64;

    for _ in 0..count {
        if files.is_empty() {
            break;
        }
        let choice = rng.below(10);
        // Some plans use a swap or cycle among existing files.
        if choice == 0 && files.len() >= 2 {
            let mut picks: Vec<PathBuf> = files
                .iter()
                .filter(|path| !used_sources.contains(*path))
                .cloned()
                .collect();
            if picks.len() >= 2 {
                let length = 2 + rng.below(picks.len().min(4) - 1);
                picks.truncate(length);
                if picks.iter().all(|path| {
                    path.parent()
                        .is_some_and(|parent| std::fs::metadata(parent).is_ok())
                }) && picks.iter().all(|path| !used_destinations.contains(path))
                {
                    for index in 0..picks.len() {
                        let from = picks[index].clone();
                        let to = picks[(index + 1) % picks.len()].clone();
                        operations.push(Operation::Rename {
                            from: from.clone(),
                            to: to.clone(),
                        });
                        used_sources.insert(from);
                        used_destinations.insert(to);
                    }
                    continue;
                }
            }
        }
        let candidates: Vec<&PathBuf> = files
            .iter()
            .filter(|path| !used_sources.contains(*path) && !used_destinations.contains(*path))
            .collect();
        if candidates.is_empty() {
            continue;
        }
        let from = candidates[rng.below(candidates.len())].clone();
        if allow_trash && rng.below(4) == 0 {
            operations.push(Operation::Trash { path: from.clone() });
            used_sources.insert(from);
            continue;
        }
        let parent = from
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let target_dir = if rng.below(2) == 0 {
            parent.clone()
        } else {
            let mut dirs = vec![root.to_path_buf()];
            for name in ["alpha", "beta", "beta/nested"] {
                let dir = root.join(name);
                if std::fs::metadata(&dir).is_ok() {
                    dirs.push(dir);
                }
            }
            dirs[rng.below(dirs.len())].clone()
        };
        let mut to = loop {
            counter += 1;
            let ext = if rng.below(3) == 0 { "txt" } else { "dat" };
            let candidate = target_dir.join(format!(
                "renamed-{}-{}-{}.{ext}",
                rng.below(1000),
                counter,
                rng.below(100)
            ));
            if !candidate.exists() && !used_destinations.contains(&candidate) {
                break candidate;
            }
        };
        if target_dir != parent && rng.below(3) == 0 {
            // Case-only rename in place.
            let name = from.file_name().unwrap().to_string_lossy().to_uppercase();
            to = parent.join(format!("{name}-{counter}"));
            if to.exists() || used_destinations.contains(&to) {
                to = target_dir.join(format!("renamed-{counter}.dat"));
            }
        }
        operations.push(Operation::Move {
            from: from.clone(),
            to: to.clone(),
        });
        used_sources.insert(from);
        used_destinations.insert(to);
    }
    Plan { operations }
}

fn run_property(iterations: usize, allow_trash: bool, label: &str) {
    let mut restored = 0usize;
    for seed in 1..=iterations as u64 {
        let rng = &mut Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xABCD_EF12_3456_7890);
        let dir = unique_dir(label, seed);
        let root = dir.join("tree");
        std::fs::create_dir_all(&root).unwrap();
        build_tree(&root, rng);
        let original = snapshot(&root);
        let plan = generate_plan(&root, rng, allow_trash);
        if plan.is_empty() {
            let _ = std::fs::remove_dir_all(&dir);
            continue;
        }
        let issues = plan.validate();
        assert!(
            !issues.iter().any(|issue| issue.blocking),
            "seed {seed}: generated plan failed validation: {issues:?} plan {plan:?}"
        );
        let journal_path = dir.join("journal.db");
        let cancel = AtomicBool::new(false);
        let mut progress_calls = 0usize;
        let mut options = ApplyOptions {
            journal_path: &journal_path,
            title: label,
            confirmed: true,
            cancel: &cancel,
            progress: &mut |_| progress_calls += 1,
        };
        let report = apply_plan(&plan, &mut options)
            .unwrap_or_else(|error| panic!("seed {seed}: apply refused: {error}"));
        assert!(
            report.complete,
            "seed {seed}: apply incomplete: {:?} {}",
            report.error, report.partial_state
        );
        assert_eq!(report.applied.len(), report.total_steps);
        assert!(progress_calls > 0);
        // Applying must have changed the tree (all plans move or trash files).
        let after = snapshot(&root);
        assert_ne!(
            original, after,
            "seed {seed}: apply did not change the tree"
        );
        let journal = Journal::open(&journal_path).unwrap();
        let undo = journal
            .undo(report.plan_id, &mut |_| {}, None)
            .unwrap_or_else(|error| panic!("seed {seed}: undo failed: {error}"));
        assert!(
            undo.complete,
            "seed {seed}: undo incomplete: {:?}",
            undo.errors
        );
        assert_eq!(
            journal.plan(report.plan_id).unwrap().unwrap().status,
            "undone"
        );
        let restored_tree = snapshot(&root);
        assert_eq!(
            original, restored_tree,
            "seed {seed}: undo did not restore the tree exactly"
        );
        let latest = journal.latest_undoable().unwrap();
        assert!(latest.is_none_or(|plan| plan.id != report.plan_id));
        restored += 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    println!("{label}: restored {restored} random trees exactly");
}

#[test]
fn random_rename_and_move_plans_restore_tree() {
    run_property(150, false, "rename-move");
}

/// Child entry point for Trash property runs. The parent sets XDG_DATA_HOME
/// to a temporary directory so the real user Trash is not used.
#[test]
#[ignore]
fn property_child_trash_restores_tree() {
    if std::env::var_os("ITTAI_FILEOPS_CHILD").is_none() {
        return;
    }
    run_property(30, true, "trash");
}

#[test]
fn random_trash_plans_restore_tree_in_child_with_temp_home() {
    let child_dir = unique_dir("child", 0);
    let exe = std::env::current_exe().unwrap();
    let output = Command::new(exe)
        .args([
            "--exact",
            "property_child_trash_restores_tree",
            "--ignored",
            "--nocapture",
        ])
        .env("XDG_DATA_HOME", &child_dir)
        .env("ITTAI_FILEOPS_CHILD", "1")
        .output()
        .expect("run property child");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "child failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("trash: restored"),
        "child did not report restore: {stdout}"
    );
    println!("{stdout}");
    let _ = std::fs::remove_dir_all(&child_dir);
}
