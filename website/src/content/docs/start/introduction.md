---
title: What is Uni?
description: Uni is a programming language that compiles to C - as easy to read and write as TypeScript or Python, as fast as hand-written C.
sidebar:
  order: 1
---

Uni is a programming language that compiles to C. It aims to be as easy to read and write as
TypeScript or Python, for people and for AI models, while running exactly as fast as
hand-written C and using no more memory.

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

Press **Run** to build and run it in your browser. **Edit** lets you change it first.

## What it is like

- **Familiar syntax.** `const` and `var`, `fn`, string interpolation, no semicolons. If you
  read TypeScript, Python, Swift or Rust, you can read Uni.
- **No garbage collector, no borrow annotations.** Every value has one owner and is freed
  when the owner ends. [Ownership](/learn/ownership/) is a handful of rules, checked by the
  compiler.
- **Errors are values.** `Result<T>`, `?` and `error(...)` instead of exceptions;
  `T?` instead of null.
- **C is one step away.** `import c "header.h"` calls any C library with no glue code, and
  you can read the C the compiler writes.
- **Fast as C.** Uni is measured against C on every benchmark kernel, and release builds
  keep only the bounds checks that protect memory.
- **One tool.** `uni` runs, builds, tests, formats, fixes, documents and manages packages,
  and has a language server for editors.
- **Made for agents too.** Every compiler error has a code, an explanation (`uni explain`)
  and machine-readable JSON with fixes (`uni check --json`). See [For agents](/agents/).

## Status

Uni is experimental (version 0.1). The language, the standard library and the commands may
all change before 1.0; [stability](/project/stability/) says what 1.0 will promise.

It runs on **Linux and macOS**, on x86_64 and arm64. Windows is not supported yet; use WSL.

## Where to go next

- [Install Uni](/start/install/) on your computer.
- [Write your first program](/start/first-program/).
- Or stay in the browser and work through [Learn Uni](/learn/), where every example runs.
