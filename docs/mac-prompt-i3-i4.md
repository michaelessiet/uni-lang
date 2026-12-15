# Uni on iOS: the runtime (I3) and the UIKit host (I4)

You're working in `michaelessiet/uni-lang` on a Mac with Xcode. Your job is slices I3 and I4 of
`docs/proposals/apple-plan.md` (PR #58). Read that plan's "iOS (U10)" section first.

## Where to start

- Start from a branch that has both of these. If they have merged, branch from `main`. If
  not, make a new branch from `claude/ios-targets` and merge `origin/claude/ui-touch` into it:
  - PR #60 `claude/ios-targets`: the iOS targets and the stub `compiler/std/ui/host.ios.uni`.
  - PR #59 `claude/ui-touch`: `ui/touch.uni`, with touches, gestures, the safe area and the
    keyboard as layout inputs.
- Name the branches `claude/ios-runtime` (I3) and `claude/ios-host` (I4). Push to those
  branches only. Open one PR per slice against `main`, or against the other slice's branch
  when stacking.
- Never merge, rebase, amend or force-push. Never skip or disable a test.
- End each commit with:
  ```
  Co-Authored-By: Claude <noreply@anthropic.com>
  ```
- Use the repo's PR template headings: "What this changes, and why", "How it is tested", and
  the 4-item checklist.

## I3: the runtime on iOS

- Run the regression programs (`compiler/tests/programs`, as `tests/examples.rs` does) built
  with `--target aarch64-apple-ios-sim` under `xcrun simctl spawn booted`. Fix what fails in
  the runtime (`compiler/src/runtime*.h`) and std. A program that needs processes is expected
  to fail with the iOS error #60 added; note those programs in the PR.
- Files live inside the app's container. `os.home()`, the caches folder and the documents
  folder resolve there. Use `NSSearchPathForDirectoriesInDomains`, or `HOME`, which the
  simulator sets.
- The event loop uses kqueue, as on macOS. Check that `watch` works, or report that it fails
  cleanly.
- **TLS goes through Network.framework. This is decided: no OpenSSL on Apple's systems.**
  Read "M9's TLS: how Network.framework fits the runtime" in the plan (branch
  `claude/apple-plan`) first. The runtime layers TLS on a socket it already holds
  (`net.start_tls` after an HTTP proxy's `CONNECT`, Postgres's and MySQL's TLS requests), and
  Network.framework cannot run TLS over a socket it did not open. The plan's design:
  - The `tls` handle of a `Socket` holds an `nw_connection_t` (made with
    `nw_parameters_create_secure_tcp`, SNI, ALPN as `http` asks, TLS 1.2 at least, the
    system's trust store) and one end of a `socketpair`. The runtime's reads and writes on a
    TLS socket become plain I/O on that end, so the event loop, timeouts and cancelling stay
    as they are. A pump on a serial dispatch queue copies both ways
    (`nw_connection_receive` → `write`; a `dispatch_source` on the socket → `nw_connection_send`).
  - `connect_tls`: an `nw_connection` straight to `host:port`.
  - `start_tls` on an open socket: a loopback relay. Listen on `127.0.0.1:0`, connect an
    `nw_connection` to it with TLS and `sec_protocol_options_set_tls_server_name(host)`, and
    pump between the accepted socket and the open one. `verify: false`, `any_host` and
    `ca_file` go through `sec_protocol_options_set_verify_block` (`SecTrustEvaluateWithError`
    with anchors from the PEM file, or no check).
  - Servers (`listen_tls`) stay on OpenSSL where it's found, with a clear error where it isn't.
  - Do iOS first behind `TARGET_OS_IOS` if macOS needs more; macOS is the same code, so aim
    for both. Keep OpenSSL for Linux and Android.
  - Test with the existing TLS programs (`net_tls_verify`, `tls_peer_gone`, `http_async`,
    `std_http`, `http_client_limits`), and one request to a real host if the network allows.
- Write down the simulator results: which programs pass, and which fail and why.

## I4: the UIKit host (`compiler/std/ui/host.ios.uni`)

Use `host.macos.uni` as the model and keep the same split: the runtime (`Runtime`) does
everything headless, and the host only feeds it events and presents frames.

- **App and window:**
  - Call `UIApplicationMain` from `run_window`, with an app delegate and a scene delegate
    class made through the Objective-C runtime the way `apple.uni` makes AppKit's.
  - Create a `UIWindowScene` with a `UIWindow`, whose root view controller's view is a
    `UIView` subclass backed by a `CAMetalLayer`.
  - Reuse `ui/metal.uni` and the gpu code. #60 already keeps textures in
    `MTLStorageModeShared` on iOS.
- **Frames:** drive them from a `CADisplayLink`. Draw only when the runtime wants a frame,
  as on macOS (`want_frame`/`step_once`).
- **Touches:** `touchesBegan`/`Moved`/`Ended`/`Cancelled` feed `touch.uni`'s pointer events.
  Each `UITouch` gets its own id, and `touch_down`/`touch_move`/`touch_up` are the entry
  points the tests use. Turn on multi-touch.
- **Text:**
  - Make the view a `UITextInput` client, so typing, the software keyboard, marked text and
    input methods work.
  - Reuse the macOS input client's document model: `InputDocument`, `doc_range`, and the
    UTF-16 helpers.
  - The keyboard frame (`UIKeyboardWillChangeFrameNotification`) and the safe-area insets
    (`safeAreaInsetsDidChange`) go into I1's layout inputs.
- **Clipboard:** a `UIPasteboard` clipboard implementing the `Clipboard` interface, with
  `read()`/`write(ClipContent)` for text, HTML, URL, PNG and files. PR #65 added that
  interface; if it hasn't merged, text alone is fine.
- **Accessibility:** expose `UIAccessibilityElement`s built from the same access tree as
  macOS (`access_nodes`).
- **Lifecycle:** going to the background and back, and memory warnings, become events a
  program can handle. Stop the display link while in the background.
- **Theme:** dark mode (`traitCollection.userInterfaceStyle`), Dynamic Type (the preferred
  content size category as a text scale), and the accent colour feed the theme, as
  `read_system` does on macOS.
- **Fonts:** CoreText exists on iOS. Make `system_fonts.macos.uni` serve both systems. Either
  rename it `system_fonts.apple.uni` (the `apple` group covers macos and ios in `targets.rs`;
  update `STD_SYSTEM_PARTS` in `modules.rs`), or add an iOS copy if APIs differ.
- **Tests:**
  - Add `compiler/tests/objc` programs for the iOS pieces that can run without a window.
  - Run a ui program (the gallery, or `examples/` with a window) on the simulator and take
    a screenshot with `xcrun simctl io booted screenshot`.
  - Attach the screenshots to the PR.
  - Packaging (I5, `uni build --app --target ...-ios-sim`) isn't built yet. Until it is,
    hand-assemble a minimal `.app` (Info.plist and the binary) to install with
    `simctl install`, and describe the steps in the PR.

## The benchmark on macOS and iOS (for the comparison video)

The Linux comparison is done (`bench/compare` on branch `claude/bench-compare`; the video is
rendered by `bench/compare/video/reel.uni`). The same 10,000-row list on Apple's systems is
in `bench/compare/apple/`: SwiftUI, AppKit, UIKit, Flutter, Electron, Tauri, React Native
and Uni, with `run_apple.py` and a README giving every command. None of it could be built
where it was written (no Mac), so expect to fix build details.

1. `git fetch origin claude/bench-compare` and work in a worktree of it; commit fixes there.
2. Follow `bench/compare/apple/README.md`: build each app, run `run_apple.py` for macOS (10
   runs) and for the iOS Simulator (10 runs; an iPhone 16-class device), with the Mac quiet.
3. Uni on iOS runs once I4's host draws a window; run the benchmark again then, and add it.
4. Render the video with the macOS and iOS results (the README says how), and commit the
   results, screenshots and the MP4's frames' source data (not the MP4) to the branch.
5. Report the numbers, as a table per platform, and where the video is on disk.

## Report back

When you're done or blocked, report:

- the PR numbers;
- what runs on the simulator;
- what doesn't, and why;
- anything you changed outside these files.
