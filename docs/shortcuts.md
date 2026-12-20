# Global shortcuts

ittai has two shortcuts:

- Launcher: shows or hides the search bar. Command: `ittai toggle`.
- Open dashboard: opens the ittai dashboard. Command: `ittai toggle-dashboard`.

`ittai toggle` also toggles the launcher from the terminal.

## Setup window

Run `ittai shortcut-window` (launcher) or `ittai shortcut-window --target dashboard`.
The dashboard opens the same window from Settings > Shortcuts, and the daemon
opens it on start when the launcher shortcut is missing or not verified.

The window shows:

1. **Pick your shortcut.** Press the keys in the capture button. The window
   accepts combinations with Ctrl, Alt, Super or Shift. It rejects bare keys
   and Shift-only combinations. Modifier keys show the keys held so far.
2. **Conflicts and warnings.** The window reads existing bindings for the
   detected desktop (GNOME media-keys, custom shortcuts and window manager;
   KDE `kglobalshortcutsrc`; XFCE xfconf; Sway, Hyprland and i3 config files).
   It names the conflicting action. It also warns that Ctrl+K is used by
   browsers, Slack and editors. Ctrl+K stays available.
3. **Suggestion chips.** Four free combinations from Ctrl+Alt+Space, Super+K,
   Ctrl+Space and Alt+Space are offered. Click one or use your own keys.
4. **Set shortcut.** One button starts setup with the best available method.
5. **Press your shortcut now.** The window waits up to 20 seconds for the
   ittai daemon to record a real toggle signal. Success appears only on a
   real signal. On timeout the window cleans up that method and tries the next
   method automatically.
6. **Manual steps.** If every automatic method fails, the window shows the
   exact steps with Copy buttons. The Skip button closes the window until the
   next start. There is no "never ask again" option.

When the shortcut is verified, the window says "Shortcut is set." and stores
the method, binding, created entry id and `verified = true` in
`$XDG_CONFIG_HOME/ittai/settings.toml`.

## Method order

The window tries these methods in order:

1. **GlobalShortcuts portal** (`portal`): used when the desktop exposes
   `org.freedesktop.portal.GlobalShortcuts`. Setup also asks the Background
   portal for autostart, and writes an XDG autostart file when the portal
   refuses or is unavailable. The window explains in one sentence that the
   portal shortcut works while ittai runs in the background. The portal session
   lives in the daemon.
2. **Native keybinding**: GNOME custom keybinding, Cinnamon custom keybinding,
   MATE custom keybinding, KDE Plasma command shortcut (`ittai-toggle.desktop`
   or `ittai-dashboard.desktop` plus `kglobalshortcutsrc`), or XFCE xfconf
   property `/commands/custom/<Primary><Alt>key`.
3. **X11 key grab**: in an X11 session the daemon grabs the keys with X11
   (`x11rb`) and polls for key presses.
4. **Compositor config line**: Sway, Hyprland and i3. The window shows the
   exact line. "Add it for me" asks for explicit confirmation, makes a
   timestamped backup `.bak-YYYYMMDD-HHMMSS`, adds a marked block, and reloads
   the compositor. The line can also be copied and added by hand.

Each writer touches only the entry ittai created. It never edits, removes or
reorders other bindings. The daemon records `toggle_count` and
`dashboard_count` with timestamps and exposes them in the `shortcut-state`
D-Bus action. The setup window verifies a new binding only when the matching
counter increases.

## Settings > Shortcuts

Settings > Shortcuts has two rows:

- **Launcher shortcut**: "Shows or hides the search bar over any window."
- **Open dashboard**: "Opens the ittai dashboard window."

Each row shows the current binding, method and verified state, with Change,
Test and Remove buttons. Change opens the setup window for that target. Test
opens the window in test mode: it waits up to 20 seconds for a real signal
without changing settings. Remove removes the created entry (or releases the
portal session or X11 grab) and clears the stored binding.

The command line has the same status and removal:

```sh
ittai shortcut status
ittai shortcut remove [--target launcher|dashboard]
```

## Self-healing

On daemon start and dashboard start, ittai checks the stored binding:

- Native and config-file methods: the entry must still exist and match the
  stored binding.
- Portal and X11 methods: the daemon runtime state must list the target as
  bound.

If the entry or binding is missing, or `verified` is false, ittai clears the
verified flag and opens the setup window again. A verified launcher shortcut
is never shown again while it still works. `shortcut_state` has a unit test
that removes a Sway line behind ittai's back and checks that the missing
binding is detected and `verified` is cleared; another test checks portal and
X11 runtime state. The daemon opened `ittai shortcut-window --auto` on first
start in the live run below because no shortcut was stored yet.

## Desktop coverage on this machine

Machine: Ubuntu, GNOME session on Wayland (`XDG_SESSION_TYPE=wayland`,
`XDG_CURRENT_DESKTOP=ubuntu:GNOME`), 2026-12-20.

| Desktop | Setup method | Live test status | Automated tests |
|---|---|---|---|
| GNOME (Wayland) | portal, then GNOME custom shortcut | Native GNOME custom shortcut tested live: applied, verified by a real signal, toggled, removed. Portal bind was attempted and autostart was accepted by the Background portal; portal bind did not reach `bound` within 20 seconds and fell back. | GNOME writer/remove byte-identical with keyfile backend; conflict parser fixtures; portal/X11 runtime state units |
| GNOME (X11) | portal, GNOME custom shortcut, X11 grab | Not tested live (no X11 GNOME session here). | Same units as GNOME; X11 grab keysym mapping units |
| KDE Plasma | portal, KDE command shortcut, X11 grab | Not tested live (KDE not installed). | KDE file roundtrip and byte-identical remove; conflict parser fixture |
| XFCE | portal, xfconf property, X11 grab | Not tested live (XFCE not installed). | Fake `xfconf-query` apply, conflict and byte-identical remove |
| Cinnamon | portal, Cinnamon custom keybinding | Not tested live (Cinnamon not installed). | Fake `gsettings` apply and remove |
| MATE | portal, MATE keybinding | Not tested live (MATE not installed). | Fake `gsettings` apply and remove; dconf dump conflict fixture |
| Sway | portal, config line | Not tested live (Sway not installed). | Backup, apply, self-heal and byte-identical remove; conflict fixture |
| Hyprland | portal, config line | Not tested live (Hyprland not installed). | Backup and byte-identical remove; conflict fixture |
| i3 | config line | Not tested live (i3 not installed). | Backup and byte-identical remove; conflict fixture |
| Generic X11 | X11 key grab | Not tested on a live X11 desktop. | Keysym mapping unit; daemon grab code compiled |

## Evidence from the live GNOME Wayland run

Tools and data: debug binary `target/debug/ittai`, temporary
`XDG_CONFIG_HOME`/`XDG_DATA_HOME`/`XDG_STATE_HOME` under
`/tmp/ittai-evidence`, session bus of the logged-in GNOME session, daemon log
with `ITTAI_LOG=debug`.

What happened:

1. The daemon started and opened `ittai shortcut-window --auto` because the
   launcher shortcut was not set.
2. Super+K was selected in the setup window and "Set shortcut" was clicked.
   Log:
   ```
   shortcut portal state=binding trigger=Super+K
   shortcut autostart Background portal accepted autostart.
   ```
   The portal did not become `bound` within 20 seconds. The window released
   the portal attempt (`shortcut portal state=idle trigger=`), then applied the
   GNOME custom shortcut (fallback) and received a real signal:
   ```
   shortcut signal toggle
   spawned launcher pid=52360 timestamp_us=7869685222
   launcher latency_us=184793 mode=daemon renderer=default focused=true active=false
   ```
3. Settings after verification:
   ```toml
   [shortcut.launcher]
   method = "gnome"
   binding = "Super+K"
   entry_id = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai-toggle/"
   verified = true
   ```
   `ittai shortcut status` printed:
   ```
   Launcher: Super+K method=GNOME custom shortcut entry=/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai-toggle/ verified=true
   Dashboard: not set
   ```
   The GNOME settings contained only the ittai entry with binding `<Super>k`,
   command `<worktree>/target/debug/ittai toggle`, name `ittai`.
4. Toggle test with `ittai toggle` and the launcher shown: the daemon logged
   `shortcut signal toggle` and `launcher latency_us=185344` (185 ms from
   signal to focused launcher input). Across the run, real signals logged
   launcher latency between 181 ms and 199 ms for six runs, with one longer
   run at 260 ms. `ittai ps` listed the running tool (`calculator`, PID 53866)
   while the launcher had started it.
5. Removal: with the normal user config environment,
   `ittai shortcut remove --target launcher` printed
   `Removed the ittai launcher shortcut.` and GNOME settings went back to
   `@as []` with all child keys reset to empty defaults; `settings.toml`
   cleared the binding. Note: running the binary with a temporary
   `XDG_CONFIG_HOME` splits dconf reads and writes in this environment
   (reads come from the temporary path, writes reach the session dconf
   service), so the removal check used the normal environment with a backup
   and restore of `~/.config/ittai/settings.toml`. Unit tests cover the
   byte-identical keyfile path.

The global keypress was not sent by an automation tool in this run (no
xdotool/ydotool and XTEST cannot reach the Wayland compositor). The real
signal lines above came from pressing the shortcut while the setup flow was
running. To repeat the check by hand:

1. Run `ittai daemon` in one terminal.
2. Run `ittai shortcut-window` in another terminal.
3. Press `Super+K`, then click **Set shortcut**.
4. When the window shows **Press your shortcut now.**, click another app
   window so it has focus.
5. Press `Super+K`.
6. The window must show **Shortcut is set.** and the search bar must open.
7. Run `ittai ps` to see a tool started from the launcher.
8. Run `ittai shortcut remove --target launcher` and check `gsettings get
   org.gnome.settings-daemon.plugins.media-keys custom-keybindings` returns
   `@as []`.

For KDE, XFCE, Cinnamon, MATE, Sway, Hyprland and i3, run the same numbered
test on that desktop; these methods are not tested on a live session here.
