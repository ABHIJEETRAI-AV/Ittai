//! Shared UI helpers for the quick pack: application bootstrap, background
//! work, clipboard text, save/open dialogs and PATH lookup.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use gtk4 as gtk;
use ittai_plugin_sdk::{ThemeManager, load_theme_state, tr, watch_theme};
use libadwaita as adw;

use adw::prelude::*;

/// Run a tool window as its own process, following theme changes.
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
/// main context.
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

/// Put plain text on the clipboard.
pub fn copy_text(text: &str) {
    if let Some(display) = gtk::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

/// True when an executable with this name exists in PATH.
pub fn find_in_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let candidate = dir.join(name);
        candidate.is_file()
    })
}

/// File name of a path for display.
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Show a save dialog and write the bytes to the chosen file.
pub fn save_bytes_dialog<F, G>(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    default_name: &str,
    bytes: Vec<u8>,
    on_saved: F,
    on_error: G,
) where
    F: Fn(String) + 'static,
    G: Fn(String) + 'static,
{
    let dialog = gtk::FileDialog::new();
    dialog.set_title(title);
    dialog.set_initial_name(Some(default_name));
    let parent = parent.clone().upcast::<gtk::Window>();
    dialog.save(
        Some(&parent),
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(file) => {
                let Some(path) = file.path() else {
                    on_error(tr("The chosen location has no local path"));
                    return;
                };
                match std::fs::write(&path, &bytes) {
                    Ok(()) => on_saved(path.display().to_string()),
                    Err(error) => on_error(format!("{}: {error}", tr("Cannot save file"))),
                }
            }
            Err(error) => {
                if !error.matches(gtk::gio::IOErrorEnum::Cancelled) {
                    on_error(format!("{}: {error}", tr("Cannot save file")));
                }
            }
        },
    );
}

/// Show an open dialog and pass the chosen local path.
pub fn open_file_dialog<F>(parent: &impl IsA<gtk::Window>, title: &str, on_chosen: F)
where
    F: Fn(PathBuf) + 'static,
{
    let dialog = gtk::FileDialog::new();
    dialog.set_title(title);
    let parent = parent.clone().upcast::<gtk::Window>();
    dialog.open(
        Some(&parent),
        None::<&gtk::gio::Cancellable>,
        move |result| {
            if let Ok(file) = result
                && let Some(path) = file.path()
            {
                on_chosen(path);
            }
        },
    );
}

/// Helper for a labelled row.
pub fn labelled_row(label: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let text = gtk::Label::new(Some(label));
    text.set_xalign(0.0);
    text.set_width_chars(14);
    row.append(&text);
    row.append(widget);
    row
}
