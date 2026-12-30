#include <stdio.h>
#define LIMIT 3
typedef unsigned int metres;
typedef struct tide {
    double height, depth;
    struct tide *next;
    int (*compare)(const void *, const void *);
} Tide;
enum water { HIGH, LOW = 2 };
static const char *const names[] = { "a", "b" };
extern int count;
struct harbor;
int draw(const Tide *rows, size_t count);
static Tide *find(const char *name) {
    int local = 3;
    return NULL;
}
