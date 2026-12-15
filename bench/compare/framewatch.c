// framewatch: drive an app's window from outside and count the frames it presents, the same
// way for every framework.
//
// The app is the largest viewable top-level window of at least 300x600 on the screen (Xvfb, no
// window manager: it is the only one). A frame is counted when the window's pixels change:
// the X server reports damage to the screen (XDamage on the root window, which sees drawing to
// every window), framewatch waits until the damage has been quiet for SETTLE_MS (at most
// SETTLE_MAX_MS after it began), reads the window's area of the screen with XShmGetImage and
// hashes it; a hash unlike the last one is a new frame, timed at the first damage of the burst.
// So a frame is "something new reached the screen", however the app drew it (one XPutImage,
// tiles of XShmPutImage, GLX on llvmpipe), and a redraw of the same pixels is not counted.
//
// Input goes in with XTest, as a real mouse and keyboard would send it.
//
//   framewatch wait                          wait for the window, print its geometry
//   framewatch scroll HZ SECONDS [STEPS]     wheel down HZ clicks a second for SECONDS (STEPS:
//                                            "fling" = a burst that slows down; default steady)
//   framewatch key KEYSYM [TIMEOUT]          press a key; print the time until the next new frame
//   framewatch keywatch KEYSYM SECONDS [IDLE_MS]
//                                            press a key, then count frames for SECONDS (or
//                                            until none has come for IDLE_MS)
//   framewatch watch SECONDS                 count frames for SECONDS
//   framewatch next SECONDS                  print READY, then FRAME <monotonic s> for each new
//                                            frame (no focus, no input)
//
// Output, one fact a line (times in ms, CLOCK_MONOTONIC for START/END):
//   WINDOW id x y w h
//   START <monotonic seconds>      (input begins)
//   END <monotonic seconds>        (input over; frames after it are not in FRAMES)
//   FRAMES t1 t2 ...               new frames, ms after START
//   LATENCY ms | LATENCY none
//
//   cc -O2 -o framewatch framewatch.c -lX11 -lXext -lXdamage -lXfixes -lXtst -lm
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <X11/extensions/XTest.h>
#include <X11/extensions/Xdamage.h>
#include <math.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <time.h>

#define SETTLE_MS 1.5
#define SETTLE_MAX_MS 6.0
#define MAX_FRAMES 100000

static Display *d;
static Window root, win;
static int wx, wy, ww, wh;
static int damage_event;
static Damage damage;
static XImage *img;
static XShmSegmentInfo shm;
static uint64_t last_hash;
static double frames[MAX_FRAMES];
static int nframes;
static double burst_start = -1, burst_last = -1;

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static int ignore(Display *dpy, XErrorEvent *e) { return 0; }

static int find_window(void) {
    Window r, parent, *kids = NULL;
    unsigned int n = 0;
    int found = 0;
    long best = 0;
    XQueryTree(d, root, &r, &parent, &kids, &n);
    for (unsigned int i = 0; i < n; i++) {
        XWindowAttributes a;
        if (!XGetWindowAttributes(d, kids[i], &a) || a.map_state != IsViewable) continue;
        if (a.width < 300 || a.height < 600 || a.x < 0 || a.y < 0) continue;
        if ((long)a.width * a.height > best) {
            best = (long)a.width * a.height;
            win = kids[i], wx = a.x, wy = a.y, ww = a.width, wh = a.height;
            found = 1;
        }
    }
    if (kids) XFree(kids);
    return found;
}

static uint64_t grab_hash(void) {
    XShmGetImage(d, root, img, wx, wy, AllPlanes);
    uint64_t h = 1469598103934665603ull;
    const uint64_t *p = (const uint64_t *)img->data;
    size_t words = (size_t)img->bytes_per_line * img->height / 8;
    for (size_t i = 0; i < words; i++) h = (h ^ p[i]) * 1099511628211ull;
    return h;
}

// Ends a burst of damage: a new frame if the pixels changed.
static void close_burst(void) {
    uint64_t h = grab_hash();
    if (h != last_hash && nframes < MAX_FRAMES) frames[nframes++] = burst_start;
    last_hash = h;
    burst_start = burst_last = -1;
}

// Handles X events until `until` (ms), closing bursts as they settle.
static void pump(double until) {
    for (;;) {
        while (XPending(d)) {
            XEvent ev;
            XNextEvent(d, &ev);
            if (ev.type == damage_event + XDamageNotify) {
                double t = now();
                if (burst_start < 0) burst_start = t;
                burst_last = t;
            }
        }
        // One subtract per round trip of events is enough: NonEmpty reports again after it.
        XDamageSubtract(d, damage, None, None);
        XFlush(d);
        double t = now();
        if (burst_start >= 0 && (t - burst_last >= SETTLE_MS || t - burst_start >= SETTLE_MAX_MS)) {
            close_burst();
            continue;
        }
        if (t >= until) return;
        double wait = until - t;
        if (burst_start >= 0) {
            double s = burst_last + SETTLE_MS - t, m = burst_start + SETTLE_MAX_MS - t;
            if (s < wait) wait = s;
            if (m < wait) wait = m;
        }
        struct pollfd pfd = {ConnectionNumber(d), POLLIN, 0};
        int ms = (int)(wait + 0.999);
        if (ms < 0) ms = 0;
        if (!XPending(d)) poll(&pfd, 1, ms > 0 ? ms : 0);
        if (ms == 0 && !XPending(d)) {
            struct timespec ts = {0, (long)(wait > 0 ? wait * 1e6 : 100000)};
            nanosleep(&ts, NULL);
        }
    }
}

static void setup(double timeout_s) {
    d = XOpenDisplay(NULL);
    if (!d) {
        fprintf(stderr, "framewatch: cannot open display\n");
        exit(2);
    }
    XSetErrorHandler(ignore);
    root = DefaultRootWindow(d);
    int err, major, minor;
    if (!XDamageQueryExtension(d, &damage_event, &err) || !XTestQueryExtension(d, &err, &err, &major, &minor) ||
        !XShmQueryExtension(d)) {
        fprintf(stderr, "framewatch: needs DAMAGE, XTEST and MIT-SHM\n");
        exit(2);
    }
    double end = now() + timeout_s * 1e3;
    while (!find_window()) {
        if (now() > end) {
            fprintf(stderr, "framewatch: no window\n");
            exit(1);
        }
        struct timespec ts = {0, 5000000};
        nanosleep(&ts, NULL);
    }
    printf("WINDOW 0x%lx %d %d %d %d\n", win, wx, wy, ww, wh);
    img = XShmCreateImage(d, DefaultVisual(d, DefaultScreen(d)), DefaultDepth(d, DefaultScreen(d)), ZPixmap, NULL,
                          &shm, ww, wh);
    shm.shmid = shmget(IPC_PRIVATE, (size_t)img->bytes_per_line * img->height, IPC_CREAT | 0600);
    shm.shmaddr = img->data = shmat(shm.shmid, NULL, 0);
    shm.readOnly = False;
    XShmAttach(d, &shm);
    XSync(d, False);
    shmctl(shm.shmid, IPC_RMID, NULL);
    damage = XDamageCreate(d, root, XDamageReportNonEmpty);
    XSync(d, False);
    last_hash = grab_hash();
}

// The pointer over the window's list, and the keyboard focus on the window.
static void focus(void) {
    XTestFakeMotionEvent(d, DefaultScreen(d), wx + ww / 2, wy + wh / 2 + 40, CurrentTime);
    XSetInputFocus(d, win, RevertToPointerRoot, CurrentTime);
    XSync(d, False);
}

static int started;

static void report(double start, double end) {
    if (!started) printf("START %.6f\n", start / 1e3);
    printf("END %.6f\nFRAMES", end / 1e3);
    for (int i = 0; i < nframes; i++)
        if (frames[i] >= start && frames[i] <= end) printf(" %.3f", frames[i] - start);
    printf("\n");
    fflush(stdout);
}

static void press_key(const char *name) {
    KeyCode k = XKeysymToKeycode(d, XStringToKeysym(name));
    if (!k) {
        fprintf(stderr, "framewatch: no key %s\n", name);
        exit(2);
    }
    XTestFakeKeyEvent(d, k, True, CurrentTime);
    XTestFakeKeyEvent(d, k, False, CurrentTime);
    XFlush(d);
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: framewatch wait | scroll HZ SECONDS [fling] | key KEYSYM [TIMEOUT] | keywatch KEYSYM SECONDS [IDLE_MS] | watch SECONDS | next SECONDS\n");
        return 2;
    }
    const char *cmd = argv[1];
    setup(60);
    if (!strcmp(cmd, "wait")) return 0;
    if (!strcmp(cmd, "next")) {
        // For a change made from outside (a file saved for a hot reload): print READY, then
        // the monotonic time of every new frame, as it comes, for SECONDS.
        double secs = argc > 2 ? atof(argv[2]) : 10, end = now() + secs * 1e3;
        printf("READY\n");
        fflush(stdout);
        while (now() < end) {
            int before = nframes;
            pump(now() + 2);
            for (int i = before; i < nframes; i++) printf("FRAME %.6f\n", frames[i] / 1e3);
            fflush(stdout);
        }
        return 0;
    }
    focus();
    // Toolkits draw a focus ring once a key has been used (GTK's focus-visible): a Shift
    // press first, so that the measured key's first new frame is its own change.
    if (!strcmp(cmd, "key") || !strcmp(cmd, "keywatch")) press_key("Shift_L");
    pump(now() + 800);  // let the focus and pointer settle (a hover, a focus ring, a repaint)
    nframes = 0;
    if (!strcmp(cmd, "scroll") && argc >= 4) {
        double hz = atof(argv[2]), secs = atof(argv[3]);
        int fling = argc > 4 && !strcmp(argv[4], "fling");
        double start = now(), t = start, end = start + secs * 1e3;
        printf("START %.6f\n", start / 1e3);
        fflush(stdout);
        started = 1;
        int clicks = 0;
        while (t < end) {
            XTestFakeButtonEvent(d, 5, True, CurrentTime);
            XTestFakeButtonEvent(d, 5, False, CurrentTime);
            XFlush(d);
            clicks++;
            // Steady: one click every 1/HZ s. Fling: bursts of clicks that thin out, as a
            // flick of a free-spinning wheel does, again every second.
            double gap = 1e3 / hz;
            if (fling) {
                double in = fmod((t - start) / 1e3, 1.0);
                gap = 1e3 / (hz * (1.0 - in) + 8);
            }
            t += gap;
            pump(t);
            if (now() > t + gap) t = now();  // fell behind: do not send a burst to catch up
        }
        end = now();
        pump(end + 300);  // frames after END are left out of the report
        report(start, end);
        printf("CLICKS %d\n", clicks);
    } else if (!strcmp(cmd, "key") && argc >= 3) {
        double timeout = argc > 3 ? atof(argv[3]) * 1e3 : 5000;
        double start = now();
        press_key(argv[2]);
        while (nframes == 0 && now() - start < timeout) pump(now() + 5);
        if (nframes) printf("LATENCY %.3f\n", frames[0] - start);
        else printf("LATENCY none\n");
        report(start, now());
    } else if ((!strcmp(cmd, "keywatch") && argc >= 4) || (!strcmp(cmd, "watch") && argc >= 3)) {
        // keywatch KEY SECONDS [IDLE_MS]: press KEY, count frames for SECONDS, or until no new
        // frame has come for IDLE_MS (after the first). watch SECONDS: the same, no key.
        int key = !strcmp(cmd, "keywatch");
        double secs = atof(argv[key ? 3 : 2]);
        double idle = key && argc > 4 ? atof(argv[4]) : 0;
        double start = now(), end = start + secs * 1e3;
        printf("START %.6f\n", start / 1e3);
        fflush(stdout);
        started = 1;
        if (key) press_key(argv[2]);
        while (now() < end) {
            pump(now() + 20 < end ? now() + 20 : end);
            if (idle > 0 && nframes > 0 && now() - frames[nframes - 1] > idle) {
                end = frames[nframes - 1];
                break;
            }
        }
        report(start, end);
    } else {
        fprintf(stderr, "framewatch: unknown command %s\n", cmd);
        return 2;
    }
    fflush(stdout);
    return 0;
}
