# `sql`: what SQL databases have in common

`import sql` holds the types every SQL database module shares: the `Value` bound to a
placeholder or read from a column, the `Row` of a result, the `Changes` a statement made, the
`Tx` a transaction body is given, and the interfaces `Database` and `Executor` that the
drivers implement. Written in Uni ([`compiler/std/sql.uni`](../../compiler/std/sql.uni)).

[`sqlite`](sqlite.md) and [`postgres`](postgres.md) implement it: their `Value`, `Row`,
`Changes` and `Tx` are the ones here, and their `Database` types implement `sql.Database`
and `sql.Executor`. So a function written for `Box<any sql.Database>` runs on either.

```uni
import sql
import sqlite

// Works on any database: SQLite, PostgreSQL, or another driver of `sql.Database`.
async fn add_note(db: Box<any sql.Database>, title: str): Result<i64> {
    await db.transaction(async (tx) => {
        await tx.exec("insert into notes (title) values (?)", [sql.text(title)])?
        await tx.exec("update notes set title = upper(title) where title = ?", [sql.text(title)])?
    })?
    const rows = await db.query("select count(*) as n from notes")?
    return rows[0].int("n")
}

async fn main(): Result<void> {
    const lite = await sqlite.open(":memory:")?
    await lite.exec("create table notes (id integer primary key, title text)")?
    const db: Box<any sql.Database> = Box.new(lite)
    print(await add_note(db.copy(), "Groceries")?)
    print(await add_note(db.copy(), "Taxes")?)
    await db.close()
}
```

```
1
2
```

## Placeholders

Values reach SQL only through placeholders, never by pasting them into the text. Each
database keeps its own way of writing them, and `sql` does not rewrite statements:

| Database | Placeholders |
|---|---|
| SQLite, MySQL | `?`, taking the values in order |
| PostgreSQL | `$1`, `$2`, ..., by number; `$1` may appear twice |

For one text that runs on both, write `?` and pass PostgreSQL `sql.numbered(text)`, which
numbers them: `sql.numbered("select ? + ?")` is `select $1 + $2`. A `?` inside quotes, a
quoted name or a comment stays as it is. (`?` is also an operator on PostgreSQL's `jsonb`,
which is why nothing does this on its own.)

## Async and blocking

As in every database module, the methods without a suffix are async and give tasks:
`await db.query(...)`. Each has a `_blocking` version, `@blocking`, for code that is not
async. Through the interfaces too: `sql.Database` declares both kinds.

## Functions

| | |
|---|---|
| `sql.int(n)`, `sql.real(x)`, `sql.text(s)`, `sql.blob(bytes)`, `sql.boolean(b)` | A `Value` to bind to a placeholder |
| `sql.datetime(d: date.DateTime)` | The moment as ISO 8601 text, `2024-03-09T14:05:00.250+01:00`, which databases read as a timestamp |
| `sql.json(v: json.Value)` | The JSON text of a value |
| `sql.optional(v: Value?)` | The value, or NULL for `None` |
| `sql.numbered(text): String` | `?` placeholders written `$1`, `$2`, ... |

For NULL, write `sql.Value.Null`.

## `Value`

`enum Value { Null, Bool(bool), Int(i64), Real(f64), Text(String), Blob(List<u8>) }`: a value
in a column, or one bound to a placeholder. A database without booleans (SQLite) stores
`Bool` as 1 or 0. Dates and times, decimals, JSON and the like are `Text`.

| | |
|---|---|
| `v.is_null()` | |
| `v.as_bool(): bool?`, `v.as_int(): i64?`, `v.as_real(): f64?`, `v.as_text(): String?`, `v.as_blob(): List<u8>?` | The value when it is of that type; `as_bool` also takes an integer, `as_real` an integer |
| `print(v)` | `NULL`, `true`, the number, the text, or a blob as `x'0a1b'` |

## `Row`

A row of a query's result. Typed getters take the column's name, or, ending in `_at`, its
position from 0. They convert as SQLite does: NULL is 0, `false`, empty text or no bytes; a
real gives its whole part as an integer; text is read as a number (and as a boolean from
`t`, `true`, `yes`, `on` or a number other than 0); numbers give their text. As an integer,
text gives the whole number it starts with, so a decimal such as PostgreSQL's and MySQL's
`NUMERIC` `12.75` gives 12; a number beyond `i64`, text or real, gives the nearest `i64`. Naming a column
the row does not have stops the program, with the names of the ones it has.

| | |
|---|---|
| `row.bool(name)`, `row.int(name)`, `row.real(name)`, `row.text(name)`, `row.blob(name)` | A column's value, converted |
| `row.is_null(name)` | Whether it is NULL |
| `row.datetime(name): Result<date.DateTime>` | Its text read by `date.parse`; an error for NULL or other text |
| `row.json(name): Result<json.Value>` | Its text read as JSON; NULL is `null` |
| `row.bool_at(i)`, `int_at`, `real_at`, `text_at`, `blob_at`, `is_null_at`, `datetime_at`, `json_at` | The same by position |
| `row.get(name): Value`, `row.at(index): Value` | A copy of the value |
| `row.len()`, `row.columns()`, `row.has(name)`, `row.index(name)` | The number of columns, their names, whether there is one, where it is |
| `print(row)` | `id: 1, title: Groceries` |
| `sql.Row.new(names: shared List<String>, own values: List<Value>)` | A row, for drivers; the rows of a result share one list of names |

## `Changes`

What `exec` gives back.

| | |
|---|---|
| `c.count()`, `c.rows` | How many rows the statements inserted, changed or deleted |
| `c.last_insert_id()`, `c.rowid` | The id of the row inserted last where the database tells it (SQLite's rowid, MySQL's `last_insert_id()`), else 0. In PostgreSQL write `insert ... returning id` and query it |
| `sql.Changes { rows: n, rowid: id }` | For drivers |

## `Database`

The interface a database implements. A function can take `Box<any sql.Database>`, one copy
for every database through a method table, or `T: sql.Database`, compiled again for each
database type.

```uni
pub interface Database {
    async fn exec(self, sql: str, params: [Value] = []): Result<Changes>
    async fn query(self, sql: str, params: [Value] = []): Result<List<Row>>
    async fn transaction(self, own body: fn(Tx): Task<Result<void>>): Result<void>
    async fn close(own self)
    @blocking
    fn exec_blocking(self, sql: str, params: [Value] = []): Result<Changes>
    @blocking
    fn query_blocking(self, sql: str, params: [Value] = []): Result<List<Row>>
    @blocking
    fn transaction_blocking(self, body: fn(Tx): Result<void>): Result<void>
    @blocking
    fn close_blocking(own self)
}
```

| | |
|---|---|
| `db.exec(sql, params = [])` | Runs `sql` with `params` bound to its placeholders. Several statements separated by `;` may run in one `exec` (SQLite always; PostgreSQL without `params`) |
| `db.query(sql, params = [])` | The rows of one statement |
| `db.transaction(body)` | Runs `body` with a `Tx`: committed when it returns `Ok`, rolled back when it returns an error, which `transaction` then gives back. A transaction whose task is cancelled is rolled back too, and the database's other statements go on. Through the interface the body gives back no value; the drivers' own `transaction<T>` gives back what the body returns |
| `db.close()` | Closes the database, for every copy; using a copy afterwards is an error. It takes `db` (on a `Box<any sql.Database>`, the box) |
| `db.exec_blocking`, `query_blocking`, `transaction_blocking`, `close_blocking` | The same on this thread; `transaction_blocking` takes `body: fn(Tx): Result<void>` |

An interface's methods have no type parameters, since a call through a method table could not
be compiled once for each type argument. So the drivers implement `transaction` with a generic
method, `transaction<T>(self, own body: fn(Tx): Task<Result<T>>): Result<T>`, which is the
interface's method when `T` is `void` (SPEC.md section 11). On a `sqlite.Database`,
`postgres.Database` or `mysql.Database` itself, `const id = await db.transaction(async (tx) =>
{ ...; return id })?` gives the value back.

A `Box<any sql.Database>` cannot be sent to another thread; give `spawn` the driver's own
`Database` and box it there, as in `spawn(() => work(Box.new(db.copy())))`.

## `Executor` and `Tx`

`Executor` is what runs statements: `exec`, `query` and their `_blocking` versions, as in
`Database`. Every driver's `Database` implements it, and so does `Tx`, so a function taking
`Box<any sql.Executor>` works inside and outside a transaction.

`Tx` is the transaction in progress that `transaction` gives its body. Use it, not the
database, inside the body: the database's other statements wait until the transaction ends.
Its statements run one at a time, and the transaction ends once the one running has finished.
A copy of `tx` used after that, as by a task the body started and did not wait for, gives the
error `the transaction has ended`, in every driver, rather than run outside the transaction.

| | |
|---|---|
| `tx.exec(sql, params = [])`, `tx.query(sql, params = [])` | As on `Database`, inside the transaction |
| `tx.exec_blocking`, `tx.query_blocking` | The same on this thread, for `transaction_blocking` |
| `sql.Tx.new(own conn: Box<any Executor>)` | For drivers: a `Tx` whose statements run on `conn` |

## Writing a driver

A driver module imports `sql`, makes its `Database` type `implements sql.Database,
sql.Executor`, and gives its users the shared types under its own name:

```uni
pub type Value = sql.Value
pub type Row = sql.Row
pub type Changes = sql.Changes
pub type Tx = sql.Tx
```

`transaction<T>` makes a private type that implements `sql.Executor` on the connection holding
the transaction, and gives the body `sql.Tx.new(Box.new(that))`. `compiler/std/sqlite.uni`
and `compiler/std/postgres.uni` are the examples.

A task can be cancelled at any `await`, and then only its `defer`s and drops run (SPEC.md
section 21), so whatever a transaction holds, a connection or a place in the pool, is given
back in a `defer`. A driver whose connection stays usable rolls the transaction back there
(SQLite does, in a job on a worker thread); one on a network closes the connection, and the
server rolls back.
