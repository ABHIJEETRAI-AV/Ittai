//! TOML settings with serde defaults and atomic saves.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::StorageError;

/// Theme preference. `System` follows the desktop color scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    /// Follow the desktop light or dark preference.
    #[default]
    System,
    /// Always use the light palette.
    Light,
    /// Always use the dark palette.
    Dark,
}

/// Accent color used for controls and active states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccentColor {
    /// Brand indigo.
    #[default]
    Indigo,
    /// Violet.
    Violet,
    /// Electric blue.
    ElectricBlue,
    /// Cyan.
    Cyan,
    /// Warm amber.
    Amber,
}

/// How much translucency the glass surfaces use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GlassMode {
    /// Blur when GTK supports it, translucent otherwise, solid for high contrast.
    #[default]
    Auto,
    /// Translucent surfaces without backdrop blur.
    Translucent,
    /// Opaque surfaces.
    Solid,
}

/// User settings stored in `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Light, dark or system theme.
    pub theme: ThemeMode,
    /// Accent color.
    pub accent: AccentColor,
    /// Glass surface mode.
    pub glass: GlassMode,
    /// User preference to turn off all non-essential motion.
    pub reduce_motion: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            accent: AccentColor::Indigo,
            glass: GlassMode::Auto,
            reduce_motion: false,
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
        assert_eq!(settings.accent, AccentColor::Indigo);
        assert_eq!(settings.glass, GlassMode::Auto);
        assert!(!settings.reduce_motion);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = temp_dir("roundtrip");
        let store = SettingsStore::new(dir.join("nested/settings.toml"));
        let settings = Settings {
            theme: ThemeMode::Dark,
            accent: AccentColor::Cyan,
            glass: GlassMode::Translucent,
            reduce_motion: true,
        };
        store.save(&settings).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("theme = \"dark\""));
        assert!(text.contains("accent = \"cyan\""));
        assert!(text.contains("glass = \"translucent\""));
        assert!(text.contains("reduce_motion = true"));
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
        assert_eq!(settings.accent, AccentColor::Indigo);
        assert_eq!(settings.glass, GlassMode::Auto);
        assert!(!settings.reduce_motion);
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
