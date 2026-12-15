/* Uni's C import cannot yet pass `GC`, Xlib's pointer to an undeclared struct, by value, so the
 * one call that needs it goes through here. */
#include <X11/Xlib.h>

/* Xlib's macros with plain names would rename what the program's generated C declares
 * (a variant `Bool`, `None`, `Always`, ...): the shim keeps them to itself. */
static inline int uni_put_image(Display *d, Window w, XImage *image, unsigned width, unsigned height);

static inline int uni_put_image(Display *d, Window w, XImage *image, unsigned width, unsigned height) {
    return XPutImage(d, w, DefaultGC(d, DefaultScreen(d)), image, 0, 0, 0, 0, width, height);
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
