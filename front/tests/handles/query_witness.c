/* query_witness.c: the shape of Grover over SQLite (examples/handles/grover_sqlite.c) without SQLite, small enough
 * for the default test run (front/tests/tests/handles_sqlite.rs). A table of 16 rows on the heap, a prepared
 * "statement" whose operations are reached through a table of function pointers in ordinary memory, a block that
 * holds only the statement's address, the row ID and the result, a checksum loop clang -O2 vectorises into a vector
 * reduction, and a floating-point comparison through the lowered floating-point helpers. Exactly one row (ID 11)
 * matches. Built as a second unit beside the program unit, as the amalgamation is. */
#include "query_witness.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define ROWS 16

struct row { int charge_thirds; double mass_mev; char name[24]; uint32_t length, sum; };
struct table { struct row *rows; uint32_t count; };

/* As SQLite's journal checksum: v -= p[i] over the row's name, of a length known at run time. */
static uint32_t checksum(const unsigned char *p, uint32_t n, uint32_t v) {
    for (uint32_t i = 0; i < n; ++i) v -= p[i];
    return v;
}

static void bind(struct statement *s, int id) { s->bound = id; }
static int step(struct statement *s) {
    if (s->bound < 0 || (uint32_t)s->bound >= s->table->count) return 0;
    const struct row *r = &s->table->rows[s->bound];
    uint32_t sum = checksum((const unsigned char *)r->name, r->length, 0x5a5a5a5au);
    s->current = s->bound;
    s->answer = sum == r->sum && r->charge_thirds == 0 && r->mass_mev > 100000.0;
    return 1;
}
static int column(const struct statement *s) { return s->answer; }
static void reset(struct statement *s) { s->current = -1; s->answer = 0; }

static const struct operations operations = { bind, step, column, reset };

static const struct { int charge_thirds; double mass_mev; const char *name; } data[ROWS] = {
    {-3, 0.511, "electron"}, {-3, 105.7, "muon"}, {-3, 1776.9, "tau"}, {0, 0, "electron neutrino"},
    {0, 0, "muon neutrino"}, {2, 2.2, "up quark"}, {-1, 4.7, "down quark"}, {2, 1270, "charm quark"},
    {-1, 93, "strange quark"}, {2, 172690, "top quark"}, {-1, 4180, "bottom quark"}, {0, 125250, "Higgs boson"},
    {0, 0, "gluon"}, {3, 80377, "W boson"}, {0, 91188, "Z boson"}, {0, 0, "photon"},
};

struct statement *prepare(void) {
    struct table *t = malloc(sizeof *t);
    t->rows = calloc(ROWS, sizeof *t->rows);
    t->count = ROWS;
    for (int i = 0; i < ROWS; i++) {
        t->rows[i].charge_thirds = data[i].charge_thirds;
        t->rows[i].mass_mev = data[i].mass_mev;
        strncpy(t->rows[i].name, data[i].name, sizeof t->rows[i].name - 1);
        t->rows[i].length = (uint32_t)strlen(t->rows[i].name);
        t->rows[i].sum = checksum((const unsigned char *)t->rows[i].name, t->rows[i].length, 0x5a5a5a5au);
    }
    struct statement *s = malloc(sizeof *s);
    *s = (struct statement){ &operations, t, -1, -1, 0 };
    return s;
}

const char *row_name(const struct statement *s, uint64_t id) { return s->table->rows[id].name; }
