/* carried.c: a gate loop whose passes decide on a value carried from pass to pass, in the handle interface. The
 * loop
 *     t = x + 1; for (i = 0; i < n; i++) { if (t & 1) ry(THETA, y); t = step(t); }
 * with x a register and n an ordinary count is written in two forms, each made of bq_apply, bq_push and bq_pop
 * only (the decision of 2026-11-18 on gate loops with a carried value):
 *   table      one apply computes the TABLE_PASSES control bits, bit i = (step^i(x + 1) & 1), into a register
 *              before the loop (at most 64 bits: a scalar form); pass i pushes qubit i of it and rotates y_table;
 *              the same apply clears the table after the loop;
 *   recompute  for an ordinary count `passes`, known only at run time, pass i applies decision(x, i) =
 *              (step^i(x + 1) & 1) into a fresh qubit, pushes it, rotates y_recompute, pops, and applies the
 *              same function again to clear the qubit before releasing it. The decisions take about n^2/2
 *              steps of `step` in all, and each apply has its own budget.
 * Each form rotates its own target once for every pass whose t is odd, so for each x it leaves the target in
 * cos(k THETA / 2)|0> + sin(k THETA / 2)|1>, k being the number of such passes. Handles: x 1, y_table 2,
 * y_recompute 3. Every register the program releases holds 0 then. */
#include "bq.h"

#define THETA 0.3
#define TABLE_PASSES 6

static volatile uint64_t passes = 9;   /* an ordinary count the compiler cannot see */

static uint64_t step(uint64_t t) { return t % 2 ? 3 * t + 1 : t / 2; }

static uint64_t table_of(uint64_t x) {
    uint64_t t = x + 1, table = 0;
    for (uint64_t i = 0; i < TABLE_PASSES; i++) {
        table |= (t & 1) << i;
        t = step(t);
    }
    return table;
}

struct decision { uint64_t x, pass, bit; };

static void decision_applied(void *block) {
    struct decision *d = (struct decision *)block;
    uint64_t t = d->x + 1;
    for (uint64_t i = 0; i < d->pass; i++) t = step(t);
    d->bit = t & 1;
}

int main(void) {
    bq_reg x = bq_alloc(3), y_table = bq_alloc(1), y_recompute = bq_alloc(1);
    for (uint64_t k = 0; k < 3; k++) bq_h(x, k);

    bq_reg table = bq_alloc(TABLE_PASSES);
    bq_apply_scoped_1(table_of, BQ_BUDGET(table), bq_fault(), bq_all(table), bq_all(x));   /* compute */
    for (uint64_t i = 0; i < TABLE_PASSES; i++) {
        bq_push(table, i);
        bq_ry(THETA, y_table, 0);
        bq_pop();
    }
    bq_apply_scoped_1(table_of, BQ_BUDGET(table), bq_fault(), bq_all(table), bq_all(x));   /* clear */
    bq_faults_check("table");
    bq_free(table);

    uint64_t n = passes;
    for (uint64_t i = 0; i < n; i++) {
        bq_reg bit = bq_alloc(1);
        struct decision image = { 0, i, 0 };
        bq_field fields[2] = { BQ_IN_ALL(x, struct decision, x), BQ_OUT_ALL(bit, struct decision, bit) };
        bq_apply_scoped(decision_applied, BQ_BUDGET(decision), bq_fault(), &image, sizeof image, fields, 2);
        bq_push(bit, 0);
        bq_ry(THETA, y_recompute, 0);
        bq_pop();
        bq_apply_scoped(decision_applied, BQ_BUDGET(decision), bq_fault(), &image, sizeof image, fields, 2);
        bq_faults_check("decision");
        bq_free(bit);
    }

    uint64_t value = bq_measure(x, 0, 3), a = bq_measure(y_table, 0, 1), b = bq_measure(y_recompute, 0, 1);
    printf("x %llu: table %llu, recompute %llu\n", (unsigned long long)value, (unsigned long long)a,
           (unsigned long long)b);
    return 0;
}
