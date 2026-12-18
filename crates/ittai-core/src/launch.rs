//! Build process commands from a `ToolSpec`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

use crate::tool::{QuickAction, ToolSpec};

/// Build the command for a tool with optional extra arguments and files.
pub fn command_for(spec: &ToolSpec, extra_args: &[OsString], files: &[PathBuf]) -> Command {
    let mut command = Command::new(&spec.launch.binary);
    command.args(&spec.launch.args);
    command.args(extra_args);
    command.args(files);
    command
}

/// Build the command for a quick action, followed by optional files.
pub fn command_for_action(spec: &ToolSpec, action: &QuickAction, files: &[PathBuf]) -> Command {
    let mut command = Command::new(&spec.launch.binary);
    command.args(&spec.launch.args);
    command.args(&action.arguments);
    command.args(files);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin};

    fn spec() -> ToolSpec {
        ToolSpec {
            id: "about".into(),
            name: "About".into(),
            short_description: "About ittai".into(),
            long_description: String::new(),
            category: ToolCategory::System,
            keywords: vec![],
            icon: "star".into(),
            launch: LaunchTarget {
                binary: "ittai-tools-core".into(),
                args: vec!["run".into(), "about".into()],
            },
            file_types: vec![],
            quick_actions: vec![QuickAction {
                id: "copy-debug".into(),
                label: "Copy debug info".into(),
                arguments: vec!["--json".into()],
            }],
            capabilities: ToolCapabilities::default(),
            single_instance: false,
            origin: ToolOrigin::Builtin,
        }
    }

    #[test]
    fn builds_command_with_files() {
        let command = command_for(
            &spec(),
            &[OsString::from("--json")],
            &[PathBuf::from("/tmp/a.txt")],
        );
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(command.get_program(), "ittai-tools-core");
        assert_eq!(
            args,
            vec![
                std::ffi::OsStr::new("run"),
                std::ffi::OsStr::new("about"),
                std::ffi::OsStr::new("--json"),
                std::ffi::OsStr::new("/tmp/a.txt"),
            ]
        );
    }

    #[test]
    fn builds_command_for_quick_action() {
        let spec = spec();
        let command = command_for_action(&spec, &spec.quick_actions[0], &[]);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args,
            vec![
                std::ffi::OsStr::new("run"),
                std::ffi::OsStr::new("about"),
                std::ffi::OsStr::new("--json"),
            ]
        );
    }
}
