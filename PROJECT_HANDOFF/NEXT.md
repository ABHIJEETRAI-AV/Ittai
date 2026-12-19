# Next

Ordered task list after the reset session.

1. Put `reference/` into the workspace and compare `docs/screenshots/home-*.png`
   against it; adjust spacing and card density if needed.
2. Test by hand on a real desktop: `ittai toggle` with the global shortcut
   (portal bind or manual compositor bind, Ctrl+K), launcher focus on first
   keypress, picking a result, `ittai ps`, closing the dashboard, theme
   switching from Settings in a running tool, and the Memphis look on a live
   GL/Vulkan screen. F2 review used cairo under Xvfb.
3. Measure launcher toggle latency and install size and fill the remaining
   `perf-budget.toml` fields.
4. Plugin manifest, discovery and Plugin Store list on top of `ToolSpec` and
   `ittai-plugin-sdk`.
5. First heavy standalone tools (PDF, clipboard, screenshot, OCR, image
   toolbox) using `ittai tool <id>` and the feel gate from the start.
6. Re-run `cargo xtask smoke` on a machine with a system-provided `xvfb` (or
   headless Wayland) and review `docs/screenshots/tool-*.png` on a real
   desktop with GL/Vulkan; F1 and F2 verification used a locally extracted
   Xvfb and the cairo renderer.
7. Re-run `scripts/extract-strings.sh` when new UI strings appear (done for F2).
8. Optional polish after desktop review: replace the native GtkSearchEntry
   magnifier glyph with a Phosphor icon if the desktop feedback asks for it.
