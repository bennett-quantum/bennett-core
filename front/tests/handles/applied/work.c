/* work.c: an ordinary function applied to a register in superposition through bq_apply. It allocates and frees
 * on the heap, keeps a static buffer, writes a file of the C library's file model and reads part of it back,
 * and runs two nested loops whose trip counts depend on its argument. One budget covers all of it.
 *
 * The native build (-DNATIVE) runs work once per argument value in a fresh process. The device build applies it
 * to all eight values of a 3-qubit register at once: r ^= work(v). Its writes happen on the private copy of
 * memory and do not survive the apply; only r changes. */
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

__attribute__((noinline)) unsigned work(unsigned v) {
    static unsigned char buffer[32];
    unsigned n = v + 1;
    unsigned *heap = malloc(n * sizeof *heap);
    if (!heap) return 0xffffffffu;
    unsigned acc = 7;
    for (unsigned i = 0; i < n; ++i) {
        heap[i] = 0;
        for (unsigned j = 0; j <= i * v; ++j) {
            heap[i] += j ^ i;
            acc = acc * 31 + j + i;
        }
    }
    for (unsigned i = 0; i < sizeof buffer; ++i) buffer[i] += (unsigned char)(acc >> (8 * (i % 4))) ^ (unsigned char)i;
    int fd = open("applied.dat", O_CREAT | O_RDWR | O_TRUNC, 0600);
    if (fd < 0) return 0xfffffffeu;
    if (write(fd, buffer, sizeof buffer) != (ssize_t)sizeof buffer) return 0xfffffffdu;
    unsigned char back[2];
    if (lseek(fd, (off_t)(3 * v), SEEK_SET) < 0 || read(fd, back, sizeof back) != (ssize_t)sizeof back) return 0xfffffffcu;
    close(fd);
    unsigned result = acc ^ heap[v] ^ ((unsigned)back[0] << 8) ^ ((unsigned)back[1] << 16);
    free(heap);
    return result;
}

#ifdef NATIVE
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    printf("%u\n", work((unsigned)strtoul(argv[1], 0, 10)));
    return 0;
}
#else
#include "bq.h"

static uint64_t work_of(uint64_t v) { return work((unsigned)v); }

int main(void) {
    bq_reg v = bq_alloc(3), r = bq_alloc(32);
    for (uint64_t k = 0; k < 3; k++) bq_h(v, k);
    bq_apply_scoped_1(work_of, BQ_BUDGET(work), bq_fault(), bq_all(r), bq_all(v));   /* r ^= work(v) */
    bq_faults_check("work");
    uint64_t value = bq_measure(v, 0, 3), result = bq_measure(r, 0, 32);
    printf("work(%llu) = %llu\n", (unsigned long long)value, (unsigned long long)result);
    return 0;
}
#endif
