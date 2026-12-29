# `time`

Waiting, and a clock for measuring how long things take. Built into the compiler. For
calendar dates and the time of day, see [`date`](date.md).

```uni
import time

async fn tick(own name: String, gap: i64) {
    await time.sleep(gap)
    print("{name} after {gap} ms")
}

async fn main() {
    const started = time.now_ms()
    const a = tick("a", 50)
    const b = tick("b", 20)
    await a
    await b
    const took = time.now_ms() - started
    print("both done in under 100 ms: {took < 100}")
}
```

```
b after 20 ms
a after 50 ms
both done in under 100 ms: true
```

The two tasks wait at the same time, so the whole program takes about 50 ms.

## Functions

| Function | Does |
|---|---|
| `time.sleep(ms: i64): Task<void>` | A task that finishes after `ms` milliseconds; other tasks run meanwhile. Async code only |
| `time.sleep_blocking(ms: i64)` | Stops the current thread for `ms` milliseconds. `@blocking` |
| `time.now_ms(): i64` | Milliseconds on a monotonic clock: only differences mean anything |
| `time.now_us(): i64` | Microseconds on the same clock, for what takes less than a few milliseconds |

## Async and blocking

`time.sleep` returns a task, so it can only be awaited in an async function or an async
closure (E0704 elsewhere). `time.sleep_blocking` is for a `main` that is not async, tests
and worker threads; an async function cannot call it (E0703).

```uni
import time

fn main() {
    const started = time.now_ms()
    time.sleep_blocking(20)
    print(time.now_ms() - started >= 20)
}
```

Under `uni dev`, `time.sleep_blocking` is also a point where changed code is taken in.

Nothing here fails. A cancelled `time.sleep` stops counting and is freed at once, so racing work against a long timer and cancelling the timer costs nothing afterwards.
