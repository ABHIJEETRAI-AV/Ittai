# ittai design

Memphis direction: white paper, black ink and the yellow scale, with grayscale
text neutrals. Bold 2 px outlines, zero-blur hard offset shadows, mixed square
corners, pills and circles, Bricolage Grotesque for display type, and Phosphor
Bold/Duotone icons with a yellow misregistration copy. No gradients, glow,
blur, sparkle icons or centered hero blocks.

The chosen board is Memphis and the chosen app mark is reset-a (stem + dot).
Both are rolled out to the dashboard, launcher and every tool through the
shared `ittai-ui` widgets and `assets/styles/*.css`.

## Palette

Tokens live in `assets/styles/tokens.css`; themes in `light.css` and `dark.css`.

| Name | Light | Dark | Use |
|---|---|---|---|
| ink | `#0A0A0A` | `#0A0A0A` | Text, glyphs, outlines, yellow-fill text |
| paper | `#FFFFFF` | `#0B0B0B` | Window and page surface |
| surface | `#FFFFFF` | `#151515` | Cards, inputs |
| pale yellow | `#FFF3B8` | `#1F1F1F` | Hover, pale fills, Home paper accent |
| yellow | `#FFD000` | `#FFD000` | Primary fill, sidebar, selected row |
| border | `#0A0A0A` | `#F5F5F5` | 2 px outlines (white in dark for dark surfaces) |
| text | `#0A0A0A` | `#F5F5F5` | Body text |
| text muted | `#525252` | `#BDBDBD` | Descriptions, hints |

Yellow scale: yellow 50 `#FFFBE6`, 100 `#FFF3B8`, 300 `#FFE066`, 500
`#FFD000`, 600 `#E6B800`, 700 `#B38F00`. Yellow is a fill on light. Black text
on yellow 500 or yellow 300 is used in both themes, including dark-mode
yellow-filled cards, tags and glyphs. Dark mode uses near-black surfaces,
white outlines and yellow hard shadows and accents. Yellow-filled surfaces
keep a black outline so the edge stays readable.

## Contrast (WCAG 2.1, calculated from the palette)

| Foreground | Background | Ratio | Result |
|---|---|---|---|
| ink `#0A0A0A` | white `#FFFFFF` | 19.80 | AAA |
| ink `#0A0A0A` | yellow 500 `#FFD000` | 13.46 | AAA |
| ink `#0A0A0A` | yellow 300 `#FFE066` | 15.18 | AAA |
| ink `#0A0A0A` | yellow 100 `#FFF3B8` | 17.69 | AAA |
| muted `#525252` | white `#FFFFFF` | 7.81 | AAA |
| muted `#525252` | yellow 500 `#FFD000` | 5.31 | AA |
| muted `#525252` | yellow 300 `#FFE066` | 5.99 | AA |
| muted `#525252` | yellow 100 `#FFF3B8` | 6.98 | AA |
| `#F5F5F5` | near-black `#0B0B0B` | 18.05 | AAA |
| `#F5F5F5` | panel `#151515` | 16.75 | AAA |
| muted dark `#BDBDBD` | near-black `#0B0B0B` | 10.48 | AAA |
| muted dark `#BDBDBD` | panel `#151515` | 9.72 | AAA |
| yellow 500 `#FFD000` | near-black `#0B0B0B` | 13.38 | AAA |
| yellow 500 `#FFD000` | panel `#151515` | 12.41 | AAA |
| yellow 300 `#FFE066` | near-black `#0B0B0B` | 15.10 | AAA |
| yellow 500 `#FFD000` | white `#FFFFFF` | 1.47 | FAIL: yellow is fill only on light |
| yellow 300 `#FFE066` | white `#FFFFFF` | 1.30 | FAIL: yellow is fill only on light |

## Shape, shadow and type

- 2 px solid outlines. Outline color is ink on light, paper white on dark, and
  ink on yellow-filled surfaces in both themes.
- Hard zero-blur offset shadows: `4px 4px 0` ink on light, yellow on dark;
  small controls use 2-3 px, Home bento cards 5 px, the sidebar 6 px and the
  launcher 6 px. Press moves 2 px down/right and shrinks the shadow. Motion is
  120 ms and turns off with reduced motion or the desktop
  `gtk-interface-reduced-motion` preference. Hover tilt is `-0.6deg` to
  `-0.8deg` and `translateY(-2px)`.
- Mixed corners: 4 px / 10 px / 18 px / 24 px / 30 px / pill. Card shape classes
  `ittai-shape-a` (rounded), `ittai-shape-b` (leaf), `ittai-shape-c` (cut
  corner), `ittai-shape-d` (pill top) vary per card index; fills cycle white,
  yellow, pale and ink (yellow in dark). No uniform tinted-icon-square cards.
- Focus ring: thick 3 px outer ring (ink light, white dark) and a 2 px yellow
  inner ring.
- Type: Bricolage Grotesque ExtraBold (SIL OFL 1.1,
  `assets/licenses/BricolageGrotesque-OFL.txt`) only for the wordmark,
  headings, card titles and big numbers (25:00, timer, calculator result,
  clock). Subset `assets/fonts/BricolageGrotesque-ExtraBold.ttf` covers Basic
  Latin, Latin-1 and common punctuation. It loads lazily on first window attach
  through `pango_font_map_add_font_file` after extraction to
  `$XDG_CACHE_HOME/ittai/fonts/`; measured first ensure 0.99-1.39 ms, warm
  0.95-1.36 ms. Body text, inputs and tool content stay on the system UI font;
  code and paths use system monospace.

## Motifs and pattern

Eight code-drawn motifs live in `crates/ittai-ui/src/motifs.rs`: `Circle`,
`HalfCircle`, `QuarterCircle`, `Triangle`, `Stripes`, `Dots`, `Checker` and
`Zigzag` (`MotifKind::ALL`). Categories map to motifs for card corner art and
empty states:

| Category | Motif |
|---|---|
| Documents | Half circle |
| Images | Quarter circle |
| Media | Triangle |
| Text | Stripes |
| Files | Dots |
| System | Circle |

`Checker` and `Zigzag` remain in the shared set for accents. Empty states use
a left-aligned layout with a yellow pill icon, short copy and a HalfCircle
sticker on the right. The sidebar texture is `PatternBackground` with
`PatternKind::Dots`, drawn from a cached 16 x 16 Cairo tile; tile build measured
63-99 us. The pattern widget does not force expand, so the nav rail keeps its
232 px width.

## Icons

- Set: Phosphor Bold and Duotone (MIT,
  `assets/licenses/Phosphor-MIT.txt`) in `assets/icons/phosphor/`, bundled by
  `crates/ittai-ui/build.rs` as `ittai-ph-<glyph>-symbolic` and
  `ittai-duo-<glyph>-symbolic`.
- 25 original tool glyph pairs plus 9 bold action glyphs: copy, trash,
  file-plus, floppy-disk, folder-open, arrows-clockwise, arrow-u-up-left,
  warning-circle and x-circle.
- Every glyph is drawn twice: a yellow copy sits 2 px down and right behind the
  ink glyph (`ittai-riso-shadow` / `ittai-riso-main`). This is the riso
  misregistration mark. Featured tiles use Duotone; small marks use Bold.
- Standard GTK icon names used by tools map to bold glyphs: copy, trash,
  file-plus (`document-new`), floppy-disk (`document-save`), folder-open
  (`document-open`), arrows-clockwise (`media-playlist-repeat`),
  arrow-u-up-left (`edit-undo`), settings (`emblem-system`), warning-circle and
  x-circle. `header_button`, `glyph_button` and `set_glyph_icon` in
  `ittai-ui` / `ittai-plugin-sdk` provide the shared paths.
- `assets/icons/lucide/` remains in the tree as an unused earlier asset set;
  the app CSS and GTK theme point at the Phosphor resources.

## Components and layouts

`assets/styles/components.css` styles GTK widgets through the shared classes:
`ittai-window`, `ittai-nav-rail`, `ittai-nav-content`, `ittai-nav-caption`,
`ittai-nav-item`, `ittai-nav-active`, `ittai-home-search-box`,
`ittai-home-search`, `ittai-home-kicker`, `ittai-home-search-hint`,
`ittai-chip`, `ittai-chip-active`, `ittai-card-tile`, `ittai-card-name`,
`ittai-card-desc`, `ittai-card-tag`, `ittai-card-star`,
`ittai-card-star-active`, `ittai-star-on-yellow`, `ittai-star-on-dark`,
`ittai-bento-card`, `ittai-bento-featured`, `ittai-bento-small`,
`ittai-bento-square`, `ittai-bento-big`, `ittai-shape-a..d`,
`ittai-fill-yellow|pale|ink`, `ittai-tool-card`, `ittai-empty-state`,
`ittai-empty-icon`, `ittai-empty-title`, `ittai-empty-description`,
`ittai-empty-art`, `ittai-icon-tile`, `ittai-icon-button`, `ittai-primary`,
`ittai-button`, `ittai-header-action`, `ittai-launcher-frame`,
`ittai-page-title`, `ittai-section-title`, `ittai-setting-row`, plus the tool
header classes. Plain `button` widgets get the same 2 px outline, hard shadow
and press motion; header window controls, dropdown buttons and spin buttons
reset to keep native hit targets.

- Dashboard: 232 px yellow dotted nav rail with the oversized lowercase `ittai`
  wordmark, caption, Home / All Tools / Plugin Store / Settings and a bottom
  note. Nav items are pill rows; the active row is a white bordered pill with a
  hard shadow.
- Home: top line with kicker and tool count, a 64 px thick pill search field
  with riso search glyph and `Ctrl K` hint, then a bento grid: large featured
  Pomodoro card (25:00 numeral, black in light / yellow in dark, Zigzag motif),
  side Calculator (yellow) and Quick Notes, bottom wide Bulk Renamer (yellow)
  and square QR Studio. Search replaces the bento with a 4-column result grid.
- All Tools: display title, thick pill search field, category chips, Favorites
  and Recent flows (loaded from SQLite on a worker thread after the window
  shows) and a 4-column card grid mixing shapes and fills, with category motif
  corner art, category tag, riso glyph and working star toggle.
- Plugin Store: left-aligned empty state with yellow pill icon and motif art;
  copy is "Nothing here yet." / "Plugins will show up here when they are ready."
- Settings: keep existing functional controls (theme, reduce motion, shortcut
  status/bind, About), restyled with the shared cards, rows, switches and
  buttons.
- Launcher: 692 x 467 borderless window with an inner `ittai-launcher-frame`
  (2 px outline, 28 px radius, 6 px hard shadow), pill search entry, result
  rows with riso icon tiles, selected row in yellow with ink text, origin badge
  and quick action buttons. `apps/ittai/examples/launcher_screenshot.rs` renders
  it from the real `Launcher` and embedded index.
- Clicking a card or bento tile starts `ittai tool <id>` in its own process.

## App mark

Chosen mark: reset-a (stem + dot). Yellow square `#FFD000` with a black pill
stem (`x14 y26 w16 h30 rx8`) and offset black square dot (`x34 y10 16x16`),
readable at 16 px. Source `assets/branding/reset-a.svg`; master
`assets/branding/ittai.svg`; symbolic `assets/branding/ittai-symbolic.svg`
(pill + square, ink on transparent).

Installed layout: `assets/icons/hicolor/scalable/apps/io.github.abhijeet-rai.Ittai.svg`,
`assets/icons/hicolor/symbolic/apps/io.github.abhijeet-rai.Ittai-symbolic.svg`
and PNGs at 16, 24, 32, 48, 64, 128, 256 and 512 px under
`assets/icons/hicolor/<size>x<size>/apps/io.github.abhijeet-rai.Ittai.png`.
Preview renders are in `assets/branding/renders/ittai-{16,48,256}.png`; the
three option sheet from the pick step remains at
`docs/branding-options/reset-sheet.png`. Earlier option-a/b/c files are kept
for history.

## Screenshots

All dashboard and launcher images are real GTK window snapshots with
`GSK_RENDERER=cairo` and reduced motion on:

- `docs/screenshots/home-{light,dark}.png` (1180 x 780)
- `docs/screenshots/all-tools-{light,dark}.png` (1180 x 780, unseeded grid)
- `docs/screenshots/plugin-store-{light,dark}.png` (1180 x 780)
- `docs/screenshots/settings-{light,dark}.png` (1180 x 780)
- `docs/screenshots/launcher-{light,dark}.png` (692 x 467)
- `docs/screenshots/tool-<id>-{light,dark}.png` (30 files from `cargo xtask
  smoke`; every tool in both themes)

Commands:

```
cargo run -p ittai --example dashboard_screenshot -- \
  --theme light|dark --page home|tools|settings|plugin-store [--seed] --out <file.png>
cargo run -p ittai --example launcher_screenshot -- --theme light|dark --out <file.png>
PATH=/tmp/ittai-xvfb/root/usr/bin:$PATH cargo xtask smoke
```

The `reference/` folder is missing, so Home could not be compared with external
reference images.

## Art direction boards (kept as reference)

The three prototype boards remain in `assets/styles/boards/*.css` and in
`crates/ittai-ui/examples/style_board.rs`, with snapshots under
`docs/screenshots/boards/board-{memphis,bauhaus,riso}-{light,dark}.png`. They
were built with the shared `ThemeManager`, `Motif`, `PatternBackground` and
display font loader. Memphis was chosen and ported; Bauhaus and Riso are not
used by the app. Earlier measurements on the board phase: Bricolage subset
53,364 B vs Unbounded 62,156 B and Syne 34,004 B; pattern tile build 63-99 us;
GTK 4.22.4 CSS `transform` tested with no parser warning and visible rotation.

## Verification (F2 Memphis rollout, 2026-12-19)

- CSS loads with no GTK parser warnings in dashboard, launcher and smoke runs.
- `cargo xtask feel all`: 15/15 tools pass, zero stalls. Window-visible range
  133-185 ms, budget 250 ms; baseline before rollout was 123-156 ms. Table in
  `docs/feel-gates.md`.
- `cargo xtask smoke`: 15/15 tools pass in light and dark (30/30 cases), cairo
  under Xvfb; widget counts 35-472.
- `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test -p ittai-core --test translation_check` pass.
- Visual review of Home, All Tools, Plugin Store, Settings, launcher and
  representative tool windows (calculator, quick notes, world clock, color
  picker, pomodoro, unit converter, about) in light and dark. Tool windows were
  checked on cairo under Xvfb, not on a live GL/Vulkan desktop.
