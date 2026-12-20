//! ittai: one package, one executable.
//!
//! `main()` parses the arguments before any GTK module runs, so `toggle`,
//! `search`, `doctor`, `ps` and headless tool runs never initialize GTK.

pub mod commands;
#[cfg(feature = "daemon")]
pub mod daemon;
#[cfg(feature = "dashboard")]
pub mod dashboard;
pub mod index_cmd;
pub mod index_scheduler;
#[cfg(feature = "launcher")]
pub mod launcher;
#[cfg(feature = "launcher")]
pub mod launcher_ui;
pub mod procs;
#[cfg(feature = "launcher")]
pub mod quick_look;
pub mod search_usage;
pub mod shortcut_state;
#[cfg(feature = "dashboard")]
pub mod shortcut_ui;
pub mod tools;
