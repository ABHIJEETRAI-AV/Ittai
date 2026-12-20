//! Built-in tool registry and `ittai tool` dispatch.
//!
//! Each tool pack is a library crate with a `ToolSpec` list and a `run_tool`
//! entry point. Heavy pack dependencies sit behind cargo features.

use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use ittai_core::contract::RunRequest;
use ittai_core::tool::ToolSpec;

/// Specs of every tool compiled into this build.
pub fn enabled_specs() -> Vec<ToolSpec> {
    let mut specs: Vec<ToolSpec> = Vec::new();
    #[cfg(feature = "tools-core")]
    specs.extend(ittai_tools_core::specs());
    #[cfg(feature = "tools-essentials")]
    specs.extend(ittai_tools_essentials::specs());
    #[cfg(feature = "tools-files")]
    specs.extend(ittai_tools_files::specs());
    #[cfg(feature = "tools-quick")]
    specs.extend(ittai_tools_quick::specs());
    #[cfg(feature = "tools-monitor")]
    specs.push(ittai_monitor::spec());
    specs.sort_by(|a, b| a.id.cmp(&b.id));
    specs
}

/// True when the tool id is compiled into this build.
pub fn is_enabled(id: &str) -> bool {
    enabled_specs().iter().any(|spec| spec.id == id)
}

/// Parse `ittai tool <id> [flags] [files]` and run the tool. `--json` runs
/// headless without initializing GTK. Without `--json` the tool runs in this
/// process as its own window process.
pub fn run_from_args(args: &[String]) -> ExitCode {
    let Some(id) = args.first() else {
        eprintln!("ittai tool: missing tool id");
        return ExitCode::from(2);
    };
    if id.starts_with('-') {
        eprintln!("ittai tool: tool id expected before options");
        return ExitCode::from(2);
    }
    let request = parse_tool_args(id, &args[1..]);
    run_request(&request)
}

fn parse_tool_args(id: &str, args: &[String]) -> RunRequest {
    let mut json = false;
    let mut dump_widgets = false;
    let mut extra = Vec::new();
    let mut files = Vec::new();
    let mut options_done = false;
    for arg in args {
        if arg == "--" && !options_done {
            options_done = true;
        } else if arg == "--json" && !options_done {
            json = true;
        } else if arg == "--dump-widgets" && !options_done {
            dump_widgets = true;
        } else if arg.starts_with('-') && arg != "-" && !options_done {
            extra.push(arg.clone());
        } else {
            files.push(PathBuf::from(arg));
        }
    }
    RunRequest {
        id: id.to_string(),
        json,
        dump_widgets,
        extra,
        files,
    }
}

/// Run a tool request against the matching enabled pack.
pub fn run_request(request: &RunRequest) -> ExitCode {
    let id = request.id.as_str();
    #[cfg(feature = "tools-core")]
    if id == "about" {
        return ittai_tools_core::run_tool(request);
    }
    #[cfg(feature = "tools-essentials")]
    if matches!(
        id,
        "calculator"
            | "quick-notes"
            | "text-toolbox"
            | "unit-converter"
            | "world-clock"
            | "pomodoro"
    ) {
        return ittai_tools_essentials::run_tool(request);
    }
    #[cfg(feature = "tools-files")]
    if matches!(
        id,
        "bulk-renamer"
            | "smart-organizer"
            | "duplicate-finder"
            | "folder-size"
            | "large-file-finder"
            | "old-file-finder"
    ) {
        return ittai_tools_files::run_tool(request);
    }
    #[cfg(feature = "tools-quick")]
    if matches!(id, "color-picker" | "emoji-picker" | "qr-studio") {
        return ittai_tools_quick::run_tool(request);
    }
    #[cfg(feature = "tools-monitor")]
    if id == "system-monitor" {
        return ittai_monitor::run_tool(request);
    }
    eprintln!("ittai: tool `{id}` is not in this build");
    eprintln!("ittai: run `ittai list` to see the compiled tools");
    ExitCode::from(2)
}

/// Path to the current `ittai` executable, used to start tool processes.
pub fn current_binary() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ittai"))
}

/// Start `ittai tool <id> [extra] [files]` as a detached child process. This
/// never starts the dashboard or the daemon.
pub fn spawn_tool(id: &str, extra: &[String], files: &[String]) -> Result<u32, String> {
    let mut command = Command::new(current_binary());
    command
        .arg("tool")
        .arg(id)
        .args(extra)
        .args(files)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start tool `{id}`: {error}"))?;
    let pid = child.id();
    // Reap the child so it does not stay a zombie while the parent lives.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// Record a tool use in SQLite on a background thread. Never blocks the UI.
pub fn record_usage(tool_id: &str) {
    let tool_id = tool_id.to_string();
    std::thread::spawn(move || {
        let Ok(paths) = ittai_storage::Paths::from_env() else {
            return;
        };
        let path = paths.database_file();
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        let Ok(mut db) = ittai_storage::Database::open(&path) else {
            return;
        };
        if db.migrate().is_err() {
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = db.record_tool_launch(&tool_id, now);
    });
}
