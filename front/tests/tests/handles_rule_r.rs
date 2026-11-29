//! Rule R witnesses for optimisation of handle programs. The expectations describe the calls reached
//! in the C source, including their order and repetitions. The device trace follows the executor's
//! actual path through blocks and callees. All measurements have definite outcomes, so the native
//! stand-in and the device can be compared directly.
use bennett_exec::{Executor, Outcome};
use bennett_front_tests::{clang, entry, front, options, out_dir, root, write_c};
use bennett_ir::{BoundPrimitive, Controls, Fault, GateKind, Inst, Operand, Place, Terminator, ValidModule};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const LEVELS: [&str; 5] = ["-O0", "-O1", "-O2", "-O3", "-Os"];
const COVERAGE: &str = "-fsanitize-coverage=trace-pc-guard,pc-table,no-prune";

#[derive(Debug, PartialEq, Eq)]
enum Call<'a> {
    Alloc(u64),
    Free(u64),
    Width(u64),
    Measure(u64, u64, u64),          // handle, low bit, width
    Gate(u64, u64, u64, u64),        // kind, handle, bit, control count
    Rotate(u64, u64, u64, u64, u64), // kind, angle bits, handle, bit, control count
    Apply { function: &'a str, budget: u64, fault: u64, size: u64, fields: u64, controls: u64 },
    Exit(u64),
    Fault(Fault),
    OtherQuantum,
}

use Call::{Alloc, Apply, Exit, Free, Gate, Measure, Rotate, Width};

fn trace(module: &ValidModule, input: u64, seed: u64) -> (Vec<Call<'_>>, Outcome) {
    let mut limits = options(seed);
    limits.budget = Some(10_000);
    let mut executor = Executor::new(module, entry(module, "witness"), &[input], limits).expect("start witness");
    let mut calls = Vec::new();
    loop {
        let state = executor.snapshot().classical;
        if let Some(frame) = state.frames.last() {
            let block = module.function(frame.func).block(frame.block);
            let value = |operand: Operand| {
                let bits = match operand {
                    Operand::Const(constant) => constant.value(),
                    Operand::Slot(slot) => state.slots[frame.base + slot.index()],
                };
                u64::try_from(bits).expect("an interface operand fits in 64 bits")
            };
            let classify = |inst: Option<&Inst>, term: &Terminator| match inst {
                Some(Inst::QallocBy { width, .. }) => Some(Alloc(value(*width))),
                Some(Inst::Qfree { register }) => Some(Free(value(*register))),
                Some(Inst::Qwidth { register, .. }) => Some(Width(value(*register))),
                Some(Inst::MeasureSlice { register, low, bits, .. }) => {
                    Some(Measure(value(*register), value(*low), value(*bits)))
                }
                Some(Inst::GateBy { kind, target, controls: Controls::List { count, .. } }) => {
                    let (handle, bit) = match target {
                        Place::Register(q) => (value(Operand::Slot(q.register)), u64::from(q.bit)),
                        Place::Indexed { register, index } => (value(*register), value(*index)),
                        Place::Memory { .. } => panic!("a handle call addressed a memory qubit"),
                    };
                    Some(match kind {
                        GateKind::Gate(code) => Gate(value(*code), handle, bit, value(*count)),
                        GateKind::Rotation { code, angle } => {
                            Rotate(value(*code), value(*angle), handle, bit, value(*count))
                        }
                    })
                }
                Some(Inst::ApplyBlock(apply)) => Some(Apply {
                    function: module
                        .function_at(value(apply.function))
                        .map_or("<invalid address>", |id| &module.function(id).name),
                    budget: value(apply.budget),
                    fault: value(apply.fault),
                    size: value(apply.size),
                    fields: value(apply.field_count),
                    controls: value(apply.control_count),
                }),
                Some(
                    Inst::Qalloc { .. }
                    | Inst::Measure { .. }
                    | Inst::Gate { .. }
                    | Inst::GateAt { .. }
                    | Inst::RotateBy { .. }
                    | Inst::GateBy { .. }
                    | Inst::Apply { .. },
                ) => Some(Call::OtherQuantum),
                None => match *term {
                    Terminator::Exit(status) => Some(Exit(value(status))),
                    Terminator::Fault(fault) => Some(Call::Fault(fault)),
                    _ => None,
                },
                _ => None,
            };
            // A call that reaches a primitive's address entry issues the entry's operation at the call.
            let inst = block.insts.get(frame.inst);
            let callee = match inst {
                Some(Inst::Call { callee, args, .. }) => Some((*callee, args)),
                Some(Inst::CallIndirect { signature, target, args, .. }) => module
                    .function_at(value(*target))
                    .filter(|&id| module.function(id).has_signature(signature))
                    .map(|id| (id, args)),
                _ => None,
            };
            let bound =
                callee.and_then(|(id, args)| module.function(id).bind_primitive(args, inst.and_then(Inst::result)));
            let call = match bound {
                Some(BoundPrimitive::Instruction(operation)) => classify(Some(&operation), &block.term),
                Some(BoundPrimitive::Stop(stop)) => classify(None, &stop),
                None => classify(inst, &block.term),
            };
            calls.extend(call);
        }
        if let Some(outcome) = executor.step() {
            return (calls, outcome);
        }
    }
}

fn output(command: &mut Command) -> Output {
    command.output().unwrap_or_else(|error| panic!("{command:?}: {error}"))
}

fn checked(command: &mut Command) {
    let result = output(command);
    assert!(result.status.success(), "{command:?}: {}", String::from_utf8_lossy(&result.stderr));
}

fn standin() -> &'static Path {
    static OBJECT: OnceLock<PathBuf> = OnceLock::new();
    OBJECT.get_or_init(|| {
        let object = out_dir().join("handles_rule_r_standin.o");
        checked(
            Command::new(clang())
                .args(["-O2", "-c", "-I"])
                .arg(root().join("front/include"))
                .arg(root().join("front/tests/handles/standin.c"))
                .arg("-o")
                .arg(&object),
        );
        object
    })
}

type Case<'a> = (u64, u8, &'a [Call<'static>]);

fn check(name: &str, body: &str, cases: &[Case<'_>], seeds: std::ops::Range<u64>, vector_loop: bool) {
    let name = format!("handles_rule_r_{name}");
    let source = write_c(
        &name,
        &format!(
            "#include \"bq.h\"\n{body}\n\
             #ifdef NATIVE\n\
             int main(int argc, char **argv) {{\n\
                 return argc == 2 ? witness((unsigned)strtoul(argv[1], 0, 10)) : 255;\n\
             }}\n\
             #endif\n"
        ),
    );
    let dir = out_dir();
    for level in LEVELS {
        let stem = format!("{name}_{level}");
        let llvm = dir.join(format!("{stem}.ll"));
        let device = dir.join(format!("{stem}.bn"));
        let native = dir.join(format!("{stem}.native"));
        let mut cc = Command::new(front().with_file_name("bennett-cc"));
        cc.args([level, "-gline-tables-only"]);
        if level == "-O0" {
            cc.args(["-Xclang", "-disable-O0-optnone"]);
        }
        checked(cc.arg("-o").arg(&llvm).arg(&source));
        if vector_loop && matches!(level, "-O2" | "-O3") {
            let ir = std::fs::read_to_string(&llvm).expect("read LLVM IR");
            assert!(ir.contains("llvm.loop.isvectorized") && ir.contains("store <4 x i32>"), "{stem}: scalar loop");
        }
        checked(Command::new(front()).arg(&llvm).arg("-o").arg(&device).args([
            "--entry=witness",
            "--region-budget=1000",
            "--stack-bytes=4096",
        ]));
        let text = std::fs::read_to_string(&device).expect("read device program");
        let module = bennett_ir::load(&text).unwrap_or_else(|error| panic!("{stem}: {error}"));

        checked(
            Command::new(clang())
                .args([level, COVERAGE, "-DNATIVE", "-I"])
                .arg(root().join("front/include"))
                .arg(&source)
                .arg(standin())
                .args(["-lm", "-o"])
                .arg(&native),
        );
        for &(input, result, expected) in cases {
            let context = format!("{stem}, input {input}");
            let native_run = output(
                Command::new(&native)
                    .arg(input.to_string())
                    .env_remove("BQ_ALLOCATIONS")
                    .env_remove("BQ_PROBS")
                    .env("BQ_SEED", "1"),
            );
            assert_eq!(
                native_run.status.code(),
                Some(i32::from(result)),
                "{context}: native result, stderr: {}",
                String::from_utf8_lossy(&native_run.stderr)
            );
            for seed in seeds.clone() {
                let (calls, outcome) = trace(&module, input, seed);
                assert_eq!(calls, expected, "{context}, seed {seed}: interface trace");
                assert_eq!(
                    outcome,
                    Outcome::Returned(Some(u128::from(result))),
                    "{context}, seed {seed}: device result"
                );
            }
        }
    }
}

// An uncontrolled X on the first register.
const fn x(bit: u64) -> Call<'static> {
    Gate(1, 1, bit, 0)
}

#[test]
fn fixed_and_runtime_trip_counts() {
    check(
        "loops",
        r#"
int witness(unsigned n) {
    bq_reg r = bq_alloc(4);
    #pragma clang loop unroll(full)
    for (unsigned i = 0; i < 4; ++i)
        bq_gate(BQ_GATE_X, r, i, 0, 0);
    for (unsigned i = 0; i < n && i < 4; ++i)
        bq_gate(BQ_GATE_Y, r, 3 - i, 0, 0);
    int value = bq_measure(r, 0, 4);
    bq_free(r);
    return value;
}
"#,
        &[
            (0, 15, &[Alloc(4), x(0), x(1), x(2), x(3), Measure(1, 0, 4), Free(1)]),
            (2, 3, &[Alloc(4), x(0), x(1), x(2), x(3), Gate(2, 1, 3, 0), Gate(2, 1, 2, 0), Measure(1, 0, 4), Free(1)]),
            (
                4,
                0,
                &[
                    Alloc(4),
                    x(0),
                    x(1),
                    x(2),
                    x(3),
                    Gate(2, 1, 3, 0),
                    Gate(2, 1, 2, 0),
                    Gate(2, 1, 1, 0),
                    Gate(2, 1, 0, 0),
                    Measure(1, 0, 4),
                    Free(1),
                ],
            ),
        ],
        0..1,
        false,
    );
}

#[test]
fn gates_use_values_from_vectorised_loops() {
    check(
        "vector",
        r#"
static __attribute__((noinline)) void fill(unsigned *values, unsigned n, unsigned base) {
    #pragma clang loop vectorize_width(4) interleave_count(1)
    for (unsigned i = 0; i < n; ++i)
        values[i] = base + 2 * i;
}

int witness(unsigned input) {
    bq_reg r = bq_alloc(4);
    unsigned values[16], n = 8 + (input & 7);
    for (unsigned pass = 0; pass < 2; ++pass) {
        fill(values, n, input + pass);
        bq_gate(BQ_GATE_X, r, values[n - 1] & 3, 0, 0);
    }
    int value = bq_measure(r, 0, 4);
    bq_free(r);
    return value + (values[n - 1] & 31);
}
"#,
        &[
            (0, 27, &[Alloc(4), x(2), x(3), Measure(1, 0, 4), Free(1)]),
            (1, 24, &[Alloc(4), x(1), x(2), Measure(1, 0, 4), Free(1)]),
            (3, 33, &[Alloc(4), x(3), x(0), Measure(1, 0, 4), Free(1)]),
        ],
        0..1,
        true,
    );
}

#[test]
fn each_branch_reaches_its_calls_and_the_shared_tail_once() {
    check(
        "branch",
        r#"
int witness(unsigned flag) {
    bq_reg r = bq_alloc(3);
    if (flag) {
        bq_gate(BQ_GATE_X, r, 0, 0, 0);
        bq_width(r);
    } else {
        bq_gate(BQ_GATE_Y, r, 1, 0, 0);
        bq_width(r);
    }
    bq_gate(BQ_GATE_X, r, 2, 0, 0);
    bq_rotate(BQ_ROT_Z, 0.25, r, flag ? 2 : 0, 0, 0);
    int value = bq_measure(r, 0, 3);
    bq_free(r);
    return value;
}
"#,
        &[
            (
                0,
                6,
                &[
                    Alloc(3),
                    Gate(2, 1, 1, 0),
                    Width(1),
                    x(2),
                    Rotate(11, 0.25_f64.to_bits(), 1, 0, 0),
                    Measure(1, 0, 3),
                    Free(1),
                ],
            ),
            (
                1,
                5,
                &[Alloc(3), x(0), Width(1), x(2), Rotate(11, 0.25_f64.to_bits(), 1, 2, 0), Measure(1, 0, 3), Free(1)],
            ),
        ],
        0..1,
        false,
    );
}

#[test]
fn inlined_helpers_and_indirect_calls() {
    check(
        "indirect",
        r#"
static inline __attribute__((always_inline)) void flip(bq_reg r) {
    bq_gate(BQ_GATE_X, r, 0, 0, 0);
}

static __attribute__((noinline)) uint64_t read_other(bq_reg r, uint64_t low, uint64_t bits) {
    return bq_measure(r, low + 1, bits);
}

int witness(unsigned indirect_primitive) {
    bq_reg r = bq_alloc(2);
    flip(r);
    __typeof__(&bq_gate) direct = bq_gate;
    direct(BQ_GATE_Z, r, 1, 0, 0);
    __typeof__(&bq_measure) volatile read = indirect_primitive ? bq_measure : read_other;
    int value = read(r, 0, 1);
    bq_free(r);
    return value;
}
"#,
        &[
            (0, 0, &[Alloc(2), x(0), Gate(3, 1, 1, 0), Measure(1, 1, 1), Free(1)]),
            (1, 1, &[Alloc(2), x(0), Gate(3, 1, 1, 0), Measure(1, 0, 1), Free(1)]),
        ],
        0..1,
        false,
    );
}

#[test]
fn no_calls_are_reached_after_a_nonreturning_call() {
    check(
        "nonreturning",
        r#"
static __attribute__((noinline, noreturn)) void stop(void) {
    __bennett_exit(73);
}

int witness(unsigned early_exit) {
    bq_reg r = bq_alloc(2);
    bq_gate(BQ_GATE_X, r, 0, 0, 0);
    if (early_exit) {
        stop();
        bq_gate(BQ_GATE_Y, r, 1, 0, 0);
    }
    bq_gate(BQ_GATE_X, r, 1, 0, 0);
    int value = bq_measure(r, 0, 2);
    bq_free(r);
    return value + 10;
}
"#,
        &[(0, 13, &[Alloc(2), x(0), x(1), Measure(1, 0, 2), Free(1)]), (1, 73, &[Alloc(2), x(0), Exit(73)])],
        0..1,
        false,
    );
}

#[test]
fn identical_calls_and_unused_results_are_preserved() {
    check(
        "identical",
        r#"
int witness(unsigned unused) {
    (void)unused;
    bq_alloc(1);
    bq_reg r = bq_alloc(2);
    bq_gate(BQ_GATE_X, r, 0, 0, 0);
    bq_gate(BQ_GATE_X, r, 0, 0, 0);
    bq_width(r);
    bq_width(r);
    bq_measure(r, 0, 2);
    bq_measure(r, 0, 2);
    int value = bq_measure(r, 0, 2);
    bq_free(r);
    return value + (int)r.id;
}
"#,
        &[(
            0,
            2,
            &[
                Alloc(1),
                Alloc(2),
                Gate(1, 2, 0, 0),
                Gate(1, 2, 0, 0),
                Width(2),
                Width(2),
                Measure(2, 0, 2),
                Measure(2, 0, 2),
                Measure(2, 0, 2),
                Free(2),
            ],
        )],
        0..1,
        false,
    );
}

#[test]
fn applies_keep_their_order_with_respect_to_gates_and_stores() {
    const ORACLE: Call<'static> = Apply { function: "oracle", budget: 1000, fault: 3, size: 3, fields: 2, controls: 0 };
    check(
        "apply",
        r#"
static void oracle(void *block) {
    unsigned char *bytes = block;
    bytes[1] = bytes[0] ^ bytes[2];
}

int witness(unsigned input) {
    bq_reg r = bq_alloc(2);
    bq_reg out = bq_alloc(2);
    bq_reg fault = bq_alloc(5);
    unsigned char image[3] = {0, 0, 2};
    bq_field fields[] = {{{r, 0, 2}, 0, BQ_DIR_IN}, {{out, 0, 2}, 1, BQ_DIR_OUT}};
    bq_gate(BQ_GATE_X, r, 0, 0, 0);
    bq_apply(oracle, 1000, fault, image, 3, fields, 2, 0, 0);
    int first = bq_measure(out, 0, 2);
    image[2] = input & 3;
    bq_gate(BQ_GATE_X, r, 1, 0, 0);
    bq_apply(oracle, 1000, fault, image, 3, fields, 2, 0, 0);
    int second = bq_measure(out, 0, 2);
    int code = bq_measure(fault, 0, 5);
    bq_free(fault);
    bq_free(out);
    bq_free(r);
    return 16 * code + 4 * first + second;
}
"#,
        &[
            (
                1,
                13,
                &[
                    Alloc(2),
                    Alloc(2),
                    Alloc(5),
                    x(0),
                    ORACLE,
                    Measure(2, 0, 2),
                    x(1),
                    ORACLE,
                    Measure(2, 0, 2),
                    Measure(3, 0, 5),
                    Free(3),
                    Free(2),
                    Free(1),
                ],
            ),
            (
                2,
                14,
                &[
                    Alloc(2),
                    Alloc(2),
                    Alloc(5),
                    x(0),
                    ORACLE,
                    Measure(2, 0, 2),
                    x(1),
                    ORACLE,
                    Measure(2, 0, 2),
                    Measure(3, 0, 5),
                    Free(3),
                    Free(2),
                    Free(1),
                ],
            ),
        ],
        0..1,
        false,
    );
}

const SWITCH: &str = r#"
int witness(unsigned input) {
    bq_reg r = bq_alloc(4);
    switch (input & 7) {
        case 0: bq_gate(BQ_GATE_X, r, 0, 0, 0); break;
        case 1: bq_gate(BQ_GATE_Y, r, 2, 0, 0); break;
        case 2: bq_gate(BQ_GATE_X, r, 1, 0, 0); break;
        case 3: bq_gate(BQ_GATE_Y, r, 0, 0, 0); bq_width(r); break;
        case 4: break;
        case 5: bq_width(r); bq_gate(BQ_GATE_X, r, 3, 0, 0); break;
        default: bq_gate(BQ_GATE_Y, r, 1, 0, 0); bq_gate(BQ_GATE_X, r, 3, 0, 0); break;
    }
    int value = bq_measure(r, 0, 4);
    bq_free(r);
    return value;
}
"#;

const SWITCH_CASES: [Case<'static>; 8] = [
    (0, 1, &[Alloc(4), x(0), Measure(1, 0, 4), Free(1)]),
    (1, 4, &[Alloc(4), Gate(2, 1, 2, 0), Measure(1, 0, 4), Free(1)]),
    (2, 2, &[Alloc(4), x(1), Measure(1, 0, 4), Free(1)]),
    (3, 1, &[Alloc(4), Gate(2, 1, 0, 0), Width(1), Measure(1, 0, 4), Free(1)]),
    (4, 0, &[Alloc(4), Measure(1, 0, 4), Free(1)]),
    (5, 8, &[Alloc(4), Width(1), x(3), Measure(1, 0, 4), Free(1)]),
    (6, 10, &[Alloc(4), Gate(2, 1, 1, 0), x(3), Measure(1, 0, 4), Free(1)]),
    (7, 10, &[Alloc(4), Gate(2, 1, 1, 0), x(3), Measure(1, 0, 4), Free(1)]),
];

#[test]
fn switch_cases_keep_their_own_call_sequences() {
    check("switch", SWITCH, &SWITCH_CASES, 0..1, false);
}

#[test]
#[ignore = "long switch sweep over 256 input values and 16 measurement seeds at every optimisation level"]
fn switch_input_and_seed_sweep() {
    let cases: Vec<Case<'_>> = (0..256u16)
        .map(|input| {
            let (_, result, calls) = SWITCH_CASES[usize::from(input & 7)];
            (u64::from(input), result, calls)
        })
        .collect();
    check("switch_sweep", SWITCH, &cases, 0..16, false);
}
