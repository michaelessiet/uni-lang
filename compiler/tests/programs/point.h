#include <stdlib.h>
typedef struct point { int x; int y; } point;
static inline int point_sum(const point *p) { return p->x + p->y; }
#define POINT_LIMIT 100
#define POINT_NAME "pt"
static inline point *point_new(int x, int y) {
    point *p = (point *)malloc(sizeof *p);
    p->x = x;
    p->y = y;
    return p;
}
