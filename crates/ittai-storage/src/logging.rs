//! Tiny rotating file logger for ittai.
//!
//! Logs never contain clipboard contents, file contents or note text. Paths
//! are logged only at debug level. The log level comes from `ITTAI_LOG`
//! (`off`, `error`, `warn`, `info`, `debug`; default `info`). Rotation is
//! size-based and keeps one previous file (`ittai.log.1`).

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default maximum log file size before rotation.
pub const DEFAULT_MAX_BYTES: u64 = 128 * 1024;

/// Log severity, from least to most verbose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    /// Disable all logging.
    Off,
    /// Errors only.
    Error,
    /// Errors and warnings.
    Warn,
    /// Normal information; the default.
    Info,
    /// Debug details. Paths may appear only at this level.
    Debug,
}

impl LogLevel {
    /// Parse a level name. Case is ignored.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" => Some(Self::Off),
            "error" | "err" => Some(Self::Error),
            "warn" | "warning" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            _ => None,
        }
    }

    /// Canonical level name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

/// A small append-only logger with size-based rotation.
#[derive(Debug, Clone)]
pub struct Logger {
    path: PathBuf,
    level: LogLevel,
    max_bytes: u64,
}

impl Logger {
    /// Create a logger for one file.
    pub fn new(path: impl Into<PathBuf>, level: LogLevel, max_bytes: u64) -> Self {
        Self {
            path: path.into(),
            level,
            max_bytes: max_bytes.max(1),
        }
    }

    /// Create a logger using `ITTAI_LOG` from the current environment.
    pub fn from_env(path: impl Into<PathBuf>) -> Self {
        Self::from_lookup(path, |name| std::env::var(name).ok())
    }

    /// Create a logger using a custom environment lookup. Used by tests.
    pub fn from_lookup<F>(path: impl Into<PathBuf>, lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let level = lookup("ITTAI_LOG")
            .and_then(|value| LogLevel::parse(&value))
            .unwrap_or(LogLevel::Info);
        Self::new(path, level, DEFAULT_MAX_BYTES)
    }

    /// Configured log level.
    pub fn level(&self) -> LogLevel {
        self.level
    }

    /// Log file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write one message at the given level.
    pub fn log(&self, level: LogLevel, message: &str) {
        if level == LogLevel::Off || level > self.level {
            return;
        }
        let _ = self.write_line(level, message);
    }

    /// Log an error.
    pub fn error(&self, message: &str) {
        self.log(LogLevel::Error, message);
    }

    /// Log a warning.
    pub fn warn(&self, message: &str) {
        self.log(LogLevel::Warn, message);
    }

    /// Log an informational message.
    pub fn info(&self, message: &str) {
        self.log(LogLevel::Info, message);
    }

    /// Log a debug message. Paths are allowed only here.
    pub fn debug(&self, message: &str) {
        self.log(LogLevel::Debug, message);
    }

    fn write_line(&self, level: LogLevel, message: &str) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let single_line = message.replace(['\r', '\n'], " ");
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let line = format!("{timestamp} {:<5} {single_line}\n", level.as_str());
        let current_len = fs::metadata(&self.path).map(|meta| meta.len()).unwrap_or(0);
        if current_len > 0 && current_len.saturating_add(line.len() as u64) > self.max_bytes {
            self.rotate()?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())
    }

    fn rotate(&self) -> io::Result<()> {
        let backup = self.path.with_extension("log.1");
        if self.path.exists() {
            fs::rename(&self.path, &backup)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ittai-storage-log-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn parses_env_levels_and_defaults_to_info() {
        assert_eq!(LogLevel::parse("debug"), Some(LogLevel::Debug));
        assert_eq!(LogLevel::parse(" WARN "), Some(LogLevel::Warn));
        assert_eq!(LogLevel::parse("off"), Some(LogLevel::Off));
        assert_eq!(LogLevel::parse("nonsense"), None);

        let dir = temp_dir("level");
        let path = dir.join("ittai.log");
        let debug = Logger::from_lookup(&path, |name| {
            (name == "ITTAI_LOG").then(|| "debug".to_string())
        });
        assert_eq!(debug.level(), LogLevel::Debug);

        let default = Logger::from_lookup(&path, |_| None);
        assert_eq!(default.level(), LogLevel::Info);

        let invalid = Logger::from_lookup(&path, |name| {
            (name == "ITTAI_LOG").then(|| "loud".to_string())
        });
        assert_eq!(invalid.level(), LogLevel::Info);
    }

    #[test]
    fn writes_lines_filters_levels_and_rotates_by_size() {
        let dir = temp_dir("rotate");
        let path = dir.join("ittai.log");
        let logger = Logger::new(&path, LogLevel::Info, 90);

        logger.debug("hidden debug line");
        logger.info("first message");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("first message"));
        assert!(!text.contains("hidden debug line"));

        for index in 0..6 {
            logger.info(&format!("rotation message {index}"));
        }
        let backup = path.with_extension("log.1");
        assert!(backup.exists(), "backup log should exist after rotation");
        let current = fs::read_to_string(&path).unwrap();
        let previous = fs::read_to_string(&backup).unwrap();
        assert!(current.contains("rotation message 5"));
        assert!(current.len() <= 90);
        assert!(previous.contains("rotation message"));
        let _ = fs::remove_dir_all(&dir);
    }
}
