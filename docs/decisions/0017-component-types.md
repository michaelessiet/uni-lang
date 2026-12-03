# 0017: Structs that implement `ui.Component` are component types, called like elements, with `@state` fields

- Status: accepted
- Date: 2026-12-03
- Changes: SPEC.md sections 11.1, 14, 18 and 22; the checker (`compiler/src/check/components.rs`),
  the methods the compiler writes for components (`compiler/src/components.rs`), `uni explain`
  E0137, E0408 and E0409; the standard library modules `ui` and `ui.testing`
  ([docs/std/ui.md](../std/ui.md)); features F5 and F6 of
  [docs/proposals/ui.md](../proposals/ui.md) section 5.1, chosen in [0014](0014-ui-syntax.md);
  the commits that add this record

## Context

Decision 0014 chose to write interfaces as components: a struct that implements `ui.Component`,
whose plain fields are props from its parent, whose `@state` fields are its own, whose
`ui.Event<T>` fields carry values up to the parent, and which a parent places in its view in one
line, `SearchBox(on_search: App.show)`. Decisions 0015 and 0016 built the general features this
rests on (children blocks, implicit members, field calls, integer literals for floats, modes in
`fn` types). What was left are the two features that know the interface: F5, component types and
their calls, and F6, `@state`. They needed the `ui` module to exist, and milestone U0 of the
proposal builds its headless core with them.

## Decision

**Component types (F5).** A struct that implements the `ui` module's `Component` is a component
type. The compiler knows the interface as it knows `Display`:

- Its `view` must be `fn view(self): ui.View<C>` with `C` the struct (E0137, a new code in the
  interface range, beside E0131 and E0132). Generic component types are refused for now (E0900).
- Where a `ui.View<P>` is expected, the struct may be called like a function, through a
  constructor derived from its fields in declaration order, by position or by name, plus `key:`.
  `String` and `List<T>` fields take a `str` or `[T]` and keep a copy; `ui.Event<T>` fields take
  the parent's `fn(mut P, own T)` (`fn(mut P)` for `Event<void>`); `children: ui.Children` takes
  the block after the call. Anywhere else the call is E0408, whose suggestion is the struct
  literal.
- The call becomes, in the checked program, a block that makes a `ui.Link<P>` (the outbox the
  component's events queue the parent's handlers on, and the cell the parent's children go in),
  builds the struct literal with each event wrapped by `ui.ui_event`, hands it to the framework
  through its `ui_instance` method, and makes the `View<P>` node with `View<P>.ui_component`. The
  parent's tree holds the component type-erased, so `P` never appears in the component's code.
- The compiler writes three methods for each component type, as Uni text parsed into the struct
  before checking: `ui_instance` (hands it to the framework with its `view`), `ui_props` (moves a
  new value's props into the kept one, whose `@state` stays), and `ui_listen` (points each event
  at a log, for a component started alone in a test). `Component` is an ordinary interface that
  asks for `ui_instance`; `ui.run<C: Component>` and `ui.testing.start` need nothing more.

**`@state` (F6).** A field of a component type marked `@state` is its own state: made from its
default, or the parent's argument, the first time the component appears at its place, and kept
by identity until it leaves. Elsewhere it is E0006. A component placed by a parent cannot change
a prop through a `mut` parameter, in a handler or a method: E0409, "`title` is set by the
parent", in the E04xx range as the proposal said. A component never placed by a call, the
program's root, has no parent, and all its fields are its state, as the proposal says.

**Two changes approved with U0, both from the review of the proposal's examples:**

1. **Forwarding an event directly.** `Checkbox(..., on_toggle: self.on_toggle)`, giving a
   component's own event where a handler of it is expected, now works: it stands for
   `(me) => me.on_toggle()`, which calls the event of the component the handler is given. Only
   `self.x` is rewritten, so the meaning is exact: `self` in a view is the component as it was
   built, and `me` the live one, whose props are the same.
2. **`on_key:` as an element argument.** `Window(..., on_key: [Key("cmd-k", ...)])` and the same
   on `Column`, `Row`, `Stack` and `Popover`: a list of `ui.KeyBinding<S>`, made with the
   constructor `Key(chord, handler)`. **Both forms stay**: the argument where the element is
   written, and the modifier `.on_key(chord, handler)` around any view, including one a function
   or component returned, which has no argument to give, as the proposal's section 2.6 says
   modifiers are for. The examples use the argument on elements they write and the modifier on
   the palette's view.

**Choices the proposal left open, decided here:**

- **Which components may not change props** is decided over the whole program: a component type
  is "placed" when some component call names it. A library component no program places, and the
  root, may change every field. This is the proposal's rule ("the root component has no parent")
  made checkable without knowing which value reaches `ui.run`.
- **An event field with no default is optional**, both in a call and in a struct literal, with a
  default that no one hears. The proposal's own test writes `ui.testing.start(SearchBox {})`,
  which needs it; and a parent not interested in an event should not have to write a handler
  that does nothing.
- **Props are moved into the kept component; nothing is compared.** Whether to skip a rebuild
  when props are equal stays open (proposal section 8), since events have no `Eq`.
- **Component names may not be those of elements** in practice: a view's `Row(...)` is the
  element, since implicit members are looked up before names in scope (decision 0015).

## Alternatives

- **Generating the call in the framework with reflection, or a hidden interface method
  `fn view(self): View<Self>`.** Uni has no `Self` type and no reflection; the written methods
  are ordinary Uni, checked and monomorphized like the rest, so the compiler's special
  knowledge stays in the checker's handling of the call and the three methods it writes.
- **Recognising props by type (`ui.Event` fields, fields without defaults).** The proposal marks
  state, not props, and a prop with a default is common (`placeholder`).
- **Deciding the root syntactically from `ui.run(App {})`.** A component may be started by a
  test, by `ui.run`, or by a helper that takes any `C: Component`; whether a parent places it is
  what decides whether its fields can change under it.
- **A component call with a struct literal inside it** (`Place(SearchBox { ... })`), needing no
  compiler support. Rejected by 0014 for its noise; the derived constructor also gives `str`
  props and handlers of the parent's type, which a struct literal cannot.

## Consequences

Component types work in `uni check`, `uni run` and `uni test`, and the proposal's counter, to-do
list, search box, form and palette check and run under `ui.testing`. Each component call costs
the link (an outbox and a children cell, two small allocations), the copies of its text and list
props, one allocation per event that captures, and the struct; building the view of a component
allocates its tree, as 0014 says.

The checker's errors in the written methods are dropped when the component itself has one (a
missing `view`), which says more; one found only there is the compiler's own mistake and is
shown. Editors see the written methods as members of the type; their names start with `ui_`,
which no component should use.

Unchanged by this record: the module's API is experimental, outside the stability guarantee, and
SPEC.md section 11.1 says so; F8 (generic interfaces, for `ui.send` and messages) is still not
built, so `docs/proposals/ui/counter_messages.uni` does not check, nor does
`terminal_stream.uni`, whose `Stream` element needs channels of a type parameter (proposal
section 5.2).
