/* superposed_proto.c: mismatched-prototype calls (including an indirect function-pointer table) on
 * superposed inputs with biased amplitudes, through the handle interface. */
#ifndef NATIVE
#include "bq.h"
#endif

typedef unsigned long U;
#define NI __attribute__((noinline))

/* Shape 0: extra argument cast. */
NI unsigned proto_target_0(unsigned x) { return x * 13 + 7; }
NI unsigned proto_solve_0(unsigned x) { return ((unsigned (*)(U, U))proto_target_0)((U)x, (U)99); }

/* Shape 1: struct return cast to scalar. */
struct proto_pair {
  U a, b;
};
NI struct proto_pair proto_target_1(U x) {
  struct proto_pair s = {x * 17 + 1, x + 19};
  return s;
}
NI unsigned proto_solve_1(unsigned x) { return (unsigned)((U (*)(U))proto_target_1)((U)x); }

/* Shape 2: recursive mismatched call. */
NI U proto_target_2(unsigned n) { return n ? n + ((U (*)(U, U))proto_target_2)((U)(n - 1), (U)99) : 0; }
NI unsigned proto_solve_2(unsigned x) { return (unsigned)((U (*)(U, U))proto_target_2)((U)x, (U)99); }

/* Shape 3: indirect table of mismatched callees. */
NI unsigned proto_a_3(unsigned x) { return x * 7 + 3; }
NI unsigned proto_b_3(unsigned short x) { return x * 13 + 9; }
static unsigned (*volatile proto_table_3[2])(U) = {(unsigned (*)(U))proto_a_3, (unsigned (*)(U))proto_b_3};
NI unsigned proto_solve_3(unsigned x) { return proto_table_3[x & 1]((U)x); }

#ifndef NATIVE

struct proto_block {
  unsigned char q;
  unsigned int y;
};

static unsigned run_proto_shape(bq_fn *fn) {
  bq_reg q = bq_alloc(3);
  bq_reg y = bq_alloc(32);
  bq_reg fault = bq_fault_alloc();
  bq_rotate(BQ_ROT_Y, 0.6, q, 0, 0, 0);
  bq_gate(BQ_GATE_H, q, 1, 0, 0);
  bq_gate(BQ_GATE_H, q, 2, 0, 0);
  struct proto_block image = {0, 0};
  bq_field fields[2] = {
      BQ_IN_ALL(q, struct proto_block, q),
      BQ_OUT_ALL(y, struct proto_block, y),
  };
  bq_apply(fn, 100000, fault, &image, sizeof image, fields, 2, 0, 0);
  unsigned r = (unsigned)(bq_measure(y, 0, 32) ^ bq_measure(q, 0, 3) ^ bq_fault_take(fault));
  bq_free(y);
  bq_free(q);
  return r;
}

#define PROTO_ENTRY(ID)                                                                                      \
  static void apply_proto_##ID(void *p) {                                                                    \
    struct proto_block *b = (struct proto_block *)p;                                                         \
    b->y = proto_solve_##ID(b->q);                                                                           \
  }                                                                                                          \
  unsigned proto_shape_##ID(void) { return run_proto_shape(apply_proto_##ID); }

PROTO_ENTRY(0)
PROTO_ENTRY(1)
PROTO_ENTRY(2)
PROTO_ENTRY(3)

#else
#include <stdio.h>

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  int shape = argv[1][0] - '0';
  for (unsigned k = 0; k < 8; k++) {
    unsigned v = 0;
    switch (shape) {
    case 0: v = proto_solve_0(k); break;
    case 1: v = proto_solve_1(k); break;
    case 2: v = proto_solve_2(k); break;
    case 3: v = proto_solve_3(k); break;
    default: return 2;
    }
    printf("%u\n", v);
  }
  return 0;
}
#endif
