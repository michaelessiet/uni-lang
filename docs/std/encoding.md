# `encoding`

Bytes as text and back: base64 and hexadecimal. Written in Uni
([`compiler/std/encoding.uni`](../../compiler/std/encoding.uni)).

```uni
import encoding

fn main(): Result<void> {
    const data = "hi there?".bytes().to_list()
    print(encoding.base64(data))
    print(encoding.base64url(data))
    print(String.from_utf8(encoding.base64_decode("aGkgdGhlcmU/")?)?)
    print(encoding.hex([0, 15, 255]))
    print(encoding.hex_decode("000fff")?)
    match encoding.hex_decode("xyz") {
        Ok(_) => print("unexpected")
        Err(e) => print(e.message)
    }
}
```

```
aGkgdGhlcmU/
aGkgdGhlcmU_
hi there?
000fff
[0, 15, 255]
invalid hex: an odd number of digits
```

## Functions

| Function | Gives |
|---|---|
| `encoding.base64(data: [u8]): String` | Standard base64 (`+` and `/`), with `=` padding |
| `encoding.base64url(data: [u8]): String` | The URL-safe alphabet (`-` and `_`), without padding, as JWTs use |
| `encoding.base64_decode(text: str): Result<List<u8>>` | Reads either alphabet, with or without padding; spaces and line breaks are skipped. Strict (below) |
| `encoding.html_escape(text: str): String` | `&`, `<`, `>`, `"` and `'` as entities, so that the text shows as it is between tags or in a quoted attribute. Not enough inside `<script>`, or for a link's address, which may be `javascript:` |
| `encoding.html_unescape(text: str): String` | Entities read back: numbers (`&#39;`, `&#x27;`) and `amp`, `lt`, `gt`, `quot`, `apos`, `nbsp`. Other names, and a lone `&`, stay as written |
| `encoding.hex(data: [u8]): String` | Lower-case hexadecimal, two digits per byte |
| `encoding.hex_decode(text: str): Result<List<u8>>` | Reads upper or lower case |

To go between text and bytes: `text.bytes().to_list()` gives a `List<u8>`, and
`String.from_utf8(bytes)` or `String.from_utf8_lossy(bytes)` gives the text back.

`base64_decode` accepts only text an encoder could have written, so that one text always
means one thing: the two alphabets mixed (`+` or `/` with `-` or `_`), `=` anywhere but at the
end, more `=` than the length needs, a length one past a multiple of four, and a last
character whose unused bits are not zero (`QUJ=` for `QUI=`) are errors.

## Errors

The decoders fail on text that is not in their format, with a message that starts with
`invalid base64` or `invalid hex`. Nothing here blocks.
