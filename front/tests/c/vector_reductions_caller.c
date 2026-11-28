// `a != b` on floats, which the front lowers to `__nesf2` from vector_reductions_runtime.c. Natively, `main`
// prints entry(a, b) for each pair of floats' bits on its command line, with the hardware's comparison.
#include <stdint.h>
#include <string.h>
int entry(uint32_t a_bits, uint32_t b_bits) {
  float a, b;
  memcpy(&a, &a_bits, 4);
  memcpy(&b, &b_bits, 4);
  return a != b;
}
#ifdef NATIVE
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
  for (int i = 1; i + 1 < argc; i += 2) {
    printf("%d\n", entry((uint32_t)strtoul(argv[i], 0, 10), (uint32_t)strtoul(argv[i + 1], 0, 10)));
  }
  return 0;
}
#endif
