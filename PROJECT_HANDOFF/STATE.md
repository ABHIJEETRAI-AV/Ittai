# State

Phase: 0 - bootstrap (done)

## What works

- Cargo workspace with 4 app crates and 6 library crates. All are compile-ready stubs.
- `cargo check --workspace`, `cargo fmt --check`, `cargo clippy` and `cargo test --workspace` pass.
- App ID, license and repository name live in `crates/ittai-core/src/constants.rs` and `DECISIONS.md`.
- CI workflow runs fmt, clippy and tests.
- Dual license files and `deny.toml` are in place.

## How to run it

There is no product behavior yet. Check the workspace:

```
cargo check --workspace
```

Check one crate while you iterate:

```
cargo check -p ittai-core
```

## Known problems

- The GTK4 and libadwaita dev packages are not installed. `pkg-config` cannot find `gtk4` or `libadwaita-1`.
- These tools are missing from PATH: `tesseract`, `qpdf`, `ffmpeg`, `flatpak`, `flatpak-builder`, `mold`, `sccache`, `cargo-deny`.
- mold is not enabled in `.cargo/config.toml` until it is installed.
- Release `opt-level` is not chosen yet. Benchmark `"s"` against `3` later.

Install the missing packages:

```
sudo apt install -y libgtk-4-dev libadwaita-1-dev tesseract-ocr qpdf ffmpeg flatpak flatpak-builder mold sccache
```

## Environment report (2026-12-18)

| Item | Value |
|---|---|
| Distro | Ubuntu 26.04.1 LTS (Resolute Raccoon) |
| Desktop | GNOME (`ubuntu:GNOME`) |
| Session | Wayland (`XDG_SESSION_TYPE=wayland`, `wayland-0`) |
| Rust | rustc 1.100.1, cargo 1.100.1 (`stable-x86_64-unknown-linux-gnu`) |
| GTK4 | Not found by pkg-config (apt candidate 4.22.4) |
| libadwaita | Not found by pkg-config (apt candidate 1.9.1) |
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
