/* The bytecode interpreter of copies_on_reach.rs, an_interpreter_with_cold_cases_runs_where_execution_reaches.
 * The test writes the same program as device text (`interpreter` and `large_helper` there), with the cold
 * cases' additions and the helper's calls as parameters so that it can double them; this file says what that
 * text computes. The applied function gets the address of its block: byte 0 holds the input x, a return
 * leaves the accumulator in byte 1. The program is a static table, so its bytes are a declared segment. */

#include <stdint.h>

static const uint8_t program[16] = {
    3, 0, /* XORX:   acc ^= x                          */
    2, 0, /* BRX 0:  skip the next instruction if x bit 0 */
    1, 5, /* ADDI 5                                    */
    2, 1, /* BRX 1                                     */
    1, 3, /* ADDI 3                                    */
    2, 2, /* BRX 2                                     */
    1, 7, /* ADDI 7                                    */
    0, 0, /* HALT                                      */
};

/* A doubling call tree 20 levels deep (21 in the doubled variant), each level calling the next twice and the
 * last adding one; the device text spells out one function per level. Its call paths cost the emitter's planner
 * far more than the activation route can touch in the test's budget, though no input reaches it. */
static uint8_t level(uint8_t a, int depth) {
    if (depth == 20) return a + 1;
    return level(level(a, depth + 1), depth + 1);
}

static uint8_t big(uint8_t a) { return level(a, 0); }

void interpreter(uint8_t *block) {
    uint8_t x = block[0];
    uint64_t pc = 0;
    uint8_t acc = 0;
    for (;;) {
        uint8_t op = program[pc] & 63, arg = program[pc + 1];
        uint64_t next = pc + 2;
        switch (op) {
        case 0: block[1] = acc; return;
        case 1: acc += arg; pc = next; break;
        case 2: pc = (x >> arg) & 1 ? pc + 4 : next; break;
        case 3: acc ^= x; pc = next; break;
        /* Cases 4 to 63 are cold: each adds its opcode and then cold_len - 1 ones (cold_len is 2, 4 in the
         * doubled variant), then calls big. */
        default: acc = big((uint8_t)(acc + op + 1)); pc = next; break;
        }
    }
}
