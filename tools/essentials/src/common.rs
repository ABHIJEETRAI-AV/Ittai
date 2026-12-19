//! Shared UI helpers for the essentials pack.

use std::cell::RefCell;
use std::process::ExitCode;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use gtk4 as gtk;
use ittai_plugin_sdk::{ThemeManager, load_theme_state, watch_theme};
use libadwaita as adw;

use gtk::prelude::*;

/// Run one tool window as its own process. The window closes the process when
/// it is closed, and the theme follows dashboard changes while open.
pub fn run_application<F>(app_id: &'static str, build: F) -> ExitCode
where
    F: FnOnce(&adw::Application) -> adw::ApplicationWindow + 'static,
{
    let app = adw::Application::builder()
        .application_id(app_id)
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let build = RefCell::new(Some(build));
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(load_theme_state());
        let Some(build) = build.borrow_mut().take() else {
            return;
        };
        let window = build(app);
        manager.attach_window(window.upcast_ref::<gtk::Window>());
        let watch = watch_theme({
            let manager = manager.clone();
            move |state| manager.apply(state)
        });
        if let Some(watch) = watch {
            window.connect_close_request(move |_| {
                let _held = &watch;
                gtk::glib::Propagation::Proceed
            });
        }
        window.present();
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}

/// Run blocking work on a worker thread and hand the result back on the GTK
/// main context. The window stays responsive while the work runs.
pub fn run_in_background<T, W, D>(work: W, done: D)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    D: FnOnce(T) + 'static,
{
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    let done = RefCell::new(Some(done));
    gtk::glib::timeout_add_local(Duration::from_millis(20), move || {
        match receiver.try_recv() {
            Ok(value) => {
                if let Some(callback) = done.borrow_mut().take() {
                    callback(value);
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
        }
    });
}

/// Read at most `limit` bytes from stdin and convert to text.
pub fn read_stdin_limited(limit: usize) -> Result<String, String> {
    use std::io::Read;
    let mut buffer = Vec::new();
    std::io::stdin()
        .take(limit as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| format!("cannot read stdin: {error}"))?;
    if buffer.len() > limit {
        return Err(format!("stdin is larger than {limit} bytes"));
    }
    String::from_utf8(buffer).map_err(|_| "stdin is not valid UTF-8".to_string())
}
