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

- **Foundation.** `NSObject`, `NSString`, `NSAttributedString`, `NSDate`, `NSError`, `NSArray`,
  `NSDictionary`, `NSURL`, `NSURLRequest`, `NSNotification`, `NSBundle`, `NSUserDefaults` and
  `NSProcessInfo`, with the methods `ui` uses. `ns_string(s)` makes a string and
  `text(s)` reads one back; `selector(name)` is a selector for a method that takes one
  (`setAction:`); `rect` makes a `CGRect`. `push_pool()` and `pop_pool(pool)` push and pop an
  autorelease pool, which a loop that sends messages wants each turn.
- **AppKit.** `NSApplication`, `NSScreen`, `NSWindow`, `NSView`, `NSResponder`, `NSEvent`,
  `NSTextInputContext`, `NSPasteboard`, `NSDraggingInfo`, `NSOpenPanel`, `NSSavePanel`, `NSMenu`
  and `NSMenuItem`, with the numbers of their
  enumerations as constants (`NS_WINDOW_TITLED`, `NS_FLAG_COMMAND`, `NS_EVENT_MASK_ANY`, ...).
  `watch_fd`, `enable_fd_callbacks` and `unwatch_fd` wake a run loop when a file descriptor can
  be read, which is how the `ui` loop hears of finished tasks; `current_mode()` names the mode
  the main run loop runs in (`NS_EVENT_TRACKING_RUN_LOOP_MODE` while AppKit tracks a menu or a
  live resize). `NSAppleEventManager` and `NSAppleEventDescriptor` hold an Apple Event, such as
  the system's request to quit (`AE_QUIT_APPLICATION`), unanswered and answer it later.
  `NSRunningApplication` is a program in the user's session, as the Dock knows it: found by
  its process id (`runningApplicationWithProcessIdentifier`), asked to quit (`terminate`,
  which lets it save its work) or stopped (`forceTerminate`). `NSImage`,
  `NSBitmapImageRep` and `NSGraphicsContext` draw AppKit's images into pixels.
  `NSDockTile` is the application's icon in the Dock (its badge), and `NSStatusBar`,
  `NSStatusItem` and `NSButton` the items at the right of the menu bar.
- **Icons.** `file_icon(path, size: 64)` is the icon Finder shows for a file or folder (an
  application's own, for an `.app`), and `pixels_of(img, width, height)` any `NSImage`, both as
  an `image.Image` that [`ui.picture`](ui.md#images-canvases-and-charts) shows. AppKit draws
  them, so they are made on the main thread. `image_of(pixels, width, height)` goes the other
  way: an `NSImage` of an `image.Image`, shown at a size in points.
- **UserNotifications.** `UNUserNotificationCenter`, `UNMutableNotificationContent`,
  `UNNotificationRequest`, `UNNotificationSound`, `UNNotification` and
  `UNNotificationResponse`. The program is not linked with the framework: it loads it with
  `load_framework("UserNotifications")` first, and asks for the notification centre only in an
  application bundle with an identifier, since the framework raises an exception otherwise.
- **QuartzCore.** `CALayer` and `CAMetalLayer`, and the `CAMetalDrawable` it gives.
- **WebKit and AVFoundation.** `WKWebView`, and `AVPlayer`, `AVPlayerItem` and
  `AVPlayerLayer` with `CMTime`, for `ui`'s native views. They are not linked:
  `load_framework(name)` loads a system framework (`"WebKit"`) when it is first needed, and its
  classes are found then.
- **Metal.** `system_default_device()`, and the device, library, function, command queue and
  buffer, render and blit encoders, pipeline and sampler states, buffers, textures, and their
  descriptors, with `region` and the pixel formats and other numbers the `ui.gpu` backend
  uses. Metal's objects are known to Objective-C by protocols, not classes: they are declared
  as classes all the same, and have no class object (`objc_class()` traps).
- **IOSurface.** `unsafe iosurface_size(surface)` and `iosurface_pixel_format(surface)` read
  an `IOSurfaceRef` (`IOSURFACE_BGRA`, `IOSURFACE_RGBA`), and `cf_retain` and `cf_release`
  keep and let go of it, as of any Core Foundation object; a Metal texture is made over its
  memory with `newTextureWithDescriptor_iosurface_plane`, which is how a `ui.FrameView` draws a
  simulator's display with nothing copied.

A program declares what is not here with `extern objc class` of its own; a class declared in
another module can be its superclass.

## Processes and the machine

What Activity Monitor shows, read from the kernel (`libproc` and Mach), a few calls a process.
`machine()` gives a `Machine`, which keeps what the counters need, and its methods read them:

| Method | Gives |
|---|---|
| `process_ids()` | The ids of the processes running now |
| `process_info(pid)` | A `ProcessInfo`: `pid`, `ppid`, `uid`, `name`, `path`, and `responsible`, the process macOS holds responsible for it (the app, for an app's helpers; the terminal, for what runs in one). Any user's process can be read |
| `process_usage(pid)` | A `ProcessUsage`: processor time (`cpu_ns`), memory (`memory`, Activity Monitor's footprint) and bytes read from and written to disk since it started. `None` for another user's process, unless the program is root's |
| `cpu_ticks()` | `CpuTicks`: the processors' `user`, `system`, `idle` and `nice` time since the machine started, all of them together; rates come from two of them |
| `memory_use()` | `MemoryUse`: `total`, and `used` as Activity Monitor divides it (`app`, `wired` and `compressed`), with `cached` apart |
| `network_bytes()` | `NetworkBytes`: bytes `received` and `sent` through every interface but the loopback |

`machine.cpus` is how many processors there are. `signal_process(pid, force: false)` sends
`SIGTERM`, or with `force` `SIGKILL`, and says whether it was sent; `user_id()` is the user the
program runs as. These are counters since a start: a rate is the difference of two samples
over the time between them, as [`examples/29_activity`](../../examples/29_activity) takes
them, each second on a worker thread.

## Not yet

Classes are written by hand, with what `ui` needs: there is no generator from Apple's headers
(`uni objc-bindgen`). Blocks, protocols with optional methods and weak references are not
declared yet, nor UIKit or CoreText.
