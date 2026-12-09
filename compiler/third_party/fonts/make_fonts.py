#!/usr/bin/env python3
"""Makes the default fonts of the `ui` module, in this folder: Noto Sans Regular and Bold, cut
down to the Latin alphabets and common punctuation, with the keys of keyboard shortcuts
(`⌘ ⇧ ⌥ ⌃`, the arrows and the rest of those macOS menus show) taken from Noto Sans Symbols,
Symbols 2 and Math; Noto Sans Mono Regular and Bold, for
terminals, cut down to those and the arrows, box drawing, block elements and geometric shapes
that programs in terminals draw with; and `ui_font.c`, which holds them as C arrays for
`compiler/std/native/ui.toml` to compile into programs that import `ui`.

    python3 -m venv /tmp/fonts-venv && /tmp/fonts-venv/bin/pip install fonttools==4.69.1
    /tmp/fonts-venv/bin/python compiler/third_party/fonts/make_fonts.py [FOLDER_OF_SOURCE_FONTS]

The source fonts are downloaded from the commit named below, unless a folder that holds them
is given, and checked against their SHA-256. The Noto fonts are under the SIL Open Font License
1.1
(OFL.txt); the subsets are Modified Versions under the same licence, and keep its name, as the
licence allows for a font without a Reserved Font Name.
"""

import hashlib
import os
import sys
import urllib.request

from fontTools import subset
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))

NOTO = "https://raw.githubusercontent.com/notofonts/notofonts.github.io/2a83f656053d14731e6b5b1596639bffe67c5ef3/fonts"

# Basic Latin, Latin-1, Latin Extended-A, the general punctuation that interfaces use (dashes,
# quotes, the bullet a password field shows, the ellipsis of truncated text), the euro, the
# trade mark, the minus sign and the replacement character.
RANGES = [(0x20, 0x7E), (0xA0, 0xFF), (0x100, 0x17F), (0x2010, 0x2027), (0x2030, 0x203A), (0x20AC, 0x20AC), (0x2122, 0x2122), (0x2212, 0x2212), (0xFFFD, 0xFFFD)]

# The keys of keyboard shortcuts, as macOS menus show them, added to the two faces of Noto Sans from
# the Noto fonts that have them (Noto Sans has none): command, shift, option, control, the arrows,
# escape, delete back and forward, return, tab, page up and down, home and end. Each is taken from
# the face of the same weight where there is one; Symbols 2 and Math have only a regular face.
SHORTCUT_KEYS = [
    # (family folder, regular file, its SHA-256, bold file or None, its SHA-256, code points)
    ("NotoSansSymbols", "NotoSansSymbols-Regular.ttf", "d0e98e9a2c046594c5021437273943be7e79e0fd980fde125279e22302212595",
     "NotoSansSymbols-Bold.ttf", "af83250e7c5bdd37d542187a724ac6b33453a6550e741cebcacf7a771891f75e",
     [0x2303, 0x2190, 0x2191, 0x2192, 0x2193, 0x238B, 0x2196, 0x2198]),
    ("NotoSansSymbols2", "NotoSansSymbols2-Regular.ttf", "c4a0a80f0041ce4be81e2478faad22776d23edb98ae3f0d19bd37044820ecf9d",
     None, None, [0x2318, 0x21E7, 0x2325, 0x232B, 0x2326, 0x23CE]),
    ("NotoSansMath", "NotoSansMath-Regular.ttf", "d51afd5739c7ba6c44fcab35a88160e25dfb69a2d4ad0bd99533f8d894af1f96",
     None, None, [0x21A9, 0x21E5, 0x21DE, 0x21DF]),
]

# And for terminals: arrows, box drawing, block elements and geometric shapes.
MONO_RANGES = RANGES + [(0x2190, 0x21FF), (0x2500, 0x25FF)]

SOURCES = [
    # (family folder, file, SHA-256, output, C name, ranges, shortcut keys: None, "regular" or "bold")
    ("NotoSans", "NotoSans-Regular.ttf", "478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823", "NotoSansUI-Regular.ttf", "stdui_font_regular", RANGES, "regular"),
    ("NotoSans", "NotoSans-Bold.ttf", "1df075a380fc7cb898acf64c1f7b3b4dd780de3caa860178bf929de35817a913", "NotoSansUI-Bold.ttf", "stdui_font_bold", RANGES, "bold"),
    ("NotoSansMono", "NotoSansMono-Regular.ttf", "65b5e2b2c4a1fba9ae8be1f026cb35b03dcb8886d9b2a4147054fde12f7e767d", "NotoSansMonoUI-Regular.ttf", "stdui_font_mono_regular", MONO_RANGES, None),
    ("NotoSansMono", "NotoSansMono-Bold.ttf", "a21ea0ba6ea49fda7b34ca39a504b487f1130885d36e1a4f9f4255b3ba6994bc", "NotoSansMonoUI-Bold.ttf", "stdui_font_mono_bold", MONO_RANGES, None),
]


def source(family, name, digest, folder):
    if folder:
        path = os.path.join(folder, name)
    else:
        path = os.path.join(HERE, ".download", name)
        if not os.path.exists(path):
            os.makedirs(os.path.dirname(path), exist_ok=True)
            url = NOTO + "/" + family + "/hinted/ttf/" + name
            print("downloading", url)
            urllib.request.urlretrieve(url, path)
    with open(path, "rb") as f:
        got = hashlib.sha256(f.read()).hexdigest()
    if got != digest:
        sys.exit("{} has SHA-256 {}, not {}".format(path, got, digest))
    return path


def cut(src, ranges):
    options = subset.Options()
    # The features a text layout of these alphabets uses: kerning, ligatures, marks.
    options.layout_features = ["kern", "liga", "clig", "calt", "ccmp", "locl", "mark", "mkmk", "rlig"]
    options.hinting = False
    # Keep the source's dates, so the same sources give the same bytes.
    options.recalc_timestamp = False
    options.notdef_outline = True
    options.desubroutinize = True
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    font = TTFont(src, recalcTimestamp=False)
    sub = subset.Subsetter(options)
    codepoints = [c for lo, hi in ranges for c in range(lo, hi + 1)]
    sub.populate(unicodes=codepoints)
    sub.subset(font)
    return font


def add_glyphs(font, src, codepoints):
    """Copies the outlines of `codepoints` from the font at `src` into `font`, with their
    advances, under names of their own, and maps the code points to them. The fonts share 1,000
    units to the em and the Noto design's heights, so the outlines are copied as they are."""
    other = TTFont(src, recalcTimestamp=False)
    if other["head"].unitsPerEm != font["head"].unitsPerEm:
        sys.exit("{} has {} units to the em".format(src, other["head"].unitsPerEm))
    other_cmap = other.getBestCmap()
    glyphs = other.getGlyphSet()
    order = list(font.getGlyphOrder())
    for cp in codepoints:
        name = other_cmap.get(cp)
        if name is None:
            sys.exit("{} has no U+{:04X}".format(src, cp))
        new = "uni{:04X}".format(cp)
        pen = TTGlyphPen(glyphs)
        glyphs[name].draw(pen)
        glyph = pen.glyph()
        glyph.recalcBounds(font["glyf"])
        font["glyf"].glyphs[new] = glyph
        font["hmtx"][new] = (other["hmtx"][name][0], getattr(glyph, "xMin", 0))
        order.append(new)
        for table in font["cmap"].tables:
            if table.isUnicode():
                table.cmap[cp] = new
    font.setGlyphOrder(order)
    font["glyf"].setGlyphOrder(order)


def c_array(name, data):
    lines = ["static const unsigned char {}[{}] = {{".format(name, len(data))]
    for i in range(0, len(data), 16):
        lines.append("    " + ",".join("0x{:02x}".format(b) for b in data[i:i + 16]) + ",")
    lines.append("};")
    return "\n".join(lines)


# How `ui` reaches the fonts (compiler/std/ui.uni declares it with `extern fn`): face 0 is the
# regular one and face 1 the bold, faces 2 and 3 the monospace regular and bold, each with its
# length in bytes; NULL past the last.
ACCESSOR = """const unsigned char *stdui_default_font(long long face, long long *len) {
    switch (face) {
    case 0:
        *len = (long long)sizeof stdui_font_regular;
        return stdui_font_regular;
    case 1:
        *len = (long long)sizeof stdui_font_bold;
        return stdui_font_bold;
    case 2:
        *len = (long long)sizeof stdui_font_mono_regular;
        return stdui_font_mono_regular;
    case 3:
        *len = (long long)sizeof stdui_font_mono_bold;
        return stdui_font_mono_bold;
    default:
        *len = 0;
        return 0;
    }
}
"""


def main():
    folder = sys.argv[1] if len(sys.argv) > 1 else None
    parts = [
        "/* The default fonts of the `ui` module: Noto Sans and Noto Sans Mono, Regular and Bold,",
        "   cut down by make_fonts.py, which writes this file. SIL Open Font License 1.1 (OFL.txt). */",
        "",
    ]
    for family, name, digest, out, cname, ranges, keys in SOURCES:
        font = cut(source(family, name, digest, folder), ranges)
        if keys:
            for kfamily, regular, regular_digest, bold, bold_digest, codepoints in SHORTCUT_KEYS:
                if keys == "bold" and bold:
                    add_glyphs(font, source(kfamily, bold, bold_digest, folder), codepoints)
                else:
                    add_glyphs(font, source(kfamily, regular, regular_digest, folder), codepoints)
        path = os.path.join(HERE, out)
        font.save(path)
        with open(path, "rb") as f:
            data = f.read()
        parts.append(c_array(cname, data))
        parts.append("")
        print("{:28} {:7} bytes  sha256 {}".format(out, len(data), hashlib.sha256(data).hexdigest()[:16]))
    parts.append(ACCESSOR)
    with open(os.path.join(HERE, "ui_font.c"), "w") as f:
        f.write("\n".join(parts))


if __name__ == "__main__":
    main()
