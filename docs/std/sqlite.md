# `sqlite`: SQLite databases

`import sqlite` opens SQLite databases, runs SQL on them, and reads the rows back as typed
values. It uses the system's SQLite library, libsqlite3, loaded when the first database is
opened, so a program that imports `sqlite` builds without it.

Values reach SQL only through `?` placeholders, never by pasting text into a statement, so
SQL injection cannot happen through values.

`Value`, `Row`, `Changes` and `Tx` are the types of [`sql`](sql.md) under the names used
here, and `Database` implements `sql.Database` and `sql.Executor`, so code written against
`sql` runs on SQLite and on [`postgres`](postgres.md) alike.

```uni
import sqlite

async fn main(): Result<void> {
    const db = await sqlite.open("notes.db")?
    await db.exec("create table if not exists notes (id integer primary key, title text)")?
    const added = await db.exec("insert into notes (title) values (?)", [sqlite.text("Groceries")])?
    print("note {added.last_insert_id()}")
    for row in await db.query("select id, title from notes where title like ?", [sqlite.text("%o%")])? {
        print("{row.int("id")} {row.text("title")}")
    }
    const id = await db.transaction(async (tx) => {
        await tx.exec("delete from notes where title = ?", [sqlite.text("Groceries")])?
        const made = await tx.exec("insert into notes (title) values (?)", [sqlite.text("Shopping")])?
        return made.last_insert_id()
    })?
    print("Shopping is note {id}")
    await db.close()
}
```

## Async and blocking

Each database is one connection. In async code its statements run on a worker thread (the
pool `spawn` uses), so the event loop never waits for the disk: `await db.query(...)`. They
run one at a time, in the order they were asked for, so several tasks may use the same
database at once.

Every operation has a `_blocking` version, which waits on the current thread, for a `main`
that is not async, a `test` block or a closure given to `spawn`. These are `@blocking`. Both
kinds may be used on the same database; they wait for each other.

## Functions

| | |
|---|---|
| `sqlite.open(path): Task<Result<Database>>` | Opens the database in the file at `path`, creating it when it is missing; `":memory:"` is a new database in memory |
| `sqlite.open_blocking(path): Result<Database>` | The same, on this thread |
| `sqlite.int(n)`, `sqlite.real(x)`, `sqlite.text(s)`, `sqlite.blob(bytes)` | A `Value` to bind to a placeholder |
| `sqlite.boolean(b)` | `true` as 1 and `false` as 0, as SQLite keeps them |
| `sqlite.is_duplicate_key(e): bool` | Whether an error is a unique index or primary key broken (`UNIQUE constraint failed`) |
| `sqlite.is_timeout(e): bool` | Whether an error is a lock another connection held longer than the 5 s a statement waits (`database is locked`) |

For NULL, write `sqlite.Value.Null`.

## `Database`

Copies of a `Database` refer to the same connection, which is closed by `close` or when the
last copy is dropped.

| | |
|---|---|
| `db.exec(sql, params = [])` | Runs `sql` with `params` bound to its placeholders, in order. Several statements separated by `;` run one after another and take the values in turn. Gives `Result<Changes>` |
| `db.query(sql, params = [])` | The rows of one statement, as `Result<List<Row>>` |
| `db.transaction<T>(body): Task<Result<T>>` | Runs `body: fn(Tx): Task<Result<T>>` in a transaction: committed when it returns `Ok`, rolled back when it returns an error. Gives back what `body` returns. Other statements on the database wait until it has finished |
| `db.close()` | Closes the database, for every copy, after the statements asked for before it; from then on every operation on a copy gives an error, and closing a copy again is harmless. It takes `db`, so `db` itself cannot be used afterwards |
| `db.exec_blocking`, `db.query_blocking`, `db.transaction_blocking`, `db.close_blocking` | The same on this thread; `transaction_blocking<T>` takes `body: fn(Tx): Result<T>` |

`T` is told by what the body returns: `return made.last_insert_id()` makes it `i64`, and a
body that returns nothing makes it `void`. It may be written out, as in
`db.transaction<i64>(...)`. Through [`sql.Database`](sql.md#database) the body returns
`Result<void>`, since an interface's methods have no type parameters.

## `Tx`

What the body of a transaction is given. Inside the body, use `tx`, not the database: a
statement on the database waits for the transaction to end, so it would never run.

| | |
|---|---|
| `tx.exec(sql, params = [])`, `tx.query(sql, params = [])` | As on `Database`, inside the transaction |
| `tx.exec_blocking`, `tx.query_blocking` | The same on this thread, for `transaction_blocking` |

## `Changes`

What `exec` gives back.

| | |
|---|---|
| `c.count()` | How many rows the statements inserted, changed or deleted; rows changed by triggers are not counted |
| `c.last_insert_id()` | The rowid (the `integer primary key`) of the row inserted last on the connection |

## `Row`

A row of a query's result. The typed getters convert as SQLite does: NULL is 0, 0.0, empty
text or no bytes; a real gives its whole part as an integer; text is read as a number; numbers
give their text. Naming a column the row does not have stops the program, with the names of
the ones it has.

| | |
|---|---|
| `row.int(name): i64`, `row.real(name): f64`, `row.text(name): String`, `row.blob(name): List<u8>`, `row.bool(name): bool` | A column's value |
| `row.int_at(i)`, `row.text_at(i)`, ... | The same by position; see [`sql.Row`](sql.md#row) for the others (`datetime`, `json`) |
| `row.is_null(name): bool` | Whether it is NULL |
| `row.get(name): Value`, `row.at(index): Value` | A copy of the value, by name or by position from 0 |
| `row.len()`, `row.columns()`, `row.index(name)` | The number of columns, their names, and where one is |
| `print(row)` | `id: 1, title: Groceries` |

## `Value`

`sqlite.Value` is `sql.Value`: `enum Value { Null, Bool(bool), Int(i64), Real(f64),
Text(String), Blob(List<u8>) }`, a value in a column or one bound to a placeholder. SQLite
has no booleans: a `Bool` is stored as 1 or 0, and reading gives `Int`.

| | |
|---|---|
| `v.is_null()` | |
| `v.as_bool(): bool?`, `v.as_int(): i64?`, `v.as_real(): f64?`, `v.as_text(): String?`, `v.as_blob(): List<u8>?` | The value when it is of that type; `as_bool` and `as_real` also take an integer |
| `print(v)` | `NULL`, the number, the text, or a blob as `x'0a1b'` |

## Errors

Operations give a `Result`, whose error message says what failed:

- `cannot run "selct * from notes": near "selct": syntax error`, with SQLite's own reason
  and the start of the statement, for bad SQL, a missing table or a broken constraint
  (`UNIQUE constraint failed: people.name`).
- `cannot run "select ?": 2 values were given for 1 placeholder`, when the values and
  placeholders do not match.
- `cannot run "select 1; select 2" as a query: it holds more than one statement`; `exec` runs
  several.
- `cannot open the database "/no/such/dir/x.db": unable to open database file`.
- `the database is closed`, for any operation after `close`.
- `SQLite needs libsqlite3, which was not found; ...`, when the library is missing.

## Finding the library

On Linux, `libsqlite3.so.0` (the `libsqlite3-0` package on Debian and Ubuntu, which most
systems have). On macOS, the system's `/usr/lib/libsqlite3.dylib`, or Homebrew's or
MacPorts'. `UNI_LIBSQLITE3` names the library file to use instead. Version 3.8.7 or newer is
needed.

## Notes

- A database opened by a path is waited for up to five seconds when another process holds it
  locked.
- A transaction whose task is cancelled is rolled back, after the statement running then (on
  a worker thread, where it cannot be stopped) has finished, and the database's other
  statements go on. A statement of the body that had not started by then is not run.
- Text that is not valid UTF-8 is read with U+FFFD in place of what is not.
