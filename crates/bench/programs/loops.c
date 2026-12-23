/* loops.c: nested loops whose counts depend on the input: how many (a, b) with a <= b < x have a * b + a a
 * multiple of 3. */
#include "bench.h"

static uint64_t loops(uint64_t x) {
    uint64_t found = 0;
    for (unsigned b = 0; b < x; b++)
        for (unsigned a = 0; a <= b; a++)
            if ((a * b + a) % 3 == 0) found++;
    return found;
}

BENCH(loops, 4, 8)
