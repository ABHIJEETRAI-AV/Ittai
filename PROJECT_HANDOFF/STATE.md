# State

Phase: 1 - foundation, design system, branding (in progress, waiting for GTK dev packages)

## What works

- Storage crate: XDG paths, TOML settings with serde defaults and atomic save, SQLite helper with versioned migrations. 16 tests pass.
- Translation groundwork: `ittai_core::i18n::{init, tr, tr_plural}` over gettext, plus `scripts/extract-strings.sh`.
- Design tokens in `assets/styles/` (tokens, light, dark, components). All four files parse with zero errors in GTK 4.22.4.
- Tool icon system: 24 original glyphs, 24 symbolic variants, 24 category tool tiles, generator script `scripts/generate-icons.py`.
- App icon: SVG master, symbolic SVG, PNG renders 16 to 512 px, review renders in `assets/branding/renders/`.
- Icons and desktop entry installed to `~/.local/share/icons/hicolor` and `~/.local/share/applications`.
- Workspace checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` pass.

## How to run it

There is no window yet. Run the groundwork tools:

```
python3 scripts/generate-icons.py
python3 scripts/render-brand.py
./scripts/install-icons.sh
cargo test -p ittai-storage
cargo test -p ittai-core
```

## Known problems

- The GTK4 and libadwaita dev packages are still not installed, so `ittai-ui` and `ittai-dashboard` cannot build yet.
- `gettext` and `librsvg2-bin` are not installed. `scripts/extract-strings.sh` and `rsvg-convert` need them. Python PyGObject Rsvg works for icon renders.
- `tesseract`, `qpdf`, `ffmpeg`, `flatpak`, `flatpak-builder`, `mold` and `sccache` are still missing.
- The app icon artwork waits for user feedback before it is locked in.

Install the packages:

```
sudo apt install -y libgtk-4-dev libadwaita-1-dev gettext librsvg2-bin tesseract-ocr qpdf ffmpeg flatpak flatpak-builder mold sccache
```

## Environment report (2026-12-18)

| Item | Value |
|---|---|
| Distro | Ubuntu 26.04.1 LTS (Resolute Raccoon) |
| Desktop | GNOME (`ubuntu:GNOME`) |
| Session | Wayland (`XDG_SESSION_TYPE=wayland`, `wayland-0`) |
| Rust | rustc 1.100.1, cargo 1.100.1 (`stable-x86_64-unknown-linux-gnu`) |
| GTK runtime | 4.22.4 (GTK 4.0 typelib present) |
| libadwaita runtime | 1.9.1 (Adw 1 typelib present) |
| GTK4 dev files | Not found by pkg-config (apt candidate 4.22.4) |
| libadwaita dev files | Not found by pkg-config (apt candidate 1.9.1) |
| Python GI | Gtk 4.0, Adw 1, Rsvg 2.61.3, GdkPixbuf available |
| git | 2.53.0 |

| Tool | Status | Source |
|---|---|---|
| tesseract | missing | apt candidate 5.5.0 |
| qpdf | missing | apt candidate 12.3.2 |
| gs | present | /usr/bin/gs |
| pdftoppm | present | /usr/bin/pdftoppm |
| ffmpeg | missing | apt candidate 8.0.1 |
| bwrap | present | /usr/bin/bwrap |
| flatpak | missing | apt candidate 1.16.6 |
| flatpak-builder | missing | apt candidate 1.4.8 |
| mold | missing | apt candidate 2.40.4 |
| sccache | missing | apt candidate 0.13.0 |
| xgettext | missing | apt package `gettext` |
| rsvg-convert | missing | apt package `librsvg2-bin` (Python Rsvg works) |
