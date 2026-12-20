//! Background index policy: the daemon spawns a short-lived `ittai indexer`
//! process instead of keeping index memory inside the daemon.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use ittai_storage::{Paths, SettingsStore};

/// Delay after daemon start before the first index build. One minute by
/// default; `ITTAI_INDEX_DELAY_SECS` overrides it for tests.
pub fn delay_secs() -> u64 {
    std::env::var("ITTAI_INDEX_DELAY_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(60)
}

/// Periodic delta scan interval when no monitor event arrives.
pub const PERIODIC_DELTA: Duration = Duration::from_secs(300);

/// Whether the indexer should wait: battery saver setting is on and the
/// machine is on battery, or CPU pressure is above the configured limit.
pub fn should_wait(
    cpu_pressure_avg10: f64,
    on_battery: bool,
    pause_on_battery: bool,
    max_cpu_percent: u8,
) -> bool {
    if pause_on_battery && on_battery {
        return true;
    }
    cpu_pressure_avg10 > f64::from(max_cpu_percent.min(100))
}

fn spawn_indexer(_paths: &Paths, mode: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut command = if let Some(nice) = which("nice") {
        let mut command = Command::new(nice);
        command.arg("-n").arg("19");
        if let Some(ionice) = which("ionice") {
            command.arg(ionice).arg("-c").arg("3");
        }
        command.arg(exe);
        command
    } else {
        Command::new(exe)
    };
    command
        .arg("indexer")
        .arg("--mode")
        .arg(mode)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let status = child.wait().map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("indexer exited with {status}"))
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Spawn one indexer run when policy allows it. Returns the mode that ran.
pub fn maybe_run(paths: &Paths, mode: &str) -> Option<String> {
    let settings = SettingsStore::new(paths.settings_file())
        .load()
        .map(|settings| settings.search)
        .unwrap_or_default();
    if settings.paused || ittai_index::is_paused(&paths.index_dir()) {
        return None;
    }
    if should_wait(
        crate::index_cmd::cpu_pressure_avg10(),
        crate::index_cmd::on_battery(),
        settings.pause_on_battery,
        settings.max_cpu_percent,
    ) {
        return None;
    }
    let _ = spawn_indexer(paths, mode);
    Some(mode.to_string())
}

fn drain_events(rx: &Receiver<&'static str>, quiet: Duration) {
    let deadline = Instant::now() + quiet;
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(remaining) {
            Ok(_) => {}
            Err(_) => break,
        }
    }
}

/// Scheduler loop for the daemon. One build after login, then deltas from
/// directory monitors, a periodic fallback and performance savings.
pub fn run_loop(paths: Paths, rx: Receiver<&'static str>) {
    let delay = Duration::from_secs(delay_secs());
    let deadline = Instant::now() + delay;
    let mut remaining = deadline.saturating_duration_since(Instant::now());
    while !remaining.is_zero() {
        match rx.recv_timeout(remaining) {
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return,
        }
        remaining = deadline.saturating_duration_since(Instant::now());
    }
    let _ = maybe_run(&paths, "build");
    loop {
        let mode = match rx.recv_timeout(PERIODIC_DELTA) {
            Ok(event) => {
                drain_events(&rx, Duration::from_secs(1));
                if event == "build" { "build" } else { "delta" }
            }
            Err(RecvTimeoutError::Timeout) => "delta",
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let _ = maybe_run(&paths, mode);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_waits_for_battery_saver_and_cpu_pressure() {
        assert!(should_wait(0.0, true, true, 50));
        assert!(!should_wait(0.0, true, false, 50));
        assert!(!should_wait(0.0, false, true, 50));
        assert!(should_wait(80.0, false, true, 50));
        assert!(!should_wait(10.0, false, true, 50));
    }
}
