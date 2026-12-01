#!/usr/bin/env python3
"""The async runtime's stress test: builds bench/load/stress.uni with --release, runs it, and
fails if a part's check failed, it crashed, or it took longer than `--timeout` seconds (a hang).

    python3 bench/load/stress.py            # every part at full size
    python3 bench/load/stress.py --quick    # ten times smaller, for CI
    python3 bench/load/stress.py fairness   # one part
"""
import argparse
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
UNI = os.environ.get("UNI", os.path.join(ROOT, "compiler", "target", "release", "uni"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("part", nargs="?", default="all")
    ap.add_argument("--quick", action="store_true")
    ap.add_argument("--timeout", type=int, default=300)
    ap.add_argument("--work", default=os.path.join(HERE, "work"))
    a = ap.parse_args()
    os.makedirs(a.work, exist_ok=True)
    exe = os.path.join(a.work, "stress")
    subprocess.run([UNI, "build", "--release", os.path.join(HERE, "stress.uni"), "-o", exe], check=True)
    try:
        r = subprocess.run([exe, "quick" if a.quick else a.part], capture_output=True, text=True, timeout=a.timeout)
    except subprocess.TimeoutExpired:
        print(f"stress: HUNG (no end within {a.timeout} s)")
        sys.exit(1)
    print(r.stdout, end="")
    print(r.stderr, end="", file=sys.stderr)
    ok = r.returncode == 0 and "FAILED" not in r.stdout
    print("stress: ok" if ok else f"stress: FAILED (exit {r.returncode})")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
