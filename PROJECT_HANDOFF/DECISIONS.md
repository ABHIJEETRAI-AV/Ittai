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
