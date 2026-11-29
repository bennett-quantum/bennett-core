/* speak.c: printf inside an applied function. musl writes standard output out at a newline, and that console
 * write is the named fault effect_in_apply (7) for every input: the line never reaches the console. Output
 * without a newline stays in musl's buffer, which is memory of the private copy and is discarded with the
 * apply's other writes, so that apply returns its result and the console is unchanged.
 * The program prints the fault code of the first apply and the measured result of the second. */
#include "bq.h"

__attribute__((noinline)) static uint64_t line(uint64_t v) {
    printf("v=%u\n", (unsigned)v);
    return v * 5;
}
__attribute__((noinline)) static uint64_t partial(uint64_t v) {
    printf("v=%u", (unsigned)v);
    return v * 5;
}

int main(void) {
    bq_reg v = bq_alloc(3), r = bq_alloc(8), s = bq_alloc(8);
    for (uint64_t k = 0; k < 3; k++) bq_h(v, k);
    bq_reg line_fault = bq_fault_alloc();
    bq_apply_scoped_1(line, BQ_BUDGET(line), line_fault, bq_all(r), bq_all(v));         /* r ^= line(v) */
    uint64_t code = bq_fault_take(line_fault);
    printf("line: %s\n", bq_fault_name(code));
    bq_apply_scoped_1(partial, BQ_BUDGET(partial), bq_fault(), bq_all(s), bq_all(v));   /* s ^= partial(v) */
    bq_faults_check("partial");
    uint64_t value = bq_measure(v, 0, 3), result = bq_measure(s, 0, 8), untouched = bq_measure(r, 0, 8);
    printf("partial(%llu) = %llu, r = %llu\n", (unsigned long long)value, (unsigned long long)result,
           (unsigned long long)untouched);
    return 0;
}
