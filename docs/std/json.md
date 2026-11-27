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
        Number(n) => print("a number: {n}")
        _ => print("something else")
    }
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
a number: 36.0
invalid JSON at byte 5: expected `,` or `]`
```

In a Uni string, `\{` and `\}` are literal braces, since `{` starts interpolation. JSON
usually comes from a file or a request instead: `json.parse(fs.read_text(path)?)`.

## `Value`

```uni
pub enum Value {
    Null
    Bool(value: bool)
    Number(value: f64)
    Text(value: String)
    Array(items: List<Value>)
    Object(fields: Map<String, Value>)
}
```

A `match` on a value uses these variants directly. The methods:

| Method | Gives |
|---|---|
| `v.get(key: str): Value` | A copy of an object's field; `Null` when there is none or `v` is not an object, so lookups chain |
| `v.at(index: i64): Value` | A copy of an array's element; `Null` when there is none |
| `v.has(key: str): bool` | Whether an object has the field |
| `v.as_text(): String?` | The text of a `Text` value |
| `v.as_number(): f64?` | The number of a `Number` value |
| `v.as_int(): i64?` | A number with no fraction, as an integer |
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
| `json.text(s: str)`, `json.number(n: f64)`, `json.int(n: i64)`, `json.boolean(b: bool)` | A value of each kind |

## Errors

`json.parse` fails with `invalid JSON at byte N: <what was expected>`, where `N` is the
offset where reading stopped. Lookups never fail: a missing field is `Null`, and `as_text`
and the like give `None` for the wrong kind. Nothing here blocks.
