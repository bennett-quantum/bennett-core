// Vector reductions (llvm.vector.reduce.*): loops that clang -O2's loop vectoriser turns into a vector accumulator
// (the checksum SQLite's journal reader computes, subtracting bytes, and the other integer reductions), the
// __builtin_reduce_* builtins at 3, 5 and 7 lanes of 8- to 64-bit integers, signed and unsigned,
// floating-point maxima and minima (with a NaN lane), and float sums and products, ordered and with `reassoc`. The
// data come from the arguments, so nothing folds; `n` is a run-time trip count, so a vectorised loop has a
// remainder. Floating-point values are small integers, nonzero, so every order of a sum or product gives the same
// exact result and no extremum meets two zeros. Natively, `main` prints `entry(seed, n)` for each pair on its
// command line.
#include <stdint.h>
#include <string.h>

#define CAPACITY 300

static uint8_t bytes[CAPACITY];
static uint32_t words[CAPACITY];
static uint64_t longs[CAPACITY];
static int16_t shorts[CAPACITY];

__attribute__((noinline)) static void fill(uint64_t seed, uint32_t n) {
  uint64_t x = seed;
  for (uint32_t i = 0; i < n; ++i) {
    x = x * 6364136223846793005u + 1442695040888963407u;
    bytes[i] = (uint8_t)(x >> 56);
    words[i] = (uint32_t)(x >> 32) | 1u;
    longs[i] = x;
    shorts[i] = (int16_t)(x >> 40);
  }
}

// As SQLite's readSuperJournal: v -= p[i].
__attribute__((noinline)) uint32_t checksum(const uint8_t *p, uint32_t n, uint32_t v) {
  for (uint32_t i = 0; i < n; ++i) {
    v -= p[i];
  }
  return v;
}

__attribute__((noinline)) uint64_t sum_longs(const uint64_t *p, uint32_t n) {
  uint64_t v = 0;
  for (uint32_t i = 0; i < n; ++i) {
    v += p[i];
  }
  return v;
}

__attribute__((noinline)) uint32_t xor_words(const uint32_t *p, uint32_t n) {
  uint32_t v = 0;
  for (uint32_t i = 0; i < n; ++i) {
    v ^= p[i];
  }
  return v;
}

__attribute__((noinline)) uint32_t and_words(const uint32_t *p, uint32_t n) {
  uint32_t v = ~0u;
  for (uint32_t i = 0; i < n; ++i) {
    v &= p[i] | 0x80000000u;
  }
  return v;
}

__attribute__((noinline)) uint32_t or_bytes(const uint8_t *p, uint32_t n) {
  uint32_t v = 0;
  for (uint32_t i = 0; i < n; ++i) {
    v |= (uint32_t)(p[i] & 0x7fu) << (p[i] >> 7);
  }
  return v;
}

__attribute__((noinline)) uint32_t product_words(const uint32_t *p, uint32_t n) {
  uint32_t v = 1;
  for (uint32_t i = 0; i < n; ++i) {
    v *= p[i];
  }
  return v;
}

__attribute__((noinline)) int32_t max_shorts(const int16_t *p, uint32_t n) {
  int16_t v = INT16_MIN;
  for (uint32_t i = 0; i < n; ++i) {
    v = p[i] > v ? p[i] : v;
  }
  return v;
}

__attribute__((noinline)) uint32_t min_words(const uint32_t *p, uint32_t n) {
  uint32_t v = UINT32_MAX;
  for (uint32_t i = 0; i < n; ++i) {
    v = p[i] < v ? p[i] : v;
  }
  return v;
}

static uint64_t mix(uint64_t h, uint64_t v) { return (h ^ v) * 1099511628211u; }

// The builtins over one vector of N elements of T read from p.
#define INTEGER_CASE(T, N, name)                                                                                   \
  typedef T name##_vector __attribute__((ext_vector_type(N)));                                                     \
  __attribute__((noinline)) uint64_t name(const T *p) {                                                            \
    name##_vector v;                                                                                               \
    for (int i = 0; i < N; ++i) v[i] = p[i];                                                                      \
    uint64_t h = 0;                                                                                                \
    h = mix(h, (uint64_t)__builtin_reduce_add(v));                                                                \
    h = mix(h, (uint64_t)__builtin_reduce_mul(v));                                                                \
    h = mix(h, (uint64_t)__builtin_reduce_and(v));                                                                \
    h = mix(h, (uint64_t)__builtin_reduce_or(v));                                                                 \
    h = mix(h, (uint64_t)__builtin_reduce_xor(v));                                                                \
    h = mix(h, (uint64_t)__builtin_reduce_max(v));                                                                \
    h = mix(h, (uint64_t)__builtin_reduce_min(v));                                                                \
    return h;                                                                                                      \
  }

#define INTEGER_CASES(T, name) INTEGER_CASE(T, 3, name##_3) INTEGER_CASE(T, 5, name##_5) INTEGER_CASE(T, 7, name##_7)
INTEGER_CASES(int8_t, s8)
INTEGER_CASES(uint8_t, u8)
INTEGER_CASES(int16_t, s16)
INTEGER_CASES(uint16_t, u16)
INTEGER_CASES(int32_t, s32)
INTEGER_CASES(uint32_t, u32)
INTEGER_CASES(int64_t, s64)
INTEGER_CASES(uint64_t, u64)


static uint64_t bits_of(double x) { uint64_t b; memcpy(&b, &x, sizeof b); return b; }

#define FLOAT_CASE(T, N, name)                                                                                     \
  typedef T name##_vector __attribute__((ext_vector_type(N)));                                                     \
  __attribute__((noinline)) uint64_t name(const T *p) {                                                            \
    name##_vector v;                                                                                               \
    for (int i = 0; i < N; ++i) v[i] = p[i];                                                                      \
    return mix(bits_of((double)__builtin_reduce_max(v)), bits_of((double)__builtin_reduce_min(v)));              \
  }
FLOAT_CASE(float, 3, f32_3)
FLOAT_CASE(float, 4, f32_4)
FLOAT_CASE(double, 5, f64_5)
FLOAT_CASE(double, 7, f64_7)

static float floats[CAPACITY];
static double doubles[CAPACITY];

__attribute__((noinline)) float sum_floats(const float *p, uint32_t n) {
  float v = 0.5f;
#pragma clang loop vectorize(enable)
  for (uint32_t i = 0; i < n; ++i) v += p[i];
  return v;
}

__attribute__((noinline)) double product_doubles(const double *p, uint32_t n) {
  double v = 1.0;
#pragma clang loop vectorize(enable)
  for (uint32_t i = 0; i < n; ++i) v *= p[i];
  return v;
}

__attribute__((noinline)) float sum_floats_reassociated(const float *p, uint32_t n) {
#pragma clang fp reassociate(on)
  float v = 0.5f;
  for (uint32_t i = 0; i < n; ++i) v += p[i];
  return v;
}

__attribute__((noinline)) double product_doubles_reassociated(const double *p, uint32_t n) {
#pragma clang fp reassociate(on)
  double v = 1.0;
  for (uint32_t i = 0; i < n; ++i) v *= p[i];
  return v;
}

uint64_t entry(uint64_t seed, uint64_t count) {
  uint32_t n = (uint32_t)(count % (CAPACITY + 1));
  fill(seed, n < 8 ? 8 : n);
  uint64_t parts[] = {checksum(bytes, n, (uint32_t)seed), sum_longs(longs, n), xor_words(words, n),
                      and_words(words, n), or_bytes(bytes, n), product_words(words, n),
                      (uint64_t)(int64_t)max_shorts(shorts, n), min_words(words, n)};
  uint64_t h = 0;
  for (unsigned i = 0; i < sizeof parts / sizeof parts[0]; ++i) {
    h = (h ^ parts[i]) * 1099511628211u;
  }
  int8_t s8v[8];
  int16_t s16v[8];
  int32_t s32v[8];
  int64_t s64v[8];
  for (int i = 0; i < 8; ++i) {
    s8v[i] = (int8_t)bytes[i];
    s16v[i] = shorts[i];
    s32v[i] = (int32_t)words[i];
    s64v[i] = (int64_t)longs[i];
  }
  const uint16_t *u16v = (const uint16_t *)shorts;
  uint64_t integers[] = {s8_3(s8v),  s8_5(s8v),  s8_7(s8v),  u8_3(bytes), u8_5(bytes), u8_7(bytes),
                         s16_3(s16v), s16_5(s16v), s16_7(s16v), u16_3(u16v), u16_5(u16v), u16_7(u16v),
                         s32_3(s32v), s32_5(s32v), s32_7(s32v), u32_3(words), u32_5(words), u32_7(words),
                         s64_3(s64v), s64_5(s64v), s64_7(s64v), u64_3(longs), u64_5(longs), u64_7(longs)};
  for (unsigned i = 0; i < sizeof integers / sizeof integers[0]; ++i) h = mix(h, integers[i]);
  // Small nonzero integers, and a NaN in one lane of the extrema's input for odd seeds.
  uint32_t m = n < 8 ? 8 : n;
  for (uint32_t i = 0; i < m; ++i) {
    int k = (int)(longs[i] % 15) - 7;
    floats[i] = (float)(k == 0 ? 9 : k);
    doubles[i] = (double)(k == 0 ? 9 : k) / 2;
  }
  float fv[8];
  double dv[8];
  memcpy(fv, floats, sizeof fv);
  memcpy(dv, doubles, sizeof dv);
  if (seed & 1) {
    fv[seed % 3] = __builtin_nanf("");
    dv[seed % 5] = __builtin_nan("");
  }
  h = mix(h, f32_3(fv));
  h = mix(h, f32_4(fv));
  h = mix(h, f64_5(dv));
  h = mix(h, f64_7(dv));
  // A product of at most 16 factors k/2 with |k| <= 9 is exact in double in every order (9^16 < 2^53).
  uint32_t k = n < 16 ? n : 16;
  h = mix(h, bits_of(sum_floats(floats, n)));
  h = mix(h, bits_of(product_doubles(doubles, k)));
  h = mix(h, bits_of(sum_floats_reassociated(floats, n)));
  h = mix(h, bits_of(product_doubles_reassociated(doubles, k)));
  return h;
}

#ifdef NATIVE
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  for (int i = 1; i + 1 < argc; i += 2) {
    printf("%llu\n", (unsigned long long)entry(strtoull(argv[i], 0, 10), strtoull(argv[i + 1], 0, 10)));
  }
  return 0;
}
#endif
