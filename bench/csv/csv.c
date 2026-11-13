// The CSV benchmark in C: the same work as examples/25_csv_benchmark.uni, written the way a C
// programmer would, with the standard library only.
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

static uint64_t rng_state = 88172645463325252ULL;

static uint64_t rng_next(void) {
    rng_state ^= rng_state >> 12;
    rng_state ^= rng_state << 25;
    rng_state ^= rng_state >> 27;
    return rng_state * 2685821657736338717ULL;
}

static int64_t below(uint64_t n) { return (int64_t)(rng_next() % n); }

static int64_t now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

static const char *phase_names[16];
static int64_t phase_times[16];
static int phases;
static int64_t last;

static void lap(const char *name) {
    int64_t now = now_ms();
    phase_names[phases] = name;
    phase_times[phases++] = now - last;
    last = now;
}

static char *generate(int64_t target, int64_t *out_len) {
    static const char *categories[16] = {"tools", "garden", "kitchen", "books", "games", "music", "sports", "travel",
                                         "office", "health", "beauty", "pets", "toys", "auto", "home", "food"};
    size_t cap = (size_t)target + 256, len = 0;
    char *out = malloc(cap);
    len += (size_t)sprintf(out, "id,name,category,quantity,price,n\n");
    int64_t id = 0;
    char name[16];
    while ((int64_t)len < target) {
        id++;
        int64_t letters = 5 + below(8);
        for (int64_t i = 0; i < letters; i++) name[i] = (char)(97 + below(26));
        name[letters] = 0;
        const char *category = categories[below(16)];
        int64_t quantity = 1 + below(1000);
        double price = (double)below(1000000) / 100.0;
        int64_t n = below(91);
        if (len + 128 > cap) {
            cap *= 2;
            out = realloc(out, cap);
        }
        len += (size_t)sprintf(out + len, "%lld,%s,%s,%lld,%.2f,%lld\n", (long long)id, name, category, (long long)quantity, price, (long long)n);
    }
    *out_len = (int64_t)len;
    return out;
}

// Groups by category: a small open-addressing hash table keyed by text.
typedef struct {
    char name[16];
    size_t name_len;
    int64_t count;
    double revenue;
} Group;

#define SLOTS 64
static Group groups[SLOTS];

static Group *group_for(const char *s, size_t n) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < n; i++) h = (h ^ (unsigned char)s[i]) * 1099511628211ULL;
    for (size_t i = h % SLOTS;; i = (i + 1) % SLOTS) {
        Group *g = &groups[i];
        if (g->name_len == 0) {
            memcpy(g->name, s, n);
            g->name_len = n;
            return g;
        }
        if (g->name_len == n && memcmp(g->name, s, n) == 0) return g;
    }
}

static int by_revenue(const void *a, const void *b) {
    double x = ((const Group *)a)->revenue, y = ((const Group *)b)->revenue;
    return x > y ? -1 : x < y;
}

static int by_value(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return x < y ? -1 : x > y;
}

static int64_t fib(int64_t n) {
    int64_t a = 0, b = 1;
    for (int64_t i = 0; i < n; i++) {
        int64_t next = a + b;
        a = b;
        b = next;
    }
    return a;
}

static int64_t fib_recursive(int64_t n) { return n < 2 ? n : fib_recursive(n - 1) + fib_recursive(n - 2); }

static int64_t dot(const int64_t *quantity, const int64_t *n, int64_t count) {
    int64_t total = 0;
    for (int64_t i = 0; i < count; i++) total += quantity[i] * n[i];
    return total;
}

typedef struct {
    const int64_t *quantity, *n;
    int64_t count, result;
} Part;

static void *dot_thread(void *arg) {
    Part *p = arg;
    p->result = dot(p->quantity, p->n, p->count);
    return NULL;
}

int main(int argc, char **argv) {
    int64_t megabytes = argc > 1 ? atoll(argv[1]) : 50;
    int quiet = argc > 2 && strcmp(argv[2], "quiet") == 0;
    const char *dir = getenv("TMPDIR");
    char path[1024];
    snprintf(path, sizeof path, "%s/c-csv-benchmark-%lld.csv", dir ? dir : "/tmp", (long long)megabytes);
    int64_t started = now_ms();
    last = started;
    printf("csv benchmark: %lld MB\n", (long long)megabytes);

    int64_t bytes = 0;
    {
        char *text = generate(megabytes * 1048576, &bytes);
        lap("generate");
        FILE *f = fopen(path, "wb");
        if (!f || fwrite(text, 1, (size_t)bytes, f) != (size_t)bytes || fclose(f) != 0) {
            fprintf(stderr, "error: cannot write %s\n", path);
            return 1;
        }
        free(text);
        lap("write");
    }

    FILE *f = fopen(path, "rb");
    if (!f) {
        fprintf(stderr, "error: cannot read %s\n", path);
        return 1;
    }
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *text = malloc((size_t)size + 1);
    if (fread(text, 1, (size_t)size, f) != (size_t)size) return 1;
    text[size] = 0;
    fclose(f);
    lap("read");

    int64_t cap = 1024, rows = 0;
    int64_t *quantity = malloc(sizeof(int64_t) * (size_t)cap), *ns = malloc(sizeof(int64_t) * (size_t)cap);
    double *price = malloc(sizeof(double) * (size_t)cap);
    uint64_t name_hash = 14695981039346656037ULL;
    char *line = memchr(text, '\n', (size_t)size);
    line = line ? line + 1 : text + size;
    while (line < text + size) {
        char *end = memchr(line, '\n', (size_t)(text + size - line));
        if (!end) end = text + size;
        // id
        char *p = memchr(line, ',', (size_t)(end - line)) + 1;
        char *name_end = memchr(p, ',', (size_t)(end - p));
        for (char *c = p; c < name_end; c++) name_hash = (name_hash ^ (unsigned char)*c) * 1099511628211ULL;
        char *category = name_end + 1;
        char *category_end = memchr(category, ',', (size_t)(end - category));
        char *after;
        int64_t q = strtoll(category_end + 1, &after, 10);
        double pr = strtod(after + 1, &after);
        int64_t n = strtoll(after + 1, &after, 10);
        if (rows == cap) {
            cap *= 2;
            quantity = realloc(quantity, sizeof(int64_t) * (size_t)cap);
            ns = realloc(ns, sizeof(int64_t) * (size_t)cap);
            price = realloc(price, sizeof(double) * (size_t)cap);
        }
        quantity[rows] = q;
        price[rows] = pr;
        ns[rows] = n;
        rows++;
        Group *g = group_for(category, (size_t)(category_end - category));
        g->count++;
        g->revenue += (double)q * pr;
        line = end + 1;
    }
    lap("parse");
    printf("rows                %lld\n", (long long)rows);
    printf("bytes               %lld\n", (long long)bytes);

    int64_t total_quantity = 0;
    for (int64_t i = 0; i < rows; i++) total_quantity += quantity[i];
    double low = price[0], high = price[0], sum = 0.0, revenue = 0.0;
    for (int64_t i = 0; i < rows; i++) {
        double p = price[i];
        if (p < low) low = p;
        if (p > high) high = p;
        sum += p;
        revenue += (double)quantity[i] * p;
    }
    lap("sums");
    printf("total quantity      %lld\n", (long long)total_quantity);
    printf("price min max mean  %.2f %.2f %.4f\n", low, high, sum / (double)rows);
    printf("revenue             %.2f\n", revenue);

    qsort(groups, SLOTS, sizeof(Group), by_revenue);
    for (int i = 0; i < 3; i++) printf("category            %.*s %lld %.2f\n", (int)groups[i].name_len, groups[i].name, (long long)groups[i].count, groups[i].revenue);
    lap("groups");

    double *sorted = malloc(sizeof(double) * (size_t)rows);
    memcpy(sorted, price, sizeof(double) * (size_t)rows);
    qsort(sorted, (size_t)rows, sizeof(double), by_value);
    lap("sort");
    printf("median p99 price    %.2f %.2f\n", sorted[rows / 2], sorted[rows * 99 / 100]);

    uint64_t fib_sum = 0;
    for (int64_t i = 0; i < rows; i++) fib_sum += (uint64_t)fib(ns[i]);
    lap("fibonacci");
    printf("fibonacci sum       %lld\n", (long long)fib_sum);
    printf("fib_recursive(35)   %lld\n", (long long)fib_recursive(35));
    lap("recursion");
    printf("name hash           %llu\n", (unsigned long long)name_hash);

    int64_t serial = dot(quantity, ns, rows);
    pthread_t threads[4];
    Part parts[4];
    for (int i = 0; i < 4; i++) {
        int64_t lo = rows * i / 4, hi = rows * (i + 1) / 4;
        parts[i] = (Part){quantity + lo, ns + lo, hi - lo, 0};
        pthread_create(&threads[i], NULL, dot_thread, &parts[i]);
    }
    int64_t parallel = 0;
    for (int i = 0; i < 4; i++) {
        pthread_join(threads[i], NULL);
        parallel += parts[i].result;
    }
    lap("threads");
    printf("products            %lld %s\n", (long long)serial, parallel == serial ? "threads agree" : "THREADS DISAGREE");

    remove(path);
    if (!quiet) {
        printf("\nphase          ms\n");
        for (int i = 0; i < phases; i++) printf("%-12s%5lld\n", phase_names[i], (long long)phase_times[i]);
        printf("total       %5lld\n", (long long)(now_ms() - started));
        struct rusage u;
        getrusage(RUSAGE_SELF, &u);
#ifdef __APPLE__
        long long peak = u.ru_maxrss;
#else
        long long peak = (long long)u.ru_maxrss * 1024;
#endif
        printf("peak memory %5lld MB\n", peak / 1048576);
    }
    return 0;
}
