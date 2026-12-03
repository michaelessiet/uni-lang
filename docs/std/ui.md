# `ui` and `ui.testing`

> **Experimental.** These modules are not covered by the stability guarantee yet and may change
> in a minor release. Importing them warns (W0003) unless the import is written
> `@experimental import ui` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

User interfaces written as components, as [the proposal](../proposals/ui.md) designs them. This
is its first milestone, U0: the core, headless, with no real text yet. A program's view is built,
laid out with the [`layout`](layout.md) module's flexbox engine, painted into a scene of draw
commands, and driven by scripted input under `ui.testing`. There is no window on a screen yet,
no GPU, and no fonts: text is a placeholder box. Source:
[`compiler/std/ui.uni`](../../compiler/std/ui.uni) and
[`compiler/std/ui/testing.uni`](../../compiler/std/ui/testing.uni).

```uni
@experimental import ui
@experimental import ui.testing

struct Counter implements ui.Component {
    count: i64 = 0

    fn view(self): ui.View<Counter> {
        return Window("Counter") {
            Column(gap: 12, padding: 16) {
                Text("Count: {self.count}", size: 20)
                Row(gap: 8) {
                    Button("-", on_click: (mut app) => app.count -= 1)
                    Button("+", on_click: (mut app) => app.count += 1)
                }
            }
        }
    }
}

test "the counter counts" {
    var app = ui.testing.start(Counter {})
    app.click(role: Button, label: "+")
    assert app.root.count == 1
    app.expect_text("Count: 1")
}

fn main() {
    ui.run(Counter {})
}
```

## Components

A struct that implements `ui.Component` is a component: SPEC.md section 11.1 has the rules, and
decision [0017](../decisions/0017-component-types.md) the reasons. In short:

| Field | Is | Given by the parent as |
|---|---|---|
| `title: String` | a prop | `title: item.title` (a `str`; the component keeps a copy) |
| `items: shared List<Item>` | a prop | `items: self.items` (the handle is copied, not the list) |
| `count: i64 = 0` | a prop with a default | may be left out |
| `on_pick: ui.Event<i64>` | an event | `on_pick: (mut app, index) => ...`, or a method; may be left out |
| `on_close: ui.Event<void>` | an event with no value | `on_close: (mut app) => ...`; called `me.on_close()` |
| `children: ui.Children` | its children | a block after the call, placed with `Slot(self.children)` |
| `@state query: String = ""` | its own state | may be given, as the starting value only |

Every component call also takes `key:`. A component's own event given where one of its handlers
is expected forwards it: `Checkbox(self.done, label: self.title, on_toggle: self.on_toggle)`.

## Elements

The constructors of `ui.View<S>`, written without `ui.` where a view is expected. Every element
takes the box arguments `padding`, `padding_x`, `padding_y`, `width`, `height`, `min_width`,
`min_height`, `max_width`, `max_height`, `grow`, `background`, `border`, `radius`, `opacity` and
`key` (the ones listed with "box" below; the others take those that apply).

| Element | Takes |
|---|---|
| `Window(title, width: 800, height: 600, theme:, on_key:)` | The program's window; its children are laid out top to bottom |
| `Column(gap:, align:, justify:, on_key:, box)`, `Row(...)` | Children top to bottom, or side by side |
| `Stack(align:, on_key:, box)` | The first child takes its place; the others are laid over it, placed by `align` |
| `Spacer()`, `Divider(color:)` | The space left in a row or column; a thin line |
| `Scroll(gap:, box)` | Laid out as a column (scrolling comes with the platform) |
| `Text(text, style:, size:, weight:, color:, box)` | Text in a style of the theme: `Title`, `Heading`, `Body`, `Caption`, `Code` |
| `Icon(symbol, label:, color:, size:)`, `Spinner(size:)` | A symbol; something on its way |
| `Button(label, on_click:, style:, disabled:, box)` | Styles `Primary`, `Secondary`, `Ghost`, `Outline`, `Danger` |
| `IconButton(symbol, label:, on_click:, disabled:, size:)` | `label` is required: a screen reader says it |
| `Checkbox(checked, label:, on_toggle:, disabled:)`, `Switch(on, label:, on_toggle:)` | |
| `Pressable(on_click:, selected:, gap:, box)` | Any content that can be clicked and shown selected |
| `TextField(value, on_change:, label:, placeholder:, kind:, on_submit:, on_blur:, autofocus:, disabled:, box)` | Controlled: shows `value`; each edit calls `on_change` with the new text |
| `ListView(count, row:, row_height: 28, max_height:, height:, scroll_to:, grow:)` | Builds only the rows it shows, calling `row` with the component; `scroll_to` keeps a row in view |
| `Popover(on_dismiss:, width:, top:, blur:, gap:, padding:, on_key:)` | A layer over the window, centred `top` from its top; a click outside calls `on_dismiss` |
| `Slot(children)` | Where a component places the children its parent gave it |
| `Effect(key:, run:, then:)` | Async work, its result given to `then`; see below |

`on_key:` takes a list of bindings, `on_key: [Key("up", (mut me) => me.move_by(-1))]`, which run
while focus is inside the element. The modifier `.on_key(chord, handler)` does the same around
any view, including one a function or a component returned.

Colours are theme tokens, resolved when the window paints: `Foreground`, `Muted`, `Accent`,
`Primary`, `Danger`, `Success`, `Warning`, `Border`, `Subtle`, `Surface`, `Elevated`, `Popover`,
or `Rgb(r, g, b, a)` and `Hex("#366ffb")`. `ui.light()` and `ui.dark()` are the themes.

## How it runs

- **Identity.** An element is known by its position among its parent's children, or by its
  `key`: a path such as `root/v/0/#12/1`. A component's `@state`, and what belongs to the screen
  (hover, press, focus, a list's scroll offset), are kept by identity, and dropped when the
  element leaves.
- **Handlers.** A handler runs against the component that built it. Events it calls queue the
  parent's handlers, which run right after it, innermost component first, in the order queued.
- **Building again.** After handlers run, only the components that ran one are built again,
  with the components inside them; a component inside another's children block is built by the
  parent that gave it. `Tester.builds(name)` counts the builds.
- **Layout.** One `layout.Tree` per window, with a node for each element, by identity: each
  frame sets the nodes' styles, contents and children, removes those of elements that left, and
  lays out what changed.
- **Scene.** Painting gives a flat list of draw commands: `Quad` (fill, border, radius),
  `Shadow`, `Backdrop` (blur) and `Glyphs` (a placeholder for a line of text). `ui.dump(scene)` is
  its text form, a command a line, numbers rounded to pixels and colours as `#rrggbbaa`:

  ```
  quad 16 52 31 30 fill=#f5f5f7ff border=#d2d2d7ff/1 radius=6
  text 28 58 7 18 #1d1d1fff size=14 "-"
  ```

- **The headless platform.** The window's size, and input injected by `ui.testing`: pointer
  moves, presses and releases (hit-tested against the laid-out tree, topmost layer first), keys
  and text. Focus follows clicks, Tab and Shift-Tab, and `autofocus`.
- **`ui.run(App {})`** builds, lays out and paints the first frame, then returns, as the headless
  platform has no input of its own. With `UNI_UI_DUMP=layout` or `scene` it prints that frame.
- **Effects.** The headless platform runs no tasks: an `Effect` waits, and a test gives it the
  result its task would give with `finish_effect(key, value)`, which must be of the task's result
  type (`const commands: List<Command> = [...]`, not an array literal).

## `ui.testing`

`ui.testing.start(App {})` (with `@experimental import ui.testing` beside `import ui`) starts a
component alone in a window of its own and gives a `ui.Tester`:

| Member | Does |
|---|---|
| `root` | The component itself, as handlers change it; `app.root.count` |
| `events` | What a component started alone sent to the parent it does not have: `["on_search(\"rope\")"]` |
| `click(role:, label:, text:, key:)` | Finds an element and clicks its middle; elements are found by role and label, by the text they show, or by key |
| `click_at(x, y)`, `move_pointer(x, y)`, `hover(...)` | The pointer |
| `type_text(role:, label:, key:, text:)` | Clicks a field, then types; `\n` presses Enter |
| `press(chord)` | `"enter"`, `"tab"`, `"shift-tab"`, `"backspace"`, `"up"`, `"cmd-k"` |
| `exists`, `count`, `frame_of`, `text_of`, `hovered`, `focused()` | What is on screen |
| `expect_text(text)` | Stops the test unless an element shows exactly `text` |
| `layout()`, `scene()`, `expect_layout(text)`, `expect_scene(text)` | Snapshots as text; an `expect_` shows both on a mismatch |
| `effects()`, `finish_effect(key, value)` | The effects waiting, and their results |
| `refresh()`, `resize(width, height)`, `set_theme(theme)` | Changes made from outside |
| `builds(name)`, `frames()` | How many times components of a type were built, and frames laid out |

Roles are `Button`, `IconButton`, `Text`, `TextField`, `Checkbox` (also switches), `List`, `Row`
(a pressable row), `Image` (icons), `Group` and `Window`.

## Not yet

Fonts and real text, the GPU renderers, platform windows, scrolling by wheel or touch, animation
(`.animated`, `.transition`), `Canvas`, `Image`, `Memo`, `Stream`, menus, tooltips, the
accessibility tree, messages with `ui.send` (F8), and text inheritance from containers. A
component's view is built again whenever it ran a handler or its parent was built, even when its
props did not change.
