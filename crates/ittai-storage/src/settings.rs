//! TOML settings with serde defaults and atomic saves.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use ittai_core::theme::ThemeMode;

use crate::StorageError;

/// What the dashboard does when its window is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DashboardCloseBehavior {
    /// Close the dashboard process.
    #[default]
    Quit,
    /// Hide the dashboard window and stay in the background.
    Hide,
}

impl DashboardCloseBehavior {
    /// Stable setting value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::Hide => "hide",
        }
    }

    /// Human-readable label. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
            Self::Hide => "Hide to background",
        }
    }
}

/// Dashboard settings stored under `[dashboard]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DashboardSettings {
    /// `dashboard.close_behavior`: quit or hide.
    pub close_behavior: DashboardCloseBehavior,
}

/// One stored shortcut binding: method, binding, created entry and whether
/// verification succeeded.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutBinding {
    /// Stable method name: portal, gnome, cinnamon, mate, kde, xfce, x11, sway,
    /// hyprland or i3. Empty means not set.
    pub method: String,
    /// Canonical binding, for example `Ctrl+Alt+Space`.
    pub binding: String,
    /// Created entry id or path. Removal touches only this entry.
    pub entry_id: String,
    /// True only after the daemon received the real toggle signal.
    pub verified: bool,
}

/// Shortcut bindings stored under `[shortcut]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutSettings {
    /// Shortcut that shows or hides the launcher.
    pub launcher: ShortcutBinding,
    /// Optional second shortcut that opens the dashboard.
    pub dashboard: ShortcutBinding,
}

/// Search and index settings stored under `[search]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    /// Include tools in launcher results.
    pub tools: bool,
    /// Include desktop apps in launcher results.
    pub apps: bool,
    /// Include settings panels in launcher results.
    pub settings: bool,
    /// Include indexed files in launcher results.
    pub files: bool,
    /// Include instant answers (math, units, time zones, lock, sleep).
    pub answers: bool,
    /// Folders to index. Empty means the default user folders then home.
    pub include_folders: Vec<PathBuf>,
    /// Folders to skip while indexing.
    pub exclude_folders: Vec<PathBuf>,
    /// Folders whose text content is indexed for content search. Empty means
    /// no content indexing.
    pub content_folders: Vec<PathBuf>,
    /// Maximum file size in bytes for content indexing.
    pub content_max_bytes: u64,
    /// Pause background indexing.
    pub paused: bool,
    /// Skip background indexing while on battery.
    pub pause_on_battery: bool,
    /// Maximum CPU pressure in percent (0..=100) before the indexer waits.
    pub max_cpu_percent: u8,
    /// Indexer worker threads.
    pub max_threads: u8,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            tools: true,
            apps: true,
            settings: true,
            files: true,
            answers: true,
            include_folders: Vec::new(),
            exclude_folders: Vec::new(),
            content_folders: Vec::new(),
            content_max_bytes: 256 * 1024,
            paused: false,
            pause_on_battery: true,
            max_cpu_percent: 50,
            max_threads: 1,
        }
    }
}

/// User settings stored in `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Light, dark or system theme.
    pub theme: ThemeMode,
    /// User preference to turn off all non-essential motion.
    pub reduce_motion: bool,
    /// Dashboard window closing behavior.
    pub dashboard: DashboardSettings,
    /// Global shortcut bindings.
    pub shortcut: ShortcutSettings,
    /// Search and index settings.
    pub search: SearchSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            reduce_motion: false,
            dashboard: DashboardSettings::default(),
            shortcut: ShortcutSettings::default(),
            search: SearchSettings::default(),
        }
    }
}

/// Reads and writes `settings.toml`.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    /// Create a store for a settings file path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The file path used by this store.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load settings. A missing file returns the defaults.
    pub fn load(&self) -> Result<Settings, StorageError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => toml::from_str(&text).map_err(|error| StorageError::SettingsParse {
                path: self.path.clone(),
                message: error.to_string(),
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(error) => Err(StorageError::Io {
                path: self.path.clone(),
                source: error,
            }),
        }
    }

    /// Save settings atomically: write a temp file in the same directory, then rename.
    pub fn save(&self, settings: &Settings) -> Result<(), StorageError> {
        let text = toml::to_string_pretty(settings)
            .map_err(|error| StorageError::SettingsSerialize(error.to_string()))?;
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|source| StorageError::Io {
            path: parent.to_path_buf(),
            source,
        })?;

        let temp = temp_path(&self.path);
        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(source) = write_result {
            let _ = fs::remove_file(&temp);
            return Err(StorageError::Io { path: temp, source });
        }

        fs::rename(&temp, &self.path).map_err(|source| {
            let _ = fs::remove_file(&temp);
            StorageError::Io {
                path: self.path.clone(),
                source,
            }
        })
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings.toml".to_string());
    path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ittai-storage-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = temp_dir("defaults");
        let store = SettingsStore::new(dir.join("settings.toml"));
        let settings = store.load().unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.theme, ThemeMode::System);
        assert!(!settings.reduce_motion);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = temp_dir("roundtrip");
        let store = SettingsStore::new(dir.join("nested/settings.toml"));
        let settings = Settings {
            theme: ThemeMode::Dark,
            reduce_motion: true,
            dashboard: DashboardSettings {
                close_behavior: DashboardCloseBehavior::Hide,
            },
            shortcut: ShortcutSettings::default(),
            search: SearchSettings::default(),
        };
        store.save(&settings).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("theme = \"dark\""));
        assert!(text.contains("reduce_motion = true"));
        assert!(text.contains("close_behavior = \"hide\""));
        assert_eq!(store.load().unwrap(), settings);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn partial_file_uses_defaults_for_missing_keys() {
        let dir = temp_dir("partial");
        let path = dir.join("settings.toml");
        fs::write(&path, "theme = \"light\"\n").unwrap();
        let settings = SettingsStore::new(path).load().unwrap();
        assert_eq!(settings.theme, ThemeMode::Light);
        assert!(!settings.reduce_motion);
        assert_eq!(
            settings.dashboard.close_behavior,
            DashboardCloseBehavior::Quit
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_glass_and_accent_keys_are_ignored() {
        let dir = temp_dir("legacy");
        let path = dir.join("settings.toml");
        fs::write(
            &path,
            "theme = \"dark\"\naccent = \"cyan\"\nglass = \"translucent\"\n",
        )
        .unwrap();
        let settings = SettingsStore::new(path).load().unwrap();
        assert_eq!(settings.theme, ThemeMode::Dark);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_toml_is_an_error() {
        let dir = temp_dir("invalid");
        let path = dir.join("settings.toml");
        fs::write(&path, "theme = [not valid\n").unwrap();
        let error = SettingsStore::new(&path).load().unwrap_err();
        assert!(matches!(error, StorageError::SettingsParse { .. }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unknown_theme_value_is_an_error() {
        let dir = temp_dir("bad-value");
        let path = dir.join("settings.toml");
        fs::write(&path, "theme = \"sepia\"\n").unwrap();
        let error = SettingsStore::new(&path).load().unwrap_err();
        assert!(matches!(error, StorageError::SettingsParse { .. }));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_overwrites_previous_file() {
        let dir = temp_dir("overwrite");
        let store = SettingsStore::new(dir.join("settings.toml"));
        let mut settings = Settings::default();
        store.save(&settings).unwrap();
        settings.theme = ThemeMode::Light;
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap().theme, ThemeMode::Light);
        fs::remove_dir_all(dir).unwrap();
    }
}
