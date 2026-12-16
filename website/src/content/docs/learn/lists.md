---
title: Lists
description: List<T> for a growable sequence, indexing, slices, and the common list methods.
sidebar:
  order: 8
---

`List<T>` holds any number of values of one type, in order. A list literal is written in
square brackets. Write the type, `List<i64>`, when the list will grow: on its own,
`[70, 95, 82]` is a fixed-size array (see the end of this page).

```uni
fn main() {
    var scores: List<i64> = [70, 95, 82]
    scores.push(64)
    print(scores)
    print(scores.len)
    print(scores[0])
    print(scores.last() ?? 0)
}
```

`len` is a field. `list[i]` reads an item; an index past the end stops the program with the
file and line, in every build.

## Changing a list

A list in a `var` can change; one in a `const` cannot.

```uni
fn main() {
    var names: List<str> = ["ana", "ben"]
    names.push("cy")
    names.insert(0, "zoe")
    print(names)
    const removed = names.remove(1)
    print("removed {removed}, left {names}")
    print(names.pop() ?? "nothing")
    names.sort()
    print(names)
}
```

## Searching and sorting

```uni
fn main() {
    var numbers: List<i64> = [5, 3, 9, 1, 7]
    print(numbers.contains(9))
    numbers.sort()
    print(numbers)
    numbers.reverse()
    print(numbers)
    numbers.retain((n) => n > 4)
    print(numbers)
}
```

## Slices

`list[a..b]` is a view of the items from `a` up to `b`. A function that takes `[T]` accepts a
whole list or a slice of one.

```uni
fn total(items: [i64]): i64 {
    var sum = 0
    for x in items {
        sum += x
    }
    return sum
}

fn main() {
    const numbers = [1, 2, 3, 4, 5]
    print(total(numbers))
    print(total(numbers[1..4]))
}
```

## Lists of lists

```uni
fn main() {
    const grid = [[1, 2, 3], [4, 5, 6]]
    for row in grid {
        print(row)
    }
    print(grid[1][2])
}
```

## Fixed-size arrays

`[T; N]` is an array of exactly `N` items, stored in place with no allocation.

```uni
fn main() {
    const rgb: [u8; 3] = [255, 128, 0]
    print(rgb)
    print(rgb.len)
}
```

Every list method is in [built-in types](/std/builtins/#listt-arrays-and-slices).
[Closures and iterators](/learn/closures/) shows `map`, `filter` and `sum`.

**Try it:** keep only the even numbers with `retain`.
