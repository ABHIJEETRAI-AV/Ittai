//! Search-first dashboard: Home is a large search field, category chips and a
//! dense grid of tool cards. Tools, Plugin Store and Settings are the only
//! navigation entries. Clicking a card starts `ittai tool <id>` as a new
//! process. Usage and favorites load after the window is shown.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use glib::prelude::ToVariant;
use gtk4 as gtk;
use ittai_core::i18n::tr;
use ittai_core::index::ToolIndex;
use ittai_core::search::{ToolUsage, search};
use ittai_core::theme::{ThemeMode, ThemeState};
use ittai_core::tool::{ToolCategory, ToolSpec};
use ittai_ipc::APP_ID_HOST;
use ittai_storage::{Database, Paths, Settings, SettingsStore};
use ittai_ui::{
    ThemeManager, Toast, ToggleRow, brand_mark, empty_state, glyph_image, icon_name, icon_tile,
};
use libadwaita as adw;
use libadwaita::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Tools,
    PluginStore,
    Settings,
}

impl Page {
    pub fn stack_name(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::PluginStore => "plugin-store",
            Self::Settings => "settings",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Tools => tr("Tools"),
            Self::PluginStore => tr("Plugin Store"),
            Self::Settings => tr("Settings"),
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::PluginStore => "store",
            Self::Settings => "settings",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "tools" | "home" | "all-tools" => Some(Self::Tools),
            "plugin-store" | "plugins" | "store" => Some(Self::PluginStore),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }
}

type PageShow = Rc<dyn Fn(Page)>;
type BuildResult = (adw::ApplicationWindow, Rc<RefCell<DashState>>, PageShow);

struct DashState {
    index: ToolIndex,
    theme: ThemeManager,
    settings: RefCell<Settings>,
    settings_store: Option<SettingsStore>,
    category: RefCell<Option<ToolCategory>>,
    query: RefCell<String>,
    favorites: RefCell<HashSet<String>>,
    recent: RefCell<Vec<String>>,
    usage: RefCell<HashMap<String, ToolUsage>>,
    grid: RefCell<gtk::FlowBox>,
    favorites_box: RefCell<gtk::FlowBox>,
    favorites_section: RefCell<gtk::Box>,
    recent_box: RefCell<gtk::FlowBox>,
    recent_section: RefCell<gtk::Box>,
    chip_buttons: RefCell<Vec<(Option<ToolCategory>, gtk::ToggleButton)>>,
    shortcut_label: gtk::Label,
    overlay: RefCell<gtk::Overlay>,
    window: RefCell<adw::ApplicationWindow>,
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn configure_flow(flow: &gtk::FlowBox, max_per_line: u32) {
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_homogeneous(true);
    flow.set_min_children_per_line(max_per_line.min(2));
    flow.set_max_children_per_line(max_per_line);
    flow.set_row_spacing(12);
    flow.set_column_spacing(12);
    flow.set_valign(gtk::Align::Start);
    flow.set_hexpand(true);
}

fn section_box(title: &str, flow: &gtk::FlowBox) -> gtk::Box {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let label = gtk::Label::new(Some(title));
    label.add_css_class("ittai-section-title");
    label.set_xalign(0.0);
    container.append(&label);
    container.append(flow);
    container
}

fn clear_flow(flow: &gtk::FlowBox) {
    while let Some(child) = flow.first_child() {
        flow.remove(&child);
    }
}

fn launch_tool(state: &Rc<RefCell<DashState>>, id: &str) {
    match crate::tools::spawn_tool(id, &[], &[]) {
        Ok(_) => crate::tools::record_usage(id),
        Err(error) => {
            let overlay = state.borrow().overlay.borrow().clone();
            Toast::show(&overlay, &error);
        }
    }
}

fn toggle_favorite(state: &Rc<RefCell<DashState>>, id: &str) {
    let now_favorite = {
        let state_ref = state.borrow();
        let mut favorites = state_ref.favorites.borrow_mut();
        if favorites.contains(id) {
            favorites.remove(id);
            false
        } else {
            favorites.insert(id.to_string());
            true
        }
    };
    let tool_id = id.to_string();
    std::thread::spawn(move || {
        let Ok(paths) = Paths::from_env() else {
            return;
        };
        let path = paths.database_file();
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        if let Ok(mut db) = Database::open(&path)
            && db.migrate().is_ok()
        {
            let _ = db.set_favorite(&tool_id, now_favorite, now_unix());
        }
    });
    refresh_views(state);
}

fn build_card(state: &Rc<RefCell<DashState>>, spec: &ToolSpec, favorite: bool) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    let button = gtk::Button::new();
    button.add_css_class("ittai-card-tile");
    button.set_hexpand(true);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.append(&icon_tile(&spec.icon, false));

    let name = gtk::Label::new(Some(&spec.name));
    name.add_css_class("ittai-card-name");
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&name);

    let description = gtk::Label::new(Some(&spec.short_description));
    description.add_css_class("ittai-card-desc");
    description.set_xalign(0.0);
    description.set_wrap(true);
    description.set_lines(2);
    description.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&description);
    button.set_child(Some(&content));

    let accessible = format!("{}: {}", spec.name, spec.short_description);
    button.update_property(&[gtk::accessible::Property::Label(&accessible)]);
    let spec_id = spec.id.clone();
    let state_click = state.clone();
    button.connect_clicked(move |_| launch_tool(&state_click, &spec_id));
    overlay.set_child(Some(&button));

    let star = gtk::Button::new();
    star.add_css_class("ittai-card-star");
    if favorite {
        star.add_css_class("ittai-card-star-active");
    }
    let star_icon = glyph_image("star", 16);
    star.set_child(Some(&star_icon));
    star.set_halign(gtk::Align::End);
    star.set_valign(gtk::Align::Start);
    star.set_margin_top(6);
    star.set_margin_end(6);
    star.set_tooltip_text(Some(&tr("Toggle favorite")));
    star.update_property(&[gtk::accessible::Property::Label(&tr("Toggle favorite"))]);
    let spec_id = spec.id.clone();
    let state_star = state.clone();
    star.connect_clicked(move |_| toggle_favorite(&state_star, &spec_id));
    overlay.add_overlay(&star);
    overlay
}

fn refresh_grid(state: &Rc<RefCell<DashState>>) {
    let (grid, query, category, favorites, specs, usage) = {
        let s = state.borrow();
        (
            s.grid.borrow().clone(),
            s.query.borrow().clone(),
            *s.category.borrow(),
            s.favorites.borrow().clone(),
            s.index.tools.clone(),
            s.usage.borrow().clone(),
        )
    };
    clear_flow(&grid);
    let ordered: Vec<ToolSpec> = if query.trim().is_empty() {
        let mut tools = specs;
        if let Some(category) = category {
            tools.retain(|tool| tool.category == category);
        }
        tools
    } else {
        let ranked = search(&specs, &query, &usage, now_unix());
        let mut tools = Vec::new();
        for result in ranked {
            if category.is_none_or(|category| result.tool.category == category) {
                tools.push(result.tool.clone());
            }
        }
        tools
    };
    if ordered.is_empty() {
        let empty = gtk::Label::new(Some(&tr("No tools match your search.")));
        empty.add_css_class("ittai-page-description");
        empty.set_margin_top(24);
        empty.set_margin_bottom(24);
        grid.append(&empty);
        return;
    }
    for spec in &ordered {
        let card = build_card(state, spec, favorites.contains(&spec.id));
        grid.append(&card);
    }
}

fn refresh_subset(
    state: &Rc<RefCell<DashState>>,
    flow: &gtk::FlowBox,
    section: &gtk::Box,
    ids: &[String],
) {
    clear_flow(flow);
    let (specs, favorites) = {
        let s = state.borrow();
        (s.index.tools.clone(), s.favorites.borrow().clone())
    };
    let mut shown = 0;
    for id in ids {
        if let Some(spec) = specs.iter().find(|spec| &spec.id == id) {
            let card = build_card(state, spec, favorites.contains(&spec.id));
            flow.append(&card);
            shown += 1;
        }
    }
    section.set_visible(shown > 0);
}

fn refresh_views(state: &Rc<RefCell<DashState>>) {
    refresh_grid(state);
    let (recent_ids, favorites_section, favorites_box, recent_section, recent_box, favorites) = {
        let s = state.borrow();
        (
            s.recent.borrow().clone(),
            s.favorites_section.borrow().clone(),
            s.favorites_box.borrow().clone(),
            s.recent_section.borrow().clone(),
            s.recent_box.borrow().clone(),
            s.favorites.borrow().clone(),
        )
    };
    let favorite_ids: Vec<String> = {
        let s = state.borrow();
        let mut ids: Vec<String> = favorites.into_iter().collect();
        ids.sort_by_key(|id| {
            s.index
                .tools
                .iter()
                .position(|spec| &spec.id == id)
                .unwrap_or(usize::MAX)
        });
        ids
    };
    refresh_subset(state, &favorites_box, &favorites_section, &favorite_ids);
    refresh_subset(state, &recent_box, &recent_section, &recent_ids);
}

fn load_user_data(state: &Rc<RefCell<DashState>>, seed: Option<(Vec<String>, Vec<String>)>) {
    if let Some((favorites, recent)) = seed {
        {
            let s = state.borrow();
            s.favorites.borrow_mut().extend(favorites);
            *s.recent.borrow_mut() = recent;
        }
        refresh_views(state);
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel::<(Vec<String>, Vec<String>)>();
    std::thread::spawn(move || {
        let mut favorites = Vec::new();
        let mut recent = Vec::new();
        if let Ok(paths) = Paths::from_env() {
            let path = paths.database_file();
            if let Some(parent) = path.parent()
                && std::fs::create_dir_all(parent).is_err()
            {
                let _ = tx.send((favorites, recent));
                return;
            }
            if let Ok(mut db) = Database::open(&path)
                && db.migrate().is_ok()
            {
                favorites = db.favorites().unwrap_or_default();
                recent = db
                    .recent_tool_usage(8)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect();
            }
        }
        let _ = tx.send((favorites, recent));
    });
    let state_poll = state.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
        Ok((favorites, recent)) => {
            {
                let s = state_poll.borrow();
                s.favorites.borrow_mut().extend(favorites);
                *s.recent.borrow_mut() = recent;
            }
            refresh_views(&state_poll);
            gtk::glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
    });
}

fn setting_row(title: &str, description: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.add_css_class("ittai-setting-row");
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-setting-title");
    title_label.set_xalign(0.0);
    text.append(&title_label);
    let description_label = gtk::Label::new(Some(description));
    description_label.add_css_class("ittai-setting-description");
    description_label.set_xalign(0.0);
    description_label.set_wrap(true);
    text.append(&description_label);
    row.append(&text);
    control.set_valign(gtk::Align::Center);
    row.append(control);
    row
}

fn page_scroller(content: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_vexpand(true);
    scroller.set_hexpand(true);
    scroller.set_child(Some(content));
    scroller
}

fn build_tools_page(state: &Rc<RefCell<DashState>>) -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(32);
    content.set_margin_bottom(32);
    content.set_margin_start(32);
    content.set_margin_end(32);

    let title = gtk::Label::new(Some(&tr("Tools")));
    title.add_css_class("ittai-page-title");
    title.set_xalign(0.0);
    content.append(&title);

    let search_entry = gtk::SearchEntry::new();
    search_entry.add_css_class("ittai-home-search");
    search_entry.set_placeholder_text(Some(&tr("Search tools, for example rename or QR")));
    search_entry.set_hexpand(true);
    search_entry.update_property(&[gtk::accessible::Property::Label(&tr("Search tools"))]);
    {
        let state = state.clone();
        search_entry.connect_search_changed(move |entry| {
            *state.borrow().query.borrow_mut() = entry.text().to_string();
            refresh_grid(&state);
        });
    }
    content.append(&search_entry);

    let chips = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    chips.set_halign(gtk::Align::Start);
    let mut chip_list: Vec<(Option<ToolCategory>, gtk::ToggleButton)> = Vec::new();
    let all_chip = gtk::ToggleButton::new();
    let all_label = gtk::Label::new(Some(&tr("All")));
    all_chip.set_child(Some(&all_label));
    all_chip.add_css_class("ittai-chip");
    all_chip.set_active(true);
    chips.append(&all_chip);
    chip_list.push((None, all_chip.clone()));
    for category in ToolCategory::all() {
        let chip = gtk::ToggleButton::new();
        let label = gtk::Label::new(Some(&tr(category.label())));
        chip.set_child(Some(&label));
        chip.add_css_class("ittai-chip");
        chips.append(&chip);
        chip_list.push((Some(*category), chip));
    }
    for (index, (category, chip)) in chip_list.iter().enumerate() {
        let state = state.clone();
        let all_chips: Vec<gtk::ToggleButton> =
            chip_list.iter().map(|(_, button)| button.clone()).collect();
        let category = *category;
        chip.connect_toggled(move |button| {
            if !button.is_active() {
                return;
            }
            for (other_index, other) in all_chips.iter().enumerate() {
                if other_index != index {
                    other.set_active(false);
                }
            }
            *state.borrow().category.borrow_mut() = category;
            refresh_grid(&state);
        });
    }
    *state.borrow().chip_buttons.borrow_mut() = chip_list;
    content.append(&chips);

    let favorites_flow = gtk::FlowBox::new();
    configure_flow(&favorites_flow, 4);
    let favorites_section = section_box(&tr("Favorites"), &favorites_flow);
    favorites_section.set_visible(false);
    content.append(&favorites_section);

    let recent_flow = gtk::FlowBox::new();
    configure_flow(&recent_flow, 4);
    let recent_section = section_box(&tr("Recent"), &recent_flow);
    recent_section.set_visible(false);
    content.append(&recent_section);

    let grid_label = gtk::Label::new(Some(&tr("All tools")));
    grid_label.add_css_class("ittai-section-title");
    grid_label.set_xalign(0.0);
    content.append(&grid_label);

    let grid = gtk::FlowBox::new();
    configure_flow(&grid, 4);
    content.append(&grid);

    {
        let s = state.borrow();
        *s.grid.borrow_mut() = grid;
        *s.favorites_box.borrow_mut() = favorites_flow;
        *s.favorites_section.borrow_mut() = favorites_section;
        *s.recent_box.borrow_mut() = recent_flow;
        *s.recent_section.borrow_mut() = recent_section;
    }
    refresh_grid(state);
    page_scroller(&content)
}

fn build_plugin_store_page() -> gtk::ScrolledWindow {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 16);
    container.set_margin_top(32);
    container.set_margin_bottom(32);
    container.set_margin_start(32);
    container.set_margin_end(32);
    let title = gtk::Label::new(Some(&tr("Plugin Store")));
    title.add_css_class("ittai-page-title");
    title.set_xalign(0.0);
    container.append(&title);
    let state = empty_state(
        &icon_name("store"),
        &tr("Plugins install inside ittai"),
        &tr(
            "The plugin store comes in a later step. Built-in tools work offline now, and the launcher and dashboard will list installed plugins in the same grid.",
        ),
        None,
    );
    state.set_vexpand(true);
    container.append(&state);
    page_scroller(&container)
}

fn build_settings_page(state: &Rc<RefCell<DashState>>) -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(32);
    content.set_margin_bottom(32);
    content.set_margin_start(32);
    content.set_margin_end(32);

    let title = gtk::Label::new(Some(&tr("Settings")));
    title.add_css_class("ittai-page-title");
    title.set_xalign(0.0);
    content.append(&title);

    let appearance_title = gtk::Label::new(Some(&tr("Appearance")));
    appearance_title.add_css_class("ittai-section-title");
    appearance_title.set_xalign(0.0);
    content.append(&appearance_title);

    let current = state.borrow().settings.borrow().clone();
    let theme_labels = [tr("System"), tr("Light"), tr("Dark")];
    let theme_refs: Vec<&str> = theme_labels.iter().map(String::as_str).collect();
    let theme_drop = gtk::DropDown::from_strings(&theme_refs);
    theme_drop.set_selected(match current.theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    });
    theme_drop.update_property(&[gtk::accessible::Property::Label(&tr("Theme"))]);
    {
        let state = state.clone();
        let theme_drop_handle = theme_drop.clone();
        theme_drop.connect_selected_notify(move |_| {
            let mode = match theme_drop_handle.selected() {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
            let state = state.borrow();
            state.settings.borrow_mut().theme = mode;
            save_settings(&state);
            state.theme.apply(ThemeState {
                theme: state.settings.borrow().theme,
                reduce_motion: state.settings.borrow().reduce_motion,
            });
        });
    }
    content.append(&setting_row(
        &tr("Theme"),
        &tr("System follows the desktop light or dark preference."),
        &theme_drop,
    ));

    let motion_row = ToggleRow::new(
        &tr("Reduce motion"),
        &tr("Turn off transitions and other non-essential motion."),
        current.reduce_motion,
        {
            let state = state.clone();
            move |active| {
                let s = state.borrow();
                s.settings.borrow_mut().reduce_motion = active;
                save_settings(&s);
                s.theme.apply(ThemeState {
                    theme: s.settings.borrow().theme,
                    reduce_motion: active,
                });
            }
        },
    );
    content.append(motion_row.widget());

    let shortcut_title = gtk::Label::new(Some(&tr("Global shortcut")));
    shortcut_title.add_css_class("ittai-section-title");
    shortcut_title.set_xalign(0.0);
    content.append(&shortcut_title);

    let shortcut_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    shortcut_box.add_css_class("ittai-setting-row");
    let shortcut_desc = gtk::Label::new(Some(&tr(
        "Default: Ctrl+K. The daemon shows the search bar over any window, even when the dashboard is closed.",
    )));
    shortcut_desc.add_css_class("ittai-setting-description");
    shortcut_desc.set_xalign(0.0);
    shortcut_desc.set_wrap(true);
    shortcut_box.append(&shortcut_desc);
    let shortcut_label = state.borrow().shortcut_label.clone();
    shortcut_label.add_css_class("ittai-status");
    shortcut_label.set_xalign(0.0);
    shortcut_label.set_wrap(true);
    shortcut_box.append(&shortcut_label);
    let bind_button = gtk::Button::with_label(&tr("Bind Ctrl+K"));
    bind_button.add_css_class("ittai-button");
    bind_button.set_halign(gtk::Align::Start);
    bind_button.update_property(&[gtk::accessible::Property::Label(&tr("Bind Ctrl+K"))]);
    {
        let state = state.clone();
        bind_button.connect_clicked(move |_| {
            let overlay = state.borrow().overlay.borrow().clone();
            let shortcut_label = state.borrow().shortcut_label.clone();
            let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
            std::thread::spawn(move || {
                let _ = tx.send(crate::commands::bind_shortcut());
            });
            gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
                Ok(Ok(())) => {
                    shortcut_label.set_text(&tr(
                        "Shortcut binding requested. The desktop may ask you to confirm.",
                    ));
                    gtk::glib::ControlFlow::Break
                }
                Ok(Err(error)) => {
                    Toast::show(&overlay, &error);
                    gtk::glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
            });
        });
    }
    shortcut_box.append(&bind_button);
    content.append(&shortcut_box);

    let about_title = gtk::Label::new(Some(&tr("About")));
    about_title.add_css_class("ittai-section-title");
    about_title.set_xalign(0.0);
    content.append(&about_title);
    let about_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    about_box.add_css_class("ittai-card");
    for line in [
        format!("ittai {}", env!("CARGO_PKG_VERSION")),
        tr("License: MIT OR Apache-2.0"),
        tr("Fast, private, lightweight, native. Offline, no accounts, no telemetry, no root."),
    ] {
        let label = gtk::Label::new(Some(&line));
        label.add_css_class("ittai-page-description");
        label.set_xalign(0.0);
        label.set_wrap(true);
        about_box.append(&label);
    }
    content.append(&about_box);

    page_scroller(&content)
}

fn save_settings(state: &DashState) {
    if let Some(store) = &state.settings_store {
        let _ = store.save(&state.settings.borrow());
    }
}

fn build_ui(window: &adw::ApplicationWindow, state: &Rc<RefCell<DashState>>) -> Rc<dyn Fn(Page)> {
    let outer = gtk::Box::new(gtk::Orientation::Horizontal, 0);

    let nav = gtk::Box::new(gtk::Orientation::Vertical, 8);
    nav.add_css_class("ittai-nav-rail");
    nav.set_size_request(216, -1);
    nav.set_margin_top(16);
    nav.set_margin_bottom(16);
    nav.set_margin_start(16);
    nav.set_margin_end(16);
    nav.append(&brand_mark());

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_named(&build_tools_page(state), Some(Page::Tools.stack_name()));
    stack.add_named(
        &build_plugin_store_page(),
        Some(Page::PluginStore.stack_name()),
    );
    stack.add_named(
        &build_settings_page(state),
        Some(Page::Settings.stack_name()),
    );

    let pages = [Page::Tools, Page::PluginStore, Page::Settings];
    let mut nav_buttons: Vec<(Page, gtk::Button)> = Vec::new();
    for page in pages {
        let button = gtk::Button::new();
        button.add_css_class("ittai-nav-item");
        button.set_hexpand(true);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.append(&glyph_image(page.glyph(), 18));
        let label = gtk::Label::new(Some(&page.label()));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        button.set_child(Some(&row));
        button.update_property(&[gtk::accessible::Property::Label(&page.label())]);
        nav.append(&button);
        nav_buttons.push((page, button));
    }
    outer.append(&nav);
    outer.append(&stack);

    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&outer));
    window.set_content(Some(&overlay));
    *state.borrow().overlay.borrow_mut() = overlay.clone();

    let show_page: PageShow = {
        let stack = stack.clone();
        let button_refs: Rc<Vec<(Page, gtk::Button)>> = Rc::new(nav_buttons.clone());
        Rc::new(move |page: Page| {
            stack.set_visible_child_name(page.stack_name());
            for (candidate, button) in button_refs.iter() {
                if *candidate == page {
                    button.add_css_class("ittai-nav-active");
                } else {
                    button.remove_css_class("ittai-nav-active");
                }
            }
        })
    };
    for (page, button) in nav_buttons.iter() {
        let show_page = show_page.clone();
        let page = *page;
        button.connect_clicked(move |_| show_page(page));
    }
    show_page(Page::Tools);
    show_page
}

fn embedded_index() -> ToolIndex {
    ToolIndex::embedded().unwrap_or_else(|error| {
        eprintln!("ittai: cannot load tool index: {error}");
        ToolIndex {
            version: ittai_core::index::INDEX_VERSION,
            tools: Vec::new(),
        }
    })
}

fn make_state(
    index: ToolIndex,
    theme: ThemeManager,
    settings: Settings,
    store: Option<SettingsStore>,
    window: &adw::ApplicationWindow,
    shortcut_label: &gtk::Label,
    overlay: &gtk::Overlay,
) -> Rc<RefCell<DashState>> {
    Rc::new(RefCell::new(DashState {
        index,
        theme,
        settings: RefCell::new(settings),
        settings_store: store,
        category: RefCell::new(None),
        query: RefCell::new(String::new()),
        favorites: RefCell::new(HashSet::new()),
        recent: RefCell::new(Vec::new()),
        usage: RefCell::new(HashMap::new()),
        grid: RefCell::new(gtk::FlowBox::new()),
        favorites_box: RefCell::new(gtk::FlowBox::new()),
        favorites_section: RefCell::new(gtk::Box::new(gtk::Orientation::Vertical, 0)),
        recent_box: RefCell::new(gtk::FlowBox::new()),
        recent_section: RefCell::new(gtk::Box::new(gtk::Orientation::Vertical, 0)),
        chip_buttons: RefCell::new(Vec::new()),
        shortcut_label: shortcut_label.clone(),
        overlay: RefCell::new(overlay.clone()),
        window: RefCell::new(window.clone()),
    }))
}

fn build_window(
    app: &adw::Application,
    theme_manager: ThemeManager,
    settings: Settings,
    store: Option<SettingsStore>,
    with_window: bool,
) -> BuildResult {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("ittai")
        .default_width(1180)
        .default_height(780)
        .build();
    window.add_css_class("ittai-window");
    theme_manager.attach_window(window.upcast_ref::<gtk::Window>());

    let shortcut_label = gtk::Label::new(Some(&tr("Checking daemon...")));
    let overlay_placeholder = gtk::Overlay::new();
    let state = make_state(
        embedded_index(),
        theme_manager,
        settings,
        store,
        &window,
        &shortcut_label,
        &overlay_placeholder,
    );
    let show_page = build_ui(&window, &state);
    if with_window {
        load_user_data(&state, None);
        refresh_shortcut_status(&state);
    }
    (window, state, show_page)
}

fn refresh_shortcut_status(state: &Rc<RefCell<DashState>>) {
    let label = state.borrow().shortcut_label.clone();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        let text = if ittai_ipc::name_has_owner(APP_ID_HOST).unwrap_or(false) {
            match ittai_ipc::shortcut_status(APP_ID_HOST) {
                Ok(status) if !status.trigger.is_empty() => {
                    format!("{}: {} ({})", status.trigger, status.state, status.message)
                }
                Ok(status) => format!("{}: {}", status.state, status.message),
                Err(error) => format!("Cannot read shortcut status: {error}"),
            }
        } else {
            tr("Daemon is not running. Start it with `ittai daemon`.")
        };
        let _ = tx.send(text);
    });
    gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
        Ok(text) => {
            label.set_text(&text);
            gtk::glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
    });
}

/// Build and present a dashboard window with fixed theme and optional sample
/// sections. Used by the screenshot example.
#[doc(hidden)]
pub fn present_preview(
    app: &adw::Application,
    theme_state: ThemeState,
    seed: Option<(Vec<String>, Vec<String>)>,
) -> (adw::ApplicationWindow, PageShow) {
    let theme = ThemeManager::new();
    theme.apply(theme_state);
    let (window, state, show_page) = build_window(
        app,
        theme,
        Settings {
            theme: theme_state.theme,
            reduce_motion: theme_state.reduce_motion,
            ..Default::default()
        },
        None,
        false,
    );
    load_user_data(&state, seed);
    window.present();
    (window, show_page)
}

fn load_theme_settings() -> (ThemeManager, Settings, Option<SettingsStore>) {
    let paths = Paths::from_env().ok();
    let store = paths
        .as_ref()
        .map(|paths| SettingsStore::new(paths.settings_file()));
    let settings = store
        .as_ref()
        .and_then(|store| store.load().ok())
        .unwrap_or_default();
    let theme = ThemeManager::new();
    theme.apply(ThemeState {
        theme: settings.theme,
        reduce_motion: settings.reduce_motion,
    });
    (theme, settings, store)
}

fn run_dashboard_app(initial_page: Page) -> ExitCode {
    let app = adw::Application::builder()
        .application_id(ittai_ipc::APP_ID_DASHBOARD)
        .build();
    type PageHook = PageShow;
    let page_hook: Rc<RefCell<Option<PageHook>>> = Rc::new(RefCell::new(None));
    let pending_page: Rc<RefCell<Option<Page>>> = Rc::new(RefCell::new(Some(initial_page)));
    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));

    app.connect_startup({
        let page_hook = page_hook.clone();
        let pending_page = pending_page.clone();
        let window_slot = window_slot.clone();
        move |app| {
            let open_page = gtk::gio::SimpleAction::new(
                ittai_ipc::ACTION_OPEN_PAGE,
                Some(gtk::glib::VariantTy::new("s").expect("valid signature")),
            );
            let hook = page_hook.clone();
            let pending = pending_page.clone();
            let slot = window_slot.clone();
            open_page.connect_activate(move |_, parameter| {
                let name = parameter.and_then(|value| value.str()).unwrap_or("tools");
                let page = Page::from_name(name).unwrap_or(Page::Tools);
                if let Some(window) = slot.borrow().as_ref() {
                    window.present();
                }
                if let Some(hook) = hook.borrow().clone() {
                    hook(page);
                } else {
                    *pending.borrow_mut() = Some(page);
                }
            });
            app.add_action(&open_page);
        }
    });

    app.connect_activate({
        let page_hook = page_hook.clone();
        let pending_page = pending_page.clone();
        let window_slot = window_slot.clone();
        move |app| {
            if let Some(window) = window_slot.borrow().as_ref() {
                window.present();
                if let Some(page) = pending_page.borrow_mut().take()
                    && let Some(hook) = page_hook.borrow().clone()
                {
                    hook(page);
                }
                return;
            }
            let (theme, settings, store) = load_theme_settings();
            let (window, state, show_page) = build_window(app, theme, settings, store, true);
            *window_slot.borrow_mut() = Some(window.clone());
            *page_hook.borrow_mut() = Some(show_page.clone());
            let page = pending_page
                .borrow_mut()
                .take()
                .or_else(|| {
                    std::env::var(ittai_ipc::OPEN_PAGE_ENV)
                        .ok()
                        .and_then(|name| Page::from_name(&name))
                })
                .unwrap_or(Page::Tools);
            show_page(page);

            let state_close = state.clone();
            window.connect_close_request(move |_| {
                let behavior = state_close
                    .borrow()
                    .settings
                    .borrow()
                    .dashboard
                    .close_behavior;
                if behavior == ittai_storage::DashboardCloseBehavior::Hide {
                    state_close.borrow().window.borrow().set_visible(false);
                    gtk::glib::Propagation::Stop
                } else {
                    gtk::glib::Propagation::Proceed
                }
            });
            window.present();
        }
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}

/// Entry point for `ittai dashboard [page]`.
pub fn run_command(args: &[String]) -> ExitCode {
    let page = match crate::commands::run_dashboard_command(args) {
        Ok(Some(page)) => page,
        Ok(None) => "tools".to_string(),
        Err(code) => return code,
    };
    let initial = Page::from_name(&page).unwrap_or(Page::Tools);
    if ittai_ipc::name_has_owner(ittai_ipc::APP_ID_DASHBOARD).unwrap_or(false) {
        let _ = ittai_ipc::send_action(
            ittai_ipc::APP_ID_DASHBOARD,
            ittai_ipc::ACTION_OPEN_PAGE,
            Some(&page.to_variant()),
            5_000,
        );
        return ExitCode::SUCCESS;
    }
    run_dashboard_app(initial)
}
