/* superposed_corpus.c: every scalar function of front/tests/c/corpus.c called from an applied function
 * (bq_apply, private block) on an 8-bit superposed input register. */
#include "bq.h"

#include "corpus.c"

struct corpus_block {
  unsigned char q;
  unsigned char mask;
  unsigned int out;
};

#define SUPERPOSED_CORPUS(f)                                                                                 \
  static void apply_##f(void *p) {                                                                           \
    struct corpus_block *b = (struct corpus_block *)p;                                                       \
    b->out = (unsigned int)f((unsigned char)(b->q ^ b->mask));                                               \
  }                                                                                                          \
  unsigned long long superposed_##f(unsigned char key) {                                                     \
    bq_reg q = bq_alloc(8);                                                                                  \
    bq_reg out = bq_alloc(32);                                                                               \
    bq_reg fault = bq_fault_alloc();                                                                         \
    for (uint64_t i = 0; i < 8; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);                                         \
    struct corpus_block image = {0, (unsigned char)(key * 37 + 11), 0};                                      \
    bq_field fields[2] = {                                                                                   \
        BQ_IN_ALL(q, struct corpus_block, q),                                                                \
        BQ_OUT_ALL(out, struct corpus_block, out),                                                           \
    };                                                                                                       \
    bq_apply(apply_##f, 100000, fault, &image, sizeof image, fields, 2, 0, 0);                               \
    uint64_t y = bq_measure(out, 0, 32);                                                                     \
    uint64_t x = bq_measure(q, 0, 8) ^ image.mask;                                                           \
    uint64_t code = bq_fault_take(fault);                                                                    \
    bq_free(out);                                                                                            \
    bq_free(q);                                                                                              \
    return (code << 40) | (x << 32) | (y & 0xffffffffu);                                                     \
  }

CORPUS(SUPERPOSED_CORPUS)
