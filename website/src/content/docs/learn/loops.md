---
title: Loops
description: for over ranges and collections, while, break and continue.
sidebar:
  order: 6
---

`for` runs a block once for each item of a range or a collection.

```uni
fn main() {
    for i in 0..3 {         // 0, 1, 2: the end is left out
        print(i)
    }
    for i in 1..=3 {        // 1, 2, 3: the end is included
        print("round {i}")
    }
}
```

## Over a list

```uni
fn main() {
    const fruits = ["apple", "banana", "cherry"]
    for fruit in fruits {
        print(fruit)
    }
    for i, fruit in fruits {    // the index too
        print("{i}: {fruit}")
    }
}
```

## Steps and reverse

```uni
fn main() {
    for n in (0..20).step(5) {
        print(n)
    }
}
```

## `while`

`while` repeats as long as its condition is `true`.

```uni
fn main() {
    var n = 27
    var steps = 0
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
        steps += 1
    }
    print("27 reaches 1 in {steps} steps")
}
```

## `break` and `continue`

`break` leaves the loop; `continue` skips to the next round.

```uni
fn main() {
    for n in 1..100 {
        if n % 2 == 0 {
            continue
        }
        if n > 9 {
            break
        }
        print(n)
    }
}
```

## FizzBuzz

```uni
fn main() {
    for n in 1..=15 {
        if n % 15 == 0 {
            print("FizzBuzz")
        } else if n % 3 == 0 {
            print("Fizz")
        } else if n % 5 == 0 {
            print("Buzz")
        } else {
            print(n)
        }
    }
}
```

**Try it:** make FizzBuzz count to 30, and print `Fizz` for multiples of 4 instead.
