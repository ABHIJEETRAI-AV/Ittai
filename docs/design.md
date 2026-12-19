# ittai design

Flat grayscale plus one yellow scale. White, black, grayscale neutrals and the
yellow ramp only. Yellow is a fill, never body text on white. Black text on
yellow 500 is the primary button. No blur, gradients or glow.

## Palette

Tokens live in `assets/styles/tokens.css`; themes in `light.css` and `dark.css`.

| Name | Light | Dark | Use |
|---|---|---|---|
| ink | `#0A0A0A` | `#0A0A0A` | Text, glyphs, primary button text |
| paper | `#FFFFFF` | `#0B0B0B` | Window and page surface |
| surface | `#F5F5F5` | `#151515` | Cards, rail, inputs |
| surface raised | `#EBEBEB` | `#1F1F1F` | Hover, chips, secondary fills |
| border | `#D4D4D4` | `#2E2E2E` | 1 px solid borders |
| text | `#0A0A0A` | `#F5F5F5` | Body text |
| text muted | `#6B6B6B` | `#BDBDBD` | Descriptions, hints |

Yellow scale: yellow 50 `#FFFBE6`, 100 `#FFF3B8`, 300 `#FFE066`, 500
`#FFD000`, 600 `#E6B800`, 700 `#B38F00`. Primary button is ink `#0A0A0A` on
yellow 500. Tool tiles are pale yellow with a black glyph. Dark theme may use
yellow 500 or 300 as text.

## Contrast (WCAG 2.1, calculated from the palette)

| Foreground | Background | Ratio | Result |
|---|---|---|---|
| ink `#0A0A0A` | white `#FFFFFF` | 19.80 | AAA |
| ink `#0A0A0A` | yellow 50 `#FFFBE6` | 19.04 | AAA |
| ink `#0A0A0A` | yellow 100 `#FFF3B8` | 17.69 | AAA |
| ink `#0A0A0A` | yellow 300 `#FFE066` | 15.18 | AAA |
| ink `#0A0A0A` | yellow 500 `#FFD000` | 13.46 | AAA (primary button) |
| ink `#0A0A0A` | yellow 600 `#E6B800` | 10.58 | AAA |
| ink `#0A0A0A` | yellow 700 `#B38F00` | 6.45 | AA normal, AAA large |
| `#525252` | white `#FFFFFF` | 7.81 | AAA |
| `#6B6B6B` | white `#FFFFFF` | 5.33 | AA normal |
| `#525252` | `#F5F5F5` | 7.17 | AAA |
| `#6B6B6B` | `#F5F5F5` | 4.89 | AA normal |
| `#F5F5F5` | `#0B0B0B` | 18.05 | AAA |
| `#F5F5F5` | `#151515` | 16.75 | AAA |
| `#F5F5F5` | `#1F1F1F` | 15.12 | AAA |
| `#BDBDBD` | `#151515` | 9.72 | AAA |
| `#A3A3A3` | `#151515` | 7.24 | AAA |
| `#BDBDBD` | `#1F1F1F` | 8.77 | AAA |
| yellow 500 `#FFD000` | `#151515` | 12.41 | AAA |
| yellow 300 `#FFE066` | `#0B0B0B` | 15.10 | AAA |
| yellow 700 `#B38F00` | `#151515` | 5.95 | AA normal, AAA large |
| white `#FFFFFF` | yellow 500 `#FFD000` | 1.47 | FAIL: never used |
| yellow 500 `#FFD000` | white `#FFFFFF` | 1.47 | FAIL: never used |
| yellow 700 `#B38F00` | white `#FFFFFF` | 3.07 | AA large only: never used for body text |

## Shape and type

- Radius 8 for controls and chips, 12 for cards and the launcher window.
- 1 px solid borders. One shadow level (`--shadow-float`) only for floating
  windows such as the launcher.
- 8 px grid; spacing 4/8/12/16/24/32.
- System UI font for text, system monospace for code, numbers and paths.
- Motion is under 150 ms and turns off with the reduced-motion setting or the
  desktop `gtk-interface-reduced-motion` preference.

## Components

`assets/styles/components.css` styles GTK widgets through the `ittai-*`
classes: `ittai-window`, `ittai-nav-rail`, `ittai-nav-item`,
`ittai-nav-active`, `ittai-home-search`, `ittai-chip`, `ittai-chip:checked`,
`ittai-card-tile`, `ittai-card-name`, `ittai-card-desc`, `ittai-card-star`,
`ittai-card-star-active`, `ittai-icon-tile` (pale-yellow square, black glyph,
40 px normal, 56 px large), `ittai-primary`, `ittai-button`,
`ittai-page-title`, `ittai-page-description`, `ittai-section-title`,
`ittai-setting-row`, plus the existing tool window classes.

Home layout: a 216 px nav rail (brand mark, Tools, Plugin Store, Settings) and
the Tools page with a large search entry, category chips, Favorites, Recent
and an "All tools" grid of cards. Each card starts `ittai tool <id>` in a new
process. Favorites and Recent come from SQLite on a worker thread after the
window is shown.

## Icons

- Set: Lucide v0.469.0 outline icons (ISC license).
- Source: `assets/icons/lucide/ittai-<name>-symbolic.svg`.
- License notice: `assets/licenses/Lucide-ISC.txt` and
  `assets/licenses/README.md`.
- GTK symbolic recoloring fills shapes and ignores strokes, so each Lucide
  icon was converted to filled outline paths (round caps and joins, 2 px
  stroke) that GTK recolors through CSS `color`.
- Bundle: `assets/ittai.gresource.xml` compiles the icons into one GResource
  at `/io/github/abhijeet-rai/Ittai/icons/scalable/actions/`; the theme
  registers that path with GtkIconTheme.
- Tool tile: pale-yellow square with a black glyph only, no other decoration.

## App mark

Three options, black and yellow only, at most three glyph shapes, readable at
16 px:

- `assets/branding/option-a.svg`: yellow rounded square with a black "i"
  (square dot and rounded bar).
- `assets/branding/option-b.svg`: black rounded square with a yellow "t".
- `assets/branding/option-c.svg`: yellow rounded square with a black "it"
  gesture.

PNG renders at 16, 48 and 256 px are in `docs/branding-options/`
(`option-{a,b,c}-{16,48,256}.png`). The chosen mark will replace the installed
icon; until then no app mark is installed.

## Screenshots

`docs/screenshots/home-light.png` and `home-dark.png` come from
`cargo run -p ittai --example dashboard_screenshot -- --theme light|dark --seed
--out <file>`. The `reference/` folder was missing, so these could not be
compared against the reference images.
