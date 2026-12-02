#!/usr/bin/env python3
"""Fails when compiling a large program has become much slower: a guard for CI.

    python3 bench/compile/ci_guard.py [--uni PATH]

It writes the generated 50,000-line project of gen.py (and the 1,000- and 10,000-line ones),
and measures, with an empty build cache of its own:

- the baseline: a debug build of the 1,000-line project, which is mostly the C compiler and
  so says how fast this machine is;
- `uni check` of the 50,000-line project, and of the 10,000-line one;
- a debug build of the 50,000-line project, and the time of its front end in it (lexing to
  monomorphization, from `UNI_TIMINGS`).

Each is the best of three. The limits are ratios, so that they hold on a slow runner as on a
fast one, and are several times what the compiler takes now (docs/compile-performance.md):
something that went quadratic again goes over them, noise does not.
"""

import argparse
import os
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen  # noqa: E402
import measure  # noqa: E402

# Each limit: (what, numerator, denominator, at most). Measured on a 4-core Linux machine,
# the ratios were 0.8 to 1.2, 3.5 to 4, 0.6 to 1.3 and 17 to 24 (the machine was shared);
# before the fixes of docs/compile-performance.md, 21,
# 6.6, 4.0 and 37 (checking one 50k-line program was then 11 times one of 10k lines).
LIMITS = [
    ("uni check of 50k lines / baseline", "check50k", "baseline", 3.0),
    ("uni check of 50k lines / of 10k lines", "check50k", "check10k", 10.0),
    ("front end of a 50k-line debug build / baseline", "front50k", "baseline", 3.0),
    ("debug build of 50k lines / baseline", "build50k", "baseline", 80.0),
]

FRONT = ["lex", "parse", "check", "typeargs", "moves", "mono"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--uni", default=os.path.join(measure.ROOT, "compiler", "target", "release", "uni"))
    ap.add_argument("--out", default=os.path.join(HERE, "out"))
    ap.add_argument("--runs", type=int, default=3)
    a = ap.parse_args()
    uni = os.path.abspath(a.uni)
    projects = {}
    for name, lines, files in gen.SIZES[:3]:
        d = os.path.join(a.out, name)
        if not os.path.isfile(os.path.join(d, "main.uni")):
            gen.gen_project(d, lines, files)
        projects[name] = d
    scratch = os.path.join(a.out, f".guard{os.getpid()}")
    cache = os.path.join(scratch, "cache")
    os.makedirs(scratch, exist_ok=True)
    env = dict(os.environ, UNI_TIMINGS="1", UNI_CACHE_DIR=cache)
    exe = os.path.join(scratch, "program")

    def fresh():
        shutil.rmtree(cache, ignore_errors=True)

    def best(cmd, before=None):
        r = measure.best(cmd, env, a.runs, before=before)
        if not r[1]:
            raise SystemExit(f"failed: {' '.join(cmd)}")
        return r

    try:
        # The runtime is compiled once per cache; the baseline's cache is warmed with it first.
        fresh()
        best([uni, "build", projects["lines1k"], "-o", exe])

        def keep_runtime():
            objects = os.path.join(cache, "objects")
            shutil.rmtree(objects, ignore_errors=True)
            for f in os.listdir(cache) if os.path.isdir(cache) else []:
                if f not in ("runtime", "objects"):
                    p = os.path.join(cache, f)
                    shutil.rmtree(p, ignore_errors=True) if os.path.isdir(p) else os.remove(p)

        t = {}
        t["baseline"] = best([uni, "build", projects["lines1k"], "-o", exe], before=keep_runtime)[0]
        t["check10k"] = best([uni, "check", projects["lines10k"]])[0]
        t["check50k"] = best([uni, "check", projects["lines50k"]])[0]
        r = best([uni, "build", projects["lines50k"], "-o", exe], before=keep_runtime)
        t["build50k"] = r[0]
        t["front50k"] = sum(r[2].get(p, 0) for p in FRONT)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    for k, v in t.items():
        print(f"{k:<10} {v:8.3f} s")
    failed = False
    for what, num, den, limit in LIMITS:
        ratio = t[num] / max(t[den], 1e-3)
        ok = ratio <= limit
        failed |= not ok
        print(f"{'ok  ' if ok else 'FAIL'} {what}: {ratio:.2f} (at most {limit})")
    if failed:
        print("compiling has become much slower; see docs/compile-performance.md for how to find where (UNI_TIMINGS=1)")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
