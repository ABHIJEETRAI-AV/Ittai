# Icon licenses

Tool and interface icons are from Lucide (https://lucide.dev), version 0.469.0.
Lucide is licensed under the ISC License. See `Lucide-ISC.txt`.
The SVG files were copied from `lucide-static`, with `currentColor` replaced by
`#0A0A0A` so GTK can recolor them as symbolic icons through the theme color.
No other icon set is bundled.

## Outline conversion

GTK symbolic icons fill SVG shapes and ignore strokes. The Lucide SVGs in
`assets/icons/lucide/` were converted from 2 px strokes to filled outline paths
(round caps and joins) so GTK recolors them correctly through CSS `color`. The
ISC license and copyright notice in `Lucide-ISC.txt` apply to the derived
icons.
