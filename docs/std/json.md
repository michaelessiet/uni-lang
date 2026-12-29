# `json`

JSON text (RFC 8259) to values and back. Written in Uni
([`compiler/std/json.uni`](../../compiler/std/json.uni)). Objects keep the order of their
keys.

```uni
import json

fn main(): Result<void> {
    const v = json.parse("\{\"user\": \{\"name\": \"Ada\", \"langs\": [\"en\", \"fr\"]\}, \"age\": 36\}")?
    print(v.get("user").get("name").as_text() ?? "?")
    print(v.get("user").get("langs").at(1))
    print("{v.get("age").as_int() ?? 0} {v.has("age")} {v.get("missing").is_null()} {v.get("user").len()}")

    var out = json.object()
    out.set("ok", json.boolean(true))
    out.set("count", json.int(3))
    var tags = json.array()
    tags.push(json.text("a"))
    tags.push(json.number(1.5))
    out.set("tags", tags)
    print(out)
    print(out.pretty())

    match v.get("age") {
        Int(n) => print("a whole number: {n}")
        Number(n) => print("a number: {n}")
        _ => print("something else")
    }
    var sum = 0
    for id in json.parse("[9007199254740993, 1, 2]")?.items() {
        sum += id.as_int() ?? 0
    }
    print(sum)
    match json.parse("[1, 2") {
        Ok(_) => print("unexpected")
        Err(e) => print(e.message)
    }
}
```

```
Ada
"fr"
36 true true 2
{"ok":true,"count":3,"tags":["a",1.5]}
{
  "ok": true,
  "count": 3,
  "tags": [
    "a",
    1.5
  ]
}
a whole number: 36
9007199254740996
invalid JSON at byte 5: expected `,` or `]`
```

In a Uni string, `\{` and `\}` are literal braces, since `{` starts interpolation. JSON
usually comes from a file or a request instead: `json.parse(fs.read_text(path)?)`.

## `Value`

```uni
pub enum Value {
    Null
    Bool(value: bool)
    Int(value: i64)
    Number(value: f64)
    Text(value: String)
    Array(items: List<Value>)
    Object(fields: Map<String, Value>)
}
```

A `match` on a value uses these variants directly. A number written without a fraction or an
exponent that fits in an `i64`, as `42` or a 64-bit id such as `9007199254740993`, is read
as an `Int` and kept exactly; every other number (`1.5`, `1e3`, or an integer too large for
an `i64`) is a `Number`. `json.int(n)` makes an `Int`, and an `Int` is written back as the
same digits. A whole `Number` inside the range of `i64` is written without a fraction or an
exponent too: `json.number(1e15)` writes `1000000000000000`. NaN and the infinities are
written as `null`.

`get` and `at` give a copy of the field or element, so that lookups chain. The copy is of
everything in it, so in a large value each step of `v.get("users").at(0).get("name")` copies
more than the next one needs, and a loop that calls `v.get("items").at(i)` for each element
copies the whole array each time. Two ways around it:

- To go through an array, use `items`, `items_of` or `items_at`, which give the elements as a
  slice without copying.
- To read something deep in a value, use a path: keys and array indexes with dots between
  them. `get_path` copies only the value it finds, and `text_at` and `items_at` copy nothing.
  A key with a dot in it needs `get`.

```uni
import json

fn main(): Result<void> {
    // One event of a chat model's streamed answer.
    const e = json.parse("\{\"choices\": [\{\"delta\": \{\"content\": \"Hi\", \"tools\": [1, 2]\}\}], \"usage\": \{\"total\": 12\}\}")?
    print(e.text_at("choices.0.delta.content") ?? "")
    print(e.get_path("usage.total").as_int() ?? 0)
    for t in e.items_at("choices.0.delta.tools") {
        print(t)
    }
    print(e.get_path("choices.1.delta").is_null())
}
```

```
Hi
12
1
2
true
```

The methods:

| Method | Gives |
|---|---|
| `v.get(key: str): Value` | A copy of an object's field; `Null` when there is none or `v` is not an object, so lookups chain |
| `v.at(index: i64): Value` | A copy of an array's element; `Null` when there is none |
| `v.items(): [Value]` | The elements of an array, without copying them; empty for other values |
| `v.items_of(key: str): [Value]` | The elements of the array in an object's field `key`, without copying them; empty when there is none |
| `v.get_path(path: str): Value` | A copy of the value at a path such as `"users.0.name"`, and of nothing on the way to it; `Null` when there is none |
| `v.text_at(path: str): str?` | The text of the string at a path, without copying it; `None` when there is no string there |
| `v.items_at(path: str): [Value]` | The elements of the array at a path, without copying them; empty when there is none |
| `v.has(key: str): bool` | Whether an object has the field |
| `v.as_text(): String?` | The text of a `Text` value |
| `v.as_number(): f64?` | The number of an `Int` or `Number`, as a float; an `Int` past 2^53 is rounded |
| `v.as_int(): i64?` | An `Int`, exactly, or a `Number` with no fraction no larger than 2^53; `None` for any other, never a rounded value |
| `v.as_bool(): bool?` | The value of a `Bool` |
| `v.is_null(): bool` | |
| `v.len(): i64` | The number of elements or fields; 0 for other values |
| `v.set(key: str, own value: Value)` | Sets a field of an object; other values are left alone |
| `v.push(own value: Value)` | Adds an element to an array; other values are left alone |
| `v.to_json(): String` | Compact JSON text. `print(v)` shows this |
| `v.pretty(): String` | JSON text indented by two spaces |

## Functions

| Function | Gives |
|---|---|
| `json.parse(text: str): Result<Value>` | The value the text holds |
| `json.object()`, `json.array()` | An empty object or array |
| `json.text(s: str)`, `json.number(n: f64)`, `json.int(n: i64)`, `json.boolean(b: bool)` | A value of each kind; `json.int` makes an `Int`, kept exactly |

## Errors

`json.parse` fails with `invalid JSON at byte N: <what was expected>`, where `N` is the
offset where reading stopped. Lookups never fail: a missing field is `Null`, and `as_text`
and the like give `None` for the wrong kind. Nothing here blocks.
