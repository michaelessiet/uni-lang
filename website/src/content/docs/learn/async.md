---
title: Async and threads
description: async functions and tasks, await, spawn for worker threads, Mutex and Channel.
sidebar:
  order: 18
---

Uni has two kinds of concurrency, and they are kept apart:

- **async tasks** take turns on one thread, switching at each `await`. Use them for waiting:
  timers, files, the network.
- **`spawn`** runs a closure on a worker thread, one per core. Use it for work that keeps the
  processor busy.

## Tasks and `await`

Calling an `async fn` starts a task at once and gives back a `Task<T>`. `await` waits for its
result. `main` can be async too.

```uni
import time

async fn ticker(own name: String, times: i64, gap: i64) {
    for i in 0..times {
        await time.sleep(gap)       // other tasks run while this one sleeps
        print("{name} tick {i}")
    }
}

async fn main() {
    const fast = ticker("fast", 3, 20)
    const slow = ticker("slow", 2, 50)
    await fast
    await slow
}
```

Both tasks run together, so the ticks come out interleaved.

## Errors in async code

An async function can return a `Result`. `await x?` means `(await x)?`.

```uni
import time

async fn checked_total(own items: List<i64>): Result<i64> {
    var total = 0
    for x in items {
        await time.sleep(1)
        if x < 0 {
            return error("negative item {x}")
        }
        total += x
    }
    return total
}

async fn main(): Result<void> {
    print("total {await checked_total([1, 2, 3])?}")
    match await checked_total([4, -5, 6]) {
        Ok(total) => print("total {total}"),
        Err(e) => print("failed: {e.message}"),
    }
}
```

## Channels

A `Channel<T>` is a queue that tasks and threads send to and receive from, in order.
`receive()` gives `None` once the channel is closed and empty.

```uni
import time

async fn producer(own out: Channel<i64>) {
    for i in 1..4 {
        await time.sleep(5)
        out.send(i * 10)
    }
    out.close()
}

async fn main() {
    const values = Channel<i64>.new()
    const task = producer(values)
    while const v = await values.receive() {
        print("got {v}")
    }
    await task
}
```

## Worker threads with `spawn`

```uni
fn fib(n: i64): i64 {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

async fn main() {
    const a = spawn(() => fib(25))
    const b = spawn(() => fib(26))
    print("fib {await a} {await b}")
}
```

A spawned closure owns what it captures. Data that several threads change goes in a
`Mutex<T>`: `m.lock()` waits for the lock and gives the value to read or change, and the lock
is released at the end of the statement.

```uni
fn main() {
    const hits = Mutex.new(0)
    var tasks: List<Task<void>> = []
    for i in 0..4 {
        tasks.push(spawn(() => {
            for j in 0..1000 {
                hits.lock() += 1
            }
        }))
    }
    while const t = tasks.pop() {
        t.wait()
    }
    print(hits.lock())
}
```

`task.wait()` blocks the thread until a task finishes, so code that is not async can collect
spawned work.

In the browser there is only one thread, so spawned work runs one piece at a time there; the
results are the same.

The full rules, including cancelling tasks, are in the
[reference](/reference/language/21-async-and-threads/).

**Try it:** give `ticker` a third task with a gap of 30.
