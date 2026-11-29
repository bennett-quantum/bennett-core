/* rollback.c: the caller owns a heap object and an open file descriptor at the apply. The applied function
 * reallocates and frees the object, duplicates the descriptor, writes the file through the copy, moves the
 * shared offset and closes both descriptors. None of it survives the apply: afterwards the caller's object is
 * alive with its contents, the descriptor is open at its offset and the file holds what it held.
 *
 * The native build (-DNATIVE) runs the same setup and exchange once per argument value in a fresh process. The
 * device build applies exchange to all eight values of a 3-qubit register, then checks the object and the
 * descriptor (verify) and prints the measured value, the result and verify's status. */
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define NOINLINE __attribute__((noinline))
enum { VALUES = 8 };

static int setup(unsigned **original) {
    *original = malloc(VALUES * sizeof **original);
    if (!*original) return -1;
    for (unsigned i = 0; i < VALUES; ++i)
        (*original)[i] = 101 + 7 * i;
    int fd = open("rollback.dat", O_CREAT | O_TRUNC | O_RDWR, 0600);
    if (fd < 0 || write(fd, "ABCDEFGH", VALUES) != VALUES || lseek(fd, 1, SEEK_SET) != 1)
        return -1;
    return fd;
}

static NOINLINE unsigned exchange(unsigned n, unsigned *original, int fd) {
    unsigned value = original[n];
    volatile unsigned *grown = realloc(original, (VALUES + n + 1) * sizeof *original);
    if (!grown) return ~0u;
    unsigned kept = grown[n];
    grown[VALUES + n] = kept * 5;
    value ^= grown[VALUES + n];
    free((void *)grown);

    unsigned char replacement = 120 + n, observed = 0;
    int copy = dup(fd);
    if (copy < 0 || write(copy, &replacement, 1) != 1 || lseek(fd, -1, SEEK_CUR) != 1
        || read(fd, &observed, 1) != 1 || close(copy) != 0 || close(fd) != 0)
        return ~0u;
    return (value << 8) + observed;
}

#ifdef NATIVE
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    unsigned *original;
    int fd = setup(&original);
    if (fd < 0) return 3;
    unsigned result = exchange((unsigned)strtoul(argv[1], 0, 10), original, fd);
    if (result == ~0u) return 4;
    printf("%u\n", result);
    return 0;
}
#else
#include "bq.h"

static NOINLINE int verify(unsigned *original, int fd) {
    unsigned char observed = 0;
    if (lseek(fd, 0, SEEK_CUR) != 1 || read(fd, &observed, 1) != 1 || observed != 'B')
        return 1;
    /* Allocating again must leave the original object alive and its contents intact. */
    volatile unsigned *fresh = malloc(VALUES * sizeof *fresh);
    if (!fresh || fresh == original) return 2;
    for (unsigned i = 0; i < VALUES; ++i) {
        fresh[i] = i;
        if (original[i] != 101 + 7 * i) return 3;
    }
    free((void *)fresh);
    free(original);
    return close(fd) != 0;
}

/* The block: the ordinary operands in the image, the argument and the result as fields. */
struct exchange_block { uint64_t n, result; unsigned *original; int64_t fd; };

static void exchange_applied(void *block) {
    struct exchange_block *b = (struct exchange_block *)block;
    b->result = exchange((unsigned)b->n, b->original, (int)b->fd);
}

int main(void) {
    unsigned *original;
    int fd = setup(&original);
    if (fd < 0) return 5;
    bq_reg v = bq_alloc(3), r = bq_alloc(32);
    for (uint64_t k = 0; k < 3; k++) bq_h(v, k);
    struct exchange_block image = { 0, 0, original, fd };
    bq_field fields[2] = { BQ_IN_ALL(v, struct exchange_block, n), BQ_OUT_ALL(r, struct exchange_block, result) };
    bq_apply_scoped(exchange_applied, BQ_BUDGET(exchange), bq_fault(), &image, sizeof image, fields, 2);
    bq_faults_check("exchange");
    uint64_t value = bq_measure(v, 0, 3), result = bq_measure(r, 0, 32);
    printf("exchange(%llu) = %llu, verify %d\n", (unsigned long long)value, (unsigned long long)result,
           verify(original, fd));
    return 0;
}
#endif
