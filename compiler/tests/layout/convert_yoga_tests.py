#!/usr/bin/env python3
"""Turns Yoga's generated conformance tests into cases for the layout tests.

    python3 compiler/tests/layout/convert_yoga_tests.py YOGA_DIR > compiler/tests/layout/yoga_fixtures.txt

Yoga's `tests/generated/*.cpp` are made from its HTML fixtures, each building a tree, laying it out
left to right and then right to left, and asserting every node's frame. This keeps the left-to-right
half of each test, with its expected frames, in the format `layout_driver.uni` reads (see
compiler/tests/layout.rs). Tests that use what `layout` leaves out (right-to-left only edges,
`position: static`, `box-sizing: content-box`, `display: contents`) or that Yoga skips are left out,
and the count of each is written at the top.
"""

import collections
import pathlib
import re
import sys

VERSION_NOTE = "yoga v3.2.1"

EDGE_PRIORITY = {
    # Which of Yoga's edges wins for each side, left to right: the first one set.
    "left": ["Start", "Left", "Horizontal", "All"],
    "right": ["End", "Right", "Horizontal", "All"],
    "top": ["Top", "Vertical", "All"],
    "bottom": ["Bottom", "Vertical", "All"],
}

ENUMS = {
    "YGFlexDirectionRow": "row",
    "YGFlexDirectionColumn": "column",
    "YGFlexDirectionRowReverse": "row-reverse",
    "YGFlexDirectionColumnReverse": "column-reverse",
    "YGJustifyFlexStart": "start",
    "YGJustifyCenter": "center",
    "YGJustifyFlexEnd": "end",
    "YGJustifySpaceBetween": "space-between",
    "YGJustifySpaceAround": "space-around",
    "YGJustifySpaceEvenly": "space-evenly",
    "YGAlignAuto": "auto",
    "YGAlignFlexStart": "start",
    "YGAlignCenter": "center",
    "YGAlignFlexEnd": "end",
    "YGAlignStretch": "stretch",
    "YGAlignBaseline": "baseline",
    "YGAlignSpaceBetween": "space-between",
    "YGAlignSpaceAround": "space-around",
    "YGAlignSpaceEvenly": "space-evenly",
    "YGWrapNoWrap": "nowrap",
    "YGWrapWrap": "wrap",
    "YGWrapWrapReverse": "wrap-reverse",
    "YGPositionTypeRelative": "relative",
    "YGPositionTypeAbsolute": "absolute",
    "YGDisplayFlex": "flex",
    "YGDisplayNone": "none",
    "YGOverflowVisible": "visible",
    "YGOverflowHidden": "hidden",
    "YGOverflowScroll": "scroll",
}

SIMPLE = {
    "FlexDirection": "dir",
    "JustifyContent": "justify",
    "AlignItems": "ai",
    "AlignSelf": "as",
    "AlignContent": "ac",
    "FlexWrap": "wrap",
    "PositionType": "pos",
    "Display": "display",
    "Overflow": "overflow",
}

LENGTHS = {
    "Width": "w",
    "Height": "h",
    "MinWidth": "minw",
    "MinHeight": "minh",
    "MaxWidth": "maxw",
    "MaxHeight": "maxh",
    "FlexBasis": "basis",
}

EDGED = {"Margin": "m", "Padding": "p", "Border": "b", "Position": ""}
SIDES = {"left": "l", "top": "t", "right": "r", "bottom": "b"}
POSITION_KEYS = {"left": "left", "top": "top", "right": "right", "bottom": "bottom"}


class Unsupported(Exception):
    pass


def number(text):
    text = text.strip()
    if text == "YGUndefined":
        return "u"
    if not re.fullmatch(r"[-0-9.e/ f]+", text):
        raise ValueError(text)
    value = eval(text.replace("f", ""), {"__builtins__": {}})
    return fmt(float(value))


def fmt(v):
    if v == int(v):
        return str(int(v))
    return repr(v)


class Node:
    def __init__(self, ident):
        self.ident = ident
        self.parent = -1
        self.props = {}
        self.edges = collections.defaultdict(dict)  # kind -> {yoga edge -> value}
        self.gaps = {}
        self.text = None


def convert_test(name, body):
    nodes = {}
    order = []
    avail = None
    expects = []
    calculated = False
    contexts = {}
    for raw in body.splitlines():
        line = raw.strip()
        if not line or line.startswith("//"):
            continue
        if "GTEST_SKIP" in line:
            raise Unsupported("skipped by Yoga")
        m = re.match(r"YGNodeRef (\w+) = YGNodeNewWithConfig\(config\);", line)
        if m:
            node = Node(len(order))
            nodes[m.group(1)] = node
            order.append(node)
            continue
        if line.startswith("YGConfigRef") or line.startswith("YGConfigFree") or line.startswith("YGNodeFreeRecursive"):
            continue
        if line.startswith("YGConfig"):
            raise Unsupported("config: " + line)
        m = re.match(r"YGNodeInsertChild\((\w+), (\w+), (\d+)\);", line)
        if m:
            nodes[m.group(2)].parent = nodes[m.group(1)].ident
            continue
        m = re.match(r"YGNodeCalculateLayout\(root, ([^,]+), ([^,]+), (YGDirection\w+)\);", line)
        if m:
            if calculated:
                break
            if m.group(3) != "YGDirectionLTR":
                raise Unsupported("right to left first")
            avail = (number(m.group(1)), number(m.group(2)))
            calculated = True
            continue
        m = re.match(r"ASSERT_FLOAT_EQ\(([^,]+), YGNodeLayoutGet(Left|Top|Width|Height)\((\w+)\)\);", line)
        if m:
            expects.append((nodes[m.group(3)].ident, m.group(2), number(m.group(1))))
            continue
        m = re.match(r'YGNodeSetContext\((\w+), \(void\*\)"(.*)"\);', line)
        if m:
            contexts[m.group(1)] = m.group(2)
            continue
        m = re.match(r"YGNodeSetMeasureFunc\((\w+), &facebook::yoga::test::IntrinsicSizeMeasure\);", line)
        if m:
            text = contexts.get(m.group(1), "")
            nodes[m.group(1)].text = ",".join(str(len(w)) for w in text.split(" "))
            continue
        m = re.match(r"YGNodeStyleSet(\w+?)(Percent|Auto)?\((\w+)(?:, (YGEdge\w+|YGGutter\w+))?(?:, (.+))?\);", line)
        if not m:
            raise Unsupported("call: " + line)
        prop, unit, target, where, value = m.groups()
        node = nodes[target]
        if prop in SIMPLE:
            if value in ("YGPositionTypeStatic", "YGDisplayContents", "YGBoxSizingContentBox"):
                raise Unsupported(value)
            node.props[SIMPLE[prop]] = ENUMS[value]
        elif prop == "BoxSizing":
            if value != "YGBoxSizingBorderBox":
                raise Unsupported(value)
        elif prop in LENGTHS:
            node.props[LENGTHS[prop]] = length(unit, value)
        elif prop in ("FlexGrow", "FlexShrink", "AspectRatio"):
            key = {"FlexGrow": "grow", "FlexShrink": "shrink", "AspectRatio": "ar"}[prop]
            v = number(value)
            if key == "ar" and float(v) == 0:
                continue
            node.props[key] = v
        elif prop in EDGED:
            edge = where[len("YGEdge"):]
            node.edges[prop][edge] = length(unit, value)
        elif prop == "Gap":
            node.gaps[where[len("YGGutter"):]] = length(unit, value)
        else:
            raise Unsupported("style: " + prop)
    lines = ["case " + name, "avail {} {}".format(*avail)]
    for node in order:
        props = dict(node.props)
        for kind, edges in node.edges.items():
            for side, priority in EDGE_PRIORITY.items():
                for edge in priority:
                    if edge in edges:
                        key = POSITION_KEYS[side] if kind == "Position" else EDGED[kind] + SIDES[side]
                        props[key] = edges[edge]
                        break
        for gutter, key in (("Column", "gapc"), ("Row", "gapr")):
            v = node.gaps.get(gutter, node.gaps.get("All"))
            if v is not None:
                props[key] = v
        if node.text is not None:
            props["text"] = node.text
        words = " ".join("{}={}".format(k, v) for k, v in props.items())
        lines.append("node {} {} {}".format(node.ident, node.parent, words).rstrip())
    frames = collections.defaultdict(dict)
    for ident, what, v in expects:
        frames[ident][what] = v
    for ident in sorted(frames):
        f = frames[ident]
        lines.append("expect {} {} {} {} {}".format(ident, f["Left"], f["Top"], f["Width"], f["Height"]))
    lines.append("end")
    return "\n".join(lines)


def length(unit, value):
    if unit == "Auto":
        return "auto"
    v = number(value)
    return v + "%" if unit == "Percent" else v


def main():
    root = pathlib.Path(sys.argv[1])
    out = []
    skipped = collections.Counter()
    kept = 0
    for path in sorted((root / "tests" / "generated").glob("*.cpp")):
        text = path.read_text()
        for m in re.finditer(r"TEST\(YogaTest, (\w+)\) \{\n(.*?)\n\}\n", text, re.S):
            name = m.group(1)
            try:
                out.append(convert_test(name, m.group(2)))
                kept += 1
            except Unsupported as e:
                reason = str(e).split(":")[0]
                skipped[reason] += 1
    print("# Yoga's generated conformance tests ({}), left to right, converted by".format(VERSION_NOTE))
    print("# convert_yoga_tests.py. Copyright (c) Meta Platforms, Inc. and affiliates; MIT licence.")
    print("# {} cases; left out: {}.".format(kept, ", ".join("{} ({})".format(k, v) for k, v in sorted(skipped.items()))))
    print()
    print("\n\n".join(out))


if __name__ == "__main__":
    main()
