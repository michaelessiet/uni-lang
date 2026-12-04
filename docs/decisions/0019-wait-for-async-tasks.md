# 0019: `task.wait()` waits for async tasks too, running the event loop on the main thread

- Status: accepted
- Date: 2026-12-04
- Changes: SPEC.md section 21 ("Waiting outside async code"); `compiler/src/runtime_async.h`;
  the test program `compiler/tests/programs/task_wait_async.uni`; the commit that adds this
  record. Needed by the `ui` module's `Effect` and `Stream` elements (milestone U3 of
  [docs/proposals/ui.md](../proposals/ui.md)).

## Context

An `Effect` element starts a task when it appears (`run: () => load_file(path)`) and gives its
result to a handler on the main thread. The framework is synchronous code: `ui.run` and
`ui.testing` drive a component without being async themselves, and a `test` block is not async.
Before this change such code could start an async task, through a closure, but could not make it
run: `task.wait()` worked only on tasks from `spawn` and stopped the program otherwise, and the
event loop ran only under an `async fn main`.

## Decision

`task.wait()` on an async task, outside async code, on the main thread, runs the event loop
until that task finishes, then gives its result as it does for a spawned task. Other tasks that
are ready run meanwhile, in their turn; those not finished when the task waited for is done stay
where they are, for the next `wait()` or for `main`'s loop. Detached tasks are not cancelled and
timers are not ended at that point, as they are when `main` finishes. On another thread it stops
the program with a message, since async tasks run on the main thread; inside code the event loop
runs it stops the program too (the checker already refuses that case, E0703, through
`@blocking`).

Calling an `async fn` from synchronous code stays E0704: a closure starts the task
(`const start = () => fetch(url)`, `start().wait()`), as section 21 already allows.

## Alternatives

- **An async `ui.run` and async tests.** Every program and test of an interface would be async,
  and a component's handlers, which take `mut` parameters, could not be called from async code
  (E0705).
- **A separate function, `run_until(task)`, in the runtime.** The same thing under a second
  name; `wait()` already means "block until this finishes and give me its value".
- **Allowing `async fn` calls from synchronous code.** Would make `fetch(url).wait()` read
  better, but would also let synchronous code start tasks that never run, which E0704 exists to
  prevent; a closure says on purpose that a task is being started.

## Consequences

A synchronous `main`, a `test` or a framework can run async work in steps: the `ui` module runs
its effects' and streams' tasks this way, under `ui.run` and when a test asks
(`Tester.run_effects`). The loop's setup (its wake pipe and epoll instance) is made once, by the
first loop that runs, whether `main`'s or a `wait()`'s.
