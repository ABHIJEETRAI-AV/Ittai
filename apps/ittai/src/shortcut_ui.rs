//! Standalone shortcut setup window: key capture, conflict checks, suggestion
//! chips, automatic method fallback, real signal verification and manual steps.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use glib::prelude::ToVariant;
use gtk4 as gtk;
use ittai_core::i18n::tr;
use ittai_core::theme::ThemeState;
use ittai_ipc::{
    ACTION_SHORTCUT_APPLY_PORTAL, ACTION_SHORTCUT_APPLY_X11, ACTION_SHORTCUT_RELEASE_PORTAL,
    ACTION_SHORTCUT_RELEASE_X11, APP_ID_HOST, ShortcutRuntimeState, name_has_owner, send_action,
    shortcut_runtime_state,
};
use ittai_shortcuts::apply::ConfigKind;
use ittai_shortcuts::{
    AppliedEntry, BindingEntry, Combo, DesktopKind, Method, ShortcutContext, Target,
    add_config_line, apply_native, canonical_from_gdk_name, common_app_warning, config_exact_line,
    config_file, find_conflict, manual_steps as build_manual_steps, read_desktop_bindings,
    remove_binding, suggest_free,
};
use ittai_storage::{Paths, Settings, SettingsStore, ShortcutBinding};
use ittai_ui::ThemeManager;
use libadwaita as adw;
use libadwaita::prelude::*;

struct Controls {
    selection_box: gtk::Box,
    capture_button: gtk::Button,
    capture_label: gtk::Label,
    conflict_label: gtk::Label,
    chips_title: gtk::Label,
    chips_flow: gtk::FlowBox,
    set_button: gtk::Button,
    verify_label: gtk::Label,
    status_label: gtk::Label,
    detail_label: gtk::Label,
    config_box: gtk::Box,
    config_title: gtk::Label,
    config_path: gtk::Label,
    config_line: gtk::Label,
    config_confirm: gtk::Box,
    config_confirm_label: gtk::Label,
    manual_box: gtk::Box,
    skip_button: gtk::Button,
}

struct Ui {
    target: Target,
    test_mode: bool,
    ctx: ShortcutContext,
    desktop: DesktopKind,
    entries: RefCell<Vec<BindingEntry>>,
    methods: RefCell<Vec<Method>>,
    pending: RefCell<Option<Combo>>,
    config_method: RefCell<Option<Method>>,
    applied: RefCell<Option<AppliedEntry>>,
    queue: RefCell<Vec<Method>>,
    method_index: RefCell<usize>,
    failures: RefCell<Vec<String>>,
    controls: Controls,
    overlay: gtk::Overlay,
}

fn load_theme_settings() -> (ThemeManager, Settings) {
    let paths = Paths::from_env().ok();
    let settings = paths
        .as_ref()
        .and_then(|paths| SettingsStore::new(paths.settings_file()).load().ok())
        .unwrap_or_default();
    let theme = ThemeManager::new();
    theme.apply(ThemeState {
        theme: settings.theme,
        reduce_motion: settings.reduce_motion,
    });
    (theme, settings)
}

fn clear_container(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn run_async<T, W, D>(ui: &Rc<RefCell<Ui>>, work: W, done: D)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    D: Fn(&Rc<RefCell<Ui>>, T) + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel::<T>();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    let ui = ui.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
        Ok(value) => {
            done(&ui, value);
            gtk::glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
    });
}

fn compute_methods(desktop: DesktopKind) -> Vec<Method> {
    let caps = ittai_platform::detect();
    let mut methods = Vec::new();
    if caps.portals.global_shortcuts {
        methods.push(Method::Portal);
    }
    if let Some(native) = desktop.native_method() {
        methods.push(native);
    }
    if caps.session_type == ittai_platform::SessionType::X11 {
        methods.push(Method::X11);
    }
    if let Some(config) = desktop.config_method() {
        methods.push(config);
    }
    methods
}

fn is_modifier_key(name: &str) -> bool {
    matches!(
        name,
        "Shift_L"
            | "Shift_R"
            | "Control_L"
            | "Control_R"
            | "Alt_L"
            | "Alt_R"
            | "Meta_L"
            | "Meta_R"
            | "Super_L"
            | "Super_R"
            | "Hyper_L"
            | "Hyper_R"
            | "ISO_Level3_Shift"
            | "Caps_Lock"
            | "Num_Lock"
    )
}

fn modifier_text(state: gtk::gdk::ModifierType) -> String {
    let mut parts = Vec::new();
    if state.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
        parts.push("Ctrl");
    }
    if state.contains(gtk::gdk::ModifierType::ALT_MASK) {
        parts.push("Alt");
    }
    if state.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
        parts.push("Shift");
    }
    if state.contains(gtk::gdk::ModifierType::SUPER_MASK) {
        parts.push("Super");
    }
    if parts.is_empty() {
        "Press a combination".to_string()
    } else {
        format!("{}+...", parts.join("+"))
    }
}

fn handle_key(ui: &Rc<RefCell<Ui>>, keyval: gtk::gdk::Key, state: gtk::gdk::ModifierType) {
    let Some(name) = keyval.name().map(|name| name.to_string()) else {
        return;
    };
    if is_modifier_key(&name) {
        let text = modifier_text(state);
        ui.borrow().controls.capture_label.set_text(&text);
        return;
    }
    let Some(token) = canonical_from_gdk_name(&name) else {
        return;
    };
    let combo = Combo::new(
        state.contains(gtk::gdk::ModifierType::CONTROL_MASK),
        state.contains(gtk::gdk::ModifierType::ALT_MASK),
        state.contains(gtk::gdk::ModifierType::SHIFT_MASK),
        state.contains(gtk::gdk::ModifierType::SUPER_MASK),
        &token,
    );
    let Ok(combo) = combo else {
        return;
    };
    ui.borrow()
        .controls
        .capture_label
        .set_text(&combo.display());
    if !combo.is_global() {
        *ui.borrow().pending.borrow_mut() = None;
        ui.borrow().controls.conflict_label.set_text(&tr(
            "Add Ctrl, Alt or Super to the key. Bare keys and Shift-only combinations are not global shortcuts.",
        ));
        return;
    }
    *ui.borrow().pending.borrow_mut() = Some(combo);
    update_conflict(ui);
}

fn update_conflict(ui: &Rc<RefCell<Ui>>) {
    let (pending, entries) = {
        let ui_ref = ui.borrow();
        (
            ui_ref.pending.borrow().clone(),
            ui_ref.entries.borrow().clone(),
        )
    };
    let text = match pending {
        None => tr("Press the keys you want."),
        Some(combo) => {
            let mut parts = Vec::new();
            if let Some(conflict) = find_conflict(&combo, &entries) {
                parts.push(format!(
                    "{} is used by {} ({}).",
                    combo.display(),
                    conflict.action,
                    conflict.source
                ));
            }
            if let Some(warning) = common_app_warning(&combo) {
                parts.push(warning.to_string());
            }
            if parts.is_empty() {
                format!("{} is free on this desktop.", combo.display())
            } else {
                parts.join(" ")
            }
        }
    };
    ui.borrow().controls.conflict_label.set_text(&text);
}

fn rebuild_chips(ui: &Rc<RefCell<Ui>>) {
    let (entries, chips_title, chips_flow) = {
        let ui_ref = ui.borrow();
        (
            ui_ref.entries.borrow().clone(),
            ui_ref.controls.chips_title.clone(),
            ui_ref.controls.chips_flow.clone(),
        )
    };
    let free = suggest_free(&entries);
    while let Some(child) = chips_flow.first_child() {
        chips_flow.remove(&child);
    }
    if free.is_empty() {
        chips_title.set_text(&tr("No suggestion is free. Press your own combination."));
        return;
    }
    chips_title.set_text(&tr("Free on this desktop:"));
    for combo in free {
        let chip = gtk::Button::with_label(&combo.display());
        chip.add_css_class("ittai-chip");
        chip.update_property(&[gtk::accessible::Property::Label(&combo.display())]);
        let ui_click = ui.clone();
        let selected = combo.clone();
        chip.connect_clicked(move |_| {
            *ui_click.borrow().pending.borrow_mut() = Some(selected.clone());
            ui_click
                .borrow()
                .controls
                .capture_label
                .set_text(&selected.display());
            update_conflict(&ui_click);
        });
        chips_flow.append(&chip);
    }
}

fn target_binding(target: Target, settings: &Settings) -> &ShortcutBinding {
    match target {
        Target::Launcher => &settings.shortcut.launcher,
        Target::Dashboard => &settings.shortcut.dashboard,
    }
}

fn persist_verified(target: Target, applied: &AppliedEntry) {
    let Ok(paths) = Paths::from_env() else {
        return;
    };
    let store = SettingsStore::new(paths.settings_file());
    let Ok(mut settings) = store.load() else {
        return;
    };
    let binding = ShortcutBinding {
        method: applied.method.as_str().to_string(),
        binding: applied.binding.clone(),
        entry_id: applied.entry_id.clone(),
        verified: true,
    };
    match target {
        Target::Launcher => settings.shortcut.launcher = binding,
        Target::Dashboard => settings.shortcut.dashboard = binding,
    }
    let _ = store.save(&settings);
}

fn wait_for_signal(target: Target) -> Result<(), String> {
    let count = |state: &ShortcutRuntimeState| match target {
        Target::Launcher => state.toggle_count,
        Target::Dashboard => state.dashboard_count,
    };
    let state = shortcut_runtime_state(APP_ID_HOST)
        .map_err(|error| format!("The ittai daemon is not running: {error}"))?;
    let baseline = count(&state);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        std::thread::sleep(Duration::from_millis(120));
        match shortcut_runtime_state(APP_ID_HOST) {
            Ok(state) => {
                if count(&state) > baseline {
                    return Ok(());
                }
            }
            Err(error) => return Err(format!("The ittai daemon stopped: {error}")),
        }
        if Instant::now() >= deadline {
            return Err("No signal arrived within 20 seconds.".to_string());
        }
    }
}

fn apply_portal(target: Target, combo: &Combo) -> Result<AppliedEntry, String> {
    crate::commands::ensure_daemon_running()?;
    let trigger = combo.xdg_trigger();
    let binding = combo.display();
    let param = (target.as_str(), trigger.as_str(), binding.as_str()).to_variant();
    send_action(
        APP_ID_HOST,
        ACTION_SHORTCUT_APPLY_PORTAL,
        Some(&param),
        5_000,
    )
    .map_err(|error| format!("Portal: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        std::thread::sleep(Duration::from_millis(120));
        if let Ok(state) = shortcut_runtime_state(APP_ID_HOST) {
            if state.portal_state == "bound"
                && state
                    .portal_bound
                    .iter()
                    .any(|candidate| candidate == target.as_str())
            {
                return Ok(AppliedEntry {
                    method: Method::Portal,
                    entry_id: target.portal_id().to_string(),
                    binding,
                    detail: state.portal_trigger,
                });
            }
            if matches!(
                state.portal_state.as_str(),
                "refused" | "error" | "unavailable"
            ) {
                return Err(format!("Portal: {}", state.portal_message));
            }
        }
        if Instant::now() >= deadline {
            return Err("Portal: the desktop did not bind the shortcut in time.".to_string());
        }
    }
}

fn apply_x11(target: Target, combo: &Combo) -> Result<AppliedEntry, String> {
    crate::commands::ensure_daemon_running()?;
    let binding = combo.display();
    let param = (target.as_str(), binding.as_str()).to_variant();
    send_action(APP_ID_HOST, ACTION_SHORTCUT_APPLY_X11, Some(&param), 5_000)
        .map_err(|error| format!("X11 key grab: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        std::thread::sleep(Duration::from_millis(80));
        if let Ok(state) = shortcut_runtime_state(APP_ID_HOST) {
            if state
                .x11_bound
                .iter()
                .any(|candidate| candidate == target.as_str())
            {
                return Ok(AppliedEntry {
                    method: Method::X11,
                    entry_id: target.entry_id().to_string(),
                    binding,
                    detail: String::new(),
                });
            }
            if !state.x11_message.is_empty() {
                return Err(format!("X11 key grab: {}", state.x11_message));
            }
        }
        if Instant::now() >= deadline {
            return Err("X11 key grab: the daemon did not grab the key.".to_string());
        }
    }
}

fn cleanup_worker(target: Target, applied: &AppliedEntry, ctx: &ShortcutContext) {
    match applied.method {
        Method::Portal => {
            if name_has_owner(APP_ID_HOST).unwrap_or(false) {
                let param = target.as_str().to_variant();
                let _ = send_action(
                    APP_ID_HOST,
                    ACTION_SHORTCUT_RELEASE_PORTAL,
                    Some(&param),
                    3_000,
                );
            }
        }
        Method::X11 => {
            if name_has_owner(APP_ID_HOST).unwrap_or(false) {
                let param = target.as_str().to_variant();
                let _ = send_action(
                    APP_ID_HOST,
                    ACTION_SHORTCUT_RELEASE_X11,
                    Some(&param),
                    3_000,
                );
            }
        }
        method if method.is_native() || method.is_config_file() => {
            let _ = remove_binding(method, target, &applied.entry_id, ctx);
        }
        _ => {}
    }
}

fn start_verify(ui: &Rc<RefCell<Ui>>, applied: AppliedEntry) {
    let target = ui.borrow().target;
    *ui.borrow().applied.borrow_mut() = Some(applied.clone());
    {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("Press your shortcut now."));
        ui_ref.controls.verify_label.set_visible(true);
        ui_ref.controls.selection_box.set_visible(false);
        ui_ref.controls.config_box.set_visible(false);
        ui_ref.controls.manual_box.set_visible(false);
        ui_ref.controls.status_label.set_text(&tr(
            "Waiting up to 20 seconds for the ittai daemon to receive the shortcut.",
        ));
        ui_ref.controls.detail_label.set_text(&format!(
            "{}: {}. {}",
            applied.method.label(),
            applied.binding,
            applied.method.explanation()
        ));
    }
    run_async(
        ui,
        move || wait_for_signal(target),
        |ui, result| match result {
            Ok(()) => handle_verify_success(ui),
            Err(error) => handle_verify_failure(ui, error),
        },
    );
}

fn handle_verify_success(ui: &Rc<RefCell<Ui>>) {
    let (test_mode, target, applied) = {
        let ui_ref = ui.borrow();
        (
            ui_ref.test_mode,
            ui_ref.target,
            ui_ref.applied.borrow().clone(),
        )
    };
    if test_mode {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("Shortcut works."));
        ui_ref
            .controls
            .status_label
            .set_text(&tr("The desktop sent a real signal to the ittai daemon."));
        ui_ref.controls.detail_label.set_text("");
        ui_ref.controls.skip_button.set_label(&tr("Done"));
        return;
    }
    let Some(applied) = applied else {
        return;
    };
    persist_verified(target, &applied);
    let ui_ref = ui.borrow();
    ui_ref
        .controls
        .verify_label
        .set_text(&tr("Shortcut is set."));
    ui_ref.controls.status_label.set_text(&format!(
        "{}: {}. {}",
        applied.method.label(),
        applied.binding,
        applied.method.explanation()
    ));
    ui_ref.controls.detail_label.set_text(&tr(
        "The desktop sent a real toggle signal to the ittai daemon.",
    ));
    ui_ref.controls.skip_button.set_label(&tr("Done"));
}

fn handle_verify_failure(ui: &Rc<RefCell<Ui>>, error: String) {
    let (test_mode, applied) = {
        let ui_ref = ui.borrow();
        (ui_ref.test_mode, ui_ref.applied.borrow().clone())
    };
    if test_mode {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("No signal arrived."));
        ui_ref.controls.status_label.set_text(&format!(
            "{error} Check the binding in your desktop settings, or set a new shortcut in Settings > Shortcuts."
        ));
        ui_ref.controls.skip_button.set_label(&tr("Close"));
        return;
    }
    let method_label = applied
        .as_ref()
        .map(|entry| entry.method.label().to_string())
        .unwrap_or_default();
    let reason = if method_label.is_empty() {
        error
    } else {
        format!("{method_label}: {error}")
    };
    cleanup_and_next(ui, reason, applied);
}

fn cleanup_and_next(ui: &Rc<RefCell<Ui>>, reason: String, applied: Option<AppliedEntry>) {
    ui.borrow().failures.borrow_mut().push(reason.clone());
    {
        let ui_ref = ui.borrow();
        ui_ref.controls.verify_label.set_visible(false);
        ui_ref
            .controls
            .status_label
            .set_text(&format!("Did not work: {reason}. Trying the next method."));
        ui_ref.controls.detail_label.set_text("");
    }
    let (target, ctx) = {
        let ui_ref = ui.borrow();
        (ui_ref.target, ui_ref.ctx.clone())
    };
    match applied {
        Some(applied) => run_async(
            ui,
            move || cleanup_worker(target, &applied, &ctx),
            |ui, ()| {
                *ui.borrow().method_index.borrow_mut() += 1;
                start_next_method(ui);
            },
        ),
        None => {
            *ui.borrow().method_index.borrow_mut() += 1;
            start_next_method(ui);
        }
    }
}

fn method_failed(ui: &Rc<RefCell<Ui>>, reason: String) {
    ui.borrow().failures.borrow_mut().push(reason.clone());
    {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .status_label
            .set_text(&format!("Did not work: {reason}. Trying the next method."));
        ui_ref.controls.detail_label.set_text("");
    }
    *ui.borrow().method_index.borrow_mut() += 1;
    start_next_method(ui);
}

fn show_manual(ui: &Rc<RefCell<Ui>>) {
    let (target, desktop, ctx, combo, failures) = {
        let ui_ref = ui.borrow();
        (
            ui_ref.target,
            ui_ref.desktop,
            ui_ref.ctx.clone(),
            ui_ref.pending.borrow().clone(),
            ui_ref.failures.borrow().clone(),
        )
    };
    let Some(combo) = combo else {
        return;
    };
    {
        let ui_ref = ui.borrow();
        ui_ref.controls.selection_box.set_visible(false);
        ui_ref.controls.config_box.set_visible(false);
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("Automatic setup failed."));
        ui_ref.controls.verify_label.set_visible(true);
        ui_ref.controls.status_label.set_text(&failures.join("\n"));
        ui_ref.controls.detail_label.set_text(&tr(
            "Use these manual steps. Copy the text into your desktop settings or config file.",
        ));
        ui_ref.controls.skip_button.set_label(&tr("Skip"));
    }
    run_async(
        ui,
        move || build_manual_steps(desktop, target, &combo, &ctx),
        |ui, steps| {
            let ui_ref = ui.borrow();
            clear_container(&ui_ref.controls.manual_box);
            for step in steps {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
                card.add_css_class("ittai-card");
                let title = gtk::Label::new(Some(&step.title));
                title.add_css_class("ittai-setting-title");
                title.set_xalign(0.0);
                title.set_wrap(true);
                let text = gtk::Label::new(Some(&step.text));
                text.add_css_class("ittai-setting-description");
                text.set_xalign(0.0);
                text.set_wrap(true);
                text.set_selectable(true);
                let copy = gtk::Button::with_label(&tr("Copy"));
                copy.add_css_class("ittai-button");
                copy.set_halign(gtk::Align::Start);
                let overlay = ui_ref.overlay.clone();
                let text_copy = step.text.clone();
                copy.connect_clicked(move |_| {
                    ittai_ui::copy_to_clipboard(&overlay, &text_copy);
                });
                card.append(&title);
                card.append(&text);
                card.append(&copy);
                ui_ref.controls.manual_box.append(&card);
            }
            ui_ref.controls.manual_box.set_visible(true);
        },
    );
}

fn show_config_action(ui: &Rc<RefCell<Ui>>, method: Method, combo: &Combo) {
    let Some(kind) = ConfigKind::from_method(method) else {
        return;
    };
    let target = ui.borrow().target;
    let ctx = ui.borrow().ctx.clone();
    let line = config_exact_line(kind, target, combo, &ctx);
    let path = config_file(kind, &ctx)
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    {
        let ui_ref = ui.borrow();
        ui_ref.controls.config_box.set_visible(true);
        ui_ref
            .controls
            .config_title
            .set_text(&format!("{} needs one line in your config", method.label()));
        ui_ref
            .controls
            .config_path
            .set_text(&format!("Config file: {path}"));
        ui_ref.controls.config_line.set_text(&line);
        ui_ref.controls.config_confirm_label.set_text(&format!(
            "Add this line to {path}? ittai makes a timestamped backup first."
        ));
        ui_ref.controls.config_confirm.set_visible(false);
        ui_ref.controls.status_label.set_text(&tr(
            "Copy the line yourself, or let ittai add it after you confirm.",
        ));
        ui_ref.controls.detail_label.set_text("");
    }
    *ui.borrow().config_method.borrow_mut() = Some(method);
}

fn start_next_method(ui: &Rc<RefCell<Ui>>) {
    let (index, methods, target, combo, ctx, desktop) = {
        let ui_ref = ui.borrow();
        (
            *ui_ref.method_index.borrow(),
            ui_ref.queue.borrow().clone(),
            ui_ref.target,
            ui_ref.pending.borrow().clone(),
            ui_ref.ctx.clone(),
            ui_ref.desktop,
        )
    };
    if index >= methods.len() {
        show_manual(ui);
        return;
    }
    let Some(combo) = combo else {
        show_manual(ui);
        return;
    };
    let method = methods[index];
    {
        let ui_ref = ui.borrow();
        ui_ref.controls.verify_label.set_visible(false);
        ui_ref.controls.config_box.set_visible(false);
        ui_ref
            .controls
            .status_label
            .set_text(&format!("Trying {}...", method.label()));
    }
    if method == Method::Portal {
        let combo_work = combo.clone();
        run_async(
            ui,
            move || apply_portal(target, &combo_work),
            |ui, result| match result {
                Ok(entry) => start_verify(ui, entry),
                Err(error) => method_failed(ui, error),
            },
        );
    } else if method == Method::X11 {
        let combo_work = combo.clone();
        run_async(
            ui,
            move || apply_x11(target, &combo_work),
            |ui, result| match result {
                Ok(entry) => start_verify(ui, entry),
                Err(error) => method_failed(ui, error),
            },
        );
    } else if method.is_native() {
        let combo_work = combo.clone();
        let ctx_work = ctx.clone();
        run_async(
            ui,
            move || apply_native(desktop, target, &combo_work, &ctx_work),
            move |ui, result| match result {
                Ok(entry) => start_verify(ui, entry),
                Err(error) => method_failed(ui, format!("{}: {error}", method.label())),
            },
        );
    } else if method.is_config_file() {
        show_config_action(ui, method, &combo);
    } else {
        method_failed(ui, format!("{} is not available.", method.label()));
    }
}

fn start_set(ui: &Rc<RefCell<Ui>>) {
    if ui.borrow().test_mode {
        return;
    }
    let pending = ui.borrow().pending.borrow().clone();
    let Some(combo) = pending else {
        ui.borrow()
            .controls
            .status_label
            .set_text(&tr("Press a key with Ctrl, Alt or Super first."));
        return;
    };
    if !combo.is_global() {
        ui.borrow()
            .controls
            .status_label
            .set_text(&tr("Add Ctrl, Alt or Super to the key first."));
        return;
    }
    let methods = ui.borrow().methods.borrow().clone();
    {
        let ui_ref = ui.borrow();
        ui_ref.failures.borrow_mut().clear();
        clear_container(&ui_ref.controls.manual_box);
        ui_ref.controls.manual_box.set_visible(false);
        ui_ref.controls.config_box.set_visible(false);
        ui_ref.controls.detail_label.set_text("");
        ui_ref.controls.set_button.set_sensitive(false);
        ui_ref.controls.capture_button.set_sensitive(false);
        ui_ref.controls.skip_button.set_label(&tr("Skip"));
    }
    *ui.borrow().queue.borrow_mut() = methods;
    *ui.borrow().method_index.borrow_mut() = 0;
    *ui.borrow().applied.borrow_mut() = None;
    start_next_method(ui);
}

fn start_test(ui: &Rc<RefCell<Ui>>) {
    let target = ui.borrow().target;
    let paths = Paths::from_env().ok();
    let settings = paths
        .as_ref()
        .and_then(|paths| SettingsStore::new(paths.settings_file()).load().ok())
        .unwrap_or_default();
    let stored = target_binding(target, &settings).clone();
    {
        let ui_ref = ui.borrow();
        ui_ref.controls.selection_box.set_visible(false);
        ui_ref.controls.verify_label.set_visible(true);
        ui_ref.controls.skip_button.set_label(&tr("Close"));
    }
    let Some(method) = Method::from_str(&stored.method) else {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("No shortcut is set."));
        ui_ref
            .controls
            .status_label
            .set_text(&tr("Open Settings > Shortcuts to set one."));
        return;
    };
    if Combo::parse(&stored.binding).is_err() || stored.binding.is_empty() {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("No shortcut is set."));
        ui_ref
            .controls
            .status_label
            .set_text(&tr("Open Settings > Shortcuts to set one."));
        return;
    }
    {
        let ui_ref = ui.borrow();
        ui_ref
            .controls
            .verify_label
            .set_text(&tr("Press your shortcut now."));
        ui_ref.controls.status_label.set_text(&format!(
            "Testing {} with {}. Waiting up to 20 seconds.",
            stored.binding,
            method.label()
        ));
        ui_ref.controls.detail_label.set_text("");
    }
    run_async(
        ui,
        move || wait_for_signal(target),
        |ui, result| match result {
            Ok(()) => handle_verify_success(ui),
            Err(error) => handle_verify_failure(ui, error),
        },
    );
}

fn build_window(
    app: &adw::Application,
    target: Target,
    test_mode: bool,
) -> (adw::ApplicationWindow, Rc<RefCell<Ui>>) {
    let (theme_manager, _settings) = load_theme_settings();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("ittai shortcuts")
        .default_width(580)
        .default_height(760)
        .build();
    window.add_css_class("ittai-window");
    theme_manager.attach_window(window.upcast_ref::<gtk::Window>());

    let overlay = gtk::Overlay::new();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);

    let headline_text = if test_mode {
        tr("Test your shortcut.")
    } else {
        tr("Pick your shortcut.")
    };
    let headline = gtk::Label::new(Some(&headline_text));
    headline.add_css_class("ittai-page-title");
    headline.set_xalign(0.0);
    headline.set_wrap(true);
    content.append(&headline);

    let subtitle_text = if test_mode {
        tr("Press your shortcut. ittai waits up to 20 seconds for the real signal from the daemon.")
    } else if target == Target::Dashboard {
        tr(
            "Press the keys that should open the dashboard. ittai sets the shortcut and checks that it works.",
        )
    } else {
        tr(
            "Press the keys that should show the search bar. ittai sets the shortcut and checks that it works.",
        )
    };
    let subtitle = gtk::Label::new(Some(&subtitle_text));
    subtitle.add_css_class("ittai-page-description");
    subtitle.set_xalign(0.0);
    subtitle.set_wrap(true);
    content.append(&subtitle);

    let selection_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let capture_label = gtk::Label::new(Some(&tr("Press a combination")));
    capture_label.add_css_class("ittai-shortcut-capture-label");
    let capture_button = gtk::Button::new();
    capture_button.add_css_class("ittai-shortcut-capture");
    capture_button.set_child(Some(&capture_label));
    capture_button.set_hexpand(true);
    capture_button.update_property(&[gtk::accessible::Property::Label(&tr(
        "Shortcut key capture",
    ))]);
    selection_box.append(&capture_button);

    let conflict_label = gtk::Label::new(Some(&tr("Press the keys you want.")));
    conflict_label.add_css_class("ittai-setting-description");
    conflict_label.set_xalign(0.0);
    conflict_label.set_wrap(true);
    selection_box.append(&conflict_label);

    let chips_title = gtk::Label::new(Some(&tr("Checking existing shortcuts...")));
    chips_title.add_css_class("ittai-setting-title");
    chips_title.set_xalign(0.0);
    chips_title.set_wrap(true);
    selection_box.append(&chips_title);

    let chips_flow = gtk::FlowBox::new();
    chips_flow.set_selection_mode(gtk::SelectionMode::None);
    chips_flow.set_max_children_per_line(4);
    chips_flow.set_min_children_per_line(1);
    chips_flow.set_column_spacing(8);
    chips_flow.set_row_spacing(8);
    chips_flow.set_halign(gtk::Align::Start);
    selection_box.append(&chips_flow);

    let set_button = gtk::Button::with_label(&tr("Set shortcut"));
    set_button.add_css_class("ittai-primary");
    set_button.set_halign(gtk::Align::Start);
    set_button.update_property(&[gtk::accessible::Property::Label(&tr("Set shortcut"))]);
    selection_box.append(&set_button);
    content.append(&selection_box);

    let verify_label = gtk::Label::new(Some(&tr("Press your shortcut now.")));
    verify_label.add_css_class("ittai-page-title");
    verify_label.set_xalign(0.0);
    verify_label.set_wrap(true);
    verify_label.set_visible(false);
    content.append(&verify_label);

    let status_label = gtk::Label::new(Some(""));
    status_label.add_css_class("ittai-setting-title");
    status_label.set_xalign(0.0);
    status_label.set_wrap(true);
    content.append(&status_label);

    let detail_label = gtk::Label::new(Some(""));
    detail_label.add_css_class("ittai-setting-description");
    detail_label.set_xalign(0.0);
    detail_label.set_wrap(true);
    content.append(&detail_label);

    let config_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    config_box.add_css_class("ittai-card");
    config_box.set_visible(false);
    let config_title = gtk::Label::new(Some(""));
    config_title.add_css_class("ittai-setting-title");
    config_title.set_xalign(0.0);
    config_title.set_wrap(true);
    config_box.append(&config_title);
    let config_path = gtk::Label::new(Some(""));
    config_path.add_css_class("ittai-setting-description");
    config_path.set_xalign(0.0);
    config_path.set_wrap(true);
    config_box.append(&config_path);
    let config_line = gtk::Label::new(Some(""));
    config_line.add_css_class("ittai-shortcut-line");
    config_line.set_xalign(0.0);
    config_line.set_wrap(true);
    config_line.set_selectable(true);
    config_box.append(&config_line);
    let config_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let config_copy = gtk::Button::with_label(&tr("Copy"));
    config_copy.add_css_class("ittai-button");
    let config_add = gtk::Button::with_label(&tr("Add it for me"));
    config_add.add_css_class("ittai-primary");
    config_buttons.append(&config_copy);
    config_buttons.append(&config_add);
    config_box.append(&config_buttons);
    let config_confirm = gtk::Box::new(gtk::Orientation::Vertical, 8);
    config_confirm.add_css_class("ittai-shortcut-confirm");
    config_confirm.set_visible(false);
    let config_confirm_label = gtk::Label::new(Some(""));
    config_confirm_label.set_xalign(0.0);
    config_confirm_label.set_wrap(true);
    config_confirm.append(&config_confirm_label);
    let confirm_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let confirm_cancel = gtk::Button::with_label(&tr("Cancel"));
    confirm_cancel.add_css_class("ittai-button");
    let confirm_add = gtk::Button::with_label(&tr("Confirm add"));
    confirm_add.add_css_class("ittai-primary");
    confirm_buttons.append(&confirm_cancel);
    confirm_buttons.append(&confirm_add);
    config_confirm.append(&confirm_buttons);
    config_box.append(&config_confirm);
    content.append(&config_box);

    let manual_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    manual_box.set_visible(false);
    content.append(&manual_box);

    let skip_button = gtk::Button::with_label(&tr("Skip"));
    skip_button.add_css_class("ittai-button");
    skip_button.set_halign(gtk::Align::End);
    skip_button.update_property(&[gtk::accessible::Property::Label(&tr("Skip"))]);
    content.append(&skip_button);

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_vexpand(true);
    scroller.set_hexpand(true);
    scroller.set_child(Some(&content));
    overlay.set_child(Some(&scroller));
    window.set_content(Some(&overlay));

    let ctx = ShortcutContext::from_env();
    let desktop = DesktopKind::from_context(&ctx);
    let controls = Controls {
        selection_box,
        capture_button: capture_button.clone(),
        capture_label,
        conflict_label,
        chips_title,
        chips_flow,
        set_button: set_button.clone(),
        verify_label,
        status_label,
        detail_label,
        config_box,
        config_title,
        config_path,
        config_line,
        config_confirm,
        config_confirm_label,
        manual_box,
        skip_button: skip_button.clone(),
    };
    let ui = Rc::new(RefCell::new(Ui {
        target,
        test_mode,
        ctx: ctx.clone(),
        desktop,
        entries: RefCell::new(Vec::new()),
        methods: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
        config_method: RefCell::new(None),
        applied: RefCell::new(None),
        queue: RefCell::new(Vec::new()),
        method_index: RefCell::new(0),
        failures: RefCell::new(Vec::new()),
        controls,
        overlay,
    }));

    let controller = gtk::EventControllerKey::new();
    {
        let ui_key = ui.clone();
        controller.connect_key_pressed(move |_, keyval, _, state| {
            handle_key(&ui_key, keyval, state);
            gtk::glib::Propagation::Stop
        });
    }
    capture_button.add_controller(controller);
    {
        let ui_click = ui.clone();
        capture_button.connect_clicked(move |button| {
            button.grab_focus();
            let _ = &ui_click;
        });
    }
    {
        let ui_set = ui.clone();
        set_button.connect_clicked(move |_| start_set(&ui_set));
    }
    {
        let window_skip = window.clone();
        skip_button.connect_clicked(move |_| window_skip.close());
    }
    {
        let ui_copy = ui.clone();
        config_copy.connect_clicked(move |_| {
            let text = ui_copy.borrow().controls.config_line.text().to_string();
            let overlay = ui_copy.borrow().overlay.clone();
            ittai_ui::copy_to_clipboard(&overlay, &text);
        });
    }
    {
        let confirm = ui.borrow().controls.config_confirm.clone();
        config_add.connect_clicked(move |_| {
            confirm.set_visible(true);
        });
    }
    {
        let ui_cancel = ui.clone();
        confirm_cancel.connect_clicked(move |_| {
            ui_cancel
                .borrow()
                .controls
                .config_confirm
                .set_visible(false);
        });
    }
    {
        let ui_confirm = ui.clone();
        confirm_add.connect_clicked(move |_| confirm_config_add(&ui_confirm));
    }

    // Load conflicts and methods on a worker thread.
    let (tx, rx) = std::sync::mpsc::channel::<(Vec<BindingEntry>, Vec<Method>)>();
    let ctx_work = ctx.clone();
    std::thread::spawn(move || {
        let entries = read_desktop_bindings(desktop, &ctx_work);
        let methods = compute_methods(desktop);
        let _ = tx.send((entries, methods));
    });
    let ui_load = ui.clone();
    gtk::glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
        Ok((entries, methods)) => {
            *ui_load.borrow().entries.borrow_mut() = entries;
            *ui_load.borrow().methods.borrow_mut() = methods;
            rebuild_chips(&ui_load);
            update_conflict(&ui_load);
            gtk::glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
    });

    (window, ui)
}

fn confirm_config_add(ui: &Rc<RefCell<Ui>>) {
    let method = ui.borrow().config_method.borrow_mut().take();
    let Some(method) = method else {
        return;
    };
    let Some(kind) = ConfigKind::from_method(method) else {
        return;
    };
    let Some(combo) = ui.borrow().pending.borrow().clone() else {
        return;
    };
    let (target, ctx) = {
        let ui_ref = ui.borrow();
        ui_ref.controls.config_confirm.set_visible(false);
        ui_ref.controls.config_box.set_visible(false);
        (ui_ref.target, ui_ref.ctx.clone())
    };
    run_async(
        ui,
        move || add_config_line(kind, target, &combo, &ctx),
        move |ui, result| match result {
            Ok(entry) => start_verify(ui, entry),
            Err(error) => method_failed(ui, format!("{}: {error}", method.label())),
        },
    );
}

/// Entry point for `ittai shortcut-window [--auto] [--test] [--target launcher|dashboard]`.
pub fn run(args: &[String]) -> std::process::ExitCode {
    let mut target = Target::Launcher;
    let mut test_mode = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--auto" => index += 1,
            "--test" => {
                test_mode = true;
                index += 1;
            }
            "--target" => {
                let Some(value) = args.get(index + 1) else {
                    eprintln!("ittai shortcut-window: --target needs launcher or dashboard");
                    return std::process::ExitCode::from(2);
                };
                match Target::from_str(value) {
                    Some(parsed) => target = parsed,
                    None => {
                        eprintln!("ittai shortcut-window: unknown target `{value}`");
                        return std::process::ExitCode::from(2);
                    }
                }
                index += 2;
            }
            other => {
                eprintln!("ittai shortcut-window: unexpected argument `{other}`");
                return std::process::ExitCode::from(2);
            }
        }
    }
    let app = adw::Application::builder()
        .application_id(ittai_ipc::APP_ID_SHORTCUT)
        .build();
    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let ui_slot: Rc<RefCell<Option<Rc<RefCell<Ui>>>>> = Rc::new(RefCell::new(None));
    app.connect_activate({
        let window_slot = window_slot.clone();
        let ui_slot = ui_slot.clone();
        move |app| {
            if let Some(window) = window_slot.borrow().as_ref() {
                window.present();
                return;
            }
            let (window, ui) = build_window(app, target, test_mode);
            *window_slot.borrow_mut() = Some(window.clone());
            *ui_slot.borrow_mut() = Some(ui.clone());
            window.present();
            if test_mode {
                start_test(&ui);
            } else {
                ui.borrow().controls.capture_button.grab_focus();
            }
        }
    });
    std::process::ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
