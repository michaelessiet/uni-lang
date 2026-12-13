# 0035: A panic in an HTTP handler fails that request, not the server

- Status: accepted
- Date: 2026-12-11
- Changes: SPEC.md section 7 (`§7/panic`, the new `§7/panic-request`), 10.7 (`§10.7/when`),
  13 (the `http` server table) and 14 (`§14/export-panic`); `compiler/src/runtime.h`,
  `runtime_async.h`, `runtime_sync.h`, `codegen.rs`, `check.rs`; `compiler/std/http.uni`;
  docs/std/http.md; the test programs `http_handler_panic.uni`, `http_panic_fatal.uni`,
  `http_panic_worker.uni`, `http_panic_drop.uni` and `http_panic_c.uni`.

## Context

Every panic called `exit(101)`. In a server that meant one request that indexed past the end
of a list ended the process and every connection it had open, and any client could repeat
it. The audit of December 2026 listed it under "by design, still dangerous for production".
The owner's decision: "fail the request instead of the server".

Async functions are state machines whose frames are on the heap; the event loop on the main
thread calls their poll functions. When a handler panics, the C stack holds the loop, the
poll of one task, and the synchronous calls it is making. Every other task of the request is
stopped at an `await`, in a state the cancellation path already knows how to free.

## Decision

The connection task of `std/http.uni` hands the task that answers each request to an internal
builtin, `sys.contain_panic(task, fallback)` (WebSocket handlers too, with no fallback). It
gives the task a request number, which every task started under it inherits, and lists it
while it runs. `uni_run_loop` calls `setjmp` once when it starts. A panic on the main thread
(`uni_trap`, after the test runner's own jump) asks the runtime whether it can be contained:
it can when the poll running is one the loop started, its task belongs to a request whose
task has not finished, and the panic is not inside a cancellation, a `drop`, or a Uni
function C called. Then it jumps back to the loop, which:

- releases the locks this thread took since the loop started (`uni_held`), and lets go of the
  `shared mut` places that calls had held (a new per-thread list of held counters, which
  `uni_hold_on` and `uni_hold_off` keep as the counters change);
- marks the task that panicked finished and without a value (`panicked`), without running
  it again or dropping what its frame holds;
- cancels the request's task through the existing path (`uni_task_cancel`), which frees the
  frames of every task suspended under it, and has it finish with the value of `fallback`:
  a `500` response with `connection: close`, so the connection writes it and closes;
- goes on with the next task.

The panic's message is printed before any of this, as before. Awaiting a task that a panic
stopped is a panic (it has no value); a cancelled task never goes past such an `await`.
`List.retain` now keeps every element in the list until its closure has seen them all (it
swaps the kept ones forward and drops the others afterwards), so that a panic in the closure
leaves a whole list behind; `sort_by` already did, since it merges into a separate buffer.

What stays fatal: a panic on any other thread (blocking code run with `spawn`, threads C
started), in a `drop` (`uni_no_contain` is raised around user `drop` methods, since a list
being cleared would be left holding freed elements), in a Uni function C called (raised in
the C-ABI wrappers: C's frames cannot be jumped over), during a cancellation (a nested poll),
while the loop cleans up after a contained panic, in a task left running after its request
was answered, outside any server, in `run_blocking`/`handle_one_blocking`, and in `uni test`,
whose own jump keeps priority so a handler's panic still fails the test. Signals (a stack
overflow, a release build's division by zero) are not panics and end the program as before.

## Alternatives

- **A user-facing `catch`, or `recover` in handlers.** Not wanted: it would make panics an
  error-handling mechanism, and Uni reports failure with `Result`. The builtin is internal
  to `std/http.uni` (`sys` is not importable by programs).
- **Unwinding.** Running every skipped frame's drops and `defer`s needs landing pads in every
  function, or tables, which C does not give; the cost would fall on every call, panicking or
  not.
- **Cancelling the task that panicked too.** Its frame is in an unknown state: values may
  have been moved out or freed since its last `await`, so dropping them could free twice.
  It is left as it is, which leaks instead.
- **A wrapper task that awaits the request's task and reports whether it panicked.** Simpler
  in the compiler, but it costs an allocation, a task and an extra resumption of the
  connection for every request; the fallback written into the result costs nothing.
- **Containing a panic on a worker thread** (blocking code a handler spawned) and making the
  handler's `await` panic. Possible, but the job's closure and what it captured are then half
  used, the thread's waiting counters (`uni_workers_waiting`) may be mid-update, and another
  thread would have to decide whether the request is still alive. Left fatal for now.
- **`setjmp` around every poll.** Costs a `setjmp` per poll; one per loop is enough, since the
  loop's own state is all in globals and in locals set after the `setjmp`.

## Consequences

A handler's bug costs one request. What it costs:

- **Leaks.** The values in the panicking async function's frame and in the synchronous calls
  it was making are never freed: about 720 bytes in 13 blocks for a `GET` with a few headers
  whose handler indexes out of bounds (valgrind, 10 and 20 panics, per panic), mostly the
  copy of the request the handler holds; more for a larger request or a handler that had
  built more. A `shared` handle among them keeps that value alive for good, and its `drop`
  never runs; a task only that frame held runs to its end and is not freed. Nothing is freed
  twice or used after it is freed (ASan, UBSan, TSan and valgrind on the tests).
- **Skipped code.** `defer`s and drops in the skipped frames do not run; what they were
  changing stays half changed, also behind a `Mutex`, which is released rather than
  poisoned.
- **Speed.** Requests that do not panic do the same work plus a few stores: the loop keeps
  the task it is polling in a thread-local (about 5 instructions per poll), and each request
  lists and unlists its task. Measured with valgrind on a server and client in one program,
  2000 keep-alive requests: the loop's own instructions rose by about 120 per request, the
  listing by about 30, out of about 108,000 per request; the totals were within run-to-run
  noise (216.1 to 218.0 million in nine runs before, 216.0 to 217.2 million in three after;
  300 requests on fresh connections, 39.0 million before and 38.8 million after). The
  benchmark gate's instruction counts did not change.
- **Memory.** Every task is 24 bytes larger (the request number, the request's index and the
  fallback), and each thread has 2 KiB more thread-local storage for the held places.
