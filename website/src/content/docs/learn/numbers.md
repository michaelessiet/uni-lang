---
title: Numbers
description: Integer and float types, arithmetic, conversions with as, and what happens on overflow.
sidebar:
  order: 3
---

Uni has signed integers `i8`, `i16`, `i32` and `i64`, unsigned integers `u8` to `u64`, and
floats `f32` and `f64`. A whole number on its own is an `i64`; a number with a point is an
`f64`.

```uni
fn main() {
    const a = 17
    const b = 5
    print(a + b)
    print(a - b)
    print(a * b)
    print(a / b)    // integer division rounds toward zero
    print(a % b)    // the remainder
    print(7.0 / 2.0)
}
```

## No hidden conversions

Numbers of different types do not mix by themselves. `as` converts one explicitly.

```uni
fn main() {
    const count = 3
    const total = 10.0
    const average = total / count as f64
    print(average)
    print(3.99 as i64)      // a float to an integer drops the fraction
    print(65 as u8 as char)
}
```

## Formatting numbers

Inside interpolation, a format after a colon controls how a number looks.

```uni
fn main() {
    const pi = 3.14159265
    print("{pi:.2}")        // two decimals
    print("[{42:5}]")       // right-aligned in 5 places
    print("[{42:<5}]")      // left-aligned
    print("{7:03}")         // zero-padded
    print("{255:x}")        // hexadecimal
}
```

## Parsing text into numbers

`T.parse(text)` reads a number from text. It can fail, so it gives a `Result`: the
[Errors](/learn/errors/) lesson covers those. `??` gives a fallback when it fails.

```uni
fn main() {
    print(i64.parse("42") ?? 0)
    print(i64.parse("forty-two") ?? 0)
    print(f64.parse("2.5") ?? 0.0)
}
```

## Overflow

Going past the largest value of a type is a bug, and a debug build stops the program with the
file and line. When you want numbers to wrap around, say so with `+%`, `-%` or `*%`.

```uni
fn main() {
    const big: u8 = 250
    print(big +% 10)        // wraps around: 4
    print(big + 5)          // 255 fits
}
```

## The math module

`import math` brings in functions and constants such as `math.sqrt`, `math.PI` and
`math.pow`. They work on floats: write `math.sqrt(n as f64)` for an integer `n`.

```uni
import math

fn main() {
    print(math.sqrt(2.0))
    print("{math.PI:.4}")
    print(math.abs(-7.5))
    print(math.pow(2.0, 10.0))
}
```

**Try it:** change `big + 5` to `big + 6` and run it. The program stops and says where it
overflowed.
