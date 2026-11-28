// Loops that clang -O2's loop vectoriser turns into a vector accumulator ended by an llvm.vector.reduce.* call:
// the checksum SQLite's journal reader computes (subtracting bytes), and the other integer reductions. The data
// come from the arguments, so nothing folds; `n` is a run-time trip count, so the vectorised loop has a
// remainder. Natively, `main` prints `entry(seed, n)` for each pair on its command line.
#include <stdint.h>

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

uint64_t entry(uint64_t seed, uint64_t count) {
  uint32_t n = (uint32_t)(count % (CAPACITY + 1));
  fill(seed, n);
  uint64_t parts[] = {checksum(bytes, n, (uint32_t)seed), sum_longs(longs, n), xor_words(words, n),
                      and_words(words, n), or_bytes(bytes, n), product_words(words, n),
                      (uint64_t)(int64_t)max_shorts(shorts, n), min_words(words, n)};
  uint64_t h = 0;
  for (unsigned i = 0; i < sizeof parts / sizeof parts[0]; ++i) {
    h = (h ^ parts[i]) * 1099511628211u;
  }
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
