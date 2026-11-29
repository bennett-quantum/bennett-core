//! C handle calls through bennett-cc at both input optimisation levels. The reference programs use
//! named device gates rather than the run-time ABI under test. Block applies also have a hand-written
//! device program run with direct evaluation.
#[allow(dead_code)]
#[path = "../../../crates/exec/tests/device_reference/mod.rs"]
mod device_reference;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::process::Command;

use bennett_exec::{Device as WireDevice, Executor, GateOp, Options, Outcome, RunError, Snapshot, Wire};
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, entry, front, out_dir, write_c};
use bennett_ir::{Fault, FixedGate, Gate, ValidModule};
use device_reference::{Basis, Density, Device, Finish, RegisterValue};
use num_complex::Complex64;

const BUDGET: u64 = 50_000;
const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];

fn module(text: &str) -> ValidModule {
    bennett_ir::load(text).unwrap_or_else(|error| panic!("{error}\n{text}"))
}

fn compile(name: &str, c: &str) -> Vec<(String, ValidModule)> {
    let source = write_c(&format!("handles_conformance_{name}"), &format!("#include <bq.h>\n{c}"));
    LEVELS
        .into_iter()
        .map(|(level, flags)| {
            let label = format!("handles_conformance_{name}_{level}");
            let bitcode = out_dir().join(format!("{label}.bc"));
            let device = out_dir().join(format!("{label}.bn"));
            for command in [
                Command::new(front().with_file_name("bennett-cc")).args(flags).arg("-o").arg(&bitcode).arg(&source),
                Command::new(front())
                    .arg(&bitcode)
                    .arg("-o")
                    .arg(&device)
                    .args(["--stack-bytes=8192", "--region-budget=64"]),
            ] {
                let output = command.output().unwrap_or_else(|error| panic!("{command:?}: {error}"));
                assert!(output.status.success(), "{label}: {command:?}\n{}", String::from_utf8_lossy(&output.stderr));
            }
            let text = std::fs::read_to_string(&device).expect("device program");
            (label, module(&text))
        })
        .collect()
}

fn executor<'m>(program: &'m ValidModule, args: &[u64], seed: u64) -> Executor<'m> {
    let options = Options {
        budget: Some(BUDGET),
        seed,
        allow_region_faults: true,
        max_configurations: Some(64),
        ..Options::default()
    };
    Executor::new(program, entry(program, "probe"), args, options).expect("executor starts")
}

fn reference<'m>(program: &'m ValidModule, args: &[u128], measurements: &[u128], count: u64) -> Device<'m> {
    let mut device = Device::new(program, entry(program, "probe"), args, BUDGET);
    device.set_allocation_count(count);
    let mut measurements = measurements.iter().copied();
    while device.finish.is_none() {
        let observed = device.next_measurement().map(|_| measurements.next().expect("measurement outcome"));
        device.step(observed);
    }
    assert_eq!(measurements.next(), None, "every outcome was consumed");
    device
}

// Trace out any columns kept by the simulator after a release. Compare logical values in handle
// order so the reference need not make the same choice of physical columns.
fn density(snapshot: &Snapshot) -> Density {
    assert!(snapshot.quantum.cells.is_empty(), "C memory must remain ordinary");
    let live: Vec<_> = snapshot
        .classical
        .handles
        .1
        .iter()
        .map(|&(_, register, width)| {
            let wire = (register & u64::from(u32::MAX)) << 32;
            let (wires, packed) =
                snapshot.quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("live wire");
            assert!(wire + u64::from(width) <= wires.end, "register spans a consecutive range");
            let first = packed + wire - wires.start;
            first..first + u64::from(width)
        })
        .collect();
    let mut by_environment: BTreeMap<Vec<u64>, Vec<(Basis, Complex64)>> = BTreeMap::new();
    for (config, amplitude) in &snapshot.quantum.amplitudes {
        let mut environment = config.clone();
        let basis = live
            .iter()
            .map(|range| {
                let mut value = RegisterValue::default();
                for (bit, packed) in range.clone().enumerate() {
                    let word = &mut environment[(packed / 64) as usize];
                    let mask = 1 << (packed % 64);
                    if *word & mask != 0 {
                        value.flip(bit as u32);
                        *word &= !mask;
                    }
                }
                value
            })
            .collect();
        by_environment.entry(environment).or_default().push((basis, *amplitude));
    }
    let mut result = Density::new();
    for block in by_environment.values() {
        for (row, left) in block {
            for (col, right) in block {
                *result.entry((row.clone(), col.clone())).or_default() += left * right.conj();
            }
        }
    }
    result
}

fn compare_state(got: &Snapshot, want: &Device<'_>, label: &str) {
    let (count, live) = &got.classical.handles;
    assert_eq!(*count, want.quantum.allocation_count, "{label}: allocation count");
    let handles: Vec<_> = live.iter().map(|&(id, _, width)| (id, width)).collect();
    let wanted: Vec<_> = want.quantum.live.iter().map(|&(id, width)| (id, width.count())).collect();
    assert_eq!(handles, wanted, "{label}: live handles");
    let actual = density(got);
    for key in actual.keys().chain(want.quantum.density.keys()) {
        let got = actual.get(key).copied().unwrap_or_default();
        let want = want.quantum.density.get(key).copied().unwrap_or_default();
        assert!((got - want).norm() < 1e-11, "{label}: density at {key:?}: {got} versus {want}");
    }
}

fn compare(got: &Snapshot, want: &Device<'_>, label: &str) {
    let expected = match want.finish.expect("reference finished") {
        Finish::Returned(value) => Outcome::Returned(value),
        Finish::Faulted(fault) => Outcome::Faulted(fault),
    };
    assert_eq!(got.classical.outcome, Some(expected), "{label}");
    assert_eq!(got.classical.tape, want.tape, "{label}: console");
    compare_state(got, want, label);
}

const REGISTERS: &str = r#"
uint64_t probe(uint64_t width, uint64_t bits) {
    bq_reg r = bq_alloc(width);
    uint64_t recorded = bq_width(r);
    uint64_t low = width - bits;
    bq_x(r, width - 1);
    if (bits > 2) bq_x(r, low + 1);
    uint64_t sample = bq_measure(r, low, bits);
    bq_free(r);
    bq_reg next = bq_alloc(1);
    bq_x(next, 0);
    return sample ^ (r.id << 8) ^ (next.id << 16) ^ (bq_width(next) << 24) ^ (recorded << 32);
}
"#;

#[test]
fn register_widths_and_little_endian_slices() {
    for (level, program) in compile("registers", REGISTERS) {
        for (width, bits) in [(1, 1), (63, 63), (64, 64), (65, 64), (65, 63)] {
            let sample = (1_u64 << (bits - 1)) | if bits > 2 { 2 } else { 0 };
            let result = sample ^ (1 << 8) ^ (2 << 16) ^ (1 << 24) ^ (width << 32);
            let reference_program = module(&format!(
                "memory 256\nfunc @probe() -> i64 {{\nentry:\n %r = qalloc {width}\n x %r[{}]\n{}\n qfree %r\n %next = qalloc 1\n x %next\n ret {result}\n}}",
                width - 1,
                if bits > 2 { format!("x %r[{}]", width - bits + 1) } else { String::new() },
            ));
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[width, bits], 0);
            run.run();
            compare(&run.snapshot(), &want, &format!("{level}: {width} qubits, {bits} measured"));
        }
    }
}

#[derive(Default)]
struct SparseWires {
    allocation: Option<Range<Wire>>,
    set: BTreeSet<Wire>,
    measured: Vec<Wire>,
    discarded: Option<Range<Wire>>,
}

// The widest handle would require billions of bits in a dense test fixture. Only the touched
// wires and one range are needed for this basis-state run.
impl WireDevice for SparseWires {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        assert!(self.allocation.replace(wires).is_none(), "one allocation");
        Ok(())
    }

    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        assert_eq!(gate.kind, Gate::Fixed(FixedGate::X));
        assert!(gate.controls.is_empty());
        assert!(self.allocation.as_ref().expect("allocated").contains(&gate.target));
        if !self.set.insert(gate.target) {
            self.set.remove(&gate.target);
        }
        Ok(())
    }

    fn measure(&mut self, wire: Wire) -> Result<bool, RunError> {
        assert!(self.allocation.as_ref().expect("allocated").contains(&wire));
        self.measured.push(wire);
        Ok(self.set.contains(&wire))
    }

    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        assert!(self.discarded.replace(wires).is_none(), "one release");
        Ok(())
    }

    fn release_zero(&mut self, _: Range<Wire>) -> Result<(), RunError> {
        panic!("bq_free must discard, including a set qubit")
    }
}

#[test]
fn maximum_width_uses_the_last_wire_and_a_64_bit_slice() {
    let c = r#"
    uint64_t probe(uint64_t width) {
        bq_reg r = bq_alloc(width);
        uint64_t recorded = bq_width(r);
        bq_x(r, recorded - 1);
        uint64_t got = bq_measure(r, recorded - 64, 64);
        bq_free(r);
        return got;
    }"#;
    let width = u64::from(u32::MAX);
    let reference_program = module(&format!(
        "memory 256\nfunc @probe() -> i64 {{\nentry:\n %r = qalloc {width}\n x %r[{}]\n ret {}\n}}",
        width - 1,
        1u64 << 63,
    ));
    let want = reference(&reference_program, &[], &[], 0);
    let mut last = RegisterValue::default();
    last.flip((width - 1) as u32);
    assert_eq!(want.quantum.density, Density::from([((vec![last.clone()], vec![last]), Complex64::ONE)]));
    for (label, program) in compile("maximum_width", c) {
        let mut wires = SparseWires::default();
        let run = Executor::run_on(&program, entry(&program, "probe"), &[width], Some(BUDGET), &mut wires)
            .expect("executor starts");
        let range = wires.allocation.expect("allocated range");
        assert_eq!(range.end - range.start, u64::from(want.quantum.live[0].1.count()), "{label}");
        assert_eq!(wires.set, BTreeSet::from([range.end - 1]), "{label}");
        assert!(wires.measured.into_iter().eq(range.end - 64..range.end), "{label}");
        assert_eq!(wires.discarded, Some(range), "{label}");
        assert_eq!(run.outcome, Outcome::Returned(Some(1 << 63)), "{label}");
    }
}

#[test]
fn allocation_count_boundary_in_the_reference() {
    // The independent device can start at an injected count. The simulator's public start
    // starts at zero, so its check uses the same compiled program with a fresh counter.
    let c = "uint64_t probe(uint64_t width) { return bq_alloc(width).id; }";
    for (label, program) in compile("last_handle", c) {
        for (count, width, expected) in [
            (0, 3, Finish::Returned(Some(1))),
            (u64::MAX - 1, 3, Finish::Returned(Some(u128::from(u64::MAX)))),
            (u64::MAX, 3, Finish::Faulted(Fault::OutOfHandles)),
            (u64::MAX, 0, Finish::Faulted(Fault::BadWidth)),
        ] {
            let want = reference(&program, &[width.into()], &[], count);
            assert_eq!(want.finish, Some(expected), "{label}: count {count}, width {width}");
            let successful = matches!(expected, Finish::Returned(_));
            assert_eq!(want.quantum.allocation_count, count + u64::from(successful), "{label}");
            assert_eq!(want.quantum.live.len(), usize::from(successful), "{label}");
            if successful {
                assert_eq!(want.quantum.live[0].1.count(), width as u32, "{label}");
            } else {
                assert_eq!(want.quantum.density, Density::from([((vec![], vec![]), Complex64::ONE)]), "{label}");
            }
            if count == 0 {
                let mut run = executor(&program, &[width], 0);
                run.run();
                compare(&run.snapshot(), &want, &label);
            }
        }
    }
}

#[test]
fn gate_codes_rotations_and_full_control_lists() {
    let c = r#"
    uint64_t probe(uint64_t kind, uint64_t angle, uint64_t full) {
        union { uint64_t bits; double value; } theta = {angle};
        bq_reg r = bq_alloc(3);
        bq_h(r, 2);
        bq_t(r, 2);
        if (full == 0) {
            switch (kind) {
                case BQ_GATE_X: bq_x(r, 2); break;
                case BQ_GATE_Y: bq_y(r, 2); break;
                case BQ_GATE_Z: bq_z(r, 2); break;
                case BQ_GATE_H: bq_h(r, 2); break;
                case BQ_GATE_S: bq_s(r, 2); break;
                case BQ_GATE_SDG: bq_sdg(r, 2); break;
                case BQ_GATE_T: bq_t(r, 2); break;
                case BQ_GATE_TDG: bq_tdg(r, 2); break;
                case BQ_ROT_X: bq_rx(theta.value, r, 2); break;
                case BQ_ROT_Y: bq_ry(theta.value, r, 2); break;
                case BQ_ROT_Z: bq_rz(theta.value, r, 2); break;
                case BQ_ROT_PHASE: bq_phase(theta.value, r, 2); break;
            }
        } else {
            bq_reg control = bq_alloc(65);
            bq_bit list[66];
            for (uint64_t bit = 0; bit < 65; ++bit) {
                if (bit != 64) bq_x(control, bit);
                list[bit] = bq_bit_of(control, bit);
            }
            list[65] = list[64];
            if (full == 1) bq_h(control, 64);
            if (kind < BQ_ROT_X) bq_gate(kind, r, 2, list, 66);
            else bq_rotate(kind, theta.value, r, 2, list, 66);
        }
        // A zero-length list does not read even a non-null address.
        bq_gate(BQ_GATE_X, r, 1, (const bq_bit *)(uintptr_t)UINT64_MAX, 0);
        return r.id;
    }"#;

    let theta = -0.734_f64;
    let names = ["x", "y", "z", "h", "s", "sdg", "t", "tdg", "rx", "ry", "rz", "p"];
    for (level, program) in compile("gates", c) {
        for (index, name) in names.iter().enumerate() {
            let gate = if index < 8 { (*name).to_owned() } else { format!("{name}({theta})") };
            for full in 0..=2 {
                let mut expected =
                    String::from("memory 16384\nfunc @probe() -> i64 {\nentry:\n %r = qalloc 3\n h %r[2]\n t %r[2]\n");
                if full != 0 {
                    expected.push_str(" %c = qalloc 65\n");
                    for bit in 0..64 {
                        writeln!(expected, " x %c[{bit}]").expect("gate text");
                    }
                    if full == 1 {
                        expected.push_str(" h %c[64]\n");
                    }
                }
                // The reference has X and the phase gates. Y = S X S†, also under controls.
                let operation = if gate == "y" {
                    expected.push_str(" sdg %r[2]\n");
                    "x"
                } else {
                    &gate
                };
                write!(expected, " {operation} %r[2]").expect("gate text");
                if full != 0 {
                    expected.push_str(" ctrl %c[0]");
                    for bit in 1..65 {
                        write!(expected, ", %c[{bit}]").expect("control text");
                    }
                }
                if gate == "y" {
                    expected.push_str("\n s %r[2]");
                }
                expected.push_str("\n x %r[1]\n ret 1\n}");
                let reference_program = module(&expected);
                let want = reference(&reference_program, &[], &[], 0);
                let mut run = executor(&program, &[index as u64 + 1, theta.to_bits(), full], 0);
                run.run();
                compare(&run.snapshot(), &want, &format!("{level}: {gate}, control mode {full}"));
            }
        }
    }
}

const FAULT_PREPARATION: &str = r#"
#define R(id) ((bq_reg){id})
#define FAR ((const void *)(uintptr_t)UINT64_MAX)
#define FIELD(r, low, bits, offset, dir) ((bq_field){{r, low, bits}, offset, dir})
static void value(void *p) { ((uint8_t *)p)[0] = 255; }
static void not_a_target(uint64_t p) { __bennett_effect((char)p); }
#define A(fn, fault, size, fields, m, controls, n) \
    bq_apply((fn), UINT64_MAX, (fault), image, (size), (fields), (m), (controls), (n))
uint64_t probe(uint64_t which, uint64_t past_memory) {
    bq_reg r = bq_alloc(65), control = bq_alloc(4), fault = bq_alloc(7);
    bq_reg stale = bq_alloc(1);
    bq_free(stale);
    bq_h(r, 64);
    bq_t(r, 64);
    bq_gate(BQ_GATE_X, control, 1, (bq_bit[]){bq_bit_of(r, 64)}, 1);
    bq_x(fault, 6);
    uint8_t image[12] = {42};
    bq_bit controls[2] = {{control, 1}, {control, 1}};
    bq_field f[2] = {FIELD(r, 0, 9, 0, BQ_DIR_IN), FIELD(fault, 5, 2, 2, BQ_DIR_OUT)};
    __bennett_effect('B');
    switch (which) {
"#;

#[test]
fn failed_checks_stop_atomically_in_documented_order() {
    use Fault::*;
    let cases = [
        ("zero allocation width", "bq_alloc(0)", BadWidth),
        ("width one past maximum", "bq_alloc(UINT64_C(1) << 32)", BadWidth),
        ("width cannot wrap", "bq_alloc((UINT64_C(1) << 32) + 1)", BadWidth),
        ("release retired handle", "bq_free(stale)", DanglingRegister),
        ("release zero handle", "bq_free(R(0))", DanglingRegister),
        ("width of unissued handle", "return bq_width(R(5))", DanglingRegister),
        ("width of retired handle", "return bq_width(stale)", DanglingRegister),
        ("measure handle before range", "return bq_measure(stale, UINT64_MAX, 0)", DanglingRegister),
        ("measure empty slice", "return bq_measure(r, 0, 0)", BadRange),
        ("measure 65 bits", "return bq_measure(r, 0, 65)", BadRange),
        ("measure one past end", "return bq_measure(r, 2, 64)", BadRange),
        ("measure low plus width overflows", "return bq_measure(r, UINT64_MAX, 1)", BadRange),
        ("gate kind before handle", "bq_gate(BQ_ROT_X, stale, 65, FAR, 1)", BadGate),
        ("gate kind keeps its high bits", "bq_gate((UINT64_C(1)<<32)+1, r, 64, 0, 0)", BadGate),
        ("gate handle before bit", "bq_gate(BQ_GATE_X, stale, 65, FAR, 1)", DanglingRegister),
        ("gate bit before list", "bq_gate(BQ_GATE_X, r, 65, FAR, 1)", BadRange),
        ("gate unreadable list", "bq_gate(BQ_GATE_X, r, 64, FAR, 1)", BadArgument),
        ("gate control byte count overflow", "bq_gate(BQ_GATE_X, r, 64, controls, UINT64_MAX/16+1)", BadArgument),
        (
            "gate checks entries in order",
            "controls[0].bit=4; controls[1].reg=stale; bq_gate(BQ_GATE_X,r,64,controls,2)",
            BadRange,
        ),
        (
            "gate control handle before position",
            "controls[1]=(bq_bit){stale,4}; bq_gate(BQ_GATE_X,r,64,controls,2)",
            DanglingRegister,
        ),
        (
            "gate verifies list before alias",
            "controls[0]=(bq_bit){r,64}; controls[1].bit=4; bq_gate(BQ_GATE_X,r,64,controls,2)",
            BadRange,
        ),
        (
            "gate target aliases last control",
            "controls[1]=(bq_bit){r,64}; bq_gate(BQ_GATE_X,r,64,controls,2)",
            QubitAlias,
        ),
        ("rotate kind before angle", "bq_rotate(BQ_GATE_TDG,__builtin_nan(\"\"),stale,65,FAR,1)", BadGate),
        ("rotate NaN before handle", "bq_rotate(BQ_ROT_Y,__builtin_nan(\"\"),stale,65,FAR,1)", BadAngle),
        ("rotate positive infinity", "bq_rotate(BQ_ROT_Y,__builtin_inf(),r,64,0,0)", BadAngle),
        ("rotate negative infinity", "bq_rotate(BQ_ROT_Y,-__builtin_inf(),r,64,0,0)", BadAngle),
        ("rotate handle before bit", "bq_rotate(BQ_ROT_Y,-0.0,stale,65,FAR,1)", DanglingRegister),
        ("rotate checks its last control", "controls[1].bit=4; bq_rotate(BQ_ROT_Y,1.0,r,64,controls,2)", BadRange),
        (
            "rotate target aliases last control",
            "controls[1]=(bq_bit){r,64}; bq_rotate(BQ_ROT_Y,1.0,r,64,controls,2)",
            QubitAlias,
        ),
        ("apply null before fault handle", "A((bq_fn*)0,stale,0,FAR,1,FAR,1)", BadIndirect),
        (
            "apply rejects same device ABI with nonpointer parameter",
            "A((bq_fn*)not_a_target,fault,12,f,2,0,0)",
            BadIndirect,
        ),
        ("apply missing fault handle", "A(value,stale,0,FAR,1,FAR,1)", DanglingRegister),
        ("apply fault width before image", "A(value,control,0,FAR,1,FAR,1)", BadRange),
        (
            "apply zero size before control handle",
            "controls[0].reg=stale; A(value,fault,0,f,2,controls,1)",
            BadArgument,
        ),
        ("apply size past memory", "A(value,fault,past_memory,f,2,0,0)", BadArgument),
        ("apply field byte count overflow", "A(value,fault,12,f,UINT64_MAX/40+1,0,0)", BadArgument),
        ("apply control byte count overflow", "A(value,fault,12,f,2,controls,UINT64_MAX/16+1)", BadArgument),
        ("apply unreadable image", "bq_apply(value,7,fault,FAR,12,f,2,0,0)", BadArgument),
        (
            "apply unreadable fields before controls",
            "controls[0].reg=stale; A(value,fault,12,FAR,1,controls,1)",
            BadArgument,
        ),
        ("apply unreadable controls", "A(value,fault,12,f,2,FAR,1)", BadArgument),
        (
            "apply control handle before field direction",
            "f[0].direction=0; controls[0].reg=stale; A(value,fault,12,f,2,controls,1)",
            DanglingRegister,
        ),
        ("apply control out of range", "controls[1].bit=4; A(value,fault,12,f,2,controls,2)", BadRange),
        ("apply invalid direction", "f[0].direction=3; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply stale field handle", "f[0].slice.reg=stale; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply empty field", "f[0].slice.bits=0; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply field one qubit past end", "f[0].slice.low=57; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply field low plus width overflows", "f[0].slice.low=UINT64_MAX; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply field byte past image", "f[0].offset=11; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply offset plus size overflows", "f[0].offset=UINT64_MAX; A(value,fault,12,f,2,0,0)", BadArgument),
        ("apply fields share last byte", "f[1].offset=1; A(value,fault,12,f,2,0,0)", BadArgument),
        (
            "apply fields share input and output qubit",
            "f[1]=FIELD(r,8,2,2,BQ_DIR_OUT); A(value,fault,12,f,2,0,0)",
            BadArgument,
        ),
        (
            "apply fields share output qubit",
            "f[0]=FIELD(fault,6,1,0,BQ_DIR_OUT); A(value,fault,12,f,2,0,0)",
            BadArgument,
        ),
        (
            "apply input overlaps fault at bit four",
            "f[0]=FIELD(fault,4,1,0,BQ_DIR_IN); A(value,fault,12,f,2,0,0)",
            BadArgument,
        ),
        ("apply output overlaps fault at bit four", "f[1].slice.low=4; A(value,fault,12,f,2,0,0)", BadArgument),
        (
            "apply control overlaps output",
            "controls[0]=(bq_bit){fault,5}; A(value,fault,12,f,2,controls,1)",
            BadArgument,
        ),
        (
            "apply control overlaps fault",
            "controls[0]=(bq_bit){fault,4}; A(value,fault,12,f,2,controls,1)",
            BadArgument,
        ),
    ];
    let mut c = FAULT_PREPARATION.to_owned();
    for (index, (_, statement, _)) in cases.iter().enumerate() {
        writeln!(c, "case {index}: {statement}; break;").expect("case text");
    }
    c.push_str("}\n __bennett_effect('A');\n return 99;\n}\n");
    for (level, program) in compile("failed_checks", &c) {
        for (index, (name, _, fault)) in cases.iter().enumerate() {
            let expected = format!(
                "memory 256\nfunc @probe() -> i64 {{\nentry:\n
                 %r = qalloc 65\n %control = qalloc 4\n %flag = qalloc 7\n
                 %stale = qalloc 1\n qfree %stale\n h %r[64]\n t %r[64]\n
                 x %control[1] ctrl %r[64]\n x %flag[6]\n effect 66\n fault {}\n}}",
                fault.name(),
            );
            let reference_program = module(&expected);
            let want = reference(&reference_program, &[], &[], 0);
            let label = format!("{level}: {name}");
            let mut run = executor(&program, &[index as u64, program.memory_size + 1], 0);
            loop {
                let before = run.snapshot();
                if run.step().is_some() {
                    let after = run.snapshot();
                    compare(&after, &want, &label);
                    assert_eq!(after.quantum, before.quantum, "{label}: failing step preserves qubits");
                    assert_eq!(
                        after.classical.handles, before.classical.handles,
                        "{label}: failing step preserves handles"
                    );
                    assert_eq!(
                        after.classical.memory, before.classical.memory,
                        "{label}: failing step preserves memory"
                    );
                    break;
                }
            }
        }
    }
}

const BLOCK_APPLY: &str = r#"
struct block { uint8_t seed, in[9], out, guard; };
static volatile uint32_t outside = 0x1234;
static void transform(void *p) {
    struct block *b = p;
    outside = 0;
    b->out = b->seed ^ b->guard ^ b->in[0] ^ b->in[8];
}
static void stop(void *p) {
    ((struct block *)p)->out = 0;
    __bennett_out_of_memory();
}
uint64_t probe(uint64_t mode, uint64_t steps) {
    bq_reg in = bq_alloc(65), packed = bq_alloc(7);
    bq_x(in, 0);
    if (mode == 3) bq_h(in, 64); else bq_x(in, 64);
    bq_x(packed, 0);
    bq_x(packed, 6);
    struct block image = {0x2a, {0xff,0xff,0xff,0xff,0xff,0xff,0xff,0xff,0xff}, 0xab, 0xa5};
    bq_field fields[] = {
        BQ_OUT(bq_slice_of(packed, 5, 2), struct block, out),
        BQ_IN_ALL(in, struct block, in),
    };
    bq_bit control = bq_bit_of(in, mode == 2 ? 1 : 64);
    bq_fn *f = mode == 4 ? stop : transform;
    bq_apply(f, steps, packed, &image, sizeof image, fields, 2, &control, mode == 0 ? 0 : 1);
    return outside | ((uint64_t)image.out << 16);
}
"#;

// Independent layouts and a direct block apply. The field order is reversed and both lists
// live at known data addresses. Budget reports are measured independently for the two bodies.
fn block_reference(mode: u64) -> ValidModule {
    let preparation = if mode == 3 { "h" } else { "x" };
    let control_bit = if mode == 2 { 1 } else { 64 };
    let controls = u8::from(mode != 0);
    let target = if mode == 4 { "oom" } else { "compute" };
    module(&format!(
        "memory 8192
data 16 = i8 42, i8 255, i8 255, i8 255, i8 255, i8 255, i8 255, i8 255, i8 255, i8 255, i8 171, i8 165
data 32 = i64 1, i64 0, i64 65, i64 1, i64 1, i64 2, i64 5, i64 2, i64 10, i64 2
data 112 = i64 1, i64 {control_bit}
data 128 = i64 4660
applied func @compute(i64 %p) {{
entry:
    %firstp = add i64 %p, 1
    %lastp = add i64 %p, 9
    %outp = add i64 %p, 10
    %guardp = add i64 %p, 11
    %first = load i8 %firstp
    %last = load i8 %lastp
    %seed = load i8 %p
    %guard = load i8 %guardp
    %a = xor i8 %first, %last
    %b = xor i8 %seed, %guard
    %value = xor i8 %a, %b
    store i8 %value, %outp
    store i64 0, 128
    ret
}}
applied func @oom(i64 %p) {{
entry:
    %out = add i64 %p, 10
    store i8 0, %out
    fault out_of_memory
}}
func @probe(i64 %mode, i64 %budget) -> i64 {{
entry:
    %in = qalloc 65
    %packed = qalloc 7
    x %in[0]
    {preparation} %in[64]
    x %packed[0]
    x %packed[6]
    %f = faddr @{target}
    apply %f budget %budget, fault %packed, image(16, 12), fields(32, 2), ctrl list(112, {controls})
    %outside = load i64 128
    %image = load i8 26
    %wide = zext i8 %image to i64
    %high = shl i64 %wide, 16
    %result = or i64 %high, %outside
    ret %result
}}"
    ))
}

fn run_block(program: &ValidModule, mode: u64, budget: u64) -> (Snapshot, bennett_exec::ApplyReport) {
    let mut run = executor(program, &[mode, budget], 0);
    run.keep_apply_reports();
    assert_eq!(run.run(), Outcome::Returned(Some(0xab_1234)), "mode {mode}, budget {budget}");
    let [report] = run.apply_reports() else { panic!("one block apply, got {:?}", run.apply_reports()) };
    (run.snapshot(), *report)
}

#[test]
fn block_fields_controls_and_measured_step_budgets() {
    for (label, program) in compile("block_fields", BLOCK_APPLY) {
        for mode in 0..=4 {
            let oracle = block_reference(mode);
            let (want, want_report) = run_block(&oracle, mode, u64::MAX);
            let (got, got_report) = run_block(&program, mode, u64::MAX);
            let context = format!("{label}, mode {mode}");
            assert_eq!(got_report.inputs, u64::from(mode != 2), "{context}: evaluated only active inputs");
            assert_eq!(got_report.at_budget, 0, "{context}");
            assert_eq!(got.classical.tape, want.classical.tape, "{context}");
            assert_eq!(density(&got), density(&want), "{context}");
            let expected_packed = match mode {
                0 | 1 => vec![33],
                2 => vec![65],
                3 => vec![33, 65],
                4 => vec![82],
                _ => unreachable!(),
            };
            let packed: BTreeSet<_> = density(&got).keys().map(|(row, _)| row[1].integer()).collect();
            assert_eq!(packed, expected_packed.into_iter().collect(), "{context}: fault and neighbouring output bits");

            if mode == 0 {
                let got_steps = got_report.largest.expect("measured steps");
                let want_steps = want_report.largest.expect("reference steps");
                let (exact, exact_report) = run_block(&program, mode, got_steps);
                assert_eq!(exact_report.at_budget, 0, "{context}: exact budget");
                assert_eq!(density(&exact), density(&want), "{context}: exact budget");
                for (got_budget, ref_budget) in [(0, 0), (got_steps - 1, want_steps - 1)] {
                    let (actual, report) = run_block(&program, mode, got_budget);
                    let (expected, _) = run_block(&oracle, mode, ref_budget);
                    assert_eq!(report.at_budget, 1, "{context}: short budget");
                    let state = density(&actual);
                    assert_eq!(state, density(&expected), "{context}: short budget");
                    assert_eq!(state.keys().next().expect("state").0[1].integer(), 64, "{context}: XOR budget code");
                }
            }
        }
    }
}

const LIBRARY_FIXTURE: &str = r#"
// The helper lists need ordinary storage. Each fixture arena can hold every requested growth.
void *realloc(void *old, size_t size) {
    static uint64_t storage[2][64];
    static unsigned used;
    if (size > sizeof storage[0]) return NULL;
    if (old) return old;
    return used < 2 ? storage[used++] : NULL;
}
"#;

#[test]
fn scalar_helpers_and_scopes_use_all_arguments() {
    let c = format!(
        "{LIBRARY_FIXTURE}{}",
        r#"
    static uint64_t f0(void) { return 4; }
    static uint64_t f1(uint64_t a) { return 2*a; }
    static uint64_t f2(uint64_t a, uint64_t b) { return a + 2*b; }
    static uint64_t f3(uint64_t a, uint64_t b, uint64_t c) { return a + 2*b + 3*c; }
    static uint64_t f4(uint64_t a, uint64_t b, uint64_t c, uint64_t d) { return a + 2*b + 3*c + 4*d; }
    static void increment(void *p) { ++*(uint64_t *)p; }
    #define OUT(i) bq_slice_of(y, 5u*(i), 5)
    uint64_t probe(uint64_t enabled) {
        bq_reg x = bq_alloc(64), y = bq_alloc(55), c = bq_alloc(4), e = bq_fault_alloc();
        bq_x(x, 0); bq_x(x, 3); bq_x(x, 4);
        bq_x(x, 7); bq_x(x, 9);
        bq_x(c, 0);
        if (enabled) bq_x(c, 1);
        bq_slice a = bq_slice_of(x, 0, 2), b = bq_slice_of(x, 2, 2);
        bq_slice v = bq_slice_of(x, 4, 3), d = bq_slice_of(x, 7, 3);
        bq_apply_0(f0,BQ_UNBOUNDED,e,OUT(0),0,0);
        bq_apply_1(f1,BQ_UNBOUNDED,e,OUT(1),a,0,0);
        bq_apply_2(f2,BQ_UNBOUNDED,e,OUT(2),a,b,0,0);
        bq_apply_3(f3,BQ_UNBOUNDED,e,OUT(3),a,b,v,0,0);
        bq_apply_4(f4,BQ_UNBOUNDED,e,OUT(4),a,b,v,d,0,0);
        bq_push(c,0); bq_push(c,1);
        if (bq_scope_depth()!=2 || bq_scope_list()[1].bit!=1) return 100;
        bq_apply_scoped_0(f0,BQ_UNBOUNDED,e,OUT(5));
        bq_apply_scoped_1(f1,BQ_UNBOUNDED,e,OUT(6),bq_all(x));
        bq_apply_scoped_2(f2,BQ_UNBOUNDED,e,OUT(7),a,b);
        bq_apply_scoped_3(f3,BQ_UNBOUNDED,e,OUT(8),a,b,v);
        bq_apply_scoped_4(f4,BQ_UNBOUNDED,e,OUT(9),a,b,v,d);
        bq_pop();
        uint64_t image = 9;
        bq_field out = bq_field_of(OUT(10), 0, sizeof image, BQ_DIR_OUT);
        bq_apply_scoped(increment,BQ_UNBOUNDED,e,&image,sizeof image,&out,1);
        bq_pop();
        bq_cx(c,0,c,2);
        bq_h(c,3);
        bq_cphase(3.14159265358979323846,c,0,c,3);
        bq_h(c,3);
        return (bq_fault_take(e) << 56) | bq_measure(y,0,55);
    }
    "#
    );

    for (label, program) in compile("scalar_helpers", &c) {
        for enabled in 0..=1 {
            let fields = [4, 2, 5, 8, 28, 4, 18, 5, 8, 28, 10];
            let mut y = 0_u64;
            for (i, &field) in fields.iter().enumerate() {
                if !(5..10).contains(&i) || enabled != 0 {
                    y |= field << (5 * i);
                }
            }
            let mut expected = String::from(
                "memory 1024\nfunc @probe() -> i64 {\nentry:\n %x = qalloc 64\n %y = qalloc 55\n %c = qalloc 4\n %e = qalloc 5\n",
            );
            for bit in [0, 3, 4, 7, 9] {
                writeln!(expected, " x %x[{bit}]").expect("input value");
            }
            for bit in (0..55).filter(|&bit| y >> bit & 1 != 0) {
                writeln!(expected, " x %y[{bit}]").expect("output value");
            }
            expected.push_str(" x %c[0]\n x %c[2]\n x %c[3]\n");
            if enabled != 0 {
                expected.push_str(" x %c[1]\n");
            }
            writeln!(expected, " qfree %e\n ret {y}\n}}").expect("result");
            let reference_program = module(&expected);
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[enabled], 0);
            run.run();
            compare(&run.snapshot(), &want, &format!("{label}: enabled={enabled}"));
        }
    }
}

const STOP_CALLS: &str = r#"
static void (*volatile bad_argument)(void) = __bennett_bad_argument;
static void (*volatile out_of_memory)(void) = __bennett_out_of_memory;
static void (*volatile effect)(char) = __bennett_effect;
static void (*volatile end)(int) = __bennett_exit;
uint32_t probe(uint64_t which) {
    bq_reg r = bq_alloc(1);
    bq_h(r, 0);
    bq_s(r, 0);
    __bennett_effect('B');
    switch (which) {
        case 0: __bennett_bad_argument();
        case 1: bad_argument(); break;
        case 2: __bennett_out_of_memory();
        case 3: out_of_memory(); break;
        case 4: __bennett_exit(73);
        case 5: end(73); break;
        case 6: __bennett_effect('X'); return 19;
        case 7: effect('X'); return 19;
    }
    __bennett_effect('A');
    return 99;
}
"#;

#[test]
fn reserved_calls_direct_and_through_function_pointers() {
    let endings = [
        "fault bad_argument",
        "fault bad_argument",
        "fault out_of_memory",
        "fault out_of_memory",
        "exit i32 73",
        "exit i32 73",
        "effect 88\n ret 19",
        "effect 88\n ret 19",
    ];
    for (label, program) in compile("reserved_calls", STOP_CALLS) {
        for (which, ending) in endings.iter().enumerate() {
            let reference_program = module(&format!(
                "memory 256\nfunc @probe() -> i32 {{\nentry:\n %r = qalloc 1\n h %r\n s %r\n effect 66\n {ending}\n}}"
            ));
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[which as u64], 0);
            run.run();
            compare(&run.snapshot(), &want, &format!("{label}: case {which}"));
        }
    }
}

#[test]
fn fault_helpers_take_all_codes_in_order_and_report_the_first() {
    let c = format!(
        "{LIBRARY_FIXTURE}{}",
        r#"
    #include <stdarg.h>
    // This fixture supplies the two libc calls used by bq_faults_check.
    int printf(const char *fmt, ...) {
        va_list ap;
        va_start(ap, fmt);
        while (*fmt) {
            if (fmt[0]=='%' && fmt[1]=='s') {
                const char *s = va_arg(ap, const char *);
                while (*s) __bennett_effect(*s++);
                fmt += 2;
            } else {
                __bennett_effect(*fmt++);
            }
        }
        va_end(ap);
        return 0;
    }
    void exit(int status) { __bennett_exit(status); }
    uint32_t probe(uint64_t report) {
        bq_reg zero = bq_fault(), first = bq_fault(), last = bq_fault();
        bq_x(last, 0); bq_x(last, 1);
        if (report) {
            bq_x(first, 3); bq_x(first, 4);
            bq_faults_check("test");
            __bennett_effect('A');
            return 99;
        }
        bq_x(first, 1);
        uint64_t code = bq_faults_take();
        bq_faults_check("empty");
        return (uint32_t)((code << 16) | (bq_faults_take() << 8) | zero.id);
    }
    "#
    );
    for (label, program) in compile("fault_helpers", &c) {
        for report in 0..=1 {
            let mut expected = String::from(
                "memory 256\nfunc @probe() -> i32 {\nentry:\n %zero = qalloc 5\n %first = qalloc 5\n %last = qalloc 5\n qfree %zero\n qfree %first\n qfree %last\n",
            );
            if report == 0 {
                expected.push_str(" ret 131073\n}");
            } else {
                for byte in b"fault bad_argument in test\n" {
                    writeln!(expected, " effect {byte}").expect("console byte");
                }
                expected.push_str(" exit i32 4\n}");
            }
            let reference_program = module(&expected);
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[report], 0);
            run.run();
            compare(&run.snapshot(), &want, &format!("{label}: report={report}"));
        }
    }
}

#[test]
fn library_checks_stop_before_a_gate_or_apply() {
    let c = r#"
    void *realloc(void *old, size_t size) { (void)old; (void)size; return NULL; }
    static uint64_t one(void) { return 1; }
    uint64_t probe(uint64_t which) {
        bq_reg r = bq_alloc(65), e = bq_fault_alloc();
        bq_x(r, 64);
        __bennett_effect('B');
        switch (which) {
            case 0: bq_pop(); break;
            case 1: bq_apply_0(one, BQ_UNBOUNDED, e, bq_all(r), 0, 0); break;
            case 2: bq_apply_0(one, BQ_UNBOUNDED, e, bq_slice_of(r, 0, 0), 0, 0); break;
            case 4: bq_push(r, 64); break;
            case 3: return bq_field_of(bq_slice_of(r, 0, 9), 0, 1, BQ_DIR_OUT).offset;
        }
        __bennett_effect('A');
        return 99;
    }"#;
    for (label, program) in compile("library_checks", c) {
        for which in 0..=4 {
            let fault = if which == 4 { "out_of_memory" } else { "bad_argument" };
            let reference_program = module(&format!(
                "memory 256\nfunc @probe() -> i64 {{\nentry:\n %r = qalloc 65\n %e = qalloc 5\n x %r[64]\n effect 66\n fault {fault}\n}}",
            ));
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[which], 0);
            run.run();
            compare(&run.snapshot(), &want, &format!("{label}: case {which}"));
        }
    }
}

const PARTIAL_TRACE: &str = r#"
uint64_t probe(void) {
    bq_reg keep = bq_alloc(2), discard = bq_alloc(1);
    bq_h(keep, 0);
    bq_gate(BQ_GATE_X, discard, 0, (bq_bit[]){bq_bit_of(keep, 0)}, 1);
    bq_free(discard);
    bq_h(keep, 1);
    bq_s(keep, 1);
    uint64_t low = bq_measure(keep, 0, 1);
    uint64_t repeated = bq_measure(keep, 0, 1);
    return (low << 1) | repeated;
}
"#;

fn partial_trace(seeds: Range<u64>) {
    let count = seeds.end - seeds.start;
    let reference_program = module(
        "memory 256
func @probe(i64 %sample) -> i64 {
entry:
    %keep = qalloc 2
    %drop = qalloc 1
    h %keep[0]
    x %drop ctrl %keep[0]
    qfree %drop
    h %keep[1]
    s %keep[1]
    ret %sample
}",
    );
    for (label, program) in compile(&format!("partial_trace_{count}"), PARTIAL_TRACE) {
        let mut ones = 0;
        for seed in seeds.clone() {
            let mut run = executor(&program, &[], seed);
            // Compare the mixture immediately before measurement, including coherence in qubit one.
            loop {
                let before = run.snapshot();
                let frame = before.classical.frames.last().expect("live frame");
                let inst = program.function(frame.func).block(frame.block).insts.get(frame.inst);
                if matches!(inst, Some(bennett_ir::Inst::MeasureSlice { .. })) {
                    let mixed = reference(&reference_program, &[0], &[], 0);
                    compare_state(&before, &mixed, &format!("{label}, seed {seed}: before measurement"));
                    break;
                }
                assert!(run.step().is_none(), "{label}: no measurement");
            }
            let Outcome::Returned(Some(sample @ (0 | 3))) = run.run() else {
                panic!("{label}, seed {seed}: repeated measurement changed the bit: {:?}", run.outcome());
            };
            let bit = sample >> 1;
            ones += bit;
            let mut want = reference(&reference_program, &[sample], &[], 0);
            let has_bit = |basis: &Basis| basis[0].integer() & 1 == bit;
            let probability = want.quantum.probabilities(|basis| u128::from(has_bit(basis)))[&1];
            assert!((probability - 0.5).abs() < 1e-11, "{label}: plausible sample");
            want.quantum.project(has_bit, probability);
            compare(&run.snapshot(), &want, &format!("{label}, seed {seed}: projected state"));
        }
        if count >= 128 {
            let count = u128::from(count);
            assert!((count * 2 / 5..=count * 3 / 5).contains(&ones), "{label}: {ones}/{count} ones");
        }
    }
}

#[test]
fn releasing_an_entangled_handle_and_measuring_a_slice() {
    partial_trace(0..3);
}

#[test]
#[ignore = "heavy seeded measurement sweep"]
fn partial_trace_measurement_seed_sweep() {
    partial_trace(0..1024);
}

#[test]
fn apply_primitive_faults_leave_the_output_and_caller_unchanged() {
    let c = r#"
    static void (*volatile argument)(void) = __bennett_bad_argument;
    static void (*volatile memory)(void) = __bennett_out_of_memory;
    static void (*volatile gate)(uint64_t, bq_reg, uint64_t, const bq_bit *, uint64_t) = bq_gate;
    static void inner(void *p) {
        uint8_t *b = p;
        b[1] = 0;
        switch (b[0]) {
            case 0: __bennett_bad_argument();
            case 1: argument(); break;
            case 2: __bennett_out_of_memory();
            case 3: memory(); break;
            case 4: bq_gate(0, (bq_reg){0}, 0, 0, 0); break;
            case 5: gate(0, (bq_reg){0}, 0, 0, 0); break;
            case 6: bq_apply((bq_fn *)0, 0, (bq_reg){0}, 0, 0, 0, 0, 0, 0); break;
            case 7: __bennett_effect('A'); break;
            case 8: __bennett_exit(77);
        }
    }
    uint64_t probe(uint64_t mode) {
        bq_reg packed = bq_alloc(6);
        bq_x(packed, 1);
        bq_x(packed, 5);
        uint8_t image[2] = {mode, 99};
        bq_field out = {bq_slice_of(packed, 5, 1), 1, BQ_DIR_OUT};
        bq_apply(inner, BQ_UNBOUNDED, packed, image, 2, &out, 1, 0, 0);
        return image[1];
    }"#;
    for (label, program) in compile("private_stops", c) {
        for (mode, code) in [24u64, 24, 19, 19, 8, 8, 8, 7, 13].into_iter().enumerate() {
            // Faults affect only the low five bits. The output bit sits immediately above them.
            let packed = 34 ^ code;
            let mut expected = String::from("memory 256\nfunc @probe() -> i64 {\nentry:\n %p = qalloc 6\n");
            for bit in (0..6).filter(|&bit| packed >> bit & 1 != 0) {
                writeln!(expected, " x %p[{bit}]").expect("packed fault and output");
            }
            expected.push_str(" ret 99\n}");
            let reference_program = module(&expected);
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[mode as u64], 0);
            run.run();
            compare(&run.snapshot(), &want, &format!("{label}: mode {mode}"));
        }
    }
}

#[test]
fn apply_block_placement_precedes_a_zero_budget() {
    let c = r#"
    static const uint8_t image[8192] = {9};
    static void inner(void *p) { ((uint8_t *)p)[0] = 0; }
    uint64_t probe(void) {
        bq_reg fault = bq_alloc(6);
        bq_x(fault, 5);
        bq_field out = {bq_slice_of(fault, 5, 1), 0, BQ_DIR_OUT};
        bq_apply(inner, 0, fault, image, sizeof image, &out, 1, 0, 0);
        return bq_measure(fault, 0, 6);
    }"#;
    let reference_program = module(
        "memory 256\nfunc @probe() -> i64 {\nentry:\n %p = qalloc 6\n x %p[0]\n x %p[1]\n x %p[4]\n x %p[5]\n ret 51\n}",
    );
    let want = reference(&reference_program, &[], &[], 0);
    for (label, program) in compile("block_placement", c) {
        let mut run = executor(&program, &[], 0);
        run.keep_apply_reports();
        run.run();
        compare(&run.snapshot(), &want, &label);
        let [report] = run.apply_reports() else { panic!("{label}: expected one apply report") };
        assert_eq!((report.budget, report.largest, report.at_budget), (0, Some(0), 0), "{label}");
    }
}

#[test]
fn applied_pointer_call_faults_on_the_call_step() {
    let c = r#"
    static void (*volatile gate)(uint64_t, bq_reg, uint64_t, const bq_bit *, uint64_t) = bq_gate;
    static void inner(void *p) { gate(0, (bq_reg){0}, 0, 0, 0); }
    uint64_t probe(uint64_t budget) {
        bq_reg fault = bq_fault_alloc();
        uint8_t image = 0;
        bq_apply(inner, budget, fault, &image, 1, 0, 0, 0, 0);
        return bq_measure(fault, 0, 5);
    }"#;
    for (label, program) in compile("pointer_budget", c) {
        let call = primitive_call_step(&program, "inner", &[0], "bq_gate.address");
        for (budget, code) in [(call - 1, 1), (call, 8), (call + 1, 8)] {
            let reference_program = module(&format!(
                "memory 256\nfunc @probe() -> i64 {{\nentry:\n %f = qalloc 5\n x %f[{}]\n ret {code}\n}}",
                if code == 1 { 0 } else { 3 },
            ));
            let want = reference(&reference_program, &[], &[], 0);
            let mut run = executor(&program, &[budget], 0);
            run.run();
            let context = format!("{label}: indirect call at step {call}, budget {budget}");
            compare(&run.snapshot(), &want, &context);
        }
    }
}

/// Runs the ordinary ABI prefix and verifies which indirect instruction the pointer reaches.
fn primitive_call_step(program: &ValidModule, caller: &str, args: &[u128], target: &str) -> u64 {
    let mut prefix = Device::new(program, entry(program, caller), args, BUDGET);
    loop {
        assert!(prefix.finish.is_none(), "{caller}: the indirect call must be reached");
        let frame = prefix.frame();
        let block = program.function(frame.function).block(frame.block);
        if let Some(bennett_ir::Inst::CallIndirect { target: bennett_ir::Operand::Slot(slot), .. }) =
            block.insts.get(frame.position)
        {
            assert_eq!(
                frame.slots[slot.index()],
                u128::from(entry(program, target).address()),
                "{caller}: the run-time call reaches {target}"
            );
            return prefix.steps + 1;
        }
        prefix.step(None);
    }
}

#[test]
fn primitive_pointer_budget_boundaries_agree_with_the_device_reference() {
    let c = r#"
    static __typeof__(&bq_alloc) volatile allocate = bq_alloc;
    static __typeof__(&__bennett_effect) volatile emit = __bennett_effect;
    static __typeof__(&__bennett_exit) volatile stop = __bennett_exit;
    static __typeof__(&__bennett_out_of_memory) volatile no_memory = __bennett_out_of_memory;
    static __typeof__(&__bennett_bad_argument) volatile bad_argument = __bennett_bad_argument;

    static void quantum(void *p) { (void)p; allocate(0); }
    static void output(void *p) { (void)p; emit('x'); }
    static void exit_run(void *p) { (void)p; stop(73); }
    static void oom(void *p) { (void)p; no_memory(); }
    static void argument(void *p) { (void)p; bad_argument(); }

    int outer_oom(void) { no_memory(); return 0; }
    int outer_argument(void) { bad_argument(); return 0; }

    uint64_t probe(uint64_t which, uint64_t budget) {
        bq_fn *const callbacks[] = { output, quantum, exit_run, oom, argument };
        bq_reg fault = bq_alloc(5);
        uint8_t image = 0;
        bq_apply(callbacks[which], budget, fault, &image, 1, 0, 0, 0, 0);
        return bq_measure(fault, 0, 5);
    }
    "#;
    let cases = [
        ("output", "__bennett_effect.address", Fault::EffectInRegion),
        ("quantum", "bq_alloc.address", Fault::QuantumInRegion),
        ("exit_run", "__bennett_exit.address", Fault::ExitInRegion),
        ("oom", "__bennett_out_of_memory.address", Fault::OutOfMemory),
        ("argument", "__bennett_bad_argument.address", Fault::BadArgument),
    ];
    for (label, program) in compile("primitive_pointer_budgets", c) {
        for (which, (caller, target, fault)) in cases.into_iter().enumerate() {
            let call = primitive_call_step(&program, caller, &[0], target);
            for budget in [call - 1, call, call + 1] {
                let context = format!("{label}: {caller}, indirect call at step {call}, budget {budget}");
                let expected = if budget < call { Fault::Budget } else { fault };
                let code = u128::from(expected.code());
                let which = which as u64;
                let want = reference(&program, &[which.into(), budget.into()], &[code], 0);
                assert_eq!(want.finish, Some(Finish::Returned(Some(code))), "{context}: reference result");
                let mut run = executor(&program, &[which, budget], 0);
                run.keep_apply_reports();
                run.run();
                let snapshot = run.snapshot();
                compare(&snapshot, &want, &context);
                assert_eq!(snapshot.classical.steps, want.steps, "{context}: controller steps");
                assert_eq!(snapshot.classical.memory, want.memory, "{context}: memory");
                let [report] = run.apply_reports() else { panic!("{context}: expected one apply report") };
                assert_eq!(want.apply_reports, [(*report, true)], "{context}: reference apply report");
                assert_eq!(report.callee, entry(&program, caller), "{context}: applied function");
                assert_eq!(report.inputs, 1, "{context}: inputs evaluated");
                assert_eq!(
                    (report.budget, report.largest, report.at_budget),
                    (budget, (budget >= call).then_some(call), u64::from(budget < call)),
                    "{context}"
                );
                println!("{context}: code {code}, largest {:?}, at budget {}", report.largest, report.at_budget);
            }
        }

        for (caller, target, fault) in [
            ("outer_oom", "__bennett_out_of_memory.address", Fault::OutOfMemory),
            ("outer_argument", "__bennett_bad_argument.address", Fault::BadArgument),
        ] {
            let call = primitive_call_step(&program, caller, &[], target);
            let callee = entry(&program, caller);
            for budget in [call - 1, call, call + 1] {
                let context = format!("{label}: {caller}, indirect call at step {call}, budget {budget}");
                let expected = if budget < call { Fault::Budget } else { fault };
                let mut want = Device::new(&program, callee, &[], budget);
                while want.finish.is_none() {
                    want.step(None);
                }
                assert_eq!(want.finish, Some(Finish::Faulted(expected)), "{context}: reference outcome");
                let opts = Options { budget: Some(budget), ..Options::default() };
                let mut run = Executor::new(&program, callee, &[], opts).expect("controller starts");
                run.run();
                let snapshot = run.snapshot();
                compare(&snapshot, &want, &context);
                assert_eq!(snapshot.classical.steps, want.steps, "{context}: completed steps");
                assert_eq!(snapshot.classical.steps, call - 1, "{context}: only the prefix completes");
                assert_eq!(snapshot.classical.frames.len(), 1, "{context}: caller's frame");
                println!("{context}: code {}, completed steps {}", expected.code(), want.steps);
            }
        }
    }
}
