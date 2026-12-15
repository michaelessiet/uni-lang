# The benchmark's apps and measures (one spec for Linux, macOS and iOS)

Every toolkit gets the same apps, built in release mode, and every number is measured the same
way for all of them on a platform. Each app takes its mode from an argument or environment
variable (`BENCH_MODE=list|chat|balls|grid|doc`), so one app per toolkit can serve all modes.

## In-app timing (required on Apple's systems; used on Linux where the screen can't be watched)

- **Process start** is the kernel's: `sysctl(KERN_PROC, KERN_PROC_PID)` → `kp_proc.p_starttime`
  on Apple's systems (works on iOS), `/proc/self/stat` field 22 on Linux. Not `main()`, not the
  harness's clock: so dyld/pre-main and the runtime's start are counted, and the launcher's
  overhead (`simctl launch`, `devicectl`, `open`) is not.
- **First frame** is when the first frame *showing the content* is presented: after
  `CATransaction` commit + `CADisplayLink` tick on UIKit/AppKit (or `presentedHandler` of the
  Metal drawable for Metal apps), `addPostFrameCallback` + first raster for Flutter,
  `requestAnimationFrame` twice after content for web views, the frame clock's after-paint for
  GTK. Each app prints one line: `BENCH first_frame_ms=<ms since process start>`.
- The harness also keeps its own external measure (screen watching) where it can, as a check.

Reference (One's reel), from its own repository: every iOS number on one 2018 iPad Pro
(`iPad8,1`); a native probe in every app; process creation (`p_starttime`) to the first frame
showing named content; pairs run in both orders ("fwd / rev") and the median of each order;
scrolling as display-link callback p95/p99 and CPU during scripted flings at ±24,000 pt/s.
We follow the same protocol so our numbers compare with theirs.

## Measures

1. **Cold start**: launch to first frame (in-app timing above) with the app's files out of the
   page cache: after a reboot on a device, or `purge` (macOS) / `drop_caches` (Linux) where
   permitted. If cold can't be had, say so; never relabel warm as cold.
2. **Relaunch**: the app killed and launched again at once (warm caches). Run order forward then
   reversed, alternating toolkits ("fwd / rev"), and report the median.
3. **10k list**, as the reference measured it: the launch (process start → first frame showing
   rows) of the list app with 10,000 rows, cold and relaunch. Also report, separately, opening a
   10,000-row list from an empty first screen: `BENCH list_open_ms=<trigger → first frame of the
   list presented>`.
4. **Memory**: physical footprint (Apple: `footprint` / `task_info(TASK_VM_INFO).phys_footprint`
   read in-app; Linux: PSS of the process tree) 1 s after the list is shown, and after scrolling.
5. **Scroll FPS (list)**: scripted flings (±24,000 pt/s, as the reference) or a fixed speed for 5 s (programmatic, the same
   speed in points/s for every toolkit; on iOS drive `setContentOffset`/the toolkit's scroll
   controller from a display-link-paced loop, or XCUITest swipes); count presented frames
   (CADisplayLink timestamps / Flutter FrameTiming / external damage counting on Linux).
   Report FPS, p50/p99 frame time, frames over 16.7 ms (and 8.3 ms on 120 Hz screens).
6. **WhatsApp-style chat, 10,000 messages**: green (sent, right) and white (received, left)
   bubbles on a tinted background, varied lengths that wrap, a timestamp and read ticks in each
   bubble's corner, a header bar (avatar, name, "online") and an input bar. Messages generated
   deterministically (seeded). (a) Scroll from bottom to top through all 10,000 at a fixed speed:
   FPS and frame times as in 5. (b) Replay: a new message appended every 16 ms with auto-scroll
   to the bottom for 5 s: FPS and frame times.
7. **Ball generator**: N filled circles of 8–24 pt in random colours bouncing in the window,
   every ball moved every frame. N grows by 500 every second (or a search with a settle period);
   report the largest N that holds 60 fps presented for 2 s (target: beat 16,000). Each toolkit
   uses its idiomatic fastest way (one Canvas/custom drawing view, or one view per ball where
   that is the toolkit's way: say which).
8. **Grid**: a grid of 1,000 cells (a coloured square + a label). Time to first frame of the
   grid (trigger → presented); **restyle**: change every cell's colour; **insert**: add 100 cells
   at the start. Each trigger → next presented frame.
9. **Open a 2.4 MB document**: a generated 2.4 MB source file opened in the toolkit's usual text
   view (UITextView/NSTextView, TextField/SelectableText in Flutter, CodeMirror 6 in web views,
   GtkTextView, Uni's `Editor`): trigger → first frame with the text.
10. **What you ship**: the app's size (the .app / binary and its own resources; system libraries
    not counted, said separately).
11. **Developer side**: clean release build time, incremental rebuild after a one-line change,
    and hot update time where the toolkit has one (Uni `uni dev`, Flutter hot reload, RN Fast
    Refresh): change saved → new frame shown.

## Clips (for the video)

3–5 s screen recordings of: the list scrolling, the chat scrolling, the ball generator at its
peak, for every toolkit; 30 fps, cropped to the window. macOS: `ffmpeg -f avfoundation` or
`screencapture -v`; iOS Simulator: `xcrun simctl io booted recordVideo`; device: QuickTime or
`xcrun devicectl` screen capture if available.

## Hot reload (dev mode)

Measures the time from saving a source file to the first presented frame that shows the change.

- The harness rewrites one file so that a visible label changes, and records the realtime clock after write+fsync.
- The app prints `BENCH hot_frame_ns=` at the first presented frame containing the change.
- Report the median of 20 alternating edits after 2 warm-ups, stored as `hot_reload_ms`.
- For Uni, also print a per-phase breakdown: watch → check → codegen/compile → layout → present.
- Frameworks without hot reload are marked n/a; a full-reload fallback is labelled "full reload".
- The video shows Uni's number if it is under 50 ms; it is reported either way.
