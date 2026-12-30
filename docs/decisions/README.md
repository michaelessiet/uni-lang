# Decisions

Each file here records one decision about the language, its standard library or its tools:
what was wrong or missing, what was decided, what else was considered, and what it costs.
[docs/stability.md](../stability.md) says when a record is needed: any change to the language
or to the stable standard library, made in the same pull request as the change to SPEC.md.
Records are never deleted; a decision changed later gets a new record that names the one it
replaces.

| Record | Decision | Date |
|---|---|---|
| [0001](0001-drop.md) | Structs and enums may declare `drop`, which runs once when the owner ends | 2026-11-30 |
| [0002](0002-box-copy.md) | `.copy()` on a `Box<T>` gives a `Box<T>` | 2026-11-30 |
| [0003](0003-evaluation-order.md) | Operands, arguments and assignments are worked out in the order written | 2026-11-30 |
| [0004](0004-shared-mut-checks-in-release.md) | Release builds keep the `shared mut` checks, and leave out only those that cannot fail | 2026-11-27 |
| [0005](0005-box-reaches-through.md) | A box stands for its value in operators, patterns and `.*` | 2026-11-30 |
| [0006](0006-stability-and-editions.md) | A stability promise for 1.0, editions, version requirements, `@deprecated` and `@experimental` | 2026-11-30 |
| [0007](0007-user-interfaces-after-1.0.md) | User interfaces move out of the 1.0 specification into a proposal | 2026-11-30 |
| [0008](0008-select-rwlock-atomic.md) | `select`, receives with a time limit, `RwLock<T>` and `Atomic<T>` are part of the language | 2026-11-30 |
| [0009](0009-std-api-guidelines.md) | The standard library follows written API guidelines, and postgres, mysql, redis and bson become stable | 2026-12-01 |
| [0010](0010-named-evaluation-order.md) | Named fields and arguments are worked out in the order they are written | 2026-12-02 |
| [0011](0011-release-bounds-checks.md) | Release builds check indexes and slices, and `unsafe { x.get_unchecked(i) }` is the opt-out | 2026-12-02 |
| [0012](0012-c-callbacks-and-structs.md) | C can call Uni through `@export fn` and `extern fn` pointers, and C structs pass by value | 2026-12-02 |
| [0013](0013-ui-framework-now.md) | Uni gets its own GPU-drawn user interface framework, developed now as an experimental module (replaces the timing of 0007) | 2026-12-02 |
| [0014](0014-ui-syntax.md) | Interfaces are written as components, with element constructors, children blocks and handlers (replaces the model of 0013) | 2026-12-02 |
| [0015](0015-children-blocks-and-implicit-members.md) | A block after a call can list a `List<T>` argument, members can be written without their type, and fields holding functions are called like methods | 2026-12-03 |
| [0016](0016-closure-modes-and-float-literals.md) | Integer literals type as floats where one is expected, and `fn` types carry `mut` and `own` | 2026-12-03 |
| [0017](0017-component-types.md) | Structs that implement `ui.Component` are component types, called like elements, with `@state` fields | 2026-12-03 |
| [0018](0018-native-sources.md) | Packages list C and C++ sources in `uni.toml`; the standard library vendors HarfBuzz and FreeType as source | 2026-12-03 |
| [0019](0019-wait-for-async-tasks.md) | `task.wait()` waits for async tasks too, running the event loop on the main thread | 2026-12-04 |
| [0020](0020-closure-inference-order.md) | Closures that can tell a type parameter are checked before those waiting on it | 2026-12-04 |
| [0021](0021-format-closing-lines.md) | A line that starts by closing a bracket goes back to the line that opened it | 2026-12-04 |
| [0022](0022-objective-c-classes.md) | Objective-C classes are declared in Uni and written out as Uni | 2026-12-05 |
| [0023](0023-five-platforms.md) | Uni builds for Windows, Linux, macOS, iOS and Android from one source (replaces the platform scope of 0013) | 2026-12-09 |
| [0024](0024-target.md) | `@target(...)` keeps declarations and imports for some systems only, with `@target(else)` as the fallback; files named for systems (`notify.macos.uni`) stand in for a module there; `os.TARGET` names the system | 2026-12-09 |
| [0025](0025-assets.md) | A project's assets are the files of its `assets` folder, named by their path: `assets.read`, `assets.text` and `ui.asset` check the path when compiling; `uni run` reads the folder and `uni build` puts the files into the program; editors complete the paths | 2026-12-10 |
| [0026](0026-release-traps.md) | Release builds keep the traps on division and remainder by zero and on `!` of `None`; W0005 warns on an `assert` whose condition changes something; every build passes `-fno-strict-aliasing` | 2026-12-10 |
| [0027](0027-async-runtime-safety.md) | A cancelled task gives a channel's value back, async work starts only on the loop's thread (E0704 in `spawn`), `net.connect` waits in the loop with a 30-second default limit, and writes to a connection take turns | 2026-12-10 |
| [0028](0028-network-hardening.md) | The HTTP client sends a request again only when that cannot do it twice; `http.stream` and `http.event_stream` take a `gone` channel the server closes when the stream is over; `json.Value` gains `Int`, kept exactly; `encoding.base64_decode` is strict; unsafe response headers get 500 | 2026-12-10 |
| [0029](0029-postgres-passwords-need-tls.md) | `postgres` sends a password in clear or as MD5 only over TLS unless `password_without_tls` is set, and a SCRAM login needs the server's proof | 2026-12-10 |
| [0030](0030-views-outlive-nothing.md) | A view never outlives what it points into (E0318), views stored in values and generics are tracked, and a place lent as `mut` inside a `shared mut` object is not viewed through another handle | 2026-12-11 |
| [0031](0031-system-text-and-output.md) | Text the system gives is made valid with U+FFFD, text with a zero byte is refused, `fs.write_*` and `file.copy` replace a file through a rename, and standard output that cannot be written ends the program (quietly for a closed pipe, with status 1 otherwise) | 2026-12-10 |
| [0032](0032-date-offsets-leap-seconds-android.md) | `date` keeps the seconds of offsets (`offset_extra_ms`), reads a second of 60 only as a leap second and as the moment after it, and reads Android's zone setting and one-file database | 2026-12-10 |
| [0034](0034-keyed-map-hash.md) | Map and Set keys are hashed under a random per-process key with a fast folded-multiply hash (as Go's runtime and foldhash do), not SipHash | 2026-12-11 |
| [0035](0035-a-panic-fails-its-request.md) | A panic in an HTTP server's handler fails that request with 500 and the server goes on; panics elsewhere still end the program | 2026-12-11 |
| [0036](0036-skip-waits.md) | A test marked `@skip_waits` ends its sleeps at once and moves its clocks ahead by as much; it stops at another program, thread, socket or file watch | 2026-12-29 |
| [0037](0037-test-changed.md) | `uni test --changed` leaves out a test when exactly the code it can reach has passed on this machine; plain `uni test` runs everything | 2026-12-29 |
| [0038](0038-skipped-tests.md) | A test for other systems, and one that calls `testing.skip(why)`, is shown as skipped with why, and not counted as passed | 2026-12-30 |
| [0039](0039-same-maths.md) | `math.sin`, `cos`, `tan`, `atan2`, `exp`, `ln` and `pow` are uni's own, the same to the last bit on every system (proposed) | 2026-12-30 |

## Writing one

Name the file `NNNN-short-title.md`, with the next number, and add a row above.

```markdown
# NNNN: The decision, as one sentence

- Status: accepted (or: proposed, replaced by NNNN)
- Date: YYYY-MM-DD
- Changes: SPEC.md sections, and the commits or pull request

## Context
What was wrong or missing, with the programs that showed it.

## Decision
What the language or library does now.

## Alternatives
What else was considered, and why not.

## Consequences
What it costs, what it breaks, and what it makes possible.
```
