//! GUI-free logic for the tool pack. No gtk or adw dependency.

use ittai_core::tool::ToolSpec;

// xtask: logic modules begin
pub mod calculator;
pub mod markdown;
pub mod notes;
pub mod text_toolbox;
pub mod unit_converter;
pub mod world_clock;
// xtask: logic modules end

/// Tool specs in this pack. Keep this list in sync with `cargo xtask index`.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        // xtask: logic specs begin
        calculator::spec(),
        notes::spec(),
        text_toolbox::spec(),
        unit_converter::spec(),
        world_clock::spec(),
        // xtask: logic specs end
    ]
}
