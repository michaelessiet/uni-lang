# `input`

> **Experimental.** This module is not covered by the stability guarantee yet and may change in
> a minor release. Importing it warns (W0003) unless the import is written
> `@experimental import input` or the package sets `experimental = true` under `[features]`
> ([docs/stability.md](../stability.md)).

Synthetic mouse and keyboard input on macOS: moves, clicks, drags and scrolls of the pointer,
keys and shortcuts, and typed text, posted to the system as if the person did them, to
whichever app is under the pointer or in front. With [`accessibility`](accessibility.md), which
finds where things are, it is what a program that drives the computer for someone needs.
Source: [`compiler/std/input.uni`](../../compiler/std/input.uni).

```uni
@experimental import input

fn main(): Result<void> {
    if !input.available() {
        print("only on macOS")
        return
    }
    if !input.is_trusted() {
        input.ask_trust()
        return error("allow this program in System Settings, then run it again")
    }
    input.click(400, 300)
    input.type_text("Hello, world")
    input.press("cmd+s")?
}
```

## Permission

The system delivers the events a program posts only once the person has allowed it in System
Settings, Privacy & Security, Accessibility. Until then they are dropped without an error, and
`is_trusted()` is false; `ask_trust()` also shows the system's dialog that leads there. A
program run from a terminal has the terminal's permission.

## The pointer

Points are in the screen's points from the top left of the main display, as `accessibility`
gives frames.

| Function | |
|---|---|
| `mouse_position()` | Where the pointer is, as `(x, y)` |
| `move_mouse(x, y)` | Moves it |
| `click(x, y, button = Button.Left, count = 1)` | Moves there and clicks `count` times; `right_click(x, y)` and `double_click(x, y)` |
| `mouse_down(x, y, button, count)`, `mouse_up(...)` | One half of a click |
| `drag(from_x, from_y, to_x, to_y, steps = 20, step_ms = 10, button)` | Holds the button and moves in steps, `step_ms` apart, so the app sees the drag; `drag_blocking` for code that is not async |
| `scroll(dy, dx = 0)`, `scroll_pixels(dy, dx = 0)` | Scrolls what is under the pointer by lines, or by pixels as a trackpad does; positive `dy` moves the content up |

`Button` is `Left`, `Right` or `Middle`.

## The keyboard

| Function | |
|---|---|
| `type_text(text)` | Types characters, whatever the keyboard layout; a line break is Return |
| `press(shortcut)` | Presses a shortcut such as `"cmd+shift+t"`, `"return"`, `"esc"`, `"f5"`, `"cmd+,"` or `"cmd++"`; an unknown key is an error |
| `key(code, modifiers = [])`, `key_down(...)`, `key_up(...)` | A key by its code, with `Modifier`s held |
| `key_code(name)` | The code of a key: a letter, digit or mark, or a name such as `"return"`, `"tab"`, `"space"`, `"delete"`, `"esc"`, `"left"`, `"page_down"`, `"f1"` |
| `parse_shortcut(shortcut)` | The code and modifiers `press` reads from a shortcut |

Modifiers are written `cmd` (`command`), `shift`, `option` (`alt`), `ctrl` (`control`) and `fn`,
and are the `Modifier` variants `Command`, `Shift`, `Option`, `Control` and `Function`.
Constants name the keys that are not characters: `KEY_RETURN`, `KEY_TAB`, `KEY_SPACE`,
`KEY_DELETE`, `KEY_ESCAPE`, `KEY_FORWARD_DELETE`, `KEY_HOME`, `KEY_END`, `KEY_PAGE_UP`,
`KEY_PAGE_DOWN`, `KEY_LEFT`, `KEY_RIGHT`, `KEY_UP`, `KEY_DOWN`, `KEY_EQUALS`.

Key codes are positions on the keyboard, named as on a US keyboard: `press("cmd+z")` presses
the key where Z is on that layout, whatever the person's layout puts there, which is what
shortcuts usually mean. `type_text` sends the characters themselves, 20 to an event, so it
types the same on any layout; a few apps, such as games, read the keys rather than the
characters, and need `key` instead.

## Testing

`compiler/tests/programs/std_input.uni` checks shortcut parsing and key names on every system.
`compiler/tests/objc/input_events.uni` runs on macOS: it clicks its own button twice and types
into its own field, and sees both. Without the permission the events are dropped, and the
program checks only what it can.
