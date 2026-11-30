# `uuid`

UUIDs (RFC 9562): random ones (version 4), ones that sort by the time they were made
(version 7), ones made from a name (version 5), and reading them from text. Written in Uni
([`compiler/std/uuid.uni`](../../compiler/std/uuid.uni)).

```uni
import uuid

fn main(): Result<void> {
    const id = uuid.v4()
    print("{id.version()} {id.display().len}")

    const a = uuid.v7_at(1700000000000)
    print("{a.version()} {a.unix_ms()} {a.display().starts_with("018bcfe5-6800-7")}")
    print(uuid.v7_at(1) < uuid.v7_at(2))

    print(uuid.v5(uuid.namespace_dns(), "example.com"))
    const read = uuid.parse("\{CFBFF0D1-9375-5685-968C-48CE8B15AE17\}")?
    print("{read} {read.simple()}")
    print(uuid.nil().is_nil())
}
```

```
4 36
7 Some(1700000000000) true
true
cfbff0d1-9375-5685-968c-48ce8b15ae17
cfbff0d1-9375-5685-968c-48ce8b15ae17 cfbff0d193755685968c48ce8b15ae17
true
```

## Functions

| Function | Gives |
|---|---|
| `uuid.v4(): Uuid` | 122 random bits from the operating system's secure source |
| `uuid.v7(): Uuid` | The time in milliseconds, then 74 random bits: later UUIDs sort after earlier ones, which keeps database indexes compact |
| `uuid.v7_at(unix_ms): Uuid` | A version 7 UUID for a given moment |
| `uuid.v5(namespace, name): Uuid` | Always the same UUID for the same namespace and name (SHA-1) |
| `uuid.namespace_dns()`, `uuid.namespace_url()` | The namespaces RFC 9562 names, for `v5` |
| `uuid.nil(): Uuid` | All zeros |
| `uuid.parse(text): Result<Uuid>` | 32 hex digits in either case, with or without hyphens, `{ }` or `urn:uuid:` |
| `uuid.from_bytes(bytes): Result<Uuid>` | From 16 bytes |

Two version 7 UUIDs made in the same millisecond are in no particular order.

## `Uuid`

A struct holding `bytes: [u8; 16]` in place, so it copies like a number, compares with `==`
and `<` byte by byte, and can be a map key.

| Method | Gives |
|---|---|
| `u.display(): String` | `cfbff0d1-9375-5685-968c-48ce8b15ae17`; `print` shows this |
| `u.simple(): String` | The 32 digits without hyphens |
| `u.version(): i64` | 4, 7, 5 and so on; 0 for the nil UUID |
| `u.unix_ms(): i64?` | When a version 7 UUID was made |
| `u.is_nil(): bool` | |

## Errors

`parse` fails with `invalid UUID: "<text>"`. Nothing here blocks.
