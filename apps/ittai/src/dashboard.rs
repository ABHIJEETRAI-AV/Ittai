//! Search-first dashboard: Home is a large search field, category chips and a
//! dense grid of tool cards. Tools, Plugin Store and Settings are the only
//! navigation entries. Clicking a card starts `ittai tool <id>` as a new
//! process. Usage and favorites load after the window is shown.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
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
use ittai_shortcuts::{Method, ShortcutContext, Target};
use ittai_storage::{Database, Paths, SearchSettings, Settings, SettingsStore, ShortcutBinding};
use ittai_ui::{
    Motif, MotifKind, PatternBackground, PatternKind, ThemeManager, Toast, ToggleRow, brand_mark,
    empty_state, icon_name, riso_glyph,
};
use libadwaita as adw;
use libadwaita::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Tools,
    PluginStore,
    Settings,
}

impl Page {
    pub fn stack_name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Tools => "tools",
            Self::PluginStore => "plugin-store",
            Self::Settings => "settings",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Home => tr("Home"),
            Self::Tools => tr("All Tools"),
            Self::PluginStore => tr("Plugin Store"),
            Self::Settings => tr("Settings"),
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Home => "star",
            Self::Tools => "tools",
            Self::PluginStore => "store",
            Self::Settings => "settings",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "" | "home" => Some(Self::Home),
            "tools" | "all-tools" => Some(Self::Tools),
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
    home_grid: RefCell<Option<gtk::FlowBox>>,
    home_bento: RefCell<Option<gtk::Box>>,
    home_results_section: RefCell<Option<gtk::Box>>,
    favorites_box: RefCell<gtk::FlowBox>,
    favorites_section: RefCell<gtk::Box>,
    recent_box: RefCell<gtk::FlowBox>,
    recent_section: RefCell<gtk::Box>,
    chip_buttons: RefCell<Vec<(Option<ToolCategory>, gtk::ToggleButton)>>,
    shortcut_launcher_label: RefCell<Option<gtk::Label>>,
    shortcut_dashboard_label: RefCell<Option<gtk::Label>>,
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

#[derive(Clone, Copy)]
enum CardFill {
    None,
    Yellow,
    Pale,
    Ink,
    Featured,
}

impl CardFill {
    fn class(self) -> Option<&'static str> {
        match self {
            Self::None | Self::Featured => None,
            Self::Yellow => Some("ittai-fill-yellow"),
            Self::Pale => Some("ittai-fill-pale"),
            Self::Ink => Some("ittai-fill-ink"),
        }
    }

    fn star_class(self) -> Option<&'static str> {
        match self {
            Self::Yellow | Self::Pale => Some("ittai-star-on-yellow"),
            Self::Ink | Self::Featured => Some("ittai-star-on-dark"),
            Self::None => None,
        }
    }
}

fn grow_spacer() -> gtk::Box {
    let grow = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    grow.set_hexpand(true);
    grow
}

#[allow(clippy::too_many_arguments)]
fn sticker_card(
    state: &Rc<RefCell<DashState>>,
    spec: &ToolSpec,
    base_classes: &[&str],
    fill: CardFill,
    icon_size: i32,
    icon_duotone: bool,
    big: Option<&str>,
    motif_size: i32,
    min_height: i32,
    desc_lines: i32,
    favorite: Option<bool>,
) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    let button = gtk::Button::new();
    for class in base_classes {
        button.add_css_class(class);
    }
    if let Some(class) = fill.class() {
        button.add_css_class(class);
    }
    button.set_size_request(-1, min_height);
    button.set_hexpand(true);
    button.set_valign(gtk::Align::Fill);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let glyph_name = if spec.icon.is_empty() {
        "star"
    } else {
        spec.icon.as_str()
    };
    top.append(&riso_glyph(glyph_name, icon_size, icon_duotone));
    top.append(&grow_spacer());
    let tag_text = tr(spec.category.label());
    let tag = gtk::Label::new(Some(&tag_text));
    tag.add_css_class("ittai-card-tag");
    tag.set_valign(gtk::Align::Center);
    top.append(&tag);
    content.append(&top);

    if let Some(big) = big {
        let big_label = gtk::Label::new(Some(big));
        big_label.add_css_class("ittai-bento-big");
        big_label.set_xalign(0.0);
        content.append(&big_label);
    }

    let name = gtk::Label::new(Some(&spec.name));
    name.add_css_class("ittai-card-name");
    name.set_xalign(0.0);
    name.set_wrap(true);
    name.set_lines(2);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&name);

    let description = gtk::Label::new(Some(&spec.short_description));
    description.add_css_class("ittai-card-desc");
    description.set_xalign(0.0);
    description.set_wrap(true);
    description.set_lines(desc_lines);
    description.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&description);

    let grow = gtk::Box::new(gtk::Orientation::Vertical, 0);
    grow.set_vexpand(true);
    content.append(&grow);

    let motif = Motif::new(MotifKind::for_category(spec.category), motif_size);
    motif.widget().set_halign(gtk::Align::End);
    motif.widget().set_valign(gtk::Align::End);
    content.append(motif.widget());

    button.set_child(Some(&content));
    let accessible = format!("{}: {}", spec.name, spec.short_description);
    button.update_property(&[gtk::accessible::Property::Label(&accessible)]);
    let spec_id = spec.id.clone();
    let state_click = state.clone();
    button.connect_clicked(move |_| launch_tool(&state_click, &spec_id));
    overlay.set_child(Some(&button));

    if let Some(favorite) = favorite {
        let star = gtk::Button::new();
        star.add_css_class("ittai-card-star");
        if favorite {
            star.add_css_class("ittai-card-star-active");
        }
        if let Some(class) = fill.star_class() {
            star.add_css_class(class);
        }
        let star_glyph = riso_glyph("star", 16, false);
        star.set_child(Some(&star_glyph));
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
    }
    overlay
}

fn card_shape(variant: usize) -> &'static str {
    match variant % 4 {
        0 => "ittai-shape-a",
        1 => "ittai-shape-b",
        2 => "ittai-shape-c",
        _ => "ittai-shape-d",
    }
}

fn card_fill(variant: usize) -> CardFill {
    match variant % 5 {
        1 => CardFill::Yellow,
        2 => CardFill::Pale,
        3 => CardFill::Ink,
        _ => CardFill::None,
    }
}

fn build_card(
    state: &Rc<RefCell<DashState>>,
    spec: &ToolSpec,
    favorite: bool,
    variant: usize,
) -> gtk::Overlay {
    sticker_card(
        state,
        spec,
        &["ittai-card-tile", card_shape(variant)],
        card_fill(variant),
        30,
        true,
        None,
        46,
        216,
        2,
        Some(favorite),
    )
}

fn refresh_grid(state: &Rc<RefCell<DashState>>) {
    let (grid, home_grid, home_bento, home_results, query, category, favorites, specs, usage) = {
        let s = state.borrow();
        (
            s.grid.borrow().clone(),
            s.home_grid.borrow().clone(),
            s.home_bento.borrow().clone(),
            s.home_results_section.borrow().clone(),
            s.query.borrow().clone(),
            *s.category.borrow(),
            s.favorites.borrow().clone(),
            s.index.tools.clone(),
            s.usage.borrow().clone(),
        )
    };
    clear_flow(&grid);
    if let Some(home) = &home_grid {
        clear_flow(home);
    }
    let has_query = !query.trim().is_empty();
    if let Some(bento) = &home_bento {
        bento.set_visible(!has_query);
    }
    if let Some(section) = &home_results {
        section.set_visible(has_query);
    }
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
        let text = tr("No tools match your search.");
        let empty = gtk::Label::new(Some(&text));
        empty.add_css_class("ittai-page-description");
        empty.set_margin_top(24);
        empty.set_margin_bottom(24);
        grid.append(&empty);
        if has_query && let Some(home) = &home_grid {
            let home_empty = gtk::Label::new(Some(&text));
            home_empty.add_css_class("ittai-empty-title");
            home_empty.set_margin_top(24);
            home_empty.set_margin_bottom(24);
            home.append(&home_empty);
        }
        return;
    }
    for (index, spec) in ordered.iter().enumerate() {
        let favorite = favorites.contains(&spec.id);
        grid.append(&build_card(state, spec, favorite, index));
        if has_query && let Some(home) = &home_grid {
            home.append(&build_card(state, spec, favorite, index));
        }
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
            let card = build_card(state, spec, favorites.contains(&spec.id), shown);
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

fn build_home_page(state: &Rc<RefCell<DashState>>) -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(28);
    content.set_margin_end(28);

    let top_line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let kicker_text = tr("OFFLINE FIRST / NO ACCOUNT");
    let kicker = gtk::Label::new(Some(&kicker_text));
    kicker.add_css_class("ittai-home-kicker");
    kicker.set_xalign(0.0);
    top_line.append(&kicker);
    top_line.append(&grow_spacer());
    let count = state.borrow().index.tools.len();
    let count_text = format!("{} {}", count, tr("tools"));
    let count_label = gtk::Label::new(Some(&count_text));
    count_label.add_css_class("ittai-home-kicker");
    top_line.append(&count_label);
    content.append(&top_line);

    let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    search_box.add_css_class("ittai-home-search-box");
    search_box.set_size_request(-1, 64);
    search_box.append(&riso_glyph("search", 24, false));
    let search = gtk::Entry::new();
    search.add_css_class("ittai-home-search");
    let placeholder = tr("find a tool");
    search.set_placeholder_text(Some(&placeholder));
    search.set_hexpand(true);
    search.set_valign(gtk::Align::Center);
    search.update_property(&[gtk::accessible::Property::Label(&tr("Search tools"))]);
    let hint = gtk::Label::new(Some(&tr("Ctrl K")));
    hint.add_css_class("ittai-home-search-hint");
    hint.set_valign(gtk::Align::Center);
    search_box.append(&search);
    search_box.append(&hint);
    {
        let state = state.clone();
        search.connect_changed(move |entry| {
            *state.borrow().query.borrow_mut() = entry.text().to_string();
            refresh_grid(&state);
        });
    }
    content.append(&search_box);

    let bento = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let specs: Vec<ToolSpec> = state.borrow().index.tools.clone();
    let find = |id: &str| specs.iter().find(|spec| spec.id == id).cloned();

    if let Some(spec) = find("pomodoro") {
        top_row.append(&sticker_card(
            state,
            &spec,
            &["ittai-bento-card", "ittai-bento-featured"],
            CardFill::Featured,
            52,
            true,
            Some("25:00"),
            84,
            328,
            2,
            None,
        ));
    } else if let Some(spec) = specs.first() {
        top_row.append(&sticker_card(
            state,
            spec,
            &["ittai-bento-card", "ittai-bento-featured"],
            CardFill::Featured,
            52,
            true,
            None,
            84,
            328,
            2,
            None,
        ));
    }

    let side = gtk::Box::new(gtk::Orientation::Vertical, 12);
    side.set_size_request(220, -1);
    if let Some(spec) = find("calculator") {
        side.append(&sticker_card(
            state,
            &spec,
            &["ittai-bento-card", "ittai-bento-small"],
            CardFill::Yellow,
            28,
            false,
            None,
            32,
            158,
            1,
            None,
        ));
    }
    if let Some(spec) = find("quick-notes") {
        side.append(&sticker_card(
            state,
            &spec,
            &["ittai-bento-card", "ittai-bento-small"],
            CardFill::None,
            28,
            false,
            None,
            32,
            158,
            1,
            None,
        ));
    }
    top_row.append(&side);
    bento.append(&top_row);

    let bottom_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    if let Some(spec) = find("bulk-renamer") {
        let wide = sticker_card(
            state,
            &spec,
            &["ittai-bento-card"],
            CardFill::Yellow,
            34,
            false,
            None,
            64,
            208,
            2,
            None,
        );
        wide.set_hexpand(true);
        bottom_row.append(&wide);
    } else if let Some(spec) = specs.get(1) {
        bottom_row.append(&sticker_card(
            state,
            spec,
            &["ittai-bento-card"],
            CardFill::Yellow,
            34,
            false,
            None,
            64,
            208,
            2,
            None,
        ));
    }
    if let Some(spec) = find("qr-studio") {
        let square = sticker_card(
            state,
            &spec,
            &[
                "ittai-bento-card",
                "ittai-bento-square",
                "ittai-bento-small",
            ],
            CardFill::None,
            34,
            false,
            None,
            48,
            208,
            2,
            None,
        );
        square.set_hexpand(false);
        square.set_size_request(220, -1);
        bottom_row.append(&square);
    } else if let Some(spec) = specs.get(2) {
        let square = sticker_card(
            state,
            spec,
            &[
                "ittai-bento-card",
                "ittai-bento-square",
                "ittai-bento-small",
            ],
            CardFill::None,
            34,
            false,
            None,
            48,
            208,
            2,
            None,
        );
        square.set_hexpand(false);
        square.set_size_request(220, -1);
        bottom_row.append(&square);
    }
    bento.append(&bottom_row);
    content.append(&bento);

    let results_section = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let results_title = gtk::Label::new(Some(&tr("Results")));
    results_title.add_css_class("ittai-section-title");
    results_title.set_xalign(0.0);
    results_section.append(&results_title);
    let home_results = gtk::FlowBox::new();
    configure_flow(&home_results, 4);
    home_results.set_min_children_per_line(4);
    results_section.append(&home_results);
    results_section.set_visible(false);
    content.append(&results_section);

    {
        let s = state.borrow();
        *s.home_bento.borrow_mut() = Some(bento);
        *s.home_grid.borrow_mut() = Some(home_results);
        *s.home_results_section.borrow_mut() = Some(results_section);
    }
    refresh_grid(state);
    page_scroller(&content)
}

fn build_tools_page(state: &Rc<RefCell<DashState>>) -> gtk::ScrolledWindow {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    content.set_margin_top(28);
    content.set_margin_bottom(28);
    content.set_margin_start(28);
    content.set_margin_end(28);

    let title = gtk::Label::new(Some(&tr("All Tools")));
    title.add_css_class("ittai-page-title");
    title.set_xalign(0.0);
    content.append(&title);

    let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    search_box.add_css_class("ittai-home-search-box");
    search_box.set_size_request(-1, 58);
    search_box.append(&riso_glyph("search", 22, false));
    let search_entry = gtk::Entry::new();
    search_entry.add_css_class("ittai-home-search");
    search_entry.set_placeholder_text(Some(&tr("Search tools, for example rename or QR")));
    search_entry.set_hexpand(true);
    search_entry.set_valign(gtk::Align::Center);
    search_entry.update_property(&[gtk::accessible::Property::Label(&tr("Search tools"))]);
    {
        let state = state.clone();
        search_entry.connect_changed(move |entry| {
            *state.borrow().query.borrow_mut() = entry.text().to_string();
            refresh_grid(&state);
        });
    }
    search_box.append(&search_entry);
    content.append(&search_box);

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
    grid.set_min_children_per_line(4);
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
        &tr("Nothing here yet."),
        &tr("Plugins will show up here when they are ready."),
        None,
    );
    state.set_vexpand(true);
    container.append(&state);
    page_scroller(&container)
}

fn parse_folders(text: &str) -> Vec<PathBuf> {
    text.split(':')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

fn spawn_index_command(args: &[&str]) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut command = std::process::Command::new(exe);
    command
        .arg("index")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Ok(mut child) = command.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn folder_entry(
    state: &Rc<RefCell<DashState>>,
    initial: &[PathBuf],
    placeholder: &str,
    apply: fn(&mut SearchSettings, Vec<PathBuf>),
) -> gtk::Entry {
    let text = initial
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(":");
    let entry = gtk::Entry::new();
    entry.set_text(&text);
    entry.set_placeholder_text(Some(placeholder));
    entry.set_hexpand(true);
    let state = state.clone();
    entry.connect_changed(move |entry| {
        let folders = parse_folders(&entry.text());
        let s = state.borrow();
        apply(&mut s.settings.borrow_mut().search, folders);
        save_settings(&s);
    });
    entry
}

fn index_status_text(paths: Option<&Paths>) -> String {
    let Some(paths) = paths else {
        return tr("Index status is unavailable.");
    };
    let index_dir = paths.index_dir();
    let stored = ittai_index::read_status(&index_dir);
    let size = ittai_index::index_size_bytes(&index_dir);
    let paused = ittai_index::is_paused(&index_dir);
    let Some(status) = stored else {
        return tr("No index yet. Rebuild to index your folders.");
    };
    let updated = if status.updated_unix == 0 {
        tr("never")
    } else {
        ittai_index::model::format_date(status.updated_unix as i64)
    };
    format!(
        "{} {} · {} {} · {} {} · {} {} · {} {}",
        tr("Phase:"),
        status.phase,
        tr("Files indexed:"),
        status.files,
        tr("Last update:"),
        updated,
        tr("Index size:"),
        ittai_index::model::format_size(size),
        tr("Paused:"),
        paused
    )
}

fn build_search_section(state: &Rc<RefCell<DashState>>) -> gtk::Box {
    let section = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let title = gtk::Label::new(Some(&tr("Search")));
    title.add_css_class("ittai-section-title");
    title.set_xalign(0.0);
    section.append(&title);

    let search = state.borrow().settings.borrow().search.clone();
    type ToggleSpec = (
        &'static str,
        &'static str,
        fn(&mut SearchSettings) -> &mut bool,
        bool,
    );
    let toggles: [ToggleSpec; 5] = [
        (
            "Tools",
            "Include built-in and plugin tools in launcher results.",
            |search| &mut search.tools,
            search.tools,
        ),
        (
            "Apps",
            "Include desktop apps and app actions in launcher results.",
            |search| &mut search.apps,
            search.apps,
        ),
        (
            "Settings",
            "Include desktop settings panels and ittai settings pages.",
            |search| &mut search.settings,
            search.settings,
        ),
        (
            "Files",
            "Include indexed file and folder names and paths.",
            |search| &mut search.files,
            search.files,
        ),
        (
            "Answers",
            "Include math, units, time zones, lock and sleep actions.",
            |search| &mut search.answers,
            search.answers,
        ),
    ];
    for (label, description, field, initial) in toggles {
        let state = state.clone();
        let row = ToggleRow::new(&tr(label), &tr(description), initial, move |active| {
            let s = state.borrow();
            *field(&mut s.settings.borrow_mut().search) = active;
            save_settings(&s);
        });
        section.append(row.widget());
    }

    let folders = gtk::Box::new(gtk::Orientation::Vertical, 8);
    folders.add_css_class("ittai-card");
    let include = folder_entry(
        state,
        &search.include_folders,
        &tr("Folders to index, separated by : (empty uses Documents, Downloads, home)"),
        |search, folders| search.include_folders = folders,
    );
    folders.append(&setting_row(
        &tr("Include folders"),
        &tr("Folders to index, separated by :. Empty uses your default folders."),
        &include,
    ));
    let exclude = folder_entry(
        state,
        &search.exclude_folders,
        &tr("Folders to skip, separated by :"),
        |search, folders| search.exclude_folders = folders,
    );
    folders.append(&setting_row(
        &tr("Exclude folders"),
        &tr("Folders and their subfolders are skipped."),
        &exclude,
    ));
    let content = folder_entry(
        state,
        &search.content_folders,
        &tr("Opt in to content search for these folders, separated by :"),
        |search, folders| search.content_folders = folders,
    );
    folders.append(&setting_row(
        &tr("Content search folders"),
        &tr("Off by default. Only text files up to the size cap are indexed."),
        &content,
    ));
    section.append(&folders);

    let status_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    status_card.add_css_class("ittai-card");
    let status_label = gtk::Label::new(Some(&tr("Loading index status…")));
    status_label.add_css_class("ittai-setting-description");
    status_label.set_xalign(0.0);
    status_label.set_wrap(true);
    status_card.append(&status_label);
    let paths = Paths::from_env().ok();
    let status_label_update = status_label.clone();
    let paths_update = paths.clone();
    status_label_update.set_text(&index_status_text(paths_update.as_ref()));
    let status_weak = status_label.downgrade();
    gtk::glib::timeout_add_local(Duration::from_secs(1), move || {
        let Some(label) = status_weak.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        label.set_text(&index_status_text(paths_update.as_ref()));
        gtk::glib::ControlFlow::Continue
    });
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (label, command) in [
        (tr("Pause"), "pause"),
        (tr("Resume"), "resume"),
        (tr("Rebuild"), "rebuild"),
        (tr("Wipe"), "wipe"),
    ] {
        let button = gtk::Button::with_label(&label);
        button.add_css_class("ittai-launcher-action");
        button.update_property(&[gtk::accessible::Property::Label(&label)]);
        button.connect_clicked(move |_| spawn_index_command(&[command]));
        buttons.append(&button);
    }
    status_card.append(&buttons);
    section.append(&status_card);

    let limits = gtk::Box::new(gtk::Orientation::Vertical, 8);
    limits.add_css_class("ittai-card");
    let state_battery = state.clone();
    let battery_row = ToggleRow::new(
        &tr("Pause indexing on battery"),
        &tr("Skip background index runs while the machine runs on battery."),
        search.pause_on_battery,
        move |active| {
            let s = state_battery.borrow();
            s.settings.borrow_mut().search.pause_on_battery = active;
            save_settings(&s);
        },
    );
    limits.append(battery_row.widget());

    let cpu_labels = ["25%", "50%", "75%", "100%"];
    let cpu_drop = gtk::DropDown::from_strings(&cpu_labels);
    cpu_drop.set_selected(match search.max_cpu_percent {
        0..=37 => 0,
        38..=62 => 1,
        63..=87 => 2,
        _ => 3,
    });
    cpu_drop.update_property(&[gtk::accessible::Property::Label(&tr("CPU limit"))]);
    {
        let state = state.clone();
        let handle = cpu_drop.clone();
        cpu_drop.connect_selected_notify(move |_| {
            let percent = match handle.selected() {
                0 => 25,
                1 => 50,
                2 => 75,
                _ => 100,
            };
            let s = state.borrow();
            s.settings.borrow_mut().search.max_cpu_percent = percent;
            save_settings(&s);
        });
    }
    limits.append(&setting_row(
        &tr("CPU limit"),
        &tr("Background indexing waits while CPU pressure is above this limit."),
        &cpu_drop,
    ));

    let thread_labels = ["1", "2"];
    let thread_drop = gtk::DropDown::from_strings(&thread_labels);
    thread_drop.set_selected(if search.max_threads > 1 { 1 } else { 0 });
    thread_drop.update_property(&[gtk::accessible::Property::Label(&tr("Worker threads"))]);
    {
        let state = state.clone();
        let handle = thread_drop.clone();
        thread_drop.connect_selected_notify(move |_| {
            let threads = if handle.selected() > 0 { 2 } else { 1 };
            let s = state.borrow();
            s.settings.borrow_mut().search.max_threads = threads;
            save_settings(&s);
        });
    }
    limits.append(&setting_row(
        &tr("Worker threads"),
        &tr("One thread is the default. Two is available for fast local disks."),
        &thread_drop,
    ));
    section.append(&limits);

    let notice = gtk::Label::new(Some(&tr(
        "In a Flatpak sandbox the index sees only folders the file chooser portal grants. ittai asks the desktop for access instead of reading outside the sandbox.",
    )));
    notice.add_css_class("ittai-setting-description");
    notice.set_xalign(0.0);
    notice.set_wrap(true);
    section.append(&notice);
    section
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

    let shortcut_title = gtk::Label::new(Some(&tr("Shortcuts")));
    shortcut_title.add_css_class("ittai-section-title");
    shortcut_title.set_xalign(0.0);
    content.append(&shortcut_title);
    content.append(&build_shortcut_row(
        state,
        Target::Launcher,
        &tr("Launcher shortcut"),
        &tr("Shows or hides the search bar over any window."),
    ));
    content.append(&build_shortcut_row(
        state,
        Target::Dashboard,
        &tr("Open dashboard"),
        &tr("Opens the ittai dashboard window."),
    ));

    content.append(&build_search_section(state));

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

    let nav_shell = gtk::Overlay::new();
    nav_shell.add_css_class("ittai-nav-rail");
    nav_shell.set_size_request(232, -1);
    nav_shell.set_margin_top(16);
    nav_shell.set_margin_bottom(16);
    nav_shell.set_margin_start(16);
    nav_shell.set_margin_end(16);
    nav_shell.set_valign(gtk::Align::Fill);
    nav_shell.set_hexpand(false);
    let pattern = PatternBackground::new(PatternKind::Dots, false);
    pattern.widget().set_halign(gtk::Align::Fill);
    pattern.widget().set_valign(gtk::Align::Fill);
    nav_shell.set_child(Some(pattern.widget()));

    let nav = gtk::Box::new(gtk::Orientation::Vertical, 8);
    nav.add_css_class("ittai-nav-content");
    nav.set_hexpand(true);
    nav.set_vexpand(true);
    nav.append(&brand_mark());
    let nav_caption = gtk::Label::new(Some(&tr("PRIVATE TOOLBOX")));
    nav_caption.add_css_class("ittai-nav-caption");
    nav_caption.set_xalign(0.0);
    nav.append(&nav_caption);
    let gap = gtk::Box::new(gtk::Orientation::Vertical, 0);
    gap.set_size_request(-1, 14);
    nav.append(&gap);

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_named(&build_home_page(state), Some(Page::Home.stack_name()));
    stack.add_named(&build_tools_page(state), Some(Page::Tools.stack_name()));
    stack.add_named(
        &build_plugin_store_page(),
        Some(Page::PluginStore.stack_name()),
    );
    stack.add_named(
        &build_settings_page(state),
        Some(Page::Settings.stack_name()),
    );

    let pages = [Page::Home, Page::Tools, Page::PluginStore, Page::Settings];
    let mut nav_buttons: Vec<(Page, gtk::Button)> = Vec::new();
    for page in pages {
        let button = gtk::Button::new();
        button.add_css_class("ittai-nav-item");
        button.set_hexpand(true);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.append(&riso_glyph(page.glyph(), 18, false));
        let label = gtk::Label::new(Some(&page.label()));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        button.set_child(Some(&row));
        button.update_property(&[gtk::accessible::Property::Label(&page.label())]);
        nav.append(&button);
        nav_buttons.push((page, button));
    }
    let nav_grow = gtk::Box::new(gtk::Orientation::Vertical, 0);
    nav_grow.set_vexpand(true);
    nav.append(&nav_grow);
    let nav_note = gtk::Label::new(Some(&tr("NO ACCOUNT. NO CLOUD.")));
    nav_note.add_css_class("ittai-nav-caption");
    nav_note.set_xalign(0.0);
    nav.append(&nav_note);
    nav_shell.add_overlay(&nav);
    outer.append(&nav_shell);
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
    show_page(Page::Home);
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

fn binding_for(target: Target, settings: &Settings) -> &ShortcutBinding {
    match target {
        Target::Launcher => &settings.shortcut.launcher,
        Target::Dashboard => &settings.shortcut.dashboard,
    }
}

fn binding_summary(binding: &ShortcutBinding) -> String {
    if binding.method.is_empty() || binding.binding.is_empty() {
        return tr("Not set");
    }
    let method_label = Method::from_str(&binding.method)
        .map(|method| method.label().to_string())
        .unwrap_or_else(|| binding.method.clone());
    let verified = if binding.verified {
        tr("verified")
    } else {
        tr("not verified")
    };
    format!("{}: {method_label} ({verified})", binding.binding)
}

fn build_shortcut_row(
    state: &Rc<RefCell<DashState>>,
    target: Target,
    title: &str,
    description: &str,
) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 8);
    row.add_css_class("ittai-setting-row");
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-setting-title");
    title_label.set_xalign(0.0);
    title_label.set_wrap(true);
    row.append(&title_label);
    let desc = gtk::Label::new(Some(description));
    desc.add_css_class("ittai-setting-description");
    desc.set_xalign(0.0);
    desc.set_wrap(true);
    row.append(&desc);
    let summary = {
        let state_ref = state.borrow();
        let settings = state_ref.settings.borrow();
        binding_summary(binding_for(target, &settings))
    };
    let status = gtk::Label::new(Some(&summary));
    status.add_css_class("ittai-status");
    status.set_xalign(0.0);
    status.set_wrap(true);
    row.append(&status);
    {
        let state_ref = state.borrow();
        match target {
            Target::Launcher => {
                *state_ref.shortcut_launcher_label.borrow_mut() = Some(status.clone());
            }
            Target::Dashboard => {
                *state_ref.shortcut_dashboard_label.borrow_mut() = Some(status.clone());
            }
        }
    }
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let change = gtk::Button::with_label(&tr("Change"));
    change.add_css_class("ittai-button");
    change.update_property(&[gtk::accessible::Property::Label(&tr("Change"))]);
    {
        change.connect_clicked(move |_| {
            crate::commands::spawn_shortcut_window(&["--target", target.as_str()]);
        });
    }
    let test = gtk::Button::with_label(&tr("Test"));
    test.add_css_class("ittai-button");
    test.update_property(&[gtk::accessible::Property::Label(&tr("Test"))]);
    {
        test.connect_clicked(move |_| {
            crate::commands::spawn_shortcut_window(&["--test", "--target", target.as_str()]);
        });
    }
    let remove = gtk::Button::with_label(&tr("Remove"));
    remove.add_css_class("ittai-button");
    remove.set_halign(gtk::Align::Start);
    remove.update_property(&[gtk::accessible::Property::Label(&tr("Remove"))]);
    {
        let state_remove = state.clone();
        remove.connect_clicked(move |_| {
            let overlay = state_remove.borrow().overlay.borrow().clone();
            let (tx, rx) = std::sync::mpsc::channel::<Result<bool, String>>();
            std::thread::spawn(move || {
                let _ = tx.send(crate::commands::remove_shortcut(target));
            });
            let state_poll = state_remove.clone();
            gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
                Ok(Ok(removed)) => {
                    refresh_shortcut_labels(&state_poll);
                    let text = if removed {
                        tr("Shortcut removed.")
                    } else {
                        tr("No shortcut was set.")
                    };
                    Toast::show(&overlay, &text);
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
    buttons.append(&change);
    buttons.append(&test);
    buttons.append(&remove);
    row.append(&buttons);
    row
}

fn apply_shortcut_settings(state: &Rc<RefCell<DashState>>, settings: Settings) {
    let launcher_text = binding_summary(binding_for(Target::Launcher, &settings));
    let dashboard_text = binding_summary(binding_for(Target::Dashboard, &settings));
    let state_ref = state.borrow();
    state_ref.settings.borrow_mut().shortcut = settings.shortcut;
    if let Some(label) = state_ref.shortcut_launcher_label.borrow().as_ref() {
        label.set_text(&launcher_text);
    }
    if let Some(label) = state_ref.shortcut_dashboard_label.borrow().as_ref() {
        label.set_text(&dashboard_text);
    }
}

fn refresh_shortcut_labels(state: &Rc<RefCell<DashState>>) {
    let Some(store) = state.borrow().settings_store.clone() else {
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel::<Result<Settings, String>>();
    std::thread::spawn(move || {
        let _ = tx.send(store.load().map_err(|error| error.to_string()));
    });
    let state = state.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
        Ok(Ok(settings)) => {
            apply_shortcut_settings(&state, settings);
            gtk::glib::ControlFlow::Break
        }
        Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            gtk::glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
    });
}

fn schedule_shortcut_prompt(state: &Rc<RefCell<DashState>>) {
    let (settings, store) = {
        let state_ref = state.borrow();
        (
            state_ref.settings.borrow().clone(),
            state_ref.settings_store.clone(),
        )
    };
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Settings)>();
    std::thread::spawn(move || {
        let ctx = ShortcutContext::from_env();
        let needs_runtime = matches!(
            Method::from_str(&settings.shortcut.launcher.method),
            Some(Method::Portal | Method::X11)
        );
        let runtime = if needs_runtime {
            crate::shortcut_state::live_runtime_state()
        } else {
            None
        };
        let original = settings.clone();
        let mut updated = settings;
        crate::shortcut_state::clear_stale_flags(&mut updated, runtime.as_ref(), &ctx);
        let needs_setup = crate::shortcut_state::launcher_missing(&updated, runtime.as_ref(), &ctx);
        if updated.shortcut != original.shortcut
            && let Some(store) = store
        {
            let _ = store.save(&updated);
        }
        let _ = tx.send((needs_setup, updated));
    });
    let state = state.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(60), move || match rx.try_recv() {
        Ok((needs_setup, updated)) => {
            apply_shortcut_settings(&state, updated);
            if needs_setup {
                crate::commands::spawn_shortcut_window(&["--auto"]);
            }
            gtk::glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
    });
}

fn make_state(
    index: ToolIndex,
    theme: ThemeManager,
    settings: Settings,
    store: Option<SettingsStore>,
    window: &adw::ApplicationWindow,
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
        home_grid: RefCell::new(None),
        home_bento: RefCell::new(None),
        home_results_section: RefCell::new(None),
        favorites_box: RefCell::new(gtk::FlowBox::new()),
        favorites_section: RefCell::new(gtk::Box::new(gtk::Orientation::Vertical, 0)),
        recent_box: RefCell::new(gtk::FlowBox::new()),
        recent_section: RefCell::new(gtk::Box::new(gtk::Orientation::Vertical, 0)),
        chip_buttons: RefCell::new(Vec::new()),
        shortcut_launcher_label: RefCell::new(None),
        shortcut_dashboard_label: RefCell::new(None),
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

    let overlay_placeholder = gtk::Overlay::new();
    let state = make_state(
        embedded_index(),
        theme_manager,
        settings,
        store,
        &window,
        &overlay_placeholder,
    );
    let show_page = build_ui(&window, &state);
    if with_window {
        load_user_data(&state, None);
        {
            let state_focus = state.clone();
            window.connect_notify_local(Some("is-active"), move |window, _| {
                if window.is_active() {
                    refresh_shortcut_labels(&state_focus);
                }
            });
        }
    }
    (window, state, show_page)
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
                let page = Page::from_name(name).unwrap_or(Page::Home);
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
                .unwrap_or(Page::Home);
            show_page(page);
            schedule_shortcut_prompt(&state);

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
    let initial = Page::from_name(&page).unwrap_or(Page::Home);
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
