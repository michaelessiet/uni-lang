---
title: Your first program
description: Make a project with uni new, run it, change it, build an executable and fix errors with the compiler's help.
sidebar:
  order: 3
---

This page walks through a small program on your own computer. If you have not installed Uni
yet, see [Install Uni](/start/install/); or follow along in the browser, since every example
here runs.

## Make a project

```sh
uni new greeter
cd greeter
```

`uni new` makes a folder with three files:

```text
greeter/
├── .gitignore
├── uni.toml        the project's name, version and dependencies
└── main.uni        the program
```

`main.uni` holds a program that prints one line. Every program starts at `fn main()`:

```uni
fn main() {
    print("hello from greeter")
}
```

Run it:

```sh
uni run .
```

`uni run` builds the program in debug mode, with every check on, and runs it. A folder means
its `main.uni`.

## Change it

Replace `main.uni` with a program that reads the command line:

```uni
import os

fn greeting(name: str, hour: i64): String {
    const part = if hour < 12 { "morning" } else if hour < 18 { "afternoon" } else { "evening" }
    return "Good {part}, {name}!"
}

fn main() {
    const argv = os.args()
    const name = if argv.len > 1 { argv[1] } else { "world" }
    print(greeting(name, 9))
    print(greeting(name, 20))
}
```

```sh
uni run . Ada
```

```
Good morning, Ada!
Good evening, Ada!
```

`os.args()` is the command line, starting with the program's own name, so `argv[1]` is the
first argument. In the browser there are no arguments, so it greets the world. For flags and
options, the [`args` module](/std/args/) parses them and writes the `--help` text.

## Let the compiler help

Make a mistake on purpose: change `name` to `nmae` in the first `print`, and run again.

```
error[E0110]: unknown name `nmae`
   --> main.uni:11:20
    |
 10 |     const name = if argv.len > 1 { argv[1] } else { "world" }
    |           ---- a similar name is declared here
 11 |     print(greeting(nmae, 9))
    |                    ^^^^ not declared in this scope
suggestion: change `nmae` to `name` on line 11
```

Every error has a code. `uni explain E0110` describes it with an example, and `uni fix`
applies the suggested fix for you. `uni check --json` prints the same errors as JSON, which is
what editors and AI agents read.

## Build an executable

```sh
uni build main.uni --release
./main Ada
```

A release build is optimized C, compiled by your C compiler. To see that C, use
`uni build main.uni --emit-c -o main.c`.

## Keep it tidy

```sh
uni fmt .       # rewrite files in the one standard format
uni test .      # run the `test` blocks
```

## Next

Work through [Learn Uni](/learn/), starting with [syntax](/learn/syntax/), or take
[a tour of Uni](/guides/getting-started/) if you prefer one long page.
