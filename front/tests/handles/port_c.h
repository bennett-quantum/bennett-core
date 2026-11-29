#ifndef BENNETT_TEST_PORT_C_H
#define BENNETT_TEST_PORT_C_H

#include "bq.h"

#define NOINLINE __attribute__((noinline))
#define ARRAY_LEN(a) (sizeof(a) / sizeof((a)[0]))
#define GATE(kind, reg, bit) bq_gate(BQ_GATE_##kind, reg, bit, 0, 0)
#define APPLY(fn, image, fields) \
    bq_apply(fn, budget, fault, &(image), sizeof(image), fields, ARRAY_LEN(fields), 0, 0)

static void load_word(bq_reg reg, unsigned width, uint64_t value) {
    for (unsigned i = 0; i < width; ++i)
        if ((value >> i) & 1) GATE(X, reg, i);
}

static bq_reg prepare(unsigned width, unsigned value, unsigned superposed) {
    bq_reg reg = bq_alloc(width);
    if (superposed) {
        for (unsigned i = 0; i < width; ++i) GATE(H, reg, i);
    } else {
        load_word(reg, width, value);
    }
    return reg;
}

static void controlled(unsigned kind, bq_reg target, bq_reg control) {
    bq_bit bit = bq_bit_of(control, 0);
    bq_gate(kind, target, 0, &bit, 1);
}

/* The measured value is ordinary. Return the measured register to zero before release. */
static uint64_t take(bq_reg reg, unsigned width) {
    uint64_t value = bq_measure(reg, 0, width);
    load_word(reg, width, value);
    bq_free(reg);
    return value;
}

/* The tests also observe the fault register before measurements where they
 * compare amplitudes. On the measured path propagate any code as a run fault. */
static void check_fault(bq_reg fault) {
    if (take(fault, BQ_FAULT_BITS)) __bennett_bad_argument();
}

#endif
