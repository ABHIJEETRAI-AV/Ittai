//! Duplicate File Finder window: background scan with progress and cancel,
//! group list, keep rules, Trash preview and apply through fileops.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gtk4 as gtk;
use ittai_fileops::Plan;
use ittai_files_logic::duplicates::{
    DuplicateOptions, KeepRule, ScanProgress, ScanResult, plan_trash, scan,
};
use ittai_files_logic::{flag_value, format_size};
use ittai_plugin_sdk::{PlanPreview, ToolWindow, tr};
use libadwaita as adw;

use adw::prelude::*;

use crate::common::{self, ApplyUi};

struct Widgets {
    folder: gtk::Entry,
    min_size: gtk::SpinButton,
    threads: gtk::SpinButton,
    keep: gtk::DropDown,
    keep_folder: gtk::Entry,
    scan_button: gtk::Button,
    stop_button: gtk::Button,
    summary: gtk::Label,
    store: gtk::gio::ListStore,
}

enum ScanMessage {
    Progress(ScanProgress),
    Done(Result<ScanResult, String>),
}

/// Open the window. `--folder=<path>` prefills the folder.
pub fn run(flags: &[String], dump_widgets: bool) -> ExitCode {
    let prefill = flag_value(flags, "folder").map(PathBuf::from);
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Files.Duplicates",
        dump_widgets,
        move |app| build_window(app, prefill),
    )
}

fn build_window(app: &adw::Application, prefill: Option<PathBuf>) -> adw::ApplicationWindow {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let folder = gtk::Entry::new();
    folder.set_placeholder_text(Some(&tr("Folder to scan for duplicates")));
    folder.set_hexpand(true);
    let browse = gtk::Button::with_label(&tr("Choose folder"));
    let folder_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    folder_row.append(&folder);
    folder_row.append(&browse);
    root.append(&folder_row);

    let min_size = gtk::SpinButton::with_range(0.0, 1_000_000_000_000.0, 1024.0);
    min_size.set_value(1.0);
    min_size.set_tooltip_text(Some(&tr("Ignore files smaller than this many bytes")));
    let threads = gtk::SpinButton::with_range(1.0, 16.0, 1.0);
    threads.set_value(4.0);
    let keep_labels = [tr("Keep newest"), tr("Keep oldest"), tr("Keep in folder")];
    let refs: Vec<&str> = keep_labels.iter().map(String::as_str).collect();
    let keep = gtk::DropDown::from_strings(&refs);
    let keep_folder = gtk::Entry::new();
    keep_folder.set_placeholder_text(Some(&tr("Folder whose copies are kept")));
    keep_folder.set_hexpand(true);
    let keep_folder_button = gtk::Button::with_label(&tr("Choose folder"));
    let keep_folder_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    keep_folder_row.append(&keep_folder);
    keep_folder_row.append(&keep_folder_button);
    let scan_button = gtk::Button::with_label(&tr("Scan for duplicates"));
    scan_button.add_css_class("suggested-action");
    let stop_button = gtk::Button::with_label(&tr("Cancel scan"));
    stop_button.set_sensitive(false);

    let options_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    options_row.append(&common::labelled_row(
        &tr("Minimum size (bytes)"),
        &min_size,
    ));
    options_row.append(&common::labelled_row(&tr("Worker threads"), &threads));
    root.append(&options_row);
    root.append(&common::labelled_row(&tr("Keep rule"), &keep));
    root.append(&keep_folder_row);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&scan_button);
    buttons.append(&stop_button);
    root.append(&buttons);

    let summary = gtk::Label::new(Some(&tr("Choose a folder and scan")));
    summary.set_xalign(0.0);
    summary.set_wrap(true);
    root.append(&summary);

    let store = gtk::gio::ListStore::new::<gtk::StringObject>();
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_selectable(false);
        label.set_margin_top(4);
        label.set_margin_bottom(4);
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let Some(source) = item.item().and_downcast::<gtk::StringObject>() else {
            return;
        };
        let Some(label) = item.child().and_downcast::<gtk::Label>() else {
            return;
        };
        label.set_text(&source.string());
    });
    let list = gtk::ListView::new(
        Some(gtk::SingleSelection::new(Some(store.clone()))),
        Some(factory),
    );
    list.add_css_class("ittai-plan-list");
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_vexpand(true);
    scroller.set_min_content_height(180);
    scroller.set_child(Some(&list));
    root.append(&scroller);

    let preview = Rc::new(PlanPreview::new(|| {}, || {}));
    let ui = ApplyUi::attach(&preview);
    root.append(preview.widget());
    root.append(&ui.progress);
    root.append(&ui.status);

    let widgets = Rc::new(Widgets {
        folder,
        min_size,
        threads,
        keep,
        keep_folder,
        scan_button,
        stop_button,
        summary,
        store,
    });
    let result_slot: Rc<RefCell<Option<ScanResult>>> = Rc::new(RefCell::new(None));
    let last_plan: Rc<RefCell<Plan>> = Rc::new(RefCell::new(Plan::default()));
    let scan_cancel: Rc<RefCell<Arc<AtomicBool>>> =
        Rc::new(RefCell::new(Arc::new(AtomicBool::new(false))));

    let keep_rule = {
        let widgets = widgets.clone();
        move || -> Result<KeepRule, String> {
            match widgets.keep.selected() {
                1 => Ok(KeepRule::Oldest),
                2 => {
                    let text = widgets.keep_folder.text().to_string();
                    if text.trim().is_empty() {
                        Err(tr("Choose the folder whose copies are kept"))
                    } else {
                        Ok(KeepRule::InFolder(PathBuf::from(text)))
                    }
                }
                _ => Ok(KeepRule::Newest),
            }
        }
    };

    let preview_for_refresh = preview.clone();
    let ui_for_refresh = ui.clone();
    let result_for_refresh = result_slot.clone();
    let last_plan_for_refresh = last_plan.clone();
    let keep_rule_refresh = keep_rule.clone();
    let refresh_preview: Rc<dyn Fn()> = Rc::new(move || {
        let Some(result) = result_for_refresh.borrow().clone() else {
            preview_for_refresh.clear();
            *last_plan_for_refresh.borrow_mut() = Plan::default();
            return;
        };
        match keep_rule_refresh() {
            Ok(rule) => match plan_trash(&result, &rule) {
                Ok(plan) => {
                    let issues = plan.validate();
                    preview_for_refresh.set_plan(&plan, &issues);
                    let message = format!(
                        "{}: {}   {}: {}   {}: {}   {}: {}",
                        tr("Duplicate groups"),
                        result.groups.len(),
                        tr("Files"),
                        result.files_scanned,
                        tr("Reclaimable"),
                        format_size(result.reclaimable),
                        tr("Trash operations"),
                        plan.len()
                    );
                    ui_for_refresh.say(&message);
                    *last_plan_for_refresh.borrow_mut() = plan;
                }
                Err(error) => {
                    preview_for_refresh.clear();
                    ui_for_refresh.say(&error);
                }
            },
            Err(error) => {
                preview_for_refresh.clear();
                ui_for_refresh.say(&error);
            }
        }
    });

    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    {
        let widgets = widgets.clone();
        let window_slot = window_slot.clone();
        browse.connect_clicked(move |_| {
            let Some(window) = window_slot.borrow().clone() else {
                return;
            };
            let entry = widgets.folder.clone();
            common::choose_folder(&window, move |path| {
                entry.set_text(&path.display().to_string());
            });
        });
    }
    {
        let widgets = widgets.clone();
        let window_slot = window_slot.clone();
        keep_folder_button.connect_clicked(move |_| {
            let Some(window) = window_slot.borrow().clone() else {
                return;
            };
            let entry = widgets.keep_folder.clone();
            common::choose_folder(&window, move |path| {
                entry.set_text(&path.display().to_string());
            });
        });
    }
    {
        let refresh = refresh_preview.clone();
        widgets.keep.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh_preview.clone();
        widgets.keep_folder.connect_changed(move |_| refresh());
    }

    {
        let widgets_outer = widgets.clone();
        let scan_button = widgets.scan_button.clone();
        let ui = ui.clone();
        let result_slot = result_slot.clone();
        let refresh = refresh_preview.clone();
        let scan_cancel = scan_cancel.clone();
        let window_slot = window_slot.clone();
        scan_button.connect_clicked(move |_| {
            let widgets = widgets_outer.clone();
            let folder_text = widgets.folder.text().to_string();
            let folder = PathBuf::from(folder_text.trim());
            if !folder.is_dir() {
                if common::is_sandboxed()
                    && let Some(window) = window_slot.borrow().clone()
                {
                    // Explain portal folder access instead of a permission error.
                    let entry = widgets.folder.clone();
                    let window_slot_notice = window_slot.clone();
                    let notice = common::sandbox_notice(move || {
                        let window_slot = window_slot_notice.clone();
                        let entry = entry.clone();
                        if let Some(window) = window_slot.borrow().clone() {
                            let entry = entry.clone();
                            common::choose_folder(&window, move |path| {
                                entry.set_text(&path.display().to_string());
                            });
                        }
                    });
                    let title = tr("Folder access in a sandbox");
                    let dialog = adw::AlertDialog::new(Some(&title), None);
                    dialog.set_extra_child(Some(&notice));
                    let close = tr("Close");
                    dialog.add_response("close", &close);
                    dialog.present(Some(&window));
                } else {
                    ui.say(&tr("Choose a folder first"));
                }
                return;
            }
            let options = DuplicateOptions {
                min_size: widgets.min_size.value() as u64,
                threads: widgets.threads.value() as usize,
            };
            let cancel = Arc::new(AtomicBool::new(false));
            *scan_cancel.borrow_mut() = cancel.clone();
            widgets.scan_button.set_sensitive(false);
            widgets.stop_button.set_sensitive(true);
            ui.cancel.store(false, Ordering::Relaxed);
            ui.progress.set_visible(true);
            ui.progress.set_fraction(0.0);
            let scanning = tr("Scanning...");
            ui.say(&scanning);
            *result_slot.borrow_mut() = None;
            widgets.store.remove_all();
            let (sender, receiver) = std::sync::mpsc::channel::<ScanMessage>();
            let sender_work = sender.clone();
            std::thread::spawn(move || {
                let cancel_ref = cancel.clone();
                let mut progress = |update: ScanProgress| {
                    let _ = sender_work.send(ScanMessage::Progress(update));
                };
                let result = scan(&folder, &options, Some(cancel_ref.as_ref()), &mut progress);
                let _ = sender_work.send(ScanMessage::Done(result));
            });
            let widgets_loop = widgets.clone();
            let ui_loop = ui.clone();
            let result_loop = result_slot.clone();
            let refresh_loop = refresh.clone();
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(40), move || {
                match receiver.try_recv() {
                    Ok(ScanMessage::Progress(update)) => {
                        if update.total > 0 {
                            ui_loop.progress.set_fraction(
                                (update.done as f64 / update.total as f64).clamp(0.0, 1.0),
                            );
                            let text =
                                format!("{}: {} / {}", tr(update.phase), update.done, update.total);
                            ui_loop.progress.set_tooltip_text(Some(&text));
                            ui_loop.say(&text);
                        } else {
                            let text = format!("{}...", tr(update.phase));
                            ui_loop.say(&text);
                        }
                        gtk::glib::ControlFlow::Continue
                    }
                    Ok(ScanMessage::Done(result)) => {
                        widgets_loop.scan_button.set_sensitive(true);
                        widgets_loop.stop_button.set_sensitive(false);
                        ui_loop.progress.set_visible(false);
                        match result {
                            Ok(result) => {
                                for group in &result.groups {
                                    let header = format!(
                                        "{} — {} — {} {}",
                                        format_size(group.size),
                                        tr("copies"),
                                        format_size(group.reclaimable()),
                                        tr("reclaimable")
                                    );
                                    widgets_loop.store.append(&gtk::StringObject::new(&header));
                                    for file in &group.files {
                                        let line = format!("  {}", file.path.display());
                                        widgets_loop.store.append(&gtk::StringObject::new(&line));
                                    }
                                }
                                let warning_count = result.warnings.len();
                                let cancelled = result.cancelled;
                                *result_loop.borrow_mut() = Some(result);
                                refresh_loop();
                                if warning_count > 0 {
                                    let warning = format!(
                                        "{}: {}",
                                        tr("Some folders or files could not be read"),
                                        warning_count
                                    );
                                    ui_loop.say(&warning);
                                }
                                if cancelled {
                                    let message = format!(
                                        "{}   {}",
                                        tr("Scan cancelled"),
                                        tr("Results may be incomplete")
                                    );
                                    ui_loop.say(&message);
                                }
                            }
                            Err(error) => {
                                let text = format!("{}: {error}", tr("Scan failed"));
                                ui_loop.say(&text);
                                widgets_loop.summary.set_text(&text);
                            }
                        }
                        gtk::glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        gtk::glib::ControlFlow::Break
                    }
                }
            });
        });
    }
    {
        let scan_cancel = scan_cancel.clone();
        widgets.stop_button.connect_clicked(move |_| {
            scan_cancel.borrow().store(true, Ordering::Relaxed);
        });
    }

    let title = tr("Duplicate File Finder");
    let tool_window = ToolWindow::new(app, &title, &root);
    let window = tool_window.window().clone();
    *window_slot.borrow_mut() = Some(window.clone());
    tool_window.set_compact(900, 840);
    tool_window.add_header_button("edit-undo-symbolic", &tr("Undo last"), {
        let window = window.clone();
        let ui = ui.clone();
        let refresh = refresh_preview.clone();
        move || {
            let refresh = refresh.clone();
            common::undo_latest_with_confirm(&window, &ui, move |ui, result| match result {
                Ok(report) => {
                    let text = format!("{}: {}", tr("Undo finished"), report.undone_steps);
                    ui.say(&text);
                    refresh();
                }
                Err(error) => ui.say(&error),
            });
        }
    });

    let plan_getter = {
        let last_plan = last_plan.clone();
        move || Ok(last_plan.borrow().clone())
    };
    let confirm_cancel = ui.cancel.clone();
    let refresh_for_apply = refresh_preview.clone();
    common::attach_apply(
        &preview,
        &ui,
        &window,
        plan_getter,
        move |ui, result| match result {
            Ok(report) => {
                let text = format!(
                    "{}: {} / {}   {}",
                    tr("Applied steps"),
                    report.applied.len(),
                    report.total_steps,
                    report.partial_state
                );
                ui.say(&text);
                confirm_cancel.store(false, Ordering::Relaxed);
                refresh_for_apply();
            }
            Err(error) => ui.say(&error),
        },
    );

    // Prefill from --folder; scan only when the user clicks Scan.
    if let Some(path) = prefill {
        widgets.folder.set_text(&path.display().to_string());
    }
    window
}
