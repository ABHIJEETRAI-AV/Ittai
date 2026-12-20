//! Tool pack UI layer: dispatch and window modules. Tool logic lives in the
//! GUI-free logic crate.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

pub mod common;
pub mod duplicates_ui;
pub mod finders_ui;
pub mod folder_size_ui;
pub mod organizer_ui;
pub mod renamer_ui;

/// Tool specs in this pack, from the GUI-free logic crate.
pub fn specs() -> Vec<ToolSpec> {
    ittai_files_logic::specs()
}

fn print_json(result: Result<serde_json::Value, String>, tool: &str) -> ExitCode {
    match result {
        Ok(value) => match serde_json::to_string(&value) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{tool}: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("{tool}: {error}");
            ExitCode::from(2)
        }
    }
}

/// Dispatch a `run <id>` request to the matching UI or headless module.
pub fn run_tool(request: &RunRequest) -> ExitCode {
    match request.id.as_str() {
        "bulk-renamer" => {
            if request.json {
                print_json(
                    ittai_files_logic::renamer::run_headless(&request.extra),
                    "bulk-renamer",
                )
            } else {
                renamer_ui::run(&request.extra, request.dump_widgets)
            }
        }
        "smart-organizer" => {
            if request.json {
                print_json(
                    ittai_files_logic::organizer::run_headless(&request.extra),
                    "smart-organizer",
                )
            } else {
                organizer_ui::run(&request.extra, request.dump_widgets)
            }
        }
        "duplicate-finder" => {
            if request.json {
                print_json(
                    ittai_files_logic::duplicates::run_headless(&request.extra),
                    "duplicate-finder",
                )
            } else {
                duplicates_ui::run(&request.extra, request.dump_widgets)
            }
        }
        "folder-size" => {
            if request.json {
                print_json(
                    ittai_files_logic::folder_size::run_headless(&request.extra),
                    "folder-size",
                )
            } else {
                folder_size_ui::run(&request.extra, request.dump_widgets)
            }
        }
        "large-file-finder" => {
            if request.json {
                print_json(
                    ittai_files_logic::finders::run_large_headless(&request.extra),
                    "large-file-finder",
                )
            } else {
                finders_ui::run("large-file-finder", &request.extra, request.dump_widgets)
            }
        }
        "old-file-finder" => {
            if request.json {
                print_json(
                    ittai_files_logic::finders::run_old_headless(&request.extra),
                    "old-file-finder",
                )
            } else {
                finders_ui::run("old-file-finder", &request.extra, request.dump_widgets)
            }
        }
        other => {
            eprintln!("unknown tool `{other}`");
            ExitCode::from(2)
        }
    }
}

/// Entry point for the tool contract: `run <id> [--json] [options] [files...]`,
/// `--print-spec` and `--help`.
pub fn run(args: &[String]) -> ExitCode {
    match ittai_plugin_sdk::parse_invocation(args) {
        Ok(ittai_plugin_sdk::ToolInvocation::Help) => {
            print!("{}", ittai_plugin_sdk::usage("ittai"));
            ExitCode::SUCCESS
        }
        Ok(ittai_plugin_sdk::ToolInvocation::PrintSpec) => match serde_json::to_string(&specs()) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ittai: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(ittai_plugin_sdk::ToolInvocation::Run(request)) => run_tool(&request),
        Err(error) => {
            eprintln!("ittai: {error}");
            ExitCode::from(2)
        }
    }
}
