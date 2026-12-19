//! Tool pack UI layer: dispatch and window modules. Tool logic lives in the
//! GUI-free logic crate.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

// xtask: tools begin
pub mod calculator_ui;
pub mod common;
pub mod notes_ui;
pub mod pomodoro_ui;
pub mod text_toolbox_ui;
pub mod unit_converter_ui;
pub mod world_clock_ui;
// xtask: tools end

/// Tool specs in this pack, from the GUI-free logic crate.
pub fn specs() -> Vec<ToolSpec> {
    ittai_essentials_logic::specs()
}

/// Dispatch a `run <id>` request to the matching UI module.
pub fn run_tool(request: &RunRequest) -> ExitCode {
    match request.id.as_str() {
        // xtask: dispatch begin
        "calculator" => calculator_ui::run_request(request),
        "quick-notes" => notes_ui::run_request(request),
        "text-toolbox" => text_toolbox_ui::run_request(request),
        "unit-converter" => unit_converter_ui::run_request(request),
        "world-clock" => world_clock_ui::run_request(request),
        "pomodoro" => pomodoro_ui::run_request(request),
        // xtask: dispatch end
        other => {
            eprintln!("unknown tool `{other}`");
            ExitCode::from(2)
        }
    }
}
