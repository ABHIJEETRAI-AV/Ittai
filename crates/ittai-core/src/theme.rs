//! Theme preference types shared by storage, UI and tools.

use serde::{Deserialize, Serialize};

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

impl ThemeMode {
    /// Human-readable name. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// The complete visual preference set used by the theme manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ThemeState {
    /// Light, dark or system theme.
    pub theme: ThemeMode,
    /// User preference to turn off all non-essential motion.
    pub reduce_motion: bool,
}
