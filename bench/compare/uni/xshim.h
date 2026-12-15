/* What bench/compare/uni/main.uni needs of Xlib, MIT-SHM and the clocks, in calls its C import
 * can make: Uni's C import cannot yet pass `GC`, Xlib's pointer to an undeclared struct, by
 * value, or read an XEvent union's members, so those go through here. */
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XShm.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ipc.h>
#include <sys/shm.h>
#include <time.h>
#include <unistd.h>

/* Xlib's macros with plain names would rename what the program's generated C declares
 * (a variant `Bool`, `None`, `Always`, ...): the shim keeps them to itself. */
static inline int uni_put_image(Display *d, Window w, XImage *image, unsigned width, unsigned height);
static inline XImage *bench_shm_image(Display *d, unsigned width, unsigned height);
static inline int bench_present(Display *d, Window w, XImage *image, const uint8_t *rgba, unsigned width, unsigned height);
static inline uint8_t *bench_image_data(XImage *image);
static inline long bench_image_row_bytes(XImage *image);
static inline int bench_put(Display *d, Window w, XImage *image, unsigned width, unsigned height);
static inline int bench_wait(Display *d, int timeout_ms);
static inline int bench_event_type(XEvent *e);
static inline int bench_event_button(XEvent *e);
static inline long bench_event_key(XEvent *e);
static inline double bench_now_ms(void);
static inline double bench_since_start_ms(void);
static inline int64_t bench_realtime_ns(void);

static inline int uni_put_image(Display *d, Window w, XImage *image, unsigned width, unsigned height) {
    return XPutImage(d, w, DefaultGC(d, DefaultScreen(d)), image, 0, 0, 0, 0, width, height);
}

static int bench_shm_used;

/* A 24-bit image in shared memory with the X server (MIT-SHM), as Mesa's software
 * rasterizers and GTK's cairo use; an ordinary image where the server has no MIT-SHM. */
static inline XImage *bench_shm_image(Display *d, unsigned width, unsigned height) {
    Visual *v = DefaultVisual(d, DefaultScreen(d));
    if (XShmQueryExtension(d)) {
        XShmSegmentInfo *info = calloc(1, sizeof *info);
        XImage *im = XShmCreateImage(d, v, 24, ZPixmap, NULL, info, width, height);
        if (im) {
            info->shmid = shmget(IPC_PRIVATE, (size_t)im->bytes_per_line * im->height, IPC_CREAT | 0600);
            info->shmaddr = im->data = shmat(info->shmid, NULL, 0);
            info->readOnly = False;
            XShmAttach(d, info);
            XSync(d, False);
            shmctl(info->shmid, IPC_RMID, NULL);
            bench_shm_used = 1;
            return im;
        }
    }
    char *data = malloc((size_t)width * height * 4);
    return XCreateImage(d, v, 24, ZPixmap, 0, data, width, height, 32, 0);
}

/* Copies a frame the renderer read back (RGBA) into the image as the server's BGRX, puts it on
 * the window and waits until the server has it. */
static inline int bench_present(Display *d, Window w, XImage *image, const uint8_t *rgba, unsigned width, unsigned height) {
    uint32_t *dst = (uint32_t *)image->data;
    size_t n = (size_t)width * height;
    for (size_t i = 0; i < n; i++) {
        const uint8_t *p = rgba + i * 4;
        dst[i] = (uint32_t)p[2] | (uint32_t)p[1] << 8 | (uint32_t)p[0] << 16 | 0xff000000u;
    }
    GC gc = DefaultGC(d, DefaultScreen(d));
    if (bench_shm_used) XShmPutImage(d, w, gc, image, 0, 0, 0, 0, width, height, False);
    else XPutImage(d, w, gc, image, 0, 0, 0, 0, width, height);
    return XSync(d, False);
}

/* The image's pixels, which the renderer writes in the server's order (BGRX) itself. */
static inline uint8_t *bench_image_data(XImage *image) { return (uint8_t *)image->data; }
static inline long bench_image_row_bytes(XImage *image) { return (long)image->bytes_per_line; }

/* Puts the image on the window and waits until the server has it. */
static inline int bench_put(Display *d, Window w, XImage *image, unsigned width, unsigned height) {
    GC gc = DefaultGC(d, DefaultScreen(d));
    if (bench_shm_used) XShmPutImage(d, w, gc, image, 0, 0, 0, 0, width, height, False);
    else XPutImage(d, w, gc, image, 0, 0, 0, 0, width, height);
    return XSync(d, False);
}

/* Waits until an X event is ready or `timeout_ms` passes (forever when negative): 1 if there
 * is one. */
static inline int bench_wait(Display *d, int timeout_ms) {
    if (XPending(d)) return 1;
    struct pollfd p = {ConnectionNumber(d), POLLIN, 0};
    poll(&p, 1, timeout_ms);
    return XPending(d) > 0;
}

static inline int bench_event_type(XEvent *e) { return e->type; }
static inline int bench_event_button(XEvent *e) { return (int)e->xbutton.button; }
static inline long bench_event_key(XEvent *e) { return (long)XLookupKeysym(&e->xkey, 0); }

static inline double bench_now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static inline int64_t bench_realtime_ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_REALTIME, &t);
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

/* Milliseconds since this process started: the kernel's start time (/proc/self/stat field 22,
 * clock ticks since boot) against CLOCK_BOOTTIME. */
static inline double bench_since_start_ms(void) {
    char buf[1024];
    FILE *f = fopen("/proc/self/stat", "r");
    size_t n = f ? fread(buf, 1, sizeof buf - 1, f) : 0;
    if (f) fclose(f);
    buf[n] = 0;
    char *p = strrchr(buf, ')');
    unsigned long long ticks = 0;
    if (p) {
        p += 2;
        for (int field = 3; field < 22 && p; field++) p = strchr(p, ' ') ? strchr(p, ' ') + 1 : NULL;
        if (p) ticks = strtoull(p, NULL, 10);
    }
    struct timespec t;
    clock_gettime(CLOCK_BOOTTIME, &t);
    return (t.tv_sec + t.tv_nsec / 1e9 - (double)ticks / sysconf(_SC_CLK_TCK)) * 1000;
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
