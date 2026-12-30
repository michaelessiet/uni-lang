#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <errno.h>
#include <netdb.h>
#include <limits.h>
#include <time.h>
#include <unistd.h>
#include <sys/resource.h>
#include <pthread.h>
double um_sin(double), um_cos(double), um_tan(double), um_exp(double), um_log(double), um_pow(double, double), um_atan2(double, double);
float um_sinf(float), um_cosf(float), um_tanf(float), um_expf(float), um_logf(float), um_powf(float, float), um_atan2f(float, float);
static uint64_t s;
static uint64_t next(void) { uint64_t z = (s += 0x9e3779b97f4a7c15ull); z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ull; z = (z ^ (z >> 27)) * 0x94d049bb133111ebull; return z ^ (z >> 31); }
static double in(double a, double b) { return a + (b - a) * ((double)(next() >> 11) * 0x1p-53); }
static uint64_t bitsd(double d) { uint64_t u; memcpy(&u, &d, 8); return d != d ? 1 : u; }
#define N 1000000
static double t(void) { struct timespec ts; clock_gettime(CLOCK_MONOTONIC, &ts); return ts.tv_sec * 1e9 + ts.tv_nsec; }
static double A[N], B[N], R[N];
#define RUN(name, sys, own, a0, a1, b0, b1) do { \
    s = 42; for (int i = 0; i < N; i++) { A[i] = in(a0, a1); B[i] = in(b0, b1); } \
    uint64_t hs = 0, ho = 0; int diff = 0; \
    double t0 = t(); for (int i = 0; i < N; i++) { double x = A[i], y = B[i]; (void)y; R[i] = sys; } \
    double t1 = t(); for (int i = 0; i < N; i++) hs = hs * 31 + bitsd(R[i]); \
    double t2 = t(); for (int i = 0; i < N; i++) { double x = A[i], y = B[i]; (void)y; double r = own; diff += bitsd(r) != bitsd(R[i]); R[i] = r; } \
    double t3 = t(); for (int i = 0; i < N; i++) ho = ho * 31 + bitsd(R[i]); \
    printf("%-7s system %016llx own %016llx differ %d of %d   ns/call %.1f %.1f\n", name, (unsigned long long)hs, (unsigned long long)ho, diff, N, (t1 - t0) / N, (t3 - t2) / N); } while (0)
int main(void) {
    RUN("sin", sin(x), um_sin(x), -10, 10, 0, 1);
    RUN("sinbig", sin(x), um_sin(x), -1e9, 1e9, 0, 1);
    RUN("cos", cos(x), um_cos(x), -10, 10, 0, 1);
    RUN("tan", tan(x), um_tan(x), -10, 10, 0, 1);
    RUN("exp", exp(x), um_exp(x), -20, 20, 0, 1);
    RUN("log", log(x), um_log(x), 0, 100, 0, 1);
    RUN("pow", pow(x, y), um_pow(x, y), 0, 20, -5, 5);
    RUN("atan2", atan2(x, y), um_atan2(x, y), -5, 5, -5, 5);
    RUN("sinf", sinf((float)x), um_sinf((float)x), -10, 10, 0, 1);
    RUN("cosf", cosf((float)x), um_cosf((float)x), -10, 10, 0, 1);
    RUN("tanf", tanf((float)x), um_tanf((float)x), -10, 10, 0, 1);
    RUN("expf", expf((float)x), um_expf((float)x), -20, 20, 0, 1);
    RUN("logf", logf((float)x), um_logf((float)x), 0, 100, 0, 1);
    RUN("powf", powf((float)x, (float)y), um_powf((float)x, (float)y), 0, 20, -5, 5);
    RUN("atan2f", atan2f((float)x, (float)y), um_atan2f((float)x, (float)y), -5, 5, -5, 5);
#define E(n) printf(#n " %d %s\n", n, strerror(n));
    E(EPERM) E(ENOENT) E(ESRCH) E(EINTR) E(EIO) E(ENXIO) E(E2BIG) E(ENOEXEC) E(EBADF) E(ECHILD) E(EAGAIN) E(ENOMEM) E(EACCES) E(EFAULT) E(ENOTBLK) E(EBUSY) E(EEXIST) E(EXDEV) E(ENODEV) E(ENOTDIR) E(EISDIR) E(EINVAL) E(ENFILE) E(EMFILE) E(ENOTTY) E(ETXTBSY) E(EFBIG) E(ENOSPC) E(ESPIPE) E(EROFS) E(EMLINK) E(EPIPE) E(EDOM) E(ERANGE)
    E(EDEADLK) E(ENAMETOOLONG) E(ENOLCK) E(ENOSYS) E(ENOTEMPTY) E(ELOOP) E(EUSERS) E(ENOTSOCK) E(EDESTADDRREQ) E(EMSGSIZE) E(EPROTOTYPE) E(ENOPROTOOPT) E(EPROTONOSUPPORT) E(ESOCKTNOSUPPORT) E(EOPNOTSUPP) E(ENOTSUP) E(EPFNOSUPPORT) E(EAFNOSUPPORT) E(EADDRINUSE) E(EADDRNOTAVAIL) E(ENETDOWN) E(ENETUNREACH) E(ENETRESET) E(ECONNABORTED) E(ECONNRESET) E(ENOBUFS) E(EISCONN) E(ENOTCONN) E(ESHUTDOWN) E(ETOOMANYREFS) E(ETIMEDOUT) E(ECONNREFUSED) E(EHOSTDOWN) E(EHOSTUNREACH) E(EALREADY) E(EINPROGRESS) E(ESTALE) E(EDQUOT) E(ECANCELED) E(EOVERFLOW) E(EIDRM) E(ENOMSG) E(EILSEQ) E(EBADMSG) E(EMULTIHOP) E(ENODATA) E(ENOLINK) E(ENOSR) E(ENOSTR) E(EPROTO) E(ETIME) E(EOWNERDEAD) E(ENOTRECOVERABLE)
#undef E
#define G(n) printf(#n " %d %s\n", n, gai_strerror(n));
    G(EAI_AGAIN) G(EAI_BADFLAGS) G(EAI_FAIL) G(EAI_FAMILY) G(EAI_MEMORY) G(EAI_NONAME) G(EAI_SERVICE) G(EAI_SOCKTYPE) G(EAI_SYSTEM) G(EAI_OVERFLOW)
#ifdef EAI_NODATA
    G(EAI_NODATA)
#endif
    struct rlimit r; getrlimit(RLIMIT_NOFILE, &r); printf("nofile soft %lld hard %lld\n", (long long)r.rlim_cur, (long long)r.rlim_max);
    getrlimit(RLIMIT_STACK, &r); printf("stack %lld\n", (long long)r.rlim_cur);
    printf("page %ld char %s\n", sysconf(_SC_PAGESIZE), (char)-1 < 0 ? "signed" : "unsigned");
}
