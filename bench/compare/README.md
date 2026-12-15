# The same list app in several UI frameworks

One small app, built the idiomatic way in each framework, launched over and over on one
machine, measured the same way: how long until the first frame is on screen, how much memory
the running app holds, and how many bytes you would ship.

**The app.** A window of 400x700 titled "List". A header bar reads "10,000 rows"; below it a
scrollable list of 10,000 rows, each about 52 px tall with a bold title "Row {i}", a gray
subtitle "Item number {i} of 10000" and a thin line under it. Each framework uses its own lazy
list where it has one:

| Entry | Sources | List | Build |
|---|---|---|---|
| `electron` | [electron/app/](electron/app/) | plain DOM, virtualized by hand (~40 lines of JS, rows reused) | `@electron/packager`, asar, unpacked app dir |
| `tauri` | [tauri/](tauri/) | the same HTML/CSS/JS as Electron | `tauri build --no-bundle` (release, LTO, stripped) |
| `flutter` | [flutter/lib/main.dart](flutter/lib/main.dart) | `ListView.builder` with `itemExtent: 52` | `flutter build linux --release` |
| `gtk` | [gtk/list.c](gtk/list.c) | `GtkListView` over a `GtkStringList` | `cc -O2`, stripped |

Results: [out/results.json](out/results.json), screenshots of each window in [out/](out/).

On macOS and the iOS Simulator, against SwiftUI, AppKit, UIKit and React Native as well:
[apple/README.md](apple/README.md) (`apple/run_apple.py`, results in `out/apple-results.json`).

## Setup and build

On Ubuntu 24.04 x86_64 with Rust (rustup) and node 20+ already installed:

```
bash bench/compare/setup.sh                   # apt packages, Flutter SDK into .sdk/, npm packages
python3 -I bench/compare/run.py --build       # build every entry, then measure
```

`setup.sh` is idempotent. The SDK, `node_modules/` and build outputs stay out of git
([.gitignore](.gitignore)). Each entry's build command is in [entries.json](entries.json); by
hand they are:

```
cd bench/compare/electron && npm ci && npm run build      # out/List-linux-x64/
cd bench/compare/tauri    && npm ci && npm run build      # src-tauri/target/release/list
cd bench/compare/flutter  && ../.sdk/flutter/bin/flutter build linux --release
cd bench/compare/gtk      && make
```

## Running

```
python3 -I bench/compare/run.py                       # all entries, 10 runs each
python3 -I bench/compare/run.py --only gtk,uni --runs 5
```

The harness starts one Xvfb (`:99`, 1280x1024x24, black background, no window manager) for
the whole run and launches every app with `LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 GTK_A11Y=none
GDK_BACKEND=x11` (and without `NODE_OPTIONS`). Each entry is launched once to warm up; then
the measured runs go round-robin (run 1 of every entry, then run 2, ...) so a busy moment of
the machine lands on all of them alike. It prints a table and writes `out/results.json`
(entries that were not run this time keep their earlier results).

### What is measured

- **launch_ms** (`first frame`): wall time from just before `exec` to reading the line
  `FIRST_FRAME` on the app's stdout. Each app prints it as soon as its first frame with the list
  has been presented, the way that framework can tell:
  - Electron and Tauri: on `load`, two nested `requestAnimationFrame` callbacks, then a message
    to the native side, which prints (Electron: IPC to the main process; Tauri: a command).
  - Flutter: `WidgetsBinding.instance.addPostFrameCallback` after `runApp`.
  - GTK: the window's frame clock `after-paint` signal, first time after the window is mapped.
- **visible_ms** (`on screen`): the same launches again, with the screen watched by
  [pixelwait.c](pixelwait.c), a small X client that polls the screen every few ms and reports
  when a mapped window of at least 300x600 shows a mostly white area with dark text in it. It
  does not trust the app's own report, so it checks that "first frame" means the same thing
  everywhere. It runs in a separate pass because the polling costs CPU.
- **rss_mb**: 1 s after `FIRST_FRAME`, the `VmRSS` of every process in the app's tree (all
  descendants, and anything else in its session) summed; median over the runs. Summing RSS
  counts pages shared between processes once per process, which inflates the multi-process
  apps (Electron, WebKit); **pss_mb** is the same sum with `Pss` from `smaps_rollup`, which
  splits shared pages, and is the fairer number for them. `processes` is the size of the tree.
- **size_mb**: bytes on disk of what you would ship (from `ship` in entries.json): Electron's
  packaged app directory, Tauri's release binary, Flutter's `bundle/`, the GTK binary.
- **system_libs_mb**: what the shipped files lean on from the system: the shared libraries the
  app's processes had mapped (first measured run, from `/proc/<pid>/maps`) that are outside
  what is shipped, minus the C/C++ runtimes and the GL driver stack (Mesa, LLVM, libdrm), which
  every app shares. `system_libs_largest` names the biggest: WebKitGTK and JavaScriptCore for
  Tauri, GTK 3 for Flutter and Electron, GTK 4 for GTK. All four also map the system's ICU
  data (31 MB, pulled in through GTK's dependencies), so this number is mostly "the GTK
  stack", which a Linux desktop has anyway, plus WebKit for Tauri.
- A screenshot of each window at the moment of the memory reading, first measured run, in
  `out/<name>.png`.

### Adding an entry (e.g. Uni)

Entries are data: add one to [entries.json](entries.json) (or pass `--config`). Paths are
relative to `dir`, itself relative to `bench/compare`.

```json
"uni": {
  "dir": "uni",
  "build": "uni build --release main.uni -o list",
  "cmd": ["./list"],
  "mode": "exit",
  "ship": ["list"],
  "version_cmd": "uni --version",
  "notes": "draws its first frame offscreen and exits"
}
```

`mode: "window"` is for apps that open a window, print `FIRST_FRAME` and keep running (the
harness kills them). `mode: "exit"` is for a program that draws its first frame and exits by
itself: launch_ms is then `exec` to exit, and rss_mb is the child's peak RSS (`ru_maxrss` from
`wait4`); there is no screenshot, PSS or on-screen check. `env` adds environment variables.

## Caveats

- **Software rendering.** There is no GPU: GL is Mesa's llvmpipe under Xvfb. Renderers that
  compile shaders at startup pay for it in LLVM on the CPU every launch, and the JIT and
  `libLLVM` show up in memory. GTK 4's GL renderer is hit hardest: the same GTK app with
  `GSK_RENDERER=cairo` started in about 110-230 ms and 100 MB RSS instead of about 255 ms and
  175 MB (one-off check, not in the results). Flutter (Impeller on OpenGL ES) has no software
  path and pays the same way. Chromium in Electron decides for itself how to composite without
  a GPU. On real hardware all of these numbers would be different, and not by the same factor.
- **Xvfb, no window manager, no compositor**: no decorations, no compositor delay, nothing
  else on the screen. Windows are not decorated, so they are exactly 400x700.
- **Warm starts.** Every app is launched once before it is measured, and the files it needs
  are in the page cache. Cold starts (after a reboot) are slower for all, and slowest for the
  ones that read the most (Electron, WebKit).
- **No D-Bus session bus, no accessibility bus** (`NO_AT_BRIDGE=1`, `GTK_A11Y=none`).
  Electron logs D-Bus errors and goes on. Electron also tries to reach Google's component
  updater (`redirector.gvt1.com`) in the background; the network here refuses it at once.
- **Root in a container.** Electron runs with `--no-sandbox` (Chromium refuses to start as
  root otherwise); WebKitGTK runs without its bubblewrap sandbox. A normal desktop launch has
  the sandboxes, which add a little time.
- **Tauri on WebKitGTK** without a GPU is the slowest to start. `WEBKIT_DISABLE_DMABUF_RENDERER=1`
  or `WEBKIT_DISABLE_COMPOSITING_MODE=1`, which many Tauri apps set on Linux, made it roughly
  15-20% faster in a one-off check; the results use the defaults.
- **Flutter's post-frame callback** runs when the frame is handed to the rasterizer, before
  the GTK window is shown, so its `FIRST_FRAME` can come earlier than the pixels do; compare
  `visible_ms`.
- **Fonts differ**: Chromium and WebKit and GTK use fontconfig's sans-serif, Flutter its own
  fallback, so text widths differ slightly between the screenshots.
- **Shared machine.** Times move with whatever else runs on the machine; the round-robin order
  spreads that over all the entries, and `machine.loadavg_before_after` in results.json says
  how busy it was. Look at the spread (`launch_ms`), not only the median.
- **An "exit" entry is not the same measurement** as a window entry: drawing offscreen and
  exiting needs no X connection, no window, no presentation, and its peak RSS is not a
  steady-state reading 1 s after the first frame. Compare it with care.

## The video

`video/reel.uni` is a Uni program that turns `video/data.txt` (the medians from `out/results.json`
and the screenshots) into 930 PNG frames, which ffmpeg joins into a 31-second clip:

    cd video
    ../../../compiler/target/release/uni build --release reel.uni -o reel
    mkdir -p frames && ./reel data.txt frames
    ffmpeg -framerate 30 -i frames/f%d.png -c:v libx264 -crf 18 -pix_fmt yuv420p reel.mp4

The data file's `platform|...` line is the heading of its section; `video/apple_data.py` writes
the macOS and iOS ones from `out/apple-results.json`, and [apple/README.md](apple/README.md#into-the-video)
joins the three sections into one video.
