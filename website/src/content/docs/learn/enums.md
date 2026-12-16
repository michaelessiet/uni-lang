---
title: Enums and match
description: Types that are one of several cases, each with its own data, and match to handle every case.
sidebar:
  order: 11
---

An `enum` is a value that is exactly one of several cases. Each case can carry data.

```uni
import math

enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
    Dot
}

fn area(shape: Shape): f64 {
    return match shape {
        Circle(r) => math.PI * r * r
        Rect(w, h) => w * h
        Dot => 0.0
    }
}

fn main() {
    const shapes = [Shape.Circle(1.0), Shape.Rect(2.0, 3.0), Shape.Dot]
    for s in shapes {
        print("{s}: {area(s):.2}")
    }
}
```

A case is made with the type's name, `Shape.Circle(1.0)`. Inside `match`, the cases are
written without it.

## `match` covers every case

A `match` must handle every case. Leaving one out is a compile error, so adding a case to an
enum shows you every place that needs to handle it. `_` matches anything left.

```uni
enum Light {
    Red
    Amber
    Green
}

fn next(light: Light): Light {
    return match light {
        Red => Light.Green
        Green => Light.Amber
        Amber => Light.Red
    }
}

fn main() {
    var l = Light.Red
    for _ in 0..4 {
        print(l)
        l = next(l)
    }
}
```

## Patterns

`match` works on numbers, text and tuples too. `|` joins patterns, and `if` adds a guard.

```uni
fn describe(n: i64): str {
    return match n {
        0 => "zero"
        1 | 2 | 3 => "small"
        m if m < 0 => "negative"
        m if m < 100 => "medium"
        _ => "large"
    }
}

fn main() {
    for n in [0, 2, -5, 42, 1000] {
        print("{n}: {describe(n)}")
    }
}
```

## Methods on enums

Enums have methods, like structs.

```uni
enum Coin {
    Penny
    Nickel
    Dime

    fn cents(self): i64 {
        return match self {
            Penny => 1
            Nickel => 5
            Dime => 10
        }
    }
}

fn main() {
    var total = 0
    for c in [Coin.Dime, Coin.Penny, Coin.Dime] {
        total += c.cents()
    }
    print("{total} cents")
}
```

**Try it:** add a `Quarter` case to `Coin` and run it before you handle it in `cents`.
