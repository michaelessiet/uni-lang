# 0037: `uni test --changed` leaves out a test whose code has already passed

- Status: accepted
- Date: 2026-12-29
- Changes: SPEC.md section 20 ("Only what changed"); `compiler/src/units/reach.rs`, `testrun.rs`,
  `cache.rs` and `main.rs`; the pull request that adds this record

## Context

Most edits reach few tests. The typical one of seven merges to Pilot, a program of 617 tests,
changed the code of about a fifth of them. Its own script picks the files that import what changed,
which comes to about half, and it does not follow imports of imports.

## Decision

A debug build already follows names through the generated C to find what each unit needs. The
same walk, from one test's function, finds every function, helper, method table, constant and type
the test can reach. A hash of their texts, with the runtime, the C compiler, its flags and native
code, is the test's key. A test that passes leaves its key in the build cache, and `--changed`
leaves out the tests whose key is there.

- **Places aren't in the key.** The line and column a check gives in its message are marked when
  the C is written and left out of the hash. Otherwise a line added at the top of a file would run
  every test under it. So is a test's number in its file.
- **A name that leads nowhere** means the walk doesn't understand the C. Such a test has no key
  that lasts, and runs whenever anything in its program changed.
- **A failure is never kept,** and takes back an earlier pass of the same code. Runs without the
  option keep passes and take them back too.
- **It's an option.** The walk can't see a file the test reads, the date or another program.
  Plain `uni test` runs everything, so that a green run always means every test ran. The runtime
  notes when a test uses one of these, and the last line counts them.

## Alternatives

- **By imports,** as Pilot's script does: simple, and both too much and too little.
- **By the interpreter's or the checker's view of the program** rather than the C. A change in how
  the compiler writes a drop or a copy would be missed, and generics would need a walk of their
  own. The C is what runs.
- **Leaving out by default only tests that use nothing outside,** as Blood does. In Pilot that is
  323 tests that take one second in all.

## Consequences

An edit runs the tests it can break. Each test file is still a program of its own that is read and
checked when something it imports changed, which is now most of what such a run costs. Reading each
file once and checking them in parallel is separate work.
