#!/usr/bin/env python3
"""Builds and runs the CSV benchmark in Uni, C, Rust, Go and Python, checks that every
language prints the same results, and shows the time of each phase side by side.

    python3 bench/csv/run.py                  50 MB, best of 3 runs
    python3 bench/csv/run.py --mb 200 --runs 5
    python3 bench/csv/run.py --only uni,c,rust

A language whose compiler is missing is skipped. Exit status 1 if results differ.
"""
import argparse
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BUILD = os.path.join(ROOT, "bench", "build", "csv")


def find_uni():
    for candidate in (os.environ.get("UNI"), os.path.join(ROOT, "compiler", "target", "release", "uni"), shutil.which("uni")):
        if candidate and os.path.isfile(candidate):
            return candidate
    return None


def build(lang):
    """Returns the command that runs this language's program, or None if it cannot be built."""
    os.makedirs(BUILD, exist_ok=True)
    out = os.path.join(BUILD, "csv_" + lang)
    quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    if lang == "uni":
        uni = find_uni()
        if not uni:
            return None
        cmd = [uni, "build", "--release", os.path.join(ROOT, "examples", "25_csv_benchmark.uni"), "-o", out]
    elif lang == "c":
        cc = shutil.which("clang") or shutil.which("cc") or shutil.which("gcc")
        if not cc:
            return None
        cmd = [cc, "-O3", "-pthread", os.path.join(HERE, "csv.c"), "-o", out, "-lm"]
    elif lang == "rust":
        if not shutil.which("rustc"):
            return None
        cmd = ["rustc", "-C", "opt-level=3", os.path.join(HERE, "csv.rs"), "-o", out]
    elif lang == "go":
        if not shutil.which("go"):
            return None
        src = os.path.join(BUILD, "go")
        os.makedirs(src, exist_ok=True)
        shutil.copy(os.path.join(HERE, "csv.go"), os.path.join(src, "main.go"))
        env = dict(os.environ, GO111MODULE="off", GOCACHE=os.path.join(BUILD, "gocache"))
        r = subprocess.run(["go", "build", "-o", out, "main.go"], cwd=src, env=env, **quiet)
        if r.returncode != 0:
            sys.stderr.write(r.stderr.decode())
            return None
        return [out]
    elif lang == "python":
        return [sys.executable, os.path.join(HERE, "csv.py")]
    r = subprocess.run(cmd, cwd=ROOT, **quiet)
    if r.returncode != 0:
        sys.stderr.write(r.stderr.decode())
        return None
    return [out]


def run(cmd, mb):
    """One run: its output, wall time in ms and peak memory in MB as the system measured them."""
    started = time.monotonic()
    p = subprocess.Popen(cmd + [str(mb)], stdout=subprocess.PIPE)
    out = p.stdout.read().decode()
    _, status, usage = os.wait4(p.pid, 0)
    wall = (time.monotonic() - started) * 1000
    if status != 0:
        raise SystemExit(f"{' '.join(cmd)} failed")
    peak = usage.ru_maxrss if sys.platform == "darwin" else usage.ru_maxrss * 1024
    results, _, timings = out.partition("\n\n")
    phases = {}
    for line in timings.splitlines()[1:]:
        name, _, rest = line.rpartition(" ") if not line.endswith("MB") else ("", "", "")
        if name:
            phases[name.strip()] = int(rest)
    return results, phases, wall, peak / 1048576


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mb", type=int, default=50, help="size of the CSV file in MB (default 50)")
    ap.add_argument("--runs", type=int, default=3, help="runs per language; the fastest counts (default 3)")
    ap.add_argument("--only", default="uni,c,rust,go,python", help="languages, comma-separated")
    args = ap.parse_args()

    langs, commands = [], {}
    for lang in args.only.split(","):
        cmd = build(lang)
        if cmd:
            langs.append(lang)
            commands[lang] = cmd
        else:
            print(f"skipping {lang}: it could not be built", file=sys.stderr)
    if not langs:
        raise SystemExit("nothing to run")

    best, expected, agree = {}, None, True
    for lang in langs:
        # Python takes long enough that one run is plenty.
        for _ in range(1 if lang == "python" else args.runs):
            results, phases, wall, peak = run(commands[lang], args.mb)
            if expected is None:
                expected = results
            elif results != expected:
                agree = False
                print(f"{lang} prints different results:\n{results}\n", file=sys.stderr)
            if lang not in best or phases["total"] < best[lang][0]["total"]:
                best[lang] = (phases, wall, peak)

    print(expected)
    print(f"\n{args.mb} MB, fastest of {args.runs} runs, milliseconds\n")
    width = 9
    print("phase       " + "".join(f"{lang:>{width}}" for lang in langs))
    names = [n for n in best[langs[0]][0] if n != "total"]
    for name in names + ["total"]:
        print(f"{name:<12}" + "".join(f"{best[lang][0].get(name, 0):>{width}}" for lang in langs))
    print(f"{'wall clock':<12}" + "".join(f"{best[lang][1]:>{width}.0f}" for lang in langs))
    print(f"{'peak MB':<12}" + "".join(f"{best[lang][2]:>{width}.0f}" for lang in langs))
    if "c" in best:
        base = best["c"][0]["total"]
        print(f"{'time / C':<12}" + "".join(f"{best[lang][0]['total'] / base:>{width}.2f}" for lang in langs))
    if not agree:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
