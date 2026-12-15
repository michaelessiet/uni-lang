#!/usr/bin/env python3
"""Launch the same 10,000-row list app in several UI frameworks and measure it.

    python3 -I bench/compare/run.py                 # every entry in entries.json, 10 runs each
    python3 -I bench/compare/run.py --only gtk,uni --runs 5
    python3 -I bench/compare/run.py --build         # run each entry's build command first

For each entry (see entries.json and README.md):
  mode "window": the app prints FIRST_FRAME once its first frame with the list is presented.
    launch_ms is the wall time from just before exec to reading that line. One second later
    the RSS (VmRSS) and PSS (smaps_rollup) of the whole process tree are summed; the first
    measured run also takes a screenshot of the window into out/<name>.png.
  mode "exit": the app draws its first frame and exits by itself. launch_ms is exec to exit,
    rss_mb is the child's peak RSS (wait4's ru_maxrss).
One warm-up launch precedes the measured runs. Results go to out/results.json.
"""
import argparse
import json
import re
import os
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "out")
DISPLAY = ":99"
TIMEOUT = 60.0
PIXELWAIT = os.path.join(HERE, "pixelwait")
# Shared libraries left out of system_libs_mb: the C and C++ runtimes and the GL driver stack
# (Mesa, LLVM for llvmpipe, libdrm), which every app on the machine shares and which a GPU
# driver replaces on real hardware.
BASE_LIB = re.compile(r"^(ld-linux|libc|libm|libdl|libpthread|librt|libresolv|libstdc\+\+|libgcc_s"
                      r"|libLLVM|libgallium|libdrm|libGL|libEGL|libGLX|libGLdispatch|libglapi|libgbm"
                      r"|libvulkan_|lib[a-z0-9]+_dri|swrast_dri|libxshmfence|libsensors|libelf|libedit)[-.]")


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


def alive(pid):
    try:
        with open(f"/proc/{pid}/stat") as f:
            return f.read().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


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


# ---- screenshots -------------------------------------------------------------------------

def screenshot(dest, env, title="List"):
    """Crop the app's top-level window (by title) out of a screenshot of the root window."""
    out = subprocess.run(["xwininfo", "-root", "-tree"], env=env, capture_output=True, text=True).stdout
    best = None
    for line in out.splitlines():
        if f'"{title}"' not in line:
            continue
        geom = [w for w in line.split() if "x" in w and "+" in w and w[0].isdigit()]
        absol = [w for w in line.split() if w.startswith("+") and w.count("+") == 2]
        if not geom or not absol:
            continue
        wh = geom[0].split("+")[0]
        w, h = map(int, wh.split("x"))
        if w >= 200 and h >= 200 and (best is None or w * h > best[0]):
            best = (w * h, f"{wh}{absol[-1]}")
    cmd = ["import", "-window", "root"]
    if best:
        cmd += ["-crop", best[1], "+repage"]
    subprocess.run(cmd + [dest], env=env, check=False)
    return best is not None


# ---- one launch --------------------------------------------------------------------------

def launch_window(cmd, cwd, env, shot=None, libs=None, watch=False):
    """One launch of a window app. With watch, a pixelwait process watches the screen and the
    result is the time until the window's content is on screen (and nothing else)."""
    pw = None
    if watch:
        pw = subprocess.Popen([PIXELWAIT, str(TIMEOUT)], env=env, stdout=subprocess.PIPE)
        if pw.stdout.readline().strip() != b"READY":
            raise RuntimeError("pixelwait did not start")
    t0m = time.monotonic()
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, start_new_session=True)
    try:
        ms = None
        deadline = time.monotonic() + TIMEOUT
        while time.monotonic() < deadline:
            line = proc.stdout.readline()
            if not line:
                break
            if line.strip() == b"FIRST_FRAME":
                ms = (time.perf_counter() - t0) * 1000
                break
        if ms is None:
            raise RuntimeError(f"no FIRST_FRAME from {cmd} (exit {proc.poll()})")
        if pw:
            seen = pw.stdout.readline().strip()
            pw.wait()
            return float(seen) * 1000 - t0m * 1000 if seen else None
        time.sleep(1.0)
        pids = tree(proc.pid)
        rss, pss = memory_kb(pids)
        if shot:
            screenshot(shot, env)
        if libs is not None:
            libs |= mapped_libs(pids)
        return ms, rss / 1024, pss / 1024, len(pids)
    finally:
        if pw and pw.poll() is None:
            pw.kill()
            pw.wait()
        kill_tree(proc)
        proc.stdout.close()


def launch_exit(cmd, cwd, env):
    with tempfile.TemporaryFile() as out:
        t0 = time.perf_counter()
        proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=out,
                                stderr=subprocess.DEVNULL)
        _, status, ru = os.wait4(proc.pid, 0)
        ms = (time.perf_counter() - t0) * 1000
        proc.returncode = os.waitstatus_to_exitcode(status)
        if proc.returncode != 0:
            raise RuntimeError(f"{cmd} exited with {proc.returncode}")
        return ms, ru.ru_maxrss / 1024, None, 1


# ---- driver ------------------------------------------------------------------------------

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
    for k in ("NODE_OPTIONS", "WAYLAND_DISPLAY", "ELECTRON_RUN_AS_NODE"):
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


class Entry:
    """One framework: how to launch it, and what its launches measured."""

    def __init__(self, name, entry, env):
        self.name, self.entry = name, entry
        self.cwd = os.path.join(HERE, entry.get("dir", "."))
        self.env = {**env, **entry.get("env", {})}
        self.cmd = list(entry["cmd"])
        if self.cmd and not os.path.isabs(self.cmd[0]) and os.path.exists(os.path.join(self.cwd, self.cmd[0])):
            self.cmd[0] = os.path.join(self.cwd, self.cmd[0])
        self.mode = entry.get("mode", "window")
        self.times, self.rss, self.pss, self.visible, self.nprocs = [], [], [], [], 0
        self.libs = set()
        self.error = None

    def launch(self, shot=None, libs=None):
        if self.mode == "exit":
            return launch_exit(self.cmd, self.cwd, self.env)
        return launch_window(self.cmd, self.cwd, self.env, shot, libs)

    def measure(self, first, shots):
        shot = os.path.join(OUT, f"{self.name}.png") if shots and first and self.mode == "window" else None
        ms, r, p, n = self.launch(shot, self.libs if first else None)
        self.times.append(round(ms, 1))
        self.rss.append(r)
        if p is not None:
            self.pss.append(p)
        self.nprocs = max(self.nprocs, n)
        print(f"   {self.name:10} {ms:8.1f} ms  {r:7.1f} MB" + (f"  (PSS {p:.1f} MB, {n} procs)" if p else ""), flush=True)

    def watch(self):
        """A launch with the screen watched: when is the content really on screen?"""
        if self.mode != "window":
            return
        v = launch_window(self.cmd, self.cwd, self.env, watch=True)
        if v is not None:
            self.visible.append(round(v, 1))
        print(f"   {self.name:10} on screen after {v:.1f} ms" if v is not None else f"   {self.name:10} never seen", flush=True)

    def result(self):
        entry, visible = self.entry, self.visible
        ship = [os.path.join(self.cwd, p) for p in entry.get("ship", [])]
        shipped = [os.path.realpath(p) for p in ship]
        sys_libs = {l for l in self.libs
                    if not any(l == s or l.startswith(s.rstrip("/") + "/") for s in shipped)
                    and not BASE_LIB.match(os.path.basename(l)) and os.path.exists(l)}
        by_size = sorted(sys_libs, key=os.path.getsize, reverse=True)
        return {
            "name": self.name,
            "version": version_of(entry, self.cwd),
            "mode": self.mode,
            "launch_ms": self.times,
            "launch_median_ms": round(statistics.median(self.times), 1),
            "visible_ms": visible or None,
            "visible_median_ms": round(statistics.median(visible), 1) if visible else None,
            "rss_mb": round(statistics.median(self.rss), 1),
            "pss_mb": round(statistics.median(self.pss), 1) if self.pss else None,
            "processes": self.nprocs,
            "size_mb": round(disk_bytes(ship) / 1e6, 3) if ship else None,
            "system_libs_mb": round(sum(map(os.path.getsize, sys_libs)) / 1e6, 1) if sys_libs else None,
            "system_libs_count": len(sys_libs) or None,
            "system_libs_largest": [f"{os.path.basename(l)} {os.path.getsize(l) / 1e6:.1f} MB"
                                    for l in by_size[:6]] or None,
            "notes": entry.get("notes", ""),
        }


def run_all(entries, runs, shots):
    """Warm each entry up once, then take the runs round-robin (run 1 of every entry, then
    run 2, ...), so that a slow patch of the machine lands on all of them alike."""
    live = []
    for e in entries:
        print(f"== {e.name}: {' '.join(e.entry['cmd'])} ({e.mode}); warm-up", flush=True)
        try:
            e.launch()
            live.append(e)
        except Exception as err:  # keep going with the other frameworks
            e.error = str(err)
            print(f"   {e.name} failed: {err}", flush=True)

    def each(step, label):
        for i in range(runs):
            print(f"== {label} {i + 1}/{runs}", flush=True)
            for e in live:
                if e.error:
                    continue
                try:
                    step(e, i)
                except Exception as err:
                    e.error = str(err)
                    print(f"   {e.name} failed: {err}", flush=True)
                time.sleep(0.5)

    each(lambda e, i: e.measure(i == 0, shots), "run")
    if os.path.exists(PIXELWAIT):
        each(lambda e, i: e.watch(), "watched run")
    return [e.result() for e in live if not e.error]


def table(results):
    head = ["name", "first frame ms", "min..max", "on screen ms", "RSS MB", "PSS MB", "procs", "size MB",
            "sys libs MB", "version"]
    num = lambda v, f="{:.1f}": "-" if v is None else f.format(v)
    rows = []
    for r in results:
        rows.append([r["name"], num(r["launch_median_ms"], "{:.0f}"),
                     f"{min(r['launch_ms']):.0f}..{max(r['launch_ms']):.0f}",
                     num(r.get("visible_median_ms"), "{:.0f}"), num(r["rss_mb"]), num(r.get("pss_mb")),
                     str(r.get("processes", "")), num(r.get("size_mb"), "{:.2f}"), num(r.get("system_libs_mb")),
                     r["version"]])
    widths = [max(len(x[i]) for x in rows + [head]) for i in range(len(head))]
    text = (0, len(head) - 1)
    line = lambda xs: "  ".join(x.ljust(w) if i in text else x.rjust(w)
                                for i, (x, w) in enumerate(zip(xs, widths))).rstrip()
    return "\n".join([line(head), line(["-" * w for w in widths])] + [line(r) for r in rows])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--only", help="comma-separated entry names")
    ap.add_argument("--config", default=os.path.join(HERE, "entries.json"))
    ap.add_argument("--build", action="store_true", help="run each entry's build command first")
    ap.add_argument("--no-screenshots", action="store_true")
    args = ap.parse_args()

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
                print(f"== build {n}: {entries[n]['build']}", flush=True)
                subprocess.run(entries[n]["build"], shell=True, check=True,
                               cwd=os.path.join(HERE, entries[n].get("dir", ".")))

    for tool in ("Xvfb", "xwininfo", "import", "cc"):
        if not shutil.which(tool):
            sys.exit(f"{tool} is not installed; run setup.sh")
    if not os.path.exists(PIXELWAIT):
        subprocess.run(["cc", "-O2", "-o", PIXELWAIT, PIXELWAIT + ".c", "-lX11"], check=True)
    xvfb = start_xvfb()
    results = []
    try:
        mach = machine()
        env = base_env()
        load = os.getloadavg()
        results = run_all([Entry(n, entries[n], env) for n in names], args.runs, not args.no_screenshots)
        mach["loadavg_before_after"] = [round(load[0], 2), round(os.getloadavg()[0], 2)]
    finally:
        xvfb.terminate()
        xvfb.wait()

    path = os.path.join(OUT, "results.json")
    old = {}
    if os.path.exists(path):
        with open(path) as f:
            old = {r["name"]: r for r in json.load(f).get("results", [])}
    old.update({r["name"]: r for r in results})
    order = [n for n in entries if n in old] + [n for n in old if n not in entries]
    doc = {
        "machine": mach,
        "memory": "rss_mb: median over runs of VmRSS summed over the process tree, 1 s after "
                  "FIRST_FRAME (mode exit: the child's peak RSS); pss_mb: the same with Pss "
                  "from smaps_rollup, which splits shared pages between processes",
        "results": [old[n] for n in order],
    }
    with open(path, "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    print()
    print(table(doc["results"]))
    print(f"\nwrote {os.path.relpath(path)}")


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


if __name__ == "__main__":
    main()
