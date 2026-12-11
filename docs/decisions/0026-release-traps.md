# 0026: Release builds keep the division-by-zero and `!` traps, and warn on `assert` with effects

- Status: accepted
- Date: 2026-12-10
- Changes: SPEC.md section 15 (the table, §15/bugs, §15/release-traps), section 7
  (§7/assert) and section 17 (§17/release-flags); W0005; `-fno-strict-aliasing` in every
  build; the pull request that adds this record

## Context

Section 15 left five bugs unchecked in a release build: integer overflow, shifts, `as`,
division by zero and `opt!` on `None`. An audit of the runtime found that the last two are
not like the others:

- **They cost almost nothing.** Each is one comparison against zero right next to the work it
  guards: a division already waits for its divisor, and `!` already loads the tag or pointer
  it tests. Overflow checks, by contrast, sit on every `+` in a hot loop and block
  vectorisation.
- **Without the check they are not just wrong numbers.** On x86 a division by zero is a
  `SIGFPE` with no message and no position; on ARM it gives 0 and the program carries on.
  `!` on `None` reads whatever the empty value holds: a null pointer for a `Box` or a
  `String` (a `SIGSEGV` far from the cause), or a zero for a number, silently.
- **The C compiler makes it worse.** Division by zero and reading `None`'s payload are
  undefined behaviour in the C Uni produces, so clang may assume they never happen and remove
  the code around them.

The same audit found two neighbouring problems with what release builds leave out.

- `assert` is removed with its condition, so `assert stack.pop() == Some(3)` pops in a debug
  build and not in a release build. Nothing said so where it was written.
- Unsafe code that reads memory through a pointer cast to another type (`p as *f32` on a
  `*i32`) is allowed by section 14, but C's type-based aliasing rules let `-O3` assume an
  `int` and a `float` never share memory. A store through one could be reordered past a load
  through the other, and the program read a stale value.

## Decision

- **Division and remainder by zero trap in every build**, with the debug build's message
  ("division by zero: 7 / 0", "division by zero: 7 % 0") and position, as do `/=` and `%=`.
  `MIN / -1` and `MIN % -1` stay unchecked in a release build, with the other overflows.
- **`opt!` on `None` traps in every build**, with "unwrapped `None` with `!`".
- **W0005** warns when an `assert` condition makes a call that changes a place given as `mut`
  (a mutating method such as `pop` or `push` included) or contains an `await`. Its safe fix
  works the condition out in a `const` before the `assert`, so both builds do the same thing.
- **Every build passes `-fno-strict-aliasing`** to the C compiler, so a cast pointer reads
  what is in memory. Native C sources of a package keep their own flags.

## Alternatives

- **Keep them unchecked and document it better.** The cost the check saves is too small to
  measure in the benchmarks, and the failures it allows are the hardest kind to trace.
- **Check every overflow in release builds too**, as some languages' checked modes do.
  `--checked` already does that for those who want it; on by default it costs real speed in
  numeric loops, which is why section 15 leaves it out.
- **Keep `assert` conditions with effects in release builds**, running the condition but not
  the check. Then `assert` would no longer be free in a release build, and whether a
  condition has effects depends on what the functions it calls do; a warning at the place
  makes the difference visible instead.
- **Forbid effects in `assert` (an error).** Asserting on a value a mutating call returns is
  legitimate in tests, which always run in a debug build; a warning with a fix is enough.
- **`-fno-strict-aliasing` in release builds only.** Debug builds are `-O0` and do not depend
  on it, but one flag for all builds keeps the two from differing for a reason nobody looks
  for.

## Consequences

- A release program that divides by zero or unwraps `None` now stops with a message and
  status 101 instead of crashing with a signal, misbehaving silently or doing whatever the C
  optimiser made of it.
- Each integer division or remainder in release code carries one predictable branch, and
  each `!` one test of the value it already loads. Code that divides in a tight loop by a
  value the C compiler cannot see is nonzero pays that branch.
- `-fno-strict-aliasing` can stop clang from keeping some values in registers across stores
  of another type. Uni's own code rarely mixes pointer types, so generated code is rarely
  affected.
- Programs with an `assert` that changes something now get W0005; `uni fix` rewrites them.
