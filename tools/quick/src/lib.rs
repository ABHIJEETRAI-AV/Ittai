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
                color_ui::run(&request.extra, request.dump_widgets)
            }
        }
        "emoji-picker" => {
            if request.json {
                print_json(
                    ittai_quick_logic::emoji::run_headless(&request.extra),
                    "emoji-picker",
                )
            } else {
                emoji_ui::run(&request.extra, request.dump_widgets)
            }
        }
        "qr-studio" => {
            if request.json {
                print_json(
                    ittai_quick_logic::qr::run_headless(&request.extra),
                    "qr-studio",
                )
            } else {
                qr_ui::run(&request.extra, request.dump_widgets)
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
