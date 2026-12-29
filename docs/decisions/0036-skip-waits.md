# 0036: A test marked `@skip_waits` ends its sleeps at once and moves its clocks ahead

- Status: accepted
- Date: 2026-12-29
- Changes: SPEC.md section 20 ("Skipping waits"); `compiler/src/runtime.h`, `runtime_async.h`,
  `runtime_sync.h` and `runtime_std.h`; the pull request that adds this record

## Context

Code that retries, polls or gives up after a time is slow to test, because its tests wait as
long as it does. In Pilot, a program of 617 tests, 12 tests that do little but sleep took 22.6 of
the 44.6 seconds all of them take added together. Such code could take its clock as an argument,
but then every function between the test and the sleep passes one along.

## Decision

The mark is on the test: `@skip_waits`. In it `time.sleep_blocking` and the time limits of
blocking receives end at once, and the event loop goes to its next timer when nothing else can
run. Each time, `time.now_ms` and `date` go ahead by the time skipped. Between waits the clocks
run as they always do.

The test's clock is its own. Another program, a thread, a socket or a file watch lives by the
real one, so a test that skipped waits while one of them worked would give up on it too early.
Starting one stops the test with a message that says to take the mark off.

A release build has none of this in it, nor has any program built as one C file unless it's a test
program with such a test. The runtime that debug builds share has it always, so that `uni run` and
`uni test` go on sharing objects. There it costs one comparison for each sleep.

## Alternatives

- **Every test skips its waits.** Of 12 Pilot tests that sleep beside a program, thread or socket, 3
  failed and 2 became slower with a clock that jumps.
- **Let threads and programs run, and skip only while none does.** Tokio does so for blocking
  tasks. Which waits are skipped would then depend on how fast a thread is, and a test could pass or
  fail by it.
- **A clock that stands still between waits**, as Tokio's paused clock does. The times are then exact,
  but `while time.now_ms() < end { }` never ends. Here a test compares with `>=`.
- **A clock passed as a value.** Possible today with an interface, and right for code whose logic
  is about time. It's much to ask of code that only waits.

## Consequences

A test of a retry or a time limit runs in milliseconds, with no change to the code it tests.
C code that reads the system's clock, or starts threads by itself, isn't seen: a test that relies
on it shouldn't be marked.
