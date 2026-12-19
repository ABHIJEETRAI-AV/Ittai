# AGENTS.md

Rules for everyone who works on ittai. Read this before you change code.

## Product
- ittai is lightweight, offline-first and private.
- No accounts, no analytics, no root.
- Build only what the current task asks for.

## Stack
- Rust stable, gtk4-rs, libadwaita, gio/glib, ashpd, rusqlite, serde.
- Banned: Electron, Tauri, webviews, Node, dynamic loading of third-party Rust libraries as plugins.
- One process per tool. A tool never initializes another tool.

## Dependencies
- Every new crate gets a one-line justification in `PROJECT_HANDOFF/DECISIONS.md`.
- Run a cargo-deny license check for new crates (`deny.toml` holds the allowlist).
- Look at what the crate pulls in before you add it.
- No async runtime in GTK apps unless an ADR justifies it. Use the glib main context and gio async.

## Honesty
- No dead buttons, no fake progress, no mocked success.
- If a feature cannot work on this desktop, show a clear capability notice that says what to do.
- Never fake a feature to tick a checklist.

## Required system dependencies
- If a required system dependency is missing, stop and ask. Print the exact apt command and wait for the user.
- Never build around a missing dependency with stubs, mocks or untested code.

## Tool architecture
- Tool logic lives in GUI-free library code with no gtk or adw dependency. The GUI layer only calls it. This gives headless `--json` mode, tests without a display, and lets the launcher reuse small logic (calculator, unit parsing) without linking tool UI code.
- Slow work never runs on the GTK main thread. Use `gio::spawn_blocking` or `std::thread` with a channel back to the glib main context. Every long operation shows real progress and can be cancelled.
- Untrusted input (PDFs, images, archives, filenames, clipboard data, plugin manifests) gets size limits, depth limits and proper errors. No `unwrap` or panic on bad input.
- Memory is measured as PSS from `/proc/<pid>/smaps_rollup`, never RSS alone. Latency is measured with a monotonic clock over repeated real runs, with the machine state noted.
- Large lists use `GtkListView` with a factory, never hundreds of widgets in a box.
- Anything that writes, moves or deletes user files goes through the `ittai-fileops` crate (created in Prompt 5), never raw `std::fs` calls in tool code.
- Logs never contain clipboard contents, file contents or note text. Paths only at debug level.

## File safety
- Never delete or overwrite a file without a preview and explicit confirmation.
- Move files to the trash instead of deleting them.
- Never modify originals in place by default.

## Design and docs
- Follow the tokens in `assets/styles` once they exist.
- No emoji in UI chrome or docs.
- Write docs plainly, without template phrasing.

## Feel gates
- No tool is done until `cargo xtask feel <tool-id>` passes.
- The gate starts `ittai tool <id>` with `ITTAI_LOG=debug ITTAI_FEEL=1 GSK_RENDERER=cairo`. The window must be visible within 250 ms and the scripted interaction (Tab focus, close) must log no main-loop stall of 50 ms or more. It must exit within 15 s.
- Slow work never runs on the GTK thread. Parse data, query SQLite and fill large lists on a worker thread and apply results on the glib main context.
- Record every gate run in `docs/feel-gates.md` with the tool table and the fixes that were needed.

## Workflow
- Small commits with clear messages.
- Run `cargo fmt`, clippy and tests before every commit.
- Build only what you touch. Use `cargo check -p <crate>` while iterating.
- Release builds only at checkpoints.
- Update `PROJECT_HANDOFF/` at the end of every session.

## Build profiles
- Dev: `debug = 1`, `split-debuginfo`, dependencies at `opt-level = 1`.
- Release: `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.
- Choose `opt-level = "s"` or `3` for release by benchmark later, not by guess.
- Use the mold linker when it is installed. See `docs/BUILDING.md`.
