# `accessibility`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import accessibility` or the package sets `experimental = true` under
> `[features]` ([docs/stability.md](../stability.md)).

The macOS Accessibility API: the elements of other apps' windows, as a screen reader sees them,
read and acted on. It is what a program that drives the computer for someone uses to see what
is on the screen and to press, focus and type into it. Source:
[`compiler/std/accessibility.uni`](../../compiler/std/accessibility.uni).

```uni
@experimental import accessibility

fn main(): Result<void> {
    if !accessibility.available() {
        print("only on macOS")
        return
    }
    if !accessibility.is_trusted() {
        accessibility.ask_trust()
        return error("allow this program in System Settings, then run it again")
    }
    const app = accessibility.focused_application()?
    print(app.snapshot(max_depth: 4)?.outline())
}
```

```
AXApplication "Notes"
  AXWindow/AXStandardWindow "Groceries" @240,120 900x600
    AXButton/AXCloseButton @254,134 14x16
    AXTextArea = "eggs, milk" @480,170 640x520 focused
    ...
```

## Permission

macOS lets a program read and act on other apps only once the person has allowed it in System
Settings, Privacy & Security, Accessibility. Until then every call that reads or acts fails
with an error that says so, and `is_trusted()` is false. `ask_trust()` also shows the system's
dialog that leads there, once for each program. A program run from a terminal has the
terminal's permission; a built app has its own.

## Elements

| Function | |
|---|---|
| `available()` | Whether this is macOS. Elsewhere the module compiles and the functions that ask the system trap |
| `is_trusted()`, `ask_trust()` | Whether this program may use Accessibility; `ask_trust` also shows the system's dialog |
| `system_wide()` | The element that reaches every app |
| `application(pid)` | The element of the app whose process is `pid` |
| `focused_application()`, `focused_element()` | The app in front, and the element the keyboard types into |
| `element_at(x, y)` | The deepest element at a point on the screen, in any app |
| `error_text(code)` | The text of an `AXError` code, as the module's messages use it |

An `Element` has attributes, read by name, and actions, done by name. Copies refer to the same
element; two found apart are compared with `e.is_same(other)`.

| Method | |
|---|---|
| `e.attribute(name)`, `e.attribute_or_none(name)` | An attribute as a `Value`; the second gives `None` where it is missing |
| `e.text(name)` | A text attribute, `""` where it has none |
| `e.role()`, `e.subrole()`, `e.title()`, `e.description()`, `e.value_text()`, `e.identifier()` | `AXRole`, `AXSubrole`, `AXTitle`, `AXDescription`, `AXValue` and `AXIdentifier` |
| `e.element(name)`, `e.elements(name)`, `e.children()`, `e.parent()` | Elements an attribute holds, such as `"AXFocusedWindow"` or `"AXWindows"` |
| `e.frame()` | Where it is on the screen, as a `Frame { x, y, width, height }` with `center()` |
| `e.is_enabled()`, `e.is_focused()`, `e.is_settable(name)` | |
| `e.attribute_names()`, `e.action_names()` | What it has and what it can do |
| `e.perform(action)`, `e.press()`, `e.raise()` | Actions, such as `"AXPress"`, `"AXRaise"`, `"AXShowMenu"`, `"AXIncrement"` |
| `e.set(name, value)`, `e.set_text(text)`, `e.focus()`, `e.move_to(x, y)`, `e.resize(w, h)` | Attributes that can be set |
| `e.snapshot(max_depth, max_nodes, actions)` | The element and those inside it, as a tree of `Node`s |
| `e.enable_full_tree()` | Asks an Electron app or a Chromium browser to build its tree |
| `e.set_timeout_ms(ms)`, `e.pid()`, `e.raw()` | |

Points are in the screen's points from the top left of the main display, as the Accessibility
API gives them, which is also where [`input`](input.md) clicks.

A `Value` is `Text(text)`, `Number(value)`, `Flag(on)`, `Point(x, y)`, `Size(width, height)`,
`Rect(x, y, width, height)`, `Range(location, length)`, `Element(element)`, `List(items)`, or
`Other(description)` for anything else. A URL, such as a link's `AXURL`, is `Text` of its
address.

## Snapshots

`e.snapshot(max_depth: 8, max_nodes: 2000)` reads an element and those inside it in one pass,
asking each element for its role, subrole, title, description, value, identifier, position,
size, whether it is enabled and focused, a link's address (`node.url`), whether it is still
loading (`node.is_busy`: a web page whose `AXLoaded` is false, or an element marked
`AXElementBusy`, as `aria-busy` is), and its children in one message. With
`actions: false` it skips asking each element for its actions, which halves the calls on a
large window. Elements that
cannot be read are left out rather than failing the rest. Each `Node` keeps its `element`, to
act on, and `node.outline()` writes the tree as indented lines, a compact view of a window for
a person or a language model to read. `node.all()` lists the nodes in the same order.

## Electron apps and Chromium browsers

Apps made with Electron, such as VS Code, Slack and Discord, and browsers made with Chromium,
such as Chrome, build their accessibility tree only when they think a screen reader is
running; until then their windows show a few empty groups. `app.enable_full_tree()` on the
app's element (`application(pid)`) sets `AXManualAccessibility`, which Electron reads, and
`AXEnhancedUserInterface`, which Chromium reads, and says whether the app took either. The app
may take a moment to fill the tree in. `AXEnhancedUserInterface` makes some apps animate their
windows differently while it is on; `app.set("AXEnhancedUserInterface", Value.Flag(false))`
turns it back off.

## Waiting

Each call asks the other app and waits for its answer, up to the element's time limit
(`set_timeout_ms`, the system's 6 s unless set). Every function that reads or acts
is therefore `@blocking`: async code runs them with `spawn`. An app that is busy is not answered
until the limit.

A program may ask about its own windows, from a worker thread. Its main thread answers, as soon
as it is free: while it waits for the worker, each call fails after 6 s.

## Testing

`compiler/tests/programs/std_accessibility.uni` checks the parts that work everywhere.
`compiler/tests/objc/accessibility.uni` runs on macOS: it reads its own window through the
API from a worker thread, presses a button and types into a field. Without the permission it
checks the error instead.
