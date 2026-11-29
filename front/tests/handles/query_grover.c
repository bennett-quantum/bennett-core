/* query_grover.c: Grover over the witness's query (query_witness.c), written as examples/handles/grover_sqlite.c
 * is: the applied function binds the ID, steps the statement, reads the answer and resets it, each through the
 * statement's table of operations; the block holds the statement's address, the ID and the result. */
#include "grover.h"
#include "query_witness.h"
#include <math.h>

#define ID_BITS 4

struct query { struct statement *statement; uint64_t id, match; };

static void neutral_and_heavy(void *block) {
    struct query *q = block;
    const struct operations *ops = q->statement->ops;
    ops->bind(q->statement, (int)q->id);
    q->match = ops->step(q->statement) && ops->column(q->statement);
    ops->reset(q->statement);
}

static void oracle(bq_reg id, bq_reg flag, const struct query *image) {
    bq_field fields[] = { BQ_IN_ALL(id, struct query, id), BQ_OUT_ALL(flag, struct query, match) };
    bq_apply_scoped(neutral_and_heavy, BQ_BUDGET(query), bq_fault(), image, sizeof *image, fields, 2);
    bq_z(flag, 0);
    bq_apply_scoped(neutral_and_heavy, BQ_BUDGET(query), bq_fault(), image, sizeof *image, fields, 2);
    bq_faults_check("query");
}

int main(void) {
    struct query image = { prepare(), 0, 0 };
    const double matches = 1, rows = 1 << ID_BITS;
    const int iterations = (int)round(M_PI / (4 * asin(sqrt(matches / rows))) - 0.5);
    bq_reg id = bq_alloc(ID_BITS), flag = bq_alloc(1);
    hadamard_all(id);
    for (int k = 0; k < iterations; k++) {
        oracle(id, flag, &image);
        diffusion(id);
    }
    uint64_t found = bq_measure(id, 0, ID_BITS);
    bq_free(id);
    bq_free(flag);
    image.id = found;
    neutral_and_heavy(&image);
    printf("iterations %d, measured id %llu: %s, matches = %llu\n", iterations, (unsigned long long)found,
           row_name(image.statement, found), (unsigned long long)image.match);
    return image.match ? 0 : 1;
}
