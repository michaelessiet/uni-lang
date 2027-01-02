/* The Uni runtime: included at the top of every generated C file.
 *
 * RULE FOR RUNTIME AUTHORS: mutable state that outlives a call (a counter, a cache, a
 * `pthread_once_t`, a thread-local, a table of loaded symbols) is declared at file scope with
 * `UNI_GLOBAL`, and its initial value, if any, is given with `UNI_INIT(...)`:
 *
 *     UNI_GLOBAL int uni_thing_count;
 *     UNI_GLOBAL pthread_once_t uni_thing_once UNI_INIT(PTHREAD_ONCE_INIT);
 *     UNI_GLOBAL _Thread_local uint64_t uni_thing_seed;
 *
 * Never as a `static` variable, at file scope or inside a function. A debug build compiles a
 * program as several C files, each including this runtime, and a `static` variable would be a
 * separate copy in each of them; a reloadable build (`uni dev`) loads libraries that must use
 * the host's state. `UNI_GLOBAL` makes the variable live in exactly one place: the runtime's
 * own object file, or the host program. Constant data (`static const`) may stay `static`.
 *
 * Functions are written as they are here: `static` (or `UNI_UNUSED static`) at the start of
 * the line, the body indented, braces balanced within each `#if` branch. A debug build takes
 * the `static` off each such function, defines it once in the runtime's object file and only
 * declares it in the C files of the program (`units.rs`, `externalize_runtime`). */
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <setjmp.h>
#include <stdarg.h>
#include <time.h>
#include <unistd.h>
#include <errno.h>
#if defined(__APPLE__) || defined(__GLIBC__)
#include <execinfo.h>
#define UNI_HAS_BACKTRACE 1
#endif
#include <signal.h>
#include <locale.h>
#if defined(__APPLE__)
#include <xlocale.h>
/* `UNI_IOS`: built for iOS, on a device or the simulator (`uni build --target
 * aarch64-apple-ios`, toolchain.rs), where a program may start no other process and load no
 * library by name: what differs from macOS is under it. */
#include <TargetConditionals.h>
#if TARGET_OS_IPHONE
#define UNI_IOS 1
#endif
/* A TLS client through Network.framework (runtime_std.h); servers still use OpenSSL. */
#define UNI_APPLE_TLS 1
#endif
/* A TLS client in an Android app through Java's (runtime_std.h): Android has no OpenSSL that a
 * program may load. A command-line program built for Android has no Java, and so no TLS. */
#if defined(UNI_ANDROID_APP)
#define UNI_JAVA_TLS 1
#endif
/* A TLS client is a session of the system's, whose plain text is a socket of its own. */
#if defined(UNI_APPLE_TLS) || defined(UNI_JAVA_TLS)
#define UNI_SYSTEM_TLS 1
#endif
#if defined(__linux__)
#include <sys/syscall.h>
#endif

#define UNI_PI 3.14159265358979323846
#define UNI_E 2.71828182845904523536
#define UNI_TAU 6.28318530717958647692
#define UNI_INF (1.0 / 0.0)
#define UNI_NORETURN __attribute__((noreturn))
/* Making an error is the rare path: the C compiler lays out and inlines the code around a
 * call to a cold function for the case where it is not called. */
#define UNI_COLD __attribute__((cold, noinline))
#define UNI_UNUSED __attribute__((unused))
/* `p + n` where `p` may be NULL because it points into nothing: the buffer of an empty String,
 * List or Bytes is NULL. C leaves even NULL + 0 undefined (clang's UBSan reports "applying zero
 * offset to null pointer"), so every offset into such a buffer that can be 0 on an empty one is
 * written with this. Testing `n` first makes it defined, and an optimising clang compiles it to
 * the plain addition (gcc does for a byte pointer). `n` is read twice: it is a name or a constant.
 * The same goes for the C library's `memcpy`, `memmove`, `memcmp`, `memchr` and `memset`: their
 * pointers must not be NULL even for a length of 0, so a call that can be given an empty buffer
 * tests the length first. */
#define UNI_PADD(p, n) ((n) ? (p) + (n) : (p))

/* The runtime's own state. In a reloadable build (`uni dev`) it lives in the host program,
 * and the libraries loaded into it use the host's. In a program compiled as several C files
 * (`UNI_SPLIT`) it lives in the runtime's object file (`UNI_RUNTIME_TU`), and the others
 * refer to it. In a program that is one C file it is private to that file. */
#if defined(UNI_DEV_LIB) || (defined(UNI_SPLIT) && !defined(UNI_RUNTIME_TU))
#define UNI_GLOBAL extern
#define UNI_INIT(...)
#elif defined(UNI_DEV_HOST) || defined(UNI_RUNTIME_TU)
#define UNI_GLOBAL
#define UNI_INIT(...) = __VA_ARGS__
#else
#define UNI_GLOBAL static
#define UNI_INIT(...) = __VA_ARGS__
#endif
#if defined(UNI_DEV_HOST) || defined(UNI_DEV_LIB)
#define UNI_DEV 1
static void uni_dev_poll(void *state, size_t size, const char *type, uint64_t hash);
#endif

typedef struct uni_str {
    const uint8_t *ptr;
    int64_t len;
} uni_str;

/* cap == 0 with a non-null ptr: static text from a literal, never freed. */
typedef struct uni_String {
    uint8_t *ptr;
    int64_t len;
    int64_t cap;
} uni_String;

typedef struct uni_Error {
    uni_String message;
} uni_Error;

typedef struct uni_Slice_str {
    uni_str *ptr;
    int64_t len;
} uni_Slice_str;

typedef struct uni_out {
    FILE *file;
    uni_String *buf;
} uni_out;

#if defined(__clang__)
#define UNI_REORDER_BEGIN _Pragma("clang fp reassociate(on)") _Pragma("clang fp contract(fast)")
#define UNI_REORDER_ATTR
#else
#define UNI_REORDER_BEGIN
#define UNI_REORDER_ATTR __attribute__((optimize("associative-math", "no-signed-zeros", "no-trapping-math", "fp-contract=fast")))
#endif

#define UNI_STR(lit, n) ((uni_str){(const uint8_t *)(lit), (n)})
#define UNI_STRING(lit, n) ((uni_String){(uint8_t *)(lit), (n), 0})

UNI_GLOBAL const char *uni_source_path;
/* Files after the first in a program of several: a location's line is 1000000 times its file
 * number plus its line in that file. */
UNI_GLOBAL const char *const *uni_source_files;
UNI_GLOBAL uni_out uni_stdout_v;
UNI_GLOBAL uni_out uni_stderr_v;
UNI_GLOBAL uni_Slice_str uni_args;
/* Keeps the arguments reachable for the leak checker when a release build drops an unused
   `uni_args`: a volatile store is never removed. */
UNI_GLOBAL void *volatile uni_args_root UNI_INIT(NULL);
UNI_GLOBAL jmp_buf uni_test_jmp;
UNI_GLOBAL int uni_test_active;
/* Set on the thread that started the program, which runs `main`, the tests and the event loop.
 * Every other thread (a worker, or one C started and calls Uni on through an `@export fn` or an
 * `extern fn` pointer) starts with all of the runtime's thread-local state zero, which is what
 * each part of it expects of a thread it has not seen: nothing to set up when C's thread first
 * calls in (SPEC.md section 14). */
UNI_GLOBAL _Thread_local bool uni_is_main;
/* Set when one test runs alone for `uni test`: no result lines, only the exit status. */
UNI_GLOBAL int uni_test_quiet;
/* The key of the hash of every `Map` and `Set` (runtime_map.h), chosen at random when the
 * program starts, so nobody outside it can tell which keys collide. */
UNI_GLOBAL uint64_t uni_hash_key[4];

/* ---------- failure ---------- */

/* Messages for people are colored when standard error is a terminal (and `NO_COLOR` is not set). */
UNI_GLOBAL int uni_color_known UNI_INIT(-1);
static bool uni_color_err(void) {
    if (uni_color_known < 0) {
        const char *no = getenv("NO_COLOR"), *force = getenv("FORCE_COLOR");
        uni_color_known = (!no || !*no) && ((force && *force && *force != '0') || isatty(2));
    }
    return uni_color_known;
}

/* `error: ` before the message of a `main` or a test that returned an error. */
static void uni_error_prefix(void) {
    fflush(stdout);
    fputs(uni_color_err() ? "\x1b[1;31merror:\x1b[0m " : "error: ", stderr);
}

/* ---------- `@skip_waits` tests ---------- */

/* A test marked `@skip_waits` (SPEC.md section 20) doesn't wait: where the program would sleep,
 * its clocks go ahead by as much instead. Only test programs have this: `UNI_SKIP_WAITS` is
 * defined for one with such a test, and in the runtime that debug builds share, which `uni test`
 * uses too. */
#ifdef UNI_SKIP_WAITS
/* Set by `main` around each marked test. */
UNI_GLOBAL bool uni_skip_waits;
/* How far ahead of the system's clocks the program's are, in milliseconds; atomic. */
UNI_GLOBAL int64_t uni_skipped_ms;

/* The system's time `t`, in units of which a millisecond has `per_ms`, as the program sees it. */
static int64_t uni_skipped_to(int64_t t, int64_t per_ms) {
    int64_t by, seen;
    bool far = __builtin_mul_overflow(__atomic_load_n(&uni_skipped_ms, __ATOMIC_RELAXED), per_ms, &by);
    return far || __builtin_add_overflow(t, by, &seen) ? INT64_MAX : seen;
}

/* The end of a marked test that cannot go on. */
static UNI_NORETURN void uni_skip_failed(const char *what, const char *why) {
    fflush(stdout);
    fputs(uni_color_err() ? "\x1b[1;31mpanic:\x1b[0m " : "panic: ", stderr);
    fprintf(stderr, "a `@skip_waits` test can't %s%s\n", what, why);
    if (uni_test_active && uni_is_main) longjmp(uni_test_jmp, 1);
    exit(101);
}

/* The program is about to do `what`, whose time isn't its own to skip. */
static void uni_skip_refuse(const char *what) {
    if (uni_skip_waits) uni_skip_failed(what, ": its clock jumps ahead, and nothing outside the test would follow. Take `@skip_waits` off this test");
}
#else
#define uni_skipped_to(t, per_ms) (t)
#define uni_skip_refuse(what) ((void)0)
#endif

/* ---------- what a test uses that isn't its code ---------- */

/* `uni test --changed` runs a test again when its code changed. The runtime notes here that one
 * used something else that may change, a file, the clock or another program, so that `uni test`
 * can say so. In the runtime that debug builds share, as its tests are built. */
#ifdef UNI_SPLIT
/* The file to make then, from `UNI_TEST_OUTSIDE`; NULL when nobody asked, or it is made. */
UNI_GLOBAL char *uni_outside_note;

static void uni_outside(void) {
    char *path = __atomic_exchange_n(&uni_outside_note, NULL, __ATOMIC_ACQ_REL);
    if (!path) return;
    FILE *f = fopen(path, "w");
    if (f) fclose(f);
    free(path);
}
#else
#define uni_outside() ((void)0)
#endif

/* The time programs see, unlike `uni_clock_ns`, which times tests and benchmarks. */
static int64_t uni_clock_us(void) {
    uni_outside();
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return uni_skipped_to((int64_t)ts.tv_sec * 1000000 + ts.tv_nsec / 1000, 1000);
}

static int64_t uni_clock_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
}

/* One line per test: `ok      name` or `FAILED  name`, with its time in microseconds after a
 * tab when `uni test` asks for it. Written out at once, so progress shows through a pipe. */
static void uni_test_line(bool ok, const char *name, int64_t started) {
    if (uni_test_quiet) return;
    fputs(ok ? "ok      " : "FAILED  ", stdout);
    fputs(name, stdout);
    if (getenv("UNI_TEST_TIMES")) printf("\t%lld", (long long)((uni_clock_ns() - started) / 1000));
    fputc('\n', stdout);
    fflush(stdout);
}

static int uni_bench_cmp(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return x < y ? -1 : x > y;
}

/* `uni bench`: calls `f` in batches. The batch size is doubled until a batch takes a
 * twentieth of the time allowed (`UNI_BENCH_MS`, 1000 by default), then batches are timed
 * until the time is used, at least 5 and at most 100. One line per function, for `uni bench`
 * to show: name, then the median, smallest and largest time of a call in nanoseconds, the
 * median absolute deviation, the batch size and the number of batches. */
static void uni_bench_run(const char *name, void (*f)(void)) {
    const char *ms = getenv("UNI_BENCH_MS");
    double budget = (ms ? atof(ms) : 1000.0) * 1e6;
    if (budget <= 0) budget = 1e6;
    int64_t iters = 1;
    for (;;) {
        int64_t t0 = uni_clock_ns();
        for (int64_t i = 0; i < iters; i++) f();
        int64_t took = uni_clock_ns() - t0;
        if (took >= budget / 20 || iters >= ((int64_t)1 << 40)) break;
        iters = took <= 0 ? iters * 16 : (int64_t)(iters * ((budget / 20) / (double)took) * 1.2) + 1;
        if (iters < 2) iters = 2;
    }
    double samples[100];
    int n = 0;
    int64_t start = uni_clock_ns();
    while (n < 100 && (n < 5 || uni_clock_ns() - start < budget)) {
        int64_t t0 = uni_clock_ns();
        for (int64_t i = 0; i < iters; i++) f();
        samples[n++] = (double)(uni_clock_ns() - t0) / (double)iters;
    }
    qsort(samples, (size_t)n, sizeof samples[0], uni_bench_cmp);
    double median = n % 2 ? samples[n / 2] : (samples[n / 2 - 1] + samples[n / 2]) / 2;
    double dev[100];
    for (int i = 0; i < n; i++) dev[i] = samples[i] > median ? samples[i] - median : median - samples[i];
    qsort(dev, (size_t)n, sizeof dev[0], uni_bench_cmp);
    double mad = n % 2 ? dev[n / 2] : (dev[n / 2 - 1] + dev[n / 2]) / 2;
    printf("bench\t%s\t%.3f\t%.3f\t%.3f\t%.3f\t%lld\t%d\n", name, median, samples[0], samples[n - 1], mad, (long long)iters, n);
    fflush(stdout);
}

/* Set once a server contains panics (`uni_contain`, in the async runtime): a panic on the main
 * thread calls it, and it goes back to the event loop when the panic can fail only the request
 * it happened in, or returns. */
UNI_GLOBAL void (*uni_panic_hook)(void);
/* Code a panic must end the program in even there: a `drop` running, or a Uni function that C
 * called, whose C frames cannot be gone back through. */
UNI_GLOBAL _Thread_local int uni_no_contain;

static UNI_NORETURN void uni_trap(int line, int col, const char *fmt, ...) {
    fflush(stdout);
    va_list ap;
    va_start(ap, fmt);
    bool color = uni_color_err();
    fputs(color ? "\x1b[1;31mpanic:\x1b[0m \x1b[1m" : "panic: ", stderr);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    if (color) fputs("\x1b[0m", stderr);
    const char *file = uni_source_path;
    if (line >= 1000000 && uni_source_files) {
        file = uni_source_files[line / 1000000 - 1];
        line %= 1000000;
    }
    fprintf(stderr, color ? "\n  \x1b[94m-->\x1b[0m %s:%d:%d\n" : "\n  --> %s:%d:%d\n", file, line, col);
#ifdef UNI_HAS_BACKTRACE
    /* UNI_BACKTRACE=1: the native calls that led here, for a panic that is hard to place. */
    {
        const char *want = getenv("UNI_BACKTRACE");
        if (want && want[0] == '1') {
            void *frames[64];
            int n = backtrace(frames, 64);
            backtrace_symbols_fd(frames, n, 2);
        }
    }
#endif
    /* A test's own failure goes back to the test; on any other thread the jump would land on a
     * stack that is not this thread's, so a panic there ends the program. */
    if (uni_test_active && uni_is_main) longjmp(uni_test_jmp, 1);
    if (uni_panic_hook && uni_is_main) uni_panic_hook();
    exit(101);
}

/* Debug builds: a view into a `shared mut` object is used after the object was changed
   through another handle. `now` and `then` are the object's change counters. */
typedef uint32_t (*uni_ver_fn)(void *);
/* Counts a call as holding a place a `var` view points into, or no longer holding it. */
typedef void (*uni_hold_fn)(void *, int32_t);

/* A `shared mut` object is changed while a call in progress was given what is changed. */
static inline void uni_hold_check(uint32_t held, int line, int col) {
    if (__builtin_expect(held != 0, 0)) uni_trap(line, col, "a `shared mut` value was changed while a call was using it");
}

/* The places that calls on this thread hold now, and by how much each (1, or 0x10000 for a
 * place lent as `mut`, see `uni_lent_check`), so that a panic contained in a request can let go
 * of those that the frames it skipped held. `uni_hold_off` takes its place out wherever it is,
 * since a call's holds end in the order they began. A thread that ever holds more than fit
 * stops keeping them, and panics on it are no longer contained. */
#define UNI_HOLDS 256
UNI_GLOBAL _Thread_local uint32_t *uni_holds[UNI_HOLDS];
UNI_GLOBAL _Thread_local uint32_t uni_hold_by[UNI_HOLDS];
UNI_GLOBAL _Thread_local int uni_nholds;
UNI_GLOBAL _Thread_local bool uni_holds_lost;

static inline void uni_hold_on(uint32_t *h, uint32_t by) {
    *h += by;
    if (__builtin_expect(uni_nholds < UNI_HOLDS, 1)) {
        uni_holds[uni_nholds] = h;
        uni_hold_by[uni_nholds] = by;
    } else {
        uni_holds_lost = true;
    }
    uni_nholds++;
}

static void uni_hold_unlist(uint32_t *h, uint32_t by, int n) {
    for (int i = n - 1; i >= 0; i--) {
        if (uni_holds[i] == h && uni_hold_by[i] == by) {
            uni_holds[i] = uni_holds[n];
            uni_hold_by[i] = uni_hold_by[n];
            return;
        }
    }
}

static inline void uni_hold_off(uint32_t *h, uint32_t by) {
    *h -= by;
    int n = --uni_nholds;
    if (__builtin_expect(n < UNI_HOLDS && (uni_holds[n] != h || uni_hold_by[n] != by), 0)) uni_hold_unlist(h, by, n);
}

/* A view is made, through a handle, of a `shared mut` place a call in progress was given as `mut`:
   the call may change it through its parameter while the view is used. Such holds count in the
   upper half of a hold counter. */
static inline void uni_lent_check(uint32_t lent, int line, int col) {
    if (__builtin_expect(lent != 0, 0)) uni_trap(line, col, "a `shared mut` value was viewed while a call was changing it");
}

/* A new shared object: its change and hold counters, which follow the value, start at zero.
   A type with none has nothing after the value but padding. */
#define UNI_RC_ZERO(p)                                                                                             \
    memset((char *)&(p)->value + sizeof (p)->value, 0, sizeof *(p) - offsetof(__typeof__(*(p)), value) - sizeof (p)->value)

static inline void uni_view_check(uint32_t now, uint32_t then, int line, int col) {
    if (__builtin_expect(now != then, 0)) uni_trap(line, col, "a `shared mut` value was changed while a view of it was still in use");
}

static UNI_NORETURN void uni_oom(void) {
    fputs("panic: out of memory\n", stderr);
    exit(101);
}

/* ---------- stack overflow ---------- */

/* Calls nested too deeply (endless recursion, or copying, printing or comparing a very long
 * chain of boxes) run into the guard page below a thread's stack. Without a handler that is a
 * bare SIGSEGV, which `uni run` could only report as a signal; with one, the program panics
 * as it does for any other bug. The handler runs on a stack of its own (`sigaltstack`), set up
 * for the main thread in `uni_init` and for each worker thread as it starts. A fault that is not
 * next to the stack pointer, or a SIGSEGV or SIGBUS sent by `kill` or `raise`, is not an
 * overflow: it ends the program by its signal, or goes to a handler installed before `uni_init`,
 * as it would without this one. Sanitizers report overflows themselves, so their builds keep
 * their own handlers. */
#if defined(__wasi__)
/* WebAssembly has no signals: an overflow traps, and the host reports it. */
#define UNI_NO_STACK_HANDLER 1
#elif defined(__SANITIZE_ADDRESS__) || defined(__SANITIZE_THREAD__)
#define UNI_NO_STACK_HANDLER 1
#elif defined(__has_feature)
#if __has_feature(address_sanitizer) || __has_feature(thread_sanitizer)
#define UNI_NO_STACK_HANDLER 1
#endif
#endif

#ifndef __wasi__
UNI_GLOBAL struct sigaction uni_segv_old;
UNI_GLOBAL struct sigaction uni_bus_old;
/* The handler's stack on this thread, kept where leak checkers see it. */
UNI_GLOBAL _Thread_local void *uni_altstack;

/* The stack pointer where the fault happened; 0 where it cannot be read. */
static uintptr_t uni_fault_sp(void *ctx) {
    ucontext_t *uc = (ucontext_t *)ctx;
    (void)uc;
#if defined(__APPLE__) && defined(__x86_64__)
    return (uintptr_t)uc->uc_mcontext->__ss.__rsp;
#elif defined(__APPLE__) && defined(__aarch64__) && defined(__darwin_arm_thread_state64_get_sp)
    return (uintptr_t)__darwin_arm_thread_state64_get_sp(uc->uc_mcontext->__ss);
#elif defined(__APPLE__) && defined(__aarch64__)
    return (uintptr_t)uc->uc_mcontext->__ss.__sp;
#elif defined(__linux__) && defined(__x86_64__)
    return (uintptr_t)uc->uc_mcontext.gregs[15]; /* REG_RSP */
#elif defined(__linux__) && defined(__i386__)
    return (uintptr_t)uc->uc_mcontext.gregs[7]; /* REG_ESP */
#elif defined(__linux__) && defined(__aarch64__)
    return (uintptr_t)uc->uc_mcontext.sp;
#elif defined(__linux__) && defined(__arm__)
    return (uintptr_t)uc->uc_mcontext.arm_sp;
#else
    return 0;
#endif
}

static void uni_stack_fault(int sig, siginfo_t *info, void *ctx) {
    uintptr_t at = (uintptr_t)info->si_addr, sp = uni_fault_sp(ctx);
    /* Sent by `kill` or `raise` rather than by a fault: Linux numbers those 0 or below, but macOS
       gives `SI_USER` and `SI_QUEUE` positive numbers. */
    bool sent = info->si_code <= 0 || info->si_code == SI_USER || info->si_code == SI_QUEUE;
    /* An overflow faults just below the stack pointer (a frame being pushed, or a probe of a
       large one) or above it, inside a large frame that went past the end: memory there is the
       thread's own stack, which only faults where it ends. Any other address is some other
       fault. */
    if (!sent && sp && at < sp + 1024 * 1024 && at + 256 * 1024 > sp) {
        fflush(stdout);
        static const char plain[] = "panic: stack overflow: calls are nested too deeply\n";
        static const char color[] = "\x1b[1;31mpanic:\x1b[0m \x1b[1mstack overflow: calls are nested too deeply\x1b[0m\n";
        if (uni_color_known == 1) {
            ssize_t w = write(2, color, sizeof color - 1);
            (void)w;
        } else {
            ssize_t w = write(2, plain, sizeof plain - 1);
            (void)w;
        }
        _exit(101);
    }
    const struct sigaction *old = sig == SIGSEGV ? &uni_segv_old : &uni_bus_old;
    sigaction(sig, old, NULL);
    if (old->sa_handler == SIG_DFL) {
        /* Nothing else handles it: the program ends by the signal here and now, whether it was a
           fault or sent by `kill` or `raise`, which macOS gives a fault's code (SEGV_ACCERR) so
           that the two cannot be told apart there. It is unblocked first, as a signal sent while
           its handler runs waits, and macOS does not deliver it as the handler returns. */
        sigset_t set;
        sigemptyset(&set);
        sigaddset(&set, sig);
        pthread_sigmask(SIG_UNBLOCK, &set, NULL);
        raise(sig);
        _exit(128 + sig);
    }
    if (old->sa_handler == SIG_IGN) return;
    /* A handler installed before `uni_init` (by a library's constructor, say) is called as the
       system would have called it: with its own mask, and after going back to the default if it
       asked for that. A signal sent by `kill` or `raise` cannot be told from a fault on macOS,
       and a sent one does not happen again when this handler returns; a fault the earlier
       handler returns from happens again, and goes to it, as it would without this handler. */
    pthread_sigmask(SIG_BLOCK, &old->sa_mask, NULL);
    if (old->sa_flags & SA_NODEFER) {
        sigset_t set;
        sigemptyset(&set);
        sigaddset(&set, sig);
        pthread_sigmask(SIG_UNBLOCK, &set, NULL);
    }
    if (old->sa_flags & SA_RESETHAND) {
        struct sigaction dfl;
        memset(&dfl, 0, sizeof dfl);
        dfl.sa_handler = SIG_DFL;
        sigemptyset(&dfl.sa_mask);
        sigaction(sig, &dfl, NULL);
    }
    if (old->sa_flags & SA_SIGINFO) old->sa_sigaction(sig, info, ctx);
    else old->sa_handler(sig);
}

/* What was there before, with a default or ignored disposition told by its handler alone.
   macOS keeps `SA_SIGINFO` in the flags it reports for a signal whose handler a parent had
   installed with it, after `exec` has put the default back: under `uni run` or `cargo test`,
   whose Rust runtime handles SIGSEGV and SIGBUS, the old disposition reads as `SA_SIGINFO` with
   a null handler, which the handler above would call. Its flags are cleared, so that it is
   taken, and put back, as the plain default it is. */
static void uni_fault_old(struct sigaction *old) {
    if (old->sa_handler == SIG_DFL || old->sa_handler == SIG_IGN) old->sa_flags = 0;
}

/* A stack for the handler on this thread; the first call also installs the handler. */
#endif

static void uni_stack_guard(void) {
#ifndef UNI_NO_STACK_HANDLER
    stack_t ss;
    ss.ss_size = 64 * 1024;
    ss.ss_sp = malloc(ss.ss_size);
    ss.ss_flags = 0;
    if (!ss.ss_sp || sigaltstack(&ss, NULL) != 0) {
        free(ss.ss_sp);
        return;
    }
    uni_altstack = ss.ss_sp;
    if (uni_is_main) {
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_sigaction = uni_stack_fault;
        sa.sa_flags = SA_SIGINFO | SA_ONSTACK;
        sigemptyset(&sa.sa_mask);
        sigaction(SIGSEGV, &sa, &uni_segv_old);
        sigaction(SIGBUS, &sa, &uni_bus_old);
        uni_fault_old(&uni_segv_old);
        uni_fault_old(&uni_bus_old);
    }
#endif
}

/* A thread that ends gives back what `uni_stack_guard` took. */
static void uni_stack_unguard(void) {
#ifndef UNI_NO_STACK_HANDLER
    if (!uni_altstack) return;
    stack_t off;
    memset(&off, 0, sizeof off);
    off.ss_flags = SS_DISABLE;
    sigaltstack(&off, NULL);
    free(uni_altstack);
    uni_altstack = NULL;
#endif
}

static inline void *uni_alloc(size_t size) {
    void *p = malloc(size);
    if (__builtin_expect(p == NULL && size != 0, 0)) uni_oom();
    return p;
}

static inline void *uni_alloc_zeroed(size_t count, size_t size) {
    void *p = calloc(count, size);
    if (__builtin_expect(p == NULL && count != 0 && size != 0, 0)) uni_oom();
    return p;
}

/* `alloc<T>(count)`: uninitialized memory for `count` values. */
static void *uni_alloc_array(int64_t count, size_t elem, int line, int col) {
    if (count < 0) uni_trap(line, col, "cannot allocate %lld values", (long long)count);
    if (elem && (uint64_t)count > SIZE_MAX / elem) uni_oom();
    size_t n = (size_t)count * elem;
    return uni_alloc(n ? n : 1);
}

/* ---------- arenas ---------- */

typedef struct uni_arena_chunk {
    struct uni_arena_chunk *prev;
    size_t size;
} uni_arena_chunk;

typedef struct uni_arena {
    uni_arena_chunk *chunk;
    uint8_t *ptr, *end;
} uni_arena;

static void uni_arena_grow(uni_arena *a, size_t need) {
    size_t size = need < 4096 ? 4096 : need;
    if (a->chunk && size < a->chunk->size * 2) size = a->chunk->size * 2;
    uni_arena_chunk *c = (uni_arena_chunk *)uni_alloc(sizeof(uni_arena_chunk) + size);
    c->prev = a->chunk;
    c->size = size;
    a->chunk = c;
    a->ptr = (uint8_t *)(c + 1);
    a->end = a->ptr + size;
}

static uni_arena uni_arena_new(int64_t bytes) {
    uni_arena a = {0};
    uni_arena_grow(&a, bytes > 0 ? (size_t)bytes : 0);
    return a;
}

static void *uni_arena_alloc(uni_arena *a, int64_t count, size_t elem, size_t align, int line, int col) {
    if (count < 0) uni_trap(line, col, "cannot allocate %lld values", (long long)count);
    if (elem && (uint64_t)count > SIZE_MAX / elem / 2) uni_oom();
    size_t n = (size_t)count * elem;
    uintptr_t p = ((uintptr_t)a->ptr + align - 1) & ~(uintptr_t)(align - 1);
    if (!a->chunk || p + n > (uintptr_t)a->end) {
        uni_arena_grow(a, n + align);
        p = ((uintptr_t)a->ptr + align - 1) & ~(uintptr_t)(align - 1);
    }
    a->ptr = (uint8_t *)(p + n);
    return (void *)p;
}

static void uni_arena_release(uni_arena *a) {
    uni_arena_chunk *c = a->chunk;
    while (c) {
        uni_arena_chunk *prev = c->prev;
        free(c);
        c = prev;
    }
    a->chunk = NULL;
    a->ptr = a->end = NULL;
}

/* Room for `n` values of `elem` bytes: `List.with_capacity(n)` and `List.filled(v, n)`. A count
 * whose size does not fit in memory is out of memory, not a small block that the next write
 * runs past. */
static inline void *uni_alloc_n(int64_t n, size_t elem) {
    if (elem && (uint64_t)n > SIZE_MAX / elem) uni_oom();
    return uni_alloc((size_t)n * elem);
}

/* The next capacity of something that holds `cap` and needs `need`: doubled until it is enough,
 * or `need` itself where doubling would overflow. */
static inline int64_t uni_grown(int64_t cap, int64_t need) {
    int64_t c = cap;
    while (c < need) c = c > INT64_MAX / 2 ? need : c * 2;
    return c;
}

static void uni_grow(void **ptr, int64_t *cap, int64_t need, size_t elem) {
    int64_t c = uni_grown(*cap > 0 ? *cap : 4, need);
    if (elem && (uint64_t)c > SIZE_MAX / elem) uni_oom();
    void *p = realloc(*ptr, (size_t)c * elem);
    if (p == NULL) uni_oom();
    *ptr = p;
    *cap = c;
}

/* Bounds checks, in every build. The test is one unsigned comparison (a length is never
   negative, so a negative index compares as a huge one), marked unlikely, and the trap is a
   separate cold function, so the code in a loop is a compare and a branch the C compiler can
   move out of the loop or drop when it can prove the index is in range. */
static UNI_NORETURN UNI_COLD void uni_trap_index(int64_t i, int64_t len, int line, int col) {
    uni_trap(line, col, "index %lld is out of bounds for length %lld", (long long)i, (long long)len);
}

static UNI_NORETURN UNI_COLD void uni_trap_slice(int64_t lo, int64_t hi, int64_t len, int line, int col) {
    uni_trap(line, col, "slice %lld..%lld is out of bounds for length %lld", (long long)lo, (long long)hi, (long long)len);
}

static inline int64_t uni_check_index(int64_t i, int64_t len, int line, int col) {
    if (__builtin_expect((uint64_t)i >= (uint64_t)len, 0)) uni_trap_index(i, len, line, col);
    return i;
}

/* An index check in a `for` loop over the indexes: `in_range` was worked out once, before the
   loop, and says every index the loop gives is in bounds. It does not change in the loop, so
   the C compiler makes a copy of the loop without the check for when it holds. */
static inline int64_t uni_check_loop_index(int64_t i, int64_t len, int64_t in_range, int line, int col) {
    if (__builtin_expect(!in_range && (uint64_t)i >= (uint64_t)len, 0)) uni_trap_index(i, len, line, col);
    return i;
}

static inline void uni_check_slice(int64_t lo, int64_t hi, int64_t len, int line, int col) {
    if (__builtin_expect((uint64_t)hi > (uint64_t)len || (uint64_t)lo > (uint64_t)hi, 0)) uni_trap_slice(lo, hi, len, line, col);
}

static inline int64_t uni_check_step(int64_t step, int line, int col) {
    if (step <= 0) uni_trap(line, col, "a range step must be positive, found %lld", (long long)step);
    return step;
}

/* Checked integer arithmetic for debug builds. */
#define UNI_CHECKED(NAME, T, FMT, CAST)                                                                          \
    static inline T uni_add_##NAME(T a, T b, int line, int col) {                                                \
        T r;                                                                                                      \
        if (__builtin_add_overflow(a, b, &r)) uni_trap(line, col, "integer overflow: " FMT " + " FMT " does not fit in `" #NAME "`", (CAST)a, (CAST)b); \
        return r;                                                                                                 \
    }                                                                                                             \
    static inline T uni_sub_##NAME(T a, T b, int line, int col) {                                                \
        T r;                                                                                                      \
        if (__builtin_sub_overflow(a, b, &r)) uni_trap(line, col, "integer overflow: " FMT " - " FMT " does not fit in `" #NAME "`", (CAST)a, (CAST)b); \
        return r;                                                                                                 \
    }                                                                                                             \
    static inline T uni_mul_##NAME(T a, T b, int line, int col) {                                                \
        T r;                                                                                                      \
        if (__builtin_mul_overflow(a, b, &r)) uni_trap(line, col, "integer overflow: " FMT " * " FMT " does not fit in `" #NAME "`", (CAST)a, (CAST)b); \
        return r;                                                                                                 \
    }                                                                                                             \
    static inline T uni_div_##NAME(T a, T b, int line, int col) {                                                \
        if (b == 0) uni_trap(line, col, "division by zero: " FMT " / 0", (CAST)a);                                \
        if ((T)-1 < 0 && b == (T)-1 && a == (T)((unsigned long long)1 << (sizeof(T) * 8 - 1))) uni_trap(line, col, "integer overflow: " FMT " / -1 does not fit in `" #NAME "`", (CAST)a); \
        return (T)(a / b);                                                                                        \
    }                                                                                                             \
    static inline T uni_rem_##NAME(T a, T b, int line, int col) {                                                \
        if (b == 0) uni_trap(line, col, "division by zero: " FMT " %% 0", (CAST)a);                               \
        if ((T)-1 < 0 && b == (T)-1 && a == (T)((unsigned long long)1 << (sizeof(T) * 8 - 1))) uni_trap(line, col, "integer overflow: " FMT " %% -1 does not fit in `" #NAME "`", (CAST)a); \
        if ((T)-1 < 0 && b == (T)-1) return 0;                                                                    \
        return (T)(a % b);                                                                                        \
    }                                                                                                             \
    static inline T uni_neg_##NAME(T a, int line, int col) {                                                     \
        T r;                                                                                                      \
        if (__builtin_sub_overflow((T)0, a, &r)) uni_trap(line, col, "integer overflow: -(" FMT ") does not fit in `" #NAME "`", (CAST)a); \
        return r;                                                                                                 \
    }                                                                                                             \
    static inline T uni_shl_##NAME(T a, int64_t b, int line, int col) {                                          \
        if (b < 0 || b >= (int64_t)(sizeof(T) * 8)) uni_trap(line, col, "shift by %lld is out of range for `" #NAME "`", (long long)b); \
        return (T)((uint64_t)a << b);                                                                             \
    }                                                                                                             \
    static inline T uni_shr_##NAME(T a, int64_t b, int line, int col) {                                          \
        if (b < 0 || b >= (int64_t)(sizeof(T) * 8)) uni_trap(line, col, "shift by %lld is out of range for `" #NAME "`", (long long)b); \
        return (T)(a >> b);                                                                                       \
    }

/* Release builds: division by zero stops the program as in a debug build; the rest of the
 * division is C's. */
#define UNI_DIVIDE(NAME, T, FMT, CAST)                                                                           \
    static UNI_NORETURN UNI_COLD void uni_trap_div_##NAME(T a, bool rem, int line, int col) {                    \
        if (rem) uni_trap(line, col, "division by zero: " FMT " %% 0", (CAST)a);                                 \
        uni_trap(line, col, "division by zero: " FMT " / 0", (CAST)a);                                           \
    }                                                                                                             \
    static inline T uni_rdiv_##NAME(T a, T b, int line, int col) {                                               \
        if (__builtin_expect(b == 0, 0)) uni_trap_div_##NAME(a, false, line, col);                                \
        return (T)(a / b);                                                                                        \
    }                                                                                                             \
    static inline T uni_rrem_##NAME(T a, T b, int line, int col) {                                               \
        if (__builtin_expect(b == 0, 0)) uni_trap_div_##NAME(a, true, line, col);                                 \
        return (T)(a % b);                                                                                        \
    }

UNI_DIVIDE(i8, int8_t, "%lld", long long)
UNI_DIVIDE(i16, int16_t, "%lld", long long)
UNI_DIVIDE(i32, int32_t, "%lld", long long)
UNI_DIVIDE(i64, int64_t, "%lld", long long)
UNI_DIVIDE(u8, uint8_t, "%llu", unsigned long long)
UNI_DIVIDE(u16, uint16_t, "%llu", unsigned long long)
UNI_DIVIDE(u32, uint32_t, "%llu", unsigned long long)
UNI_DIVIDE(u64, uint64_t, "%llu", unsigned long long)

UNI_CHECKED(i8, int8_t, "%lld", long long)
UNI_CHECKED(i16, int16_t, "%lld", long long)
UNI_CHECKED(i32, int32_t, "%lld", long long)
UNI_CHECKED(i64, int64_t, "%lld", long long)
UNI_CHECKED(u8, uint8_t, "%llu", unsigned long long)
UNI_CHECKED(u16, uint16_t, "%llu", unsigned long long)
UNI_CHECKED(u32, uint32_t, "%llu", unsigned long long)
UNI_CHECKED(u64, uint64_t, "%llu", unsigned long long)

/* `math.min` and `math.max`. C's `fmin` may give either zero for -0.0 and 0.0, and compilers
   fold it differently at different optimisation levels; here -0.0 is the smaller. A NaN gives
   the other value, as `fmin` does. */
#define UNI_MINMAX(T, SUF)                                                                         \
    static inline T uni_min##SUF(T a, T b) {                                                       \
        if (a != a) return b;                                                                      \
        if (b != b) return a;                                                                      \
        if (a == b) return signbit(a) ? a : b;                                                     \
        return a < b ? a : b;                                                                      \
    }                                                                                              \
    static inline T uni_max##SUF(T a, T b) {                                                       \
        if (a != a) return b;                                                                      \
        if (b != b) return a;                                                                      \
        if (a == b) return signbit(a) ? b : a;                                                     \
        return a > b ? a : b;                                                                      \
    }                                                                                              \
    static inline T uni_clamp##SUF(T x, T lo, T hi) { return uni_max##SUF(lo, uni_min##SUF(x, hi)); }
UNI_MINMAX(double, )
UNI_MINMAX(float, f)

/* The same of integers, signed and unsigned: every type of them fits in 64 bits. */
#define UNI_MINMAX_INT(T, SUF)                                                                     \
    static inline T uni_min##SUF(T a, T b) { return a < b ? a : b; }                               \
    static inline T uni_max##SUF(T a, T b) { return a > b ? a : b; }                               \
    static inline T uni_clamp##SUF(T x, T lo, T hi) { return uni_max##SUF(lo, uni_min##SUF(x, hi)); }
UNI_MINMAX_INT(int64_t, i)
UNI_MINMAX_INT(uint64_t, u)

/* ---------- text ---------- */

static inline uni_str uni_as_str(uni_String s) {
    return (uni_str){s.ptr, s.len};
}

static void uni_string_reserve(uni_String *s, int64_t extra) {
    int64_t need;
    if (__builtin_add_overflow(s->len, extra, &need)) uni_oom();
    if (need <= s->cap) return;
    int64_t c = uni_grown(s->cap > 0 ? s->cap : 16, need);
    uint8_t *p;
    if (s->cap == 0) {
        p = (uint8_t *)uni_alloc((size_t)c);
        if (s->len) memcpy(p, s->ptr, (size_t)s->len);
    } else {
        p = (uint8_t *)realloc(s->ptr, (size_t)c);
        if (p == NULL) uni_oom();
    }
    s->ptr = p;
    s->cap = c;
}

/* Inline, so that a copy of a known size (a piece of an interpolation) is a store or two and
 * only growing the buffer is a call. A literal's text (`cap` 0) has no room, so it is copied. */
static inline void uni_string_push_bytes(uni_String *s, const void *p, int64_t n) {
    if (n <= 0) return;
    if (__builtin_expect(s->cap - s->len < n, 0)) uni_string_reserve(s, n);
    memcpy(s->ptr + s->len, p, (size_t)n);
    s->len += n;
}

static inline void uni_string_push(uni_String *s, uni_str t) {
    uni_string_push_bytes(s, t.ptr, t.len);
}

static int uni_utf8_encode(uint32_t c, uint8_t *out) {
    if (c < 0x80) {
        out[0] = (uint8_t)c;
        return 1;
    }
    if (c < 0x800) {
        out[0] = (uint8_t)(0xC0 | (c >> 6));
        out[1] = (uint8_t)(0x80 | (c & 0x3F));
        return 2;
    }
    if (c < 0x10000) {
        out[0] = (uint8_t)(0xE0 | (c >> 12));
        out[1] = (uint8_t)(0x80 | ((c >> 6) & 0x3F));
        out[2] = (uint8_t)(0x80 | (c & 0x3F));
        return 3;
    }
    out[0] = (uint8_t)(0xF0 | (c >> 18));
    out[1] = (uint8_t)(0x80 | ((c >> 12) & 0x3F));
    out[2] = (uint8_t)(0x80 | ((c >> 6) & 0x3F));
    out[3] = (uint8_t)(0x80 | (c & 0x3F));
    return 4;
}

/* The character at the start of `p` (`n` > 0 bytes) and its width in bytes. Bytes that are not
 * valid UTF-8 read as U+FFFD, one byte at a time. */
static uint32_t uni_utf8_decode(const uint8_t *p, int64_t n, int64_t *w) {
    static const uint32_t least[5] = {0, 0, 0x80, 0x800, 0x10000};
    uint32_t c = p[0];
    *w = 1;
    if (c < 0x80) return c;
    int len = c >= 0xF0 ? 4 : c >= 0xE0 ? 3 : c >= 0xC0 ? 2 : 0;
    if (len == 0 || len > n || c > 0xF4) return 0xFFFD;
    uint32_t v = c & (0x7Fu >> len);
    for (int i = 1; i < len; i++) {
        if ((p[i] & 0xC0) != 0x80) return 0xFFFD;
        v = (v << 6) | (p[i] & 0x3F);
    }
    if (v < least[len] || v > 0x10FFFF || (v >= 0xD800 && v <= 0xDFFF)) return 0xFFFD;
    *w = len;
    return v;
}

static inline void uni_string_push_char(uni_String *s, uint32_t c) {
    uint8_t buf[4];
    int n = uni_utf8_encode(c, buf);
    uni_string_push_bytes(s, buf, n);
}

static inline void uni_string_clear(uni_String *s) {
    if (s->cap == 0) s->ptr = NULL;
    s->len = 0;
}

static inline void uni_string_drop(uni_String *s) {
    if (s->cap) free(s->ptr);
}

static uni_String uni_str_to_string(uni_str t) {
    uni_String s = {0};
    uni_string_push(&s, t);
    return s;
}

/* `text.to_c()`: a copy with a NUL byte after the text, which is not counted in `len`. */
static uni_String uni_str_to_c(uni_str t) {
    uni_String s = {0};
    s.ptr = (uint8_t *)uni_alloc((size_t)t.len + 1);
    s.cap = t.len + 1;
    if (t.len) memcpy(s.ptr, t.ptr, (size_t)t.len);
    s.ptr[t.len] = 0;
    s.len = t.len;
    return s;
}

/* `s` before a byte of it is written in place (`s[i] = b`, `mut s[i]`): text that came from a
 * literal (capacity 0) is in read-only memory and shared with every copy of it, so it is
 * copied first, into memory of its own. */
static inline uni_String *uni_string_own(uni_String *s) {
    if (__builtin_expect(s->cap == 0 && s->len > 0, 0)) {
        uint8_t *p = (uint8_t *)uni_alloc((size_t)s->len);
        memcpy(p, s->ptr, (size_t)s->len);
        s->ptr = p;
        s->cap = s->len;
    }
    return s;
}

static inline uni_String uni_string_copy(uni_String s) {
    if (s.cap == 0) return s; /* static text is shared */
    return uni_str_to_string(uni_as_str(s));
}

static inline bool uni_str_eq(uni_str a, uni_str b) {
    return a.len == b.len && (a.len == 0 || memcmp(a.ptr, b.ptr, (size_t)a.len) == 0);
}

static inline int uni_str_cmp(uni_str a, uni_str b) {
    int64_t n = a.len < b.len ? a.len : b.len;
    int c = n ? memcmp(a.ptr, b.ptr, (size_t)n) : 0;
    if (c) return c;
    return a.len < b.len ? -1 : a.len > b.len ? 1 : 0;
}

static inline bool uni_str_starts_with(uni_str a, uni_str b) {
    return b.len <= a.len && (b.len == 0 || memcmp(a.ptr, b.ptr, (size_t)b.len) == 0);
}

static inline bool uni_str_ends_with(uni_str a, uni_str b) {
    return b.len <= a.len && (b.len == 0 || memcmp(a.ptr + a.len - b.len, b.ptr, (size_t)b.len) == 0);
}

/* Where `b` first is in `a` at `from` or later, or -1. `memchr` goes to the next place that
 * starts as `b` does, many bytes at a time. */
static int64_t uni_str_find_from(uni_str a, uni_str b, int64_t from) {
    if (b.len == 0) return from;
    int64_t last = a.len - b.len;
    for (int64_t i = from; i <= last; i++) {
        if (a.ptr[i] != b.ptr[0]) {
            const uint8_t *p = (const uint8_t *)memchr(a.ptr + i, b.ptr[0], (size_t)(last - i + 1));
            if (!p) return -1;
            i = p - a.ptr;
        }
        if (memcmp(a.ptr + i, b.ptr, (size_t)b.len) == 0) return i;
    }
    return -1;
}

static int64_t uni_str_find(uni_str a, uni_str b) {
    return uni_str_find_from(a, b, 0);
}

static int64_t uni_str_rfind(uni_str a, uni_str b) {
    for (int64_t i = a.len - b.len; i >= 0; i--) {
        if (b.len == 0 || (a.ptr[i] == b.ptr[0] && memcmp(a.ptr + i, b.ptr, (size_t)b.len) == 0)) return i;
    }
    return -1;
}

/* Whether `i` is where a character of `a` begins, or its end. */
static inline bool uni_str_is_char_boundary(uni_str a, int64_t i) {
    return i == 0 || i == a.len || (i > 0 && i < a.len && (a.ptr[i] & 0xC0) != 0x80);
}

/* The last such offset at or before `i`, and the first at or after it. */
static int64_t uni_str_floor_char_boundary(uni_str a, int64_t i) {
    if (i >= a.len) return a.len;
    while (i > 0 && (a.ptr[i] & 0xC0) == 0x80) i--;
    return i > 0 ? i : 0;
}

static int64_t uni_str_ceil_char_boundary(uni_str a, int64_t i) {
    if (i <= 0) return 0;
    while (i < a.len && (a.ptr[i] & 0xC0) == 0x80) i++;
    return i < a.len ? i : a.len;
}

/* The first `n` characters of `a`, or all of it. */
static uni_str uni_str_take_chars(uni_str a, int64_t n) {
    int64_t i = 0;
    for (; n > 0 && i < a.len; n--) i = uni_str_ceil_char_boundary(a, i + 1);
    return (uni_str){a.ptr, i};
}

static inline bool uni_str_contains(uni_str a, uni_str b) {
    return uni_str_find(a, b) >= 0;
}

static bool uni_str_contains_char(uni_str a, uint32_t c) {
    uint8_t buf[4];
    int n = uni_utf8_encode(c, buf);
    return uni_str_find(a, (uni_str){buf, n}) >= 0;
}

static uni_str uni_str_trim(uni_str a) {
    int64_t lo = 0, hi = a.len;
    while (lo < hi && (a.ptr[lo] == ' ' || a.ptr[lo] == '\t' || a.ptr[lo] == '\n' || a.ptr[lo] == '\r')) lo++;
    while (hi > lo && (a.ptr[hi - 1] == ' ' || a.ptr[hi - 1] == '\t' || a.ptr[hi - 1] == '\n' || a.ptr[hi - 1] == '\r')) hi--;
    return (uni_str){UNI_PADD(a.ptr, lo), hi - lo};
}

static uni_String uni_str_to_upper(uni_str a) {
    uni_String s = uni_str_to_string(a);
    for (int64_t i = 0; i < s.len; i++)
        if (s.ptr[i] >= 'a' && s.ptr[i] <= 'z') s.ptr[i] -= 32;
    return s;
}

static uni_String uni_str_replace(uni_str a, uni_str from, uni_str to) {
    uni_String s = {0};
    if (from.len == 0) {
        uni_string_push(&s, a);
        return s;
    }
    int64_t start = 0;
    for (int64_t i; (i = uni_str_find_from(a, from, start)) >= 0; start = i + from.len) {
        uni_string_push(&s, (uni_str){a.ptr + start, i - start});
        uni_string_push(&s, to);
    }
    uni_string_push(&s, (uni_str){UNI_PADD(a.ptr, start), a.len - start});
    return s;
}

/* `n` copies of `a`: the whole length reserved once, `a` copied in, then what is there copied
 * after itself until it is long enough, so a long repeat is a few dozen `memcpy`s rather than
 * one for each copy. */
static uni_String uni_str_repeat(uni_str a, int64_t n) {
    uni_String s = {0};
    if (n <= 0 || a.len == 0) return s;
    int64_t total;
    if (__builtin_mul_overflow(a.len, n, &total)) uni_oom();
    uni_string_reserve(&s, total);
    memcpy(s.ptr, a.ptr, (size_t)a.len);
    int64_t have = a.len;
    while (have < total) {
        int64_t more = have < total - have ? have : total - have;
        memcpy(s.ptr + have, s.ptr, (size_t)more);
        have += more;
    }
    s.len = total;
    return s;
}

/* At most `n` characters: `a`, or as much of it as leaves room for an ellipsis. */
static uni_String uni_str_shorten(uni_str a, int64_t n) {
    if (n <= 0) return (uni_String){0};
    if (uni_str_take_chars(a, n).len == a.len) return uni_str_to_string(a);
    uni_String s = uni_str_to_string(uni_str_take_chars(a, n - 1));
    uni_string_push_bytes(&s, "\xE2\x80\xA6", 3);
    return s;
}

static uni_String uni_str_to_lower(uni_str a) {
    uni_String s = uni_str_to_string(a);
    for (int64_t i = 0; i < s.len; i++)
        if (s.ptr[i] >= 'A' && s.ptr[i] <= 'Z') s.ptr[i] += 32;
    return s;
}

static inline uni_str uni_str_slice(uni_str a, int64_t lo, int64_t hi, bool check, int line, int col) {
    if (check) uni_check_slice(lo, hi, a.len, line, col);
    return (uni_str){UNI_PADD(a.ptr, lo), hi - lo};
}

/* ---------- output ---------- */

static inline uni_out uni_out_string(uni_String *s) {
    return (uni_out){NULL, s};
}

/* The first error writing standard output, other than `EPIPE`; reported as the program ends. */
UNI_GLOBAL int uni_stdout_error;

/* Output that could not be written. A reader that has gone (`EPIPE`, as when `prog | head` has
 * read enough) ends the program at once and quietly with `SIGPIPE`, as it ends a C program: the
 * signal is caught (`uni_init`) only so that a write to any other pipe fails with an error
 * rather than ending the program. Any other failure of standard output, such as a full disk, is
 * reported once, when the program ends, which then ends with status 1 (`uni_check_stdout`). */
static UNI_COLD void uni_out_failed(FILE *f) {
    int code = errno;
#ifndef __wasi__
    if (code == EPIPE) {
        signal(SIGPIPE, SIG_DFL);
        sigset_t set;
        sigemptyset(&set);
        sigaddset(&set, SIGPIPE);
        sigprocmask(SIG_UNBLOCK, &set, NULL);
        raise(SIGPIPE);
        _exit(128 + SIGPIPE);
    }
#endif
    int none = 0;
    if (f == stdout) __atomic_compare_exchange_n(&uni_stdout_error, &none, code ? code : EIO, false, __ATOMIC_RELAXED, __ATOMIC_RELAXED);
}

static void uni_flush_stdout(void) {
    if (fflush(stdout) != 0) uni_out_failed(stdout);
}

/* Writes to a stream go through its lock, taken once around a whole line (`uni_out_lock`), so
 * each write inside uses the C library's calls that do not take it again where they exist:
 * glibc, and bionic from Android 9; macOS has `putc_unlocked` but not `fwrite_unlocked`. */
#if defined(__GLIBC__) || (defined(__ANDROID__) && __ANDROID_API__ >= 28 && defined(__USE_BSD))
/* (Bionic declares `fwrite_unlocked` only with its BSD extensions, which strict C turns off.) */
#define UNI_FWRITE_UNLOCKED fwrite_unlocked
#else
#define UNI_FWRITE_UNLOCKED fwrite
#endif
#if defined(__ANDROID__) && __ANDROID_API__ < 28
#define UNI_PUTC_UNLOCKED putc
#else
#define UNI_PUTC_UNLOCKED putc_unlocked
#endif

/* Writes `n` bytes to `o`. To a stream, only with its lock held (`uni_out_lock`). Inline, with
 * `uni_string_push_bytes`: a call for each part of a line cost a third of a `print`. */
/* Inlined into every `print` in an optimized build: a write that fails is handled out of line, in
 * `uni_out_failed`. A build that is not optimized keeps one copy, which is faster there. */
#ifdef __OPTIMIZE__
#define UNI_ALWAYS_INLINE __attribute__((always_inline))
#else
#define UNI_ALWAYS_INLINE
#endif
static inline UNI_ALWAYS_INLINE void uni_write(uni_out *o, const void *p, int64_t n) {
    /* An empty `String` or view may have no buffer, which C does not allow passing even for 0 bytes. */
    if (o->file) {
        if (n > 0 && UNI_FWRITE_UNLOCKED(p, 1, (size_t)n, o->file) != (size_t)n) uni_out_failed(o->file);
    } else {
        uni_string_push_bytes(o->buf, p, n);
    }
}

/* One byte, such as the newline that ends a `print`; to a stream, only with its lock held. */
static inline void uni_write_byte(uni_out *o, uint8_t c) {
    if (o->file) {
        if (UNI_PUTC_UNLOCKED(c, o->file) == EOF) uni_out_failed(o->file);
    } else {
        uni_string_push_bytes(o->buf, &c, 1);
    }
}

/* Around one `print`, so that its line is not mixed with another thread's, and around any
 * other write to a stream. */
static inline void uni_out_lock(uni_out *o) {
#ifndef __wasi__
    if (o->file) flockfile(o->file);
#else
    (void)o;
#endif
}

static inline void uni_out_unlock(uni_out *o) {
#ifndef __wasi__
    if (o->file) funlockfile(o->file);
#else
    (void)o;
#endif
}

/* `io.write`, `io.ewrite` and the error a `main` returns: text written as it is, under the lock. */
static void uni_write_locked(uni_out *o, uni_str s) {
    uni_out_lock(o);
    uni_write(o, s.ptr, s.len);
    uni_out_unlock(o);
}

/* The buffer a `print` whose values call something makes its line in, kept for the thread's
 * next one, so that printing allocates nothing once the buffer is large enough. A `print`
 * inside another's call takes a buffer of its own. */
UNI_GLOBAL _Thread_local uni_String uni_line_spare;

static inline uni_String uni_line_take(void) {
    uni_String s = uni_line_spare;
    uni_line_spare = (uni_String){0};
    s.len = 0;
    return s;
}

/* Writes the line in `s` to `o` with one call, and keeps the buffer (a small one) for the next. */
static void uni_line_put(uni_out *o, uni_String *s) {
    uni_write_locked(o, uni_as_str(*s));
    if (s->cap > uni_line_spare.cap && s->cap <= 65536) {
        uni_string_drop(&uni_line_spare);
        uni_line_spare = *s;
    } else {
        uni_string_drop(s);
    }
    *s = (uni_String){0};
}

static inline void uni_write_cstr(uni_out *o, const char *s) {
    uni_write(o, s, (int64_t)strlen(s));
}

static inline void uni_write_str(uni_out *o, uni_str s) {
    uni_write(o, s.ptr, s.len);
}

/* Decimal digits of `v`, written backwards so that they end at `end`; returns where they start. */
static inline char *uni_digits(char *end, uint64_t v) {
    do {
        *--end = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    return end;
}

static void uni_fmt_u64(uni_out *o, uint64_t v) {
    char buf[24];
    char *p = uni_digits(buf + sizeof buf, v);
    uni_write(o, p, buf + sizeof buf - p);
}

static void uni_fmt_i64(uni_out *o, int64_t v) {
    char buf[24];
    char *p = uni_digits(buf + sizeof buf, v < 0 ? 0 - (uint64_t)v : (uint64_t)v);
    if (v < 0) *--p = '-';
    uni_write(o, p, buf + sizeof buf - p);
}

static void uni_fmt_hex(uni_out *o, uint64_t v) {
    char buf[32];
    int n = snprintf(buf, sizeof buf, "%llx", (unsigned long long)v);
    uni_write(o, buf, n);
}

/* The C library writes and reads numbers in the locale a program has set, and a C library a
 * program links (GTK, readline) sets the user's: under `de_DE`, `printf("%f")` writes `1,5` and
 * `strtod` stops at the point of `1.5`. Uni writes and reads numbers with a point everywhere, so
 * around each such call the thread uses the C locale, made once (`uselocale`, a thread-local
 * switch that costs a few instructions). */
UNI_GLOBAL locale_t uni_c_locale;

static locale_t uni_numeric_begin(void) {
    locale_t c = __atomic_load_n(&uni_c_locale, __ATOMIC_ACQUIRE);
    if (!c) {
        locale_t made = newlocale(LC_ALL_MASK, "C", (locale_t)0), none = (locale_t)0;
        if (!made) return (locale_t)0;
        if (__atomic_compare_exchange_n(&uni_c_locale, &none, made, false, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            c = made;
        } else {
            freelocale(made);
            c = none;
        }
    }
    return uselocale(c);
}

static inline void uni_numeric_end(locale_t old) {
    if (old) uselocale(old);
}

/* `v` with `prec` digits after the point, rounded exactly as `printf("%.*f")` rounds: to the
 * nearest, and to an even last digit when the exact value lies halfway. Values below 2^53 with
 * up to 18 digits are done in integers, which is several times faster than `snprintf`. */
static void uni_fmt_fixed(uni_out *o, double v, int prec) {
    /* As `print` writes them, whatever the sign of a NaN. */
    if (isnan(v)) {
        uni_write_cstr(o, "nan");
        return;
    }
    if (isinf(v)) {
        uni_write_cstr(o, v < 0 ? "-inf" : "inf");
        return;
    }
    uint64_t bits;
    memcpy(&bits, &v, sizeof bits);
    int bexp = (int)((bits >> 52) & 0x7FF);
    if (prec >= 0 && prec <= 18 && bexp < 1075) {
        static const uint64_t pow10[19] = {1ULL, 10ULL, 100ULL, 1000ULL, 10000ULL, 100000ULL, 1000000ULL, 10000000ULL, 100000000ULL, 1000000000ULL,
                                           10000000000ULL, 100000000000ULL, 1000000000000ULL, 10000000000000ULL, 100000000000000ULL,
                                           1000000000000000ULL, 10000000000000000ULL, 100000000000000000ULL, 1000000000000000000ULL};
        uint64_t frac = bits & ((UINT64_C(1) << 52) - 1);
        /* The value is m * 2^-shift exactly. */
        uint64_t m = bexp ? (frac | (UINT64_C(1) << 52)) : frac;
        int shift = 1075 - (bexp ? bexp : 1);
        unsigned __int128 scaled = (unsigned __int128)m * pow10[prec], q;
        if (shift == 0) {
            q = scaled;
        } else if (shift >= 127) {
            q = 0; /* scaled < 2^113, so it is below half of 2^shift */
        } else {
            unsigned __int128 one = (unsigned __int128)1 << shift, rem = scaled & (one - 1), half = one >> 1;
            q = scaled >> shift;
            if (rem > half || (rem == half && (q & 1))) q++;
        }
        char buf[64];
        char *end = buf + sizeof buf, *p = end;
        int digits = 0;
        /* The digits after the point, then the point, then the rest. */
        while (digits < prec || q) {
            if (digits == prec && prec > 0) *--p = '.';
            *--p = (char)('0' + (int)(q % 10));
            q /= 10;
            digits++;
        }
        if (digits == prec) {
            if (prec > 0) *--p = '.';
            *--p = '0';
        }
        if (bits >> 63) *--p = '-';
        uni_write(o, p, end - p);
        return;
    }
    /* At most 309 digits before the point, the sign and the point, then `prec` digits. */
    char small[512];
    size_t size = (size_t)(prec > 0 ? prec : 0) + 320;
    char *buf = size <= sizeof small ? small : (char *)uni_alloc(size);
    locale_t old = uni_numeric_begin();
    int n = snprintf(buf, size, "%.*f", prec, v);
    uni_numeric_end(old);
    if (n >= (int)size) n = (int)size - 1;
    if (n > 0) uni_write(o, buf, n);
    if (buf != small) free(buf);
}

/* Writes a float from its digits, `nd` of them with no zeros at the end, the first worth
 * 10^exp: always with a decimal point, and with an exponent where the zeros would be many. */
static void uni_fmt_float_digits(uni_out *o, bool neg, const char *digits, int nd, int exp) {
    char out[64];
    int n = 0;
    if (neg) out[n++] = '-';
    if (exp < -5 || exp >= 16) {
        out[n++] = digits[0];
        if (nd > 1) {
            out[n++] = '.';
            for (int i = 1; i < nd; i++) out[n++] = digits[i];
        }
        out[n++] = 'e';
        if (exp < 0) out[n++] = '-';
        int x = exp < 0 ? -exp : exp;
        if (x >= 100) out[n++] = (char)('0' + x / 100);
        if (x >= 10) out[n++] = (char)('0' + x / 10 % 10);
        out[n++] = (char)('0' + x % 10);
    } else if (exp < 0) {
        out[n++] = '0';
        out[n++] = '.';
        for (int i = 0; i < -exp - 1; i++) out[n++] = '0';
        for (int i = 0; i < nd; i++) out[n++] = digits[i];
    } else {
        for (int i = 0; i <= exp; i++) out[n++] = i < nd ? digits[i] : '0';
        out[n++] = '.';
        if (nd > exp + 1)
            for (int i = exp + 1; i < nd; i++) out[n++] = digits[i];
        else
            out[n++] = '0';
    }
    uni_write(o, out, n);
}

/* 5^(28 j) for j from -11 to 12: its first 128 bits, the highest one set. */
static const uint64_t uni_pow5_28[24][2] = {
    {0xe61acf033d1a45dfULL, 0x6fb92487298e33bdULL}, {0xe858ad248f5c22c9ULL, 0xd1b3400f8f9cff68ULL}, {0xea9c227723ee8bcbULL, 0x465e15a979c1cadcULL},
    {0xece53cec4a314ebdULL, 0xa4f8bf5635246428ULL}, {0xef340a98172aace4ULL, 0x86fb897116c87c34ULL}, {0xf18899b1bc3f8ca1ULL, 0xdc44e6c3cb279ac1ULL},
    {0xf3e2f893dec3f126ULL, 0x5a89dba3c3efccfaULL}, {0xf64335bcf065d37dULL, 0x4d4617b5ff4a16d5ULL}, {0xf8a95fcf88747d94ULL, 0x75a44c6397ce912aULL},
    {0xfb158592be068d2eULL, 0xeed6e2f0f0d56712ULL}, {0xfd87b5f28300ca0dULL, 0x8bca9d6e188853fcULL}, {0x8000000000000000ULL, 0x0000000000000000ULL},
    {0x813f3978f8940984ULL, 0x4000000000000000ULL}, {0x82818f1281ed449fULL, 0xbff8f10e7a8921a4ULL}, {0x83c7088e1aab65dbULL, 0x792667c6da79e0faULL},
    {0x850fadc09923329eULL, 0x03e2cf6bc604ddb0ULL}, {0x865b86925b9bc5c2ULL, 0x0b8a2392ba45a9b2ULL}, {0x87aa9aff79042286ULL, 0x90fb44d2f05d0842ULL},
    {0x88fcf317f22241e2ULL, 0x441fece3bdf81f03ULL}, {0x8a5296ffe33cc92fULL, 0x82bd6b70d99aaa6fULL}, {0x8bab8eefb6409c1aULL, 0x1ad089b6c2f7548eULL},
    {0x8d07e33455637eb2ULL, 0xdb0b487b6423e1e8ULL}, {0x8e679c2f5e44ff8fULL, 0x570f09eaa7ea7648ULL}, {0x8fcac257558ee4e6ULL, 0x213a4f0aa5e8a7b1ULL},
};

/* 5^r for r below 28, exactly. */
static const uint64_t uni_pow5[28] = {
    1ULL, 5ULL, 25ULL, 125ULL, 625ULL, 3125ULL, 15625ULL,
    78125ULL, 390625ULL, 1953125ULL, 9765625ULL, 48828125ULL, 244140625ULL, 1220703125ULL,
    6103515625ULL, 30517578125ULL, 152587890625ULL, 762939453125ULL, 3814697265625ULL, 19073486328125ULL, 95367431640625ULL,
    476837158203125ULL, 2384185791015625ULL, 11920928955078125ULL, 59604644775390625ULL, 298023223876953125ULL, 1490116119384765625ULL, 7450580596923828125ULL,
};

/* The nearest number to the value m * 2^e of the fewest digits with which it reads back, found
 * in integers. `count` is how many digits always are enough, 17 for an `f64` and 9 for an `f32`;
 * `below` says that the float under this one is half as far as the one over it, as it is at a
 * power of two. Gives the digits as a number with no zeros at its end, and the power of ten the
 * first of them is worth. False if the value is too near a limit for the arithmetic to tell
 * which side it is on: about one float in a thousand, and one in fifty of whole numbers past 2^53.
 *
 * The value is scaled to `count` digits before the point, by a power of ten good to 126 bits,
 * and kept with 64 bits after it. Half the distance to the next float, scaled the same way, is
 * how far the digits may stray and still read back. It is under 12 of the last digit for an
 * `f64` and under 60 for an `f32`, so at most one multiple of 100 (or 1000) is that near, and
 * if one is, it is the answer once its zeros are dropped; if not, ten times finer is tried. A
 * subnormal's distance may be anything, so there the coarsest is tried first. */
static bool uni_float_shortest(uint64_t m, int e, int count, bool below, bool subnormal, uint64_t *digits, int *exp) {
    static const uint64_t pow10[18] = {1ULL, 10ULL, 100ULL, 1000ULL, 10000ULL, 100000ULL, 1000000ULL, 10000000ULL, 100000000ULL, 1000000000ULL,
                                       10000000000ULL, 100000000000ULL, 1000000000000ULL, 10000000000000ULL, 100000000000000ULL,
                                       1000000000000000ULL, 10000000000000000ULL, 100000000000000000ULL};
    /* The power of ten of the highest bit; the value's own is this one or the next. */
    int top = e + 63 - __builtin_clzll(m);
    int x = (top * 78913) >> 18;
    unsigned __int128 v, half;
    for (;;) {
        /* 10^q = 2^q * 5^q, and 5^q is `p` * 2^(b - 127) with the highest bit of `p` set. */
        int q = count - 1 - x, j = (q + 28 * 11) / 28 - 11, r = q - 28 * j;
        int b = (q * 1217359) >> 19;
        uint64_t f = uni_pow5[r] << __builtin_clzll(uni_pow5[r]);
        unsigned __int128 low = (unsigned __int128)f * uni_pow5_28[j + 11][1];
        unsigned __int128 p = (unsigned __int128)f * uni_pow5_28[j + 11][0] + (uint64_t)(low >> 64);
        if (!(p >> 127)) p = (p << 1) | ((uint64_t)low >> 63);
        /* m * p, 192 bits of it, down to 64 bits after the point. */
        int shift = 63 - (e + q + b);
        low = (unsigned __int128)m * (uint64_t)p;
        v = (((unsigned __int128)m * (uint64_t)(p >> 64) + (uint64_t)(low >> 64)) << (64 - shift)) | ((uint64_t)low >> shift);
        half = p >> (shift + 1);
        if ((uint64_t)(v >> 64) < pow10[count]) break;
        x++;
    }
    /* More than all the roundings above come to. */
    const unsigned __int128 slack = 8;
    for (int k = subnormal ? count - 1 : count == 17 ? 2 : 3; k >= 0; k--) {
        uint64_t whole = (uint64_t)(v >> 64), unit = pow10[k];
        uint64_t down = whole - whole % unit;
        /* From the multiple of `unit` under the value to it, and to the one over it. */
        unsigned __int128 under = v - ((unsigned __int128)down << 64), over = ((unsigned __int128)unit << 64) - under;
        bool up = over < under;
        unsigned __int128 away = up ? over : under, reach = !up && !below ? half : up ? half : half >> 1;
        if (k > 0 && away > reach + slack) continue;
        if ((up ? under - over : over - under) <= slack || (k > 0 && away + slack >= reach)) return false;
        uint64_t d = up ? down + unit : down;
        if (d == pow10[count]) {
            d = 1;
            x++;
        }
        while (d % 10 == 0) d /= 10;
        *digits = d;
        *exp = x;
        return true;
    }
    return false;
}

/* The digits of `v`, which is finite and not 0, by trying: `%e` with more and more of them until
 * they read back. For the values `uni_float_shortest` leaves. */
static void uni_fmt_float_tried(uni_out *o, double v, bool single) {
    char buf[64], digits[32];
    int nd = 0, count = single ? 9 : 17;
    locale_t old = uni_numeric_begin();
    for (int prec = 1; prec <= count; prec++) {
        snprintf(buf, sizeof buf, "%.*e", prec - 1, v);
        if (single ? strtof(buf, NULL) == (float)v : strtod(buf, NULL) == v) break;
    }
    uni_numeric_end(old);
    const char *p = buf + (buf[0] == '-');
    for (; *p && *p != 'e'; p++)
        if (*p != '.') digits[nd++] = *p;
    while (nd > 1 && digits[nd - 1] == '0') nd--;
    uni_fmt_float_digits(o, buf[0] == '-', digits, nd, atoi(p + 1));
}

/* A float of `mbits` bits after the first and a lowest exponent of `emin`, from its bits: the
 * shortest text that reads back as it. */
static void uni_fmt_float(uni_out *o, double v, bool neg, uint64_t frac, int bexp, int mbits, int emin) {
    if (isnan(v)) {
        uni_write_cstr(o, "nan");
        return;
    }
    if (isinf(v)) {
        uni_write_cstr(o, neg ? "-inf" : "inf");
        return;
    }
    if (v == 0) {
        uni_write_cstr(o, neg ? "-0.0" : "0.0");
        return;
    }
    uint64_t m = bexp ? frac | (UINT64_C(1) << mbits) : frac, d;
    int exp;
    if (!uni_float_shortest(m, bexp ? emin + bexp - 1 : emin, mbits == 52 ? 17 : 9, bexp > 1 && frac == 0, bexp == 0, &d, &exp)) {
        uni_fmt_float_tried(o, v, mbits != 52);
        return;
    }
    char digits[20];
    int at = 20;
    do {
        digits[--at] = (char)('0' + d % 10);
        d /= 10;
    } while (d);
    uni_fmt_float_digits(o, neg, digits + at, 20 - at, exp);
}

static void uni_fmt_f64(uni_out *o, double v) {
    uint64_t bits;
    memcpy(&bits, &v, sizeof bits);
    uni_fmt_float(o, v, bits >> 63, bits & ((UINT64_C(1) << 52) - 1), (int)((bits >> 52) & 0x7FF), 52, -1074);
}

static void uni_fmt_f32(uni_out *o, float v) {
    uint32_t bits;
    memcpy(&bits, &v, sizeof bits);
    uni_fmt_float(o, (double)v, bits >> 31, bits & ((1u << 23) - 1), (int)((bits >> 23) & 0xFF), 23, -149);
}

static inline void uni_fmt_bool(uni_out *o, bool v) {
    uni_write_cstr(o, v ? "true" : "false");
}

static void uni_write_escaped(uni_out *o, const uint8_t *p, int64_t n, char quote) {
    for (int64_t i = 0; i < n; i++) {
        uint8_t c = p[i];
        switch (c) {
        case '\n': uni_write_cstr(o, "\\n"); break;
        case '\t': uni_write_cstr(o, "\\t"); break;
        case '\r': uni_write_cstr(o, "\\r"); break;
        case '\\': uni_write_cstr(o, "\\\\"); break;
        default:
            if (c == (uint8_t)quote) {
                char esc[2] = {'\\', quote};
                uni_write(o, esc, 2);
            } else if (c < 0x20) {
                char buf[16];
                int k = snprintf(buf, sizeof buf, "\\u{%x}", c);
                uni_write(o, buf, k);
            } else {
                uni_write(o, &c, 1);
            }
        }
    }
}

static void uni_fmt_char(uni_out *o, uint32_t c, bool nested) {
    uint8_t buf[4];
    int n = uni_utf8_encode(c, buf);
    if (!nested) {
        uni_write(o, buf, n);
        return;
    }
    uni_write(o, "'", 1);
    uni_write_escaped(o, buf, n, '\'');
    uni_write(o, "'", 1);
}

static void uni_fmt_str(uni_out *o, uni_str s, bool nested) {
    if (!nested) {
        uni_write_str(o, s);
        return;
    }
    uni_write(o, "\"", 1);
    uni_write_escaped(o, s.ptr, s.len, '"');
    uni_write(o, "\"", 1);
}

/* How much of a value a failed `assert` shows. */
#define UNI_ASSERT_SHOWN 400

/* A line of a failed `assert`: `name`, then what of `s` is from `from` on, as much as is shown. */
static void uni_assert_side(uni_out *o, const char *name, const uni_String *s, int64_t from) {
    int64_t to = s->len - from > UNI_ASSERT_SHOWN ? from + UNI_ASSERT_SHOWN : s->len;
    while (to < s->len && to > from && (s->ptr[to] & 0xC0) == 0x80) to--;
    uni_write_cstr(o, "\n  ");
    uni_write_cstr(o, name);
    if (from > 0) uni_write_cstr(o, "\xE2\x80\xA6");
    if (from < s->len) uni_write(o, s->ptr + from, to - from);
    if (to < s->len) uni_write_cstr(o, "\xE2\x80\xA6");
}

/* An `assert` whose condition, `text`, was false: because of `part` of it when it is several
 * joined with `&&`, or NULL. When that is a comparison, `l` and `r` are its two sides as text, or
 * `l` alone when it failed because they were the same. Two long ones are shown from a little
 * before the first place they differ. */
static UNI_NORETURN UNI_COLD void uni_assert_failed(int line, int col, const char *text, const char *part, const uni_String *l, const uni_String *r) {
    uni_String said = {0};
    uni_out o = uni_out_string(&said);
    if (part) {
        uni_write_cstr(&o, "\n  false: ");
        uni_write_cstr(&o, part);
    }
    if (l) {
        int64_t from = 0;
        if (r && (l->len > UNI_ASSERT_SHOWN || r->len > UNI_ASSERT_SHOWN)) {
            int64_t n = l->len < r->len ? l->len : r->len;
            while (from < n && l->ptr[from] == r->ptr[from]) from++;
            from = from > 60 && from < (l->len > r->len ? l->len : r->len) ? from - 60 : 0;
            while (from > 0 && (l->ptr[from] & 0xC0) == 0x80) from--;
        }
        uni_assert_side(&o, r ? "left:  " : "both:  ", l, from);
        if (r) uni_assert_side(&o, "right: ", r, from);
    }
    uni_trap(line, col, "assertion failed: %s%.*s", text, (int)said.len, said.ptr ? (const char *)said.ptr : "");
}

static void uni_write_padded(uni_out *o, uni_String s, int width, bool left, bool zero) {
    int64_t chars = 0;
    for (int64_t i = 0; i < s.len; i++)
        if ((s.ptr[i] & 0xC0) != 0x80) chars++;
    int64_t pad = width > chars ? width - chars : 0;
    if (left) {
        uni_write(o, s.ptr, s.len);
        for (int64_t i = 0; i < pad; i++) uni_write(o, " ", 1);
    } else if (zero) {
        int64_t start = 0;
        if (s.len > 0 && s.ptr[0] == '-') {
            uni_write(o, "-", 1);
            start = 1;
        }
        for (int64_t i = 0; i < pad; i++) uni_write(o, "0", 1);
        uni_write(o, UNI_PADD(s.ptr, start), s.len - start);
    } else {
        for (int64_t i = 0; i < pad; i++) uni_write(o, " ", 1);
        uni_write(o, s.ptr, s.len);
    }
}

/* ---------- parsing ---------- */

static UNI_COLD uni_Error uni_error_new(uni_String message) {
    return (uni_Error){ .message = message };
}

static UNI_COLD uni_Error uni_error_parse(const char *prefix, uni_str text) {
    uni_String m = {0};
    uni_string_push_bytes(&m, prefix, (int64_t)strlen(prefix));
    uni_string_push_bytes(&m, "\"", 1);
    uni_string_push(&m, text);
    uni_string_push_bytes(&m, "\"", 1);
    return (uni_Error){m};
}

/* Parses an integer in [min, max]. Returns false if the text is not one. */
static bool uni_parse_int(uni_str s, bool is_signed, int64_t min, uint64_t max, uint64_t *out_bits) {
    int64_t i = 0;
    bool neg = false;
    if (i < s.len && (s.ptr[i] == '+' || s.ptr[i] == '-')) {
        neg = s.ptr[i] == '-';
        i++;
    }
    if (i >= s.len) return false;
    uint64_t v = 0;
    for (; i < s.len; i++) {
        uint8_t c = s.ptr[i];
        if (c < '0' || c > '9') return false;
        if (v > (UINT64_MAX - (c - '0')) / 10) return false;
        v = v * 10 + (c - '0');
    }
    if (neg) {
        if (!is_signed) return v == 0 ? (*out_bits = 0, true) : false;
        if (v > (uint64_t)(-(min + 1)) + 1) return false;
        *out_bits = (uint64_t)0 - v;
        return true;
    }
    if (v > max) return false;
    *out_bits = v;
    return true;
}

/* Parses a number written in decimal, with a sign, a point and an exponent if it likes, and
 * rounded to `float` when `single`. Returns false if the text is not one, or is one too large
 * for the type: `1e999` is not infinity. */
static bool uni_parse_float(uni_str s, bool single, double *out) {
    if (s.len == 0) return false;
    bool digit = false;
    for (int64_t i = 0; i < s.len; i++) {
        uint8_t c = s.ptr[i];
        if (c >= '0' && c <= '9') digit = true;
        else if (!(c == '.' || c == 'e' || c == 'E' || c == '+' || c == '-')) return false;
    }
    if (!digit) return false;
    /* A long number (hundreds of digits are valid) is copied to the heap to end it with NUL. */
    char small[256];
    char *buf = s.len < (int64_t)sizeof small ? small : (char *)uni_alloc((size_t)s.len + 1);
    memcpy(buf, s.ptr, (size_t)s.len);
    buf[s.len] = 0;
    char *end;
    locale_t old = uni_numeric_begin();
    double d = single ? (double)strtof(buf, &end) : strtod(buf, &end);
    uni_numeric_end(old);
    bool ok = *end == 0 && !isinf(d);
    if (buf != small) free(buf);
    if (ok) *out = d;
    return ok;
}

/* ---------- program start ---------- */

/* Fills `uni_hash_key` from the operating system's random source. Without one, the time, the
 * process number and where the stack and the code were placed are mixed: weaker, but still
 * not known to anyone outside. */
static void uni_hash_seed(void) {
    uint64_t k[4] = {0, 0, 0, 0};
    bool ok = false;
#if defined(__APPLE__) || defined(__ANDROID__) || defined(__FreeBSD__) || defined(__OpenBSD__)
    arc4random_buf(k, sizeof k);
    ok = true;
#elif defined(__linux__) && defined(SYS_getrandom)
    ok = syscall(SYS_getrandom, k, sizeof k, 1 /* GRND_NONBLOCK */) == (long)sizeof k;
#elif defined(__wasi__)
    ok = getentropy(k, sizeof k) == 0;
#endif
    if (!ok) {
        struct timespec ts;
        clock_gettime(CLOCK_REALTIME, &ts);
        k[0] = (uint64_t)ts.tv_nsec * 0x9E3779B97F4A7C15ULL ^ (uint64_t)ts.tv_sec 
#ifndef __wasi__
            ^ ((uint64_t)getpid() << 32)
#endif
            ;
        k[1] = (uint64_t)(uintptr_t)&ts * 0xD1B54A32D192ED03ULL ^ (uint64_t)(uintptr_t)&uni_hash_seed ^ (uint64_t)uni_clock_ns();
        k[2] = (k[0] ^ (uint64_t)(uintptr_t)&k) * 0xBF58476D1CE4E5B9ULL ^ (uint64_t)uni_clock_ns();
        k[3] = (k[1] ^ (uint64_t)clock()) * 0x94D049BB133111EBULL ^ (k[0] >> 29);
    }
    for (int i = 0; i < 4; i++) uni_hash_key[i] = k[i];
}

/* What went wrong, in words, for a number of `errno`. `strerror` words many of them its own way on
 * each system ("Connection timed out", "Operation timed out") and in the language C code chose with
 * `setlocale`, so a program that shows or tests a message would be right on one of them only. These
 * are the words of Linux's C library; a number that isn't here is one no call of this runtime gives. */
static const char *uni_errno_text(int code) {
    switch (code) {
    case EPERM: return "Operation not permitted";
    case ENOENT: return "No such file or directory";
    case ESRCH: return "No such process";
    case EINTR: return "Interrupted system call";
    case EIO: return "Input/output error";
    case ENXIO: return "No such device or address";
    case E2BIG: return "Argument list too long";
    case ENOEXEC: return "Exec format error";
    case EBADF: return "Bad file descriptor";
    case ECHILD: return "No child processes";
    case EAGAIN: return "Resource temporarily unavailable";
    case ENOMEM: return "Cannot allocate memory";
    case EACCES: return "Permission denied";
    case EFAULT: return "Bad address";
    case EBUSY: return "Device or resource busy";
    case EEXIST: return "File exists";
    case EXDEV: return "Invalid cross-device link";
    case ENODEV: return "No such device";
    case ENOTDIR: return "Not a directory";
    case EISDIR: return "Is a directory";
    case EINVAL: return "Invalid argument";
    case ENFILE: return "Too many open files in system";
    case EMFILE: return "Too many open files";
    case ENOTTY: return "Inappropriate ioctl for device";
    case ETXTBSY: return "Text file busy";
    case EFBIG: return "File too large";
    case ENOSPC: return "No space left on device";
    case ESPIPE: return "Illegal seek";
    case EROFS: return "Read-only file system";
    case EMLINK: return "Too many links";
    case EPIPE: return "Broken pipe";
    case ERANGE: return "Numerical result out of range";
    case EDEADLK: return "Resource deadlock avoided";
    case ENAMETOOLONG: return "File name too long";
    case ENOLCK: return "No locks available";
    case ENOSYS: return "Function not implemented";
    case ENOTEMPTY: return "Directory not empty";
    case ELOOP: return "Too many levels of symbolic links";
    case EOVERFLOW: return "Value too large for defined data type";
    case EILSEQ: return "Invalid or incomplete multibyte or wide character";
    case EPROTO: return "Protocol error";
    case ENOTSOCK: return "Socket operation on non-socket";
    case EDESTADDRREQ: return "Destination address required";
    case EMSGSIZE: return "Message too long";
    case EPROTOTYPE: return "Protocol wrong type for socket";
    case ENOPROTOOPT: return "Protocol not available";
    case EPROTONOSUPPORT: return "Protocol not supported";
    case EOPNOTSUPP: return "Operation not supported";
    case EAFNOSUPPORT: return "Address family not supported by protocol";
    case EADDRINUSE: return "Address already in use";
    case EADDRNOTAVAIL: return "Cannot assign requested address";
    case ENETDOWN: return "Network is down";
    case ENETUNREACH: return "Network is unreachable";
    case ENETRESET: return "Network dropped connection on reset";
    case ECONNABORTED: return "Software caused connection abort";
    case ECONNRESET: return "Connection reset by peer";
    case ENOBUFS: return "No buffer space available";
    case EISCONN: return "Transport endpoint is already connected";
    case ENOTCONN: return "Transport endpoint is not connected";
    case ETIMEDOUT: return "Connection timed out";
    case ECONNREFUSED: return "Connection refused";
    case EHOSTUNREACH: return "No route to host";
    case EALREADY: return "Operation already in progress";
    case EINPROGRESS: return "Operation now in progress";
    case ESTALE: return "Stale file handle";
    case EDQUOT: return "Disk quota exceeded";
    case ECANCELED: return "Operation canceled";
#if defined(ENOTSUP) && ENOTSUP != EOPNOTSUPP
    case ENOTSUP: return "Operation not supported";
#endif
#if defined(EWOULDBLOCK) && EWOULDBLOCK != EAGAIN
    case EWOULDBLOCK: return "Resource temporarily unavailable";
#endif
#ifdef EHOSTDOWN
    case EHOSTDOWN: return "Host is down";
#endif
#ifdef ESHUTDOWN
    case ESHUTDOWN: return "Cannot send after transport endpoint shutdown";
#endif
#ifdef ESOCKTNOSUPPORT
    case ESOCKTNOSUPPORT: return "Socket type not supported";
#endif
#ifdef EPFNOSUPPORT
    case EPFNOSUPPORT: return "Protocol family not supported";
#endif
    default: return strerror(code);
    }
}

/* What standard output could not take, said when the program ends: `prog > /dev/full` fails. */
static void uni_check_stdout(void) {
    uni_flush_stdout();
    int code = __atomic_load_n(&uni_stdout_error, __ATOMIC_RELAXED);
    if (!code && ferror(stdout)) code = EIO;
    if (!code) return;
    fputs(uni_color_err() ? "\x1b[1;31merror:\x1b[0m " : "error: ", stderr);
    fprintf(stderr, "cannot write to standard output: %s\n", uni_errno_text(code));
    fflush(stderr);
    _exit(1);
}

/* Caught rather than left to end the program; see `uni_out_failed`. A handler, unlike ignoring
 * the signal, is not passed on to the programs this one starts. */
static void uni_on_sigpipe(int sig) {
    (void)sig;
}

/* An argument that is not UTF-8, which every `str` is, with U+FFFD in place of what is not. */
static uni_str uni_arg_text(const char *a) {
    uni_str s = {(const uint8_t *)a, (int64_t)strlen(a)};
    bool valid = true;
    for (int64_t i = 0; i < s.len && valid;) {
        int64_t w;
        uint32_t c = uni_utf8_decode(s.ptr + i, s.len - i, &w);
        valid = c != 0xFFFD || (s.len - i >= 3 && memcmp(s.ptr + i, "\xEF\xBF\xBD", 3) == 0);
        i += w;
    }
    if (valid) return s;
    uni_String t = {0};
    for (int64_t i = 0; i < s.len;) {
        int64_t w;
        uint32_t c = uni_utf8_decode(s.ptr + i, s.len - i, &w);
        uni_string_push_bytes(&t, c == 0xFFFD ? (const uint8_t *)"\xEF\xBF\xBD" : s.ptr + i, c == 0xFFFD ? 3 : w);
        i += w;
    }
    /* Kept for as long as the program runs, as `argv` is. */
    return uni_as_str(t);
}

static void uni_init(int argc, char **argv, const char *path) {
    uni_is_main = true;
    uni_hash_seed();
    uni_stack_guard();
    uni_source_path = path;
#ifdef UNI_SPLIT
    const char *note = getenv("UNI_TEST_OUTSIDE");
    if (note && *note) uni_outside_note = strdup(note);
#endif
#ifndef __wasi__
    struct sigaction sa;
    if (sigaction(SIGPIPE, NULL, &sa) == 0 && sa.sa_handler == SIG_DFL) {
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = uni_on_sigpipe;
        sigemptyset(&sa.sa_mask);
        sa.sa_flags = SA_RESTART;
        sigaction(SIGPIPE, &sa, NULL);
    }
#endif
    atexit(uni_check_stdout);
    /* Under `uni dev` and `uni run --watch` each line is shown as it is printed. */
    if (getenv("UNI_LINE_OUTPUT")) setvbuf(stdout, NULL, _IOLBF, 0);
    uni_stdout_v.file = stdout;
    uni_stderr_v.file = stderr;
#ifdef UNI_APP_ARGS
    /* An app bundle (`uni build --app`) opened with no arguments, as the Finder and the Dock
       open it, gets the ones its `uni.toml` gives. Older macOS passes a `-psn_...` process
       serial number, which is no argument of the program's. */
    if (argc <= 1 || (argc == 2 && strncmp(argv[1], "-psn_", 5) == 0)) {
        static char *app_args[] = {UNI_APP_ARGS};
        static char *app_argv[1 + sizeof app_args / sizeof app_args[0] + 1];
        app_argv[0] = argc > 0 ? argv[0] : (char *)"app";
        argc = 1;
        for (size_t i = 0; i < sizeof app_args / sizeof app_args[0]; i++) app_argv[argc++] = app_args[i];
        app_argv[argc] = NULL;
        argv = app_argv;
    }
#endif
    uni_args.ptr = (uni_str *)uni_alloc(sizeof(uni_str) * (size_t)(argc > 0 ? argc : 1));
    uni_args_root = uni_args.ptr;
    uni_args.len = argc;
    for (int i = 0; i < argc; i++) uni_args.ptr[i] = uni_arg_text(argv[i]);
}
