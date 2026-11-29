/* superposed_byval.c: by-value struct call shapes on superposed inputs through the handle interface. */
#ifndef NATIVE
#include "bq.h"
#endif

#define NI __attribute__((noinline))

#define BYVAL_SHAPE(ID, N, A)                                                                                \
  struct byval_s_##ID {                                                                                      \
    unsigned char b[N];                                                                                      \
  } __attribute__((aligned(A)));                                                                             \
  NI unsigned byval_sum_##ID(struct byval_s_##ID s) {                                                        \
    unsigned h = 0;                                                                                          \
    for (unsigned i = 0; i < (N); i++) h = h * 17 + s.b[i];                                                  \
    return h;                                                                                                \
  }                                                                                                          \
  NI unsigned byval_sibling_##ID(struct byval_s_##ID s) { return byval_sum_##ID(s); }                        \
  NI unsigned byval_solve_##ID(unsigned k) {                                                                 \
    struct byval_s_##ID s;                                                                                   \
    for (unsigned i = 0; i < (N); i++) s.b[i] = (unsigned char)(k + 3 * i);                                  \
    return byval_sibling_##ID(s) & 255u;                                                                     \
  }

BYVAL_SHAPE(0, 8, 8)
BYVAL_SHAPE(1, 16, 8)
BYVAL_SHAPE(2, 17, 32)
BYVAL_SHAPE(3, 64, 64)

#ifndef NATIVE

struct byval_block {
  unsigned char q;
  unsigned char y;
};

static unsigned run_byval_shape(bq_fn *fn) {
  bq_reg q = bq_alloc(3);
  bq_reg y = bq_alloc(8);
  bq_reg fault = bq_fault_alloc();
  for (uint64_t i = 0; i < 3; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);
  struct byval_block image = {0, 0};
  bq_field fields[2] = {
      BQ_IN_ALL(q, struct byval_block, q),
      BQ_OUT_ALL(y, struct byval_block, y),
  };
  bq_apply(fn, 100000, fault, &image, sizeof image, fields, 2, 0, 0);
  unsigned r = (unsigned)(bq_measure(y, 0, 8) ^ bq_measure(q, 0, 3) ^ bq_fault_take(fault));
  bq_free(y);
  bq_free(q);
  return r;
}

#define BYVAL_ENTRY(ID)                                                                                      \
  static void apply_byval_##ID(void *p) {                                                                    \
    struct byval_block *b = (struct byval_block *)p;                                                         \
    b->y = (unsigned char)byval_solve_##ID(b->q);                                                            \
  }                                                                                                          \
  unsigned byval_shape_##ID(void) { return run_byval_shape(apply_byval_##ID); }

BYVAL_ENTRY(0)
BYVAL_ENTRY(1)
BYVAL_ENTRY(2)
BYVAL_ENTRY(3)

#else
#include <stdio.h>

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  int shape = argv[1][0] - '0';
  for (unsigned k = 0; k < 8; k++) {
    unsigned v = 0;
    switch (shape) {
    case 0: v = byval_solve_0(k); break;
    case 1: v = byval_solve_1(k); break;
    case 2: v = byval_solve_2(k); break;
    case 3: v = byval_solve_3(k); break;
    default: return 2;
    }
    printf("%u\n", v);
  }
  return 0;
}
#endif
