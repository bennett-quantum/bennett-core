use super::support::{Case, Check, LEVELS, case, lower};
use bennett_exec::Outcome;
use bennett_front_tests::run;
use bennett_ir::Fault;

#[derive(Clone, Copy)]
pub(super) enum Guard {
    BeforeLoop,
    ControlsLoop,
    AfterLoop,
    OneGate,
    HeldPredicate,
    Copy,
}

const HELD_SHIM: &str = r#"
// Replaced with device instructions by the test harness to prepare and read a byte holding qubits.
NOINLINE __attribute__((optnone)) void seed_held(volatile uint8_t *p) { *p = 1; }
NOINLINE __attribute__((optnone)) uint8_t read_held(volatile uint8_t *p) { return *p; }
"#;

fn with_held_byte(mut text: String) -> String {
    for (name, body) in [
        ("seed_held", "func @seed_held(i64 %p) {\nentry:\n    x [%p:0]\n    ret\n}"),
        ("read_held", "func @read_held(i64 %p) -> i8 {\nentry:\n    %v = measure i8 [%p]\n    ret %v\n}"),
    ] {
        let start = text.find(&format!("func @{name}(")).unwrap_or_else(|| panic!("missing {name}"));
        let end = start + text[start..].find("\n}").expect("function end") + "\n}".len();
        text.replace_range(start..end, body);
    }
    text
}

pub(super) fn guarded_loop(name: &str, variant: Guard) {
    let decision = r#"
    struct image s = {.held = &held};
    bq_field fields[] = {BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(pred, struct image, pred)};
    APPLY(decide, fault, s, fields);
"#;
    let toggle = "#pragma clang loop unroll(disable)\n    for (unsigned i = 0; i < n; ++i) CX(q, 0, y, 0);";
    let loop_body = match variant {
        Guard::BeforeLoop => format!(
            r#"
    {decision}
    CZ(pred, 0, z, 0);
    #pragma clang loop unroll(disable)
    for (unsigned i = 0; i < 4; ++i) CX(pred, 0, y, 0);
"#
        ),
        Guard::ControlsLoop | Guard::HeldPredicate => format!(
            r#"
    {decision}
    #pragma clang loop unroll(disable)
    for (unsigned i = 0; i < n; ++i) CX(pred, 0, y, 0);
"#
        ),
        Guard::AfterLoop => format!("    {toggle}\n{decision}\n    CX(pred, 0, z, 0);"),
        Guard::OneGate | Guard::Copy => format!("{decision}\n    CX(pred, 0, z, 0);"),
    };
    let copy = if matches!(variant, Guard::Copy) {
        r#"
    uint8_t copied;
    COPY(&copied, &s->q, 1);
    if (copied) s->pred = *s->held != 0;
"#
    } else {
        "if (s->q) s->pred = *s->held != 0;"
    };
    let held_initial = u8::from(matches!(variant, Guard::HeldPredicate));
    let prepare = if matches!(variant, Guard::HeldPredicate) {
        "prep == 0 ? 0 : (prep == 2 || prep == 4 ? 2 : 1)"
    } else {
        "prep == 2 || prep == 4 || prep == 5 ? 2 : 1"
    };
    let clear_predicate = if matches!(variant, Guard::HeldPredicate) {
        "if (!prep) { APPLY(decide, fault, s, fields); bq_free(pred); }"
    } else {
        ""
    };
    let source = format!(
        r#"
{HELD_SHIM}
struct image {{ volatile uint8_t *held; uint8_t q, pred; }};
static void decide(void *p) {{
    struct image *s = p;
    {copy}
}}
packet entry(unsigned prep, unsigned n) {{
    volatile uint8_t held = prep == 1 || prep == 4 ? 0 : {held_initial};
    if (prep == 1 || prep == 4) seed_held(&held);
    bq_reg q = prepare(1, {prepare});
    bq_reg y = bq_alloc(1), z = bq_alloc(1), pred = bq_alloc(1), fault = bq_fault_alloc();
    if (prep == 5) held = 1;
    {loop_body}
    {clear_predicate}
    unsigned code = read_register(fault);
    if (code) return (packet)code << 64;
    bq_free(fault);
    uint64_t key = read_register(q), out = read_register(y), seen = read_held(&held);
    return key | (out << 8) | (seen << 16) | (read_register(z) << 32);
}}
"#
    );
    let on_q = u128::from(matches!(variant, Guard::AfterLoop | Guard::HeldPredicate));
    let off_q = u128::from(matches!(variant, Guard::AfterLoop));
    let on_z = u128::from(matches!(variant, Guard::AfterLoop | Guard::OneGate | Guard::Copy));
    let positive = u128::from(!matches!(variant, Guard::BeforeLoop | Guard::OneGate | Guard::Copy));
    // Code 17 is qubit_memory_access in the device language. With q one and a held byte the same
    // explicit apply must fault, proving that the skipped load really would fault.
    let access_fault = u128::from(Fault::QubitMemoryAccess.code());
    let cases = [
        case(1, 1, 1 << 16),
        case(2, 1, 1 | (on_q << 8) | (u128::from(held_initial) << 16)),
        case(3, 1, u128::from(held_initial) << 16),
        Case { faults: 1, ..case(4, 1, access_fault << 64) },
        case(5, 1, 1 | ((off_q | positive) << 8) | (1 << 16) | (on_z << 32)),
    ];
    // In the old one-bit fixture the held byte begins one on the enabled path, but is also
    // one when filled on the disabled path. Its native packets are the first two cases.
    let run = |name: &str, source: &str| {
        let mut check = Check::new(
            name,
            source,
            if matches!(variant, Guard::HeldPredicate) {
                // prep=3 and prep=5 are extra variants of the same inputs here.
                &cases[..4]
            } else {
                &cases
            },
        );
        check.transform = Some(with_held_byte);
        if matches!(variant, Guard::HeldPredicate) {
            check.state = Some(((0, 1), vec![(vec![0, 0, 0, 0], 1.0, 0), (vec![1, 1, 0, 0], 1.0, 0)]));
            check.controlled_x = Some(1);
        }
        check.run();
    };
    if matches!(variant, Guard::Copy) {
        for (suffix, builtin) in [("memcpy", "__builtin_memcpy"), ("memmove", "__builtin_memmove")] {
            run(&format!("{name}-{suffix}"), &source.replace("COPY", builtin));
        }
    } else {
        run(name, &source);
    }
}

#[test]
fn guarded_read_before_controlled_loop() {
    guarded_loop("guarded-before-loop", Guard::BeforeLoop);
}
#[test]
fn guarded_read_controls_loop() {
    guarded_loop("guard-controls-loop", Guard::ControlsLoop);
}
#[test]
fn guarded_read_after_controlled_loop() {
    guarded_loop("guarded-after-loop", Guard::AfterLoop);
}
#[test]
fn guarded_read_controls_one_gate() {
    guarded_loop("guarded-one-gate", Guard::OneGate);
}
#[test]
fn byte_copy_keeps_qubit_guard() {
    guarded_loop("copied-byte-control", Guard::Copy);
}

fn product(name: &str, writer: &str, written: bool, old_n: u64) {
    let source = format!(
        r#"
{HELD_SHIM}
{writer}
struct image {{ unsigned n; volatile uint8_t *held; uint8_t input, result; }};
static NOINLINE unsigned masked(unsigned n, volatile uint8_t *held) {{
    if (n) return n * *held;
    return 0;
}}
static void work(void *p) {{
    struct image *s = p;
    uint8_t cell[2] = {{0, 1}};
    fill(cell, &s->input);
    s->result = masked(s->n, s->held) + cell[0];
}}
packet entry(unsigned prep, unsigned n) {{
    volatile uint8_t held = 0;
    if (prep == 2) held = 1;
    else seed_held(&held);
    bq_reg bit = prepare(1, 2), out = bq_alloc(8), fault = bq_fault_alloc();
    struct image s = {{.n = n - {old_n}, .held = &held}};
    bq_field fields[] = {{BQ_IN_ALL(bit, struct image, input), BQ_OUT_ALL(out, struct image, result)}};
    APPLY(work, fault, s, fields);
    unsigned code = read_register(fault);
    if (code) return (packet)code << 64;
    bq_free(fault);
    return read_register(out) + {add_held};
}}
"#,
        add_held = if written { "0" } else { "read_held(&held)" }
    );
    let cases = [
        case(1, old_n, 1),
        case(2, old_n + 1, if written { 2 } else { 1 }),
        Case { faults: 1, ..case(1, old_n + 1, u128::from(Fault::QubitMemoryAccess.code()) << 64) },
    ];
    let mut check = Check::new(name, &source, &cases);
    check.transform = Some(with_held_byte);
    check.run();
}

#[test]
fn ordinary_guard_skips_product_with_held_byte() {
    product("ordinary-product-guard", "static void fill(uint8_t *p, const uint8_t *q) {}", false, 0);
}
#[test]
fn restricted_writer_keeps_product_guard() {
    product(
        "restrict-product-guard",
        "static NOINLINE void fill(uint8_t *restrict dst, const uint8_t *q) { dst[0] = *q; }",
        true,
        1,
    );
}
#[test]
fn byte_copy_keeps_product_guard() {
    for (name, builtin) in [("memcpy", "__builtin_memcpy"), ("memmove", "__builtin_memmove")] {
        let writer = format!("static NOINLINE void fill(uint8_t *p, const uint8_t *q) {{ {builtin}(p, q, 1); }}");
        product(&format!("{name}-product-guard"), &writer, true, 1);
    }
}
const ID: &str = "static NOINLINE const uint8_t *id(const uint8_t *p) { return p; }";
#[test]
fn returned_pointer_store_keeps_product_guard() {
    product(
        "returned-pointer-store",
        &format!("{ID} static NOINLINE void fill(uint8_t *p, const uint8_t *q) {{ *p = *id(q); }}"),
        true,
        1,
    );
}
#[test]
fn returned_pointer_copy_keeps_product_guard() {
    product(
        "returned-pointer-copy",
        &format!("{ID} static NOINLINE void fill(uint8_t *p, const uint8_t *q) {{ __builtin_memcpy(p, id(q), 1); }}"),
        true,
        1,
    );
}

pub(super) fn writing_calls(name: &str, extra: Option<(&str, &str)>, outcomes: &[(u64, u128)]) {
    let (decls, choice) = extra.unwrap_or(("", "s->q"));
    let source = format!(
        r#"
static volatile unsigned a, b;
static NOINLINE unsigned first(unsigned x) {{ a = 1; return x; }}
static NOINLINE unsigned second(unsigned x) {{ b = 1; return x + 1; }}
struct image {{ unsigned n; uint8_t q, y; }};
{decls}
static void call_first(void *p) {{
    struct image *s = p;
    s->y = first({choice});
}}
static void call_second(void *p) {{
    struct image *s = p;
    s->y = second(s->q);
}}
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, 2), y = bq_alloc(8), fault = bq_fault_alloc();
    Z(y, 0);
    struct image s = {{.n = n}};
    bq_field fields[] = {{BQ_IN_ALL(q, struct image, q), BQ_OUT_ALL(y, struct image, y)}};
    APPLY(call_first, fault, s, fields);
    if (a || b) return 256;
    APPLY(call_second, fault, s, fields);
    if (a || b) return 512;
    return finish(fault, read_register(y) + 16u * (n != 0 && a == b));
}}
"#
    );
    let cases: Vec<_> = outcomes.iter().map(|&(n, want)| case(1, n, want)).collect();
    Check::new(name, &source, &cases).run();
}

#[test]
fn writing_callee_stays_applied() {
    writing_calls("writing-callee-applied", None, &[(1, 19)]);
}

fn equal_choice(name: &str, declarations: &str, setup: &str, choice: &str, expected: u128) {
    let helper = format!(
        r#"
{declarations}
static unsigned select_value(unsigned q, unsigned n) {{
    {setup}
    return {choice};
}}
"#
    );
    writing_calls(name, Some((&helper, "select_value(s->q, s->n)")), &[(1, expected)]);
}

#[test]
fn equal_structure_copies() {
    equal_choice(
        "equal-struct-copies",
        "",
        "struct S { unsigned x, z; } s = {n, 1}, t; if (q) t = s; else t = s;",
        "t.x + t.z",
        16,
    );
}
#[test]
fn read_through_equal_pointers() {
    equal_choice("equal-pointer-read", "", "uint8_t cell = 5, *p; if (q) p = &cell; else p = &cell;", "(*p) & 0u", 18);
}
#[test]
fn compare_equal_pointers() {
    equal_choice(
        "equal-pointer-compare",
        "",
        "uint8_t cell = 0, *p; if (q) p = &cell; else p = &cell;",
        "p == &cell",
        19,
    );
}
#[test]
fn equal_stores_through_pointer() {
    equal_choice("equal-pointer-store", "", "unsigned t, *p = &t; if (q) *p = n; else *p = n;", "t", 19);
}
#[test]
fn equal_stores_through_structure_pointer() {
    equal_choice(
        "equal-struct-member-store",
        "",
        "struct S { unsigned x; } t, *p = &t; if (q) p->x = n; else p->x = n;",
        "t.x",
        19,
    );
}
#[test]
fn equal_stores_by_helper() {
    equal_choice(
        "equal-helper-store",
        "static NOINLINE void setu(unsigned *p, unsigned v) { *p = v; }",
        "unsigned t; if (q) setu(&t, n); else setu(&t, n);",
        "t",
        19,
    );
}
#[test]
fn equal_global_stores_by_helper() {
    equal_choice(
        "equal-global-helper-store",
        "static volatile unsigned gt; static NOINLINE void setw(unsigned v) { gt = v; }",
        "if (q) setw(n); else setw(n);",
        "gt",
        19,
    );
}

const VECTOR_IR: &str = r#"
target datalayout = "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-f80:128-n8:16:32:64-S128"
target triple = "x86_64-pc-linux-gnu"
@buf = global [8 x i8] c"\01\02\03\04\05\06\07\08", align 16
declare i64 @bq_alloc(i64)
declare void @bq_free(i64)
define i32 @entry() {
  %r = call i64 @bq_alloc(i64 1)
  call void @bq_free(i64 %r)
  VECTOR
}
"#;

fn vector(name: &str, code: &str, expected: u128) {
    // At -O0 the split runs on these exact vector operations. The clang -O2 pass is free to
    // scalarise them, and its output must give the same result.
    for (level, flags) in LEVELS {
        let text =
            lower(&format!("property-vector-{name}-{level}"), &VECTOR_IR.replace("VECTOR", code), flags, "ll", "");
        let module = bennett_ir::load(&text).expect("valid program");
        assert_eq!(run(&module, "entry", &[], 0), Outcome::Returned(Some(expected)), "{level}");
    }
}

#[test]
fn packed_vector_load_uses_three_byte_elements() {
    vector(
        "load",
        r#"
  %v = load <2 x i24>, ptr @buf, align 1
  %e = extractelement <2 x i24> %v, i32 1
  %out = zext i24 %e to i32
  ret i32 %out
"#,
        0x06_05_04,
    );
}
#[test]
fn packed_vector_store_uses_three_byte_elements() {
    vector(
        "store",
        r#"
  store <2 x i24> <i24 657164, i24 855567>, ptr @buf, align 1
  %p = getelementptr inbounds i8, ptr @buf, i64 3
  %v = load i24, ptr %p, align 1
  %out = zext i24 %v to i32
  ret i32 %out
"#,
        855_567,
    );
}

#[test]
fn unknown_pointer_does_not_change_private_global() {
    Check::new(
        "private-global-variadic",
        r#"
static volatile unsigned ordinary;
static NOINLINE void fill(unsigned char *restrict dst) { *dst = 1; }
static NOINLINE unsigned first(unsigned x, ...) { return x + 2; }
packet entry(unsigned prep, unsigned n) {
    unsigned char held[1];
    ordinary = n;
    fill(held);
    bq_reg q = prepare(1, 2);
    unsigned v = first(3, ordinary);
    return v | (packet)(ordinary != n || held[0] != read_register(q)) << 8;
}
"#,
        &[case(1, 1, 5)],
    )
    .run();
}

fn symbol(name: &str, declarations: &str, body: &str, expected: u128) {
    let source = format!(
        r#"
{declarations}
packet entry(unsigned prep, unsigned n) {{
    bq_reg q = prepare(1, 2);
    {body}
    return t * 256u + read_register(q);
}}
"#
    );
    Check::new(name, &source, &[case(1, 1, expected)]).run();
}

const KEEPING_NAME: &str = r#"
static NOINLINE unsigned plus1(unsigned x) __asm__("bennett.keep.9");
static NOINLINE unsigned plus1(unsigned x) { return x + 1; }
"#;
#[test]
fn user_function_with_keeping_prefix_runs_directly() {
    symbol("user-keep-symbol", KEEPING_NAME, "unsigned t = plus1(n);", 513);
}
#[test]
fn user_function_with_keeping_prefix_runs_indirectly() {
    symbol(
        "user-keep-address",
        KEEPING_NAME,
        "typedef unsigned (*fn)(unsigned); static fn volatile table[] = {plus1}; unsigned t = table[0](n);",
        513,
    );
}
#[test]
fn user_function_named_exchange_runs() {
    symbol(
        "user-exchange-symbol",
        r#"
static volatile unsigned hits;
static uint8_t dst[4];
static NOINLINE void myexch(void *a, void *b, long c) __asm__("bennett.exchange");
static NOINLINE void myexch(void *a, void *b, long c) { hits += 3; }
"#,
        "dst[0] = (uint8_t)n; myexch(dst, dst, 0); unsigned t = dst[0] + hits * 16u;",
        12545,
    );
}
#[test]
fn user_function_named_value_record_runs() {
    symbol(
        "user-holds-symbol",
        r#"
static volatile unsigned hits;
static NOINLINE void myholds(void *p, unsigned v) __asm__("bennett.holds.32");
static NOINLINE void myholds(void *p, unsigned v) { hits += v; }
"#,
        "unsigned loc = n + 1; myholds(&loc, 7); unsigned t = hits + loc;",
        2305,
    );
}
