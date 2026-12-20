# Tool status

All 15 built-in tools run as `ittai tool <id>` in their own process and are in
the index. Status corrected after Prompt F1 (2026-12-19): the six essentials
windows opened with a header and an empty content area because they replaced a
placeholder by downcasting the application window child to `adw::ToolbarView`;
`AdwApplicationWindow` wraps the content, so the downcast failed and the
placeholder stayed. They now set content with `ToolWindow::set_content`, and
every tool runs through `run_tool_application`.

Verification:
- `cargo xtask smoke`: 15/15 tools pass in light and dark (30/30 cases), cairo
  renderer under Xvfb; screenshots in `docs/screenshots/tool-<id>-<theme>.png`.
- `ittai tool <id> --dump-widgets`: every tool has at least 35 visible content
  widgets (minimum required is 5).
- Real-use checks on Xvfb with XTest input (note field contents per tool).
- Build-error fallback checked with a temporary panic in About's builder: the
  window showed "This tool could not start", the real panic message and a
  `Copy details` button; stderr and the log recorded the failure. Reverted.
- Feel gate (`cargo xtask feel all`, 2026-12-19, cairo renderer; full table in
  `docs/feel-gates.md`).
- F2 Memphis rollout (2026-12-19): all 15 tools pass `cargo xtask feel all`
  (133-185 ms visible, zero stalls) and `cargo xtask smoke` in light and dark
  (30/30). Tool windows use the shared Memphis CSS, Phosphor riso action icons
  and Bricolage numerals; representative windows reviewed on cairo under Xvfb.

| Tool id | Pack | Status | Smoke (light/dark) | Use check | Tests | Notes |
|---|---|---|---|---|---|---|
| about | core | Done | pass / pass | window shows build info and version 0.1.0 | yes | JSON info; ErrorState fallback verified with a temporary build panic |
| calculator | essentials | Done | pass / pass | typed `2+2` Enter -> result `4`, history `2+2 = 4` | yes | fixed blank window (placeholder never replaced); scientific calculator with history |
| quick-notes | essentials | Done | pass / pass | created "Test note", body typed; SQLite `notes` row saved and present after reopen | yes | fixed blank window; Markdown notes, search, trash |
| text-toolbox | essentials | Done | pass / pass | typed 3 lines, Remove duplicate lines -> 2 lines ("hello world", "foo"), Words: 3 | yes | fixed blank window; text tools, large-file progress |
| unit-converter | essentials | Done | pass / pass | typed `5` -> `5 km equals = 3.1068559612 mi` | yes | fixed blank window; unit conversion |
| world-clock | essentials | Done | pass / pass | searched "Tokyo", added Tokyo, Japan; `world-clock.json` has Bengaluru and Tokyo | yes | fixed blank window; fixed search-entry clipping at paned divider; clocks and meeting planner |
| pomodoro | essentials | Done | pass / pass | Start focus -> 24:59, state `running: true`, daemon `ittai tool pomodoro --timer-daemon ...` alive; Stop removes state and daemon exits | yes | fixed blank window; timer daemon runs `ittai tool pomodoro --timer-daemon` |
| bulk-renamer | files | Done | pass / pass | typed folder path, find `a` -> `z`, prefix `new-`; live preview showed 3 planned renames, 0 conflicts | yes | preview, undo, fileops |
| smart-organizer | files | Done | pass / pass | `--folder` prefill plus Dry run preview showed Operations: 5, Conflicts: 0 | yes | preview plan, undo |
| duplicate-finder | files | Done | pass / pass | scanned folder with duplicate a.txt/b.txt; result showed 13 B reclaimable and both paths | yes | scan and safe actions |
| folder-size | files | Done | pass / pass | scanned folder; showed Total size: 33 B, Files: 3, Folders: 1 | yes | folder size scan |
| color-picker | quick | Done | pass / pass | typed `#ff0000` Enter -> HEX `#FF0000`, RGB `rgb(255, 0, 0)`, swatch pixel (255, 0, 0) | yes | fixed palette dropdown reload loop that blocked startup |
| emoji-picker | quick | Done | pass / pass | searched `cat`; result grid filtered and categories/status labels spaced correctly | yes | search on worker thread; 30 rows first, 80 while typing |
| qr-studio | quick | Done | pass / pass | typed `hello world`; preview updated and Copy/Export actions enabled | yes | generate, scan, history |
| system-monitor | monitor | Done | pass / pass | CPU page populated; Processes tab listed running processes with CPU and memory | yes | library crate; headless JSON and GTK window |

## Not built yet

- Plugin Store UI is an empty state; plugin discovery/loading is a later step.
- PDF, clipboard, screenshot, OCR and image tools are not started.

## External tools on this machine

Clipboard backend: none (`wl-clipboard`, `xclip`, `xsel` not installed) at the
last `ittai doctor` check. Global shortcut setup works end to end on GNOME
Wayland (native custom shortcut, real toggle signal); portal bind completion
and other desktops need live tests; see `docs/shortcuts.md`. Emoji auto-paste
is disabled when xdotool is missing. Smoke verification used a locally
extracted Xvfb binary because `xvfb` is not installed system-wide; CI installs
`xvfb`.
