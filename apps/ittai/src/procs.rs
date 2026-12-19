//! Find running `ittai tool <id>` processes by reading /proc. No daemon is
//! needed, and the dashboard is never part of the list.

use std::path::Path;

use ittai_ipc::{IPC_PROTOCOL_VERSION, RunningState, RunningTool};

fn boot_time_unix() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/stat").ok()?;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("btime ") {
            return value.trim().parse().ok();
        }
    }
    None
}

fn start_time_unix(pid: u32, boot: u64) -> u64 {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return 0;
    };
    // Field 22 (starttime) after the command name in parentheses.
    let Some(close) = stat.rfind(')') else {
        return 0;
    };
    let fields: Vec<&str> = stat[close + 1..].split_whitespace().collect();
    let ticks: u64 = fields
        .get(19)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    boot + ticks / 100
}

fn is_ittai_exe(pid: u32, argv0: &str) -> bool {
    if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe"))
        && let Some(name) = exe.file_name().and_then(|name| name.to_str())
        && name == "ittai"
    {
        return true;
    }
    Path::new(argv0)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "ittai")
}

/// Parse argv for `ittai tool <id> ...`. Returns the tool id for a GUI tool
/// process, and None for dashboards, daemons, headless runs and helper modes.
pub fn tool_id_from_argv(args: &[String]) -> Option<String> {
    if args.len() < 2 || args[0] != "tool" {
        return None;
    }
    let id = args[1].clone();
    if id.starts_with('-') {
        return None;
    }
    let helper = args[2..]
        .iter()
        .any(|arg| arg == "--json" || arg == "--timer-daemon");
    if helper { None } else { Some(id) }
}

/// List running GUI tool processes started as `ittai tool <id>`.
pub fn running_state() -> RunningState {
    let mut tools = Vec::new();
    let boot = boot_time_unix().unwrap_or(0);
    let self_pid = std::process::id();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return RunningState {
            protocol: IPC_PROTOCOL_VERSION,
            tools,
        };
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if pid == self_pid {
            continue;
        }
        let Ok(raw) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        if raw.is_empty() {
            continue;
        }
        let args: Vec<String> = raw
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        if args.is_empty() || !is_ittai_exe(pid, &args[0]) {
            continue;
        }
        // args[0] is the executable path; the subcommand follows.
        let rest: Vec<String> = args[1..].to_vec();
        let Some(id) = tool_id_from_argv(&rest) else {
            continue;
        };
        tools.push(RunningTool {
            pid: pid as i32,
            tool_id: id,
            started_at: start_time_unix(pid, boot),
        });
    }
    tools.sort_by_key(|tool| tool.started_at);
    RunningState {
        protocol: IPC_PROTOCOL_VERSION,
        tools,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_tool_argv_only() {
        let args = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert_eq!(
            tool_id_from_argv(&args(&["tool", "calculator"])),
            Some("calculator".into())
        );
        assert_eq!(
            tool_id_from_argv(&args(&["tool", "bulk-renamer", "/tmp/a"])),
            Some("bulk-renamer".into())
        );
        assert_eq!(
            tool_id_from_argv(&args(&["tool", "calculator", "--json"])),
            None
        );
        assert_eq!(
            tool_id_from_argv(&args(&["tool", "pomodoro", "--timer-daemon"])),
            None
        );
        assert_eq!(tool_id_from_argv(&args(&["dashboard"])), None);
        assert_eq!(tool_id_from_argv(&args(&["daemon"])), None);
        assert_eq!(tool_id_from_argv(&args(&["launcher-window"])), None);
    }
}
