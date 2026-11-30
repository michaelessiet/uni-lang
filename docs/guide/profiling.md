# Profiling a Uni program

`uni build --profile` (or `-p`) makes a release build that profilers can read. It is
optimised exactly as `--release` is, and also keeps:

- **frame pointers** (`-fno-omit-frame-pointer`), so `perf record -g` and other samplers
  walk the stack cheaply and correctly;
- **symbols and debug information** (`-g`), with every statement marked with the Uni line
  it came from (`#line`), so profilers name `.uni` files and lines rather than the
  generated C.

A Uni function `fib` is the C function `fn_fib`, and a function `dollars` in the file
`util/money.uni` is `fn_util_money__dollars`. The optimiser still inlines small functions into their
callers, as it does in the build you ship; their time is then shown under the caller, and
at the Uni lines of the inlined function.

`--profile` cannot be combined with `--strip`. The paths in its debug information are
relative to the folder you built in (see [Building and shipping](building.md)), so run
the profiler's report from there.

## perf (Linux)

```uni
fn fib(n: i64): i64 {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fn main() {
    print(fib(35))
}
```

```
$ uni build -p fib.uni
built fib (profile, 22 KB)
$ perf record -g ./fib
$ perf report --no-children --sort sym,srcline -g none
    32.48%  [.] fn_fib            fib.uni:6
    23.93%  [.] fn_fib            program.c:891
    23.08%  [.] fn_fib            fib.uni:5
    17.95%  [.] fn_fib            fib.uni:2
```

`--sort sym` alone gives the time per function, and `perf report -g` the call graph.
`perf annotate -l fn_fib` shows the machine code under the Uni lines it came from. Samples in a
function's entry and exit code, which has no Uni line of its own, are shown as
`program.c` lines.

If `perf` says it cannot read events, lower `kernel.perf_event_paranoid`
(`sudo sysctl kernel.perf_event_paranoid=1`), or run it with `-e cpu-clock` in a container.

## Callgrind (Linux)

Valgrind's callgrind counts the instructions of every line. It is slow (about 50 times)
but exact and needs no permissions:

```
$ valgrind --tool=callgrind --callgrind-out-file=cg.out ./fib
$ callgrind_annotate cg.out
--------------------------------------------------------------------------------
-- Auto-annotated source: ./fib.uni
--------------------------------------------------------------------------------
Ir

         .           fn fib(n: i64): i64 {
74,651,757 (23.52%)      if n < 2 {
         .                   return n
         .               }
74,651,756 (23.52%)      return fib(n - 1) + fib(n - 2)
```

`kcachegrind cg.out` shows the same in a window. `valgrind --tool=memcheck` works on a
`--profile` build too, though [`--sanitize=address`](building.md#sanitizers) is faster
and finds more.

## Without a profiler

`nm` lists the functions and `addr2line` turns an address into a Uni line, which is enough
to read a crash address or a sample from another tool:

```
$ nm fib | grep fn_
0000000000001380 t fn_fib
$ addr2line -f -i -e fib 0x138c
fn_fib
././fib.uni:2
```

With `-i`, an address in a function that was inlined gives the whole chain: the inlined
function and its line, then each caller and the line of its call.

On macOS, Instruments and `sample` read the same information; `uni build -p` puts it in
`fib.dSYM` beside the executable.

## Reading the generated C

`uni build --emit-c FILE` writes the C the compiler would build (`FILE.c`, or `-o PATH`;
`-o -` prints it). With `--release` it is the C of a release build, and with `-g` it carries
the `#line` marks. It is the place to look when a profile shows a line whose cost is not
obvious from the Uni source.
