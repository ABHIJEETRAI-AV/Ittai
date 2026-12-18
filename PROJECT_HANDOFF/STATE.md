# State

Phase: Prompt 1 closure, Prompt 2 audit and Prompt 2B plumbing complete. Prompt 3 not started.

## Prompt 2B plumbing

- `AGENTS.md` adds the tool architecture rules: GUI-free tool logic with no
  gtk/adw dependency, no slow work on the GTK main thread (progress and
  cancel), size/depth limits and proper errors for untrusted input, PSS from
  `/proc/<pid>/smaps_rollup` and monotonic-clock latency with noted machine
  state, `GtkListView` for large lists, `ittai-fileops` for user-file changes,
  and no clipboard/file/note contents in logs (paths only at debug).
- `ittai-storage`: `Paths` adds `state_dir` (`$XDG_STATE_HOME/ittai`, fallback
  `~/.local/state/ittai`) and `log_file()`. `logging.rs` adds `LogLevel` and
  `Logger` with `ITTAI_LOG` (`off/error/warn/info/debug`, default `info`),
  128 KiB size-based rotation to `ittai.log.1`, no dependencies, and tests for
  env level parsing, level filtering and rotation.
- About split: `tools/core-logic` (`ittai-core-logic`, depends on `ittai-core`,
  serde, serde_json only) holds the spec, validation, headless JSON, launch
  helper and 4 tests. `tools/core` (`ittai-tools-core`) holds `about_ui.rs`
  using `ittai-plugin-sdk` and the dispatch layer. `xtask new-tool` now
  scaffolds `tools/<pack>-logic` when missing and writes logic there and UI
  module (`run_request`, live watch) into `tools/<pack>`; verified in a scratch
  copy.
- `deny.toml` is used by `cargo xtask check`, which runs fmt, clippy with
  warnings denied, workspace tests, `cargo deny check` and the forbidden-marker
  scan (TODO, FIXME, `unimplemented!`, `todo!`, "coming soon" in shipped dirs,
  allowlisted with a reason in `xtask/allowlist.toml`). CI runs
  `cargo xtask check`. `cargo-deny` 0.22.3 was installed in the user cargo home
  with `cargo install cargo-deny --locked` (no Ubuntu apt package).
- `perf-budget.toml` has unset fields for host idle PSS, launcher toggle
  latency, tool cold start, binary sizes and install size. `cargo xtask perf`
  reports `not measured` for every unset field and never prints invented
  numbers.
- `crates/ittai-core/src/provider.rs` adds `ResultProvider`,
  `LauncherResult`, `LauncherAction`, `query_within_budget` (5 ms budget,
  empty result when overrun) and `ToolIndexProvider` (tool index as the first
  provider) with tests for field mapping, limits/frecency, slow-provider empty
  result and fast-provider truncation.

## Prompt 1 closure

- Environment verified: `pkg-config --modversion gtk4 libadwaita-1` gives
  4.22.4 and 1.9.1. `xgettext`, `rsvg-convert`, `tesseract`, `qpdf`, `ffmpeg`,
  `flatpak`, `flatpak-builder`, `mold`, `sccache`, `gtk-update-icon-cache`,
  `desktop-file-validate` and `gtk-launch` are on PATH. `xvfb-run` and
  `wl-clipboard`/`xclip` are missing; X11 checks use the local Xvfb binary at
  `/tmp/ittai-xvfb/root/usr/bin/Xvfb`. `wl-clipboard` is a tool requirement,
  not a build dependency, so `ittai doctor` reports it as missing.
- `AGENTS.md` now says: if a required system dependency is missing, stop and
  ask with the exact apt command; never build around it with stubs or
  untested code.
- App icon changed to a simple mark: rounded indigo-to-cyan square with one
  lowercase `i` (dot and rounded stem). Rendered PNGs 16, 24, 32, 48, 64, 128,
  256, 512 plus scalable and symbolic SVGs. `./scripts/install-icons.sh`
  installed them into `~/.local/share/icons/hicolor`, installed the desktop
  entry and refreshed the cache with `gtk-update-icon-cache -f -t`. `Gtk.IconTheme`
  lookup resolves `io.github.abhijeet-rai.Ittai` to the installed 256 px PNG.
  `desktop-file-validate` passes and `gtk-launch io.github.abhijeet-rai.Ittai`
  starts the dashboard. The icon shows in the dashboard sidebar header and
  window title area (all new screenshots). Shell app-grid visual capture is a
  documented limitation: the shell screenshot API is not usable from this
  session (unprivileged access), so shell presence is verified by the
  installed hicolor layout, cache, desktop entry and icon-theme lookup.
- Strings: `scripts/extract-strings.sh` works with `xgettext` (now scans
  `apps/`, `crates/` and `tools/`, and writes relative source paths). It
  produced `po/ittai.pot` with 105 message entries (creation date
  2026-12-19 00:42 +0530). `crates/ittai-core/tests/translation_check.rs`
  scans UI source for raw string literals in common GTK text constructors and
  fails unless they go through `tr`; brand words `ittai`/`Ittai` are the only
  exceptions. Its unit test confirms the scanner detects bypasses.
- `ittai-ui`: `ThemeManager` handles system/light/dark through `AdwStyleManager`,
  accent classes, glass Auto/Translucent only/Solid, and reduced motion live.
  `ThemeWatch`/`watch_theme_file` watch the settings directory for live
  updates. Widgets: Card (`.ittai-card`), ToolCard (`button.ittai-tool-card`),
  SectionHeader (`.ittai-section-header`), SearchEntry (`entry.ittai-search-entry`),
  Toast (`.ittai-toast`), EmptyState (`.ittai-empty-state`), CapabilityNotice
  (`.ittai-capability-notice`), PrimaryButton (`button.ittai-primary`), ToggleRow
  (`.ittai-toggle-row`). Each has accessible labels documented in
  `docs/design.md`. `cargo run -p ittai-ui --example gallery` shows every
  widget with live theme and glass controls, renders offscreen with
  `--theme/--glass/--out`, and includes an auto-shown toast.
- Dashboard: 7 pages built lazily on first selection; placeholder pages show
  CapabilityNotice + EmptyState naming the missing dependency/action
  (Plugin Store and Installed Plugins depend on plugin manifest/loader;
  Favorites depends on the tool detail page/star action). Sidebar starts on
  the first row; Up/Down/Home/End move pages and Ctrl+1..7 jump directly.
  Verified with Xvfb: Down moved Home -> All Tools and created the lazy DB;
  Ctrl+3 opened Plugin Store with its notice and empty state.
- Settings persists theme, accent, glass and reduce motion to `settings.toml`
  and applies live. Open tool windows follow theme/glass changes through the
  SDK settings watcher.

## Prompt 2 audit and finishes

| Item | Status | Evidence |
|---|---|---|
| 1 ToolSpec | Done | `crates/ittai-core/src/tool.rs`, serde roundtrip/default/validation tests (22 core tests pass). |
| 2 Launch tiers | Done | `ToolSpec::tier`/`pack_name` tests, `DECISIONS.md` D-017 and D-023 size measurement. |
| 3 Tool contract | Done | `contract.rs`, `docs/tool-contract.md`; checked `--print-spec`, `run about --json`, file rejection exit 2, GUI exit 0. |
| 4 Tool index | Done | `xtask index`, `assets/index/tools.json` (1 tool, 499 bytes), `ToolIndex::embedded`, pack index test, `ToolIndex::validate` tests. |
| 5 Search | Done | `search.rs` tests (name/keyword/category typo, frecency tie-break), SQLite `tool_usage` migration 2, `docs/performance.md` with machine/profile/method/numbers. |
| 6 ittai-platform + doctor | Done | 10 platform tests; full `ittai doctor` output captured (7 portals ok, layer-shell unsupported, clipboard none, all binaries except wl-clipboard). |
| 7 xtask new-tool | Done | Scaffold tested in a scratch workspace copy: `new-tool demo sample-tool`, `cargo check -p ittai-tools-demo --all-targets`, `cargo test -p ittai-tools-demo` passed. Template now uses SDK/UI and compiles. |
| 8 plugin SDK | Done | `ittai-plugin-sdk` re-exports ToolSpec, contract, launch helpers, theme types, ThemeManager, ThemeWatch/watch_theme, widgets, ToolWindow, ToolIndex and settings helpers; About imports only the SDK for schema/contract/theme/launch and has a launch-helper test. |
| 9 About ittai | Done | `tools/core` pack, All Tools from embedded index, launched as separate process from dashboard, closed cleanly; see verification below. |

## Verification on this machine

- X11 (Xvfb `:99`, 1920x1400): fresh isolated config/data.
  - Dashboard PID 291845. Before opening All Tools: `data/ittai` absent. After
    clicking All Tools / pressing Down: `ittai.db` created.
  - About launched from All Tools card: PID 291937, parent PID 291845
    (`/home/abhijeet-rai/DEV/Ittai/target/debug/ittai-tools-core run about`).
  - Moved About window to (1160, 40) and switched dashboard Settings
    System -> Light while About stayed open: `settings.toml` changed to
    `theme = "light"`; dashboard window luminance changed 36.6 -> 241.3 and
    About window luminance changed 34.7 -> 239.1 with the same PIDs. Switching
    back to Dark restored About luminance to 34.7. Glass changed to
    `translucent` and was written to `settings.toml`.
  - Closing About removed PID 291937; only dashboard 291845 remained. Closing
    dashboard left no `ittai-dashboard` or `ittai-tools-core` processes.
    SQLite `tool_usage` had `('about', 1, 1797621441)`.
  - Direct `ittai-tools-core run about` + window close exited with code 0.
- Wayland (`WAYLAND_DISPLAY=wayland-0`): dashboard launched with
  `GDK_BACKEND=wayland`, stayed running with no startup errors and no DB at
  startup. A Wayland offscreen screenshot probe rendered
  `docs/screenshots/wayland-probe-all-tools-dark-auto.png`. Interactive
  clicks and PID/theme checks cannot be automated on the live Wayland session
  without controlling the user session, so those ran on Xvfb/X11.
- Screenshots in `docs/screenshots/`:
  - 27 dashboard images: `dashboard-<page>-<theme>-<glass>.png` for `home`,
    `all-tools`, `settings`; themes `light`, `dark`, `system`; glass `auto`,
    `translucent`, `solid`.
  - 9 gallery images: `gallery-<theme>-<glass>.png`.
  - 1 Wayland probe: `wayland-probe-all-tools-dark-auto.png`.
  - System screenshots resolve to the desktop preference (`prefer-dark`), so
    system matches dark; glass modes differ in pixels (checked with image
    diff).

## Search performance (latest)

`docs/performance.md`: 500 tools 1,126.8 ms total / 0.939 ms per search;
5,000 tools 10,843.8 ms total / 9.037 ms per search. Machine: Ubuntu 26.04.1,
Linux 7.0.0-43-generic x86_64, 12th Gen Intel Core i5-1235U (12 logical
CPUs), 14 GiB RAM, rustc/cargo 1.100.1. Release profile: thin LTO,
codegen-units 1, panic abort, strip. Method: `search_bench`, 6 queries x 200,
500/5,000 synthetic tools, warm-up, single-threaded.

## Checks

`cargo xtask check` passes: fmt check, clippy with `-D warnings`, workspace
tests (76 passed), `cargo deny check` (advisories, bans, licenses, sources ok)
and the forbidden-marker scan (no unallowlisted markers). `cargo xtask index`
and `cargo xtask perf` also pass. `cargo xtask perf` prints `not measured` for
all six unset budget fields.

## Known limitations

- `wl-clipboard` and `xclip`/`xsel` are not installed, so the Clipboard
  backend is `none`; documented with apt hints in `ittai doctor`.
- Shell app-grid icon capture is not possible from this session (shell
  screenshot API unavailable/denied); icon installation and lookup are
  verified.
- Task automation under Wayland is not available; Wayland launch + render
  probe verified, interactive checks done under Xvfb X11.
- Plugin loading/manifest and real standalone tools are later work; only the
  About sample tool exists.
- `po/ittai.pot` exists; no translated `.po` files or compiled catalogs yet.

## Environment report (2026-12-18)

| Item | Value |
|---|---|
| Distro | Ubuntu 26.04.1 LTS (Resolute Raccoon) |
| Desktop | GNOME (`ubuntu:GNOME`), color-scheme `prefer-dark` |
| Session | Wayland (`XDG_SESSION_TYPE=wayland`, `wayland-0`) |
| Rust | rustc 1.100.1, cargo 1.100.1 |
| GTK / libadwaita | 4.22.4 / 1.9.1 (dev files found by pkg-config) |
| Tools on PATH | xgettext, rsvg-convert, tesseract, qpdf, gs, pdftoppm, ffmpeg, bwrap, flatpak, flatpak-builder, mold, sccache |
| Missing | wl-clipboard, xclip/xsel, xvfb-run (local Xvfb binary used) |
