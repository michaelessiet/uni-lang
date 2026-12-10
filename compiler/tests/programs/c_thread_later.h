#include <stdint.h>
#include <pthread.h>
#include <unistd.h>

typedef void (*later_fn)(void *data, int32_t tick);
typedef struct { later_fn fn; void *data; } later_t;
static later_t later_v;

static void *later_main(void *arg) {
    (void)arg;
    usleep(100000);
    later_v.fn(later_v.data, 1);
    return 0;
}

/* Calls fn(data, 1) on a new thread 100 ms from now, as a file watcher or a display link does. */
static inline int32_t call_later(later_fn fn, void *data) {
    pthread_t id;
    later_v.fn = fn;
    later_v.data = data;
    if (pthread_create(&id, 0, later_main, 0) != 0) return -1;
    pthread_detach(id);
    return 0;
}
