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
