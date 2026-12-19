//! Recorded headless runs of each file tool on a temp tree, including Undo.
//! Runs the real pack binary in `--json` mode and checks disk state.

use std::path::{Path, PathBuf};
use std::process::Command;

fn base(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("files-recorded")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_json(tool: &str, flags: &[String], xdg_data_home: Option<&Path>) -> serde_json::Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ittai-tools-files"));
    command.args(["run", tool, "--json"]).args(flags);
    if let Some(xdg) = xdg_data_home {
        command.env("XDG_DATA_HOME", xdg);
    }
    let output = command.output().expect("run pack binary");
    assert!(
        output.status.success(),
        "tool failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("json output")
}

fn tree(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().display().to_string();
            out.push(name);
            if path.is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn renamer_recorded_apply_and_undo() {
    let dir = base("renamer");
    std::fs::write(dir.join("IMG One.JPG"), "one").unwrap();
    std::fs::write(dir.join("IMG Two.JPG"), "two").unwrap();
    let before = tree(&dir);
    let journal = dir.with_file_name(format!(
        "{}-journal.db",
        dir.file_name().unwrap().to_string_lossy()
    ));
    let flags = vec![
        format!("--folder={}", dir.display()),
        "--find=IMG".into(),
        "--replace=photo".into(),
        "--prefix=trip-".into(),
        "--number".into(),
        "--start=1".into(),
        "--padding=2".into(),
        "--case=lower".into(),
        "--apply".into(),
        format!("--journal={}", journal.display()),
    ];
    let value = run_json("bulk-renamer", &flags, None);
    assert_eq!(value["tool"], "bulk-renamer");
    assert_eq!(value["operations"].as_array().unwrap().len(), 2);
    assert!(dir.join("01_trip-photo one.JPG").exists());
    assert!(dir.join("02_trip-photo two.JPG").exists());
    let plan_id = value["apply"]["plan_id"].as_i64().unwrap();
    let after = tree(&dir);
    assert!(after.contains(&"01_trip-photo one.JPG".to_string()));

    let undo_flags = vec![
        format!("--undo={plan_id}"),
        format!("--journal={}", journal.display()),
    ];
    let undone = run_json("bulk-renamer", &undo_flags, None);
    assert_eq!(undone["undo"]["complete"], true);
    assert_eq!(tree(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn organizer_recorded_apply_and_undo() {
    let dir = base("organizer");
    std::fs::create_dir_all(dir.join("Images")).unwrap();
    std::fs::write(dir.join("holiday.jpg"), "img").unwrap();
    std::fs::write(dir.join("report.pdf"), "pdf").unwrap();
    std::fs::write(dir.join("notes.txt"), "txt").unwrap();
    let before = tree(&dir);
    let journal = dir.with_file_name(format!(
        "{}-journal.db",
        dir.file_name().unwrap().to_string_lossy()
    ));
    let flags = vec![
        format!("--folder={}", dir.display()),
        "--apply".into(),
        format!("--journal={}", journal.display()),
    ];
    let value = run_json("smart-organizer", &flags, None);
    assert_eq!(value["tool"], "smart-organizer");
    assert!(dir.join("Images/holiday.jpg").exists());
    assert!(dir.join("Documents/report.pdf").exists());
    assert!(dir.join("Documents/notes.txt").exists());
    let plan_id = value["apply"]["plan_id"].as_i64().unwrap();

    let undo_flags = vec![
        format!("--undo={plan_id}"),
        format!("--journal={}", journal.display()),
    ];
    let undone = run_json("smart-organizer", &undo_flags, None);
    assert_eq!(undone["undo"]["complete"], true);
    assert_eq!(tree(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn duplicates_recorded_apply_to_trash_and_undo() {
    let dir = base("duplicates");
    let xdg = base("duplicates-xdg");
    std::fs::write(dir.join("a.txt"), "same duplicate body").unwrap();
    std::fs::write(dir.join("b.txt"), "same duplicate body").unwrap();
    std::fs::write(dir.join("c.txt"), "different body").unwrap();
    let before = tree(&dir);
    let journal = dir.with_file_name(format!(
        "{}-journal.db",
        dir.file_name().unwrap().to_string_lossy()
    ));
    let flags = vec![
        format!("--folder={}", dir.display()),
        "--min-size=1".into(),
        "--threads=2".into(),
        "--keep=newest".into(),
        "--apply".into(),
        format!("--journal={}", journal.display()),
    ];
    let value = run_json("duplicate-finder", &flags, Some(&xdg));
    assert_eq!(value["tool"], "duplicate-finder");
    assert_eq!(value["group_count"], 1);
    assert_eq!(value["operations"].as_array().unwrap().len(), 1);
    let plan_id = value["apply"]["plan_id"].as_i64().unwrap();
    assert!(value["apply"]["complete"].as_bool().unwrap());
    assert_eq!(tree(&dir).len(), 2, "one copy moved to Trash");

    let undo_flags = vec![
        format!("--undo={plan_id}"),
        format!("--journal={}", journal.display()),
    ];
    let undone = run_json("duplicate-finder", &undo_flags, Some(&xdg));
    assert_eq!(undone["undo"]["complete"], true);
    assert_eq!(tree(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&xdg);
}

#[test]
fn folder_size_recorded_scan() {
    let dir = base("folder-size");
    std::fs::create_dir_all(dir.join("big/nested")).unwrap();
    std::fs::write(dir.join("big/nested/blob.bin"), vec![0u8; 4096]).unwrap();
    std::fs::write(dir.join("small.txt"), vec![0u8; 10]).unwrap();
    let flags = vec![format!("--folder={}", dir.display()), "--threads=2".into()];
    let value = run_json("folder-size", &flags, None);
    assert_eq!(value["tool"], "folder-size");
    assert_eq!(value["total_size"], 4106);
    assert_eq!(value["file_count"], 2);
    assert!(
        value["largest_files"][0]["path"]
            .as_str()
            .unwrap()
            .ends_with("blob.bin")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
