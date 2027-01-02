# Changelog

What changed in each release of Uni, for people who write programs in it. The language, the
compiler and the standard library share one version number ([docs/stability.md](docs/stability.md)).
Until 1.0 a minor release may break programs; every such change is listed first, with what to
do about it. The reasons are in [docs/decisions/](docs/decisions/README.md).

A pull request that a program could notice adds a line under "Unreleased".

## Unreleased

### Added

- A `ui` view can be put at a point of its `Stack` with `.at(x, y)`, partly or wholly outside it too,
  and can take the wheel and a trackpad's two fingers itself (`.on_wheel`), told where it is and
  whether Command is held: a board or a map that is moved and zoomed, made of ordinary views. A
  `ui.Pinch` says where its view is.
- VoiceOver reads and works a `ui` window on an iPhone, and TalkBack one on Android; Xcode's UI tests and
  Android's find its elements.
  `Tester.spoken()` and `Tester.voice_over(label, do:)` test what it stops at.
- `ui` knows how large the person reads on an iPhone (`System.text_scale`), and `Window(text_scale:)`
  sets every text of a window that much larger.
- A `ui` `Text` of code takes the theme's colours for its pieces with `.highlighted(pieces)`, as an
  editor's text does from a highlighter, for far less than a `Span` for each piece.
- An iOS app has the `icon` of `[app]`, and `info` under `[app.ios]` adds keys to its
  `Info.plist`, such as why it wants the camera.
- An iOS app has what the App Store asks of its bundle: the icon in an asset catalogue, which a
  Mac with Xcode makes, and the privacy manifest that `privacy` under `[app.ios]` names.
- `http.websocket(url, headers:)` sends headers of the program's own with the handshake, such as
  the `origin` some servers ask for.
- A `ui` `Text` on one line can be cut short before its last characters, `keeps_end: n`, as a path
  that keeps its last part whole; `text.Options` has `keep_end` for it.
- A `ui` view keeps the focus out of itself with `.focus_disabled(on)`, as a page behind a drawer should:
  the keyboard of a phone goes.
- `ui.run` opens a window on Android, in an app made with `uni build --app --target android`: drawn
  with Vulkan at the display's refresh, with touch, the screen's edges, turning the phone, Back, Android's
  keyboards, the clipboard and the system's fonts ([On Android](docs/std/ui.md#on-android)).
- `gpu.Device.window_surface` presents frames in a window of X11, Wayland or Android through
  Vulkan's swapchain, with two frames in flight.
- `ui.surface_picture` shows an Android `AHardwareBuffer` in a `FrameView`.
- TLS clients work in Android apps (`net.connect_tls`, `net.start_tls`, `http` over https, WebSockets
  over `wss`), through the system's own TLS ([net](docs/std/net.md#tls)).
- An Android app can hold Java classes of its own, compiled, for its native code to call
  (`[app.android] code`), and keep its files out of the phone's backup (`backup = false`).

### Changed

- Fingers edit text in a `ui` window as on the rest of an iPhone: handles at both ends of what is
  selected, a caret that goes with a finger held on it under the loupe, and the edit menu with
  Cut, Copy, Paste, Select and Select All. An Android app has Android's own toolbar for it. Text with `.selectable()` is selected the same way. A
  button pressed while typing leaves the keyboard up, and the caret blinks.
- Text typed in a `ui` window on an iPhone is corrected and predicted by its keyboard, and can be
  dictated or composed with an input method. A field's `kind` chooses the keyboard.

## 0.2.0

In testing as 0.2.0-rc.1. This is everything since 0.1.0, and the largest changes are:

- Safe code can no longer keep a view of something that is freed, also behind a lock.
- An HTTP server goes on when a handler panics, and connecting gives up after 30 seconds.
- Programs can have code for one system and assets built in, and can be made into macOS and
  Android apps.
- Tests can skip their waits, run only for what changed, and say when they could not check
  something.

### Breaking changes

**The language**

- A view can no longer outlive what it points into. Code that kept one past its owner is
  E0318; copy the value (`.copy()`) or keep the owner longer. A generic enum can no longer be
  given a view type such as `str` (E0302), as a generic struct already could not; use `String`
  ([0030](docs/decisions/0030-views-outlive-nothing.md)).
- A view into a locked value can no longer be kept past the statement that locks it in any form:
  `const t = m.lock().text.trim()`, a slice, or a list or an optional of views is E0713, as
  `const p = m.lock()` was. It read memory that others may have freed. Add `.copy()`.
- `m.lock().names.get(id)?.copy()` copies while it holds the lock. It gave the lock back before the
  part after `?`, or before the copy `.ok()` and `.err()` make, so another thread could free the
  value while it was read.
- Calling an `async fn` or `time.sleep` in a closure given to `spawn` is E0704. Call the
  `_blocking` version, which the error names
  ([0027](docs/decisions/0027-async-runtime-safety.md)).
- Release builds stop on division or remainder by zero and on `!` of `None`, with the debug
  build's message ([0026](docs/decisions/0026-release-traps.md)).

**`json`**

- `json.Value` has an `Int` variant, and whole numbers are read as it. A `match` that lists
  every variant needs an `Int(n)` arm; `as_int()` and `as_number()` read both kinds
  ([0028](docs/decisions/0028-network-hardening.md)).

**`net` and `http`**

- `net.connect`, `net.connect_tls` and their `_blocking` versions give up after 30 seconds.
  Pass `timeout_ms: 0` for no limit
  ([0027](docs/decisions/0027-async-runtime-safety.md)).
- The HTTP client no longer sends a `POST` or `PATCH` again after a lost connection. Retry it
  yourself where doing it twice is safe
  ([0028](docs/decisions/0028-network-hardening.md)).
- The HTTP server answers 500 when a handler's header or cookie holds a line break or another
  character it may not ([0028](docs/decisions/0028-network-hardening.md)).
- A panic in an HTTP handler fails that request with 500, and the server goes on. It used to
  end the program ([0035](docs/decisions/0035-a-panic-fails-its-request.md)).

**`postgres`**

- A password is sent in clear or as MD5 only over TLS. For a network you trust, set
  `password_without_tls=true` ([0029](docs/decisions/0029-postgres-passwords-need-tls.md)).

**Files, text and dates**

- `encoding.base64_decode` refuses text that no encoder writes, such as misplaced `=`
  ([0028](docs/decisions/0028-network-hardening.md)).
- `fs.write_text`, `fs.write_bytes` and `file.copy` replace a file through a rename, so a
  watcher sees it created rather than modified. A path, argument or environment variable with a
  zero byte is an error ([0031](docs/decisions/0031-system-text-and-output.md)).
- A program that cannot write its standard output exits with status 1
  ([0031](docs/decisions/0031-system-text-and-output.md)).
- `date` takes a second of 60 only as a leap second, and keeps the seconds of old time zone
  offsets ([0032](docs/decisions/0032-date-offsets-leap-seconds-android.md)).

**The tools**

- `uni check` and `uni clean` stop with status 2 at an option they do not have, such as
  `uni check --deny-warnings`. They passed over it, so a script that counted on one was told
  that all was well.

**`uni test`**

- `testing` is a module of the standard library. A `testing.uni` at a program's root has to be
  renamed; one in a folder is not affected ([0038](docs/decisions/0038-skipped-tests.md)).

### Added

- Code for one system: `@target(...)`, files such as `notify.macos.uni`, and `os.TARGET`
  ([0024](docs/decisions/0024-target.md)). `uni check --all-targets` checks every system.
- Assets: files in a project's `assets` folder, checked when compiling and built into the
  program ([0025](docs/decisions/0025-assets.md)).
- A test marked `@skip_waits` ends its sleeps at once and moves its clocks ahead by as much, so
  code that retries or times out is tested in milliseconds
  ([0036](docs/decisions/0036-skip-waits.md)).
- A test that can't check anything here is `skipped`, with why, and not counted as passed: one
  whose `@target` leaves this system out, and one that calls `testing.skip(why)`. A test with an
  `@target` for another system used to shift the names of those after it, so that one could fail
  and be reported as passed ([0038](docs/decisions/0038-skipped-tests.md)).
- `uni test --changed` leaves out the tests whose code, all they can reach, has passed on this
  machine ([0037](docs/decisions/0037-test-changed.md)).
- Apps: `uni build --app` makes a macOS app, which `--sign`, `--dmg` and `--notarize` finish,
  and an Android APK. `uni run:ios` and `uni run:android` run a program on a phone, a simulator
  or an emulator ([guide](docs/guide/building.md)).
- `markdown.Markdown` takes a `style:`: how large its text is, the room between blocks of each
  kind, and its colours. With `read_only: true` its tasks are read and not ticked. A button that
  copied says "Copied" for a moment, a quote of several blocks has one bar down it, and a screen
  reader hears a heading's level.
- Building for Android and iOS with `--target`.
- `path.expand_home` replaces a leading `~`, `file.write_text` and `file.write_bytes` write a file
  with its permission bits from the start, `encoding.html_escape` and `html_unescape` write and
  read HTML's entities, `time.now_us` counts microseconds, and `%-d`, `%-I` and the like in a
  date's pattern leave out the padding.
- A response the HTTP client got has its `set-cookie` headers one by one in `cookies`. The one
  header they are joined into cannot be split, since a cookie's date holds a comma.
- `ui` has `Progress`, a bar as full as something has come, and `Segmented`, one of a few
  options all in sight.
- Experimental modules: `accessibility`, `assets`, `grpc`, `input`, `jsonschema`, `protobuf`,
  `screen` and `treesitter`. `image` reads JPEG, GIF, ICO and WebP.
- `process.command(...).timeout_ms(ms, keep_output: true)` gives what the program wrote when its
  time runs out, with `timed_out` set, in place of an error, and `stderr_to_stdout()` puts both
  its streams in one.
- Text has `rfind`, `strip_prefix`, `strip_suffix` and `split_once`; `take_chars` and `shorten`,
  by characters; and `is_char_boundary`, `floor_char_boundary` and `ceil_char_boundary`, for
  slices that cut no character in two.
- `math.min` and `math.max` take integers too, and `math.clamp` keeps a number within limits.
- A `ui` view takes swipes: `.on_swipe(Right, handler, icon: Undo)` runs its handler when two
  fingers go across a trackpad over it, or one across a screen. The view follows them and
  springs back; scrolling and selecting text stay as they were.
- A `ui` view can be told when the pointer comes and goes (`.on_hover`), and what is only wanted
  under the pointer, a row's buttons, is drawn there with `.shown_on_hover()`, without a build
  for each row crossed.
- A `ui` window can float over other programs' windows (`Window(floating: true)`). With `glass`
  on macOS 26 and later it has the system's own Liquid Glass buttons, menus and tooltips. The
  menu of a button at the foot of such a window opens above it, over the window, as a menu
  the framework draws does.
- `focused:` gives an element the focus each time it becomes true where `autofocus` is set too: a
  field that had the focus from the start couldn't be given it back.
- A `ui` window has a largest size as well as a least one (`Window(max_width:, max_height:)`),
  both followed as the view changes; `resizable: false` keeps it the size it is, and
  `on_full_screen` tells the program when it fills the screen.
- `input.key`, `press` and `type_text` take `to:`, a process to send the keys to.
- `json.Value` is read by path, as `v.text_at("choices.0.delta.content")`, without copying what
  is on the way: `get_path`, `text_at` and `items_at`. `toml.Value.get_path` no longer copies
  the whole document first.
- `ui`'s `Row(wrap: true)` goes on in another line when its children don't fit in one.
- `http.stream` and `http.event_stream` take a `gone` channel, which closes when the client
  leaves. `net` speaks ALPN.
- `http.send_streaming` gives a response's body as it arrives, by the piece or as server-sent
  events. A read that takes longer than `timeout_ms` can be made again, and a body that ends too
  soon is an error each time it is read, never an end.
- A failed `assert` shows both sides of a comparison, and says which part of an `a && b` was false.
- Iterator chains have `find`, `position`, `first`, `last`, `take(n)` and `skip(n)`. Lists have
  `index_of` and `truncate`, and `contains` of a list of `String` takes a `str`.
- `child.stdout.lines()` reads what a child process writes a line at a time, as it arrives, and
  `encoding.utf8_decoder()` makes text of bytes that come in pieces. Neither breaks a character
  that arrives in two of them.
- A warning, W0005, for an `assert` whose condition changes something. `uni fix` rewrites it.
- A warning, W0006, for a call to an `async fn`, a `time.sleep` or a `spawn` whose task is dropped at
  once: without `await` or `.detach()` it is cancelled, and used to do nothing in silence.
- `.selectable()` on a view that holds texts (a message's bubble): a press anywhere in it, beside
  a list's bullet or between two paragraphs, selects from the text nearest it. A selectable
  `markdown.Markdown` does this for its whole document.
- `ui` text that comes in pieces, as a model's reply does: under `.arriving()` the words added
  fade in one after another, evenly however large the pieces, and with `ListView(glides: true)`
  a list at its end moves up on a spring as it grows. Both only paint: nothing is built or laid
  out for their frames.
- More motion in `ui`: curves of a program's own (`Springy(ms, bounce)`, `EaseOut(ms)`,
  `EaseInOut(ms)`, `Linear(ms)`), a `delay:`, and transitions from any offset or size (`Offset`,
  `Grow`), at once (`Instant`), or that leave another way than they enter (`leave:`).


### Changed

- What the system says went wrong is worded the same everywhere: a connection that takes too long is
  "Connection timed out" on macOS too, where it was "Operation timed out", and in programs built with
  `--static` or for Android. The words are those of Linux's C library.
- `file.temp_dir` and `file.temp_file` give a path without symbolic links. On macOS the folder is
  behind one (`/var` is `/private/var`), so the path was another than the one `os.cwd`, `watch` or
  another program gave for the same folder. On Linux it was the same already.
- Error messages know more of what was meant: names that other languages give a method
  (`length()`, `substring`, `unwrap`), syntax of theirs (`===`, `and`, `switch`, `x ? a : b`),
  `import std.fs`, a value on the last line without `return`, and what to do with an optional
  where its value is wanted. A `{` that is never closed is pointed at.
- A `ui` `Effect`, `Stream`, file dialog, notification or clipboard element is known by its key and
  where in the program it is written, not by its place among its siblings. Elements that come and go
  before it no longer cancel it and start it again. One that counted on that takes a new key.
- Two rows of a `ui` `ListView` with the same `row_key` no longer end the program. Such rows, and two
  views beside each other with the same `key`, are told apart by their order, and standard error
  says once where they are.
- A `ui` view that comes back while its `.transition` takes it out turns round from where it is. It
  came in afresh beside its own fading copy.
- A `ui` box growing under `.animated` cuts what it holds to its size so far. Its new content was
  drawn over what is under it until the box caught up.
- In a `ui` window with a `.table()` that has rounded corners, controls after the table show their
  focus ring.
- `ui`'s `ListView` puts the row it scrolls to where `scroll_align:` says, goes back to it with
  another `scroll_turn:`, and tells `on_visible:` which rows show and whether it is at an end.
  With `height: 0, grow: 1` it builds the rows that fill it; it built one.
- `math.sin`, `cos`, `tan`, `atan2`, `exp`, `ln` and `pow` give the same result to the last bit on
  every system. macOS and Linux gave others, so a program could print other digits on each. They
  can differ in the last digit from what earlier versions gave, and on a Mac `sin` and `cos` take
  about twice as long ([0039](docs/decisions/0039-same-maths.md)).
- `ui`'s `ListView(scroll_to:)` scrolls to a row once, when it becomes another row, and then lets the
  wheel move the list. It held the row in view at every build. A program that set it back to `None`
  after a moment no longer needs to.
- On macOS and iOS, TLS clients use Apple's Network.framework instead of OpenSSL.
- `uni check` on a folder checks a file with tests once, with the program that reads it,
  instead of again as a program of its own: a folder of many tests takes a tenth of the time.
- In `ui`, a wrapping text in a `Row` narrower than its longest word, or than its `min_width`, is
  as tall as the lines it has. It was as tall as a narrower text, and could stay so.
- A `ui` window gives back the memory of pictures it no longer shows, or shows at another size,
  and forgets how far across a row was scrolled when the row leaves, as it does a scroll view's.
- `Map` and `Set` hash their keys with a random key for each process
  ([0034](docs/decisions/0034-keyed-map-hash.md)).
- A `ui.ListView` made wider or narrower no longer jumps at the next scroll up: the heights of
  the rows out of view, which wrap anew, count as estimates again.
- `m.lock()` in the head of a `for`, or in what an `await` waits for, is given back once the
  head has its value, as SPEC.md says. It was never given back: the next `lock()` of it
  stopped the program or waited forever. The head of an `if` used as a value gives it back
  too, and a branch or arm that locks it again is no longer E0158. A `for` through an
  unfinished iterator chain on a locked value (`for n in m.lock().iter().map(...)`) is E0713,
  as one through the value itself is; end the chain with `.to_list()`.
- Connecting (`net.connect`, and the clients of `http` and the databases) gives an address that
  does not answer only its share of the time limit, and tries IPv6 and IPv4 addresses in turns. A
  dead first address used to take the whole limit. The `_blocking` calls stop at the limit during
  the name lookup too, and say `timed out`, as the async ones do.
- A child process no longer inherits a socket that another thread was opening as it started.
- An unchanged program with assets, which every program that uses `ui` is, comes from the build
  cache as others do. It was linked anew at each `uni run`, `build` and `test`, and each time
  one more copy of it was kept.
- Suggestions that `uni check` gives put an expression in parentheses where what they add would
  go to its last part alone: `(name ?? "none").copy()`, `(a + 1) as i32`. For two number types
  they convert the side that holds less, so `count * 2.5` keeps its fraction. `uni fix` rewrites
  `n++` only where it is a statement, and a name of one or two letters is no longer taken for
  another one.
- Printing an `f64` or an `f32` is about 40 times faster, and so is encoding JSON that holds
  many. The text is the same.
- Removing from a `Map` or a `Set`, and going through one, costs what it holds now, not what it
  once held: a queue emptied from the front was quadratic. A map that shrinks to a quarter gives
  its memory back.
- `regex` allocates its working space once for a text instead of once for each match, passes
  quickly over text no match can start in, and `replace_first` stops at the first match.
  Replacing every run of spaces in a large text takes a fifth of the time.
- `find`, `contains` and `replace` on long texts take a quarter to a half of the time, and
  `encoding.base64_decode` a fifth.
- Long texts are laid out in time that grows with their length, in `text` and in `ui`: 100 KB
  of highlighted code took over eight seconds to show again after an edit, and takes a third
  of one.
- A `ui` window is laid out at most once a frame, and not at all for one in which only springs,
  leaving views or fading scroll bars moved. A spinner scrolled out of view, and a scroll bar
  waiting to fade, no longer keep a window drawing.
- A component keeps its view when a prop that is a function is the same one and uses no
  variable from around it. A `markdown.Markdown` was built again with every build of its parent,
  because its `highlight` is a function.
- A task in a `markdown.Markdown` is laid out as any other item: its text wraps beside the box
  and keeps its bold, code and links. A click on the text no longer ticks the box.
- In a `ui` `Scroll` or `ListView`, what is out of view is no longer painted, nor the lines of a
  long text that don't show. `Tester.scene()` leaves them out, so a golden scene may have fewer
  lines.
- In `ui`, what is hovered follows a scroll: the row that comes under a pointer that stays where
  it is, rather than the one that was there. A tooltip shown goes as its view scrolls.
- A package's `[native]` flags can no longer run programs on the machine that builds it.
- A `spawn`ed job that waits for a pipe or a socket with the `_blocking` functions no longer
  keeps the jobs queued behind it from running. When every worker thread waits so, after a
  tenth of a second, or waits on another job, one more starts: slow requests sent from many
  jobs may now overlap more than one per core.
- So does a `spawn`ed job that sleeps in `time.sleep_blocking`, waits for a child process, or
  waits for a `Mutex`, an `RwLock` or a file's lock that another job holds: a few jobs that poll
  can no longer keep every other from starting. A job's waits for input, children and sleeps are
  added up, so many short ones count as one long one does. The threads the pool grew by end
  after two seconds with nothing to do.
- A compiler made before a release, such as `0.2.0-rc.1`, counts as the release it leads to where
  a package asks for `uni = ">=0.2"`. It counted as 0.0.0, and no package accepted it.
- A long build no longer ends with "This is a compiler bug" when another build
  has removed object files it needs from the shared cache: it makes them again.

## 0.1.0 (2026-12-08)

The first release: the language of [SPEC.md](SPEC.md), the compiler and its tools, the package
manager and the standard library, for Linux and macOS on x86_64 and arm64.
