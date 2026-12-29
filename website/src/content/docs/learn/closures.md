---
title: Closures and iterators
description: Functions as values, closures, and iterator chains with map, filter and sum.
sidebar:
  order: 15
---

A closure is a function written inline: `(x) => expression`, or `(x) => { ... }` for a body
of statements.

```uni
fn apply_twice(value: i64, f: fn(i64): i64): i64 {
    return f(f(value))
}

fn main() {
    print(apply_twice(3, (x) => x * x))
    print(apply_twice(10, (x) => {
        const half = x / 2
        return half + 1
    }))
}
```

`fn(i64): i64` is the type of a function that takes an `i64` and returns one.

## Returning a closure

A closure can capture values from where it was made. A closure that is returned or stored
keeps its own copies of what it uses.

```uni
fn make_adder(amount: i64): fn(i64): i64 {
    return (x) => x + amount
}

fn main() {
    const add_five = make_adder(5)
    const add_ten = make_adder(10)
    print(add_five(1))
    print(add_ten(1))
}
```

## Trailing blocks

When the last parameter is a function with no parameters, `fn()`, the call can pass it as a
block after the argument list.

```uni
fn repeat(times: i64, body: fn()) {
    for i in 0..times {
        body()
    }
}

fn main() {
    var total = 0
    repeat(3) {
        total += 2
    }
    print(total)
}
```

`return` is not allowed inside a trailing block, since the block is part of the call.

## Keeping what a closure is given

A closure passed to a call can set variables of the function around it, as `total` is set
above. What its parameters hold is only lent to it for the call, so keeping one in such a
variable needs `.copy()`, and a variable that can hold the copy: a `String` here, not a `str`.

```uni
fn each(names: [str], visit: fn(str)) {
    for name in names {
        visit(name)
    }
}

fn main() {
    const names = ["ada", "grace", "linus"]
    var last: String = ""
    each(names, (s) => { last = s.copy() })
    print(last)
}
```

Writing `last = s` instead is a compile error (E0318): `last` would point into `s`, which
the closure has only while it is called.

## Iterator chains

`iter()` starts a chain over a list. `map`, `filter`, `enumerate`, `take` and `skip` transform
it, and `to_list`, `find`, `position`, `first`, `last`, `sum`, `count`, `any` and `all` finish it.
A chain compiles to a single loop, which stops as soon as the answer is known.

```uni
fn main() {
    const numbers = [1, 2, 3, 4, 5, 6]
    const even_squares = numbers.iter().filter((n) => n % 2 == 0).map((n) => n * n).to_list()
    print(even_squares)
    print(numbers.iter().map((n) => n * n).sum())
    print(numbers.iter().filter((n) => n > 3).count())
    print(numbers.iter().any((n) => n > 5))
    print(numbers.iter().all((n) => n > 0))
    print(numbers.iter().find((n) => n * n > 10) ?? 0)
    print(numbers.iter().skip(1).take(2).to_list())
}
```

Chains work on text too:

```uni
fn main() {
    const text = "one two three four"
    const long_words = text.split(" ").filter((w) => w.len > 3).to_list()
    print(long_words)
    for (i, w) in text.split(" ").enumerate() {
        print("{i} {w}")
    }
}
```

## Sorting with a closure

```uni
fn main() {
    var words = ["banana", "kiwi", "apple"]
    words.sort_by((a, b) => a.len < b.len)
    print(words)
}
```

**Try it:** use a chain to add up the odd numbers from 1 to 99.
