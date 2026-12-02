/* A small C library that calls functions the Uni program defines with `@export`. */
#include <stdint.h>
#include <stdbool.h>

typedef struct { float x; float y; } vec2f;

/* Defined in c_export.uni. */
int32_t square(int32_t n);
int64_t lib_scale(int64_t value);
vec2f midpoint(vec2f a, vec2f b);
bool is_even(int32_t n);
void note(const char *text);

static inline int32_t sum_of_squares(int32_t n) {
    int32_t total = 0;
    for (int32_t i = 1; i <= n; i++) total += square(i);
    return total;
}

static inline int64_t scale_all(int64_t a, int64_t b) { return lib_scale(a) + lib_scale(b); }

static inline float mid_length(void) {
    vec2f a = {1.0f, 2.0f}, b = {3.0f, 6.0f};
    vec2f m = midpoint(a, b);
    return m.x + m.y;
}

static inline int32_t count_even(int32_t n) {
    int32_t count = 0;
    for (int32_t i = 0; i < n; i++) count += is_even(i);
    return count;
}

static inline void say_hello(void) { note("hello from C"); }

/* Calls whatever function it is given, as a library that takes a callback does. */
static inline int32_t apply_twice(int32_t (*f)(int32_t), int32_t value) { return f(f(value)); }
