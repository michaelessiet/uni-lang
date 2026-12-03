# 0014: Interfaces are written as components, with element constructors, children blocks and handlers

- Status: accepted, amended the same day (state moved from one program-wide value into components;
  see "Amendment"). The language features it lists are proposed; each gets its own record when it
  changes SPEC.md.
- Date: 2026-12-02
- Changes: [docs/proposals/ui.md](../proposals/ui.md) sections 2, 3.5 to 3.9, 5.1, 5.2, 7.1, 8 and
  9, and the examples in `docs/proposals/ui/`; replaces the programming model of
  [0013](0013-ui-framework-now.md), which keeps its decision to build the framework; the commits
  that add and amend this record

## Context

Decision 0013 started the `ui` module with a first surface: a frame threaded through every function
(`mut f: ui.Frame<Msg>`), elements as methods on it, styles as chained values
(`f.column(ui.style().gap(12.0).padding(16.0), [...])`), children as list literals, a message enum
and `update` required for every program, and the loop written in `main`. It compiled against a stub
with today's compiler, which was its merit. But a counter needed an enum, a `match`, a frame and a
six-line loop before it counted, and every number needed `.0`.

The bar set for the syntax is that it be as clean as Flutter and as easy to pick up as JSX, and
easy to understand by people, beginners above all, as well as by tools. Using a reusable part of
the screen should be one line, as it is in JSX.

## Decision

```uni
struct SearchBox implements ui.Component {
    placeholder: String = "Search"          // a prop, from the parent
    on_search: ui.Event<String>             // an event, up to the parent
    @state query: String = ""               // its own, kept between builds

    fn view(self): ui.View<SearchBox> {
        return Row(gap: 8) {
            TextField(self.query, placeholder: self.placeholder,
                on_change: (mut me, text) => me.query = text)
            Button("Search", on_click: (me) => me.on_search(me.query))
        }
    }
}

// used, in one line, in any component's view:
SearchBox(on_search: (mut app, query) => app.results = find(query))
```

- **Components.** A struct that implements `ui.Component` and has `fn view(self): ui.View<Self's
  name>`. Plain fields are **props**, given by the parent with named arguments and read again each
  time the parent builds. `@state` fields are the component's **own state**, made from their
  defaults when it first appears and kept by tree position or `key:` until it leaves. A field of
  type `ui.Event<T>` is an **event**: the parent gives a `fn(mut Parent, own T)`, and the component
  calls `me.on_search(value)`, which queues it to run against the parent right after the
  component's handler. A `children: ui.Children` field takes the block after the call. The program
  is the root component, `ui.run(App {})`, all of whose fields are state.
- **Elements are values** of `ui.View<S>`, made by capitalised constructors with named arguments
  and defaults, as Flutter's widgets are, found without an import where a view is expected. A
  component is used exactly like one: `SearchBox(on_search: App.show)`.
- **Children are a block** after the call, one per line, with `if`, `for`, `match` and `const`
  inside, as JSX nests tags and maps lists.
- **Handlers are closures given the component**: `fn(mut S)`, or `fn(mut S, own T)` for an event
  with a value. They capture only copies (an index, an id), which owned closures already require.
  Methods serve as handlers by name. The documentation names their parameter `app` in the program's
  component and `me` in others.
- **Props are copies or handles, never views of the parent**: a `String` or `List<T>` prop takes a
  `str` or `[T]` and keeps a copy, as `Text` does; large data is passed as a `shared` handle; props
  need not be copyable.
- **Splitting the program's own state** is plain structs with methods: `on_click: (mut app) =>
  app.palette.close()`.
- **No frame parameter**; `ui.run` owns the loop, rebuilds only the components that changed, and
  hands the state to live reload.
- **Styles are named arguments** whose values are theme tokens (`color: Muted`, `style: Title`),
  resolved when the window paints. A few modifiers (`.on_key`, `.tooltip`, `.animated`,
  `.transition`, `.context_menu`) wrap behaviour around any view.
- **Async work is an element**: `Effect(key:, run:, then:)` and `Stream`, started while in the view
  and cancelled when they leave it or their key changes.
- **Messages are an option**: a component implementing `ui.Update<Msg>` uses `on_click:
  ui.send(Increment)`, mixed freely with closures.

The syntax needs these language features (proposal section 5.1): F1 **children blocks** (a block
after a call stands for a last parameter of type `List<T>`); F2 **implicit members** (a variant or
constructor written without its type where the type is known, and constructors, static functions
returning their own type, named in PascalCase); F3 **integer literals where a float is expected**;
F4 **`mut` and `own` parameters in function types** (with closure parameters, assignment bodies,
methods as values, read-only parameters accepted where `mut` or `own` is expected, and `fn(void)`
as `fn()`); F5 **component types**, structs implementing the compiler-known `ui.Component`, which
may be called like a function where a view is expected, through a constructor derived from their
fields; F6 **`@state` fields**; F7 **calling a field of function type** as `x.f(args)`. The
messages option also needs F8, generic interfaces, which SPEC.md already designs, and a rule for
inferring a type argument from an implementation.

## Amendment

The first version of this record, the same day, had no components: the program's state was one
value, `view(s: App): ui.View<App>` a free function, every handler a `fn(mut App)`, and a reusable
part of the screen written against its own state and placed with `.inside((mut app, change) =>
change(mut app.palette))`. Review found that one store for everything gets messy in a program of
Vitre's size (every panel's query, selection and expanded flags in one struct), and that `.inside`
was the one line nobody could read. Components replace both, and make reuse one line.

## Alternatives

- **One state for the whole program, and nothing else** (this record's first version). Simple for a
  counter; at Vitre's size, every panel's transient state in one struct, and reuse through
  `.inside`. Kept in part: the program's component may still split its fields into structs with
  methods, which is the plain way to keep what it owns tidy.
- **`.inside(...)` to place a component's view inside its parent's.** Correct, but it asked the
  reader to follow a closure given a closure, at every use.
- **A `Component(SearchBox {}) { (me) => search_box(me, on_search: ...) }` wrapper**, which gave
  local state with no new syntax. Two callbacks and two levels of nesting for what JSX writes as one
  tag.
- **Call syntax for every struct** (`Point(x: 1, y: 2)`). Would give components their syntax for
  free, but every struct would gain a second way to be built. Call syntax is for component types
  only, where the call means more: it places the component in a view.
- **Components recognised by shape** (any struct with `fn view(self)`). One word shorter than
  `implements ui.Component`, but a struct would change how it may be used by gaining a method, and
  errors could not say why something is or is not a component.
- **Props as views of the parent's data.** No copies, but a component's state outlives each build
  of its parent, so a view prop could point into data the parent has since changed; the checker
  could not see it. Copies of text and handles to large data are safe and cheap.
- **Hooks** (`useState`). State hidden in the order of calls, with rules beginners break first.
  `@state` is a field, declared once, visible in the type.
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
- **Two-way bindings** (`$name`). Need `&mut` returns or lenses; left as an open question.

## Consequences

The first milestone (U0) begins with compiler work: F1 to F7, with their SPEC.md text, tests and
records, before the framework's core. Until then the examples in `docs/proposals/ui/` cannot be
checked, and say so; they become checkable programs when the features land.

The features change no program that compiles today: a block after a call whose last parameter is a
list, a bare PascalCase name where a variant or constructor is meant, an integer literal where a
float is expected, a `mut` parameter in a `fn` type, a call of a struct type, `@state`, and a call
of a field are all errors now. F1 to F4 and F7 are useful outside interfaces: list builders
(`List.of { ... }`), `align: Center` and `return Done` for any enum, numeric code without `.0`,
`map.update(key, (mut v) => v.count += 1)`, and callbacks kept in structs. F5 and F6 make the
language know one interface of the `ui` module, as it knows `Display`; while `ui` is experimental,
so are they.

Building a view allocates its tree, as Flutter's widgets do, where the first surface reused a
frame's tables, and each build copies the text props it passes. The cost is bounded by what is on
screen (long lists build visible rows only), and a change rebuilds only the components it touched.
