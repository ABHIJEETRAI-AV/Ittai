# Launcher shortcut and autostart

The proposed shortcut is `Ctrl+Alt+Space`. `ittai toggle` shows the launcher
or hides it when visible. The same command works from any desktop keybinding.

## Portal binding (preferred)

When the desktop exports the GlobalShortcuts portal, open Settings > General
in the dashboard and use **Bind shortcut**. The host proposes
`CTRL+ALT+space` through the portal. The desktop may show a confirmation
dialog or let the user change the keys. The real result is shown in Settings:
`idle`, `binding`, `bound`, `refused`, `unavailable` or `error`, with the
trigger and message returned by the portal.

Use **Change binding** to open the portal shortcut configuration and **Refresh
status** to read the host state again. The keybinding event goes to the host
over the portal session and toggles the launcher.

If the GlobalShortcuts portal is not available, Settings > General shows a
capability notice with steps for the detected desktop. Use one of the manual
bindings below.

## Manual keybinding steps

Replace `ittai` with the full path (for example
`"$HOME/DEV/Ittai/target/release/ittai"`) when the binary is not on `PATH`.

### GNOME

GNOME Settings > Keyboard > View and Customize Shortcuts > Custom Shortcuts >
Add Custom Shortcut:

- Name: `ittai`
- Command: `ittai toggle`
- Shortcut: press `Ctrl+Alt+Space`

Or run these commands:

```sh
gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings \
  "['/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai/']"
dconf write /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai/name "'ittai'"
dconf write /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai/command "'ittai toggle'"
dconf write /org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai/binding "'<Control><Alt>space'"
```

If existing custom keybindings are already configured, keep their paths in the
`custom-keybindings` list and add the `ittai` path.

### KDE Plasma

System Settings > Keyboard > Shortcuts > Add New > Command or Script:

- Name: `ittai`
- Command: `ittai toggle`
- Trigger: press `Ctrl+Alt+Space`

Apply the change. KDE may warn when another shortcut uses the same keys; pick
a free combination or replace the old one.

### Sway

Add to `~/.config/sway/config`:

```
bindsym Ctrl+Alt+space exec ittai toggle
```

Then reload Sway with `swaymsg reload`.

### Hyprland

Add to `~/.config/hypr/hyprland.conf`:

```
bind = CTRL ALT, space, exec, ittai toggle
```

Then reload with `hyprctl reload`.

### i3

Add to `~/.config/i3/config`:

```
bindsym Ctrl+Alt+space exec --no-startup-id ittai toggle
```

Then reload with `i3-msg reload`.

### XFCE

Settings Manager > Keyboard > Application Shortcuts > Add:

- Command: `ittai toggle`
- Shortcut: press `Ctrl+Alt+Space`

Or run:

```sh
xfconf-query -c xfce4-keyboard-shortcuts \
  -p '/commands/custom/<Primary><Alt>space' -n -t string -s 'ittai toggle'
```

Remove the entry with `-r` instead of `-n -t string -s 'ittai toggle'`.

### Cinnamon

System Settings > Keyboard > Shortcuts > Custom Shortcuts > Add custom
shortcut:

- Name: `ittai`
- Command: `ittai toggle`
- Shortcut: press `Ctrl+Alt+Space`

### MATE

MATE Control Center > Keyboard Shortcuts > Custom Shortcuts > Add:

- Name: `ittai`
- Command: `ittai toggle`
- Shortcut: press `Ctrl+Alt+Space`

### COSMIC

COSMIC Settings > Keyboard > Shortcuts > Add custom shortcut:

- Name: `ittai`
- Command: `ittai toggle`
- Shortcut: press `Ctrl+Alt+Space`

## Autostart

Open Settings > General and use **Enable autostart**.

1. If the Background portal is available, the dashboard asks the portal to
   start `ittai-host --gapplication-service` at login. The real portal result
   is shown, including `auto_start` and `run_in_background`.
2. If the user or portal refuses, the refusal is shown and no fallback file is
   written.
3. If the Background portal is not available, or a portal request returns an
   error, the dashboard writes `$XDG_CONFIG_HOME/autostart/io.github.abhijeet-rai.Ittai.Host.desktop` (normally `~/.config/autostart/`) with an `Exec` line for the host binary and reports the exact path or the error.

Autostart is separate from D-Bus activation. D-Bus activation starts the host
on the first `ittai toggle` or `ittai ps` call. Autostart keeps the host running
from login and is needed when a desktop keybinding or portal shortcut calls
`ittai toggle` before any other host action.

## What was tested here

- Portal contract code compiles against `ashpd 0.14.3`; ashpd refusal and
  cancel responses map to the visible refusal state.
- Manual keybinding text and shortcut help are built for all desktops listed
  above; tests check the GNOME, Sway, Hyprland and i3 help strings.
- `ittai toggle` toggling the launcher and focusing the input was verified on
  an isolated Xvfb X11 display with a private bus. Escape dismissal, typing,
  Enter launch, Tab quick action and separate tool processes were verified.
- Global keybinding focus on a real GNOME/KDE/Sway/Hyprland/i3/XFCE/Cinnamon/
  MATE/COSMIC session was not tested here. The desktop portal confirmation
  dialog and the Background portal autostart dialog were not shown or
  accepted on the live session; treat those dialogs as untested until you run
  them on your desktop.
- Runtime layer-shell placement with the optional `layer-shell` feature was not
  tested (the current session has no layer-shell compositor). The feature
  compiles with local `gtk4-layer-shell` 1.3.0 headers; on GNOME the launcher
  uses a normal window.
