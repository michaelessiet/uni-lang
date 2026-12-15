#!/usr/bin/env python3
"""The ball generator on the iOS Simulator (bench/compare/SPEC.md, measure 7), searched as
bench/compare/run.py searches on Linux: launch with BENCH_BALLS=N, let it settle a second, then
count the frames presented over 2 s; N holds 60 fps if they come at 57 a second or more. N
doubles from 500 until it fails, then the gap is halved down to 250 balls; 16,000 is always
tried. The app counts its own presented frames (UNI_UI_FPS=1, a line a second), since the
Simulator's screen cannot be watched from here.

    python3 -I run_balls.py [--device "iPhone 17 Pro"] [--app build/Balls.app] [--runs 2]
"""
import argparse, json, os, re, statistics, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
HOLD = 57.0


def simctl(*args, **kw):
    return subprocess.run(["xcrun", "simctl", *args], capture_output=True, text=True, **kw)


def device(name):
    data = json.loads(simctl("list", "devices", "available", "-j", check=True).stdout)
    found = sorted((tuple(map(int, re.findall(r"\d+", r.split(".iOS-")[1]))), d["udid"], r)
                   for r, ds in data["devices"].items() if ".iOS-" in r for d in ds if d["name"] == name)
    if not found:
        sys.exit(f"no simulator named {name!r}")
    return found[-1][1], found[-1][2].split(".")[-1]


def probe(udid, bundle, n, env_name, settle_lines=1, lines=2, timeout=20, phone=False):
    """The frames presented a second with n balls, and the worst 99th-percentile frame time. On
    a phone (`phone`), launched through devicectl, which passes the variables itself."""
    if phone:
        variables = json.dumps({env_name: str(n), "UNI_UI_FPS": "1"})
        cmd = ["xcrun", "devicectl", "device", "process", "launch", "--device", udid, "--console",
               "--terminate-existing", "--environment-variables", variables, bundle]
        env = dict(os.environ)
    else:
        cmd = ["xcrun", "simctl", "launch", "--console-pty", "--terminate-running-process", udid, bundle]
        env = dict(os.environ, **{f"SIMCTL_CHILD_{env_name}": str(n), "SIMCTL_CHILD_UNI_UI_FPS": "1"})
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env, start_new_session=True)
    seen = []
    deadline = time.monotonic() + timeout
    try:
        for line in iter(p.stdout.readline, ""):
            m = re.search(r"BENCH fps=[\d.]+ frames=(\d+) ms=([\d.]+) p99_ms=([\d.]+)", line)
            if m:
                seen.append((int(m.group(1)), float(m.group(2)), float(m.group(3))))
                if len(seen) >= settle_lines + lines:
                    break
            if time.monotonic() > deadline:
                break
    finally:
        if not phone:
            simctl("terminate", udid, bundle)
        p.kill()
        p.wait()
    kept = seen[settle_lines:settle_lines + lines]
    if not kept:
        return 0.0, None
    return round(sum(f for f, _, _ in kept) * 1000 / sum(ms for _, ms, _ in kept), 1), max(q for _, _, q in kept)


def search(udid, bundle, env_name, say, phone=False):
    probes = {}

    def ok(n):
        if n not in probes:
            probes[n] = probe(udid, bundle, n, env_name, phone=phone)
            say(f"   {n:6} balls: {probes[n][0]:5.1f} fps  p99 {probes[n][1]} ms")
        return probes[n][0] >= HOLD

    lo, hi, n = 0, None, 500
    while n <= 128000:
        if ok(n):
            lo, n = n, n * 2
        else:
            hi = n
            break
    while hi is not None and hi - lo > 250:
        mid = (lo + hi) // 2 // 250 * 250 or 250
        if mid in (lo, hi):
            break
        if ok(mid):
            lo = mid
        else:
            hi = mid
    ok(16000)
    return {"max_balls_60fps": lo, "fps_at_16000": probes[16000][0], "p99_ms_at_16000": probes[16000][1],
            "probes": sorted([k, f, q] for k, (f, q) in probes.items())}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--device", default="iPhone 17 Pro")
    ap.add_argument("--phone", help="a connected iPhone's identifier (devicectl list devices): run there, with the app "
                                    "already installed (devicectl device install app), instead of on a simulator")
    ap.add_argument("--app", default=os.path.join(HERE, "build", "Balls.app"))
    ap.add_argument("--bundle", default="dev.uni.bench.balls")
    ap.add_argument("--env", default="BENCH_BALLS", help="the variable the app takes its count from")
    ap.add_argument("--runs", type=int, default=2)
    ap.add_argument("--name", default="uni")
    ap.add_argument("--out", default=os.path.join(HERE, "out", "balls.json"))
    args = ap.parse_args()
    say = lambda s: print(s, flush=True)
    if args.phone:
        udid = args.phone
        info = subprocess.run(["xcrun", "devicectl", "device", "info", "details", "--device", udid],
                              capture_output=True, text=True).stdout
        model = re.search(r"Marketing Name: (.+)", info)
        os_version = re.search(r"osVersionNumber: (.+)", info)
        device_name = (model.group(1).strip() if model else udid) + " (device)"
        runtime = "iOS " + os_version.group(1).strip() if os_version else "iOS"
    else:
        udid, runtime = device(args.device)
        simctl("boot", udid)
        simctl("bootstatus", udid, "-b", check=True)
        simctl("install", udid, args.app, check=True)
        device_name = args.device
    say(f"== {args.name} on {device_name} ({runtime}), {args.runs} searches")
    runs = []
    for r in range(args.runs):
        say(f"-- search {r + 1}")
        runs.append(search(udid, args.bundle, args.env, say, phone=bool(args.phone)))
    result = {"name": args.name, "device": device_name, "runtime": runtime,
              "max_balls_60fps": statistics.median(x["max_balls_60fps"] for x in runs),
              "fps_at_16000": statistics.median(x["fps_at_16000"] for x in runs), "runs": runs}
    say(f"== {args.name}: holds 60 fps up to {result['max_balls_60fps']:.0f} balls; {result['fps_at_16000']} fps at 16,000")
    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    doc = json.load(open(args.out)) if os.path.exists(args.out) else {}
    doc[args.name] = result
    json.dump(doc, open(args.out, "w"), indent=2)


if __name__ == "__main__":
    main()
