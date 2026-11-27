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

The compiler builds every runnable example, every error example, and the
benchmark program; what is left follows the plan below.

| Part | State |
|---|---|
| Language specification | [SPEC.md](SPEC.md), version 0.1 draft |
| Example programs with expected output | [examples/](examples/README.md) |
| Compiler error examples with expected text and JSON | [examples/errors/](examples/errors); all pass |
| Compiler (Rust) | [compiler/](compiler/README.md): `run`, `build`, `check`, `test`, `fmt`, `fix`, `explain` and the package manager; examples 01-24 pass |
| Benchmarks and the C-parity gate | [bench/](bench/README.md); Uni is measured against C on every kernel |
| CSV benchmark | [bench/csv/](bench/csv/README.md): a 50 MB file made, parsed, sorted and summed in Uni, C, Rust, Go and Python |

```
cd compiler && cargo build --release && cd ..
compiler/target/release/uni run examples/01_hello.uni
python3 bench/run.py
```

## Plan

1. Specification and example programs.
2. A minimal compiler in Rust: lexer, parser, type checker and C output, with
   the C-parity gate and the error format in place from the first day. (Done.)
3. The rest of the core language: closures, interfaces, async. (Done:
   generics, interfaces, `any`, returned views, closures, iterator chains,
   `shared`/`weak`, `async`/`await`/`spawn` with cancellable tasks, generic
   enums, type aliases, functions as values, `Display`, `Mutex` and
   `Channel`, `task.wait()`, optional chaining, `while const` and `mut`
   pattern bindings.)
4. Standard library and C interop. (Done: `Map`, `Set`, text iterators,
   `unsafe`, raw pointers, `Arena`, `defer`, C headers, and the `io`, `fs`,
   `os` and `process` modules, and programs of several files with `import`
   and `pub`. The `random`, `date`, `json`, `encoding`, `crypto`, `net`,
   `http` and `sqlite` modules are written in Uni and built into the compiler.
   Network I/O runs on the async event loop with time limits, TLS for clients
   and servers, and blocking versions for code that is not async. `http` has a
   router with middleware, keep-alive, limits, static files, streaming and
   server-sent events, WebSockets, and a client that reuses connections and
   follows redirects. `sqlite` runs statements on a worker thread, with values
   bound to placeholders and transactions; the library is loaded when a
   database is first opened.)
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
