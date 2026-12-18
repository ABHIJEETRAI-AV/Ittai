//! Local storage for ittai: XDG paths, TOML settings and a SQLite helper.

pub mod database;
pub mod logging;
pub mod paths;
pub mod settings;

pub use database::{Database, MIGRATIONS, Migration};
pub use ittai_core::search::ToolUsage;
pub use logging::{DEFAULT_MAX_BYTES, LogLevel, Logger};
pub use paths::Paths;
pub use settings::{
    AccentColor, DashboardCloseBehavior, DashboardSettings, GlassMode, LauncherMode,
    LauncherSettings, Settings, SettingsStore, ThemeMode,
};

use std::fmt;
use std::io;
use std::path::PathBuf;

/// Errors from local storage operations.
#[derive(Debug)]
pub enum StorageError {
    /// No `HOME` is set and an XDG directory variable is missing.
    MissingHome,
    /// A file system operation failed.
    Io {
        /// The path involved in the operation.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// The settings file is not valid TOML or has invalid values.
    SettingsParse {
        /// The file that failed to parse.
        path: PathBuf,
        /// The parser message.
        message: String,
    },
    /// Settings could not be serialized to TOML.
    SettingsSerialize(String),
    /// A SQLite operation failed.
    Database(rusqlite::Error),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHome => write!(f, "HOME is not set and no XDG directory is set"),
            Self::Io { path, source } => write!(f, "I/O error at {}: {source}", path.display()),
            Self::SettingsParse { path, message } => {
                write!(f, "invalid settings at {}: {message}", path.display())
            }
            Self::SettingsSerialize(message) => write!(f, "cannot write settings: {message}"),
            Self::Database(error) => write!(f, "database error: {error}"),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Database(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}
