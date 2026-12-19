# Building ittai

## Quick workflow

Check only the crate you touch while you iterate:

```
cargo check -p ittai-core
cargo check -p ittai-host
```

Run all workspace checks before a commit:

```
cargo xtask check
```

`cargo xtask check` runs `cargo fmt --all -- --check`, `cargo clippy
--workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny
check`, and the forbidden-marker scan (TODO, FIXME, `unimplemented!`, `todo!`,
"coming soon" in shipped code; allowlist with reasons in `xtask/allowlist.toml`).
It needs `cargo-deny`. Ubuntu has no apt package for it; install it in the user
cargo home:

```
cargo install cargo-deny --locked
```

CI runs `cargo xtask check`.

The workspace uses one shared target directory (`target/`), set in `.cargo/config.toml`.

## Fast dev builds

The dev profile in `Cargo.toml` keeps builds fast on a mid-range laptop:

- `debug = 1`: line tables only.
- `split-debuginfo = "unpacked"`: debug info stays out of the binaries.
- `opt-level = 1` for dependencies only: faster runtime, still fast to compile.
- Own crates stay at `opt-level = 0` in dev.

When you change a leaf crate, prefer `cargo check -p <crate>` over building the full workspace.

## mold linker

mold is optional. Install it with:

```
sudo apt install mold
```

Then uncomment the target block in `.cargo/config.toml`:

```toml
[target.x86_64-unknown-linux-gnu]
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```

Check that it works with `cargo build -p ittai-cli`.

## Release builds

The release profile uses thin LTO, one codegen unit, abort on panic and stripped symbols. Release builds run only at checkpoints.

The release `opt-level` is not chosen yet. Benchmark `opt-level = 3` against `opt-level = "s"` on real workloads before you pick one, and record the result in `PROJECT_HANDOFF/DECISIONS.md`.

## Debian package

Build an installable `.deb` for the current host architecture:

```
scripts/build-deb.sh
sudo apt install ./dist/ittai_0.1.0_amd64.deb
```

The script builds the release `ittai` binary, stages `/usr/bin/ittai`, the
desktop entry, the D-Bus host service, the hicolor icon theme and license
files, then computes runtime dependencies with `dpkg-shlibdeps`. Output goes to
`dist/` (ignored by git) unless you pass another output directory. Set
`SKIP_BUILD=1` to reuse an existing `target/release/ittai`.

The binary links GTK 4.22 and libadwaita 1.9, so build and install the package
on a distribution with those library versions (for example Ubuntu 26.04 or
newer). After install, open "Ittai" from the app grid or run `ittai dashboard`.

## System packages

Install packages for GTK4, libadwaita, gettext, SVG rendering and the external tools:

```
sudo apt install -y libgtk-4-dev libadwaita-1-dev gettext librsvg2-bin tesseract-ocr qpdf ffmpeg flatpak flatpak-builder mold sccache
```

Missing external tools are not fatal. The platform layer must detect each tool at runtime and show a clear capability notice when a tool is absent.

Icons are generated and rendered with Python (PyGObject Rsvg, which is already on this machine):

```
python3 scripts/generate-icons.py
python3 scripts/render-brand.py
./scripts/install-icons.sh
```

Extract translation strings with gettext:

```
./scripts/extract-strings.sh
```

## Tools, index and doctor

The data model, command contract, search behavior and launch tiers are
described in `docs/tool-contract.md`.

```
cargo xtask new-tool <pack> <id>   # scaffold logic in tools/<pack>-logic and UI in tools/<pack>
cargo xtask index                  # build tool packs and write assets/index/tools.json
cargo xtask perf                   # report perf-budget.toml values or "not measured"
cargo run -p ittai-cli -- doctor   # capability report with install hints
cargo test --workspace             # includes index-vs-specs, search and translation checks
cargo test -p ittai-core --test translation_check
cargo run --release -p ittai-core --example search_bench
cargo run -p ittai-ui --example gallery
```

Search benchmark details and numbers are in `docs/performance.md`.

Extract translation strings into `po/ittai.pot`:

```
./scripts/extract-strings.sh
```

Run `cargo xtask index` after changing a ToolSpec or scaffolding a tool so the
embedded index (`assets/index/tools.json`) stays in sync. The workspace check
`cargo test --workspace` fails if the index does not match the pack specs.

Offscreen screenshots of the dashboard (light or dark, any page):

```
cargo run -p ittai-dashboard --example screenshot -- --theme dark --page all-tools --out /tmp/all-tools.png
```

## Host, launcher and CLI (unpackaged)

The background host starts through D-Bus activation. For an unpackaged build,
build the binaries and install the host service file with an absolute path to
your build:

```
cargo build --release -p ittai-host -p ittai-launcher -p ittai-cli -p ittai-dashboard -p ittai-tools-core
mkdir -p ~/.local/share/dbus-1/services
sed "s|/usr/bin/ittai-host|$PWD/target/release/ittai-host|" \
  packaging/io.github.abhijeet-rai.Ittai.Host.service \
  > ~/.local/share/dbus-1/services/io.github.abhijeet-rai.Ittai.Host.service
```

Keep the binaries together in `target/release/` or on `PATH` so sibling lookup
works. The IPC contract, actions, errors and service file are in
`docs/ipc.md`. Shortcut and autostart steps for each desktop are in
`docs/shortcuts.md`. Launcher and host measurements are in
`docs/performance.md`.

Optional layer-shell support for wlr-layer-shell compositors is behind the
`layer-shell` cargo feature and is off by default:

```
cargo check -p ittai-launcher --features layer-shell
```

It needs the `gtk4-layer-shell` development package; on GNOME the launcher uses
a normal window.

## Licenses

New dependencies must pass the license, ban, source and advisory checks in
`deny.toml`:

```
cargo deny check
```
