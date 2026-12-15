# The same apps in several UI frameworks

Five small apps, built the idiomatic way in each framework (Uni, Electron, Tauri, Flutter,
GTK 4), launched over and over on one Linux machine and measured the same way, from outside
the app where that can be done. What is measured and how is fixed in [SPEC.md](SPEC.md) (one
spec for Linux, macOS and iOS); this file says how the Linux harness, [run.py](run.py), does it.

**One program per framework, five modes** (`BENCH_MODE`):

| Mode | What is on screen | Triggers (keys sent with XTest) |
|---|---|---|
| `list` | 400x700 window, header "10,000 rows", 10,000 rows of a bold title, a gray subtitle and a divider | `i` inserts 1,000 rows at the top, `t` restyles (colours), `o` opens the list from an empty screen (`BENCH_OPEN=1`) |
| `chat` | a WhatsApp-style chat of 10,000 generated messages: green sent / white received bubbles on a tinted background, wrapping text, a time and read ticks in each bubble, a header bar (avatar, name, "online") and an input bar | `s` scrolls from the bottom to the top at 24,000 px/s; `c` appends a message every 16 ms for 5 s, kept at the bottom |
| `balls` | `BENCH_BALLS` filled circles (8-24 px, random colours) bouncing, every ball moved every frame | - |
| `grid` | 1,000 cells (a coloured square and a label), 8 columns | `o` opens it, `t` recolours every cell, `i` inserts 100 cells at the start |
| `doc` | a generated 2.4 MB C file (`out/doc.c`) in the framework's usual text view | `o` opens it |

Messages and balls come from the same seeded generators in every app (an integer hash for
the messages, an LCG for the balls), so every framework draws the same content.

| Entry | Sources | Lists, grid | Balls drawn with | Document view |
|---|---|---|---|---|
| `uni` | [uni/main.uni](uni/main.uni) | `ListView` (lazy; the chat with `estimated_height` and `anchor: Bottom`); the grid a `ListView` of rows of 8 | one `Canvas`, a rounded rect (radius = r) per ball | `Editor` |
| `electron` | [web/src/](web/src/) (shared with Tauri), [electron/app/](electron/app/) | DOM virtualized by hand (rows reused; the chat measures its rows' heights); the grid is 1,000 eager `div`s in a CSS grid | one `<canvas>`, 2D context, `arc` + `fill` per ball | CodeMirror 6 (`basicSetup`) |
| `tauri` | [web/src/](web/src/), [tauri/src-tauri/](tauri/src-tauri/) | the same web code on WebKitGTK | the same | the same |
| `flutter` | [flutter/lib/main.dart](flutter/lib/main.dart) | `ListView.builder` (the chat `reverse: true`), `GridView.builder` | one `CustomPainter`, `drawCircle` per ball | `TextField(maxLines: null)` |
| `gtk` | [gtk/list.c](gtk/list.c) | `GtkListView` over a `GtkStringList`, `GtkGridView` | a `GtkDrawingArea`, cairo `arc` + `fill` per ball | `GtkTextView` |

Results: [out/results.json](out/results.json), screenshots of each window in [out/](out/),
clips in `out/clips/<name>-{scroll,chat,balls}.mp4` (not in git).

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
cd bench/compare/web      && npm ci && npm run build      # CodeMirror bundle, src/dist/cm.js
cd bench/compare/electron && npm ci && npm run build      # out/List-linux-x64/
cd bench/compare/tauri    && npm ci && npm run build      # src-tauri/target/release/list
cd bench/compare/flutter  && ../.sdk/flutter/bin/flutter build linux --release
cd bench/compare/gtk      && make
cd bench/compare/uni      && ../../../compiler/target/release/uni build --release main.uni -o list
```

## Running

```
python3 -I bench/compare/run.py                       # every entry and phase: 10 launches, 5 runs of each scenario
python3 -I bench/compare/run.py --quick               # 2 of everything, 1 ball search, 4 hot edits: to check that it works
python3 -I bench/compare/run.py --only gtk,uni --phases launch,scroll --runs 5
```

The full run takes about 70 minutes on 4 cores (the chat scrolls are about 20 of them, the
builds about 12, Tauri's clean build alone about 4); `--quick` about 25. `BENCH_PROFILE=1`
makes the Uni app print where each frame's time goes (build, paint, batch, then record,
submit and present with the swapchain, or GPU + read-back and the MIT-SHM put), e.g. `BENCH_MODE=balls BENCH_BALLS=16000 BENCH_PROFILE=1 uni/list`.

The harness starts one Xvfb (`:99`, 1280x1024x24, no window manager) and launches every app
with `LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 GTK_A11Y=none GDK_BACKEND=x11`. Each entry is
launched once to warm up; then every measurement goes round-robin over the entries (run 1 of
each, then run 2, ...), so a busy moment of the machine lands on all of them alike; launches
alternate forward and reverse order. Only one app runs at a time. Builds run last, after Xvfb
has stopped. It prints a table and writes `out/results.json`: fields are only ever added, and
an entry or phase not run this time keeps its earlier result.

### How a frame is counted

[framewatch.c](framewatch.c) is a small X client that sees what reaches the screen, whatever
the app thinks: it listens for XDamage on the root window, waits for a burst of damage to
settle (1.5 ms, 6 ms at most), grabs the window's pixels with `XShmGetImage` and hashes them;
a new hash is a new presented frame, timed at the burst's first damage. It also drives the
apps: XTest wheel clicks and key presses, with the window focused (and Shift pressed once
before a key measurement, so GTK's focus ring repaint is not taken for the answer).

From the frame times: **fps** = frames / duration; **frame_ms_p50/p95/p99** are the gaps
between new frames; **low_1pct_fps** = 1000 / p99; **over_16_7ms** counts gaps over 20 ms
(16.7 ms with 20% slack: Xvfb has no vsync, so the apps' frame clocks are not locked to one);
**dropped_vs_60hz** = duration / 16.67 ms - frames. A frame that shows nothing new (the same
pixels) is not counted, so an app at rest shows 0 fps, and so does one stuck at the end of a list.

**CPU%** is the utime+stime of the app's whole process tree over the measurement (100% = one
core), from `/proc/<pid>/stat`; the X server's own share is given apart (`xserver_cpu_pct`).

### What is measured

- **launch** (relaunch, warm caches): `first_frame_ms` is the app's own measure, from its
  process start (`/proc/self/stat` field 22, in 10 ms ticks, against `CLOCK_BOOTTIME`) to its
  first frame with the list presented, printed as `BENCH first_frame_ms=` / `FIRST_FRAME`:
  - Uni: once the first frame is drawn and presented by the Vulkan swapchain (or, with
    `BENCH_PRESENT=xshm`, after `XShmPutImage` + `XSync`);
  - Electron and Tauri: two nested `requestAnimationFrame` callbacks after the rows are in the DOM;
  - Flutter: a post-frame callback, then another frame scheduled and its post-frame callback;
  - GTK: the frame clock's `after-paint`, the first time after the window is mapped.
  `first_frame_fwd_rev_median_ms` is the median of the forward-order and reverse-order runs.
  `launch_ms` is the harness's clock from just before `exec` to reading that line;
  `visible_ms` the same launches with the screen watched by [pixelwait.c](pixelwait.c) (rows
  on screen), a check that "first frame" means the same thing everywhere. This is the
  reference's "10k list" number.
- **Memory**: PSS (`smaps_rollup`) summed over the app's process tree 1 s after the first frame
  (`pss_mb`; `rss_mb` too, which counts shared pages once per process and inflates the
  multi-process apps), and again right after the wheel scroll (`pss_after_scroll_mb`).
- **cold**: the same launch after `sync; echo 3 > /proc/sys/vm/drop_caches` before each run,
  where that is allowed (`machine.cold` in results.json says whether it was). Here the guest
  runs in a VM, so the host may still have the disk image cached: cold for the guest's page
  cache only. If the cache cannot be dropped, cold is not measured (never relabelled warm).
- **scroll**: the list, scrolled by the wheel from outside: framewatch sends 120 wheel clicks a
  second for 5 s (XTest button 5), and counts presented frames. Each toolkit scrolls its own
  distance per click (Uni 60 px), and each animates each click (GTK, Chromium, and Uni's
  host loop over about 100 ms, eased out): that is each toolkit's normal wheel behaviour, so
  the speed in px/s is not identical. A toolkit that jumps (Uni with `BENCH_WHEEL=jump`)
  presents a frame only when a click arrives, so its count is bounded by the clicks' timing:
  framewatch sends them between its screen grabs, and a frame period with none is a frame
  missed.
- **chat (a) scroll**: `s`, then the app scrolls itself from the bottom to the top of the
  10,000 messages at 24,000 px/s (each toolkit's own frame clock or ticker sets the offset);
  frames are counted until they stop for 1.5 s (the top), 90 s at most. **(b) replay**: `c`,
  a new message every 16 ms with the list kept at the bottom, 5 s.
- **balls**: the largest N that holds 60 fps: probes of 2 s each (after 1 s to settle, a fresh
  launch per N), doubling from 500 until one fails, then halving the gap down to 250 balls;
  a probe passes at 57 fps or more. `fps_at_16000` is always probed (the target), and every
  probe is kept (`probes`: N, fps, p99).
- **insert / restyle / list_open, grid_open / grid_restyle / grid_insert, doc_open**: a key
  sent with XTest; `on_screen_ms` is from the key press to the next new frame on screen
  (framewatch), `in_app_ms` the app's own time from its key handler to its frame presented
  (`BENCH insert_ms=` etc.).
- **clips**: 4 s of each app (`out/clips/<name>-scroll.mp4`, `-chat.mp4`, `-balls.mp4`, the
  balls at the N found), recorded with `ffmpeg -f x11grab` cropped to the window, 30 fps, H.264.
  Recording costs CPU, so clips are taken apart from every measurement. The hot phase films
  one more (untimed) Uni edit after its measured ones: `out/clips/uni-hot.mp4`.
- **build** (no app running, every core free): `clean_s` a clean release build (after the
  entry's `clean`), then `incremental_s` the same build after a one-line change to the visible
  subtitle, then once more with the change undone. Uni builds with `UNI_NO_CACHE=1` (its
  release build has no incremental mode), so its incremental number is a full release build.
- **hot** (hot reload): the app started in its dev mode; the harness rewrites one file so the
  list's subtitle changes and notes the time after write + fsync. Where the app prints
  `BENCH hot_frame_ns=` (realtime clock) at its first presented frame after the change (Uni,
  Electron), that is the measure; otherwise (Flutter) it is the first new frame on screen
  seen by framewatch (polling, so its few ms of latency are in the number). Both are kept
  (`app_runs_ms`, `runs_ms`; `measured_by` says which one `hot_reload_ms` is). Two warm-up
  edits, then 20 alternating edits; the median is `hot_reload_ms`.
  - Uni: `uni dev main.uni`, the changed functions compiled into a library and loaded at the
    app's next `dev.checkpoint()` (every frame). With `UNI_DEV_TIMINGS=1`, `uni dev` prints
    its phases (watch, load sources, check, generate C, compile, load), and the app the time
    from the swap to its new frame (`hot_swap_ms`, `hot_build_ms`, `hot_render_present_ms`);
    their medians are in `hot_reload.phases_median_ms`.
  - Flutter: `flutter run -d linux --debug` (JIT) and `r` written to its stdin after the save.
  - Electron: **full reload** (no bundler or dev server in this plain-HTML scaffold, so no
    HMR): in dev mode (`BENCH_DEV=1`) its main process watches `web/src` and reloads the page;
    the page's first frame after the reload (two `requestAnimationFrame`s) is the time.
  - Tauri: n/a (the release app embeds its files; `tauri dev` needs a dev server and a debug build).
  - GTK: n/a.
- **size_mb**, **system_libs_mb**: bytes on disk of what you would ship (`ship` in
  entries.json), and the system shared libraries the app mapped beyond those, minus the C/C++
  runtimes and the GL driver stack (WebKitGTK for Tauri, GTK 3 for Flutter and Electron, GTK 4
  for GTK).

### Adding an entry

Entries are data: add one to [entries.json](entries.json) (or pass `--config`). Paths are
relative to `dir`, itself relative to `bench/compare`. The app must take `BENCH_MODE`, print
`FIRST_FRAME` (and `BENCH name=value` lines) and answer the keys above; `clean`,
`build_release`, `edit` and `hot` (or `hot_note`) feed the build and hot phases.

## Caveats

- **Uni has no Linux window host yet.** Its `ui` lays out and renders on Vulkan (lavapipe
  here) and presents each frame in the bench's own Xlib window through Vulkan's swapchain
  (`VK_KHR_xlib_surface`; `App.window_surface`, `App.present`): two frames in flight, so the
  next frame is built and recorded while lavapipe draws the last, and Mesa's presenting copies
  it to the window (MIT-SHM). A frame that is measured (the first, a key's) is waited for until
  it is presented. `BENCH_PRESENT=xshm`, or a driver without a swapchain, takes the old path:
  the frame read back from the GPU into the window's MIT-SHM image as BGRX
  (`App.render_into`), then `XShmPutImage`, `XSync` ([uni/xshim.h](uni/xshim.h));
  `BENCH_PRESENT=mailbox` asks for mailbox mode. On lavapipe with 4 shared cores the two paths
  measure about the same (list and chat at 60 fps, balls within the noise): the read-back
  goes, but the swapchain adds a blit to BGRA on lavapipe and Mesa's own copy to the window,
  about 10-20% more CPU a frame, and the CPU work it overlaps (painting and batching) is a few
  milliseconds of a 16,000-ball frame's 35. The bench's own X11 loop keeps a 60 Hz cadence at most, renders only when something changed
  (wheel, key, animation), and shows each wheel click's 60 px over about 100 ms, eased out
  (`BENCH_WHEEL=jump` moves them at once).
- **The ball test under software rendering** mostly measures how fast each drawing
  path fills pixels on the CPU (lavapipe/llvmpipe for Uni, Flutter and GTK's GL renderer,
  Skia's CPU raster for Chromium, cairo for GTK's drawing area). With a GPU the order could change.
- **External timestamps** are X damage times seen by another process: a few ms of jitter, and
  the app's frame may reach the screen a little after it says it presented. In-app first-frame
  times have 10 ms resolution (the kernel's start time is in clock ticks).
- **In-app "presented" differs by toolkit.** The web apps wait for two nested
  `requestAnimationFrame`s, which can be up to a frame after the pixels are out (their
  `in_app_ms` is then above `on_screen_ms`); Flutter's post-frame callback comes before its
  raster thread has drawn (below). `on_screen_ms` is the same measure for all.
- **The web grid is eager** (1,000 DOM nodes, which is what a web app would do for 1,000
  cells); the other grids are lazy views, so they build only the visible cells.
- **Software rendering.** There is no GPU: GL is Mesa's llvmpipe under Xvfb. Renderers that
  compile shaders at startup pay for it in LLVM on the CPU every launch, and the JIT and
  `libLLVM` show up in memory. GTK 4's GL renderer is hit hardest: the same GTK app with
  `GSK_RENDERER=cairo` started in about 110-230 ms and 100 MB RSS instead of about 255 ms and
  175 MB (one-off check, not in the results). Flutter (Impeller on OpenGL ES) has no software
  path and pays the same way. Chromium in Electron decides for itself how to composite without
  a GPU. On real hardware all of these numbers would be different, and not by the same factor.
- **Xvfb, no window manager, no compositor**: no decorations, no compositor delay, nothing
  else on the screen. Windows are not decorated, so they are exactly 400x700.
- **Warm starts** in `launch`: every app is launched once before it is measured, and the
  files it needs are in the page cache. `cold` drops the guest's page cache (see above).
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
- **Builds**: Electron's clean build keeps `node_modules` (it is the packager copying the app);
  Tauri's rebuild after a one-line change is long because the web files are embedded in the
  binary and the release profile uses LTO. Uni's release build has no cache to reuse
  (`UNI_NO_CACHE=1`), so its rebuild is a clean build again.
- **Hot reload is not one thing**: Uni recompiles the changed functions to native code and
  swaps them in; Flutter's debug JIT reloads its kernel; Electron reloads the whole page.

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
