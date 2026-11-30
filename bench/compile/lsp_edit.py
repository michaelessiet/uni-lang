#!/usr/bin/env python3
"""How long `uni lsp` takes to give the errors of a one-line edit, on a project of gen.py.

    python3 bench/compile/lsp_edit.py [PROJECT] [--uni PATH] [--rounds 10]

PROJECT defaults to the 50,000-line one (`bench/compile/out/lines50k`, written if missing).
It opens the middle file, then for each round changes one number in it and times the errors
for the change, after timing the first errors for the file. Prints the median and the
worst. bench/lsp/measure.py measures hover and completion as well, on a project of its own.
"""

import argparse
import importlib.util
import os
import statistics
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen  # noqa: E402
import measure as compile_measure  # noqa: E402

# bench/lsp/measure.py, under a name of its own: this folder has a measure.py too.
LSP = importlib.util.spec_from_file_location("lsp_measure", os.path.join(os.path.dirname(HERE), "lsp", "measure.py"))
lsp_measure = importlib.util.module_from_spec(LSP)
LSP.loader.exec_module(lsp_measure)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("project", nargs="?", default=os.path.join(HERE, "out", "lines50k"))
    ap.add_argument("--uni", default=os.path.join(compile_measure.ROOT, "compiler", "target", "release", "uni"))
    ap.add_argument("--rounds", type=int, default=10)
    a = ap.parse_args()
    root = os.path.realpath(a.project)
    if not os.path.isfile(os.path.join(root, "main.uni")):
        gen.gen_project(root, 50_000, 200)
    path = compile_measure.edit_target(root)
    uri = "file://" + path
    text = open(path).read()
    lo = text.find("pub async fn run_f")
    anchor = "    var total = 0\n"
    at = text.index(anchor, lo) + len(anchor)
    c = lsp_measure.Client(os.path.realpath(a.uni), root)
    c.call("initialize", {"capabilities": {}, "rootUri": "file://" + root})
    c.notify("initialized", {})
    start = time.perf_counter()
    c.notify("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "uni", "version": 0, "text": text}})
    t, _ = c.wait(lambda m: m.get("method") == "textDocument/publishDiagnostics" and m["params"]["uri"] == uri)
    first = (t - start) * 1000
    times = []
    for r in range(a.rounds):
        changed = text[:at] + "    total += %d\n" % (r + 1) + text[at:]
        start = time.perf_counter()
        c.notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": r + 1}, "contentChanges": [{"text": changed}]})
        t, m = c.wait(lambda m: m.get("method") == "textDocument/publishDiagnostics" and m["params"]["uri"] == uri)
        assert m["params"]["diagnostics"] == [], m
        times.append((t - start) * 1000)
    c.call("shutdown", None)
    c.notify("exit", None)
    lines = compile_measure.count_lines(root)
    print("%s: %d lines; first errors after opening %.0f ms; errors after a one-line edit: median %.0f ms, worst %.0f ms" % (os.path.basename(root), lines, first, statistics.median(times), max(times)))


if __name__ == "__main__":
    main()
