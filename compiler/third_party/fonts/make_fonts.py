#!/usr/bin/env python3
"""Makes the default fonts of the `ui` module, in this folder: Noto Sans Regular and Bold, cut
down to the Latin alphabets and common punctuation; Noto Sans Mono Regular and Bold, for
terminals, cut down to those and the arrows, box drawing, block elements and geometric shapes
that programs in terminals draw with; and `ui_font.c`, which holds them as C arrays for
`compiler/std/native/ui.toml` to compile into programs that import `ui`.

    python3 -m venv /tmp/fonts-venv && /tmp/fonts-venv/bin/pip install fonttools==4.69.1
    /tmp/fonts-venv/bin/python compiler/third_party/fonts/make_fonts.py [FOLDER_OF_SOURCE_FONTS]

The source fonts are downloaded from the commit named below, unless a folder that holds them
is given, and checked against their SHA-256. Noto Sans and Noto Sans Mono are under the SIL Open
Font License 1.1
(OFL.txt); the subsets are Modified Versions under the same licence, and keep its name, as the
licence allows for a font without a Reserved Font Name.
"""

import hashlib
import os
import sys
import urllib.request

from fontTools import subset
from fontTools.ttLib import TTFont

HERE = os.path.dirname(os.path.abspath(__file__))

NOTO = "https://raw.githubusercontent.com/notofonts/notofonts.github.io/2a83f656053d14731e6b5b1596639bffe67c5ef3/fonts"

# Basic Latin, Latin-1, Latin Extended-A, the general punctuation that interfaces use (dashes,
# quotes, the bullet a password field shows, the ellipsis of truncated text), the euro, the
# trade mark, the minus sign and the replacement character.
RANGES = [(0x20, 0x7E), (0xA0, 0xFF), (0x100, 0x17F), (0x2010, 0x2027), (0x2030, 0x203A), (0x20AC, 0x20AC), (0x2122, 0x2122), (0x2212, 0x2212), (0xFFFD, 0xFFFD)]

# And for terminals: arrows, box drawing, block elements and geometric shapes.
MONO_RANGES = RANGES + [(0x2190, 0x21FF), (0x2500, 0x25FF)]

SOURCES = [
    # (family folder, file, SHA-256, output, C name, ranges)
    ("NotoSans", "NotoSans-Regular.ttf", "478c558ea716033cd60c03438f628dfa75694dcf6b5f6d505a2f05fd2b4f3823", "NotoSansUI-Regular.ttf", "stdui_font_regular", RANGES),
    ("NotoSans", "NotoSans-Bold.ttf", "1df075a380fc7cb898acf64c1f7b3b4dd780de3caa860178bf929de35817a913", "NotoSansUI-Bold.ttf", "stdui_font_bold", RANGES),
    ("NotoSansMono", "NotoSansMono-Regular.ttf", "65b5e2b2c4a1fba9ae8be1f026cb35b03dcb8886d9b2a4147054fde12f7e767d", "NotoSansMonoUI-Regular.ttf", "stdui_font_mono_regular", MONO_RANGES),
    ("NotoSansMono", "NotoSansMono-Bold.ttf", "a21ea0ba6ea49fda7b34ca39a504b487f1130885d36e1a4f9f4255b3ba6994bc", "NotoSansMonoUI-Bold.ttf", "stdui_font_mono_bold", MONO_RANGES),
]


def source(family, name, folder):
    if folder:
        return os.path.join(folder, name)
    path = os.path.join(HERE, ".download", name)
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        url = NOTO + "/" + family + "/hinted/ttf/" + name
        print("downloading", url)
        urllib.request.urlretrieve(url, path)
    return path


def cut(src, out, ranges):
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
    font.save(out)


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
    for family, name, digest, out, cname, ranges in SOURCES:
        src = source(family, name, folder)
        with open(src, "rb") as f:
            got = hashlib.sha256(f.read()).hexdigest()
        if got != digest:
            sys.exit("{} has SHA-256 {}, not {}".format(src, got, digest))
        path = os.path.join(HERE, out)
        cut(src, path, ranges)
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
