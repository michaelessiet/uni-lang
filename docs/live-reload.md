# Live reload: changing a running program without losing its state

Step 8 of the plan, before the desktop platform layer. Save a file and the running program
picks up the change in well under a second, keeping its state: the screen being shown, the
data loaded, open connections, the row selected. JavaScript frameworks do this with React
Fast Refresh (Next.js, React Native, Expo), and Flutter does it with stateful hot reload.
Uni compiles to C, so it cannot swap modules in a virtual machine as those do. It has to load
new machine code into a running process. In return the language itself can do the work, with
the compiler deciding what is safe to swap, rather than a framework guessing.

It comes before the UI work so that the UI toolkit is designed around it from the start
rather than fitted afterwards.

This document says what to build, in what order, and how to know it is done. Decisions marked
**Open** are for whoever implements it, recorded in `SPEC.md` once made.

## Status

Built, with tests in `compiler/tests/reload.rs`, and described in `SPEC.md` section 19:

- **`uni run --watch`**, as in mode 1 below.
- **`uni dev`**: the function table, libraries loaded at safe points, tasks finishing on the
  code they started with, errors shown while the old code runs, and a one-line report of
  each change. On the test machine an edit inside a function's body takes effect in about
  40 ms, measured from the file being saved to the program running the new code (below).
- **State across layout changes**, for a program that hands its state over with
  `dev.keep` and `dev.checkpoint(mut state)`: `main` starts again in the new code and the
  state is carried over field by field. `examples/26_live_reload.uni` is written for this.
- **Restart with a reason** for everything else.

Decisions made, and where the build differs from the plan below:

- **Hooks are a `dev` module**, with `dev.keep` and `dev.checkpoint`. `dev.reloaded()` is not
  built.
- **The host is the first build of the program itself**, not a separate executable: it is
  compiled with the runtime's state exported, and later versions are libraries that use it.
- **A change inside one function's body is checked alone** (`compiler/src/reload.rs`). The
  checked program, the monomorphized program and the code generator's decisions about it
  (which types are weak or atomic, which helpers exist, which C names are taken) are kept
  between changes. A change that edits the body of one non-generic function is parsed with
  the file it is in, compared with the old text, and only that function is checked again.
  The checked program holds byte offsets, so under `uni dev` each body is followed by 160
  spaces of room (`modules::FN_ROOM`, not in the file) and each file by room of its own: a
  body that grows or shrinks by less than that takes or gives back room, and nothing after
  it moves. A body that outgrows its room moves the rest of its file, and the functions
  after it are checked again too. Its instances are made again, its C is
  generated, and the C helpers the running program already has (drop and copy functions,
  `String` formatting) are reached through the function table rather than compiled again.
  Anything else checks and generates the whole program as before, and says why under
  `UNI_DEV_TIMINGS=1`: a declaration added, removed or changed, a generic function, `main`,
  an `extern` or `@export` function, an import, several files, errors, or a change whose
  code would need a type, helper or weak or atomic type the running program does not have.
  The tests check that both ways give the same program, warnings and panic lines as
  `uni run`.
- **Panic lines do not make moved functions change.** Under `uni dev` a function's C names
  its lines from its first line, which the library installs in the function table; a
  function that only moved down its file keeps its C and is not compiled again.
- **The patch compiler is waiting.** Between changes a C compiler is started with the
  precompiled runtime header and left reading its standard input, so a change does not pay
  for its start; the object it makes is linked with `ld -shared`. Starting clang took most
  of the 20 ms an empty C file costs. gcc writes out every `static` function of the runtime
  in every library, so the libraries are only fast with clang.
- **Changes are seen by the kernel**: inotify on Linux, kqueue on macOS and the BSDs, and
  otherwise the files' times every 5 ms (`UNI_DEV_WATCH=poll` forces that). A burst of
  writes is waited out until the file is closed and 1 ms passes with no event (3 ms with
  kqueue, which does not say when a file is closed; 15 ms when polling), and a save that did
  not change a file's text does nothing.
- **A restart from nothing builds only the new host**: a program that does not hand its
  state over is not compiled as a library of the whole program first.
- **A whole check reads only the changed files again**: the standard library's parsed files
  are handed to the next load (`modules::REUSE`, as the language server does), and the room
  after each of the program's files stays the same while it fits, so the files after it
  keep their offsets and their trees can be taken again.
- **A loaded library is taken at once**: `uni dev` sends the program `SIGURG` with the
  `load` request, which wakes a sleeping event loop or `time.sleep_blocking`, and the event
  loop of an async program (and so `ui.run`) looks for new code at every turn as well as
  when idle.
- **A reload compiles only the functions that changed**, which is finer than the one C file
  per module the plan asks for. The program is checked and generated whole, which takes
  tens of milliseconds, and the text of each function is compared with what the running
  program has. The library holds only the functions that differ; everything else is
  declared and reached through the function table. A changed signature compiles the whole
  program, since every caller changes with it. On the notes service this took a reload
  from over a second to about 190 ms. The runtime, which every version includes the same,
  is precompiled when the C compiler is clang, which took a reload of a small HTTP server
  from about 160 ms to 120 ms. Ordinary debug builds are now one C file per Uni file, each
  compiled only when its C changes ([compiler/README.md](../compiler/README.md#how-a-program-is-built));
  `uni dev`'s host and libraries are still one C file each.
- **Migration copies bytes, it does not run generated code.** The new `main` builds its
  state as usual, and the old state's fields are copied over the fields that match by name
  and layout. So a new field gets whatever `main` gave it, not only a declared default, and
  no migration function is generated. Values replaced this way, and fields that were
  removed, are not freed.
- **A field whose type changed does not force a full restart** when the state is handed
  over: that field starts again and the rest is kept.
- **An async `main` starts again with its state only when it is the one task alive** at
  `dev.checkpoint(mut state)`. Any other task holds values laid out by the old code, so
  with one running the program starts from nothing, and the report says how many there
  were. A server is always in that case: its connections are tasks.
- **Closures take new code too.** A closure is named after the function it is written in
  and its place there, and a closure value points at a stub that goes through the function
  table. A closure whose captures changed is a different closure: the ones already made
  keep their code.
- **A method called through `any Interface`** on a value boxed before the reload runs the
  new method: the table of methods calls through the function table.
- **A panic in reloaded code ends the program**, as it always does; it is not caught.
- **Safe points**: an idle event loop, `time.sleep_blocking`, and `dev.checkpoint()`. A
  synchronous program that never reaches one is restarted after three seconds, with that
  as the reason.

## Measuring a reload

`UNI_DEV_TIMINGS=1 uni dev app.uni` prints, after each change it takes, where the time went:

```
uni: phases: watch 4.5 ms, settle 0.3 ms, load 2.4 ms, check 1.2 ms, codegen 2.0 ms, compile 26.5 ms, swap 0.3 ms
uni: reloaded main.uni in 33ms (state kept)
```

`watch` is from the file's modification time to the change being seen (file times are only
as fine as the kernel's clock tick, a few milliseconds), `settle` the wait for the writes to
end, `load` reading and parsing, `check`, `codegen`, `compile`, and `swap` from the library
being ready to the program having loaded it (or having started again). The same go to
standard error as `BENCH dev_<phase>_ms=` lines, with `BENCH dev_seen_ns=` and
`BENCH dev_loaded_ns=` as wall-clock times, for `bench/compare`. When a change is not checked
alone it also says why, as in `checking the whole program: a declaration changed`.

Measured with `bench/compare` (`run.py --only uni --phases hot --hot-edits 20`) on its list
app (`uni dev` of a 530-line `ui` program, Linux, 4 cores, clang 18): from the edited file
being written to the app's first frame with the change, 20 edits each after two to warm up.

| Edit | Before: median, p95 | After: median, p95 | Path |
| --- | --- | --- | --- |
| a label's text in a view function | 931 ms, 1010 ms | 41 ms, 46 ms | body alone |
| a label's colour | 904 ms, 930 ms | 39 ms, 43 ms | body alone |
| a new method, called from a view function | 3876 ms, 4182 ms (restarted) | 416 ms, 466 ms (state kept) | whole check |
| a field added to the state struct | 3906 ms, 4037 ms | 2087 ms, 2308 ms | restart |

For the label edit about 26 ms is clang compiling the one function (its start is not on the
path), about 6 ms is the app drawing the frame, and parsing, checking and generating take
about 6 ms together. A new declaration is checked and generated whole (about 240 ms and
110 ms); a restart is mostly the C compiler building the whole program again (about 1.7 s).

## What makes this tractable in Uni

- **No mutable globals.** A program's state is held in `main`'s variables, in values reached
  from them, and in running tasks. Nothing is hidden in statics that a reload would have to
  find.
- **One state value per UI application.** `ui.run(state: ..., view: view)` (SPEC.md section
  22) holds the state outside `view`, and `view` describes the whole interface each frame.
  Reloading a UI means calling the new `view` with the same state: this is Fast Refresh's
  model, with nothing to reconcile.
- **Struct fields have defaults**, so a state struct that gains a field has a value for it.
- **The compiler knows every type's layout**, before and after the change, so it can tell
  which values can be carried over and write the code that carries them.
- **The front end is fast** (0.05s for the notes service), and the build cache exists.

## The modes, in the order to build them

### 1. `uni run --watch`: restart on change

This mode rebuilds and restarts the program when any file it imports changes. While the program is
still broken, the errors are printed and the old process keeps running. State is lost on each
restart. It is useful at once for command-line tools and servers, and is the fallback whenever a
change cannot be applied live.

### 2. `uni dev`: live reload

`uni dev path` builds the program in a form that can be reloaded, runs it, watches its files,
and on each save:

1. Checks the program. If it has errors, it prints them (and a UI app shows them in an overlay,
   as Next.js does) and keeps running the old code.
2. Compiles only the modules that changed into a new shared library (`.dylib`, `.so`,
   `.dll`).
3. Waits for a **safe point**, where no function of the program is on any stack:
   - between frames in a UI app;
   - when the event loop is idle in an async program;
   - in a synchronous program, at the next call to `dev.checkpoint()` (or never, in which
     case only `--watch` applies).
4. Loads the library, carries the state over (below), and from then on calls the new code.
5. Reports the change in one line: `↻ reloaded view.uni in 140ms (state kept)`.

How the code is swapped:

- A reloadable build calls the program's functions through a table of pointers held by a
  small host executable. A new library fills in the table again. Only `uni dev` builds have
  this indirection; release and ordinary debug builds are unchanged, which keeps the
  "as fast as C" promise.
- **Tasks keep the code they started with.** An async task is a frame struct with a resume
  point, so its layout belongs to the version that started it. Tasks that are running when
  a reload happens finish on the old library, which stays loaded until they end. New
  tasks and new requests use the new code. Erlang keeps an old and a current version of each
  module in the same way.

How state is carried over:

- If a type's layout did not change, its values are used as they are.
- If a struct gained, lost or reordered fields, the compiler writes a migration. It copies
  fields that have the same name and type, gives new fields their defaults, and frees
  removed fields. Enums migrate by variant name in the same way.
- Otherwise the change cannot be applied live, and the program is restarted as with
  `--watch`, with the reason printed: `↻ restarted: the type of Counter.count changed from
  i64 to String`. Typical causes are a field whose type changed, a new field with no default,
  a change to `main` itself, or a change to the type of a task still running. Flutter calls
  this "hot restart".
- `shared` and `weak` values keep their identity, so every handle still sees the same object.

Errors while running:

- A panic in reloaded code shows the message and source line in the terminal or overlay
  instead of ending the program. The state is left as it was before the failing frame or
  request, so you can fix the code, save, and continue.

**Open:**

- Whether hooks are part of the language or a `dev` module. For example, `dev.reloaded()`
  would be true for one frame after a reload, for code that must run setup again.
- Whether `uni dev` and `uni lsp` are one long-running process sharing the checked program,
  as described in [editor-tools.md](editor-tools.md).
- How assets such as images, fonts and styles reload once the UI toolkit has them.

### 3. On devices

For iOS and Android (step 11), the host runs on the device or simulator, and `uni dev` on the
computer builds the libraries and sends them over the network.

**Open:** iOS devices only load signed code. The simulator is fine. A device may need
libraries signed by the development certificate as they are built, or an interpreter used
only during development, which is the route Flutter and React Native take. Decide this
before step 11, not now.

## Prerequisites

- **One C file per module, compiled and cached separately.** Done for ordinary debug builds
  ([dogfooding.md](dogfooding.md)); a reload instead compiles only the functions that
  changed. The runtime's global state is out of `static` variables (`UNI_GLOBAL`, the rule
  at the top of `runtime.h`), so it lives in one place: the runtime's object file, or the
  host, not the library being replaced.
- A description of every type's layout, emitted with each build, for comparing versions.

## Tests

- `compiler/tests/reload.rs` runs `uni dev` on a scratch copy of an example, edits files the
  way a person would, and checks what the program does next:
  - `27_lens`: change how `render` draws the status bar. The next frame shows the new bar
    with the same row selected and the same filter applied.
  - `24_notes_service`: change a handler's response text. The next request returns the new
    text, the logged-in session still works, and a request already in flight finishes with
    the old text.
  - Add a field with a default to a state struct; the state is kept. Change a field's type;
    the program restarts and the reason is printed.
  - Save a file with a syntax error: the old code keeps running and the error is printed;
    fix it, and the reload happens.
- Release builds are checked to contain no reload table.
- The C-parity benchmarks in `bench/` run unchanged.

## Done when

- Editing `27_lens/lens/view.uni` while the viewer is open updates the screen within 300 ms of
  saving on the test machine, without losing the selection, filters or marks.
- Editing a handler in the notes service takes effect on the next request without dropping
  sessions or WebSocket clients.
- Every change that cannot be applied live restarts the program with a reason, rather than
  running with corrupted state. The test suite covers each reason.
- The UI toolkit (step 10) is designed to reload `view` with its state from its first version.
