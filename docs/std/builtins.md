# Built-in types

These need no import. The prelude also holds `print`, `eprint`, `error`, `panic`, `Some`,
`None`, `Ok`, `Err`, `Box`, `ref_count`, `same` and `size_of`. SPEC.md section 13 is the
reference this page follows.

```uni
fn main(): Result<void> {
    const t = "  Hello, World  ".trim()
    print("{t.len} {t.starts_with("Hell")} {t.find("World") ?? -1} {t.to_upper()}")
    print(["a", "b", "c"].join(", "))
    print(i64.parse("42")? + 1)

    var items: List<i64> = [3, 1, 2]
    items.sort()
    items.retain((x) => x != 2)
    print("{items} {items.first() ?? 0}")

    var counts = Map<String, i64>.new()
    for word in "a b a".split(" ") {
        counts.get_or_insert(word, 0) += 1
    }
    print("{counts} {counts.get("a") ?? 0} {counts.contains("z")}")
}
```

```
12 true 7 HELLO, WORLD
a, b, c
43
[1, 3] 1
{"a": 2, "b": 1} 2 false
```

## Printing

`print(value)` writes any value and a newline to standard output; `eprint` writes to
standard error. Numbers print as `42` and `5.0`, text as itself (quoted inside other
values), lists as `[1, 2]`, maps as `{"a": 1}`, sets as `{1, 2}`, optionals as `Some(3)` or
`None`, structs as `Point { x: 3.0, y: 4.0 }` and enums as `Circle(1.0)`.

A type that implements `Display` (`fn display(self): String`) prints that way everywhere,
including inside lists and interpolation.

Interpolation takes a format after a colon: `{x:.2}` (two decimals), `{n:5}` or `{n:>5}`
(right-aligned in 5), `{s:<8}` (left-aligned), `{n:03}` (zero-padded), `{n:x}` (hex).

## `str` and `String`

`str` is a view of UTF-8 text; `String` owns its text and can grow. Every `str` method works
on a `String`. Lengths and offsets are in bytes, and `text[i]` is the byte at `i`. An index
or slice out of bounds stops the program in every build; `get_unchecked(i)` and
`get_unchecked(a..b)` are the forms a release build does not check (see lists, below).

| Method | Gives |
|---|---|
| `len` | The length in bytes (a field, without parentheses) |
| `is_empty()` | Whether it has no bytes |
| `text[a..b]` | A view of bytes `a` up to `b` |
| `trim()` | A view without spaces, tabs and line breaks at either end |
| `starts_with(s)`, `ends_with(s)`, `contains(s)`, `contains_char(c)` | `bool` |
| `find(s)`, `rfind(s)` | The byte offset of the first match, or of the last, as `i64?` |
| `strip_prefix(s)`, `strip_suffix(s)` | A view of the rest, as `str?`: `None` if the text doesn't start, or end, with `s` |
| `split_once(sep)` | Views of what is before and after the first `sep`, as `(str, str)?` |
| `split(sep)` | An iterator of the pieces between separators, empty ones included; an empty `sep` stops the program |
| `lines()` | An iterator of lines without `\n` or `\r\n`; no last empty line |
| `chars()` | An iterator of `char`, decoded from UTF-8 |
| `bytes()` | An iterator of `u8` |
| `take_chars(n)` | A view of the first `n` characters, or of the whole text if it has no more |
| `shorten(n)` | A new `String` of at most `n` characters: the text, or its beginning and `…` |
| `is_char_boundary(i)` | Whether a character begins at byte `i`, or the text ends there |
| `floor_char_boundary(i)`, `ceil_char_boundary(i)` | The nearest such offset at or before `i`, and at or after it, within the text |
| `to_upper()`, `to_lower()` | A new `String` |
| `replace(from, to)`, `repeat(n)` | A new `String` |
| `copy()` | An owned `String` with the same text |
| `to_c()` | A NUL-terminated copy for C, with `.ptr` |

A slice takes any byte offsets, and one inside a character cuts it in two, which leaves text that
is not UTF-8. The offsets that `find`, `rfind` and `len` give are never inside one; for a number of
your own, `text[0..text.floor_char_boundary(80)]` is at most 80 bytes of whole characters. A
character here is a `char`, one code point. What a reader takes for one may be several (an accent
of its own, an emoji with a skin tone): [`unicode`](unicode.md) finds those.

```uni
fn main() {
    const (name, value) = "accept: text/html".split_once(":") ?? ("", "")
    print("[{name}] [{value.trim()}]")
    print("{"v1.2".strip_prefix("v") ?? "no version"} {"notes.txt".strip_suffix(".md")}")
    const path = "/tmp/notes.txt"
    print(path[(path.rfind("/") ?? -1) + 1..path.len])
    print("The first words of a long message".shorten(16))
}
```

```
[accept] [text/html]
1.2 None
notes.txt
The first words…
```

`String` adds:

| | |
|---|---|
| `String.new()` | An empty string |
| `push(text)`, `push_char(c)` | Appends |
| `clear()` | Empties it, keeping its memory |
| `String.from_utf8(bytes)` | `Result<String>`; an error if the bytes are not UTF-8 |
| `String.from_utf8_lossy(bytes)` | A `String`, with U+FFFD where the bytes are not UTF-8 |

A list, array or slice of text has `join(sep)`. Text is built with interpolation, never
with `+`.

## Numbers

`T.parse(text)` for any integer or float type `T` gives a `Result<T>`; the error is
`invalid integer: "<text>"` or `invalid number: "<text>"`. A float is written in decimal
with a point (`-1.5e3`), whatever the C library's locale; one too large for the type
(`1e999`) is an error, not infinity. Floats print with a point too. `as` converts between
numeric types and between integers and `char`. `+%`, `-%` and `*%` wrap on overflow; the
plain operators treat overflow as a bug, caught in debug builds.

## `List<T>`, arrays and slices

`List<T>` is owned and growable; `[T; N]` is a fixed array stored inline; `[T]` is a view
of consecutive elements, the form a function takes to accept either.

| | |
|---|---|
| `List<T>.new()`, `List<T>.with_capacity(n)` | An empty list |
| `List<T>.filled(value, count)` | `count` copies of `value` |
| `len`, `list[i]` | The length (a field) and an element; out of bounds stops the program, in every build |
| `list[a..b]`, `list[a..=b]` | A view of the elements from `a` up to `b`; out of bounds stops the program |
| `get_unchecked(i)`, `get_unchecked(a..b)` | The same element or view, which a release build does not check; needs `unsafe` (below) |
| `push(x)`, `pop()` | Add at the end; take from the end as `T?` |
| `insert(i, x)`, `remove(i)` | Put in at `i`; take out the element at `i` |
| `swap(i, j)`, `reverse()` | Reorder in place |
| `sort()`, `sort_by(less)` | Sort in place, keeping equal elements in order; `less(a, b)` is `true` when `a` goes first |
| `retain(keep)` | Remove every element for which `keep` is `false` |
| `truncate(n)` | Remove the elements after the first `n` |
| `contains(x)` | `bool` |
| `index_of(x)` | The place of the first element equal to `x`, as `i64?` |
| `first()`, `last()` | An optional view of an element |
| `extend(items)` | Push copies of another list's elements |
| `clear()` | Remove everything |
| `iter()` | Start an iterator chain |

A fixed array also has `sort`, `sort_by`, `reverse` and `swap`, and arrays and slices have
`contains`, `index_of`, `first` and `last`. A list of `String` is searched with a `str`:
`names.contains("ana")` allocates nothing. Elements cannot be moved out by indexing; use `pop`,
`remove` or `swap`.

Indexing and slicing are checked in every build, and so are the positions given to `insert`,
`remove` and `swap`. In a release build a `for i in a..b` loop that indexes a list, array or
slice by `i` tests its range once, before the loop, so the loop has no checks when the range
is in bounds. Where a check still shows up in a profile, `get_unchecked` leaves it out of a
release build. It needs `unsafe`, because an index out of bounds is then undefined, as in C;
a debug build and `uni test` still check it, so tests catch the mistake.

```uni
fn scale(mut xs: List<f64>, order: [i64], k: f64) {
    for i in order {
        unsafe {
            xs.get_unchecked(i) *= k     // read, assign, `+=`, as `xs[i]`
        }
    }
}
```

## `Map<K, V>` and `Set<T>`

Both keep insertion order, for iteration and printing. Lookups take the borrowed form of
the key, so a `Map<String, V>` is queried with a `str` and nothing is allocated. Keys need
`==` and a hash: integers, `bool`, `char`, text, and lists, tuples, optionals, structs and
enums of them. Floats cannot be keys.

| Map | |
|---|---|
| `Map<K, V>.new()`, `Map<String, i64> { "a": 1 }` | An empty map, or a literal |
| `map[key] = value` | Insert or replace |
| `map[key]` | The value; stops the program if the key is missing, in every build |
| `get(key)` | An optional view of the value (a copy for plain values) |
| `get_or_insert(key, default)` | The value's slot, inserting `default` first if missing: `counts.get_or_insert(w, 0) += 1` |
| `remove(key)` | The removed value, as an optional |
| `contains(key)`, `clear()`, `len` | |
| `keys()`, `values()`, `entries()` | Iterators; `entries` gives `(key, value)` tuples |
| `for key, value in map` | Every entry, in order |

| Set | |
|---|---|
| `Set<T>.new()`, `Set<i64> { 1, 2 }` | An empty set, or a literal |
| `insert(x)` | Whether `x` was new |
| `remove(x)` | Whether it was there |
| `contains(x)`, `clear()`, `len`, `iter()` | |

## Iterator chains

`iter()` on a list, array or slice, `split`, `lines`, `chars` and `bytes` on text, and
`keys`, `values` and `entries` on a map start a chain, which ends with a method that gives a
value or is looped over with `for`. A chain compiles to one loop with no allocation of its own.

| Step | |
|---|---|
| `map(f)` | Each value passed through `f` |
| `filter(f)` | Only the values for which `f` is `true` |
| `enumerate()` | `(position, value)` tuples |
| `take(n)`, `skip(n)` | The first `n` values; the ones after them |

| End | |
|---|---|
| `to_list()` | A list. Values that belong to what is iterated are copied, so `map.keys().to_list()` is a `List<String>` |
| `find(f)` | The first value for which `f` is `true`, as an optional |
| `position(f)` | How many values come before that one, as `i64?` |
| `first()`, `last()` | The first and the last value, as optionals |
| `any(f)`, `all(f)` | `bool` |
| `sum()`, `count()` | |

`find`, `position`, `first`, `any` and `all` stop as soon as they can tell, and `take` once it
has had its values, so the steps don't run for the rest. What `find`, `first` and `last` give of
a list of owned values is a view of the element where it is, as `list.first()` gives; `.copy()`
keeps one. A value that a `map` made is yours.

```uni
fn main() {
    const path = "docs/std/builtins.md"
    print(path.split("/").last() ?? "")
    const names: List<String> = ["ana", "ben", "cy"]
    print(names.iter().find((n) => n.starts_with("b")) ?? "nobody")
    print(names.iter().position((n) => n.len == 2))
    for line in "one\ntwo\nthree".lines().skip(1).take(1) {
        print(line)
    }
}
```

```
builtins.md
ben
Some(2)
two
```

## Optionals: `T?`

| | |
|---|---|
| `Some(x)`, `None` | The two cases |
| `opt ?? fallback` | The value, or `fallback` |
| `if const x = opt { }`, `while const x = opt { }` | Run while there is a value |
| `opt?.field`, `opt?.method()` | `None` if `opt` is `None`, else the rest of the chain |
| `opt?` | In a function returning an optional: return `None` early |
| `opt!` | The value; `None` stops a debug build |
| `opt == None`, `opt != None` | Whether it is empty |
| `match opt { Some(x) => ..., None => ... }` | Both cases |

## `Result<T>` and `Result<T, E>`

`Result<T>` is `Result<T, Error>`, where `Error` is a struct with a `message: String`;
`error("...")` makes one. `Result<T, E>` uses your own error type. What the system said went wrong is worded
the same on every system, so a test of a message holds on all of them.

| | |
|---|---|
| `Ok(x)`, `Err(e)` | The two cases; a plain value or an error converts by itself |
| `r?` | The value, or return the error from this function |
| `r ?? fallback` | The value, or `fallback` on an error; on `Result<void>` it runs `fallback` |
| `r.is_ok()`, `r.is_error()` | `bool` |
| `r.ok()`, `r.err()` | One side as an optional (a copy) |
| `match r { Ok(x) => ..., Err(e) => ... }` | Both cases |

A `Result` cannot be silently dropped: `_ = f()` discards one on purpose. A `main` that
returns `Result<void>` prints `error: <message>` and exits with status 1 when it fails.

## `Box<T>`, `shared T` and `weak T`

| | |
|---|---|
| `Box.new(value)` | Moves a value to the heap; needed for recursive types and `Box<any I>` |
| `b.copy()` | A new box holding a copy of the value; where a `T` is wanted (`const p: Point = b.copy()`, an argument) just the value is copied |
| `shared value`, `shared mut value` | A reference-counted handle; `shared` data never changes, `shared mut` data changes through any handle |
| `weak handle` | A handle that does not keep the object alive; `w.get()` gives `shared T?` |
| `ref_count(h)`, `same(a, b)` | The count; whether two handles point at one object |

In a plain `--release` build, changing a `shared mut` object while a view of it is in use
is not checked. See [the guide](../guide/getting-started.md#9-shared-data).

## Tasks, locks, atomics and channels

| | |
|---|---|
| `await task` | Its value, in async code |
| `task.wait()` | Its value, blocking the thread; for tasks from `spawn` outside async code |
| `task.is_done()`, `task.cancel()`, `task.detach()` | Dropping a task that was never awaited cancels it |
| `spawn(() => work())` | Runs a closure on a worker thread, as a `Task<T>` |
| `Mutex.new(value)` | A handle any thread may copy; `m.lock()` gives the value as a place for the rest of the statement: `hits.lock() += 1` |
| `Channel<T>.new()` | A queue between tasks and threads |
| `ch.send(value)`, `ch.close()` | Add a value; no more values |
| `ch.receive()` | `Task<T?>`, in async code; `None` once closed and empty |
| `ch.receive_blocking()`, `ch.try_receive()` | Wait on this thread; take a value only if one is waiting |
| `ch.receive_timeout(ms)` | `Task<Result<T?>>`: as `receive()`, but an error ending in `timed out` after `ms` milliseconds with no value |
| `ch.receive_timeout_blocking(ms)` | The same, waiting on this thread |
| `ch.is_closed()` | Whether `close()` was called; values may still be waiting |
| `select { ... }` | Waits for the first of several tasks (or, on a thread, channels and a time limit) and runs its arm |
| `RwLock.new(value)` | Like a mutex, but `l.read()` lets many threads read at once, and `l.write()` lets one change it |
| `Atomic.new(value)` | An integer or `bool` that threads change without a lock: `load`, `store`, `swap`, `compare_exchange`, `fetch_add`, `fetch_sub`, `fetch_max`, `fetch_min` |

All of these handles may be copied into any task or thread, and every copy refers to the same
object. SPEC.md section 21 is the reference.

### `select`

In an async function each arm awaits a task: a receive, a timer, an async call. Every task
starts; the first to finish runs its arm, and the others are cancelled first. When several have
finished, the first written wins. A receive that loses gives back any value it got, so nothing
taken from a channel is lost.

```uni
import time

async fn slow_answer(): i64 {
    await time.sleep(1000)
    return 42
}

async fn main() {
    const jobs = Channel<String>.new()
    const quit = Channel<bool>.new()
    jobs.send("resize photo")
    quit.send(true)
    var running = true
    while running {
        select {
            const job = await jobs.receive() => print("job: {job ?? "none"}")
            await quit.receive() => running = false
            await time.sleep(1000) => print("idle")
        }
    }
    // A call raced against a time limit: the call is cancelled when time is up.
    select {
        const answer = await slow_answer() => print(answer)
        await time.sleep(10) => print("no answer in time")
    }
    // One receive with a time limit.
    match await jobs.receive_timeout(10) {
        Ok(job) => print("job: {job ?? "closed"}")
        Err(e) => print(e.message)
    }
}
```

```
job: resize photo
no answer in time
no value came through the channel within 10 ms: timed out
```

On a thread (a spawned closure, a `@blocking` function, a `main` that is not async) the arms
receive with `receive_blocking()`, and one arm may wait `time.sleep_blocking(ms)` as a time
limit. Only the arm that wins takes a value:

```uni
import time

fn main() {
    const jobs = Channel<i64>.new()
    const worker = spawn(() => {
        var total = 0
        while true {
            select {
                const n = jobs.receive_blocking() => total += n ?? return total
                time.sleep_blocking(5000) => return total
            }
        }
        return total
    })
    for n in 1..=10 {
        jobs.send(n)
    }
    jobs.close()
    print(worker.wait())
}
```

```
55
```

### `RwLock<T>`

For data that is read far more often than it changes, such as settings or a routing table.
Like `m.lock()`, `l.read()` and `l.write()` give the value as a place until the end of the
statement, so nothing can keep a view into it. A writer that waits keeps new readers out, so a
stream of readers cannot starve it, and the readers that waited meanwhile go before the next
writer.

```uni
struct Settings {
    greeting: String
    version: i64 = 1
}

fn greet(s: Settings, name: str): String {
    return "{s.greeting}, {name} (settings v{s.version})"
}

fn main() {
    const settings = RwLock.new(Settings { greeting: "hello" })
    var readers: List<Task<String>> = []
    for name in ["ada", "grace"] {
        const s = settings
        const n = name.copy()
        readers.push(spawn(() => greet(s.read(), n)))
    }
    while const r = readers.pop() {
        r.wait()
    }
    settings.write().greeting = "hi".copy()
    settings.write().version += 1
    print(greet(settings.read(), "linus"))
}
```

```
hi, linus (settings v2)
```

### `Atomic<T>`

For counters, flags and highest-so-far values shared by threads, without a lock. `T` is an
integer type or `bool`. Every operation is sequentially consistent, so there is no memory
ordering to choose; `fetch_add` and the others give the value from before the change, and
overflow as `+` and `-` do.

```uni
fn main() {
    const requests = Atomic.new(0)
    const largest = Atomic.new(0)
    const stopping = Atomic.new(false)
    var threads: List<Task<void>> = []
    for t in 0..4 {
        const r = requests
        const l = largest
        threads.push(spawn(() => {
            for n in 0..1000 {
                _ = r.fetch_add(1)
                _ = l.fetch_max(t * 1000 + n)
            }
        }))
    }
    while const t = threads.pop() {
        t.wait()
    }
    print("{requests.load()} requests, largest {largest.load()}")
    print(stopping.compare_exchange(false, true))
    print(stopping.compare_exchange(false, true))
}
```

```
4000 requests, largest 3999
true
false
```

There is no lazily initialised global: Uni has no mutable globals. A value made once, on first
use, lives in a `Mutex<T?>` with the rest of the shared state, and a function that takes the
locked place as `mut` fills it in; the mutex is held while it runs, so callers on other threads
wait, and it runs once
([docs/proposals/lazy-const.md](../proposals/lazy-const.md)):

```uni
fn load_config(): String {
    print("loading")
    return "port=8080"
}

fn ensure(mut slot: String?) {
    if slot == None {
        slot = Some(load_config())
    }
}

fn main() {
    const config = Mutex<String?>.new(None)
    for _ in 0..3 {
        ensure(mut config.lock())
        print(config.lock() ?? "")
    }
}
```

```
loading
port=8080
port=8080
port=8080
```
