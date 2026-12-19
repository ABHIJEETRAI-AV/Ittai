//! Standalone System Monitor entry point.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--print-spec") {
        match serde_json::to_string(&vec![ittai_monitor_logic::spec::spec()]) {
            Ok(text) => {
                println!("{text}");
                return ExitCode::SUCCESS;
            }
            Err(error) => {
                eprintln!("ittai-monitor: {error}");
                return ExitCode::FAILURE;
            }
        }
    }
    if args
        .iter()
        .any(|arg| arg == "--json" || arg == "--idle-measure")
    {
        return match ittai_monitor::output_headless(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("ittai-monitor: {error}");
                ExitCode::from(2)
            }
        };
    }
    ittai_monitor::run_window(&args)
}
