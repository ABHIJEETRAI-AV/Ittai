# Feel gates

A tool is not done until `cargo xtask feel <tool-id>` passes.

## What the gate does

`cargo xtask feel <tool-id>|all` builds the `ittai` binary and starts
`ittai tool <id>` with `ITTAI_LOG=debug`, `ITTAI_FEEL=1` and
`GSK_RENDERER=cairo`. The test environment uses the cairo renderer because
GL/Vulkan first-frame shader startup under the software GPU adds a fixed
55 ms first-paint stall to every window. This matches the earlier performance
runs in `docs/performance.md`.

`ittai_ui::telemetry` then:

- logs `ittai: window-visible ms=<n>` on the first window map, measured from
  process start (`ittai_core::timing::mark_start`);
- runs a 10 ms watchdog on the GTK main loop and logs every gap of 50 ms or
  more as `ittai: stall main-loop ms=<n> at=<elapsed>`;
- with `ITTAI_FEEL=1`, moves keyboard focus with Tab at +250 ms, logs
  `ittai: feel-script done` and closes the window at +900 ms.

The gate fails when the window is visible after more than 250 ms, when any
stall of 50 ms or more is logged, when the script did not finish, or when the
process does not exit within 15 s.

## Run before F2 (baseline)

Environment: Ubuntu 26.04, debug build, `GSK_RENDERER=cairo`, isolated Xvfb
display.

| Tool id | Window visible ms | Stalls | Result |
|---|---|---|---|
| about | 123 | 0 | pass |
| bulk-renamer | 129 | 0 | pass |
| calculator | 131 | 0 | pass |
| color-picker | 140 | 0 | pass |
| duplicate-finder | 133 | 0 | pass |
| emoji-picker | 133 | 0 | pass |
| folder-size | 135 | 0 | pass |
| pomodoro | 136 | 0 | pass |
| qr-studio | 156 | 0 | pass |
| quick-notes | 142 | 0 | pass |
| smart-organizer | 137 | 0 | pass |
| system-monitor | 142 | 0 | pass |
| text-toolbox | 135 | 0 | pass |
| unit-converter | 139 | 0 | pass |
| world-clock | 137 | 0 | pass |

## Run after F2 Memphis rollout

Environment: Ubuntu 26.04, debug build, `GSK_RENDERER=cairo`, isolated Xvfb
display, `XDG_*` under `/tmp/feel-xdg`. All 15 tools pass, zero stalls.
Window-visible range 133-185 ms (budget 250 ms); the rollout adds the lazy
Bricolage font attach and the new CSS pass, about 10-40 ms per tool.

| Tool id | Window visible ms | Stalls | Result |
|---|---|---|---|
| about | 133 | 0 | pass |
| bulk-renamer | 152 | 0 | pass |
| calculator | 145 | 0 | pass |
| color-picker | 156 | 0 | pass |
| duplicate-finder | 135 | 0 | pass |
| emoji-picker | 157 | 0 | pass |
| folder-size | 150 | 0 | pass |
| pomodoro | 152 | 0 | pass |
| qr-studio | 156 | 0 | pass |
| quick-notes | 178 | 0 | pass |
| smart-organizer | 149 | 0 | pass |
| system-monitor | 143 | 0 | pass |
| text-toolbox | 185 | 0 | pass |
| unit-converter | 145 | 0 | pass |
| world-clock | 150 | 0 | pass |

## Earlier F1 run

Environment: Ubuntu 26.04, GNOME on Wayland (`wayland-0`), debug build,
`GSK_RENDERER=cairo`.

| Tool id | Window visible ms | Stalls | Result |
|---|---|---|---|
| about | 181 | 0 | pass |
| bulk-renamer | 196 | 0 | pass |
| calculator | 201 | 0 | pass |
| color-picker | 205 | 0 | pass |
| duplicate-finder | 195 | 0 | pass |
| emoji-picker | 190 | 0 | pass |
| folder-size | 190 | 0 | pass |
| pomodoro | 184 | 0 | pass |
| qr-studio | 225 | 0 | pass |
| quick-notes | 182 | 0 | pass |
| smart-organizer | 188 | 0 | pass |
| system-monitor | 196 | 0 | pass |
| text-toolbox | 185 | 0 | pass |
| unit-converter | 188 | 0 | pass |
| world-clock | 194 | 0 | pass |

One earlier full run had a single 270 ms stall on `unit-converter`. Five
direct reruns of that tool and the next full run were clean. That outlier was
a host pause, not tool work.

## S2 finder tools (2026-12-20)

Environment: Ubuntu 26.04, debug build, `GSK_RENDERER=cairo`, isolated Xvfb
display.

| Tool id | Window visible ms | Stalls | Result |
|---|---|---|---|
| large-file-finder | 156 | 0 | pass |
| old-file-finder | 133 | 0 | pass |

## Fixes made to pass the gate

- **Telemetry watchdog**: the installed check used `return` inside a closure,
  so it added three timers and reported each stall three times. Fixed to a
  real early return.
- **Color Picker**: swapping the palette dropdown model fired the selection
  handler, which reloaded the model in an endless SQLite loop before the window
  mapped. Added an update guard; selection now only rebuilds the list.
- **Emoji Picker**: the first dataset parse, search and list fill ran on the
  GTK thread. Moved to a worker thread with generation checks and capped the
  empty-query list at 30 rows (80 when typing).
- **Icons**: GTK symbolic recoloring fills SVG shapes and ignores strokes, so
  Lucide outline SVGs rendered as solid blobs. The icons were converted to
  filled outline paths before bundling.

## Dashboard and launcher

The dashboard is checked visually with `dashboard_screenshot` (Home, All
Tools, Plugin Store, Settings in light and dark) and the launcher with
`launcher_screenshot` (light and dark from the real `Launcher` and embedded
index). They do not have a separate feel gate. F2 screenshots are
`docs/screenshots/{home,all-tools,plugin-store,settings,launcher}-{light,dark}.png`.
