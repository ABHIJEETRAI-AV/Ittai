//! Hard-kill test for Quick Notes autosave: a child process edits a note and
//! saves every autosave interval. The parent kills it with SIGKILL and checks
//! that the database lost no more than one autosave interval of edits.

#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use ittai_essentials_logic::notes::{AUTOSAVE_INTERVAL_MS, NotesStore};

const EDIT_STEP_MS: u64 = 25;

/// Child helper. Runs only when started by the parent test below.
#[test]
#[ignore]
fn notes_kill_helper() {
    let Ok(db_path) = std::env::var("ITTAI_NOTES_KILL_DB") else {
        return;
    };
    let store = NotesStore::open(&db_path).expect("open notes database");
    let id = store.create_note(1_000).expect("create note");
    let mut body = String::new();
    let mut last_save = std::time::Instant::now();
    let mut out = std::io::stdout().lock();
    for index in 1..=2000 {
        body.push('x');
        if last_save.elapsed() >= Duration::from_millis(AUTOSAVE_INTERVAL_MS) {
            store
                .save_note(id, "Kill test", &body, 1_000 + index)
                .expect("autosave");
            last_save = std::time::Instant::now();
        }
        use std::io::Write;
        writeln!(out, "TYPED {index}").expect("print progress");
        out.flush().expect("flush progress");
        std::thread::sleep(Duration::from_millis(EDIT_STEP_MS));
    }
    store
        .save_note(id, "Kill test", &body, 9_999)
        .expect("final save");
}

#[test]
fn kill_9_during_editing_loses_at_most_one_autosave_interval() {
    let dir = std::env::temp_dir().join(format!("ittai-notes-kill-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("notes.db");

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "notes_kill_helper", "--ignored", "--nocapture"])
        .env("ITTAI_NOTES_KILL_DB", &db_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn helper");
    let stdout = child.stdout.take().expect("stdout pipe");
    let last_typed = Arc::new(AtomicUsize::new(0));
    let counter = last_typed.clone();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(value) = line.strip_prefix("TYPED ")
                && let Ok(number) = value.trim().parse::<usize>()
            {
                counter.store(number, Ordering::SeqCst);
            }
        }
    });

    // Wait until the helper has typed a few characters and saved at least once.
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while last_typed.load(Ordering::SeqCst) < 25 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    // Kill in the middle of an edit window.
    std::thread::sleep(Duration::from_millis(120));
    let typed_at_kill = last_typed.load(Ordering::SeqCst);
    assert!(typed_at_kill >= 25, "helper did not make progress");

    let _ = Command::new("kill")
        .args(["-9", &child.id().to_string()])
        .status();
    let _ = child.wait();
    let _ = reader.join();

    let store = NotesStore::open(&db_path).expect("reopen database after kill -9");
    let notes = store.list_notes("").expect("list notes");
    assert_eq!(notes.len(), 1, "note row survives kill -9");
    let saved_len = notes[0].body.len();
    let typed = last_typed.load(Ordering::SeqCst).max(typed_at_kill);
    assert!(saved_len > 0, "autosave wrote data before the kill");
    assert!(saved_len <= typed, "saved text is not ahead of typed text");

    // One autosave interval of typing is EDIT_STEP_MS per character. Add a
    // small margin for pipe buffering and scheduling.
    let max_step = AUTOSAVE_INTERVAL_MS / EDIT_STEP_MS;
    let max_loss = max_step + 4;
    let lost = typed.saturating_sub(saved_len);
    assert!(
        lost <= max_loss as usize,
        "lost {lost} characters, more than one autosave interval ({max_loss} max; typed {typed}, saved {saved_len})"
    );

    let _ = std::fs::remove_dir_all(dir);
}
