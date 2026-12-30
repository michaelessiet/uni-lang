# Getting started with Uni

This guide installs Uni, runs a first program, sets up a project, and then walks through
the language in short pieces you can paste into a file and run. [SPEC.md](../../SPEC.md) is
the full reference; this is the short way in.

Uni is experimental (0.1). Expect breaking changes. It runs on Linux and macOS, on x86_64
and arm64; on Windows, use WSL.

## Install

```
curl -fsSL https://raw.githubusercontent.com/michaelessiet/uni-lang/main/install.sh | sh
```

This puts `uni` in `~/.uni/bin` and prints the line to add to your `PATH`. The
[README](../../README.md#install) lists the other ways: release archives, `cargo install`,
and building from source.

Uni turns your program into C and hands it to the C compiler on your machine, so you need
one: `clang`, `cc` or `gcc`. On macOS run `xcode-select --install`; on Linux install `clang`
or `gcc` with your package manager. Check that everything is in place:

```
uni --version
```

## Hello, world

Save this as `hello.uni`:

```uni
fn main() {
    const name = "world"
    print("Hello, {name}!")
}
```

```
$ uni run hello.uni
Hello, world!
```

`uni run` builds a debug version of the program and runs it. Builds are cached, so running
it again without changes compiles nothing.

## The commands

| Command | What it does |
|---|---|
| `uni run FILE [ARGS]` | Build in debug mode and run. A folder means its `main.uni` |
| `uni run --watch FILE` | The same, and again every time a file of the program changes |
| `uni dev FILE` | Run, and put changed code into the running program without losing its state ([live reload](../live-reload.md)) |
| `uni build FILE` | Build an executable named after the file. `--release` optimises it, `-o PATH` names it; `--static`, `--target`, `--profile` and `--sanitize` are in [Building and shipping](building.md) |
| `uni test [PATHS]` | Run the `test` blocks and the examples in doc comments |
| `uni bench [PATHS]` | Time the `@bench` functions in a release build |
| `uni doc [PATH]` | Write HTML documentation from the `///` comments, in `doc/` |
| `uni check [PATHS]` | Report errors without building; `--json` for tools |
| `uni fmt [PATHS]` | Rewrite files in the one canonical format; `--check` only lists them |
| `uni fix [PATHS]` | Apply every fix the compiler marks as safe |
| `uni explain CODE` | Describe an error code, with a wrong and a right program |

Paths default to the current folder. `uni help` lists everything.

Debug builds check for bugs as they happen: an index out of bounds, an integer overflow,
`opt!` on `None`. The program stops with a message and the place in your source. Release
builds keep the bounds checks, which cost almost nothing, and leave the others out, as C
does.

```
uni build hello.uni                  # ./hello, a debug build
uni build --release hello.uni -o hi  # ./hi, optimised
```

Every compiler error has a code, points at what caused it, and carries a fix when there is
an exact one:

```
$ uni check oops.uni
error[E0201]: cannot assign to `total` because it is declared `const`
  --> oops.uni:3:5
   |
 2 |     const total = 0
   |     ----- declared immutable here
 3 |     total += 5
   |     ^^^^^ assignment here
fix: change `const` to `var` on line 2
```

`uni fix oops.uni` applies that fix; `uni explain E0201` says more.

## A project

```
$ uni new app
created app: run it with `uni run app`
$ uni run app
hello from app
```

`uni new` makes a folder with `main.uni`, a `.gitignore` and `uni.toml`:

```toml
[package]
name = "app"
version = "0.1.0"
edition = "2026"
uni = ">=0.1"

[dependencies]
```

`edition` is the edition of the language the package is written in, and `uni` the oldest
compiler that builds it; [docs/stability.md](../stability.md) says what each promises.
`uni.toml` marks the project's root. `import util.money` loads `util/money.uni` from there,
whichever file the import is in. Items, and the fields and methods of types, are private to
their file unless marked `pub`:

```uni
// util/money.uni
pub struct Money {
    pub cents: i64
}

pub fn format(m: Money): String {
    return "${m.cents / 100}.{pad(m.cents % 100)}"
}

fn pad(n: i64): String {            // private to this file
    return if n < 10 { "0{n}" } else { "{n}" }
}
```

```uni
// main.uni
import util.money
import util.money.{Money}

fn main() {
    const price = Money { cents: 1205 }
    print(money.format(price))      // $12.05
}
```

### Dependencies

Packages are git repositories with a `uni.toml`; their versions are the repository's tags.

```
uni add https://github.com/someone/uni-greet          # the newest release
uni add greet https://github.com/someone/uni-greet 1.2.0
uni add greet --path ../greet                         # a folder on this machine
```

`uni add` writes the dependency into `uni.toml`, and the first build writes `uni.lock` with
the exact commit and a hash of every package. Commit both. A package's files are imported
with `pkg`:

```uni
import pkg greet                    // greet.uni at the package's root

fn main() {
    print(greet.hello("Ada"))
}
```

`uni deps` lists what the build uses, `uni update` moves to newer compatible releases and
`uni remove NAME` drops one. Versions are chosen by minimal version selection, so a build
never changes because someone published a release. SPEC.md section 12.1 has the details.

## Editors

`uni lsp` is a language server: errors as you type, formatting, fixes, hover, go to
definition, rename and completion. [editors/](../../editors/README.md) has extensions and
grammars for VS Code, Zed, Neovim, Helix, Vim, Emacs, JetBrains editors, Sublime Text and
more, each with its install steps.

## A tour of the language

Each piece below is a whole program. Save it as a `.uni` file and `uni run` it.

### 1. Values and bindings

```uni
const MAX_USERS = 100

fn main() {
    const name = "Ada"              // cannot change
    var score = 40                  // can change
    score += 2
    var small: u8 = 200             // the type, written out
    small -= 1
    const ratio = score as f64 / 3.0
    print("{name} has {score} points, {small}, {ratio:.2}")
    print("[{name:<6}] [{score:>5}] [{score:05}] [{255:x}] of {MAX_USERS}")
    const card = """
        Name:  {name}
        Score: {score}
        """
    print(card)
}
```

```
Ada has 42 points, 199, 14.00
[Ada   ] [   42] [00042] [ff] of 100
Name:  Ada
Score: 42
```

- `const` is deep: nothing reachable through it can change. `var` can.
- Types are inferred inside functions. There are no implicit numeric conversions; `as`
  converts. Integers are `i8` to `i64` and `u8` to `u64`, floats `f32` and `f64`.
- Statements end at the end of a line. There are no semicolons.
- Text is built with interpolation, `"{expr}"` or `"{expr:format}"`, not with `+`.
- A `"""` string spans lines. The indentation of the closing `"""` is removed from every
  line, and the last line break is dropped.
- Top-level bindings are constants known at compile time. There are no mutable globals.

### 2. Functions

```uni
fn greet(name: str, greeting: str = "Hello", excited: bool = false): String {
    const mark = if excited { "!" } else { "." }
    return "{greeting}, {name}{mark}"
}

fn divmod(a: i64, b: i64): (i64, i64) {
    return (a / b, a % b)
}

fn main() {
    print(greet("Ada"))
    print(greet("Grace", greeting: "Welcome", excited: true))
    const (q, r) = divmod(17, 5)
    print("{q} remainder {r}")
}
```

```
Hello, Ada.
Welcome, Grace!
3 remainder 2
```

Parameter and return types are always written. Any argument may be passed by name, and
parameters may have defaults. `return` is always explicit.

`str` is a view of text owned elsewhere; `String` owns its text. A function that only
reads text takes `str`, and a `String` passes to it as one.

### 3. Control flow

```uni
fn main() {
    for n in 1..=15 {
        if n % 15 == 0 {
            print("FizzBuzz")
        } else if n % 3 == 0 {
            print("Fizz")
        } else if n % 5 == 0 {
            print("Buzz")
        } else {
            print(n)
        }
    }

    var n = 27
    var steps = 0
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
        steps += 1
    }
    print("27 reaches 1 in {steps} steps")

    for i, word in ["zero", "one", "two"] {
        if i == 1 {
            continue
        }
        print("{i}: {word}")
    }
    for j in (0..20).step(5) {
        print(j)
    }
}
```

`a..b` leaves out `b` and `a..=b` includes it. `if` and `match` can be values. `for i, x`
gives the index too.

### 4. Structs and methods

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

    fn origin(): Point {            // no `self`: called as `Point.origin()`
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

```
5.0
Point { x: 4.0, y: 4.0 }
```

Fields and methods live together. A method that changes its struct takes `mut self`, and
can only be called on a `var`. Everything can be printed; implement `Display` to choose how.

### 5. Enums and `match`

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
    const n = 7
    const kind = match n {
        0 => "zero"
        1 | 2 | 3 => "small"
        m if m < 10 => "medium"         // a guard: the arm runs only when it is true
        _ => "large"
    }
    print(kind)
}
```

```
Circle(1.0): 3.14
Rect(2.0, 3.0): 6.00
Dot: 0.00
medium
```

A `match` must cover every case; a missing one is a compile error, and an arm with an `if`
guard does not count as covering its pattern. Inside `match` the variants are written
without the type's name.

### 6. Optionals and errors

```uni
fn find_user(id: i64): String? {
    if id == 1 {
        return "ada"
    }
    return None
}

fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?          // on failure, return the error to the caller
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16                     // a plain value becomes Ok(value)
}

fn main(): Result<void> {
    print(find_user(2) ?? "nobody")
    if const name = find_user(1) {
        print("found {name}")
    }

    print(parse_port("8080")?)
    match parse_port("99999") {
        Ok(port) => print("port {port}")
        Err(e) => print("error: {e.message}")
    }
    print(parse_port("http") ?? 80)
    const port = parse_port("0")?       // main fails here: `error: port out of range: 0`
    print(port)
}
```

```
nobody
found ada
8080
error: port out of range: 99999
80
```

and then, on standard error, `error: port out of range: 0`, with exit status 1.

- `T?` is `Some(value)` or `None`. There is no null. `??` gives a fallback, `if const`
  runs only when there is a value, and `opt!` asserts there is one.
- `Result<T>` is a value or an `Error` with a `message`; `Result<T, E>` uses your own error
  type, usually an enum. `?` returns the error to the caller.
- `?` converts between error types. Your own error type becomes an `Error` if it
  implements `Display`, and becomes another error type `E` if `E` has a static
  `fn from(e: YourError): E`. See SPEC.md section 9.4.
- There are no exceptions, and a `Result` cannot be ignored by accident: `_ = f()` discards
  one on purpose.

### 7. Collections

```uni
fn main() {
    var scores: List<i64> = [70, 95, 82]
    scores.push(64)
    scores.sort()
    print("{scores} best {scores.last() ?? 0}")

    var ages = Map<String, i64> { "ana": 31, "ben": 27 }
    ages["cy"] = 45
    print(ages.get("ben") ?? 0)
    for name, age in ages {             // insertion order
        print("{name} is {age}")
    }

    var counts = Map<String, i64>.new()
    for word in "the cat and the hat".split(" ") {
        counts.get_or_insert(word, 0) += 1
    }
    print(counts)

    var seen = Set<i64>.new()
    for n in [3, 1, 3, 7] {
        seen.insert(n)
    }
    print(seen)

    const numbers = [1, 2, 3, 4, 5, 6]
    const even_squares = numbers.iter().filter((n) => n % 2 == 0).map((n) => n * n).to_list()
    print(even_squares)
    print(numbers.iter().map((n) => n * n).sum())
}
```

```
[64, 70, 82, 95] best 95
27
ana is 31
ben is 27
cy is 45
{"the": 2, "cat": 1, "and": 1, "hat": 1}
{3, 1, 7}
[4, 16, 36]
91
```

`List<T>`, `Map<K, V>` and `Set<T>` own their contents. Maps and sets keep insertion order.
An iterator chain compiles to one plain loop. [docs/std/builtins.md](../std/builtins.md)
lists every method.

### 8. Ownership

Memory is freed when its owner goes out of scope. There is no garbage collector and no
manual `free` in safe code.

```uni
fn shout(text: str): String {           // read-only: a view of the caller's text
    return text.to_upper()
}

fn add_item(mut items: List<String>, item: str) {     // may change the caller's list
    items.push(item.copy())
}

fn consume(own items: List<String>): i64 {           // takes ownership
    return items.len
}

fn main() {
    var names: List<String> = ["ana", "ben"]
    add_item(mut names, "cy")           // `mut` is written at the call too
    print(shout(names[0]))

    const copy = names.copy()           // an explicit, independent copy
    const moved = names                 // a move: `names` cannot be used after this
    print(consume(moved))
    print(copy)

    const first = copy[0]               // a view into `copy`
    print(first)
}
```

```
ANA
3
["ana", "ben", "cy"]
ana
```

- A parameter is read-only unless it says `mut` (change the caller's value in place) or
  `own` (take it over). `mut` is written at the call as well, so changes are visible.
- Assigning an owned value moves it. Using it afterwards is a compile error. `.copy()`
  makes a deep copy.
- A view (`str`, `[T]`, or reading `names[0]`) points into data owned elsewhere. While a
  view is in use, its owner cannot change; the compiler checks this.

To change a part of a value where it is, name the place with `mut`:

```uni
fn main() {
    var counts = Map<String, i64>.new()
    for word in "to be or not to be".split(" ") {
        mut n = counts.get_or_insert(word, 0)       // the entry's place in the map
        n += 1
    }
    print(counts)

    var lists: List<List<i64>> = [[1], [2]]
    mut first = lists[0]                            // a name for `lists[0]`
    first.push(10)
    print(lists)
}
```

```
{"to": 2, "be": 2, "or": 1, "not": 1}
[[1, 10], [2]]
```

- `mut name = place` works for an element, a field or a map entry, and costs nothing: it
  is a pointer. `var n = counts.get_or_insert(word, 0)` would copy the number out instead,
  and the compiler says so.
- Until the last use of `first`, `lists` is reached only through it: reading or changing
  `lists` in between is an error, because the place could move under `first`.

A type that holds something outside memory, such as a file descriptor or a C handle,
releases it in a `drop` method, which runs when the value's owner ends:

```uni
struct Lease {
    id: i64

    // Ends the lease early. It takes the lease, so it cannot be used afterwards.
    fn release(own self) {
        print("releasing {self.id} early")
    }

    fn drop(mut self) {
        print("lease {self.id} given back")
    }
}

fn main() {
    const a = Lease { id: 1 }
    const b = Lease { id: 2 }
    b.release()                 // `drop` runs at the end of `release`
    print("working with {a.id}")
}                               // and here for `a`
```

```
releasing 2 early
lease 2 given back
working with 1
lease 1 given back
```

- `drop` runs exactly once: at the end of the scope (also on `return`, `?` and `break`),
  when the value is replaced or removed from a collection, with the last `shared` handle,
  or when a task holding it is cancelled. A value that moved is dropped by its new owner.
- A type with `drop` is moved, never copied: `.copy()` is refused unless the type defines
  `fn copy(self)` itself. To use one value from several places, put it behind `shared`.
- A method that ends the value early, such as `close`, takes `own self` and leaves the
  release to `drop`. Using the value after closing it is then a compile error.
- The standard library's sockets, files of compressed data, database connections and child
  processes work this way: closing them explicitly is optional.

### 9. Shared data

When several parts of a program need the same object, `shared` counts references to it.

```uni
struct Counter {
    hits: i64
}

struct Texture {
    name: String
}

fn main() {
    const grass = shared Texture { name: "grass" }  // never changes
    const also = grass                              // copies the handle, not the texture
    print("{also.name} {ref_count(grass)}")

    const counter = shared mut Counter { hits: 0 }
    const alias = counter
    counter.hits += 1
    alias.hits += 10                                // both handles reach one object
    print(counter.hits)

    const total = Mutex.new(0)                      // for state that threads share
    var tasks: List<Task<void>> = []
    for _ in 0..4 {
        tasks.push(spawn(() => {
            total.lock() += 1
        }))
    }
    while const t = tasks.pop() {
        t.wait()
    }
    print(total.lock())
}
```

```
grass 2
11
4
```

- `shared T` never changes. `shared mut T` changes through any of its handles.
- `weak` handles do not keep an object alive; use them for links back to a parent.
- `shared mut` stays on one thread. A `Mutex<T>` or a `Channel<T>` carries data between
  threads.

> **`shared mut` and views.** The compiler checks views one handle at a time, so it cannot
> see an object changed through one handle while a view made through another is still in
> use. The program checks that as it runs and stops with the file and line, in release
> builds too (SPEC.md section 15). A release build leaves out the checks the compiler can
> show are not needed, so most programs pay nothing for them.

### 10. Closures, generics and interfaces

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

// One compiled copy per type it is used with.
fn describe<T: Shape>(shape: T): String {
    return "{shape.name()} with area {shape.area():.2}"
}

// One copy; each call goes through a method table.
fn total_area(shapes: [Box<any Shape>]): f64 {
    var total = 0.0
    for shape in shapes {
        total += shape.area()
    }
    return total
}

// A view into the caller's list: `&T`.
fn largest<T: Ord>(items: [T]): &T {
    var best = 0
    for i in 1..items.len {
        if items[i] > items[best] {
            best = i
        }
    }
    return items[best]
}

fn apply_twice(value: i64, f: fn(i64): i64): i64 {
    return f(f(value))
}

fn make_adder(amount: i64): fn(i64): i64 {
    return (x) => x + amount
}

fn main() {
    print(describe(Circle { radius: 1.0 }))
    const shapes: List<Box<any Shape>> = [Box.new(Circle { radius: 1.0 }), Box.new(Square { side: 2.0 })]
    print("{total_area(shapes):.2}")
    print(largest([3, 9, 4]))
    print(apply_twice(3, (x) => x * x))
    const add_five = make_adder(5)
    print(add_five(10))
}
```

```
circle with area 3.14
7.14
9
81
15
```

- Closures are `(x) => expr` or `(x) => { ... }`. A closure passed to a function is
  borrowed and costs nothing; one that is returned or stored owns copies of what it uses,
  and never changes them. State kept between calls goes in a `shared mut` value the
  closure captures, or in a struct with a `mut self` method.
- A closure as the last argument can be written as a block after the call:
  `repeat(3) { total += 2 }`.
- `<T: Ord>` limits a type parameter to types with an interface. `Eq`, `Ord` and `Hash`
  come for free on types whose parts have them.
- `any Shape` is the only dynamic dispatch, and it is always written out.

### 11. Async and threads

```uni
import time

async fn ticker(own name: String, times: i64, gap: i64) {
    for i in 0..times {
        await time.sleep(gap)           // other tasks run while this one waits
        print("{name} tick {i}")
    }
}

fn fib(n: i64): i64 {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

async fn main() {
    const fast = ticker("fast", 3, 30)  // calling an async fn starts a task
    const slow = ticker("slow", 2, 75)
    await fast
    await slow

    const work = spawn(() => fib(30))   // runs on a worker thread
    print("fib(30) = {await work}")
}
```

```
fast tick 0
fast tick 1
slow tick 0
fast tick 2
slow tick 1
fib(30) = 832040
```

- Async functions run on one event loop on the main thread, taking turns at each `await`.
  `spawn` runs a closure on a pool of worker threads, one per core. Async functions do not
  run there: inside `spawn`, call the `_blocking` versions.
- A function that may wait on I/O is `@blocking`, and so is any function that calls one
  (the compiler offers that fix). An async function may not block: hand such work to
  `spawn`. The network modules have an async version of each operation and a `_blocking`
  one.
- Dropping a task that was never awaited cancels it.
- Tasks and threads share data through handles any of them may copy: `Mutex` and `RwLock`
  for values, `Atomic` for counters and flags, `Channel` for queues. `select` waits for
  whichever of several tasks finishes first, such as a receive and a timer:
  `select { const job = await jobs.receive() => run(job), await time.sleep(1000) => idle() }`
  ([built-in types](../std/builtins.md#tasks-locks-atomics-and-channels)).

### 12. Tests

```uni
fn clamp(x: i64, lo: i64, hi: i64): i64 {
    if x < lo {
        return lo
    }
    if x > hi {
        return hi
    }
    return x
}

fn main() {
    print(clamp(42, 0, 10))
}

test "clamp keeps values in range" {
    assert clamp(5, 0, 10) == 5
    assert clamp(42, 0, 10) == 10
    assert clamp(-1, 0, 10) == 0
}

test "parsing can fail" {
    const n = i64.parse("12")?          // an error fails the test
    assert n == 12
}
```

```
$ uni test clamp.uni
ok      clamp keeps values in range
ok      parsing can fail
2 passed, 0 failed
```

Tests sit next to the code they test, in any file. `uni test --filter clamp` runs only the
tests whose names contain `clamp`.

Each test runs in a process of its own, several at a time, and the results come in the
order the tests are written. A test that must not run beside others is `@serial`; one that
may hang gets `@timeout(5)`, or every test a limit with `--timeout 5`. One that mostly sleeps
is `@skip_waits`: its sleeps end at once and its clock goes ahead by as much, as long as it uses
no other program, thread or socket. One that needs what may not be there calls
`testing.skip("why")` ([`testing`](../std/testing.md)), and one above which you write
`@target(macos)` is for a Mac: both are shown as skipped, not as passed. While you work, `uni test --changed` leaves out the tests
whose code, all they can reach, has passed before. `--format junit` is
for CI, `--coverage` shows which lines the tests ran, and `--list` and `--fail-fast` do
what they say.

Documentation comments start with `///` above a declaration, or `//!` at the top of a
file. They are Markdown, `uni doc` makes web pages of them, editors show them on hover,
and their `uni` code blocks run as tests:

```uni
/// Keeps `x` between `lo` and `hi`.
///
/// ```uni
/// assert clamp.clamp(42, 0, 10) == 10
/// ```
pub fn clamp(x: i64, lo: i64, hi: i64): i64 {
    return if x < lo { lo } else if x > hi { hi } else { x }
}
```

A function marked `@bench` is a benchmark: `uni bench` builds the file with `--release`,
calls it many times and prints the median time per call. Pass what it works on through
`bench.keep(...)` (with `@experimental import bench`: the module is still experimental) so the optimizer cannot work it out in advance or
leave it out.

### 13. C

```uni
import c "string.h"

extern fn abs(x: i32): i32

fn main() {
    const text = "hello".to_c()
    unsafe {
        print(c.strlen(text.ptr))
        print(abs(-4))
    }
}
```

`import c` reads a header's declarations through clang, so it needs clang installed. Calls
to C are made exactly as written, and need `unsafe`. Raw pointers, `alloc` and `free` are
there too, inside `unsafe` (SPEC.md section 14).

C can call Uni back. A function's name where C wants a function pointer (an `extern fn`
type) is one, and `@export` gives a function a C symbol that C code calls by name. C structs
pass by value, and `extern struct` declares one whose header Uni cannot read:

```uni
import c "stdlib.h"

fn ascending(a: *void, b: *void): i32 {
    unsafe {
        return ((a as *i64).* - (b as *i64).*) as i32
    }
}

@export("app_version")
fn version(): i32 {
    return 3
}

fn main() {
    unsafe {
        const p = alloc<i64>(3)
        defer free(p)
        p[0] = 30
        p[1] = 10
        p[2] = 20
        c.qsort(p, 3, 8, ascending)
        print("{p[0]} {p[1]} {p[2]}")
        const half = c.div(7, 2)
        print(half)
    }
}
```

A callback's data travels as the `*void` user-data argument C APIs have; a closure that
captures variables cannot be a C function pointer. SPEC.md section 14 shows the pattern,
and what a callback may do on a thread that C started.

C and C++ sources of your own go in `uni.toml`, under `[native]`, and are compiled and linked
with the program: [C and C++ in a package](native-code.md).

## Where next

- [The standard library](../std/README.md): files, processes, time, JSON, HTTP and the rest.
- [examples/](../../examples/README.md): programs that show each part of the language, up
  to an HTTP service and two terminal apps.
- [SPEC.md](../../SPEC.md): the language in full, with the cost of every construct.
- [Building and shipping](building.md): sanitizers, static executables, other machines,
  reproducible builds; and [profiling](profiling.md) with perf and callgrind.
- [Live reload](../live-reload.md) and [editor tools](../editor-tools.md).
- [CONTRIBUTING.md](../../CONTRIBUTING.md), if you want to help.
