/* The benchmark's probe: the same code in every Apple app of bench/compare (SwiftUI, UIKit,
 * AppKit, React Native, Flutter's runners, Uni), so that every number is measured one way, as
 * One's reel measured its arms (bench/compare/apple/README.md, "The probe").
 *
 * It writes lines `BENCH <key>=<value>` to standard output (unbuffered, with write(2)), which
 * run_apple.py reads from `simctl launch --console-pty`, `devicectl ... --console` or the macOS
 * process's pipe:
 *
 *   BENCH first_frame_ms=231.4     the first frame showing the content, in ms since the
 *                                  kernel created the process (kp_proc.p_starttime)
 *   BENCH list_open_ms=48.2        a trigger to the first frame showing its result
 *   BENCH footprint_mb=21.5        task_info(TASK_VM_INFO).phys_footprint
 *   BENCH list_scroll_fps=119.8    frames during a scripted scroll, and their intervals
 *   BENCH done=1                   the mode's script is over
 *
 * A frame is "shown" at the first display-link tick after the Core Animation transaction that
 * holds it is committed (UIKit, AppKit, SwiftUI, React Native), or, in an app that draws with
 * Metal itself (Uni) once bench_metal_install() was called, when the drawable it was drawn into
 * is presented (MTLDrawable presentedTime).
 *
 * Everything is called on the main thread, except bench_now_ms, bench_line, bench_mark and
 * bench_footprint, which may be called from any thread.
 */
#ifndef BENCH_PROBE_H
#define BENCH_PROBE_H

#ifdef __cplusplus
extern "C" {
#endif

/* Milliseconds since the kernel created this process. */
double bench_now_ms(void);
/* The wall clock in nanoseconds since 1970 (as Python's time.time_ns()), for hot reload. */
double bench_wall_ns(void);

/* The mode: BENCH_MODE in the environment, else the argument after `--bench-mode`, else
 * "list". One of list, list_open, chat, chat_replay, balls, grid, doc, hot. */
const char *bench_mode(void);
/* A number from the environment, or `fallback`. */
double bench_env(const char *name, double fallback);

/* The width the app's content has, in points: the screen's on iOS (portrait), 400 on macOS. */
double bench_screen_width(void);

/* `BENCH <key>=<value>`. */
void bench_line(const char *key, double value);
void bench_text(const char *key, const char *value);
/* `BENCH <name>_ms=<ms since process start>`, once per name. */
void bench_mark(const char *name);
/* `BENCH <name>_mb=<physical footprint in MiB>`. */
void bench_footprint(const char *name);

/* `name` was triggered now (a tap, a timer): bench_shown(name) then reports the time from here. */
void bench_trigger(const char *name);
/* The change `name` made is in this turn of the run loop: at the first frame that shows it,
 * `BENCH <name>_ms=` the time since its trigger, or since the process started when it had none
 * (first_frame). */
void bench_shown(const char *name);
/* Hot reload: called with the label each time the view is built. When it differs from the one
 * before, the frame that shows it writes `BENCH hot_frame_ns=<wall clock ns>`, and the build
 * itself `BENCH hot_build_ns=`. */
void bench_hot_label(const char *label);

/* Frame meter: the intervals between frames from begin to end, as `BENCH <name>_fps=`,
 * `_p50_ms`, `_p95_ms`, `_p99_ms`, `_max_ms`, `_over8`, `_over16` (intervals longer than 8.3 and
 * 16.7 ms), `_frames`, `_seconds`, `_cpu_pct` (the process's CPU time over the time, in % of one
 * core), `_hz` (the screen's refresh) and `_method` (displaylink or presented). */
void bench_meter_begin(const char *name);
void bench_meter_end(const char *name);

/* Metal apps (Uni): frames are known by their drawables' presentation. Call before the first
 * frame is drawn. */
void bench_metal_install(void);

/* The app's side of the scripts below: the probe calls `action` on the main thread with what
 * to do ("open", "grid", "restyle", "insert", "doc_prepare", "doc", "append", "balls" with the
 * count in `arg`, "bottom"). An app that cannot be called (Uni) asks instead, each frame or
 * so: bench_poll_action returns the action's name or NULL, and its argument in *arg; the
 * trigger is taken when it is handed over. */
typedef void (*bench_action_fn)(const char *action, int arg);
void bench_set_action(bench_action_fn action);
const char *bench_poll_action(int *arg);
/* bench_poll_action as a number: 0 none, 1 open, 2 grid, 3 restyle, 4 insert, 5 doc_prepare,
 * 6 doc, 7 append, 8 balls. */
int bench_poll_code(int *arg);

/* The content of the mode's first screen is in this turn of the run loop: its first frame is
 * measured, then the mode's script runs, the same in every app (run_apple.py and README.md):
 *
 *   list         footprint 1 s after, then the scripted flings (list_scroll), footprint again
 *   list_open    an empty screen; 1 s later "open" (list_open_ms), footprint 1 s after
 *   chat         footprint 1 s after, then a scroll toward the top at a fixed speed
 *                (chat_scroll), footprint again
 *   chat_replay  1 s after, "append" every 16 ms for 5 s (chat_replay meter), footprint
 *   grid         an empty screen; "grid" (grid_first_ms), "restyle" (restyle_ms), "insert"
 *                (insert_ms), one second apart; footprint
 *   doc          an empty screen; "doc_prepare" (the text is made, not timed), then "doc"
 *                (doc_open_ms); footprint
 *   balls        "balls" with N = BENCH_BALLS_START (500), then N + BENCH_BALLS_STEP (500) each
 *                time two 1-second windows in a row hold 57 fps or more; it stops when four
 *                windows at one N do not (BENCH balls_max_n=, the last N that held)
 *   hot          nothing more: the harness edits the source and waits for hot_frame_ns
 *
 * The scrolls are driven here, natively, on the largest scroll view in the key window
 * (UIScrollView, NSScrollView), from a display link, unless BENCH_OWN_SCROLL is set:
 *   list   BENCH_FLINGS (4) flings, 1.5 s apart, down then up, each starting at BENCH_FLING_V
 *          (24000) pt/s and slowing as iOS's do (e^-t/325ms), as Uni's own flings
 *          (UNI_UI_BENCH_SCROLL=fling:24000:4, which run_apple.py gives Uni);
 *   chat   toward the top at BENCH_CHAT_SPEED (20000) pt/s for BENCH_CHAT_SECONDS (20) s, or
 *          until the top (UNI_UI_BENCH_SCROLL=speed:-20000:20).
 * Uni scrolls itself from those variables; the probe meters the same time span. */
void bench_ready(void);

/* For apps whose script runs in their own language (React Native's JavaScript, Flutter's Dart),
 * through a log line or a platform channel: one command a line, words separated by spaces:
 *   ready                    bench_shown("first_frame") alone, no script
 *   trigger NAME             bench_trigger
 *   shown NAME               bench_shown
 *   footprint NAME           bench_footprint
 *   meter_begin NAME | meter_end NAME
 *   meter_begin_external NAME             a span whose frames the app times itself
 *   meter_stop_external                   the span is over (its CPU time and length)
 *   meter_end_external NAME METHOD T...   ... and its frames' times, in seconds: the stats
 *   scroll list|chat         the native scroll of the mode, then footprint_scrolled and done
 *   line KEY VALUE           bench_text
 *   hot LABEL...             bench_hot_label
 *   done                     bench_done */
void bench_command(const char *line);

/* `BENCH done=1`. */
void bench_done(void);

#ifdef __cplusplus
}
#endif

#endif
