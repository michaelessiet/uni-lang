# 0013: Uni gets its own GPU-drawn user interface framework, developed now as an experimental module

- Status: accepted; its programming model and syntax are replaced by
  [0014](0014-ui-syntax.md), its platforms by [0023](0023-five-platforms.md), and the decision
  to build the framework stands
- Date: 2026-12-02
- Changes: [docs/proposals/ui.md](../proposals/ui.md) (rewritten) and its examples in
  `docs/proposals/ui/`; SPEC.md section 22; replaces the timing of
  [0007](0007-user-interfaces-after-1.0.md); the commit that adds this record

## Context

Decision 0007 moved user interfaces out of the 1.0 specification and into a proposal, to be taken up
after 1.0. Two things have changed since.

First, there is a production program waiting for it. Vitre, a native macOS client for a
coding-agent server, is about 108,000 lines of Rust on Zed's GPUI, with two vendored Apache-2.0
trees under it (`gpui-component`, 82,000 lines of widgets, and `gpui-frost`, GPUI patched for scene
capture and transparent blending). Its backend is already being rewritten in Uni
(`apps/server-uni`). Rewriting the app as well would give Uni its largest program and its first
interface, and its needs are concrete: a code editor with tree-sitter, a terminal, virtualised lists
over tens of thousands of rows, streamed Markdown, diffs, menus, a command palette, settings, a
browser preview on WKWebView, all on translucent glass with spring animations.

Second, the language now has what the platform layers need from C. Decision 0012 added `@export
fn`, C function pointers, C structs by value and `extern struct`, so AppKit's callbacks, Metal's
geometry types, the Objective-C runtime and JNI are within reach.

The target platforms are macOS (for Vitre), iOS and Android.

## Decision

Uni gets its own user interface framework that draws everything itself on the GPU, in the manner of
GPUI, developed now as the standard library module `ui`, marked `@experimental` as a whole. It is
outside the stability guarantee and does not hold up 1.0; it comes back to SPEC.md as section 22
when its API has carried Vitre for a while. Its design is docs/proposals/ui.md. In brief:

- The program owns its state as ordinary values. Each frame a `view` function builds an element tree
  from it; the framework lays out (flexbox, written in Uni), paints into a scene of GPU primitives,
  and hit-tests. Input becomes messages, plain values the program handles in `update`. No callbacks
  are stored and there is no entity map. The loop is the program's own `async fn main`.
- Renderers on Metal (macOS, iOS) and Vulkan (Android, and headless Linux on Mesa's software Vulkan,
  so that most of the work is tested in Linux CI with scene and pixel snapshots).
- Text shaped with HarfBuzz everywhere, rasterised with CoreText on Apple systems and FreeType
  elsewhere, through the C interop.
- The language gains, as the work needs them: Objective-C interop (`extern objc class`, `objc
  class`, `extern block`, generated bindings), JNI on top of `jni.h`, the event loop as a guest of
  CFRunLoop and ALooper, main-thread rules, C, C++ and Objective-C sources in packages, `uni build
  --app` with signing, iOS and Android targets, and build-time shaders. Each will have its own
  decision record when it changes SPEC.md.
- Vitre is the first production test, ported panel by panel against the same sidecar, its pure
  state logic first.

0007's reasoning about the specification stands: nothing goes into SPEC.md until it is settled.
Only its timing is replaced.

## Alternatives

- **A webview** (the Electron and Tauri model: HTML and CSS in WKWebView or Android's WebView, Uni as
  the backend). It is the fastest route to a first screen, and Vitre came from exactly there: it is a
  rewrite of an Electron app, made because the web stack's memory, start-up and input latency were
  the problem. Uni would be a backend language behind a JavaScript interface, the interface's cost
  would be outside Uni's control (contrary to design rule 1), and the editor, terminal and lists
  would be JavaScript libraries. Vitre still embeds one WKWebView, for its browser preview, which the
  design supports as a native view.
- **Native widgets** (AppKit, UIKit and Android Views through interop). Platform-perfect controls
  and accessibility for free, but three interface codebases for three platforms, each with its own
  layout and text system; Vitre's design is custom (glass surfaces, its own chrome, animated orbs,
  a command palette, an editor and a terminal that no platform provides), so most of it would be
  custom-drawn anyway; and nothing could be tested off the device. The ownership fit is also the
  worst of the options: long-lived widget objects holding callbacks are `shared mut` objects and
  owned closures capturing handles everywhere.
- **Binding GPUI.** GPUI is the architecture this design follows, and it works. But it is a Rust
  library with no C interface, and its API is built from generics, traits, closures capturing
  `&mut App` and lifetimes, none of which crosses a C boundary; a binding would be thousands of
  hand-written shim functions, a Rust toolchain in every Uni build, and two ownership models
  fighting over every callback. GPUI also has no iOS or Android backend, is versioned with Zed
  rather than as a library with stability promises (Vitre pins a Zed revision and patches four of
  its crates), and its licence firewall (Apache-2.0 GPUI beside GPL Zed crates) would follow Uni.
  The same holds, more or less, for Flutter's engine (C++, built around Dart), Skia (C++ without a C
  API) and Slint (Rust and C++, with its own markup language).
- **Wait until after 1.0**, as 0007 planned. The interface is where Uni's model meets the most
  demanding real program it will see, and the language features the work needs (Objective-C and
  JNI interop, the run loop, `own` and `mut` in `fn` types, moving out of a matched message) are
  better found and designed before the 1.0 guarantee fixes the language around them. Being
  experimental, the module costs 1.0 nothing.
- **Immediate mode**, as the earlier proposal had it. Kept as the starting point and changed for
  reasons the proposal gives (section 2.1): layout and layering need the whole tree, and Uni's
  borrowing rules refuse the nested trailing blocks it relied on (E0208).

## Consequences

The module and the language features are a large amount of work: years for a small team, by the
proposal's own estimate (section 7.4). The roadmap orders it so that the first four milestones are
built and tested on Linux without a Mac, each useful on its own, and Mac hardware and a macOS CI
runner are needed from the fifth.

The standard library vendors C and C++ libraries for the first time (HarfBuzz, FreeType, SheenBidi,
libunibreak, tree-sitter, md4c, stb_image, libwebp), all under permissive licences, built through
the new native-sources support so that programs using `ui` need nothing installed.

Writing the proposal's examples against a stub with today's compiler found five smaller language
changes worth making (proposal section 5.5); they are proposed separately and each gets its own
record.

Nothing written today changes: no program uses `ui`, and an experimental module may change between
releases (docs/stability.md). The error range E07xx, which 0007 noted the interface rules would join,
gets the main-thread rule.
