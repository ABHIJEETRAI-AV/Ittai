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

impl AccentColor {
    /// CSS class applied to the window root.
    pub fn css_class(self) -> &'static str {
        match self {
            Self::Indigo => "accent-indigo",
            Self::Violet => "accent-violet",
            Self::ElectricBlue => "accent-electric-blue",
            Self::Cyan => "accent-cyan",
            Self::Amber => "accent-amber",
        }
    }

    /// Human-readable name. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::Indigo => "Indigo",
            Self::Violet => "Violet",
            Self::ElectricBlue => "Electric blue",
            Self::Cyan => "Cyan",
            Self::Amber => "Amber",
        }
    }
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

impl GlassMode {
    /// Human-readable name. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Translucent => "Translucent only",
            Self::Solid => "Solid",
        }
    }
}

/// The complete visual preference set used by the theme manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ThemeState {
    /// Light, dark or system theme.
    pub theme: ThemeMode,
    /// Accent color.
    pub accent: AccentColor,
    /// Glass surface mode.
    pub glass: GlassMode,
    /// User preference to turn off all non-essential motion.
    pub reduce_motion: bool,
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
