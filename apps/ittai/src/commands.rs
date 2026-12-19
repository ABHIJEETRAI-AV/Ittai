//! Commands that never need GTK: toggle, search, doctor, ps, list, quit and
//! the internal spec printer used by `cargo xtask index`.

use std::collections::HashMap;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use glib::prelude::ToVariant;
use ittai_core::index::ToolIndex;
use ittai_core::provider::{ToolIndexProvider, query_within_budget};
use ittai_core::search::ToolUsage;
use ittai_ipc::{
    ACTION_BIND_SHORTCUT, ACTION_QUIT, ACTION_SHOW_LAUNCHER, ACTION_TOGGLE_LAUNCHER,
    APP_ID_DASHBOARD, APP_ID_HOST, INDEX_PATH_ENV, LauncherRequest, name_has_owner, send_action,
};
use ittai_storage::{Database, Paths};

pub const PAGES: [&str; 4] = ["home", "tools", "plugin-store", "settings"];

pub fn usage() -> String {
    "Usage:
  ittai                                           Open the dashboard
  ittai tool <id> [--json] [options] [files...]   Run one tool (own process)
  ittai daemon                                    Background daemon and global shortcut
  ittai toggle                                    Show or hide the search bar (starts the daemon)
  ittai search <query> [--json]                   Search tools without GTK or the daemon
  ittai doctor [--json]                           Report desktop capabilities
  ittai ps [--json]                               List running tool processes
  ittai dashboard [home|tools|plugin-store|settings]  Open the dashboard
  ittai list [--json]                             List tools from the index
  ittai quit                                      Quit the daemon without closing tools
  ittai --version                                 Show the version
  ittai --help                                    Show this help
"
    .to_string()
}

fn load_index() -> Result<(ToolIndex, Option<Paths>), String> {
    let paths = Paths::from_env().ok();
    if let Ok(path) = std::env::var(INDEX_PATH_ENV)
        && !path.is_empty()
    {
        return ToolIndex::load(&path)
            .map(|index| (index, paths))
            .map_err(|error| error.to_string());
    }
    ToolIndex::embedded()
        .map(|index| (index, paths))
        .map_err(|error| error.to_string())
}

fn load_usage(paths: Option<&Paths>) -> HashMap<String, ToolUsage> {
    let Some(paths) = paths else {
        return HashMap::new();
    };
    let path = paths.database_file();
    if !path.is_file() {
        return HashMap::new();
    }
    let Ok(mut db) = Database::open(&path) else {
        return HashMap::new();
    };
    if db.migrate().is_err() {
        return HashMap::new();
    }
    db.tool_usage().unwrap_or_default()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn daemon_error(error: impl std::fmt::Display) {
    eprintln!("ittai: cannot reach the daemon: {error}");
    eprintln!(
        "ittai: start it with `ittai daemon` and install the D-Bus service file (docs/ipc.md)."
    );
}

fn unexpected(args: &[String], command: &str) -> Option<ExitCode> {
    args.first().map(|arg| {
        eprintln!("ittai {command}: unexpected argument `{arg}`");
        ExitCode::from(2)
    })
}

/// Start the daemon as a detached child when it is not running. D-Bus
/// activation does the same once the service file is installed.
fn ensure_daemon_running() -> Result<(), String> {
    if name_has_owner(APP_ID_HOST).unwrap_or(false) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut child = std::process::Command::new(exe)
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start daemon: {error}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    for _ in 0..40 {
        if name_has_owner(APP_ID_HOST).unwrap_or(false) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("daemon did not appear on the session bus".into())
}

pub fn run_toggle(args: &[String], show_only: bool) -> ExitCode {
    if let Some(code) = unexpected(args, if show_only { "launcher" } else { "toggle" }) {
        return code;
    }
    if let Err(error) = ensure_daemon_running() {
        eprintln!("ittai: {error}");
        return ExitCode::FAILURE;
    }
    let request = LauncherRequest::now();
    let action = if show_only {
        ACTION_SHOW_LAUNCHER
    } else {
        ACTION_TOGGLE_LAUNCHER
    };
    match send_action(APP_ID_HOST, action, Some(&request.to_variant()), 5_000) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            daemon_error(error);
            ExitCode::FAILURE
        }
    }
}

pub fn run_dashboard_command(args: &[String]) -> Result<Option<String>, ExitCode> {
    let mut page = "home".to_string();
    for arg in args {
        if arg.starts_with('-') {
            eprintln!("ittai dashboard: unknown option `{arg}`");
            return Err(ExitCode::from(2));
        }
        let normalized = match arg.as_str() {
            "all-tools" => "tools",
            "install-plugins" | "plugins" | "store" => "plugin-store",
            other => other,
        };
        if !PAGES.contains(&normalized) {
            eprintln!(
                "ittai dashboard: unknown page `{arg}` (expected one of: {})",
                PAGES.join(", ")
            );
            return Err(ExitCode::from(2));
        }
        page = normalized.to_string();
    }
    Ok(Some(page))
}

pub fn open_or_start_dashboard(page: &str) -> ExitCode {
    if name_has_owner(APP_ID_DASHBOARD).unwrap_or(false) {
        if let Err(error) = send_action(
            APP_ID_DASHBOARD,
            ittai_ipc::ACTION_OPEN_PAGE,
            Some(&page.to_variant()),
            5_000,
        ) {
            eprintln!("ittai dashboard: {error}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    // Not running: the caller runs the dashboard in this process.
    ExitCode::SUCCESS
}

pub fn run_search(args: &[String]) -> ExitCode {
    let mut json = false;
    let mut query_parts = Vec::new();
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            query_parts.push(arg.as_str());
        }
    }
    if query_parts.is_empty() {
        eprintln!("ittai search: missing query");
        return ExitCode::from(2);
    }
    let query = query_parts.join(" ");
    let (index, paths) = match load_index() {
        Ok(value) => value,
        Err(error) => {
            eprintln!("ittai search: {error}");
            return ExitCode::FAILURE;
        }
    };
    let usage = load_usage(paths.as_ref());
    let provider = ToolIndexProvider::new(index, usage, now_unix());
    let results = query_within_budget(&provider, &query, 50);
    if json {
        match serde_json::to_string_pretty(&results) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("ittai search: cannot serialize: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        for result in &results {
            println!("{}\t{}\t{}", result.id, result.title, result.subtitle);
        }
    }
    ExitCode::SUCCESS
}

pub fn run_doctor(args: &[String]) -> ExitCode {
    let mut json = false;
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            eprintln!("ittai doctor: unknown argument `{arg}`");
            return ExitCode::from(2);
        }
    }
    let caps = ittai_platform::detect();
    if json {
        match serde_json::to_string_pretty(&caps) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("ittai doctor: cannot serialize report: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        let family = ittai_platform::distro_family();
        print!("{}", ittai_platform::render_doctor_report(&caps, family));
    }
    ExitCode::SUCCESS
}

pub fn run_ps(args: &[String]) -> ExitCode {
    let mut json = false;
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            eprintln!("ittai ps: unknown argument `{arg}`");
            return ExitCode::from(2);
        }
    }
    let state = crate::procs::running_state();
    if json {
        match serde_json::to_string_pretty(&state) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("ittai ps: cannot serialize: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else if state.tools.is_empty() {
        println!("No running tools.");
    } else {
        println!("PID\tTOOL\tSTARTED");
        for tool in &state.tools {
            println!("{}\t{}\t{}", tool.pid, tool.tool_id, tool.started_at);
        }
    }
    ExitCode::SUCCESS
}

pub fn run_list(args: &[String]) -> ExitCode {
    let mut json = false;
    for arg in args {
        if arg == "--json" {
            json = true;
        } else {
            eprintln!("ittai list: unknown argument `{arg}`");
            return ExitCode::from(2);
        }
    }
    let specs = crate::tools::enabled_specs();
    if json {
        match serde_json::to_string_pretty(&specs) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("ittai list: cannot serialize: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        for tool in &specs {
            println!("{}\t{}\t{}", tool.id, tool.name, tool.short_description);
        }
    }
    ExitCode::SUCCESS
}

pub fn run_quit(args: &[String]) -> ExitCode {
    if let Some(code) = unexpected(args, "quit") {
        return code;
    }
    if !name_has_owner(APP_ID_HOST).unwrap_or(false) {
        println!("Daemon is not running.");
        return ExitCode::SUCCESS;
    }
    match send_action(APP_ID_HOST, ACTION_QUIT, None, 5_000) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            daemon_error(error);
            ExitCode::FAILURE
        }
    }
}

pub fn run_print_specs(args: &[String]) -> ExitCode {
    if let Some(code) = unexpected(args, "--print-spec") {
        return code;
    }
    match serde_json::to_string(&crate::tools::enabled_specs()) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ittai --print-spec: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Send the Bind shortcut action to the daemon (used by dashboard Settings).
pub fn bind_shortcut() -> Result<(), String> {
    send_action(APP_ID_HOST, ACTION_BIND_SHORTCUT, None, 5_000).map_err(|error| error.to_string())
}
