//! `ittai index ...` commands and the short-lived `ittai indexer` process.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ittai_index::{
    BuildOutcome, FileIndex, IndexConfig, IndexStatus, build_index, config_from_settings,
    delta_scan, index_db_path, index_size_bytes, is_paused, read_status, set_paused, wipe_index,
};
use ittai_storage::{Paths, SearchSettings, SettingsStore};

fn load_settings(paths: &Paths) -> SearchSettings {
    SettingsStore::new(paths.settings_file())
        .load()
        .map(|settings| settings.search)
        .unwrap_or_default()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn config_for(paths: &Paths, settings: &SearchSettings) -> IndexConfig {
    config_from_settings(&paths.index_dir(), settings, home_dir().as_deref())
}

fn load_status(paths: &Paths) -> IndexStatus {
    let index_dir = paths.index_dir();
    let mut status = read_status(&index_dir).unwrap_or_default();
    if let Some(index) = ittai_index::open_index(&index_dir) {
        let stored = index.status();
        if status.phase != "building" && status.phase != "paused" {
            status.phase = stored.phase;
        }
        if status.updated_unix == 0 {
            status.updated_unix = stored.updated_unix;
        }
        if status.files == 0 {
            status.files = stored.files;
            status.dirs = stored.dirs;
            status.bytes = stored.bytes;
        }
    }
    if status.phase.is_empty() {
        status.phase = if index_db_path(&index_dir).is_file() {
            "ready".into()
        } else {
            "idle".into()
        };
    }
    status
}

fn print_status(status: &IndexStatus, index_dir: &Path, paused: bool, json: bool) {
    let size = index_size_bytes(index_dir);
    if json {
        let value = serde_json::json!({
            "phase": status.phase,
            "files": status.files,
            "dirs": status.dirs,
            "bytes": status.bytes,
            "roots_done": status.roots_done,
            "roots_total": status.roots_total,
            "updated_unix": status.updated_unix,
            "elapsed_ms": status.elapsed_ms,
            "index_size_bytes": size,
            "paused": paused,
            "content_indexed": status.content_indexed,
            "last_error": status.last_error,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
        return;
    }
    println!("phase: {}", status.phase);
    println!("files: {}", status.files);
    println!("dirs: {}", status.dirs);
    println!("bytes: {}", status.bytes);
    println!("index size: {} bytes", size);
    println!("roots: {}/{}", status.roots_done, status.roots_total);
    println!("updated unix: {}", status.updated_unix);
    println!("elapsed ms: {}", status.elapsed_ms);
    println!("paused: {paused}");
    println!("content indexed: {}", status.content_indexed);
    if !status.last_error.is_empty() {
        println!("last error: {}", status.last_error);
    }
}

fn run_status(paths: &Paths, args: &[String]) -> ExitCode {
    let json = args.iter().any(|arg| arg == "--json");
    if let Some(bad) = args.iter().find(|arg| arg.as_str() != "--json") {
        eprintln!("ittai index status: unknown argument `{bad}`");
        return ExitCode::from(2);
    }
    let status = load_status(paths);
    print_status(
        &status,
        &paths.index_dir(),
        is_paused(&paths.index_dir()),
        json,
    );
    ExitCode::SUCCESS
}

fn run_build(paths: &Paths, resume: bool, json: bool, delta: bool) -> ExitCode {
    let settings = load_settings(paths);
    let index_dir = paths.index_dir();
    let config = config_for(paths, &settings);
    let result = if delta {
        delta_scan(&index_dir, &config).map(BuildOutcome::Completed)
    } else {
        build_index(&index_dir, &config, resume)
    };
    match result {
        Ok(BuildOutcome::Completed(status)) => {
            print_status(&status, &index_dir, is_paused(&index_dir), json);
            ExitCode::SUCCESS
        }
        Ok(BuildOutcome::Paused(status)) => {
            print_status(&status, &index_dir, true, json);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ittai index: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_pause(paths: &Paths, pause: bool) -> ExitCode {
    match set_paused(&paths.index_dir(), pause) {
        Ok(()) => {
            println!("Indexing {}.", if pause { "paused" } else { "resumed" });
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ittai index: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `ittai index ...`. Also handles `search` for indexed files.
pub fn run_index(args: &[String]) -> ExitCode {
    let paths = match Paths::from_env() {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("ittai index: {error}");
            return ExitCode::FAILURE;
        }
    };
    match args.first().map(String::as_str) {
        None | Some("status") => run_status(&paths, &args[1..]),
        Some("rebuild") => {
            let mut resume = false;
            let mut json = false;
            for arg in &args[1..] {
                match arg.as_str() {
                    "--resume" => resume = true,
                    "--json" => json = true,
                    other => {
                        eprintln!("ittai index rebuild: unknown argument `{other}`");
                        return ExitCode::from(2);
                    }
                }
            }
            run_build(&paths, resume, json, false)
        }
        Some("delta") => {
            let json = args[1..].iter().any(|arg| arg == "--json");
            if let Some(bad) = args[1..].iter().find(|arg| arg.as_str() != "--json") {
                eprintln!("ittai index delta: unknown argument `{bad}`");
                return ExitCode::from(2);
            }
            run_build(&paths, false, json, true)
        }
        Some("pause") => run_pause(&paths, true),
        Some("resume") => run_pause(&paths, false),
        Some("wipe") => match wipe_index(&paths.index_dir()) {
            Ok(()) => {
                println!("Index removed.");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ittai index: {error}");
                ExitCode::FAILURE
            }
        },
        Some("search") => run_index_search(&paths, &args[1..]),
        Some(other) => {
            eprintln!("ittai index: unknown subcommand `{other}`");
            eprintln!("usage: ittai index [status|rebuild|delta|pause|resume|wipe|search]");
            ExitCode::from(2)
        }
    }
}

fn run_index_search(paths: &Paths, args: &[String]) -> ExitCode {
    let mut json = false;
    let mut limit = 10usize;
    let mut parts = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--json" {
            json = true;
            index += 1;
        } else if arg == "--limit" {
            let Some(value) = args.get(index + 1).and_then(|value| value.parse().ok()) else {
                eprintln!("ittai index search: --limit needs a number");
                return ExitCode::from(2);
            };
            limit = value;
            index += 2;
        } else {
            parts.push(arg.as_str());
            index += 1;
        }
    }
    if parts.is_empty() {
        eprintln!("ittai index search: missing query");
        return ExitCode::from(2);
    }
    let settings = load_settings(paths);
    let provider = ittai_index::providers::FilesProvider::new(paths.index_dir())
        .with_content_search(!settings.content_folders.is_empty());
    let hits = match provider.search(&parts.join(" "), limit) {
        Ok(hits) => hits,
        Err(error) => {
            eprintln!("ittai index search: {error}");
            return ExitCode::FAILURE;
        }
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&hits).unwrap_or_default()
        );
    } else {
        for hit in hits {
            println!(
                "{}\t{}\t{}",
                hit.record.path.display(),
                hit.record.name,
                hit.score
            );
        }
    }
    ExitCode::SUCCESS
}

fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).is_dir()
}

/// Handle a stale lock left by a killed indexer.
fn acquire_lock(index_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(index_dir).map_err(|error| error.to_string())?;
    let lock = index_dir.join("indexer.lock");
    for _ in 0..2 {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
        {
            Ok(mut file) => {
                let _ = write!(file, "{}", std::process::id());
                return Ok(lock);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let pid = fs::read_to_string(&lock)
                    .ok()
                    .and_then(|text| text.trim().parse::<u32>().ok());
                if pid.is_some_and(pid_alive) {
                    return Err("another indexer is already running".into());
                }
                let _ = fs::remove_file(&lock);
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("cannot acquire the indexer lock".into())
}

fn battery_present() -> bool {
    fs::read_dir("/sys/class/power_supply")
        .map(|entries| {
            entries.flatten().any(|entry| {
                fs::read_to_string(entry.path().join("type"))
                    .map(|text| text.trim() == "Battery")
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

pub(crate) fn on_battery() -> bool {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    let mut has_battery = false;
    for entry in entries.flatten() {
        let type_text = fs::read_to_string(entry.path().join("type")).unwrap_or_default();
        if type_text.trim() == "Battery" {
            has_battery = true;
        }
        if type_text.trim() == "Mains" {
            let online = fs::read_to_string(entry.path().join("online")).unwrap_or_default();
            if online.trim() == "1" {
                return false;
            }
        }
    }
    has_battery && battery_present()
}

pub(crate) fn cpu_pressure_avg10() -> f64 {
    let Ok(text) = fs::read_to_string("/proc/pressure/cpu") else {
        return 0.0;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("some ") {
            for part in rest.split_whitespace() {
                if let Some(value) = part.strip_prefix("avg10=") {
                    return value.parse().unwrap_or(0.0);
                }
            }
        }
    }
    0.0
}

/// Long-lived only for one build or delta. Started by `ittai daemon` with
/// `nice -n 19 ionice -c 3`, or run directly by the user.
pub fn run_indexer(args: &[String]) -> ExitCode {
    let mut mode = "auto".to_string();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--mode" => {
                let Some(value) = args.get(index + 1) else {
                    eprintln!("ittai indexer: --mode needs build, delta or auto");
                    return ExitCode::from(2);
                };
                mode = value.clone();
                index += 2;
            }
            other => {
                eprintln!("ittai indexer: unknown argument `{other}`");
                return ExitCode::from(2);
            }
        }
    }
    let paths = match Paths::from_env() {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("ittai indexer: {error}");
            return ExitCode::FAILURE;
        }
    };
    let settings = load_settings(&paths);
    if settings.paused || is_paused(&paths.index_dir()) {
        return ExitCode::SUCCESS;
    }
    if settings.pause_on_battery && on_battery() {
        return ExitCode::SUCCESS;
    }
    let index_dir = paths.index_dir();
    let config = config_for(&paths, &settings);
    let lock = match acquire_lock(&index_dir) {
        Ok(lock) => lock,
        Err(error) => {
            if !error.contains("already running") {
                eprintln!("ittai indexer: {error}");
                return ExitCode::FAILURE;
            }
            return ExitCode::SUCCESS;
        }
    };
    // Wait while CPU pressure is above the configured limit.
    let deadline = SystemTime::now() + Duration::from_secs(30);
    while cpu_pressure_avg10() > f64::from(settings.max_cpu_percent.min(100)) {
        if settings.paused || is_paused(&index_dir) {
            break;
        }
        if SystemTime::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let delta = match mode.as_str() {
        "build" => false,
        "delta" => true,
        "auto" => index_db_path(&index_dir).is_file(),
        other => {
            let _ = fs::remove_file(&lock);
            eprintln!("ittai indexer: unknown mode `{other}`");
            return ExitCode::from(2);
        }
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let result = if delta {
        delta_scan(&index_dir, &config).map(BuildOutcome::Completed)
    } else {
        build_index(&index_dir, &config, true)
    };
    let code = match result {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            let mut status = load_status(&paths);
            status.phase = "error".into();
            status.last_error = error.clone();
            status.updated_unix = now;
            ittai_index::write_status(&config.status_file, &status);
            eprintln!("ittai indexer: {error}");
            ExitCode::FAILURE
        }
    };
    let _ = fs::remove_file(&lock);
    code
}

/// True when the index file exists, for launcher not-ready state.
pub fn index_exists(paths: &Paths) -> bool {
    index_db_path(&paths.index_dir()).is_file()
}

/// Read only the stored index metadata for a quick status line.
pub fn quick_status(paths: &Paths) -> Option<IndexStatus> {
    let db = index_db_path(&paths.index_dir());
    if !db.is_file() {
        return None;
    }
    FileIndex::open(&db).ok().map(|index| index.status())
}
