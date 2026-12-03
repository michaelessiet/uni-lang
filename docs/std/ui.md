# `ui` and `ui.testing`

> **Experimental.** These modules are not covered by the stability guarantee yet and may change
> in a minor release. Importing them warns (W0003) unless the import is written
> `@experimental import ui` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

User interfaces written as components, as [the proposal](../proposals/ui.md) designs them. This
is its first two milestones, U0 and U1: the core, headless, with real text. A program's view is
built, laid out with the [`layout`](layout.md) module's flexbox engine, its text set by the
[`text`](text.md) module in real fonts, painted into a scene of draw commands, and driven by
scripted input under `ui.testing`. There is no window on a screen yet, and no GPU. Source:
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
| `Text(text, style:, size:, weight:, color:, italic:, underline:, strikethrough:, align:, lines:, wrap:, box)` | Text in a style of the theme: `Title`, `Heading`, `Body`, `Caption`, `Code`; see "Text" below |
| `RichText(style:, size:, weight:, color:, align:, lines:, wrap:, box) { Span(...) }` | One paragraph in several styles |
| `Span(text, size:, weight:, color:, italic:, underline:, strikethrough:)` | A piece of a `RichText`, in the text's style with what it changes |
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

## Text

Text is set by the window's typesetter (`text.Typesetter`), in Noto Sans Regular and Bold,
which come with the module, and then in any fonts the program adds:
`ui.testing.start(App {}, fonts: [...])` and `ui.run(App {}, fonts: [...])` take a list of
`font.Font`s, which each character not in the default font takes the first of that has it.
`ui.default_fonts()` gives the two faces.

**The default font** is Noto Sans (SIL Open Font License 1.1) cut down to Basic Latin,
Latin-1, Latin Extended-A and the punctuation interfaces use (dashes, quotes, the bullet a
password shows, the ellipsis of cut text, the euro): 29 KB for each of the two weights, 58 KB
in all, compiled into every program that imports `ui` from C arrays in
`compiler/third_party/fonts`, made by its `make_fonts.py` from the pinned Noto release. It
covers the languages written in the Latin alphabet; Greek, Cyrillic, Arabic, Hebrew, the CJK
scripts and emoji need fonts added until there are system fonts. `Bold` and `Semibold` use the
bold face, `Regular` and `Medium` the regular one.

- **Wrapping.** A `Text` wraps at the width of its box, at the break opportunities of UAX #14,
  in visual order for bidirectional text. `align:` places its lines (`Start`, `Center`, `End`,
  `Justify`; `Start` is the right of Arabic and Hebrew), `lines:` keeps at most that many with
  an ellipsis ending the last, and `wrap: false` ends lines only at line breaks in the text,
  cutting one too wide for its box short.
- **Measuring.** Text elements are measured leaves of the layout tree: the window's text
  system is the layout engine's `Measure`, and lays a text out in the space it is offered. A
  text is marked dirty when what it shows changes (its text, size, weight, spans, alignment or
  number of lines), and only then measured again; a colour does not change its layout. Labels
  (buttons, checkboxes, fields) are one line each, sized by their text. A text has the baseline
  of its first line, so `Row(align: Baseline)` lines up texts of different sizes.
- **Lines on the pixel grid.** The space above and below each baseline is rounded up to whole
  device pixels, so that baselines and line boxes fall on pixels: a 14-pixel line is 20 high
  (15 above the baseline, 5 below).
- **Caches.** Layouts and shaped runs are kept from one frame to the next (`text.Typesetter`),
  rendered glyphs in the window's atlases (`font.GlyphCache`), and each text element's
  sprites from one paint to the next until its text, its width or the atlases change. Text
  that does not change is laid out, shaped and rendered once: a frame that builds every view
  again lays out and shapes nothing (`Tester.text_stats()` counts).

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
  `Shadow`, `Backdrop` (blur), `Glyphs`, `Underline` (a line under or through text, and under
  an input method's composition) and `Icon` (a symbol, until icons are paths). A `Glyphs` is
  one line of text in one span: the part of the line box it covers, its baseline, colour and
  size, the text it shows, a clip rectangle for a field's scrolled text, and a `GlyphSprite`
  for each glyph: its font and number, the device pixel its bitmap goes on, and its tile in
  the window's coverage atlas or colour atlas. `ui.dump(scene)` is its text form, a command a
  line, numbers rounded to pixels and colours as `#rrggbbaa`, with a line of text shown as its
  box and its text rather than its glyphs; `ui.dump(scene, glyphs: true)` adds each glyph on a
  line of its own:

  ```
  quad 16 56 29 32 fill=#f5f5f7ff border=#d2d2d7ff/1 radius=6
  text 28 62 5 20 #1d1d1fff size=14 "-"
  text 12 12 116 28 #1d1d1fff size=20 "Text gallery" baseline=34
    glyph 53 at 12,19 a 0,0 12x15
  ```

- **The headless platform.** The window's size, and input injected by `ui.testing`: pointer
  moves, presses and releases with Shift and a click count (hit-tested against the laid-out
  tree, topmost layer first), keys, text, an input method's composition, and a clipboard.
  Focus follows clicks, Tab and Shift-Tab, and `autofocus`.
- **`ui.run(App {})`** builds, lays out and paints the first frame, then returns, as the headless
  platform has no input of its own. With `UNI_UI_DUMP=layout` or `scene` it prints that frame.
- **Effects.** The headless platform runs no tasks: an `Effect` waits, and a test gives it the
  result its task would give with `finish_effect(key, value)`, which must be of the task's result
  type (`const commands: List<Command> = [...]`, not an array literal).

## Text fields

A `TextField` is controlled (section 2.9 of the proposal): it shows `value`, and each edit
calls `on_change` with the new text. What it keeps besides the text is the framework's, by the
field's identity: the selection with its caret's affinity, how far its text is scrolled, and
what an input method is composing. When the program changes the text itself, a rewrite of the
same length (to capitals, say) keeps the selection, and other text puts the caret at its end.

- **The pointer.** A click places the caret at the grapheme boundary nearest the point,
  Shift-click extends the selection, dragging selects, a double click selects a word
  (`unicode.word_at`) and a triple click everything.
- **Keys.** Left and Right move a grapheme on screen (which in mixed-direction text is not
  always the next in the text); with Alt or Ctrl, a word; with Cmd, to the ends; Home and End
  to the ends; Up and Down to the ends of a field of one line. Shift extends the selection.
  Backspace and Delete delete the selection or a grapheme, a word with Alt or Ctrl, and
  Cmd-Backspace back to the start. Cmd-A (or Ctrl-A) selects everything; Cmd-C, Cmd-X and
  Cmd-V (or with Ctrl) copy, cut and paste through the headless platform's clipboard, a
  paste's line breaks becoming spaces. Typing replaces the selection; Enter calls
  `on_submit`. Key bindings of the field and the elements around it come first, as the
  palette's Up and Down do.
- **Painting.** The selection behind the text, the caret (a one-pixel line in the accent
  colour) while the field has the focus, the composition underlined, and text wider than the
  field scrolled to keep the caret in view and clipped to the field. Right-to-left text starts
  at the right. A password shows a dot for each character, and is not copied.
- **Input methods.** A stand-in until there are platforms: `Tester.compose(text)` shows text
  at the caret, underlined and not yet in the field's text, and `Tester.commit()` types it.

## `ui.testing`

`ui.testing.start(App {})` (with `@experimental import ui.testing` beside `import ui`) starts a
component alone in a window of its own and gives a `ui.Tester`:

| Member | Does |
|---|---|
| `root` | The component itself, as handlers change it; `app.root.count` |
| `events` | What a component started alone sent to the parent it does not have: `["on_search(\"rope\")"]` |
| `click(role:, label:, text:, key:)` | Finds an element and clicks its middle; elements are found by role and label, by the text they show, or by key |
| `click_at(x, y)`, `move_pointer(x, y)`, `hover(...)` | The pointer |
| `click_at(x, y, shift:, count:)`, `double_click(...)`, `drag(from_x, from_y, to_x, to_y)` | The pointer, with Shift and as the `count`th click of a series |
| `type_text(role:, label:, key:, text:)` | Clicks a field unless it has the focus, then types at its caret; `\n` presses Enter |
| `enter_text(text)` | Types into the focused field |
| `press(chord)` | `"enter"`, `"tab"`, `"shift-tab"`, `"backspace"`, `"up"`, `"cmd-k"`, `"shift-alt-left"` |
| `selection()`, `caret()` | The focused field's selection, in bytes of its text, and where its caret is drawn |
| `clipboard()`, `set_clipboard(text)` | The headless clipboard |
| `compose(text)`, `commit()` | An input method's composition, shown at the caret, then typed |
| `text_stats()` | Paragraphs laid out and found in the cache, runs shaped and found, glyphs rendered and found |
| `exists`, `count`, `frame_of`, `text_of`, `hovered`, `focused()` | What is on screen |
| `expect_text(text)` | Stops the test unless an element shows exactly `text` |
| `layout()`, `scene(glyphs:)`, `expect_layout(text)`, `expect_scene(text)` | Snapshots as text; `scene(glyphs: true)` shows each glyph too; an `expect_` shows both on a mismatch |
| `effects()`, `finish_effect(key, value)` | The effects waiting, and their results |
| `refresh()`, `resize(width, height)`, `set_theme(theme)` | Changes made from outside |
| `start(App {}, width:, height:, fonts:)` | Starts a component; `fonts` are added after the default font |
| `builds(name)`, `frames()` | How many times components of a type were built, and frames laid out |

Roles are `Button`, `IconButton`, `Text`, `TextField`, `Checkbox` (also switches), `List`, `Row`
(a pressable row), `Image` (icons), `Group` and `Window`.

## Tests and performance

`compiler/tests/programs/ui_text_gallery.uni` is U1's demo: a text gallery with Latin, Arabic,
Hebrew, Chinese and a colour emoji, rich spans, alignment, a text cut short and a row aligned by
baselines, in layout and scene snapshots, one with every glyph, and a frame that sets no text
again. `ui_text_field.uni` edits fields through `ui.testing` with the pointer, the keys, the
clipboard and an input method, with scene snapshots of the caret, the selection, a
composition and a scrolled field. The counter, to-do, form, palette, component and element
tests hold snapshots with real text sizes.

[`bench/text/text.uni`](../../bench/text/text.uni) times a window of 3,000 text elements (300
rows of ten, each wrapped in 120 pixels) under `ui.testing`, on one core of a shared 2.1 GHz
Xeon, release builds, with the spread of three runs:

| | |
|---|---|
| First frame: build, measure (6,000 layouts, 3,000 runs shaped), lay out | 86 to 103 ms |
| First scene: 48,000 glyphs, 58 rendered into the atlas | 57 to 73 ms |
| Scene again, nothing changed | 6.5 to 8 ms |
| A frame that builds every view again, no text changed: no layout, no shaping | 6.3 to 14 ms |
| A frame where one text changed: two or three layouts | 5.7 to 10.7 ms |

Most of a frame where nothing changed is building the 3,000 views again and comparing what
each shows with what it showed; the text system answers from its caches.

## Not yet

The GPU renderers, platform windows, system fonts and their fallback, scrolling by wheel or
touch, animation (`.animated`, `.transition`), `Canvas`, `Image`, `Memo`, `Stream`, menus,
tooltips, the accessibility tree, messages with `ui.send` (F8), and text inheritance from
containers. Text fields are one line, without undo, and their input methods are a stand-in;
text elements cannot be selected; icons are placeholders (`Icon` commands). A component's view
is built again whenever it ran a handler or its parent was built, even when its props did not
change.
