//! Compact ittai launcher window. Used by the host in resident mode and by
//! the spawned `ittai-launcher` binary.
//!
//! Tools, apps, settings and answers are queried synchronously on each
//! keystroke. File results stream in from a worker thread and are appended to
//! their own group without delaying the other groups.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use gtk::gio;
use gtk::prelude::*;
use gtk::{Align, Orientation};
use gtk4 as gtk;
use ittai_core::i18n::tr;
use ittai_core::provider::{LauncherAction, LauncherResult, ResultGroup};
use ittai_storage::Logger;
use ittai_ui::{BadgeTone, SearchEntry, ThemeManager, badge, icon_tile};

/// Maximum number of results shown; Ctrl+1..9 maps to the first nine.
pub const RESULT_LIMIT: usize = 24;
/// Maximum number of streamed file rows.
pub const FILE_LIMIT: usize = 12;

/// Query provider callback: `(text, limit)` to result list.
pub type QueryFn = Rc<dyn Fn(&str, usize) -> Vec<LauncherResult>>;
/// Worker-safe file query callback.
pub type FileQueryFn = Arc<dyn Fn(&str, usize) -> Vec<LauncherResult> + Send + Sync>;
/// Optional honest status message for the Files group (not ready / building).
pub type StatusFn = Rc<dyn Fn(&str) -> Option<String>>;
/// Launch callback.
pub type LaunchFn = Rc<dyn Fn(LaunchRequest)>;
/// Dismiss callback.
pub type DismissFn = Rc<dyn Fn()>;
/// UI refresh callback.
pub type RefreshFn = Rc<dyn Fn()>;

/// Launch intent produced by the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRequest {
    /// Start a tool or plugin executable.
    Tool {
        /// Tool id from the index.
        id: String,
    },
    /// Start a tool with one of its quick actions.
    QuickAction {
        /// Tool id from the index.
        tool_id: String,
        /// Quick action id from the tool spec.
        action_id: String,
    },
    /// Launch a desktop app, optionally a desktop action.
    LaunchApp {
        /// Desktop file id.
        app_id: String,
        /// Desktop action id.
        action_id: Option<String>,
    },
    /// Open a settings panel command.
    LaunchSettings {
        /// Command and arguments.
        command: Vec<String>,
    },
    /// Open a file or folder in the default app.
    OpenPath {
        /// File path.
        path: String,
    },
    /// Run a quick action on a file path.
    FileAction {
        /// Action id such as `open-folder`.
        action_id: String,
        /// File path.
        path: String,
    },
    /// Copy text to the clipboard.
    Clipboard {
        /// Text to copy.
        text: String,
    },
    /// Run a system action (`lock` or `suspend`).
    SystemAction {
        /// Action command.
        command: String,
    },
}

/// Callbacks and data the launcher needs. All closures run on the GTK main
/// thread except `query_files`.
pub struct LauncherContext {
    /// Instant providers: tools, apps, settings and answers.
    pub query: QueryFn,
    /// File provider, run on a worker thread so it never blocks the window.
    pub query_files: FileQueryFn,
    /// Returns a message while the file index is missing or building.
    pub files_status: StatusFn,
    /// Called when the user launches a result or quick action.
    pub on_launch: LaunchFn,
    /// Called when the window is dismissed with Escape or closed.
    pub on_dismiss: DismissFn,
    /// Theme manager attached to the window.
    pub theme: ThemeManager,
}

struct RowEntry {
    row: gtk::ListBoxRow,
    buttons: Vec<gtk::Button>,
    result_index: Option<usize>,
}

struct Ui {
    entry: SearchEntry,
    list: gtk::ListBox,
    rows: Vec<RowEntry>,
    instant: Vec<LauncherResult>,
    files: Vec<LauncherResult>,
    results: Vec<LauncherResult>,
    generation: u64,
    query_text: String,
}

/// Resident or spawned launcher window.
pub struct Launcher {
    window: gtk::Window,
    ui: Rc<RefCell<Ui>>,
    refresh: RefreshFn,
}

fn group_label(group: ResultGroup) -> String {
    match group {
        ResultGroup::Tools => tr("Tools"),
        ResultGroup::Apps => tr("Apps"),
        ResultGroup::Settings => tr("Settings"),
        ResultGroup::Files => tr("Files"),
        ResultGroup::Answers => tr("Answers"),
    }
}

fn group_order() -> [ResultGroup; 5] {
    [
        ResultGroup::Tools,
        ResultGroup::Apps,
        ResultGroup::Settings,
        ResultGroup::Files,
        ResultGroup::Answers,
    ]
}

fn render(ui: &mut Ui, ctx: &Rc<LauncherContext>, window: &gtk::Window, text: &str) {
    while let Some(child) = ui.list.first_child() {
        ui.list.remove(&child);
    }
    ui.rows.clear();
    let mut results: Vec<LauncherResult> = Vec::new();
    for group in group_order() {
        let mut group_items: Vec<LauncherResult> = ui
            .instant
            .iter()
            .chain(ui.files.iter())
            .filter(|result| result.group == group)
            .cloned()
            .collect();
        group_items.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        let status = if group == ResultGroup::Files {
            (ctx.files_status)(text)
        } else {
            None
        };
        if group_items.is_empty() && status.is_none() {
            continue;
        }
        let header = gtk::ListBoxRow::new();
        header.add_css_class("ittai-launcher-group");
        header.set_selectable(false);
        header.set_activatable(false);
        let label = gtk::Label::new(Some(&group_label(group)));
        label.add_css_class("ittai-launcher-group-label");
        label.set_xalign(0.0);
        label.set_margin_top(6);
        label.set_margin_bottom(2);
        label.set_margin_start(12);
        header.set_child(Some(&label));
        ui.list.append(&header);
        ui.rows.push(RowEntry {
            row: header,
            buttons: Vec::new(),
            result_index: None,
        });
        if group_items.is_empty()
            && let Some(message) = &status
        {
            {
                let info = gtk::ListBoxRow::new();
                info.set_selectable(false);
                info.set_activatable(false);
                let label = gtk::Label::new(Some(message));
                label.add_css_class("ittai-launcher-status");
                label.set_xalign(0.0);
                label.set_wrap(true);
                label.set_margin_top(4);
                label.set_margin_bottom(6);
                label.set_margin_start(12);
                label.set_margin_end(12);
                info.set_child(Some(&label));
                ui.list.append(&info);
                ui.rows.push(RowEntry {
                    row: info,
                    buttons: Vec::new(),
                    result_index: None,
                });
            }
        }
        for result in group_items {
            let result_index = results.len();
            results.push(result.clone());
            let (row, buttons) = build_row(&result, ctx, window);
            ui.list.append(&row);
            ui.rows.push(RowEntry {
                row,
                buttons,
                result_index: Some(result_index),
            });
        }
        // Show a building note under file rows while files are still coming.
        if group == ResultGroup::Files
            && !ui.rows.is_empty()
            && let Some(message) = &status
        {
            let info = gtk::ListBoxRow::new();
            info.set_selectable(false);
            info.set_activatable(false);
            let label = gtk::Label::new(Some(message));
            label.add_css_class("ittai-launcher-status");
            label.set_xalign(0.0);
            label.set_wrap(true);
            label.set_margin_top(4);
            label.set_margin_bottom(6);
            label.set_margin_start(12);
            label.set_margin_end(12);
            info.set_child(Some(&label));
            ui.list.append(&info);
            ui.rows.push(RowEntry {
                row: info,
                buttons: Vec::new(),
                result_index: None,
            });
        }
    }
    ui.results = results;
    if let Some(entry) = ui.rows.iter().find(|entry| entry.result_index.is_some()) {
        ui.list.select_row(Some(&entry.row));
    }
}

impl Launcher {
    /// Build the hidden or visible launcher window. Pass `app` for the spawned
    /// binary; the host passes `None` for the resident window.
    pub fn new(app: Option<&gtk::Application>, ctx: LauncherContext) -> Self {
        let ctx = Rc::new(ctx);
        let window = match app {
            Some(app) => gtk::ApplicationWindow::builder()
                .application(app)
                .title("ittai")
                .decorated(false)
                .resizable(false)
                .default_width(680)
                .default_height(460)
                .build()
                .upcast::<gtk::Window>(),
            None => gtk::Window::builder()
                .title("ittai")
                .decorated(false)
                .resizable(false)
                .default_width(680)
                .default_height(460)
                .build(),
        };
        window.add_css_class("ittai-launcher");
        window.set_hide_on_close(true);
        ctx.theme.attach_window(&window);

        let layout = gtk::Box::new(Orientation::Vertical, 0);
        layout.add_css_class("ittai-launcher-layout");

        let header = gtk::Box::new(Orientation::Horizontal, 8);
        header.add_css_class("ittai-launcher-header");
        let search_slot: Rc<RefCell<Option<RefreshFn>>> = Rc::new(RefCell::new(None));
        let entry = SearchEntry::new(&tr("Search apps, settings and files"), &tr("Search"), {
            let slot = search_slot.clone();
            move |_| {
                if let Some(callback) = slot.borrow().as_ref() {
                    callback();
                }
            }
        });
        entry.widget().add_css_class("ittai-launcher-entry");
        entry.widget().set_size_request(640, -1);
        header.append(entry.widget());
        layout.append(&header);

        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_min_content_height(320);
        scroller.set_max_content_height(360);
        scroller.set_propagate_natural_height(true);

        let list = gtk::ListBox::new();
        list.add_css_class("ittai-launcher-list");
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.set_activate_on_single_click(true);
        list.update_property(&[gtk::accessible::Property::Label(&tr("Launcher results"))]);
        scroller.set_child(Some(&list));
        layout.append(&scroller);

        let hint = gtk::Box::new(Orientation::Horizontal, 16);
        hint.add_css_class("ittai-launcher-hint");
        let hint_label = gtk::Label::new(Some(&tr(
            "Enter launch · Esc dismiss · Ctrl+1..9 pick · Tab quick actions · f/a/s/t filter",
        )));
        hint_label.add_css_class("ittai-launcher-hint-label");
        hint_label.set_xalign(0.0);
        hint_label.set_hexpand(true);
        hint.append(&hint_label);
        layout.append(&hint);

        let frame = gtk::Box::new(Orientation::Vertical, 0);
        frame.add_css_class("ittai-launcher-frame");
        frame.set_margin_top(6);
        frame.set_margin_start(6);
        frame.set_margin_end(12);
        frame.set_margin_bottom(12);
        frame.append(&layout);
        window.set_child(Some(&frame));

        let ui = Rc::new(RefCell::new(Ui {
            entry,
            list,
            rows: Vec::new(),
            instant: Vec::new(),
            files: Vec::new(),
            results: Vec::new(),
            generation: 0,
            query_text: String::new(),
        }));

        let refresh: Rc<dyn Fn()> = Rc::new({
            let ui = ui.clone();
            let ctx = ctx.clone();
            let window = window.downgrade();
            move || {
                let Some(window) = window.upgrade() else {
                    return;
                };
                let text = {
                    let ui = ui.borrow();
                    ui.entry.text().to_string()
                };
                let instant = (ctx.query)(&text, RESULT_LIMIT);
                let generation = {
                    let mut ui = ui.borrow_mut();
                    ui.generation = ui.generation.wrapping_add(1);
                    ui.instant = instant;
                    ui.files.clear();
                    ui.query_text = text.clone();
                    render(&mut ui, &ctx, &window, &text);
                    ui.generation
                };
                let query_files = ctx.query_files.clone();
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let found = query_files(&text, FILE_LIMIT);
                    let _ = tx.send(found);
                });
                let ui = ui.clone();
                let ctx = ctx.clone();
                let refresh_window = window.clone();
                gtk::glib::timeout_add_local(Duration::from_millis(12), move || {
                    match rx.try_recv() {
                        Ok(found) => {
                            let mut ui_ref = ui.borrow_mut();
                            if ui_ref.generation != generation {
                                return gtk::glib::ControlFlow::Break;
                            }
                            ui_ref.files = found;
                            let text = ui_ref.query_text.clone();
                            render(&mut ui_ref, &ctx, &refresh_window, &text);
                            gtk::glib::ControlFlow::Break
                        }
                        Err(mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                        Err(mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
                    }
                });
            }
        });
        *search_slot.borrow_mut() = Some(refresh.clone());

        // Window-level keys in capture phase so Escape is not consumed by
        // GtkSearchEntry. Buttons keep Enter/Space for their own activation.
        {
            let ui = ui.clone();
            let ctx = ctx.clone();
            let window_for_keys = window.clone();
            let controller = gtk::EventControllerKey::new();
            controller.set_propagation_phase(gtk::PropagationPhase::Capture);
            controller.connect_key_pressed(move |_, key, _, modifiers| {
                if key == gtk::gdk::Key::Escape {
                    dismiss(&window_for_keys, &ctx);
                    return gtk::glib::Propagation::Stop;
                }
                if modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK)
                    && let Some(index) = ctrl_digit(key)
                {
                    let result = {
                        let ui = ui.borrow();
                        ui.results.get(index).cloned()
                    };
                    if let Some(result) = result {
                        launch_result(&window_for_keys, &ctx, &result, None);
                        return gtk::glib::Propagation::Stop;
                    }
                }
                let focused = gtk::prelude::GtkWindowExt::focus(&window_for_keys);
                let focus_is_button = focused
                    .as_ref()
                    .and_then(|widget| widget.clone().downcast::<gtk::Button>().ok())
                    .is_some();
                if focus_is_button {
                    return gtk::glib::Propagation::Proceed;
                }
                match key {
                    gtk::gdk::Key::Up | gtk::gdk::Key::KP_Up => {
                        move_selection(&ui, -1);
                        gtk::glib::Propagation::Stop
                    }
                    gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down => {
                        move_selection(&ui, 1);
                        gtk::glib::Propagation::Stop
                    }
                    gtk::gdk::Key::Tab
                        if !modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) =>
                    {
                        let ui_ref = ui.borrow();
                        let selected = ui_ref.list.selected_row().and_then(|selected| {
                            ui_ref.rows.iter().find(|entry| entry.row == selected)
                        });
                        if let Some(entry) = selected
                            && let Some(button) = entry.buttons.first()
                        {
                            button.grab_focus();
                            return gtk::glib::Propagation::Stop;
                        }
                        gtk::glib::Propagation::Proceed
                    }
                    gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter | gtk::gdk::Key::ISO_Enter => {
                        let result = selected_result(&ui);
                        if let Some(result) = result {
                            launch_result(&window_for_keys, &ctx, &result, None);
                        }
                        gtk::glib::Propagation::Stop
                    }
                    _ => gtk::glib::Propagation::Proceed,
                }
            });
            window.add_controller(controller);
        }

        // Row activation with the mouse.
        {
            let ui = ui.clone();
            let ctx = ctx.clone();
            let window_for_rows = window.clone();
            let list_for_rows = ui.borrow().list.clone();
            list_for_rows.connect_row_activated(move |_, row| {
                let result = {
                    let ui = ui.borrow();
                    ui.rows
                        .iter()
                        .find(|entry| &entry.row == row)
                        .and_then(|entry| entry.result_index)
                        .and_then(|index| ui.results.get(index).cloned())
                };
                if let Some(result) = result {
                    launch_result(&window_for_rows, &ctx, &result, None);
                }
            });
        }

        // Closing the window dismisses instead of destroying it.
        {
            let ctx = ctx.clone();
            window.connect_close_request(move |window| {
                window.set_visible(false);
                (ctx.on_dismiss)();
                gtk::glib::Propagation::Stop
            });
        }

        let launcher = Self {
            window,
            ui,
            refresh,
        };
        launcher.refresh();
        launcher
    }

    /// The underlying window.
    pub fn window(&self) -> &gtk::Window {
        &self.window
    }

    /// Whether the window is currently visible.
    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    /// Show and focus the entry. `started_us` is the monotonic timestamp from
    /// `ittai toggle` in microseconds. The latency line is written to
    /// `logger` once GTK reports the entry focus state.
    pub fn show(
        &self,
        started_us: Option<i64>,
        activation_token: &str,
        mode: &str,
        logger: Option<Logger>,
    ) {
        if !activation_token.is_empty() {
            self.window.set_startup_id(activation_token);
        }
        self.ui.borrow().entry.set_text("");
        (self.refresh)();
        self.window.present();
        self.ui.borrow().entry.widget().grab_focus();
        if let Some(started_us) = started_us {
            let entry = self.ui.borrow().entry.widget().clone();
            let window = self.window.clone();
            let mode = mode.to_string();
            let renderer = std::env::var("GSK_RENDERER").unwrap_or_else(|_| "default".into());
            let wait_started = gtk::glib::monotonic_time();
            gtk::glib::timeout_add_local(Duration::from_millis(1), move || {
                let mut focused = focus_is_in_entry(&window, &entry);
                if !focused && gtk::glib::monotonic_time() - wait_started < 500_000 {
                    // GTK can need one map cycle before grab_focus sticks on
                    // an X server without a window manager.
                    entry.grab_focus();
                    focused = focus_is_in_entry(&window, &entry);
                }
                let now = gtk::glib::monotonic_time();
                let waited = now - wait_started;
                if focused || waited >= 500_000 {
                    let elapsed = now.saturating_sub(started_us).max(0);
                    let active = window.is_active();
                    if let Some(logger) = &logger {
                        logger.info(&format!(
                            "launcher latency_us={elapsed} mode={mode} renderer={renderer} focused={focused} active={active}"
                        ));
                    }
                    gtk::glib::ControlFlow::Break
                } else {
                    gtk::glib::ControlFlow::Continue
                }
            });
        }
    }

    /// Hide the launcher window.
    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    /// Reset and rebuild results without showing the window.
    pub fn refresh(&self) {
        (self.refresh)();
    }
}

/// Check whether the keyboard focus widget is the entry or one of its
/// internal children (`GtkSearchEntry` focuses a `GtkText` child).
fn focus_is_in_entry(window: &gtk::Window, entry: &gtk::SearchEntry) -> bool {
    if entry.has_focus() || entry.is_focus() {
        return true;
    }
    let entry_widget = entry.clone().upcast::<gtk::Widget>();
    let mut current = gtk::prelude::GtkWindowExt::focus(window);
    while let Some(widget) = current {
        if widget == entry_widget {
            return true;
        }
        current = widget.parent();
    }
    false
}

fn selected_result(ui: &Rc<RefCell<Ui>>) -> Option<LauncherResult> {
    let ui_ref = ui.borrow();
    let selected = ui_ref.list.selected_row()?;
    let entry = ui_ref.rows.iter().find(|entry| entry.row == selected)?;
    let index = entry.result_index?;
    ui_ref.results.get(index).cloned()
}

fn request_for_action(result: &LauncherResult, action: &LauncherAction) -> LaunchRequest {
    let arg = |index: usize| action.arguments.get(index).cloned().unwrap_or_default();
    match result.group {
        ResultGroup::Tools => {
            if result.primary_action.id == action.id {
                LaunchRequest::Tool {
                    id: result.id.clone(),
                }
            } else {
                LaunchRequest::QuickAction {
                    tool_id: result.id.clone(),
                    action_id: action.id.clone(),
                }
            }
        }
        ResultGroup::Apps => match action.id.as_str() {
            "launch" => LaunchRequest::LaunchApp {
                app_id: arg(0),
                action_id: None,
            },
            "launch-action" => LaunchRequest::LaunchApp {
                app_id: arg(0),
                action_id: Some(arg(1)),
            },
            other if other.starts_with("action:") => LaunchRequest::LaunchApp {
                app_id: result.id.clone(),
                action_id: Some(other.trim_start_matches("action:").to_string()),
            },
            _ => LaunchRequest::LaunchApp {
                app_id: result.id.clone(),
                action_id: None,
            },
        },
        ResultGroup::Settings => LaunchRequest::LaunchSettings {
            command: action.arguments.clone(),
        },
        ResultGroup::Files => match action.id.as_str() {
            "open" => LaunchRequest::OpenPath {
                path: result.id.clone(),
            },
            "copy-path" => LaunchRequest::Clipboard {
                text: result.id.clone(),
            },
            "quick-look" => LaunchRequest::FileAction {
                action_id: "quick-look".into(),
                path: result.id.clone(),
            },
            "rename" => LaunchRequest::FileAction {
                action_id: "rename".into(),
                path: result.id.clone(),
            },
            "trash" => LaunchRequest::FileAction {
                action_id: "trash".into(),
                path: result.id.clone(),
            },
            other => LaunchRequest::FileAction {
                action_id: other.to_string(),
                path: result.id.clone(),
            },
        },
        ResultGroup::Answers => match action.id.as_str() {
            "system" => LaunchRequest::SystemAction { command: arg(0) },
            _ => LaunchRequest::Clipboard { text: arg(0) },
        },
    }
}

fn launch_result(
    window: &gtk::Window,
    ctx: &Rc<LauncherContext>,
    result: &LauncherResult,
    action: Option<&LauncherAction>,
) {
    let chosen = action.unwrap_or(&result.primary_action);
    let request = request_for_action(result, chosen);
    if let LaunchRequest::FileAction { action_id, path } = &request
        && action_id == "trash"
    {
        confirm_trash(window, ctx, result, path.clone());
        return;
    }
    (ctx.on_launch)(request);
    window.set_visible(false);
}

fn confirm_trash(
    window: &gtk::Window,
    ctx: &Rc<LauncherContext>,
    result: &LauncherResult,
    path: String,
) {
    let dialog = gtk::AlertDialog::builder()
        .message(tr("Move to Trash?"))
        .detail(format!(
            "{}\n\n{}",
            result.title,
            tr("The file goes to the desktop Trash. You can restore it from there.")
        ))
        .buttons([tr("Cancel"), tr("Move to Trash")])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build();
    let ctx = ctx.clone();
    let window = window.clone();
    let result = result.clone();
    let dialog_parent = window.clone();
    dialog.choose(
        Some(&dialog_parent),
        None::<&gio::Cancellable>,
        move |response| {
            if response == Ok(1) {
                let request = request_for_action(
                    &result,
                    &LauncherAction {
                        id: "trash".into(),
                        label: String::new(),
                        arguments: vec![path],
                    },
                );
                (ctx.on_launch)(request);
                window.set_visible(false);
            }
        },
    );
}

fn build_row(
    result: &LauncherResult,
    ctx: &Rc<LauncherContext>,
    window: &gtk::Window,
) -> (gtk::ListBoxRow, Vec<gtk::Button>) {
    let row = gtk::ListBoxRow::new();
    row.add_css_class("ittai-launcher-row");
    row.update_property(&[gtk::accessible::Property::Label(&format!(
        "{}: {} ({})",
        result.title, result.subtitle, result.origin_badge
    ))]);

    let content = gtk::Box::new(Orientation::Horizontal, 12);
    content.set_margin_top(8);
    content.set_margin_bottom(8);
    content.set_margin_start(12);
    content.set_margin_end(12);

    content.append(&icon_tile(&result.icon, false));

    let text = gtk::Box::new(Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(Align::Center);
    let title = gtk::Label::new(Some(&result.title));
    title.add_css_class("ittai-launcher-title");
    title.set_xalign(0.0);
    text.append(&title);
    let subtitle = gtk::Label::new(Some(&result.subtitle));
    subtitle.add_css_class("ittai-launcher-subtitle");
    subtitle.set_xalign(0.0);
    subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
    text.append(&subtitle);
    content.append(&text);

    content.append(&badge(&result.origin_badge, BadgeTone::Muted));

    let mut buttons = Vec::new();
    let all = &result.quick_actions;
    if all.len() <= 2 {
        for action in all {
            let button = gtk::Button::with_label(&action.label);
            button.add_css_class("ittai-launcher-action");
            button.set_valign(Align::Center);
            button.update_property(&[gtk::accessible::Property::Label(&action.label)]);
            let result_clone = result.clone();
            let action_clone = action.clone();
            let ctx = ctx.clone();
            let window = window.clone();
            button.connect_clicked(move |_| {
                launch_result(&window, &ctx, &result_clone, Some(&action_clone));
            });
            content.append(&button);
            buttons.push(button);
        }
    } else {
        let menu = gtk::MenuButton::new();
        menu.set_label(&tr("Actions"));
        menu.add_css_class("ittai-launcher-action");
        menu.set_valign(Align::Center);
        let popover = gtk::Popover::new();
        let list = gtk::Box::new(Orientation::Vertical, 4);
        list.set_margin_top(8);
        list.set_margin_bottom(8);
        list.set_margin_start(8);
        list.set_margin_end(8);
        for action in all {
            let button = gtk::Button::with_label(&action.label);
            button.add_css_class("ittai-launcher-action");
            button.update_property(&[gtk::accessible::Property::Label(&action.label)]);
            let result_clone = result.clone();
            let action_clone = action.clone();
            let ctx = ctx.clone();
            let window = window.clone();
            let popover_clone = popover.clone();
            button.connect_clicked(move |_| {
                popover_clone.popdown();
                launch_result(&window, &ctx, &result_clone, Some(&action_clone));
            });
            list.append(&button);
            buttons.push(button);
        }
        popover.set_child(Some(&list));
        menu.set_popover(Some(&popover));
        content.append(&menu);
    }

    row.set_child(Some(&content));
    (row, buttons)
}

fn move_selection(ui: &Rc<RefCell<Ui>>, delta: i32) {
    let ui = ui.borrow();
    let selectable: Vec<usize> = ui
        .rows
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.result_index.is_some())
        .map(|(index, _)| index)
        .collect();
    if selectable.is_empty() {
        return;
    }
    let current_pos = ui
        .list
        .selected_row()
        .and_then(|selected| {
            ui.rows
                .iter()
                .position(|entry| entry.row == selected)
                .and_then(|row_index| selectable.iter().position(|index| *index == row_index))
        })
        .unwrap_or(0) as i32;
    let next = (current_pos + delta).clamp(0, selectable.len() as i32 - 1) as usize;
    ui.list.select_row(Some(&ui.rows[selectable[next]].row));
}

fn ctrl_digit(key: gtk::gdk::Key) -> Option<usize> {
    let name = key.name()?;
    if name.len() == 1 {
        let ch = name.as_str().chars().next()?;
        if ('1'..='9').contains(&ch) {
            return Some(ch as usize - '1' as usize);
        }
    }
    None
}

fn dismiss(window: &gtk::Window, ctx: &Rc<LauncherContext>) {
    window.set_visible(false);
    (ctx.on_dismiss)();
}
