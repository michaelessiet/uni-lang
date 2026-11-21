# The CSV benchmark

A test of speed and memory on everyday work: making text, reading a file,
parsing numbers, hash maps, sorting, loops and threads.
[`examples/25_csv_benchmark.uni`](../../examples/25_csv_benchmark.uni) is the
Uni program; this folder has the same program in C, Rust, Go and Python, and
a script that runs them all.

```
uni run --release examples/25_csv_benchmark.uni        # Uni alone: 50 MB
python3 bench/csv/run.py                               # all five, side by side
python3 bench/csv/run.py --mb 200 --runs 5 --only uni,c,rust
```

## What it does

| Phase | Work |
|---|---|
| `generate` | Builds the file's text in memory: rows of `id,name,category,quantity,price,n` from a fixed-seed random generator, until it reaches the size asked for (about 1.4 million rows for 50 MB) |
| `write`, `read` | Writes the text to a file and reads it back |
| `parse` | Splits lines and fields, parses the integers and decimals into columns, hashes every name, and groups rows by category in a hash map keyed by text |
| `sums` | Total, minimum, maximum, mean, and the sum of quantity × price |
| `groups` | Orders the categories by revenue |
| `sort` | Sorts a copy of the price column, for the median and the 99th percentile |
| `fibonacci` | The Fibonacci number of each row's `n` (0 to 90) by counting up, summed |
| `recursion` | `fib(35)` by the textbook recursion: about 30 million calls |
| `threads` | A sum of products on one thread, and again split over four |

Every program prints the same results (the script checks this and fails if
they differ), then the milliseconds each phase took and the most memory it
held at once.

## Results

A 4-core Intel Xeon at 2.1 GHz, Linux, clang 18, rustc 1.97, Go 1.24,
Python 3.13; fastest of 5 runs, milliseconds:

| Phase | Uni | C | Rust | Go | Python |
|---|---:|---:|---:|---:|---:|
| generate | 175 | 537 | 335 | 376 | 9472 |
| write | 12 | 21 | 19 | 16 | 47 |
| read | 40 | 22 | 35 | 45 | 51 |
| parse | 254 | 209 | 247 | 373 | 2125 |
| sums | 4 | 3 | 5 | 4 | 128 |
| sort | 126 | 221 | 57 | 168 | 346 |
| fibonacci | 27 | 29 | 26 | 43 | 1487 |
| recursion | 26 | 29 | 22 | 53 | 1015 |
| threads | 3 | 3 | 4 | 3 | 170 |
| **total** | **669** | **1076** | **751** | **1083** | **14846** |
| peak memory (MB) | 105 | 105 | 100 | 194 | 307 |

How to read this:

- **Memory.** Uni holds exactly what C holds: the file's text and three
  columns. Nothing is kept per row beyond the numbers; names and categories
  are read in place as views of the text.
- **Where Uni is ahead of C.** `generate` and `sort`. The C program uses
  `sprintf` and `qsort`, as most C does. Uni formats numbers with its own
  exact integer code and writes interpolated text straight into the string
  being built, and its `sort` is generated for the element type, so
  comparisons are inlined. Hand-tuned C could match both.
- **Where Uni is behind.** `read` checks that the file is valid UTF-8, which
  C does not do. `parse` goes through `lines()`, `split(",")` and checked
  number parsing with error results; C's `strtoll` and `strtod` on raw
  pointers are a little faster. Rust's sort is twice as fast as Uni's.
- The loops (`sums`, `fibonacci`, `recursion`, `threads`) compile to the same
  machine code as C's.

These are one machine's numbers on one workload. The kernels in
[`bench/`](../README.md) compare Uni with C more strictly.

## What the benchmark changed in Uni

Writing it found four things worth fixing, all now in the compiler and
runtime:

- `text.push("{a},{b}\n")` made a temporary string for every call. It now
  writes its pieces straight into `text`.
- Integers and fixed decimals (`{x:.2}`) went through `snprintf`. They now use
  integer arithmetic that rounds exactly as `printf` does (checked against it
  on 3 million values), several times faster.
- `list.sort()` called `qsort` with a comparison function. It is now a merge
  sort generated for the element type, about twice as fast, and it keeps
  equal elements in order.
- Checking text for UTF-8 took one byte at a time; it now skips plain ASCII
  eight bytes at a time.
