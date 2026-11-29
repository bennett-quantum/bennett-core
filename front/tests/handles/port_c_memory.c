#include "port_c.h"

/* Each block carries its ordinary initial values and names the bytes written
 * to handles. The same functions are callable on ordinary C objects. */
struct bytes {
    uint8_t q, r, s, mode, a, b;
};

static NOINLINE void put(unsigned q, uint8_t *p, uint8_t *r) {
    if (q & 1) {
        *p = 5 + (q & 2);
        *r = 9 + (q & 2);
    }
}

static NOINLINE void put_restrict(unsigned q, uint8_t *restrict p, uint8_t *restrict r) {
    put(q, p, r);
}

static void pointer_pair(void *p) {
    struct bytes *b = p;
    if (b->mode == 0) {
        uint8_t *same = b->r ? &b->a : &b->b;
        put(b->q, same, same);
    } else if (b->mode == 1) {
        put(b->q, &b->a, &b->b);
    } else {
        put_restrict(b->q, &b->a, &b->b);
    }
}

static NOINLINE void store_bytes(uint8_t *p, uint8_t *r) {
    *p = 5;
    *r = 7;
}

static NOINLINE void store_disjoint(uint8_t *restrict p, uint8_t *restrict r) {
    store_bytes(p, r);
}

static void aliased_byte(void *p) {
    struct bytes *b = p;
    if (!b->q) return;
    if (b->mode == 0) store_bytes(&b->a, &b->a);
    else if (b->mode == 1) store_bytes(&b->a, &b->b);
    else store_disjoint(&b->a, &b->b);
}

static uint8_t *volatile saved;
static NOINLINE unsigned peek(void) { return *saved; }
static NOINLINE unsigned restricted_writer(uint8_t *restrict p, unsigned q) {
    saved = p;
    if (q) *p = 5;
    return peek();
}
static void saved_pointer(void *p) {
    struct bytes *b = p;
    b->a = restricted_writer(&b->a, b->q);
}

uint8_t other = 19;
static NOINLINE unsigned read_global(void) { return other; }
static NOINLINE unsigned relay(void) { return 1 + read_global(); }
static NOINLINE unsigned snapshot(bq_reg value) { return take(value, 8); }
static NOINLINE unsigned read_off_span(const uint8_t *p) { return *p; }

static void write_five(void *p) {
    struct bytes *b = p;
    if (b->q) b->a = 5;
}

static void write_span(void *p) {
    struct bytes *b = p;
    if (b->q) { b->a = 5; b->b = 7; }
}

static void write_adjacent_bytes(void *p) {
    struct bytes *b = p;
    if (b->q) { b->a = 51; b->b = 74; }
}

static void write_local(void *p) {
    struct bytes *b = p;
    if (b->q) b->b = 7;
}

static void straight_then_region(void *p) {
    struct bytes *b = p;
    b->a = 3 + 2 * b->q;
    if (b->r) { b->a = 7; b->b = 9; }
}

static void straight_then_add(void *p) {
    struct bytes *b = p;
    b->a = b->q + 1;
    if (b->r) b->a += 4;
}

static void straight_two_bytes(void *p) {
    struct bytes *b = p;
    b->a = b->q;
    b->b = b->q + 5;
    if (b->r) b->b = 2;
}

uint64_t pointer_pairs(uint64_t budget, unsigned prep, unsigned which, unsigned kind) {
    bq_reg q = prepare(2, prep, 0), a = bq_alloc(8), b = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.r = which, .mode = kind, .a = 0x93, .b = 0xc3};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a), BQ_OUT_ALL(b, struct bytes, b)};
    APPLY(pointer_pair, image, fields);
    uint64_t lo = take(a, 8), hi = take(b, 8);
    check_fault(fault);
    return lo | hi << 8;
}

uint64_t same_byte(uint64_t budget, unsigned kind) {
    bq_reg q = prepare(1, 1, 0), a = bq_alloc(8), b = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.mode = kind, .a = 3, .b = 3};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a), BQ_OUT_ALL(b, struct bytes, b)};
    APPLY(aliased_byte, image, fields);
    uint64_t lo = take(a, 8), hi = take(b, 8);
    check_fault(fault);
    return lo | hi << 8;
}

uint64_t two_callees(uint64_t budget, unsigned prep) {
    bq_reg q = prepare(1, prep, 0), a = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.a = 3};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a)};
    APPLY(write_five, image, fields);
    unsigned ordinary = relay();
    uint64_t value = take(a, 8);
    check_fault(fault);
    return ordinary | value << 8;
}

uint64_t live_in_callee(uint64_t budget, unsigned use_saved) {
    bq_reg q = prepare(1, 1, 0), a = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.a = 3};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a)};
    APPLY(use_saved ? saved_pointer : write_five, image, fields);
    uint64_t value = use_saved ? take(a, 8) : snapshot(a);
    check_fault(fault);
    return value;
}

uint64_t straight_then_later(uint64_t budget, unsigned prep, unsigned shape) {
    bq_reg q = prepare(1, prep & 1, prep == 4), r = prepare(1, prep >> 1, prep == 4);
    bq_reg out = bq_alloc(16), fault = bq_fault_alloc();
    struct bytes image = {.a = 1, .b = shape ? 0 : 13};
    bq_field fields[] = {
        BQ_IN_ALL(q, struct bytes, q), BQ_IN_ALL(r, struct bytes, r),
        BQ_OUT(bq_slice_of(out, 0, 8), struct bytes, a), BQ_OUT(bq_slice_of(out, 8, 8), struct bytes, b),
    };
    APPLY(shape == 0 ? straight_then_region : shape == 1 ? straight_then_add : straight_two_bytes, image, fields);
    uint64_t value = take(out, 16), first = take(q, 1), second = take(r, 1);
    check_fault(fault);
    return value | first << 16 | second << 17;
}

uint64_t disjoint_read(uint64_t budget, unsigned definite) {
    bq_reg q = prepare(1, 1, !definite), a = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.a = definite ? 3 : 1, .b = definite ? 9 : 2};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a)};
    APPLY(write_five, image, fields);
    unsigned disjoint = read_off_span(&image.b);
    uint64_t value = take(a, 8);
    check_fault(fault);
    return disjoint | value << 8;
}

uint64_t partial_span(uint64_t budget, unsigned read_high) {
    bq_reg q = prepare(1, 0, 1), span = bq_alloc(16), fault = bq_fault_alloc();
    struct bytes image = {.a = read_high ? 3 : 1, .b = read_high ? 4 : 2};
    bq_field fields[] = {
        BQ_IN_ALL(q, struct bytes, q),
        BQ_OUT(bq_slice_of(span, 0, 8), struct bytes, a), BQ_OUT(bq_slice_of(span, 8, 8), struct bytes, b),
    };
    APPLY(read_high ? write_adjacent_bytes : write_span, image, fields);
    volatile uint8_t low = bq_measure(span, 0, 8);
    uint64_t value = low;
    if (read_high) value |= bq_measure(span, 8, 8) << 8;
    check_fault(fault);
    return value;
}

uint64_t selector(uint64_t budget, unsigned measure) {
    bq_reg q = prepare(1, 0, 1), a = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.a = 3};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a)};
    APPLY(write_five, image, fields);
    uint64_t result = 17;
    if (measure) {
        uint64_t old = take(a, 8);
        image.a = old;
        result = old + image.a;
    } else {
        bq_free(a);
    }
    check_fault(fault);
    return result;
}

static NOINLINE uint64_t local(uint64_t budget) {
    bq_reg q = prepare(1, 0, 1), b = bq_alloc(8), fault = bq_fault_alloc();
    struct bytes image = {.a = 3, .b = 5};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(b, struct bytes, b)};
    APPLY(write_local, image, fields);
    uint64_t value = take(b, 8);
    image.b = value;
    if (value == 7) GATE(X, q, 0);
    bq_free(q);
    check_fault(fault);
    return image.a | (uint64_t)image.b << 8 | value << 16;
}
uint64_t measured_local(uint64_t budget) { return local(budget); }

struct two_objects { uint8_t q, lo, hi, b; };
static void write_objects(void *p) {
    struct two_objects *b = p;
    if (b->q) { b->lo = 1; b->hi = 0x45; b->b = 7; }
}
uint64_t two_objects(uint64_t budget, unsigned prep) {
    bq_reg q = prepare(1, prep, 0), a = bq_alloc(16), b = bq_alloc(8), fault = bq_fault_alloc();
    struct two_objects image = {.lo = 3, .hi = 3, .b = 3};
    bq_field fields[] = {
        BQ_IN_ALL(q, struct two_objects, q), BQ_OUT(bq_slice_of(a, 0, 8), struct two_objects, lo),
        BQ_OUT(bq_slice_of(a, 8, 8), struct two_objects, hi), BQ_OUT_ALL(b, struct two_objects, b),
    };
    APPLY(write_objects, image, fields);
    uint64_t lo = take(a, 16), hi = take(b, 8);
    check_fault(fault);
    return lo | hi << 16;
}

uint64_t measure_other(uint64_t budget) {
    bq_reg q = prepare(1, 0, 1), a = bq_alloc(8), k = prepare(8, 6, 0), fault = bq_fault_alloc();
    struct bytes image = {.a = 1};
    bq_field fields[] = {BQ_IN_ALL(q, struct bytes, q), BQ_OUT_ALL(a, struct bytes, a)};
    APPLY(write_five, image, fields);
    uint64_t early = snapshot(k), held = bq_measure(a, 0, 8), again = snapshot(a), bit = take(q, 1);
    check_fault(fault);
    return early | held << 8 | again << 16 | bit << 24;
}

static uint8_t global_image[] = {34, 17, 5, 9, 3, 6, 66};
static const uint8_t pattern[] = {47, 181};
struct span_image { uint8_t q, pointer; uint8_t bytes[7]; };
static NOINLINE void pointer_memops(uint8_t *p) {
    p[1] ^= 0x37;
    __builtin_memset(p + 2, 0x85, 2);
    __builtin_memcpy(p + 4, pattern, sizeof pattern);
}
static NOINLINE void global_memops(void) {
    global_image[1] ^= 0x37;
    __builtin_memset(global_image + 2, 0x85, 2);
    __builtin_memcpy(global_image + 4, pattern, sizeof pattern);
}
static void span_memops(void *p) {
    struct span_image *b = p;
    if (!b->q) return;
    if (b->pointer) pointer_memops(b->bytes);
    else {
        global_memops();
        __builtin_memcpy(b->bytes, global_image, sizeof global_image);
    }
}
uint64_t memops(uint64_t budget, unsigned prep, unsigned pointer) {
    bq_reg q = prepare(1, prep, prep == 2), span = bq_alloc(40), fault = bq_fault_alloc();
    if (prep == 2) GATE(S, q, 0);
    struct span_image image = {.pointer = pointer, .bytes = {34, 17, 5, 9, 3, 6, 66}};
    bq_field fields[] = {
        BQ_IN_ALL(q, struct span_image, q),
        bq_field_of(bq_all(span), offsetof(struct span_image, bytes) + 1, sizeof image.bytes - 2, BQ_DIR_OUT),
    };
    APPLY(span_memops, image, fields);
    uint64_t bytes = take(span, 40);
    bq_free(q);
    check_fault(fault);
    /* The applied writer's global mutations have been undone, even when it used global memory. */
    for (unsigned i = 0; i < sizeof global_image; ++i)
        if (global_image[i] != image.bytes[i]) __bennett_bad_argument();
    return image.bytes[0] | bytes << 8 | (uint64_t)image.bytes[6] << 48;
}

struct seeded_update { uint8_t q, count; uint32_t initial, factor, bias, packed; };
static void short_loop(void *p) {
    struct seeded_update *b = p;
    if (b->q & 4) {
        uint32_t acc = b->initial;
        #pragma clang loop unroll(disable)
        for (unsigned i = 0; i <= (b->q & 3); ++i) acc = (acc ^ (acc >> 7)) * b->factor + i;
        b->packed = 0;
        for (unsigned i = 0; i < b->count; ++i) {
            unsigned shift = 8 * i;
            uint8_t byte = (acc >> shift) + (b->bias >> shift);
            b->packed |= (uint32_t)byte << shift;
        }
    }
}
uint64_t seeded_loop(uint64_t budget, unsigned prep, unsigned count, unsigned initial,
                     unsigned factor, unsigned bias, unsigned packed) {
    bq_reg q = prepare(3, prep, 0), value = bq_alloc(8 * count), fault = bq_fault_alloc();
    struct seeded_update image = {.count = count, .initial = initial, .factor = factor, .bias = bias, .packed = packed};
    bq_field fields[] = {BQ_IN_ALL(q, struct seeded_update, q), BQ_OUT_ALL(value, struct seeded_update, packed)};
    APPLY(short_loop, image, fields);
    uint64_t result = take(value, 8 * count);
    check_fault(fault);
    return result;
}

#ifdef PORT_C_NATIVE
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    if (argc == 7) {
        struct seeded_update image = {
            .q = atoi(argv[1]), .count = atoi(argv[2]), .initial = strtoul(argv[3], 0, 10),
            .factor = strtoul(argv[4], 0, 10), .bias = strtoul(argv[5], 0, 10), .packed = strtoul(argv[6], 0, 10),
        };
        short_loop(&image);
        printf("%u\n", image.packed);
        return 0;
    }
    if (argc != 5) return 1;
    unsigned which = atoi(argv[1]), q = atoi(argv[2]), r = atoi(argv[3]), mode = atoi(argv[4]);
    struct bytes b = {.q = q, .r = r, .mode = mode, .a = 3, .b = 13};
    uint64_t value;
    switch (which) {
    case 0:
        b.a = 0x93;
        b.b = 0xc3;
        pointer_pair(&b);
        value = b.a | b.b << 8;
        break;
    case 1:
        write_five(&b);
        value = relay() | b.a << 8;
        break;
    case 2:
        if (mode) saved_pointer(&b);
        else write_five(&b);
        value = b.a;
        break;
    case 3:
        straight_then_region(&b);
        value = b.a | b.b << 8;
        break;
    default: {
        struct span_image span = {.q = q, .pointer = r, .bytes = {34, 17, 5, 9, 3, 6, 66}};
        span_memops(&span);
        value = 0;
        for (unsigned i = 0; i < sizeof span.bytes; ++i) value |= (uint64_t)span.bytes[i] << (8 * i);
        break;
    }
    }
    printf("%llu\n", (unsigned long long)value);
    return 0;
}
#endif
