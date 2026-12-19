//! Bulk File Renamer window: live preview with conflict detection, confirmed
//! apply and journal undo.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_fileops::Plan;
use ittai_files_logic::folder_files;
use ittai_files_logic::renamer::{CaseMode, DateSource, RenameOptions, plan_rename};
use ittai_plugin_sdk::{PlanPreview, ToolWindow, tr};
use libadwaita as adw;

use gtk::prelude::*;

use crate::common::{self, ApplyUi};

struct Controls {
    folder: gtk::Entry,
    find: gtk::Entry,
    replace: gtk::Entry,
    regex: gtk::CheckButton,
    case: gtk::DropDown,
    prefix: gtk::Entry,
    suffix: gtk::Entry,
    number: gtk::CheckButton,
    start: gtk::SpinButton,
    step: gtk::SpinButton,
    padding: gtk::SpinButton,
    number_after: gtk::CheckButton,
    extension: gtk::Entry,
    date: gtk::DropDown,
}

impl Controls {
    fn options(&self, padding: usize) -> RenameOptions {
        let case = match self.case.selected() {
            1 => CaseMode::Lower,
            2 => CaseMode::Upper,
            3 => CaseMode::Title,
            4 => CaseMode::Sentence,
            _ => CaseMode::None,
        };
        let date_source = match self.date.selected() {
            1 => Some(DateSource::Modified),
            2 => Some(DateSource::Exif),
            _ => None,
        };
        let text = self.extension.text().to_string();
        RenameOptions {
            find: self.find.text().to_string(),
            replace: self.replace.text().to_string(),
            use_regex: self.regex.is_active(),
            prefix: self.prefix.text().to_string(),
            suffix: self.suffix.text().to_string(),
            numbering: self.number.is_active(),
            number_start: self.start.value() as u64,
            number_step: self.step.value() as u64,
            number_padding: padding,
            number_after: self.number_after.is_active(),
            case,
            new_extension: if text.is_empty() { None } else { Some(text) },
            date_source,
        }
    }
}

fn dropdown(labels: &[String]) -> gtk::DropDown {
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    gtk::DropDown::from_strings(&refs)
}

/// Open the window.
pub fn run(_flags: &[String], dump_widgets: bool) -> ExitCode {
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Files.Renamer",
        dump_widgets,
        build_window,
    )
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let folder = gtk::Entry::new();
    folder.set_placeholder_text(Some(&tr("Folder to rename files in")));
    folder.set_hexpand(true);
    let browse = gtk::Button::with_label(&tr("Choose folder"));
    let folder_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    folder_row.append(&folder);
    folder_row.append(&browse);
    root.append(&folder_row);

    let find = gtk::Entry::new();
    find.set_placeholder_text(Some(&tr("Find text or regex")));
    find.set_hexpand(true);
    let replace = gtk::Entry::new();
    replace.set_placeholder_text(Some(&tr("Replace with")));
    replace.set_hexpand(true);
    let regex = gtk::CheckButton::with_label(&tr("Regular expression"));
    let prefix = gtk::Entry::new();
    prefix.set_placeholder_text(Some(&tr("Prefix")));
    let suffix = gtk::Entry::new();
    suffix.set_placeholder_text(Some(&tr("Suffix")));
    let extension = gtk::Entry::new();
    extension.set_placeholder_text(Some(&tr("New extension, empty keeps it")));
    let case = dropdown(&[
        tr("Keep case"),
        tr("lower case"),
        tr("UPPER CASE"),
        tr("Title Case"),
        tr("Sentence case"),
    ]);
    let date = dropdown(&[
        tr("No date prefix"),
        tr("Date from modified time"),
        tr("Date from EXIF when available"),
    ]);
    let number = gtk::CheckButton::with_label(&tr("Add sequential number"));
    let start = gtk::SpinButton::with_range(0.0, 999_999.0, 1.0);
    start.set_value(1.0);
    let step = gtk::SpinButton::with_range(1.0, 1000.0, 1.0);
    step.set_value(1.0);
    let padding = gtk::SpinButton::with_range(1.0, 12.0, 1.0);
    padding.set_value(3.0);
    let number_after = gtk::CheckButton::with_label(&tr("Number after name"));

    let grid = gtk::Grid::new();
    grid.set_column_spacing(8);
    grid.set_row_spacing(6);
    let mut row = 0;
    for (label, widget) in [
        (tr("Find"), find.clone().upcast::<gtk::Widget>()),
        (tr("Replace"), replace.clone().upcast()),
        (String::new(), regex.clone().upcast()),
        (tr("Prefix"), prefix.clone().upcast()),
        (tr("Suffix"), suffix.clone().upcast()),
        (tr("Case"), case.clone().upcast()),
        (tr("Extension"), extension.clone().upcast()),
        (tr("Date"), date.clone().upcast()),
        (String::new(), number.clone().upcast()),
    ] {
        if !label.is_empty() {
            let caption = gtk::Label::new(Some(&label));
            caption.set_xalign(0.0);
            grid.attach(&caption, 0, row, 1, 1);
        }
        widget.set_hexpand(true);
        grid.attach(&widget, 1, row, 1, 1);
        row += 1;
    }
    let numbers = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let start_label = gtk::Label::new(Some(&tr("Start")));
    numbers.append(&start_label);
    numbers.append(&start);
    let step_label = gtk::Label::new(Some(&tr("Step")));
    numbers.append(&step_label);
    numbers.append(&step);
    let pad_label = gtk::Label::new(Some(&tr("Padding")));
    numbers.append(&pad_label);
    numbers.append(&padding);
    numbers.append(&number_after);
    grid.attach(&numbers, 1, row, 1, 1);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_min_content_height(210);
    scroller.set_child(Some(&grid));
    root.append(&scroller);

    let preview = Rc::new(PlanPreview::new(|| {}, || {}));
    let ui = ApplyUi::attach(&preview);
    root.append(preview.widget());
    root.append(&ui.progress);
    root.append(&ui.status);

    let controls = Controls {
        folder,
        find,
        replace,
        regex,
        case,
        prefix,
        suffix,
        number,
        start,
        step,
        padding,
        number_after,
        extension,
        date,
    };
    let current_folder: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let last_plan: Rc<RefCell<Plan>> = Rc::new(RefCell::new(Plan::default()));
    let preview_handle = preview.clone();
    let ui_handle = ui.clone();
    let controls_ref = Rc::new(controls);

    let refresh: Rc<dyn Fn()> = {
        let current_folder = current_folder.clone();
        let last_plan = last_plan.clone();
        let preview = preview_handle.clone();
        let ui = ui_handle.clone();
        let controls = controls_ref.clone();
        Rc::new(move || {
            let Some(folder) = current_folder.borrow().clone() else {
                preview.clear();
                ui.say(&tr("Choose a folder to see a live preview"));
                return;
            };
            let files = match folder_files(&folder) {
                Ok(files) => files,
                Err(error) => {
                    preview.clear();
                    ui.say(&error);
                    return;
                }
            };
            let options = controls.options(controls.padding.value() as usize);
            match plan_rename(&files, &options) {
                Ok(plan) => {
                    let issues = plan.validate();
                    preview.set_plan(&plan, &issues);
                    let message = format!(
                        "{}: {}   {}: {}",
                        tr("Files"),
                        files.len(),
                        tr("Planned renames"),
                        plan.len()
                    );
                    ui.say(&message);
                    *last_plan.borrow_mut() = plan;
                }
                Err(error) => {
                    preview.clear();
                    ui.say(&error);
                    *last_plan.borrow_mut() = Plan::default();
                }
            }
        })
    };

    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    {
        let current_folder = current_folder.clone();
        let refresh = refresh.clone();
        let folder_entry = controls_ref.folder.clone();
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
        let folder_entry = controls_ref.folder.clone();
        folder_entry.connect_changed(move |entry| {
            let text = entry.text().to_string();
            let path = PathBuf::from(text);
            if path.is_dir() {
                *current_folder.borrow_mut() = Some(path);
            } else {
                *current_folder.borrow_mut() = None;
            }
            refresh();
        });
    }
    {
        let refresh = refresh.clone();
        for entry in [
            &controls_ref.find,
            &controls_ref.replace,
            &controls_ref.prefix,
            &controls_ref.suffix,
            &controls_ref.extension,
        ] {
            let refresh = refresh.clone();
            entry.connect_changed(move |_| refresh());
        }
    }
    for toggle in [
        &controls_ref.regex,
        &controls_ref.number,
        &controls_ref.number_after,
    ] {
        let refresh = refresh.clone();
        toggle.connect_toggled(move |_| refresh());
    }
    for spin in [
        &controls_ref.start,
        &controls_ref.step,
        &controls_ref.padding,
    ] {
        let refresh = refresh.clone();
        spin.connect_value_changed(move |_| refresh());
    }
    for drop in [&controls_ref.case, &controls_ref.date] {
        let refresh = refresh.clone();
        drop.connect_selected_notify(move |_| refresh());
    }

    let plan_getter = {
        let last_plan = last_plan.clone();
        move || Ok(last_plan.borrow().clone())
    };
    let tool_window_for_apply = window_slot.clone();
    // The window is built after the content widgets; use a placeholder parent
    // is not possible, so attach apply after creating ToolWindow.
    let apply_preview = preview_handle.clone();
    let apply_ui = ui.clone();
    let refresh_for_apply = refresh.clone();
    let apply_plan_getter = plan_getter;
    let _ = tool_window_for_apply;

    let title = tr("Bulk File Renamer");
    let tool_window = ToolWindow::new(app, &title, &root);
    let window = tool_window.window().clone();
    *window_slot.borrow_mut() = Some(window.clone());
    tool_window.set_compact(860, 760);
    tool_window.add_header_button("edit-undo-symbolic", &tr("Undo last"), {
        let window = window.clone();
        let ui = ui.clone();
        let refresh = refresh.clone();
        move || {
            let window = window.clone();
            let ui = ui.clone();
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

    common::attach_apply(
        &apply_preview,
        &apply_ui,
        &window,
        apply_plan_getter,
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

    tool_window.window().clone()
}
