# Next

Ordered task list after the reset session.

1. Pick the app mark from `docs/branding-options/option-{a,b,c}-{16,48,256}.png`
   and install it in place of the placeholder icon, then re-render install
   assets.
2. Put `reference/` into the workspace and compare `docs/screenshots/home-*.png`
   against it; adjust spacing and card density if needed.
3. Test by hand on a real desktop: `ittai toggle` with the global shortcut
   (portal bind or manual compositor bind, Ctrl+K), launcher focus on first
   keypress, picking a result, `ittai ps`, closing the dashboard, and theme
   switching from Settings in a running tool.
4. Measure launcher toggle latency and install size and fill the remaining
   `perf-budget.toml` fields.
5. Plugin manifest, discovery and Plugin Store list on top of `ToolSpec` and
   `ittai-plugin-sdk`.
6. Re-run string extraction when new UI strings appear.
7. First heavy standalone tools (PDF, clipboard, screenshot, OCR, image
   toolbox) using `ittai tool <id>` and the feel gate from the start.
8. Re-run `cargo xtask smoke` on a machine with a system-provided `xvfb` (or
   headless Wayland) and review `docs/screenshots/tool-*.png` on a real
   desktop with GL/Vulkan; F1 verification used a locally extracted Xvfb and
   the cairo renderer.
