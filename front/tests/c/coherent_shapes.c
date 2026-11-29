#include "bennett.h"

static unsigned char saved;

unsigned held_store(void) {
  _Bool q = 0;
  bennett_h(&q);
  bennett_s(&q);
  saved = 2 + q;
  unsigned value = bennett_measure_bytes(&saved, sizeof saved);
  unsigned input = bennett_measure(&q);
  return value << 1 | input;
}

unsigned inferred_control(void) {
  _Bool a = 0, b = 0, target = 0;
  bennett_h(&a);
  bennett_s(&a);
  bennett_h(&b);
  if (a && b)
    bennett_x(&target);
  unsigned value = bennett_measure(&target);
  unsigned low = bennett_measure(&a);
  unsigned high = bennett_measure(&b);
  return value << 2 | high << 1 | low;
}
