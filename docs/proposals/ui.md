# Proposal: user interfaces

**Status: in development, as the experimental module `ui`.** Not in [SPEC.md](../../SPEC.md).
[Decision 0013](../decisions/0013-ui-framework-now.md) starts the work now instead of after 1.0
(it replaces the timing of [decision 0007](../decisions/0007-user-interfaces-after-1.0.md)). The
module is marked `@experimental`, so it is outside the stability guarantee and does not hold up
1.0. When its API has carried a real application for a while, it comes back to SPEC.md as
section 22, in a minor release, without breaking anything.

This document is the design: the programming model, the layers, the platforms, the language
features the work needs, what the first application needs, and the order to build it in. Nothing
here is built yet. The example programs in [ui/](ui/) are written against the proposed API and
type-check against [ui/ui.uni](ui/ui.uni), a stub of its signatures: `uni check docs/proposals/ui`.
(They write `import ui` where this document writes `@experimental import ui`, because they import
the stub beside them.)

## Contents

1. [Goals and the first application](#1-goals-and-the-first-application)
2. [Programming model](#2-programming-model)
3. [Layers and modules](#3-layers-and-modules)
4. [Platforms](#4-platforms)
5. [Language and tooling features needed](#5-language-and-tooling-features-needed)
6. [What Vitre needs](#6-what-vitre-needs)
7. [Roadmap](#7-roadmap)
8. [Risks and open questions](#8-risks-and-open-questions)
9. [What changed from the earlier direction](#9-what-changed-from-the-earlier-direction)

## Summary of the choices

| Question | Choice |
|---|---|
| Drawing | Uni draws every pixel itself on the GPU, as Zed's GPUI does. No webview, no native widgets, except embedded native views where a platform engine is the point (a web page, a video). |
| Model | State is ordinary Uni values the program owns. Each frame a `view` function builds an element tree from it; the framework lays out, paints and hit-tests that tree. Input becomes **messages**, plain values the program handles in `update`. No callbacks are stored, no entity map, no garbage collector. |
| The loop | Written in the program's `async fn main`, six lines long: build, present, wait, handle. Async work, live reload and tests all use the same loop. |
| Retained state | The framework keeps what the program should not have to: hover, press, focus, scroll offsets, animation springs, text layout caches, in tables keyed by element identity. Text being edited is a `shared mut` handle both sides reach. |
| Layout | Flexbox, written in Uni, checked against Yoga as an oracle in tests. |
| Renderer | One scene format (quads, shadows, paths, underlines, glyph and image sprites, surfaces, backdrop blur), two GPU backends: Metal (macOS, iOS) and Vulkan (Android, and headless Linux on Mesa's software Vulkan). |
| Text | HarfBuzz shapes everywhere; CoreText rasterises and finds fonts on Apple systems, FreeType elsewhere; SheenBidi for bidirectional text, libunibreak for line breaks. All bound through Uni's C interop. |
| Written in Uni | Element tree, layout, styles, text layout and caches, atlases, scene building, both renderers' logic, animation, theming, widgets, the editor, the terminal, accessibility trees, and the platform layers (through new Objective-C and JNI interop). |
| Bound from C | HarfBuzz, FreeType, SheenBidi, libunibreak, tree-sitter, md4c, stb_image, libwebp, an SVG rasteriser, the Vulkan loader; Apple frameworks through the Objective-C runtime; the Android NDK. |
| Platforms | macOS first (Vitre), then iOS and Android. A headless Linux backend renders to PNG so most of the work is built and tested in Linux CI. |
| Language work | Objective-C interop, JNI interop, the event loop as a guest of a platform run loop, main-thread rules, C, C++ and Objective-C sources in packages, `uni build --app`, iOS and Android targets, build-time shaders, and five smaller changes the examples ran into (section 5.5). |
| First production test | Rewriting Vitre, today about 108,000 lines of Rust on GPUI, panel by panel (section 7.3). |

## 1. Goals and the first application

**Goals.**

- Programs that feel native and fast: input to photons within one frame, 120 Hz where the display
  offers it, an idle program doing no work at all.
- C parity holds for the framework too: no garbage collector, no hidden per-frame allocation in
  steady state, costs visible in the source (SPEC.md section 1, rule 1).
- One codebase for macOS, iOS and Android, with the look decided by the program, not the platform.
- Testable without a screen: layout, rendering, interaction and accessibility checked in Linux CI.
- Fits the language rather than fighting it: ownership, views, `mut` at call sites, async on one
  thread, live reload with `uni dev`.
- Accessible by construction: every widget reports its role, label and state.

**Non-goals for now.** Windows and desktop Linux as shipping targets (the platform interface allows
them later; headless Linux exists for tests), the web, a visual designer, a declarative markup
language, a plugin system for third-party widgets.

**The first application.** Vitre is a native macOS client for a coding-agent server: chat threads
with streamed Markdown, a composer with command menus, a code editor with tree-sitter highlighting
and language-server features, a terminal, diffs, a file explorer over tens of thousands of entries,
a command palette and quick search, settings, menus, a browser preview on WKWebView with automation
and capture, mobile simulator mirroring, all on translucent glass with spring animations and
animated "Bezel" orbs. It is about 108,000 lines of Rust (63,000 in the app crate, 26,000 of pure
state logic in `vitre-state`, 14,000 of generated protocol types), on GPUI pinned at a Zed revision
and two vendored Apache-2.0 trees: `gpui-component` (82,000 lines of widgets, including the editor
and the Markdown view) and `gpui-frost` (four GPUI crates patched for scene capture and transparent
blending). Its backend is a Node sidecar, which is itself being rewritten in Uni
(`apps/server-uni` in the Vitre repository). Vitre is a hard first test on purpose: if the framework
carries Vitre, it carries most applications.

Licensing stays as Vitre's firewall has it: GPUI and gpui-component are Apache-2.0 and may be
studied for architecture; Zed's GPL crates (`editor`, `terminal`, `ui`, `workspace`, `markdown` and
their query files) are not read for this work, and no code is copied from any of them.

## 2. Programming model

### 2.1 Three models, and Uni's rules

A UI framework decides who owns the state, how input reaches the code that changes it, and when the
screen is redrawn. The three families, measured against Uni's rules (single owners, short-lived
views, owned closures that cannot change what they captured, no mutable globals, async on one
thread):

**Retained widget objects** (AppKit, UIKit, Android Views, Qt). A tree of long-lived widget objects,
each holding state and callbacks; the program mutates the tree. In Uni every widget would be a
`shared mut` object, parents and children would hold handles to each other (with `weak` for back
references), and every callback would be an owned closure capturing handles, since an owned closure
cannot change a captured variable (E0209). The program's state then lives in two places, the
model and the widget tree, kept in sync by hand. It works, but it is the model Uni's ownership makes
most expensive and least checkable.

**Immediate mode** (Dear ImGui, egui, and the earlier version of this proposal). The program owns
one state value; each frame `view(mut state)` describes the interface, and widgets return whether
they were activated (`if ui.button("+") { state.count += 1 }`). No callbacks, no second tree. Its
problems are known and two of them are fatal at Vitre's size. Layout: a widget is placed when it is
called, before its siblings exist, so flexbox (centring, `flex-grow`, wrapping) needs the previous
frame's sizes or a second pass, and popovers, z-order and hit-testing of overlapping layers need the
whole tree anyway. Identity: everything that persists inside a widget (scroll offset, caret,
animation) is kept by the library under an implicit id, so the state the program "owns" is half of
it. And in Uni specifically, nested containers written as trailing blocks do not compile: the block
uses the frame its call is changing (section 2.5).

**GPUI's hybrid.** GPUI keeps state in *entities* owned by one `App` and reached through
reference-counted handles; *views* are entities that render, each frame, to a fresh tree of
*elements*; the framework lays the tree out with Taffy, prepaints, paints into a scene and
hit-tests; event handlers are closures stored in elements for one frame, capturing weak entity
handles and given `&mut App` to update them. Element-level state that persists (scroll, hover) lives
in the window keyed by element id. It is the right architecture for a large, fast application, and
most of this design keeps it: trees rebuilt each frame, flexbox layout over the whole tree, a scene
of GPU primitives, retained per-element state keyed by identity, views cached when unchanged. What
does not carry over is the entity map: handles that give access only through a context, closures
capturing them, `update(cx, |this, cx| ...)` everywhere. In Uni those closures would be owned,
unable to change anything they captured, and every entity would be a `shared mut` object with
runtime alias checks. It is a Rust idiom built on `&mut App` threading, and Uni has better tools for
the same job.

### 2.2 The model: state, view, messages, update

The model keeps GPUI's rendering architecture and replaces its entities with the program's own
values and messages, as Elm and iced do:

- **State** is ordinary Uni values. The program owns them, usually as one struct whose fields are
  the state of each part of the interface. Nothing in the framework holds a reference to them.
- **`view(state, mut f): ui.El`** builds the frame: it reads the state (read-only) and calls methods
  on the frame `f` to make elements, nesting them, and returns the root. It changes nothing but the
  frame.
- **Messages** are values of a type the program declares, usually an enum. An element that reacts
  carries the message to send: `f.button("+", Msg.Increment)`. The frame stores it; nothing else
  is stored, and in particular no closure.
- The framework lays out, paints and hit-tests the tree. When input lands on an element with a
  message, that message is queued.
- **`update(mut state, msg)`** changes the state. It is the only place state changes, apart from
  text being edited (section 2.10).
- **The loop** is the program's own, in `async fn main`: build a frame, present it, wait for
  messages, handle them, repeat.

Async work fits the same shape: a task whose result is a message (section 2.6). The framework never
calls the program; the program calls the framework.

### 2.3 A counter

[ui/counter.uni](ui/counter.uni):

```uni
@experimental import ui

struct Counter {
    count: i64 = 0
}

enum Msg {
    Increment
    Decrement
}

fn update(mut s: Counter, msg: Msg) {
    match msg {
        Increment => s.count += 1
        Decrement => s.count -= 1
    }
}

fn view(s: Counter, mut f: ui.Frame<Msg>): ui.El {
    return f.column(ui.style().gap(12.0).padding(16.0), [
        f.text("Count: {s.count}", ui.style().text_size(20.0)),
        f.row(ui.style().gap(8.0), [
            f.button("-", Msg.Decrement),
            f.button("+", Msg.Increment),
        ]),
    ])
}

async fn main(): Result<void> {
    const win = ui.Window<Msg>.open(title: "Counter", width: 320.0, height: 160.0)?
    var state = Counter {}
    while win.is_open() {
        var f = win.frame()                 // reuses the last frame's memory
        const root = view(state, mut f)
        win.present(f, root)                // laid out and painted at the next refresh
        await win.wait()                    // a message, or a frame due for an animation
        while const msg = win.take() {
            update(mut state, msg)
        }
    }
}
```

What each line costs: `win.frame()` moves the frame's tables out of the window, with their capacity
from the last frame, so building allocates nothing in steady state. `f.text` copies the text into
the frame's arena (one bump allocation and a copy, freed all at once when the frame is replaced).
`ui.El` is an index into the frame's tables, a plain value. `ui.style()` returns a plain `Style`
struct; each method returns a changed copy, so styles chain, and can be constants and theme fields.
`present` takes the frame back. An idle program sits in `await win.wait()` and does nothing.

### 2.4 Who owns what

| Data | Owner | Lifetime |
|---|---|---|
| Program state | A local in `main` (or a value inside it) | The program's |
| Messages | The window's queue, then `update`, by move | Until handled |
| The frame being built (element tables, text arena, messages per element) | The window, lent to `view` by moving it out and back | One frame, memory reused |
| The last laid-out tree, for hit-testing, IME and accessibility queries | The window | Until the next `present` |
| Interaction state: hover, press, focus, scroll offsets, springs, selection in non-editable text | The window, keyed by element identity | While the element keeps appearing |
| Text and glyph caches, atlases, GPU buffers | The window and the renderer | Evicted when unused for a frame (text) or by size (atlases) |
| Text being edited, an editor buffer | A `ui.TextInput` or `editor.Buffer` handle in program state; the frame keeps a copy of the handle | Last handle |
| Tasks started by `update` | The window, optionally under a key | Until they finish or are cancelled |
| Native objects (NSWindow, CAMetalLayer, WKWebView) | Uni values whose `drop` releases them (section 5.1) | Their owner's |

There are no cycles to break and nothing for a collector to find: every arrow points from the window
or from `main` downwards.

### 2.5 Building a frame, and why children are lists

`view` gets the state read-only and the frame `mut`. Element constructors are methods on the frame
returning `ui.El`, and containers take their children as a list:

```uni
f.row(ui.style().gap(8.0), [
    f.button("-", Msg.Decrement),
    f.button("+", Msg.Increment),
])
```

The arguments are worked out in order (SPEC.md section 6), so the children are made, each a plain
index, before `row` runs. This compiles today against the stub. The earlier proposal's trailing
blocks do not: in `f.row() { f.text("x") }` the block uses `f` while the call changes it, and the
checker refuses it with E0208 ("`f` is changed by this call while a closure passed to it uses
`f`"). An implicit global context would avoid the error, but Uni has no mutable globals, and a
context made explicit is what design rule 4 asks for anyway.

Two consequences:

- **Conditional children** are `if ... { a } else { f.none() }`, or a `List<ui.El>` built with
  `push` in a loop and passed as the children.
- **Building that depends on layout** (only the visible rows of a list, a canvas that draws to its
  size) cannot be a callback the framework calls with the frame, because a `fn` type cannot have a
  `mut` parameter. Instead the frame answers from the last layout and the program loops:

  ```uni
  const visible = f.visible_rows("tracks", count: s.tracks.len, row_height: 44.0)
  var rows: List<ui.El> = []
  for i in visible.first..visible.end {
      rows.push(row(s.tracks[i], i, s.selected == Some(i), mut f))
  }
  f.list("tracks", count: s.tracks.len, row_height: 44.0, rows: rows)
  ```

  `present` lays the frame out at once. If the layout shows the guess was wrong (the window was
  resized, the list grew), that frame is not painted: `wait` returns at once with a frame due, the
  loop builds again with the new answer, and that frame is painted. Two builds in a row at most;
  the second one's guesses are accepted.

**Text in elements.** An element is a struct in the frame's tables, and a struct cannot hold a view
(SPEC.md section 10.3, rule 1), so `f.text(s.title)` copies the bytes into the frame's arena. The
cost is one copy of the visible text per frame, a few kilobytes for a full window; the shaping
cache is keyed by content, so shaping is not repeated. Large text that must not be copied (an
editor's buffer) is reached through a handle (section 2.10).

**Why `view` is read-only.** All changes happen in `update`, from messages, so a test can drive the
program with messages alone, `uni dev` can carry the state across a reload at one well-defined point,
and `view` can be run twice for one painted frame (above) or skipped for a cached subtree without
changing anything. Time enters `view` only through the frame: `f.spring(id, target)` returns where an
animation is now, which the window advanced before the frame began, so `view` stays a function of
the state and the frame.

### 2.6 Async work and messages

Uni's tasks already run on one thread, taking turns at each `await` (SPEC.md section 21). With the
event loop running on the main thread as a guest of the platform's run loop (section 5.3), the
program's `main`, its network I/O, its timers and the interface all share that thread, and the
interface needs no locks.

`update` is synchronous: an `async fn` cannot take `mut` parameters (E0705), and the state must not
change while a task waits. So `update` starts work and the work ends in a message:

```uni
async fn load_commands(): Msg {
    const list = await sidecar.commands()        // any async work
    return Msg.Palette(PaletteMsg.Loaded(list))
}

// in update:
win.task_keyed("palette-commands", () => load_commands())
```

- **`win.task(start)`** starts a task from a closure (`update` is not async, so it cannot call
  `load_commands()` itself, E0704) and queues its result as a message.
- **`win.task_keyed(key, start)`** cancels the task started earlier under the same key. This is the
  structural answer to a bug Vitre fixed by hand: a file read for tab A finishing after the user
  went A, B, A again and landing on the wrong tab. Keyed tasks make the stale result impossible:
  cancelling a task stops it at its `await` and its result never arrives.
- **Streams** (terminal output, a chat stream, sidecar events) are a task that sends on a channel
  the window listens to, and whose own result says the stream ended
  ([ui/terminal_stream.uni](ui/terminal_stream.uni)):

  ```uni
  async fn pump(own url: String, own out: Channel<String>): Msg {
      const ws = match await http.websocket(url, 5000) {
          Ok(ws) => ws
          Err(e) => return Msg.Ended("{e}")
      }
      while true {
          match await ws.receive() {
              Ok(Some(Text(t))) => out.send(t.copy())
              Ok(Some(Binary(_))) => {}
              Ok(None) => return Msg.Ended("closed")
              Err(e) => return Msg.Ended("{e}")
          }
      }
      return Msg.Ended("closed")
  }

  fn connect(win: ui.Window<Msg>, url: str) {
      const output = Channel<String>.new()
      win.listen(output, (t) => Msg.Output(t.copy()))
      const target = url.copy()
      win.task_keyed("terminal", () => pump(target.copy(), output))
  }
  ```
- **Worker threads.** CPU-heavy work (parsing a large file, laying out a graph, encoding a GIF)
  runs under `spawn` inside such a task: `return Msg.Parsed(await spawn(() => parse(text)))`. The
  thread rules (E0706) already keep interface values off workers.
- **C callbacks on other threads** (a display link, a WebKit completion handler) send on a
  `Channel`, which is safe from any thread and wakes the loop (SPEC.md section 14).

The window's messages are batched: `await win.wait()` returns when at least one message is waiting
or a frame is due, and the program handles every waiting message before building the next frame, so
a burst of terminal output costs one frame, not one per chunk.

### 2.7 Event handlers without closures

The message an element sends is a value stored in the frame. Plain messages (`Msg.Select(i)`,
`Msg.Toggle(id)`) are copied into the frame's tables and cost nothing to make. Events that carry
data the program needs take a function from the data to a message: `on_scroll: (y) => Msg.Scrolled(y)`,
`on_change: (v) => Msg.Volume(v)`. A closure that captures nothing becomes a function pointer and
allocates nothing (SPEC.md section 8.2); one that captures, such as `(v) => Msg.Rename(item.id, v)`,
allocates once per frame for each element that has it, which the documentation will say, and which
virtualised lists keep small.

Messages should carry identifiers, not data: `Msg.Open(index)` rather than
`Msg.Open(path.copy())`, so that building a frame allocates nothing for them.

### 2.8 Identity, keys and retained state

The framework needs to know that the button under the pointer this frame is the one that was there
last frame, to keep its hover and press state, a list's scroll offset, an animation's spring. Each
element's identity is the path of child positions from the root, with explicit keys replacing
positions where the program gives them: `key: item.id` on rows of a dynamic list, string ids such as
`"palette-rows"` on lists and springs. Retained state lives in typed tables in the window
(`hover`, `press`, `focus`, `scroll`, `spring`, `selection`), keyed by identity, and is dropped when
its element does not appear in a frame. There is no type-erased "any state" store: each kind of
retained state is a table the framework defines, so nothing needs a downcast.

Subtrees can be cached as GPUI caches views: `f.cached(key, version, ...)` reuses last frame's
elements, layout and scene for the subtree when `version` (a number the program bumps in `update`)
has not changed. It is an optimisation to add when a profile asks for it, not part of the model.

### 2.9 Components, and three more examples

A component is a struct, a message enum, an `update` and a `view`. Its parent keeps its state as a
field, wraps its messages in one variant, and gets back from its `update` what the parent must act
on. A reusable component's `view` is generic over the parent's message type and takes the
wrapping function:

```uni
pub fn view<M>(p: Palette, mut f: ui.Frame<M>, wrap: fn(PaletteMsg): M): ui.El { ... }

// in the parent's view:
view(s.palette, mut f, (m) => Msg.Palette(m.copy()))
```

`wrap` is a borrowed closure, called while the palette builds its elements and never stored. The
`.copy()` is there because a `fn` type's parameter is read-only; section 5.5 proposes `own` in `fn`
types, which removes it. Application-specific panels (most of Vitre) skip the wrapping and take the
application's `Frame<Msg>` directly.

**A list with selection** ([ui/selection.uni](ui/selection.uni)):

```uni
fn row(t: Track, i: i64, selected: bool, mut f: ui.Frame<Msg>): ui.El {
    const theme = f.theme()
    var style = ui.style().padding(8.0).radius(theme.radius)
    if selected {
        style = style.background(theme.accent)
    }
    return f.pressable(Msg.Select(i), style, key: i, children: [
        f.text(t.title),
        f.text(t.artist, ui.style().color(theme.muted)),
    ])
}

fn view(s: Library, mut f: ui.Frame<Msg>): ui.El {
    f.on_key(ui.Key.Up, Msg.Move(-1))
    f.on_key(ui.Key.Down, Msg.Move(1))
    const visible = f.visible_rows("tracks", count: s.tracks.len, row_height: 44.0)
    var rows: List<ui.El> = []
    for i in visible.first..visible.end {
        rows.push(row(s.tracks[i], i, s.selected == Some(i), mut f))
    }
    return f.column(ui.style().padding(12.0).gap(8.0), [
        f.list("tracks", count: s.tracks.len, row_height: 44.0, rows: rows, style: ui.style().grow()),
        f.row(ui.style().gap(8.0), [
            f.spacer(),
            f.button("Remove", Msg.Remove),
        ]),
    ])
}
```

**A text input** ([ui/todo.uni](ui/todo.uni)). The draft is a `ui.TextInput` handle in the state;
the field edits it directly, and `update` reads and clears it:

```uni
struct Todo {
    items: List<Item> = []
    draft: ui.TextInput = ui.TextInput.new("")
    next_id: i64 = 1
}

fn update(mut s: Todo, msg: Msg) {
    match msg {
        Add => {
            if !s.draft.is_empty() {
                s.items.push(Item { id: s.next_id, title: s.draft.text() })
                s.next_id += 1
                s.draft.clear()
            }
        }
        Toggle(id) => {
            for mut item in s.items {
                if item.id == id {
                    item.done = !item.done
                }
            }
        }
        Delete(id) => s.items.retain((item) => item.id != id)
    }
}

fn view(s: Todo, mut f: ui.Frame<Msg>): ui.El {
    const theme = f.theme()
    var rows: List<ui.El> = []
    for item in s.items {
        rows.push(f.row(ui.style().gap(8.0), key: item.id, children: [
            f.checkbox(item.done, label: item.title, on_toggle: Msg.Toggle(item.id)),
            f.spacer(),
            // An icon has no text, so `label` is a required argument: screen readers read it.
            f.icon_button("trash", label: "Delete {item.title}", on_click: Msg.Delete(item.id)),
        ]))
    }
    const left = s.items.iter().filter((item) => !item.done).count()
    return f.column(ui.style().gap(12.0).padding(16.0), [
        f.text("To do", ui.style().text_size(22.0)),
        f.row(ui.style().gap(8.0), [
            f.text_field(s.draft, placeholder: "New item", on_submit: Msg.Add),
            f.button("Add", Msg.Add),
        ]),
        f.column(ui.style().gap(4.0), rows),
        f.text("{left} left", ui.style().color(theme.muted)),
    ])
}
```

**A Vitre-like panel** ([ui/palette.uni](ui/palette.uni)): the command palette, with a search field
over a filtered, virtualised list, arrow keys, Enter and Escape, a keyboard footer, a glass popover
that blurs what is behind it and rises on a spring, and commands loaded by a keyed task when it
opens. Its `view`:

```uni
pub fn view<M>(p: Palette, mut f: ui.Frame<M>, wrap: fn(PaletteMsg): M): ui.El {
    const t = f.theme()
    // The popover fades and rises on a spring; with Reduce Motion it snaps.
    const shown = f.spring("palette", if p.open { 1.0 } else { 0.0 })
    if shown == 0.0 {
        return f.none()
    }
    f.on_key(ui.Key.Up, wrap(PaletteMsg.Move(-1)))
    f.on_key(ui.Key.Down, wrap(PaletteMsg.Move(1)))
    f.on_key(ui.Key.Enter, wrap(PaletteMsg.Confirm))
    f.on_key(ui.Key.Escape, wrap(PaletteMsg.Dismiss))

    const visible = f.visible_rows("palette-rows", count: p.matches.len, row_height: ROW)
    var rows: List<ui.El> = []
    for i in visible.first..visible.end {
        const c = p.commands[p.matches[i]]
        var style = ui.style().padding(8.0).radius(t.radius)
        if i == p.selected {
            style = style.background(t.accent)
        }
        rows.push(f.pressable(wrap(PaletteMsg.Pick(i)), style, key: i, children: [
            f.text(c.title),
            f.text(c.detail, ui.style().color(t.muted).text_size(12.0)),
        ]))
    }
    const body = if p.matches.len == 0 {
        f.text("No matching commands", ui.style().color(t.muted).padding(16.0))
    } else {
        f.list("palette-rows", count: p.matches.len, row_height: ROW, rows: rows, style: ui.style().height(300.0))
    }
    return f.popover(
        ui.style().width(576.0).radius(t.radius_large).background(t.popover),
        blur: 24.0 * shown,
        on_dismiss: wrap(PaletteMsg.Dismiss),
        children: [
            f.text_field(p.query, placeholder: "Search commands", on_change: wrap(PaletteMsg.QueryChanged)),
            body,
            f.row(ui.style().gap(12.0).padding(8.0), [
                f.text("↑↓ to move", ui.style().color(t.muted).text_size(12.0)),
                f.text("↵ to run", ui.style().color(t.muted).text_size(12.0)),
                f.text("esc to close", ui.style().color(t.muted).text_size(12.0)),
            ]),
        ],
    )
}
```

and the application around it handles the palette's outcome and starts the load:

```uni
fn update_app(mut s: App, msg: Msg, win: ui.Window<Msg>) {
    match msg {
        Palette(m) => {
            const was_open = s.palette.open
            match update(mut s.palette, m) {
                Run(i) => s.log.push("ran {s.palette.commands[i].title}")
                Nothing => {}
            }
            if s.palette.open && !was_open {
                win.task_keyed("palette-commands", () => load_commands())
            }
        }
    }
}
```

### 2.10 `shared` handles, and when to use them

The default is no handles: state is owned values, read by `view`, changed by `update`. Handles are
for data that something outside `update` must reach synchronously:

- **Text being edited.** The platform's input method asks, in the middle of a key press, for the
  selected range, the text around it and the rectangle of a character, and sends marked
  (composing) text that must be applied before its next question. Those calls come from AppKit,
  UIKit or GameTextInput into the window, not through the program's loop. So `ui.TextInput` is a
  handle to a `shared mut` value holding the text, the selections, the marked range and the undo
  history; the field edits it directly and sends `on_change` as a plain message afterwards.
- **Editor buffers.** The same, plus a buffer shown in two panes, and the editor element reading
  only the visible lines at paint time instead of the frame copying them.
- **Images and other large immutable data** shared between elements and frames: `shared Image`,
  whose handle copies cost a count update, not a decode.
- **Snapshots for worker threads.** An editor buffer is a persistent rope of `shared` chunks; a
  snapshot for a background parse is a handle, and the counts become atomic because the snapshot
  crosses to a worker (SPEC.md section 21).

A `shared mut` value changed through another handle while a view into it is in use stops the program
(SPEC.md section 15), so the framework never holds a view across a call into the program.

### 2.11 Live reload

`uni dev` (docs/live-reload.md) carries the state across a reload at a checkpoint. The loop gives it
the obvious place:

```uni
var state = dev.keep(App {})
while win.is_open() {
    ...
    while const msg = win.take() {
        update_app(mut state, msg, win)
    }
    dev.checkpoint(mut state)
}
```

Changing a `view` function takes effect at the next frame with everything in place: the thread
selected, the text typed, the scroll position (which the window keeps, keyed by identity). This is
the reason live reload was built before the interface work.

### 2.12 Accessibility in the model

Every element that a person can perceive has a role (button, text, list, row, text field, image,
group) and widgets set it themselves. Elements with no text require a label: `icon_button` and
`image` take `label` as a required argument, so leaving it out is an ordinary missing-argument
error, with no rule special to `ui` in the compiler. The laid-out tree carries the role, label,
value, state (selected, checked, expanded, disabled, focused) and the actions each element supports.
The window keeps it and answers the platform's accessibility queries from it, and an action from a
screen reader (press, increment, scroll, set value, focus) is turned into the same message the
pointer or keyboard would send. Tests find elements by role and label (section 3.9), which keeps
the labels honest.

## 3. Layers and modules

```
   program:   state, update, view                              (Uni)
 ─────────────────────────────────────────────────────────────────────
   ui.widgets  buttons, fields, lists, menus, dialogs, tabs…     (Uni)
   ui.editor   rope, selections, highlighting, editing           (Uni + tree-sitter)
   ui.term     VT parser, grid, rendering                        (Uni)
   ui.markdown document model and rendering                      (Uni + md4c)
 ─────────────────────────────────────────────────────────────────────
   ui core     Window, Frame, El, Style, identity, retained state,
               input routing, focus, keymap, animation, theming,
               accessibility tree, tests                         (Uni)
   ui.layout   flexbox                                           (Uni)
   ui.text     fonts, shaping, bidi, line breaking, wrapping,
               glyph cache and atlas                             (Uni + HarfBuzz, SheenBidi,
                                                                  libunibreak, FreeType/CoreText)
   ui.scene    primitives, layers, batching                      (Uni)
 ─────────────────────────────────────────────────────────────────────
   ui.gpu      Metal backend | Vulkan backend                    (Uni over Metal and Vulkan APIs)
   ui.platform macOS | iOS | Android | headless                  (Uni over Objective-C, JNI, NDK)
 ─────────────────────────────────────────────────────────────────────
   std apple   generated Objective-C bindings: Foundation, AppKit, UIKit,
               QuartzCore, Metal, CoreText, WebKit…              (Uni, generated)
   std jni     JNI on top of jni.h                               (Uni)
   runtime     event loop as guest of CFRunLoop / ALooper        (C, in runtime_async.h)
```

The module is one experimental module, `ui`, with submodules as files in the standard library
(`std/ui/*.uni`). A program writes `@experimental import ui`.

### 3.1 Platform

The platform layer is an interface the core calls, one implementation per system, each written in
Uni:

| Concern | What the core needs |
|---|---|
| Windows | Create, close, size and position, scale factor, full screen, title bar style (transparent, inset traffic lights for Vitre), minimum size, restoration, multiple windows, behind-window material |
| Run loop | Integration with the platform's loop (section 5.3); a frame clock from the display (CADisplayLink, AChoreographer) that runs only while something animates or a frame is due |
| Input | Pointer (move, buttons, modifiers, click count, pressure), scroll with phases and momentum, trackpad gestures (magnify, rotate, swipe), touch on iOS and Android, keys with physical and logical values, modifier changes, key repeat |
| Text input | The platform's IME protocol (NSTextInputClient, UITextInput, GameTextInput) answered from the focused `TextInput` handle: marked text, selected range, character rectangles, dictation, the emoji picker, autocorrect on mobile |
| Clipboard | Text, images, file URLs, custom types; reading lazily |
| Menus | The application menu bar on macOS (NSMenu, with standard editing roles), context menus native or drawn, the Dock menu |
| Cursor | Standard shapes, hide while typing |
| Appearance | Light or dark, accent colour, Reduce Motion, Reduce Transparency, Increase Contrast, text size, and changes to each |
| Accessibility | An adapter from the window's accessibility tree to NSAccessibility, UIAccessibility and Android's AccessibilityNodeProvider |
| Native views | Place a platform view (WKWebView, AVPlayerLayer, a Metal view of a simulator) at an element's rectangle, clip it, give and take its focus |
| System | Open URLs and files, reveal in Finder, file dialogs, drag and drop in and out, notifications, the app's lifecycle (activate, hide, background, terminate, memory warnings on mobile), safe areas and the keyboard on mobile |

### 3.2 Renderer

`view` builds elements; layout gives them rectangles; painting turns them into a **scene**, a flat
list of primitives in draw order. The scene is the boundary between the platform-free core and the
GPU, and it is what most rendering tests compare (section 3.9).

| Primitive | Holds | Drawn as |
|---|---|---|
| Quad | Bounds, background (solid colour or linear gradient), border widths and colour, corner radii, clip | One instanced draw; edges and corners by signed distance in the fragment shader |
| Shadow | Bounds, corner radii, blur radius, colour, inset or drop | Analytic Gaussian of a rounded rectangle (an error-function approximation), no blur pass |
| Path | Vertices from a path builder (lines, quadratic and cubic Béziers, arcs), fill colour or gradient | Rasterised to a coverage atlas with the GPU, then composited; used for icons, orbs, charts and the graph canvas |
| Underline | Bounds, thickness, colour, straight or wavy | For text decoration and diagnostics |
| Monochrome sprite | Glyph atlas tile, colour | Text and monochrome icons |
| Polychrome sprite | Colour atlas tile, corner radii, grayscale flag | Colour emoji, images, rasterised SVG |
| Surface | A platform texture (an IOSurface, an AHardwareBuffer) | Video, the simulator mirror |
| Backdrop blur | Bounds, corner radii, radius, tint, saturation | Splits the scene: everything before it is drawn to a texture, the region is blurred (dual Kawase, downsampled), tinted and composited, then drawing continues on top |

Layers (`push_layer`/`pop_layer` with a clip and an opacity) give stacking for popovers and
dialogs. Primitives are batched by kind in draw order, as GPUI's renderer does, so a typical frame
is a few dozen draw calls. Colours are blended as premultiplied alpha with source-over for both
colour and alpha: Vitre's vendored GPUI had to fix additive alpha, which made overlapping
translucent fills opaque in a transparent window, and the test for that comes along.

The backends share everything above the API calls: the scene, batching, atlas management and
uniform layout are Uni; the Metal and Vulkan backends each create pipelines, upload instance
buffers, record passes and present. Both read back the frame as RGBA for tests and for frosted
snapshots.

### 3.3 Text

| Piece | Choice |
|---|---|
| Font discovery and fallback | CoreText on macOS and iOS (`CTFontCreateForString` for fallback, system fonts including SF, user-installed fonts); `AFontMatcher` and the system font list on Android (API 29); fontconfig on Linux. Tests use only bundled fonts, so goldens do not depend on the machine |
| Shaping | HarfBuzz on every platform, so a line shapes the same on macOS, Android and in Linux CI, given the same font |
| Bidirectional text | SheenBidi (Apache-2.0, C): paragraph levels and runs, reordering per line |
| Line breaking | libunibreak (zlib licence) for break opportunities and grapheme clusters; wrapping in Uni over shaped advances |
| Rasterisation | CoreText on Apple systems (so text looks like the platform's: same hinting, weight and gamma), FreeType elsewhere, grayscale antialiasing with subpixel positioning (four horizontal positions per glyph) |
| Glyph atlas | In Uni: an A8 atlas for glyphs and a BGRA atlas for colour glyphs and images, shelf-packed, grown and evicted by use |
| Layout cache | Shaped runs keyed by text, font run and size, kept for the frame they were used in and the one before (as GPUI does), so steady-state frames shape nothing |
| Line layout | A line is runs of glyphs with positions; wrapping, alignment, truncation with ellipsis, tab stops, hit-testing (point to index), caret and selection rectangles, IME underlines, all in Uni |
| Rich text | Runs with font, weight, style, size, colour, background, underline, strikethrough, and inline boxes for chips and images, as Vitre's inline code chips and mention chips need |

### 3.4 Layout

**Flexbox written in Uni**, not a binding. The choice was between writing it and binding Yoga (C++
with a C API) or Taffy (Rust, no stable C API):

- Layout runs every frame over thousands of nodes and calls back into text measurement. In Uni it
  works directly on the frame's tables (style and result arrays indexed by `ui.El`), with no
  per-node C allocations and no callbacks crossing a language boundary with user data.
- It caches by identity across frames (a subtree whose style and constraints did not change keeps
  its sizes), which needs to know the framework's identities.
- The algorithm is specified by CSS Flexible Box Layout; what Vitre uses is a well-defined subset:
  row and column, wrap, grow, shrink and basis, align and justify (items, self, content), gap,
  padding and border, min and max sizes, aspect ratio, absolute positioning with insets, overflow
  clipping and scrolling, and measured leaves for text. Grid is left out at first; Vitre's equal
  card columns are flex.
- Taffy would bring a Rust toolchain into every build; Yoga brings a C++ library whose node tree
  must be kept in step with ours.

Yoga is used as a **test oracle**: a differential test builds random trees, lays them out with both,
and compares rectangles. It is linked only into that test. If the Uni implementation slips badly,
binding Yoga behind the same interface is the fallback.

Lengths are logical pixels as `f64` in the API, so `gap(12.0)` needs no conversion (Uni has none
implicitly, and a float literal is `f64`); the scene converts to `f32` device pixels, rounding edges
to the pixel grid as GPUI does.

### 3.5 Elements and widgets

**Elements**, the primitives the core paints: `row`, `column`, `stack` (children on top of each
other), `box`, `text` (rich text with runs), `image`, `icon`, `svg`, `canvas` (paths and quads drawn
by the program into its rectangle, from the last layout's size), `scroll`, `list` (virtualised:
uniform rows, and variable rows with measured heights and anchoring), `native` (a platform view),
`layer` (a new stacking context: popovers, tooltips, dialogs, with focus trapping and outside-click
dismissal), `spacer`, `divider`, `none`.

**Widgets**, built from elements in Uni, the first set chosen by what Vitre uses from
gpui-component:

| Group | Widgets |
|---|---|
| Actions | Button (variants: primary, ghost, outline; sizes), icon button, toggle, segmented control, link |
| Choice | Checkbox, radio, switch, select, combo box, slider, stepper |
| Text | Label, text field, text area, search field, number field, rich text view with selection |
| Collections | Virtual list, tree (the file explorer), table with resizable columns, tabs, accordion, breadcrumb |
| Overlays | Popover, menu and context menu, tooltip, dialog, sheet, notification toasts, hover card |
| Structure | Sidebar, split view with draggable dividers, dock with tab strip, title bar, status bar, settings page layout |
| Feedback | Progress bar, spinner, skeleton, badge, avatar |
| Large | Editor (`ui.editor`), terminal (`ui.term`), Markdown view (`ui.markdown`), diff view, chart and plot (for Vitre's inline visuals), command palette family |

### 3.6 Animation

Animations are retained state the frame reads:

- `f.spring(id, target, spring)` returns the current value of a damped spring moving toward
  `target`. The window advances every live spring before the frame starts, from the display's
  timestamp, and keeps asking for frames until each settles. A spring keeps its velocity when its
  target changes mid-flight, which is what makes interrupted transitions look right.
- `f.tween(id, target, duration, curve)` for fixed-duration easing.
- `f.measured(id)` returns an element's size from the last layout, so content can animate to its
  natural height (Vitre's dialogs animate width and measured body height; its dock and sidebar keep
  their content while sliding).
- Reduce Motion makes springs and tweens arrive at once; the program does nothing for it.
- A window that is hidden or occluded stops advancing animations and asks for no frames.

The display link runs only while something animates, a frame was requested, or a task needs a
redraw; at rest nothing runs.

### 3.7 Theming

A theme is a plain Uni struct of semantic tokens (background, foreground, muted, accent, primary,
danger, border, popover, sidebar, and their paired foregrounds), radii, spacing steps, and font ids
registered with the window. It is a plain value, so `f.theme()` returns a copy. The program sets it
(`win.set_theme(t)`), usually choosing light or dark from the appearance the platform reports, and
can load it from JSON with `std json` (Vitre's `themes/vitre.json` maps directly). Styles derived
from the theme are functions returning `ui.Style` (`card(t)`, `toolbar_button(t)`), not a cascade:
the only inherited properties are the text ones (font, size, weight, colour, line height), which flow
down the element tree as in CSS and GPUI. Glass is a theme concern too: surface tokens carry an
alpha that follows the user's transparency setting, computed as Vitre's `glass.rs` does.

### 3.8 Input, focus and the keymap

Pointer input is hit-tested against the laid-out tree, topmost layer first, honouring clips. Focus
is an element identity the window keeps; `win.focus(id)` moves it from `update`, Tab and
Shift-Tab follow tab order, a layer traps focus while open and gives it back when closed. Keys go to
the keymap before the focused element's own handlers, as in GPUI: a binding maps a chord (`cmd-k
cmd-s`) in a key context (`Editor`, `Terminal`, `Palette`, set by elements with `f.key_context`) to
an action name, and elements map action names to messages with `f.on_action("editor::save",
Msg.Save)`. Bindings are data, loaded from JSON and editable at run time, which Vitre's settings
need. Unbound keys reach the focused element (`f.on_key`) and then the text input.

### 3.9 Testing

`ui.testing` runs a window with the headless platform, in-process, inside a `test` block:

```uni
fn draw(t: ui.testing.Window<Msg>, s: Counter) {
    var f = t.frame()
    const root = view(s, mut f)
    t.present(f, root)
}

test "the counter counts" {
    const t = ui.testing.Window<Msg>.new(width: 320.0, height: 160.0)
    var state = Counter {}
    draw(t, state)
    t.click(role: ui.Role.Button, label: "+")
    while const msg = t.take() {
        update(mut state, msg)
    }
    draw(t, state)
    t.expect_text("Count: 1")
    t.expect_png("golden/counter.png")
}
```

- **Messages**: the cheapest tests feed messages to `update` and check the state, no window needed.
- **Interaction**: `click`, `type_text`, `press("cmd-k")`, `scroll`, `drag`, `compose` (marked text,
  as an input method sends it) against elements found by role and label, or by id.
- **Time**: the test window's clock moves only when the test says (`t.advance(ms: 16)`), so springs
  and debounces are deterministic.
- **Layout snapshots**: the rectangle of every element with an id, as text.
- **Scene snapshots**: the scene's primitives as text, rounded to device pixels. Exact, readable in a
  diff, and the same on every platform, so most rendering tests are these.
- **Accessibility snapshots**: the tree of roles, labels and states.
- **Pixels**: the Vulkan backend on Mesa's software Vulkan (lavapipe) renders to a PNG compared with
  a golden, with a per-channel tolerance and a maximum count of differing pixels. The Mesa version
  is pinned in CI. `UNI_UPDATE_GOLDEN=1` rewrites goldens. On macOS CI the same tests render with
  Metal against their own goldens, and against the Linux ones with a wider tolerance.

`uni test` runs each test in a process of its own (SPEC.md section 20), which suits this: no window
or GPU state leaks between tests.

### 3.10 What is Uni and what is C

| Part | Uni | Bound C library or system API |
|---|---|---|
| Element tree, frames, identity, retained state, input routing, focus, keymap | All | |
| Layout | All (flexbox) | Yoga, in one differential test only |
| Text | Caches, line layout, wrapping, hit-testing, selection, glyph atlas packing | HarfBuzz (shaping), SheenBidi (bidi), libunibreak (breaks), CoreText (Apple raster and fonts), FreeType (raster elsewhere), fontconfig (Linux fonts) |
| Scene and renderer | Scene, batching, atlases, pass structure, both backends' logic | Metal (through Objective-C), Vulkan (C, through the loader) |
| Shaders | Written once in GLSL | glslang and SPIRV-Cross at build time (section 5.9) |
| Images | Caching, scaling, atlas upload | stb_image (PNG, JPEG, GIF), libwebp, an SVG rasteriser (plutosvg or nanosvg; section 8) |
| Platform layers | All, over generated bindings | AppKit, UIKit, QuartzCore, WebKit, Foundation (Objective-C runtime); Android NDK and JNI; GameTextInput (C, from the Android Game Development Kit) |
| Accessibility | Tree, diffing, actions | Platform protocols only |
| Editor | Rope, selections, multi-cursor, undo, folding, vim mode, highlighting spans | tree-sitter and its grammars (C) |
| Terminal | VT parser, grid, scrollback, selection, rendering | |
| Markdown | Document model, incremental re-parse of streams, rendering | md4c (C, CommonMark with tables, task lists, strikethrough, autolinks) |
| Diff | Myers and histogram diff, intra-line refinement | |
| PNG encoding for tests | All (with `std compress`) | |

## 4. Platforms

| | macOS | iOS | Android | Headless Linux |
|---|---|---|---|---|
| Role | First target (Vitre) | Second | Third | Tests and CI |
| Windowing | AppKit: NSApplication, NSWindow, an NSView subclass defined in Uni | UIKit: UIApplication, UIWindowScene, a UIView subclass | GameActivity (AGDK) with a native window | An offscreen surface of a given size and scale |
| GPU | Metal on a CAMetalLayer | Metal on a CAMetalLayer | Vulkan 1.1 | Vulkan on Mesa's lavapipe, read back to PNG |
| Frame clock | CADisplayLink from the view (macOS 14) | CADisplayLink | AChoreographer | The test's clock |
| Text | HarfBuzz + CoreText | HarfBuzz + CoreText | HarfBuzz + FreeType, AFontMatcher | HarfBuzz + FreeType, bundled fonts |
| IME | NSTextInputClient | UITextInput | GameTextInput (C) over the Java IME | Simulated composition |
| Clipboard | NSPasteboard | UIPasteboard | ClipboardManager through JNI | In memory |
| Accessibility | NSAccessibility elements | UIAccessibility elements | AccessibilityNodeProvider through a small Java class and JNI | Tree snapshots |
| Run loop | CFRunLoop (section 5.3) | CFRunLoop | ALooper | Uni's own loop |
| Glass | NSVisualEffectView behind the Metal layer for behind-window blur (NSGlassEffectView where the system has it); in-window blur in the renderer | In-window blur only | In-window blur; window background blur where the system offers it (API 31) | In-window blur |
| Embedded views | WKWebView, AVPlayerLayer, NSView | WKWebView, UIView | android.webkit.WebView through JNI (later) | Placeholders |
| Packaging | `.app`, signed, notarised | `.app`, `.ipa`, provisioning profile | `.apk`, `.aab`, signed | None |
| Build host | macOS (Xcode command-line tools) | macOS (Xcode and its SDK) | Linux or macOS with the NDK | Linux |

Notes per platform:

- **macOS.** Minimum macOS 14, for the view's CADisplayLink (CVDisplayLink is deprecated). The window has a transparent title bar with the traffic lights inset, as
  Vitre draws its own chrome. Metal layer opaque or not depending on glass; NSVisualEffectView sits
  below it, the arrangement Vitre's `glass.rs` settled on after GPUI's private-layer approach broke
  across releases. Native views (WKWebView) are subviews above the Metal layer, so drawn content
  cannot overlap them; Vitre already designs around this (embedded views release focus to pickers,
  popovers avoid them).
- **iOS.** The same Metal and CoreText code; UIKit replaces AppKit. Touch and gestures (tap,
  long-press, pan with momentum, pinch) replace pointer input; safe areas and the software keyboard
  become layout inputs; the app lifecycle (background, memory warnings, state restoration) becomes
  messages. No processes may be started, and libraries cannot be loaded at run time, which matters
  to the standard library (section 5.8).
- **Android.** GameActivity rather than NativeActivity because NativeActivity has no usable IME:
  GameActivity comes with GameTextInput, a C API over the Java input connection, and handles insets
  and configuration changes. Its Java part ships with the standard library as a prebuilt `.dex`, so
  a Uni program needs the SDK's build tools and the NDK, not Gradle. Android has required Vulkan 1.1
  of new 64-bit devices since Android 10, and Android 10 (API 29) is the minimum: it has AFontMatcher and
  AChoreographer's 64-bit callbacks. Rendering and text are the headless backend's, so most of
  Android's risk is retired in Linux CI before an emulator is involved.
- **Headless Linux.** The same core with a platform implementation that has no screen: a window is
  an offscreen Vulkan image of a given size and scale factor, input is injected by tests, the clock
  is the test's. Mesa's lavapipe implements Vulkan on the CPU, so this runs on any CI machine and
  exercises the very pipelines Android uses.

## 5. Language and tooling features needed

### 5.1 Objective-C interop

Every Apple API the framework needs (AppKit, UIKit, Metal, QuartzCore, CoreText's object parts,
WebKit) is Objective-C, reached by sending messages through the runtime. Decision 0012 made the
runtime's C functions callable (`objc_msgSend` as an `extern fn`, `extern struct` for `CGRect`), but
calling `objc_msgSend` by hand, with a cast to the exact function type for each selector, is how
bugs and undefined behaviour get in. The proposal is a small set of declarations the compiler turns
into exactly that C, and a generator that writes them from Apple's headers.

**Declaring classes and protocols.**

```uni
extern objc class NSView: NSResponder {
    fn alloc(): NSView                                    // a class method: no `self`
    fn initWithFrame(own self, frame: c.CGRect): NSView
    fn bounds(self): c.CGRect
    fn setWantsLayer(self, wants: bool)
    fn addSubview_positioned_relativeTo(self, view: NSView, place: i64, other: NSView?)
    fn window(self): NSWindow?
}

extern objc protocol NSWindowDelegate {
    @optional
    fn windowShouldClose(self, sender: NSWindow): bool
}
```

- **Selectors** come from the method name: a method with no parameters is its name; with
  parameters, each `_`-separated part gets a colon, so `addSubview_positioned_relativeTo` is
  `addSubview:positioned:relativeTo:` (the convention Vitre's Rust bindings use).
  `@selector("...")` overrides it where a name does not map.
- **Sending.** A call `view.bounds()` compiles to a call of `objc_msgSend` cast to the exact C
  function type, `CGRect (*)(id, SEL)`, with the selector registered once and cached. On x86_64 a
  struct result larger than 16 bytes goes through `objc_msgSend_stret`, as the ABI requires; on
  arm64 it does not. The compiler knows each struct's size, so it picks.
- **Calls need `unsafe`**, as C calls do: the compiler cannot check that the object responds, that
  the method is called on the right thread, or that a delegate outlives its use. The `std apple`
  wrappers and the `ui` platform layers keep this inside; programs do not see it.
- **Ownership.** A value of an `extern objc class` type is a strong reference, one word: moving it
  moves the reference, dropping it calls `objc_release`, and `.copy()` retains (a type with `drop`
  and its own `copy`, SPEC.md section 10.7). Parameters are borrowed (+0). Results follow Cocoa's
  conventions: methods of the `alloc`, `new`, `copy`, `mutableCopy` and `init` families return a
  reference the caller owns; others return an autoreleased one, which the generated call retains
  with `objc_retainAutoreleasedReturnValue`, so every result in Uni is owned. `init` methods consume
  `self` (`own self`). `objc.Weak<T>` uses `objc_storeWeak` and `objc_loadWeakRetained`. The rule is
  ARC's, applied by the compiler, with no ARC in the C compiler.
- **Nullability.** A result or parameter the headers mark `_Nullable`, or leave unmarked, is
  optional (`NSWindow?`); `_Nonnull` is not. Sending to `nil` is legal in Objective-C, but a Uni
  optional must be unwrapped first, which is the point.
- **Autorelease pools.** The run loop integration drains a pool every turn; `objc.autoreleasepool {
  ... }` (a trailing block, borrowed) drains one around a loop that makes many temporary objects.
- **Exceptions.** An Objective-C exception reaching Uni frames ends the program, as a panic does: an
  uncaught-exception handler reports it. The APIs the framework uses throw only on programmer
  errors.

**Defining classes in Uni.** The framework must subclass NSView (to receive events and implement
NSTextInputClient), define delegates (window, application, WKNavigationDelegate,
WKScriptMessageHandler) and menu targets.

```uni
objc class UniView: NSView, NSTextInputClient {
    window: ui.WindowRef                      // a Uni field, stored in the object

    @selector("keyDown:")
    fn key_down(self, event: NSEvent) {
        self.window.key_event(event)
    }

    fn hasMarkedText(self): bool {
        return self.window.input().has_marked()
    }
}
```

- The compiler registers the class when the program starts (`objc_allocateClassPair`,
  `class_addMethod` with type encodings computed from the Uni types, `class_addProtocol`,
  `objc_registerClassPair`). Each method's implementation is a small C function with Objective-C's
  `(self, _cmd, ...)` convention that finds the Uni fields and calls the Uni method, the same bridge
  `@export fn` uses.
- The Uni fields live in one instance variable holding a pointer to a Uni struct, made by the
  class's initialiser and dropped in a generated `dealloc` before calling the superclass's.
- AppKit calls back into an object while one of its methods is running (`keyDown:` calls
  `interpretKeyEvents:`, which calls `insertText:` on the same view). So the fields behave like a
  `shared mut` value's: any method may read and change them, and a change while a view into them is
  in use stops the program (SPEC.md section 15).
- Protocol conformance is checked: every required method of the protocols listed must be defined,
  with the declared types.

**Blocks.** WebKit, AppKit's event monitors, Metal's completion handlers and `dispatch` take blocks.
`extern block(A, B): R` is the type of an Objective-C block, as `extern fn(A, B): R` is a C function
pointer's. An owned closure becomes one where one is expected: the compiler builds a block literal
whose captured data is the closure, with an invoke function for the signature and copy and dispose
helpers that move and drop the closure, and copies it to the heap with `_Block_copy`. Apple calls
completion handlers on queues of its choosing, so a closure made into a block may capture only what
a spawned closure may (E0706): `Channel` and `Mutex` handles, owned data. Its usual job is to send a
message to the window.

**Generating the bindings.** `uni objc-bindgen` reads clang's JSON AST of a framework's headers (the
same way `cimport.rs` reads C headers) and writes `extern objc` declarations, with nullability,
availability and the `NS_SWIFT_UI_ACTOR` main-thread marks turned into attributes. The output is
ordinary Uni, checked into the standard library (`std/apple/appkit.uni` and so on), reviewed, and
regenerated when the SDK changes. Generating on demand from headers at compile time, as Swift does,
would put a large importer into the compiler and make the API invisible; checked-in output keeps
the compiler small and the API greppable.

**Testing on Linux.** GNUstep's libobjc2 (MIT) implements the same runtime functions
(`objc_msgSend`, class creation, blocks, the ARC entry points) on Linux. The interop's compiler
tests run against it in Linux CI, with small classes defined in Objective-C test files; macOS CI
repeats them against Apple's runtime.

### 5.2 JNI interop for Android

Android's IME, clipboard, accessibility, WebView and intents are Java. The C side of JNI is a
header, `jni.h`, and after decision 0012 it can almost be used directly: `JNIEnv` is a pointer to a
table of function pointers, which now map to `extern fn` types. The exceptions are the variadic
entries (`CallObjectMethod(env, obj, id, ...)`), which are E0603; the `...A` entries taking a
`jvalue` array (`CallObjectMethodA`) cover the same ground and are not variadic.

`std jni` wraps it:

- `jni.Env` for the current thread (attached on first use, detached at thread exit through a
  thread-local destructor), with `find_class`, `method`, `static_method`, `field`,
  `call_object(obj, method, [jni.Value])` and its typed siblings, `new_string`, `string_text`.
- References as Uni types with `drop`: `jni.Local` (deleted when dropped, so loops do not overflow
  the local reference table) and `jni.Global` (with `DeleteGlobalRef`, safe to keep in state and to
  send between threads).
- Java exceptions checked after every call and turned into `Result` errors.
- Native methods registered with `RegisterNatives` from Uni function pointers, or exported by name
  with `@export("Java_...")`, which decision 0012 already provides.
- Method signatures written as strings (`"(Ljava/lang/String;)V"`) at first; a generator from
  `.class` files, like the Objective-C one, if the hand-written list grows.

The Java side is a few small classes shipped prebuilt (the GameActivity subclass, an
AccessibilityNodeProvider that asks native code, a clipboard helper), so programs contain no Java
of their own. JNI is tested on Linux against a desktop JVM through `JNI_CreateJavaVM`, which needs
no device.

### 5.3 The event loop inside the platform's run loop

Uni's scheduler owns its thread: it runs ready tasks, then sleeps in `epoll_wait` (Linux) or
`poll` (elsewhere) until a socket is ready, a timer is due, or another thread writes to its wake
pipe (`runtime_async.h`). AppKit and UIKit own the main thread in the same way, in CFRunLoop, and
nest it during window resizing, menu tracking and modal dialogs; Android's main thread is an
ALooper. One of the loops must be the guest. It has to be Uni's: an application cannot replace
CFRunLoop, and pumping AppKit events from outside freezes during those nested loops.

The runtime gains a **guest mode**:

- `uni_loop_turn()`: run every ready task and finish the I/O that is ready, without sleeping.
- `uni_loop_fd()`: one descriptor that becomes readable when Uni has I/O or a wake-up (the epoll
  descriptor on Linux and Android; a kqueue on Apple systems, replacing `poll` there).
- `uni_loop_deadline()`: milliseconds until the next timer, or none.

The hosts:

- **macOS and iOS.** A CFFileDescriptor on the loop's descriptor calls `uni_loop_turn` when Uni has
  work; a CFRunLoopTimer is set to the next deadline after every turn; another thread's wake-up
  writes to the descriptor and so wakes CFRunLoop too. Sources are added in the common modes, so
  tasks keep running while a window is resized or a menu is open. An autorelease pool wraps each
  turn.
- **Android.** `ALooper_addFd` on the epoll descriptor itself, which is pollable, plus a timerfd for
  deadlines.
- **Linux headless and `uni test`.** Uni's own loop, unchanged.

`main` starts differently with `ui`: the runtime calls `NSApplicationMain`, `UIApplicationMain` or
the GameActivity entry point, and starts the program's `async fn main` as a task when the
application has finished launching. From the program's side nothing changes: `main` is async code
on the main thread, as before. `uni dev`'s checks for new code hook into the same turn.

### 5.4 Main-thread rules

AppKit and UIKit objects may be used only on the main thread, and Metal presentation, IME and
accessibility calls arrive there. Most of the rule falls out of rules Uni has:

- All async code runs on the thread that runs `main`, which with `ui` is the process's main thread.
  So `view`, `update` and every task are main-thread code by construction.
- Spawned closures and worker threads are not, and the thread rules already keep interface values
  away from them: a `ui.Window` holds `shared mut` state and closures, which E0706 refuses to send.
- What is left is C calling in. `@main_thread` on a function or an `extern objc` method (the
  bindings generator sets it from the headers' main-actor marks) means it may be called only from
  main-thread code: async code, `main`, other `@main_thread` functions, and methods of `objc class`
  declarations, which AppKit calls on the main thread. Calling one from a spawned closure is an
  error in the E07xx range. An `@export fn` called by C from an unknown thread must say
  `@main_thread` to call one, and a debug build checks `pthread_main_np()` (or `gettid() ==
  getpid()` on Android) when it is entered.

### 5.5 Smaller changes the examples ran into

Writing the examples against the stub, with today's compiler, found five rough edges. None blocks
the framework; each makes interface code shorter or cheaper.

1. **Moving parts out of a matched message.** `update` would like to take a message by `own` and
   move its payload into the state: `Loaded(commands) => p.commands = commands`. Today that is
   E0303 ("`commands` is a view of data owned elsewhere"), even for an `own` parameter, so the
   palette example copies the list. Proposal: a `match` on an owned local that is not used
   afterwards may move the parts its arms bind, as a `match` on a temporary may (SPEC.md section
   10.2) and as a field may be moved out of a local.
2. **`own` and `mut` parameters in `fn` types.** A `fn(T): R` parameter is read-only, so a wrapping
   function `(m) => Msg.Palette(m)` must copy `m` (E0303), and `fn(mut Frame<M>, i64): El` cannot
   be written at all (E0001), which is why rows are built in a loop. Proposal: `fn(own T): R` and
   `fn(mut T): R` types, with the same rules as named parameters, and named functions with such
   parameters usable as values of those types (lifting part of E0139).
3. **Channels of a type parameter.** Generic code cannot make a `Channel<M>` (E0706, "a `Channel<M>`
   cannot hold `M`"), so the window cannot make the channel its messages arrive on. Proposal: treat
   sending like keeping and copying in SPEC.md section 11: generic code that sends values of `T` to
   another thread can only be given a type that is safe to send, and the error points at the call
   that gives the type argument.
4. **List literals given to read-only slice parameters.** `f.row(style, [a, b, c])` makes a `List`
   on the heap for the call. The callee cannot keep it, so the compiler can put it on the stack.
   This is an optimisation, invisible in the language.
5. **Integer literals for floats.** `gap(12)` is E0101 and must be written `gap(12.0)`. Using `f64`
   in the API (section 3.4) keeps the `.0` the only cost; letting an integer literal stand where a
   float is expected would remove it. This one is an open question (section 8), since "no implicit
   numeric conversions" is a design rule, and a literal's type is arguably not a conversion.

Generic interfaces (`interface App<M>`), designed but not built (SPEC.md section 11), are **not**
needed: the program's own loop replaces the `ui.run(app)` entry point that would have required one.

### 5.6 Native code in packages

The framework links C and C++ libraries (HarfBuzz is C++; tree-sitter grammars are C) that do not
exist on iOS or Android as system libraries, and Apple frameworks. `import c "x.h" link "x"` links an
installed library; it is not enough. Proposal, in `uni.toml`:

```toml
[native]
sources = ["vendor/harfbuzz/src/harfbuzz.cc", "vendor/tree-sitter/lib/src/lib.c"]
include = ["vendor/harfbuzz/src", "vendor/tree-sitter/lib/include"]
defines = ["HB_NO_MT"]

[native.target.macos]
frameworks = ["AppKit", "Metal", "QuartzCore", "CoreText", "WebKit"]

[native.target.android]
libraries = ["android", "log", "vulkan"]
```

C, C++ (`.cc`, `.cpp`) and Objective-C (`.m`, for the rare shim) sources are compiled with the
target's C compiler, cached per target and flags in the build cache, and linked. The standard
library's `ui` uses the same mechanism for its vendored libraries, so a program that imports `ui`
needs no libraries installed, on any target.

### 5.7 App bundles and signing: `uni build --app`

`uni build --app` packages a program for its target, from an `[app]` table:

```toml
[app]
name = "Vitre"
id = "dev.vitre.app"
version = "0.1.0"
icon = "assets/icon.png"            # converted to .icns, asset catalogue or mipmaps
resources = ["assets", "sidecar"]   # copied in

[app.macos]
minimum = "14.0"
entitlements = "macos.entitlements"
sign = "Developer ID Application: …"   # default: ad-hoc ("-")
hardened_runtime = true
info = { NSMicrophoneUsageDescription = "…" }

[app.ios]
minimum = "16.0"
profile = "ios/dev.mobileprovision"

[app.android]
minimum = 29
permissions = ["android.permission.INTERNET"]
keystore = "android/release.jks"        # default: the debug keystore
```

- **macOS**: `Name.app/Contents/{MacOS, Resources, Info.plist}`, signed with `codesign`, nested
  executables first (Vitre embeds a Node runtime and its sidecar), with the hardened runtime and
  entitlements; `--notarize` submits with `notarytool` and staples the ticket; `--dmg` makes a disk
  image.
- **iOS**: a `.app` for the simulator (ad-hoc signed) or a device (signed with the identity and
  provisioning profile, entitlements taken from the profile), and `--ipa`.
- **Android**: an APK: `lib/arm64-v8a/libmain.so`, the prebuilt `classes.dex`, a manifest generated
  from `[app.android]`, resources compiled with `aapt2`, aligned with `zipalign` and signed with
  `apksigner`; `--aab` for the store.
- `uni run --app` builds, installs and launches: open the app on macOS, `simctl` on the iOS
  simulator, `adb` on Android, streaming its output back.

### 5.8 Cross-compiling to iOS and Android

`compiler/src/toolchain.rs` refuses both today ("Uni cannot build for Android", "of Apple's systems it
builds only for macOS"). The changes:

- **Targets**: `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `x86_64-apple-ios-sim`;
  `aarch64-linux-android`, `x86_64-linux-android` (the emulator), with the API level from
  `[app.android] minimum`. `Target.os` gains `ios` and `android`.
- **C compilers**: for iOS, `xcrun --sdk iphoneos clang` (or `iphonesimulator`) with
  `-mios-version-min`; Apple's SDKs exist only on macOS, so iOS builds need a Mac. For Android, the
  NDK's `aarch64-linux-android29-clang`, found through `ANDROID_NDK_HOME` or the SDK's `ndk/`
  folder, on Linux or macOS. zig is not used for either: it can compile for iOS but cannot link
  against Apple's frameworks without the SDK, and the NDK is what Android supports.
- **The runtime**: Android is Linux with bionic, so the epoll loop works; `pthread_cancel` and some
  `getaddrinfo` behaviour differ. On iOS, starting processes is not allowed (`os.process` becomes an
  error naming the platform) and libraries cannot be loaded at run time, so the standard library
  modules that `dlopen` today (TLS through OpenSSL, zlib, SQLite; `toolchain::dlopen_needs`) link
  statically there, or use the system's own (zlib and SQLite are in the iOS SDK; TLS through
  Network.framework or a vendored OpenSSL is an open question). macOS app bundles have the same
  question for TLS: the system offers no OpenSSL to load.
- **Tests**: `uni test --target aarch64-linux-android` runs on a connected device or emulator over
  `adb`; iOS tests run on the simulator through `simctl`.

### 5.9 Shaders at build time

The renderer has about eight pipelines (quads, shadows, underlines, path rasterisation, path
compositing, monochrome sprites, polychrome sprites, surfaces) plus the blur passes. They are written
once in GLSL (Vulkan dialect), compiled to SPIR-V with glslang, and translated to Metal Shading
Language with SPIRV-Cross. The generated SPIR-V and MSL are checked into the standard library, with a
CI check that regenerating changes nothing (Vitre's contracts drift gate, applied to shaders), so
programs need no shader tools. When building a macOS or iOS app, `uni build --app` compiles the MSL
to a `.metallib` with Xcode's `metal` tool; in development, without the tool, Metal compiles the MSL
source at start-up. Programs' own shaders (for a custom canvas) are left for later. If SPIRV-Cross's
MSL is not good enough for a pipeline (the blur, which may want Metal's tile memory), that one
pipeline is written by hand in MSL as well.

## 6. What Vitre needs

### 6.1 The editor

Vitre's editor today is gpui-component's input (a `ropey` rope, a tree-sitter highlighter) with
Vitre's additions: line commands, language-aware comments, a diff gutter, block overlays,
completions, signature help, hover, references, rename previews, semantic tokens, snippets,
simultaneous selections, a vim layer, search and replace, and a debugger's breakpoints and current
line. `ui.editor` provides the base; Vitre's language features stay Vitre code.

- **Rope**: a B-tree of text chunks (about 1 KB each), each node summarising bytes, characters,
  UTF-16 units (language servers count in them), line breaks and the position of the last line.
  Nodes are `shared`, so the tree is persistent: an edit copies the path to the changed leaf, and a
  snapshot for a background parse is a handle, cheap to take and safe to send. The idea is
  GPUI's sum tree; the code is new.
- **Selections**: a sorted list of ranges with a head and an anchor, merged when they overlap; every
  edit applies to all of them. Multi-cursor falls out of this, so it is in from the start, not
  added.
- **Anchors**: positions that survive edits (diagnostics, breakpoints, search results, review
  comments), stored as an offset and a bias and moved by each edit's ranges.
- **Undo**: transactions of edits with the selections before and after, grouped by time and kind.
- **tree-sitter through C**: `ts_parser_parse` with a `TSInput` whose read callback walks the rope's
  chunks (the user-data pattern of decision 0012), on a worker with a snapshot; `ts_tree_edit` for
  incremental re-parses; highlight queries run with a byte range limited to the visible lines, on
  the main thread. Grammars are C sources compiled into the program (section 5.6). Highlight queries
  come from gpui-component's Apache-2.0 set and the grammars' own repositories, never from Zed's GPL
  query files.
- **Display**: soft wrap, folds and inlays as a display map over the buffer; only visible lines are
  shaped, cached by line content and style.
- **Input**: the editor element is a `TextInput`-style handle the IME queries directly, with the
  text near the caret, not the whole buffer.

### 6.2 The terminal

The PTY stays in the sidecar, and the app parses the byte stream it sends, as Vitre does today with
`alacritty_terminal` used without a PTY.

- **Parser**: a VT500-series state machine in Uni (the published DEC parser state diagram that
  `vte` also implements), written from the specification: CSI, OSC (titles, OSC 8 hyperlinks, OSC
  52), DCS passthrough, UTF-8.
- **Grid**: rows in a ring buffer with scrollback, cells holding a character (and a grapheme
  extension index), foreground, background and flags; wide characters; the alternate screen; scroll
  regions; tab stops; cursor styles; bracketed paste and the mouse reporting modes; reflow on
  resize.
- **Rendering**: one background quad per run of equal background, text shaped per run of equal
  style with the monospace font, cached by row content; the cursor and selection as quads.
- **Tests**: byte streams in, grid snapshots out, on Linux, including the escape-sequence suites the
  terminal community publishes, where their licences allow; the IME and link detection Vitre lacks
  today come with `TextInput` and the hyperlink parser.

### 6.3 The browser preview: WKWebView

A `ui.web.WebView` (`native` element plus a wrapper) on macOS and iOS, over generated WebKit
bindings: create with a WKWebViewConfiguration (user scripts, a script message handler defined as an
`objc class`, a website data store, the custom user agent), load a URL, stop, reload, back and
forward, evaluate JavaScript with a block completion handler that sends a message to the window,
take a snapshot (`takeSnapshotWithConfiguration:completionHandler:`) into an image, set the
appearance, and report navigation, title, progress and process termination through a navigation
delegate. Vitre's automation host, element picker, GIF recording and mini player are built on these
in Vitre code. The view is positioned at its element's rectangle each frame, hidden when an overlay
covers it or the budget of four live guests is exceeded, and gives up keyboard focus when the
composer or a picker takes it.

### 6.4 Glass and blur

- **Behind the window**: NSVisualEffectView (or NSGlassEffectView where available) below the
  transparent Metal layer, with the theme's surface alphas following the user's transparency
  setting, exactly as Vitre's `glass.rs` does; the root paints nothing.
- **Inside the window**: the renderer's backdrop blur (section 3.2) under popovers, dialogs and the
  command palette. Vitre today freezes a CPU-blurred snapshot when a popup opens, because GPUI has
  no backdrop filter; with one in the renderer the blur is live and costs one extra pass per blurred
  layer, of which there are rarely more than two.
- **Reduce Transparency** makes surfaces opaque.
- Tests: blurred popovers over known content are pixel goldens on Linux.

### 6.5 Animations and the Bezel orbs

Springs and measured sizes (section 3.6) cover the dock and sidebar transitions, the terminal
drawer, dialog resizing and the model picker. The orbs are an MIT geometry engine drawing animated
blobs; ported to Uni, they draw paths into a `canvas` each frame while active, pause when hidden or
when Reduce Motion is on, and cancel their frame requests when unmounted, which Vitre had to fix by
hand in GPUI.

### 6.6 Virtualised lists

- **Uniform rows** (the explorer over 50,000 entries, quick search, the palette): the visible range
  is arithmetic, keyboard navigation scrolls the selection into view, Home and End jump.
- **Variable rows** (the chat feed, references, agent transcripts): heights measured when rows are
  laid out and kept in a sum tree keyed by row key, estimated until measured; the scroll position is
  anchored to a row and offset so that rows growing above (a streaming message) do not move what the
  reader sees; "follow the end" while streaming.
- Both build only the visible rows plus a margin, with the loop of section 2.5.

### 6.7 Markdown

md4c (C) parses CommonMark with GitHub's tables, task lists, strikethrough and autolinks, calling
back for each block and span; the callbacks build a Uni document tree. A streamed assistant message
is re-parsed from the start of its last block only, so a long message costs per chunk only what
changed. Rendering maps blocks to elements: paragraphs as rich text with inline code chips,
headings, lists, quotes, tables, rules, images, and code blocks highlighted with tree-sitter;
selection across blocks; links routed to messages. Vitre's `vitre-visual` fences render as native
charts.

### 6.8 Diffs

A Myers diff with the histogram heuristic and intra-line refinement, in Uni, as a standard library
module (`std diff`) that other programs can use; unified and side-by-side views as editors with
gutter decorations; syntax colouring in diffs, which Vitre still lacks.

### 6.9 Everything else

- **Icons and images**: the 76 file-type icons and 152 themed SVG assets rasterised once per size
  and cached in the colour atlas; favicons and attachments decoded on a worker.
- **Menus, palette, settings**: widgets of section 3.5; Vitre's editable keybindings use the keymap
  of section 3.8.
- **The sidecar client**: the Effect-RPC envelope over WebSocket, already written in Uni for the
  gateway in `apps/server-uni`, shared with the app; protocol types generated from
  `contracts.gen.json` as Uni instead of Rust.
- **`vitre-state`**: 26,000 lines of pure reducers with unit tests, ported to Uni first, tests and
  all, before any interface (section 7.3).
- **Simulator mirroring**: a `surface` element showing IOSurfaces from the iOS simulator and frames
  from the Android emulator's gRPC endpoint; this needs a gRPC client, which Uni does not have, and
  comes last.

## 7. Roadmap

### 7.1 Milestones

Each milestone ends with a demo and with tests in CI. The first four are built and tested entirely
on Linux; Mac hardware enters at U5 for a short spike and at U7 for real.

**U0: the core, headless, no text (Linux).**
Frames, elements, styles, identity and keys, the flexbox layout with the Yoga differential test,
hit-testing, messages, the program's loop, retained hover, press and focus, the scene with quads
and shadows, the headless platform, `ui.testing` with layout and scene snapshots. Placeholder boxes
for text.
*Demo*: the counter and the to-do list driven by scripted clicks in `uni test`, layout and scene
snapshots. *Tests*: layout conformance cases (hand-written plus differential against Yoga),
message-level tests, scene snapshots. *Language*: none required; native sources in packages
(section 5.6) are started here for the Yoga test.

**U1: text (Linux).**
Native sources in packages; HarfBuzz, FreeType, SheenBidi and libunibreak bound; fonts from files;
shaping cache; line layout, wrapping, truncation, alignment; rich text runs; glyph atlas; hit-testing
and selection geometry.
*Demo*: a text gallery with mixed scripts (Latin, Arabic, Hebrew, CJK, emoji) in the scene snapshot.
*Tests*: shaping and wrapping snapshots with bundled fonts; bidi conformance from the Unicode test
files; break opportunities from Unicode's line-break tests.

**U2: the GPU renderer, headless (Linux).**
The Vulkan backend on lavapipe; GLSL shaders with glslang and SPIRV-Cross (MSL generated and
checked in, not yet run); quads, shadows, paths, underlines, both sprite kinds, backdrop blur,
layers and clips; read-back to PNG with an encoder in Uni.
*Demo*: the counter, the to-do list and a kitchen-sink page as PNGs, including a blurred glass
popover over content. *Tests*: pixel goldens with tolerance; the transparent-blending regression
test; a frame-time benchmark of the kitchen sink on lavapipe to catch regressions.

**U3: widgets and interaction (Linux).**
`TextInput` with editing, selections, undo, clipboard, simulated composition; buttons, checkboxes,
switches, sliders, selects; scroll views with momentum; uniform and variable virtual lists with
anchoring; layers, popovers, menus, dialogs, tooltips; focus, tab order, the keymap and actions;
springs, tweens, measured sizes, Reduce Motion; themes from JSON; the accessibility tree.
*Demo*: the command palette ([ui/palette.uni](ui/palette.uni)) and a widget gallery, fully
interactive under `ui.testing`, rendered as PNGs in light and dark with Vitre's theme tokens.
*Tests*: scripted interaction tests found by role and label; accessibility snapshots; time-stepped
animation snapshots; the five changes of section 5.5 land here, where the widget code shows their
worth.

**U4: Vitre's building blocks (Linux).**
The rope, `ui.editor` (selections, multi-cursor, undo, soft wrap, tree-sitter highlighting with a
few grammars), `ui.term` (parser, grid, rendering), `ui.markdown` (md4c), `std diff`, images
(stb_image, libwebp), SVG icons, the orbs.
*Demo*: a headless "Vitre workbench": a file open in the editor with highlighting, a terminal
replaying a recorded sidecar stream, a streamed Markdown message, a diff. *Tests*: editor operation
scripts with snapshots (including Vitre's line commands and comment toggling, ported from its tests);
terminal byte-stream snapshots; Markdown render goldens; diff property tests; large-file benchmarks
(100,000-line file: open, scroll, type).

**U5: interop, and a macOS spike (Linux, then a Mac).**
`extern objc class`, `objc class`, `extern block`, `uni objc-bindgen`, the main-thread rules and the
guest-mode event loop, tested on Linux against libobjc2 and a toy host loop; `std jni` tested
against a desktop JVM. Then the first Mac work: a window, a CAMetalLayer, the Metal backend clearing
and drawing one quad, a key press arriving, the loop running inside CFRunLoop through a window
resize. **Mac hardware needed from here**: one Apple Silicon machine for development and a macOS CI
runner (GitHub's arm64 macOS runners, if they expose a Metal device to the virtual machine, which
must be checked first; otherwise a self-hosted Mac mini).
*Demo*: the counter in a real macOS window. *Tests*: interop compiler tests on both runtimes; the
spike as a smoke test in macOS CI.

**U6: Android target and toolchain (Linux).**
The NDK toolchain in `toolchain.rs`, `uni build --app` for APKs, GameActivity, Vulkan on a real
surface (the backend from U2), FreeType and HarfBuzz (from U1), GameTextInput, clipboard and
accessibility through JNI, the ALooper host. It comes before the full macOS backend only because it
reuses U1 to U3 almost unchanged and can be tested on Linux CI with an x86_64 emulator under KVM;
it may run in parallel with U7, or after it if hands are short, since Vitre does not need it.
*Demo*: the widget gallery and to-do list on an emulator and a phone. *Tests*: the U3 suite on the
emulator through `uni test --target`.

**U7: the macOS backend (Mac).**
AppKit windows with Vitre's title bar, the full Metal backend (MSL from U2, the metallib build),
CoreText fonts and rasterisation, NSTextInputClient against `TextInput`, NSPasteboard, the menu bar,
cursors, appearance and accessibility settings, the display link, NSVisualEffectView glass, the
accessibility adapter, native views, drag and drop, file dialogs; `uni build --app` with signing,
`--dmg`, `--notarize`.
*Demo*: the widget gallery and the headless Vitre workbench as a signed macOS app, with VoiceOver
reading it and Japanese input working in the editor. *Tests*: the U3 and U4 suites on Metal in
macOS CI against Metal goldens; IME and accessibility tests through the platform APIs in-process;
a manual checklist per release (VoiceOver, input methods, trackpad gestures, multiple displays).

**U8: Vitre, the shell and the chat (Mac, mostly Linux).** The first panels of section 7.3, up to a
daily-usable chat client.

**U9: Vitre, the workspace (Mac, mostly Linux).** The rest of section 7.3, then parity with the
GPUI build.

**U10: iOS (Mac).**
Targets, the Xcode toolchain, UIKit platform (scenes, touch and gestures, UITextInput, safe areas and
the keyboard, lifecycle), WKWebView, `.app` and `.ipa` signing. *Demo*: the gallery and to-do list on
the simulator and a device. *Tests*: the U3 suite on the simulator.

**U11: toward stable.** API review against what Vitre needed, documentation, `uni doc` pages, the
section 22 text for SPEC.md, a decision record, and removing `@experimental` from what has settled.

### 7.2 Where work happens

| Milestone | Linux CI | Mac development | macOS CI | Android emulator | iOS simulator |
|---|---|---|---|---|---|
| U0–U4 | All | | | | |
| U5 | Interop tests | Spike | Smoke test | | |
| U6 | Build, unit tests | | | Yes | |
| U7 | Core suites keep running | Yes | Yes | | |
| U8–U9 | State and headless panel tests | Yes | Yes | | |
| U10 | | Yes | Yes | | Yes |

### 7.3 Porting Vitre, panel by panel

The Rust app keeps shipping while the Uni one grows; both talk to the same sidecar, so they can run
side by side against one Vitre home. Each step ports the panel's parity rows from
`docs/vitre-parity.md`, its `vitre-state` logic with its unit tests first, then its interface with
headless tests, then a native pass on macOS compared with screenshots of the GPUI build.

1. **Foundations**: the protocol types generated as Uni, the RPC client (shared with
   `apps/server-uni`), `vitre-state`'s reducers and tests, client settings persistence. No
   interface; all on Linux.
2. **Shell**: the window, title bar, glass and theme, sidebar with project groups and threads
   (virtualised), the menu bar, the keymap with Vitre's default bindings, settings persistence.
3. **Chat**: the thread feed (variable virtual list, streamed Markdown, code blocks, plan cards,
   activity rows, agent cards), the composer (multi-line `TextInput`, `/` `#` `$` `@` command menus,
   attachments, chips), the model picker popover, banners and toasts, the orbs. This is the
   daily-driver milestone: someone can use the Uni Vitre for its main job.
4. **Command palette and quick search**, with the preview column.
5. **Settings**, as a route replacing the workspace: forms, switches, provider rows, keybinding
   recording.
6. **Dock and files**: the tab strip, the explorer tree over tens of thousands of entries, the
   editor read-only, then editing with save, line commands and search and replace.
7. **Diff panel and source control**: diffs, the git gutter, branch toolbar, review comments,
   project scripts.
8. **Terminal drawer**, on `ui.term`.
9. **Editor, full**: language-server features over the sidecar bridge, multi-cursor, snippets,
   vim mode, the debugger's interface.
10. **Browser preview** on WKWebView, then automation, capture, recording and the mini player.
11. **The long tail**: graph canvas, usage, inline visuals, devices (simulator mirroring, which needs
    gRPC).

### 7.4 Scale

GPUI was built by a team over several years, alongside Zed, and is still changing; gpui-component
added a large widget set on top; Vitre took months on both. A rough size for what this design asks
for, judged from those codebases: the core with layout, text and rendering (U0 to U3) on the order
of 30,000 lines of Uni; each platform layer 8,000 to 15,000; the editor 15,000 or more before
language features; the terminal 5,000; Markdown and diff a few thousand each; then Vitre itself,
which in Rust is 63,000 lines of app code and 26,000 of state logic. This is years of work for a
small team, not months, and the roadmap is ordered so that each milestone is useful and tested on
its own if the next one is late.

## 8. Risks and open questions

**Risks.**

- **Scale and staffing.** The single largest risk (section 7.4). Mitigation: Linux-first milestones
  that each stand alone; Vitre ported incrementally against a shared sidecar, so the GPUI build stays
  the product until the Uni one is better; no milestone depends on finishing the whole widget set.
- **Text.** The hardest subsystem to get right everywhere: fallback fonts, emoji, IME on three
  platforms, bidi in editable text, CoreText rasterisation matching HarfBuzz shaping positions.
  Mitigation: shaping identical everywhere by construction; Unicode conformance tests; IME tested
  through the platform APIs in macOS CI, not only simulated.
- **The compiler at application scale.** Vitre in Uni will be one of the largest Uni programs.
  Build times (docs/compile-performance.md), `uni dev` reload times, debugger support for large
  programs and checker performance on long functions will all be tested in ways they have not been.
  Mitigation: port `vitre-state` first, which measures this before any interface exists.
- **Interop correctness.** A wrong `objc_msgSend` signature or a retain too few is a crash far from
  its cause. Mitigation: generated bindings only, the ARC rules applied by the compiler, tests on two
  runtimes, sanitizers in CI, and a debug build that checks the main thread at every C entry.
- **Accessibility done late.** It usually is, everywhere. Mitigation: the tree exists from U3, tests
  find elements through it, and labels are required arguments.
- **Platform churn.** Apple changes AppKit's private view structure (GPUI's blur broke on it),
  deprecates display links, adds new materials. Mitigation: public APIs only; one owner per platform
  layer.
- **Performance cliffs.** Rebuilding the tree every frame is cheap until it is not (the chat feed
  with thousands of messages, the explorer). Mitigation: virtualisation from U3, cached subtrees,
  frame-time benchmarks in CI from U2, and a frame profiler in the framework.
- **GPU in CI.** lavapipe output can change between Mesa versions; macOS runners may lack a Metal
  device. Mitigation: pinned Mesa; scene snapshots for most tests; a self-hosted Mac if needed.
- **The licence firewall.** Vitre's rule (no GPL Zed code) must hold for the Uni framework too.
  Mitigation: architecture taken only from GPUI and gpui-component, which are Apache-2.0, and from
  public specifications; query files and test data from permissively licensed sources only.

**Open questions.**

- Whether the frame's methods (`f.button(...)`) or free functions taking the frame
  (`ui.button(mut f, ...)`) read better at Vitre's size. The methods are proposed; a free-function
  style lets third-party widgets look like built-in ones.
- Styles as chained methods on a plain `Style` (proposed) or named arguments on every element. Named
  arguments read well for three properties and badly for twelve.
- Integer literals where a float is expected (section 5.5, item 5).
- The SVG rasteriser: plutosvg (fuller, MIT) or nanosvg (smaller, zlib), or converting icons to
  paths at build time.
- TLS in shipped Apple apps: a vendored OpenSSL, or Network.framework behind `std net` on Apple
  systems.
- GLES as a fallback for Android devices whose Vulkan drivers are poor.
- Windows and desktop Linux as shipping targets: the platform interface allows them, and the
  headless backend is most of desktop Linux already. Not planned.
- A `ui.run` entry point that hides the loop, once generic interfaces exist. The explicit loop is
  short, testable and works with live reload; sugar over it would be a second way to do one thing.
- How much of gpui-component's widget behaviour Vitre's 1:1 parity requires to be reproduced
  exactly (focus restoration rules, scroll physics), and how much may follow the platform.

## 9. What changed from the earlier direction

The earlier version of this proposal (immediate mode, one state value) set a direction most of
which stands:

- **Kept**: Uni draws its own widgets on a thin per-platform layer; the program owns its state;
  no callbacks are stored; frame data comes from a per-frame arena; frames are driven by the
  display, and an idle program does no work; `view` cannot block, which the existing rules enforce
  with no rule of its own: `view` and `update` are called from the async `main`, and async code
  cannot call a `@blocking` function (E0703); every widget reports its role, label and state, and widgets
  with no text require a label; items in dynamic lists take a `key`.
- **Changed**: widgets no longer return whether they were activated; they carry a message, so
  layout can see the whole tree before anything is placed, and state changes in one place,
  `update`. Module functions with an implicit context became methods on an explicit frame, because
  Uni has no mutable globals and trailing blocks that use the frame do not compile (section 2.5).
  The platform order is macOS, then iOS and Android, as Vitre needs, rather than three desktop
  systems first.
- **Answered**: the open questions it listed are answered in sections 2.5 (context value),
  3.4 (layout), 3.7 (theming), 3.6 (animation, as time read from the frame), 2.5 (trailing blocks)
  and 3.9 (testing).
