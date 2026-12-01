#!/usr/bin/env python3
"""Two builds of a server, measured in turns on the same requests: for a before-and-after
comparison on a noisy machine, where runs far apart in time are not comparable.

    python3 bench/load/ab.py OLD_EXE NEW_EXE --conns 64,1000 --route plaintext --repeat 5
"""
import argparse
import os
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from http_bench import start, stop, wrk  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("old")
    ap.add_argument("new")
    ap.add_argument("--conns", default="64,1000")
    ap.add_argument("--route", default="plaintext")
    ap.add_argument("--duration", type=int, default=5)
    ap.add_argument("--repeat", type=int, default=5)
    ap.add_argument("--close", action="store_true")
    ap.add_argument("--tls", nargs=2, metavar=("CERT", "KEY"))
    a = ap.parse_args()
    scheme = "https" if a.tls else "http"
    servers = {"old": (a.old, 18090), "new": (a.new, 18091)}
    procs = {k: start(exe, port, a.tls) for k, (exe, port) in servers.items()}
    try:
        for c in (int(x) for x in a.conns.split(",")):
            res = {"old": [], "new": []}
            for _ in range(a.repeat):
                for k, (_, port) in servers.items():
                    res[k].append(wrk(f"{scheme}://127.0.0.1:{port}/{a.route}", c, a.duration, a.route, a.close))
                    if a.close:
                        time.sleep(1)
            for k in res:
                med = {m: statistics.median(r[m] for r in res[k]) for m in ("rps", "p50", "p99", "p999")}
                print(f"{a.route} c={c} {k}: {med['rps']:.0f} req/s, p50 {med['p50']:.2f} ms, "
                      f"p99 {med['p99']:.2f} ms, p99.9 {med['p999']:.2f} ms  "
                      f"(runs: {', '.join(f'{r['rps']:.0f}' for r in res[k])})", flush=True)
    finally:
        for p in procs.values():
            stop(p)


if __name__ == "__main__":
    main()
