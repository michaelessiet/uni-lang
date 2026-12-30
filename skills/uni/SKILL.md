---
name: uni
description: Write, run, test, debug and review code in the Uni programming language (.uni files, uni.toml projects, the `uni` command). Use whenever a task involves Uni source code, Uni compiler errors (codes like E0303), the Uni standard library, or porting code to Uni.
---

# Uni

Uni is a language that compiles to C. It reads like TypeScript or Python, has no garbage
collector, and checks ownership at compile time without borrow annotations. It is young
(0.1): do not assume Rust, Go, Swift or TypeScript rules carry over. Check with the compiler.

## Work loop

1. Write the code. Every program starts at `fn main()`.
2. `uni check --json FILE_OR_DIR` and read the diagnostics: one JSON object per line, with
   `code`, `message`, `span` (`line`, `col`, `end_col`), `label`, `related` and `fixes`
   (each fix has `edits` with `line`, `col`, `end_col`, `replace`).
3. Apply the fixes that fit, or run `uni fix PATH` to apply every safe one.
4. For an error you do not understand: `uni explain E0303` shows what it means with a wrong
   and a right example.
5. `uni run FILE` (debug build: bounds, overflow and `!` are checked), `uni test PATH`
   (`--format json` for one JSON object per test), `uni fmt PATH` before you finish.

Do not guess an API. Look it up (below) or write a three-line test program and run it.

## Language in brief

```uni
import math                               // std module: math.sqrt(2.0)

const LIMIT = 100                         // top-level constant

struct Point {
    x: f64
    y: f64

    fn length(self): f64 { return math.sqrt(self.x * self.x + self.y * self.y) }
    fn scale(mut self, by: f64) {
        self.x *= by
        self.y *= by
    }
}

enum Shape {
    Circle(radius: f64)
    Rect(w: f64, h: f64)
}

fn area(s: Shape): f64 {
    return match s {                      // match must cover every case
        Circle(r) => math.PI * r * r
        Rect(w, h) => w * h
    }
}

fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?            // `?` passes the error up
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16                       // `as` converts numbers
}

fn main(): Result<void> {
    var p = Point { x: 3.0, y: 4.0 }      // `var` can change, `const` cannot
    p.scale(2.0)
    print("{p.length():.2}")              // interpolation with a format spec
    var names: List<String> = []          // a growable list needs its type
    names.push("ada")
    const port = parse_port("8080")?
    print("port {port}, {names.len} name(s)")
}
```

## Rules that trip people up

- `const` / `var`, never `let`. No semicolons at all: one statement per line.
- `[1, 2, 3]` on its own is a fixed array `[i64; 3]`; to `push`, write
  `var xs: List<i64> = [1, 2, 3]`.
- No `+` on strings: use interpolation `"{a}{b}"`, or `s.push(...)` on a `String`.
  `str` is a view; `String` is owned. `.copy()` makes an owned copy.
- Escape braces in strings with a backslash: `"\{not interpolated\}"`.
- Values have one owner. Assigning or passing an owned value (`String`, `List`, structs that
  hold them) to an `own` parameter moves it. A plain parameter is read-only; `mut` parameters
  are written `mut` at the call too: `add(mut list, x)`. To return part of a read-only
  parameter or an item of a list, return `.copy()` (error E0303 says this).
- Optionals: `T?`, `None`, `x ?? fallback`, `if const v = opt { }`, `while const v = opt { }`,
  `opt?.field`, `opt!` (panics on `None`). `?` on an optional only works in a function that
  returns an optional.
- Errors: `Result<T>` with `error("message")`, or `Result<T, E>` with your own enum.
  `match r { Ok(v) => ..., Err(e) => ... }`; `e.message` on the default error.
- `math` works on floats: `math.max(3.0, 9.0)`, `math.sqrt(2.0)`.
- Loops: `for i in 0..n`, `for x in list`, `for (i, x) in list.iter().enumerate()`,
  `while cond`, `while true` (there is no `loop`), `break`, `continue`.
- Closures: `(x) => x * 2` or `(x) => { ... }`. Iterator chains: `xs.iter().filter(f).map(g)
  .to_list()`, `.sum()`, `.count()`, `.any(f)`, `.all(f)`. A trailing block `run() { ... }` is
  a closure for a last parameter of type `fn()`.
- Interfaces: `interface Shape { fn area(self): f64 }`, `struct C implements Shape`, generic
  bounds `fn f<T: Shape>(x: T)`, mixed types `List<Box<any Shape>>`. `implements Display`
  with `fn display(self): String` controls printing.
- Shared data is explicit: `shared T`, `shared mut T`, `weak`. Threads: `spawn(() => ...)`,
  `Mutex.new(v)` with `m.lock() += 1`, `Channel<T>.new()`. Async: `async fn`, `await`,
  `async fn main()`. Blocking std calls (`fs`, `io`) cannot be called from async functions.
- Tests: `test "name" { assert cond }` blocks in any file; `uni test` runs them. `@skip_waits`
  above a test that sleeps ends its sleeps at once (no threads, programs or sockets in it).
  A test that can't check anything here calls `testing.skip("why")` (`@experimental import
  testing`) rather than returning, which would count as a pass.
- Modules: one file is one module; `import a.b` loads `a/b.uni` from the project root
  (the folder with `uni.toml`); items need `pub` to be used from another file.
- C: `import c "math.h" link "m"`, calls inside `unsafe { c.sqrt(2.0) }`, `text.to_c()` for
  NUL-terminated strings.
- Some std modules are experimental and need `@experimental import NAME`.

[references/language.md](references/language.md) has more syntax with examples.
[references/stdlib.md](references/stdlib.md) lists every standard library module.

## Looking things up

In order of preference:

1. The Uni MCP server, if connected: `search_docs`, `read_doc`, `explain_error`,
   `check_code`, `run_code`.
2. The docs site: `/llms.txt` lists every page; add `.md` to any page URL for its Markdown;
   `/llms-full.txt` is everything in one file; `/std-api.json` has every std signature.
3. In a clone of the uni-lang repository: `SPEC.md` (the language), `docs/std/*.md` (one file
   per module), `docs/guide/getting-started.md`, `examples/*.uni` with their `.out` files.
4. The compiler: `uni explain`, `uni doc --std --format json -o DIR` (every std item and
   signature as JSON), `uni check --json`.

## Commands

| Command | Does |
|---|---|
| `uni new NAME` | Make a project folder (`uni.toml`, `main.uni`) |
| `uni run FILE [ARGS]` | Build in debug mode and run; a folder means its `main.uni` |
| `uni build FILE --release` | Optimized executable; `--emit-c -o out.c` writes the C |
| `uni check [PATHS] --json` | Errors as JSON lines, without building |
| `uni fix [PATHS]` | Apply every safe fix |
| `uni test [PATHS]` | Run `test` blocks and doc examples; `--format json`, `--filter TEXT`; `--changed` leaves out tests whose code has passed |
| `uni fmt [PATHS]` | Format; `--check` to only report |
| `uni explain [CODE]` | Explain an error code, or list them all |
| `uni doc [PATH] --format json` | API docs from `///` comments as JSON |
| `uni add NAME GIT_URL` | Add a dependency |
