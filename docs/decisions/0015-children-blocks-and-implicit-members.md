# 0015: A block after a call can list a `List<T>` argument, members can be written without their type, and fields holding functions are called like methods

- Status: accepted
- Date: 2026-12-03
- Changes: SPEC.md sections 3, 8.2, 9.1, 9.2, 13, 18 and 23; the checker
  (`compiler/src/check.rs`) and `uni explain`; features F1, F2 and F7 of
  [docs/proposals/ui.md](../proposals/ui.md) section 5.1, proposed by
  [0014](0014-ui-syntax.md); the commit that adds this record

## Context

Decision 0014 chose a syntax for interfaces that needs seven language features. Three of them
are general and come first: F1, a block after a call that lists the elements of a list
argument, as JSX nests tags; F2, a variant or constructor written without its type where the
type is known, as Swift's implicit members; and F7, calling a field of function type as
`x.f(args)`. Each is useful without `ui`: a list builder (`List.of() { ... }`), `align: Center`
and `return Sent` for any enum, and callbacks kept in structs. Each was an error before, so
none changes a program that compiled.

The proposal left some rules open or loose. This record says what was built.

## Decision

### F1: children blocks (SPEC.md section 8.2)

```uni
fn menu(title: str, own items: List<String>): Menu { ... }

const file = menu("File") {
    "Open"
    if dirty { "Save" }
    for name in recent { "Open {name}" }
}
```

- The block after a call's arguments is a *children block* when the last parameter of the
  function or method called has type `List<T>`, in any mode. It fills that parameter whatever
  the arguments before it fill, by position or by name (`folder(open: true, name: "x") { ... }`);
  if a named argument gives the parameter too, that is E0102. A trailing block for a `fn()`
  parameter keeps the rule it had (it is the next positional argument).
- The parentheses stay: `menu() { ... }`, never `menu { ... }`, so `Name { ... }` is always a
  struct literal. The same holds for `List.of() { ... }`; the proposal's `List.of { ... }` is
  not taken, since the proposal's own rule keeps the parentheses.
- Each expression statement of type `T` adds its value (moved in, as `push` moves it; a value
  of a type that converts, such as `T` to `T?`, is converted); a `void` one runs and adds
  nothing; `Never` (a `panic`) is allowed. Any other type is **E0407**, which names `T`, points
  at the parameter, and, for a `Result<T>` in a function that can pass it on, suggests `?`.
- Where `T` is a type parameter nothing else tells (`fn count<T>(own items: List<T>)`), the
  first value added tells it. If no value is ever added, that is E0107.
- `if`/`else`, `match` arms (expression arms included), `for` and `while` bodies are children
  blocks; so is an `unsafe { }` block. `const`, `var` and `mut` declarations are allowed.
- `break` and `continue` end loops inside the block; one that would leave it is E0405.
  Assignments, `return`, `defer`, `select` and `await` are E0405 anywhere in the block,
  including in expressions inside it (`x ?? return 0`). Closures inside it are ordinary
  closures, with their own rules. `?` is allowed, as in any argument: it leaves the enclosing
  function, and the half-made list is dropped (tested under AddressSanitizer).
- A `mut` list parameter cannot take a children block (E0205): the block makes a new list. A
  block after a call whose last parameter is neither a function nor a list is E0101, which says
  what a block can give.
- The block becomes, in the checked program, a block expression: a hidden list made with
  `List.with_capacity(n)`, where `n` counts the elements written outside loops (in all branches
  of an `if` or `match`; `List.new()` when it is 0), one `push` per element in the order the
  statements run, and the list moved out as the argument. No new code generation was needed.
- Only parameters of type `List<T>` take children blocks, as the proposal says. A slice
  parameter `[T]` does not: a slice parameter promises not to keep the elements, and the
  proposal's elements are always kept. Calls through `fn` values do not take them either:
  only calls of named functions, methods, and constructors (including implicit ones).
- `List.of(items)`, a static function of `List`, gives the list it takes: with a children block
  after it, the list the block makes.

### F2: implicit members (SPEC.md section 9.2)

- Where an expression's expected type is a struct or enum `T`, `T?`, or `Result<T, E>`, a
  PascalCase name written alone, or called, is looked up as a member of `T` (and of `E` for a
  `Result`, since a plain `E` value already converts to `Err`): a variant, or a constructor.
  The proposal names `T` and `T?`; `Result` is added because a plain value already converts to
  either side of one, so `return Sent` in a function returning `Result<Status>` is the same as
  `return Status.Sent`.
- A name that is a member of both `T` and `E` is **E0148**, with a suggestion that writes each
  type. It is the one place where two members can match: a constructor and a variant of one
  enum may not share a name (E0112, at the declaration), and constructors are never overloaded.
- The expected type comes from the existing places that pass one: arguments, struct-literal and
  variant fields, declared `const` and `var`, `return`, list-literal elements, children-block
  elements, arms of `if` and `match` values, parameter defaults, the right side of `??`, and
  either side of `==`, `!=`, `<`, `<=`, `>`, `>=`. For a comparison, a bare member on the left
  is checked after the right side, as an untyped literal already is; the proposal names only
  `==` and `!=`, but every binary operator already gives its right side the left's type, so the
  other comparisons came for free and are kept, for symmetry. `x == None` and `None == x` with
  `x` of an enum that has a variant `None` compare with that variant; with `x` an optional they
  keep testing for emptiness.
- Lookup order follows the proposal: a local first (no local can be PascalCase without an
  E0003 error, so this never matters in a program that compiles), then the member, then names
  in scope. Where an optional is expected, `Some` and `None` keep their meaning; where a
  `Result` is, `Ok` and `Err` do. Functions and constants must be snake_case and
  UPPER_SNAKE_CASE (E0003, also for `extern fn`), so the only names in scope a member can hide
  are type names, which are not values. No program that compiled changes meaning.
- Errors: a PascalCase name that is not declared at all, where a struct or enum is expected,
  is **E0103** "`Align` has no variant or constructor `Centre`", with the closest member as a
  suggestion. Where no type is expected, a bare variant or constructor is E0110 with a
  suggestion that writes `Type.Name` for each type that has it (at most three). A variant with
  values or a constructor written without a call is E0102.
- Constructors: a static function declared in a type whose result type is that type, with its
  own type arguments (`fn Of(own value: T): Holder<T>` in `Holder<T>`), is a constructor, and
  may be named in PascalCase. A PascalCase static function that is not one is E0003, with the
  message "only a constructor, a static function that returns `T`, may have a PascalCase name"
  and the rename fix. Only PascalCase names are looked up implicitly; a snake_case constructor
  such as `Rect.unit()` is still written with its type.
- Generic types take their type arguments from the expected type: `Of("x")` where a
  `Holder<String>` is expected is `Holder<String>.Of("x")`.
- Chains: a chain of method calls whose first link is a *call* of a bare member,
  `Seconds(1).plus(Millis(500))`, looks the member up in the type the chain is expected to
  give, and each call in the chain must give that type, or it is E0101 (Swift's rule, as the
  proposal says). A unit variant followed by a dot (`Center.flip()`) is not a chain: a
  PascalCase name before `.` is a type, as before. Field accesses are not links.

### F7: calling a field of function type (SPEC.md section 9.1)

- `x.f(args)` calls the field `f` when the type of `x` has no method `f` and the field holds a
  function: a `fn` type, an `extern fn` type (which needs `unsafe`, as any call of one), or a
  `shared` handle or box of either. It works through a read-only `x`, a temporary, a pointer
  (in `unsafe`) and a `shared` handle, since calling a function changes nothing.
- **Deviation from the proposal:** the proposal makes a method and a field of function type
  with one name an error (E0112). SPEC.md section 9.1 already allowed a field and a method to
  share a name, with the field called as `(c.step)(x)`, so that error would stop programs that
  compile today from compiling. They stay allowed: the method comes first, and the field is
  still called with the parentheses. `x.copy()` is always the copy, even with a field named
  `copy`.
- Calling a field that does not hold a function is E0103, as before, with a label that says
  what the field's type is.

## Alternatives

- **Children blocks for `[T]` parameters as well.** Cheap to build, but the design gives the
  block to `List<T>` only, and a read-only slice is the type of a parameter that looks and does
  not keep; `List<T>` with `own` says the list is taken.
- **Placing every trailing block in the last parameter**, `fn()` blocks included. It would let
  `repeat(times: 3) { ... }` work, but a function with two `fn()` parameters, the second with a
  default, would change which one `f() { ... }` fills. Children blocks are new, so they could
  take the better rule without changing anything.
- **Refusing `?` in children blocks**, as `return` is refused. `Text(load()?)` reads well, and
  `?` in an argument is already a way to leave; only the statements that make the block look
  like a function body are refused.
- **Allowing `return` inside expressions of a children block** (`x ?? return 0`). Refused like
  `return` itself, so that every way out of the block but `?` is an error, as for a trailing
  block.
- **Looking members up only after names in scope.** Gives the same result for every program
  that compiles, since no PascalCase value name can be in scope, but would let a type name
  shadow a member in error messages. The proposal's order is kept.
- **Implicit members for snake_case static functions** (`unit()` for `Rect.unit()`). They would
  collide with functions in scope; PascalCase keeps the two apart, as the proposal intends.

## Consequences

Children blocks cost the list they build, pre-sized for the elements written outside loops, as
a list literal costs. Implicit members and field calls cost nothing at run time: they are the
same calls as their written-out forms.

The `ui` module's element constructors (`Column`, `Text`, ...) are now ordinary PascalCase
constructors of `View<S>`, found where a view is expected, and their `own children:
List<View<S>> = []` parameter takes a children block. The other features 0014 lists (F3 integer
literals for floats, F4 modes in `fn` types, F5 component types, F6 `@state`, F8 generic
interfaces) are separate work.

Editors must learn: a children block is an ordinary trailing block, but may contain bare
expressions, `if`, `for`, `while` and `match` that produce elements; a PascalCase name used as
a value or called (`align: Center`, `Rgb(1.0, 0.5, 0.0)`, `Text("Hi")`), which today's
highlighters show as a type; and a PascalCase `fn` name inside a struct or enum body
(`fn Seconds(n: i64): Duration`), which the CodeMirror grammar does not parse yet. The test
program that declares constructors is in `compiler/tests/conformance/`, which CodeMirror's test
does not read, until it does.
