/* superposed_aggregates.c: aggregate-returning functions on superposed inputs through the handle
 * interface: small struct results (pair and mixed) and the eight ABI shapes with phase kickback. */
#ifndef NATIVE
#include "bq.h"
#endif

typedef unsigned long long u64;
typedef unsigned __int128 u128;
#define NI __attribute__((noinline))

/* --- 1. Small struct results (pair, mixed) --- */

struct pair {
  long long a, b;
};

struct mixed {
  double d;
  int i;
};

NI struct pair split_pair(unsigned char k) {
  struct pair p = {(long long)k * 0x123456789, -((long long)k << 40)};
  return p;
}

NI struct mixed scaled_mixed(unsigned char k) {
  struct mixed m = {k * 0.1, k * 7 - 50};
  return m;
}

static u64 small_first(unsigned char k) {
  struct pair p = split_pair(k);
  return (u64)p.a + (u64)p.b * 3;
}

static u64 small_second(unsigned char k) {
  struct mixed m = scaled_mixed(k);
  u64 r;
  __builtin_memcpy(&r, &m.d, 8);
  return r ^ (u64)(long long)m.i;
}

/* --- 2. Eight ABI aggregate shapes with phase kickback --- */

struct abi_s0 { u64 a, b; };
NI struct abi_s0 abi_make_0(unsigned k) { return (struct abi_s0){(u64)k << 60, 17 * k + 3}; }
static u64 abi_compute_0(unsigned k) { struct abi_s0 p = abi_make_0(k); return p.a ^ p.b; }

struct abi_s1 { double a; int b; };
NI struct abi_s1 abi_make_1(unsigned k) { return (struct abi_s1){k * 0.125, (int)k - 5}; }
static u64 abi_compute_1(unsigned k) {
  struct abi_s1 p = abi_make_1(k);
  u64 b;
  __builtin_memcpy(&b, &p.a, 8);
  return b ^ (unsigned)p.b;
}

struct abi_s2 { u128 a; };
NI struct abi_s2 abi_make_2(unsigned k) {
  return (struct abi_s2){((u128)(k + 1) << 110) | (9 * k + 7)};
}
static u64 abi_compute_2(unsigned k) {
  struct abi_s2 p = abi_make_2(k);
  return (u64)p.a ^ (u64)(p.a >> 64);
}

struct abi_s3 { unsigned char a[15]; };
NI struct abi_s3 abi_make_3(unsigned k) {
  struct abi_s3 p;
  for (unsigned i = 0; i < 15; ++i) p.a[i] = (unsigned char)(k * (i + 1) + i);
  return p;
}
static u64 abi_compute_3(unsigned k) {
  struct abi_s3 p = abi_make_3(k);
  u64 h = 0;
  for (unsigned i = 0; i < 15; ++i) h = h * 17 + p.a[i];
  return h;
}

struct abi_s4 {
  struct {
    unsigned a;
    unsigned short b;
  } a;
  _Bool b;
  unsigned char c;
};
NI struct abi_s4 abi_make_4(unsigned k) {
  return (struct abi_s4){{k * 1234567, (unsigned short)(k * 11)}, (_Bool)(k & 1), (unsigned char)(k + 17)};
}
static u64 abi_compute_4(unsigned k) {
  struct abi_s4 p = abi_make_4(k);
  return p.a.a ^ ((u64)p.a.b << 32) ^ ((u64)p.b << 48) ^ p.c;
}

struct abi_s5 { long double a; };
NI struct abi_s5 abi_make_5(unsigned k) { return (struct abi_s5){(long double)k / 8.0L}; }
static u64 abi_compute_5(unsigned k) {
  struct abi_s5 p = abi_make_5(k);
  return (u64)(p.a * 24.0L) + 3;
}

struct abi_s6 { float a, b, c, d; };
NI struct abi_s6 abi_make_6(unsigned k) {
  return (struct abi_s6){k * 0.5f, k * 2.0f, k * 4.0f, k * 8.0f};
}
static u64 abi_compute_6(unsigned k) {
  struct abi_s6 p = abi_make_6(k);
  return (u64)(p.a + p.b + p.c + p.d);
}

struct abi_s7 { const unsigned *a; unsigned b; };
static const unsigned abi_base_7 = 123;
NI struct abi_s7 abi_make_7(unsigned k) { return (struct abi_s7){&abi_base_7, k * 7}; }
static u64 abi_compute_7(unsigned k) {
  struct abi_s7 p = abi_make_7(k);
  return *p.a ^ p.b;
}

#ifndef NATIVE

struct small_block {
  unsigned char k;
  u64 first;
  u64 second;
};

static void apply_small(void *p) {
  struct small_block *b = (struct small_block *)p;
  b->first = small_first(b->k);
  b->second = small_second(b->k);
}

u64 small_results_ratio(void) {
  bq_reg q = bq_alloc(4);
  bq_reg f = bq_alloc(64);
  bq_reg s = bq_alloc(64);
  bq_reg fault = bq_fault_alloc();
  for (uint64_t i = 0; i < 4; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);
  struct small_block image = {0, 0, 0};
  bq_field fields[3] = {
      BQ_IN_ALL(q, struct small_block, k),
      BQ_OUT_ALL(f, struct small_block, first),
      BQ_OUT_ALL(s, struct small_block, second),
  };
  bq_apply(apply_small, 100000, fault, &image, sizeof image, fields, 3, 0, 0);
  u64 r = bq_measure(f, 0, 64) ^ bq_measure(s, 0, 64) ^ bq_measure(q, 0, 4) ^ bq_fault_take(fault);
  bq_free(s);
  bq_free(f);
  bq_free(q);
  return r;
}

struct abi_val_block {
  unsigned char q;
  u64 y;
};

struct abi_par_block {
  unsigned char q;
  unsigned char parity;
};

static u64 run_abi_shape(bq_fn *val_fn, bq_fn *par_fn) {
  bq_reg q = bq_alloc(3);
  bq_reg y = bq_alloc(64);
  bq_reg phase = bq_alloc(1);
  bq_reg parity = bq_alloc(1);
  bq_reg fy = bq_fault_alloc();
  bq_reg fp = bq_fault_alloc();
  bq_reg fu = bq_fault_alloc();
  for (uint64_t i = 0; i < 3; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);
  bq_gate(BQ_GATE_H, phase, 0, 0, 0);
  struct abi_val_block img_y = {0, 0};
  bq_field fields_y[2] = {
      BQ_IN_ALL(q, struct abi_val_block, q),
      BQ_OUT_ALL(y, struct abi_val_block, y),
  };
  bq_bit odd[1] = {bq_bit_of(q, 0)};
  bq_apply(val_fn, 100000, fy, &img_y, sizeof img_y, fields_y, 2, odd, 1);
  struct abi_par_block img_p = {0, 0};
  bq_field fields_p[2] = {
      BQ_IN_ALL(q, struct abi_par_block, q),
      BQ_OUT_ALL(parity, struct abi_par_block, parity),
  };
  bq_apply(par_fn, 100000, fp, &img_p, sizeof img_p, fields_p, 2, 0, 0);
  bq_bit p_ctrl[1] = {bq_bit_of(parity, 0)};
  bq_gate(BQ_GATE_Z, phase, 0, p_ctrl, 1);
  bq_apply(par_fn, 100000, fu, &img_p, sizeof img_p, fields_p, 2, 0, 0);
  bq_free(parity);
  u64 r = bq_measure(y, 0, 64) ^ bq_measure(q, 0, 3) ^ bq_measure(phase, 0, 1);
  r ^= bq_fault_take(fy) ^ bq_fault_take(fp) ^ bq_fault_take(fu);
  bq_free(phase);
  bq_free(y);
  bq_free(q);
  return r;
}

#define ABI_SHAPE_ENTRY(N)                                                                                   \
  static void apply_abi_val_##N(void *p) {                                                                   \
    struct abi_val_block *b = (struct abi_val_block *)p;                                                     \
    b->y = abi_compute_##N(b->q);                                                                            \
  }                                                                                                          \
  static void apply_abi_par_##N(void *p) {                                                                   \
    struct abi_par_block *b = (struct abi_par_block *)p;                                                     \
    b->parity = (unsigned char)(abi_compute_##N(b->q) & 1u);                                                 \
  }                                                                                                          \
  u64 abi_shape_##N(void) { return run_abi_shape(apply_abi_val_##N, apply_abi_par_##N); }

ABI_SHAPE_ENTRY(0)
ABI_SHAPE_ENTRY(1)
ABI_SHAPE_ENTRY(2)
ABI_SHAPE_ENTRY(3)
ABI_SHAPE_ENTRY(4)
ABI_SHAPE_ENTRY(5)
ABI_SHAPE_ENTRY(6)
ABI_SHAPE_ENTRY(7)

#else
#include <stdio.h>
#include <string.h>

static u64 compute_shape(int shape, unsigned k) {
  switch (shape) {
  case 0: return abi_compute_0(k);
  case 1: return abi_compute_1(k);
  case 2: return abi_compute_2(k);
  case 3: return abi_compute_3(k);
  case 4: return abi_compute_4(k);
  case 5: return abi_compute_5(k);
  case 6: return abi_compute_6(k);
  case 7: return abi_compute_7(k);
  default: return 0;
  }
}

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  if (strcmp(argv[1], "small") == 0) {
    for (unsigned char k = 0; k < 16; k++) printf("%llu %llu\n", small_first(k), small_second(k));
    return 0;
  }
  if (strncmp(argv[1], "shape", 5) == 0) {
    int shape = argv[1][5] - '0';
    if (shape < 0 || shape > 7) return 2;
    for (unsigned k = 0; k < 8; k++) {
      u64 v = compute_shape(shape, k);
      printf("%llu %u\n", (k & 1) ? v : 0ull, (unsigned)(v & 1u));
    }
    return 0;
  }
  return 2;
}
#endif
