# Asset licenses

## Icons

### Lucide (current app icons)

Tool and interface icons in `assets/icons/lucide/` are from Lucide
(https://lucide.dev), version 0.469.0. Lucide is licensed under the ISC
License. See `Lucide-ISC.txt`. The SVGs were copied from `lucide-static`, with
`currentColor` replaced by `#0A0A0A` so GTK can recolor them as symbolic icons
through the theme color. GTK symbolic icons fill SVG shapes and ignore strokes,
so the Lucide SVGs were converted from 2 px strokes to filled outline paths
before bundling. The ISC license and copyright notice in `Lucide-ISC.txt`
apply to the derived icons.

### Phosphor (style board bold and duotone sets)

`assets/icons/phosphor/` contains bold and duotone icons from Phosphor Icons
(https://phosphoricons.com), downloaded from `phosphor-icons/core`. Phosphor is
licensed under the MIT License; see `Phosphor-MIT.txt`. Files use the original
`viewBox="0 0 256 256"` and `currentColor` was replaced with `#0A0A0A` for GTK
symbolic recoloring. Resource names are `ittai-ph-<name>-symbolic` (bold) and
`ittai-duo-<name>-symbolic` (duotone).

## Fonts

`assets/fonts/BricolageGrotesque-ExtraBold.ttf` is a static subset of
Bricolage Grotesque (https://github.com/ateliertriay/bricolage), instantiated
from the variable font at weight 800, optical size 96 and width 100, then
subset to Basic Latin, Latin-1 and common punctuation. It is licensed under the
SIL Open Font License 1.1; see `BricolageGrotesque-OFL.txt`.
