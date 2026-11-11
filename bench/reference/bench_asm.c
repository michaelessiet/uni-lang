// Thin driver for the hand-written assembly kernels in kernels.s:
// only argument parsing, buffer setup and printing happen here.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Node Node;
uint64_t fib_asm(uint64_t n);
uint64_t sieve_asm(uint8_t *flags, uint64_t n);
uint64_t mandel_asm(int w, int h, int maxit);
float dot_asm(const float *a, const float *b, size_t n);
Node *make_asm(int depth);
uint64_t check_asm(const Node *n);
void destroy_asm(Node *n);

static uint64_t sieve(uint64_t n) {
    uint8_t *flags = calloc(n + 1, 1);
    uint64_t count = sieve_asm(flags, n);
    free(flags);
    return count;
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
        total += dot_asm(a, b, n);
    }
    free(a);
    free(b);
    return total;
}

static uint64_t trees(int depth, int iters) {
    uint64_t total = 0;
    for (int i = 0; i < iters; i++) {
        Node *t = make_asm(depth);
        total += check_asm(t);
        destroy_asm(t);
    }
    return total;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    const char *b = argv[1];
    if (!strcmp(b, "fib")) printf("%llu\n", (unsigned long long)fib_asm(strtoull(argv[2], 0, 10)));
    else if (!strcmp(b, "sieve")) printf("%llu\n", (unsigned long long)sieve(strtoull(argv[2], 0, 10)));
    else if (!strcmp(b, "mandel")) printf("%llu\n", (unsigned long long)mandel_asm(atoi(argv[2]), atoi(argv[3]), atoi(argv[4])));
    else if (!strcmp(b, "dot")) printf("%.3f\n", dot_bench(strtoull(argv[2], 0, 10), atoi(argv[3])));
    else if (!strcmp(b, "trees")) printf("%llu\n", (unsigned long long)trees(atoi(argv[2]), atoi(argv[3])));
    else return 2;
    return 0;
}
