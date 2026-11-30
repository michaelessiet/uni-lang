# Compile performance

How long `uni` takes, and how much memory it holds, as programs grow, measured on generated
projects of up to 200,000 lines; what grew faster than the program and was fixed; what still
grows; and what an edit costs in a build and in the language server.

## How it is measured

[`bench/compile/gen.py`](../bench/compile/gen.py) writes a project (`uni.toml`, `main.uni`,
and files in folders of 20 under `pkg/`) of a given size. Each file is a run of blocks taken
in turn from a mix: a struct with methods and string interpolation, an enum with payloads and
`match`es with guards, a generic struct and function used with four types, an interface with
two implementations used generically and through `Box<any I>`, closures and iterator chains,
async functions with `?`, and `json`, `http` (a router with handlers) and `sql` (values and a
`Box<any sql.Database>`) from the standard library. Each file imports two earlier ones and
calls them, and `main` calls every file, so every function is compiled.

| Project | Lines | Files |
|---|---|---|
| `lines1k` | 1,056 | 5 |
| `lines10k` | 10,660 | 41 |
| `lines50k` | 53,331 | 201 |
| `lines200k` | 207,377 | 501 |

The pathological shapes, each a `main.uni` and one other file:

| Shape | What it is |
|---|---|
| `bigfn` | one function of 5,000 lines: straight-line code, `if`s and `for` loops over 1,600 locals |
| `deep` | expressions nested 200 deep (300 operators inside each other) and blocks nested 100 deep, 20 of each |
| `enum2000` | an enum of 2,000 variants, a third with a payload, and five functions that `match` it exhaustively, one with a guard on each payload |
| `chains` | 100 functions, each with a builder chain of 60 calls and an iterator chain of 40 `map`s and `filter`s |
| `generic300` | a generic struct with three methods and a generic function, each used with 300 struct types |
| `consts` | a constant table of 5,000 `(str, i64, f64)` rows and one of 5,000 numbers |

[`bench/compile/measure.py`](../bench/compile/measure.py) runs on each project, with
`UNI_TIMINGS=1` and a build cache of its own:

- `uni check DIR`;
- `uni build DIR` in debug, with an empty cache (cold), again (warm: the executable is in the
  cache), and after a one-line change to one file (edit: a number in a function that `main`
  reaches, in the middle file);
- `uni build --release DIR` with an empty cache, up to 60,000 lines.

`UNI_TIMINGS=1` makes any command print the time of each phase, added up over files, and the
compiler's peak resident memory (`compiler/src/timings.rs`):

```
$ UNI_TIMINGS=1 uni check bench/compile/out/lines200k
timings:
  lex              171.3 ms  (510 times)
  parse            226.0 ms  (510 times)
  check            616.2 ms
  typeargs          27.4 ms
  moves            190.1 ms
  mono             221.3 ms
  other            145.0 ms
  total           1596.3 ms
  peak rss         452.3 MB
```

The machine is a shared Linux x86-64 virtual machine with 4 cores and clang 18. Other jobs
ran on it at the same time, so single numbers vary by up to a third, most of all the C
compiler's. "Before" is `main` as this work started (with `UNI_TIMINGS` added to it), "after"
is this branch, with the language server's work on the checker merged in between.

## The numbers

Seconds, and the compiler's peak resident memory. "check" is `uni check` on the project's
folder; "edit" is a debug build after a one-line change. Release builds above 60,000 lines
were not run: one 50,000-line program's C at `-O3` already takes clang over a minute.

| Project | | check | debug, cold | debug, warm | edit | release | memory (check / build) |
|---|---|---|---|---|---|---|---|
| `lines1k` | before | 0.26 | 0.54 | 0.03 | 0.23 | 1.90 | 19 / 19 MB |
| | after | 0.04 | 1.44 | 0.04 | 0.25 | 2.24 | 18 / 19 MB |
| `lines10k` | before | 1.75 | 2.08 | 0.04 | 0.41 | 18.6 | 37 / 42 MB |
| | after | 0.10 | 2.37 | 0.04 | 0.29 | 16.6 | 38 / 44 MB |
| `lines50k` | before | 11.5 | 20.0 | 0.23 | 2.30 | 96.7 | 125 / 140 MB |
| | after | 0.44 | 10.8 | 0.13 | 0.92 | 77.9 | 126 / 141 MB |
| `lines200k` | before | 52.9 | 77.3 | 0.94 | 28.5 | | 452 / 499 MB |
| | after | 1.65 | 35.4 | 0.58 | 3.53 | | 452 / 499 MB |

The cold debug builds of 1,000 and 10,000 lines are the C compiler and the compiling of the
runtime (the first build with a cache), which vary from run to run by more than the front end
takes. The generated C is the same before and after for every example and generated project,
so the differences in the C compiler's time are the machine's.

The phases of a cold debug build of `lines50k`, in milliseconds:

| | lex | parse | check | typeargs | moves | mono | codegen | split | runtime | C compiler | link | other |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| before | 73 | 93 | 1,820 | 35 | 44 | 80 | 386 | 227 | 447 | 16,405 | 215 | 165 |
| after | 69 | 77 | 190 | 7 | 32 | 63 | 160 | 158 | 293 | 9,464 | 177 | 104 |

And of `uni check` on the `lines200k` folder, where before each of the 501 files was checked
as a program of its own:

| | lex | parse | check | typeargs | moves | mono | other | total |
|---|---|---|---|---|---|---|---|---|
| before | 2,463 | 3,360 | 36,800 | 1,422 | 2,900 | 2,561 | 3,336 | 52,842 |
| after | 171 | 226 | 616 | 27 | 190 | 221 | 145 | 1,596 |

Checking only `main.uni` of `lines200k`, one program, took 28.9 s before (26.9 s of it in
`check`) and takes 1.4 s.

The shapes, in seconds:

| Shape | | check | debug, cold | edit | release |
|---|---|---|---|---|---|
| `bigfn` | before | 0.69 | 1.26 | 0.93 | 14.5 |
| | after | 0.05 | 0.70 | 0.32 | 8.9 |
| `deep` | before | 0.11 | the C did not compile | the C did not compile | the C did not compile |
| | after | 0.04 | 0.77 | 0.14 | 0.26 |
| `enum2000` | before | 1.88 | 5.12 | 3.26 | 9.29 |
| | after | 0.06 | 1.04 | 0.15 | 4.48 |
| `chains` | before | 0.18 | 2.44 | 0.46 | 3.47 |
| | after | 0.07 | 0.60 | 0.21 | 2.51 |
| `generic300` | before | 0.05 | 3.11 | 0.47 | 11.8 |
| | after | 0.02 | 1.53 | 0.36 | 8.9 |
| `consts` | before | 0.13 | 4.41 | 3.98 | 13.2 |
| | after | 0.05 | 1.35 | 0.98 | 7.7 |

A function of 10,000 lines (`bigfn` made twice as long) took 76 ms in `check` and 1,284 ms in
the move checker before, and takes 18 ms and 33 ms; one of 2,500 lines, 16 and 131 ms before,
5 and 6 ms after.

## What grew faster than the program, and was fixed

Each was found with `UNI_TIMINGS=1` and `perf`, and each is a commit of its own.

- **`uni check` on a folder checked every file as the start of a program**, with all it
  imports, so a project of n files was checked about n times. A file that an earlier program
  of the same project checked without errors is now skipped, unless it has tests or a `main`
  (which only the entry file's check looks at). `main.uni` files go first, so a project's
  program covers its files, and what is found is still shown in the order of the files
  (`cmd_check` in `main.rs`). 50,000 lines: 11.5 s to 0.44 s; 200,000 lines: 52.9 s to 1.65 s.
- **Tables as long as the program, made for every parameter and every `match`.** Whether a
  read-only parameter is passed by value depends on its size, which the checker worked out
  from the field types of every struct and enum, copied for each parameter and closure; and
  each `match` copied every enum's variants for the exhaustiveness check. The language
  server's work, merged during this one, made both copy only the types reached, but still
  into vectors as long as the program's lists of types. The checker now keeps the types a
  size needs by number (`SomeLayouts`, read through `codegen::FieldTypes`). This was 90% of
  checking a large program: `check` of one 200,000-line program went from 26.9 s to 0.5 s.
- **Exhaustiveness looked at every row for every constructor** (`exhaust.rs`). Rows are now
  grouped by the constructor they start with, once per column.
- **The move checker copied and compared its whole state at every branch and loop**
  (`moves.rs`): a vector per kind of fact, as long as the function's locals. The state is
  now held in chunks of 32 locals that copies share until one of them changes a chunk
  (`Locals`); merging keeps a chunk that either side already has, and a write that changes
  nothing leaves its chunk shared. At each assignment it also went through every local for
  the views the change ends; it now looks only at the locals that can point into others.
  `bigfn`: 577 ms to 14 ms; `enum2000`: 1.2 s to 6 ms.
- **Copies made only to walk an expression.** There was only a walker that may change what it
  visits, so `may_leave`, `has_await`, the locals of a `defer`, and the type and call scans of
  code generation and `typeargs` copied the expression or the whole function body first.
  `operands` asked `may_leave` of every later operand for each operand, and the async lowering
  asked `has_await` at each level of an expression. `ir::walk_expr` and the functions beside it
  walk without changing anything; `may_leave` stops at the first block, `match`, `?` or
  `await`, and `operands` works out once which operands have one after them that may leave.
  Code generation of `consts` (an array literal of 5,000 elements): 2.7 s to 11 ms.
- **Code generation copied whole definitions**: each pattern on a variant, each variant and
  struct literal copied its enum's or struct's definition, and a function value's wrapper
  the whole function. Code generation of `enum2000`: 2.1 s to 17 ms.
- **The C names of locals were found by trying every number from 2** for each new `x` (`x_`,
  `x_2`, ...), so a function with k locals of one name cost k squared; the next number is
  now remembered for each name. Locals are also looked up by name in a map of the visible
  ones, not through every scope. A 10,000-line function: `check` 76 ms to 18 ms.
- **Splitting a debug build** went through every declaration and type of the program for each
  unit, and `Source::file_index`, asked for every function and position, through the files
  one by one. Each unit now collects what it uses, and `file_index` is a binary search.
- **Freeing the program** took a fifth of `uni check` on 200,000 lines, just before the command
  ended. The syntax trees and the checked program are now freed on a thread of their own
  (`Freed` in `main.rs`): "other" went from 3.3 s to 0.15 s.
- **Deep expressions did not compile with clang.** Each operator is a call in the C, and clang
  stops at 256 nested parentheses; clang now gets `-fbracket-depth=4096`
  (`compiler/tests/programs/long_sum.uni` is a sum of 300 terms).

One change was tried and taken back: rewriting each function in place during
monomorphization saved 40 ms on 50,000 lines, but the program then held 6 MB more, because
the copy `mono.rs` makes has vectors of exactly their length.

## What still grows, and what is left

From 50,000 to 200,000 lines (3.9 times as many), `uni check` takes 3.8 times as long, a cold
debug build 3.3 times and an edit 3.8 times: nothing measured here grows faster than the
program any more. What is left is large, but in proportion:

- **The C compiler.** It is 85 to 90% of a cold debug build (about 0.2 s per 1,000 lines on 4
  cores, the runtime aside), and nearly all of a release build, which is one C file at `-O3`
  so that clang sees the whole program: 1.5 s per 1,000 lines, and 395 MB for clang at 50,000
  lines. Splitting release builds would make the programs slower, so it is left as it is. The
  generated C is about 150 bytes per line of Uni, standard library included. Generics are
  compiled once per type (`generic300` has 300 copies of each method, and of `drop`, ordering
  and `List` helpers for each type); the C repeats nothing beyond that, and functions nothing
  calls are not generated.
- **An edit costs the whole front end.** After a one-line change a debug build compiles one
  unit, but it lexes, parses, checks and generates the whole program, splits all of it and
  links everything again: 0.9 s for 50,000 lines and 3.5 s for 200,000 (lexing 0.25 s,
  parsing 0.35, checking and the move checker 0.6, code generation 0.8, splitting 0.45,
  linking 0.4, the rest 0.6).
- **A warm build**, whose executable is in the cache, still reads, lexes and parses every
  file to find the imports and hash the program: 0.58 s for 200,000 lines.
- **Memory** is about 2.2 KB per line: the syntax trees are 220 MB of the 452 MB of checking
  200,000 lines, and the checker's tables and the typed program most of the rest. An
  `ast::Stmt` is 264 bytes, an `ir::Stmt` 400, and an expression 112 in both; boxing their
  large variants would make them smaller, at the cost of changing most of the compiler.
- **Within one function**, the move checker still compares chunks of its state at each loop
  and branch: 33 ms for a 10,000-line function.

## An edit: incremental builds and the language server

**Builds.** The build cache keeps the executable, keyed by a hash of every source file, and an
object file per unit, keyed by a hash of its C. After an edit only the units whose C changed
are compiled, usually one; everything before the C compiler runs on the whole program, as
above.

**The language server.** [`bench/compile/lsp_edit.py`](../bench/compile/lsp_edit.py) opens the
middle file of `lines50k`, changes one line, and times the errors for it;
[`bench/lsp/measure.py`](../bench/lsp/measure.py) does the same on the language server's own
50,000-line project of 50 files, with hover and completion. Medians of 10 rounds:

| | `lines50k`: errors after an edit | `bench/lsp` project: errors after an edit | completion after an edit |
|---|---|---|---|
| before (with the language server's work merged) | 610 ms | 308 ms | 169 ms |
| after | 560 ms | 304 ms | 156 ms |

The language server's project does not have the shapes fixed here (its own work had already
removed what it ran into), so it gains little; `lines50k`, with 201 files, `match`es and the
standard library, gains 10%. Of the 560 ms, 72% is checking the whole program again, 8%
loading it (unchanged files are not parsed again), 8% the move checker, 8% working out for
the index what may follow `json.`, `http.` and `sql.` (`Checker::index_static_dot` formats
the signature of each function for each use), and 7% freeing the previous program, which the
server does on the thread that answers.

**Reusing the check of unchanged modules** would be sound with the right key, but it is not
something this checker can do behind its current functions:

1. The checker numbers every struct, enum, function, interface and constant across the whole
   program in the order the modules are read, and makes generic instances in the order it
   meets them. A module's typed program refers to those numbers (`FnId`, `Ty::Struct(id)`,
   `Ty::Enum(id)`), so it stays valid only while every module before it declares the same
   items and the same instances appear in the same order. Reuse needs numbers that are stable
   within a module, renumbered when modules are put together, through `ir.rs`, `mono.rs` and
   `codegen.rs`.
2. What a module's check finds depends on more than its own text: on the signatures and public
   types of what it imports, and of what those import where public types mention them; and on
   facts gathered across the program as checking goes, such as the `from` conversions
   (`check_froms`), the types printed anywhere (`display_types`), the type arguments of
   methods (`method_targs`) and whether anything is async. A module's key would be its text,
   the public interface of everything it imports, directly or not, and those facts.
3. The move checker checks each closure after the function that makes it, with what that
   function found about its captures (`moves::Shared`), and `typeargs` works on the whole
   program: both would need the same.
4. In the language server, the index for hover and completion is filled while checking, so a
   module that is not checked again would need its index entries kept, at their new offsets.

So the checker would have to keep, for each module, its tables (`FnInfo`, `StructInfo` and
the rest) and its typed functions with numbers relative to the module, and load them instead
of checking. That is a redesign of `check.rs` (11,000 lines, which others are changing at the
same time), not a change behind the existing functions, and it was not done. Smaller steps, in
the order of what they would save on an edit of 200,000 lines: generate C only for the modules
whose typed program changed (code generation and splitting are a third of an edit); in the
language server, free the previous analysis on its other thread and work out a standard
library module's members once rather than for each use.

## The guard in CI

[`bench/compile/ci_guard.py`](../bench/compile/ci_guard.py) runs in the Linux job of
[CI](../.github/workflows/ci.yml) after the tests. It times, best of three, a debug build of
`lines1k` (the baseline: mostly the C compiler, so it says how fast the runner is), `uni check`
of `lines10k` and `lines50k`, and a debug build of `lines50k` with the time of its front end,
and fails when a ratio goes over its limit:

| Ratio | Limit | Now | Before these fixes |
|---|---|---|---|
| `uni check` of `lines50k` / baseline | 3 | 0.8 to 1.2 | 21 |
| `uni check` of `lines50k` / of `lines10k` | 10 | 3.5 | 6.6 (11 for one program) |
| front end of the `lines50k` build / baseline | 3 | 0.6 to 1.3 | 4.0 |
| debug build of `lines50k` / baseline | 80 | 17 to 24 | 37 |

The limits are several times what the compiler takes now, so noise does not trip them. The
first and third are below what it took before these fixes, so the quadratic behaviour above
would; the second catches a front end that grows faster than the program within one
program; the fourth is loose on purpose, since that build is mostly the C compiler, whose
speed varies the most between runners. The guard takes about a minute on the 4-core machine.
