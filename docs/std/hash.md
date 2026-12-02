# `hash`

Fast hashes that are not for security: for spreading keys across servers, checksums of files
and messages, cache keys and hash tables of your own. For passwords, signatures or anything an
attacker may choose, use [`crypto`](crypto.md). Written in Uni
([`compiler/std/hash.uni`](../../compiler/std/hash.uni)).

```uni
import hash

fn main() {
    print(hash.fnv1a_64_text("hello"))
    print(hash.xxh64_text("abc"))
    print(hash.crc32_text("123456789") == 0xcbf43926)

    var c = hash.Crc32 {}
    c.write_text("1234")
    c.write_text("56789")
    print(c.sum() == hash.crc32_text("123456789"))

    const servers = ["a", "b", "c"]
    print(servers[hash.bucket(hash.fnv1a_64_text("user:42"), servers.len)])
}
```

```
11831194018420276491
4952883123889572249
true
true
b
```

## Functions

Each takes bytes, `[u8]`, and has a `_text` form that takes text.

| Function | Gives |
|---|---|
| `hash.fnv1a_32(data): u32`, `hash.fnv1a_64(data): u64` | FNV-1a: tiny, good for short keys |
| `hash.xxh64(data, seed = 0): u64` | xxHash64: fast on long inputs; the same on every system |
| `hash.crc32(data): u32` | CRC-32 (IEEE), as zip, gzip and PNG compute it |
| `hash.crc32c(data): u32` | CRC-32C (Castagnoli), as iSCSI, ext4 and many protocols compute it |
| `hash.bucket(key: u64, buckets: i64): i64` | Jump consistent hashing: a bucket from 0 to `buckets - 1`; when one bucket is added, only about one key in `buckets` moves |

`Fnv64 {}` and `Crc32 {}` (`Crc32 { castagnoli: true }` for CRC-32C) take data a piece at a time
with `write(data)` and `write_text(text)`, and give the result with `sum()`.

Nothing here fails or blocks.
