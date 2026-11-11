#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint64_t fib(uint64_t n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }

static uint64_t sieve(uint64_t n) {
    uint8_t *flags = calloc(n + 1, 1);
    for (uint64_t i = 2; i * i <= n; i++)
        if (!flags[i])
            for (uint64_t j = i * i; j <= n; j += i) flags[j] = 1;
    uint64_t count = 0;
    for (uint64_t i = 2; i <= n; i++) count += flags[i] == 0;
    free(flags);
    return count;
}

static uint64_t mandel(int w, int h, int maxit) {
    uint64_t total = 0;
    for (int py = 0; py < h; py++) {
        double y0 = (double)py / h * 2.0 - 1.0;
        for (int px = 0; px < w; px++) {
            double x0 = (double)px / w * 3.0 - 2.0;
            double x = 0, y = 0;
            int it = 0;
            while (it < maxit) {
                double x2 = x * x, y2 = y * y;
                if (x2 + y2 > 4.0) break;
                y = 2 * x * y + y0;
                x = x2 - y2 + x0;
                it++;
            }
            total += it;
        }
    }
    return total;
}

__attribute__((noinline)) static float dot(const float *a, const float *b, size_t n) {
    float s = 0;
    for (size_t i = 0; i < n; i++) s += a[i] * b[i];
    return s;
}

static double dot_bench(size_t n, int reps) {
    float *a = malloc(n * sizeof *a), *b = malloc(n * sizeof *b);
    for (size_t i = 0; i < n; i++) {
        a[i] = (float)(i % 1000) * 0.001f;
        b[i] = (float)((i * 7) % 1000) * 0.001f;
    }
    double total = 0;
    for (int r = 0; r < reps; r++) {
        a[r % n] += 1.0f;
        total += dot(a, b, n);
    }
    free(a);
    free(b);
    return total;
}

typedef struct Node {
    struct Node *l, *r;
} Node;

static Node *make(int d) {
    Node *n = malloc(sizeof *n);
    if (d == 0) {
        n->l = n->r = NULL;
    } else {
        n->l = make(d - 1);
        n->r = make(d - 1);
    }
    return n;
}

static uint64_t check(const Node *n) { return n->l ? 1 + check(n->l) + check(n->r) : 1; }

static void destroy(Node *n) {
    if (n->l) {
        destroy(n->l);
        destroy(n->r);
    }
    free(n);
}

static uint64_t trees(int depth, int iters) {
    uint64_t total = 0;
    for (int i = 0; i < iters; i++) {
        Node *t = make(depth);
        total += check(t);
        destroy(t);
    }
    return total;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    const char *b = argv[1];
    if (!strcmp(b, "fib")) printf("%llu\n", (unsigned long long)fib(strtoull(argv[2], 0, 10)));
    else if (!strcmp(b, "sieve")) printf("%llu\n", (unsigned long long)sieve(strtoull(argv[2], 0, 10)));
    else if (!strcmp(b, "mandel")) printf("%llu\n", (unsigned long long)mandel(atoi(argv[2]), atoi(argv[3]), atoi(argv[4])));
    else if (!strcmp(b, "dot")) printf("%.3f\n", dot_bench(strtoull(argv[2], 0, 10), atoi(argv[3])));
    else if (!strcmp(b, "trees")) printf("%llu\n", (unsigned long long)trees(atoi(argv[2]), atoi(argv[3])));
    else return 2;
    return 0;
}
