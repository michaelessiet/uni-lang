/* Geometry as Core Graphics declares it: structs passed and returned by value. */
#include <stdint.h>
#include <stdbool.h>

typedef double CGFloat;
struct CGPoint { CGFloat x; CGFloat y; };
typedef struct CGPoint CGPoint;
struct CGSize { CGFloat width; CGFloat height; };
typedef struct CGSize CGSize;
struct CGRect { CGPoint origin; CGSize size; };
typedef struct CGRect CGRect;

/* A typedef of a struct with no tag, a union, and a struct with fields Uni cannot reach. */
typedef struct { uint8_t r, g, b, a; } Color;
typedef union { int64_t i; double f; } Number;
typedef struct { int32_t id; unsigned flags : 3; char name[8]; } Tagged;

/* A struct and a union with a lowercase tag and no typedef, as `struct timeval` is. */
struct span_ms { int64_t start; int64_t end; };
union word { uint32_t u; float f; };

static inline int64_t span_ms_len(struct span_ms s) { return s.end - s.start; }

/* Only declared: used behind a pointer. */
typedef struct Opaque Opaque;

static inline CGRect CGRectMake(CGFloat x, CGFloat y, CGFloat w, CGFloat h) {
    CGRect r = {{x, y}, {w, h}};
    return r;
}

static inline CGPoint CGRectCenter(CGRect r) {
    CGPoint p = {r.origin.x + r.size.width / 2, r.origin.y + r.size.height / 2};
    return p;
}

static inline CGRect CGRectOffset(CGRect r, CGFloat dx, CGFloat dy) {
    r.origin.x += dx;
    r.origin.y += dy;
    return r;
}

static inline bool CGRectContainsPoint(CGRect r, CGPoint p) {
    return p.x >= r.origin.x && p.y >= r.origin.y && p.x < r.origin.x + r.size.width && p.y < r.origin.y + r.size.height;
}

static inline void CGRectInset(CGRect *r, CGFloat by) {
    r->origin.x += by;
    r->origin.y += by;
    r->size.width -= 2 * by;
    r->size.height -= 2 * by;
}

static inline uint32_t color_pack(Color c) { return (uint32_t)c.r << 24 | (uint32_t)c.g << 16 | (uint32_t)c.b << 8 | c.a; }

static inline Tagged tagged_make(int32_t id) {
    Tagged t = {id, 5, "tag"};
    return t;
}
