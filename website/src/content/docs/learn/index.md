---
title: Learn Uni
description: Short lessons that teach Uni one idea at a time, with programs you can run and change in the page.
sidebar:
  order: 0
  label: Start learning
---

These lessons teach Uni from the start, one idea per page. Every program in them is whole: it
has a `main` function and runs as it is.

## How the examples work

Each runnable example has a **Run** button under it. The output you see before pressing it was
recorded when this site was built, from a real run. Press **Edit** to change the program, then
**Run** to see what your version does. **Reset** puts the original back, and **Open in
playground** takes the program to the [playground](/playground/), where you can keep working on
it and share a link to it.

```uni
fn main() {
    const name = "Uni"
    print("Hello from {name}!")
}
```

The first time you press **Run**, your browser downloads the Uni compiler and a C compiler built
for WebAssembly (about 30 MB compressed). After that they come from the browser's cache, and a run
takes about a second. Nothing is sent to a server: your program is compiled and run on your own
machine, inside the page.

A few programs use things a web page cannot do, such as starting other programs or opening
network connections. Their output was recorded from a real run, and the page says so under them.

## The lessons

1. [Syntax and printing](/learn/syntax/)
2. [Constants and variables](/learn/variables/)
3. [Numbers](/learn/numbers/)
4. [Text](/learn/text/)
5. [Conditions](/learn/conditions/)
6. [Loops](/learn/loops/)
7. [Functions](/learn/functions/)
8. [Lists](/learn/lists/)
9. [Maps and sets](/learn/maps-and-sets/)
10. [Structs](/learn/structs/)
11. [Enums and match](/learn/enums/)
12. [Optionals](/learn/optionals/)
13. [Errors](/learn/errors/)
14. [Ownership](/learn/ownership/)
15. [Closures and iterators](/learn/closures/)
16. [Generics and interfaces](/learn/generics/)
17. [Shared data](/learn/shared/)
18. [Async and threads](/learn/async/)
19. [Tests](/learn/tests/)
20. [Modules and packages](/learn/modules/)
21. [Calling C](/learn/c/)

When you have finished, the [language reference](/reference/language/) has every rule in
full, and the [standard library](/std/) covers files, JSON, HTTP (with streamed bodies and
server-sent events), databases, user interfaces and the rest. On macOS it can also read and
operate other apps' windows, through [`accessibility`](/std/accessibility/),
[`input`](/std/input/) and [`screen`](/std/screen/).
