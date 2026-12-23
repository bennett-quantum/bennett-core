/* Blocks of memory of a size known when the program is compiled, set, copied and moved at every distance from a word
 * boundary the test uses: each byte in the block and beside it is checked. The bytes come from volatile objects, so the
 * optimiser knows none of them. Returns 0 or the number of the first check that failed. */
typedef unsigned char byte;
enum { SPAN = 176, FROM = 13 };
static volatile byte seed = 37;
static byte from[SPAN], to[SPAN];
static int checks;

static byte at(int i) { return (byte)(seed + 7 * i); }

static void fill(void) {
  for (int i = 0; i < SPAN; i++) from[i] = at(i), to[i] = (byte)~at(i);
}

/* to[start .. start + size) is `inside` of its offset, and every other byte is as filled */
#define CHECK(start, size, inside)                                            \
  do {                                                                        \
    checks++;                                                                 \
    for (int i = 0; i < SPAN; i++) {                                          \
      int k = i - (start);                                                    \
      byte want = k >= 0 && k < (size) ? (byte)(inside) : (byte)~at(i);       \
      if (to[i] != want) return checks;                                       \
    }                                                                         \
  } while (0)

#define SIZE(n)                                                               \
  for (int start = 0; start < 3; start++) {                                   \
    fill(), __builtin_memset(to + start, seed, n);                            \
    CHECK(start, n, seed);                                                    \
    fill(), __builtin_memset(to + start, 0, n);                               \
    CHECK(start, n, 0);                                                       \
    fill(), __builtin_memcpy(to + start, from + FROM, n);                     \
    CHECK(start, n, at(FROM + k));                                            \
    fill(), __builtin_memmove(to + start, to + start + 1, n);                 \
    CHECK(start, n, ~at(start + 1 + k));                                      \
    fill(), __builtin_memmove(to + start + 1, to + start, n);                 \
    CHECK(start + 1, n, ~at(start + k));                                      \
  }

int main(void) {
  SIZE(1) SIZE(2) SIZE(3) SIZE(5) SIZE(7) SIZE(8) SIZE(12)
  SIZE(15) SIZE(16) SIZE(17) SIZE(24) SIZE(31) SIZE(32) SIZE(33)
  SIZE(48) SIZE(63) SIZE(64) SIZE(65) SIZE(100) SIZE(131)
  return 0;
}
