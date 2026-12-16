---
title: Constants and variables
description: const for values that never change, var for values that do, and how types are written.
sidebar:
  order: 2
---

A binding gives a value a name. Uni has two kinds: `const` for a value that never changes,
and `var` for one that does. There is no `let`.

```uni
fn main() {
    const name = "Ada"      // cannot change
    var score = 40          // can change
    score += 2
    print("{name} has {score} points")
}
```

Changing a `const` is a compile error. Press **Edit**, add the line `name = "Grace"` before
the `print`, and **Run**: the compiler says what is wrong and how to fix it.

## Types

Inside a function, the type of a binding is worked out from its value. Write it after a colon
when you want a different one, or when there is no value to work it out from.

```uni
fn main() {
    const count = 3             // i64, the default integer
    const price = 9.99          // f64, the default float
    const ready = true          // bool
    const letter = 'u'          // char
    const small: u8 = 200       // an unsigned 8-bit integer, written out
    print("{count} {price} {ready} {letter} {small}")
}
```

## `const` is deep

Nothing reachable through a `const` can change: not its fields, not the items of a list it
holds. Use `var` for anything you will change.

```uni
fn main() {
    var items: List<i64> = [1, 2, 3]
    items.push(4)       // fine: `items` is a var
    print(items)

    const fixed = [1, 2, 3]
    print(fixed.len)    // reading is always fine
}
```

## Constants at the top of a file

A binding outside any function is a constant known when the program is compiled. There are
no global variables that change.

```uni
const MAX_USERS = 100
const GREETING = "welcome"

fn main() {
    print("{GREETING}, up to {MAX_USERS} users")
}
```

## Names

Names of bindings and functions are `snake_case`; types are `PascalCase`; top-level constants
are `UPPER_CASE`. A name starting with `_` is one you mean not to use.

**Try it:** make `score` a `const` in the first example and see what the compiler says.
