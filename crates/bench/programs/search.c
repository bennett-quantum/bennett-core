/* search.c: the position of a word in a text, byte by byte. The input chooses the word and where to start. */
#include "bench.h"

static const char text[] = "the cat sat on the mat with the hat";
static const char *const words[] = { "the", "mat", "hat", "at " };

static uint64_t search(uint64_t x) {
    const char *word = words[x & 3];
    for (const char *start = text + (x >> 2) * 2; *start; start++) {
        const char *s = start, *w = word;
        while (*w && *s == *w) s++, w++;
        if (!*w) return start - text;
    }
    return 63;
}

BENCH(search, 6, 6)
