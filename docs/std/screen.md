# `screen`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import screen` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

What is on the screen on macOS: the windows open, front to back, and pictures of a window or of
the whole display. It is for what [`accessibility`](accessibility.md) cannot read: an app that
draws its content itself, as a video editor's timeline, a game or a canvas does, shows a model
its pixels instead. Source: [`compiler/std/screen.uni`](../../compiler/std/screen.uni).

```uni
@experimental import screen
@experimental import image
import file

fn main(): Result<void> {
    if !screen.available() {
        print("only on macOS")
        return
    }
    if !screen.is_allowed() {
        screen.ask()
        return error("allow this program in System Settings, then run it again")
    }
    for w in screen.windows() {
        if w.layer == 0 {
            const picture = screen.window(w.id)?
            file.create("front.png")?.write_bytes(image.encode_png(picture))?
            return
        }
    }
}
```

## Permission

Pictures need the person to allow the program in System Settings, Privacy & Security, Screen &
System Audio Recording. Until then `window` and `display` fail with an error that says so, and
`is_allowed()` is false; `ask()` also shows the system's dialog that leads there. The list of
windows needs no permission, but without it the system leaves out other apps' window titles.
A program run from a terminal has the terminal's permission.

## Windows

| Function | |
|---|---|
| `windows(pid = None, on_screen_only = true)` | The windows open, front to back, as `Window`s; with `pid`, one app's; with `on_screen_only: false`, also those minimized, hidden or on another Space. The desktop is left out |
| `app_windows(pid)` | One app's ordinary windows on the screen (layer 0, with a size), front to back |

A `Window` has `id`, the window server's number for it, which `window` takes; `pid` and `app`,
the process and name of the app it belongs to; `title`; `frame`, a `Frame` of `x`, `y`,
`width` and `height` in points from the top left of the main display, as `accessibility` and
[`input`](input.md) use; `layer`, 0 for an app's ordinary windows and higher for the menu bar,
the Dock and panels; and `is_on_screen`.

## Pictures

| Function | |
|---|---|
| `window(id, timeout_ms = 5000)` | A picture of one window as it is drawn, whatever is in front of it, without its shadow |
| `display(timeout_ms = 5000)` | A picture of the main display as the person sees it, without the pointer |

A picture is an [`image.Image`](image.md) at the screen's pixels, so twice the window's points
on a Retina display; `image.encode_png` encodes it for a model. Both wait for the system and are `@blocking`; async code calls them in `spawn`. The
system answers them on a queue of its own, so a program in `ui.run` may call them from any
thread, the main one included only if it can wait. A window that is minimized or on another
Space may come out blank, or as it last was.

The pictures come from ScreenCaptureKit's `SCScreenshotManager` (macOS 14 and later). Its
answers are given to Objective-C blocks; the module lays its blocks out by hand, as the `ui`
host does for WebKit's and the notification centre's, and waits on a semaphore the block
signals.

## Testing

`compiler/tests/programs/std_screen.uni` checks that the module compiles and says where it is
available, on every system. `compiler/tests/objc/screen.uni` runs on macOS: it fills its own
window with red, finds it in the window server's list, and takes pictures of it and of the
display. Without the permission it checks that the picture fails with the error that says so.
