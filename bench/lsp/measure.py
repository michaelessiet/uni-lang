#!/usr/bin/env python3
"""Measures how long `uni lsp` takes to answer on a large project, as an editor would ask.

    python3 bench/lsp/gen_project.py /tmp/big
    python3 bench/lsp/measure.py /tmp/big [--uni compiler/target/release/uni] [--rounds 20]

For each round it changes one line of a module, then times: the errors for the change to
arrive, hover and completion asked right after a change, and hover with nothing changed.
It also sends a burst of keystrokes followed by one completion, as fast typing does.
Prints the median and the worst time of each, in milliseconds.
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import threading
import queue
import time


class Client:
    def __init__(self, uni, cwd):
        self.p = subprocess.Popen([uni, "lsp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=cwd)
        self.q = queue.Queue()
        self.next = 0
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        out = self.p.stdout
        while True:
            n = 0
            while True:
                line = out.readline()
                if not line:
                    return
                line = line.strip()
                if not line:
                    break
                if line.lower().startswith(b"content-length:"):
                    n = int(line.split(b":")[1])
            self.q.put((time.perf_counter(), json.loads(out.read(n))))

    def send(self, msg):
        body = json.dumps(msg).encode()
        self.p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.p.stdin.flush()

    def notify(self, method, params):
        self.send({"jsonrpc": "2.0", "method": method, "params": params})

    def request(self, method, params):
        self.next += 1
        rid = self.next
        self.send({"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
        return rid

    def wait(self, pred, timeout=60):
        end = time.time() + timeout
        while True:
            t, m = self.q.get(timeout=max(0.01, end - time.time()))
            if pred(m):
                return t, m

    def call(self, method, params):
        start = time.perf_counter()
        rid = self.request(method, params)
        t, m = self.wait(lambda m: m.get("id") == rid)
        return (t - start) * 1000, m.get("result")


def pos(text, needle, skip=0):
    i = text.index(needle) + skip
    line = text.count("\n", 0, i)
    return {"line": line, "character": i - (text.rfind("\n", 0, i) + 1)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("project")
    ap.add_argument("--uni", default=os.path.join(os.path.dirname(__file__), "../../compiler/target/release/uni"))
    ap.add_argument("--rounds", type=int, default=20)
    ap.add_argument("--file", default="mods/m10.uni")
    a = ap.parse_args()
    root = os.path.realpath(a.project)
    path = os.path.join(root, a.file)
    uri = "file://" + path
    text = open(path).read()
    c = Client(os.path.realpath(a.uni), root)
    c.call("initialize", {"capabilities": {}, "rootUri": "file://" + root})
    c.notify("initialized", {})
    start = time.perf_counter()
    c.notify("textDocument/didOpen", {"textDocument": {"uri": uri, "languageId": "uni", "version": 0, "text": text}})
    t, _ = c.wait(lambda m: m.get("method") == "textDocument/publishDiagnostics" and m["params"]["uri"] == uri)
    first = (t - start) * 1000
    doc = {"uri": uri}
    anchor = "    var total = n\n"
    times = {"errors after an edit": [], "hover after an edit": [], "completion after an edit": [], "hover, nothing changed": [], "completion after 10 keystrokes": []}
    version = 0
    for r in range(a.rounds):
        # A change inside one function: the errors for it.
        version += 1
        t1 = text.replace(anchor, anchor + "    total += %d\n" % r, 1)
        start = time.perf_counter()
        c.notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": t1}]})
        t, m = c.wait(lambda m: m.get("method") == "textDocument/publishDiagnostics" and m["params"]["uri"] == uri)
        times["errors after an edit"].append((t - start) * 1000)
        assert m["params"]["diagnostics"] == [], m
        # Hover, right after another change.
        version += 1
        t2 = t1.replace("    total += %d\n" % r, "    total += %d\n" % (r + 1), 1)
        c.notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": t2}]})
        ms, res = c.call("textDocument/hover", {"textDocument": doc, "position": pos(t2, "total += it.id", 1)})
        assert res and "total" in res["contents"]["value"], res
        times["hover after an edit"].append(ms)
        ms, _ = c.call("textDocument/hover", {"textDocument": doc, "position": pos(t2, "total += it.id", 1)})
        times["hover, nothing changed"].append(ms)
        # Completion after a dot, right after typing it.
        version += 1
        t3 = t2.replace("    for it in items {\n", "    for it in items {\n        it.\n", 1)
        c.notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": t3}]})
        ms, res = c.call("textDocument/completion", {"textDocument": doc, "position": pos(t3, "        it.\n", 11)})
        assert {"id", "label", "weight"} <= {i["label"] for i in res}, res
        times["completion after an edit"].append(ms)
        # A burst of keystrokes, then completion.
        typed = ""
        start = time.perf_counter()
        for ch in "total += ":
            typed += ch
            version += 1
            c.notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": t2.replace(anchor, anchor + "    " + typed + "\n", 1)}]})
        version += 1
        t4 = t2.replace(anchor, anchor + "    total += to\n", 1)
        c.notify("textDocument/didChange", {"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": t4}]})
        rid = c.request("textDocument/completion", {"textDocument": doc, "position": pos(t4, "    total += to\n", 15)})
        t, _ = c.wait(lambda m: m.get("id") == rid)
        times["completion after 10 keystrokes"].append((t - start) * 1000)
    c.call("shutdown", None)
    c.notify("exit", None)
    lines = sum(open(os.path.join(dp, f)).read().count("\n") for dp, _, fs in os.walk(root) for f in fs if f.endswith(".uni"))
    print("%s: %d lines; first errors after opening: %.0f ms" % (a.project, lines, first))
    for k, v in times.items():
        print("  %-32s median %6.1f ms   worst %6.1f ms" % (k, statistics.median(v), max(v)))


if __name__ == "__main__":
    main()
