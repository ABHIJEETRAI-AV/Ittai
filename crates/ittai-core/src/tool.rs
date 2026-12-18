//! The single tool schema shared by built-in tools, packs and plugins.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Icon category for a tool. Maps to the category tile colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolCategory {
    /// PDF and document tools.
    Documents,
    /// Image tools.
    Images,
    /// Audio and video tools.
    Media,
    /// Text, OCR and translation tools.
    Text,
    /// Archives, checksums and batch tools.
    Files,
    /// System and privacy tools.
    System,
}

impl ToolCategory {
    /// CSS class used by `IconTile`.
    pub fn css_class(self) -> &'static str {
        match self {
            Self::Documents => "category-documents",
            Self::Images => "category-images",
            Self::Media => "category-media",
            Self::Text => "category-text",
            Self::Files => "category-files",
            Self::System => "category-system",
        }
    }

    /// Human-readable category name. UI layers translate this string.
    pub fn label(self) -> &'static str {
        match self {
            Self::Documents => "Documents",
            Self::Images => "Images",
            Self::Media => "Media",
            Self::Text => "Text",
            Self::Files => "Files",
            Self::System => "System",
        }
    }

    /// All categories in display order.
    pub fn all() -> &'static [Self] {
        &[
            Self::Documents,
            Self::Images,
            Self::Media,
            Self::Text,
            Self::Files,
            Self::System,
        ]
    }
}

/// Desktop portal interfaces a tool may need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PortalInterface {
    /// Global shortcuts portal.
    GlobalShortcuts,
    /// Screenshot portal.
    Screenshot,
    /// Screen cast portal.
    ScreenCast,
    /// File chooser portal.
    FileChooser,
    /// Background portal.
    Background,
    /// Desktop notification portal.
    Notification,
    /// Camera portal.
    Camera,
}

impl PortalInterface {
    /// D-Bus interface name under `org.freedesktop.portal`.
    pub fn dbus_name(self) -> &'static str {
        match self {
            Self::GlobalShortcuts => "org.freedesktop.portal.GlobalShortcuts",
            Self::Screenshot => "org.freedesktop.portal.Screenshot",
            Self::ScreenCast => "org.freedesktop.portal.ScreenCast",
            Self::FileChooser => "org.freedesktop.portal.FileChooser",
            Self::Background => "org.freedesktop.portal.Background",
            Self::Notification => "org.freedesktop.portal.Notification",
            Self::Camera => "org.freedesktop.portal.Camera",
        }
    }

    /// Human-readable interface name.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::GlobalShortcuts => "GlobalShortcuts",
            Self::Screenshot => "Screenshot",
            Self::ScreenCast => "ScreenCast",
            Self::FileChooser => "FileChooser",
            Self::Background => "Background",
            Self::Notification => "Notification",
            Self::Camera => "Camera",
        }
    }

    /// All portal interfaces tracked by capability detection.
    pub fn all() -> &'static [Self] {
        &[
            Self::GlobalShortcuts,
            Self::Screenshot,
            Self::ScreenCast,
            Self::FileChooser,
            Self::Background,
            Self::Notification,
            Self::Camera,
        ]
    }
}

/// Portal interfaces and system binaries a tool needs at runtime.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolCapabilities {
    /// Portal interfaces the tool uses.
    pub portals: Vec<PortalInterface>,
    /// System binaries the tool runs, by executable name.
    pub binaries: Vec<String>,
}

/// How a tool binary is started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchTarget {
    /// Executable name or path, for example `ittai-tools-core`.
    pub binary: String,
    /// Arguments before run-specific arguments, for example `["run", "about"]`.
    #[serde(default)]
    pub args: Vec<String>,
}

/// A quick action that launches the tool with fixed arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickAction {
    /// Stable action id, unique inside the tool.
    pub id: String,
    /// Translated label shown in menus.
    pub label: String,
    /// Extra arguments appended to the launch command.
    #[serde(default)]
    pub arguments: Vec<String>,
}

/// Where a tool comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOrigin {
    /// Built into the ittai workspace.
    #[default]
    Builtin,
    /// Installed from an external plugin.
    Plugin,
}

/// One tool. Built-in tools and plugin manifests use this exact struct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// Stable lowercase id, unique across the index.
    pub id: String,
    /// Display name.
    pub name: String,
    /// One-line description for cards and search results.
    pub short_description: String,
    /// Longer description shown on the tool page.
    #[serde(default)]
    pub long_description: String,
    /// Tool category and icon tile color.
    pub category: ToolCategory,
    /// Extra search terms.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Glyph name from the ittai glyph set, without the `-symbolic` suffix.
    pub icon: String,
    /// Binary and fixed arguments used to start the tool.
    pub launch: LaunchTarget,
    /// Accepted file types (MIME types or extensions). Empty means no files.
    #[serde(default)]
    pub file_types: Vec<String>,
    /// Quick actions shown on the tool page.
    #[serde(default)]
    pub quick_actions: Vec<QuickAction>,
    /// Required portals and system binaries.
    #[serde(default)]
    pub capabilities: ToolCapabilities,
    /// Ask the launcher to focus an existing instance instead of starting a new one.
    #[serde(default)]
    pub single_instance: bool,
    /// Built-in or plugin origin.
    #[serde(default)]
    pub origin: ToolOrigin,
}

/// Validation error for a `ToolSpec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecError {
    /// The tool id if known.
    pub id: String,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.id.is_empty() {
            write!(f, "invalid tool spec: {}", self.message)
        } else {
            write!(f, "invalid tool spec `{}`: {}", self.id, self.message)
        }
    }
}

impl std::error::Error for SpecError {}

impl ToolSpec {
    /// Check that required fields are present and ids are well formed.
    pub fn validate(&self) -> Result<(), SpecError> {
        let fail = |message: &str| SpecError {
            id: self.id.clone(),
            message: message.to_string(),
        };

        if self.id.is_empty() {
            return Err(fail("id is empty"));
        }
        if !self
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            || self.id.starts_with('-')
            || self.id.ends_with('-')
            || self.id.contains("--")
        {
            return Err(fail(
                "id must use lowercase letters, digits and single hyphens",
            ));
        }
        if self.name.trim().is_empty() {
            return Err(fail("name is empty"));
        }
        if self.short_description.trim().is_empty() {
            return Err(fail("short_description is empty"));
        }
        if self.icon.trim().is_empty() {
            return Err(fail("icon is empty"));
        }
        if self.launch.binary.trim().is_empty() {
            return Err(fail("launch.binary is empty"));
        }
        if self.file_types.iter().any(|f| f.trim().is_empty()) {
            return Err(fail("file_types contains an empty entry"));
        }
        if self.quick_actions.iter().any(|a| a.id.trim().is_empty()) {
            return Err(fail("quick action has an empty id"));
        }
        let mut action_ids = std::collections::HashSet::new();
        for action in &self.quick_actions {
            if !action_ids.insert(action.id.as_str()) {
                return Err(fail("quick action ids must be unique"));
            }
        }
        Ok(())
    }

    /// The pack name when this tool runs from a multicall pack binary.
    pub fn pack_name(&self) -> Option<&str> {
        self.launch
            .binary
            .strip_prefix("ittai-tools-")
            .filter(|name| !name.is_empty())
    }

    /// Launch tier: standalone, pack or plugin.
    pub fn tier(&self) -> LaunchTier {
        if self.origin == ToolOrigin::Plugin {
            LaunchTier::Plugin
        } else if self.pack_name().is_some() {
            LaunchTier::Pack
        } else {
            LaunchTier::Standalone
        }
    }
}

/// How a tool binary is packaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchTier {
    /// Own binary, used for heavy or long-lived tools.
    Standalone,
    /// Multicall `ittai-tools-<pack>` binary.
    Pack,
    /// External plugin executable.
    Plugin,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ToolSpec {
        ToolSpec {
            id: "sample-tool".into(),
            name: "Sample Tool".into(),
            short_description: "Does a sample thing".into(),
            long_description: "A longer description.".into(),
            category: ToolCategory::System,
            keywords: vec!["sample".into(), "demo".into()],
            icon: "star".into(),
            launch: LaunchTarget {
                binary: "ittai-tools-core".into(),
                args: vec!["run".into(), "sample-tool".into()],
            },
            file_types: vec!["text/plain".into()],
            quick_actions: vec![QuickAction {
                id: "go".into(),
                label: "Go".into(),
                arguments: vec!["--go".into()],
            }],
            capabilities: ToolCapabilities {
                portals: vec![PortalInterface::FileChooser],
                binaries: vec!["qpdf".into()],
            },
            single_instance: false,
            origin: ToolOrigin::Builtin,
        }
    }

    #[test]
    fn roundtrips_through_json() {
        let spec = sample();
        let json = serde_json::to_string(&spec).unwrap();
        let back: ToolSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(back, spec);
    }

    #[test]
    fn defaults_fill_missing_optional_fields() {
        let json = r#"{
            "id": "tiny",
            "name": "Tiny",
            "short_description": "Small tool",
            "category": "files",
            "icon": "hash",
            "launch": { "binary": "ittai-tiny", "args": ["run", "tiny"] }
        }"#;
        let spec: ToolSpec = serde_json::from_str(json).unwrap();
        assert!(spec.keywords.is_empty());
        assert!(spec.quick_actions.is_empty());
        assert!(spec.capabilities.binaries.is_empty());
        assert_eq!(spec.origin, ToolOrigin::Builtin);
        assert!(!spec.single_instance);
        spec.validate().unwrap();
    }

    #[test]
    fn validates_ids_and_duplicates() {
        let mut spec = sample();
        spec.id = "Bad ID".into();
        assert!(spec.validate().is_err());

        let mut spec = sample();
        spec.quick_actions.push(spec.quick_actions[0].clone());
        assert!(spec.validate().is_err());

        spec.quick_actions.truncate(1);
        spec.validate().unwrap();
    }

    #[test]
    fn detects_launch_tier() {
        let spec = sample();
        assert_eq!(spec.pack_name(), Some("core"));
        assert_eq!(spec.tier(), LaunchTier::Pack);

        let mut standalone = sample();
        standalone.launch.binary = "ittai-sample-tool".into();
        assert_eq!(standalone.tier(), LaunchTier::Standalone);

        let mut plugin = sample();
        plugin.origin = ToolOrigin::Plugin;
        assert_eq!(plugin.tier(), LaunchTier::Plugin);
    }
}
