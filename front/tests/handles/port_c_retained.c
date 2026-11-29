#include "port_c.h"

struct copy { uint8_t q, s, r, a, b, next_a, next_b; };
static void old_a(void *p) {
    struct copy *b = p;
    b->a = 3 + 2 * b->q;
}
static void old_b(void *p) {
    struct copy *b = p;
    b->b = 9 + 2 * b->s;
}
static void overwrite_pair(void *p) {
    struct copy *b = p;
    b->next_a = b->r ? 7 : b->a;
    b->next_b = b->r ? 13 : b->b;
}
uint64_t recompute_pair(uint64_t budget, unsigned prep, unsigned kind, unsigned read_q) {
    bq_reg q = prepare(1, prep, prep == 2);
    bq_reg s = kind == 3 ? prepare(1, prep, prep == 2) : q;
    bq_reg a = bq_alloc(8), b = bq_alloc(8), target = prepare(1, 1, 0);
    bq_reg fault = bq_fault_alloc();
    struct copy image = {0};
    bq_field first[] = {BQ_IN_ALL(q, struct copy, q), BQ_OUT_ALL(a, struct copy, a)};
    bq_field second[] = {BQ_IN_ALL(s, struct copy, s), BQ_OUT_ALL(b, struct copy, b)};
    APPLY(old_a, image, first);
    APPLY(old_b, image, second);
    if (kind == 0) GATE(X, target, 0);
    else if (kind == 1) controlled(BQ_GATE_Z, target, q);
    else GATE(X, q, 0);
    if (kind < 2) APPLY(old_a, image, first);
    if (kind != 2) APPLY(old_b, image, second);
    bq_free(a);
    bq_free(b);
    if (prep == 2) {
        GATE(H, q, 0);
        if (kind == 3) GATE(H, s, 0);
    }
    bq_reg final_a = prepare(8, 3, 0), final_b = prepare(8, 9, 0);
    uint64_t lo = take(final_a, 8), hi = take(final_b, 8);
    uint64_t value = read_q ? take(q, 1) : lo | hi << 8;
    check_fault(fault);
    return value;
}

uint64_t two_stage(uint64_t budget, unsigned prep, unsigned changed) {
    unsigned superposed = prep == 8;
    bq_reg q = prepare(1, prep & 1, superposed);
    bq_reg s = prepare(1, (prep >> 1) & 1, superposed);
    bq_reg r = prepare(1, prep >> 2, superposed);
    if (superposed) { GATE(S, q, 0); GATE(Z, s, 0); }
    bq_reg a = bq_alloc(8), b = bq_alloc(8);
    bq_reg lo = bq_alloc(8), hi = bq_alloc(8), fault = bq_fault_alloc();
    struct copy image = {0};
    bq_field first[] = {BQ_IN_ALL(q, struct copy, q), BQ_OUT_ALL(a, struct copy, a)};
    bq_field second[] = {BQ_IN_ALL(s, struct copy, s), BQ_OUT_ALL(b, struct copy, b)};
    bq_field last[] = {
        BQ_IN_ALL(r, struct copy, r), BQ_IN_ALL(a, struct copy, a), BQ_IN_ALL(b, struct copy, b),
        BQ_OUT_ALL(lo, struct copy, next_a), BQ_OUT_ALL(hi, struct copy, next_b),
    };
    APPLY(old_a, image, first);
    APPLY(old_b, image, second);
    if (changed) GATE(X, q, 0);
    APPLY(overwrite_pair, image, last);
    if (!changed) APPLY(old_a, image, first);
    APPLY(old_b, image, second);
    bq_free(a);
    bq_free(b);
    uint64_t low = take(lo, 8), high = take(hi, 8);
    check_fault(fault);
    return low | high << 8;
}

struct update { uint8_t q, r, old, out; };
static void conditional_byte(void *p) {
    struct update *b = p;
    b->out = b->q ? b->old : 0;
}
static void overwrite_byte(void *p) {
    struct update *b = p;
    b->out = b->r ? 0xc3 : b->old;
}
uint64_t memory_overwrites(uint64_t budget, unsigned shape) {
    bq_reg q = prepare(1, 0, 1), r = bq_alloc(1), value = bq_alloc(8), fault = bq_fault_alloc();
    struct update image = {.old = shape == 1 ? (0x41 ^ 0x7a) : (0x41 ^ 0xa2)};
    bq_field fields[] = {BQ_IN_ALL(q, struct update, q), BQ_OUT_ALL(value, struct update, out)};
    load_word(value, 8, 0x41);
    APPLY(conditional_byte, image, fields);
    GATE(S, q, 0);
    if (shape == 1) APPLY(conditional_byte, image, fields);
    if (shape == 2) {
        GATE(H, r, 0);
        bq_reg next = bq_alloc(8);
        bq_field overwrite[] = {
            BQ_IN_ALL(r, struct update, r), BQ_IN_ALL(value, struct update, old),
            BQ_OUT_ALL(next, struct update, out),
        };
        APPLY(overwrite_byte, image, overwrite);
        bq_free(value);
        value = next;
    }
    uint64_t byte = take(value, 8), first = take(q, 1), second = take(r, 1);
    check_fault(fault);
    return byte | first << 8 | second << 9;
}

uint64_t overwrite_source(uint64_t budget, unsigned changed) {
    bq_reg q = prepare(1, 0, 1), a = prepare(8, 3, 0), fault = bq_fault_alloc();
    struct update image = {.old = 3 ^ 5};
    bq_field fields[] = {BQ_IN_ALL(q, struct update, q), BQ_OUT_ALL(a, struct update, out)};
    APPLY(conditional_byte, image, fields);
    if (!changed) {
        bq_reg marker = bq_alloc(1);
        GATE(Z, marker, 0);
        APPLY(conditional_byte, image, fields);
        GATE(H, q, 0);
    } else {
        GATE(H, q, 0);
        bq_free(a);
        a = prepare(8, 3, 0);
    }
    uint64_t byte = take(a, 8), bit = take(q, 1);
    check_fault(fault);
    return byte | bit << 8;
}

static void square_byte(void *p) {
    struct update *b = p;
    uint8_t y = b->old;
    for (unsigned t = b->q; t; t >>= 1) y = y * y + t;
    b->out = y;
}
uint64_t square_loop(uint64_t budget) {
    bq_reg x = prepare(2, 0, 1), old = prepare(8, 4, 0), y = bq_alloc(8), fault = bq_fault_alloc();
    struct update image = {0};
    bq_field fields[] = {
        BQ_IN_ALL(x, struct update, q), BQ_IN_ALL(old, struct update, old),
        BQ_OUT_ALL(y, struct update, out),
    };
    APPLY(square_byte, image, fields);
    bq_free(old);
    uint64_t lo = take(x, 2), hi = take(y, 8);
    check_fault(fault);
    return lo | hi << 8;
}
