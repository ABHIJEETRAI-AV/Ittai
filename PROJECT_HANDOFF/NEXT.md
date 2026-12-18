# Next

Ordered task list.

1. Run the apt install command for the missing packages and confirm the versions.
2. Enable mold in `.cargo/config.toml` and check `cargo build -p ittai-cli`.
3. Define the tool pack manifest and the plugin SDK contract in `ittai-plugin-sdk`.
4. Add `ittai-platform` tool detection for `tesseract`, `qpdf`, `gs`, `pdftoppm`, `ffmpeg`, `bwrap` and `flatpak`, with clear notices for missing tools.
5. Add `ittai-storage` with rusqlite settings/history and trash-safe file operations.
6. Build the `ittai-host` GTK4 shell with libadwaita and the `ittai-dashboard` launcher.
7. Add the first tool pack under `tools/<pack>/` and the plugin manager discovery logic.
8. Add Flatpak packaging under `packaging/` and the app ID to the manifest.
9. At the release checkpoint: benchmark `opt-level = "s"` against `3` and record the result.
