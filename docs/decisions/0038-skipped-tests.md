# 0038: A test that checked nothing is skipped, not passed

- Status: accepted
- Date: 2026-12-30
- Changes: SPEC.md section 20 ("Skipped tests"); `compiler/src/testrun.rs`, `targets.rs`,
  `check.rs`, `codegen.rs` and `runtime_std.h`; the pull request that adds this record

## Context

A run on Linux said more than it had checked, in two ways.

A test with an `@target` for other systems isn't in the program built here, but `uni test` still
counted it when it numbered the tests. Every test after it ran under the name of one before it, and
the last ones didn't run and were reported `ok`. A file with one `@target(macos)` test could hide a
failing test on Linux and show it on a Mac.

And a test that needs what isn't there, a program, a server or the system's keychain, had no way
to say so. It returned early, which is a pass.

## Decision

Both are `skipped`: a line with the test's name and why, and a count of their own in the summary,
in JSON and in JUnit. A test for other systems is skipped without being built, whether `@target` or
its file's name says so. `testing.skip(why)` skips the test that calls it, from any depth. Its type is
the one `panic` has, so it can stand after `??`.

Skipped tests don't fail a run: a test that belongs to a Mac is not a fault on Linux.
`uni test --changed` never keeps one as passed, so it runs again.

## Alternatives

- **An attribute with a condition**, `@skip_if(...)`. What a test needs is often known only by
  trying: a server that answers, a program that starts.
- **A `skip` statement.** It would take a word from every program for the use of tests.
- **An error of a certain kind**, returned from the test. Helpers would have to pass it up, and one
  that handles errors would swallow it.
- **Failing the run**, or a flag for it. The count is in the JSON and JUnit output, where a CI job
  that wants no skipped tests can read it.

## Consequences

No program can have a module of its own called `testing` at its root any more. One in a folder can,
as `ui.testing` does: a built-in module no longer hides a module with the same last name that the
file imports. A tool that reads the JSON output meets a new `result`, `skipped`.
