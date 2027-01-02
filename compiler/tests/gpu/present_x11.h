/* What compiler/tests/gpu/present.uni needs of Xlib: a window, mapped, and its pixels. */
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <stdint.h>
#include <time.h>

/* A window of `width` by `height` pixels at the top left, mapped: null when it is not. */
static inline Window present_window(Display *d, unsigned width, unsigned height) {
    int screen = DefaultScreen(d);
    Window w = XCreateSimpleWindow(d, RootWindow(d, screen), 0, 0, width, height, 0, 0, 0);
    XSelectInput(d, w, StructureNotifyMask);
    XMapWindow(d, w);
    XEvent e;
    do {
        XNextEvent(d, &e);
    } while (e.type != MapNotify);
    return w;
}

/* Resizes the window and waits until the server says it has. */
static inline void present_resize(Display *d, Window w, unsigned width, unsigned height) {
    XResizeWindow(d, w, width, height);
    XEvent e;
    do {
        XNextEvent(d, &e);
    } while (e.type != ConfigureNotify || (unsigned)e.xconfigure.width != width || (unsigned)e.xconfigure.height != height);
}

/* Copies the window's pixels into `out` as RGB, three bytes a pixel: 0, or -1. */
static inline int present_grab(Display *d, Window w, unsigned width, unsigned height, uint8_t *out) {
    XSync(d, 0);
    XImage *im = XGetImage(d, w, 0, 0, width, height, AllPlanes, ZPixmap);
    if (!im) return -1;
    for (unsigned y = 0; y < height; y++) {
        for (unsigned x = 0; x < width; x++) {
            unsigned long p = XGetPixel(im, (int)x, (int)y);
            uint8_t *o = out + ((size_t)y * width + x) * 3;
            o[0] = (uint8_t)(p >> 16);
            o[1] = (uint8_t)(p >> 8);
            o[2] = (uint8_t)p;
        }
    }
    XDestroyImage(im);
    return 0;
}

static inline void present_sleep_ms(int ms) {
    struct timespec t = {ms / 1000, (long)(ms % 1000) * 1000000L};
    nanosleep(&t, 0);
}

#undef Bool
#undef Status
#undef True
#undef False
#undef None
#undef Always
#undef Success
#undef Above
#undef Below
#undef Opposite
#undef Top
#undef Bottom
