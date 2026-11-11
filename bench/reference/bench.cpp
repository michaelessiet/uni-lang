#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <numeric>
#include <string>
#include <vector>

static uint64_t fib(uint64_t n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }

static uint64_t sieve(uint64_t n) {
    std::vector<uint8_t> flags(n + 1, 0);
    for (uint64_t i = 2; i * i <= n; i++)
        if (!flags[i])
            for (uint64_t j = i * i; j <= n; j += i) flags[j] = 1;
    uint64_t count = 0;
    for (uint64_t i = 2; i <= n; i++) count += flags[i] == 0;
    return count;
}

static uint64_t mandel(int w, int h, int maxit) {
    uint64_t total = 0;
    for (int py = 0; py < h; py++) {
        double y0 = static_cast<double>(py) / h * 2.0 - 1.0;
        for (int px = 0; px < w; px++) {
            double x0 = static_cast<double>(px) / w * 3.0 - 2.0;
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

__attribute__((noinline)) static float dot(const std::vector<float> &a, const std::vector<float> &b) {
    return std::inner_product(a.begin(), a.end(), b.begin(), 0.0f);
}

static double dot_bench(size_t n, int reps) {
    std::vector<float> a(n), b(n);
    for (size_t i = 0; i < n; i++) {
        a[i] = static_cast<float>(i % 1000) * 0.001f;
        b[i] = static_cast<float>((i * 7) % 1000) * 0.001f;
    }
    double total = 0;
    for (int r = 0; r < reps; r++) {
        a[r % n] += 1.0f;
        total += dot(a, b);
    }
    return total;
}

struct Node {
    std::unique_ptr<Node> l, r;
};

static std::unique_ptr<Node> make(int d) {
    auto n = std::make_unique<Node>();
    if (d > 0) {
        n->l = make(d - 1);
        n->r = make(d - 1);
    }
    return n;
}

static uint64_t check(const Node &n) { return n.l ? 1 + check(*n.l) + check(*n.r) : 1; }

static uint64_t trees(int depth, int iters) {
    uint64_t total = 0;
    for (int i = 0; i < iters; i++) {
        auto t = make(depth);
        total += check(*t);
    }
    return total;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    const std::string b = argv[1];
    if (b == "fib") std::printf("%llu\n", (unsigned long long)fib(std::strtoull(argv[2], nullptr, 10)));
    else if (b == "sieve") std::printf("%llu\n", (unsigned long long)sieve(std::strtoull(argv[2], nullptr, 10)));
    else if (b == "mandel") std::printf("%llu\n", (unsigned long long)mandel(std::atoi(argv[2]), std::atoi(argv[3]), std::atoi(argv[4])));
    else if (b == "dot") std::printf("%.3f\n", dot_bench(std::strtoull(argv[2], nullptr, 10), std::atoi(argv[3])));
    else if (b == "trees") std::printf("%llu\n", (unsigned long long)trees(std::atoi(argv[2]), std::atoi(argv[3])));
    else return 2;
    return 0;
}
