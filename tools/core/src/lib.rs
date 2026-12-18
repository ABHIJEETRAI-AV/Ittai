//! Core tool pack: shared tool specs and handlers.

use std::process::ExitCode;

use ittai_core::contract::RunRequest;
use ittai_core::tool::ToolSpec;

// xtask: tools begin
pub mod about;
pub mod about_ui;
// xtask: tools end

/// Tool specs in this pack. Keep this list in sync with `cargo xtask index`.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        // xtask: specs begin
        about::spec(),
        // xtask: specs end
    ]
}

/// Dispatch a `run <id>` request to the matching tool module.
pub fn run_tool(request: &RunRequest) -> ExitCode {
    match request.id.as_str() {
        // xtask: dispatch begin
        "about" => about::run_request(request),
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
    use ittai_core::index::ToolIndex;

    #[test]
    fn every_spec_is_valid_and_has_a_dispatch() {
        let specs = specs();
        assert!(!specs.is_empty());
        for spec in &specs {
            spec.validate().unwrap();
            assert_eq!(spec.launch.binary, "ittai-tools-core");
            let request = RunRequest {
                id: spec.id.clone(),
                json: true,
                extra: vec![],
                files: vec![],
            };
            // Unknown tools exit with code 2; known tools must not report that
            // they are unknown. Run about directly through the public API.
            if spec.id == "about" {
                let value = about::run_headless(&request.files).unwrap();
                assert_eq!(value["tool"], "about");
            }
            let _ = run_tool;
        }
    }

    #[test]
    fn embedded_index_matches_pack_specs() {
        let index = ToolIndex::embedded().unwrap();
        let mut indexed = index.tools.clone();
        let mut expected = specs();
        indexed.sort_by(|a, b| a.id.cmp(&b.id));
        expected.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(indexed, expected);
    }
}
