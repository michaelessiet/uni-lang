# The Uni compiler

`uni` turns a program's `.uni` files into C and hands it to the system C
compiler: a release build as one C file, a debug build as one C file per Uni
file, each compiled only when it changed ([how a program is built](#how-a-program-is-built)).
It is written in Rust with no dependencies.

```
cargo build --release          # builds compiler/target/release/uni
cargo test                     # the acceptance tests below
```

From the repository root:

```
compiler/target/release/uni run examples/01_hello.uni
compiler/target/release/uni check --json examples/errors/naming.uni
compiler/target/release/uni build --release --cpu native bench/uni/bench.uni -o bench
python3 bench/run.py           # finds compiler/target/release/uni and applies the C-parity gate
```

## Commands

| Command | Does |
|---|---|
| `uni run FILE.uni [ARGS...]` | Build in debug mode and run; exits with the program's status |
| `uni run:ios [DIR] [--device NAME]`, `uni run:android` | Build the project as an app, install it on a phone, simulator or emulator found or started for you, open it and show its output; iPhones are signed with a profile found or made through Xcode (`devices.rs`, `provision.rs`, [guide](../docs/guide/building.md#phones-simulators-and-emulators)) |
| `uni dev:ios`, `uni dev:android` | The same, built, installed and opened again whenever a file changes |
| `uni devices [--ios\|--android]` | List the phones, simulators and emulators, and which are running |
| `uni build FILE.uni [--release] [--cpu native] [-o PATH]` | Build an executable (`-o` makes its folder if needed) |
| `uni build FILE.uni --emit-c [-o PATH]` | Write the generated C instead (`-o -` for standard output) |
| `uni build DIR --app [-o NAME.app]` | A macOS application bundle, from the `[app]` table of `uni.toml` ([guide](../docs/guide/building.md#macos-apps)) |
| `uni build DIR --app --target android [-o NAME.apk]` | An Android APK, from the `[app]` and `[app.android]` tables, signed with the debug key or a keystore ([guide](../docs/guide/building.md#android-apps)) |
| `uni build DIR --app [--sign ID] [--dmg] [--notarize]` | The bundle signed with a Developer ID, in a disk image, notarized ([guide](../docs/guide/building.md#signing-disk-images-and-notarizing)) |
| `uni check [PATHS] [--json]` | Report errors without building (SPEC.md section 18) |
| `uni check [PATHS] --target SYSTEM`, `--all-targets` | Check for another system, or for all five, with their `@target` declarations and files named for them, as `notify.macos.uni` (SPEC.md section 12.2) |
| `uni test [PATHS] [--filter TEXT] [--jobs N] [--timeout SECS] [--format json\|junit] [--list] [--fail-fast] [--changed] [--coverage]` | Build the `test` blocks and doc tests in debug mode and run each test in a process of its own, several at a time (`testrun.rs`, SPEC.md section 20) |
| `uni bench [PATHS]` | Build the `@bench` functions in release mode and time them (`testrun.rs`) |
| `uni doc [PATH] [-o DIR] [--std] [--format html\|json]` | Write documentation from `///` and `//!` comments, as HTML or as one JSON file (`doc.rs`) |
| `uni fmt [PATHS] [--check]` | Rewrite files in the canonical format (`fmt.rs`) |
| `uni fix [PATHS]` | Apply every safe fix, in every file it touches, until none is left |
| `uni explain [CODE]` | Describe an error code (`explain.rs`), or list every code |

| `uni new`, `add`, `remove`, `update`, `fetch`, `deps` | The package manager (SPEC.md section 12.1, `pkg.rs`) |

Paths are files and folders and default to the current folder; SPEC.md section
19 says how folders are walked. The formatter works on tokens, so it keeps
comments and line breaks; it refuses to write a file whose tokens would change.
Every `uni explain` example is a test: the wrong program must fail with exactly
its code, and the right one must compile and be canonically formatted.

Debug builds use `-O0` (and `-g` with `uni build -g`) and contain the checks of SPEC.md section 15. Release
builds use `-O3 -ffp-contract=off -falign-functions=64`, the same flags `bench/run.py` gives the C
reference, and `-ffile-prefix-map` so they hold no path of the machine;
`--cpu native` adds `-mcpu=native` on ARM and `-march=native` on x86.

The C compiler is `$UNI_CC` if set, otherwise the first of `clang`, `cc` and
`gcc` that runs. `$UNI_CFLAGS` adds flags (programs are always built with
`-pthread`). `--sanitize`, `--static` and `--target` choose another compiler
when the usual one cannot do it (`src/toolchain.rs`, and
[docs/guide/building.md](../docs/guide/building.md)). The compiler's own output
is checked with sanitizers this way:

```
uni run --sanitize=address,undefined examples/11_ownership.uni
uni run --sanitize=thread examples/21_async.uni
```

## What it supports

Every runnable example except the ones listed below, all of `examples/errors/`,
and `bench/uni/bench.uni`:

- Bindings, `mut` names for places (mutable views), top-level constants,
  every operator of section 6, `as`, literal typing from context, wrapping
  operators.
- `if`/`match` as statements and values, `while`, `for` over ranges (with
  `.step`), arrays, lists and slices, `for i, x`, `for mut x`, `break`,
  `continue`, `assert`, `panic`.
- Functions with default and named arguments, `mut` and `own` parameters,
  tuples, recursion.
- Structs with defaults and methods (`self`, `mut self`, `own self`, static);
  enums with and without payloads; exhaustive `match` with literal, variant,
  tuple, `_` and `|` patterns, and `if` guards.
- `T?`, `??`, `if const`, `?`, `!`; `Result<T>`, `Result<T, E>`, `error(...)`,
  `Ok`/`Err`, `is_ok`/`is_error`, and a failing `main`. `?` converts an error
  to `Error` through `Display`, or to another type through its `from`
  functions; the conversion is a second part of the `Try` node, generated on
  the error path only.
- Ownership: moves, `.copy()`, drops at scope end and on every early exit,
  `Box<T>`, `Box<T>?` as a nullable pointer.
- `String`, `str` (slicing, indexing, `len`, `find`, `trim`, `starts_with`,
  `contains`, `to_upper`, `split`, `lines`, `chars`, `bytes`, ...), `T.parse`,
  `List<T>` (`push`, `pop`, `insert`, `remove`, `swap`, `reverse`, `sort`,
  `contains`, `filled`, `with_capacity`), fixed arrays and slices.
- `Map<K, V>` and `Set<T>`: insertion-ordered hash tables (`runtime_map.h`,
  included only in programs that use them), with literals, `map[key]`,
  `get_or_insert`, iteration and printing. Each key type gets its own hash and
  lookup code; lookups on `String` keys take a `str` and allocate nothing.
- `unsafe` blocks and `unsafe fn`, raw pointers (`*T`, `&x`, `p.*`, `p[i]`,
  `p.field`, `null`, casts), `alloc<T>`, `free`, `size_of<T>`, `Arena`, and
  `defer`, which runs on every way out of its block and when a task is
  cancelled.
- `import c "header.h" [link "lib"] [as name]`, `extern fn`, `c"..."`
  strings and `text.to_c()`. Declarations are read from clang's own parse of
  the headers (`cimport.rs`): each `c.name` the program writes is probed in
  one small C file, `clang -ast-dump` gives its type, and the typedefs it
  lists resolve names such as `size_t` and `FILE`. Reading headers needs
  clang even when `UNI_CC` is another compiler. Calls are emitted exactly as
  written in C, so they cost nothing extra. An `extern fn` gets its own C
  name bound to the symbol with an assembler label, so it never conflicts
  with a header's declaration of the same function.
- C callbacks and structs (SPEC.md section 14, decision 0012): `extern fn(A): R`
  function pointer types, read from headers too; a function's name or a closure
  that captures nothing where one is expected; calls through them in `unsafe`;
  `@export fn` and `@export("symbol")`; C structs and unions by value, with
  field access, literals and printing (the dump also lists every record the
  headers define, with its fields); and `extern struct`. An exported function,
  or one used as a C function pointer, gets a small C function with C's
  conventions that calls it (`uni_export_NAME`, bound to the symbol with an
  assembler label, or `uni_cfn_NAME`), so a large struct reaches it by value.
- Programs of several files (`import shapes.circle`, `import a.b as x`,
  `import a.b.{p, q as r}`, `pub` items, fields and methods), found from the project root (the folder
  with `uni.toml`, or the entry file's folder) by `modules.rs`. All files are
  held as one `Source`, so a span from any file is a plain offset; each file's
  items live in their own scope in the checker and get a prefix in C
  (`shapes_circle__Circle`). Debug traps name the file they are in.
- Packages from git (`import pkg json.parser`), chosen by minimal version
  selection (`pkg.rs`): requirements are followed from the project through
  every package's `uni.toml`, each version visited is unpacked from a local
  mirror with `git archive`, and the highest minimum of each dependency wins.
  `uni.lock` records every visited version's commit and file hash, so a second
  resolution needs neither the network nor git's tags. `toml.rs` reads the
  subset of TOML these files use and `sha256.rs` hashes package files.
- Editions and version requirements (`edition = "2026"`, `uni = ">=0.1"` in
  `uni.toml`, `edition.rs`), read with every package's manifest; each module
  carries its package's edition and features to the checker. `@deprecated`
  and `@experimental` (`check/stability.rs`) warn at uses in other files
  (W0002, W0003), with `uni fix` writing a deprecated item's `replace`.
- The `io`, `fs` and `os` modules (`runtime_std.h`, included only in programs
  that use them), on POSIX: files with `stdio`, directories with `dirent`.
  Each runtime function reports success and writes its value and error
  message through pointers, and the generated code wraps them in a `Result`.
- The modules written in Uni, in `std/` and listed in `STD_SOURCES` in
  `modules.rs`: `random`, `date`, `json`, `encoding`, `crypto`, `regex`,
  `args`, `log`, `template`, `compress`, `process`, `net`, `http`, `sqlite`,
  `sql`, `postgres`, `mysql`, `redis`, `bson` and `mongodb`. They are compiled with the program like its own files; only they
  may use the internal `sys` module, whose functions are in `runtime_std.h`.
  `docs/std/` describes them. `process` runs `process.run` and
  `process.output` with `posix_spawnp`, and `process.command` with `fork` and
  `execve`, with pipes the event loop reads and writes and, on Linux, a pidfd
  it waits on. OpenSSL, zlib and libsqlite3 are loaded with `dlopen` the first
  time they are needed, so programs build and run without them until then
  (`UNI_LIBSSL`, `UNI_LIBCRYPTO`, `UNI_LIBZ` and `UNI_LIBSQLITE3` name the
  files). A database's statements run on the `spawn` pool one at a time, in
  the order they were asked for: a channel holding one value is the
  connection's lock, and a transaction holds it from `begin` to the end.
- `for` over iterator chains (`for word in text.split(" ")`), maps
  (`for key, value in map`) and sets, and tuple bindings
  (`for (i, x) in items.iter().enumerate()`).
- Printing and interpolation of every supported type, with the format specs,
  in one-line strings and in multi-line ones (`"""`).
- `import math` (`sqrt`, `abs`, `floor`, `ceil`, `round`, `pow`, `sin`, `cos`,
  `tan`, `exp`, `ln`, `min`, `max`, `PI`, `E`, `TAU`, `INF`) and
  `import os` (`os.args()`).
- `@reorder`, `@inline`, `@noinline`; `test` blocks.
- Generic functions, structs and methods with bounds (`<T: Shape + Ord>`), type
  arguments inferred from the arguments, closure results included, or written
  out (`largest<i64>(xs)`, `db.transaction<i64>(body)`), one compiled copy per
  set of type arguments.
- Interfaces, `implements`, and `Box<any I>` with one method table per
  concrete type. Interface methods may be `async fn` or `@blocking` and have
  defaults; a generic method implements one with the type arguments that make
  it match. `Eq`, `Ord` and `Hash` hold automatically for types whose parts
  have them, so `<`, `sort` and `T: Ord` work on structs, tuples and enums.
- Returned views (`fn longest(tracks: [Track]): &Track`), compiled to a
  pointer into the caller's data.
- Closures, `fn(A): R` values and trailing blocks (`repeat(3) { ... }`).
  A block after a call whose last parameter is a `List<T>` is a children block,
  one element per line with `if`, `match`, `for` and `while` inside, built as
  one pre-sized list (`List.of() { ... }` gives it as a value).
- Implicit members: a variant or a PascalCase constructor (a static function
  returning its own type) written without its type where the type is expected
  (`align: Center`, `return Sent`, `wait(Seconds(5))`), and fields of function
  type called as methods (`listener.on_event(e)`).
- Component types, with the experimental `ui` module (SPEC.md section 11.1):
  a struct that implements `ui.Component` is called like an element where a
  `ui.View<P>` is expected, through a constructor derived from its fields
  (`check/components.rs`); `@state` fields; and three methods the compiler
  writes for each component as Uni text parsed into its struct before checking
  (`components.rs`), so the framework can keep it without knowing its type.
  A closure passed to an ordinary parameter is borrowed: it uses the variables
  around it in place and can modify them. One that is returned, stored or bound
  to a name is owned: it moves or copies what it captures into one allocation,
  made only if it captures anything.
- Iterator chains: `iter()`, `map`, `filter`, `enumerate`, then `to_list()`,
  `sum()`, `count()`, `any(...)` or `all(...)`, compiled to a single loop with
  the closures written out in place. `List` adds `sort_by` and `retain`.
- `shared T`, `shared mut T`, `weak T` and `weak mut T`, with `weak h`,
  `w.get()`, `ref_count` and `same`. Taking a handle copies it (one count
  update) unless the variable is never used again, in which case it moves.
  `shared mut` data changes through any handle; `shared` data never does.
- `async fn`, async closures (in generic functions too), `await`, `Task<T>`
  (`cancel`, `is_done`), `spawn`, `@blocking` and `import time` (`sleep`,
  `sleep_blocking`, `now_ms`). Each async function
  becomes a frame struct holding its locals, a constructor that starts the
  task, and a poll function that resumes at a `switch` on the last `await`.
  One event loop on the main thread runs them (`runtime_async.h`, included
  only in programs that use async); `spawn` runs closures on a pthread pool
  with one worker per core. `shared` counts are atomic only for types whose
  handles a spawned closure captures or returns. Cancelling a waiting task
  runs its cleanup at once, inner tasks first; detached tasks still running
  when `main` ends are cancelled too.

Not yet, each reported as `E0900` rather than miscompiled: generic
interfaces, the `Iterator` interface, `&mut T` returns,
nested tuple bindings, array fields and bit-fields of C structs, and Windows. Every runnable example compiles. Trailing blocks and
children blocks need parentheses before them (`row() { }`).

Known gaps in checking:

- The view rules of section 10.3 are partly enforced: views cannot be stored in
  fields (E0302), and a function cannot return a view of its own locals or of a
  temporary (E0304, E0306), but an owner is not yet frozen while a view of it is
  in use.
- Closures cannot be copied (E0138), nor values whose type has `drop` and no `copy`
  (E0311), so neither can be boxed as `any I`, whose box can be copied.
- Inside a generic function a type parameter may stand for an owned type, so it
  follows the rules for owned values: a read-only `T` parameter is returned with
  `.copy()`, and using a moved `T` is an error even if every caller passes a
  number.
- In a debugger (`uni build -g`) a local `total` appears as `total_`, and the locals of an
  `async fn` are fields of its frame, `F->total_`.

## Errors

Codes follow SPEC.md section 18. The first eight have worked examples in
`examples/errors/`; the rest follow the same format.

| Code | Problem |
|---|---|
| E0001 | Syntax error |
| E0003 | A name is in the wrong case (safe fix: rename every use) |
| E0006 | Unknown or unsupported attribute, or one with the wrong arguments |
| E0101 | Type mismatch |
| E0102 | Wrong number of arguments or pattern fields |
| E0103 | Unknown field, method, variant or parameter |
| E0104 | An operator or method used on the wrong type |
| E0105 | A literal does not fit its type |
| E0106 | Missing struct field |
| E0107 | A type cannot be inferred (`None`, `[]`, `List.new()`) |
| E0109 | `self` method called as static, or the reverse |
| E0110 | Unknown name (suggestions: the closest name, or `module.name` for a name of the standard library) |
| E0111 | Unknown type |
| E0112 | A name declared twice |
| E0113 | An enum with no variants |
| E0114 | `self` outside a method |
| E0115 | Wrong number of type arguments |
| E0116 | `Result<T, T>` needs explicit `Ok`/`Err` |
| E0117 | A `Result` silently dropped |
| E0118 | A `Result` used where its value is expected |
| E0119 | A type that contains itself |
| E0120 | A top-level constant not known at compile time |
| E0121 | `?` with an error type it cannot convert (no `Display` for `Error`, no `from` for a custom type) |
| E0122 | `if` used as a value without `else` |
| E0125 | An optional used where its value is expected |
| E0126 | A format spec on the wrong type |
| E0130 | A type does not meet a bound, or an operator needs a bound (suggestion: add it); a map key or set element that cannot be hashed |
| E0131 | A type that `implements` an interface is missing one of its methods (suggestion: add the missing methods) |
| E0132 | A method whose signature differs from its interface |
| E0133 | `any I` outside a `Box`, or an interface used as a type |
| E0134 | An interface method without `self` |
| E0135 | An iterator chain that is never finished |
| E0136 | A closure with the wrong number of parameters |
| E0137 | A component type whose `view` is missing or is not `fn view(self): ui.View<C>` |
| E0138 | Copying a value that holds a closure, or boxing one as `any I` |
| E0141 | A `drop` method that is not `fn drop(mut self)`, or a `copy` of a type with `drop` that is not `fn copy(self): T` |
| E0140 | A `match` guard that moves a value |
| E0145 | `Type.from(value)` that fits none, or several, of the type's `from` functions |
| E0148 | A variant or constructor written without its type that both sides of an expected `Result<T, E>` have (suggestions: write either type) |
| E0158 | One mutex locked twice in one statement |
| E0201 | Modifying a `const` binding (safe fix: `var`) |
| E0202 | A `mut` parameter passed without `mut` (safe fix) |
| E0203 | `mut` at a call whose parameter is not `mut` (safe fix) |
| E0204 | Modifying a read-only parameter |
| E0205 | Assigning to or passing as `mut` something that is not a place |
| E0206 | Modifying through a view |
| E0207 | `for mut` over a range |
| E0208 | A `mut` argument, or a closure argument that changes a value, overlapping another argument; an operand changing what an earlier one points into |
| E0209 | Modifying a variable an owned closure captured |
| E0210 | Modifying data inside a `shared` (not `shared mut`) value |
| E0211 | A `var` that copies a value out of `map.get_or_insert` |
| E0212 | An owner used while a mutable view of it is in use |
| E0213 | `mut name = ...` on something that is not a place |
| E0214 | A mutable view into `shared mut` data used after `await` |
| E0301 | Use of a moved value |
| E0302 | A view type stored in a field |
| E0303 | Moving out of something borrowed (suggestion: `.copy()`) |
| E0304 | Returning a view of a local or a temporary |
| E0305 | A view variable given an owned value, or assigned a temporary or a value of a block nested inside its own |
| E0306 | A function returning `&T` that returns something no parameter refers to |
| E0307 | An owned closure capturing a view |
| E0310 | Moving a field or a `match` binding out of a value whose type has `drop` |
| E0311 | Copying a value whose type has `drop` and no `copy`, or that holds one |
| E0315 | A view type given to generic code that keeps values of it: in a task, an owned closure or a `shared` value |
| E0316 | A type that cannot be copied given to generic code that copies values of it |
| E0317 | A returned view into a `shared mut` object |
| E0401 | `match` does not cover a case (suggestion: an arm for each missing case) |
| E0402 | A function that does not return on every path |
| E0403 | `break` or `continue` outside a loop |
| E0404 | `?` in a function that cannot return the failure |
| E0405 | `return` inside a trailing block or an iterator closure; an assignment, `return`, `defer`, `select`, `await`, or a `break` or `continue` that leaves it, in a children block |
| E0406 | `?` inside `defer` |
| E0407 | A line of a children block whose value is neither the list's element type nor `void` |
| E0408 | A component type called where no `ui.View` is expected |
| E0409 | A component placed by a parent changing one of its props |
| E0501 | Unknown module, or a missing file for `import a.b` |
| E0502 | No `main` |
| E0503 | `main` with the wrong signature |
| E0504 | A module used without `import` (safe fix) |
| E0505 | Unknown item in a module (suggestion: the closest name) |
| E0506 | A private item used from another file (safe fix: add `pub`, for files of the project) |
| E0507 | `import pkg name` with no dependency `name` in `uni.toml` |
| E0508 | A private field, method or static function of a type used from another file (safe fix: add `pub`), or a struct literal there that cannot give a private field |
| E0509 | No file of an imported module for this system, or two group files for it (`notify.unix.uni` and `notify.desktop.uni` on Linux) |
| E0510 | A path given to `assets.read`, `assets.text` or `ui.asset` that is not written out, is not inside the `assets` folder, names a folder, or names no file there (suggestion: the nearest file); a `ui.asset` path that is not a PNG |
| E0601 | A raw pointer operation, `alloc`, `free`, `Arena` or a call through a C function pointer outside `unsafe` |
| E0602 | Calling an `unsafe fn` or `extern fn` outside `unsafe` |
| E0603 | A C name the headers do not declare, or whose type Uni cannot express; a field of a C struct Uni cannot reach |
| E0604 | C headers that cannot be read (missing header, or clang not installed) |
| E0605 | A type an `extern fn`, `@export fn`, `extern fn(...)` type, `extern struct` or variadic C argument cannot take |
| E0606 | A C struct the headers only declare, used by value instead of behind a pointer |
| E0607 | A closure that captures, a `fn` value, or a function C cannot call, where a C function pointer is expected |
| E0701 | `await` outside an `async fn`, or inside a closure |
| E0702 | Calling a blocking function from one not marked `@blocking` (safe fix) |
| E0703 | An `async fn` that blocks, or is marked `@blocking` |
| E0704 | Calling an `async fn` (or `time.sleep`) outside async code |
| E0705 | An `async fn` parameter it cannot keep: `mut`, a view, or owned without `own` |
| E0706 | A `spawn` argument that is not a closure literal, or captures or returns what cannot cross threads |
| E0707 | `await` in a part of an expression that may not run |
| E0708 | `await` on something that is not a task |
| E0714 | A `select` arm that waits for something `select` cannot wait for, a second time limit, or a `select` with no arms |
| E0900 | A feature this compiler does not support yet |
| W0001 | Warning: a number interpolated on its own, as in `"\\d{4}"` (safe fix: `\{4\}`) |
| W0002 | Warning: a use of a `@deprecated` item, with its message (safe fix when it names a `replace`) |
| W0003 | Warning: a use of an `@experimental` item, or an import of an experimental standard library module (suggestion: `@experimental import`) |
| W0004 | Warning: a package in edition `next`, which may still change |

Warnings (`W` codes) are shown as `warning[W0001]` and never stop a build;
`uni fix` applies their safe fixes.

A debug-build check that fails prints `panic: <what happened>` and the
`--> file:line:col` of the operation to standard error, and exits with status
101. Inside `uni test` it fails only the current test.

## How it works

| File | Stage |
|---|---|
| `lexer.rs` | Tokens, the newline rules of section 3, string interpolation, the indentation of multi-line strings; comments too, for `fmt.rs` |
| `parser.rs` | The grammar of section 23 into `ast.rs` |
| `check.rs` | Names, types, literal typing, implicit conversions and naming rules; lowers to the typed IR in `ir.rs`, where every move, view and conversion is explicit |
| `exhaust.rs` | `match` exhaustiveness |
| `moves.rs` | Use after move, flow-sensitive and per field, one function at a time |
| `mono.rs` | Copies every generic function and struct once per set of type arguments, resolves interface calls on type parameters, and records method tables |
| `codegen.rs` | C following section 17; `runtime.h` is included at the top of every program |
| `units.rs` | A debug build's C as several C files (below) |
| `units/reach.rs` | What each test can reach in that C, as a hash, for `uni test --changed` |
| `objects.rs`, `cache.rs` | Compiling those in parallel, the object files and executables kept in the build cache, linking |
| `diag.rs` | The error format: text and JSON |

## How a program is built

The front end checks and generates the whole program every time; it takes tens of
milliseconds. The C compiler is the slow part, so what reaches it depends on the build.

**Release builds** (`--release`, `--checked`), programs that `import c`, and every build
with `UNI_NO_CACHE=1` or `UNI_SPLIT=0`, are one C file (`--emit-c` writes it): the runtime,
the types, the declarations, the helpers and the functions. The C compiler sees the whole
program, which a release build's speed needs; splitting it would stop it inlining across
files (`UNI_SPLIT=1` forces a split release build, for measuring only).

**Debug builds** (`uni run`, `uni build`, `uni build -g`, `uni test`, `uni run --watch`)
are several C files, called units, each compiled to an object file kept in the build cache
by a hash of its C, the C compiler and its flags (`units.rs`, `objects.rs`):

| Unit | Holds |
|---|---|
| one per Uni file of the program | the file's functions, its closures and the copies of its generic functions; a file over 48 KB of C is shared out among 2, 4, ... units |
| `<std>` | the standard library's functions the program reaches, shared out among units of up to 64 KB |
| `<helpers>` | drop, copy, print, hash and compare functions for each type, method tables, and the C `main`, shared out in the same way |
| the runtime | `runtime*.h`'s functions and its state (`uni_rt.o`), compiled once per C compiler and flags |

- Where a file, the standard library or the helpers are shared out among several units, a
  function goes to the unit its C name hashes to, so a function that changes leaves the
  other units' C as it was. Their number is a power of two and changes only when the C
  doubles or halves.
- Each unit has only the declarations it uses: its text is scanned for identifiers, and the
  prototypes and types it names (and the types those name) are written before it, in the
  order the whole program has them. A unit's C therefore changes only when its own code or
  something it uses changes, and the object file of an unchanged unit is taken from the
  cache. A changed string, a new local, or a moved line in one file compiles that file's
  unit and links.
- Every unit starts with the same header, `uni_rt.h`: the runtime's types and macros, and
  declarations of its functions, which `uni_rt.o` defines (the `static` of each top-level
  runtime function is taken off as the two are written). With clang it is precompiled
  (`uni_rt.pch`), so a unit costs little more than its own code. Functions one
  unit defines and another calls have external linkage: a unit's top-level `static`
  declarations lose `static`. C names are already unique across the program.
- The runtime's mutable state is defined once, in `uni_rt.o`, and declared `extern` in the
  units: every such variable is written `UNI_GLOBAL` (the rule at the top of `runtime.h`).
  `uni dev` uses the same macro for the state its libraries share with the host.
- Units that need compiling are compiled in parallel, largest first, one C compiler per
  core, and linked with the same flags (so sanitizers bring their runtimes).
- `@inline` functions called from another unit are not inlined there: debug builds are
  `-O0`, which does not inline anyway.

The build cache keeps the executable too (`cache.rs`): an unchanged program is not even
split. `UNI_BUILD_LOG=1` prints what each build compiled and what it reused:

```
$ UNI_BUILD_LOG=1 uni build examples/24_notes_service
build: reused the runtime
build: split the C into 16 files in 4ms
build: compiled examples/24_notes_service/web/api.uni in 45ms (41 KB)
build: linked 1 of 16 C files compiled, in 40ms
```

`uni dev` builds are one C file each (the host, and each library of changed functions), with
the runtime precompiled when the C compiler is clang. A change inside one function's body is
checked, generated and compiled alone (`reload.rs`, `check/hot.rs`, `mono::Kept`,
`codegen::generate_dev_patch`), by a clang started before the change and left waiting for its
input; [docs/live-reload.md](../docs/live-reload.md) says how. `UNI_DEV_TIMINGS=1` prints where
each reload's time went: `watch`, `settle`, `load`, `check`, `codegen`, `compile` and `swap`,
as a line and as `BENCH dev_<phase>_ms=` lines for `bench/compare`.

`UNI_TIMINGS=1` prints, as any command ends, how long each phase took (lexing, parsing,
checking, `typeargs`, moves, monomorphization, code generation, splitting, the runtime, the
C compiler, linking) and the compiler's peak memory (`timings.rs`). How compile time and
memory grow with a program's size, measured on generated projects of up to 200,000 lines,
and what was fixed to keep them in proportion, is in
[docs/compile-performance.md](../docs/compile-performance.md); CI fails if checking or
building a generated 50,000-line project becomes much slower (`bench/compile/ci_guard.py`).

Generated code follows the rules that make C parity possible:

- Plain values stay plain C values; read-only parameters up to 16 bytes go by
  value, larger ones and `mut` parameters by pointer (`mut` as `restrict`).
- `[T]` and `str` are `{ptr, len}` passed by value; `List<T>` is
  `{ptr, len, cap}`; `List<T>.filled` with a zero value is `calloc`.
- `Box<T>` is a pointer and `Box<T>?` a nullable pointer, so the `trees`
  benchmark allocates exactly what the C version does.
- A move copies the value and zeroes the source, and every drop function
  accepts a zeroed value, so no drop flags are needed. The C compiler removes
  the extra stores.
- Owned temporaries live to the end of their statement (to the end of the block
  when bound by `const`/`var`) and are dropped on every exit path.
- Arguments and operands with side effects are evaluated left to right; C
  leaves that order unspecified, so the generator sequences them.
- `@reorder` enables reassociation and contraction for one function
  (`#pragma clang fp`, or `optimize` attributes under GCC).
- Debug checks are emitted only in debug builds, except the bounds checks and the
  `shared mut` checks of section 15, which every build keeps. A bounds check is
  `uni_check_index` or `uni_check_slice` (one unsigned compare, the trap a cold function);
  `get_unchecked`'s index is wrapped in `Coerce::Unchecked`, which a release build reads as
  "no check". A release build's `for i in a..b` loop that indexes a variable by `i` whose
  length it cannot change (`in_range_bases`) works out `a >= 0 && b <= x.len` once in the
  loop's head, and each such index calls `uni_check_loop_index`, which tests that first, so
  clang unswitches the loop into a copy without checks. The `shared mut` checks are
  written between markers and decided once the whole program is generated
  (`decide_sites` in `codegen.rs`):
  a release build keeps a check only if something that may run while it is in
  force can change what it depends on, from a summary of what each function,
  loop and call may change, and a counter only if a kept check reads it.
- Generic code is checked once, with each type parameter limited to what its
  bounds allow, so errors point at the definition. Code is then generated per
  instance (`Stack<String>` becomes the C struct `Stack_String`), with no
  runtime cost.
- `Box<any I>` is `{data, vtable}`; the vtable holds drop, copy, print and one
  entry per interface method, each a thunk to the concrete method.
- A function returning `&T` returns a C pointer, and its read-only parameters
  are passed by address so the result points into the caller's data.
- Each closure is lifted into a C function taking an environment pointer. A
  `fn` value is `{call, env, drop}`. A borrowed closure's environment holds the
  addresses of the variables it uses and lives on the stack for the statement;
  an owned closure's holds the values and is freed by `drop`. When the callee is
  inlined, the C compiler removes all of it: `apply_twice(x, (v) => v * k)`
  compiles to one multiplication.
- `shared T` is a pointer to `{strong, value}`, plus a `weak` count only for
  types used with `weak` anywhere in the program. Strong handles together hold
  one weak reference, so dropping a value that holds weak handles back to its
  own box cannot free the box while it is being dropped.
- An iterator chain becomes one `for` loop over the source, each step in turn,
  with owned intermediate values freed every iteration. It compiles to the
  same instructions as the loop written by hand. `for x in chain` becomes the
  same loop with the steps as statements at the top of the body; a `filter`
  that rejects a value is a `continue`.
- A map keeps its entries in arrays in insertion order, with an open-addressing
  index of twice their capacity holding entry numbers. Removing leaves a hole
  that iteration skips; holes are squeezed out instead of growing when at
  least half the entries are gone, and by the removal that leaves three of
  four, which gives back the memory too. Iteration starts at the first entry
  there is, so taking the oldest entry again and again is not a walk over the
  ones already taken.

## Tests

`cargo test` runs `tests/examples.rs`:

- every supported example against its `.out`, `.err` and `.test.out`;
- every `examples/errors/` file against its `.expected` text and `.json`;
- every fix those errors offer, applied to the file, must make it compile;
- the unsupported examples must fail with `E0900`, not crash;
- `tests/programs/*.uni` against their `.out`;
- `tests/errors/*.uni` against their `.expected` text, with their fixes applied
  as for `examples/errors/`;
- each debug-build trap.

`tests/tooling.rs` covers documentation comments, `uni doc`, doc tests, the test runner's
options, coverage and `uni bench`.

`tests/units.rs` checks debug builds in parts: a multi-file program is built, one file is
edited, and the build log (`UNI_BUILD_LOG=1`) must show that only that file's C was
compiled again, with the program's output right each time and the same as a build as one C
file; and the runtime's state (arguments, the test runner) is one across the files.
