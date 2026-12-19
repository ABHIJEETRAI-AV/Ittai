//! Calculator window. All math and history logic is in the GUI-free logic crate.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_essentials_logic::calculator::{self as logic, AngleMode, CalcHistory, EvalContext};
use ittai_plugin_sdk::{
    RunRequest, Toast, ToolSettings, ToolWindow, capability_notice, copy_to_clipboard,
    install_standard_shortcuts, open_preferences_window, remember_window_size, section_header, tr,
};
use libadwaita as adw;

use gtk::prelude::*;

const TOOL_ID: &str = "calculator";

const HELP_TITLE: &str = "Calculator help";
const HELP_BODY: &str = "Type an expression and press Enter to evaluate. Escape clears the input.\n\nOperators: + - * / ^ (power), ! (factorial), % (percent).\nFunctions: sin cos tan asin acos atan atan2 sinh cosh tanh ln log log2 sqrt cbrt abs exp floor ceil round min max pow.\nConstants: pi, e, tau, phi. ans holds the last result.\n\nPercent rules: 50% is 0.5. 200 + 10% is 220. 200 - 10% is 180. 200 * 10% is 20. 200 / 10% is 2000.\n\nShortcuts: Enter evaluate, Escape clear, Ctrl+W close, F1 help, Ctrl+, preferences.";

struct Ui {
    window: adw::ApplicationWindow,
    overlay: gtk::Overlay,
    entry: gtk::Entry,
    result: gtk::Label,
    error: gtk::Label,
    angle: gtk::DropDown,
    pad: gtk::Grid,
    history_model: gtk::StringList,
    history: RefCell<CalcHistory>,
    ans: Cell<f64>,
    last_result: RefCell<String>,
    settings: RefCell<ToolSettings>,
}

impl Ui {
    fn current_angle(&self) -> AngleMode {
        if self.angle.selected() == 1 {
            AngleMode::Radians
        } else {
            AngleMode::Degrees
        }
    }

    fn set_error(&self, message: Option<&str>) {
        match message {
            Some(message) => {
                self.error.set_text(message);
                self.error.set_visible(true);
            }
            None => {
                self.error.set_text("");
                self.error.set_visible(false);
            }
        }
    }

    fn refresh_history(&self) {
        let entries = self.history.borrow().entries().to_vec();
        let lines: Vec<String> = entries
            .iter()
            .rev()
            .map(|entry| format!("{} = {}", entry.input, entry.result))
            .collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        self.history_model
            .splice(0, self.history_model.n_items(), &refs);
    }

    fn evaluate(&self) {
        let input = self.entry.text().to_string();
        let context = EvalContext {
            ans: self.ans.get(),
            angle: self.current_angle(),
        };
        match logic::eval(&input, &context) {
            Ok(result) => {
                self.ans.set(result.value);
                self.result.set_text(&result.display);
                *self.last_result.borrow_mut() = result.display.clone();
                self.set_error(None);
                let mut history = self.history.borrow_mut();
                if let Err(error) = history.record(&input, &result.display) {
                    drop(history);
                    Toast::show(&self.overlay, &error);
                } else {
                    drop(history);
                    self.refresh_history();
                }
            }
            Err(error) => {
                self.result.set_text("");
                self.last_result.borrow_mut().clear();
                self.set_error(Some(&error.to_string()));
            }
        }
    }

    fn insert_pad_text(&self, text: &str) {
        if text == "=" {
            self.evaluate();
            return;
        }
        if text == "C" {
            self.entry.set_text("");
            self.result.set_text("");
            self.last_result.borrow_mut().clear();
            self.set_error(None);
            return;
        }
        let current = self.entry.text().to_string();
        self.entry.set_text(&format!("{current}{text}"));
        self.entry.set_position(-1);
        self.entry.grab_focus();
    }

    fn open_preferences(&self, parent: &gtk::Window) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(16);
        content.set_margin_end(16);

        let history_enabled = self.history.borrow().enabled();
        let history_handle = self.history.clone();
        let model_handle = self.history_model.clone();
        let overlay_handle = self.overlay.clone();
        let settings_handle = self.settings.clone();
        let history_row = ittai_plugin_sdk::ToggleRow::new(
            &tr("Save history"),
            &tr("Store recent calculations locally. Turn off to stop recording."),
            history_enabled,
            move |active| {
                let mut history = history_handle.borrow_mut();
                if let Err(error) = history.set_enabled(active) {
                    Toast::show(&overlay_handle, &error);
                }
                let entries = history.entries().to_vec();
                drop(history);
                let lines: Vec<String> = entries
                    .iter()
                    .rev()
                    .map(|entry| format!("{} = {}", entry.input, entry.result))
                    .collect();
                let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
                model_handle.splice(0, model_handle.n_items(), &refs);
                settings_handle.borrow_mut().set("history_enabled", active);
                let _ = settings_handle.borrow().save();
            },
        );
        content.append(history_row.widget());

        let pad_handle = self.pad.clone();
        let settings_for_pad = self.settings.clone();
        let pad_row = ittai_plugin_sdk::ToggleRow::new(
            &tr("Button pad"),
            &tr("Show on-screen buttons for touch and mouse use."),
            self.pad.is_visible(),
            move |active| {
                pad_handle.set_visible(active);
                settings_for_pad.borrow_mut().set("show_pad", active);
                let _ = settings_for_pad.borrow().save();
            },
        );
        content.append(pad_row.widget());

        let caps = ittai_platform::cached();
        let compositor = caps
            .compositor
            .clone()
            .unwrap_or_else(|| tr("unknown compositor"));
        let notice = gtk::Label::new(Some(&tr(
            "This compositor supports layer-shell. The optional layer-shell build can pin this window.",
        )));
        let show_layer_shell = cfg!(feature = "layer-shell") && caps.layer_shell;
        if show_layer_shell {
            content.append(&notice);
        } else {
            let environment = format!(
                "{} {compositor}. {}",
                tr("Detected compositor:"),
                tr(
                    "GTK 4 has no cross-desktop keep-above API. GNOME and X11 have no public API; wlr-layer-shell compositors can support it."
                )
            );
            let detail = format!(
                "{} {environment}",
                tr("Always on top is not available here.")
            );
            content.append(&capability_notice(
                &tr("Always on top is unavailable"),
                &detail,
                None::<(&str, fn())>,
            ));
        }

        open_preferences_window(parent, &tr("Calculator preferences"), &content);
    }
}

fn build_window(app: &adw::Application, clear_history: bool) -> adw::ApplicationWindow {
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_window = ToolWindow::new(app, &tr("Calculator"), &placeholder);
    let window = tool_window.window().clone();
    remember_window_size(window.upcast_ref::<gtk::Window>(), TOOL_ID, 440, 640);

    let settings = ToolSettings::load(TOOL_ID);
    let mut history = CalcHistory::load();
    if clear_history {
        let _ = history.clear();
    } else if !settings.get_bool("history_enabled", true) {
        let _ = history.set_enabled(false);
    }

    let overlay = gtk::Overlay::new();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_margin_top(16);
    root.set_margin_bottom(16);
    root.set_margin_start(16);
    root.set_margin_end(16);

    let entry = gtk::Entry::new();
    entry.add_css_class("ittai-calc-entry");
    entry.set_placeholder_text(Some(&tr("Type an expression, for example 200 + 10%")));
    entry.set_hexpand(true);
    entry.update_property(&[gtk::accessible::Property::Label(&tr("Expression"))]);
    root.append(&entry);

    let result_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let result = gtk::Label::new(Some(""));
    result.add_css_class("ittai-calc-result");
    result.set_xalign(1.0);
    result.set_hexpand(true);
    result.set_selectable(true);
    result_row.append(&result);
    let copy_button = gtk::Button::from_icon_name("edit-copy-symbolic");
    copy_button.add_css_class("ittai-button");
    copy_button.set_tooltip_text(Some(&tr("Copy result")));
    copy_button.update_property(&[gtk::accessible::Property::Label(&tr("Copy result"))]);
    result_row.append(&copy_button);
    root.append(&result_row);

    let error = gtk::Label::new(Some(""));
    error.add_css_class("ittai-error");
    error.set_xalign(0.0);
    error.set_wrap(true);
    error.set_visible(false);
    root.append(&error);

    let options_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let angle_label = gtk::Label::new(Some(&tr("Angle")));
    angle_label.add_css_class("ittai-setting-description");
    options_row.append(&angle_label);
    let angle_type = gtk::StringList::new(&[&tr("Degrees"), &tr("Radians")]);
    let angle = gtk::DropDown::new(Some(angle_type), gtk::Expression::NONE);
    angle.set_selected(match settings.get_str("angle").as_deref() {
        Some("radians") => 1,
        _ => 0,
    });
    angle.update_property(&[gtk::accessible::Property::Label(&tr("Angle unit"))]);
    options_row.append(&angle);
    let clear_history_button = gtk::Button::with_label(&tr("Clear history"));
    clear_history_button.add_css_class("ittai-button");
    options_row.append(&clear_history_button);
    root.append(&options_row);

    // Optional button pad.
    let pad = gtk::Grid::new();
    pad.add_css_class("ittai-calc-pad");
    pad.set_column_spacing(6);
    pad.set_row_spacing(6);
    pad.set_visible(settings.get_bool("show_pad", false));
    let pad_keys: &[&[&str]] = &[
        &["7", "8", "9", "/", "sin(", "cos("],
        &["4", "5", "6", "*", "tan(", "ln("],
        &["1", "2", "3", "-", "sqrt(", "log("],
        &["0", ".", "%", "+", "^", "("],
        &["pi", "e", "ans", "!", ")", "="],
        &["C", "asin(", "acos(", "atan(", "abs(", "exp("],
    ];
    let holder: Rc<RefCell<Option<Rc<Ui>>>> = Rc::new(RefCell::new(None));
    for (row_index, row) in pad_keys.iter().enumerate() {
        for (col_index, key) in row.iter().enumerate() {
            let button = gtk::Button::with_label(key);
            button.add_css_class("ittai-button");
            button.set_hexpand(true);
            button.update_property(&[gtk::accessible::Property::Label(key)]);
            let key = key.to_string();
            let holder = holder.clone();
            button.connect_clicked(move |_| {
                if let Some(ui) = holder.borrow().as_ref() {
                    ui.insert_pad_text(&key);
                }
            });
            pad.attach(&button, col_index as i32, row_index as i32, 1, 1);
        }
    }
    root.append(&pad);

    root.append(&section_header(&tr("History"), None, None));
    let history_model = gtk::StringList::new(&[]);
    let history_list = gtk::ListView::new(
        Some(gtk::NoSelection::new(Some(history_model.clone()))),
        Some({
            let factory = gtk::SignalListItemFactory::new();
            factory.connect_setup(|_, object| {
                let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let label = gtk::Label::new(Some(""));
                label.set_xalign(0.0);
                label.set_margin_top(6);
                label.set_margin_bottom(6);
                label.set_margin_start(8);
                label.set_margin_end(8);
                label.set_selectable(false);
                item.set_child(Some(&label));
            });
            factory.connect_bind(|_, object| {
                let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let Some(label) = item
                    .child()
                    .and_then(|child| child.downcast::<gtk::Label>().ok())
                else {
                    return;
                };
                if let Some(text) = item
                    .item()
                    .and_then(|item| item.downcast::<gtk::StringObject>().ok())
                {
                    label.set_text(&text.string());
                }
            });
            factory
        }),
    );
    let history_scroller = gtk::ScrolledWindow::new();
    history_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    history_scroller.set_vexpand(true);
    history_scroller.set_min_content_height(120);
    history_scroller.set_child(Some(&history_list));
    root.append(&history_scroller);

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
        entry: entry.clone(),
        result: result.clone(),
        error: error.clone(),
        angle: angle.clone(),
        pad: pad.clone(),
        history_model: history_model.clone(),
        history: RefCell::new(history),
        ans: Cell::new(0.0),
        last_result: RefCell::new(String::new()),
        settings: RefCell::new(settings),
    });
    *holder.borrow_mut() = Some(ui.clone());
    ui.refresh_history();

    entry.connect_activate({
        let ui = ui.clone();
        move |_| ui.evaluate()
    });
    copy_button.connect_clicked({
        let overlay = overlay.clone();
        let last_result = ui.clone();
        move |_| {
            let text = last_result.last_result.borrow().clone();
            if text.is_empty() {
                Toast::show(&overlay, &tr("Nothing to copy"));
            } else {
                copy_to_clipboard(&overlay, &text);
            }
        }
    });
    clear_history_button.connect_clicked({
        let ui = ui.clone();
        let overlay = overlay.clone();
        move |_| {
            let mut history = ui.history.borrow_mut();
            if let Err(error) = history.clear() {
                drop(history);
                Toast::show(&overlay, &error);
            } else {
                drop(history);
                ui.refresh_history();
                Toast::show(&overlay, &tr("History cleared"));
            }
        }
    });
    angle.connect_selected_notify({
        let settings = ui.settings.clone();
        let angle_handle = angle.clone();
        move |_| {
            let mode = if angle_handle.selected() == 1 {
                "radians"
            } else {
                "degrees"
            };
            settings.borrow_mut().set("angle", mode);
            let _ = settings.borrow().save();
        }
    });
    history_list.connect_activate({
        let entry = entry.clone();
        let model = history_model.clone();
        move |_, position| {
            if let Some(line) = model.string(position) {
                let expression = line.split(" = ").next().unwrap_or(&line).to_string();
                entry.set_text(&expression);
                entry.set_position(-1);
                entry.grab_focus();
            }
        }
    });

    // Header quick actions.
    let prefs_ui = ui.clone();
    tool_window.add_header_button("emblem-system-symbolic", &tr("Preferences"), move || {
        prefs_ui.open_preferences(prefs_ui.window.upcast_ref::<gtk::Window>());
    });
    let prefs_for_shortcut = ui.clone();
    install_standard_shortcuts(
        window.upcast_ref::<gtk::Window>(),
        HELP_TITLE,
        HELP_BODY,
        Some(Rc::new(move || {
            prefs_for_shortcut
                .open_preferences(prefs_for_shortcut.window.upcast_ref::<gtk::Window>());
        })),
    );
    entry.grab_focus();
    window
}

/// Handle `run calculator` requests.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        let stdin = match crate::common::read_stdin_limited(64 * 1024) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("calculator: {error}");
                return ExitCode::from(2);
            }
        };
        return match logic::run_headless(&stdin, &request.extra) {
            Ok(value) => {
                match serde_json::to_string(&value) {
                    Ok(text) => println!("{text}"),
                    Err(error) => {
                        eprintln!("calculator: {error}");
                        return ExitCode::FAILURE;
                    }
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("calculator: {error}");
                ExitCode::from(2)
            }
        };
    }
    let clear_history = request.extra.iter().any(|flag| flag == "--clear-history");
    crate::common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Essentials.Calculator",
        move |app| build_window(app, clear_history),
    )
}
