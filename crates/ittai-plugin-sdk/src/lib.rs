//! Stub plugin SDK: the types a tool or plugin needs to describe itself and
//! start a themed window. The plugin manifest embeds the same `ToolSpec`.

pub use ittai_core::contract::{RunRequest, ToolInvocation, parse_invocation, usage};
pub use ittai_core::i18n::{tr, tr_plural};
pub use ittai_core::launch::{command_for, command_for_action};
pub use ittai_core::theme::{AccentColor, GlassMode, ThemeMode, ThemeState};
pub use ittai_core::tool::{
    LaunchTarget, LaunchTier, PortalInterface, QuickAction, ToolCapabilities, ToolCategory,
    ToolOrigin, ToolSpec,
};
pub use ittai_storage::settings::{Settings, SettingsStore};
pub use ittai_ui::{
    BadgeTone, SearchEntry, ThemeManager, Toast, ToggleRow, ToolCard, ToolWindow, badge,
    brand_mark, button, capability_notice, card, card_list, card_tight, empty_state, glass_classes,
    hairline, icon_tile, primary_button, section_header,
};

use std::path::PathBuf;

use ittai_storage::Paths;

/// Load the saved theme state from the user settings file. Missing or invalid
/// files fall back to defaults.
pub fn load_theme_state() -> ThemeState {
    let store = Paths::from_env()
        .map(|paths| SettingsStore::new(paths.settings_file()))
        .unwrap_or_else(|_| SettingsStore::new(fallback_settings_path()));
    theme_state_from_settings(&store.load().unwrap_or_default())
}

/// Convert stored settings to the theme state used by `ThemeManager`.
pub fn theme_state_from_settings(settings: &Settings) -> ThemeState {
    ThemeState {
        theme: settings.theme,
        accent: settings.accent,
        glass: settings.glass,
        reduce_motion: settings.reduce_motion,
    }
}

/// Save a theme state back to the user settings file.
pub fn save_theme_state(state: ThemeState) -> Result<(), ittai_storage::StorageError> {
    let paths = Paths::from_env()?;
    let store = SettingsStore::new(paths.settings_file());
    let mut settings = store.load().unwrap_or_default();
    settings.theme = state.theme;
    settings.accent = state.accent;
    settings.glass = state.glass;
    settings.reduce_motion = state.reduce_motion;
    store.save(&settings)
}

fn fallback_settings_path() -> PathBuf {
    std::env::temp_dir().join("ittai-settings.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_convert_to_theme_state() {
        let settings = Settings {
            theme: ThemeMode::Dark,
            accent: AccentColor::Cyan,
            glass: GlassMode::Solid,
            reduce_motion: true,
        };
        let state = theme_state_from_settings(&settings);
        assert_eq!(state.theme, ThemeMode::Dark);
        assert_eq!(state.accent, AccentColor::Cyan);
        assert_eq!(state.glass, GlassMode::Solid);
        assert!(state.reduce_motion);
    }

    #[test]
    fn tool_spec_re_export_is_the_core_schema() {
        let spec = ToolSpec {
            id: "demo".into(),
            name: "Demo".into(),
            short_description: "Demo tool".into(),
            long_description: String::new(),
            category: ToolCategory::System,
            keywords: vec![],
            icon: "star".into(),
            launch: LaunchTarget {
                binary: "ittai-demo".into(),
                args: vec!["run".into(), "demo".into()],
            },
            file_types: vec![],
            quick_actions: vec![],
            capabilities: ToolCapabilities::default(),
            single_instance: false,
            origin: ToolOrigin::Builtin,
        };
        assert_eq!(spec.tier(), LaunchTier::Standalone);
        spec.validate().unwrap();
    }
}
