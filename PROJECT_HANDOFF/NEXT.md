# Next

Ordered task list. Prompt 2B is complete; Prompt 3 is not started.

1. User reviews the simple lowercase-i app icon renders and the 36 screenshots
   in `docs/screenshots/`.
2. Install `wl-clipboard` (and `xclip`/`xsel` for the X11 clipboard backend)
   with `sudo apt install -y wl-clipboard xclip xsel`, then rerun
   `ittai doctor`.
3. Plugin manifest and plugin loading/discovery on top of `ToolSpec` and
   `ittai-plugin-sdk`; wire Plugin Store and Installed Plugins placeholders.
4. First heavy standalone tools (clipboard, PDF, screenshot, OCR, image
   toolbox, system monitor, quick look), then a real standalone-vs-pack size
   comparison with several tools.
5. Tool detail page with quick actions and Favorites marking; wire the
   Favorites placeholder and Recent Activity actions.
6. Translation workflow: add `po/*.po` catalogs, compile with msgfmt and test
   a real locale; keep `cargo test -p ittai-core --test translation_check`
   green for new UI.
7. Benchmark release `opt-level = 3` vs `"s"` (see `docs/BUILDING.md`).
8. Packaging: Flatpak manifest, desktop file and icon install checks in CI.
9. If a shell-level icon check is needed, run it from a session that allows
   shell screenshots or the user can open the app grid once by hand.
10. Measure the real values for `perf-budget.toml` (PSS from
    `/proc/<pid>/smaps_rollup`, monotonic-clock latency over repeated runs,
    binary and install sizes) and fill them only after measuring;
    `cargo xtask perf` reports `not measured` until then.
11. Add a launcher query path that calls `ResultProvider` implementations
    through `query_within_budget`; slow providers must cache and update
    asynchronously.
