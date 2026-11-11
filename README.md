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

The language is specified and the compiler is not written yet.

| Part | State |
|---|---|
| Language specification | [SPEC.md](SPEC.md), version 0.1 draft |
| Example programs with expected output | [examples/](examples/README.md) |
| Compiler error examples with expected text and JSON | [examples/errors/](examples/errors) |
| Benchmarks and the C-parity gate | [bench/](bench/README.md); reference languages run, Uni joins when the compiler exists |
| Compiler (Rust) | Not started |

## Plan

1. Specification and example programs.
2. A minimal compiler in Rust: lexer, parser, type checker and C output, with
   the C-parity gate and the error format in place from the first day.
3. The rest of the core language: closures, interfaces, async.
4. Standard library and C interop.
5. Tooling: formatter, test runner, `check`, `fix`, `explain`.
6. Package manager.
7. Desktop platform layer and renderer (macOS, Windows, Linux).
8. UI toolkit: layout, text, widgets, accessibility.
9. iOS and Android.
10. Web, through WebAssembly.
11. Editor support, and the compiler rewritten in Uni.
