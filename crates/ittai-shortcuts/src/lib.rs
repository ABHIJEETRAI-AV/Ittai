//! Global shortcut setup, conflict detection and writers for ittai.
//!
//! The crate is GUI-free and has no gio dependency so the CLI, daemon and
//! tests can use it. Desktop commands are executed through a
//! [`ShortcutContext`] that tests point at temporary XDG directories and a
//! keyfile GSettings backend.

pub mod apply;
pub mod combo;
pub mod conflicts;
pub mod context;
pub mod desktop;
pub mod method;
pub mod x11;

pub use apply::{
    AppliedEntry, ConfigKind, ManualStep, add_config_line, apply_native, binding_exists,
    config_exact_line, config_file, config_line_exists, manual_steps, remove_binding,
    remove_config_line,
};
pub use combo::{Combo, ParseError, SUGGESTION_CANDIDATES, canonical_from_gdk_name};
pub use conflicts::{
    BindingEntry, common_app_warning, find_conflict, parse_gvariant_strings, read_desktop_bindings,
    suggest_free,
};
pub use context::ShortcutContext;
pub use desktop::DesktopKind;
pub use method::{Method, Target};
