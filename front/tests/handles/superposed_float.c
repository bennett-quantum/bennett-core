/* superposed_float.c: floating-point computations on superposed inputs through the handle interface:
 * doubles (controlled apply, superposed ratio + comparison, folded rotation angle), long double,
 * fmal / 128-bit integer conversions / _Float16 / __bf16, and cancellation & rounding boundaries.
 * Compiled natively with -DNATIVE to produce the reference values, and through bennett-cc + bennett-front
 * for the device. */
#ifndef NATIVE
#include "bq.h"
#endif

typedef unsigned long long u64;

static u64 double_bits(double x) {
  u64 r;
  __builtin_memcpy(&r, &x, 8);
  return r;
}

static u64 ld_low(long double x) {
  u64 r;
  __builtin_memcpy(&r, &x, 8);
  return r;
}

static u64 ld_high(long double x) {
  unsigned short r;
  __builtin_memcpy(&r, (const char *)&x + 8, 2);
  return r;
}

static u64 bits16(const void *x) {
  unsigned short r;
  __builtin_memcpy(&r, x, 2);
  return r;
}

/* --- 1. Doubles: scaled, ratio, folded angle --- */

static u64 scaled_value(u64 xbits) {
  double x;
  __builtin_memcpy(&x, &xbits, 8);
  return double_bits(x * 0.5 + 1.0);
}

static u64 double_ratio_y(unsigned char k) { return double_bits((double)k / 3.0 + 0.1); }
static unsigned char double_ratio_big(unsigned char k) { return (double)k * 0.3 > 2.0; }

static double half_angle(double x) { return x * 0.5; }

/* --- 2. Long doubles: ratio + comparison --- */

static u64 ld_ratio_lo(unsigned char k) { return ld_low((long double)k / 3.0L + 0.1L); }
static u64 ld_ratio_hi(unsigned char k) { return ld_high((long double)k / 3.0L + 0.1L); }
static unsigned char ld_ratio_big(unsigned char k) { return (long double)k * 0.3L > 2.0L; }

/* --- 3. Leftovers: fmal, __int128 <-> double, _Float16 / __bf16 --- */

static u64 leftovers_fused(unsigned char k) { return ld_low(__builtin_fmal((long double)k, 1.0L / 3, 0.1L)); }

static u64 leftovers_wide(unsigned char k) {
  __int128 t = (__int128)((double)k * 0x1p70 / 3.0);
  double d = (double)(t + 12345);
  return double_bits(d);
}

static u64 leftovers_small(unsigned char k) {
  _Float16 h = (_Float16)k / (_Float16)3;
  __bf16 b = (__bf16)k * (__bf16)0.1f;
  return bits16(&h) | (bits16(&b) << 16);
}

/* --- 4. Correlated cancellation and rounding boundaries --- */

static u64 boundaries_fused(unsigned char k) {
  long double a = 1.L + (k + 1) * 0x1p-63L;
  long double r = __builtin_fmal(a, 1.L - 0x1p-63L, -1.L);
  return ld_low(r) ^ ld_high(r);
}

static u64 boundaries_wide(unsigned char k) {
  long double x = 0x1p64L + ((int)k - 8) * 2.L;
  unsigned __int128 n = (unsigned __int128)x;
  long double y = (long double)(n + 1);
  return ld_low(y) ^ (u64)(n >> 64);
}

static u64 boundaries_small(unsigned char k) {
  _Float16 a = (_Float16)(1.L + k * 0x1p-10L), b = 0x1p-11, c = -1;
  __bf16 x = (__bf16)(1.f + k * 0x1p-7f), y = 0x1p-8, z = -1;
  _Float16 h = (a + b) + c;
  __bf16 v = (x + y) + z;
  unsigned short hb, bb;
  __builtin_memcpy(&hb, &h, 2);
  __builtin_memcpy(&bb, &v, 2);
  return hb | ((u64)bb << 16) | ((u64)(a + b > a) << 32) | ((u64)(x + y > x) << 33);
}

#ifndef NATIVE

struct scaled_block {
  u64 xbits;
  u64 y;
};

static void apply_scaled(void *p) {
  struct scaled_block *b = (struct scaled_block *)p;
  b->y = scaled_value(b->xbits);
}

/* (|0, 0> + |1, bits(x * 0.5 + 1.0)>)/sqrt(2) in (q, y), fault = 0. */
u64 double_scaled(u64 xbits) {
  bq_reg q = bq_alloc(1);
  bq_reg y = bq_alloc(64);
  bq_reg fault = bq_fault_alloc();
  bq_gate(BQ_GATE_H, q, 0, 0, 0);
  struct scaled_block image = {xbits, 0};
  bq_field fields[1] = {BQ_OUT_ALL(y, struct scaled_block, y)};
  bq_bit ctrl[1] = {bq_bit_of(q, 0)};
  bq_apply(apply_scaled, 100000, fault, &image, sizeof image, fields, 1, ctrl, 1);
  u64 r = bq_measure(y, 0, 64) ^ bq_measure(q, 0, 1) ^ bq_fault_take(fault);
  bq_free(y);
  bq_free(q);
  return r;
}

struct double_ratio_block {
  unsigned char k;
  unsigned char cond;
  u64 y;
};

static void apply_double_ratio(void *p) {
  struct double_ratio_block *b = (struct double_ratio_block *)p;
  b->y = double_ratio_y(b->k);
  b->cond = double_ratio_big(b->k);
}

static void apply_double_big(void *p) {
  struct double_ratio_block *b = (struct double_ratio_block *)p;
  b->cond = double_ratio_big(b->k);
}

/* Sum over k < 16 of |k, bits(k / 3.0 + 0.1), k * 0.3 > 2.0, 0, 0>/4 in (q, y, big, f1, f2). */
u64 double_ratio(void) {
  bq_reg q = bq_alloc(4);
  bq_reg y = bq_alloc(64);
  bq_reg big = bq_alloc(1);
  bq_reg cond = bq_alloc(1);
  bq_reg f1 = bq_fault_alloc();
  bq_reg f2 = bq_fault_alloc();
  for (uint64_t i = 0; i < 4; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);
  struct double_ratio_block image = {0, 0, 0};
  bq_field fields_both[3] = {
      BQ_IN_ALL(q, struct double_ratio_block, k),
      BQ_OUT_ALL(y, struct double_ratio_block, y),
      BQ_OUT_ALL(cond, struct double_ratio_block, cond),
  };
  bq_apply(apply_double_ratio, 100000, f1, &image, sizeof image, fields_both, 3, 0, 0);
  bq_bit c[1] = {bq_bit_of(cond, 0)};
  bq_gate(BQ_GATE_X, big, 0, c, 1);
  bq_field fields_cond[2] = {
      BQ_IN_ALL(q, struct double_ratio_block, k),
      BQ_OUT_ALL(cond, struct double_ratio_block, cond),
  };
  bq_apply(apply_double_big, 100000, f2, &image, sizeof image, fields_cond, 2, 0, 0);
  bq_free(cond);
  u64 r = bq_measure(y, 0, 64) ^ bq_measure(big, 0, 1) ^ bq_measure(q, 0, 4);
  r ^= bq_fault_take(f1) ^ bq_fault_take(f2);
  bq_free(big);
  bq_free(y);
  bq_free(q);
  return r;
}

/* RY(half_angle(1.0)) on a: cos(0.25)|0> + sin(0.25)|1>. */
u64 double_folded(void) {
  bq_reg a = bq_alloc(1);
  bq_rotate(BQ_ROT_Y, half_angle(1.0), a, 0, 0, 0);
  u64 r = bq_measure(a, 0, 1);
  bq_free(a);
  return r;
}

struct ld_ratio_block {
  unsigned char k;
  unsigned char cond;
  unsigned short hi;
  u64 lo;
};

static void apply_ld_ratio(void *p) {
  struct ld_ratio_block *b = (struct ld_ratio_block *)p;
  b->lo = ld_ratio_lo(b->k);
  b->hi = (unsigned short)ld_ratio_hi(b->k);
  b->cond = ld_ratio_big(b->k);
}

static void apply_ld_big(void *p) {
  struct ld_ratio_block *b = (struct ld_ratio_block *)p;
  b->cond = ld_ratio_big(b->k);
}

/* Sum over k < 16 of |k, lo, hi, big, 0, 0>/4 in (q, lo, hi, big, f1, f2). */
u64 long_double_ratio(void) {
  bq_reg q = bq_alloc(4);
  bq_reg lo = bq_alloc(64);
  bq_reg hi = bq_alloc(16);
  bq_reg big = bq_alloc(1);
  bq_reg cond = bq_alloc(1);
  bq_reg f1 = bq_fault_alloc();
  bq_reg f2 = bq_fault_alloc();
  for (uint64_t i = 0; i < 4; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);
  struct ld_ratio_block image = {0, 0, 0, 0};
  bq_field fields_all[4] = {
      BQ_IN_ALL(q, struct ld_ratio_block, k),
      BQ_OUT_ALL(lo, struct ld_ratio_block, lo),
      BQ_OUT_ALL(hi, struct ld_ratio_block, hi),
      BQ_OUT_ALL(cond, struct ld_ratio_block, cond),
  };
  bq_apply(apply_ld_ratio, 100000, f1, &image, sizeof image, fields_all, 4, 0, 0);
  bq_bit c[1] = {bq_bit_of(cond, 0)};
  bq_gate(BQ_GATE_X, big, 0, c, 1);
  bq_field fields_cond[2] = {
      BQ_IN_ALL(q, struct ld_ratio_block, k),
      BQ_OUT_ALL(cond, struct ld_ratio_block, cond),
  };
  bq_apply(apply_ld_big, 100000, f2, &image, sizeof image, fields_cond, 2, 0, 0);
  bq_free(cond);
  u64 r = bq_measure(lo, 0, 64) ^ bq_measure(hi, 0, 16) ^ bq_measure(big, 0, 1) ^ bq_measure(q, 0, 4);
  r ^= bq_fault_take(f1) ^ bq_fault_take(f2);
  bq_free(big);
  bq_free(hi);
  bq_free(lo);
  bq_free(q);
  return r;
}

struct triple_block {
  unsigned char k;
  u64 f;
  u64 w;
  u64 s;
};

static void apply_leftovers(void *p) {
  struct triple_block *b = (struct triple_block *)p;
  b->f = leftovers_fused(b->k);
  b->w = leftovers_wide(b->k);
  b->s = leftovers_small(b->k);
}

static void apply_boundaries(void *p) {
  struct triple_block *b = (struct triple_block *)p;
  b->f = boundaries_fused(b->k);
  b->w = boundaries_wide(b->k);
  b->s = boundaries_small(b->k);
}

static u64 run_triple(bq_fn *fn) {
  bq_reg q = bq_alloc(4);
  bq_reg f = bq_alloc(64);
  bq_reg w = bq_alloc(64);
  bq_reg s = bq_alloc(64);
  bq_reg fault = bq_fault_alloc();
  for (uint64_t i = 0; i < 4; i++) bq_gate(BQ_GATE_H, q, i, 0, 0);
  struct triple_block image = {0, 0, 0, 0};
  bq_field fields[4] = {
      BQ_IN_ALL(q, struct triple_block, k),
      BQ_OUT_ALL(f, struct triple_block, f),
      BQ_OUT_ALL(w, struct triple_block, w),
      BQ_OUT_ALL(s, struct triple_block, s),
  };
  bq_apply(fn, 100000, fault, &image, sizeof image, fields, 4, 0, 0);
  u64 r = bq_measure(f, 0, 64) ^ bq_measure(w, 0, 64) ^ bq_measure(s, 0, 64) ^ bq_measure(q, 0, 4);
  r ^= bq_fault_take(fault);
  bq_free(s);
  bq_free(w);
  bq_free(f);
  bq_free(q);
  return r;
}

u64 leftovers_ratio(void) { return run_triple(apply_leftovers); }
u64 boundaries_ratio(void) { return run_triple(apply_boundaries); }

#else
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
  if (argc != 2) return 2;
  if (strcmp(argv[1], "scaled") == 0) {
    const double inputs[4] = {3.7, -0.0, 1e308, __builtin_inf()};
    for (int i = 0; i < 4; i++) {
      u64 xb = double_bits(inputs[i]);
      printf("%llu %llu\n", xb, scaled_value(xb));
    }
    return 0;
  }
  if (strcmp(argv[1], "double_ratio") == 0) {
    for (unsigned char k = 0; k < 16; k++)
      printf("%llu %u\n", double_ratio_y(k), (unsigned)double_ratio_big(k));
    return 0;
  }
  if (strcmp(argv[1], "long_double") == 0) {
    for (unsigned char k = 0; k < 16; k++)
      printf("%llu %llu %u\n", ld_ratio_lo(k), ld_ratio_hi(k), (unsigned)ld_ratio_big(k));
    return 0;
  }
  if (strcmp(argv[1], "leftovers") == 0) {
    for (unsigned char k = 0; k < 16; k++)
      printf("%llu %llu %llu\n", leftovers_fused(k), leftovers_wide(k), leftovers_small(k));
    return 0;
  }
  if (strcmp(argv[1], "boundaries") == 0) {
    for (unsigned char k = 0; k < 16; k++)
      printf("%llu %llu %llu\n", boundaries_fused(k), boundaries_wide(k), boundaries_small(k));
    return 0;
  }
  return 2;
}
#endif
