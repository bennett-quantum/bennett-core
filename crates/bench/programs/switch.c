/* switch.c: an interpreter: a loop around a switch over the instructions of a small program in memory. The
 * input is the accumulator at the start. */
#include "bench.h"

enum { ADD, SHIFT, SKIP_ODD, XOR, BACK, STOP };
struct op { unsigned char code, arg; };
static const struct op code[] = { { ADD, 5 }, { SKIP_ODD, 0 }, { SHIFT, 1 }, { XOR, 9 }, { BACK, 4 }, { STOP, 0 } };

static uint64_t interpret(uint64_t x) {
    unsigned acc = (unsigned)x, rounds = 0;
    for (const struct op *p = code;; p++) {
        switch (p->code) {
        case ADD: acc += p->arg; break;
        case SHIFT: acc >>= p->arg; break;
        case SKIP_ODD: if (acc & 1) p++; break;
        case XOR: acc ^= p->arg; break;
        case BACK: if (acc > 7 && ++rounds < 4) p -= p->arg + 1; break;
        case STOP: return acc & 255;
        }
    }
}

BENCH(interpret, 5, 8)
