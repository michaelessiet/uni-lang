# 0010: Named fields and arguments are worked out in the order they are written

- Status: accepted
- Date: 2026-12-02
- Replaces: the part of [0003](0003-evaluation-order.md) and SPEC.md section 6 that worked out
  a struct literal's fields and arguments passed by name in the order they are declared
- Changes: SPEC.md section 6 (§6/evaluation-order, and the new §6/named-order);
  `compiler/src/ir.rs`, `check.rs`, `moves.rs`, `mono.rs`, `codegen.rs`;
  [dogfooding.md](../dogfooding.md)

## Context

[0003](0003-evaluation-order.md) fixed the order of operands and of arguments passed by
position. Named values kept the order the compiler already had: the fields of a struct
literal, the fields of a variant given by name and arguments passed by name were worked out in
the order the type declares its fields or the function its parameters, whatever order they
were written in. SPEC.md wrote that down as it was, and [dogfooding.md](../dogfooding.md) left
written order for later, because the move checker and code generation would have to agree on
it.

The declared order cannot be seen where the values are written. A reader of

```uni
const p = Pair { b: next(), a: next() }
const q = pair(b: next(), a: next())
```

has to open `Pair` or `pair` to know which call runs first, and reordering a type's fields or
a function's parameters changed what every use of them did. It also made the move checker's
answers depend on the declaration: `Named { name: n, size: n.len }` reads as using `n` after
moving it, and was accepted when `size` is declared first; `Named { size: n.len, name: n }`
reads as fine, and was an error (E0301) when `name` is declared first. Arguments passed by
name had the same problem.

## Decision

- Named fields and arguments are worked out in the order they are written: the fields of a
  struct literal, the fields of a variant given by name, and arguments passed by name, after
  the arguments passed by position and, for a method, after its receiver. Those left to their
  defaults are worked out after the written ones, in the order they are declared.
- The value made, or the arguments the function is given, are the same whatever the order.
- The move checker follows the same order: a value may be used by one written before the one
  that moves it, and not by one written after.
- What 0003 decided for arguments holds for all of them: a value moved in waits until the
  others have their values, and a new owned value made earlier is freed when a later one
  leaves with `?` or `return`.

A call, a struct literal and a variant keep their values in the declared order in the
compiler, with the order they are worked out in beside them (`ir::Order`), empty when the two
are the same. The move checker, the lifting of `await` and code generation go through the
values in that order. The generated C works them out into temporaries in that order where it
differs from the declared one and one of them has an effect, since C may work out a call's
arguments or an initializer list in any order. Values written in the declared order, almost
all of them, give the same C as before.

## Alternatives

- **Keep the declared order.** It needs nothing, but a call or a literal cannot be read on its
  own, and the move checker's answers look backwards.
- **Require named values to be written in the declared order.** It would make the question go
  away, but breaks far more programs than it fixes, and readers do not expect the order of
  names to matter.
- **Change struct literals only.** The first version of this decision did. Struct literals and
  calls would then disagree, and the point was that a struct literal behaves as a call does.

## Consequences

This is a change of behaviour without a warning, made before 1.0, when a minor release may
still break programs ([stability.md](../stability.md)). A program that writes named fields or
arguments with side effects in another order than they are declared now does those effects in
the written order. `uni fix` cannot rewrite such a program to keep its old meaning, since which
calls and literals relied on the old order cannot be told from the source. One that moved a
value in a named field or argument written before one that reads it is now an error (E0301),
whose fix (`.copy()`, or writing them the other way round) is offered as before.

Looking through the examples and the standard library found no struct literal whose output
changes: the only literals written out of the declared order have no effects, or only leave
fields to defaults that have none. The test suite, which runs the examples and the standard
library's tests, needed no change of output beyond the test of this rule. The C-parity gate
(`bench/run.py`) is unchanged.
