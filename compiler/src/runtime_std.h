/* The `io`, `fs`, `os` and `process` modules: included only in programs that use them.
 *
 * Each function that can fail returns whether it succeeded, writes its result through `out`
 * and, on failure, an error message through `err`; the generated code wraps that in a
 * `Result`. Paths and arguments arrive as `str` views and are copied with a NUL byte. */
#include <dirent.h>
#include <errno.h>
#include <spawn.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

typedef struct uni_Strings {
    uni_String *ptr;
    int64_t len;
    int64_t cap;
} uni_Strings;

static char *uni_cpath(uni_str s) {
    char *p = (char *)uni_alloc((size_t)s.len + 1);
    if (s.len) memcpy(p, s.ptr, (size_t)s.len);
    p[s.len] = 0;
    return p;
}

/* `cannot <what> "<path>": <reason>` */
static uni_String uni_io_error(const char *what, uni_str path, int code) {
    uni_String e = {0};
    uni_string_push(&e, (uni_str){(const uint8_t *)"cannot ", 7});
    uni_string_push(&e, (uni_str){(const uint8_t *)what, (int64_t)strlen(what)});
    if (path.ptr) {
        uni_string_push(&e, (uni_str){(const uint8_t *)" \"", 2});
        uni_string_push(&e, path);
        uni_string_push(&e, (uni_str){(const uint8_t *)"\"", 1});
    }
    if (code) {
        const char *r = strerror(code);
        uni_string_push(&e, (uni_str){(const uint8_t *)": ", 2});
        uni_string_push(&e, (uni_str){(const uint8_t *)r, (int64_t)strlen(r)});
    }
    return e;
}

static bool uni_utf8_valid(const uint8_t *p, int64_t n) {
    for (int64_t i = 0; i < n;) {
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

static bool uni_fs_read(uni_str path, bool text, uni_String *out, uni_String *err) {
    char *p = uni_cpath(path);
    FILE *f = fopen(p, "rb");
    free(p);
    if (!f) {
        *err = uni_io_error("read", path, errno);
        return false;
    }
    bool ok = uni_read_fd(fileno(f), out);
    int code = errno;
    fclose(f);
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

static bool uni_fs_write(uni_str path, uni_str data, bool append, uni_String *err) {
    char *p = uni_cpath(path);
    FILE *f = fopen(p, append ? "ab" : "wb");
    free(p);
    if (!f) {
        *err = uni_io_error("write", path, errno);
        return false;
    }
    bool ok = data.len == 0 || fwrite(data.ptr, 1, (size_t)data.len, f) == (size_t)data.len;
    int code = errno;
    if (fclose(f) != 0 && ok) {
        ok = false;
        code = errno;
    }
    if (!ok) *err = uni_io_error("write", path, code);
    return ok;
}

static bool uni_fs_exists(uni_str path) {
    char *p = uni_cpath(path);
    struct stat st;
    bool r = stat(p, &st) == 0;
    free(p);
    return r;
}

static bool uni_fs_is_dir(uni_str path) {
    char *p = uni_cpath(path);
    struct stat st;
    bool r = stat(p, &st) == 0 && S_ISDIR(st.st_mode);
    free(p);
    return r;
}

static int uni_cmp_strings(const void *a, const void *b) {
    return uni_str_cmp(uni_as_str(*(const uni_String *)a), uni_as_str(*(const uni_String *)b));
}

static bool uni_fs_list_dir(uni_str path, uni_Strings *out, uni_String *err) {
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
        out->ptr[out->len++] = uni_str_to_string((uni_str){(const uint8_t *)e->d_name, (int64_t)strlen(e->d_name)});
    }
    closedir(d);
    if (out->len > 1) qsort(out->ptr, (size_t)out->len, sizeof *out->ptr, uni_cmp_strings);
    return true;
}

/* Creates the directory and any missing parents; one that already exists is fine. */
static bool uni_fs_create_dir(uni_str path, uni_String *err) {
    char *p = uni_cpath(path);
    for (char *q = p + 1; *q; q++) {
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
    char *p = uni_cpath(path);
    bool ok = remove(p) == 0;
    int code = errno;
    free(p);
    if (!ok) *err = uni_io_error("remove", path, code);
    return ok;
}

static bool uni_fs_rename(uni_str from, uni_str to, uni_String *err) {
    char *a = uni_cpath(from), *b = uni_cpath(to);
    bool ok = rename(a, b) == 0;
    int code = errno;
    free(a);
    free(b);
    if (!ok) *err = uni_io_error("rename", from, code);
    return ok;
}

/* ---------- io ---------- */

/* A line of standard input without its line ending; false at the end of input. */
static bool uni_io_read_line(uni_String *out) {
    fflush(stdout);
    int c;
    bool any = false;
    while ((c = getchar()) != EOF) {
        any = true;
        if (c == '\n') break;
        uint8_t b = (uint8_t)c;
        uni_string_push_bytes(out, &b, 1);
    }
    if (out->len && out->ptr[out->len - 1] == '\r') out->len--;
    return any;
}

static uni_String uni_io_read_all(void) {
    fflush(stdout);
    uni_String s = {0};
    uint8_t buf[65536];
    size_t n;
    while ((n = fread(buf, 1, sizeof buf, stdin)) > 0) uni_string_push_bytes(&s, buf, (int64_t)n);
    return s;
}

/* ---------- os ---------- */

static bool uni_os_env(uni_str name, uni_String *out) {
    char *n = uni_cpath(name);
    const char *v = getenv(n);
    free(n);
    if (!v) return false;
    *out = uni_str_to_string((uni_str){(const uint8_t *)v, (int64_t)strlen(v)});
    return true;
}

static bool uni_os_cwd(uni_String *out, uni_String *err) {
    char buf[4096];
    if (!getcwd(buf, sizeof buf)) {
        *err = uni_io_error("read the current directory", (uni_str){0}, errno);
        return false;
    }
    *out = uni_str_to_string((uni_str){(const uint8_t *)buf, (int64_t)strlen(buf)});
    return true;
}

static UNI_NORETURN void uni_os_exit(int64_t code) {
    fflush(stdout);
    fflush(stderr);
    exit((int)(code & 255));
}

/* ---------- process ---------- */

/* Starts `program` (looked up on PATH) with `args`; `out_fd` is where its standard output
 * goes, or -1 to share ours. */
static bool uni_spawn(uni_str program, uni_Slice_str args, int out_fd, pid_t *pid, uni_String *err) {
    fflush(stdout);
    fflush(stderr);
    char **argv = (char **)uni_alloc(sizeof(char *) * (size_t)(args.len + 2));
    argv[0] = uni_cpath(program);
    for (int64_t i = 0; i < args.len; i++) argv[i + 1] = uni_cpath(args.ptr[i]);
    argv[args.len + 1] = NULL;
    posix_spawn_file_actions_t fa;
    posix_spawn_file_actions_init(&fa);
    if (out_fd >= 0) posix_spawn_file_actions_adddup2(&fa, out_fd, 1);
    int code = posix_spawnp(pid, argv[0], &fa, NULL, argv, environ);
    posix_spawn_file_actions_destroy(&fa);
    for (int64_t i = 0; i < args.len + 1; i++) free(argv[i]);
    free(argv);
    if (code != 0) {
        *err = uni_io_error("run", program, code);
        return false;
    }
    return true;
}

/* The exit status, or 128 plus the signal that stopped the process. */
static int64_t uni_wait(pid_t pid) {
    int status = 0;
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {}
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    if (WIFSIGNALED(status)) return 128 + WTERMSIG(status);
    return 1;
}

static bool uni_process_run(uni_str program, uni_Slice_str args, int64_t *out, uni_String *err) {
    pid_t pid;
    if (!uni_spawn(program, args, -1, &pid, err)) return false;
    *out = uni_wait(pid);
    return true;
}

static bool uni_process_output(uni_str program, uni_Slice_str args, uni_String *out, uni_String *err) {
    int fds[2];
    if (pipe(fds) != 0) {
        *err = uni_io_error("run", program, errno);
        return false;
    }
    pid_t pid;
    if (!uni_spawn(program, args, fds[1], &pid, err)) {
        close(fds[0]);
        close(fds[1]);
        return false;
    }
    close(fds[1]);
    uni_read_fd(fds[0], out);
    close(fds[0]);
    int64_t status = uni_wait(pid);
    if (status != 0) {
        uni_string_drop(out);
        *err = (uni_String){0};
        char msg[64];
        snprintf(msg, sizeof msg, "\" exited with status %lld", (long long)status);
        uni_string_push(err, (uni_str){(const uint8_t *)"\"", 1});
        uni_string_push(err, program);
        uni_string_push(err, (uni_str){(const uint8_t *)msg, (int64_t)strlen(msg)});
        return false;
    }
    return true;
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

/* No `SIGPIPE` when the other side has closed, and not inherited by child processes. */
static void uni_sock_setup(int fd) {
    fcntl(fd, F_SETFD, FD_CLOEXEC);
#ifdef SO_NOSIGPIPE
    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
}

/* Randomness from the operating system, mixed into a per-thread generator. */
static uint64_t uni_sys_random_u64(void) {
    static _Thread_local uint64_t s[2];
    static _Thread_local bool seeded;
    if (!seeded) {
        int fd = open("/dev/urandom", O_RDONLY);
        bool ok = fd >= 0 && read(fd, s, sizeof s) == (ssize_t)sizeof s;
        if (fd >= 0) close(fd);
        if (!ok) {
            struct timespec ts;
            clock_gettime(CLOCK_REALTIME, &ts);
            s[0] = (uint64_t)ts.tv_nsec * 0x9E3779B97F4A7C15ull ^ (uint64_t)ts.tv_sec;
            s[1] = (uint64_t)(uintptr_t)&ts ^ 0xD1B54A32D192ED03ull;
        }
        if (!s[0] && !s[1]) s[1] = 1;
        seeded = true;
    }
    /* xorshift128+ */
    uint64_t a = s[0], b = s[1];
    s[0] = b;
    a ^= a << 23;
    s[1] = a ^ b ^ (a >> 17) ^ (b >> 26);
    return s[1] + b;
}

static int64_t uni_sys_unix_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* Minutes east of UTC for local time at `unix_ms`. */
static int64_t uni_sys_utc_offset_min(int64_t unix_ms) {
    time_t t = (time_t)(unix_ms / 1000);
    struct tm lt;
    if (!localtime_r(&t, &lt)) return 0;
    return (int64_t)lt.tm_gmtoff / 60;
}

static uni_String uni_net_error(const char *what, uni_str host, int64_t port, const char *reason) {
    uni_String e = {0};
    uni_string_push(&e, (uni_str){(const uint8_t *)"cannot ", 7});
    uni_string_push(&e, (uni_str){(const uint8_t *)what, (int64_t)strlen(what)});
    if (host.ptr) {
        char p[32];
        int n = snprintf(p, sizeof p, ":%lld", (long long)port);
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

/* Resolves `host` and connects (`listen == false`) or binds and listens. */
static bool uni_sys_tcp_open(uni_str host, int64_t port, bool listen_, int64_t *out, uni_String *err) {
    const char *what = listen_ ? "listen on" : "connect to";
    if (port < 0 || port > 65535) {
        *err = uni_net_error(what, host, port, "the port must be from 0 to 65535");
        return false;
    }
    char *h = uni_cpath(host);
    char p[16];
    snprintf(p, sizeof p, "%lld", (long long)port);
    struct addrinfo hints = {0}, *res = NULL;
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    if (listen_) hints.ai_flags = AI_PASSIVE;
    int rc = getaddrinfo(host.len ? h : NULL, p, &hints, &res);
    free(h);
    if (rc != 0) {
        *err = uni_net_error(what, host, port, gai_strerror(rc));
        return false;
    }
    int fd = -1, code = 0;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) {
            code = errno;
            continue;
        }
        uni_sock_setup(fd);
        if (listen_) {
            int one = 1;
            setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
            if (bind(fd, a->ai_addr, a->ai_addrlen) == 0 && listen(fd, 128) == 0) break;
        } else {
            if (connect(fd, a->ai_addr, a->ai_addrlen) == 0) {
                int one = 1;
                setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
                break;
            }
        }
        code = errno;
        close(fd);
        fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        *err = uni_net_error(what, host, port, strerror(code ? code : ECONNREFUSED));
        return false;
    }
    *out = fd;
    return true;
}

static bool uni_sys_tcp_accept(int64_t fd, int64_t *out, uni_String *err) {
    for (;;) {
        int c = accept((int)fd, NULL, NULL);
        if (c >= 0) {
            uni_sock_setup(c);
            int one = 1;
            setsockopt(c, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
            *out = c;
            return true;
        }
        if (errno == EINTR || errno == ECONNABORTED) continue;
        *err = uni_net_error("accept a connection", (uni_str){0}, 0, strerror(errno));
        return false;
    }
}

static int64_t uni_sys_local_port(int64_t fd) {
    struct sockaddr_storage a;
    socklen_t n = sizeof a;
    if (getsockname((int)fd, (struct sockaddr *)&a, &n) != 0) return -1;
    if (a.ss_family == AF_INET) return ntohs(((struct sockaddr_in *)&a)->sin_port);
    if (a.ss_family == AF_INET6) return ntohs(((struct sockaddr_in6 *)&a)->sin6_port);
    return -1;
}

/* Up to `max` bytes; none at the end of the stream. */
static bool uni_sys_read(int64_t fd, int64_t max, uni_String *out, uni_String *err) {
    if (max <= 0) max = 65536;
    uni_String b = {0};
    b.ptr = (uint8_t *)uni_alloc((size_t)max);
    b.cap = max;
    for (;;) {
        ssize_t n = recv((int)fd, b.ptr, (size_t)max, 0);
        if (n >= 0) {
            b.len = n;
            *out = b;
            return true;
        }
        if (errno == EINTR) continue;
        free(b.ptr);
        *err = uni_net_error("read from the connection", (uni_str){0}, 0, strerror(errno));
        return false;
    }
}

static bool uni_sys_write(int64_t fd, uni_str data, uni_String *err) {
    int64_t done = 0;
    while (done < data.len) {
        ssize_t n = send((int)fd, data.ptr + done, (size_t)(data.len - done), MSG_NOSIGNAL);
        if (n < 0) {
            if (errno == EINTR) continue;
            *err = uni_net_error("write to the connection", (uni_str){0}, 0, strerror(errno));
            return false;
        }
        done += n;
    }
    return true;
}

static void uni_sys_close(int64_t fd) {
    if (fd >= 0) close((int)fd);
}

static void uni_sys_shutdown_write(int64_t fd) {
    shutdown((int)fd, SHUT_WR);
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
