# compress

Compresses and decompresses bytes in three formats: gzip (`.gz` files, HTTP's
`content-encoding: gzip`), zlib (RFC 1950, used by PNG and HTTP's `deflate`) and raw deflate
(RFC 1951, used inside zip files). Data can go through all at once, or a piece at a time with
an `Encoder` or a `Decoder`.

It uses the system's zlib, loaded the first time it is needed, as TLS loads OpenSSL. Programs
need no zlib to build, and run without one until they compress something. On Linux it is
`libz.so.1`; on macOS the system's `/usr/lib/libz.1.dylib`. `UNI_LIBZ` names another file.

Compressing and decompressing are not `@blocking`: they use the processor, not the operating
system, and may be called from async code.

```uni
import compress
import fs

fn main(): Result<void> {
    const data = fs.read_bytes("notes.txt")?
    const packed = compress.gzip(data)?
    fs.write_bytes("notes.txt.gz", packed)?
    print("{data.len} bytes to {packed.len}")
    print(compress.gzip_decode(packed)? == data)   // true
}
```

A piece at a time:

```uni
const enc = compress.gzip_encoder(9)?
var out = List<u8>.new()
for line in lines {
    out.extend(enc.write(line.bytes().to_list())?)
}
out.extend(enc.finish()?)
```

## Functions

`level` goes from 0 (no compression, fastest) to 9 (smallest). Left out, it is 6, zlib's usual
balance.

| Function | |
|---|---|
| `compress.gzip(data, level): Result<List<u8>>` | `data` in the gzip format |
| `compress.gzip_decode(data, max_output): Result<List<u8>>` | The bytes inside gzip. Several gzip members one after another, as `cat a.gz b.gz` makes, are read as one |
| `compress.zlib(data, level): Result<List<u8>>` | `data` in the zlib format |
| `compress.zlib_decode(data, max_output): Result<List<u8>>` | The bytes inside zlib |
| `compress.deflate(data, level): Result<List<u8>>` | `data` as raw deflate, with no header or checksum |
| `compress.deflate_decode(data, max_output): Result<List<u8>>` | The bytes inside raw deflate |
| `compress.decode(data, max_output): Result<List<u8>>` | The bytes inside gzip or zlib, whichever `data` is |
| `compress.gzip_encoder(level)`, `compress.zlib_encoder(level)`, `compress.deflate_encoder(level)` | A `Result<Encoder>` |
| `compress.gzip_decoder(max_output)`, `compress.zlib_decoder(max_output)`, `compress.deflate_decoder(max_output)` | A `Result<Decoder>` |
| `compress.decoder(max_output)` | A `Result<Decoder>` for gzip or zlib, whichever the data turns out to be |

Bytes after the end of the compressed data are ignored, except further gzip members.

### The output limit

Every function and decoder that decompresses takes `max_output`, the most bytes it may give:
`compress.MAX_OUTPUT`, 256 MiB, when left out. Data that would decompress to more fails with an
error instead, before more than the limit is held in memory, so a few kilobytes made to expand
to gigabytes (a "zip bomb") cannot use up a server's memory. A decoder counts every piece it
gives. `max_output: 0` turns the limit off, for data from a source you trust.

```uni
match compress.gzip_decode(upload, max_output: 10485760) {   // 10 MiB
    Ok(data) => save(data),
    Err(e) => print(e.message),   // cannot decompress gzip data: it decompresses to more than 10485760 bytes, the limit
}
```

## Encoder and Decoder

Both have the same methods. A stream holds zlib's memory, which is freed when the stream is
dropped. `finish` and `close` take the stream, so it cannot be used after them (E0301). A
stream is moved, never copied.

| Method | |
|---|---|
| `s.write(data): Result<List<u8>>` | Takes the next piece and gives the bytes ready so far, which may be none |
| `s.finish(): Result<List<u8>>` | The last bytes; it takes the stream. A decoder's `finish` fails if the data ended too soon |
| `s.close()` | Ends the stream without finishing it, as dropping it does; it takes the stream |

## Errors

- `compression needs zlib (libz.so.1), which was not found; set UNI_LIBZ to its file`, from
  every function when zlib cannot be loaded.
- `cannot decompress gzip data: incorrect header check`, and other reasons zlib gives, when
  the data is not in the format asked for or is damaged.
- `cannot decompress gzip data: the data ends too soon`, when the data stops before its end.
- `cannot decompress gzip data: it decompresses to more than N bytes, the limit`, when the
  output would pass `max_output`.

## In `http`

The `http` client decompresses a response sent with `content-encoding: gzip` or `deflate`,
and removes that header and `content-length`. The decompressed body is held to the client's
`max_body` (64 MiB unless set), like a body that was not compressed. It does not ask for
compression itself; send `accept-encoding: gzip` in the request's headers to ask for it.
