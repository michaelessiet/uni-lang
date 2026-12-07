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
# The release flags `uni build` gives its own C, so the gate compares languages, not flags.
C_FLAGS = ["-O3", CPU_FLAG, "-ffp-contract=off", "-falign-functions=64"]

# kernel name -> arguments
BENCHES = {
    "fib": ["45"],
    "sieve": ["200000000"],
    "mandel": ["2000", "2000", "500"],
    "dot": ["1048576", "4000"],
    "trees": ["20", "60"],
}
# Smaller arguments for counting instructions, which runs each kernel about 30 times slower.
COUNT_ARGS = {
    "fib": ["32"],
    "sieve": ["5000000"],
    "mandel": ["200", "200", "200"],
    "dot": ["65536", "200"],
    "trees": ["18", "4"],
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


def count_instructions(only, tolerance):
    """Compares Uni with C by instructions executed, counted by valgrind. The count is the same
    on every run, so this works on a machine too noisy to time anything; it says nothing about
    cache misses or how well a loop vectorizes, which only the timed run shows."""
    if not shutil.which("valgrind"):
        raise SystemExit("--instructions needs valgrind")
    uni = find_uni()
    if not uni:
        raise SystemExit("no `uni` compiler found (set UNI=/path/to/uni or build ./compiler)")
    os.makedirs(BUILD, exist_ok=True)
    # Built for any processor: valgrind does not know every instruction of the newest ones.
    builds = {
        "c": ["clang", "-O3", "-ffp-contract=off", "-falign-functions=64", os.path.join(REF, "bench.c"), "-o", os.path.join(BUILD, "c_portable"), "-lm"],
        "uni": [uni, "build", "--release", os.path.join(HERE, "uni", "bench.uni"), "-o", os.path.join(BUILD, "uni_portable")],
    }
    for cmd in builds.values():
        if subprocess.run(cmd, cwd=os.path.join(HERE, "..")).returncode != 0:
            raise SystemExit(f"{' '.join(cmd)} failed")
    failures = []
    for kernel, args in COUNT_ARGS.items():
        if only and kernel not in only:
            continue
        counts = {}
        for lang in builds:
            cmd = ["valgrind", "--tool=cachegrind", "--cache-sim=no", "--cachegrind-out-file=/dev/null",
                   os.path.join(BUILD, lang + "_portable"), kernel, *args]
            proc = subprocess.run(cmd, capture_output=True, text=True)
            line = next((l for l in proc.stderr.splitlines() if "I refs:" in l or "I   refs:" in l), None)
            if proc.returncode != 0 or line is None:
                raise SystemExit(f"{' '.join(cmd)} failed:\n{proc.stderr}")
            counts[lang] = int(line.split()[-1].replace(",", ""))
        ratio = counts["uni"] / counts["c"]
        verdict = "ok"
        if ratio > 1 + tolerance:
            verdict = "MORE INSTRUCTIONS"
            failures.append(f"{kernel}: {ratio:.3f}x the instructions of c")
        print(f"gate {kernel:12} instructions {ratio:.3f}x  (uni {counts['uni']:,}  c {counts['c']:,})  {verdict}", flush=True)
    if failures:
        print("\nC-parity gate FAILED:")
        for failure in failures:
            print(f"  {failure}")
        sys.exit(1)
    print("\nC-parity gate passed (by instructions)")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--only", help="comma-separated kernel names")
    parser.add_argument("--time-tolerance", type=float, default=0.02,
                        help="allowed measurement noise in time (default 0.02 = 2%%)")
    parser.add_argument("--memory-tolerance", type=float, default=0.01,
                        help="allowed measurement noise in peak memory (default 0.01 = 1%%)")
    parser.add_argument("--instructions", action="store_true",
                        help="compare instructions executed (needs valgrind) instead of time: "
                             "repeatable on a noisy machine")
    options = parser.parse_args()

    only = options.only.split(",") if options.only else None
    if options.instructions:
        count_instructions(only, options.time_tolerance)
        return
    langs = build()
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
