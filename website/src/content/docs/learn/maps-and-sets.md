---
title: Maps and sets
description: Map<K, V> for values looked up by key, and Set<T> for unique values.
sidebar:
  order: 9
---

`Map<K, V>` stores values under keys. Maps keep the order keys were first inserted in.

```uni
fn main() {
    var ages = Map<String, i64> { "ana": 31, "ben": 27 }
    ages["cy"] = 45
    print(ages)
    print(ages.get("ben") ?? 0)
    print(ages.get("zoe") ?? 0)
    print(ages.contains("ana"))
    print(ages.len)
}
```

`map[key]` stops the program if the key is missing; `get` gives an optional instead.

## Looping over a map

```uni
fn main() {
    const prices = Map<String, f64> { "tea": 2.5, "cake": 3.75 }
    for item, price in prices {
        print("{item}: {price:.2}")
    }
}
```

## Counting

`get_or_insert` gives the value's slot, adding a default first if the key is missing, so it
can be changed in place.

```uni
fn main() {
    var counts = Map<String, i64>.new()
    for word in "the cat and the hat".split(" ") {
        counts.get_or_insert(word, 0) += 1
    }
    print(counts)
}
```

## Removing

```uni
fn main() {
    var stock = Map<String, i64> { "apples": 3, "pears": 0 }
    const gone = stock.remove("pears")
    print(gone)
    print(stock)
}
```

## Sets

`Set<T>` holds each value once. `insert` says whether the value was new.

```uni
fn main() {
    var seen = Set<i64>.new()
    for n in [3, 1, 3, 7, 1] {
        if !seen.insert(n) {
            print("{n} again")
        }
    }
    print(seen)
    print(seen.contains(7))
}
```

**Try it:** count the letters in a word with a `Map<char, i64>` and `chars()`.
