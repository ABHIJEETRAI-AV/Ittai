# IPC contract

Protocol version: `1` (see `IPC_PROTOCOL_VERSION` in `crates/ittai-ipc/src/lib.rs`).
Bump the version when an action name, parameter signature or state shape
changes in a breaking way.

Ittai uses D-Bus through `GApplication` and its exported `org.gtk.Actions`
interface. There is no separate IPC socket or extra IPC library. The CLI links
only `glib`/`gio`; it never loads GTK.

## Application IDs and object paths

| Component | Application ID | Actions object path |
|---|---|---|
| Dashboard | `io.github.abhijeet-rai.Ittai` | `/io/github/abhijeet_rai/Ittai` |
| Background host | `io.github.abhijeet-rai.Ittai.Host` | `/io/github/abhijeet_rai/Ittai/Host` |
| Spawned launcher | `io.github.abhijeet-rai.Ittai.Launcher` | `/io/github/abhijeet_rai/Ittai/Launcher` |
| Shortcut setup window | `io.github.abhijeet-rai.Ittai.Shortcut` | `/io/github/abhijeet_rai/Ittai/Shortcut` |
| Tools (reserved) | `io.github.abhijeet-rai.Ittai.Tools.<Pack>.<Tool>` | derived the same way |

The IDs use reverse-DNS under `io.github.abhijeet-rai.Ittai`. A GApplication
exports actions at the application ID converted to an object path: each `.`
becomes `/` and each `-` becomes `_`, with a leading `/`.

Actions are called with `org.gtk.Actions.Activate(s action, av parameters,
a{sv} platform_data)`. Read a stateful action with `org.gtk.Actions.Describe(s
action)`; the reply contains the action state in the `av` state list. The
reference helpers in `ittai-ipc` (`send_action`, `describe_state`,
`running_state`, `shortcut_status`) implement these calls.

The host is single-instance (`gio::Application`). It starts on demand through
D-Bus activation of `io.github.abhijeet-rai.Ittai.Host`. It does not initialize
GTK at startup; GTK starts only when a resident launcher window is needed.

## Host actions

| Action | Parameter | Result and notes |
|---|---|---|
| `toggle-launcher` | `(xs)` timestamp in microseconds, activation token | Shows the launcher, or hides it when visible. Missing/unparseable parameter falls back to the current monotonic time and an empty token. |
| `show-launcher` | `(xs)` timestamp, activation token | Shows the launcher. If a spawned launcher is already open, asks it to present again. |
| `hide-launcher` | none | Hides the resident launcher or asks the spawned launcher to dismiss. |
| `open-dashboard` | `s` page name or empty | Sends `open-page` to a running dashboard. If the dashboard is not running, starts `ittai-dashboard` with `ITTAI_OPEN_PAGE=<page>`. Empty means `home`. |
| `launch-tool` | `(sas)` tool id, file paths | Spawns the tool as a separate process through `gio::Subprocess`, tracks it, reaps it and updates frecency in a worker thread after spawn. Unknown ids and spawn errors are logged; the action reply is still empty. |
| `launch-quick-action` | `(ssas)` tool id, quick action id, file paths | Same as `launch-tool`, with the quick action arguments appended before file paths. |
| `list-running` | stateful, no parameter | State is JSON `RunningState`: `{ "protocol": 1, "tools": [{ "pid", "tool_id", "started_at" }] }`. Live tools only, oldest first. Read it with `Describe`. |
| `reload-index` | none | Reloads the tool index (`ITTAI_INDEX_PATH` when set, else the embedded index) and usage data. |
| `quit` | none | Quits the host gracefully. Open tool processes and a spawned launcher are not killed. |
| `bind-shortcut` | none | Re-applies stored portal and X11 shortcuts from settings and ensures autostart. Kept for compatibility. |
| `rebind-shortcut` | none | Same as `bind-shortcut`. |
| `shortcut-status` | stateful, no parameter | Legacy JSON `ShortcutStatus`: `{ "state", "trigger", "message" }` for the portal state. |
| `shortcut-state` | stateful, no parameter | State is JSON `ShortcutRuntimeState`: `{ "protocol", "portal_bound", "x11_bound", "last_toggle_unix_ms", "toggle_count", "last_dashboard_unix_ms", "dashboard_count", "portal_state", "portal_message", "portal_trigger", "x11_message", "autostart", "started_unix_ms" }`. `portal_bound` and `x11_bound` list `launcher` or `dashboard`. The setup window uses `toggle_count` and `dashboard_count` to verify a real signal. |
| `shortcut-apply-portal` | `(sss)` target, portal trigger, display binding | Adds or replaces the target in the portal desired set, ensures autostart and binds through the GlobalShortcuts portal. Result is in `shortcut-state` (`binding`, `bound`, `refused`, `unavailable`, `error`). |
| `shortcut-release-portal` | `s` target | Removes the target from the portal desired set and rebinds the rest. |
| `shortcut-apply-x11` | `(ss)` target, display binding | Adds the target to the X11 grab set and grabs keys in the daemon. Errors go to `x11_message`. |
| `shortcut-release-x11` | `s` target | Removes the target and regrabs the rest. |

The launcher timestamp comes from `CLOCK_MONOTONIC` through
`glib::monotonic_time()` and is sent by `ittai toggle`/`ittai launcher`. The
activation token comes from `XDG_ACTIVATION_TOKEN` or `DESKTOP_STARTUP_ID`
when set; the launcher sets it as its startup id to help focus stealing
prevention. The launcher logs `launcher latency_us=<microseconds> ...` on the
first focused input after a show.

Tool processes are tracked as `(pid, tool id, start time)`. On `quit` or
SIGTERM/SIGINT the host stops; it does not kill tools. Reaped tools disappear
from `list-running`.

## Dashboard action

The dashboard exports one additional action on
`io.github.abhijeet-rai.Ittai`:

| Action | Parameter | Result and notes |
|---|---|---|
| `open-page` | `s` page name (`home`, `all-tools`, `plugin-store`, `installed-plugins`, `favorites`, `recent`, `settings`) | Presents the existing window and selects the page. Unknown names select `home`. |

At startup the dashboard also reads `ITTAI_OPEN_PAGE`. `ittai dashboard [page]`
uses the action when the name is owned and starts the binary otherwise.

## Launcher actions

The spawned launcher (`io.github.abhijeet-rai.Ittai.Launcher`) exports:

| Action | Parameter | Result and notes |
|---|---|---|
| `show-launcher` | `(xs)` timestamp, activation token | Presents the existing spawned window and logs latency when focused. |
| `hide-launcher` | none | Dismisses the window; the spawned launcher exits. |

## Error behavior

- A missing or unreachable session bus gives `IpcError::NoBus`.
- Without the host service file, calling the host name fails with a D-Bus
  activation error (`ServiceUnknown` or a failed start). The CLI prints the
  error and points to this document; exit code is 1.
- A wrong action parameter signature is rejected by GApplication with a D-Bus
  `InvalidArgs` error.
- `launch-tool` and `launch-quick-action` validate the id and quick action in
  the host and log ignored launches. The CLI validates `ittai launch <id>`
  against the index before the call and exits 2 for an unknown id.
- `list-running` and `shortcut-status` JSON state carries `protocol` (running
  state only). A mismatch returns a protocol error and is not treated as an
  empty list.
- CLI usage errors exit 2; host or D-Bus failures exit 1; success exits 0.

## Service file and unpackaged setup

Install the D-Bus activation file:

```ini
# packaging/io.github.abhijeet-rai.Ittai.Host.service
[D-BUS Service]
Name=io.github.abhijeet-rai.Ittai.Host
Exec=/usr/bin/ittai-host --gapplication-service
```

Packaged installs put it in `/usr/share/dbus-1/services/` and binaries in
`/usr/bin/`. For an unpackaged build, point `Exec` at the built binaries:

```sh
mkdir -p ~/.local/share/dbus-1/services
sed "s|/usr/bin/ittai-host|$PWD/target/release/ittai-host|" \
  packaging/io.github.abhijeet-rai.Ittai.Host.service \
  > ~/.local/share/dbus-1/services/io.github.abhijeet-rai.Ittai.Host.service
```

Keep `ittai`, `ittai-host`, `ittai-launcher`, `ittai-dashboard` and
`ittai-tools-core` in the same directory (or on `PATH`): the host finds sibling
binaries first and falls back to `PATH`.

Check the host from a session bus:

```sh
ittai --version
ittai toggle
ittai ps
ittai quit
```

For an isolated test bus use `dbus-run-session -- sh -c '...'` with
`XDG_DATA_DIRS` including a temporary directory that holds `dbus-1/services/`.

`ittai search <query>` and `ittai list` read the index directly and do not start
the host. `ittai doctor` reports portals, compositor, clipboard options and
external tools.

## Related settings

`settings.toml` (in `$XDG_CONFIG_HOME/ittai/`) has:

```toml
[dashboard]
close_behavior = "quit"   # quit (default) or hide

[shortcut.launcher]
method = "gnome"
binding = "Super+K"
entry_id = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai-toggle/"
verified = true

[shortcut.dashboard]
method = ""
binding = ""
entry_id = ""
verified = false
```

`method` is one of `portal`, `gnome`, `cinnamon`, `mate`, `kde`, `xfce`, `x11`,
`sway`, `hyprland` or `i3`. `entry_id` is the created entry id or path.

Changing `launcher.mode` in Settings > General takes effect on the next host
start; `ittai quit` then `ittai toggle` starts the host with the new mode.
`dashboard.close_behavior = "hide"` hides the window on close and keeps the
dashboard process alive so `ittai dashboard` presents it again.

## Test coverage

`apps/ittai-host/tests/ipc.rs` runs on a private bus through
`dbus-run-session`. It covers host activation, action calls, launching a fake
tool as a separate process, `list-running` state, reaping after the tool
exits, index reload, and `quit` leaving the tool alive.

Shortcut setup, the real toggle signal check, GNOME native binding, autostart
acceptance and removal were tested on the GNOME Wayland session; see
`docs/shortcuts.md`. GlobalShortcuts portal bind completion was not reached
within 20 seconds there, and KDE, XFCE, Cinnamon, MATE, Sway, Hyprland and i3
are unit-tested only. These are noted in `PROJECT_HANDOFF/STATE.md`.

> Note (reset session): the host, launcher, dashboard and CLI are now one
> binary `ittai`. Start the daemon with `ittai daemon`; the service file runs
> `/usr/bin/ittai daemon`. Launcher and dashboard app IDs and D-Bus action
> names are unchanged. Tools start as `ittai tool <id>` children and never
> start the daemon or dashboard.
