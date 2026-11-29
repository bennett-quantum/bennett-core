use bennett_exec::{Executor, Options, Outcome, Snapshot};
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, STACK_BYTES, entry, front, options, out_dir, write_c};
use bennett_ir::{GateKind, Inst, ValidModule};
use num_complex::Complex64;
use std::collections::BTreeMap;
use std::process::Command;

pub const PRELUDE: &str = r#"
#include "bq.h"
typedef unsigned __int128 packet;
#define NOINLINE __attribute__((noinline))
#define APPLY(fn, fault, image, fields) \
    bq_apply(fn, BUDGET, fault, &image, sizeof image, fields, sizeof fields / sizeof *fields, 0, 0)
#define X(r, bit) bq_gate(BQ_GATE_X, r, bit, 0, 0)
#define H(r, bit) bq_gate(BQ_GATE_H, r, bit, 0, 0)
#define Z(r, bit) bq_gate(BQ_GATE_Z, r, bit, 0, 0)
#define CX(c, cb, r, rb) bq_gate(BQ_GATE_X, r, rb, &(bq_bit){c, cb}, 1)
#define CZ(c, cb, r, rb) bq_gate(BQ_GATE_Z, r, rb, &(bq_bit){c, cb}, 1)
static inline bq_reg prepare(unsigned width, unsigned prep) {
    bq_reg q = bq_alloc(width);
    for (unsigned i = 0; i < width; ++i) {
        if (!prep) H(q, i);
        else if ((prep - 1) & (1u << i)) X(q, i);
    }
    return q;
}
static inline uint64_t read_register(bq_reg q) {
    return bq_measure(q, 0, bq_width(q));
}
static inline packet finish(bq_reg fault, packet result) {
    if (bq_fault_take(fault)) __bennett_bad_argument();
    return result;
}
"#;

pub const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
/// Agreement to this precision covers binary64 rounding after the few H gates and density products here.
pub const EPSILON: f64 = 1e-12;

fn checked(cmd: &mut Command) {
    let output = cmd.output().unwrap_or_else(|error| panic!("{cmd:?}: {error}"));
    assert!(output.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&output.stderr));
}

pub fn lower(name: &str, source: &str, flags: &[&str], extension: &str, budget: &str) -> String {
    let input = if extension == "c" {
        write_c(name, &format!("{PRELUDE}\n{source}"))
    } else {
        let path = out_dir().join(format!("{name}.{extension}"));
        std::fs::write(&path, source).expect("write input");
        path
    };
    let bitcode = out_dir().join(format!("{name}.bc"));
    let device = out_dir().join(format!("{name}.bn"));
    let mut driver = Command::new(front().with_file_name("bennett-cc"));
    driver.args(flags);
    if extension == "c" {
        driver.arg(format!("-DBUDGET={budget}"));
    }
    checked(driver.arg(&input).arg("-o").arg(&bitcode));
    checked(
        Command::new(front())
            .arg(&bitcode)
            .arg("-o")
            .arg(&device)
            .arg("--entry=entry")
            .arg(format!("--stack-bytes={STACK_BYTES}")),
    );
    std::fs::read_to_string(device).expect("read device program")
}

type Inputs = (u64, u64);
#[derive(Clone, Copy)]
pub struct Case {
    pub args: Inputs,
    pub packet: u128,
    pub release: (u64, u32),
    pub faults: u64,
}

pub const fn case(prep: u64, n: u64, packet: u128) -> Case {
    Case { args: (prep, n), packet, release: (0, 0), faults: 0 }
}

type State = BTreeMap<Vec<u64>, Complex64>;
/// Live register values, amplitude's sign, and which old value is traced out.
pub type StateRow = (Vec<u64>, f64, u64);
pub type Transform = fn(String) -> String;

pub struct Check<'a> {
    pub name: &'a str,
    pub source: &'a str,
    pub cases: &'a [Case],
    pub state: Option<(Inputs, Vec<StateRow>)>,
    pub release_weight: Option<f64>,
    pub run_budget: Option<u64>,
    pub controlled_x: Option<u64>,
    pub transform: Option<Transform>,
}

impl<'a> Check<'a> {
    pub fn new(name: &'a str, source: &'a str, cases: &'a [Case]) -> Self {
        Self {
            name,
            source,
            cases,
            state: None,
            release_weight: None,
            run_budget: None,
            controlled_x: None,
            transform: None,
        }
    }

    pub fn run(&self) {
        for (level, flags) in LEVELS {
            let context = format!("{}-{level}", self.name);
            let compile = |name: &str, budget: &str| {
                let mut text = lower(&format!("property-{context}-{name}"), self.source, flags, "c", budget);
                if let Some(transform) = self.transform {
                    text = transform(text);
                }
                bennett_ir::load(&text).unwrap_or_else(|error| panic!("{context}: {error}"))
            };
            let measuring = compile("measure", "BQ_UNBOUNDED");
            let mut maximum = None;
            for args in self.cases.iter().map(|case| case.args).chain(self.state.iter().map(|(args, _)| *args)) {
                let mut run = self.executor(&measuring, args);
                assert!(matches!(run.run(), Outcome::Returned(_)), "{context} {args:?}: {:?}", run.outcome());
                for report in run.apply_reports() {
                    assert_eq!(report.at_budget, 0, "{context}: {report:?}");
                    maximum = maximum.max(report.largest);
                }
            }
            // For a fixture with no applied work the measuring build already suffices.
            let tight = match maximum {
                Some(steps) => compile("tight", &format!("{steps}ULL")),
                None => measuring,
            };
            for case in self.cases {
                let mut run = self.executor(&tight, case.args);
                let outcome = run.run();
                let stats = run.stats();
                assert_eq!(outcome, Outcome::Returned(Some(case.packet)), "{context} {:?}", case.args);
                assert_eq!((stats.nonzero_releases, stats.leftover_qubits), case.release, "{context} {:?}", case.args);
                assert_eq!(stats.region_faults, case.faults, "{context} {:?}", case.args);
                assert!(run.apply_reports().iter().all(|r| r.at_budget == 0), "{context}: {:?}", run.apply_reports());
            }
            if let Some((args, expected)) = &self.state {
                let mut run = self.executor(&tight, *args);
                let mut controlled_x = 0;
                let snapshot = loop {
                    let snapshot = run.snapshot();
                    let frame = snapshot.classical.frames.last().expect("live frame");
                    let block = tight.function(frame.func).block(frame.block);
                    match block.insts.get(frame.inst) {
                        Some(Inst::MeasureSlice { .. }) => break snapshot,
                        Some(Inst::GateBy {
                            kind: GateKind::Gate(code),
                            controls: bennett_ir::Controls::List { count, .. },
                            ..
                        }) if operand(&snapshot, *code) == 1 && operand(&snapshot, *count) > 0 => controlled_x += 1,
                        _ => {}
                    }
                    assert!(run.step().is_none(), "{context}: stopped before the readout: {:?}", run.outcome());
                };
                assert_eq!(run.stats().region_faults, 0, "{context}: region fault before the readout");
                let has_trace = self.release_weight.is_some();
                let actual = state(&snapshot, has_trace);
                let expected = equal_state(expected, has_trace);
                assert_eq!(actual.len(), expected.len(), "{context}: {actual:?}");
                for (entry, expected) in expected {
                    let actual = actual.get(&entry).copied().unwrap_or_default();
                    assert!((actual - expected).norm() < EPSILON, "{context} {entry:?}: {actual} != {expected}");
                }
                if let Some(weight) = self.release_weight {
                    assert_eq!(run.stats().nonzero_releases, 1, "{context}");
                    assert!((run.stats().nonzero_release_weight - weight).abs() < EPSILON, "{context}");
                }
                if let Some(expected) = self.controlled_x {
                    assert_eq!(controlled_x, expected, "{context}: executed controlled X gates");
                }
            }
        }
    }

    fn executor<'m>(&self, module: &'m ValidModule, (prep, n): Inputs) -> Executor<'m> {
        let opts = Options { budget: self.run_budget.or(options(0).budget), ..options(0) };
        let mut run = Executor::new(module, entry(module, "entry"), &[prep, n], opts).expect("start");
        run.keep_apply_reports();
        run
    }
}

fn operand(snapshot: &Snapshot, operand: bennett_ir::Operand) -> u128 {
    match operand {
        bennett_ir::Operand::Const(value) => value.value(),
        bennett_ir::Operand::Slot(slot) => {
            let frame = snapshot.classical.frames.last().expect("live frame");
            snapshot.classical.slots[frame.base + slot.index()]
        }
    }
}

/// Trace out the bits of released registers by contracting only pairs with equal omitted bits.
/// Keys contain the live register values of the row followed by those of the column.
fn state(snapshot: &Snapshot, has_trace: bool) -> State {
    let ranges: Vec<Vec<u64>> = snapshot
        .classical
        .handles
        .1
        .iter()
        .map(|&(_, register, width)| {
            let head = register & u64::from(u32::MAX);
            (0..u64::from(width))
                .map(|i| {
                    let wire = (head << 32) | i;
                    let (wires, first) =
                        snapshot.quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("wire");
                    first + wire - wires.start
                })
                .collect()
        })
        .collect();
    assert!(snapshot.quantum.cells.is_empty(), "state fixture uses registers only");
    let rows: Vec<_> = snapshot
        .quantum
        .amplitudes
        .iter()
        .map(|(config, a)| {
            let mut omitted = config.clone();
            let live: Vec<u64> = ranges
                .iter()
                .map(|bits| {
                    bits.iter()
                        .enumerate()
                        .map(|(i, &bit)| {
                            let word = &mut omitted[(bit / 64) as usize];
                            let mask = 1 << (bit % 64);
                            let set = *word & mask != 0;
                            *word &= !mask;
                            u64::from(set) << i
                        })
                        .sum()
                })
                .collect();
            (omitted, live, *a)
        })
        .collect();
    if !has_trace {
        assert!(rows.iter().all(|(omitted, _, _)| omitted.iter().all(|&bits| bits == 0)));
        return rows.into_iter().map(|(_, live, a)| (live, a)).collect();
    }
    let mut result = State::new();
    for (omitted, row, a) in &rows {
        for (other, column, b) in &rows {
            if omitted == other {
                *result.entry([row.as_slice(), column.as_slice()].concat()).or_default() += *a * b.conj();
            }
        }
    }
    result.retain(|_, a| a.norm() > EPSILON);
    result
}

/// Expected equal-amplitude support, with an explicit sign and a label for the traced-out value.
fn equal_state(rows: &[StateRow], has_trace: bool) -> State {
    if !has_trace {
        let magnitude = (rows.len() as f64).sqrt().recip();
        return rows.iter().map(|(row, sign, _)| (row.clone(), Complex64::new(sign * magnitude, 0.0))).collect();
    }
    let mut result = State::new();
    for (row, sign, old) in rows {
        for (col, other_sign, other_old) in rows {
            if old == other_old {
                result.insert(
                    [row.as_slice(), col.as_slice()].concat(),
                    Complex64::new(sign * other_sign / rows.len() as f64, 0.0),
                );
            }
        }
    }
    result
}
