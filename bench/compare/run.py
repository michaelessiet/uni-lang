#!/usr/bin/env python3
"""Measure the same apps in several UI frameworks on Linux (SPEC.md, README.md).

    python3 -I bench/compare/run.py                        # every entry, every phase, 10 runs
    python3 -I bench/compare/run.py --quick                # 2 runs, to check that all works
    python3 -I bench/compare/run.py --only gtk,uni --phases launch,scroll --runs 5
    python3 -I bench/compare/run.py --build                # run each entry's build command first

Every app takes its mode from BENCH_MODE (list, chat, balls, grid, doc) and prints `BENCH
name=value` lines; the harness also watches the screen itself (pixelwait, framewatch). Phases:

  launch   relaunch (warm): exec to FIRST_FRAME (launch_ms), the app's own process start to
           first frame (first_frame_ms), the screen watched (visible_ms), memory 1 s later;
           runs alternate forward and reverse order of the entries
  cold     the same with the page cache dropped before each launch, where that is allowed
  scroll   the list scrolled by the wheel (XTest, 120 clicks/s for 5 s): frames presented,
           frame times, CPU, memory after
  chat     the 10,000-message chat: (a) s: bottom to top at 24,000 px/s; (b) c: a message
           every 16 ms for 5 s
  balls    the largest number of bouncing balls that holds 60 fps (a search over launches)
  ops      the list: i inserts 1,000 rows, t restyles; o opens it from an empty screen
  grid     o opens 1,000 cells, t restyles them, i inserts 100
  doc      o opens a 2.4 MB source file
  clips    3.5 s videos of the list and chat scrolling and the balls, into out/clips/
  build    clean release build and incremental rebuild after a one-line change
  hot      hot reload: save a file, time to the new frame (where the toolkit has one)

Results go to out/results.json; an entry or phase not run this time keeps its earlier result.
"""
import argparse
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "out")
DISPLAY = ":99"
TIMEOUT = 60.0
PIXELWAIT = os.path.join(HERE, "pixelwait")
FRAMEWATCH = os.path.join(HERE, "framewatch")
DOC = os.path.join(OUT, "doc.c")
ALL_PHASES = ["launch", "cold", "scroll", "chat", "balls", "ops", "grid", "doc", "clips", "build", "hot"]
FRAME = 1000 / 60
# Shared libraries left out of system_libs_mb: the C and C++ runtimes and the GL driver stack
# (Mesa, LLVM for llvmpipe, libdrm), which every app on the machine shares and which a GPU
# driver replaces on real hardware.
BASE_LIB = re.compile(r"^(ld-linux|libc|libm|libdl|libpthread|librt|libresolv|libstdc\+\+|libgcc_s"
                      r"|libLLVM|libgallium|libdrm|libGL|libEGL|libGLX|libGLdispatch|libglapi|libgbm"
                      r"|libvulkan_|lib[a-z0-9]+_dri|swrast_dri|libxshmfence|libsensors|libelf|libedit)[-.]")
CLK_TCK = os.sysconf("SC_CLK_TCK")


def say(*a):
    print(*a, flush=True)


def med(xs, nd=1):
    xs = [x for x in xs if x is not None]
    return round(statistics.median(xs), nd) if xs else None


# ---- processes ---------------------------------------------------------------------------

def all_procs():
    """pid -> (ppid, sid, state) for every process."""
    procs = {}
    for name in os.listdir("/proc"):
        if not name.isdigit():
            continue
        try:
            with open(f"/proc/{name}/stat") as f:
                s = f.read()
        except OSError:
            continue
        rest = s[s.rindex(")") + 2:].split()
        procs[int(name)] = (int(rest[1]), int(rest[3]), rest[0])
    return procs


def tree(root):
    """The root and all its descendants, plus anything else in its session (helpers that were
    reparented). Zombies are left out."""
    procs = all_procs()
    if root not in procs:
        return []
    sid = procs[root][1]
    kids = {}
    for pid, (ppid, _, _) in procs.items():
        kids.setdefault(ppid, []).append(pid)
    found, todo = set(), [root]
    while todo:
        p = todo.pop()
        if p in found:
            continue
        found.add(p)
        todo.extend(kids.get(p, []))
    found |= {pid for pid, (_, s, _) in procs.items() if s == sid and sid != 0}
    return sorted(p for p in found if procs.get(p, (0, 0, "Z"))[2] != "Z")


def kb_field(path, key):
    try:
        with open(path) as f:
            for line in f:
                if line.startswith(key):
                    return int(line.split()[1])
    except OSError:
        pass
    return 0


def memory_kb(pids):
    rss = sum(kb_field(f"/proc/{p}/status", "VmRSS:") for p in pids)
    pss = sum(kb_field(f"/proc/{p}/smaps_rollup", "Pss:") for p in pids)
    return rss, pss


def cpu_ticks(pids):
    """utime + stime of these processes and their waited-for children, in clock ticks."""
    total = 0
    for p in pids:
        try:
            with open(f"/proc/{p}/stat") as f:
                rest = f.read().rsplit(")", 1)[1].split()
            total += sum(int(x) for x in rest[11:15])
        except (OSError, IndexError, ValueError):
            pass
    return total


class CpuMeter:
    """CPU time of a process tree (and of the X server) over an interval, as % of one core."""

    def __init__(self, root, xserver):
        self.root, self.xserver = root, xserver
        self.start()

    def start(self):
        self.pids = tree(self.root)
        self.t0 = time.monotonic()
        self.c0 = {p: cpu_ticks([p]) for p in self.pids}
        self.x0 = cpu_ticks([self.xserver])

    def stop(self):
        dt = time.monotonic() - self.t0
        pids = set(self.pids) | set(tree(self.root))
        used = sum(cpu_ticks([p]) - self.c0.get(p, 0) for p in pids)
        xused = cpu_ticks([self.xserver]) - self.x0
        return round(100 * used / CLK_TCK / dt, 1), round(100 * xused / CLK_TCK / dt, 1)


def mapped_libs(pids):
    """Real paths of the shared libraries mapped by these processes."""
    libs = set()
    for p in pids:
        try:
            with open(f"/proc/{p}/maps") as f:
                for line in f:
                    parts = line.split(None, 5)
                    if len(parts) == 6:
                        path = parts[5].strip()
                        if path.startswith("/") and ".so" in os.path.basename(path):
                            libs.add(os.path.realpath(path))
        except OSError:
            pass
    return libs


def alive(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            return f.read().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


def kill_tree(proc):
    pids = tree(proc.pid)
    for sig in (signal.SIGTERM, signal.SIGKILL):
        for p in pids:
            try:
                os.kill(p, sig)
            except ProcessLookupError:
                pass
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            proc.poll()
            pids = tree(proc.pid) if proc.returncode is None else [p for p in pids if alive(p)]
            if not pids:
                break
            time.sleep(0.05)
        if not pids:
            break
    proc.wait()


# ---- sizes -------------------------------------------------------------------------------

def disk_bytes(paths):
    seen, total = set(), 0
    for top in paths:
        walk = [(top, [], [""])] if os.path.isfile(top) else os.walk(top)
        for d, _, files in walk:
            for name in files:
                p = os.path.join(d, name) if name else d
                st = os.lstat(p)
                if os.path.islink(p) or (st.st_dev, st.st_ino) in seen:
                    continue
                seen.add((st.st_dev, st.st_ino))
                total += st.st_size
    return total


# ---- the screen --------------------------------------------------------------------------

def window_geometry(env):
    """(x, y, w, h) of the app's window, as framewatch finds it."""
    out = subprocess.run([FRAMEWATCH, "wait"], env=env, capture_output=True, text=True, timeout=TIMEOUT).stdout
    m = re.search(r"WINDOW \S+ (\d+) (\d+) (\d+) (\d+)", out)
    return tuple(map(int, m.groups())) if m else None


def screenshot(dest, env):
    g = window_geometry(env)
    cmd = ["import", "-window", "root"]
    if g:
        cmd += ["-crop", f"{g[2]}x{g[3]}+{g[0]}+{g[1]}", "+repage"]
    subprocess.run(cmd + [dest], env=env, check=False)


def framewatch(env, args, on_start=None, timeout=120):
    """Runs framewatch; returns {start, end, frames (ms after start), latency, clicks}."""
    p = subprocess.Popen([FRAMEWATCH] + [str(a) for a in args], env=env, stdout=subprocess.PIPE, text=True)
    res = {"frames": []}
    deadline = time.monotonic() + timeout
    for line in p.stdout:
        k, _, v = line.strip().partition(" ")
        if k == "START":
            res["start"] = float(v)
            if on_start:
                on_start()
        elif k == "END":
            res["end"] = float(v)
        elif k == "FRAMES":
            res["frames"] = [float(x) for x in v.split()]
        elif k == "LATENCY":
            res["latency"] = None if v == "none" else float(v)
        elif k == "CLICKS":
            res["clicks"] = int(v)
        if time.monotonic() > deadline:
            p.kill()
            break
    p.wait()
    return res


def frame_stats(frames, duration_ms):
    """Presented frames in a window of duration_ms: FPS, frame times (the gaps between new
    frames), frames later than a 60 Hz period (with 20% slack: Xvfb has no vsync, so the
    apps' frame clocks are not locked to one), and frames dropped against 60 Hz."""
    if not frames or duration_ms <= 0:
        return {"frames": len(frames), "fps": 0.0}
    gaps = [b - a for a, b in zip(frames, frames[1:])]
    q = lambda p: round(sorted(gaps)[min(len(gaps) - 1, int(p * len(gaps)))], 2) if gaps else None
    p99 = q(0.99)
    return {
        "frames": len(frames),
        "seconds": round(duration_ms / 1000, 2),
        "fps": round(len(frames) * 1000 / duration_ms, 1),
        "frame_ms_p50": q(0.50),
        "frame_ms_p95": q(0.95),
        "frame_ms_p99": p99,
        "low_1pct_fps": round(1000 / p99, 1) if p99 else None,
        "over_16_7ms": sum(1 for g in gaps if g > FRAME * 1.2),
        "dropped_vs_60hz": max(0, round(duration_ms / FRAME) - len(frames)),
    }


def merge_stats(runs):
    """The median of each number over the runs, and the runs' FPS."""
    if not runs:
        return None
    out = {}
    for k in runs[0]:
        vals = [r.get(k) for r in runs if isinstance(r.get(k), (int, float))]
        if vals:
            out[k] = med(vals, 2)
    out["fps_runs"] = [r.get("fps") for r in runs]
    return out


# ---- the apps ----------------------------------------------------------------------------

class App:
    """One launch of an entry's app: its BENCH lines are collected as they come."""

    def __init__(self, entry, mode="list", extra=None):
        self.entry = entry
        env = {**entry.env, "BENCH_MODE": mode, "BENCH_DOC": DOC, **(extra or {})}
        self.first = threading.Event()
        self.bench = {}
        self.lines = []
        self.t0 = time.perf_counter()
        self.proc = subprocess.Popen(entry.cmd, cwd=entry.cwd, env=env, stdin=subprocess.DEVNULL,
                                     stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True)
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self):
        for raw in self.proc.stdout:
            line = raw.decode(errors="replace").strip()
            if line == "FIRST_FRAME" and not self.first.is_set():
                self.first_ms = (time.perf_counter() - self.t0) * 1000
                self.first.set()
            elif line.startswith("BENCH "):
                k, _, v = line[6:].partition("=")
                try:
                    self.bench.setdefault(k, []).append(float(v))
                except ValueError:
                    pass

    def wait_first(self, timeout=TIMEOUT):
        if not self.first.wait(timeout):
            raise RuntimeError(f"no FIRST_FRAME from {self.entry.name} (exit {self.proc.poll()})")
        return self.first_ms

    def wait_bench(self, key, timeout=10):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if key in self.bench:
                return self.bench[key][-1]
            time.sleep(0.01)
        return None

    def close(self):
        kill_tree(self.proc)
        self.proc.stdout.close()

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.close()


def launch_watched(entry):
    """A launch with the screen watched by pixelwait: when is the content really on screen?"""
    pw = subprocess.Popen([PIXELWAIT, str(TIMEOUT)], env=entry.env, stdout=subprocess.PIPE)
    if pw.stdout.readline().strip() != b"READY":
        raise RuntimeError("pixelwait did not start")
    t0m = time.monotonic()
    try:
        with App(entry) as app:
            app.wait_first()
            seen = pw.stdout.readline().strip()
            pw.wait()
            return float(seen) * 1000 - t0m * 1000 if seen else None
    finally:
        if pw.poll() is None:
            pw.kill()
            pw.wait()


def drop_caches():
    """True if the page cache could be dropped (root, and a kernel that lets this container)."""
    try:
        os.sync()
        with open("/proc/sys/vm/drop_caches", "w") as f:
            f.write("3\n")
        return True
    except OSError:
        return False


# ---- the driver --------------------------------------------------------------------------

def start_xvfb():
    xvfb = subprocess.Popen(["Xvfb", DISPLAY, "-screen", "0", "1280x1024x24", "-nolisten", "tcp", "-br"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        if os.path.exists(f"/tmp/.X11-unix/X{DISPLAY[1:]}"):
            if subprocess.run(["xwininfo", "-root"], env={**os.environ, "DISPLAY": DISPLAY},
                              capture_output=True).returncode == 0:
                return xvfb
        time.sleep(0.1)
    xvfb.kill()
    sys.exit(f"Xvfb {DISPLAY} did not start (is another X server on it?)")


def base_env():
    env = dict(os.environ)
    for k in ("NODE_OPTIONS", "WAYLAND_DISPLAY", "ELECTRON_RUN_AS_NODE", "BENCH_MODE", "BENCH_OPEN", "BENCH_BALLS"):
        env.pop(k, None)
    env.update(DISPLAY=DISPLAY, LIBGL_ALWAYS_SOFTWARE="1", NO_AT_BRIDGE="1", GTK_A11Y="none",
               XDG_SESSION_TYPE="x11", GDK_BACKEND="x11")
    return env


def version_of(entry, cwd):
    if "version" in entry:
        return entry["version"]
    if "version_cmd" in entry:
        r = subprocess.run(entry["version_cmd"], shell=True, cwd=cwd, capture_output=True, text=True)
        return r.stdout.strip() or "?"
    return "?"


def make_doc(path, size=2_400_000):
    """A C-like source file of 2.4 MB: functions of 40 lines of about 90 characters."""
    out, n, total = ["// A generated source file of 2.4 MB for the document benchmark (bench/compare/run.py).\n"], 0, 0
    while total < size:
        if n % 40 == 0:
            line = f"\nstatic int stage_{n // 40}(const int *input, int count) {{\n"
        elif n % 40 == 39:
            line = "    return value;\n}\n"
        else:
            line = (f"    int value_{n} = compute_{n % 97}(input[{n % 1000}], {n * 31 % 1000}) + value_{n - 1};"
                    f" // step {n} of the pipeline\n")
        out.append(line)
        total += len(line)
        n += 1
    with open(path, "w") as f:
        f.write("".join(out))


class Entry:
    """One framework: how to launch it, and what each phase measured."""

    def __init__(self, name, entry, env, xserver):
        self.name, self.entry, self.xserver = name, entry, xserver
        self.cwd = os.path.join(HERE, entry.get("dir", "."))
        self.env = {**env, **entry.get("env", {})}
        self.cmd = list(entry["cmd"])
        if self.cmd and not os.path.isabs(self.cmd[0]) and os.path.exists(os.path.join(self.cwd, self.cmd[0])):
            self.cmd[0] = os.path.join(self.cwd, self.cmd[0])
        self.times, self.inapp, self.order, self.rss, self.pss, self.visible, self.nprocs = [], [], [], [], [], [], 0
        self.cold, self.cold_inapp = [], []
        self.libs = set()
        self.error = None
        self.r = {}  # this run's results of the newer phases, by key
        self.raw = {}  # their samples

    def add(self, key, value):
        self.raw.setdefault(key, []).append(value)

    # -- launch and cold

    def launch(self, first=False, shots=False, order="fwd"):
        with App(self) as app:
            ms = app.wait_first()
            inapp = app.wait_bench("first_frame_ms", 2)
            time.sleep(1.0)
            pids = tree(app.proc.pid)
            rss, pss = memory_kb(pids)
            if first and shots:
                screenshot(os.path.join(OUT, f"{self.name}.png"), self.env)
            if first:
                self.libs |= mapped_libs(pids)
        self.times.append(round(ms, 1))
        self.inapp.append(inapp)
        self.order.append(order)
        self.rss.append(rss / 1024)
        self.pss.append(pss / 1024)
        self.nprocs = max(self.nprocs, len(pids))
        say(f"   {self.name:9} {ms:8.1f} ms (in app {inapp if inapp is not None else '-'})  "
            f"RSS {rss / 1024:6.1f} MB  PSS {pss / 1024:6.1f} MB  {len(pids)} procs")

    def launch_cold(self):
        if not drop_caches():
            raise PermissionError("cannot drop the page cache here")
        with App(self) as app:
            ms = app.wait_first()
            inapp = app.wait_bench("first_frame_ms", 2)
        self.cold.append(round(ms, 1))
        self.cold_inapp.append(inapp)
        say(f"   {self.name:9} cold {ms:8.1f} ms (in app {inapp})")

    def watch(self):
        v = launch_watched(self)
        if v is not None:
            self.visible.append(round(v, 1))
        say(f"   {self.name:9} on screen after {v:.1f} ms" if v is not None else f"   {self.name:9} never seen")

    # -- scrolling, chat, balls

    def scroll(self):
        with App(self) as app:
            app.wait_first()
            time.sleep(1.0)
            meter = CpuMeter(app.proc.pid, self.xserver)
            res = framewatch(self.env, ["scroll", 120, 5], on_start=meter.start)
            cpu, xcpu = meter.stop()
            rss, pss = memory_kb(tree(app.proc.pid))
        st = frame_stats(res["frames"], (res["end"] - res["start"]) * 1000)
        st.update(cpu_pct=cpu, xserver_cpu_pct=xcpu, pss_after_mb=round(pss / 1024, 1), clicks=res.get("clicks"))
        self.add("scroll", st)
        say(f"   {self.name:9} scroll {st['fps']:5.1f} fps  p50 {st.get('frame_ms_p50')} p99 {st.get('frame_ms_p99')} ms"
            f"  CPU {cpu}% (X {xcpu}%)  PSS after {pss / 1024:.1f} MB")

    def chat(self):
        # (a) from the bottom to the top at 24,000 px/s: until the frames stop (the top), 90 s at most
        with App(self, "chat") as app:
            app.wait_first()
            time.sleep(1.0)
            meter = CpuMeter(app.proc.pid, self.xserver)
            res = framewatch(self.env, ["keywatch", "s", 90, 1500], on_start=meter.start)
            cpu, xcpu = meter.stop()
        st = frame_stats(res["frames"], res["frames"][-1] if res["frames"] else 0)
        st.update(cpu_pct=cpu, xserver_cpu_pct=xcpu)
        self.add("chat_scroll", st)
        say(f"   {self.name:9} chat scroll {st['fps']:5.1f} fps over {st.get('seconds')} s  p99 {st.get('frame_ms_p99')} ms  CPU {cpu}%")
        # (b) a message every 16 ms for 5 s, kept at the bottom
        with App(self, "chat") as app:
            app.wait_first()
            time.sleep(1.0)
            meter = CpuMeter(app.proc.pid, self.xserver)
            res = framewatch(self.env, ["keywatch", "c", 5], on_start=meter.start)
            cpu, xcpu = meter.stop()
        st = frame_stats(res["frames"], 5000)
        st.update(cpu_pct=cpu, xserver_cpu_pct=xcpu)
        self.add("chat_replay", st)
        say(f"   {self.name:9} chat replay {st['fps']:5.1f} fps  p99 {st.get('frame_ms_p99')} ms  CPU {cpu}%")

    def balls_probe(self, n):
        with App(self, "balls", {"BENCH_BALLS": str(n)}) as app:
            app.wait_first(TIMEOUT)
            time.sleep(1.0)  # settle
            meter = CpuMeter(app.proc.pid, self.xserver)
            res = framewatch(self.env, ["watch", 2], on_start=meter.start)
            cpu, _ = meter.stop()
        st = frame_stats(res["frames"], 2000)
        say(f"   {self.name:9} {n:6} balls: {st['fps']:5.1f} fps  p99 {st.get('frame_ms_p99')} ms  CPU {cpu}%")
        return st["fps"], st.get("frame_ms_p99")

    def balls(self, hold=57.0):
        """The largest N that holds 60 fps (at least `hold` frames a second over 2 s): double from
        500 until it fails, then halve the gap down to 250 balls."""
        probes = {}

        def ok(n):
            if n not in probes:
                probes[n] = self.balls_probe(n)
            return probes[n][0] >= hold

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
        if 16000 not in probes:
            probes[16000] = self.balls_probe(16000)
        self.add("balls", {"max_balls_60fps": lo, "fps_at_16000": probes[16000][0],
                           "probes": sorted([n, f, p] for n, (f, p) in probes.items())})
        say(f"   {self.name:9} holds 60 fps up to {lo} balls; {probes[16000][0]} fps at 16,000")

    # -- triggers: a key, the app's own time to the frame that shows it, and the screen's

    def trigger(self, app, key, bench_key, label):
        res = framewatch(self.env, ["key", key, 30])
        inapp = app.wait_bench(bench_key, 10)
        self.add(label, {"in_app_ms": inapp, "on_screen_ms": res.get("latency")})
        say(f"   {self.name:9} {label}: in app {inapp} ms, on screen {res.get('latency')} ms")
        app.bench.pop(bench_key, None)
        time.sleep(0.5)

    def ops(self):
        with App(self) as app:
            app.wait_first()
            time.sleep(1.0)
            self.trigger(app, "i", "insert_ms", "insert")
            self.trigger(app, "t", "restyle_ms", "restyle")
        with App(self, "list", {"BENCH_OPEN": "1"}) as app:
            app.wait_first()
            time.sleep(1.0)
            self.trigger(app, "o", "list_open_ms", "list_open")

    def grid(self):
        with App(self, "grid") as app:
            app.wait_first()
            time.sleep(1.0)
            self.trigger(app, "o", "grid_open_ms", "grid_open")
            self.trigger(app, "t", "grid_restyle_ms", "grid_restyle")
            self.trigger(app, "i", "grid_insert_ms", "grid_insert")

    def doc(self):
        with App(self, "doc") as app:
            app.wait_first()
            time.sleep(1.0)
            self.trigger(app, "o", "doc_open_ms", "doc_open")

    # -- clips

    def clips(self, balls=None):
        os.makedirs(os.path.join(OUT, "clips"), exist_ok=True)

        def record(mode, name, drive, extra=None):
            with App(self, mode, extra) as app:
                app.wait_first()
                time.sleep(1.0)
                x, y, w, h = window_geometry(self.env)
                dest = os.path.join(OUT, "clips", f"{self.name}-{name}.mp4")
                rec = subprocess.Popen(
                    ["ffmpeg", "-y", "-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0", "-framerate", "30",
                     "-video_size", f"{w}x{h}", "-i", f"{DISPLAY}+{x},{y}", "-t", "4", "-c:v", "libx264",
                     "-preset", "ultrafast", "-crf", "18", "-pix_fmt", "yuv420p", dest], env=self.env)
                time.sleep(0.3)
                drive()
                rec.wait()
            say(f"   {self.name:9} {dest}")

        record("list", "scroll", lambda: framewatch(self.env, ["scroll", 120, 3.5]))
        record("chat", "chat", lambda: framewatch(self.env, ["keywatch", "s", 3.5]))
        record("balls", "balls", lambda: time.sleep(4), {"BENCH_BALLS": str(balls or 4000)})

    def result(self, old):
        """This entry's results: the old ones, with what was measured this time put over them."""
        entry, r = self.entry, dict(old)
        r.update(name=self.name, version=version_of(entry, self.cwd), mode="window", notes=entry.get("notes", ""))
        if self.times:
            ship = [os.path.join(self.cwd, p) for p in entry.get("ship", [])]
            shipped = [os.path.realpath(p) for p in ship]
            sys_libs = {l for l in self.libs
                        if not any(l == s or l.startswith(s.rstrip("/") + "/") for s in shipped)
                        and not BASE_LIB.match(os.path.basename(l)) and os.path.exists(l)}
            by_size = sorted(sys_libs, key=os.path.getsize, reverse=True)
            fwd = [t for t, o in zip(self.inapp, self.order) if o == "fwd"]
            rev = [t for t, o in zip(self.inapp, self.order) if o == "rev"]
            r.update({
                "launch_ms": self.times,
                "launch_median_ms": med(self.times),
                "first_frame_ms": self.inapp,
                "first_frame_median_ms": med(self.inapp),
                "first_frame_fwd_rev_median_ms": [med(fwd), med(rev)],
                "visible_ms": self.visible or None,
                "visible_median_ms": med(self.visible),
                "rss_mb": med(self.rss),
                "pss_mb": med(self.pss),
                "processes": self.nprocs,
                "size_mb": round(disk_bytes(ship) / 1e6, 3) if ship else None,
                "system_libs_mb": round(sum(map(os.path.getsize, sys_libs)) / 1e6, 1) if sys_libs else None,
                "system_libs_count": len(sys_libs) or None,
                "system_libs_largest": [f"{os.path.basename(l)} {os.path.getsize(l) / 1e6:.1f} MB"
                                        for l in by_size[:6]] or None,
            })
        if self.cold:
            r.update(cold_launch_ms=self.cold, cold_launch_median_ms=med(self.cold),
                     cold_first_frame_ms=self.cold_inapp, cold_first_frame_median_ms=med(self.cold_inapp))
        for key in ("scroll", "chat_scroll", "chat_replay"):
            if key in self.raw:
                r[key] = merge_stats(self.raw[key])
        if "scroll" in self.raw:
            r["pss_after_scroll_mb"] = r["scroll"].get("pss_after_mb")
        if "balls" in self.raw:
            b = self.raw["balls"]
            r["balls"] = {"max_balls_60fps": med([x["max_balls_60fps"] for x in b], 0),
                          "max_balls_60fps_runs": [x["max_balls_60fps"] for x in b],
                          "fps_at_16000": med([x["fps_at_16000"] for x in b]),
                          "probes": [x["probes"] for x in b]}
        for key in ("insert", "restyle", "list_open", "grid_open", "grid_restyle", "grid_insert", "doc_open"):
            if key in self.raw:
                xs = self.raw[key]
                r[key] = {"in_app_ms": med([x["in_app_ms"] for x in xs]),
                          "on_screen_ms": med([x["on_screen_ms"] for x in xs]),
                          "in_app_runs": [x["in_app_ms"] for x in xs],
                          "on_screen_runs": [x["on_screen_ms"] for x in xs]}
        r.update(self.r)
        return r


def each(entries, runs, label, step, reverse_odd=False):
    """Runs a step for every live entry, run after run (round-robin, so that a slow patch of the
    machine lands on all of them alike); with reverse_odd, every other run goes in reverse."""
    for i in range(runs):
        order = list(entries)
        rev = reverse_odd and i % 2 == 1
        if rev:
            order.reverse()
        say(f"== {label} {i + 1}/{runs}" + (" (reverse order)" if rev else ""))
        for e in order:
            if e.error:
                continue
            try:
                step(e, i, "rev" if rev else "fwd")
            except Exception as err:  # keep going with the other frameworks
                e.error = f"{label}: {err}"
                say(f"   {e.name} failed: {err}")
            time.sleep(0.5)


# ---- builds and hot reload ---------------------------------------------------------------

def timed_shell(cmd, cwd, env=None):
    t0 = time.perf_counter()
    r = subprocess.run(cmd, shell=True, cwd=cwd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"{cmd} failed: {r.stderr[-400:]}")
    return round(time.perf_counter() - t0, 2)


def edit_file(path, old, new):
    with open(path) as f:
        s = f.read()
    if old not in s:
        raise RuntimeError(f"{old!r} is not in {path}")
    with open(path, "w") as f:
        f.write(s.replace(old, new, 1))
        f.flush()
        os.fsync(f.fileno())


def builds(e):
    """Clean release build, then a one-line change (the row's subtitle) built twice: changed and
    changed back. Each entry's commands are in entries.json (build, clean, edit)."""
    b = e.entry
    if "edit" not in b:
        return
    path = os.path.join(e.cwd, b["edit"]["file"])
    old, new = b["edit"]["from"], b["edit"]["to"]
    benv = {**os.environ, **b.get("build_env", {})}
    timed_shell(b["clean"], e.cwd, benv)
    clean = timed_shell(b.get("build_release", b["build"]), e.cwd, benv)
    inc = []
    try:
        edit_file(path, old, new)
        inc.append(timed_shell(b.get("build_incremental", b["build"]), e.cwd, benv))
    finally:
        edit_file(path, new, old)
    inc.append(timed_shell(b.get("build_incremental", b["build"]), e.cwd, benv))
    e.r["build"] = {"clean_s": clean, "incremental_s": med(inc, 2), "incremental_runs_s": inc,
                    "clean_cmd": b["clean"], "build_cmd": b.get("build_release", b["build"]),
                    "change": f"{b['edit']['file']}: {old!r} -> {new!r}"}
    say(f"   {e.name:9} clean build {clean} s, after a one-line change {inc} s")


def hot_reload(e, edits):
    """Saves a file so that a visible label changes, and times from the save (after fsync) to
    the first frame that shows it: the app's own `BENCH hot_frame_ns=` (realtime clock) where
    it prints one, and the first new frame on screen (framewatch, polled every few ms: its
    latency is in that number) for all. Alternates two versions; the first two edits are
    warm-up."""
    h = e.entry.get("hot")
    if not h:
        e.r["hot_reload"] = {"hot_reload_ms": None, "how": e.entry.get("hot_note", "n/a: no hot reload")}
        say(f"   {e.name:9} hot reload: n/a")
        return
    path = os.path.join(e.cwd, h["file"])
    old, new = h["from"], h["to"]
    env = {**e.env, **h.get("env", {}), "BENCH_MODE": "list", "BENCH_DOC": DOC}
    log = tempfile.TemporaryFile()
    proc = subprocess.Popen(h["cmd"], shell=True, cwd=e.cwd, env=env, stdin=subprocess.PIPE, stdout=log,
                            stderr=subprocess.STDOUT, start_new_session=True)
    times, saves = [], []
    try:
        if not window_geometry(env):
            raise RuntimeError("no window")
        time.sleep(h.get("settle", 3))
        for k in range(edits + 2):
            fw = subprocess.Popen([FRAMEWATCH, "next", "20"], env=env, stdout=subprocess.PIPE, text=True)
            line = fw.stdout.readline()
            while line.startswith("WINDOW"):
                line = fw.stdout.readline()
            if line.strip() != "READY":
                raise RuntimeError("framewatch did not start")
            a, b = (old, new) if k % 2 == 0 else (new, old)
            edit_file(path, a, b)
            t_save = time.monotonic()
            saves.append(time.time_ns())
            if h.get("send"):
                proc.stdin.write(h["send"].encode())
                proc.stdin.flush()
            seen = None
            for line in fw.stdout:
                if line.startswith("FRAME ") and float(line.split()[1]) > t_save:
                    seen = (float(line.split()[1]) - t_save) * 1000
                    break
            fw.kill()
            fw.wait()
            if k >= 2:
                times.append(round(seen, 1) if seen is not None else None)
            say(f"   {e.name:9} edit {k + 1}: {seen and round(seen, 1)} ms" + (" (warm-up)" if k < 2 else ""))
            time.sleep(h.get("between", 1.0))
        if h.get("clip"):
            # One more edit, filmed: out/clips/<name>-hot.mp4 (not timed).
            x, y, w, hh = window_geometry(env)
            os.makedirs(os.path.join(OUT, "clips"), exist_ok=True)
            dest = os.path.join(OUT, "clips", f"{e.name}-hot.mp4")
            rec = subprocess.Popen(
                ["ffmpeg", "-y", "-loglevel", "error", "-f", "x11grab", "-draw_mouse", "0", "-framerate", "30",
                 "-video_size", f"{w}x{hh}", "-i", f"{DISPLAY}+{x},{y}", "-t", "3.5", "-c:v", "libx264",
                 "-preset", "ultrafast", "-crf", "18", "-pix_fmt", "yuv420p", dest], env=env)
            time.sleep(1.0)
            edit_file(path, old, new)
            rec.wait()
            say(f"   {e.name:9} {dest}")
    finally:
        if os.path.exists(path):
            with open(path) as f:
                if new in f.read():
                    edit_file(path, new, old)
        kill_tree(proc)
        log.seek(0)
        tail = log.read().decode(errors="replace")[-20000:]
        log.close()
    got = [t for t in times if t is not None]
    # The app's own frame time for each edit: the first hot_frame_ns after its save, before the next.
    shown = [int(m.group(1)) for m in re.finditer(r"BENCH hot_frame_ns=(\d+)", tail)]
    app_times = []
    for k, t0 in enumerate(saves):
        t1 = saves[k + 1] if k + 1 < len(saves) else float("inf")
        hit = next((ns for ns in shown if t0 < ns < t1), None)
        if k >= 2:
            app_times.append(round((hit - t0) / 1e6, 1) if hit else None)
    app_got = [t for t in app_times if t is not None]
    by_app = len(app_got) >= max(1, len(app_times) // 2)
    # Where the time went, where the toolkit says: `uni dev` with UNI_DEV_TIMINGS=1 prints its
    # phases, and the Uni app the time from the code swap to the frame (BENCH hot_*); the
    # first two edits are left out, as above.
    phases = {}
    lines = tail.splitlines()
    for kind, pat in (("tool", r"phases: (.*)"), ("app", r"BENCH (hot_swap_ms=.*)")):
        found = [m.group(1) for m in (re.search(pat, l) for l in lines) if m][2:]
        for f in found:
            for name, ms in re.findall(r"([a-zA-Z][\w ().]*?)[ =]([0-9.]+)(?: ms)?(?:, |$| )", f):
                phases.setdefault(name.strip(), []).append(float(ms))
    best = med(app_got) if by_app else med(got)
    e.r["hot_reload"] = {"hot_reload_ms": best, "runs_ms": times, "how": h.get("how", ""),
                         "measured_by": "app (BENCH hot_frame_ns)" if by_app else "screen (framewatch)",
                         "app_runs_ms": app_times if app_got else None, "on_screen_median_ms": med(got),
                         "phases_median_ms": {k: med(v) for k, v in phases.items()} or None,
                         "log_tail": [l for l in lines if l.strip()][-6:]}
    e.r["hot_reload_ms"] = best
    say(f"   {e.name:9} hot reload median {best} ms ({e.r['hot_reload']['measured_by']}); "
        f"first new frame on screen {med(got)} ms")


# ---- output ------------------------------------------------------------------------------

def table(results):
    def g(r, *ks):
        for k in ks:
            r = r.get(k) if isinstance(r, dict) else None
        return r
    num = lambda v, f="{:.0f}": "-" if v is None else f.format(v)
    cols = [
        ("name", lambda r: r["name"]),
        ("1st frame", lambda r: num(g(r, "first_frame_median_ms"))),
        ("exec->FF", lambda r: num(g(r, "launch_median_ms"))),
        ("cold", lambda r: num(g(r, "cold_first_frame_median_ms"))),
        ("PSS", lambda r: num(g(r, "pss_mb"))),
        ("PSS scrl", lambda r: num(g(r, "pss_after_scroll_mb"))),
        ("scroll fps", lambda r: num(g(r, "scroll", "fps"), "{:.1f}")),
        ("p99", lambda r: num(g(r, "scroll", "frame_ms_p99"), "{:.1f}")),
        ("CPU%", lambda r: num(g(r, "scroll", "cpu_pct"))),
        ("chat fps", lambda r: num(g(r, "chat_scroll", "fps"), "{:.1f}")),
        ("replay", lambda r: num(g(r, "chat_replay", "fps"), "{:.1f}")),
        ("balls@60", lambda r: num(g(r, "balls", "max_balls_60fps"))),
        ("insert", lambda r: num(g(r, "insert", "on_screen_ms"))),
        ("restyle", lambda r: num(g(r, "restyle", "on_screen_ms"))),
        ("open", lambda r: num(g(r, "list_open", "on_screen_ms"))),
        ("grid", lambda r: num(g(r, "grid_open", "on_screen_ms"))),
        ("doc", lambda r: num(g(r, "doc_open", "on_screen_ms"))),
        ("MB", lambda r: num(g(r, "size_mb"), "{:.1f}")),
    ]
    rows = [[f(r) for _, f in cols] for r in results]
    head = [c for c, _ in cols]
    widths = [max(len(x[i]) for x in rows + [head]) for i in range(len(head))]
    line = lambda xs: "  ".join(x.ljust(w) if i == 0 else x.rjust(w) for i, (x, w) in enumerate(zip(xs, widths)))
    return "\n".join([line(head), line(["-" * w for w in widths])] + [line(r) for r in rows])


def machine():
    cpu = "?"
    try:
        with open("/proc/cpuinfo") as f:
            cpu = next(l.split(":", 1)[1].strip() for l in f if l.startswith("model name"))
    except (OSError, StopIteration):
        pass
    renderer = subprocess.run("glxinfo -B 2>/dev/null | grep -m1 'renderer string'", shell=True,
                              env=base_env(), capture_output=True, text=True).stdout.strip()
    return {"cpu": cpu, "cores": os.cpu_count(), "kernel": os.uname().release,
            "display": f"Xvfb {DISPLAY} 1280x1024x24, no window manager",
            "gl": renderer.split(":", 1)[-1].strip() if renderer else "?",
            "env": "LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 GTK_A11Y=none GDK_BACKEND=x11"}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--runs", type=int, default=10, help="launches per entry (launch, cold)")
    ap.add_argument("--scenario-runs", type=int, default=5, help="runs of scroll, chat, ops, grid, doc")
    ap.add_argument("--balls-runs", type=int, default=2, help="searches for the most balls at 60 fps")
    ap.add_argument("--hot-edits", type=int, default=20)
    ap.add_argument("--quick", action="store_true", help="2 runs of everything, 1 ball search, 4 hot edits")
    ap.add_argument("--only", help="comma-separated entry names")
    ap.add_argument("--phases", default=",".join(ALL_PHASES), help="comma-separated: " + ",".join(ALL_PHASES))
    ap.add_argument("--skip", default="", help="phases to leave out")
    ap.add_argument("--config", default=os.path.join(HERE, "entries.json"))
    ap.add_argument("--build", action="store_true", help="run each entry's build command first")
    ap.add_argument("--no-screenshots", action="store_true")
    args = ap.parse_args()
    if args.quick:
        args.runs, args.scenario_runs, args.balls_runs, args.hot_edits = 2, 2, 1, 4
    phases = [p for p in args.phases.split(",") if p and p not in args.skip.split(",")]
    for p in phases:
        if p not in ALL_PHASES:
            sys.exit(f"no phase {p!r}")

    with open(args.config) as f:
        entries = {k: v for k, v in json.load(f).items() if not k.startswith("_")}
    names = args.only.split(",") if args.only else list(entries)
    for n in names:
        if n not in entries:
            sys.exit(f"no entry {n!r} in {args.config}")
    os.makedirs(OUT, exist_ok=True)

    if args.build:
        for n in names:
            if "build" in entries[n]:
                say(f"== build {n}: {entries[n]['build']}")
                subprocess.run(entries[n]["build"], shell=True, check=True, cwd=os.path.join(HERE, entries[n].get("dir", ".")))

    for tool in ("Xvfb", "xwininfo", "import", "cc", "ffmpeg"):
        if not shutil.which(tool):
            sys.exit(f"{tool} is not installed; run setup.sh")
    for tool, libs in ((PIXELWAIT, ["-lX11"]), (FRAMEWATCH, ["-lX11", "-lXext", "-lXdamage", "-lXfixes", "-lXtst", "-lm"])):
        if not os.path.exists(tool) or os.path.getmtime(tool) < os.path.getmtime(tool + ".c"):
            subprocess.run(["cc", "-O2", "-o", tool, tool + ".c"] + libs, check=True)
    make_doc(DOC)

    path = os.path.join(OUT, "results.json")
    old_doc = {}
    if os.path.exists(path):
        with open(path) as f:
            old_doc = json.load(f)
    old = {r["name"]: r for r in old_doc.get("results", [])}

    xvfb = start_xvfb()
    mach = old_doc.get("machine", {})
    try:
        mach.update(machine())
        env = base_env()
        load = os.getloadavg()
        all_entries = [Entry(n, entries[n], env, xvfb.pid) for n in names]
        live = []
        for e in all_entries:
            say(f"== {e.name}: {' '.join(e.entry['cmd'])}; warm-up")
            try:
                with App(e) as app:
                    app.wait_first()
                live.append(e)
            except Exception as err:
                e.error = str(err)
                say(f"   {e.name} failed: {err}")
        R = args.scenario_runs
        if "launch" in phases:
            each(live, args.runs, "relaunch", lambda e, i, o: e.launch(i == 0, not args.no_screenshots, o), True)
            if os.path.exists(PIXELWAIT):
                each(live, args.runs, "watched launch", lambda e, i, o: e.watch(), True)
        if "cold" in phases:
            if drop_caches():
                mach["cold"] = ("page cache dropped (sync; echo 3 > /proc/sys/vm/drop_caches) before each launch; "
                                "inside a VM the host may still cache the disk image, so this is cold for the guest only")
                each(live, args.runs, "cold launch", lambda e, i, o: e.launch_cold(), True)
            else:
                mach["cold"] = "not measured: this container may not drop the page cache"
                say("== cold: cannot drop the page cache here; not measured")
        if "scroll" in phases:
            each(live, R, "list scroll", lambda e, i, o: e.scroll())
        if "chat" in phases:
            each(live, R, "chat", lambda e, i, o: e.chat())
        if "ops" in phases:
            each(live, R, "list insert/restyle/open", lambda e, i, o: e.ops())
        if "grid" in phases:
            each(live, R, "grid", lambda e, i, o: e.grid())
        if "doc" in phases:
            each(live, R, "document", lambda e, i, o: e.doc())
        if "balls" in phases:
            each(live, args.balls_runs, "balls", lambda e, i, o: e.balls())
        if "clips" in phases:
            def clip(e, i, o):
                peak = (e.raw.get("balls") or [{}])[-1].get("max_balls_60fps") or old.get(e.name, {}).get("balls", {}).get("max_balls_60fps")
                e.clips(peak or 4000)
            each(live, 1, "clips", clip)
        if "hot" in phases:
            each(live, 1, "hot reload", lambda e, i, o: hot_reload(e, args.hot_edits))
        mach["loadavg_before_after"] = [round(load[0], 2), round(os.getloadavg()[0], 2)]
    finally:
        xvfb.terminate()
        xvfb.wait()
    if "build" in phases:
        # Last, with no app running: builds use every core.
        each(live, 1, "build", lambda e, i, o: builds(e))

    results = {e.name: e.result(old.get(e.name, {})) for e in live}
    for e in all_entries:
        if e.error:
            say(f"!! {e.name}: {e.error}")
            if e in live:
                results[e.name]["error"] = e.error
    old.update(results)
    order = [n for n in entries if n in old] + [n for n in old if n not in entries]
    doc = {
        "machine": mach,
        "memory": "rss_mb: median over runs of VmRSS summed over the process tree, 1 s after "
                  "FIRST_FRAME; pss_mb: the same with Pss from smaps_rollup, which splits shared pages "
                  "between processes; pss_after_scroll_mb: PSS right after the 5 s wheel scroll",
        "timing": "launch_ms: exec to the FIRST_FRAME line (harness clock); first_frame_ms: the app's own "
                  "process start (/proc/self/stat) to its first presented frame; visible_ms: exec to the "
                  "rows seen on screen (pixelwait); on_screen_ms: key press (XTest) to the next new frame "
                  "on screen (framewatch); in_app_ms: the app's key handler to its frame presented",
        "results": [old[n] for n in order],
    }
    with open(path, "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    say()
    say(table(doc["results"]))
    say(f"\nwrote {os.path.relpath(path)}")


if __name__ == "__main__":
    main()
