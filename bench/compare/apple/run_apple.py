#!/usr/bin/env python3
"""Run the benchmark's apps on macOS, on an iPhone or iPad, or on the iOS Simulator, and collect
what their probe measures: the Apple counterpart of ../run.py. Python 3.8+, standard library
only. README.md says how to build each app.

    python3 -I bench/compare/apple/run_apple.py macos                       # every mode, 5 runs
    python3 -I bench/compare/apple/run_apple.py macos --only uni,swiftui --modes list,chat
    python3 -I bench/compare/apple/run_apple.py ios --target device         # the connected iPhone
    python3 -I bench/compare/apple/run_apple.py ios --target simulator --device "iPhone 17 Pro"
    python3 -I bench/compare/apple/run_apple.py macos --only hot_reload     # save-to-frame times
    python3 -I bench/compare/apple/run_apple.py ios --only uni,uikit,balls --clips

Each app is told its mode (BENCH_MODE, and the argument --bench-mode) and runs the mode's
script itself (probe/bench_probe.h): it prints lines `BENCH key=value`, the last `BENCH
done=1`. Times are the reference's: from the kernel's start of the process (p_starttime) to the
first frame shown, from a trigger to the frame showing its result; memory is the process's
physical footprint read by itself; a scroll's frames come from the display (display link, or a
Metal drawable's presentation, or Flutter's FrameTiming).

  modes     list (first_frame_ms, footprint, list_scroll: 4 flings at 24,000 pt/s), list_open,
            chat (10,000 messages; chat_scroll toward the top at 20,000 pt/s), chat_replay,
            grid (grid_first, restyle, insert), doc (a 2.4 MB document: doc_open), balls
            (balls_max_n at 57 fps or more); and hot_reload, by --only (below).
  target    macOS: the app's executable is started directly; its standard output is read.
            iOS device (preferred): `xcrun devicectl device process launch --console`.
            iOS Simulator (fallback, labelled so in the results): `xcrun simctl launch
            --console-pty`. The Simulator is a Mac process drawing with the Mac's GPU: its
            times and frame rates are not an iPhone's.
  launch    relaunch (default): one warm-up launch of each app, then the measured runs. --cold:
            on macOS, `sudo -n purge` before every launch (if sudo needs no password); on iOS
            there is no way to empty the caches from here: reboot the device, then run with
            --cold --runs 1 (README.md).
  order     --order fwd | rev | alternate (default): the apps' order in each round.
  clips     --clips: a video of each app's first measured run of each mode (macOS:
            screencapture -v; Simulator: simctl io recordVideo; device: not possible from
            here, use QuickTime's movie recording) in ../out/clips/.
  hot       --only hot_reload [entries]: each app with a `hot` entry is started in its dev
            mode; its source's HOT_LABEL line is rewritten (alternating), written and fsynced,
            and the time from then to the app's `BENCH hot_frame_ns=` (the first frame showing
            the new label, on the realtime clock) is taken: 2 warm-ups, then the median of 20.
            Uni also reports its phases (watch, check, compile, swap, present).

Results go to ../out/apple-results.json, merged by (platform, target, name) with what is
there; the older fields (launch_ms, footprint_mb, ...) are kept and filled from the list mode.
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
CLIPS = os.path.join(OUT, "clips")
PIXELWATCH = os.path.join(HERE, "pixelwatch")
MODES = ["list", "list_open", "chat", "chat_replay", "grid", "doc", "balls"]
# How long a mode's script may take, after the first frame, in seconds.
MODE_SECONDS = {"list": 30, "list_open": 15, "chat": 45, "chat_replay": 20, "grid": 15, "doc": 30, "balls": 300,
                "hot": 600}
LAUNCH_SECONDS = 60
HOT_WARMUPS, HOT_EDITS = 2, 20
BENCH_RE = re.compile(r"BENCH ([A-Za-z0-9_]+)=(\S+)")


def now_ns():
    """The clock pixelwatch prints: mach_absolute_time in nanoseconds."""
    return time.clock_gettime_ns(getattr(time, "CLOCK_UPTIME_RAW", time.CLOCK_MONOTONIC))


def run(cmd, **kw):
    """A command's standard output, or "" if it failed."""
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, errors="replace", timeout=120, **kw)
        return r.stdout if r.returncode == 0 else ""
    except (OSError, subprocess.TimeoutExpired):
        return ""


def median(xs, d=2):
    xs = [x for x in xs if x is not None]
    return round(statistics.median(xs), d) if xs else None


def number(s):
    """A BENCH value: an int (exactly, for nanosecond times), a float, or the text."""
    try:
        return int(s)
    except ValueError:
        pass
    try:
        return float(s)
    except ValueError:
        return s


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
    """WebKit's XPC services: a WKWebView's run as children of launchd, not of the app."""
    return {pid for pid, (_, _, comm) in ps_table().items() if "com.apple.WebKit" in comm}


UNITS = {"B": 1 / 2**20, "KB": 1 / 1024, "K": 1 / 1024, "MB": 1, "M": 1, "GB": 1024, "G": 1024}


def footprint_mb(pid):
    """A process's physical footprint in MiB, from outside (for the apps without the probe)."""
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


def stop(proc, sig_first=signal.SIGTERM):
    """Ends a process started in a session of its own, and everything in its group."""
    for sig in (sig_first, signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(proc.pid, sig)
        except (ProcessLookupError, PermissionError):
            pass
        try:
            proc.wait(timeout=3)
            break
        except subprocess.TimeoutExpired:
            continue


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


# ---- reading BENCH lines -----------------------------------------------------------------

class Bench(threading.Thread):
    """Reads a stream in the background: the first lines, the BENCH values, FIRST_FRAME (the
    apps without the probe), and an event for each new BENCH key."""

    def __init__(self, stream, keep=200):
        super().__init__(daemon=True)
        self.stream, self.keep = stream, keep
        self.lines, self.values, self.order = [], {}, []
        self.first_frame_ns = None
        self.cond = threading.Condition()
        self.closed = False

    def run(self):
        for line in iter(self.stream.readline, ""):
            t = now_ns()
            with self.cond:
                if len(self.lines) < self.keep:
                    self.lines.append(line.rstrip("\r\n"))
                for k, v in BENCH_RE.findall(line):
                    self.values.setdefault(k, number(v))
                    self.order.append((k, number(v), time.time_ns()))
                if self.first_frame_ns is None and "FIRST_FRAME" in line:
                    self.first_frame_ns = t
                self.cond.notify_all()
        with self.cond:
            self.closed = True
            self.cond.notify_all()

    def wait_for(self, key, seconds, after=0):
        """The value of the first `key` line after the `after`-th BENCH line, or None."""
        deadline = time.monotonic() + seconds
        with self.cond:
            while True:
                for k, v, _ in self.order[after:]:
                    if k == key:
                        return v
                left = deadline - time.monotonic()
                if left <= 0 or self.closed:
                    return None
                self.cond.wait(min(left, 0.5))

    def wait_first_frame(self, seconds):
        deadline = time.monotonic() + seconds
        with self.cond:
            while self.first_frame_ns is None and not self.closed and time.monotonic() < deadline:
                self.cond.wait(0.5)
            return self.first_frame_ns

    def count(self):
        with self.cond:
            return len(self.order)


def log_stream(target, udid=None):
    """The unified log's BENCH lines (subsystem dev.uni.bench): the probe writes every line there
    too, for apps whose standard output a dev tool keeps (flutter run, Metro, one dev)."""
    predicate = 'subsystem == "dev.uni.bench"'
    cmd = ["log", "stream", "--style", "compact", "--level", "default", "--predicate", predicate]
    if target == "simulator":
        cmd = ["xcrun", "simctl", "spawn", udid] + cmd
    p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                         text=True, errors="replace", start_new_session=True)
    b = Bench(p.stdout, keep=50)
    b.start()
    return p, b


# ---- clips -------------------------------------------------------------------------------

class Clip:
    """A screen recording of one run, stopped with SIGINT (both tools finish the file then)."""

    def __init__(self, target, udid, path, seconds):
        self.p, self.path = None, path
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if target == "macos":
            cmd = ["screencapture", "-v", "-x", "-V", str(int(seconds)), path]
        elif target == "simulator":
            cmd = ["xcrun", "simctl", "io", udid, "recordVideo", "--codec", "h264", "--force", path]
        else:
            print("   (no clip: a device's screen is recorded with QuickTime Player, File > New Movie "
                  "Recording, choosing the iPhone as the camera)", flush=True)
            return
        try:
            self.p = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL, start_new_session=True)
            time.sleep(1.0)  # the recorder starts before the app does
        except OSError as err:
            print(f"   (no clip: {err})", flush=True)

    def stop(self):
        if self.p and self.p.poll() is None:
            try:
                os.killpg(self.p.pid, signal.SIGINT)
                self.p.wait(timeout=15)
            except (ProcessLookupError, subprocess.TimeoutExpired):
                stop(self.p)
        return os.path.relpath(self.path, COMPARE) if self.p and os.path.exists(self.path) else None


# ---- targets -----------------------------------------------------------------------------

def simctl(*args, check=False):
    return subprocess.run(["xcrun", "simctl", *args], capture_output=True, text=True, check=check)


def pick_simulator(name):
    """(udid, description) of the available simulator named `name`, on the newest iOS runtime."""
    data = json.loads(simctl("list", "devices", "available", "-j", check=True).stdout)
    found = []
    for runtime, devices in data.get("devices", {}).items():
        if ".iOS-" not in runtime:
            continue
        version = tuple(int(x) for x in re.findall(r"\d+", runtime.split(".iOS-")[1]))
        for d in devices:
            if name in (d.get("name"), d.get("udid")) and d.get("isAvailable", True):
                found.append((version, d["udid"], f"{d['name']}, iOS {'.'.join(map(str, version))} (Simulator)"))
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


def pick_device(name):
    """(identifier, description) of a connected iPhone or iPad (`devicectl list devices`): the
    one named or with that identifier/UDID, else the only one."""
    path = os.path.join(OUT, ".devices.json")
    subprocess.run(["xcrun", "devicectl", "list", "devices", "--json-output", path], capture_output=True)
    try:
        with open(path) as f:
            devices = json.load(f)["result"]["devices"]
    except (OSError, KeyError, ValueError):
        sys.exit("`xcrun devicectl list devices` failed: Xcode 15 or later, and a paired device, are needed")
    usable = []
    for d in devices:
        props, hw = d.get("deviceProperties", {}), d.get("hardwareProperties", {})
        if hw.get("platform") not in ("iOS", "iPadOS", None):
            continue
        desc = (f"{props.get('name', '?')} ({hw.get('marketingName') or hw.get('productType', '?')}, "
                f"iOS {props.get('osVersionNumber', '?')})")
        ids = {d.get("identifier"), hw.get("udid"), props.get("name")}
        usable.append((d.get("identifier"), desc, ids, d.get("connectionProperties", {}).get("tunnelState")))
    if name:
        usable = [u for u in usable if name in u[2]]
    if len(usable) != 1:
        listed = "; ".join(f"{u[1]} [{u[3]}]" for u in usable) or "none"
        sys.exit(f"pick one device with --device NAME|UDID (devices: {listed})")
    return usable[0][0], usable[0][1]


def purge():
    """Empties the file cache (macOS cold launch): True if it could."""
    return subprocess.run(["sudo", "-n", "purge"], capture_output=True).returncode == 0


# ---- entries -----------------------------------------------------------------------------

class Entry:
    def __init__(self, platform, target, name, entry):
        self.platform, self.target, self.name, self.entry = platform, target, name, entry
        self.cwd = os.path.join(COMPARE, entry["dir"])
        self.probe = entry.get("probe", False)
        self.app = None
        self.runs = {}      # mode -> [ {key: value} per run ]
        self.clips = {}     # mode -> clip path
        self.old = {"visible": [], "first_frame": [], "footprint": [], "rss": [], "nprocs": 0}
        self.error = None
        self.hot = None

    def app_glob(self):
        return self.entry["app_device"] if self.target == "device" else self.entry["app"]

    def build_cmd(self):
        return self.entry.get("build_device") if self.target == "device" else self.entry.get("build")

    def find_app(self):
        if self.target == "device" and "app_device" not in self.entry:
            raise RuntimeError("no device build in entries.json")
        apps = sorted(glob.glob(os.path.join(self.cwd, self.app_glob())))
        if not apps:
            raise RuntimeError(f"{self.app_glob()} is not built in {self.cwd} (run with --build, or README.md)")
        self.app = apps[-1]
        self.read_plist()

    def read_plist(self):
        info = os.path.join(self.app, "Contents", "Info.plist") if self.platform == "macos" \
            else os.path.join(self.app, "Info.plist")
        with open(info, "rb") as f:
            plist = plistlib.load(f)
        self.exe_name = plist["CFBundleExecutable"]
        self.bundle_id = plist["CFBundleIdentifier"]
        self.exe = os.path.join(self.app, "Contents", "MacOS", self.exe_name) if self.platform == "macos" \
            else os.path.join(self.app, self.exe_name)

    def env(self, mode):
        e = {"BENCH_MODE": mode, "UNI_UI_FIRST_FRAME": "1"}
        e.update(self.entry.get("env_by_mode", {}).get(mode, {}))
        return e


# ---- one launch --------------------------------------------------------------------------

def launch(e, mode, ctx, clip=None):
    """Runs `mode` once: the BENCH values it printed, with first_frame_ms."""
    env = e.env(mode)
    args = ["--bench-mode", mode]
    if ctx.target == "macos":
        cmd = [e.exe, "-ApplePersistenceIgnoreState", "YES"] + args
        full_env = {**os.environ, **env}
    elif ctx.target == "simulator":
        cmd = ["xcrun", "simctl", "launch", "--console-pty", "--terminate-running-process", ctx.udid, e.bundle_id] + args
        full_env = {**os.environ, **{"SIMCTL_CHILD_" + k: v for k, v in env.items()}}
    else:
        cmd = ["xcrun", "devicectl", "device", "process", "launch", "--device", ctx.udid, "--console",
               "--terminate-existing", "--environment-variables", json.dumps(env), e.bundle_id] + args
        full_env = dict(os.environ)
    rec = Clip(ctx.target, ctx.udid, clip, MODE_SECONDS[mode] + 10) if clip else None
    if ctx.cold and ctx.target == "macos" and not purge():
        print("   (sudo -n purge failed: this launch is not cold)", flush=True)
    proc = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            text=True, errors="replace", start_new_session=True, env=full_env)
    try:
        out = Bench(proc.stdout)
        out.start()
        if out.wait_for("first_frame_ms", LAUNCH_SECONDS) is None:
            raise RuntimeError(f"no BENCH first_frame_ms (exit {proc.poll()}; output: {out.lines[:8]})")
        if out.wait_for("done", MODE_SECONDS[mode]) is None:
            raise RuntimeError(f"no BENCH done=1 within {MODE_SECONDS[mode]} s (got {sorted(out.values)})")
        time.sleep(0.3)
        with out.cond:
            values = dict(out.values)
        return values, (rec.stop() if rec else None)
    finally:
        if rec and rec.p and rec.p.poll() is None:
            rec.stop()
        if ctx.target == "simulator":
            simctl("terminate", ctx.udid, e.bundle_id)
        stop(proc, signal.SIGINT)


def old_launch(e, ctx, shot=None):
    """An app without the probe (macOS list only): exec to its window's pixels (pixelwatch), or
    to its FIRST_FRAME line; footprint from outside, summed over its processes."""
    watch = Watch(["--pid", "-"] + e.entry.get("watch", [])) if ctx.screen else None
    before = webkit_pids()
    t0 = now_ns()
    proc = subprocess.Popen([e.exe] + e.entry.get("args", ["-ApplePersistenceIgnoreState", "YES"]), cwd=e.cwd,
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            text=True, errors="replace", start_new_session=True, env={**os.environ, "UNI_UI_FIRST_FRAME": "1"})
    try:
        out = Bench(proc.stdout)
        out.start()
        seen = window = None
        if watch:
            watch.give_pid(proc.pid)
            seen, window = watch.seen()
            if seen is None:
                raise RuntimeError(f"its window never showed the rows (exit {proc.poll()})")
        elif out.wait_first_frame(LAUNCH_SECONDS) is None:
            raise RuntimeError(f"no FIRST_FRAME (exit {proc.poll()}, output: {out.lines[:5]})")
        time.sleep(1.0)
        pids = tree(proc.pid) + sorted(webkit_pids() - before)
        sizes = [footprint_mb(p) for p in pids]
        if shot and window:
            subprocess.run(["screencapture", "-x", "-o", f"-l{window}", shot], check=False)
        ms = lambda t: None if t is None else (t - t0) / 1e6
        return ms(seen), ms(out.first_frame_ns), sum(s for s in sizes if s), rss_mb(pids), len(pids)
    finally:
        if watch:
            watch.close()
        stop(proc)


class Watch:
    """A pixelwatch process: READY once it watches, then SEEN <ns> <window> or TIMEOUT."""

    def __init__(self, args):
        self.p = subprocess.Popen([PIXELWATCH, "--timeout", str(LAUNCH_SECONDS)] + args, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, text=True)
        line = self.p.stdout.readline().strip()
        if line != "READY":
            self.close()
            raise RuntimeError(f"pixelwatch did not start ({line or 'no output'})")

    def give_pid(self, pid):
        self.p.stdin.write(f"{pid}\n")
        self.p.stdin.flush()

    def seen(self):
        words = self.p.stdout.readline().split()
        self.p.wait()
        if len(words) >= 3 and words[0] == "SEEN":
            return int(words[1]), int(words[2])
        return None, None

    def close(self):
        if self.p.poll() is None:
            self.p.kill()
            self.p.wait()


def ensure_pixelwatch():
    src = PIXELWATCH + ".swift"
    if not os.path.exists(PIXELWATCH) or os.path.getmtime(PIXELWATCH) < os.path.getmtime(src):
        print("== building pixelwatch", flush=True)
        subprocess.run(["xcrun", "swiftc", "-O", "-o", PIXELWATCH, src], check=True)
    return subprocess.run([PIXELWATCH, "--check"]).returncode == 0


# ---- the runs ----------------------------------------------------------------------------

class Ctx:
    def __init__(self, args, target, udid, device):
        self.target, self.udid, self.device = target, udid, device
        self.cold, self.clips, self.screen = args.cold, args.clips, False


def rounds(entries, order, i):
    if order == "rev" or (order == "alternate" and i % 2 == 1):
        return list(reversed(entries))
    return list(entries)


def run_modes(entries, modes, runs, ctx, order, pause, shots):
    """A warm-up launch of each app (unless --cold), then each mode's measured runs round-robin."""
    live = [e for e in entries if not e.error]
    if not ctx.cold:
        for e in live:
            print(f"== {e.name}: {os.path.relpath(e.app, COMPARE)}; warm-up", flush=True)
            try:
                if e.probe:
                    launch(e, "list", ctx)
                else:
                    old_launch(e, ctx)
            except Exception as err:  # go on with the others
                e.error = str(err)
                print(f"   {e.name} failed: {err}", flush=True)
            time.sleep(pause)
    for mode in modes:
        for i in range(runs):
            print(f"== {mode}: run {i + 1}/{runs}", flush=True)
            for e in rounds(live, order, i):
                if e.error or (not e.probe and mode != "list"):
                    continue
                try:
                    if e.probe:
                        clip = os.path.join(CLIPS, f"{e.platform}-{ctx.target}-{e.name}-{mode}.mov") \
                            if ctx.clips and i == 0 else None
                        values, clip_path = launch(e, mode, ctx, clip)
                        e.runs.setdefault(mode, []).append(values)
                        if clip_path:
                            e.clips[mode] = clip_path
                        print(f"   {e.name:9} {summary(mode, values)}", flush=True)
                    else:
                        v, ff, fp, r, n = old_launch(e, ctx, shots.get(e.name) if i == 0 else None)
                        o = e.old
                        if v is not None:
                            o["visible"].append(round(v, 1))
                        if ff is not None:
                            o["first_frame"].append(round(ff, 1))
                        o["footprint"].append(fp)
                        o["rss"].append(r)
                        o["nprocs"] = max(o["nprocs"], n)
                        print(f"   {e.name:9} {v if v is not None else ff:8.1f} ms  {fp:7.1f} MB", flush=True)
                except Exception as err:
                    print(f"   {e.name} {mode} failed: {err}", flush=True)
                    e.runs.setdefault(mode, []).append({"error": str(err)})
                time.sleep(pause)


SUMMARY_KEYS = {
    "list": ["first_frame_ms", "footprint_mb", "list_scroll_fps", "list_scroll_p95_ms"],
    "list_open": ["list_open_ms", "footprint_mb"],
    "chat": ["first_frame_ms", "footprint_mb", "chat_scroll_fps", "chat_scroll_p95_ms", "chat_scroll_reached_top"],
    "chat_replay": ["chat_replay_fps", "chat_replay_p95_ms", "chat_replay_appended"],
    "grid": ["grid_first_ms", "restyle_ms", "insert_ms"],
    "doc": ["doc_open_ms", "footprint_mb"],
    "balls": ["balls_max_n", "footprint_mb"],
}


def summary(mode, values):
    return "  ".join(f"{k}={values[k]}" for k in SUMMARY_KEYS.get(mode, []) if k in values)


def mode_result(runs):
    """Per key, the median of the runs (numbers) or the first value (text); and the runs."""
    ok = [r for r in runs if "error" not in r]
    keys = []
    for r in ok:
        keys += [k for k in r if k not in keys and k != "done"]
    med = {}
    for k in keys:
        vals = [r[k] for r in ok if k in r]
        nums = [v for v in vals if isinstance(v, (int, float))]
        med[k] = median(nums) if len(nums) == len(vals) else vals[0]
    return {"median": med, "runs": runs, "errors": len(runs) - len(ok)}


def result(e, ctx, shots, launch_kind, order):
    version = "?"
    if "version_cmd" in e.entry:
        version = run(e.entry["version_cmd"], shell=True, cwd=e.cwd).strip() or "?"
    r = {
        "name": e.name,
        "platform": e.platform,
        "target": ctx.target,
        "device": ctx.device,
        "version": version,
        "launch_kind": launch_kind,
        "order": order,
        "probe": e.probe,
        "size_mb": round(disk_bytes(e.app) / 1e6, 3) if e.app else None,
        "du_mb": du_mb(e.app) if e.app else None,
        "app": os.path.relpath(e.app, COMPARE) if e.app else None,
        "notes": e.entry.get("notes", ""),
    }
    if ctx.target == "simulator":
        r["notes"] = "SIMULATOR (a Mac process; not an iPhone's times). " + r["notes"]
    if e.probe:
        r["modes"] = {m: mode_result(runs) for m, runs in e.runs.items()}
        r["clips"] = e.clips or None
        fill_flat(r)
    else:
        o = e.old
        times = o["visible"] if ctx.screen else o["first_frame"]
        r.update({
            "mode": "window", "method": "screen" if ctx.screen else "log", "launch_ms": times,
            "launch_median_ms": median(times, 1), "visible_ms": o["visible"] or None,
            "visible_median_ms": median(o["visible"], 1), "first_frame_ms": o["first_frame"] or None,
            "first_frame_median_ms": median(o["first_frame"], 1), "footprint_mb": median(o["footprint"], 1),
            "rss_mb": median(o["rss"], 1), "pss_mb": None, "processes": o["nprocs"],
            "screenshot": os.path.relpath(shots[e.name], COMPARE) if shots.get(e.name) and os.path.exists(shots[e.name]) else None,
        })
    return r


def fill_flat(r):
    """The older fields (launch_ms, footprint_mb, ...) from the list mode, and the headline
    numbers of every mode, flat, from r["modes"]."""
    lst = r["modes"].get("list", {})
    ff = [x["first_frame_ms"] for x in lst.get("runs", []) if "first_frame_ms" in x]
    fp = [x["footprint_mb"] for x in lst.get("runs", []) if "footprint_mb" in x]
    r.update({
        "mode": "window", "method": "probe", "launch_ms": ff, "launch_median_ms": median(ff, 1),
        "visible_ms": None, "visible_median_ms": None, "first_frame_ms": ff or None,
        "first_frame_median_ms": median(ff, 1), "footprint_mb": median(fp, 1), "rss_mb": None,
        "pss_mb": None, "processes": 1,
    })
    for mode, keys in SUMMARY_KEYS.items():
        med = r["modes"].get(mode, {}).get("median", {})
        for k in keys:
            if k in med and k not in ("footprint_mb", "first_frame_ms"):
                r[k] = med[k]
        if "footprint_mb" in med:
            r[f"{mode}_footprint_mb"] = med["footprint_mb"]


# ---- hot reload --------------------------------------------------------------------------

HOT_RE = re.compile(r"^(.*?)(['\"])hot \d+(['\"])(.*HOT_LABEL.*)$", re.M)


def write_synced(path, text):
    with open(path, "w") as f:
        f.write(text)
        f.flush()
        os.fsync(f.fileno())
    return time.time_ns()


def hot_reload(e, ctx):
    """The hot-reload run of one app: a dict for its result."""
    h = e.entry.get("hot")
    if not h:
        return {"hot_reload_ms": None, "hot_reload_method": "n/a", "hot_reload_na": e.entry.get("hot_na", "no hot reload")}
    cwd = os.path.join(COMPARE, h["dir"]) if "dir" in h else e.cwd
    src = os.path.join(cwd, h["file"])
    with open(src) as f:
        original = f.read()
    if not HOT_RE.search(original):
        raise RuntimeError(f"no HOT_LABEL line in {src}")
    override = h.get("override")
    override_path = os.path.join(cwd, override["file"]) if override else None
    override_original = None
    procs = []
    target = "macos" if e.platform == "macos" else "simulator"
    env = {**os.environ, **h.get("env", {}), "BENCH_UDID": ctx.udid or ""}
    if target == "simulator":
        env["SIMCTL_CHILD_BENCH_MODE"] = "hot"
    try:
        if override:
            with open(override_path) as f:
                override_original = f.read()
            if override["from"] not in override_original and override["to"] not in override_original:
                raise RuntimeError(f"{override['from']!r} is not in {override_path}")
            write_synced(override_path, override_original.replace(override["from"], override["to"]))
        if h.get("build"):
            print(f"   building {e.name}'s dev app: {h['build']}", flush=True)
            subprocess.run(h["build"], shell=True, check=True, cwd=cwd)
        logs = None
        if h.get("log", "stdout") != "stdout":
            lp, logs = log_stream(target, ctx.udid)
            procs.append(lp)
        server = subprocess.Popen(h["server"], shell=True, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT, text=True, errors="replace", start_new_session=True, env=env)
        procs.append(server)
        out = Bench(server.stdout, keep=400)
        out.start()
        if h.get("launch") == "simulator":
            time.sleep(5)  # the dev server listens
            app = sorted(glob.glob(os.path.join(cwd, h["app_hot"])))
            if not app:
                raise RuntimeError(f"{h['app_hot']} is not built")
            simctl("install", ctx.udid, app[-1], check=True)
            with open(os.path.join(app[-1], "Info.plist"), "rb") as f:
                bundle = plistlib.load(f)["CFBundleIdentifier"]
            launcher = subprocess.Popen(["xcrun", "simctl", "launch", "--terminate-running-process", ctx.udid, bundle,
                                         "--bench-mode", "hot"], env=env, stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL, start_new_session=True)
            procs.append(launcher)
        if h.get("trigger_start"):
            time.sleep(5)
            server.stdin.write(h["trigger_start"])
            server.stdin.flush()
        source = logs or out
        print(f"   waiting for {e.name}'s dev build to show its first frame", flush=True)
        if source.wait_for("first_frame_ms", MODE_SECONDS["hot"]) is None:
            raise RuntimeError(f"the dev app never showed its first frame (server output: {out.lines[-12:]})")
        time.sleep(3)
        times, phases = [], []
        for k in range(HOT_WARMUPS + HOT_EDITS):
            label = f"hot {1 + k % 2}"
            text = HOT_RE.sub(lambda m: f"{m.group(1)}{m.group(2)}{label}{m.group(3)}{m.group(4)}", original, count=1)
            n_logs, n_out = source.count(), out.count()
            t_write = write_synced(src, text)
            if h.get("trigger"):
                server.stdin.write(h["trigger"])
                server.stdin.flush()
            frame = source.wait_for("hot_frame_ns", 30, after=n_logs if source is logs else n_out)
            if frame is None:
                print(f"   edit {k + 1}: no hot_frame_ns within 30 s", flush=True)
                continue
            ms = (int(frame) - t_write) / 1e6
            ph = uni_phases(out, n_out, t_write, int(frame)) if e.name == "uni" else {}
            if k >= HOT_WARMUPS:
                times.append(round(ms, 2))
                if ph:
                    phases.append(ph)
            print(f"   edit {k + 1}{' (warm-up)' if k < HOT_WARMUPS else ''}: {ms:.1f} ms"
                  + (f"  {ph}" if ph else ""), flush=True)
            time.sleep(1.0)
        res = {
            "hot_reload_ms": median(times),
            "hot_reload_runs_ms": times,
            "hot_reload_method": h.get("method", "hot reload"),
            "hot_reload_target": "macos" if target == "macos" else "ios-simulator (SIMULATOR)",
        }
        if phases:
            res["hot_reload_phases_ms"] = {k: median([p[k] for p in phases if k in p]) for k in phases[0]}
        return res
    finally:
        with open(src, "w") as f:
            f.write(original)
        if override_original is not None:
            with open(override_path, "w") as f:
                f.write(override_original)
        for p in reversed(procs):
            stop(p, signal.SIGINT)


def uni_phases(out, after, t_write, frame_ns):
    """Uni's phases of one edit (uni dev, UNI_DEV_PHASES=1): watch (write to seen), settle,
    check (load and type-check), compile, swap, present (loaded to the frame)."""
    with out.cond:
        got = {k: v for k, v, _ in out.order[after:]}
    if "dev_seen_ns" not in got:
        return {}
    ph = {"watch": (int(got["dev_seen_ns"]) - t_write) / 1e6}
    for k in ("settle", "load", "check", "compile", "swap"):
        if f"dev_{k}_ms" in got:
            ph[k] = got[f"dev_{k}_ms"]
    if "dev_loaded_ns" in got:
        ph["present"] = (frame_ns - int(got["dev_loaded_ns"])) / 1e6
    return {k: round(v, 2) for k, v in ph.items()}


# ---- output ------------------------------------------------------------------------------

def machine(ctx):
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
        "target": ctx.target,
    }
    if ctx.target != "macos":
        m["device"] = ctx.device
    return m


def table(results):
    head = ["target", "name", "first ms", "MB", "list fps", "p95", "chat fps", "open", "grid", "restyle", "insert",
            "doc", "balls", "hot ms"]
    num = lambda v, f="{:.0f}": "-" if v is None or isinstance(v, str) else f.format(v)
    rows = []
    for r in results:
        rows.append([f"{r['platform']}/{r.get('target', '?')}", r["name"], num(r.get("launch_median_ms")),
                     num(r.get("footprint_mb"), "{:.1f}"), num(r.get("list_scroll_fps")),
                     num(r.get("list_scroll_p95_ms"), "{:.1f}"), num(r.get("chat_scroll_fps")),
                     num(r.get("list_open_ms")), num(r.get("grid_first_ms")), num(r.get("restyle_ms")),
                     num(r.get("insert_ms")), num(r.get("doc_open_ms")), num(r.get("balls_max_n")),
                     num(r.get("hot_reload_ms"), "{:.1f}") if r.get("hot_reload_method") != "n/a" else "n/a"])
    widths = [max(len(x[i]) for x in rows + [head]) for i in range(len(head))]
    line = lambda xs: "  ".join(x.ljust(w) if i < 2 else x.rjust(w) for i, (x, w) in enumerate(zip(xs, widths))).rstrip()
    return "\n".join([line(head), line(["-" * w for w in widths])] + [line(r) for r in rows])


def save(results, ctx, mach):
    path = os.path.join(OUT, "apple-results.json")
    doc = {"machines": {}, "results": []}
    if os.path.exists(path):
        with open(path) as f:
            doc = json.load(f)
    doc.setdefault("machines", {})[f"{'macos' if ctx.target == 'macos' else 'ios'}/{ctx.target}"] = mach
    doc["method"] = ("Each app runs its mode's script and measures itself with the shared probe (probe/): "
                     "first_frame_ms from the kernel's process start (p_starttime) to the first frame shown "
                     "(the display-link tick after the commit, or the Metal drawable's presentation); "
                     "footprint_mb is TASK_VM_INFO phys_footprint; scroll stats over the display's frames. "
                     "hot_reload_ms: from writing and fsyncing the source to the first frame showing the "
                     "change (median of 20 alternating edits after 2 warm-ups). Simulator results are labelled.")
    key = lambda r: (r["platform"], r.get("target") or ("macos" if r["platform"] == "macos" else "simulator"), r["name"])
    kept = {key(r): r for r in doc.get("results", [])}
    for r in results:
        old = kept.get(key(r), {})
        # A run adds to an app's earlier result: the modes it ran replace theirs, the others
        # (and a hot-reload result) stay.
        merged = {**old, **r}
        if "modes" in old and "modes" in r:
            merged["modes"] = {**old["modes"], **r["modes"]}
            merged["clips"] = {**(old.get("clips") or {}), **(r.get("clips") or {})} or None
            fill_flat(merged)
        kept[key(r)] = merged
    doc["results"] = sorted(kept.values(), key=lambda r: key(r))
    with open(path, "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    return path, doc


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("platform", choices=["macos", "ios"])
    ap.add_argument("--target", choices=["device", "simulator"], default="device",
                    help="iOS: a connected iPhone or iPad (default), or the Simulator (labelled so)")
    ap.add_argument("--device", help="iOS: the device's or simulator's name or UDID (simulator default: iPhone 17 Pro)")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--modes", help=f"comma-separated, of {','.join(MODES)} (default: all)")
    ap.add_argument("--only", help="comma-separated entry names and/or modes, or hot_reload (also runs entries "
                                   "that are not enabled)")
    ap.add_argument("--config", default=os.path.join(HERE, "entries.json"))
    ap.add_argument("--build", action="store_true", help="run each entry's build command first")
    ap.add_argument("--cold", action="store_true", help="no warm-up; macOS: sudo -n purge before each launch")
    ap.add_argument("--order", choices=["fwd", "rev", "alternate"], default="alternate")
    ap.add_argument("--clips", action="store_true", help="record each app's first run of each mode")
    ap.add_argument("--screen", action="store_true", help="macOS, apps without the probe: time by window pixels")
    ap.add_argument("--no-screenshots", action="store_true")
    args = ap.parse_args()
    if sys.platform != "darwin":
        sys.exit("run_apple.py runs on a Mac")

    with open(args.config) as f:
        all_entries = json.load(f)[args.platform]
    only = args.only.split(",") if args.only else []
    hot = "hot_reload" in only
    names = [n for n in only if n in all_entries]
    modes = [m for m in only if m in MODES]
    for n in only:
        if n not in all_entries and n not in MODES and n != "hot_reload":
            sys.exit(f"{n!r} is neither a {args.platform} entry of {args.config}, a mode, nor hot_reload")
    if args.modes:
        modes = args.modes.split(",")
    if not names:
        names = [n for n, v in all_entries.items() if v.get("enabled", True)]
    if not modes and not hot:
        modes = list(MODES)
    target = "macos" if args.platform == "macos" else args.target
    os.makedirs(OUT, exist_ok=True)

    udid = device = None
    if target == "simulator" or (hot and args.platform == "ios"):
        udid, device = pick_simulator(args.device or "iPhone 17 Pro")
        print(f"== booting {device} ({udid})", flush=True)
        boot(udid)
    if target == "device" and modes:
        udid, device = pick_device(args.device)
        print(f"== device: {device} ({udid})", flush=True)
    ctx = Ctx(args, target, udid, device)
    entries = [Entry(args.platform, target, n, all_entries[n]) for n in names]

    if args.build:
        for e in entries:
            cmd = e.build_cmd()
            if not cmd:
                e.error = "no build command for this target"
                continue
            print(f"== build {e.name}: {cmd}", flush=True)
            if subprocess.run(cmd, shell=True, cwd=e.cwd).returncode != 0:
                e.error = "its build failed"
                print(f"   {e.name}: build failed", flush=True)
    results = []
    mach = machine(ctx)
    if modes:
        for e in entries:
            if e.error:
                continue
            try:
                e.find_app()
            except Exception as err:
                e.error = str(err)
                print(f"   {e.name}: {err}", flush=True)
        if any(not e.probe for e in entries) and target == "macos":
            ctx.screen = args.screen and ensure_pixelwatch()
        if target == "simulator":
            for e in entries:
                if not e.error:
                    simctl("uninstall", udid, e.bundle_id)
                    simctl("install", udid, e.app, check=True)
        elif target == "device":
            for e in entries:
                if not e.error:
                    print(f"== installing {e.name} on the device", flush=True)
                    r = subprocess.run(["xcrun", "devicectl", "device", "install", "app", "--device", udid, e.app],
                                       capture_output=True, text=True)
                    if r.returncode != 0:
                        e.error = "install failed: " + (r.stderr or r.stdout).strip()[-300:]
                        print(f"   {e.name}: {e.error}", flush=True)
        shots = {} if args.no_screenshots else {e.name: os.path.join(OUT, f"{args.platform}-{e.name}.png") for e in entries}
        run_modes(entries, modes, args.runs, ctx, args.order, 2.0 if target != "macos" else 1.0, shots)
        launch_kind = "cold" if args.cold else "relaunch"
        results += [result(e, ctx, shots, launch_kind, args.order) for e in entries if e.app]
        for e in entries:
            if e.error:
                print(f"   {e.name}: {e.error}", flush=True)
    if hot:
        hot_ctx = Ctx(args, "macos" if args.platform == "macos" else "simulator", udid, device)
        for e in entries:
            print(f"== hot reload: {e.name}", flush=True)
            try:
                h = hot_reload(e, hot_ctx)
            except Exception as err:
                print(f"   {e.name} hot reload failed: {err}", flush=True)
                h = {"hot_reload_ms": None, "hot_reload_method": "failed", "hot_reload_error": str(err)}
            print(f"   {e.name}: hot_reload_ms={h.get('hot_reload_ms')} ({h.get('hot_reload_method')})", flush=True)
            results.append({"name": e.name, "platform": args.platform, "target": hot_ctx.target, **h})
    mach["loadavg_after"] = round(os.getloadavg()[0], 2)
    path, doc = save(results, ctx, mach)
    print()
    print(table([r for r in doc["results"] if r["platform"] == args.platform]))
    print(f"\nwrote {os.path.relpath(path)}")


if __name__ == "__main__":
    main()
