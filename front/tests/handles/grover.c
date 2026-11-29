/* grover.c: Grover search over the ordinary C predicates of the marker interface's front/tests/c/grover.c
 * (one_solution and digit_sum_12, unchanged), in the handle interface, with no library linked. Each predicate
 * knows nothing about qubits. The search puts x in uniform superposition, marks the solutions by applying the
 * predicate (bq_apply_1) into a flag qubit held in (|0> - |1>)/sqrt 2, reflects about the uniform superposition,
 * repeats, returns the flag to 0 and measures. With M solutions among N = 256 values and sin(theta) = sqrt(M / N),
 * k iterations find a solution with probability sin^2((2k + 1) theta). search_<predicate>(k) returns
 * x | fault << 8, the fault code of the predicate's applies.
 *
 * The step budget of the predicate's apply is BQ_BUDGET(predicate), which the build defines (docs/HANDLES.md,
 * section 7). With -DNATIVE it prints the predicates' values for every x instead. */
#ifndef NATIVE
#include "bq.h"
#endif

/* One solution: an 8-bit hash that is a bijection. */
int one_solution(unsigned char x) {
  unsigned char h = (unsigned char)(x * 37 + 11);
  h ^= h >> 3;
  return h == 0x5a;
}

/* Several: the decimal digits add up to 12. */
int digit_sum_12(unsigned char x) {
  int sum = 0;
  for (unsigned v = x; v != 0; v /= 10)
    sum += v % 10;
  return sum == 12;
}

#ifdef NATIVE
#include <stdio.h>

int main(void) {
  for (int x = 0; x < 256; x++)
    printf("%d %d\n", one_solution((unsigned char)x), digit_sum_12((unsigned char)x));
  return 0;
}

#else

#define BITS 8

uint64_t one_solution_of(uint64_t x) { return (uint64_t)one_solution((unsigned char)x); }
uint64_t digit_sum_12_of(uint64_t x) { return (uint64_t)digit_sum_12((unsigned char)x); }

/* The gates go through explicit control lists: the scope wrappers grow their list with realloc, which this
 * program, linked with no library, does not have. */
static void each(bq_reg r, uint64_t gate) {
  for (uint64_t i = 0; i < BITS; i++)
    bq_gate(gate, r, i, 0, 0);
}

/* 2|s><s| - 1 with |s> the uniform superposition: H and X on every qubit, Z on the top qubit controlled by all the
 * others (1 - 2|s><s|), X and H again, then -1 as (XZ)^2 on one qubit. */
static void diffusion(bq_reg x) {
  bq_bit controls[BITS - 1];
  for (uint64_t i = 0; i + 1 < BITS; i++)
    controls[i] = bq_bit_of(x, i);
  each(x, BQ_GATE_H);
  each(x, BQ_GATE_X);
  bq_gate(BQ_GATE_Z, x, BITS - 1, controls, BITS - 1);
  each(x, BQ_GATE_X);
  each(x, BQ_GATE_H);
  for (int k = 0; k < 2; k++) {
    bq_gate(BQ_GATE_X, x, 0, 0, 0);
    bq_gate(BQ_GATE_Z, x, 0, 0, 0);
  }
}

static uint64_t search(uint64_t (*predicate)(uint64_t), unsigned iterations) {
  bq_reg x = bq_alloc(BITS), flag = bq_alloc(1), fault = bq_fault_alloc();
  bq_gate(BQ_GATE_X, flag, 0, 0, 0);
  bq_gate(BQ_GATE_H, flag, 0, 0, 0); /* flag = (|0> - |1>)/sqrt 2 */
  each(x, BQ_GATE_H);
  for (unsigned k = 0; k < iterations; k++) {
    /* flag ^= predicate(x): the phase -1 on every solution */
    bq_apply_1(predicate, BQ_BUDGET(predicate), fault, bq_all(flag), bq_all(x), 0, 0);
    diffusion(x);
  }
  bq_gate(BQ_GATE_H, flag, 0, 0, 0);
  bq_gate(BQ_GATE_X, flag, 0, 0, 0); /* flag = 0 */
  uint64_t found = bq_measure(x, 0, BITS);
  uint64_t code = bq_fault_take(fault);
  bq_free(x);
  bq_free(flag);
  return found | code << BITS;
}

uint64_t search_one_solution(unsigned iterations) { return search(one_solution_of, iterations); }
uint64_t search_digit_sum_12(unsigned iterations) { return search(digit_sum_12_of, iterations); }

#endif
