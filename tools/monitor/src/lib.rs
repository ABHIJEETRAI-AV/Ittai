//! System Monitor library: headless mode and the GTK window.

mod ui;

use std::process::ExitCode;

use ittai_plugin_sdk::ToolSpec;

/// The System Monitor tool spec.
pub fn spec() -> ToolSpec {
    ittai_monitor_logic::spec::spec()
}

/// Open the System Monitor window.
pub fn run_window(_args: &[String], dump_widgets: bool) -> ExitCode {
    ui::run_window(dump_widgets)
}

/// Print headless JSON for `--json` or `--idle-measure`.
pub fn output_headless(args: &[String]) -> Result<(), String> {
    let value = if let Some(index) = args.iter().position(|arg| arg == "--idle-measure") {
        let seconds = args
            .get(index + 1)
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(10)
            .clamp(1, 300);
        ittai_monitor_logic::spec::idle_measure(seconds)?
    } else {
        ittai_monitor_logic::spec::run_headless(args)?
    };
    println!(
        "{}",
        serde_json::to_string(&value).map_err(|error| error.to_string())?
    );
    Ok(())
}

/// Dispatch `ittai tool system-monitor`.
pub fn run_tool(request: &ittai_plugin_sdk::RunRequest) -> ExitCode {
    if request.json || request.extra.iter().any(|flag| flag == "--idle-measure") {
        let mut args = request.extra.clone();
        if request.json && !args.iter().any(|flag| flag == "--json") {
            args.insert(0, "--json".into());
        }
        return match output_headless(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("system-monitor: {error}");
                ExitCode::from(2)
            }
        };
    }
    run_window(&request.extra, request.dump_widgets)
}
