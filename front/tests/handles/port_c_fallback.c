#include "port_c.h"

/* The original fallback updates run on an image with four guards on each side. */
uint8_t image[12] = {0xa5, 0x5a, 0xc3, 0x3c, 1, 2, 3, 0, 0x96, 0x69, 0xf0, 0x0f};

static void update_image(unsigned q, unsigned r, unsigned shape) {
    uint8_t *cells = image + 4;
    if (!q) return;
    switch (shape) {
    case 0:
        cells[0] = 7;
        break;
    case 1:
        __builtin_memset(cells, r ? 5 : 6, 4);
        break;
    case 2:
        cells[0] += 2;
        if (r) cells[1] ^= 7;
        else cells[2] = cells[0] + 1;
        break;
    }
}

struct output_image { uint8_t q, r, shape; uint64_t lo; uint32_t hi; };
static void write_image(void *p) {
    struct output_image *b = p;
    update_image(b->q, b->r, b->shape);
    b->lo = 0;
    b->hi = 0;
    for (unsigned i = 0; i < sizeof b->lo; ++i) b->lo |= (uint64_t)image[i] << (8 * i);
    for (unsigned i = 0; i < sizeof b->hi; ++i) b->hi |= (uint32_t)image[i + sizeof b->lo] << (8 * i);
}

unsigned __int128 fallback(uint64_t budget, unsigned prep, unsigned shape) {
    unsigned basis = prep < 8 ? prep : 0;
    bq_reg q = prepare(1, basis & 1, 0), r = prepare(1, (basis >> 1) & 1, 0);
    bq_reg y = prepare(1, (basis >> 2) & 1, 0);
    if (prep >= 8) {
        bq_rotate(BQ_ROT_Y, 0.7, q, 0, 0, 0);
        if (prep == 8) { GATE(H, r, 0); GATE(S, r, 0); GATE(H, y, 0); GATE(T, y, 0); }
        else {
            bq_rotate(BQ_ROT_Y, 1.3, r, 0, 0, 0);
            bq_rotate(BQ_ROT_Y, 2.2, y, 0, 0, 0);
        }
    }
    bq_reg lo = bq_alloc(64), hi = bq_alloc(32), fault = bq_fault_alloc();
    struct output_image block = {.shape = shape};
    bq_field fields[] = {
        BQ_IN_ALL(q, struct output_image, q), BQ_IN_ALL(r, struct output_image, r),
        BQ_OUT_ALL(lo, struct output_image, lo), BQ_OUT_ALL(hi, struct output_image, hi),
    };
    bq_apply(write_image, budget, fault, &block, sizeof block, fields, ARRAY_LEN(fields), 0, 0);
    uint64_t low = take(lo, 64), high = take(hi, 32);
    uint64_t first = take(q, 1), second = take(r, 1), third = take(y, 1);
    check_fault(fault);
    return first | second << 1 | third << 2 | (unsigned __int128)low << 3 | (unsigned __int128)high << 67;
}

#ifdef PORT_C_NATIVE
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    if (argc != 3) return 1;
    unsigned prep = atoi(argv[1]), shape = atoi(argv[2]);
    update_image(prep & 1, (prep >> 1) & 1, shape);
    for (unsigned i = 0; i < sizeof image; ++i) printf("%u ", image[i]);
    return 0;
}
#endif
