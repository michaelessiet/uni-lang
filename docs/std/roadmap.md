# What the standard library is missing

A survey of what a backend service or a command-line tool needs from a standard library,
comparing Uni with Go's standard library, Rust's with the crates nearly every Rust program pulls
in (`url`, `csv`, `toml`, `uuid`, `chrono`/`jiff`, `tempfile`, `walkdir`, `glob`, `signal-hook`,
`tokio::signal`, `parking_lot`, `crc32fast`, `xxhash`), and Python's. Items are ranked by how
often a real program needs them, as judged from what those programs import. Done means the
module is in the library now.

## Ranked

| Rank | Need | Go / Rust / Python | Uni |
|---|---|---|---|
| 1 | Stopping cleanly on `SIGINT` and `SIGTERM` | `os/signal` / `tokio::signal`, `signal-hook` / `signal` | Done: [`signal`](signal.md) |
| 2 | Path manipulation: join, normalize, base and extension, relative paths | `path/filepath` / `std::path` / `os.path`, `pathlib` | Done: [`path`](path.md) |
| 3 | Files held open: streaming reads and writes, line by line, seeking; file details (size, time, mode) | `os.File`, `bufio`, `os.Stat` / `std::fs::File`, `BufReader`, `metadata` / `open()`, `os.stat` | Done: [`file`](file.md) |
| 4 | URLs: parsing, building, resolving links, query strings, percent-encoding | `net/url` / `url` / `urllib.parse` | Done: [`url`](url.md) |
| 5 | Formatting and parsing dates in patterns; RFC 2822 and HTTP dates; IANA time zones | `time` / `chrono`, `jiff` / `datetime`, `zoneinfo` | Done: [`date`](date.md) |
| 6 | Temporary files and directories, directory walking, globs, recursive removal, copying, file locks | `os.MkdirTemp`, `filepath.WalkDir`, `filepath.Glob`, `os.RemoveAll` / `tempfile`, `walkdir`, `glob` / `tempfile`, `os.walk`, `glob`, `shutil`, `fcntl` | Done: [`file`](file.md), [`path`](path.md) |
| 7 | UUIDs, v4 and v7 | `google/uuid` / `uuid` / `uuid` | Done: [`uuid`](uuid.md) |
| 8 | CSV, reading and writing, streaming | `encoding/csv` / `csv` / `csv` | Done: [`csv`](csv.md) |
| 9 | Reading configuration: TOML | `BurntSushi/toml` / `toml` / `tomllib` | Done: [`toml`](toml.md) |
| 10 | Limiting concurrency and waiting for a group of tasks | `x/sync/semaphore`, `sync.WaitGroup` / `tokio::sync::Semaphore`, `JoinSet` / `asyncio.Semaphore`, `gather` | Done: [`sync`](sync.md) |
| 11 | Non-cryptographic hashes and checksums | `hash/fnv`, `hash/crc32` / `crc32fast`, `xxhash-rust` / `zlib.crc32`, `hashlib` | Done: [`hash`](hash.md) |
| 12 | Password hashing (Argon2, bcrypt, scrypt or PBKDF2), JWTs, AES-GCM and Ed25519 | `x/crypto` / `argon2`, `jsonwebtoken`, `ring` / `hashlib.pbkdf2_hmac`, `cryptography` | Not yet. Needs OpenSSL's ciphers through the runtime, as TLS already loads it; PBKDF2-HMAC-SHA256 could be written over `crypto.hmac_sha256` today |
| 13 | `select` over several channels, and receiving with a time limit | `select` / `tokio::select!` / `asyncio.wait` | Done: the `select` statement and `ch.receive_timeout(ms)`, in the language ([built-in types](builtins.md#select)) |
| 14 | Read-write locks, atomics, `Once` | `sync.RWMutex`, `sync/atomic`, `sync.Once` / `RwLock`, `AtomicU64`, `OnceLock` / `threading` | Done: `RwLock<T>` and `Atomic<T>` are built in ([built-in types](builtins.md#rwlockt)). `Once` is not needed without mutable globals; a `Mutex<T?>` does its work ([proposal](../proposals/lazy-const.md)) |
| 15 | Setting and listing environment variables; host name | `os.Setenv`, `os.Environ`, `os.Hostname` / `std::env` / `os.environ` | Partly: `os.env` reads one, and `process.command(...).env(...)` sets them for a child. Setting them in the running program is not safe once threads run |
| 16 | IP addresses and networks (CIDR) | `net/netip` / `std::net`, `ipnet` / `ipaddress` | Not yet; pure Uni, small |
| 17 | YAML | `yaml.v3` / `serde_yaml` / `PyYAML` | Not yet. Large, and less needed with TOML and JSON in |
| 18 | Archives: tar and zip | `archive/tar`, `archive/zip` / `tar`, `zip` / `tarfile`, `zipfile` | Not yet; `compress` has the deflate they need |
| 19 | Caches with a size limit, rate limiting | `golang-lru`, `x/time/rate` / `lru`, `governor` / `functools.lru_cache` | Not yet |
| 20 | MIME types, multipart writing, email (SMTP) | `mime`, `net/smtp` / `mime`, `lettre` / `mimetypes`, `smtplib` | Not yet, and low: most services send email through an HTTP API, `http` reads multipart forms and knows the types of the files it serves |
| 21 | Big integers and decimals | `math/big` / `num-bigint`, `rust_decimal` / `int`, `decimal` | Not yet; `bson` has Decimal128 for MongoDB |

## Already covered

Reading and writing whole files, directories, processes with pipes, TCP with TLS, HTTP servers
and clients with WebSockets, JSON, BSON, base64 and hex, SHA-256, SHA-1 and HMAC, secure random
numbers, regular expressions, command-line options, logging, templates, gzip and zlib, and
clients for SQLite, PostgreSQL, MySQL, Redis and MongoDB were in the library before this survey.

## Notes on what was added

- `url` is a module of its own; `http` keeps its own `encode` and `decode` and its URL reading,
  so its behavior did not change.
- `file` and `signal` add a few functions to the runtime (`runtime_std.h`); the rest is Uni.
  Signals reach the program through a pipe the signal handler writes to, so a listener waits in
  the event loop's `poll()` like a socket, on Linux and macOS alike.
- `sync` is written over `Mutex` and `Channel`, so it needed nothing new in the language.
- `signal` and `sync` are experimental modules ([stability](../stability.md)): their shape may
  change now that the runtime has `select` and other ways to wait.
- `select`, `RwLock` and `Atomic` are part of the language (SPEC.md section 21), not of `sync`:
  they hand out places to a value, or wait on several tasks at once, which needs the checker and
  the runtime.
- Each new parser (`url`, `csv`, `toml`, and the patterns, HTTP dates and zone files of `date`)
  has a target in `compiler/fuzz/targets` for `uni-fuzz parsers`.
