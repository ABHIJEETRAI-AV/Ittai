# Building ittai

## Quick workflow

Check only the crate you touch while you iterate:

```
cargo check -p ittai-core
cargo check -p ittai-host
```

Run all workspace checks before a commit:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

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

## Licenses

New dependencies must pass a license check against `deny.toml`:

```
cargo deny check licenses
```
