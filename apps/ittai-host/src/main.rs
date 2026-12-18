//! ittai-host: single background process that owns the tool index, the
//! launcher modes, tool process tracking and host IPC actions.
//!
//! The host uses a plain `gio::Application` so it can start without a
//! display. GTK is initialized only when the resident launcher is needed.
//! Tools and the spawned launcher run in separate processes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use ashpd::desktop::ResponseError;
use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use gio::prelude::*;
use glib::ControlFlow;
use glib::variant::ToVariant;
use ittai_core::index::ToolIndex;
use ittai_core::provider::{ToolIndexProvider, query_within_budget};
use ittai_core::search::ToolUsage;
use ittai_core::tool::ToolCategory;
use ittai_ipc::{
    ACTION_BIND_SHORTCUT, ACTION_HIDE_LAUNCHER, ACTION_LAUNCH_QUICK_ACTION, ACTION_LAUNCH_TOOL,
    ACTION_LIST_RUNNING, ACTION_OPEN_DASHBOARD, ACTION_QUIT, ACTION_REBIND_SHORTCUT,
    ACTION_RELOAD_INDEX, ACTION_SHORTCUT_STATUS, ACTION_SHOW_LAUNCHER, ACTION_TOGGLE_LAUNCHER,
    APP_ID_HOST, APP_ID_LAUNCHER, INDEX_PATH_ENV, IPC_PROTOCOL_VERSION, LauncherRequest,
    RunningState, RunningTool, ShortcutStatus, launch_quick_action_param, launch_tool_param,
    running_state_variant, send_action, shortcut_status_variant,
};
use ittai_launcher::{LaunchRequest, Launcher, LauncherContext};
use ittai_portals::{
    PREFERRED_TRIGGER, PREFERRED_TRIGGER_LABEL, SHORTCUT_DESCRIPTION, SHORTCUT_ID, ashpd,
};
use ittai_storage::{Database, LauncherMode, Logger, Paths, SettingsStore};
use ittai_ui::ThemeManager;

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

struct ShortcutRuntime {
    portal: GlobalShortcuts,
    session: Session<GlobalShortcuts>,
    trigger: String,
}

struct HostState {
    _hold_guard: gio::ApplicationHoldGuard,
    query: Rc<RefCell<QueryState>>,
    mode: LauncherMode,
    paths: Option<Paths>,
    logger: Option<Logger>,
    list_running: gio::SimpleAction,
    shortcut_status: gio::SimpleAction,
    resident: Option<Rc<Launcher>>,
    spawned_launcher: Option<LauncherChild>,
    tools: Vec<TrackedTool>,
    shortcut: Option<Rc<ShortcutRuntime>>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn log_info(state: &HostState, message: &str) {
    if let Some(logger) = &state.logger {
        logger.info(message);
    }
}

fn log_error(state: &HostState, message: &str) {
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
                eprintln!("ittai-host: {error}");
                ToolIndex::embedded().unwrap_or_else(|_| ToolIndex {
                    version: ittai_core::index::INDEX_VERSION,
                    tools: Vec::new(),
                })
            }
        };
    }
    ToolIndex::embedded().unwrap_or_else(|error| {
        eprintln!("ittai-host: cannot load index: {error}");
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
        eprintln!("ittai-host: cannot create data directory: {error}");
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

fn update_list_running(state: &HostState) {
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

fn set_shortcut_status(state: &HostState, status: &ShortcutStatus) {
    let variant = shortcut_status_variant(status);
    state.shortcut_status.set_state(&variant);
    if let Some(logger) = &state.logger {
        logger.info(&format!(
            "shortcut state={} trigger={}",
            status.state, status.trigger
        ));
    }
}

fn active_tool_count(state: &HostState) -> usize {
    state.tools.len()
}

fn launch_tool(
    state: &Rc<RefCell<HostState>>,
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

    // Reap the child and remove it from the running list.
    {
        let state_wait = state.clone();
        let pid_wait = pid;
        let tool_id_wait = spec.id.clone();
        subprocess.wait_async(None::<&gio::Cancellable>, move |result| {
            let mut guard = state_wait.borrow_mut();
            if let Err(error) = result {
                log_error(
                    &guard,
                    &format!(
                        "wait failed for tool={} pid={pid_wait}: {error}",
                        guard_tool(&guard, pid_wait)
                    ),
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
                eprintln!("ittai-host: cannot create data directory: {error}");
            } else if let Ok(mut db) = Database::open(&path)
                && db.migrate().is_ok()
                && db.record_tool_launch(&tool_id_db, now_unix()).is_ok()
            {
                result = db.tool_usage().ok();
            }
        }
        let _ = tx.send(result);
    });
    glib::timeout_add_local(std::time::Duration::from_millis(20), move || {
        match rx.try_recv() {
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
        }
    });
}

fn guard_tool(guard: &HostState, pid: i32) -> String {
    guard
        .tools
        .iter()
        .find(|tool| tool.pid == pid)
        .map(|tool| tool.tool_id.clone())
        .unwrap_or_else(|| "unknown".into())
}

fn open_dashboard_for(state: &HostState, page: &str) {
    let page = if page.is_empty() { "home" } else { page };
    match ittai_ipc::open_dashboard(page) {
        Ok(()) => log_info(state, "dashboard activation requested"),
        Err(error) => log_error(state, &format!("cannot open dashboard: {error}")),
    }
}

fn ensure_resident_launcher(
    app: &gio::Application,
    state: &Rc<RefCell<HostState>>,
) -> Option<Rc<Launcher>> {
    if let Some(launcher) = state.borrow().resident.clone() {
        return Some(launcher);
    }
    if let Err(error) = gtk4::init() {
        let guard = state.borrow();
        log_error(
            &guard,
            &format!("cannot initialize GTK for resident launcher: {error}"),
        );
        return None;
    }
    let paths = state.borrow().paths.clone();
    let store = paths
        .as_ref()
        .map(|paths| SettingsStore::new(paths.settings_file()));
    let settings = store
        .as_ref()
        .and_then(|store| store.load().ok())
        .unwrap_or_default();
    let theme = ThemeManager::new();
    theme.apply(ittai_core::theme::ThemeState {
        theme: settings.theme,
        accent: settings.accent,
        glass: settings.glass,
        reduce_motion: settings.reduce_motion,
    });
    let query_state = state.borrow().query.clone();
    let query_state_for_query = query_state.clone();
    let query_state_for_category = query_state.clone();
    let state_for_launch = state.clone();
    let launcher = Launcher::new(
        None,
        LauncherContext {
            query: Rc::new(move |text: &str, limit: usize| {
                let guard = query_state_for_query.borrow();
                query_within_budget(&guard.provider, text, limit)
            }),
            category_for: Rc::new(move |id: &str| {
                query_state_for_category
                    .borrow()
                    .categories
                    .get(id)
                    .copied()
                    .unwrap_or(ToolCategory::System)
            }),
            on_launch: Rc::new(move |request: LaunchRequest| match request {
                LaunchRequest::Tool { id } => launch_tool(&state_for_launch, &id, &[], None),
                LaunchRequest::QuickAction { tool_id, action_id } => {
                    launch_tool(&state_for_launch, &tool_id, &[], Some(&action_id))
                }
            }),
            on_dismiss: Rc::new(|| {}),
            theme,
        },
    );
    let launcher = Rc::new(launcher);
    {
        let mut guard = state.borrow_mut();
        guard.resident = Some(launcher.clone());
        let _ = app;
    }
    Some(launcher)
}

fn show_launcher(
    app: &gio::Application,
    state: &Rc<RefCell<HostState>>,
    request: &LauncherRequest,
    toggle: bool,
) {
    let mode = state.borrow().mode;
    match mode {
        LauncherMode::Resident => {
            let Some(launcher) = ensure_resident_launcher(app, state) else {
                return;
            };
            if toggle && launcher.is_visible() {
                launcher.hide();
                if let Some(logger) = state.borrow().logger.clone() {
                    logger.info("launcher hide mode=resident");
                }
                return;
            }
            let logger = state.borrow().logger.clone();
            launcher.show(
                Some(request.timestamp_us),
                &request.activation_token,
                "resident",
                logger,
            );
        }
        LauncherMode::Spawned => {
            let running = {
                let guard = state.borrow();
                guard.spawned_launcher.is_some()
            };
            if running {
                if toggle {
                    // Existing launcher is visible: dismiss it.
                    let _ = send_action(APP_ID_LAUNCHER, ACTION_HIDE_LAUNCHER, None, 1_000);
                    return;
                }
                // show-launcher while it is already open: ask it to present
                // again with the new timestamp.
                let param = (request.timestamp_us, request.activation_token.as_str()).to_variant();
                if send_action(APP_ID_LAUNCHER, ACTION_SHOW_LAUNCHER, Some(&param), 1_000).is_ok() {
                    return;
                }
                state.borrow_mut().spawned_launcher = None;
            }
            spawn_launcher(state, request);
        }
    }
}

fn spawn_launcher(state: &Rc<RefCell<HostState>>, request: &LauncherRequest) {
    let program = resolve_binary("ittai-launcher");
    let launcher = gio::SubprocessLauncher::new(gio::SubprocessFlags::NONE);
    launcher.setenv("ITTAI_LAUNCHER_MODE", "spawned", true);
    launcher.setenv(
        "ITTAI_TOGGLE_TIMESTAMP_US",
        request.timestamp_us.to_string(),
        true,
    );
    if !request.activation_token.is_empty() {
        launcher.setenv("ITTAI_ACTIVATION_TOKEN", &request.activation_token, true);
    }
    let subprocess = match launcher.spawn(&[program.as_os_str()]) {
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
        guard.spawned_launcher = Some(LauncherChild {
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
        if guard.spawned_launcher.as_ref().map(|child| child.pid) == Some(pid_wait) {
            guard.spawned_launcher = None;
        }
        log_info(&guard, &format!("spawned launcher exited pid={pid_wait}"));
    });
}

fn hide_launcher(state: &Rc<RefCell<HostState>>) {
    let mode = state.borrow().mode;
    match mode {
        LauncherMode::Resident => {
            if let Some(launcher) = state.borrow().resident.clone() {
                launcher.hide();
            }
        }
        LauncherMode::Spawned => {
            let running = state.borrow().spawned_launcher.is_some();
            if running {
                let _ = send_action(APP_ID_LAUNCHER, ACTION_HIDE_LAUNCHER, None, 1_000);
            }
        }
    }
}

fn reload_index(state: &Rc<RefCell<HostState>>) {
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

fn bind_shortcut(app: &gio::Application, state: &Rc<RefCell<HostState>>) {
    let caps = ittai_platform::detect();
    if !caps.portals.global_shortcuts {
        let help = ittai_portals::shortcut_help(&caps);
        set_shortcut_status(
            &state.borrow(),
            &ShortcutStatus {
                state: "unavailable".into(),
                trigger: String::new(),
                message: help.detail,
            },
        );
        return;
    }
    set_shortcut_status(
        &state.borrow(),
        &ShortcutStatus {
            state: "binding".into(),
            trigger: PREFERRED_TRIGGER_LABEL.into(),
            message: "Waiting for the desktop portal confirmation.".into(),
        },
    );
    let app = app.clone();
    let state = state.clone();
    glib::spawn_future_local(async move {
        let portal = match GlobalShortcuts::new().await {
            Ok(portal) => portal,
            Err(error) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "unavailable".into(),
                        trigger: String::new(),
                        message: format!("GlobalShortcuts portal is unavailable: {error}"),
                    },
                );
                return;
            }
        };
        let session = match portal.create_session(Default::default()).await {
            Ok(session) => session,
            Err(error) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "error".into(),
                        trigger: String::new(),
                        message: format!("Cannot create portal shortcut session: {error}"),
                    },
                );
                return;
            }
        };
        let mut activated = match portal.receive_activated().await {
            Ok(stream) => stream,
            Err(error) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "error".into(),
                        trigger: String::new(),
                        message: format!("Cannot listen for shortcut activation: {error}"),
                    },
                );
                return;
            }
        };
        let shortcut = NewShortcut::new(SHORTCUT_ID, SHORTCUT_DESCRIPTION)
            .preferred_trigger(Some(PREFERRED_TRIGGER));
        let request = match portal
            .bind_shortcuts(&session, &[shortcut], None, Default::default())
            .await
        {
            Ok(request) => request,
            Err(error) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "error".into(),
                        trigger: PREFERRED_TRIGGER_LABEL.into(),
                        message: format!("Portal bind request failed: {error}"),
                    },
                );
                return;
            }
        };
        let bound = match request.response() {
            Ok(bound) => bound,
            Err(ashpd::Error::Response(ResponseError::Cancelled)) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "refused".into(),
                        trigger: PREFERRED_TRIGGER_LABEL.into(),
                        message:
                            "The shortcut binding was refused or cancelled in the portal dialog."
                                .into(),
                    },
                );
                return;
            }
            Err(ashpd::Error::Response(ResponseError::Other)) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "refused".into(),
                        trigger: PREFERRED_TRIGGER_LABEL.into(),
                        message: "The desktop portal refused the shortcut binding.".into(),
                    },
                );
                return;
            }
            Err(error) => {
                set_shortcut_status(
                    &state.borrow(),
                    &ShortcutStatus {
                        state: "error".into(),
                        trigger: PREFERRED_TRIGGER_LABEL.into(),
                        message: format!("Portal bind failed: {error}"),
                    },
                );
                return;
            }
        };
        let trigger = bound
            .shortcuts()
            .iter()
            .find(|shortcut| shortcut.id() == SHORTCUT_ID)
            .map(|shortcut| {
                let description = shortcut.trigger_description();
                if description.is_empty() {
                    PREFERRED_TRIGGER_LABEL.to_string()
                } else {
                    description.to_string()
                }
            })
            .unwrap_or_else(|| PREFERRED_TRIGGER_LABEL.to_string());
        let runtime = Rc::new(ShortcutRuntime {
            portal,
            session,
            trigger: trigger.clone(),
        });
        state.borrow_mut().shortcut = Some(runtime.clone());
        set_shortcut_status(
            &state.borrow(),
            &ShortcutStatus {
                state: "bound".into(),
                trigger: trigger.clone(),
                message: "Global shortcut bound through the desktop portal.".into(),
            },
        );
        let app_listener = app.clone();
        let state_listener = state.clone();
        glib::spawn_future_local(async move {
            let _keep_alive = runtime;
            while let Some(event) = activated.next().await {
                if event.shortcut_id() == SHORTCUT_ID {
                    let request = LauncherRequest {
                        timestamp_us: glib::monotonic_time(),
                        activation_token: String::new(),
                    };
                    show_launcher(&app_listener, &state_listener, &request, true);
                }
            }
        });
    });
}

fn rebind_shortcut(app: &gio::Application, state: &Rc<RefCell<HostState>>) {
    let runtime = state.borrow().shortcut.clone();
    let Some(runtime) = runtime else {
        bind_shortcut(app, state);
        return;
    };
    let state = state.clone();
    glib::spawn_future_local(async move {
        match runtime
            .portal
            .configure_shortcuts(&runtime.session, None, Default::default())
            .await
        {
            Ok(()) => set_shortcut_status(
                &state.borrow(),
                &ShortcutStatus {
                    state: "bound".into(),
                    trigger: runtime.trigger.clone(),
                    message: "Shortcut binding updated through the desktop portal.".into(),
                },
            ),
            Err(ashpd::Error::Response(error)) => set_shortcut_status(
                &state.borrow(),
                &ShortcutStatus {
                    state: "refused".into(),
                    trigger: runtime.trigger.clone(),
                    message: format!(
                        "The desktop portal refused shortcut configuration ({error})."
                    ),
                },
            ),
            Err(error) => set_shortcut_status(
                &state.borrow(),
                &ShortcutStatus {
                    state: "error".into(),
                    trigger: runtime.trigger.clone(),
                    message: format!("Portal configure failed: {error}"),
                },
            ),
        }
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

fn build_host_state(
    hold_guard: gio::ApplicationHoldGuard,
    paths: Option<Paths>,
    list_running: gio::SimpleAction,
    shortcut_status: gio::SimpleAction,
) -> HostState {
    let settings = paths
        .as_ref()
        .map(|paths| SettingsStore::new(paths.settings_file()))
        .and_then(|store| store.load().ok())
        .unwrap_or_default();
    let logger = paths
        .as_ref()
        .map(|paths| Logger::from_env(paths.log_file()));
    let index = load_index_from_env();
    let query = Rc::new(RefCell::new(build_query_state(index, paths.as_ref())));
    HostState {
        _hold_guard: hold_guard,
        query,
        mode: settings.launcher.mode,
        paths,
        logger,
        list_running,
        shortcut_status,
        resident: None,
        spawned_launcher: None,
        tools: Vec::new(),
        shortcut: None,
    }
}

/// Run the host application.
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

        let state = Rc::new(RefCell::new(build_host_state(
            hold_guard,
            paths,
            list_running,
            shortcut_status,
        )));
        {
            let guard = state.borrow();
            log_info(
                &guard,
                &format!(
                    "host startup pid={} mode={} transport=dbus",
                    std::process::id(),
                    guard.mode.as_str()
                ),
            );
        }

        // Signals: graceful quit without killing open tools.
        for signum in [15_i32, 2_i32] {
            let app_signal = app.clone();
            let state_signal = state.clone();
            glib_unix::unix_signal_add_local(signum, move || {
                if let Ok(guard) = state_signal.try_borrow() {
                    log_info(&guard, &format!("host signal={signum} quit"));
                }
                app_signal.quit();
                ControlFlow::Break
            });
        }

        add_action(app, ACTION_TOGGLE_LAUNCHER, Some("(xs)"), {
            let app = app.clone();
            let state = state.clone();
            move |_, parameter| {
                let timestamp = parameter
                    .and_then(|value| value.get::<(i64, String)>())
                    .unwrap_or((glib::monotonic_time(), String::new()));
                let request = LauncherRequest {
                    timestamp_us: timestamp.0,
                    activation_token: timestamp.1,
                };
                show_launcher(&app, &state, &request, true);
            }
        });
        add_action(app, ACTION_SHOW_LAUNCHER, Some("(xs)"), {
            let app = app.clone();
            let state = state.clone();
            move |_, parameter| {
                let timestamp = parameter
                    .and_then(|value| value.get::<(i64, String)>())
                    .unwrap_or((glib::monotonic_time(), String::new()));
                let request = LauncherRequest {
                    timestamp_us: timestamp.0,
                    activation_token: timestamp.1,
                };
                show_launcher(&app, &state, &request, false);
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
            let state = state.clone();
            move |_, _| {
                if let Ok(guard) = state.try_borrow() {
                    log_info(
                        &guard,
                        &format!(
                            "host quit requested, tools_left_running={}",
                            active_tool_count(&guard)
                        ),
                    );
                }
                app.quit();
            }
        });
        add_action(app, ACTION_BIND_SHORTCUT, None, {
            let app = app.clone();
            let state = state.clone();
            move |_, _| bind_shortcut(&app, &state)
        });
        add_action(app, ACTION_REBIND_SHORTCUT, None, {
            let app = app.clone();
            let state = state.clone();
            move |_, _| rebind_shortcut(&app, &state)
        });

        // Keep the action parameter helpers referenced so the IPC contract
        // signatures stay compiled for CLI and tests.
        let _ = (launch_tool_param, launch_quick_action_param);
        let _ = state;
    });
    app.connect_activate(|_| {});
    ExitCode::from(app.run().get())
}

fn main() -> ExitCode {
    run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_mode_and_time_helpers() {
        assert!(now_unix() > 1_000_000);
        assert_eq!(LauncherMode::default().as_str(), "spawned");
    }
}
