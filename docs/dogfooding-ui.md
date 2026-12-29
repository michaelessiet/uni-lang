# Dogfooding `ui`: what an activity monitor taught, and what Vitre needs next

`examples/29_activity` is the first app written on `ui` for daily use rather than to show a
feature: a calm Activity Monitor for macOS that groups each app's helper processes under it,
with charts of the machine and a sparkline per app. It is about 1,150 lines of Uni over the new
`Image`, `Canvas`, `Chart` and `Sparkline` elements and the process functions in `apple`.

Vitre is the program `ui` exists for (decision 0013): about 108,000 lines of Rust on GPUI, to be
ported panel by panel. This document records what building the small app found, what was fixed
on the way (#24), and what is still to do before the
port, in order.

## What it found and fixed

| Problem | What it would have meant for Vitre | Fix |
|---|---|---|
| The async loop's wake pipe was watched in a run loop mode named by the string `"kCFRunLoopCommonModes"`, which CoreFoundation does not recognise (it compares the pointer), so the source never fired. A task that finished while the window waited for events was delivered only when the mouse moved. | Every streamed reply from the sidecar would have appeared only while the pointer moved. The bug dated from the first AppKit window. | `apple.watch_fd` adds the source to `NSDefaultRunLoopMode`. `tests/objc/wake.uni` hangs without it. |
| A translucent `Path` took a layer the size of the window and a GPU pass, so its overlaps would not show. With a sparkline per row that was about 25 passes and 31 MB per frame. | Any translucent vector shape in a list costs a pass per item. | `Fill`, a scene command for triangles that do not overlap, drawn translucent as they are. Chart areas use it; chart lines use bevel joins (about half the triangles). |
| Layer and blur textures were never freed. | Memory grows to the largest blur or layer ever drawn and stays there. | The Metal renderer lets them go when no frame has used them for a second. |
| `Frame.path` copied every path to scale it to pixels, every frame. | Per-frame garbage proportional to the vector content. | Vertices are scaled as they are staged. |

The three renderer changes took the app from 315 MB constant to 95 MB between frames in a test
build, and 48 MB in a release build.

## What it found that is still open

### The Metal driver holds about 180 MB after every frame

Any in-process Metal submission dirties about 180 MB of driver memory ("Owned physical footprint
(unmapped) (graphics)" in `footprint`), released about a second after the GPU goes idle. A bare
Objective-C Metal program shows the same. An app that draws once every 2 seconds therefore
alternates between its baseline and baseline + 180 MB; an app that draws continuously stays at
the high figure.

For Vitre this matters more than anything else on this list: its animated orbs and any spinner
keep the GPU busy, so the window would hold the extra 180 MB for as long as one is on screen.

- Animate only while something is happening (a reply streaming, a tool running), and stop the
  orbs when the window is in the background or occluded. `ui` already stops frames when the
  window is occluded. Done: `Window(on_active:)` tells the program when the window stops
  being in front, taking the keys and seen, and when it is again (`Tester.set_active` in
  tests). `bench/ui/orb.uni` pulses an orb at 60 frames a second:

  | | footprint | of which graphics |
  |---|---|---|
  | In front, pulsing | 313 MB | 211 MB |
  | Behind another window, stopped by `on_active` | 135 MB | 35 MB |
  | Behind another window, pulsing on (`--always`) | 326 MB | 210 MB |
  | Put away (not drawn, either way) | 135 to 163 MB | 34 MB |

  The 176 MB come back about a second after the last frame.
- Measure memory by sampling `footprint <pid>` every second for ten seconds. A single reading
  falls on either phase and misleads. Done: `bench/ui/footprint.sh <program>` samples it each
  second while the program runs, with the program's standard error between the samples.
- Found on the way: an element is known by its place among its siblings, so an `Effect`
  after an `if` whose elements come and go moves when they do, and starts again. The orb's
  bench first had its driving effect after the orb's stream, and stopping the stream restarted
  it. Done: an effect is known by its `key` and
  where in the program it is written, whatever comes and goes before it.
- Later: a software path for static frames (the CPU rasteriser the headless tests already use)
  would avoid the driver pool for windows that change rarely. It is a measurement first, not a
  plan.

### Nothing tells you why a frame was drawn

Finding out whether the app drew between samples took a bisect by hand: turning off glass,
autofocus and the inset title bar one at a time and counting frames with a private selector.
Frames still come in bursts while the pointer moves over rows, and how much each costs (the
whole `view` and scene are rebuilt) has not been measured.

- `UNI_UI_STATS=1`: per second, frames drawn and why (animation, input, effect result, resize),
  view and layout time, scene size, and GPU passes. Done (`docs/std/ui.md`, "On macOS").
- Then measure the hover bursts on a long list, before Vitre's transcript view is ported.
  Done (`bench/ui/hover.uni`): the pointer moved down a list of 5,000 rows a point at a time,
  360 events at about 120 a second, drew a frame for every event, 360 for the 12 rows it
  crossed. Each was cheap (a build of 0.15 ms, painting 0.07 ms, drawing 0.4 ms, 141 commands,
  one GPU pass), but each was a Metal submission, which keeps the driver's 180 MB above held.
  A move now draws only when it changes what a frame shows (the element under the pointer, a
  drag, a menu's highlight, a tooltip): 12 frames for the same 360 events.

### Charts are pictures, not instruments

`Chart` and `Sparkline` have no axis labels, legend, hover readout or units, so the app puts
the current value beside each chart as text. Vitre's usage and cost panels will want all four.
Done for `Chart`: `y_labels`, `x_labels`, `legend` from each `Series`' `name`, a readout under
the pointer, and `format` for the values (`docs/std/ui.md`); the app's charts read out their
values in its units. `Sparkline` stays a picture.
Pictures load from PNG only, and `Icon` has only Lucide.

### Text

The default UI font had no `⌘`, `⇧`, `↑` or `↓`; they drew as boxes, and the app spells them out
or uses icons. Vitre shows shortcuts everywhere (its command palette lists them). CoreText fonts
(U7 slice 3) fall back to the system's, but only on macOS. The bundled font has those glyphs
now: `⌘ ⇧ ⌥ ⌃`, the four arrows and the other keys macOS menus show, taken from Noto Sans
Symbols, Symbols 2 and Math into both weights (about 1.7 KB each;
`tests/programs/ui_shortcut_keys.uni`).

### Effects that never end

Headless rendering (`UNI_UI_RENDER`, `UNI_UI_DUMP`) runs effects to completion, so an app whose
sampler effect never ends cannot be rendered that way. The tour uses `Tester` with
`finish_effect` and made-up samples instead, and rendering each step to PNG for review needed a
temporary copy of `main` marked `@blocking` (`save_png` blocks, E0702). Vitre's panels are the
same shape: a stream from the sidecar that does not end.

- Let headless rendering stop after the first result of each effect, or after N frames. Done:
  `UNI_UI_RESULTS=N` draws after N results, and `UNI_UI_WAIT_MS=T` after T milliseconds.
- Let a `Tester` save its frame to PNG without the caller being `@blocking`, or document the
  pattern. Documented: `t.render()?.png()?` does not block, and `main` writes the bytes.

### Process and system information

- macOS reports nothing about other users' processes without a privileged helper (337 of
  1,090 here), so they show with names only.
- The "responsible process" lookup that groups helpers under their app is not a public macOS
  interface. It works, but would not pass App Store review.

### The language

- A struct literal of a C struct with a lowercase name (`c.timeval {}`) did not parse, though
  SPEC.md section 14 says it should: `is_type_name` accepted only names that start with a
  capital letter, and a struct with no typedef was not found. The app used a raw buffer
  instead. Fixed in #26.

## Tooling

### Shipping an app

There is no `uni build --app` yet (U7 slice 5). Building `Activity.app` by hand took a release
build, a launcher script (the binary plays its tour unless given `--window`), an `Info.plist`, and
an ad-hoc signature. Two things went wrong that the command should prevent:

- macOS file names ignore case, so a binary `activity` and a launcher `Activity` in
  `Contents/MacOS` are one file, and the launcher overwrote the binary. The bundler should name
  the executable itself and refuse a clash.
- `uni build -o` failed if the directory did not exist. It creates it now (#26).

Slice 5 as planned covers the rest (identifier and version from `uni.toml`, icon, `--sign`,
`--dmg`, `--notarize`). Two additions: a way to pass default arguments to the executable (or a
`[app]` entry point in `uni.toml`), so no launcher script is needed, and an `.icns` built from a
PNG.

`uni build --app` does these now: the `[app]` table names the app and gives its `args`, built
into the executable for when it is opened with none, and its icon from a PNG. The executable
is named after the app, and anything else in `Contents/MacOS` is removed before it is written.
`examples/29_activity` has an `[app]` table. `--sign`, `--dmg` and `--notarize` followed.

### A stale `uni` gives confusing errors

The standard library is compiled into the `uni` binary. The `uni` on `PATH` had been installed
before `user_id`, `signal_process` and `NSRunningApplication` were added to `apple`, so
`uni check` reported them missing while the repository's own build passed.

- `uni --version` prints the commit, and `modified` when the compiler's files had changes
  (#26).
- Inside the repository, `uni` could warn when `compiler/std` is newer than the binary.

### Tests must not run on the developer's Mac

A full `cargo test --release` on a Mac opens real AppKit and Metal windows (`tests/objc`), many
at once. With Vitre running alongside, it made the screen flash and the Mac stop responding.
Tests now run in a Linux container with the packages of the CI's Linux job
(`docker/test.Dockerfile`):

```sh
docker/test.sh                    # everything
docker/test.sh --test examples    # any cargo test arguments
```

The repository is mounted read-only and copied inside, so nothing a test writes lands in the
working tree; a volume keeps the Linux build between runs, and `UNI_TEST_CPUS` (10 by default)
bounds the cores it takes.

What this found:

- `tests/objc` cannot run in a container; on Linux it checks only that each program says the
  Objective-C runtime is missing. Those tests should run on the macOS CI job or in a macOS VM,
  never by default on a laptop. `cargo test` on macOS now skips them unless `UNI_OBJC_TESTS=1`,
  which the CI's macOS job sets (#26).
- `cross_build_for_aarch64` fails on an arm64 host: there `aarch64-linux-gnu-gcc` is the native
  compiler, so nothing is cross-compiled. It assumed an x86_64 host, like GitHub's runners; it
  skips on an aarch64 Linux host now (#26).
- The lldb tests need ptrace, which a container refuses by default; `docker/test.sh` allows it
  (`--cap-add SYS_PTRACE --security-opt seccomp=unconfined`), and then all five pass.
- On an arm64 host, `ui_render.uni`'s kitchen sink differs from its golden PNG in 167 pixels by
  up to 3 levels, though its scene matches exactly: lavapipe rounds differently on arm64 than
  on the x86_64 machine the goldens were made on. On Apple Silicon the pixel tests need either
  an amd64 container (`--platform linux/amd64`, emulated and slow) or goldens per
  architecture. Instead `expect_png`'s tolerance is 3 now, so the same goldens pass on both.
- Some tests fail under load and pass alone (`args_and_log_in_a_program`, `terminal_output`,
  `process_waits_without_pidfds`, the lldb tests). They should be made deterministic or run
  serially; a test that is rerun until it passes stops being read.

## What carries over to Vitre's port

- **Do the work off the main thread and draw only when it lands.** The sampler runs on a worker
  thread; an `Effect` keyed by a round counter starts the next sample when the last is shown;
  nothing is drawn in between. Vitre's sidecar connection is the same pattern.
- **Test with made-up data through `Tester`.** The tour plays fixed samples through every state
  (loading, results, no results, an error, a refused quit) and its output is a golden file. Vitre's
  panels can do the same with recorded sidecar transcripts, in the headless tests that already
  run on Linux.
- **Design every state.** Loading as still skeleton rows (no frames spent), no results with a way
  out, errors in a banner with Try Again. These took longer than the happy path and are most of
  what makes the app feel finished.
- **Prefer `Fill` to a translucent `Path`** for anything repeated in a list.

## Next steps, in order

1. Done: `cargo test` on macOS skipping `tests/objc` unless asked, `cross_build_for_aarch64`
   skipping on arm64 hosts, lowercase C struct literals, `uni --version` with the commit, and
   `uni build -o` making its folder (#26); a tolerance of 3 for goldens across architectures.
2. Done: hover bursts measured on a long list with `UNI_UI_STATS=1`; a move draws only when
   it changes what a frame shows.
3. Done: `uni build --app` (slice 5) with the case and directory fixes above, default
   arguments and an icon; then `--sign`, `--dmg` and `--notarize`.
4. Done: glyphs for `⌘ ⇧ ⌥ ⌃ ↑ ↓` and the other shortcut keys in the bundled font.
5. Done: headless rendering that stops never-ending effects (`UNI_UI_RESULTS`,
   `UNI_UI_WAIT_MS`); `Tester` PNGs without `@blocking`, documented.
6. Done: chart axes, legends and readouts.
7. Done: `Window(on_active:)`, so an app stops its animations and lets the driver's 180 MB
   go while its window is in the background; `bench/ui/footprint.sh` to measure it.
