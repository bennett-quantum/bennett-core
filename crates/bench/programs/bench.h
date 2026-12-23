/* bench.h: a program that applies one C function to a register in uniform superposition, once.
 * BENCH(f, in, out): f takes an `in`-bit value and gives an `out`-bit value. */
#include "bq.h"

#define BENCH(f, in, out)                                                                                   \
    struct f##_block { uint64_t x, y; };                                                                    \
    static void f##_applied(void *block) {                                                                  \
        struct f##_block *b = block;                                                                        \
        b->y = f(b->x);                                                                                     \
    }                                                                                                       \
    int main(void) {                                                                                        \
        bq_reg x = bq_alloc(in), y = bq_alloc(out);                                                         \
        for (uint64_t i = 0; i < (in); i++) bq_h(x, i);                                                     \
        struct f##_block image = { 0, 0 };                                                                  \
        bq_field fields[] = { BQ_IN_ALL(x, struct f##_block, x), BQ_OUT_ALL(y, struct f##_block, y) };      \
        bq_apply_scoped(f##_applied, BQ_UNBOUNDED, bq_fault(), &image, sizeof image, fields, 2);            \
        return 0;                                                                                           \
    }
