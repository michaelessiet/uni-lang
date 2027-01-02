/* The `io`, `fs`, `os` and `process` modules: included only in programs that use them.
 *
 * Each function that can fail returns whether it succeeded, writes its result through `out`
 * and, on failure, an error message through `err`; the generated code wraps that in a
 * `Result`. Paths and arguments arrive as `str` views and are copied with a NUL byte. */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#ifndef __ANDROID__
#include <spawn.h>
#endif
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

/* Every descriptor the runtime closes goes through here, so that the event loop forgets it. */
static int uni_close(int fd) {
    uni_fd_closing(fd);
    return close(fd);
}

/* An environment variable that names a library to load (`UNI_LIBSSL` and the others): none in
 * a program that runs with more rights than whoever started it (set-user-ID), who must not
 * choose the code it runs. */
#if defined(__linux__)
#include <sys/auxv.h>
#ifndef AT_SECURE
#define AT_SECURE 23
#endif
#endif
static const char *uni_lib_env(const char *name) {
#if defined(__linux__)
    if (getauxval(AT_SECURE)) return NULL;
#elif defined(__APPLE__)
    if (issetugid()) return NULL;
#endif
    return getenv(name);
}

typedef struct uni_Strings {
    uni_String *ptr;
    int64_t len;
    int64_t cap;
} uni_Strings;

static char *uni_cpath(uni_str s) {
    uni_outside();
    char *p = (char *)uni_alloc((size_t)s.len + 1);
    if (s.len) memcpy(p, s.ptr, (size_t)s.len);
    p[s.len] = 0;
    return p;
}

/* Whether `s` holds a zero byte, where the system would cut it short: a path, an argument or an
 * environment variable with one is refused rather than taken for a shorter one. */
static bool uni_has_nul(uni_str s) {
    return s.len > 0 && memchr(s.ptr, 0, (size_t)s.len) != NULL;
}

/* `s` for a message, with `\0` for each zero byte. */
static void uni_push_shown(uni_String *e, uni_str s) {
    for (int64_t i = 0; i < s.len; i++) {
        if (s.ptr[i]) uni_string_push_bytes(e, s.ptr + i, 1);
        else uni_string_push(e, (uni_str){(const uint8_t *)"\\0", 2});
    }
}

/* `cannot <what> "<path>": the path holds a zero byte` */
static UNI_COLD uni_String uni_nul_error(const char *what, uni_str path) {
    uni_String e = {0};
    uni_string_push(&e, (uni_str){(const uint8_t *)"cannot ", 7});
    uni_string_push(&e, (uni_str){(const uint8_t *)what, (int64_t)strlen(what)});
    uni_string_push(&e, (uni_str){(const uint8_t *)" \"", 2});
    uni_push_shown(&e, path);
    const char *r = "\": the path holds a zero byte";
    uni_string_push(&e, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
    return e;
}

/* `cannot <what> "<path>": <reason>` */
static UNI_COLD uni_String uni_io_error(const char *what, uni_str path, int code) {
    uni_String e = {0};
    uni_string_push(&e, (uni_str){(const uint8_t *)"cannot ", 7});
    uni_string_push(&e, (uni_str){(const uint8_t *)what, (int64_t)strlen(what)});
    if (path.ptr) {
        uni_string_push(&e, (uni_str){(const uint8_t *)" \"", 2});
        uni_string_push(&e, path);
        uni_string_push(&e, (uni_str){(const uint8_t *)"\"", 1});
    }
    if (code) {
        const char *r = uni_errno_text(code);
        uni_string_push(&e, (uni_str){(const uint8_t *)": ", 2});
        uni_string_push(&e, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
    }
    return e;
}

static bool uni_utf8_valid(const uint8_t *p, int64_t n) {
    for (int64_t i = 0; i < n;) {
        /* Plain ASCII, which most text is, eight bytes at a time. */
        while (i + 8 <= n) {
            uint64_t word;
            memcpy(&word, p + i, 8);
            if (word & UINT64_C(0x8080808080808080)) break;
            i += 8;
        }
        if (i >= n) break;
        if (p[i] < 0x80) {
            i++;
            continue;
        }
        int64_t w;
        if (uni_utf8_decode(p + i, n - i, &w) == 0xFFFD && !(n - i >= 3 && p[i] == 0xEF && p[i + 1] == 0xBF && p[i + 2] == 0xBD)) return false;
        i += w;
    }
    return true;
}

static bool uni_read_fd(int fd, uni_String *out) {
    uint8_t buf[65536];
    for (;;) {
        ssize_t n = read(fd, buf, sizeof buf);
        if (n == 0) return true;
        if (n < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        uni_string_push_bytes(out, buf, (int64_t)n);
    }
}

/* ---------- fs ---------- */

/* Text the system gave, such as a name in a folder or a line of input: invalid UTF-8 becomes
 * U+FFFD, as `String.from_utf8_lossy` makes it, so that every `String` is valid UTF-8. */
static uni_String uni_string_from_utf8_lossy(uni_str b);
static uni_String uni_text_of(const void *p, int64_t n) {
    uni_str s = {(const uint8_t *)p, n};
    if (uni_utf8_valid(s.ptr, s.len)) return uni_str_to_string(s);
    return uni_string_from_utf8_lossy(s);
}

/* All of `n` bytes; false with `errno` set when a write fails. */
static bool uni_write_all(int fd, const uint8_t *p, int64_t n) {
    while (n > 0) {
        ssize_t w = write(fd, p, (size_t)(n > (1 << 30) ? (1 << 30) : n));
        if (w < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        p += w;
        n -= w;
    }
    return true;
}

/* `close` with its result: an error the system found only now, such as a full disk on a network
 * file system. `EINTR` leaves the descriptor closed on Linux and macOS, so it is no failure. */
static int uni_close_checked(int fd) {
    int r = uni_close(fd);
    return r != 0 && errno == EINTR ? 0 : r;
}

static uint64_t uni_sys_random_u64(void);

/* A new file in the folder of `path`, named `.<name>.<random>.tmp`, to be renamed over `path`
 * once written. Its descriptor, with `*tmp` its path; -1 with `errno` set. */
static int uni_temp_beside(const char *path, mode_t mode, char **tmp) {
    size_t n = strlen(path);
    const char *slash = strrchr(path, '/');
    size_t dir = slash ? (size_t)(slash - path) + 1 : 0;
    char *t = (char *)uni_alloc(n + 32);
    int code = EEXIST;
    for (int tries = 0; tries < 100 && code == EEXIST; tries++) {
        memcpy(t, path, dir);
        snprintf(t + dir, n - dir + 32, ".%s.%08x.tmp", path + dir, (unsigned)(uni_sys_random_u64() & 0xFFFFFFFFu));
        int fd;
        do fd = open(t, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, mode);
        while (fd < 0 && errno == EINTR);
        if (fd >= 0) {
            *tmp = t;
            return fd;
        }
        code = errno;
    }
    free(t);
    errno = code;
    return -1;
}

/* Begins replacing the file `target`: a new file beside it, which `uni_replace_end` renames over
 * it once written, so that the file is never seen half written, or emptied by a write that
 * failed. The new file has the permissions and the owner of the one it replaces. Only a regular
 * file with one name, or none, is replaced so: -1 for anything else, or when no file can be
 * made in its folder or given the owner, for the caller to write in place. */
static int uni_replace_begin(const char *target, char **tmp) {
    struct stat st;
    bool exists = stat(target, &st) == 0;
    if (exists ? !S_ISREG(st.st_mode) || st.st_nlink != 1 : errno != ENOENT) return -1;
    /* Renaming would replace a file that this program may not write. */
    if (exists && access(target, W_OK) != 0) return -1;
    int fd = uni_temp_beside(target, 0666, tmp);
    if (fd < 0 || !exists) return fd;
    struct stat mine;
    bool same = fstat(fd, &mine) == 0 && mine.st_uid == st.st_uid && mine.st_gid == st.st_gid;
    if (!same && fchown(fd, st.st_uid, st.st_gid) != 0) {
        uni_close(fd);
        unlink(*tmp);
        free(*tmp);
        *tmp = NULL;
        return -1;
    }
    fchmod(fd, st.st_mode & 07777);
    return fd;
}

/* Closes the new file and renames it over `target`; with `code` (an errno) or a failure here,
 * removes it instead. Gives the errno, or 0. */
static int uni_replace_end(int fd, char *tmp, const char *target, int code) {
    if (uni_close_checked(fd) != 0 && !code) code = errno;
    if (!code && rename(tmp, target) != 0) code = errno;
    if (code) unlink(tmp);
    free(tmp);
    return code;
}

static bool uni_fs_read(uni_str path, bool text, uni_String *out, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("read", path);
        return false;
    }
    char *p = uni_cpath(path);
    int fd;
    do fd = open(p, O_RDONLY | O_CLOEXEC);
    while (fd < 0 && errno == EINTR);
    free(p);
    if (fd < 0) {
        *err = uni_io_error("read", path, errno);
        return false;
    }
    bool ok = uni_read_fd(fd, out);
    int code = errno;
    uni_close(fd);
    if (!ok) {
        uni_string_drop(out);
        *err = uni_io_error("read", path, code);
        return false;
    }
    if (text && !uni_utf8_valid(out->ptr, out->len)) {
        uni_string_drop(out);
        *err = uni_io_error("read", path, 0);
        uni_string_push(err, (uni_str){(const uint8_t *)" as text: it is not valid UTF-8", 31});
        return false;
    }
    return true;
}

/* The file that writing to `p` replaces: `p`, or the file a link there names; NULL for a link to
 * nothing, which is written through to make the file. */
static char *uni_replace_target(const char *p) {
    struct stat st;
    if (lstat(p, &st) != 0 || !S_ISLNK(st.st_mode)) return strdup(p);
    return realpath(p, NULL);
}

/* A whole file is replaced through a file beside it (`uni_replace_begin`). Appending, and what
 * cannot be replaced so, is written in place. */
static bool uni_fs_write(uni_str path, uni_str data, bool append, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("write", path);
        return false;
    }
    char *p = uni_cpath(path);
    int code = 0;
    bool done = false;
    if (!append) {
        char *target = uni_replace_target(p), *tmp = NULL;
        int fd = target ? uni_replace_begin(target, &tmp) : -1;
        if (fd >= 0) {
            int wrote = uni_write_all(fd, data.ptr, data.len) ? 0 : errno;
            code = uni_replace_end(fd, tmp, target, wrote);
            done = true;
        }
        free(target);
    }
    if (!done) {
        int fd;
        do fd = open(p, O_WRONLY | O_CREAT | O_CLOEXEC | (append ? O_APPEND : O_TRUNC), 0666);
        while (fd < 0 && errno == EINTR);
        if (fd < 0) {
            code = errno;
        } else {
            if (!uni_write_all(fd, data.ptr, data.len)) code = errno;
            if (uni_close_checked(fd) != 0 && !code) code = errno;
        }
    }
    free(p);
    if (code) *err = uni_io_error("write", path, code);
    return code == 0;
}

static bool uni_fs_exists(uni_str path) {
    if (uni_has_nul(path)) return false;
    char *p = uni_cpath(path);
    struct stat st;
    bool r = stat(p, &st) == 0;
    free(p);
    return r;
}

static bool uni_fs_is_dir(uni_str path) {
    if (uni_has_nul(path)) return false;
    char *p = uni_cpath(path);
    struct stat st;
    bool r = stat(p, &st) == 0 && S_ISDIR(st.st_mode);
    free(p);
    return r;
}

static int uni_cmp_strings(const void *a, const void *b) {
    return uni_str_cmp(uni_as_str(*(const uni_String *)a), uni_as_str(*(const uni_String *)b));
}

/* A name that is not UTF-8 is given with U+FFFD in it (`uni_text_of`). */
static bool uni_fs_list_dir(uni_str path, uni_Strings *out, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("list", path);
        return false;
    }
    char *p = uni_cpath(path);
    DIR *d = opendir(p);
    free(p);
    if (!d) {
        *err = uni_io_error("list", path, errno);
        return false;
    }
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) continue;
        if (out->len == out->cap) uni_grow((void **)&out->ptr, &out->cap, out->len + 1, sizeof *out->ptr);
        out->ptr[out->len++] = uni_text_of(e->d_name, (int64_t)strlen(e->d_name));
    }
    closedir(d);
    if (out->len > 1) qsort(out->ptr, (size_t)out->len, sizeof *out->ptr, uni_cmp_strings);
    return true;
}

/* Creates the directory and any missing parents; one that already exists is fine. */
static bool uni_fs_create_dir(uni_str path, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("create the directory", path);
        return false;
    }
    char *p = uni_cpath(path);
    /* The first byte is a name's, or the root's `/`; "" has none. */
    for (char *q = p[0] ? p + 1 : p; *q; q++) {
        if (*q != '/') continue;
        *q = 0;
        if (mkdir(p, 0777) != 0 && errno != EEXIST) {
            *q = '/';
            int code = errno;
            free(p);
            *err = uni_io_error("create the directory", path, code);
            return false;
        }
        *q = '/';
    }
    bool ok = mkdir(p, 0777) == 0 || (errno == EEXIST && uni_fs_is_dir(path));
    int code = errno;
    free(p);
    if (!ok) *err = uni_io_error("create the directory", path, code);
    return ok;
}

static bool uni_fs_remove(uni_str path, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("remove", path);
        return false;
    }
    char *p = uni_cpath(path);
    bool ok = remove(p) == 0;
    int code = errno;
    free(p);
    if (!ok) *err = uni_io_error("remove", path, code);
    return ok;
}

static bool uni_fs_rename(uni_str from, uni_str to, uni_String *err) {
    if (uni_has_nul(from) || uni_has_nul(to)) {
        *err = uni_nul_error("rename", uni_has_nul(from) ? from : to);
        return false;
    }
    char *a = uni_cpath(from), *b = uni_cpath(to);
    bool ok = rename(a, b) == 0;
    int code = errno;
    free(a);
    free(b);
    if (!ok) *err = uni_io_error("rename", from, code);
    return ok;
}

/* ---------- io ---------- */

/* A line of standard input without its line ending; false at the end of input. Bytes that are
 * not UTF-8 become U+FFFD. */
static bool uni_io_read_line(uni_String *out) {
    uni_flush_stdout();
    int c;
    bool any = false;
    uni_String raw = {0};
    while ((c = getchar()) != EOF) {
        any = true;
        if (c == '\n') break;
        uint8_t b = (uint8_t)c;
        uni_string_push_bytes(&raw, &b, 1);
    }
    if (raw.len && raw.ptr[raw.len - 1] == '\r') raw.len--;
    if (uni_utf8_valid(raw.ptr, raw.len)) {
        *out = raw;
    } else {
        *out = uni_string_from_utf8_lossy(uni_as_str(raw));
        uni_string_drop(&raw);
    }
    return any;
}

static uni_String uni_io_read_all(void) {
    uni_flush_stdout();
    uni_String s = {0};
    uint8_t buf[65536];
    size_t n;
    while ((n = fread(buf, 1, sizeof buf, stdin)) > 0) uni_string_push_bytes(&s, buf, (int64_t)n);
    if (uni_utf8_valid(s.ptr, s.len)) return s;
    uni_String t = uni_string_from_utf8_lossy(uni_as_str(s));
    uni_string_drop(&s);
    return t;
}

/* ---------- os ---------- */

static bool uni_os_env(uni_str name, uni_String *out) {
    if (uni_has_nul(name)) return false;
    char *n = uni_cpath(name);
    const char *v = getenv(n);
    free(n);
    if (!v) return false;
    *out = uni_text_of(v, (int64_t)strlen(v));
    return true;
}

static bool uni_os_cwd(uni_String *out, uni_String *err) {
    uni_outside();
    char buf[4096];
    if (!getcwd(buf, sizeof buf)) {
        *err = uni_io_error("read the current directory", (uni_str){0}, errno);
        return false;
    }
    *out = uni_text_of(buf, (int64_t)strlen(buf));
    return true;
}

/* `os.home` (0), `os.caches` (1) and `os.documents` (2): from `HOME`, which in an iOS app is
 * its container, and on Linux the XDG variables first. The folders are named, not made. */
static bool uni_os_folder(int64_t which, uni_String *out, uni_String *err) {
    uni_outside();
    static const char *what[] = {"the home folder", "the caches folder", "the documents folder"};
#if !defined(__APPLE__)
    const char *xdg = which == 1 ? getenv("XDG_CACHE_HOME") : which == 2 ? getenv("XDG_DOCUMENTS_DIR") : NULL;
    /* An XDG variable must be an absolute path to count. */
    if (xdg && xdg[0] == '/') {
        *out = uni_text_of(xdg, (int64_t)strlen(xdg));
        return true;
    }
#endif
    const char *home = getenv("HOME");
    if (!home || home[0] != '/') {
        *err = (uni_String){0};
        const char *m1 = "cannot find ";
        uni_string_push(err, (uni_str){(const uint8_t *)m1, (int64_t)strlen(m1)});
        uni_string_push(err, (uni_str){(const uint8_t *)what[which], (int64_t)strlen(what[which])});
        const char *m2 = ": HOME is not set";
        uni_string_push(err, (uni_str){(const uint8_t *)m2, (int64_t)strlen(m2)});
        return false;
    }
#if defined(__APPLE__)
    static const char *under[] = {"", "/Library/Caches", "/Documents"};
#else
    static const char *under[] = {"", "/.cache", "/Documents"};
#endif
    size_t n = strlen(home);
    while (n > 1 && home[n - 1] == '/') n--;
    *out = uni_text_of(home, (int64_t)n);
    uni_string_push(out, (uni_str){(const uint8_t *)under[which], (int64_t)strlen(under[which])});
    return true;
}

/* The most memory the program has held at once, in bytes. */
static int64_t uni_os_peak_memory(void) {
#if defined(__wasi__)
    return 0; /* WASI does not report it. */
#else
    struct rusage u;
    if (getrusage(RUSAGE_SELF, &u) != 0) return 0;
#if defined(__APPLE__)
    return (int64_t)u.ru_maxrss;
#else
    return (int64_t)u.ru_maxrss * 1024;
#endif
#endif
}

static UNI_NORETURN void uni_os_exit(int64_t code) {
    uni_flush_stdout();
    fflush(stderr);
    exit((int)(code & 255));
}

/* `testing.skip`: the test goes no further, and `uni test` counts it as skipped, not as passed,
 * with `why`: the test's process leaves it in the file `UNI_TEST_SKIPPED` names. Like a failed
 * `assert`, it goes back to the test at once. */
static UNI_NORETURN void uni_test_skip(uni_str why) {
    fflush(stdout);
    if (!uni_test_active || !uni_is_main) {
        fputs(uni_color_err() ? "\x1b[1;31mpanic:\x1b[0m " : "panic: ", stderr);
        fputs(uni_test_active ? "`testing.skip` was called on a thread, which can't end the test that started it\n" : "`testing.skip` was called outside a test\n", stderr);
        exit(101);
    }
    const char *path = getenv("UNI_TEST_SKIPPED");
    FILE *f = path && *path ? fopen(path, "w") : NULL;
    if (f) {
        fwrite(why.ptr, 1, (size_t)why.len, f);
        fclose(f);
    }
    longjmp(uni_test_jmp, 2);
}

/* ---------- `sys`: what the standard library's Uni modules ask of the operating system ---------- */

#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
#include <fcntl.h>
#include <time.h>

#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0
#endif

/* Held to read while a pipe or a socket is made where that takes two calls (macOS has neither
 * `pipe2` nor `SOCK_CLOEXEC`), until it is closed on exec, and to write around `fork`: a child
 * started meanwhile by another thread would keep it open for as long as it runs, so a read of the
 * pipe would not end, the other side of a connection would not see it close, and a listener's
 * port would stay taken. */
UNI_GLOBAL pthread_rwlock_t uni_fork_lock UNI_INIT(PTHREAD_RWLOCK_INITIALIZER);

#if defined(__linux__)
/* Declared by <sys/socket.h> only with _GNU_SOURCE. */
extern int accept4(int fd, struct sockaddr *addr, socklen_t *len, int flags);
#else
/* `fd`, just made while `uni_fork_lock` is held to read, closed on exec; the lock is given back. */
static int uni_fd_made(int fd) {
    int code = errno;
    if (fd >= 0) fcntl(fd, F_SETFD, FD_CLOEXEC);
    pthread_rwlock_unlock(&uni_fork_lock);
    errno = code;
    return fd;
}
#endif

/* `socket` and `accept`, whose descriptor no child inherits. A listening socket does not block,
 * so neither call holds up a `fork`. */
static int uni_sock_open(int family, int type, int protocol) {
#if defined(__linux__)
    return socket(family, type | SOCK_CLOEXEC, protocol);
#else
    pthread_rwlock_rdlock(&uni_fork_lock);
    return uni_fd_made(socket(family, type, protocol));
#endif
}

static int uni_sock_accept(int fd) {
#if defined(__linux__)
    return accept4(fd, NULL, NULL, SOCK_CLOEXEC);
#else
    pthread_rwlock_rdlock(&uni_fork_lock);
    return uni_fd_made(accept(fd, NULL, NULL));
#endif
}

/* No `SIGPIPE` when the other side has closed, and a call that would wait gives `EAGAIN`. */
static void uni_sock_setup(int fd) {
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
#ifdef SO_NOSIGPIPE
    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
}

/* TCP keep-alive on a connected socket: after 60 s without traffic the system sends a probe
   every 10 s, and after 6 unanswered ones the connection fails. So a peer that vanished without
   closing (a crashed host, a dropped route) ends a wait that has no time limit in about two
   minutes, instead of the system's default of over two hours. */
static void uni_sock_keepalive(int fd) {
    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_KEEPALIVE, &one, sizeof one);
#if defined(TCP_KEEPIDLE)
    int idle = 60, intvl = 10, cnt = 6;
    setsockopt(fd, IPPROTO_TCP, TCP_KEEPIDLE, &idle, sizeof idle);
    setsockopt(fd, IPPROTO_TCP, TCP_KEEPINTVL, &intvl, sizeof intvl);
    setsockopt(fd, IPPROTO_TCP, TCP_KEEPCNT, &cnt, sizeof cnt);
#elif defined(TCP_KEEPALIVE)
    int idle = 60;
    setsockopt(fd, IPPROTO_TCP, TCP_KEEPALIVE, &idle, sizeof idle);
#endif
}

/* `n` bytes from the operating system's cryptographic generator, without a descriptor where the
 * system has a call for it: `getrandom` on Linux, `arc4random_buf` on macOS and Android (where
 * it is fed by `getrandom` and cannot fail). Only a Linux older than 3.17, or a sandbox that
 * refuses the call, reads /dev/urandom, opened once and kept. False, with `errno` set, only when
 * that cannot be opened even after waiting a moment for a descriptor to come free. */
#if defined(__linux__) && !defined(__ANDROID__)
#include <sys/syscall.h>
extern long syscall(long number, ...);
UNI_GLOBAL int uni_urandom_fd UNI_INIT(-1);
#endif

static bool uni_os_random(void *buf, size_t n) {
#if defined(__APPLE__) || defined(__ANDROID__) || defined(__wasi__)
    arc4random_buf(buf, n);
    return true;
#else
    uint8_t *p = (uint8_t *)buf;
    while (n > 0) {
        long r = -1;
#ifdef SYS_getrandom
        r = syscall(SYS_getrandom, p, n > (1u << 25) ? (size_t)(1u << 25) : n, 0);
        if (r < 0 && errno == EINTR) continue;
#endif
        if (r < 0) {
            int fd = __atomic_load_n(&uni_urandom_fd, __ATOMIC_ACQUIRE);
            for (int tries = 0; fd < 0; tries++) {
                fd = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
                if (fd >= 0) {
                    int none = -1;
                    if (!__atomic_compare_exchange_n(&uni_urandom_fd, &none, fd, false, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
                        close(fd);
                        fd = none;
                    }
                } else if ((errno == EMFILE || errno == ENFILE || errno == EINTR) && tries < 100) {
                    /* Out of descriptors for now: another thread may close one. */
                    struct timespec ms10 = {0, 10000000};
                    nanosleep(&ms10, NULL);
                } else {
                    return false;
                }
            }
            r = read(fd, p, n);
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) {
                if (r == 0) errno = EIO;
                return false;
            }
        }
        p += r;
        n -= (size_t)r;
    }
    return true;
#endif
}

/* Randomness from the operating system, mixed into a per-thread generator. */
UNI_GLOBAL _Thread_local uint64_t uni_rng_state[2];
UNI_GLOBAL _Thread_local bool uni_rng_seeded;
static uint64_t uni_sys_random_u64(void) {
    uint64_t *s = uni_rng_state;
    if (!uni_rng_seeded) {
        if (!uni_os_random(s, sizeof uni_rng_state)) {
            struct timespec ts;
            clock_gettime(CLOCK_REALTIME, &ts);
            s[0] = (uint64_t)ts.tv_nsec * 0x9E3779B97F4A7C15ull ^ (uint64_t)ts.tv_sec;
            s[1] = (uint64_t)(uintptr_t)&ts ^ 0xD1B54A32D192ED03ull;
        }
        if (!s[0] && !s[1]) s[1] = 1;
        uni_rng_seeded = true;
    }
    /* xorshift128+ */
    uint64_t a = s[0], b = s[1];
    s[0] = b;
    a ^= a << 23;
    s[1] = a ^ b ^ (a >> 17) ^ (b >> 26);
    return s[1] + b;
}

/* `n` bytes from the operating system's cryptographic generator. */
static uni_String uni_sys_secure_random(int64_t n) {
    uni_String b = {0};
    if (n <= 0) return b;
    b.ptr = (uint8_t *)uni_alloc((size_t)n);
    b.len = b.cap = n;
    if (!uni_os_random(b.ptr, (size_t)n)) {
        fprintf(stderr, "panic: the operating system gave no random bytes: %s\n", uni_errno_text(errno));
        exit(101);
    }
    return b;
}

/* A random value chosen once for the whole process, and a counter of the whole process that
 * starts at a random value: what makes a BSON ObjectId unique. */
UNI_GLOBAL pthread_once_t uni_unique_once UNI_INIT(PTHREAD_ONCE_INIT);
UNI_GLOBAL uint64_t uni_unique_value;
UNI_GLOBAL uint64_t uni_unique_counter;
static void uni_unique_init(void) {
    uni_String r = uni_sys_secure_random(16);
    memcpy(&uni_unique_value, r.ptr, 8);
    memcpy(&uni_unique_counter, r.ptr + 8, 8);
    free(r.ptr);
}

static uint64_t uni_sys_process_random(void) {
    pthread_once(&uni_unique_once, uni_unique_init);
    return uni_unique_value;
}

static uint64_t uni_sys_process_counter(void) {
    pthread_once(&uni_unique_once, uni_unique_init);
    return __atomic_fetch_add(&uni_unique_counter, 1, __ATOMIC_RELAXED);
}

/* The name of the operating system, as the kernel gives it. */
static uni_str uni_sys_os_type(void) {
#if defined(__APPLE__)
    return (uni_str){ (const uint8_t *)"Darwin", 6 };
#elif defined(__linux__)
    return (uni_str){ (const uint8_t *)"Linux", 5 };
#else
    return (uni_str){ (const uint8_t *)"Unix", 4 };
#endif
}

static int64_t uni_sys_unix_ms(void) {
    uni_outside();
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return uni_skipped_to((int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000, 1);
}

/* Minutes east of UTC for local time at `unix_ms`. */
static int64_t uni_sys_utc_offset_min(int64_t unix_ms) {
    time_t t = (time_t)(unix_ms / 1000);
    struct tm lt;
    if (!localtime_r(&t, &lt)) return 0;
    return (int64_t)lt.tm_gmtoff / 60;
}

static UNI_COLD uni_String uni_net_error(const char *what, uni_str host, int64_t port, const char *reason) {
    uni_String e = {0};
    uni_string_push(&e, (uni_str){(const uint8_t *)"cannot ", 7});
    uni_string_push(&e, (uni_str){(const uint8_t *)what, (int64_t)strlen(what)});
    if (host.ptr) {
        char p[32];
        int n = port >= 0 ? snprintf(p, sizeof p, ":%lld", (long long)port) : 0;
        uni_string_push(&e, (uni_str){(const uint8_t *)" ", 1});
        uni_string_push(&e, host);
        uni_string_push(&e, (uni_str){(const uint8_t *)p, n});
    }
    if (reason) {
        uni_string_push(&e, (uni_str){(const uint8_t *)": ", 2});
        uni_string_push(&e, (uni_str){(const uint8_t *)reason, (int64_t)strlen(reason)});
    }
    return e;
}

/* ---------- TLS, through OpenSSL loaded when first needed ---------- */
#include <arpa/inet.h>
#include <dlfcn.h>

UNI_GLOBAL struct uni_ssl_api {
    bool loaded;
    const char *problem;
    const void *(*TLS_client_method)(void);
    const void *(*TLS_server_method)(void);
    void *(*SSL_CTX_new)(const void *);
    void (*SSL_CTX_free)(void *);
    int (*SSL_CTX_set_default_verify_paths)(void *);
    int (*SSL_CTX_load_verify_locations)(void *, const char *, const char *);
    void (*SSL_CTX_set_verify)(void *, int, void *);
    void (*SSL_set_verify)(void *, int, void *);
    uint64_t (*SSL_CTX_set_options)(void *, uint64_t);
    long (*SSL_CTX_ctrl)(void *, int, long, void *);
    int (*SSL_CTX_use_certificate_chain_file)(void *, const char *);
    int (*SSL_CTX_use_PrivateKey_file)(void *, const char *, int);
    int (*SSL_CTX_check_private_key)(const void *);
    void *(*SSL_new)(void *);
    void (*SSL_free)(void *);
    int (*SSL_set_fd)(void *, int);
    long (*SSL_ctrl)(void *, int, long, void *);
    int (*SSL_set1_host)(void *, const char *);
    void *(*SSL_get0_param)(void *);
    int (*X509_VERIFY_PARAM_set1_ip_asc)(void *, const char *);
    int (*SSL_connect)(void *);
    int (*SSL_accept)(void *);
    int (*SSL_read)(void *, void *, int);
    int (*SSL_write)(void *, const void *, int);
    int (*SSL_get_error)(const void *, int);
    int (*SSL_shutdown)(void *);
    int (*SSL_get_fd)(const void *);
    long (*SSL_get_verify_result)(const void *);
    const char *(*X509_verify_cert_error_string)(long);
    unsigned long (*ERR_get_error)(void);
    void (*ERR_error_string_n)(unsigned long, char *, size_t);
    void (*ERR_clear_error)(void);
    /* ALPN, optional (OpenSSL 1.0.2 has it; every version loaded here does, but it is checked). */
    int (*SSL_set_alpn_protos)(void *, const unsigned char *, unsigned int);
    void (*SSL_get0_alpn_selected)(const void *, const unsigned char **, unsigned int *);
    void (*SSL_CTX_set_alpn_select_cb)(void *, int (*)(void *, const unsigned char **, unsigned char *, const unsigned char *, unsigned int, void *), void *);
    void *client_ctx;
} uni_ssl;

UNI_GLOBAL pthread_once_t uni_ssl_once UNI_INIT(PTHREAD_ONCE_INIT);

/* TLS 1.2 or newer, whatever the system's OpenSSL configuration allows: 1.0 and 1.1 are
 * broken (RFC 8996). `SSL_CTX_set_min_proto_version` is a macro over `SSL_CTX_ctrl`. */
static bool uni_ssl_min_version(void *ctx) {
    return uni_ssl.SSL_CTX_ctrl(ctx, 123 /* SSL_CTRL_SET_MIN_PROTO_VERSION */, 0x0303 /* TLS1_2_VERSION */, NULL) == 1;
}

static void uni_ssl_load_once(void) {
#ifdef UNI_STATIC
    /* `uni build --static`: a static executable cannot load shared libraries. */
    uni_ssl.problem = "TLS needs OpenSSL, which a static executable cannot load; build the program without --static to use TLS";
    return;
#endif
#ifdef UNI_IOS
    /* iOS lets a program load no library of its own, and has no OpenSSL. */
    uni_ssl.problem = "a TLS server is not available on iOS yet: it needs OpenSSL, which iOS does not have and does not let a program load (TLS clients use Network.framework)";
    return;
#endif
    /* Linux sonames, then macOS: Homebrew (Apple silicon and Intel), MacPorts, and 1.1. The
     * system's own /usr/lib/libssl.dylib is left out: macOS stops programs that load it. */
    const char *names[] = {uni_lib_env("UNI_LIBSSL"), "libssl.so.3", "libssl.so.1.1", "libssl.so", "libssl.3.dylib",
                           "/opt/homebrew/opt/openssl@3/lib/libssl.3.dylib", "/usr/local/opt/openssl@3/lib/libssl.3.dylib",
                           "/opt/homebrew/lib/libssl.3.dylib", "/usr/local/lib/libssl.3.dylib", "/opt/local/lib/libssl.3.dylib",
                           "/opt/homebrew/opt/openssl@1.1/lib/libssl.1.1.dylib", "/usr/local/opt/openssl@1.1/lib/libssl.1.1.dylib"};
    const char *crypto[] = {uni_lib_env("UNI_LIBCRYPTO"), "libcrypto.so.3", "libcrypto.so.1.1", "libcrypto.so", "libcrypto.3.dylib",
                            "/opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib", "/usr/local/opt/openssl@3/lib/libcrypto.3.dylib",
                            "/opt/homebrew/lib/libcrypto.3.dylib", "/usr/local/lib/libcrypto.3.dylib", "/opt/local/lib/libcrypto.3.dylib",
                            "/opt/homebrew/opt/openssl@1.1/lib/libcrypto.1.1.dylib", "/usr/local/opt/openssl@1.1/lib/libcrypto.1.1.dylib"};
    void *h = NULL, *c = NULL;
    for (size_t i = 0; i < sizeof names / sizeof *names && !h; i++)
        if (names[i]) h = dlopen(names[i], RTLD_NOW | RTLD_LOCAL);
    for (size_t i = 0; i < sizeof crypto / sizeof *crypto && !c; i++)
        if (crypto[i]) c = dlopen(crypto[i], RTLD_NOW | RTLD_LOCAL);
    if (!h || !c) {
        uni_ssl.problem = "TLS needs OpenSSL (libssl 1.1 or 3), which was not found; set UNI_LIBSSL and UNI_LIBCRYPTO to its files";
        return;
    }
    bool ok = true;
#define UNI_SSL_SYM(lib, name) ok = ((*(void **)&uni_ssl.name = dlsym(lib, #name)) != NULL) && ok
    UNI_SSL_SYM(h, TLS_client_method);
    UNI_SSL_SYM(h, TLS_server_method);
    UNI_SSL_SYM(h, SSL_CTX_new);
    UNI_SSL_SYM(h, SSL_CTX_free);
    UNI_SSL_SYM(h, SSL_CTX_ctrl);
    UNI_SSL_SYM(h, SSL_CTX_set_default_verify_paths);
    UNI_SSL_SYM(h, SSL_CTX_set_verify);
    UNI_SSL_SYM(h, SSL_set_verify);
    UNI_SSL_SYM(h, SSL_CTX_use_certificate_chain_file);
    UNI_SSL_SYM(h, SSL_CTX_use_PrivateKey_file);
    UNI_SSL_SYM(h, SSL_CTX_check_private_key);
    UNI_SSL_SYM(h, SSL_new);
    UNI_SSL_SYM(h, SSL_free);
    UNI_SSL_SYM(h, SSL_set_fd);
    UNI_SSL_SYM(h, SSL_ctrl);
    UNI_SSL_SYM(h, SSL_set1_host);
    UNI_SSL_SYM(h, SSL_get0_param);
    UNI_SSL_SYM(h, SSL_connect);
    UNI_SSL_SYM(h, SSL_accept);
    UNI_SSL_SYM(h, SSL_read);
    UNI_SSL_SYM(h, SSL_write);
    UNI_SSL_SYM(h, SSL_get_error);
    UNI_SSL_SYM(h, SSL_shutdown);
    UNI_SSL_SYM(h, SSL_get_fd);
    UNI_SSL_SYM(h, SSL_get_verify_result);
    UNI_SSL_SYM(c, X509_VERIFY_PARAM_set1_ip_asc);
    UNI_SSL_SYM(c, X509_verify_cert_error_string);
    UNI_SSL_SYM(c, ERR_get_error);
    UNI_SSL_SYM(c, ERR_error_string_n);
    UNI_SSL_SYM(c, ERR_clear_error);
    /* Optional: OpenSSL 3 calls an end of stream without `close_notify` an error unless told. */
    *(void **)&uni_ssl.SSL_CTX_set_options = dlsym(h, "SSL_CTX_set_options");
    /* Only for connections given their own trusted certificates. */
    *(void **)&uni_ssl.SSL_CTX_load_verify_locations = dlsym(h, "SSL_CTX_load_verify_locations");
    /* Only for connections that name the protocols they speak, as gRPC's `h2`. */
    *(void **)&uni_ssl.SSL_set_alpn_protos = dlsym(h, "SSL_set_alpn_protos");
    *(void **)&uni_ssl.SSL_get0_alpn_selected = dlsym(h, "SSL_get0_alpn_selected");
    *(void **)&uni_ssl.SSL_CTX_set_alpn_select_cb = dlsym(h, "SSL_CTX_set_alpn_select_cb");
#undef UNI_SSL_SYM
    if (!ok) {
        uni_ssl.problem = "the OpenSSL library found lacks functions TLS needs (OpenSSL 1.1 or newer is required)";
        return;
    }
    void *ctx = uni_ssl.SSL_CTX_new(uni_ssl.TLS_client_method());
    if (!ctx || !uni_ssl_min_version(ctx) || uni_ssl.SSL_CTX_set_default_verify_paths(ctx) != 1) {
        uni_ssl.problem = "cannot set up TLS: the system's certificates could not be loaded";
        return;
    }
    uni_ssl.SSL_CTX_set_verify(ctx, 1 /* SSL_VERIFY_PEER */, NULL);
    if (uni_ssl.SSL_CTX_set_options) uni_ssl.SSL_CTX_set_options(ctx, 1u << 7 /* SSL_OP_IGNORE_UNEXPECTED_EOF */);
    uni_ssl.client_ctx = ctx;
    uni_ssl.loaded = true;
}

static bool uni_ssl_ready(uni_String *err) {
    pthread_once(&uni_ssl_once, uni_ssl_load_once);
    if (uni_ssl.loaded) return true;
    *err = uni_net_error("use TLS", (uni_str){0}, -1, NULL);
    err->len = 0;
    uni_string_push(err, (uni_str){(const uint8_t *)uni_ssl.problem, (int64_t)strlen(uni_ssl.problem)});
    return false;
}

/* OpenSSL's reason for the last failure, or the certificate problem. */
static const char *uni_ssl_reason(void *ssl, char *buf, size_t n) {
    long v = ssl ? uni_ssl.SSL_get_verify_result(ssl) : 0;
    if (v != 0) return uni_ssl.X509_verify_cert_error_string(v);
    unsigned long e = uni_ssl.ERR_get_error();
    if (!e) return "the connection was closed during the handshake";
    uni_ssl.ERR_error_string_n(e, buf, n);
    return buf;
}

/* A server context from PEM files. */
static bool uni_sys_tls_server(uni_str cert, uni_str key, int64_t *out, uni_String *err) {
    if (!uni_ssl_ready(err)) return false;
    void *ctx = uni_ssl.SSL_CTX_new(uni_ssl.TLS_server_method());
    char *c = uni_cpath(cert), *k = uni_cpath(key);
    char buf[256];
    bool ok = ctx && uni_ssl_min_version(ctx) && uni_ssl.SSL_CTX_use_certificate_chain_file(ctx, c) == 1 && uni_ssl.SSL_CTX_use_PrivateKey_file(ctx, k, 1 /* PEM */) == 1 &&
              uni_ssl.SSL_CTX_check_private_key(ctx) == 1;
    free(c);
    free(k);
    if (!ok) {
        *err = uni_net_error("load the TLS certificate", cert, -1, uni_ssl_reason(NULL, buf, sizeof buf));
        if (ctx) uni_ssl.SSL_CTX_free(ctx);
        return false;
    }
    if (uni_ssl.SSL_CTX_set_options) uni_ssl.SSL_CTX_set_options(ctx, 1u << 7);
    *out = (int64_t)(intptr_t)ctx;
    return true;
}

/* ALPN (RFC 7301): the protocols a connection may speak, as a list of names separated by commas
 * ("h2", "h2,http/1.1"), written the way TLS sends them: each name after its length. The length
 * of what was written, or -1 if a name is empty or the list too long. */
static int uni_alpn_wire(uni_str list, unsigned char *out, int cap) {
    int n = 0;
    int64_t start = 0;
    for (int64_t i = 0; i <= list.len; i++) {
        if (i < list.len && list.ptr[i] != ',') continue;
        int64_t len = i - start;
        if (len <= 0 || len > 255 || n + 1 + len > cap) return -1;
        out[n++] = (unsigned char)len;
        memcpy(out + n, list.ptr + start, (size_t)len);
        n += (int)len;
        start = i + 1;
    }
    return n;
}

/* A server's protocols, for the context that chooses among the client's with them; kept until
 * the context is freed. */
typedef struct uni_alpn_server {
    void *ctx;
    int len;
    unsigned char wire[256];
    struct uni_alpn_server *next;
} uni_alpn_server;
UNI_GLOBAL uni_alpn_server *uni_alpn_servers;
UNI_GLOBAL pthread_mutex_t uni_alpn_lock UNI_INIT(PTHREAD_MUTEX_INITIALIZER);

/* The first of the server's protocols that the client offers, in the server's order of
 * preference; with none in common, no protocol is chosen and the handshake goes on, as for a
 * client that offered none. */
static int uni_alpn_select(void *ssl, const unsigned char **out, unsigned char *outlen, const unsigned char *in, unsigned int inlen, void *arg) {
    (void)ssl;
    uni_alpn_server *a = (uni_alpn_server *)arg;
    for (int i = 0; i < a->len; i += 1 + a->wire[i]) {
        for (unsigned int j = 0; j < inlen; j += 1u + in[j]) {
            if (j + 1u + in[j] > inlen) break;
            if (in[j] == a->wire[i] && memcmp(in + j + 1, a->wire + i + 1, in[j]) == 0) {
                *out = in + j + 1;
                *outlen = in[j];
                return 0; /* SSL_TLSEXT_ERR_OK */
            }
        }
    }
    return 3; /* SSL_TLSEXT_ERR_NOACK */
}

/* Has a server context choose its connections' protocol from `list` (`uni_alpn_wire`). */
static bool uni_sys_tls_server_alpn(int64_t ctx, uni_str list, uni_String *err) {
    uni_alpn_server *a = (uni_alpn_server *)calloc(1, sizeof *a);
    a->len = uni_alpn_wire(list, a->wire, (int)sizeof a->wire);
    if (a->len < 0) {
        *err = uni_net_error("use the protocols", list, -1, "each name must have 1 to 255 bytes, and all of them together fewer than 256");
        free(a);
        return false;
    }
    if (!ctx || !uni_ssl.SSL_CTX_set_alpn_select_cb) {
        *err = uni_net_error("use the protocols", list, -1, ctx ? "the OpenSSL found cannot choose a protocol (ALPN)" : "the listener has no TLS");
        free(a);
        return false;
    }
    a->ctx = (void *)(intptr_t)ctx;
    pthread_mutex_lock(&uni_alpn_lock);
    a->next = uni_alpn_servers;
    uni_alpn_servers = a;
    pthread_mutex_unlock(&uni_alpn_lock);
    uni_ssl.SSL_CTX_set_alpn_select_cb(a->ctx, uni_alpn_select, a);
    return true;
}

static void uni_sys_tls_server_free(int64_t ctx) {
    if (!ctx) return;
    uni_ssl.SSL_CTX_free((void *)(intptr_t)ctx);
    pthread_mutex_lock(&uni_alpn_lock);
    for (uni_alpn_server **at = &uni_alpn_servers; *at; at = &(*at)->next) {
        if ((*at)->ctx == (void *)(intptr_t)ctx) {
            uni_alpn_server *gone = *at;
            *at = gone->next;
            free(gone);
            break;
        }
    }
    pthread_mutex_unlock(&uni_alpn_lock);
}

/* OpenSSL writes to the socket with `write`, which raises `SIGPIPE` when the other side has gone.
 * Around each TLS call that may write, the signal is held back on this thread, and one it raised
 * is taken away again, so the call fails with an error instead of ending the program. macOS
 * marks the socket itself (`SO_NOSIGPIPE`). */
typedef struct {
#if !defined(SO_NOSIGPIPE)
    sigset_t old;
#endif
    int unused;
} uni_sigpipe_guard;

static void uni_sigpipe_hold(uni_sigpipe_guard *g) {
    (void)g;
#if !defined(SO_NOSIGPIPE)
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGPIPE);
    pthread_sigmask(SIG_BLOCK, &set, &g->old);
#endif
}

static void uni_sigpipe_release(uni_sigpipe_guard *g) {
    (void)g;
#if !defined(SO_NOSIGPIPE)
    int code = errno;
    if (code == EPIPE && !sigismember(&g->old, SIGPIPE)) {
        sigset_t set;
        sigemptyset(&set);
        sigaddset(&set, SIGPIPE);
        struct timespec zero = {0, 0};
        while (sigtimedwait(&set, NULL, &zero) < 0 && errno == EINTR) {}
    }
    pthread_sigmask(SIG_SETMASK, &g->old, NULL);
    errno = code;
#endif
}

#define UNI_SSL_GUARDED(call) ({ uni_sigpipe_guard _g; uni_sigpipe_hold(&_g); __auto_type _r = (call); uni_sigpipe_release(&_g); _r; })

/* ---------- TLS clients through Network.framework (`UNI_APPLE_TLS`: macOS and iOS) ----------
 * iOS has no OpenSSL and lets a program load none, and macOS ships none a program may use, so a
 * TLS client on Apple's systems is Apple's: an `nw_connection`
 * does the handshake, checks the certificate with `SecTrust` and keeps the session. It reaches
 * the server through the socket the program already has, so `start_tls` works as it does with
 * OpenSSL, after a plain exchange as databases make one, or through a proxy: the connection is
 * made to a listening socket of this process's own (a Unix socket in a private folder), and what
 * arrives there is relayed to the program's socket and back. The program reads and writes the
 * plain text through one end of a socket pair (`app`), as it would any socket, and the other end
 * is relayed to and from the connection. All of it runs on the session's dispatch queue. */
#ifdef UNI_APPLE_TLS
#include <dispatch/dispatch.h>
#include <stdatomic.h>
#include <sys/un.h>

/* Network.framework, Security and CoreFoundation, loaded when the first session starts: a program
 * that makes no TLS connection does not pay for loading them as it starts. Their headers are not
 * included: the runtime shares a C file with the program's own code, whose names (a `Point`, a
 * `check`) those headers would take. Their objects are pointers here, and their functions are
 * declared as the SDK declares them. */
typedef void *uni_nw_obj;              /* nw_connection_t, nw_parameters_t, sec_trust_t, ... */
typedef const void *uni_cf;            /* CFStringRef, CFArrayRef, SecTrustRef, ... */
typedef void (^uni_nw_configure)(uni_nw_obj options);
typedef void (^uni_nw_state_handler)(int state, uni_nw_obj error);
typedef void (^uni_nw_send_done)(uni_nw_obj error);
typedef void (^uni_nw_received)(dispatch_data_t content, uni_nw_obj context, bool complete, uni_nw_obj error);
typedef void (^uni_sec_verify_done)(bool trusted);
typedef void (^uni_sec_verify)(uni_nw_obj metadata, uni_nw_obj trust, uni_sec_verify_done complete);
enum { UNI_NW_WAITING = 1, UNI_NW_READY = 3, UNI_NW_FAILED = 4, UNI_NW_CANCELLED = 5 };
#define UNI_CF_UTF8 0x08000100u        /* kCFStringEncodingUTF8 */
#define UNI_TLS_1_2 0x0303             /* tls_protocol_version_TLSv12 */

UNI_GLOBAL struct uni_nw_api {
    bool loaded;
    uni_nw_obj (*nw_parameters_create_secure_tcp)(uni_nw_configure tls, uni_nw_configure tcp);
    uni_nw_obj (*nw_tls_copy_sec_protocol_options)(uni_nw_obj options);
    uni_nw_obj (*nw_endpoint_create_address)(const struct sockaddr *address);
    uni_nw_obj (*nw_connection_create)(uni_nw_obj endpoint, uni_nw_obj parameters);
    void (*nw_connection_set_queue)(uni_nw_obj connection, dispatch_queue_t queue);
    void (*nw_connection_set_state_changed_handler)(uni_nw_obj connection, uni_nw_state_handler handler);
    void (*nw_connection_start)(uni_nw_obj connection);
    void (*nw_connection_cancel)(uni_nw_obj connection);
    void (*nw_connection_send)(uni_nw_obj connection, dispatch_data_t content, uni_nw_obj context, bool complete, uni_nw_send_done done);
    void (*nw_connection_receive)(uni_nw_obj connection, uint32_t min, uint32_t max, uni_nw_received done);
    uni_cf (*nw_error_copy_cf_error)(uni_nw_obj error);
    void (*nw_release)(uni_nw_obj object);
    void (*sec_protocol_options_set_min_tls_protocol_version)(uni_nw_obj options, int version);
    void (*sec_protocol_options_set_tls_server_name)(uni_nw_obj options, const char *name);
    void (*sec_protocol_options_set_verify_block)(uni_nw_obj options, uni_sec_verify verify, dispatch_queue_t queue);
    /* Optional: ALPN, for a connection that names its protocols. */
    void (*sec_protocol_options_add_tls_application_protocol)(uni_nw_obj options, const char *protocol);
    const char *(*sec_protocol_metadata_get_negotiated_protocol)(uni_nw_obj metadata);
    uni_cf (*sec_trust_copy_ref)(uni_nw_obj trust);
    int32_t (*SecTrustSetPolicies)(uni_cf trust, uni_cf policies);
    int32_t (*SecTrustSetAnchorCertificates)(uni_cf trust, uni_cf anchors);
    int32_t (*SecTrustSetAnchorCertificatesOnly)(uni_cf trust, bool only);
    bool (*SecTrustEvaluateWithError)(uni_cf trust, uni_cf *error);
    uni_cf (*SecTrustCopyCertificateChain)(uni_cf trust);
    uni_cf (*SecPolicyCreateSSL)(bool server, uni_cf hostname);
    uni_cf (*SecPolicyCreateBasicX509)(void);
    uni_cf (*SecCertificateCreateWithData)(uni_cf allocator, uni_cf data);
    uni_cf (*SecCertificateCopyData)(uni_cf certificate);
    uni_cf (*CFStringCreateWithCString)(uni_cf allocator, const char *text, uint32_t encoding);
    bool (*CFStringGetCString)(uni_cf string, char *buffer, long size, uint32_t encoding);
    uni_cf (*CFErrorCopyDescription)(uni_cf error);
    long (*CFErrorGetCode)(uni_cf error);
    void (*CFRelease)(uni_cf object);
    uni_cf (*CFDataCreateMutable)(uni_cf allocator, long capacity);
    void (*CFDataAppendBytes)(uni_cf data, const uint8_t *bytes, long length);
    const uint8_t *(*CFDataGetBytePtr)(uni_cf data);
    long (*CFDataGetLength)(uni_cf data);
    uni_cf (*CFArrayCreateMutable)(uni_cf allocator, long capacity, const void *callbacks);
    void (*CFArrayAppendValue)(uni_cf array, const void *value);
    long (*CFArrayGetCount)(uni_cf array);
    const void *(*CFArrayGetValueAtIndex)(uni_cf array, long at);
    uni_nw_obj message_default, message_final;
    uni_nw_configure configure_default;
    const void *array_callbacks;
} uni_nw;
UNI_GLOBAL pthread_once_t uni_nw_once UNI_INIT(PTHREAD_ONCE_INIT);

static void uni_nw_load_once(void) {
    void *Network = dlopen("/System/Library/Frameworks/Network.framework/Network", RTLD_NOW | RTLD_LOCAL);
    void *Security = dlopen("/System/Library/Frameworks/Security.framework/Security", RTLD_NOW | RTLD_LOCAL);
    void *CoreFoundation = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", RTLD_NOW | RTLD_LOCAL);
    if (!Network || !Security || !CoreFoundation) return;
    bool ok = true;
#define UNI_NW_SYM(lib, name) ok = ((*(void **)&uni_nw.name = dlsym(lib, #name)) != NULL) && ok
    UNI_NW_SYM(Network, nw_parameters_create_secure_tcp);
    UNI_NW_SYM(Network, nw_tls_copy_sec_protocol_options);
    UNI_NW_SYM(Network, nw_endpoint_create_address);
    UNI_NW_SYM(Network, nw_connection_create);
    UNI_NW_SYM(Network, nw_connection_set_queue);
    UNI_NW_SYM(Network, nw_connection_set_state_changed_handler);
    UNI_NW_SYM(Network, nw_connection_start);
    UNI_NW_SYM(Network, nw_connection_cancel);
    UNI_NW_SYM(Network, nw_connection_send);
    UNI_NW_SYM(Network, nw_connection_receive);
    UNI_NW_SYM(Network, nw_error_copy_cf_error);
    UNI_NW_SYM(Network, nw_release);
    UNI_NW_SYM(Security, sec_protocol_options_set_min_tls_protocol_version);
    UNI_NW_SYM(Security, sec_protocol_options_set_tls_server_name);
    UNI_NW_SYM(Security, sec_protocol_options_set_verify_block);
    UNI_NW_SYM(Security, sec_trust_copy_ref);
    UNI_NW_SYM(Security, SecTrustSetPolicies);
    UNI_NW_SYM(Security, SecTrustSetAnchorCertificates);
    UNI_NW_SYM(Security, SecTrustSetAnchorCertificatesOnly);
    UNI_NW_SYM(Security, SecTrustEvaluateWithError);
    UNI_NW_SYM(Security, SecTrustCopyCertificateChain);
    UNI_NW_SYM(Security, SecPolicyCreateSSL);
    UNI_NW_SYM(Security, SecPolicyCreateBasicX509);
    UNI_NW_SYM(Security, SecCertificateCreateWithData);
    UNI_NW_SYM(Security, SecCertificateCopyData);
    UNI_NW_SYM(CoreFoundation, CFStringCreateWithCString);
    UNI_NW_SYM(CoreFoundation, CFStringGetCString);
    UNI_NW_SYM(CoreFoundation, CFErrorCopyDescription);
    UNI_NW_SYM(CoreFoundation, CFErrorGetCode);
    UNI_NW_SYM(CoreFoundation, CFRelease);
    UNI_NW_SYM(CoreFoundation, CFDataCreateMutable);
    UNI_NW_SYM(CoreFoundation, CFDataAppendBytes);
    UNI_NW_SYM(CoreFoundation, CFDataGetBytePtr);
    UNI_NW_SYM(CoreFoundation, CFDataGetLength);
    UNI_NW_SYM(CoreFoundation, CFArrayCreateMutable);
    UNI_NW_SYM(CoreFoundation, CFArrayAppendValue);
    UNI_NW_SYM(CoreFoundation, CFArrayGetCount);
    UNI_NW_SYM(CoreFoundation, CFArrayGetValueAtIndex);
#undef UNI_NW_SYM
    *(void **)&uni_nw.sec_protocol_options_add_tls_application_protocol = dlsym(Security, "sec_protocol_options_add_tls_application_protocol");
    *(void **)&uni_nw.sec_protocol_metadata_get_negotiated_protocol = dlsym(Security, "sec_protocol_metadata_get_negotiated_protocol");
    uni_nw_obj *d = (uni_nw_obj *)dlsym(Network, "_nw_content_context_default_message");
    uni_nw_obj *f = (uni_nw_obj *)dlsym(Network, "_nw_content_context_final_send");
    uni_nw_configure *c = (uni_nw_configure *)dlsym(Network, "_nw_parameters_configure_protocol_default_configuration");
    uni_nw.array_callbacks = dlsym(CoreFoundation, "kCFTypeArrayCallBacks");
    if (!ok || !d || !f || !c || !uni_nw.array_callbacks) return;
    uni_nw.message_default = *d;
    uni_nw.message_final = *f;
    uni_nw.configure_default = *c;
    uni_nw.loaded = true;
}

/* Writes to one socket of a session: how many have not finished, and whether what feeds it has
 * ended, after which the socket is shut for writing once they have. On the session's queue. */
typedef struct {
    int pending;
    bool ended;
} uni_atls_out;

typedef struct uni_atls {
    atomic_int refs;      /* the program's handle, the connection, and each relay channel */
    atomic_int state;     /* 0 shaking hands, 1 ready, 2 failed */
    int app, net;         /* the pair: the program's end, and the end relayed to the connection */
    int raw;              /* the program's socket to the server (a copy of the descriptor) */
    int listener;         /* where the connection arrives, until it has */
    int notify[2];        /* a byte when the handshake has ended, either way */
    char path[sizeof(((struct sockaddr_un *)0)->sun_path)];
    char dir[sizeof(((struct sockaddr_un *)0)->sun_path)];
    char reason[512];
    uni_atls_out to_net, to_relay, to_raw;
    int check;            /* 0 any certificate, 1 one from a trusted issuer, 2 also for `host` */
    char *host;
    char *alpn;           /* the protocols offered, separated by commas, or NULL */
    char alpn_got[256];   /* the one the server chose, or empty */
    uni_cf anchors;   /* the trusted certificates given, or NULL for the system's */
    bool only_anchors;    /* the given ones alone (`ca_file`), or beside the system's (`SSL_CERT_FILE`) */
    dispatch_queue_t q;
    uni_nw_obj conn;
    dispatch_source_t accepting;
    dispatch_io_t io_net, io_relay, io_raw;
    bool closed;
} uni_atls;


/* A session as a `tls` handle: its address with the lowest bit set, which an OpenSSL session's
 * (a server's, on macOS) never has. */
#define UNI_ATLS_HANDLE(s) ((int64_t)(intptr_t)(s) | 1)
#define UNI_ATLS_OF(tls) (((tls) & 1) ? (uni_atls *)(intptr_t)((tls) & ~(int64_t)1) : NULL)

static void uni_atls_unref(uni_atls *s) {
    if (atomic_fetch_sub(&s->refs, 1) != 1) return;
    close(s->notify[0]);
    close(s->notify[1]);
    if (s->anchors) uni_nw.CFRelease(s->anchors);
    if (s->conn) uni_nw.nw_release(s->conn);
    dispatch_release(s->q);
    free(s->host);
    free(s->alpn);
    free(s);
}

/* The listening socket's file and folder go as soon as the connection has come, or failed to. */
static void uni_atls_stop_listening(uni_atls *s) {
    if (s->accepting) {
        dispatch_source_cancel(s->accepting);
        dispatch_release(s->accepting);
        s->accepting = NULL;
    } else if (s->listener >= 0) {
        close(s->listener);
    }
    s->listener = -1;
    if (s->path[0]) unlink(s->path);
    if (s->dir[0]) rmdir(s->dir);
    s->path[0] = s->dir[0] = 0;
}

/* The handshake ended: the operation waiting on `notify` wakes up. */
static void uni_atls_settle(uni_atls *s, int state, const char *why) {
    int was = 0;
    if (!atomic_compare_exchange_strong(&s->state, &was, state)) return;
    if (why && !s->reason[0]) snprintf(s->reason, sizeof s->reason, "%s", why);
    char b = 1;
    (void)!write(s->notify[1], &b, 1);
}

static void uni_atls_cf_text(uni_cf t, char *out, size_t n) {
    out[0] = 0;
    if (t) uni_nw.CFStringGetCString(t, out, (long)n, UNI_CF_UTF8);
}

/* A channel over `fd` that owns it and holds a reference to the session until it closes. */
static dispatch_io_t uni_atls_channel(uni_atls *s, int fd) {
    atomic_fetch_add(&s->refs, 1);
    dispatch_io_t io = dispatch_io_create(DISPATCH_IO_STREAM, fd, s->q, ^(int e) {
        (void)e;
        close(fd);
        uni_atls_unref(s);
    });
    /* Each piece as it comes: by default a read may wait to gather more, and a TLS record is
     * often a few bytes. */
    dispatch_io_set_low_water(io, 1);
    return io;
}

/* `data` written to `fd` through `io`; the end of the stream to `fd` once every write has gone. */
static void uni_atls_write(uni_atls *s, dispatch_io_t io, int fd, uni_atls_out *out, dispatch_data_t data, void (^then)(bool failed)) {
    out->pending++;
    dispatch_io_write(io, 0, data, s->q, ^(bool done, dispatch_data_t rest, int e) {
        (void)rest;
        if (!done) return;
        out->pending--;
        if (out->ended && out->pending == 0 && !s->closed) shutdown(fd, SHUT_WR);
        if (then) then(e != 0);
    });
}

static void uni_atls_end(uni_atls *s, int fd, uni_atls_out *out) {
    if (out->ended) return;
    out->ended = true;
    if (out->pending == 0 && !s->closed) shutdown(fd, SHUT_WR);
}

/* Everything read from `from`, written to `to_fd`; at the end, `to_fd` is shut for writing once
 * what was written has gone. */
static void uni_atls_pump(uni_atls *s, dispatch_io_t from, dispatch_io_t to, int to_fd, uni_atls_out *out) {
    dispatch_io_read(from, 0, SIZE_MAX, s->q, ^(bool done, dispatch_data_t data, int e) {
        (void)e;
        if (s->closed) return;
        if (data && dispatch_data_get_size(data) > 0) uni_atls_write(s, to, to_fd, out, data, NULL);
        if (done) uni_atls_end(s, to_fd, out);
    });
}

/* What the connection received, written to the pair for the program, one piece at a time. */
static void uni_atls_receive(uni_atls *s) {
    uni_nw.nw_connection_receive(s->conn, 1, 65536, ^(dispatch_data_t content, uni_nw_obj ctx, bool complete, uni_nw_obj e) {
        (void)ctx;
        if (s->closed) return;
        bool end = complete || e != NULL;
        if (content && dispatch_data_get_size(content) > 0) {
            uni_atls_write(s, s->io_net, s->net, &s->to_net, content, ^(bool failed) {
                if (s->closed) return;
                if (failed || end) uni_atls_end(s, s->net, &s->to_net);
                else uni_atls_receive(s);
            });
        } else if (end) {
            uni_atls_end(s, s->net, &s->to_net);
        } else {
            uni_atls_receive(s);
        }
    });
}

/* The handshake is done: the program's writes go to the connection, and what it receives to
 * the program. The end of the program's writing is TLS's `close_notify`. */
static void uni_atls_relay_plain(uni_atls *s) {
    s->io_net = uni_atls_channel(s, s->net);
    dispatch_io_read(s->io_net, 0, SIZE_MAX, s->q, ^(bool done, dispatch_data_t data, int e) {
        (void)e;
        if (s->closed) return;
        if (data && dispatch_data_get_size(data) > 0) uni_nw.nw_connection_send(s->conn, data, uni_nw.message_default, false, ^(uni_nw_obj se) { (void)se; });
        if (done) uni_nw.nw_connection_send(s->conn, NULL, uni_nw.message_final, true, ^(uni_nw_obj se) { (void)se; });
    });
    uni_atls_receive(s);
}

/* The connection arrived at the listening socket: it is relayed to the program's socket. Only a
 * connection from this process counts. */
static void uni_atls_accept(uni_atls *s) {
    int c = uni_sock_accept(s->listener);
    if (c < 0) return;
    pid_t pid = 0;
    socklen_t n = sizeof pid;
    if (getsockopt(c, SOL_LOCAL, LOCAL_PEERPID, &pid, &n) != 0 || pid != getpid()) {
        close(c);
        return;
    }
    uni_atls_stop_listening(s);
    s->io_relay = uni_atls_channel(s, c);
    s->io_raw = uni_atls_channel(s, s->raw);
    uni_atls_pump(s, s->io_relay, s->io_raw, s->raw, &s->to_raw);
    uni_atls_pump(s, s->io_raw, s->io_relay, c, &s->to_relay);
}

/* The length of the DER element at `p` (its tag before it), and where its contents start; -1 if
 * it runs past `end`. */
static int64_t uni_der_len(const uint8_t **p, const uint8_t *end) {
    if (*p >= end) return -1;
    size_t n = *(*p)++;
    if (n & 0x80) {
        int bytes = (int)(n & 0x7f);
        if (bytes == 0 || bytes > 4 || end - *p < bytes) return -1;
        n = 0;
        while (bytes--) n = (n << 8) | *(*p)++;
    }
    return (size_t)(end - *p) < n ? -1 : (int64_t)n;
}

/* Whether a certificate (DER) names `host` in its subject alternative names, as OpenSSL's
 * `X509_check_host` and `X509_check_ip_asc` decide: an address equal to one of its addresses, or
 * a name equal to one of its names, ignoring case, where `*.` at the start of one stands for a
 * single label. */
static bool uni_atls_names_host(uni_cf der, const char *host) {
    const uint8_t *d = uni_nw.CFDataGetBytePtr(der), *end = d + uni_nw.CFDataGetLength(der);
    static const uint8_t san[] = {0x06, 0x03, 0x55, 0x1d, 0x11};
    const uint8_t *at = memmem(d, (size_t)(end - d), san, sizeof san);
    if (!at) return false;
    const uint8_t *p = at + sizeof san;
    if (p + 3 <= end && p[0] == 0x01 && p[1] == 0x01) p += 3; /* critical */
    if (p >= end || *p++ != 0x04) return false;
    int64_t n = uni_der_len(&p, end);
    if (n < 0 || p >= end || *p++ != 0x30) return false;
    n = uni_der_len(&p, end);
    if (n < 0) return false;
    const uint8_t *names_end = p + n;
    unsigned char ip[16];
    int iplen = inet_pton(AF_INET, host, ip) == 1 ? 4 : inet_pton(AF_INET6, host, ip) == 1 ? 16 : 0;
    size_t hl = strlen(host);
    while (p < names_end) {
        uint8_t tag = *p++;
        int64_t len = uni_der_len(&p, names_end);
        if (len < 0) return false;
        if (iplen && tag == 0x87 && len == iplen && memcmp(p, ip, (size_t)iplen) == 0) return true;
        if (!iplen && tag == 0x82) {
            const char *name = (const char *)p;
            if ((size_t)len == hl && strncasecmp(name, host, hl) == 0) return true;
            if (len > 2 && name[0] == '*' && name[1] == '.') {
                const char *dot = strchr(host, '.');
                if (dot && dot != host && (size_t)(len - 1) == strlen(dot) && strncasecmp(name + 1, dot, (size_t)(len - 1)) == 0) return true;
            }
        }
        p += len;
    }
    return false;
}

/* Why a certificate is not trusted: OpenSSL's words where Security's error is one OpenSSL
 * also reports, so a program reads the same on every system, else Security's own. */
static void uni_atls_untrusted(uni_atls *s, uni_cf err) {
    long code = err ? (long)uni_nw.CFErrorGetCode(err) : 0;
    const char *same = code == -67602 ? "hostname mismatch" /* errSecHostNameMismatch */
                       : code == -67818 ? "certificate has expired" /* errSecCertificateExpired */
                       : code == -67819 ? "certificate is not yet valid" /* errSecCertificateNotValidYet */
                                         : NULL;
    if (same) {
        snprintf(s->reason, sizeof s->reason, "%s", same);
        return;
    }
    uni_cf d = err ? uni_nw.CFErrorCopyDescription(err) : NULL;
    char text[400];
    uni_atls_cf_text(d, text, sizeof text);
    snprintf(s->reason, sizeof s->reason, "the certificate is not trusted: %s", text[0] ? text : "no reason given");
    if (d) uni_nw.CFRelease(d);
}

/* The certificate, checked as asked; why it is not trusted goes into `reason`. Apple's policy
 * for TLS also needs a server's certificate to meet its rules for public ones (at most 825 days,
 * for one): one signed by certificates the program gave (`ca_file`, `SSL_CERT_FILE`), as a
 * private authority's or a self-signed one usually is not, is held to what OpenSSL checks
 * instead: signed by one of them, in its dates, and for `host`. */
static bool uni_atls_trust(uni_atls *s, uni_nw_obj trust) {
    if (s->check == 0) return true;
    uni_cf t = uni_nw.sec_trust_copy_ref(trust);
    uni_cf name = s->check >= 2 ? uni_nw.CFStringCreateWithCString(NULL, s->host, UNI_CF_UTF8) : NULL;
    uni_cf policy = uni_nw.SecPolicyCreateSSL(true, name);
    uni_nw.SecTrustSetPolicies(t, policy);
    if (s->anchors) {
        uni_nw.SecTrustSetAnchorCertificates(t, s->anchors);
        uni_nw.SecTrustSetAnchorCertificatesOnly(t, s->only_anchors);
    }
    uni_cf err = NULL;
    bool ok = uni_nw.SecTrustEvaluateWithError(t, &err);
    if (!ok && s->anchors && err && uni_nw.CFErrorGetCode(err) == -67901 /* not standards compliant */) {
        uni_cf basic = uni_nw.SecPolicyCreateBasicX509();
        uni_nw.SecTrustSetPolicies(t, basic);
        uni_nw.SecTrustSetAnchorCertificatesOnly(t, true);
        uni_nw.CFRelease(err);
        err = NULL;
        ok = uni_nw.SecTrustEvaluateWithError(t, &err);
        uni_nw.CFRelease(basic);
        if (ok && s->check >= 2) {
            uni_cf chain = uni_nw.SecTrustCopyCertificateChain(t);
            uni_cf der = chain && uni_nw.CFArrayGetCount(chain) > 0 ? uni_nw.SecCertificateCopyData(uni_nw.CFArrayGetValueAtIndex(chain, 0)) : NULL;
            ok = der && uni_atls_names_host(der, s->host);
            if (der) uni_nw.CFRelease(der);
            if (chain) uni_nw.CFRelease(chain);
            if (!ok) snprintf(s->reason, sizeof s->reason, "hostname mismatch");
        }
    }
    if (!ok && !s->reason[0]) uni_atls_untrusted(s, err);
    if (err) uni_nw.CFRelease(err);
    uni_nw.CFRelease(policy);
    if (name) uni_nw.CFRelease(name);
    uni_nw.CFRelease(t);
    return ok;
}

/* The certificates in a PEM file, for `anchors`; NULL with `why` set if there are none. */
static uni_cf uni_atls_load_anchors(const char *path, const char **why) {
    FILE *f = fopen(path, "rb");
    if (!f) {
        *why = uni_errno_text(errno);
        return NULL;
    }
    uni_cf pem = uni_nw.CFDataCreateMutable(NULL, 0);
    uint8_t buf[8192];
    size_t got;
    while ((got = fread(buf, 1, sizeof buf, f)) > 0) uni_nw.CFDataAppendBytes(pem, buf, (long)got);
    fclose(f);
    uni_cf certs = uni_nw.CFArrayCreateMutable(NULL, 0, uni_nw.array_callbacks);
    const char *text = (const char *)uni_nw.CFDataGetBytePtr(pem);
    size_t len = (size_t)uni_nw.CFDataGetLength(pem);
    const char *begin = "-----BEGIN CERTIFICATE-----", *end = "-----END CERTIFICATE-----";
    size_t at = 0;
    while (at < len) {
        const char *b = memmem(text + at, len - at, begin, strlen(begin));
        if (!b) break;
        b += strlen(begin);
        const char *e = memmem(b, len - (size_t)(b - text), end, strlen(end));
        if (!e) break;
        /* Base64 by hand: the PEM body, with its line breaks skipped. */
        uni_cf der = uni_nw.CFDataCreateMutable(NULL, 0);
        uint32_t acc = 0;
        int bits = 0;
        for (const char *p = b; p < e; p++) {
            int v;
            char ch = *p;
            if (ch >= 'A' && ch <= 'Z') v = ch - 'A';
            else if (ch >= 'a' && ch <= 'z') v = ch - 'a' + 26;
            else if (ch >= '0' && ch <= '9') v = ch - '0' + 52;
            else if (ch == '+') v = 62;
            else if (ch == '/') v = 63;
            else continue;
            acc = (acc << 6) | (uint32_t)v;
            bits += 6;
            if (bits >= 8) {
                bits -= 8;
                uint8_t byte = (uint8_t)(acc >> bits);
                uni_nw.CFDataAppendBytes(der, &byte, 1);
            }
        }
        uni_cf cert = uni_nw.SecCertificateCreateWithData(NULL, der);
        uni_nw.CFRelease(der);
        if (cert) {
            uni_nw.CFArrayAppendValue(certs, cert);
            uni_nw.CFRelease(cert);
        }
        at = (size_t)(e - text) + strlen(end);
    }
    uni_nw.CFRelease(pem);
    if (uni_nw.CFArrayGetCount(certs) == 0) {
        uni_nw.CFRelease(certs);
        *why = "it holds no PEM certificate";
        return NULL;
    }
    return certs;
}

/* Starts TLS over the connected socket `fd` to `host`; the session, or NULL with `err` set. */
static uni_atls *uni_atls_start(int64_t fd, uni_str host, int64_t check, uni_str ca, uni_str alpn, uni_String *err) {
    pthread_once(&uni_nw_once, uni_nw_load_once);
    if (!uni_nw.loaded) {
        *err = uni_net_error("start TLS with", host, -1, "Network.framework could not be loaded");
        return NULL;
    }
    uni_atls *s = (uni_atls *)calloc(1, sizeof *s);
    atomic_init(&s->refs, 1);
    atomic_init(&s->state, 0);
    s->app = s->net = s->raw = s->listener = -1;
    s->check = (int)check;
    s->host = uni_cpath(host);
    if (alpn.len) {
        if (!uni_nw.sec_protocol_options_add_tls_application_protocol) {
            *err = uni_net_error("start TLS with", host, -1, "this system's Network.framework cannot offer protocols (ALPN)");
            free(s->host);
            free(s);
            return NULL;
        }
        s->alpn = uni_cpath(alpn);
    }
    pthread_rwlock_rdlock(&uni_fork_lock);
    bool piped = pipe(s->notify) == 0;
    if (piped) fcntl(s->notify[1], F_SETFD, FD_CLOEXEC);
    s->notify[0] = uni_fd_made(piped ? s->notify[0] : -1);
    if (!piped) {
        *err = uni_net_error("start TLS with", host, -1, uni_errno_text(errno));
        free(s->host);
        free(s);
        return NULL;
    }
    uni_sock_setup(s->notify[0]);
    s->q = dispatch_queue_create("uni.tls", NULL);
    const char *why = NULL;
    if (ca.len) {
        char *path = uni_cpath(ca);
        s->anchors = uni_atls_load_anchors(path, &why);
        free(path);
        if (!s->anchors) {
            *err = uni_net_error("load the trusted certificates in", ca, -1, why);
            uni_atls_unref(s);
            return NULL;
        }
        s->only_anchors = true;
    } else if (check > 0 && getenv("SSL_CERT_FILE") && getenv("SSL_CERT_FILE")[0]) {
        /* OpenSSL's variable, as the documentation of `net` promises: its certificates are
         * trusted beside the system's. A file that cannot be read adds none. */
        s->anchors = uni_atls_load_anchors(getenv("SSL_CERT_FILE"), &why);
    }
    /* The pair, and where the connection will arrive: a private folder, in TMPDIR if its name is
     * short enough for a socket's, else in /tmp. */
    int pair[2];
    const char *tmp = getenv("TMPDIR");
    char tmpl[sizeof s->dir];
    struct sockaddr_un addr = {0};
    addr.sun_family = AF_UNIX;
    bool made = false;
    for (int i = 0; i < 2 && !made; i++) {
        const char *base = i == 0 && tmp && tmp[0] ? tmp : "/tmp";
        size_t bl = strlen(base);
        while (bl > 1 && base[bl - 1] == '/') bl--;
        if (bl + strlen("/uni-tls-XXXXXX/s") + 1 > sizeof addr.sun_path) continue;
        snprintf(tmpl, sizeof tmpl, "%.*s/uni-tls-XXXXXX", (int)bl, base);
        if (mkdtemp(tmpl)) made = true;
    }
    bool paired = false;
    if (made) {
        pthread_rwlock_rdlock(&uni_fork_lock);
        paired = socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0;
        if (paired) fcntl(pair[1], F_SETFD, FD_CLOEXEC);
        uni_fd_made(paired ? pair[0] : -1);
    }
    if (!paired) {
        *err = uni_net_error("start TLS with", host, -1, made ? uni_errno_text(errno) : "no folder for the TLS relay's socket");
        if (made) rmdir(tmpl);
        uni_atls_unref(s);
        return NULL;
    }
    snprintf(s->dir, sizeof s->dir, "%s", tmpl);
    snprintf(s->path, sizeof s->path, "%s/s", tmpl);
    snprintf(addr.sun_path, sizeof addr.sun_path, "%s", s->path);
    addr.sun_len = (unsigned char)SUN_LEN(&addr);
    s->app = pair[0];
    s->net = pair[1];
    uni_sock_setup(s->app);
    s->raw = fcntl((int)fd, F_DUPFD_CLOEXEC, 0);
    s->listener = uni_sock_open(AF_UNIX, SOCK_STREAM, 0);
    if (s->raw < 0 || s->listener < 0 || bind(s->listener, (struct sockaddr *)&addr, (socklen_t)SUN_LEN(&addr)) != 0 || listen(s->listener, 4) != 0) {
        *err = uni_net_error("start TLS with", host, -1, uni_errno_text(errno));
        if (s->raw >= 0) close(s->raw);
        close(s->app);
        close(s->net);
        uni_atls_stop_listening(s);
        uni_atls_unref(s);
        return NULL;
    }
    uni_sock_setup(s->listener);
    s->accepting = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, (uintptr_t)s->listener, 0, s->q);
    int listener = s->listener;
    dispatch_source_set_event_handler(s->accepting, ^{ uni_atls_accept(s); });
    dispatch_source_set_cancel_handler(s->accepting, ^{ close(listener); });
    dispatch_resume(s->accepting);
    /* The connection: TLS 1.2 or newer, the name sent unless it is an address, and the
     * certificate checked here. */
    unsigned char ip[16];
    bool is_ip = inet_pton(AF_INET, s->host, ip) == 1 || inet_pton(AF_INET6, s->host, ip) == 1;
    uni_nw_obj params = uni_nw.nw_parameters_create_secure_tcp(^(uni_nw_obj tls) {
        uni_nw_obj sec = uni_nw.nw_tls_copy_sec_protocol_options(tls);
        uni_nw.sec_protocol_options_set_min_tls_protocol_version(sec, UNI_TLS_1_2);
        if (!is_ip) uni_nw.sec_protocol_options_set_tls_server_name(sec, s->host);
        if (s->alpn) {
            /* Each name in turn, the commas made ends of strings in a copy. */
            char *names = strdup(s->alpn);
            for (char *at = names, *comma; at; at = comma) {
                comma = strchr(at, ',');
                if (comma) *comma++ = 0;
                if (*at) uni_nw.sec_protocol_options_add_tls_application_protocol(sec, at);
            }
            free(names);
        }
        uni_nw.sec_protocol_options_set_verify_block(sec, ^(uni_nw_obj md, uni_nw_obj trust, uni_sec_verify_done complete) {
            /* The server has chosen its protocol by the time its certificate comes: in TLS 1.3
             * it is in EncryptedExtensions, and in 1.2 in ServerHello, both before it. */
            const char *got = s->alpn && uni_nw.sec_protocol_metadata_get_negotiated_protocol ? uni_nw.sec_protocol_metadata_get_negotiated_protocol(md) : NULL;
            if (got) snprintf(s->alpn_got, sizeof s->alpn_got, "%s", got);
            complete(uni_atls_trust(s, trust));
        }, s->q);
        uni_nw.nw_release(sec);
    }, uni_nw.configure_default);
    uni_nw_obj ep = uni_nw.nw_endpoint_create_address((struct sockaddr *)&addr);
    s->conn = uni_nw.nw_connection_create(ep, params);
    uni_nw.nw_release(ep);
    uni_nw.nw_release(params);
    if (!s->conn) {
        *err = uni_net_error("start TLS with", host, -1, "Network.framework could not make a connection");
        close(s->raw);
        close(s->app);
        close(s->net);
        uni_atls_stop_listening(s);
        uni_atls_unref(s);
        return NULL;
    }
    atomic_fetch_add(&s->refs, 1);
    uni_nw.nw_connection_set_queue(s->conn, s->q);
    uni_nw.nw_connection_set_state_changed_handler(s->conn, ^(int st, uni_nw_obj e) {
        if (st == UNI_NW_READY) {
            if (atomic_load(&s->state) == 0 && !s->closed) {
                uni_atls_relay_plain(s);
                uni_atls_settle(s, 1, NULL);
            }
        } else if (st == UNI_NW_WAITING || st == UNI_NW_FAILED) {
            char text[400] = "the handshake failed";
            if (e) {
                uni_cf ce = uni_nw.nw_error_copy_cf_error(e);
                if (ce) {
                    uni_cf d = uni_nw.CFErrorCopyDescription(ce);
                    uni_atls_cf_text(d, text, sizeof text);
                    if (d) uni_nw.CFRelease(d);
                    uni_nw.CFRelease(ce);
                }
            }
            uni_atls_settle(s, 2, text);
            if (st == UNI_NW_WAITING) uni_nw.nw_connection_cancel(s->conn);
        } else if (st == UNI_NW_CANCELLED) {
            uni_atls_unref(s);
        }
    });
    uni_nw.nw_connection_start(s->conn);
    return s;
}

/* The program is done with the session: its end of the pair closes, the connection is
 * cancelled, and the relay stops. The program's socket itself is its own to close. */
static void uni_atls_release(uni_atls *s) {
    if (!s) return;
    int app = s->app;
    s->app = -1;
    if (app >= 0) uni_close(app);
    dispatch_async(s->q, ^{
        s->closed = true;
        uni_atls_stop_listening(s);
        if (s->io_net) dispatch_io_close(s->io_net, DISPATCH_IO_STOP);
        else if (s->net >= 0) close(s->net);
        if (s->io_relay) dispatch_io_close(s->io_relay, DISPATCH_IO_STOP);
        if (s->io_raw) dispatch_io_close(s->io_raw, DISPATCH_IO_STOP);
        else if (s->raw >= 0) close(s->raw);
        if (s->io_net) dispatch_release(s->io_net);
        if (s->io_relay) dispatch_release(s->io_relay);
        if (s->io_raw) dispatch_release(s->io_raw);
        s->io_net = s->io_relay = s->io_raw = NULL;
        if (s->conn) uni_nw.nw_connection_cancel(s->conn);
        uni_atls_unref(s);
    });
}
#endif

/* ---------- TLS clients through Java's (`UNI_JAVA_TLS`: Android apps) ----------
 * As on Apple's systems, a session is the system's: a thread of Java's
 * (compiler/src/android/dev/uni/net/UniTls.java, which android_app.c starts) shakes hands, checks
 * the certificate and relays between the program's socket to the server and one end of a socket
 * pair, whose other end (`app`) the program reads and writes as plain text. */
#ifdef UNI_JAVA_TLS
#include <stdatomic.h>

typedef struct uni_atls {
    atomic_int refs;      /* the program's handle, and the thread */
    atomic_int state;     /* 0 shaking hands, 1 ready, 2 failed */
    int app;              /* the program's end of the pair */
    int notify[2];        /* a byte when the handshake has ended, either way: the end the program
                             waits on, its own to close, and the thread's */
    char reason[512];
    char alpn_got[256];   /* the protocol the server chose, or empty */
} uni_atls;

/* android_app.c: starts the thread that relays between `server` and `program`, which are its to
 * close, and calls `uni_atls_settle` and `uni_atls_unref` with `session`. Why it could not, or
 * NULL. `trusted` holds PEM certificates, trusted alone (`only`) or beside the system's. */
static const char *uni_android_tls(int server, int program, void *session, const char *host, int check, const uint8_t *trusted, int64_t trusted_len, bool only, const char *alpn);

#define UNI_ATLS_HANDLE(s) ((int64_t)(intptr_t)(s) | 1)
#define UNI_ATLS_OF(tls) (((tls) & 1) ? (uni_atls *)(intptr_t)((tls) & ~(int64_t)1) : NULL)

static void uni_atls_unref(uni_atls *s) {
    if (atomic_fetch_sub(&s->refs, 1) != 1) return;
    close(s->notify[1]);
    free(s);
}

/* The handshake ended, with the protocol agreed on or why it failed: the operation waiting on
 * `notify` wakes up. */
static void uni_atls_settle(uni_atls *s, int state, const char *what) {
    if (atomic_load(&s->state) != 0) return;
    if (state == 1) snprintf(s->alpn_got, sizeof s->alpn_got, "%s", what ? what : "");
    else snprintf(s->reason, sizeof s->reason, "%s", what ? what : "the handshake failed");
    atomic_store(&s->state, state);
    char b = 1;
    (void)!send(s->notify[1], &b, 1, MSG_NOSIGNAL);
}

/* Starts TLS over the connected socket `fd` to `host`; the session, or NULL with `err` set. */
static uni_atls *uni_atls_start(int64_t fd, uni_str host, int64_t check, uni_str ca, uni_str alpn, uni_String *err) {
    /* The certificates given: a file of their own (`ca_file`), or OpenSSL's variable, as the
     * documentation of `net` promises, whose certificates are trusted beside the system's, and a
     * file that cannot be read adds none. */
    uni_String pem = {0};
    const char *beside = getenv("SSL_CERT_FILE");
    if (ca.len || (check > 0 && beside && beside[0])) {
        char *path = ca.len ? uni_cpath(ca) : NULL;
        FILE *f = fopen(path ? path : beside, "rb");
        int code = errno;
        free(path);
        if (!f && ca.len) {
            *err = uni_net_error("load the trusted certificates in", ca, -1, uni_errno_text(code));
            return NULL;
        }
        uint8_t buf[8192];
        size_t got;
        while (f && (got = fread(buf, 1, sizeof buf, f)) > 0) uni_string_push(&pem, (uni_str){buf, (int64_t)got});
        if (f) fclose(f);
        if (!pem.len || !memmem(pem.ptr, (size_t)pem.len, "-----BEGIN CERTIFICATE-----", 27)) {
            uni_string_drop(&pem);
            pem = (uni_String){0};
            if (ca.len) {
                *err = uni_net_error("load the trusted certificates in", ca, -1, "it holds no PEM certificate");
                return NULL;
            }
        }
    }
    uni_atls *s = (uni_atls *)calloc(1, sizeof *s);
    atomic_init(&s->refs, 2);
    atomic_init(&s->state, 0);
    int pair[2] = {-1, -1};
    s->notify[0] = s->notify[1] = -1;
    int server = fcntl((int)fd, F_DUPFD_CLOEXEC, 0);
    const char *why = NULL;
    if (server < 0 || socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0, s->notify) != 0 || socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC | SOCK_NONBLOCK, 0, pair) != 0) why = uni_errno_text(errno);
    char *h = uni_cpath(host), *a = alpn.len ? uni_cpath(alpn) : NULL;
    if (!why) why = uni_android_tls(server, pair[1], s, h, (int)check, pem.ptr, pem.len, ca.len > 0, a);
    free(h);
    free(a);
    uni_string_drop(&pem);
    if (why) {
        *err = uni_net_error("start TLS with", host, -1, why);
        if (server >= 0) close(server);
        for (int i = 0; i < 2; i++) {
            if (pair[i] >= 0) close(pair[i]);
            if (s->notify[i] >= 0) close(s->notify[i]);
        }
        free(s);
        return NULL;
    }
    s->app = pair[0];
    return s;
}

/* The program is done with the session: its end of the pair closes, which the thread hears: what
 * the program wrote still goes out, and the thread ends. */
static void uni_atls_release(uni_atls *s) {
    if (!s) return;
    /* Both with `uni_close`, as the program's loop may have waited on them: closed from the
     * thread, the next descriptor with the same number would never wake it. */
    if (s->app >= 0) uni_close(s->app);
    uni_close(s->notify[0]);
    s->app = s->notify[0] = -1;
    uni_atls_unref(s);
}
#endif

/* ---------- operations on sockets ---------- */

/* `write` to a pipe whose reader may have gone: an error instead of `SIGPIPE`. macOS marks the
 * pipe itself (`F_SETNOSIGPIPE`); elsewhere the signal is held back and taken away again. */
static ssize_t uni_pipe_write(int fd, const void *p, size_t n) {
#if defined(F_SETNOSIGPIPE) || defined(__APPLE__)
    return write(fd, p, n);
#else
    sigset_t set, old, pending;
    sigemptyset(&set);
    sigaddset(&set, SIGPIPE);
    sigpending(&pending);
    bool was = sigismember(&pending, SIGPIPE);
    pthread_sigmask(SIG_BLOCK, &set, &old);
    ssize_t r = write(fd, p, n);
    if (r < 0 && errno == EPIPE && !was) {
        int code = errno;
        struct timespec zero = {0, 0};
        while (sigtimedwait(&set, NULL, &zero) < 0 && errno == EINTR) {}
        errno = code;
    }
    pthread_sigmask(SIG_SETMASK, &old, NULL);
    return r;
#endif
}

enum { UNI_OP_READ, UNI_OP_WRITE, UNI_OP_ACCEPT, UNI_OP_TLS_CONNECT, UNI_OP_TLS_ACCEPT, UNI_OP_CONNECT };

/* A TLS session whose handshake did not finish. */
#ifdef UNI_SYSTEM_TLS
#define uni_tls_pending_free(op) ((op)->kind == UNI_OP_TLS_CONNECT ? uni_atls_release((uni_atls *)(op)->ssl) : uni_ssl.SSL_free((op)->ssl))
#else
#define uni_tls_pending_free(op) uni_ssl.SSL_free((op)->ssl)
#endif

typedef struct uni_netop uni_netop;
struct uni_netop {
    uni_io io;
    int kind;
    void *ssl;
    int64_t max;
    uni_String data;   /* to write; owned */
    int64_t sent;
    char *host;        /* to connect to, or to check the certificate of */
    int64_t port;
    bool ok;
    int64_t ival;
    uni_String val;
    uni_String err;
    void (*finish)(uni_netop *);   /* async: makes the task's `Result` */
    bool pipe;         /* a pipe to a child process, not a socket */
    bool unchecked;    /* TLS that takes any certificate, so its check result means nothing */
    int64_t pid;       /* the child process waited for */
    struct uni_lookup *lookup;     /* connecting: the name lookup it waits for */
    struct addrinfo *addrs;        /* connecting: the addresses the name gave */
    struct addrinfo **tries;       /* connecting: the same in the order they are tried */
    int64_t try_count, try_at;     /* connecting: how many, and the one being tried */
    int64_t until;                 /* connecting: the deadline of it all, 0 for none; `io.deadline` is the address's */
    int code;          /* connecting: why the last address failed */
};

static int uni_netop_done(uni_netop *op, bool ok) {
    op->ok = ok;
    free(op->data.ptr);
    op->data = (uni_String){0};
    free(op->host);
    op->host = NULL;
    if (op->finish) op->finish(op);
    return 1;
}

static int uni_netop_fail(uni_netop *op, const char *what, const char *reason) {
    op->err = uni_net_error(what, (uni_str){0}, -1, reason);
    free(op->val.ptr);
    op->val = (uni_String){0};
    return uni_netop_done(op, false);
}

/* What TLS wants before it can go on: 1 if it set `events`, 0 if it failed. */
static int uni_ssl_wants(uni_netop *op, int r) {
    int e = uni_ssl.SSL_get_error(op->ssl, r);
    if (e == 2 /* WANT_READ */) op->io.events = POLLIN;
    else if (e == 3 /* WANT_WRITE */) op->io.events = POLLOUT;
    else return 0;
    return 1;
}

#define UNI_READ_SCRATCH 65536
UNI_GLOBAL _Thread_local uint8_t uni_read_scratch[UNI_READ_SCRATCH];

/* The `n` bytes a read got, as its value. */
static void uni_netop_took(uni_netop *op, uint8_t *from, int64_t n) {
    if (from != op->val.ptr && n > 0) {
        op->val.ptr = (uint8_t *)uni_alloc((size_t)n);
        op->val.cap = n;
        memcpy(op->val.ptr, from, (size_t)n);
    }
    op->val.len = n;
}

static int uni_netop_attempt(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    char buf[256];
    switch (op->kind) {
    case UNI_OP_READ: {
        /* A read of up to 64 KiB goes into this thread's scratch buffer, and only what arrived is
         * copied out: a connection waiting for its next request holds no buffer, and the
         * allocator is not asked for 64 KiB at a time. */
        uint8_t *buf_in;
        if (op->max <= UNI_READ_SCRATCH) {
            buf_in = uni_read_scratch;
        } else {
            if (!op->val.ptr) {
                op->val.ptr = (uint8_t *)uni_alloc((size_t)op->max);
                op->val.cap = op->max;
            }
            buf_in = op->val.ptr;
        }
        int max = op->max > (1 << 30) ? (1 << 30) : (int)op->max;
        if (op->ssl) {
            uni_ssl.ERR_clear_error();
            int n = UNI_SSL_GUARDED(uni_ssl.SSL_read(op->ssl, buf_in, max));
            if (n > 0) {
                uni_netop_took(op, buf_in, n);
                return uni_netop_done(op, true);
            }
            if (uni_ssl_wants(op, n)) return 0;
            int e = uni_ssl.SSL_get_error(op->ssl, n);
            if (e == 6 /* ZERO_RETURN */ || (e == 5 /* SYSCALL */ && errno == 0)) return uni_netop_done(op, true);
            return uni_netop_fail(op, "read from the connection", e == 5 ? uni_errno_text(errno) : uni_ssl_reason(NULL, buf, sizeof buf));
        }
        ssize_t n = op->pipe ? read(op->io.fd, buf_in, (size_t)max) : recv(op->io.fd, buf_in, (size_t)max, 0);
        if (n < 0 && errno == ENOTSOCK) {
            op->pipe = true;
            n = read(op->io.fd, buf_in, (size_t)max);
        }
        if (n >= 0) {
            uni_netop_took(op, buf_in, n);
            return uni_netop_done(op, true);
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            op->io.events = POLLIN;
            return 0;
        }
        return uni_netop_fail(op, op->pipe ? "read from the process" : "read from the connection", uni_errno_text(errno));
    }
    case UNI_OP_WRITE:
        while (op->sent < op->data.len) {
            int64_t left = op->data.len - op->sent;
            int chunk = left > (1 << 30) ? (1 << 30) : (int)left;
            if (op->ssl) {
                uni_ssl.ERR_clear_error();
                int n = UNI_SSL_GUARDED(uni_ssl.SSL_write(op->ssl, op->data.ptr + op->sent, chunk));
                if (n > 0) {
                    op->sent += n;
                    continue;
                }
                if (uni_ssl_wants(op, n)) return 0;
                return uni_netop_fail(op, "write to the connection", uni_ssl_reason(NULL, buf, sizeof buf));
            }
            ssize_t n = op->pipe ? uni_pipe_write(op->io.fd, op->data.ptr + op->sent, (size_t)chunk) : send(op->io.fd, op->data.ptr + op->sent, (size_t)chunk, MSG_NOSIGNAL);
            if (n < 0 && errno == ENOTSOCK) {
                op->pipe = true;
                n = uni_pipe_write(op->io.fd, op->data.ptr + op->sent, (size_t)chunk);
            }
            if (n >= 0) {
                op->sent += n;
                continue;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
                op->io.events = POLLOUT;
                return 0;
            }
            return uni_netop_fail(op, op->pipe ? "write to the process" : "write to the connection", uni_errno_text(errno));
        }
        return uni_netop_done(op, true);
    case UNI_OP_ACCEPT: {
        int c = uni_sock_accept(op->io.fd);
        if (c >= 0) {
            uni_sock_setup(c);
            int one = 1;
            setsockopt(c, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
            uni_sock_keepalive(c);
            op->ival = c;
            return uni_netop_done(op, true);
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR || errno == ECONNABORTED) {
            op->io.events = POLLIN;
            return 0;
        }
        return uni_netop_fail(op, "accept a connection", uni_errno_text(errno));
    }
    case UNI_OP_TLS_CONNECT:
    case UNI_OP_TLS_ACCEPT: {
#ifdef UNI_SYSTEM_TLS
        if (op->kind == UNI_OP_TLS_CONNECT) {
        /* The system shakes hands on a queue or a thread of its own, and writes to `notify`
         * when done. */
        uni_atls *s = (uni_atls *)op->ssl;
        int state = atomic_load(&s->state);
        if (state == 0) {
            op->io.events = POLLIN;
            return 0;
        }
        if (state == 1) {
            op->ival = UNI_ATLS_HANDLE(s);
            op->ssl = NULL;
            return uni_netop_done(op, true);
        }
        uni_String host = {0};
        if (op->host) uni_string_push(&host, (uni_str){(const uint8_t *)op->host, (int64_t)strlen(op->host)});
        op->err = uni_net_error("start TLS with", op->host ? uni_as_str(host) : (uni_str){0}, -1, s->reason);
        uni_string_drop(&host);
        uni_atls_release(s);
        op->ssl = NULL;
        return uni_netop_done(op, false);
        }
#endif
        uni_ssl.ERR_clear_error();
        int r = UNI_SSL_GUARDED(op->kind == UNI_OP_TLS_CONNECT ? uni_ssl.SSL_connect(op->ssl) : uni_ssl.SSL_accept(op->ssl));
        if (r == 1) {
            op->ival = (int64_t)(intptr_t)op->ssl;
            op->ssl = NULL;
            return uni_netop_done(op, true);
        }
        if (uni_ssl_wants(op, r)) return 0;
        const char *why = uni_ssl_reason(op->unchecked ? NULL : op->ssl, buf, sizeof buf);
        uni_String host = {0};
        if (op->host) uni_string_push(&host, (uni_str){(const uint8_t *)op->host, (int64_t)strlen(op->host)});
        op->err = uni_net_error(op->kind == UNI_OP_TLS_CONNECT ? "start TLS with" : "start TLS", op->host ? uni_as_str(host) : (uni_str){0}, -1, why);
        uni_string_drop(&host);
        uni_ssl.SSL_free(op->ssl);
        op->ssl = NULL;
        return uni_netop_done(op, false);
    }
    }
    return 1;
}

/* A cancelled operation frees what it holds. */
static void uni_netop_cleanup(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    free(op->data.ptr);
    free(op->val.ptr);
    free(op->host);
    op->data = op->val = (uni_String){0};
    op->host = NULL;
    if (op->ssl && (op->kind == UNI_OP_TLS_CONNECT || op->kind == UNI_OP_TLS_ACCEPT)) uni_tls_pending_free(op);
    op->ssl = NULL;
}

static const char *uni_netop_what(int kind) {
    switch (kind) {
    case UNI_OP_READ: return "read from the connection";
    case UNI_OP_WRITE: return "write to the connection";
    case UNI_OP_ACCEPT: return "accept a connection";
    default: return "start TLS";
    }
}

/* The deadline passed: the operation fails with `timed out`. */
static void uni_netop_expire(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    if (op->ssl && (op->kind == UNI_OP_TLS_CONNECT || op->kind == UNI_OP_TLS_ACCEPT)) {
        uni_tls_pending_free(op);
        op->ssl = NULL;
    }
    uni_netop_fail(op, op->pipe ? (op->kind == UNI_OP_READ ? "read from the process" : "write to the process") : uni_netop_what(op->kind), "timed out");
}

/* Its descriptor was closed while it waited (`uni_sys_close`): the operation fails. */
static void uni_netop_closed(uni_io *io, const char *why) {
    uni_netop *op = (uni_netop *)io;
    if (op->ssl && (op->kind == UNI_OP_TLS_CONNECT || op->kind == UNI_OP_TLS_ACCEPT)) {
        uni_tls_pending_free(op);
        op->ssl = NULL;
    }
    uni_netop_fail(op, op->pipe ? (op->kind == UNI_OP_READ ? "read from the process" : "write to the process") : uni_netop_what(op->kind), why);
}

/* `timeout_ms` of 0 or less means no limit. */
static void uni_netop_init(uni_netop *op, int kind, int64_t fd, int64_t tls, int64_t timeout_ms) {
    if (kind == UNI_OP_CONNECT) uni_skip_refuse("open a socket");
    op->kind = kind;
    op->io.fd = (int)fd;
    op->io.attempt = uni_netop_attempt;
    op->io.cleanup = uni_netop_cleanup;
    op->io.expire = uni_netop_expire;
    op->io.fail = uni_netop_closed;
    op->io.deadline = timeout_ms > 0 ? uni_deadline_after(uni_now_ms(), timeout_ms) : 0;
#ifdef UNI_SYSTEM_TLS
    /* A session of the system's has its plain text on a socket of its own, which `fd` already is
     * (`uni_sys_tls_fd`). */
    if (UNI_ATLS_OF(tls)) tls = 0;
#endif
    op->ssl = (void *)(intptr_t)tls;
}

static void uni_netop_read(uni_netop *op, int64_t fd, int64_t tls, int64_t max, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_READ, fd, tls, timeout_ms);
    op->max = max > 0 ? max : 65536;
}

/* Writes from async code take turns on their descriptor (`uni_io_start`): a second write starts
 * only when the one before it has sent everything, so messages from two tasks never mix, and a
 * TLS write is always retried, as OpenSSL requires, before another begins. */
static void uni_netop_write(uni_netop *op, int64_t fd, int64_t tls, uni_str data, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_WRITE, fd, tls, timeout_ms);
    op->io.takes_turns = true;
    op->io.events = POLLOUT;
    uni_string_push(&op->data, data);
}

static void uni_netop_accept(uni_netop *op, int64_t fd, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_ACCEPT, fd, 0, timeout_ms);
}

#ifdef UNI_SYSTEM_TLS
/* A handshake through Network.framework (`uni_atls_start`), waited for on its `notify` pipe. */
static bool uni_netop_tls_start(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms, int64_t check, uni_str ca, uni_str alpn) {
    uni_netop_init(op, UNI_OP_TLS_CONNECT, fd, 0, timeout_ms);
    op->host = uni_cpath(host);
    uni_atls *s = uni_atls_start(fd, host, check, ca, alpn, &op->err);
    if (!s) return false;
    op->ssl = s;
    op->io.fd = s->notify[0];
    op->io.events = POLLIN;
    op->unchecked = check == 0;
    return true;
}

static bool uni_netop_tls_connect(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms) {
    return uni_netop_tls_start(op, fd, host, timeout_ms, 2, (uni_str){0}, (uni_str){0});
}

static bool uni_netop_tls_connect_checked(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms, int64_t check, uni_str ca, uni_str alpn) {
    return uni_netop_tls_start(op, fd, host, timeout_ms, check, ca, alpn);
}

static bool uni_netop_tls_connect_unverified(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms) {
    return uni_netop_tls_start(op, fd, host, timeout_ms, 0, (uni_str){0}, (uni_str){0});
}
#else
/* The TLS client side of a connection, checking the certificate is for `host`. */
static bool uni_netop_tls_connect(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_TLS_CONNECT, fd, 0, timeout_ms);
    op->host = uni_cpath(host);
    if (!uni_ssl_ready(&op->err)) return false;
    op->ssl = uni_ssl.SSL_new(uni_ssl.client_ctx);
    uni_ssl.SSL_set_fd(op->ssl, (int)fd);
    unsigned char addr[16];
    if (inet_pton(AF_INET, op->host, addr) == 1 || inet_pton(AF_INET6, op->host, addr) == 1) {
        uni_ssl.X509_VERIFY_PARAM_set1_ip_asc(uni_ssl.SSL_get0_param(op->ssl), op->host);
    } else {
        uni_ssl.SSL_ctrl(op->ssl, 55 /* SSL_CTRL_SET_TLSEXT_HOSTNAME */, 0, op->host);
        uni_ssl.SSL_set1_host(op->ssl, op->host);
    }
    return true;
}

/* The TLS client side with a chosen check of the server, as databases offer: `check` 0 takes
 * any certificate, 1 needs one signed by a trusted certificate, 2 also needs it to be for
 * `host`. `ca` names a PEM file of trusted certificates; empty, the system's are used. */
static bool uni_netop_tls_connect_check(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms, int64_t check, uni_str ca) {
    if (check >= 2 && ca.len == 0) return uni_netop_tls_connect(op, fd, host, timeout_ms);
    uni_netop_init(op, UNI_OP_TLS_CONNECT, fd, 0, timeout_ms);
    op->host = uni_cpath(host);
    if (!uni_ssl_ready(&op->err)) return false;
    void *ctx = uni_ssl.SSL_CTX_new(uni_ssl.TLS_client_method());
    if (!ctx || !uni_ssl_min_version(ctx)) {
        if (ctx) uni_ssl.SSL_CTX_free(ctx);
        op->err = uni_net_error("start TLS with", host, -1, "OpenSSL could not make a context");
        return false;
    }
    if (uni_ssl.SSL_CTX_set_options) uni_ssl.SSL_CTX_set_options(ctx, 1u << 7 /* SSL_OP_IGNORE_UNEXPECTED_EOF */);
    if (check > 0) {
        char buf[256];
        bool loaded;
        uni_ssl.ERR_clear_error();
        if (ca.len) {
            char *path = uni_cpath(ca);
            loaded = uni_ssl.SSL_CTX_load_verify_locations && uni_ssl.SSL_CTX_load_verify_locations(ctx, path, NULL) == 1;
            free(path);
        } else {
            loaded = uni_ssl.SSL_CTX_set_default_verify_paths(ctx) == 1;
        }
        if (!loaded) {
            const char *what = ca.len ? "load the trusted certificates in" : "load the system's trusted certificates";
            op->err = uni_net_error(what, ca.len ? ca : (uni_str){0}, -1, uni_ssl_reason(NULL, buf, sizeof buf));
            uni_ssl.SSL_CTX_free(ctx);
            return false;
        }
    }
    uni_ssl.SSL_CTX_set_verify(ctx, check > 0 ? 1 /* SSL_VERIFY_PEER */ : 0 /* SSL_VERIFY_NONE */, NULL);
    op->ssl = uni_ssl.SSL_new(ctx);
    uni_ssl.SSL_CTX_free(ctx); /* the session holds its own reference */
    uni_ssl.SSL_set_fd(op->ssl, (int)fd);
    op->unchecked = check == 0;
    unsigned char addr[16];
    bool ip = inet_pton(AF_INET, op->host, addr) == 1 || inet_pton(AF_INET6, op->host, addr) == 1;
    if (!ip) uni_ssl.SSL_ctrl(op->ssl, 55 /* SSL_CTRL_SET_TLSEXT_HOSTNAME */, 0, op->host);
    if (check >= 2) {
        if (ip) uni_ssl.X509_VERIFY_PARAM_set1_ip_asc(uni_ssl.SSL_get0_param(op->ssl), op->host);
        else uni_ssl.SSL_set1_host(op->ssl, op->host);
    }
    return true;
}

/* `uni_netop_tls_connect_check`, offering the protocols `alpn` (`uni_alpn_wire`), if any. */
static bool uni_netop_tls_connect_checked(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms, int64_t check, uni_str ca, uni_str alpn) {
    if (!uni_netop_tls_connect_check(op, fd, host, timeout_ms, check, ca)) return false;
    if (!alpn.len) return true;
    unsigned char wire[256];
    int n = uni_alpn_wire(alpn, wire, (int)sizeof wire);
    const char *why = n < 0 ? "each name must have 1 to 255 bytes, and all of them together fewer than 256"
                      : !uni_ssl.SSL_set_alpn_protos ? "the OpenSSL found cannot offer protocols (ALPN)"
                      : uni_ssl.SSL_set_alpn_protos(op->ssl, wire, (unsigned)n) != 0 ? "OpenSSL could not offer them" : NULL;
    if (!why) return true;
    op->err = uni_net_error("offer the protocols", alpn, -1, why);
    uni_ssl.SSL_free(op->ssl);
    op->ssl = NULL;
    return false;
}

/* The client side without checking the certificate: the connection is encrypted, but the server
 * is not proved to be who it says, as for PostgreSQL's `sslmode=require`. */
static bool uni_netop_tls_connect_unverified(uni_netop *op, int64_t fd, uni_str host, int64_t timeout_ms) {
    if (!uni_netop_tls_connect(op, fd, host, timeout_ms)) return false;
    uni_ssl.SSL_set_verify(op->ssl, 0 /* SSL_VERIFY_NONE */, NULL);
    return true;
}

#endif

static bool uni_netop_tls_accept(uni_netop *op, int64_t ctx, int64_t fd, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_TLS_ACCEPT, fd, 0, timeout_ms);
    if (!uni_ssl_ready(&op->err)) return false;
    op->ssl = uni_ssl.SSL_new((void *)(intptr_t)ctx);
    uni_ssl.SSL_set_fd(op->ssl, (int)fd);
    return true;
}

/* Runs an operation on this thread, waiting as needed. */
static bool uni_netop_run(uni_netop *op, int64_t *ival, uni_String *val, uni_String *err) {
    uni_io_block(&op->io);
    if (!op->ok) {
        *err = op->err;
        return false;
    }
    if (ival) *ival = op->ival;
    if (val) *val = op->val;
    return true;
}

static bool uni_sys_read(int64_t fd, int64_t tls, int64_t max, int64_t timeout_ms, uni_String *out, uni_String *err) {
    uni_netop op = {0};
    uni_netop_read(&op, fd, tls, max, timeout_ms);
    return uni_netop_run(&op, NULL, out, err);
}

static bool uni_sys_write(int64_t fd, int64_t tls, uni_str data, int64_t timeout_ms, uni_String *err) {
    uni_netop op = {0};
    uni_netop_write(&op, fd, tls, data, timeout_ms);
    return uni_netop_run(&op, NULL, NULL, err);
}

static bool uni_sys_tcp_accept(int64_t fd, int64_t timeout_ms, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    uni_netop_accept(&op, fd, timeout_ms);
    return uni_netop_run(&op, out, NULL, err);
}

static bool uni_sys_tls_connect(int64_t fd, uni_str host, int64_t timeout_ms, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    if (!uni_netop_tls_connect(&op, fd, host, timeout_ms)) {
        free(op.host);
        *err = op.err;
        return false;
    }
    return uni_netop_run(&op, out, NULL, err);
}

static bool uni_sys_tls_connect_checked(int64_t fd, uni_str host, int64_t timeout_ms, int64_t check, uni_str ca, uni_str alpn, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    if (!uni_netop_tls_connect_checked(&op, fd, host, timeout_ms, check, ca, alpn)) {
        free(op.host);
        *err = op.err;
        return false;
    }
    return uni_netop_run(&op, out, NULL, err);
}

static bool uni_sys_tls_connect_unverified(int64_t fd, uni_str host, int64_t timeout_ms, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    if (!uni_netop_tls_connect_unverified(&op, fd, host, timeout_ms)) {
        free(op.host);
        *err = op.err;
        return false;
    }
    return uni_netop_run(&op, out, NULL, err);
}

static bool uni_sys_tls_accept(int64_t ctx, int64_t fd, int64_t timeout_ms, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    if (!uni_netop_tls_accept(&op, ctx, fd, timeout_ms)) {
        *err = op.err;
        return false;
    }
    return uni_netop_run(&op, out, NULL, err);
}

/* Why a name was not found, in words, as `uni_errno_text`: `gai_strerror`'s differ too. A name
 * without an address is an error of its own on some systems only, so it has the same words. */
static const char *uni_lookup_text(int rc) {
    switch (rc) {
    case EAI_AGAIN: return "Temporary failure in name resolution";
    case EAI_FAIL: return "Non-recoverable failure in name resolution";
    case EAI_FAMILY: return "Address family not supported";
    case EAI_MEMORY: return "Cannot allocate memory";
    case EAI_NONAME: return "Name or service not known";
    case EAI_SERVICE: return "Service not supported for this kind of socket";
#if defined(EAI_NODATA) && EAI_NODATA != EAI_NONAME
    case EAI_NODATA: return "Name or service not known";
#endif
    case EAI_SYSTEM: return "System error";
    default: return gai_strerror(rc);
    }
}

/* Resolves `host`, binds and listens on the first of its addresses that can; the socket does not
 * block. */
static bool uni_sys_tcp_listen(uni_str host, int64_t port, int64_t *out, uni_String *err) {
    if (port < 0 || port > 65535) {
        *err = uni_net_error("listen on", host, port, "the port must be from 0 to 65535");
        return false;
    }
    char *h = uni_cpath(host);
    char p[16];
    snprintf(p, sizeof p, "%lld", (long long)port);
    uni_skip_refuse("open a socket");
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_PASSIVE;
    int rc = getaddrinfo(host.len ? h : NULL, p, &hints, &res);
    free(h);
    if (rc != 0) {
        *err = uni_net_error("listen on", host, port, uni_lookup_text(rc));
        return false;
    }
    int fd = -1, code = 0;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = uni_sock_open(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) {
            /* A family this system lacks (IPv6 turned off) does not hide why an address of
             * another family failed, such as a port in use. */
            if (!code || errno != EAFNOSUPPORT) code = errno;
            continue;
        }
        uni_sock_setup(fd);
        int one = 1;
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
        if (bind(fd, a->ai_addr, a->ai_addrlen) == 0 && listen(fd, SOMAXCONN > 4096 ? SOMAXCONN : 4096) == 0) break;
        code = errno;
        uni_close(fd);
        fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        *err = uni_net_error("listen on", host, port, uni_errno_text(code ? code : EADDRNOTAVAIL));
        return false;
    }
    *out = fd;
    return true;
}

/* ---------- connecting ---------- */

/* A name lookup. `getaddrinfo` may wait for seconds on a DNS server that does not answer, and
 * cannot be stopped, so it runs on a thread of the lookup pool: threads of their own, started as
 * lookups wait for one, at most `UNI_LOOKUP_THREADS` of them, which never hold up `spawn` (nor
 * it them). The connection waits for the read end of a pipe, whose write end the thread closes
 * once the answer is in. A lookup its connection gave up on before it started is
 * skipped. */
typedef struct uni_lookup uni_lookup;
struct uni_lookup {
    int refs;            /* the connection and the pool; atomic */
    bool done;           /* atomic: `rc` and `res` are set */
    bool abandoned;      /* atomic: the connection gave up */
    char *host;          /* NULL: this computer */
    char port[16];
    int rc;
    struct addrinfo *res;
    int wfd;
    uni_lookup *next;
};

#define UNI_LOOKUP_THREADS 16
#if defined(__linux__)
/* Declared by <unistd.h> only with _GNU_SOURCE. */
extern int pipe2(int fds[2], int flags);
#endif
static uni_task *uni_netop_start(uni_netop *op, bool started);
UNI_GLOBAL pthread_mutex_t uni_lookup_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);
UNI_GLOBAL pthread_cond_t uni_lookup_cv UNI_INIT(PTHREAD_COND_INITIALIZER);
UNI_GLOBAL uni_lookup *uni_lookup_head, *uni_lookup_tail;
UNI_GLOBAL int uni_lookup_threads, uni_lookup_idle, uni_lookup_queued;

static void uni_lookup_release(uni_lookup *l) {
    if (__atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL) == 0) {
        if (l->res) freeaddrinfo(l->res);
        free(l->host);
        free(l);
    }
}

static void *uni_lookup_main(void *arg) {
    (void)arg;
    pthread_mutex_lock(&uni_lookup_mu);
    for (;;) {
        while (!uni_lookup_head) {
            uni_lookup_idle++;
            pthread_cond_wait(&uni_lookup_cv, &uni_lookup_mu);
            uni_lookup_idle--;
        }
        uni_lookup *l = uni_lookup_head;
        uni_lookup_head = l->next;
        if (!uni_lookup_head) uni_lookup_tail = NULL;
        uni_lookup_queued--;
        pthread_mutex_unlock(&uni_lookup_mu);
        if (!__atomic_load_n(&l->abandoned, __ATOMIC_ACQUIRE)) {
            struct addrinfo hints = {0};
            hints.ai_family = AF_UNSPEC;
            hints.ai_socktype = SOCK_STREAM;
            l->rc = getaddrinfo(l->host, l->port, &hints, &l->res);
        }
        __atomic_store_n(&l->done, true, __ATOMIC_RELEASE);
        close(l->wfd);
        uni_lookup_release(l);
        pthread_mutex_lock(&uni_lookup_mu);
    }
    return NULL;
}

/* Queues a lookup of `host` (NULL: this computer); the read end of its pipe, or -1. */
static int uni_lookup_start(uni_netop *op, char *host, const char *port) {
    int p[2];
#if defined(__linux__)
    if (pipe2(p, O_CLOEXEC | O_NONBLOCK) != 0) return -1;
#else
    pthread_rwlock_rdlock(&uni_fork_lock);
    bool made = pipe(p) == 0;
    if (made) fcntl(p[1], F_SETFD, FD_CLOEXEC);
    uni_fd_made(made ? p[0] : -1);
    if (!made) return -1;
    for (int i = 0; i < 2; i++) fcntl(p[i], F_SETFL, fcntl(p[i], F_GETFL) | O_NONBLOCK);
#endif
    uni_lookup *l = (uni_lookup *)uni_alloc_zeroed(1, sizeof *l);
    l->refs = 2;
    l->host = host;
    snprintf(l->port, sizeof l->port, "%s", port);
    l->wfd = p[1];
    pthread_mutex_lock(&uni_lookup_mu);
    if (uni_lookup_tail) uni_lookup_tail->next = l;
    else uni_lookup_head = l;
    uni_lookup_tail = l;
    uni_lookup_queued++;
    if (uni_lookup_queued > uni_lookup_idle && uni_lookup_threads < UNI_LOOKUP_THREADS) {
        if (uni_thread_start(uni_lookup_main, NULL, UNI_THREAD_STACK)) uni_lookup_threads++;
    }
    bool none = uni_lookup_threads == 0;
    if (none) {
        uni_lookup_head = uni_lookup_tail = NULL;
        uni_lookup_queued--;
    }
    pthread_cond_signal(&uni_lookup_cv);
    pthread_mutex_unlock(&uni_lookup_mu);
    if (none) {
        close(p[0]);
        close(p[1]);
        l->host = NULL;
        free(l);
        free(host);
        return -1;
    }
    op->lookup = l;
    return p[0];
}

/* What a connection holds while it goes on: its lookup, the socket being tried, its addresses. */
static void uni_connect_free(uni_netop *op) {
    if (op->lookup) {
        __atomic_store_n(&op->lookup->abandoned, true, __ATOMIC_RELEASE);
        uni_lookup_release(op->lookup);
        op->lookup = NULL;
    }
    if (op->io.fd >= 0) uni_close(op->io.fd);
    op->io.fd = -1;
    if (op->addrs) freeaddrinfo(op->addrs);
    op->addrs = NULL;
    free(op->tries);
    op->tries = NULL;
    op->try_count = 0;
}

/* The addresses in the order they are tried: as the system sorted them, but with the ones of the
 * first one's family and the others in turns (RFC 8305 section 4), so that a network whose IPv6
 * leads nowhere costs one address's share of the time, not that of every IPv6 address first. */
static void uni_connect_order(uni_netop *op) {
    int64_t n = 0;
    for (struct addrinfo *a = op->addrs; a; a = a->ai_next) n++;
    op->tries = (struct addrinfo **)uni_alloc(sizeof *op->tries * (size_t)(n ? n : 1));
    struct addrinfo *at[2] = {op->addrs, op->addrs};
    while (op->try_count < n) {
        for (int other = 0; other < 2; other++) {
            while (at[other] && (at[other]->ai_family != op->addrs->ai_family) != other) at[other] = at[other]->ai_next;
            if (!at[other]) continue;
            op->tries[op->try_count++] = at[other];
            at[other] = at[other]->ai_next;
        }
    }
}

/* The least time an address gets while there are others to try, in milliseconds. */
#define UNI_CONNECT_SHARE_MS 500

/* The deadline of the address tried next: its share of the time left, so that one that never
 * answers leaves time for the others. The last may take all of it. */
static void uni_connect_share(uni_netop *op) {
    if (!op->until) return;
    int64_t now = uni_now_ms(), n = op->try_count - op->try_at;
    int64_t share = (op->until - now) / n;
    if (share < UNI_CONNECT_SHARE_MS) share = UNI_CONNECT_SHARE_MS;
    int64_t deadline = n > 1 && now + share < op->until ? now + share : op->until;
    uni_io_set_deadline(&op->io, deadline);
}

/* The address being tried has had its share: the next one is, unless this was the last or the
 * time for all of them is over. */
static bool uni_connect_late(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    if (op->lookup || op->try_at + 1 >= op->try_count || uni_now_ms() >= op->until) return false;
    op->code = ETIMEDOUT;
    int old = io->fd;
    uni_io_set_fd(io, -1);
    uni_close(old);
    op->try_at++;
    return true;
}

static int uni_connect_fail(uni_netop *op, const char *reason) {
    uni_str host = {(const uint8_t *)op->host, (int64_t)strlen(op->host)};
    op->err = uni_net_error("connect to", host, op->port, reason);
    uni_connect_free(op);
    return uni_netop_done(op, false);
}

static int uni_connect_done(uni_netop *op, int fd) {
    int one = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
    uni_sock_keepalive(fd);
    op->ival = fd;
    /* The socket is the result's now; the operation forgets it. */
    if (op->io.fd == fd) op->io.fd = -1;
    uni_connect_free(op);
    return uni_netop_done(op, true);
}

/* Connecting: waits for the name lookup, then tries each address in turn with a connect that does
 * not block, watching the socket until it is connected, fails or has had its share of the time. */
static int uni_connect_attempt(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    if (op->lookup) {
        uni_lookup *l = op->lookup;
        if (!__atomic_load_n(&l->done, __ATOMIC_ACQUIRE)) {
            io->events = POLLIN;
            return 0;
        }
        int rc = l->rc;
        op->addrs = l->res;
        l->res = NULL;
        uni_lookup_release(l);
        op->lookup = NULL;
        int rfd = io->fd;
        uni_io_set_fd(io, -1);
        uni_close(rfd);
        if (rc != 0) return uni_connect_fail(op, uni_lookup_text(rc));
        uni_connect_order(op);
    } else if (io->fd >= 0) {
        /* The socket can be written to, or has failed: whether it connected. */
        struct pollfd p = {io->fd, POLLOUT, 0};
        if (poll(&p, 1, 0) <= 0) {
            io->events = POLLOUT;
            return 0;
        }
        int code = 0;
        socklen_t n = sizeof code;
        if (getsockopt(io->fd, SOL_SOCKET, SO_ERROR, &code, &n) != 0) code = errno;
        if (code == 0) return uni_connect_done(op, io->fd);
        op->code = code;
        int old = io->fd;
        uni_io_set_fd(io, -1);
        uni_close(old);
        op->try_at++;
    }
    for (; op->try_at < op->try_count; op->try_at++) {
        struct addrinfo *a = op->tries[op->try_at];
        int fd = uni_sock_open(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) {
            /* A family this system lacks (IPv6 turned off) does not hide why an address of
             * another family failed. */
            if (!op->code || errno != EAFNOSUPPORT) op->code = errno;
            continue;
        }
        uni_sock_setup(fd);
        if (connect(fd, a->ai_addr, a->ai_addrlen) == 0) return uni_connect_done(op, fd);
        if (errno == EINPROGRESS || errno == EINTR) {
            io->events = POLLOUT;
            uni_connect_share(op);
            uni_io_set_fd(io, fd);
            return 0;
        }
        op->code = errno;
        uni_close(fd);
    }
    return uni_connect_fail(op, uni_errno_text(op->code ? op->code : ECONNREFUSED));
}

static void uni_connect_expire(uni_io *io) {
    uni_connect_fail((uni_netop *)io, "timed out");
}

static void uni_connect_cleanup(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    uni_connect_free(op);
    uni_netop_cleanup(io);
}

/* A connection nobody took, because the task waiting for it was cancelled or dropped once it
 * had connected, is closed. */
static void uni_connect_taken(uni_task *t) {
    ((uni_netop *)t)->ival = -1;
}

static void uni_connect_release(uni_task *t) {
    uni_netop *op = (uni_netop *)t;
    if (op->ok && op->ival >= 0) uni_close((int)op->ival);
}

/* An address is used as it is; a name is looked up on a lookup thread. One deadline covers the
 * lookup and every address tried, and cancelling stops it all at once. False when it could not
 * start: `op->err` says why. */
static bool uni_netop_connect(uni_netop *op, uni_str host, int64_t port, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_CONNECT, -1, 0, timeout_ms);
    op->io.slot = op->io.dl_at = op->io.watched_fd = -1;
    op->io.attempt = uni_connect_attempt;
    op->io.expire = uni_connect_expire;
    op->io.late = uni_connect_late;
    op->io.cleanup = uni_connect_cleanup;
    op->io.fail = NULL;
    op->until = op->io.deadline;
    op->host = uni_cpath(host);
    op->port = port;
    if (port < 0 || port > 65535) {
        op->err = uni_net_error("connect to", host, port, "the port must be from 0 to 65535");
        return false;
    }
    char p[16];
    snprintf(p, sizeof p, "%lld", (long long)port);
    struct addrinfo hints = {0};
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_NUMERICHOST;
    int rc = getaddrinfo(host.len ? op->host : NULL, p, &hints, &op->addrs);
    if (rc == 0) {
        uni_connect_order(op);
    } else {
        op->addrs = NULL;
        int fd = uni_lookup_start(op, host.len ? uni_cpath(host) : NULL, p);
        if (fd < 0) {
            op->err = uni_net_error("connect to", host, port, "cannot start a name lookup");
            return false;
        }
        op->io.fd = fd;
    }
    return true;
}

/* Starts an operation from async code, or finishes it at once when it could not start. */
static uni_task *uni_netop_start(uni_netop *op, bool started) {
    if (!started) {
        op->io.slot = -1;
        uni_netop_done(op, false);
        uni_task_finish(&op->io.hdr);
        return &op->io.hdr;
    }
    return uni_io_start(&op->io);
}

/* `sys.connect_async`. */
static uni_task *uni_netop_connect_async(uni_netop *op, uni_str host, int64_t port, int64_t timeout_ms) {
    uni_loop_only("a connection");
    op->io.hdr.on_take = uni_connect_taken;
    op->io.hdr.on_release = uni_connect_release;
    return uni_netop_start(op, uni_netop_connect(op, host, port, timeout_ms));
}

static bool uni_sys_tcp_connect(uni_str host, int64_t port, int64_t timeout_ms, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    if (!uni_netop_connect(&op, host, port, timeout_ms)) {
        free(op.host);
        *err = op.err;
        return false;
    }
    return uni_netop_run(&op, out, NULL, err);
}

static int64_t uni_sys_local_port(int64_t fd) {
    struct sockaddr_storage a;
    socklen_t n = sizeof a;
    if (getsockname((int)fd, (struct sockaddr *)&a, &n) != 0) return -1;
    if (a.ss_family == AF_INET) return ntohs(((struct sockaddr_in *)&a)->sin_port);
    if (a.ss_family == AF_INET6) return ntohs(((struct sockaddr_in6 *)&a)->sin6_port);
    return -1;
}

/* Frees a socket, or the TLS session on one (`fd` -1). Operations still waiting on it in the
 * event loop, which hold its number and not the socket, fail first: a read whose connection was
 * dropped finishes with an error instead of waiting for ever, or on another socket given the
 * same number. */
static void uni_sys_close(int64_t fd, int64_t tls) {
#ifdef UNI_SYSTEM_TLS
    if (UNI_ATLS_OF(tls)) {
        uni_atls *s = UNI_ATLS_OF(tls);
        uni_io_fail_fd(fd >= 0 ? (int)fd : s->app, "the connection was closed");
        uni_atls_release(s);
        if (fd >= 0) uni_close((int)fd);
        return;
    }
#endif
    int on = fd >= 0 ? (int)fd : tls && uni_ssl.SSL_get_fd ? uni_ssl.SSL_get_fd((void *)(intptr_t)tls) : -1;
    uni_io_fail_fd(on, "the connection was closed");
    if (tls) {
        UNI_SSL_GUARDED(uni_ssl.SSL_shutdown((void *)(intptr_t)tls));
        uni_ssl.SSL_free((void *)(intptr_t)tls);
    }
    if (fd >= 0) uni_close((int)fd);
}

/* Ends a connection for every handle to it: a waiting read wakes up, and the other side sees
 * the end. The descriptor stays open, so it cannot be reused while something still holds it;
 * `uni_sys_close` frees it. */
static void uni_sys_shutdown(int64_t fd, int64_t tls) {
#ifdef UNI_SYSTEM_TLS
    /* The end of the session's own socket ends the connection too (`uni_atls_relay_plain`). */
    if (UNI_ATLS_OF(tls)) tls = 0;
#endif
    if (tls) UNI_SSL_GUARDED(uni_ssl.SSL_shutdown((void *)(intptr_t)tls));
    if (fd >= 0) shutdown((int)fd, SHUT_RDWR);
}

/* Stops a listening socket for every handle to it (`Listener.close`): a waiting accept fails,
 * and so does every accept after it. `shutdown` does this on Linux but does nothing to a
 * listening socket on macOS and the BSDs, which cannot even be asked whether a socket listens
 * (`SO_ACCEPTCONN` is not there): so on every system an unconnected socket takes its number
 * (`dup2`), which closes the listening one while the number stays taken, until `uni_sys_close`
 * frees it. */
static void uni_sys_stop_listening(int64_t fd) {
    if (fd < 0) return;
    int blank = uni_sock_open(AF_INET, SOCK_STREAM, 0);
    if (blank >= 0) {
        uni_fd_closing((int)fd);
        if (dup2(blank, (int)fd) >= 0) {
            fcntl((int)fd, F_SETFD, FD_CLOEXEC);
            fcntl((int)fd, F_SETFL, fcntl((int)fd, F_GETFL) | O_NONBLOCK);
        }
        close(blank);
    } else {
        shutdown((int)fd, SHUT_RDWR);
    }
    /* The accepts waiting on it watched the socket that was closed: they fail now. */
    uni_io_fail_fd((int)fd, "the listener was closed");
}

static void uni_sys_shutdown_write(int64_t fd, int64_t tls) {
#ifdef UNI_SYSTEM_TLS
    if (UNI_ATLS_OF(tls)) tls = 0;
#endif
    if (tls) UNI_SSL_GUARDED(uni_ssl.SSL_shutdown((void *)(intptr_t)tls));
    else shutdown((int)fd, SHUT_WR);
}

/* The descriptor a TLS connection is read and written through: the socket itself, or with
 * Network.framework the session's own (`uni_atls`). */
static int64_t uni_sys_tls_fd(int64_t fd, int64_t tls) {
#ifdef UNI_SYSTEM_TLS
    if (UNI_ATLS_OF(tls)) return UNI_ATLS_OF(tls)->app;
#endif
    (void)tls;
    return fd;
}

/* The protocol a TLS session agreed on with ALPN, or empty: none was offered, or the other side
 * chose none. */
static uni_String uni_sys_tls_alpn(int64_t tls) {
    uni_String out = {0};
    const unsigned char *p = NULL;
    unsigned int n = 0;
#ifdef UNI_SYSTEM_TLS
    if (UNI_ATLS_OF(tls)) {
        const char *got = UNI_ATLS_OF(tls)->alpn_got;
        p = (const unsigned char *)got;
        n = (unsigned)strlen(got);
        tls = 0;
    }
#endif
    if (tls && uni_ssl.SSL_get0_alpn_selected) uni_ssl.SSL_get0_alpn_selected((void *)(intptr_t)tls, &p, &n);
    if (p && n) uni_string_push(&out, (uni_str){p, n});
    return out;
}

/* Whether a socket is open with nothing come in that has not been read, found without
 * waiting: a peek that cannot block. The end, any bytes (a TLS session's close_notify
 * included) or an error mean it is not. */
static bool uni_sys_idle(int64_t fd) {
    uint8_t b;
    ssize_t n;
    do n = recv((int)fd, &b, 1, MSG_PEEK | MSG_DONTWAIT);
    while (n < 0 && errno == EINTR);
    return n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK);
}

/* Invalid sequences become U+FFFD. */
static uni_String uni_string_from_utf8_lossy(uni_str b) {
    uni_String s = {0};
    for (int64_t i = 0; i < b.len;) {
        int64_t w;
        uint32_t c = uni_utf8_decode(b.ptr + i, b.len - i, &w);
        if (c == 0xFFFD) uni_string_push(&s, (uni_str){(const uint8_t *)"\xEF\xBF\xBD", 3});
        else uni_string_push(&s, (uni_str){b.ptr + i, w});
        i += w;
    }
    return s;
}

static bool uni_string_from_utf8(uni_str b, uni_String *out, uni_String *err) {
    if (!uni_utf8_valid(b.ptr, b.len)) {
        uni_string_push(err, (uni_str){(const uint8_t *)"the bytes are not valid UTF-8", 29});
        return false;
    }
    uni_String s = {0};
    uni_string_push(&s, (uni_str){b.ptr, b.len});
    *out = s;
    return true;
}

/* ---------- child processes, for the `process` module ---------- */
#if defined(__linux__)
#include <sys/syscall.h>
/* Declared by <unistd.h> only with _GNU_SOURCE. */
extern int pipe2(int fds[2], int flags);
extern long syscall(long number, ...);
#endif

typedef struct uni_I64s {
    int64_t *ptr;
    int64_t len;
    int64_t cap;
} uni_I64s;

/* How a child ended: its exit status, or minus the signal that stopped it. */
#define UNI_PROC_RUNNING (-1000)

static int64_t uni_proc_status(int status) {
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    if (WIFSIGNALED(status)) return -(int64_t)WTERMSIG(status);
    return 1;
}

/* Children already waited for, with how they ended: waiting again gives the same answer, and
 * no signal goes to a process that may have been given the same number since. Each record is
 * three numbers: the child's, how it ended, and whether the process group it led was found
 * empty since, after which its number may be another group's. A record goes when the last copy
 * of the `Child` is dropped (`proc_forget`), so there are only as many as children held. */
UNI_GLOBAL pthread_mutex_t uni_reaped_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);
UNI_GLOBAL int64_t *uni_reaped;
UNI_GLOBAL int64_t uni_reaped_len;
UNI_GLOBAL int64_t uni_reaped_cap;

/* Whether a process group is gone. On macOS a group whose members have all exited but are not
 * yet waited for answers EPERM, and counts as gone. */
static bool uni_group_gone(int64_t pid) {
    return kill(-(pid_t)pid, 0) != 0 && (errno == ESRCH || errno == EPERM);
}

/* The ones below with `uni_reaped_mu` held. */
static int64_t *uni_reaped_slot_locked(int64_t pid) {
    for (int64_t i = 0; i < uni_reaped_len; i += 3)
        if (uni_reaped[i] == pid) return &uni_reaped[i];
    return NULL;
}

static bool uni_reaped_find_locked(int64_t pid, int64_t *status) {
    int64_t *r = uni_reaped_slot_locked(pid);
    if (r) *status = r[1];
    return r != NULL;
}

static void uni_reaped_note_locked(int64_t pid, int64_t status, bool add) {
    int64_t *r = uni_reaped_slot_locked(pid);
    if (r) {
        memcpy(r, &uni_reaped[uni_reaped_len - 3], 3 * sizeof *r);
        uni_reaped_len -= 3;
    }
    if (add) {
        if (uni_reaped_len + 3 > uni_reaped_cap) uni_grow((void **)&uni_reaped, &uni_reaped_cap, uni_reaped_len + 3, sizeof *uni_reaped);
        uni_reaped[uni_reaped_len++] = pid;
        uni_reaped[uni_reaped_len++] = status;
        uni_reaped[uni_reaped_len++] = uni_group_gone(pid);
    }
}

static bool uni_reaped_find(int64_t pid, int64_t *status) {
    pthread_mutex_lock(&uni_reaped_mu);
    bool found = uni_reaped_find_locked(pid, status);
    pthread_mutex_unlock(&uni_reaped_mu);
    return found;
}

/* Records a child that was waited for (`add`), or forgets the number once a new child has it. */
static void uni_reaped_note(int64_t pid, int64_t status, bool add) {
    pthread_mutex_lock(&uni_reaped_mu);
    uni_reaped_note_locked(pid, status, add);
    pthread_mutex_unlock(&uni_reaped_mu);
}

/* Whether the group of a child that was waited for may hold another program's processes now:
 * it was found empty since, so its number is free to be taken. Notes that it is empty when it
 * is. False for a child not waited for, whose number is still its own. */
static bool uni_group_recycled(int64_t pid) {
    pthread_mutex_lock(&uni_reaped_mu);
    int64_t *r = uni_reaped_slot_locked(pid);
    if (r && !r[2]) r[2] = uni_group_gone(pid);
    bool gone = r && r[2];
    pthread_mutex_unlock(&uni_reaped_mu);
    return gone;
}

/* 1 when the child has ended (`status` set), 0 while it runs (only without `hang`), -1 on error.
 * Several threads may wait for one child: a wait that `select` gave up on still blocks in a
 * worker (where there are no pidfds, as on macOS), beside the next one. So a blocking wait first
 * waits for the end without taking the child (`WNOWAIT`), and the child is then taken and its
 * status recorded under one lock: a waiter that finds it taken always finds the record. */
static int uni_proc_reap(int64_t pid, bool hang, int64_t *status, int *code) {
    if (pid <= 0) {
        *code = ESRCH;
        return -1;
    }
    for (;;) {
        if (hang) {
            siginfo_t info;
            int w;
            while ((w = waitid(P_PID, (id_t)pid, &info, WEXITED | WNOWAIT)) < 0 && errno == EINTR) {}
            if (w < 0 && errno == EINVAL) {
                /* No `WNOWAIT`: wait as before, and record the status as soon as possible. */
                int st = 0;
                pid_t r;
                while ((r = waitpid((pid_t)pid, &st, 0)) < 0 && errno == EINTR) {}
                if (r < 0) {
                    *code = errno;
                    return uni_reaped_find(pid, status) ? 1 : -1;
                }
                *status = uni_proc_status(st);
                uni_reaped_note(pid, *status, true);
                return 1;
            }
        }
        int st = 0;
        pid_t r;
        pthread_mutex_lock(&uni_reaped_mu);
        while ((r = waitpid((pid_t)pid, &st, WNOHANG)) < 0 && errno == EINTR) {}
        int result = 1;
        if (r > 0) {
            *status = uni_proc_status(st);
            uni_reaped_note_locked(pid, *status, true);
        } else if (r < 0) {
            *code = errno;
            result = uni_reaped_find_locked(pid, status) ? 1 : -1;
        } else {
            result = 0;
        }
        pthread_mutex_unlock(&uni_reaped_mu);
        if (result != 0 || !hang) return result;
    }
}

static UNI_COLD uni_String uni_proc_error(const char *what, int64_t pid, int code) {
    char buf[128];
    snprintf(buf, sizeof buf, "cannot %s process %lld: %s", what, (long long)pid, uni_errno_text(code));
    return uni_str_to_string((uni_str){(const uint8_t *)buf, (int64_t)strlen(buf)});
}

/* A descriptor of ours at 3 or above, closed in child processes. */
static int uni_fd_keep(int fd) {
    if (fd < 0) return fd;
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    if (fd >= 3) return fd;
    int n = fcntl(fd, F_DUPFD_CLOEXEC, 3);
    uni_close(fd);
    return n;
}

static bool uni_pipe_open(int p[2]) {
#if defined(__linux__)
    if (pipe2(p, O_CLOEXEC) != 0) return false;
#else
    pthread_rwlock_rdlock(&uni_fork_lock);
    if (pipe(p) != 0) {
        pthread_rwlock_unlock(&uni_fork_lock);
        return false;
    }
    fcntl(p[0], F_SETFD, FD_CLOEXEC);
    fcntl(p[1], F_SETFD, FD_CLOEXEC);
    pthread_rwlock_unlock(&uni_fork_lock);
#endif
    p[0] = uni_fd_keep(p[0]);
    p[1] = uni_fd_keep(p[1]);
    return p[0] >= 0 && p[1] >= 0;
}

/* The file `program` names: itself when it holds a `/`, else the first match on `path`. */
static char *uni_proc_find(const char *program, const char *path, int *code) {
    if (strchr(program, '/')) return strdup(program);
    if (!path) path = "/usr/local/bin:/usr/bin:/bin";
    *code = ENOENT;
    size_t plen = strlen(program);
    for (const char *p = path;;) {
        const char *end = strchr(p, ':');
        size_t n = end ? (size_t)(end - p) : strlen(p);
        char *file = (char *)uni_alloc(n + plen + 3);
        if (n) memcpy(file, p, n);
        else file[n++] = '.';
        file[n] = '/';
        memcpy(file + n + 1, program, plen + 1);
        struct stat st;
        if (stat(file, &st) == 0 && S_ISREG(st.st_mode)) {
            if (access(file, X_OK) == 0) return file;
            *code = EACCES;
        }
        free(file);
        if (!end) return NULL;
        p = end + 1;
    }
}

/* Starts a child. `env` holds `NAME=value` to set and `NAME` to remove, applied in order to our
 * environment (or to an empty one with `clear_env`). Each stream is -1 to share ours, -2 for a
 * new pipe, -3 for /dev/null, or a descriptor (a pipe from another child), which then moves to
 * the child; the error is -6 to go where the output goes. `group` is 0 to stay in our process group, 1 for a new process group led by the
 * child (setpgid), 2 for a new session (setsid), which also leaves our controlling terminal.
 * Gives the child's number and our ends of its pipes, -1 where there is none. */
#ifdef UNI_IOS
/* iOS lets an app start no other process: every child is an error, and a descriptor given for
 * one is closed, as it would have moved to the child. */
static bool uni_sys_proc_spawn(uni_str program, uni_Slice_str args, uni_str dir, uni_Slice_str env, bool clear_env, int64_t in_mode, int64_t out_mode,
                               int64_t err_mode, int64_t group, uni_I64s *out, uni_String *err) {
    (void)args, (void)dir, (void)env, (void)clear_env, (void)group, (void)out;
    int64_t given[3] = {in_mode, out_mode, err_mode};
    for (int i = 0; i < 3; i++)
        if (given[i] >= 0) uni_close((int)given[i]);
    *err = uni_io_error("run", program, 0);
    const char *why = ": iOS does not let programs start processes";
    uni_string_push(err, (uni_str){(const uint8_t *)why, (int64_t)strlen(why)});
    return false;
}
#else
static bool uni_sys_proc_spawn(uni_str program, uni_Slice_str args, uni_str dir, uni_Slice_str env, bool clear_env, int64_t in_mode, int64_t out_mode,
                               int64_t err_mode, int64_t group, uni_I64s *out, uni_String *err) {
    uni_skip_refuse("start another program");
    /* A zero byte would cut a name, an argument or a variable short. */
    const char *nul = uni_has_nul(program) ? "its name" : uni_has_nul(dir) ? "the folder" : NULL;
    for (int64_t i = 0; i < args.len && !nul; i++)
        if (uni_has_nul(args.ptr[i])) nul = "an argument";
    for (int64_t i = 0; i < env.len && !nul; i++)
        if (uni_has_nul(env.ptr[i])) nul = "an environment variable";
    if (nul) {
        int64_t given[3] = {in_mode, out_mode, err_mode};
        for (int i = 0; i < 3; i++)
            if (given[i] >= 0) uni_close((int)given[i]);
        *err = (uni_String){0};
        uni_string_push(err, (uni_str){(const uint8_t *)"cannot run \"", 12});
        uni_push_shown(err, program);
        uni_string_push(err, (uni_str){(const uint8_t *)"\": ", 3});
        uni_string_push(err, (uni_str){(const uint8_t *)nul, (int64_t)strlen(nul)});
        uni_string_push(err, (uni_str){(const uint8_t *)" holds a zero byte", 18});
        return false;
    }
    char **argv = (char **)uni_alloc(sizeof(char *) * (size_t)(args.len + 2));
    argv[0] = uni_cpath(program);
    for (int64_t i = 0; i < args.len; i++) argv[i + 1] = uni_cpath(args.ptr[i]);
    argv[args.len + 1] = NULL;
    /* The environment: ours, changed as asked. Our own entries are not copied. */
    char **envp = environ, **made = NULL;
    int64_t n_env = 0, n_made = 0;
    if (clear_env || env.len) {
        int64_t have = 0;
        if (!clear_env)
            for (char **e = environ; *e; e++) have++;
        envp = (char **)uni_alloc(sizeof(char *) * (size_t)(have + env.len + 1));
        made = (char **)uni_alloc(sizeof(char *) * (size_t)(env.len + 1));
        for (int64_t i = 0; i < have; i++) envp[n_env++] = environ[i];
        for (int64_t i = 0; i < env.len; i++) {
            uni_str e = env.ptr[i];
            int64_t eq = 0;
            while (eq < e.len && e.ptr[eq] != '=') eq++;
            for (int64_t k = 0; k < n_env;) {
                if ((int64_t)strlen(envp[k]) > eq && envp[k][eq] == '=' && (eq == 0 || memcmp(envp[k], e.ptr, (size_t)eq) == 0)) {
                    memmove(&envp[k], &envp[k + 1], sizeof(char *) * (size_t)(n_env - k - 1));
                    n_env--;
                } else {
                    k++;
                }
            }
            if (eq < e.len) envp[n_env++] = made[n_made++] = uni_cpath(e);
        }
        envp[n_env] = NULL;
    }
    /* The program is looked up on the child's `PATH`. */
    const char *path = getenv("PATH");
    if (envp != environ) {
        path = NULL;
        for (int64_t k = 0; k < n_env; k++)
            if (strncmp(envp[k], "PATH=", 5) == 0) path = envp[k] + 5;
    }
    int code = 0;
    char *file = uni_proc_find(argv[0], path, &code);
    char *cdir = dir.len ? uni_cpath(dir) : NULL;
    int64_t modes[3] = {in_mode, out_mode, err_mode};
    int child_fd[3] = {-1, -1, -1}, ours[3] = {-1, -1, -1};
    int report[2] = {-1, -1};
    int stage[2] = {0, 0};
    pid_t pid = -1;
    bool ok = file != NULL;
    for (int i = 0; i < 3; i++) {
        if (modes[i] >= 0) {
            /* Moves to the child whatever happens. */
            child_fd[i] = uni_fd_keep((int)modes[i]);
        } else if (ok && modes[i] == -2) {
            int p[2];
            if (!uni_pipe_open(p)) {
                code = errno;
                ok = false;
                continue;
            }
            child_fd[i] = i == 0 ? p[0] : p[1];
            ours[i] = i == 0 ? p[1] : p[0];
        } else if (ok && modes[i] == -3) {
            child_fd[i] = uni_fd_keep(open("/dev/null", O_RDWR | O_CLOEXEC));
            if (child_fd[i] < 0) {
                code = errno;
                ok = false;
            }
        }
    }
    if (ok && !uni_pipe_open(report)) {
        code = errno;
        ok = false;
    }
    if (ok) {
        fflush(stdout);
        fflush(stderr);
        /* No signal is handled between `fork` and `execve`: a handler of ours run in the child
         * would write to the pipe of a signal listener of ours as if we had the signal. So
         * signals wait in the parent until the child has its own copy of the handlers, and the
         * child sets each one back to the default (as `execve` would) before it takes them. */
        sigset_t all, old;
        sigfillset(&all);
        pthread_rwlock_wrlock(&uni_fork_lock);
        pthread_sigmask(SIG_BLOCK, &all, &old);
        pid = fork();
        if (pid != 0) {
            pthread_sigmask(SIG_SETMASK, &old, NULL);
            pthread_rwlock_unlock(&uni_fork_lock);
        }
        if (pid == 0) {
            /* The child: only calls that are safe after `fork` in a program with threads. */
            for (int s = 1; s < 65; s++) {
                struct sigaction sa;
                if (sigaction(s, NULL, &sa) == 0 && sa.sa_handler != SIG_DFL && sa.sa_handler != SIG_IGN) {
                    memset(&sa, 0, sizeof sa);
                    sa.sa_handler = SIG_DFL;
                    sigaction(s, &sa, NULL);
                }
            }
            sigset_t none;
            sigemptyset(&none);
            sigprocmask(SIG_SETMASK, &none, NULL);
            int failed[2] = {0, 0};
            /* Both are async-signal-safe. The parent sets the group too, so that it is in place
             * whichever of the two runs first. While the parent's call is under way, macOS can
             * refuse the child's with EPERM, before the group is in place as well as after:
             * the child tries again until it leads its group, and only another error, or a
             * group it still does not lead after many tries, is a failure. */
            if (group == 1) {
                int tries = 0;
                while (setpgid(0, 0) != 0 && getpgrp() != getpid()) {
                    if (errno != EPERM || ++tries >= 100000) {
                        failed[0] = 4;
                        failed[1] = errno;
                        break;
                    }
                }
            } else if (group == 2 && setsid() < 0) {
                failed[0] = 4;
                failed[1] = errno;
            }
            for (int i = 0; i < 3 && !failed[0]; i++) {
                if (child_fd[i] < 0) continue;
                int fl = fcntl(child_fd[i], F_GETFL);
                if (fl >= 0 && (fl & O_NONBLOCK)) fcntl(child_fd[i], F_SETFL, fl & ~O_NONBLOCK);
                if (dup2(child_fd[i], i) < 0) {
                    failed[0] = 2;
                    failed[1] = errno;
                }
            }
            /* The output is in place, whichever way it was given. */
            if (!failed[0] && err_mode == -6 && dup2(1, 2) < 0) {
                failed[0] = 2;
                failed[1] = errno;
            }
            if (!failed[0] && cdir && chdir(cdir) != 0) {
                failed[0] = 1;
                failed[1] = errno;
            }
            if (!failed[0]) {
                execve(file, argv, envp);
                failed[0] = 3;
                failed[1] = errno;
            }
            ssize_t w = write(report[1], failed, sizeof failed);
            (void)w;
            _exit(127);
        }
        if (pid < 0) {
            code = errno;
            ok = false;
        } else {
            /* EACCES once the child has run `execve`, when it has set its group itself. */
            if (group == 1) setpgid(pid, pid);
            uni_close(report[1]);
            report[1] = -1;
            ssize_t got;
            while ((got = read(report[0], stage, sizeof stage)) < 0 && errno == EINTR) {}
            if (got == (ssize_t)sizeof stage) {
                int st;
                while (waitpid(pid, &st, 0) < 0 && errno == EINTR) {}
                code = stage[1];
                ok = false;
            }
        }
    }
    for (int i = 0; i < 2; i++)
        if (report[i] >= 0) uni_close(report[i]);
    for (int i = 0; i < 3; i++) {
        if (child_fd[i] >= 0) uni_close(child_fd[i]);
        if (!ok && ours[i] >= 0) {
            uni_close(ours[i]);
            ours[i] = -1;
        }
        if (ours[i] >= 0) {
            fcntl(ours[i], F_SETFL, fcntl(ours[i], F_GETFL) | O_NONBLOCK);
#ifdef F_SETNOSIGPIPE
            if (i == 0) fcntl(ours[i], F_SETNOSIGPIPE, 1);
#endif
        }
    }
    if (!ok) {
        if (stage[0] == 4) {
            *err = uni_io_error("run", program, 0);
            const char *where = group == 2 ? " in a new session: " : " in a new process group: ";
            uni_string_push(err, (uni_str){(const uint8_t *)where, (int64_t)strlen(where)});
            const char *r = uni_errno_text(code);
            uni_string_push(err, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
        } else if (stage[0] == 1) {
            *err = uni_io_error("run", program, 0);
            uni_string_push(err, (uni_str){(const uint8_t *)" in \"", 5});
            uni_string_push(err, dir);
            uni_string_push(err, (uni_str){(const uint8_t *)"\": ", 3});
            const char *r = uni_errno_text(code);
            uni_string_push(err, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
        } else {
            *err = uni_io_error("run", program, code ? code : ENOENT);
        }
    } else {
        uni_reaped_note(pid, 0, false);
        out->ptr = (int64_t *)uni_alloc(sizeof(int64_t) * 4);
        out->len = out->cap = 4;
        out->ptr[0] = pid;
        for (int i = 0; i < 3; i++) out->ptr[i + 1] = ours[i];
    }
    for (int64_t i = 0; i < args.len + 1; i++) free(argv[i]);
    free(argv);
    for (int64_t i = 0; i < n_made; i++) free(made[i]);
    free(made);
    if (envp != environ) free(envp);
    free(file);
    free(cdir);
    return ok;
}
#endif

/* Waits on this thread for the child to end: 1, or -1 on error, as `uni_proc_reap`. That wait
 * takes no time limit, so a worker looks every millisecond until it counts as waiting, and waits
 * as other threads do from then on. */
static int uni_proc_wait_here(int64_t pid, int64_t *status, int *code) {
    uni_long_wait w = {0};
    int r = 0;
    while (r == 0) {
        bool hang = uni_long_wait_ms(&w, -1) < 0;
        r = uni_proc_reap(pid, hang, status, code);
        if (r == 0) uni_nap(1);
    }
    uni_long_wait_end(&w);
    return r;
}

static bool uni_sys_proc_wait(int64_t pid, int64_t *out, uni_String *err) {
    int code = 0;
    if (uni_proc_wait_here(pid, out, &code) < 0) {
        *err = uni_proc_error("wait for", pid, code);
        return false;
    }
    return true;
}

/* How the child ended, or `UNI_PROC_RUNNING`. */
static bool uni_sys_proc_try_wait(int64_t pid, int64_t *out, uni_String *err) {
    int code = 0;
    int r = uni_proc_reap(pid, false, out, &code);
    if (r < 0) {
        *err = uni_proc_error("wait for", pid, code);
        return false;
    }
    if (r == 0) *out = UNI_PROC_RUNNING;
    return true;
}

/* Sends a signal, unless the child has ended and been waited for. */
static bool uni_sys_proc_kill(int64_t pid, int64_t sig, uni_String *err) {
    int64_t st;
    if (pid <= 0) {
        *err = uni_proc_error("signal", pid, ESRCH);
        return false;
    }
    if (uni_reaped_find(pid, &st)) return true;
    if (kill((pid_t)pid, (int)sig) != 0 && errno != ESRCH) {
        *err = uni_proc_error("signal", pid, errno);
        return false;
    }
    return true;
}

/* Sends a signal to the process group the child leads (one started with `group` 1 or 2). The
 * group outlives its leader while any member runs, so it is signalled even after the child has
 * been waited for; a group with no members left is not an error. Its number cannot be another
 * process's while any member of the group lives; once the group of a child that was waited for
 * has been seen empty, its number may be another program's, and nothing is sent. */
static bool uni_sys_proc_kill_group(int64_t pid, int64_t sig, uni_String *err) {
    if (pid <= 1) {
        *err = uni_proc_error("signal the group of", pid, ESRCH);
        return false;
    }
    if (uni_group_recycled(pid)) return true;
    /* macOS answers EPERM for a group whose members have all exited but are not yet waited for. */
    if (kill(-(pid_t)pid, (int)sig) != 0 && errno != ESRCH && errno != EPERM) {
        *err = uni_proc_error("signal the group of", pid, errno);
        return false;
    }
    return true;
}

/* Whether any process of the group is left. On macOS a group whose members have all exited
 * answers EPERM, and counts as gone. */
static bool uni_sys_proc_group_alive(int64_t pid) {
    if (pid <= 1 || uni_group_recycled(pid)) return false;
    return kill(-(pid_t)pid, 0) == 0;
}

/* Forgets how a child ended, once no `Child` refers to it. */
static void uni_sys_proc_forget(int64_t pid) {
    if (pid > 0) uni_reaped_note(pid, 0, false);
}

static void *uni_proc_reaper(void *arg) {
    int64_t pid = (int64_t)(intptr_t)arg, st;
    int code;
    uni_proc_reap(pid, true, &st, &code);
    uni_reaped_note(pid, 0, false);
    return NULL;
}

/* A child that nobody will wait for, as when the task running a command is cancelled or the
 * command ran out of time: unless it has been waited for, it is stopped at once (`SIGKILL`, to
 * the whole group it leads with `group`) and waited for, so that it does not stay in the process
 * table. One that does not end at once is waited for on a thread of its own. */
static void uni_sys_proc_abandon(int64_t pid, bool group) {
    int64_t st;
    int code;
    if (pid <= 0 || uni_reaped_find(pid, &st)) return;
    /* Until it is waited for, its number, and so its group's, is still its own. */
    if (group) kill(-(pid_t)pid, SIGKILL);
    kill((pid_t)pid, SIGKILL);
    for (int i = 0; i < 5; i++) {
        if (uni_proc_reap(pid, false, &st, &code) != 0) {
            uni_reaped_note(pid, 0, false);
            return;
        }
        struct timespec ms = {0, 1000000};
        nanosleep(&ms, NULL);
    }
    pthread_t t;
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&t, &a, uni_proc_reaper, (void *)(intptr_t)pid) != 0) uni_proc_reaper((void *)(intptr_t)pid);
    pthread_attr_destroy(&a);
}

/* Waiting from async code. On Linux the loop's `poll()` watches a pidfd. Elsewhere, or on a
 * kernel without pidfds, a thread of its own waits for each child, one however many waits
 * there are for it (as `select` with a time limit makes, again and again): it takes the child
 * when it ends, records how it ended, and closes the write end of a pipe, whose read end each
 * wait watches through a copy of its own. It never holds up a worker of the `spawn` pool. */
enum { UNI_OP_WAIT = 100 };

typedef struct uni_childwait uni_childwait;
struct uni_childwait {
    int64_t pid;
    int rfd, wfd;
    uni_childwait *next;
};

UNI_GLOBAL pthread_mutex_t uni_childwait_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);
UNI_GLOBAL uni_childwait *uni_childwaits;

static void *uni_childwait_main(void *arg) {
    uni_childwait *w = (uni_childwait *)arg;
    int64_t status;
    int code;
    uni_proc_reap(w->pid, true, &status, &code);
    pthread_mutex_lock(&uni_childwait_mu);
    for (uni_childwait **p = &uni_childwaits; *p; p = &(*p)->next) {
        if (*p == w) {
            *p = w->next;
            break;
        }
    }
    close(w->wfd);
    close(w->rfd);
    pthread_mutex_unlock(&uni_childwait_mu);
    free(w);
    return NULL;
}

/* A descriptor that becomes readable once child `pid` has ended, or -1. */
static int uni_childwait_fd(int64_t pid) {
    pthread_mutex_lock(&uni_childwait_mu);
    uni_childwait *w = uni_childwaits;
    while (w && w->pid != pid) w = w->next;
    if (!w) {
        int p[2];
        if (!uni_pipe_open(p)) {
            pthread_mutex_unlock(&uni_childwait_mu);
            return -1;
        }
        w = (uni_childwait *)uni_alloc_zeroed(1, sizeof *w);
        w->pid = pid;
        w->rfd = p[0];
        w->wfd = p[1];
        if (!uni_thread_start(uni_childwait_main, w, (size_t)256 << 10)) {
            close(p[0]);
            close(p[1]);
            free(w);
            pthread_mutex_unlock(&uni_childwait_mu);
            return -1;
        }
        w->next = uni_childwaits;
        uni_childwaits = w;
    }
    int fd = fcntl(w->rfd, F_DUPFD_CLOEXEC, 3);
    pthread_mutex_unlock(&uni_childwait_mu);
    if (fd >= 0) fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
    return fd;
}

static int uni_procwait_attempt(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    int code = 0;
    int r = uni_proc_reap(op->pid, false, &op->ival, &code);
    if (r == 0) {
        op->io.events = POLLIN;
        return 0;
    }
    uni_close(op->io.fd);
    op->io.fd = -1;
    if (r < 0) op->err = uni_proc_error("wait for", op->pid, code);
    return uni_netop_done(op, r > 0);
}

static void uni_procwait_cleanup(uni_io *io) {
    if (io->fd >= 0) uni_close(io->fd);
    io->fd = -1;
}

static uni_task *uni_netop_proc_wait(uni_netop *op, int64_t pid) {
    uni_loop_only("a wait for a process");
    op->kind = UNI_OP_WAIT;
    op->pid = pid;
    int fd = -1;
#if defined(__linux__)
#ifndef SYS_pidfd_open
#define SYS_pidfd_open 434
#endif
    /* `UNI_NO_PIDFD` makes Linux wait as macOS does, with a thread, for the tests. */
    if (pid > 0 && !getenv("UNI_NO_PIDFD")) fd = (int)syscall(SYS_pidfd_open, (pid_t)pid, 0);
#endif
    /* A child that has already ended, or been waited for, needs no thread. */
    int code = 0;
    int r = fd < 0 ? uni_proc_reap(pid, false, &op->ival, &code) : 0;
    if (r == 0 && fd < 0) {
        fd = uni_childwait_fd(pid);
        if (fd < 0) {
            r = -1;
            code = errno ? errno : EAGAIN;
        }
    }
    if (r != 0) {
        if (r < 0) op->err = uni_proc_error("wait for", pid, code);
        op->io.slot = -1;
        uni_netop_done(op, r > 0);
        uni_task_finish(&op->io.hdr);
        return &op->io.hdr;
    }
    uni_netop_init(op, UNI_OP_WAIT, fd, 0, 0);
    op->pid = pid;
    op->io.attempt = uni_procwait_attempt;
    op->io.cleanup = uni_procwait_cleanup;
    op->io.fail = NULL;
    return uni_io_start(&op->io);
}

/* What a child writes to its standard output and error, read together until both end while
 * its input is written, so that none of the three waits for another. With `keep`, a time limit that
 * runs out isn't an error: what came until then is kept, and the lowest bit of the handle, which
 * is a pointer's, says so. */
typedef struct uni_collected {
    uni_String out, err;
} uni_collected;

static bool uni_sys_proc_collect(int64_t in_fd, uni_str data, int64_t out_fd, int64_t err_fd, int64_t timeout_ms, bool keep, int64_t *out, uni_String *errp) {
    uni_collected *c = (uni_collected *)uni_alloc_zeroed(1, sizeof *c);
    int fds[3] = {(int)in_fd, (int)out_fd, (int)err_fd};
    int64_t sent = 0;
    int code = 0;
    uni_long_wait w = {0};
    /* With a time limit (0: none), `ETIMEDOUT` once it has passed. */
    int64_t until = timeout_ms > 0 ? uni_clock_us() / 1000 + timeout_ms : 0;
    if (fds[0] >= 0 && data.len == 0) {
        uni_close(fds[0]);
        fds[0] = -1;
    }
    uint8_t buf[65536];
    while (!code && (fds[0] >= 0 || fds[1] >= 0 || fds[2] >= 0)) {
        struct pollfd p[3];
        for (int i = 0; i < 3; i++) p[i] = (struct pollfd){fds[i], (short)(i == 0 ? POLLOUT : POLLIN), 0};
        int64_t wait = -1;
        if (until) {
            wait = until - uni_clock_us() / 1000;
            if (wait <= 0) {
                code = ETIMEDOUT;
                break;
            }
        }
        wait = uni_long_wait_ms(&w, wait);
        int ready = poll(p, 3, wait > 1000000 ? 1000000 : (int)wait);
        if (ready <= 0) {
            if (ready < 0 && errno != EINTR) code = errno;
            continue;
        }
        if (fds[0] >= 0 && p[0].revents) {
            int64_t left = data.len - sent;
            ssize_t w = uni_pipe_write(fds[0], data.ptr + sent, (size_t)(left > 65536 ? 65536 : left));
            if (w > 0) sent += w;
            /* A child that stops reading its input is not an error. */
            if ((w < 0 && errno != EAGAIN && errno != EINTR) || sent == data.len) {
                uni_close(fds[0]);
                fds[0] = -1;
            }
        }
        for (int i = 1; i < 3 && !code; i++) {
            if (fds[i] < 0 || !p[i].revents) continue;
            ssize_t r = read(fds[i], buf, sizeof buf);
            if (r > 0) {
                uni_string_push_bytes(i == 1 ? &c->out : &c->err, buf, r);
            } else if (r == 0 || (errno != EAGAIN && errno != EINTR)) {
                if (r < 0) code = errno;
                uni_close(fds[i]);
                fds[i] = -1;
            }
        }
    }
    for (int i = 0; i < 3; i++)
        if (fds[i] >= 0) uni_close(fds[i]);
    int64_t late = keep && code == ETIMEDOUT;
    if (code && !late) {
        uni_string_drop(&c->out);
        uni_string_drop(&c->err);
        free(c);
        *errp = uni_io_error("read from the process", (uni_str){0}, code);
        return false;
    }
    *out = (int64_t)(intptr_t)c | late;
    return true;
}

/* Takes the standard output (1), then the error (2), which frees what was collected. */
static uni_String uni_sys_proc_take(int64_t h, int64_t which) {
    uni_collected *c = (uni_collected *)(intptr_t)(h & ~(int64_t)1);
    if (!c) return (uni_String){0};
    if (which == 1) {
        uni_String s = c->out;
        c->out = (uni_String){0};
        return s;
    }
    uni_String s = c->err;
    uni_string_drop(&c->out);
    free(c);
    return s;
}

/* `process.run_blocking` and `process.output_blocking`: the child starts as every other does, with
 * its standard input and error shared, and is waited for here. */
static bool uni_process_wait(int64_t pid, int64_t *status, uni_String *err) {
    int64_t raw;
    int code = 0;
    bool ok = uni_proc_wait_here(pid, &raw, &code) > 0;
    uni_reaped_note(pid, 0, false);
    if (!ok) {
        *err = uni_proc_error("wait for", pid, code);
        return false;
    }
    /* The exit status, or 128 plus the signal that stopped it. */
    *status = raw < 0 ? 128 - raw : raw;
    return true;
}

static bool uni_process_run(uni_str program, uni_Slice_str args, int64_t *out, uni_String *err) {
    uni_I64s ids = {0};
    if (!uni_sys_proc_spawn(program, args, (uni_str){0}, (uni_Slice_str){0}, false, -1, -1, -1, 0, &ids, err)) return false;
    int64_t pid = ids.ptr[0];
    free(ids.ptr);
    return uni_process_wait(pid, out, err);
}

/* What the program wrote to its standard output, with U+FFFD where it is not UTF-8, as
 * `Output.text()` gives it. */
static bool uni_process_output(uni_str program, uni_Slice_str args, uni_String *out, uni_String *err) {
    uni_I64s ids = {0};
    if (!uni_sys_proc_spawn(program, args, (uni_str){0}, (uni_Slice_str){0}, false, -1, -2, -1, 0, &ids, err)) return false;
    int64_t pid = ids.ptr[0], h = 0;
    uni_String read_err = {0};
    bool collected = uni_sys_proc_collect(-1, (uni_str){0}, ids.ptr[2], -1, 0, false, &h, &read_err);
    free(ids.ptr);
    uni_String got = uni_sys_proc_take(h, 1), none = uni_sys_proc_take(h, 2);
    uni_string_drop(&none);
    int64_t status = 0;
    if (!uni_process_wait(pid, &status, err) || !collected) {
        uni_string_drop(&got);
        if (!collected) {
            uni_string_drop(err);
            *err = read_err;
        }
        return false;
    }
    if (status != 0) {
        uni_string_drop(&got);
        *err = (uni_String){0};
        char msg[64];
        snprintf(msg, sizeof msg, "\" exited with status %lld", (long long)status);
        uni_string_push(err, (uni_str){(const uint8_t *)"\"", 1});
        uni_string_push(err, program);
        uni_string_push(err, (uni_str){(const uint8_t *)msg, (int64_t)strlen(msg)});
        return false;
    }
    *out = uni_text_of(got.ptr, got.len);
    uni_string_drop(&got);
    return true;
}

/* ---------- files held open, for the `file` module ---------- */
#include <sys/file.h>

/* `flags`: 1 read, 2 write, 4 append, 8 create when missing, 16 empty it, 32 create and fail if
 * it exists. Descriptors are closed in child processes. */
static bool uni_sys_file_open(uni_str path, int64_t flags, int64_t mode, int64_t *out, uni_String *err) {
    bool rd = (flags & 1) != 0, wr = (flags & 6) != 0;
    int f = rd && wr ? O_RDWR : wr ? O_WRONLY : O_RDONLY;
    if (flags & 4) f |= O_APPEND;
    if (flags & 8) f |= O_CREAT;
    if (flags & 16) f |= O_TRUNC;
    if (flags & 32) f |= O_CREAT | O_EXCL;
    if (uni_has_nul(path)) {
        *err = uni_nul_error("open", path);
        return false;
    }
    char *p = uni_cpath(path);
    int fd;
    do fd = open(p, f | O_CLOEXEC, (mode_t)mode);
    while (fd < 0 && errno == EINTR);
    free(p);
    if (fd < 0) {
        *err = uni_io_error("open", path, errno);
        return false;
    }
    *out = fd;
    return true;
}

/* Up to `max` bytes; none at the end of the file. */
static bool uni_sys_file_read(int64_t fd, int64_t max, uni_String *out, uni_String *err) {
    if (max <= 0) max = 65536;
    if (max > (1 << 30)) max = 1 << 30;
    out->ptr = (uint8_t *)uni_alloc((size_t)max);
    out->cap = max;
    out->len = 0;
    ssize_t n;
    do n = read((int)fd, out->ptr, (size_t)max);
    while (n < 0 && errno == EINTR);
    if (n < 0) {
        int code = errno;
        uni_string_drop(out);
        *err = uni_io_error("read the file", (uni_str){0}, code);
        return false;
    }
    out->len = n;
    return true;
}

static bool uni_sys_file_write(int64_t fd, uni_str data, uni_String *err) {
    int64_t sent = 0;
    while (sent < data.len) {
        int64_t left = data.len - sent;
        ssize_t n = write((int)fd, data.ptr + sent, (size_t)(left > (1 << 30) ? (1 << 30) : left));
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) {
            *err = uni_io_error("write the file", (uni_str){0}, errno);
            return false;
        }
        sent += n;
    }
    return true;
}

/* `whence`: 0 from the start, 1 from the current position, 2 from the end. */
static bool uni_sys_file_seek(int64_t fd, int64_t offset, int64_t whence, int64_t *out, uni_String *err) {
    off_t r = lseek((int)fd, (off_t)offset, whence == 1 ? SEEK_CUR : whence == 2 ? SEEK_END : SEEK_SET);
    if (r < 0) {
        *err = uni_io_error("seek in the file", (uni_str){0}, errno);
        return false;
    }
    *out = (int64_t)r;
    return true;
}

static bool uni_sys_file_sync(int64_t fd, uni_String *err) {
    if (fsync((int)fd) != 0) {
        *err = uni_io_error("write the file to disk", (uni_str){0}, errno);
        return false;
    }
    return true;
}

static bool uni_sys_file_truncate(int64_t fd, int64_t size, uni_String *err) {
    int r;
    do r = ftruncate((int)fd, (off_t)size);
    while (r != 0 && errno == EINTR);
    if (r != 0) {
        *err = uni_io_error("set the length of the file", (uni_str){0}, errno);
        return false;
    }
    return true;
}

/* `how`: 0 unlock, 1 shared, 2 exclusive; plus 4 to give false at once instead of waiting
 * while another holds it. */
static bool uni_sys_file_lock(int64_t fd, int64_t how, bool *out, uni_String *err) {
    int op = (how & 3) == 0 ? LOCK_UN : (how & 3) == 1 ? LOCK_SH : LOCK_EX;
    int r;
    do r = flock((int)fd, op | LOCK_NB);
    while (r != 0 && errno == EINTR);
    if (r != 0 && errno == EWOULDBLOCK && !(how & 4)) {
        /* Another job may hold it, as with a `Mutex`: a worker that waits is counted. */
        uni_worker_wait_begin();
        do r = flock((int)fd, op);
        while (r != 0 && errno == EINTR);
        uni_worker_wait_end();
    }
    if (r != 0 && errno == EWOULDBLOCK && (how & 4)) {
        *out = false;
        return true;
    }
    if (r != 0) {
        *err = uni_io_error((how & 3) == 0 ? "unlock the file" : "lock the file", (uni_str){0}, errno);
        return false;
    }
    *out = true;
    return true;
}

static int64_t uni_stat_ms(struct stat *st) {
#if defined(__APPLE__)
    return (int64_t)st->st_mtimespec.tv_sec * 1000 + st->st_mtimespec.tv_nsec / 1000000;
#else
    return (int64_t)st->st_mtim.tv_sec * 1000 + st->st_mtim.tv_nsec / 1000000;
#endif
}

/* What is at `path` (or open as `fd`, when it is 0 or more): its kind (0 a file, 1 a directory,
 * 2 a symbolic link, 3 anything else), size, time of the last change in milliseconds since
 * 1970, and permission bits. A link is followed unless `follow` is false. */
static bool uni_sys_file_stat(uni_str path, int64_t fd, bool follow, uni_I64s *out, uni_String *err) {
    struct stat st;
    int r;
    if (fd >= 0) {
        r = fstat((int)fd, &st);
    } else if (uni_has_nul(path)) {
        *err = uni_nul_error("read the details of", path);
        return false;
    } else {
        char *p = uni_cpath(path);
        r = follow ? stat(p, &st) : lstat(p, &st);
        free(p);
    }
    if (r != 0) {
        *err = uni_io_error("read the details of", fd >= 0 ? (uni_str){(const uint8_t *)"the file", 8} : path, errno);
        return false;
    }
    out->ptr = (int64_t *)uni_alloc(4 * sizeof(int64_t));
    out->len = out->cap = 4;
    out->ptr[0] = S_ISREG(st.st_mode) ? 0 : S_ISDIR(st.st_mode) ? 1 : S_ISLNK(st.st_mode) ? 2 : 3;
    out->ptr[1] = (int64_t)st.st_size;
    out->ptr[2] = uni_stat_ms(&st);
    out->ptr[3] = (int64_t)(st.st_mode & 07777);
    return true;
}

static bool uni_sys_file_chmod(uni_str path, int64_t mode, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("change the permissions of", path);
        return false;
    }
    char *p = uni_cpath(path);
    int r = chmod(p, (mode_t)mode);
    free(p);
    if (r != 0) {
        *err = uni_io_error("change the permissions of", path, errno);
        return false;
    }
    return true;
}

static bool uni_sys_file_symlink(uni_str target, uni_str link, uni_String *err) {
    if (uni_has_nul(target) || uni_has_nul(link)) {
        *err = uni_nul_error("make the link", uni_has_nul(link) ? link : target);
        return false;
    }
    char *t = uni_cpath(target), *l = uni_cpath(link);
    int r = symlink(t, l);
    free(t);
    free(l);
    if (r != 0) {
        *err = uni_io_error("make the link", link, errno);
        return false;
    }
    return true;
}

/* A target that is not UTF-8 is given with U+FFFD in it. */
static bool uni_sys_file_read_link(uni_str path, uni_String *out, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("read the link", path);
        return false;
    }
    char *p = uni_cpath(path);
    char buf[4096];
    ssize_t n = readlink(p, buf, sizeof buf);
    free(p);
    if (n < 0) {
        *err = uni_io_error("read the link", path, errno);
        return false;
    }
    *out = uni_text_of(buf, (int64_t)n);
    return true;
}

/* The absolute path of `path` with every symbolic link, `.` and `..` resolved (realpath). */
static bool uni_sys_file_real_path(uni_str path, uni_String *out, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("resolve", path);
        return false;
    }
    char *p = uni_cpath(path);
    char *r = realpath(p, NULL);
    int code = errno;
    free(p);
    if (!r) {
        *err = uni_io_error("resolve", path, code);
        return false;
    }
    *out = uni_text_of(r, (int64_t)strlen(r));
    free(r);
    return true;
}

/* A new directory, or an empty file when `dir` is false, named `prefix` and six random
 * characters; gives its path. */
static bool uni_sys_temp_make(uni_str prefix, bool dir, uni_String *out, uni_String *err) {
    if (uni_has_nul(prefix)) {
        *err = uni_nul_error(dir ? "make a temporary directory at" : "make a temporary file at", prefix);
        return false;
    }
    char *t = (char *)uni_alloc((size_t)prefix.len + 7);
    if (prefix.len) memcpy(t, prefix.ptr, (size_t)prefix.len);
    memcpy(t + prefix.len, "XXXXXX", 7);
    bool ok;
    if (dir) {
        ok = mkdtemp(t) != NULL;
    } else {
        int fd = mkstemp(t);
        ok = fd >= 0;
        if (ok) uni_close(fd);
    }
    if (!ok) {
        *err = uni_io_error(dir ? "make a temporary directory at" : "make a temporary file at", prefix, errno);
        free(t);
        return false;
    }
    *out = uni_str_to_string((uni_str){(const uint8_t *)t, (int64_t)strlen(t)});
    free(t);
    return true;
}

/* Closes a file, with the error that only closing finds, such as a full disk on a network file
 * system. */
static bool uni_sys_file_close(int64_t fd, uni_String *err) {
    if (fd >= 0 && uni_close_checked((int)fd) != 0) {
        *err = uni_io_error("write the file", (uni_str){0}, errno);
        return false;
    }
    return true;
}

/* Copies the file `from` to `to` with its permission bits, and gives the number of bytes. A `to`
 * that is `from` itself, or a link to it, is refused, since replacing it would empty it. `to` is
 * replaced as `fs.write_bytes` replaces a file (`uni_replace_begin`), so that it is never seen
 * half copied; a link there is followed. */
static bool uni_sys_file_copy(uni_str from, uni_str to, int64_t *out, uni_String *err) {
    if (uni_has_nul(from) || uni_has_nul(to)) {
        *err = uni_nul_error("copy", uni_has_nul(from) ? from : to);
        return false;
    }
    char *a = uni_cpath(from), *b = uni_cpath(to);
    int in;
    do in = open(a, O_RDONLY | O_CLOEXEC);
    while (in < 0 && errno == EINTR);
    int code = in < 0 ? errno : 0;
    struct stat si, so;
    if (!code && fstat(in, &si) != 0) code = errno;
    if (!code && S_ISDIR(si.st_mode)) code = EISDIR;
    if (code) {
        if (in >= 0) uni_close(in);
        free(a);
        free(b);
        *err = uni_io_error("copy", from, code);
        return false;
    }
    if (stat(b, &so) == 0 && so.st_dev == si.st_dev && so.st_ino == si.st_ino) {
        uni_close(in);
        free(a);
        free(b);
        *err = uni_io_error("copy", from, 0);
        uni_string_push(err, (uni_str){(const uint8_t *)" to \"", 5});
        uni_string_push(err, to);
        const char *r = "\": they are the same file";
        uni_string_push(err, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
        return false;
    }
    char *target = uni_replace_target(b), *tmp = NULL;
    int fd = target ? uni_replace_begin(target, &tmp) : -1;
    bool replacing = fd >= 0;
    if (!replacing) {
        do fd = open(b, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, si.st_mode & 07777);
        while (fd < 0 && errno == EINTR);
    }
    int64_t n = 0;
    if (fd < 0) {
        code = errno;
    } else {
        uint8_t *buf = (uint8_t *)uni_alloc(1 << 20);
        for (;;) {
            ssize_t r = read(in, buf, 1 << 20);
            if (r < 0 && errno == EINTR) continue;
            if (r <= 0) {
                if (r < 0) code = errno;
                break;
            }
            if (!uni_write_all(fd, buf, r)) {
                code = errno;
                break;
            }
            n += r;
        }
        free(buf);
        if (!code && fchmod(fd, si.st_mode & 07777) != 0) code = errno;
        int closed = replacing ? uni_replace_end(fd, tmp, target, code) : uni_close_checked(fd) != 0 ? errno : 0;
        if (!code) code = closed;
    }
    uni_close(in);
    free(target);
    free(a);
    free(b);
    if (code) {
        *err = uni_io_error("copy", from, 0);
        uni_string_push(err, (uni_str){(const uint8_t *)" to \"", 5});
        uni_string_push(err, to);
        uni_string_push(err, (uni_str){(const uint8_t *)"\": ", 3});
        const char *r = uni_errno_text(code);
        uni_string_push(err, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
        return false;
    }
    *out = n;
    return true;
}

/* Removes what the folder open as `dfd` holds, and closes it; `shown` is its path, for messages.
 * Folders are opened by descriptor and never through a link, so a folder replaced by a link
 * while this runs is removed as a link: nothing outside the tree is touched. */
static bool uni_remove_tree_at(int dfd, uni_String *shown, uni_String *err) {
    DIR *d = fdopendir(dfd);
    if (!d) {
        int code = errno;
        uni_close(dfd);
        *err = uni_io_error("remove", uni_as_str(*shown), code);
        return false;
    }
    bool ok = true, removed = true;
    /* Again until nothing is left to remove: a listing changed while it is read may skip names. */
    while (ok && removed) {
        removed = false;
        rewinddir(d);
        struct dirent *e;
        while (ok && (e = readdir(d)) != NULL) {
            const char *name = e->d_name;
            if (strcmp(name, ".") == 0 || strcmp(name, "..") == 0) continue;
            int64_t at = shown->len;
            uni_string_push(shown, (uni_str){(const uint8_t *)"/", 1});
            uni_string_push(shown, (uni_str){(const uint8_t *)name, (int64_t)strlen(name)});
            struct stat st;
            int r;
            if (fstatat(dirfd(d), name, &st, AT_SYMLINK_NOFOLLOW) == 0 && S_ISDIR(st.st_mode)) {
                int sub;
                do sub = openat(dirfd(d), name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
                while (sub < 0 && errno == EINTR);
                if (sub >= 0) {
                    ok = uni_remove_tree_at(sub, shown, err);
                    r = ok ? unlinkat(dirfd(d), name, AT_REMOVEDIR) : 0;
                } else {
                    /* No longer a folder: a link put in its place. */
                    r = errno == ELOOP || errno == ENOTDIR ? unlinkat(dirfd(d), name, 0) : -1;
                }
            } else {
                r = unlinkat(dirfd(d), name, 0);
            }
            if (ok && r != 0 && errno != ENOENT) {
                *err = uni_io_error("remove", uni_as_str(*shown), errno);
                ok = false;
            }
            removed = removed || r == 0;
            if (ok) shown->len = at;
        }
    }
    closedir(d);
    return ok;
}

/* Removes a file, or a folder and everything in it; links are removed, not followed. A path that
 * is not there is not an error. */
static bool uni_sys_file_remove_all(uni_str path, uni_String *err) {
    if (uni_has_nul(path)) {
        *err = uni_nul_error("remove", path);
        return false;
    }
    char *p = uni_cpath(path);
    struct stat st;
    bool ok = true;
    int code = 0;
    if (lstat(p, &st) != 0) {
        if (errno != ENOENT) code = errno;
    } else if (S_ISDIR(st.st_mode)) {
        int fd;
        do fd = open(p, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        while (fd < 0 && errno == EINTR);
        if (fd >= 0) {
            uni_String shown = uni_str_to_string(path);
            ok = uni_remove_tree_at(fd, &shown, err);
            uni_string_drop(&shown);
            if (ok && rmdir(p) != 0 && errno != ENOENT) code = errno;
        } else if (errno == ELOOP || errno == ENOTDIR) {
            if (unlink(p) != 0 && errno != ENOENT) code = errno;
        } else if (errno != ENOENT) {
            code = errno;
        }
    } else if (unlink(p) != 0 && errno != ENOENT) {
        code = errno;
    }
    free(p);
    if (code) {
        *err = uni_io_error("remove", path, code);
        ok = false;
    }
    return ok;
}

static int64_t uni_sys_pid(void) {
    return (int64_t)getpid();
}

/* ---------- signals, for the `signal` module ---------- */

/* A listener is a pipe. The handler writes the number of each signal that arrives to the pipe of
 * every listener for it, and the program reads it there like any other pipe, so it can wait for
 * a signal in the event loop's `poll()` or on a thread. Slots hold a write end plus one, 0 when
 * free; the handler only reads them. */
#define UNI_SIG_COUNT 65
#define UNI_SIG_SLOTS 16
UNI_GLOBAL int uni_sig_fds[UNI_SIG_COUNT][UNI_SIG_SLOTS];
UNI_GLOBAL pthread_mutex_t uni_sig_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);

static void uni_sig_handler(int sig) {
    int saved = errno;
    if (sig > 0 && sig < UNI_SIG_COUNT) {
        for (int i = 0; i < UNI_SIG_SLOTS; i++) {
            int fd = __atomic_load_n(&uni_sig_fds[sig][i], __ATOMIC_ACQUIRE);
            if (fd > 0) {
                uint8_t b = (uint8_t)sig;
                ssize_t r = write(fd - 1, &b, 1);
                (void)r;
            }
        }
    }
    errno = saved;
}

/* The system's number for each signal the module names, in the order of its `Signal` enum. */
static int64_t uni_sys_signal_number(int64_t which) {
    switch (which) {
    case 0: return SIGINT;
    case 1: return SIGTERM;
    case 2: return SIGHUP;
    case 3: return SIGQUIT;
    case 4: return SIGUSR1;
    case 5: return SIGUSR2;
    case 6: return SIGWINCH;
    case 7: return SIGALRM;
    }
    return 0;
}

/* A new listener: the two ends of its pipe, neither of them blocking. */
static bool uni_sys_signal_listen(uni_I64s *out, uni_String *err) {
    int p[2];
    if (!uni_pipe_open(p)) {
        *err = uni_io_error("listen for signals", (uni_str){0}, errno);
        return false;
    }
    fcntl(p[0], F_SETFL, fcntl(p[0], F_GETFL) | O_NONBLOCK);
    fcntl(p[1], F_SETFL, fcntl(p[1], F_GETFL) | O_NONBLOCK);
    out->ptr = (int64_t *)uni_alloc(2 * sizeof(int64_t));
    out->len = out->cap = 2;
    out->ptr[0] = p[0];
    out->ptr[1] = p[1];
    return true;
}

/* Catches signal `sig` from now on and tells the listener whose pipe `wfd` writes to. */
static bool uni_sys_signal_add(int64_t wfd, int64_t sig, uni_String *err) {
    if (sig <= 0 || sig >= UNI_SIG_COUNT || sig == SIGKILL || sig == SIGSTOP) {
        *err = uni_io_error("listen for that signal", (uni_str){0}, EINVAL);
        return false;
    }
    pthread_mutex_lock(&uni_sig_mu);
    int free_slot = -1;
    bool any = false;
    for (int i = 0; i < UNI_SIG_SLOTS; i++) {
        int fd = uni_sig_fds[sig][i];
        if (fd == wfd + 1) {
            pthread_mutex_unlock(&uni_sig_mu);
            return true;
        }
        if (fd == 0 && free_slot < 0) free_slot = i;
        if (fd != 0) any = true;
    }
    if (free_slot < 0) {
        pthread_mutex_unlock(&uni_sig_mu);
        *err = uni_io_error("listen for the signal", (uni_str){0}, EMFILE);
        return false;
    }
    __atomic_store_n(&uni_sig_fds[sig][free_slot], (int)wfd + 1, __ATOMIC_RELEASE);
    if (!any) {
        struct sigaction sa;
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = uni_sig_handler;
        sigemptyset(&sa.sa_mask);
        sa.sa_flags = SA_RESTART;
        sigaction((int)sig, &sa, NULL);
    }
    pthread_mutex_unlock(&uni_sig_mu);
    return true;
}

/* Stops a listener: a signal no other listener wants goes back to what the system does with it
 * by default, and the ends of its pipe given are closed. `Listener.close` closes the write end
 * alone, which wakes every read waiting at the read end with the end of the pipe; the read end
 * is closed with the last copy of the listener, so that no read waits on a descriptor that has
 * become another file's. */
static void uni_sys_signal_close(int64_t rfd, int64_t wfd) {
    pthread_mutex_lock(&uni_sig_mu);
    for (int s = 1; s < UNI_SIG_COUNT && wfd >= 0; s++) {
        bool had = false, left = false;
        for (int i = 0; i < UNI_SIG_SLOTS; i++) {
            if (uni_sig_fds[s][i] == wfd + 1) {
                __atomic_store_n(&uni_sig_fds[s][i], 0, __ATOMIC_RELEASE);
                had = true;
            } else if (uni_sig_fds[s][i] != 0) {
                left = true;
            }
        }
        if (had && !left) signal(s, SIG_DFL);
    }
    pthread_mutex_unlock(&uni_sig_mu);
    if (rfd >= 0) uni_close((int)rfd);
    if (wfd >= 0) uni_close((int)wfd);
}

/* The next signal waiting at a listener, or 0; does not wait. */
static int64_t uni_sys_signal_poll(int64_t rfd) {
    uint8_t b;
    ssize_t n;
    do n = read((int)rfd, &b, 1);
    while (n < 0 && errno == EINTR);
    return n == 1 ? (int64_t)b : 0;
}

/* `how`: 0 what the system does by default, 1 ignore it. A signal a listener catches is left
 * as it is. */
static void uni_sys_signal_set(int64_t sig, int64_t how) {
    if (sig <= 0 || sig >= UNI_SIG_COUNT || sig == SIGKILL || sig == SIGSTOP) return;
    pthread_mutex_lock(&uni_sig_mu);
    bool caught = false;
    for (int i = 0; i < UNI_SIG_SLOTS; i++) caught = caught || uni_sig_fds[sig][i] != 0;
    if (!caught) signal((int)sig, how == 1 ? SIG_IGN : SIG_DFL);
    pthread_mutex_unlock(&uni_sig_mu);
}

static bool uni_sys_signal_send(int64_t pid, int64_t sig, uni_String *err) {
    if (pid <= 0 || kill((pid_t)pid, (int)sig) != 0) {
        *err = uni_proc_error("signal", pid, pid <= 0 ? ESRCH : errno);
        return false;
    }
    return true;
}

/* ---------- watching files and folders (`watch`): inotify on Linux, FSEvents on macOS ----------
 *
 * A watcher gathers what changed as records, which `watch` in Uni reads, coalesces and gives
 * out: a kind byte (`C` created, `M` modified, `D` removed, `R` renamed, `O` overflow: rescan),
 * `1` for a folder or `0`, then the path and a NUL byte; a rename has its old path first and
 * then its new one, each ending in NUL. Paths start with the path the watcher was opened
 * with.
 *
 * The event loop waits on one descriptor per watcher: on Linux an epoll descriptor holding
 * the inotify descriptor and an eventfd, on macOS the read end of a pipe that FSEvents' thread
 * writes a byte to. Closing makes it readable for good, so every operation still waiting wakes
 * and finds the watcher closed. Each waiting operation holds a reference, and the watcher is
 * freed with the last one. */
#if defined(__linux__)
#include <sys/eventfd.h>
#include <sys/inotify.h>
#endif
#if defined(__APPLE__)
#include <dispatch/dispatch.h>
#include <limits.h>
#endif

typedef struct uni_watch {
    pthread_mutex_t mu;
    int fd;           /* what the loop waits on */
    int refs;         /* the Uni value's, and one for each operation waiting */
    bool closed;
    bool recursive;
    bool overflowed;  /* the queue was full: it holds one `O` record until taken */
    char *dir;        /* the folder watched, for the system */
    char *shown;      /* how event paths start: the path given, or its folder for a file */
    char *only;       /* watching one file: its name in `dir`; NULL for a folder */
    uni_String queue; /* records not yet taken */
#if defined(__linux__)
    int inotify, wake;
    struct uni_wd {
        int wd;
        char *path;   /* as shown */
    } *wds;
    int64_t nwds, capwds;
#endif
#if defined(__APPLE__)
    int wake;         /* the pipe's write end */
    void *stream;
    dispatch_queue_t q;
    char *real;       /* `dir` with links resolved, as FSEvents names paths */
    size_t real_len;
    struct timespec start;       /* when the stream started */
    struct uni_fse_seen *seen;   /* the paths reported, by their real path (a hash table) */
    size_t seen_cap, seen_used;
    struct uni_fse_away {        /* files seen moving away lately, whose new name may come later */
        uint64_t ino;            /* 0: an empty slot */
        char *path;              /* the last real path it had */
        bool made;               /* flagged "created" there, and not reported */
        struct timespec at;
    } away[16];
    int away_next;
#endif
} uni_watch;

/* The most that waits to be taken, in bytes (`UNI_WATCH_QUEUE_MAX` sets it, for the tests). Past
 * it what waits is dropped for one `O` record for the root, as when the system's own queue
 * overflows, until it is taken: changes that come faster than the program takes them do not
 * fill the memory (macOS has no limit of its own). */
UNI_GLOBAL int64_t uni_watch_max;

static void uni_watch_push(uni_watch *w, char kind, bool is_dir, const char *path, const char *to) {
    if (w->overflowed) return;
    int64_t max = __atomic_load_n(&uni_watch_max, __ATOMIC_RELAXED);
    if (!max) {
        const char *e = getenv("UNI_WATCH_QUEUE_MAX");
        max = e && atoll(e) > 0 ? atoll(e) : (int64_t)8 << 20;
        __atomic_store_n(&uni_watch_max, max, __ATOMIC_RELAXED);
    }
    if (w->queue.len + 4 + (int64_t)strlen(path) + (to ? (int64_t)strlen(to) : 0) > max) {
        const char *root = w->only ? w->dir : w->shown;
        w->queue.len = 0;
        w->overflowed = true;
        uni_string_push_bytes(&w->queue, "O1", 2);
        uni_string_push_bytes(&w->queue, root, (int64_t)strlen(root) + 1);
        return;
    }
    char head[2] = {kind, is_dir ? '1' : '0'};
    uni_string_push_bytes(&w->queue, head, 2);
    uni_string_push_bytes(&w->queue, path, (int64_t)strlen(path) + 1);
    if (to) uni_string_push_bytes(&w->queue, to, (int64_t)strlen(to) + 1);
}

/* `base/name`, or `name` when `base` is empty. */
static char *uni_watch_join(const char *base, const char *name) {
    size_t b = strlen(base), n = strlen(name);
    char *p = (char *)uni_alloc(b + n + 2);
    size_t at = 0;
    if (b) {
        memcpy(p, base, b);
        at = b;
        if (base[b - 1] != '/') p[at++] = '/';
    }
    memcpy(p + at, name, n);
    p[at + n] = 0;
    return p;
}

static void uni_watch_ref(uni_watch *w) {
    pthread_mutex_lock(&w->mu);
    w->refs++;
    pthread_mutex_unlock(&w->mu);
}

static void uni_watch_free(uni_watch *w);

static void uni_watch_unref(uni_watch *w) {
    pthread_mutex_lock(&w->mu);
    bool last = --w->refs == 0;
    pthread_mutex_unlock(&w->mu);
    if (last) uni_watch_free(w);
}

#if defined(__linux__)
#define UNI_WATCH_MASK (IN_CREATE | IN_DELETE | IN_MODIFY | IN_ATTRIB | IN_MOVED_FROM | IN_MOVED_TO | IN_DELETE_SELF | IN_MOVE_SELF | IN_ONLYDIR | IN_DONT_FOLLOW | IN_EXCL_UNLINK)

static const char *uni_watch_path_of(uni_watch *w, int wd) {
    for (int64_t i = 0; i < w->nwds; i++)
        if (w->wds[i].wd == wd) return w->wds[i].path;
    return NULL;
}

/* Watches the folder `real` (shown as `shown`); 0 or an errno. */
static int uni_watch_add(uni_watch *w, const char *real, const char *shown) {
    int wd = inotify_add_watch(w->inotify, real, UNI_WATCH_MASK);
    if (wd < 0) return errno;
    for (int64_t i = 0; i < w->nwds; i++) {
        if (w->wds[i].wd == wd) {
            free(w->wds[i].path);
            w->wds[i].path = uni_watch_join("", shown);
            return 0;
        }
    }
    if (w->nwds == w->capwds) uni_grow((void **)&w->wds, &w->capwds, w->nwds + 1, sizeof *w->wds);
    w->wds[w->nwds].wd = wd;
    w->wds[w->nwds].path = uni_watch_join("", shown);
    w->nwds++;
    return 0;
}

/* Watches a folder and every folder under it. With `report`, what is already inside is
 * reported as created: a folder made a moment ago may have been filled before its watch was
 * added. The first error is kept in `*code`; the rest of the tree is still watched. */
static void uni_watch_add_tree(uni_watch *w, const char *path, bool report, int *code) {
    int e = uni_watch_add(w, path, path);
    if (e) {
        if (!*code) *code = e;
        return;
    }
    DIR *d = opendir(path);
    if (!d) return;
    struct dirent *ent;
    while ((ent = readdir(d))) {
        if (!strcmp(ent->d_name, ".") || !strcmp(ent->d_name, "..")) continue;
        char *child = uni_watch_join(path, ent->d_name);
        bool is_dir = ent->d_type == DT_DIR;
        if (ent->d_type == DT_UNKNOWN) {
            struct stat st;
            is_dir = lstat(child, &st) == 0 && S_ISDIR(st.st_mode);
        }
        if (report) uni_watch_push(w, 'C', is_dir, child, NULL);
        if (is_dir) uni_watch_add_tree(w, child, report, code);
        free(child);
    }
    closedir(d);
}

/* Stops watching `path` and everything under it: it left the tree. */
static void uni_watch_forget(uni_watch *w, const char *path) {
    size_t n = strlen(path);
    for (int64_t i = 0; i < w->nwds; i++) {
        const char *p = w->wds[i].path;
        if (!strncmp(p, path, n) && (p[n] == 0 || p[n] == '/')) inotify_rm_watch(w->inotify, w->wds[i].wd);
    }
}

/* A folder in the tree was renamed within it: the watches under it take the new name. */
static void uni_watch_rename(uni_watch *w, const char *from, const char *to) {
    size_t n = strlen(from);
    for (int64_t i = 0; i < w->nwds; i++) {
        char *p = w->wds[i].path;
        if (!strncmp(p, from, n) && (p[n] == 0 || p[n] == '/')) {
            char *q = uni_watch_join(to, p[n] ? p + n + 1 : "");
            if (!p[n]) q[strlen(to)] = 0;
            free(p);
            w->wds[i].path = q;
        }
    }
}

/* Whether a watcher of one file cares about `name` in the watched folder. */
static bool uni_watch_wants(uni_watch *w, const char *dir, const char *name) {
    return !w->only || (!strcmp(dir, w->shown) && !strcmp(name, w->only));
}

/* Turns what inotify has into records. Called with the lock held. */
UNI_GLOBAL _Thread_local char uni_watch_buf[65536] __attribute__((aligned(8)));

static void uni_watch_pump(uni_watch *w) {
    char *buf = uni_watch_buf;
    for (;;) {
        ssize_t n = read(w->inotify, buf, sizeof uni_watch_buf);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return;
        for (char *p = buf; p < buf + n;) {
            struct inotify_event *ev = (struct inotify_event *)p;
            p += sizeof *ev + ev->len;
            uint32_t m = ev->mask;
            if (m & IN_Q_OVERFLOW) {
                uni_watch_push(w, 'O', true, w->only ? w->dir : w->shown, NULL);
                continue;
            }
            if (m & IN_IGNORED) {
                for (int64_t i = 0; i < w->nwds; i++) {
                    if (w->wds[i].wd == ev->wd) {
                        free(w->wds[i].path);
                        w->wds[i] = w->wds[--w->nwds];
                        break;
                    }
                }
                continue;
            }
            const char *dir = uni_watch_path_of(w, ev->wd);
            if (!dir || !m) continue;
            if (ev->len == 0 || !ev->name[0]) {
                /* The folder itself; a folder under the root is reported by its parent. */
                if ((m & (IN_DELETE_SELF | IN_MOVE_SELF)) && !w->only && !strcmp(dir, w->shown)) uni_watch_push(w, 'D', true, w->shown, NULL);
                continue;
            }
            bool is_dir = (m & IN_ISDIR) != 0;
            char *full = uni_watch_join(dir, ev->name);
            if (m & IN_MOVED_FROM) {
                /* Its other half, when it follows in the same read. */
                struct inotify_event *to = NULL;
                for (char *q = p; q < buf + n;) {
                    struct inotify_event *e2 = (struct inotify_event *)q;
                    q += sizeof *e2 + e2->len;
                    if ((e2->mask & IN_MOVED_TO) && e2->cookie == ev->cookie) {
                        to = e2;
                        break;
                    }
                }
                const char *to_dir = to ? uni_watch_path_of(w, to->wd) : NULL;
                if (to && to_dir) {
                    char *full2 = uni_watch_join(to_dir, to->name);
                    to->mask = 0;
                    /* Watching one file, only its side of the rename counts. */
                    bool from_ok = uni_watch_wants(w, dir, ev->name), to_ok = uni_watch_wants(w, to_dir, to->name);
                    if (from_ok && to_ok) uni_watch_push(w, 'R', is_dir, full, full2);
                    else if (from_ok) uni_watch_push(w, 'D', is_dir, full, NULL);
                    else if (to_ok) uni_watch_push(w, 'C', is_dir, full2, NULL);
                    if (is_dir && w->recursive) uni_watch_rename(w, full, full2);
                    free(full2);
                } else {
                    if (uni_watch_wants(w, dir, ev->name)) uni_watch_push(w, 'D', is_dir, full, NULL);
                    if (is_dir) uni_watch_forget(w, full);
                }
            } else if (uni_watch_wants(w, dir, ev->name)) {
                if (m & IN_CREATE) {
                    uni_watch_push(w, 'C', is_dir, full, NULL);
                    if (is_dir && w->recursive) {
                        int code = 0;
                        uni_watch_add_tree(w, full, true, &code);
                        if (code == ENOSPC || code == ENOMEM) uni_watch_push(w, 'O', true, full, NULL);
                    }
                } else if (m & IN_MOVED_TO) {
                    uni_watch_push(w, 'C', is_dir, full, NULL);
                    if (is_dir && w->recursive) {
                        int code = 0;
                        uni_watch_add_tree(w, full, false, &code);
                        if (code == ENOSPC || code == ENOMEM) uni_watch_push(w, 'O', true, full, NULL);
                    }
                } else if (m & IN_DELETE) {
                    uni_watch_push(w, 'D', is_dir, full, NULL);
                } else if (m & (IN_MODIFY | IN_ATTRIB)) {
                    uni_watch_push(w, 'M', is_dir, full, NULL);
                }
            }
            free(full);
        }
    }
}

static bool uni_watch_start(uni_watch *w, uni_str path, uni_String *err) {
    w->inotify = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    w->wake = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
    w->fd = epoll_create1(EPOLL_CLOEXEC);
    if (w->inotify < 0 || w->wake < 0 || w->fd < 0) {
        *err = uni_io_error("watch", path, errno);
        return false;
    }
    struct epoll_event ev = {0};
    ev.events = EPOLLIN;
    ev.data.fd = w->inotify;
    epoll_ctl(w->fd, EPOLL_CTL_ADD, w->inotify, &ev);
    ev.data.fd = w->wake;
    epoll_ctl(w->fd, EPOLL_CTL_ADD, w->wake, &ev);
    int code = 0;
    if (w->only) code = uni_watch_add(w, w->dir, w->shown);
    else if (w->recursive) uni_watch_add_tree(w, w->dir, false, &code);
    else code = uni_watch_add(w, w->dir, w->shown);
    if (code) {
        *err = uni_io_error("watch", path, code);
        return false;
    }
    uni_string_drop(&w->queue);
    w->queue = (uni_String){0};
    return true;
}

static void uni_watch_wake(uni_watch *w) {
    uint64_t one = 1;
    if (w->wake >= 0) {
        ssize_t r = write(w->wake, &one, sizeof one);
        (void)r;
    }
}

static void uni_watch_stop(uni_watch *w) {
    (void)w;
}

static void uni_watch_release(uni_watch *w) {
    if (w->inotify >= 0) close(w->inotify);
    if (w->wake >= 0) close(w->wake);
    for (int64_t i = 0; i < w->nwds; i++) free(w->wds[i].path);
    free(w->wds);
}
#elif defined(__APPLE__)
/* FSEvents, from CoreServices, loaded when first needed so that programs that do not watch do
 * not link it. Only what is used is declared, as Apple's headers declare it. */
typedef struct {
    long version;
    void *info;
    const void *(*retain)(const void *);
    void (*release)(const void *);
    void *(*copy_description)(const void *);
} uni_fse_context;

typedef void (*uni_fse_callback)(const void *stream, void *info, size_t n, void *paths, const uint32_t flags[], const uint64_t ids[]);

UNI_GLOBAL struct uni_fse_api {
    const char *problem;
    void *(*FSEventStreamCreate)(const void *, uni_fse_callback, uni_fse_context *, const void *, uint64_t, double, uint32_t);
    void (*FSEventStreamSetDispatchQueue)(void *, dispatch_queue_t);
    unsigned char (*FSEventStreamStart)(void *);
    void (*FSEventStreamStop)(void *);
    void (*FSEventStreamInvalidate)(void *);
    void (*FSEventStreamRelease)(void *);
    const void *(*CFStringCreateWithFileSystemRepresentation)(const void *, const char *);
    const void *(*CFArrayCreate)(const void *, const void **, long, const void *);
    const void *(*CFArrayGetValueAtIndex)(const void *, long);
    const void *(*CFDictionaryGetValue)(const void *, const void *);
    unsigned char (*CFStringGetFileSystemRepresentation)(const void *, char *, long);
    long (*CFStringGetMaximumSizeOfFileSystemRepresentation)(const void *);
    unsigned char (*CFNumberGetValue)(const void *, long, void *);
    void (*CFRelease)(const void *);
    const void *kCFTypeArrayCallBacks;
    /* The keys of an event's extended data: its path, and its file's inode. */
    const void *path_key, *file_id_key;
} uni_fse;

UNI_GLOBAL pthread_once_t uni_fse_once UNI_INIT(PTHREAD_ONCE_INIT);

static void uni_fse_load_once(void) {
    void *cs = dlopen("/System/Library/Frameworks/CoreServices.framework/CoreServices", RTLD_NOW | RTLD_LOCAL);
    void *cf = dlopen("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation", RTLD_NOW | RTLD_LOCAL);
    if (!cs || !cf) {
#ifdef UNI_IOS
        uni_fse.problem = "watching files is not available on an iOS device yet: it has no FSEvents";
#else
        uni_fse.problem = "the CoreServices framework could not be loaded";
#endif
        return;
    }
    bool ok = true;
#define UNI_FSE_SYM(h, name) ok = ((*(void **)&uni_fse.name = dlsym(h, #name)) != NULL) && ok
    UNI_FSE_SYM(cs, FSEventStreamCreate);
    UNI_FSE_SYM(cs, FSEventStreamSetDispatchQueue);
    UNI_FSE_SYM(cs, FSEventStreamStart);
    UNI_FSE_SYM(cs, FSEventStreamStop);
    UNI_FSE_SYM(cs, FSEventStreamInvalidate);
    UNI_FSE_SYM(cs, FSEventStreamRelease);
    UNI_FSE_SYM(cf, CFStringCreateWithFileSystemRepresentation);
    UNI_FSE_SYM(cf, CFArrayCreate);
    UNI_FSE_SYM(cf, CFArrayGetValueAtIndex);
    UNI_FSE_SYM(cf, CFDictionaryGetValue);
    UNI_FSE_SYM(cf, CFStringGetFileSystemRepresentation);
    UNI_FSE_SYM(cf, CFStringGetMaximumSizeOfFileSystemRepresentation);
    UNI_FSE_SYM(cf, CFNumberGetValue);
    UNI_FSE_SYM(cf, CFRelease);
#undef UNI_FSE_SYM
    uni_fse.kCFTypeArrayCallBacks = dlsym(cf, "kCFTypeArrayCallBacks");
    if (!ok || !uni_fse.kCFTypeArrayCallBacks) {
#ifdef UNI_IOS
        uni_fse.problem = "watching files is not available on an iOS device yet: it has no FSEvents";
#else
        uni_fse.problem = "the CoreServices framework has no FSEvents";
#endif
        return;
    }
    /* kFSEventStreamEventExtendedDataPathKey and kFSEventStreamEventExtendedFileIDKey, which
     * the headers define as these strings; kept for the life of the process. */
    uni_fse.path_key = uni_fse.CFStringCreateWithFileSystemRepresentation(NULL, "path");
    uni_fse.file_id_key = uni_fse.CFStringCreateWithFileSystemRepresentation(NULL, "fileID");
}

enum {
    UNI_FSE_MUST_SCAN = 0x1,
    UNI_FSE_USER_DROPPED = 0x2,
    UNI_FSE_KERNEL_DROPPED = 0x4,
    UNI_FSE_ROOT_CHANGED = 0x20,
    UNI_FSE_CREATED = 0x100,
    UNI_FSE_REMOVED = 0x200,
    UNI_FSE_META = 0x400,
    UNI_FSE_RENAMED = 0x800,
    UNI_FSE_MODIFIED = 0x1000,
    UNI_FSE_FINDER = 0x2000,
    UNI_FSE_OWNER = 0x4000,
    UNI_FSE_XATTR = 0x8000,
    UNI_FSE_IS_DIR = 0x20000,
};

/* An FSEvents path as shown: `shown` and the part after `real`; NULL when it is outside the
 * watch, or deeper than a watcher that is not recursive looks. */
static char *uni_fse_shown(uni_watch *w, const char *p) {
    size_t n = w->real_len;
    if (strncmp(p, w->real, n) || (p[n] && p[n] != '/')) return NULL;
    const char *rel = p + n;
    while (*rel == '/') rel++;
    size_t len = strlen(rel);
    while (len && rel[len - 1] == '/') len--;
    char *r = (char *)uni_alloc(len + 1);
    memcpy(r, rel, len);
    r[len] = 0;
    if (w->only ? strcmp(r, w->only) != 0 : (!w->recursive && strchr(r, '/'))) {
        free(r);
        return NULL;
    }
    char *out = len ? uni_watch_join(w->shown, r) : uni_watch_join("", w->shown);
    free(r);
    return out;
}

/* FSEvents gives a path and flags that gather what happened to it lately: a file made and then
 * written is still "created" on the next event about it, one that came by a rename is still
 * "renamed", and events from just before the stream started may come after it did. So each
 * event is decided by what is on disk now and what this watcher reported before, as inotify's
 * are by what it saw:
 *
 * - The paths reported and their files (inodes) are remembered. A path that still has its
 *   file was modified, whatever its flags; one with another file was replaced: by a file that
 *   came by a rename, or removed and made again.
 * - A path not reported before was created if its file was born after the stream started (or
 *   came by a rename since), modified if it changed since, and otherwise changed before the
 *   stream started: nothing.
 * - A path that is gone was removed if it was reported, or if its folder changed since the
 *   stream started. One made and removed (or moved away) before it was reported is nothing.
 * - A file's renames are the events with its inode, in their order: from the first path
 *   through each next one, as inotify's halves of each move are. A file made, renamed (perhaps
 *   more than once, as `fs.write_text` and then a rename do) and removed or kept is so made
 *   whole again; one renamed before the stream started, whose events came after, is not.
 *
 * Whether a file came by a rename is told by its times, not its flags: a rename changes its
 * ctime and not its mtime, so a ctime past the mtime is a rename (or a change of attributes)
 * since it was last written. */
typedef struct uni_fse_seen {
    char *path; /* NULL: free; UNI_FSE_GONE: was used */
    uint64_t ino;
} uni_fse_seen;

#define UNI_FSE_GONE ((char *)1)

/* The slot of `p`, or where it would go. */
static size_t uni_fse_slot(uni_watch *w, const char *p, bool *found) {
    uint64_t h = 1469598103934665603ull;
    for (const char *c = p; *c; c++) h = (h ^ (uint8_t)*c) * 1099511628211ull;
    size_t mask = w->seen_cap - 1, i = (size_t)h & mask, free_at = SIZE_MAX;
    for (;;) {
        char *k = w->seen[i].path;
        if (!k) {
            *found = false;
            return free_at != SIZE_MAX ? free_at : i;
        }
        if (k == UNI_FSE_GONE) {
            if (free_at == SIZE_MAX) free_at = i;
        } else if (!strcmp(k, p)) {
            *found = true;
            return i;
        }
        i = (i + 1) & mask;
    }
}

static bool uni_fse_known(uni_watch *w, const char *p, uint64_t *ino) {
    if (!w->seen_cap) return false;
    bool found;
    size_t i = uni_fse_slot(w, p, &found);
    if (found) *ino = w->seen[i].ino;
    return found;
}

static void uni_fse_remember(uni_watch *w, const char *p, uint64_t ino) {
    if ((w->seen_used + 1) * 4 > w->seen_cap * 3) {
        /* Rebuilt with room for twice what is live, which drops the slots of forgotten paths. */
        uni_fse_seen *old = w->seen;
        size_t old_cap = w->seen_cap, live = 0;
        for (size_t j = 0; j < old_cap; j++) live += old[j].path && old[j].path != UNI_FSE_GONE;
        size_t cap = 64;
        while (cap < (live + 1) * 2) cap *= 2;
        w->seen = (uni_fse_seen *)uni_alloc_zeroed(cap, sizeof *w->seen);
        w->seen_cap = cap;
        w->seen_used = live;
        for (size_t j = 0; j < old_cap; j++) {
            if (!old[j].path || old[j].path == UNI_FSE_GONE) continue;
            bool found;
            w->seen[uni_fse_slot(w, old[j].path, &found)] = old[j];
        }
        free(old);
    }
    bool found;
    size_t i = uni_fse_slot(w, p, &found);
    if (!found) {
        if (!w->seen[i].path) w->seen_used++;
        w->seen[i].path = uni_watch_join("", p);
    }
    w->seen[i].ino = ino;
}

static void uni_fse_forget(uni_watch *w, const char *p) {
    if (!w->seen_cap) return;
    bool found;
    size_t i = uni_fse_slot(w, p, &found);
    if (found) {
        free(w->seen[i].path);
        w->seen[i].path = UNI_FSE_GONE;
    }
}

static bool uni_fse_since_start(uni_watch *w, struct timespec t) {
    return t.tv_sec > w->start.tv_sec || (t.tv_sec == w->start.tv_sec && t.tv_nsec >= w->start.tv_nsec);
}

/* Whether the folder of `p` changed since the stream started, as removing from it does. */
static bool uni_fse_parent_changed(uni_watch *w, const char *p) {
    const char *slash = strrchr(p, '/');
    if (!slash) return true;
    size_t n = slash == p ? 1 : (size_t)(slash - p);
    char *dir = (char *)uni_alloc(n + 1);
    memcpy(dir, p, n);
    dir[n] = 0;
    struct stat st;
    bool changed = lstat(dir, &st) != 0 || uni_fse_since_start(w, st.st_mtimespec);
    free(dir);
    return changed;
}

static bool uni_fse_later(struct timespec a, struct timespec b) {
    return a.tv_sec > b.tv_sec || (a.tv_sec == b.tv_sec && a.tv_nsec > b.tv_nsec);
}

/* One path that exists, with what is on disk: `moved_in` when its file came by a rename whose
 * other half is outside the watch, or not seen. */
static bool uni_fse_present(uni_watch *w, const char *p, const char *shown, const struct stat *st, bool moved_in) {
    bool is_dir = S_ISDIR(st->st_mode);
    uint64_t was;
    bool known = uni_fse_known(w, p, &was);
    uni_fse_remember(w, p, (uint64_t)st->st_ino);
    if (known && was == (uint64_t)st->st_ino) {
        uni_watch_push(w, 'M', is_dir, shown, NULL);
    } else if (known) {
        /* Another file at the path: moved over it, or removed and made again. */
        if (!moved_in) uni_watch_push(w, 'D', is_dir, shown, NULL);
        uni_watch_push(w, 'C', is_dir, shown, NULL);
    } else if (!uni_fse_since_start(w, st->st_ctimespec)) {
        /* Nothing about it changed since the stream started: an event from before. */
        return false;
    } else if (moved_in || uni_fse_since_start(w, st->st_birthtimespec)) {
        uni_watch_push(w, 'C', is_dir, shown, NULL);
    } else {
        uni_watch_push(w, 'M', is_dir, shown, NULL);
    }
    return true;
}

/* One path that is gone. */
static bool uni_fse_absent(uni_watch *w, const char *p, const char *shown, uint32_t f) {
    bool is_dir = (f & UNI_FSE_IS_DIR) != 0;
    uint64_t was;
    if (uni_fse_known(w, p, &was)) {
        uni_fse_forget(w, p);
    } else if ((f & UNI_FSE_CREATED) || !uni_fse_parent_changed(w, p)) {
        /* Made and gone before it was reported, or gone before the stream started. */
        return false;
    }
    uni_watch_push(w, 'D', is_dir, shown, NULL);
    return true;
}

/* An FSEvents path as shown, or NULL when it is outside the watch or is the folder watched,
 * whose changes are its entries'. */
static char *uni_fse_shown_entry(uni_watch *w, const char *p) {
    char *shown = uni_fse_shown(w, p);
    if (shown && !w->only && !strcmp(shown, w->shown)) {
        free(shown);
        shown = NULL;
    }
    return shown;
}

/* Notes that the file `ino` moved away from `p`, for its new name if it comes in a later call:
 * the two halves of a move may be given apart. A note is kept for a second. */
static void uni_fse_note_away(uni_watch *w, uint64_t ino, const char *p, bool made) {
    if (!ino) return;
    struct uni_fse_away *a = &w->away[w->away_next];
    w->away_next = (w->away_next + 1) % 16;
    free(a->path);
    a->ino = ino;
    a->path = uni_watch_join("", p);
    a->made = made;
    clock_gettime(CLOCK_MONOTONIC, &a->at);
}

/* The note about the file `ino` moving away, taken: its path (the caller's to free), and
 * whether it was flagged "created" there. NULL without one. */
static char *uni_fse_take_away(uni_watch *w, uint64_t ino, bool *made) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    for (int i = 0; i < 16 && ino; i++) {
        struct uni_fse_away *a = &w->away[i];
        if (a->ino != ino) continue;
        a->ino = 0;
        char *p = a->path;
        a->path = NULL;
        if ((now.tv_sec - a->at.tv_sec) * 1000000000LL + (now.tv_nsec - a->at.tv_nsec) > 1000000000LL) {
            free(p);
            return NULL;
        }
        *made = a->made;
        return p;
    }
    return NULL;
}

/* A file renamed from path to path, `names[0]` to `names[k - 1]` (k >= 2), with the flags of
 * its first and last events, given as inotify would give them: made at the first path if it
 * was made since the stream started, each move (or a move out of the watch, or into it), and
 * removed if its last path is gone. `away` is 1 when the first name is a note of a file moved
 * away that was flagged "created" there, 0 for one that was not, -1 when it is an event's. */
static bool uni_fse_moved(uni_watch *w, const char **names, size_t k, uint32_t first_flags, uint32_t last_flags, uint64_t ino, int away) {
    const char *first = names[0], *last = names[k - 1];
    struct stat st;
    bool exists = lstat(last, &st) == 0 && (uint64_t)st.st_ino == ino;
    bool is_dir = exists ? S_ISDIR(st.st_mode) : (last_flags & UNI_FSE_IS_DIR) != 0;
    uint64_t was;
    /* A file noted moving away was reported gone from its first name, unless it was flagged
     * "created" there, so the move from there is still to be given. */
    bool known = away >= 0 ? away == 0 : uni_fse_known(w, first, &was);
    bool created = away >= 0 ? away == 1 : (first_flags & UNI_FSE_CREATED) != 0;
    /* Whether the file was made since the stream started, and whether it moved since. */
    bool made, since;
    if (away >= 0) {
        made = away == 1;
        since = true;
    } else if (exists) {
        made = !known && uni_fse_since_start(w, st.st_birthtimespec);
        /* One still flagged "created" but made before the start was made just before it, and
         * moved then too: a rename does not tell itself from a change of attributes by the
         * times, so that it changed since says no more. */
        since = known || made || (!created && uni_fse_since_start(w, st.st_ctimespec));
    } else {
        made = !known && created;
        since = known || made || uni_fse_parent_changed(w, first);
    }
    if (!since) {
        /* Moved before the stream started: only what changed at its last path since counts. */
        for (size_t t = 0; t + 1 < k; t++) uni_fse_forget(w, names[t]);
        char *shown = exists ? uni_fse_shown_entry(w, last) : NULL;
        bool any = shown && uni_fse_present(w, last, shown, &st, false);
        free(shown);
        return any;
    }
    bool any = false;
    char *from = uni_fse_shown_entry(w, first);
    if (made && from) {
        uni_watch_push(w, 'C', is_dir, from, NULL);
        any = true;
    }
    for (size_t t = 1; t < k; t++) {
        char *to = uni_fse_shown_entry(w, names[t]);
        if (from || to) any = true;
        if (from && to) uni_watch_push(w, 'R', is_dir, from, to);
        else if (from) uni_watch_push(w, 'D', is_dir, from, NULL);
        else if (to) uni_watch_push(w, 'C', is_dir, to, NULL);
        uni_fse_forget(w, names[t - 1]);
        free(from);
        from = to;
    }
    if (exists) {
        if (from) uni_fse_remember(w, last, ino);
    } else {
        /* Gone: removed, or moved on to a name still to come. */
        if (from) uni_watch_push(w, 'D', is_dir, from, NULL);
        uni_fse_forget(w, last);
        uni_fse_note_away(w, ino, last, made);
    }
    free(from);
    return any;
}

static void uni_fse_callback_fn(const void *stream, void *info, size_t n, void *events, const uint32_t flags[], const uint64_t ids[]) {
    (void)stream;
    (void)ids;
    uni_watch *w = (uni_watch *)info;
    /* Each event's path and inode, from its extended data. */
    char **paths = (char **)uni_alloc_zeroed(n ? n : 1, sizeof(char *));
    uint64_t *inos = (uint64_t *)uni_alloc_zeroed(n ? n : 1, sizeof(uint64_t));
    for (size_t i = 0; i < n; i++) {
        const void *e = uni_fse.CFArrayGetValueAtIndex(events, (long)i);
        const void *path = uni_fse.CFDictionaryGetValue(e, uni_fse.path_key);
        const void *id = uni_fse.CFDictionaryGetValue(e, uni_fse.file_id_key);
        long max = path ? uni_fse.CFStringGetMaximumSizeOfFileSystemRepresentation(path) : 0;
        paths[i] = (char *)uni_alloc((size_t)(max > 0 ? max : 1));
        paths[i][0] = 0;
        /* An empty path, which no watch shows, when it cannot be had. */
        if (max > 0 && !uni_fse.CFStringGetFileSystemRepresentation(path, paths[i], max)) paths[i][0] = 0;
        int64_t v = 0;
        /* kCFNumberSInt64Type */
        if (id) uni_fse.CFNumberGetValue(id, 4, &v);
        inos[i] = (uint64_t)v;
    }
    /* The events taken already, as later names of a file renamed. */
    bool *done = (bool *)uni_alloc_zeroed(n ? n : 1, sizeof(bool));
    const char **chain = (const char **)uni_alloc(sizeof(char *) * (n ? n : 1) + sizeof(char *));
    pthread_mutex_lock(&w->mu);
    bool any = false;
    for (size_t i = 0; i < n && !w->closed; i++) {
        if (done[i]) continue;
        uint32_t f = flags[i];
        const char *p = paths[i];
        if (f & (UNI_FSE_USER_DROPPED | UNI_FSE_KERNEL_DROPPED)) {
            uni_watch_push(w, 'O', true, w->only ? w->dir : w->shown, NULL);
            any = true;
            continue;
        }
        if (f & UNI_FSE_ROOT_CHANGED) {
            struct stat rs;
            if (lstat(w->real, &rs) != 0) {
                uni_watch_push(w, 'D', true, w->only ? w->dir : w->shown, NULL);
                any = true;
            }
            continue;
        }
        if (f & UNI_FSE_MUST_SCAN) {
            char *shown = uni_fse_shown(w, p);
            if (shown || !w->only) uni_watch_push(w, 'O', true, shown ? shown : w->shown, NULL);
            free(shown);
            any = true;
            continue;
        }
        if (f & UNI_FSE_RENAMED) {
            /* The file's names: where it was seen moving away from in an earlier call, if it
             * was, then this one and its later ones in these events, each new one a move. An
             * event for the name it has already is a change there, taken on its own. */
            size_t k = 0;
            bool away_made = false;
            char *away = uni_fse_take_away(w, inos[i], &away_made);
            struct stat gone;
            if (away && !strcmp(away, p) && lstat(p, &gone) != 0) {
                /* Gone from this name already, and given so: what is left of it is a removal
                 * there, or a move on still to come. */
                uni_fse_note_away(w, inos[i], p, away_made);
                free(away);
                continue;
            }
            if (away && strcmp(away, p)) chain[k++] = away;
            chain[k++] = p;
            uint32_t last_flags = f;
            for (size_t j = i + 1; j < n && inos[i]; j++) {
                if (done[j] || !(flags[j] & UNI_FSE_RENAMED) || inos[j] != inos[i] || (flags[j] & (UNI_FSE_MUST_SCAN | UNI_FSE_ROOT_CHANGED))) continue;
                if (!strcmp(paths[j], chain[k - 1])) continue;
                done[j] = true;
                chain[k++] = paths[j];
                last_flags = flags[j];
            }
            if (k > 1) {
                int from_away = away && chain[0] == away ? (away_made ? 1 : 0) : -1;
                any = uni_fse_moved(w, chain, k, from_away >= 0 ? 0 : f, last_flags, inos[i], from_away) || any;
                free(away);
                continue;
            }
            free(away);
        }
        char *shown = uni_fse_shown_entry(w, p);
        if (shown) {
            struct stat st;
            if (lstat(p, &st) == 0) {
                /* Renamed, with the other half not seen: moved in, if the rename is its last
                 * change. */
                bool moved_in = (f & UNI_FSE_RENAMED) && uni_fse_later(st.st_ctimespec, st.st_mtimespec);
                any = uni_fse_present(w, p, shown, &st, moved_in) || any;
            } else if (f & (UNI_FSE_REMOVED | UNI_FSE_RENAMED)) {
                /* Gone. (An event that says neither is a change read after the file went,
                 * whose removal or move is an event of its own.) */
                uint64_t was;
                bool made = !uni_fse_known(w, p, &was) && (f & UNI_FSE_CREATED);
                any = uni_fse_absent(w, p, shown, f) || any;
                if (f & UNI_FSE_RENAMED) uni_fse_note_away(w, inos[i], p, made);
            }
        } else if ((f & UNI_FSE_RENAMED) && inos[i]) {
            /* Moved away from outside what is shown (another file than the one watched): its
             * new name may be. */
            struct stat st;
            if (lstat(p, &st) != 0) uni_fse_note_away(w, inos[i], p, (f & UNI_FSE_CREATED) != 0);
        }
        free(shown);
    }
    int wake = w->wake;
    pthread_mutex_unlock(&w->mu);
    for (size_t i = 0; i < n; i++) free(paths[i]);
    free(paths);
    free(inos);
    free(done);
    free(chain);
    if (any) {
        char b = 1;
        ssize_t r = write(wake, &b, 1);
        (void)r;
    }
}

static bool uni_watch_start(uni_watch *w, uni_str path, uni_String *err) {
    pthread_once(&uni_fse_once, uni_fse_load_once);
    if (uni_fse.problem) {
        *err = uni_net_error("watch", path, -1, uni_fse.problem);
        return false;
    }
    char real[PATH_MAX];
    if (!realpath(w->dir, real)) {
        *err = uni_io_error("watch", path, errno);
        return false;
    }
    w->real = uni_watch_join("", real);
    w->real_len = strlen(real);
    while (w->real_len > 1 && w->real[w->real_len - 1] == '/') w->real[--w->real_len] = 0;
    int p[2];
    if (!uni_pipe_open(p)) {
        *err = uni_io_error("watch", path, errno);
        return false;
    }
    fcntl(p[0], F_SETFL, fcntl(p[0], F_GETFL) | O_NONBLOCK);
    fcntl(p[1], F_SETFL, fcntl(p[1], F_GETFL) | O_NONBLOCK);
    w->fd = p[0];
    w->wake = p[1];
    const void *s = uni_fse.CFStringCreateWithFileSystemRepresentation(NULL, w->real);
    const void *arr = uni_fse.CFArrayCreate(NULL, &s, 1, uni_fse.kCFTypeArrayCallBacks);
    uni_fse_context ctx = {0, w, NULL, NULL, NULL};
    /* CF types (0x1), no defer (0x2), watch root (0x4), file events (0x10), extended data
     * (0x40: each event's inode as well as its path); since now; 10 ms latency, the coalescing
     * is done by `watch`. What changed before this moment is not reported. */
    clock_gettime(CLOCK_REALTIME, &w->start);
    w->stream = uni_fse.FSEventStreamCreate(NULL, uni_fse_callback_fn, &ctx, arr, 0xFFFFFFFFFFFFFFFFull, 0.01, 0x1 | 0x2 | 0x4 | 0x10 | 0x40);
    uni_fse.CFRelease(arr);
    uni_fse.CFRelease(s);
    if (!w->stream) {
        *err = uni_net_error("watch", path, -1, "FSEvents could not make a stream");
        return false;
    }
    w->q = dispatch_queue_create("uni.watch", DISPATCH_QUEUE_SERIAL);
    uni_fse.FSEventStreamSetDispatchQueue(w->stream, w->q);
    if (!uni_fse.FSEventStreamStart(w->stream)) {
        *err = uni_net_error("watch", path, -1, "FSEvents could not start the stream");
        return false;
    }
    return true;
}

/* Waits for a callback in progress; none comes after. Called without the lock. */
static void uni_fse_teardown(void *ctx) {
    uni_watch *w = (uni_watch *)ctx;
    uni_fse.FSEventStreamStop(w->stream);
    uni_fse.FSEventStreamInvalidate(w->stream);
    uni_fse.FSEventStreamRelease(w->stream);
    w->stream = NULL;
}

static void uni_watch_stop(uni_watch *w) {
    if (w->stream && w->q) dispatch_sync_f(w->q, w, uni_fse_teardown);
    else if (w->stream) {
        uni_fse.FSEventStreamInvalidate(w->stream);
        uni_fse.FSEventStreamRelease(w->stream);
        w->stream = NULL;
    }
}

static void uni_watch_wake(uni_watch *w) {
    char b = 1;
    if (w->wake >= 0) {
        ssize_t r = write(w->wake, &b, 1);
        (void)r;
    }
}

/* Empties the pipe; the records are already in the queue. */
static void uni_watch_pump(uni_watch *w) {
    char buf[256];
    while (read(w->fd, buf, sizeof buf) > 0) {}
}

static void uni_watch_release(uni_watch *w) {
    uni_watch_stop(w);
    if (w->q) dispatch_release(w->q);
    if (w->wake >= 0) close(w->wake);
    free(w->real);
    for (size_t i = 0; i < w->seen_cap; i++) {
        if (w->seen[i].path != UNI_FSE_GONE) free(w->seen[i].path);
    }
    free(w->seen);
    for (int i = 0; i < 16; i++) free(w->away[i].path);
}
#else
static bool uni_watch_start(uni_watch *w, uni_str path, uni_String *err) {
    (void)w;
    *err = uni_net_error("watch", path, -1, "watching files is not supported on this system");
    return false;
}
static void uni_watch_wake(uni_watch *w) { (void)w; }
static void uni_watch_stop(uni_watch *w) { (void)w; }
static void uni_watch_pump(uni_watch *w) { (void)w; }
static void uni_watch_release(uni_watch *w) { (void)w; }
#endif

static void uni_watch_free(uni_watch *w) {
    uni_watch_release(w);
    if (w->fd >= 0) uni_close(w->fd);
    uni_string_drop(&w->queue);
    free(w->dir);
    free(w->shown);
    free(w->only);
    pthread_mutex_destroy(&w->mu);
    free(w);
}

/* The name of the system's mechanism, or "" where there is none. */
static uni_str uni_sys_watch_backend(void) {
#if defined(__linux__)
    return (uni_str){(const uint8_t *)"inotify", 7};
#elif defined(__APPLE__)
    return (uni_str){(const uint8_t *)"fsevents", 8};
#else
    return (uni_str){(const uint8_t *)"", 0};
#endif
}

/* A watcher of the folder or file `path`; a folder's subfolders too when `recursive`. */
static bool uni_sys_watch_open(uni_str path, bool recursive, int64_t *out, uni_String *err) {
    uni_skip_refuse("watch files");
    char *p = uni_cpath(path);
    struct stat st;
    if (path.len == 0 || stat(p, &st) != 0) {
        *err = uni_io_error("watch", path, path.len == 0 ? ENOENT : errno);
        free(p);
        return false;
    }
    /* Trailing slashes are not part of the name ("/" stays). */
    size_t len = strlen(p);
    while (len > 1 && p[len - 1] == '/') p[--len] = 0;
    uni_watch *w = (uni_watch *)uni_alloc_zeroed(1, sizeof *w);
    pthread_mutex_init(&w->mu, NULL);
    w->refs = 1;
    w->fd = -1;
    w->recursive = recursive;
#if defined(__linux__)
    w->inotify = w->wake = -1;
#elif defined(__APPLE__)
    w->wake = -1;
#endif
    if (S_ISDIR(st.st_mode)) {
        w->dir = p;
        w->shown = uni_watch_join("", p);
    } else {
        /* One file: its folder is watched, so that a file replaced by a rename, as editors
         * save, is still followed. */
        char *slash = strrchr(p, '/');
        w->only = uni_watch_join("", slash ? slash + 1 : p);
        if (slash == p) {
            w->dir = uni_watch_join("", "/");
            w->shown = uni_watch_join("", "/");
        } else if (slash) {
            *slash = 0;
            w->dir = uni_watch_join("", p);
            w->shown = uni_watch_join("", p);
        } else {
            w->dir = uni_watch_join("", ".");
            w->shown = uni_watch_join("", "");
        }
        w->recursive = false;
        free(p);
    }
    if (!uni_watch_start(w, path, err)) {
        uni_watch_free(w);
        return false;
    }
    *out = (int64_t)(intptr_t)w;
    return true;
}

/* 1 with the records waiting in `*out`, 0 when there are none, -1 once closed. */
static int uni_watch_take(uni_watch *w, uni_String *out) {
    pthread_mutex_lock(&w->mu);
    if (w->closed) {
        pthread_mutex_unlock(&w->mu);
        return -1;
    }
    uni_watch_pump(w);
    int r = 0;
    if (w->queue.len) {
        *out = w->queue;
        w->queue = (uni_String){0};
        w->overflowed = false;
        r = 1;
    }
    pthread_mutex_unlock(&w->mu);
    return r;
}

/* Stops watching and wakes every operation still waiting, which then finds the watcher closed.
 * The watcher stays until `uni_sys_watch_free`, when the last copy of the Uni value is dropped:
 * a thread that read the handle before the close still holds a copy, and so a watcher. */
static void uni_sys_watch_close(int64_t h) {
    uni_watch *w = (uni_watch *)(intptr_t)h;
    if (!w) return;
    pthread_mutex_lock(&w->mu);
    bool was = w->closed;
    w->closed = true;
    pthread_mutex_unlock(&w->mu);
    if (was) return;
    uni_watch_stop(w);
    uni_watch_wake(w);
}

/* The Uni value's reference goes; the watcher is freed with the last operation's. */
static void uni_sys_watch_free(int64_t h) {
    uni_watch *w = (uni_watch *)(intptr_t)h;
    if (!w) return;
    uni_sys_watch_close(h);
    uni_watch_unref(w);
}

enum { UNI_OP_WATCH = 101 };

static int uni_watchop_attempt(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    uni_watch *w = (uni_watch *)op->ssl;
    int r = uni_watch_take(w, &op->val);
    if (r == 0) {
        op->io.events = POLLIN;
        return 0;
    }
    op->ssl = NULL;
    uni_watch_unref(w);
    if (r < 0) return uni_netop_fail(op, "watch for changes", "the watcher was closed");
    return uni_netop_done(op, true);
}

/* The time ran out with nothing to report: an empty list, not an error. */
static void uni_watchop_expire(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    if (op->ssl) uni_watch_unref((uni_watch *)op->ssl);
    op->ssl = NULL;
    uni_netop_done(op, true);
}

static void uni_watchop_cleanup(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    free(op->val.ptr);
    op->val = (uni_String){0};
    if (op->ssl) uni_watch_unref((uni_watch *)op->ssl);
    op->ssl = NULL;
}

/* Waits up to `timeout_ms` (0: no limit) for records. */
static void uni_netop_watch(uni_netop *op, int64_t h, int64_t timeout_ms) {
    uni_watch *w = (uni_watch *)(intptr_t)h;
    uni_netop_init(op, UNI_OP_WATCH, w->fd, 0, timeout_ms);
    op->io.attempt = uni_watchop_attempt;
    op->io.expire = uni_watchop_expire;
    op->io.cleanup = uni_watchop_cleanup;
    uni_watch_ref(w);
    op->ssl = w;
}

static bool uni_sys_watch_read(int64_t h, int64_t timeout_ms, uni_String *out, uni_String *err) {
    uni_netop op = {0};
    uni_netop_watch(&op, h, timeout_ms);
    return uni_netop_run(&op, NULL, out, err);
}

/* ---------- compression, through zlib loaded when first needed ---------- */

/* zlib's `z_stream`, laid out the same on every system Uni builds for. */
typedef struct uni_z_stream {
    const uint8_t *next_in;
    unsigned avail_in;
    unsigned long total_in;
    uint8_t *next_out;
    unsigned avail_out;
    unsigned long total_out;
    const char *msg;
    void *state;
    void *zalloc, *zfree, *opaque;
    int data_type;
    unsigned long adler, reserved;
} uni_z_stream;

UNI_GLOBAL struct uni_z_api {
    bool loaded;
    const char *problem;
    const char *(*zlibVersion)(void);
    int (*deflateInit2_)(uni_z_stream *, int, int, int, int, int, const char *, int);
    int (*deflate)(uni_z_stream *, int);
    int (*deflateEnd)(uni_z_stream *);
    int (*inflateInit2_)(uni_z_stream *, int, const char *, int);
    int (*inflate)(uni_z_stream *, int);
    int (*inflateEnd)(uni_z_stream *);
    int (*inflateReset)(uni_z_stream *);
} uni_z;

UNI_GLOBAL pthread_once_t uni_z_once UNI_INIT(PTHREAD_ONCE_INIT);

static void uni_z_load_once(void) {
#ifdef UNI_STATIC
    uni_z.problem = "compression needs zlib, which a static executable cannot load; build the program without --static to use it";
    return;
#endif
#ifdef UNI_IOS
    /* iOS loads no library by name: the SDK's zlib is linked into every program built for it
     * (`-lz`, toolchain.rs), and its functions are found among the program's own. */
    void *h = RTLD_DEFAULT;
#else
    /* Linux, then macOS, whose own zlib may be loaded. */
    const char *names[] = {uni_lib_env("UNI_LIBZ"), "libz.so.1", "libz.so", "/usr/lib/libz.1.dylib", "libz.1.dylib"};
    void *h = NULL;
    for (size_t i = 0; i < sizeof names / sizeof *names && !h; i++)
        if (names[i] && names[i][0]) h = dlopen(names[i], RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        uni_z.problem = "compression needs zlib (libz.so.1), which was not found; set UNI_LIBZ to its file";
        return;
    }
#endif
    bool ok = true;
#define UNI_Z_SYM(name) ok = ((*(void **)&uni_z.name = dlsym(h, #name)) != NULL) && ok
    UNI_Z_SYM(zlibVersion);
    UNI_Z_SYM(deflateInit2_);
    UNI_Z_SYM(deflate);
    UNI_Z_SYM(deflateEnd);
    UNI_Z_SYM(inflateInit2_);
    UNI_Z_SYM(inflate);
    UNI_Z_SYM(inflateEnd);
    UNI_Z_SYM(inflateReset);
#undef UNI_Z_SYM
    if (!ok) {
        uni_z.problem = "the zlib library found lacks functions compression needs";
        return;
    }
    uni_z.loaded = true;
}

/* One stream of compressing or decompressing. */
typedef struct uni_zstream {
    uni_z_stream z;
    bool compress;
    int format;   /* 0 raw deflate, 1 zlib, 2 gzip, 3 gzip or zlib (decompressing only) */
    bool ended;   /* decompressing: the end of the data was reached */
    bool trailing; /* decompressing: something that is not another gzip member followed the end */
    int64_t limit; /* decompressing: the most bytes it may give in all, or 0 for no limit */
    int64_t given; /* decompressing: the bytes it has given so far */
} uni_zstream;

/* Streams are reached through numbers that are never given out twice, so a stream used after
 * it was finished is an error rather than freed memory: the slot, and its use count above. */
UNI_GLOBAL pthread_mutex_t uni_z_mu UNI_INIT(PTHREAD_MUTEX_INITIALIZER);
UNI_GLOBAL uni_zstream **uni_z_slots;
UNI_GLOBAL uint32_t *uni_z_uses;
UNI_GLOBAL int64_t uni_z_count;
UNI_GLOBAL int64_t uni_z_cap;
UNI_GLOBAL int64_t uni_z_cap2;

static int64_t uni_z_register(uni_zstream *s) {
    pthread_mutex_lock(&uni_z_mu);
    int64_t i = 0;
    while (i < uni_z_count && uni_z_slots[i]) i++;
    if (i == uni_z_count) {
        if (uni_z_count == uni_z_cap) uni_grow((void **)&uni_z_slots, &uni_z_cap, uni_z_count + 1, sizeof *uni_z_slots);
        if (uni_z_count == uni_z_cap2) uni_grow((void **)&uni_z_uses, &uni_z_cap2, uni_z_count + 1, sizeof *uni_z_uses);
        uni_z_uses[uni_z_count++] = 0;
    }
    uni_z_slots[i] = s;
    int64_t h = ((int64_t)++uni_z_uses[i] << 32) | i;
    pthread_mutex_unlock(&uni_z_mu);
    return h;
}

/* The stream a number names, or NULL; `take` also gives up the number. */
static uni_zstream *uni_z_find(int64_t h, bool take) {
    int64_t i = h & 0xFFFFFFFF;
    uni_zstream *s = NULL;
    pthread_mutex_lock(&uni_z_mu);
    if (h > 0 && i < uni_z_count && uni_z_uses[i] == (uint32_t)(h >> 32)) {
        s = uni_z_slots[i];
        if (take) uni_z_slots[i] = NULL;
    }
    pthread_mutex_unlock(&uni_z_mu);
    return s;
}

static UNI_COLD uni_String uni_z_error(uni_zstream *s, const char *why) {
    const char *names[] = {"deflate", "zlib", "gzip", "compressed"};
    const char *name = names[s->format & 3];
    char buf[192];
    if (s->compress) snprintf(buf, sizeof buf, "cannot compress to %s: %s", name, why);
    else snprintf(buf, sizeof buf, "cannot decompress %s data: %s", name, why);
    return uni_str_to_string((uni_str){(const uint8_t *)buf, (int64_t)strlen(buf)});
}

static bool uni_sys_zlib_new(bool compress, int64_t format, int64_t level, int64_t *out, uni_String *err) {
    pthread_once(&uni_z_once, uni_z_load_once);
    if (!uni_z.loaded) {
        *err = uni_str_to_string((uni_str){(const uint8_t *)uni_z.problem, (int64_t)strlen(uni_z.problem)});
        return false;
    }
    uni_zstream *s = (uni_zstream *)uni_alloc_zeroed(1, sizeof *s);
    s->compress = compress;
    s->format = (int)(format & 3);
    int bits = s->format == 0 ? -15 : s->format == 1 ? 15 : s->format == 2 ? 31 : 47;
    if (level < 0 || level > 9) level = 6;
    int r = compress ? uni_z.deflateInit2_(&s->z, (int)level, 8 /* Z_DEFLATED */, bits, 8, 0, uni_z.zlibVersion(), (int)sizeof s->z)
                     : uni_z.inflateInit2_(&s->z, bits, uni_z.zlibVersion(), (int)sizeof s->z);
    if (r != 0) {
        *err = uni_z_error(s, "zlib could not start");
        free(s);
        return false;
    }
    *out = uni_z_register(s);
    return true;
}

/* Runs `data` through the stream and gives what comes out; `finish` ends it. */
static bool uni_sys_zlib_feed(int64_t h, uni_str data, bool finish, uni_String *out, uni_String *err) {
    uni_zstream *s = uni_z_find(h, false);
    if (!s) {
        const char *m = "cannot use a compression stream after `finish` or `close`";
        *err = uni_str_to_string((uni_str){(const uint8_t *)m, (int64_t)strlen(m)});
        return false;
    }
    uni_String o = {0};
    s->z.next_in = data.ptr;
    s->z.avail_in = 0;
    int64_t left = data.len;
    uint8_t buf[65536];
    for (;;) {
        if (s->z.avail_in == 0 && left > 0) {
            unsigned part = left > (1 << 30) ? (1u << 30) : (unsigned)left;
            s->z.avail_in = part;
            left -= part;
        }
        if (!s->compress && s->ended) {
            /* Another gzip member may follow; anything else after the end is left alone, and so
               is everything after that, whichever piece it comes in. */
            if (s->trailing) break;
            if (s->z.avail_in == 0 && left == 0) break;
            if (s->z.avail_in == 0 || s->format < 2 || s->z.next_in[0] != 0x1f) {
                s->trailing = true;
                break;
            }
            uni_z.inflateReset(&s->z);
            s->ended = false;
        }
        int flush = s->compress && finish && left == 0 ? 4 /* Z_FINISH */ : 0;
        s->z.next_out = buf;
        s->z.avail_out = sizeof buf;
        int r = s->compress ? uni_z.deflate(&s->z, flush) : uni_z.inflate(&s->z, 0);
        int64_t made = (int64_t)(sizeof buf - s->z.avail_out);
        if (!s->compress && s->limit > 0 && made > s->limit - s->given) {
            /* Checked before the bytes are kept, so a small input that would decompress to far
               more (a "zip bomb") stops here with at most the limit held. */
            uni_string_drop(&o);
            char why[96];
            snprintf(why, sizeof why, "it decompresses to more than %lld bytes, the limit", (long long)s->limit);
            *err = uni_z_error(s, why);
            return false;
        }
        s->given += made;
        uni_string_push_bytes(&o, buf, made);
        if (r == 1 /* Z_STREAM_END */) {
            if (s->compress) break;
            s->ended = true;
            continue;
        }
        /* Z_BUF_ERROR: nothing more can be done with the input given. */
        if (r == -5) break;
        if (r != 0) {
            uni_string_drop(&o);
            *err = uni_z_error(s, s->z.msg ? s->z.msg : r == -4 ? "out of memory" : r == 2 ? "it needs a preset dictionary" : "the data is not valid");
            return false;
        }
        if (s->z.avail_out != 0 && s->z.avail_in == 0 && left == 0 && flush == 0) break;
    }
    if (finish && !s->compress && !s->ended) {
        uni_string_drop(&o);
        *err = uni_z_error(s, "the data ends too soon");
        return false;
    }
    *out = o;
    return true;
}

/* Sets the most bytes a decompressing stream may give, over all its pieces; 0 for no limit. */
static void uni_sys_zlib_limit(int64_t h, int64_t max) {
    uni_zstream *s = uni_z_find(h, false);
    if (s) s->limit = max > 0 ? max : 0;
}

static void uni_sys_zlib_end(int64_t h) {
    uni_zstream *s = uni_z_find(h, true);
    if (!s) return;
    if (s->compress) uni_z.deflateEnd(&s->z);
    else uni_z.inflateEnd(&s->z);
    free(s);
}

/* ---------- SQLite, through libsqlite3 loaded when first needed ---------- */

UNI_GLOBAL struct uni_sqlite_api {
    bool loaded;
    const char *problem;
    int (*open_v2)(const char *, void **, int, const char *);
    int (*close_v2)(void *);
    int (*busy_timeout)(void *, int);
    const char *(*errmsg)(void *);
    const char *(*errstr)(int);
    int (*prepare_v2)(void *, const char *, int, void **, const char **);
    int (*bind_parameter_count)(void *);
    int (*bind_null)(void *, int);
    int (*bind_int64)(void *, int, int64_t);
    int (*bind_double)(void *, int, double);
    int (*bind_text64)(void *, int, const char *, uint64_t, void (*)(void *), unsigned char);
    int (*bind_blob64)(void *, int, const void *, uint64_t, void (*)(void *));
    int (*step)(void *);
    int (*column_count)(void *);
    const char *(*column_name)(void *, int);
    int (*column_type)(void *, int);
    int64_t (*column_int64)(void *, int);
    double (*column_double)(void *, int);
    const unsigned char *(*column_text)(void *, int);
    const void *(*column_blob)(void *, int);
    int (*column_bytes)(void *, int);
    int (*finalize)(void *);
    void *(*db_handle)(void *);
    int (*changes)(void *);
    int (*total_changes)(void *);
    int64_t (*changes64)(void *);
    int64_t (*total_changes64)(void *);
    int64_t (*last_insert_rowid)(void *);
} uni_sqlite;

UNI_GLOBAL pthread_once_t uni_sqlite_once UNI_INIT(PTHREAD_ONCE_INIT);

static void uni_sqlite_load_once(void) {
#ifdef UNI_STATIC
    uni_sqlite.problem = "SQLite needs libsqlite3, which a static executable cannot load; build the program without --static to use it";
    return;
#endif
#ifdef UNI_IOS
    /* iOS loads no library by name: the SDK's SQLite is linked into every program built for it
     * (`-lsqlite3`, toolchain.rs), and its functions are found among the program's own. */
    void *h = RTLD_DEFAULT;
#else
    /* Linux sonames, then macOS: the system's own library, Homebrew (Apple silicon and Intel)
     * and MacPorts. */
    const char *names[] = {uni_lib_env("UNI_LIBSQLITE3"), "libsqlite3.so.0", "libsqlite3.so", "/usr/lib/libsqlite3.dylib",
                           "/opt/homebrew/opt/sqlite/lib/libsqlite3.dylib", "/usr/local/opt/sqlite/lib/libsqlite3.dylib",
                           "/opt/local/lib/libsqlite3.dylib", "libsqlite3.dylib"};
    void *h = NULL;
    for (size_t i = 0; i < sizeof names / sizeof *names && !h; i++)
        if (names[i] && names[i][0]) h = dlopen(names[i], RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        uni_sqlite.problem = "SQLite needs libsqlite3, which was not found; install it (the libsqlite3-0 package on Debian and Ubuntu) or set UNI_LIBSQLITE3 to its file";
        return;
    }
#endif
    bool ok = true;
#define UNI_SQLITE_SYM(name) ok = ((*(void **)&uni_sqlite.name = dlsym(h, "sqlite3_" #name)) != NULL) && ok
    UNI_SQLITE_SYM(open_v2);
    UNI_SQLITE_SYM(close_v2);
    UNI_SQLITE_SYM(busy_timeout);
    UNI_SQLITE_SYM(errmsg);
    UNI_SQLITE_SYM(errstr);
    UNI_SQLITE_SYM(prepare_v2);
    UNI_SQLITE_SYM(bind_parameter_count);
    UNI_SQLITE_SYM(bind_null);
    UNI_SQLITE_SYM(bind_int64);
    UNI_SQLITE_SYM(bind_double);
    UNI_SQLITE_SYM(bind_text64);
    UNI_SQLITE_SYM(bind_blob64);
    UNI_SQLITE_SYM(step);
    UNI_SQLITE_SYM(column_count);
    UNI_SQLITE_SYM(column_name);
    UNI_SQLITE_SYM(column_type);
    UNI_SQLITE_SYM(column_int64);
    UNI_SQLITE_SYM(column_double);
    UNI_SQLITE_SYM(column_text);
    UNI_SQLITE_SYM(column_blob);
    UNI_SQLITE_SYM(column_bytes);
    UNI_SQLITE_SYM(finalize);
    UNI_SQLITE_SYM(db_handle);
    UNI_SQLITE_SYM(changes);
    UNI_SQLITE_SYM(total_changes);
    UNI_SQLITE_SYM(last_insert_rowid);
    /* Optional: 3.37 and newer count more than 2^31 changes. */
    *(void **)&uni_sqlite.changes64 = dlsym(h, "sqlite3_changes64");
    *(void **)&uni_sqlite.total_changes64 = dlsym(h, "sqlite3_total_changes64");
#undef UNI_SQLITE_SYM
    if (!ok) {
        uni_sqlite.problem = "the SQLite library found lacks functions Uni needs: SQLite 3.8.7 or newer is required";
        return;
    }
    uni_sqlite.loaded = true;
}

static void uni_sqlite_message(uni_String *err, const char *m) {
    *err = (uni_String){0};
    uni_string_push(err, (uni_str){(const uint8_t *)m, (int64_t)strlen(m)});
}

/* A connection, where the text of the statement prepared last ended, and how many changes
 * the connection had made before it. */
typedef struct uni_sqlite_db {
    void *db;
    int64_t tail;
    int64_t total;
} uni_sqlite_db;

static int64_t uni_sqlite_total(void *db) {
    return uni_sqlite.total_changes64 ? uni_sqlite.total_changes64(db) : uni_sqlite.total_changes(db);
}

static bool uni_sys_sqlite_open(uni_str path, int64_t *out, uni_String *err) {
    pthread_once(&uni_sqlite_once, uni_sqlite_load_once);
    if (!uni_sqlite.loaded) {
        uni_sqlite_message(err, uni_sqlite.problem);
        return false;
    }
    char *p = uni_cpath(path);
    void *db = NULL;
    /* Read and write, created when missing; the connection's own mutex guards it on any thread. */
    int rc = uni_sqlite.open_v2(p, &db, 0x02 | 0x04 | 0x10000 /* READWRITE | CREATE | FULLMUTEX */, NULL);
    free(p);
    if (rc != 0) {
        const char *why = db ? uni_sqlite.errmsg(db) : uni_sqlite.errstr(rc);
        *err = uni_io_error("open the database", path, 0);
        uni_string_push(err, (uni_str){(const uint8_t *)": ", 2});
        uni_string_push(err, (uni_str){(const uint8_t *)why, (int64_t)strlen(why)});
        if (db) uni_sqlite.close_v2(db);
        return false;
    }
    /* Another process that holds the database locked is waited for, up to five seconds. */
    uni_sqlite.busy_timeout(db, 5000);
    uni_sqlite_db *d = (uni_sqlite_db *)uni_alloc_zeroed(1, sizeof *d);
    d->db = db;
    *out = (int64_t)(intptr_t)d;
    return true;
}

static void uni_sys_sqlite_close(int64_t h) {
    uni_sqlite_db *d = (uni_sqlite_db *)(intptr_t)h;
    if (!d) return;
    uni_sqlite.close_v2(d->db);
    free(d);
}

/* The statement that starts at byte `start` of `sql`, or 0 when only spaces and comments are
 * left; where it ends is kept for `uni_sys_sqlite_tail`. */
static bool uni_sys_sqlite_prepare(int64_t h, uni_str sql, int64_t start, int64_t *out, uni_String *err) {
    uni_sqlite_db *d = (uni_sqlite_db *)(intptr_t)h;
    if (start < 0 || start > sql.len) start = sql.len;
    if (sql.len - start > 0x7fffffff) {
        uni_sqlite_message(err, "the SQL text is too long");
        return false;
    }
    const char *text = sql.len > start ? (const char *)sql.ptr + start : "", *tail = NULL;
    void *st = NULL;
    int rc = uni_sqlite.prepare_v2(d->db, text, (int)(sql.len - start), &st, &tail);
    if (rc != 0) {
        uni_sqlite_message(err, uni_sqlite.errmsg(d->db));
        return false;
    }
    d->tail = sql.len > start && tail ? start + (int64_t)(tail - text) : sql.len;
    d->total = uni_sqlite_total(d->db);
    *out = (int64_t)(intptr_t)st;
    return true;
}

static int64_t uni_sys_sqlite_tail(int64_t h) {
    return ((uni_sqlite_db *)(intptr_t)h)->tail;
}

static int64_t uni_sys_sqlite_param_count(int64_t st) {
    return uni_sqlite.bind_parameter_count((void *)(intptr_t)st);
}

/* Binds placeholder `i` (from 1): `kind` 0 is null, 1 `n`, 2 `x`, 3 `s` as text, 4 `s` as a blob. */
static bool uni_sys_sqlite_bind(int64_t st, int64_t i, int kind, int64_t n, double x, uni_str s, uni_String *err) {
    void *s3 = (void *)(intptr_t)st;
    void (*transient)(void *) = (void (*)(void *))(intptr_t)-1;
    int rc;
    switch (kind) {
    case 0: rc = uni_sqlite.bind_null(s3, (int)i); break;
    case 1: rc = uni_sqlite.bind_int64(s3, (int)i, n); break;
    case 2: rc = uni_sqlite.bind_double(s3, (int)i, x); break;
    case 3: rc = uni_sqlite.bind_text64(s3, (int)i, s.len ? (const char *)s.ptr : "", (uint64_t)s.len, transient, 1 /* UTF-8 */); break;
    default: rc = uni_sqlite.bind_blob64(s3, (int)i, s.len ? (const void *)s.ptr : "", (uint64_t)s.len, transient); break;
    }
    if (rc != 0) {
        uni_sqlite_message(err, uni_sqlite.errmsg(uni_sqlite.db_handle(s3)));
        return false;
    }
    return true;
}

/* Runs the statement to its next row: true when there is one, false when it has finished. */
static bool uni_sys_sqlite_step(int64_t st, bool *out, uni_String *err) {
    void *s3 = (void *)(intptr_t)st;
    int rc = uni_sqlite.step(s3);
    if (rc == 100 /* ROW */ || rc == 101 /* DONE */) {
        *out = rc == 100;
        return true;
    }
    uni_sqlite_message(err, uni_sqlite.errmsg(uni_sqlite.db_handle(s3)));
    return false;
}

static int64_t uni_sys_sqlite_column_count(int64_t st) {
    return uni_sqlite.column_count((void *)(intptr_t)st);
}

static uni_String uni_sys_sqlite_column_name(int64_t st, int64_t i) {
    const char *n = uni_sqlite.column_name((void *)(intptr_t)st, (int)i);
    if (!n) n = "";
    return uni_string_from_utf8_lossy((uni_str){(const uint8_t *)n, (int64_t)strlen(n)});
}

/* 1 integer, 2 real, 3 text, 4 blob, 5 null, as SQLite numbers them. */
static int64_t uni_sys_sqlite_column_type(int64_t st, int64_t i) {
    return uni_sqlite.column_type((void *)(intptr_t)st, (int)i);
}

static int64_t uni_sys_sqlite_column_int(int64_t st, int64_t i) {
    return uni_sqlite.column_int64((void *)(intptr_t)st, (int)i);
}

static double uni_sys_sqlite_column_real(int64_t st, int64_t i) {
    return uni_sqlite.column_double((void *)(intptr_t)st, (int)i);
}

/* Text that is not UTF-8 gets U+FFFD where it is not. */
static uni_String uni_sys_sqlite_column_text(int64_t st, int64_t i) {
    void *s3 = (void *)(intptr_t)st;
    const unsigned char *t = uni_sqlite.column_text(s3, (int)i);
    int n = uni_sqlite.column_bytes(s3, (int)i);
    if (!t || n <= 0) return (uni_String){0};
    uni_str v = {(const uint8_t *)t, (int64_t)n};
    if (uni_utf8_valid(v.ptr, v.len)) return uni_str_to_string(v);
    return uni_string_from_utf8_lossy(v);
}

static uni_String uni_sys_sqlite_column_blob(int64_t st, int64_t i) {
    void *s3 = (void *)(intptr_t)st;
    const void *b = uni_sqlite.column_blob(s3, (int)i);
    int n = uni_sqlite.column_bytes(s3, (int)i);
    uni_String out = {0};
    if (b && n > 0) uni_string_push_bytes(&out, b, (int64_t)n);
    return out;
}

static void uni_sys_sqlite_finalize(int64_t st) {
    if (st) uni_sqlite.finalize((void *)(intptr_t)st);
}

/* The rows the statement prepared last inserted, changed or deleted. SQLite keeps the count of
 * the last statement that changed rows, so one that changed none, such as `create table`, is
 * told apart by the connection's total not having moved. */
static int64_t uni_sys_sqlite_changes(int64_t h) {
    uni_sqlite_db *d = (uni_sqlite_db *)(intptr_t)h;
    if (uni_sqlite_total(d->db) == d->total) return 0;
    return uni_sqlite.changes64 ? uni_sqlite.changes64(d->db) : uni_sqlite.changes(d->db);
}

static int64_t uni_sys_sqlite_last_id(int64_t h) {
    return uni_sqlite.last_insert_rowid(((uni_sqlite_db *)(intptr_t)h)->db);
}
