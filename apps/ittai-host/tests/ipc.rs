//! IPC integration tests on a private D-Bus session bus.
//!
//! The parent test creates a temporary environment and service file, then
//! re-runs this test binary inside `dbus-run-session` so the host is reached
//! through real D-Bus activation.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use glib::variant::ToVariant;
use ittai_ipc::{
    ACTION_LAUNCH_TOOL, ACTION_QUIT, ACTION_RELOAD_INDEX, APP_ID_DASHBOARD, APP_ID_HOST,
    RunningState, launch_tool_param, name_has_owner, running_state, send_action,
};

fn temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("ittai-ipc-it-{}", std::process::id()))
}

fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut condition: F) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if condition() {
            return true;
        }
        thread::sleep(Duration::from_millis(25));
    }
    condition()
}

fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn index_json(entries: &[(&str, &Path)]) -> String {
    let tools: Vec<serde_json::Value> = entries
        .iter()
        .map(|(id, script)| {
            serde_json::json!({
                "id": id,
                "name": format!("Tool {id}"),
                "short_description": format!("Test tool {id}"),
                "long_description": "",
                "category": "system",
                "keywords": ["test"],
                "icon": "star",
                "launch": {
                    "binary": script.display().to_string(),
                    "args": []
                },
                "file_types": [],
                "quick_actions": [],
                "capabilities": {"portals": [], "binaries": []},
                "single_instance": false,
                "origin": "builtin"
            })
        })
        .collect();
    serde_json::to_string(&serde_json::json!({"version": 1, "tools": tools})).unwrap()
}

fn is_alive(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn host_process_id() -> Option<u32> {
    let connection = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>).ok()?;
    let arguments = (APP_ID_HOST,).to_variant();
    let reply_type = glib::VariantTy::new("(u)").ok()?;
    let reply = connection
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            Some(&arguments),
            Some(reply_type),
            gio::DBusCallFlags::NONE,
            2_000,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    let (pid,): (u32,) = reply.get()?;
    Some(pid)
}

#[test]
fn ipc_actions_on_private_bus() {
    if std::env::var("ITTAI_IPC_TEST_CHILD").is_err() {
        run_parent();
        return;
    }
    run_child();
}

fn run_parent() {
    let root = temp_root();
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::create_dir_all(root.join("share/dbus-1/services")).unwrap();
    fs::create_dir_all(root.join("config")).unwrap();
    fs::create_dir_all(root.join("data")).unwrap();
    fs::create_dir_all(root.join("state")).unwrap();

    let sleepy = root.join("bin/sleepy");
    write_script(
        &sleepy,
        &format!("echo $$ > {}\nsleep 30", root.join("sleepy.pid").display()),
    );
    let sleepy2 = root.join("bin/sleepy2");
    write_script(
        &sleepy2,
        &format!("echo $$ > {}\nsleep 30", root.join("sleepy2.pid").display()),
    );
    let quick = root.join("bin/quick");
    write_script(&quick, "exit 0");

    let index_path = root.join("index.json");
    fs::write(
        &index_path,
        index_json(&[("sleepy", &sleepy), ("quick", &quick)]),
    )
    .unwrap();
    let index_v2 = root.join("index-v2.json");
    fs::write(
        &index_v2,
        index_json(&[("sleepy", &sleepy), ("quick", &quick), ("second", &sleepy2)]),
    )
    .unwrap();

    let host_bin = PathBuf::from(env!("CARGO_BIN_EXE_ittai-host"));
    let service = format!(
        "[D-BUS Service]\nName={APP_ID_HOST}\nExec={} --gapplication-service\n",
        host_bin.display()
    );
    fs::write(
        root.join("share/dbus-1/services/io.github.abhijeet-rai.Ittai.Host.service"),
        service,
    )
    .unwrap();

    let exe = std::env::current_exe().unwrap();
    let status = Command::new("dbus-run-session")
        .arg("--")
        .arg(&exe)
        .args(["--exact", "ipc_actions_on_private_bus", "--nocapture"])
        .env("ITTAI_IPC_TEST_CHILD", "1")
        .env("ITTAI_IPC_TEST_ROOT", &root)
        .env("ITTAI_IPC_INDEX_V2", &index_v2)
        .env("ITTAI_INDEX_PATH", &index_path)
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env(
            "XDG_DATA_DIRS",
            format!(
                "{}:/usr/local/share:/usr/share",
                root.join("share").display()
            ),
        )
        .env("ITTAI_LOG", "info")
        .status()
        .expect("dbus-run-session must start");
    let cleanup = fs::read_to_string(root.join("pids-to-kill")).unwrap_or_default();
    for line in cleanup.lines() {
        if let Ok(pid) = line.trim().parse::<i32>() {
            let _ = Command::new("kill").arg(pid.to_string()).status();
        }
    }
    let _ = fs::remove_dir_all(&root);
    assert!(status.success(), "private-bus IPC test failed");
}

fn run_child() {
    let root = PathBuf::from(std::env::var("ITTAI_IPC_TEST_ROOT").unwrap());
    let index_v2 = PathBuf::from(std::env::var("ITTAI_IPC_INDEX_V2").unwrap());
    let sleepy_pid_file = root.join("sleepy.pid");
    let sleepy2_pid_file = root.join("sleepy2.pid");

    assert!(!name_has_owner(APP_ID_HOST).unwrap());

    // Launch-tool activates the host through the service file and spawns the
    // tool in a separate process.
    send_action(
        APP_ID_HOST,
        ACTION_LAUNCH_TOOL,
        Some(&launch_tool_param("sleepy", &[])),
        5_000,
    )
    .expect("launch-tool action");
    assert!(
        wait_until(Duration::from_secs(5), || name_has_owner(APP_ID_HOST)
            .unwrap_or(false)),
        "host was not activated on the private bus"
    );
    let state = wait_until_state(|state| state.tools.iter().any(|tool| tool.tool_id == "sleepy"))
        .expect("sleepy tool did not appear in list-running");
    assert_eq!(state.protocol, 1);
    assert!(!name_has_owner(APP_ID_DASHBOARD).unwrap());

    assert!(wait_until(Duration::from_secs(3), || sleepy_pid_file.exists()));
    let sleepy_pid: i32 = fs::read_to_string(&sleepy_pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let tracked = state
        .tools
        .iter()
        .find(|tool| tool.tool_id == "sleepy")
        .unwrap();
    assert_eq!(tracked.pid, sleepy_pid);
    assert!(tracked.started_at > 0);
    assert!(is_alive(sleepy_pid), "tool process should be alive");
    let host_pid = host_process_id().expect("host pid");
    assert_ne!(
        host_pid, sleepy_pid as u32,
        "tool must not be the host process"
    );
    fs::write(root.join("pids-to-kill"), format!("{sleepy_pid}\n")).unwrap();

    // Reload-index picks up an added tool.
    let _ = send_action(APP_ID_HOST, ACTION_RELOAD_INDEX, None, 5_000);
    // The host reads ITTAI_INDEX_PATH; replace that file with v2 and reload.
    let index_path = PathBuf::from(std::env::var("ITTAI_INDEX_PATH").unwrap());
    fs::copy(&index_v2, &index_path).unwrap();
    send_action(APP_ID_HOST, ACTION_RELOAD_INDEX, None, 5_000).expect("reload-index");
    send_action(
        APP_ID_HOST,
        ACTION_LAUNCH_TOOL,
        Some(&launch_tool_param("second", &[])),
        5_000,
    )
    .expect("launch second");
    let state = wait_until_state(|state| {
        state.tools.iter().any(|tool| tool.tool_id == "sleepy")
            && state.tools.iter().any(|tool| tool.tool_id == "second")
    })
    .expect("second tool did not appear after reload-index");
    assert_eq!(state.tools.len(), 2);
    assert!(wait_until(Duration::from_secs(3), || sleepy2_pid_file.exists()));
    let sleepy2_pid: i32 = fs::read_to_string(&sleepy2_pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    fs::write(
        root.join("pids-to-kill"),
        format!("{sleepy_pid}\n{sleepy2_pid}\n"),
    )
    .unwrap();

    // A short-lived tool is reaped and removed from the running list.
    send_action(
        APP_ID_HOST,
        ACTION_LAUNCH_TOOL,
        Some(&launch_tool_param("quick", &[])),
        5_000,
    )
    .expect("launch quick");
    assert!(
        wait_until(Duration::from_secs(5), || {
            running_state(APP_ID_HOST)
                .map(|state| state.tools.iter().all(|tool| tool.tool_id != "quick"))
                .unwrap_or(false)
        }),
        "quick tool was not reaped"
    );

    // Quit stops the host but does not kill open tools.
    send_action(APP_ID_HOST, ACTION_QUIT, None, 5_000).expect("quit action");
    assert!(
        wait_until(Duration::from_secs(5), || {
            !name_has_owner(APP_ID_HOST).unwrap_or(true)
        }),
        "host did not quit"
    );
    assert!(
        is_alive(sleepy_pid),
        "quitting the host must not kill tools"
    );
    assert!(
        is_alive(sleepy2_pid),
        "quitting the host must not kill tools"
    );
}

fn wait_until_state<F: FnMut(&RunningState) -> bool>(mut condition: F) -> Option<RunningState> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Ok(state) = running_state(APP_ID_HOST)
            && condition(&state)
        {
            return Some(state);
        }
        thread::sleep(Duration::from_millis(25));
    }
    None
}
