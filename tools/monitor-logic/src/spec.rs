//! System Monitor spec and headless helpers.

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use serde_json::{Value as JsonValue, json};

use crate::collect::Collector;
use crate::process::{ProcessSort, filter_processes, sort_processes};

/// Tool spec for System Monitor. It is a standalone binary, not a pack tool.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "system-monitor".into(),
        name: "System Monitor".into(),
        short_description: "CPU, memory, disks, network and processes".into(),
        long_description: "Standalone system monitor that reads /proc and /sys directly. Shows total and per-core CPU, memory and swap, disk usage, network interfaces with live throughput, basic hardware information and a sortable, filterable process list with per-process CPU and memory. Refreshes only while the window is visible and focused, with a configurable interval, so idle cost is near zero. Drawn charts use GTK snapshot. Ending a process is limited to the user's own processes with confirmation; no root is used. In a Flatpak sandbox a capability notice explains pid namespace limits instead of showing a misleadingly short list.".into(),
        category: ToolCategory::System,
        keywords: vec![
            "system".into(),
            "monitor".into(),
            "cpu".into(),
            "memory".into(),
            "processes".into(),
            "network".into(),
        ],
        icon: "system-monitor".into(),
        launch: LaunchTarget {
            binary: "ittai".into(),
            args: vec!["tool".into(), "system-monitor".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless JSON snapshot: `--json`, optional `--sort=cpu|memory|name|pid`,
/// optional `--filter=`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let value_of = |name: &str| -> Option<String> {
        let prefix = format!("--{name}=");
        flags
            .iter()
            .find_map(|flag| flag.strip_prefix(&prefix).map(str::to_string))
    };
    let sort = match value_of("sort").as_deref().unwrap_or("cpu") {
        "cpu" => ProcessSort::Cpu,
        "memory" => ProcessSort::Memory,
        "name" => ProcessSort::Name,
        "pid" => ProcessSort::Pid,
        other => return Err(format!("unknown sort key `{other}`")),
    };
    let filter = value_of("filter").unwrap_or_default();
    let mut collector = Collector::new();
    let mut snapshot = collector.sample(true)?;
    let mut processes = filter_processes(&snapshot.processes, &filter);
    sort_processes(&mut processes, sort, true);
    snapshot.processes = processes;
    serde_json::to_value(&snapshot).map_err(|error| error.to_string())
}

/// Measure the idle cost of a hidden/unfocused refresh loop: while the gate
/// says no refresh is needed, the loop does no collection and only sleeps.
/// Reports the monitor process CPU ticks from /proc/self/stat over the period.
pub fn idle_measure(seconds: u64) -> Result<JsonValue, String> {
    let read_ticks = || -> Result<u64, String> {
        let text = std::fs::read_to_string("/proc/self/stat")
            .map_err(|error| format!("cannot read /proc/self/stat: {error}"))?;
        let close = text.rfind(')').ok_or("bad /proc/self/stat")?;
        let fields: Vec<&str> = text[close + 1..].split_whitespace().collect();
        let utime = fields
            .get(11)
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or("missing utime")?;
        let stime = fields
            .get(12)
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or("missing stime")?;
        Ok(utime + stime)
    };
    let gate = crate::process::RefreshGate {
        visible: true,
        focused: false,
    };
    let start = read_ticks()?;
    let started = std::time::Instant::now();
    let mut samples = 0u64;
    let mut collector = Collector::new();
    while started.elapsed().as_secs_f64() < seconds as f64 {
        if gate.should_refresh() {
            let _ = collector.sample(false);
            samples += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let end = read_ticks()?;
    let elapsed = started.elapsed().as_secs_f64();
    let ticks = end.saturating_sub(start);
    let cpu_seconds = ticks as f64 / 100.0;
    Ok(json!({
        "tool": "system-monitor",
        "mode": "idle",
        "seconds": elapsed,
        "cpu_ticks": ticks,
        "cpu_seconds": cpu_seconds,
        "cpu_percent": if elapsed > 0.0 { cpu_seconds / elapsed * 100.0 } else { 0.0 },
        "collections": samples,
        "gate": { "visible": gate.visible, "focused": gate.focused },
    }))
}
