# Tool contract

Every ittai tool binary follows this contract. Built-in packs, standalone
tools and plugins use the same `ToolSpec` schema from `ittai_core::tool`.

## Launch tiers

| Tier | Binary | When to use |
|---|---|---|
| Pack | `ittai-tools-<pack>` | Small tools in one category share a multicall binary. Launch is `ittai-tools-<pack> run <tool-id>`. |
| Standalone | `ittai-<tool>` | Heavy dependency or long-lived process (clipboard, PDF, screenshot, OCR, system monitor, image toolbox, quick look). |
| Plugin | External executable | Installed later; manifest embeds a `ToolSpec`. |

A tool becomes standalone only if it needs a heavy dependency or its own
service. Each launch is its own process, runs only that tool, and exits when
its window closes. A pack binary never keeps a window or service running
after the tool returns.

`ToolSpec.launch` holds the binary and fixed arguments:

```json
{"binary":"ittai-tools-core","args":["run","about"]}
```

`ToolSpec::tier()` reports `Standalone`, `Pack` or `Plugin` from the binary
name and `origin`. `ToolSpec::pack_name()` returns the pack name for
`ittai-tools-<pack>`.

## Command line

```
<binary> run <id> [--json] [options] [files...]
<binary> --print-spec
<binary> --help
```

Checked on 2026-12-18 with `ittai-tools-core`:

- `ittai-tools-core --print-spec` prints the one-element JSON array for
  `about` with `launch.binary = "ittai-tools-core"` and
  `launch.args = ["run", "about"]`.
- `ittai-tools-core run about --json` prints one JSON object with `tool`,
  `name`, `version`, `license`, `authors`, `toolkit` and `privacy`.
- `ittai-tools-core run about note.txt` prints `about: does not open files` to
  stderr and exits with code 2.
- `ittai-tools-core run about` opens the About window and exits with code 0
  when the window closes.

### `run <id>` (GUI)

Opens the tool window. Files passed after the id pre-fill or open in the tool
when the tool accepts them (`ToolSpec.file_types`). Options before files are
tool-specific; `--` stops option parsing so a file name that starts with `-`
can be passed. When the window closes, the process exits with code 0.

`ToolSpec.single_instance` asks the launcher to focus an existing instance
instead of starting a new one. The launcher always starts a separate process
per launch for non-single-instance tools.

### `run <id> --json` (headless)

Runs the tool without a window, for scripting and tests. A tool reads stdin
when its input makes sense on stdin, and prints one JSON object to stdout.
The tool still runs as its own process. `about` takes no stdin and accepts no
files:

```
$ ittai-tools-core run about --json
{"authors":["Abhijeet Rai"],"license":"MIT OR Apache-2.0","name":"ittai","privacy":"Offline first. No network, no telemetry, no root.","tool":"about","toolkit":"Rust, GTK 4, libadwaita","version":"0.1.0"}
```

Tools that do not need headless mode may return an error with exit code 2
from `--json`, but should still implement a minimal JSON object where it is
useful.

### `--print-spec`

Prints a JSON array of `ToolSpec` objects. A standalone binary prints its one
spec; a pack prints every spec in its multicall binary. The build step
`cargo xtask index` runs this command for each tool binary and merges the
arrays into `assets/index/tools.json`.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success, or the tool window closed normally. |
| 1 | Internal error (for example JSON serialization failed). |
| 2 | Contract or input error (unknown tool id, bad arguments, unsupported file arguments). |

`ittai_core::contract::{parse_invocation, usage, ToolInvocation, RunRequest}`
implements this parsing so every tool behaves the same way. `ittai_core::launch`
builds the process command for normal launches and quick actions.

## ToolSpec

One schema for built-in tools, packs and plugin manifests:

| Field | Notes |
|---|---|
| `id` | Lowercase letters, digits and single hyphens. Unique in the index. |
| `name`, `short_description`, `long_description` | Display strings. UI layers pass them through `ittai_core::i18n::tr`. |
| `category` | `documents`, `images`, `media`, `text`, `files` or `system`. Controls the icon tile color. |
| `keywords` | Extra search terms. |
| `icon` | Glyph name from the ittai glyph set, without `-symbolic`. |
| `launch` | `binary` plus fixed `args`. |
| `file_types` | Accepted MIME types or extensions. |
| `quick_actions` | `{id, label, arguments}` entries appended to launch arguments. |
| `capabilities` | Required portal interfaces and system binaries. |
| `single_instance` | Ask the launcher to focus an existing instance. |
| `origin` | `builtin` or `plugin`. |

Validation (`ToolSpec::validate`) rejects empty required fields, malformed
ids, empty file types and duplicate quick action ids.

## Tool index and startup rules

- `cargo xtask index` discovers tool packages under `tools/`, builds their
  binaries, runs `--print-spec`, validates ids/specs and writes the compact
  one-line index to `assets/index/tools.json` (`version: 1`, sorted by id).
- The host and launcher embed that file with `include_str!` and load it with
  `ToolIndex::embedded()`. They load this single file; they never scan tool
  directories at startup and never open SQLite at startup.
- SQLite opens lazily when the All Tools page is first shown (to load
  frecency) or when a tool launches (to record usage and activity). The
  database lives at `$XDG_DATA_HOME/ittai/ittai.db`.
- Tests check that the embedded index equals the specs reported by the pack
  (`embedded_index_matches_pack_specs`) and that bad indexes are rejected.

## Search

Search uses `nucleo-matcher` 0.3.1 (MPL-2.0) and ranks by match quality, then
frecency. Benchmark method, machine and results are in `docs/performance.md`.

1. Name and id slug: 4,000,000 + matcher score.
2. Keywords: 3,000,000 + matcher score.
3. Category label: 2,000,000 + matcher score.
4. Short description: 1,000,000 + matcher score.
5. Long description: 900,000 + matcher score.

If no fuzzy match is found for a single-token query, a small-typo fallback
uses optimal string alignment distance: 1 edit for words of 3 to 5
characters, 2 edits for words of 6 or more. Name/id typos score 3,500,000,
keyword typos 2,500,000 and category typos 1,500,000 minus 100,000 per edit.

Frecency is stored per tool in `tool_usage (tool_id, use_count, last_used_at)`
and updated lazily when a launch succeeds:

```
frecency = use_count * 0.5^(age_seconds / 604800) * 1,000,000
```

The score halves every 7 days. Ties fall back to name then id, so results are
deterministic.

Benchmark (`cargo run --release -p ittai-core --example search_bench`, 6
queries x 200 iterations, release build on this machine, 2026-12-18; full
method in `docs/performance.md`):

| Tools | Total (1,200 searches) | Per search |
|---|---|---|
| 500 | 1,126.8 ms | 0.939 ms (939.0 us) |
| 5,000 | 10,843.8 ms | 9.037 ms (9,036.5 us) |

## Platform capabilities

`ittai-platform` detects one `PlatformCapabilities` struct and caches it for
30 seconds:

- session type (wayland, x11, unknown), desktop and compositor,
- portal availability for GlobalShortcuts, Screenshot, ScreenCast,
  FileChooser, Background, Notification and Camera (introspection of
  `org.freedesktop.portal.Desktop` with an 800 ms timeout),
- layer-shell support (Wayland compositors with wlr-layer-shell; false on
  GNOME and X11),
- clipboard backend options (X11 via `xclip`/`xsel` with `DISPLAY`, wlr
  data-control, ext data-control, none),
- system binaries: tesseract with installed languages, qpdf, gs, poppler
  (`pdftoppm`), ffmpeg, bwrap, wl-clipboard (`wl-copy` and `wl-paste`).

`ittai doctor` prints a readable report and one install hint per missing item
for the detected distro family (Debian/Ubuntu apt, Fedora/RHEL dnf, Arch
pacman, openSUSE zypper, or a generic package list). `ittai doctor --json`
prints the capability struct as JSON.

## Scaffolding a tool

```
cargo xtask new-tool <pack> <id>
cargo xtask index
```

`new-tool` creates or extends two crates:

- `tools/<pack>-logic` (`ittai-<pack>-logic`), a GUI-free library with no
  `gtk4` or `libadwaita` dependency. It gets `src/<id>.rs` with the `ToolSpec`,
  headless JSON handler, validation and tests, plus module/spec registration
  markers in `src/lib.rs`.
- `tools/<pack>` (`ittai-tools-<pack>`), the UI pack. It depends on the logic
  crate and `ittai-plugin-sdk`. It gets `src/<id>_ui.rs` using the `ittai-ui`
  widgets re-exported by the SDK (`ToolWindow`, `ThemeManager`, `card`,
  `section_header`, `tr`) and `watch_theme` so the new tool follows live theme
  changes. The UI calls the logic crate for specs, validation and `--json`
  output. The pack `src/lib.rs` gets the UI module and dispatch arm; its
  `specs()` delegates to the logic crate.
- placeholder glyph SVGs in `assets/icons/glyphs/<id>.svg` and
  `assets/icons/hicolor/scalable/actions/ittai-<id>-symbolic.svg`,
- a row in `PROJECT_HANDOFF/TOOL_STATUS.md`.

The generated UI compiles against `ittai-ui` and both crates pass tests
(checked on a scratch copy with `cargo check -p ittai-tools-<pack> --all-targets`
and `cargo test -p ittai-tools-<pack> -p ittai-<pack>-logic`). Add the real
glyph to `scripts/generate-icons.py` and regenerate icons, then run
`cargo xtask index` and `cargo test --workspace`.

## Plugin SDK stub

`ittai-plugin-sdk` re-exports `ToolSpec` and related tool types, the contract
parser, launch helpers (`command_for`, `command_for_action`), theme types,
`ThemeManager`, `ThemeWatch`, `watch_theme`, the widget set, `ToolWindow`,
`ToolIndex` and settings helpers (`SettingsStore`,
`load_theme_state`, `save_theme_state`, `theme_state_from_settings`). The
About ittai keeps its GUI-free logic (spec, validation, headless JSON, launch
helper) in `tools/core-logic` (`ittai-core-logic`, depends on `ittai-core`
only), while its UI layer in `tools/core` uses `ittai-plugin-sdk` for theme,
widgets, live watch and the contract parser. `watch_theme` watches the directory around
`settings.toml`, reloads changed values and calls back with the new
`ThemeState`; drop the returned `ThemeWatch` to stop. Plugin loading itself
is not implemented yet.
