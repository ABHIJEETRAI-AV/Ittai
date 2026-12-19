# Tool status

All built-in tools run as `ittai tool <id>` in their own process and pass the
feel gate (`cargo xtask feel all`, 2026-12-19, cairo renderer; full table in
`docs/feel-gates.md`).

| Tool id | Pack | Status | Feel gate | Tests | Notes |
|---|---|---|---|---|---|
| about | core | Done | pass (181 ms, 0 stalls) | yes | JSON info; window uses new icon tile |
| calculator | essentials | Done | pass (201 ms, 0 stalls) | yes | scientific calculator with history |
| quick-notes | essentials | Done | pass (182 ms, 0 stalls) | yes | Markdown notes, search, trash |
| text-toolbox | essentials | Done | pass (185 ms, 0 stalls) | yes | text tools, large-file progress |
| unit-converter | essentials | Done | pass (188 ms, 0 stalls) | yes | unit conversion |
| world-clock | essentials | Done | pass (194 ms, 0 stalls) | yes | clocks and meeting planner |
| pomodoro | essentials | Done | pass (184 ms, 0 stalls) | yes | timer daemon runs `ittai tool pomodoro --timer-daemon` |
| bulk-renamer | files | Done | pass (196 ms, 0 stalls) | yes | preview, undo, fileops |
| smart-organizer | files | Done | pass (188 ms, 0 stalls) | yes | preview plan, undo |
| duplicate-finder | files | Done | pass (195 ms, 0 stalls) | yes | scan and safe actions |
| folder-size | files | Done | pass (190 ms, 0 stalls) | yes | folder size scan |
| color-picker | quick | Done | pass (205 ms, 0 stalls) | yes | fixed palette dropdown reload loop that blocked startup |
| emoji-picker | quick | Done | pass (190 ms, 0 stalls) | yes | search on worker thread; 30 rows first, 80 while typing |
| qr-studio | quick | Done | pass (225 ms, 0 stalls) | yes | generate, scan, history |
| system-monitor | monitor | Done | pass (196 ms, 0 stalls) | yes | library crate; headless JSON and GTK window |

## Not built yet

- Plugin Store UI is an empty state; plugin discovery/loading is a later step.
- PDF, clipboard, screenshot, OCR and image tools are not started.

## External tools on this machine

Clipboard backend: none (`wl-clipboard`, `xclip`, `xsel` not installed) at the
last `ittai doctor` check. Global shortcut portal: status available from
`ittai doctor` and the daemon.
