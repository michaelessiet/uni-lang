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
    bool in_done;                  /* worker jobs: in `uni_done_head`'s list (under `uni_mu`) */
    bool give_back;                /* channel receives: a value nobody takes goes back */
    bool detached;                 /* runs on with no handle; its result is dropped */
    bool running;                  /* async functions: its poll function is on the stack */
    bool awaited;                  /* an `await` of it went on after it finished */
    bool cancel_seen;              /* cancelled, and went on past an `await` that had finished */
    bool waited;                   /* async functions: waiting at an `await` or `select`, so the
                                    * next one it reaches is where it was woken, not a new one */
    bool panicked;                 /* stopped by a panic it contained: it has no result */
    bool failed;                   /* a request's own task, cancelled because of such a panic */
};

/* The async function whose poll is running on this thread: the tasks it starts run for the
 * same request (`uni_contain`). */
UNI_GLOBAL _Thread_local uni_task *uni_polling;

UNI_GLOBAL uni_task *uni_ready_head, *uni_ready_tail;
UNI_GLOBAL uni_task **uni_timers;
UNI_GLOBAL int64_t uni_timer_count, uni_timer_cap, uni_timer_seq;
UNI_GLOBAL int64_t uni_jobs_pending;  /* atomic: worker jobs not yet finished and freed */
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
/* Workers waiting on another job (a blocking receive, `wait()`), for input or a child process, or
 * asleep, under `uni_mu`. */
UNI_GLOBAL int uni_workers_waiting;
/* How many workers the pool keeps when they have nothing to do: one per core. Under `uni_mu`. */
UNI_GLOBAL int uni_workers_kept;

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
    return uni_skipped_to((int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000, 1);
}

/* `time.now_ms()` in a build in parts (`units.rs`). */
static int64_t uni_time_now_ms(void) {
    uni_outside();
    return uni_now_ms();
}

/* The time `ms` milliseconds after `now`, on the monotonic clock: a wait of `i64.max` is a wait
 * with no end, not one that wraps around into the past. */
static int64_t uni_deadline_after(int64_t now, int64_t ms) {
    if (ms <= 0) return now;
    return ms > INT64_MAX - now ? INT64_MAX : now + ms;
}

#ifdef UNI_SKIP_WAITS
/* A `@skip_waits` test would wait until `deadline`: its clocks go there at once. */
static void uni_skip_until(int64_t deadline) {
    if (deadline == INT64_MAX) uni_skip_failed("skip to the end of a wait that has none", "");
    int64_t left = deadline - uni_now_ms();
    if (left > 0) __atomic_add_fetch(&uni_skipped_ms, left, __ATOMIC_RELAXED);
}
#endif

/* Async tasks, timers and waits on sockets belong to the event loop, which runs on the thread
 * that started the program. Code on a worker thread, or on a thread C started, that tried to
 * start one would change the loop's lists while it runs: it stops instead. */
static void uni_loop_only(const char *what) {
    if (__builtin_expect(uni_is_main, 1)) return;
    fflush(stdout);
    fprintf(stderr, "panic: %s can only start on the event loop's thread, not on a worker thread or a thread C started: "
                    "wait with the `_blocking` functions there, or send the work to async code through a `Channel`\n", what);
    exit(101);
}

/* This thread sleeps. `uni_sleep_blocking`, below, is the one a program calls. */
static void uni_nap(int64_t ms) {
    if (ms <= 0) return;
#ifdef UNI_DEV
    /* A sleeping program can take new code: it wakes now and then to look. */
    while (ms > 0) {
        uni_dev_poll(NULL, 0, NULL, 0);
        int64_t part = ms > 25 ? 25 : ms;
        struct timespec slice = {0, (long)part * 1000000};
        /* Woken early by `uni dev`'s signal: the new code is taken now. */
        while (nanosleep(&slice, &slice) != 0) uni_dev_poll(NULL, 0, NULL, 0);
        ms -= part;
    }
    return;
#endif
#ifdef UNI_SKIP_WAITS
    if (uni_skip_waits) {
        uni_skip_until(uni_deadline_after(uni_now_ms(), ms));
        return;
    }
#endif
    /* In pieces of at most a day, which any `time_t` holds. */
    while (ms > 0) {
        int64_t part = ms > 86400000 ? 86400000 : ms;
        struct timespec ts = {(time_t)(part / 1000), (long)(part % 1000) * 1000000};
        while (nanosleep(&ts, &ts) != 0) {}
        ms -= part;
    }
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

static void uni_task_free(uni_task *t) {
    if (t->on_release) t->on_release(t);
    __atomic_sub_fetch(&uni_tasks_live, 1, __ATOMIC_RELAXED);
    free(t);
}

/* Atomic, because `wait()` on a worker thread may drop a handle while the loop drops its own. */
static void uni_task_release(uni_task *t) {
    if (__atomic_sub_fetch(&t->refs, 1, __ATOMIC_ACQ_REL) == 0) uni_task_free(t);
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
    /* Nobody takes the result of a detached task, or of a cancelled one that returned. A worker
     * job's result goes with its last reference instead (`uni_job_release`). */
    if (!t->run_job && ((t->detached && !t->cancelled) || (t->poll && t->cancelled)) && !t->result_taken && t->drop_result) {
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
    if (poll) uni_loop_only("an async function's task");
    uni_task *t = (uni_task *)uni_alloc_zeroed(1, size);
    __atomic_add_fetch(&uni_tasks_live, 1, __ATOMIC_RELAXED);
    t->poll = poll;
    t->refs = 2;
    if (uni_polling) t->guard = uni_polling->guard;
    if (poll) uni_ready(t);
    return t;
}

/* An `await` or `select` that finds its task finished goes on without letting the loop run.
 * Every `UNI_YIELD_EVERY` such results in a row it yields once instead, and the loop looks at
 * its timers, sockets and other threads before it runs the next task, so that a connection
 * whose reads always find data, or a channel a thread fills faster than it is emptied, cannot
 * starve every other task, timer and time limit. Only the loop's thread counts. */
#define UNI_YIELD_EVERY 128
UNI_GLOBAL int uni_streak;
UNI_GLOBAL bool uni_look_now;

static bool uni_yield_due(uni_task *me) {
    /* A task woken where it waited has let the loop run: only an `await` that never waited counts,
     * and a task that did wait goes on at once, keeping its place among the tasks woken with it
     * (timers that fire together wake their tasks in deadline order). */
    if (me->waited) {
        me->waited = false;
        uni_streak = 0;
        return false;
    }
    if (++uni_streak < UNI_YIELD_EVERY) return false;
    uni_streak = 0;
    uni_look_now = true;
    return true;
}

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

/* `await`: 1 if `t` has finished; otherwise `me` is woken when it does (or, yielding, runs
 * again after the loop has looked around, and then finds `t` finished). */
static int uni_task_await(uni_task *t, uni_task *me) {
    if (t->done) {
        if (__builtin_expect(t->panicked, 0)) uni_await_panicked();
        if (__builtin_expect(uni_yield_due(me), 0)) {
            uni_ready(me);
            return 0;
        }
        t->awaited = true;
        return 1;
    }
    uni_streak = 0;
    t->waiter = me;
    me->waited = true;
    return 0;
}

/* A cancelled task at an `await`: whether it stops there. It goes on once, to take the value of
 * a task that had already finished, so that value is never lost; it stops at the next one. A
 * channel receive's value is not taken: the task stops, and the value goes back to the channel
 * (`give_back`), where the next receive gets it. */
static bool uni_task_stops(uni_task *t, uni_task *aw) {
    if (aw->done && !aw->give_back && !aw->panicked && !t->cancel_seen) {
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

static void uni_job_release(uni_task *t);

/* Dropping a handle cancels a task that has not finished. A worker job cannot be interrupted:
 * its handle only goes, and its result with it. */
static void uni_task_drop(uni_task **p) {
    uni_task *t = *p;
    if (!t) return;
    *p = NULL;
    if (t->run_job) {
        uni_job_release(t);
        return;
    }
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
    uni_loop_only("a timer");
    t->deadline = uni_deadline_after(uni_now_ms(), ms);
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
/* How long the job on this worker has waited so far without being counted (`uni_long_wait`). */
UNI_GLOBAL _Thread_local int64_t uni_job_waited;
/* Room for the locks a thread holds beyond the usual (`runtime_sync.h`), kept until it ends. */
UNI_GLOBAL _Thread_local struct uni_held_lock *uni_held_more;
/* The thread running the event loop, while it runs it. */
UNI_GLOBAL _Thread_local bool uni_is_loop;

/* A finished job whose handle is gone, which the loop will not see: its result goes with it. */
static void uni_job_free(uni_task *j) {
    __atomic_sub_fetch(&uni_jobs_pending, 1, __ATOMIC_ACQ_REL);
    uni_task_release(j);
    /* The loop may be waiting only for this job; it looks again. */
    uni_wake_loop();
}

/* The last reference to a worker job drops a result nobody took, on whichever thread that is. */
static void uni_job_on_release(uni_task *j) {
    if (j->job_done && !j->result_taken && j->drop_result) {
        j->result_taken = true;
        j->drop_result(j->result);
    }
}

/* How long a worker the pool grew by stays once there is nothing for it to do. */
#define UNI_WORKER_IDLE_MS 2000

/* Waits for a job, under `uni_mu`; false when this worker is one too many and has been idle for a
 * while, and so ends. By the clock on the wall, which `uni_work_cv` uses: one that is set
 * meanwhile only makes a worker go early or late. */
static bool uni_worker_next(void) {
    while (!uni_jobs_head) {
        if (uni_workers <= uni_workers_kept) {
            pthread_cond_wait(&uni_work_cv, &uni_mu);
            continue;
        }
        struct timespec until;
        clock_gettime(CLOCK_REALTIME, &until);
        until.tv_sec += UNI_WORKER_IDLE_MS / 1000;
        int r = pthread_cond_timedwait(&uni_work_cv, &uni_mu, &until);
        if (r == ETIMEDOUT && !uni_jobs_head && uni_workers > uni_workers_kept) return false;
    }
    return true;
}

static void *uni_worker_main(void *arg) {
    (void)arg;
    uni_is_worker = true;
    uni_stack_guard();
    pthread_mutex_lock(&uni_mu);
    while (uni_worker_next()) {
        uni_job_waited = 0;
        uni_task *j = uni_jobs_head;
        uni_jobs_head = j->next;
        if (!uni_jobs_head) uni_jobs_tail = NULL;
        pthread_mutex_unlock(&uni_mu);
        j->run_job(j);
        /* The closure, and what it captured, are freed as soon as it returns, here: a program
         * whose `main` runs no event loop would otherwise keep them. */
        if (j->drop_job) j->drop_job(j);
        pthread_mutex_lock(&uni_mu);
        j->job_done = true;
        /* With its handle gone (detached or dropped), nobody looks at it again: it is freed
         * here. Otherwise the loop, or `wait()`, takes it from the done list. */
        bool orphan = __atomic_load_n(&j->refs, __ATOMIC_ACQUIRE) == 1;
        if (!orphan) {
            j->next = uni_done_head;
            __atomic_store_n(&uni_done_head, j, __ATOMIC_RELEASE);
            j->in_done = true;
        }
        pthread_cond_broadcast(&uni_done_cv);
        pthread_mutex_unlock(&uni_mu);
        if (orphan) uni_job_free(j);
        else uni_wake_loop();
        pthread_mutex_lock(&uni_mu);
    }
    uni_workers--;
    pthread_mutex_unlock(&uni_mu);
    /* What the thread kept for its next job. */
    free(uni_held_more);
    uni_string_drop(&uni_line_spare);
    uni_stack_unguard();
    return NULL;
}

/* The stack each thread the runtime starts gets: the main thread's usual 8 MiB, since code that
 * runs on the main thread may run in `spawn` too. Left to the system, a thread's stack is
 * 512 KiB on macOS and 128 KiB with musl (`--static`). Memory is only reserved, not used,
 * until the stack grows into it. */
#define UNI_THREAD_STACK ((size_t)8 << 20)

/* Starts a detached thread with a stack of `stack` bytes (or the system's size, where that
 * cannot be set); whether it started. */
static bool uni_thread_start(void *(*fn)(void *), void *arg, size_t stack) {
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, stack);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    int r = pthread_create(&th, &a, fn, arg);
    pthread_attr_destroy(&a);
    return r == 0;
}

/* One more worker thread; under `uni_mu`. */
static bool uni_worker_start(void) {
    if (!uni_thread_start(uni_worker_main, NULL, UNI_THREAD_STACK)) return false;
    uni_workers++;
    return true;
}

/* A worker is about to wait for something another job does, or has waited a while for something
 * else (`uni_long_wait`): if every worker is waiting so and jobs are queued, one more worker
 * starts, so that jobs waiting on each other (consumers that receive what queued producers will
 * send) cannot take every thread and wait for ever. */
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

/* `spawn`: queues a job for the worker pool, which starts on first use with one thread per core.
 * The pool runs only what `spawn` gives it: name lookups and waits for child processes, which
 * may block for long, have threads of their own (`runtime_std.h`), so they never hold up a
 * spawned closure, nor it them. */
#ifdef __wasi__
/* WASI has no threads, so the job runs at once on this thread, and is then handed over as a
 * worker hands over a job it finished. The results are the same; only nothing runs at once. */
static void uni_job_submit(uni_task *j) {
    uni_skip_refuse("start a thread (`spawn`)");
    j->on_release = uni_job_on_release;
    __atomic_add_fetch(&uni_jobs_pending, 1, __ATOMIC_ACQ_REL);
    j->run_job(j);
    if (j->drop_job) j->drop_job(j);
    pthread_mutex_lock(&uni_mu);
    j->job_done = true;
    bool orphan = __atomic_load_n(&j->refs, __ATOMIC_ACQUIRE) == 1;
    if (!orphan) {
        j->next = uni_done_head;
        __atomic_store_n(&uni_done_head, j, __ATOMIC_RELEASE);
        j->in_done = true;
    }
    pthread_mutex_unlock(&uni_mu);
    if (orphan) uni_job_free(j);
    else uni_wake_loop();
}
#else
static void uni_job_submit(uni_task *j) {
    uni_skip_refuse("start a thread (`spawn`)");
    j->on_release = uni_job_on_release;
    pthread_mutex_lock(&uni_mu);
    if (uni_workers == 0) {
        long n = sysconf(_SC_NPROCESSORS_ONLN);
        if (n < 1) n = 1;
        uni_workers_kept = (int)n;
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
    __atomic_add_fetch(&uni_jobs_pending, 1, __ATOMIC_ACQ_REL);
    pthread_cond_signal(&uni_work_cv);
    pthread_mutex_unlock(&uni_mu);
}
#endif

/* A worker job's handle goes, on any thread: detached, dropped, or given up after `wait()`. A
 * job that has finished and waits in the done list is then taken out and freed here, since
 * nothing else would look at it in a program whose `main` runs no event loop; one still running
 * is freed by its worker, and one the loop has taken, by the loop. The count changes under
 * `uni_mu`, which the worker holds when it looks at it. */
static void uni_job_release(uni_task *t) {
    if (uni_is_main) t->waiter = NULL; /* only the loop's tasks await, on this thread */
    pthread_mutex_lock(&uni_mu);
    bool mine = t->in_done;
    if (mine) {
        if (uni_done_head == t) {
            __atomic_store_n(&uni_done_head, t->next, __ATOMIC_RELEASE);
        } else {
            for (uni_task *x = uni_done_head; x->next; x = x->next) {
                if (x->next == t) {
                    x->next = t->next;
                    break;
                }
            }
        }
        t->in_done = false;
    }
    bool last = __atomic_sub_fetch(&t->refs, 1, __ATOMIC_ACQ_REL) == 0;
    pthread_mutex_unlock(&uni_mu);
    if (mine) uni_job_free(t);
    else if (last) uni_task_free(t);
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
    __atomic_store_n(&uni_done_head, NULL, __ATOMIC_RELEASE);
    for (uni_task *x = d; x; x = x->next) x->in_done = false;
    pthread_mutex_unlock(&uni_mu);
    while (d) {
        uni_task *next = d->next;
        if (d->wake) {
            __atomic_sub_fetch(&uni_wakes_pending, 1, __ATOMIC_RELAXED);
            if (d->cancelled && d->drop_result) d->drop_result(d->result);
        } else {
            __atomic_sub_fetch(&uni_jobs_pending, 1, __ATOMIC_ACQ_REL);
        }
        uni_task_finish(d);
        d = next;
    }
}

/* Whether a finished job or receive waits for the loop to take it: the done list is written
 * under `uni_mu`, and read here without it. */
static bool uni_completions_due(void) {
    return uni_local_head || __atomic_load_n(&uni_done_head, __ATOMIC_ACQUIRE);
}

/* `task.detach()`: the task runs to the end with nobody waiting for it. */
static void uni_task_detach(uni_task *t) {
    if (t->run_job) {
        uni_job_release(t);
        return;
    }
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
        /* A timer, a receive or a wait on a socket: its result is dropped when it finishes. */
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
    if (t->run_job) uni_job_release(t);
    else uni_task_release(t);
}

/* A job's `done` belongs to the loop's thread; any thread may ask whether its closure returned. */
static bool uni_task_is_done(uni_task *t) {
    if (!t->run_job) return t->done;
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
    bool takes_turns;              /* writes: one at a time on a descriptor, first come first served */
    bool waits_turn;               /* queued behind another write on its descriptor, not yet watched */
    int (*attempt)(uni_io *);
    void (*cleanup)(uni_io *);     /* frees what a cancelled operation holds */
    void (*expire)(uni_io *);      /* finishes it with a timeout error */
    bool (*late)(uni_io *);        /* or NULL: its deadline passed; whether it goes on, with a later one */
    void (*fail)(uni_io *, const char *why); /* finishes it with an error: its descriptor was closed */
    int64_t deadline;              /* on the monotonic clock in milliseconds; 0 for none */
    int64_t slot;                  /* index in `uni_io_waiting`, or -1 */
    int64_t dl_at;                 /* index in `uni_io_deadlines`, or -1 */
    uni_io *fd_next;               /* the other operations waiting on the same descriptor */
    int watched_fd;                /* the descriptor it waits on in `uni_fdws`, or -1; `fd` may change */
    int turn_fd;                   /* the descriptor whose turns it takes, or -1 */
    uni_io *turn_next;             /* the writes queued after it on that descriptor */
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

/* A deadline that changes while the operation waits, as a connection's does with each address. */
static void uni_io_set_deadline(uni_io *io, int64_t deadline) {
    int64_t was = io->deadline;
    io->deadline = deadline;
    if (io->dl_at < 0) return;
    if (deadline < was) uni_io_dl_up(io->dl_at);
    else uni_io_dl_down(io->dl_at);
}

/* What the loop knows of each descriptor it waits on, by number: the operations waiting on it,
 * the writes queued for their turn on it, and, with epoll, the events it is registered for.
 * Only the loop's thread changes it; the table grows under `uni_fdws_mu`, which another thread
 * that closes a descriptor takes to forget its registration (`uni_fd_closing`). */
typedef struct {
    uni_io *head;      /* operations waiting on the descriptor */
    uni_io *turn_head; /* writes taking turns on it: the first is the one going on */
    uni_io *turn_tail;
    uint32_t mask;     /* epoll: the events it is registered for, 0 when it is not; atomic */
} uni_fdw;

UNI_GLOBAL uni_fdw *uni_fdws;
UNI_GLOBAL int64_t uni_fdws_cap;
UNI_GLOBAL pthread_mutex_t uni_fdws_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);

static uni_fdw *uni_fdw_at(int fd) {
    if (fd >= uni_fdws_cap) {
        pthread_mutex_lock(&uni_fdws_mu);
        int64_t old = uni_fdws_cap;
        uni_grow((void **)&uni_fdws, &uni_fdws_cap, fd + 1, sizeof *uni_fdws);
        memset(uni_fdws + old, 0, (size_t)(uni_fdws_cap - old) * sizeof *uni_fdws);
        pthread_mutex_unlock(&uni_fdws_mu);
    }
    return &uni_fdws[fd];
}

static uint32_t uni_fdw_mask(uni_fdw *w) {
    return __atomic_load_n(&w->mask, __ATOMIC_RELAXED);
}

#ifdef UNI_EPOLL
/* With epoll, the loop does not hand the kernel every waiting descriptor on each turn. Each
 * descriptor is registered once, for the events its operations wait for, and stays registered
 * after they finish: a connection that reads, writes and reads again changes nothing. A
 * registration is narrowed only when it reports an event nobody waits for. */
UNI_GLOBAL int uni_epfd UNI_INIT(-1);

static uint32_t uni_fd_wanted(uni_fdw *w) {
    uint32_t m = 0;
    for (uni_io *x = w->head; x; x = x->fd_next) m |= (uint32_t)x->events;
    return m & (EPOLLIN | EPOLLOUT | EPOLLPRI);
}

static void uni_fd_register(int fd, uni_fdw *w, uint32_t mask) {
    uint32_t was = uni_fdw_mask(w);
    if (mask == was) return;
    struct epoll_event ev = {0};
    ev.events = mask;
    ev.data.fd = fd;
    if (mask == 0) {
        epoll_ctl(uni_epfd, EPOLL_CTL_DEL, fd, &ev);
    } else if (was == 0) {
        if (epoll_ctl(uni_epfd, EPOLL_CTL_ADD, fd, &ev) != 0 && errno == EEXIST) epoll_ctl(uni_epfd, EPOLL_CTL_MOD, fd, &ev);
    } else if (epoll_ctl(uni_epfd, EPOLL_CTL_MOD, fd, &ev) != 0 && errno == ENOENT) {
        epoll_ctl(uni_epfd, EPOLL_CTL_ADD, fd, &ev);
    }
    __atomic_store_n(&w->mask, mask, __ATOMIC_RELAXED);
}
#endif

static void uni_fd_watch(uni_io *io) {
    int fd = io->fd;
    if (fd < 0) return;
    uni_fdw *w = uni_fdw_at(fd);
    io->fd_next = w->head;
    io->watched_fd = fd;
    w->head = io;
#ifdef UNI_EPOLL
    if (uni_epfd < 0) return;
    uint32_t want = uni_fd_wanted(w);
    if (want & ~uni_fdw_mask(w)) uni_fd_register(fd, w, uni_fdw_mask(w) | want);
#endif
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

/* A waiting operation that waits on another descriptor from now on, as a connection does after
 * its name lookup or a failed address: `events` already says for what. */
static void uni_io_set_fd(uni_io *io, int fd) {
    bool listed = io->watched_fd >= 0;
    if (listed) uni_fd_unwatch(io);
    io->fd = fd;
    if (listed || io->slot >= 0) uni_fd_watch(io);
}

/* A descriptor is about to be closed: closing removes it from epoll, so the next descriptor
 * with its number starts unregistered. Another thread than the loop's may close one: it takes
 * the lock under which the table grows. */
static void uni_fd_closing(int fd) {
#ifdef UNI_EPOLL
    if (fd < 0) return;
    if (uni_is_main) {
        if (fd < uni_fdws_cap) __atomic_store_n(&uni_fdws[fd].mask, 0, __ATOMIC_RELAXED);
        return;
    }
    pthread_mutex_lock(&uni_fdws_mu);
    if (fd < uni_fdws_cap) __atomic_store_n(&uni_fdws[fd].mask, 0, __ATOMIC_RELAXED);
    pthread_mutex_unlock(&uni_fdws_mu);
#else
    (void)fd;
#endif
}

/* A write leaves its descriptor's queue; when it was the one going on, the next takes its turn:
 * it is watched from now on, and tried when the descriptor can take more. */
static void uni_io_turn_end(uni_io *io) {
    int fd = io->turn_fd;
    io->turn_fd = -1;
    if (fd < 0 || fd >= uni_fdws_cap) return;
    uni_fdw *w = &uni_fdws[fd];
    uni_io *prev = NULL;
    for (uni_io *x = w->turn_head; x; prev = x, x = x->turn_next) {
        if (x == io) {
            if (prev) prev->turn_next = io->turn_next;
            else w->turn_head = io->turn_next;
            if (w->turn_tail == io) w->turn_tail = prev;
            break;
        }
    }
    io->turn_next = NULL;
    uni_io *next = w->turn_head;
    if (!prev && next && next->waits_turn) {
        next->waits_turn = false;
        uni_fd_watch(next);
    }
}

static void uni_io_unlist(uni_io *io) {
    if (io->turn_fd >= 0) uni_io_turn_end(io);
    if (io->slot < 0) return;
    uni_io *last = uni_io_waiting[--uni_io_count];
    uni_io_waiting[io->slot] = last;
    last->slot = io->slot;
    io->slot = -1;
    uni_io_dl_remove(io);
    uni_fd_unwatch(io);
}

static void uni_io_cancel(uni_task *t) {
    uni_io *io = (uni_io *)t;
    uni_io_unlist(io);
    if (io->cleanup) io->cleanup(io);
    uni_task_finish(t);
}

/* Starts an operation from async code: finished at once if it can be, else woken by the loop.
 * A write waits for the ones before it on its descriptor to finish, so that two tasks writing
 * to one connection never mix their bytes. */
static uni_task *uni_io_start(uni_io *io) {
    uni_loop_only("a wait on a socket");
    io->slot = -1;
    io->dl_at = -1;
    io->watched_fd = -1;
    io->turn_fd = -1;
    io->hdr.on_cancel = uni_io_cancel;
    bool later = false;
    if (io->takes_turns && io->fd >= 0) {
        uni_fdw *w = uni_fdw_at(io->fd);
        io->turn_fd = io->fd;
        io->turn_next = NULL;
        later = w->turn_head != NULL;
        if (w->turn_tail) w->turn_tail->turn_next = io;
        else w->turn_head = io;
        w->turn_tail = io;
    }
    if (!later && io->attempt(io)) {
        if (io->turn_fd >= 0) uni_io_turn_end(io);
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
    io->waits_turn = later;
    if (!later) uni_fd_watch(io);
    return &io->hdr;
}

/* The descriptor `fd` is being closed on the loop's thread: every operation waiting on it,
 * or queued for its turn on it, fails now, before the descriptor (and a TLS session on it) is
 * gone and its number given to another. */
static void uni_io_fail_fd(int fd, const char *why) {
    if (!uni_is_main || fd < 0 || fd >= uni_fdws_cap) return;
    for (;;) {
        uni_fdw *w = &uni_fdws[fd];
        uni_io *io = w->head ? w->head : w->turn_head;
        if (!io) break;
        uni_io_unlist(io);
        if (io->fail) io->fail(io, why);
        else io->expire(io);
        uni_task_finish(&io->hdr);
    }
}

/* How long a job may wait for input, a child process or a sleep, all its waits together, before
 * its worker counts as waiting. */
#define UNI_WAIT_GRACE_MS 100

/* A wait that is not for another job: for what a child process or a server sends, for a child to
 * end, or for time to pass. A job that does little else would otherwise hold its thread for as
 * long as it runs, and once the others wait too, the jobs queued behind them would never run. So
 * a worker counts as waiting, as in a blocking receive, once its job has waited a while. Not at
 * once: the pool would then grow by a thread for each short wait too, and a program that spawns
 * a thousand requests would send them all together. The job's short waits add up, since one that
 * sleeps for 10 ms again and again, or reads a stream piece by piece, holds its thread as long.
 *
 * Zeroed before the first `uni_long_wait_ms`, and ended with `uni_long_wait_end`. On a thread
 * that is not a worker both do nothing. */
typedef struct uni_long_wait {
    int64_t since; /* when it began, or when its time was last added to the job's */
    bool counted;
} uni_long_wait;

/* How long to wait before asking again, of the `left` milliseconds there are (-1: no limit). */
static int64_t uni_long_wait_ms(uni_long_wait *w, int64_t left) {
    if (!uni_is_worker || w->counted) return left;
    int64_t now = uni_now_ms();
    if (w->since) uni_job_waited += now - w->since;
    w->since = now;
    if (uni_job_waited < UNI_WAIT_GRACE_MS) {
        int64_t grace = UNI_WAIT_GRACE_MS - uni_job_waited;
        return left >= 0 && left < grace ? left : grace;
    }
    uni_worker_wait_begin();
    w->counted = true;
    return left;
}

static void uni_long_wait_end(uni_long_wait *w) {
    if (w->counted) uni_worker_wait_end();
    else if (w->since) uni_job_waited += uni_now_ms() - w->since;
}

/* `time.sleep_blocking(ms)`. */
static void uni_sleep_blocking(int64_t ms) {
    uni_long_wait w = {0};
    while (ms > 0) {
        int64_t part = uni_long_wait_ms(&w, ms);
        uni_nap(part);
        ms -= part;
    }
    uni_long_wait_end(&w);
}

/* The same operation outside the event loop: this thread waits in `poll()`. */
static void uni_io_block(uni_io *io) {
    uni_long_wait w = {0};
    while (!io->attempt(io)) {
        int64_t left = -1;
        if (io->deadline) {
            left = io->deadline - uni_now_ms();
            if (left <= 0) {
                if (io->late && io->late(io)) continue;
                io->expire(io);
                break;
            }
        }
        left = uni_long_wait_ms(&w, left);
        struct pollfd p = {io->fd, io->events, 0};
        while (poll(&p, 1, left > 1000000 ? 1000000 : (int)left) < 0 && errno == EINTR) {}
    }
    uni_long_wait_end(&w);
}

/* The milliseconds until the first operation's deadline, or -1. */
static int uni_io_next_deadline(void) {
    if (!uni_io_dl_count) return -1;
    int64_t left = uni_io_deadlines[0]->deadline - uni_now_ms();
    return left <= 0 ? 0 : (int)(left > 1000000 ? 1000000 : left);
}

/* Operations whose deadline has passed fail with a timeout, or go on another way. */
static void uni_io_expire_due(void) {
    if (!uni_io_dl_count) return;
    int64_t now = uni_now_ms();
    while (uni_io_dl_count && uni_io_deadlines[0]->deadline <= now) {
        uni_io *io = uni_io_deadlines[0];
        if (io->late && io->late(io)) {
            if (!io->attempt(io)) continue;
            uni_io_unlist(io);
        } else {
            uni_io_unlist(io);
            io->expire(io);
        }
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
        /* Finishing an operation only takes it off the list; the one after it stays valid. An
         * operation that moves to another descriptor, or a write whose turn comes, is put at
         * the head of a list, which this pass does not reach. */
        for (uni_io *io = w->head, *next; io; io = next) {
            next = io->fd_next;
            if ((rev & ((uint32_t)io->events | EPOLLERR | EPOLLHUP)) && io->attempt(io)) {
                uni_io_unlist(io);
                uni_task_finish(&io->hdr);
            }
        }
        uint32_t now_wanted = uni_fd_wanted(w);
        if (wanted == 0 || (rev & ~wanted & (EPOLLIN | EPOLLOUT | EPOLLPRI))) uni_fd_register(fd, w, now_wanted);
        else if (now_wanted & ~uni_fdw_mask(w)) uni_fd_register(fd, w, uni_fdw_mask(w) | now_wanted);
    }
    uni_io_expire_due();
}
#else
/* Sleeps until a socket is ready, another thread wakes the loop, a deadline passes or
 * `timeout_ms` passes (-1: no limit), then finishes the operations that can go on. A write
 * waiting for its turn is listed with no descriptor, which `poll()` passes over. */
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
        fds[i + 1] = (struct pollfd){snap[i]->waits_turn ? -1 : snap[i]->fd, snap[i]->events, 0};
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
            (long long)uni_io_dl_count, (long long)ready, (long long)__atomic_load_n(&uni_jobs_pending, __ATOMIC_RELAXED),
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
    int64_t n = uni_timer_count + uni_io_count + __atomic_load_n(&uni_jobs_pending, __ATOMIC_ACQUIRE) + __atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE);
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
#endif
    if (uni_fdws) memset(uni_fdws, 0, (size_t)uni_fdws_cap * sizeof *uni_fdws);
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
        uni_task *t = steps < 256 && !uni_look_now ? uni_pop_ready() : NULL;
        if (t) {
            steps++;
            if (!t->done && t->poll) uni_task_step(t);
            continue;
        }
        steps = 0;
        uni_look_now = false;
        uni_streak = 0;
        /* Once `main` is done the detached tasks are cancelled, even while some are ready, and
         * only cancelled tasks still run, to free what they hold. */
        if (main_task->done) {
            if (top && uni_cancel_detached()) continue;
            if (!uni_ready_head) break;
        }
        if (uni_ready_head) {
            /* 256 tasks ran and more are ready, or a task yielded: timers, other threads and
             * sockets get a look without waiting, so tasks that keep waking each other, or
             * keep finding what they await finished, cannot starve them. */
            if (uni_completions_due()) uni_take_completions();
            int64_t now = uni_now_ms();
            while (uni_timer_count && uni_timers[0]->deadline <= now) uni_timer_fire(uni_timer_pop());
            if (uni_io_count) uni_io_wait(0);
            continue;
        }
        if (uni_completions_due()) uni_take_completions();
        int64_t now = uni_now_ms();
        if (uni_stats_path && now >= uni_stats_next) uni_stats_write(now);
        while (uni_timer_count && uni_timers[0]->deadline <= now) uni_timer_fire(uni_timer_pop());
        if (uni_ready_head || main_task->done) continue;
        if (!uni_timer_count && !__atomic_load_n(&uni_jobs_pending, __ATOMIC_ACQUIRE) && !uni_io_count && !__atomic_load_n(&uni_wakes_pending, __ATOMIC_ACQUIRE)) {
#ifndef UNI_C_CALLBACKS
            fflush(stdout);
            fputs("panic: every task is waiting and nothing can wake them\n", stderr);
            exit(101);
#endif
            /* C may call into the program on a thread of its own and send on a channel a task
             * waits on (SPEC.md section 14): the loop waits for it. */
        }
        if (uni_completions_due()) continue;
        int timeout = -1;
        if (uni_timer_count) {
            int64_t wait = uni_timers[0]->deadline - uni_now_ms();
            timeout = wait > 0 ? (int)(wait > 1000000 ? 1000000 : wait) : 0;
        }
#ifdef UNI_SKIP_WAITS
        /* Nothing can run before the next timer, or the time limit of a wait on a descriptor (a
         * signal's; those on a socket or a process are refused), unless what it waits for is
         * there already. */
        if (uni_skip_waits && (uni_timer_count || uni_io_dl_count)) {
            if (uni_io_count) uni_io_wait(0);
            if (uni_ready_head || uni_completions_due()) continue;
            int64_t next = uni_timer_count ? uni_timers[0]->deadline : INT64_MAX;
            if (uni_io_dl_count && uni_io_deadlines[0]->deadline < next) next = uni_io_deadlines[0]->deadline;
            if (next != INT64_MAX || !uni_io_count) {
                uni_skip_until(next);
                continue;
            }
        }
#endif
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
    if (uni_completions_due()) uni_take_completions();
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
    uni_look_now = false;
    uni_streak = 0;
    if (uni_completions_due()) uni_take_completions();
    int64_t now = uni_now_ms();
    while (uni_timer_count && uni_timers[0]->deadline <= now) uni_timer_fire(uni_timer_pop());
    /* Drains the wake pipe too, so that the host's watch of it settles. */
    uni_io_wait(0);
#ifdef UNI_DEV
    /* A host's event loop (a window's) turns the loop here: a safe point to take new code. */
    uni_dev_poll(NULL, 0, NULL, 0);
#endif
    uni_is_loop = was;
    if (uni_ready_head) return 0;
    if (uni_completions_due()) return 0;
    int64_t next = -1;
    if (uni_timer_count) {
        int64_t wait = uni_timers[0]->deadline - uni_now_ms();
        next = wait > 0 ? wait : 0;
    }
    int dl = uni_io_next_deadline();
    if (dl >= 0 && (next < 0 || dl < next)) next = dl;
    /* The host does not watch the sockets: it looks at them again soon. */
    if (uni_io_count && (next < 0 || next > 8)) next = 8;
#ifdef UNI_DEV
    /* Nor `uni dev`'s socket: it comes back within 40 ms to look for new code, sooner when
     * `uni dev`'s signal ends its wait. */
    if (next < 0 || next > 40) next = 40;
#endif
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
