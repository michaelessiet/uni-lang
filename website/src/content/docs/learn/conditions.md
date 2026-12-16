---
title: Conditions
description: if and else, comparisons and logic, and if as a value.
sidebar:
  order: 5
---

`if` runs a block when a condition is `true`. The condition needs no parentheses; the braces
are always written.

```uni
fn main() {
    const temperature = 23
    if temperature > 30 {
        print("hot")
    } else if temperature > 15 {
        print("pleasant")
    } else {
        print("cold")
    }
}
```

## Comparisons and logic

`==`, `!=`, `<`, `<=`, `>` and `>=` compare. `&&` is and, `||` is or, and `!` is not.

```uni
fn main() {
    const age = 20
    const member = true
    print(age >= 18 && member)
    print(age < 13 || age > 65)
    print(!member)
    print("abc" == "abc")
}
```

Only a `bool` can be a condition: `if count` is an error, write `if count != 0`.

## `if` as a value

An `if` with an `else` can be used as a value. Each branch's last expression is the value.

```uni
fn main() {
    const n = 7
    const kind = if n % 2 == 0 { "even" } else { "odd" }
    print("{n} is {kind}")
}
```

## Matching several cases

For a choice between many values, `match` is clearer than a chain of `else if`. It is covered
in [Enums and match](/learn/enums/), and works on numbers and text too.

```uni
fn main() {
    const day = 6
    const name = match day {
        1 | 2 | 3 | 4 | 5 => "a weekday"
        6 | 7 => "the weekend"
        _ => "not a day"
    }
    print(name)
}
```

**Try it:** change `temperature` so the first example prints `cold`.
