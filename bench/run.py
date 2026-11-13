#!/usr/bin/env python3
"""Build and run the benchmark kernels, then apply the C-parity gate to Uni.

    python3 bench/run.py                 # build everything available, 7 runs each
    python3 bench/run.py --runs 3 --only fib,trees

The gate: for every kernel, the Uni build must not be slower than the C build
and must not use more peak memory, beyond the measurement noise allowed by
--time-tolerance and --memory-tolerance. A failed gate exits with status 1.
Until a `uni` compiler exists the gate is skipped and only the reference
languages are measured.
"""
import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REF = os.path.join(HERE, "reference")
BUILD = os.path.join(HERE, "build")

# Clang spells "this machine's processor" -mcpu on ARM and -march on x86.
CPU_FLAG = "-mcpu=native" if platform.machine() in ("arm64", "aarch64") else "-march=native"
C_FLAGS = ["-O3", CPU_FLAG, "-ffp-contract=off"]

# kernel name -> arguments
BENCHES = {
    "fib": ["45"],
    "sieve": ["200000000"],
    "mandel": ["2000", "2000", "500"],
    "dot": ["1048576", "4000"],
    "trees": ["20", "60"],
}
# Uni-only kernels: (uni kernel, reference language, reference kernel)
UNI_EXTRA = [("dot_reorder", "c_fastmath", "dot")]


def find_uni():
    candidates = [
        os.environ.get("UNI"),
        os.path.join(HERE, "..", "compiler", "target", "release", "uni"),
        shutil.which("uni"),
    ]
    for path in candidates:
        if path and os.path.isfile(path) and os.access(path, os.X_OK):
            return os.path.abspath(path)
    return None


def build():
    """Compile every language whose toolchain is present. Returns the names built."""
    os.makedirs(BUILD, exist_ok=True)
    out = lambda name: os.path.join(BUILD, name)
    src = lambda name: os.path.join(REF, name)
    jobs = {
        "c": ["clang", *C_FLAGS, src("bench.c"), "-o", out("c")],
        "c_fastmath": ["clang", *C_FLAGS, "-ffast-math", src("bench.c"), "-o", out("c_fastmath")],
        "cpp": ["clang++", *C_FLAGS, "-std=c++20", src("bench.cpp"), "-o", out("cpp")],
        "rust": ["rustc", "-C", "opt-level=3", "-C", "target-cpu=native", "-C", "codegen-units=1",
                 src("bench.rs"), "-o", out("rust")],
    }
    # The hand-written assembly is ARM64 macOS only.
    if platform.system() == "Darwin" and platform.machine() == "arm64":
        jobs["asm"] = ["clang", "-O3", CPU_FLAG, src("bench_asm.c"), src("kernels.s"), "-o", out("asm")]
    uni = find_uni()
    if uni:
        jobs["uni"] = [uni, "build", "--release", "--cpu", "native",
                       os.path.join(HERE, "uni", "bench.uni"), "-o", out("uni")]

    built = []
    for name, cmd in jobs.items():
        if shutil.which(cmd[0]) is None and not os.path.isfile(cmd[0]):
            print(f"skip {name}: {cmd[0]} not found")
            continue
        result = subprocess.run(cmd, capture_output=True, text=True)
        if result.returncode != 0:
            raise SystemExit(f"building {name} failed:\n{result.stderr}")
        built.append(name)
    return built


def run_once(cmd):
    start = time.perf_counter()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    out = proc.stdout.read()
    _, status, usage = os.wait4(proc.pid, 0)
    wall = time.perf_counter() - start
    proc.stdout.close()
    if status != 0:
        raise SystemExit(f"{' '.join(cmd)} exited with status {status}")
    # ru_maxrss is bytes on macOS and kilobytes on Linux.
    rss = usage.ru_maxrss if platform.system() == "Darwin" else usage.ru_maxrss * 1024
    return wall, usage.ru_utime + usage.ru_stime, rss, out.decode().strip()


def summarize(lang, kernel, samples):
    walls = sorted(s[0] for s in samples)
    row = {
        "bench": kernel,
        "lang": lang,
        "wall_min_s": round(walls[0], 4),
        "wall_median_s": round(walls[len(walls) // 2], 4),
        "wall_max_s": round(walls[-1], 4),
        "cpu_min_s": round(min(s[1] for s in samples), 4),
        "peak_rss_mb": round(max(s[2] for s in samples) / (1024 * 1024), 2),
        "output": samples[0][3],
    }
    print(f"{kernel:12} {lang:11} min {row['wall_min_s']:.4f}s  med {row['wall_median_s']:.4f}s  "
          f"max {row['wall_max_s']:.4f}s  cpu {row['cpu_min_s']:.4f}s  rss {row['peak_rss_mb']:8.2f} MB  "
          f"out={row['output']}", flush=True)
    return row


def measure_group(jobs, runs):
    """Runs every (lang, kernel, args) job `runs` times, one round of all jobs at a time, so that a
    machine that speeds up or slows down during the measurement affects every language equally."""
    samples = {job: [] for job in jobs}
    for _ in range(runs):
        for lang, kernel, args in jobs:
            samples[(lang, kernel, args)].append(run_once([os.path.join(BUILD, lang), kernel, *args]))
    return [summarize(lang, kernel, samples[(lang, kernel, args)]) for lang, kernel, args in jobs]


def gate(results, time_tolerance, memory_tolerance):
    """Compare each Uni result with its C reference. Returns a list of failure messages."""
    by_key = {(r["lang"], r["bench"]): r for r in results}
    pairs = [(k, "c", k) for k in BENCHES] + UNI_EXTRA
    failures = []
    for uni_kernel, ref_lang, ref_kernel in pairs:
        uni = by_key.get(("uni", uni_kernel))
        ref = by_key.get((ref_lang, ref_kernel))
        if uni is None or ref is None:
            continue
        time_ratio = uni["wall_min_s"] / ref["wall_min_s"]
        memory_ratio = uni["peak_rss_mb"] / ref["peak_rss_mb"]
        verdict = "ok"
        if time_ratio > 1 + time_tolerance:
            verdict = "SLOWER"
            failures.append(f"{uni_kernel}: {time_ratio:.3f}x the time of {ref_lang}")
        if memory_ratio > 1 + memory_tolerance:
            verdict = "MORE MEMORY"
            failures.append(f"{uni_kernel}: {memory_ratio:.3f}x the memory of {ref_lang}")
        # Reordered float sums legitimately differ in the last digits.
        if uni["output"] != ref["output"] and uni_kernel != "dot_reorder":
            verdict = "WRONG OUTPUT"
            failures.append(f"{uni_kernel}: printed {uni['output']}, {ref_lang} printed {ref['output']}")
        print(f"gate {uni_kernel:12} time {time_ratio:.3f}x  memory {memory_ratio:.3f}x  vs {ref_lang:11} {verdict}")
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--only", help="comma-separated kernel names")
    parser.add_argument("--time-tolerance", type=float, default=0.02,
                        help="allowed measurement noise in time (default 0.02 = 2%%)")
    parser.add_argument("--memory-tolerance", type=float, default=0.01,
                        help="allowed measurement noise in peak memory (default 0.01 = 1%%)")
    options = parser.parse_args()

    langs = build()
    only = options.only.split(",") if options.only else None
    results = []
    for kernel, args in BENCHES.items():
        if only and kernel not in only:
            continue
        jobs = [(lang, kernel, tuple(args)) for lang in langs if lang != "c_fastmath" or kernel == "dot"]
        if "uni" in langs:
            jobs += [("uni", uni_kernel, tuple(args)) for uni_kernel, _, ref_kernel in UNI_EXTRA if ref_kernel == kernel]
        results += measure_group(jobs, options.runs)

    with open(os.path.join(BUILD, "results.json"), "w") as f:
        json.dump(results, f, indent=1)

    if "uni" not in langs:
        print("gate skipped: no `uni` compiler found (set UNI=/path/to/uni or build ./compiler)")
        return
    failures = gate(results, options.time_tolerance, options.memory_tolerance)
    if failures:
        print("\nC-parity gate FAILED:")
        for failure in failures:
            print(f"  {failure}")
        sys.exit(1)
    print("\nC-parity gate passed")


if __name__ == "__main__":
    main()
