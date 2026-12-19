//! Pomodoro logic: phase transitions, timer state file, headless timer
//! transition rules, SQLite daily focus statistics and headless JSON.
//! GUI-free; the pack runs the timer process and notifications.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use ittai_storage::Paths;
use jiff::civil::Date;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Default focus length in minutes.
pub const DEFAULT_WORK_MINUTES: u32 = 25;
/// Default short break in minutes.
pub const DEFAULT_SHORT_MINUTES: u32 = 5;
/// Default long break in minutes.
pub const DEFAULT_LONG_MINUTES: u32 = 15;
/// Default number of focus phases before a long break.
pub const DEFAULT_LONG_EVERY: u32 = 4;
/// Duration limits in minutes.
pub const MIN_MINUTES: u32 = 1;
/// Upper limit for any duration in minutes.
pub const MAX_MINUTES: u32 = 180;
/// Days shown in the statistics chart.
pub const STATS_DAYS: u32 = 7;

/// Custom Pomodoro durations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PomodoroConfig {
    /// Focus minutes.
    pub work_minutes: u32,
    /// Short break minutes.
    pub short_break_minutes: u32,
    /// Long break minutes.
    pub long_break_minutes: u32,
    /// Focus phases before a long break.
    pub long_break_every: u32,
}

impl Default for PomodoroConfig {
    fn default() -> Self {
        Self {
            work_minutes: DEFAULT_WORK_MINUTES,
            short_break_minutes: DEFAULT_SHORT_MINUTES,
            long_break_minutes: DEFAULT_LONG_MINUTES,
            long_break_every: DEFAULT_LONG_EVERY,
        }
    }
}

impl PomodoroConfig {
    /// Clamp values to safe ranges, falling back to defaults when zero.
    pub fn sanitized(self) -> Self {
        let clamp = |value: u32, default: u32| -> u32 {
            if value == 0 {
                default
            } else {
                value.clamp(MIN_MINUTES, MAX_MINUTES)
            }
        };
        Self {
            work_minutes: clamp(self.work_minutes, DEFAULT_WORK_MINUTES),
            short_break_minutes: clamp(self.short_break_minutes, DEFAULT_SHORT_MINUTES),
            long_break_minutes: clamp(self.long_break_minutes, DEFAULT_LONG_MINUTES),
            long_break_every: self.long_break_every.clamp(1, 12),
        }
    }
}

/// Timer phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// Focus work.
    Work,
    /// Short break.
    ShortBreak,
    /// Long break after several focus phases.
    LongBreak,
}

impl Phase {
    /// Stable id.
    pub fn id(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::ShortBreak => "short-break",
            Self::LongBreak => "long-break",
        }
    }

    /// Display label. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::Work => "Focus",
            Self::ShortBreak => "Short break",
            Self::LongBreak => "Long break",
        }
    }

    /// True for break phases.
    pub fn is_break(self) -> bool {
        !matches!(self, Self::Work)
    }
}

/// Running timer state saved to disk. The timer process reads only this file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerState {
    /// Current phase.
    pub phase: Phase,
    /// Phase length in seconds.
    pub duration_secs: u32,
    /// Unix time in milliseconds when the phase ends.
    pub end_unix_ms: i64,
    /// True while the countdown is running.
    pub running: bool,
    /// Focus phases completed in the current long-break cycle.
    pub completed_works: u32,
    /// Focus minutes for statistics when this phase completes.
    pub work_minutes: u32,
}

/// Current unix time in milliseconds.
pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Duration of a phase in seconds.
pub fn phase_secs(phase: Phase, config: &PomodoroConfig) -> u32 {
    let config = config.sanitized();
    match phase {
        Phase::Work => config.work_minutes * 60,
        Phase::ShortBreak => config.short_break_minutes * 60,
        Phase::LongBreak => config.long_break_minutes * 60,
    }
}

/// Start a timed phase at `now_ms`.
pub fn start_phase(
    phase: Phase,
    completed_works: u32,
    config: &PomodoroConfig,
    now_ms: i64,
) -> TimerState {
    let config = config.sanitized();
    let duration_secs = phase_secs(phase, &config);
    TimerState {
        phase,
        duration_secs,
        end_unix_ms: now_ms + i64::from(duration_secs) * 1000,
        running: true,
        completed_works,
        work_minutes: config.work_minutes,
    }
}

/// Remaining seconds, rounded up so the display does not show 00:00 early.
pub fn remaining_secs(state: &TimerState, now_ms: i64) -> u32 {
    if !state.running {
        return 0;
    }
    let millis = state.end_unix_ms.saturating_sub(now_ms);
    if millis <= 0 {
        0
    } else {
        ((millis + 999) / 1000) as u32
    }
}

/// Progress from 0.0 to 1.0.
pub fn progress(state: &TimerState, now_ms: i64) -> f32 {
    if state.duration_secs == 0 {
        return 0.0;
    }
    let remaining = remaining_secs(state, now_ms);
    (1.0 - remaining as f32 / state.duration_secs as f32).clamp(0.0, 1.0)
}

/// Format remaining seconds as `MM:SS` or `H:MM:SS`.
pub fn format_remaining(secs: u32) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Result of a phase reaching zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseComplete {
    /// Next running state, or None when the session ends after a break.
    pub next: Option<TimerState>,
    /// Focus minutes to record in statistics (zero for breaks).
    pub record_work_minutes: u32,
    /// Notification title.
    pub notification_title: String,
    /// Notification body.
    pub notification_body: String,
}

/// Advance after the current phase ends at `now_ms`.
pub fn complete_phase(state: &TimerState, config: &PomodoroConfig, now_ms: i64) -> PhaseComplete {
    let config = config.sanitized();
    match state.phase {
        Phase::Work => {
            let completed = state.completed_works.saturating_add(1);
            let next_phase = if completed >= config.long_break_every {
                Phase::LongBreak
            } else {
                Phase::ShortBreak
            };
            let next = start_phase(next_phase, completed, &config, now_ms);
            let body = if next_phase == Phase::LongBreak {
                "Focus finished. Take a long break.".to_string()
            } else {
                "Focus finished. Take a short break.".to_string()
            };
            PhaseComplete {
                next: Some(next),
                record_work_minutes: state.work_minutes,
                notification_title: "Pomodoro: focus finished".to_string(),
                notification_body: body,
            }
        }
        Phase::ShortBreak | Phase::LongBreak => PhaseComplete {
            next: None,
            record_work_minutes: 0,
            notification_title: "Pomodoro: break finished".to_string(),
            notification_body: "Ready for the next focus session.".to_string(),
        },
    }
}

/// Directory for the timer state file and lock file.
pub fn state_dir() -> Result<PathBuf, String> {
    Paths::from_env()
        .map(|paths| paths.state_dir.join("pomodoro"))
        .map_err(|error| format!("cannot locate state directory: {error}"))
}

/// Default statistics database path.
pub fn stats_db_path() -> Result<PathBuf, String> {
    Paths::from_env()
        .map(|paths| paths.data_dir.join("pomodoro").join("stats.db"))
        .map_err(|error| format!("cannot locate data directory: {error}"))
}

fn state_file(dir: &Path) -> PathBuf {
    dir.join("state.json")
}

fn pid_file(dir: &Path) -> PathBuf {
    dir.join("daemon.pid")
}

fn atomic_write(path: &Path, text: &str) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| format!("cannot create directory: {error}"))?;
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temp, text).map_err(|error| format!("cannot write state: {error}"))?;
    std::fs::rename(&temp, path).map_err(|error| format!("cannot save state: {error}"))
}

/// Save the timer state atomically.
pub fn save_state(dir: &Path, state: &TimerState) -> Result<(), String> {
    let text = serde_json::to_string_pretty(state).map_err(|error| error.to_string())?;
    atomic_write(&state_file(dir), &text)
}

/// Load the timer state, or None when missing or invalid.
pub fn load_state(dir: &Path) -> Option<TimerState> {
    let text = std::fs::read_to_string(state_file(dir)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Remove the timer state file.
pub fn clear_state(dir: &Path) {
    let _ = std::fs::remove_file(state_file(dir));
}

/// Write the timer process id.
pub fn write_pid(dir: &Path, pid: u32) -> Result<(), String> {
    atomic_write(&pid_file(dir), &pid.to_string())
}

/// Read the timer process id if present and alive.
pub fn daemon_pid(dir: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(pid_file(dir)).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    if pid > 0 && Path::new(&format!("/proc/{pid}")).exists() {
        Some(pid)
    } else {
        None
    }
}

/// Remove the timer process id file.
pub fn clear_pid(dir: &Path) {
    let _ = std::fs::remove_file(pid_file(dir));
}

/// Local date in the system time zone for a unix time in milliseconds.
pub fn local_date(now_ms: i64) -> Result<Date, String> {
    let timestamp = jiff::Timestamp::from_millisecond(now_ms).map_err(|error| error.to_string())?;
    Ok(timestamp
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date())
}

/// Format a date as `YYYY-MM-DD`.
pub fn date_string(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// One day of focus statistics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayTotal {
    /// Local date `YYYY-MM-DD`.
    pub day: String,
    /// Completed focus sessions.
    pub sessions: u32,
    /// Focused minutes.
    pub minutes: u32,
}

/// SQLite store for completed focus sessions.
pub struct PomodoroStore {
    connection: Connection,
}

impl PomodoroStore {
    /// Open or create the statistics database.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let connection = Connection::open(path)
            .map_err(|error| format!("cannot open stats database: {error}"))?;
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = FULL;
                 CREATE TABLE IF NOT EXISTS focus_sessions (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     day TEXT NOT NULL,
                     completed_unix INTEGER NOT NULL,
                     minutes INTEGER NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS focus_sessions_day ON focus_sessions(day);",
            )
            .map_err(|error| format!("cannot prepare stats database: {error}"))?;
        Ok(Self { connection })
    }

    /// Record one completed focus session.
    pub fn record_work(&self, day: &str, minutes: u32, completed_unix: i64) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO focus_sessions (day, completed_unix, minutes) VALUES (?1, ?2, ?3)",
                params![day, completed_unix, i64::from(minutes)],
            )
            .map_err(|error| format!("cannot record focus session: {error}"))?;
        Ok(())
    }

    /// Totals for `days` days ending at `end_day`, in ascending date order.
    /// Days without sessions are included with zeros.
    pub fn totals(&self, end_day: Date, days: u32) -> Result<Vec<DayTotal>, String> {
        let days = days.clamp(1, 366);
        let mut dates = Vec::with_capacity(days as usize);
        let mut date = end_day;
        for _ in 0..days {
            dates.push(date);
            match date.yesterday() {
                Ok(previous) => date = previous,
                Err(_) => break,
            }
        }
        dates.reverse();
        let mut totals = Vec::with_capacity(dates.len());
        for date in dates {
            let day = date_string(date);
            let (sessions, minutes): (i64, i64) = self
                .connection
                .query_row(
                    "SELECT COUNT(*), COALESCE(SUM(minutes), 0) FROM focus_sessions WHERE day = ?1",
                    params![day],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(|error| format!("cannot read stats: {error}"))?;
            totals.push(DayTotal {
                day,
                sessions: sessions as u32,
                minutes: minutes as u32,
            });
        }
        Ok(totals)
    }
}

/// Tool spec for Pomodoro.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "pomodoro".into(),
        name: "Pomodoro".into(),
        short_description: "Focus timer with breaks and daily stats".into(),
        long_description: "Work and break timer with custom durations. A headless timer process keeps the session running after the window closes and sends notifications. Daily focus statistics are stored in SQLite and shown in a native chart.".into(),
        category: ToolCategory::System,
        keywords: vec![
            "pomodoro".into(),
            "timer".into(),
            "focus".into(),
            "break".into(),
            "productivity".into(),
        ],
        icon: "timer".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-essentials".into(),
            args: vec!["run".into(), "pomodoro".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless `--json` mode: reports config and daily focus totals.
/// Flags: `--work=N`, `--short=N`, `--long=N`, `--every=N`, `--days=N`,
/// `--db=<path>`.
pub fn run_headless(_stdin: &str, flags: &[String]) -> Result<JsonValue, String> {
    let mut config = PomodoroConfig::default();
    let mut days = STATS_DAYS;
    let mut db_path = stats_db_path()?;
    for flag in flags {
        if let Some(value) = flag.strip_prefix("--work=") {
            config.work_minutes = value
                .parse()
                .map_err(|_| "--work must be a number".to_string())?;
        } else if let Some(value) = flag.strip_prefix("--short=") {
            config.short_break_minutes = value
                .parse()
                .map_err(|_| "--short must be a number".to_string())?;
        } else if let Some(value) = flag.strip_prefix("--long=") {
            config.long_break_minutes = value
                .parse()
                .map_err(|_| "--long must be a number".to_string())?;
        } else if let Some(value) = flag.strip_prefix("--every=") {
            config.long_break_every = value
                .parse()
                .map_err(|_| "--every must be a number".to_string())?;
        } else if let Some(value) = flag.strip_prefix("--days=") {
            days = value
                .parse()
                .map_err(|_| "--days must be a number".to_string())?;
        } else if let Some(value) = flag.strip_prefix("--db=") {
            db_path = PathBuf::from(value);
        }
    }
    let config = config.sanitized();
    let today = local_date(now_unix_ms())?;
    let store = PomodoroStore::open(&db_path)?;
    let totals = store.totals(today, days)?;
    let total_minutes: u32 = totals.iter().map(|day| day.minutes).sum();
    let total_sessions: u32 = totals.iter().map(|day| day.sessions).sum();
    Ok(json!({
        "tool": "pomodoro",
        "config": config,
        "today": date_string(today),
        "days": totals,
        "total_minutes": total_minutes,
        "total_sessions": total_sessions,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("ittai-pomodoro-test-{}-{name}", std::process::id()))
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "pomodoro");
        assert_eq!(spec.icon, "timer");
    }

    #[test]
    fn config_sanitizes_and_phase_durations_match() {
        let config = PomodoroConfig {
            work_minutes: 0,
            short_break_minutes: 500,
            long_break_minutes: 20,
            long_break_every: 0,
        }
        .sanitized();
        assert_eq!(config.work_minutes, DEFAULT_WORK_MINUTES);
        assert_eq!(config.short_break_minutes, MAX_MINUTES);
        assert_eq!(config.long_break_minutes, 20);
        assert_eq!(config.long_break_every, 1);
        let default = PomodoroConfig::default();
        assert_eq!(phase_secs(Phase::Work, &default), 25 * 60);
        assert_eq!(phase_secs(Phase::ShortBreak, &default), 5 * 60);
        assert_eq!(phase_secs(Phase::LongBreak, &default), 15 * 60);
    }

    #[test]
    fn remaining_progress_and_formatting() {
        let config = PomodoroConfig::default();
        let state = start_phase(Phase::Work, 0, &config, 1_000_000);
        assert_eq!(state.duration_secs, 1500);
        assert_eq!(remaining_secs(&state, 1_000_000), 1500);
        assert_eq!(remaining_secs(&state, 1_001_000), 1499);
        assert_eq!(remaining_secs(&state, 1_001_001), 1499);
        assert_eq!(remaining_secs(&state, 1_000_000 + 1500 * 1000), 0);
        assert_eq!(remaining_secs(&state, 9_999_999), 0);
        assert!((progress(&state, 1_000_000) - 0.0).abs() < 0.001);
        assert!((progress(&state, 1_000_000 + 750 * 1000) - 0.5).abs() < 0.01);
        assert!((progress(&state, 9_999_999) - 1.0).abs() < 0.001);
        assert_eq!(format_remaining(1500), "25:00");
        assert_eq!(format_remaining(59), "00:59");
        assert_eq!(format_remaining(3661), "1:01:01");
        let stopped = TimerState {
            running: false,
            ..state
        };
        assert_eq!(remaining_secs(&stopped, 1_000_000), 0);
    }

    #[test]
    fn phase_sequence_uses_short_and_long_breaks_and_ends_session() {
        let config = PomodoroConfig {
            work_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            long_break_every: 2,
        };
        let mut now = 10_000_000i64;
        let work = start_phase(Phase::Work, 0, &config, now);
        // First work phase: completed_works starts at 1 -> short break.
        let first = complete_phase(&work, &config, now + 1500 * 1000);
        assert_eq!(first.record_work_minutes, 25);
        let short = first.next.unwrap();
        assert_eq!(short.phase, Phase::ShortBreak);
        assert_eq!(short.completed_works, 1);
        assert_eq!(short.duration_secs, 5 * 60);
        assert!(first.notification_title.contains("focus finished"));
        // Break finish ends the session.
        now = short.end_unix_ms;
        let break_done = complete_phase(&short, &config, now);
        assert!(break_done.next.is_none());
        assert_eq!(break_done.record_work_minutes, 0);
        assert!(break_done.notification_title.contains("break finished"));
        // Second work phase: completed_works reaches 2 -> long break.
        let work2 = start_phase(Phase::Work, 1, &config, now);
        let second = complete_phase(&work2, &config, now + 1500 * 1000);
        let long = second.next.unwrap();
        assert_eq!(long.phase, Phase::LongBreak);
        assert_eq!(long.duration_secs, 15 * 60);
        assert!(second.notification_body.contains("long break"));
    }

    #[test]
    fn state_file_roundtrip_and_pid_helpers() {
        let dir = temp_dir("state");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_state(&dir).is_none());
        let config = PomodoroConfig::default();
        let state = start_phase(Phase::Work, 2, &config, 42_000);
        save_state(&dir, &state).unwrap();
        assert_eq!(load_state(&dir), Some(state));
        write_pid(&dir, std::process::id()).unwrap();
        assert_eq!(daemon_pid(&dir), Some(std::process::id()));
        clear_state(&dir);
        assert!(load_state(&dir).is_none());
        clear_pid(&dir);
        assert!(daemon_pid(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stats_store_records_sessions_and_fills_missing_days() {
        let dir = temp_dir("stats");
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("stats.db");
        let store = PomodoroStore::open(&path).unwrap();
        let today = Date::new(2026, 12, 19).unwrap();
        store.record_work("2026-12-19", 25, 1).unwrap();
        store.record_work("2026-12-19", 25, 2).unwrap();
        store.record_work("2026-12-17", 30, 3).unwrap();
        store.record_work("2026-12-10", 50, 4).unwrap();
        let totals = store.totals(today, 7).unwrap();
        assert_eq!(totals.len(), 7);
        assert_eq!(totals[0].day, "2026-12-13");
        assert_eq!(totals[6].day, "2026-12-19");
        assert_eq!(totals[6].sessions, 2);
        assert_eq!(totals[6].minutes, 50);
        assert_eq!(totals[4].day, "2026-12-17");
        assert_eq!(totals[4].minutes, 30);
        assert_eq!(totals[0].minutes, 0);
        // Data persists across reopen.
        drop(store);
        let store = PomodoroStore::open(&path).unwrap();
        assert_eq!(store.totals(today, 7).unwrap()[6].minutes, 50);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_json_reports_config_and_totals() {
        let dir = temp_dir("headless");
        let _ = std::fs::remove_dir_all(&dir);
        let db = dir.join("stats.db");
        let db_flag = format!("--db={}", db.display());
        let value = run_headless(
            "",
            &[
                db_flag.clone(),
                "--work=30".into(),
                "--short=6".into(),
                "--long=20".into(),
                "--every=3".into(),
                "--days=4".into(),
            ],
        )
        .unwrap();
        assert_eq!(value["tool"], "pomodoro");
        assert_eq!(value["config"]["work_minutes"], 30);
        assert_eq!(value["config"]["long_break_every"], 3);
        assert_eq!(value["days"].as_array().unwrap().len(), 4);
        assert_eq!(value["total_minutes"], 0);
        assert!(run_headless("", &["--work=abc".into()]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
