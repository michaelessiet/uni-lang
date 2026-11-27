# `crypto`

Hashes, message authentication codes and secure random bytes. Written in Uni
([`compiler/std/crypto.uni`](../../compiler/std/crypto.uni)), with randomness from the
operating system. It needs no OpenSSL.

```uni
import crypto
import encoding

fn main() {
    const message = "hello".bytes().to_list()
    print(encoding.hex(crypto.sha256(message)))
    print(encoding.hex(crypto.sha1(message)))

    const key = "secret".bytes().to_list()
    const tag = crypto.hmac_sha256(key, message)
    print(encoding.base64url(tag))
    print(crypto.equal(tag, crypto.hmac_sha256(key, message)))

    const token = crypto.random_bytes(16)
    print(encoding.hex(token).len)
}
```

```
2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824
aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d
iKqz7ejTrflNJquQ07r9SiCDBww7zOnAFO4EpEOEfAs
true
32
```

## Functions

| Function | Gives |
|---|---|
| `crypto.sha256(data: [u8]): List<u8>` | The SHA-256 digest: 32 bytes |
| `crypto.sha1(data: [u8]): List<u8>` | The SHA-1 digest: 20 bytes. Only for protocols that need it, such as WebSockets; it is not safe against attackers |
| `crypto.hmac_sha256(key: [u8], data: [u8]): List<u8>` | HMAC-SHA256 (RFC 2104), as for signing cookies or JWTs |
| `crypto.random_bytes(n: i64): List<u8>` | `n` bytes from the operating system's cryptographic generator, for keys and tokens |
| `crypto.equal(a: [u8], b: [u8]): bool` | Whether two byte strings are equal, in a time that does not depend on where they differ; use it to compare secret codes |

[`encoding`](encoding.md) turns the bytes into hexadecimal or base64 text.

Nothing here fails or blocks. There is no encryption yet; TLS in [`net`](net.md) and
[`http`](http.md) uses the system's OpenSSL.
