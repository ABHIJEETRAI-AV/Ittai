//! World Clock window: saved clocks with live local time, DST flags,
//! working-hour highlight, lazy IANA zone search and a meeting planner.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use ittai_essentials_logic::world_clock::{self as logic, MeetingSlot, Timestamp, ZoneTime};
use ittai_plugin_sdk::{
    RunRequest, Toast, ToolSettings, ToolWindow, accept_text_drop, copy_to_clipboard,
    install_standard_shortcuts, open_preferences_window, remember_window_size, tr,
};
use libadwaita as adw;

use libadwaita::prelude::*;

const TOOL_ID: &str = "world-clock";

const HELP_TITLE: &str = "World Clock help";
const HELP_BODY: &str = "Saved clocks show local time, date, UTC offset and a DST flag when daylight saving time is active. Rows inside working hours are highlighted.\n\nSearch for a city or IANA zone to add a clock. The bundled city list works offline. The full IANA zone list loads lazily from the system zone database the first time you search.\n\nThe meeting planner lists the next 24 hours with the local time in each saved clock and highlights slots where all clocks are inside working hours.\n\nPreferences: switch between 24-hour and 12-hour time, and set the working-hour range.\n\nShortcuts: Ctrl+W close, F1 help, Ctrl+, preferences.";

struct ClockRow {
    row: gtk::Box,
    time: gtk::Label,
    date: gtk::Label,
    detail: gtk::Label,
    dst: gtk::Label,
}

struct Ui {
    window: adw::ApplicationWindow,
    overlay: gtk::Overlay,
    settings: RefCell<ToolSettings>,
    clocks: RefCell<Vec<(String, String)>>,
    rows: RefCell<Vec<ClockRow>>,
    clocks_box: gtk::Box,
    meeting_box: gtk::Box,
    meeting_summary: gtk::Label,
    meeting_reference: gtk::Label,
    search_entry: gtk::SearchEntry,
    results_box: gtk::Box,
    zones_all: RefCell<Option<Vec<String>>>,
    zones_loading: Cell<bool>,
    use_24h: Cell<bool>,
    work_start: Cell<u8>,
    work_end: Cell<u8>,
    tick_count: Cell<u32>,
}

impl Ui {
    fn work(&self) -> (u8, u8) {
        (self.work_start.get(), self.work_end.get())
    }

    fn save_clocks(&self) {
        let encoded: Vec<String> = self
            .clocks
            .borrow()
            .iter()
            .map(|(label, zone)| logic::encode_clock(label, zone))
            .collect();
        let mut settings = self.settings.borrow_mut();
        settings.set("clocks", encoded);
        let _ = settings.save();
    }

    fn add_clock(&self, label: &str, zone: &str) {
        if self.clocks.borrow().iter().any(|(_, saved)| saved == zone) {
            Toast::show(&self.overlay, &tr("That zone is already saved"));
            return;
        }
        self.clocks
            .borrow_mut()
            .push((label.to_string(), zone.to_string()));
        self.save_clocks();
        self.rebuild_rows();
        self.rebuild_meeting();
        Toast::show(&self.overlay, &tr("Clock added"));
    }

    fn remove_clock(&self, zone: &str) {
        self.clocks.borrow_mut().retain(|(_, saved)| saved != zone);
        self.save_clocks();
        self.rebuild_rows();
        self.rebuild_meeting();
    }

    fn rebuild_rows(&self) {
        while let Some(child) = self.clocks_box.first_child() {
            self.clocks_box.remove(&child);
        }
        let mut rows = Vec::new();
        for (index, (label, zone)) in self.clocks.borrow().iter().cloned().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.add_css_class("ittai-note-row");
            row.set_margin_top(4);
            row.set_margin_bottom(4);

            let names = gtk::Box::new(gtk::Orientation::Vertical, 0);
            names.set_hexpand(true);
            let name_label = gtk::Label::new(Some(label.as_str()));
            name_label.add_css_class("ittai-row-title");
            name_label.set_xalign(0.0);
            names.append(&name_label);
            let zone_label = gtk::Label::new(Some(zone.as_str()));
            zone_label.add_css_class("ittai-status");
            zone_label.set_xalign(0.0);
            names.append(&zone_label);
            row.append(&names);

            let time_label = gtk::Label::new(Some(""));
            time_label.add_css_class("ittai-clock-time");
            time_label.set_width_chars(11);
            row.append(&time_label);

            let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
            right.set_size_request(190, -1);
            let date_label = gtk::Label::new(Some(""));
            date_label.set_xalign(0.0);
            right.append(&date_label);
            let detail_label = gtk::Label::new(Some(""));
            detail_label.add_css_class("ittai-status");
            detail_label.set_xalign(0.0);
            right.append(&detail_label);
            row.append(&right);

            let dst = gtk::Label::new(Some(&tr("DST")));
            dst.add_css_class("ittai-badge");
            dst.set_tooltip_text(Some(&tr("Daylight saving time is active")));
            dst.set_visible(false);
            row.append(&dst);

            let remove = gtk::Button::from_icon_name("user-trash-symbolic");
            remove.add_css_class("ittai-button");
            remove.set_tooltip_text(Some(&tr("Remove clock")));
            remove.update_property(&[gtk::accessible::Property::Label(&tr("Remove clock"))]);
            let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
            let zone_owned = zone.clone();
            if let Some(ui) = ui {
                remove.connect_clicked(move |_| ui.remove_clock(&zone_owned));
            }
            row.append(&remove);

            self.clocks_box.append(&row);
            rows.push(ClockRow {
                row,
                time: time_label,
                date: date_label,
                detail: detail_label,
                dst,
            });
            let _ = index;
        }
        *self.rows.borrow_mut() = rows;
        self.update_rows();
    }

    fn update_rows(&self) {
        let now = Timestamp::now();
        let (start, end) = self.work();
        for ((_, zone), row) in self.clocks.borrow().iter().zip(self.rows.borrow().iter()) {
            match logic::zone_time(zone, now, self.use_24h.get(), start, end) {
                Ok(snapshot) => apply_snapshot(row, &snapshot),
                Err(error) => {
                    row.time.set_text(&tr("-"));
                    row.date.set_text(&error);
                    row.detail.set_text("");
                    row.dst.set_visible(false);
                    row.row.remove_css_class("ittai-meeting-highlight");
                }
            }
        }
    }

    fn rebuild_meeting(&self) {
        while let Some(child) = self.meeting_box.first_child() {
            self.meeting_box.remove(&child);
        }
        let zones: Vec<String> = self
            .clocks
            .borrow()
            .iter()
            .map(|(_, zone)| zone.clone())
            .collect();
        if zones.is_empty() {
            self.meeting_summary
                .set_text(&tr("Add a clock to plan a meeting."));
            self.meeting_reference.set_text("");
            return;
        }
        let (start, end) = self.work();
        let now = Timestamp::now();
        let slots = match logic::meeting_slots(&zones, now, 24, self.use_24h.get(), start, end) {
            Ok(slots) => slots,
            Err(error) => {
                self.meeting_summary.set_text(&error);
                self.meeting_reference.set_text("");
                return;
            }
        };
        let overlap = slots.iter().filter(|slot| slot.all_working).count();
        if overlap > 0 {
            self.meeting_summary.set_text(&format!(
                "{} {overlap} {}",
                tr("Overlapping working hours in the next 24 hours:"),
                tr("hours")
            ));
        } else {
            self.meeting_summary.set_text(&tr(
                "No hour in the next 24 hours has all clocks inside working hours.",
            ));
        }
        let first_label = self
            .clocks
            .borrow()
            .first()
            .map(|(label, _)| label.clone())
            .unwrap_or_default();
        self.meeting_reference
            .set_text(&format!("{} {first_label}", tr("Times shown in")));
        for slot in &slots {
            self.meeting_box.append(&meeting_row(slot));
        }
    }

    fn tick(&self) {
        self.update_rows();
        let count = self.tick_count.get().wrapping_add(1);
        self.tick_count.set(count);
        if count.is_multiple_of(15) {
            self.rebuild_meeting();
        }
    }

    fn refresh_all(&self) {
        self.update_rows();
        self.rebuild_meeting();
    }

    fn show_results(&self) {
        while let Some(child) = self.results_box.first_child() {
            self.results_box.remove(&child);
        }
        let query = self.search_entry.text().to_string();
        let needle = query.trim().to_lowercase();
        let mut shown = 0usize;
        let mut listed_zones: Vec<String> = Vec::new();
        for city in logic::search_cities(&query) {
            if shown >= 40 {
                break;
            }
            let label = format!("{}, {}", city.city, city.country);
            self.results_box
                .append(&result_row(&label, city.zone, &self.overlay));
            listed_zones.push(city.zone.to_string());
            shown += 1;
        }
        if let Some(zones) = self.zones_all.borrow().as_ref() {
            for zone in zones {
                if shown >= 80 {
                    break;
                }
                if !needle.is_empty() && !zone.to_lowercase().contains(&needle) {
                    continue;
                }
                if needle.is_empty() || listed_zones.iter().any(|listed| listed == zone) {
                    continue;
                }
                self.results_box
                    .append(&result_row(zone, zone, &self.overlay));
                shown += 1;
            }
        }
        if shown == 0 {
            let empty = gtk::Label::new(Some(&tr("No matching city or zone")));
            empty.add_css_class("ittai-status");
            empty.set_xalign(0.0);
            self.results_box.append(&empty);
        }
        if self.zones_loading.get() && self.zones_all.borrow().is_none() {
            let loading = gtk::Label::new(Some(&tr("Loading all IANA zones...")));
            loading.add_css_class("ittai-status");
            loading.set_xalign(0.0);
            self.results_box.append(&loading);
        }
    }

    fn ensure_zones_loaded(&self) {
        if self.zones_all.borrow().is_some() || self.zones_loading.get() {
            return;
        }
        self.zones_loading.set(true);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(logic::load_iana_zones());
        });
        let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
        if let Some(ui) = ui {
            gtk::glib::timeout_add_local_once(Duration::from_millis(80), move || {
                match receiver.try_recv() {
                    Ok(result) => {
                        ui.zones_loading.set(false);
                        match result {
                            Ok(zones) => {
                                *ui.zones_all.borrow_mut() = Some(zones);
                                ui.show_results();
                            }
                            Err(error) => Toast::show(&ui.overlay, &error),
                        }
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ui.ensure_zones_loaded_poll(receiver)
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        ui.zones_loading.set(false);
                        Toast::show(&ui.overlay, &tr("Cannot load zone names"));
                    }
                }
            });
        }
    }

    fn ensure_zones_loaded_poll(
        self: &Rc<Self>,
        receiver: std::sync::mpsc::Receiver<Result<Vec<String>, String>>,
    ) {
        let ui = self.clone();
        gtk::glib::timeout_add_local_once(Duration::from_millis(80), move || {
            match receiver.try_recv() {
                Ok(result) => {
                    ui.zones_loading.set(false);
                    match result {
                        Ok(zones) => {
                            *ui.zones_all.borrow_mut() = Some(zones);
                            ui.show_results();
                        }
                        Err(error) => Toast::show(&ui.overlay, &error),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ensure_zones_loaded_poll(receiver),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    ui.zones_loading.set(false);
                    Toast::show(&ui.overlay, &tr("Cannot load zone names"));
                }
            }
        });
    }

    fn open_preferences(&self, parent: &gtk::Window) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(16);
        content.set_margin_end(16);

        let settings = self.settings.clone();
        let use24 = self.use_24h.clone();
        let ui_pref = UI_HANDLE.with(|handle| handle.borrow().clone());
        let row = ittai_plugin_sdk::ToggleRow::new(
            &tr("24-hour time"),
            &tr("Show clocks in 24-hour time. Turn off for 12-hour time with AM and PM."),
            self.use_24h.get(),
            move |active| {
                use24.set(active);
                settings.borrow_mut().set("use_24h", active);
                let _ = settings.borrow().save();
                if let Some(ui) = UI_HANDLE.with(|handle| handle.borrow().clone()) {
                    ui.refresh_all();
                }
                let _ = &ui_pref;
            },
        );
        content.append(row.widget());

        let hours_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let start_label = gtk::Label::new(Some(&tr("Work starts")));
        hours_row.append(&start_label);
        let start_spin = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
        start_spin.set_value(f64::from(self.work_start.get()));
        start_spin.update_property(&[gtk::accessible::Property::Label(&tr("Work starts"))]);
        hours_row.append(&start_spin);
        let end_label = gtk::Label::new(Some(&tr("Work ends")));
        hours_row.append(&end_label);
        let end_spin = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
        end_spin.set_value(f64::from(self.work_end.get()));
        end_spin.update_property(&[gtk::accessible::Property::Label(&tr("Work ends"))]);
        hours_row.append(&end_spin);
        content.append(&hours_row);

        let ui_start = UI_HANDLE.with(|handle| handle.borrow().clone());
        let settings_start = self.settings.clone();
        let start_cell = self.work_start.clone();
        start_spin.connect_value_changed(move |spin| {
            let value = spin.value().round().clamp(0.0, 23.0) as u8;
            if value == start_cell.get() {
                return;
            }
            start_cell.set(value);
            settings_start
                .borrow_mut()
                .set("work_start", i64::from(value));
            let _ = settings_start.borrow().save();
            if let Some(ui) = UI_HANDLE.with(|handle| handle.borrow().clone()) {
                ui.refresh_all();
            }
            let _ = &ui_start;
        });
        let ui_end = UI_HANDLE.with(|handle| handle.borrow().clone());
        let settings_end = self.settings.clone();
        let end_cell = self.work_end.clone();
        end_spin.connect_value_changed(move |spin| {
            let value = spin.value().round().clamp(0.0, 23.0) as u8;
            if value == end_cell.get() {
                return;
            }
            end_cell.set(value);
            settings_end.borrow_mut().set("work_end", i64::from(value));
            let _ = settings_end.borrow().save();
            if let Some(ui) = UI_HANDLE.with(|handle| handle.borrow().clone()) {
                ui.refresh_all();
            }
            let _ = &ui_end;
        });

        let info = gtk::Label::new(Some(&tr(
            "Working-hour ranges can wrap past midnight, for example 22 to 6. Zone data comes from the system time zone database.",
        )));
        info.set_wrap(true);
        info.set_xalign(0.0);
        info.add_css_class("ittai-setting-description");
        content.append(&info);

        open_preferences_window(parent, &tr("World Clock preferences"), &content);
    }
}

fn apply_snapshot(row: &ClockRow, snapshot: &ZoneTime) {
    row.time.set_text(&snapshot.time);
    row.date
        .set_text(&format!("{}, {}", snapshot.weekday, snapshot.date));
    row.detail
        .set_text(&format!("UTC{} {}", snapshot.offset, snapshot.abbreviation));
    row.dst.set_visible(snapshot.is_dst);
    if snapshot.working {
        row.row.add_css_class("ittai-meeting-highlight");
    } else {
        row.row.remove_css_class("ittai-meeting-highlight");
    }
}

fn meeting_row(slot: &MeetingSlot) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    row.set_margin_top(2);
    row.set_margin_bottom(2);
    row.add_css_class("ittai-note-row");
    let reference = gtk::Label::new(Some(slot.reference_time.as_str()));
    reference.set_width_chars(10);
    reference.set_xalign(0.0);
    row.append(&reference);
    let times = gtk::Label::new(Some(&slot.times.join("  ")));
    times.set_hexpand(true);
    times.set_xalign(0.0);
    times.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.append(&times);
    if !slot.dst_zones.is_empty() {
        let dst = gtk::Label::new(Some(&tr("DST")));
        dst.add_css_class("ittai-badge");
        dst.set_tooltip_text(Some(&slot.dst_zones.join(", ")));
        row.append(&dst);
    }
    if slot.all_working {
        row.add_css_class("ittai-meeting-highlight");
    }
    row
}

fn result_row(label: &str, zone: &str, _overlay: &gtk::Overlay) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let button = gtk::Button::with_label(label);
    button.add_css_class("flat");
    button.set_halign(gtk::Align::Start);
    let zone_text = zone.to_string();
    let label_text = label.to_string();
    let zone_for_click = zone_text.clone();
    button.connect_clicked(move |_| {
        if let Some(ui) = UI_HANDLE.with(|handle| handle.borrow().clone()) {
            ui.add_clock(&label_text, &zone_for_click);
        }
    });
    row.append(&button);
    if label != zone {
        let zone_label = gtk::Label::new(Some(zone));
        zone_label.add_css_class("ittai-status");
        zone_label.set_xalign(0.15);
        row.append(&zone_label);
    }
    row
}

thread_local! {
    static UI_HANDLE: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_window = ToolWindow::new(app, &tr("World Clock"), &placeholder);
    let window = tool_window.window().clone();
    remember_window_size(window.upcast_ref::<gtk::Window>(), TOOL_ID, 1000, 660);

    let settings = ToolSettings::load(TOOL_ID);
    let use_24h = settings.get_bool("use_24h", true);
    let work_start = settings.get_i64("work_start", 9).clamp(0, 23) as u8;
    let work_end = settings.get_i64("work_end", 17).clamp(0, 23) as u8;
    let mut clocks: Vec<(String, String)> = settings
        .get_string_list("clocks")
        .iter()
        .map(|entry| logic::decode_clock(entry))
        .collect();
    if clocks.is_empty() {
        let zone = logic::system_zone();
        let label = logic::city_for_zone(&zone).unwrap_or(&zone).to_string();
        clocks.push((label, zone));
    }

    let overlay = gtk::Overlay::new();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_vexpand(true);
    paned.set_position(560);

    let left = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let clocks_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    left.append(&clocks_box);

    let add_title = gtk::Label::new(Some(&tr("Add a clock")));
    add_title.add_css_class("ittai-section-title");
    add_title.set_xalign(0.0);
    add_title.set_margin_top(10);
    left.append(&add_title);
    let search_entry = gtk::SearchEntry::new();
    search_entry.set_placeholder_text(Some(&tr("Search city or zone, e.g. Tokyo")));
    search_entry.update_property(&[gtk::accessible::Property::Label(&tr("Search city or zone"))]);
    left.append(&search_entry);
    let results_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let results_scroller = gtk::ScrolledWindow::new();
    results_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    results_scroller.set_vexpand(true);
    results_scroller.set_child(Some(&results_box));
    left.append(&results_scroller);
    paned.set_start_child(Some(&left));

    let right = gtk::Box::new(gtk::Orientation::Vertical, 6);
    right.set_size_request(360, -1);
    let planner_title = gtk::Label::new(Some(&tr("Meeting planner")));
    planner_title.add_css_class("ittai-section-title");
    planner_title.set_xalign(0.0);
    right.append(&planner_title);
    let meeting_summary = gtk::Label::new(Some(""));
    meeting_summary.set_wrap(true);
    meeting_summary.set_xalign(0.0);
    right.append(&meeting_summary);
    let meeting_reference = gtk::Label::new(Some(""));
    meeting_reference.add_css_class("ittai-status");
    meeting_reference.set_xalign(0.0);
    right.append(&meeting_reference);
    let meeting_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let meeting_scroller = gtk::ScrolledWindow::new();
    meeting_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    meeting_scroller.set_vexpand(true);
    meeting_scroller.set_child(Some(&meeting_box));
    right.append(&meeting_scroller);
    paned.set_end_child(Some(&right));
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
        settings: RefCell::new(settings),
        clocks: RefCell::new(clocks),
        rows: RefCell::new(Vec::new()),
        clocks_box: clocks_box.clone(),
        meeting_box: meeting_box.clone(),
        meeting_summary: meeting_summary.clone(),
        meeting_reference: meeting_reference.clone(),
        search_entry: search_entry.clone(),
        results_box: results_box.clone(),
        zones_all: RefCell::new(None),
        zones_loading: Cell::new(false),
        use_24h: Cell::new(use_24h),
        work_start: Cell::new(work_start),
        work_end: Cell::new(work_end),
        tick_count: Cell::new(0),
    });
    UI_HANDLE.with(|handle| *handle.borrow_mut() = Some(ui.clone()));

    search_entry.connect_search_changed({
        let ui = ui.clone();
        move |_| {
            ui.ensure_zones_loaded();
            ui.show_results();
        }
    });

    let copy_ui = ui.clone();
    tool_window.add_header_button("edit-copy-symbolic", &tr("Copy clocks"), move || {
        let now = Timestamp::now();
        let (start, end) = copy_ui.work();
        let mut lines = Vec::new();
        for (label, zone) in copy_ui.clocks.borrow().iter() {
            if let Ok(snapshot) = logic::zone_time(zone, now, copy_ui.use_24h.get(), start, end) {
                lines.push(format!(
                    "{label} ({zone}): {} {} {} UTC{}{}",
                    snapshot.time,
                    snapshot.date,
                    snapshot.weekday,
                    snapshot.offset,
                    if snapshot.is_dst { " DST" } else { "" }
                ));
            }
        }
        copy_to_clipboard(&copy_ui.overlay, &lines.join("\n"));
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
            let candidate = text.trim();
            if candidate.is_empty() {
                return;
            }
            let now = Timestamp::now();
            let (start, end) = ui.work();
            if logic::zone_time(candidate, now, true, start, end).is_err() {
                Toast::show(&ui.overlay, &tr("Dropped text is not a known time zone"));
                return;
            }
            let label = logic::city_for_zone(candidate).unwrap_or(candidate);
            ui.add_clock(label, candidate);
        }
    });

    ui.show_results();
    ui.rebuild_rows();
    ui.rebuild_meeting();
    let tick_ui = ui.clone();
    gtk::glib::timeout_add_seconds_local(1, move || {
        tick_ui.tick();
        gtk::glib::ControlFlow::Continue
    });
    search_entry.grab_focus();
    window
}

/// Handle `run world-clock` requests.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        let stdin = match crate::common::read_stdin_limited(64 * 1024) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("world-clock: {error}");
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
                    eprintln!("world-clock: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("world-clock: {error}");
                ExitCode::from(2)
            }
        };
    }
    crate::common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Essentials.WorldClock",
        build_window,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_text_covers_meeting_planner_and_dst() {
        assert!(HELP_BODY.contains("DST"));
        assert!(HELP_BODY.contains("meeting planner"));
        assert!(HELP_BODY.contains("lazily"));
    }
}
