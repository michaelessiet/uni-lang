# 0016: Integer literals type as floats where one is expected, and `fn` types carry `mut` and `own`

- Status: accepted
- Date: 2026-12-03
- Changes: SPEC.md sections 4, 8, 8.2, 10.3, 18 and 23; the parser, the checker, the move
  checker, monomorphization and the C generator; `uni explain` E0105, E0139, E0204, E0215 and
  E0307; the commits that add this record. Builds features F3 and F4 of
  [docs/proposals/ui.md](../proposals/ui.md) section 5.1, chosen in [0014](0014-ui-syntax.md).

## Context

The interface syntax of decision 0014 writes `Column(gap: 12)`, `Text("x", size: 20)` and handlers
such as `on_click: (mut app) => app.count += 1`, `on_change: (mut app, text) => app.query = text`
and `on_click: Todo.add`. None of it compiled:

- `gap: 12` where an `f64` is expected was E0101, with a fix that wrote `12.0`. Every number in
  layout and drawing code needed `.0`, and so did `x * 2` with `x` a float.
- A `fn` type's parameters were read-only, so a function value could not change its argument
  or take it. A handler that changes the state had no type, and a function or method with a
  `mut` or `own` parameter could not be a value at all (E0139).
- A closure body could not be an assignment, and one whose value was not `void` could not be
  given where a `fn(...)` returning nothing was expected (`(mut app) => app.items.remove(i)`).
- A handler made in `for item in self.items` could not use `item.id`: `item` is a view, which an
  owned closure cannot keep (E0307), so every example wrote `const id = item.id` first.

These are not interface features. Numeric code, `map.update(key, (mut v) => v.count += 1)`,
visitors that edit a tree, and callbacks kept in structs need them as much.

## Decision

**Integer literals where a float is expected.** An integer literal whose expected type is `f32`
or `f64` (through `T?` and `Result<T>` too) is a literal of that type. The expected type comes
from wherever literals already take one: a declared variable or constant, an argument (named or
not), a field, a default, a returned value, a list element, a branch of an `if` or `match`, and
the other operand of an operator or comparison. The literal must be exact in the type: every
integer up to 2^53 in magnitude for `f64` and 2^24 for `f32`, and a larger one only when it has no
more significant bits (2^60 is exact). Anything else is E0105, whose suggestion writes `.0` to
take the nearest float on purpose. `-0` where a float is expected is `-0.0`. This types the
literal and converts nothing: `const n = 12` is an `i64`, an untyped top-level constant stays
an `i64` where a float is expected, and an `i64` value becomes a float only with `as`. The
literals of one operator take the type together, so `7 / 2 * x` with `x: f64` is `3.5 * x`, as
in Swift. An integer literal given to a `math` function is an `f64`.

**`mut` and `own` in `fn` types.**

- `fn(mut S)`, `fn(mut S, own T): R`. The modes are part of the type: `fn(mut S)` and `fn(S)`
  are different types. A call through the value follows them as a call to a named function
  does: `mut` written at the call (E0202) on a place that may change, no overlap between a
  `mut` argument and another (E0208), and an `own` argument moved (E0301 after). In C a `mut`
  argument is passed by address and an `own` one by value, moved, exactly as to a named
  function; the C type of `fn(mut S)` takes an `S *`.
- `fn(void)` is `fn()`: a `void` parameter is dropped when the type is made and when a type
  parameter is replaced, so `Event<void>` holding a `fn(T)` holds a `fn()`. A `void` argument
  given to such a value in generic code is worked out for its effects and not passed.
- A closure parameter is written `mut s` or `own x`, with or without a type. With no `fn` type
  expected, the closure's type has the modes written. Where one is expected the closure takes
  the expected modes, and:
  - `mut` or `own` written must be the expected mode (E0215, whose suggestion removes it or
    writes the expected one);
  - no mode written where `own` is expected is `own`: the closure owns the value and may move
    it, `(mut app, text) => app.query = text`, as an argument needs no marker to be moved;
  - no mode written where `mut` is expected is read-only: the closure is given the place but
    may only read it. Changing it is E0204, whose safe fix writes `mut` before the parameter,
    as E0202's writes it at a call.
- A closure body may be an assignment, `(mut app) => app.count += 1`, parsed as a `match` arm's
  is. Where the expected result is `void`, an expression body is checked as an expression
  statement, so its value is dropped, and a `Result` must still be used (E0117).
- Fewer rights are fine. A function or closure whose parameter is read-only may be used where
  the type gives it as `mut` (it reads the place) or `own` (the value is dropped when it
  returns). The other way, a function that changes or keeps an argument where the type lends it
  read-only, or keeps it where the type lends it to change, or changes it where the type gives
  it to keep, is E0215. A named function or method takes the expected modes, and the small C
  function the value points at bridges them. A closure written there is made with the expected
  modes. Any other `fn` value is wrapped in a new value that calls it: when the new value is
  kept (moved into a variable, a field, an `own` parameter, a return) it owns the old one, which
  is moved into it; when it is only passed to a read-only parameter, it uses the old one in
  place for the call and frees only itself.
- Named functions with `mut` or `own` parameters are values of the matching type, and a method
  or other function of a type is a value written after the type: `Counter.increment` (a `mut
  self` method with no other parameters is a `fn(mut Counter)`), `Shape.area`, `Stack<i64>.clear`,
  or `Stack.clear` with the type arguments taken from the expected type. E0139 keeps extern and
  `@blocking` functions, functions returning a view, and async functions with `mut` or `own`
  parameters or arguments they cannot copy.
- An async closure cannot take `mut` or `own` parameters (E0705): each task it starts keeps
  copies of its arguments. A closure given to an iterator step (`map`, `filter`, ...) is given
  each value read-only (E0215 for a mode written there).
- Unchanged: an owned closure never changes what it captured (E0209), cannot keep a view
  (E0307), and a `fn` value never moves to another thread (E0706). A closure's `mut` parameter is
  a parameter, a mutable view for the length of the call, not a capture.

**Owned closures copy the plain fields they read.** When an owned closure (returned, stored, or
given to `own`) reads `x.f` or `x.f.g` where `x` is a variable of an enclosing function, the path
is struct fields only (no method, index, box or `shared` handle on the way), each field is
visible there, and the field's type is plain (section 4: numbers, `bool`, `char`, plain structs
and enums, raw pointers), the closure captures a copy of that field, made when the closure is
made, and not `x`. One copy per path, however often it is read. Any other use of `x` in the
closure captures `x` under the existing rules, so `item.id` and `item.name` together in a handler
made in a loop is still E0307, now with a note saying that plain fields are copied. Through
nested closures, the first one that keeps what it captures keeps the copy and the closures inside
it use that copy; a borrowed closure on the way refers to the variable. Borrowed and async
closures are unchanged.

The rule is sound because the copy is a plain value read while `x` is valid: for a view, when the
closure is made, which the move checker sees as a read of the view at that point; for an owned
`x`, it is a read instead of a move. It changes no program that compiled before except to leave an
owned `x` where it is (it used to move into the closure), which only lets later code use `x`; its
other fields are now dropped where `x` ends rather than with the closure. Programs that use the
field after changing `x` see the value of the copy, as they already did for a plain `x`, which was
copied whole.

**A closure pushed into a list is owned.** While building this, `fns.push(() => ...)` turned out
to check the closure as borrowed, because the parameter's type is a `fn` type, although `push`
keeps it; a stored closure could keep views and point at variables that had gone. A closure given
to a built-in method is now borrowed only when the parameter is read-only.

## Alternatives

- **Implicit `i64` to float conversion.** Design rule 2 refuses implicit numeric conversions;
  typing the literal gives the same reading without converting values.
- **Integer literals as floats only up to 2^53 / 2^24.** The proposal said so. Exactness is the
  precise rule and accepts every literal that loses nothing; the limits are what the error
  states, as every integer below them is exact.
- **Untyped top-level constants as floats too.** `const N = 12` already takes any integer type
  where one is expected. Extending it to floats would make a constant's type depend on each use
  in a way a literal's does not; constants are written `const N: f64 = 12` when a float is meant.
- **Modes as a property of closures only, not of `fn` types.** Then a field `on_click: fn(...)`
  could not say that it changes its argument, and a named function could not be one.
- **Treating `fn(S)` and `fn(mut S)` as one type with a run-time convention.** The C calling
  conventions differ (an address or a value), and the type is what tells a reader whether a call
  changes its argument.
- **Writing `own` at closure parameters always.** Calls never write `own`; closures follow calls.
  `mut` stays required where the closure changes the value, for the same reason calls write it.
- **Refusing fewer rights for `fn` values that are not a name or a closure.** A variable holding a
  function would then be less usable than the function's name. The wrapper costs one allocation
  where the value is kept.
- **Copying whole views into owned closures, or the fields of any type.** A `String` field would
  allocate a copy silently, and a field of a `shared` handle would read a snapshot where the
  closure read the live value before. Plain fields through plain structs copy what C would copy
  and nothing else.
- **Copying fields only of views** (where the closure was refused before). Simpler to state for
  the old error, but `() => it.id + 1` would still move all of an owned `it`; one rule for every
  variable reads better and keeps the closure small.

## Consequences

Layout, drawing and numeric code drop their `.0`s, and every handler of decision 0014 has a
type: `fn(mut S)`, `fn(mut S, own T)`. Methods are handlers by name. Loops that build handlers use
`item.id` directly. The examples in `docs/proposals/ui/` lose their `const id = item.id`.

A `fn` value's C type depends on its modes. A function used with other modes than its own gets
a small C function per mode set; a `fn` value used with fewer rights gets a wrapper and one
allocation when kept. A closure that copies fields captures them in its environment as any
plain capture, which is no larger than the variable and usually smaller.

The editor grammars need the new forms: modes in `fn` types (`fn(mut S, own T)`), modes on
closure parameters (`(mut s) =>`, `(own x: T) =>`), assignment bodies of closures
(`(mut s) => s.count += 1`), and `Type.method` as a value; a later change updates them.
