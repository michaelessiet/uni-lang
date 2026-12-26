#!/usr/bin/env python3
"""Makes the icons of the `ui` module: compiler/std/ui/icons.uni, which holds `ui.Symbol` and the
SVG path data of each symbol, taken from Lucide (https://lucide.dev, ISC licence, LICENSE in this
folder) at the commit named below.

    python3 compiler/third_party/lucide/make_icons.py [FOLDER_OF_LUCIDE_SVGS]

To add an icon, add a line to ICONS (the name `ui.Symbol` gives it, and Lucide's name for it)
and run the script. The SVG files are downloaded from the pinned commit unless a folder that
holds them (Lucide's `icons/`) is given. Every Lucide icon is a 24 by 24 drawing of strokes 2
wide with round caps and joins; each shape of an icon (path, circle, ellipse, rect, line,
polyline, polygon) is turned into path data, and the icon's are joined into one string. An
icon with anything else (a fill, another stroke, a transform) stops the script, as `ui` would
not draw it as Lucide does.
"""

import os
import re
import sys
import urllib.request
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "..", "std", "ui", "icons.uni")

VERSION = "1.87.0"
COMMIT = "63ca41480af7e4a76d8d3484b9f61fcf96d90f9a"
URL = "https://raw.githubusercontent.com/lucide-icons/lucide/" + COMMIT + "/icons/{}.svg"

# (the variant of `ui.Symbol`, Lucide's name), in the order the enum lists them.
ICONS = [
    # Actions
    ("Plus", "plus"),
    ("Minus", "minus"),
    ("Close", "x"),
    ("Check", "check"),
    ("Search", "search"),
    ("Trash", "trash"),
    ("Pencil", "pencil"),
    ("SquarePen", "square-pen"),
    ("Copy", "copy"),
    ("Undo", "undo-2"),
    ("Redo", "redo-2"),
    ("RefreshCw", "refresh-cw"),
    ("Play", "play"),
    ("ExternalLink", "external-link"),
    ("Link", "link"),
    ("Eye", "eye"),
    ("Star", "star"),
    ("Pin", "pin"),
    ("Archive", "archive"),
    ("Settings", "settings"),
    ("Menu", "menu"),
    ("Ellipsis", "ellipsis"),
    # Directions
    ("ChevronDown", "chevron-down"),
    ("ChevronUp", "chevron-up"),
    ("ChevronLeft", "chevron-left"),
    ("ChevronRight", "chevron-right"),
    ("ChevronsUpDown", "chevrons-up-down"),
    ("ArrowUp", "arrow-up"),
    ("ArrowDown", "arrow-down"),
    ("ArrowLeft", "arrow-left"),
    ("ArrowRight", "arrow-right"),
    # Files and places
    ("Folder", "folder"),
    ("FolderOpen", "folder-open"),
    ("FolderPlus", "folder-plus"),
    ("File", "file"),
    ("FilePlus", "file-plus"),
    ("Terminal", "terminal"),
    ("SquareTerminal", "square-terminal"),
    ("Globe", "globe"),
    ("GitBranch", "git-branch"),
    ("Network", "network"),
    ("PanelLeft", "panel-left"),
    ("PanelRight", "panel-right"),
    ("MessageSquare", "message-square"),
    ("Bot", "bot"),
    # Status
    ("Info", "info"),
    ("CircleCheck", "circle-check"),
    ("CircleX", "circle-x"),
    ("CircleAlert", "circle-exclamation-point"),
    ("TriangleAlert", "triangle-exclamation-point"),
    ("LoaderCircle", "loader-circle"),
]

ROOT_ATTRS = {
    "xmlns": None,
    "width": "24",
    "height": "24",
    "viewBox": "0 0 24 24",
    "fill": "none",
    "stroke": "currentColor",
    "stroke-width": "2",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "class": None,
}

SHAPES = {
    "path": {"d"},
    "circle": {"cx", "cy", "r"},
    "ellipse": {"cx", "cy", "rx", "ry"},
    "rect": {"x", "y", "width", "height", "rx", "ry"},
    "line": {"x1", "y1", "x2", "y2"},
    "polyline": {"points"},
    "polygon": {"points"},
}


def num(v):
    v = float(v)
    if v == int(v):
        return str(int(v))
    return ("%.4f" % v).rstrip("0").rstrip(".")


def points(text):
    vals = text.replace(",", " ").split()
    return [(vals[i], vals[i + 1]) for i in range(0, len(vals), 2)]


NUMBER = re.compile(r"[\s,]*([+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?)")


def absolute_start(d):
    """Path data that starts with `m` starts at an absolute point, and the pairs after it are
    relative lines; once joined after another shape's data it would be relative to that one's
    end, so it is written `M x y l ...`."""
    if not d.startswith("m"):
        return d
    x = NUMBER.match(d, 1)
    y = NUMBER.match(d, x.end())
    rest = d[y.end():]
    lead = "M{} {}".format(x.group(1), y.group(1))
    if NUMBER.match(rest):
        return lead + "l" + rest.lstrip(" ,")
    return lead + rest


def shape_data(name, tag, a):
    f = lambda k, d="0": float(a.get(k, d))
    if tag == "path":
        return absolute_start(" ".join(a["d"].split()))
    if tag in ("circle", "ellipse"):
        cx, cy = f("cx"), f("cy")
        rx = f("r") if tag == "circle" else f("rx")
        ry = f("r") if tag == "circle" else f("ry")
        return "M{} {}a{} {} 0 1 0 {} 0a{} {} 0 1 0 {} 0z".format(num(cx - rx), num(cy), num(rx), num(ry), num(2 * rx), num(rx), num(ry), num(-2 * rx))
    if tag == "rect":
        x, y, w, h = f("x"), f("y"), f("width"), f("height")
        rx = a.get("rx", a.get("ry"))
        ry = a.get("ry", a.get("rx"))
        if rx is None:
            return "M{} {}h{}v{}h{}z".format(num(x), num(y), num(w), num(h), num(-w))
        rx, ry = min(float(rx), w / 2), min(float(ry), h / 2)
        return "M{} {}h{}a{} {} 0 0 1 {} {}v{}a{} {} 0 0 1 {} {}h{}a{} {} 0 0 1 {} {}v{}a{} {} 0 0 1 {} {}z".format(
            num(x + rx), num(y), num(w - 2 * rx),
            num(rx), num(ry), num(rx), num(ry), num(h - 2 * ry),
            num(rx), num(ry), num(-rx), num(ry), num(-(w - 2 * rx)),
            num(rx), num(ry), num(-rx), num(-ry), num(-(h - 2 * ry)),
            num(rx), num(ry), num(rx), num(-ry))
    if tag == "line":
        return "M{} {}L{} {}".format(num(f("x1")), num(f("y1")), num(f("x2")), num(f("y2")))
    pts = points(a["points"])
    data = "M{} {}".format(num(pts[0][0]), num(pts[0][1])) + "".join("L{} {}".format(num(x), num(y)) for x, y in pts[1:])
    return data + ("z" if tag == "polygon" else "")


def icon_data(name, svg):
    root = ET.fromstring(svg)
    for k, v in root.attrib.items():
        if k not in ROOT_ATTRS or (ROOT_ATTRS[k] is not None and ROOT_ATTRS[k] != v):
            sys.exit("{}: the svg element has {}=\"{}\", which ui does not draw".format(name, k, v))
    parts = []
    for el in root:
        tag = el.tag.split("}")[-1]
        if tag not in SHAPES:
            sys.exit("{}: a <{}> element, which ui does not draw".format(name, tag))
        extra = set(el.attrib) - SHAPES[tag] - {"key"}
        if extra:
            sys.exit("{}: <{}> has {}, which ui does not draw".format(name, tag, ", ".join(sorted(extra))))
        parts.append(shape_data(name, tag, el.attrib))
    return " ".join(parts)


def source(name, folder):
    if folder:
        with open(os.path.join(folder, name + ".svg"), "rb") as f:
            return f.read()
    with urllib.request.urlopen(URL.format(name)) as r:
        return r.read()


def main():
    folder = sys.argv[1] if len(sys.argv) > 1 else None
    out = [
        "// The icons of `ui`: Lucide {} (https://lucide.dev), ISC licence, in".format(VERSION),
        "// compiler/third_party/lucide/LICENSE. Made by compiler/third_party/lucide/make_icons.py,",
        "// which adds more; do not edit.",
        "",
        "/// An icon, drawn from Lucide's outline icons: strokes in a 24 by 24 grid, scaled to the",
        "/// icon's size, 2 units wide with round caps and joins. Each is named after the Lucide icon",
        "/// it is.",
        "pub enum Symbol {",
    ]
    data = []
    for variant, name in ICONS:
        d = icon_data(name, source(name, folder))
        data.append((variant, name, d))
        out.append("    /// `{}`".format(name))
        out.append("    {}".format(variant))
    out.append("}")
    out.append("")
    out.append("/// Every symbol, in the order `Symbol` lists them.")
    out.append("pub fn symbols(): List<Symbol> {")
    out.append("    return [{}]".format(", ".join(v for v, _, _ in data)))
    out.append("}")
    out.append("")
    out.append("/// The Lucide name of a symbol.")
    out.append("pub fn symbol_name(s: Symbol): str {")
    out.append("    return match s {")
    for variant, name, _ in data:
        out.append("        {} => \"{}\"".format(variant, name))
    out.append("    }")
    out.append("}")
    out.append("")
    out.append("/// The SVG path data of a symbol, in its 24 by 24 grid.")
    out.append("pub fn symbol_path(s: Symbol): str {")
    out.append("    return match s {")
    for variant, _, d in data:
        out.append("        {} => \"{}\"".format(variant, d))
    out.append("    }")
    out.append("}")
    with open(OUT, "w") as f:
        f.write("\n".join(out) + "\n")
    print("wrote {} icons to {}".format(len(data), os.path.normpath(OUT)))


main()
