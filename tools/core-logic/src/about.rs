//! About ittai logic: version, license and credits. GUI-free.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

use ittai_core::launch::command_for;
use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Tool spec for About ittai.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "about".into(),
        name: "About ittai".into(),
        short_description: "Version, license and credits".into(),
        long_description: "Shows the installed ittai version, license, authors and toolkit. Works offline and reads no files.".into(),
        category: ToolCategory::System,
        keywords: vec![
            "about".into(),
            "version".into(),
            "license".into(),
            "credits".into(),
        ],
        icon: "star".into(),
        launch: LaunchTarget {
            binary: "ittai".into(),
            args: vec!["tool".into(), "about".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Command for the headless JSON output, built with the core launch helper.
pub fn json_command() -> Command {
    command_for(&spec(), &[OsString::from("--json")], &[])
}

/// Information printed by the headless handler and shown in the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutInfo {
    /// Tool id.
    pub tool: String,
    /// Product name.
    pub name: String,
    /// Installed version.
    pub version: String,
    /// License expression.
    pub license: String,
    /// Authors, split from the package metadata.
    pub authors: Vec<String>,
    /// Toolkit summary.
    pub toolkit: String,
    /// Privacy summary.
    pub privacy: String,
}

/// Collect static build information.
pub fn info() -> AboutInfo {
    AboutInfo {
        tool: "about".into(),
        name: "ittai".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        license: env!("CARGO_PKG_LICENSE").into(),
        authors: env!("CARGO_PKG_AUTHORS")
            .split(':')
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect(),
        toolkit: "Rust, GTK 4, libadwaita".into(),
        privacy: "Offline first. No network, no telemetry, no root.".into(),
    }
}

/// Reject file arguments. About does not open files.
pub fn validate_files(files: &[PathBuf]) -> Result<(), String> {
    if files.is_empty() {
        Ok(())
    } else {
        Err("about does not open files".into())
    }
}

/// Headless JSON handler.
pub fn run_headless(files: &[PathBuf]) -> Result<Value, String> {
    validate_files(files)?;
    serde_json::to_value(info()).map_err(|error| error.to_string())
}

/// Headless JSON text for `--json`.
pub fn run_json(files: &[PathBuf]) -> Result<String, String> {
    let value = run_headless(files)?;
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "about");
        assert_eq!(spec.launch.binary, "ittai");
        assert_eq!(
            spec.launch.args,
            vec!["tool".to_string(), "about".to_string()]
        );
        assert!(spec.file_types.is_empty());
    }

    #[test]
    fn json_command_uses_launch_helper() {
        let command = json_command();
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(command.get_program(), "ittai");
        assert_eq!(
            args,
            vec![
                std::ffi::OsStr::new("tool"),
                std::ffi::OsStr::new("about"),
                std::ffi::OsStr::new("--json"),
            ]
        );
    }

    #[test]
    fn info_has_version_and_license() {
        let info = info();
        assert_eq!(info.tool, "about");
        assert_eq!(info.name, "ittai");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(!info.license.is_empty());
        assert!(!info.authors.is_empty());
    }

    #[test]
    fn headless_returns_json_and_rejects_files() {
        let value = run_headless(&[]).unwrap();
        assert_eq!(value["tool"], "about");
        assert_eq!(value["version"], env!("CARGO_PKG_VERSION"));
        assert!(run_headless(&[PathBuf::from("note.txt")]).is_err());
        assert!(validate_files(&[PathBuf::from("note.txt")]).is_err());
        let json = run_json(&[]).unwrap();
        assert!(json.contains("\"tool\":\"about\""));
        assert!(run_json(&[PathBuf::from("note.txt")]).is_err());
    }
}
