# `jsonschema`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import jsonschema` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Uni types made from a JSON Schema, with a function that decodes each one from JSON and one that
encodes it back. A protocol described by a schema, as an RPC server's messages often are, gets
its client types written out as a Uni file once, ahead of time, the way `serde` derives them
in Rust but with no derive: the file is ordinary Uni, kept in the project and made again when
the schema changes. Written in Uni ([`compiler/std/jsonschema.uni`](../../compiler/std/jsonschema.uni)).

```uni
@experimental import jsonschema
import fs
import json

@blocking
fn main(): Result<void> {
    const schema = json.parse(fs.read_text("contracts.json")?)?
    const source = jsonschema.generate(schema, jsonschema.Options { header: "Made from contracts.json by gen.uni." })?
    fs.write_text("contracts.uni", source)?
}
```

and then, in the program:

```uni
import contracts

const thread = contracts.decode_thread(json.parse(message)?)?
print(thread.title)
send(contracts.encode_thread_turn_start(contracts.ThreadTurnStart { thread_id: thread.id }))
```

| Function | |
|---|---|
| `jsonschema.generate(schema, options:): Result<String>` | A Uni file of the types of the schema's definitions, under `$defs` or `definitions`, with a decoder and an encoder for each. `Options { header }`: lines written at the top as comments. Fails for a schema with neither, and for a `$ref` that is not to one of its definitions |

## What it writes

Each definition `Name` becomes a type, and with it
`pub fn decode_name(v: json.Value, at: str = "$"): Result<Name>` and
`pub fn encode_name(x: Name): json.Value`:

| Schema | Uni |
|---|---|
| `"type": "object"` with `properties` | A struct, its fields in snake case: `threadId` is `thread_id` |
| a required property | `T` |
| a required property that may be null (`anyOf` of it and `{"type": "null"}`) | `T? = None`, written as `null` when `None` |
| a property that may be left out | `T? = None`, left out when `None` |
| a property that may be left out or be null | `Field<T> = Field.Absent`, with `Null` and `Set(value)`: all three come back as they were |
| `enum` of strings | An enum, a variant for each; `Unknown(value: String)` keeps a string this build does not know. An enum of one string is strict, and a field of it starts as its one value |
| `anyOf` of objects that each require a property of one string value (a tag) | An enum with a variant for each tag, holding a struct of the other fields, and `Unknown(value: json.Value)` |
| `anyOf` of strings, enums of strings, or definitions of them | One enum of all their strings, with `Unknown` |
| any other `anyOf` | An enum with a variant for each member, tried in order as decoding goes, and `Unknown(value: json.Value)`: a definition's variant has its name, a string of one value is a variant of no value, and an object is named by its `kind`, `type`, `_tag` or `status` |
| `string`, `integer`, `number`, `boolean` | `String`, `i64`, `f64`, `bool` |
| `array` | `List<T>` |
| `"type": "object"` with `additionalProperties` | `Map<String, T>` |
| another object | `Map<String, json.Value>` |
| `enum` of numbers | `i64` or `f64` |
| anything else (`{}`, `not`) | `json.Value` |
| a definition that is another type | `pub type Name = T` |

A type made for a part of a definition, such as an object inside it, is named from where it is:
the `limits` object of `Thread` is `ThreadLimits`. A definition that holds itself, directly or
through others, does so through a `Box`; through a list or a map it needs none. `description`
becomes the doc comment of a type or field. Constraints such as `minimum`, `pattern` or `allOf`
are not checked.

Decoding ignores fields the schema does not name, as a client that is older than its server
must, and keeps what it does not know in `Unknown`, so that it is sent back as it came.
Encoding writes an object's properties in the schema's order and a tagged enum's tag first.
What does not decode fails, never stops the program, and says where:

```text
$.turns[0].index: expected a whole number, found a string
$.turns[0]: the field "index" is missing
$._tag: expected "Thread", found "Thread2"
```

The generated file imports only `json`, and has its own `Field<T>` and the small functions its
decoders share.

## Tests

[`std_jsonschema.uni`](../../compiler/tests/programs/std_jsonschema.uni) checks the names it gives
and what it refuses. [`compiler/tests/jsonschema.rs`](../../compiler/tests/jsonschema.rs) makes the
file of [`shapes.json`](../../compiler/tests/jsonschema/shapes.json), a schema with each shape
above, keeps it as [`project/shapes.uni`](../../compiler/tests/jsonschema/project/shapes.uni) in the
canonical format, and runs the tests of
[`project/main.uni`](../../compiler/tests/jsonschema/project/main.uni): a message decodes and
encodes back to the same JSON, a field keeps whether it was left out or null, unknown strings,
tags and members are kept whole, union members are tried in order, and each error names its
place. While it was written, the 536 definitions of a real application's RPC schema made a file
of 34,000 lines that compiles, and each of that application's 14 recorded messages decoded into
the right variant and encoded back to the same JSON.
