/* kickback.c: compute, act on the result, uncompute. hit ^= (f(b ? 3 : 0) == 10) is applied into a fresh qubit,
 * a Z gate marks it, and the same apply clears it again. The phase is left on b, so the final Hadamard turns b
 * into 1 on every run. Built with -DKEEP_HIT, the second apply is left out: hit is still entangled with b when it
 * is released (the partial trace), so b is left in an equal mixture and measures 0 or 1, each with probability
 * 1/2. */
#include "bq.h"

static int f(int x) { return x * x + 1; }
static uint64_t hit_of(uint64_t b) { return f(b ? 3 : 0) == 10; }

int main(void) {
    bq_reg b = bq_alloc(1), hit = bq_alloc(1);
    bq_h(b, 0);
    bq_apply_scoped_1(hit_of, BQ_BUDGET(hit), bq_fault(), bq_all(hit), bq_all(b));   /* compute */
    bq_z(hit, 0);
#ifndef KEEP_HIT
    bq_apply_scoped_1(hit_of, BQ_BUDGET(hit), bq_fault(), bq_all(hit), bq_all(b));   /* uncompute */
#endif
    bq_faults_check("hit");
    bq_free(hit);
    bq_h(b, 0);
    printf("b = %llu\n", (unsigned long long)bq_measure(b, 0, 1));
    return 0;
}
