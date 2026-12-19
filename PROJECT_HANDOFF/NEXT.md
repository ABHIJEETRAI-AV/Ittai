# Next

Ordered task list. Prompt 3, Prompt 4, Prompt 5 and Prompt 6 are complete.
1. Review the six Prompt 4 tool windows on a real desktop: dashboard and
   launcher launch for each tool, calculator pad and keyboard flow, notes
   autosave and trash, text toolbox large-file progress and cancel, converter
   drop text, world clock meeting planner and lazy zone loading, pomodoro
   close keep/stop dialog, reopen attach and notifications through the
   desktop notification daemon. Measure full spawn-to-window-ready cold start
   on a display (Xvfb or real) and fill `tool_cold_start_ms` if desired.
2. Re-run `./scripts/extract-strings.sh` for Prompt 4 UI strings and add
   translations when catalogs exist.

1. Review Prompt 3 on a real desktop: bind the global shortcut through the
   GlobalShortcuts portal (or use a manual keybinding from `docs/shortcuts.md`),
   check focus on the first key press, try autostart through the Background
   portal including refusal, try the layer-shell feature on a wlr-layer-shell
   compositor, and inspect Settings > General (launcher mode, closing behavior,
   autostart result, shortcut status/capability notice) visually.
2. Install `wl-clipboard` (and `xclip`/`xsel` for the X11 clipboard backend)
   with `sudo apt install -y wl-clipboard xclip xsel`, then rerun
   `ittai doctor`.
3. Plugin manifest and plugin loading/discovery on top of `ToolSpec` and
   `ittai-plugin-sdk`; wire Plugin Store and Installed Plugins placeholders.
4. First heavy standalone tools (clipboard, PDF, screenshot, OCR, image
   toolbox, quick look), then a real standalone-vs-pack size comparison with
   several tools including `ittai-monitor`.
5. Tool detail page with quick actions and Favorites marking; wire the
   Favorites placeholder and Recent Activity actions.
6. Translation workflow: re-run `./scripts/extract-strings.sh` for Prompt 3
   strings, add `po/*.po` catalogs, compile with msgfmt and test a real locale;
   keep `cargo test -p ittai-core --test translation_check` green for new UI.
7. Benchmark release `opt-level = 3` vs `"s"` (see `docs/BUILDING.md`).
8. Packaging: Flatpak manifest, install the host D-Bus service file and desktop
   file/icon checks in CI. `docs/ipc.md` has the service file contract;
   `docs/BUILDING.md` has the unpackaged setup.
9. Measure the remaining `perf-budget.toml` fields: tool cold start and total
   install size (PSS from `/proc/<pid>/smaps_rollup`, monotonic-clock latency
   over repeated runs), and re-measure binary sizes after tool changes.
10. Launcher follow-ups: test quick actions with file arguments through the
    host UI and polish empty-query frequent/recent presentation on a real
    session if needed.

6. Prompt 5 follow-up: review the four file tool windows (Bulk File Renamer,
   Smart File Organizer, Duplicate File Finder, Folder Size Analyzer) on a
   real desktop, including treemap hover/drill-down, live renamer preview,
   organizer TOML editor, duplicate scan cancel and the Flatpak portal
   notice. Headless runs and undo are already recorded in
   `docs/prompt5-recorded-runs.md`.

7. Prompt 6 follow-ups: review Color Picker, Emoji Picker, QR Studio and
   System Monitor on a real desktop (portal PickColor and ColorDialog,
   clipboard copy/image scan, PNG/SVG save dialogs, process-end confirmation,
   chart rendering and focus-loss pause). Wire screen-region QR scanning
   after Prompt 8 and plan webcam scanning as an optional official plugin
   (PipeWire/GStreamer) as decided in D-042. Re-run
   `./scripts/extract-strings.sh` for the new UI strings and re-measure the
   System Monitor in a release build on a real display.
