// The benchmark's probe (bench_probe.h says what it does). Objective-C, compiled into every
// Apple app of bench/compare: by SwiftPM and Xcode (with ARC) and by `uni build` (without), so
// it is written for both: objects it keeps are held by static variables and CFRetain, never
// released.
#include "bench_probe.h"

#import <Foundation/Foundation.h>
#import <QuartzCore/QuartzCore.h>
#import <Metal/Metal.h>
#include <TargetConditionals.h>
#if TARGET_OS_IPHONE
#import <UIKit/UIKit.h>
#else
#import <AppKit/AppKit.h>
#endif
#include <mach/mach.h>
#include <math.h>
#include <objc/runtime.h>
#include <os/lock.h>
#include <os/log.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/sysctl.h>
#include <sys/time.h>
#include <unistd.h>

#define BENCH_EXPORT __attribute__((used, visibility("default")))

// ---- Clocks ------------------------------------------------------------------------------

static double start_wall_s = -1;

/// The process's creation, in seconds of the wall clock: the kernel's p_starttime.
static double start_wall(void) {
    if (start_wall_s < 0) {
        struct kinfo_proc info;
        size_t size = sizeof info;
        int mib[4] = {CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()};
        memset(&info, 0, sizeof info);
        if (sysctl(mib, 4, &info, &size, NULL, 0) == 0 && size > 0) {
            start_wall_s = (double)info.kp_proc.p_starttime.tv_sec + info.kp_proc.p_starttime.tv_usec / 1e6;
        } else {
            struct timeval now;
            gettimeofday(&now, NULL);
            start_wall_s = (double)now.tv_sec + now.tv_usec / 1e6;
        }
    }
    return start_wall_s;
}

static double wall_now(void) {
    struct timeval now;
    gettimeofday(&now, NULL);
    return (double)now.tv_sec + now.tv_usec / 1e6;
}

/// A time of Core Animation's clock (CACurrentMediaTime, display-link timestamps, presented
/// times) on the wall clock.
static double media_to_wall(double media) {
    return wall_now() - (CACurrentMediaTime() - media);
}

BENCH_EXPORT double bench_now_ms(void) {
    return (wall_now() - start_wall()) * 1000.0;
}

BENCH_EXPORT double bench_wall_ns(void) {
    return wall_now() * 1e9;
}

// The clock is read once at load, so that the first call costs nothing.
__attribute__((constructor)) static void bench_load(void) {
    (void)start_wall();
}

// ---- Output ------------------------------------------------------------------------------

// Standard output, and the unified log (subsystem dev.uni.bench), for when the app was started
// by a tool that keeps its standard output (flutter run, Xcode, Metro): run_apple.py then reads
// `log stream --predicate 'subsystem == "dev.uni.bench"'`.
static void out(const char *text) {
    static os_log_t log;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        log = os_log_create("dev.uni.bench", "bench");
    });
    os_log(log, "%{public}s", text);
    size_t n = strlen(text), done = 0;
    while (done < n) {
        ssize_t w = write(STDOUT_FILENO, text + done, n - done);
        if (w <= 0) {
            break;
        }
        done += (size_t)w;
    }
}

BENCH_EXPORT void bench_text(const char *key, const char *value) {
    char buf[512];
    snprintf(buf, sizeof buf, "BENCH %s=%s\n", key, value);
    out(buf);
}

BENCH_EXPORT void bench_line(const char *key, double value) {
    char v[64];
    if (value == floor(value) && fabs(value) < 1e15) {
        snprintf(v, sizeof v, "%.0f", value);
    } else {
        snprintf(v, sizeof v, "%.2f", value);
    }
    bench_text(key, v);
}

static void line2(const char *name, const char *suffix, double value) {
    char key[160];
    snprintf(key, sizeof key, "%s%s", name, suffix);
    bench_line(key, value);
}

static char marked[32][64];
static int nmarked = 0;
static os_unfair_lock mark_lock = OS_UNFAIR_LOCK_INIT;

static void mark_at(const char *name, double ms) {
    os_unfair_lock_lock(&mark_lock);
    for (int i = 0; i < nmarked; i++) {
        if (strcmp(marked[i], name) == 0) {
            os_unfair_lock_unlock(&mark_lock);
            return;
        }
    }
    if (nmarked < 32) {
        strlcpy(marked[nmarked++], name, sizeof marked[0]);
    }
    os_unfair_lock_unlock(&mark_lock);
    line2(name, "_ms", ms);
}

BENCH_EXPORT void bench_mark(const char *name) {
    mark_at(name, bench_now_ms());
}

BENCH_EXPORT void bench_footprint(const char *name) {
    task_vm_info_data_t info;
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &count) != KERN_SUCCESS) {
        return;
    }
    line2(name, "_mb", info.phys_footprint / 1048576.0);
}

BENCH_EXPORT void bench_done(void) {
    bench_line("done", 1);
}

// ---- Settings ----------------------------------------------------------------------------

BENCH_EXPORT const char *bench_mode(void) {
    static char mode[32] = "";
    if (mode[0]) {
        return mode;
    }
    const char *m = getenv("BENCH_MODE");
    if (!m || !*m) {
        NSArray *args = [[NSProcessInfo processInfo] arguments];
        for (NSUInteger i = 0; i + 1 < args.count; i++) {
            if ([args[i] isEqualToString:@"--bench-mode"]) {
                m = [args[i + 1] UTF8String];
            }
        }
    }
    strlcpy(mode, m && *m ? m : "list", sizeof mode);
    return mode;
}

BENCH_EXPORT double bench_env(const char *name, double fallback) {
    const char *v = getenv(name);
    if (!v || !*v) {
        return fallback;
    }
    char *end = NULL;
    double d = strtod(v, &end);
    return end && end != v ? d : fallback;
}

static double cpu_seconds(void) {
    struct rusage r;
    getrusage(RUSAGE_SELF, &r);
    return r.ru_utime.tv_sec + r.ru_utime.tv_usec / 1e6 + r.ru_stime.tv_sec + r.ru_stime.tv_usec / 1e6;
}

// ---- Display links -----------------------------------------------------------------------

typedef void (*tick_fn)(double timestamp, void *data);

/// A display link's target: calls `fn` at each tick until it returns, or stops itself.
@interface BenchTicker : NSObject {
@public
    tick_fn fn;
    void *data;
    CADisplayLink *link;
}
- (void)tick:(CADisplayLink *)link;
@end

@implementation BenchTicker
- (void)tick:(CADisplayLink *)l {
    if (fn) {
        fn(l.timestamp, data);
    }
}
@end

/// A display link calling `fn` at each refresh of the main screen, on the main run loop.
static BenchTicker *ticker(tick_fn fn, void *data) {
    BenchTicker *t = [[BenchTicker alloc] init];
    CFRetain((__bridge CFTypeRef)t);
    t->fn = fn;
    t->data = data;
    CADisplayLink *link = nil;
#if TARGET_OS_IPHONE
    link = [CADisplayLink displayLinkWithTarget:t selector:@selector(tick:)];
    if (@available(iOS 15.0, *)) {
        link.preferredFrameRateRange = CAFrameRateRangeMake(60, 120, 120);
    }
#else
    if (@available(macOS 14.0, *)) {
        NSScreen *screen = [NSScreen mainScreen];
        link = [screen displayLinkWithTarget:t selector:@selector(tick:)];
    }
#endif
    if (!link) {
        return t;
    }
    CFRetain((__bridge CFTypeRef)link);
    t->link = link;
    [link addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
    return t;
}

static void stop_ticker(BenchTicker *t) {
    t->fn = NULL;
    [t->link invalidate];
}

static double screen_hz(void) {
#if TARGET_OS_IPHONE
    return (double)[UIScreen mainScreen].maximumFramesPerSecond;
#else
    if (@available(macOS 12.0, *)) {
        return (double)[NSScreen mainScreen].maximumFramesPerSecond;
    }
    return 60;
#endif
}

BENCH_EXPORT double bench_screen_width(void) {
#if TARGET_OS_IPHONE
    return [UIScreen mainScreen].bounds.size.width;
#else
    return 400;  // the apps' windows are 400 points wide on macOS
#endif
}

// ---- Metal: presented drawables ----------------------------------------------------------

static bool metal_on = false;
static os_unfair_lock metal_lock = OS_UNFAIR_LOCK_INIT;
// Names waiting for the next drawable, with their trigger times (media clock; 0 for none).
static char metal_pending[8][64];
static double metal_pending_at[8];
static int metal_npending = 0;
// Presented times, while a meter runs.
static double *metal_times = NULL;
static int metal_ntimes = 0, metal_cap = 0;
static bool metal_metering = false;
static double metal_hot_wall_ns = 0;
static bool metal_hot_pending = false;

static void shown_at(const char *name, double trigger, double media);

static id (*original_next)(id, SEL) = NULL;

/// -[CAMetalLayer nextDrawable], with a presented handler on each drawable.
static id bench_next_drawable(id self, SEL cmd) {
    id drawable = original_next(self, cmd);
    if (!drawable) {
        return drawable;
    }
    char names[8][64];
    double at[8];
    int n;
    bool hot;
    os_unfair_lock_lock(&metal_lock);
    n = metal_npending;
    for (int i = 0; i < n; i++) {
        strlcpy(names[i], metal_pending[i], sizeof names[i]);
        at[i] = metal_pending_at[i];
    }
    metal_npending = 0;
    hot = metal_hot_pending;
    metal_hot_pending = false;
    os_unfair_lock_unlock(&metal_lock);
    [(id<MTLDrawable>)drawable addPresentedHandler:^(id<MTLDrawable> d) {
        CFTimeInterval t = d.presentedTime;
        if (t <= 0) {
            t = CACurrentMediaTime();  // not presented: dropped
        }
        for (int i = 0; i < n; i++) {
            shown_at(names[i], at[i], t);
        }
        if (hot) {
            char v[64];
            snprintf(v, sizeof v, "%.0f", media_to_wall(t) * 1e9);
            bench_text("hot_frame_ns", v);
        }
        os_unfair_lock_lock(&metal_lock);
        if (metal_metering && d.presentedTime > 0) {
            if (metal_ntimes == metal_cap) {
                metal_cap = metal_cap ? metal_cap * 2 : 4096;
                metal_times = realloc(metal_times, sizeof(double) * (size_t)metal_cap);
            }
            metal_times[metal_ntimes++] = d.presentedTime;
        }
        os_unfair_lock_unlock(&metal_lock);
    }];
    return drawable;
}

BENCH_EXPORT void bench_metal_install(void) {
    if (metal_on) {
        return;
    }
    Method m = class_getInstanceMethod([CAMetalLayer class], @selector(nextDrawable));
    if (!m) {
        return;
    }
    original_next = (id (*)(id, SEL))method_setImplementation(m, (IMP)bench_next_drawable);
    metal_on = true;
}

// ---- Shown frames ------------------------------------------------------------------------

static char trig_names[32][64];
static double trig_at[32];
static int ntrig = 0;

/// When `name` was triggered (media clock), or 0.
static double trigger_of(const char *name) {
    for (int i = 0; i < ntrig; i++) {
        if (strcmp(trig_names[i], name) == 0) {
            return trig_at[i];
        }
    }
    return 0;
}

BENCH_EXPORT void bench_trigger(const char *name) {
    double now = CACurrentMediaTime();
    for (int i = 0; i < ntrig; i++) {
        if (strcmp(trig_names[i], name) == 0) {
            trig_at[i] = now;
            return;
        }
    }
    if (ntrig < 32) {
        strlcpy(trig_names[ntrig], name, sizeof trig_names[0]);
        trig_at[ntrig++] = now;
    }
}

static bool script_waits = false;
static void start_script(void);

/// `name` shown at `media`: since its trigger, or since the process started.
static void shown_at(const char *name, double trigger, double media) {
    if (trigger > 0) {
        line2(name, "_ms", (media - trigger) * 1000.0);
    } else {
        mark_at(name, (media_to_wall(media) - start_wall()) * 1000.0);
    }
    if (script_waits && strcmp(name, "first_frame") == 0) {
        script_waits = false;
        dispatch_async(dispatch_get_main_queue(), ^{
            start_script();
        });
    }
}

typedef struct {
    char name[64];
    double trigger;
    bool hot;
    BenchTicker *ticker;
} Pending;

static void pending_tick(double timestamp, void *data) {
    Pending *p = data;
    stop_ticker(p->ticker);
    // The tick's timestamp is the refresh the committed frame is shown at, or the one before:
    // the later of it and now.
    double t = fmax(timestamp, CACurrentMediaTime());
    if (p->name[0]) {
        shown_at(p->name, p->trigger, t);
    }
    if (p->hot) {
        char v[64];
        snprintf(v, sizeof v, "%.0f", media_to_wall(t) * 1e9);
        bench_text("hot_frame_ns", v);
    }
    free(p);
}

/// After this turn's Core Animation commit (its observer runs before ours), the next refresh.
static void after_commit(Pending *p) {
    CFRunLoopObserverRef o = CFRunLoopObserverCreateWithHandler(
        kCFAllocatorDefault, kCFRunLoopBeforeWaiting | kCFRunLoopExit, false, INT_MAX,
        ^(CFRunLoopObserverRef observer, CFRunLoopActivity activity) {
            (void)activity;
            p->ticker = ticker(pending_tick, p);
            if (!p->ticker->link) {
                pending_tick(CACurrentMediaTime(), p);
            }
        });
    CFRunLoopAddObserver(CFRunLoopGetMain(), o, kCFRunLoopCommonModes);
    CFRelease(o);
}

static void shown(const char *name, bool hot) {
    double trigger = name ? trigger_of(name) : 0;
    if (metal_on) {
        os_unfair_lock_lock(&metal_lock);
        if (name && metal_npending < 8) {
            strlcpy(metal_pending[metal_npending], name, sizeof metal_pending[0]);
            metal_pending_at[metal_npending++] = trigger;
        }
        if (hot) {
            metal_hot_pending = true;
        }
        os_unfair_lock_unlock(&metal_lock);
        return;
    }
    Pending *p = calloc(1, sizeof(Pending));
    if (name) {
        strlcpy(p->name, name, sizeof p->name);
    }
    p->trigger = trigger;
    p->hot = hot;
    after_commit(p);
}

BENCH_EXPORT void bench_shown(const char *name) {
    shown(name, false);
}

static char hot_last[256] = "";
static bool hot_seen = false;

BENCH_EXPORT void bench_hot_label(const char *label) {
    if (!hot_seen) {
        hot_seen = true;
        strlcpy(hot_last, label, sizeof hot_last);
        return;
    }
    if (strcmp(hot_last, label) == 0) {
        return;
    }
    strlcpy(hot_last, label, sizeof hot_last);
    char v[64];
    snprintf(v, sizeof v, "%.0f", bench_wall_ns());
    bench_text("hot_build_ns", v);
    shown(NULL, true);
}

// ---- Frame meter -------------------------------------------------------------------------

typedef struct {
    double *times;
    int n, cap;
    double cpu0, wall0;
    BenchTicker *ticker;
    bool presented;
} Meter;

static Meter meter;

static void meter_tick(double timestamp, void *data) {
    (void)data;
    if (meter.n == meter.cap) {
        meter.cap = meter.cap ? meter.cap * 2 : 4096;
        meter.times = realloc(meter.times, sizeof(double) * (size_t)meter.cap);
    }
    meter.times[meter.n++] = timestamp;
}

static int cmp_double(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return x < y ? -1 : x > y;
}

BENCH_EXPORT void bench_meter_begin(const char *name) {
    (void)name;
    meter.n = 0;
    meter.cpu0 = cpu_seconds();
    meter.wall0 = CACurrentMediaTime();
    meter.presented = metal_on;
    if (metal_on) {
        os_unfair_lock_lock(&metal_lock);
        metal_ntimes = 0;
        metal_metering = true;
        os_unfair_lock_unlock(&metal_lock);
    } else {
        meter.ticker = ticker(meter_tick, NULL);
    }
}

/// The stats of frame times `t` (n of them, sorted in place), over `seconds`.
static void meter_report(const char *name, double *t, int n, double seconds, double cpu, const char *method) {
    int k = n > 1 ? n - 1 : 0;
    double *d = calloc((size_t)(k ? k : 1), sizeof(double));
    int over8 = 0, over16 = 0;
    for (int i = 0; i < k; i++) {
        d[i] = (t[i + 1] - t[i]) * 1000.0;
        over8 += d[i] > 8.4;
        over16 += d[i] > 16.8;
    }
    qsort(d, (size_t)k, sizeof(double), cmp_double);
    double span = n > 1 ? t[n - 1] - t[0] : 0;
    line2(name, "_fps", span > 0 ? k / span : 0);
    line2(name, "_frames", n);
    line2(name, "_seconds", seconds);
    line2(name, "_p50_ms", k ? d[k / 2] : 0);
    line2(name, "_p95_ms", k ? d[(int)(k * 0.95)] : 0);
    line2(name, "_p99_ms", k ? d[(int)(k * 0.99)] : 0);
    line2(name, "_max_ms", k ? d[k - 1] : 0);
    line2(name, "_over8", over8);
    line2(name, "_over16", over16);
    line2(name, "_cpu_pct", seconds > 0 ? cpu / seconds * 100.0 : 0);
    line2(name, "_hz", screen_hz());
    char key[160];
    snprintf(key, sizeof key, "%s_method", name);
    bench_text(key, method);
    free(d);
}

BENCH_EXPORT void bench_meter_end(const char *name) {
    double seconds = CACurrentMediaTime() - meter.wall0;
    double cpu = cpu_seconds() - meter.cpu0;
    if (meter.presented) {
        os_unfair_lock_lock(&metal_lock);
        metal_metering = false;
        int n = metal_ntimes;
        double *t = malloc(sizeof(double) * (size_t)(n ? n : 1));
        if (n) {
            memcpy(t, metal_times, sizeof(double) * (size_t)n);
        }
        os_unfair_lock_unlock(&metal_lock);
        qsort(t, (size_t)n, sizeof(double), cmp_double);
        meter_report(name, t, n, seconds, cpu, "presented");
        free(t);
        return;
    }
    if (meter.ticker) {
        stop_ticker(meter.ticker);
        meter.ticker = nil;
    }
    meter_report(name, meter.times, meter.n, seconds, cpu, "displaylink");
}

/// Frames in the meter so far (for the balls' windows), from `since` (media clock).
static int meter_frames_since(double since) {
    int count = 0;
    if (meter.presented) {
        os_unfair_lock_lock(&metal_lock);
        for (int i = 0; i < metal_ntimes; i++) {
            count += metal_times[i] >= since;
        }
        os_unfair_lock_unlock(&metal_lock);
        return count;
    }
    for (int i = meter.n - 1; i >= 0 && meter.times[i] >= since; i--) {
        count++;
    }
    return count;
}

// ---- Actions -----------------------------------------------------------------------------

static bench_action_fn action_fn = NULL;
static char polled[8][32];
static int polled_arg[8];
static int npolled = 0;
static char poll_out[32];

BENCH_EXPORT void bench_set_action(bench_action_fn action) {
    action_fn = action;
}

/// Hands `name` to the app: called now, or kept until it asks. A trigger named `trigger` is
/// taken when the app gets it.
static void act(const char *name, int arg, const char *trigger) {
    if (action_fn) {
        if (trigger) {
            bench_trigger(trigger);
        }
        action_fn(name, arg);
        if (trigger) {
            bench_shown(trigger);
        }
        return;
    }
    if (npolled < 8) {
        // The trigger's name rides with the action: "name/trigger".
        snprintf(polled[npolled], sizeof polled[0], "%s/%s", name, trigger ? trigger : "");
        polled_arg[npolled++] = arg;
    }
}

static char poll_trigger[32] = "";

BENCH_EXPORT const char *bench_poll_action(int *arg) {
    // The previous action's frame: the app has made its change by now.
    if (poll_trigger[0]) {
        bench_shown(poll_trigger);
        poll_trigger[0] = 0;
    }
    if (npolled == 0) {
        return NULL;
    }
    char *slash = strchr(polled[0], '/');
    *slash = 0;
    strlcpy(poll_out, polled[0], sizeof poll_out);
    strlcpy(poll_trigger, slash + 1, sizeof poll_trigger);
    if (arg) {
        *arg = polled_arg[0];
    }
    npolled--;
    memmove(polled[0], polled[1], sizeof polled[0] * (size_t)npolled);
    memmove(&polled_arg[0], &polled_arg[1], sizeof polled_arg[0] * (size_t)npolled);
    if (poll_trigger[0]) {
        bench_trigger(poll_trigger);
        // A Metal app draws the change in its next drawable: armed now, before it can draw.
        if (metal_on) {
            bench_shown(poll_trigger);
            poll_trigger[0] = 0;
        }
    }
    return poll_out;
}

BENCH_EXPORT int bench_poll_code(int *arg) {
    static const char *names[] = {"", "open", "grid", "restyle", "insert", "doc_prepare", "doc", "append", "balls"};
    const char *a = bench_poll_action(arg);
    if (!a) {
        return 0;
    }
    for (int i = 1; i < 9; i++) {
        if (strcmp(a, names[i]) == 0) {
            return i;
        }
    }
    return 0;
}

static void after(double seconds, void (^block)(void)) {
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)), dispatch_get_main_queue(), block);
}

// ---- The native scroll driver ------------------------------------------------------------

#if TARGET_OS_IPHONE
typedef UIScrollView ScrollView;
#else
typedef NSScrollView ScrollView;
#endif

/// The scroll view with the most to scroll in the app's windows.
static ScrollView *find_scroll(void) {
    NSMutableArray *todo = [NSMutableArray array];
#if TARGET_OS_IPHONE
    for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
        if ([scene isKindOfClass:[UIWindowScene class]]) {
            for (UIWindow *w in ((UIWindowScene *)scene).windows) {
                [todo addObject:w];
            }
        }
    }
#else
    for (NSWindow *w in [NSApp windows]) {
        if (w.contentView) {
            [todo addObject:w.contentView];
        }
    }
#endif
    ScrollView *best = nil;
    double most = 0;
    while (todo.count) {
        id v = todo.lastObject;
        [todo removeLastObject];
        if ([v isKindOfClass:[ScrollView class]]) {
            ScrollView *s = v;
#if TARGET_OS_IPHONE
            double room = s.contentSize.height - s.bounds.size.height;
            if ([s isKindOfClass:[UITextView class]]) {
                room = 0;
            }
#else
            double room = s.documentView.frame.size.height - s.contentView.bounds.size.height;
            if ([s.documentView isKindOfClass:[NSTextView class]]) {
                room = 0;
            }
#endif
            if (room > most) {
                most = room;
                best = s;
            }
        }
        for (id sub in [v subviews]) {
            [todo addObject:sub];
        }
    }
    return best;
}

/// The scroll view's offset from its top, and the most it can be.
static double scroll_offset(ScrollView *s, double *most) {
#if TARGET_OS_IPHONE
    UIEdgeInsets in = s.adjustedContentInset;
    *most = s.contentSize.height + in.bottom - s.bounds.size.height + in.top;
    double y = s.contentOffset.y + in.top;
    // A list drawn upside down (React Native's inverted FlatList): its top is the other end.
    if (s.transform.d < 0) {
        y = *most - y;
    }
    return y;
#else
    NSClipView *clip = s.contentView;
    *most = s.documentView.frame.size.height - clip.bounds.size.height;
    double y = clip.bounds.origin.y;
    return s.documentView.isFlipped ? y : *most - y;
#endif
}

static void scroll_to(ScrollView *s, double y) {
    double most = 0;
    (void)scroll_offset(s, &most);
    y = fmax(0, fmin(y, most));
#if TARGET_OS_IPHONE
    UIEdgeInsets in = s.adjustedContentInset;
    if (s.transform.d < 0) {
        y = most - y;
    }
    [s setContentOffset:CGPointMake(s.contentOffset.x, y - in.top) animated:NO];
#else
    NSClipView *clip = s.contentView;
    double cy = s.documentView.isFlipped ? y : most - y;
    [clip scrollToPoint:NSMakePoint(clip.bounds.origin.x, cy)];
    [s reflectScrolledClipView:clip];
#endif
}

typedef struct {
    char name[64];
    bool fling;
    double v, seconds, gap, tau;
    int flings;
    double t0, last, base;
    int given;
    bool top;
    ScrollView *view;
    BenchTicker *ticker;
    void (^then)(void);
} Drive;

static void drive_tick(double timestamp, void *data) {
    Drive *d = data;
    double now = fmax(timestamp, CACurrentMediaTime());
    if (d->t0 == 0) {
        d->t0 = now;
        d->last = now;
        double most = 0;
        d->base = scroll_offset(d->view, &most);
        return;
    }
    double t = now - d->t0, dt = now - d->last;
    d->last = now;
    double most = 0, y = scroll_offset(d->view, &most);
    bool over = false;
    if (d->fling) {
        int i = (int)(t / d->gap);
        if (i >= d->flings) {
            over = true;
        } else {
            if (i != d->given) {
                d->given = i;
                d->base = y;
            }
            double ti = t - i * d->gap;
            double dir = i % 2 == 0 ? 1 : -1;
            scroll_to(d->view, d->base + dir * d->v * d->tau * (1 - exp(-ti / d->tau)));
        }
    } else {
        if (t >= d->seconds || y <= 0) {
            d->top = y <= 0;
            over = true;
        } else {
            scroll_to(d->view, y - d->v * dt);
        }
    }
    if (!over) {
        return;
    }
    stop_ticker(d->ticker);
    bench_meter_end(d->name);
    line2(d->name, "_reached_top", d->top);
    void (^then)(void) = d->then;
    free(d);
    if (then) {
        then();
    }
}

/// The mode's scroll (`list` flings or the `chat` scroll toward the top), metered as `name`,
/// then `then`.
static void drive_scroll(const char *kind, void (^then)(void)) {
    bool fling = strcmp(kind, "chat") != 0;
    const char *name = fling ? "list_scroll" : "chat_scroll";
    ScrollView *s = find_scroll();
    if (!s) {
        bench_text("error", "no scroll view to scroll");
        if (then) {
            then();
        }
        return;
    }
    Drive *d = calloc(1, sizeof(Drive));
    strlcpy(d->name, name, sizeof d->name);
    d->fling = fling;
    d->v = fling ? bench_env("BENCH_FLING_V", 24000) : bench_env("BENCH_CHAT_SPEED", 20000);
    d->flings = (int)bench_env("BENCH_FLINGS", 4);
    d->seconds = bench_env("BENCH_CHAT_SECONDS", 20);
    d->gap = 1.5;
    d->tau = 0.325;
    d->given = -1;
    d->view = s;
    d->then = [then copy];
    if (d->then) {
        CFRetain((__bridge CFTypeRef)d->then);
    }
    bench_meter_begin(name);
    d->ticker = ticker(drive_tick, d);
}

// ---- Scripts -----------------------------------------------------------------------------

static void finish(void) {
    bench_footprint("footprint_scrolled");
    bench_done();
}

/// Uni scrolls itself (UNI_UI_BENCH_SCROLL, from the same variables): the probe meters the
/// same span, starting when its own does, 1.5 s after the first frame.
static void own_scroll(const char *kind) {
    bool fling = strcmp(kind, "chat") != 0;
    const char *name = fling ? "list_scroll" : "chat_scroll";
    double span = fling ? bench_env("BENCH_FLINGS", 4) * 1.5 : bench_env("BENCH_CHAT_SECONDS", 20);
    char *copy = strdup(name);
    bench_meter_begin(copy);
    after(span, ^{
        bench_meter_end(copy);
        free(copy);
        finish();
    });
}

static void scroll_then_finish(const char *kind) {
    if (bench_env("BENCH_OWN_SCROLL", 0) != 0) {
        own_scroll(kind);
        return;
    }
    drive_scroll(kind, ^{
        finish();
    });
}

typedef struct {
    int n, step, best, passes, windows;
    double window_start, began;
} Balls;

static Balls balls;

static void balls_window(void) {
    double now = CACurrentMediaTime();
    double seconds = now - balls.window_start;
    int frames = meter_frames_since(balls.window_start);
    double fps = seconds > 0 ? frames / seconds : 0;
    balls.window_start = now;
    balls.windows++;
    char key[64];
    snprintf(key, sizeof key, "balls_%d_fps", balls.n);
    bench_line(key, fps);
    if (fps >= 57) {
        balls.passes++;
    } else {
        balls.passes = 0;
    }
    if (balls.passes >= 2) {
        balls.best = balls.n;
        balls.n += balls.step;
        balls.passes = 0;
        balls.windows = 0;
        act("balls", balls.n, NULL);
    } else if (balls.windows >= 4 || now - balls.began > bench_env("BENCH_BALLS_SECONDS", 240)) {
        bench_meter_end("balls");
        bench_line("balls_max_n", balls.best);
        bench_footprint("footprint");
        bench_done();
        return;
    }
    after(1.0, ^{
        balls_window();
    });
}

static void start_balls(void) {
    balls.n = (int)bench_env("BENCH_BALLS_START", 500);
    balls.step = (int)bench_env("BENCH_BALLS_STEP", 500);
    balls.best = 0;
    balls.passes = 0;
    balls.windows = 0;
    act("balls", balls.n, NULL);
    bench_meter_begin("balls");
    balls.began = CACurrentMediaTime();
    balls.window_start = balls.began;
    after(1.0, ^{
        balls_window();
    });
}

static NSTimer *replay_timer = nil;

static void start_replay(void) {
    bench_meter_begin("chat_replay");
    __block int count = 0;
    double seconds = bench_env("BENCH_REPLAY_SECONDS", 5);
    replay_timer = [NSTimer timerWithTimeInterval:0.016 repeats:YES block:^(NSTimer *timer) {
        act("append", count++, NULL);
        (void)timer;
    }];
    CFRetain((__bridge CFTypeRef)replay_timer);
    [[NSRunLoop mainRunLoop] addTimer:replay_timer forMode:NSRunLoopCommonModes];
    after(seconds, ^{
        [replay_timer invalidate];
        bench_meter_end("chat_replay");
        bench_line("chat_replay_appended", count);
        bench_footprint("footprint");
        bench_done();
    });
}

BENCH_EXPORT void bench_ready(void) {
    static bool ready = false;
    if (ready) {
        return;
    }
    ready = true;
    bench_shown("first_frame");
    // A Metal app's first frame is known when it is presented: its script starts from there,
    // as its own scripted scroll does (UNI_UI_BENCH_SCROLL).
    if (metal_on) {
        script_waits = true;
        return;
    }
    start_script();
}

static void start_script(void) {
    const char *mode = bench_mode();
    if (strcmp(mode, "list") == 0 || strcmp(mode, "chat") == 0) {
        const char *kind = mode[0] == 'l' ? "list" : "chat";
        after(1.0, ^{
            bench_footprint("footprint");
        });
        after(1.5, ^{
            scroll_then_finish(kind);
        });
    } else if (strcmp(mode, "list_open") == 0) {
        after(1.0, ^{
            act("open", 0, "list_open");
        });
        after(2.0, ^{
            bench_footprint("footprint");
            bench_done();
        });
    } else if (strcmp(mode, "chat_replay") == 0) {
        after(1.0, ^{
            bench_footprint("footprint_before");
            start_replay();
        });
    } else if (strcmp(mode, "grid") == 0) {
        after(0.5, ^{
            act("grid", 0, "grid_first");
        });
        after(1.5, ^{
            act("restyle", 0, "restyle");
        });
        after(2.5, ^{
            act("insert", 0, "insert");
        });
        after(3.5, ^{
            bench_footprint("footprint");
            bench_done();
        });
    } else if (strcmp(mode, "doc") == 0) {
        after(0.5, ^{
            act("doc_prepare", 0, NULL);
        });
        after(1.5, ^{
            act("doc", 0, "doc_open");
        });
        after(2.5, ^{
            bench_footprint("footprint");
            bench_done();
        });
    } else if (strcmp(mode, "balls") == 0) {
        after(1.0, ^{
            start_balls();
        });
    }
}

// ---- Commands ----------------------------------------------------------------------------

static double external_seconds = -1, external_cpu = 0;

/// One command (bench_probe.h), on the main thread.
static void command(NSString *line) {
    NSArray<NSString *> *w = [line componentsSeparatedByString:@" "];
    if (w.count == 0) {
        return;
    }
    NSString *op = w[0];
    const char *a1 = w.count > 1 ? [w[1] UTF8String] : "";
    if ([op isEqualToString:@"ready"]) {
        bench_shown("first_frame");
    } else if ([op isEqualToString:@"trigger"]) {
        bench_trigger(a1);
    } else if ([op isEqualToString:@"shown"]) {
        bench_shown(a1);
    } else if ([op isEqualToString:@"footprint"]) {
        bench_footprint(a1);
    } else if ([op isEqualToString:@"meter_begin"]) {
        bench_meter_begin(a1);
    } else if ([op isEqualToString:@"meter_end"]) {
        bench_meter_end(a1);
    } else if ([op isEqualToString:@"meter_begin_external"]) {
        // Frames the app timed itself (Flutter's FrameTiming): the probe adds the CPU time.
        meter.n = 0;
        meter.ticker = NULL;
        meter.presented = false;
        meter.cpu0 = cpu_seconds();
        meter.wall0 = CACurrentMediaTime();
    } else if ([op isEqualToString:@"meter_stop_external"]) {
        // The span is over; its frames' times come later (Flutter reports them in batches).
        external_seconds = CACurrentMediaTime() - meter.wall0;
        external_cpu = cpu_seconds() - meter.cpu0;
    } else if ([op isEqualToString:@"meter_end_external"] && w.count > 2) {
        double seconds = external_seconds >= 0 ? external_seconds : CACurrentMediaTime() - meter.wall0;
        double cpu = external_seconds >= 0 ? external_cpu : cpu_seconds() - meter.cpu0;
        external_seconds = -1;
        int n = (int)w.count - 3;
        double *t = malloc(sizeof(double) * (size_t)(n > 0 ? n : 1));
        for (int i = 0; i < n; i++) {
            t[i] = [w[(NSUInteger)(3 + i)] doubleValue];
        }
        qsort(t, (size_t)(n > 0 ? n : 0), sizeof(double), cmp_double);
        meter_report(a1, t, n > 0 ? n : 0, seconds, cpu, [w[2] UTF8String]);
        free(t);
    } else if ([op isEqualToString:@"scroll"]) {
        drive_scroll(a1, ^{
            finish();
        });
    } else if ([op isEqualToString:@"line"] && w.count > 2) {
        bench_text(a1, [w[2] UTF8String]);
    } else if ([op isEqualToString:@"hot"]) {
        NSString *label = w.count > 1 ? [line substringFromIndex:4] : @"";
        bench_hot_label([label UTF8String]);
    } else if ([op isEqualToString:@"done"]) {
        bench_done();
    }
}

BENCH_EXPORT void bench_command(const char *line) {
    NSString *s = [NSString stringWithUTF8String:line];
    if (!s) {
        return;
    }
    s = [s stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
    if ([NSThread isMainThread]) {
        command(s);
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            command(s);
        });
    }
}
