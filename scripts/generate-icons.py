#!/usr/bin/env python3
"""Generate ittai tool glyphs, symbolic variants and category icon tiles.

The glyphs are original line drawings on a 24 px grid with a 1.75 px stroke.
Run from anywhere: python3 scripts/generate-icons.py
"""

from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "assets" / "icons"
HICOLOR = ICONS / "hicolor"

GLYPHS = {
    "merge": """
      <path d="M5 3v5.5c0 2.5 2 4.5 4.5 4.5H12"/>
      <path d="M19 3v5.5c0 2.5-2 4.5-4.5 4.5H12"/>
      <path d="M12 13v8"/>
      <path d="M8.5 17.5 12 21l3.5-3.5"/>
    """,
    "split": """
      <path d="M12 3v6"/>
      <path d="M12 9H8.5C6 9 4.5 11 4.5 13.5V16"/>
      <path d="M12 9h3.5c2.5 0 4 2 4 4.5V16"/>
      <path d="M2 16l2.5 3L7 16"/>
      <path d="M14.5 16l2.5 3 2.5-3"/>
    """,
    "compress": """
      <path d="M3.5 3.5 9 9"/>
      <path d="M5.5 9H9V5.5"/>
      <path d="M20.5 3.5 15 9"/>
      <path d="M18.5 9H15V5.5"/>
      <path d="M3.5 20.5 9 15"/>
      <path d="M5.5 15H9V18.5"/>
      <path d="M20.5 20.5 15 15"/>
      <path d="M18.5 15H15V18.5"/>
    """,
    "convert": """
      <path d="M20 12a8 8 0 0 1-13.6 5.7"/>
      <path d="M4 12a8 8 0 0 1 13.6-5.7"/>
      <path d="M17.5 2.5V7H13"/>
      <path d="M6.5 21.5V17H11"/>
    """,
    "scan": """
      <path d="M4 8V5.5C4 4.7 4.7 4 5.5 4H8"/>
      <path d="M16 4h2.5c.8 0 1.5.7 1.5 1.5V8"/>
      <path d="M20 16v2.5c0 .8-.7 1.5-1.5 1.5H16"/>
      <path d="M8 20H5.5C4.7 20 4 19.3 4 18.5V16"/>
      <path d="M8 9h8"/>
      <path d="M8 12h8"/>
      <path d="M8 15h5"/>
    """,
    "crop": """
      <path d="M7 3v13.5c0 1.1.9 2 2 2H21"/>
      <path d="M3 7h13.5c1.1 0 2 .9 2 2V21"/>
    """,
    "rotate": """
      <path d="M20 12a8 8 0 1 1-2.3-5.7"/>
      <path d="M20 4v5h-5"/>
    """,
    "resize": """
      <path d="M14 4h6v6"/>
      <path d="M20 4l-6 6"/>
      <path d="M10 20H4v-6"/>
      <path d="M4 20l6-6"/>
    """,
    "image": """
      <rect x="3" y="4" width="18" height="16" rx="2.5"/>
      <circle cx="8.5" cy="9.5" r="1.5"/>
      <path d="M4 17l4.5-4.5 3.5 3.5 2.5-2.5 5.5 5.5"/>
    """,
    "video": """
      <rect x="3" y="5" width="18" height="14" rx="3"/>
      <path d="M10 9.3l4.8 2.7-4.8 2.7z"/>
    """,
    "audio": """
      <path d="M4 10v4"/>
      <path d="M8 6v12"/>
      <path d="M12 3v18"/>
      <path d="M16 7v10"/>
      <path d="M20 10v4"/>
    """,
    "mic": """
      <rect x="9" y="3" width="6" height="11" rx="3"/>
      <path d="M5.5 11.5a6.5 6.5 0 0 0 13 0"/>
      <path d="M12 18v3"/>
      <path d="M8.5 21h7"/>
    """,
    "text": """
      <rect x="4" y="3" width="16" height="18" rx="2.5"/>
      <path d="M8 8h8"/>
      <path d="M8 12h8"/>
      <path d="M8 16h5"/>
    """,
    "translate": """
      <path d="M3.5 18l4.25-11 4.25 11"/>
      <path d="M5.2 14.5h5.1"/>
      <path d="M14.5 8.5h6"/>
      <path d="M17.5 8.5v9.5"/>
      <path d="M14.5 18h6"/>
      <path d="M14.5 13.25h6"/>
    """,
    "redact": """
      <path d="M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6z"/>
      <circle cx="12" cy="12" r="2.5"/>
      <path d="M4 4l16 16"/>
    """,
    "sign": """
      <path d="M4 13c1.5-3 3-4 4-1s2 3 3.5 0 2.5-4 3.5-1 2.5 2 5 0"/>
      <path d="M5 19h14"/>
    """,
    "lock": """
      <rect x="5" y="10" width="14" height="10" rx="2.5"/>
      <path d="M8 10V7a4 4 0 0 1 8 0v3"/>
      <path d="M12 14v2.5"/>
    """,
    "stamp": """
      <path d="M9 4.5h6v3.5c0 1 .4 1.8 1.2 2.8.8 1 1.3 2 1.3 3H6.5c0-1 .5-2 1.3-3 .8-1 1.2-1.8 1.2-2.8z"/>
      <path d="M4 17.5h16V20H4z"/>
    """,
    "hash": """
      <path d="M9 4l-1.5 16"/>
      <path d="M16.5 4L15 20"/>
      <path d="M4.5 9h16"/>
      <path d="M3.5 15h16"/>
    """,
    "archive": """
      <rect x="3" y="4" width="18" height="4" rx="1.5"/>
      <path d="M5 8v10.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V8"/>
      <path d="M10 12h4"/>
    """,
    "extract": """
      <path d="M4 14v5c0 .6.4 1 1 1h14c.6 0 1-.4 1-1v-5"/>
      <path d="M12 15V4"/>
      <path d="M8 8l4-4 4 4"/>
    """,
    "rename": """
      <path d="M4 7h10"/>
      <path d="M11 4l3 3-3 3"/>
      <path d="M20 17H10"/>
      <path d="M13 14l-3 3 3 3"/>
    """,
    "organize": """
      <path d="M3.5 6.5h6l1.5 2h9.5v10.5h-17z"/>
      <path d="M3.5 8.5v-3h6l1.5 2h9.5v1"/>
      <path d="M8 13h8"/>
      <path d="M8 16h5"/>
    """,
    "color-picker": """
      <path d="M12 3.5c-4.7 0-8.5 3.8-8.5 8.5s3.8 8.5 8.5 8.5c1.3 0 2.2-.9 2.2-2 0-.6-.2-1-.5-1.5-.3-.4-.5-.8-.5-1.3 0-1.1.9-2 2-2h2.3c2.3 0 4-1.8 4-4.1C21.5 6.3 17.4 3.5 12 3.5Z"/>
      <circle cx="7.5" cy="11" r="1.1"/>
      <circle cx="10" cy="7.5" r="1.1"/>
      <circle cx="14.5" cy="7.5" r="1.1"/>
      <circle cx="17" cy="11" r="1.1"/>
    """,
    "emoji-picker": """
      <circle cx="12" cy="12" r="8.5"/>
      <path d="M8.5 14c.9 1.4 2.1 2.1 3.5 2.1s2.6-.7 3.5-2.1"/>
      <circle cx="9" cy="10" r="1"/>
      <circle cx="15" cy="10" r="1"/>
    """,
    "qr-studio": """
      <rect x="3.5" y="3.5" width="7" height="7" rx="1"/>
      <rect x="13.5" y="3.5" width="7" height="7" rx="1"/>
      <rect x="3.5" y="13.5" width="7" height="7" rx="1"/>
      <path d="M14 14h2.5v2.5H14z"/>
      <path d="M17.5 17.5H21V21h-3.5z"/>
      <path d="M14 20h1"/>
      <path d="M20.5 14v1"/>
    """,
    "system-monitor": """
      <rect x="3" y="4" width="18" height="14" rx="2.5"/>
      <path d="M6 12h2.5l2-4 3 8 2-4H18"/>
      <path d="M9 21h6"/>
      <path d="M12 18v3"/>
    """,
    "duplicates": """
      <rect x="3.5" y="3.5" width="11" height="11" rx="1.5"/>
      <rect x="9.5" y="9.5" width="11" height="11" rx="1.5"/>
      <path d="M6.5 7.5h5"/>
      <path d="M12.5 13.5h5"/>
      <path d="M12.5 16.5h3"/>
    """,
    "folder-size": """
      <path d="M3.5 6.5h6l1.5 2h9.5v10.5h-17z"/>
      <rect x="6" y="11" width="4" height="6"/>
      <rect x="11" y="13" width="3" height="4"/>
      <rect x="15" y="10.5" width="3" height="6.5"/>
    """,
    "batch": """
      <rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/>
      <rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/>
      <rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/>
      <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>
    """,
    "history": """
      <path d="M4 12a8 8 0 1 0 2.3-5.7"/>
      <path d="M4 4v4.5h4.5"/>
      <path d="M12 8v4.5l3 2"/>
    """,
    "star": """
      <path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.2 1 5.8L12 17l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z"/>
    """,
    "calculator": """
      <rect x="4" y="3" width="16" height="18" rx="2.5"/>
      <rect x="7" y="6" width="10" height="4" rx="1"/>
      <path d="M8 14h.01"/><path d="M12 14h.01"/><path d="M16 14h.01"/>
      <path d="M8 17.5h.01"/><path d="M12 17.5h.01"/><path d="M16 17.5h.01"/>
    """,
    "notes": """
      <path d="M5 3.5h10l4 4V20a.5.5 0 0 1-.5.5h-13A.5.5 0 0 1 5 20z"/>
      <path d="M15 3.5V8h4.5"/>
      <path d="M8.5 12h7"/><path d="M8.5 15.5h7"/><path d="M8.5 19h4"/>
    """,
    "text-tools": """
      <path d="M5 5h8"/><path d="M9 5v13"/><path d="M6.5 18h5"/>
      <path d="M15.5 9l1.2 3 3 1.2-3 1.2-1.2 3-1.2-3-3-1.2 3-1.2z"/>
    """,
    "converter": """
      <rect x="3" y="5" width="6" height="5" rx="1.5"/>
      <rect x="15" y="14" width="6" height="5" rx="1.5"/>
      <path d="M12 7.5h6.5"/><path d="M16.5 5l2.5 2.5-2.5 2.5"/>
      <path d="M12 16.5H5.5"/><path d="M7.5 14L5 16.5 7.5 19"/>
    """,
    "clock": """
      <circle cx="12" cy="12" r="8.5"/>
      <path d="M12 7.5V12l3.2 2"/>
    """,
    "timer": """
      <circle cx="12" cy="13" r="7.5"/>
      <path d="M12 9.5V13l2.6 1.7"/>
      <path d="M9.5 3.5h5"/>
      <path d="M12 3.5v2"/>
    """,
}

# Category palettes used for tool icon tiles.
CATEGORIES = {
    "documents": {
        "a": "#6366f1",
        "b": "#4338ca",
        "fg": "#ffffff",
        "glyphs": ["merge", "split", "compress", "convert", "converter", "redact", "sign", "stamp"],
    },
    "images": {
        "a": "#22d3ee",
        "b": "#0369a1",
        "fg": "#ffffff",
        "glyphs": ["image", "crop", "rotate", "resize", "color-picker", "qr-studio"],
    },
    "media": {
        "a": "#8b5cf6",
        "b": "#5b21b6",
        "fg": "#ffffff",
        "glyphs": ["video", "audio", "mic"],
    },
    "text": {
        "a": "#3b82f6",
        "b": "#1d4ed8",
        "fg": "#ffffff",
        "glyphs": ["text", "text-tools", "notes", "scan", "translate", "emoji-picker"],
    },
    "files": {
        "a": "#64748b",
        "b": "#3f4a63",
        "fg": "#ffffff",
        "glyphs": ["archive", "extract", "hash", "batch", "rename", "organize", "duplicates", "folder-size"],
    },
    "system": {
        "a": "#fbbf24",
        "b": "#d97706",
        "fg": "#231703",
        "glyphs": ["lock", "history", "star", "calculator", "clock", "timer", "system-monitor"],
    },
}

STROKE_ATTRS = 'fill="none" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"'


def glyph_svg(body: str, stroke: str, size: int = 24, raw: bool = False) -> str:
    if raw:
        return f"""<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24">
  <g {STROKE_ATTRS} stroke="{stroke}">{body}
  </g>
</svg>
"""
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24">
  <g {STROKE_ATTRS} stroke="{stroke}">{body}
  </g>
</svg>
"""


def tile_svg(body: str, category: dict) -> str:
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="{category['a']}"/>
      <stop offset="1" stop-color="{category['b']}"/>
    </linearGradient>
    <linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#ffffff" stop-opacity="0.3"/>
      <stop offset="0.55" stop-color="#ffffff" stop-opacity="0"/>
    </linearGradient>
  </defs>
  <rect x="0" y="0" width="64" height="64" rx="14" fill="url(#bg)"/>
  <rect x="0" y="0" width="64" height="64" rx="14" fill="url(#sheen)"/>
  <rect x="0.75" y="0.75" width="62.5" height="62.5" rx="13.25" fill="none" stroke="#ffffff" stroke-opacity="0.28" stroke-width="1.5"/>
  <g transform="translate(17 17) scale(1.25)" {STROKE_ATTRS} stroke="{category['fg']}">{body}
  </g>
</svg>
"""


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def main() -> None:
    glyph_dir = ICONS / "glyphs"
    symbolic_dir = ICONS / "symbolic"
    tools_dir = ICONS / "tools"
    actions_dir = HICOLOR / "scalable" / "actions"

    for name, body in GLYPHS.items():
        # Original 24 px source glyph (currentColor lets tools tint it).
        write(glyph_dir / f"{name}.svg", glyph_svg(body, "currentColor"))
        # Symbolic variant for GTK icon themes. GTK recolors #2e3436.
        symbolic = glyph_svg(body, "#2e3436")
        write(symbolic_dir / f"{name}-symbolic.svg", symbolic)
        write(actions_dir / f"ittai-{name}-symbolic.svg", symbolic)

    seen = set()
    for category_name, category in CATEGORIES.items():
        for glyph in category["glyphs"]:
            if glyph not in GLYPHS:
                raise SystemExit(f"unknown glyph {glyph}")
            if glyph in seen:
                raise SystemExit(f"glyph {glyph} is in two categories")
            seen.add(glyph)
            write(
                tools_dir / category_name / f"{glyph}.svg",
                tile_svg(GLYPHS[glyph], category),
            )

    missing = sorted(set(GLYPHS) - seen)
    if missing:
        raise SystemExit(f"glyphs without a category: {', '.join(missing)}")

    print(f"wrote {len(GLYPHS)} glyphs, {len(GLYPHS)} symbolic icons, and {len(seen)} tool tiles")


if __name__ == "__main__":
    main()
