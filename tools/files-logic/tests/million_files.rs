//! Folder Size Analyzer must stay responsive on a directory with a million
//! files. This test generates a real million-file tree in target/tmp and
//! scans it with progress updates.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use ittai_files_logic::folder_size::{FolderSizeOptions, scan};

const FILES: usize = 1_000_000;

#[test]
fn scans_a_million_files_with_progress() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp/files-million/million")
        .canonicalize()
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/files-million/million")
        });
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let create_start = Instant::now();
    for index in 0..FILES {
        let path = dir.join(format!("f{index:07}.txt"));
        std::fs::write(&path, b"x").unwrap();
    }
    let create_seconds = create_start.elapsed().as_secs_f64();
    eprintln!(
        "created {FILES} files in {create_seconds:.1}s at {}",
        dir.display()
    );

    let options = FolderSizeOptions {
        threads: 4,
        same_filesystem: false,
        include_hidden: true,
    };
    let cancel = AtomicBool::new(false);
    let progress_calls = std::cell::Cell::new(0u64);
    let started = Instant::now();
    let mut progress = |update: ittai_files_logic::folder_size::ScanProgress| {
        progress_calls.set(progress_calls.get() + 1);
        let _ = update;
    };
    let summary = scan(&dir, &options, Some(&cancel), &mut progress).unwrap();
    let elapsed = started.elapsed();
    eprintln!(
        "scanned {} files, {} folders, {} bytes in {:.2}s with {} progress updates",
        summary.file_count,
        summary.dir_count,
        summary.total_size,
        elapsed.as_secs_f64(),
        progress_calls.get()
    );
    assert!(!summary.cancelled);
    assert_eq!(summary.file_count as usize, FILES);
    assert_eq!(summary.total_size, FILES as u64);
    assert_eq!(summary.dir_count, 1);
    assert!(progress_calls.get() > 0, "progress must be reported");
    assert!(
        elapsed.as_secs() < 240,
        "scan of a million files took too long: {:.1}s",
        elapsed.as_secs_f64()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
