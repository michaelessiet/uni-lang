/* Included before Uni's generated C when it is compiled for the in-browser playground (WASI).
 * WASI has no pipes and no child processes; these stand-ins fail the way a full system fails
 * when it is out of them, so programs that do not need them run, and those that do get an error. */
#include <errno.h>
#include <sys/types.h>
static inline int pipe(int fds[2]) { (void)fds; errno = ENOSYS; return -1; }
static inline int fchown(int fd, uid_t u, gid_t g) { (void)fd; (void)u; (void)g; return 0; }

/* Signals: WASI delivers none. Masks are kept as numbers and every handler change succeeds. */
#include <signal.h>
#ifndef SIG_BLOCK
#define SIG_BLOCK 0
#define SIG_UNBLOCK 1
#define SIG_SETMASK 2
#endif
#ifndef SA_RESTART
#define SA_RESTART 0x10000000
#define SA_SIGINFO 4
#define SA_NOCLDSTOP 1
#endif
typedef struct { int si_signo, si_code, si_errno, si_status; pid_t si_pid; } siginfo_t;
struct sigaction { void (*sa_handler)(int); void (*sa_sigaction)(int, siginfo_t *, void *); sigset_t sa_mask; int sa_flags; };
static inline int sigemptyset(sigset_t *s) { *s = 0; return 0; }
static inline int sigfillset(sigset_t *s) { *s = ~(sigset_t)0; return 0; }
static inline int sigaddset(sigset_t *s, int n) { *s |= (sigset_t)1 << n; return 0; }
static inline int sigdelset(sigset_t *s, int n) { *s &= ~((sigset_t)1 << n); return 0; }
static inline int sigismember(const sigset_t *s, int n) { return (*s >> n) & 1; }
static inline int sigprocmask(int how, const sigset_t *s, sigset_t *old) { (void)how; (void)s; if (old) *old = 0; return 0; }
static inline int pthread_sigmask(int how, const sigset_t *s, sigset_t *old) { return sigprocmask(how, s, old); }
static inline int sigpending(sigset_t *s) { *s = 0; return 0; }
static inline int sigaction(int n, const struct sigaction *a, struct sigaction *old) { (void)n; (void)a; if (old) { old->sa_handler = SIG_DFL; old->sa_sigaction = 0; old->sa_mask = 0; old->sa_flags = 0; } return 0; }
static inline int sigtimedwait(const sigset_t *s, siginfo_t *i, const struct timespec *t) { (void)s; (void)i; (void)t; errno = EAGAIN; return -1; }
static inline int kill(pid_t p, int n) { (void)p; (void)n; errno = ESRCH; return -1; }

/* Processes: there are none to start, wait for or group. */
#define P_PID 1
#define WEXITED 4
#define WNOWAIT 0x1000000
typedef int idtype_t;
static inline int waitid(idtype_t t, id_t id, siginfo_t *i, int o) { (void)t; (void)id; (void)i; (void)o; errno = ECHILD; return -1; }
static inline pid_t fork(void) { errno = ENOSYS; return -1; }
static inline int execve(const char *p, char *const a[], char *const e[]) { (void)p; (void)a; (void)e; errno = ENOSYS; return -1; }
static inline int setpgid(pid_t p, pid_t g) { (void)p; (void)g; return 0; }
static inline pid_t getpgrp(void) { return 1; }
static inline pid_t setsid(void) { return 1; }
static inline int dup2(int a, int b) { (void)a; (void)b; errno = ENOSYS; return -1; }
#ifndef F_DUPFD_CLOEXEC
#define F_DUPFD_CLOEXEC 1030
#endif

/* Sockets: WASI preview 1 cannot open, bind or connect them. */
#include <sys/socket.h>
#ifndef SOMAXCONN
#define SOMAXCONN 128
#endif
#ifndef SO_REUSEADDR
#define SO_REUSEADDR 2
#define SO_ERROR 4
#define SO_KEEPALIVE 9
#endif
#ifndef MSG_DONTWAIT
#define MSG_DONTWAIT 0x40
#endif
static inline int socket(int d, int t, int p) { (void)d; (void)t; (void)p; errno = ENOSYS; return -1; }
static inline int bind(int s, const struct sockaddr *a, socklen_t l) { (void)s; (void)a; (void)l; errno = ENOSYS; return -1; }
static inline int listen(int s, int n) { (void)s; (void)n; errno = ENOSYS; return -1; }
static inline int connect(int s, const struct sockaddr *a, socklen_t l) { (void)s; (void)a; (void)l; errno = ENOSYS; return -1; }
static inline int setsockopt(int s, int l, int n, const void *v, socklen_t vl) { (void)s; (void)l; (void)n; (void)v; (void)vl; errno = ENOSYS; return -1; }
static inline int getsockname(int s, struct sockaddr *a, socklen_t *l) { (void)s; (void)a; (void)l; errno = ENOSYS; return -1; }

/* Temporary files and folders, made in the in-memory file system the runner gives the program. */
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <sys/stat.h>
static unsigned uni_wasi_temp_count;
static inline int uni_wasi_temp_name(char *t) {
    size_t n = strlen(t);
    if (n < 6 || strcmp(t + n - 6, "XXXXXX") != 0) { errno = EINVAL; return -1; }
    unsigned k = ++uni_wasi_temp_count;
    for (int i = 0; i < 6; i++) { t[n - 1 - i] = (char)('0' + k % 10); k /= 10; }
    return 0;
}
static inline char *mkdtemp(char *t) {
    for (int tries = 0; tries < 100; tries++) {
        if (uni_wasi_temp_name(t) != 0) return 0;
        if (mkdir(t, 0700) == 0) return t;
        if (errno != EEXIST) return 0;
    }
    return 0;
}
static inline int mkstemp(char *t) {
    for (int tries = 0; tries < 100; tries++) {
        if (uni_wasi_temp_name(t) != 0) return -1;
        int fd = open(t, O_RDWR | O_CREAT | O_EXCL, 0600);
        if (fd >= 0 || errno != EEXIST) return fd;
    }
    return -1;
}

/* Loading libraries at run time (OpenSSL for TLS): there are none to load. */
#include <dlfcn.h>
static inline void *uni_wasi_dlopen(const char *f, int m) { (void)f; (void)m; return 0; }
static inline void *uni_wasi_dlsym(void *h, const char *s) { (void)h; (void)s; return 0; }
static inline char *uni_wasi_dlerror(void) { return (char *)"no dynamic libraries in WebAssembly"; }
#define dlopen uni_wasi_dlopen
#define dlsym uni_wasi_dlsym
#define dlerror uni_wasi_dlerror

/* File locks: one program runs at a time here, so a lock is always granted. */
#ifndef LOCK_SH
#define LOCK_SH 1
#define LOCK_EX 2
#define LOCK_NB 4
#define LOCK_UN 8
#endif
static inline int uni_wasi_flock(int fd, int op) { (void)fd; (void)op; return 0; }
#define flock uni_wasi_flock
