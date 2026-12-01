#!/usr/bin/env python3
"""HTTP server throughput and latency: bench/load/server.uni against baselines, driven by wrk.

    python3 bench/load/http_bench.py                      # the full matrix, about 20 minutes
    python3 bench/load/http_bench.py --quick              # one short run of each case
    python3 bench/load/http_bench.py --servers uni --modes keepalive --conns 64 --routes plaintext

Each case runs `--repeat` times and the table shows the median of each column, since a
shared machine is noisy. Servers: `uni` (bench/load/server.uni, `uni build --release`),
`go` (bench/load/go, Go's net/http) when `go` is installed. Modes: `keepalive` (wrk's
connections stay open), `close` (`connection: close`, a new connection per request) and
`tls` (keep-alive over TLS, with a self-signed certificate made here).
"""
import argparse
import json
import os
import shutil
import signal
import statistics
import subprocess
import sys
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
UNI = os.environ.get("UNI", os.path.join(ROOT, "compiler", "target", "release", "uni"))

PORTS = {"uni": 18080, "go": 18081}


def build(work, servers, profile):
    os.makedirs(work, exist_ok=True)
    out = {}
    if "uni" in servers:
        exe = os.path.join(work, "server-uni")
        flag = "--profile" if profile else "--release"
        subprocess.run([UNI, "build", flag, os.path.join(HERE, "server.uni"), "-o", exe], check=True, cwd=ROOT)
        out["uni"] = exe
    if "go" in servers:
        if shutil.which("go") is None:
            print("go is not installed: no Go baseline", file=sys.stderr)
        else:
            exe = os.path.join(work, "server-go")
            subprocess.run(["go", "build", "-o", exe, "."], check=True, cwd=os.path.join(HERE, "go"))
            out["go"] = exe
    return out


def certificate(work):
    cert, key = os.path.join(work, "cert.pem"), os.path.join(work, "key.pem")
    if not os.path.exists(cert):
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "30",
                        "-subj", "/CN=localhost", "-keyout", key, "-out", cert],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return cert, key


def start(exe, port, tls):
    args = [exe, str(port)] + (list(tls) if tls else [])
    p = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    scheme = "https" if tls else "http"
    for _ in range(100):
        try:
            import ssl
            ctx = ssl.create_default_context()
            ctx.check_hostname = False
            ctx.verify_mode = ssl.CERT_NONE
            urllib.request.urlopen(f"{scheme}://127.0.0.1:{port}/plaintext", timeout=1, context=ctx).read()
            return p
        except Exception:
            time.sleep(0.1)
    p.kill()
    raise SystemExit(f"{exe} did not start")


def stop(p):
    p.send_signal(signal.SIGTERM)
    try:
        p.wait(timeout=40)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()


def wrk(url, conns, duration, route, close):
    env = dict(os.environ)
    env.pop("WRK_CLOSE", None)
    if route == "echo":
        env["WRK_METHOD"] = "POST"
        env["WRK_BODY"] = json.dumps({"id": 7, "name": "Ada", "tags": ["a", "b", "c"], "nested": {"x": 1.5, "ok": True}})
    if close:
        env["WRK_CLOSE"] = "1"
    threads = 1 if conns < 2 else 2
    cmd = ["wrk", f"-t{threads}", f"-c{conns}", f"-d{duration}s", "--timeout", "10s",
           "-s", os.path.join(HERE, "report.lua"), url]
    out = subprocess.run(cmd, capture_output=True, text=True, env=env).stdout
    for line in out.splitlines():
        if line.startswith("RESULT "):
            return {k: float(v) for k, v in (kv.split("=") for kv in line.split()[1:])}
    raise RuntimeError(f"wrk gave no result:\n{out}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--servers", default="uni,go")
    ap.add_argument("--routes", default="plaintext,echo,sleep,stream")
    ap.add_argument("--modes", default="keepalive,close,tls")
    ap.add_argument("--conns", default="1,64,1000,10000")
    ap.add_argument("--close-conns", default="1,64,1000", help="connection counts for the close mode")
    ap.add_argument("--duration", type=int, default=10)
    ap.add_argument("--repeat", type=int, default=3)
    ap.add_argument("--quick", action="store_true", help="--duration 3 --repeat 1")
    ap.add_argument("--profile", action="store_true", help="build the Uni server with --profile")
    ap.add_argument("--work", default=os.path.join(HERE, "work"))
    ap.add_argument("--json", help="also write the results here")
    a = ap.parse_args()
    if a.quick:
        a.duration, a.repeat = 3, 1
    if shutil.which("wrk") is None:
        raise SystemExit("wrk is not installed (apt-get install wrk)")
    exes = build(a.work, a.servers.split(","), a.profile)
    cert = certificate(a.work) if "tls" in a.modes else None
    results = []
    print(f"| server | mode | route | conns | req/s | p50 ms | p99 ms | p99.9 ms | errors |")
    print(f"|---|---|---|---:|---:|---:|---:|---:|---:|")
    for mode in a.modes.split(","):
        conns = a.close_conns if mode == "close" else a.conns
        for name, exe in exes.items():
            port = PORTS[name]
            p = start(exe, port, cert if mode == "tls" else None)
            try:
                scheme = "https" if mode == "tls" else "http"
                for route in a.routes.split(","):
                    for c in (int(x) for x in conns.split(",")):
                        runs = []
                        for _ in range(a.repeat):
                            runs.append(wrk(f"{scheme}://127.0.0.1:{port}/{route}", c, a.duration, route, mode == "close"))
                            if mode == "close":
                                time.sleep(2)  # let TIME_WAIT sockets clear a little
                        med = {k: statistics.median(r[k] for r in runs) for k in runs[0]}
                        row = {"server": name, "mode": mode, "route": route, "conns": c, **med}
                        results.append(row)
                        print(f"| {name} | {mode} | {route} | {c} | {med['rps']:.0f} | {med['p50']:.2f} | "
                              f"{med['p99']:.2f} | {med['p999']:.2f} | {med['errors']:.0f} |", flush=True)
            finally:
                stop(p)
    if a.json:
        with open(a.json, "w") as f:
            json.dump(results, f, indent=1)


if __name__ == "__main__":
    main()
