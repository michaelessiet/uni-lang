# Standard library API guidelines

How the modules of the standard library name things, report errors, take options, hold
resources and pass data, so that someone who knows one module can guess the next. The rules
were taken from what most modules already did; the modules that differed were changed to
match before 1.0 (decision record [0009](../decisions/0009-std-api-guidelines.md)). A new
module, or a new function in an old one, follows them. `compiler/tests/std_api.rs` checks the
rules marked **(checked)** on every module written in Uni, from the search index `uni doc
--std` writes; an exception there is written down with its reason.

These are guidelines for the standard library. Packages may follow them too.

## Naming

**Case (checked).** Functions, methods, fields and parameters are `snake_case`; types,
interfaces and variants `PascalCase`; constants `UPPER_CASE`. Names from a protocol keep their
meaning but take this case: MongoDB's `waitQueueTimeoutMS` is the URL option, and the field is
`acquire_timeout_ms`.

**Verbs and nouns.** A function that does something is a verb: `read`, `write`, `send`,
`encode`, `close`. One that gives a property or a part is a noun: `len`, `path`, `host_port`,
`keys`. A command named after a server's own command keeps its name: `redis` has `hget`,
`lpush`, `expire`.

**Making values.** A module makes its main values with a function named after what it makes:
`sync.semaphore(3)`, `args.parser("app")`, `csv.decoder()`, `process.command(...)`,
`bson.document()`. A module with one main type may call it `new` (`log.new`, `random.new`).
`T.new()` is for a struct that is made empty and filled (`url.Query.new()`, `sql.Row.new`).
A struct literal with defaults is also a way to make one: `http.Client {}`.

**Opening, connecting and parsing.**

| Verb | Means | Examples |
|---|---|---|
| `open(path)` | A file or a database in a file, on this computer | `file.open`, `csv.open`, `sqlite.open` |
| `create(path)` | A new file | `file.create`, `csv.create` |
| `connect(url)` | A connection or pool over the network, from a URL | `postgres.connect`, `redis.connect`, `net.connect(host, port)` |
| `connect_with(config)` | The same from a `Config` struct | `mysql.connect_with`, `mongodb.connect_with` |
| `listen(...)` | A socket or a listener that waits for others | `net.listen`, `http.listen`, `signal.listen` |
| `parse(text)` | Text into the module's value, `Result` | `json.parse`, `url.parse`, `uuid.parse` |
| `parse_x(text)` | Text into an `x`, or text in format `x` | `parse_url`, `parse_query`, `parse_level`, `parse_rfc2822` |
| `compile(text)` | Text into something that runs many times | `regex.compile`, `template.compile` |

**Converting.**

- `to_x()` makes a new value of another kind, and may fail: `d.to_iso()`, `d.to_utc()`,
  `v.to_json()`, `toml.Value.to_date(): Result<DateTime>`.
- `as_x(): X?` views what a value holds when it holds an `x`, and `None` otherwise; it does
  not parse **(checked)**. `json.Value.as_int()`, `sql.Value.as_text()`, `bson.Value.as_doc()`.
  The names follow the format's own types: SQL `as_real`, JSON and BSON `as_number`, TOML
  `as_float`.
- `from_x(...)` makes a value from an `x`: `date.from_unix_ms`, `uuid.from_bytes`,
  `bson.from_json`.
- Text formats read with `parse` and write with `encode`, `format` or `display()`; binary
  formats `encode` and `decode`; one-way transforms are named after the format and its
  reverse ends in `_decode`: `encoding.base64` and `base64_decode`, `compress.gzip` and
  `gzip_decode`.

**Questions (checked).** A function or method that answers yes or no starts with `is_` or
`has_` (`is_null`, `is_dir`, `is_success`, `has_more`), or `can_` where that reads better, and an
`is_` function gives `bool`. A method with an argument may read as a question without the
prefix when it is a verb: `q.contains(name)`, `d.has(key)`, `re.is_match(text)`.

**Collections.** A function that gives several things is plural: `keys()`, `fields()`,
`columns()`, `cookies()`, `find_all()`, `list_indexes()`. `len` is how many things a value
holds; `count` is how many things a search or a count finds (`re.count(text)`,
`count_documents`, `a.count(name)`); `size` is a number of bytes (`file.Info.size`). `pending`
is how much is buffered and not yet taken.

**`try_` (non-blocking).** `try_x` does `x` only if it can do it now, and says whether it did:
`f.try_lock(): Result<bool>`, `s.try_acquire(): bool`, `child.try_wait(): Result<Status?>`,
`ch.try_receive()`.

**`_blocking` (checked).** See [async and blocking](#async-and-blocking).

**Messages and records.** Messages that a peer pushes are read with `receive`, as on a
`Channel`: `ws.receive()`, a PostgreSQL listener's `receive()`, a Redis subscriber's
`receive(timeout_ms)`, a signal listener's `receive()`. Records pulled one at a time from a
cursor or a reader are read with `next`: `cursor.next()`, `csv.Reader.next()`,
`redis.Decoder.next()`.

**Deprecated names keep working.** A function, method or type that is renamed stays as an
alias marked `@deprecated("...", replace: "new")` for at least one minor release
([stability.md](../stability.md)), so `uni fix` rewrites code. Fields and parameters cannot
carry an old name; a change to one is listed on the module's page under "Old names".

## Errors

**`Result`, optional or panic.**

- A `Result` when something outside the program can make it fail: input, a file, the network,
  another program, a server. Parsing gives a `Result` **(checked)**.
- An optional when not finding is an ordinary answer and needs no reason: `map.get`,
  `q.get(name)`, `re.find(text)`, `row.has(name)`, `io.read_line()` at the end.
- A panic (a stop with a message, in every build) only for a mistake in the program: a column
  name the query does not have (`row.int("nope")`), an argument name never declared
  (`args.get`), an index out of range. These are documented on the function.

**The message.** One sentence, lower case, no full stop, that names the operation, the thing
and the reason, so it can be printed as it is:

- An operation that failed: `cannot <verb> <thing>: <reason>`, as `cannot read "notes.txt": No
  such file or directory`, `cannot connect to Redis at cache:6379: Connection refused`,
  `cannot run "select ...": relation "x" does not exist (SQLSTATE 42P01)`.
- Input that is not valid: `invalid <format>[ at <place>]: <what is wrong>`, as `invalid JSON
  at byte 12: ...`, `invalid CSV on line 3: ...`, `invalid PostgreSQL URL: the port "99999" is
  not a number from 1 to 65535`.
- A time limit that ran out ends in `timed out`.
- A server's own error keeps its words and its code at the end, as `(SQLSTATE 23505)` or
  `(error 1062, SQLSTATE 23000)`, which the classifiers read.

**Classifiers.** Errors are plain `Error` values; there are no error types per module, so
`?` works across modules. To tell kinds apart, a module gives functions `fn
is_x(e: Error): bool`, and `error_code`, `sqlstate` where a server has codes:

| Classifier | In |
|---|---|
| `is_timeout(e)` | Every module that waits on the network or another program **(checked for `connect`)**: `net`, `http`, `process`, `sqlite` (a lock held too long), `postgres`, `mysql`, `redis`, `mongodb` |
| `is_duplicate_key(e)` | Every database with unique keys: `sqlite`, `postgres`, `mysql`, `mongodb` |
| `error_code(e): i64?`, `sqlstate(e): String?` | The server's codes: `mysql` both, `postgres` `sqlstate`, `mongodb` `error_code` |

A new kind of error worth telling apart gets a classifier in every module where it can
happen, with the same name.

## Options

**Defaults in the signature.** A few options are named arguments with defaults:
`regex.compile(pattern, ignore_case: true)`, `net.connect(host, port, timeout_ms: 5000)`,
`r.set(key, value, ex: 60)`. Callers name them.

**A struct with defaults** when there are more than about four, or when they are kept and
passed around: every field has a default, so `Config {}` is valid and a literal names only
what it changes, and a new field can be added later without breaking code.

- `Config` is what a connection, pool or server is set up with, once: `http.Config`,
  `postgres.Config`, `redis.Config`, `mongodb.Config`. A module that reads one from a URL has
  `parse_url(url): Result<Config>`.
- `XOptions` (or `Options` in a module with one) is what one call takes: `csv.Options`,
  `file.Options`, `mongodb.FindOptions`, `mongodb.IndexOptions`.
- Settings that are part of the value, as on `http.Client { timeout_ms, ... }`, are fields
  of the value itself.

There are no builders with chained setters, except where the order of calls is the point:
`process.command(...).arg(..).env(..)` and `args.parser(...)`.

**Times (checked).** Durations are `i64` milliseconds and their names end in `_ms`; a time
limit is `timeout_ms` or `x_timeout_ms` (`connect_timeout_ms`, `acquire_timeout_ms`,
`handshake_timeout_ms`). A limit of 0 means none. Other durations name what they measure:
`ping_ms`, `max_lifetime_ms`. A server's own option in seconds keeps its unit and says so:
`expire_after_seconds`, Redis `expire(key, seconds)`. There is no duration type.

**Limits.** A largest amount is `max_x`: `max_body`, `max_connections`, `max_redirects`,
`max_output`. A size limit is in bytes.

**TLS.** A client that may use TLS takes a `tls: net.TlsMode` (`Disable`, `Prefer`,
`Require`, `VerifyCa`, `VerifyFull`) and a `ca_file`. Where TLS is always on, as `https` in
`http.Client`, `verify: bool` turns the check off.

**Database clients.** `postgres`, `mysql`, `redis` and `mongodb` name the `Config` fields that
mean the same alike, with the same type and default **(checked)**: `user`, `password`, `tls`,
`ca_file`, `app_name` where the server takes one, `connect_timeout_ms` (10 s), `timeout_ms`,
`max_connections` (10), `acquire_timeout_ms` (30 s), `idle_timeout_ms` (10 min),
`max_lifetime_ms` (1 h). The URL options keep each server's documented names (`sslmode`,
`ssl-mode`, `maxPoolSize`), so a URL from the server's own documentation works.

## Resources

**Closing (checked).** A value that holds something of the operating system has
`close(own self)`, which takes the value so it cannot be used afterwards; closing a copy closes
it for every copy where copies share it (connections, pools, listeners). It also has a `drop`
that frees what `close` would have, so a value that is only dropped leaks nothing; `close`
exists to do it at a known time, to report an error (`w.close(): Result<void>` flushes), or to
say goodbye to a server. A pool's `close` is async and waits for statements in progress, with
`close_blocking`.

**Handles.** A value that refers to a connection, pool or listener is a handle: copies are
cheap and share it (a `shared` value inside), so it can be given to tasks. Its fields are not
the state; methods are.

**Async and blocking.** Anything that waits on the network, another program, a lock held by
others or a timer is async: an `async fn` or a `fn` that returns a `Task`, awaited in async
code. Each has a `@blocking` version named `x_blocking`, with the same parameters and the same
result, for a `main` that is not async, tests and worker threads **(checked)**. Only such a
version ends in `_blocking` **(checked)**. A callback parameter is the exception: the async
version takes one that gives a task (`fn(Tx): Task<Result<T>>`), the blocking one a plain
function.

Work on this computer that is quick and bounded, such as a file or standard input, is
`@blocking` only, without the suffix: `fs.read_text`, `file.open`, `csv.open`, `date.zone`.
Pure work (parsing, encoding, hashing, building values) is neither.

Operations that exist only in async code, because what they serve is async (a router's
handlers, middleware, a WebSocket), are listed in `ASYNC_ONLY` in the check with the reason.

The built-in types follow the same rules ([builtins.md](builtins.md)): `ch.receive()` and
`receive_blocking()`, `ch.receive_timeout(ms)` and `receive_timeout_blocking(ms)`, whose error
ends in `timed out` as every time limit's does, and `ch.is_closed()`. `Mutex.new`,
`RwLock.new` and `Atomic.new` make values with `T.new`, as built-in types do; `Atomic`'s
`fetch_add`, `compare_exchange` and the others keep the names other languages give them.

A wait with a time limit is either a separate method, `receive_timeout(ms)` as on channels, or
a parameter of a client that limits each read, `sub.receive(timeout_ms)` on a Redis
subscriber. A new one takes the first form for a value that waits as a channel does, and the
second for a client with a network connection under it.

## Data

**Bytes (checked).** Taken as `[u8]`, so a list, an array or a slice can be passed; given back
as `List<u8>`, which the caller owns. A fixed size is an array: `uuid.Uuid.bytes: [u8; 16]`.
Bytes that are text in a protocol are still bytes (`http.Request.body`, `redis.Message.data`),
with a `text()` method that reads them as UTF-8 with U+FFFD for what is not.

**Text (checked).** Taken as `str`, never `String` unless the function keeps it (`own s:
String`). Given back as `String`, or as `str` when it is part of the argument
(`path.base(p)`) or fixed (`http.reason(404)`). Where a function takes either text or bytes,
the bytes version ends in `_bytes`: `write` and `write_bytes`, `get` and `get_bytes`,
`stdin_text` and `stdin_bytes`.

**Text from the system (checked).** Names and text the system gives as bytes that are usually
UTF-8 (arguments, environment variables, file names, link targets, standard input, a child's
output read as text) come back as a `String` with U+FFFD in place of what is not UTF-8, never as
an error and never as a `String` that is not valid. Text the program asked to read as text from
a file it chose is checked instead: `fs.read_text` is an error for bytes that are not UTF-8.
Text going to the system is refused with an error when it holds a zero byte, where C would cut
it short: `the path holds a zero byte`. See [decision 0031](../decisions/0031-system-text-and-output.md).

**Lists, not iterators.** A function gives a `List<T>` of what it found
(`path.walk`, `find_all`, `query`). What may be too large to hold, or arrives over time, is
read one at a time from a value with `next()` or `receive()` (a `Cursor`, a `csv.Reader`, a
subscriber), never by a callback.

**Values of a format.** A module for a data format has one `enum Value` with a variant per
kind of the format, `as_x()` views, `get(key)` and `at(index)` lookups, constructors named
after the kinds (`json.text(s)`, `bson.int(n)`, `sql.blob(b)`), and `print` showing the
format's own text.

## Documentation

Every `pub` item has a `///` comment, and every module a `//!` comment
([CONTRIBUTING.md](../../CONTRIBUTING.md)); an example is a doc test. A module's page in
`docs/std/` lists its functions and types in tables, its errors, and "Old names" for what
changed.
