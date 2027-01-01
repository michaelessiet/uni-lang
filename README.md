# Uni

Uni is a programming language that compiles to C. It aims to be as easy to
read and write as TypeScript or Python, for people and for AI models, while
running exactly as fast as hand-written C and using no more memory.

```uni
fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16
}

fn main(): Result<void> {
    var total = 0
    for text in ["80", "443", "8080"] {
        total += parse_port(text)? as i64
    }
    print("sum of ports: {total}")
}
```

## Status

Uni is experimental (0.2). Expect breaking changes: the language, the standard library and
the commands may all change before 1.0. [docs/stability.md](docs/stability.md) says what 1.0
will promise, and the editions, deprecations and experimental markings that keep that
promise; [docs/decisions/](docs/decisions/README.md) records how the language got where it is.

It runs on **Linux and macOS, on x86_64 and arm64**. Windows is not supported yet: the
runtime has no Windows code. On Windows, use WSL.

| Part | State |
|---|---|
| Language specification | [SPEC.md](SPEC.md), version 0.2 draft |
| Guide and standard library reference | [docs/guide/](docs/guide/getting-started.md), [docs/std/](docs/std/README.md) |
| Example programs with expected output | [examples/](examples/README.md) |
| Compiler error examples with expected text and JSON | [examples/errors/](examples/errors); all pass |
| Compiler (Rust) | [compiler/](compiler/README.md): `run`, `build`, `check`, `test`, `fmt`, `fix`, `explain`, `lsp`, `dev`, `run:ios`, `run:android` and `devices` ([on phones](docs/guide/building.md#phones-simulators-and-emulators)) and the package manager; every example passes |
| Editors and highlighters | [editors/](editors/README.md) |
| Benchmarks and the C-parity gate | [bench/](bench/README.md); Uni is measured against C on every kernel |
| CSV benchmark | [bench/csv/](bench/csv/README.md): a 50 MB file made, parsed, sorted and summed in Uni, C, Rust, Go and Python |

## Install

With the install script, which puts `uni` in `~/.uni/bin`:

```
curl -fsSL https://raw.githubusercontent.com/michaelessiet/uni-lang/main/install.sh | sh
```

It checks the download against its SHA-256 and prints the line to add to your `PATH`.
`UNI_VERSION=0.1.0` picks a version and `UNI_INSTALL_DIR` another folder.

Or take an archive from the [releases](https://github.com/michaelessiet/uni-lang/releases):
`uni-<version>-<target>.tar.gz` for `linux-x86_64`, `linux-aarch64`, `macos-arm64` and
`macos-x86_64`, each with a `.sha256` file. The archive holds one executable, `uni`; the
standard library and the C runtime are built into it.

Or with Cargo (Rust 1.82 or later):

```
cargo install --git https://github.com/michaelessiet/uni-lang uni
```

Or from source:

```
git clone https://github.com/michaelessiet/uni-lang && cd uni-lang/compiler
cargo build --release          # compiler/target/release/uni
```

What `uni` needs on the machine:

- **A C compiler**, always: Uni compiles to C. `clang`, `cc` or `gcc`, whichever is found
  first, or `$UNI_CC`. On macOS, `xcode-select --install`; on Linux, your package manager's
  `clang` or `gcc`.
- **clang** for programs that import C headers (`import c "header.h"`), even when another
  compiler builds them.
- **OpenSSL** (libssl 1.1 or 3) for TLS in `net` and `http`. It is loaded only when a
  program first uses TLS, so programs build and run without it otherwise.
- **git** for packages, and **lldb** or **gdb** for debugging with `uni build -g`.

To remove Uni, delete `~/.uni`: it holds the installed `uni`, the build cache and
downloaded packages.

Then:

```
uni new hello
uni run hello
```

The [guide](docs/guide/getting-started.md) goes on from there.

## For AI agents

Uni is meant to be easy for AI models to write. This repository is also a Claude Code plugin
with a [Uni skill](skills/uni/SKILL.md) and an [MCP server](mcp/README.md) that gives agents
the docs, the standard library's API and the compiler:

```
/plugin marketplace add michaelessiet/uni-lang
/plugin install uni@uni-lang
```

Other agents can use the skill folder and the MCP server directly (`node mcp/server.mjs`).
`uni check --json` prints every error as JSON with machine-applicable fixes, and
`uni explain CODE` explains any error code. The [docs site](website/README.md) serves
`llms.txt`, `llms-full.txt` and every page as Markdown.

## Safety in release builds

A debug build (`uni run`, `uni test`) checks bounds, overflow and `opt!`, and stops with a
file and line. A plain `uni build --release` leaves the overflow and `opt!` checks out, as C
would (SPEC.md section 15); `uni build --release --checked` keeps them.

Two checks stay in every build, because missing them would let safe code read or write
memory it does not own. An index or slice out of bounds stops the program with the same
message as a debug build. The check is one comparison, and a `for i in a..b` loop over a
list it indexes tests its range once, before the loop, so the loop runs as fast as C's; for
the rare loop where a check still costs time, `unsafe { xs.get_unchecked(i) }` leaves it out
of a release build ([decision 0011](docs/decisions/0011-release-bounds-checks.md)).

The other is changing `shared mut` data while a view of it is in use. The compiler follows
one handle at a time, so a change made through one handle while a view made through another
is in use can only be caught at run time, and missing it would let safe code read freed
memory. A release build leaves out each such check the compiler can show cannot fail, which
is usually all of them, so it costs nothing where nothing is shared.

## Helping

Uni is young, and the most useful help is writing programs in it and reporting what gets
in the way. [CONTRIBUTING.md](CONTRIBUTING.md) says how to build, test and send changes.
Good places to start are the proposals in [docs/proposals/](docs/proposals/) and the
"Still to do" and "Still open" lists in [docs/dogfooding.md](docs/dogfooding.md).

To report a security hole, see [SECURITY.md](SECURITY.md).

## Plan

1. Specification and example programs.
2. A minimal compiler in Rust: lexer, parser, type checker and C output, with
   the C-parity gate and the error format in place from the first day. (Done.)
3. The rest of the core language: closures, interfaces, async. (Done:
   generics, interfaces, `any`, returned views, closures, iterator chains,
   `shared`/`weak`, `async`/`await`/`spawn` with cancellable tasks, generic
   enums, type aliases, functions as values, `Display`, `Mutex`, `RwLock`,
   `Atomic` and `Channel`, `select`, `task.wait()`, optional chaining,
   `while const` and `mut` pattern bindings.)
4. Standard library and C interop. (Done: `Map`, `Set`, text iterators,
   `unsafe`, raw pointers, `Arena`, `defer`, C headers, and the `io`, `fs`
   and `os` modules, and programs of several files with `import` and `pub`.
   The `random`, `date`, `json`, `encoding`, `crypto`, `regex`, `args`, `log`,
   `template`, `compress`, `process`, `net`, `http`, `sqlite`, `sql`, `postgres`, `mysql`, `redis`, `bson` and `mongodb` modules are
   written in Uni and built into the compiler ([docs/std/](docs/std/)).
   Network I/O and pipes to other programs run on the async event loop with
   time limits, TLS for clients and servers, and blocking versions for code
   that is not async. `http` has a
   router with middleware, keep-alive, limits, static files, streaming and
   server-sent events, WebSockets, and a client that reuses connections and
   follows redirects. `sqlite` runs statements on a worker thread, with values
   bound to placeholders and transactions; the library is loaded when a
   database is first opened. `sql` holds the values, rows and `Database`
   interface that database modules share. `postgres` speaks PostgreSQL's
   protocol over `net`, with SCRAM, TLS and a pool of connections, and
   `mysql` MySQL's and MariaDB's, with caching_sha2_password (RSA when there
   is no TLS), both of its protocols and a pool. `redis` is
   a Redis client over `net`, with a pool, pipelines, transactions and
   publish and subscribe. `bson` reads and writes BSON documents and Extended
   JSON, and `mongodb` is a MongoDB client over `net`, with OP_MSG, SCRAM,
   TLS, cursors and a pool of connections.)
5. Tooling: formatter, test runner, `check`, `fix`, `explain`. (Done: `uni fmt`,
   `uni fix`, `uni explain` for every error code, and `check` and `test` on
   folders with `--filter`.)
6. Package manager. (Done: git dependencies in `uni.toml`, minimal version
   selection, `uni.lock` with hashes, `import pkg`, and `uni new`, `add`,
   `remove`, `update`, `fetch`, `deps`. A registry can come later.)
   Next, before step 7: building real programs in Uni and fixing what they
   find ([docs/dogfooding.md](docs/dogfooding.md)). The first is
   `examples/24_notes_service`, the end-to-end test of the language, which
   keeps its notes in SQLite.
7. Editor tools. (Done: a parser that carries on after an error; `uni lsp`
   with errors as you type, formatting, fixes, hover, go to definition,
   references, rename, completion, signature help, symbols, inlay hints,
   semantic tokens and folding; extensions and grammars for VS Code, Zed,
   Neovim, Helix, CodeMirror and the common highlighters in
   [editors/](editors/README.md); and debugging by Uni line in `lldb` and
   `gdb` with `uni build -g`. See [docs/editor-tools.md](docs/editor-tools.md).)
8. Live reload. (Done: `uni run --watch`, and `uni dev`, which swaps changed
   code into the running program and keeps its state, starts `main` again
   with the state migrated when a struct's fields changed, and restarts with
   a reason when it cannot. A reload compiles only the functions that
   changed. Still to do: reload on devices. See
   [docs/live-reload.md](docs/live-reload.md).)
9. Desktop platform layer and renderer (macOS, Windows, Linux).
10. UI toolkit: layout, text, widgets, accessibility, reloadable from the start.
11. iOS and Android.
12. Web, through WebAssembly.
13. The compiler rewritten in Uni.
