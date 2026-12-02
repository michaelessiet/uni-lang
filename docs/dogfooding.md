# Dogfooding: building real programs in Uni

Steps 1–6 of the plan are done: the language, the standard library, the tools and the
package manager. Before the UI work (steps 9–12), Uni is put to work on real programs. Every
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
| `main.uni` | The app as a `shared` value, handlers as closures over it (one an async closure), a router with middleware, `serve`, a graceful `stop`, and starting again from the saved database |
| `notes/note.uni` | Structs with defaults, an enum implementing `Display`, `Result<T, E>` with a custom error, JSON in and out, `test` blocks |
| `notes/store.uni` | The notes in SQLite: a table of notes and one of tags, statements on a worker thread, transactions, `?` placeholders, a new note's id given back by its transaction |
| `web/session.uni` | Sessions in cookies signed with HMAC-SHA256, constant-time comparison, base64url |
| `web/live.uni` | A WebSocket hub: every client hears each change; clients that are gone are dropped |
| `web/api.uni` | The JSON API: path parameters, query search, form login, validation (400, 422), ownership checks (404), 201 with `location`, 204; a draft taken out of a `Result` by `match`, and `await` inside an `if` value |
| `scenario.uni` | A scripted client: several `http.Client`s with their own cookies, a forged session, 25 requests at once, a body over the limit (413), and the WebSocket |
| `public/` | Static files |

The output (`examples/24_notes_service.out`) is deterministic. It runs clean under
AddressSanitizer, UndefinedBehaviorSanitizer and ThreadSanitizer
(`uni run --sanitize=...`).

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

The `sqlite` module found two more, both by running its test under the sanitizers:

- An array literal of owned values passed straight to a slice parameter, as in
  `db.exec(sql, [sqlite.text(name)])`, leaked its elements: the literal was a C compound
  literal that nothing dropped. It is a temporary now, dropped after the statement.
- Printing an empty `String` passed a null pointer to `fwrite`, which C does not allow even
  for 0 bytes.

The CSV benchmark hit a silent trap, `var g = map.get_or_insert(key, Group {})`, where
`g.count += 1` changed a copy and the map never saw it. That is now E0211, and
`mut g = map.get_or_insert(key, Group {})` names the entry's place instead (SPEC.md 10.3).
Looking at what else a `var` bound to a place could do found that the rule "the owner is
frozen while a view is in use" (SPEC.md 10.3) was written down but never checked, so safe
code could read freed memory:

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

A transaction could not give back a value: with
`fn transaction<T>(own body: fn(Tx): Task<Result<T>>)`, `db.transaction((tx) => ...)` was
E0107, since a closure's parameter types were not inferred while `T` was unknown, and a
method's type arguments could not be written out. So `notes/store.uni` took a new note's id
out of its transaction through a `Mutex`. Now a closure passed to a generic call is checked
with the parameter types already told and its result tells the rest, `db.transaction<i64>(...)`
may be written, and the store's transactions return the id and whether the note was found.
The same work found that an async method of a generic struct copied its receiver into the
task as the generic struct, which did not compile.

### The rough edges, fixed

The first version of this document listed ten places where Uni got in the way. All ten are
fixed, each with a regression test, and the example no longer works around them.

1. **`await` inside a `match` or `if` used as a value** works, and so does `await` on the
   right of `&&`, `||` and `??`. The branches become statements that store their value in a
   variable. E0707 is left for `defer` and for the place that is assigned to.
2. **A value can be taken out of a temporary.** `store.create(draft.ok()!)` moves the draft,
   and a `match` on a temporary lets its arms take what they bind: `Err(e) => Err(e)`.
3. **Interpolation can hold braces**: `"{if a { "x" } else { "y" }}"`.
4. **`import notes.store.Store`** says that `Store` is a name inside `notes/store.uni` and
   offers the fix, `import notes.store.{Store}`.
5. **Keywords can be method and field names**, since those are written after a dot or before a
   colon. The router's `all` is `any` now.
6. **Async closures**: `async (req) => { ... }` with `await` inside. Each call starts a task
   with its own copies of what the body uses, so the task may outlive the closure. They work
   inside generic functions too, where a value of a type parameter is copied like any other.
7. **A function may share the name of an imported module**, which is only written before a
   dot. `http.json_response` is `http.json` now.
8. **Fixed arrays have `sort`, `sort_by`, `reverse` and `swap`**, in place.
9. **`map.keys().to_list()` works**: `to_list()` copies values that belong to what it iterates.
10. **`shared mut` is checked across handles.** A debug build stops the program when an object
    is changed through one handle while a view made through another is still used (SPEC.md
    section 15). The object counts the changes to each place inside it, and views (`var`
    views too), `for` loops and iterator chains check the counters of the places they depend
    on. What a call is given is held while it runs, so a change is stopped where it is made.
    Places are told apart exactly as the compiler tells them apart, so code it accepts is
    never stopped. The same work found that a later argument could change what an earlier
    one pointed into (`show(items[0], grow(mut items))`); that is E0208 now.
11. **Type arguments are checked against what generic code does with them.** A type parameter
    could stand for a view in an async function or an async closure, as in `later<str>(text)`,
    and the task kept the view after the text changed; it could stand for a closure, and
    `fn dup<T>(x: T): T { return x.copy() }` freed the closure twice. Now the compiler works out
    which type parameters each generic function keeps (in a task, an owned closure or a
    `shared` value) or copies, following its calls, and refuses a view for the first (E0315)
    and a closure or task for the second (E0316) at the call that gives the type. Boxing a
    value that holds a closure as `any I`, which `.copy()` would copy, is E0138.
12. **A task cancelled in the middle of a `db.transaction`** left the SQLite transaction open
    and the database's other statements waiting for good. `defer`s and drops did run on
    cancellation, but the gate was given back by plain code after the body. And a value could
    be lost between two tasks: a receive cancelled after its value arrived dropped it, so a
    pool's permit or a database's gate was gone. Now a cancelled transaction is rolled back
    by a job that waits for the statement running then, the value of an unawaited receive goes
    back to the channel, a cancelled task takes the value of a task that had already finished
    and stops at its next `await`, and a waiting task is cleaned up at once, the task it waits
    for first. Detached tasks still running when
    `main` ends are cancelled too. `compiler/tests/programs/cancel_cleanup.uni` and
    `sqlite_cancelled_transaction.uni` run under AddressSanitizer in the tests; PostgreSQL and
    MySQL (tested on MariaDB too) roll back by closing the connection, and a PostgreSQL task
    cancelled while it waits for a connection gives its place back.
13. **Release builds check `shared mut` too.** A plain `uni build --release` keeps the checks
    of item 10 and leaves out those that cannot fail: the compiler works out what each
    function may change, following its calls, and keeps a view's or a loop's check only if
    something that may run meanwhile could change what it depends on, a call's hold only if
    the call could change what it holds, and a counter only if a check that is kept reads it.
    On a benchmark of `shared mut` counters, objects in a list, views passed to calls and a
    graph (all kept checks unneeded), the release build is within the noise of one without
    checks and its objects are as small; keeping every check cost 0%, 30%, 0% and 17% on its
    four parts. Programs without `shared mut`, such as the CSV benchmark and the C-parity
    kernels, are unchanged.
14. **What a call is given is held however it is called.** A view passed to a function
    value or an interface method was not held, so a change made meanwhile through another
    handle freed what the call was reading; it is held now, as in a direct call, and so is a
    view a borrowed closure argument uses, what a function returning `&T` is given, and what
    an operand of a comparison or a part of a tuple points into while later ones run. The
    same holes through one handle are E0208 now: a borrowed closure that changes a value,
    passed before a view of it (`apply(() => names.clear(), names[0])`), overlapping
    arguments to a function value, and an operand, or a part of a tuple or list, that
    changes what an earlier one points into (`names[0] == wipe(mut names)`).
    Writing the tests found three more ways a change went unseen: through a handle kept in
    another `shared mut` object, through a handle worked out by a call or an index
    (`bags[0].items.clear()`), and a view made through one; each is checked now.
15. **`.copy()` on a `Box<T>` gives a `Box<T>`**, a new box holding a copy of the value, as
    `.copy()` on a `Box<any I>` already did; it gave the `T` inside. Where a `T` is wanted, a
    typed variable or an argument, the copy is of the value alone: `const p: Point = b.copy()`.
    A type error about such a copy says so. `compiler/tests/programs/box_copy.uni`.
16. **Resources are released when their owner ends.** A listener or connection that was
    never closed kept its socket and TLS context until the process ended (LeakSanitizer
    showed the `SSL_CTX` of `net_async` and `http_async`), and `close(self)` took a view, so
    a value could be used, or closed again, after closing. A struct or enum may now declare
    `fn drop(mut self)`, which runs once when the value's owner ends, through the generated
    drop functions; such a type is moved and never copied (E0141, E0310, E0311; SPEC.md
    section 10.7). Every resource in the standard library is released this way: `net`'s
    sockets and TLS state, `compress` streams, SQLite connections, the pipes of child
    processes, and through them the connections of `http`, PostgreSQL, MySQL, Redis and
    MongoDB. Their `close` takes `own self`, so a use after close is a compile error, and
    closing is optional. Handles that tasks share (`net.Conn`, `net.Listener`, a database)
    hold their resource behind `shared`, so it is released with the last copy; `close`
    still ends it for every copy at once. Interface methods may take `own self` now, as
    `sql.Database`'s `close` does. A `defer` that moves a value moves it as the block ends.
    Writing the tests found that a value moved into a call before an argument with `?` was
    lost when the `?` returned, with clang, which evaluates arguments left to right; the
    move now waits for the other arguments. `compiler/tests/programs/drop_order.uni`,
    `drop_containers.uni`, `drop_tasks.uni` and `interface_own_self.uni`.

17. **The last ways around the `shared mut` checks are closed.** A `var` view made through a
    handle kept in another `shared mut` object depended only on the object it pointed into,
    so replacing the handle freed what it viewed; it now keeps a guard for each place on the
    way, as a `const` view does. An operand of a comparison, or the base of an index,
    reached through a handle worked out by a call or an index (`bags[0].items[0] ==
    wipe(b)`) is held from when it has been worked out. Looking for more found that checks
    made at the start of a statement missed changes made in the middle of it: a `var` view
    given to a call was checked only when the call came back, after the call had read freed
    memory; a builtin's receiver was not held while its later arguments ran
    (`a.lists[0].push(wipe(b))` freed the list and pushed onto it); a view used after a call
    in the same statement (`wipe(b) + first.len`), and the element a step of an iterator
    chain is given, were not checked again; a call given a closure using a view and, as
    `mut`, what the view points into could change it first; and the two sides of an
    assignment were worked out in the order the C compiler chose, so
    `lists[0][1] = refill(mut lists)` wrote into a freed list even through one handle. Now
    builtins hold what they are given as calls do, a `var` view given to a call is held
    wherever it points, a view used after code that may change its object is checked where
    it is used, a call holds what it reads before it checks what it changes, and an
    assignment works out its value first (SPEC.md section 6). The C-parity gate is
    unchanged. `compiler/tests/programs/shared_mut_nested.uni` (also under AddressSanitizer)
    and eight new cases in `debug_traps`.

18. **A `match` arm or `if` branch made of literals takes its type from the others.** A bare
    number already did, but an arm such as `(6 & 15) * 2` or `if c { 1 } else { 2 }` set the
    type itself: `match x { 0 => (6 & 15) * 2, _ => small_u8 }` was `i64`, and a mismatch.
    Such an arm is now checked again, in its own scope, with the type of the other arms, and
    the same for the first branch of an `if`. (Found by `uni-fuzz`.)
    `compiler/tests/programs/literal_arms.uni`, `tests/errors/literal_arm_overflow.uni`.

19. **Looking for more holes in the ownership rules** (views into collections changed
    through methods, closures, interfaces, generics and `async`; views across `await`; moves
    in loops and `match` guards; `defer` with moves; `drop` on every exit; partly moved
    structs) found five more, each fixed with a test. A view into a `shared` object whose
    handle is kept in a `shared mut` one was not checked at all; a `defer` used its views
    unchecked when its block ended; a method could return a view reached through a
    `shared mut` handle in its struct, which the caller could not check (E0317 now); an
    argument that reads a variable a later one moves ran after the move with gcc, which
    works out C arguments from the last (`take(b.name.copy(), b)` copied an emptied name,
    and an async call read a handle its task had taken); and a `?` inside an interpolation
    left the text made so far allocated. `uni build` of a file with tests and no `main`
    panicked; it is E0502 now. The rest was refused at compile time or ran clean under
    AddressSanitizer: changes while a view is in use, through each of those routes, are
    E0308, E0208, E0209, E0212 or E0309; a view of a `shared mut` object across `await` is
    checked and a mutable one refused (E0214); moves in loops and guards are E0301 and E0140;
    `drop` runs once on `?`, `return`, `break`, `continue`, a cancelled task and a value
    moved in one branch; and moving part of a value with `drop` is E0310.

20. **SPEC.md and the compiler agree, rule by rule.** Every rule of sections 3 to 21 and every
    production of section 23 carries an anchor (`<!--§6/int-div-->`), and
    `compiler/tests/spec_coverage.rs` fails when one has no test: 432 rules, 305 of them
    covered by tests that already existed and the rest by a new conformance suite,
    `compiler/tests/conformance/`. Writing it found these differences, decided as follows
    (the compiler changed unless it says SPEC.md):

    - A map or set literal may put its entries on lines of their own, as section 3 said; the
      parser refused it.
    - `a ?? b ?? c` groups to the right, as in other languages; it grouped to the left, so the
      chain never type-checked. The tree-sitter grammar groups it the same way.
    - `map[key] = value` works out the value before the key, as every other assignment works
      out its value before its place (section 6); and a value made before a place whose index
      used `?` leaked when the `?` returned (LeakSanitizer).
    - A range never wraps around: `250..=255` of `u8` looped for ever, and `(0..255).step(10)`
      wrapped past the end. The loop now leaves before the step when there is no next pass;
      the test of an end at the type's largest value does not change in the loop, so the C
      compiler makes a copy without it, and the sieve benchmark stays at 0.96x the
      instructions of C.
    - Arithmetic on constants that overflows, divides by zero or shifts out of range is E0105
      at compile time, not a trap; so is a float literal too large for its type, which was
      infinity.
    - A large plain struct passed read-only beside a `mut` argument it came from was passed
      as a pointer into it, so a debug build saw the function's own changes and a release
      build, told the pointers did not alias, gave another answer. Plain values are copied
      in every mode (section 8.1): such an argument is now copied when the arguments are
      worked out. An `own` plain argument beside a `mut` one is allowed for the same reason.
    - A generic struct literal takes its type arguments from its fields, as a generic enum's
      variant does from its payloads.
    - `Mutex` and `Channel` are prelude names: a struct named `Mutex` silently hid the real one.
    - `@export` was a syntax error (`export` is a keyword) and `implements Iterator<T>` said
      Iterator was no interface. Both are designed and not built: they are E0900 now, as
      compiler/README.md says, and SPEC.md marks them **[later]**, with generic interfaces and
      the other forms section 23 takes but the compiler does not build yet.
    - SPEC.md: section 17 promised link-time optimisation, which no build used (a release
      build is one C file, so the C compiler sees all of it anyway), and gave C that the
      compiler does not write for `shared` handles, `?` and large read-only parameters.
    - SPEC.md: the fields of a struct literal and arguments passed by name are worked out in
      the order of the declaration, as the compiler did, not as written. Written order would
      read better; it would need the move checker and code generation to agree on a new
      order, and is left for later. (Struct literals were changed to written order later:
      [decision 0010](decisions/0010-struct-literal-evaluation-order.md).)
    - SPEC.md: one error per problem, for an operand already reported (comparing arrays of
      two lengths gave two errors). Better errors for `let`, a top-level `var`, `x++`, a
      struct literal in the header of an `if`, a variant written with its type in a pattern,
      a letter that is not ASCII in a name, and a struct as a constant.

    SPEC.md now also says what was left open: names are ASCII, the escapes, octal literals,
    `_` in numbers, how format specs combine, that `>` does not continue a line, shadowing
    after a block, float-to-integer `as`, what a constant may hold, associativity, the sign
    of `>>`, what `==` and `<` mean for each type, the order operands are worked out in,
    that a default cannot name another parameter, that `return` is not allowed in a closure
    given to an iterator method, how results, boxes and characters print, and that
    `to_upper` changes ASCII letters only. Section 23 gained the productions it used without
    defining (`signature`, `place`, `assign_op`, `field_init`, `closure_param`, `literal`,
    `path`, `format`, and the operators' `operand` and `postfix`), negative and `mut`
    patterns. `editors/tree-sitter-uni/test/parse-generated.sh` parses programs from
    `uni-fuzz gen` with both parsers: 300 seeds agree, and seed 144 found that comparing a
    box of an owned value with an `if` of boxes is refused (E0303), which is left to the
    work on boxes in operators.

### Still open

Nothing from the last round.

### Hardening the standard library for the internet

The standard library was made safe to expose to the internet and to run against real
servers: every network wait has a time limit, every buffer a size limit, and every pool a
bound. Each limit has a default meant for production and is listed with it on the module's
page; [docs/std/http.md](std/http.md#running-in-production) has a "Running in production"
section. What changed that a program may notice:

**Breaking changes**

- `http.Config.request_timeout_ms` is gone. `header_timeout_ms` (10 s, from a request's first
  byte to the end of its headers) and `body_timeout_ms` (60 s, for the body) replace it.
- The HTTP server refuses requests it used to accept: `content-length` with
  `transfer-encoding`, more than one `content-length` (even equal ones), a length that is not
  plain digits, a `transfer-encoding` other than `chunked` (501), obsolete line folding, header
  names with spaces or other characters a token cannot have, more than one `host`, versions
  other than HTTP/1.0 and 1.1 (505), chunked bodies with bare `\n` line ends, more than 100
  headers (431) and request lines over 8 KiB (414).
- The HTTP client stops at limits it did not have: a response body over 64 MiB, also after
  decompression (`max_body`), headers over 64 KiB (`max_header`), and a whole request over
  120 s (`total_timeout_ms`). It refuses to follow a redirect from `https` to `http` unless
  `allow_downgrade` is set, and drops `authorization` and `cookie` on a redirect to another
  server. Header names and values with line breaks are an error.
- `compress` decompression stops with an error past `max_output` bytes, 256 MiB unless given
  (`max_output: 0` for no limit).
- WebSockets send a ping after 30 s of silence and close the connection after 60 s with no
  frame at all (`ping_ms`, and the server's `ws_ping_ms`). Frames RFC 6455 forbids, such as
  control frames over 125 bytes, end the connection.
- Database pools wait at most 30 s for a free connection (`acquire_timeout_ms`, and
  `waitQueueTimeoutMS` for MongoDB) and retire connections after 10 minutes unused or an hour
  of life. A PostgreSQL or MongoDB server asking for more than 1,000,000 SCRAM iterations is
  refused.
- `net.Listener.accept` and `accept_blocking` take `handshake_ms`; `net.connect`'s
  `timeout_ms` now covers the name lookup and every address together, not each address.
- `regex`'s module comment no longer says no pattern can make it slow: `find_all` and the
  functions built on it can be quadratic for patterns such as `x*y|x`; docs/std/regex.md gives
  the bounds.

**New**

- HTTP server: `max_request_line`, `max_headers`, `max_parts`, `handler_timeout_ms` (503,
  handler cancelled), `tls_timeout_ms` (handshakes in the connection's own task),
  `shutdown_timeout_ms` (a graceful `stop`), `ws_max_message`, `ws_ping_ms`; a handler's
  `connection: close` is honoured.
- HTTP client: `connect_timeout_ms`, `tls_timeout_ms`, `max_per_host`, `max_idle_per_host`,
  `idle_timeout_ms`, `verify`, `ca_file`, and proxy credentials from `http_proxy`.
- `net.Listener.accept_plain` and `handshake`; TCP keep-alive on every connection (a vanished
  peer is noticed in about two minutes); `net.Conn.timeout_ms` is public.
- PostgreSQL `query_timeout_ms` with cancel requests and MySQL `query_timeout_ms` with
  `KILL QUERY`, which leave the connection usable; `sslrootcert`; Redis `verify` and
  `ca_file`; MongoDB `tlsCAFile`, `tlsAllowInvalidCertificates`, `tlsAllowInvalidHostnames`;
  `is_timeout` in each.
- `redis.Decoder` goes on from where it stopped, so a reply in many pieces is checked once;
  regex groups are found in a second pass over the match only.

## The next step

In order, each with the example above (or a new one) as its test.

### 1. A `sqlite` module (done)

Most programs need a database. SQLite, loaded like OpenSSL (with `dlopen`, so programs build
without it). Done: [docs/std/sqlite.md](std/sqlite.md) describes the module, and
`compiler/tests/programs/std_sqlite.uni` tests it. The notes service keeps its notes in
SQLite, with the same output, and still finds them after a restart; it runs clean under the
three sanitizers. The plan was:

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

### 2. A second program of a different shape

A command-line tool, as the other half of what Uni is for: for example a `grep`-like search
over a folder, with arguments, `fs` walks, `spawn` for parallel reads, colored output and an
exit status. Its own `test` blocks and an `.out` file, like the notes service.

### 3. Performance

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
- **Editing one file compiles only that file's C.** A debug build is a C file per Uni file,
  with the standard library's functions and the helpers shared out among units of their
  own, each compiled in parallel and kept in the build cache by a hash of its C
  ([how a program is built](../compiler/README.md#how-a-program-is-built)). A unit holds
  only the declarations it uses, so an unchanged file's C stays the same text and its object
  file is reused. The runtime is compiled once per C compiler and flags, its functions and
  its state (`UNI_GLOBAL`, which replaced its last `static` variables) in one object file,
  its header precompiled with clang. Release builds stay one C file: the C-parity gate gives
  the same results as before, since their C is unchanged. The notes service, on a 4-core
  Linux machine with clang 18, `uni build` timed by `UNI_CACHE_DIR` state:

  | Build | One C file (before) | In parts |
  |---|---|---|
  | First, empty cache (the runtime compiled too) | 0.46s | 0.38s |
  | New program, runtime cached | 0.45s | 0.25s |
  | Nothing changed | 0.011s | 0.011s |
  | A comment line added to `web/api.uni` | 0.45s | 0.12s |
  | A string changed in `web/api.uni` | 0.43s | 0.14s |
  | The same edit with `-g` | 0.68s | 0.16s |
  | The same edit with `UNI_CC=gcc` | 1.11s | 0.18s |

  Of an edit's 0.12s, about 0.04s is the front end, 0.045s compiling `api.uni`'s 41 KB of
  C and 0.04s linking. The parts cost more processor time in all (0.7s instead of 0.45s for
  a new program: each C file starts the C compiler again, about 20 ms here), which is why
  the standard library is shared out among units of up to 64 KB rather than one per file.
  `uni dev` libraries are built against the precompiled runtime too, which took a reload
  of a small loop from about 100 ms to 80 ms and of a small HTTP server from 160 ms to
  120 ms on the same machine.

Still to do:

- **A new program's first build still compiles everything** (0.25s for the notes service,
  0.7s of processor time). The standard library's units depend only on which of its
  functions a program reaches, so programs that use it alike share them through the cache;
  a precompiled standard library would save the rest. Linking (0.04s) is now a third of an
  edit's cost.
- **Exits in ordinary functions repeat their cleanup**, as async functions did: code size
  grows with exits × variables. Shared cleanup labels would shrink the C further.
- The event loop waits with `poll()` on macOS, which is O(connections) per wakeup; Linux
  uses `epoll` since the load tests in `bench/load/` (see [performance.md](performance.md))
  showed it mattered. `kqueue` would do the same on macOS.

### Done when

- The example programs and their scenarios pass under all three sanitizers.
- Every rough edge found is fixed or written up in `SPEC.md` as a decision.
- Then step 7 (editor tools, [editor-tools.md](editor-tools.md)) and step 8 (live reload,
  [live-reload.md](live-reload.md)) start, before the desktop platform layer.
