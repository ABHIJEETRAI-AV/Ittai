//! Text Toolbox window. Big transforms, JSON and Markdown preview run on
//! worker threads with real progress and cancel.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use gtk4 as gtk;
use ittai_essentials_logic::text_toolbox::{self as logic, CaseStyle, MAX_INPUT_BYTES};
use ittai_plugin_sdk::{
    RunRequest, Toast, ToolSettings, ToolWindow, accept_file_drop, accept_text_drop,
    install_standard_shortcuts, open_preferences_window, remember_window_size, tr,
};
use libadwaita as adw;

use libadwaita::prelude::*;

const TOOL_ID: &str = "text-toolbox";
const PREVIEW_LIMIT_CHARS: usize = 200_000;

const HELP_TITLE: &str = "Text Toolbox help";
const HELP_BODY: &str = "Paste or drop text into the editor. Counts update as you type.\n\nActions run on a worker thread so the window stays responsive. Long operations show a progress bar and a Cancel button. Cancelling keeps the original text.\n\nButtons: case conversion, remove duplicate lines, trim lines, clean formatting, sort A-Z or Z-A, format JSON, validate JSON (errors show line and column), native Markdown preview, copy text.\n\nShortcuts: Ctrl+W close, F1 help, Ctrl+, preferences.";

enum JobOutcome {
    Text(String),
    Message(String),
    Error(String),
    Cancelled,
}

struct Ui {
    window: adw::ApplicationWindow,
    overlay: gtk::Overlay,
    editor: gtk::TextView,
    preview: gtk::TextView,
    preview_scroller: gtk::ScrolledWindow,
    preview_toggle: gtk::ToggleButton,
    preview_note: gtk::Label,
    stats_label: gtk::Label,
    status_label: gtk::Label,
    progress_bar: gtk::ProgressBar,
    spinner: gtk::Spinner,
    progress_row: gtk::Box,
    action_box: gtk::Box,
    settings: RefCell<ToolSettings>,
    busy: Cell<bool>,
    job_id: Cell<u64>,
    current_cancel: RefCell<Option<Arc<AtomicBool>>>,
    applying: Cell<bool>,
    preview_scheduled: Cell<bool>,
    stats_scheduled: Cell<bool>,
    stats_generation: Cell<u64>,
}

impl Ui {
    fn current_text(&self) -> String {
        let buffer = self.editor.buffer();
        buffer
            .text(&buffer.start_iter(), &buffer.end_iter(), false)
            .to_string()
    }

    fn set_editor_text(&self, text: &str) {
        self.applying.set(true);
        self.editor.buffer().set_text(text);
        self.applying.set(false);
        self.update_stats_now();
        self.schedule_preview();
    }

    fn refresh_preview(&self) {
        if !self.preview_toggle.is_active() {
            return;
        }
        let mut text = self.current_text();
        let truncated = text.chars().count() > PREVIEW_LIMIT_CHARS;
        if truncated {
            text = text.chars().take(PREVIEW_LIMIT_CHARS).collect();
        }
        let buffer = self.preview.buffer();
        buffer.set_text(&text);
        crate::common::apply_markdown_tags(&buffer, &text);
        self.preview_note.set_visible(truncated);
        if truncated {
            self.preview_note
                .set_text(&tr("Preview is limited to the first 200,000 characters."));
        }
    }

    fn schedule_preview(&self) {
        if !self.preview_toggle.is_active() || self.preview_scheduled.get() {
            return;
        }
        if !self.settings.borrow().get_bool("auto_preview", true) {
            return;
        }
        self.preview_scheduled.set(true);
        let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
        if let Some(ui) = ui {
            gtk::glib::timeout_add_local_once(Duration::from_millis(400), move || {
                ui.preview_scheduled.set(false);
                if !ui.busy.get() {
                    ui.refresh_preview();
                }
            });
        }
    }

    fn update_stats_now(&self) {
        let text = self.current_text();
        self.stats_generation.set(self.stats_generation.get() + 1);
        let generation = self.stats_generation.get();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(logic::stats(&text));
        });
        let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
        if let Some(ui) = ui {
            gtk::glib::timeout_add_local(Duration::from_millis(20), move || {
                match receiver.try_recv() {
                    Ok(stats) => {
                        if ui.stats_generation.get() == generation {
                            let line = format!(
                                "{}: {}   {}: {}   {}: {}   {}: {}",
                                tr("Words"),
                                stats.words,
                                tr("Characters"),
                                stats.chars,
                                tr("Lines"),
                                stats.lines,
                                tr("Sentences"),
                                stats.sentences
                            );
                            ui.stats_label.set_text(&line);
                        }
                        gtk::glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        gtk::glib::ControlFlow::Break
                    }
                }
            });
        }
    }

    fn mark_changed(&self) {
        if self.applying.get() {
            return;
        }
        if !self.stats_scheduled.get() {
            self.stats_scheduled.set(true);
            let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
            if let Some(ui) = ui {
                gtk::glib::timeout_add_local_once(Duration::from_millis(180), move || {
                    ui.stats_scheduled.set(false);
                    ui.update_stats_now();
                });
            }
        }
        self.schedule_preview();
    }

    fn set_busy(&self, busy: bool, label: &str) {
        self.busy.set(busy);
        self.action_box.set_sensitive(!busy);
        self.progress_row.set_visible(busy);
        if busy {
            self.spinner.start();
            self.progress_bar.set_fraction(0.0);
            self.status_label.set_text(label);
        } else {
            self.spinner.stop();
        }
    }

    fn run_job<F>(&self, label: &str, work: F)
    where
        F: FnOnce(Arc<AtomicU32>, Arc<AtomicBool>) -> JobOutcome + Send + 'static,
    {
        if self.busy.get() {
            return;
        }
        self.job_id.set(self.job_id.get() + 1);
        let id = self.job_id.get();
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        *self.current_cancel.borrow_mut() = Some(cancel.clone());
        self.set_busy(true, label);
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_progress = progress.clone();
        let worker_cancel = cancel.clone();
        std::thread::spawn(move || {
            let outcome = work(worker_progress, worker_cancel);
            let _ = sender.send(outcome);
        });
        let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
        let Some(ui) = ui else {
            return;
        };
        gtk::glib::timeout_add_local(Duration::from_millis(50), move || {
            if ui.job_id.get() != id {
                return gtk::glib::ControlFlow::Break;
            }
            let fraction = f64::from(progress.load(Ordering::Relaxed)) / 1000.0;
            ui.progress_bar.set_fraction(fraction.clamp(0.0, 1.0));
            match receiver.try_recv() {
                Ok(outcome) => {
                    ui.finish_job(outcome);
                    gtk::glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    ui.finish_job(JobOutcome::Error(tr("Worker stopped unexpectedly")));
                    gtk::glib::ControlFlow::Break
                }
            }
        });
    }

    fn finish_job(&self, outcome: JobOutcome) {
        *self.current_cancel.borrow_mut() = None;
        self.set_busy(false, "");
        match outcome {
            JobOutcome::Text(text) => {
                self.set_editor_text(&text);
                self.status_label.set_text(&tr("Done"));
                Toast::show(&self.overlay, &tr("Done"));
            }
            JobOutcome::Message(message) => {
                self.status_label.set_text(&message);
                Toast::show(&self.overlay, &message);
            }
            JobOutcome::Error(message) => {
                self.status_label.set_text(&message);
                Toast::show(&self.overlay, &message);
            }
            JobOutcome::Cancelled => {
                self.status_label.set_text(&tr("Cancelled"));
                Toast::show(&self.overlay, &tr("Cancelled"));
            }
        }
    }

    fn start_text_job<F>(&self, label: &str, transform: F)
    where
        F: FnOnce(&str, &mut dyn FnMut(f32) -> bool) -> Option<String> + Send + 'static,
    {
        let text = self.current_text();
        self.run_job(label, move |progress, cancel| {
            let mut report = |fraction: f32| -> bool {
                progress.store(
                    (fraction.clamp(0.0, 1.0) * 1000.0) as u32,
                    Ordering::Relaxed,
                );
                !cancel.load(Ordering::Relaxed)
            };
            match transform(&text, &mut report) {
                Some(text) => JobOutcome::Text(text),
                None => JobOutcome::Cancelled,
            }
        });
    }

    fn format_json_job(&self) {
        let text = self.current_text();
        self.run_job(&tr("Formatting JSON..."), move |progress, cancel| {
            progress.store(300, Ordering::Relaxed);
            if cancel.load(Ordering::Relaxed) {
                return JobOutcome::Cancelled;
            }
            progress.store(700, Ordering::Relaxed);
            match logic::format_json(&text) {
                Ok(formatted) => {
                    progress.store(1000, Ordering::Relaxed);
                    JobOutcome::Text(formatted)
                }
                Err(error) => JobOutcome::Error(format!("{} {error}", tr("Invalid JSON:"))),
            }
        });
    }

    fn validate_json_job(&self) {
        let text = self.current_text();
        self.run_job(&tr("Validating JSON..."), move |progress, cancel| {
            progress.store(400, Ordering::Relaxed);
            if cancel.load(Ordering::Relaxed) {
                return JobOutcome::Cancelled;
            }
            match logic::validate_json(&text) {
                Ok(()) => {
                    progress.store(1000, Ordering::Relaxed);
                    JobOutcome::Message(tr("JSON is valid"))
                }
                Err(error) => JobOutcome::Error(format!("{} {error}", tr("Invalid JSON:"))),
            }
        });
    }

    fn open_preferences(&self, parent: &gtk::Window) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(16);
        content.set_margin_end(16);

        let settings_handle = self.settings.clone();
        let auto = self.settings.borrow().get_bool("auto_preview", true);
        let row = ittai_plugin_sdk::ToggleRow::new(
            &tr("Update preview while typing"),
            &tr(
                "Refresh the Markdown preview after you stop typing. Large previews are limited to 200,000 characters.",
            ),
            auto,
            move |active| {
                settings_handle.borrow_mut().set("auto_preview", active);
                let _ = settings_handle.borrow().save();
            },
        );
        content.append(row.widget());

        let settings_mono = self.settings.clone();
        let editor_handle = self.editor.clone();
        let mono = self.settings.borrow().get_bool("monospace_editor", true);
        let mono_row = ittai_plugin_sdk::ToggleRow::new(
            &tr("Monospace editor"),
            &tr("Use a monospace font for the text editor."),
            mono,
            move |active| {
                if active {
                    editor_handle.add_css_class("ittai-mono-pane");
                } else {
                    editor_handle.remove_css_class("ittai-mono-pane");
                }
                settings_mono.borrow_mut().set("monospace_editor", active);
                let _ = settings_mono.borrow().save();
            },
        );
        content.append(mono_row.widget());

        let info = gtk::Label::new(Some(&tr(
            "Transforms run on a worker thread. Use Cancel to stop a long operation and keep the original text.",
        )));
        info.set_wrap(true);
        info.set_xalign(0.0);
        info.add_css_class("ittai-setting-description");
        content.append(&info);

        open_preferences_window(parent, &tr("Text Toolbox preferences"), &content);
    }
}

thread_local! {
    static UI_HANDLE: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

fn action_button(label: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.add_css_class("ittai-button");
    button.connect_clicked(move |_| on_click());
    button
}

fn build_window(app: &adw::Application, initial_text: Option<String>) -> adw::ApplicationWindow {
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_window = ToolWindow::new(app, &tr("Text Toolbox"), &placeholder);
    let window = tool_window.window().clone();
    remember_window_size(window.upcast_ref::<gtk::Window>(), TOOL_ID, 980, 640);

    let settings = ToolSettings::load(TOOL_ID);
    let overlay = gtk::Overlay::new();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let stats_label = gtk::Label::new(Some(""));
    stats_label.add_css_class("ittai-status");
    stats_label.set_xalign(0.0);
    root.append(&stats_label);

    let action_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let row_one = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let case_type = gtk::StringList::new(&[
        &tr("UPPER CASE"),
        &tr("lower case"),
        &tr("Title Case"),
        &tr("Sentence case"),
        &tr("snake_case"),
        &tr("kebab-case"),
        &tr("camelCase"),
    ]);
    let case_dropdown = gtk::DropDown::new(Some(case_type), gtk::Expression::NONE);
    case_dropdown.set_selected(0);
    case_dropdown.update_property(&[gtk::accessible::Property::Label(&tr("Case style"))]);
    row_one.append(&case_dropdown);

    let apply_case = action_button(&tr("Apply case"), {
        let case_dropdown = case_dropdown.clone();
        move || {
            let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
            let Some(ui) = ui else { return };
            let style = match case_dropdown.selected() {
                0 => CaseStyle::Upper,
                1 => CaseStyle::Lower,
                2 => CaseStyle::Title,
                3 => CaseStyle::Sentence,
                4 => CaseStyle::Snake,
                5 => CaseStyle::Kebab,
                _ => CaseStyle::Camel,
            };
            ui.start_text_job(&tr("Converting case..."), move |text, report| {
                logic::convert_case_progress(text, style, report)
            });
        }
    });
    row_one.append(&apply_case);
    let dedupe = action_button(&tr("Remove duplicate lines"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.start_text_job(&tr("Removing duplicate lines..."), |text, report| {
                logic::remove_duplicate_lines_progress(text, false, false, report)
            });
        }
    });
    row_one.append(&dedupe);
    let trim = action_button(&tr("Trim lines"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.start_text_job(&tr("Trimming lines..."), |text, report| {
                logic::trim_lines_progress(text, report)
            });
        }
    });
    row_one.append(&trim);
    let clean = action_button(&tr("Clean formatting"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.start_text_job(&tr("Cleaning formatting..."), |text, report| {
                logic::clean_formatting_progress(text, report)
            });
        }
    });
    row_one.append(&clean);
    action_box.append(&row_one);

    let row_two = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let sort_asc = action_button(&tr("Sort A-Z"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.start_text_job(&tr("Sorting lines..."), |text, report| {
                logic::sort_lines_progress(text, false, true, report)
            });
        }
    });
    row_two.append(&sort_asc);
    let sort_desc = action_button(&tr("Sort Z-A"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.start_text_job(&tr("Sorting lines..."), |text, report| {
                logic::sort_lines_progress(text, true, true, report)
            });
        }
    });
    row_two.append(&sort_desc);
    let format_json_button = action_button(&tr("Format JSON"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.format_json_job();
        }
    });
    row_two.append(&format_json_button);
    let validate_json_button = action_button(&tr("Validate JSON"), || {
        if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
            ui.validate_json_job();
        }
    });
    row_two.append(&validate_json_button);
    let preview_toggle = gtk::ToggleButton::with_label(&tr("Markdown preview"));
    preview_toggle.add_css_class("ittai-button");
    row_two.append(&preview_toggle);
    action_box.append(&row_two);
    root.append(&action_box);

    let progress_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    progress_row.set_visible(false);
    let spinner = gtk::Spinner::new();
    progress_row.append(&spinner);
    let progress_bar = gtk::ProgressBar::new();
    progress_bar.set_hexpand(true);
    progress_bar.set_valign(gtk::Align::Center);
    progress_row.append(&progress_bar);
    let status_label = gtk::Label::new(Some(""));
    status_label.add_css_class("ittai-status");
    status_label.set_xalign(0.0);
    status_label.set_hexpand(true);
    progress_row.append(&status_label);
    let cancel_button = gtk::Button::with_label(&tr("Cancel"));
    cancel_button.add_css_class("ittai-button");
    progress_row.append(&cancel_button);
    root.append(&progress_row);

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_vexpand(true);
    paned.set_position(560);

    let editor = gtk::TextView::new();
    editor.set_wrap_mode(gtk::WrapMode::WordChar);
    editor.set_left_margin(10);
    editor.set_right_margin(10);
    editor.set_top_margin(10);
    editor.set_bottom_margin(10);
    if settings.get_bool("monospace_editor", true) {
        editor.add_css_class("ittai-mono-pane");
    }
    editor.update_property(&[gtk::accessible::Property::Label(&tr("Text editor"))]);
    let editor_scroller = gtk::ScrolledWindow::new();
    editor_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    editor_scroller.set_hexpand(true);
    editor_scroller.set_child(Some(&editor));
    paned.set_start_child(Some(&editor_scroller));

    let preview = gtk::TextView::new();
    preview.set_editable(false);
    preview.set_cursor_visible(false);
    preview.set_wrap_mode(gtk::WrapMode::WordChar);
    preview.set_left_margin(10);
    preview.set_right_margin(10);
    preview.set_top_margin(10);
    preview.set_bottom_margin(10);
    preview.update_property(&[gtk::accessible::Property::Label(&tr("Markdown preview"))]);
    let preview_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let preview_note = gtk::Label::new(Some(""));
    preview_note.add_css_class("ittai-status");
    preview_note.set_xalign(0.0);
    preview_note.set_wrap(true);
    preview_note.set_visible(false);
    preview_box.append(&preview_note);
    let preview_scroller = gtk::ScrolledWindow::new();
    preview_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    preview_scroller.set_vexpand(true);
    preview_scroller.set_child(Some(&preview));
    preview_box.append(&preview_scroller);
    preview_box.set_size_request(300, -1);
    preview_box.set_visible(false);
    paned.set_end_child(Some(&preview_box));
    root.append(&paned);

    overlay.set_child(Some(&root));
    if let Some(toolbar) = window
        .child()
        .and_then(|child| child.downcast::<adw::ToolbarView>().ok())
    {
        toolbar.set_content(Some(&overlay));
    }

    let ui = Rc::new(Ui {
        window: window.clone(),
        overlay: overlay.clone(),
        editor: editor.clone(),
        preview: preview.clone(),
        preview_scroller: preview_scroller.clone(),
        preview_toggle: preview_toggle.clone(),
        preview_note: preview_note.clone(),
        stats_label: stats_label.clone(),
        status_label: status_label.clone(),
        progress_bar: progress_bar.clone(),
        spinner: spinner.clone(),
        progress_row: progress_row.clone(),
        action_box: action_box.clone(),
        settings: RefCell::new(settings),
        busy: Cell::new(false),
        job_id: Cell::new(0),
        current_cancel: RefCell::new(None),
        applying: Cell::new(false),
        preview_scheduled: Cell::new(false),
        stats_scheduled: Cell::new(false),
        stats_generation: Cell::new(0),
    });
    UI_HANDLE.with(|handle| *handle.borrow_mut() = Some(ui.clone()));

    let _ = &ui.preview_scroller;

    editor.buffer().connect_changed({
        let ui = ui.clone();
        move |_| ui.mark_changed()
    });

    preview_toggle.connect_toggled({
        let ui = ui.clone();
        move |button| {
            let boxed = ui
                .preview_scroller
                .parent()
                .and_then(|parent| parent.downcast::<gtk::Box>().ok());
            if let Some(boxed) = boxed {
                boxed.set_visible(button.is_active());
            }
            if button.is_active() {
                ui.refresh_preview();
            }
        }
    });

    cancel_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            if let Some(cancel) = ui.current_cancel.borrow().as_ref() {
                cancel.store(true, Ordering::Relaxed);
                ui.status_label.set_text(&tr("Cancelling..."));
            }
        }
    });

    let prefs_ui = ui.clone();
    tool_window.add_header_button("emblem-system-symbolic", &tr("Preferences"), move || {
        prefs_ui.open_preferences(prefs_ui.window.upcast_ref::<gtk::Window>());
    });
    let copy_ui = ui.clone();
    tool_window.add_header_button("edit-copy-symbolic", &tr("Copy text"), move || {
        let text = copy_ui.current_text();
        ittai_plugin_sdk::copy_to_clipboard(&copy_ui.overlay, &text);
    });
    install_standard_shortcuts(
        window.upcast_ref::<gtk::Window>(),
        HELP_TITLE,
        HELP_BODY,
        Some(Rc::new(move || {
            if let Some(ui) = UI_HANDLE.with(|h| h.borrow().clone()) {
                ui.open_preferences(ui.window.upcast_ref::<gtk::Window>());
            }
        })),
    );

    accept_text_drop(&overlay, {
        let ui = ui.clone();
        move |text| {
            if ui.busy.get() {
                return;
            }
            ui.set_editor_text(&text);
            Toast::show(&ui.overlay, &tr("Dropped text loaded"));
        }
    });
    accept_file_drop(&overlay, {
        let ui = ui.clone();
        move |files| {
            let Some(path) = files.into_iter().next() else {
                return;
            };
            let Ok(metadata) = std::fs::metadata(&path) else {
                Toast::show(&ui.overlay, &tr("Cannot read dropped file"));
                return;
            };
            if metadata.len() as usize > MAX_INPUT_BYTES {
                Toast::show(&ui.overlay, &tr("Dropped file is larger than 20 MiB"));
                return;
            }
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    ui.set_editor_text(&text);
                    Toast::show(&ui.overlay, &tr("File loaded"));
                }
                Err(_) => Toast::show(&ui.overlay, &tr("Cannot read dropped file")),
            }
        }
    });

    if let Some(text) = initial_text {
        ui.set_editor_text(&text);
    } else {
        ui.update_stats_now();
    }
    editor.grab_focus();
    window
}

/// Handle `run text-toolbox` requests.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        let stdin = match crate::common::read_stdin_limited(MAX_INPUT_BYTES) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("text-toolbox: {error}");
                return ExitCode::from(2);
            }
        };
        return match logic::run_headless(&stdin, &request.extra) {
            Ok(value) => match serde_json::to_string(&value) {
                Ok(text) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("text-toolbox: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("text-toolbox: {error}");
                ExitCode::from(2)
            }
        };
    }
    let initial_text = request.files.first().and_then(|path| {
        let metadata = std::fs::metadata(path).ok()?;
        if metadata.len() as usize > MAX_INPUT_BYTES {
            eprintln!("text-toolbox: {} is larger than 20 MiB", path.display());
            return None;
        }
        std::fs::read_to_string(path).ok()
    });
    crate::common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Essentials.TextToolbox",
        move |app| build_window(app, initial_text),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_limit_is_bounded_for_responsiveness() {
        assert_eq!(PREVIEW_LIMIT_CHARS, 200_000);
        assert!(HELP_BODY.contains("Cancel"));
    }
}
