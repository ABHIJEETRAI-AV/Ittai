//! GUI-free logic for the core tool pack. No gtk or adw dependency.

use ittai_core::tool::ToolSpec;

// xtask: logic modules begin
pub mod about;
// xtask: logic modules end

/// Tool specs in this pack. Keep this list in sync with `cargo xtask index`.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        // xtask: logic specs begin
        about::spec(),
        // xtask: logic specs end
    ]
}
