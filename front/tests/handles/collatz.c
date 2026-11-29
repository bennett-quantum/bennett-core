/* collatz.c: the Collatz step count of an 8-bit value, applied (bq_apply, private block) to an 8-bit register in
 * uniform superposition, in the handle interface. collatz is the plain C of the old form's program: it counts the
 * updates (odd: 3v + 1, even: v / 2) until the value is at most 1, so 0 and 1 give 0, and zero never reaches 1 by
 * updates: it is tested before the first pass. The budget is the entry's argument, so a test can ask for any.
 *
 * collatz_superposed(budget): H on each qubit of x (handle 1), steps ^= collatz(x) into y (handle 2), the fault
 * code into the fault register (handle 3); it returns 0 and leaves all three registers live, unmeasured.
 * collatz_one(x, budget): the same apply on the definite value x, prepared with X gates. */
#include "bq.h"

static unsigned char collatz(unsigned char n) {
    unsigned value = n;
    unsigned char steps = 0;
    while (value > 1) {
        value = (value & 1) ? 3 * value + 1 : value >> 1;
        ++steps;
    }
    return steps;
}

struct collatz_block {
    unsigned char n;
    unsigned char steps;
};

static void collatz_applied(void *block) {
    struct collatz_block *b = (struct collatz_block *)block;
    b->steps = collatz(b->n);
}

static void apply_collatz(bq_reg x, bq_reg y, bq_reg fault, uint64_t budget) {
    struct collatz_block image = {0, 0};
    bq_field fields[2] = {
        BQ_IN_ALL(x, struct collatz_block, n),
        BQ_OUT_ALL(y, struct collatz_block, steps),
    };
    bq_apply(collatz_applied, budget, fault, &image, sizeof image, fields, 2, 0, 0);
}

unsigned long long collatz_superposed(unsigned long long budget) {
    bq_reg x = bq_alloc(8), y = bq_alloc(8), fault = bq_fault_alloc();
    for (uint64_t i = 0; i < 8; i++) bq_gate(BQ_GATE_H, x, i, 0, 0);
    apply_collatz(x, y, fault, budget);
    return 0;
}

unsigned long long collatz_one(unsigned long long value, unsigned long long budget) {
    bq_reg x = bq_alloc(8), y = bq_alloc(8), fault = bq_fault_alloc();
    for (uint64_t i = 0; i < 8; i++)
        if (value >> i & 1) bq_gate(BQ_GATE_X, x, i, 0, 0);
    apply_collatz(x, y, fault, budget);
    return 0;
}
