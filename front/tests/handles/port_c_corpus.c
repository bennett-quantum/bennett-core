#include "port_c.h"
#include "corpus.c"

struct corpus_input { uint8_t q, key, mask; uint32_t out; };
static unsigned char key_mask(unsigned char key) { return key * 37 + 11; }

#define PORT_CORPUS(f) \
    static void outside_##f(void *p) { \
        struct corpus_input *b = p; \
        b->out = f((unsigned char)(b->q ^ b->mask)); \
    } \
    static void inside_##f(void *p) { \
        struct corpus_input *b = p; \
        b->out = f((unsigned char)(b->q ^ key_mask(b->key))); \
    } \
    uint64_t port_##f(uint64_t budget, unsigned char key, unsigned inside) { \
        bq_reg q = prepare(8, 0, 1), out = bq_alloc(32), fault = bq_fault_alloc(); \
        struct corpus_input image = {.key = key, .mask = inside ? 0 : key_mask(key)}; \
        bq_field fields[] = {BQ_IN_ALL(q, struct corpus_input, q), BQ_OUT_ALL(out, struct corpus_input, out)}; \
        APPLY(inside ? inside_##f : outside_##f, image, fields); \
        uint64_t y = take(out, 32), x = take(q, 8) ^ key_mask(key), code = take(fault, BQ_FAULT_BITS); \
        return code << 40 | x << 32 | y; \
    }

CORPUS(PORT_CORPUS)
