//! Compact ittai launcher window. Used by the host in resident mode and by
//! the spawned `ittai-launcher` binary.
//!
//! The launcher never opens the dashboard. It asks a provider closure for
//! results per keystroke and calls a launch callback that the host or the
//! spawned binary maps to the host IPC actions.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{Align, Orientation};
use gtk4 as gtk;
use ittai_core::i18n::tr;
use ittai_core::provider::LauncherResult;
use ittai_core::tool::ToolCategory;
use ittai_storage::Logger;
use ittai_ui::{BadgeTone, SearchEntry, ThemeManager, badge, icon_tile};

/// Maximum number of results shown; Ctrl+1..9 maps to the first nine.
pub const RESULT_LIMIT: usize = 9;

/// Query provider callback: `(text, limit)` to result list.
pub type QueryFn = Rc<dyn Fn(&str, usize) -> Vec<LauncherResult>>;
/// Category lookup callback: tool id to category.
pub type CategoryFn = Rc<dyn Fn(&str) -> ToolCategory>;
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
}

/// Callbacks and data the launcher needs. All closures run on the GTK main
/// thread.
pub struct LauncherContext {
    /// Query provider, called on each keystroke with `(text, limit)`.
    pub query: QueryFn,
    /// Category lookup for the icon tile.
    pub category_for: CategoryFn,
    /// Called when the user launches a result or quick action.
    pub on_launch: LaunchFn,
    /// Called when the window is dismissed with Escape or closed.
    pub on_dismiss: DismissFn,
    /// Theme manager attached to the window.
    pub theme: ThemeManager,
}

struct Ui {
    entry: SearchEntry,
    list: gtk::ListBox,
    rows: Vec<(gtk::ListBoxRow, Vec<gtk::Button>)>,
    results: Vec<LauncherResult>,
}

/// Resident or spawned launcher window.
pub struct Launcher {
    window: gtk::Window,
    ui: Rc<RefCell<Ui>>,
    refresh: RefreshFn,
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
        let entry = SearchEntry::new(&tr("Search tools"), &tr("Search tools"), {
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
            "Enter launch · Esc dismiss · Ctrl+1..9 pick · Tab quick actions",
        )));
        hint_label.add_css_class("ittai-launcher-hint-label");
        hint_label.set_xalign(0.0);
        hint_label.set_hexpand(true);
        hint.append(&hint_label);
        layout.append(&hint);

        window.set_child(Some(&layout));

        let ui = Rc::new(RefCell::new(Ui {
            entry,
            list,
            rows: Vec::new(),
            results: Vec::new(),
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
                    ui.entry.text()
                };
                let results = (ctx.query)(&text, RESULT_LIMIT);
                let mut ui = ui.borrow_mut();
                while let Some(child) = ui.list.first_child() {
                    ui.list.remove(&child);
                }
                ui.rows.clear();
                ui.results = results.clone();
                for result in &results {
                    let (row, buttons) =
                        build_row(result, &ctx, ui.list.clone(), window.upcast_ref());
                    ui.list.append(&row);
                    ui.rows.push((row, buttons));
                }
                if let Some((row, _)) = ui.rows.first() {
                    ui.list.select_row(Some(row));
                }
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
                        launch(&window_for_keys, &ctx, request_from_result(&result, None));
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
                            ui_ref.rows.iter().find(|(row, _)| row == &selected)
                        });
                        if let Some((_, buttons)) = selected
                            && let Some(button) = buttons.first()
                        {
                            button.grab_focus();
                            return gtk::glib::Propagation::Stop;
                        }
                        gtk::glib::Propagation::Proceed
                    }
                    gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter | gtk::gdk::Key::ISO_Enter => {
                        let result = {
                            let ui_ref = ui.borrow();
                            ui_ref.list.selected_row().and_then(|selected| {
                                let index =
                                    ui_ref.rows.iter().position(|(row, _)| row == &selected)?;
                                ui_ref.results.get(index).cloned()
                            })
                        };
                        if let Some(result) = result {
                            launch(&window_for_keys, &ctx, request_from_result(&result, None));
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
                        .position(|(candidate, _)| candidate == row)
                        .and_then(|index| ui.results.get(index).cloned())
                };
                if let Some(result) = result {
                    launch(&window_for_rows, &ctx, request_from_result(&result, None));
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
        #[cfg(feature = "layer-shell")]
        apply_layer_shell(&launcher.window);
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

fn request_from_result(result: &LauncherResult, action: Option<&str>) -> LaunchRequest {
    match action {
        Some(action_id) => LaunchRequest::QuickAction {
            tool_id: result.id.clone(),
            action_id: action_id.to_string(),
        },
        None => LaunchRequest::Tool {
            id: result.id.clone(),
        },
    }
}

fn build_row(
    result: &LauncherResult,
    ctx: &Rc<LauncherContext>,
    _list: gtk::ListBox,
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

    let category = (ctx.category_for)(&result.id);
    content.append(&icon_tile(&result.icon, category, false));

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
    for action in &result.quick_actions {
        let button = gtk::Button::with_label(&action.label);
        button.add_css_class("ittai-launcher-action");
        button.set_valign(Align::Center);
        button.update_property(&[gtk::accessible::Property::Label(&action.label)]);
        let request = LaunchRequest::QuickAction {
            tool_id: result.id.clone(),
            action_id: action.id.clone(),
        };
        let ctx = ctx.clone();
        let window = window.clone();
        button.connect_clicked(move |_| {
            launch(&window, &ctx, request.clone());
        });
        content.append(&button);
        buttons.push(button);
    }

    row.set_child(Some(&content));
    (row, buttons)
}

fn move_selection(ui: &Rc<RefCell<Ui>>, delta: i32) {
    let ui = ui.borrow();
    if ui.rows.is_empty() {
        return;
    }
    let current = ui
        .list
        .selected_row()
        .and_then(|selected| ui.rows.iter().position(|(row, _)| row == &selected))
        .map(|index| index as i32)
        .unwrap_or(0);
    let next = (current + delta).clamp(0, ui.rows.len() as i32 - 1) as usize;
    ui.list.select_row(Some(&ui.rows[next].0));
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

fn launch(window: &gtk::Window, ctx: &Rc<LauncherContext>, request: LaunchRequest) {
    (ctx.on_launch)(request);
    window.set_visible(false);
}

fn dismiss(window: &gtk::Window, ctx: &Rc<LauncherContext>) {
    window.set_visible(false);
    (ctx.on_dismiss)();
}

#[cfg(feature = "layer-shell")]
fn apply_layer_shell(window: &gtk::Window) {
    use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

    let caps = ittai_platform::detect();
    if !caps.layer_shell {
        return;
    }
    window.init_layer_shell();
    window.set_namespace(Some("ittai-launcher"));
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, 72);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
}

/// Category lookup table for the launcher.
pub fn category_map(index: &ittai_core::index::ToolIndex) -> Rc<dyn Fn(&str) -> ToolCategory> {
    let map: HashMap<String, ToolCategory> = index
        .tools
        .iter()
        .map(|tool| (tool.id.clone(), tool.category))
        .collect();
    Rc::new(move |id: &str| map.get(id).copied().unwrap_or(ToolCategory::System))
}
