//! XDG base directory resolution for ittai.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::StorageError;

/// The ittai directories under the XDG base directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// Configuration directory: `$XDG_CONFIG_HOME/ittai`.
    pub config_dir: PathBuf,
    /// Data directory: `$XDG_DATA_HOME/ittai`.
    pub data_dir: PathBuf,
    /// Cache directory: `$XDG_CACHE_HOME/ittai`.
    pub cache_dir: PathBuf,
    /// State directory: `$XDG_STATE_HOME/ittai`, used for logs.
    pub state_dir: PathBuf,
}

impl Paths {
    /// Resolve paths from the current process environment.
    pub fn from_env() -> Result<Self, StorageError> {
        Self::from_lookup(|name| std::env::var_os(name))
    }

    /// Resolve paths with a custom environment lookup. Used by tests.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, StorageError>
    where
        F: Fn(&str) -> Option<OsString>,
    {
        let home = lookup("HOME").filter(|value| !value.is_empty());
        let base = |var: &str, fallback: &str| -> Result<PathBuf, StorageError> {
            if let Some(value) = lookup(var).filter(|value| !value.is_empty()) {
                let path = PathBuf::from(value);
                if path.is_absolute() {
                    return Ok(path);
                }
            }
            let home = home.as_ref().ok_or(StorageError::MissingHome)?;
            Ok(PathBuf::from(home).join(fallback))
        };

        let app = ittai_core::constants::REPO_NAME;
        Ok(Self {
            config_dir: base("XDG_CONFIG_HOME", ".config")?.join(app),
            data_dir: base("XDG_DATA_HOME", ".local/share")?.join(app),
            cache_dir: base("XDG_CACHE_HOME", ".cache")?.join(app),
            state_dir: base("XDG_STATE_HOME", ".local/state")?.join(app),
        })
    }

    /// Path of the TOML settings file.
    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.toml")
    }

    /// Path of the SQLite database file.
    pub fn database_file(&self) -> PathBuf {
        self.data_dir.join("ittai.db")
    }

    /// Path of the rotating log file in the XDG state directory.
    pub fn log_file(&self) -> PathBuf {
        self.state_dir.join("ittai.log")
    }

    /// Directory of the file index (`$XDG_DATA_HOME/ittai/index`).
    pub fn index_dir(&self) -> PathBuf {
        self.data_dir.join("index")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn falls_back_to_home_dirs() {
        let paths = Paths::from_lookup(lookup_from(&[("HOME", "/home/ada")])).unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/home/ada/.config/ittai"));
        assert_eq!(
            paths.data_dir,
            PathBuf::from("/home/ada/.local/share/ittai")
        );
        assert_eq!(paths.cache_dir, PathBuf::from("/home/ada/.cache/ittai"));
        assert_eq!(
            paths.state_dir,
            PathBuf::from("/home/ada/.local/state/ittai")
        );
        assert_eq!(
            paths.log_file(),
            PathBuf::from("/home/ada/.local/state/ittai/ittai.log")
        );
        assert_eq!(
            paths.settings_file(),
            PathBuf::from("/home/ada/.config/ittai/settings.toml")
        );
        assert_eq!(
            paths.database_file(),
            PathBuf::from("/home/ada/.local/share/ittai/ittai.db")
        );
    }

    #[test]
    fn honors_xdg_variables() {
        let paths = Paths::from_lookup(lookup_from(&[
            ("HOME", "/home/ada"),
            ("XDG_CONFIG_HOME", "/tmp/cfg"),
            ("XDG_DATA_HOME", "/tmp/data"),
            ("XDG_CACHE_HOME", "/tmp/cache"),
            ("XDG_STATE_HOME", "/tmp/state"),
        ]))
        .unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/tmp/cfg/ittai"));
        assert_eq!(paths.data_dir, PathBuf::from("/tmp/data/ittai"));
        assert_eq!(paths.cache_dir, PathBuf::from("/tmp/cache/ittai"));
        assert_eq!(paths.state_dir, PathBuf::from("/tmp/state/ittai"));
    }

    #[test]
    fn ignores_relative_xdg_variables() {
        let paths = Paths::from_lookup(lookup_from(&[
            ("HOME", "/home/ada"),
            ("XDG_CONFIG_HOME", "relative/config"),
            ("XDG_STATE_HOME", "relative/state"),
        ]))
        .unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/home/ada/.config/ittai"));
        assert_eq!(
            paths.state_dir,
            PathBuf::from("/home/ada/.local/state/ittai")
        );
    }

    #[test]
    fn reports_missing_home() {
        let error = Paths::from_lookup(lookup_from(&[])).unwrap_err();
        assert!(matches!(error, StorageError::MissingHome));
    }
}
