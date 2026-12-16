---
title: Optionals
description: T? for a value that may be missing, with ??, if const, ?. and match. There is no null.
sidebar:
  order: 12
---

Uni has no `null`. A value that may be missing has an optional type, written `T?`. It is
either `Some(value)` or `None`.

```uni
fn find_user(id: i64): String? {
    if id == 1 {
        return "ada"            // becomes Some("ada")
    }
    return None
}

fn main() {
    print(find_user(1))
    print(find_user(2))
}
```

## Getting the value out

`??` gives a fallback when there is no value. `if const` runs a block only when there is one.

```uni
fn find_user(id: i64): String? {
    return if id == 1 { "ada" } else { None }
}

fn main() {
    print(find_user(2) ?? "nobody")
    if const name = find_user(1) {
        print("found {name}")
    }
}
```

`match` handles both cases, and `while const` loops as long as there is a value.

```uni
fn main() {
    var stack: List<i64> = [1, 2, 3]
    while const top = stack.pop() {
        print("popped {top}")
    }
    match stack.last() {
        Some(x) => print("last is {x}")
        None => print("the stack is empty")
    }
}
```

## Chains

`?.` goes on only when there is a value, and gives `None` otherwise.

```uni
struct User {
    name: String
}

fn lookup(id: i64): User? {
    return if id == 7 { User { name: "Grace" } } else { None }
}

fn main() {
    print(lookup(7)?.name ?? "unknown")
    print(lookup(8)?.name ?? "unknown")
}
```

## When you are sure

`opt!` takes the value and stops the program in a debug build if there is none. Use it only
when a missing value would be a bug.

```uni
fn main() {
    const numbers = [4, 8, 15]
    print(numbers.first()!)
}
```

**Try it:** change `numbers` to an empty list, `const numbers: List<i64> = []`, and run it.
