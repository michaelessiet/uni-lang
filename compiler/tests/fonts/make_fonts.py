#!/usr/bin/env python3
"""Makes the fonts that the tests of `std font` use, in this folder.

Each Noto font is cut down to the characters of the test samples (with every glyph its
OpenType features reach from them), so the shaping snapshots exercise real fonts while the
files stay a few kilobytes. `UniTestColor.ttf` is drawn here: a colour (COLR version 0) font
with one glyph, for the colour rasterization test. `TestCollection.ttc` holds the Latin and the
Hebrew subsets as one collection.

    python3 -m venv /tmp/fonts-venv && /tmp/fonts-venv/bin/pip install fonttools==4.69.1
    /tmp/fonts-venv/bin/python compiler/tests/fonts/make_fonts.py [FOLDER_OF_SOURCE_FONTS]

The source fonts are downloaded, at the commits named below, unless a folder that holds them
is given. The Noto fonts are under the SIL Open Font License 1.1 (OFL.txt); what this script
draws is under the repository's licence.
"""

import hashlib
import os
import sys
import urllib.request

from fontTools import subset
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTCollection, TTFont, newTable
from fontTools.ttLib.tables.C_O_L_R_ import LayerRecord

HERE = os.path.dirname(os.path.abspath(__file__))

NOTO = "https://raw.githubusercontent.com/notofonts/notofonts.github.io/2a83f656053d14731e6b5b1596639bffe67c5ef3/fonts"
CJK = "https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/SubsetOTF/SC"

# The samples of the shaping tests (compiler/tests/programs/std_font_shape.uni), and what
# else the tests set: digits, punctuation and the characters the fallback test mixes.
LATIN = "Hello, World! office AVATAR Tokyo 0123456789 ffi fl -.,;:?()[]'\"éü"
ARABIC = "مرحبا بالعالم لا ،"
HEBREW = "שָׁלוֹם עוֹלָם"
DEVANAGARI = "नमस्ते दुनिया क्षत्रिय"
CJK_TEXT = "你好，世界。汉字"

FONTS = [
    # (source file, where it comes from, output, characters)
    ("NotoSans-Regular.ttf", NOTO + "/NotoSans/hinted/ttf/NotoSans-Regular.ttf", "NotoSans-Subset.ttf", LATIN + " "),
    ("NotoSansArabic-Regular.ttf", NOTO + "/NotoSansArabic/hinted/ttf/NotoSansArabic-Regular.ttf", "NotoSansArabic-Subset.ttf", ARABIC + " "),
    ("NotoSansHebrew-Regular.ttf", NOTO + "/NotoSansHebrew/hinted/ttf/NotoSansHebrew-Regular.ttf", "NotoSansHebrew-Subset.ttf", HEBREW + " "),
    ("NotoSansDevanagari-Regular.ttf", NOTO + "/NotoSansDevanagari/hinted/ttf/NotoSansDevanagari-Regular.ttf", "NotoSansDevanagari-Subset.ttf", DEVANAGARI + " "),
    ("NotoSansSC-Regular.otf", CJK + "/NotoSansSC-Regular.otf", "NotoSansSC-Subset.otf", CJK_TEXT + " "),
]


def source(name, url, folder):
    if folder:
        return os.path.join(folder, name)
    path = os.path.join(HERE, ".download", name)
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        print("downloading", url)
        urllib.request.urlretrieve(url, path)
    return path


def cut(src, out, text):
    options = subset.Options()
    options.layout_features = ["*"]
    options.hinting = False
    options.notdef_outline = True
    options.desubroutinize = True
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6]
    font = TTFont(src)
    sub = subset.Subsetter(options)
    sub.populate(unicodes=sorted({ord(c) for c in text}))
    sub.subset(font)
    font.save(out)


def box(pen, x0, y0, x1, y1):
    pen.moveTo((x0, y0))
    pen.lineTo((x0, y1))
    pen.lineTo((x1, y1))
    pen.lineTo((x1, y0))
    pen.closePath()


def color_font(out):
    """A COLR v0 font: U+1F600 is a yellow square with two dark eyes, drawn as layers."""
    names = [".notdef", "space", "smile", "smile.face", "smile.eyes"]
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(names)
    fb.setupCharacterMap({0x20: "space", 0x1F600: "smile"})
    glyphs = {}
    for name in names:
        pen = TTGlyphPen(None)
        if name in (".notdef", "smile", "smile.face"):
            box(pen, 100, 0, 900, 800)
        elif name == "smile.eyes":
            box(pen, 250, 450, 400, 650)
            box(pen, 600, 450, 750, 650)
        glyphs[name] = pen.glyph()
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({n: (1000 if n != "space" else 500, 100 if n != "space" else 0) for n in names})
    fb.setupHorizontalHeader(ascent=900, descent=-200)
    fb.setupNameTable({"familyName": "Uni Test Color", "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200)
    fb.setupPost()
    fb.setupCOLR({"smile": [("smile.face", 0), ("smile.eyes", 1)]}, version=0)
    fb.setupCPAL([[(1.0, 0.8, 0.0, 1.0), (0.2, 0.1, 0.0, 1.0)]])
    fb.save(out)


def main():
    folder = sys.argv[1] if len(sys.argv) > 1 else None
    made = []
    for name, url, out, text in FONTS:
        path = os.path.join(HERE, out)
        cut(source(name, url, folder), path, text)
        made.append(path)
    color = os.path.join(HERE, "UniTestColor.ttf")
    color_font(color)
    made.append(color)
    ttc = TTCollection()
    ttc.fonts = [TTFont(os.path.join(HERE, "NotoSans-Subset.ttf")), TTFont(os.path.join(HERE, "NotoSansHebrew-Subset.ttf"))]
    ttc_path = os.path.join(HERE, "TestCollection.ttc")
    ttc.save(ttc_path)
    made.append(ttc_path)
    for path in made:
        with open(path, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()[:16]
        print("{:32} {:7} bytes  sha256 {}".format(os.path.basename(path), os.path.getsize(path), digest))


if __name__ == "__main__":
    main()
