# `protobuf`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import protobuf` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Protocol Buffers' wire format, for writing and reading messages by hand: what a
[`grpc`](grpc.md) client sends and gets back, with no `.proto` compiler in between. Written in
Uni ([`compiler/std/protobuf.uni`](../../compiler/std/protobuf.uni)).

```uni
@experimental import protobuf

fn main(): Result<void> {
    // The Android emulator's ImageFormat { format: RGBA8888, width: 1280, height: 1280 }.
    var w = protobuf.Writer {}
    w.int(1, 1)
    w.uint(3, 1280)
    w.uint(4, 1280)

    for f in protobuf.fields(w.data)? {
        print("field {f.number} ({f.wire}): {f.uint32()}")
    }
    return
}
```

## Writing

`Writer { data }` holds the encoded message, and each method adds one field, with the field's
number first. Fields go out in the order they are written; a repeated field is written once for
each value.

| Method | `.proto` types |
|---|---|
| `int(field, value)` | `int32`, `int64`, `enum` (a negative number takes ten bytes, as protobuf writes it) |
| `uint(field, value)` | `uint32`, `uint64` |
| `sint(field, value)` | `sint32`, `sint64` (zigzag) |
| `boolean(field, value)` | `bool` |
| `fixed32(field, value)`, `fixed64(field, value)` | `fixed32`, `sfixed32`, `fixed64`, `sfixed64` |
| `float32(field, value)`, `float64(field, value)` | `float`, `double` |
| `text(field, value)`, `bytes(field, value)` | `string`, `bytes` |
| `message(field, value)` | an embedded message, given as its encoded bytes (another `Writer`'s `data`) |
| `packed(field, values)`, `packed_sint(field, values)` | a packed `repeated` number field |

`protobuf.varint(value)` is the bytes of one varint on its own.

In proto3 a field that holds its type's default (zero, false, empty) is usually left out.
`Writer` writes what it is given, so leave those out the same way.

## Reading

`protobuf.fields(message): Result<List<Field>>` splits a message into its fields, in order. It
fails on a message that ends inside a field, a field number of 0 and the group wire types, which
proto3 does not use. Fields the program does not know come back too, to skip.

`Field { number, wire, bits, data }` keeps a varint or fixed field's value in `bits` and a
length-delimited field's bytes in `data`. Each method reads the value as one `.proto` type:

| Method | Gives |
|---|---|
| `int64()`, `int32()` | the signed value; `int32` keeps the low 32 bits |
| `uint64()`, `uint32()` | the unsigned value; a `uint64` above `i64`'s largest is the `i64` with the same bits |
| `sint()` | a zigzag `sint32` or `sint64` |
| `boolean()` | `bool` |
| `float32()`, `float64()` | `float`, `double` |
| `text(): Result<String>` | a `string`, which must be UTF-8 |
| `data` | `bytes`, or an embedded message to read with `protobuf.fields(f.data)` |
| `packed(): Result<List<i64>>`, `packed_sint()` | a packed `repeated` field; an unpacked one comes as several fields |

`Wire` is `Varint`, `Fixed64`, `Bytes` or `Fixed32`.

## Not here

Code generated from `.proto` files, groups, `Any` and the JSON mapping. Messages are written and
read field by field.
