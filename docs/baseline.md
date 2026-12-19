# Baseline report

Honest state before and after the reset into one `ittai` binary.

## Before the reset (old build)

Observed on this machine (Ubuntu 26.04, GNOME on Wayland):

- `ittai doctor` passed: all 7 portals OK, clipboard backend none.
- Headless `--json` worked for all 15 tools: about, calculator, quick-notes,
  text-toolbox, unit-converter, world-clock, pomodoro, bulk-renamer,
  smart-organizer, duplicate-finder, folder-size, color-picker, emoji-picker,
  qr-studio, system-monitor.
- GUI launch of every tool stayed alive for the 4 s timeout (`rc=124`), with
  no `ITTAI_LOG=debug` output because tool windows did not call the logger.
- The build produced separate executables: `ittai-cli`, `ittai-host`,
  `ittai-dashboard`, `ittai-launcher`, five tool pack binaries,
  `ittai-monitor` and `ittai-store` (a placeholder store).
- The launcher opened a separate window; tool launch went through the host.
- Icons came from a generated glyph system; the design used glass and accent
  colors from Prompt 1.

## Gaps found during the reset

- `reference/` did not exist in the worktree or in `/home/abhijeet-rai`. The
  Home design was built from the written layout description only. No
  side-by-side reference comparison could be made.
- Color Picker had a real startup bug: changing the palette selection reloaded
  the list in an endless SQLite loop before the window mapped. The old
  baseline missed it because it only checked that the process was alive.
- Emoji Picker loaded and filled its list on the GTK thread and stalled the
  main loop for about 60 ms.
- GTK symbolic icon lookup filled Lucide outline shapes because strokes are
  ignored; icons needed filled outline paths.

## After the reset (this build)

- One executable `ittai` with subcommands: `tool <id> [--json] [options]
  [files]`, `daemon`, `toggle`, `search`, `doctor`, `ps`, `list`, `dashboard`,
  `quit`, `--print-spec`. GUI code and heavy tool packs sit behind cargo
  features. A daemon-only release build is 2,493,648 bytes and idles at
  6.00 MiB PSS. The default release binary is 8,447,704 bytes; its daemon
  idles at 15.65 MiB PSS.
- Tool launch starts `ittai tool <id>` directly and never starts the dashboard
  or the daemon. `ittai ps` listed only `about` while `ittai tool about` ran,
  with no dashboard process.
- All 15 tools pass the feel gate: window visible 181-225 ms, zero main-loop
  stalls in the scripted interaction (`docs/feel-gates.md`).
- Home is search-first: large search entry, category chips, Favorites and
  Recent (loaded after the window shows), dense tool card grid, star toggle.
  Nav rail has Tools, Plugin Store and Settings only. Plugin Store shows an
  honest empty state (plugins come later).
- Flat grayscale plus yellow design with Lucide (ISC) outline icons compiled
  into GResources and recolored by the CSS theme.
- `cargo xtask check` passes (fmt, clippy `-D warnings`, tests, cargo deny,
  marker scan).
- Screenshots: `docs/screenshots/home-light.png`,
  `docs/screenshots/home-dark.png`.
- Three app mark options are in `assets/branding/option-{a,b,c}.svg` with
  16/48/256 px renders in `docs/branding-options/`. The pick is pending.

## Still not verified

- Real desktop interaction by hand: global shortcut binding through the
  GlobalShortcuts portal, launcher toggle, dragging files onto tools, and the
  clipboard backend (none on this machine).
- App mark is not installed as the app icon until the user picks an option.
- Plugin Store and plugin loading are not implemented yet.
