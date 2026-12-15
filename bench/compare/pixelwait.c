// pixelwait: watch the X screen until the list app's window shows up with content, then print
// the CLOCK_MONOTONIC time (seconds) at which it was first seen, and exit.
//
// This is the harness's check on each framework's own FIRST_FRAME report: it does not trust
// the app, it reads the pixels the X server has. The screen is black with no windows (Xvfb
// -br, no window manager); the app is a mostly white 400x700 window with dark text in it.
// Each poll looks only at the viewable top-level windows of at least 300x600 (cheap: a few
// round trips and one 400x700 grab) and reads that area of the root window, which is what is
// on screen. "Content" is: at least MIN_WHITE near-white pixels, and at least MIN_DARK dark
// pixels inside their bounding box (the text of the rows).
//
//   cc -O2 -o pixelwait pixelwait.c -lX11
//   ./pixelwait [timeout seconds]
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define MIN_WHITE 100000  // of the 280,000 pixels of a 400x700 window
#define MIN_DARK 400

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

#define PX(im, x, y) (*(unsigned int *)((im)->data + (y) * (im)->bytes_per_line + (x) * 4))

static int has_content(XImage *im) {
    int w = im->width, h = im->height, white = 0;
    int x0 = w, y0 = h, x1 = -1, y1 = -1;
    for (int y = 0; y < h; y += 2)
        for (int x = 0; x < w; x += 2) {
            unsigned int p = PX(im, x, y);
            if ((p & 0xff) > 240 && ((p >> 8) & 0xff) > 240 && ((p >> 16) & 0xff) > 240) {
                white++;
                if (x < x0) x0 = x;
                if (x > x1) x1 = x;
                if (y < y0) y0 = y;
                if (y > y1) y1 = y;
            }
        }
    if (white * 4 < MIN_WHITE) return 0;
    int dark = 0;
    for (int y = y0; y <= y1; y++)
        for (int x = x0; x <= x1; x++) {
            unsigned int p = PX(im, x, y);
            if ((p & 0xff) < 100 && ((p >> 8) & 0xff) < 100 && ((p >> 16) & 0xff) < 100) dark++;
        }
    return dark >= MIN_DARK;
}

// Windows can go away between the calls of a poll; skip them instead of exiting.
static int ignore(Display *d, XErrorEvent *e) { return 0; }

int main(int argc, char **argv) {
    double timeout = argc > 1 ? atof(argv[1]) : 60;
    Display *d = XOpenDisplay(NULL);
    if (!d) {
        fprintf(stderr, "pixelwait: cannot open display\n");
        return 2;
    }
    XSetErrorHandler(ignore);
    Window root = DefaultRootWindow(d);
    if (DefaultDepth(d, DefaultScreen(d)) != 24) {
        fprintf(stderr, "pixelwait: needs a 24-bit screen\n");
        return 2;
    }
    double start = now();
    printf("READY\n");
    fflush(stdout);
    while (now() - start < timeout) {
        double t = now();
        Window r, parent, *kids = NULL;
        unsigned int n = 0;
        int ok = 0;
        XQueryTree(d, root, &r, &parent, &kids, &n);
        for (unsigned int i = n; i-- > 0 && !ok;) {  // topmost first
            XWindowAttributes a;
            if (!XGetWindowAttributes(d, kids[i], &a) || a.map_state != IsViewable) continue;
            if (a.width < 300 || a.height < 600 || a.x < 0 || a.y < 0) continue;
            XImage *im = XGetImage(d, root, a.x, a.y, a.width, a.height, AllPlanes, ZPixmap);
            if (im) {
                ok = im->bits_per_pixel == 32 && has_content(im);
                XDestroyImage(im);
            }
        }
        if (kids) XFree(kids);
        if (ok) {
            printf("%.6f\n", t);
            fflush(stdout);
            return 0;
        }
        struct timespec pause = {0, 2000000};
        nanosleep(&pause, NULL);
    }
    return 1;
}
