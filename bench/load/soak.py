#!/usr/bin/env python3
"""Soak tests: a server under steady load for a long time, sampled for leaks.

    python3 bench/load/soak.py --server http --duration 1800          # half an hour
    python3 bench/load/soak.py --server db --duration 1800            # needs bench/load/dbs.sh start
    python3 bench/load/soak.py --server http --duration 30 --sanitize address
    python3 bench/load/soak.py --smoke                                # what CI runs: 30 s, then checks

The server is built with `uni build --release` (or `--sanitize=...`), started with
UNI_RUNTIME_STATS so that its event loop reports what it holds, and driven by wrk with
bench/load/soak.lua (every route in turn; every 50th request closes its connection) in runs
of `--chunk` seconds, so connections also come and go between runs. Every `--interval` seconds
it samples the server's resident memory, open descriptors and threads from /proc, and the
loop's live tasks, timers and waiting operations. It writes the samples as CSV and prints a
summary: the values after warming up, at the end, and the growth between, per hour.

A leak shows as steady growth under steady load. After the load stops, the server must also
come back to where it was when idle: the same descriptors, and no tasks, timers or waiting
operations left from the connections. A sanitizer build is stopped with SIGTERM, shuts down
gracefully, and LeakSanitizer reports at exit.
"""
import argparse
import csv
import os
import signal
import statistics
import subprocess
import sys
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
UNI = os.environ.get("UNI", os.path.join(ROOT, "compiler", "target", "release", "uni"))

SERVERS = {
    "http": ("server.uni", "/plaintext,POST /echo,/sleep,/stream", 32),
    "db": ("db_server.uni", "/pg/1,/pg/2,/maria/3,/redis/4,POST /pg/5,/pg/6,/maria/7,/redis/8", 16),
}
DB_ENV = {
    "PG_URL": "postgres://postgres@127.0.0.1:55711/bench",
    "MYSQL_URL": "mysql://bench:secret@127.0.0.1:33711/bench",
    "REDIS_URL": "redis://127.0.0.1:6711",
}


def proc_sample(pid):
    s = {}
    with open(f"/proc/{pid}/status") as f:
        for line in f:
            if line.startswith("VmRSS:"):
                s["rss_kb"] = int(line.split()[1])
            elif line.startswith("Threads:"):
                s["threads"] = int(line.split()[1])
    s["fds"] = len(os.listdir(f"/proc/{pid}/fd"))
    return s


def loop_sample(path):
    try:
        with open(path) as f:
            return {k: int(v) for k, v in (kv.split("=") for kv in f.read().split())}
    except (OSError, ValueError):
        return {}


def wait_up(port, timeout=30):
    end = time.time() + timeout
    while time.time() < end:
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=1)
            return
        except urllib.error.HTTPError:
            return
        except Exception:
            time.sleep(0.2)
    raise SystemExit("the server did not start")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--server", choices=SERVERS, default="http")
    ap.add_argument("--duration", type=int, default=1800, help="seconds of load")
    ap.add_argument("--interval", type=float, default=5)
    ap.add_argument("--chunk", type=int, default=60, help="seconds of each wrk run")
    ap.add_argument("--conns", type=int)
    ap.add_argument("--sanitize", help="address or thread: a sanitizer build")
    ap.add_argument("--smoke", action="store_true", help="30 s of load, then the leak checks; for CI")
    ap.add_argument("--port", type=int, default=18099)
    ap.add_argument("--work", default=os.path.join(HERE, "work"))
    ap.add_argument("--csv")
    a = ap.parse_args()
    if a.smoke:
        a.duration, a.interval, a.chunk = 30, 2, 10
    src, paths, conns = SERVERS[a.server]
    conns = a.conns or conns
    os.makedirs(a.work, exist_ok=True)
    tag = f"{a.server}-{a.sanitize or 'release'}"
    exe = os.path.join(a.work, f"soak-{tag}")
    flags = [f"--sanitize={a.sanitize}"] if a.sanitize else ["--release"]
    subprocess.run([UNI, "build", *flags, os.path.join(HERE, src), "-o", exe], check=True, cwd=ROOT)
    stats = os.path.join(a.work, f"soak-{tag}.stats")
    env = dict(os.environ, UNI_RUNTIME_STATS=stats, **(DB_ENV if a.server == "db" else {}))
    if a.sanitize == "address":
        env["ASAN_OPTIONS"] = "detect_leaks=1:exitcode=23"
    elif a.sanitize == "thread":
        env["TSAN_OPTIONS"] = "exitcode=23 halt_on_error=0"
    log_path = os.path.join(a.work, f"soak-{tag}.log")
    log = open(log_path, "w")
    server = subprocess.Popen([exe, str(a.port)], stdout=log, stderr=subprocess.STDOUT, env=env, cwd=ROOT)
    ok = True
    try:
        wait_up(a.port)
        time.sleep(1.5)
        idle = {**proc_sample(server.pid), **loop_sample(stats)}
        print(f"idle before the load: {idle}")
        samples = []
        started = time.time()
        wenv = dict(os.environ, SOAK_PATHS=paths)
        totals = {"requests": 0, "errors": 0}
        while time.time() - started < a.duration:
            d = max(1, min(a.chunk, int(a.duration - (time.time() - started))))
            w = subprocess.Popen(["wrk", "-t2", f"-c{conns}", f"-d{d}s", "--timeout", "10s",
                                  "-s", os.path.join(HERE, "soak.lua"), f"http://127.0.0.1:{a.port}/"],
                                 stdout=subprocess.PIPE, text=True, env=wenv)
            while w.poll() is None:
                time.sleep(a.interval)
                if server.poll() is not None:
                    raise SystemExit(f"the server stopped with status {server.returncode}; see {log_path}")
                samples.append({"t": round(time.time() - started, 1), **proc_sample(server.pid), **loop_sample(stats)})
            for line in w.stdout.read().splitlines():
                if line.startswith("RESULT"):
                    r = dict(kv.split("=") for kv in line.split()[1:])
                    totals["requests"] += int(r["requests"])
                    totals["errors"] += int(r["errors"])
        took = time.time() - started
        print(f"load: {totals['requests']} requests in {took:.0f} s ({totals['requests'] / took:.0f}/s), "
              f"{totals['errors']} errors (non-2xx, timeouts, refused)")
        if a.server == "http" and totals["errors"] > totals["requests"] // 1000:
            print("too many errors")
            ok = False
        # Back to idle: wrk has closed its connections.
        time.sleep(3)
        after = {**proc_sample(server.pid), **loop_sample(stats)}
        print(f"idle after the load:  {after}")
        # The db server's pools keep up to 10 connections to each of its three databases open
        # while they are fresh (idle_timeout_ms), so it may hold 30 descriptors more than before.
        allowed = {"fds": 30} if a.server == "db" else {}
        for k in ("fds", "tasks", "timers", "io", "io_deadlines", "ready", "jobs"):
            if k in idle and k in after and after[k] > idle[k] + allowed.get(k, 0):
                print(f"LEAK? {k} was {idle[k]} before the load and is {after[k]} after it")
                ok = False
        if a.csv or not a.smoke:
            path = a.csv or os.path.join(a.work, f"soak-{tag}.csv")
            keys = sorted({k for s in samples for k in s}, key=lambda k: (k != "t", k))
            with open(path, "w", newline="") as f:
                wr = csv.DictWriter(f, fieldnames=keys)
                wr.writeheader()
                wr.writerows(samples)
            print(f"samples: {path}")
        ok = summarize(samples, took) and ok
    finally:
        if server.poll() is None:
            server.send_signal(signal.SIGTERM)
            try:
                server.wait(timeout=60)
            except subprocess.TimeoutExpired:
                print("the server did not stop within 60 s of SIGTERM")
                server.kill()
                ok = False
        log.close()
    code = server.returncode
    text = open(log_path).read()
    if a.sanitize:
        bad = "ERROR: AddressSanitizer" in text or "ERROR: LeakSanitizer" in text or "WARNING: ThreadSanitizer" in text
        print(f"{a.sanitize} sanitizer: {'reports in ' + log_path if bad else 'nothing reported'} (exit {code})")
        ok = ok and not bad and code == 0
    elif code != 0:
        print(f"the server exited with status {code}; see {log_path}")
        ok = False
    print("soak: ok" if ok else "soak: FAILED")
    sys.exit(0 if ok else 1)


def summarize(samples, took):
    """Values after warming up (the first fifth is left out), at the end, and the growth per hour
    by a least-squares line through the rest. Growth of memory that levels off is the allocator
    settling; a leak keeps the same slope to the end."""
    if len(samples) < 5:
        return True
    rest = samples[len(samples) // 5:]
    ok = True
    print(f"{'':14}{'after warm-up':>14}{'end':>10}{'max':>10}{'per hour':>12}{'2nd half/h':>12}")
    for k in ("rss_kb", "fds", "threads", "tasks", "timers", "io", "io_deadlines"):
        if k not in rest[0]:
            continue
        xs = [s["t"] for s in rest]
        ys = [s[k] for s in rest]
        slope = fit(xs, ys) * 3600
        half = rest[len(rest) // 2:]
        slope2 = fit([s["t"] for s in half], [s[k] for s in half]) * 3600 if len(half) > 2 else 0
        first = statistics.median(ys[:max(1, len(ys) // 10)])
        last = statistics.median(ys[-max(1, len(ys) // 10):])
        print(f"{k:14}{first:>14.0f}{last:>10.0f}{max(ys):>10.0f}{slope:>12.0f}{slope2:>12.0f}")
        if k == "rss_kb" and last > first * 1.2 + 4096 and slope2 > 0.5 * slope > 0:
            print("LEAK? resident memory keeps growing")
            ok = False
    return ok


def fit(xs, ys):
    n = len(xs)
    mx, my = sum(xs) / n, sum(ys) / n
    den = sum((x - mx) ** 2 for x in xs)
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den if den else 0.0


if __name__ == "__main__":
    main()
