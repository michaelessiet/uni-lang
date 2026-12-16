---
title: Text
description: String and str, building text with interpolation, multi-line strings, and the common text methods.
sidebar:
  order: 4
---

Uni has two text types:

- `String` owns its text and can grow.
- `str` is a view of text owned somewhere else. A string literal is a `str`.

A function that only reads text takes `str`, and a `String` can be passed where a `str` is
wanted. Text is UTF-8, and lengths are in bytes.

```uni
fn main() {
    const greeting = "Hello, World"
    print(greeting.len)                 // a field: no parentheses
    print(greeting.to_upper())
    print(greeting.contains("World"))
    print(greeting.starts_with("Hell"))
    print(greeting.replace("World", "Uni"))
    print(greeting.find("World") ?? -1)
}
```

## Building text

Text is built with interpolation. A format can follow a colon.

```uni
fn main() {
    const name = "Ada"
    const score = 42
    print("{name} scored {score}")
    print("[{name:<6}] [{name:>6}]")
    print("{name.to_lower()} has {name.len} letters")
}
```

To build text a piece at a time, use a `var` `String` and `push`.

```uni
fn main() {
    var out = String.new()
    for i in 1..=3 {
        out.push("{i} ")
    }
    out.push("go!")
    print(out)
}
```

## Several lines

A string in `"""` spans lines. The indentation of the closing `"""` is taken off every line.

```uni
fn main() {
    const name = "Ada"
    const card = """
        Name:  {name}
        Score: 42
        """
    print(card)
}
```

## Splitting and trimming

`split` and `lines` give iterators of pieces; `trim` takes spaces off both ends.

```uni
fn main() {
    for word in "red,green,blue".split(",") {
        print(word)
    }
    const padded = "   spaced out   "
    print("[{padded.trim()}]")
    const lines = "one\ntwo\nthree".lines().count()
    print("{lines} lines")
}
```

## Characters

`chars()` gives each character, decoded from UTF-8. A `char` is written in single quotes.

```uni
fn main() {
    var vowels = 0
    for c in "programming language".chars() {
        if c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u' {
            vowels += 1
        }
    }
    print("{vowels} vowels")
}
```

## Slices of text

`text[a..b]` is a view of the bytes from `a` up to, but not including, `b`.

```uni
fn main() {
    const word = "language"
    print(word[0..4])
    print(word[4..word.len])
}
```

Every method is listed in [built-in types](/std/builtins/#str-and-string).

**Try it:** change the vowel counter to count the letter `g` instead.
