/* collatz.c: the Collatz steps of an 8-bit number, as in front/tests/handles/collatz.c. */
#include "bench.h"

static uint64_t collatz(uint64_t n) {
    unsigned value = (unsigned char)n;
    unsigned char steps = 0;
    while (value > 1) {
        value = (value & 1) ? 3 * value + 1 : value >> 1;
        ++steps;
    }
    return steps;
}

BENCH(collatz, 8, 8)
