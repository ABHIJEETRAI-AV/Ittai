//! System Monitor standalone binary: headless mode and the GTK window.

mod ui;

/// Open the System Monitor window.
pub fn run_window(_args: &[String]) -> std::process::ExitCode {
    ui::run_window()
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
