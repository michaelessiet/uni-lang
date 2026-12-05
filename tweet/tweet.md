# Tweet thread

Attach images 1, 2 and 3 to the first tweet, in that order.

## 1/3

Uni reads like TypeScript and runs like C.

Same program in Uni, Rust and C: 19, 20 and 87 lines.

Benchmarks vs C: ties or wins on 4 of 5 kernels, 29% faster on allocation.
50 MB CSV job: Uni 503 ms, Rust 582 ms, C 804 ms. Same memory as C.

github.com/michaelessiet/uni-lang

## 2/3

How? Uni compiles to plain C, so clang optimizes it like hand-written C. Memory is freed when its owner goes out of scope, with no garbage collector. Bounds are checked in every build, and a `for` loop checks its range once, before it starts.

## 3/3 (optional, but it pre-empts the obvious reply about the fib bar)

The one loss: fib(45) at 1.27x C. The machine code is identical; Uni's copy just sits 16 bytes off a 64-byte boundary. Aligned, it runs at 1.01x. The fix is one compiler flag.

---

Numbers: Intel Xeon 2.3 GHz, 4-vCPU Linux VM; clang 18, Rust 1.97; best of 5 runs
(`python3 bench/run.py --runs 5`, `python3 bench/csv/run.py --runs 5 --only uni,c,rust`).
The word-count program in image 1 was checked to print identical output in all three languages.
