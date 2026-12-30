/* A made-up file. */
#include <stdio.h>
#include "shop.h"
#define MAX_SIZE 100
#define SQUARE(x) ((x) * (x)) \
    + 1
#if defined(DEBUG) && MAX_SIZE > 10
#  pragma once
#endif

typedef struct item {
    const char *name;
    unsigned int count : 4;
    struct item *next;
} item_t;

enum color { RED, GREEN = 2 };

static int (*handler)(int) = NULL;

static inline struct item *item_new(const char *name)
{
    struct item *item = malloc(sizeof(*item));
    item->name = name;
    item->next->count = 0xFFu;
    return item;
}

int
main(int argc, char **argv)
{
    char c = '\n', quote = '\'';
    double d = 1.5e-3;
    for (size_t i = 0; i < argc; i++) {
        printf("%s\t\"%d\"\x41\101\n", argv[i], SQUARE(2));
    }
    if (handler != NULL)
        handler(1);
    puts("one \
two");
    goto end; // done
end:
    return 0;
}
