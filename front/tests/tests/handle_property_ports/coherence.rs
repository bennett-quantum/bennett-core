use super::support::{Case, Check, case};

fn coherent(check: &mut Check<'_>, n: u64, values: &[&[u64]], signs: &[f64], retained: &[u64]) {
    let rows: Vec<_> =
        values.iter().zip(signs).zip(retained).map(|((&values, &sign), &old)| (values.to_vec(), sign, old)).collect();
    check.state = Some(((0, n), rows));
}

fn accumulator(name: &str, computation: &str, outputs: [u64; 2]) {
    let source = format!(
        r#"
struct image {{ uint8_t q; uint16_t w; }};
static void accumulate(void *p) {{
    struct image *s = p;
    unsigned q = s->q;
    {computation}
}}
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, prep), w = bq_alloc(16), fault = bq_fault_alloc();
    bq_reg z = bq_alloc(1);
    Z(z, 0);
    bq_free(z);
    struct image s = {{0}};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(w, struct image, w)}};
    APPLY(accumulate, fault, s, fields);
    uint64_t key = read_register(q);
    return finish(fault, key | (read_register(w) << 8));
}}
"#
    );
    let cases = [case(1, 0, u128::from(outputs[0]) << 8), case(2, 0, 1 | (u128::from(outputs[1]) << 8))];
    let mut check = Check::new(name, &source, &cases);
    coherent(&mut check, 0, &[&[0, outputs[0], 0], &[1, outputs[1], 0]], &[1.0; 2], &[0; 2]);
    check.run();
}

#[test]
fn fixed_offset_accumulator() {
    accumulator(
        "fixed-offset-accumulator",
        r#"
    s->w = 0x100u | q;
    #pragma clang loop unroll(disable)
    for (unsigned t = q; t; --t)
        s->w ^= ((unsigned char *)&s->w)[1];
"#,
        [256, 256],
    );
}

#[test]
fn variable_offset_accumulator() {
    accumulator(
        "variable-offset-accumulator",
        r#"
    s->w = 0x101u;
    if (q) {
        #pragma clang loop unroll(disable)
        for (unsigned t = q; t; --t)
            s->w ^= ((unsigned char *)&s->w)[t & 1u];
    }
"#,
        [257, 256],
    );
}

fn mixed(name: &str, op: &str, words: [u64; 4], retain: bool) {
    let (prepare_old, input) = if retain {
        ("bq_reg old = bq_alloc(8); CX(q, 1, old, 1); Z(old, 0);", "BQ_IN_ALL(old, struct image, old),")
    } else {
        ("", "")
    };
    let initial = if retain { "s->old" } else { "s->q & 2" };
    let release = if retain { "bq_free(old);" } else { "" };
    let source = format!(
        r#"
struct image {{ uint8_t q, old, x; }};
static void update(void *p) {{
    struct image *s = p;
    uint8_t x = {initial};
    if (s->q & 1) x {op} s->q;
    s->x = x;
}}
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(2, prep), x = bq_alloc(8), fault = bq_fault_alloc();
    {prepare_old}
    struct image s = {{0}};
    bq_field fields[] = {{
        BQ_IN_ALL(q, struct image, q), {input} BQ_OUT_ALL(x, struct image, x)
    }};
    APPLY(update, fault, s, fields);
    {release}
    uint64_t key = read_register(q);
    return finish(fault, key | (read_register(x) << 8));
}}
"#
    );
    let cases: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(q, &x)| {
            let mut c = case(q as u64 + 1, 0, q as u128 | (u128::from(x) << 8));
            if retain && q & 2 != 0 {
                c.release = (1, 8);
            }
            c
        })
        .collect();
    let mut check = Check::new(name, &source, &cases);
    let rows: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(q, &x)| (vec![q as u64, x, 0], 1.0, if retain { q as u64 & 2 } else { 0 }))
        .collect();
    check.state = Some(((0, 0), rows));
    check.release_weight = retain.then_some(0.5);
    check.run();
}

#[test]
fn mixed_assignment() {
    mixed("mixed-assignment", "=", [0, 1, 2, 3], false);
}
#[test]
fn mixed_addition() {
    mixed("mixed-addition", "+=", [0, 1, 2, 5], false);
}
#[test]
fn mixed_subtraction() {
    mixed("mixed-subtraction", "-=", [0, 255, 2, 255], false);
}
#[test]
fn mixed_assignment_releases_old_byte() {
    mixed("mixed-release", "=", [0, 1, 2, 3], true);
}

fn loop_check(name: &str, body: &str, n: u64, y: u64, gates: u64) {
    let source = format!(
        r#"
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, prep), y = bq_alloc(1);
    {body}
    uint64_t key = read_register(q);
    return key | (read_register(y) << 8);
}}
"#
    );
    let cases = [case(1, n, 0), case(2, n, 1 | (u128::from(y) << 8))];
    let mut check = Check::new(name, &source, &cases);
    coherent(&mut check, n, &[&[0, 0], &[1, y]], &[1.0; 2], &[0; 2]);
    check.controlled_x = Some(gates);
    check.run();
}

#[test]
fn loop_divisors() {
    // The original four divisor proofs, plus a zero divisor with its guard false.
    for (name, prepare, bound, test, n, gates) in [
        ("constant", "unsigned d = 3;", "n", "((i + 1u) / d) & 1u", 3, 1),
        ("tested", "unsigned d = prep != 1;", "n", "d && (((i + 1u) / d) & 1u)", 1, 1),
        ("ranged", "unsigned d = (n & 255u) + 1u;", "3", "((i + 17u) / d) & 1u", 2, 1),
        ("outer", "unsigned d = n;", "3", "d && (((i + 17u) / d) & 1u)", 3, 1),
        ("zero", "unsigned d = n;", "3", "d && (((i + 17u) / d) & 1u)", 0, 0),
    ] {
        loop_check(
            &format!("division-{name}"),
            &format!(
                r#"
    {prepare}
    #pragma clang loop unroll(disable)
    for (unsigned i = 0; i < {bound}; ++i)
        if ({test}) CX(q, 0, y, 0);
"#
            ),
            n,
            gates & 1,
            gates,
        );
    }
}

#[test]
fn ordinary_gate_loop_counts() {
    for (name, prefix, counter, n, gates) in [
        ("wrap", "", "uint64_t i = (prep == 1 ? 2 : 0); i != n; ++i", 3, 3),
        ("wide", "", "uint64_t i = 0; i < n; ++i", 1, 1),
        ("local", "volatile unsigned b = n; unsigned local = b;", "unsigned i = 0; i < local; ++i", 1, 1),
        ("equal", "", "unsigned i = 0; i < n; ++i", 1, 1),
        // Exercise all values of a byte counter four times, plus one pass to leave the target flipped.
        ("long", "", "uint64_t i = 0; i < n; ++i", 4 * (u64::from(u8::MAX) + 1) + 1, 4 * (u64::from(u8::MAX) + 1) + 1),
    ] {
        loop_check(
            &format!("ordinary-count-{name}"),
            &format!(
                r#"
    {prefix}
    #pragma clang loop unroll(disable)
    for ({counter}) CX(q, 0, y, 0);
"#
            ),
            n,
            1,
            gates,
        );
    }
}

#[test]
fn two_nested_passes_cancel() {
    loop_check(
        "nested",
        r#"
    #pragma clang loop unroll(disable)
    for (unsigned i = 0; i < 2; ++i) {
        #pragma clang loop unroll(disable)
        for (unsigned j = 0; j != 1; j += n) CX(q, 0, y, 0);
    }
"#,
        1,
        0,
        2,
    );
}

const ENDLESS: &str = "for (unsigned j = 0; j != 1; j += n) CX(q, 0, y, 0);";

#[test]
fn enabled_ordinary_guard_runs_the_gate_loop() {
    loop_check("enabled-folded-guard", &format!("if (n & 1) if (n) {{ {ENDLESS} }}"), 1, 1, 1);
}

#[test]
fn terminating_loop_with_runtime_stride() {
    loop_check("runtime-stride", ENDLESS, 1, 1, 1);
}

fn folded_guard(name: &str, body: &str) {
    let source = format!(
        r#"
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, prep), y = bq_alloc(1);
    if (n & 1) if (n) {{ {body} }}
    uint64_t key = read_register(q);
    return key | (read_register(y) << 8);
}}
"#
    );
    let cases = [case(1, 0, 0), case(2, 0, 1), case(1, 1, 0), case(2, 1, 257)];
    let mut check = Check::new(name, &source, &cases);
    // The original witness's outer step bound: the live path does one pass, the dead path
    // would do 2^32 passes or never terminate.
    check.run_budget = Some(3000);
    coherent(&mut check, 0, &[&[0, 0], &[1, 0]], &[1.0; 2], &[0; 2]);
    check.controlled_x = Some(0);
    check.run();
}

#[test]
fn zero_guard_skips_endless_loop() {
    folded_guard("zero-endless", ENDLESS);
}
#[test]
fn zero_guard_skips_wraparound_counted_loop() {
    folded_guard("zero-wraparound", "unsigned j = 0; do { CX(q, 0, y, 0); } while (++j != n);");
}

#[test]
fn disabled_gate_loop_does_not_read_held_predicate() {
    super::sealed::guarded_loop("disabled-predicate", super::sealed::Guard::HeldPredicate);
}

const ADDRESS: &str = r#"
static NOINLINE uintptr_t address(uint8_t q) {
    return q ? (uintptr_t)__builtin_return_address(0) : 0;
}
"#;

fn replay(name: &str, predicate: bool, seed: u64, retain: bool, xor_image: bool) {
    let width = if predicate { 1 } else { 64 };
    let expression = if predicate { "address(s->q) != 0" } else { "address(s->q)" };
    let phase = if predicate {
        "CZ(x, 0, y, 0);"
    } else {
        r#"
    // Derive the phase control from the whole address; the second call clears it.
    bq_reg nz = bq_alloc(1);
    bq_apply_1(nonzero, BUDGET, fault, bq_all(nz), bq_all(x), 0, 0);
    CZ(nz, 0, y, 0);
    bq_apply_1(nonzero, BUDGET, fault, bq_all(nz), bq_all(x), 0, 0);
    bq_free(nz);
"#
    };
    let operation = if retain {
        "Z(x, 63); bq_free(x);"
    } else {
        "if (!seeded) { PHASE } APPLY(compute, fault, s, fields); if (seeded) { X(x, 0); X(x, 1); X(x, 2); }"
    }
    .replace("PHASE", phase);
    let store = if xor_image { "^=" } else { "=" };
    let first = if retain { "0" } else { "read_register(x)" };
    let source = format!(
        r#"
{ADDRESS}
struct image {{ uint8_t q; uint64_t word; }};
static uint64_t nonzero(uint64_t x) {{ return x != 0; }}
static void compute(void *p) {{
    struct image *s = p;
    s->word {store} {expression};
}}
packet entry(unsigned prep, unsigned seeded) {{
    bq_reg q = prepare(1, prep), y = bq_alloc(1), fault = bq_fault_alloc(), x = bq_alloc({width});
    if (!{retain_num} && !seeded) X(y, 0);
    if (seeded) {{ X(x, 0); X(x, 1); X(x, 2); }}
    struct image s = {{0}};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(x, struct image, word)}};
    APPLY(compute, fault, s, fields);
    {operation}
    uint64_t key = read_register(q), temp = {first};
    return finish(fault, (seeded ? key << 8 : key | (read_register(y) << 8)) | ((packet)temp << 16));
}}
"#,
        retain_num = u8::from(retain)
    );
    let base = if retain || seed != 0 { 0 } else { 256 };
    let mut cases = [case(1, seed, base), case(2, seed, base + if seed == 0 { 1 } else { 256 })];
    if retain {
        cases[1].release = (1, 64);
    }
    let mut check = Check::new(name, &source, &cases);
    if retain {
        coherent(&mut check, seed, &[&[0, 0, 0], &[1, 0, 0]], &[1.0; 2], &[0, 1]);
        check.release_weight = Some(0.5);
    } else {
        let y = u64::from(seed == 0);
        let sign = if seed == 0 { -1.0 } else { 1.0 };
        coherent(&mut check, seed, &[&[0, y, 0, 0], &[1, y, 0, 0]], &[1.0, sign], &[0; 2]);
    }
    check.run();
}

#[test]
fn replay_address_predicate() {
    replay("replay-predicate", true, 0, false, false);
}
#[test]
fn replay_full_address() {
    replay("replay-word", false, 0, false, false);
}
#[test]
fn address_overwrite_traces_old_word() {
    replay("release-address", false, 0, true, false);
}
#[test]
fn replay_with_known_zero_start() {
    replay("replay-known-zero", false, 0, false, true);
}
#[test]
fn replay_with_known_nonzero_start() {
    replay("replay-known-seven", false, 7, false, false);
}

#[test]
fn both_applied_writes_are_undone() {
    super::sealed::writing_calls("both-applied-writes", None, &[(0, 3), (1, 19)]);
}

#[test]
fn ordinary_selected_call_keeps_its_write() {
    Check::new(
        "selected-call",
        r#"
static volatile unsigned recorded;
static NOINLINE uint64_t record(uint64_t x) { recorded = 7; return x + 1; }
packet entry(unsigned prep, unsigned n) {
    bq_reg q = prepare(1, 2), y = bq_alloc(8), fault = bq_fault_alloc();
    Z(y, 0);
    if (n) bq_apply_1(record, BUDGET, fault, bq_all(y), bq_all(q), 0, 0);
    else { unsigned y = record(2); return y + 16u * recorded; }
    X(q, 0);
    return finish(fault, read_register(y) + 16u * recorded);
}
"#,
        &[case(0, 0, 115), case(0, 1, 2)],
    )
    .run();
}

fn conditional_byte(name: &str, expression: &str, ordinary: &str, expected: [u128; 2]) {
    let source = format!(
        r#"
static volatile uint8_t held;
static uint64_t store(uint64_t q) {{
    held = {expression};
    return held;
}}
packet entry(unsigned prep, unsigned n) {{
    if (!n) {{ {ordinary} return held; }}
    bq_reg q = prepare(1, 2), x = bq_alloc(8), fault = bq_fault_alloc();
    bq_apply_1(store, BUDGET, fault, bq_all(x), bq_all(q), 0, 0);
    X(q, 0);
    return finish(fault, read_register(x) + ((packet)held << 8));
}}
"#
    );
    Check::new(name, &source, &[case(0, 0, expected[0]), case(0, 1, expected[1])]).run();
}

#[test]
fn ordinary_constant_store() {
    conditional_byte("ordinary-constant", "q", "held = 2;", [2, 1]);
}
#[test]
fn skipped_register_store() {
    conditional_byte("skip-store", "q + 1", "", [0, 2]);
}

#[test]
fn predicated_update_reads_private_byte() {
    Check::new(
        "predicated-update",
        r#"
static volatile uint64_t cell = 5;
struct image { unsigned n; uint8_t q; uint64_t value; };
static void update(void *p) {
    struct image *s = p;
    if (s->q) {
        #pragma clang loop unroll(disable)
        for (unsigned j = 0; j < s->n; ++j) cell ^= j + s->q;
        cell -= 3;
    }
    if (!s->q) cell = 9;
    s->value = cell;
}
packet entry(unsigned prep, unsigned n) {
    bq_reg q = prepare(1, prep), r = bq_alloc(64), fault = bq_fault_alloc();
    struct image s = {.n = n};
    bq_field fields[] = {BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(r, struct image, value)};
    APPLY(update, fault, s, fields);
    uint64_t key = read_register(q);
    return finish(fault, ((packet)key << 64) | read_register(r) | ((packet)(cell != 5) << 65));
}
"#,
        &[case(2, 0, 2 | 1 << 64), case(2, 1, 1 | 1 << 64), case(1, 1, 9)],
    )
    .run();
}

#[test]
fn unwritten_local_copies_as_ordinary_byte() {
    Check::new(
        "unwritten-local",
        r#"
static volatile uint8_t dest = 3;
static NOINLINE void init(uint8_t *p, unsigned n) { *p = n + 13; }
struct image { uint8_t *a; uint8_t q, result; };
static void update(void *p) {
    struct image *s = p;
    if (s->q) *s->a = s->q + 3;
    s->result = *s->a;
}
static NOINLINE unsigned work(unsigned n) {
    uint8_t a;
    init(&a, n);
    if (!n) { dest = a; return 0; }
    bq_reg q = prepare(1, 2), result = bq_alloc(8), fault = bq_fault_alloc();
    struct image s = {.a = &a};
    bq_field fields[] = {BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(result, struct image, result)};
    APPLY(update, fault, s, fields);
    return finish(fault, (read_register(result) != 4) || a != n + 13);
}
packet entry(unsigned prep, unsigned n) {
    unsigned failed = work(n);
    return dest + ((packet)failed << 8);
}
"#,
        &[case(0, 0, 13), case(0, 1, 3)],
    )
    .run();
}

#[test]
fn guarded_write_and_later_copy() {
    Check::new(
        "guarded-copy",
        r#"
static volatile uint8_t held = 13, dest = 3, side;
struct image { unsigned n; uint8_t q, copy; };
static void work(void *p) {
    struct image *s = p;
    if (s->q) { side = s->q; if (s->n) held = s->q + 3; }
    s->copy = held;
}
static uint64_t replace(uint64_t r) { return r + 2; }
packet entry(unsigned prep, unsigned n) {
    bq_reg q = prepare(1, 2), old = bq_alloc(8), fault = bq_fault_alloc();
    struct image s = {.n = n};
    bq_field fields[] = {BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(old, struct image, copy)};
    APPLY(work, fault, s, fields);
    if (!n) dest = held;
    // Keep the old byte across the calculation of the replacement and release it.
    bq_reg r = prepare(1, 2), next = bq_alloc(8);
    bq_apply_1(replace, BUDGET, fault, bq_all(next), bq_all(r), 0, 0);
    bq_free(old);
    return finish(fault, dest | (packet)(side != 0 || held != 13 || read_register(next) != 3) << 8);
}
"#,
        &[Case { release: (1, 8), ..case(0, 0, 13) }, Case { release: (1, 8), ..case(0, 1, 3) }],
    )
    .run();
}

fn replacement(name: &str, after_measurement: bool) {
    let read = if after_measurement { "read_register(old)" } else { "0" };
    let choose = if after_measurement { "n ? add_three : add_six" } else { "add_six" };
    let cleanup = if after_measurement {
        ""
    } else {
        "bq_apply_1(add_six, BUDGET, fault, bq_all(old), bq_all(q), 0, 0); bq_free(old);"
    };
    let result = if after_measurement { "first | (packet)(last != 3) << 8" } else { "last" };
    let source = format!(
        r#"
static uint64_t add_six(uint64_t q) {{ return q + 6; }}
static uint64_t add_three(uint64_t q) {{ return q + 3; }}
static uint64_t add_two(uint64_t q) {{ return q + 2; }}
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, 2), old = bq_alloc(8), next = bq_alloc(8), fault = bq_fault_alloc();
    bq_apply_1({choose}, BUDGET, fault, bq_all(old), bq_all(q), 0, 0);
    uint64_t first = {read};
    bq_apply_1(add_two, BUDGET, fault, bq_all(next), bq_all(q), 0, 0);
    {cleanup}
    uint64_t last = read_register(next);
    return finish(fault, {result});
}}
"#
    );
    let values = if after_measurement { [7, 4] } else { [3, 3] };
    Check::new(name, &source, &[case(0, 0, values[0]), case(0, 1, values[1])]).run();
}

#[test]
fn earlier_result_is_read_before_later_write() {
    replacement("read-before-replacement", true);
}
#[test]
fn replacement_keeps_earlier_result_out_of_memory() {
    replacement("replace-old-register", false);
}

fn guarded_cell(name: &str, writer: &str) {
    let source = format!(
        r#"
struct image {{ unsigned count; uint8_t bit, cell[2], value; }};
{writer}
static NOINLINE unsigned read_if_nonzero(unsigned count, const uint8_t *cell) {{
    if (count) return count * *(const volatile uint8_t *)cell;
    return 0;
}}
static void apply_write(void *p) {{
    struct image *s = p;
    write(s->cell, &s->bit);
    s->value = read_if_nonzero(s->count, s->cell) + s->cell[0];
}}
packet entry(unsigned prep, unsigned n) {{
    uint8_t cell[2] = {{0, 1}};
    if (!n) return read_if_nonzero(1 - n, cell);
    bq_reg q = prepare(1, 2), out = bq_alloc(8), fault = bq_fault_alloc();
    struct image s = {{ .count = 1 - n, .cell = {{0, 1}} }};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, bit), BQ_OUT_ALL(out, struct image, value)}};
    APPLY(apply_write, fault, s, fields);
    return finish(fault, read_register(out));
}}
"#
    );
    Check::new(name, &source, &[case(0, 0, 0), case(0, 1, 1)]).run();
}
#[test]
fn restrict_writer_respects_read_guard() {
    guarded_cell(
        "restrict-writer",
        "static NOINLINE void write(uint8_t *restrict dst, const uint8_t *src) { dst[0] = *src; }",
    );
}
#[test]
fn copied_byte_respects_read_guard() {
    guarded_cell(
        "copied-byte",
        "static NOINLINE void write(uint8_t *dst, const uint8_t *src) { __builtin_memcpy(dst, src, 1); }",
    );
}

fn two_consumers(name: &str, helper: &str, offset: bool, nonzero: bool, superposed: bool) {
    let source = format!(
        r#"
{helper}
struct image {{ uint8_t q; uint64_t result; }};
static void compute(void *p) {{
    struct image *s = p;
    s->result = address(s->q);
}}
struct use {{ uint64_t saved, offset, result; }};
static void consume(void *p) {{
    struct use *s = p;
    s->result = s->saved + s->offset;
}}
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, prep), a = bq_alloc(64), b = bq_alloc(64), fault = bq_fault_alloc(), z = bq_alloc(1);
    struct image s = {{0}};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(a, struct image, result)}};
    APPLY(compute, fault, s, fields);
    Z(z, 0);
    struct use use = {{.offset = {n}}};
    bq_field uses[] = {{BQ_IN_ALL(a, struct use, saved), BQ_OUT_ALL(b, struct use, result)}};
    APPLY(consume, fault, use, uses);
    uint64_t bit = read_register(q), x = read_register(a), y = read_register(b);
    return finish(fault, ((x + use.offset) ^ y) | ((packet)({nonzero} && bit && !x) << 64));
}}
"#,
        n = if offset { "n" } else { "0" },
        nonzero = u8::from(nonzero)
    );
    let cases = [case(1, 1, 0), case(2, 1, 0), case(0, 1, 0)];
    let mut check = Check::new(name, &source, if superposed { &cases } else { &cases[..2] });
    // The original bound distinguishes a short caller from an accidentally repeated or hanging call.
    check.run_budget = Some(3000);
    check.run();
}

#[test]
fn one_address_feeds_two_consumers() {
    two_consumers("address-two-consumers", ADDRESS, false, true, false);
}

#[test]
fn one_address_feeds_two_consumers_in_each_shape() {
    two_consumers("return-address-consumers", ADDRESS, false, true, true);
    two_consumers(
        "frame-address-consumers",
        r#"
static NOINLINE uintptr_t address(uint8_t q) { return q ? (uintptr_t)__builtin_frame_address(0) : 0; }
"#,
        true,
        true,
        true,
    );
    two_consumers(
        "pointer-byte-consumers",
        r#"
static NOINLINE unsigned part(const void *p, unsigned i) { return ((const unsigned char *)p)[i]; }
static NOINLINE uintptr_t address(uint8_t q) {
    int local;
    void *p = &local;
    return q ? part(&p, q - 1) : 0;
}
"#,
        true,
        false,
        true,
    );
}

#[test]
fn shared_arithmetic_has_both_outputs() {
    let source = r#"
struct image { unsigned n; uint8_t q; uint32_t x, y; };
static void arithmetic(void *p) {
    struct image *s = p;
    if (s->q) {
        uint32_t t = s->q * 17u + 3u;
        s->x = t;
        s->y = t * s->n;
    }
}
packet entry(unsigned prep, unsigned n) {
    bq_reg q = prepare(1, prep), x = bq_alloc(32), y = bq_alloc(32), fault = bq_fault_alloc();
    struct image s = {.n = n};
    bq_field fields[] = {
        BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(x, struct image, x), BQ_OUT_ALL(y, struct image, y)
    };
    APPLY(arithmetic, fault, s, fields);
    uint64_t key = read_register(q);
    return finish(fault, read_register(x) | ((packet)read_register(y) << 32) | ((packet)key << 64));
}
"#;
    let cases = [case(1, 1, 0), case(2, 1, 20 | (20 << 32) | (1 << 64))];
    let mut check = Check::new("shared-arithmetic", source, &cases);
    coherent(&mut check, 1, &[&[0, 0, 0, 0], &[1, 20, 20, 0]], &[1.0; 2], &[0; 2]);
    check.run();
}

#[test]
fn ordinary_value_survives_stack_reservation() {
    Check::new(
        "ordinary-across-stack-reservation",
        r#"
static NOINLINE uint32_t pure(uint32_t a) { return a * 3u + 1u; }
struct image { uint64_t ordinary; uint8_t q; uint64_t value; };
static void sum(void *p) {
    struct image *s = p;
    s->value = s->ordinary + s->q;
}
packet entry(unsigned prep, unsigned n) {
    bq_reg q = prepare(1, prep), x = bq_alloc(64), fault = bq_fault_alloc();
    struct image s = {.ordinary = pure(n + 5u)};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(x, struct image, value)}};
    APPLY(sum, fault, s, fields);
    if (n) {
        volatile char buffer[n + 1];
        buffer[n] = 1;
        if (buffer[n] != 1) return 1;
    }
    APPLY(sum, fault, s, fields);
    uint64_t value = read_register(x), key = read_register(q);
    return finish(fault, value | ((packet)key << 8));
}
"#,
        &[case(1, 1, 0), case(2, 1, 256)],
    )
    .run();
}

fn caller_local(name: &str, repeated: bool, values: [u128; 2]) {
    let consumers = if repeated {
        r#"
    bq_apply_1(identity, BUDGET, fault, bq_all(first), bq_all(saved), 0, 0);
    replace_local(local);
    bq_apply_1(identity, BUDGET, fault, bq_all(second), bq_all(saved), 0, 0);
"#
    } else {
        r#"
    replace_local(local);
    bq_apply_1(plus_increment, BUDGET, fault, bq_all(first), bq_all(saved), 0, 0);
    bq_apply_1(successor, BUDGET, fault, bq_all(second), bq_all(first), 0, 0);
"#
    };
    let source = format!(
        r#"
static volatile unsigned increment = 2;
static uint64_t identity(uint64_t x) {{ return x; }}
static uint64_t plus_increment(uint64_t x) {{ return x + increment; }}
static uint64_t successor(uint64_t x) {{ return x + 1; }}
static NOINLINE uint8_t read_local(uint8_t bit, volatile unsigned *local) {{ return bit + *local; }}
static NOINLINE void replace_local(volatile unsigned *local) {{ *local = 7; }}
struct image {{ volatile unsigned *local; uint8_t q, saved; }};
static void read_before_write(void *p) {{
    struct image *s = p;
    s->saved = read_local(s->q, s->local);
}}
static NOINLINE packet inner(unsigned input, volatile unsigned *local) {{
    bq_reg q = prepare(1, input + 1), saved = bq_alloc(8), fault = bq_fault_alloc();
    bq_reg first = bq_alloc(8), second = bq_alloc(8);
    struct image s = {{.local = local}};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(saved, struct image, saved)}};
    APPLY(read_before_write, fault, s, fields);
    {consumers}
    uint64_t a = read_register(first), b = read_register(second);
    return finish(fault, a + 256 * b + 65536 * read_register(q));
}}
packet entry(unsigned prep, unsigned n) {{
    volatile unsigned local = 3;
    packet value = inner(n, &local);
    return value | (packet)(local != 7) << 24;
}}
"#
    );
    Check::new(name, &source, &[case(0, 0, values[0]), case(0, 1, values[1])]).run();
}

#[test]
fn first_call_reads_caller_before_later_write() {
    caller_local("caller-local-read", false, [1541, 67334]);
}
#[test]
fn two_consumers_read_saved_caller_local() {
    caller_local("caller-local-two-reads", true, [771, 66564]);
}
