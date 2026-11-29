/* independent.c: applied functions with recursion, variable-length frames, writes through a caller's pointer and
 * to a global, a non-local jump across live recursive frames, nested loops under one budget, and console output
 * and exit for some inputs only. Each is applied to all eight values of a 3-qubit register v.
 *
 * The native build (-DNATIVE) prints recursive_work, jump_work and nested_work of its argument. The device build
 * makes thirteen applies, in this order, and prints one line for each:
 *   1      r ^= recursive_work(v, &cell), with r starting at 0x173; then cell and counter, which the private
 *          writes must leave at 23 and 11
 *   2      r ^= jump_work(v)
 *   3-10   r ^= nested_work(k) for the definite inputs k = 0 to 7, so that the step report gives each k's count
 *   11     r ^= nested_work(v)
 *   12, 13 r ^= fail_inside(v), which writes to the console (12) or exits (13) for v < 2 and returns 19 + v
 * Each line gives the measured input, the fault code and the result. */
#include <setjmp.h>

#define NOINLINE __attribute__((noinline))

static volatile unsigned counter = 11;

static NOINLINE unsigned descend(unsigned n, volatile unsigned *cell) {
    volatile unsigned scratch[n + 1];
    scratch[n] = n + *cell;
    counter += n + 1;
    *cell += counter;
    unsigned child = n ? descend(n - 1, cell) : 7;
    return child * 5 + scratch[n] + *cell;
}

static NOINLINE unsigned recursive_work(unsigned n, volatile unsigned *cell) {
    return descend(n, cell) ^ (counter << 11);
}

static NOINLINE void jump_from(jmp_buf record, unsigned depth, unsigned value) {
    volatile unsigned saved = value;
    if (depth == 99) return;
    if (!depth) longjmp(record, (int)value);
    jump_from(record, depth - 1, value * 2 + 1);
    if (saved == 0) longjmp(record, 1);
}

static NOINLINE unsigned jump_work(unsigned n) {
    jmp_buf record;
    volatile unsigned scratch = 19 + n;
    switch (setjmp(record)) {
    case 0:
        scratch *= 3;
        jump_from(record, n + 1, n + 1);
        return 0;
    case 3:
        return scratch ^ 0x131;
    case 11:
        return scratch ^ 0x2a3;
    default:
        return scratch + 0x173;
    }
}

NOINLINE unsigned nested_work(unsigned n) {
    volatile unsigned acc = 29;
    for (unsigned i = 0; i <= n; ++i)
        for (unsigned j = 0; j <= i + n; ++j)
            acc = acc * 3u + (i ^ j);
    return acc;
}

#ifdef NATIVE
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    unsigned n = (unsigned)strtoul(argv[1], 0, 10);
    volatile unsigned cell = 23;
    printf("%u %u %u\n", recursive_work(n, &cell), jump_work(n), nested_work(n));
    return 0;
}
#else
#include "bq.h"

static bq_reg prepared(void) {
    bq_reg v = bq_alloc(3);
    for (uint64_t k = 0; k < 3; k++) bq_h(v, k);
    return v;
}

/* Prints the measured input and result of one apply with the fault register `fault`, after taking its code, and
 * releases v and r. */
static void report(const char *name, bq_reg fault, bq_reg v, bq_reg r) {
    uint64_t code = bq_fault_take(fault);
    uint64_t value = bq_measure(v, 0, 3), result = bq_measure(r, 0, 32);
    printf("%s v %llu: %s, r %llu\n", name, (unsigned long long)value, bq_fault_name(code),
           (unsigned long long)result);
    bq_free(v);
    bq_free(r);
}

struct recursive_block { uint64_t n, result; volatile unsigned *cell; };

static void recursive_applied(void *block) {
    struct recursive_block *b = (struct recursive_block *)block;
    b->result = recursive_work((unsigned)b->n, b->cell);
}

static uint64_t jump_of(uint64_t n) { return jump_work((unsigned)n); }
static uint64_t nested_of(uint64_t n) { return nested_work((unsigned)n); }

static NOINLINE uint64_t speak_inside(uint64_t v) {
    if (v < 2) __bennett_effect((char)('a' + v));
    return 19 + v;
}
static NOINLINE uint64_t exit_inside(uint64_t v) {
    if (v < 2) __bennett_exit((int)v + 17);
    return 19 + v;
}

int main(void) {
    volatile unsigned cell = 23;
    bq_reg v = prepared(), r = bq_alloc(32), fault = bq_fault_alloc();
    for (uint64_t k = 0; k < 32; k++)
        if (0x173 >> k & 1) bq_x(r, k);
    struct recursive_block image = { 0, 0, &cell };
    bq_field fields[2] = { BQ_IN_ALL(v, struct recursive_block, n), BQ_OUT_ALL(r, struct recursive_block, result) };
    bq_apply_scoped(recursive_applied, BQ_BUDGET(recursive), fault, &image, sizeof image, fields, 2);
    report("recursive", fault, v, r);
    printf("cell %u, counter %u\n", cell, counter);

    v = prepared(), r = bq_alloc(32), fault = bq_fault_alloc();
    bq_apply_scoped_1(jump_of, BQ_BUDGET(jump), fault, bq_all(r), bq_all(v));
    report("jump", fault, v, r);

    for (uint64_t k = 0; k < 8; k++) {
        v = bq_alloc(3), r = bq_alloc(32), fault = bq_fault_alloc();
        for (uint64_t bit = 0; bit < 3; bit++)
            if (k >> bit & 1) bq_x(v, bit);
        bq_apply_scoped_1(nested_of, BQ_BUDGET(nested), fault, bq_all(r), bq_all(v));
        report("nested", fault, v, r);
    }
    v = prepared(), r = bq_alloc(32), fault = bq_fault_alloc();
    bq_apply_scoped_1(nested_of, BQ_BUDGET(nested), fault, bq_all(r), bq_all(v));
    report("nested", fault, v, r);

    v = prepared(), r = bq_alloc(32), fault = bq_fault_alloc();
    bq_apply_scoped_1(speak_inside, BQ_BUDGET(speak), fault, bq_all(r), bq_all(v));
    report("speak", fault, v, r);
    v = prepared(), r = bq_alloc(32), fault = bq_fault_alloc();
    bq_apply_scoped_1(exit_inside, BQ_BUDGET(exit), fault, bq_all(r), bq_all(v));
    report("exit", fault, v, r);
    return 0;
}
#endif
