//! Tool pack UI layer: dispatch and window modules. Tool logic lives in the
//! GUI-free logic crate.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

pub mod common;
pub mod duplicates_ui;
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
        "duplicate-finder" => {
            if request.json {
                print_json(
                    ittai_files_logic::duplicates::run_headless(&request.extra),
                    "duplicate-finder",
                )
            } else {
                duplicates_ui::run(&request.extra)
            }
        }
        other => {
            eprintln!("unknown tool `{other}`");
            ExitCode::from(2)
        }
    }
}
