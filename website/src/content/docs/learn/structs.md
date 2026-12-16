---
title: Structs
description: Your own types with named fields, defaults, methods and static functions.
sidebar:
  order: 10
---

A `struct` groups named fields into one type. Its methods live inside it.

```uni
struct Point {
    x: f64
    y: f64
}

fn main() {
    const p = Point { x: 3.0, y: 4.0 }
    print(p.x)
    print(p)
}
```

Every struct can be printed as it is.

## Methods

A method takes `self` first. It reads the struct; `mut self` lets it change the struct, and
then it can only be called on a `var`.

```uni
import math

struct Point {
    x: f64
    y: f64 = 0.0                    // a default

    fn distance_to(self, other: Point): f64 {
        const dx = self.x - other.x
        const dy = self.y - other.y
        return math.sqrt(dx * dx + dy * dy)
    }

    fn move_by(mut self, dx: f64) {
        self.x += dx
    }

    fn origin(): Point {            // no `self`: called as Point.origin()
        return Point { x: 0.0 }
    }
}

fn main() {
    var p = Point { x: 3.0, y: 4.0 }
    print(p.distance_to(Point.origin()))
    p.move_by(1.0)
    print(p)
}
```

## Choosing how it prints

A struct that implements `Display` prints the way its `display` method says, everywhere,
including inside lists and interpolation.

```uni
struct Money implements Display {
    cents: i64

    fn display(self): String {
        return "${self.cents / 100}.{self.cents % 100:02}"
    }
}

fn main() {
    const price = Money { cents: 1999 }
    print(price)
    print("total: {price}")
    print([Money { cents: 5 }, Money { cents: 250 }])
}
```

## Structs are values

Assigning a struct moves it, and comparing two with `==` compares their fields.

```uni
struct Size {
    w: i64
    h: i64
}

fn main() {
    const a = Size { w: 2, h: 3 }
    const b = Size { w: 2, h: 3 }
    print(a == b)
    const c = a.copy()
    print(c)
}
```

**Try it:** add a method `area(self): i64` to `Size` and print it.
