# Next

Ordered task list after the reset session.

1. Put `reference/` into the workspace and compare `docs/screenshots/home-*.png`
   against it; adjust spacing and card density if needed.
2. Test by hand on the remaining desktops: KDE, XFCE, Cinnamon, MATE, Sway,
   Hyprland, i3 and X11 sessions with the shortcut setup window (same numbered
   test as `docs/shortcuts.md`); also retry the GlobalShortcuts portal bind
   dialog on GNOME. On the tested GNOME session, launcher focus and `ittai ps`
   were checked; still check picking a result, closing the dashboard, theme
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
