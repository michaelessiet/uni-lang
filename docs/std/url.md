# `url`

URLs (RFC 3986): reading one into its parts, building one, resolving a link against a base,
query strings, and percent-encoding. Written in Uni
([`compiler/std/url.uni`](../../compiler/std/url.uni)).

```uni
import url

fn main(): Result<void> {
    const u = url.parse("https://ada:secret@Example.com:8443/docs/a%20b?q=uni+lang&page=2#top")?
    print("{u.scheme} {u.username} {u.host} {u.port} {u.path} {u.fragment}")
    print(u.path_segments()?)
    const q = u.query_params()?
    print("{q.get("q")} {q.get("page")} {q.get("missing")}")
    print(u.resolve("../img/logo.png")?)
    print(u.host_port())

    var params = url.Query.new()
    params.add("name", "Ada Lovelace")
    params.add("tags", "a&b")
    const built = url.Url { scheme: "http", host: "localhost", port: Some(8080), path: "/search" }
    print(built.with_query(params))
    print(url.encode("a b/c"))
    print(url.decode("caf%C3%A9")?)
}
```

```
https ada example.com Some(8443) /docs/a%20b top
["docs", "a b"]
Some("uni lang") Some("2") None
https://ada:secret@example.com:8443/img/logo.png
example.com:8443
http://localhost:8080/search?name=Ada+Lovelace&tags=a%26b
a%20b%2Fc
café
```

## `Url`

A struct; every field may be set directly, and `display()` (or `print`) writes the URL back.

| Field | |
|---|---|
| `scheme: String` | In lower case; empty for a relative reference such as `/a?b` or `../x` |
| `username: String`, `password: String?` | Decoded |
| `host: String` | In lower case; an IPv6 address without its `[ ]` |
| `port: i64?` | When one was written |
| `path: String`, `query: String`, `fragment: String` | Percent-encoded, as sent; the query and fragment without `?` and `#` |

| Method | Gives |
|---|---|
| `u.display(): String` | The URL as text, encoding what needs it |
| `u.host_port(): String` | `example.com:8080` or `[::1]:8080`, as a `Host` header wants |
| `u.port_or_default(): i64` | The port, or 80, 443 or 21 for `http`/`ws`, `https`/`wss` and `ftp`; -1 otherwise |
| `u.path_segments(): Result<List<String>>` | The path's parts between `/`, decoded |
| `u.query_params(): Result<Query>` | The query, decoded |
| `u.with_query(q): Url` | A copy with the query given |
| `u.resolve(reference): Result<Url>` | Where a link in a page at `u` leads (RFC 3986 section 5) |

Keeping the path encoded means `/a%2Fb` stays one segment, and reading a URL and writing it back
gives the same text. Characters that cannot appear as they are (a space, bytes that are not
ASCII) are encoded when a URL is read.

## Functions

| Function | Gives |
|---|---|
| `url.parse(text): Result<Url>` | A URL or a relative reference |
| `url.encode(text): String` | Every byte but letters, digits and `-._~` as `%XX` |
| `url.encode_path(text): String` | The same, keeping `/` and what a path may hold as it is |
| `url.encode_form(text): String` | As `encode`, with a space as `+`, for forms and query values |
| `url.decode(text): Result<String>`, `url.decode_form(text)` | `%XX` back to bytes (and `+` to a space) |
| `url.parse_query(text): Result<Query>` | `a=1&b=2`, with or without a `?` first |
| `url.default_port(scheme): i64` | 80, 443, 21 or -1 |

## `Query`

The names and values of a query or a form, in order, repeated names kept. `pairs` holds them as
`List<(String, String)>`.

| Method | |
|---|---|
| `Query.new()` | An empty query |
| `q.get(name): String?`, `q.get_all(name): List<String>`, `q.contains(name)` | Lookups |
| `q.add(name, value)` | Adds a pair at the end |
| `q.set(name, value)` | Makes it the only value of `name` |
| `q.remove(name)` | Takes `name` away |
| `q.len()` | The number of pairs |
| `q.encode(): String` | `name=value&...` with `+` for spaces; `display()` is the same |

## Errors

`parse` fails on control characters, a malformed `%` escape, a port that is not a number from
0 to 65535, a host with a character a host cannot hold, or a bad IPv6 address:
`invalid URL: the port "99999" is out of range`. `decode` fails on a `%` without two hex digits
after it, or on bytes that are not UTF-8. Nothing here blocks.

[`http`](http.md) keeps its own `encode` and `decode` for queries and form bodies.
