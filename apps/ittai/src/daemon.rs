//! Background daemon: owns the global shortcut, records real toggle signals,
//! spawns the launcher window and tool processes, and answers D-Bus actions.
//! Uses a plain `gio::Application`; GTK is never initialized here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ashpd::desktop::ResponseError;
use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use gio::prelude::*;
use glib::ControlFlow;
use glib::variant::ToVariant;
use ittai_core::index::ToolIndex;
use ittai_core::provider::ToolIndexProvider;
use ittai_core::search::ToolUsage;
use ittai_core::tool::ToolCategory;
use ittai_ipc::{
    ACTION_BIND_SHORTCUT, ACTION_HIDE_LAUNCHER, ACTION_LAUNCH_QUICK_ACTION, ACTION_LAUNCH_TOOL,
    ACTION_LIST_RUNNING, ACTION_OPEN_DASHBOARD, ACTION_QUIT, ACTION_REBIND_SHORTCUT,
    ACTION_RELOAD_INDEX, ACTION_SHORTCUT_APPLY_PORTAL, ACTION_SHORTCUT_APPLY_X11,
    ACTION_SHORTCUT_RELEASE_PORTAL, ACTION_SHORTCUT_RELEASE_X11, ACTION_SHORTCUT_STATE,
    ACTION_SHORTCUT_STATUS, ACTION_SHOW_LAUNCHER, ACTION_TOGGLE_LAUNCHER, APP_ID_HOST,
    APP_ID_LAUNCHER, INDEX_PATH_ENV, IPC_PROTOCOL_VERSION, LauncherRequest, RunningState,
    RunningTool, ShortcutRuntimeState, ShortcutStatus, running_state_variant, send_action,
    shortcut_runtime_state_variant, shortcut_status_variant,
};
use ittai_portals::ashpd;
use ittai_shortcuts::x11::X11Grab;
use ittai_shortcuts::{Combo, Method, ShortcutContext, Target};
use ittai_storage::{Database, Logger, Paths, Settings, SettingsStore};

struct QueryState {
    index: ToolIndex,
    provider: ToolIndexProvider,
    categories: HashMap<String, ToolCategory>,
}

struct TrackedTool {
    pid: i32,
    tool_id: String,
    started_at: u64,
    _subprocess: gio::Subprocess,
}

struct LauncherChild {
    pid: i32,
    _subprocess: gio::Subprocess,
}

struct PortalRuntime {
    _portal: GlobalShortcuts,
    _session: Session<GlobalShortcuts>,
}

struct DaemonState {
    _hold_guard: gio::ApplicationHoldGuard,
    query: Rc<RefCell<QueryState>>,
    paths: Option<Paths>,
    logger: Option<Logger>,
    list_running: gio::SimpleAction,
    shortcut_status: gio::SimpleAction,
    shortcut_state: gio::SimpleAction,
    launcher: Option<LauncherChild>,
    tools: Vec<TrackedTool>,
    runtime: ShortcutRuntimeState,
    portal: Option<Rc<PortalRuntime>>,
    portal_desired: HashMap<String, (String, String)>,
    portal_generation: u64,
    x11: Option<X11Grab>,
    x11_desired: HashMap<String, Combo>,
    x11_timer: Option<glib::SourceId>,
    index_monitors: Vec<gio::FileMonitor>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn log_info(state: &DaemonState, message: &str) {
    if let Some(logger) = &state.logger {
        logger.info(message);
    }
}

fn log_error(state: &DaemonState, message: &str) {
    if let Some(logger) = &state.logger {
        logger.error(message);
    }
}

fn load_index_from_env() -> ToolIndex {
    if let Ok(path) = std::env::var(INDEX_PATH_ENV)
        && !path.is_empty()
    {
        return match ToolIndex::load(&path) {
            Ok(index) => index,
            Err(error) => {
                eprintln!("ittai daemon: {error}");
                ToolIndex::embedded().unwrap_or_else(|_| ToolIndex {
                    version: ittai_core::index::INDEX_VERSION,
                    tools: Vec::new(),
                })
            }
        };
    }
    ToolIndex::embedded().unwrap_or_else(|error| {
        eprintln!("ittai daemon: cannot load index: {error}");
        ToolIndex {
            version: ittai_core::index::INDEX_VERSION,
            tools: Vec::new(),
        }
    })
}

fn load_usage(paths: Option<&Paths>) -> HashMap<String, ToolUsage> {
    let Some(paths) = paths else {
        return HashMap::new();
    };
    let path = paths.database_file();
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        eprintln!("ittai daemon: cannot create data directory: {error}");
        return HashMap::new();
    }
    let Ok(mut db) = Database::open(&path) else {
        return HashMap::new();
    };
    if db.migrate().is_err() {
        return HashMap::new();
    }
    db.tool_usage().unwrap_or_default()
}

fn build_query_state(index: ToolIndex, paths: Option<&Paths>) -> QueryState {
    let usage = load_usage(paths);
    let provider = ToolIndexProvider::new(index.clone(), usage, now_unix());
    let categories = index
        .tools
        .iter()
        .map(|tool| (tool.id.clone(), tool.category))
        .collect();
    QueryState {
        index,
        provider,
        categories,
    }
}

fn resolve_binary(name: &str) -> PathBuf {
    if name.contains('/') {
        return PathBuf::from(name);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(name);
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from(name)
}

fn update_list_running(state: &DaemonState) {
    let running = RunningState {
        protocol: IPC_PROTOCOL_VERSION,
        tools: state
            .tools
            .iter()
            .map(|tool| RunningTool {
                pid: tool.pid,
                tool_id: tool.tool_id.clone(),
                started_at: tool.started_at,
            })
            .collect(),
    };
    let variant = running_state_variant(&running);
    state.list_running.set_state(&variant);
}

fn update_shortcut_actions(state: &DaemonState) {
    state
        .shortcut_state
        .set_state(&shortcut_runtime_state_variant(&state.runtime));
    let status = if state.runtime.portal_state != "idle" && !state.runtime.portal_state.is_empty() {
        ShortcutStatus {
            state: state.runtime.portal_state.clone(),
            trigger: state.runtime.portal_trigger.clone(),
            message: state.runtime.portal_message.clone(),
        }
    } else {
        ShortcutStatus::idle()
    };
    state
        .shortcut_status
        .set_state(&shortcut_status_variant(&status));
}

fn record_toggle_signal(state: &Rc<RefCell<DaemonState>>) {
    let mut guard = state.borrow_mut();
    guard.runtime.toggle_count = guard.runtime.toggle_count.saturating_add(1);
    guard.runtime.last_toggle_unix_ms = now_unix_ms();
    update_shortcut_actions(&guard);
    log_info(&guard, "shortcut signal toggle");
}

fn record_dashboard_signal(state: &Rc<RefCell<DaemonState>>) {
    let mut guard = state.borrow_mut();
    guard.runtime.dashboard_count = guard.runtime.dashboard_count.saturating_add(1);
    guard.runtime.last_dashboard_unix_ms = now_unix_ms();
    update_shortcut_actions(&guard);
    log_info(&guard, "shortcut signal dashboard");
}

fn activate_target(state: &Rc<RefCell<DaemonState>>, target: Target) {
    match target {
        Target::Launcher => {
            record_toggle_signal(state);
            let request = LauncherRequest {
                timestamp_us: glib::monotonic_time(),
                activation_token: String::new(),
            };
            show_launcher(state, &request, true);
        }
        Target::Dashboard => {
            record_dashboard_signal(state);
            let guard = state.borrow();
            open_dashboard_for(&guard, "home");
        }
    }
}

fn launch_tool(
    state: &Rc<RefCell<DaemonState>>,
    tool_id: &str,
    files: &[String],
    quick_action: Option<&str>,
) {
    let (spec, extra_args) = {
        let guard = state.borrow();
        let query = guard.query.borrow();
        let Some(spec) = query.index.get(tool_id).cloned() else {
            log_error(
                &guard,
                &format!("launch ignored: unknown tool id `{tool_id}`"),
            );
            return;
        };
        let mut extra_args = Vec::new();
        if let Some(action_id) = quick_action {
            let Some(action) = spec.quick_actions.iter().find(|a| a.id == action_id) else {
                log_error(
                    &guard,
                    &format!("launch ignored: unknown quick action `{action_id}` for `{tool_id}`"),
                );
                return;
            };
            extra_args = action.arguments.clone();
        }
        (spec, extra_args)
    };

    let program = resolve_binary(&spec.launch.binary);
    let mut argv: Vec<OsString> = Vec::new();
    argv.push(program.into_os_string());
    argv.extend(spec.launch.args.iter().map(OsString::from));
    argv.extend(extra_args.into_iter().map(OsString::from));
    argv.extend(files.iter().map(OsString::from));
    let refs: Vec<&OsStr> = argv.iter().map(OsString::as_os_str).collect();

    let subprocess = match gio::Subprocess::newv(&refs, gio::SubprocessFlags::NONE) {
        Ok(subprocess) => subprocess,
        Err(error) => {
            let guard = state.borrow();
            log_error(&guard, &format!("cannot launch `{}`: {error}", spec.id));
            return;
        }
    };
    let pid = subprocess
        .identifier()
        .and_then(|id| id.parse::<i32>().ok())
        .unwrap_or(-1);
    let started_at = now_unix();

    {
        let mut guard = state.borrow_mut();
        guard.tools.push(TrackedTool {
            pid,
            tool_id: spec.id.clone(),
            started_at,
            _subprocess: subprocess.clone(),
        });
        log_info(
            &guard,
            &format!(
                "launched tool={} pid={} files={}",
                spec.id,
                pid,
                files.len()
            ),
        );
        update_list_running(&guard);
    }

    {
        let state_wait = state.clone();
        let pid_wait = pid;
        let tool_id_wait = spec.id.clone();
        subprocess.wait_async(None::<&gio::Cancellable>, move |result| {
            let mut guard = state_wait.borrow_mut();
            if let Err(error) = result {
                log_error(
                    &guard,
                    &format!("wait failed for tool pid={pid_wait}: {error}"),
                );
            }
            guard.tools.retain(|tool| tool.pid != pid_wait);
            log_info(
                &guard,
                &format!("reaped tool={tool_id_wait} pid={pid_wait}"),
            );
            update_list_running(&guard);
        });
    }

    // Frecency is updated lazily, only after the process has been spawned.
    let state_poll = state.clone();
    let tool_id_db = spec.id.clone();
    let db_path = state.borrow().paths.as_ref().map(Paths::database_file);
    let (tx, rx) = std::sync::mpsc::channel::<Option<HashMap<String, ToolUsage>>>();
    std::thread::spawn(move || {
        let mut result = None;
        if let Some(path) = db_path {
            if let Some(parent) = path.parent()
                && let Err(error) = std::fs::create_dir_all(parent)
            {
                eprintln!("ittai daemon: cannot create data directory: {error}");
            } else if let Ok(mut db) = Database::open(&path)
                && db.migrate().is_ok()
                && db.record_tool_launch(&tool_id_db, now_unix()).is_ok()
            {
                result = db.tool_usage().ok();
            }
        }
        let _ = tx.send(result);
    });
    glib::timeout_add_local(Duration::from_millis(20), move || match rx.try_recv() {
        Ok(Some(usage)) => {
            state_poll
                .borrow()
                .query
                .borrow_mut()
                .provider
                .update_usage(usage, now_unix());
            ControlFlow::Break
        }
        Ok(None) => ControlFlow::Break,
        Err(std::sync::mpsc::TryRecvError::Empty) => ControlFlow::Continue,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => ControlFlow::Break,
    });
}

fn open_dashboard_for(state: &DaemonState, page: &str) {
    let page = if page.is_empty() { "home" } else { page };
    match ittai_ipc::open_dashboard(page) {
        Ok(()) => log_info(state, "dashboard activation requested"),
        Err(error) => log_error(state, &format!("cannot open dashboard: {error}")),
    }
}

fn show_launcher(state: &Rc<RefCell<DaemonState>>, request: &LauncherRequest, toggle: bool) {
    let running = state.borrow().launcher.is_some();
    if running {
        if toggle {
            let _ = send_action(APP_ID_LAUNCHER, ACTION_HIDE_LAUNCHER, None, 1_000);
            return;
        }
        let param = (request.timestamp_us, request.activation_token.as_str()).to_variant();
        if send_action(APP_ID_LAUNCHER, ACTION_SHOW_LAUNCHER, Some(&param), 1_000).is_ok() {
            return;
        }
        state.borrow_mut().launcher = None;
    }
    spawn_launcher(state, request);
}

fn spawn_launcher(state: &Rc<RefCell<DaemonState>>, request: &LauncherRequest) {
    let program = resolve_binary("ittai");
    let launcher = gio::SubprocessLauncher::new(gio::SubprocessFlags::NONE);
    launcher.setenv(
        "ITTAI_TOGGLE_TIMESTAMP_US",
        request.timestamp_us.to_string(),
        true,
    );
    if !request.activation_token.is_empty() {
        launcher.setenv("ITTAI_ACTIVATION_TOKEN", &request.activation_token, true);
    }
    let subprocess = match launcher.spawn(&[program.as_os_str(), OsStr::new("launcher-window")]) {
        Ok(subprocess) => subprocess,
        Err(error) => {
            let guard = state.borrow();
            log_error(
                &guard,
                &format!("cannot spawn launcher {}: {error}", program.display()),
            );
            return;
        }
    };
    let pid = subprocess
        .identifier()
        .and_then(|id| id.parse::<i32>().ok())
        .unwrap_or(-1);
    {
        let mut guard = state.borrow_mut();
        guard.launcher = Some(LauncherChild {
            pid,
            _subprocess: subprocess.clone(),
        });
        log_info(
            &guard,
            &format!(
                "spawned launcher pid={pid} timestamp_us={}",
                request.timestamp_us
            ),
        );
    }
    let state_wait = state.clone();
    let pid_wait = pid;
    subprocess.wait_async(None::<&gio::Cancellable>, move |result| {
        let mut guard = state_wait.borrow_mut();
        if let Err(error) = result {
            log_error(&guard, &format!("spawned launcher wait failed: {error}"));
        }
        if guard.launcher.as_ref().map(|child| child.pid) == Some(pid_wait) {
            guard.launcher = None;
        }
        log_info(&guard, &format!("spawned launcher exited pid={pid_wait}"));
    });
}

fn hide_launcher(state: &Rc<RefCell<DaemonState>>) {
    if state.borrow().launcher.is_some() {
        let _ = send_action(APP_ID_LAUNCHER, ACTION_HIDE_LAUNCHER, None, 1_000);
    }
}

fn reload_index(state: &Rc<RefCell<DaemonState>>) {
    let index = load_index_from_env();
    let count = index.tools.len();
    {
        let guard = state.borrow();
        let mut query = guard.query.borrow_mut();
        let usage = load_usage(guard.paths.as_ref());
        query.provider = ToolIndexProvider::new(index.clone(), usage, now_unix());
        query.categories = index
            .tools
            .iter()
            .map(|tool| (tool.id.clone(), tool.category))
            .collect();
        query.index = index;
        log_info(&guard, &format!("reloaded index tools={count}"));
    }
}

fn load_settings(paths: Option<&Paths>) -> Option<(SettingsStore, Settings)> {
    let paths = paths?;
    let store = SettingsStore::new(paths.settings_file());
    let settings = store.load().ok()?;
    Some((store, settings))
}

fn portal_status(state: &Rc<RefCell<DaemonState>>, status: &str, message: &str, trigger: &str) {
    let mut guard = state.borrow_mut();
    guard.runtime.portal_state = status.to_string();
    guard.runtime.portal_message = message.to_string();
    if !trigger.is_empty() {
        guard.runtime.portal_trigger = trigger.to_string();
    }
    if status != "bound" {
        guard.runtime.portal_bound.clear();
    }
    update_shortcut_actions(&guard);
    if let Some(logger) = &guard.logger {
        logger.info(&format!("shortcut portal state={status} trigger={trigger}"));
    }
}

fn ensure_autostart(state: &Rc<RefCell<DaemonState>>) {
    let state = state.clone();
    glib::spawn_future_local(async move {
        let mut command = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            command.push(exe.display().to_string());
            command.push("daemon".to_string());
        } else {
            command.push("ittai".to_string());
            command.push("daemon".to_string());
        }
        let outcome = match ittai_portals::request_portal_autostart(command.clone()).await {
            ittai_portals::AutostartPortalResult::Accepted { .. } => {
                "Background portal accepted autostart.".to_string()
            }
            ittai_portals::AutostartPortalResult::Refused(reason)
            | ittai_portals::AutostartPortalResult::Error(reason) => {
                match ittai_portals::write_xdg_autostart(&command) {
                    Ok(path) => format!(
                        "Background portal failed ({reason}); wrote {}.",
                        path.display()
                    ),
                    Err(error) => format!("Autostart failed: {error} ({reason})"),
                }
            }
        };
        let mut guard = state.borrow_mut();
        guard.runtime.autostart = outcome.clone();
        update_shortcut_actions(&guard);
        if let Some(logger) = &guard.logger {
            logger.info(&format!("shortcut autostart {outcome}"));
        }
    });
}

fn sync_portal(state: &Rc<RefCell<DaemonState>>) {
    let desired: Vec<(String, String, String)> = {
        let mut guard = state.borrow_mut();
        guard.portal_generation = guard.portal_generation.wrapping_add(1);
        guard.portal = None;
        guard.runtime.portal_bound.clear();
        guard
            .portal_desired
            .iter()
            .map(|(target, (trigger, label))| (target.clone(), trigger.clone(), label.clone()))
            .collect()
    };
    if desired.is_empty() {
        portal_status(state, "idle", "", "");
        return;
    }
    if !ittai_platform::detect().portals.global_shortcuts {
        portal_status(
            state,
            "unavailable",
            "The desktop does not offer the GlobalShortcuts portal.",
            "",
        );
        return;
    }
    let label = desired
        .first()
        .map(|(_, _, label)| label.clone())
        .unwrap_or_default();
    portal_status(state, "binding", "Waiting for the desktop portal.", &label);
    let state_async = state.clone();
    glib::spawn_future_local(async move {
        let generation = state_async.borrow().portal_generation;
        let portal = match GlobalShortcuts::new().await {
            Ok(portal) => portal,
            Err(error) => {
                if state_async.borrow().portal_generation == generation {
                    portal_status(
                        &state_async,
                        "unavailable",
                        &format!("GlobalShortcuts portal is unavailable: {error}"),
                        &label,
                    );
                }
                return;
            }
        };
        let session = match portal.create_session(Default::default()).await {
            Ok(session) => session,
            Err(error) => {
                if state_async.borrow().portal_generation == generation {
                    portal_status(
                        &state_async,
                        "error",
                        &format!("Cannot create portal shortcut session: {error}"),
                        &label,
                    );
                }
                return;
            }
        };
        let mut activated = match portal.receive_activated().await {
            Ok(stream) => stream,
            Err(error) => {
                if state_async.borrow().portal_generation == generation {
                    portal_status(
                        &state_async,
                        "error",
                        &format!("Cannot listen for shortcut activation: {error}"),
                        &label,
                    );
                }
                return;
            }
        };
        let shortcuts: Vec<NewShortcut> = desired
            .iter()
            .filter_map(|(target, trigger, _)| {
                let target = Target::from_str(target)?;
                Some(
                    NewShortcut::new(target.portal_id(), target.portal_description())
                        .preferred_trigger(Some(trigger.as_str())),
                )
            })
            .collect();
        let request = match portal
            .bind_shortcuts(&session, &shortcuts, None, Default::default())
            .await
        {
            Ok(request) => request,
            Err(error) => {
                if state_async.borrow().portal_generation == generation {
                    portal_status(
                        &state_async,
                        "error",
                        &format!("Portal bind request failed: {error}"),
                        &label,
                    );
                }
                return;
            }
        };
        let bound = match request.response() {
            Ok(bound) => bound,
            Err(ashpd::Error::Response(ResponseError::Cancelled))
            | Err(ashpd::Error::Response(ResponseError::Other)) => {
                if state_async.borrow().portal_generation == generation {
                    portal_status(
                        &state_async,
                        "refused",
                        "The shortcut binding was refused or cancelled in the portal dialog.",
                        &label,
                    );
                }
                return;
            }
            Err(error) => {
                if state_async.borrow().portal_generation == generation {
                    portal_status(
                        &state_async,
                        "error",
                        &format!("Portal bind failed: {error}"),
                        &label,
                    );
                }
                return;
            }
        };
        if state_async.borrow().portal_generation != generation {
            return;
        }
        let mut descriptions: Vec<String> = bound
            .shortcuts()
            .iter()
            .map(|shortcut| shortcut.trigger_description().to_string())
            .filter(|description| !description.is_empty())
            .collect();
        descriptions.sort();
        descriptions.dedup();
        let trigger_display = if descriptions.is_empty() {
            label.clone()
        } else {
            descriptions.join(", ")
        };
        let runtime = Rc::new(PortalRuntime {
            _portal: portal,
            _session: session,
        });
        {
            let mut guard = state_async.borrow_mut();
            guard.portal = Some(runtime.clone());
            guard.runtime.portal_bound = desired
                .iter()
                .map(|(target, _, _)| target.clone())
                .collect();
            guard.runtime.portal_state = "bound".into();
            guard.runtime.portal_message =
                "Global shortcut bound through the desktop portal.".into();
            guard.runtime.portal_trigger = trigger_display;
            update_shortcut_actions(&guard);
        }
        let listener_state = state_async.clone();
        glib::spawn_future_local(async move {
            let _keep_alive = runtime;
            while let Some(event) = activated.next().await {
                if listener_state.borrow().portal_generation != generation {
                    break;
                }
                let id = event.shortcut_id();
                let target = if id == Target::Launcher.portal_id() {
                    Some(Target::Launcher)
                } else if id == Target::Dashboard.portal_id() {
                    Some(Target::Dashboard)
                } else {
                    None
                };
                if let Some(target) = target {
                    activate_target(&listener_state, target);
                }
            }
        });
    });
}

fn sync_x11(state: &Rc<RefCell<DaemonState>>) {
    let desired: Vec<(String, Combo)> = state
        .borrow()
        .x11_desired
        .iter()
        .map(|(target, combo)| (target.clone(), combo.clone()))
        .collect();
    let mut guard = state.borrow_mut();
    if desired.is_empty() {
        if let Some(grab) = guard.x11.as_mut() {
            grab.clear();
        }
        guard.x11 = None;
        guard.runtime.x11_bound.clear();
        guard.runtime.x11_message.clear();
        update_shortcut_actions(&guard);
        return;
    }
    if guard.x11.is_none() {
        match X11Grab::connect() {
            Ok(grab) => guard.x11 = Some(grab),
            Err(error) => {
                guard.runtime.x11_bound.clear();
                guard.runtime.x11_message = error;
                update_shortcut_actions(&guard);
                return;
            }
        }
    }
    let mut bound = Vec::new();
    let mut errors = Vec::new();
    if let Some(grab) = guard.x11.as_mut() {
        grab.clear();
        for (target_str, combo) in &desired {
            let Some(target) = Target::from_str(target_str) else {
                continue;
            };
            match grab.grab(combo, target) {
                Ok(()) => bound.push(target_str.clone()),
                Err(error) => errors.push(format!("{target_str}: {error}")),
            }
        }
    }
    guard.runtime.x11_bound = bound;
    guard.runtime.x11_message = errors.join("; ");
    if guard.x11.is_some() && guard.x11_timer.is_none() {
        let state_poll = state.clone();
        let source = glib::timeout_add_local(Duration::from_millis(20), move || {
            let pressed = {
                let mut guard = state_poll.borrow_mut();
                guard.x11.as_mut().map(X11Grab::poll).unwrap_or_default()
            };
            for target in pressed {
                activate_target(&state_poll, target);
            }
            ControlFlow::Continue
        });
        guard.x11_timer = Some(source);
    }
    update_shortcut_actions(&guard);
    if let Some(logger) = &guard.logger {
        logger.info(&format!(
            "shortcut x11 bound={} errors={}",
            guard.runtime.x11_bound.len(),
            guard.runtime.x11_message
        ));
    }
}

fn apply_stored_shortcuts(state: &Rc<RefCell<DaemonState>>) {
    let settings = {
        let guard = state.borrow();
        load_settings(guard.paths.as_ref()).map(|(_, settings)| settings)
    };
    let Some(settings) = settings else {
        return;
    };
    {
        let mut guard = state.borrow_mut();
        for (target, stored) in [
            (Target::Launcher, &settings.shortcut.launcher),
            (Target::Dashboard, &settings.shortcut.dashboard),
        ] {
            if !stored.verified {
                continue;
            }
            let Some(method) = Method::from_str(&stored.method) else {
                continue;
            };
            let Ok(combo) = Combo::parse(&stored.binding) else {
                continue;
            };
            match method {
                Method::Portal => {
                    guard.portal_desired.insert(
                        target.as_str().to_string(),
                        (combo.xdg_trigger(), combo.display()),
                    );
                }
                Method::X11 => {
                    guard.x11_desired.insert(target.as_str().to_string(), combo);
                }
                _ => {}
            }
        }
    }
    sync_portal(state);
    sync_x11(state);
}

/// Watch Downloads, Desktop and Documents with gio file monitors and start the
/// index scheduler thread. The indexer itself is a short-lived child process.
fn schedule_indexing(state: &Rc<RefCell<DaemonState>>) {
    let Some(paths) = state.borrow().paths.clone() else {
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel::<&'static str>();
    if let Some(home) = std::env::var_os("HOME") {
        for name in ["Downloads", "Desktop", "Documents"] {
            let dir = PathBuf::from(&home).join(name);
            if !dir.is_dir() {
                continue;
            }
            let Ok(monitor) = gio::File::for_path(&dir)
                .monitor_directory(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>)
            else {
                continue;
            };
            let tx = tx.clone();
            monitor.connect_changed(move |_, _, _, _| {
                let _ = tx.send("delta");
            });
            state.borrow_mut().index_monitors.push(monitor);
        }
    }
    std::thread::spawn(move || crate::index_scheduler::run_loop(paths, rx));
}

fn schedule_startup_check(state: &Rc<RefCell<DaemonState>>) {
    let state_tick = state.clone();
    let attempts = Rc::new(RefCell::new(0u32));
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    let started = Rc::new(RefCell::new(false));
    glib::timeout_add_local(Duration::from_millis(150), move || {
        if !*started.borrow() {
            ensure_once_started(&state_tick, &attempts, &tx, &started);
        }
        match rx.try_recv() {
            Ok(needs_setup) => {
                if needs_setup {
                    crate::commands::spawn_shortcut_window(&["--auto"]);
                }
                ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => ControlFlow::Break,
        }
    });
}

fn ensure_once_started(
    state: &Rc<RefCell<DaemonState>>,
    attempts: &Rc<RefCell<u32>>,
    tx: &std::sync::mpsc::Sender<bool>,
    started: &Rc<RefCell<bool>>,
) {
    let portal_state = state.borrow().runtime.portal_state.clone();
    if portal_state == "binding" && *attempts.borrow() < 60 {
        *attempts.borrow_mut() += 1;
        return;
    }
    *started.borrow_mut() = true;
    let paths = state.borrow().paths.clone();
    let runtime = state.borrow().runtime.clone();
    let tx = tx.clone();
    std::thread::spawn(move || {
        let Some(paths) = paths else {
            let _ = tx.send(false);
            return;
        };
        let store = SettingsStore::new(paths.settings_file());
        let mut settings = store.load().unwrap_or_default();
        let ctx = ShortcutContext::from_env();
        let needs_setup = crate::shortcut_state::launcher_missing(&settings, Some(&runtime), &ctx);
        let dashboard_missing =
            crate::shortcut_state::dashboard_missing(&settings, Some(&runtime), &ctx);
        let mut changed = false;
        if settings.shortcut.launcher.verified && needs_setup {
            settings.shortcut.launcher.verified = false;
            changed = true;
        }
        if settings.shortcut.dashboard.verified && dashboard_missing {
            settings.shortcut.dashboard.verified = false;
            changed = true;
        }
        if changed {
            let _ = store.save(&settings);
        }
        let _ = tx.send(needs_setup);
    });
}

fn add_action<F>(app: &gio::Application, name: &str, parameter_type: Option<&str>, callback: F)
where
    F: Fn(&gio::SimpleAction, Option<&glib::Variant>) + 'static,
{
    let signature = parameter_type.and_then(|signature| glib::VariantTy::new(signature).ok());
    let action = gio::SimpleAction::new(name, signature);
    action.connect_activate(callback);
    app.add_action(&action);
}

fn build_state(
    hold_guard: gio::ApplicationHoldGuard,
    paths: Option<Paths>,
    list_running: gio::SimpleAction,
    shortcut_status: gio::SimpleAction,
    shortcut_state: gio::SimpleAction,
) -> DaemonState {
    let logger = paths
        .as_ref()
        .map(|paths| Logger::from_env(paths.log_file()));
    let index = load_index_from_env();
    let query = Rc::new(RefCell::new(build_query_state(index, paths.as_ref())));
    let started = ShortcutRuntimeState {
        started_unix_ms: now_unix_ms(),
        ..Default::default()
    };
    DaemonState {
        _hold_guard: hold_guard,
        query,
        paths,
        logger,
        list_running,
        shortcut_status,
        shortcut_state,
        launcher: None,
        tools: Vec::new(),
        runtime: started,
        portal: None,
        portal_desired: HashMap::new(),
        portal_generation: 0,
        x11: None,
        x11_desired: HashMap::new(),
        x11_timer: None,
        index_monitors: Vec::new(),
    }
}

/// Run the daemon application.
pub fn run() -> ExitCode {
    let app = gio::Application::builder()
        .application_id(APP_ID_HOST)
        .build();
    app.connect_startup(|app| {
        let hold_guard = app.hold();
        let paths = Paths::from_env().ok();
        let list_running = gio::SimpleAction::new_stateful(
            ACTION_LIST_RUNNING,
            None,
            &running_state_variant(&RunningState::default()),
        );
        app.add_action(&list_running);
        let shortcut_status = gio::SimpleAction::new_stateful(
            ACTION_SHORTCUT_STATUS,
            None,
            &shortcut_status_variant(&ShortcutStatus::idle()),
        );
        app.add_action(&shortcut_status);
        let shortcut_state = gio::SimpleAction::new_stateful(
            ACTION_SHORTCUT_STATE,
            None,
            &shortcut_runtime_state_variant(&ShortcutRuntimeState::default()),
        );
        app.add_action(&shortcut_state);

        let state = Rc::new(RefCell::new(build_state(
            hold_guard,
            paths,
            list_running,
            shortcut_status,
            shortcut_state,
        )));
        {
            let guard = state.borrow();
            log_info(
                &guard,
                &format!("daemon startup pid={} transport=dbus", std::process::id()),
            );
        }

        // Signals: graceful quit without killing open tools.
        for signum in [15_i32, 2_i32] {
            let app_signal = app.clone();
            let state_signal = state.clone();
            glib_unix::unix_signal_add_local(signum, move || {
                if let Ok(guard) = state_signal.try_borrow() {
                    log_info(&guard, &format!("daemon signal={signum} quit"));
                }
                app_signal.quit();
                ControlFlow::Break
            });
        }

        add_action(app, ACTION_TOGGLE_LAUNCHER, Some("(xs)"), {
            let state = state.clone();
            move |_, parameter| {
                let timestamp = parameter
                    .and_then(|value| value.get::<(i64, String)>())
                    .unwrap_or((glib::monotonic_time(), String::new()));
                let request = LauncherRequest {
                    timestamp_us: timestamp.0,
                    activation_token: timestamp.1,
                };
                record_toggle_signal(&state);
                show_launcher(&state, &request, true);
            }
        });
        add_action(app, ACTION_SHOW_LAUNCHER, Some("(xs)"), {
            let state = state.clone();
            move |_, parameter| {
                let timestamp = parameter
                    .and_then(|value| value.get::<(i64, String)>())
                    .unwrap_or((glib::monotonic_time(), String::new()));
                let request = LauncherRequest {
                    timestamp_us: timestamp.0,
                    activation_token: timestamp.1,
                };
                show_launcher(&state, &request, false);
            }
        });
        add_action(app, ACTION_HIDE_LAUNCHER, None, {
            let state = state.clone();
            move |_, _| hide_launcher(&state)
        });
        add_action(app, ACTION_OPEN_DASHBOARD, Some("s"), {
            let state = state.clone();
            move |_, parameter| {
                let page = parameter.and_then(|value| value.str()).unwrap_or("home");
                record_dashboard_signal(&state);
                let guard = state.borrow();
                open_dashboard_for(&guard, page);
            }
        });
        add_action(app, ACTION_LAUNCH_TOOL, Some("(sas)"), {
            let state = state.clone();
            move |_, parameter| {
                if let Some((id, files)) =
                    parameter.and_then(|value| value.get::<(String, Vec<String>)>())
                {
                    launch_tool(&state, &id, &files, None);
                }
            }
        });
        add_action(app, ACTION_LAUNCH_QUICK_ACTION, Some("(ssas)"), {
            let state = state.clone();
            move |_, parameter| {
                if let Some((id, action_id, files)) =
                    parameter.and_then(|value| value.get::<(String, String, Vec<String>)>())
                {
                    launch_tool(&state, &id, &files, Some(&action_id));
                }
            }
        });
        add_action(app, ACTION_RELOAD_INDEX, None, {
            let state = state.clone();
            move |_, _| reload_index(&state)
        });
        add_action(app, ACTION_QUIT, None, {
            let app = app.clone();
            move |_, _| app.quit()
        });
        add_action(app, ACTION_SHORTCUT_APPLY_PORTAL, Some("(sss)"), {
            let state = state.clone();
            move |_, parameter| {
                let Some((target, trigger, label)) =
                    parameter.and_then(|value| value.get::<(String, String, String)>())
                else {
                    return;
                };
                let Some(target) = Target::from_str(&target) else {
                    return;
                };
                state
                    .borrow_mut()
                    .portal_desired
                    .insert(target.as_str().to_string(), (trigger, label));
                ensure_autostart(&state);
                sync_portal(&state);
            }
        });
        add_action(app, ACTION_SHORTCUT_RELEASE_PORTAL, Some("s"), {
            let state = state.clone();
            move |_, parameter| {
                if let Some(target) = parameter.and_then(|value| value.str()) {
                    state.borrow_mut().portal_desired.remove(target);
                    sync_portal(&state);
                }
            }
        });
        add_action(app, ACTION_SHORTCUT_APPLY_X11, Some("(ss)"), {
            let state = state.clone();
            move |_, parameter| {
                let Some((target, binding)) =
                    parameter.and_then(|value| value.get::<(String, String)>())
                else {
                    return;
                };
                let Some(target) = Target::from_str(&target) else {
                    return;
                };
                let Ok(combo) = Combo::parse(&binding) else {
                    return;
                };
                state
                    .borrow_mut()
                    .x11_desired
                    .insert(target.as_str().to_string(), combo);
                sync_x11(&state);
            }
        });
        add_action(app, ACTION_SHORTCUT_RELEASE_X11, Some("s"), {
            let state = state.clone();
            move |_, parameter| {
                if let Some(target) = parameter.and_then(|value| value.str()) {
                    state.borrow_mut().x11_desired.remove(target);
                    sync_x11(&state);
                }
            }
        });
        add_action(app, ACTION_BIND_SHORTCUT, None, {
            let state = state.clone();
            move |_, _| {
                apply_stored_shortcuts(&state);
                ensure_autostart(&state);
            }
        });
        add_action(app, ACTION_REBIND_SHORTCUT, None, {
            let state = state.clone();
            move |_, _| {
                apply_stored_shortcuts(&state);
                ensure_autostart(&state);
            }
        });

        apply_stored_shortcuts(&state);
        schedule_indexing(&state);
        schedule_startup_check(&state);
    });
    app.connect_activate(|_| {});
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
