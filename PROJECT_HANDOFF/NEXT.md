# Next

Ordered task list.

1. User reviews the screenshots in `docs/screenshots/` and gives feedback on the app icon renders (16, 48, 256 px).
2. Install `wl-clipboard` (and `xclip` if X11 clipboard tools are needed): `sudo apt install -y wl-clipboard xclip`; rerun `ittai doctor`.
3. Plugin manifest and plugin loading/discovery on top of the existing `ToolSpec` schema and `ittai-plugin-sdk` stub; wire Plugin Store and Installed Plugins pages.
4. First heavy standalone tools (clipboard, PDF, screenshot, OCR, image toolbox) using the contract, plus a real standalone-vs-pack size comparison with several tools.
5. Favorites marking and the tool detail page with quick actions; Recent Activity launch actions.
6. Translation workflow: add `po/*.po` catalogs, compile and test a real locale.
7. Benchmark release `opt-level = 3` vs `"s"` (see `docs/BUILDING.md`).
8. Packaging: desktop file, icons install, Flatpak manifest.
