//! Unit Converter window: live conversions, swap, copy and dropped text
//! queries such as `5 km in miles`.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_essentials_logic::unit_converter::{self as logic, Category, UnitDef};
use ittai_plugin_sdk::{
    RunRequest, Toast, ToolSettings, ToolWindow, accept_text_drop, copy_to_clipboard,
    install_standard_shortcuts, open_preferences_window, remember_window_size, tr,
};
use libadwaita as adw;

use libadwaita::prelude::*;

const TOOL_ID: &str = "unit-converter";

const HELP_TITLE: &str = "Unit Converter help";
const HELP_BODY: &str = "Choose a category, enter a value, and pick the source and target units. The result updates as you type.\n\nUse the swap button to reverse the direction and the copy button to copy the result with its symbol.\n\nYou can drop text like 5 km in miles onto the window to load that conversion.\n\nData storage units are labeled decimal (1000) or binary (1024). Temperature conversions are offset-aware.\n\nCurrency conversion is not included: exchange rates need the network. An optional plugin can fetch rates on request.\n\nShortcuts: Ctrl+W close, F1 help, Ctrl+, preferences.";

fn default_pair(category: Category) -> (&'static str, &'static str) {
    match category {
        Category::Length => ("km", "mi"),
        Category::Weight => ("kg", "lb"),
        Category::Temperature => ("c", "f"),
        Category::Area => ("ha", "acre"),
        Category::Volume => ("l", "gal"),
        Category::Speed => ("kmh", "mph"),
        Category::DataStorage => ("gb", "gib"),
        Category::Time => ("h", "min"),
        Category::Pressure => ("bar", "psi"),
    }
}

struct Ui {
    window: adw::ApplicationWindow,
    overlay: gtk::Overlay,
    settings: RefCell<ToolSettings>,
    category_dropdown: gtk::DropDown,
    from_dropdown: gtk::DropDown,
    to_dropdown: gtk::DropDown,
    entry: gtk::Entry,
    result_label: gtk::Label,
    detail_label: gtk::Label,
    units: RefCell<Vec<&'static UnitDef>>,
    updating: Cell<bool>,
}

impl Ui {
    fn category(&self) -> Category {
        let index = self.category_dropdown.selected() as usize;
        Category::all()
            .get(index)
            .copied()
            .unwrap_or(Category::Length)
    }

    fn selected_from(&self) -> Option<&'static UnitDef> {
        let index = self.from_dropdown.selected() as usize;
        self.units.borrow().get(index).copied()
    }

    fn selected_to(&self) -> Option<&'static UnitDef> {
        let index = self.to_dropdown.selected() as usize;
        self.units.borrow().get(index).copied()
    }

    fn fill_units(&self, category: Category, from_id: &str, to_id: &str) {
        let units = logic::units_in(category);
        let labels: Vec<String> = units.iter().map(|unit| unit.display_label()).collect();
        let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let list = gtk::StringList::new(&label_refs);
        self.updating.set(true);
        self.from_dropdown.set_model(Some(&list));
        self.to_dropdown.set_model(Some(&list));
        let from_index = units
            .iter()
            .position(|unit| unit.id == from_id)
            .unwrap_or(0) as u32;
        let to_index = units
            .iter()
            .position(|unit| unit.id == to_id)
            .unwrap_or(usize::from(units.len() > 1)) as u32;
        self.from_dropdown.set_selected(from_index);
        self.to_dropdown.set_selected(to_index);
        *self.units.borrow_mut() = units;
        self.updating.set(false);
    }

    fn save_units(&self) {
        let mut settings = self.settings.borrow_mut();
        settings.set("category", self.category().id());
        if let Some(from) = self.selected_from() {
            settings.set("from", from.id);
        }
        if let Some(to) = self.selected_to() {
            settings.set("to", to.id);
        }
        let _ = settings.save();
    }

    fn update(&self) {
        let text = self.entry.text().to_string();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.result_label.set_text("");
            self.detail_label.set_text("");
            return;
        }
        let Ok(value) = trimmed.replace(',', ".").parse::<f64>() else {
            self.result_label.set_text(&tr("-"));
            self.detail_label.set_text(&tr("Enter a number"));
            return;
        };
        if !value.is_finite() {
            self.result_label.set_text(&tr("-"));
            self.detail_label.set_text(&tr("Number is too large"));
            return;
        }
        let (Some(from), Some(to)) = (self.selected_from(), self.selected_to()) else {
            self.result_label.set_text("");
            self.detail_label.set_text("");
            return;
        };
        match logic::convert(value, from, to) {
            Ok(result) => {
                let formatted = ittai_essentials_logic::calculator::format_value(result);
                self.result_label
                    .set_text(&format!("{formatted} {}", to.symbol));
                let detail = if self.settings.borrow().get_bool("show_details", true) {
                    format!(
                        "{} {} {} = {} {}",
                        ittai_essentials_logic::calculator::format_value(value),
                        from.symbol,
                        tr("equals"),
                        formatted,
                        to.symbol
                    )
                } else {
                    String::new()
                };
                self.detail_label.set_text(&detail);
            }
            Err(error) => {
                self.result_label.set_text(&tr("-"));
                self.detail_label.set_text(&error);
            }
        }
    }

    fn result_for_copy(&self) -> String {
        let result = self.result_label.text().to_string();
        if result.is_empty() || result == "-" {
            String::new()
        } else {
            result
        }
    }

    fn apply_query(&self, text: &str) -> bool {
        let conversion = match logic::parse_query(text) {
            Ok(conversion) => conversion,
            Err(error) => {
                Toast::show(&self.overlay, &error);
                return false;
            }
        };
        let category = Category::all()
            .iter()
            .copied()
            .find(|category| category.id() == conversion.category)
            .unwrap_or(Category::Length);
        let category_index = Category::all()
            .iter()
            .position(|item| *item == category)
            .unwrap_or(0) as u32;
        self.updating.set(true);
        self.category_dropdown.set_selected(category_index);
        self.fill_units(category, &conversion.from, &conversion.to);
        self.entry
            .set_text(&ittai_essentials_logic::calculator::format_value(
                conversion.value,
            ));
        self.updating.set(false);
        self.save_units();
        self.update();
        true
    }

    fn open_preferences(&self, parent: &gtk::Window) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(16);
        content.set_margin_end(16);

        let settings = self.settings.clone();
        let detail_label = self.detail_label.clone();
        let show = self.settings.borrow().get_bool("show_details", true);
        let row = ittai_plugin_sdk::ToggleRow::new(
            &tr("Show conversion details"),
            &tr("Show the full equation under the result."),
            show,
            move |active| {
                detail_label.set_visible(active);
                settings.borrow_mut().set("show_details", active);
                let _ = settings.borrow().save();
            },
        );
        content.append(row.widget());

        let info = gtk::Label::new(Some(&tr(
            "Currency conversion is not included because exchange rates need the network. An optional plugin can fetch rates when you ask.",
        )));
        info.set_wrap(true);
        info.set_xalign(0.0);
        info.add_css_class("ittai-setting-description");
        content.append(&info);

        open_preferences_window(parent, &tr("Unit Converter preferences"), &content);
    }
}

thread_local! {
    static UI_HANDLE: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_window = ToolWindow::new(app, &tr("Unit Converter"), &placeholder);
    let window = tool_window.window().clone();
    remember_window_size(window.upcast_ref::<gtk::Window>(), TOOL_ID, 720, 460);

    let settings = ToolSettings::load(TOOL_ID);
    let overlay = gtk::Overlay::new();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
    root.set_margin_top(20);
    root.set_margin_bottom(20);
    root.set_margin_start(24);
    root.set_margin_end(24);

    let category_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let category_label = gtk::Label::new(Some(&tr("Category")));
    category_row.append(&category_label);
    let category_labels: Vec<String> = Category::all()
        .iter()
        .map(|category| tr(category.label()))
        .collect();
    let category_refs: Vec<&str> = category_labels.iter().map(String::as_str).collect();
    let category_list = gtk::StringList::new(&category_refs);
    let category_dropdown = gtk::DropDown::new(Some(category_list), gtk::Expression::NONE);
    category_dropdown.set_hexpand(true);
    category_row.append(&category_dropdown);
    root.append(&category_row);

    let conversion_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(&tr("Value, e.g. 5")));
    entry.set_width_chars(10);
    entry.set_max_width_chars(14);
    entry.update_property(&[gtk::accessible::Property::Label(&tr("Value"))]);
    conversion_row.append(&entry);

    let empty_list = gtk::StringList::new(&[]);
    let from_dropdown = gtk::DropDown::new(Some(empty_list.clone()), gtk::Expression::NONE);
    from_dropdown.set_hexpand(true);
    from_dropdown.update_property(&[gtk::accessible::Property::Label(&tr("From unit"))]);
    conversion_row.append(&from_dropdown);

    let swap_button = gtk::Button::from_icon_name("media-playlist-repeat-symbolic");
    swap_button.set_tooltip_text(Some(&tr("Swap units")));
    swap_button.add_css_class("ittai-button");
    swap_button.update_property(&[gtk::accessible::Property::Label(&tr("Swap units"))]);
    conversion_row.append(&swap_button);

    let to_dropdown = gtk::DropDown::new(Some(empty_list), gtk::Expression::NONE);
    to_dropdown.set_hexpand(true);
    to_dropdown.update_property(&[gtk::accessible::Property::Label(&tr("To unit"))]);
    conversion_row.append(&to_dropdown);
    root.append(&conversion_row);

    let result_label = gtk::Label::new(Some(""));
    result_label.add_css_class("ittai-calc-result");
    result_label.set_xalign(0.0);
    result_label.set_selectable(true);
    result_label.set_wrap(true);
    root.append(&result_label);

    let detail_label = gtk::Label::new(Some(""));
    detail_label.add_css_class("ittai-status");
    detail_label.set_xalign(0.0);
    detail_label.set_wrap(true);
    detail_label.set_visible(settings.get_bool("show_details", true));
    root.append(&detail_label);

    let note_label = gtk::Label::new(Some(&tr(
        "No currency conversion: exchange rates need the network. Data storage units are labeled decimal (1000) or binary (1024).",
    )));
    note_label.add_css_class("ittai-setting-description");
    note_label.set_wrap(true);
    note_label.set_xalign(0.0);
    root.append(&note_label);

    overlay.set_child(Some(&root));
    if let Some(toolbar) = window
        .child()
        .and_then(|child| child.downcast::<adw::ToolbarView>().ok())
    {
        toolbar.set_content(Some(&overlay));
    }

    let saved_category = settings
        .get_str("category")
        .unwrap_or_else(|| "length".to_string());
    let category_index = Category::all()
        .iter()
        .position(|category| category.id() == saved_category)
        .unwrap_or(0) as u32;
    let category = Category::all()[category_index as usize];
    let (default_from, default_to) = default_pair(category);
    let saved_from = settings
        .get_str("from")
        .unwrap_or_else(|| default_from.to_string());
    let saved_to = settings
        .get_str("to")
        .unwrap_or_else(|| default_to.to_string());

    let ui = Rc::new(Ui {
        window: window.clone(),
        overlay: overlay.clone(),
        settings: RefCell::new(settings),
        category_dropdown: category_dropdown.clone(),
        from_dropdown: from_dropdown.clone(),
        to_dropdown: to_dropdown.clone(),
        entry: entry.clone(),
        result_label: result_label.clone(),
        detail_label: detail_label.clone(),
        units: RefCell::new(Vec::new()),
        updating: Cell::new(false),
    });
    UI_HANDLE.with(|handle| *handle.borrow_mut() = Some(ui.clone()));

    ui.updating.set(true);
    category_dropdown.set_selected(category_index);
    ui.fill_units(category, &saved_from, &saved_to);
    ui.updating.set(false);

    category_dropdown.connect_selected_notify({
        let ui = ui.clone();
        move |_| {
            if ui.updating.get() {
                return;
            }
            let category = ui.category();
            let (default_from, default_to) = default_pair(category);
            ui.updating.set(true);
            ui.fill_units(category, default_from, default_to);
            ui.updating.set(false);
            ui.save_units();
            ui.update();
        }
    });

    from_dropdown.connect_selected_notify({
        let ui = ui.clone();
        move |_| {
            if ui.updating.get() {
                return;
            }
            ui.save_units();
            ui.update();
        }
    });
    to_dropdown.connect_selected_notify({
        let ui = ui.clone();
        move |_| {
            if ui.updating.get() {
                return;
            }
            ui.save_units();
            ui.update();
        }
    });
    entry.connect_changed({
        let ui = ui.clone();
        move |_| ui.update()
    });

    swap_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            let (Some(from), Some(to)) = (ui.selected_from(), ui.selected_to()) else {
                return;
            };
            let from_index = ui.from_dropdown.selected();
            let to_index = ui.to_dropdown.selected();
            ui.updating.set(true);
            ui.from_dropdown.set_selected(to_index);
            ui.to_dropdown.set_selected(from_index);
            ui.updating.set(false);
            let _ = (from, to);
            ui.save_units();
            ui.update();
        }
    });

    let copy_ui = ui.clone();
    tool_window.add_header_button("edit-copy-symbolic", &tr("Copy result"), move || {
        let text = copy_ui.result_for_copy();
        if text.is_empty() {
            Toast::show(&copy_ui.overlay, &tr("Nothing to copy"));
        } else {
            copy_to_clipboard(&copy_ui.overlay, &text);
        }
    });
    let prefs_ui = ui.clone();
    tool_window.add_header_button("emblem-system-symbolic", &tr("Preferences"), move || {
        prefs_ui.open_preferences(prefs_ui.window.upcast_ref::<gtk::Window>());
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
            if ui.apply_query(&text) {
                Toast::show(&ui.overlay, &tr("Conversion loaded"));
            }
        }
    });

    ui.update();
    entry.grab_focus();
    window
}

/// Handle `run unit-converter` requests.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        let stdin = if request
            .extra
            .iter()
            .any(|flag| flag.starts_with("--query="))
        {
            String::new()
        } else {
            match crate::common::read_stdin_limited(64 * 1024) {
                Ok(text) => text,
                Err(error) => {
                    eprintln!("unit-converter: {error}");
                    return ExitCode::from(2);
                }
            }
        };
        return match logic::run_headless(&stdin, &request.extra) {
            Ok(value) => match serde_json::to_string(&value) {
                Ok(text) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("unit-converter: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("unit-converter: {error}");
                ExitCode::from(2)
            }
        };
    }
    let initial_query = request
        .extra
        .iter()
        .find_map(|flag| flag.strip_prefix("--query=").map(ToString::to_string))
        .or_else(|| {
            request
                .files
                .first()
                .and_then(|path| std::fs::read_to_string(path).ok())
        });
    crate::common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Essentials.UnitConverter",
        move |app| {
            let window = build_window(app);
            if let Some(query) = initial_query
                && let Some(ui) = UI_HANDLE.with(|handle| handle.borrow().clone())
            {
                ui.apply_query(&query);
            }
            window
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_category_has_a_default_pair_of_units() {
        for category in Category::all() {
            let (from, to) = default_pair(*category);
            let from_unit = logic::unit_by_id(from).unwrap();
            let to_unit = logic::unit_by_id(to).unwrap();
            assert_eq!(from_unit.category, *category);
            assert_eq!(to_unit.category, *category);
            assert_ne!(from, to);
        }
    }
}
