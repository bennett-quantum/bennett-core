#include "bq.h"

struct store_fields {
  uint8_t input, value;
};

static void store_value(void *p) {
  struct store_fields *f = p;
  f->value = 2 + f->input;
}

unsigned held_store(void) {
  bq_reg q = bq_alloc(1), saved = bq_alloc(8), fault = bq_fault_alloc();
  struct store_fields image = {0};
  bq_field fields[] = {
    BQ_IN_ALL(q, struct store_fields, input),
    BQ_OUT_ALL(saved, struct store_fields, value),
  };
  bq_gate(BQ_GATE_H, q, 0, 0, 0);
  bq_gate(BQ_GATE_S, q, 0, 0, 0);
  bq_apply(store_value, BQ_BUDGET(store_value), fault, &image, sizeof image, fields,
           sizeof fields / sizeof fields[0], 0, 0);
  unsigned value = bq_measure(saved, 0, 8);
  unsigned input = bq_measure(q, 0, 1);
  if (bq_fault_take(fault))
    return 1; /* outside the result set */
  bq_free(saved);
  bq_free(q);
  return value << 1 | input;
}

struct control_fields {
  uint8_t a, b, flip;
};

static void flip_if_both(void *p) {
  struct control_fields *f = p;
  f->flip = f->a & f->b;
}

unsigned inferred_control(void) {
  bq_reg a = bq_alloc(1), b = bq_alloc(1), target = bq_alloc(1), fault = bq_fault_alloc();
  struct control_fields image = {0};
  bq_field fields[] = {
    BQ_IN_ALL(a, struct control_fields, a),
    BQ_IN_ALL(b, struct control_fields, b),
    BQ_OUT_ALL(target, struct control_fields, flip),
  };
  bq_gate(BQ_GATE_H, a, 0, 0, 0);
  bq_gate(BQ_GATE_S, a, 0, 0, 0);
  bq_gate(BQ_GATE_H, b, 0, 0, 0);
  bq_apply(flip_if_both, BQ_BUDGET(flip_if_both), fault, &image, sizeof image, fields,
           sizeof fields / sizeof fields[0], 0, 0);
  unsigned value = bq_measure(target, 0, 1);
  unsigned low = bq_measure(a, 0, 1);
  unsigned high = bq_measure(b, 0, 1);
  if (bq_fault_take(fault))
    return 3; /* outside the result set */
  bq_free(target);
  bq_free(b);
  bq_free(a);
  return value << 2 | high << 1 | low;
}
