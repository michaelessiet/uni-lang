---
title: Functions
description: Parameters, return types, default and named arguments, and returning several values.
sidebar:
  order: 7
---

A function names its parameters with their types, and its return type after a colon.
`return` is always written.

```uni
fn square(x: i64): i64 {
    return x * x
}

fn main() {
    print(square(7))
}
```

A function that returns nothing leaves out the return type.

```uni
fn greet(name: str) {
    print("Hello, {name}!")
}

fn main() {
    greet("Ada")
    greet("Grace")
}
```

## Defaults and names

A parameter can have a default, and any argument can be passed by name.

```uni
fn greet(name: str, greeting: str = "Hello", excited: bool = false): String {
    const mark = if excited { "!" } else { "." }
    return "{greeting}, {name}{mark}"
}

fn main() {
    print(greet("Ada"))
    print(greet("Grace", greeting: "Welcome", excited: true))
    print(greet("Alan", excited: true))
}
```

## Several values

A function can return a tuple, and the caller can take it apart.

```uni
fn divmod(a: i64, b: i64): (i64, i64) {
    return (a / b, a % b)
}

fn main() {
    const (q, r) = divmod(17, 5)
    print("17 = 5 * {q} + {r}")
}
```

## Recursion

A function can call itself.

```uni
fn factorial(n: i64): i64 {
    if n <= 1 {
        return 1
    }
    return n * factorial(n - 1)
}

fn main() {
    for n in 1..=6 {
        print("{n}! = {factorial(n)}")
    }
}
```

## Order does not matter

Functions can be declared in any order in a file; `main` can come first.

```uni
fn main() {
    print(double(21))
}

fn double(x: i64): i64 {
    return x * 2
}
```

How arguments are passed, read-only, `mut` or `own`, is the subject of
[Ownership](/learn/ownership/).

**Try it:** write a function `cube` and print the cubes of 1 to 5.
