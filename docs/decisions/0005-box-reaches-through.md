# 0005: A box stands for its value in operators, patterns and `.*`

- Status: accepted
- Date: 2026-11-30
- Changes: SPEC.md sections 4 (Boxes), 6, 9.2 and 10.2;
  `compiler/tests/programs/box_ergonomics.uni`

## Context

Fields and methods were reached through a box (`b.x`), and a box converted to its value where
a `T` was wanted, but nothing else reached through it. Writing the box `.copy()` change
([0002](0002-box-copy.md)) found three gaps, each of which would have needed a breaking
change once programs worked around it:

- a `Box<i64>` could not be used in arithmetic or comparisons: `b + 1` was a type error;
- `match` did not look inside a box, so `Node(v, Leaf, _)` on a tree whose children are
  `Box<Tree>` needed a nested `match` for each child;
- there was no way to name the value itself outside `unsafe`, so the whole value could not be
  replaced in place or moved out.

## Decision

A `Box<T>` has one owner and no identity of its own, so wherever it is used for what it
holds, it reaches through to the `T`:

- **Operators read the value.** An operand that is a `Box<T>` stands for the `T`: `b + 1`,
  `-b`, `b < c`, `0 == b`, `b as f64`. `a == b` on two boxes compares what they hold, as it
  already did.
- **Patterns look inside.** A pattern other than a name or `_`, given a `Box<T>`, matches the
  `T` inside, at any depth, and exhaustiveness looks through it. A name still binds the box
  itself, as a view, so binding moves nothing and allocates nothing. On a temporary, the arm
  may take the parts of the value inside the box, which is freed with the rest when the
  `match` ends.
- **`b.*` is the value.** The dereference of raw pointers, without `unsafe` for a box: a place
  that can be read, assigned (`b.* = v`, `b.* += 1`) and moved out of, as a field is
  (`consume(b.*)` leaves `b` moved). `b += 1` on a box is E0104 with the fix `b.* += 1`,
  since it reads as changing the box.

## Alternatives

- **Explicit dereference only** (`b.* + 1`). Consistent but noisy, and inconsistent with
  fields and methods, which already reach through.
- **A field, `b.value`.** Clashes with a field of `T` named `value`, which `b.value` already
  reaches.
- **A prefix `*b`.** New syntax for something Uni already spells `p.*`.
- **A pattern for the box, `Box(Leaf)`.** One more thing to write where the box can mean
  nothing else; `Box.new` is not a pattern anywhere else.
- **Auto-dereference of `shared` handles as well.** A handle has an identity (`same(a, b)`), so
  `==` on handles is not obviously about the value; left for a separate decision.

## Consequences

Each of these costs one pointer load, the same as reaching a field through the box, so design
rule 1 holds. Nothing that compiled before changes meaning: every new form was an error.
Matching a box held in a variable gives views, as matching any variable does; taking its
parts needs a temporary, as for other values.
