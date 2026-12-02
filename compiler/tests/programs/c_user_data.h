/* A C library that keeps callbacks with the user data they are given, as event libraries do,
 * and calls them later. */
#include <stdint.h>
#include <stdlib.h>

typedef void (*listener_fn)(void *data, int32_t event);
typedef void (*release_fn)(void *data);

typedef struct {
    listener_fn fn;
    void *data;
    release_fn release;
} listener;

typedef struct {
    listener items[8];
    int32_t count;
} emitter;

static inline emitter *emitter_new(void) { return (emitter *)calloc(1, sizeof(emitter)); }

static inline int32_t emitter_listen(emitter *e, listener_fn fn, void *data, release_fn release) {
    if (e->count == 8) return -1;
    e->items[e->count].fn = fn;
    e->items[e->count].data = data;
    e->items[e->count].release = release;
    return e->count++;
}

static inline void emitter_emit(emitter *e, int32_t event) {
    for (int32_t i = 0; i < e->count; i++) e->items[i].fn(e->items[i].data, event);
}

/* Gives each listener's data to its release function, then frees the emitter. */
static inline void emitter_free(emitter *e) {
    for (int32_t i = 0; i < e->count; i++) {
        if (e->items[i].release) e->items[i].release(e->items[i].data);
    }
    free(e);
}

/* Calls back at once, for each value: the callback's data lives on the caller's stack. */
static inline void for_each_value(int32_t from, int32_t to, listener_fn fn, void *data) {
    for (int32_t i = from; i <= to; i++) fn(data, i);
}
