/* calls.c: a call tree over linked data: a lookup in a small binary search tree, then a sum over the subtree
 * found, with one function called from several places. */
#include "bench.h"

struct node { unsigned char key, weight; const struct node *left, *right; };

static const struct node leaves[] = { { 1, 3, 0, 0 }, { 5, 7, 0, 0 }, { 9, 2, 0, 0 }, { 13, 11, 0, 0 } };
static const struct node inner[] = { { 3, 5, &leaves[0], &leaves[1] }, { 11, 1, &leaves[2], &leaves[3] } };
static const struct node top = { 7, 4, &inner[0], &inner[1] };

static __attribute__((noinline)) unsigned weight(const struct node *n) { return n ? n->weight : 0; }

static __attribute__((noinline)) unsigned pair(const struct node *n) {
    return n ? weight(n) + weight(n->left) + weight(n->right) : 0;
}

static __attribute__((noinline)) const struct node *find(unsigned key) {
    const struct node *n = &top;
    while (n && n->key != key) n = key < n->key ? n->left : n->right;
    return n;
}

static uint64_t calls(uint64_t x) {
    const struct node *n = find(x);
    return n ? pair(n) + pair(n->left) + pair(n->right) : 0;
}

BENCH(calls, 4, 8)
