#include "port_c.h"

struct arithmetic {
    uint8_t q, select, param, key;
    uint32_t first, out;
};

static void decision(void *p) {
    struct arithmetic *b = p;
    b->select = b->q == b->param;
}
uint64_t gate_sites(uint64_t budget, unsigned n, unsigned m, unsigned site, unsigned enable, unsigned nested) {
    bq_reg x = prepare(nested ? 2 : 1, 0, 1), y = bq_alloc(1);
    bq_reg flag = bq_alloc(1), fault = bq_fault_alloc();
    if (nested) GATE(S, x, 1);
    struct arithmetic image = {.param = nested ? 2 : 1};
    bq_field fields[] = {BQ_IN_ALL(x, struct arithmetic, q), BQ_OUT_ALL(flag, struct arithmetic, select)};
    if (enable) {
        APPLY(decision, image, fields);
        for (unsigned i = 0; i < n; ++i) {
            if (!nested) {
                if (i == site) controlled(BQ_GATE_X, y, flag);
            } else {
                for (unsigned j = 0; j < m; ++j) {
                    if (i == site && j == 1) {
                        controlled(BQ_GATE_H, y, flag);
                        controlled(BQ_GATE_S, y, flag);
                    } else if ((i ^ j) & 1) controlled(BQ_GATE_Z, y, flag);
                }
            }
        }
        APPLY(decision, image, fields);
    }
    bq_free(flag);
    uint64_t bit = take(y, 1), input = take(x, nested ? 2 : 1);
    check_fault(fault);
    return input | bit << 8;
}

struct mixed { uint8_t x, a, b; };
static NOINLINE unsigned delta(unsigned t) { return 19 * t + 1; }
static void mixed_results(void *p) {
    struct mixed *b = p;
    for (unsigned t = b->x; t; t >>= 1) {
        unsigned d = delta(t);
        b->a ^= d;
        b->b = 3 * b->b + d;
    }
}
uint64_t mixed(uint64_t budget) {
    bq_reg x = prepare(2, 0, 1), a = bq_alloc(8), b = bq_alloc(8), fault = bq_fault_alloc();
    GATE(H, a, 0);
    struct mixed image = {.b = 5};
    bq_field fields[] = {
        BQ_IN_ALL(x, struct mixed, x), BQ_OUT_ALL(a, struct mixed, a), BQ_OUT_ALL(b, struct mixed, b),
    };
    APPLY(mixed_results, image, fields);
    uint64_t input = take(x, 2), first = take(a, 8), second = take(b, 8);
    check_fault(fault);
    return input | first << 8 | second << 16;
}

struct wide { uint64_t a; uint16_t c; uint8_t q, d; unsigned i; };
static void wide_results(void *p) {
    struct wide *b = p;
    for (unsigned t = b->q; t; t >>= 1) {
        b->a ^= (UINT64_C(1) << ((b->i + t) & 63)) | t;
        b->c = b->c * 3u + (t ^ b->i);
        b->d = b->d * 5u ^ t;
    }
}
uint64_t wide(uint64_t budget, unsigned i) {
    bq_reg q = prepare(2, 0, 1), a = bq_alloc(64), c = bq_alloc(16), d = bq_alloc(8), fault = bq_fault_alloc();
    GATE(S, q, 1);
    struct wide image = {.a = UINT64_C(0x1020304050607080), .c = 0xabcd, .d = 0x66, .i = i};
    GATE(X, a, 61);
    bq_field fields[] = {
        BQ_IN_ALL(q, struct wide, q), BQ_OUT_ALL(a, struct wide, a),
        BQ_OUT_ALL(c, struct wide, c), BQ_OUT_ALL(d, struct wide, d),
    };
    APPLY(wide_results, image, fields);
    uint64_t low = take(a, 64), mid = take(c, 16), high = take(d, 8), bit = take(q, 2);
    check_fault(fault);
    return low ^ (mid | high << 16 | bit << 24);
}

static NOINLINE unsigned char caller(unsigned char x) {
    return x + (__builtin_return_address(0) != 0);
}
static void return_address(void *p) {
    struct arithmetic *b = p;
    b->out = caller(b->q);
}
uint64_t retaddr(uint64_t budget) {
    bq_reg x = prepare(1, 0, 1), y = bq_alloc(8), fault = bq_fault_alloc();
    struct arithmetic image = {0};
    bq_field fields[] = {BQ_IN_ALL(x, struct arithmetic, q), BQ_OUT_ALL(y, struct arithmetic, out)};
    APPLY(return_address, image, fields);
    uint64_t a = take(x, 1), b = take(y, 8);
    check_fault(fault);
    return 16 * a + b;
}

uint64_t current_control(uint64_t budget) {
    volatile bq_reg q = prepare(1, 0, 1);
    bq_reg y = bq_alloc(1), flag = bq_alloc(1), fault = bq_fault_alloc();
    controlled(BQ_GATE_X, y, q);
    GATE(X, q, 0);
    struct arithmetic image = {.param = 0};
    bq_field fields[] = {BQ_IN_ALL(q, struct arithmetic, q), BQ_OUT_ALL(flag, struct arithmetic, select)};
    APPLY(decision, image, fields);
    controlled(BQ_GATE_X, y, flag);
    APPLY(decision, image, fields);
    bq_free(flag);
    take(q, 1);
    uint64_t value = take(y, 1);
    check_fault(fault);
    return value;
}

static void precise_coarse(void *p) {
    struct arithmetic *b = p;
    b->out = (b->q ? b->param + b->key : b->first * 5 + b->param) ^ b->first;
}
static void inside_coarse(void *p) {
    struct arithmetic *b = p;
    b->key = b->param ^ 0x5a;
    precise_coarse(b);
}
uint64_t coarse(uint64_t budget, unsigned param, unsigned inside) {
    bq_reg a = prepare(1, 0, 1), c = prepare(1, 0, 1);
    uint64_t first = bq_measure(a, 0, 1), second = bq_measure(c, 0, 1);
    bq_reg k = prepare(8, (param * 3 + 1) & 0xff, 0);
    uint64_t early = bq_measure(k, 0, 8);
    load_word(k, 8, early ^ (param ^ 0x5a));
    bq_reg b = prepare(1, 0, 1), out = bq_alloc(32), fault = bq_fault_alloc();
    load_word(c, 1, second);
    controlled(BQ_GATE_X, c, b);
    struct arithmetic image = {.param = param, .key = inside ? 0 : param ^ 0x5a, .first = first};
    bq_field fields[] = {BQ_IN_ALL(b, struct arithmetic, q), BQ_OUT_ALL(out, struct arithmetic, out)};
    APPLY(inside ? inside_coarse : precise_coarse, image, fields);
    uint64_t y = take(out, 32), key = take(k, 8), bit = take(b, 1), copy = take(c, 1);
    take(a, 1);
    check_fault(fault);
    return y | key << 32 | bit << 40 | first << 48 | second << 49 | copy << 50 | early << 56;
}

static void thesis_inside(void *p) {
    struct arithmetic *b = p;
    unsigned t = b->q ? 3 : 0;
    unsigned value = t * t + 1;
    b->out = b->select ? b->q * value : value == 10;
}
static void thesis_outside(void *p) {
    struct arithmetic *b = p;
    b->out = b->q * b->param;
}
uint64_t thesis_pair(uint64_t budget, unsigned kind, unsigned inside) {
    bq_reg q = prepare(1, 0, 1), out = bq_alloc(kind < 3 ? 32 : 1), fault = bq_fault_alloc();
    struct arithmetic image = {.select = kind < 3, .param = kind < 3 ? 3 * 3 + 1 : 1};
    bq_field fields[] = {BQ_IN_ALL(q, struct arithmetic, q), BQ_OUT_ALL(out, struct arithmetic, out)};
    bq_fn *operation = inside ? thesis_inside : thesis_outside;
    if (kind != 1) APPLY(operation, image, fields);
    if (kind >= 3) GATE(Z, out, 0);
    if (kind == 0 || kind == 3) APPLY(operation, image, fields);
    uint64_t value;
    if (kind == 2) {
        uint64_t kept = take(out, 32), input = take(q, 1);
        value = kept == 10 * input;
    } else {
        GATE(H, q, 0);
        bq_free(out);
        value = take(q, 1);
    }
    check_fault(fault);
    return value;
}
