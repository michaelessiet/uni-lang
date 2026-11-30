# `bson`

> **Experimental.** This module is not covered by the stability guarantee yet and may change
> in a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import bson` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

BSON documents, the binary form MongoDB keeps and sends, written in Uni
([`compiler/std/bson.uni`](../../compiler/std/bson.uni)). A `Document` keeps its fields in the
order they were added. Documents turn into bytes and back, and into Extended JSON and back.
Decoding checks every length, terminator, type byte and string, so bytes from anywhere can be
read: a bad document gives an error naming the byte where reading stopped, never a crash.
[`mongodb`](mongodb.md) is built on this.

```uni
@experimental import bson

fn main(): Result<void> {
    var ada = bson.doc([("name", bson.text("Ada")), ("born", bson.int(1815)), ("tags", bson.array([bson.text("math")]))])
    ada.set("address", bson.object([("city", bson.text("London"))]))
    print(ada)
    print("{ada.text("name") ?? "?"} {ada.int("born") ?? 0} {ada.path("address.city")?.as_text() ?? "?"}")

    const bytes = ada.to_bytes()?
    const back = bson.decode(bytes)?
    print("{bytes.len} bytes, the same back: {back == ada}")

    const q = bson.parse_json("\{\"born\": \{\"$lt\": 1900\}, \"_id\": \{\"$oid\": \"5f2b9a3c1d2e3f4a5b6c7d8e\"\}\}")?
    print(q.to_ext_json(canonical: true))
    print(bson.decode([5, 0, 0, 0, 1]))
}
```

```
{"name": "Ada", "born": 1815, "tags": ["math"], "address": {"city": "London"}}
Ada 1815 London
83 bytes, the same back: true
{"born": {"$lt": {"$numberInt": "1900"}}, "_id": {"$oid": "5f2b9a3c1d2e3f4a5b6c7d8e"}}
Err(Error { message: "invalid BSON at byte 4: a document does not end with a zero byte" })
```

## `Value`

`enum Value` has a variant for each BSON type:

| Variant | BSON type |
|---|---|
| `Double(value: f64)` | 0x01 double |
| `Text(value: String)` | 0x02 string |
| `Doc(value: Document)` | 0x03 embedded document |
| `Array(items: List<Value>)` | 0x04 array |
| `Binary(subtype: u8, data: List<u8>)` | 0x05 binary; subtype 2, the old form, is read and written with its inner length |
| `Undefined` | 0x06, deprecated |
| `Id(value: ObjectId)` | 0x07 ObjectId |
| `Bool(value: bool)` | 0x08 |
| `DateTime(ms: i64)` | 0x09 UTC datetime, milliseconds since 1970 |
| `Null` | 0x0A |
| `Regex(pattern: String, options: String)` | 0x0B; options are kept in alphabetical order |
| `DbPointer(ns: String, id: ObjectId)` | 0x0C, deprecated |
| `JavaScript(code: String)` | 0x0D |
| `Symbol(value: String)` | 0x0E, deprecated |
| `JavaScriptWithScope(code: String, scope: Document)` | 0x0F, deprecated |
| `Int32(value: i32)` | 0x10 |
| `Timestamp(t: u32, i: u32)` | 0x11; seconds and an increment, as in the oplog |
| `Int64(value: i64)` | 0x12 |
| `Decimal128(bytes: [u8; 16])` | 0x13, the 16 bytes as they are stored |
| `MinKey`, `MaxKey` | 0xFF and 0x7F |

| | |
|---|---|
| `v.type_name(): str`, `v.type_code(): u8` | The name `$type` uses (`"string"`, `"int"`, `"long"`, `"objectId"`, ...) and the type's byte |
| `v.as_text()`, `as_int()`, `as_number()`, `as_bool()`, `as_doc()`, `as_array()`, `as_object_id()`, `as_datetime()`, `as_date()`, `as_binary()` | The value when it has that type, as an optional copy. `as_int` takes `Int32`, `Int64` and a whole `Double`; `as_number` any of the three, as `json.Value.as_number` does; `as_date` gives a `date.DateTime` |
| `v.is_null()`, `v.get(key)`, `v.at(index)` | A document's field or an array's element, as an optional copy |
| `v.to_json(): json.Value`, `v.to_ext_json(canonical = false)` | Extended JSON; `print(v)` is the relaxed text |

## Building values

| | |
|---|---|
| `bson.doc(fields): Document` | From a list of `(name, value)`: `bson.doc([("a", bson.int(1))])` |
| `bson.document()` | An empty document |
| `bson.object(fields): Value` | A document as a value, to nest: `bson.object([("$gt", bson.int(30))])` |
| `bson.array(items)` | |
| `bson.text(s)`, `bson.double(x)`, `bson.boolean(b)` | |
| `bson.int(n)` | `Int32` when `n` fits in 32 bits, else `Int64`; `bson.int32(n)` and `bson.int64(n)` choose |
| `bson.id(oid)`, `bson.binary(data, subtype = 0)` | |
| `bson.datetime(ms)`, `bson.date(d: date.DateTime)`, `bson.now()` | |
| `bson.regex(pattern, options = "")`, `bson.timestamp(t, i)`, `bson.min_key()`, `bson.max_key()` | |
| `bson.decimal(text): Result<Value>` | A decimal from `"12.50"`, `"-1E+3"`, `"Infinity"` or `"NaN"`; an error for more than 34 significant digits or an exponent out of range, which could not be kept exactly |
| `bson.Value.Null`, `bson.Value.Undefined` | `null` is a keyword, so there is no function for it |

## `Document`

| | |
|---|---|
| `d.len()`, `d.is_empty()`, `d.keys()`, `d.fields(): [Field]` | `Field { name, value }`; `for f in d.fields() { ... }` |
| `d.has(key)`, `d.index(key)`, `d.get(key): Value?` | The first field of that name; `get` copies its value |
| `d.text(key)`, `int`, `number`, `bool`, `doc`, `array`, `object_id`, `datetime`, `binary`, `is_null` | Typed getters, `None` when missing or of another type |
| `d.path("a.b.0"): Value?` | A value by dotted path; a number picks an array's element |
| `d.set(key, value)` | Replaces the field's value, or adds the field at the end |
| `d.append(key, value)`, `d.prepend(key, value)` | Add without looking for the name, at the end or the start |
| `d.with(key, value): Document` | `set`, in one expression: `bson.document().with("a", bson.int(1))` |
| `d.remove(key): Value?` | Takes the field out |
| `d.to_bytes(): Result<List<u8>>` | The same as `bson.encode(d)` |
| `d.to_json(): json.Value`, `d.to_ext_json(canonical = false): String` | Extended JSON; `print(d)` is the relaxed text |
| `==` | Compares field by field, in order |

## Functions

| | |
|---|---|
| `bson.encode(d): Result<List<u8>>` | The bytes. An error when a name or a regular expression holds a zero byte, which BSON cannot store, or when documents nest more than 100 deep |
| `bson.decode(bytes): Result<Document>` | One document, which must fill the bytes |
| `bson.decode_prefix(bytes): Result<(Document, i64)>` | The document at the start, and how many bytes it took |
| `bson.from_json(v: json.Value): Result<Document>`, `bson.parse_json(text)`, `bson.value_from_json(v)` | Reads Extended JSON, canonical or relaxed, and the older `$binary`/`$type`, `$regex`/`$options` and `$uuid` forms. A type wrapper with the wrong shape, as `{"$oid": 42}`, is an error; other `$` keys, as in `{"$gt": 1}`, make ordinary documents |
| `bson.object_id(): ObjectId` | A new ObjectId: 4 bytes of seconds, 5 random bytes chosen once per process, and a 3-byte counter that starts at a random value |
| `bson.parse_object_id(hex): Result<ObjectId>` | From 24 hexadecimal digits |

`ObjectId { bytes: [u8; 12] }` has `o.hex()`, `o.seconds()` (when it was made) and prints as
its hexadecimal.

## Extended JSON

Relaxed Extended JSON writes numbers as JSON numbers and dates from 1970 to 9999 as ISO 8601
text; canonical Extended JSON wraps every number (`{"$numberInt": "1"}`) so the types come
back exactly. Through `json.Value`, numbers are `f64`, so `to_json` keeps an `Int64` beyond
2^53 as `$numberLong`, and a JSON number read back becomes an `Int32` or `Int64` when it has no
fraction (`1.0` becomes `1`).

## Tests

`compiler/tests/programs/bson_values.uni` checks documents from the BSON corpus of the
MongoDB specifications, shortened and randomly changed bytes, and Extended JSON. The whole
corpus (986 cases: valid documents both ways in bytes and in canonical and relaxed Extended
JSON, documents that must not decode, and text that must not parse) passed when this module
was written; it is not kept in this repository.

## Old names

`v.as_f64()` still works and warns (W0002), and `uni fix` writes `v.as_number()`, the name
`json.Value` and `Document.number` use for the same thing
([api-guidelines.md](api-guidelines.md)).
