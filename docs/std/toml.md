# `toml`

TOML 1.0, the configuration format of `uni.toml`, Cargo and many others: reading a document
into values, and writing values back. Written in Uni
([`compiler/std/toml.uni`](../../compiler/std/toml.uni)).

```uni
import toml

fn main(): Result<void> {
    const doc = toml.parse("""
        title = "notes"

        [server]
        host = "0.0.0.0"
        port = 8080
        started = 2024-03-09T14:05:00Z
        timeouts = \{ read = 5.0, write = 10.0 \}

        [[users]]
        name = "ada"
        admin = true

        [[users]]
        name = "grace"
        """)?
    print(doc.get("title")?.as_text())
    print(doc.get_path("server.port")?.as_int())
    print(doc.get_path("server.timeouts.write")?.as_float())
    print(doc.get_path("server.started")!.to_date()?.year)
    for u in doc.get("users")?.as_array() ?? [] {
        print("{u.get("name")?.as_text()} {u.get("admin")?.as_bool() ?? false}")
    }
    print(doc.get("server")!.keys())
    print(doc.get("server")!.get("timeouts"))
}
```

```
Some("notes")
Some(8080)
Some(10.0)
2024
Some("ada") true
Some("grace") false
["host", "port", "started", "timeouts"]
Some({ read = 5.0, write = 10.0 })
```

## Functions

| Function | Gives |
|---|---|
| `toml.parse(text): Result<Value>` | The document, as a `Table` |
| `toml.encode(v): Result<String>` | A table written as a document: plain keys, then `[tables]`, then `[[arrays of tables]]` |

## `Value`

An enum: `Text(value: String)`, `Int(value: i64)`, `Float(value: f64)`, `Bool(value: bool)`,
`Date(text: String)`, `Array(items: List<Value>)` and `Table(fields: Map<String, Value>)`.
Tables keep the order their keys were written in. Printing a value writes it as TOML inlines it.

| Method | Gives |
|---|---|
| `v.get(key): Value?` | A table's value for a key |
| `v.get_path("a.b.c"): Value?` | A value through tables; keys with a `.` need `get` |
| `v.at(i): Value?` | An array's element |
| `v.as_text()`, `v.as_int()`, `v.as_float()`, `v.as_bool()` | The value, if it is of that kind; `as_float` takes integers too |
| `v.as_array(): List<Value>?`, `v.as_table(): Map<String, Value>?` | Copies |
| `v.to_date(): Result<date.DateTime>` | A date with or without a time; a local time is taken as UTC. It reads text and can fail, so it is a `to_` method and gives a `Result` |
| `v.keys(): List<String>`, `v.len(): i64` | A table's keys; the length of an array or table |
| `v.to_json(): json.Value` | The same value as [JSON](json.md), dates as strings |

Dates and times are kept as RFC 3339 text with `T` and `Z` in upper case:
`1979-05-27T07:32:00-08:00` (with an offset), `1979-05-27T07:32:00` (local), `1979-05-27`,
`07:32:00`. Fractions of a second are kept as written.

## What is checked

Everything TOML 1.0 forbids is an error: a key or table defined twice, a table header for a
table made by dotted keys or inline, adding to an inline table or an array, integers that do not
fit in `i64`, floats too large for `f64` (`1e999`; only `inf` is infinite), leading zeros, `_`
not between digits, invalid escapes, control characters, dates that do not exist. Tables and
arrays may nest 128 deep, headers and dotted keys included. A UTF-8 byte-order mark at the
start of the text is skipped. Errors name the line:
`invalid TOML on line 7: the key "port" is defined twice`.

## Old names

`v.as_date()` still works and warns (W0002), and `uni fix` writes `v.to_date()`: an `as_`
method gives an optional view of what a value holds, and a `to_` method converts and may fail
([api-guidelines.md](api-guidelines.md)).
