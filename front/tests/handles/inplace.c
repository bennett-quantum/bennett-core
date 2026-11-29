/* inplace.c: in-place updates of a register by a bijection, in the handle interface. The updates and their
 * inverses are those of the marker interface's front/tests/c/inplace.c, the same list in the same order, each
 * written once as ordinary C on the C variables x, y and q.
 *
 * x and y are 8-bit registers in uniform superposition, q a qubit in superposition only for a controlled update,
 * and x0 an entangled copy of the start value of x (one controlled X per bit). An update in place is two applies of plain
 * C functions: a fresh register n receives n ^= update(x, y, q), then x ^= inverse(n, y, q) returns x to 0 on
 * every configuration, and x is released at 0; n takes x's place. Before the first measurement every configuration
 * holds n = update(x0, y, q) with the start amplitude, and no other register differs from its start. The update
 * followed by its inverse, both in place, gives back x = x0. The registers are allocated in the order x0, x, y, q,
 * fault, then one register per update in place.
 *
 * With -DNATIVE it prints update(x, y, q) for q, y and x in that order of nesting, one per line, given the
 * update's name. */
#ifndef NATIVE
#include "bq.h"
#else
#include <stdint.h>
#endif

#define ROTL(v, s) (unsigned char)((v) << ((s) & 7) | (v) >> (-(s) & 7))
#define ROTR(v, s) (unsigned char)((v) >> ((s) & 7) | (v) << (-(s) & 7))

/* name, update, inverse. 171 = 1/3 and 205 = 1/5 modulo 256. */
#define UPDATES(X)                                                                                  \
  X(add, x += y, x -= y)                                                                            \
  X(sub, x -= y, x += y)                                                                            \
  X(xor, x ^= y, x ^= y)                                                                            \
  X(not, x = ~x, x = ~x)                                                                            \
  X(negate, x = -x, x = -x)                                                                         \
  X(increment, x++, x--)                                                                            \
  X(times3, x *= 3, x *= 171)                                                                       \
  X(rotate, x = ROTL(x, y), x = ROTR(x, y))                                                         \
  X(rotate3, x = ROTL(x, 3), x = ROTR(x, 3))                                                        \
  X(composed, x = (unsigned char)((x ^ y) * 5 + 7), x = (unsigned char)(((x - 7) * 205) ^ y))      \
  X(subtracted_from, x = (unsigned char)(y - ~(x + y)), x = (unsigned char)(x - 2 * y - 1))        \
  X(controlled_add, if (q) x += y, if (q) x -= y)                                                   \
  X(controlled_composed, if (q) x = (unsigned char)(x * 3 + y), if (q) x = (unsigned char)((x - y) * 171)) \
  X(controlled_either, if (q) x += 5; else x = ROTL(x, y), if (q) x -= 5; else x = ROTR(x, y))

#define CONTROLLED(name) (__builtin_strncmp(#name, "controlled", 10) == 0)

/* Each update and each inverse as an ordinary C function of the three values. */
#define FUNCTIONS(name, update, inverse)                                                            \
  static uint64_t update_##name(uint64_t xv, uint64_t yv, uint64_t qv) {                           \
    unsigned char x = (unsigned char)xv, y = (unsigned char)yv;                                     \
    _Bool q = (_Bool)qv;                                                                            \
    (void)y;                                                                                        \
    (void)q;                                                                                        \
    update;                                                                                         \
    return x;                                                                                       \
  }                                                                                                 \
  static uint64_t inverse_##name(uint64_t xv, uint64_t yv, uint64_t qv) {                          \
    unsigned char x = (unsigned char)xv, y = (unsigned char)yv;                                     \
    _Bool q = (_Bool)qv;                                                                            \
    (void)y;                                                                                        \
    (void)q;                                                                                        \
    inverse;                                                                                        \
    return x;                                                                                       \
  }
UPDATES(FUNCTIONS)

/* A byte swap and a 16-bit multiplication, and its inverse: 43691 = 1/3 modulo 65536. */
static uint64_t swap_update(uint64_t x) {
  return (unsigned short)(__builtin_bswap16((unsigned short)x) * 3u + 1);
}
static uint64_t swap_inverse(uint64_t x) {
  return __builtin_bswap16((unsigned short)((unsigned short)(x - 1) * 43691u));
}

#ifdef NATIVE
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
#define RUN(name, update, inverse)                                                                  \
  if (argc == 2 && strcmp(argv[1], #name) == 0) {                                                   \
    for (int q = 0; q < 2; q++)                                                                     \
      for (int y = 0; y < 256; y++)                                                                 \
        for (int x = 0; x < 256; x++)                                                               \
          printf("%llu\n", (unsigned long long)update_##name((unsigned)x, (unsigned)y, (unsigned)q)); \
    return 0;                                                                                       \
  }
  UPDATES(RUN)
  if (argc == 2 && strcmp(argv[1], "swapped") == 0) {
    for (unsigned x = 0; x < 65536; x++)
      printf("%llu\n", (unsigned long long)swap_update(x));
    return 0;
  }
  return 1;
}

#else

/* The updates are straight-line code: every run ends, so the step count is not this program's subject. */
#define BUDGET BQ_UNBOUNDED

typedef uint64_t (*update_fn)(uint64_t, uint64_t, uint64_t);

/* to[i] ^= from[i]: a CNOT through an explicit control list (the scope wrappers grow their list with realloc,
 * which this program, linked with no library, does not have). */
static void copy_bit(bq_reg from, bq_reg to, uint64_t i) {
  bq_bit control = bq_bit_of(from, i);
  bq_gate(BQ_GATE_X, to, i, &control, 1);
}

/* x ^= ... in place: n ^= g(x, y, q), x ^= inverse(n, y, q) (now 0), release x; n is the new x. */
static bq_reg in_place(update_fn g, update_fn inverse, bq_reg x, bq_reg y, bq_reg q, bq_reg fault) {
  bq_reg n = bq_alloc(8);
  bq_apply_3(g, BUDGET, fault, bq_all(n), bq_all(x), bq_all(y), bq_all(q), 0, 0);
  bq_apply_3(inverse, BUDGET, fault, bq_all(x), bq_all(n), bq_all(y), bq_all(q), 0, 0);
  bq_free(x);
  return n;
}

static unsigned long long run(update_fn g, update_fn inverse, int controlled, int undone) {
  bq_reg x0 = bq_alloc(8), x = bq_alloc(8), y = bq_alloc(8), q = bq_alloc(1), fault = bq_fault_alloc();
  for (uint64_t i = 0; i < 8; i++) {
    bq_gate(BQ_GATE_H, x, i, 0, 0);
    bq_gate(BQ_GATE_H, y, i, 0, 0);
    copy_bit(x, x0, i);
  }
  if (controlled)
    bq_gate(BQ_GATE_H, q, 0, 0, 0);
  x = in_place(g, inverse, x, y, q, fault);
  if (undone)
    x = in_place(inverse, g, x, y, q, fault);
  unsigned long long r = bq_measure(x, 0, 8);
  r |= bq_measure(x0, 0, 8) << 8;
  r |= bq_measure(y, 0, 8) << 16;
  r |= bq_measure(q, 0, 1) << 24;
  return r | bq_fault_take(fault) << 25;
}

#define ENTRIES(name, update, inverse)                                                              \
  unsigned long long name(void) { return run(update_##name, inverse_##name, CONTROLLED(name), 0); } \
  unsigned long long name##_undone(void) {                                                          \
    return run(update_##name, inverse_##name, CONTROLLED(name), 1);                                 \
  }
UPDATES(ENTRIES)

/* The byte swap on a 16-bit register x, every value in superposition, x0 its copy, in place as above. */
unsigned long long swapped(void) {
  bq_reg x0 = bq_alloc(16), x = bq_alloc(16), fault = bq_fault_alloc();
  for (uint64_t i = 0; i < 16; i++) {
    bq_gate(BQ_GATE_H, x, i, 0, 0);
    copy_bit(x, x0, i);
  }
  bq_reg n = bq_alloc(16);
  bq_apply_1(swap_update, BUDGET, fault, bq_all(n), bq_all(x), 0, 0);
  bq_apply_1(swap_inverse, BUDGET, fault, bq_all(x), bq_all(n), 0, 0);
  bq_free(x);
  unsigned long long r = bq_measure(n, 0, 16);
  r |= bq_measure(x0, 0, 16) << 16;
  return r | bq_fault_take(fault) << 32;
}

#endif
