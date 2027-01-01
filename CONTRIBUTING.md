# Contributing to Uni

Thank you for helping. Uni is experimental, so the most useful help right now is writing
real programs in it and reporting, or fixing, what gets in the way. This file says how the
repository is laid out, how to build and test it, and how to send a change.

## Building

The compiler is Rust with no dependencies, in `compiler/`. It needs Rust 1.82 or later and
a C compiler (clang, cc or gcc).

```
cd compiler
cargo build --release          # compiler/target/release/uni
```

From the repository root:

```
compiler/target/release/uni run examples/01_hello.uni
```

The standard library (`compiler/std/*.uni`) and the C runtime (`compiler/src/runtime*.h`)
are built into the executable with `include_str!`, so a rebuilt `uni` always carries the
current versions. Nothing else needs installing.

## Running the tests

```
cd compiler
cargo test --release
```

Release mode makes the compiler fast; the programs it builds in the tests are still debug
builds with every check on.

On a Mac, `tests/objc` opens real AppKit and Metal windows, many at once, which can take the
display over while you work. `docker/test.sh` runs the suite in a Linux container instead
(any `cargo test` arguments after it); there those programs only check that the Objective-C
runtime is missing, and the macOS CI job runs them for real.

The suites:

| Suite | What it covers |
|---|---|
| `src/sha256.rs` | Known answers for the hash in `uni.lock` |
| `src/png.rs` | PNG decoding against ImageMagick for every colour type, bit depth and interlacing (`tests/png/`, made by `tests/png/make.py`); encoding back; resizing |
| `tests/examples.rs` | The acceptance tests, below |
| `tests/conformance.rs` | The conformance suite, `tests/conformance/`: a test for the rules of SPEC.md (below), the keywords, and the C that section 17 describes |
| `tests/spec_coverage.rs` | Every rule of SPEC.md has a test (below) |
| `tests/lsp.rs` | `uni lsp` driven as an editor would: hover, definition, type definition, implementation, references, highlights, rename, completion, signature help, call hierarchy, errors as you type, fixes (every fix `uni check` offers is a quick fix), formatting of a file or a range, symbols, selection ranges, code lenses, semantic tokens, cancelled requests |
| `tests/reload.rs` | `uni dev` and `uni run --watch` on scratch programs edited while they run: state kept, closures made before a reload, an async `main`, a server taking new handlers |
| `tests/databases.rs` | The database modules against real servers, each only when the environment names one (`UNI_TEST_POSTGRES_URL`, `UNI_TEST_MYSQL_URL`, `UNI_TEST_REDIS_URL=redis://127.0.0.1:6379`, `UNI_TEST_MONGODB_URL`, ...; `compiler/tests/databases/postgres_setup.sh` and `mysql_setup.sh` make PostgreSQL and MySQL servers); skipped otherwise |
| `tests/debug.rs` | `uni build -g` under lldb and gdb, stopping at a `.uni` line and reading locals; skipped where a debugger is missing |
| `tests/tooling.rs` | Documentation comments through `uni fmt` and the language server, the pages `uni doc` writes, doc tests, `uni test --jobs`, `@serial`, `@skip_waits`, `--timeout`, `--format json` and `junit`, `--list`, `--fail-fast`, `--changed`, `--coverage` (skipped without gcc and gcov), `uni bench`, and the standard library's own doc tests |
| `tests/std_api.rs` | The standard library's public API, read from the search index `uni doc --std` writes, against the mechanical rules of [docs/std/api-guidelines.md](docs/std/api-guidelines.md): case, `x` and `x_blocking` pairs, `is_` questions, `parse` and `as_` result types, milliseconds, `[u8]` and `str` parameters, `close(own self)`, `is_timeout`, and the database clients made alike; and the whole stable API against `tests/std_api/stable.txt`, which `UNI_UPDATE_API=1` writes again when a change is meant |
| `tests/build.rs` | Builds to ship: `--sanitize` finding a use after free, `--static`, `--target` (its errors, an aarch64 build run under qemu where `aarch64-linux-gnu-gcc` is installed, and Android builds with the NDK, static ones run here, required in CI by `UNI_REQUIRE_ANDROID`), APKs checked with the Android SDK's own tools and, with `UNI_ANDROID_DEVICE=1`, installed and opened on a device or emulator (CI's Android emulator job), reproducible release builds, `--profile` symbols, `--strip` and `[build]` in `uni.toml`; each part skipped where its tools are missing |

`tests/examples.rs` holds most of the tests:

- `runnable_examples`: every program in `RUNNABLE` against its `.out`, `.err` and
  `.test.out` (see [examples/README.md](examples/README.md)).
- `error_examples_text`, `error_examples_json`, `error_fixes_compile`: every
  `examples/errors/*.uni` against its `.expected` text and `.json`, and every fix it offers
  applied to the file, which must then compile.
- `compiler_error_regressions`: `compiler/tests/errors/*.uni` against their `.expected`
  text; their fixes must compile too.
- `warnings`: `compiler/tests/warnings/*.uni` against their `.expected` text and `.json`;
  they must still build, and `uni fix` must leave no warning.
- `regression_programs`: `compiler/tests/programs/*.uni` (and folders) against their `.out`.
- `sanitized_programs`: a few of those programs, about cancelled tasks, generic copies and C calling back,
  again with `--sanitize=address,undefined`, where a C compiler here can build with them.
- `module_errors`, `module_fixes_compile`: programs of several files that must not
  compile, in `compiler/tests/modules/`.
- `debug_traps`: each check of a debug build stops with its message and position.
- `explain_examples`: every `uni explain` entry's wrong program fails with exactly its code
  and its right one compiles.
- `formatting_is_canonical`, `formatting_messy_input`, `std_sources_formatted`: every
  `.uni` file in `examples/`, `compiler/tests/`, `bench/` and `compiler/std/` is in the
  `uni fmt` layout, and `compiler/tests/fmt/` checks the formatter itself.
- `fix_applies_safe_fixes`, `folders`, `packages`, `build_cache`, `terminal_output`,
  `standard_input`, `csv_benchmark`, `bench_program_checks`: `uni fix`, folders,
  the package manager (with git repositories made on the spot), the build cache, colour
  and plain output, piped input, the CSV benchmark in debug and release builds.

One test by name: `cargo test --release --test examples -- regression_programs`.

A test that can't check something here, for want of a tool or because only another system has it,
says so with `skipped!("why")` (`tests/support/skipped.rs`) before it returns. `cargo test` shows it as
`not checked here: ...` though the test passes, and CI lists it for each system on the run's page.

The tests keep their own build cache in `compiler/target/uni-test-cache`. Some tests need
`git`, OpenSSL (for TLS) and `lldb` or `gdb`; CI installs them (see
[.github/workflows/ci.yml](.github/workflows/ci.yml)), which runs on Linux and macOS.

### Sanitizers

The generated C is checked with the C compiler's sanitizers through `--sanitize`. After a
change to code generation or the runtime, run the examples it touches this way:

```
compiler/target/release/uni run --sanitize=address,undefined examples/11_ownership.uni
compiler/target/release/uni run --sanitize=thread examples/21_async.uni
compiler/target/release/uni run --sanitize=address,undefined examples/24_notes_service
compiler/target/release/uni run --sanitize=thread examples/24_notes_service
```

`uni` picks a C compiler that has the sanitizers' runtime libraries (clang, then gcc), and
says which library is missing when none has. The notes service runs clean under all of
them; keep it that way. `uni test --sanitize=...` runs the tests of a file the same way.

### Benchmarks

A change to code generation or the runtime must keep the C-parity gate:
`python3 bench/run.py` (or `--instructions` on a noisy machine). See
[bench/README.md](bench/README.md).

### Fuzzing

`compiler/fuzz` is `uni-fuzz`, a separate crate with no dependencies. It writes random Uni
programs that are well typed and always end, and checks the compiler against them. Build
the compiler first; `uni-fuzz` uses `compiler/target/release/uni` (or `$UNI`, or `--uni`).

```
cd compiler && cargo build --release
cd fuzz && cargo build --release
./target/release/uni-fuzz run --time 3600 --jobs 2          # an hour, two programs at a time
./target/release/uni-fuzz run --seeds 0..200 --front        # with broken source as well
```

For each seed, `run` writes a program (`uni-fuzz gen SEED` prints it), runs `uni check`
on it, builds it in debug, `--release` and `--release --checked` with clang and gcc and
under gcc's ASan and UBSan, runs every build and compares their output, and checks that
`uni fmt` gives a program it then leaves alone, with the same comments (programs may have
documentation comments). A program with `test` blocks, some `@serial` or `@timeout`, also
goes through `uni test`, whose tests must pass. Each function mixes the values it works out
into a trace that `main` prints, so a wrong value anywhere shows. `--front` also gives
`uni check`, `uni fmt` and `uni lsp` broken versions of each program: they must not panic
or hang, `uni fmt` must be idempotent, and broken source that `uni check` accepts must
build. `--quick` builds only in debug, release and ASan; `--no-sanitize` skips ASan.
`--check-only` stops after `uni check`, so thousands of programs take a minute: run it after a
change to the generator or to the checker, whose faults show as `rejected`.

A failure is reported once per kind, with the first seed that showed it, and kept in
`compiler/fuzz/work/failures/KIND/` as the program and a `.txt` with what went wrong:

| Kind | Means |
|---|---|
| `panic` | `uni` itself panicked |
| `rejected` | `uni check` refused a program the generator thought valid: a bug in the generator or in the checker |
| `cc-error` | the generated C did not compile |
| `crash`, `sanitizer`, `leak` | a build crashed, or ASan or UBSan reported something |
| `trap` | a debug-build check stopped a program the generator made safe |
| `mismatch` | two builds printed different things |
| `fmt`, `lsp`, `json`, `timeout` | the tools misbehaved, or something hung |
| `test` | `uni test` failed a program's generated `test` blocks |

To work on one:

```
./target/release/uni-fuzz one SEED                 # every step for one seed
./target/release/uni-fuzz reduce work/failures/KIND/sSEED.uni --kind KIND -o small.uni
```

`reduce` deletes lines, blocks and parts of expressions while the program still fails with
the same signature, then formats the result. It takes a few minutes. Shrink what is left by
hand, then add it as a test in `compiler/tests/programs/` (or `errors/`) as below, with a
commit that says it was found by uni-fuzz. `--without FEATURE` (see `uni-fuzz features`)
keeps a known bug out of a long run; `--with FEATURE` turns a feature on in every program.

When the language gains something, teach `compiler/fuzz/src/gen.rs` to write it. Everything
it writes must be valid: it tracks each variable's type and whether it is moved or frozen by
a view, copies owned values unless it moves a variable it will not use again, and guards
every operation that can trap. CI runs a short fixed range of seeds on Linux, and checks
several thousand more.

#### The standard library's parsers

`uni-fuzz parsers` fuzzes the parts of the standard library that read input from outside:
HTTP requests and responses (chunked bodies, headers, multipart, WebSocket frames), JSON,
regular expressions, templates, BSON, gzip and zlib, dates (ISO 8601, patterns, mail and HTTP
dates, POSIX zone rules and zone files), URLs, CSV, TOML, base64 and hex, database URLs,
command-line arguments, SCRAM, and the replies of PostgreSQL, MySQL, Redis and MongoDB
servers. Each file in `compiler/fuzz/targets/` is a Uni program that reads inputs on standard
input, one per line in hexadecimal, and answers `ok` after each; one process takes hundreds of
inputs. The network targets run a fake server in the same process: `http_server` writes each
input to a real `http` server, and `http_client` and `db_clients` answer the clients with it
(`db_clients` splits it into the server's turns at `\x7fTURN\x7f`).

```
./target/release/uni-fuzz parsers --time 600 --jobs 2      # every target, ten minutes
./target/release/uni-fuzz parsers json,regex --replay      # only the corpus, two targets
./target/release/uni-fuzz parser-one json FILE             # one input, in each build
```

Each target is built with `--sanitize=address,undefined`, in debug and with `--release`, and
gets every file in `compiler/fuzz/corpus/TARGET/`, then inputs made from them by flipping
bits, cutting, splicing, repeating (for deep nesting and long runs), putting in boundary
numbers and lengths, bytes that are not UTF-8, and the words a target lists in its
`// dict:` line. A failure is an input after which a target did not answer: a sanitizer
report, a crash, a panic (most panics are a debug build's check, so a release build would have
read or written out of bounds), an allocation over 2 GiB (`memory`), a check of the target's
own (`check`, such as text that is not UTF-8 or a round trip that changed a value), or no answer
within the target's time (`timeout`; `slow` if it does answer when run alone with more time).
Each kind is kept once per target in `compiler/fuzz/work/parsers/failures/TARGET/`, as the input
and a `.txt` with what went wrong.

When one is fixed, add its input (or a smaller one) to `compiler/fuzz/corpus/TARGET/` as
`regress-WHAT`, and a test in `compiler/tests/programs/` where it fits, such as
`std_untrusted_input.uni`. CI replays the whole corpus and then fuzzes for a minute on Linux;
`.github/workflows/fuzz-nightly.yml` runs both fuzzers for half an hour each night and keeps
what they find as an artifact. A new parser gets a target here and a few valid inputs as seeds.

### Editor tooling

Each folder in `editors/` has its own tests, run in CI with the tools installed:

```
cd editors/tree-sitter-uni && npm ci && npm test
cd editors/textmate && npm ci && npm test
cd editors/vscode && npm ci && npm test
cd editors/pygments && pip install . && python -m unittest discover -s tests
cd editors/vim && sh test/run.sh
cd editors/neovim && nvim --headless -u NONE -l test/lsp.lua
```

`editors/tree-sitter-uni/test/parse-generated.sh FIRST LAST` checks the grammar against the
compiler's parser on the programs `uni-fuzz gen` writes for those seeds: `uni check` must
accept each and tree-sitter parse it without an error. Build the compiler and `compiler/fuzz`
first.

The others (Shiki, CodeMirror, Monaco, Ace, highlight.js, Prism, Rouge, Sublime, Kate,
Emacs) are in `ci.yml`. A test whose tool is missing is skipped. When the language gains
syntax, change `editors/tree-sitter-uni/grammar.js` and `editors/textmate/uni.tmLanguage.json`
first; most of the others follow one of them.

## Adding tests

Every fix comes with a test that failed before it.

**A program that must run.** Put `NAME.uni` and `NAME.out` (its exact standard output) in
`compiler/tests/programs/`. A folder with a `main.uni` is a program of several files.
`regression_programs` finds it on its own. Paths in the program are relative to the
repository root, where the tests run.

**A rule of SPEC.md.** Each rule of sections 3 to 21 ends with an anchor, an HTML comment
that does not show when the file is rendered: `<!--§6/int-div-->`. A table whose header has
one is one rule; text that states no rule has `<!--info-->`. The productions of section 23
are rules named `§23/production`. `tests/spec_coverage.rs` fails when a list item, table row
or paragraph has neither, and when a rule has no test; `UNI_SPEC_COVERAGE=1 cargo test
--release --test spec_coverage -- --nocapture` prints each rule with its tests. A test names
the rules it covers in a comment, anywhere under `compiler/tests/`. New ones go in
`compiler/tests/conformance/`, starting with a comment that names the rule and says what it
requires, beside their `.out` (with `.err` and a `// exit: N` line for a program that fails
on purpose), `.expected` (`uni check`'s output) or `.test.out` (`uni test`'s); a `// uni:
run --release` line gives other flags. A test that lives elsewhere, such as an example or a
`uni explain` entry, is listed in `conformance/other_tests.txt`. A change to a rule changes
its test in the same commit, and a new rule gets an anchor and a test.

**An example.** Examples are the tour of the language as well as tests, so add one only
for something a reader should see. Write `examples/NN_name.uni` (or a folder
`examples/NN_name/` with `main.uni` and `uni.toml`), then its companions:

```
uni run examples/NN_name.uni > examples/NN_name.out
uni run examples/NN_name.uni 2> examples/NN_name.err     # only if it fails on purpose
uni test examples/NN_name.uni > examples/NN_name.test.out  # only if it has test blocks
```

Read each file: it is what the test will hold the program to. Add the name to `RUNNABLE`
in `compiler/tests/examples.rs`, and a row to the table in `examples/README.md`. Output
must be the same on every run and on Linux and macOS: no times, addresses or random
numbers unless seeded.

**An error the compiler must report.** Put a program with exactly one mistake in
`compiler/tests/errors/NAME.uni` and its message in `NAME.expected`:

```
uni check compiler/tests/errors/NAME.uni 2> compiler/tests/errors/NAME.expected
```

Error examples meant for readers go in `examples/errors/` and also need the JSON,
pretty-printed:

```
uni check examples/errors/NAME.uni 2> examples/errors/NAME.expected
uni check --json examples/errors/NAME.uni | python3 -m json.tool --indent 2 > examples/errors/NAME.json
```

Every fix the error offers is applied by the tests, and the result must compile. Paths in
the output are as given on the command line, so run these from the repository root.

**A new error code.** Codes follow the ranges in SPEC.md section 18 and never change
meaning once used. For a new one:

1. Report it with `Diagnostic::new("E0NNN", message, span, label)` where the checker finds
   the problem, with a `related` place when the cause is elsewhere and a fix when there is
   an exact edit (`safe` only if it can never change what correct code does).
2. Add an entry to `ENTRIES` in `compiler/src/explain.rs`: a title, a short text, a wrong
   program that fails with exactly this code, and the right one, which must compile and be
   in the `uni fmt` layout. `explain_examples` tests both.
3. Add a row to the table of codes in `compiler/README.md`.
4. Add a test in `compiler/tests/errors/` as above.

## How the compiler is laid out

A program goes through these stages, all in `compiler/src/`:

```
lexer.rs → parser.rs → check.rs (with exhaust.rs, then typeargs.rs and moves.rs) → mono.rs → codegen.rs → C compiler
```

| File | What it does |
|---|---|
| `main.rs` | The `uni` command: each subcommand, the build options, and the call to the C compiler |
| `source.rs` | Source files held as one text, byte spans, and line and column numbers |
| `lexer.rs` | Source text to tokens, with the newline rules of SPEC.md section 3 and string interpolation; keeps comments for `fmt.rs` |
| `parser.rs` | Tokens to the syntax tree of `ast.rs`, following SPEC.md section 23, carrying on after an error |
| `ast.rs` | The syntax tree |
| `modules.rs` | Finds and parses every file of a program from its imports, and holds the standard library modules written in Uni |
| `pkg.rs` | The package manager: git dependencies, minimal version selection, `uni.lock`; with `toml.rs` and `sha256.rs` |
| `check.rs` | Name resolution, type checking, literal typing and naming rules; lowers the program to the typed IR |
| `types.rs` | The types of the checked program |
| `exhaust.rs` | Whether a `match` covers every case, and a value it misses |
| `typeargs.rs` | Type arguments against what generic code does with them: a view where values are kept (E0315), a closure or task where they are copied (E0316) |
| `moves.rs` | The move and view checker: use after move (E0301), a view used after its owner changed (E0308), a loop's sequence changed (E0309), overlapping arguments (E0208) |
| `ir.rs` | The checked, typed program, where every implicit conversion and move is an explicit node |
| `mono.rs` | Copies every generic function and struct once per set of type arguments |
| `codegen.rs` | The C for the whole program, in one file, following SPEC.md section 17 |
| `runtime.h` | The runtime included in every program: panics and debug traps, arenas, text, printing, number parsing |
| `runtime_async.h` | The event loop and worker threads, for programs that use `async`, `spawn` or `time` |
| `runtime_sync.h` | `Mutex<T>` and `Channel<T>` |
| `runtime_map.h` | Insertion-ordered hash maps and sets |
| `runtime_std.h` | The operating system: `io`, `fs`, `os`, `process`, sockets, TLS through OpenSSL loaded with `dlopen` |
| `runtime_dev.h` | The function table and library loading for `uni dev` |
| `cimport.rs` | `import c "header.h"`: reads the declarations a program uses from `clang -ast-dump` |
| `toolchain.rs` | The C compiler for `--sanitize`, `--static` and `--target`, checked with a small program first; target triples and what the runtime supports |
| `diag.rs` | The error format of SPEC.md section 18, as text and as JSON |
| `explain.rs` | The `uni explain` entries, one per error code |
| `fmt.rs` | `uni fmt`: the canonical layout, worked out from tokens so comments and line breaks are kept |
| `testrun.rs` | `uni test` and `uni bench`: each test in a process of its own, several at a time, results in order; doc tests, timeouts, JSON and JUnit output, coverage through gcov |
| `doc.rs` | `uni doc`: HTML pages from documentation comments, with a small Markdown renderer and a search index |
| `lsp.rs` | `uni lsp`, the language server, with `lsp/nav.rs` (type definition, implementation, call hierarchy, selection ranges, code lenses, semantic tokens, range formatting), `index.rs` (what the checker knows about each position) and `json.rs`. `bench/lsp/` measures it on a large project |
| `dev.rs` | `uni run --watch` and `uni dev` |
| `cache.rs` | The build cache, keyed by a hash of everything that went into an executable |
| `app.rs` | `uni build --app`: the `[app]` table, the bundle's files and its icon, signing, disk images and notarizing |
| `apk.rs` | `uni build --app --target android`: finding the Android SDK and Java, the manifest and icons, the APK put together with aapt2, zipalign and apksigner |
| `android_app.c` | The start of an Android app's program, written after `main`: NativeActivity's entry, output to the log |
| `png.rs` | PNG images for the packager: decoding every kind, resizing, encoding, for an app's icons at each size |
| `assets.rs` | The `assets` folder: checking the paths given to `assets.read`, `assets.text` and `ui.asset`, the C that reads or holds the files, and editors' completion of the paths |
| `ui.rs` | Colours, symbols, a spinner and status lines on a terminal; plain text through a pipe |

`compiler/std/*.uni` are the standard library modules written in Uni, and
`compiler/debug/` holds the lldb and gdb scripts `uni debugger` writes out.
[compiler/README.md](compiler/README.md) says what the compiler supports, what it does not
yet, and the rules the generated C follows.

### How a standard library module reaches the operating system

The modules written in Uni (`random`, `date`, `json`, `encoding`, `crypto`, `net`, `http`,
`file`, `signal` and others) call the internal `sys` module, which only they may import. Adding an operation takes four
steps, with `sys.unix_ms` as the pattern to follow:

1. **`check.rs`, `std_fn`**: the name, its parameter types, its result, and whether it
   blocks. `("sys", "unix_ms") => (F::SysUnixMs, vec![], I64, false)`.
2. **`ir.rs`, `StdFn`**: a variant for it, `SysUnixMs`.
3. **`codegen.rs`**: the C call it becomes, `F::SysUnixMs => "uni_sys_unix_ms()"`. A
   function that can fail returns `bool` and writes its value and error message through
   pointers; the `result(...)` helper next to the others wraps that in a `Result`.
4. **`runtime_std.h`**: the C function itself, `static int64_t uni_sys_unix_ms(void)`.

The Uni module then wraps it in an ordinary `pub fn` with a comment
(`compiler/std/date.uni` has `pub fn unix_ms(): i64 { return sys.unix_ms() }`). The
built-in modules (`io`, `fs`, `os`, `process`) take the same path without the Uni wrapper;
add the name to `std_names` and `std_module_members` in `check.rs` as well, so errors and
completion list it.

A new module written in Uni goes in `compiler/std/NAME.uni`, in `STD_SOURCES` in
`modules.rs` and in `STD_MODULES` in `lsp.rs`, with a page in `docs/std/`. Its API follows
[docs/std/api-guidelines.md](docs/std/api-guidelines.md), which `tests/std_api.rs` checks where a
machine can. Its source must
be in the `uni fmt` layout.

Every `pub` item of a standard library module has a `///` comment, and the module a `//!`
comment at the top: editors show them, and `uni doc --std -o DIR` makes pages of them. An
example in a comment is a ```` ```uni ```` block, which `uni test --std` runs (and
`standard_library_doc_tests` in `tests/tooling.rs`); mark one that needs the network or
another program ```` ```uni,no_run ````.

## Writing style

Documents, comments, error messages and commit messages are written the same way: short,
plain sentences that say what is true, without marketing words. Name things exactly
(`uni build --release --checked`, not "the checked mode"). Say what something does before
how. An error message names one problem in plain words and never shows compiler
internals (SPEC.md section 18).

SPEC.md is the single reference for the language. A change to what the language does
changes SPEC.md in the same commit, and `compiler/README.md` or `docs/` where they
describe it.

## Commits and pull requests

A commit's subject is one plain sentence about what changed, with no prefix:

```
uni dev: notice a file that changed while it was being read
Keep a macOS `-g` build's debug information with its executable
A reload compiles only the functions that changed
```

The body, wrapped at about 72 columns, says what was wrong or missing and what the change
does, with numbers where they matter. Keep one change per commit, with its tests and
documents. A change that someone writing Uni could notice adds a line to
[CHANGELOG.md](CHANGELOG.md), and one that can break a program says what to do about it. Run
`cargo test --release` and `uni fmt --check` on the files you touched before
opening a pull request.

## Where to start

- **Proposals** in [docs/proposals/](docs/proposals/): directions that are still to be
  decided, such as [user interfaces](docs/proposals/ui.md). A language change follows
  [docs/stability.md](docs/stability.md): an issue first, then SPEC.md, the compiler, the
  tests and a record in [docs/decisions/](docs/decisions/README.md) together.
- **[docs/dogfooding.md](docs/dogfooding.md)**: the "Still open" and "Still to do" lists,
  from writing real programs: per-module C files for faster rebuilds, shared cleanup code,
  a benchmark of the notes service, `epoll` and `kqueue`.
- **[docs/dogfooding-ui.md](docs/dogfooding-ui.md)**: what an activity monitor on `ui` found,
  and what Vitre's port needs next, in order.
- **"Not yet" and "Known gaps in checking"** in [compiler/README.md](compiler/README.md):
  features reported as `E0900`, and checks that are not complete.
- **"Not done"** in [docs/editor-tools.md](docs/editor-tools.md).
- **Windows**: the runtime has no Windows code yet.
- **Write a program** in Uni, of any size, and open an issue for each thing that was hard.
  Every round of this so far has found compiler bugs.

Open an issue before starting on something large, so the design can be agreed first.

## Cutting a release

For the maintainer. [docs/stability.md](docs/stability.md) says what each kind of release may hold.

1. In a pull request, set the version in `compiler/Cargo.toml` and `compiler/Cargo.lock`, and name
   the changelog's "Unreleased" part after the release: `## 0.2.0`. For a new minor version, also
   change SPEC.md, README.md, `website/src/content/docs/start/introduction.md`, `.claude-plugin/`
   and the packages in `editors/`.
2. If the workflow or the build has changed since the last release, rehearse it: run
   `.github/workflows/release.yml` by hand on that branch with `rehearse`, which tests and builds
   everything and releases nothing.
3. Tag the merge commit and push the tag: `v0.2.0-rc.1` for a candidate, `v0.2.0` for the release.
   The same workflow runs every test on it, builds the archives and publishes them
   with that part of CHANGELOG.md as the notes; `python3 .github/scripts/release_notes.py v0.2.0`
   prints them beforehand. A version with a `-` is a pre-release, which `install.sh` gives only
   when asked for it: `UNI_VERSION=0.2.0-rc.1`.
4. After a release, set the next version with `-dev` (`0.3.0-dev`) and start a new "Unreleased".

A tag is never moved or deleted. When a release turns out bad, mark the one before it as the latest
on GitHub, which is what `install.sh` reads, and release a patch.
