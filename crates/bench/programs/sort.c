/* sort.c: insertion sort of four 2-bit numbers in an array. */
#include "bench.h"

static unsigned char a[4];

static uint64_t sort(uint64_t x) {
    for (int i = 0; i < 4; i++) a[i] = x >> 2 * i & 3;
    for (int i = 1; i < 4; i++) {
        unsigned char key = a[i];
        int j = i;
        for (; j > 0 && a[j - 1] > key; j--) a[j] = a[j - 1];
        a[j] = key;
    }
    return a[0] | a[1] << 2 | a[2] << 4 | a[3] << 6;
}

BENCH(sort, 8, 8)
