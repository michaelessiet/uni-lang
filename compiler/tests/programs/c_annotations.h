/* Declarations written as Apple's C headers write them: nullability qualifiers on pointers and
 * function pointers (`qsort`'s comparator is `int (* _Nonnull)(const void *, const void *)`),
 * attributes on function pointer types and parameters, and blocks beside them. A compiler that
 * does not know the qualifiers, such as gcc, reads them as nothing. */
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#ifndef __clang__
#define _Nonnull
#define _Nullable
#define _Null_unspecified
#endif

#ifdef __clang__
#define ann_noescape __attribute__((__noescape__))
#else
#define ann_noescape
#endif

typedef int (*_Nullable ann_compare)(const void *_Nonnull, const void *_Nonnull);

typedef struct ann_stream {
    void *_Nullable cookie;
    int64_t (*_Nullable read)(void *_Nullable cookie, int64_t n);
    const char *_Nullable *_Nonnull names;
    int32_t count;
} AnnStream;

/* Blocks, where the compiler has them: the declarations around them still work. */
#ifdef __BLOCKS__
typedef void (^ann_block)(int32_t);
void ann_each(int32_t n, ann_block _Nonnull body);
int ann_sort_b(void *_Nonnull base, size_t n, size_t width, int (^_Nonnull compar)(const void *, const void *));
#endif

static inline void ann_sort(void *_Nonnull base, size_t n, size_t width, int (*_Nonnull compar)(const void *, const void *) ann_noescape) {
    qsort(base, n, width, compar);
}

static inline int ann_sort_with(void *_Nonnull base, size_t n, size_t width, ann_compare compar) {
    if (compar == NULL) return 0;
    qsort(base, n, width, compar);
    return 1;
}

static inline int64_t ann_pull(AnnStream *_Nonnull s, int64_t n) {
    return s->read ? s->read(s->cookie, n) : -1;
}

static inline const char *_Nullable ann_name(const AnnStream *_Nonnull s, int32_t i) {
    return i < s->count ? s->names[i] : NULL;
}

static inline void *_Null_unspecified ann_cookie(AnnStream *_Nonnull s) __attribute__((warn_unused_result));
static inline void *_Null_unspecified ann_cookie(AnnStream *_Nonnull s) {
    return s->cookie;
}

/* A callback that must not return, as `exit` itself is declared: called only on failure. */
static inline int32_t ann_check(int32_t status, void (*_Nonnull fail)(int32_t) __attribute__((noreturn))) {
    if (status != 0) fail(status);
    return status;
}
