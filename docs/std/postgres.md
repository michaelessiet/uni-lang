# `postgres`: PostgreSQL databases

`import postgres` connects to PostgreSQL servers, runs SQL with values bound to `$1`, `$2`
placeholders, and reads the rows back as typed values. It is written in Uni
([`compiler/std/postgres.uni`](../../compiler/std/postgres.uni)) over [`net`](net.md): it
speaks the server's protocol (version 3) itself and needs no libpq. TLS uses the system's
OpenSSL, as `net` does.

A `Database` is a pool of connections. It opens them as they are needed, up to
`max_connections`, so several tasks can run statements at once, each on a connection of its
own. Its values, rows and transactions are those of [`sql`](sql.md), and it implements
`sql.Database`, so code written for `sql` runs on PostgreSQL and on SQLite alike.

Values reach the server apart from the statement, never pasted into its text, so SQL
injection cannot happen through values.

```uni
import os
import postgres
import sql

async fn main(): Result<void> {
    const db = await postgres.connect(os.env("DATABASE_URL") ?? "postgres://postgres@localhost/postgres".copy())?
    await db.exec("drop table if exists notes; create table notes (id serial primary key, title text not null, at timestamptz default now())")?
    const added = await db.query("insert into notes (title) values ($1) returning id", [sql.text("Groceries")])?
    print("note {added[0].int("id")}")
    const gone = await db.transaction(async (tx) => {
        await tx.exec("insert into notes (title) values ($1), ($2)", [sql.text("Taxes"), sql.text("Tea")])?
        const c = await tx.exec("delete from notes where title = $1", [sql.text("Groceries")])?
        return c.count()
    })?
    print("{gone} removed")
    for row in await db.query("select id, title from notes where title like $1 order by id", [sql.text("T%")])? {
        print("{row.int("id")} {row.text("title")}")
    }
    const bad = await db.exec("insert into notes (title) values (null)")
    print(postgres.sqlstate(bad.err()!))
    await db.exec("drop table notes")?
    await db.close()
}
```

```
note 1
1 removed
2 Taxes
3 Tea
Some("23502")
```

## Connecting

`postgres.connect(url)` takes a URL or libpq's `key=value` words:

```
postgres://user:password@host:5432/database?sslmode=require&application_name=web
host=localhost port=5432 user=app password='it\'s secret' dbname=shop sslmode=verify-full
```

Parts of a URL may be `%`-escaped, and an IPv6 address is written in brackets,
`postgres://app@[::1]/shop`. The port defaults to 5432, the user to `postgres`, and the
database to the user's name. Besides `host`, `port`, `user`, `password`, `dbname`,
`sslmode`, `sslrootcert`, `application_name` and `connect_timeout` (in seconds, as in libpq),
the options may be `connect_timeout_ms`, `timeout_ms`, `query_timeout_ms`, `max_connections`,
`acquire_timeout_ms`, `idle_timeout_ms`, `max_lifetime_ms` and `password_without_tls`. Any other name is a run-time
setting sent to the server when connecting, as `search_path=app`, `TimeZone=UTC` or
`statement_timeout=5000`; the server refuses names it does not know. Other options only libpq
uses for files (`sslcert`, `passfile`, ...) are an error. Only TCP is supported, not Unix
sockets, and one host.

Or fill a `postgres.Config` and call `postgres.connect_with(config)`. Its fields are named as in
the other database clients (`mysql`, `redis`, `mongodb`); the URL option each one comes from
is given beside it:

| `Config` field | Default | |
|---|---|---|
| `host` | `"localhost"` | A name or an address |
| `port` | `5432` | |
| `user` | `"postgres"` | |
| `password` | `""` | |
| `database` | `""` | Empty for the one named like the user |
| `tls` | `net.TlsMode.Prefer` | `sslmode`; see TLS below |
| `password_without_tls` | `false` | `password_without_tls=true`: whether the password may go in clear text or as MD5 on a connection without TLS; see Signing in |
| `ca_file` | `""` | `sslrootcert`: a PEM file of the certificates to trust for `VerifyCa` and `VerifyFull`, instead of the system's |
| `app_name` | `""` | `application_name`: shown in `pg_stat_activity` |
| `connect_timeout_ms` | `10000` | How long connecting and signing in may take; 0 for no limit |
| `timeout_ms` | `0` | How long each read or write may wait once connected; past it the connection is closed. 0 for no limit |
| `query_timeout_ms` | `0` | How long a statement may run; past it the client sends a cancel request (below). 0 for no limit |
| `max_connections` | `10` | The most connections the pool holds open at once |
| `acquire_timeout_ms` | `30000` | How long a statement may wait for a connection when all are in use; then an error `postgres.is_timeout` recognizes. 0 waits for ever |
| `idle_timeout_ms` | `600000` (10 min) | How long a connection may wait unused in the pool before it is closed rather than used |
| `max_lifetime_ms` | `3600000` (1 h) | How long a connection may live; then it is closed when next given back or taken |
| `settings` | empty | `Map<String, String>` of settings sent when connecting |

`connect` and `connect_with` open one connection at once, so a wrong address or password is an error
there and not at the first query.

## Signing in

Each way PostgreSQL asks for: SCRAM-SHA-256 (the default since PostgreSQL 14), MD5, a
password in clear, and no password (`trust`). SCRAM is done without channel binding. Its
password goes through SASLprep as far as it can without Unicode tables: other kinds of space
become a plain space and characters that mean nothing are dropped, but there is no Unicode
normalization, so a password that normalization would change, such as one with a decomposed
accent, may be refused. Kerberos, GSSAPI and SSPI are not supported.

A password in clear, or as MD5 (which can be replayed to the server and guessed at offline),
is sent only over TLS. On a connection without it, because `sslmode` is `disable` or because
the server did not offer TLS to `prefer`, a server that asks for one is refused: anyone on the
way could be pretending to be the server just to be sent the password. Set
`password_without_tls=true` (`Config.password_without_tls`) to send it anyway, on a network
you trust. SCRAM is always allowed, since it never sends the password, and the server must
prove that it knows the password too before the client takes the login as done. (Earlier
versions sent any password without TLS, as libpq does, and took a SCRAM login the server ended
without its proof; see decision 0029.)

SCRAM's salted password (PBKDF2, thousands of rounds of SHA-256, a few hundred milliseconds)
is worked out on a thread of its own in the async functions, so other tasks go on meanwhile,
and a pool keeps it for the salt and iteration count the server gives: only the pool's first
connection pays for it.

## TLS

`sslmode` says whether to use TLS, as in libpq; in a `Config` it is `tls`, a `net.TlsMode`:

| `sslmode` | `tls` | TLS | Certificate checked |
|---|---|---|---|
| `disable` | `Disable` | Never | |
| `allow`, `prefer` (the default) | `Prefer` | When the server offers it | No |
| `require` | `Require` | Always: an error if the server does not offer it | No: the connection is encrypted, but the server is not proved to be who it says |
| `verify-ca` | `VerifyCa` | Always | Signed by a trusted authority: the system's, `SSL_CERT_FILE`, or `sslrootcert` (`ca_file`) |
| `verify-full` | `VerifyFull` | Always | The same, and valid for the host name, which is also sent in the handshake (SNI) |

For a server whose certificate a private authority signed, name that authority's certificate
file in `sslrootcert` (or `SSL_CERT_FILE`), then use `verify-full`. Client certificates are not
supported.

## Time limits and the pool

Every connection has TCP keep-alive, so a server that vanishes without closing the connection
is noticed within about two minutes even with no time limit set.

- **Connecting** may take `connect_timeout_ms` (10 s) for each step: connecting (the name
  lookup included), TLS, and each round of signing in.
- **A statement** may run `query_timeout_ms` (no limit by default). Past it the client opens a
  second connection and sends PostgreSQL a cancel request for the statement, which then fails
  with SQLSTATE 57014 and an error `postgres.is_timeout` recognizes; the connection stays in the
  pool. If the server does not answer within `connect_timeout_ms`, the connection is closed.
  The server's own `statement_timeout` setting (`?statement_timeout=5000`) does the same from
  the server's side.
- **Each read or write** may wait `timeout_ms` (no limit). It is the bluntest limit: a long
  query that sends nothing for that long fails, and its connection is closed.
- **Waiting for a connection** when all `max_connections` are in use may take
  `acquire_timeout_ms` (30 s). Connections that come free go to the tasks and threads waiting
  in the order they asked.
- **Kept connections** are closed rather than used once they have waited `idle_timeout_ms`
  (10 min) or lived `max_lifetime_ms` (1 h), so a pool follows a server that was restarted or
  failed over. A connection is given back only in a clean state: one left inside a
  transaction, or whose task was cancelled mid-statement, is closed.

## Async and blocking

Every operation is async and returns a task, which waits on the event loop: `await
db.query(...)`. Each has a `_blocking` version, `@blocking`, for code that is not async, such
as a plain `main`, a `test` or a closure given to `spawn`. Both kinds may use the same pool.

## Functions

| | |
|---|---|
| `postgres.connect(url): Task<Result<Database>>` | Reads `url` with `parse_url` and opens a pool; `connect_blocking` waits on this thread |
| `postgres.connect_with(c: Config): Task<Result<Database>>` | A pool on the server `c` names; `connect_with_blocking` |
| `postgres.parse_url(text): Result<Config>` | Reads a URL or `key=value` words; an error starts `invalid PostgreSQL URL:` |
| `postgres.is_timeout(e: Error): bool` | Whether an error is a time limit that ran out: `query_timeout_ms`, `acquire_timeout_ms` or `timeout_ms` |
| `postgres.is_duplicate_key(e: Error): bool` | Whether an error is a unique index or constraint broken (SQLSTATE 23505) |
| `postgres.sqlstate(e: Error): String?` | The SQLSTATE of an error from the server, as `"23505"`, or `None` |
| `postgres.int(n)`, `real(x)`, `text(s)`, `blob(bytes)`, `boolean(b)` | The same as `sql.int` and the others |
| `postgres.Scram` | The client side of a SCRAM-SHA-256 login: `Scram.new(user, password, nonce)`, `s.client_first()`, `s.client_final(server_first)`, `s.verify(server_final)`; for tests and other protocols |

`postgres.Value`, `Row`, `Changes` and `Tx` are `sql.Value`, `sql.Row`, `sql.Changes` and
`sql.Tx`; [sql.md](sql.md) lists their methods.

## `Database`

A pool of connections. Copies refer to the same pool. Close it when done.

| | |
|---|---|
| `db.exec(sql, params = [])` | Runs `sql` with `params` bound to `$1`, `$2`, ... Without `params`, `sql` may hold several statements separated by `;`, such as a schema, which run in turn. Gives `Result<Changes>`; `c.count()` is the rows inserted, changed or deleted |
| `db.query(sql, params = [])` | The rows of one statement, as `Result<List<Row>>` |
| `db.transaction<T>(body)` | Runs `body: fn(Tx): Task<Result<T>>` in a transaction on one connection: committed when it returns `Ok`, rolled back when it returns an error. Gives back what `body` returns. If a statement in it failed, PostgreSQL has rolled it back even when `body` returns `Ok`, and `transaction` gives an error |
| `db.listen(channel): Task<Result<Listener>>` | Waits for `NOTIFY` on `channel`, on a connection of its own outside the pool |
| `db.notify(channel, payload = "")` | Sends a notification |
| `db.ping()` | Checks that the server answers, on a connection from the pool |
| `db.close()` | Closes the connections, saying goodbye; those in use close when their statement ends. Afterwards every operation on a copy is an error. It takes the value, so using it afterwards is a compile error; copies see the close. Without `close`, the connections are closed when the last copy is dropped, without a goodbye to the server |
| `db.config(): Config` | The settings of the pool |
| `db.exec_blocking`, `query_blocking`, `transaction_blocking`, `listen_blocking`, `notify_blocking`, `ping_blocking`, `close_blocking` | The same on this thread; `transaction_blocking<T>` takes `body: fn(Tx): Result<T>` |

`T` is what the body returns, `void` when it returns nothing, and may be written out:
`db.transaction<i64>(...)`. Through `sql.Database` the body returns `Result<void>`.

`Changes.last_insert_id()` is always 0: PostgreSQL does not tell the id of a new row. Write
`insert ... returning id` and `query` it.

Inside the body of a transaction use `tx`, not `db`: the transaction holds one connection, and
a statement on `db` takes another, which waits if the pool has none left. A connection left
inside a transaction by a plain `db.exec("begin")` is closed, not kept for others.

## `Listener` and `Notification`

| | |
|---|---|
| `l.receive(): Task<Result<Notification?>>` | The next notification, waiting for it; `None` once the listener is closed |
| `l.listen(channel)`, `l.unlisten(channel)` | Listens on another channel too, or stops; also while another task or thread waits in `receive`, which gives way for it |
| `l.close()` | Closes its connection now, for every copy; it takes `l`. A listener that is dropped is closed with its last copy |
| `l.receive_blocking()`, `listen_blocking`, `unlisten_blocking` | On this thread |
| `Notification { channel, payload, pid }` | What `NOTIFY` sent, and the server process that sent it |

## Types

Columns come back in PostgreSQL's text form and are read by their type:

| PostgreSQL | `sql.Value` |
|---|---|
| `boolean` | `Bool` |
| `smallint`, `integer`, `bigint`, `oid` | `Int` |
| `real`, `double precision` | `Real`; `NaN` and `Infinity` too |
| `numeric` | `Text`, exact: `"12.50"`; `row.real` reads it as a number, `row.int` takes its whole part (the nearest `i64` beyond that range) |
| `text`, `varchar`, `char`, `name` | `Text` (`char(n)` keeps its padding) |
| `bytea` | `Blob` |
| `date`, `timestamp`, `timestamptz`, `time`, `interval` | `Text` in ISO form, as `2024-03-09 13:05:00.25+00`; `row.datetime(name)` reads the first three as a `date.DateTime` (to the millisecond) |
| `json`, `jsonb` | `Text`; `row.json(name)` reads it |
| `uuid` | `Text` |
| arrays, ranges, geometric and other types | `Text`, as PostgreSQL writes them: `{1,2,3}` |
| NULL | `Null` |

Values bound to placeholders go as:

| `sql.Value` | Sent as |
|---|---|
| `Null` | NULL |
| `Bool` | `boolean` |
| `Int` | `bigint`; PostgreSQL compares and stores it into other integer and numeric columns |
| `Real` | `double precision` |
| `Text` | Text with no type, which the server reads as the column or operator needs: a date, a number, JSON, a UUID |
| `Blob` | `bytea`, in binary |

So `select $1` with `sql.text("5")` gives the text `5`, and `where at > $1` with
`sql.datetime(d)` compares timestamps. Write a cast where the server cannot tell:
`$1::date`. The connection sets `client_encoding` to UTF8 and `DateStyle` to ISO; the time
zone is the server's unless a `TimeZone` setting is given.

## Errors

Operations give a `Result`, whose message says what failed. An error from the server gives its
message, SQLSTATE, the position in the statement, its detail and hint:

```
cannot run "select * from nobody": relation "nobody" does not exist (SQLSTATE 42P01, at character 15)
cannot run "insert into notes (title) values ($1)": duplicate key value violates unique constraint "notes_title_key" (SQLSTATE 23505). Detail: Key (title)=(Tea) already exists.
cannot run "select nme from notes": column "nme" does not exist (SQLSTATE 42703, at character 8). Hint: Perhaps you meant to reference the column "notes.title".
cannot sign in to PostgreSQL at localhost:5432 as "app": password authentication failed for user "app" (SQLSTATE 28P01)
cannot connect to PostgreSQL at localhost:5432: the server does not offer TLS, which sslmode=require asks for
```

`postgres.is_timeout(e)` tells whether an error is a time limit that ran out (any of those
above). `postgres.sqlstate(e)` gives the code alone, to tell kinds of errors apart, as `"23505"`
(unique violation, which `postgres.is_duplicate_key(e)` also tells) or `"40001"` (serialization
failure, worth running again). Network errors
are those of `net`, and `net.is_timeout(e)` recognizes a read or write that ran past
`timeout_ms`; the connection is then closed and the pool opens another. Notices from the
server (`RAISE NOTICE`) are not errors and are dropped.

## Notes

- A statement sent on a kept connection that the server had closed (after a restart, say) is
  sent again on a new connection, once: when nothing at all came back before the connection
  ended, or when the first thing that came was the server ending the session (a FATAL error
  of SQLSTATE class 57P, as on a shutdown or `pg_terminate_backend`). A statement whose read
  ran past `timeout_ms` is never sent again, since the server may still be running it. A kept
  connection that waited in the pool for more than ten seconds is checked with an empty
  exchange before it is used, and replaced when it does not answer.
- `COPY ... FROM STDIN` is refused, and `COPY ... TO STDOUT` gives no rows; use `insert` and
  `select`.
- Prepared statements are not kept: each statement is parsed by the server each time.
- A task cancelled during a statement leaves its connection in an unknown state, so the pool
  closes that connection. A transaction whose task is cancelled is rolled back that way: the
  server ends it when its connection closes, and the pool goes on with the others. A task
  cancelled while it waits for a connection, while one is being opened, or just as one came
  free for it, gives its place in the pool back.

## Old names

These still work and warn (W0002), and `uni fix` writes the new name; see
[api-guidelines.md](api-guidelines.md).

| Old | New |
|---|---|
| `postgres.open(config)`, `open_blocking` | `postgres.connect_with(config)`, `connect_with_blocking` |
| `postgres.config(text)` | `postgres.parse_url(text)` |
| `Config.sslmode` (text), `sslrootcert`, `application_name` | `Config.tls` (a `net.TlsMode`), `ca_file`, `app_name`. Fields cannot keep an old name, so these were renamed outright |
