# Proposal: user interfaces

**Status: in development, as the experimental module `ui`.** Not in [SPEC.md](../../SPEC.md).
[Decision 0013](../decisions/0013-ui-framework-now.md) starts the work now instead of after 1.0
(it replaces the timing of [decision 0007](../decisions/0007-user-interfaces-after-1.0.md)). The
module is marked `@experimental`, so it is outside the stability guarantee and does not hold up
1.0. When its API has carried a real application for a while, it comes back to SPEC.md as
section 22, in a minor release, without breaking anything.

This document is the design: the programming model, the layers, the platforms, the language
features the work needs, what the first application needs, and the order to build it in. The
layout engine (section 3.4, "What is built") and the core of milestone U0 (section 7.1: components,
the element constructors, identity and retained state, input, the scene, the headless platform
and `ui.testing`) are built: the module is [compiler/std/ui.uni](../../compiler/std/ui.uni),
documented in [docs/std/ui.md](../std/ui.md). The example programs in [ui/](ui/) check and run
with today's compiler, except the two that need what is not built yet (messages, `Stream`), as
each file says at its top; [ui/ui.uni](ui/ui.uni) sketches what the module still lacks.

## Contents

1. [Goals and the first application](#1-goals-and-the-first-application)
2. [Programming model and syntax](#2-programming-model-and-syntax)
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
| Model | Components: a struct that implements `ui.Component`, whose plain fields are props from its parent, `@state` fields its own state kept between builds, and `fn view(self)` what it shows. The program is the root component. Handlers are closures given the component to change, `on_click: (mut app) => app.count += 1`; events (`ui.Event<T>` fields) carry values up to the parent. Messages and `update` are an option for larger programs. No entity map, no frame parameter, no global store, no garbage collector. |
| Syntax | Elements are capitalised constructors with named arguments, as Flutter's widgets are (`Text("Hi", size: 20, color: Accent)`); children are a block after the call, one per line, with `if`, `for` and `match` inside, as in JSX; a component is used in one line like an element (`SearchBox(on_search: App.show)`). `ui.run(App {})` runs the program. Decision [0014](../decisions/0014-ui-syntax.md). |
| Retained state | The framework keeps components' `@state` and what belongs to the screen (hover, press, focus, scroll offsets, text selection and composition, animations, text layout caches), keyed by an element's position and optional `key:`. |
| Layout | Flexbox, written in Uni, checked against Yoga as an oracle in tests. |
| Renderer | One scene format (quads, shadows, paths, underlines, glyph and image sprites, surfaces, backdrop blur), two GPU backends: Metal (macOS, iOS) and Vulkan (Android, and headless Linux on Mesa's software Vulkan). |
| Text | HarfBuzz shapes everywhere; CoreText rasterises and finds fonts on Apple systems, FreeType elsewhere; bidirectional text, line breaks, grapheme clusters and script runs in Uni (`std unicode`). The C libraries bound through Uni's C interop. |
| Written in Uni | Element tree, layout, styles, text layout and caches, atlases, scene building, both renderers' logic, animation, theming, widgets, the editor, the terminal, accessibility trees, and the platform layers (through new Objective-C and JNI interop). |
| Bound from C | HarfBuzz, FreeType, tree-sitter, md4c, stb_image, libwebp, an SVG rasteriser, the Vulkan loader; Apple frameworks through the Objective-C runtime; the Android NDK. |
| Platforms | macOS first (Vitre), then iOS and Android. A headless Linux backend renders to PNG so most of the work is built and tested in Linux CI. |
| Language work | Seven syntax features (section 5.1): children blocks, implicit members with capitalised constructors, integer literals for floats, `mut` and `own` parameters in function types, and calling a field of function type, each useful beyond UI; component types with call syntax, and `@state` fields; generic interfaces for the messages option. Then Objective-C interop, JNI interop, the event loop as a guest of a platform run loop, main-thread rules, C, C++ and Objective-C sources in packages, `uni build --app`, iOS and Android targets, build-time shaders. |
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

**Non-goals for now.** The web, a visual designer, a declarative markup language, a plugin system
for third-party widgets. Windows and desktop Linux were non-goals here until
[decision 0023](../decisions/0023-five-platforms.md), which makes them targets; how is in
[platforms.md](platforms.md).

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

## 2. Programming model and syntax

The aim, in the words of the request that shaped this section: as clean as Flutter, as easy to pick
up as JSX, and easy to understand by people, beginners above all, not only by tools. Decision
[0014](../decisions/0014-ui-syntax.md) records the choices below.

### 2.1 A first UI program

This is a whole program. It opens a window with a number and two buttons.

```uni
@experimental import ui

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

fn main() {
    ui.run(Counter {})
}
```

Read it from the top:

1. **A component.** `Counter` is an ordinary struct that says `implements ui.Component`. Its fields
   are what it remembers: here, one number. A whole program is a component, and so is every
   reusable piece of the screen (section 2.4).
2. **Its view.** `fn view(self)` returns a description of what the component shows, a
   `ui.View<Counter>`: a view whose buttons change a `Counter`. It does not draw anything and it
   does not change anything; it says what should be on screen *for these fields*.
3. **Elements.** `Window`, `Column`, `Text`, `Row` and `Button` are the framework's elements. Their
   names start with a capital letter, so they never clash with your variables, and you do not
   import them: where a view is expected, the compiler finds them in `ui.View` (section 5.1, F2).
   Each takes named arguments, like a Flutter widget: `gap: 12` is the space between children,
   `padding: 16` the space inside the edge, `size: 20` the text size.
4. **Children.** The block after `Column(...)` holds its children, one per line, top to bottom, like
   tags nested in JSX. A `Row` puts its children side by side.
5. **Handlers.** `(mut app) => app.count += 1` is what happens on a click. The framework calls it
   with the component, which the handler may change (`mut`). Inside `view`, `self` is the component
   as it was when the screen was described, and it cannot be changed; the handler's `app` is the
   live one.
6. **Running.** `ui.run(Counter {})` opens the window, shows the view, and waits. When a button is
   clicked it runs the handler, asks the component for its view again, and updates the screen. When
   the window closes, `ui.run` returns and the program ends.

That is the whole model. Bigger programs add fields, elements, methods, and components of their
own. The rest of this section shows how each reads.

Two mistakes beginners make, and what the compiler says:

- Changing a field in `view`: `self.count += 1` there is an error (E0204), because `view` gets
  `self` read-only. Fields change only in handlers.
- Keeping a loop variable in a handler: in `for item in self.items { Button("x", on_click: (mut
  app) => app.rename(item.title)) }`, the handler would keep `item`, a view into the component,
  after the component changed. The compiler refuses it (E0307) and suggests a copy. Plain fields
  need none: `(mut app) => app.remove(item.id)` keeps a copy of `item.id`, made with the handler
  (SPEC.md section 8.2).

Names, used the same way in every example: `self` in `view`; `app` for the parameter of the
program's own handlers; `me` for the parameter of a reusable component's handlers.

### 2.2 The model

- **A component** is a struct that implements `ui.Component` and has `fn view(self):
  ui.View<Self>` (written with its own name, as `ui.View<Counter>`). The program is one, given to
  `ui.run`; parts of the screen with state of their own or meant for reuse are others.
- **Props** are a component's plain fields, given by the parent with named arguments, and read again
  from the parent each time the parent's view is built. **State** is its fields marked `@state`,
  made from their defaults the first time the component appears and kept by the framework,
  keyed by tree position and `key:`, until it leaves. The root component has no parent, so all its
  fields are state.
- **Views** are ordinary owned values, made by element constructors and nested in children blocks.
  A component's handlers change that component: `fn(mut Self)`, or `fn(mut Self, own T)` when the
  event carries a value.
- **Events up**: a field of type `ui.Event<T>` holds a handler of the parent's, given as a prop.
  Calling it, `me.on_search(me.query)`, queues that handler, which runs against the parent right
  after the component's own handler. That is how a child tells its parent something; the parent
  tells the child by props. Nothing else crosses between them.
- **Retained state** that belongs to the screen rather than the program (hover, press, focus, scroll
  offsets, a text field's selection and composing text, animations in flight) is kept the same way,
  by identity.
- **Async work** is an element: `Effect(key: ..., run: ..., then: ...)` starts a task while it is on
  screen and applies its result with a handler (section 2.10).
- **Messages** (`enum Msg` and an `update` method) are an option for larger programs, not a
  requirement: `on_click: ui.send(Increment)` (section 2.11).

**Why it is sound without a garbage collector.** Each component's fields have one owner, the
framework, which changes them only by running that component's handlers, one at a time on the main
thread. `view` borrows the component read-only while it is built and keeps nothing afterwards: a
`View` is an owned value, and handlers are owned closures, which cannot capture views (SPEC.md
section 10.3, rule 1) or change what they capture (E0209). So a handler captures only copies, such
as an id, and gets its component as a parameter when it runs, when no view of it is in use. Props
are copies or handles, never views of the parent (section 2.4), so a component is never left
pointing into a parent that changed. There is no frame parameter, no entity map, no global store,
and no cycle.

**What it costs.** Building a view allocates its tree, as building a Flutter widget tree does: one
node per element, a list per children block, a copy of each text shown and of each text prop, and
one allocation for each handler that captures something (a capture-free handler is a plain function
pointer, SPEC.md section 8.2). A window shows a few thousand elements at most, because long lists
build only their visible rows (section 2.8). A change to a component rebuilds that component's view
and the components inside it, not the whole window: typing in a search box rebuilds the search box.
Animations and scrolling move retained state and repaint without building anything. An idle program
does nothing.

### 2.3 Side by side

The same four screens in Flutter, React with JSX, and Uni, then a reusable component on its own
(section 2.4). The Uni versions are complete programs, also in [ui/](ui/); the others are written
the way their documentation teaches.

#### The counter

Flutter:

```dart
class Counter extends StatefulWidget {
  const Counter({super.key});
  @override
  State<Counter> createState() => _CounterState();
}

class _CounterState extends State<Counter> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(children: [
        Text('Count: $count', style: const TextStyle(fontSize: 20)),
        const SizedBox(height: 12),
        Row(children: [
          ElevatedButton(onPressed: () => setState(() => count--), child: const Text('-')),
          const SizedBox(width: 8),
          ElevatedButton(onPressed: () => setState(() => count++), child: const Text('+')),
        ]),
      ]),
    );
  }
}
```

React:

```jsx
function Counter() {
  const [count, setCount] = useState(0);
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 16 }}>
      <span style={{ fontSize: 20 }}>Count: {count}</span>
      <div style={{ display: "flex", gap: 8 }}>
        <button onClick={() => setCount(count - 1)}>-</button>
        <button onClick={() => setCount(count + 1)}>+</button>
      </div>
    </div>
  );
}
```

Uni ([ui/counter.uni](ui/counter.uni)): the program of section 2.1.

#### A to-do list: add, toggle, delete

Flutter:

```dart
class Item { Item(this.id, this.title); final int id; final String title; bool done = false; }

class Todo extends StatefulWidget {
  const Todo({super.key});
  @override
  State<Todo> createState() => _TodoState();
}

class _TodoState extends State<Todo> {
  final items = <Item>[];
  final draft = TextEditingController();
  int nextId = 1;

  void add() {
    final title = draft.text.trim();
    if (title.isEmpty) return;
    setState(() { items.add(Item(nextId++, title)); draft.clear(); });
  }

  @override
  Widget build(BuildContext context) {
    final left = items.where((i) => !i.done).length;
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text('To do', style: Theme.of(context).textTheme.titleLarge),
        Row(children: [
          Expanded(child: TextField(controller: draft, onSubmitted: (_) => add(),
              decoration: const InputDecoration(hintText: 'New item'))),
          ElevatedButton(onPressed: add, child: const Text('Add')),
        ]),
        for (final item in items)
          Row(key: ValueKey(item.id), children: [
            Checkbox(value: item.done, onChanged: (v) => setState(() => item.done = v!)),
            Text(item.title),
            const Spacer(),
            IconButton(icon: const Icon(Icons.delete), tooltip: 'Delete ${item.title}',
                onPressed: () => setState(() => items.remove(item))),
          ]),
        Text('$left left'),
      ]),
    );
  }
}
```

React:

```jsx
function TodoItem({ title, done, onToggle, onDelete }) {
  return (
    <div className="row gap-8">
      <input type="checkbox" checked={done} onChange={onToggle} />
      <span>{title}</span>
      <button aria-label={`Delete ${title}`} onClick={onDelete}>🗑</button>
    </div>
  );
}

function Todo() {
  const [items, setItems] = useState([]);
  const [draft, setDraft] = useState("");
  const [nextId, setNextId] = useState(1);

  function add() {
    const title = draft.trim();
    if (!title) return;
    setItems([...items, { id: nextId, title, done: false }]);
    setNextId(nextId + 1);
    setDraft("");
  }

  const left = items.filter((i) => !i.done).length;
  return (
    <div className="column gap-12 p-16">
      <h1>To do</h1>
      <div className="row gap-8">
        <input value={draft} placeholder="New item"
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()} />
        <button onClick={add}>Add</button>
      </div>
      {items.map((item) => (
        <TodoItem key={item.id} title={item.title} done={item.done}
          onToggle={() => setItems(items.map((i) => i.id === item.id ? { ...i, done: !i.done } : i))}
          onDelete={() => setItems(items.filter((i) => i.id !== item.id))} />
      ))}
      <p>{left} left</p>
    </div>
  );
}
```

Uni ([ui/todo.uni](ui/todo.uni)):

```uni
@experimental import ui

// One row: its props come from the list, and it tells the list what happened.
struct TodoRow implements ui.Component {
    title: String
    done: bool
    on_toggle: ui.Event<void>
    on_delete: ui.Event<void>

    fn view(self): ui.View<TodoRow> {
        return Row(gap: 8, align: Center) {
            Checkbox(self.done, label: self.title, on_toggle: self.on_toggle)
            Spacer()
            IconButton(Trash, label: "Delete {self.title}", on_click: self.on_delete)
        }
    }
}

struct Item {
    id: i64
    title: String
    done: bool = false
}

struct Todo implements ui.Component {
    items: List<Item> = []
    draft: String = ""
    next_id: i64 = 1

    fn add(mut self) {
        const title = self.draft.trim().copy()
        if title.len > 0 {
            self.items.push(Item { id: self.next_id, title: title })
            self.next_id += 1
            self.draft = ""
        }
    }

    fn toggle(mut self, id: i64) {
        for mut item in self.items {
            if item.id == id {
                item.done = !item.done
            }
        }
    }

    fn delete(mut self, id: i64) {
        self.items.retain((item) => item.id != id)
    }

    fn view(self): ui.View<Todo> {
        const left = self.items.iter().filter((item) => !item.done).count()
        return Window("To do", width: 360, height: 480) {
            Column(gap: 12, padding: 16) {
                Text("To do", style: Title)
                Row(gap: 8) {
                    TextField(self.draft, placeholder: "New item", grow: 1,
                        on_change: (mut app, text) => app.draft = text, on_submit: Todo.add)
                    Button("Add", on_click: Todo.add)
                }
                for item in self.items {
                    TodoRow(key: item.id, title: item.title, done: item.done,
                        on_toggle: (mut app) => app.toggle(item.id),
                        on_delete: (mut app) => app.delete(item.id))
                }
                Text("{left} left", color: Muted)
            }
        }
    }
}

fn main() {
    ui.run(Todo {})
}
```

`TodoRow` is a component with props (`title`, `done`) and two events, which it forwards to its
checkbox and button directly: `on_toggle: self.on_toggle` is the handler that calls the row's
event (decision 0017). It has no state, so it could
as well be a function (section 2.4), but as a component it reads like React's `TodoItem` and gains
an identity of its own. The list's logic is methods of `Todo`, given by name where a handler is
expected (`on_submit: Todo.add`) or called from one (`app.toggle(id)`), so it can be tested
without a window. `key: id` keeps each row's identity when rows above it are removed. `IconButton`
has no text, so its `label` is a required argument: screen readers read it.

#### A form with validation

Flutter:

```dart
class Signup extends StatefulWidget {
  const Signup({super.key});
  @override
  State<Signup> createState() => _SignupState();
}

class _SignupState extends State<Signup> {
  final form = GlobalKey<FormState>();
  final name = TextEditingController();
  final email = TextEditingController();
  bool sending = false;
  String? result;

  Future<void> submit() async {
    if (!form.currentState!.validate()) return;
    setState(() => sending = true);
    final ok = await api.signup(name.text, email.text);
    setState(() { sending = false; result = ok ? 'Thanks! Check your inbox.' : 'Could not sign up'; });
  }

  @override
  Widget build(BuildContext context) {
    return Form(
      key: form,
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(children: [
          Text('Create an account', style: Theme.of(context).textTheme.titleLarge),
          TextFormField(controller: name, decoration: const InputDecoration(labelText: 'Name'),
              validator: (v) => v!.isEmpty ? 'Enter your name' : null),
          TextFormField(controller: email, decoration: const InputDecoration(labelText: 'Email'),
              validator: (v) => v!.isEmpty ? 'Enter your email address'
                  : !v.contains('@') ? 'An email address has an @ in it' : null),
          ElevatedButton(onPressed: sending ? null : submit, child: const Text('Sign up')),
          if (sending) const CircularProgressIndicator(),
          if (result != null) Text(result!),
        ]),
      ),
    );
  }
}
```

React:

```jsx
function Signup() {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [showErrors, setShowErrors] = useState(false);
  const [status, setStatus] = useState("editing");

  const nameError = name ? null : "Enter your name";
  const emailError = !email ? "Enter your email address"
    : !email.includes("@") ? "An email address has an @ in it" : null;

  async function submit() {
    setShowErrors(true);
    if (nameError || emailError) return;
    setStatus("sending");
    const ok = await api.signup(name, email);
    setStatus(ok ? "sent" : "failed");
  }

  return (
    <form className="column gap-12 p-24" onSubmit={(e) => { e.preventDefault(); submit(); }}>
      <h1>Create an account</h1>
      <label>Name <input value={name} onChange={(e) => setName(e.target.value)} /></label>
      {showErrors && nameError && <p className="error">{nameError}</p>}
      <label>Email <input type="email" value={email} onChange={(e) => setEmail(e.target.value)} /></label>
      {showErrors && emailError && <p className="error">{emailError}</p>}
      <button disabled={status === "sending"}>Sign up</button>
      {status === "sending" && <Spinner />}
      {status === "sent" && <p>Thanks! Check your inbox.</p>}
      {status === "failed" && <p className="error">Could not sign up</p>}
    </form>
  );
}
```

Uni ([ui/form.uni](ui/form.uni)):

```uni
@experimental import ui
import http

// A labelled field that shows its problem once the person has left it, or when the form asks.
struct Field implements ui.Component {
    label: String
    value: String
    problem: String? = None
    show_errors: bool = false
    kind: ui.FieldKind = Plain
    on_change: ui.Event<String>
    @state touched: bool = false

    fn view(self): ui.View<Field> {
        return Column(gap: 4) {
            TextField(self.value, label: self.label, kind: self.kind,
                on_change: (me, text) => me.on_change(text),
                on_blur: (mut me) => me.touched = true)
            if self.touched || self.show_errors {
                if const problem = self.problem {
                    Text(problem, style: Caption, color: Danger)
                }
            }
        }
    }
}

enum Status {
    Editing
    Sending
    Sent
    Failed(reason: String)
}

fn name_problem(name: str): String? {
    return if name.trim().len == 0 { "Enter your name" } else { None }
}

fn email_problem(email: str): String? {
    if email.trim().len == 0 {
        return "Enter your email address"
    }
    if !email.contains("@") {
        return "An email address has an @ in it"
    }
    return None
}

async fn send_signup(name: str, email: str): Result<void> {
    const body = "name={name}&email={email}"
    const r = await http.post("https://example.com/signup", body, "application/x-www-form-urlencoded")?
    if !r.is_success() {
        return error("the server said {r.status}")
    }
}

struct Signup implements ui.Component {
    name: String = ""
    email: String = ""
    show_errors: bool = false
    status: Status = Editing

    fn submit(mut self) {
        self.show_errors = true
        if name_problem(self.name) == None && email_problem(self.email) == None {
            self.status = Sending
        }
    }

    fn finish(mut self, own result: Result<void>) {
        self.status = match result {
            Ok(_) => Sent
            Err(e) => Failed("{e}")
        }
    }

    fn view(self): ui.View<Signup> {
        return Window("Sign up", width: 400, height: 380) {
            Column(gap: 12, padding: 24) {
                Text("Create an account", style: Title)
                Field(label: "Name", value: self.name, problem: name_problem(self.name),
                    show_errors: self.show_errors, on_change: (mut app, text) => app.name = text)
                Field(label: "Email", value: self.email, kind: Email, problem: email_problem(self.email),
                    show_errors: self.show_errors, on_change: (mut app, text) => app.email = text)
                Button("Sign up", style: Primary, disabled: self.status == Sending, on_click: Signup.submit)
                match self.status {
                    Editing => {}
                    Sending => {
                        Spinner()
                        const name = self.name.copy()
                        const email = self.email.copy()
                        Effect(key: "signup", run: () => send_signup(name, email), then: Signup.finish)
                    }
                    Sent => Text("Thanks! Check your inbox.", color: Success)
                    Failed(reason) => Text("Could not sign up: {reason}", color: Danger)
                }
            }
        }
    }
}

fn main() {
    ui.run(Signup {})
}
```

`Field` is a component that owns one piece of state the form should not have to track, whether the
person has left the field yet (`@state touched`), and shows the problem the form gives it once they
have, or once the form asks with `show_errors`. The rules are plain functions of the text, used by
the view to show problems and by `submit` to decide. The request is an `Effect` that exists while
the status is `Sending`: it starts when it first appears, and its result goes to `Signup.finish`.
The two `copy()` calls are what the task keeps: a task outlives the view that started it.

#### A command palette, in Vitre's style

A search field over a filtered, virtualised list; arrow keys, Enter and Escape; a keyboard footer;
a glass popover that blurs what is behind it and rises in on a spring. The palette is a component
with its query and selection inside it; the program gives it the commands and is told which one
ran.

Flutter (abridged: the list rows and footer as in the Uni version):

```dart
class _PaletteState extends State<Palette> {
  final query = TextEditingController();
  List<Command> commands = [];
  List<int> matches = [];
  int selected = 0;

  @override
  void initState() {
    super.initState();
    api.commands().then((c) => setState(() { commands = c; filter(''); }));
  }

  void filter(String q) => setState(() {
    matches = [for (var i = 0; i < commands.length; i++)
      if (commands[i].title.contains(q) || commands[i].detail.contains(q)) i];
    selected = 0;
  });

  @override
  Widget build(BuildContext context) {
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.arrowUp): () => move(-1),
        const SingleActivator(LogicalKeyboardKey.arrowDown): () => move(1),
        const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
      },
      child: ClipRRect(
        borderRadius: BorderRadius.circular(12),
        child: BackdropFilter(
          filter: ImageFilter.blur(sigmaX: 24, sigmaY: 24),
          child: SizedBox(width: 576, child: Column(mainAxisSize: MainAxisSize.min, children: [
            TextField(controller: query, autofocus: true, onChanged: filter, onSubmitted: (_) => run()),
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 300),
              child: ListView.builder(
                itemCount: matches.length,
                itemExtent: 44,
                itemBuilder: (context, row) => CommandRow(commands[matches[row]],
                    selected: row == selected, onTap: () => pick(row)),
              ),
            ),
            const PaletteFooter(),
          ])),
        ),
      ),
    );
  }
}
```

React (abridged likewise):

```jsx
function CommandPalette({ commands, onRun, onClose }) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const matches = useMemo(() => commands
    .map((c, i) => [c, i])
    .filter(([c]) => fuzzyMatch(query, c.title))
    .map(([, i]) => i), [commands, query]);

  function onKeyDown(e) {
    if (e.key === "ArrowUp") setSelected((selected - 1 + matches.length) % matches.length);
    if (e.key === "ArrowDown") setSelected((selected + 1) % matches.length);
    if (e.key === "Enter") onRun(matches[selected]);
    if (e.key === "Escape") onClose();
  }

  return (
    <div className="popover glass" style={{ width: 576 }} onKeyDown={onKeyDown}>
      <input autoFocus value={query} placeholder="Search commands"
        onChange={(e) => { setQuery(e.target.value); setSelected(0); }} />
      <FixedSizeList height={300} itemCount={matches.length} itemSize={44}>
        {({ index, style }) => (
          <CommandRow style={style} command={commands[matches[index]]}
            selected={index === selected} onClick={() => onRun(matches[index])} />
        )}
      </FixedSizeList>
      <Footer />
    </div>
  );
}

// used:
{open && <CommandPalette commands={commands} onRun={runCommand} onClose={() => setOpen(false)} />}
```

Uni ([ui/palette.uni](ui/palette.uni)):

```uni
@experimental import fuzzy
@experimental import ui

pub struct Command {
    title: String
    detail: String
}

// The palette: the program gives it the commands, and hears which one ran.
pub struct CommandPalette implements ui.Component {
    commands: shared List<Command>      // a handle: passing it copies nothing
    on_run: ui.Event<i64>               // the index of the command chosen
    on_close: ui.Event<void>
    @state query: String = ""
    @state selected: i64 = 0            // a row of the matches

    // Indexes of the commands that match the query, in order.
    fn matching(self): List<i64> {
        var matcher = fuzzy.matcher(self.query)
        var found: List<i64> = []
        for i, c in self.commands {
            if self.query.len == 0 {
                found.push(i)
            } else if const _ = matcher.score(c.title) {
                found.push(i)
            }
        }
        return found
    }

    fn move_by(mut self, by: i64) {
        const count = self.matching().len
        if count > 0 {
            self.selected = (self.selected + by + count) % count
        }
    }

    fn run(self, row: i64) {
        const found = self.matching()
        if row < found.len {
            self.on_run(found[row])
        }
    }

    fn command_row(self, index: i64, row: i64): ui.View<CommandPalette> {
        const c = self.commands[index]
        return Pressable(padding: 8, radius: 8, selected: row == self.selected,
            on_click: (me) => me.run(row)) {
            Text(c.title)
            Text(c.detail, style: Caption, color: Muted)
        }
    }

    fn view(self): ui.View<CommandPalette> {
        const found = self.matching()
        const count = found.len
        return Popover(width: 576, top: 72, blur: 24, on_dismiss: (me) => me.on_close()) {
            TextField(self.query, placeholder: "Search commands", autofocus: true,
                on_change: (mut me, text) => {
                    me.query = text
                    me.selected = 0
                },
                on_submit: (me) => me.run(me.selected))
            if count == 0 {
                Text("No matching commands", color: Muted, padding: 16)
            } else {
                ListView(count: count, row_height: 44, max_height: 300, scroll_to: self.selected,
                    row: (me, row) => me.command_row(found[row], row))
            }
            Row(gap: 12, padding: 8) {
                Text("↑↓ to move", style: Caption, color: Muted)
                Text("↵ to run", style: Caption, color: Muted)
                Text("esc to close", style: Caption, color: Muted)
            }
        }
            .on_key("up", (mut me) => me.move_by(-1))
            .on_key("down", (mut me) => me.move_by(1))
    }
}

// ---- The program around it.

async fn load_commands(): List<Command> {
    // In Vitre this asks the sidecar; any async function will do.
    return [
        Command { title: "Open settings", detail: "⌘," },
        Command { title: "New thread", detail: "⌘N" },
    ]
}

struct App implements ui.Component {
    commands: shared List<Command> = shared []
    palette_open: bool = false
    last_run: String = ""

    fn run_command(mut self, index: i64) {
        self.last_run = self.commands[index].title.copy()
        self.palette_open = false
    }

    fn view(self): ui.View<App> {
        return Window("Palette", width: 800, height: 600,
            on_key: [Key("cmd-k", (mut app) => app.palette_open = !app.palette_open)]) {
            Stack() {
                Column(padding: 16, gap: 8) {
                    Button("Commands", on_click: (mut app) => app.palette_open = true)
                    Text("Last run: {self.last_run}", color: Muted)
                }
                if self.palette_open {
                    CommandPalette(commands: self.commands, on_run: App.run_command,
                        on_close: (mut app) => app.palette_open = false)
                }
            }
            if self.commands.len == 0 {
                Effect(key: "commands", run: () => load_commands(),
                    then: (mut app, list) => app.commands = shared list)
            }
        }
    }
}

fn main() {
    ui.run(App {})
}
```

The program uses the palette in one line, `CommandPalette(commands: self.commands, on_run:
App.run_command, on_close: ...)`, and knows nothing of its query, selection or keys. The palette is
in the view only while it is open, so its state starts fresh each time it opens, and its exit
transition still plays. The commands are a `shared` list, so passing them as a prop copies a
handle, not the list. `ListView` builds only the rows on screen, calling its `row` function with the
component as a parameter; that function captured `found`, the matches computed for this view. The
file has grown since, with milestone U3, into Vitre's look: rows with icons, shortcuts and a
chevron under a section header, a borderless search field with its icon, the keyboard footer,
and keys from a keymap in Vitre's JSON form; the listing above is the design as first written.

#### A reusable component

React:

```jsx
function SearchBox({ placeholder = "Search", onSearch }) {
  const [query, setQuery] = useState("");
  return (
    <div className="row gap-8">
      <input value={query} placeholder={placeholder}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && onSearch(query)} />
      <button onClick={() => onSearch(query)}>Search</button>
    </div>
  );
}

// used:
<SearchBox onSearch={(query) => setResults(find(query))} />
```

Uni ([ui/search_box.uni](ui/search_box.uni)):

```uni
@experimental import ui

// A search field and a button. It keeps its own query, and tells its parent when to search.
pub struct SearchBox implements ui.Component {
    placeholder: String = "Search"
    on_search: ui.Event<String>
    @state query: String = ""

    fn view(self): ui.View<SearchBox> {
        return Row(gap: 8) {
            TextField(self.query, placeholder: self.placeholder, grow: 1,
                on_change: (mut me, text) => me.query = text,
                on_submit: (me) => me.on_search(me.query))
            Button("Search", on_click: (me) => me.on_search(me.query))
        }
    }
}

// ---- A program that uses it.

struct Library implements ui.Component {
    books: List<String> = ["Dune", "Emma", "Ulysses", "Middlemarch"]
    results: List<String> = []

    fn show_results(mut self, own query: String) {
        self.results = self.books.iter().filter((b) => b.contains(query)).map((b) => b.copy()).to_list()
    }

    fn view(self): ui.View<Library> {
        return Window("Library", width: 400, height: 300) {
            Column(gap: 12, padding: 16) {
                SearchBox(placeholder: "Find a book", on_search: Library.show_results)
                for title in self.results {
                    Text(title)
                }
            }
        }
    }
}

fn main() {
    ui.run(Library {})
}
```

Used anywhere, by any program, in one line:

```uni
SearchBox(on_search: (mut app, query) => app.results = find(query))
SearchBox(placeholder: "Find a file", on_search: App.show_results)   // a method fn(mut App, own String)
```

### 2.4 Components

**When to write one.** A part of the screen that is only drawing is a function:

```uni
fn stat(label: str, value: i64): ui.View<Dashboard> {
    return Column(gap: 2, padding: 12, background: Surface, radius: 8) {
        Text(label, style: Caption, color: Muted)
        Text("{value}", style: Heading)
    }
}
```

A part with state of its own (a query, a selection, whether it is expanded), or meant for other
programs, is a component. Functions are snake_case and components are types, so in a children
block `stat(...)` is a helper and `SearchBox(...)` is a component, and both read like elements.

**Writing one** is one struct (section 2.3 has four):

| Field | Is | Given by the parent as |
|---|---|---|
| `title: String` | a prop | `title: item.title` (a `str`; the component keeps a copy) |
| `items: shared List<Item>` | a prop | `items: self.items` (the handle is copied, not the list) |
| `count: i64 = 0` | a prop with a default | may be left out |
| `on_pick: ui.Event<i64>` | an event | `on_pick: (mut app, index) => ...`, or a method |
| `on_close: ui.Event<void>` | an event with no value | `on_close: (mut app) => ...`; called `me.on_close()` |
| `children: ui.Children` | its children | a block after the call: `Card(title: "x") { ... }` |
| `@state query: String = ""` | its own state | may be given, as the starting value only |

Every component also takes `key:`, as every element does.

**Props.** A prop is read again each time the parent builds its view, so it always shows the parent's
current data; the component's handlers may read props but not change them (a new error in the
E04xx range: "`title` is set by the parent"). A `String` or `List<T>` prop takes a `str` or `[T]`
and keeps a copy, the cost `Text` has for its text; for large data the parent keeps a `shared`
value and the prop is a handle, which costs one count update. Plain values (numbers, `bool`, plain
structs) are copied as always. Nothing a component holds is a view into its parent, so props need
not be copyable and nothing can dangle.

**State.** An `@state` field is made from its default (or from the parent's argument, used only
then) the first time the component appears at its place in the tree, and kept until it leaves. To
start a component over, the parent changes its `key:`, or takes it out of the view, as the palette
above is when it closes.

**Events.** `ui.Event<T>` is a function type, `fn(T)`, and an `Event<void>` is `fn()`. The parent
gives a `fn(mut Parent, own T)`; the framework wraps it in a function that, when the component calls
it, copies the value and queues the parent's handler with it. The queued handlers run as soon as the
component's handler returns, innermost component first, in the order they were called, and then
every changed component's view is rebuilt. Because the event is only a function of the value, the
component does not know its parent's type, and works under any parent.

**Children.** A `children: ui.Children` field receives the trailing block of the call. The children
are built by the parent, so their handlers change the parent; the component places them with
`Slot(self.children)`:

```uni
struct Card implements ui.Component {
    title: String
    children: ui.Children

    fn view(self): ui.View<Card> {
        return Column(gap: 8, padding: 16, background: Surface, radius: 12) {
            Text(self.title, style: Heading)
            Slot(self.children)
        }
    }
}

// used:
Card(title: "Appearance") {
    Switch(self.dark, label: "Dark mode", on_toggle: (mut app) => app.dark = !app.dark)
}
```

**How a `View<SearchBox>` sits inside a `View<App>`.** A component call is only allowed where a
`View<P>` is expected, and makes one: a node that holds the component's props and its event
functions, type-erased behind an interface of the framework's, so the parent's tree never mentions
the component's type. When the framework builds that node it finds the component's retained state
by identity, puts the new props beside it, and calls `view`, which gives the subtree a
`View<SearchBox>`; handlers in that subtree are applied to that instance, and handlers of the
parent's reach it only through the event functions. The two kinds of view never mix: an element
built inside `SearchBox.view` cannot hold an `App` handler, which the types enforce.

### 2.5 How layout reads

Layout is flexbox (section 3.4), spelled with four containers and a few arguments:

| You want | You write |
|---|---|
| Children top to bottom | `Column(gap: 8) { ... }` |
| Children side by side | `Row(gap: 8) { ... }` |
| Children on top of each other (a badge on an icon, a popover over the page) | `Stack() { ... }` |
| One box around one child, with padding, a background or a border | `Box(padding: 12, background: Surface, radius: 8) { ... }` |
| Push the rest to the far end | `Spacer()` |
| A child that takes the space left | `grow: 1` on the child |
| Line children up across the row or column | `align: Center` (or `Start`, `End`, `Stretch`, `Baseline`) |
| Spread them along it | `justify: SpaceBetween` (or `Start`, `Center`, `End`, `SpaceAround`) |
| Space inside an element | `padding: 16`, or `padding_x: 12, padding_y: 8`, or `padding_top: 4` |
| A fixed or limited size | `width: 576`, `height: 44`, `min_width: 200`, `max_height: 300` |
| Scrolling | `Scroll() { ... }` for a little content, `ListView(...)` for a lot |

Every element is a box, so the box arguments (`padding`, `width` and its relatives, `grow`,
`background`, `border`, `radius`, `opacity`, `key`) work on all of them, `Text` included. That is
one way to do each thing: there is no `Padding` wrapper and no `.padding()` modifier.

Numbers are logical pixels, and integer literals stand for them: `gap: 12`, not `gap: 12.0`
(section 5.1, F3).

### 2.6 How styles and theming read

Styling is named arguments, with values that name a role rather than a colour:

```uni
Text("Hi", size: 20, weight: Bold, color: Accent)
Text("Updated 2 minutes ago", style: Caption, color: Muted)
Box(background: Surface, border: Subtle, radius: 12, padding: 16) { ... }
Button("Delete", style: Danger, on_click: (mut app) => app.delete_selected())
```

- **Colours are theme tokens**: `Foreground`, `Muted`, `Accent`, `Primary`, `Danger`, `Success`,
  `Warning`, `Border`, `Subtle`, `Surface`, `Elevated`, `Popover`. They are members of `ui.Color`,
  written without the type name where a colour is expected (F2). The window's theme turns them into
  colours when it paints, so switching between light and dark, or changing Vitre's glass opacity,
  repaints without building anything. A colour that is not a token is `Rgb(0.2, 0.4, 1, 1)` or
  `Hex("#366ffb")`.
- **Text styles are tokens too**: `Title`, `Heading`, `Body`, `Caption`, `Code`, each a font, size,
  weight and line height from the theme; `size:`, `weight:` and `font:` adjust one.
- **Widget styles** are named variants: `Button(style: Primary)`, `Ghost`, `Outline`, `Danger`.
- **The theme** is a plain struct of token values, chosen per window:
  `Window("Vitre", theme: vitre_theme(self.dark, self.glass_opacity)) { ... }`, where `vitre_theme`
  is your function returning a `ui.Theme` (Vitre's loads `themes/vitre.json`). There is no cascade
  and no inheritance between styles, except that text arguments (`style`, `color`, `font`) set on a
  container apply to the text inside it, as in CSS.
- **A look you reuse** is a function or a component (section 2.4), with a name you chose.

**Modifiers** are kept for the few things that wrap behaviour around any view, including one a
function or component of yours returned, where a named argument would have to be added to each:

| Modifier | Does |
|---|---|
| `.on_key(chord, handler)` | Runs the handler when the keys are pressed while focus is inside this view: `"up"`, `"escape"`, `"cmd-k"`, `"cmd-k cmd-s"` (checked when the view is first built, in a debug build). An element written in the view takes the same as an argument, `on_key: [Key("up", handler), ...]`; both forms stay (decision 0017) |
| `.context_menu() { items }` | A menu on right-click or Control-click |
| `.tooltip(text)` | A tooltip on hover |
| `.animated(curve)` | Changes to this view's size, position, opacity and colours move on `curve` (`Spring`, `Smooth`, `Snappy`) instead of jumping |
| `.transition(kind)` | How the view enters and leaves (`Fade`, `Rise`, `Scale`, `SlideLeft`) |

### 2.7 Conditions, loops, keys

Inside a children block (F1), `if`, `match` and `for` decide which children exist, as `{cond &&
...}`, ternaries and `.map` do in JSX:

```uni
Column(gap: 8) {
    if self.loading {
        Spinner()
    } else if self.items.len == 0 {
        Text("Nothing yet", color: Muted)
    }
    for item in self.items {
        Row(key: item.id) {
            Text(item.title, grow: 1)
            if item.starred {
                Icon(Star, label: "Starred")
            }
        }
    }
    match self.status {
        Offline => Text("Offline", color: Warning)
        Online => {}
    }
}
```

An element's identity is its position among its parent's children, so the framework can keep its
hover, focus, scroll position, text selection and, for a component, its `@state` from one build to
the next. In a list whose rows can be added, removed or reordered, give each row `key:` with
something unique to it (an `i64` id, never the index), so its identity follows the row and not the
position. `const` and `var` may appear in a children block, to name a value used by the elements
after it, such as an id a handler captures.

### 2.8 Lazy content: long lists and canvases

A children block is built at once. Content that is built later, or only in part, takes a function
that is given the component as a parameter instead of capturing it:

```uni
ListView(count: self.threads.len, row_height: 28, row: Sidebar.thread_row)

fn thread_row(self, i: i64): ui.View<Sidebar> { ... }     // a method of Sidebar
```

`ListView` calls `row` for the visible rows only, after layout has decided which they are, with the
component the framework holds. Variable-height rows give `estimated_height:` instead and are
measured as they appear; `anchor: Bottom` keeps a chat at its newest message while messages stream
in. `Canvas(paint: Chat.draw_orb)` works the same way, with a painter, the size and the time:
`fn draw_orb(self, mut p: ui.Painter, size: ui.Size)`. And `Memo(version: self.feed_version, build:
Chat.feed)` builds `feed` only when `version` changes, for subtrees that are expensive and rarely
change.

The rule is the same everywhere: *functions the framework calls later get the component as a
parameter (read-only to build, `mut` to change it) and capture only copies*.

### 2.9 Text fields

`TextField(value, on_change: ...)` is controlled, as in React: it shows `value`, and each edit calls
`on_change` with the new text, which the handler usually stores:

```uni
TextField(self.query, placeholder: "Search", on_change: (mut me, text) => me.query = text)
```

The handler may also refuse or rewrite the edit (`me.code = text.to_upper()`), and the field shows
what the component holds next time. The editing state that is not the text (the selection, the
composing text of an input method, undo history) is retained by the framework under the field's
identity, which is also where the platform's input method asks its questions: in the middle of a
key press, synchronously, it reads the selected range, the text around it and the rectangle of a
character, and the framework answers from its own copy of the last value. The program never sees
any of it.

The editor of a large document is the exception (section 6.1): copying a 100,000-line file on each
keystroke would not do, so `Editor(self.document)` takes an `editor.Buffer`, a handle to a `shared
mut` rope that both the program and the editor element reach.

### 2.10 Async work: `Effect` and `Stream`

Async work is declared in the view, as SwiftUI's `.task` and React's `useEffect` do, and its result
comes back through a handler:

```uni
if self.open_path != "" {
    const path = self.open_path.copy()
    Effect(key: self.open_path, run: () => load_file(path), then: (mut app, result) => app.file = result)
}
```

where `load_file` is any `async fn`, here one that reads on a worker thread:

```uni
async fn load_file(own path: String): Result<String> {
    return await spawn(() => fs.read_text(path))
}
```

- An `Effect` starts its task the first time it appears with its `key` (any value with `Hash`: a
  path, an id, a string), and its `then` handler receives the task's result (by `own`, so it moves
  into the component without a copy).
- When the `Effect` leaves the view, or its `key` changes, the task is cancelled: it stops at its
  `await` and its result never arrives. In Vitre, a file read for tab A finishing after the user
  went A, B, A again landed on the wrong tab, and was fixed by hand; here the key makes it
  impossible.
- `Stream(key:, run: (out) => pump(url, out), each: (mut app, chunk) => app.terminal.feed(chunk))`
  is the same for a task that produces many values: it sends each on the channel `out`, and `each`
  applies them in order, batched so that a burst of terminal output costs one build
  ([ui/terminal_stream.uni](ui/terminal_stream.uni)).
- An `Effect` inside a component changes that component: its handlers get `me`.
- Uni's tasks run on the main thread, taking turns at each `await`, with the event loop running
  inside the platform's run loop (section 5.5), so the interface needs no locks. Blocking and
  CPU-heavy work runs under `spawn` inside the task, as `load_file` does.
- What a task keeps, it owns: `run` captures copies (`path` above), since the task outlives the
  view that started it.

### 2.11 Keeping a large program tidy

**Split the state into structs with methods.** The program's component need not be one flat bag of
fields. Group them, give each group methods, and handlers stay one line:

```uni
struct Palette {
    open: bool = false
    recent: List<i64> = []

    fn close(mut self) {
        self.open = false
    }
}

struct App implements ui.Component {
    palette: Palette = Palette {}
    sidebar: Sidebar = Sidebar {}
    threads: Threads = Threads {}

    fn view(self): ui.View<App> {
        ...
        Button("Close", on_click: (mut app) => app.palette.close())
        ...
    }
}
```

This is the plain way: ordinary structs, ordinary methods, tested by calling them.

**Move what a part owns into a component.** State that only one part of the screen uses (a query, a
selection, whether a section is expanded) belongs in that part's component as `@state`, not in the
program's struct; the program then hears only the events it cares about. Vitre's palette, explorer
tree, model picker and settings forms are components; its threads, projects and settings are the
program's.

**Methods as handlers.** A `mut self` method is a `fn(mut Self)`: `Button("+", on_click:
Counter.increment)`, and a method `fn(mut self, own T)` is an event handler for `ui.Event<T>`:
`on_run: App.run_command`.

**Messages and `update`**, as in Elm. When a program wants every change to be a value it can log,
replay, test or send from a task, it declares a message enum, implements `ui.Update<Msg>` as well,
and sends messages instead of writing closures:

```uni
enum Msg {
    Increment
    Decrement
    Reset(to: i64)
}

struct Counter implements ui.Component, ui.Update<Msg> {
    count: i64 = 0

    fn update(mut self, msg: Msg) {
        match msg {
            Increment => self.count += 1
            Decrement => self.count -= 1
            Reset(to) => self.count = to
        }
    }

    fn view(self): ui.View<Counter> {
        return Column(gap: 12, padding: 16) {
            Text("Count: {self.count}", size: 20)
            Row(gap: 8) {
                Button("-", on_click: ui.send(Decrement))
                Button("+", on_click: ui.send(Increment))
                Button("Reset", on_click: ui.send(Reset(0)))
            }
        }
    }
}
```

`ui.send(msg)` makes the handler `(mut app) => app.update(msg)`; the message type is the one the
component's `Update` names, which is how the bare `Decrement` is understood (F2, F8). Messages and
closures mix freely in one view, so a program can move to messages one screen at a time.

### 2.12 Retained state and animation

The framework keeps, keyed by identity (position and `key:`), what belongs to the screen: each
component's `@state`, hover and press, focus, scroll offsets, text selection and composition, the
measured size of each element, and animations in flight. It is dropped when its element leaves the
view.

Animation is declared, so `view` never sees time:

- `.animated(Spring)` makes changes to a view's size, position, opacity and colours move, from
  whatever they were to what the new view says. The dock sliding open is `Column(width: if
  self.dock { 320 } else { 0 }) { ... }.animated(Spring)`; a dialog growing to fit its content is
  `.animated(Spring)` on the dialog, which animates to its measured size.
- `.transition(Rise)` says how a view appears and disappears; a view leaving is kept on screen,
  inert, until its transition ends.
- Springs keep their velocity when a target changes mid-flight; Reduce Motion makes every animation
  arrive at once; a hidden window advances nothing.
- Continuous motion (Vitre's orbs) is a `Canvas` whose paint function gets the time, with
  `animating: self.thinking` to say when frames are needed.

### 2.13 Accessibility

Every element has a role (button, text, list, row, text field, image, group) that it sets itself,
and its label is its text. Elements with no text require one: `IconButton(Trash, label: "Delete")`
and `Image(src, label: ...)` take `label` as a required argument, so leaving it out is an ordinary
missing-argument error, with no rule special to `ui` in the compiler. The framework keeps the
accessibility tree from the laid-out view and answers the platform's queries from it; a screen
reader's action (press, increment, focus, scroll) runs the same handler a click or key would. Tests
find elements by role and label (section 3.9), which keeps labels honest.

### 2.14 Live reload and tests

`ui.run` hands the program's component to `uni dev` (docs/live-reload.md) after each change, and
the framework keeps every other component's `@state`, so saving a file changes the running program
with everything in place: the text typed, the row selected, the scroll position. A test runs a
component without a screen, the program's or any other:

```uni
test "the counter counts" {
    var app = ui.testing.start(Counter {})
    app.click(role: Button, label: "+")
    app.click(role: Button, label: "+")
    assert app.root.count == 2
    app.expect_text("Count: 2")
    app.expect_png("golden/counter.png")
}

test "the search box reports its query" {
    var t = ui.testing.start(SearchBox {})
    t.type_text(role: TextField, label: "Search", text: "rope\n")
    assert t.events == ["on_search(\"rope\")"]
}
```

### 2.15 What else was considered

- **One state for the whole program, and nothing else** (this proposal's previous version:
  `view(state)`, every handler `fn(mut AppState)`). Simple for a counter, but every query, selection
  and expanded flag of every panel lives in one struct, and a reusable part needed `.inside(...)`,
  below. Splitting the state into structs with methods (section 2.11) keeps much of it tidy; local
  `@state` in components keeps the rest where it is used.
- **`.inside((mut app, change) => change(mut app.palette))`**, which placed a view of a part of the
  state inside a view of the whole. It worked, but it was the one line a beginner could not read,
  and every use repeated where the part lived. Components with props and events replace it.
- **A `Component(SearchBox {}) { (me) => search_box(me, on_search: ...) }` wrapper**, which made
  local state possible without new syntax. Two callbacks and two levels of nesting for what JSX
  writes as one tag; component call syntax makes it one call.
- **A markup literal, as JSX** (`<Column gap={12}><Text>Hi</Text></Column>`). It reads well to web
  developers, but it is a second grammar inside expressions, with its own rules for attributes,
  escapes, whitespace and closing tags, its own error messages, and its own support in `uni fmt`,
  the language server and every tool that reads Uni. Children blocks give the same shape with
  Uni's own grammar: a call, named arguments, a block.
- **Children as list literals, as Flutter** (`Column(children: [Text("a"), Text("b")])`). It works
  today, but brackets and commas are noise, and `if` and `for` cannot appear inside (Flutter added
  collection-`if` and collection-`for` to Dart for exactly this).
- **A frame parameter, immediate-mode style** (`f.column(...)`, as this proposal first had it).
  Every function that builds part of the screen needs `mut f`, nested blocks that use `f` do not
  compile (E0208: the call changes `f` while the block uses it), and beginners must learn the frame
  before the first button.
- **Elements as lowercase functions** (`column(gap: 12) { text("Hi") }`). No language change for
  names, but a variable called `text`, `row`, `list` or `title` hides the element of that name in
  its block, and Uni has no `import ui.*`, so every element would be imported by name or written
  `ui.text`.
- **Elements as variants of an enum.** Capitalised and found by type already, but a variant's fields
  must own their data, so every displayed string would need `.copy()` (`Text(item.title.copy())`),
  and a variant cannot be generic in a type of its own (an `Effect` over the task's result type).
- **Call syntax for every struct** (`Point(x: 1, y: 2)`). It would give components their syntax for
  free, but every other struct would have two ways to be built. Call syntax is for component types
  only, where the call means more than building the struct: it places the component in a view.
- **Components recognised by shape** (any struct with `fn view(self)`) rather than by
  `implements ui.Component`. One word shorter, but a struct would change how it can be used by
  gaining a method, and the compiler could not say "this is not a component" with a reason.
- **Messages required, as Elm and iced** (`View<Msg>`, `update` for every program). Scales well,
  but a counter needs an enum, a function and a `match` before it counts; kept as the option in
  section 2.11.
- **Turning a message into a handler implicitly** (`on_click: Increment` with no `send`). Shorter,
  but a conversion the reader cannot see, which design rule 2 forbids.
- **Hooks** (React's `useState`). State hidden in the order of calls, with rules (no hooks in
  conditions or loops) that beginners break first. `@state` is a field, declared once, visible in
  the type.
- **Two-way bindings** (SwiftUI's `$name`, `TextField(bind: self.name)`). Shorter for forms, but a
  binding is a reference to a place that outlives the view, which needs `&mut` returns or lenses;
  the explicit `on_change` is one line. A later addition if forms prove it worth it (section 8).

## 3. Layers and modules

```
   program:   components: props, @state, view, handlers        (Uni)
 ─────────────────────────────────────────────────────────────────────
   ui.widgets  buttons, fields, lists, menus, dialogs, tabs…     (Uni)
   ui.editor   rope, selections, highlighting, editing           (Uni + tree-sitter)
   ui.term     VT parser, grid, rendering                        (Uni)
   ui.markdown document model and rendering                      (Uni + md4c)
 ─────────────────────────────────────────────────────────────────────
   ui core     View, elements, components, identity, retained state,
               input routing, focus, keymap, animation, theming,
               accessibility tree, tests                         (Uni)
   ui.layout   flexbox                                           (Uni)
   ui.text     fonts, shaping, bidi, line breaking, wrapping,
               glyph cache and atlas                             (Uni + HarfBuzz,
                                                                  FreeType/CoreText)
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
| Run loop | Integration with the platform's loop (section 5.5); a frame clock from the display (CADisplayLink, AChoreographer) that runs only while something animates or a frame is due |
| Input | Pointer (move, buttons, modifiers, click count, pressure), scroll with phases and momentum, trackpad gestures (magnify, rotate, swipe), touch on iOS and Android, keys with physical and logical values, modifier changes, key repeat |
| Text input | The platform's IME protocol (NSTextInputClient, UITextInput, GameTextInput) answered from the focused field's retained editing state: marked text, selected range, character rectangles, dictation, the emoji picker, autocorrect on mobile |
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
| Shaping | HarfBuzz on every platform, so a line shapes the same on macOS, Android and in Linux CI, given the same font. *Built*: `std font` ([docs/std/font.md](../std/font.md)) over HarfBuzz 15.2.0 vendored as source, with runs given a byte range, script, direction, language and features, fallback across a list of fonts per run, and the shaping cache below |
| Bidirectional text | In Uni, `std unicode` (UAX #9): paragraph levels, visual runs and reordering per line, mirroring. *Built*: [docs/std/unicode.md](../std/unicode.md), passing BidiTest.txt and BidiCharacterTest.txt in full |
| Line breaking | In Uni, `std unicode` (UAX #14 and UAX #29): break opportunities with CSS's tailorings, grapheme clusters, words, sentences, script runs; wrapping in Uni over shaped advances. *Built*, passing Unicode's break tests in full |
| Rasterisation | CoreText on Apple systems (so text looks like the platform's: same hinting, weight and gamma), FreeType elsewhere, grayscale antialiasing with subpixel positioning (four horizontal positions per glyph). *Built* with FreeType 2.15.0 on every system for now, unhinted, colour from COLR version 0 |
| Glyph atlas | In Uni: an A8 atlas for glyphs and a BGRA atlas for colour glyphs and images, shelf-packed, grown and evicted by use. *Built*: `font.Atlas` and `font.GlyphCache` |
| Layout cache | Shaped runs keyed by text, font run and size, kept for the frame they were used in and the one before (as GPUI does), so steady-state frames shape nothing. *Built*: `font.ShapeCache` |
| Line layout | A line is runs of glyphs with positions; wrapping, alignment, truncation with ellipsis, tab stops, hit-testing (point to index), caret and selection rectangles, IME underlines, all in Uni. *Built*: `std text` ([docs/std/text.md](../std/text.md)): itemizing by script, level and style, fallback by grapheme, greedy wrapping with emergency breaks, truncation, alignment and justification, line heights on the pixel grid, visual order, hit-testing with affinity across direction changes, selection rectangles, moving by graphemes, words and lines; tab stops not yet |
| Rich text | Runs with font, weight, style, size, colour, background, underline, strikethrough, and inline boxes for chips and images, as Vitre's inline code chips and mention chips need. *Built*: spans with size, weight and slant (choosing the face from the font list), colour, underline and strikethrough, `RichText` and `Span` in `ui`; backgrounds and inline boxes not yet |

### 3.4 Layout

**Flexbox written in Uni**, not a binding. The choice was between writing it and binding Yoga (C++
with a C API) or Taffy (Rust, no stable C API):

- Layout runs over thousands of nodes and calls back into text measurement. In Uni it works on flat
  arrays built from the view tree, with no per-node C allocations and no callbacks crossing a
  language boundary with user data.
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

Lengths are logical pixels as `f64` in the API, written as integer literals where they are whole
(`gap: 12`, F3); the scene converts to `f32` device pixels, rounding edges to the pixel grid as GPUI
does.

**What is built (U0).** The engine is the experimental standard module `layout`
([compiler/std/layout.uni](../../compiler/std/layout.uni), documented in
[docs/std/layout.md](../std/layout.md)), a module of its own rather than `ui.layout` until the
standard library has submodules; `ui` drives it and a program may use it alone. It is Yoga's
algorithm translated to Uni: a `Tree` of nodes in flat lists, kept across frames, each with a
plain `Style` (direction, justify, the three aligns, wrap, gaps, padding, margin and border, sizes
with minimums and maximums in points or percent, grow, shrink and basis, aspect ratio, absolute
position with insets, hidden nodes, scrolling); leaves with a size of their own or measured
through a generic `Measure` given to `compute_with`, for text; Yoga's caches, so a node whose
style, children and space did not change is not laid out again; and rounding to the pixel grid
of a scale factor. Left out for now: right to left, `position: static`, `display: contents`,
`box-sizing: content-box` and baseline functions. It passes the 436 of Yoga's generated
conformance tests that use only what it has, and agrees with Yoga 3.2.1, built from source in
the differential test, on 2,897 of 3,000 random trees, the rest being three documented places
where Yoga's `f32` arithmetic or its cache gives a size that depends on rounding or on the order
of its work. A 10,101-node tree lays out in about 6 ms from nothing and 0.1 ms after one text
changes, against Yoga's 16 ms and 1.3 ms. The Yoga test is a harness in `compiler/tests/`
that builds Yoga with the C++ compiler, not native sources in packages (section 5.7), which
are left for U1, where HarfBuzz needs them in every program and not only in one test.

### 3.5 Elements and widgets

Every element is a constructor of `ui.View<S>` (F2), with named arguments and defaults, so the list
below is also what a program can write without an import.

**Primitives**, which the core lays out and paints itself: `Window`, `Column`, `Row`, `Stack`, `Box`,
`Spacer`, `Divider`, `Text` (rich text with runs: `Text() { Span("a") Span("b", weight: Bold) }`),
`Image`, `Icon`, `Svg`, `Canvas` (a paint function given the component, a painter, the size and
the time), `Scroll`, `ListView` (virtualised: uniform rows, and variable rows with measured heights and
anchoring), `Native` (a platform view), `Popover`, `Dialog`, `Sheet` and `Tooltip` (layers: new
stacking contexts with focus trapping and outside-click dismissal), `Memo`, `Slot` (where a
component places the children its parent gave it), and the two non-visual ones, `Effect` and
`Stream`.

**Widgets**, written in Uni from the primitives, the first set chosen by what Vitre uses from
gpui-component:

| Group | Widgets |
|---|---|
| Actions | `Button` (styles `Primary`, `Secondary`, `Ghost`, `Outline`, `Danger`; sizes), `IconButton`, `Toggle`, `Segmented`, `Link`, `Pressable` (any content that can be clicked and selected) |
| Choice | `Checkbox`, `Radio`, `Switch`, `Select`, `ComboBox`, `Slider`, `Stepper` |
| Text | `TextField` (kinds `Plain`, `Email`, `Password`, `Number`, `Search`), `TextArea`, selectable rich text |
| Collections | `ListView`, `Tree` (the file explorer), `Table` with resizable columns, `Tabs`, `Accordion`, `Breadcrumb` |
| Overlays | `Popover`, `Menu` and `.context_menu`, `Tooltip`, `Dialog`, `Sheet`, `Toast`, `HoverCard` |
| Structure | `Sidebar`, `Split` with draggable dividers, `Dock` with a tab strip, `TitleBar`, `StatusBar`, `SettingsPage` |
| Feedback | `Progress`, `Spinner`, `Skeleton`, `Badge`, `Avatar` |
| Large | `Editor` (`ui.editor`), `Terminal` (`ui.term`), `Markdown` (`ui.markdown`), `Diff`, `Chart` (for Vitre's inline visuals) |

The large widgets live in submodules but are constructors of `View` like the rest, so a program
writes `Editor(self.document)` with no import beyond `ui`. Widgets with state of their own (`Tree`,
`Tabs`, `ComboBox`) are written as components (section 2.4) inside the module, the same way a
program writes its own.

### 3.6 Animation

Section 2.12 gives the program's side: `.animated(curve)`, `.transition(kind)`, and a `Canvas` that
gets the time. Underneath, animations are retained state keyed by identity:

- For each animated element, the window keeps the presented value of each animatable property
  (bounds, opacity, colours, offset) and moves it toward what the latest `view` asked for, on a
  damped spring or an eased curve, from the display's timestamp. A spring keeps its velocity when
  its target changes mid-flight, which is what makes interrupted transitions look right.
- Measured sizes are targets too, so content can animate to its natural height (Vitre's dialogs
  animate width and measured body height; its dock and sidebar keep their content while sliding).
- Moving an animation repaints; it does not call `view`.
- Reduce Motion makes every animation arrive at once; the program does nothing for it.
- A window that is hidden or occluded stops advancing animations and asks for no frames.

The display link runs only while something animates, a frame was requested, or a task needs a
redraw; at rest nothing runs.

### 3.7 Theming

A `ui.Theme` is a plain Uni struct: a colour for each token of section 2.6 (with paired
foregrounds), the text styles, radii, spacing steps, and the fonts. A `Window` takes one
(`theme:`), defaulting to the platform's light or dark appearance; a program builds its own, and can
load it from JSON with `std json` (Vitre's `themes/vitre.json` maps directly). Tokens are resolved
when the window paints, so changing the theme repaints without calling `view`. The only inherited
properties are the text ones (style, font, size, weight, colour), which flow down the tree as in CSS
and GPUI. Glass is a theme concern too: surface tokens carry an alpha that follows the user's
transparency setting, computed as Vitre's `glass.rs` does.

### 3.8 Input, focus and the keymap

Pointer input is hit-tested against the laid-out tree, topmost layer first, honouring clips. Focus
is an element identity the window keeps: Tab and Shift-Tab follow tab order, `autofocus: true` takes
focus when an element first appears, `focused: self.editing == Name` moves it when the expression
becomes true, and a layer traps focus while open and gives it back when closed. Keys go to the
keymap before the focused element, as in GPUI: `.on_key("cmd-k", handler)` binds a chord within a
subtree, and an application keymap loaded from JSON maps chords to named actions in key contexts
(`Editor`, `Terminal`, `Palette`, set with `key_context:` on an element), which `.on_action("save",
handler)` connects to handlers. Bindings are data, editable at run time, which Vitre's settings
need. Unbound keys reach the focused element and then the text input.

### 3.9 Testing

`ui.testing` runs a component with the headless platform, in-process, inside a `test` block
(section 2.14):

```uni
test "deleting the first item keeps the second" {
    var app = ui.testing.start(Todo {})
    app.type_text(role: TextField, label: "New item", text: "milk\n")
    app.type_text(role: TextField, label: "New item", text: "bread\n")
    app.click(role: IconButton, label: "Delete milk")
    assert app.root.items.len == 1
    app.expect_text("bread")
    app.expect_png("golden/todo-after-delete.png")
}
```

- **Methods**: the cheapest tests call a component's methods (`todo.add()`) and check its fields,
  no window needed.
- **Interaction**: `click`, `type_text`, `press("cmd-k")`, `scroll`, `drag`, `compose` (marked text,
  as an input method sends it) against elements found by role and label, or by key. A component
  started alone records the events it sends (`t.events`), so it is tested without a parent.
- **Time**: the test's clock moves only when the test says (`app.advance(ms: 16)`), so animations,
  debounces and effects are deterministic; an `Effect`'s task can be replaced by a value with
  `app.finish_effect("signup", Ok(()))`.
- **Layout snapshots**: the rectangle of every element, as text.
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
| Text | Unicode segmentation, line breaking, bidi and script runs (`std unicode`), caches, line layout, wrapping, hit-testing, selection, glyph atlas packing | HarfBuzz (shaping), CoreText (Apple raster and fonts), FreeType (raster elsewhere), fontconfig (Linux fonts) |
| Scene and renderer | Scene, batching, atlases, pass structure, both backends' logic | Metal (through Objective-C), Vulkan (C, through the loader) |
| Shaders | Written once in GLSL | glslang and SPIRV-Cross at build time (section 5.10) |
| Images | Caching, scaling, atlas upload | stb_image (PNG, JPEG, GIF), libwebp, an SVG rasteriser (plutosvg or nanosvg; section 8) |
| Platform layers | All, over generated bindings | AppKit, UIKit, QuartzCore, WebKit, Foundation (Objective-C runtime); Android NDK and JNI; GameTextInput (C, from the Android Game Development Kit) |
| Accessibility | Tree, diffing, actions | Platform protocols only |
| Editor | Rope, selections, multi-cursor, undo, folding, vim mode, highlighting spans | tree-sitter and its grammars (C) |
| Terminal | VT parser, grid, scrollback, selection, rendering | |
| Markdown | Document model, incremental re-parse of streams, rendering | md4c (C, CommonMark with tables, task lists, strikethrough, autolinks) |
| Diff | Myers and histogram diff, intra-line refinement | |
| PNG encoding for tests | All (with `std compress`) | |

## 4. Platforms

This section covers the three platforms planned first. Windows and desktop Linux, added by
[decision 0023](../decisions/0023-five-platforms.md), are in [platforms.md](platforms.md).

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
| Run loop | CFRunLoop (section 5.5) | CFRunLoop | ALooper | Uni's own loop |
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
  to the standard library (section 5.9).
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

### 5.1 The syntax features

Section 2's syntax needs seven changes to the language, and the messages option one more. F1 to F4
and F7 are general: none mentions `ui`, and each is useful elsewhere. F5 and F6 are about
components, and name `ui.Component` the way the language already names `Display` (SPEC.md section
11): an interface the compiler knows. F1 to F7 are built: F1, F2 and F7 by decision
[0015](../decisions/0015-children-blocks-and-implicit-members.md) (SPEC.md sections 8.2, 9.1 and
9.2), F3 and F4 by [0016](../decisions/0016-closure-modes-and-float-literals.md), and F5 and F6 by
[0017](../decisions/0017-component-types.md) (SPEC.md section 11.1), each with the precise rules its
record gives. F8 is not built.

**F1. Children blocks. Built** (decision 0015, SPEC.md section 8.2). SPEC.md section 8.2 lets a
block after a call stand for a last parameter of type `fn()`. The same block may stand for a last
parameter of type `List<T>`:

```uni
Column(gap: 12) {
    Text("a")
    if wide { Text("b") }
    for name in names { Text(name) }
}
// is Column(gap: 12, children: <a List<View<S>> of the elements above, in order>)
```

- The block is a *children block* when the last parameter of the function called has type
  `List<T>` (by any mode); the existing rule applies when it has type `fn()`. A block after a call
  whose last parameter is a list is an error today, so no program changes meaning. The call keeps its
  parentheses, even when empty (`Stack() { ... }`), as the grammar of section 23 already requires
  for trailing blocks; so `Name { ... }` stays a struct literal and nothing is ambiguous.
- Each expression statement of type `T` adds its value to the list, in the order the statements
  run. An expression statement of type `void` runs and adds nothing (a `print` while debugging). Any
  other type is an error (a new code in the E04xx range), which names `T`.
- `if`, `else if`, `else`, `match` arms, `for` and `while` bodies are children blocks too, adding
  whatever their statements add, zero or more. `break` and `continue` work in loops. `const` and
  `var` declare names for the statements after them.
- Assignments, `return`, `defer` and `await` are not allowed in a children block (E0405, as in a
  trailing block): it describes a list; it does not run a function.
- A component call (F5) whose component has a `children` field takes a children block the same
  way: `Card(title: "Settings") { ... }`.
- The values are worked out in the order written (decision 0003), the list is made with the
  capacity of the elements written outside loops, and it is passed as the argument. The cost is
  the list, as with a list literal.
- **Beyond UI**: any builder of a list reads better with it. `List.of`, a new function in the
  standard library taking `own items: List<T>`, makes it available everywhere (with its
  parentheses, as the rule above says: `List.of() { ... }`):

  ```uni
  const args = List.of() {
      "build"
      if release { "--release" }
      for f in files { f.copy() }
  }
  ```

  and so do menus, HTML and XML writers, SQL builders, `bson.doc`, test tables and command-line
  definitions.

**F2. Implicit members, and constructors that read like variants. Built** (decision 0015, SPEC.md
section 9.2, which also looks in both sides of an expected `Result<T, E>`, with E0148 when both
have the name). Before it, a variant was written `Type.Variant` in expressions and bare only in
`match` patterns.

- Where an expression's expected type is known to be a type `T`, or `T?`, a PascalCase name may be
  written without `T.` when it names a member of `T`: a variant of the enum `T`, or a constructor of
  `T`. `align: Center`, `color: Muted`, `return Sent`, `take(Increment)`, `Text("Hi")` where a
  `View<S>` is expected. The expected type comes from where the expression is: a parameter, a field,
  a declared variable, a return, a children block, the other operand of `==` and `!=`, a `match` arm
  whose result type is known. For a chain (`Text("a").tooltip("b")`), the chain's first name is
  looked up in the type the chain is expected to produce, when every call in it returns that type
  (Swift's rule for implicit member chains).
- The member is looked up before names in scope. A PascalCase name used as a value (not followed
  by `.`, `<` or `{`, which make it a type) can otherwise only be a variant of the prelude (`Some`,
  `None`, `Ok`, `Err`), since functions and locals are snake_case; and where an optional is expected,
  those four keep their meaning. So the lookup changes no program that compiles today. Generic types take their arguments from the expected type: `Text("Hi")`
  where a `View<Counter>` is expected is `View<Counter>.Text("Hi")`.
- **Constructors.** A static function declared in a type's body whose result type is that type (with
  its type arguments) is a *constructor*, and may be named in PascalCase, which SPEC.md section 3
  otherwise reserves for types and variants. It is called like a variant: `ui.View.Column(...)`, or
  `Column(...)` where the type is known. The naming rule stays checked: a PascalCase static function
  that does not return its own type is an error, with a fix that renames it.
- **Beyond UI**: `align: Center`, `level: Warning`, `kind: Email`, `return Ok(Done)` everywhere
  an enum is expected; and constructors that hide a representation behind something that reads
  like a variant: `Duration.Seconds(5)`, `Color.Hex("#fff")`, `Edges.All(8)`, `Version.Parse("1.2")`
  for library types that are structs inside.

**F3. Integer literals where a float is expected. Built** (decision
[0016](../decisions/0016-closure-modes-and-float-literals.md), SPEC.md section 4). An integer literal whose
expected type is `f32` or `f64` is a literal of that type: `gap: 12`, `const x: f64 = 1`,
`scale(v, 2)`. It must be exact in the type (every integer up to 2^53 for `f64`, 2^24 for `f32`,
and larger ones that have no more significant bits), or it is E0105, the code of a literal that
does not fit, whose suggestion writes `.0`. This is the type of a
literal, not a conversion: `const n = 12` is still an `i64`, an `i64` value never becomes a float
without `as`, and design rule 2's "no implicit numeric conversions" stands. **Beyond UI**: all
numeric code, where `x * 2.0` and `f(1.0)` are today's spelling.

**F4. `mut` and `own` parameters in function types. Built** (decision
[0016](../decisions/0016-closure-modes-and-float-literals.md), SPEC.md sections 8 and 8.2), with one addition
approved with it: a closure that keeps what it captures and reads a plain field of a variable
around it, `item.id` in a loop over the component's items, captures a copy of the field instead of
the variable, so the examples need no `const id = item.id`. A parameter mode that does not fit the
type expected is E0215. Before, a `fn` type's parameters were read-only, so a function value could
not change its argument or take it, and functions with `mut` or `own` parameters could not be used
as values (E0139).

- **Types**: `fn(mut S)`, `fn(mut S, own T): R`. Modes are part of the type, and a function value
  has them when called: `handler(mut state)`, `then(mut state, result)`. The call follows the rules
  of named calls (section 8.1): `mut` written at the call site, no overlap between a `mut` argument
  and any other (E0208), an `own` argument moved.
- **Closures**: a closure parameter is written `mut app` or `own x` (or with types, `mut app: Counter`)
  where the expected type has that mode; `mut` must be written, as at call sites, so that
  the change is visible (a closure that changes a parameter written without it is E0204), and `own` may be left out, as at call sites. Where the expected type says
  `mut` and the closure does not, the error's fix adds it.
- **Bodies**: a closure body may be an assignment, `(mut app) => app.count += 1`, as a `match` arm may
  be. Where the expected result is `void`, an expression body's value is dropped, so
  `(mut app) => app.items.remove(i)` is a handler.
- **Named functions**: a function or method with `mut` or `own` parameters is a value of the
  matching type, `on_click: add`, `on_click: Counter.increment` (a method is a function whose first
  parameter is its receiver, so a `mut self` method with no other parameters is a
  `fn(mut Counter)`). E0139 keeps the rest of its cases (extern and `@blocking` functions, functions
  returning a view).
- **Fewer rights are fine**: a function whose parameter is read-only may be used where the type says
  `mut` or `own` for it, since it changes and keeps nothing: `(me) => me.on_close()` and
  `App.run_command`, a `fn(mut App, i64)`, are handlers where `fn(mut CommandPalette)` and
  `fn(mut App, own i64)` are expected. A closure that writes its parameter without `mut` declares it
  read-only, and says so to the reader.
- **`fn(void)` is `fn()`**, so a generic `fn(T)` with `T` as `void` is called with no arguments, as
  `Task<void>` and `Result<void>` already treat `void` as "no value".
- What does not change: an owned closure still cannot change what it captured (E0209) or capture a
  view; its `mut` parameter is a mutable view (section 10.3) for the length of the call, and cannot
  be kept. A `fn` value still never moves to another thread (E0706).
- **Beyond UI**: `map.update(key, (mut v) => v.count += 1)`, `items.for_each_mut((mut x) => x *= 2)`,
  `db.transaction` bodies that change a value passed in, visitors that edit a tree, sorting with a
  key that moves out, and passing methods such as `Stack.clear` where a function is wanted.

**F5. Component types, and calling them. Built** (decision 0017, SPEC.md section 11.1, which also
makes an event field with no default optional, decides which components may not change their props
over the whole program, and lets `self.on_x` forward an event). A struct that `implements ui.Component` is a *component
type*. The compiler checks that it has `fn view(self): ui.View<C>`, with `C` the struct itself
(a new error: "`SearchBox` implements `ui.Component`, so its `view` must return `ui.View<SearchBox>`").
Where a `ui.View<P>` is expected, a component type may be called like a function, which places the
component in the view:

```uni
SearchBox(placeholder: "Find a file", on_search: (mut app, query) => app.show(query))
```

The call is to a constructor the compiler derives from the struct's fields, in declaration order,
each a parameter of the same name, which may be given by position or by name as for any function:

- A field of type `String` or `List<T>` (or an optional of one) is a parameter of type `str` or
  `[T]` (or an optional of one), and the component keeps a copy, as a hand-written constructor
  would. Any other field type is taken as it is: plain values copied, `shared` handles copied as
  handles, owned values moved.
- A field of type `ui.Event<T>` is a parameter of type `fn(mut P, own T)`, and `ui.Event<void>` one of
  type `fn(mut P)`: the parent's handler, with `P` from the expected type. The derived constructor
  wraps it in the `fn(T)` the field holds (section 2.4).
- A field named `children` of type `ui.Children` is a last parameter of type `List<ui.View<P>>`, so
  F1's children block fills it.
- A field with a default is a parameter with that default; an `@state` field (F6) is one with its
  default, used only the first time the component appears.
- Every component call also takes `key: i64? = None`, as elements do.

The result is a `ui.View<P>` node holding the component, its props and its events, type-erased, so
`P` never appears in the component's own code. A component call anywhere a view is not expected is
an error, which suggests a struct literal (`SearchBox { ... }`) for the value itself. Ordinary
structs keep one way to be built, the literal; call syntax is only for components, where the call
means more than building the struct.

**F6. `@state` fields. Built** (decision 0017, SPEC.md section 11.1). In a component type, `@state` before a field (the grammar already allows
attributes there) marks it as the component's own state: the framework makes it from its default
the first time the component appears and keeps it by identity (section 2.7) until the component
leaves. The component's handlers may change `@state` fields, and only those: assigning to a prop is
an error in the E04xx range ("`title` is set by the parent"). `@state` on a field of a struct that
is not a component type is E0006, as any misplaced attribute is. In the root component every field
is state, and `@state` there is allowed and changes nothing.

**F7. Calling a field of function type. Built** (decision 0015, SPEC.md section 9.1). Before it,
`l.run(3)` with `run: fn(i64)` a field was E0103 ("`L` has no method `run`"), and the value had to
be taken out first (`const run = l.run`, then `run(3)`), as SPEC.md section 14's listener example
does. With F7, `x.f(args)` calls the field `f` when `x`'s type has no method `f`. A type may still
have both a method and a field of function type with one name, as SPEC.md section 9.1 allowed
before: the method comes first, and the field is called as `(x.f)(args)`; making that E0112, as
this proposal first said, would have stopped programs that compile from compiling. Calling it changes nothing, as calling any `fn` value changes nothing
(SPEC.md section 8.2), so it works through a read-only `x`. This is what lets a component write
`me.on_search(me.query)`. **Beyond UI**: callbacks kept in structs (listeners, retry policies,
comparators), which read as methods without wrapper methods.

**F8, for messages only: generic interfaces, and type arguments from an implementation.** `ui.send`
needs `interface Update<M> { fn update(mut self, msg: M) }`, a generic interface, which SPEC.md
section 11 designs and the compiler refuses (E0900). Building it is the first part. The second is
inference: `fn send<S: Update<M>, M>(own msg: M): fn(mut S)` is called as `send(Increment)` where a
`fn(mut Counter)` is expected, so `S` is `Counter` from the expected type, and `M` is taken from the
one `Update<M>` that `Counter` implements; then `Increment` is a member of `M` (F2). The rule: a type
parameter that appears only in another one's bound is taken from the single implementation of that
bound, and naming it (`send<Counter, Msg>(...)`) is needed only when there are several. **Beyond
UI**: generic interfaces are SPEC.md's own `Iterator<T>` and `Source<T>`. Without F8, the messages
option still works, spelled `(mut app) => app.update(Increment)`.

**What the syntax does not need.** No macros, no markup grammar, no hidden context or global, no
implicit conversion, no new keyword, no `Self` type. Each element is an ordinary constructor function
with named arguments and defaults; each handler an ordinary closure; each component an ordinary
struct, whose only special treatment is the derived constructor of F5 and the attribute of F6.

### 5.2 Other small changes found while writing the examples

Writing the first version of the examples against a stub found more rough edges; the features
above absorb most (F3 is one; F4 removes the copies a read-only `fn` parameter forced). Two remain:

1. **Moving parts out of a matched value.** An `update(mut self, own msg: Msg)` would like to move a
   payload into the state: `Loaded(commands) => self.commands = commands`. Today that is E0303
   ("`commands` is a view of data owned elsewhere"), even for an `own` parameter. Proposal: a
   `match` on an owned local that is not used afterwards may move the parts its arms bind, as a
   `match` on a temporary may (SPEC.md section 10.2) and as a field may be moved out of a local.
2. **Channels of a type parameter.** Generic code cannot make a `Channel<T>` (E0706, "a `Channel<T>`
   cannot hold `T`"), which `Stream` needs internally. Proposal: treat sending like keeping and
   copying in SPEC.md section 11: generic code that sends values of `T` to another thread can only
   be given a type that is safe to send, and the error points at the call that gives the type
   argument.

### 5.3 Objective-C interop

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
value on a channel that a `Stream` element applies to the state.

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

### 5.4 JNI interop for Android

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

### 5.5 The event loop inside the platform's run loop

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

`ui.run`, called from `main` on the main thread, starts the platform's application (`NSApplication`'s
run loop, `UIApplicationMain`, or the GameActivity entry point, which the runtime routes to `main`)
and returns when the last window closes; on iOS it never returns, as UIKit applications do not.
The program's async tasks run in the same turns. `uni dev`'s checks for new code hook into the same
turn.

### 5.6 Main-thread rules

AppKit and UIKit objects may be used only on the main thread, and Metal presentation, IME and
accessibility calls arrive there. Most of the rule falls out of rules Uni has:

- All async code runs on the thread that runs `main`, which with `ui` is the process's main thread,
  and `ui.run` calls `view` and the handlers there. So all of them are main-thread code by
  construction.
- Spawned closures and worker threads are not, and the thread rules already keep interface values
  away from them: a `ui.View` holds closures, which E0706 refuses to send.
- What is left is C calling in. `@main_thread` on a function or an `extern objc` method (the
  bindings generator sets it from the headers' main-actor marks) means it may be called only from
  main-thread code: async code, `main`, other `@main_thread` functions, and methods of `objc class`
  declarations, which AppKit calls on the main thread. Calling one from a spawned closure is an
  error in the E07xx range. An `@export fn` called by C from an unknown thread must say
  `@main_thread` to call one, and a debug build checks `pthread_main_np()` (or `gettid() ==
  getpid()` on Android) when it is entered.

### 5.7 Native code in packages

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

**What is built (U1).** As proposed, with `flags`, `cxx_flags`, `libraries` that may be files,
`*` in source names and `cxx_runtime` added (SPEC.md section 12.1, "Native code";
[decision 0018](../decisions/0018-native-sources.md); [docs/guide/native-code.md](../guide/native-code.md)).
C++ uses the C compiler's C++ driver; every source gets the program's flags, so sanitizers,
cross builds, static builds and release builds reach it; objects are cached by content with
the headers each read. The standard library's tables use the same syntax, embedded in the
compiler with paths into `compiler/third_party`, where HarfBuzz and FreeType are vendored
(about 10 MB of source); `std font` is the first module built on it.

### 5.8 App bundles and signing: `uni build --app`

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

### 5.9 Cross-compiling to iOS and Android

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

### 5.10 Shaders at build time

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
  the main thread. Grammars are C sources compiled into the program (section 5.7). Highlight queries
  come from gpui-component's Apache-2.0 set and the grammars' own repositories, never from Zed's GPL
  query files.
- **Display**: soft wrap, folds and inlays as a display map over the buffer; only visible lines are
  shaped, cached by line content and style.
- **Input**: the editor element answers the IME's questions directly from its buffer handle, with
  the text near the caret, not the whole buffer.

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
  today come with the framework's text input and the hyperlink parser.

### 6.3 The browser preview: WKWebView

A `WebView` element (a `Native` element plus a wrapper, in `ui.web`) on macOS and iOS, over generated WebKit
bindings: create with a WKWebViewConfiguration (user scripts, a script message handler defined as an
`objc class`, a website data store, the custom user agent), load a URL, stop, reload, back and
forward, evaluate JavaScript with a block completion handler whose result reaches the state through a
handler,
take a snapshot (`takeSnapshotWithConfiguration:completionHandler:`) into an image, set the
appearance, and report navigation, title, progress and process termination through a navigation
delegate. Vitre's automation host, element picker, GIF recording and mini player are built on these
in Vitre code. The view is positioned at its element's rectangle each frame, hidden when an overlay
covers it or the budget of four live guests is exceeded, and gives up keyboard focus when the
composer or a picker takes it.

*Built in part* ([docs/std/ui.md](../std/ui.md), "Native views" and "Web views' commands"): a
`WebView` in `ui` itself, with user scripts, a script message handler (`uni.post`, given to
`on_message`), back and forward state (`on_history`), and `RunScript`, `WebGo` and
`WebSnapshot` elements for evaluating JavaScript, moving through the history, reloading,
stopping and taking a PNG snapshot. The runtime's side is tested headless; the macOS host's is
type-checked and has not yet run on a Mac. Not yet: a navigation policy, the website data
store, the user agent, the appearance, progress and process termination, promises, keys sent
into the page, and the four-guest budget.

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
- Both build only the visible rows plus a margin, calling the row function of section 2.8.

### 6.7 Markdown

md4c (C) parses CommonMark with GitHub's tables, task lists, strikethrough and autolinks, calling
back for each block and span; the callbacks build a Uni document tree. A streamed assistant message
is re-parsed from the start of its last block only, so a long message costs per chunk only what
changed. Rendering maps blocks to elements: paragraphs as rich text with inline code chips,
headings, lists, quotes, tables, rules, images, and code blocks highlighted with tree-sitter;
selection across blocks; links routed to handlers. Vitre's `vitre-visual` fences render as native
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

**U0: the syntax, then the core, headless, no text (Linux).** *Built*: F1 to F7, the
`ui` module's core on the `layout` engine, the scene, the headless platform and `ui.testing`
([docs/std/ui.md](../std/ui.md)); the counter and to-do demos are
`compiler/tests/programs/ui_counter.uni` and `ui_todo.uni`, with the search box, form and palette
beside them. The headless platform runs no tasks, so a test gives an `Effect` its result
(`finish_effect`).
First the syntax features F1 to F7 of section 5.1 in the compiler, each with its SPEC.md text, tests and
decision record, since every line of interface code is written in them. Then views, the element
constructors, identity and keys, the flexbox layout with the Yoga differential test, hit-testing,
handlers and `ui.run`, retained hover, press and focus, the scene with quads and shadows, the
headless platform, components with props, `@state` and events, `ui.testing` with layout and scene
snapshots. Placeholder boxes for text.
*Demo*: the counter and the to-do list driven by scripted clicks in `uni test`, layout and scene
snapshots; the examples in [ui/](ui/) pass `uni check`. *Tests*: the compiler's tests for F1 to F7;
layout conformance cases (hand-written plus differential against Yoga), state-level tests, scene
snapshots. *Language*: F1 to F7; native sources in packages (section 5.7) are started here for the
Yoga test.

**U1: text (Linux).**
*Built.* Native sources in packages (`[native]` in `uni.toml`, SPEC.md section 12.1,
[decision 0018](../decisions/0018-native-sources.md)); HarfBuzz and FreeType bound (`std font`,
[docs/std/font.md](../std/font.md), with fonts from files, memory and collections, shaping,
fallback, the shaping cache, rendering at subpixel positions and the glyph atlas); the Unicode
algorithms in Uni (`std unicode`, [docs/std/unicode.md](../std/unicode.md)); line layout,
wrapping, truncation, alignment, rich text runs, hit-testing and selection geometry (`std text`,
[docs/std/text.md](../std/text.md)); and `ui` on them ([docs/std/ui.md](../std/ui.md)): text
elements measured by the layout engine through its `Measure` interface, glyph commands with real
glyphs and atlas tiles, a default font (Noto Sans, Latin, 58 KB), and text fields with a caret,
selections, the pointer, the keys, a clipboard and a stand-in for input methods. The demo is
`compiler/tests/programs/ui_text_gallery.uni`; `ui_text_field.uni` edits fields.
*Demo*: a text gallery with mixed scripts (Latin, Arabic, Hebrew, CJK, emoji) in the scene snapshot.
*Tests*: shaping and wrapping snapshots with bundled fonts; bidi conformance from the Unicode test
files; break opportunities from Unicode's line-break tests.

**U2: the GPU renderer, headless (Linux).**
*Built*: `ui.gpu` ([docs/std/ui.md](../std/ui.md#the-gpu-renderer-uigpu)), the Vulkan backend,
loaded with `dlopen` and run on lavapipe in tests and CI; its shaders in GLSL, compiled to
SPIR-V (embedded) and to MSL (checked in), with a check that they match; quads with borders and
corners of four radii, analytic shadows, straight and wavy underlines, both sprite kinds from
the font atlases (dirty tiles uploaded), paths as triangles with a coverage a vertex, layers
with rounded clips and an opacity, and glass (a separable Gaussian on a halved copy, tinted);
primitives placed on levels by overlap and batched into instanced draws; read-back, and PNG
through the `image` module ([docs/std/image.md](../std/image.md)): PNG encoding and decoding
in Uni, checked against PngSuite, with comparison and diff images for goldens. Paths come from
the `vector` module ([docs/std/vector.md](../std/vector.md)): path building, SVG path data,
fills and strokes tessellated into triangles with an antialiasing fringe, and a CPU
rasteriser for goldens; icons are Lucide's, stroked into `Path` commands. `ui.testing` has
`render` and `expect_png`, and `ui.run` `UNI_UI_RENDER`. The demo is
`compiler/tests/programs/ui_render.uni`, `ui_gpu.uni` tests the renderer itself, and
`bench/render/render.uni` times it.
The Vulkan backend on lavapipe; GLSL shaders with glslang and SPIRV-Cross (MSL generated and
checked in, not yet run); quads, shadows, paths, underlines, both sprite kinds, backdrop blur,
layers and clips; read-back to PNG with an encoder in Uni.
*Demo*: the counter, the to-do list and a kitchen-sink page as PNGs, including a blurred glass
popover over content. *Tests*: pixel goldens with tolerance; the transparent-blending regression
test; a frame-time benchmark of the kitchen sink on lavapipe to catch regressions.

**U3: widgets and interaction (Linux).**
`TextField` and `TextArea` with editing, selections, undo, clipboard, simulated composition; buttons, checkboxes,
switches, sliders, selects; scroll views with momentum; uniform and variable virtual lists with
anchoring; layers, popovers, menus, dialogs, tooltips; focus, tab order, the keymap and actions;
`.animated` and `.transition` with springs and measured sizes, Reduce Motion; `Effect` and `Stream`;
themes from JSON; the accessibility tree; messages with `ui.send` once generic interfaces (F8) land.
*Demo*: the command palette ([ui/palette.uni](ui/palette.uni)) and a widget gallery, fully
interactive under `ui.testing`, rendered as PNGs in light and dark with Vitre's theme tokens.
*Tests*: scripted interaction tests found by role and label; accessibility snapshots; time-stepped
animation snapshots.
*Built* ([docs/std/ui.md](../std/ui.md)), all but `ui.send`: the module in parts under
`compiler/std/ui/`. `TextField` (with an icon and without a border) and `TextArea` with
selections by the pointer and the keys, undo and redo grouped by kind and pause, a clipboard
behind the `ui.Clipboard` interface, and the input-method stand-in; buttons in five styles and
three sizes, checkboxes, switches, radios, sliders and selects, drawn as Vitre's; scroll views
with the wheel, momentum and keys on a clock the test steps, and `ListView` with uniform rows,
rows of their own heights and anchoring by `row_key`, `anchor: Bottom` following a chat; layers
for popovers, menus with submenus and keyboard navigation, context menus, modal dialogs that
trap and give back the focus, and tooltips with their delays; the tab order, focus rings shown
for the keyboard only, keymaps from JSON with key contexts and sequences, and actions;
`.animated` on springs with measured sizes, `.transition`, Reduce Motion; `Effect` and `Stream`
running their tasks on the main thread (on `task.wait()` outside async code,
[decision 0019](../decisions/0019-wait-for-async-tasks.md)), the stream's `ui.Outlet<T>`
standing in for a `Channel<T>` until section 5.2 item 2; themes from Vitre's theme file; and the
accessibility tree with roles, labels, values, states and actions. The demos are
`compiler/tests/programs/ui_palette.uni` (this palette, grown into Vitre's look) and
`ui_gallery.uni`, with golden images in Vitre's light and dark themes; `bench/ui/widgets.uni`
times their frames. Language: closures that can tell a type parameter are checked before those
waiting on it ([decision 0020](../decisions/0020-closure-inference-order.md)).

**U4: Vitre's building blocks (Linux).**
The rope, `ui.editor` (selections, multi-cursor, undo, soft wrap, tree-sitter highlighting with a
few grammars), `ui.term` (parser, grid, rendering), `ui.markdown` (md4c), `std diff`, images
(stb_image, libwebp), SVG icons, the orbs.
*Demo*: a headless "Vitre workbench": a file open in the editor with highlighting, a terminal
replaying a recorded sidecar stream, a streamed Markdown message, a diff. *Tests*: editor operation
scripts with snapshots (including Vitre's line commands and comment toggling, ported from its tests);
terminal byte-stream snapshots; Markdown render goldens; diff property tests; large-file benchmarks
(100,000-line file: open, scroll, type).
*Built in part* ([docs/std/ui.md](../std/ui.md), "Editors", "Markdown" and "Terminals"): the rope and
`ui.editor` (`compiler/std/ui/editor.uni`), a persistent tree of chunks counting bytes,
characters, UTF-16 units and lines, and a buffer editing it at any number of selections, with
undo and redo grouped by kind, anchors that follow edits, and Vitre's line commands (comment
toggling, indent and outdent, duplicate, move and delete lines, select next); the `Editor`
element (`compiler/std/ui/code.uni`), which shows a buffer with a gutter, lays out and draws only
the lines in view, wraps long lines as an option (moving by rows), and takes the keys, the pointer (double and triple clicks, Option-click for
another caret), the clipboard and an input method; and `ui.markdown`, a CommonMark-like parser of
its own (not md4c), which reads GitHub's tables, and a `Markdown` component whose task boxes
report where they are in the source, whose links report where they go (through
`Span(on_click:)`), whose tables are grids with copy buttons, and whose code blocks are in the
colours of their language through a highlighter the program gives (`Span(code:)`; tested in
`compiler/tests/programs/ui_markdown_chat.uni`); and `ui.term`
(`compiler/std/ui/term.uni`), a VT500 parser and a grid with scrollback, the alternate screen
and the key and paste encodings of a program's modes, with the `Terminal` element
(`compiler/std/ui/terminal.uni`), which sizes it to fit, draws its cells in Noto Sans Mono
(box drawing and block elements as rectangles) with its cursor, sends what is typed, and
scrolls back. The demo is a markdown note taker, `examples/28_notes.uni`, in place of the workbench; the
tests are `test` blocks in the modules, `compiler/tests/programs/ui_code_editor.uni` and
`ui_terminal.uni`. tree-sitter highlighting is `std treesitter` (tree-sitter's runtime compiled
from `compiler/third_party`, the JSON grammar bundled, others built by the program through
`[native]`) and an `Editor(highlighter:)` that parses again from the last tree after each edit,
tested with the Uni grammar of `editors/tree-sitter-uni` in
`compiler/tests/programs/ui_treesitter/`; injections are not read yet. An IDE's hooks on the
editor (marks on the text and in the gutter, gutter clicks, a block caret, typed keys taken
by key contexts for a Vim layer, and a popover at the caret for completions) are tested in
`compiler/tests/programs/ui_editor_hooks.uni`. Not yet:
images other than PNG, the orbs, selecting and copying a
terminal's text, mouse reporting and reflow in it, links
reached by the keyboard, a true italic face (the bundled font has none, so italic is drawn as
an oblique of the upright face), and the 100,000-line benchmark.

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
*Built*, further than the spike, without the Linux half
([decision 0022](../decisions/0022-objective-c-classes.md)): `extern objc class` and `objc class`
(SPEC.md section 14), written out as Uni over one intrinsic; `std apple`, the Foundation, AppKit,
QuartzCore and Metal classes `ui` uses; the Metal backend (`compiler/std/ui/metal.uni`), every
pipeline of the Vulkan one from the same shaders, translated to MSL at build time
(`gpu_msl.h`); and the platform (`compiler/std/ui/host.macos.uni`, which only a macOS build takes): `ui.run` in an AppKit window at the
screen's scale, its own loop on `nextEventMatchingMask` waking for the effects' tasks, the mouse,
the wheel, the keys with their modifiers, an input method through `NSTextInputClient`, and
`NSPasteboard`. `UNI_UI_HEADLESS` keeps the headless loop on a Mac. The tests are
`compiler/tests/objc.rs` (the programs in `compiler/tests/objc/`, run on macOS, among them a
window driven by the events a person would cause) and six `objc_*` error tests. Not yet:
`extern objc protocol`, `extern block`, `objc.Weak`, `uni objc-bindgen`, libobjc2 on Linux,
`std jni`, and a macOS CI runner.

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
CoreText fonts and rasterisation, NSTextInputClient against the retained editing state, NSPasteboard, the menu bar,
cursors, appearance and accessibility settings, the display link, NSVisualEffectView glass, the
accessibility adapter, native views, drag and drop, file dialogs; `uni build --app` with signing,
`--dmg`, `--notarize`.
*Demo*: the widget gallery and the headless Vitre workbench as a signed macOS app, with VoiceOver
reading it and Japanese input working in the editor. *Tests*: the U3 and U4 suites on Metal in
macOS CI against Metal goldens; IME and accessibility tests through the platform APIs in-process;
a manual checklist per release (VoiceOver, input methods, trackpad gestures, multiple displays).
*Built in part* ([docs/std/ui.md](../std/ui.md), "On macOS" and "Windows"): Vitre's title bar
(`Window(title_bar: Transparent)` or `Inset(x, y)` placing the traffic lights, and
`.drags_window()` strips that move and zoom the window as the system says), the system's
appearance, accent colour, Reduce Motion, Reduce Transparency and Increase Contrast, read and
followed as they change (`Window(dark_theme:)`), and NSVisualEffectView glass
(`Window(glass:)`), and cursors (an I-beam over text that can be edited, a pointing hand over
links, `.cursor()` for the rest, hidden while typing), frames paced by the display link, none
while the window is hidden, and the menu bar (`Window(menus:)` among the system's application,
Edit and Window menus, shortcuts as key equivalents), and NSTextInputClient against a text
field's or a code editor's retained editing state (its text and selection in UTF-16 units, reconversion, the clause
being converted underlined thicker, the rect of a range and the character at a point, the
commands an input method passes on), and the accessibility adapter (an
`NSAccessibilityElement` for each element of the accessibility tree, kept across frames by its
path, with roles, labels, values, frames and actions, the focused element and hit testing, and
focus, value and layout notifications), the system's fonts (SF Pro as `system-ui` at the
weight asked, then faces CoreText picks for the characters, weights and slants it lacks, found
as text needs them, mapped from their files and drawn by FreeType, with Apple Color Emoji's PNG
glyphs), and file dialogs (`OpenFileDialog` and `SaveFileDialog`, elements whose result is the
paths chosen in an `NSOpenPanel` or `NSSavePanel` sheet) and drops from other programs
(`.on_drop`, the view an `NSDraggingDestination` for files and text); native views are designed,
not built. Tests: `compiler/tests/programs/ui_window_chrome.uni`, `ui_cursor.uni`,
`ui_menu_bar.uni`, `ui_editing.uni`, `ui_code_editor.uni` and `ui_files.uni` headless, and
`compiler/tests/objc/chrome.uni`, `window.uni`, `pacing.uni`, `menus.uni`, `input.uni`,
`input_editor.uni`, `access.uni`, `dialogs.uni` and `drop.uni` in an AppKit window, and
`fonts.uni` without one. The metallib build: `uni build` compiles the shaders into a Metal library
the program holds, cached by their hash, and falls back to compiling them at run time without the
Metal toolchain (`compiler/src/metallib.rs`); and Metal goldens: on macOS the pixel tests draw
offscreen with Metal against golden images of their own (`compiler/tests/golden/*.metal.png`).

**U8: Vitre, the shell and the chat (Mac, mostly Linux).** The first panels of section 7.3, up to a
daily-usable chat client.

**U9: Vitre, the workspace (Mac, mostly Linux).** The rest of section 7.3, then parity with the
GPUI build.

**U10: iOS (Mac).**
Targets, the Xcode toolchain, UIKit platform (scenes, touch and gestures, UITextInput, safe areas and
the keyboard, lifecycle), WKWebView, `.app` and `.ipa` signing. *Demo*: the gallery and to-do list on
the simulator and a device. *Tests*: the U3 suite on the simulator.
*Built in part* ([docs/guide/building.md](../guide/building.md), "iOS"): the targets of section 5.9
and Xcode's clang for them, iOS 16 and later; zlib and SQLite linked from the SDK, `process` and TLS
an error; TLS clients through Network.framework; and the UIKit host (`host.ios.uni`: the scene's
window drawn with Metal, touches, the keyboard's text, the safe area, dark mode, the pasteboard).
Not yet: UITextInput's composition, accessibility, packaging (I5).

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
   activity rows, agent cards), the composer (multi-line `TextArea`, `/` `#` `$` `@` command menus,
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

- Two-way bindings for forms (`TextField(bind: self.name)`), which need `&mut` returns or lenses
  (SPEC.md lists `&mut` returns as designed, not built).
- Whether a parent should ever reach into a child's `@state` (to clear a search box, say). Proposed:
  no; it changes the child's `key:`, or passes a prop the child reacts to.
- Whether a component's view should be rebuilt when its props are equal to last time's, or skipped,
  as React's `memo` does; skipping needs `Eq` on every prop, which events do not have.
- How many arguments elements take before a style value is clearer: `Text` and the containers take
  a dozen box and text arguments, which reads well in practice (Flutter's `Container` takes more),
  but `Button`'s styles may want a `ButtonStyle` value as well as the named variants.
- The SVG rasteriser: plutosvg (fuller, MIT) or nanosvg (smaller, zlib), or converting icons to
  paths at build time.
- TLS in shipped Apple apps: a vendored OpenSSL, or Network.framework behind `std net` on Apple
  systems.
- GLES as a fallback for Android devices whose Vulkan drivers are poor.
- Windows and desktop Linux as shipping targets: the platform interface allows them, and the
  headless backend is most of desktop Linux already. Not planned.
- Multiple windows from one `view` (a `Group() { Window(...) Window(...) }` root, as SwiftUI's
  scenes), and how a window's identity follows the state. Answered: an `App` root, or a `Window`
  inside another's view, each window known by its `key` ([docs/std/ui.md](../std/ui.md),
  "Several windows").
- How much of gpui-component's widget behaviour Vitre's 1:1 parity requires to be reproduced
  exactly (focus restoration rules, scroll physics), and how much may follow the platform.

## 9. What changed from the earlier direction

This proposal has had two earlier versions: an immediate-mode one (one state value, `view(mut
state)`, widgets returning whether they were activated) and a first version of this design, with a
frame parameter (`f.column(ui.style().gap(12.0), [...])`), messages required and the loop in the
program's `main`. Decision 0014 records the move to the syntax of section 2.

- **Kept from both**: Uni draws its own widgets on a thin per-platform layer; the program owns its
  state; frames are driven by the display, and an idle program does no work; `view` cannot block
  (a `@blocking` function cannot be a value, E0139, so `ui.run` cannot be given one); every widget
  reports its role, label and state, and widgets with no text require a label; items in dynamic
  lists take a `key`.
- **Kept from the first version of this design**: the whole tree described before layout, so
  flexbox and layers see everything; retained state keyed by identity; messages and `update`, now
  an option.
- **Changed**: no frame parameter; elements are values made by capitalised constructors with
  named arguments; children are a block; integer literals for lengths; handlers are closures given
  the component, so a counter needs no message type; state lives in components, the program being
  the root one, with props, `@state` and events, instead of one store for the whole program; async
  work is an `Effect` element; `ui.run` owns the loop, and live reload hooks into it. The earlier version's trailing blocks needed an implicit
  context, which Uni does not have; children blocks need none, because elements are values.
- **The platform order** is macOS, then iOS and Android, as Vitre needs, rather than three desktop
  systems first.
