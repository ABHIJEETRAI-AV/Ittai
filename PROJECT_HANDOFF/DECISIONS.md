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
