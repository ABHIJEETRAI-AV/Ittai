//! Pomodoro window and headless timer process.
//!
//! The window starts a separate headless timer process that sleeps until the
//! phase ends, sends a desktop notification, records completed focus time and
//! moves to the break. Closing the window asks whether to keep the timer or
//! stop it. Reopening attaches to the state file.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use gtk4 as gtk;
use ittai_essentials_logic::pomodoro::{
    self as logic, DayTotal, Phase, PomodoroConfig, PomodoroStore, TimerState, date_string,
    format_remaining, local_date, now_unix_ms, progress, remaining_secs, start_phase,
};
use ittai_plugin_sdk::{
    RunRequest, Toast, ToolSettings, ToolWindow, install_standard_shortcuts,
    open_preferences_window, remember_window_size, tr,
};
use libadwaita as adw;

use libadwaita::prelude::*;

const TOOL_ID: &str = "pomodoro";
const TIMER_APP_ID: &str = "io.github.abhijeet-rai.Ittai.Tools.Essentials.PomodoroTimer";

const HELP_TITLE: &str = "Pomodoro help";
const HELP_BODY: &str = "Start a focus phase. When it ends, the timer process notifies you and starts the break. After the break the session ends and the focus time is saved to daily statistics.\n\nIf you close the window while the timer runs, you are asked whether to keep the timer running or stop it. If you keep it, the headless timer process keeps only a timeout and sends notifications. Open Pomodoro again to attach to the running timer.\n\nSet custom focus, short break and long break lengths and how many focus phases come before a long break in Preferences. Changes apply to the next session.\n\nThe chart shows focused minutes for the last 7 days.\n\nShortcuts: Ctrl+W close, F1 help, Ctrl+, preferences.";

struct Ui {
    window: adw::ApplicationWindow,
    overlay: gtk::Overlay,
    settings: RefCell<ToolSettings>,
    phase_label: gtk::Label,
    time_label: gtk::Label,
    progress_bar: gtk::ProgressBar,
    cycle_label: gtk::Label,
    status_label: gtk::Label,
    start_button: gtk::Button,
    stop_button: gtk::Button,
    total_label: gtk::Label,
    day_labels: RefCell<Vec<gtk::Label>>,
    chart: gtk::DrawingArea,
    totals: Arc<Mutex<Vec<DayTotal>>>,
    config: RefCell<PomodoroConfig>,
    completed_works: Cell<u32>,
    running: Cell<bool>,
    allow_close: Cell<bool>,
    tick_count: Cell<u32>,
    last_key: RefCell<String>,
}

impl Ui {
    fn work_dir() -> Result<PathBuf, String> {
        logic::state_dir()
    }

    fn save_settings(&self) {
        let config = *self.config.borrow();
        let mut settings = self.settings.borrow_mut();
        settings.set("work_minutes", i64::from(config.work_minutes));
        settings.set("short_break_minutes", i64::from(config.short_break_minutes));
        settings.set("long_break_minutes", i64::from(config.long_break_minutes));
        settings.set("long_break_every", i64::from(config.long_break_every));
        let _ = settings.save();
    }

    fn spawn_daemon(&self) {
        let Ok(dir) = Self::work_dir() else {
            Toast::show(&self.overlay, &tr("Cannot locate state directory"));
            return;
        };
        if logic::daemon_pid(&dir).is_some() {
            return;
        }
        let config = self.config.borrow().sanitized();
        let Ok(exe) = std::env::current_exe() else {
            Toast::show(&self.overlay, &tr("Cannot locate the tool binary"));
            return;
        };
        let spawned = Command::new(exe)
            .args(["run", "pomodoro", "--timer-daemon"])
            .arg(format!("--work={}", config.work_minutes))
            .arg(format!("--short={}", config.short_break_minutes))
            .arg(format!("--long={}", config.long_break_minutes))
            .arg(format!("--every={}", config.long_break_every))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(_) => {}
            Err(_) => Toast::show(&self.overlay, &tr("Cannot start the timer process")),
        }
    }

    fn start_session(&self) {
        let Ok(dir) = Self::work_dir() else {
            Toast::show(&self.overlay, &tr("Cannot locate state directory"));
            return;
        };
        let config = self.config.borrow().sanitized();
        let completed = self
            .completed_works
            .get()
            .min(config.long_break_every.saturating_sub(1));
        let state = start_phase(Phase::Work, completed, &config, now_unix_ms());
        if let Err(error) = logic::save_state(&dir, &state) {
            Toast::show(&self.overlay, &error);
            return;
        }
        self.completed_works.set(completed);
        self.spawn_daemon();
        self.running.set(true);
        self.update_display(Some(&state));
        Toast::show(&self.overlay, &tr("Focus timer started"));
    }

    fn stop_session(&self) {
        if let Ok(dir) = Self::work_dir() {
            logic::clear_state(&dir);
        }
        self.running.set(false);
        self.completed_works.set(0);
        self.last_key.borrow_mut().clear();
        self.update_display(None);
        self.refresh_stats();
    }

    fn update_display(&self, state: Option<&TimerState>) {
        let config = self.config.borrow().sanitized();
        match state {
            Some(state) if state.running => {
                let now = now_unix_ms();
                let remaining = remaining_secs(state, now);
                self.phase_label.set_text(&tr(state.phase.label()));
                self.time_label.set_text(&format_remaining(remaining));
                self.progress_bar
                    .set_fraction(f64::from(progress(state, now)));
                let cycle = state.completed_works.min(config.long_break_every);
                self.cycle_label.set_text(&format!(
                    "{} {} / {}",
                    tr("Focus session"),
                    cycle,
                    config.long_break_every
                ));
                self.start_button.set_sensitive(false);
                self.stop_button.set_sensitive(true);
                self.status_label
                    .set_text(&tr("Timer is running in the background process."));
                self.running.set(true);
            }
            other => {
                let completed = other.map(|state| state.completed_works).unwrap_or(0);
                self.completed_works.set(completed);
                self.phase_label.set_text(&tr(Phase::Work.label()));
                self.time_label
                    .set_text(&format_remaining(config.work_minutes * 60));
                self.progress_bar.set_fraction(0.0);
                self.cycle_label.set_text(&format!(
                    "{} {} / {}",
                    tr("Focus session"),
                    completed.min(config.long_break_every.saturating_sub(1)) + 1,
                    config.long_break_every
                ));
                self.start_button.set_sensitive(true);
                self.stop_button.set_sensitive(false);
                self.status_label.set_text(&tr("Ready to focus."));
                self.running.set(false);
            }
        }
    }

    fn refresh_stats(&self) {
        let Ok(path) = logic::stats_db_path() else {
            return;
        };
        let today = match local_date(now_unix_ms()) {
            Ok(date) => date,
            Err(_) => return,
        };
        let store = match PomodoroStore::open(&path) {
            Ok(store) => store,
            Err(error) => {
                self.total_label.set_text(&error);
                return;
            }
        };
        let totals = match store.totals(today, logic::STATS_DAYS) {
            Ok(totals) => totals,
            Err(error) => {
                self.total_label.set_text(&error);
                return;
            }
        };
        let total_minutes: u32 = totals.iter().map(|day| day.minutes).sum();
        let total_sessions: u32 = totals.iter().map(|day| day.sessions).sum();
        self.total_label.set_text(&format!(
            "{} {} {} {} {} {}",
            tr("Last 7 days:"),
            total_minutes,
            tr("minutes in"),
            total_sessions,
            tr("sessions. Today:"),
            totals.last().map(|day| day.minutes).unwrap_or(0)
        ));
        for (label, day) in self.day_labels.borrow().iter().zip(totals.iter()) {
            let short_day = day.day.get(5..).unwrap_or(&day.day);
            label.set_text(&format!("{short_day}\n{}", day.minutes));
        }
        if let Ok(mut guard) = self.totals.lock() {
            *guard = totals;
        }
        self.chart.queue_draw();
    }

    fn tick(&self) {
        let Ok(dir) = Self::work_dir() else {
            return;
        };
        let state = logic::load_state(&dir);
        let key = state
            .as_ref()
            .map(|state| {
                format!(
                    "{:?}:{}:{}:{}",
                    state.phase, state.running, state.completed_works, state.end_unix_ms
                )
            })
            .unwrap_or_default();
        let changed = *self.last_key.borrow() != key;
        if changed {
            *self.last_key.borrow_mut() = key;
            if let Some(state) = state.as_ref()
                && state.running
            {
                self.spawn_daemon();
            }
            self.update_display(state.as_ref());
            if state.is_none() || state.as_ref().is_some_and(|state| !state.running) {
                self.refresh_stats();
            }
        } else if let Some(state) = state.as_ref()
            && state.running
        {
            self.update_display(Some(state));
        }
        let count = self.tick_count.get().wrapping_add(1);
        self.tick_count.set(count);
        if count.is_multiple_of(10) {
            self.refresh_stats();
        }
    }

    fn open_preferences(&self, parent: &gtk::Window) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(16);
        content.set_margin_end(16);

        let config = *self.config.borrow();
        let rows: [(&str, &str, u32, u32, u32); 4] = [
            ("Focus minutes", "work_minutes", config.work_minutes, 1, 180),
            (
                "Short break minutes",
                "short_break_minutes",
                config.short_break_minutes,
                1,
                60,
            ),
            (
                "Long break minutes",
                "long_break_minutes",
                config.long_break_minutes,
                1,
                120,
            ),
            (
                "Focus phases before a long break",
                "long_break_every",
                config.long_break_every,
                1,
                12,
            ),
        ];
        for (label, key, value, min, max) in rows {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let label_widget = gtk::Label::new(Some(&tr(label)));
            label_widget.set_hexpand(true);
            label_widget.set_xalign(0.0);
            row.append(&label_widget);
            let spin = gtk::SpinButton::with_range(f64::from(min), f64::from(max), 1.0);
            spin.set_value(f64::from(value));
            spin.update_property(&[gtk::accessible::Property::Label(&tr(label))]);
            row.append(&spin);
            content.append(&row);

            let key = key.to_string();
            let ui_handle = UI_HANDLE.with(|handle| handle.borrow().clone());
            spin.connect_value_changed(move |spin| {
                let value = spin.value().round() as u32;
                if let Some(ui) = ui_handle.as_ref() {
                    let mut config = ui.config.borrow_mut();
                    match key.as_str() {
                        "work_minutes" => config.work_minutes = value,
                        "short_break_minutes" => config.short_break_minutes = value,
                        "long_break_minutes" => config.long_break_minutes = value,
                        _ => config.long_break_every = value,
                    }
                    *config = config.sanitized();
                    ui.save_settings();
                    if !ui.running.get() {
                        ui.update_display(None);
                    }
                }
            });
        }

        let info = gtk::Label::new(Some(&tr(
            "Duration changes apply to the next session. The timer process reads the lengths when a session starts.",
        )));
        info.set_wrap(true);
        info.set_xalign(0.0);
        info.add_css_class("ittai-setting-description");
        content.append(&info);

        open_preferences_window(parent, &tr("Pomodoro preferences"), &content);
    }
}

thread_local! {
    static UI_HANDLE: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

fn draw_chart(
    chart: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
    width: i32,
    height: i32,
    totals: &[DayTotal],
) {
    let width = f64::from(width);
    let height = f64::from(height);
    cr.set_source_rgba(0.5, 0.5, 0.5, 0.18);
    cr.rectangle(0.0, 0.0, width, height);
    cr.fill().ok();
    if totals.is_empty() || width <= 0.0 || height <= 0.0 {
        return;
    }
    let count = totals.len() as f64;
    let slot = width / count;
    let max_minutes = totals
        .iter()
        .map(|day| day.minutes)
        .max()
        .unwrap_or(0)
        .max(1) as f64;
    let baseline = height - 6.0;
    for (index, day) in totals.iter().enumerate() {
        let bar_height = (f64::from(day.minutes) / max_minutes) * (height - 18.0);
        let x = index as f64 * slot + slot * 0.2;
        let bar_width = slot * 0.6;
        if day.minutes > 0 {
            cr.set_source_rgb(0.21, 0.52, 0.89);
            cr.rectangle(x, baseline - bar_height, bar_width, bar_height);
            cr.fill().ok();
        } else {
            cr.set_source_rgba(0.5, 0.5, 0.5, 0.35);
            cr.rectangle(x, baseline - 2.0, bar_width, 2.0);
            cr.fill().ok();
        }
    }
    let _ = chart;
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_window = ToolWindow::new(app, &tr("Pomodoro"), &placeholder);
    let window = tool_window.window().clone();
    remember_window_size(window.upcast_ref::<gtk::Window>(), TOOL_ID, 720, 760);

    let settings = ToolSettings::load(TOOL_ID);
    let config = PomodoroConfig {
        work_minutes: settings
            .get_i64("work_minutes", i64::from(logic::DEFAULT_WORK_MINUTES))
            .clamp(0, 180) as u32,
        short_break_minutes: settings
            .get_i64(
                "short_break_minutes",
                i64::from(logic::DEFAULT_SHORT_MINUTES),
            )
            .clamp(0, 180) as u32,
        long_break_minutes: settings
            .get_i64("long_break_minutes", i64::from(logic::DEFAULT_LONG_MINUTES))
            .clamp(0, 180) as u32,
        long_break_every: settings
            .get_i64("long_break_every", i64::from(logic::DEFAULT_LONG_EVERY))
            .clamp(0, 12) as u32,
    }
    .sanitized();

    let overlay = gtk::Overlay::new();
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_margin_top(18);
    root.set_margin_bottom(18);
    root.set_margin_start(24);
    root.set_margin_end(24);

    let phase_label = gtk::Label::new(Some(&tr(Phase::Work.label())));
    phase_label.add_css_class("ittai-section-title");
    root.append(&phase_label);

    let time_label = gtk::Label::new(Some(""));
    time_label.add_css_class("ittai-big-time");
    root.append(&time_label);

    let progress_bar = gtk::ProgressBar::new();
    progress_bar.set_show_text(false);
    root.append(&progress_bar);

    let cycle_label = gtk::Label::new(Some(""));
    cycle_label.add_css_class("ittai-status");
    root.append(&cycle_label);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    buttons.set_halign(gtk::Align::Center);
    let start_button = gtk::Button::with_label(&tr("Start focus"));
    start_button.add_css_class("suggested-action");
    buttons.append(&start_button);
    let stop_button = gtk::Button::with_label(&tr("Stop"));
    stop_button.add_css_class("ittai-button");
    stop_button.set_sensitive(false);
    buttons.append(&stop_button);
    root.append(&buttons);

    let status_label = gtk::Label::new(Some(""));
    status_label.add_css_class("ittai-status");
    status_label.set_wrap(true);
    root.append(&status_label);

    let divider = gtk::Separator::new(gtk::Orientation::Horizontal);
    divider.set_margin_top(8);
    root.append(&divider);

    let stats_title = gtk::Label::new(Some(&tr("Daily focus")));
    stats_title.add_css_class("ittai-section-title");
    stats_title.set_xalign(0.0);
    root.append(&stats_title);
    let total_label = gtk::Label::new(Some(""));
    total_label.set_xalign(0.0);
    total_label.set_wrap(true);
    root.append(&total_label);

    let totals = Arc::new(Mutex::new(Vec::<DayTotal>::new()));
    let chart = gtk::DrawingArea::new();
    chart.set_content_height(150);
    chart.set_hexpand(true);
    chart.update_property(&[gtk::accessible::Property::Label(&tr(
        "Daily focus minutes chart",
    ))]);
    let chart_totals = totals.clone();
    chart.set_draw_func(move |area, cr, width, height| {
        let snapshot = chart_totals
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        draw_chart(area, cr, width, height, &snapshot);
    });
    root.append(&chart);

    let day_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    day_row.set_homogeneous(true);
    let mut day_labels = Vec::new();
    for _ in 0..logic::STATS_DAYS {
        let label = gtk::Label::new(Some(""));
        label.add_css_class("ittai-status");
        day_row.append(&label);
        day_labels.push(label);
    }
    root.append(&day_row);

    scroller.set_child(Some(&root));
    overlay.set_child(Some(&scroller));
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
        phase_label: phase_label.clone(),
        time_label: time_label.clone(),
        progress_bar: progress_bar.clone(),
        cycle_label: cycle_label.clone(),
        status_label: status_label.clone(),
        start_button: start_button.clone(),
        stop_button: stop_button.clone(),
        total_label: total_label.clone(),
        day_labels: RefCell::new(day_labels),
        chart: chart.clone(),
        totals,
        config: RefCell::new(config),
        completed_works: Cell::new(0),
        running: Cell::new(false),
        allow_close: Cell::new(false),
        tick_count: Cell::new(0),
        last_key: RefCell::new(String::new()),
    });
    UI_HANDLE.with(|handle| *handle.borrow_mut() = Some(ui.clone()));

    start_button.connect_clicked({
        let ui = ui.clone();
        move |_| ui.start_session()
    });
    stop_button.connect_clicked({
        let ui = ui.clone();
        move |_| ui.stop_session()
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

    window.connect_close_request({
        let ui = ui.clone();
        move |window| {
            if ui.allow_close.get() {
                return gtk::glib::Propagation::Proceed;
            }
            let state = Ui::work_dir().ok().and_then(|dir| logic::load_state(&dir));
            let active = state.as_ref().is_some_and(|state| state.running);
            if !active {
                return gtk::glib::Propagation::Proceed;
            }
            let dialog = adw::AlertDialog::new(
                Some(&tr("Keep the timer running?")),
                Some(&tr(
                    "The timer process can keep the countdown and notify you at the end of each phase while this window is closed.",
                )),
            );
            dialog.add_response("cancel", &tr("Cancel"));
            dialog.add_response("stop", &tr("Stop timer"));
            dialog.add_response("keep", &tr("Keep running"));
            dialog.set_response_appearance("stop", adw::ResponseAppearance::Destructive);
            dialog.set_response_appearance("keep", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("keep"));
            dialog.set_close_response("cancel");
            let weak_window = window.downgrade();
            let ui_dialog = ui.clone();
            dialog.connect_response(None, move |_, response| {
                if response == "keep" || response == "stop" {
                    if response == "stop" {
                        ui_dialog.stop_session();
                    }
                    ui_dialog.allow_close.set(true);
                    if let Some(window) = weak_window.upgrade() {
                        window.close();
                    }
                }
            });
            dialog.present(Some(window));
            gtk::glib::Propagation::Stop
        }
    });

    // Attach to a running timer if one exists.
    if let Ok(dir) = Ui::work_dir()
        && let Some(state) = logic::load_state(&dir)
    {
        *ui.last_key.borrow_mut() = format!(
            "{:?}:{}:{}:{}",
            state.phase, state.running, state.completed_works, state.end_unix_ms
        );
        if state.running && state.end_unix_ms > now_unix_ms() {
            ui.spawn_daemon();
        }
        ui.update_display(Some(&state));
    } else {
        ui.update_display(None);
    }
    ui.refresh_stats();
    let tick_ui = ui.clone();
    gtk::glib::timeout_add_seconds_local(1, move || {
        tick_ui.tick();
        gtk::glib::ControlFlow::Continue
    });
    window
}

/// Run the headless timer process: sleep until each phase ends, send a
/// notification, record focus time, then exit when the session ends.
fn run_timer_daemon(config: PomodoroConfig) -> ExitCode {
    let config = config.sanitized();
    let Ok(dir) = logic::state_dir() else {
        return ExitCode::FAILURE;
    };
    if let Some(existing) = logic::daemon_pid(&dir)
        && existing != std::process::id()
    {
        return ExitCode::SUCCESS;
    }
    if logic::write_pid(&dir, std::process::id()).is_err() {
        return ExitCode::FAILURE;
    }
    let app = gio::Application::new(Some(TIMER_APP_ID), gio::ApplicationFlags::NON_UNIQUE);
    let _ = app.register(None::<&gio::Cancellable>);
    let db_path = logic::stats_db_path();
    while let Some(state) = logic::load_state(&dir) {
        if !state.running {
            break;
        }
        let now = now_unix_ms();
        if now < state.end_unix_ms {
            let wait = (state.end_unix_ms - now).clamp(1, 250) as u64;
            sleep(Duration::from_millis(wait));
            continue;
        }
        let result = logic::complete_phase(&state, &config, now);
        if result.record_work_minutes > 0
            && let Ok(path) = db_path.as_ref()
            && let Ok(store) = PomodoroStore::open(path)
            && let Ok(date) = local_date(now)
        {
            let _ = store.record_work(&date_string(date), result.record_work_minutes, now / 1000);
        }
        let notification =
            ittai_platform::notification(&result.notification_title, &result.notification_body);
        ittai_platform::send_notification(&app, "pomodoro-timer", &notification);
        match result.next {
            Some(next) => {
                if logic::save_state(&dir, &next).is_err() {
                    break;
                }
            }
            None => {
                let completed = if state.phase == Phase::LongBreak {
                    0
                } else {
                    state.completed_works
                };
                let idle = TimerState {
                    phase: Phase::Work,
                    duration_secs: config.work_minutes * 60,
                    end_unix_ms: now,
                    running: false,
                    completed_works: completed,
                    work_minutes: config.work_minutes,
                };
                let _ = logic::save_state(&dir, &idle);
                break;
            }
        }
    }
    logic::clear_pid(&dir);
    ExitCode::SUCCESS
}

fn parse_config_flags(flags: &[String]) -> PomodoroConfig {
    let mut config = PomodoroConfig::default();
    for flag in flags {
        if let Some(value) = flag.strip_prefix("--work=")
            && let Ok(value) = value.parse()
        {
            config.work_minutes = value;
        } else if let Some(value) = flag.strip_prefix("--short=")
            && let Ok(value) = value.parse()
        {
            config.short_break_minutes = value;
        } else if let Some(value) = flag.strip_prefix("--long=")
            && let Ok(value) = value.parse()
        {
            config.long_break_minutes = value;
        } else if let Some(value) = flag.strip_prefix("--every=")
            && let Ok(value) = value.parse()
        {
            config.long_break_every = value;
        }
    }
    config.sanitized()
}

/// Handle `run pomodoro` requests.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.extra.iter().any(|flag| flag == "--timer-daemon") {
        return run_timer_daemon(parse_config_flags(&request.extra));
    }
    if request.json {
        let stdin = match crate::common::read_stdin_limited(64 * 1024) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("pomodoro: {error}");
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
                    eprintln!("pomodoro: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("pomodoro: {error}");
                ExitCode::from(2)
            }
        };
    }
    crate::common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Essentials.Pomodoro",
        build_window,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_config_flags_are_parsed_and_sanitized() {
        let flags = vec![
            "--timer-daemon".to_string(),
            "--work=30".to_string(),
            "--short=6".to_string(),
            "--long=20".to_string(),
            "--every=3".to_string(),
        ];
        let config = parse_config_flags(&flags);
        assert_eq!(config.work_minutes, 30);
        assert_eq!(config.short_break_minutes, 6);
        assert_eq!(config.long_break_minutes, 20);
        assert_eq!(config.long_break_every, 3);
        let empty = parse_config_flags(&[]);
        assert_eq!(empty, PomodoroConfig::default());
        assert!(HELP_BODY.contains("keep the timer"));
        assert!(HELP_BODY.contains("notifications"));
    }
}
