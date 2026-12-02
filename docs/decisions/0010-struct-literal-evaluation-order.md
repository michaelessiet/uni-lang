# 0010: The fields of a struct literal are worked out in the order they are written

- Status: accepted
- Date: 2026-12-02
- Replaces: the part of [0003](0003-evaluation-order.md) and SPEC.md section 6 that worked out
  a struct literal's fields in the order the type declares them
- Changes: SPEC.md section 6 (§6/evaluation-order, and the new §6/struct-literal-order);
  `compiler/src/check.rs`, `ir.rs`, `codegen.rs`; [dogfooding.md](../dogfooding.md)

## Context

[0003](0003-evaluation-order.md) fixed the order of operands and arguments, but a struct
literal kept the order the compiler already had: its fields were worked out in the order the
type declares them, whatever order they are written in. That was written into SPEC.md as it
was, and [dogfooding.md](../dogfooding.md) left written order for later, because the move
checker and code generation would have to agree on it.

The declared order is invisible where the literal is. A reader of

```uni
const p = Pair { b: next(), a: next() }
```

has to open `Pair` to know which call runs first, and reordering the fields of a type changed
what every literal of it does. It also made the move checker's answers depend on the
declaration: `Named { name: n, size: n.len }` reads as using `n` after moving it, and was
accepted when `size` is declared first; `Named { size: n.len, name: n }` reads as fine, and was
an error (E0301) when `name` is declared first.
A call's arguments are worked out as written; a struct literal is the same thing with names,
and should behave the same.

## Decision

- The fields of a struct literal are worked out in the order they are written, as a call's
  arguments are. The fields left to their defaults are worked out after them, in the order
  they are declared. The value is the same struct whatever the order.
- The move checker follows the same order: a field may use a value that a field written after
  it moves, and may not use one that a field written before it moved.
- What 0003 decided for arguments holds for fields: a value moved in waits until the fields
  after it have their values, and a new owned value made by an earlier field is freed when a
  later one leaves with `?` or `return`.
- Arguments passed by name are unchanged: they are still worked out in the order the function
  declares its parameters, and so are a variant's fields given by name.

The checker keeps the values of a literal in the order they are written, each with the field
it belongs to. The generated C works them out into temporaries in that order where it differs
from the declared one and one of them has an effect, and builds the struct in declared order.
Literals written in declared order, almost all of them, give the same C as before.

## Alternatives

- **Keep the declared order.** It needs nothing, but a literal cannot be read on its own, and
  the move checker's answers look backwards.
- **Require fields to be written in the declared order.** It would make the question go away,
  but breaks far more programs than it fixes, and readers do not expect the order of named
  fields to matter.
- **Change named arguments too.** They have the same problem and would gain the same. They
  are left for a decision of their own, so that this one stays one change.

## Consequences

This is a change of behaviour without a warning, made before 1.0, when a minor release may
still break programs ([stability.md](../stability.md)). A program whose struct literal writes
fields with side effects in another order than the type declares them now does those effects
in the written order. `uni fix` cannot rewrite such a program to keep its old meaning, since
which literals relied on the old order cannot be told from the source; and a literal that
moved a value in a field written before a field that reads it is now an error (E0301), whose
fix (`.copy()`, or writing the fields the other way round) is offered as before.

Looking through the examples and the standard library found no literal whose output changes:
the only literals written out of the declared order have no effects, or only leave fields to
defaults that have none. The C-parity gate (`bench/run.py`) is unchanged.
