# State

Phase: 2 - data model, tool contract, platform detection, search and dashboard shell (complete, ready for review)

## What works

- `ittai-core`: one `ToolSpec` schema (serde, validation, launch tier detection), tool contract parser (`run <id>`, `--json`, `--print-spec`, file args), launch command builders, compact generated index loader (`assets/index/tools.json` embedded with `include_str!`), fuzzy search with `nucleo-matcher` 0.3.1 + small-typo fallback + 7-day half-life frecency, shared theme enums.
- `ittai-storage`: XDG paths, TOML settings with atomic save, SQLite migrations 1 and 2 (`favorites`, `activity`, `tool_usage`), `record_tool_launch`, `tool_usage`, `recent_tool_usage`. 17 tests.
- `ittai-ui`: `ThemeManager` (tokens at priority 600, light/dark at 610, components at 620; AdwStyleManager scheme; accent and glass classes; reduced motion via `prefers-reduced-motion`; persistence callback), widgets (`card*`, `section_header`, `hairline`, `brand_mark`, `icon_tile`, `badge`, `ToolCard`, `SearchEntry`, `empty_state`, `capability_notice`, `primary_button`, `button`, `ToggleRow`, `Toast`), `ToolWindow`.
- `ittai-platform`: `PlatformCapabilities` detection, 30 s cache, portal introspection, compositor/layer-shell heuristics, clipboard backend options, binary discovery with tesseract languages, distro-family install hints, doctor report; 10 tests.
- `ittai doctor [--json]`: works on this machine; all 7 portals available, clipboard backend none (wl-clipboard missing), tesseract/qpdf/gs/pdftoppm/ffmpeg/bwrap present, hints for layer-shell and `sudo apt install -y wl-clipboard`.
- `cargo xtask index` and `cargo xtask new-tool <pack> <id>` with unit tests. Index is generated and matches `tools/core`.
- `ittai-tools-core` pack with About ittai (`about`): GUI window, `run about --json`, `--print-spec`, file args rejected with exit 2. 5 tests.
- `ittai-plugin-sdk` stub re-exporting ToolSpec, contract, launch, theme/widget helpers, ToolWindow and settings loaders.
- Dashboard: 7 pages (Home, All Tools, Plugin Store, Installed Plugins, Favorites, Recent Activity, Settings), empty states, live theme/accent/glass/reduced-motion saved to `settings.toml`, sidebar keyboard navigation, accessible labels, app icon in sidebar and default window icon. All Tools is wired to the embedded index with search and frecency; launches About as a separate process and records usage lazily. SQLite is not opened at startup (verified: no data dir before visiting All Tools).
- Verified on Xvfb/X11: clicking All Tools opened the DB lazily, clicking the About card spawned `ittai-tools-core run about` as its own process, recorded `use_count`, showed a "Launched: About ittai" toast, and closing the About window ended the process. Direct window close exited with code 0. Live Settings Light -> Dark updated the window and wrote `theme = "dark"` to `settings.toml`.
- Screenshots in `docs/screenshots/`: `light-home.png`, `dark-home.png`, `light-all-tools.png`, `dark-settings.png`, rendered offscreen from the real UI with `cargo run -p ittai-dashboard --example screenshot`.
- Search benchmark recorded in `DECISIONS.md` D-019: 500 tools 0.938 ms/search, 5,000 tools 8.675 ms/search (release).
- Pack vs standalone size recorded in `DECISIONS.md` D-023: pack 505,744 bytes vs standalone About 447,376 bytes (release, one tool).
- Translation extraction now includes `tools/`; `po/ittai.pot` generated with `scripts/extract-strings.sh` (xgettext available).
- Workspace checks pass: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

## How to run it

```
cargo build -p ittai-dashboard -p ittai-tools-core -p ittai-cli
PATH="$PWD/target/debug:$PATH" ./target/debug/ittai-dashboard
./target/debug/ittai doctor
./target/debug/ittai-tools-core run about --json
cargo run --release -p ittai-core --example search_bench
cargo run -p ittai-dashboard --example screenshot -- --theme dark --page all-tools --out /tmp/all-tools.png
```

## Known problems

- App icon artwork feedback from the user is still pending before the design is locked.
- `wl-clipboard` (and `xclip`/`xsel`) are not installed, so `ittai doctor` reports clipboard backend `none`. Install with `sudo apt install -y wl-clipboard` (and `xclip` for X11).
- Plugin loading and the plugin manifest are not implemented yet; the SDK is a stub.
- Only the About sample tool exists; no heavy standalone tools yet, so the size measurement uses a temporary standalone About example (removed after measuring).
- The dashboard Favorites/Plugin Store/Installed Plugins pages are honest empty states; favorites marking and plugin installation are later prompts.
- `po/ittai.pot` exists but no translated `.po` files or compiled catalogs yet.

## Environment report (2026-12-18)

| Item | Value |
|---|---|
| Distro | Ubuntu 26.04.1 LTS (Resolute Raccoon) |
| Desktop | GNOME (`ubuntu:GNOME`) |
| Session | Wayland (`XDG_SESSION_TYPE=wayland`, `wayland-0`) |
| Rust | rustc 1.100.1, cargo 1.100.1 (`stable-x86_64-unknown-linux-gnu`) |
| GTK runtime | 4.22.4 |
| libadwaita runtime | 1.9.1 |
| GTK4/libadwaita dev files | now found by pkg-config (4.22.4 / 1.9.1) |
| Python GI | Gtk 4.0, Adw 1, Rsvg 2.61.3, GdkPixbuf available |
| xgettext / rsvg-convert | available |

| Tool | Status | Source |
|---|---|---|
| tesseract | present | /usr/bin/tesseract (eng, osd) |
| qpdf | present | /usr/bin/qpdf |
| gs | present | /usr/bin/gs |
| pdftoppm | present | /usr/bin/pdftoppm |
| ffmpeg | present | /usr/bin/ffmpeg |
| bwrap | present | /usr/bin/bwrap |
| flatpak | present | /usr/bin/flatpak |
| flatpak-builder | present | /usr/bin/flatpak-builder |
| mold | present | /usr/bin/mold |
| sccache | present | /usr/bin/sccache |
| wl-clipboard | missing | `sudo apt install -y wl-clipboard` |
| xclip/xsel | missing | `sudo apt install -y xclip` for the X11 clipboard backend |
