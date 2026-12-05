# Benchmarks and the C-parity gate

Uni's rule is that a release build is never slower than hand-written C and
never uses more memory. This directory is how that rule is checked.

```
python3 bench/run.py                        # build everything, 7 runs each
python3 bench/run.py --runs 3 --only fib,trees
```

For a larger, everyday workload (text, files, parsing, hash maps, sorting,
threads) against C, Rust, Go and Python, see [csv/](csv/README.md).

For the flexbox layout of `std layout` on a 10,101-node tree, beside Yoga on the same tree,
see [layout/](layout/) and [docs/std/layout.md](../docs/std/layout.md#performance).

For the Unicode text algorithms of `std unicode` (segmentation, line breaking, bidi and script
runs) over 8 MB of mixed scripts, see [unicode/](unicode/) and
[docs/std/unicode.md](../docs/std/unicode.md#performance).

For line layout with `std text` (a long paragraph and thousands of labels) and a window of
3,000 text elements in `ui`, see [text/](text/), [docs/std/text.md](../docs/std/text.md#performance)
and [docs/std/ui.md](../docs/std/ui.md#tests-and-performance).

For the GPU renderer of `ui` on Mesa's lavapipe (a kitchen sink of every scene command with a
glass popover, and a window of 3,000 texts), see [render/](render/) and
[docs/std/ui.md](../docs/std/ui.md#tests-and-performance).

For the frames of `ui`'s widgets (a palette filtering 5,000 commands as a key is typed, the
wheel over a list of 10,000 rows of their own heights, a menu, views on springs), see
[ui/](ui/) and [docs/std/ui.md](../docs/std/ui.md#tests-and-performance).

For PNG encoding and decoding in Uni (`std image`, a megapixel interface and noise), see
[image/](image/) and [docs/std/image.md](../docs/std/image.md#performance); for tessellating
paths and icons (`std vector`), [vector/](vector/) and
[docs/std/vector.md](../docs/std/vector.md#performance).

For the language server on a large project, see [lsp/](#the-language-server) below; for
compile time and memory on large generated projects, [compile/](#compile-time). For the
standard library under sustained load (the http server and client, the database pools, soak
tests for leaks, the async runtime under stress), see [load/](load/) and
[docs/performance.md](../docs/performance.md).

## What is measured

Five kernels, each written in C, C++, Rust, hand-written ARM64 assembly and
Uni:

| Kernel | Arguments | What it stresses |
|---|---|---|
| `fib` | `45` | Function calls and recursion |
| `sieve` | `200000000` | A large array, tight loops, memory bandwidth |
| `mandel` | `2000 2000 500` | Scalar floating point |
| `dot` | `1048576 4000` | Floating-point sums and vectorisation |
| `trees` | `20 60` | Allocation and freeing of many small objects |

- `reference/` holds the C, C++, Rust and assembly versions.
- `uni/bench.uni` holds the Uni version, written the way a user would write
  it, with no `unsafe`.
- `run.py` builds each one into `build/`, runs it several times, and records
  wall time, CPU time and peak memory for every run.

The assembly version is built only on ARM64 macOS. A language whose toolchain
is missing is skipped.

## The gate

`run.py` finds the compiler at `compiler/target/release/uni` (build it with
`cargo build --release` in `compiler/`), on the `PATH`, or at the path in the
`UNI` environment variable. It compares Uni with C on every kernel and exits
with status 1 if any of these is true:

- Uni's best time is more than 2% above C's best time;
- Uni's peak memory is more than 1% above C's;
- Uni prints a different answer.

### Counting instructions instead of time

On a shared or virtual machine the same binary can vary by 30% from run to
run, which hides a 5% difference. `--instructions` compares the number of
instructions executed, which is the same on every run:

```
python3 bench/run.py --instructions
python3 bench/run.py --instructions --only trees,mandel
```

It needs `valgrind`. Both programs are built without CPU-specific flags (the
emulator does not know every instruction), with smaller arguments, and the
gate is the same 2%. Instruction counts do not show cache or vectorisation
effects, so the timed run on a quiet machine stays the final word.

The 2% and 1% are allowances for measurement noise, not for a real gap. They
can be tightened with `--time-tolerance` and `--memory-tolerance`.

C and Uni are built with the same flags (`-O3 -mcpu=native -ffp-contract=off
-falign-functions=64`; on x86 the CPU flag is spelled `-march=native`), so the
comparison is between the two languages, not two sets of compiler options.

`-falign-functions=64` is there because of `fib`. Without it, Uni's `fib` and C's
compiled to the same 16 instructions and ran the same number of them, yet Uni's
took 1.27 times as long on an x86 Xeon: C's happened to start on a 64-byte
boundary, and Uni's started 16 bytes past one, after the runtime's code, which
put its first branch across the processor's fetch blocks. Moving C's `fib` 16
bytes made C as slow; aligning Uni's made it as fast (1.01). Every release build
now starts each function on a 64-byte boundary, so where a hot function lands no
longer depends on what comes before it.

Each round runs every language once, so a machine that speeds up or slows down
during the measurement affects all of them equally. Even so, the 2% allowance
assumes a quiet machine: on a shared cloud VM, runs of the same binary can vary
by 10% or more, and the gate should be judged on a dedicated one.

`dot_reorder` is the same loop as `dot` with the `@reorder` attribute. It is
compared with C built with `-ffast-math`, the only way plain C can reorder a
floating-point sum. Its printed result may differ in the last digits.

## Baseline

Measured before any Uni code existed, on an Apple M5 Max with Apple clang 21
and rustc 1.95. Median of 7 runs, in seconds; full data in `baseline.json`.

| Kernel | Assembly | C | C++ | Rust | Peak memory (C) |
|---|---|---|---|---|---|
| `fib` | 1.573 | 1.605 | 1.631 | 1.532 | 1.8 MB |
| `sieve` | 0.675 | 0.686 | 0.682 | 0.787 | 192.6 MB |
| `mandel` | 0.922 | 0.914 | 0.926 | 0.914 | 1.8 MB |
| `dot` | 0.288 | 2.003 | 2.012 | 2.006 | 9.8 MB |
| `dot`, C with `-ffast-math` | | 0.293 | | | 9.8 MB |
| `trees` | 1.253 | 1.201 | 1.542 | 1.384 | 34.0 MB |

The `dot` row is why `@reorder` exists: the assembly version sums in a
different order, which a C compiler may not do on its own.

## The language server

`lsp/gen_project.py` writes a project of 50 modules and about 50,000 lines that
import one another, and `lsp/measure.py` drives `uni lsp` on it as an editor
does: it changes a line of one module, then times the errors for the change,
hover and completion asked right after a change, and completion after a burst
of keystrokes.

```
python3 bench/lsp/gen_project.py /tmp/big
python3 bench/lsp/measure.py /tmp/big --rounds 20
```

On a shared Linux x86-64 machine, medians of two runs of each, measured one after the other
(the machine's speed varied between the runs by about a third):

| | Before | After |
|---|---|---|
| Errors after an edit | 1112, 1505 ms | 229, 316 ms |
| Hover after an edit | 1108, 1450 ms | 184, 244 ms |
| Completion after `x.` | 2162, 2768 ms | 150, 202 ms |
| Completion after 10 keystrokes | 1076, 1471 ms | 142, 195 ms |
| Hover, nothing changed | 0.6 ms | 0.7 ms |

"After" is: no description of every struct and enum for each parameter and
`match` (which also made `uni check` faster), what may follow a dot worked out
once per type and per module, unchanged files not parsed again, old analyses freed on another
thread, completion after a dot read from the existing analysis, and requests
the editor cancels left unanswered. "Errors after an edit" includes a 50 ms
pause the server waits for typing to stop.

## Compile time

`compile/gen.py` writes generated projects of 1,000 to 200,000 lines, and the pathological
shapes (a 5,000-line function, deep nesting, a 2,000-variant enum, long method chains, a
generic used with 300 types, a large constant table). `compile/measure.py` times `uni check`,
debug builds (cold, warm, after a one-line edit) and release builds of each, with the time of
each phase from `UNI_TIMINGS=1` and the peak memory; `compile/lsp_edit.py` times the language
server's errors after an edit; `compile/ci_guard.py` is the check CI runs. The numbers are in
[docs/compile-performance.md](../docs/compile-performance.md).

```
python3 bench/compile/measure.py lines50k enum2000
```
