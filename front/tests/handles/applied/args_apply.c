/* args_apply.c: relinking with other arguments changes only the arguments' data. main prints the first argument,
 * then applies a bounded search to a register in superposition: Collatz steps from row + 3, at most SEARCH_BOUND,
 * one budget for the whole search. The search never reads the arguments, so its step counts are the same for
 * every set of arguments. */
#include "bq.h"

#define SEARCH_BOUND 200

static uint64_t search(uint64_t row) {
    unsigned steps = 0, n = (unsigned)row + 3u;
    while (n != 1 && steps < SEARCH_BOUND) {
        n = n % 2 ? 3 * n + 1 : n / 2;
        steps++;
    }
    return steps;
}

int main(int argc, char **argv) {
    printf("budget %lu\n", argc > 1 ? strtoul(argv[1], NULL, 10) : 0ul);
    bq_reg row = bq_alloc(3), result = bq_alloc(8);
    for (uint64_t k = 0; k < 3; k++) bq_h(row, k);
    bq_apply_scoped_1(search, BQ_BUDGET(search), bq_fault(), bq_all(result), bq_all(row));   /* result ^= search(row) */
    bq_faults_check("search");
    uint64_t r = bq_measure(row, 0, 3), steps = bq_measure(result, 0, 8);
    printf("search(%llu) = %llu\n", (unsigned long long)r, (unsigned long long)steps);
    return 0;
}
