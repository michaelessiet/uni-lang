# 0003: Operands, arguments and assignments are worked out in the order written

- Status: accepted; the order of named fields and arguments is replaced by
  [0010](0010-struct-literal-evaluation-order.md)
- Date: 2026-11-30
- Changes: SPEC.md sections 6 and 10.3; commits 63cf164, 3ce215d and f782463;
  [dogfooding.md](../dogfooding.md) items 14, 16, 17 and 19

## Context

C leaves the order of a call's arguments, of an operator's operands and of the two sides of an
assignment to the compiler, and gcc and clang choose differently. Uni inherited that, and
looking for holes in the ownership rules found programs whose meaning depended on it:

- `lists[0][1] = refill(mut lists)` wrote into a list that `refill` had freed, because the
  place was worked out before the value;
- `take(b.name.copy(), b)` copied an emptied name with gcc, which works out arguments from the
  last, since a move counted as having no side effect;
- a value moved into a call before an argument with `?` was lost when the `?` returned, with
  clang, which works them out from the first.

## Decision

Uni fixes the order:

- arguments, operands, and the parts of a tuple or list literal are worked out from left to
  right, and a later one may not change what an earlier one points into (E0208);
- an assignment works out its value first, then the place it is assigned to;
- a value moved into a call is moved once every other argument has been worked out, so an
  early return from a later argument leaves it with its owner.

The generated C writes these out as separate statements only where the order could be seen;
elsewhere it leaves the C compiler free.

## Alternatives

- **Leave the order unspecified, as C does.** Programs would behave differently with gcc and
  clang, which breaks design rule 2 (readable by reviewers) and made memory errors possible.
- **Forbid any expression whose meaning depends on the order.** Too strict: `f(read(), read())`
  on a reader is ordinary code.

## Consequences

The C-parity gate was unchanged: the order matters only for operands with effects, which are
rare in hot loops. The order is now part of the behaviour SPEC.md guarantees.
