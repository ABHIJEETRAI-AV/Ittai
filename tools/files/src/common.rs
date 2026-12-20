//! Shared UI helpers for the files pack: application bootstrap, background
//! work with progress, folder chooser, Flatpak sandbox notice, confirmed
//! apply and journal undo.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use gtk4 as gtk;
use ittai_fileops::apply::{ApplyOptions, ApplyProgress, ApplyReport, apply_plan};
use ittai_fileops::{Journal, Plan, UndoProgress, UndoReport};
use ittai_plugin_sdk::{PlanPreview, capability_notice, tr};
use libadwaita as adw;

use adw::prelude::*;

/// True when running inside a Flatpak sandbox.
pub fn is_sandboxed() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || std::path::Path::new("/.flatpak-info").exists()
}

/// Run one tool window as its own process, following theme changes.
pub fn run_application<F>(app_id: &'static str, dump_widgets: bool, build: F) -> ExitCode
where
    F: FnOnce(&adw::Application) -> adw::ApplicationWindow + 'static,
{
    ittai_plugin_sdk::run_tool_application(app_id, dump_widgets, build)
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

/// Notice shown in a sandbox: folder access goes through the FileChooser
/// portal, so a permission error is replaced by this explanation.
pub fn sandbox_notice<F: Fn() + Clone + 'static>(on_choose: F) -> gtk::Box {
    let title = tr("Folder access in a sandbox");
    let detail = tr(
        "Ittai runs in a sandbox here. Choose a folder with the system file chooser; the desktop portal grants access to the folder you pick.",
    );
    let button = tr("Choose folder");
    let on_click = on_choose.clone();
    capability_notice(&title, &detail, Some((&button, move || on_click())))
}

/// Open the system folder chooser. In a Flatpak sandbox this is the
/// FileChooser portal and grants access to the selected folder.
pub fn choose_folder<F: Fn(PathBuf) + 'static>(parent: &impl IsA<gtk::Window>, on_chosen: F) {
    let dialog = gtk::FileDialog::new();
    let title = tr("Choose a folder");
    dialog.set_title(&title);
    let modal = tr("Select");
    dialog.set_accept_label(Some(&modal));
    let parent = parent.clone().upcast::<gtk::Window>();
    dialog.select_folder(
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

/// Status label plus progress bar and cancel flag shared by the four tools.
#[derive(Clone)]
pub struct ApplyUi {
    /// Set by the preview Cancel button; checked by apply and undo loops.
    pub cancel: Arc<AtomicBool>,
    /// Status text shown under the controls.
    pub status: gtk::Label,
    /// Progress bar shown during apply, undo and scans.
    pub progress: gtk::ProgressBar,
}

impl ApplyUi {
    /// Create status widgets and connect Cancel on the preview.
    pub fn attach(preview: &PlanPreview) -> Self {
        let status = gtk::Label::new(Some(&tr("Ready")));
        status.add_css_class("ittai-status");
        status.set_xalign(0.0);
        status.set_wrap(true);
        let progress = gtk::ProgressBar::new();
        progress.set_show_text(false);
        progress.set_visible(false);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        preview.cancel_button().connect_clicked(move |_| {
            flag.store(true, Ordering::Relaxed);
        });
        Self {
            cancel,
            status,
            progress,
        }
    }

    /// Show a status message.
    pub fn say(&self, message: &str) {
        self.status.set_text(message);
    }
}

fn show_confirm(
    parent: &impl IsA<gtk::Window>,
    heading: &str,
    body: &str,
    action_label: &str,
    on_confirm: impl Fn() + 'static,
) {
    let cancel_text = tr("Cancel");
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("cancel", &cancel_text);
    dialog.add_response("apply", action_label);
    dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.connect_response(None, move |_, response| {
        if response == "apply" {
            on_confirm();
        }
    });
    dialog.present(Some(parent.upcast_ref::<gtk::Window>()));
}

enum ApplyMessage {
    Progress(ApplyProgress),
    Done(Result<ApplyReport, String>),
}

/// Wire the PlanPreview Apply button: confirmation first, then apply in a
/// worker thread with real progress and cancel. `plan_getter` rebuilds the
/// current plan when Apply is confirmed.
pub fn attach_apply<W, F>(
    preview: &PlanPreview,
    ui: &ApplyUi,
    parent: &W,
    plan_getter: F,
    on_done: impl FnOnce(&ApplyUi, Result<ApplyReport, String>) + 'static,
) where
    W: IsA<gtk::Window> + Clone + 'static,
    F: Fn() -> Result<Plan, String> + 'static,
{
    let ui_clone = ui.clone();
    let parent_for_dialog = parent.clone();
    let on_done = Rc::new(RefCell::new(Some(on_done)));
    let plan_getter = Rc::new(plan_getter);
    preview.apply_button().connect_clicked(move |_| {
        let Ok(plan) = plan_getter() else {
            ui_clone.say(&tr("Cannot build the plan"));
            return;
        };
        let plan = Rc::new(plan);
        if plan.is_empty() {
            ui_clone.say(&tr("Nothing to apply"));
            return;
        }
        let heading = tr("Apply this plan?");
        let count_text = format!(
            "{} {}. {}",
            plan.len(),
            tr("operations"),
            tr("Every applied step is recorded in the undo journal.")
        );
        let apply_label = tr("Apply");
        let ui_for_work = ui_clone.clone();
        let on_done = on_done.clone();
        show_confirm(
            &parent_for_dialog,
            &heading,
            &count_text,
            &apply_label,
            move || {
                let cancel = ui_for_work.cancel.clone();
                cancel.store(false, Ordering::Relaxed);
                let plan = (*plan).clone();
                let status = ui_for_work.status.clone();
                let progress = ui_for_work.progress.clone();
                progress.set_visible(true);
                progress.set_fraction(0.0);
                let applying = tr("Applying...");
                status.set_text(&applying);
                let (sender, receiver) = std::sync::mpsc::channel::<ApplyMessage>();
                let sender_work = sender.clone();
                std::thread::spawn(move || {
                    let journal_path = match Journal::default_path() {
                        Ok(path) => path,
                        Err(error) => {
                            let _ = sender_work.send(ApplyMessage::Done(Err(error)));
                            return;
                        }
                    };
                    let mut progress_callback = |update: ApplyProgress| {
                        let _ = sender_work.send(ApplyMessage::Progress(update));
                    };
                    let mut options = ApplyOptions {
                        journal_path: &journal_path,
                        title: "Ittai file plan",
                        confirmed: true,
                        cancel: &cancel,
                        progress: &mut progress_callback,
                    };
                    // Collect every path touched by the plan so the file index
                    // can be updated directly after a successful apply.
                    let mut touched: Vec<PathBuf> = Vec::new();
                    for op in &plan.operations {
                        match op {
                            ittai_fileops::Operation::Rename { from, to } => {
                                touched.push(from.clone());
                                touched.push(to.clone());
                            }
                            ittai_fileops::Operation::Move { from, to } => {
                                touched.push(from.clone());
                                touched.push(to.clone());
                            }
                            ittai_fileops::Operation::Trash { path } => {
                                touched.push(path.clone());
                            }
                            ittai_fileops::Operation::CreateDir { path } => {
                                touched.push(path.clone());
                            }
                        }
                    }
                    let result = apply_plan(&plan, &mut options);
                    if result.is_ok()
                        && let Ok(index_dir) = ittai_index::default_index_dir()
                    {
                        let _ = ittai_index::apply_file_changes(&index_dir, &touched);
                    }
                    let _ = sender_work.send(ApplyMessage::Done(result));
                });
                let ui_loop = ui_for_work.clone();
                let on_done_loop = on_done.clone();
                gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
                    match receiver.try_recv() {
                        Ok(ApplyMessage::Progress(update)) => {
                            if update.total > 0 {
                                progress.set_fraction(
                                    (update.done as f64 / update.total as f64).clamp(0.0, 1.0),
                                );
                                let text = format!("{} / {}", update.done, update.total);
                                progress.set_tooltip_text(Some(&text));
                            }
                            status.set_text(&update.label);
                            gtk::glib::ControlFlow::Continue
                        }
                        Ok(ApplyMessage::Done(result)) => {
                            progress.set_visible(false);
                            let callback = on_done_loop.borrow_mut().take();
                            if let Some(callback) = callback {
                                callback(&ui_loop, result);
                            }
                            gtk::glib::ControlFlow::Break
                        }
                        Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                        Err(TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
                    }
                });
            },
        );
    });
}

/// Wire a Cancel button that cancels an ongoing apply or undo.
pub fn connect_cancel_button(button: &gtk::Button, ui: &ApplyUi) {
    let flag = ui.cancel.clone();
    button.connect_clicked(move |_| {
        flag.store(true, Ordering::Relaxed);
    });
}

/// Ask for confirmation, then undo the latest undoable journal plan in a
/// worker thread.
pub fn undo_latest_with_confirm<W, F>(parent: &W, ui: &ApplyUi, on_done: F)
where
    W: IsA<gtk::Window> + Clone + 'static,
    F: FnOnce(&ApplyUi, Result<UndoReport, String>) + 'static,
{
    let latest = Journal::default_path()
        .ok()
        .and_then(|path| Journal::open(&path).ok())
        .and_then(|journal| journal.latest_undoable().ok().flatten());
    let Some(record) = latest else {
        ui.say(&tr("Nothing to undo"));
        return;
    };
    let heading = tr("Undo the last applied plan?");
    let body = format!("{}: {} ({})", tr("Plan"), record.title, record.id);
    let undo_label = tr("Undo");
    let ui_clone = ui.clone();
    let record_id = record.id;
    let record_steps = record.steps.clone();
    let on_done = Rc::new(RefCell::new(Some(on_done)));
    let parent = parent.clone().upcast::<gtk::Window>();
    show_confirm(&parent, &heading, &body, &undo_label, move || {
        let cancel = ui_clone.cancel.clone();
        cancel.store(false, Ordering::Relaxed);
        let status = ui_clone.status.clone();
        let progress = ui_clone.progress.clone();
        progress.set_visible(true);
        progress.set_fraction(0.0);
        let undoing = tr("Undoing...");
        status.set_text(&undoing);
        enum UndoMessage {
            Progress(UndoProgress),
            Done(Result<UndoReport, String>),
        }
        let (sender, receiver) = std::sync::mpsc::channel::<UndoMessage>();
        let sender_work = sender.clone();
        let touched: Vec<PathBuf> = record_steps
            .iter()
            .flat_map(|step| {
                let mut paths = Vec::new();
                paths.push(PathBuf::from(&step.from));
                if !step.to.is_empty() {
                    paths.push(PathBuf::from(&step.to));
                }
                paths
            })
            .collect();
        std::thread::spawn(move || {
            let touched = touched.clone();
            let result = Journal::default_path()
                .and_then(|path| Journal::open(&path))
                .and_then(|journal| {
                    journal.undo(
                        record_id,
                        &mut |update| {
                            let _ = sender_work.send(UndoMessage::Progress(update));
                        },
                        Some(&cancel),
                    )
                });
            if result.is_ok()
                && let Ok(index_dir) = ittai_index::default_index_dir()
            {
                let _ = ittai_index::apply_file_changes(&index_dir, &touched);
            }
            let _ = sender_work.send(UndoMessage::Done(result));
        });
        let ui_loop = ui_clone.clone();
        let on_done_loop = on_done.clone();
        gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
            match receiver.try_recv() {
                Ok(UndoMessage::Progress(update)) => {
                    if update.total > 0 {
                        progress.set_fraction(
                            (update.done as f64 / update.total as f64).clamp(0.0, 1.0),
                        );
                    }
                    status.set_text(&update.label);
                    gtk::glib::ControlFlow::Continue
                }
                Ok(UndoMessage::Done(result)) => {
                    progress.set_visible(false);
                    if let Some(callback) = on_done_loop.borrow_mut().take() {
                        callback(&ui_loop, result);
                    }
                    gtk::glib::ControlFlow::Break
                }
                Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
            }
        });
    });
}

/// Open a folder in the default file manager.
pub fn open_in_file_manager(path: &std::path::Path, on_error: impl Fn(String) + 'static) {
    let file = gtk::gio::File::for_path(path);
    let uri = file.uri();
    if let Err(error) =
        gtk::gio::AppInfo::launch_default_for_uri(&uri, None::<&gtk::gio::AppLaunchContext>)
    {
        on_error(format!("{}: {error}", tr("Cannot open the file manager")));
    }
}

/// File name of a path for display.
pub fn display_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Helper for a labelled row.
pub fn labelled_row(label: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let text = gtk::Label::new(Some(label));
    text.set_xalign(0.0);
    text.set_width_chars(16);
    row.append(&text);
    row.append(widget);
    row
}

/// Receiver used by scan UIs to poll worker progress on the main thread.
pub fn poll<T: 'static>(receiver: Receiver<T>, handler: impl FnMut(T) + 'static) {
    let handler = RefCell::new(handler);
    gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
        loop {
            match receiver.try_recv() {
                Ok(value) => {
                    let mut borrow = handler.borrow_mut();
                    (*borrow)(value);
                }
                Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
                Err(TryRecvError::Disconnected) => return gtk::glib::ControlFlow::Break,
            }
        }
    });
}
