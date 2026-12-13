# 0027: A cancelled task gives a channel's value back, async work stays on the loop's thread, and writes to a connection take turns

- Status: accepted
- Date: 2026-12-10
- Changes: SPEC.md section 21 (scheduler, cancellation, network, threads, mutex); E0704 for
  async calls and `time.sleep` in a closure given to `spawn`; `std net` (`connect` waits 30
  seconds by default); `std sync` (`WaitGroup`); the async runtime; the commits that add this
  record

## Context

An audit of the async runtime found programs that lost values, hung, or crashed:

- A task cancelled while its `select` or `receive()` had a value waiting went on once to take
  it (as section 21 promised for any finished task), but a `select` arm that had not run yet,
  or a `Semaphore.acquire` that was being cancelled, then dropped it: a value from a channel, or
  a permit, was gone. A `WaitGroup.wait()` cancelled after its wake was sent left that wake in
  the channel, and the next `wait()` returned at once with work still running.
- A closure given to `spawn` runs on a worker thread, but could call an `async fn`, `time.sleep`
  or anything returning a task. The task was put on the loop's queues from the worker, with no
  lock, and the program crashed or hung.
- `net.connect` ran its whole connect on a worker thread of the `spawn` pool, with no time limit:
  a few connects to an address that never answers took every worker, and every `spawn` after
  them waited. Waiting for a child process did the same on systems without pidfds.
- Two tasks writing to one connection could each be part-way through a write; the bytes of their
  messages were mixed on the wire (a WebSocket's frames, a ping's pong).
- A task whose `await` always found its value ready (a busy channel, a socket with data waiting)
  never let any other task run.

## Decision

- **A channel's value goes back.** A receive that has a value, but whose task is cancelled before
  it goes on, gives the value back to the front of the channel; the task stops at that `await`
  or `select` without it. Other finished awaits keep "go on once". A `Semaphore`'s permit and a
  `WaitGroup`'s wake are channel values, so they are kept too; a `WaitGroup` also numbers its
  rounds, so a wake from an earlier round is never taken for the current one.
- **Async work belongs to the loop's thread.** Calling an `async fn` or `time.sleep` in a
  closure given to `spawn` is E0704, with the `_blocking` function named as the fix. Starting a
  task, a timer or a wait on a socket any other way off the loop's thread (through a function
  that returns a task, or from a thread C started) stops the program with a panic naming the
  `_blocking` functions and `Channel` as the ways out.
- **Connecting waits in the loop.** Only the host name lookup leaves the loop, on a small pool of
  its own threads (at most 16); the connect itself is non-blocking, tries each address in turn,
  and has a time limit of 30 seconds unless the call names another (0 means none). Waiting for a
  child on a system without pidfds uses a thread of its own per child, not a `spawn` worker.
- **Writes take turns.** The writes waiting on one connection form a queue; each is written whole
  before the next starts, in the order the tasks started them.
- **An await that never waits still yields.** After 128 awaits in a row that found their task
  finished, the task goes to the back of the queue while the loop looks at its timers, sockets
  and threads.

## Alternatives

- **Keep "go on once" for channel receives and fix each user.** `select`, `Semaphore` and
  `WaitGroup` could each check for the case, but every program's own loop around `receive()`
  would need the same care; giving the value back fixes them all.
- **Let spawned closures start tasks and hand them to the loop.** It needs a lock or a queue on
  every task start, which the single-threaded loop avoids, and the task's result would still
  have to cross back to the worker; the `_blocking` functions already do this.
- **No default time limit for `connect`.** That is what C's `connect` does, but a connect to a
  host that drops the packets then waits for minutes (the system's own limit), which a server
  calling another server rarely wants. 30 seconds is longer than a working connect takes.
- **A lock per connection, held by the writer.** Section 21 keeps locks out of async code; the
  queue gives the same order without one.

## Consequences

- A program that relied on a cancelled task taking a channel's value now finds it still in the
  channel (it reads it next time instead).
- Programs that called async functions in `spawn` stop compiling (E0704); they wanted
  `_blocking` versions.
- A connect that takes more than 30 seconds now fails with "timed out" unless given a longer
  limit.
- Each `await` counts, and each task start checks which thread it is on: a few instructions on a
  path that already takes far more.
