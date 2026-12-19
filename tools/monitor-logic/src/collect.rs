//! System facts read from /proc, /sys and (for filesystem usage) statvfs via
//! rustix. No root, no external commands for metrics.

use std::collections::HashMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// CPU time counters in jiffies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuTimes {
    /// User time.
    pub user: u64,
    /// Nice time.
    pub nice: u64,
    /// System time.
    pub system: u64,
    /// Idle time.
    pub idle: u64,
    /// I/O wait time.
    pub iowait: u64,
    /// Hard IRQ time.
    pub irq: u64,
    /// Soft IRQ time.
    pub softirq: u64,
    /// Steal time.
    pub steal: u64,
}

impl CpuTimes {
    /// Total non-idle-aware ticks.
    pub fn total(self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    /// Idle plus I/O wait ticks.
    pub fn idle_total(self) -> u64 {
        self.idle.saturating_add(self.iowait)
    }

    /// Busy percentage between two samples.
    pub fn percent_since(self, previous: Self) -> f64 {
        let total = self.total().saturating_sub(previous.total());
        if total == 0 {
            return 0.0;
        }
        let idle = self.idle_total().saturating_sub(previous.idle_total());
        (((total - idle.min(total)) as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    }
}

/// CPU usage snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuSnapshot {
    /// Total busy percentage.
    pub total_percent: f64,
    /// Per-core busy percentages.
    pub per_core: Vec<f64>,
}

/// Parse /proc/stat cpu lines. Index 0 is the aggregate `cpu` line.
pub fn parse_proc_stat(text: &str) -> Vec<CpuTimes> {
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.starts_with("cpu") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let name = parts.next().unwrap_or("");
        if name != "cpu" && !name[3..].chars().all(|ch| ch.is_ascii_digit()) {
            continue;
        }
        let numbers: Vec<u64> = parts.filter_map(|part| part.parse().ok()).collect();
        if numbers.len() < 4 {
            continue;
        }
        out.push(CpuTimes {
            user: numbers[0],
            nice: numbers[1],
            system: numbers[2],
            idle: numbers[3],
            iowait: numbers.get(4).copied().unwrap_or(0),
            irq: numbers.get(5).copied().unwrap_or(0),
            softirq: numbers.get(6).copied().unwrap_or(0),
            steal: numbers.get(7).copied().unwrap_or(0),
        });
    }
    out
}

/// Compute usage from previous and current CPU counters.
pub fn compute_cpu(previous: &[CpuTimes], current: &[CpuTimes]) -> CpuSnapshot {
    if current.is_empty() {
        return CpuSnapshot::default();
    }
    let previous_total = previous.first().copied().unwrap_or_default();
    let total_percent = current[0].percent_since(previous_total);
    let mut per_core = Vec::new();
    for (index, times) in current.iter().enumerate().skip(1) {
        let prev = previous.get(index).copied().unwrap_or(CpuTimes::default());
        per_core.push(times.percent_since(prev));
    }
    CpuSnapshot {
        total_percent,
        per_core,
    }
}

/// Memory and swap facts in KiB.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryInfo {
    /// Total RAM in KiB.
    pub total_kb: u64,
    /// Available RAM in KiB.
    pub available_kb: u64,
    /// Free RAM in KiB.
    pub free_kb: u64,
    /// Buffers in KiB.
    pub buffers_kb: u64,
    /// Cached memory in KiB.
    pub cached_kb: u64,
    /// Total swap in KiB.
    pub swap_total_kb: u64,
    /// Free swap in KiB.
    pub swap_free_kb: u64,
}

impl MemoryInfo {
    /// Used RAM percentage (total - available).
    pub fn used_percent(&self) -> f64 {
        if self.total_kb == 0 {
            return 0.0;
        }
        let used = self.total_kb.saturating_sub(self.available_kb);
        (used as f64 / self.total_kb as f64) * 100.0
    }

    /// Used swap percentage.
    pub fn swap_percent(&self) -> f64 {
        if self.swap_total_kb == 0 {
            return 0.0;
        }
        let used = self.swap_total_kb.saturating_sub(self.swap_free_kb);
        (used as f64 / self.swap_total_kb as f64) * 100.0
    }
}

/// Parse /proc/meminfo.
pub fn parse_meminfo(text: &str) -> MemoryInfo {
    let mut info = MemoryInfo::default();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let value = rest
            .split_whitespace()
            .next()
            .and_then(|part| part.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal" => info.total_kb = value,
            "MemAvailable" => info.available_kb = value,
            "MemFree" => info.free_kb = value,
            "Buffers" => info.buffers_kb = value,
            "Cached" => info.cached_kb = value,
            "SwapTotal" => info.swap_total_kb = value,
            "SwapFree" => info.swap_free_kb = value,
            _ => {}
        }
    }
    info
}

/// Disk usage for one mounted filesystem.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskInfo {
    /// Device or source.
    pub device: String,
    /// Mount point.
    pub mount_point: String,
    /// Filesystem type.
    pub filesystem: String,
    /// Total bytes.
    pub total_bytes: u64,
    /// Used bytes.
    pub used_bytes: u64,
    /// Available bytes for regular users.
    pub available_bytes: u64,
    /// Used percentage.
    pub used_percent: f64,
}

/// Parse /proc/mounts into (device, mount point, filesystem) of real filesystems.
pub fn parse_mounts(text: &str) -> Vec<(String, String, String)> {
    const REAL: &[&str] = &[
        "ext2", "ext3", "ext4", "xfs", "btrfs", "vfat", "exfat", "ntfs", "ntfs3", "f2fs", "zfs",
        "jfs", "reiserfs", "hfsplus", "iso9660", "udf", "overlay",
    ];
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 3 {
            continue;
        }
        let fstype = fields[2];
        if !REAL.contains(&fstype) {
            continue;
        }
        let mount = fields[1].replace("\\040", " ");
        if !seen.insert(mount.clone()) {
            continue;
        }
        out.push((fields[0].to_string(), mount, fstype.to_string()));
    }
    out
}

/// Query usage for the given mounts using statvfs.
pub fn disk_usage(mounts: &[(String, String, String)]) -> Vec<DiskInfo> {
    let mut disks = Vec::new();
    for (device, mount, filesystem) in mounts {
        let Ok(stat) = rustix::fs::statvfs(mount.as_str()) else {
            continue;
        };
        let unit = if stat.f_frsize > 0 {
            stat.f_frsize
        } else {
            stat.f_bsize
        };
        let total = stat.f_blocks.saturating_mul(unit);
        if total == 0 {
            continue;
        }
        let free = stat.f_bfree.saturating_mul(unit);
        let available = stat.f_bavail.saturating_mul(unit);
        let used = total.saturating_sub(free);
        disks.push(DiskInfo {
            device: device.clone(),
            mount_point: mount.clone(),
            filesystem: filesystem.clone(),
            total_bytes: total,
            used_bytes: used,
            available_bytes: available,
            used_percent: (used as f64 / total as f64) * 100.0,
        });
    }
    disks.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    disks
}

/// Network counters parsed from /proc/net/dev.
pub fn parse_net_dev(text: &str) -> Vec<(String, u64, u64)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name == "Inter-|" || name == "face" {
            continue;
        }
        let numbers: Vec<u64> = rest
            .split_whitespace()
            .take(9)
            .filter_map(|part| part.parse().ok())
            .collect();
        if numbers.len() >= 9 {
            out.push((name.to_string(), numbers[0], numbers[8]));
        }
    }
    out
}

/// Network interface with live rates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetInterface {
    /// Interface name.
    pub name: String,
    /// Received bytes since boot.
    pub rx_bytes: u64,
    /// Transmitted bytes since boot.
    pub tx_bytes: u64,
    /// Receive rate in bytes per second.
    pub rx_rate: f64,
    /// Transmit rate in bytes per second.
    pub tx_rate: f64,
}

/// Hardware and host information.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareInfo {
    /// CPU model string.
    pub cpu_model: String,
    /// Logical CPU count.
    pub cpu_count: usize,
    /// OS pretty name.
    pub os_name: String,
    /// Kernel release.
    pub kernel: String,
    /// Host name.
    pub hostname: String,
    /// Machine vendor and product when readable.
    pub product: String,
}

/// One process row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInfo {
    /// Process id.
    pub pid: u32,
    /// Command name.
    pub name: String,
    /// Owning user id.
    pub uid: u32,
    /// Process state letter.
    pub state: char,
    /// CPU usage percent of one core since the last sample.
    pub cpu_percent: f64,
    /// Resident memory in KiB.
    pub rss_kb: u64,
    /// Command line (bounded).
    pub command: String,
}

/// One complete system snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSnapshot {
    /// CPU percentages.
    pub cpu: CpuSnapshot,
    /// Memory and swap.
    pub memory: MemoryInfo,
    /// Uptime in seconds.
    pub uptime_secs: f64,
    /// Load average over 1, 5 and 15 minutes.
    pub loadavg: [f64; 3],
    /// Disk usage.
    pub disks: Vec<DiskInfo>,
    /// Network interfaces.
    pub networks: Vec<NetInterface>,
    /// Hardware facts.
    pub hardware: HardwareInfo,
    /// Processes; empty when the pid namespace is limited.
    pub processes: Vec<ProcessInfo>,
    /// Current user id.
    pub current_uid: u32,
    /// True when running in a Flatpak sandbox where the pid namespace may be limited.
    pub sandboxed: bool,
    /// Non-fatal read errors.
    pub warnings: Vec<String>,
}

/// True when running inside a sandbox where /proc only shows a small pid set.
pub fn is_sandboxed() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || std::path::Path::new("/.flatpak-info").exists()
}

fn read_limited(path: &str, limit: usize) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|error| format!("{path}: {error}"))?;
    let mut data = Vec::new();
    file.take(limit as u64)
        .read_to_end(&mut data)
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(String::from_utf8_lossy(&data).into_owned())
}

fn read_trim(path: &str) -> Option<String> {
    read_limited(path, 64 * 1024)
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn read_hardware() -> HardwareInfo {
    let cpuinfo = read_limited("/proc/cpuinfo", 512 * 1024).unwrap_or_default();
    let cpu_model = cpuinfo
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim() == "model name" {
                Some(value.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "unknown CPU".into());
    let cpu_count = cpuinfo
        .lines()
        .filter(|line| line.starts_with("processor"))
        .count()
        .max(1);
    let os_name = read_limited("/etc/os-release", 64 * 1024)
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                line.strip_prefix("PRETTY_NAME=")
                    .map(|value| value.trim_matches('"').to_string())
            })
        })
        .unwrap_or_else(|| "Linux".into());
    let kernel = read_trim("/proc/sys/kernel/osrelease").unwrap_or_default();
    let hostname = read_trim("/proc/sys/kernel/hostname").unwrap_or_default();
    let vendor = read_trim("/sys/class/dmi/id/sys_vendor").unwrap_or_default();
    let product = read_trim("/sys/class/dmi/id/product_name").unwrap_or_default();
    let full_product = match (vendor.is_empty(), product.is_empty()) {
        (false, false) => format!("{vendor} {product}"),
        (false, true) => vendor,
        (true, false) => product,
        (true, true) => String::new(),
    };
    HardwareInfo {
        cpu_model,
        cpu_count,
        os_name,
        kernel,
        hostname,
        product: full_product,
    }
}

/// Current real user id from /proc/self/status.
pub fn current_uid() -> u32 {
    read_limited("/proc/self/status", 64 * 1024)
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let rest = line.strip_prefix("Uid:")?;
                rest.split_whitespace().next()?.parse::<u32>().ok()
            })
        })
        .unwrap_or(0)
}

/// Parsed process facts from one /proc stat line.
fn parse_proc_stat_line(line: &str) -> Option<(String, char, u64, u64, u64, u64)> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    if close <= open {
        return None;
    }
    let name = line[open + 1..close].to_string();
    let rest: Vec<&str> = line[close + 1..].split_whitespace().collect();
    if rest.len() < 22 {
        return None;
    }
    let state = rest[0].chars().next()?;
    let utime = rest[11].parse::<u64>().ok()?;
    let stime = rest[12].parse::<u64>().ok()?;
    let starttime = rest[19].parse::<u64>().ok()?;
    let rss_pages = rest[21].parse::<u64>().ok()?;
    Some((name, state, utime, stime, starttime, rss_pages))
}

#[derive(Debug, Clone)]
struct PrevProcess {
    starttime: u64,
    ticks: u64,
}

/// Collect one snapshot. The collector keeps previous counters for CPU,
/// process and network rates; the first call reports 0% rates.
pub struct Collector {
    previous_cpu: Vec<CpuTimes>,
    previous_net: HashMap<String, (u64, u64)>,
    previous_time: Option<Instant>,
    previous_processes: HashMap<u32, PrevProcess>,
    previous_process_time: Option<Instant>,
}

impl Default for Collector {
    fn default() -> Self {
        Self::new()
    }
}

impl Collector {
    /// New collector with empty history.
    pub fn new() -> Self {
        Self {
            previous_cpu: Vec::new(),
            previous_net: HashMap::new(),
            previous_time: None,
            previous_processes: HashMap::new(),
            previous_process_time: None,
        }
    }

    /// Read a snapshot.
    pub fn sample(&mut self, include_processes: bool) -> Result<SystemSnapshot, String> {
        let now = Instant::now();
        let elapsed = self
            .previous_time
            .map(|previous| now.duration_since(previous).as_secs_f64())
            .unwrap_or(0.0);
        let stat_text = read_limited("/proc/stat", 1024 * 1024)?;
        let cpu_times = parse_proc_stat(&stat_text);
        if cpu_times.is_empty() {
            return Err("/proc/stat has no cpu lines".into());
        }
        let cpu = if self.previous_cpu.is_empty() {
            CpuSnapshot {
                total_percent: 0.0,
                per_core: vec![0.0; cpu_times.len().saturating_sub(1)],
            }
        } else {
            compute_cpu(&self.previous_cpu, &cpu_times)
        };
        self.previous_cpu = cpu_times;

        let memory = read_limited("/proc/meminfo", 256 * 1024)
            .map(|text| parse_meminfo(&text))
            .unwrap_or_default();
        let uptime_secs = read_trim("/proc/uptime")
            .and_then(|text| text.split_whitespace().next()?.parse::<f64>().ok())
            .unwrap_or(0.0);
        let loadavg = read_trim("/proc/loadavg")
            .map(|text| {
                let mut values = [0.0f64; 3];
                for (index, part) in text.split_whitespace().take(3).enumerate() {
                    values[index] = part.parse().unwrap_or(0.0);
                }
                values
            })
            .unwrap_or([0.0; 3]);

        let mut warnings = Vec::new();
        let disks = match read_limited("/proc/mounts", 1024 * 1024) {
            Ok(text) => disk_usage(&parse_mounts(&text)),
            Err(error) => {
                warnings.push(error);
                Vec::new()
            }
        };
        let raw_net = match read_limited("/proc/net/dev", 256 * 1024) {
            Ok(text) => parse_net_dev(&text),
            Err(error) => {
                warnings.push(error);
                Vec::new()
            }
        };
        let mut networks = Vec::new();
        for (name, rx, tx) in raw_net {
            let (rx_rate, tx_rate) = match self.previous_net.get(&name) {
                Some((prev_rx, prev_tx)) if elapsed > 0.0 => (
                    rx.saturating_sub(*prev_rx) as f64 / elapsed,
                    tx.saturating_sub(*prev_tx) as f64 / elapsed,
                ),
                _ => (0.0, 0.0),
            };
            self.previous_net.insert(name.clone(), (rx, tx));
            networks.push(NetInterface {
                name,
                rx_bytes: rx,
                tx_bytes: tx,
                rx_rate,
                tx_rate,
            });
        }
        networks.sort_by(|a, b| a.name.cmp(&b.name));
        self.previous_time = Some(now);

        let uid = current_uid();
        let processes = if include_processes {
            self.collect_processes(&mut warnings)
        } else {
            Vec::new()
        };
        let hardware = read_hardware();
        Ok(SystemSnapshot {
            cpu,
            memory,
            uptime_secs,
            loadavg,
            disks,
            networks,
            hardware,
            processes,
            current_uid: uid,
            sandboxed: is_sandboxed(),
            warnings,
        })
    }

    fn collect_processes(&mut self, warnings: &mut Vec<String>) -> Vec<ProcessInfo> {
        let now = Instant::now();
        let elapsed = self
            .previous_process_time
            .map(|previous| now.duration_since(previous).as_secs_f64())
            .unwrap_or(0.0);
        let mut processes = Vec::new();
        let mut next_previous = HashMap::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            warnings.push("cannot read /proc".into());
            return processes;
        };
        let mut unreadable = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(pid) = name.to_str().and_then(|text| text.parse::<u32>().ok()) else {
                continue;
            };
            if processes.len() >= 5000 {
                warnings.push("process list stopped at 5000 entries".into());
                break;
            }
            let stat_path = format!("/proc/{pid}/stat");
            let Some(stat) = read_limited(&stat_path, 32 * 1024).ok() else {
                unreadable += 1;
                continue;
            };
            let Some((comm, state, utime, stime, starttime, rss_pages)) =
                parse_proc_stat_line(&stat)
            else {
                continue;
            };
            let uid = {
                use std::os::unix::fs::MetadataExt;
                std::fs::metadata(entry.path())
                    .map(|meta| meta.uid())
                    .unwrap_or(0)
            };
            let command = read_limited(&format!("/proc/{pid}/cmdline"), 4096)
                .map(|text| {
                    let joined = text.replace('\0', " ");
                    let trimmed = joined.trim().to_string();
                    let mut clipped: String = trimmed.chars().take(300).collect();
                    if trimmed.chars().count() > 300 {
                        clipped.push_str("...");
                    }
                    clipped
                })
                .unwrap_or_default();
            let ticks = utime.saturating_add(stime);
            let cpu_percent = match self.previous_processes.get(&pid) {
                Some(previous) if previous.starttime == starttime && elapsed > 0.0 => {
                    let delta = ticks.saturating_sub(previous.ticks) as f64;
                    // Linux USER_HZ is 100 ticks per second.
                    (delta / (elapsed * 100.0) * 100.0).max(0.0)
                }
                _ => 0.0,
            };
            next_previous.insert(pid, PrevProcess { starttime, ticks });
            processes.push(ProcessInfo {
                pid,
                name: comm,
                uid,
                state,
                cpu_percent,
                rss_kb: rss_pages.saturating_mul(4),
                command,
            });
        }
        if unreadable > 0 {
            warnings.push(format!(
                "{unreadable} process entries could not be read (permission or exit)"
            ));
        }
        self.previous_processes = next_previous;
        self.previous_process_time = Some(now);
        processes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{ProcessSort, filter_processes, sort_processes};

    #[test]
    fn parses_cpu_stat_and_percentages() {
        let text = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 1\n";
        let times = parse_proc_stat(text);
        assert_eq!(times.len(), 3);
        assert_eq!(times[0].total(), 1000);
        let current = parse_proc_stat(
            "cpu  150 0 150 1100 0 0 0 0 0 0\ncpu0 100 0 100 500 0 0 0 0 0 0\ncpu1 50 0 50 600 0 0 0 0 0 0\n",
        );
        let snapshot = compute_cpu(&times, &current);
        assert!((snapshot.total_percent - 25.0).abs() < 0.01);
        assert_eq!(snapshot.per_core.len(), 2);
        assert!((snapshot.per_core[0] - 50.0).abs() < 0.01);
        assert!((snapshot.per_core[1] - 0.0).abs() < 0.01);
        assert_eq!(times[0].percent_since(times[0]), 0.0);
    }

    #[test]
    fn parses_meminfo_and_swap_percent() {
        let text = "MemTotal:       16000000 kB\nMemFree:         2000000 kB\nMemAvailable:    8000000 kB\nBuffers:          500000 kB\nCached:          3000000 kB\nSwapTotal:       4000000 kB\nSwapFree:        1000000 kB\n";
        let info = parse_meminfo(text);
        assert_eq!(info.total_kb, 16_000_000);
        assert_eq!(info.available_kb, 8_000_000);
        assert_eq!(info.buffers_kb, 500_000);
        assert_eq!(info.cached_kb, 3_000_000);
        assert!((info.used_percent() - 50.0).abs() < 0.01);
        assert!((info.swap_percent() - 75.0).abs() < 0.01);
        assert_eq!(MemoryInfo::default().used_percent(), 0.0);
    }

    #[test]
    fn parses_mounts_and_network_dev() {
        let mounts = "/dev/sda1 / ext4 rw,relatime 0 0\nproc /proc proc rw 0 0\ntmpfs /run tmpfs rw 0 0\n/dev/sdb1 /media/My\\040Disk vfat rw 0 0\n";
        let parsed = parse_mounts(mounts);
        assert_eq!(
            parsed,
            vec![
                ("/dev/sda1".into(), "/".into(), "ext4".into()),
                ("/dev/sdb1".into(), "/media/My Disk".into(), "vfat".into()),
            ]
        );
        let disks = disk_usage(&parsed);
        assert!(disks.iter().any(|disk| disk.mount_point == "/"));
        assert!(disks.iter().all(|disk| disk.total_bytes > 0));
        let dev = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 1000 10 0 0 0 0 0 0 2000 20 0 0 0 0 0 0\n  eth0: 5000 5 0 0 0 0 0 0 6000 6 0 0 0 0 0 0\n";
        let net = parse_net_dev(dev);
        assert_eq!(
            net,
            vec![("lo".into(), 1000, 2000), ("eth0".into(), 5000, 6000)]
        );
    }

    #[test]
    fn process_stat_line_and_list_helpers() {
        let line = "1234 (my (odd) proc) S 1 1234 1234 0 -1 4194304 100 0 0 0 10 5 0 0 20 0 1 0 9999 123456 50 0";
        let (name, state, utime, stime, starttime, rss) = parse_proc_stat_line(line).unwrap();
        assert_eq!(name, "my (odd) proc");
        assert_eq!(state, 'S');
        assert_eq!((utime, stime, starttime, rss), (10, 5, 9999, 50));
        assert!(parse_proc_stat_line("broken").is_none());
        let mut list = vec![
            ProcessInfo {
                pid: 2,
                name: "beta".into(),
                uid: 1000,
                state: 'S',
                cpu_percent: 1.5,
                rss_kb: 100,
                command: "beta --flag".into(),
            },
            ProcessInfo {
                pid: 1,
                name: "alpha".into(),
                uid: 0,
                state: 'S',
                cpu_percent: 5.0,
                rss_kb: 400,
                command: "alpha".into(),
            },
        ];
        sort_processes(&mut list, ProcessSort::Cpu, true);
        assert_eq!(list[0].pid, 1);
        sort_processes(&mut list, ProcessSort::Pid, false);
        assert_eq!(list[0].pid, 1);
        sort_processes(&mut list, ProcessSort::Memory, true);
        assert_eq!(list[0].pid, 1);
        sort_processes(&mut list, ProcessSort::Name, false);
        assert_eq!(list[0].pid, 1);
        assert_eq!(filter_processes(&list, "BETA").len(), 1);
        assert_eq!(filter_processes(&list, "flag").len(), 1);
        assert_eq!(filter_processes(&list, "").len(), 2);
    }

    #[test]
    fn live_snapshot_reads_real_system() {
        let mut collector = Collector::new();
        let snapshot = collector.sample(true).unwrap();
        assert!(snapshot.memory.total_kb > 0);
        assert!(snapshot.hardware.cpu_count >= 1);
        assert!(!snapshot.hardware.cpu_model.is_empty());
        assert!(
            snapshot
                .processes
                .iter()
                .any(|process| process.pid == std::process::id())
        );
        let snapshot2 = collector.sample(true).unwrap();
        assert!(snapshot2.cpu.total_percent >= 0.0 && snapshot2.cpu.total_percent <= 100.0);
        assert_eq!(snapshot2.hardware.hostname, snapshot.hardware.hostname);
    }
}
