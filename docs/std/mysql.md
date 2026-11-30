# `mysql`: MySQL and MariaDB databases

> **Experimental.** This module is not covered by the stability guarantee yet and may change
> in a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import mysql` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

`import mysql` connects to MySQL (5.7 and later, 8.0 and 8.4) and MariaDB (10 and later) over
the network, runs SQL, and reads the rows back as typed values. The client protocol is written
in Uni ([`compiler/std/mysql.uni`](../../compiler/std/mysql.uni)) over [`net`](net.md), so no
client library is needed; TLS uses the system's OpenSSL, as `net` does.

Values reach SQL only through `?` placeholders. A statement with values is prepared on the
server and the values are sent apart from it, so they are never pasted into SQL text.

```uni
@experimental import mysql

async fn main(): Result<void> {
    const db = await mysql.connect("mysql://uni:secret@127.0.0.1:3306/shop")?
    await db.exec("create table notes (id int auto_increment primary key, title varchar(100))")?
    const added = await db.exec("insert into notes (title) values (?), (?)", [mysql.text("Groceries"), mysql.text("Call Ana")])?
    print("{added.count()} notes, the first is {added.last_insert_id()}")
    for row in await db.query("select id, title from notes where title like ?", [mysql.text("%o%")])? {
        print("{row.int("id")} {row.text("title")}")
    }
    await db.transaction(async (tx) => {
        await tx.exec("delete from notes where title = ?", [mysql.text("Groceries")])?
        await tx.exec("insert into notes (title) values (?)", [mysql.text("Shopping")])?
        return
    })?
    print(await db.query("select title from notes order by id")?)
    await db.close()
}
```

```
2 notes, the first is 1
1 Groceries
[title: Call Ana, title: Shopping]
```

The values, rows, changes and transactions are those of [`sql`](sql.md), and `Database`
implements `sql.Database` and `sql.Executor`, so code written for `sql` runs on MySQL, as on
SQLite and PostgreSQL.

## Async and blocking

A `Database` is a pool of connections to one server. In async code each operation is a task
that waits on the event loop: `await db.query(...)`. Many tasks may use one `Database` at once;
each statement takes a connection from the pool, opening one when none is free, up to
`max_connections`, and then waits for one to come back.

Every operation has a `_blocking` version, which waits on the current thread, for a `main` that
is not async, a `test` block or a closure given to `spawn`. These are `@blocking`. Both kinds may
share one `Database`.

## Functions

| | |
|---|---|
| `mysql.connect(url): Task<Result<Database>>` | Connects to the server a URL names, as below, and logs in, so that a wrong password shows here |
| `mysql.connect_blocking(url): Result<Database>` | The same, on this thread |
| `mysql.connect_with(config): Task<Result<Database>>`, `mysql.connect_with_blocking(config)` | The same from a `Config` |
| `mysql.parse_url(url): Result<Config>` | A `Config` from a URL, to change before `connect_with`; an error starts `invalid MySQL URL:` |
| `mysql.int(n)`, `mysql.real(x)`, `mysql.text(s)`, `mysql.blob(bytes)` | A `Value` to bind to a placeholder |
| `mysql.boolean(b)` | A `Bool`, sent as 1 or 0: MySQL's `BOOL` is a `TINYINT(1)` |
| `mysql.error_code(e): i64?` | The server's error number of an error, as 1062 for a duplicate key; `None` for other errors |
| `mysql.sqlstate(e): String?` | Its SQLSTATE, as `23000` |
| `mysql.is_duplicate_key(e): bool` | Whether an error is a duplicate key in a unique index (error 1062 or 1586) |
| `mysql.is_timeout(e): bool` | Whether an error is a time limit that ran out |

For NULL, write `mysql.Value.Null`. `mysql.Value`, `Row`, `Changes` and `Tx` are other names
for `sql.Value`, `sql.Row`, `sql.Changes` and `sql.Tx`, so `sql.text(s)` and the rest of
`sql`'s constructors work too.

## URLs

```
mysql://user:password@host:port/database?ssl-mode=required&connect-timeout=5000
```

`mariadb://` is the same. The port defaults to 3306, the user to `root`; the password and the
database may be left out. Characters with a meaning in URLs, such as `@`, `:` and `/` in a
password, are written as `%XX` (`%40`). An IPv6 address goes in brackets: `[::1]:3306`. The
parameters, all optional:

| Parameter | |
|---|---|
| `ssl-mode` | `disabled`, `preferred` (the default), `required`, `verify-ca` or `verify-identity`; see TLS below |
| `ssl-ca` | A PEM file of the certificates to trust for `verify-ca` and `verify-identity` |
| `connect-timeout` | Milliseconds that connecting, TLS and logging in may take together; 10000 if not given |
| `timeout` | Milliseconds each read and write of a statement may wait; 0, the default, for no limit. Past it the connection is closed |
| `query-timeout` | Milliseconds a statement may run; past it the client sends `KILL QUERY` (below). 0, the default, for no limit |
| `acquire-timeout` | Milliseconds a statement may wait for a connection when all are in use; 30000 if not given, 0 for ever |
| `idle-timeout` | Milliseconds a connection may wait unused in the pool before it is closed rather than used; 600000 (10 min) if not given |
| `max-lifetime` | Milliseconds a connection may live; then it is closed when next given back or taken; 3600000 (1 h) if not given |
| `max-connections` | The most connections the pool opens; 10 if not given |

Names may be written with `_` for `-` and in any case. An unknown parameter is an error, so a
misspelled one does not go unnoticed.

## `Config`

`Config { host, port, user, password, database, tls, ca_file, connect_timeout_ms, timeout_ms,
query_timeout_ms, max_connections, acquire_timeout_ms, idle_timeout_ms, max_lifetime_ms }`, all
`pub`, with the defaults above (`host` is `localhost`). `print(config)`
shows it as a URL without the password. The fields are named as in the other database clients:
`tls` is the `ssl-mode`, a `net.TlsMode` (`Disable`, `Prefer`, `Require`, `VerifyCa` or
`VerifyFull` for `verify-identity`), and `ca_file` is the `ssl-ca`.

```uni
var c = mysql.parse_url(url)?
c.max_connections = 2
const db = await mysql.connect_with(c)?
```

## `Database`

Copies of a `Database` share the pool. Close it when done.

| | |
|---|---|
| `db.exec(sql, params = [])` | Runs `sql` with `params` bound to its placeholders, in order, and gives `Result<Changes>`. Without parameters `sql` may hold several statements separated by `;`, as a schema script does |
| `db.query(sql, params = [])` | The rows, as `Result<List<Row>>`. With several statements, the rows of the first that gives any |
| `db.transaction<T>(body)` | Runs `body: fn(Tx): Task<Result<T>>` in a transaction on one connection: committed when it returns `Ok`, rolled back when it returns an error. Gives back what `body` returns: `T` is told by its `return`, `void` when it returns nothing, and may be written out, as in `db.transaction<i64>(...)` |
| `db.ping()` | Checks that the server answers |
| `db.server_version()` | As `8.0.36` or `10.11.6-MariaDB`, from the first login |
| `db.close()` | Closes the connections, saying goodbye; those in use close when their statement ends. From then on every operation on a copy gives an error, and closing a copy again is harmless. It takes the value, so using it afterwards is a compile error; copies see the close. Without `close`, the connections are closed when the last copy is dropped, without a goodbye to the server |
| `db.exec_blocking`, `query_blocking`, `transaction_blocking`, `ping_blocking`, `close_blocking` | The same on this thread; `transaction_blocking<T>` takes `body: fn(Tx): Result<T>` |

A connection that waited in the pool for more than ten seconds is checked with a ping before it
is used, since the server (or something in between) may have closed it; one that fails is
replaced by a new one. A connection whose statement failed in the network, ran out of time or was
cancelled is closed, not put back; the server then ends what it was doing and rolls back its
transaction. So a transaction whose task is cancelled is rolled back, and the pool goes on.

## `Tx`

What the body of a transaction is given: [`sql.Tx`](sql.md#executor-and-tx), with `exec`,
`query` and their `_blocking` versions. Its statements run on the transaction's connection, one
at a time. A statement on the `Database` inside the body runs on another connection, outside
the transaction, and with `max_connections` of 1 it would wait for the transaction to end.

## `Changes`

[`sql.Changes`](sql.md#changes): `c.count()` is how many rows the statements inserted, changed or
deleted (as in MySQL, an update that leaves a row as it was does not count it), and
`c.last_insert_id()` the `auto_increment` id the last insert made (for several rows at once, the
first's), or 0.

## `Row` and `Value`

[`sql.Row`](sql.md#row) and [`sql.Value`](sql.md#value): `row.int(name)`, `row.bool(name)`,
`row.text(name)`, `row.datetime(name)`, `row.json(name)` and the rest, the same ending in `_at`
for a position, and `print(row)` as `id: 1, title: Groceries`.
`enum Value { Null, Bool, Int, Real, Text, Blob }`.

## Types

Values come back the same whichever protocol carried them: a query without parameters uses
MySQL's text protocol, one with parameters the binary protocol.

| Column type | `Value` | |
|---|---|---|
| `TINYINT(1)`, which `BOOL` and `BOOLEAN` are | `Bool` | Any number but 0 is `true`, so keep other numbers in a plain `TINYINT` |
| `TINYINT`, `SMALLINT`, `MEDIUMINT`, `INT`, `BIGINT`, `YEAR`, signed or unsigned | `Int` | A `BIGINT UNSIGNED` above 9223372036854775807 is `Text` of its digits |
| `FLOAT`, `DOUBLE` | `Real` | A `FLOAT` as its shortest text reads: `0.1`, not `0.10000000149011612` |
| `DECIMAL` | `Text` | Its exact digits, as `12345.67`; `row.real` converts |
| `CHAR`, `VARCHAR`, `TEXT`, `ENUM`, `SET` | `Text` | utf8mb4; a `SET` as `x,y` |
| `BINARY`, `VARBINARY`, `BLOB`, and text in the `binary` character set | `Blob` | |
| `DATE` | `Text` | `2024-02-29` |
| `DATETIME`, `TIMESTAMP` | `Text` | `2024-03-09 14:05:00.250`, with as many fractional digits as the column has; a `TIMESTAMP` in the session's time zone. `row.datetime` reads it, as UTC since it names no zone |
| `TIME` | `Text` | `12:34:56`, or `-838:59:59` |
| `JSON` | `Text` | `row.json` reads it |
| `BIT` | `Int` | The bits as a number: `b'1010000001'` is 641 |
| `GEOMETRY` | `Blob` | MySQL's internal form: a 4-byte SRID and WKB |
| `NULL` | `Null` | |

Placeholders take `Bool` as 1 or 0, `Int` as a `BIGINT`, `Real` as a `DOUBLE`, `Text` as
utf8mb4 text, `Blob` as bytes and `Null` as NULL; the server converts them to the column's type,
as for a literal. Dates are given as text: `mysql.text("2024-02-29")`. `sql.datetime(d)` gives ISO 8601 with
an offset: MySQL 8.0.19 and later turn it into the session's time zone, while MariaDB drops the
offset.

## TLS

| `ssl-mode` | `Config.tls` | TLS | Certificate |
|---|---|---|---|
| `disabled` | `Disable` | Never | |
| `preferred` | `Prefer` | When the server offers it | Not checked |
| `required` | `Require` | Always, or no connection | Not checked |
| `verify-ca` | `VerifyCa` | Always | Signed by a trusted certificate: those in `ssl-ca`, or the system's (or `SSL_CERT_FILE`) |
| `verify-identity` | `VerifyFull` | Always | As `verify-ca`, and made for the host connected to |

`preferred` and `required` protect against listening but not against a machine in between that
pretends to be the server; use `verify-identity` where that matters. MySQL 8 makes itself a
certificate that no one has signed, so `verify-ca` needs that certificate (or the one that signed
it) in `ssl-ca`.

## Logging in

| Plugin | With TLS | Without TLS |
|---|---|---|
| `mysql_native_password` | Yes | Yes |
| `caching_sha2_password`, MySQL 8's default | Yes: a SHA-256 scramble when the server has the password cached, else the password itself | Yes: the scramble, else the password encrypted with the server's RSA key (OAEP) |
| `sha256_password` | Yes: the password | Yes: the password encrypted with the server's RSA key |
| `mysql_clear_password` | Yes: the password | No: refused, so the password never travels in clear |
| `client_ed25519`, `parsec`, `mysql_old_password`, Kerberos and others | No | No |

The server may ask again with another plugin (an auth switch), as MySQL 8 does for a user with
`mysql_native_password`; that is followed. Without TLS the RSA key is the one the server sends,
so a machine in between could send its own; this is the protection `preferred` gives anyway.

## Errors

Operations give a `Result`, whose message says what failed:

- `cannot run "insert into notes ...": Duplicate entry 'a' for key 'title' (error 1062, SQLSTATE
  23000)`, with the start of the statement, the server's message, its error number and its
  SQLSTATE, which `mysql.error_code` and `mysql.sqlstate` read back.
- `cannot run "select ? + ?": 1 value was given for 2 placeholders`.
- `cannot log in to MySQL at db.example.com:3306 as "ana": Access denied for user 'ana'@'10.0.0.5'
  (using password: YES) (error 1045, SQLSTATE 28000)`, and the same start for TLS problems and
  plugins that are not supported.
- `cannot connect to db.example.com:3306: Connection refused`, as from `net`.
- An operation past its time limit ends in `timed out`, which `mysql.is_timeout(e)` (and
  `net.is_timeout(e)`) recognizes.
- **Time limits.** Every connection has TCP keep-alive, so a server that vanishes is noticed
  within about two minutes even with no limit set. A statement past `query_timeout_ms` is
  stopped with `KILL QUERY` and its connection id, sent from a second connection; it fails with
  error 1317 and an error `mysql.is_timeout` recognizes, and its connection stays in the pool.
  If it has not stopped within `connect_timeout_ms` more, the connection is closed. A
  connection that waited over 10 s in the pool is checked with a ping before use, and one that
  waited `idle_timeout_ms` or lived `max_lifetime_ms` is closed instead.
- `the database is closed`, for any operation after `close`.
- `cannot read the MySQL URL: ...`, naming what is wrong but never the password.

## Notes

- `localhost` is reached over TCP, not through MySQL's Unix socket.
- Several statements in one `exec` work only without parameters: the server prepares one
  statement at a time.
- MySQL 8 gives a placeholder that is not compared with a column the type `VARCHAR` when the
  statement is prepared, so `select ?` with a `Blob` comes back as `Text`; write
  `select cast(? as binary)`. Inserting a `Blob` into a `BLOB` column keeps its bytes on every
  server.
- `LOAD DATA LOCAL INFILE` is not supported, and the client never offers it, so a server cannot
  ask it for local files.
- Packets of 16 MB and more are split and joined as the protocol says; the server's
  `max_allowed_packet` limits how large a value can be.

## MariaDB

- MariaDB's version arrives as `5.5.5-10.11.6-MariaDB`; `server_version()` drops the `5.5.5-`.
- Users get `mysql_native_password` unless they ask for another plugin; `ed25519` and `parsec`
  are not supported.
- A MariaDB `JSON` column is `LONGTEXT`, so it is `Text` as on MySQL.
- A fresh MariaDB has anonymous users for `localhost`, which win over `'ana'@'%'` when connecting
  from the same machine, so the login fails; drop them (`DROP USER ''@'localhost'`), or create
  `'ana'@'localhost'` too.

## Old names

`mysql.open(url)` and `open_blocking` still work and warn (W0002), and `uni fix` writes
`mysql.connect` and `connect_blocking`; see [api-guidelines.md](api-guidelines.md). These
changed without an old name kept:

| Before | Now |
|---|---|
| `mysql.connect(config)`, `connect_blocking(config)` | `mysql.connect_with(config)`, `connect_with_blocking(config)`: `connect` takes the URL, as in the other clients |
| `Config.ssl_mode` (a `mysql.SslMode`), `Config.ssl_ca` | `Config.tls` (a `net.TlsMode`), `Config.ca_file` |
| `SslMode.Disabled`, `Preferred`, `Required`, `VerifyCa`, `VerifyIdentity` | `net.TlsMode.Disable`, `Prefer`, `Require`, `VerifyCa`, `VerifyFull` |
| Errors starting `cannot read the MySQL URL:` | `invalid MySQL URL:` |
