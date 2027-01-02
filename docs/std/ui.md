# `ui`, `ui.testing`, `ui.gpu`, `ui.editor`, `ui.markdown` and `ui.term`

> **Experimental.** These modules are not covered by the stability guarantee yet and may change
> in a minor release. Importing them warns (W0003) unless the import is written
> `@experimental import ui` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

User interfaces written as components, as [the proposal](../proposals/ui.md) designs them. This
is its first four milestones, U0 to U3: the core, headless, with real text, drawn with the
GPU, and the widgets and interaction of an application; of U4, a code editor, Markdown and a terminal;
and of U5, a window on macOS, drawn with Metal. A program's view is built, laid out
with the [`layout`](layout.md) module's flexbox engine, its text set by the [`text`](text.md)
module in real fonts, painted into a scene of draw commands, drawn by the Vulkan renderer of
`ui.gpu` into an image (see ["The GPU renderer"](#the-gpu-renderer-uigpu)), and driven by
scripted input on a clock the test steps under `ui.testing`, or, on a Mac, shown in a window
(see ["On macOS"](#on-macos)). Source: [`compiler/std/ui.uni`](../../compiler/std/ui.uni) and its parts in
[`compiler/std/ui/`](../../compiler/std/ui/) (`editing`, `code`, `terminal`, `scrolling`, `overlays`, `keys`,
`motion`, `tasks`, `themes`, `access`, `icons`, `pictures`, `canvas` and `mac`, one module), with
[`compiler/std/ui/testing.uni`](../../compiler/std/ui/testing.uni),
[`compiler/std/ui/gpu.uni`](../../compiler/std/ui/gpu.uni) (with `metal.uni`),
[`compiler/std/ui/editor.uni`](../../compiler/std/ui/editor.uni),
[`compiler/std/ui/markdown.uni`](../../compiler/std/ui/markdown.uni) and
[`compiler/std/ui/term.uni`](../../compiler/std/ui/term.uni).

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

A component keeps the view it built when its parent is built again with the same props and no
handler ran in it: its `view` is not called, so a list of a thousand rows built as components
builds only the ones whose props changed. Props are compared with `==`; events do not count,
and the kept component is given the parent's newest ones. A prop that is a function is the
same when it is the one given before and uses no variable from around it: a function's name, or
a closure over nothing. A closure over a variable, a prop that holds a `shared` handle (whose
object may have changed while the handle stayed
the same) or `children` makes it build every time, as does `@memo(false)` before the struct,
for a view that reads something other than its props and state. `ui.testing`'s
`builds(name)` counts the builds.

## Elements

The constructors of `ui.View<S>`, written without `ui.` where a view is expected. Every element
takes the box arguments `padding`, `padding_x`, `padding_y`, `width`, `height`, `min_width`,
`min_height`, `max_width`, `max_height`, `grow`, `background`, `border`, `radius`, `opacity` and
`key` (the ones listed with "box" below; the others take those that apply).

`grow: 1` takes a share of the room its parent has left. In a `Row`, a `Column`, `Row`, `Stack`
or `Pressable` that grows takes that room and no more: what is in it wraps there, and the
row's other children keep their places. With a `width:` or a `shrink:` of its own it keeps
what it was given. (It was as wide as its content when that was wider than the room, so a
column of long text pushed a button beside it past the row's edge unless it had `width: 0`
with its `grow: 1`; that still works, and is no longer needed.)

| Element | Takes |
|---|---|
| `Window(title, width: 800, height: 600, theme:, dark_theme:, title_bar:, glass:, menus:, keymap:, key_context:, on_key:, on_active:, key:, on_close:, focused:, on_system:, shown:, floating:, min_width:, min_height:, max_width:, max_height:, resizable: true, on_full_screen:, on_resize:, text_scale: 1)` | The program's window; its children are laid out top to bottom, and the person can make it no smaller than `min_width` by `min_height` (120 by 80 when not given) and no larger than `max_width` by `max_height`; see [below](#windows) for its size, the title bar, glass and menu bar. One inside the view is another window ([Several windows](#several-windows)) |
| `App(stays_open:, menus:) { Window(...) ... }` | A program of several windows, each open while it is in the view |
| `Column(gap:, align:, justify:, on_key:, box)`, `Row(...)` | Children top to bottom, or side by side. In a `Row(wrap: true)`, those that have no room left go on in a line under it, `gap` below (`compiler/tests/programs/ui_row_wrap.uni`) |
| `Stack(align:, on_key:, box)` | The first child takes its place; the others are laid over it, placed by `align` |
| `Spacer()`, `Divider(color:)` | The space left in a row or column; a thin line |
| `Scroll(gap:, box)` | A column that scrolls when its content is taller than its box; see [below](#scrolling-and-lists) |
| `Text(text, style:, size:, weight:, color:, italic:, underline:, strikethrough:, align:, lines:, wrap:, mono:, keeps_end:, box)` | Text in a style of the theme: `Title`, `Heading`, `Body`, `Caption`, `Code`; `Code`, and any text with `mono: true`, is set in the monospaced faces (the system's fixed-pitch font on macOS, Noto Sans Mono elsewhere); see "Text" below |
| `RichText(style:, size:, weight:, color:, align:, lines:, wrap:, mono:, box) { Span(...) }` | One paragraph in several styles |
| `Span(text, size:, weight:, color:, italic:, underline:, strikethrough:, code:, on_click:, mono:)` | A piece of a `RichText`, in the text's style with what it changes; with `mono: true`, in the monospaced faces, as inline code is; with `on_click`, a click on its text runs it, as on a link; with `code:`, a capture name such as `keyword`, it takes the colour the theme gives that name in code, as an editor's text does |
| `Icon(symbol, label:, color:, size:)`, `Spinner(size:)` | An icon ([below](#icons)), decoration when `label` is empty; something on its way, a circle that turns once every 0.9 s while it is shown (still with Reduce Motion) |
| `Progress(value, label:, height: 6, color: Accent, width:, grow:)` | A bar as full as `value` says, from 0 to 1; a screen reader is told it as a percentage |
| `Image(picture, label:, fit: Contain, grayscale:, box)` | A `ui.Picture`, at its own size unless the box gives another; decoration when `label` is empty; see [below](#images-canvases-and-charts) |
| `Canvas(label, paint:, animated:, box)` | A box `paint` draws in with a `Painter`: rectangles, lines, shapes, paths and text. With `animated: true` it is painted again at each refresh while it is shown, `paint` reading the clock from `Painter.time` ([Motion](#motion)) |
| `Chart(series, label:, min: 0, max:, capacity:, style: Lines, stacked:, grid: 3, y_labels:, x_labels:, legend:, readout: true, format:, box)` | Lines or bars of one or more `Series`, the newest at the right, with labelled axes, a legend and a readout under the pointer; `height` 96 unless given |
| `Sparkline(values, label:, color: Accent, min: 0, max:, capacity:, fill: true, width: 64, height: 20)` | A small chart of one line, with no grid: a trend beside a number |
| `Button(label, on_click:, style:, size:, label_size:, icon:, disabled:, focused:, box)` | Styles `Primary`, `Secondary`, `Ghost`, `Outline`, `Danger`; sizes `Small`, `Medium`, `Large`, which set the label's size (12, 14, 16, or `label_size`) and the padding around it; `icon` before the label |
| `IconButton(symbol, label:, on_click:, disabled:, size:)` | `label` is required: a screen reader says it |
| `Checkbox(checked, label:, on_toggle:, disabled:)`, `Switch(on, label:, on_toggle:, disabled:)` | |
| `Radio(selected, label:, on_select:, disabled:)` | One of a group; the program keeps which |
| `Slider(value, label:, on_change:, min: 0, max: 1, step: 0, disabled:, width:, grow:)` | Dragged, clicked on its track, or moved by the arrows, Page Up and Down, Home and End; `step` snaps |
| `Select(selected, options:, label:, on_change:, placeholder:, disabled:, width:, grow:)` | A button that opens a menu of `options`; `on_change` gets the index chosen. An option too long for the select's width ends with an ellipsis; the menu is as wide as the select, or as its longest option, and one taller than the window scrolls |
| `Segmented(selected, options:, label:, on_change:, size:, width:, grow:)` | One of a few `options`, all in sight side by side; `on_change` gets the index pressed. They share a `width` or a `grow` evenly |
| `MenuButton(label, style:, size:, label_size:, icon:, disabled:) { MenuItem(...) }` | A button that opens the menu its children are |
| `MenuItem(label, on_click:, shortcut:, icon:, checked:, disabled:) { ... }` | An item of a menu; with children, a submenu; `Divider()` between groups |
| `Pressable(on_click:, selected:, gap:, box)` | Any content that can be clicked and shown selected |
| `TextField(value, on_change:, label:, placeholder:, kind:, icon:, size:, bordered:, on_submit:, on_blur:, autofocus:, focused:, disabled:, box)` | Controlled: shows `value`; each edit calls `on_change` with the new text; `icon` before the text, `size` of its text (14); `bordered: false` for a field on a surface of its own |
| `TextArea(value, on_change:, label:, placeholder:, rows: 3, size:, on_submit:, on_blur:, autofocus:, focused:, disabled:, box)` | Several lines, wrapped, `rows` tall before it scrolls; Cmd-Enter calls `on_submit` |
| `Editor(buffer, on_change:, label:, line_numbers: true, wrap: false, language:, highlighter:, marks:, gutter_marks:, on_gutter_click:, on_hover:, block_line:, block:, center_line:, block_caret:, folding:, folds:, rows: 10, autofocus:, focused:, disabled:, box)` | A code editor over a `shared mut editor.Buffer`, which any handle may change; `on_change` runs after each edit made in it; `wrap` wraps long lines, for prose; see [below](#editors) |
| `ListView(count, row:, row_height: 28, estimated_height:, row_key:, anchor:, max_height:, height:, scroll_to:, scroll_align:, scroll_turn:, on_visible:, grow:, glides:)` | Builds only the rows it shows, calling `row` with the component; see [below](#scrolling-and-lists) |
| `Popover(on_dismiss:, width:, top:, placement:, anchor:, at_caret:, blur:, gap:, padding:, key_context:, on_key:)` | A layer over the window; see [below](#layers) |
| `Dialog(title, on_dismiss:, width: 440, gap:, padding:, blur: 24, dismissable:, key_context:, on_key:)` | A modal layer over a scrim |
| `Slot(children)` | Where a component places the children its parent gave it |
| `Effect(key:, run:, then:)`, `Stream(key:, run:, each:)` | Async work; see [below](#effects-and-streams) |
| `OpenFileDialog(key:, then:, types:, multiple:, folders:, folder:, message:, button:)`, `SaveFileDialog(key:, then:, name:, types:, folder:, message:, button:)` | The platform's dialog asking for files to open, or where to save one; `types` are uniform types or extensions; see [below](#file-dialogs-and-dragging) |
| `WebView(url, label:, on_load:, on_navigate:, scripts:, on_message:, on_history:, size)` | A web page, in the platform's own web view over the window; see [below](#native-views) |
| `RunScript(key, script, web:, then:)`, `WebGo(key, to:, web:)`, `WebSnapshot(key, then:, web:)` | Ask a web view to run a script, go back or forward, reload or stop, or for a picture of its page, as they appear; see [below](#web-views-commands) |
| `VideoView(url, label:, playing: true, muted:, looping:, size)` | A video, played by the platform over the window |
| `FrameView(frame, label:, fit:, size)` | Frames the program pushes, such as a device's screen; see [below](#images-canvases-and-charts) |
| `NativeView(make:, update:, label:, size)` | A view of the program's own (an `NSView` on macOS), placed over the window |

Modifiers wrap any view, including one a function or a component returned:

| Modifier | Does |
|---|---|
| `.on_key(chord, handler)` | Runs `handler` when `chord` is pressed while focus is inside the view |
| `.on_action(name, handler)` | Handles the named action the keymap turns a key into; see [below](#focus-and-keys) |
| `.tooltip(text)` | A tooltip after the pointer rests on the view |
| `.on_hover(handler)` | Runs the handler with `true` as the pointer comes over the view and `false` as it leaves; see [below](#hover) |
| `.shown_on_hover()`, `.hover_group()` | Draws the view only while the pointer is over the view it is in, or over the group around it |
| `.drags_window()` | Pressing on the view, where no control inside it takes the press, moves the window; a double click zooms it as the system says ([below](#windows)) |
| `.highlighted(pieces)` | A `Text` of code whose pieces (`editor.Highlight`: where each starts and ends, and a capture name such as `keyword`) take the colours the theme gives code, as an editor's text does; it costs far less than a `Span` for each |
| `.selectable()` | A `Text` or `RichText` whose text can be selected and copied; on a view that holds texts, a press beside them selects from the nearest ([below](#selectable-text)) |
| `.table()` | A column whose `Row`s are a table's: their cells line up in columns as wide as their widest cell's text; with less room the columns of longer text give up room, wrapping between words, and with less than their longest words take the table keeps that width, so in a `Row(scroll: true)` it scrolls across. Its border is drawn over its rows, which are cut to its corners (`compiler/tests/programs/ui_table.uni`) |
| `.stays_across()` | In a `Row(scroll: true)`, stays where it is as the rest is scrolled across: the line numbers beside code, the first column of a wide table. It comes after what goes under it, in a `Stack`, with a background of its own (`compiler/tests/programs/ui_row_scroll.uni`) |
| `.cursor(shape)` | The pointer's shape over the view, where nothing inside it has one of its own ([below](#the-pointer)) |
| `.context_menu([MenuItem(...), ...])` | A menu where the view is right-clicked |
| `.gradient(ui.linear_gradient([...], angle:, stops:))`, `.gradient(ui.radial_gradient([...], x:, y:, stops:))` | Fills the view with a gradient of up to eight colours in place of its background, inside its corners: linear at an angle in degrees clockwise from upwards (180, the default, top to bottom), or radial from a point (in fractions of the box) to its farthest corner, as CSS's are |
| `.shadow(blur:, x:, y:, spread:, color:, inset:)` | A shadow under the view, as CSS's `box-shadow`: blurred, moved, grown, in the theme's shadow colour unless given; or `inset`, inside it over its background. Several are drawn in the order given |
| `.on_drop(handler)` | Takes files, text, a link or a picture dragged onto the view ([below](#file-dialogs-and-dragging)) |
| `.drag_source(files:, text:, url:, picture:)`, `.on_drag_end(handler)` | Lets the view be dragged out of the window, offering what it is given; told whether it was taken ([below](#file-dialogs-and-dragging)) |
| `.accessibility(role:, label:, value:, checked:, selected:, heading:, hidden:)` | What a screen reader is told the view is, where its kind does not say ([below](#accessibility)) |
| `.focus_group()` | The controls inside are one stop for Tab, and the arrow keys move between them ([below](#focus-and-keys)) |
| `.focus_disabled(on)` | While `on`, nothing inside has the focus or takes it: a page behind a drawer ([below](#focus-and-keys)) |
| `.arriving()` | Words added to the end of the view's texts fade in one after another ([below](#motion)) |
| `.at(x, y)` | Puts a child of a `Stack` at a point from the stack's top left corner, at its own size, as a card on a board or a pin on a map is; partly or wholly outside it too, where the stack cuts it to its box (`compiler/tests/programs/ui_board.uni`) |
| `.animated(curve: Spring, delay: 0)` | Changes of position, size, opacity and background move instead of jumping |
| `.transition(kind, leave:, curve:, delay: 0)` | How the view enters and leaves: `Fade`, `Rise`, `Scale`, `SlideLeft`, `SlideRight`, `Offset(x, y)`, `Grow(scale)`, `Instant` |

`on_key:` takes a list of bindings, `on_key: [Key("up", (mut me) => me.move_by(-1))]`, which run
while focus is inside the element, as `.on_key` does around any view. The native views' `size`
is `width`, `height`, `min_width`, `min_height`, `max_width`, `max_height`, `grow`, `background`
and `key`: what they show is the platform's, so they take no padding, border, radius or
opacity.

### Icons

`Icon`, `IconButton`, the check mark of a `Checkbox` and the `Spinner` draw icons of
[Lucide](https://lucide.dev) (ISC licence, `compiler/third_party/lucide/LICENSE`), stroked with
the [`vector`](vector.md) module: each is SVG path data on Lucide's grid of 24, scaled to the
element's size, drawn 2 units wide (3 for the check mark) with round joins and caps, and
tessellated for the window's scale factor into a `Path` command, kept per icon, size and scale.
`ui.Symbol` names them:

`Plus`, `Minus`, `Close` (Lucide's `x`), `Check`, `Search`, `Trash`, `Pencil`, `SquarePen`, `Copy`,
`Undo`, `Redo`, `RefreshCw`, `Play`, `ExternalLink`, `Link`, `Eye`, `Star`, `Pin`, `Archive`,
`Settings`, `Menu`, `Ellipsis`, `ChevronDown`, `ChevronUp`, `ChevronLeft`, `ChevronRight`,
`ChevronsUpDown`, `ArrowUp`,
`ArrowDown`, `ArrowLeft`, `ArrowRight`, `Folder`, `FolderOpen`, `FolderPlus`, `File`, `FilePlus`,
`Terminal`, `SquareTerminal`, `Globe`, `GitBranch`, `Network`, `PanelLeft`, `PanelRight`,
`MessageSquare`, `Bot`, `Info`, `CircleCheck`, `CircleX`, `CircleAlert`, `TriangleAlert` and
`LoaderCircle`: the glyphs of the elements, and those Vitre's interface uses.

`ui.symbols()` lists them, `ui.symbol_name(s)` gives an icon's Lucide name and
`ui.symbol_path(s)` its path data, for drawing one some other way. The icons live in
`compiler/std/ui/icons.uni`, which
[`compiler/third_party/lucide/make_icons.py`](../../compiler/third_party/lucide/make_icons.py)
writes from a pinned Lucide commit: adding one is a line in its list and a run of the script.

## Images, canvases and charts

A `ui.Picture` is an image to show: its pixels, kept once and shared by every element that shows
it (copying one copies a handle), and a key made from them. `ui.picture(img)` makes one from an
[`image.Image`](image.md) (RGBA, not premultiplied), `ui.picture_png(bytes)` and
`ui.picture_jpeg(bytes)` from a PNG or a JPEG file's bytes, `ui.decode_picture(bytes)` from
either, told apart by their first bytes, and `ui.load_picture(path)` from a PNG or JPEG file. A
JPEG is turned upright as its EXIF orientation says, as a photo taken with the phone turned
should be. `ui.asset(path)` is a PNG or JPEG of the project's
`assets` folder ([`assets`](assets.md)): `Image(ui.asset("logo.png"), "Logo")`. Its path is
checked when compiling and completed by editors, it is read the first time it is shown, and it
is inside the program once built, so it works wherever the program is opened from. On a Mac, `apple.file_icon(path)` is the icon
Finder shows for a file or an app ([`apple`](apple.md)). `Image` shows one at its own size, or
at `width` and `height` (given one, the other keeps its shape), filling a box of another shape
as `fit` says: `Contain` shows all of it, centred; `Cover` fills the box and cuts off the rest;
`Fill` stretches it. It is resampled once for each size it is shown at, averaging the pixels it
covers when made smaller, and kept in the window's colour atlas while it is shown; `radius`
rounds its corners and `grayscale` takes out its colour.

`FrameView(frame, label:, fit:, size)` shows frames as they come: a phone's or an emulator's
screen mirrored frame by frame, or video the program decodes. Give it the latest frame's picture
each time the view is built, such as from a `Stream` whose task reads frames from the device
(the Android emulator's, with [`grpc`](grpc.md)) and sends each as `ui.picture(rgba)`:

```uni,no_run
struct Mirror implements ui.Component {
    @state screen: ui.Picture = ui.Picture {}

    fn view(self): ui.View<Mirror> {
        return Column {
            Stream(key: "screen", run: (out) => frames(out), each: (mut me, frame: ui.Picture) => me.screen = frame)
            FrameView(self.screen, label: "Android screen", height: 640)
        }
    }
}
```

Each `FrameView` holds a texture of its own on the GPU, at the frame's own size, which each new
frame is written over; the GPU scales it to the box, blending the four nearest pixels, so a frame
is never resampled on the processor (`Image` resamples every picture into a tile of the colour
atlas, and would keep a tile for every frame it was given). A `Cover` box draws the part of the
texture it shows. A frame larger than 4096 pixels a side is made smaller first, and a box drawn
at less than half a frame's size may alias, as there are no mipmaps. On macOS and iOS a frame
can be the memory of an `IOSurface`, such as a simulator's display or a `CVPixelBuffer`'s:
`unsafe ui.surface_picture(surface, frame:)` keeps the surface, and the GPU draws it with
nothing copied, each frame showing what its owner last wrote (`frame` is a count the program
raises when it is a new frame, so that the window is drawn again). On Android it takes an
`AHardwareBuffer *` of red, green, blue and alpha with 8 bits each that the processor can read,
and copies each new frame of it once to the GPU, as the frame is drawn: it may be written again
when the next is shown. Screen readers are told of it as an image.

A `Canvas` is a box its `paint` closure draws in, called with a `Painter` the size of the box,
in logical pixels from its top left:

| Painter | Draws |
|---|---|
| `rect(x, y, width, height, color, radius:, opacity:)` | A rectangle, its corners rounded |
| `line(x0, y0, x1, y1, color, width: 1, opacity:)`, `polyline(points, color, width: 1.5, opacity:)` | A line; a line through `points`, x and y of each in turn |
| `polygon(points, color, opacity:)`, `circle(cx, cy, radius, color, stroke: 0, opacity:)` | A shape filled; a circle, filled or, with `stroke`, its outline |
| `fill(path, color, opacity:)`, `stroke(path, color, width:, join:, cap:, opacity:)` | A [`vector.Path`](vector.md), filled or stroked |
| `text(text, x, y, color: Muted, size: 11, weight:, align:)` | A line of text, `x` where `align` puts it |

Colours are the theme's or `Rgb(...)`/`Hex(...)`. Shapes are tessellated for the window's scale
and antialiased, and what falls outside the box is cut off. `p.pointer` is where the pointer
is in the box, from its top left, while it is over the canvas and nothing covers it there
(`None` otherwise), so a canvas can draw what is under it. The canvas is painted each time the
window is, from what `paint` captured when the view was built, so what it shows changes when
the view is built again with other values.

`Chart` is a canvas that draws `series`, each a `ui.Series { values, color: Accent, fill: true,
width: 1.5, name: "" }`, its values oldest first, from `min` to `max` (when not given, the largest value, or the largest total when stacked),
with `grid` lines across. With `capacity`, the chart has room for that many values and fills
from the right, so a history that keeps its last `capacity` values moves left as it grows.
`style: Bars` draws bars instead of lines, and `stacked` lays each series on those before it,
as the parts of a whole: processor time in programs and in the kernel, say. `Sparkline` is one
line of `values`, small and with no grid, as beside each row of a list. `label` is required on
all three, as on an icon, and is what a screen reader says: what it shows, and the value now.

A chart can also be read. `y_labels` writes the value of each grid line just above it, inside
the plot at the left, and rounds the top up so they are round numbers (1, 2, 2.5 or 5 times a
power of ten apart) unless `max` is given. `x_labels` are spread evenly under the plot, the
first at the left edge and the last at the right. `legend` puts each series that has a `name`
above the plot, beside its colour. While the pointer is over a chart, the readout draws a line
down through the nearest values, a dot on each line, and a panel of each series' name and value
there, headed by the slot's x label when there is one for each value; `readout: false` turns it
off. `format` writes the values for the axis and the readout, `ui.chart_value` unless given: to
about three figures, with `k`, `M` and `B` (`1.5k`, `12`, `0.25`).

```uni
Chart([ui.Series { values: self.system.copy(), color: Danger, name: "System" },
       ui.Series { values: self.user.copy(), color: Accent, name: "User" }],
      label: "Processor use, the last minute", max: 100, capacity: 60, stacked: true, height: 56,
      format: (v) => "{v:.1}%")
Chart([ui.Series { values: self.input.copy(), name: "Input" },
       ui.Series { values: self.output.copy(), color: Success, name: "Output" }],
      label: "Tokens this week", y_labels: true, x_labels: ["Mon", "Tue", "Wed", "Thu", "Fri"],
      legend: true, height: 140)
```

[`examples/29_activity`](../../examples/29_activity) shows all of them: an app's icon by each
row, a sparkline of its processor time, and charts of the machine's over the last sixty
samples.

## Text

Text is set by the window's typesetter (`text.Typesetter`), in Noto Sans Regular and Bold,
which come with the module, and then in any fonts the program adds:
`ui.testing.start(App {}, fonts: [...])` and `ui.run(App {}, fonts: [...])` take a list of
`font.Font`s, which each character not in the default font takes the first of that has it.
`ui.default_fonts()` gives the two faces.

**The default font** is Noto Sans (SIL Open Font License 1.1) cut down to Basic Latin,
Latin-1, Latin Extended-A and the punctuation interfaces use (dashes, quotes, the bullet a
password shows, the ellipsis of cut text, the euro), with the keys of keyboard shortcuts as
macOS menus show them (`⌘ ⇧ ⌥ ⌃`, the arrows `← ↑ → ↓`, `⎋ ⌫ ⌦ ↩ ⏎ ⇥ ⇞ ⇟ ↖ ↘`) from Noto
Sans Symbols, Symbols 2 and Math, so a `MenuItem`'s `shortcut: "⇧⌘P"` draws as written: 30 KB
for each of the two weights, 60 KB in all, compiled into every program that imports `ui` from C arrays in
`compiler/third_party/fonts`, made by its `make_fonts.py` from the pinned Noto release. It
covers the languages written in the Latin alphabet; Greek, Cyrillic, Arabic, Hebrew, the CJK
scripts and emoji need fonts added elsewhere than in a window on macOS. `Bold` and `Semibold`
use the bold face, `Regular` and `Medium` the regular one.

**System fonts, on macOS.** A window on macOS sets text in the system's fonts instead:
`system-ui`, SF Pro, in the weight each text asks (from its variable font's weight axis), then
the program's fonts, then faces CoreText finds as text needs them
(`ui.system_typesetter()`, `text.Typesetter.find`). A character no face has, or a weight or
slant no face that has it is near, asks CoreText once: for the face it would draw it in
(Hiragino for Japanese, Apple SD Gothic Neo for Korean, Apple Color Emoji, SF Pro Italic),
and when that one cannot be drawn here, for its pick for Japanese, Korean or Chinese, then
for any installed face with the character. So `⌘⇧⌥⌃`, Chinese, Japanese, Korean, Thai and
emoji show, and italic is SF Pro's italic rather than an oblique. Nothing is discovered at
startup: finding and mapping SF Pro takes about 7 ms, and each face found later, 1–5 ms,
once. CoreText only finds the faces; they are mapped from their files (`font.map`), shaped by
HarfBuzz and drawn by FreeType as the bundled fonts are, and Apple Color Emoji's PNG glyphs
by `font`. PingFang, CoreText's pick for Chinese, keeps its outlines in a table FreeType does
not read, so Chinese is set in Hiragino. Runs asked for their layout, scene or first frame
(`UNI_UI_DUMP`, `UNI_UI_RENDER`, `UNI_UI_HEADLESS`), tests and other systems keep the bundled
fonts, so their output is the same everywhere.

- **Wrapping.** A `Text` wraps at the width of its box, at the break opportunities of UAX #14,
  in visual order for bidirectional text. `align:` places its lines (`Start`, `Center`, `End`,
  `Justify`; `Start` is the right of Arabic and Hebrew), `lines:` keeps at most that many with
  an ellipsis ending the last, and `wrap: false` ends lines only at line breaks in the text,
  cutting one too wide for its box short. It is cut at its end, or with `keeps_end: n` before its
  last `n` characters: `Text(path, wrap: false, keeps_end: name.len)` keeps the last part of a
  path whole while there is room for it.
- **Measuring.** Text elements are measured leaves of the layout tree: the window's text
  system is the layout engine's `Measure`, and lays a text out in the space it is offered. A
  text is marked dirty when what it shows changes (its text, size, weight, spans, alignment or
  number of lines), and only then measured again; a colour does not change its layout. Labels
  (buttons, checkboxes, fields) are one line each, sized by their text. A text has the baseline
  of its first line, so `Row(align: Baseline)` lines up texts of different sizes.
- **Beside other views.** A `Text` or `RichText` in a `Row` gives way when the row is too
  narrow for everything in it: it wraps or is cut short in the room that is left, and what is
  beside it (a badge, a button, an icon) stays inside the row. A text that wraps keeps at
  least its longest word, up to ten ems, so it is never squeezed to a letter a line. `shrink:
  0` keeps a text at its full width, as a `width:` does, and a row that scrolls across
  (`scroll: Horizontal`) keeps every text whole. Before, a text kept its full width whatever
  was beside it, and pushed the views after it out of the row.
- **Lines on the pixel grid.** The space above and below each baseline is rounded up to whole
  device pixels, so that baselines and line boxes fall on pixels: a 14-pixel line is 20 high
  (15 above the baseline, 5 below).
- **Caches.** Layouts and shaped runs are kept from one frame to the next (`text.Typesetter`),
  rendered glyphs in the window's atlases (`font.GlyphCache`), and each text element's
  sprites from one paint to the next until its text, its width or the atlases change. Text
  that does not change is laid out, shaped and rendered once: a frame that builds every view
  again lays out and shapes nothing (`Tester.text_stats()` counts).

### Selectable text

`.selectable()` lets a `Text` or `RichText` be selected, as a label in AppKit or a paragraph in
a browser can. A drag selects from where it was pressed to the pointer, a double click a word
and a triple click the paragraph, and a click with Shift moves the selection's end. The
selection is drawn behind the glyphs in the theme's `selection` colour, or in
`.selectable(highlight:)`'s, for text on a background where the theme's can't be seen (a
message in the accent colour, when the selection is a tint of it); the system's Copy
(Cmd-C, or Ctrl-C) puts what it holds on the window's clipboard, and Escape or a click
elsewhere lets it go.

On a view that holds texts (a `Column` or a `Row`, such as a message's bubble), `.selectable()`
lets a press anywhere in it that isn't on one of its selectable texts (a list's bullet, its
margin, the room between two paragraphs) begin the selection in the one of them nearest the
pointer, as a document's margin does. A button in it is pressed as before. A selectable
`markdown.Markdown` is selectable this way as a whole.

A selection goes on from the text it began in into the selectable texts after or before it: a
drag, or a click with Shift, ends in the selectable text under the pointer or nearest it, and
every selectable text between the two is selected whole, in the order they are written. The
texts a selection can reach are those of its region: the scroll view or list around the text
it began in, or else the dialog or window. Select All (Cmd-A, or Ctrl-A) selects every
selectable text of that region. Copy gives a line for each text, and a tab between texts that
are directly in one `Row` (a table's cells). A drag held past the top or bottom edge of the
scroll view scrolls it, faster the further past, and the selection goes on to what comes into
view. A `ListView` keeps only the rows it shows: a selection that reaches rows it no longer
keeps (or Select All) is copied once the list has built them, at the next frame, up to 5000
rows (`compiler/tests/programs/ui_select_across.uni`). A focused
field takes its own keys first, so its Copy copies from the field. The pointer is an I-beam
over a selectable text (over a link in it, a pointing hand). Tests read it with
`Tester.selected_text()`.

Colours are theme tokens, resolved when the window paints: `Foreground`, `Muted`, `Accent`,
`Primary`, `Danger`, `Success`, `Warning`, `Border`, `Subtle`, `Surface`, `Elevated`, `Popover`,
or `Rgb(r, g, b, a)` and `Hex("#366ffb")`. `ui.light()` and `ui.dark()` are the themes.

## How it runs

- **Identity.** An element is known by its position among its parent's children, or by its
  `key`: a path such as `root/v/0/#12/1`. A component's `@state`, and what belongs to the screen
  (hover, press, focus, scroll offsets, a text field's selection and undo steps, what an editor
  or a terminal keeps besides its buffer), are kept by identity, and dropped when the element
  leaves: one that comes back with the same identity starts afresh.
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
  icons are), `Fill` (the same, for a translucent shape whose triangles do not overlap, such
  as the area under a chart's line) and `Layer` ... `EndLayer` (a clip and an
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
  moves, presses and releases with Shift and a click count, right clicks and the wheel
  (hit-tested against the laid-out tree, topmost layer first), keys, text, an input method's
  composition, and a clipboard. Its clock moves only when a test advances it, in frames of
  1000/60 ms: scrolling momentum, springs, transitions, tooltip delays and key sequences all
  run on it, so a test sees the same frames each run.
- **`ui.run(App {})`** in a program built for macOS opens a window ([below](#on-macos)) and
  returns when it is closed: the window code is the module's file for macOS,
  `ui/host.macos.uni`, which a build for another system leaves out. An app for iOS or Android
  has a window too, the whole screen (`ui/host.ios.uni`, and `ui/host.android.uni`,
  [below](#on-android)). Elsewhere, or with `UNI_UI_HEADLESS`, `UNI_UI_DUMP` or `UNI_UI_RENDER` set, it
  builds, lays out and paints the first frame, then returns, as the headless platform has no
  input of its own. With `UNI_UI_DUMP=layout` or `scene` it prints that frame;
  with `UNI_UI_RENDER=out.png` it draws the frame with the GPU and writes it as a PNG file (or
  says on standard error why it could not); a program of [several windows](#several-windows)
  prints each. Before the frame, its effects and streams run and
  their results are given as they come, until none is running, at most 100 results. A program
  whose effects never end (a sampler that starts again after each sample, a stream that stays
  open) sets `UNI_UI_RESULTS=N`, to draw after N results (an effect's result, or the values a
  stream sent since it was last given some), or `UNI_UI_WAIT_MS=T`, to draw after T
  milliseconds; what is still running then is said on standard error (`ui: drawn with 1 effect
  still running, after 3 results`).
- **Effects.** Tasks run on the main thread when something asks: `ui.run` runs them to the
  end, and a test runs them (`run_effects`), lets them take a turn (`step_effects`), or gives an
  effect the result its task would give (`finish_effect`); see [below](#effects-and-streams).

## Text fields and text areas

A `TextField` is controlled (section 2.9 of the proposal): it shows `value`, and each edit
calls `on_change` with the new text. A `TextArea` is the same with several lines: it wraps its
text at its width, is `rows` lines tall, and scrolls to keep its caret in view. What it keeps besides the text is the framework's, by the
field's identity: the selection with its caret's affinity, how far its text is scrolled, and
what an input method is composing. When the program changes the text itself, a rewrite of the
same length (to capitals, say) keeps the selection, and other text puts the caret at its end.

The caret is a line a point wide in the accent colour. On a screen it blinks, showing for half
a second and hidden for the next, whole again whenever something is typed or clicked or the
focus moves; between blinks the window is not drawn, and after about ten seconds with none of
that the caret stays shown, so that a window left open comes to rest. A test's caret is still, so that a scene
is the same whenever it is taken, unless it asks with `Tester.set_caret_blink(true)`. In an
empty field it stands before the placeholder, a point clear of its first letter, and a window
that is not in front draws none.

- **The pointer.** A click places the caret at the grapheme boundary nearest the point,
  Shift-click extends the selection, dragging selects, a double click selects a word
  (`unicode.word_at`) and a triple click everything, or in a text area the paragraph.
- **Keys.** Left and Right move a grapheme on screen (which in mixed-direction text is not
  always the next in the text); with Alt or Ctrl, a word; with Cmd, to the ends; Home and End
  to the ends; Up and Down to the ends of a field of one line. Shift extends the selection.
  Backspace and Delete delete the selection or a grapheme, a word with Alt or Ctrl, and
  Cmd-Backspace back to the start. Cmd-A (or Ctrl-A) selects everything; Cmd-C, Cmd-X and
  Cmd-V (or with Ctrl) copy, cut and paste through the headless platform's clipboard, a
  paste's line breaks becoming spaces in a field of one line. Typing replaces the selection;
  Enter calls `on_submit`, or in a text area starts a new line, Cmd-Enter (or Ctrl-Enter)
  calling `on_submit`. In a text area Up and Down move a line, keeping the caret's column.
  Key bindings of the field and the elements around it come first, as the palette's Up and
  Down do.
- **Undo.** Cmd-Z (or Ctrl-Z) undoes, Cmd-Shift-Z or Cmd-Y redoes. Typing at the caret is one
  step until it pauses for a second, the caret moves or something else is done; deleting
  likewise; a paste, a cut or a composition is a step of its own. A field keeps 200 steps,
  with its selection at each, by identity.
- **The clipboard** is an interface, `ui.Clipboard`, with `read_text()` and
  `write_text(text)`, and `read()` and `write(content)` for all its forms
  ([below](#the-clipboard)); the headless platform's (`ui.memory_clipboard()`) holds what it
  is given in memory, and a test may give the window its own (`Tester.use_clipboard`), as a
  platform will. A field pastes the clipboard's text, or else its link.
- **Painting.** The selection behind the text, the caret (a one-pixel line in the accent
  colour) while the field has the focus, the composition underlined, and text wider than the
  field scrolled to keep the caret in view and clipped to the field. Right-to-left text starts
  at the right. A password shows a dot for each character, and is not copied.
- **Input methods.** A stand-in for a platform's: `Tester.compose(text)` shows text at the
  caret, underlined and not yet in the field's text, `Tester.commit()` types it, and
  `Tester.cancel_composition()` drops it. `Tester.compose(text, selected:)` gives the clause
  it converts, in bytes of `text`, underlined thicker and without a caret; an empty
  `selected` is where its caret is in the composition, which is otherwise at the end.

## Editors

`Editor` shows a buffer of `ui.editor`, which holds the text, the selections and the history,
so that a program changes the text through the buffer and the editor shows it, and each
buffer keeps its own undo. The element keeps only how far it is scrolled and what an input
method is composing. It lays out and draws only the lines in view, so a long file costs what
a screenful does. The component that shows it is built again after each edit made in it.

```uni
@experimental import ui
@experimental import ui.editor

struct Code implements ui.Component {
    @state buf: shared mut editor.Buffer = shared mut editor.buffer("fn main() \{\n\}\n")
    @state edits: i64 = 0

    fn view(self): ui.View<Code> {
        return Window("Code") {
            Editor(self.buf, on_change: (mut me) => me.edits += 1, label: "code", grow: 1)
        }
    }
}
```

- **Painting.** A gutter of line numbers (`line_numbers: false` hides it), the caret's line
  highlighted, each selection behind the text with a mark where it takes a line break, the
  text clipped to the box and scrolled to keep the newest caret in view, an input method's
  composition at the first caret, underlined, and each caret.
- **Wrapping.** Without `wrap`, a long line runs on and the editor scrolls sideways to its
  caret, as code wants. With `wrap: true`, as prose wants, a line longer than the width goes
  on in rows below it, broken where `std text` breaks a paragraph. Up and Down, Page Up and
  Page Down move by rows, keeping the column; Home and End (and Cmd-Left and Cmd-Right) go to
  the row's ends, Home on a line's first row to its indentation first. The rows of each line
  are counted for the whole buffer, kept in it (`Buffer.wrapped`), and counted again when the
  text, the width or the scale changes, laying out again only lines whose text was not
  counted before.
- **Highlighting.** `language: Uni` (or `Json`) draws the text as that language's code, in
  the theme's `code` colours (`ui.CodeColors`: keywords, types, functions, strings and their
  escapes and interpolations, numbers, comments, constants, attributes, operators), light and
  dark ones built in and read from a theme file's `highlight.syntax`, as gpui-component's are.
  Uni is read as the compiler's lexer reads it, a line at a time: a line's colours depend on
  the line and on whether an earlier one left a `"""` string open, which is kept for each line
  and worked out again, after an edit, only from the lines that hold `"""`. Only the lines in
  view are read. A disabled editor is not highlighted. `ui.highlight(language, code)` gives
  the pieces of any text (`ui.Piece`: bytes `start` to `end`, and its `ui.Token`), for a
  program that shows code elsewhere.
- **Highlighters.** `highlighter:` highlights the text in place of `language`, as any
  language a tree-sitter grammar reads: `treesitter.highlighter(grammar, highlights)` makes
  one from a grammar and its highlights query ([treesitter.md](treesitter.md)), and a program
  may write its own (`editor.Highlighter`, whose `highlights(buffer, start, end)` gives
  `editor.Highlight`s, ranges named by tree-sitter capture names). The editor asks for the
  lines in view each time it paints; the highlighter keeps its tree, and follows the
  buffer's changes from the version it last read (`Buffer.edits`), so that an edit is parsed
  again from the last tree. A name is coloured by the theme's style for the longest of its
  dotted prefixes it names (`ui.CodeColors.named`, every entry of a theme file's
  `highlight.syntax`, with its `font_weight` and `font_style`: `function.method.call` takes
  `function.method`'s, or `function`'s), and otherwise by its `ui.Token`
  (`ui.capture_token(name)`); `ui.code_style(theme, name)` gives the colour, bold and
  italic a name is drawn in.
- **Folding.** With `folding: true`, a line that is not blank and the lines after it indented
  further, up to the last of them that is not blank, fold away under it: a line indented as
  far as the first, such as a closing brace, ends the range and stays in view. A marker in the
  gutter beside the first line (shown while the pointer is over the editor, and always for a
  fold) folds the range and opens it again; a folded line ends in a mark that opens it when
  clicked. Cmd-Alt-[ folds the innermost range at each caret that is not folded already, the
  next one out when it is, and Cmd-Alt-] opens it; with Shift, every range. Carets move past
  what a fold hides, by arrows, words and rows; one put there anyway (a search, a click on
  the mark, Cmd-End into a fold at the end) opens the folds around it. Folds are kept in the
  buffer, anchored to the text, so they move with edits around them, and one whose lines an
  edit took away goes. A fold's lines take no rows, in an editor that wraps too. `folds:`
  gives the ranges in place of those by indentation: an `editor.FoldSource`, asked again when
  the text changes. A `treesitter.Highlighter` is one, and folds by the syntax tree, as
  tree-sitter editors do: each named node of three lines or more folds under its first line,
  its last line left in view when it holds only the closing bracket (or `end`). A program
  with its own ranges, such as a language server's, gives them with
  `buffer.set_fold_ranges(ranges)`.
- **Marks.** `marks:` marks ranges of the text, as an IDE marks diagnostics, matches and a
  debugger's line: `ui.TextMark { start, end }` in bytes, with an `underline` colour (wavy,
  as a diagnostic's, or `straight`), a `background` colour behind the range, or, with
  `whole_lines`, behind every line it touches. An empty mark takes the width of the
  character after it. `gutter_marks:` mark lines in a column at the gutter's left, as a
  diff does: `ui.GutterMark { line, lines, color, shape }`, a `Bar` beside the lines, a
  `Wedge` above `line` where lines were deleted (below the last line for `line` past it),
  or a `Dot`, as a breakpoint is. `on_gutter_click` is given the line clicked anywhere in
  the gutter but its fold markers, and leaves the caret where it was; the column shows
  while there are gutter marks or a handler, so an editor that marks lines now and then
  keeps its text still by giving `on_gutter_click`. `on_hover` is given the offset of the
  text under the pointer each time it moves over another, and -1 when it leaves the text or
  the editor, which is where a program shows a diagnostic's message or asks a language
  server for its hover.
- **Blocks under a line.** `block:` is a view shown under line `block_line:` (from 0), as
  a card across the text, as an IDE shows a diff's change under its last line with the
  text it replaced: 12 points in from each side of the text and at most 720 wide, laid out
  in that width, and as tall as it is. It floats over the lines below it rather than
  pushing them down (as Vitre's hunk peek does), and is cut to the editor. It scrolls with
  its line, and goes while that line is out of view or folded away, when nothing finds it
  and Tab skips it. It takes the pointer's presses before the text does, so a press on it
  leaves the carets where they are, and the wheel over it scrolls the editor. When
  `center_line:` changes, the editor scrolls to show that line in the middle of its view,
  leaving the carets where they are, as moving from one change to the next does; the same
  line again does nothing until it was set to another line or `None` in between, so the
  reader scrolls freely meanwhile. `compiler/tests/programs/ui_editor_peek.uni` is the
  whole hunk peek: gutter marks, a click there to open the card, `Hunk 1 of 3`, the
  previous and next changes, Revert and Close.
- **Modes.** `block_caret: true` draws each caret as a block on the character after it
  (half the line's height wide at a line's end), as Vim's Normal mode does. A character
  typed into an editor (or a text field or area) that a key context around it binds in the
  window's keymap runs that binding rather than going into the text, as does one that goes
  on with a key sequence; bindings outside any context leave typed text alone. So a Vim
  layer is two key contexts, as in Vitre:
  `[{"context": "Normal", "bindings": {"x": "vim::DeleteChar", "d d": "vim::DeleteLine", "i":
  "vim::Insert"}}, {"context": "Insert", "bindings": {"escape": "vim::Normal"}}]`, with the
  editor inside `Column(key_context: if normal { "Normal" } else { "Insert" })`; the
  program moves the selections itself (`Buffer.selections`). An uppercase letter is bound as
  `shift-a`, a space as `space`, and other characters as themselves (`$`).
- **Completion.** `Popover(anchor: k, at_caret: true)`, by the editor whose key is `k`, goes
  below the editor's first caret, or above it where there is no room below; it does not
  take the focus, so typing goes on in the editor, and the program's `on_key` bindings
  around the editor move through the list.
- **The pointer.** A click places the caret, Shift-click extends the selection, dragging
  selects, a double click selects a word, a triple click the line, and Option-click adds a
  caret or takes one away. The wheel scrolls.
- **Keys.** As in a text area, at every caret, with Vitre's commands:

  | Keys | |
  |---|---|
  | Cmd-Alt-Up, Cmd-Alt-Down | A caret on the line above or below each |
  | Cmd-D | The next occurrence of the selection selected as well |
  | Escape | One caret again |
  | Alt-Up, Alt-Down | The lines moved up or down |
  | Cmd-Shift-D, Cmd-Shift-K | The lines duplicated, deleted |
  | Cmd-/ | The lines commented, or uncommented, with `//` |
  | Cmd-], Cmd-[, Tab, Shift-Tab | The lines indented, outdented (Tab indents the lines when a selection spans them) |
  | Page Up, Page Down | A page up or down |
  | Cmd-Alt-[, Cmd-Alt-] | The range at each caret folded, opened (with `folding`; with Shift, all of them) |

- **`ui.editor`** is the text without the element, and does not depend on `ui`. A `Rope` is a
  persistent tree of chunks that counts bytes, characters, UTF-16 units and lines, and
  converts between them. A `Buffer` edits one: `apply(changes, kind)` makes edits at several
  places at once, and the moves, insertions, deletions and line commands above are its
  methods (`insert`, `newline`, `backspace`, `move_carets`, `add_caret_vertically`,
  `select_next`, `toggle_comment`, `move_lines`, ...). `undo` and `redo` take back a group
  of edits of one kind, with the selections it had; `anchor(offset)` gives an offset that
  follows the edits; `version` counts the changes, so a program can tell when to save, and
  `edits` holds the latest changes (`TextEdit`: the bytes, rows and columns before and after,
  as tree-sitter needs them), which undo, redo and `reset` empty.
  `fold_ranges()` gives the ranges that fold (by indentation, or those given with
  `set_fold_ranges(ranges)` until `clear_fold_ranges()`), `fold(line)`, `unfold(line)`, `toggle_fold`,
  `fold_all` and `unfold_all` make and open folds, and `folds()` and `hidden()` say what they
  hide.

## Markdown

`ui.markdown` parses the Markdown that notes and messages are written in, and shows it.
`markdown.document(source)` reads `source` as a `Document` of blocks (paragraphs, headings, code blocks,
list items with their depth, number and task box, tables, rules, each with how deep it is
quoted and where it is in the source, `start` to `end`), whose text is a list of `Run`s of one
style each: strong, emphasis, code, strikethrough, and a link's target. `markdown.plain(runs)`
is the text alone. It reads ATX and setext headings, hard and soft line breaks, block quotes,
nested lists, task lists, fenced code, GitHub's tables, thematic breaks, and inline code,
emphasis by CommonMark's rules for pairing delimiters, `~~`, links, images (as their text),
autolinks, bare `https://` addresses and escapes, and code indented by four spaces
(outside lists); HTML and reference links are paragraphs.

A table is a header row, a row of `---` with a `|` in it and as many cells, and the rows under
it until a blank line or another kind of block; the header may be the last line of a paragraph,
whose lines before it stay a paragraph. A `Table` block has its cells as written (`cells`) and
as runs (`rows`), the header first, every row as wide as the header (a row with fewer cells, as
one still being written, gets empty ones), and each column's `ColumnAlign` from its colons
(`Auto`, `Left`, `Center`, `Right`). `cell_text()` is its cells' plain text,
`table_markdown()` the table written again as Markdown, and `table_csv()` its text as CSV.

`markdown.Markdown(source, on_task:, on_link:, highlight:, actions:, selectable:, style:, read_only:)` is a component that shows
a document: headings in six sizes (the sixth muted), code on a subtle background in the colours of its language
(a line longer than the block scrolls across, not wrapping),
tables as a grid of columns that line up from row to row (each as wide as its widest cell,
long text wrapping between words when there is less room, and the table scrolling across
rather than break a word: `.table()`), code in the monospaced faces, lists with their markers
or their boxes, quotes behind a bar, links
in the accent colour, underlined. `highlight(language, code)` gives a code block's highlights,
`editor.Highlight`s named as tree-sitter names captures, which the theme colours as it does
an editor's (`Span(code:)`); the default, `markdown.known_highlights`, knows Uni and JSON, and a
program with tree-sitter grammars passes its own, built on a `treesitter.Highlighter`
(`compiler/tests/programs/ui_markdown_chat.uni` highlights JSON that way). It runs each time
the component is built: a document whose source and options are what they were is not, so give a
function, or a closure that uses no variable from around it. With `actions: true`, a code block shows its language and a Copy
button, and a table buttons that copy it as Markdown and as CSV, as a chat shows them; the one
pressed says "Copied" for a moment. With
`selectable: true`, the text of each block (a paragraph, a heading, a list item, a code block, a
table's cell) can be selected and copied as a `.selectable()` text's can, a selection going on from one block into the next
(`compiler/tests/programs/ui_markdown_select.uni`); links in it still follow a click. A task's box calls `on_task` with where its box is in the
source (`Block.task_at`), so the owner can change the text, and a click on a link calls
`on_link` with where it goes, for the owner to follow, as
[`examples/28_notes.uni`](../../examples/28_notes.uni) does: a link to another note's file opens
that note, and the system opens the others. Links are followed with the pointer; they do not
take the focus, so the keyboard does not reach them yet.

`style:` is a `markdown.Style`, whose fields say what is drawn another way than it comes:

```uni
markdown.Markdown(reply.text, style: markdown.Style { scale: 1.2, item_gap: Some(4), gap_above_heading: Some(18) })
```

| Field | |
|---|---|
| `scale` (1) | How large every text is beside its usual size, the room between blocks with it |
| `gap` (10) | The room between two blocks |
| `item_gap`, `gap_above_heading`, `gap_below_heading` | The room between two items of a list, over a heading and under it, where it is another |
| `line_color`, `link_color`, `code_color` | Rules, a table's grid and a quote's bar; links; code in a line of text |
| `code_background`, `code_border` | The box of a code block, which has no edge unless given one |

`read_only: true` is for a message, which is read and not edited: a task's box shows whether it
is ticked and is not pressed (`compiler/tests/programs/ui_markdown_style.uni`).

## Terminals

`ui.term` is a terminal without a PTY and without `ui`: `term.terminal(rows:, cols:,
scrollback:)` makes a `Terminal`, and `feed(bytes)` (or `feed_str`) reads what a program writes
as a VT500-series terminal does, with the state machine of DEC's parser that `vte` implements.
It reads control characters, escape and CSI sequences (with `:` subparameters), OSC strings,
and UTF-8 split anywhere across feeds, and keeps the screen they draw: a grid of `Cell`s, each
with a character, its width (wide characters take two columns), colours (the palette's 256,
RGB, or `DEFAULT`), attributes (`BOLD`, `DIM`, `ITALIC`, `UNDERLINE`, `BLINK`, `INVERSE`,
`HIDDEN`, `STRIKE`) and an OSC 8 hyperlink. Lines that scroll off the top go to the scrollback,
up to `scrollback_limit`; `line(k)` reads line `k` of the scrollback and screen together, of
`history_len() + rows`. It keeps the alternate screen, a scroll region, tab stops, the DEC
line-drawing characters, insert and origin modes, autowrap, the title (OSC 0 and 2), the
cursor's shape (DECSCUSR), OSC 52's clipboard, and the `Modes` a program sets for keys, pastes
and the mouse. What runs the program sends it `encode_key(chord)` for a key in those modes (the
arrows as `ESC O` in application cursor mode), `paste(text)` for a paste (between bracketed
paste marks when it asked for them), `encode_mouse(button, col, row, action, shift:, alt:,
ctrl:)` for the pointer, and `take_reply()`, the answers to DSR and DA. `encode_mouse` gives what
a `Press`, `Release`, `Drag` (a button held), `Move` (none held) or `Wheel` turn (button 0 up, 1
down, sent as 64 and 65) over cell `col` of row `row` sends in the mouse mode the program asked
for: nothing without one, drags only in 1002 and 1003, moves only in 1003; `ESC [ < b ; x ; y M`
(`m` for a release) in SGR mode (1006), else `ESC [ M` and three characters, each 32 more than
the button and the position (at most 223). `resize(rows, cols)` wraps again the lines of the
main screen and the scrollback that went on at the edge (`Line.wrapped`, as against a line
break), at the new width, with the cursor on the same character; the alternate screen's lines
are cut or filled at their ends, as other terminals do.

`Terminal(terminal, on_input:, on_resize:)` is the element that shows one:

```uni
struct Shell implements ui.Component {
    @state tm: shared mut term.Terminal = shared mut term.terminal()

    fn view(self): ui.View<Shell> {
        return Window("Shell") {
            Terminal(self.tm, on_input: (mut me, bytes) => me.send(bytes), on_resize: (mut me, rows, cols) => me.pty_size(rows, cols), grow: 1)
        }
    }
}
```

- **Its size.** It asks for `rows` and `cols` (24 by 80) of text of `size` (13), and after each
  layout resizes the terminal to as many as fit its box, its lines wrapped again at the new
  width. When that changed the terminal's size, `on_resize` is given the rows and columns, for
  the program's PTY (`TIOCSWINSZ`), after the layout.
- **Painting.** Each cell's background, then its text in Noto Sans Mono, bundled with `ui`
  (bold in its bold face, italic as an oblique, dim at a lower alpha, inverse swapped, hidden
  not drawn), underlines and strikes. Box drawing (U+2500 to U+257F, light, heavy and double,
  with their joins) and block elements (U+2580 to U+259F) are drawn as rectangles, so that they
  meet across cells; other characters come from the fallback fonts. The cursor is drawn in the
  shape the program asked for (block, underline or bar), hollow while the terminal is not
  focused, and not at all when the program hid it or the view is scrolled back. While an input
  method composes, what it composes is drawn over the cells from the cursor on, underlined,
  with a bar after it, where the input method's candidates are shown too.
- **Input.** What is typed, pasted (Cmd-V, Ctrl-Shift-V) and pressed is given to `on_input` as
  the bytes the program reads, and an input method's text is sent when it is committed. Without
  `on_input`, or `disabled`, it shows output alone (a log) and Tab moves on past it.
- **The mouse.** When the program asked for mouse reports (modes 1000, 1002 or 1003, in SGR
  form with 1006) and Shift is not held, presses and releases of the primary and secondary
  buttons over the terminal, drags (in 1002 and 1003), moves with no button held (in 1003, once
  a cell) and the wheel are given to `on_input` as `encode_mouse` writes them, with Option as
  the meta modifier, and not handled by the element.
- **Selection.** Otherwise, or with Shift held, dragging selects cells, by character, across
  lines and the scrollback; a double click selects a word (letters, digits and `_-./~:@+%#?=&`)
  and a triple click a line, with the lines it went on to at the edge; Shift-click extends the
  selection. It is drawn behind the text in the theme's `selection` colour. Cmd-C (and
  Ctrl-Shift-C) copies it to the window's clipboard: lines that went on at the edge joined,
  others ended by a line break, without the spaces at their ends. Output that changes the text
  selected, and anything sent to the program (typing), end it.
- **Scrollback.** The wheel, and Shift with Page Up and Page Down, scroll back through the
  scrollback; input scrolls to the bottom again.

## On Android

An app made with `uni build --app --target android` ([Android apps](../guide/building.md#android-apps))
draws in its window with Vulkan, through a swapchain, at the display's refresh while something
moves, as fast as the display goes, and not at all at rest. A device whose Vulkan cannot present
in a window says so in the app's log.

- **The edges.** The window is the whole screen, behind the system's bars. What they, a camera in
  the screen and the on-screen keyboard cover is the window's safe area, as on iOS: the content of
  a `Window` keeps clear of it, and with `safe_area: false` reaches the edges.
- **Touch** is as on iOS: taps, long presses, scrolling with momentum, swipes and pinches.
- **Turning the phone** lays the window out for its new size and draws it before Android shows it;
  the program goes on, as it does when the app is away, where nothing is drawn.
- **Back** presses Escape where that does something (an open menu, popover or dialog, or a binding
  of `"escape"` around the focus), and otherwise leaves the app.
- **Keys** of a keyboard connected to the phone are the chords of `on_key`, with Ctrl as `cmd`,
  except in a `Terminal`, where Ctrl is itself.
- **The on-screen keyboard** comes up while a text field has the focus, with what its `kind` asks
  for (an email address, a number, a search, a password), its suggestions, corrections, swiping and
  composition; what it is still composing counts as typed. Back puts it away, and a tap in the field
  brings it back. A password, a code editor and a terminal take what is typed as it comes.
- **Dark mode** and the display's density are followed as they change.
- **The clipboard** holds text. Pictures, files and rich text a program copies are not shared yet.
- **Fonts.** Text is set in the system's: Roboto, then the faces Android finds for the characters it
  lacks, emoji among them.

- **Editing text** is as on iOS: handles at both ends of what is selected, and a caret that goes
  with a finger held on it. Android's own toolbar has Cut, Copy, Paste and Select all.
- **How large the person reads**, and that they asked Android for no animations, are in
  `on_system`'s `text_scale` and `reduce_motion`.

TalkBack reads and works the window as VoiceOver does on an iPhone
([accessibility](#accessibility)), and other tools that read the screen find its elements too. Nothing
is made for them while none listens.

Not there yet: a loupe, notifications and opening files.

## On macOS

`ui.run` opens an AppKit window of the size `Window` asks, at the screen's scale, and draws it
with Metal ([below](#the-backend)), its text in the system's fonts, SF Pro first and faces
CoreText finds for the rest ([Text](#text)). Its view takes the mouse (with Shift, Option and the click
count), the wheel, the keys with their modifiers, and text from input methods through
`NSTextInputClient`, which composes in fields, text areas and editors. In a text field or a
text area the input method sees the field's own text with the composition in it, counted in
UTF-16 units as AppKit counts: the selection, where the composition is, the text of a range,
where a range is on the screen and which character is at a point. So it can reconvert text
already typed, underline the clause it converts thicker than the rest of the composition
(with no caret while it does), keep its caret where it puts it in the composition, and place
its candidate window under the clause; the commands it does not use (a Return, an arrow, a
Delete) reach the field as keys. A password's text is not given to it. In a code editor it
sees the caret's line, counted from the start of the buffer, and composes, underlines and
reconverts there as in a field. In a terminal it sees the composition alone, with its
candidate window at the caret. The clipboard
is `NSPasteboard`'s. File dialogs are sheets on the window, files, text, links and pictures
dragged from other programs reach `.on_drop`, and a drag out of an element is an
`NSDraggingSession` ([below](#file-dialogs-and-dragging)). The program's loop waits for
AppKit's events, and for the tasks effects started, and draws a frame when something changed.
A move of the pointer changes something when it is over another element than before, drags or
slides, or moves a menu's highlight or a tooltip; one within a row or over empty space draws
nothing ([`bench/ui/hover.uni`](../../bench/ui/hover.uni): 360 moves down a list of 5,000 rows
draw 12 frames, one for each row crossed).
While something moves, it draws one at each refresh of the screen the window is on, 60 or 120
times a second, as its display link ticks (on macOS 13 and earlier, which have none, at 60).
A window that cannot be seen, covered, minimised or on another space, is not drawn, and its
animations skip ahead rather than run; it is drawn when it shows again. On iOS frames are drawn only at the screen's refresh: a touch, a key, a new size or
new traits build what changed at once, so that the next touch meets it, and ask for a frame,
which the display link draws, moved on to the time the frame will be shown
(`targetTimestamp`). The link asks for 80 to 120 frames a second, 120 preferred, which a
ProMotion screen gives (an iPhone's only with `CADisableMinimumFrameDurationOnPhone` in the
app's `Info.plist`, which `uni build --app` sets), and is paused at rest. The first frame is
the exception: when UIKit connects the scene, the window reads its size, scale, safe area and
traits, then builds the app once and presents it at once (`ui.run` builds nothing before). Closing the window
ends `ui.run`, and so does quitting the application (Cmd-Q, Quit in the Dock's menu, logging
out), which AppKit would otherwise do by ending the process: `ui.run` returns, and what the
program does after it (saving, closing a database, its `defer`s) runs. When the system asked
(logging out, restarting, shutting down), its request is left unanswered while the program
ends, whatever the reason it gives, and is answered as the program exits, once what it printed
is out: the logout carries on then. If the program shows a window again instead, the request is
answered then as declined, and the logout stops. While AppKit tracks a menu or a live resize,
the tasks effects started still run, their timers too, and their results reach the view, which
goes on changing. When `ui.run` returns, the window and everything it held are freed, whether it
was closed or the application quit.

With `UNI_UI_STATS=1` the window writes a line on standard error for each second in which it
drew or built anything:

```
ui: 61 frames (input 3, animation 58); 61 builds, 0.42 ms each; a frame: paint 0.31 ms, draw 1.10 ms of which 0.64 waiting, 842 commands, 3 GPU passes
```

The frames, then what asked for them: `input` (the mouse, the keys, an input method, a screen
reader), `animation`, `effect` (a result an effect delivered), `resize` (the window's size or
scale), `system` (appearance, accent and accessibility settings), `timer` (a tooltip's delay,
a key sequence's) and `other` (the first frame, say); a frame two things asked for counts for
both. Then the builds of the view with its layout, and the time each took on average; then
what a frame cost on average: painting its scene and drawing it with the GPU, with how much of that was spent waiting for the
screen to give back a surface or for the GPU, rather than working; and the last
frame's scene commands and GPU passes. A second with nothing drawn or built writes nothing,
so a window at rest is silent. It goes through [`std apple`](apple.md), which declares the
Objective-C classes it needs ([decision 0022](../decisions/0022-objective-c-classes.md)).

With `UNI_UI_TRACE=1`, on every system and headless too, each step of starting and of each
frame writes a line on standard error with the microseconds it took and, after `at=`, when it
ended, in microseconds since 1970, which a harness compares with when it started the program:

```
ui-trace layout 470us at=1765790000123456 layouts=50 layouts_cached=0 shaped=25
```

The steps: `run` (entering `ui.run`), `runtime`, `fonts`, then for each round of each frame
`build`, `effects` and `layout`, then `paint`, `upload` (the atlases) and `draw` (the scene
batched for the GPU); `gpu_open` (with Vulkan's `vk_instance`, `vk_device` and
`vk_pipelines`), `gpu_render` and `gpu_read` when a frame is drawn offscreen
(`UNI_UI_RENDER`, `render`); and with Metal `metal_device`, `metal_library` (whether the
shaders `uni build` compiled were loaded), `metal_functions` and `metal_pipeline` for each
pipeline the first time (`thread=worker` for a window's, made while the program starts, which
ends with `metal_prepare`; `metal_prepared` is how long the first frame waited for them),
`next_drawable`, `encode`, `commit` and `first_frame`.

## Windows

A window follows the system's appearance: with no `theme`, it paints with `ui.light()` or
`ui.dark()` as the system is light or dark, and changes when the system does. `theme` gives a
window a theme of its own for both, and `dark_theme` one for when the system is dark. The light
and dark themes take the system's accent colour for `Accent`, `Primary`, the focus ring, the
selected row and the text selection; a window's own theme keeps its colours. With Increase
Contrast on, borders are drawn in `Muted` and `Muted` text half way to `Foreground`, in any
theme. With Reduce Transparency on, nothing the framework draws shows what is behind it, in
any theme: the window, its surfaces, and menus, popovers and tooltips are opaque, and nothing
is blurred behind them. A theme set by a test (`set_theme`) wins over the choice of theme.

A program that draws in colours of its own is told the system's settings by
`Window(on_system:)`, which is given a `ui.System` (`dark`, `reduce_motion`,
`reduce_transparency`, `increase_contrast`, `accent`, the accent colour the person chose, and
`text_scale`, how much larger than usual they read, which an iPhone and Android say) when the window opens and
again whenever one of them changes:

```uni
Window("Notes", theme: mine(self.tint), on_system: (mut me, s) => me.tint = s.accent) {
    // ...
}
```

`Window(text_scale: 1.3)` sets every text in the window 1.3 times its size, a control's label and
a field's text too, and what holds it grows with it unless its height is fixed. An app passes the
system's `text_scale` on, or as much of it as its pages have room for.

`title_bar` is how the window's top looks:

- `Standard`, the default, is AppKit's title bar with the title in it.
- `Transparent` leaves the bar to the view: the content goes up to the top of the window,
  under the traffic lights, and the title is not shown.
- `Inset(x:, y:)` does the same and moves the traffic lights to `x` from the left and `y`
  from the top of a bar as tall as they are with `y` above and below them, as Vitre's title
  bar has them. In full screen they are where AppKit puts them.
- `Bare` does the same without the traffic lights: the view draws the buttons it wants, as a
  floating note does its close and expand.

With a title bar of the view's, the view takes every click at the top of the window, and a
strip marked `.drags_window()` moves the window when pressed where nothing inside it takes the
press; a double click there zooms or minimises the window, or does nothing, as the system's
"Double-click a window's title bar" setting says.

```uni
Window("Notes", title_bar: Inset(x: 16, y: 18), glass: 0.6) {
    Row(gap: 8, padding: 12) {
        Spacer()
        Button("Share", on_click: (mut me) => me.share())
    }
        .drags_window()
    // ...
}
```

`glass` makes the window see-through to the blurred desktop behind it
(`NSVisualEffectView`; a floating window's is the system's Liquid Glass, `NSGlassEffectView`,
on macOS 26 and later, and a HUD blur before): the background and `Surface` are `glass`
opaque, `Elevated` `glass + 0.08`, menus and popovers all but opaque (they are read over the
window's own content), and `Subtle` is made opaque enough to show on them. With Reduce Transparency
on, the window is opaque again. Reduce Motion is read from the system too
([Motion](#motion)). Tests set all of these with `Tester.set_appearance`,
`set_accent_color`, `set_reduce_transparency`, `set_increase_contrast`, `set_text_scale` and
`set_reduce_motion`, read the theme in use with `Tester.theme()`, and ask whether a point
moves the window with `Tester.drags_window(x, y)`.

`on_active` is given `false` when the window stops being active, and `true` when it is active
again. Active means in front, taking the keys, and visible. Another window or app comes in
front, or it is minimised, hidden or covered: then `false`. What moves only for show (a
spinner, a pulsing mark) should stop then. On macOS every frame drawn with Metal makes the
driver hold about 180 MB until a second after the last one, so an animation that never stops
keeps the window that much bigger the whole time (`bench/ui/orb.uni`: 313 MB while it pulses,
135 MB a second after another window takes the keys). A window that cannot be seen is not
drawn at all; one that is seen behind another still is, unless the program stops. Tests say
when with `Tester.set_active(on)`.

```uni
Window("Chat", on_active: (mut me, on) => me.in_front = on) {
    if self.thinking && self.in_front {
        Stream(key: "orb", run: (out) => pulse(out), each: (mut me, n: i64) => me.beat = n)
    }
    // ...
}
```

`min_width`, `min_height`, `max_width` and `max_height` are followed as the view changes: a
sidebar that opens can ask for more room, and a window that is too small for it then grows, its
top left corner staying where it is. With `resizable: false` the person can't change the
window's size, zoom it or put it in full screen; the program still can, by giving a least and a
largest size that are the same.

`on_resize` is given the window's width and height as it opens and whenever they change, before
anything is shown at the new size: a view leaves out what a narrow window has no room for, or
shows it another way (`compiler/tests/programs/ui_window_size.uni`).

`on_full_screen` is given `true` once the window fills the screen and `false` once it is back:
in between it has no title bar, so there is no room to leave for its buttons, and a player may
put its controls away. Tests say so with `Tester.set_full_screen(on)`, and read the limits with
`Tester.window_limits()` (`compiler/tests/programs/ui_window_limits.uni`).

### The pointer

The pointer takes the shape of what is under it: an I-beam over a text field, text area,
editor or terminal that is not disabled and over selectable text, a pointing hand over a link in rich text or Markdown,
and an arrow elsewhere and behind a dialog. `.cursor(shape)` gives a view and what is inside it
one of the `Cursor` shapes (`Arrow`, `IBeam`, `PointingHand`, `Crosshair`, `OpenHand`,
`ClosedHand`, `ResizeLeftRight`, `ResizeUpDown`, `NotAllowed`); a view inside with a shape of
its own keeps it, so a field in a handle still shows the I-beam. While a button is held the
pointer keeps the shape it was pressed with, and while text is typed it hides until it moves,
as AppKit's text views do. Tests ask for the shape at a point with `Tester.cursor_at(x, y)`.

### The menu bar

`Window(menus:)` gives the window's menus in the menu bar: a `MenuItem` for each menu, its
children its items, `Divider()`s and submenus as in any menu. An item's `shortcut` runs it
wherever the focus is, before the views' own keys, as the system's menus take their key
equivalents first; a disabled item or one in a disabled menu does not, and its key goes on to
the view. `checked` and `disabled` follow the view as it is built again.

```uni
Window("Notes", menus: [
    MenuItem("File") {
        MenuItem("New Note", on_click: (mut me) => me.add(), shortcut: "cmd-n")
        Divider()
        MenuItem("Export") {
            MenuItem("PDF", on_click: (mut me) => me.export(Pdf))
        }
    },
    MenuItem("View") {
        MenuItem("Sidebar", on_click: (mut me) => me.toggle_sidebar(), shortcut: "cmd-s", checked: self.sidebar)
    },
]) {
    // ...
}
```

On macOS the program's menus go between the application's menu (About, Hide, Hide Others,
Show All and Quit, named for the program) and the system's Window menu (Minimize, Zoom, Close
Window, the windows), with the system's Edit menu after File (Undo, Redo, Cut, Copy, Paste and
Select All, which press their keys in the view); a menu of the program's titled `Edit` or
`Window` takes the place of the system's, and one titled `Help` is the Help menu, last.
Tests choose an item by its menus' titles with `Tester.choose_menu("File > Export > PDF")`,
which says whether there was one enabled to choose, and read the menus as text with
`Tester.menu_bar()`.

### Several windows

A `Window` anywhere in the view but at its top is another window of the program's, open while
it is in the view, as a dialog is shown while it is: a handler opens one by changing the state
that puts it there, and closes it by taking it out. Its handlers are those of the component
whose view it is written in, so the windows show and change the same state; a component whose
view is a `Window` is one too, given props and sending events like any other. The components,
their `@state`, the effects and streams (and their tasks), the clock and the clipboard are the
program's; each window has its own tree, layout, layers, focus, pointer, scroll offsets,
accessibility tree, keymap, menus and theme. A program of windows that come and go, none at
the top, gives an `App`, whose children are its windows:

```uni
struct Docs implements ui.Component {
    @state open: List<String> = ["notes.txt"]
    @state inspector: bool = false

    fn view(self): ui.View<Docs> {
        return App(menus: [
            MenuItem("File") {
                MenuItem("New", on_click: (mut me) => me.open.push("untitled"), shortcut: "cmd-n")
            },
        ]) {
            for name in self.open {
                const closing = name.copy()
                Window(name, key: name, on_close: (mut me) => me.open.retain((o) => o != closing)) {
                    Button("Inspector", on_click: (mut me) => me.inspector = true)
                }
            }
            if self.inspector {
                Inspector(on_close: (mut me) => me.inspector = false)
            }
        }
    }
}
```

A program that lives in the menu bar keeps a window that is never put on the screen, for what
a window holds: its status item, its hotkey, its streams. `Window(shown: false)` is one. It
has no place among the windows the system or a window manager lists, takes no keys, keeps no
frame, and its `on_active` is never given true:

```uni
App(stays_open: true) {
    Window("Host", key: "host", shown: false, global_keys: self.keys(), status_items: [self.item()]) {
        Stream(key: "events", run: (out) => pump(out), each: (mut me, n: Note) => me.got(n))
    }
    if self.chat_open {
        Window("Chat", key: "chat", on_close: (mut me) => me.chat_open = false) { /* ... */ }
    }
}
```

A window can float over every program's, as a launcher's panel or a note pinned to the screen
does: `Window(floating: true)` is above their windows, on every Space and over an app in full
screen. It takes the keys without bringing the program to the front, so the app the person was
in stays in front (and stays the one the menu bar is for), and the program's other windows stay
behind. A program that types in the app in front while its floating window has the keys sends them
to that app alone (`input`'s `to:`). While a floating window's `focused` is true it takes the
keys whenever they went elsewhere (its program clicked in that app, say), without activating
its program or being put away; the program sets `focused` back to false once `on_active`
says it has them, so a click elsewhere leaves them there. A floating window clicked over another app takes the keys as a click
on any window would. Put away and opened again, it comes back where its `key` kept it:

```uni
if self.note_open {
    Window("Note", key: "note", width: 360, height: 240, floating: true, focused: !self.working, on_key: [Key("escape", (mut me) => me.note_open = false)]) {
        TextArea(self.note, on_change: (mut me, t) => me.note = t, label: "Note", autofocus: true)
    }
}
```

A window with a `key` comes back where it was last. When that place is no longer on any
screen (less than a strip 120 points wide and 40 tall of it: a window manager had parked it
past a corner, or its screen was unplugged), it comes back on the nearest screen instead, no
larger than that screen; `ui.kept_on_screen(frame, screens)` is that rule.

- **Keys.** `Window(key:)` names a window among the program's. It keeps its identity by its
  key as the windows around it come and go (its elements are named after it,
  `root/v/w:notes.txt/...`), and when a window opens again with a key one had, it opens where
  that one was, at its size. Two windows in the view with the same key are one: the first.
  A window without a key is known by its place in the view.
- **The front.** A window comes to the front when it opens, and when its `focused` becomes
  true; a window that is in the view already does not open again, so a program that asks for
  one that is open (a Preferences item chosen twice) brings it forward with `focused`. The
  window in front is the active one ([`on_active`](#windows)), the one keys and menus go to;
  the others are told they are not.
- **Closing.** The person closes a window with its close button (or Cmd-W): its `on_close`
  handler runs, and it closes. It stays closed while it is still in the view, and opens again
  once it has left it and come back, so a program that gives no `on_close` can still open it
  again. Closing the window at the top of the view ends `ui.run`, whatever other windows are
  open, as closing the one window always has. An `App` ends when no window is open, unless
  `App(stays_open: true)`, as a Mac application stays open with its menu bar: `App(menus:)`
  are the menus of the menu bar while no window gives its own, and of a window that gives
  none.
- **Headless.** `ui.run` with `UNI_UI_DUMP` prints each window's layout or scene, in the
  order they opened, under a line naming it (`-- window "tools"`) when there are several;
  `UNI_UI_RENDER` draws the window in front.
- **Tests.** What a test does, it does in the window in front. `Tester.windows()` names the
  windows open, in the order they opened, by key or else title; `window()` is the one in
  front; `use_window(name)` brings one to the front, as a click on it would;
  `close_window(name)` closes one (the one in front, without a name) as the person does;
  `has_ended()` is whether `ui.run` would have returned. `move_window(x, y)` and `window_frame()`
  place the window in front on the screen and read where it is.

On macOS each of the program's windows is a window of AppKit's, shown while it is open: one
that opens comes to the front with the keys, and one that asks with `focused` comes to the
front while the one in front before it is still open (not when that one closed, so a window
the program put away stays away). A click on a window brings it to the front of the
program's, as `use_window` does; the person closing one runs its `on_close`. The menu bar is
the menus of the window in front. A window with a key is kept where it was put across runs
(`NSWindow`'s frame autosave); one without opens below and to the right of one already open.

## The system's services

A window also says what the program shows of itself outside it: the badge on its icon in the
Dock and its items in the Dock's menu, items of its own at the right of the menu bar, and the
notifications it posts. It is told what the user clicks there, and what the system asks it to
open. Like the menu bar, these are what the view gives, built again with it.

```uni
Window("Mail", dock_badge: if self.unread > 0 { "{self.unread}" } else { "" }, dock_menu: [
    MenuItem("New Message", on_click: (mut me) => me.compose()),
], status_items: [
    StatusItem("{self.unread}", icon: MessageSquare) {
        MenuItem("Mark All Read", on_click: (mut me) => me.unread = 0)
        Divider()
        MenuItem("Pause Syncing", on_click: (mut me) => me.syncing = false, checked: !self.syncing)
    },
], on_notification_click: (mut me, id: String) => me.show(id), on_open_urls: (mut me, urls: List<String>) => me.open(urls)) {
    for m in self.arrived {
        Notification(key: m.id, title: m.from, body: m.subject)
    }
    // ...
}
```

- **`dock_badge`** is the text on the program's icon in the Dock, a count or a word; none
  when it is empty.
- **`dock_menu`** is the program's items in the menu the Dock shows for it, above the
  system's own (Options, Show All Windows, Hide, Quit): `MenuItem`s, `Divider()`s and
  submenus, as in the menu bar.
- **`status_items`** are `StatusItem`s at the right of the menu bar, each with a `title`, an
  `icon` (drawn in the menu bar's colour, light or dark) or both, and a `label` for a screen
  reader. With children it opens them as its menu when clicked; without, a click runs its
  `on_click`. They stay where they are while the view changes them.
- **`Notification(key:, title:, body:, subtitle:, sound:)`** posts a notification when it first
  appears with its key, as an effect starts its task: staying in the view does nothing more,
  and leaving it does not take the notification back. The key is its identity: posting
  another with the same key replaces it in the notification centre, and a click on it gives
  `on_notification_click` the key, as a `String`. The first one asks the user whether the
  program may post them; until they answer, those posted wait, and if they say no, they are
  dropped.
- **`global_keys`** are `Key`s that run while another program is in front, and while the
  window is hidden or minimized: `Key("cmd-shift-space", (mut me) => me.listen())` for a
  launcher or a dictation tool. Each is one chord, a key with modifiers (letters, digits,
  punctuation, `space`, `enter`, `tab`, `escape`, `backspace`, `delete`, the arrows, `home`,
  `end`, `pageup`, `pagedown`, `f1` to `f12`), held for the program while it is in the view.
  A key another program or the system holds already is not taken from it: the program says so
  on standard error, and its other keys are held.
- **`on_open_urls`** is given what the system asks the program to open: files opened with it
  in the Finder or dropped on its icon in the Dock, as their paths, and links of the URL
  schemes it registers, as written (`notes://open/42`), also when they are what started it.
  The arguments it was started with from a terminal are its own, in `os.args()`, and do not
  come here. What files and links reach a program is said by its bundle's `Info.plist`:
  `[app.macos] url_schemes` and `document_types` in `uni.toml` ([Building and
  shipping](../guide/building.md#macos-apps)).

On macOS the badge is the Dock tile's `badgeLabel`, the Dock's items come from the
application delegate's `applicationDockMenu:`, a status item is an `NSStatusItem` (its icon a
template image drawn from the Lucide icon), the files and links come to
`application:openURLs:`, and notifications go through `UNUserNotificationCenter`, whose
framework is loaded when the first is posted. Only an application, built with `uni build
--app` and signed, can post notifications: a program run on its own (`uni run`) says so on
standard error the first time, and goes on without them. While the program is in front its
notifications show as they do when it is not, as banners. All of it goes when `ui.run`
returns. Where `ui.run` has no window, none of it is shown. A global key is a Carbon hot key
(`RegisterEventHotKey`), which needs no permission from the user, unlike a monitor of every key
typed: the system takes the key while it is held, so the program in front does not see it.
On other systems global keys are not held yet.

Tests read and use them as the system would show them: `Tester.dock_badge()`,
`dock_menu()` and `choose_dock_menu("New Message")`; `status_items()`, as text with each
item's title, icon and label and its menu under it, and `choose_status_item("3 > Mark All
Read")`, which clicks one named by its title (or label) or chooses in its menu; the
notifications posted, `notifications()`, as `"m-12": title "Ada", body "Lunch?"`, and
`click_notification("m-12")`; `open_urls(urls)`; and `global_keys()`, the chords held a line
each, and `press_global_key("cmd-shift-space")`, which runs its handler as the system does.

## Controls

Buttons are drawn as Vitre's are: `Primary` filled with the theme's primary colour, `Secondary`
filled with the surface colour and bordered, `Outline` bordered, `Ghost` bare until hovered,
`Danger` filled red; `Small`, `Medium` and `Large` are 26, 32 and 40 high with Vitre's padding, and a
disabled control is drawn at half strength and takes no input. Checkboxes, switches and radios
toggle on a click or on Space; a slider moves by a hundredth of its range, or by its `step`,
for each arrow key, by ten of those for Page Up and Down, and to its ends for Home and End. A
`Select` and a `MenuButton` open their menu on a click, on Enter, Space or Down.
A `MenuButton` clicked while a text field, an editor or a terminal has the focus leaves it there,
as on macOS: what is typed once the menu closes goes on where it was.

## Focus and keys

- **Tab order** is the order of the view: Tab and Shift-Tab move through the controls that take
  the focus (buttons, fields, checkboxes, switches, radios, sliders, selects, pressable rows),
  going round at the ends, and scroll the one focused into view. While a popover or a dialog is
  open, Tab stays inside it. `autofocus` takes the focus when the element appears, and
  `focused: true` when the value becomes true.
- **A focus group.** `.focus_group()` on a view makes the controls inside it one stop: Tab
  comes to the one that is selected or on (the first, where none is, or the one the focus
  last left when it comes back from inside), Left and Up move to the control before, Right
  and Down to the one after, staying at the ends, Home and End go to the first and last, and
  Tab goes on to what follows the view. It is for a segmented control, a row of tabs, a
  toolbar, and the row of small buttons under each item of a list, which would otherwise each
  be a stop.
- **No focus.** `.focus_disabled(self.listing)` on a view keeps the focus out of it while the value is true: a text field
  in it that has the focus gives it up, and on a phone the keyboard goes. It is for a page behind a
  drawer or a sheet that the program draws itself; a `Dialog` holds the focus already.
- **The focus ring** is drawn outside the focused control, 2 wide in the theme's `ring`
  colour and a point clear of the control, so that it shows around one filled with that
  colour (a switch that is on); only when the keyboard moved the focus: a click focuses
  without one, as on the platforms. A text field shows its focus by its border instead. A
  scroll view does not cut the ring of a control at its edge (a row as wide as its list has
  its ring whole), and Tab scrolls a control into view with room for its ring. A dialog gives
  the focus to its first control and shows the ring there when a key opened it; when it
  closes, the focus goes back to the control that had it, if that is still in the view.
- **The keymap.** `Window(keymap: ...)` binds keys to named actions, in Vitre's and Zed's form:
  `ui.keymap_from_json(source)` reads `[{"context": "Palette", "bindings": {"up":
  "menu::SelectPrevious"}}]`, or `ui.Keymap {}.bind("cmd-k", "palette::Toggle")` builds one in
  code. A binding with a `context` applies while the focus is inside a view of that
  `key_context:` (Column, Row, Stack, Window, Popover and Dialog take one); the innermost
  context's binding wins, then those bound everywhere. A binding may be a sequence, `"cmd-k
  cmd-s"`: after its first key, the next key within a second finishes it, and anything else
  lets the first key do what it does alone.
- **Actions.** `.on_action(name, handler)` handles an action while the focus is inside the
  view; the handler nearest the focus runs. `Tester.dispatch(name)` asks for an action as a
  screen reader or a menu bar would.
- **Typed characters** go into a field or an editor, but one that a key context around it
  binds, which runs its binding ([Editors](#editors), Modes).
- **Where a key goes:** the open menus first, then the `on_key` bindings from the focus out,
  then the keymap, then what the focused control does with keys of its own (a field edits, a
  button presses, a slider moves), then Tab, scrolling keys, and Escape dismissing the topmost
  popover or dialog.

## Layers

Popovers, menus, dialogs and tooltips are layers: laid out on their own, over the window, and
hit-tested before what is under them. Each is a glass surface, the theme's `popover` colour
over what it blurs, with a shadow, and Tab, Escape and clicks outside behave as on the
platforms.

- **`Popover`** is placed `top` from the window's top and centred (`placement: Top`), in the
  middle (`Center`), or below, above or beside the element it is written in (`Below`, `Above`,
  `End`), or the element of the same component whose `key` it names with `anchor:` (by an
  editor, with `at_caret: true`, its caret, [above](#editors)), kept
  inside the window and no taller than it: a scroll view inside scrolls what does not fit. A
  click outside it, or Escape, calls `on_dismiss`; the click goes no further.
- **Menus** open below their `MenuButton` or `Select`, beside the item of a submenu, and at the
  pointer for a `.context_menu`. The pointer highlights an item and opens its submenu; Up and
  Down move the highlight, going round and skipping disabled items, Right opens a submenu and
  Left closes it, Enter or Space chooses, Escape closes the innermost menu, and a click outside
  or Tab closes them all; the click goes on to what it was on (a field takes the caret), and
  the window going to the back closes them too. An item shows a check (`checked:`), an icon, its
  `shortcut` and, for a submenu, a chevron.
- **`Dialog`** is modal: a scrim dims the window and nothing behind takes input. Its first
  control takes the focus when it opens, Tab stays inside it, and the focus goes back where it
  was when it closes. Escape or a click on the scrim calls `on_dismiss`, unless it is not
  `dismissable`.
- **Tooltips** (`.tooltip(text)`) appear after the pointer has rested on a view for 500 ms,
  centred below it (above where there is no room), and go when the pointer leaves, a key is
  pressed or a button pressed; for 300 ms after one goes, the next appears at once. They are
  not shown while a popover or a dialog is open. `.tooltip(text, content: view)` shows a view
  instead, on a popover's surface (a name with its shortcut, a preview), at most 280 wide;
  the text is what assistive technology reads. Its content is built with the view, and laid
  out and drawn only while it shows.

## Scrolling and lists

A `Scroll`, and a `ListView`, scroll when their content is taller than their box, with a thin
thumb at the right while they do. One without a `height` or `grow` is as tall as its content,
and shrinks where there is not room for it (in a popover or dialog no taller than the
window, too). The wheel scrolls the view under the pointer, stopping at
the ends; a fling (`Tester.fling(velocity)`) keeps moving as the clock advances, slowing as
iOS's does (exponential decay, 325 ms); Page Up and Down, Home and End, and the arrows scroll
the view under the pointer or around the focus. Tab scrolls the control it focuses into view.
What comes under a pointer that stays where it is is hovered, and a tooltip shown goes.

- **What is out of view** in a scroll view or a list is not painted: neither its elements nor
  the lines of a long text that don't show (a shadow or a focus ring that reaches into view is).
  A `Scroll` still builds and lays out all it holds, which a `ListView` doesn't.
- **Uniform rows**: `ListView(count:, row_height:, row:)` builds only the rows in view, from
  their offset, which places them by multiplying: a million rows cost what the 20 on screen do
  (0.10 ms a frame scrolling either, `bench/ui/trace/scroll.uni` with `ROWS=1000000`).
- **Rows of their own heights**: with `estimated_height:`, each row is measured as it is built
  and estimated until then, and the list's height and offsets follow as rows are measured. The
  heights are kept summed (a Fenwick tree), so a row's top, the row at the offset and a newly
  measured height each take a few steps whatever the count: a chat of a million messages
  scrolls as one of ten thousand does (0.15 ms a frame). With `row_key:` the list reads each
  row's key when it is built again, to keep each measured height with its row.
- **Anchoring**: `row_key:` gives each row an identity (an id, not its index), its own: two rows,
  or two views beside each other, of one key are told apart by their order, which a program is told
  of once on standard error. When rows are
  added or removed above, the row at the top of the view keeps its place on screen, as a chat
  that loads older messages must. The row is looked for where it was first, and among all the
  keys only when it moved. `anchor: Bottom` keeps the list at its end while it is
  there, following new rows, and leaves it where it is once scrolled up. With `glides: true`
  what is added at its end moves the rows up on a spring rather than at once: nothing is built
  or laid out for its frames, and a scroll takes hold of it from where it is seen. A list just
  opened, or made wider or narrower, is in its place at once.
- **Scrolling up to rows not yet measured.** A row scrolled to from below is as tall as the
  estimate until it is built. When it comes out taller or shorter, its foot stays where it is,
  and the rows in view with it, so they move by the scroll alone however far the estimate is
  from the rows. A row measured before that changes height (a message that grows) keeps its
  top instead. A list made wider or narrower counts the rows out of view as not measured: their
  text wraps anew.
- **Rows that move.** A row's `.transition` is for a row that is new, or gone: a row scrolled
  out of view does not leave, and one scrolled back does not enter again. What is `.animated`
  in a row moves with the list as it scrolls, at once.
- **Scrolling to a row.** `scroll_to: row` brings a row into view, as a palette does its
  selection: when the list appears with it and when it becomes another row, not at every build,
  so the wheel is free after. `scroll_align:` says where the row goes: `Nearest`, the least that
  shows it, `Top`, `Center` or `Bottom`. Another `scroll_turn:` brings the same row back, for a
  button that goes to the newest message each time it is pressed. Rows of their own heights are
  measured on the way, and the row ends where it was asked for. In a list without `row_key:`, where
  a row is only its place, the row is brought back when the number of rows changes.
- **What shows.** `on_visible: (mut me, v) => ...` is given a `ui.VisibleRows` after layout: the
  `first` and `last` rows in view, their `count`, and whether the list is `at_start` and `at_end`.
  It is called when any of these change: for a button back to the end, for loading older messages
  at the start, or for marking what was read.
- **Filling the room there is.** `grow: 1` takes the height left, and `height: 0, grow: 1` counts
  nothing of its own first, as in a `Column`; either way the rows that fit are built.
- **Scroll bars.** The thumb can be dragged, and a press on the bar above or below it scrolls a
  page. Bars show as a platform's do (`ui.ScrollBars`): `Always` while a view can scroll, as
  macOS shows them with a mouse, or `WhenScrolling`, shown while the view scrolls, while the
  pointer is over the bar or the thumb is held, and fading 800 ms after it stops, as macOS
  shows them with a trackpad and iOS always does. A window on macOS follows the system's
  setting (`NSScroller.preferredScrollerStyle`); tests choose with
  `Tester.set_scroll_bars(bars)`, `Always` otherwise.

## Hover

`.shown_on_hover()` is for what would be clutter under every message or row: its buttons. The
view is drawn while the pointer is over the view it is in, or, when it is deeper, over the nearest
one around it with `.hover_group()`:

```uni
Column() {
    Text(message.text)
    Row(gap: 4) {
        Button("Copy", on_click: (mut me) => me.copy(i), size: Small)
        Button("Reply", on_click: (mut me) => me.reply(i), size: Small)
    }.shown_on_hover()
}
```

It keeps its room, so nothing moves as it shows, and going from row to row builds no view. It
shows too while the keys have moved the focus into it, while a menu or a popover of its own is
open, and always where there are only fingers; Tab and a screen reader find it either way.

`.on_hover((mut me, over) => ...)` is for the rest: it tells the program when the pointer comes
over a view, what is inside it included, and when it leaves, also when it is the view that moves,
in a list that scrolls. Under a dialog, or a popover in front, nothing is hovered. A view that
leaves the window while the pointer is over it is not told (`compiler/tests/programs/ui_hover.uni`).

## Touch and gestures

Fingers on a screen work as the pointer does, and more. A **tap** is a click, so every control
that clicks works by touch, and two quick taps in the same place are a double click (in a
text field, a word). A finger shows what it presses while it is down, and leaves nothing
hovered when it is lifted; no tooltips show for one.

A finger that moves more than a little (10 pixels) stops being a tap. It **scrolls** the
scroll view, list, editor or terminal under where it went down, following the finger, and
lifted while still moving the view carries on as a fling does. A finger put down on a view
that is still moving stops it, and taps nothing. A finger that goes down on a slider moves
its thumb as the pointer does.

A finger **held still** for half a second presses long: the innermost view under it with
`.on_long_press(handler)` runs its handler; or else the context menu of the view there opens
(as a right click opens it); or else in text it takes hold of the caret or selects the word
([below](#text-under-a-finger)). After a long press, the finger taps nothing when lifted; a
long press on a view with none of these still taps.

A button pressed while a field is being written in leaves the keyboard there, as on a phone it
does; a tap on something that is no control ends the writing.

Gestures are handlers on any view:

- **`.on_pan((mut s, p) => ...)`** is given a `ui.Pan` as a finger, or the pointer pressed,
  moves over the view: `phase` (`Began` once it has moved a little, then `Changed`, `Ended`,
  or `Cancelled` when the system took the touch away), `x` and `y` in the window, `dx` and
  `dy` since it was pressed, and `vx` and `vy`, its speed in pixels a second over the last
  tenth of a second. A pan does not click what it started on. The innermost of the pannable
  view and the scroll view under the finger takes it: a card that can be dragged inside a
  list pans, a list inside a pannable sheet scrolls.
- **`.on_pinch((mut s, p) => ...)`** is given a `ui.Pinch` as two fingers pinch or turn over
  the view, or a trackpad does on macOS: `phase`, `x` and `y` between the fingers, `scale`
  (2 is twice as far apart as they began) and `rotation` in radians, clockwise. A second
  finger over a view with `.on_pinch` stops what the first was doing: a pan is cancelled.
- **`.on_wheel((mut s, w) => ...)`** is given a `ui.Wheel` as the wheel turns over the view, or
  two fingers scroll a trackpad over it: `dx` and `dy`, how far to scroll (right and down when
  positive), `x` and `y` in the window, `view`, where the view is in it, and `command`, whether
  Command is held, when a wheel zooms by custom. It is for a view that moves its own content, as
  a map or a board does. What scrolls inside it, and has more than it shows, takes the wheel
  first. A `ui.Pinch` has `view` too, so that a zoom can keep the point between the fingers still.
- **`.on_long_press(handler)`**, above.
- **`.on_swipe(toward, handler, icon:, color:, moves:, mark:)`** runs its handler when the view is
  swiped `Right` or `Left`: two fingers across a trackpad on macOS, or one across a screen,
  lifted once they have gone 64 points, or flicked. Once for each way:

  ```uni,ignore
  Row { ... }
      .on_swipe(Right, (mut me) => me.reply(i), icon: Undo)
      .on_swipe(Left, (mut me) => me.archive(i), icon: Folder, color: Warning)
  ```

  The view follows the fingers, `icon` in a circle in the room it leaves, which takes `color`
  once lifting them would run the handler (a Force Touch trackpad gives the fingers a tap
  there), and springs back. Brought back before they lift, or taken away by the system, it
  runs nothing. With `moves: false` the view stays and the icon comes in from its edge (with
  `mark: Below`, under its edge, for a bar whose ends hold its own buttons); with
  no `icon` the view goes as far as the fingers do, as a panel pushed off its edge does, and
  one with a `.transition` that the handler takes out of the view leaves from there.

  A gesture is a swipe or a scroll for as long as it lasts: one that starts up or down never
  swipes, and a swipe scrolls nothing. The innermost view that takes a swipe that way has it,
  a `Row(scroll: true)` with further to go before it. The pointer does not swipe: dragging
  still selects text. Following the fingers builds and lays out nothing. Under Reduce Motion
  the view still follows them, and is back at once. A swipe can't be seen until it is made,
  so what it does needs a button, a menu item or a key as well.

### Text under a finger

Fingers select and edit text as the phone's own apps have it, in a `TextField`, a `TextArea` and
text with `.selectable()`:

- Two quick taps select a word, three a paragraph. What is selected has a **handle** at each end,
  which a finger takes hold of from up to 22 points away; the end goes with the finger, in
  selectable text on into the texts after or before it, and the scroll view scrolls when it is
  held past its edge.
- Held still in a field, a finger takes the **caret** along. In selectable text it selects the word
  under it, and the end goes with the finger.
- The **edit menu** (`Cut`, `Copy`, `Paste`, `Select`, `SelectAll`: those that the text can do)
  comes as the finger lets go, after the taps, or with a tap on the caret or on what is selected,
  and goes with the next touch or what is typed.

The handles are drawn with the window, in the theme's `accent`. The menu is the system's
(`UIEditMenuInteraction`), and so is the loupe over the finger, from iOS 17 on. A test reads them
with `Tester.handles()` and `Tester.edit_menu()`, and chooses with `Tester.choose_edit(Paste)`.

### The safe area and the keyboard

Where the system covers a window's edges (a notch or the Dynamic Island, the home indicator,
the on-screen keyboard), the window's safe area (`ui.Insets`: `top`, `left`, `bottom`,
`right`) says how far. A `Window` keeps its children inside it: its padding grows by the
insets, so a column that fills the window stops above the home indicator, and above the
keyboard while it shows, and the focused field is scrolled into what is left. With
`Window(safe_area: false)` the children reach the window's edges (a photo, a map), and a view
inside pads itself by the insets with `.safe_area_padding()`. On a Mac the safe area is
empty.

## Motion

`.animated(curve: Spring)` makes changes to a view's frame, opacity and background move from
what they were to what the new layout says, on a spring (`Spring`, `Smooth`, `Snappy`), its
size being the new measured size. The opacity is the view's `opacity:`, and the background its
`background:` (a colour that comes or goes fades in or out in its own colour) or, for a
`Pressable`, the fill it has while `selected`: a segmented control's chosen segment fades
from one to the next when its segments are `.animated`. `.transition(kind)` brings a view in when it appears and
takes it out when it is gone, the view leaving drawn where it was, taking no input, until the
transition ends. One that comes back before then turns round from where it is. A box with a
background or a border that grows under `.animated` cuts what it holds to its size so far, so
that its new content does not lie over what is beside it. A view leaving a scroll view or list is drawn inside it, cut at its edges as
its content is and moving as it scrolls; when a view and views inside it leave together, the
outermost one's transition is the one played. A spring stops when what is left of its move is under a third of a point and slow, so the
window is drawn for about as long as something is seen to move, and no longer. Springs are stepped by the window's clock: `Tester.advance(ms)` moves it,
`settle()` runs it until nothing moves (a `Spinner`, which turns for as long as it is shown, is
not waited for), and `is_animating()` says whether something does, spinners included, so
animation snapshots are the same each run. A frame in which only springs moved, or a view that
is leaving, is painted and nothing else: nothing is built or laid out for it, however much the
window holds, and what is clicked, focused or hung on a moving view is where it was laid out. A
frame that comes late moves everything as far as it is late, and lays the window out once. Under Reduce Motion (`Tester.set_reduce_motion`,
the platform's setting later) everything arrives at once.

`.arriving()` is for text that comes in pieces, as a model's reply does: the words added to the
end of a `Text` or a `RichText`, or of those inside the view (a whole `markdown.Markdown`), fade
in one after another over 0.22 s each. A piece's words are spread over the time until the next
piece is likely to come, 0.42 s at most, so that text sent in lumps reads as evenly as text
sent a word at a time. All of it is there to be laid out, selected, found and read aloud from
the start, and the fading is only painted. A text on screen at the window's first frame, or
scrolled to, is whole, and under Reduce Motion words are whole as they come. In a scene
(`Tester.scene()`) a word coming in is a `text` of its own, in its ink so far.

```uni
ListView(self.messages.len, row: (me, i) => me.message(i), estimated_height: 80, anchor: Bottom, glides: true, grow: 1)

fn message(self, i: i64): ui.View<Chat> {
    return Text(self.messages[i], wrap: true).arriving()
}
```

Curves and ways in and out of the program's own:

- **Curves.** `Springy(ms, bounce)` is a spring that feels `ms` long and overshoots by `bounce`,
  from 0 (not at all) to near 1. `EaseOut(ms)`, `EaseInOut(ms)` and `Linear(ms)` take exactly that
  long. A spring sent somewhere else on its way carries its speed over, so it suits what follows
  a person's hand; a timed curve starts again from where it is.
- **Ways in and out.** `Offset(x, y)` comes from that many points off its place, `Grow(scale)` from
  that share of its size, and `Instant` is there, or gone, at once. `.transition(Rise, leave: Fade)`
  leaves another way than it enters, and `curve:` moves the transition on a curve of its own.
- **One after another.** `delay:` has a view enter, or a change of an `.animated` one start, that
  many milliseconds late; `delay: 30 * i as f64` brings rows in one after another.

```uni
for i, r in self.results {
    Text(r.name, key: r.id).transition(Offset(0, 12), leave: Fade, curve: EaseOut(180), delay: 30 * i as f64)
}
```

What turns for as long as it is shown is drawn on the window's clock, and costs a paint a
frame and nothing else: no view is built and nothing laid out for it. A `Spinner` is one. A
program's own is a `Canvas(animated: true)`, whose `paint` reads the clock in milliseconds
from `Painter.time` and draws what shows at that moment; no timer of the program's, and no
state, drives it. Scrolled out of view, neither asks for frames until it is scrolled back. Under Reduce Motion it is not painted on the clock and `Painter.moving` is
false, so `paint` draws it still; a window that cannot be seen is not painted at all.

```uni
Canvas("Working", width: 34, height: 10, animated: true, paint: (mut p) => {
    for i in 0..3 {
        const lit = p.moving && ((p.time / 300) as i64) % 3 == i
        p.circle(5 + 12.0 * i as f64, 5, 3, if lit { Accent } else { Muted })
    }
})
```

The whole window is still painted for each such frame, and drawn by the GPU: only what is
built and laid out is spared. `Tester.layouts()` counts the layouts, for a test that a frame
cost none.

A dialog, a popover, a menu and a tooltip given no `.transition` have a short one of their
own on a screen: they fade in over about 180 ms (nine tenths there at 80), a dialog rising 8
points as it does, and out over about 130, quicker than they came; one given a `.transition`
keeps it. A layer takes keys and clicks from the moment it opens, and none while it leaves.
In a test the layers are whole the moment they open and gone the moment they close, so that
a scene taken after a click shows them, unless the test asks with
`Tester.set_layer_motion(true)`.

## Effects and streams

- **`Effect(key:, run:, then:)`** starts `run`'s task when the element first appears with that
  `key`, on the main thread, and gives its result to `then` as a handler. A new key cancels
  the old task and starts another; the element leaving the view cancels it. A task's `defer`
  runs when it is cancelled. An effect is known by its key and where in the program it is
  written, not by its place among its siblings: elements before it come and go without starting
  it again, and it comes and goes without the elements after it losing their state. Two of one
  key from the same line, as a loop may give, are told apart by their order.
- **`Stream(key:, run:, each:)`** gives its task a `ui.Outlet<T>`; each value the task sends
  with `out.send(value)` reaches `each`, in order, values sent together applied together before
  the view is built again. The stream ends when the task does, and is cancelled when the
  element leaves. `each` usually names the type: `each: (mut me, line: String) => ...`.
- **Tasks run** on the event loop of the main thread, taking turns at each `await`: `ui.run`
  runs them to the end before it returns; a test runs them all (`run_effects`), lets each take
  one turn (`step_effects`), or gives an effect the result its task would give
  (`finish_effect(key, value)`, the value of the task's result type: `const commands:
  List<Command> = [...]`, not an array literal).
- **What generic channels would change** (proposal section 5.2, item 2): the outlet is a queue
  the framework drains, because generic code cannot make a `Channel<T>` yet. With channels of a
  type parameter, `run` would take a `Channel<T>` the task could also close or pass on, and a
  stream could be fed from another thread; the elements' signatures would otherwise stay.

## File dialogs and dragging

A file dialog is an element, as an effect is, because what shows it is the window and a
program reaches the window through its view: `OpenFileDialog` and `SaveFileDialog` ask the
platform when they first appear with their `key`, and give the answer to `then` as a handler.
Another key asks again; the element leaving the view closes the dialog, and `then` is not run.
One dialog shows at a time, the first to appear, and the next when it closes.

```uni
if self.importing {
    OpenFileDialog(key: "import", then: (mut me, paths) => {
        me.importing = false
        me.add(paths)
    }, types: ["public.image"], multiple: true, message: "Pictures to add")
}
```

- **`OpenFileDialog`** gives `then` the paths chosen, none when it was cancelled. `types` are
  the kinds of file that can be chosen, any when empty: uniform type identifiers, a name with a
  dot inside (`"public.image"` takes every kind of picture, `"com.adobe.pdf"`), or extensions
  (`"png"`, `".png"`), which are turned into the system's types: `ui.uniform_type("jpg")` is
  `"public.jpeg"`, from a table of common extensions, and macOS asks the system for those it
  lacks. `multiple` lets more than one be chosen; `folders` chooses folders instead of files.
- **`SaveFileDialog`** gives `then` the path chosen, or `None`. `name` is the file's name to
  start with, `types` the kinds of file it may be, as `OpenFileDialog`'s; the first one's
  extension is added to a name without one. The dialog asks before a file there is replaced;
  the program writes the file.
- Both take `folder`, where the dialog opens, `message`, shown at its top, and `button`, its
  button's title.
- **`.on_drop(handler)`** takes what is dragged onto a view, from another program or out of an
  element with `.drag_source`: a `ui.Dropped`, in the forms it came in, named as the
  clipboard's are: the `paths` of files, or else `text`; a `url` that is not a file's, as a
  browser's address bar drags; and a picture as the bytes of a PNG file (`png`, which
  `picture()` decodes), as an image dragged from a browser or Preview carries. `forms()` names
  those it holds (`"text, url"`). While something is dragged over the window, the innermost view
  with `.on_drop` under the pointer is tinted and ringed as the focus is, and takes the drop;
  elsewhere the drag is refused. A disabled view takes none.
- **`.drag_source(files:, text:, url:, picture:)`** lets a view be dragged out of the window,
  offering what it is given: pressing it and moving the pointer four points starts the drag (a
  shorter move is a click, and the press clicks nothing once it drags), and each program takes
  the form it can use: Finder the files, an editor the text, a browser the link, a picture
  editor the picture. Dropped on an element of the window with `.on_drop`, it is given as a
  `Dropped` (the picture as PNG). Not from inside a text field, an editor, a terminal or a
  slider, nor in selectable text, where dragging selects or slides; a `.drags_window()` strip
  does not move the window from it. Of a source and a view with `.on_pan`, the innermost takes
  the press: a source inside a pannable view drags, a pannable view inside a source pans.
- **`.on_drag_end(handler)`** is given whether what the drag offered was taken: false when it
  was dropped where nothing takes it, or cancelled.

```uni
Text(file.name)
    .drag_source(files: [file.path])
    .on_drag_end((mut me, taken) => me.status = if taken { "Copied" } else { "" })
```

On macOS a dialog is an `NSOpenPanel` or `NSSavePanel` shown as a sheet on the window, its
types given as `allowedContentTypes` (`UTType`s, of their identifiers or else of the
extensions). The window's view is a dragging destination for file URLs, plain text, URLs, PNG
and TIFF (made PNG), and the source of drags out of elements: an `NSDraggingSession` with an
item for each file, shown as its icon, and one for the text, the link and the picture together
(the picture as PNG and TIFF), shown as the picture or as its kind's icon; it may copy. Where
`ui.run` has no window ([above](#how-it-runs)), a file dialog is cancelled. A test answers the
dialog showing (`file_dialog()`, `file_dialog_types()`, `choose_files(paths)`,
`cancel_file_dialog()`, or `finish_effect(key, paths)`), drags over and drops on elements
(`drag_over(...)`, `drop_on(dropped, ...)`), and drags out of them (`drag_out(..., taken:)`,
or `press_at`, `move_pointer` and `release_at`, with `drag_offer()` saying what a drag in
progress offers).

## The clipboard

A program reaches the clipboard as it reaches a file dialog, through elements that do their
work when they first appear with their `key`; another key does it again. What the clipboard
holds is a `ui.ClipContent`, in up to five forms, which a copy usually gives several of (HTML
and the text it shows):

| Field | What it is |
|---|---|
| `text: String?` | Plain text |
| `html: String?` | Rich text, as an HTML fragment |
| `url: String?` | A link |
| `png: List<u8>?` | A picture, as the bytes of a PNG file (`ui.picture_png`, `image.decode_png`, `image.encode_png`) |
| `paths: List<String>` | Files |

```uni
if self.copied > 0 {
    CopyToClipboard(key: "copy {self.copied}", content: ui.ClipContent {
        text: self.note.text, html: self.note.html(),
    })
}
if self.pasting > 0 {
    PasteFromClipboard(key: "paste {self.pasting}", then: (mut me, own c: ui.ClipContent) => {
        me.insert(c)
    })
}
```

- **`CopyToClipboard(key:, content:)`** puts `content` on the window's clipboard in all its
  forms, in place of what it held.
- **`PasteFromClipboard(key:, then:)`** gives `then` what the clipboard holds, as an effect
  gives its result; `is_empty()` when it holds nothing, and `forms()` names the forms it is in.
- Each is known as an effect is, by its key. A `CopyToClipboard` has no function to tell where
  it is written, so two in one place in the view take keys of their own (`"copy 1"`, `"copy 2"`).

On macOS the clipboard is `NSPasteboard`'s general pasteboard: text is
`public.utf8-plain-text`, HTML `public.html`, a link `public.url`, a picture `public.png`
(and is read from `public.tiff`, which most macOS programs copy, as PNG), and files are file
URLs. A test reads and sets the clipboard's forms (`clipboard_content()`,
`set_clipboard_content(content)`), and runs the effects (`run_effects()`) to give a paste its
result.

## Native views

A native view is a platform's own view placed in the window, over what the scene draws where
its element is laid out: a web page, a video, or a view the program makes itself.

```uni
Column(gap: 8) {
    Text(self.title, style: Heading)
    WebView(self.url, label: "Help", grow: 1,
        on_load: (mut me, title) => me.title = title,
        on_navigate: (mut me, url) => me.url = url)
    VideoView("file:///Users/me/Movies/intro.mp4", label: "Intro", playing: self.playing, muted: true, height: 180)
}
```

- **`WebView(url, ...)`** goes to `url` when it appears, and again when it is given another URL
  than it was given before that is not the page it shows. `on_navigate` is given the URL of
  each page it goes to by itself (a link followed, a redirect, the page's script), and
  `on_load` the title of a page that finished loading. A program that keeps the URL it is
  given in its state (as above) follows it without sending it back to where it was; one that
  does not keeps giving the same URL, which is no change either. `scripts` run in each page it
  loads, before the page's own; a page sends the program a message with `uni.post(value)`, a
  string or anything `JSON.stringify` writes, and `on_message` is given its text.
  `on_history` is given a `ui.WebHistory` (`can_go_back`, `can_go_forward`) each time where it
  stands in its history changes. A new list of `scripts` is an update, and pages loaded from
  then on run it.
- **`VideoView(url, ...)`** plays a video (a file's URL, or a stream's) scaled to fit its box,
  while `playing`, without sound while `muted`, and from its start again when it ends while
  `looping`. Another `url` starts that video.
- **`NativeView(make:, update:, ...)`** places a view of the program's own. `make` is a
  `fn(): ui.PlatformView` and makes it when the element appears; `update`, a
  `fn(ui.PlatformView)`, is given it each time the element is built again, to show what
  changed. `ui.PlatformView` is `apple.NSView` on macOS; on systems with no host for native
  views it is an empty struct, `ui.PlatformView {}`, and neither function is ever called
  there. A program for several systems writes its `make` with `@target` (SPEC.md section
  12.2), one for macOS and an empty one for the others (here `MKMapView` is a class the
  program declares with `extern objc class`):

  ```uni
  @target(macos)
  fn make_map(): ui.PlatformView {
      unsafe {
          return MKMapView.alloc().initWithFrame(apple.rect(0, 0, 0, 0)).as_NSView()
      }
  }

  @target(else)
  fn make_map(): ui.PlatformView {
      return ui.PlatformView {}
  }
  ```

Each takes `label`, what a screen reader says of it, and a size: without `width` or `height`
(or `grow`) it has none. The runtime keeps one record for each native element, by its
identity, as it keeps an effect: made when the element appears, updated when it is built again
with something else to show (a new URL, `playing` or `muted` changed; a `NativeView` each time
it is built again), removed when it leaves; an element whose key stays the same but whose
place changes is a new one. After each layout a record (`ui.NativePlacement`) has its `id`, its
`kind` (`Web`, `Video` or `Custom`), what it shows (`url`, the page a web view is at; a video's
`playing`, `muted` and `looping`), its `frame` in the window, `clip`, the part of it that its
`Scroll` and `ListView` ancestors, the layer it is in and the window let show (empty when none
does), `hidden`, true while a layer opened after its own is over it (any dialog, whose scrim
covers the window, or a popover, menu or tooltip over part of what shows), and `version`, how
many times it was updated. A native view covers what the scene draws over its rectangle, so a
layer over it would be drawn under it: the host hides it instead.

In the accessibility tree a web view is a `WebArea` (`web area "Help" = "https://..."`, the
page it is at), a video a `Video` (`paused`, `muted`), and a `NativeView` a `Group` with its
label. Headless, and in tests, a native view is an empty box of its size (its `background`, if
it has one) and nothing is made: a test reads the records with `native_views()`, the host's
work since it last asked with `native_changes()` (`made web "Help" https://..., 1 script`,
`updated video "Intro" paused`, `removed custom "Map"`), and plays the web view's part with
`navigate_web(url, label:, key:)`, `finish_web_load(title, label:, key:)`,
`post_web_message(text, label:, key:)` and `set_web_history(back, forward, label:, key:)`.

### Web views' commands

A program asks a web view to do something as it copies to the clipboard: with an element that
does it as it appears with a key, and again with another key. `web` is the label of the
`WebView` asked, or the first web view when it is empty.

```uni
Button("Back", disabled: !self.can_go_back, on_click: (mut me) => me.back += 1)
if self.back > 0 {
    WebGo(self.back, to: Back, web: "Preview")
}
if self.runs > 0 {
    RunScript(self.runs, "document.title", web: "Preview", then: (mut me, r) => {
        me.title = r.ok() ?? "null".copy()
    })
}
```

- **`RunScript(key, script, web:, then:)`** runs `script` in the page, in its global scope,
  and gives `then` a `Result<String>`: the value of its last expression as JSON text (`"null"`
  when it has none, or one JSON cannot write), or the exception it threw, as an error whose
  message is the page's. A script that returns a promise gives the promise, not what it
  resolves to; a page that answers later does so with `uni.post`.
- **`WebGo(key, to:, web:)`** goes `Back` or `Forward` through the web view's history,
  `Reload`s its page, or `Stop`s its loading.
- **`WebSnapshot(key, then:, web:)`** gives `then` a picture of what the page shows, as a PNG's
  bytes at the screen's scale, or what went wrong.

The runtime keeps each ask with the effects running until the platform's host does it and
answers; an ask whose element leaves first is dropped, and one for a web view that is not in
the window is answered with an error. Headless, where nothing can do them, each is answered
with an error. A test sees the asks waiting with `web_asks()` (`"3": script on "Preview":
document.title`, `"1": back on "Preview"`, `"2": snapshot of "Preview"`), takes the next as the
host would with `take_web_ask()`, and answers the first, or the one with `key`, with
`answer_web(ui.WebAnswer { value:, png:, error: }, key:)`.

On macOS the host keeps, in the window's content view and above the view drawn with Metal, a
flipped container view for each record, whose frame is the record's `clip`, with the
platform's view inside it at the whole `frame`, so that it scrolls with its scroll view and is
cut off with it; it is hidden while `hidden` or when nothing of it shows. A new one goes just
above the one before it in the runtime's order. They are placed before each frame is drawn,
from the records the last layout left. A `WebView` is a `WKWebView` made with a configuration
whose content controller holds its scripts, after a bridge script that defines `uni.post`,
and a script message handler named `uni`; its navigation delegate tells the runtime of the
pages it goes to and loads, and where it stands in its history after each. A script is run
with `evaluateJavaScript:completionHandler:`, wrapped so that its value, or what it threw,
comes back as JSON, and a snapshot taken with `takeSnapshotWithConfiguration:completionHandler:`
and written as a PNG; each completion block is laid out by hand, as a file dialog's is. A
`VideoView` a view hosting an
`AVPlayerLayer` with an `AVPlayer`; WebKit and AVFoundation are loaded when the first of each
appears (`apple.load_framework`), so a program that shows neither does not load them. This
host has been type-checked (`uni check --target macos`) but not yet run on a Mac.

## Themes

A theme is the colours and radii a window paints with: `ui.light()` and `ui.dark()`, or
`ui.theme_from_json(source, mode: "light", glass: 0.8)` reading a theme file of the form
Vitre's and gpui-component's take (`{"themes": [{"mode": "dark", "radius": 8, "radius.lg": 12,
"colors": {"background": "#000000", "primary.background": "#366ffb", ...}}]}`), tokens it leaves
out keeping the built-in theme's. Vitre's tokens map to `ui`'s: `primary.background` to `Primary`
and `Accent`, `accent.background` to the selected row and `Subtle`, `secondary.background` to
`Surface`, `popover.background` to `Elevated` and, all but opaque, to the glass of
layers, `border`, `input.border`, `ring` and `selection` to theirs. `radius` rounds controls and
`radius.lg` layers and cards. A window takes its theme with `Window(theme:)` (and
`dark_theme:` for when the system is dark; [Windows](#windows)), and a test with `set_theme`.

## Accessibility

Every window has an accessibility tree built from its view: each element a node with a role,
a label, a value, states (focusable, focused, disabled, checked, selected, expanded or
collapsed, highlighted, modal, secure, a placeholder) and the actions a screen reader can take
(press, focus, increment, decrement, dismiss). Layout containers without a label are left out,
and so are icons without one; a pressable row is read as the texts inside it; a list or scroll
view's value is how far it is scrolled. `Tester.accessibility()` gives the tree as text, one
element a line, `Tester.expect_accessibility(text)` compares it, and `Tester.perform(action,
role:, label:)` acts as a screen reader would:

```
window "Gallery"
  checkbox "Sync files" focusable unchecked [focus, press]
  switch "Notifications" focusable focused unchecked [focus, press]
  slider "Volume" = "0.6" focusable [focus, increment, decrement]
  pop-up button "Model" = "claude-opus" focusable collapsed [focus, press]
  text field "Password" focusable placeholder "At least 12 characters" secure [focus]
```

On macOS the window's view hands the same tree to NSAccessibility, for VoiceOver and the
other assistive apps. Each element is an `NSAccessibilityElement` that stays the same from one
frame to the next while its element is there, so VoiceOver's cursor stays where it was when
the view is built again. It answers from the tree as it is now:
- its role, as AppKit names it (`AXButton`, `AXCheckBox`, a switch's `AXSwitch` subrole,
  `AXSlider`, `AXTextField`, a text's `AXStaticText` with its words as the value, a heading's
  `AXHeading` with its level as the value, a tab's `AXRadioButton` of the subrole
  `AXTabButton` in an `AXTabGroup`);
- its label;
- its value, a number for a checkbox or a slider;
- where it is on the screen;
- its parent and children;
- whether it is enabled, focused, selected or expanded.

Pressing, focusing, incrementing, decrementing and cancelling (dismiss) through it do what
`Tester.perform` does. An element that cannot do what is asked says so. Setting a text
field's or text area's value replaces its text as if the person selected all of it and typed
the new text, so its `on_change` runs; this is how dictation, and a program driving the window
through the [`accessibility`](accessibility.md) module, fill it in. The view gives the
focused element and the element at a point. After each frame it announces what changed:
- the focus moving (`AXFocusedUIElementChanged`);
- one element's value or state changing, with the elements otherwise the same
  (`AXValueChanged`);
- anything else (`AXLayoutChanged`).

An app says what the controls it draws itself are. A `Pressable` is a row, named by the texts
inside it, unless it is told: `Pressable(..., role: Button, label: "Close")` for a button
drawn by hand, `role: Switch, checked: on` for a switch (`Checkbox` and `Radio` likewise),
`role: Tab, selected: chosen` for a segment of a segmented control or a tab, and `value:`
for what it is set to. `Text(..., heading: 2)` is a heading of that level, which a screen
reader steps between (`AXHeading`, its value the level). `.accessibility(role:, label:,
value:, checked:, selected:, heading:, hidden:)` says the same of any view: a `Row` of
segments with `.accessibility(role: TabList, label: "Appearance")` is one element holding its
tabs (`RadioGroup` for radio buttons), and `hidden: true` leaves decoration out. The roles an
app can give beside the controls' own are `Button`, `Switch`, `Checkbox`, `Radio`, `Tab`,
`TabList`, `RadioGroup`, `Heading`, `Link`, `Group`, `Image` and `Row`:

```
window "Settings"
  heading "Appearance" level 2
  switch "Dark mode" focusable checked [focus, press]
  tab list "Shows in"
    tab "Window" focusable selected [focus, press]
    tab "Overlay" focusable [focus, press]
```

On an iPhone VoiceOver goes through a flat row of elements, in the order they are read. The row
is made from the same tree: what only holds others (a list, a group, a tab list) is left out, and
while a dialog or a menu is open, so is everything behind it. A sheet an app draws itself says that
it is one with `.accessibility(role: Dialog, label: "Share")`. What is scrolled out of sight stays in
the row, and comes into sight when VoiceOver comes to it. Two taps press an element or put the focus
in a field, a slider goes up and down, three fingers scroll by a page, and two fingers drawn as a Z
dismiss the dialog or do what Escape does. UI tests written with Xcode find the elements the same
way. `Tester.spoken()` gives the row as text, and `Tester.voice_over(label, do:)` comes to an element
and asks something of it:

```
Settings, heading
Sound, switch, unchecked
Loudness, slider = 5
Row 9, row, out of sight
```

None of it is made until an assistive app asks. Android and Linux will hand the tree to
AccessibilityNodeInfo and AT-SPI.

## `ui.testing`

`ui.testing.start(App {})` (with `@experimental import ui.testing` beside `import ui`) starts a
component alone in a window of its own and gives a `ui.Tester`:

| Member | Does |
|---|---|
| `root` | The component itself, as handlers change it; `app.root.count` |
| `events` | What a component started alone sent to the parent it does not have: `["on_search(\"rope\")"]` |
| `click(role:, label:, text:, key:)` | Finds an element and clicks its middle; elements are found by role and label, by the text they show, or by key |
| `click_at(x, y)`, `move_pointer(x, y)`, `hover(...)` | The pointer |
| `click_at(x, y, shift:, count:)`, `double_click(...)`, `drag(from_x, from_y, to_x, to_y, shift:)` | The pointer, with Shift and as the `count`th click of a series |
| `type_text(role:, label:, key:, text:)` | Clicks a field unless it has the focus, then types at its caret; `\n` presses Enter |
| `enter_text(text)` | Types into the focused field |
| `press(chord)` | `"enter"`, `"tab"`, `"shift-tab"`, `"backspace"`, `"up"`, `"cmd-k"`, `"shift-alt-left"` |
| `selection()`, `caret()` | The focused field's selection, in bytes of its text, and where its caret is drawn |
| `selected_text()` | What is selected in a selectable text, or `""` |
| `triple_click(...)`, `right_click(...)`, `right_click_at(x, y)`, `drag_to(..., to_x:, to_y:)` | More of the pointer: a triple click, the secondary button, a drag from an element's middle |
| `clipboard()`, `set_clipboard(text)`, `use_clipboard(clipboard)` | The window's clipboard, and another to use in its place |
| `clipboard_content()`, `set_clipboard_content(content)` | The clipboard in all its forms ([above](#the-clipboard)) |
| `compose(text, selected:)`, `commit()`, `cancel_composition()` | An input method's composition, shown at the caret with the clause it converts, then typed or dropped |
| `scroll(dy, role:, label:, text:, key:)`, `scroll_at(x, y, dy)`, `fling(velocity, ...)` | The wheel over an element or a point; a fling, which the clock carries on |
| `tap(...)`, `tap_at(x, y)`, `long_press(...)`, `swipe(from_x, from_y, to_x, to_y, ms:)` | A finger: a tap, one held until it presses long, one moved over `ms` and lifted |
| `touch_down(x, y, finger:)`, `touch_move(...)`, `touch_up(...)`, `touch_cancel()` | Fingers one event at a time, `finger` telling them apart; the system taking them away |
| `pinch(x, y, from:, to:, turn:)`, `trackpad_pinch(x, y, scale, rotation:)` | Two fingers moving apart and turning; a trackpad's pinch |
| `trackpad_swipe(dx, ..., dy:, ms:, lift:)`, `trackpad_swipe_at(x, y, dx, ...)`, `trackpad_swipe_on(dx, dy:)`, `trackpad_lift(x, y, cancelled:)` | Two fingers across a trackpad, which lift unless `lift: false`; the same fingers going on; and lifting |
| `swiped(...)` | How far a swipe draws an element from its place, and whether lifting the fingers would run its handler |
| `wheel_at(x, y, dx, dy, command:)` | The wheel, or a trackpad's two fingers, across and down over a point, with Command held or not: to `.on_wheel`, or else to what scrolls |
| `set_safe_area(insets)`, `set_keyboard(height)` | The edges the system covers, and the on-screen keyboard |
| `scroll_offset(...)`, `scroll_extent(...)` | How far a scroll view or list is scrolled, and how far it can be |
| `advance(ms, late:)`, `now()`, `settle(timeout_ms:)`, `is_animating()`, `set_reduce_motion(on)`, `set_caret_blink(on)`, `set_layer_motion(on)`, `layouts()` | The window's clock, stepped in frames, or in one with `late`; `settle` runs it until nothing but a spinner moves and says how long that took |
| `dispatch(name)` | Asks for a named action from the focus out; whether a view handled it |
| `choose_menu(titles)`, `menu_bar()` | Chooses an item of the menu bar, `"File > Export > PDF"`; the menu bar as text |
| `dock_badge()`, `dock_menu()`, `choose_dock_menu(titles)` | The Dock's badge, and its menu as text and chosen from |
| `status_items()`, `choose_status_item(titles)` | The status items as text; one clicked, or an item of its menu chosen, `"Sync > Pause"` |
| `global_keys()`, `press_global_key(chord)` | The window's global keys, a chord a line; one pressed as while another program is in front |
| `notifications()`, `click_notification(id)`, `open_urls(urls)` | The notifications posted, and a click on one; files and URLs the system opens with the program |
| `run_effects()`, `step_effects()`, `running()` | Runs the tasks of effects and streams to the end, or one turn each; how many are running |
| `accessibility()`, `expect_accessibility(text)`, `perform(action, ...)` | The accessibility tree as text, and a screen reader's actions |
| `spoken()`, `voice_over(label, do:)` | What VoiceOver stops at on an iPhone, one a line; coming to an element, which scrolls it into sight, and `"press"`, `"increment"`, `"decrement"`, `"page down"`, `"page up"` or `"escape"` there |
| `value_of(...)`, `is_checked(...)`, `focused_label()`, `path_of(...)` | A slider's value, whether a control is checked, the focused element's label, an element's identity |
| `text_stats()` | Paragraphs laid out and found in the cache, runs shaped and found, glyphs rendered and found |
| `exists`, `count`, `frame_of`, `text_of`, `hovered`, `focused()` | What is on screen |
| `expect_text(text)` | Stops the test unless an element shows exactly `text` |
| `layout()`, `scene(glyphs:)`, `expect_layout(text)`, `expect_scene(text)` | Snapshots as text; `scene(glyphs: true)` shows each glyph too; an `expect_` shows both on a mismatch |
| `effects()`, `finish_effect(key, value)` | The effects waiting, and their results |
| `file_dialog()`, `file_dialog_types()`, `choose_files(paths)`, `cancel_file_dialog()` | The file dialog showing, as its key and what it asks (`"export": save, types txt, name "notes.txt"`), the uniform types it allows (`["public.plain-text"]`), and its answer |
| `drag_over(...)`, `drag_leave()`, `drop_target()`, `drop_on(dropped, ...)`, `drop_at(x, y, dropped)` | Something dragged from another program: over an element, away, the element that would take it, and dropped |
| `drag_out(..., taken: true)`, `drag_offer()`, `press_at(x, y)`, `release_at(x, y)` | A drag out of an element with `.drag_source` to another program that takes it or not, giving what it carried; what a drag in progress offers (`files "/a.txt", text "hi"`); the pointer pressed and released |
| `native_views()`, `native_changes()`, `navigate_web(url, label:, key:)`, `finish_web_load(title, label:, key:)`, `post_web_message(text, label:, key:)`, `set_web_history(back, forward, label:, key:)` | The native views as the host would place them, what the host was asked to do since the last call, and a web view going to a page, loading one, sending a message or moving through its history ([above](#native-views)) |
| `web_asks()`, `take_web_ask()`, `answer_web(answer, key:)` | The web views' asks waiting, the next as the host takes it, and an answer to one ([above](#web-views-commands)) |
| `refresh()`, `resize(width, height)`, `set_theme(theme)` | Changes made from outside |
| `windows()`, `unseen_windows()`, `floating_windows()`, `window()`, `use_window(name)`, `close_window(name)`, `has_ended()` | The windows open, those never shown (`Window(shown: false)`), those floating over every program's (`Window(floating: true)`), the one in front, bringing one to the front, closing one as the person does, and whether `ui.run` would have returned ([Several windows](#several-windows)) |
| `move_window(x, y)`, `window_frame()` | Where the window in front is on the screen, and its size |
| `start(App {}, width:, height:, fonts:)` | Starts a component; `fonts` are added after the default font |
| `builds(name)`, `frames()` | How many times components of a type were built, and frames laid out |
| `render()` | The window drawn with the GPU, as a `gpu.Image`; an error where there is no Vulkan. Neither it nor `Image.png()` blocks, so a tour in a function that is not `@blocking` keeps `t.render()?.png()?` and `main` writes the files (`fs.write_bytes`) |
| `unsafe render_into(pixels, row_bytes, bgra: false)` | The window drawn as `render` draws it, written into memory the caller has (rows `row_bytes` apart, BGRA when `bgra`): a program that shows the frames in a window of its own copies each one once, into the image it shows |
| `unsafe window_surface(window, mailbox: false)`, `present(surface, wait: false)` | A window of X11 or Wayland that the program made itself, as a `gpu.Surface` of the GPU `render` draws with, and the window drawn and presented in it with nothing read back, not waiting for the GPU (see `device.window_surface`): how the Linux benchmark shows its frames, with `render_into` where the driver cannot present |
| `expect_png(path, tolerance: 3, max_differing: 0)` | Stops the test unless the window drawn matches a golden PNG file; see "Golden images" |
| `render_stats()`, `paint()` | What the last drawing took (`gpu.Stats`); the scene itself, for `ui.draw` or `vector.draw` |

Roles are `Button` (also menu buttons), `IconButton`, `Text`, `TextField`, `TextArea`,
`Checkbox`, `Radio`, `Switch`, `Slider`, `Select`, `Menu`, `MenuItem`, `Dialog`, `Tooltip`,
`List`, `Row` (a pressable row), `ScrollView`, `Image` (icons, images, canvases and charts), `Progress` (also spinners), `Group`
(and a `NativeView`), `Window`, `WebArea` (a `WebView`) and `Video` (a `VideoView`).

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
| `device.upload(mut atlas, owner: 0)` | Sends a `font.Atlas` to the device: only its tiles written since the last time (`take_dirty()`), or all of it when its size or `generation` changed. One byte a pixel is the coverage atlas, four the colour atlas. Frames rendered after draw from it. Atlases that take turns on one device, such as each window's, give an `owner` each, so that one's tiles never go over another's; `device.release_atlases(owner)` lets one go |
| `device.texture(width, height, pixels)`, `device.write(texture, pixels)`, `device.free(texture)` | A `Texture` of the device's own, such as a video's frame: each side 1 to 8192 pixels, at most `gpu.MAX_TEXTURES` (64) at once; `pixels` are premultiplied blue, green, red and alpha (`gpu.bgra(image)` gives them), written over it whole by `write`. `free` lets its slot go |
| `unsafe device.surface_texture(surface)` | On Metal, a `Texture` over an `IOSurfaceRef`'s memory (32BGRA or 32RGBA), with nothing copied: each frame drawn shows what the surface holds then. The texture keeps the surface until `free`. On Android, a `Texture` with a copy of an `AHardwareBuffer`'s pixels, which `unsafe device.write_surface(texture, surface)` copies again |
| `unsafe gpu.surface_size(surface)`, `surface_keep(surface)`, `surface_drop(surface)` | The width and height of such a surface, (0, 0) for one that cannot be drawn; and a reference to it, kept and let go |
| `device.render(mut frame, target)` | Draws a frame (finishing it) and gives its `Stats`: `draws`, `primitives`, `culled`, `passes`, `blurs`, `layers`, `clips` |
| `device.read(target)` | The target's pixels as an `Image`: RGBA, rows from the top, alpha premultiplied. On Vulkan a frame ends with its pixels copied out in the same submission, so this waits for nothing more |
| `unsafe device.read_into(target, pixels, row_bytes, bgra: false)` | The same pixels written into memory the caller has: rows `row_bytes` apart, blue, green, red, alpha when `bgra` (as an X11 or Windows image of 32 bits a pixel) |
| `device.prepare_window()` | Starts making the pipelines that draw in a window on a worker thread, as the hosts do once the device is open, so that the first frame does not make them; it waits for those not ready yet. Nothing on a Vulkan device, whose pipelines are made as it opens |
| `unsafe device.window_surface(window, mailbox: false)` | On Linux, the BSDs and Android, a `Surface`: a window this Vulkan device presents frames in through a swapchain. `window` is a `gpu.NativeWindow`: `Xlib(display, window)`, `Xcb(connection, window)`, `Wayland(display, surface)` or `Android(window)`, the C pointers and ids of a window the program made or was given. Frames wait for the display's refresh (FIFO), or with `mailbox` replace one not yet shown where the window system can (`surface.mailbox` says which). An error where the loader or driver lacks `VK_KHR_xlib_surface`, `VK_KHR_xcb_surface`, `VK_KHR_wayland_surface` or `VK_KHR_android_surface`, or `VK_KHR_swapchain`; each is optional, and nothing more is linked |
| `device.surface(layer)` | On Apple's systems, a `Surface` of a window's `CAMetalLayer`, for a Metal device |
| `device.present(mut frame, surface, wait: false)` | Draws a frame (finishing it) in the surface's next image, at the frame's size, and presents it, without waiting for the GPU unless `wait` (then it returns once the frame is drawn and presented). On Vulkan two frames are in flight: the frame is recorded while the one before is drawn, and is drawn in a target of the surface's, then copied into the swapchain's image (which turns RGBA into the window's order); a thread of the device's presents it, as Mesa's software presenting waits there for the frame. The swapchain is made again when the frame's size or the window's changes. A window with no image to show it in (minimized) shows nothing |
| `gpu.Frame.new(width, height, clear:)` | What to draw, in device pixels from the top left, in order |
| `frame.quad(rect, fill, border:, widths:, radii:)` | A rectangle: a fill, a border of four widths laid over it inside the edge, and four corner radii, antialiased |
| `frame.shadow(rect, radii, blur, color)` | A rounded rectangle's shadow, as CSS's `box-shadow` blurs (the Gaussian's deviation is half of `blur`), computed in closed form with no blur pass |
| `frame.inset_shadow(rect, radii, blur, color, dx:, dy:, spread:)` | A shadow inside a rounded rectangle, as CSS's `box-shadow: inset`: where a hole of its shape, moved and shrunk, does not reach |
| `frame.gradient(rect, colors, stops:, radial:, from_x:, from_y:, to_x:, to_y:, radius_x:, radius_y:, radii:)` | A rounded rectangle filled with up to eight colours (`gpu.MAX_STOPS`), mixed as premultiplied colours, dithered against banding: linear from one point to another, or radial around a point to an ellipse |
| `frame.underline(rect, color, wavy:, thickness:)` | A line under or through text, or a wave |
| `frame.sprite(dest, tile, color)` | A monochrome sprite: a tile of the coverage atlas in a colour, such as a glyph |
| `frame.color_sprite(dest, tile, opacity:, grayscale:, radii:)` | A polychrome sprite: a tile of the colour atlas (premultiplied BGRA), such as a colour emoji |
| `frame.texture(dest, texture, source:, opacity:, grayscale:, radii:)` | A texture of the device's own, or the part `source` of it in its pixels, scaled to `dest` by the GPU (the four nearest pixels blended), in a draw of its own |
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
  through a grid of 64-pixel squares, each of which keeps its primitives by level so that the
  search goes down from its highest and stops at the first it meets. Primitives on one level do
  not overlap, so they may be drawn in any order: a level is drawn pipeline by pipeline,
  starting with the pipeline the level before ended with, and each run of one pipeline is one
  instanced draw. A list of rows is a draw of backgrounds and a draw of glyphs, whatever the
  number of rows. Until a pass has primitives of two pipelines none is placed: they are one
  draw in their order (a canvas of thousands of shapes batches in a few milliseconds), and the
  first of another pipeline places those before it. A primitive outside its clip is left out
  (`culled`).
- **Clips.** A clip is a rectangle and, inside it, a rounded rectangle. The rectangles of a stack
  of clips intersect; the innermost rounded one is exact, and an outer rounded one clips as its
  rectangle where an inner rounded one replaces it. Every instance names its clip, which its
  vertex shader cuts its quad to and its fragment shader applies with antialiasing, so clips
  never split a batch. A quad, shadow, underline or sprite two pixels or more inside its clip's
  rectangle, under no rounded clip, tells its fragment shader that it has no clip, which then
  reads nothing for it: the clip's coverage is exactly 1 there.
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
`frame.path(vertices: [f32], color: gpu.Color, scale: f32 = 1)`:

- `vertices` holds **three numbers a vertex: x, y and coverage**, and **three vertices a
  triangle** (nine numbers), a plain triangle list. Positions are logical pixels in a scene
  and device pixels in a frame once multiplied by `scale`, which `ui.draw` passes the scale
  factor as, so that a scene's paths are not copied to be scaled.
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
  opaque at full opacity in a layer of the colour's opacity. A layer is a texture the size of
  the window and a pass of the GPU, so a shape whose triangles do not overlap, as
  `vector.fill`'s do not but at their fringes, is a `Fill(rect, color, vertices)` instead,
  drawn translucent as it is (dumped as `fill X Y W H #rrggbbaa triangles=N`): a `Chart`'s
  areas are. The Metal renderer lets layers' textures go when no frame has drawn into them for
  a second.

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
  and present semaphores, and the frame's operations stay the same.
- **Metal.** On Apple's systems a device is Metal's
  ([`compiler/std/ui/metal.uni`](../../compiler/std/ui/metal.uni), through `std apple`): the
  same pipelines from the same shaders, and each operation of a frame done as `gpu.c` does it.
  `uni build` compiles the shaders into a Metal library for macOS, iOS or iOS's simulator that
  the program holds and a device loads ([building](../guide/building.md#metal-shaders));
  without Xcode's Metal toolchain (a release build warns), or with `UNI_GPU_METALLIB=0` in a
  debug build, each is compiled from its Metal Shading Language the first time one is needed. With the library the first frame on an Apple M5 Max takes about 120 ms rather
  than 760 to 880 when macOS's shader cache is cold, and 9 ms either way when it is warm. The
  hosts make a window's pipelines on a worker thread as soon as the device is open
  (`device.prepare_window()`), while the program builds and lays out its first frame, which
  waits only for what is not ready. A window's surface is a `CAMetalLayer`, whose drawable is
  the target of a frame. Up to three frames are in flight: each writes its instances and clips
  into buffers of its own, made once and used again every third frame, and the fourth waits for
  the first (`ring_wait` in the trace). The atlases are in the GPU's own memory: an upload copies
  the new tiles into the frame's staging buffer, and the frame's command buffer copies them into
  the atlas before it draws, so neither the CPU nor the GPU waits for the other when new glyphs
  appear.

### Shaders

The shaders are GLSL (Vulkan's dialect), written once in
[`compiler/std/ui/shaders`](../../compiler/std/ui/shaders): `common.glsl` (push constants,
clips, the rounded rectangle's signed distance) and a vertex and fragment shader for each
pipeline: quads, shadows (under a rectangle or inside it), underlines, monochrome and polychrome
sprites, paths, gradients, and a vertex
shader with fragment shaders for the passes that read another surface (copying and halving,
the Gaussian, layers, backdrops). [`build.py`](../../compiler/std/ui/shaders/build.py)
compiles them with glslang to SPIR-V, which it writes as C arrays into
`compiler/std/native/gpu_shaders.h`, and translates the SPIR-V with SPIRV-Cross to Metal
Shading Language in `shaders/msl/`, written as C strings into
`compiler/std/native/gpu_msl.h` for the Metal backend. Both are checked in, so
programs need neither tool; `python3 compiler/std/ui/shaders/build.py` writes them again,
and `--check`, which `compiler/tests/gpu.rs` runs, fails when they differ from the sources.
The outputs depend on the tools' versions, which the header records (glslang 15.1.0 and
SPIRV-Cross 2021.01.15, Ubuntu 24.04's): with other versions the check says so and passes.

### Golden images

`app.expect_png("golden/counter.png", tolerance: 3, max_differing: 0)` draws the window on a
software device and compares it with a PNG file (from the current directory): at most
`max_differing` pixels may differ by more than `tolerance` in a channel. On a mismatch the test
stops, saying how many pixels differ, by how much and where the first is, and writes what was
drawn beside the file as `counter.actual.png`, and where they differ as `counter.diff.png` (it
is `image.check_golden`). `UNI_UPDATE_GOLDEN=1` writes the golden files
instead. Where there is no Vulkan, or no software device (a Mac with MoltenVK, say, unless
`UNI_GPU_DEVICE` names the GPU), `expect_png` does nothing and `gpu.test_device()` is `None`,
so the tests pass without looking, unless `UNI_REQUIRE_GPU=1`, which CI sets on Linux. The
golden images were drawn by lavapipe of Mesa 25.2 (`compiler/tests/golden`); the scene
snapshots stay the exact tests, and the pixels a second layer. The tolerance of 3 lets the same
golden files pass on arm64, where lavapipe rounds a few pixels differently than on x86_64 (by
up to 3, in 167 pixels of the kitchen sink); a change to what is drawn moves far more.

On Apple's systems `gpu.test_device()` is the Metal device (unless `UNI_GPU_BACKEND=vulkan`),
drawing into a texture with no window, and an image it drew is checked against a golden image
of its own beside the file named: `counter.png`'s is `counter.metal.png`, written by
`UNI_UPDATE_GOLDEN=1` like the others. Metal's edges are not lavapipe's, so each backend is
held to its own drawing with the same tolerance. The Metal goldens were drawn on an Apple M5
Max; they are within 2 of lavapipe's in every pixel of the eleven images, so another Mac's GPU,
or the paravirtual one of GitHub's macOS runners, is expected to pass with the tolerance of 3.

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
checks the shaders against their sources, the Metal library `uni build` gives a program on
macOS, `UNI_UI_RENDER`, golden images that differ, and programs where there is no Vulkan. The programs run in `cargo test`, and under AddressSanitizer
and UndefinedBehaviorSanitizer with gcc and clang, lavapipe included.

[`bench/render/render.uni`](../../bench/render/render.uni) times the renderer on lavapipe
(Mesa 25.2, LLVM 20, on four cores of a shared 2.1 GHz Xeon), release builds, with the spread
of three runs. `render` is the whole of a frame: paint the scene, batch it, send what the
atlases gained, draw, wait for the GPU and read the image back.

| | Kitchen sink, 480 by 400 | 3,000 texts, 1280 by 800 |
|---|---|---|
| What is drawn | 183 primitives in 17 draws, 8 passes, a blur and a faded layer | 3,491 primitives on screen (3,490 glyphs) in 2 draws, 1 pass |
| Paint the scene | 0.07 to 0.15 ms | 3.6 to 7.3 ms |
| Batch it into a frame | 0.03 to 0.05 ms | 1.1 to 1.6 ms |
| `render` | 4.7 to 5.0 ms | 13.4 to 15.6 ms |

Opening the device and making its ten pipelines takes 62 to 77 ms, and reading back a 1280 by
800 image 1.1 to 1.3 ms. The first frame of a window adds to that rendering its glyphs into
the atlases and sending them.

U3's demos are [`docs/proposals/ui/palette.uni`](../proposals/ui/palette.uni), the command
palette in Vitre's look (a borderless search field with its icon, a section, rows with icons,
shortcuts and a chevron, the keyboard footer, a keymap read from JSON), which
`compiler/tests/programs/ui_palette.uni` drives, and `ui_gallery.uni`, every control on cards
with a menu, a tooltip and a dialog. Both are tested through roles and labels, in accessibility
snapshots, and as golden images in Vitre's light and dark themes read from Vitre's theme file
(`compiler/tests/themes/vitre.json`). `ui_editing`, `ui_controls`, `ui_scrolling`,
`ui_overlays`, `ui_keymap`, `ui_motion` and `ui_effects` test each part, the motion and
scrolling ones frame by frame on the test's clock.

[`bench/ui/widgets.uni`](../../bench/ui/widgets.uni) times U3's frames under `ui.testing` on
the same machine, shared and busy (a load of 6 to 8 on four cores), with the spread of three
runs. A frame is the handlers, building what changed, layout and painting the scene.

| | |
|---|---|
| First frame: 16 animated views, a select, a list of 10,000 rows of their own heights, a palette over 5,000 commands | 3 to 8 ms |
| A key typed into the palette: 5,000 commands matched again, 2,084 of them kept | 1.7 to 2.2 ms |
| The wheel over the list, rows measured as they appear | 0.65 to 0.70 ms |
| A menu opened or closed | 0.47 to 0.49 ms |
| A frame of 16 views moving on springs | 0.19 to 0.21 ms |
| The window drawn on lavapipe, 1024 by 720 | 7.2 to 9.2 ms |

## Not yet

Windows on other systems than macOS (Vulkan swapchains), system fonts elsewhere than in a window on macOS (there the default font has no italic face, so italic is a slanted oblique of the upright), a window on iOS that gives `ui` its touches (they are tested headless), a scroll view that bounces at its ends, `Memo`, messages with `ui.send` (F8), and
text inheritance from containers. Input methods are a stand-in but on macOS, and a field copies and pastes text
alone; selectable text is selected in one element at a time; the icons of `Icon` are Lucide's alone (a program draws
one of its own with a `Canvas`, or shows it as an `Image`). Pictures are read from PNG, JPEG,
WebP, GIF (its first frame), ICO and BMP files, not HEIC or SVG, and a chart has no axes' labels, legend or pointer readout (a `Canvas` can draw them). An optional function with a result is written through a type
alias (`type RowKey<S> = fn(S, i64): i64`, then `RowKey<S>?`), since `fn(S, i64): i64?` reads
as a function giving an optional. The renderer draws images as tiles of the colour atlas
or a device's own textures (a `FrameView`'s), has no mipmaps, does not draw Android's
`AHardwareBuffer`, and paths come only as triangles. The terminal
reports neither the middle button nor Ctrl
with the pointer (on macOS a Control-click is the secondary button), does not scroll while a
selection is dragged past its edge, and its mouse reports' normal form (without mode 1006)
sends a position past column or row 95 as two bytes of UTF-8, since `on_input` takes text;
its replies (`take_reply`) are the owner's to send, and elsewhere than in a window on macOS
characters the bundled fonts lack (CJK, most symbols) are drawn as boxes. Rounded box corners
are drawn square.

On macOS a program of several windows shows only the first (the view's own, or an `App`'s
first): the others run, and are tested, headless, the Window menu lists the one, and `ui.run`
returns when it closes, so `App(stays_open:)` does not keep it running there yet. A program
cannot place its windows on the screen itself.

A drag out of a window is shown on macOS as the files' icons, the picture or a generic icon,
not as the element dragged, and it may only copy, not move. File dialogs show only on macOS.
An element whose key stays the same but
whose place in its parent changes (an `if` before it starting to show something) is a new
element, so an effect or a file dialog there starts again.

Notifications are text, with the system's sound or none: they have no actions, replies,
pictures or schedule, cannot be taken back, and the program is not told whether the user lets
it post them. A status item shows a title and an icon and opens a menu, not a view of its
own (a popover); its icons are Lucide's. Files and links that reach the program while no
window is running (`ui.run` has not started, or has returned) are not kept for it. Only
macOS has a Dock, status items, notifications and opening so far. In a program of [several
windows](#several-windows), the Dock's badge and menu, the status items, the global keys and
the handlers of clicks and opening are each those of one window, not gathered from all of
them: on macOS, the first window open that gives them (in the order the windows first
opened), and in tests the window in front; the notifications posted are the program's.

Native views ([above](#native-views)) have a host on macOS alone, which has not yet been run on
a Mac; elsewhere, and on iOS, they are empty boxes. There, a screen reader is told of a native
view as the runtime's element (its role, label and page), not as the platform's own view's
elements (a web page's links and text), which AppKit finds beside it; the keys go to a web
view once it is clicked, until the window's view is clicked again. A native view is not
animated (`.animated`, `.transition`) nor faded with an opacity, its corners are square, and
it is hidden whole under a layer over part of it, where it could be cut around the layer. A
`WebView` cannot yet refuse a navigation (a delegate's decision), set its user agent or website
data store, wait for a script's promise, nor be given keys the program sends it; a `VideoView` shows no
controls and does not tell where it is in the video.
