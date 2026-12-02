# Proposal: user interfaces

**Status: future direction.** Not part of Uni 1.0 and not in [SPEC.md](../../SPEC.md). Nothing
here is built; the compiler has no `ui` module. This was section 22 of the specification,
marked draft; it moved here so that the specification describes only what is decided
([decision 0007](../decisions/0007-user-interfaces-after-1.0.md)). The direction stays the
one below, and when the open questions are settled it comes back to SPEC.md as a section of
its own, in a minor release, without breaking anything.

## The direction agreed so far

```uni
import ui

struct Counter {
    count: i64
}

fn view(mut state: Counter) {
    ui.column(spacing: 12) {
        ui.text("Count: {state.count}")
        ui.row {
            if ui.button("-") { state.count -= 1 }
            if ui.button("+") { state.count += 1 }
        }
    }
}

fn main() {
    ui.run(title: "Counter", state: Counter { count: 0 }, view: view)
}
```

- Uni draws its own widgets on a thin per-platform layer, in this order:
  macOS, Windows and Linux; then iOS and Android; then the web.
- The application owns one state value. `view` runs when input arrives or
  state changes, and describes the whole interface. Widgets that react, such
  as buttons, return whether they were activated, so no callbacks are stored.
- Frames are driven by the display's refresh signal with no fixed cap. Frame
  data is allocated from a per-frame arena. An idle application does no work.
- `view` functions cannot call `@blocking` functions (compile error, in the
  E07xx range with the async rules).
- Every built-in widget reports its role, label and state to the platform's
  accessibility interface. Widgets with no text, such as icon buttons and
  images, require a `label` or `description` argument (compile error
  otherwise). Items in a dynamic list take a `key` so they keep their identity
  between frames.

Two complete programs in this API: [ui/counter.uni](ui/counter.uni) and
[ui/todo.uni](ui/todo.uni).

## Open questions

- Whether widgets are module functions (as above) or methods on a context value passed to
  `view`. Module functions read well; a context value makes the per-frame state explicit,
  which design rule 4 (local reasoning) favours.
- The layout model: rows and columns with spacing as above, constraints, or a grid.
- Theming, and how a program describes its own look without callbacks or inheritance.
- Animation, which needs time inside `view` without making `view` impure.
- The trailing block in `ui.column(spacing: 12) { ... }`: the call grammar of SPEC.md
  section 23 allows a block after a call, but what it means for a call that is not a
  widget is not specified.
- How a `ui` program is tested, given `uni test` runs each test in a process of its own.

## Why it waits

User interfaces need a platform layer for three desktop systems before the first program
runs, and each open question above changes the API every program would be written in. Leaving
the section in the 1.0 specification would either promise an API that is not built or force
a breaking change when it is. Moving it out costs nothing: no program uses it today.
