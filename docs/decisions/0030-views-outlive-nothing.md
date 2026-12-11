# 0030: A view never outlives what it points into, and a place lent as `mut` is not viewed through a handle

- Status: accepted
- Date: 2026-12-11
- Changes: SPEC.md sections 6, 10.3, 15, 17 and 21; new error E0318; E0208 and E0302 cover
  more cases

## Context

The view rules of section 10.3 froze an owner while a view of it was used, but did not ask
whether the owner was still alive. A view of a local could be assigned to a variable declared
outside the local's block, a view of a temporary (`v = id(make())`) kept past its statement, a
view stored into a `List<str>`, a `Map<str, i64>` key or a `mut` parameter of the caller, or
returned through a view variable pointed at a local. Each compiled and read freed memory. A
generic function given `str` for `T` was not seen to hold a view at all.

`shared mut` objects had a second hole. A call given a place inside one as `mut` (`mut
h.items`, or `h.update()` for a `mut self` method) changes it through its parameter, which no
counter sees, so a view of the same place made meanwhile through another handle (a second
argument, a struct holding a handle, a child's `weak mut` handle to its parent) was not
stopped when the call freed what it pointed into. The parameter was also C `restrict`, so an
optimised build could miscompile reads through the other handle. Builtins such as `push`
copied from a second handle's view after growing the target.

Finally, C leaves the order of a call's arguments unspecified, and the generated C relied on
Clang's left-to-right order when only one operand had an effect: GCC gave other values, and
could crash where a later operand moved a handle an earlier one read.

## Decision

- The flow check of each function knows when a value is freed: a local at the end of its
  block, a temporary at the end of its statement (a declaration keeps its temporaries to the
  end of its block, a `for` or `match` over one until it ends), what a function owns when it
  returns. A view used after its owner is freed is E0318, as is a `mut` parameter or a
  variable of the enclosing function made to point into a value of the function or closure.
- Storing a view into a view-bound value makes that value a view of the same owner. A call
  given a view-bound value as `mut` is taken to store its other arguments in it.
- A type parameter given a view type holds a view, through `own` parameters too; a generic
  enum, like a generic struct, cannot be given one (E0302).
- A place inside a `shared mut` object given as `mut` cannot go with another argument that
  is or holds a handle to an object of that type (E0208). Where the compiler cannot see the
  second way in (a closure, a handle kept inside the object itself), the call counts the place
  as lent, and making a view of it through a handle while it runs stops the program, in every
  build. A `mut` parameter is `restrict` only for a type no `shared mut` object can hold.
- Builtins hold what they read for as long as they run, and operands are worked out into
  temporaries whenever one has an effect and another reads something; CI runs the programs
  with GCC as well.

## Alternatives

- **Tie views to lexical scopes, as lifetimes.** Simpler to state, but it would refuse much
  code the flow check accepts, such as a view used before a sibling block frees its owner.
- **Refuse every `mut` place inside a `shared mut` object while any other handle exists.**
  Would forbid the common parent and child pattern outright.
- **Trap on any read through a handle of a lent place.** Reads of plain values are safe once
  the parameter is not `restrict`, and trapping on them would stop programs that only look.

## Consequences

Programs that kept a view past its owner no longer compile; the standard library, examples
and tests needed no change. Programs that use `shared mut` keep fast `restrict` parameters
for the types none of their objects hold; a call given a place as `mut` costs one more
counter update when a view of that place may be made through a handle anywhere. A few more
temporaries appear in the C of calls whose arguments mix reads and effects; C compilers
remove them.
