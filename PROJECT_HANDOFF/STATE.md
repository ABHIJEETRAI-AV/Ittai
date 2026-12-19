# State

Phase: Prompt 1 closure, Prompt 2 audit, Prompt 2B plumbing, Prompt 3 (host, launcher, CLI, shortcuts), Prompt 4 (six essentials tools), Prompt 5 (safe file tools) and Prompt 6 (Color Picker, Emoji Picker, QR Studio, System Monitor) complete.

## Prompt 3: host, launcher, CLI and shortcuts

- Background host: `apps/ittai-host` is a plain `gio::Application` with app ID
  `io.github.abhijeet-rai.Ittai.Host`, single instance, headless start (GTK is
  initialized only for the resident launcher), `app.hold()` guard, SIGTERM and
  SIGINT through `glib-unix`, lazy index/usage loading, `gio::Subprocess` child
  tracking as `(pid, tool id, start time)`, asynchronous reaping, lazy frecency
  update in a worker thread after spawn, and graceful `quit` that leaves tools
  running. Tools exit independently; closing/quit does not kill them.
- IPC: `crates/ittai-ipc` uses gio/glib only and holds app IDs, object paths,
  action constants, parameter helpers and JSON state. Host actions:
  `toggle-launcher` `(xs)`, `show-launcher` `(xs)`, `hide-launcher`,
  `open-dashboard` `s`, `launch-tool` `(sas)`, `launch-quick-action` `(ssas)`,
  stateful `list-running` (JSON protocol 1), `reload-index`, `quit`,
  `bind-shortcut`, `rebind-shortcut`, stateful `shortcut-status`. Dashboard
  adds `open-page` `s` and reads `ITTAI_OPEN_PAGE`. Contract and unpackaged
  service-file setup are in `docs/ipc.md`; activation file is
  `packaging/io.github.abhijeet-rai.Ittai.Host.service`.
- CLI: `apps/ittai-cli` (`ittai`) links only glib/gio (checked with `ldd` and
  `cargo tree`). Commands: `toggle`, `launcher`, `dashboard [page]`,
  `launch <id> [files]`, `list`, `search <query>`, `ps`, `doctor`, `quit`,
  `--version`, `--help`, `--json` where useful. `search` and `list` read the
  index directly without starting the host; host commands rely on D-Bus
  activation. Verified on a clean env: `--help`, `--version`, `search about
  --json` and `list --json`.
- Launcher: `apps/ittai-launcher` (shared library plus spawned binary) has a
  compact undecorated window with immediate input focus, per-keystroke results
  from the core provider within the 5 ms budget, arrow selection, Enter launch,
  Escape dismiss, Ctrl+1..9 pick, Tab quick actions, row icon tile, name,
  description and built-in/plugin badge, hint bar, frequent/recent empty-query
  list, and latency logging. It never opens the dashboard. `launcher.mode`
  selects `spawned` (default: separate process, exits on dismiss) or
  `resident` (hidden window in the host). A `layer-shell` cargo feature is
  optional and off by default; it compiles against local `gtk4-layer-shell
  1.3.0` headers, and GNOME uses a normal window. No positioning hacks or
  global key hooks.
- Shortcuts: `crates/ittai-portals` wraps `ashpd` (GlobalShortcuts and
  Background portals), XDG autostart fallback and per-desktop shortcut help.
  The host proposes `CTRL+ALT+space`, publishes real portal status, listens for
  activation and re-binds via the portal configure dialog. Without the portal,
  Settings > General shows `CapabilityNotice` with exact steps;
  `docs/shortcuts.md` has copy-paste steps for GNOME, KDE, Sway, Hyprland, i3,
  XFCE, Cinnamon, MATE and COSMIC.
- Autostart and closing: Settings > General asks the Background portal first
  and shows the real result including refusal; it writes an XDG autostart file
  only when the portal is unavailable or returns an error. Dashboard closing
  follows `dashboard.close_behavior` (`quit` default or hide to background);
  `open-page`/`ittai dashboard` presents a hidden dashboard again.
- Notification helper: `ittai-platform` adds `notification`,
  `send_notification` and `withdraw_notification` using `gio::Notification`,
  with unit tests.
- Measurements (2026-12-18, release, Xvfb X11, private bus, no compositor,
  software rendering, one `xmessage` behind; full method in
  `docs/performance.md`):

  | Mode | Renderer | Host idle PSS (MiB) | Total visible PSS (MiB) | First toggle (ms) | Tenth toggle (ms) |
  |---|---|---:|---:|---:|---:|
  | spawned | cairo | 11.73 | 83.15 | 311.1 | 177.7 |
  | spawned | ngl (renamed to gl) | 11.40 | 186.21 | 340.7 | 193.8 |
  | spawned | vulkan (failed, fallback) | 11.60 | 195.29 | 2053.4 | 187.5 |
  | resident | cairo | 77.45 | 77.38 | 277.9 | 22.2 |
  | resident | ngl (renamed to gl) | 182.56 | 182.50 | 1893.1 | 32.4 |
  | resident | vulkan (failed, fallback) | 189.82 | 189.76 | 1904.8 | 30.5 |

  All first/tenth runs logged `focused=true active=true`. `spawned` is the
  default by numbers: about 6.6 times lower idle host memory than resident
  (11.73 vs 77.45 MiB), visible total about 7.5 percent higher (83.15 vs
  77.38 MiB), steady-state toggle 177.7 ms vs 22.2 ms. Renderer stays at the
  GTK default; `cairo` was the only clean renderer under Xvfb. `resident`
  remains selectable for lower repeat-toggle latency.
- `perf-budget.toml` now records `host_idle_pss_mib = "11.73"`,
  `launcher_toggle_latency_ms = "177.7"` (tenth call),
  `ittai-dashboard = "2629776"` and `ittai-tools-core = "747440"` bytes. Tool
  cold start and total install size stay empty and print `not measured`.
- Verification: `cargo xtask check` passes (fmt, clippy `-D warnings`, workspace
  tests, `cargo deny check`, marker scan). `apps/ittai-host/tests/ipc.rs` passes
  on a private bus (activation, action calls, tool spawn, separate PID,
  running state, reap, reload-index, quit leaves tool alive). Xvfb interaction
  verified launcher over another window, Escape dismiss, typing and Enter
  launch, Tab quick action (`--mark`), fake tool PID in `ittai ps`, and no
  dashboard running. The spawned launcher was exercised for 10 show/hide
  cycles per benchmark run; the resident mode was exercised through the same
  cycles. `cargo check -p ittai-launcher --features layer-shell` passes with
  local headers.
- Not verified here: GlobalShortcuts portal confirmation/refusal and
  re-bind dialogs, Background portal autostart dialog, focus reached by a real
  desktop keybinding on GNOME/KDE/Sway/Hyprland/i3/XFCE/Cinnamon/MATE/COSMIC,
  layer-shell runtime placement, and live visual review of the new Settings
  rows/dashboard hide behavior. These are untested, not stubbed.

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

`cargo xtask check` passes after Prompt 3: fmt check, clippy with `-D warnings`,
workspace tests (including the new IPC, storage, portal, platform and host
unit/integration tests), `cargo deny check` (advisories, bans, licenses,
sources ok) and the forbidden-marker scan (no unallowlisted markers).
`cargo xtask perf` prints measured values for host idle PSS, launcher toggle
latency and binary sizes, and `not measured` for tool cold start and total
install size. The earlier Prompt 1/2 closure had 76 passing tests.

## Prompt 4: essentials tools

- Pack `ittai-tools-essentials` (feature `layer-shell` optional) with GUI-free
  logic crate `ittai-essentials-logic`; all six tools use the shared helpers in
  `ittai-ui::tool_support` (window size memory, namespaced settings, header
  quick actions, shortcuts, copy toasts, drag and drop, help and preferences).
  Index lists 7 tools total: about plus calculator, quick-notes, text-toolbox,
  unit-converter, world-clock and pomodoro. Glyphs `calculator`, `notes`,
  `text-tools`, `converter`, `clock`, `timer` generated in `assets/icons`.
- Calculator: own parser and evaluator (D-034). `0.1 + 0.2` shows `0.3`,
  `200 + 10%` = `220`, scientific functions, degrees/radians, constants, `ans`,
  local history with disable/clear, keyboard-first with optional button pad,
  copy result, parse errors with position, always-on-top only when the
  compositor allows it with an honest notice otherwise, headless JSON, 9
  logic tests including 20,000 randomized inputs with no panic.
- Quick Notes: SQLite FTS5 (verified), live Markdown styling through
  pulldown-cmark spans and GtkTextTags (no webview), debounced autosave
  (700 ms) and save on close with atomic writes, search, pin, 30-day in-app
  trash, folder export/import of `.md`, compact floating window, launcher
  quick action "New note" (`--new`), kill -9 test (`notes_kill`) passed.
- Text Toolbox: counts, seven case styles, duplicate line removal, trim,
  clean formatting, sort A-Z/Z-A, JSON format and validate with line and
  column errors, native Markdown preview capped at 200,000 characters. Large
  transforms run on worker threads with real progress and Cancel. Drag and
  drop, copy, preferences, headless JSON (`--stats`, `--upper`, ..., `--format-json`,
  `--validate-json`).
- Unit Converter: data-driven tables for length, weight, offset-aware
  temperature, area, volume, speed, decimal and binary data storage (labeled),
  time and pressure; no currency (note about network and optional plugin).
  Parser for `5 km in miles` used by dropped text and headless queries.
- World Clock: jiff with system zoneinfo (D-035; measured 679,832 vs 905,280
  bytes for embedded). Bundled city list, lazy IANA zone load from
  `zone.tab`/jiff, saved clocks, DST flags, working-hour highlight, meeting
  planner for the next 24 hours, 12/24h, headless JSON.
- Pomodoro: custom focus/short/long lengths and long-break interval. Window
  saves state to `$XDG_STATE_HOME/ittai/pomodoro/state.json` and starts a
  headless timer process (`run pomodoro --timer-daemon`); it sleeps until phase
  end, sends `gio::Notification`, records focus minutes in SQLite, advances to
  the break and exits at session end. Close asks Keep running / Stop timer /
  Cancel; reopen attaches. Native Cairo bar chart for 7-day focus totals.
  Verified headlessly with a real state file, break transition, SQLite record
  and process exit on stop.
- Tests: 47 logic tests in `ittai-essentials-logic` (including 9 calculator,
  9 notes, 2 markdown, 7 text toolbox, 7 unit converter, 8 world clock,
  7 pomodoro), notes kill test, pack UI tests (calculator, notes, text
  toolbox, converter, world clock, pomodoro), translation check and
  `cargo xtask check`.
- Measurements: `docs/performance.md` Prompt 4 section has the release pack
  size (2,340,888 bytes) and per-tool start times measured under headless GTK
  Broadway (spawn to display backend connect, 24.1 to 30.8 ms median); full
  spawn-to-window-ready cold start was not measured because Xvfb is missing,
  so `tool_cold_start_ms` stays empty in `perf-budget.toml`.

## Known limitations

- Global keybinding focus on a real desktop, portal shortcut/autostart
  confirmation dialogs, runtime layer-shell placement and a live visual review
  of new Settings rows are untested; see the Prompt 3 section above.
- `wl-clipboard` and `xclip`/`xsel` are not installed, so the Clipboard
  backend is `none`; documented with apt hints in `ittai doctor`.
- Shell app-grid icon capture is not possible from this session (shell
  screenshot API unavailable/denied); icon installation and lookup are
  verified.
- Task automation under Wayland is not available; Wayland launch + render
  probe verified, interactive checks done under Xvfb X11.
- Plugin loading/manifest and real standalone tools are later work; only the
  About sample tool exists.
- `po/ittai.pot` exists; no translated `.po` files or compiled catalogs yet. Re-run `./scripts/extract-strings.sh` if new Prompt 3 UI strings need to be added to the POT (not run in Prompt 3).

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

## Prompt 5 (2026-12-19)

Safe file operations and the file tools are complete.

- `ittai-fileops`: plan model (Rename, Move, Trash, CreateDir), dry validation
  (collisions, missing sources, same path, permissions, case-only renames,
  cross-device moves, name length, recursive moves, planned CreateDir
  parents, no Trash support), cancellable apply with real progress and
  partial-state report, SQLite undo journal with whole-plan Undo, GIO Trash
  and restore. Property tests restore 150 random rename/move trees and 30
  random Trash trees exactly.
- `PlanPreview` shared widget in `ittai-ui`: before/after table, highlighted
  conflicts, counts, Apply disabled on blocking issues, Apply and Cancel.
- `ittai-files-logic` (GUI-free) and `ittai-tools-files` pack with Bulk File
  Renamer, Smart File Organizer, Duplicate File Finder and Folder Size
  Analyzer. Headless `--json` mode for every tool. Shared `common.rs` has
  confirmed apply/undo helpers, folder chooser and Flatpak sandbox
  CapabilityNotice.
- Recorded runs on temp trees with Undo: `docs/prompt5-recorded-runs.md`
  and `tools/files/tests/recorded.rs`. Million-file folder generated and
  scanned in 4.24 s in `tools/files-logic/tests/million_files.rs`.
- New glyphs: rename, organize, duplicates, folder-size. Tool index
  regenerated with 11 tools.
- D-037 and D-038 record the fileops design and the new dependencies.
- Not checked: interactive visual review of the four windows on the live
  desktop (Broadway/Xvfb not used for Prompt 5); all runs used headless
  `--json` and logic/UI unit tests.

## Prompt 6 (2026-12-19)

Color Picker, Emoji and Symbol Picker, QR Studio and System Monitor are
complete.

- `ittai-portals`: added `ashpd` feature `screenshot` and
  `pick_color()` calling the desktop portal PickColor method.
- `ittai-quick-logic` (GUI-free) and `ittai-tools-quick` pack: Color Picker,
  Emoji Picker and QR Studio, with headless `--json` mode for each and
  shared UI helpers in `tools/quick/src/common.rs`.
- Color Picker: portal PickColor with CapabilityNotice fallback, manual HEX
  entry and GTK color dialog, HEX/RGB/HSL/OKLCH with copy, recent colors and
  named palettes in SQLite with GPL and plain export, WCAG AA/AAA contrast
  checker.
- Emoji Picker: bundled compact TSV dataset (2584 entries, 96,710 bytes)
  lazy-parsed on first use, search by name and keywords, categories, skin
  tones, favorites and recents, copy on selection, honest X11+xdotool
  auto-paste support detection, launcher-facing `search` function.
- QR Studio: URL, text, escaped Wi-Fi, vCard contact and email generators,
  live preview, L/M/Q/H error correction, size option, PNG/SVG export, copy
  image, history with Wi-Fi password redaction unless opted in, image-file
  and clipboard-image scanning, webcam CapabilityNotice with optional-plugin
  plan, screen-region scanning left for after Prompt 8.
- `ittai-monitor-logic` and standalone `ittai-monitor` binary: direct /proc
  and /sys readers with bounded reads, safe statvfs through rustix for disk
  usage, CPU total/per-core, memory/swap, disks, network live throughput,
  hardware info, process sort/filter with per-process CPU/memory, snapshot
  GTK bar charts, visible-and-focused refresh gate with configurable
  interval, confirmed termination of own processes only, Flatpak pid
  namespace CapabilityNotice.
- Recorded runs and measurements: `docs/prompt6-recorded-runs.md`. Idle
  measurement: 0 CPU ticks (0.0%, 0 collections) over 10 s with the gate
  closed. All four tools started as separate processes (three pack tools
  plus the standalone binary) under Broadway; headless runs recorded for
  every conversion/format including QR PNG scan roundtrip.
- New glyphs: color-picker, emoji-picker, qr-studio, system-monitor. Tool
  index regenerated: 15 tools.
- D-039 to D-044 record quick-tool storage/portal fallback, the emoji
  dataset, QR dependencies, the webcam plugin decision, System Monitor data
  sources and the auto-paste limits.
- Not checked: interactive visual review on a real desktop, live portal
  PickColor/GTK color dialog/clipboard clicking, and a real Flatpak bundle
  (pid namespace behavior verified with bwrap and `FLATPAK_ID`).
