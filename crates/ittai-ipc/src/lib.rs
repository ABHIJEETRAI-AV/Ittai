//! Shared IPC contract for ittai: app IDs, GApplication action names, D-Bus
//! action calls and the JSON state for running tools.
//!
//! The host exports its `Gio::SimpleAction`s through GApplication at the
//! object path derived from [`APP_ID_HOST`] on interface `org.gtk.Actions`.
//! This crate uses only glib and gio so the CLI can link it.

use std::collections::HashMap;
use std::fmt;

use glib::variant::ToVariant;

/// Version of the GApplication action protocol. Bump this when an action name
/// or parameter type changes in a breaking way.
pub const IPC_PROTOCOL_VERSION: u32 = 1;

/// Primary dashboard application ID and desktop/portal ID.
pub const APP_ID_DASHBOARD: &str = "io.github.abhijeet-rai.Ittai";
/// Background host application ID and D-Bus activatable name.
pub const APP_ID_HOST: &str = "io.github.abhijeet-rai.Ittai.Host";
/// Spawned launcher process application ID.
pub const APP_ID_LAUNCHER: &str = "io.github.abhijeet-rai.Ittai.Launcher";
/// Shortcut setup window application ID.
pub const APP_ID_SHORTCUT: &str = "io.github.abhijeet-rai.Ittai.Shortcut";

/// D-Bus object path of the host actions.
pub const HOST_OBJECT_PATH: &str = "/io/github/abhijeet_rai/Ittai/Host";
/// Interface exported by GApplication for its actions.
pub const ACTIONS_INTERFACE: &str = "org.gtk.Actions";

/// Action: toggle launcher. Parameter `(xs)`: monotonic timestamp in
/// microseconds, then activation token (empty when absent).
pub const ACTION_TOGGLE_LAUNCHER: &str = "toggle-launcher";
/// Action: show launcher. Parameter `(xs)` same as toggle.
pub const ACTION_SHOW_LAUNCHER: &str = "show-launcher";
/// Action: hide launcher. No parameter.
pub const ACTION_HIDE_LAUNCHER: &str = "hide-launcher";
/// Action: open dashboard. Parameter `s`: page name or empty for Home.
pub const ACTION_OPEN_DASHBOARD: &str = "open-dashboard";
/// Action: launch tool. Parameter `(sas)`: tool id, then file paths.
pub const ACTION_LAUNCH_TOOL: &str = "launch-tool";
/// Companion action: launch a quick action. Parameter `(ssas)`: tool id,
/// quick action id, then file paths.
pub const ACTION_LAUNCH_QUICK_ACTION: &str = "launch-quick-action";
/// Stateful action: running tools. State is JSON [`RunningState`].
pub const ACTION_LIST_RUNNING: &str = "list-running";
/// Action: reload the tool index. No parameter.
pub const ACTION_RELOAD_INDEX: &str = "reload-index";
/// Action: quit the host without killing open tools. No parameter.
pub const ACTION_QUIT: &str = "quit";
/// Action: bind the GlobalShortcuts portal shortcut. No parameter.
pub const ACTION_BIND_SHORTCUT: &str = "bind-shortcut";
/// Action: open the portal shortcut configuration. No parameter.
pub const ACTION_REBIND_SHORTCUT: &str = "rebind-shortcut";
/// Stateful action: shortcut status. State is JSON [`ShortcutStatus`].
pub const ACTION_SHORTCUT_STATUS: &str = "shortcut-status";
/// Stateful action: shortcut runtime state and toggle signals. State is JSON
/// [`ShortcutRuntimeState`].
pub const ACTION_SHORTCUT_STATE: &str = "shortcut-state";
/// Action: bind one target through the GlobalShortcuts portal. Parameter
/// `(sss)`: target (`launcher` or `dashboard`), XDG trigger, display label.
pub const ACTION_SHORTCUT_APPLY_PORTAL: &str = "shortcut-apply-portal";
/// Action: release one portal target. Parameter `s`: target.
pub const ACTION_SHORTCUT_RELEASE_PORTAL: &str = "shortcut-release-portal";
/// Action: grab one target with an X11 key grab. Parameter `(ss)`: target,
/// canonical binding (`Ctrl+Alt+Space`).
pub const ACTION_SHORTCUT_APPLY_X11: &str = "shortcut-apply-x11";
/// Action: release one X11 key grab. Parameter `s`: target.
pub const ACTION_SHORTCUT_RELEASE_X11: &str = "shortcut-release-x11";

/// Dashboard action: show a page. Parameter `s`: page name.
pub const ACTION_OPEN_PAGE: &str = "open-page";
/// Environment variable that names the dashboard page to open at startup.
pub const OPEN_PAGE_ENV: &str = "ITTAI_OPEN_PAGE";

/// Environment variable that overrides the tool index file loaded by the host
/// and the CLI.
pub const INDEX_PATH_ENV: &str = "ITTAI_INDEX_PATH";

/// One tool process launched by the host.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunningTool {
    /// Process id reported by `gio::Subprocess`.
    pub pid: i32,
    /// Tool id from the index.
    pub tool_id: String,
    /// Unix timestamp in seconds of when the host spawned the process.
    pub started_at: u64,
}

/// State published by the host through the `list-running` action.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunningState {
    /// Protocol version.
    pub protocol: u32,
    /// Live tool processes, oldest first.
    pub tools: Vec<RunningTool>,
}

impl Default for RunningState {
    fn default() -> Self {
        Self {
            protocol: IPC_PROTOCOL_VERSION,
            tools: Vec::new(),
        }
    }
}

/// Pair of timestamps and activation token passed to launcher actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherRequest {
    /// Monotonic timestamp in microseconds (`glib::monotonic_time`).
    pub timestamp_us: i64,
    /// Optional activation token for focus stealing prevention.
    pub activation_token: String,
}

impl LauncherRequest {
    /// Build a request with the current monotonic timestamp.
    pub fn now() -> Self {
        Self {
            timestamp_us: glib::monotonic_time(),
            activation_token: activation_token_from_env(),
        }
    }

    /// Convert to the `(xs)` action parameter.
    pub fn to_variant(&self) -> glib::Variant {
        (self.timestamp_us, self.activation_token.as_str()).to_variant()
    }
}

/// Read an activation token from `XDG_ACTIVATION_TOKEN` or
/// `DESKTOP_STARTUP_ID`.
pub fn activation_token_from_env() -> String {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default()
}

/// Shortcut status published by the host.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShortcutStatus {
    /// One of `unavailable`, `idle`, `bound`, `refused`, `error`.
    pub state: String,
    /// Trigger description from the portal or the proposed binding.
    pub trigger: String,
    /// Human-readable detail or error.
    pub message: String,
}

/// Runtime shortcut state and real toggle signals published by the host.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShortcutRuntimeState {
    /// Protocol version.
    pub protocol: u32,
    /// Targets currently bound through the portal session.
    pub portal_bound: Vec<String>,
    /// Targets currently grabbed in the X11 session.
    pub x11_bound: Vec<String>,
    /// Unix milliseconds of the last daemon toggle signal.
    pub last_toggle_unix_ms: u64,
    /// Number of daemon toggle signals since daemon start.
    pub toggle_count: u64,
    /// Unix milliseconds of the last dashboard-open signal.
    pub last_dashboard_unix_ms: u64,
    /// Number of dashboard-open signals since daemon start.
    pub dashboard_count: u64,
    /// Last portal state: idle, binding, bound, refused, error or unavailable.
    pub portal_state: String,
    /// Last portal message.
    pub portal_message: String,
    /// Trigger returned by the portal or requested.
    pub portal_trigger: String,
    /// Last X11 grab message or error.
    #[serde(default)]
    pub x11_message: String,
    /// Autostart result recorded during portal setup.
    #[serde(default)]
    pub autostart: String,
    /// Unix milliseconds when the daemon started.
    pub started_unix_ms: u64,
}

impl Default for ShortcutRuntimeState {
    fn default() -> Self {
        Self {
            protocol: IPC_PROTOCOL_VERSION,
            portal_bound: Vec::new(),
            x11_bound: Vec::new(),
            last_toggle_unix_ms: 0,
            toggle_count: 0,
            last_dashboard_unix_ms: 0,
            dashboard_count: 0,
            portal_state: "idle".into(),
            portal_message: String::new(),
            portal_trigger: String::new(),
            x11_message: String::new(),
            autostart: String::new(),
            started_unix_ms: 0,
        }
    }
}

impl ShortcutStatus {
    /// Initial state for the shortcut action.
    pub fn idle() -> Self {
        Self {
            state: "idle".into(),
            trigger: String::new(),
            message: String::new(),
        }
    }
}

/// Errors from local IPC calls.
#[derive(Debug)]
pub enum IpcError {
    /// The session bus is unavailable.
    NoBus,
    /// A D-Bus call failed. This includes activation failures and unknown
    /// action or parameter errors returned by GApplication.
    Dbus(glib::Error),
    /// JSON state could not be parsed.
    Json(serde_json::Error),
    /// A reply had an unexpected shape or version.
    Protocol(String),
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoBus => write!(f, "session bus is not available"),
            Self::Dbus(error) => write!(f, "D-Bus error: {error}"),
            Self::Json(error) => write!(f, "invalid JSON state: {error}"),
            Self::Protocol(message) => write!(f, "unexpected IPC reply: {message}"),
        }
    }
}

impl std::error::Error for IpcError {}

impl From<glib::Error> for IpcError {
    fn from(error: glib::Error) -> Self {
        Self::Dbus(error)
    }
}

impl From<serde_json::Error> for IpcError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Compute the C-style object path GApplication exports actions at for an
/// application id. Dots become slashes and hyphens become underscores.
pub fn object_path_for(app_id: &str) -> String {
    let mut path = String::with_capacity(app_id.len() + 1);
    for ch in app_id.chars() {
        match ch {
            '.' => path.push('/'),
            '-' => path.push('_'),
            other => path.push(other),
        }
    }
    format!("/{path}")
}

fn session_bus() -> Result<gio::DBusConnection, IpcError> {
    gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>).map_err(|_| IpcError::NoBus)
}

/// Call `org.gtk.Actions.Activate` on an application. GApplication activates
/// the D-Bus service automatically when a matching `.service` file is
/// installed. `param` is the single GAction parameter variant, if the action
/// has a parameter.
pub fn send_action(
    app_id: &str,
    action: &str,
    param: Option<&glib::Variant>,
    timeout_ms: i32,
) -> Result<(), IpcError> {
    let connection = session_bus()?;
    let params: Vec<glib::Variant> = param.into_iter().cloned().collect();
    let platform_data: HashMap<String, glib::Variant> = HashMap::new();
    let arguments = (action, params, platform_data).to_variant();
    let reply_type =
        glib::VariantTy::new("()").map_err(|error| IpcError::Protocol(error.to_string()))?;
    connection.call_sync(
        Some(app_id),
        &object_path_for(app_id),
        ACTIONS_INTERFACE,
        "Activate",
        Some(&arguments),
        Some(reply_type),
        gio::DBusCallFlags::NONE,
        timeout_ms,
        None::<&gio::Cancellable>,
    )?;
    Ok(())
}

/// Read the state of a stateful GAction through `org.gtk.Actions.Describe`.
pub fn describe_state(app_id: &str, action: &str) -> Result<Option<glib::Variant>, IpcError> {
    let connection = session_bus()?;
    let arguments = (action,).to_variant();
    let reply_type =
        glib::VariantTy::new("((bgav))").map_err(|error| IpcError::Protocol(error.to_string()))?;
    let reply = connection.call_sync(
        Some(app_id),
        &object_path_for(app_id),
        ACTIONS_INTERFACE,
        "Describe",
        Some(&arguments),
        Some(reply_type),
        gio::DBusCallFlags::NONE,
        10_000,
        None::<&gio::Cancellable>,
    )?;
    let ((_enabled, _parameter_type, states),): ((bool, String, Vec<glib::Variant>),) = reply
        .get()
        .ok_or_else(|| IpcError::Protocol("Describe reply did not match ((bgav))".into()))?;
    Ok(states.into_iter().next())
}

/// Read the running tools state from the host.
pub fn running_state(app_id: &str) -> Result<RunningState, IpcError> {
    let state = describe_state(app_id, ACTION_LIST_RUNNING)?
        .ok_or_else(|| IpcError::Protocol("list-running action has no state".into()))?;
    let state = unwrap_state(state);
    let json = state
        .str()
        .ok_or_else(|| IpcError::Protocol("list-running state is not a string".into()))?;
    let state: RunningState = serde_json::from_str(json)?;
    if state.protocol != IPC_PROTOCOL_VERSION {
        return Err(IpcError::Protocol(format!(
            "unsupported host protocol version {} (expected {IPC_PROTOCOL_VERSION})",
            state.protocol
        )));
    }
    Ok(state)
}

/// Read the shortcut status state from the host.
pub fn shortcut_status(app_id: &str) -> Result<ShortcutStatus, IpcError> {
    let state = describe_state(app_id, ACTION_SHORTCUT_STATUS)?
        .ok_or_else(|| IpcError::Protocol("shortcut-status action has no state".into()))?;
    let state = unwrap_state(state);
    let json = state
        .str()
        .ok_or_else(|| IpcError::Protocol("shortcut-status state is not a string".into()))?;
    Ok(serde_json::from_str(json)?)
}

/// Read the shortcut runtime state and toggle signals from the host.
pub fn shortcut_runtime_state(app_id: &str) -> Result<ShortcutRuntimeState, IpcError> {
    let state = describe_state(app_id, ACTION_SHORTCUT_STATE)?
        .ok_or_else(|| IpcError::Protocol("shortcut-state action has no state".into()))?;
    let state = unwrap_state(state);
    let json = state
        .str()
        .ok_or_else(|| IpcError::Protocol("shortcut-state state is not a string".into()))?;
    Ok(serde_json::from_str(json)?)
}

/// Ask the session bus whether a name currently has an owner. This does not
/// trigger D-Bus activation.
pub fn name_has_owner(name: &str) -> Result<bool, IpcError> {
    let connection = session_bus()?;
    let arguments = (name,).to_variant();
    let reply_type =
        glib::VariantTy::new("(b)").map_err(|error| IpcError::Protocol(error.to_string()))?;
    let reply = connection.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&arguments),
        Some(reply_type),
        gio::DBusCallFlags::NONE,
        2_000,
        None::<&gio::Cancellable>,
    )?;
    let (owned,): (bool,) = reply
        .get()
        .ok_or_else(|| IpcError::Protocol("NameHasOwner reply did not match (b)".into()))?;
    Ok(owned)
}

/// Serialize a launcher action request for tests and callers.
pub fn launcher_param(timestamp_us: i64, activation_token: &str) -> glib::Variant {
    (timestamp_us, activation_token).to_variant()
}

/// Serialize a launch-tool request for `(sas)`.
pub fn launch_tool_param(tool_id: &str, files: &[String]) -> glib::Variant {
    let file_refs: Vec<&str> = files.iter().map(String::as_str).collect();
    (tool_id, file_refs).to_variant()
}

/// Serialize a launch-quick-action request for `(ssas)`.
pub fn launch_quick_action_param(
    tool_id: &str,
    action_id: &str,
    files: &[String],
) -> glib::Variant {
    let file_refs: Vec<&str> = files.iter().map(String::as_str).collect();
    (tool_id, action_id, file_refs).to_variant()
}

/// Serialize the shortcut status state.
pub fn shortcut_status_variant(status: &ShortcutStatus) -> glib::Variant {
    let text = serde_json::to_string(status).unwrap_or_else(|_| "{}".into());
    text.to_variant()
}

/// Serialize the shortcut runtime state.
pub fn shortcut_runtime_state_variant(state: &ShortcutRuntimeState) -> glib::Variant {
    let text = serde_json::to_string(state).unwrap_or_else(|_| "{}".into());
    text.to_variant()
}

/// Serialize the running tools state.
pub fn running_state_variant(state: &RunningState) -> glib::Variant {
    let text = serde_json::to_string(state).unwrap_or_else(|_| "{}".into());
    text.to_variant()
}

/// Open or focus the dashboard, optionally on `page`. When the dashboard is
/// not running, spawn it with `ITTAI_OPEN_PAGE`; when it is running, send the
/// `open-page` action. The process is left running independently.
pub fn open_dashboard(page: &str) -> Result<(), String> {
    let page = if page.is_empty() { "home" } else { page };
    if name_has_owner(APP_ID_DASHBOARD).unwrap_or(false) {
        return send_action(
            APP_ID_DASHBOARD,
            ACTION_OPEN_PAGE,
            Some(&page.to_variant()),
            5_000,
        )
        .map_err(|error| error.to_string());
    }
    let program = dashboard_binary();
    let mut child = std::process::Command::new(&program)
        .env(OPEN_PAGE_ENV, page)
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", program.display()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn dashboard_binary() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("ittai-dashboard");
        if sibling.is_file() {
            return sibling;
        }
    }
    std::path::PathBuf::from("ittai-dashboard")
}

/// Unwrap a state variant returned by `Describe` when GApplication wraps the
/// state in an extra variant layer.
pub fn unwrap_state(state: glib::Variant) -> glib::Variant {
    if state.is_type(glib::VariantTy::VARIANT) {
        state.get::<glib::Variant>().unwrap_or(state)
    } else {
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_paths_replace_dots_and_hyphens() {
        assert_eq!(object_path_for(APP_ID_HOST), HOST_OBJECT_PATH);
        assert_eq!(
            object_path_for(APP_ID_DASHBOARD),
            "/io/github/abhijeet_rai/Ittai"
        );
        assert_eq!(
            object_path_for(APP_ID_LAUNCHER),
            "/io/github/abhijeet_rai/Ittai/Launcher"
        );
    }

    #[test]
    fn running_state_roundtrips_and_has_version() {
        let state = RunningState {
            protocol: IPC_PROTOCOL_VERSION,
            tools: vec![RunningTool {
                pid: 42,
                tool_id: "about".into(),
                started_at: 1_700_000_000,
            }],
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("\"protocol\":1"));
        let back: RunningState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
    }

    #[test]
    fn launcher_param_has_timestamp_and_token() {
        let variant = launcher_param(123, "token-a");
        assert!(variant.is_type(glib::VariantTy::new("(xs)").as_ref().unwrap()));
        let (timestamp, token): (i64, String) = variant.get().unwrap();
        assert_eq!(timestamp, 123);
        assert_eq!(token, "token-a");
    }

    #[test]
    fn launch_params_match_action_signatures() {
        let param = launch_tool_param("about", &["/tmp/a b".into()]);
        assert!(param.is_type(glib::VariantTy::new("(sas)").as_ref().unwrap()));
        let (id, files): (String, Vec<String>) = param.get().unwrap();
        assert_eq!(id, "about");
        assert_eq!(files, vec!["/tmp/a b"]);

        let param = launch_quick_action_param("pdf-merge", "join", &[]);
        assert!(param.is_type(glib::VariantTy::new("(ssas)").as_ref().unwrap()));
    }

    #[test]
    fn shortcut_status_serializes_cleanly() {
        let status = ShortcutStatus {
            state: "bound".into(),
            trigger: "CTRL+ALT+space".into(),
            message: "Bound".into(),
        };
        let variant = shortcut_status_variant(&status);
        let text = variant.str().unwrap();
        let back: ShortcutStatus = serde_json::from_str(text).unwrap();
        assert_eq!(back, status);
    }

    #[test]
    fn shortcut_runtime_state_roundtrips() {
        let state = ShortcutRuntimeState {
            protocol: IPC_PROTOCOL_VERSION,
            portal_bound: vec!["launcher".into()],
            x11_bound: Vec::new(),
            last_toggle_unix_ms: 1234,
            toggle_count: 2,
            last_dashboard_unix_ms: 0,
            dashboard_count: 0,
            portal_state: "bound".into(),
            portal_message: "Bound".into(),
            portal_trigger: "CTRL+ALT+space".into(),
            x11_message: String::new(),
            autostart: String::new(),
            started_unix_ms: 1000,
        };
        let variant = shortcut_runtime_state_variant(&state);
        let text = variant.str().unwrap();
        let back: ShortcutRuntimeState = serde_json::from_str(text).unwrap();
        assert_eq!(back, state);
    }
}
