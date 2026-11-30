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
on a `String`. Lengths and offsets are in bytes, and `text[i]` is the byte at `i`.

| Method | Gives |
|---|---|
| `len` | The length in bytes (a field, without parentheses) |
| `is_empty()` | Whether it has no bytes |
| `text[a..b]` | A view of bytes `a` up to `b` |
| `trim()` | A view without spaces, tabs and line breaks at either end |
| `starts_with(s)`, `ends_with(s)`, `contains(s)`, `contains_char(c)` | `bool` |
| `find(s)` | The byte offset of the first match, as `i64?` |
| `split(sep)` | An iterator of the pieces between separators, empty ones included; an empty `sep` stops the program |
| `lines()` | An iterator of lines without `\n` or `\r\n`; no last empty line |
| `chars()` | An iterator of `char`, decoded from UTF-8 |
| `bytes()` | An iterator of `u8` |
| `to_upper()`, `to_lower()` | A new `String` |
| `replace(from, to)`, `repeat(n)` | A new `String` |
| `copy()` | An owned `String` with the same text |
| `to_c()` | A NUL-terminated copy for C, with `.ptr` |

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
`invalid integer: "<text>"` or `invalid number: "<text>"`. `as` converts between numeric
types and between integers and `char`. `+%`, `-%` and `*%` wrap on overflow; the plain
operators treat overflow as a bug, caught in debug builds.

## `List<T>`, arrays and slices

`List<T>` is owned and growable; `[T; N]` is a fixed array stored inline; `[T]` is a view
of consecutive elements, the form a function takes to accept either.

| | |
|---|---|
| `List<T>.new()`, `List<T>.with_capacity(n)` | An empty list |
| `List<T>.filled(value, count)` | `count` copies of `value` |
| `len`, `list[i]` | The length (a field) and an element; out of bounds stops a debug build |
| `push(x)`, `pop()` | Add at the end; take from the end as `T?` |
| `insert(i, x)`, `remove(i)` | Put in at `i`; take out the element at `i` |
| `swap(i, j)`, `reverse()` | Reorder in place |
| `sort()`, `sort_by(less)` | Sort in place, keeping equal elements in order; `less(a, b)` is `true` when `a` goes first |
| `retain(keep)` | Remove every element for which `keep` is `false` |
| `contains(x)` | `bool` |
| `first()`, `last()` | An optional view of an element |
| `extend(items)` | Push copies of another list's elements |
| `clear()` | Remove everything |
| `iter()` | Start an iterator chain |

A fixed array also has `contains`, `sort`, `sort_by`, `reverse` and `swap`, and arrays and
slices have `first` and `last`. Elements cannot be moved out by indexing; use `pop`,
`remove` or `swap`.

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
`keys`, `values` and `entries` on a map start a chain. The steps are `map(f)`, `filter(f)`
and `enumerate()`, and a chain ends with `to_list()`, `sum()`, `count()`, `any(f)` or
`all(f)`, or is looped over with `for`. A chain compiles to one loop with no allocation of
its own. `to_list()` copies values that belong to what is iterated, so
`map.keys().to_list()` is a `List<String>`.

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
`error("...")` makes one. `Result<T, E>` uses your own error type.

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

## `Task<T>`, `Mutex<T>` and `Channel<T>`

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
