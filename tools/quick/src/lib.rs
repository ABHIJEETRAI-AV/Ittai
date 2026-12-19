//! Tool pack UI layer for the quick tools: dispatch and window modules. Tool
//! logic lives in the GUI-free `ittai-quick-logic` crate.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

pub mod color_ui;
pub mod common;
pub mod emoji_ui;
pub mod qr_ui;

/// Tool specs in this pack, from the GUI-free logic crate.
pub fn specs() -> Vec<ToolSpec> {
    ittai_quick_logic::specs()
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

/// Dispatch a `run <id>` request.
pub fn run_tool(request: &RunRequest) -> ExitCode {
    match request.id.as_str() {
        "color-picker" => {
            if request.json {
                print_json(
                    ittai_quick_logic::color::run_headless(&request.extra),
                    "color-picker",
                )
            } else {
                color_ui::run(&request.extra)
            }
        }
        "emoji-picker" => {
            if request.json {
                print_json(
                    ittai_quick_logic::emoji::run_headless(&request.extra),
                    "emoji-picker",
                )
            } else {
                emoji_ui::run(&request.extra)
            }
        }
        "qr-studio" => {
            if request.json {
                print_json(
                    ittai_quick_logic::qr::run_headless(&request.extra),
                    "qr-studio",
                )
            } else {
                qr_ui::run(&request.extra)
            }
        }
        other => {
            eprintln!("unknown tool `{other}`");
            ExitCode::from(2)
        }
    }
}
