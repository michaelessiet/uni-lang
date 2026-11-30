#!/usr/bin/env python3
"""Writes a large Uni project for measuring the language server: FILES modules of about
LINES lines each, which import one another, and a main.uni that uses them all.

    python3 bench/lsp/gen_project.py OUT_DIR [--files 50] [--lines 1000]

The program checks and builds; `uni check OUT_DIR/main.uni` must report nothing.
"""
import argparse
import os


def module(i, files, lines):
    out = []
    name = "m%02d" % i
    deps = sorted({(i + 1) % files, (i + 7) % files} - {i})
    for d in deps:
        out.append("import mods.m%02d" % d)
    out.append("")
    out.append("// Shapes of module %d." % i)
    out.append("pub enum Shape%d {" % i)
    out.append("    Circle(radius: f64)")
    out.append("    Rect(width: f64, height: f64)")
    out.append("    Point")
    out.append("}")
    out.append("")
    out.append("pub interface Named%d {" % i)
    out.append("    fn name(self): String")
    out.append("}")
    out.append("")
    out.append("pub struct Item%d implements Named%d {" % (i, i))
    out.append("    pub id: i64")
    out.append("    pub label: String")
    out.append("    pub tags: List<String>")
    out.append("    pub score: f64?")
    out.append("")
    out.append("    pub fn name(self): String {")
    out.append('        return "{self.label}#{self.id}"')
    out.append("    }")
    out.append("")
    out.append("    pub fn weight(self): f64 {")
    out.append("        return (self.score ?? 1.0) * self.tags.len as f64")
    out.append("    }")
    out.append("}")
    out.append("")
    out.append("pub fn area%d(s: Shape%d): f64 {" % (i, i))
    out.append("    return match s {")
    out.append("        Circle(r) => 3.14 * r * r")
    out.append("        Rect(w, h) => w * h")
    out.append("        Point => 0.0")
    out.append("    }")
    out.append("}")
    out.append("")
    # Plain functions until the module is long enough, each calling the one before it and a
    # function of a module it imports.
    k = 0
    while len(out) < lines - 12:
        out.append("// Function %d of module %d." % (k, i))
        out.append("pub fn fn%d(n: i64, items: List<Item%d>): i64 {" % (k, i))
        out.append("    var total = n")
        out.append("    for it in items {")
        out.append("        total += it.id * %d" % (k + 1))
        out.append("        if it.label.starts_with(\"x\") {")
        out.append("            total -= it.tags.len")
        out.append("        }")
        out.append("    }")
        if k > 0:
            out.append("    total += fn%d(n - 1, items)" % (k - 1))
        else:
            out.append("    const shape = Shape%d.Rect(2.0, n as f64)" % i)
            out.append("    total += area%d(shape) as i64" % i)
        out.append("    const text = \"total {total} of {items.len}\"")
        out.append("    if text.len > 1000 {")
        out.append("        return %s.depth(total)" % ("m%02d" % deps[0]))
        out.append("    }")
        out.append("    return total")
        out.append("}")
        out.append("")
        k += 1
    out.append("// How deep the calls go.")
    out.append("pub fn depth(n: i64): i64 {")
    out.append("    return n / 2")
    out.append("}")
    out.append("")
    out.append("pub fn run(n: i64): i64 {")
    out.append('    const items: List<Item%d> = [Item%d { id: n, label: "x{n}".copy(), tags: ["a".copy()], score: None }]' % (i, i))
    out.append("    return fn%d(n, items)" % (k - 1))
    out.append("}")
    return name, "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--files", type=int, default=50)
    ap.add_argument("--lines", type=int, default=1000)
    a = ap.parse_args()
    os.makedirs(os.path.join(a.out, "mods"), exist_ok=True)
    total = 0
    for i in range(a.files):
        name, text = module(i, a.files, a.lines)
        total += text.count("\n")
        with open(os.path.join(a.out, "mods", name + ".uni"), "w") as f:
            f.write(text)
    main_lines = ["import mods.m%02d" % i for i in range(a.files)]
    main_lines += ["", "fn main() {", "    var sum = 0"]
    main_lines += ["    sum += m%02d.run(%d)" % (i, i) for i in range(a.files)]
    main_lines += ["    print(sum)", "}"]
    with open(os.path.join(a.out, "main.uni"), "w") as f:
        f.write("\n".join(main_lines) + "\n")
    with open(os.path.join(a.out, "uni.toml"), "w") as f:
        f.write('[package]\nname = "big"\nversion = "0.1.0"\n')
    print("%d files, %d lines" % (a.files + 1, total + len(main_lines)))


if __name__ == "__main__":
    main()
