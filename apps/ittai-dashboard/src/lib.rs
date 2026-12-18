//! ittai-dashboard: tool launcher and overview window.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;

use ittai_core::i18n::tr;
use ittai_core::index::ToolIndex;
use ittai_core::launch::command_for;
use ittai_core::search::{ToolUsage, search};
use ittai_core::theme::{AccentColor, GlassMode, ThemeMode, ThemeState};
use ittai_core::tool::{ToolCategory, ToolSpec};
use ittai_storage::{
    DashboardCloseBehavior, Database, LauncherMode, Paths, Settings, SettingsStore,
};
use ittai_ui::{
    BadgeTone, SearchEntry, ThemeManager, Toast, ToggleRow, ToolCard, badge, brand_mark, button,
    capability_notice, card, empty_state, icon_tile, primary_button, section_header,
};

const APP_ID: &str = "io.github.abhijeet-rai.Ittai";

type PageHook = Rc<RefCell<Option<Rc<dyn Fn(Page)>>>>;
type RefreshHook = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
type ShowHook = Rc<dyn Fn()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    AllTools,
    PluginStore,
    InstalledPlugins,
    Favorites,
    Recent,
    Settings,
}

impl Page {
    fn all() -> [(Page, &'static str, &'static str, &'static str); 7] {
        [
            (Page::Home, "go-home-symbolic", "Home", "home"),
            (
                Page::AllTools,
                "view-grid-symbolic",
                "All Tools",
                "all-tools",
            ),
            (
                Page::PluginStore,
                "system-software-install-symbolic",
                "Plugin Store",
                "plugin-store",
            ),
            (
                Page::InstalledPlugins,
                "folder-download-symbolic",
                "Installed Plugins",
                "installed-plugins",
            ),
            (
                Page::Favorites,
                "starred-symbolic",
                "Favorites",
                "favorites",
            ),
            (
                Page::Recent,
                "document-open-recent-symbolic",
                "Recent Activity",
                "recent",
            ),
            (
                Page::Settings,
                "emblem-system-symbolic",
                "Settings",
                "settings",
            ),
        ]
    }

    fn index(self) -> usize {
        Self::all()
            .iter()
            .position(|(page, ..)| *page == self)
            .unwrap_or(0)
    }

    /// Stack page name.
    pub fn stack_name(self) -> &'static str {
        Self::all()[self.index()].3
    }

    /// Parse a page name for previews.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::all()
            .into_iter()
            .find(|(_, _, _, stack)| *stack == name)
            .map(|(page, ..)| page)
    }
}

struct AppState {
    index: ToolIndex,
    theme: ThemeManager,
    db_path: Option<PathBuf>,
    db: Option<Database>,
    usage: HashMap<String, ToolUsage>,
    usage_loaded: bool,
    settings: Rc<RefCell<Settings>>,
    settings_store: Option<SettingsStore>,
}

fn setting_row_control(title: &str, description: &str, control: &gtk::Widget) -> gtk::Box {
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

fn resolve_host_binary() -> String {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("ittai-host");
        if sibling.is_file() {
            return sibling.display().to_string();
        }
    }
    "ittai-host".to_string()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// Format a Unix timestamp as UTC `YYYY-MM-DD HH:MM`.
fn format_timestamp(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let secs = unix % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        secs / 3600,
        (secs % 3600) / 60
    )
}

fn ensure_db(state: &mut AppState) -> Result<(), String> {
    if state.db.is_some() {
        return Ok(());
    }
    let path = state
        .db_path
        .clone()
        .ok_or_else(|| tr("no data directory available"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut db = Database::open(&path).map_err(|error| error.to_string())?;
    db.migrate().map_err(|error| error.to_string())?;
    state.db = Some(db);
    Ok(())
}

fn load_usage_if_needed(state: &mut AppState) {
    if state.usage_loaded || state.db_path.is_none() {
        return;
    }
    if let Err(error) = ensure_db(state) {
        eprintln!("ittai: {error}");
        return;
    }
    let usage = state.db.as_ref().and_then(|db| db.tool_usage().ok());
    if let Some(usage) = usage {
        state.usage = usage;
        state.usage_loaded = true;
    }
}

fn resolve_tool_binary(binary: &str) -> PathBuf {
    if binary.contains('/') {
        return PathBuf::from(binary);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(binary);
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from(binary)
}

fn launch_tool(state: &Rc<RefCell<AppState>>, spec: &ToolSpec, overlay: &gtk::Overlay) {
    let program = resolve_tool_binary(&spec.launch.binary);
    let mut command = if program == Path::new(&spec.launch.binary) {
        command_for(spec, &[], &[])
    } else {
        let mut command = std::process::Command::new(&program);
        command.args(&spec.launch.args);
        command
    };

    match command.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            {
                let mut guard = state.borrow_mut();
                if let Err(error) = ensure_db(&mut guard) {
                    eprintln!("ittai: {error}");
                }
                let loaded = guard.usage_loaded;
                let new_usage = match guard.db.as_ref() {
                    Some(db) => {
                        if let Err(error) = db.record_tool_launch(&spec.id, now_unix()) {
                            eprintln!("ittai: cannot record tool launch: {error}");
                        }
                        if loaded { db.tool_usage().ok() } else { None }
                    }
                    None => None,
                };
                if let Some(usage) = new_usage {
                    guard.usage = usage;
                }
            }
            Toast::show(overlay, &format!("{}: {}", tr("Launched"), tr(&spec.name)));
        }
        Err(error) => {
            Toast::show(
                overlay,
                &format!("{}: {error}", tr("Could not launch tool")),
            );
        }
    }
}

fn update_theme<F: FnOnce(&mut ThemeState)>(state: &Rc<RefCell<AppState>>, change: F) {
    let guard = state.borrow_mut();
    let mut next = guard.theme.state();
    change(&mut next);
    guard.theme.apply(next);
}

fn scroll_page(content: &gtk::Box) -> gtk::ScrolledWindow {
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_hexpand(true);
    scroller.set_vexpand(true);
    scroller.set_child(Some(content));
    scroller
}

fn page_content(title: &str, description: &str) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let header = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-page-title");
    title_label.set_xalign(0.0);
    header.append(&title_label);
    let description_label = gtk::Label::new(Some(description));
    description_label.add_css_class("ittai-page-description");
    description_label.set_xalign(0.0);
    description_label.set_wrap(true);
    header.append(&description_label);
    content.append(&header);
    content
}

/// Honest placeholder page: a capability notice states what is missing and
/// which later feature or setting it depends on, plus an empty state.
fn placeholder_page(
    title: &str,
    description: &str,
    icon: &str,
    notice_title: &str,
    notice_detail: &str,
    empty_title: &str,
    empty_description: &str,
) -> gtk::ScrolledWindow {
    let content = page_content(title, description);
    let notice = capability_notice::<fn()>(notice_title, notice_detail, None);
    content.append(&notice);
    let empty = empty_state(icon, empty_title, empty_description, None);
    empty.set_vexpand(false);
    content.append(&empty);
    scroll_page(&content)
}

fn build_home_page(state: &Rc<RefCell<AppState>>, go_to: &PageHook) -> gtk::ScrolledWindow {
    let content = page_content(
        &tr("Home"),
        &tr("Everything runs on your machine. No account, no network, no telemetry."),
    );

    let tool_count = state.borrow().index.tools.len();
    let hero = card();
    hero.append(&brand_mark());

    let title = gtk::Label::new(Some(&tr("Welcome to ittai")));
    title.add_css_class("ittai-section-title");
    title.set_xalign(0.0);
    hero.append(&title);

    let description = gtk::Label::new(Some(&tr(
        "A lightweight, offline-first toolbox. Pick a tool, open it in its own process, and close it when you are done.",
    )));
    description.add_css_class("ittai-page-description");
    description.set_xalign(0.0);
    description.set_wrap(true);
    description.set_max_width_chars(72);
    hero.append(&description);

    let stats = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    stats.append(&badge(
        &format!(
            "{} {}",
            tool_count,
            if tool_count == 1 {
                tr("tool")
            } else {
                tr("tools")
            }
        ),
        BadgeTone::Accent,
    ));
    stats.append(&badge(&tr("Offline first"), BadgeTone::Muted));
    stats.append(&badge(&tr("No root"), BadgeTone::Muted));
    hero.append(&stats);

    let browse = primary_button(&tr("Browse all tools"), {
        let go_to = go_to.clone();
        move || {
            let next = go_to.borrow().clone();
            if let Some(next) = next {
                next(Page::AllTools);
            }
        }
    });
    browse.set_halign(gtk::Align::Start);
    hero.append(&browse);
    content.append(&hero);

    content.append(&section_header(&tr("Quick start"), None, None));
    let steps = card();
    steps.add_css_class("list");
    for (index, text) in [
        (
            "1",
            tr(
                "Open All Tools and start typing a name, keyword, category, or a word with a small typo.",
            ),
        ),
        (
            "2",
            tr("Each tool opens in its own process and exits when its window closes."),
        ),
        (
            "3",
            tr("Theme, accent, glass and motion live in Settings and are saved in settings.toml."),
        ),
    ] {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.add_css_class("ittai-setting-row");
        let number = badge(index, BadgeTone::Accent);
        number.set_valign(gtk::Align::Start);
        row.append(&number);
        let label = gtk::Label::new(Some(&text));
        label.add_css_class("ittai-setting-description");
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.set_hexpand(true);
        row.append(&label);
        steps.append(&row);
    }
    content.append(&steps);

    scroll_page(&content)
}

fn build_all_tools_page(
    state: &Rc<RefCell<AppState>>,
    overlay: &gtk::Overlay,
) -> (gtk::ScrolledWindow, Rc<dyn Fn()>) {
    let content = page_content(
        &tr("All Tools"),
        &tr(
            "Search by name, keyword, category, or a close spelling. Tools you launch more often rank first.",
        ),
    );

    let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let refresh_slot: RefreshHook = Rc::new(RefCell::new(None));

    let entry = SearchEntry::new(&tr("Search tools"), &tr("Search tools"), {
        let slot = refresh_slot.clone();
        move |_| {
            let refresh = slot.borrow().clone();
            if let Some(refresh) = refresh {
                refresh();
            }
        }
    });
    search_row.append(entry.widget());

    let count_label = gtk::Label::new(None);
    count_label.add_css_class("ittai-section-subtitle");
    count_label.set_valign(gtk::Align::Center);
    search_row.append(&count_label);
    content.append(&search_row);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    list.set_hexpand(true);
    content.append(&list);

    let refresh: Rc<dyn Fn()> = Rc::new({
        let state = state.clone();
        let entry = entry.clone();
        let list = list.clone();
        let count_label = count_label.clone();
        let overlay = overlay.clone();
        let slot = refresh_slot.clone();
        move || {
            let query = entry.text();
            let tools: Vec<ToolSpec> = {
                let guard = state.borrow();
                search(&guard.index.tools, &query, &guard.usage, now_unix())
                    .into_iter()
                    .map(|hit| hit.tool.clone())
                    .collect()
            };
            let hits = tools.len();
            count_label.set_text(&format!(
                "{} {}",
                hits,
                if hits == 1 { tr("tool") } else { tr("tools") }
            ));
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            if tools.is_empty() {
                let clear = button(&tr("Clear search"), {
                    let entry = entry.clone();
                    move || {
                        entry.set_text("");
                        entry.widget().grab_focus();
                    }
                });
                let message = if query.trim().is_empty() {
                    tr("No tools are installed yet.")
                } else {
                    format!(
                        "{} \"{}\". {}",
                        tr("Nothing matched"),
                        query.trim(),
                        tr("Try a shorter word or a category.")
                    )
                };
                list.append(&empty_state(
                    "system-search-symbolic",
                    &tr("No tools match your search"),
                    &message,
                    Some(&clear),
                ));
                return;
            }
            for spec in tools {
                let mut localized = spec.clone();
                localized.name = tr(&spec.name);
                localized.short_description = tr(&spec.short_description);
                let category = tr(spec.category.label());
                let state = state.clone();
                let overlay = overlay.clone();
                let slot = slot.clone();
                let card = ToolCard::new(&localized, &category, move || {
                    launch_tool(&state, &spec, &overlay);
                    let refresh = slot.borrow().clone();
                    if let Some(refresh) = refresh {
                        refresh();
                    }
                });
                list.append(card.widget());
            }
        }
    });
    *refresh_slot.borrow_mut() = Some(refresh.clone());

    // Populate initial list without touching the database. Usage is loaded
    // when the page is first shown.
    refresh();

    let show: Rc<dyn Fn()> = Rc::new({
        let state = state.clone();
        let refresh = refresh.clone();
        move || {
            {
                let mut guard = state.borrow_mut();
                load_usage_if_needed(&mut guard);
            }
            refresh();
        }
    });

    (scroll_page(&content), show)
}

fn build_recent_page(state: &Rc<RefCell<AppState>>) -> (gtk::ScrolledWindow, Rc<dyn Fn()>) {
    let content = page_content(
        &tr("Recent Activity"),
        &tr("Tools you launch from the dashboard, newest first."),
    );
    let list = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&list);

    let refresh: Rc<dyn Fn()> = Rc::new({
        let state = state.clone();
        let list = list.clone();
        move || {
            let rows = {
                let mut guard = state.borrow_mut();
                if let Err(error) = ensure_db(&mut guard) {
                    eprintln!("ittai: {error}");
                }
                let recent = guard
                    .db
                    .as_ref()
                    .and_then(|db| db.recent_tool_usage(20).ok())
                    .unwrap_or_default();
                let usage = guard.db.as_ref().and_then(|db| db.tool_usage().ok());
                if let Some(usage) = usage {
                    guard.usage = usage;
                    guard.usage_loaded = true;
                }
                recent
            };

            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            if rows.is_empty() {
                list.append(&empty_state(
                    "document-open-recent-symbolic",
                    &tr("No recent activity"),
                    &tr("Open All Tools and launch a tool. It will appear here with its last used time."),
                    None,
                ));
                return;
            }
            for (tool_id, usage) in rows {
                let (name, category, icon) = {
                    let guard = state.borrow();
                    match guard.index.get(&tool_id) {
                        Some(spec) => (tr(&spec.name), spec.category, spec.icon.clone()),
                        None => (tool_id.clone(), ToolCategory::System, "star".to_string()),
                    }
                };
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
                row.add_css_class("ittai-card");
                row.add_css_class("tight");
                row.append(&icon_tile(&icon, category, false));

                let text = gtk::Box::new(gtk::Orientation::Vertical, 4);
                text.set_hexpand(true);
                text.set_valign(gtk::Align::Center);
                let name_label = gtk::Label::new(Some(&name));
                name_label.add_css_class("ittai-tool-name");
                name_label.set_xalign(0.0);
                text.append(&name_label);
                let detail = format!(
                    "{}: {} | {}: {}",
                    tr("Last used"),
                    format_timestamp(usage.last_used_at),
                    tr("Launches"),
                    usage.use_count
                );
                let detail_label = gtk::Label::new(Some(&detail));
                detail_label.add_css_class("ittai-tool-description");
                detail_label.set_xalign(0.0);
                detail_label.set_wrap(true);
                text.append(&detail_label);
                row.append(&text);
                list.append(&row);
            }
        }
    });

    let show: Rc<dyn Fn()> = Rc::new({
        let refresh = refresh.clone();
        move || refresh()
    });
    (scroll_page(&content), show)
}

fn setting_row<W: IsA<gtk::Widget>>(title: &str, description: &str, control: &W) -> gtk::Box {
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

fn dropdown_setting_row<F: Fn(usize) + 'static>(
    title: &str,
    description: &str,
    labels: &[String],
    selected: usize,
    on_change: F,
) -> gtk::Box {
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let dropdown = gtk::DropDown::from_strings(&refs);
    dropdown.set_selected(selected as u32);
    dropdown.update_property(&[gtk::accessible::Property::Label(title)]);
    dropdown.connect_selected_notify(move |dropdown| {
        on_change(dropdown.selected() as usize);
    });
    setting_row(title, description, &dropdown)
}

fn build_settings_page(state: &Rc<RefCell<AppState>>) -> gtk::ScrolledWindow {
    let (current, settings) = {
        let guard = state.borrow();
        (guard.theme.state(), guard.settings.borrow().clone())
    };
    let content = page_content(
        &tr("Settings"),
        &tr(
            "Appearance applies live. Launcher mode, closing behavior, autostart and shortcuts are saved in settings.toml.",
        ),
    );

    content.append(&section_header(&tr("Appearance"), None, None));
    let appearance = card();
    appearance.add_css_class("list");

    let theme_labels = vec![tr("System"), tr("Light"), tr("Dark")];
    let theme_selected = match current.theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    };
    appearance.append(&dropdown_setting_row(
        &tr("Theme"),
        &tr("Follow the desktop light or dark preference, or force one theme."),
        &theme_labels,
        theme_selected,
        {
            let state = state.clone();
            move |index| {
                let theme = match index {
                    1 => ThemeMode::Light,
                    2 => ThemeMode::Dark,
                    _ => ThemeMode::System,
                };
                update_theme(&state, |next| next.theme = theme);
            }
        },
    ));

    let accents = [
        AccentColor::Indigo,
        AccentColor::Violet,
        AccentColor::ElectricBlue,
        AccentColor::Cyan,
        AccentColor::Amber,
    ];
    let accent_labels: Vec<String> = accents.iter().map(|accent| tr(accent.label())).collect();
    let accent_selected = accents
        .iter()
        .position(|accent| *accent == current.accent)
        .unwrap_or(0);
    appearance.append(&dropdown_setting_row(
        &tr("Accent color"),
        &tr("Used for active rows, focus rings, badges and primary buttons."),
        &accent_labels,
        accent_selected,
        {
            let state = state.clone();
            move |index| {
                let accent = accents.get(index).copied().unwrap_or(AccentColor::Indigo);
                update_theme(&state, |next| next.accent = accent);
            }
        },
    ));

    let glass_modes = [GlassMode::Auto, GlassMode::Translucent, GlassMode::Solid];
    let glass_labels: Vec<String> = glass_modes.iter().map(|mode| tr(mode.label())).collect();
    let glass_selected = glass_modes
        .iter()
        .position(|mode| *mode == current.glass)
        .unwrap_or(0);
    appearance.append(&dropdown_setting_row(
        &tr("Glass surfaces"),
        &tr("Auto blurs inside the window when supported, Translucent skips blur, Solid uses opaque surfaces."),
        &glass_labels,
        glass_selected,
        {
            let state = state.clone();
            move |index| {
                let glass = glass_modes.get(index).copied().unwrap_or(GlassMode::Auto);
                update_theme(&state, |next| next.glass = glass);
            }
        },
    ));

    let reduce_row = ToggleRow::new(
        &tr("Reduce motion"),
        &tr("Turn off non-essential animations and transitions."),
        current.reduce_motion,
        {
            let state = state.clone();
            move |active| update_theme(&state, |next| next.reduce_motion = active)
        },
    );
    appearance.append(reduce_row.widget());
    content.append(&appearance);

    content.append(&section_header(&tr("Launcher and background"), None, None));
    let background = card();
    background.add_css_class("list");

    let launcher_modes = [LauncherMode::Resident, LauncherMode::Spawned];
    let launcher_labels: Vec<String> = launcher_modes.iter().map(|mode| tr(mode.label())).collect();
    let launcher_selected = launcher_modes
        .iter()
        .position(|mode| *mode == settings.launcher.mode)
        .unwrap_or(1);
    background.append(&dropdown_setting_row(
        &tr("Launcher mode"),
        &tr("Resident keeps a hidden launcher window in the host process. Spawned starts a launcher process on demand and exits on dismiss."),
        &launcher_labels,
        launcher_selected,
        {
            let state = state.clone();
            move |index| {
                let mode = launcher_modes.get(index).copied().unwrap_or_default();
                let (settings, store) = {
                    let guard = state.borrow();
                    let mut shared = guard.settings.borrow_mut();
                    shared.launcher.mode = mode;
                    (shared.clone(), guard.settings_store.clone())
                };
                if let Some(store) = store
                    && let Err(error) = store.save(&settings)
                {
                    eprintln!("ittai: cannot save settings: {error}");
                }
            }
        },
    ));

    let close_behaviors = [DashboardCloseBehavior::Quit, DashboardCloseBehavior::Hide];
    let close_labels: Vec<String> = close_behaviors
        .iter()
        .map(|behavior| tr(behavior.label()))
        .collect();
    let close_selected = close_behaviors
        .iter()
        .position(|behavior| *behavior == settings.dashboard.close_behavior)
        .unwrap_or(0);
    background.append(&dropdown_setting_row(
        &tr("Closing the dashboard"),
        &tr("Quit stops the dashboard process. Hide to background keeps the window hidden and the process running."),
        &close_labels,
        close_selected,
        {
            let state = state.clone();
            move |index| {
                let behavior = close_behaviors.get(index).copied().unwrap_or_default();
                let (settings, store) = {
                    let guard = state.borrow();
                    let mut shared = guard.settings.borrow_mut();
                    shared.dashboard.close_behavior = behavior;
                    (shared.clone(), guard.settings_store.clone())
                };
                if let Some(store) = store
                    && let Err(error) = store.save(&settings)
                {
                    eprintln!("ittai: cannot save settings: {error}");
                }
            }
        },
    ));

    let autostart_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let autostart_status = gtk::Label::new(Some(&if ittai_portals::xdg_autostart_enabled() {
        tr("XDG autostart file is present.")
    } else {
        tr("XDG autostart file is not present.")
    }));
    autostart_status.add_css_class("ittai-setting-description");
    autostart_status.set_hexpand(true);
    autostart_status.set_xalign(0.0);
    autostart_status.set_wrap(true);
    autostart_controls.append(&autostart_status);
    let autostart_button = button(&tr("Enable autostart"), {
        let label = autostart_status.clone();
        let command = vec![resolve_host_binary(), "--gapplication-service".to_string()];
        move || {
            let caps = ittai_platform::detect();
            if caps.portals.background {
                label.set_text(&tr("Requesting autostart from the desktop portal..."));
                let label = label.clone();
                let command = command.clone();
                let fallback = command.clone();
                gtk::glib::spawn_future_local(async move {
                    let result = ittai_portals::request_portal_autostart(command).await;
                    let text = match result {
                        ittai_portals::AutostartPortalResult::Accepted {
                            auto_start,
                            run_in_background,
                        } => format!(
                            "{} auto_start={auto_start} run_in_background={run_in_background}",
                            tr("Desktop portal accepted autostart:")
                        ),
                        ittai_portals::AutostartPortalResult::Refused(message) => {
                            format!("{} {message}", tr("Desktop portal refused:"))
                        }
                        ittai_portals::AutostartPortalResult::Error(message) => {
                            match ittai_portals::write_xdg_autostart(&fallback) {
                                Ok(path) => format!(
                                    "{} {message}. {} {}",
                                    tr("Desktop portal error:"),
                                    tr("Fallback XDG autostart file written:"),
                                    path.display()
                                ),
                                Err(error) => format!(
                                    "{} {message}. {} {error}",
                                    tr("Desktop portal error:"),
                                    tr("Fallback XDG autostart failed:")
                                ),
                            }
                        }
                    };
                    label.set_text(&text);
                });
            } else {
                match ittai_portals::write_xdg_autostart(&command) {
                    Ok(path) => label.set_text(&format!(
                        "{} {}",
                        tr("XDG autostart file written:"),
                        path.display()
                    )),
                    Err(error) => label.set_text(&format!(
                        "{} {error}",
                        tr("Cannot write XDG autostart file:")
                    )),
                }
            }
        }
    });
    autostart_controls.append(&autostart_button);
    let autostart_row = setting_row_control(
        &tr("Start at login"),
        &tr(
            "Uses the Background portal when available and writes an XDG autostart file as the fallback.",
        ),
        autostart_controls.upcast_ref(),
    );
    background.append(&autostart_row);

    let caps = ittai_platform::detect();
    if caps.portals.global_shortcuts {
        let shortcut_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let shortcut_status = gtk::Label::new(Some(&tr("Shortcut not bound yet.")));
        shortcut_status.add_css_class("ittai-setting-description");
        shortcut_status.set_hexpand(true);
        shortcut_status.set_xalign(0.0);
        shortcut_status.set_wrap(true);
        let refresh_label = shortcut_status.clone();
        let refresh = Rc::new(move || {
            if !ittai_ipc::name_has_owner(ittai_ipc::APP_ID_HOST).unwrap_or(false) {
                refresh_label.set_text(&tr("Host is not running; shortcut is not bound."));
                return;
            }
            let text = match ittai_ipc::shortcut_status(ittai_ipc::APP_ID_HOST) {
                Ok(status) => format!(
                    "{}: {} ({}) {}",
                    tr("Shortcut"),
                    status.state,
                    status.trigger,
                    status.message
                ),
                Err(error) => format!("{}: {error}", tr("Shortcut status unavailable")),
            };
            refresh_label.set_text(&text);
        });
        refresh();
        let bind_button = button(&tr("Bind shortcut"), {
            let label = shortcut_status.clone();
            move || match ittai_ipc::send_action(
                ittai_ipc::APP_ID_HOST,
                ittai_ipc::ACTION_BIND_SHORTCUT,
                None,
                5_000,
            ) {
                Ok(()) => {
                    label.set_text(&tr("Waiting for the portal confirmation..."));
                    let label = label.clone();
                    let attempts = Rc::new(std::cell::Cell::new(0_u32));
                    gtk::glib::timeout_add_local(
                        std::time::Duration::from_millis(500),
                        move || {
                            attempts.set(attempts.get() + 1);
                            if ittai_ipc::name_has_owner(ittai_ipc::APP_ID_HOST).unwrap_or(false)
                                && let Ok(status) =
                                    ittai_ipc::shortcut_status(ittai_ipc::APP_ID_HOST)
                            {
                                label.set_text(&format!(
                                    "{}: {} ({}) {}",
                                    tr("Shortcut"),
                                    status.state,
                                    status.trigger,
                                    status.message
                                ));
                                if matches!(
                                    status.state.as_str(),
                                    "bound" | "refused" | "error" | "unavailable"
                                ) {
                                    return gtk::glib::ControlFlow::Break;
                                }
                            }
                            if attempts.get() >= 120 {
                                gtk::glib::ControlFlow::Break
                            } else {
                                gtk::glib::ControlFlow::Continue
                            }
                        },
                    );
                }
                Err(error) => label.set_text(&format!("{}: {error}", tr("Cannot reach host"))),
            }
        });
        let rebind_button = button(&tr("Change binding"), {
            let label = shortcut_status.clone();
            move || {
                match ittai_ipc::send_action(
                    ittai_ipc::APP_ID_HOST,
                    ittai_ipc::ACTION_REBIND_SHORTCUT,
                    None,
                    5_000,
                ) {
                    Ok(()) => label.set_text(&tr(
                        "Portal shortcut settings opened. Use Refresh status after changing the binding.",
                    )),
                    Err(error) => label.set_text(&format!(
                        "{}: {error}",
                        tr("Cannot reach host")
                    )),
                }
            }
        });
        let refresh_button = button(&tr("Refresh status"), {
            let refresh = refresh.clone();
            move || refresh()
        });
        shortcut_controls.append(&bind_button);
        shortcut_controls.append(&rebind_button);
        shortcut_controls.append(&refresh_button);
        shortcut_controls.append(&shortcut_status);
        background.append(&setting_row_control(
            &tr("Global shortcut"),
            &tr("The GlobalShortcuts portal proposes Ctrl+Alt+Space and confirms the binding."),
            shortcut_controls.upcast_ref(),
        ));
    } else {
        let help = ittai_portals::shortcut_help(&caps);
        background.append(&capability_notice::<fn()>(&help.title, &help.detail, None));
    }
    content.append(&background);

    content.append(&section_header(&tr("About this window"), None, None));
    let about = card();
    let app_row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    app_row.append(&icon_tile("star", ToolCategory::System, true));
    let app_text = gtk::Box::new(gtk::Orientation::Vertical, 4);
    app_text.set_hexpand(true);
    let app_name = gtk::Label::new(Some(&format!("ittai {}", env!("CARGO_PKG_VERSION"))));
    app_name.add_css_class("ittai-toggle-title");
    app_name.set_xalign(0.0);
    app_text.append(&app_name);
    let app_description = gtk::Label::new(Some(&tr(
        "Offline first, private by default. Run `ittai doctor` in a terminal to inspect desktop capabilities and missing dependencies.",
    )));
    app_description.add_css_class("ittai-setting-description");
    app_description.set_xalign(0.0);
    app_description.set_wrap(true);
    app_text.append(&app_description);
    app_row.append(&app_text);
    about.append(&app_row);
    content.append(&about);

    scroll_page(&content)
}

fn build_sidebar() -> (
    gtk::Box,
    gtk::ListBox,
    Rc<Vec<gtk::ListBoxRow>>,
    Rc<Vec<Page>>,
) {
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 12);
    sidebar.add_css_class("ittai-sidebar");
    sidebar.set_size_request(248, -1);
    sidebar.set_valign(gtk::Align::Fill);

    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    brand.set_margin_top(8);
    brand.set_margin_start(8);
    brand.set_margin_end(8);
    let app_icon = gtk::Image::from_icon_name(APP_ID);
    app_icon.set_pixel_size(36);
    app_icon.update_property(&[gtk::accessible::Property::Label(&tr("ittai app icon"))]);
    brand.append(&app_icon);
    brand.append(&brand_mark());
    sidebar.append(&brand);

    let caption = gtk::Label::new(Some(&tr("Workspace")));
    caption.add_css_class("ittai-sidebar-caption");
    caption.set_xalign(0.0);
    sidebar.append(&caption);

    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.set_activate_on_single_click(true);
    list.add_css_class("ittai-sidebar-list");
    list.set_vexpand(true);
    list.update_property(&[gtk::accessible::Property::Label(&tr("Main navigation"))]);

    let mut rows = Vec::new();
    let mut pages = Vec::new();
    for (page, icon, title, _) in Page::all() {
        let row = gtk::ListBoxRow::new();
        row.add_css_class("ittai-sidebar-row");
        row.set_activatable(true);
        let title = tr(title);
        row.update_property(&[gtk::accessible::Property::Label(&title)]);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        content.set_margin_top(8);
        content.set_margin_bottom(8);
        content.set_margin_start(12);
        content.set_margin_end(12);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(18);
        content.append(&image);
        let label = gtk::Label::new(Some(&title));
        label.set_xalign(0.0);
        content.append(&label);
        row.set_child(Some(&content));
        list.append(&row);
        rows.push(row);
        pages.push(page);
    }
    sidebar.append(&list);

    let footer = gtk::Label::new(Some(&format!("ittai {}", env!("CARGO_PKG_VERSION"))));
    footer.add_css_class("ittai-section-subtitle");
    footer.set_margin_bottom(8);
    footer.set_margin_start(8);
    footer.set_xalign(0.0);
    sidebar.append(&footer);

    (sidebar, list, Rc::new(rows), Rc::new(pages))
}

/// Build one page on demand. Only the selected page is ever constructed.
fn build_page(
    page: Page,
    state: &Rc<RefCell<AppState>>,
    overlay: &gtk::Overlay,
    go_to: &PageHook,
) -> (gtk::ScrolledWindow, Option<ShowHook>) {
    match page {
        Page::Home => (build_home_page(state, go_to), None),
        Page::AllTools => {
            let (widget, show) = build_all_tools_page(state, overlay);
            (widget, Some(show))
        }
        Page::Recent => {
            let (widget, show) = build_recent_page(state);
            (widget, Some(show))
        }
        Page::Settings => (build_settings_page(state), None),
        Page::PluginStore => (
            placeholder_page(
                &tr("Plugin Store"),
                &tr("Install plugins that extend ittai with the same tool schema."),
                "system-software-install-symbolic",
                &tr("Plugin packages are not supported yet"),
                &tr(
                    "Plugin Store depends on the plugin manifest and plugin loader from a later prompt. No plugin catalog or network source is configured in this build.",
                ),
                &tr("No plugin catalog yet"),
                &tr(
                    "Built-in tools are already in the index. Plugin installation will appear here when plugin loading exists.",
                ),
            ),
            None,
        ),
        Page::InstalledPlugins => (
            placeholder_page(
                &tr("Installed Plugins"),
                &tr("External plugin executables appear here after installation."),
                "folder-download-symbolic",
                &tr("External plugins cannot load yet"),
                &tr(
                    "Loading external executables depends on the plugin manifest and plugin loader, which are not implemented. The ittai-plugin-sdk crate shares ToolSpec, theme and launch helpers with tool packs for that step.",
                ),
                &tr("No plugins installed"),
                &tr(
                    "Only built-in packs such as ittai-tools-core are available. Installed plugins will be listed here once the loader exists.",
                ),
            ),
            None,
        ),
        Page::Favorites => (
            placeholder_page(
                &tr("Favorites"),
                &tr("Tools you mark as favorites will stay within easy reach."),
                "starred-symbolic",
                &tr("Favorites need the tool detail page"),
                &tr(
                    "The favorites table exists in SQLite, but no action writes to it yet. Marking tools depends on the tool detail page and quick actions from a later prompt.",
                ),
                &tr("No favorites yet"),
                &tr(
                    "Open All Tools to launch a tool. A star action on each tool will add favorites here when it is available.",
                ),
            ),
            None,
        ),
    }
}

fn build_ui(window: &adw::ApplicationWindow, state: &Rc<RefCell<AppState>>) -> Rc<dyn Fn(Page)> {
    let overlay = gtk::Overlay::new();

    let layout = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    layout.set_margin_top(16);
    layout.set_margin_bottom(16);
    layout.set_margin_start(16);
    layout.set_margin_end(16);

    let (sidebar, list, rows, pages) = build_sidebar();
    layout.append(&sidebar);

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(200);

    let go_to: PageHook = Rc::new(RefCell::new(None));
    let hooks: Rc<RefCell<HashMap<Page, ShowHook>>> = Rc::new(RefCell::new(HashMap::new()));

    layout.append(&stack);
    overlay.set_child(Some(&layout));
    window.set_content(Some(&overlay));

    // Rows change the page. A page is built the first time it is selected and
    // reused after that. Only pages with live data get a shown hook.
    {
        let stack = stack.clone();
        let rows = rows.clone();
        let pages = pages.clone();
        let hooks = hooks.clone();
        let state = state.clone();
        let overlay = overlay.clone();
        let go_to = go_to.clone();
        list.connect_row_selected(move |_, selected| {
            let Some(selected_row) = selected else {
                return;
            };
            let mut page = None;
            for (index, row) in rows.iter().enumerate() {
                let active = row == selected_row;
                if active {
                    row.add_css_class("is-active");
                    page = pages.get(index).copied();
                } else {
                    row.remove_css_class("is-active");
                }
            }
            let Some(page) = page else {
                return;
            };
            let name = page.stack_name();
            if stack.child_by_name(name).is_none() {
                let (widget, show) = build_page(page, &state, &overlay, &go_to);
                stack.add_named(&widget, Some(name));
                if let Some(show) = show {
                    hooks.borrow_mut().insert(page, show);
                }
            }
            stack.set_visible_child_name(name);
            let hook = hooks.borrow().get(&page).cloned();
            if let Some(hook) = hook {
                hook();
            }
        });
    }
    let go_to_fn: Rc<dyn Fn(Page)> = {
        let list = list.clone();
        let rows = rows.clone();
        Rc::new(move |page: Page| {
            if let Some(row) = rows.get(page.index()) {
                list.select_row(Some(row));
            }
        })
    };
    *go_to.borrow_mut() = Some(go_to_fn.clone());

    // Keyboard shortcuts: Ctrl+1..7 jump directly to a page.
    {
        let controller = gtk::EventControllerKey::new();
        let rows = rows.clone();
        let list = list.clone();
        controller.connect_key_pressed(move |_, key, _, modifiers| {
            if modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK)
                && !modifiers.contains(gtk::gdk::ModifierType::ALT_MASK)
            {
                let name = key.name();
                if let Some(name) = name
                    && let Ok(number) = name.parse::<usize>()
                    && (1..=rows.len()).contains(&number)
                {
                    if let Some(row) = rows.get(number - 1) {
                        list.select_row(Some(row));
                        row.grab_focus();
                    }
                    return gtk::glib::Propagation::Stop;
                }
            }
            gtk::glib::Propagation::Proceed
        });
        window.add_controller(controller);
    }

    // Arrow keys and Home/End move between sidebar pages when a sidebar row
    // has keyboard focus.
    {
        let controller = gtk::EventControllerKey::new();
        let rows = rows.clone();
        let list_keys = list.clone();
        controller.connect_key_pressed(move |_, key, _, modifiers| {
            if modifiers
                .intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK)
            {
                return gtk::glib::Propagation::Proceed;
            }
            let current = list_keys
                .selected_row()
                .and_then(|selected| rows.iter().position(|row| row == &selected))
                .unwrap_or(0);
            let next = match key {
                gtk::gdk::Key::Up => current.checked_sub(1),
                gtk::gdk::Key::Down => Some((current + 1).min(rows.len().saturating_sub(1))),
                gtk::gdk::Key::Home => Some(0),
                gtk::gdk::Key::End => Some(rows.len().saturating_sub(1)),
                _ => return gtk::glib::Propagation::Proceed,
            };
            if let Some(index) = next
                && let Some(row) = rows.get(index)
            {
                list_keys.select_row(Some(row));
                row.grab_focus();
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        list.add_controller(controller);
    }

    if let Some(first) = rows.first() {
        list.select_row(Some(first));
        gtk::prelude::GtkWindowExt::set_focus(window, Some(first));
    }
    go_to_fn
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

/// Build and present a dashboard window with no persistence. Used by the
/// screenshot preview example.
#[doc(hidden)]
pub fn present_preview(
    app: &adw::Application,
    theme_state: ThemeState,
) -> (adw::ApplicationWindow, Rc<dyn Fn(Page)>) {
    let theme = ThemeManager::new();
    theme.apply(theme_state);
    let state = Rc::new(RefCell::new(AppState {
        index: embedded_index(),
        theme,
        db_path: None,
        db: None,
        usage: HashMap::new(),
        usage_loaded: false,
        settings: Rc::new(RefCell::new(Settings::default())),
        settings_store: None,
    }));
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("ittai")
        .default_width(1160)
        .default_height(760)
        .build();
    window.add_css_class("ittai-window");
    state
        .borrow()
        .theme
        .attach_window(window.upcast_ref::<gtk::Window>());
    let show_page = build_ui(&window, &state);
    window.present();
    (window, show_page)
}

/// Run the dashboard application.
pub fn run() -> ExitCode {
    let _ = ittai_core::i18n::init(None);
    let app = adw::Application::builder().application_id(APP_ID).build();
    type PageHook = Rc<dyn Fn(Page)>;
    let page_hook: Rc<RefCell<Option<PageHook>>> = Rc::new(RefCell::new(None));
    let pending_page: Rc<RefCell<Option<Page>>> = Rc::new(RefCell::new(None));
    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));

    app.connect_startup({
        let page_hook = page_hook.clone();
        let pending_page = pending_page.clone();
        let window_slot = window_slot.clone();
        move |app| {
            gtk::Window::set_default_icon_name(APP_ID);
            let open_page = gtk::gio::SimpleAction::new(
                ittai_ipc::ACTION_OPEN_PAGE,
                Some(gtk::glib::VariantTy::new("s").expect("valid page signature")),
            );
            let hook = page_hook.clone();
            let pending = pending_page.clone();
            let slot = window_slot.clone();
            open_page.connect_activate(move |_, parameter| {
                let name = parameter.and_then(|value| value.str()).unwrap_or("home");
                let page = Page::from_name(name).unwrap_or(Page::Home);
                if let Some(window) = slot.borrow().as_ref().cloned() {
                    window.present();
                }
                let hook = hook.borrow().clone();
                if let Some(hook) = hook {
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
            if let Some(window) = window_slot.borrow().as_ref().cloned() {
                window.present();
                let page = pending_page.borrow_mut().take();
                let hook = page_hook.borrow().clone();
                if let (Some(page), Some(hook)) = (page, hook) {
                    hook(page);
                }
                return;
            }
            let paths = Paths::from_env().ok();
            let store = paths
                .as_ref()
                .map(|paths| SettingsStore::new(paths.settings_file()));
            let settings = store
                .as_ref()
                .and_then(|store| store.load().ok())
                .unwrap_or_default();
            let initial = ThemeState {
                theme: settings.theme,
                accent: settings.accent,
                glass: settings.glass,
                reduce_motion: settings.reduce_motion,
            };
            let settings_shared = Rc::new(RefCell::new(settings));
            let persist_store = store.clone();
            let persist_settings = settings_shared.clone();
            let theme = ThemeManager::with_persist(move |state| {
                if let Some(store) = &persist_store {
                    let settings = {
                        let mut shared = persist_settings.borrow_mut();
                        shared.theme = state.theme;
                        shared.accent = state.accent;
                        shared.glass = state.glass;
                        shared.reduce_motion = state.reduce_motion;
                        shared.clone()
                    };
                    if let Err(error) = store.save(&settings) {
                        eprintln!("ittai: cannot save settings: {error}");
                    }
                }
            });
            theme.apply(initial);

            let state = Rc::new(RefCell::new(AppState {
                index: embedded_index(),
                theme,
                db_path: paths.as_ref().map(Paths::database_file),
                db: None,
                usage: HashMap::new(),
                usage_loaded: false,
                settings: settings_shared,
                settings_store: store,
            }));

            let window = adw::ApplicationWindow::builder()
                .application(app)
                .title("ittai")
                .default_width(1160)
                .default_height(760)
                .build();
            window.add_css_class("ittai-window");
            state
                .borrow()
                .theme
                .attach_window(window.upcast_ref::<gtk::Window>());
            {
                let state_close = state.clone();
                window.connect_close_request(move |window| {
                    let behavior = state_close
                        .borrow()
                        .settings
                        .borrow()
                        .dashboard
                        .close_behavior;
                    if behavior == DashboardCloseBehavior::Hide {
                        window.set_visible(false);
                        gtk::glib::Propagation::Stop
                    } else {
                        gtk::glib::Propagation::Proceed
                    }
                });
            }
            let show_page = build_ui(&window, &state);
            *page_hook.borrow_mut() = Some(show_page.clone());
            let initial_page = pending_page.borrow_mut().take().or_else(|| {
                std::env::var(ittai_ipc::OPEN_PAGE_ENV)
                    .ok()
                    .and_then(|name| Page::from_name(&name))
            });
            if let Some(page) = initial_page {
                show_page(page);
            }
            *window_slot.borrow_mut() = Some(window.clone());
            window.present();
        }
    });
    ExitCode::from(app.run().get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_unix_timestamps() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13 UTC");
        assert_eq!(format_timestamp(951_782_400), "2000-02-29 00:00 UTC");
    }

    #[test]
    fn page_indices_are_stable() {
        for (index, (page, _, _, _)) in Page::all().into_iter().enumerate() {
            assert_eq!(page.index(), index);
            assert!(!page.stack_name().is_empty());
        }
    }
}
