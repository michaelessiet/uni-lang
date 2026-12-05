# `apple`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import apple` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Apple's frameworks, as Objective-C classes Uni sends messages to: what Foundation, AppKit,
QuartzCore and Metal give a program that opens a window and draws in it, as
[`ui`](ui.md#on-macos) does on macOS. The classes are declared with `extern objc class` (SPEC.md
section 14, "Objective-C classes"; [decision 0022](../decisions/0022-objective-c-classes.md)),
so a method is a message, sent in `unsafe`, and its name is its selector's, with `_` where the
selector has a colon inside it (`initWithContentRect_styleMask_backing_defer`). Source:
[`compiler/std/apple.uni`](../../compiler/std/apple.uni).

```uni
@experimental import apple

fn main() {
    if !apple.available() {
        print("not one of Apple's systems")
        return
    }
    unsafe {
        const s = apple.ns_string("héllo")
        print("{apple.text(s)}: {s.length()} UTF-16 units")
        const device = apple.system_default_device() ?? return
        print("a GPU: {apple.text(device.name()).len > 0}")
    }
}
```

On other systems the module compiles, and using a class traps; `apple.available()` says which.

## What is in it

- **Foundation.** `NSObject`, `NSString`, `NSAttributedString`, `NSDate`, `NSError`, `NSArray`
  and `NSProcessInfo`, with the methods `ui` uses. `ns_string(s)` makes a string and
  `text(s)` reads one back; `selector(name)` is a selector for a method that takes one
  (`setAction:`); `rect` makes a `CGRect`. `push_pool()` and `pop_pool(pool)` push and pop an
  autorelease pool, which a loop that sends messages wants each turn.
- **AppKit.** `NSApplication`, `NSScreen`, `NSWindow`, `NSView`, `NSResponder`, `NSEvent`,
  `NSTextInputContext`, `NSPasteboard`, `NSMenu` and `NSMenuItem`, with the numbers of their
  enumerations as constants (`NS_WINDOW_TITLED`, `NS_FLAG_COMMAND`, `NS_EVENT_MASK_ANY`, ...).
  `watch_fd`, `enable_fd_callbacks` and `unwatch_fd` wake a run loop when a file descriptor can
  be read, which is how the `ui` loop hears of finished tasks.
- **QuartzCore.** `CALayer` and `CAMetalLayer`, and the `CAMetalDrawable` it gives.
- **Metal.** `system_default_device()`, and the device, library, function, command queue and
  buffer, render and blit encoders, pipeline and sampler states, buffers, textures, and their
  descriptors, with `region` and the pixel formats and other numbers the `ui.gpu` backend
  uses. Metal's objects are known to Objective-C by protocols, not classes: they are declared
  as classes all the same, and have no class object (`objc_class()` traps).

A program declares what is not here with `extern objc class` of its own; a class declared in
another module can be its superclass.

## Not yet

Classes are written by hand, with what `ui` needs: there is no generator from Apple's headers
(`uni objc-bindgen`). Blocks, protocols with optional methods and weak references are not
declared yet, nor UIKit, WebKit or CoreText.
