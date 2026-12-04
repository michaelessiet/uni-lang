# `ui`, `ui.testing` and `ui.gpu`

> **Experimental.** These modules are not covered by the stability guarantee yet and may change
> in a minor release. Importing them warns (W0003) unless the import is written
> `@experimental import ui` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

User interfaces written as components, as [the proposal](../proposals/ui.md) designs them. This
is its first three milestones, U0 to U2: the core, headless, with real text, drawn with the
GPU. A program's view is built, laid out with the [`layout`](layout.md) module's flexbox
engine, its text set by the [`text`](text.md) module in real fonts, painted into a scene of
draw commands, drawn by the Vulkan renderer of `ui.gpu` into an image (see
["The GPU renderer"](#the-gpu-renderer-uigpu)), and driven by scripted input under
`ui.testing`. There is no window on a screen yet. Source:
[`compiler/std/ui.uni`](../../compiler/std/ui.uni),
[`compiler/std/ui/testing.uni`](../../compiler/std/ui/testing.uni) and
[`compiler/std/ui/gpu.uni`](../../compiler/std/ui/gpu.uni).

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
| `Icon(symbol, label:, color:, size:)`, `Spinner(size:)` | An icon ([below](#icons)); something on its way, Lucide's `loader-circle` |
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

### Icons

`Icon`, `IconButton`, the check mark of a `Checkbox` and the `Spinner` draw icons of
[Lucide](https://lucide.dev) (ISC licence, `compiler/third_party/lucide/LICENSE`), stroked with
the [`vector`](vector.md) module: each is SVG path data on Lucide's grid of 24, scaled to the
element's size, drawn 2 units wide (3 for the check mark) with round joins and caps, and
tessellated for the window's scale factor into a `Path` command, kept per icon, size and scale.
`ui.Symbol` names them:

`Plus`, `Minus`, `Close` (Lucide's `x`), `Check`, `Search`, `Trash`, `Pencil`, `SquarePen`, `Copy`,
`Undo`, `Redo`, `RefreshCw`, `Play`, `ExternalLink`, `Link`, `Eye`, `Star`, `Settings`, `Menu`,
`Ellipsis`, `ChevronDown`, `ChevronUp`, `ChevronLeft`, `ChevronRight`, `ChevronsUpDown`, `ArrowUp`,
`ArrowDown`, `ArrowLeft`, `ArrowRight`, `Folder`, `FolderOpen`, `FolderPlus`, `File`, `FilePlus`,
`Terminal`, `SquareTerminal`, `Globe`, `GitBranch`, `Network`, `PanelLeft`, `PanelRight`,
`MessageSquare`, `Bot`, `Info`, `CircleCheck`, `CircleX`, `CircleAlert`, `TriangleAlert` and
`LoaderCircle`: the glyphs of the elements, and those Vitre's interface uses.

`ui.symbols()` lists them, `ui.symbol_name(s)` gives an icon's Lucide name and
`ui.symbol_path(s)` its path data, for drawing one some other way. The icons live in
`compiler/std/ui/icons.uni`, which
[`compiler/third_party/lucide/make_icons.py`](../../compiler/third_party/lucide/make_icons.py)
writes from a pinned Lucide commit: adding one is a line in its list and a run of the script.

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
  an input method's composition), `Path` (triangles in one colour, [below](#paths), which
  icons are) and `Layer` ... `EndLayer` (a clip and an
  opacity: an element with an `opacity` below 1 is one layer, a list and a scroll view clip
  their content to their box, and a popover what it holds to its rounded corners). A `Glyphs`
  is one line of text in one span: the part of the line box it covers, its baseline, colour
  and size, the text it shows, a clip rectangle for a field's scrolled text, and a
  `GlyphSprite` for each glyph: its font and number, the device pixel its bitmap goes on, and
  its tile in the window's coverage atlas or colour atlas. `ui.dump(scene)` is its text form, a command a
  line, numbers rounded to pixels and colours as `#rrggbbaa`, with a line of text shown as its
  box and its text rather than its glyphs; `ui.dump(scene, glyphs: true)` adds each glyph on a
  line of its own:

  ```
  quad 16 56 29 32 fill=#f5f5f7ff border=#d2d2d7ff/1 radius=6
  text 28 62 5 20 #1d1d1fff size=14 "-"
  text 12 12 116 28 #1d1d1fff size=20 "Text gallery" baseline=34
    glyph 53 at 12,19 a 0,0 12x15
  layer clip=10 60 60 30 radius=10 opacity=0.60
  path 100 60 51 31 #e64d1aff triangles=3
  end layer
  ```

- **The headless platform.** The window's size, and input injected by `ui.testing`: pointer
  moves, presses and releases with Shift and a click count (hit-tested against the laid-out
  tree, topmost layer first), keys, text, an input method's composition, and a clipboard.
  Focus follows clicks, Tab and Shift-Tab, and `autofocus`.
- **`ui.run(App {})`** builds, lays out and paints the first frame, then returns, as the headless
  platform has no input of its own. With `UNI_UI_DUMP=layout` or `scene` it prints that frame;
  with `UNI_UI_RENDER=out.png` it draws the frame with the GPU and writes it as a PNG file (or
  says on standard error why it could not).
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
| `render()` | The window drawn with the GPU, as a `gpu.Image`; an error where there is no Vulkan |
| `expect_png(path, tolerance: 2, max_differing: 0)` | Stops the test unless the window drawn matches a golden PNG file; see "Golden images" |
| `render_stats()`, `paint()` | What the last drawing took (`gpu.Stats`); the scene itself, for `ui.draw` or `vector.draw` |

Roles are `Button`, `IconButton`, `Text`, `TextField`, `Checkbox` (also switches), `List`, `Row`
(a pressable row), `Image` (icons), `Group` and `Window`.

## The GPU renderer (`ui.gpu`)

Milestone U2 of the proposal (section 3.2): a scene drawn with Vulkan into an image, headless,
on Mesa's lavapipe (software Vulkan) in tests and CI, or on a machine's GPU. `ui.testing` and
`ui.run` use it through `render`, `expect_png` and `UNI_UI_RENDER`; `@experimental import
ui.gpu` gives it to a program directly:

```uni
@experimental import ui.gpu

fn main(): Result<void> {
    const device = gpu.open()?
    const target = device.target(200, 100)?
    var frame = gpu.Frame.new(200, 100, clear: gpu.Color { r: 1, g: 1, b: 1 })
    frame.shadow(gpu.Rect { x: 10, y: 10, width: 80, height: 40 }, gpu.Corners.all(8), 12, gpu.Color { a: 0.3 })
    frame.quad(gpu.Rect { x: 10, y: 10, width: 80, height: 40 }, gpu.Color { r: 0.2, g: 0.4, b: 1 }, radii: gpu.Corners.all(8))
    const stats = device.render(mut frame, target)?
    print("{stats.draws} draws")
    device.read(target)?.save_png("out.png")?
    return
}
```

### Its parts

| | |
|---|---|
| `gpu.open(software: false)` | A `Device`: the first GPU of the machine, or with `software` a software renderer first (lavapipe), which draws the same pixels everywhere, as tests want. `UNI_GPU_DEVICE=llvmpipe` picks the first device whose name contains the text. An error where there is no Vulkan or no device |
| `device.name`, `device.software` | The device as its driver names it; whether it draws with the processor |
| `device.target(width, height)` | A `Target`: an offscreen surface, RGBA with 8 bits a channel, in device pixels |
| `device.upload(mut atlas)` | Sends a `font.Atlas` to the device: only its tiles written since the last time (`take_dirty()`), or all of it when its size or `generation` changed. One byte a pixel is the coverage atlas, four the colour atlas |
| `device.render(mut frame, target)` | Draws a frame (finishing it) and gives its `Stats`: `draws`, `primitives`, `culled`, `passes`, `blurs`, `layers`, `clips` |
| `device.read(target)` | The target's pixels as an `Image`: RGBA, rows from the top, alpha premultiplied |
| `gpu.Frame.new(width, height, clear:)` | What to draw, in device pixels from the top left, in order |
| `frame.quad(rect, fill, border:, widths:, radii:)` | A rectangle: a fill, a border of four widths laid over it inside the edge, and four corner radii, antialiased |
| `frame.shadow(rect, radii, blur, color)` | A rounded rectangle's shadow, as CSS's `box-shadow` blurs (the Gaussian's deviation is half of `blur`), computed in closed form with no blur pass |
| `frame.underline(rect, color, wavy:, thickness:)` | A line under or through text, or a wave |
| `frame.sprite(dest, tile, color)` | A monochrome sprite: a tile of the coverage atlas in a colour, such as a glyph |
| `frame.color_sprite(dest, tile, opacity:, grayscale:, radii:)` | A polychrome sprite: a tile of the colour atlas (premultiplied BGRA), such as a colour emoji |
| `frame.path(vertices, color)` | Triangles in one colour; see "Paths" |
| `frame.push_layer(clip:, radii:, opacity:)`, `frame.pop_layer()` | A layer: a clip, rounded or not, and an opacity at which what it holds is laid down as one image |
| `frame.backdrop(rect, radii, blur, tint:, saturation:)` | Glass: what was drawn behind the rounded rectangle, blurred (`blur` is the Gaussian's deviation, as CSS's `backdrop-filter: blur()`), saturated, tinted and laid back inside it |
| `Image.pixel(x, y)`, `straight()`, `to_image()`, `png()`, `save_png(path)` | A pixel as `[r, g, b, a]`; the image with alpha not premultiplied, or as an `image.Image`; PNG bytes and files |
| `gpu.decode_png(bytes)`, `gpu.load_png(path)`, `gpu.compare(a, b, tolerance)` | PNG files read back; how two images differ (`image.Comparison`: pixels over the tolerance, the largest difference, the first pixel) |
| `gpu.test_device()`, `gpu.expect_png(image, path, tolerance:, max_differing:)` | For tests of pixels; see "Golden images" |

`ui.draw(scene, mut frame, scale:)` draws a `ui` scene into a frame: `Quad`, `Shadow`,
`Backdrop`, `Underline` and `Layer` as themselves, `Glyphs` as a sprite for each glyph from the
window's atlases (in a layer of its clip, for a field's scrolled text), and `Path` as a path
(a translucent one in a layer of its opacity: see "Paths"). A `ui` colour is not premultiplied,
and the frame premultiplies it.

### How a frame is drawn

- **Batching.** Each primitive is placed, as it is added, on the lowest level above every
  primitive before it that its box (grown by a pixel for its antialiased edge) meets, found
  through a grid of 64-pixel squares. Primitives on one level do not overlap, so they may be
  drawn in any order: a level is drawn pipeline by pipeline, starting with the pipeline the
  level before ended with, and each run of one pipeline is one instanced draw. A list of rows
  is a draw of backgrounds and a draw of glyphs, whatever the number of rows. A primitive
  outside its clip is left out (`culled`).
- **Clips.** A clip is a rectangle and, inside it, a rounded rectangle. The rectangles of a stack
  of clips intersect; the innermost rounded one is exact, and an outer rounded one clips as its
  rectangle where an inner rounded one replaces it. Every instance names its clip, which its
  vertex shader cuts its quad to and its fragment shader applies with antialiasing, so clips
  never split a batch.
- **Layers.** A layer with an opacity below 1 ends the pass: it is drawn on a surface of its
  own, cleared, and laid on the surface below at its opacity, so that overlapping parts do not
  show through each other. Up to `gpu.MAX_LAYERS` (8) such layers nest.
- **Glass.** A backdrop ends the pass too: the region behind it, grown by three deviations, is
  halved (each halving averaging squares of four pixels) until the deviation is three pixels or
  less, blurred across and down by a separable Gaussian, then drawn back inside the rounded
  rectangle, saturated and tinted, and drawing goes on over it. It reads the surface it is drawn
  on, so a backdrop inside a faded layer sees only that layer. Vitre's popovers are a shadow, a
  backdrop and a translucent fill over it: `Popover(blur: 24)`.
- **Colour.** Shaders give premultiplied colour, blended source over for colour and for alpha
  alike (`ONE`, `ONE_MINUS_SRC_ALPHA`), so translucent fills over a transparent surface stay
  translucent: the regression test of Vitre's GPUI, whose additive alpha made them opaque, is
  in `ui_gpu.uni`. Colours blend as their 8-bit values, as browsers do, not in linear light.
- **Atlases.** The coverage atlas is an `R8` texture and the colour atlas a `B8G8R8A8` one,
  sampled with linear filtering, so a sprite at its own size reads each texel's middle exactly.
  `upload` sends the dirty tiles through a staging buffer, or the whole atlas after it grew or
  was packed again.
- **Read back.** `read` copies the target into memory: RGBA, premultiplied. PNG files hold
  alpha straight, so `png()` divides it out, and `decode_png` gives an image marked
  `premultiplied: false`; `compare` compares straight values. The PNG codec and the comparison
  are the [`image`](image.md) module's.

### Paths

A path is triangles in one colour, as a tessellator gives them. In a `ui` scene it is
`Path(rect: Rect, color: Rgba, vertices: List<f32>)`, and in a frame
`frame.path(vertices: [f32], color: gpu.Color)`:

- `vertices` holds **three numbers a vertex: x, y and coverage**, and **three vertices a
  triangle** (nine numbers), a plain triangle list. Positions are logical pixels in a scene
  (`ui.draw` scales them by the scale factor) and device pixels in a frame.
- The coverage, 0 to 1, multiplies the colour and is interpolated across the triangle, so a
  tessellator antialiases an edge with a fringe of triangles about a pixel wide whose outer
  vertices have coverage 0 and inner ones 1; without a fringe, every coverage is 1 and edges
  are aliased.
- `rect` holds every vertex, for the dump (`path X Y W H #rrggbbaa triangles=N`) and for
  batching. A path is clipped by the layers it is in.
- [`vector`](vector.md) makes them: `vector.fill` and `vector.stroke` give a `vector.Mesh`
  whose `vertices` are this list, its fringe one device pixel wide for the scale factor it was
  made for; `ui` makes its icons so. Triangles of a mesh may overlap (a stroke's do at its
  joins and inside its turns), its coverage being the largest of theirs. The `path` pipeline
  blends each triangle source over, which gives the same wherever one of the overlapping
  triangles covers fully, as inside a shape, and a shade more where two fringes overlap; a
  translucent path's overlaps would show, so `ui.draw` draws a `Path` whose colour is not
  opaque at full opacity in a layer of the colour's opacity.

### The backend

The Vulkan side is C, [`compiler/std/native/gpu.c`](../../compiler/std/native/gpu.c),
compiled into programs that import `ui` as `std font`'s sources are (`[native]`, SPEC.md
section 12.1), against the Khronos headers vendored in `compiler/third_party/vulkan`.
Everything above the API is Uni: batching, levels, clips, layers, the passes and their order,
atlas uploads, PNG. A frame reaches C as four lists: the instances (sixteen to twenty-four floats
each, by pipeline), the clips, the numbers of the operations, and the operations (begin a pass
on a surface, clearing it or not; end it; an instanced draw; blur a region; lay a backdrop;
lay a layer), which C records into one command buffer, submits and waits for.

- **Loading.** Vulkan is loaded with `dlopen` (`libvulkan.so.1`; `libvulkan.1.dylib` or
  MoltenVK on macOS; `UNI_VULKAN_LIBRARY` names another) when a device is first opened, and not
  linked: every program that imports `ui` builds and runs where Vulkan is not installed, and
  only `gpu.open` fails there. The process keeps one instance once one is made.
- **What it needs.** Vulkan 1.0 and no extension (MoltenVK's portability ones when offered):
  one graphics queue, host-visible coherent memory, `R8G8B8A8` render targets. One command
  buffer and one fence, waited for each frame, as a headless renderer and its tests want.
  `UNI_GPU_VALIDATE=1` turns on Khronos's validation layer where it is installed; the tests
  run clean under it.
- **Surfaces and swapchains (U6, U7).** A `Target` is what a frame is drawn into, and the
  frame does not know whether it is offscreen. A window's surface will be a `Surface` from
  `device.surface(window)`, whose `next()` gives the `Target` of the swapchain's next image and
  whose `present(target)` shows it; in C a target then borrows its image and adds the acquire
  and present semaphores, and the frame's operations stay the same. The Metal backend (U7)
  takes the same operations.

### Shaders

The shaders are GLSL (Vulkan's dialect), written once in
[`compiler/std/ui/shaders`](../../compiler/std/ui/shaders): `common.glsl` (push constants,
clips, the rounded rectangle's signed distance) and a vertex and fragment shader for each
pipeline: quads, shadows, underlines, monochrome and polychrome sprites, paths, and a vertex
shader with fragment shaders for the passes that read another surface (copying and halving,
the Gaussian, layers, backdrops). [`build.py`](../../compiler/std/ui/shaders/build.py)
compiles them with glslang to SPIR-V, which it writes as C arrays into
`compiler/std/native/gpu_shaders.h`, and translates the SPIR-V with SPIRV-Cross to Metal
Shading Language in `shaders/msl/` (checked in, not run yet). Both are checked in, so
programs need neither tool; `python3 compiler/std/ui/shaders/build.py` writes them again,
and `--check`, which `compiler/tests/gpu.rs` runs, fails when they differ from the sources.
The outputs depend on the tools' versions, which the header records (glslang 15.1.0 and
SPIRV-Cross 2021.01.15, Ubuntu 24.04's): with other versions the check says so and passes.

### Golden images

`app.expect_png("golden/counter.png", tolerance: 2, max_differing: 0)` draws the window on a
software device and compares it with a PNG file (from the current directory): at most
`max_differing` pixels may differ by more than `tolerance` in a channel. On a mismatch the test
stops, saying how many pixels differ, by how much and where the first is, and writes what was
drawn beside the file as `counter.actual.png`, and where they differ as `counter.diff.png` (it
is `image.check_golden`). `UNI_UPDATE_GOLDEN=1` writes the golden files
instead. Where there is no Vulkan, or no software device (a Mac with MoltenVK, say, unless
`UNI_GPU_DEVICE` names the GPU), `expect_png` does nothing and `gpu.test_device()` is `None`,
so the tests pass without looking, unless `UNI_REQUIRE_GPU=1`, which CI sets on Linux. The
golden images were drawn by lavapipe of Mesa 25.2 (`compiler/tests/golden`); the scene
snapshots stay the exact tests, and the pixels a second layer.

PNG files are written and read by the [`image`](image.md) module, which `gpu.encode_png`,
`gpu.decode_png` and `Image.png()` call: every colour type and bit depth read, interlaced or
not, checked against PngSuite.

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

`compiler/tests/programs/ui_render.uni` is U2's demo: the counter, the to-do list and a kitchen
sink with every element that paints (text in spans with lines under and through it and a
colour emoji, the button styles, a checkbox, a switch, icons, a spinner, a field scrolled to
its caret, a list cut to its box, a faded box and a glass popover over coloured stripes),
drawn and compared with golden images in `compiler/tests/golden`, beside the kitchen
sink's scene snapshot and a scene with every command written by hand. `ui_gpu.uni` tests
`ui.gpu` itself: batching (which needs no GPU), PNG files, a golden image of every primitive,
the blending regression, layers, clips, atlas uploads and glass. `compiler/tests/gpu.rs`
checks the shaders against their sources, `UNI_UI_RENDER`, golden images that differ, and
programs where there is no Vulkan. The programs run in `cargo test`, and under AddressSanitizer
and UndefinedBehaviorSanitizer with gcc and clang, lavapipe included.

[`bench/render/render.uni`](../../bench/render/render.uni) times the renderer on lavapipe
(Mesa 25.2, LLVM 20, on four cores of a shared 2.1 GHz Xeon), release builds, with the spread
of three runs. `render` is the whole of a frame: paint the scene, batch it, send what the
atlases gained, draw, wait for the GPU and read the image back.

| | Kitchen sink, 480 by 400 | 3,000 texts, 1280 by 800 |
|---|---|---|
| What is drawn | 182 primitives in 17 draws, 8 passes, a blur and a faded layer | 3,491 primitives on screen (3,490 glyphs) in 2 draws, 1 pass |
| Paint the scene | 0.07 to 0.15 ms | 3.6 to 7.3 ms |
| Batch it into a frame | 0.03 to 0.05 ms | 1.1 to 1.6 ms |
| `render` | 4.7 to 5.0 ms | 13.4 to 15.6 ms |

Opening the device and making its ten pipelines takes 62 to 77 ms, and reading back a 1280 by
800 image 1.1 to 1.3 ms. The first frame of a window adds to that rendering its glyphs into
the atlases and sending them.

## Not yet

The Metal renderer (its shaders are generated, not run), platform windows and their
swapchains, system fonts and their fallback, scrolling by wheel or
touch, animation (`.animated`, `.transition`), `Canvas`, `Image`, `Memo`, `Stream`, menus,
tooltips, the accessibility tree, messages with `ui.send` (F8), and text inheritance from
containers. Text fields are one line, without undo, and their input methods are a stand-in;
text elements cannot be selected; icons are Lucide's alone (an icon of a program's own, as
path data, waits for `Canvas`). The renderer has no gradients, inset shadows, surfaces (video, a simulator's mirror)
or images other than tiles of the colour atlas, and paths come only as triangles. A component's view
is built again whenever it ran a handler or its parent was built, even when its props did not
change.
