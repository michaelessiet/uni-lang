---
title: Ownership
description: How Uni frees memory without a garbage collector - owners, moves, copies, views, mut and own.
sidebar:
  order: 14
---

Every value in Uni has one owner. When the owner goes out of scope, the value is freed. There
is no garbage collector and no `free` to call in ordinary code, and no borrow annotations
either: the rules below are all there is.

## Moves and copies

Assigning an owned value, such as a `String` or a `List`, moves it. Using the old name
afterwards is a compile error. `.copy()` makes an independent copy.

```uni
fn main() {
    const names: List<String> = ["ana", "ben"]
    const copy = names.copy()       // an independent copy
    const moved = names             // a move: `names` cannot be used now
    print(moved)
    print(copy)
}
```

Numbers, `bool`, `char` and other small values are simply copied.

## Parameters: read, `mut` or `own`

A parameter is read-only unless it says otherwise:

- no keyword: the function reads the caller's value and cannot change it;
- `mut`: the function may change the caller's value in place, and the call says `mut` too;
- `own`: the function takes the value over, and the caller cannot use it afterwards.

```uni
fn shout(text: str): String {                       // reads
    return text.to_upper()
}

fn add_item(mut items: List<String>, item: str) {   // changes the caller's list
    items.push(item.copy())
}

fn consume(own items: List<String>): i64 {          // takes it over
    return items.len
}

fn main() {
    var names: List<String> = ["ana", "ben"]
    add_item(mut names, "cy")       // `mut` is written at the call too
    print(shout(names[0]))
    print(consume(names))
}
```

Because `mut` is written at the call, you can see at a glance which calls may change what.

## Views

A view points into data owned elsewhere: `str`, a slice `[T]`, or an item read from a list.
While a view is in use, its owner cannot change, and the compiler checks this.

```uni
fn longest(words: [String]): &String {
    var best = 0
    for i in 1..words.len {
        if words[i].len > words[best].len {
            best = i
        }
    }
    return words[best]
}

fn main() {
    const words: List<String> = ["tea", "coffee", "milk"]
    const w = longest(words)        // a view into `words`
    print(w)
}
```

## Changing a part in place

`mut name = place` gives a name to an item, a field or a map entry, so you can change it where
it is.

```uni
fn main() {
    var lists: List<List<i64>> = [[1], [2]]
    mut first = lists[0]
    first.push(10)
    print(lists)
}
```

## Cleaning up with `drop`

A type with a `drop` method runs it when its value's owner ends: at the end of a scope, on
`return`, or when the value is replaced. Files, sockets and database connections in the
standard library close themselves this way.

```uni
struct Lease {
    id: i64

    fn drop(mut self) {
        print("lease {self.id} given back")
    }
}

fn main() {
    const a = Lease { id: 1 }
    if true {
        const b = Lease { id: 2 }
        print("using {b.id}")
    }
    print("using {a.id}")
}
```

The full rules are in the [language reference](/reference/language/10-memory/).

**Try it:** in the first example, add `print(names)` after the move and read the error.
