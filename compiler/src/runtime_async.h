/* The Uni async runtime: included only in programs that use `async`, `spawn` or `time`.
 *
 * One event loop on the main thread runs every `async fn` as a state machine; `spawn` runs
 * closures on a pool of worker threads. A task is finished when its poll function returns 1. */
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <time.h>
#include <unistd.h>

typedef struct uni_task uni_task;
struct uni_task {
    int (*poll)(uni_task *);       /* async functions; NULL for timers and worker jobs */
    void (*drop_result)(void *);   /* frees a result nobody took */
    void (*run_job)(uni_task *);   /* worker jobs: runs on a worker thread */
    void (*drop_job)(uni_task *);  /* worker jobs: frees the closure */
    void *result;
    uni_task *waiter;              /* the task awaiting this one */
    uni_task *next;                /* ready queue, job queue or completion list */
    int64_t deadline;              /* timers: milliseconds on the monotonic clock */
    int64_t seq;                   /* timers: first in, first out among equal deadlines */
    int64_t heap_at;               /* timers: 1 + index in `uni_timers`, or 0 */
    void (*on_timer)(uni_task *);  /* timers: runs at the deadline instead of finishing it */
    void *aux;                     /* channel receives: the channel */
    void (*on_cancel)(uni_task *); /* tasks that wait outside the event loop */
    void (*on_release)(uni_task *);/* runs when the last reference goes, before the task is freed */
    int64_t detached_at;           /* detached tasks: index in `uni_detached` */
    int state;                     /* async functions: where to resume */
    int refs;                      /* the handle and the scheduler */
    bool done, cancelled, result_taken, queued;
    bool wake;                     /* finished by another task or thread, not a worker job */
    bool job_done;                 /* worker jobs: the closure has returned (under `uni_mu`) */
    bool detached;                 /* runs on with no handle; its result is dropped */
    bool running;                  /* async functions: its poll function is on the stack */
    bool awaited;                  /* an `await` of it went on after it finished */
    bool cancel_seen;              /* cancelled, and went on past an `await` that had finished */
};

UNI_GLOBAL uni_task *uni_ready_head, *uni_ready_tail;
UNI_GLOBAL uni_task **uni_timers;
UNI_GLOBAL int64_t uni_timer_count, uni_timer_cap, uni_timer_seq;
UNI_GLOBAL int64_t uni_jobs_pending;
UNI_GLOBAL int64_t uni_wakes_pending; /* atomic: finished receives not yet taken by the loop */
/* Detached tasks that have not finished, so that they are cancelled when `main` ends. */
UNI_GLOBAL uni_task **uni_detached;
UNI_GLOBAL int64_t uni_detached_count, uni_detached_cap;

UNI_GLOBAL pthread_mutex_t uni_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);
UNI_GLOBAL pthread_cond_t uni_work_cv UNI_INIT(PTHREAD_COND_INITIALIZER);
UNI_GLOBAL pthread_cond_t uni_done_cv UNI_INIT(PTHREAD_COND_INITIALIZER);
UNI_GLOBAL uni_task *uni_jobs_head, *uni_jobs_tail, *uni_done_head;
UNI_GLOBAL int uni_workers;

/* The event loop sleeps in `poll()`; a byte written here wakes it from another thread. */
UNI_GLOBAL int uni_wake_fds[2] UNI_INIT({-1, -1});

static void uni_wake_loop(void) {
    int fd = __atomic_load_n(&uni_wake_fds[1], __ATOMIC_ACQUIRE);
    if (fd >= 0) {
        char c = 1;
        ssize_t n = write(fd, &c, 1);
        (void)n;
    }
}

static int64_t uni_now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static void uni_sleep_blocking(int64_t ms) {
    if (ms <= 0) return;
#ifdef UNI_DEV
    /* A sleeping program can take new code: it wakes now and then to look. */
    while (ms > 0) {
        uni_dev_poll(NULL, 0, NULL, 0);
        int64_t part = ms > 25 ? 25 : ms;
        struct timespec slice = {0, (long)part * 1000000};
        while (nanosleep(&slice, &slice) != 0) {}
        ms -= part;
    }
    return;
#endif
    struct timespec ts = {(time_t)(ms / 1000), (long)(ms % 1000) * 1000000};
    while (nanosleep(&ts, &ts) != 0) {}
}

static void uni_ready(uni_task *t) {
    if (t->queued || t->done) return;
    t->queued = true;
    t->next = NULL;
    if (uni_ready_tail) uni_ready_tail->next = t;
    else uni_ready_head = t;
    uni_ready_tail = t;
}

static uni_task *uni_pop_ready(void) {
    uni_task *t = uni_ready_head;
    if (!t) return NULL;
    uni_ready_head = t->next;
    if (!uni_ready_head) uni_ready_tail = NULL;
    t->queued = false;
    return t;
}

/* Atomic, because `wait()` on a worker thread may drop a handle while the loop drops its own. */
static void uni_task_release(uni_task *t) {
    if (__atomic_sub_fetch(&t->refs, 1, __ATOMIC_ACQ_REL) == 0) {
        if (t->on_release) t->on_release(t);
        free(t);
    }
}

static void uni_detached_remove(uni_task *t) {
    uni_task *last = uni_detached[--uni_detached_count];
    uni_detached[t->detached_at] = last;
    last->detached_at = t->detached_at;
}

/* Takes a task out of the ready queue. */
static void uni_unready(uni_task *t) {
    uni_task *prev = NULL;
    for (uni_task *x = uni_ready_head; x; prev = x, x = x->next) {
        if (x == t) {
            if (prev) prev->next = t->next;
            else uni_ready_head = t->next;
            if (uni_ready_tail == t) uni_ready_tail = prev;
            break;
        }
    }
    t->queued = false;
}

static void uni_timer_remove(uni_task *t);

/* Marks a task finished, wakes whoever awaits it, and drops the scheduler's reference. A task
 * cancelled while it ran can finish while it is in the ready queue, and leaves it; one that
 * finished before its time limit leaves the timers. */
static void uni_task_finish(uni_task *t) {
    if (t->queued) uni_unready(t);
    if (t->heap_at) uni_timer_remove(t);
    t->done = true;
    bool listed = t->detached && t->poll;
    if (listed) uni_detached_remove(t);
    /* Nobody takes the result of a detached task, or of a cancelled one that returned. */
    if (((t->detached && !t->cancelled) || (t->poll && t->cancelled)) && !t->result_taken && t->drop_result) {
        t->result_taken = true;
        t->drop_result(t->result);
    }
    uni_task *w = t->waiter;
    t->waiter = NULL;
    if (w) uni_ready(w);
    uni_task_release(t);
    if (listed) uni_task_release(t);
}

/* A new task. An async function's frame starts in the ready queue. */
static uni_task *uni_task_new(size_t size, int (*poll)(uni_task *)) {
    uni_task *t = (uni_task *)uni_alloc_zeroed(1, size);
    t->poll = poll;
    t->refs = 2;
    if (poll) uni_ready(t);
    return t;
}

/* `await`: 1 if `t` has finished; otherwise `me` is woken when it does. */
static int uni_task_await(uni_task *t, uni_task *me) {
    if (t->done) {
        t->awaited = true;
        return 1;
    }
    t->waiter = me;
    return 0;
}

/* A cancelled task at an `await`: whether it stops there. It goes on once, to take the value of
 * a task that had already finished, so that value is never lost; it stops at the next one. */
static bool uni_task_stops(uni_task *t, uni_task *aw) {
    if (aw->done && !t->cancel_seen) {
        t->cancel_seen = true;
        return false;
    }
    return true;
}

static void *uni_task_take(uni_task *t) {
    t->result_taken = true;
    return t->result;
}

/* An async function's poll, from the loop or from a cancellation. */
static void uni_task_step(uni_task *t) {
    t->running = true;
    int finished = t->poll(t);
    t->running = false;
    if (finished) uni_task_finish(t);
}

/* Cancellation: an async function runs once more, stopping at the `await` where it waits and
 * freeing what it holds, at once when it is waiting, so the task it waits for is cleaned up
 * before the task that waits for it; a timer stops counting when it fires; a worker job
 * cannot be interrupted, so its result is thrown away when it arrives. */
static void uni_task_cancel(uni_task *t) {
    if (t->done || t->cancelled) return;
    t->cancelled = true;
    t->waiter = NULL;
    if (t->poll) {
        /* A task that is running, or about to, stops at its next `await` instead. */
        if (t->running || t->queued) uni_ready(t);
        else uni_task_step(t);
    } else if (t->on_cancel) {
        t->on_cancel(t);
    }
}

/* Dropping a handle cancels a task that has not finished. */
static void uni_task_drop(uni_task **p) {
    uni_task *t = *p;
    if (!t) return;
    *p = NULL;
    t->waiter = NULL;
    if (!t->done) uni_task_cancel(t);
    else if (!t->result_taken && t->drop_result) t->drop_result(t->result);
    uni_task_release(t);
}

/* ---------- timers ---------- */

static bool uni_timer_before(uni_task *a, uni_task *b) {
    return a->deadline < b->deadline || (a->deadline == b->deadline && a->seq < b->seq);
}

static void uni_timer_set(int64_t i, uni_task *t) {
    uni_timers[i] = t;
    t->heap_at = i + 1;
}

static void uni_timer_up(int64_t i) {
    while (i > 0 && uni_timer_before(uni_timers[i], uni_timers[(i - 1) / 2])) {
        uni_task *x = uni_timers[i];
        uni_timer_set(i, uni_timers[(i - 1) / 2]);
        uni_timer_set((i - 1) / 2, x);
        i = (i - 1) / 2;
    }
}

static void uni_timer_down(int64_t i) {
    for (;;) {
        int64_t l = 2 * i + 1, r = l + 1, m = i;
        if (l < uni_timer_count && uni_timer_before(uni_timers[l], uni_timers[m])) m = l;
        if (r < uni_timer_count && uni_timer_before(uni_timers[r], uni_timers[m])) m = r;
        if (m == i) break;
        uni_task *x = uni_timers[i];
        uni_timer_set(i, uni_timers[m]);
        uni_timer_set(m, x);
        i = m;
    }
}

static void uni_timer_push(uni_task *t) {
    if (uni_timer_count == uni_timer_cap) uni_grow((void **)&uni_timers, &uni_timer_cap, uni_timer_count + 1, sizeof *uni_timers);
    int64_t i = uni_timer_count++;
    uni_timer_set(i, t);
    uni_timer_up(i);
}

/* Takes a timer out of the heap, wherever it is in it. */
static void uni_timer_remove(uni_task *t) {
    int64_t i = t->heap_at - 1;
    t->heap_at = 0;
    uni_task *last = uni_timers[--uni_timer_count];
    if (last == t) return;
    uni_timer_set(i, last);
    uni_timer_up(i);
    uni_timer_down(last->heap_at - 1);
}

static uni_task *uni_timer_pop(void) {
    uni_task *top = uni_timers[0];
    uni_timer_remove(top);
    return top;
}

/* A timer whose deadline has come: it finishes, or runs its own `on_timer`. */
static void uni_timer_fire(uni_task *t) {
    if (t->on_timer) t->on_timer(t);
    else uni_task_finish(t);
}

/* A cancelled timer stops counting at once. */
static void uni_timer_cancel(uni_task *t) {
    if (t->heap_at) uni_timer_remove(t);
    uni_task_finish(t);
}

/* Puts a task among the timers, due in `ms` milliseconds; `on_timer` runs then (NULL: it
 * finishes). Only the event loop's thread uses the timers. */
static void uni_timer_add(uni_task *t, int64_t ms, void (*on_timer)(uni_task *)) {
    t->deadline = uni_now_ms() + (ms > 0 ? ms : 0);
    t->seq = uni_timer_seq++;
    t->on_timer = on_timer;
    uni_timer_push(t);
}

/* `time.sleep(ms)`: a task that finishes after `ms` milliseconds. */
static uni_task *uni_sleep(int64_t ms) {
    uni_task *t = uni_task_new(sizeof(uni_task), NULL);
    t->on_cancel = uni_timer_cancel;
    uni_timer_add(t, ms, NULL);
    return t;
}

/* ---------- worker threads ---------- */

UNI_GLOBAL _Thread_local bool uni_is_worker;

static void *uni_worker_main(void *arg) {
    (void)arg;
    uni_is_worker = true;
    pthread_mutex_lock(&uni_mu);
    for (;;) {
        while (!uni_jobs_head) pthread_cond_wait(&uni_work_cv, &uni_mu);
        uni_task *j = uni_jobs_head;
        uni_jobs_head = j->next;
        if (!uni_jobs_head) uni_jobs_tail = NULL;
        pthread_mutex_unlock(&uni_mu);
        j->run_job(j);
        pthread_mutex_lock(&uni_mu);
        j->job_done = true;
        j->next = uni_done_head;
        uni_done_head = j;
        pthread_cond_broadcast(&uni_done_cv);
        uni_wake_loop();
    }
    return NULL;
}

/* `spawn`: queues a job for the worker pool, which starts on first use with one thread per core. */
static void uni_job_submit(uni_task *j) {
    pthread_mutex_lock(&uni_mu);
    if (uni_workers == 0) {
        long n = sysconf(_SC_NPROCESSORS_ONLN);
        if (n < 1) n = 1;
        for (long i = 0; i < n; i++) {
            pthread_t th;
            if (pthread_create(&th, NULL, uni_worker_main, NULL) == 0) {
                pthread_detach(th);
                uni_workers++;
            }
        }
        if (uni_workers == 0) {
            fputs("panic: cannot start a worker thread\n", stderr);
            exit(101);
        }
    }
    j->next = NULL;
    if (uni_jobs_tail) uni_jobs_tail->next = j;
    else uni_jobs_head = j;
    uni_jobs_tail = j;
    uni_jobs_pending++;
    pthread_cond_signal(&uni_work_cv);
    pthread_mutex_unlock(&uni_mu);
}

static void uni_take_completions(void) {
    pthread_mutex_lock(&uni_mu);
    uni_task *d = uni_done_head;
    uni_done_head = NULL;
    pthread_mutex_unlock(&uni_mu);
    while (d) {
        uni_task *next = d->next;
        if (d->wake) __atomic_sub_fetch(&uni_wakes_pending, 1, __ATOMIC_RELAXED);
        else uni_jobs_pending--;
        if (d->cancelled && d->drop_result) d->drop_result(d->result);
        if (d->drop_job) d->drop_job(d);
        uni_task_finish(d);
        d = next;
    }
}

/* `task.detach()`: the task runs to the end with nobody waiting for it. */
static void uni_task_detach(uni_task *t) {
    t->waiter = NULL;
    if (t->done) {
        if (!t->result_taken && t->drop_result) {
            t->result_taken = true;
            t->drop_result(t->result);
        }
        uni_task_release(t);
        return;
    }
    t->detached = true;
    if (!t->poll) {
        uni_task_release(t);
        return;
    }
    /* An async function's task is listed, keeping the reference the handle had, so that it can
     * be cancelled when `main` ends. */
    if (uni_detached_count == uni_detached_cap) uni_grow((void **)&uni_detached, &uni_detached_cap, uni_detached_count + 1, sizeof *uni_detached);
    t->detached_at = uni_detached_count;
    uni_detached[uni_detached_count++] = t;
}

/* When `main` has finished: cancels the detached tasks still running. */
static bool uni_cancel_detached(void) {
    int64_t n = 0;
    for (int64_t i = 0; i < uni_detached_count; i++) {
        if (!uni_detached[i]->cancelled) n++;
    }
    if (n == 0) return false;
    uni_task **snap = (uni_task **)uni_alloc(sizeof *snap * (size_t)n);
    int64_t k = 0;
    for (int64_t i = 0; i < uni_detached_count; i++) {
        uni_task *t = uni_detached[i];
        if (!t->cancelled) {
            __atomic_add_fetch(&t->refs, 1, __ATOMIC_RELAXED);
            snap[k++] = t;
        }
    }
    for (int64_t i = 0; i < k; i++) {
        uni_task_cancel(snap[i]);
        uni_task_release(snap[i]);
    }
    free(snap);
    return true;
}

/* `task.wait()`, outside async code: blocks until a spawned job has returned. Its result is
 * then taken by the caller, and the handle given up. */
static void uni_task_wait(uni_task *t, int line, int col) {
    if (!t->run_job) uni_trap(line, col, "`wait()` works on tasks from `spawn`");
    pthread_mutex_lock(&uni_mu);
    while (!t->job_done) pthread_cond_wait(&uni_done_cv, &uni_mu);
    pthread_mutex_unlock(&uni_mu);
}

static void uni_task_wait_done(uni_task *t) {
    t->result_taken = true;
    uni_task_release(t);
    /* Outside a worker, nothing else frees finished jobs when no event loop runs. */
    if (!uni_is_worker) uni_take_completions();
}

static bool uni_task_is_done(uni_task *t) {
    if (t->done) return true;
    if (!t->run_job) return false;
    pthread_mutex_lock(&uni_mu);
    bool d = t->job_done;
    pthread_mutex_unlock(&uni_mu);
    return d;
}

/* ---------- waiting on sockets ---------- */

/* An operation on a socket, as a task. `attempt` tries it without waiting and returns 1 when it
 * has finished (successfully or not); otherwise it sets `events` to what it waits for. */
typedef struct uni_io uni_io;
struct uni_io {
    uni_task hdr;
    int fd;
    short events;
    int (*attempt)(uni_io *);
    void (*cleanup)(uni_io *);     /* frees what a cancelled operation holds */
    void (*expire)(uni_io *);      /* finishes it with a timeout error */
    int64_t deadline;              /* on the monotonic clock in milliseconds; 0 for none */
    int64_t slot;                  /* index in `uni_io_waiting`, or -1 */
};

UNI_GLOBAL uni_io **uni_io_waiting;
UNI_GLOBAL int64_t uni_io_count, uni_io_cap;

static void uni_io_unlist(uni_io *io) {
    if (io->slot < 0) return;
    uni_io *last = uni_io_waiting[--uni_io_count];
    uni_io_waiting[io->slot] = last;
    last->slot = io->slot;
    io->slot = -1;
}

static void uni_io_cancel(uni_task *t) {
    uni_io *io = (uni_io *)t;
    uni_io_unlist(io);
    if (io->cleanup) io->cleanup(io);
    uni_task_finish(t);
}

/* Starts an operation from async code: finished at once if it can be, else woken by the loop. */
static uni_task *uni_io_start(uni_io *io) {
    io->slot = -1;
    io->hdr.on_cancel = uni_io_cancel;
    if (io->attempt(io)) {
        uni_task_finish(&io->hdr);
        return &io->hdr;
    }
    if (uni_io_count == uni_io_cap) uni_grow((void **)&uni_io_waiting, &uni_io_cap, uni_io_count + 1, sizeof *uni_io_waiting);
    io->slot = uni_io_count;
    uni_io_waiting[uni_io_count++] = io;
    return &io->hdr;
}

/* The same operation outside the event loop: this thread waits in `poll()`. */
static void uni_io_block(uni_io *io) {
    while (!io->attempt(io)) {
        int timeout = -1;
        if (io->deadline) {
            int64_t left = io->deadline - uni_now_ms();
            if (left <= 0) {
                io->expire(io);
                return;
            }
            timeout = (int)(left > 1000000 ? 1000000 : left);
        }
        struct pollfd p = {io->fd, io->events, 0};
        while (poll(&p, 1, timeout) < 0 && errno == EINTR) {}
    }
}

/* The milliseconds until the first operation's deadline, or -1. */
static int uni_io_next_deadline(void) {
    int64_t first = 0;
    for (int64_t i = 0; i < uni_io_count; i++) {
        int64_t d = uni_io_waiting[i]->deadline;
        if (d && (!first || d < first)) first = d;
    }
    if (!first) return -1;
    int64_t left = first - uni_now_ms();
    return left <= 0 ? 0 : (int)(left > 1000000 ? 1000000 : left);
}

/* Sleeps until a socket is ready, another thread wakes the loop, a deadline passes or
 * `timeout_ms` passes (-1: no limit), then finishes the operations that can go on. */
UNI_GLOBAL struct pollfd *uni_io_fds;
UNI_GLOBAL uni_io **uni_io_snap;
UNI_GLOBAL int64_t uni_io_fds_cap, uni_io_snap_cap;
static void uni_io_wait(int timeout_ms) {
    int64_t n = uni_io_count + 1;
    if (n > uni_io_fds_cap) uni_grow((void **)&uni_io_fds, &uni_io_fds_cap, n, sizeof *uni_io_fds);
    if (n > uni_io_snap_cap) uni_grow((void **)&uni_io_snap, &uni_io_snap_cap, n, sizeof *uni_io_snap);
    struct pollfd *fds = uni_io_fds;
    uni_io **snap = uni_io_snap;
    int dl = uni_io_next_deadline();
    if (dl >= 0 && (timeout_ms < 0 || dl < timeout_ms)) timeout_ms = dl;
    fds[0] = (struct pollfd){uni_wake_fds[0], POLLIN, 0};
    for (int64_t i = 0; i < uni_io_count; i++) {
        snap[i] = uni_io_waiting[i];
        fds[i + 1] = (struct pollfd){snap[i]->fd, snap[i]->events, 0};
    }
    int64_t listed = uni_io_count;
    int got = poll(fds, (nfds_t)n, timeout_ms);
    if (got > 0) {
        if (fds[0].revents) {
            char buf[64];
            while (read(uni_wake_fds[0], buf, sizeof buf) > 0) {}
        }
        /* Finishing an operation only takes it off the list, so the snapshot stays valid. */
        for (int64_t i = 0; i < listed; i++) {
            uni_io *io = snap[i];
            if (fds[i + 1].revents && io->slot >= 0 && io->attempt(io)) {
                uni_io_unlist(io);
                uni_task_finish(&io->hdr);
            }
        }
    }
    int64_t now = uni_now_ms();
    for (int64_t i = 0; i < uni_io_count;) {
        uni_io *io = uni_io_waiting[i];
        if (io->deadline && io->deadline <= now) {
            uni_io_unlist(io);
            io->expire(io);
            uni_task_finish(&io->hdr);
        } else {
            i++;
        }
    }
}

/* ---------- the event loop ---------- */

#ifdef UNI_DEV
#define UNI_DEV_ASYNC 1
/* How many tasks other than the one running are still alive: waiting for time, for input
 * or output, for a worker thread, or to be run. `main` can be started again in new code
 * only when there are none, since each holds values laid out by the old code. */
UNI_UNUSED static int64_t uni_dev_tasks_alive(void) {
    int64_t n = uni_timer_count + uni_io_count + uni_jobs_pending + __atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE);
    for (uni_task *t = uni_ready_head; t; t = t->next) n++;
    return n;
}
/* The event loop is about to be abandoned and started again. */
UNI_UNUSED static void uni_dev_loop_reset(void) {
    int r = uni_wake_fds[0], w = __atomic_exchange_n(&uni_wake_fds[1], -1, __ATOMIC_ACQ_REL);
    uni_wake_fds[0] = -1;
    if (r >= 0) close(r);
    if (w >= 0) close(w);
}
#endif

static void uni_run(uni_task *main_task) {
    int p[2];
    if (pipe(p) == 0) {
        for (int i = 0; i < 2; i++) {
            fcntl(p[i], F_SETFL, fcntl(p[i], F_GETFL) | O_NONBLOCK);
            fcntl(p[i], F_SETFD, FD_CLOEXEC);
        }
        uni_wake_fds[0] = p[0];
        __atomic_store_n(&uni_wake_fds[1], p[1], __ATOMIC_RELEASE);
    }
    for (;;) {
        uni_task *t = uni_pop_ready();
        if (t) {
            if (!t->done && t->poll) uni_task_step(t);
            continue;
        }
        /* Once `main` is done the detached tasks are cancelled, and only cancelled tasks still
         * run, to free what they hold. */
        if (main_task->done) {
            if (uni_cancel_detached()) continue;
            break;
        }
        if (uni_jobs_pending || __atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) uni_take_completions();
        int64_t now = uni_now_ms();
        while (uni_timer_count && uni_timers[0]->deadline <= now) uni_timer_fire(uni_timer_pop());
        if (uni_ready_head || main_task->done) continue;
        if (!uni_timer_count && !uni_jobs_pending && !uni_io_count && !__atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) {
            fflush(stdout);
            fputs("panic: every task is waiting and nothing can wake them\n", stderr);
            exit(101);
        }
        pthread_mutex_lock(&uni_mu);
        bool arrived = uni_done_head != NULL;
        pthread_mutex_unlock(&uni_mu);
        if (arrived) continue;
        int timeout = -1;
        if (uni_timer_count) {
            int64_t wait = uni_timers[0]->deadline - uni_now_ms();
            timeout = wait > 0 ? (int)(wait > 1000000 ? 1000000 : wait) : 0;
        }
#ifdef UNI_DEV
        /* Nothing is running: a safe point to take new code. */
        uni_dev_poll(NULL, 0, NULL, 0);
        if (uni_ready_head) continue;
        if (timeout < 0 || timeout > 40) timeout = 40;
#endif
        uni_io_wait(timeout);
    }
    if (__atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) uni_take_completions();
    /* Timers nobody waits for any more. */
    while (uni_timer_count) uni_timer_fire(uni_timer_pop());
    free(uni_timers);
}
