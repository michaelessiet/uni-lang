# `sync`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. It may move into the runtime, as the read-write lock, atomics and `select`
> did, and change shape on the way. Importing it warns (W0003) unless the import is written
> `@experimental import sync` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Ways for tasks and threads to wait for each other, beyond the built-in `Mutex`, `RwLock`,
`Atomic`, `Channel` and `select` ([built-in types](builtins.md#tasks-locks-atomics-and-channels)):
a `Semaphore` that lets a set number in at once, and a `WaitGroup` that waits until a count of
jobs is done. Written in Uni over `Mutex` and `Channel`
([`compiler/std/sync.uni`](../../compiler/std/sync.uni)).

```uni
@experimental import sync
import time

async fn fetch(n: i64, gate: sync.Semaphore, done: sync.WaitGroup): i64 {
    await gate.acquire()          // at most two at once
    defer gate.release()
    defer done.done()
    await time.sleep(10)
    return n * n
}

async fn main() {
    const gate = sync.semaphore(2)
    const done = sync.wait_group()
    var tasks: List<Task<i64>> = []
    for n in 1..=4 {
        done.add(1)
        tasks.push(fetch(n, gate.copy(), done.copy()))
    }
    await done.wait()
    print("pending: {done.pending()}")
    var total = 0
    while const t = tasks.pop() {
        total += await t
    }
    print(total)

    // The same on threads.
    const workers = sync.wait_group()
    const sum = Mutex.new(0)
    var threads: List<Task<void>> = []
    for i in 1..=3 {
        workers.add(1)
        const w = workers.copy()
        const s = sum
        threads.push(spawn(() => {
            s.lock() += i
            w.done()
        }))
    }
    await workers.wait()
    print(sum.lock())
    while const t = threads.pop() {
        await t
    }
}
```

```
pending: 0
30
6
```

Both types are handles, like `Mutex` and `Channel`: copies refer to the same object, and they
may go to any task or thread. A spawned closure moves what it captures, so give it a `copy()`.

## `Semaphore`

`sync.semaphore(permits)` makes one with that many free permits.

| Method | |
|---|---|
| `s.acquire(): Task<void>` | Waits for a permit, in async code |
| `s.acquire_blocking()` | Waits on this thread. `@blocking` |
| `s.try_acquire(): bool` | Takes a permit if one is free |
| `s.release()` | Gives one back |

For limiting how many requests, connections or jobs run at once. `defer s.release()` right after
`acquire` gives the permit back on every way out, cancellation included. An `acquire` cancelled
while it waits takes no permit: one that was on its way to it stays free for the next.

## `WaitGroup`

`sync.wait_group()` makes one with a count of zero.

| Method | |
|---|---|
| `w.add(n)` | Counts `n` more jobs; call it before starting them |
| `w.done()` | One job is done. More `done` than `add` stops the program |
| `w.wait(): Task<void>` | Waits until the count is zero, in async code |
| `w.wait_blocking()` | The same, on this thread. `@blocking` |
| `w.pending(): i64` | The count now |

Any number of tasks and threads may wait at once; all go on when the count reaches zero. A
`wait` that is cancelled, as one a `select` with a time limit gave up on, stops counting as a
waiter, and a later `wait` waits for its own round.

## Not here yet

A read-write lock, atomics and `select` over several channels with a time limit need support in
the language and runtime; see the [roadmap](roadmap.md).
