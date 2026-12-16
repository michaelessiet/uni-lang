---
title: Errors
description: Result<T> for operations that can fail, ? to pass errors up, and your own error types.
sidebar:
  order: 13
---

An operation that can fail returns a `Result<T>`: either a value, or an `Error` with a
`message`. There are no exceptions.

```uni
fn main() {
    match i64.parse("42") {
        Ok(n) => print("got {n}")
        Err(e) => print("failed: {e.message}")
    }
    match i64.parse("x") {
        Ok(n) => print("got {n}")
        Err(e) => print("failed: {e.message}")
    }
}
```

## Making errors

`error("...")` makes an error. A function returning `Result<T>` can return a plain `T`, which
becomes `Ok`.

```uni
fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16
}

fn main() {
    print(parse_port("8080") ?? 0)
    print(parse_port("99999") ?? 0)
    match parse_port("99999") {
        Ok(p) => print(p)
        Err(e) => print(e.message)
    }
}
```

## Passing errors up with `?`

`?` after a `Result` gives its value, or returns the error from the current function at once.
That is why `parse_port` above can write `i64.parse(text)?`.

`main` can return `Result<void>` too. If it ends with an error, the program prints it on
standard error and exits with status 1.

```uni
fn half(n: i64): Result<i64> {
    if n % 2 != 0 {
        return error("{n} is odd")
    }
    return n / 2
}

fn main(): Result<void> {
    print(half(10)?)
    print(half(7)?)
    print("not reached")
}
```

## A result cannot be ignored

Calling a function that returns a `Result` and doing nothing with it is a compile error. To
discard one on purpose, write `_ = f()`.

## Your own error types

`Result<T, E>` uses an error type of your own, usually an enum.

```uni
enum ConfigError implements Display {
    Missing(key: String)
    Invalid(key: String, value: String)

    fn display(self): String {
        return match self {
            Missing(k) => "missing {k}"
            Invalid(k, v) => "{k} cannot be {v}"
        }
    }
}

fn read_port(value: str?): Result<i64, ConfigError> {
    const text = value ?? return Err(ConfigError.Missing("port"))
    match i64.parse(text) {
        Ok(n) => return Ok(n)
        Err(_) => return Err(ConfigError.Invalid("port", text.copy()))
    }
}

fn main() {
    print(read_port("80"))
    print(read_port(None))
    print(read_port("eighty"))
}
```

**Try it:** in the `half` example, change `7` to `8` so the program finishes.
