//! Debug telemetry for the feel gates.
//!
//! With `ITTAI_LOG=debug` every window logs `window-visible ms=<n>` from the
//! process start time, and a watchdog logs any main-loop stall of 50 ms or
//! more as `stall main-loop ms=<n>`.
//!
//! With `ITTAI_FEEL=1` the app also runs a scripted interaction after the
//! window is mapped: move keyboard focus with Tab, then close the window.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk4 as gtk;

thread_local! {
    static WATCHDOG: Cell<bool> = const { Cell::new(false) };
}

/// True when `ITTAI_LOG` is set to debug.
pub fn debug_enabled() -> bool {
    std::env::var("ITTAI_LOG")
        .map(|value| value.trim().eq_ignore_ascii_case("debug"))
        .unwrap_or(false)
}

fn log(line: &str) {
    if debug_enabled() || std::env::var_os("ITTAI_FEEL").is_some() {
        eprintln!("ittai: {line}");
    }
}

/// Start the main-loop watchdog once. Every 10 ms it measures its own delay;
/// a delay of 50 ms or more means the main loop was blocked.
pub fn install_watchdog() {
    let already_installed = WATCHDOG.with(|installed| {
        let was = installed.get();
        installed.set(true);
        was
    });
    if already_installed {
        return;
    }
    let last = Rc::new(Cell::new(Instant::now()));
    gtk::glib::timeout_add_local(Duration::from_millis(10), move || {
        let now = Instant::now();
        let delta = now.duration_since(last.get());
        last.set(now);
        if delta >= Duration::from_millis(50) {
            log(&format!(
                "stall main-loop ms={} at={}",
                delta.as_millis(),
                ittai_core::timing::elapsed_ms()
            ));
        }
        gtk::glib::ControlFlow::Continue
    });
}

/// Attach visibility logging and the feel script to a window.
pub fn attach_window_hooks(window: &gtk::Window) {
    install_watchdog();
    let logged = Rc::new(Cell::new(false));
    window.connect_map(move |window| {
        if logged.replace(true) {
            return;
        }
        log(&format!(
            "window-visible ms={}",
            ittai_core::timing::elapsed_ms()
        ));
        if std::env::var_os("ITTAI_FEEL").is_some() {
            let weak = window.downgrade();
            gtk::glib::timeout_add_local_once(Duration::from_millis(250), move || {
                if let Some(window) = weak.upgrade() {
                    // Scripted interaction: Tab moves keyboard focus into the
                    // first focusable widget.
                    let _ = window.child_focus(gtk::DirectionType::TabForward);
                }
            });
            let weak_close = window.downgrade();
            gtk::glib::timeout_add_local_once(Duration::from_millis(900), move || {
                if let Some(window) = weak_close.upgrade() {
                    log("feel-script done");
                    window.close();
                }
            });
        }
    });
}
