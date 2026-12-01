/* `Mutex<T>` and `Channel<T>`: included only in programs that use them, after the async runtime.
 *
 * Both are handles with an atomic count, so they may be copied into any thread. The value of a
 * mutex lives right after its header; a channel holds its values in a ring buffer. Neither knows
 * the type it holds: the generated code passes its size and how to drop it. */

/* ---------- Mutex<T> ---------- */

typedef struct uni_mutex {
    int64_t strong;
    pthread_mutex_t mu;
    void (*drop)(void *);
    _Alignas(16) unsigned char value[];
} uni_mutex;

/* The mutexes this thread holds, so that locking one twice is a panic instead of a hang. */
UNI_GLOBAL _Thread_local uni_mutex *uni_held[16];
UNI_GLOBAL _Thread_local int uni_nheld;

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

/* `m.lock()`: waits for the mutex and gives the value; released by `uni_unlock_to` when the
 * statement ends. */
static void *uni_mutex_lock(uni_mutex *m, int line, int col) {
    for (int i = 0; i < uni_nheld; i++) {
        if (uni_held[i] == m) uni_trap(line, col, "this thread already holds this mutex");
    }
    if (uni_nheld == (int)(sizeof uni_held / sizeof *uni_held)) uni_trap(line, col, "too many mutexes held at once");
    pthread_mutex_lock(&m->mu);
    uni_held[uni_nheld++] = m;
    return m->value;
}

static int uni_lock_mark(void) {
    return uni_nheld;
}

static void uni_unlock_to(int mark) {
    while (uni_nheld > mark) pthread_mutex_unlock(&uni_held[--uni_nheld]->mu);
}

static void uni_unlock_cleanup(int *mark) {
    uni_unlock_to(*mark);
}

/* ---------- Channel<T> ---------- */

typedef struct uni_chan {
    int64_t strong;
    pthread_mutex_t mu;
    pthread_cond_t cv;
    size_t esize;
    void (*drop)(void *);
    /* Gives an async receive its result: the value at `e`, moved, or none when `e` is NULL. */
    void (*deliver)(uni_task *, void *e);
    unsigned char *buf;
    int64_t head, len, cap;
    uni_task *waiters_head, *waiters_tail;
    bool closed;
} uni_chan;

static uni_chan *uni_chan_new(size_t esize, void (*drop)(void *), void (*deliver)(uni_task *, void *)) {
    uni_chan *c = (uni_chan *)uni_alloc_zeroed(1, sizeof(uni_chan));
    c->strong = 1;
    pthread_mutex_init(&c->mu, NULL);
    pthread_cond_init(&c->cv, NULL);
    c->esize = esize;
    c->drop = drop;
    c->deliver = deliver;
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

/* Hands a finished async receive to the event loop, from any thread. On the loop's own thread
 * the receiving task is simply made ready, without a lock or a write to the wake pipe. */
static void uni_chan_wake(uni_task *t) {
    if (uni_is_loop) {
        uni_task_finish(t);
        return;
    }
    pthread_mutex_lock(&uni_mu);
    t->next = uni_done_head;
    uni_done_head = t;
    __atomic_add_fetch(&uni_wakes_pending, 1, __ATOMIC_RELEASE);
    pthread_cond_signal(&uni_done_cv);
    uni_wake_loop();
    pthread_mutex_unlock(&uni_mu);
}

static uni_task *uni_chan_take_waiter(uni_chan *c) {
    uni_task *w = c->waiters_head;
    if (w) {
        c->waiters_head = w->next;
        if (!c->waiters_head) c->waiters_tail = NULL;
        w->next = NULL;
    }
    return w;
}

/* `ch.send(value)`: never waits. The value at `e` is moved into the channel. */
static void uni_chan_send(uni_chan *c, void *e, int line, int col) {
    pthread_mutex_lock(&c->mu);
    if (c->closed) {
        pthread_mutex_unlock(&c->mu);
        uni_trap(line, col, "send on a closed channel");
    }
    uni_task *w = uni_chan_take_waiter(c);
    if (w) {
        c->deliver(w, e);
        pthread_mutex_unlock(&c->mu);
        uni_chan_wake(w);
        return;
    }
    uni_chan_push(c, e);
    pthread_cond_signal(&c->cv);
    pthread_mutex_unlock(&c->mu);
}

/* `ch.close()`: receivers get what is left, then none. */
static void uni_chan_close(uni_chan *c) {
    pthread_mutex_lock(&c->mu);
    c->closed = true;
    uni_task *w = c->waiters_head;
    c->waiters_head = c->waiters_tail = NULL;
    pthread_cond_broadcast(&c->cv);
    pthread_mutex_unlock(&c->mu);
    while (w) {
        uni_task *next = w->next;
        w->next = NULL;
        c->deliver(w, NULL);
        uni_chan_wake(w);
        w = next;
    }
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
    while (c->len == 0 && !c->closed) {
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

/* A cancelled receive that is still waiting leaves the channel's queue and finishes. */
static void uni_chan_cancel_recv(uni_task *t) {
    uni_chan *c = (uni_chan *)t->aux;
    pthread_mutex_lock(&c->mu);
    bool found = false;
    for (uni_task **p = &c->waiters_head, *prev = NULL; *p; prev = *p, p = &(*p)->next) {
        if (*p == t) {
            *p = t->next;
            if (c->waiters_tail == t) c->waiters_tail = prev;
            found = true;
            break;
        }
    }
    pthread_mutex_unlock(&c->mu);
    if (found) {
        t->aux = NULL;
        uni_chan_drop(&c);
        uni_task_finish(t);
    }
}

/* A value an async receive got and nobody took, because the task waiting for it was cancelled
 * or the receive dropped, goes back to the channel, ahead of the others. */
static void uni_chan_unrecv(uni_chan *c, void *e) {
    pthread_mutex_lock(&c->mu);
    uni_task *w = uni_chan_take_waiter(c);
    if (w) {
        c->deliver(w, e);
        pthread_mutex_unlock(&c->mu);
        uni_chan_wake(w);
        return;
    }
    uni_chan_push_front(c, e);
    pthread_cond_signal(&c->cv);
    pthread_mutex_unlock(&c->mu);
}

static void uni_chan_recv_release(uni_task *t) {
    uni_chan *c = (uni_chan *)t->aux;
    t->aux = NULL;
    if (c) uni_chan_drop(&c);
}

/* `ch.receive()`: a task that finishes with the next value, or none once the channel is closed
 * and empty. `t` is a new task with room for the result; `tmp` has room for one value. */
static uni_task *uni_chan_recv(uni_chan *c, uni_task *t, void *tmp) {
    pthread_mutex_lock(&c->mu);
    /* The task keeps the channel until its value is taken or given back. */
    t->aux = uni_chan_inc(c);
    if (c->len > 0 || c->closed) {
        bool got = c->len > 0;
        if (got) uni_chan_pop(c, tmp);
        c->deliver(t, got ? tmp : NULL);
        pthread_mutex_unlock(&c->mu);
        uni_task_finish(t);
        return t;
    }
    t->on_cancel = uni_chan_cancel_recv;
    t->wake = true;
    if (c->waiters_tail) c->waiters_tail->next = t;
    else c->waiters_head = t;
    c->waiters_tail = t;
    pthread_mutex_unlock(&c->mu);
    return t;
}
