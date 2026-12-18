//! ittai command line interface. Links only glib/gio and non-GTK crates so it
//! starts in a few milliseconds. Commands that need the host use D-Bus
//! activation through its GApplication service file.

use std::collections::HashMap;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use ittai_core::index::ToolIndex;
use ittai_core::provider::{ToolIndexProvider, query_within_budget};
use ittai_core::search::ToolUsage;
use ittai_ipc::{
    ACTION_LAUNCH_TOOL, ACTION_QUIT, ACTION_SHOW_LAUNCHER, ACTION_TOGGLE_LAUNCHER, APP_ID_HOST,
    INDEX_PATH_ENV, LauncherRequest, launch_tool_param, name_has_owner, open_dashboard,
    running_state, send_action,
};
use ittai_storage::{Database, Paths};

const PAGES: [&str; 7] = [
    "home",
    "all-tools",
    "plugin-store",
    "installed-plugins",
    "favorites",
    "recent",
    "settings",
];

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("ittai {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h")
        && args.first().map(String::as_str) == Some("--help")
    {
        print!("{}", usage());
        return ExitCode::SUCCESS;
    }
    let json = remove_flag(&mut args, "--json");
    let Some(command) = args.first().cloned() else {
        print!("{}", usage());
        return ExitCode::SUCCESS;
    };
    let rest: Vec<String> = args.into_iter().skip(1).collect();
    if rest.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{}", usage());
        return ExitCode::SUCCESS;
    }

    match command.as_str() {
        "toggle" => run_toggle(&rest, false),
        "launcher" => run_toggle(&rest, true),
        "dashboard" => run_dashboard(&rest),
        "launch" => run_launch(&rest),
        "list" => run_list(&rest, json),
        "search" => run_search(&rest, json),
        "ps" => run_ps(&rest, json),
        "doctor" => run_doctor(&rest, json),
        "quit" => run_quit(&rest, json),
        "help" => {
            print!("{}", usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("ittai: unknown command `{other}`\n");
            eprint!("{}", usage());
            ExitCode::from(2)
        }
    }
}

fn remove_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let before = args.len();
    args.retain(|arg| arg != flag);
    args.len() != before
}

fn usage() -> String {
    "Usage:
  ittai toggle                     Show or hide the launcher (starts the host if needed)
  ittai launcher                   Show the launcher (starts the host if needed)
  ittai dashboard [page]           Open the dashboard on a page (home, all-tools, plugin-store,
                                   installed-plugins, favorites, recent, settings)
  ittai launch <id> [files...]     Launch a tool by id through the host
  ittai list [--json]              List tools from the index without the host
  ittai search <query> [--json]    Search tools directly from the index without the host
  ittai ps [--json]                List tool processes started by the host
  ittai doctor [--json]            Report desktop capabilities and missing dependencies
  ittai quit                       Quit the host without killing open tools
  ittai --version                  Show the version
  ittai --help                     Show this help
"
    .to_string()
}

fn load_index() -> Result<(ToolIndex, Option<Paths>), String> {
    if let Ok(path) = std::env::var(INDEX_PATH_ENV)
        && !path.is_empty()
    {
        return ToolIndex::load(&path)
            .map(|index| (index, Paths::from_env().ok()))
            .map_err(|error| error.to_string());
    }
    ToolIndex::embedded()
        .map(|index| (index, Paths::from_env().ok()))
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

fn host_error(error: impl std::fmt::Display) {
    eprintln!("ittai: cannot reach the host: {error}");
    eprintln!("ittai: install the D-Bus service file for unpackaged runs (see docs/ipc.md).");
}

fn run_toggle(args: &[String], show_only: bool) -> ExitCode {
    if !args.is_empty() {
        eprintln!("ittai: unexpected argument `{}`", args[0]);
        return ExitCode::from(2);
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
            host_error(error);
            ExitCode::FAILURE
        }
    }
}

fn run_dashboard(args: &[String]) -> ExitCode {
    let mut page = "home".to_string();
    for arg in args {
        if arg.starts_with('-') {
            eprintln!("ittai dashboard: unknown option `{arg}`");
            return ExitCode::from(2);
        }
        if !PAGES.contains(&arg.as_str()) {
            eprintln!(
                "ittai dashboard: unknown page `{arg}` (expected one of: {})",
                PAGES.join(", ")
            );
            return ExitCode::from(2);
        }
        page = arg.clone();
    }
    match open_dashboard(&page) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ittai dashboard: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_launch(args: &[String]) -> ExitCode {
    let Some(id) = args.first() else {
        eprintln!("ittai launch: missing tool id");
        return ExitCode::from(2);
    };
    if id.starts_with('-') {
        eprintln!("ittai launch: unknown option `{id}`");
        return ExitCode::from(2);
    }
    let files: Vec<String> = args.iter().skip(1).cloned().collect();
    let (index, _) = match load_index() {
        Ok(index) => index,
        Err(error) => {
            eprintln!("ittai launch: {error}");
            return ExitCode::FAILURE;
        }
    };
    if index.get(id).is_none() {
        eprintln!("ittai launch: unknown tool id `{id}`");
        return ExitCode::from(2);
    }
    match send_action(
        APP_ID_HOST,
        ACTION_LAUNCH_TOOL,
        Some(&launch_tool_param(id, &files)),
        5_000,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            host_error(error);
            ExitCode::FAILURE
        }
    }
}

fn run_list(args: &[String], json: bool) -> ExitCode {
    if !args.is_empty() {
        eprintln!("ittai list: unexpected argument `{}`", args[0]);
        return ExitCode::from(2);
    }
    let (index, _) = match load_index() {
        Ok(index) => index,
        Err(error) => {
            eprintln!("ittai list: {error}");
            return ExitCode::FAILURE;
        }
    };
    if json {
        match serde_json::to_string_pretty(&index.tools) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("ittai list: cannot serialize: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        for tool in &index.tools {
            println!("{}\t{}\t{}", tool.id, tool.name, tool.short_description);
        }
    }
    ExitCode::SUCCESS
}

fn run_search(args: &[String], json: bool) -> ExitCode {
    if args.is_empty() {
        eprintln!("ittai search: missing query");
        return ExitCode::from(2);
    }
    let query = args.join(" ");
    let (index, paths) = match load_index() {
        Ok(index) => index,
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

fn run_ps(args: &[String], json: bool) -> ExitCode {
    if !args.is_empty() {
        eprintln!("ittai ps: unexpected argument `{}`", args[0]);
        return ExitCode::from(2);
    }
    let state = match running_state(APP_ID_HOST) {
        Ok(state) => state,
        Err(error) => {
            host_error(error);
            return ExitCode::FAILURE;
        }
    };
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

fn run_quit(args: &[String], json: bool) -> ExitCode {
    if !args.is_empty() {
        eprintln!("ittai quit: unexpected argument `{}`", args[0]);
        return ExitCode::from(2);
    }
    let owned = name_has_owner(APP_ID_HOST).unwrap_or(false);
    if !owned {
        if json {
            println!("{{\"host_running\":false}}");
        } else {
            println!("Host is not running.");
        }
        return ExitCode::SUCCESS;
    }
    match send_action(APP_ID_HOST, ACTION_QUIT, None, 5_000) {
        Ok(()) => {
            if json {
                println!("{{\"host_running\":true,\"quit\":true}}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            host_error(error);
            ExitCode::FAILURE
        }
    }
}

fn run_doctor(args: &[String], _json: bool) -> ExitCode {
    let mut json = _json;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => {
                eprintln!("ittai doctor: unknown argument `{other}`");
                return ExitCode::from(2);
            }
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
