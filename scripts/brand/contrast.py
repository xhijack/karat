#!/usr/bin/env python3
"""Contrast of the role pairs in both Karat looks (docs/design-system.md), read straight from their stylesheets.

Usage: python3 -I scripts/brand/contrast.py [sheet.css ...]; without arguments: Graphite and White Paper.
WCAG 2.2 AA limits: 4.5 for text, 3 for marks and control edges. Exit 1 when a pair is below its limit.
`--table` prints the role table for docs/design-system.md (in Indonesian, like that document).
"""

import re
import sys

PAIRS = [
    (4.5, "sheet", ["ink", "ink-2", "ink-3", "ink-faint", "link", "ok-ink", "warn-ink", "bad-ink", "info-ink"]),
    (4.5, "chrome", ["ink", "ink-3", "link"]),
    (4.5, "selected", ["link"]),
    (4.5, "accent", ["on-accent"]),
    (4.5, "chrome-selected", ["on-selected"]),
    (3, "sheet", ["ok-dot", "warn-dot", "bad-dot", "info-dot", "mute-dot", "edge", "focus"]),
    (3, "chrome", ["edge", "focus"]),
    (4.5, "chrome-hover", ["ink", "ink-3"]),
    (4.5, "tab", ["ink-3"]),
    (3, "sheet", ["edge-field"]),
    (3, "chrome", ["edge-field"]),
]

# Only the look whose rail and side menu have colours of their own (Graphite).
RAIL_PAIRS = [
    (4.5, "rail", ["rail-ink"]),
    (3, "rail", ["frame-tick", "rail-focus"]),
    (4.5, "side", ["side-ink", "side-ink-faint"]),
    (4.5, "side-selected", ["on-rail-tile"]),
    (3, "side-selected", ["frame-tick"]),
]

# The roles shown in docs/design-system.md, with their meaning.
MEANING = {
    "rail": "bilah menu paling pinggir",
    "side": "menu samping",
    "chrome": "latar di sekeliling lembar",
    "sheet": "lembar kerja",
    "sheet-hover": "baris di bawah kursor; sengaja netral",
    "selected": "baris terpilih",
    "accent": "tombol utama",
    "on-accent": "teks di atas tombol utama",
    "link": "tautan",
    "ink": "teks",
    "ink-3": "teks sekunder",
    "tab": "tab yang tidak terbuka",
    "line": "garis tipis",
    "edge": "tepi kontrol",
    "focus": "cincin fokus papan ketik",
}

DARK = ':root:root[data-theme="dark"], [data-theme="dark"], .dark'
# Rail and side menu: one recipe for both themes, then partly overridden in the dark theme.
BOTH = ':root:root, :root:root[data-theme="dark"], [data-theme="light"], [data-theme="dark"], .dark'


def tokens(css, head):
    """`--karat-*` declarations in the blocks whose selector is exactly `head`."""
    found = {}
    for selector, body in re.findall(r"([^{}]+)\{([^{}]*)\}", css):
        if re.sub(r"\s+", " ", selector).strip() == head:
            for name, value in re.findall(r"--karat-([\w-]+)\s*:\s*([^;]+);", body):
                found.setdefault(name, value.strip())
    return found


def colour(roles, name):
    value = roles[name]
    while value.startswith("var(--karat-"):
        value = roles[value[len("var(--karat-") : -1]]
    return value


def luminance(hexa):
    parts = [int(hexa[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    r, g, b = (p / 12.92 if p <= 0.04045 else ((p + 0.055) / 1.055) ** 2.4 for p in parts)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def top_level(css):
    """CSS without comments and `@media` blocks: overrides for high contrast or print are not the normal view."""
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    out, at = [], 0
    for found in re.finditer(r"@media[^{]*\{", css):
        if found.start() < at:
            continue
        out.append(css[at : found.start()])
        at, depth = found.end(), 1
        while depth:
            depth += {"{": 1, "}": -1}.get(css[at], 0)
            at += 1
    return "".join(out) + css[at:]


def themes(path):
    """Roles of one look in the light and the dark theme."""
    css = top_level(open(path, encoding="utf-8").read())
    light = tokens(css, ":root") | tokens(css, ':root:root, [data-theme="light"]') | tokens(css, BOTH)
    return light, light | tokens(css, DARK)


def table(paths):
    """Print a Markdown table: one line per role, with the light and dark colour of each look."""
    looks = [themes(path) for path in paths]
    print("| Peran | Grafit terang | Grafit gelap | Putih terang | Putih gelap | Arti |")
    print("| --- | --- | --- | --- | --- | --- |")
    for name, meaning in MEANING.items():
        # White Paper does not set the rail and side menu apart from its background.
        cells = [f"`{colour(t, name)}`" if name in t else "sama dengan latar" for look in looks for t in look]
        print(f"| `--karat-{name}` | {' | '.join(cells)} | {meaning} |")


def check(path):
    """Print every pair of one look; return how many are below their limit."""
    light, dark = themes(path)
    print(f"== {path}")
    short = 0
    for least, ground, names in PAIRS + (RAIL_PAIRS if "rail" in light else []):
        for name in names:
            row = [contrast(colour(roles, name), colour(roles, ground)) for roles in (light, dark)]
            short += sum(c < least for c in row)
            mark = "  TOO LOW" if min(row) < least else ""
            print(f"{name:12} on {ground:16} min {least:<4} light {row[0]:5.2f}  dark {row[1]:5.2f}{mark}")
    print(f"{short} below the limit")
    return short


def main():
    brand = "crates/karat-http/brand"
    paths = [f"{brand}/graphite.css", f"{brand}/paper.css"]
    if sys.argv[1:] == ["--table"]:
        table(paths)
        return 0
    paths = sys.argv[1:] or paths
    return 1 if sum([check(path) for path in paths]) else 0


if __name__ == "__main__":
    sys.exit(main())
