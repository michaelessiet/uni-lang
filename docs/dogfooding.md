# Dogfooding: building real programs in Uni

Steps 1–6 of the plan are done: the language, the standard library, the tools and the
package manager. Before the UI work (steps 7–10), Uni is put to work on real programs. Every
round of writing a lot of Uni so far has found compiler bugs that the tests had missed. A UI
toolkit is far more code than anything written in Uni yet, so those bugs should be found first.

This document says what the end-to-end test covers, what building it found, and what the next
step is.

## The end-to-end test: `examples/24_notes_service`

A notes service in seven files, run as an acceptance test by `cargo test`
(`runnable_examples`, and `uni test` for the `test` blocks in its modules).

```
uni run examples/24_notes_service     # from the repository root
uni test examples/24_notes_service
```

| File | What it uses |
|---|---|
| `main.uni` | The app as a `shared` value, handlers as closures over it, a router with middleware, `serve`, a graceful `stop`, and starting again from the saved file |
| `notes/note.uni` | Structs with defaults, an enum implementing `Display`, `Result<T, E>` with a custom error, JSON in and out, `test` blocks |
| `notes/store.uni` | State behind a `Mutex`, copies that share it, file I/O on a worker thread with `spawn`, `?` through `Result`s |
| `web/session.uni` | Sessions in cookies signed with HMAC-SHA256, constant-time comparison, base64url |
| `web/live.uni` | A WebSocket hub: every client hears each change; clients that are gone are dropped |
| `web/api.uni` | The JSON API: path parameters, query search, form login, validation (400, 422), ownership checks (404), 201 with `location`, 204 |
| `scenario.uni` | A scripted client: several `http.Client`s with their own cookies, a forged session, 25 requests at once, a body over the limit (413), and the WebSocket |
| `public/` | Static files |

The output (`examples/24_notes_service.out`) is deterministic. It runs clean under
AddressSanitizer, UndefinedBehaviorSanitizer and ThreadSanitizer
(`UNI_CC=gcc UNI_CFLAGS="-fsanitize=..."`).

## What building it found

### Fixed

Building the HTTP stack and then this app found these problems, all fixed with regression
tests:

- A block whose last expression is one of its own variables freed that variable, so
  `if c { var x = ...; x } else { ... }` read freed memory. This is the most serious bug yet.
- `list.extend(items)` evaluated its target once per element. With `m.lock().buf.extend(x)`
  it locked the mutex again for each byte and panicked.
- A map slot reached through temporaries was no longer a C lvalue.
- Default arguments and struct field defaults were checked in the calling module, so a
  default naming a type from its own module did not compile elsewhere.
- A struct literal of a type from another module ended a postfix chain:
  `http.Client { ... }.get(url)` did not parse.
- An async method's receiver was not copied into its task, so the task freed its caller's value.
- A closure could not start a task: `(req) => handle(req, app)` was E0704. Without that, and
  with no mutable globals, handlers had no way to reach the app's state.
- `uni test --filter` listed and counted files none of whose tests matched.

The CSV benchmark hit a silent trap, `var g = map.get_or_insert(key, Group {})`, where
`g.count += 1` changed a copy and the map never saw it. That is now E0211. Looking at what
else a `var` bound to a place could do found that the rule "the owner is frozen while a view
is in use" (SPEC.md 10.3) was written down but never checked, so safe code could read freed
memory:

- A list changed through a view of it (`var first = lists[0]`, then `first.push(1)`) left
  the real list pointing at a freed buffer. Nothing is changed through a view now (E0206).
- A view used after its owner changed (`const first = names[0]`, `names.clear()`,
  `print(first)`) read freed memory. Now E0308, with a fix that adds `.copy()`.
- A list or map changed inside the `for` loop going through it. Now E0309; changing elements
  in place, or changing and then leaving the loop, is still allowed.
- `text.push(text)`, `items.extend(items[0..1])` and a closure using the value its call
  changes all read data while it moved. Now E0208.
- A value moved in one pass of a loop and used in the next, when a `continue` came between
  them, was not reported as E0301.

The check runs with the move checker, following the function's control flow, with fields
tracked separately; the standard library and every example compiled unchanged under it.

### Rough edges still open

Each one below has a workaround in the example, but writing it shows where Uni gets in the
way. They are the first fixes for the next step.

1. **`await` inside a `match` or `if` used as a value is E0707.** `return match x { Some(n) => { await save(); ok(n) } ... }`
   has to be rewritten with `if const` and early returns. Arms of a `match` statement, as
   opposed to a `match` value, should be allowed to await.
2. **A temporary's payload cannot be moved.** `store.create(draft.ok()!)` is a view of a
   temporary, so passing it to an `own` parameter fails (E0303). The same happens with a
   `match` on a temporary `Result`: `Err(e) => Err(e)` needs `e.copy()`. Moving out of a
   temporary that is dropped anyway should be allowed.
3. **Interpolation cannot hold braces.** `"{if a { "x" } else { "y" }}"` is an error, so a
   `const` is needed first.
4. **Selective imports read differently from module imports.** `import notes.store.Store`
   looks for a file named `Store.uni`; it must be `import notes.store.{Store}`. The error
   should suggest the braces when the last part is a type name.
5. **Keywords block common names.** `any` (and `test`, `type`) cannot be method names, so the
   router has `all` instead of `any`. Keywords could be allowed after `.` and in method names.
6. **No async closures.** A handler with state is a closure that returns a task, which works,
   but `async (req) => { ... }` with `await` inside would be simpler.
7. **The `json` module name blocks `fn json`**, so the constructor is `http.json_response`.
8. **`[1, 2, 3]` is an array, and arrays have no `sort`.** A literal needs a `List<...>`
   annotation before list methods work; `sort`, `reverse` and `contains` should work on
   arrays too.
9. **`map.keys().to_list()` is refused** for owned keys; it has to be
   `map.keys().map((k) => k.copy()).to_list()`. `to_list()` could copy.
10. **`shared mut` is not checked.** SPEC.md section 15 says that changing a `shared mut`
    object while it is viewed through another handle traps in a debug build. The compiler
    catches it through one handle (E0308), but there is no trap for two handles yet, so
    `const v = a.items[0]`, `b.items.clear()`, `print(v)` reads freed memory when `a` and `b`
    are the same object. It needs a count of live views in the object, in debug builds.

## The next step

In order, each with the example above (or a new one) as its test.

### 1. Fix the rough edges

Items 1, 2, 4 and 5 above, in the compiler, with the example's workarounds removed where they
are no longer needed. Items 6 and 7 are language changes to settle in the spec first.

### 2. A `sqlite` module

Most programs need a database. SQLite through the existing C interop, loaded like OpenSSL
(with `dlopen`, so programs build without it).

```uni
import sqlite

async fn main(): Result<void> {
    const db = await sqlite.open("notes.db")?
    await db.exec("create table if not exists notes (id integer primary key, title text)")?
    await db.exec("insert into notes (title) values (?)", [sqlite.text("Groceries")])?
    for row in await db.query("select id, title from notes where title like ?", [sqlite.text("%o%")])? {
        print("{row.int("id")} {row.text("title")}")
    }
}
```

- Values: `enum Value { Null, Int, Real, Text, Blob }`, bound with `?` placeholders only, so
  SQL injection cannot happen through values.
- Statements run on a worker thread, one connection per database, so async code never blocks.
  Blocking versions as in `net` and `http`.
- Transactions: `await db.transaction((tx) => ...)`, rolled back on error.
- Then `notes/store.uni` moves from a JSON file to SQLite, and the scenario checks that notes
  survive a restart as before.

### 3. A second program of a different shape

A command-line tool, as the other half of what Uni is for: for example a `grep`-like search
over a folder, with arguments, `fs` walks, `spawn` for parallel reads, colored output and an
exit status. Its own `test` blocks and an `.out` file, like the notes service.

### 4. Performance

Done so far:

- **`examples/25_csv_benchmark.uni`** makes, reads and works through a 50 MB CSV file, and
  `bench/csv` has the same program in C, Rust, Go and Python. On the test machine Uni takes
  0.67s with a 105 MB peak; C takes 1.08s with the same memory, Rust 0.75s
  ([the table](../bench/csv/README.md)). Writing it led to four runtime fixes: interpolation
  straight into the string being built, exact integer and fixed-decimal formatting without
  `snprintf`, a sort generated for the element type, and a faster UTF-8 check.
- **Build times.** The C compiler was the whole cost: the front end takes about 0.05s for the
  notes service, the C compiler 0.9s. Now a build cache skips unchanged programs (0.95s to
  0.02s), only reachable functions are written to C (a small program importing `http` went
  from 800 KB of C to 66 KB), async functions share their cleanup code, and debug builds
  leave out `-g`. A first build of the notes service takes 0.6s.

Still to do:

- **Editing one file rebuilds the whole program** (0.6s for the notes service, most of it
  the standard library's C). The fix is one C file per module, compiled in parallel and
  cached separately, so a change costs only its own module. The runtime's global state has
  to move out of `static` variables first.
- **Exits in ordinary functions repeat their cleanup**, as async functions did: code size
  grows with exits × variables. Shared cleanup labels would shrink the C further.
- A benchmark of the notes service in release builds (requests per second, memory per
  connection), kept in `bench/` beside the C-parity gate.
- The event loop waits with `poll()`, which is O(connections) per wakeup. Use `epoll` on
  Linux and `kqueue` on macOS once the benchmark shows it matters.

### Done when

- The example programs and their scenarios pass under all three sanitizers.
- Every rough edge found is fixed or written up in `SPEC.md` as a decision.
- Then step 7 (the desktop platform layer) or editor support (a language server, part of
  step 11) starts.
