/* predicate.c: the predicate of examples/grover_predicate.c. */
#include "bench.h"

static uint64_t is_marked(uint64_t x) { return (uint8_t)(167 * x + 13) == 0x5A; }

BENCH(is_marked, 8, 1)
