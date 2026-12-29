/* Hash maps and sets that keep insertion order: included only in programs that use them.
 *
 * Entries live in arrays in the order they were added (keys, values and their hashes); an
 * open-addressing index of twice the entry capacity maps a hash to its entry. Removing an
 * entry leaves a hole that iteration skips, and the holes are squeezed out when the arrays
 * would otherwise grow, or when three entries of four are holes, which also gives back the
 * memory of a map that was once much larger. Each key and value type gets its own lookup code;
 * the bookkeeping here only needs the hashes and the element sizes. */

typedef struct uni_mapcore {
    uint64_t *hashes;   /* one per entry; 0 marks a removed entry */
    int64_t *index;     /* 0 empty, -1 a removed entry, otherwise the entry number + 1 */
    int64_t len;        /* live entries */
    int64_t used;       /* entries in the arrays, live or removed */
    int64_t first;      /* no live entry before this one: a queue is emptied from its front */
    int64_t mask;       /* index size - 1; the index has two slots for each entry there is room for */
} uni_mapcore;

static inline int64_t uni_map_cap(const uni_mapcore *c) {
    return (c->mask + 1) / 2;
}

/* Mixes the bits of `x` (the finalizer of SplitMix64): for values of a type with a few, such as
 * `bool` and the tags of enums, and for combining hashes that are already keyed. */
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

/* Map and Set keys are hashed under the process's random key (`uni_hash_key`, runtime.h). An
 * unkeyed hash can be inverted: keys that all land in one slot can be worked out offline, and a
 * request body of them (JSON objects and forms are maps of text) makes every insert walk all
 * the others, seconds of work for a few megabytes. With a key nobody outside the process knows,
 * no one can tell which keys collide.
 *
 * The hash is of the family of Go's runtime hash, aHash's fallback and foldhash: keyed and fast,
 * not a cryptographic function of the key. Its step is the folded multiply below, whose two
 * operands both carry key bits. SipHash-1-3, which Rust's maps use, made a word count 41% slower
 * (decision 0034). */

/* The 128-bit product of `a` and `b`, its halves folded together. */
static inline uint64_t uni_fold_mul(uint64_t a, uint64_t b) {
    unsigned __int128 r = (unsigned __int128)a * b;
    return (uint64_t)r ^ (uint64_t)(r >> 64);
}

/* A number is one 64-bit word. It is hashed as aHash hashes one (the hash of Rust's `hashbrown`
 * before foldhash): the word, xored with half of the key, is multiplied by a constant and the
 * 128-bit product folded, and the result folded by a multiply with the other half; that keyed
 * product decides the position, and no one who does not know the key can tell which numbers
 * land together. */
static inline uint64_t uni_hash_int(uint64_t m) {
    uint64_t b = uni_fold_mul(m ^ uni_hash_key[0], 0x5851f42d4c957f2dULL);
    uint64_t h = uni_fold_mul(b, uni_hash_key[1] | 1);
    int r = (int)(b & 63);
    return (h << r) | (h >> ((64 - r) & 63));
}

static inline uint64_t uni_load64(const uint8_t *p) {
    uint64_t v;
    memcpy(&v, p, 8);
    return v;
}

static inline uint64_t uni_load32(const uint8_t *p) {
    uint32_t v;
    memcpy(&v, p, 4);
    return v;
}

/* Text and bytes, under the key's other two words (k2, k3):
 *
 * - Up to 16 bytes are read as two words `a` and `b`: the first and last 8 bytes, the first and
 *   last 4, or the first, middle and last byte. The reads overlap rather than pad, so for a
 *   given length every byte is read and the two words decide the input. Loads of a fixed size
 *   matter: a `memcpy` of `n` bytes is a call that stores the bytes in pieces the next load
 *   cannot be forwarded from, and a word count spent 40% longer than C waiting on that.
 * - Longer input folds each 16 bytes but the last into a running state, `s = fold(x ^ k2, y ^ s)`,
 *   and then takes its last 16 bytes (overlapping the chunk before) as `a` and `b` against `s`.
 * - The result is `fold(fold(a ^ k2, b ^ s) ^ k3, length ^ k2)`, where `s` starts as k3: the
 *   length is mixed in, so inputs that read the same words at different lengths ("ab" and "abb"
 *   read 'a', 'b', 'b') still differ.
 *
 * Why there are no collisions that hold whatever the key: the known ones in fast hashes
 * (MurmurHash2/3, CityHash) are differentials that pass through steps the key does not enter,
 * multiplies by constants and shifts, so a pair of inputs that cancel does so under every seed.
 * Here every multiply takes input xored with a secret word in one operand and with a secret or
 * key-dependent state in the other, so how a difference in the input carries through a step
 * depends on the key. A folded multiply has one weakness of its own, that an operand of zero
 * makes the product zero whatever the other ("blinding"), which here needs an input word equal
 * to a word of the key. What the hash does not promise is a cryptographic PRF's: a program that
 * shows an attacker enough of its hashes, or the order they produce, may let the key be learnt. */
static inline uint64_t uni_hash_bytes(const uint8_t *p, int64_t n) {
    const uint64_t k2 = uni_hash_key[2], k3 = uni_hash_key[3];
    uint64_t s = k3, a, b;
    if (__builtin_expect(n <= 16, 1)) {
        if (n >= 8) {
            a = uni_load64(p);
            b = uni_load64(p + n - 8);
        } else if (n >= 4) {
            a = uni_load32(p);
            b = uni_load32(p + n - 4);
        } else if (n > 0) {
            a = ((uint64_t)p[0] << 16) | ((uint64_t)p[n >> 1] << 8) | p[n - 1];
            b = 0;
        } else {
            a = b = 0;
        }
    } else {
        const uint8_t *end = p + n;
        while (end - p > 16) {
            s = uni_fold_mul(uni_load64(p) ^ k2, uni_load64(p + 8) ^ s);
            p += 16;
        }
        a = uni_load64(end - 16);
        b = uni_load64(end - 8);
    }
    return uni_fold_mul(uni_fold_mul(a ^ k2, b ^ s) ^ k3, (uint64_t)n ^ k2);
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

/* Moves the live entries together, in their order. The index is made again after it. */
static void uni_map_squeeze(uni_mapcore *c, void **keys, size_t ks, void **vals, size_t vs) {
    int64_t w = 0;
    for (int64_t e = c->first; e < c->used; e++) {
        if (!c->hashes[e]) continue;
        if (w != e) {
            c->hashes[w] = c->hashes[e];
            memcpy((char *)*keys + (size_t)w * ks, (char *)*keys + (size_t)e * ks, ks);
            if (vs) memcpy((char *)*vals + (size_t)w * vs, (char *)*vals + (size_t)e * vs, vs);
        }
        w++;
    }
    c->used = w;
    c->first = 0;
}

/* Gives the arrays room for `cap` entries, and makes the index for it. */
static void uni_map_resize(uni_mapcore *c, void **keys, size_t ks, void **vals, size_t vs, int64_t cap) {
    if (cap != uni_map_cap(c)) {
        c->hashes = (uint64_t *)uni_realloc_array(c->hashes, cap, sizeof *c->hashes);
        *keys = uni_realloc_array(*keys, cap, ks);
        *vals = uni_realloc_array(*vals, cap, vs);
    }
    uni_map_reindex(c, cap * 2);
}

/* Makes room for one more entry and returns its number; the caller stores its key and value. */
static int64_t uni_map_add(uni_mapcore *c, void **keys, size_t ks, void **vals, size_t vs, uint64_t h) {
    int64_t cap = uni_map_cap(c);
    if (c->used == cap) {
        if (c->used >= 8 && c->len <= c->used / 2) {
            /* Squeeze out removed entries instead of growing. */
            uni_map_squeeze(c, keys, ks, vals, vs);
        } else {
            cap = cap ? cap * 2 : 8;
        }
        uni_map_resize(c, keys, ks, vals, vs, cap);
    }
    uint64_t s = h & (uint64_t)c->mask;
    while (c->index[s] > 0) s = (s + 1) & (uint64_t)c->mask;
    c->index[s] = c->used + 1;
    c->hashes[c->used] = h;
    c->len++;
    return c->used++;
}

/* Forgets entry `e`; the caller has already dropped or taken its key and value. */
static void uni_map_unlink(uni_mapcore *c, void **keys, size_t ks, void **vals, size_t vs, int64_t e) {
    uint64_t s = c->hashes[e] & (uint64_t)c->mask;
    while (c->index[s] != e + 1) s = (s + 1) & (uint64_t)c->mask;
    c->index[s] = -1;
    c->hashes[e] = 0;
    c->len--;
    if (e == c->first)
        while (c->first < c->used && !c->hashes[c->first]) c->first++;
    if (c->len == 0 && c->mask < 64) {
        c->used = c->first = 0;
        memset(c->index, 0, sizeof *c->index * (size_t)(c->mask + 1));
    } else if (c->used >= 32 && c->len < c->used / 4) {
        /* At least as many entries were removed since the last time as are moved and looked at
         * here, and as many must be again before the next. */
        int64_t cap = 8;
        while (cap < c->len * 2) cap *= 2;
        uni_map_squeeze(c, keys, ks, vals, vs);
        uni_map_resize(c, keys, ks, vals, vs, cap);
    }
}

/* Forgets every entry, keeping the memory. */
static void uni_map_reset(uni_mapcore *c) {
    c->len = 0;
    c->used = c->first = 0;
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
