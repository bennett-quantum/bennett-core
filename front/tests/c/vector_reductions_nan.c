// The native driver of vector_reductions_nan.ll: prints entry(a, b, c) for each triple of doubles' bits on its
// command line.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
uint64_t entry(uint64_t a, uint64_t b, uint64_t c);
int main(int argc, char **argv) {
  for (int i = 1; i + 2 < argc; i += 3) {
    printf("%llu\n", (unsigned long long)entry(strtoull(argv[i], 0, 10), strtoull(argv[i + 1], 0, 10),
                                               strtoull(argv[i + 2], 0, 10)));
  }
  return 0;
}
