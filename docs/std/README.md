# The standard library

Every module is part of the compiler: there is nothing to install, and `import NAME` makes
it available. Some modules are built into the compiler and call the C runtime directly;
the rest are ordinary Uni source in [`compiler/std/`](../../compiler/std), built into the
`uni` executable. Both kinds are imported and used the same way.

```uni
import fs
import json

fn main(): Result<void> {
    const v = json.parse("[1, 2, 3]")?
    print(v.len())
    print(fs.exists("/"))
}
```

The rules that hold across the library:

- Anything that waits on the operating system (files, standard input, other programs,
  sleeping) is `@blocking`. An async function cannot call it; see
  [the guide](../guide/getting-started.md#11-async-and-threads).
- In `net`, `http`, `process`, `sqlite`, `sql`, `postgres`, `mysql`, `redis` and `mongodb`, a function without a suffix is for async code
  and returns a task to `await`; the same name with `_blocking` waits on the current thread instead.
- Anything that can fail returns a `Result`. The error's `message` names the operation, the
  path and the reason: `cannot read "notes.txt": No such file or directory`.
- Times are in milliseconds. A time limit of 0 means none.

## Modules

| Module | For |
|---|---|
| [built-in types](builtins.md) | Methods of `str`, `String`, `List`, `Map`, `Set`, optionals, `Result`, `Task`, `Mutex` and `Channel` (no import) |
| [`io`](io.md) | Standard input and output |
| [`fs`](fs.md) | Files and directories |
| [`os`](os.md) | Command-line arguments, environment variables, the current directory, exiting |
| [`process`](process.md) | Running other programs, with pipes, environment and working folder |
| [`math`](math.md) | Square roots, powers, trigonometry, rounding and constants |
| [`time`](time.md) | Sleeping and a monotonic clock |
| [`random`](random.md) | Random numbers, from the operating system or from a seed |
| [`date`](date.md) | Calendar dates and times, ISO 8601 |
| [`encoding`](encoding.md) | Base64 and hexadecimal |
| [`crypto`](crypto.md) | SHA-256, SHA-1, HMAC-SHA256, secure random bytes, constant-time comparison |
| [`json`](json.md) | Reading and writing JSON |
| [`net`](net.md) | TCP connections and servers, with TLS |
| [`http`](http.md) | HTTP servers with a router, HTTP clients, WebSockets |
| [`compress`](compress.md) | gzip, zlib and deflate, at once or streaming |
| [`sqlite`](sqlite.md) | SQLite databases |
| [`postgres`](postgres.md) | PostgreSQL databases over the network, with a connection pool and TLS (experimental) |
| [`mysql`](mysql.md) | MySQL and MariaDB databases over the network, with a connection pool and TLS (experimental) |
| [`sql`](sql.md) | What SQL databases share: values, rows, transactions, and the `Database` interface drivers implement |
| [`redis`](redis.md) | A Redis client, with a pool, pipelines, transactions and publish and subscribe (experimental) |
| [`bson`](bson.md) | BSON documents, ObjectIds and Extended JSON, as MongoDB uses them (experimental) |
| [`mongodb`](mongodb.md) | A MongoDB client, with SCRAM logins, TLS, cursors and a connection pool (experimental) |
| [`regex`](regex.md) | Regular expressions |
| [`args`](args.md) | Parsing command-line options |
| [`log`](log.md) | Logging with levels |
| [`template`](template.md) | Text and HTML templates over JSON values (experimental) |
| `dev` | Hooks for live reload: `dev.keep(value)` and `dev.checkpoint()`; see [live reload](../live-reload.md) and SPEC.md section 19 (experimental) |

Modules marked experimental may still change in a minor release, and warn where they are
imported unless accepted ([docs/stability.md](../stability.md)); so does `bench`, for
`uni bench`.

`sys` is internal: it is how the modules written in Uni reach the operating system, and
only they may import it.

## Where each module comes from

- `math`, `os`, `time`, `io`, `fs` and `dev` are built into the checker
  (`std_fn` and its neighbours in `compiler/src/check.rs`) and call C functions in the
  runtime headers (`compiler/src/runtime_std.h`, `runtime_async.h`).
- `random`, `date`, `json`, `encoding`, `crypto`, `regex`, `args`, `log`, `template`,
  `compress`, `process`, `net`, `http`, `sqlite`, `sql`, `postgres`, `mysql`, `redis`, `bson` and `mongodb` are Uni files in
  `compiler/std/`. Their source is the best reference after these pages; go to definition
  in an editor opens it.
