// pixelwait: watch the X screen until the list app's window shows up with content, then print
// the CLOCK_MONOTONIC time (seconds) at which it was first seen, and exit.
//
// This is the harness's check on each framework's own FIRST_FRAME report: it does not trust
// the app, it reads the pixels the X server has. The screen is black with no windows (Xvfb
// -br, no window manager); the app is a mostly white 400x700 window with dark text in it.
// "Content" is: at least MIN_WHITE near-white pixels, and at least MIN_DARK dark pixels inside
// their bounding box (the text of the rows).
//
//   cc -O2 -o pixelwait pixelwait.c -lX11
//   ./pixelwait [timeout seconds]
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define MIN_WHITE 100000
#define MIN_DARK 400

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec / 1e9;
}

static int has_content(XImage *im) {
    int w = im->width, h = im->height, white = 0;
    int x0 = w, y0 = h, x1 = -1, y1 = -1;
    for (int y = 0; y < h; y += 2)
        for (int x = 0; x < w; x += 2) {
            unsigned long p = XGetPixel(im, x, y);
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
            unsigned long p = XGetPixel(im, x, y);
            if ((p & 0xff) < 100 && ((p >> 8) & 0xff) < 100 && ((p >> 16) & 0xff) < 100) dark++;
        }
    return dark >= MIN_DARK;
}

int main(int argc, char **argv) {
    double timeout = argc > 1 ? atof(argv[1]) : 60;
    Display *d = XOpenDisplay(NULL);
    if (!d) {
        fprintf(stderr, "pixelwait: cannot open display\n");
        return 2;
    }
    Window root = DefaultRootWindow(d);
    XWindowAttributes a;
    XGetWindowAttributes(d, root, &a);
    double start = now();
    printf("READY\n");
    fflush(stdout);
    while (now() - start < timeout) {
        double t = now();
        XImage *im = XGetImage(d, root, 0, 0, a.width, a.height, AllPlanes, ZPixmap);
        int ok = im && has_content(im);
        if (im) XDestroyImage(im);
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
