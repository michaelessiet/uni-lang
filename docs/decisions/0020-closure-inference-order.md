# 0020: Closures that can tell a type parameter are checked before those waiting on it

- Status: accepted
- Date: 2026-12-04
- Changes: SPEC.md section 8.2 (generic inference, `<!--§8.2/closure-order-->`);
  `compiler/src/check.rs`; the test program `compiler/tests/programs/closure_inference_order.uni`;
  the commit that adds this record. Needed by the `ui` module's `Stream` element (milestone U3
  of [docs/proposals/ui.md](../proposals/ui.md)).

## Context

A generic call infers its type parameters from its arguments. Closures were checked in the
order they were written, each one's parameter types taken from what was known so far. With
`Stream<K, T>(key: K, run: fn(Outlet<T>): Task<void>, each: fn(mut S, own T))`, the natural call

```uni
Stream(key: "output", run: (out) => lines(out, 4), each: (mut me, line: String) => me.output.push(line))
```

stopped with E0107, "cannot tell the type of closure parameter `out`", although `each` says
plainly that `T` is `String`. The order of the arguments decided whether a program checked,
and the fix asked of a beginner (annotate `out` with `ui.Outlet<String>`) repeats what the call
already says.

## Decision

Among a call's closure arguments, those whose parameters wait on a type parameter not yet known
are checked after those that can tell it, by a parameter's written type or by what they
return. Within each group the written order stays. Arguments that are not closures are checked
first, as before. Evaluation order is not affected (section 6 and decision
[0003](0003-evaluation-order.md) are about running a call, not checking it).

## Alternatives

- **Keep the written order and improve the message.** The message already said what to write;
  the trouble is having to write it at all.
- **Full constraint solving across all arguments.** More general, and more than the language
  needs: the closures of real calls either name a type or wait on one, and two passes settle
  both.
- **Ask library authors to order their parameters.** `Stream`'s `run` comes before `each`
  because that is the order things happen; reordering parameters for the checker would make
  calls read backwards.

## Consequences

`Stream(run: (out) => ..., each: (mut me, line: String) => ...)` checks as written. A call
where no closure tells the type parameter still stops with E0107 and the same advice. The
change can only make more programs check: a program that checked before checks the same way,
since its closures were already in an order that worked.
