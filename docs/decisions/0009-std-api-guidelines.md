# 0009: The standard library follows written API guidelines, and postgres, mysql, redis and bson become stable

- Status: accepted
- Date: 2026-12-01
- Changes: [docs/std/api-guidelines.md](../std/api-guidelines.md); SPEC.md section 13
  (§13/db-clients, the `process`, `net`, `http`, database and `signal` tables) and section 14
  (§14/experimental-std); `compiler/tests/std_api.rs`; [stability.md](../stability.md)

## Context

1.0 will promise the standard library's names and signatures. The modules were written one at
a time, and an audit of every public item against what most modules did found these
differences. Each was something a reader could not guess from another module.

| Area | What differed | Now |
|---|---|---|
| Opening a database | `postgres` and `redis`: `connect(url)`, `open(config)`; `mysql`: `open(url)`, `connect(config)`; `mongodb`: `connect(url)` only | All four: `connect(url)`, `connect_with(config)`, each with `_blocking` |
| Reading a database URL | `postgres.config(text)`; the others `parse_url(url)` | `parse_url` everywhere |
| URL errors | `cannot read the PostgreSQL URL:`, `cannot read the MySQL URL:`, `bad Redis URL:`, `invalid MongoDB URL:` | `invalid <server> URL:`, as `invalid JSON`, `invalid URL` |
| Config type | `mongodb.Options`; the others `Config` | `mongodb.Config` |
| TLS fields | `sslmode: String` + `sslrootcert`; `ssl_mode: SslMode` + `ssl_ca`; `tls: bool` + `verify` + `ca_file`; `tls: bool` + `tls_allow_invalid_certificates` + `tls_allow_invalid_hostnames` + `tls_ca_file` | `tls: net.TlsMode` (`Disable`, `Prefer`, `Require`, `VerifyCa`, `VerifyFull`) and `ca_file` in all four |
| Pool options | `max_connections`, `acquire_timeout_ms`, `idle_timeout_ms` in three; MongoDB `max_pool_size` (default 100), `wait_queue_timeout_ms`, `max_idle_time_ms` | The first names, defaults 10, 30 s, 10 min, 1 h; MongoDB's URL keeps `maxPoolSize` and the rest |
| Timeouts | Redis `timeout_ms` covered connecting and each read; the others had `connect_timeout_ms` | Redis gains `connect_timeout_ms` |
| User and name | `user` in two, `username` in two; `application_name`, `name`, `app_name` | `user`; `app_name` |
| `ping` | `mysql` and `redis` only | Also `postgres` and `mongodb` |
| Classifiers | `is_timeout` missing in `http` and `sqlite`; `is_duplicate_key` only in `mongodb` | `is_timeout` in every module that waits on the network or another program; `is_duplicate_key` in `sqlite`, `postgres`, `mysql`, `mongodb` |
| Messages | `receive` on channels, WebSockets and PostgreSQL listeners; `next` on Redis subscribers and signal listeners | `receive`, `receive_blocking`, `try_receive` |
| Questions | `Response.ok()` (which reads as `Result.ok()`), `Status.success()`, `Logger.enabled(level)` | `is_success()`, `is_enabled(level)` |
| `as_` and `to_` | `bson.Value.as_f64` where `json` says `as_number`; `toml.Value.as_date(): Result` parses | `as_number`; `to_date` |
| Async pairs | `process.run` and `output` were `@blocking` while every other wait for a program was async; `net.Listener.accept_plain` and `handshake` had no `_blocking` | `run`, `output` async with `run_blocking`, `output_blocking`; `accept_plain_blocking`, `handshake_blocking` |
| Parameter names | `net.Listener.accept(..., handshake_ms)` | `handshake_timeout_ms` |
| Bytes | `http.send(..., body: str)`; `Client.send(..., body: [u8])` | `[u8]` in both |
| Duplicates | `http.encode`, `http.decode` repeated `url.encode`, `url.decode_form` | Deprecated |
| `close` | `signal.Listener.close(self)` | `close(own self)`, as everywhere |

What already agreed was written down as the guidelines: `parse` gives a `Result` in every
module, durations are `i64` milliseconds, bytes go in as `[u8]` and out as `List<u8>`, text
goes in as `str`, errors are plain `Error` values with classifiers, options are structs with
defaults.

## Decision

- **The guidelines** are [docs/std/api-guidelines.md](../std/api-guidelines.md): naming,
  errors, options, resources, async and blocking, and data.
- **Every difference above was fixed.** Each renamed function, method or type stays as an
  alias with `@deprecated(..., replace: ...)`, so `uni fix` rewrites programs; the stability
  test package `std_renames` checks that it does. A deprecated type alias now warns where it
  is used (it did not before). E0704 and E0101 name the `_blocking` version of an async call
  made outside async code.
- **A test checks what a machine can**, `compiler/tests/std_api.rs`, from the signatures in
  the search index `uni doc --std` writes; an exception is listed there with its reason.
- **One shared `Config` shape, not a shared struct.** The database clients keep their
  fields flat, named alike, and the test compares their names, types and defaults.
- **Graduation.** `postgres`, `mysql`, `redis` and `bson` are no longer experimental;
  `mongodb`, `template`, `signal`, `sync`, `bench` and `dev` stay so.

| Module | Decision | Why |
|---|---|---|
| `postgres` | Stable | Follows the guidelines; implements `sql.Database`; tested in CI against PostgreSQL 16 with every login and TLS mode, and fuzzed |
| `mysql` | Stable | The same, against MySQL 8 in CI and MariaDB 10.11 |
| `redis` | Stable | Follows the guidelines; tested against Redis with ACL users, passwords and TLS; `Reply` covers every RESP3 type (verbatim strings are `Bulk`, blob errors `Error`, attributes are passed over), so it needs no new variant; new commands are additions |
| `bson` | Stable | Fixed by the BSON specification: `Value` has a variant for each of its 21 types, deprecated ones included; checked against the specification's corpus and fuzzed |
| `mongodb` | Experimental | Only a fake server tested it here; real servers only in CI. Its API now follows the guidelines; it can graduate after more use |
| `sync` | Experimental | The runtime's concurrency primitives (channel `select` and timeouts, `RwLock`, atomics) are changing now; a timed `acquire` should follow what they settle on |
| `signal` | Experimental | Unix only, and how listeners are made may change as the runtime gains other ways to wait |
| `template` | Experimental | Its template syntax is a small language that is not settled |
| `bench`, `dev` | Experimental | They belong to tools that are still changing |

## Alternatives

- **A shared `sql.PoolOptions` struct**, nested as `Config { pool: ... }`. Redis and MongoDB
  are not SQL and would import `sql` for it, and every literal gains a level. Flat fields
  checked by a test give the same predictability.
- **A `Duration` type** instead of `_ms` integers. Every module already used milliseconds, and
  a type would change hundreds of signatures for little gain; it can come later as an addition.
- **Error types per module** (`postgres.Error`) instead of classifiers. They would make `?`
  across modules need conversions; classifiers keep one `Error`.
- **Renaming `mysql.connect(config)` with an alias.** The name now takes a URL, so it cannot
  also keep the old meaning; the change is listed instead.

## Consequences

These break programs without an alias, since a field, a parameter or a signature cannot keep
an old name; each module's page lists them under "Old names":

- Database `Config` fields: `sslmode`, `sslrootcert`, `application_name` (postgres);
  `ssl_mode`, `ssl_ca`, `mysql.SslMode` (mysql); `tls: bool`, `verify`, `username`, `name`
  (redis); `username`, `tls: bool`, `tls_allow_invalid_*`, `tls_ca_file`, `max_pool_size`,
  `wait_queue_timeout_ms`, `max_idle_time_ms`, `Client.options` (mongodb). MongoDB's default
  pool is 10 connections, not 100.
- `mysql.connect(config)` takes a URL; a `Config` goes to `connect_with`.
- `process.run` and `process.output` give tasks; code that is not async calls `_blocking`.
- `http.send` and `send_blocking` take `[u8]`.
- `net.Listener.accept`'s named argument `handshake_ms` is `handshake_timeout_ms`.
- `signal.Listener.close` takes the listener.
- URL error messages start `invalid <server> URL:`.

With deprecated aliases: `postgres.open`, `open_blocking`, `config`; `mysql.open`,
`open_blocking`; `redis.open`, `open_blocking`, `Subscriber.next`, `next_blocking`;
`mongodb.Options`; `signal.Listener.next`, `next_blocking`, `try_next`; `http.Response.ok`;
`process.Status.success`; `log.Logger.enabled`; `bson.Value.as_f64`; `toml.Value.as_date`;
and, without `replace` since the new name is in another module, `http.encode` and
`http.decode`. They are removed in a later minor release.

The concurrency primitives added at the same time (decision 0008: `ch.receive_timeout(ms)`
with `_blocking`, `ch.is_closed()`, `RwLock`, `Atomic`) were checked against the guidelines
and agree with them. One difference is kept and written down: a channel has a separate
`receive_timeout(ms)`, while a Redis subscriber's `receive(timeout_ms)` takes the limit as a
parameter, since it limits each read of its connection.

Programs that use `postgres`, `mysql`, `redis` or `bson` no longer need `@experimental` or
`[features] experimental`, and from 1.0 those modules are covered by the stability guarantee.
