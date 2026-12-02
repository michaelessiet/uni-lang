/* Calls back on threads that C starts, as a display link or a file watcher does. */
#include <stdint.h>
#include <pthread.h>

typedef void (*tick_fn)(void *data, int32_t tick);

typedef struct {
    tick_fn fn;
    void *data;
    int32_t first;
    int32_t count;
} ticker;

static void *ticker_main(void *arg) {
    ticker *t = (ticker *)arg;
    for (int32_t i = 0; i < t->count; i++) t->fn(t->data, t->first + i);
    return 0;
}

/* Calls `fn(data, tick)` `count` times on each of `threads` new threads at once, then waits for
 * them all. Returns 0, or -1 if a thread could not be started. */
static inline int32_t tick_on_threads(int32_t threads, int32_t count, tick_fn fn, void *data) {
    pthread_t ids[8];
    ticker ts[8];
    if (threads > 8) threads = 8;
    for (int32_t i = 0; i < threads; i++) {
        ts[i].fn = fn;
        ts[i].data = data;
        ts[i].first = i * count;
        ts[i].count = count;
        if (pthread_create(&ids[i], 0, ticker_main, &ts[i]) != 0) return -1;
    }
    for (int32_t i = 0; i < threads; i++) pthread_join(ids[i], 0);
    return 0;
}

/* Starts one thread that calls `fn(data, 0)` once, and waits for it. */
static inline int32_t run_on_new_thread(tick_fn fn, void *data) { return tick_on_threads(1, 1, fn, data); }
