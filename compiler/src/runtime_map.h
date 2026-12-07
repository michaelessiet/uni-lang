/* Hash maps and sets that keep insertion order: included only in programs that use them.
 *
 * Entries live in arrays in the order they were added (keys, values and their hashes); an
 * open-addressing index of twice the entry capacity maps a hash to its entry. Removing an
 * entry leaves a hole that iteration skips, and the holes are squeezed out when the arrays
 * would otherwise grow. Each key and value type gets its own lookup code; the bookkeeping
 * here only needs the hashes and the element sizes. */

typedef struct uni_mapcore {
    uint64_t *hashes;   /* one per entry; 0 marks a removed entry */
    int64_t *index;     /* 0 empty, -1 a removed entry, otherwise the entry number + 1 */
    int64_t len;        /* live entries */
    int64_t used;       /* entries in the arrays, live or removed */
    int64_t cap;
    int64_t mask;       /* index size - 1 */
} uni_mapcore;

static inline uint64_t uni_hash_mix(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

static inline uint64_t uni_hash_combine(uint64_t h, uint64_t x) {
    return uni_hash_mix(h ^ (x + 0x9e3779b97f4a7c15ULL + (h << 6) + (h >> 2)));
}

static uint64_t uni_hash_bytes(const uint8_t *p, int64_t n) {
    uint64_t h = 0x243f6a8885a308d3ULL ^ (uint64_t)n;
    while (n >= 8) {
        uint64_t k;
        memcpy(&k, p, 8);
        h = (h ^ uni_hash_mix(k)) * 0x9e3779b97f4a7c15ULL;
        p += 8;
        n -= 8;
    }
    /* The last 1 to 7 bytes, by loads of a fixed size: two 4-byte loads that overlap when there
       are fewer than 8, or the first, middle and last byte when there are fewer than 4. Either
       way every byte is read. A `memcpy` of `n` bytes into `k` would be a call that stores the
       bytes in pieces the next load cannot be forwarded from, so the load waited for the store
       to reach the cache, at the start of every lookup of a short key: a word count spent 40%
       longer than C in that wait. */
    uint64_t k = 0;
    if (n >= 4) {
        uint32_t a, b;
        memcpy(&a, p, 4);
        memcpy(&b, p + n - 4, 4);
        k = ((uint64_t)a << 32) | b;
    } else if (n > 0) {
        k = ((uint64_t)p[0] << 16) | ((uint64_t)p[n >> 1] << 8) | p[n - 1];
    }
    return uni_hash_mix(h ^ k);
}

static inline uint64_t uni_hash_str(uni_str s) {
    return uni_hash_bytes(s.ptr, s.len);
}

/* Hashes are never 0, which marks a removed entry. */
static inline uint64_t uni_hash_final(uint64_t h) {
    return h ? h : 1;
}

static void uni_map_reindex(uni_mapcore *c, int64_t slots) {
    free(c->index);
    c->index = (int64_t *)uni_alloc_zeroed((size_t)slots, sizeof *c->index);
    c->mask = slots - 1;
    for (int64_t e = 0; e < c->used; e++) {
        uint64_t h = c->hashes[e];
        if (!h) continue;
        uint64_t s = h & (uint64_t)c->mask;
        while (c->index[s]) s = (s + 1) & (uint64_t)c->mask;
        c->index[s] = e + 1;
    }
}

static void *uni_realloc_array(void *p, int64_t n, size_t elem) {
    if (elem == 0) return p;
    void *r = realloc(p, (size_t)n * elem);
    if (!r) uni_oom();
    return r;
}

/* Makes room for one more entry and returns its number; the caller stores its key and value. */
static int64_t uni_map_add(uni_mapcore *c, void **keys, size_t ks, void **vals, size_t vs, uint64_t h) {
    if (c->used == c->cap) {
        if (c->used >= 8 && c->len <= c->used / 2) {
            /* Squeeze out removed entries instead of growing. */
            int64_t w = 0;
            for (int64_t e = 0; e < c->used; e++) {
                if (!c->hashes[e]) continue;
                if (w != e) {
                    c->hashes[w] = c->hashes[e];
                    memcpy((char *)*keys + (size_t)w * ks, (char *)*keys + (size_t)e * ks, ks);
                    if (vs) memcpy((char *)*vals + (size_t)w * vs, (char *)*vals + (size_t)e * vs, vs);
                }
                w++;
            }
            c->used = w;
        } else {
            int64_t cap = c->cap ? c->cap * 2 : 8;
            c->hashes = (uint64_t *)uni_realloc_array(c->hashes, cap, sizeof *c->hashes);
            *keys = uni_realloc_array(*keys, cap, ks);
            *vals = uni_realloc_array(*vals, cap, vs);
            c->cap = cap;
        }
        uni_map_reindex(c, c->cap * 2);
    }
    uint64_t s = h & (uint64_t)c->mask;
    while (c->index[s] > 0) s = (s + 1) & (uint64_t)c->mask;
    c->index[s] = c->used + 1;
    c->hashes[c->used] = h;
    c->len++;
    return c->used++;
}

/* Forgets entry `e`; the caller has already dropped or taken its key and value. */
static void uni_map_unlink(uni_mapcore *c, int64_t e) {
    uint64_t s = c->hashes[e] & (uint64_t)c->mask;
    while (c->index[s] != e + 1) s = (s + 1) & (uint64_t)c->mask;
    c->index[s] = -1;
    c->hashes[e] = 0;
    if (--c->len == 0) {
        c->used = 0;
        memset(c->index, 0, sizeof *c->index * (size_t)(c->mask + 1));
    }
}

/* Forgets every entry, keeping the memory. */
static void uni_map_reset(uni_mapcore *c) {
    c->len = 0;
    c->used = 0;
    if (c->index) memset(c->index, 0, sizeof *c->index * (size_t)(c->mask + 1));
}

static void uni_map_free(uni_mapcore *c, void *keys, void *vals) {
    free(c->hashes);
    free(c->index);
    free(keys);
    free(vals);
}

static UNI_NORETURN void uni_missing_key(int line, int col) {
    uni_trap(line, col, "the key is not in the map");
}
