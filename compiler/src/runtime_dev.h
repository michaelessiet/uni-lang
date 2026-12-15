
/* ---------- live reload (`uni dev`) ----------
 *
 * A reloadable build is a host executable and, after each change, a shared library with
 * the new code. The runtime's state lives in the host (UNI_GLOBAL), and every call between
 * the program's functions goes through a table of cells the host keeps, one per function:
 * loading a library points the cells at its functions, so code that was already running
 * calls the new ones from then on. Tasks keep the code they started with.
 */
#include <dlfcn.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <errno.h>
#include <fcntl.h>
#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0
#endif

typedef struct uni_dev_field {
    const char *name;
    const char *type;
    uint64_t hash; /* of the field type's whole layout: equal means the bytes mean the same */
    size_t offset;
    size_t size;
} uni_dev_field;

typedef struct uni_dev_type {
    const char *name;
    uint64_t hash;
    size_t size;
    int nfields;
    const uni_dev_field *fields;
} uni_dev_type;

/* One version of the program: the host's own code, or a library loaded later. */
typedef struct uni_dev_unit {
    const uni_dev_type *types;
    int ntypes;
    int (*run)(void);
} uni_dev_unit;

UNI_GLOBAL char **uni_dev_keys;
UNI_GLOBAL void ***uni_dev_cells;
UNI_GLOBAL int64_t uni_dev_nslots, uni_dev_slot_cap, uni_dev_cell_cap;
UNI_GLOBAL int uni_dev_sock UNI_INIT(-1);
UNI_GLOBAL const uni_dev_unit *uni_dev_current;
UNI_GLOBAL jmp_buf uni_dev_jmp;
UNI_GLOBAL char uni_dev_line[4200];
UNI_GLOBAL int uni_dev_line_len;
/* State handed from the version that was stopped to the one that starts: its bytes, and
 * the layouts it was built with. */
UNI_GLOBAL void *uni_dev_kept;
UNI_GLOBAL const uni_dev_unit *uni_dev_kept_unit;
UNI_GLOBAL const char *uni_dev_kept_name;
UNI_GLOBAL uint64_t uni_dev_kept_hash;
UNI_GLOBAL size_t uni_dev_kept_size;

/* The cells by a hash of their keys: each entry is a cell's index plus one, or 0. */
UNI_GLOBAL int64_t *uni_dev_index;
UNI_GLOBAL int64_t uni_dev_index_cap;

static uint64_t uni_dev_hash(const char *s) {
    uint64_t h = UINT64_C(0xcbf29ce484222325);
    for (; *s; s++) h = (h ^ (uint8_t)*s) * UINT64_C(0x100000001b3);
    return h;
}

static void uni_dev_index_put(int64_t slot) {
    uint64_t mask = (uint64_t)uni_dev_index_cap - 1;
    for (uint64_t i = uni_dev_hash(uni_dev_keys[slot]) & mask;; i = (i + 1) & mask) {
        if (!uni_dev_index[i]) {
            uni_dev_index[i] = slot + 1;
            return;
        }
    }
}

/* The cell for a function, by its name and signature; made on first use. Also the cell of
 * a function's first line (`@line:NAME`), which a version that moved it sets. */
UNI_UNUSED static void **uni_dev_slot(const char *key) {
    if (uni_dev_index_cap) {
        uint64_t mask = (uint64_t)uni_dev_index_cap - 1;
        for (uint64_t i = uni_dev_hash(key) & mask; uni_dev_index[i]; i = (i + 1) & mask)
            if (strcmp(uni_dev_keys[uni_dev_index[i] - 1], key) == 0) return uni_dev_cells[uni_dev_index[i] - 1];
    }
    if (uni_dev_nslots == uni_dev_slot_cap) {
        uni_grow((void **)&uni_dev_keys, &uni_dev_slot_cap, uni_dev_nslots + 1, sizeof *uni_dev_keys);
        uni_grow((void **)&uni_dev_cells, &uni_dev_cell_cap, uni_dev_nslots + 1, sizeof *uni_dev_cells);
    }
    uni_dev_keys[uni_dev_nslots] = strdup(key);
    uni_dev_cells[uni_dev_nslots] = (void **)calloc(1, sizeof(void *));
    int64_t slot = uni_dev_nslots++;
    if (uni_dev_nslots * 2 > uni_dev_index_cap) {
        free(uni_dev_index);
        uni_dev_index_cap = uni_dev_index_cap ? uni_dev_index_cap * 2 : 4096;
        uni_dev_index = (int64_t *)calloc((size_t)uni_dev_index_cap, sizeof *uni_dev_index);
        for (int64_t i = 0; i < uni_dev_nslots; i++) uni_dev_index_put(i);
    } else {
        uni_dev_index_put(slot);
    }
    return uni_dev_cells[slot];
}

UNI_UNUSED static void uni_dev_say(const char *fmt, ...) {
    if (uni_dev_sock < 0) return;
    char buf[2048];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(buf, sizeof buf - 1, fmt, ap);
    va_end(ap);
    if (n < 0) return;
    if (n > (int)sizeof buf - 2) n = (int)sizeof buf - 2;
    buf[n++] = '\n';
    for (int off = 0; off < n;) {
        ssize_t w = send(uni_dev_sock, buf + off, (size_t)(n - off), MSG_NOSIGNAL);
        if (w <= 0) {
            if (w < 0 && (errno == EAGAIN || errno == EINTR)) continue;
            return;
        }
        off += (int)w;
    }
}

/* `uni dev` sends SIGURG after new code, so that a program waiting in `poll` or a sleep
 * wakes and reaches its next safe point now rather than when its wait ends. Calls that
 * waiting can be interrupted in are restarted (SA_RESTART); `poll` and `nanosleep` return
 * early, as they may for any signal. */
static void uni_dev_wake(int sig) {
    (void)sig;
}

/* Connects to `uni dev`, which says where it listens in UNI_DEV_SOCK. */
UNI_UNUSED static void uni_dev_init(void) {
    const char *path = getenv("UNI_DEV_SOCK");
    if (!path || !*path) return;
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = uni_dev_wake;
    sa.sa_flags = SA_RESTART;
    sigemptyset(&sa.sa_mask);
    sigaction(SIGURG, &sa, NULL);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return;
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof addr);
    addr.sun_family = AF_UNIX;
    strncpy(addr.sun_path, path, sizeof addr.sun_path - 1);
    if (connect(fd, (struct sockaddr *)&addr, sizeof addr) != 0) {
        close(fd);
        return;
    }
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK);
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    uni_dev_sock = fd;
}

UNI_UNUSED static const uni_dev_type *uni_dev_find_type(const uni_dev_unit *u, const char *name) {
    for (int i = 0; u && i < u->ntypes; i++)
        if (strcmp(u->types[i].name, name) == 0) return &u->types[i];
    return NULL;
}

/* Loads a library and lets it point the function cells at its code. */
UNI_UNUSED static bool uni_dev_load(const char *path) {
    void *h = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        uni_dev_say("failed %s", dlerror());
        return false;
    }
    void (*entry)(void) = (void (*)(void))dlsym(h, "uni_dev_entry");
    if (!entry) {
        uni_dev_say("failed the library has no entry point");
        return false;
    }
    entry();
    return true;
}

/* A safe point: takes what `uni dev` has sent, if anything. `load PATH` swaps the code in
 * and carries on. `restart PATH` starts `main` again in the new code; it is taken only
 * where the program's state was handed over (`state`), which the new `main` gets back from
 * `dev.keep`. */
UNI_UNUSED static void uni_dev_poll(void *state, size_t size, const char *type, uint64_t hash) {
    if (uni_dev_sock < 0) return;
    for (;;) {
        char *nl = memchr(uni_dev_line, '\n', (size_t)uni_dev_line_len);
        if (!nl) {
            if (uni_dev_line_len >= (int)sizeof uni_dev_line - 1) uni_dev_line_len = 0;
            ssize_t got = recv(uni_dev_sock, uni_dev_line + uni_dev_line_len, sizeof uni_dev_line - 1 - (size_t)uni_dev_line_len, 0);
            if (got <= 0) {
                if (got == 0) {
                    /* `uni dev` is gone: so is the reason to run. */
                    fflush(stdout);
                    _exit(0);
                }
                return;
            }
            uni_dev_line_len += (int)got;
            continue;
        }
        *nl = 0;
        bool restart = strncmp(uni_dev_line, "restart ", 8) == 0;
        if (restart && !state) {
            /* Not here: at the next `dev.checkpoint(mut state)`. */
            *nl = '\n';
            return;
        }
        char cmd[4200];
        strcpy(cmd, uni_dev_line);
        int used = (int)(nl - uni_dev_line) + 1;
        memmove(uni_dev_line, uni_dev_line + used, (size_t)(uni_dev_line_len - used));
        uni_dev_line_len -= used;
        if (strncmp(cmd, "load ", 5) == 0) {
            if (uni_dev_load(cmd + 5)) uni_dev_say("loaded");
        } else if (restart) {
#ifdef UNI_DEV_ASYNC
            /* Other tasks hold values the old code laid out: `main` cannot leave them. */
            int64_t alive = uni_dev_tasks_alive();
            if (alive) {
                uni_dev_say("busy %lld", (long long)alive);
                continue;
            }
            uni_dev_loop_reset();
#endif
            /* The state moves out of the frame that is about to be abandoned. */
            free(uni_dev_kept);
            uni_dev_kept = malloc(size ? size : 1);
            memcpy(uni_dev_kept, state, size);
            uni_dev_kept_unit = uni_dev_current;
            uni_dev_kept_name = type;
            uni_dev_kept_hash = hash;
            uni_dev_kept_size = size;
            if (!uni_dev_load(cmd + 8)) {
                free(uni_dev_kept);
                uni_dev_kept = NULL;
                continue;
            }
            fflush(stdout);
            longjmp(uni_dev_jmp, 1);
        }
    }
}

/* Copies into `dst` (a value of the new type `nt`) the fields of `src` (the old type `ot`)
 * that have the same name and mean the same; fields that are new keep the values `dst`
 * was made with. What could not be carried over is noted. */
UNI_UNUSED static void uni_dev_overlay(char *dst, const uni_dev_type *nt, const char *src, const uni_dev_type *ot, const uni_dev_unit *old, char *notes, size_t cap) {
    size_t at = strlen(notes);
#define UNI_DEV_NOTE(...) (at += (size_t)snprintf(notes + at, at < cap ? cap - at : 0, __VA_ARGS__), at = at < cap ? at : cap - 1)
    for (int i = 0; i < nt->nfields; i++) {
        const uni_dev_field *nf = &nt->fields[i];
        const uni_dev_field *of = NULL;
        for (int j = 0; j < ot->nfields; j++)
            if (strcmp(ot->fields[j].name, nf->name) == 0) of = &ot->fields[j];
        if (!of) {
            UNI_DEV_NOTE("%s%s.%s is new", at ? "; " : "", nt->name, nf->name);
            continue;
        }
        if (of->hash == nf->hash && of->size == nf->size) {
            memcpy(dst + nf->offset, src + of->offset, nf->size);
            continue;
        }
        const uni_dev_type *nt2 = uni_dev_find_type(uni_dev_current, nf->type);
        const uni_dev_type *ot2 = uni_dev_find_type(old, of->type);
        if (nt2 && ot2 && strcmp(nf->type, of->type) == 0) {
            notes[at] = 0;
            uni_dev_overlay(dst + nf->offset, nt2, src + of->offset, ot2, old, notes, cap);
            at = strlen(notes);
        } else {
            UNI_DEV_NOTE("%s%s.%s starts again (its type changed)", at ? "; " : "", nt->name, nf->name);
        }
    }
    for (int j = 0; j < ot->nfields; j++) {
        bool still = false;
        for (int i = 0; i < nt->nfields; i++) still |= strcmp(nt->fields[i].name, ot->fields[j].name) == 0;
        if (!still) UNI_DEV_NOTE("%s%s.%s is gone", at ? "; " : "", ot->name, ot->fields[j].name);
    }
    notes[at] = 0;
#undef UNI_DEV_NOTE
}

/* `dev.keep(value)`: the value as given, or, after a restart that handed state over, with
 * that state put into it. */
UNI_UNUSED static void uni_dev_keep(void *fresh, size_t size, const char *type, uint64_t hash) {
    if (!uni_dev_kept) return;
    char notes[1500];
    notes[0] = 0;
    const uni_dev_type *nt = uni_dev_find_type(uni_dev_current, type);
    const uni_dev_type *ot = uni_dev_find_type(uni_dev_kept_unit, uni_dev_kept_name);
    if (hash == uni_dev_kept_hash && size == uni_dev_kept_size && strcmp(type, uni_dev_kept_name) == 0) {
        memcpy(fresh, uni_dev_kept, size);
        uni_dev_say("kept");
    } else if (nt && ot && strcmp(type, uni_dev_kept_name) == 0) {
        uni_dev_overlay((char *)fresh, nt, (const char *)uni_dev_kept, ot, uni_dev_kept_unit, notes, sizeof notes);
        uni_dev_say("kept %s", notes);
    } else {
        uni_dev_say("lost the state is now a `%s`, not a `%s`", type, uni_dev_kept_name);
    }
    free(uni_dev_kept);
    uni_dev_kept = NULL;
}

/* The host's `main`: runs the newest version's `main`, again after each restart. */
UNI_UNUSED static int uni_dev_main(void (*entry)(void)) {
    uni_dev_init();
    entry();
    if (setjmp(uni_dev_jmp)) uni_dev_say("restarted");
    else uni_dev_say("started");
    return uni_dev_current->run();
}
