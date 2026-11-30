# 0004: Release builds keep the `shared mut` checks, and leave out only those that cannot fail

- Status: accepted
- Date: 2026-11-27
- Changes: SPEC.md sections 10.5 and 15; commits 02492e1, 9004d02, a4ed60a and 63cf164;
  [dogfooding.md](../dogfooding.md) items 10, 13, 14 and 17

## Context

A `shared mut` object may be changed through any of its handles. A view made through one
handle, while a change through another frees what it points into, reads freed memory; the
compiler cannot see the other handle, so it cannot refuse such a program. Debug builds
counted the changes to each place in the object and stopped the program when a view's place
had changed. A plain `uni build --release` left those checks out, so safe code could read
freed memory in the build that ships.

## Decision

Every build keeps the checks. A release build works out what each function, loop body,
iterator chain and call may change, following its calls (a function value, an interface
method, C and `await` may change anything), and keeps a view's or a loop's check only if what
runs meanwhile could change what it depends on, a call's hold only if the call could change
what it holds, and a counter only if a kept check reads it. An object whose checks are all
left out has no counters. Places are told apart exactly as the compiler tells them apart, so
code it accepts is never stopped.

## Alternatives

- **Checks in debug builds only.** Fast, but a safe program could corrupt memory once
  released, which design rule 1 does not allow as the price of speed.
- **Forbid views through `shared mut` handles.** Safe and simple, but every read of a field
  would copy it.
- **Keep every check in release.** Measured: 0%, 30%, 0% and 17% slower on a benchmark of
  counters, objects in a list, views passed to calls and a graph.

## Consequences

On that benchmark the release build is within the noise of one without checks, and its
objects are as small. Programs without `shared mut`, such as the CSV benchmark and the
C-parity kernels, build to the same C as before. Making a change visible to the analysis is
now part of adding any operation that can change a value.
