# macOS and iOS: what is left, and in what order

A working plan for making Uni's two Apple platforms complete: the rest of milestone U7 of the
[ui proposal](ui.md) ("U7: the macOS backend") and all of U10 ("iOS"). It is written so that a
session that has not seen the work so far can pick it up, and it replaces the U7 plan, whose
slices 1 to 5 are done. What lands is documented in [docs/std/ui.md](../std/ui.md),
[docs/guide/building.md](../guide/building.md) and the proposal's U7 and U10 paragraphs, as
each slice lands, and the slice's line here is struck out. The file is deleted when both
milestones are done.

"Complete" means: a program written with `ui` runs on a Mac and on an iPhone or iPad as a
signed app that does what its users expect of an app on that system. It draws everything
`ui.md` documents, takes every kind of input the system has, works with the system's services
(the clipboard, drag and drop, accessibility, input methods, the network), and is packaged,
signed and run with one command. Nothing in `ui.md`'s "Not yet" section is about macOS or iOS
when this plan is done.

## How the work is split

Most of `ui` is portable Uni code that runs headless on Linux, with golden images and the
`ui.testing` driver. A slice is built and tested there first, then wired to AppKit or UIKit.
The wiring, and anything that needs Xcode, a simulator or a device, is done on a Mac: by a
session on the Mac, from a prompt that names the branch, the files and the tests to run.

| Where | What |
|---|---|
| Linux | The `ui` runtime and renderer, the compiler's targets and packaging logic, headless tests and golden images, docs |
| Mac | `host.macos.uni` and the iOS host, `objc` tests, Xcode, `simctl` and `devicectl`, signing, recording |
| Either | CI: the macOS job runs on GitHub's macOS runners; an iOS simulator job is added in slice I7 |

## macOS

### M1. The renderer's missing fills

- Linear and radial gradients as a fill of a box, a path and text (`Gradient.linear(angle,
  stops)`, `Gradient.radial(stops)`), drawn in the fragment shader from a small stops texture.
- Inset shadows (`Shadow(inset: true)`).
- Pictures as textures of their own, not tiles of the colour atlas: an image larger than an
  atlas page, and many large images, draw without evicting text.
- JPEG (baseline and progressive) beside PNG in `image` and `ui.picture_*`. On Apple's systems,
  ImageIO decodes what the system can (HEIC, WebP, GIF's first frame) through
  `ui.picture_file`.
- Rounded corners of a terminal's box-drawing characters.

Tests: golden images headless, the same scenes in the Metal golden test on the Mac.

### M2. Rebuilding less: `Memo`

A component whose props are equal to the last build's, and which ran no handler, keeps its
view (`ui.md`: "A component's view is built again whenever it ran a handler or its parent was
built"). Props compare with `==` where the type has it; a component opts out with
`@memo(false)`. Tests: a build counter in `ui.testing`, and the 10,000-row list in
`bench/ui` builds once per change, not once per row.

### M3. Text that can be selected, and a richer clipboard

- `Text` and `Markdown` select with the pointer and the keyboard (`.selectable()`), copy with
  the system shortcut and the Edit menu, and show the selection in the theme's colour.
- The clipboard holds images (`ui.clipboard.set_picture`), HTML beside plain text, and URLs.
- A terminal selects and copies its text.

### M4. Several windows

`ui.run` takes one root; `ui.open_window(Window {...}, root)` opens another, and closing the
last window ends `ui.run` (or not, with `App(stays_open: true)`, as Mac apps do). Each window
has its own scene, layers, focus and accessibility tree; tasks and stores are shared. The
Window menu lists them, and a window's frame is restored when it is opened again by its key.

### M5. Native views

As designed in `ui.md` ("Native views"): `WebView(url, key:)` as a `WKWebView`,
`VideoView(url, key:)` as an `AVPlayerLayer`, and `NativeView(make:, update:)` for a program's
own `NSView`, in flipped container views above the Metal view, clipped to their scroll
ancestors and hidden under an open layer. Headless, an empty box with its role and label.

### M6. Drag and drop, and file dialogs

- Dragging out of a window: `.drag_source(files: | text: | picture:)` starts an
  `NSDraggingSession`.
- Drops carry images and URLs, not only files and plain text.
- File dialogs take uniform types (`allowedContentTypes`), with extensions turned into types
  for the programs that give extensions.

### M7. Scrolling and layers

Scroll thumbs that can be dragged and that show while scrolling (as the system's overlay
scrollers do); scroll views inside layers measured, so a popover's `Scroll` scrolls; a popover
placed by the element it names (`anchor:`); tooltips that hold elements, not only text.

### M8. The editor and the terminal

- The editor highlights syntax (a tokenizer per language, Uni's own first, from the
  compiler's lexer rules) and folds blocks.
- The terminal reports the mouse (SGR modes 1000, 1002, 1006), reflows its lines when
  resized and tells its owner the new size (`on_resize`), and shows an input method's
  composition at the cursor.

### M9. The system's services

- Notifications (`UNUserNotificationCenter`), a Dock badge and Dock menu, a status item in the
  menu bar, opening files and URLs given to the app (`application:openURLs:`), and a URL
  scheme and document types in `uni.toml` (`[app.macos]`).
- TLS that works on any Mac. Today `net` loads OpenSSL from Homebrew or MacPorts, so a signed
  app that makes HTTPS requests fails on a Mac that has neither. **Decided:** on Apple's
  systems TLS goes through the system's own stack, Network.framework (`nw_connection` with
  TLS options), not an OpenSSL carried in the app: apps stay small, certificates are checked
  against the system's trust store and its settings (as Safari's are), and the same code
  serves iOS (slice I3). OpenSSL stays the TLS of Linux and Android. The runtime's TLS
  connection is a stream with a handshake, reads, writes and a close; on Apple's systems
  those become a Network.framework connection whose callbacks run on a dispatch queue and
  wake the event loop, the way the FSEvents watcher does. Recorded as a decision when it lands.

#### M9's TLS: how Network.framework fits the runtime (open question)

Looking at the code for this slice turned up a constraint the decision above did not weigh.
The runtime's TLS is layered on a socket it already holds: `net.connect_tls` connects TCP
and then calls `tls_connect(fd, host)`, and `net.start_tls` starts TLS on a connection that
has already carried plaintext: an HTTP proxy's `CONNECT`, Postgres's `SSLRequest` and
MySQL's capability exchange all do this. Network.framework has no public way to run TLS over
a socket it did not open itself (`nw_connection` always makes its own TCP connection). A
server's TLS (`net.listen_tls(cert, key)`) also needs a `sec_identity_t`, and turning PEM
files into a `SecIdentity` without a keychain needs SPI or a PKCS #12 file.

A design that keeps Network.framework as the only TLS on Apple's systems for clients:

- **A plaintext socketpair per TLS connection.** On Apple's systems the `tls` handle of a
  `Socket` holds a `nw_connection_t` and one end of a `socketpair`. The runtime's reads and
  writes with a `tls` handle go to that end as plain I/O, so the event loop, timeouts and
  cancellation stay as they are. A pump on a serial dispatch queue copies bytes both ways:
  `nw_connection_receive` → `write` to the other end, and a `dispatch_source` on that end
  → `nw_connection_send`. Close and half-close map to `nw_connection_send` with
  `is_complete` and `nw_connection_cancel`.
- **`connect_tls`:** `nw_connection` to `host:port` with TLS options (`sec_protocol_options`
  with the server name, TLS 1.2 at least). The TCP connection `net` opened first is closed
  (or `connect_tls` skips it on Apple). Certificates are checked against the system's trust
  store and settings.
- **`start_tls` on an existing socket:** a loopback relay. A listener on `127.0.0.1:0`
  accepts one connection from an `nw_connection` made to it with TLS, with
  `sec_protocol_options_set_tls_server_name(host)` so SNI and the certificate check use the
  real host; the pump copies between that accepted socket and the existing socket. The
  plaintext side is the socketpair, as above. `verify: false`, `any_host` and `ca_file` map
  to `sec_protocol_options_set_verify_block`, where the block runs `SecTrustEvaluateWithError`
  with the anchors from `ca_file` (`SecCertificateCreateWithData` per PEM block) or skips
  the check.
- **Servers:** stay on OpenSSL where it is found (development Macs). A signed app that
  serves TLS is rare; with no OpenSSL, `listen_tls` fails with an error that says so. Later,
  `listen_tls` could take a PKCS #12 file on Apple's systems (`SecPKCS12Import`).

The cost is one extra copy per byte for every TLS connection, and two for `start_tls`'s;
small next to the TLS work itself. The alternative that needs no relay, Secure Transport
(`SSLSetIOFuncs` over any socket, client and server), has been deprecated since macOS 10.15
and has no TLS 1.3, so it is not proposed. Building this needs a Mac to test; macOS CI runs
`net`'s TLS tests against a local server with a test certificate, which `ca_file` covers.

### M10. The U7 demo, and the benchmarks

The gallery and the Vitre workbench as a signed, notarized app, driven with VoiceOver and
Japanese input (the U7 demo). Then the benchmark suite that compares Uni with AppKit, SwiftUI,
Electron, Tauri and Flutter on the same Mac (cold start, relaunch, a 10,000-row list's first
frame and frame times, a large document, memory), with cards drawn by `ui` itself.

## iOS (U10)

### I1. Touch, gestures, and the screen's edges

In `ui`, headless and tested on Linux:

- Touches as pointers of their own kind (`Pointer.touch`), several at once, with their own
  ids; a tap is a click, so every control that clicks works by touch.
- Gestures: tap, double tap, long press, pan with momentum, pinch and rotate
  (`.on_tap`, `.on_long_press`, `.on_pan`, `.on_pinch`), and the arbitration between a pan and
  a `Scroll` or `ListView` under it, which scrolls with momentum and bounces at its ends.
- Safe-area insets and the on-screen keyboard as inputs to layout (`ui.safe_area()`,
  `.safe_area(Ignore)`), and a focused field scrolled above the keyboard.
- Larger hit targets for touch (44 points), and no hover states from a finger.

`ui.testing` gains `touch_down`, `touch_move`, `touch_up` and `pan`.

### I2. The compiler's iOS targets

`aarch64-apple-ios`, `aarch64-apple-ios-sim` and `x86_64-apple-ios-sim` in `toolchain.rs`
(today it refuses them): `xcrun --sdk iphoneos clang` (or `iphonesimulator`), `-mios-version-min=16.0`,
the SDK's zlib and SQLite linked statically, `os.process` and `process` an error on iOS, no
`dlopen`. `uni build --target aarch64-apple-ios-sim` builds a command-line program that runs
under `xcrun simctl spawn`, so the regression programs run on the simulator.

### I3. The runtime on iOS

The runtime and std built for iOS and their tests passing on the simulator: the event loop
(kqueue or poll, as on macOS), files inside the app's container, `os.home` and the
caches and documents folders, TLS through Network.framework as decided in M9, and the
processes that are not there.

### I4. The UIKit host

`host.ios.uni`, sharing the Metal renderer and the CoreText fonts with macOS:
`UIApplication` and a `UIWindowScene`, a `UIView` with a `CAMetalLayer`, `CADisplayLink`,
touches into I1's events, `UITextInput` for typing and input methods (the macOS client's
document model), the keyboard's frame and the safe area into I1's layout inputs,
`UIPasteboard`, `UIAccessibility` from the same tree as macOS, the app's lifecycle (into the
background, back, memory warnings) as events a program can handle, and dark mode, Dynamic
Type and the accent colour as theme inputs.

### I5. Packaging and running

`uni build --app --target aarch64-apple-ios` makes a `.app` with its `Info.plist`, launch
screen and asset catalogue (`actool`, from the app's 1024-pixel icon), signed with the
provisioning profile `[app.ios] profile` names; `--ipa` wraps it for TestFlight.
`uni run --app --target aarch64-apple-ios-sim` boots a simulator, installs and launches the
app and streams its output; with a device's id it uses `devicectl`.

### I6. Native views on iOS

M5's elements with `WKWebView`, `AVPlayerLayer` and a program's own `UIView`.

### I7. CI and the demo

An iOS simulator job on the macOS runner: the regression programs and the U3 `ui` suite on
the simulator, and the gallery launched and screenshot. The U10 demo: the gallery and the
to-do app on the simulator and on a device.

## Order

I1 and I2 first, since iOS needs them and they do not wait on a Mac; M1 and M2 beside them.
Then I3 and I4 (Mac), M3 to M8 in any order, I5 to I7, M9 and M10 last. Each slice is its own
branch and pull request from `main`.
