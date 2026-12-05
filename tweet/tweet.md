# Tweet thread

Attach images 1, 2 and 3 to the first tweet, in that order.

## 1/3

Uni reads like TypeScript and runs like C.

Same program in Uni, Rust and C: 19, 20 and 87 lines.

Benchmarks: matches or beats C on all 5 kernels, 23% faster on allocation.
50 MB CSV job: Uni 520 ms, Rust 576 ms, C 829 ms. Same memory as C.

github.com/michaelessiet/uni-lang

## 2/3

How? Uni compiles to plain C, so clang optimizes it like hand-written C. Memory is freed when its owner goes out of scope, with no garbage collector. Bounds are checked in every build, and a `for` loop checks its range once, before it starts.

## 3/3 (optional: a good story for engagement)

Found while making these: Uni's fib ran 27% slower than C with identical machine code. The cause? It started 16 bytes past a 64-byte boundary. Uni now aligns every function, and C gets the same flag in the benchmark. fib: 0.98x C.

---

Numbers: Intel Xeon 2.3 GHz, 4-vCPU Linux VM; clang 18, Rust 1.97; best of 5 runs
(`python3 bench/run.py --runs 5`, after the alignment fix, `python3 bench/csv/run.py --runs 5 --only uni,c,rust`).
The word-count program in image 1 was checked to print identical output in all three languages.
