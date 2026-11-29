/* query_witness.h: the witness's "statement" (query_witness.c), its operations reached through a table of
 * function pointers in ordinary memory. */
#ifndef QUERY_WITNESS_H_INCLUDED
#define QUERY_WITNESS_H_INCLUDED
#include <stdint.h>

struct table;
struct statement;
struct operations {
    void (*bind)(struct statement *, int);
    int (*step)(struct statement *);
    int (*column)(const struct statement *);
    void (*reset)(struct statement *);
};
struct statement { const struct operations *ops; const struct table *table; int bound, current, answer; };

struct statement *prepare(void);
const char *row_name(const struct statement *s, uint64_t id);
#endif
