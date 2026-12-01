# 0008: `select`, receives with a time limit, `RwLock<T>` and `Atomic<T>` are part of the language

- Status: accepted
- Date: 2026-11-30
- Changes: SPEC.md sections 21 and 23; `compiler/src/runtime_sync.h`, timers in
  `compiler/src/runtime_async.h`

## Context

Services built in Uni had to work around four missing pieces:

- **Waiting for the first of several things.** `http` raced a handler against its time limit
  by giving both a channel to send to and receiving once (`answer_within`), and its accept loop
  woke every 200 ms to look at a flag. A worker that takes jobs until told to stop could not
  wait on its job channel and its stop channel at once. Written over `Channel` alone, a helper
  that waits on several receives loses values: a receive that finishes after another has won
  takes a value nobody gets.
- **Receiving with a time limit**, for replies that may never come.
- **Many readers, one writer.** Settings and routing tables are read by every request and
  changed rarely; a `Mutex` makes every reader wait for every other.
- **Counters and flags** without a lock.

The first needs the runtime to wait on several tasks at once; the third hands out a place to
its value as `Mutex.lock()` does, which needs the checker. Neither can be written in Uni, so
the experimental `sync` module could not have them.

## Decision

- **`select`**, a statement. In async code each arm awaits a task (any task); all start in the
  order written, the first to finish runs its arm, the rest are cancelled before the arm's body
  runs, and the first written wins a tie. Because a cancelled receive already gives back a value
  it got (section 21, cancellation), no value is lost. Outside async code, arms receive with
  `receive_blocking()` and one may wait `time.sleep_blocking(ms)`; the runtime registers one
  waiter per arm, and a channel hands a value only to the arm that wins, so the losing channels
  are not touched at all.
- **`ch.receive_timeout(ms)`** and `receive_timeout_blocking(ms)`, giving `Result<T?>`: the
  timeout is an error ending in `timed out`, as every time limit in the standard library is, so
  `?` passes it on and `net.is_timeout` recognises it. `ch.is_closed()` came with them.
- **`RwLock<T>`**: `read()` and `write()` follow every rule of `lock()`. Writers are preferred
  (a waiting writer keeps new readers out), and the readers that waited during a write go before
  the next writer, so neither side starves.
- **`Atomic<T>`** for integer types and `bool`: `load`, `store`, `swap`, `compare_exchange`,
  `fetch_add`, `fetch_sub`, `fetch_max`, `fetch_min`, all sequentially consistent.
- Cancelled timers now leave the timer heap at once, so a `select` in a loop that loses a long
  timer each time does not pile timers up.

## Alternatives

- **A function over a list of channels** (`sync.select(channels, timeout)`) needs every channel
  to hold the same type, and cannot race a task or a timer. A function that only says which
  channel is ready, leaving the receive to `try_receive`, lets another receiver take the value
  in between, so callers must loop. A statement handles any mix of types and any task.
- **`select` as a keyword.** Adding a keyword breaks programs that use the name, which only an
  edition may do. `select` is a keyword only at the start of a statement before `{`, where a
  name could not stand.
- **`time.timeout(ms, task)`** for racing one task: `select` with a timer arm does the same and
  more, so there is one way to do it.
- **A memory ordering parameter** on atomics (`Relaxed`, `Acquire`, ...). The orderings weaker
  than sequential consistency are a frequent source of bugs that tests rarely find. On x86-64
  every read-modify-write costs the same at any ordering, and loads do too; on AArch64 the
  sequentially consistent forms are single instructions (`ldar`, `stlr`, `ldaddal`). The cost is
  small and visible, and an ordering parameter can be added later without breaking anything.
- **`RwLock` and `Atomic` in the prelude.** Adding prelude names breaks programs that declare
  them; instead a program's own type of either name hides the built-in one.
- **`Once` and lazily initialised globals** are deferred: [proposal](../proposals/lazy-const.md).

## Consequences

`select` and the timeouts replace the channel workarounds in `http` when that module is next
changed. Each `RwLock` and `Atomic` is a heap object behind a handle, like `Mutex`: one
allocation when made, one pointer to follow on each use. A blocking `select` costs one mutex
and condition variable on the thread's stack and one waiter per arm, nothing on the heap.
