# 0014: Interfaces are written with element constructors, children blocks and handlers that get the state

- Status: accepted (the syntax features it lists are proposed; each gets its own record when it
  changes SPEC.md)
- Date: 2026-12-02
- Changes: [docs/proposals/ui.md](../proposals/ui.md) sections 2, 3.5 to 3.9, 5.1, 5.2, 7.1, 8 and
  9, and the examples in `docs/proposals/ui/`; replaces the programming model of
  [0013](0013-ui-framework-now.md), which keeps its decision to build the framework; the commit
  that adds this record

## Context

Decision 0013 started the `ui` module with a first surface: a frame threaded through every function
(`mut f: ui.Frame<Msg>`), elements as methods on it, styles as chained values
(`f.column(ui.style().gap(12.0).padding(16.0), [...])`), children as list literals, a message enum
and `update` required for every program, and the loop written in `main`. It compiled against a stub
with today's compiler, which was its merit. But a counter needed an enum, a `match`, a frame and a
six-line loop before it counted, and every number needed `.0`.

The bar set for the syntax is that it be as clean as Flutter and as easy to pick up as JSX, and
easy to understand by people, beginners above all, as well as by tools.

## Decision

```uni
fn view(s: Counter): ui.View<Counter> {
    return Window("Counter") {
        Column(gap: 12, padding: 16) {
            Text("Count: {s.count}", size: 20)
            Row(gap: 8) {
                Button("-", on_click: (mut s) => s.count -= 1)
                Button("+", on_click: (mut s) => s.count += 1)
            }
        }
    }
}

fn main() {
    ui.run(Counter {}, view)
}
```

- **Elements are values** of `ui.View<S>`, where `S` is the program's state type, made by
  capitalised constructors with named arguments and defaults, as Flutter's widgets are. They need no
  import: where a view is expected, the name is looked up in `View`. A program's own components are
  ordinary snake_case functions returning a view, so a reader can tell the framework's elements from
  the program's functions.
- **Children are a block** after the call, one per line, with `if`, `for`, `match` and `const`
  inside, as JSX nests tags and maps lists.
- **Handlers are closures given the state**: `fn(mut S)`, or `fn(mut S, own T)` for an event with a
  value. They capture only copies (an index, an id), which owned closures already require. Named
  functions and `mut self` methods serve as handlers by name.
- **No frame parameter**: retained state (hover, focus, scroll, text selection, animations) is keyed
  by tree position and an optional `key:`.
- **`ui.run(state, view)`** owns the loop, applies handlers, rebuilds the view and hands the state
  to live reload.
- **Styles are named arguments** whose values are theme tokens (`color: Muted`, `style: Title`),
  resolved when the window paints. A few modifiers (`.on_key`, `.tooltip`, `.animated`,
  `.transition`, `.context_menu`) wrap behaviour around any view.
- **Async work is an element**: `Effect(key:, run:, then:)` and `Stream`, started while in the view
  and cancelled when they leave it or their key changes.
- **Messages are an option**: a state implementing `ui.Update<Msg>` uses `on_click:
  ui.send(Increment)`, mixed freely with closures; the view's type does not change.

The syntax needs four language features, each general (proposal section 5.1): **children blocks**
(a block after a call stands for a last parameter of type `List<T>`); **implicit members** (a
variant or constructor written without its type where the type is known, and constructors, static
functions returning their own type, named in PascalCase); **integer literals where a float is
expected**; **`mut` and `own` parameters in function types**, with closure parameters, assignment
bodies and named functions to match. The messages option also needs generic interfaces, which SPEC.md
already designs, and a rule for inferring a type argument from an implementation.

## Alternatives

- **A markup literal, as JSX.** A second grammar inside expressions, with its own attribute,
  escape, whitespace and closing-tag rules, its own errors, and its own support in every tool. The
  children block gives the same shape in Uni's grammar.
- **Children as list literals, as Flutter.** Works today, but brackets and commas are noise, and
  `if` and `for` cannot appear inside.
- **The frame parameter of 0013's first surface.** Threaded through every function, and nested
  blocks that use it do not compile (E0208).
- **Elements as lowercase functions.** No naming change, but a local called `text`, `row` or `title`
  hides the element, and Uni has no `import ui.*`.
- **Elements as enum variants.** Capitalised and found by type already, but variant fields own
  their data, so every displayed string would need `.copy()`, and a variant cannot be generic in a
  type of its own, as `Effect` is in its result.
- **Messages required, as Elm and iced.** Kept as the option; required, a counter needs an enum, a
  function and a `match` before it counts.
- **Turning a message into a handler implicitly** (`on_click: Increment`). A conversion the reader
  cannot see.
- **Hooks or property wrappers** (`useState`, `@State`). State hidden in the order of calls, with
  rules beginners break first.
- **Two-way bindings** (`$name`). Need `&mut` returns or lenses; left as an open question.
- **Calling a struct like a function** (`Point(x: 1, y: 2)`) for elements as structs. A second way
  to build every struct, and user components would need a type and an interface each.

## Consequences

The first milestone (U0) now begins with compiler work: the four features, with their SPEC.md text,
tests and records, before the framework's core. Until then the examples in `docs/proposals/ui/`
cannot be checked, and say so; they become checkable programs when the features land.

The features change no program that compiles today: a block after a call whose last parameter is a
list, a bare PascalCase name where a variant or constructor is meant, an integer literal where a
float is expected and a `mut` parameter in a `fn` type are all errors now. Each is useful outside
interfaces: list builders (`List.of { ... }`), `align: Center` and `return Done` for any enum,
numeric code without `.0`, and `map.update(key, (mut v) => v.count += 1)`.

Building a view allocates its tree, as Flutter's widgets do, where the first surface reused a
frame's tables. The cost is bounded by what is on screen (long lists build visible rows only), and
`view` runs when the state changes, not every frame.
