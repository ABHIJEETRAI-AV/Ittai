# Tool status

| Tool id | Pack | Status | Tests | Platform notes |
|---|---|---|---|---|
| about | core | Working sample | 6 tests: 4 in `tools/core-logic/src/about.rs`, 2 in `tools/core/src/lib.rs` | System, icon `star`, pack tier, no file arguments. GUI-free logic (spec, validation, headless JSON, launch helper) in `ittai-core-logic`; UI in `ittai-tools-core` uses `ittai-plugin-sdk` for theme/widgets/live watch. Follows live theme changes while open, launches from the dashboard as its own process and exits 0 on window close. |

`cargo xtask new-tool` scaffolds GUI-free logic in `tools/<pack>-logic`
(`ittai-<pack>-logic`, no gtk or adw dependency) and UI in `tools/<pack>`
(`ittai-tools-<pack>`, depends on the logic crate and `ittai-plugin-sdk`).
Checked on a scratch copy with `cargo check -p ittai-tools-demo --all-targets`
and `cargo test -p ittai-tools-demo -p ittai-demo-logic`.

## Host and launcher

| Component | Status | Tests | Notes |
|---|---|---|---|
| Host (`ittai-host`) | Working | Unit test plus private-bus integration test in `apps/ittai-host/tests/ipc.rs` | D-Bus activated, headless start, tracks tools as `(pid, tool id, start time)`, reaps them, leaves them on quit, supports `launch-tool`/`launch-quick-action`, `reload-index`, stateful running and shortcut state, resident/spawned launcher modes, GlobalShortcuts portal. |
| Launcher (`ittai-launcher`) | Working UI; optional layer-shell only compile-tested | No UI unit tests; exercised on Xvfb X11 and benchmark runs | Compact undecorated window, focus on show, per-keystroke results, arrows, Enter launch, Escape dismiss, Ctrl+1..9, Tab quick actions, row icon/name/description/badge, hint bar, frequent/recent empty-query view; never opens the dashboard. Portal keybinding focus on real desktops and layer-shell runtime placement are untested. |
| CLI (`ittai`) | Working | `ittai-host` IPC test uses CLI-independent gio calls; CLI help/version/list/search checked manually | Links only glib/gio. Commands: toggle, launcher, dashboard, launch, list, search, ps, doctor, quit. See `docs/ipc.md`. |
| calculator | essentials | Working | 9 tests in `tools/essentials-logic/src/calculator.rs` (decimal display, percent, functions/angles, parse positions, deep/oversize input, 20,000 randomized inputs, history, headless JSON) | System, glyph `calculator`, pack `ittai-tools-essentials`. Own recursive-descent parser and evaluator, no new dependency. Percent: `200 + 10%` = 220, `200 - 10%` = 180. History in `$XDG_DATA_HOME/ittai/calculator-history.json`, can be disabled and cleared. Keyboard-first entry, optional button pad, copy result with toast, Ctrl+W/F1/Ctrl+, shared shortcuts. Always-on-top shows an honest capability notice on GNOME/X11; optional `layer-shell` feature available but runtime untested. Headless `--json` reads stdin; quick action `--clear-history`. |
| quick-notes | essentials | Working | 18 tests in `tools/essentials-logic/src/notes.rs` + 2 markdown tests + kill -9 test in `tools/essentials-logic/tests/notes_kill.rs`: FTS5 available, create/save/search/pin, trash/restore/30-day purge, export/import roundtrip, autosave bound, headless JSON | Text, glyph `notes`, pack `ittai-tools-essentials`. SQLite with FTS5 (system SQLite 3.46.1; test asserts FTS5 table creation), live Markdown styling in GtkTextView with pulldown-cmark spans and native GtkTextTags (no webview), debounced autosave (700 ms max delay) plus save on close, in-app trash kept 30 days, export/import `.md` folder (no overwrite on export), drag and drop text or `.md`/text files, compact window with size memory, quick action `new-note` (`--new`), `--json` lists notes. |
| text-toolbox | essentials | Working | 7 tests in `tools/essentials-logic/src/text_toolbox.rs` (counts, case, dedupe/trim/clean/sort, JSON line/column errors, large text, headless JSON) | Text, glyph `text-tools`, pack `ittai-tools-essentials`. Word/char/line/sentence counts, case conversion (upper, lower, title, sentence, snake, kebab, camel), duplicate line removal, trim lines, clean formatting, sort A-Z/Z-A, JSON format and validate with line and column errors, native Markdown preview with pulldown-cmark spans and GtkTextTags. Large transforms run on a worker thread with progress and Cancel; preview capped at 200,000 characters. Drag and drop text or text files, copy to clipboard, headless `--json` operations, shared shortcuts. |
| unit-converter | essentials | Working | 7 tests in `tools/essentials-logic/src/unit_converter.rs` (each category, offset-aware temperature, decimal vs binary data storage, parser errors, headless JSON) | Text, glyph `converter`, pack `ittai-tools-essentials`. Data-driven unit tables for length, weight, temperature, area, volume, speed, data storage, time and pressure. Temperature uses offset-aware linear conversion. Data storage lists decimal (KB/MB/GB/TB) and binary (KiB/MiB/GiB/TiB) units with clear labels. No currency (network needed; optional plugin for rates). Parser accepts `5 km in miles` for launcher queries and dropped text. Live conversion, swap, copy result, preferences, headless `--json` with `--query=` or stdin. |
| world-clock | essentials | Working | 8 tests in `tools/essentials-logic/src/world_clock.rs` (cities and lazy IANA zones, local time and offsets, DST flags winter/summer, 12/24h and wrapping working hours, meeting overlap, saved encoding, headless JSON) | Text, glyph `clock`, pack `ittai-tools-essentials`. Bundled city list; full IANA zone names load lazily from the system zone database the first time the user searches. Saved clocks with live local time, date, UTC offset and DST flag. Working hours highlight rows and meeting planner slots; planner shows the next 24 hours across saved clocks. 12/24-hour and working-hour preferences. Drag and drop a zone name to add a clock. Copy clocks, headless `--json` (`--zones=`, `--at=`, `--hours=`, `--work=`, `--12h`). |
| pomodoro | essentials | Working | 7 logic tests in `tools/essentials-logic/src/pomodoro.rs` and 1 UI test (config limits, phase transitions, state file, stats totals, headless JSON, daemon flags) | Text, glyph `timer`, pack `ittai-tools-essentials`. Focus, short break and long break with custom durations and long-break interval. A separate headless timer process (`run pomodoro --timer-daemon`) sleeps until the phase ends, sends desktop notifications, records focus time in SQLite and exits when the session ends. Closing the window while a timer runs asks Keep running or Stop timer. Reopening attaches to the state file. Daily focus statistics in SQLite shown in a native Cairo bar chart for the last 7 days. Headless `--json` reports config and totals. |


## External tools on this machine

Last checked: 2026-12-18 on Ubuntu 26.04.1, GNOME on Wayland (`ittai doctor`).

| External tool | Found | Note |
|---|---|---|
| tesseract | yes | /usr/bin/tesseract, languages eng, osd |
| qpdf | yes | /usr/bin/qpdf |
| gs | yes | /usr/bin/gs |
| pdftoppm | yes | /usr/bin/pdftoppm |
| ffmpeg | yes | /usr/bin/ffmpeg |
| bwrap | yes | /usr/bin/bwrap |
| wl-clipboard | no | `sudo apt install -y wl-clipboard` |
| xclip | no | clipboard X11 option needs xclip or xsel |
| flatpak | yes | /usr/bin/flatpak |
| flatpak-builder | yes | /usr/bin/flatpak-builder |
| mold | yes | /usr/bin/mold |
| sccache | yes | /usr/bin/sccache |
