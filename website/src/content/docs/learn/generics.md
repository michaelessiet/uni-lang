---
title: Generics and interfaces
description: Generic functions and types, interfaces, and `any Interface` for values of different types.
sidebar:
  order: 16
---

## Generic functions

A type parameter goes in angle brackets after the name. Uni compiles one copy of the
function for each type it is used with, so a generic function costs nothing at run time.

```uni
fn first_or<T>(items: [T], own fallback: T): T {
    if items.len == 0 {
        return fallback
    }
    return items[0].copy()
}

fn main() {
    print(first_or([3, 4], 0))
    print(first_or([1.5], 0.0))
    const none: List<i64> = []
    print(first_or(none, -1))
    print(first_or(["tea"], "water"))
}
```

The function returns a copy of the first item, since the items belong to the list, and it
takes `fallback` over with `own`, so it can hand it back.

## Interfaces

An interface lists methods. A struct says `implements` and provides them. A bound such as
`T: Shape` lets a generic function call those methods.

```uni
import math

interface Shape {
    fn area(self): f64
    fn name(self): str
}

struct Circle implements Shape {
    radius: f64

    fn area(self): f64 { return math.PI * self.radius * self.radius }
    fn name(self): str { return "circle" }
}

struct Square implements Shape {
    side: f64

    fn area(self): f64 { return self.side * self.side }
    fn name(self): str { return "square" }
}

fn describe<T: Shape>(shape: T): String {
    return "{shape.name()} with area {shape.area():.2}"
}

fn main() {
    print(describe(Circle { radius: 1.0 }))
    print(describe(Square { side: 2.0 }))
}
```

## Mixing types with `any`

A list holds values of one type. To keep circles and squares in one list, box them as
`any Shape`. Calls then go through a table of methods picked at run time.

```uni
interface Shape {
    fn area(self): f64
}

struct Circle implements Shape {
    radius: f64
    fn area(self): f64 { return 3.14159 * self.radius * self.radius }
}

struct Square implements Shape {
    side: f64
    fn area(self): f64 { return self.side * self.side }
}

fn total_area(shapes: [Box<any Shape>]): f64 {
    var total = 0.0
    for shape in shapes {
        total += shape.area()
    }
    return total
}

fn main() {
    const shapes: List<Box<any Shape>> = [Box.new(Circle { radius: 1.0 }), Box.new(Square { side: 3.0 })]
    print("total area: {total_area(shapes):.2}")
}
```

## Generic types

```uni
struct Stack<T> {
    items: List<T>

    fn new(): Stack<T> {
        return Stack<T> { items: [] }
    }

    fn push(mut self, own item: T) { self.items.push(item) }
    fn pop(mut self): T? { return self.items.pop() }
}

fn main() {
    var stack = Stack<String>.new()
    stack.push("first")
    stack.push("second")
    print(stack.pop() ?? "empty")
    print(stack.pop() ?? "empty")
    print(stack.pop() ?? "empty")
}
```

## Built-in interfaces

Some interfaces come with the language. `Ord` lets values be compared with `<` and `>`, and
structs get it automatically: their fields compare in order.

```uni
struct Version {
    major: i64
    minor: i64
}

fn largest<T: Ord>(items: [T]): &T {
    var best = 0
    for i in 1..items.len {
        if items[i] > items[best] { best = i }
    }
    return items[best]
}

fn main() {
    print(largest([3, 41, 7, 19]))
    const versions = [Version { major: 1, minor: 9 }, Version { major: 2, minor: 1 }, Version { major: 2, minor: 0 }]
    print(largest(versions))
}
```

`Display` (used by `print` and `"{x}"`) is covered in [Structs](/learn/structs/). The full
rules are in the [reference](/reference/language/11-generics-and-interfaces/).

**Try it:** add a `Triangle` to the `any Shape` example.
