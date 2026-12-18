# ittai design system

Calm surfaces, sharp details. The palette is indigo, violet, electric blue and
cyan, with amber as the only warm accent. Gradients are reserved for brand
moments: the app icon, active selections, primary buttons, the focus ring and
the signature hairline on active or focused glass surfaces.

## Tokens

Files in `assets/styles/`:

- `tokens.css`: palette, spacing, radius, type scale, motion, brand gradients,
  glass blur radius and default semantic colors. Base semantic values match
  the dark theme.
- `light.css`: redefines semantic colors and libadwaita `@define-color` names
  for light. It is designed for daylight surfaces, not an inversion of dark.
- `dark.css`: redefines semantic colors and libadwaita named colors for dark.
- `components.css`: shared widget classes, glass and accent classes, motion
  rules guarded by `prefers-reduced-motion`.

The theme manager loads `tokens.css` at priority 600, `light.css` or
`dark.css` at 610, and `components.css` at 620. CSS custom properties work
across providers, so accent, glass and component rules override the theme
values cleanly.

### Scales

| Token | Values |
|---|---|
| Spacing | 8, 16, 24, 32, 40, 48, 64 px (8 px grid) |
| Radius | 10, 14, 20 px, plus pill for badges |
| Elevation | `--ittai-shadow-1` cards, `--ittai-shadow-2` raised or hovered surfaces, `--ittai-shadow-3` toasts and popovers |
| Motion | 120, 200, 320 ms, one easing curve `cubic-bezier(0.2, 0.8, 0.2, 1)` |
| Type | brand 22 px, page title 26 px, section 18 px, body 15 px, small 13 px, badge 12 px |

### Surfaces

Cards are translucent RGBA surfaces with a soft tint wash, a 1 px hairline
border, an inset top highlight and one soft shadow. The window has three
low-opacity radial washes (indigo, cyan, violet) behind the content. A focused
or active glass surface gets the signature 2 px gradient hairline across its
top edge, drawn with a layered `background-image` and `background-size`.

Glass effect modes:

- `Auto`: adds `backdrop-filter: blur(18px)` to glass surfaces when GTK
  supports it (GTK 4.22 and newer) and high contrast is off. Falls back to
  translucent surfaces without blur otherwise.
- `Translucent`: translucent surfaces only, no backdrop blur. Use it on weak
  GPUs.
- `Solid`: opaque surfaces from the `*-solid` tokens. It keeps the tint washes,
  hairline borders, shadows and brand gradients, so it is a finished look.

### Contrast

Measured with the WCAG relative luminance formula on the effective surface
colors (translucent card blended over the window background, and solid cards):

| Pair | Ratio |
|---|---|
| Light text on card | 17.35:1 |
| Light muted text on card | 7.13:1 |
| Light subtle text on panel | 5.25:1 |
| Light accent text (indigo) on card | 7.70:1 |
| Light primary button text on gradient ends | 6.70:1 to 7.90:1 |
| Dark text on card | 15.63:1 |
| Dark muted text on card | 8.10:1 |
| Dark subtle text on panel | 6.78:1 |
| Dark accent text (indigo) on card | 8.90:1 |
| Dark primary button text on gradient ends | 6.29:1 to 6.70:1 |
| Amber primary button text on gradient ends | 8.18:1 to 10.52:1 |

All body text, muted text, accent text and primary button labels meet WCAG AA
(4.5:1 or more) in both themes and for all five accent colors. `#6366F1` is
never used behind white text because it measures 4.47:1.

## What GTK 4.22 really supports

Tested on the installed GTK 4.22.4 runtime with a parser and pixel probe.

| Feature | Result |
|---|---|
| CSS custom properties and `var()` in `:root` | Works for colors, lengths, shadows, gradients, transitions and lists. Class-scoped and cross-provider overrides work. |
| `@define-color` and `alpha()` | Works. Used for libadwaita named colors. |
| `rgba(r, g, b, a)` | Works. The CSS Color 4 slash syntax `rgb(r g b / a)` is rejected. |
| `color-mix()` | Not supported. |
| Layered `background-image` with `background-size`, `background-position`, `background-repeat` | Works. The gradient hairline uses this and was checked in rendered pixels. |
| `radial-gradient()` and `linear-gradient()` | Work, including inside custom properties. |
| `box-shadow` with multiple shadows and inset | Works. |
| `filter: blur()`, `filter: brightness()` | Parsed and rendered by GTK. |
| `backdrop-filter: blur()` | Supported since GTK 4.22. A pixel probe confirmed it blurs content behind a widget inside the window. |
| `@media (prefers-reduced-motion: reduce)` | Works. Set per CSS provider with `Gtk.CssProvider:prefers-reduced-motion` (since 4.22). |
| `letter-spacing`, `outline`, `outline-offset` | Accepted. |
| CSS transitions | Accepted; guarded with `prefers-reduced-motion`. |

## Glass and compositors

GTK 4.22 can blur the in-window backdrop behind a widget. It cannot make the
compositor blur the desktop behind the whole window by itself, and the app
never depends on that.

| Desktop | What is possible |
|---|---|
| GNOME (Mutter), Wayland | No public API for apps to request blur behind a window in this stack. In-window `backdrop-filter` blur works through GTK 4.22. |
| GNOME (Mutter), X11 | Same as Wayland. A compositor such as picom could blur transparent windows, but ittai does not require it. |
| KDE Plasma (KWin), Wayland or X11 | KWin can blur behind windows through window rules. ittai does not request it; in-window blur works through GTK 4.22. |
| Hyprland / wlroots | Compositor blur needs compositor rules and a newer GTK background-effect request. ittai does not depend on it. |
| Other X11 with a compositor | Depends on compositor configuration. ittai works without blur. |
| No compositor | Solid or translucent surfaces still render correctly. |

The look is built from translucent RGBA surfaces, gradient washes and
hairlines. It looks complete with no blur at all; blur in `Auto` only adds
softness to the in-window wash.

## Widget catalog

All widgets live in `ittai-ui`. Each interactive control has an accessible
label and is reachable with Tab and the arrow keys.

| Widget | Style class | Notes |
|---|---|---|
| `Card` | `.ittai-card` | Glass container with radius 14, hairline and elevation 1. Modifiers: `.tight` (16 px padding), `.list` (8 px padding for rows), `.is-active` (gradient hairline and elevation 2). |
| `ToolCard` | `button.ittai-tool-card` | Clickable tool row: category icon tile, name, description and optional badge. Hover raises to elevation 2; focus or `.is-active` shows the gradient hairline and a 2 px focus outline. Accessible name combines tool name and description. |
| `SectionHeader` | `.ittai-section-header` | Section title (`.ittai-section-title`) with optional subtitle (`.ittai-section-subtitle`) and optional trailing widget. |
| `SearchEntry` | `entry.ittai-search-entry` | Rounded search field with sheen, hairline, accent border on focus and a focus halo. Placeholder and accessible label are translated. |
| `Toast` | `.ittai-toast` | Floating message on elevation 3 with optional action button. Fades in and out in 200 ms; opacity transition turns off with reduced motion. |
| `EmptyState` | `.ittai-empty-state` | Centered glass card with a 64 px tinted icon tile, title, description and optional action. Used on every empty page. |
| `CapabilityNotice` | `.ittai-capability-notice` | Amber-tinted banner with warning icon, title, explanation and one real action. Used when a dependency is missing or a desktop limit applies. |
| `PrimaryButton` | `button.ittai-primary` | Accent gradient button with elevation 1, brighter on hover and a 2 px focus outline. Text color is chosen for AA contrast per accent. |
| `ToggleRow` | `.ittai-toggle-row` | Title, description and switch in one row. The switch carries the accessible label of the row title. |
| Helper: sidebar row | `.ittai-sidebar-row` | Navigation row with hover fill; `.is-active` gets the accent-soft fill and a 3 px gradient hairline on the left edge. |
| Helper: icon tile | `.ittai-icon-tile` | 44 px rounded-square tile (`.large` 64 px) tinted by category class `.category-documents`, `.category-images`, `.category-media`, `.category-text`, `.category-files` or `.category-system`. |
| Helper: badge | `.ittai-badge` | Pill badge; modifiers `.ittai-badge-amber` and `.ittai-badge-muted`. |
| Helper: brand word | `.ittai-brand-word` | Lowercase `ittai` in weight 800 with a short gradient hairline below it. |

## Tool icon system

Icons are generated, not drawn one by one. `scripts/generate-icons.py` holds
the source of truth and writes:

- `assets/icons/glyphs/<name>.svg`: 24 original glyphs on a 24 px grid with a
  1.75 px stroke, round caps and joins, `currentColor`.
- `assets/icons/symbolic/<name>-symbolic.svg`: the symbolic variant of each
  glyph (`#2e3436`), which GTK recolors with the theme foreground color.
- `assets/icons/hicolor/scalable/actions/ittai-<name>-symbolic.svg`: the
  installable symbolic icons used as `ittai-<name>-symbolic` icon names.
- `assets/icons/tools/<category>/<glyph>.svg`: generated 64 px rounded-square
  tiles tinted with the category gradient and the white or dark glyph.

Glyphs: `merge`, `split`, `compress`, `convert`, `scan`, `crop`, `rotate`,
`resize`, `image`, `video`, `audio`, `mic`, `text`, `translate`, `redact`,
`sign`, `lock`, `stamp`, `hash`, `archive`, `extract`, `batch`, `history`,
`star`.

Categories and tile colors:

| Category | Gradient | Glyph color |
|---|---|---|
| `documents` | indigo `#6366F1` to `#4338CA` | white |
| `images` | cyan `#22D3EE` to `#0369A1` | white |
| `media` | violet `#8B5CF6` to `#5B21B6` | white |
| `text` | electric blue `#3B82F6` to `#1D4ED8` | white |
| `files` | slate `#64748B` to `#3F4A63` | white |
| `system` | amber `#FBBF24` to `#D97706` | dark `#231703` |

To add a tool icon, add or reuse a glyph in `GLYPHS`, put it in a category and
run `python3 scripts/generate-icons.py`. In Rust, `IconTile` combines the
category CSS class with the symbolic icon name, so the glyph recolors with the
theme and hundreds of tools need no hand-drawn artwork.

## App icon

Master artwork: `assets/branding/ittai.svg` (512 px viewBox). Two overlapping
translucent glass panes tilted like a prism, a crisp faceted crystal in front,
violet-blue-cyan iridescence and a small bright point at the center. No
penguins, gears, terminals or lightbulbs.

- Symbolic variant: `assets/branding/ittai-symbolic.svg`.
- Review renders: `assets/branding/renders/ittai-16.png`,
  `ittai-48.png`, `ittai-256.png`.
- Hicolor layout: `assets/icons/hicolor/<size>x<size>/apps/io.github.abhijeet-rai.Ittai.png`
  for 16, 24, 32, 48, 64, 128, 256 and 512 px, plus
  `scalable/apps/io.github.abhijeet-rai.Ittai.svg` and
  `symbolic/apps/io.github.abhijeet-rai.Ittai-symbolic.svg`.
- Re-render: `python3 scripts/render-brand.py`.
- Install for the user: `./scripts/install-icons.sh` copies the hicolor layout
  to `${XDG_DATA_HOME:-~/.local/share}/icons/hicolor` and installs
  `packaging/io.github.abhijeet-rai.Ittai.desktop`.

## Accessibility and translation

- Every interactive widget gets an accessible label. Icon-only buttons use
  `AccessibleProperty::Label`; switches and entries carry their visible label.
- Navigation uses a `Gtk.ListBox` with selection and a focusable row, so Tab
  reaches the sidebar and arrow keys move between pages. Pages scroll inside a
  `Gtk.ScrolledWindow`. Focus is visible with a 2 px accent outline and the
  gradient hairline on active surfaces.
- All UI strings pass through `ittai_core::i18n::tr` (or `tr_plural`). The
  gettext domain is `ittai`. `scripts/extract-strings.sh` extracts strings with
  `xgettext` into `po/ittai.pot` and merges existing `po/*.po` files.
- Reduced motion: system preference comes from
  `Gtk.Settings:gtk-interface-reduced-motion` (GTK 4.22); the user setting
  `reduce_motion` in `settings.toml` also turns it on. The theme manager sets
  `prefers-reduced-motion: reduce` on the component CSS provider and all CSS
  transitions are disabled in that mode.

## Dashboard structure

- One window with a sidebar brand mark, seven navigation rows (Home, All Tools,
  Plugin Store, Installed Plugins, Favorites, Recent Activity, Settings) and a
  stacked content area. Unimplemented pages show an honest empty state instead
  of fake data.
- Home reads only the embedded tool index and a few recent entries from the
  lazy database. All Tools searches the index with `nucleo-matcher`, shows the
  tool glyph, category tone, description and launch state, and reveals the
  quick actions in a tool detail view later.
- Settings applies theme, accent, glass mode and reduced motion live through
  `ThemeManager` and persists them to `settings.toml`; the window updates
  without a restart.
- Each tool launch starts its own process, shows a toast and records usage in
  SQLite lazily. The tool window exits cleanly when closed.
- Review screenshots (offscreen render of the real window):
  `docs/screenshots/light-home.png`, `docs/screenshots/dark-home.png`,
  `docs/screenshots/light-all-tools.png`, `docs/screenshots/dark-settings.png`.
  Re-render with `cargo run -p ittai-dashboard --example screenshot`.
