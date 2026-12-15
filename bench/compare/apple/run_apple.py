#!/usr/bin/env python3
"""Launch the same 10,000-row list app in each toolkit on macOS, or on the iOS Simulator, and
measure it: the Apple counterpart of ../run.py. Python 3.8+, standard library only.

    python3 -I bench/compare/apple/run_apple.py macos                    # every macOS entry, 10 runs
    python3 -I bench/compare/apple/run_apple.py macos --only uni,swiftui --runs 5
    python3 -I bench/compare/apple/run_apple.py macos --build            # build each entry first
    python3 -I bench/compare/apple/run_apple.py ios --device "iPhone 16"
    python3 -I bench/compare/apple/run_apple.py ios --screen --only uni,swiftui,uikit,rn

macOS: each app's executable (inside its .app) is started directly, and pixelwatch (a small
Swift program, built here on first use) watches its window until the list's rows are drawn:
launch_ms is exec to those pixels. One second later the physical footprint (`footprint`, or
`vmmap -summary`) of the app's processes is summed: its process tree, plus the WebKit
processes that appeared while it ran (WKWebView's are not its children). The first measured
run also takes a screenshot of the window (screencapture -l).

iOS: the app is installed on a booted simulator and launched with `xcrun simctl launch
--console-pty --terminate-running-process`; launch_ms is from just before that command to the
line FIRST_FRAME in the app's output. With --screen (or an entry's "signal": "screen"), the
Simulator's window is watched instead, as on macOS. Memory is the footprint of the app's
process (a Mac process: the simulator runs apps as processes of the host); the screenshot is
`xcrun simctl io <device> screenshot`.

One warm-up launch of each entry precedes the measured runs, which go round-robin. Results go
to ../out/apple-results.json (an entry that is not run keeps its earlier result there),
screenshots to ../out/<platform>-<name>.png.
"""
import argparse
import glob
import json
import os
import plistlib
import re
import signal
import statistics
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
COMPARE = os.path.dirname(HERE)
OUT = os.path.join(COMPARE, "out")
PIXELWATCH = os.path.join(HERE, "pixelwatch")
TIMEOUT = 60.0


def now_ns():
    """The clock pixelwatch prints: mach_absolute_time in nanoseconds."""
    return time.clock_gettime_ns(time.CLOCK_UPTIME_RAW)


def run(cmd, **kw):
    """A command's standard output, or "" if it failed."""
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, errors="replace", timeout=60, **kw)
        return r.stdout if r.returncode == 0 else ""
    except (OSError, subprocess.TimeoutExpired):
        return ""


# ---- processes ---------------------------------------------------------------------------

def ps_table():
    """pid -> (ppid, pgid, command path) for every process."""
    procs = {}
    for line in run(["ps", "-A", "-o", "pid=,ppid=,pgid=,comm="]).splitlines():
        parts = line.split(None, 3)
        if len(parts) == 4 and parts[0].isdigit():
            procs[int(parts[0])] = (int(parts[1]), int(parts[2]), parts[3])
    return procs


def tree(root):
    """The root, its descendants and the rest of its process group."""
    procs = ps_table()
    if root not in procs:
        return []
    kids = {}
    for pid, (ppid, _, _) in procs.items():
        kids.setdefault(ppid, []).append(pid)
    found, todo = set(), [root]
    while todo:
        p = todo.pop()
        if p not in found:
            found.add(p)
            todo.extend(kids.get(p, []))
    found |= {pid for pid, (_, g, _) in procs.items() if g == root}
    return sorted(found)


def webkit_pids():
    """WebKit's XPC services (web content, networking, GPU): a WKWebView's run as children of
    launchd, not of the app, so the harness takes the ones that appear while an app runs."""
    return {pid for pid, (_, _, comm) in ps_table().items() if "com.apple.WebKit" in comm}


UNITS = {"B": 1 / 2**20, "KB": 1 / 1024, "K": 1 / 1024, "MB": 1, "M": 1, "GB": 1024, "G": 1024}


def footprint_mb(pid):
    """The process's physical footprint in MiB (what Activity Monitor calls Memory)."""
    out = run(["footprint", "-p", str(pid)])
    m = re.search(r"Footprint:\s*([\d.]+)\s*(GB|MB|KB|B)\b", out)
    if not m:
        out = run(["vmmap", "-summary", str(pid)])
        m = re.search(r"Physical footprint:\s*([\d.]+)\s*([KMG]?B?)\b", out)
    if not m:
        return None
    return float(m.group(1)) * UNITS.get(m.group(2) or "B", 1)


def rss_mb(pids):
    if not pids:
        return 0.0
    out = run(["ps", "-o", "rss=", "-p", ",".join(map(str, pids))])
    return sum(int(x) for x in out.split() if x.isdigit()) / 1024


def stop(proc):
    """Ends a process started in a session of its own, and everything in its group."""
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(proc.pid, sig)
        except (ProcessLookupError, PermissionError):
            pass
        try:
            proc.wait(timeout=3)
            break
        except subprocess.TimeoutExpired:
            continue
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline and tree(proc.pid):
        time.sleep(0.05)


# ---- sizes -------------------------------------------------------------------------------

def disk_bytes(top):
    """Bytes of the files under top (links not followed, hard links once), as ../run.py counts."""
    seen, total = set(), 0
    for d, _, files in os.walk(top):
        for name in files:
            p = os.path.join(d, name)
            st = os.lstat(p)
            if os.path.islink(p) or (st.st_dev, st.st_ino) in seen:
                continue
            seen.add((st.st_dev, st.st_ino))
            total += st.st_size
    return total


def du_mb(top):
    out = run(["du", "-sk", top])
    return round(int(out.split()[0]) * 1024 / 1e6, 3) if out else None


# ---- watching and reading ----------------------------------------------------------------

class Watch:
    """A pixelwatch process: READY once it watches, then SEEN <ns> <window> or TIMEOUT."""

    def __init__(self, args):
        self.p = subprocess.Popen([PIXELWATCH, "--timeout", str(TIMEOUT)] + args, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True)
        line = self.p.stdout.readline().strip()
        if line != "READY":
            self.close()
            raise RuntimeError(f"pixelwatch did not start ({line or 'no output'})")

    def give_pid(self, pid):
        self.p.stdin.write(f"{pid}\n")
        self.p.stdin.flush()

    def seen(self):
        """(ns, window number) when the rows were seen, or (None, None)."""
        words = self.p.stdout.readline().split()
        self.p.wait()
        if len(words) >= 3 and words[0] == "SEEN":
            return int(words[1]), int(words[2])
        return None, None

    def close(self):
        if self.p.poll() is None:
            self.p.kill()
            self.p.wait()


class Lines(threading.Thread):
    """Reads a process's output in the background: the first lines, and when a line with
    FIRST_FRAME came (`simctl launch` prefixes nothing, Flutter on iOS may)."""

    def __init__(self, stream):
        super().__init__(daemon=True)
        self.stream, self.lines, self.first_frame_ns = stream, [], None
        self.got = threading.Event()

    def run(self):
        for line in iter(self.stream.readline, ""):
            t = now_ns()
            if len(self.lines) < 100:
                self.lines.append(line.rstrip("\r\n"))
            if self.first_frame_ns is None and "FIRST_FRAME" in line:
                self.first_frame_ns = t
                self.got.set()
        self.got.set()


def ms_since(t0, t):
    return None if t is None else (t - t0) / 1e6


# ---- macOS -------------------------------------------------------------------------------

# What every launch is given: Uni's hosts print FIRST_FRAME only when asked.
LAUNCH_ENV = {"UNI_UI_FIRST_FRAME": "1"}


def mac_launch(e, shot=None, screen=True):
    """One launch: (ms to the rows on screen, or None without `screen`, ms to FIRST_FRAME or None,
    footprint MB, RSS MB, processes)."""
    watch = Watch(["--pid", "-"] + e.entry.get("watch", [])) if screen else None
    before = webkit_pids()
    t0 = now_ns()
    proc = subprocess.Popen([e.exe] + e.entry.get("args", ["-ApplePersistenceIgnoreState", "YES"]), cwd=e.cwd,
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            text=True, errors="replace", start_new_session=True, env={**os.environ, **LAUNCH_ENV})
    try:
        out = Lines(proc.stdout)
        out.start()
        seen = window = None
        if watch:
            watch.give_pid(proc.pid)
            seen, window = watch.seen()
            if seen is None:
                raise RuntimeError(f"its window never showed the rows (exit {proc.poll()}); "
                                   f"try: {PIXELWATCH} --pid <pid> --probe --save /tmp/look.png")
        elif not out.got.wait(TIMEOUT) or out.first_frame_ns is None:
            raise RuntimeError(f"no FIRST_FRAME (exit {proc.poll()}, output: {out.lines[:5]})")
        time.sleep(1.0)
        pids = tree(proc.pid) + sorted(webkit_pids() - before)
        sizes = [footprint_mb(p) for p in pids]
        if shot and window:
            subprocess.run(["screencapture", "-x", "-o", f"-l{window}", shot], check=False)
        return (ms_since(t0, seen), ms_since(t0, out.first_frame_ns), sum(s for s in sizes if s),
                rss_mb(pids), len(pids))
    finally:
        if watch:
            watch.close()
        stop(proc)


# ---- iOS Simulator -----------------------------------------------------------------------

def simctl(*args, check=False):
    return subprocess.run(["xcrun", "simctl", *args], capture_output=True, text=True, check=check)


def pick_device(name):
    """(udid, runtime) of the available simulator named `name`, on the newest iOS runtime."""
    data = json.loads(simctl("list", "devices", "available", "-j", check=True).stdout)
    found = []
    for runtime, devices in data.get("devices", {}).items():
        if ".iOS-" not in runtime:
            continue
        version = tuple(int(x) for x in re.findall(r"\d+", runtime.split(".iOS-")[1]))
        for d in devices:
            if d.get("name") == name and d.get("isAvailable", True):
                found.append((version, d["udid"], "iOS " + ".".join(map(str, version))))
    if not found:
        names = sorted({d["name"] for r, ds in data.get("devices", {}).items() if ".iOS-" in r for d in ds})
        sys.exit(f"no available simulator named {name!r}; there are: {', '.join(names)}")
    found.sort()
    return found[-1][1], found[-1][2]


def boot(udid):
    simctl("boot", udid)  # an error if it is booted already
    simctl("bootstatus", udid, "-b", check=True)
    subprocess.run(["open", "-a", "Simulator", "--args", "-CurrentDeviceUDID", udid], check=False)
    simctl("ui", udid, "appearance", "light")
    time.sleep(3)


def ios_launch(e, udid, screen, console, shot=None):
    """One launch: (ms to the rows on screen or None, ms to FIRST_FRAME or None, footprint MB,
    RSS MB, 1)."""
    watch = Watch(["--owner", "Simulator", "--baseline"] + e.entry.get("watch", [])) if screen else None
    t0 = now_ns()
    child_env = {"SIMCTL_CHILD_" + k: v for k, v in LAUNCH_ENV.items()}
    proc = subprocess.Popen(["xcrun", "simctl", "launch", console, "--terminate-running-process", udid, e.bundle_id],
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, errors="replace", start_new_session=True, env={**os.environ, **child_env})
    try:
        out = Lines(proc.stdout)
        out.start()
        seen = None
        if watch:
            seen, _ = watch.seen()
            if seen is None:
                raise RuntimeError("the Simulator's window never showed the rows")
        elif not out.got.wait(TIMEOUT) or out.first_frame_ns is None:
            raise RuntimeError(f"no FIRST_FRAME (output: {out.lines[:5]})")
        time.sleep(1.0)
        pid = None
        for line in out.lines[:3]:  # "dev.uni.bench.swiftui: 12345"
            m = re.match(re.escape(e.bundle_id) + r":\s*(\d+)\s*$", line.strip())
            if m:
                pid = int(m.group(1))
                break
        if pid is None:  # the app's executable, inside its bundle in the simulator's container
            found = run(["pgrep", "-n", "-f", f"/{os.path.basename(e.app)}/{e.exe_name}"]).split()
            pid = int(found[0]) if found else None
        if pid is None:
            raise RuntimeError("cannot find the app's process")
        fp = footprint_mb(pid)
        if shot:
            simctl("io", udid, "screenshot", shot)
        return ms_since(t0, seen), ms_since(t0, out.first_frame_ns), fp or 0.0, rss_mb([pid]), 1
    finally:
        if watch:
            watch.close()
        simctl("terminate", udid, e.bundle_id)
        stop(proc)


# ---- entries -----------------------------------------------------------------------------

class Entry:
    def __init__(self, platform, name, entry):
        self.platform, self.name, self.entry = platform, name, entry
        self.cwd = os.path.join(COMPARE, entry["dir"])
        self.app = None
        self.visible, self.first_frame, self.footprint, self.rss = [], [], [], []
        self.nprocs, self.method, self.error = 0, None, None

    def find_app(self):
        apps = sorted(glob.glob(os.path.join(self.cwd, self.entry["app"])))
        if not apps:
            raise RuntimeError(f"{self.entry['app']} is not built in {self.cwd} (run with --build)")
        self.app = apps[-1]
        info = os.path.join(self.app, "Contents", "Info.plist") if self.platform == "macos" \
            else os.path.join(self.app, "Info.plist")
        with open(info, "rb") as f:
            plist = plistlib.load(f)
        self.exe_name = plist["CFBundleExecutable"]
        self.bundle_id = plist["CFBundleIdentifier"]
        self.exe = os.path.join(self.app, "Contents", "MacOS", self.exe_name) if self.platform == "macos" \
            else os.path.join(self.app, self.exe_name)

    def measure(self, launch, shot):
        v, ff, fp, r, n = launch(self, shot)
        if v is not None:
            self.visible.append(round(v, 1))
        if ff is not None:
            self.first_frame.append(round(ff, 1))
        self.footprint.append(fp)
        self.rss.append(r)
        self.nprocs = max(self.nprocs, n)
        shown = f"{v:8.1f} ms on screen" if v is not None else f"{ff:8.1f} ms to FIRST_FRAME"
        extra = f" (FIRST_FRAME {ff:.1f})" if v is not None and ff is not None else ""
        print(f"   {self.name:9} {shown}{extra}  {fp:7.1f} MB footprint, {n} procs", flush=True)

    def result(self, shot):
        times = self.visible if self.method == "screen" else self.first_frame
        med = lambda xs, d=1: round(statistics.median(xs), d) if xs else None
        version = "?"
        if "version_cmd" in self.entry:
            version = run(self.entry["version_cmd"], shell=True, cwd=self.cwd).strip() or "?"
        return {
            "name": self.name,
            "platform": self.platform,
            "version": version,
            "mode": "window",
            "method": self.method,
            "launch_ms": times,
            "launch_median_ms": med(times),
            "visible_ms": self.visible or None,
            "visible_median_ms": med(self.visible),
            "first_frame_ms": self.first_frame or None,
            "first_frame_median_ms": med(self.first_frame),
            "footprint_mb": med(self.footprint),
            "rss_mb": med(self.rss),
            "pss_mb": None,
            "processes": self.nprocs,
            "size_mb": round(disk_bytes(self.app) / 1e6, 3),
            "du_mb": du_mb(self.app),
            "app": os.path.relpath(self.app, COMPARE),
            "screenshot": os.path.relpath(shot, COMPARE) if shot and os.path.exists(shot) else None,
            "notes": self.entry.get("notes", ""),
        }


def run_all(entries, runs, launch, pause, shots):
    """A warm-up launch of each, then the measured runs round-robin."""
    live = []
    for e in entries:
        print(f"== {e.name}: {os.path.relpath(e.app, COMPARE)} ({e.method}); warm-up", flush=True)
        try:
            launch(e, None)
            live.append(e)
        except Exception as err:  # go on with the others
            e.error = str(err)
            print(f"   {e.name} failed: {err}", flush=True)
        time.sleep(pause)
    for i in range(runs):
        print(f"== run {i + 1}/{runs}", flush=True)
        for e in live:
            if e.error:
                continue
            try:
                e.measure(launch, shots.get(e.name) if i == 0 else None)
            except Exception as err:
                e.error = str(err)
                print(f"   {e.name} failed: {err}", flush=True)
            time.sleep(pause)
    return [e.result(shots.get(e.name)) for e in live if not e.error]


def machine(platform, device=None, runtime=None):
    sysctl = lambda k: run(["sysctl", "-n", k]).strip()
    mem = sysctl("hw.memsize")
    m = {
        "cpu": sysctl("machdep.cpu.brand_string") or "?",
        "model": sysctl("hw.model") or "?",
        "cores": os.cpu_count(),
        "memory_gb": round(int(mem) / 2**30) if mem.isdigit() else None,
        "macos": run(["sw_vers", "-productVersion"]).strip(),
        "xcode": " ".join(run(["xcodebuild", "-version"]).split()[:2]),
        "loadavg_before": round(os.getloadavg()[0], 2),
    }
    if platform == "ios":
        m["simulator"] = f"{device}, {runtime}"
    return m


def table(results):
    head = ["platform", "name", "launch ms", "min..max", "method", "FIRST_FRAME ms", "footprint MB", "procs",
            "size MB", "version"]
    num = lambda v, f="{:.1f}": "-" if v is None else f.format(v)
    rows = []
    for r in results:
        rows.append([r["platform"], r["name"], num(r["launch_median_ms"], "{:.0f}"),
                     f"{min(r['launch_ms']):.0f}..{max(r['launch_ms']):.0f}" if r["launch_ms"] else "-",
                     r.get("method") or "-", num(r.get("first_frame_median_ms"), "{:.0f}"), num(r.get("footprint_mb")),
                     str(r.get("processes", "")), num(r.get("size_mb"), "{:.2f}"), r["version"]])
    widths = [max(len(x[i]) for x in rows + [head]) for i in range(len(head))]
    text = (0, 1, 4, len(head) - 1)
    line = lambda xs: "  ".join(x.ljust(w) if i in text else x.rjust(w)
                                for i, (x, w) in enumerate(zip(xs, widths))).rstrip()
    return "\n".join([line(head), line(["-" * w for w in widths])] + [line(r) for r in rows])


def screen_recording_allowed():
    """Whether this process may see other apps' windows (CGPreflightScreenCaptureAccess)."""
    r = subprocess.run(["xcrun", "swift", "-e", "import CoreGraphics; print(CGPreflightScreenCaptureAccess())"],
                       capture_output=True, text=True)
    return r.stdout.strip().endswith("true")


def ensure_pixelwatch():
    src = PIXELWATCH + ".swift"
    if not os.path.exists(PIXELWATCH) or os.path.getmtime(PIXELWATCH) < os.path.getmtime(src):
        print("== building pixelwatch", flush=True)
        subprocess.run(["xcrun", "swiftc", "-O", "-o", PIXELWATCH, src], check=True)
    if subprocess.run([PIXELWATCH, "--check"]).returncode != 0:
        sys.exit("pixelwatch cannot see other apps' windows without the Screen Recording permission")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("platform", choices=["macos", "ios"])
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--only", help="comma-separated entry names (also runs entries that are not enabled)")
    ap.add_argument("--config", default=os.path.join(HERE, "entries.json"))
    ap.add_argument("--build", action="store_true", help="run each entry's build command first")
    ap.add_argument("--no-screenshots", action="store_true")
    ap.add_argument("--device", default="iPhone 16", help="iOS: the simulator's name")
    ap.add_argument("--screen", action="store_true", help="iOS: time every app by watching the Simulator's window")
    ap.add_argument("--log", action="store_true",
                    help="macOS: time every app by its FIRST_FRAME line instead of watching its window (taken "
                         "when this terminal may not record the screen)")
    ap.add_argument("--console", choices=["pty", "pipe"], default="pty",
                    help="iOS: how simctl relays the app's output (--console-pty or --console)")
    args = ap.parse_args()
    if sys.platform != "darwin":
        sys.exit("run_apple.py runs on a Mac")

    with open(args.config) as f:
        all_entries = json.load(f)[args.platform]
    if args.only:
        names = args.only.split(",")
        for n in names:
            if n not in all_entries:
                sys.exit(f"no {args.platform} entry {n!r} in {args.config}")
    else:
        names = [n for n, v in all_entries.items() if v.get("enabled", True)]
    entries = [Entry(args.platform, n, all_entries[n]) for n in names]
    os.makedirs(OUT, exist_ok=True)

    if args.build:
        for e in entries:
            print(f"== build {e.name}: {e.entry['build']}", flush=True)
            subprocess.run(e.entry["build"], shell=True, check=True, cwd=e.cwd)
    for e in entries:
        e.find_app()
    shots = {} if args.no_screenshots else {e.name: os.path.join(OUT, f"{args.platform}-{e.name}.png") for e in entries}

    if args.platform == "macos":
        screen = not args.log and screen_recording_allowed()
        if screen:
            ensure_pixelwatch()
        else:
            print("== timing by each app's FIRST_FRAME line: no Screen Recording permission (or --log)", flush=True)
        for e in entries:
            e.method = "screen" if screen else "log"
        mach = machine("macos")
        results = run_all(entries, args.runs, lambda e, shot: mac_launch(e, shot, screen), 1.0, shots)
    else:
        udid, runtime = pick_device(args.device)
        print(f"== booting {args.device} ({runtime}, {udid})", flush=True)
        boot(udid)
        for e in entries:
            e.method = "screen" if args.screen or e.entry.get("signal") == "screen" else "log"
        if any(e.method == "screen" for e in entries):
            ensure_pixelwatch()
        for e in entries:
            simctl("uninstall", udid, e.bundle_id)
            simctl("install", udid, e.app, check=True)
        console = "--console-pty" if args.console == "pty" else "--console"
        mach = machine("ios", args.device, runtime)
        results = run_all(entries, args.runs, lambda e, shot: ios_launch(e, udid, e.method == "screen", console, shot),
                          2.0, shots)
    mach["loadavg_after"] = round(os.getloadavg()[0], 2)

    path = os.path.join(OUT, "apple-results.json")
    doc = {"machines": {}, "results": []}
    if os.path.exists(path):
        with open(path) as f:
            doc = json.load(f)
    doc.setdefault("machines", {})[args.platform] = mach
    doc["memory"] = ("footprint_mb: median over runs of the physical footprint (footprint -p, else vmmap "
                     "-summary) summed over the app's processes 1 s after the first frame; rss_mb: the same "
                     "with RSS from ps")
    doc["launch"] = ("launch_ms: method 'screen', exec (macOS) or `simctl launch` (iOS) to the list's rows "
                     "seen in the window's pixels by pixelwatch; method 'log', to the app's FIRST_FRAME line")
    kept = {(r["platform"], r["name"]): r for r in doc.get("results", [])}
    kept.update({(r["platform"], r["name"]): r for r in results})
    order = [(p, n) for p in ("macos", "ios") for n in json.load(open(args.config)).get(p, {}) if (p, n) in kept]
    order += [k for k in kept if k not in order]
    doc["results"] = [kept[k] for k in order]
    with open(path, "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    print()
    print(table([r for r in doc["results"] if r["platform"] == args.platform]))
    print(f"\nwrote {os.path.relpath(path)}")


if __name__ == "__main__":
    main()
