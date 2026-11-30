# 0002: `.copy()` on a `Box<T>` gives a `Box<T>`

- Status: accepted
- Date: 2026-11-30
- Changes: SPEC.md sections 4 and 10.2; commit 79e312c; [dogfooding.md](../dogfooding.md)
  item 15

## Context

`b.copy()` on a `Box<T>` gave the `T` inside, while `.copy()` on a `Box<any I>` gave a new
`Box<any I>`, and `.copy()` on every other type gave the same type. Generic code such as
`fn dup<T>(x: T): T { return x.copy() }` had to rewrap the copy of a box in `Box.new(...)`,
and the fuzzer's generator did the same.

## Decision

`.copy()` exists on every type and gives the same type: on a `Box<T>`, a new box holding a
copy of the value. Where a `T` is wanted (a typed variable, an argument), the copy of a box
is of the value alone, so `take(b.copy())` and `const p: Point = b.copy()` still copy just the
value, with no box made and freed. A type error about such a copy says that the copy of a box
is a box and how to copy only the value.

## Alternatives

- **Keep `T`.** One more exception to "a copy has the type of the original", which generic code
  trips over.
- **Make the copy of the value explicit only** (`b.value.copy()`). There was no such spelling;
  [0005](0005-box-reaches-through.md) later added `b.*`, and `b.*.copy()` is the same as the
  typed form above.

## Consequences

A program that used `b.copy()` as a `T` without saying so gets a type error with the fix in
its message. Completion and hover show `fn copy(): Box<T>`.
