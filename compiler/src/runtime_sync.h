/* `Mutex<T>`, `RwLock<T>`, `Atomic<T>` and `Channel<T>`: included only in programs that use
 * them, after the async runtime.
 *
 * All are handles with an atomic count, so they may be copied into any thread. The value of a
 * mutex or lock lives right after its header; a channel holds its values in a ring buffer.
 * None knows the type it holds: the generated code passes its size and how to drop it. */
#include <stdatomic.h>

/* ---------- waiting with a deadline ---------- */

/* A condition variable whose timed waits use the monotonic clock, as `uni_now_ms` does. */
static void uni_cond_init(pthread_cond_t *cv) {
#if defined(__APPLE__)
    pthread_cond_init(cv, NULL);
#else
    pthread_condattr_t a;
    pthread_condattr_init(&a);
    pthread_condattr_setclock(&a, CLOCK_MONOTONIC);
    pthread_cond_init(cv, &a);
    pthread_condattr_destroy(&a);
#endif
}

/* Waits on `cv` until it is signalled or `deadline` (milliseconds on the monotonic clock)
 * passes; false once it has passed. */
static bool uni_cond_wait_until(pthread_cond_t *cv, pthread_mutex_t *mu, int64_t deadline) {
    int64_t left = deadline - uni_now_ms();
    if (left <= 0) return false;
#ifdef UNI_SKIP_WAITS
    /* No other thread is there to signal it: the wait lasts until its deadline. */
    if (uni_skip_waits) {
        uni_skip_until(deadline);
        return false;
    }
#endif
    /* A wait with no end in sight wakes now and then, which the callers' loops allow for: a
     * 32-bit `time_t` holds no deadline further away than 2038. */
    if (left > 1000000000) left = 1000000000;
#if defined(__APPLE__)
    struct timespec rel = {(time_t)(left / 1000), (long)(left % 1000) * 1000000};
    pthread_cond_timedwait_relative_np(cv, mu, &rel);
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    ts.tv_sec += (time_t)(left / 1000);
    ts.tv_nsec += (long)(left % 1000) * 1000000;
    if (ts.tv_nsec >= 1000000000) {
        ts.tv_sec++;
        ts.tv_nsec -= 1000000000;
    }
    pthread_cond_timedwait(cv, mu, &ts);
#endif
    return true;
}

/* ---------- locks held until a statement ends ---------- */

/* The locks this thread holds, so that taking one twice is a panic instead of a hang, and so
 * that the end of a statement releases them. The first 16 have room in the thread itself; a
 * thread that holds more at once gets room for them on the heap, which it keeps. */
typedef struct uni_held_lock {
    void *lock;
    void (*unlock)(void *);
} uni_held_lock;

#define UNI_HELD_INLINE 16
UNI_GLOBAL _Thread_local uni_held_lock uni_held_inline[UNI_HELD_INLINE];
UNI_GLOBAL _Thread_local int64_t uni_held_more_cap;
/* How many: `uni_nheld`, in the async runtime, whose event loop notes it; and `uni_held_more`,
 * the room on the heap, which a worker that ends frees. */

static uni_held_lock *uni_held_at(int i) {
    return i < UNI_HELD_INLINE ? &uni_held_inline[i] : &uni_held_more[i - UNI_HELD_INLINE];
}

static void uni_lock_enter(void *lock, const char *what, int line, int col) {
    for (int i = 0; i < uni_nheld; i++) {
        if (uni_held_at(i)->lock == lock) uni_trap(line, col, "this thread already holds this %s", what);
    }
    if (uni_nheld >= UNI_HELD_INLINE && uni_nheld - UNI_HELD_INLINE >= uni_held_more_cap) {
        uni_grow((void **)&uni_held_more, &uni_held_more_cap, uni_nheld - UNI_HELD_INLINE + 1, sizeof *uni_held_more);
    }
}

/* Records a lock just taken, after `uni_lock_enter` made room for it. */
static void uni_lock_held(void *lock, void (*unlock)(void *)) {
    *uni_held_at(uni_nheld++) = (uni_held_lock){lock, unlock};
}

static int uni_lock_mark(void) {
    return uni_nheld;
}

static void uni_unlock_to(int mark) {
    while (uni_nheld > mark) {
        uni_held_lock *h = uni_held_at(--uni_nheld);
        h->unlock(h->lock);
    }
}

static void uni_unlock_cleanup(int *mark) {
    uni_unlock_to(*mark);
}

/* ---------- Mutex<T> ---------- */

typedef struct uni_mutex {
    int64_t strong;
    pthread_mutex_t mu;
    void (*drop)(void *);
    _Alignas(16) unsigned char value[];
} uni_mutex;

static uni_mutex *uni_mutex_new(size_t size, void (*drop)(void *)) {
    uni_mutex *m = (uni_mutex *)uni_alloc(sizeof(uni_mutex) + size);
    m->strong = 1;
    pthread_mutex_init(&m->mu, NULL);
    m->drop = drop;
    return m;
}

static uni_mutex *uni_mutex_inc(uni_mutex *m) {
    __atomic_add_fetch(&m->strong, 1, __ATOMIC_RELAXED);
    return m;
}

static void uni_mutex_drop(uni_mutex **p) {
    uni_mutex *m = *p;
    *p = NULL;
    if (m && __atomic_sub_fetch(&m->strong, 1, __ATOMIC_ACQ_REL) == 0) {
        if (m->drop) m->drop(m->value);
        pthread_mutex_destroy(&m->mu);
        free(m);
    }
}

static void uni_mutex_unlock(void *m) {
    pthread_mutex_unlock(&((uni_mutex *)m)->mu);
}

/* `m.lock()`: waits for the mutex and gives the value; released by `uni_unlock_to` when the
 * statement ends. */
static void *uni_mutex_lock(uni_mutex *m, int line, int col) {
    uni_lock_enter(m, "mutex", line, col);
    if (!uni_is_worker) {
        pthread_mutex_lock(&m->mu);
    } else if (pthread_mutex_trylock(&m->mu) != 0) {
        /* Another job may hold it for as long as it waits for one that is still queued: a worker
         * is counted, as in a blocking receive (see `uni_worker_wait_begin`). */
        uni_worker_wait_begin();
        pthread_mutex_lock(&m->mu);
        uni_worker_wait_end();
    }
    uni_lock_held(m, uni_mutex_unlock);
    return m->value;
}

/* ---------- RwLock<T> ---------- */

/* Many readers or one writer. A writer that waits keeps new readers out, so a steady stream of
 * readers cannot starve it; when it is done, the readers that waited meanwhile go first, so
 * writers cannot starve readers either. */
typedef struct uni_rwlock {
    int64_t strong;
    pthread_mutex_t mu;
    pthread_cond_t readers_cv, writers_cv;
    int64_t readers;          /* reading now */
    int64_t readers_waiting;  /* waiting to read */
    int64_t writers_waiting;  /* waiting to write */
    int64_t read_passes;      /* readers let in ahead of the writers waiting */
    bool writing;
    void (*drop)(void *);
    _Alignas(16) unsigned char value[];
} uni_rwlock;

static uni_rwlock *uni_rwlock_new(size_t size, void (*drop)(void *)) {
    uni_rwlock *l = (uni_rwlock *)uni_alloc_zeroed(1, sizeof(uni_rwlock) + size);
    l->strong = 1;
    pthread_mutex_init(&l->mu, NULL);
    pthread_cond_init(&l->readers_cv, NULL);
    pthread_cond_init(&l->writers_cv, NULL);
    l->drop = drop;
    return l;
}

static uni_rwlock *uni_rwlock_inc(uni_rwlock *l) {
    __atomic_add_fetch(&l->strong, 1, __ATOMIC_RELAXED);
    return l;
}

static void uni_rwlock_drop(uni_rwlock **p) {
    uni_rwlock *l = *p;
    *p = NULL;
    if (l && __atomic_sub_fetch(&l->strong, 1, __ATOMIC_ACQ_REL) == 0) {
        if (l->drop) l->drop(l->value);
        pthread_mutex_destroy(&l->mu);
        pthread_cond_destroy(&l->readers_cv);
        pthread_cond_destroy(&l->writers_cv);
        free(l);
    }
}

static void uni_rwlock_read_unlock(void *p) {
    uni_rwlock *l = (uni_rwlock *)p;
    pthread_mutex_lock(&l->mu);
    if (--l->readers == 0 && l->writers_waiting > 0 && l->read_passes == 0) pthread_cond_signal(&l->writers_cv);
    pthread_mutex_unlock(&l->mu);
}

static void uni_rwlock_write_unlock(void *p) {
    uni_rwlock *l = (uni_rwlock *)p;
    pthread_mutex_lock(&l->mu);
    l->writing = false;
    if (l->writers_waiting > 0) {
        /* The readers waiting now go before the next writer. */
        l->read_passes = l->readers_waiting;
        if (l->read_passes == 0) pthread_cond_signal(&l->writers_cv);
    } else {
        l->read_passes = 0;
    }
    if (l->readers_waiting > 0) pthread_cond_broadcast(&l->readers_cv);
    pthread_mutex_unlock(&l->mu);
}

/* `l.read()`: waits until no writer holds or waits for the lock (unless this reader was let in
 * ahead of them), and gives the value to read. */
static void *uni_rwlock_read(uni_rwlock *l, int line, int col) {
    uni_lock_enter(l, "read-write lock", line, col);
    pthread_mutex_lock(&l->mu);
    bool counted = false;
    while (l->writing || (l->writers_waiting > 0 && l->read_passes == 0)) {
        l->readers_waiting++;
        if (uni_is_worker && !counted) {
            uni_worker_wait_begin();
            counted = true;
        }
        pthread_cond_wait(&l->readers_cv, &l->mu);
        l->readers_waiting--;
    }
    if (l->writers_waiting > 0) l->read_passes--;
    l->readers++;
    pthread_mutex_unlock(&l->mu);
    if (counted) uni_worker_wait_end();
    uni_lock_held(l, uni_rwlock_read_unlock);
    return l->value;
}

/* `l.write()`: waits until nobody reads or writes, and gives the value to change. */
static void *uni_rwlock_write(uni_rwlock *l, int line, int col) {
    uni_lock_enter(l, "read-write lock", line, col);
    pthread_mutex_lock(&l->mu);
    l->writers_waiting++;
    bool counted = false;
    while (l->writing || l->readers > 0 || l->read_passes > 0) {
        if (uni_is_worker && !counted) {
            uni_worker_wait_begin();
            counted = true;
        }
        pthread_cond_wait(&l->writers_cv, &l->mu);
    }
    l->writers_waiting--;
    l->writing = true;
    pthread_mutex_unlock(&l->mu);
    if (counted) uni_worker_wait_end();
    uni_lock_held(l, uni_rwlock_write_unlock);
    return l->value;
}

/* ---------- Atomic<T> ---------- */

/* The count, then the value: an `_Atomic` integer or `bool` of the type the generated code
 * names. Every operation on it is sequentially consistent. */
typedef struct uni_atomic {
    int64_t strong;
    _Alignas(8) unsigned char value[8];
} uni_atomic;

#define UNI_ATOMIC(T, a) ((_Atomic(T) *)(void *)(a)->value)

static uni_atomic *uni_atomic_alloc(void) {
    uni_atomic *a = (uni_atomic *)uni_alloc_zeroed(1, sizeof(uni_atomic));
    a->strong = 1;
    return a;
}

static uni_atomic *uni_atomic_inc(uni_atomic *a) {
    __atomic_add_fetch(&a->strong, 1, __ATOMIC_RELAXED);
    return a;
}

static void uni_atomic_drop(uni_atomic **p) {
    uni_atomic *a = *p;
    *p = NULL;
    if (a && __atomic_sub_fetch(&a->strong, 1, __ATOMIC_ACQ_REL) == 0) free(a);
}

/* ---------- Channel<T> ---------- */

typedef struct uni_select uni_select;

/* A receive waiting in a channel's queue: an async receive (a task), or an arm of a blocking
 * `select`. The channel moves a value in with `deliver`, or calls it with NULL once closed. */
typedef struct uni_recv uni_recv;
struct uni_recv {
    uni_task hdr;
    void (*deliver)(uni_recv *, void *e);
    void (*expire)(uni_recv *);   /* a receive with a time limit: gives its result when time is up */
    uni_select *sel;              /* an arm of a blocking `select`, or NULL */
    int arm;
    bool lent;                    /* an async receive holding a value that may yet come back */
};

/* A blocking `select`: the first arm to get a value, or the end of its time, wins. */
struct uni_select {
    pthread_mutex_t mu;
    pthread_cond_t cv;
    int won;                      /* -1 while nobody has */
};

typedef struct uni_chan {
    int64_t strong;
    pthread_mutex_t mu;
    pthread_cond_t cv;
    size_t esize;
    void (*drop)(void *);
    unsigned char *buf;
    int64_t head, len, cap;
    uni_recv *waiters_head, *waiters_tail;
    /* Values async receives hold that may come back: a receive a `select` lost, or one whose
     * task was cancelled, gives its value back. Until they settle, a closed channel is not yet
     * empty, so no receive is told it is. */
    int64_t lent;
    bool closed;
} uni_chan;

/* Closed with nothing left to give, now or later. */
static bool uni_chan_ended(uni_chan *c) {
    return c->closed && c->len == 0 && c->lent == 0;
}

static uni_chan *uni_chan_new(size_t esize, void (*drop)(void *)) {
    uni_chan *c = (uni_chan *)uni_alloc_zeroed(1, sizeof(uni_chan));
    c->strong = 1;
    pthread_mutex_init(&c->mu, NULL);
    uni_cond_init(&c->cv);
    c->esize = esize;
    c->drop = drop;
    return c;
}

static uni_chan *uni_chan_inc(uni_chan *c) {
    __atomic_add_fetch(&c->strong, 1, __ATOMIC_RELAXED);
    return c;
}

static void uni_chan_drop(uni_chan **p) {
    uni_chan *c = *p;
    *p = NULL;
    if (c && __atomic_sub_fetch(&c->strong, 1, __ATOMIC_ACQ_REL) == 0) {
        if (c->drop) {
            for (int64_t i = 0; i < c->len; i++) c->drop(c->buf + (size_t)((c->head + i) % c->cap) * c->esize);
        }
        free(c->buf);
        pthread_mutex_destroy(&c->mu);
        pthread_cond_destroy(&c->cv);
        free(c);
    }
}

static void uni_chan_grow(uni_chan *c) {
    if (c->len < c->cap) return;
    int64_t cap = c->cap ? c->cap * 2 : 8;
    unsigned char *buf = (unsigned char *)uni_alloc((size_t)cap * c->esize);
    for (int64_t i = 0; i < c->len; i++) memcpy(buf + (size_t)i * c->esize, c->buf + (size_t)((c->head + i) % c->cap) * c->esize, c->esize);
    free(c->buf);
    c->buf = buf;
    c->cap = cap;
    c->head = 0;
}

static void uni_chan_push(uni_chan *c, void *e) {
    uni_chan_grow(c);
    memcpy(c->buf + (size_t)((c->head + c->len) % c->cap) * c->esize, e, c->esize);
    c->len++;
}

/* Puts a value back in front of the others. */
static void uni_chan_push_front(uni_chan *c, void *e) {
    uni_chan_grow(c);
    c->head = (c->head + c->cap - 1) % c->cap;
    memcpy(c->buf + (size_t)c->head * c->esize, e, c->esize);
    c->len++;
}

static void uni_chan_pop(uni_chan *c, void *out) {
    memcpy(out, c->buf + (size_t)c->head * c->esize, c->esize);
    c->head = (c->head + 1) % c->cap;
    c->len--;
}

/* Moves the first value, or the news that the channel is closed, to a receive. */
static void uni_chan_pop_to(uni_chan *c, uni_recv *r) {
    if (c->len > 0) {
        if (!r->sel) {
            r->lent = true;
            c->lent++;
        }
        r->deliver(r, c->buf + (size_t)c->head * c->esize);
        c->head = (c->head + 1) % c->cap;
        c->len--;
    } else {
        r->deliver(r, NULL);
    }
}

/* Hands a finished async receive to the event loop, from any thread. */
static void uni_chan_wake(uni_task *t) {
    if (uni_is_loop) {
        uni_wake_local(t);
        return;
    }
    pthread_mutex_lock(&uni_mu);
    t->next = uni_done_head;
    __atomic_store_n(&uni_done_head, t, __ATOMIC_RELEASE);
    __atomic_add_fetch(&uni_wakes_pending, 1, __ATOMIC_RELEASE);
    pthread_cond_signal(&uni_done_cv);
    uni_wake_loop();
    pthread_mutex_unlock(&uni_mu);
}

static uni_recv *uni_chan_take_waiter(uni_chan *c) {
    uni_recv *w = c->waiters_head;
    if (w) {
        c->waiters_head = (uni_recv *)w->hdr.next;
        if (!c->waiters_head) c->waiters_tail = NULL;
        w->hdr.next = NULL;
    }
    return w;
}

static void uni_chan_add_waiter(uni_chan *c, uni_recv *r) {
    r->hdr.next = NULL;
    if (c->waiters_tail) c->waiters_tail->hdr.next = &r->hdr;
    else c->waiters_head = r;
    c->waiters_tail = r;
}

/* Takes a receive out of the queue; whether it was there. */
static bool uni_chan_remove_waiter(uni_chan *c, uni_recv *r) {
    for (uni_recv **p = &c->waiters_head, *prev = NULL; *p; prev = *p, p = (uni_recv **)&(*p)->hdr.next) {
        if (*p == r) {
            *p = (uni_recv *)r->hdr.next;
            if (c->waiters_tail == r) c->waiters_tail = prev;
            r->hdr.next = NULL;
            return true;
        }
    }
    return false;
}

/* Gives the value at `e` (NULL: the channel is closed) to the receive that has waited longest,
 * under the channel's lock: an arm of a `select` another arm has won is passed over. Returns the
 * async receive that took it, which the caller wakes once it has let go of the lock, or NULL
 * (with `*taken` saying whether a `select` took it). */
static uni_task *uni_chan_hand(uni_chan *c, void *e, bool *taken) {
    *taken = false;
    for (;;) {
        uni_recv *w = uni_chan_take_waiter(c);
        if (!w) return NULL;
        if (w->sel) {
            uni_select *s = w->sel;
            pthread_mutex_lock(&s->mu);
            bool open = s->won < 0;
            if (open) {
                s->won = w->arm;
                w->deliver(w, e);
                pthread_cond_signal(&s->cv);
            }
            pthread_mutex_unlock(&s->mu);
            if (!open) continue;
            *taken = true;
            return NULL;
        }
        if (e) {
            w->lent = true;
            c->lent++;
        }
        w->deliver(w, e);
        *taken = true;
        return &w->hdr;
    }
}

/* `ch.send(value)`: never waits. The value at `e` is moved into the channel. */
static void uni_chan_send(uni_chan *c, void *e, int line, int col) {
    pthread_mutex_lock(&c->mu);
    if (c->closed) {
        pthread_mutex_unlock(&c->mu);
        uni_trap(line, col, "send on a closed channel");
    }
    bool taken;
    uni_task *w = uni_chan_hand(c, e, &taken);
    if (!taken) {
        uni_chan_push(c, e);
        pthread_cond_signal(&c->cv);
    }
    pthread_mutex_unlock(&c->mu);
    if (w) uni_chan_wake(w);
}

/* `ch.close()`: receivers get what is left, then none. */
static void uni_chan_close(uni_chan *c) {
    pthread_mutex_lock(&c->mu);
    c->closed = true;
    uni_task *wake = NULL;
    for (; uni_chan_ended(c);) {
        bool taken;
        uni_task *w = uni_chan_hand(c, NULL, &taken);
        if (!taken) break;
        if (w) {
            w->next = wake;
            wake = w;
        }
    }
    pthread_cond_broadcast(&c->cv);
    pthread_mutex_unlock(&c->mu);
    while (wake) {
        uni_task *next = wake->next;
        wake->next = NULL;
        uni_chan_wake(wake);
        wake = next;
    }
}

static bool uni_chan_is_closed(uni_chan *c) {
    pthread_mutex_lock(&c->mu);
    bool closed = c->closed;
    pthread_mutex_unlock(&c->mu);
    return closed;
}

/* `ch.try_receive()` and `ch.receive_blocking()`: whether a value was moved to `out`. */
static bool uni_chan_try_recv(uni_chan *c, void *out) {
    pthread_mutex_lock(&c->mu);
    bool got = c->len > 0;
    if (got) uni_chan_pop(c, out);
    pthread_mutex_unlock(&c->mu);
    return got;
}

static bool uni_chan_recv_blocking(uni_chan *c, void *out) {
    pthread_mutex_lock(&c->mu);
    bool counted = false;
    while (c->len == 0 && !uni_chan_ended(c)) {
        if (uni_is_worker && !counted) {
            /* Waiting on what other jobs send: counted, so the pool can grow (see uni_worker_wait_begin). */
            pthread_mutex_unlock(&c->mu);
            uni_worker_wait_begin();
            counted = true;
            pthread_mutex_lock(&c->mu);
            continue;
        }
        pthread_cond_wait(&c->cv, &c->mu);
    }
    bool got = c->len > 0;
    if (got) uni_chan_pop(c, out);
    pthread_mutex_unlock(&c->mu);
    if (counted) uni_worker_wait_end();
    return got;
}

/* `ch.receive_timeout_blocking(ms)`: 1 when a value was moved to `out`, 0 when the channel is
 * closed and empty, -1 when `ms` milliseconds passed first. A worker that waits is counted, as
 * in `uni_chan_recv_blocking`. */
static int uni_chan_recv_timeout_blocking(uni_chan *c, void *out, int64_t ms) {
    int64_t deadline = uni_deadline_after(uni_now_ms(), ms);
    pthread_mutex_lock(&c->mu);
    bool counted = false;
    while (c->len == 0 && !uni_chan_ended(c)) {
        if (uni_is_worker && !counted) {
            pthread_mutex_unlock(&c->mu);
            uni_worker_wait_begin();
            counted = true;
            pthread_mutex_lock(&c->mu);
            continue;
        }
        if (!uni_cond_wait_until(&c->cv, &c->mu, deadline)) break;
    }
    int got = c->len > 0 ? 1 : uni_chan_ended(c) ? 0 : -1;
    if (got == 1) uni_chan_pop(c, out);
    pthread_mutex_unlock(&c->mu);
    if (counted) uni_worker_wait_end();
    return got;
}

/* The error of a receive that ran out of time. */
static uni_Error uni_chan_timeout_error(int64_t ms) {
    char buf[96];
    int n = snprintf(buf, sizeof buf, "no value came through the channel within %lld ms: timed out", (long long)ms);
    uni_String m = {0};
    uni_string_push_bytes(&m, buf, n);
    return uni_error_new(m);
}

/* A cancelled receive that is still waiting leaves the channel's queue and finishes. */
static void uni_chan_cancel_recv(uni_task *t) {
    uni_chan *c = (uni_chan *)t->aux;
    pthread_mutex_lock(&c->mu);
    bool found = uni_chan_remove_waiter(c, (uni_recv *)t);
    pthread_mutex_unlock(&c->mu);
    if (found) {
        t->aux = NULL;
        uni_chan_drop(&c);
        uni_task_finish(t);
    }
}

/* A receive with a time limit whose time is up, on the event loop: unless a value is already on
 * its way to it, it leaves the queue and finishes with its timeout. */
static void uni_chan_recv_expired(uni_task *t) {
    uni_chan *c = (uni_chan *)t->aux;
    pthread_mutex_lock(&c->mu);
    bool found = uni_chan_remove_waiter(c, (uni_recv *)t);
    pthread_mutex_unlock(&c->mu);
    if (found) {
        ((uni_recv *)t)->expire((uni_recv *)t);
        t->aux = NULL;
        uni_chan_drop(&c);
        uni_task_finish(t);
    }
}

/* An async receive's value is settled: taken, or given back. Once a closed channel has nothing
 * left and nothing lent, the receives still waiting are told it is closed. */
static void uni_chan_settle(uni_recv *r) {
    uni_chan *c = (uni_chan *)r->hdr.aux;
    if (!r->lent || !c) return;
    r->lent = false;
    pthread_mutex_lock(&c->mu);
    c->lent--;
    uni_task *wake = NULL;
    while (uni_chan_ended(c)) {
        bool taken;
        uni_task *w = uni_chan_hand(c, NULL, &taken);
        if (!taken) break;
        if (w) {
            w->next = wake;
            wake = w;
        }
    }
    if (uni_chan_ended(c)) pthread_cond_broadcast(&c->cv);
    pthread_mutex_unlock(&c->mu);
    while (wake) {
        uni_task *next = wake->next;
        wake->next = NULL;
        uni_chan_wake(wake);
        wake = next;
    }
}

static void uni_chan_recv_taken(uni_task *t) {
    uni_chan_settle((uni_recv *)t);
}

/* A value an async receive got and nobody took, because the task waiting for it was cancelled
 * or the receive dropped, goes back to the channel, ahead of the others. */
static void uni_chan_unrecv(uni_chan *c, void *e) {
    pthread_mutex_lock(&c->mu);
    bool taken;
    uni_task *w = uni_chan_hand(c, e, &taken);
    if (!taken) {
        uni_chan_push_front(c, e);
        pthread_cond_signal(&c->cv);
    }
    pthread_mutex_unlock(&c->mu);
    if (w) uni_chan_wake(w);
}

static void uni_chan_recv_release(uni_task *t) {
    uni_chan_settle((uni_recv *)t);
    uni_chan *c = (uni_chan *)t->aux;
    t->aux = NULL;
    if (c) uni_chan_drop(&c);
}

/* `ch.receive()`, and `ch.receive_timeout(ms)` when `ms` is not negative: a task that finishes
 * with the next value, or none once the channel is closed and empty, or the timeout. `r` is a
 * new task with room for the result. */
static uni_task *uni_chan_recv(uni_chan *c, uni_recv *r, int64_t ms) {
    uni_loop_only("an async receive");
    uni_task *t = &r->hdr;
    t->give_back = true;
    pthread_mutex_lock(&c->mu);
    /* The task keeps the channel until its value is taken or given back. */
    t->aux = uni_chan_inc(c);
    t->on_take = uni_chan_recv_taken;
    if (c->len > 0 || uni_chan_ended(c) || ms == 0) {
        if (c->len > 0 || uni_chan_ended(c)) uni_chan_pop_to(c, r);
        else r->expire(r);
        pthread_mutex_unlock(&c->mu);
        uni_task_finish(t);
        return t;
    }
    t->on_cancel = uni_chan_cancel_recv;
    t->wake = true;
    uni_chan_add_waiter(c, r);
    /* The timer heap belongs to the event loop, which is this thread: a value that arrives
     * meanwhile is finished there too, after this. */
    if (ms > 0) uni_timer_add(t, ms, uni_chan_recv_expired);
    pthread_mutex_unlock(&c->mu);
    return t;
}

/* ---------- select ---------- */

/* `select` in async code: the first of `n` tasks that has finished, in the order written, or -1
 * once each will wake `me` when it does. */
static int uni_select_await(uni_task **ts, int n, uni_task *me) {
    for (int i = 0; i < n; i++) {
        if (ts[i]->done) {
            for (int j = 0; j < n; j++) ts[j]->waiter = NULL;
            /* A `select` that finds an arm finished every time never lets the event loop
             * run, so what other tasks and threads finished would never reach their tasks:
             * one that may be about to give a value back, or close a channel this one waits
             * on. As an `await` does, every so often it yields once. */
            if (__builtin_expect(uni_yield_due(me), 0)) {
                uni_ready(me);
                return -1;
            }
            ts[i]->awaited = true;
            return i;
        }
    }
    uni_streak = 0;
    for (int i = 0; i < n; i++) ts[i]->waiter = me;
    me->waited = true;
    return -1;
}

/* A cancelled task at a `select`: whether it stops there. As at an `await`, it goes on when one
 * of the tasks has already finished, so that value is not lost; the `await` in the arm that
 * wins then takes it, and the task stops at the `await` after that. A finished channel receive
 * does not count: its value goes back to the channel. */
static bool uni_select_stops(uni_task *t, uni_task **ts, int n) {
    if (!t->cancel_seen) {
        /* Not past one a panic stopped (`uni_contain`), which has no value to give. */
        for (int i = 0; i < n; i++) {
            if (ts[i]->panicked) return true;
        }
        for (int i = 0; i < n; i++) {
            if (ts[i]->done && !ts[i]->give_back) return false;
        }
    }
    return true;
}

/* `select` outside async code: arm `i` receives from `chans[i]` into `arms[i]`. Waits for the
 * first value (or close) in any of them, or for `ms` milliseconds when `ms` is not negative.
 * Returns the arm that won, or `n` when the time ran out. A value is only ever taken by the arm
 * that wins, so the others leave their channels as they were. */
static int uni_select_blocking(uni_chan **chans, uni_recv **arms, int n, int64_t ms) {
    int64_t deadline = uni_deadline_after(uni_now_ms(), ms);
    uni_select s;
    pthread_mutex_init(&s.mu, NULL);
    uni_cond_init(&s.cv);
    s.won = -1;
    int listed = 0;
    for (int i = 0; i < n; i++) {
        uni_chan *c = chans[i];
        arms[i]->sel = &s;
        arms[i]->arm = i;
        pthread_mutex_lock(&c->mu);
        pthread_mutex_lock(&s.mu);
        bool over = s.won >= 0;
        if (!over && (c->len > 0 || uni_chan_ended(c))) {
            s.won = i;
            uni_chan_pop_to(c, arms[i]);
            over = true;
        }
        pthread_mutex_unlock(&s.mu);
        if (!over) {
            uni_chan_add_waiter(c, arms[i]);
            listed = i + 1;
        }
        pthread_mutex_unlock(&c->mu);
        if (over) break;
    }
    /* A worker that waits for what other jobs send is counted, so the pool can grow (see
     * `uni_worker_wait_begin`). */
    pthread_mutex_lock(&s.mu);
    bool counted = false;
    if (s.won < 0 && uni_is_worker) {
        pthread_mutex_unlock(&s.mu);
        uni_worker_wait_begin();
        counted = true;
        pthread_mutex_lock(&s.mu);
    }
    while (s.won < 0) {
        if (ms < 0) pthread_cond_wait(&s.cv, &s.mu);
        else if (!uni_cond_wait_until(&s.cv, &s.mu, deadline)) s.won = n;
    }
    int won = s.won;
    pthread_mutex_unlock(&s.mu);
    if (counted) uni_worker_wait_end();
    /* No channel may reach an arm once this returns. */
    for (int i = 0; i < listed; i++) {
        pthread_mutex_lock(&chans[i]->mu);
        uni_chan_remove_waiter(chans[i], arms[i]);
        pthread_mutex_unlock(&chans[i]->mu);
    }
    pthread_mutex_destroy(&s.mu);
    pthread_cond_destroy(&s.cv);
    return won;
}

/* ---------- a panic that fails one request ---------- */

/* An HTTP server hands each request's task to `uni_contain` (`sys.contain_panic` in
 * std/http.uni). A panic on the main thread in that task, or in a task started under it, then
 * fails the request instead of ending the program. The event loop's `setjmp` is gone back to
 * (`uni_run_loop`); the task that panicked stops where it was, and what its frame and the
 * synchronous calls it was in held is not freed, since how far they got is not known; the
 * locks and holds those calls took are given back; the request's task is cancelled as
 * `cancel()` does, freeing what the tasks waiting under it hold; and whoever awaits it gets
 * the response `fallback` writes. SPEC.md section 7 says which panics stay fatal. */
UNI_GLOBAL uni_task **uni_guards;
UNI_GLOBAL int64_t uni_guard_count, uni_guard_cap, uni_guard_seq;
/* Set while the loop cleans up after a contained panic: a panic then ends the program. */
UNI_GLOBAL bool uni_containing;
UNI_GLOBAL uni_task *uni_contained_task, *uni_contained_request;

static void uni_guard_release(uni_task *t) {
    int64_t i = t->guard_at - 1;
    uni_task *last = uni_guards[--uni_guard_count];
    uni_guards[i] = last;
    last->guard_at = i + 1;
    t->guard_at = 0;
}

/* A panic is contained when it happened in an async function's poll that the event loop
 * started, on the main thread, under a request whose task has not finished, outside a
 * cancellation (where a poll may run inside another), a `drop` and a function C called, and
 * while the thread's holds are all known. */
static void uni_contain_check(void) {
    uni_task *t = uni_polling;
    if (!uni_loop_at || uni_containing || !t || t->cancelled || !t->guard || uni_no_contain || uni_holds_lost) return;
    for (int64_t i = 0; i < uni_guard_count; i++) {
        uni_task *g = uni_guards[i];
        if (g->guard != t->guard) continue;
        if (g->done || g->cancelled) return;
        uni_contained_task = t;
        uni_contained_request = g;
        longjmp(uni_loop_at->jb, 1);
    }
}

/* Back in the loop after a contained panic. */
static void uni_contained(uni_loop_mark *m) {
    uni_task *t = uni_contained_task, *g = uni_contained_request;
    uni_containing = true;
    uni_polling = NULL;
    t->running = false;
    uni_unlock_to(m->nheld);
    while (uni_nholds > m->nholds) {
        uni_nholds--;
        *uni_holds[uni_nholds] -= uni_hold_by[uni_nholds];
    }
    if (t == g) {
        /* The request's own task: it finishes with the fallback as its result. */
        t->failed = true;
        t->result_taken = true;
        uni_task_finish(t);
    } else {
        t->panicked = true;
        t->result_taken = true;
        uni_task_finish(t);
        uni_task *w = g->waiter;
        g->failed = true;
        uni_task_cancel(g);
        /* Cancelling forgets who waits; the request's awaiter still takes the fallback. */
        if (!g->done) g->waiter = w;
        else if (w) uni_ready(w);
    }
    uni_containing = false;
}

/* `sys.contain_panic(task, fallback)`, on a task that has not run yet. */
static void uni_contain(uni_task *t, void (*fallback)(void *)) {
    if (!t->poll || t->guard_at) return;
    if (uni_guard_count == uni_guard_cap) uni_grow((void **)&uni_guards, &uni_guard_cap, uni_guard_count + 1, sizeof *uni_guards);
    t->guard = ++uni_guard_seq;
    t->fallback = fallback;
    t->on_release = uni_guard_release;
    uni_guards[uni_guard_count++] = t;
    t->guard_at = uni_guard_count;
    uni_panic_hook = uni_contain_check;
    uni_loop_contained = uni_contained;
}
