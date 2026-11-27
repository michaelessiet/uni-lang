/* The `io`, `fs`, `os` and `process` modules: included only in programs that use them.
 *
 * Each function that can fail returns whether it succeeded, writes its result through `out`
 * and, on failure, an error message through `err`; the generated code wraps that in a
 * `Result`. Paths and arguments arrive as `str` views and are copied with a NUL byte. */
#include <dirent.h>
#include <errno.h>
#include <spawn.h>
#include <sys/resource.h>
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
        const char *r = strerror(code);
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

/* The most memory the program has held at once, in bytes. */
static int64_t uni_os_peak_memory(void) {
    struct rusage u;
    if (getrusage(RUSAGE_SELF, &u) != 0) return 0;
#if defined(__APPLE__)
    return (int64_t)u.ru_maxrss;
#else
    return (int64_t)u.ru_maxrss * 1024;
#endif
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
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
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

/* `n` bytes from the operating system's cryptographic generator. */
static uni_String uni_sys_secure_random(int64_t n) {
    uni_String b = {0};
    if (n <= 0) return b;
    b.ptr = (uint8_t *)uni_alloc((size_t)n);
    b.len = b.cap = n;
    int64_t got = 0;
#if defined(__APPLE__)
    arc4random_buf(b.ptr, (size_t)n);
    got = n;
#else
    int fd = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
    while (fd >= 0 && got < n) {
        ssize_t r = read(fd, b.ptr + got, (size_t)(n - got));
        if (r <= 0) {
            if (r < 0 && errno == EINTR) continue;
            break;
        }
        got += r;
    }
    if (fd >= 0) close(fd);
#endif
    if (got < n) {
        fputs("panic: the operating system gave no random bytes\n", stderr);
        exit(101);
    }
    return b;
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

static struct {
    bool loaded;
    const char *problem;
    const void *(*TLS_client_method)(void);
    const void *(*TLS_server_method)(void);
    void *(*SSL_CTX_new)(const void *);
    void (*SSL_CTX_free)(void *);
    int (*SSL_CTX_set_default_verify_paths)(void *);
    void (*SSL_CTX_set_verify)(void *, int, void *);
    uint64_t (*SSL_CTX_set_options)(void *, uint64_t);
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
    long (*SSL_get_verify_result)(const void *);
    const char *(*X509_verify_cert_error_string)(long);
    unsigned long (*ERR_get_error)(void);
    void (*ERR_error_string_n)(unsigned long, char *, size_t);
    void (*ERR_clear_error)(void);
    void *client_ctx;
} uni_ssl;

static pthread_once_t uni_ssl_once = PTHREAD_ONCE_INIT;

static void uni_ssl_load_once(void) {
    /* Linux sonames, then macOS: Homebrew (Apple silicon and Intel), MacPorts, and 1.1. The
     * system's own /usr/lib/libssl.dylib is left out: macOS stops programs that load it. */
    const char *names[] = {getenv("UNI_LIBSSL"), "libssl.so.3", "libssl.so.1.1", "libssl.so", "libssl.3.dylib",
                           "/opt/homebrew/opt/openssl@3/lib/libssl.3.dylib", "/usr/local/opt/openssl@3/lib/libssl.3.dylib",
                           "/opt/homebrew/lib/libssl.3.dylib", "/usr/local/lib/libssl.3.dylib", "/opt/local/lib/libssl.3.dylib",
                           "/opt/homebrew/opt/openssl@1.1/lib/libssl.1.1.dylib", "/usr/local/opt/openssl@1.1/lib/libssl.1.1.dylib"};
    const char *crypto[] = {getenv("UNI_LIBCRYPTO"), "libcrypto.so.3", "libcrypto.so.1.1", "libcrypto.so", "libcrypto.3.dylib",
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
    UNI_SSL_SYM(h, SSL_CTX_set_default_verify_paths);
    UNI_SSL_SYM(h, SSL_CTX_set_verify);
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
    UNI_SSL_SYM(h, SSL_get_verify_result);
    UNI_SSL_SYM(c, X509_VERIFY_PARAM_set1_ip_asc);
    UNI_SSL_SYM(c, X509_verify_cert_error_string);
    UNI_SSL_SYM(c, ERR_get_error);
    UNI_SSL_SYM(c, ERR_error_string_n);
    UNI_SSL_SYM(c, ERR_clear_error);
    /* Optional: OpenSSL 3 calls an end of stream without `close_notify` an error unless told. */
    *(void **)&uni_ssl.SSL_CTX_set_options = dlsym(h, "SSL_CTX_set_options");
#undef UNI_SSL_SYM
    if (!ok) {
        uni_ssl.problem = "the OpenSSL library found lacks functions TLS needs (OpenSSL 1.1 or newer is required)";
        return;
    }
    void *ctx = uni_ssl.SSL_CTX_new(uni_ssl.TLS_client_method());
    if (!ctx || uni_ssl.SSL_CTX_set_default_verify_paths(ctx) != 1) {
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
    bool ok = ctx && uni_ssl.SSL_CTX_use_certificate_chain_file(ctx, c) == 1 && uni_ssl.SSL_CTX_use_PrivateKey_file(ctx, k, 1 /* PEM */) == 1 &&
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

static void uni_sys_tls_server_free(int64_t ctx) {
    if (ctx) uni_ssl.SSL_CTX_free((void *)(intptr_t)ctx);
}

/* ---------- operations on sockets ---------- */

enum { UNI_OP_READ, UNI_OP_WRITE, UNI_OP_ACCEPT, UNI_OP_TLS_CONNECT, UNI_OP_TLS_ACCEPT, UNI_OP_CONNECT };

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

static int uni_netop_attempt(uni_io *io) {
    uni_netop *op = (uni_netop *)io;
    char buf[256];
    switch (op->kind) {
    case UNI_OP_READ: {
        if (!op->val.ptr) {
            op->val.ptr = (uint8_t *)uni_alloc((size_t)op->max);
            op->val.cap = op->max;
        }
        int max = op->max > (1 << 30) ? (1 << 30) : (int)op->max;
        if (op->ssl) {
            uni_ssl.ERR_clear_error();
            int n = uni_ssl.SSL_read(op->ssl, op->val.ptr, max);
            if (n > 0) {
                op->val.len = n;
                return uni_netop_done(op, true);
            }
            if (uni_ssl_wants(op, n)) return 0;
            int e = uni_ssl.SSL_get_error(op->ssl, n);
            if (e == 6 /* ZERO_RETURN */ || (e == 5 /* SYSCALL */ && errno == 0)) return uni_netop_done(op, true);
            return uni_netop_fail(op, "read from the connection", e == 5 ? strerror(errno) : uni_ssl_reason(NULL, buf, sizeof buf));
        }
        ssize_t n = recv(op->io.fd, op->val.ptr, (size_t)max, 0);
        if (n >= 0) {
            op->val.len = n;
            return uni_netop_done(op, true);
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            op->io.events = POLLIN;
            return 0;
        }
        return uni_netop_fail(op, "read from the connection", strerror(errno));
    }
    case UNI_OP_WRITE:
        while (op->sent < op->data.len) {
            int64_t left = op->data.len - op->sent;
            int chunk = left > (1 << 30) ? (1 << 30) : (int)left;
            if (op->ssl) {
                uni_ssl.ERR_clear_error();
                int n = uni_ssl.SSL_write(op->ssl, op->data.ptr + op->sent, chunk);
                if (n > 0) {
                    op->sent += n;
                    continue;
                }
                if (uni_ssl_wants(op, n)) return 0;
                return uni_netop_fail(op, "write to the connection", uni_ssl_reason(NULL, buf, sizeof buf));
            }
            ssize_t n = send(op->io.fd, op->data.ptr + op->sent, (size_t)chunk, MSG_NOSIGNAL);
            if (n >= 0) {
                op->sent += n;
                continue;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
                op->io.events = POLLOUT;
                return 0;
            }
            return uni_netop_fail(op, "write to the connection", strerror(errno));
        }
        return uni_netop_done(op, true);
    case UNI_OP_ACCEPT: {
        int c = accept(op->io.fd, NULL, NULL);
        if (c >= 0) {
            uni_sock_setup(c);
            int one = 1;
            setsockopt(c, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
            op->ival = c;
            return uni_netop_done(op, true);
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR || errno == ECONNABORTED) {
            op->io.events = POLLIN;
            return 0;
        }
        return uni_netop_fail(op, "accept a connection", strerror(errno));
    }
    case UNI_OP_TLS_CONNECT:
    case UNI_OP_TLS_ACCEPT: {
        uni_ssl.ERR_clear_error();
        int r = op->kind == UNI_OP_TLS_CONNECT ? uni_ssl.SSL_connect(op->ssl) : uni_ssl.SSL_accept(op->ssl);
        if (r == 1) {
            op->ival = (int64_t)(intptr_t)op->ssl;
            op->ssl = NULL;
            return uni_netop_done(op, true);
        }
        if (uni_ssl_wants(op, r)) return 0;
        const char *why = uni_ssl_reason(op->ssl, buf, sizeof buf);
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
    if (op->ssl && (op->kind == UNI_OP_TLS_CONNECT || op->kind == UNI_OP_TLS_ACCEPT)) uni_ssl.SSL_free(op->ssl);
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
        uni_ssl.SSL_free(op->ssl);
        op->ssl = NULL;
    }
    uni_netop_fail(op, uni_netop_what(op->kind), "timed out");
}

/* `timeout_ms` of 0 or less means no limit. */
static void uni_netop_init(uni_netop *op, int kind, int64_t fd, int64_t tls, int64_t timeout_ms) {
    op->kind = kind;
    op->io.fd = (int)fd;
    op->io.attempt = uni_netop_attempt;
    op->io.cleanup = uni_netop_cleanup;
    op->io.expire = uni_netop_expire;
    op->io.deadline = timeout_ms > 0 ? uni_now_ms() + timeout_ms : 0;
    op->ssl = (void *)(intptr_t)tls;
}

static void uni_netop_read(uni_netop *op, int64_t fd, int64_t tls, int64_t max, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_READ, fd, tls, timeout_ms);
    op->max = max > 0 ? max : 65536;
}

static void uni_netop_write(uni_netop *op, int64_t fd, int64_t tls, uni_str data, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_WRITE, fd, tls, timeout_ms);
    uni_string_push(&op->data, data);
}

static void uni_netop_accept(uni_netop *op, int64_t fd, int64_t timeout_ms) {
    uni_netop_init(op, UNI_OP_ACCEPT, fd, 0, timeout_ms);
}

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

static bool uni_sys_tls_accept(int64_t ctx, int64_t fd, int64_t timeout_ms, int64_t *out, uni_String *err) {
    uni_netop op = {0};
    if (!uni_netop_tls_accept(&op, ctx, fd, timeout_ms)) {
        *err = op.err;
        return false;
    }
    return uni_netop_run(&op, out, NULL, err);
}

/* Resolves `host` and connects (`listen == false`) or binds and listens; the socket does not
 * block, and connecting waits in `poll()`. */
static bool uni_sys_tcp_open(uni_str host, int64_t port, bool listen_, int64_t timeout_ms, int64_t *out, uni_String *err) {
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
            if (bind(fd, a->ai_addr, a->ai_addrlen) == 0 && listen(fd, 512) == 0) break;
        } else {
            int r = connect(fd, a->ai_addr, a->ai_addrlen);
            if (r != 0 && errno == EINPROGRESS) {
                struct pollfd pf = {fd, POLLOUT, 0};
                int ready;
                while ((ready = poll(&pf, 1, timeout_ms > 0 ? (int)timeout_ms : -1)) < 0 && errno == EINTR) {}
                socklen_t n = sizeof code;
                code = 0;
                if (ready == 0) code = ETIMEDOUT;
                else getsockopt(fd, SOL_SOCKET, SO_ERROR, &code, &n);
                r = code == 0 ? 0 : -1;
                errno = code;
            }
            if (r == 0) {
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

/* Connecting from async code: name lookup may wait, so it runs on a worker thread. */
static void uni_netop_connect_run(uni_task *t) {
    uni_netop *op = (uni_netop *)t;
    uni_str host = {(const uint8_t *)op->host, (int64_t)strlen(op->host)};
    op->ok = uni_sys_tcp_open(host, op->port, false, op->max, &op->ival, &op->err);
    free(op->host);
    op->host = NULL;
    op->finish(op);
}

static void uni_netop_connect_drop(uni_task *t) {
    uni_netop *op = (uni_netop *)t;
    if (t->cancelled && op->ok) close((int)op->ival);
}

static uni_task *uni_netop_connect(uni_netop *op, uni_str host, int64_t port, int64_t timeout_ms) {
    op->kind = UNI_OP_CONNECT;
    op->max = timeout_ms;
    op->host = uni_cpath(host);
    op->port = port;
    op->io.hdr.run_job = uni_netop_connect_run;
    op->io.hdr.drop_job = uni_netop_connect_drop;
    uni_job_submit(&op->io.hdr);
    return &op->io.hdr;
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

static int64_t uni_sys_local_port(int64_t fd) {
    struct sockaddr_storage a;
    socklen_t n = sizeof a;
    if (getsockname((int)fd, (struct sockaddr *)&a, &n) != 0) return -1;
    if (a.ss_family == AF_INET) return ntohs(((struct sockaddr_in *)&a)->sin_port);
    if (a.ss_family == AF_INET6) return ntohs(((struct sockaddr_in6 *)&a)->sin6_port);
    return -1;
}

static void uni_sys_close(int64_t fd, int64_t tls) {
    if (tls) {
        uni_ssl.SSL_shutdown((void *)(intptr_t)tls);
        uni_ssl.SSL_free((void *)(intptr_t)tls);
    }
    if (fd >= 0) close((int)fd);
}

static void uni_sys_shutdown_write(int64_t fd, int64_t tls) {
    if (tls) uni_ssl.SSL_shutdown((void *)(intptr_t)tls);
    else shutdown((int)fd, SHUT_WR);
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

/* ---------- SQLite, through libsqlite3 loaded when first needed ---------- */

static struct {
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

static pthread_once_t uni_sqlite_once = PTHREAD_ONCE_INIT;

static void uni_sqlite_load_once(void) {
    /* Linux sonames, then macOS: the system's own library, Homebrew (Apple silicon and Intel)
     * and MacPorts. */
    const char *names[] = {getenv("UNI_LIBSQLITE3"), "libsqlite3.so.0", "libsqlite3.so", "/usr/lib/libsqlite3.dylib",
                           "/opt/homebrew/opt/sqlite/lib/libsqlite3.dylib", "/usr/local/opt/sqlite/lib/libsqlite3.dylib",
                           "/opt/local/lib/libsqlite3.dylib", "libsqlite3.dylib"};
    void *h = NULL;
    for (size_t i = 0; i < sizeof names / sizeof *names && !h; i++)
        if (names[i] && names[i][0]) h = dlopen(names[i], RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        uni_sqlite.problem = "SQLite needs libsqlite3, which was not found; install it (the libsqlite3-0 package on Debian and Ubuntu) or set UNI_LIBSQLITE3 to its file";
        return;
    }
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
