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
#ifdef __linux__
#include <sys/epoll.h>
#define UNI_EPOLL 1
#endif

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
    void (*on_take)(uni_task *);   /* channel receives: runs when the value is taken */
    int64_t detached_at;           /* detached tasks: index in `uni_detached` */
    int64_t guard;                 /* the request it runs for (`uni_contain`), as the task that
                                      started it did; 0 for none */
    int64_t guard_at;              /* a request's own task: 1 + index in `uni_guards`, or 0 */
    void (*fallback)(void *);      /* a request's own task: writes the result of a failed one */
    int state;                     /* async functions: where to resume */
    int refs;                      /* the handle and the scheduler */
    bool done, cancelled, result_taken, queued;
    bool wake;                     /* finished by another task or thread, not a worker job */
    bool job_done;                 /* worker jobs: the closure has returned (under `uni_mu`) */
    bool detached;                 /* runs on with no handle; its result is dropped */
    bool running;                  /* async functions: its poll function is on the stack */
    bool awaited;                  /* an `await` of it went on after it finished */
    bool cancel_seen;              /* cancelled, and went on past an `await` that had finished */
    bool panicked;                 /* stopped by a panic it contained: it has no result */
    bool failed;                   /* a request's own task, cancelled because of such a panic */
};

/* The async function whose poll is running on this thread: the tasks it starts run for the
 * same request (`uni_contain`). */
UNI_GLOBAL _Thread_local uni_task *uni_polling;

UNI_GLOBAL uni_task *uni_ready_head, *uni_ready_tail;
UNI_GLOBAL uni_task **uni_timers;
UNI_GLOBAL int64_t uni_timer_count, uni_timer_cap, uni_timer_seq;
UNI_GLOBAL int64_t uni_jobs_pending;
UNI_GLOBAL int64_t uni_wakes_pending; /* atomic: finished receives not yet taken by the loop */
UNI_GLOBAL int64_t uni_tasks_live;    /* atomic: tasks allocated and not yet freed */
/* Detached tasks that have not finished, so that they are cancelled when `main` ends. */
UNI_GLOBAL uni_task **uni_detached;
UNI_GLOBAL int64_t uni_detached_count, uni_detached_cap;

UNI_GLOBAL pthread_mutex_t uni_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);
UNI_GLOBAL pthread_cond_t uni_work_cv UNI_INIT(PTHREAD_COND_INITIALIZER);
UNI_GLOBAL pthread_cond_t uni_done_cv UNI_INIT(PTHREAD_COND_INITIALIZER);
UNI_GLOBAL uni_task *uni_jobs_head, *uni_jobs_tail, *uni_done_head;
UNI_GLOBAL int uni_workers;
/* Workers waiting on another job (a blocking receive, `wait()`), under `uni_mu`. */
UNI_GLOBAL int uni_workers_waiting;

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
        __atomic_sub_fetch(&uni_tasks_live, 1, __ATOMIC_RELAXED);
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
    /* A request that failed gives its awaiter the response for that instead. */
    if (__builtin_expect(t->failed, 0)) {
        if (t->fallback) t->fallback(t->result);
        t->result_taken = false;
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
    __atomic_add_fetch(&uni_tasks_live, 1, __ATOMIC_RELAXED);
    t->poll = poll;
    t->refs = 2;
    if (uni_polling) t->guard = uni_polling->guard;
    if (poll) uni_ready(t);
    return t;
}

/* `await`: 1 if `t` has finished; otherwise `me` is woken when it does. */
/* An `await` or `wait()` of a task that a contained panic stopped (`uni_contain`): there is no
 * value to give, so the code waiting panics too. */
static UNI_NORETURN void uni_await_panicked(void) {
    fflush(stdout);
    bool color = uni_color_err();
    fputs(color ? "\x1b[1;31mpanic:\x1b[0m " : "panic: ", stderr);
    fputs("a task this one waits for was stopped by a panic\n", stderr);
    if (uni_test_active && uni_is_main) longjmp(uni_test_jmp, 1);
    if (uni_panic_hook && uni_is_main) uni_panic_hook();
    exit(101);
}

static int uni_task_await(uni_task *t, uni_task *me) {
    if (t->done) {
        if (__builtin_expect(t->panicked, 0)) uni_await_panicked();
        t->awaited = true;
        return 1;
    }
    t->waiter = me;
    return 0;
}

/* A cancelled task at an `await`: whether it stops there. It goes on once, to take the value of
 * a task that had already finished, so that value is never lost; it stops at the next one. */
static bool uni_task_stops(uni_task *t, uni_task *aw) {
    if (aw->done && !aw->panicked && !t->cancel_seen) {
        t->cancel_seen = true;
        return false;
    }
    return true;
}

static void *uni_task_take(uni_task *t) {
    t->result_taken = true;
    if (t->on_take) t->on_take(t);
    return t->result;
}

/* An async function's poll, from the loop or from a cancellation. */
static void uni_task_step(uni_task *t) {
    uni_task *outer = uni_polling;
    uni_polling = t;
    t->running = true;
    int finished = t->poll(t);
    t->running = false;
    uni_polling = outer;
    if (finished) uni_task_finish(t);
}

/* Cancellation: an async function runs once more, stopping at the `await` where it waits and
 * freeing what it holds, at once when it is waiting, so the task it waits for is cleaned up
 * before the task that waits for it; a timer stops counting at once; a worker job
 * cannot be interrupted, so its result is thrown away when it arrives. */
static void uni_task_cancel(uni_task *t) {
    if (t->done || t->cancelled) return;
    t->cancelled = true;
    t->waiter = NULL;
    if (t->poll) {
        /* A task that is running, or about to, stops at its next `await` instead. */
        if (t->running || t->queued) {
            uni_ready(t);
        } else {
            /* Freeing what it holds: a panic in a `drop` there is not contained. */
            uni_no_contain++;
            uni_task_step(t);
            uni_no_contain--;
        }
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
/* The thread running the event loop, while it runs it. */
UNI_GLOBAL _Thread_local bool uni_is_loop;

static void *uni_worker_main(void *arg) {
    (void)arg;
    uni_is_worker = true;
    uni_stack_guard();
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

/* One more worker thread; under `uni_mu`. */
static bool uni_worker_start(void) {
    pthread_t th;
    if (pthread_create(&th, NULL, uni_worker_main, NULL) != 0) return false;
    pthread_detach(th);
    uni_workers++;
    return true;
}

/* A worker is about to wait for something another job does: if every worker is waiting so and
 * jobs are queued, one more worker starts, so that jobs waiting on each other (consumers that
 * receive what queued producers will send) cannot take every thread and wait for ever. */
static void uni_worker_wait_begin(void) {
    if (!uni_is_worker) return;
    pthread_mutex_lock(&uni_mu);
    uni_workers_waiting++;
    if (uni_jobs_head && uni_workers_waiting >= uni_workers) uni_worker_start();
    pthread_mutex_unlock(&uni_mu);
}

static void uni_worker_wait_end(void) {
    if (!uni_is_worker) return;
    pthread_mutex_lock(&uni_mu);
    uni_workers_waiting--;
    pthread_mutex_unlock(&uni_mu);
}

/* `spawn`: queues a job for the worker pool, which starts on first use with one thread per core. */
static void uni_job_submit(uni_task *j) {
    pthread_mutex_lock(&uni_mu);
    if (uni_workers == 0) {
        long n = sysconf(_SC_NPROCESSORS_ONLN);
        if (n < 1) n = 1;
        for (long i = 0; i < n; i++) uni_worker_start();
        if (uni_workers == 0) {
            fputs("panic: cannot start a worker thread\n", stderr);
            exit(101);
        }
    } else if (uni_workers_waiting >= uni_workers) {
        uni_worker_start();
    }
    j->next = NULL;
    if (uni_jobs_tail) uni_jobs_tail->next = j;
    else uni_jobs_head = j;
    uni_jobs_tail = j;
    uni_jobs_pending++;
    pthread_cond_signal(&uni_work_cv);
    pthread_mutex_unlock(&uni_mu);
}

/* Receives finished on the loop's own thread, in order: taken with the others below, so a task
 * cancelled before then gives its value back to the channel just as it would if another thread
 * had sent it, but without the lock and the write to the wake pipe. */
UNI_GLOBAL uni_task *uni_local_head, *uni_local_tail;

static void uni_wake_local(uni_task *t) {
    t->next = NULL;
    if (uni_local_tail) uni_local_tail->next = t;
    else uni_local_head = t;
    uni_local_tail = t;
    __atomic_add_fetch(&uni_wakes_pending, 1, __ATOMIC_RELAXED);
}

static void uni_take_completions(void) {
    while (uni_local_head) {
        uni_task *d = uni_local_head;
        uni_local_head = d->next;
        if (!uni_local_head) uni_local_tail = NULL;
        __atomic_sub_fetch(&uni_wakes_pending, 1, __ATOMIC_RELAXED);
        if (d->cancelled && d->drop_result) d->drop_result(d->result);
        uni_task_finish(d);
    }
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
static void uni_run_loop(uni_task *until, bool top);

static void uni_task_wait(uni_task *t, int line, int col) {
    if (!t->run_job) {
        /* An async task: outside the event loop, on the main thread, the loop runs until it
         * finishes. Inside the loop it would run the loop again from one of its tasks. */
        if (uni_is_loop) uni_trap(line, col, "`wait()` on an async task cannot run while async code is running: write `await` in an async function");
        if (!uni_is_main) uni_trap(line, col, "`wait()` on an async task works only on the main thread, where async tasks run");
        if (!t->done) uni_run_loop(t, false);
        if (t->panicked) uni_await_panicked();
        return;
    }
    pthread_mutex_lock(&uni_mu);
    if (!t->job_done && uni_is_worker) {
        uni_workers_waiting++;
        if (uni_jobs_head && uni_workers_waiting >= uni_workers) uni_worker_start();
        while (!t->job_done) pthread_cond_wait(&uni_done_cv, &uni_mu);
        uni_workers_waiting--;
    }
    while (!t->job_done) pthread_cond_wait(&uni_done_cv, &uni_mu);
    pthread_mutex_unlock(&uni_mu);
}

static void uni_task_wait_done(uni_task *t) {
    t->result_taken = true;
    uni_task_release(t);
    /* On the main thread, nothing else frees finished jobs when no event loop runs. Only that
     * thread takes them: a worker, or a thread C started, leaves them to it. */
    if (uni_is_main) uni_take_completions();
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
    int64_t dl_at;                 /* index in `uni_io_deadlines`, or -1 */
    uni_io *fd_next;               /* the other operations waiting on the same descriptor */
    int watched_fd;                /* the descriptor it waits on in `uni_fdws`, or -1; `fd` may change */
};

UNI_GLOBAL uni_io **uni_io_waiting;
UNI_GLOBAL int64_t uni_io_count, uni_io_cap;
/* The waiting operations that have a deadline, as a heap ordered by it. */
UNI_GLOBAL uni_io **uni_io_deadlines;
UNI_GLOBAL int64_t uni_io_dl_count, uni_io_dl_cap;

static void uni_io_dl_set(int64_t i, uni_io *io) {
    uni_io_deadlines[i] = io;
    io->dl_at = i;
}

static void uni_io_dl_up(int64_t i) {
    uni_io *io = uni_io_deadlines[i];
    while (i > 0 && io->deadline < uni_io_deadlines[(i - 1) / 2]->deadline) {
        uni_io_dl_set(i, uni_io_deadlines[(i - 1) / 2]);
        i = (i - 1) / 2;
    }
    uni_io_dl_set(i, io);
}

static void uni_io_dl_down(int64_t i) {
    uni_io *io = uni_io_deadlines[i];
    for (;;) {
        int64_t l = 2 * i + 1, r = l + 1, m = l;
        if (l >= uni_io_dl_count) break;
        if (r < uni_io_dl_count && uni_io_deadlines[r]->deadline < uni_io_deadlines[l]->deadline) m = r;
        if (uni_io_deadlines[m]->deadline >= io->deadline) break;
        uni_io_dl_set(i, uni_io_deadlines[m]);
        i = m;
    }
    uni_io_dl_set(i, io);
}

static void uni_io_dl_remove(uni_io *io) {
    int64_t i = io->dl_at;
    if (i < 0) return;
    io->dl_at = -1;
    uni_io *last = uni_io_deadlines[--uni_io_dl_count];
    if (i == uni_io_dl_count) return;
    uni_io_dl_set(i, last);
    if (i > 0 && last->deadline < uni_io_deadlines[(i - 1) / 2]->deadline) uni_io_dl_up(i);
    else uni_io_dl_down(i);
}

#ifdef UNI_EPOLL
/* With epoll, the loop does not hand the kernel every waiting descriptor on each turn. Each
 * descriptor is registered once, for the events its operations wait for, and stays registered
 * after they finish: a connection that reads, writes and reads again changes nothing. A
 * registration is narrowed only when it reports an event nobody waits for. */
typedef struct {
    uni_io *head;      /* operations waiting on the descriptor */
    uint32_t mask;     /* the events it is registered for; 0 when it is not */
} uni_fdw;

UNI_GLOBAL int uni_epfd UNI_INIT(-1);
UNI_GLOBAL uni_fdw *uni_fdws;
UNI_GLOBAL int64_t uni_fdws_cap;

static uint32_t uni_fd_wanted(uni_fdw *w) {
    uint32_t m = 0;
    for (uni_io *x = w->head; x; x = x->fd_next) m |= (uint32_t)x->events;
    return m & (EPOLLIN | EPOLLOUT | EPOLLPRI);
}

static void uni_fd_register(int fd, uni_fdw *w, uint32_t mask) {
    if (mask == w->mask) return;
    struct epoll_event ev = {0};
    ev.events = mask;
    ev.data.fd = fd;
    if (mask == 0) {
        epoll_ctl(uni_epfd, EPOLL_CTL_DEL, fd, &ev);
    } else if (w->mask == 0) {
        if (epoll_ctl(uni_epfd, EPOLL_CTL_ADD, fd, &ev) != 0 && errno == EEXIST) epoll_ctl(uni_epfd, EPOLL_CTL_MOD, fd, &ev);
    } else if (epoll_ctl(uni_epfd, EPOLL_CTL_MOD, fd, &ev) != 0 && errno == ENOENT) {
        epoll_ctl(uni_epfd, EPOLL_CTL_ADD, fd, &ev);
    }
    w->mask = mask;
}

static void uni_fd_watch(uni_io *io) {
    int fd = io->fd;
    if (fd < 0 || uni_epfd < 0) return;
    if (fd >= uni_fdws_cap) {
        int64_t old = uni_fdws_cap;
        uni_grow((void **)&uni_fdws, &uni_fdws_cap, fd + 1, sizeof *uni_fdws);
        memset(uni_fdws + old, 0, (size_t)(uni_fdws_cap - old) * sizeof *uni_fdws);
    }
    uni_fdw *w = &uni_fdws[fd];
    io->fd_next = w->head;
    io->watched_fd = fd;
    w->head = io;
    uint32_t want = uni_fd_wanted(w);
    if (want & ~w->mask) uni_fd_register(fd, w, w->mask | want);
}

static void uni_fd_unwatch(uni_io *io) {
    int fd = io->watched_fd;
    io->watched_fd = -1;
    if (fd < 0 || fd >= uni_fdws_cap) return;
    for (uni_io **p = &uni_fdws[fd].head; *p; p = &(*p)->fd_next) {
        if (*p == io) {
            *p = io->fd_next;
            break;
        }
    }
    io->fd_next = NULL;
}
#endif

/* A descriptor is about to be closed: closing removes it from epoll, so the next descriptor
 * with its number starts unregistered. */
static void uni_fd_closing(int fd) {
#ifdef UNI_EPOLL
    if (fd >= 0 && fd < uni_fdws_cap) uni_fdws[fd].mask = 0;
#else
    (void)fd;
#endif
}

static void uni_io_unlist(uni_io *io) {
    if (io->slot < 0) return;
    uni_io *last = uni_io_waiting[--uni_io_count];
    uni_io_waiting[io->slot] = last;
    last->slot = io->slot;
    io->slot = -1;
    uni_io_dl_remove(io);
#ifdef UNI_EPOLL
    uni_fd_unwatch(io);
#endif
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
    io->dl_at = -1;
    io->watched_fd = -1;
    io->hdr.on_cancel = uni_io_cancel;
    if (io->attempt(io)) {
        uni_task_finish(&io->hdr);
        return &io->hdr;
    }
    if (uni_io_count == uni_io_cap) uni_grow((void **)&uni_io_waiting, &uni_io_cap, uni_io_count + 1, sizeof *uni_io_waiting);
    io->slot = uni_io_count;
    uni_io_waiting[uni_io_count++] = io;
    if (io->deadline) {
        if (uni_io_dl_count == uni_io_dl_cap) uni_grow((void **)&uni_io_deadlines, &uni_io_dl_cap, uni_io_dl_count + 1, sizeof *uni_io_deadlines);
        uni_io_dl_set(uni_io_dl_count++, io);
        uni_io_dl_up(uni_io_dl_count - 1);
    }
#ifdef UNI_EPOLL
    uni_fd_watch(io);
#endif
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
    if (!uni_io_dl_count) return -1;
    int64_t left = uni_io_deadlines[0]->deadline - uni_now_ms();
    return left <= 0 ? 0 : (int)(left > 1000000 ? 1000000 : left);
}

/* Operations whose deadline has passed fail with a timeout. */
static void uni_io_expire_due(void) {
    if (!uni_io_dl_count) return;
    int64_t now = uni_now_ms();
    while (uni_io_dl_count && uni_io_deadlines[0]->deadline <= now) {
        uni_io *io = uni_io_deadlines[0];
        uni_io_unlist(io);
        io->expire(io);
        uni_task_finish(&io->hdr);
    }
}

static void uni_wake_drain(void) {
    char buf[64];
    while (read(uni_wake_fds[0], buf, sizeof buf) > 0) {}
}

#ifdef UNI_EPOLL
/* Sleeps until a socket is ready, another thread wakes the loop, a deadline passes or
 * `timeout_ms` passes (-1: no limit), then finishes the operations that can go on. */
static void uni_io_wait(int timeout_ms) {
    int dl = uni_io_next_deadline();
    if (dl >= 0 && (timeout_ms < 0 || dl < timeout_ms)) timeout_ms = dl;
    struct epoll_event evs[256];
    int got = epoll_wait(uni_epfd, evs, 256, timeout_ms);
    for (int i = 0; i < got; i++) {
        int fd = evs[i].data.fd;
        uint32_t rev = evs[i].events;
        if (fd == uni_wake_fds[0]) {
            uni_wake_drain();
            continue;
        }
        if (fd < 0 || fd >= uni_fdws_cap) continue;
        uni_fdw *w = &uni_fdws[fd];
        uint32_t wanted = uni_fd_wanted(w);
        /* Finishing an operation only takes it off the list; the one after it stays valid. */
        for (uni_io *io = w->head, *next; io; io = next) {
            next = io->fd_next;
            if ((rev & ((uint32_t)io->events | EPOLLERR | EPOLLHUP)) && io->attempt(io)) {
                uni_io_unlist(io);
                uni_task_finish(&io->hdr);
            }
        }
        uint32_t now_wanted = uni_fd_wanted(w);
        if (wanted == 0 || (rev & ~wanted & (EPOLLIN | EPOLLOUT | EPOLLPRI))) uni_fd_register(fd, w, now_wanted);
        else if (now_wanted & ~w->mask) uni_fd_register(fd, w, w->mask | now_wanted);
    }
    uni_io_expire_due();
}
#else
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
        if (fds[0].revents) uni_wake_drain();
        /* Finishing an operation only takes it off the list, so the snapshot stays valid. */
        for (int64_t i = 0; i < listed; i++) {
            uni_io *io = snap[i];
            if (fds[i + 1].revents && io->slot >= 0 && io->attempt(io)) {
                uni_io_unlist(io);
                uni_task_finish(&io->hdr);
            }
        }
    }
    uni_io_expire_due();
}
#endif

/* With `UNI_RUNTIME_STATS=FILE` in the environment, the event loop writes what it holds to
 * FILE about once a second, replacing what was there: for watching a long-running program for
 * leaks (bench/load/soak.py reads it). */
UNI_GLOBAL char *uni_stats_path;
UNI_GLOBAL int64_t uni_stats_next;

static void uni_stats_write(int64_t now) {
    uni_stats_next = now + 1000;
    int64_t ready = 0;
    for (uni_task *t = uni_ready_head; t; t = t->next) ready++;
    char tmp[4096];
    snprintf(tmp, sizeof tmp, "%s.tmp", uni_stats_path);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    fprintf(f, "tasks=%lld timers=%lld io=%lld io_deadlines=%lld ready=%lld jobs=%lld wakes=%lld detached=%lld\n",
            (long long)__atomic_load_n(&uni_tasks_live, __ATOMIC_RELAXED), (long long)uni_timer_count, (long long)uni_io_count,
            (long long)uni_io_dl_count, (long long)ready, (long long)uni_jobs_pending,
            (long long)__atomic_load_n(&uni_wakes_pending, __ATOMIC_RELAXED), (long long)uni_detached_count);
    fclose(f);
    rename(tmp, uni_stats_path);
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
#ifdef UNI_EPOLL
    if (uni_epfd >= 0) close(uni_epfd);
    uni_epfd = -1;
    if (uni_fdws) memset(uni_fdws, 0, (size_t)uni_fdws_cap * sizeof *uni_fdws);
#endif
}
#endif

/* The wake pipe and the epoll instance, made once, by the first loop to run. */
static void uni_loop_init(void) {
    static bool ready = false;
    if (ready) return;
    ready = true;
    int p[2];
    if (pipe(p) == 0) {
        for (int i = 0; i < 2; i++) {
            fcntl(p[i], F_SETFL, fcntl(p[i], F_GETFL) | O_NONBLOCK);
            fcntl(p[i], F_SETFD, FD_CLOEXEC);
        }
        uni_wake_fds[0] = p[0];
        __atomic_store_n(&uni_wake_fds[1], p[1], __ATOMIC_RELEASE);
    }
#ifdef UNI_EPOLL
    uni_epfd = epoll_create1(EPOLL_CLOEXEC);
    if (uni_epfd < 0) {
        fputs("panic: cannot start the event loop (epoll_create1)\n", stderr);
        exit(101);
    }
    if (uni_wake_fds[0] >= 0) {
        struct epoll_event ev = {0};
        ev.events = EPOLLIN;
        ev.data.fd = uni_wake_fds[0];
        epoll_ctl(uni_epfd, EPOLL_CTL_ADD, uni_wake_fds[0], &ev);
    }
#endif
    {
        const char *sp = getenv("UNI_RUNTIME_STATS");
        if (sp && *sp) uni_stats_path = strdup(sp);
    }
}

/* The innermost event loop running on this thread: where a panic contained in one of its
 * tasks goes back to, with the locks and holds the thread had when the loop started. */
typedef struct uni_loop_mark {
    jmp_buf jb;
    int nheld;
    int nholds;
} uni_loop_mark;
UNI_GLOBAL uni_loop_mark *uni_loop_at;
/* What the loop does after such a panic (`uni_contained`, with the locks). */
UNI_GLOBAL void (*uni_loop_contained)(uni_loop_mark *);
/* How many locks this thread holds until a statement ends (`uni_held`, in runtime_sync.h). */
UNI_GLOBAL _Thread_local int uni_nheld;

/* Runs tasks until `until` is done: `main`'s task (`top`), which then cancels the detached
 * tasks and ends the timers, or a task that `wait()` waits for outside async code, which
 * leaves the others to the next loop. */
static void uni_run_loop(uni_task *until, bool top) {
    uni_task *main_task = until;
    uni_loop_init();
    uni_is_loop = true;
    uni_loop_mark here;
    here.nheld = uni_nheld;
    here.nholds = uni_nholds;
    uni_loop_mark *outer = uni_loop_at;
    uni_loop_at = &here;
    /* A panic in a request's handler comes back here, and the loop goes on. */
    if (setjmp(here.jb)) uni_loop_contained(&here);
    int steps = 0;
    for (;;) {
        uni_task *t = steps < 256 ? uni_pop_ready() : NULL;
        if (t) {
            steps++;
            if (!t->done && t->poll) uni_task_step(t);
            continue;
        }
        steps = 0;
        if (uni_ready_head) {
            /* 256 tasks ran and more are ready: timers, other threads and sockets get a look
             * without waiting, so tasks that keep waking each other cannot starve them. */
            if (uni_jobs_pending || __atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) uni_take_completions();
            int64_t now = uni_now_ms();
            while (uni_timer_count && uni_timers[0]->deadline <= now) uni_timer_fire(uni_timer_pop());
            if (uni_io_count) uni_io_wait(0);
            continue;
        }
        /* Once `main` is done the detached tasks are cancelled, and only cancelled tasks still
         * run, to free what they hold. */
        if (main_task->done) {
            if (top && uni_cancel_detached()) continue;
            break;
        }
        if (uni_jobs_pending || __atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) uni_take_completions();
        int64_t now = uni_now_ms();
        if (uni_stats_path && now >= uni_stats_next) uni_stats_write(now);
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
        if (uni_stats_path && (timeout < 0 || timeout > 1000)) timeout = 1000;
        uni_io_wait(timeout);
    }
    uni_loop_at = outer;
    uni_is_loop = false;
    if (__atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) uni_take_completions();
    if (!top) return;
    /* Timers nobody waits for any more. */
    while (uni_timer_count) uni_timer_fire(uni_timer_pop());
    free(uni_timers);
}

/* One turn of the loop for a host that owns the thread, such as a platform's event loop (a
 * window's): runs the tasks that are ready, takes what other threads finished, fires the
 * timers that are due and finishes the sockets that are ready, without waiting. It says when
 * to turn it again: 0 at once, the milliseconds until the next timer or deadline, or -1 when
 * only the wake pipe (`uni_wake_fds[0]`, which the host watches) can bring more. */
UNI_UNUSED static int64_t uni_loop_turn(void) {
    uni_loop_init();
    bool was = uni_is_loop;
    uni_is_loop = true;
    for (int steps = 0; steps < 256; steps++) {
        uni_task *t = uni_pop_ready();
        if (!t) break;
        if (!t->done && t->poll) uni_task_step(t);
    }
    if (uni_jobs_pending || __atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) uni_take_completions();
    int64_t now = uni_now_ms();
    while (uni_timer_count && uni_timers[0]->deadline <= now) uni_timer_fire(uni_timer_pop());
    /* Drains the wake pipe too, so that the host's watch of it settles. */
    uni_io_wait(0);
    uni_is_loop = was;
    if (uni_ready_head) return 0;
    pthread_mutex_lock(&uni_mu);
    bool arrived = uni_done_head != NULL;
    pthread_mutex_unlock(&uni_mu);
    if (arrived) return 0;
    int64_t next = -1;
    if (uni_timer_count) {
        int64_t wait = uni_timers[0]->deadline - uni_now_ms();
        next = wait > 0 ? wait : 0;
    }
    int dl = uni_io_next_deadline();
    if (dl >= 0 && (next < 0 || dl < next)) next = dl;
    /* The host does not watch the sockets: it looks at them again soon. */
    if (uni_io_count && (next < 0 || next > 8)) next = 8;
    return next;
}

/* The read end of the wake pipe, which becomes readable when another thread has something
 * for the loop. */
UNI_UNUSED static int64_t uni_loop_wake_fd(void) {
    uni_loop_init();
    return uni_wake_fds[0];
}

static void uni_run(uni_task *main_task) {
    uni_run_loop(main_task, true);
}
