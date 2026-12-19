//! Smart File Organizer window: TOML rules editor, dry-run preview first,
//! apply only on click and undo from the journal. The launcher quick action
//! opens the Downloads preview and never applies silently.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_fileops::Plan;
use ittai_files_logic::organizer::{
    OrganizerRules, default_rules_toml, ensure_rules_file, plan_organize,
};
use ittai_files_logic::{downloads_dir, flag_value, has_flag, now_unix};
use ittai_plugin_sdk::{PlanPreview, ToolWindow, tr};
use libadwaita as adw;

use gtk::prelude::*;

use crate::common::{self, ApplyUi};

/// Open the window. `--open-downloads` and `--folder=<path>` preselect a
/// folder and show a dry-run preview; nothing is applied.
pub fn run(flags: &[String], dump_widgets: bool) -> ExitCode {
    let prefill = if has_flag(flags, "open-downloads") {
        Some(downloads_dir())
    } else {
        flag_value(flags, "folder").map(PathBuf::from)
    };
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Files.Organizer",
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
    folder.set_placeholder_text(Some(&tr("Folder to organize")));
    folder.set_hexpand(true);
    let browse = gtk::Button::with_label(&tr("Choose folder"));
    let folder_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    folder_row.append(&folder);
    folder_row.append(&browse);
    root.append(&folder_row);

    let rules_title = gtk::Label::new(Some(&tr("Rules (TOML)")));
    rules_title.set_xalign(0.0);
    root.append(&rules_title);

    let buffer = gtk::TextBuffer::new(None);
    let rules_path = ensure_rules_file().ok();
    let text = rules_path
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_else(default_rules_toml);
    buffer.set_text(&text);
    let rules_view = gtk::TextView::with_buffer(&buffer);
    rules_view.set_monospace(true);
    rules_view.set_wrap_mode(gtk::WrapMode::None);
    let rules_scroll = gtk::ScrolledWindow::new();
    rules_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    rules_scroll.set_min_content_height(180);
    rules_scroll.set_child(Some(&rules_view));
    root.append(&rules_scroll);

    let save_button = gtk::Button::with_label(&tr("Save rules"));
    let restore_button = gtk::Button::with_label(&tr("Restore defaults"));
    let preview_button = gtk::Button::with_label(&tr("Dry run preview"));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&save_button);
    buttons.append(&restore_button);
    buttons.append(&preview_button);
    root.append(&buttons);

    let preview = Rc::new(PlanPreview::new(|| {}, || {}));
    let ui = ApplyUi::attach(&preview);
    root.append(preview.widget());
    root.append(&ui.progress);
    root.append(&ui.status);

    let current_folder: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let last_plan: Rc<RefCell<Plan>> = Rc::new(RefCell::new(Plan::default()));

    let refresh: Rc<dyn Fn()> = {
        let folder = folder.clone();
        let buffer = buffer.clone();
        let current_folder = current_folder.clone();
        let last_plan = last_plan.clone();
        let preview = preview.clone();
        let ui = ui.clone();
        Rc::new(move || {
            let Some(folder_path) = current_folder.borrow().clone() else {
                preview.clear();
                ui.say(&tr("Choose a folder to see a dry-run preview"));
                return;
            };
            let start = buffer.start_iter();
            let end = buffer.end_iter();
            let rules_text = buffer.text(&start, &end, false).to_string();
            let rules = match OrganizerRules::parse(&rules_text) {
                Ok(rules) => rules,
                Err(error) => {
                    preview.clear();
                    ui.say(&error);
                    return;
                }
            };
            match plan_organize(&folder_path, &rules, now_unix()) {
                Ok(plan) => {
                    let issues = plan.validate();
                    preview.set_plan(&plan, &issues);
                    let message = format!(
                        "{}: {}   {}: {}",
                        tr("Dry run"),
                        folder.display(),
                        tr("Planned operations"),
                        plan.len()
                    );
                    ui.say(&message);
                    *last_plan.borrow_mut() = plan;
                }
                Err(error) => {
                    preview.clear();
                    ui.say(&error);
                }
            }
        })
    };

    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    {
        let current_folder = current_folder.clone();
        let refresh = refresh.clone();
        let folder_entry = folder.clone();
        let window_slot = window_slot.clone();
        browse.connect_clicked(move |_| {
            let Some(window) = window_slot.borrow().clone() else {
                return;
            };
            let current_folder = current_folder.clone();
            let refresh = refresh.clone();
            let folder_entry = folder_entry.clone();
            common::choose_folder(&window, move |path| {
                folder_entry.set_text(&path.display().to_string());
                *current_folder.borrow_mut() = Some(path);
                refresh();
            });
        });
    }
    {
        let current_folder = current_folder.clone();
        let refresh = refresh.clone();
        folder.connect_changed(move |entry| {
            let path = PathBuf::from(entry.text().to_string());
            *current_folder.borrow_mut() = if path.is_dir() { Some(path) } else { None };
            refresh();
        });
    }
    {
        let ui = ui.clone();
        let buffer = buffer.clone();
        save_button.connect_clicked(move |_| {
            let path = match ensure_rules_file() {
                Ok(path) => path,
                Err(error) => {
                    ui.say(&error);
                    return;
                }
            };
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
            match OrganizerRules::parse(&text) {
                Ok(rules) => match rules.to_toml() {
                    Ok(toml_text) => match std::fs::write(&path, toml_text) {
                        Ok(()) => {
                            let message = format!("{}: {}", tr("Rules saved"), path.display());
                            ui.say(&message);
                        }
                        Err(error) => ui.say(&format!("{}: {error}", tr("Cannot save rules"))),
                    },
                    Err(error) => ui.say(&error),
                },
                Err(error) => ui.say(&error),
            }
        });
    }
    {
        let buffer = buffer.clone();
        restore_button.connect_clicked(move |_| {
            buffer.set_text(&default_rules_toml());
        });
    }
    {
        let refresh = refresh.clone();
        preview_button.connect_clicked(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        buffer.connect_changed(move |_| refresh());
    }

    let title = tr("Smart File Organizer");
    let tool_window = ToolWindow::new(app, &title, &root);
    let window = tool_window.window().clone();
    *window_slot.borrow_mut() = Some(window.clone());
    tool_window.set_compact(880, 800);
    tool_window.add_header_button("edit-undo-symbolic", &tr("Undo last"), {
        let window = window.clone();
        let ui = ui.clone();
        let refresh = refresh.clone();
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
    let refresh_for_apply = refresh.clone();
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
                refresh_for_apply();
            }
            Err(error) => ui.say(&error),
        },
    );

    // Prefill and dry-run preview for --open-downloads or --folder.
    if let Some(path) = prefill {
        folder.set_text(&path.display().to_string());
        *current_folder.borrow_mut() = if path.is_dir() { Some(path) } else { None };
        refresh();
    }

    window
}
