# Decisions

One entry per decision. Context, choice, alternatives, date.

## D-001: App ID

- Context: GTK/GApplication and Flatpak need a reverse-DNS ID.
- Choice: `io.github.abhijeet-rai.Ittai`. Defined in `crates/ittai-core/src/constants.rs`.
- Alternatives: `io.github.ittai.Ittai`, `com.github.abhijeetrai.Ittai`.
- Date: 2026-12-18

## D-002: License

- Context: The project is open source and needs clear reuse terms.
- Choice: `MIT OR Apache-2.0`. Files: `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`. Defined in `crates/ittai-core/src/constants.rs` and `Cargo.toml`.
- Alternatives: MIT only, Apache-2.0 only, GPL-3.0-or-later.
- Date: 2026-12-18

## D-003: Repository name

- Context: The project needs a repository and package name.
- Choice: `ittai`. Repository URL: `https://github.com/abhijeet-rai/ittai`. Defined in `crates/ittai-core/src/constants.rs` and `Cargo.toml`.
- Alternatives: `Ittai`.
- Date: 2026-12-18

## D-004: Workspace layout

- Context: The toolkit has several apps, shared libraries and tool packs.
- Choice: One Cargo workspace. Apps in `apps/` (host, dashboard, store, cli), libraries in `crates/` (core, ui, platform, storage, plugin-sdk, plugin-manager). Tool packs go in `tools/<pack>/`. Rust edition 2024, resolver 3, MSRV 1.85.
- Alternatives: Separate repositories, separate workspaces per app.
- Date: 2026-12-18

## D-005: Build profiles

- Context: Builds must stay fast on a mid-range laptop, and release binaries must be small.
- Choice: Dev profile uses `debug = 1`, `split-debuginfo = "unpacked"`, dependencies at `opt-level = 1`. Release profile uses `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`. Shared target dir in `.cargo/config.toml`. Iterate with `cargo check -p <crate>`. Release `opt-level` (`"s"` vs `3`) will be chosen by benchmark later.
- Alternatives: Default Cargo profiles, fat LTO in release.
- Date: 2026-12-18

## D-006: mold linker

- Context: mold is faster than the default GNU ld.
- Choice: Keep a commented mold target block in `.cargo/config.toml`. Enable it after mold is installed, then verify with `cargo build -p ittai-cli`.
- Alternatives: Always require mold, pass flags by hand.
- Date: 2026-12-18

## D-007: Dependency license allowlist

- Context: Every new crate needs a license check with cargo-deny.
- Choice: Add `deny.toml` with a permissive allowlist (MIT, Apache-2.0, BSD, ISC, MPL-2.0, Unicode-3.0, Zlib, BSL-1.0, CC0-1.0, Unlicense). Warn on multiple versions.
- Alternatives: Check licenses by hand each time.
- Date: 2026-12-18

## D-008: No product code in Phase 0

- Context: Phase 0 prepares the repo and rules.
- Choice: All crates are compile-ready stubs. No GTK code and no dependencies are added yet.
- Alternatives: Start the core crate now.
- Date: 2026-12-18

## D-009: Storage and translation dependencies

- Context: ittai needs local settings, SQLite state and translated strings.
- Choice: `rusqlite 0.44` (SQLite with the system library) for local state and migrations; `serde 1.0` with `derive` and `toml 1.2` for the settings file; `gettext-rs 0.9` for safe gettext bindings without `unsafe` in our code. All are MIT or Apache-2.0 compatible.
- Alternatives: Hand-written INI parser (fragile), raw SQLite C API (needs `unsafe`), custom translation lookup.
- Date: 2026-12-18

## D-010: GTK 4.22 CSS capabilities (tested)

- Context: The design system must use only CSS that the installed GTK accepts and renders.
- Choice: Tested on GTK 4.22.4 with a parser and pixel probe. CSS custom properties and `var()` work in `:root`, on classes and across providers for colors, lengths, shadows and gradients. `@define-color` and `alpha()` work. Modern `rgb(r g b / a)` slash syntax fails; use `rgba(r, g, b, a)`. `color-mix()` is unsupported. Layered `background-image` with `background-size` and `background-position` works and draws the gradient hairline. `filter` and `backdrop-filter: blur()` are real in GTK 4.22: the pixel probe showed the backdrop blurred behind a widget. `@media (prefers-reduced-motion: reduce)` works through `Gtk.CssProvider:prefers-reduced-motion`; `Gtk.Settings:gtk-interface-reduced-motion` exists since 4.22. `letter-spacing`, `outline` and `outline-offset` parse.
- Alternatives: Use only `@define-color` and solid borders (loses tokens, hairlines and blurred glass).
- Date: 2026-12-18

## D-011: Glass modes

- Context: Glass must look finished without blur and be honest about compositor limits.
- Choice: Build surfaces from translucent RGBA, tint washes, hairlines and shadows. `Auto` adds `backdrop-filter: blur(18px)` when GTK supports it and high contrast is off. `Translucent` keeps RGBA surfaces without blur. `Solid` swaps to opaque `*-solid` tokens with the same wash, hairline, shadow and gradients. Docs in `docs/design.md` state what each compositor can do.
- Alternatives: Depend on compositor blur (fails on GNOME), fake blur with static images.
- Date: 2026-12-18

## D-012: Palette, tokens and contrast

- Context: The visual direction is calm surfaces, sharp details, with indigo, violet, electric blue, cyan and amber.
- Choice: 8 px spacing grid, radius 10/14/20, three elevation levels, durations 120/200/320 ms with one easing curve `cubic-bezier(0.2, 0.8, 0.2, 1)`. Light and dark palettes are designed separately. `#6366F1` is never behind white text (4.47:1); primary button gradients use darker ends. All text and control contrasts were measured and pass WCAG AA; numbers are in `docs/design.md`.
- Alternatives: Invert one palette for both themes (poor contrast in light).
- Date: 2026-12-18

## D-013: Generated tool icon system

- Context: Hundreds of tools will need icons; drawing each by hand does not scale.
- Choice: 24 original 24 px glyphs with 1.75 px stroke, stored in `scripts/generate-icons.py`. The script generates `assets/icons/glyphs/*.svg`, symbolic `#2e3436` variants for `ittai-<name>-symbolic`, hicolor action icons and 64 px category-tinted tool tiles. Categories get CSS classes and gradients; `IconTile` in ittai-ui pairs the symbolic icon with a category tile.
- Alternatives: Hand-drawn per-tool PNGs (does not scale), external icon font (extra dependency, licensing).
- Date: 2026-12-18

## D-014: App icon artwork

- Context: ittai needs original artwork, readable at 16 px, with no stock metaphors.
- Choice: A deep indigo rounded square with two overlapping translucent glass panes, a faceted glass crystal, violet-blue-cyan iridescence and a small bright center point. Master `assets/branding/ittai.svg`, symbolic variant, PNGs 16 to 512 px and hicolor layout. The 16/48/256 renders are shown for feedback before locking the design.
- Alternatives: Three-petal prism (rejected: its symmetry read as a hexagram).
- Date: 2026-12-18

## D-015: Translation setup

- Context: All UI strings must be translatable from the start.
- Choice: `ittai_core::i18n` exposes `init`, `tr` and `tr_plural` over gettext with domain `ittai`. `scripts/extract-strings.sh` runs `xgettext` for `tr` and `tr_plural` into `po/ittai.pot` and merges existing `po/*.po` files.
- Alternatives: Hard-coded English strings, Rust-only i18n format.
- Date: 2026-12-18

## D-016: Storage layout

- Context: Settings and tool state must follow XDG and stay safe.
- Choice: `Paths` resolves `$XDG_CONFIG_HOME/ittai`, `$XDG_DATA_HOME/ittai`, `$XDG_CACHE_HOME/ittai` with `$HOME` fallbacks. `settings.toml` uses serde defaults and atomic temp-file replace. SQLite uses `PRAGMA user_version` migrations in transactions; migration 1 creates `favorites` and `activity`.
- Alternatives: Store files in the home directory (not XDG), ad hoc JSON (no comments, weaker defaults).
- Date: 2026-12-18

## D-017: One ToolSpec schema and launch tiers

- Context: 200+ tools and plugins need one description format and a packaging rule that keeps installs small.
- Choice: `ittai_core::tool::ToolSpec` is the only schema, serialized with serde. Fields: id, name, short_description, long_description, category, keywords, icon glyph, launch target (binary + args), file_types, quick_actions (id, label, arguments), capabilities (portals + binaries), single_instance, origin (builtin/plugin). `validate()` checks ids, required fields and duplicate quick action ids. Launch tiers: a tool becomes standalone only if it needs a heavy dependency or its own service; small category tools share one multicall binary `ittai-tools-<pack>` launched as `ittai-tools-<pack> run <id>`; plugins are external executables covered later. Each launch is its own process and exits when its window closes.
- Alternatives: One binary per tool (install bloat), one giant binary for all tools (long builds and coupling), plugins only.
- Date: 2026-12-18

## D-018: Generated tool index, no startup scans or database open

- Context: The launcher must find every tool quickly and load a single compact file.
- Choice: `cargo xtask index` discovers packages under `tools/`, builds their bins, runs `--print-spec` (JSON array per binary), validates specs and duplicate ids, and writes compact one-line `assets/index/tools.json` (version 1, sorted by id). `ittai_core::index::ToolIndex` embeds it with `include_str!`; `embedded()` parses and validates. Pack test `embedded_index_matches_pack_specs` compares the index with the real specs. The dashboard never scans tool directories and never opens SQLite at startup; the database opens lazily when All Tools is first shown or on launch.
- Alternatives: Runtime directory scan (slow, fragile), startup DB read (forbidden by design), hand-maintained index (drifts; test catches).
- Date: 2026-12-18

## D-019: Fuzzy search with nucleo-matcher and SQLite frecency

- Context: Search must handle names, keywords, categories and small typos with small dependencies and deterministic ranking.
- Choice: nucleo-matcher 0.3.1 (MPL-2.0, allowed in deny.toml) because it is small, fast, Unicode-aware and synchronous. Quality tiers: name and id slug 4,000,000, keywords 3,000,000, category 2,000,000, short description 1,000,000, long description 900,000, each plus matcher score. Single-token typo fallback uses optimal string alignment distance: 1 edit for 3-5 chars, 2 edits for 6+ chars; name/id 3,500,000, keyword 2,500,000, category 1,500,000 minus 100,000 per edit. Frecency = use_count * 0.5^(age_seconds / 604800) * 1,000,000 (7-day half-life), stored in SQLite table `tool_usage` (migration 2) and updated lazily on successful launch. Benchmarks (`cargo run --release -p ittai-core --example search_bench`, 6 queries x 200, release, 2026-12-18): 500 tools 1,126.1 ms total, 0.938 ms/search (938.4 us, 39,200 hits); 5,000 tools 10,410.0 ms total, 8.675 ms/search (8,675.0 us, 359,200 hits).
- Alternatives: Hand-written fuzzy scoring (worse Unicode and ranking), tantivy (heavy), SQLite FTS (no typo matching).
- Date: 2026-12-18

## D-020: Platform capability detection and ittai doctor

- Context: Tools need to know session, portals, layer-shell, clipboard options and binaries, with readable help for missing pieces.
- Choice: `ittai-platform` exposes `PlatformCapabilities` (serde), `detect()`, `cached()` with 30 s TTL, `render_doctor_report()` and per-item `install_hints()` for DistroFamily detected from `/etc/os-release`. Portal detection introspects `org.freedesktop.portal.Desktop` over session D-Bus via gio with an 800 ms timeout (all false when unavailable). Compositor comes from session env; layer-shell is true only for Wayland compositors with wlr-layer-shell (false on GNOME and X11). Clipboard options: X11 (`DISPLAY` + xclip/xsel), wlr data-control, ext data-control (wl-clipboard plus compositor protocol signatures), none. Binaries found on PATH; tesseract languages parsed from `--list-langs`. `ittai doctor [--json]` prints the report and install hints (apt/dnf/pacman/zypper, generic fallback). Checked on this machine 2026-12-18: wayland, ubuntu:GNOME, GNOME (Mutter), all 7 portals available, layer-shell unsupported, clipboard none (wl-clipboard missing), tesseract eng+osd, qpdf/gs/pdftoppm/ffmpeg/bwrap found; hints: layer-shell note and `sudo apt install -y wl-clipboard`.
- Alternatives: Hardcoded distro paths (brittle), calling portal request methods (side effects), filesystem-only portal guessing (does not reflect real interfaces).
- Date: 2026-12-18

## D-021: xtask index and new-tool scaffolding

- Context: Adding tools and regenerating the index must be mechanical and tested.
- Choice: `xtask` crate via `cargo xtask` alias. `index` builds packages under `tools/` and merges specs. `new-tool <pack> <id>` creates or extends `tools/<pack>`: Cargo.toml/main.rs/lib.rs for a new pack, marker-based registration comments in lib.rs, logic module with spec/headless stub and tests, UI module using ittai-ui ToolWindow/ThemeManager/tr/ToolWindow widgets, placeholder glyph SVGs, a TOOL_STATUS.md row and a dispatch arm. Tested in xtask unit tests on temporary directories.
- Alternatives: Declarative TOML descriptor per tool (duplicates Rust spec), external code generator.
- Date: 2026-12-18

## D-022: Plugin SDK stub and new dependencies

- Context: Plugins and tools should share types without duplicating them.
- Choice: `ittai-plugin-sdk` re-exports ToolSpec schema, contract parser, launch helpers, theme types, ThemeManager, widgets, ToolWindow and settings helpers (SettingsStore, load_theme_state, save_theme_state, theme_state_from_settings). Dependencies added: serde_json (index, JSON mode, doctor --json), nucleo-matcher (MPL-2.0), direct gio for portal introspection (already transitive via gtk4), serde derive in tools/core. No async runtime; unsafe remains forbidden.
- Alternatives: Plugin-only schema (forbidden duplicate schema), full plugin loader now (out of scope).
- Date: 2026-12-18

## D-023: First tool pack, About tool, pack vs standalone size

- Context: Prove the chain end to end and measure the launch tier sizes after the first tool exists.
- Choice: `tools/core` pack binary `ittai-tools-core` with About ittai (`about`, System, star glyph, pack tier, no file types). `run about --json` returns version/license/authors/toolkit/privacy; file arguments are rejected with exit 2; `--print-spec` returns its spec array. All Tools launches it from the embedded index as a separate process (sibling binary resolution falls back to PATH), reaps the child on a waiter thread, records usage, refreshes frecency and shows a toast. Closing the About window exits with code 0 (verified directly and when launched from the dashboard).
- Size measurement 2026-12-18, release profile (thin LTO, strip, panic abort), Rust 1.100.1: pack `ittai-tools-core` = 505,744 bytes (494 KiB); standalone About example (About window entry only, no run/print-spec CLI) = 447,376 bytes (437 KiB). With one tool the pack carries ~58 KiB for shared CLI/dispatch/print-spec; each further tool adds only its code to the pack while a standalone repeats its entry and process per tool. The GTK/libadwaita stack is dynamically linked and shared by both. Measurements were taken with `cargo build --release -p ittai-tools-core --bin ittai-tools-core --example standalone_about`.
- Alternatives: Measuring debug binaries (dominated by symbols), shipping one tool now (not enough data); the standalone measurement is honest about excluding full contract CLI, so the pack overhead is an upper bound.
- Date: 2026-12-18

## D-024: Dashboard pages, live theme persistence and startup behavior

- Context: Wire the 7-page dashboard to the real index and theme settings while keeping startup fast and private.
- Choice: One AdwApplication window with sidebar ListBox (Home, All Tools, Plugin Store, Installed Plugins, Favorites, Recent Activity, Settings), empty states for unimplemented pages, brand mark + app icon, keyboard focus starting in the sidebar, and accessible labels. Home reads only the embedded index. All Tools loads usage lazily when shown (first DB open, verified no data dir exists at startup before visiting All Tools), searches with frecency, and launches tools with a toast. Recent Activity reads `tool_usage` lazily on visit. Settings applies theme/accent/glass/reduced-motion live through ThemeManager::with_persist writing settings.toml; verified Light -> Dark changes the window and writes `theme = "dark"`. Screenshots via offscreen `WidgetPaintable` + CairoRenderer (`cargo run -p ittai-dashboard --example screenshot`), saved under `docs/screenshots/` for light/dark Home and All Tools/Settings.
- Alternatives: Opening SQLite at startup (forbidden), applying theme only after restart.
- Date: 2026-12-18

## D-025: Simple app icon replaces the prism artwork

- Context: User asked for a simpler app icon and to finish the icon install step.
- Choice: Master `assets/branding/ittai.svg` is a rounded indigo-to-cyan square with one lowercase `i` mark (bright dot and rounded stem). Symbolic variant uses the same dot and stem. Rendered PNGs at 16, 24, 32, 48, 64, 128, 256 and 512 px plus scalable/symbolic SVGs. `scripts/install-icons.sh` copies the hicolor layout to `~/.local/share/icons/hicolor`, installs the desktop entry and runs `gtk-update-icon-cache -f -t`. Verified: `desktop-file-validate` exit 0; `Gtk.IconTheme` lookup resolves `io.github.abhijeet-rai.Ittai` to the installed 256 px PNG; icon visible in the sidebar/window screenshots; `gtk-launch io.github.abhijeet-rai.Ittai` starts the dashboard. Shell app-grid visual capture is a documented limitation (shell screenshot API not usable from this session); installed layout, cache, desktop entry and theme lookup are verified.
- Alternatives: Keep the earlier prism/crystal artwork (rejected: too busy at small sizes and user asked for simple), logo text (fails at 16 px).
- Date: 2026-12-18

## D-026: Translation coverage check and string extraction

- Context: xgettext now exists; UI strings must not bypass the translation function.
- Choice: `scripts/extract-strings.sh` scans `apps/`, `crates/` and `tools/` from the workspace root so POT references are relative; ran it with xgettext and produced `po/ittai.pot` (105 message entries). Added `crates/ittai-core/tests/translation_check.rs`: scans non-test Rust sources for raw string literals in common GTK text constructors/setters (`Label::new(Some("...`, `Button::with_label("...`, `set_label`, `set_title`, `set_placeholder_text`, `set_tooltip_text`, `set_text`, `set_markup`, `set_subtitle`) and fails with file/line. Brand literals `ittai` and `Ittai` are the only allowed exceptions. A second test proves the scanner flags `Label::new(Some("Hello"))` and allows `Some(&tr("Hello"))`.
- Alternatives: xgettext alone (does not fail when a direct literal is added), regex on POT contents (misses unextracted literals).
- Date: 2026-12-18

## D-027: Lazy dashboard pages, keyboard navigation and live theme following

- Context: Prompt 1 requires pages built lazily, honest notices, full keyboard navigation and live persistent theme/glass switching including open tool windows.
- Choice: Dashboard `build_page` constructs a page only when its sidebar row is selected and caches it. Plugin Store, Installed Plugins and Favorites use `placeholder_page`: a `CapabilityNotice` naming the missing dependency (plugin manifest/loader; tool detail page and star action) plus an `EmptyState`. Sidebar starts with focus on the first row; an EventControllerKey on the list handles Up/Down/Home/End and a window controller handles Ctrl+1..7. Widgets gained accessible labels (Card "Card panel", SectionHeader title/subtitle, PrimaryButton/button visible label, ToggleRow row + switch). `ThemeManager` gained `ThemeWatch`/`watch_theme_file`, and `ittai-plugin-sdk::watch_theme` reloads changed settings from the directory monitor. About and the new-tool template call `load_theme_state()` and `watch_theme(...)`, so open tool windows follow dashboard theme/glass changes.
- Verification: Xvfb X11 isolated run: Down key moved Home -> All Tools and created the lazy DB; Ctrl+3 opened Plugin Store placeholder; dashboard PID 291845 spawned About PID 291937; switching Settings System -> Light updated `settings.toml`, changed dashboard luminance 36.6 -> 241.3 and About luminance 34.7 -> 239.1 with the same PIDs; switching back to Dark restored About to 34.7; glass `translucent` persisted; closing About left only dashboard, closing dashboard left no processes; direct About close exit code 0.
- Alternatives: Eagerly building all pages (wastes startup time and risks DB/index work), polling settings timers (misses atomic renames/faster feedback), cross-process D-Bus theme service (more moving parts for one settings file).
- Date: 2026-12-18

## D-028: Widget gallery and screenshot matrix

- Context: Every ittai-ui widget must be inspectable in every theme and glass mode.
- Choice: `crates/ittai-ui/examples/gallery.rs` builds all widgets (Card variants, ToolCard, SectionHeader, SearchEntry, Toast auto-shown plus button, EmptyState, CapabilityNotice, PrimaryButton, button, ToggleRow, icon tiles) with live Theme and Glass dropdowns plus Reduce motion, and supports offscreen `--theme system|light|dark --glass auto|translucent|solid --out file`. `docs/screenshots/` holds 27 dashboard images (`dashboard-<page>-<theme>-<glass>.png` for home/all-tools/settings), 9 gallery images (`gallery-<theme>-<glass>.png`) and one Wayland probe (`wayland-probe-all-tools-dark-auto.png`). Image diffs confirm glass and theme images differ; system resolves to desktop `prefer-dark` so system matches dark. `docs/design.md` documents classes, accessible labels and screenshot names.
- Alternatives: Screenshot only one mode, or hand-written HTML mockups (not the real GTK widgets).
- Date: 2026-12-18

## D-029: Plugin SDK re-exports used by about and tool scaffolding

- Context: Prompt 2 item 8 requires the SDK to re-export ToolSpec, theme and launch helpers, with About ittai using them; item 7 requires scaffolded UI to compile.
- Choice: `tools/core` depends on `ittai-plugin-sdk` instead of direct core/ui imports. About schema/contract/launch/theme imports come from the SDK; `about::json_command()` uses `command_for`; About UI uses `ThemeManager`, `load_theme_state` and `watch_theme`. SDK also re-exports `ToolIndex` and `ThemeWatch` and has tests for crates/helpers. `xtask` templates now generate packs depending on `ittai-plugin-sdk`, with a UI module using the re-exported ittai-ui widgets and live theme watch. Verified in a scratch copy: `cargo run -p xtask -- new-tool demo sample-tool`, `cargo check -p ittai-tools-demo --all-targets`, `cargo test -p ittai-tools-demo` all passed.
- Alternatives: Keep direct crate imports in About (does not prove SDK surface), scaffold plain module without compiling (rejected by the "compiles" requirement).
- Date: 2026-12-18

## D-030: Performance documentation and latest search numbers

- Context: Search benchmark numbers need to be recorded with machine, profile and method.
- Choice: Added `docs/performance.md` with machine (Ubuntu 26.04.1, Linux 7.0.0-43-generic x86_64, 12th Gen Intel Core i5-1235U, 12 logical CPUs, 14 GiB RAM, rustc/cargo 1.100.1), release profile (thin LTO, codegen-units 1, panic abort, strip, opt-level 3), method (`cargo run --release -p ittai-core --example search_bench`, 6 queries x 200 iterations, 500/5,000 synthetic tools, warm-up, single-threaded, includes sorting/allocations) and verbatim output: 500 tools 1,126.8 ms total / 0.939 ms per search / 939.0 us; 5,000 tools 10,843.8 ms total / 9.037 ms per search / 9,036.5 us. D-019 remains the earlier run; difference is run-to-run variation (~4 percent at 5,000).
- Alternatives: Update D-019 in place (loses history).
- Date: 2026-12-18

## D-031: Verification limits on this desktop (documented, not stubbed)

- Context: Step 6 requires Wayland and X11 verification, icon in shell and clean process exit; some desktop interfaces are restricted.
- Choice: Interactive automation (clicks, keys, window move, PID/theme switch) ran on an isolated Xvfb X11 display using the local Xvfb binary (xvfb-run is not installed). The real Wayland session was verified by launching the dashboard (`GDK_BACKEND=wayland`): it stayed running with no errors and no DB at startup, stopped on SIGTERM, and the offscreen screenshot example produced `wayland-probe-all-tools-dark-auto.png`. GNOME Shell screenshot access is not granted to unprivileged callers here, so the shell app-grid icon is verified through installed hicolor files, icon-theme cache, desktop entry validation, `gtk-launch` and `Gtk.IconTheme` lookup rather than a   shell screenshot. `wl-clipboard` and `xclip`/`xsel` are missing; `ittai doctor`
  reports Clipboard backend `none` with apt hints instead of pretending a
  backend works.
- Alternatives: Fake shell capture or mock clipboard (forbidden by AGENTS rules); demanding the user install tools before recording the limitation (no, the task asks to document what cannot work).
- Date: 2026-12-18

## D-032: Prompt 2B rules, plumbing and launcher result providers

- Context: Prompt 2B closes architecture gaps before later tool work: GUI-free tool logic, privacy-safe logging, a real check gate, honest performance budgets and a bounded launcher provider API.
- Choice: `AGENTS.md` now requires GUI-free tool logic (no gtk/adw), no slow work on the GTK main thread, input size/depth limits with proper errors, PSS from `/proc/<pid>/smaps_rollup` and monotonic-clock latency with noted machine state, `GtkListView` for large lists, `ittai-fileops` for user-file changes, and no clipboard/file/note contents in logs (paths only at debug). `ittai-storage::Paths` adds `state_dir` (`$XDG_STATE_HOME/ittai`, fallback `~/.local/state/ittai`) and `log_file()`; `ittai-storage::logging` provides `LogLevel`/`Logger` with `ITTAI_LOG`, 128 KiB size-based rotation to `ittai.log.1`, and tests. About logic moved to the GUI-free crate `tools/core-logic` (`ittai-core-logic`, depends on `ittai-core` only); `tools/core` (`ittai-tools-core`) holds the UI and SDK use. `xtask new-tool` scaffolds `tools/<pack>-logic` if missing, writes the logic module/tests and spec markers there, and writes the UI module (`run_request`, live watch) and dispatch arm in `tools/<pack>`. Existing `deny.toml` is used by `cargo xtask check`, which runs fmt, clippy with `-D warnings`, tests, `cargo deny check`, and a marker scan for TODO/FIXME/`unimplemented!`/`todo!`/"coming soon" in shipped dirs; `xtask/allowlist.toml` accepts entries only with a non-empty reason. CI now runs `cargo xtask check`. `perf-budget.toml` leaves all values empty; `cargo xtask perf` prints `not measured` for each unset field and never computes numbers. `ittai-core::provider` adds `ResultProvider`, `LauncherResult`, `LauncherAction`, `query_within_budget` (5 ms budget, empty result on overrun) and `ToolIndexProvider` as the first provider with tests.
- Tooling note: `cargo-deny` 0.22.3 was installed with `cargo install cargo-deny --locked` in the user cargo home because Ubuntu has no apt package for it; CI installs it with `taiki-e/install-action`. `toml` is already a workspace dependency (used by `ittai-storage`); `xtask` reuses it for the allowlist and perf budget, so no new crate is added.
- Alternatives: Keeping About logic inside the UI crate (violates GUI-free rule), putting logic in ittai-plugin-sdk (it re-exports gtk/adw widgets), shell-only marker grep (harder to test allowlist reasons), and filling perf budgets with placeholder values (forbidden by the honesty rule).
- Date: 2026-12-18

## D-033: Host, launcher modes, CLI, D-Bus IPC, shortcuts and autostart

- Context: Prompt 3 needs a background host that costs almost nothing when idle, a fast launcher that never opens the dashboard, a GTK-free CLI, a stable cross-process contract, global shortcut and autostart with honest portal handling, and measured defaults.
- Choice: `apps/ittai-host` is a plain `gio::Application` (single instance, headless start, `app.hold()` guard, SIGTERM/SIGINT through `glib-unix`, GTK initialized only for a resident launcher). It tracks tools as `(pid, tool id, start time)` with `gio::Subprocess`, reaps them asynchronously, leaves them running on `quit`, and updates frecency in a worker thread after spawn. `crates/ittai-ipc` is a new gio/glib-only crate that holds the app IDs, action names, parameter helpers and JSON state. App ID scheme: dashboard `io.github.abhijeet-rai.Ittai`, host `.Host`, spawned launcher `.Launcher`, tools `.Tools.<Pack>.<Tool>`. Actions are `toggle-launcher` `(xs)`, `show-launcher` `(xs)`, `hide-launcher`, `open-dashboard` `s`, `launch-tool` `(sas)`, `launch-quick-action` `(ssas)`, stateful `list-running` (JSON `{protocol: 1, tools}`), `reload-index`, `quit`, plus `bind-shortcut`, `rebind-shortcut`, stateful `shortcut-status`. The dashboard adds `open-page` `s` and reads `ITTAI_OPEN_PAGE`. The contract and unpackaged D-Bus service instructions are in `docs/ipc.md`; `packaging/io.github.abhijeet-rai.Ittai.Host.service` enables activation. `apps/ittai-launcher` (library plus spawned binary) has a compact undecorated window, immediate entry focus, per-keystroke provider queries (`query_within_budget` over `ToolIndexProvider`), arrow selection, Enter launch, Escape dismiss, Ctrl+1..9 pick, Tab/Shift+Tab quick actions, row icon/name/description/origin badge, hint bar, frequent/recent empty-query view, and latency logging from the monotonic timestamp to focused input. It never opens the dashboard. An optional `layer-shell` cargo feature calls `gtk4-layer-shell` only when platform detection says layer-shell exists; on GNOME it uses a normal window. There are no positioning hacks or global key hooks.
- New dependencies and crates: `ittai-ipc` (gio/glib/serde/serde_json) avoids duplicating action names and keeps the CLI GTK-free (`ldd target/debug/ittai` shows only gio/glib; `cargo tree -p ittai-cli` has no gtk). `ittai-portals` wraps `ashpd 0.14.3` with `async-io`, `background` and `global_shortcuts`, owns the XDG autostart fallback and per-desktop shortcut help. `apps/ittai-launcher` is a new app crate for the spawned launcher mode; `glib-unix 0.22.8` handles signals; `gtk4-layer-shell 0.8.1` is optional behind the `layer-shell` feature. `ittai-platform` exposes a `gio::Notification` helper (`notification`, `send_notification`, `withdraw_notification`). `ittai-cli` uses direct `gio 0.22.11`. No new IPC library is used.
- Shortcut and autostart behavior: the host asks the GlobalShortcuts portal for `CTRL+ALT+space`, publishes real `idle/binding/bound/refused/unavailable/error` status, and re-binds by opening the portal configure dialog. When the portal is missing, Settings > General shows `CapabilityNotice` with exact desktop steps and `docs/shortcuts.md` has copy-paste steps for GNOME, KDE, Sway, Hyprland, i3, XFCE, Cinnamon, MATE and COSMIC. Autostart uses the Background portal first and reports the real result including refusal; an XDG autostart file is written only when the portal is unavailable or returns an error. Dashboard closing obeys `dashboard.close_behavior` (`quit` default, or hide to background). Launcher mode is `launcher.mode` (`spawned` default, or resident).
- Measurements (2026-12-18, same i5-1235U/14 GiB Ubuntu 26.04.1 machine, release build, Xvfb X11, private bus, no compositor, isolated XDG dirs, one `xmessage` behind):
  - Spawned + cairo: host idle PSS 11.73 MiB, host visible 9.56 MiB, launcher visible 73.59 MiB, total visible 83.15 MiB, first toggle 311.1 ms, tenth 177.7 ms.
  - Resident + cairo: host idle PSS 77.45 MiB, visible 77.38 MiB, first toggle 277.9 ms, tenth 22.2 ms.
  - Spawned + ngl: idle 11.40 MiB, total visible 186.21 MiB, first 340.7 ms, tenth 193.8 ms (GTK warns the renderer was renamed to `gl`).
  - Spawned + vulkan: idle 11.60 MiB, total visible 195.29 MiB, first 2053.4 ms, tenth 187.5 ms; GTK fails to realize `GskVulkanRenderer` on the Xvfb surface and falls back.
  - Resident + ngl: idle 182.56 MiB, first 1893.1 ms, tenth 32.4 ms. Resident + vulkan: idle 189.82 MiB, first 1904.8 ms, tenth 30.5 ms; realization failed here too.
  - All first/tenth logs reported `focused=true active=true`. Full table and method are in `docs/performance.md`.
  - Default choice: `spawned`, because host idle PSS is about 6.6 times lower (11.73 vs 77.45 MiB) while visible total is only about 7.5 percent higher (83.15 vs 77.38 MiB) and steady-state latency stays under 200 ms (177.7 ms vs 22.2 ms for resident). Resident remains selectable for lower latency. The renderer is left to GTK/default; `cairo` is the only clean renderer in this software Xvfb environment.
  - `perf-budget.toml` now records host idle PSS 11.73 MiB, launcher toggle latency 177.7 ms (tenth call), `ittai-dashboard` 2,629,776 bytes and `ittai-tools-core` 747,440 bytes. Tool cold start and total install size stay unset (`not measured`).
- Verification: `cargo xtask check` passes (fmt, clippy `-D warnings`, workspace tests, `cargo deny check`, marker scan). `ittai-host/tests/ipc.rs` exercises activation, actions, tool spawn/reap and quit-leaves-tools on a private bus. Xvfb interaction checked launcher over another app, Escape dismiss, typing, Enter launch, Tab quick action, separate tool PID and `ittai ps`; the dashboard was not running. CLI help/version/list/search JSON were checked on a clean env. `ittai-launcher --features layer-shell` compiles against local `gtk4-layer-shell 1.3.0` headers. Not tested: portal confirmation/refusal dialogs on the live desktop, global shortcut focus on real desktops, layer-shell runtime placement, Background portal autostart acceptance, dashboard close-behavior and Settings visual review on a live desktop.
- Alternatives: Extra IPC socket/library (rejected: GApplication actions already use the session bus and gio is already present); one binary for host and launcher (would keep GTK resident and raise idle memory); forcing a renderer (rejected: GPU desktops differ, measurements here are software-rendered); writing an XDG autostart file after portal refusal (rejected: would hide the user's choice).
- Date: 2026-12-18

## D-034: Shared tool helpers and calculator parser (own parser)

- Context: Prompt 4 needs six everyday tools and shared window behavior. The calculator parser can be written in the pack or taken from a crate such as `fend-core`, and the choice must consider binary size and behavior.
- Choice: Write the recursive-descent parser and evaluator in `ittai-essentials-logic` (no new crate for the calculator). Measured on 2026-12-19 with a temporary release build (`lto = "thin"`, `strip = true`, `panic = "abort"`, rustc 1.100.1, x86_64): a small binary calling `ittai_essentials_logic::calculator::eval_default` is 648,568 bytes; the same binary calling `fend-core 1` is 1,687,328 bytes (about 2.6 times larger). Behavior also differs: `fend-core` evaluates `200 + 10%` to `200.1`, but the required percent rule is `220` for `200 + 10%`. The own parser gives `0.1 + 0.2` = `0.3` (10-decimal display rounding), `200 + 10%` = `220`, `200 - 10%` = `180`, `200 * 10%` = `20`, `200 / 10%` = `2000`, and reports errors with character position (`1 + * 2` at position 4). It has depth (96) and length (4096 chars) limits, and a 20,000-input randomized test checks no panics.
- Shared helpers added to `ittai-ui::tool_support` (re-exported by `ittai-plugin-sdk`): `ToolSettings` (per-tool JSON in `$XDG_CONFIG_HOME/ittai/tools/<tool-id>.json`, atomic save), `remember_window_size` (per-tool window size memory, saved on close), `ToolWindow` header quick action buttons, `install_standard_shortcuts` (Ctrl+W close, F1 help, Ctrl+, preferences), `copy_to_clipboard` with `Toast`, `show_help_dialog`, `open_preferences_window`, `accept_text_drop` and `accept_file_drop`. New dependencies: `ittai-ui` now depends on `ittai-storage` (already in the workspace) and `serde_json` (already in the workspace) for tool settings; no new crate version was added.
- Alternatives: `fend-core` (rejected: 2.6 times larger binary and different percent semantics), `evalexpr`/`meval` (same extra dependency cost, no exact percent semantics).
- Date: 2026-12-19

## D-035: World Clock time zone source (system tzdata via jiff)

- Context: Prompt 4 requires an ADR that chooses between the system time zone data and an embedded time zone database, based on measured binary size and behavior.
- Choice: Use `jiff 1.1.1` with `default-features = false, features = ["std", "tz-system", "tzdb-zoneinfo"]`. This reads the system zone database (`/usr/share/zoneinfo`, including `zone.tab` for the lazy list of IANA zone names) and does not embed a database. Measured on 2026-12-19 with a release probe example compiled in this worktree (release profile: thin LTO, `codegen-units = 1`, `panic = "abort"`, `strip = true`, rustc 1.100.1, x86_64): the same probe binary with system zoneinfo is 679,832 bytes; with `tzdb-bundle-always` (embedded database, no zoneinfo) it is 905,280 bytes. Embedding adds 225,448 bytes (about 33 percent more). Both probes printed `2026-12-19 14:11 IST` for `Asia/Kolkata`. Behavior: system zoneinfo follows distribution tzdata updates without a rebuild; if a system has no zone database, `load_iana_zones` returns a clear error and the bundled city list still works for the 56 bundled cities. The probe example was removed after measurement.
- Justification for new crate: `jiff` is a pure-Rust time zone and date-time library with IANA zone parsing and system zoneinfo support; `deny.toml` license check passes (Unlicense/MIT).
- Alternatives: `tzdb-bundle-always` (rejected: 225,448 bytes larger and needs a rebuild for tzdata updates), chrono-tz (embeds the full database as Rust code, larger), hand-parsing TZif files (more code and risk for the same result).
- Date: 2026-12-19

## D-036: Pomodoro timer process and direct gio dependency

- Context: Prompt 4 requires a running Pomodoro timer to survive window close with a headless process that keeps only a timeout and notifications, reopening to attach, exiting when the session ends, and daily focus stats in SQLite.
- Choice: The tool window saves `TimerState` to `$XDG_STATE_HOME/ittai/pomodoro/state.json` (atomic rename) and spawns `ittai-tools-essentials run pomodoro --timer-daemon --work=.. --short=.. --long=.. --every=..`. The timer process locks with `daemon.pid`, polls the state file every 250 ms, sleeps until the phase end, sends notifications through a `gio::Application` with `ittai_platform::send_notification`, records completed focus minutes in `$XDG_DATA_HOME/ittai/pomodoro/stats.db` (SQLite, WAL, synchronous FULL), advances to the break, and on break end writes the idle state and exits. Closing the window while running shows a Keep running / Stop timer / Cancel dialog. On reopen, the window reads the state file and restarts the timer process if it is missing. `tools/essentials` lists `gio 0.22.11` directly so the headless timer can register a `gio::Application` for notifications; `gio` is already a dependency of gtk4 in the workspace, so no new crate enters the lockfile. The native chart is a `gtk::DrawingArea` with Cairo bars and GTK labels below, using the cairo re-export from gtk4.
- Alternatives: keeping the GTK window alive after close (violates close behavior and costs memory), a systemd user timer (extra service and install step), a D-Bus timer service in the host (host must stay minimal and tools are separate processes).
- Date: 2026-12-19

## D-037: Safe file operations crate and plan model

- Context: Prompt 5 requires one file-operation layer for every destructive tool: build and validate a plan without touching disk, preview it, apply only after confirmation, keep an undo journal in SQLite, support whole-plan Undo, send removals to the Trash through gio, and never modify originals in place.
- Choice: New crate `crates/ittai-fileops` (`ittai-fileops`). `Plan` holds `Operation::{Rename, Move, Trash, CreateDir}`; `validate_plan` checks missing sources, same path, invalid or over-255-byte names, destination collisions, existing destinations, missing or read-only folders, moving a folder into itself, cross-volume moves (warning), case-only renames (warning) and volumes without a Trash folder. `schedule_plan` computes the physical order without disk writes: CreateDir runs first, swaps and cycles get temporary names, moves into vacated paths run after the freeing step, cross-volume moves become a chunked copy then a Trash step. `apply_plan` requires `confirmed = true`, re-validates, checks a cancel flag between steps and inside 64 KiB copies, stops on the first error with a partial-state report, and writes each completed step to `$XDG_DATA_HOME/ittai/fileops/journal.db` (plans and steps tables, WAL, synchronous FULL). `Journal::undo` reverses steps in reverse order and marks the plan undone or undo-partial. Trash uses `gio::File::trash`; `trash_supported` refuses volumes whose device differs from the home Trash device and that have no `.Trash/<uid>` or `.Trash-<uid>` folder, with a clear message. Trashed files are located by matching the freedesktop `Path=` entry in `.trashinfo` so Undo can restore them. Tests: 7 unit tests, 150 random rename/move plans restored exactly, and 30 random Trash plans restored exactly in a child process with a temporary `XDG_DATA_HOME`. New dependencies: `gio` already in the workspace (used through gtk4); `rusqlite`, `serde`, `serde_json` already in the workspace. No new third-party crate.
- Alternatives: raw `std::fs::remove_file` for deletion (forbidden by file safety rules and loses Trash), shelling out to `gio trash` (extra process, parsing output), recording only whole-plan snapshots for Undo (bloats the journal and cannot restore swapped names reliably).
- Date: 2026-12-19

## D-038: Dependencies for the file tools

- Context: Prompt 5 needs regex replacements, TOML organizer rules, local dates and full content hashing for duplicate detection.
- Choice: `tools/files-logic` adds `regex 1.13.2` (bulk renamer regex replace with captures), `toml 1.2.3` (organizer rule file parse and write), `jiff 1.1.1` (modified-date formatting in local time; already in the workspace lockfile from earlier prompts) and `blake3 1.8.9` (new crate, pure Rust, no runtime deps except `arrayvec` and `constant_time_eq`; MIT/Apache-2.0/CC0-1.0, allowed by `deny.toml` checked with `cargo deny check`). `serde`, `serde_json` and `ittai-core` were already workspace dependencies. MIME typing for organizer rules uses a small extension table in the logic crate instead of a MIME database crate, and EXIF capture dates use a bounded built-in JPEG/TIFF DateTimeOriginal parser with a 1 MiB read limit instead of an EXIF crate.
- Alternatives: `walkdir` for folder walks (custom parallel walk gives thread cap, cancel, progress and one-filesystem control), a MIME library (pulls a large database and shared-mime-info dependency), an EXIF crate (adds dependencies for one tag).
- Date: 2026-12-19

## D-039: Quick tools storage, color gathering and portal fallback

- Context: Color Picker needs recent colors and named palettes, Emoji Picker needs favorites and recents, and QR Studio needs optional history, all with honest behavior when desktop portals or clipboard features are missing.
- Choice: Each tool keeps its own SQLite file under `Paths::data_dir/quick` (`colors.db`, `emoji.db`, `qr.db`) through `rusqlite 0.44.0`, which was already used by `ittai-storage` and `ittai-fileops`. Color Picker calls the xdg-desktop-portal `PickColor` method through `ittai-portals::pick_color()` using `ashpd 0.14.3` feature `screenshot`; when the portal call fails, the window shows a CapabilityNotice and keeps manual HEX entry and `gtk::ColorDialog` working. The GTK color dialog is used directly from `gtk4 0.11.5` and needs no portal. Recent colors are capped at 24; palettes are rebuilt after each change; GPL export follows the GIMP palette header and plain export writes `#RRGGBB` lines. Palette colors are replaced by hex on re-add so duplicates do not pile up.
- Alternatives: storing colors in a JSON file (no ordering or queries), using the portal color dialog for the fallback (defeats the fallback when portals are unavailable), or requiring a portal for all color entry.
- Date: 2026-12-19

## D-040: Bundled compact emoji dataset and lazy loading

- Context: Emoji Picker must search emoji by name and keywords plus special characters, math symbols, arrows, currency and Latin extensions without a heavy runtime download.
- Choice: Bundle a single TSV file `tools/quick-logic/data/emoji.tsv` with 2584 entries in 96,710 bytes (about 94 KiB of source, compiled into the binary). It was generated once with Python `unicodedata` and covers Smileys & People, Animals & Nature, Food & Drink, Activity, Travel & Places, Objects, Symbols, Special characters, Math, Arrows, Currency and Latin, with extra search keywords for common emoji. Columns are character, lower-case name, comma-separated keywords and category. Parsing happens once on first use through `OnceLock`; the headless and UI search functions share the same `ittai_quick_logic::emoji::search` / `search_with` API so the launcher can show emoji results later. Skin tones are applied from an explicit `TONE_CAPABLE` base list so modifiers are not appended to symbols that have no tone variants.
- Alternatives: full Unicode emoji-test plus CLDR annotation data (larger and needs a generation step from network data), an emoji crate with a large generated table (more code and compile time), or fetching data at runtime (requires network and breaks offline use).
- Date: 2026-12-19

## D-041: QR encoding, decoding and image dependencies

- Context: QR Studio needs reliable QR generation with selectable error correction, PNG and SVG output at a chosen size, and scanning from image files and clipboard images without a heavy imaging stack.
- Choice: Add `qrcode 0.15.0` (features `std`, `svg`, no image dependency) for the matrix and SVG, `rqrr 0.11.0` with default features off for decoding, and `png 0.18.1` for PNG encode and decode in the logic crate. PNG output is drawn directly from the matrix with a 4-module quiet zone and whole-module scaling clamped to 32..=4096; SVG uses the crate renderer with a minimum size. The scanner accepts RGBA pixels from `gdk-pixbuf` (image files, through the UI crate) and PNG bytes from the clipboard texture, with hard limits of 20 MiB input, 4096 pixels per edge and 16 million pixels so untrusted images cannot allocate without bound. No image, OpenCV or ZXing native dependency is added. `cargo deny check` passes with these crates.
- Alternatives: a full QR crate with image support (pulls image and encoder crates not needed here), shelling out to `zbarimg` (external tool dependency), or using GStreamer for image decoding (heavy for file and clipboard scans).
- Date: 2026-12-19

## D-042: Webcam QR scanning stays out of the default install

- Context: Webcam scanning needs PipeWire or GStreamer camera access, which is a large runtime and build dependency for a single feature. Screen-region scanning is scheduled after Prompt 8.
- Choice: Do not bundle PipeWire/GStreamer camera support now. The QR Studio scan section shows a CapabilityNotice that states the dependency cost, says camera scanning is planned as an optional official plugin, and says screen-region scanning is wired after Prompt 8. Image-file scanning and clipboard-image scanning work now with the shared scanner. The UI does not simulate or fake a camera preview.
- Alternatives: pulling GStreamer or PipeWire into the default build (dependency cost not justified for one optional flow), a hidden external helper (unreliable packaging), or removing the scan section (less honest about the planned path).
- Date: 2026-12-19

## D-043: System Monitor reads /proc and /sys directly; rustix only for statvfs

- Context: The standalone System Monitor should read kernel facts directly and avoid unsafe code; filesystem usage still needs `statvfs`.
- Choice: New crates `tools/monitor-logic` (`ittai-monitor-logic`, GUI-free) and `tools/monitor` (`ittai-monitor` standalone binary, not `ittai-tools-*`, so `ToolSpec::tier()` is Standalone). CPU, memory, swap, uptime, load average, mounts, network counters, hardware facts and process data are parsed directly from `/proc` and `/sys` with bounded reads and no `unsafe`. Disk usage calls safe `rustix::fs::statvfs` using `rustix 1.1.6` feature `fs`; `libc` is not added and no `unsafe` is allowed by the workspace lint. Process CPU uses `/proc/<pid>/stat` utime+stime with Linux USER_HZ 100 and starttime to avoid pid-reuse errors; RSS uses pages * 4 KiB. Ending a process re-checks that the pid is greater than 1, is not the monitor itself and is owned by the current uid from `/proc/self/status`, then sends SIGTERM through the `kill` command; no root is used. The Processes page hides the list and shows a CapabilityNotice when `FLATPAK_ID` or `/.flatpak-info` is present, because the Flatpak pid namespace limits `/proc` (verified with bwrap and `FLATPAK_ID`). Refresh runs on a 100 ms timer but collects only when the window reports both visible and active (focused), at the configurable 0.25..10 s interval; idle measurement is available with `--idle-measure <seconds>`.
- Alternatives: adding `sysinfo` or `procfs` crates (more dependencies than the direct readers need), `libc` for `kill` and `statvfs` (unsafe and extra crate), reading `ps`/`df` output (slower, locale-dependent), or refreshing on a timer regardless of focus (wastes CPU when hidden).
- Date: 2026-12-19

## D-044: Emoji auto-paste is X11 + xdotool only and detected honestly

- Context: Wayland has no general mechanism for a background picker to inject text into the previously focused window.
- Choice: `detect_autopaste` checks `XDG_SESSION_TYPE`/`WAYLAND_DISPLAY`, `DISPLAY` and whether `xdotool` exists in PATH. Only X11 with a display and xdotool reports `available = true`; then the window enables an opt-in auto-paste checkbox that sends `xdotool key ctrl+v` after copying. On Wayland, on missing DISPLAY and without xdotool the checkbox is disabled and the UI shows the specific reason, including that the character is only copied to the clipboard. Selecting always copies. The details are in the tool description and this record; no synthetic paste path is claimed.
- Alternatives: always enabling auto-paste (fails silently on Wayland and most X11 setups), adding a uinput/ydotool dependency (needs system permissions and is not portable), or omitting auto-paste entirely (the prompt asks for a supported mechanism where one exists).
- Date: 2026-12-19

## D-045: Shared tool runtime, `--dump-widgets` and `cargo xtask smoke`

- Context: Prompt F1 found six essentials tool windows with a header and empty content. Each built `ToolWindow::new(app, title, &placeholder)` and then tried `window.child().downcast::<adw::ToolbarView>()` to replace the placeholder. `AdwApplicationWindow` wraps content internally, so the downcast failed silently and the placeholder stayed. Earlier status reports missed it because no test checked rendered content or widget count.
- Choice: `ToolWindow` stores its `adw::ToolbarView` at construction and exposes `set_content` and `set_error`; all six essentials use `set_content`. Every tool runs through `crates/ittai-ui/src/tool_runtime.rs::run_tool_application`, which owns theme load/watch, catches builder panics with `catch_unwind` and shows `error_state(title, details)` (real error text, selectable details, `Copy details` button) while logging to stderr and the ittai log, handles `--dump-widgets` (type, accessible name, allocation for every visible widget; exit failure when the content area has fewer than 5 visible widgets), and saves `ITTAI_SMOKE_SHOT` snapshots. `cargo xtask smoke` runs every index tool in light and dark under Xvfb (or the current `DISPLAY` if Xvfb is missing; CI installs `xvfb`), waits for the window, snapshots it, checks at least 5 visible content widgets and content pixel variance > 0, writes `docs/screenshots/tool-<id>-<theme>.png`, and prints a pass/fail table. `cargo xtask check` includes smoke. `xtask` reuses the existing `png 0.18.1` lockfile dependency; no new third-party crate version.
- Alternatives: keeping the placeholder-replacement pattern (the bug); checking only that a window exists (does not catch blank content); relying on GL on Xvfb (unreliable, cairo is the agreed renderer); hiding build errors behind an empty window (forbidden by the prompt).
- Date: 2026-12-19

## Reset session (2026-12-19): one binary, new design, feel gates

- **D-060 One binary `ittai`.** All former apps are merged into `apps/ittai`. `main()` parses argv before GTK. Subcommands: `tool <id> [--json] [options] [files]`, `daemon`, `toggle`, `dashboard`, `search`, `doctor`, `ps`, `list`, `quit`, `launcher-window`, `--print-spec`. GUI code and each tool pack sit behind cargo features (`daemon`, `dashboard`, `launcher`, `tools-core`, `tools-essentials`, `tools-files`, `tools-quick`, `tools-monitor`); `--no-default-features --features daemon` builds a 2.5 MB headless daemon. Old apps (`ittai-cli`, `ittai-host`, `ittai-dashboard`, `ittai-launcher`, `ittai-store`) are deleted; `ittai-store` had no function.
- **D-061 Tool launch never opens the dashboard.** The daemon and launcher spawn `current_exe tool <id>` with no launcher/store involvement. `ittai ps` scans `/proc` for `ittai tool <id>` processes and ignores the daemon, dashboard and `--json` runs. The launcher resident mode is removed; the daemon always spawns `ittai launcher-window`.
- **D-062 Tool specs launch `ittai`.** Every `ToolSpec.launch` is binary `ittai` with args `["tool", "<id>"]`; `cargo xtask index` builds `ittai`, runs `ittai --print-spec` and rejects any other launch target. Tool packs are libraries exposing `specs()`, `run_tool()` and `run(args)`; their own binaries are gone. `pomodoro --timer-daemon` now uses `ittai tool pomodoro --timer-daemon`. Monitor became a library (`spec()`, `run_tool()`, `run_window()`, `output_headless()`).
- **D-063 Flat grayscale plus yellow design.** Removed glass, accent color and launcher mode settings from core, storage and plugin SDK; old keys are ignored. New CSS tokens in `assets/styles/{tokens,light,dark,components}.css`; yellow only as fill, primary button ink on yellow 500; contrast table in `docs/design.md`. Window management and system dark detection still use libadwaita.
- **D-064 Lucide ISC icons.** Replaced the generated glyph system with 25 Lucide v0.469.0 outline icons (ISC, `assets/licenses/Lucide-ISC.txt`), compiled into one GResource and registered as a GtkIconTheme resource path. GTK symbolic recoloring ignores strokes and fills shapes, so icons were converted offline to filled outline paths (round caps/joins, 2 px stroke). Tool tile is a pale-yellow square with a black glyph.
- **D-065 Ctrl+K default shortcut.** `PREFERRED_TRIGGER` is `CTRL+k` (label Ctrl+K), with matching Sway/Hyprland/i3 manual bind lines. Packaging service runs `/usr/bin/ittai daemon`; desktop entry runs `ittai dashboard`.
- **D-066 Search-first Home.** Dashboard has a nav rail (Tools, Plugin Store, Settings) and a Tools page with a large search entry, category chips, Favorites and Recent from SQLite loaded on a worker thread after the window shows, and a dense FlowBox card grid with star toggles. Clicking a card spawns `ittai tool <id>`. Plugin Store is an honest empty state. Settings has theme, reduce motion, shortcut status/bind and About. Dashboard close behaviour setting is kept.
- **D-067 Feel telemetry and gate.** `crates/ittai-ui/src/telemetry.rs` logs `window-visible ms=` at first map, runs a 10 ms watchdog logging main-loop gaps >= 50 ms, and with `ITTAI_FEEL=1` does a scripted Tab focus plus close. `crates/ittai-core/src/timing.rs` holds the process start time. `cargo xtask feel <id>|all` builds `ittai`, runs the tool with `ITTAI_LOG=debug ITTAI_FEEL=1 GSK_RENDERER=cairo` and fails on visible > 250 ms, any stall, missing script end or timeout. Cairo is the agreed test renderer because GL/Vulkan first-frame shader startup adds a fixed ~55 ms stall on this software GPU. Results are in `docs/feel-gates.md`.
- **D-068 Removed generator and scaffold.** Deleted `scripts/generate-icons.py`, the glyph tree, the old branding renders and the `new-tool` scaffold (xtask now has `index`, `feel`, `check`, `perf`). No new crates were added to the workspace.
- **D-069 App mark deferred.** Three black-and-yellow options are in `assets/branding/option-{a,b,c}.svg` with 16/48/256 px renders in `docs/branding-options/`. No option replaces the installed icon until the user picks one.
- **D-070 Perf measurements.** Release build on 2026-12-19, Ubuntu 26.04, Wayland: daemon-only idle PSS 6.00 MiB (6147 kB), default build daemon idle PSS 15.65 MiB (16027 kB), `ittai tool about` cold start 173.6 ms average over 5 runs (window-visible, cairo renderer), binary sizes 8,447,704 bytes default and 2,493,648 bytes daemon-only. Launcher toggle latency left unmeasured.

## F2 session (2026-12-19): Memphis direction and app mark A

- **D-071 Memphis art direction.** User picked Memphis and mark A from the three
  boards and mark options. Final tokens in `assets/styles/{tokens,light,dark,components}.css`: white, black and yellow scale only with grayscale text neutrals; 2 px outlines (white in dark for dark surfaces); zero-blur hard offset shadows (ink light, yellow dark); mixed square/leaf/cut/pill corners; 120 ms motion with press translation and reduced-motion off switch; 3 px focus ring with 2 px yellow inner ring; Bricolage Grotesque ExtraBold for display only; Phosphor Bold/Duotone icons with 2 px yellow offset riso copy; 8 code-drawn motifs mapped by category and cached dotted sidebar tile. No gradients, glow, blur, sparkle icons or centered hero blocks. Yellow filled cards use black text in both themes. Labels/tooltips/placeholders added through `tr()`.
- **D-072 App mark A installed.** Master `assets/branding/ittai.svg` is the chosen reset-a geometry: yellow `#FFD000` square, black pill stem (`x14 y26 w16 h30 rx8`) and offset black square dot (`x34 y10 16x16`). Rendered PNGs at 16-512 px replace the old icon in `assets/icons/hicolor/<size>x<size>/apps/io.github.abhijeet-rai.Ittai.png`; scalable and symbolic SVGs installed; previews in `assets/branding/renders/`. Earlier option/reset sources stay for history.
- **D-073 Rollout through shared UI and tools.** `ittai-ui` added `display_font.rs`, `motifs.rs`, `riso_glyph`/`riso_glyph_from_name`, `glyph_button`/`set_glyph_icon`, updated `brand_mark`, `icon_tile`, `empty_state`, `ToolCard`, `header_button` and capability/error icons. Tool inline icon call sites in calculator, quick notes, world clock and unit converter switched to Phosphor action glyphs. Generic `button` CSS restyles plain tool buttons; header window controls, dropdown and spin buttons reset. Dashboard gained `Page::Home` (default), Home bento with search, 4-column All Tools grid with mixed card shapes/fills and category motifs, yellow dotted nav rail, updated Plugin Store empty state and `dashboard [home|tools|plugin-store|settings]` CLI mapping. Launcher got an inner `ittai-launcher-frame` so the hard shadow is inside the window bounds. `launcher_screenshot.rs` example added.
- **Verification.** `cargo xtask feel all`: 15/15 pass, zero stalls, visible 133-185 ms (baseline 123-156, budget 250). `cargo xtask smoke`: 30/30 light/dark pass under Xvfb cairo, widget counts 35-472. `cargo clippy --workspace --all-targets -- -D warnings` and `translation_check` pass. CSS loads with no parser warnings. Screenshots: `docs/screenshots/{home,all-tools,plugin-store,settings,launcher}-{light,dark}.png` plus 30 tool images. `po/ittai.pot` re-extracted. Not checked on a live GL/Vulkan desktop; `reference/` still missing.

## Release packaging (2026-12-20): Debian package

- **D-074 Debian package script.** `scripts/build-deb.sh` builds the release
  `ittai` binary and stages `/usr/bin/ittai`, the desktop entry, the D-Bus host
  service, the full hicolor icon theme and project/asset license texts. Runtime
  dependencies come from `dpkg-shlibdeps` on the build host. Output goes to
  `dist/ittai_<version>_<arch>.deb` (ignored by git). Built `ittai_0.1.0_amd64.deb`
  (2.5 MB, installed size 8,636 KiB); `dpkg-deb --info`, `desktop-file-validate`
  and extracted-binary dashboard/launcher launches under Xvfb passed. The
  binary requires GTK 4.22 (`libgtk-4-1 >= 4.21.5` from shlibdeps) and glibc
  2.39, so install on Ubuntu 26.04 or newer. Published as release `v0.1.0`.

## S1 shortcut setup (2026-12-20): shortcut library

- **D-075 `ittai-shortcuts` crate and `x11rb`.** New GUI-free crate
  `crates/ittai-shortcuts` owns key parsing/formatting, desktop detection,
  conflict parsers and desktop writers. It depends on `x11rb 0.14.0`
  (MIT OR Apache-2.0, default features off) for the X11 key grab in the
  daemon; this is the only new third-party crate. Writers run desktop tools
  through a `ShortcutContext` so tests use `GSETTINGS_BACKEND=keyfile` in a
  temp directory, temp XDG directories and a fake `xfconf-query`; no test
  touches the live desktop. KDE uses a command-shortcut desktop entry with
  `X-KDE-GlobalAccel-CommandShortcut=true` plus the matching `[<id>.desktop]`
  section in `kglobalshortcutsrc` (kwriteconfig6 is not required). XFCE uses
  `/commands/custom/<Primary><Alt>key` in `xfce4-keyboard-shortcuts`.
  GNOME uses custom-keybinding relocatable paths; Cinnamon uses `custom-list`
  and `/org/cinnamon/desktop/keybindings/custom-keybindings/<id>/`; MATE uses
  `org.mate.control-center.keybinding:/org/mate/desktop/keybindings/<id>/`.
  Each writer edits only its own stored entry; config-file writers append a
  marked two-line block after a timestamped `.bak-YYYYMMDD-HHMMSS` backup and
  remove only that block.

- **D-076 `ittai-index` crate and launcher providers.** New crate
  `crates/ittai-index` owns the file index, scan policy, ranking and launcher
  providers. It uses only crates already in the workspace (`gio`, `rusqlite`,
  `jiff`, `serde`, `serde_json`); `nucleo-matcher` was removed because the
  crate does not use it (launcher ranking uses the index's own ranking module).
  An optional memory-mapped design was dropped from the crate dependencies; no
  benchmark comparison has been recorded yet.
