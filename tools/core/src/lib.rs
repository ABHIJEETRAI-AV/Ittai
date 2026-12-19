//! Core tool pack UI layer: dispatch and window modules. Tool logic lives in
//! the GUI-free `ittai-core-logic` crate.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

// xtask: tools begin
pub mod about_ui;
// xtask: tools end

/// Tool specs in this pack, from the GUI-free logic crate.
pub fn specs() -> Vec<ToolSpec> {
    ittai_core_logic::specs()
}

/// Dispatch a `run <id>` request to the matching UI module.
pub fn run_tool(request: &RunRequest) -> ExitCode {
    match request.id.as_str() {
        // xtask: dispatch begin
        "about" => about_ui::run_request(request),
        // xtask: dispatch end
        other => {
            eprintln!("ittai-tools-core: unknown tool `{other}`");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ittai_plugin_sdk::ToolIndex;

    #[test]
    fn every_spec_is_valid_and_comes_from_logic() {
        let specs = specs();
        assert!(!specs.is_empty());
        for spec in &specs {
            spec.validate().unwrap();
            assert_eq!(spec.launch.binary, "ittai-tools-core");
        }
        assert_eq!(specs, ittai_core_logic::specs());
    }

    #[test]
    fn embedded_index_matches_pack_specs() {
        let index = ToolIndex::embedded().unwrap();
        // The index holds every built-in pack; this test owns the core pack.
        let mut indexed: Vec<_> = index
            .tools
            .iter()
            .filter(|tool| tool.launch.binary == "ittai-tools-core")
            .cloned()
            .collect();
        let mut expected = specs();
        indexed.sort_by(|a, b| a.id.cmp(&b.id));
        expected.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(indexed, expected);
    }
}
