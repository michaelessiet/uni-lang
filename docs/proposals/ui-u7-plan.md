# U7, the macOS backend: what is left, and how to carry on

A working plan for the rest of milestone U7 of the [ui proposal](ui.md) ("U7: the macOS
backend"), written so that a session that has not seen the work so far can pick it up. It is
deleted when U7 is done; what lands is documented in [docs/std/ui.md](../std/ui.md) and in the
proposal's U7 paragraph, as each slice lands.

## Where it stands

The pull requests stack, each on the one before:

| PR | Branch | Base | What |
|---|---|---|---|
| #12 | `ui-u4-text` | `main` | Soft wrap, clickable Markdown links, oblique italic |
| #13 | `ui-term` | `ui-u4-text` | A terminal: `ui.term` and the `Terminal` element |
| #14 | `ui-mac` | `ui-term` | U7 slice 1: title bar, glass, appearance, cursors, display link, menu bar |

Slice 1 is done (docs/std/ui.md, "On macOS", "Windows", "The pointer", "The menu bar"):

- `Window(title_bar: Transparent | Inset(x:, y:))`, `.drags_window()`, `Window(glass:)`, the
  system's appearance, accent colour, Reduce Motion, Reduce Transparency and Increase Contrast.
- `Cursor` and `.cursor(shape)`, an I-beam over editable text, a pointing hand over links,
  hidden while typing.
- Frames from a `CADisplayLink` at the screen's refresh while something moves (macOS 14+, a
  timer before), none while the window is occluded.
- `Window(menus:)`: the program's menus among the system's application, Edit and Window menus;
  shortcuts as key equivalents.

Already there from before U7 (U5): the Metal backend (`compiler/std/ui/metal.uni`, MSL
translated at build time into `gpu_msl.h` and compiled at run time), the AppKit window and its
loop (`compiler/std/ui/mac.uni`), `NSPasteboard`, and a first `NSTextInputClient`.

## What is left, slice by slice

Each slice is its own branch and pull request, stacked on the last (`ui-mac` → `ui-mac-input`
→ …), in commits of one subject each, titled `ui, mac: ...` like the slice 1 commits.

### Slice 2: input methods and the accessibility adapter

**`NSTextInputClient` against the retained editing state**: done for text fields and text
areas (branch `claude/ui-mac-input-*`): the runtime's `input_document`, `input_rect`,
`input_offset_at` and `input_select` in `ui.uni`, `compose(s, selected:)`, and the client in
`mac.uni` in UTF-16 units; tests in `tests/programs/ui_editing.uni` and `tests/objc/input.uni`.
A code editor's document is done too: it is the caret's line, with `InputDocument.base_units`
the UTF-16 units of the buffer before it, and the editor draws the clause and the caret in the
composition (`caret_line` in `code.uni`); tests in `tests/programs/ui_code_editor.uni` and
`tests/objc/input_editor.uni`. What it was: (`UniView` in `mac.uni`, around
"NSTextInputClient: the input method's side of typing"). Today it composes, commits and places
the candidate window, but answers as if the composition were the whole document:

- `selectedRange` and `markedRange` count from 0 inside the marked text. They should be UTF-16
  offsets into the focused field's text (`FieldState` in `editing.uni`; `utf16_len` exists),
  with the marked range where the composition sits.
- `attributedSubstringForProposedRange_actualRange` returns `None` and
  `characterIndexForPoint` returns `NSNotFound`. Japanese input (reconversion, the candidate
  window following the clause being converted) needs both: the field's text by UTF-16 range,
  and the hit test of `caret_rect`'s layout turned into a UTF-16 index.
- `setMarkedText`'s `selected` range (the clause being converted) and `replacement` range are
  ignored; `compose` takes only the string. Carry the selected range into the runtime so the
  clause is underlined thicker, as AppKit's text views do.
- `firstRectForCharacterRange` gives the caret whatever the range; it should give the rect of
  the range asked for, and set `actual`.
- `doCommandBySelector` does nothing; while composing, `insertNewline:` and the arrows should
  reach the runtime when the input method passes them on.
- Tests: a headless program for the runtime side (`Tester.compose` exists), and an objc test
  that drives the client by sending it the messages an input method sends
  (`setMarkedText:selectedRange:replacementRange:`, `insertText:replacementRange:`) and reads
  back `selectedRange`, `markedRange` and `attributedSubstringForProposedRange:actualRange:`.

**The accessibility adapter**: done (`UniAccessElement` and the view's accessibility methods
in `mac.uni`, `announce_access` after each frame; `tests/objc/access.uni`). VoiceOver itself is
the manual checklist's. What it was: `compiler/std/ui/access.uni` already builds the screen reader's
tree (`AccessNode`: role, label, value, states, actions, children) and `Tester.accessibility()`
prints it. What is missing is giving it to AppKit:

- An `objc class` element per node (an `NSAccessibilityElement` subclass, or `NSObject` with
  the `NSAccessibility` methods), its `accessibilityRole` from `role_name`'s roles mapped to
  `NSAccessibilityButtonRole`, `TextFieldRole`, `CheckBoxRole` and so on, frame in screen
  coordinates, parent, children, value, enabled, focused, and `accessibilityPerformPress` and
  the like mapped to the node's actions (`Tester.perform` is the headless twin).
- `UniView` returns the root's children from `accessibilityChildren`, and the focused
  element from `accessibilityFocusedUIElement`.
- Elements kept across frames by the node's path, so VoiceOver's cursor survives a rebuild;
  `NSAccessibilityPostNotification` for focus, value and layout changes.
- Tests: an objc test that asks the view for its accessibility children and their roles,
  labels and values, presses a button through `accessibilityPerformPress`, and sees the focus
  notification's element. VoiceOver itself is the manual checklist's.

### Slice 3: CoreText fonts

docs/std/ui.md's "Not yet" lists system fonts and their fallback: the bundled default font has
no `⌘` or `⇧`, CJK draws as boxes, and there is no real italic. `text.uni`'s `Fonts` already
matches families and builds a fallback list per weight and style (`fallback(weight, italic)`).

- Find the system's fonts through CoreText (`CTFontManagerCopyAvailableFontFamilyNames`,
  `CTFontDescriptorCreateMatchingFontDescriptors`, and the font's URL attribute) and load them
  with `font.load(path, index)`, which reads `.ttc` collections.
- The fallback for a script from `CTFontCopyDefaultCascadeListForLanguages`, so Japanese,
  Chinese, emoji and symbols find a face.
- `system-ui` (`.AppleSystemUIFont`, SF Pro) as the default family on macOS.
- Rasterisation stays with the current rasteriser unless glyphs look clearly worse than
  AppKit's: a design decision to take with Michael before doing it with CoreText.
- Tests: headless ones cannot see system fonts on Linux; an objc-side test that lays out `⌘`,
  `日本語` and an emoji and checks that no glyph is the missing glyph.

### Slice 4: file dialogs, drag and drop, native views

- Done: **file dialogs** as elements, `OpenFileDialog(key:, then:, ...)` and
  `SaveFileDialog(key:, then:, ...)`, effects whose result comes from the platform: an
  `NSOpenPanel` or `NSSavePanel` as a sheet on the window, one at a time, closed when the
  element leaves (a free function returning a task could not reach the window, as Uni has no
  globals). `Tester.file_dialog()`, `choose_files(paths)`, `cancel_file_dialog()`.
  docs/std/ui.md, "File dialogs and dropping".
- Done: **drag and drop** into the window: `UniView` as an `NSDraggingDestination` for file URLs
  and text, `.on_drop(handler)` taking a `ui.Dropped`, the innermost such view under the
  pointer ringed while something is over it; `Tester.drag_over(...)`, `drop_on(dropped, ...)`.
  Dragging out is later.
- **Native views**: designed, not built (docs/std/ui.md, "Not yet"): a platform view per
  element, owned by the runtime and keyed as an effect is, in a clipped container above the
  Metal view, hidden under an open layer.

### Slice 5: apps, signing, the metallib, Metal goldens

Slice 5 is done (docs/guide/building.md, "macOS apps" and "Metal shaders"; docs/std/ui.md,
"Golden images"):

- Done: `uni build --app` on macOS: an `.app` bundle (`Contents/MacOS`, `Info.plist` with the
  name, id and version from the `[app]` table of `uni.toml`, an icon from a PNG, and
  default arguments). `compiler/src/app.rs`; `docs/guide/building.md` "macOS apps".
- Done: `--sign <identity>` (codesign with the hardened runtime, ad-hoc by default), `--dmg`
  (hdiutil), `--notarize` (notarytool, with a keychain profile or an API key from
  `[app.macos]` or the environment, then stapler); `docs/guide/building.md`.
- Done: the metallib build. `uni build` on macOS compiles the MSL with `xcrun metal` and
  `metallib`, keeps the library in the build cache under a hash of the shaders, and links its
  bytes into the program, which loads it with `newLibraryWithData:error:`; without the Metal
  toolchain the shaders are compiled at run time as before. `compiler/src/metallib.rs`;
  `docs/guide/building.md` "Metal shaders"; `compiler/tests/gpu.rs`
  `the_shaders_come_compiled_on_macos`.
- Done: Metal goldens. On macOS `gpu.test_device()` is the Metal device and `expect_png`
  checks its drawing against `<name>.metal.png` beside lavapipe's golden image, drawn
  offscreen; `docs/std/ui.md` "Golden images".

The demo at the end of U7 is the widget gallery and the headless Vitre workbench as a signed
macOS app, with VoiceOver reading it and Japanese input working in the editor.

## How to work on it

- **Build**: the std is embedded in the compiler. After any edit under `compiler/std/`, run
  `cargo build --release` in `compiler/` before running anything.
- **Format**: `compiler/target/release/uni fmt <files>`; the std must be formatted
  (`std_sources_formatted`).
- **Tests**, in `compiler/`:
  - `cargo test --release --test examples`: programs, error regressions, formatting (~2 min).
    A single test sometimes fails under load (`terminal_output`,
    `process_waits_without_pidfds`); rerun it alone before believing it.
  - `cargo test --release --test std_api`: the API guideline checks.
  - `cargo test --release --test objc`: `tests/objc/*.uni` against their `.out`, in real
    AppKit windows. On Linux it checks only that each program stops with "the Objective-C runtime
    is only on Apple's systems".
  - A single program: `uni test tests/programs/x.uni`, its output recorded in `x.out`.
- **The error snapshot**: `compiler/tests/errors/component_without_view.expected` quotes the
  line of `pub interface Component` in `ui.uni`, twice (the `-->` line and the gutter). Any
  edit above it moves it: update both.
- **Docs** go with the code in the same commit: docs/std/ui.md for what a program sees, the
  proposal's U7 paragraph for the status, in the same plain, exact prose.

### On Linux, in the cloud

`mac.uni` and `apple.uni` are always compiled into `ui`, so `uni check`, the headless tests
and the examples type-check every line of the macOS code on Linux. AppKit's behaviour cannot be
seen there: write the objc tests and their expected `.out` anyway, say in the PR that they have
not run, and leave them for Michael to run on his Mac before merging.

### CI costs money

GitHub Actions minutes are paid, and macOS runners burn them ten times faster. Run what can run
where you are (on Linux, the compiler job's steps natively) and report the results in the PR
body under "Local CI", as #13 and #14 do. Don't re-run jobs on GitHub to check things, and push
a slice when it is ready rather than commit by commit, since every push to a PR runs CI.

### Commits and PRs

Commits are titled `ui, mac: <what it does>`, with a body saying what and why, and end with the
co-author line. The PR body: what is in it (by commit), tests, docs, "Local CI", "Not yet", and
the generated-with line. Use `gh` with Michael's personal account.

## Pitfalls already met

- `NSRunLoopCommonModes` is recognised by its pointer: a string with the same name is a mode of
  its own that never runs. Add run loop sources to `NSDefaultRunLoopMode` by name.
- An `NSMenuItem`'s target is weak: the `UniMenuTarget` lives in `Host.menu_target`.
- Passing `mut self` along with a field of `self` is an aliasing error (E0208). Pass the
  disjoint fields (`mut self.texts, self.tree`) instead.
- Enum variants are written bare and resolved by the expected type; several of `ui`'s enums
  share names (`Start`, `Text` as a role).
- An element with a trailing block and no arguments needs parentheses: `RichText() { ... }`.
- `extern objc class` methods take `@selector("...")` where the Uni name cannot be the
  selector (`IBeamCursor`, `set`); `objc class` methods can expose a private selector for tests
  (`_uniFramesDrawn`).
- Michael's Mac runs AeroSpace, a tiling window manager: a test's window is not the size it
  asked for. objc tests place clicks relative to the content view's real bounds.
- Running an objc test by hand: `caffeinate -dimsu uni run x.uni > log 2>&1`. `uni run` spawns
  the binary from `~/.uni/cache/build/`, which outlives a killed `uni`
  (`pkill -f '.uni/cache/build/'`), and the first build of the ui std takes a minute.
