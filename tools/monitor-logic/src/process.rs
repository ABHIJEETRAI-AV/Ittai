//! Process list sorting, filtering, ownership checks and signal sending.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::collect::{ProcessInfo, current_uid};

/// Sort key for the process list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessSort {
    /// CPU percent.
    Cpu,
    /// Resident memory.
    Memory,
    /// Process name.
    Name,
    /// Process id.
    Pid,
}

/// Sort processes in place.
pub fn sort_processes(processes: &mut [ProcessInfo], sort: ProcessSort, descending: bool) {
    processes.sort_by(|a, b| {
        let order = match sort {
            ProcessSort::Cpu => a
                .cpu_percent
                .partial_cmp(&b.cpu_percent)
                .unwrap_or(Ordering::Equal),
            ProcessSort::Memory => a.rss_kb.cmp(&b.rss_kb),
            ProcessSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            ProcessSort::Pid => a.pid.cmp(&b.pid),
        };
        let order = order.then_with(|| a.pid.cmp(&b.pid));
        if descending && sort != ProcessSort::Pid {
            order.reverse()
        } else {
            order
        }
    });
}

/// Filter processes by a case-insensitive substring of name, command or pid.
pub fn filter_processes(processes: &[ProcessInfo], query: &str) -> Vec<ProcessInfo> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return processes.to_vec();
    }
    processes
        .iter()
        .filter(|process| {
            process.name.to_lowercase().contains(&needle)
                || process.command.to_lowercase().contains(&needle)
                || process.pid.to_string() == needle
        })
        .cloned()
        .collect()
}

/// Signals the monitor may send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndSignal {
    /// Polite termination request (SIGTERM).
    Term,
    /// Forced stop (SIGKILL).
    Kill,
}

impl EndSignal {
    fn flag(self) -> &'static str {
        match self {
            Self::Term => "-TERM",
            Self::Kill => "-KILL",
        }
    }
}

/// Check that a process may be ended by the current user. Init (pid 1), the
/// monitor itself, and processes owned by another user are refused.
pub fn can_end_process(
    pid: u32,
    process_uid: u32,
    current_uid: u32,
    own_pid: u32,
) -> Result<(), String> {
    if pid <= 1 {
        return Err("pid 1 and invalid pids cannot be ended".into());
    }
    if pid == own_pid {
        return Err("System Monitor will not end its own process".into());
    }
    if process_uid != current_uid {
        return Err("only processes owned by your user can be ended; root is not used".into());
    }
    Ok(())
}

/// End one of the user's own processes by sending a signal through `kill`.
/// Ownership is checked again right before sending.
pub fn end_process(pid: u32, signal: EndSignal) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(format!("/proc/{pid}"))
        .map_err(|error| format!("process {pid} is gone: {error}"))?;
    let uid = meta.uid();
    can_end_process(pid, uid, current_uid(), std::process::id())?;
    let status = std::process::Command::new("kill")
        .arg(signal.flag())
        .arg(pid.to_string())
        .status()
        .map_err(|error| format!("cannot run kill: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the system refused to end process {pid}"))
    }
}

/// Refresh gate: only collect while the window is visible and focused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RefreshGate {
    /// Window visible.
    pub visible: bool,
    /// Window active (has keyboard focus).
    pub focused: bool,
}

impl RefreshGate {
    /// True only when the window is visible and focused.
    pub fn should_refresh(self) -> bool {
        self.visible && self.focused
    }
}

/// Format a byte count for display.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Format a rate in bytes per second.
pub fn format_rate(bytes_per_second: f64) -> String {
    if bytes_per_second < 1024.0 {
        format!("{bytes_per_second:.0} B/s")
    } else {
        format!("{}/s", format_bytes(bytes_per_second.round() as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_own_non_init_processes_can_be_ended() {
        assert!(can_end_process(1234, 1000, 1000, 9999).is_ok());
        assert!(can_end_process(1, 1000, 1000, 9999).is_err());
        assert!(can_end_process(0, 1000, 1000, 9999).is_err());
        assert!(can_end_process(9999, 1000, 1000, 9999).is_err());
        let error = can_end_process(1234, 0, 1000, 9999).unwrap_err();
        assert!(error.contains("owned by your user"));
        assert_eq!(EndSignal::Term.flag(), "-TERM");
        assert_eq!(EndSignal::Kill.flag(), "-KILL");
    }

    #[test]
    fn refresh_gate_requires_visible_and_focused() {
        assert!(
            RefreshGate {
                visible: true,
                focused: true
            }
            .should_refresh()
        );
        assert!(
            !RefreshGate {
                visible: true,
                focused: false
            }
            .should_refresh()
        );
        assert!(
            !RefreshGate {
                visible: false,
                focused: true
            }
            .should_refresh()
        );
        assert!(!RefreshGate::default().should_refresh());
    }

    #[test]
    fn formats_bytes_and_rates() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(1024 * 1024 * 3 / 2), "1.5 MiB");
        assert_eq!(format_rate(500.0), "500 B/s");
        assert_eq!(format_rate(2048.0), "2.0 KiB/s");
    }
}
