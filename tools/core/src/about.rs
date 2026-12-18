//! About ittai: version, license and credits.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use ittai_plugin_sdk::{
    LaunchTarget, RunRequest, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec, command_for,
};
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
            binary: "ittai-tools-core".into(),
            args: vec!["run".into(), "about".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Command for the headless JSON output, built with the SDK launch helper.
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

/// Headless JSON handler. About does not accept file arguments.
pub fn run_headless(files: &[PathBuf]) -> Result<Value, String> {
    if !files.is_empty() {
        return Err("about does not open files".into());
    }
    serde_json::to_value(info()).map_err(|error| error.to_string())
}

/// Handle `run about`: JSON output with `--json`, the window otherwise.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if !request.files.is_empty() {
        eprintln!("about: does not open files");
        return ExitCode::from(2);
    }
    if request.json {
        match run_headless(&request.files) {
            Ok(value) => match serde_json::to_string(&value) {
                Ok(text) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("about: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("about: {error}");
                ExitCode::from(2)
            }
        }
    } else {
        crate::about_ui::run_app()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "about");
        assert_eq!(spec.launch.binary, "ittai-tools-core");
        assert_eq!(spec.launch.args, vec!["run", "about"]);
        assert!(spec.file_types.is_empty());
    }

    #[test]
    fn json_command_uses_launch_helper() {
        let command = json_command();
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(command.get_program(), "ittai-tools-core");
        assert_eq!(
            args,
            vec![
                std::ffi::OsStr::new("run"),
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
    }
}
