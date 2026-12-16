---
title: Syntax and printing
description: What a Uni program looks like, how to print, and how comments work.
sidebar:
  order: 1
---

A Uni program is a file ending in `.uni`. It starts at a function called `main`.

```uni
fn main() {
    print("Hello, world!")
}
```

- `fn` declares a function. `main` takes nothing and returns nothing here.
- The body is between `{` and `}`.
- `print` writes a value and a line break to standard output.

To run a file on your own machine, save it as `hello.uni` and type `uni run hello.uni`.

## Statements and lines

A statement ends at the end of its line. There are no semicolons. Indent with four spaces;
`uni fmt` puts any file in that shape for you.

```uni
fn main() {
    print("one")
    print("two")
    print(1 + 2)
}
```

`print` takes any value: text, numbers, lists, and the structs and enums you define later.

```uni
fn main() {
    print(42)
    print(3.5)
    print(true)
    print([1, 2, 3])
    print("text inside a list is quoted: {["a", "b"]}")
}
```

## Putting values in text

Write an expression in braces inside a string, and its value goes there. This is called
interpolation, and it is how Uni builds text: there is no `+` for strings.

```uni
fn main() {
    const language = "Uni"
    const year = 2026
    print("{language} in {year}")
    print("two plus two is {2 + 2}")
}
```

To write a brace itself, put a backslash before it: `\{` and `\}`.

```uni
fn main() {
    print("a set looks like \{1, 2\}")
}
```

## Comments

`//` starts a comment that runs to the end of the line. `///` above a declaration is a
documentation comment: it is Markdown, and `uni doc` and editors show it.

```uni
/// Says hello. Documentation comments describe what comes after them.
fn greet() {
    print("hello")   // a comment after code
}

fn main() {
    // This line is not run.
    greet()
}
```

## Standard error

`eprint` writes to standard error instead, for messages that are not the program's output.

```uni
fn main() {
    print("this is output")
    eprint("this is a message on standard error")
}
```

**Try it:** change the first example to print your own name, then add a second `print` line.
