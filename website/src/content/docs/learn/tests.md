---
title: Tests
description: test blocks next to the code, assert, uni test, and examples in doc comments that run as tests.
sidebar:
  order: 19
---

Tests live next to the code they check, in `test` blocks. `uni test` runs them; `uni run` and
`uni build` leave them out.

```uni
fn clamp(value: i64, low: i64, high: i64): i64 {
    if value < low { return low }
    if value > high { return high }
    return value
}

fn parse_port(text: str): Result<u16> {
    const n = i64.parse(text)?
    if n < 1 || n > 65535 {
        return error("port out of range: {n}")
    }
    return n as u16
}

test "clamp keeps values in range" {
    assert clamp(5, 0, 10) == 5
    assert clamp(-3, 0, 10) == 0
    assert clamp(42, 0, 10) == 10
}

test "parse_port accepts valid ports" {
    assert parse_port("80")? == 80
    assert parse_port("65535")? == 65535
}

test "parse_port rejects bad input" {
    assert parse_port("70000").is_error()
    assert parse_port("eighty").is_error()
}

fn main() {
    print(clamp(15, 0, 10))
}
```

Run here, this prints what `main` prints. On your computer, `uni test` runs the three tests:

```sh
uni test clamp.uni
```

```
ok      clamp keeps values in range
ok      parse_port accepts valid ports
ok      parse_port rejects bad input
3 passed, 0 failed
```

- `assert` fails the test when its condition is false. It shows the two sides of a comparison, and
  which part of an `a && b` was false.
- A test may use `?`: an error fails the test.
- Each test runs in a process of its own, so one that crashes or hangs fails alone.
- `uni test` exits with status 1 if any test failed, so it fits straight into CI.

## Useful options

| Option | What it does |
|---|---|
| `--changed` | Leave out the tests whose code has passed before |
| `--fail-fast` | Stop at the first failure |
| `--timeout SECS` | Fail any test that runs longer |
| `--list` | List the tests without running them |
| `--format json` | One JSON object per test, for tools and agents |
| `--format junit` | JUnit XML for CI systems |
| `--coverage` | Report which statements the tests ran (needs gcc and gcov) |

`@serial` above a test runs it with no other test running, and `@timeout(5)` gives one test a
limit.

## Tests that wait

Code that retries, or gives up after a time, makes slow tests. Above such a test, `@skip_waits`
ends each sleep at once and moves the clock ahead by as much:

```uni norun
import time

@skip_waits
test "an hour goes by" {
    const started = time.now_ms()
    time.sleep_blocking(3_600_000)
    assert time.now_ms() - started >= 3_600_000
}
```

It takes no time, and `time` and `date` show the hour. Async code works too: timers and time
limits come in the order they would have. Such a test can't use another program, a thread
or a socket, since those wouldn't follow its clock. It fails with a message that says so.

## Only what changed

`uni test --changed` runs a test unless exactly the same code has already passed on your computer.
It follows what each test can reach, in every file, so an edit to one function runs the tests that
lead to it and no others:

```
ok      parse_port rejects bad input
1 passed, 0 failed, 2 unchanged
```

It can't see a change in a file the test reads, the date or another program. The last line says
how many of the tests left out use one of those. Before you share your work, run `uni test` with
no option: every test runs.

## Examples in doc comments are tests

A ` ```uni ` block in a `///` comment runs as a test too, so documented examples cannot go
stale. A block without `fn main` is the body of a test and can use `assert`.

````uni norun
/// Keeps `value` between `low` and `high`.
///
/// ```uni
/// assert clamp(15, 0, 10) == 10
/// ```
pub fn clamp(value: i64, low: i64, high: i64): i64 {
    if value < low { return low }
    if value > high { return high }
    return value
}
````

The full rules, and `uni bench` for benchmarks, are in the
[reference](/reference/language/20-tests/).

**Try it:** break `clamp` on purpose and imagine what `uni test` would say. Then run the
example to see that `main` still runs: tests are only built by `uni test`.
