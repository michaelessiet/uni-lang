#!/usr/bin/env python3
"""Measures how long `uni` takes on the generated projects of gen.py, and how much memory.

    python3 bench/compile/measure.py                       # every project, written first if missing
    python3 bench/compile/measure.py lines50k enum2000 --runs 3
    python3 bench/compile/measure.py --uni path/to/uni --json out.json

For each project it runs, with `UNI_TIMINGS=1` (the compiler's time in each phase):

- `uni check DIR`
- `uni build DIR` in debug, with an empty build cache (cold), again (warm), and after a
  one-line change to one file (edit)
- `uni build --release DIR`, skipped above `--release-max-lines`

and prints the time of each, the compiler's peak memory and the largest of any process it
started (the C compiler), and the phases of each. Times are the best of `--runs`. The build
cache is a scratch folder of its own, so the user's cache is left alone.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import gen  # noqa: E402

PROJECTS = [s[0] for s in gen.SIZES] + gen.SHAPES
STEPS = ["check", "build_cold", "build_warm", "build_edit", "release"]


TIMEOUT = [600]


def run(cmd, env, cwd=None):
    """Runs `cmd`; returns (seconds, ok, phases, uni peak bytes, any-process peak bytes, stderr).
    A command that runs longer than `--timeout` is stopped, and is not ok."""
    started = time.perf_counter()
    p = subprocess.Popen(cmd, env=env, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, start_new_session=True)
    timer = __import__("threading").Timer(TIMEOUT[0], lambda: os.killpg(p.pid, 9))
    timer.start()
    err = p.stderr.read().decode(errors="replace")
    _, status, usage = os.wait4(p.pid, 0)
    timer.cancel()
    took = time.perf_counter() - started
    p.returncode = os.waitstatus_to_exitcode(status)
    if took >= TIMEOUT[0]:
        err = f"timed out after {TIMEOUT[0]} s\n" + err
    phases, uni_rss = {}, None
    for line in err.splitlines():
        m = re.match(r"  (\S.*?)\s+([\d.]+) (ms|MB)", line)
        if not m:
            continue
        if m.group(3) == "MB":
            uni_rss = float(m.group(2)) * 1048576
        else:
            phases[m.group(1)] = float(m.group(2)) / 1000
    # ru_maxrss is in kilobytes on Linux and bytes on macOS.
    any_rss = usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
    return took, p.returncode == 0, phases, uni_rss, any_rss, err


def count_lines(d):
    n = 0
    for root, _, files in os.walk(d):
        for f in files:
            if f.endswith(".uni"):
                with open(os.path.join(root, f)) as fh:
                    n += sum(1 for _ in fh)
    return n


def edit_target(d):
    """The file a one-line change goes to: the middle file of a sized project, or the
    shape's own file."""
    files = sorted(os.path.join(r, f) for r, _, fs in os.walk(d) for f in fs if f.endswith(".uni") and f != "main.uni")
    return files[len(files) // 2]


def best(cmd, env, runs, before=None):
    out = None
    for _ in range(runs):
        if before:
            before()
        r = run(cmd, env)
        if not r[1]:
            sys.stderr.write(f"failed: {' '.join(cmd)}\n{r[5][-2000:]}\n")
            return r
        if out is None or r[0] < out[0]:
            out = r
    return out


def measure(uni, name, d, runs, release_max, scratch, steps=STEPS):
    lines = count_lines(d)
    files = sum(1 for r, _, fs in os.walk(d) for f in fs if f.endswith(".uni"))
    cache = os.path.join(scratch, "cache")
    env = dict(os.environ, UNI_TIMINGS="1", UNI_CACHE_DIR=cache)
    exe = os.path.join(scratch, "program")
    result = {"name": name, "lines": lines, "files": files}

    def fresh_cache():
        shutil.rmtree(cache, ignore_errors=True)

    def record(key, r):
        result[key] = {"seconds": round(r[0], 3), "ok": r[1], "phases": r[2], "uni_rss_mb": round((r[3] or 0) / 1048576, 1), "max_rss_mb": round(r[4] / 1048576, 1)}

    if "check" in steps:
        record("check", best([uni, "check", d], env, runs))
    if "build_cold" in steps or "build_warm" in steps:
        record("build_cold", best([uni, "build", d, "-o", exe], env, runs, before=fresh_cache))
    if "build_warm" in steps:
        record("build_warm", best([uni, "build", d, "-o", exe], env, runs))
    # One line changed in one file: its last number, so the program is the same size and
    # still builds. Each run changes it again, to a new number.
    target = edit_target(d)
    with open(target) as fh:
        original = fh.read()
    # In a generated file of a sized project, the number is in `run_f`, which `main` calls:
    # a change to a function nothing calls compiles nothing.
    lo = original.find("pub async fn run_f")
    hi = original.find("\n}\n", lo) if lo >= 0 else len(original)
    last = list(re.finditer(r"(?<![\w.])\d+\b(?!\.)", original[: hi]))[-1]
    counter = [0]

    def change():
        counter[0] += 1
        with open(target, "w") as fh:
            fh.write(original[: last.start()] + str(int(last.group()) + 1_000_000 + counter[0]) + original[last.end() :])

    try:
        if "build_edit" in steps:
            if "build_cold" not in steps and "build_warm" not in steps:
                run([uni, "build", d, "-o", exe], env)
            record("build_edit", best([uni, "build", d, "-o", exe], env, runs, before=change))
    finally:
        with open(target, "w") as fh:
            fh.write(original)
    if lines <= release_max and "release" in steps:
        record("release", best([uni, "build", "--release", d, "-o", exe], env, 1, before=fresh_cache))
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("projects", nargs="*", default=PROJECTS, help=f"which projects (default: all of {', '.join(PROJECTS)})")
    ap.add_argument("--uni", default=os.path.join(ROOT, "compiler", "target", "release", "uni"))
    ap.add_argument("--out", default=os.path.join(HERE, "out"), help="where the projects are, or are written")
    ap.add_argument("--runs", type=int, default=1)
    ap.add_argument("--release-max-lines", type=int, default=60_000, help="skip `--release` builds of larger projects")
    ap.add_argument("--json", help="also write the results here")
    ap.add_argument("--steps", default=",".join(STEPS), help="which measurements, of " + ", ".join(STEPS))
    ap.add_argument("--timeout", type=int, default=600, help="seconds after which a command is stopped")
    a = ap.parse_args()
    TIMEOUT[0] = a.timeout
    uni = os.path.abspath(a.uni)
    results = []
    for name in a.projects:
        d = os.path.join(a.out, name)
        if not os.path.isfile(os.path.join(d, "main.uni")):
            sizes = {s[0]: s for s in gen.SIZES}
            if name in sizes:
                gen.gen_project(d, sizes[name][1], sizes[name][2])
            else:
                gen.gen_shape(d, name)
        scratch = os.path.join(a.out, f".scratch{os.getpid()}")
        shutil.rmtree(scratch, ignore_errors=True)
        os.makedirs(scratch)
        r = measure(uni, name, d, a.runs, a.release_max_lines, scratch, a.steps.split(","))
        shutil.rmtree(scratch, ignore_errors=True)
        results.append(r)
        cols = ["check", "build_cold", "build_warm", "build_edit", "release"]
        cells = " ".join(f"{c}={r[c]['seconds']:.2f}s{'' if r[c]['ok'] else '(failed)'}" for c in cols if c in r)
        print(f"{name:<12} {r['lines']:>7} lines {r['files']:>4} files  {cells}  rss(uni)={max(r[c]['uni_rss_mb'] for c in cols if c in r):.0f}MB", flush=True)
        for c in cols:
            if c in r:
                ph = " ".join(f"{k}={v * 1000:.0f}" for k, v in r[c]["phases"].items() if v >= 0.0005)
                print(f"    {c:<11} {ph}  (ms; uni {r[c]['uni_rss_mb']}MB, any {r[c]['max_rss_mb']}MB)", flush=True)
    if a.json:
        with open(a.json, "w") as fh:
            json.dump(results, fh, indent=1)


if __name__ == "__main__":
    main()
