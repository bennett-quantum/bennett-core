//! Handle-interface checks for private byte updates, release, control loops and applied C.
#[path = "handles_port_c/arithmetic.rs"]
mod arithmetic;
#[path = "handles_port_c/memory.rs"]
mod memory;
#[path = "handles_port_c/retained.rs"]
mod retained;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use bennett_exec::{ApplyReport, Executor, Outcome, Snapshot, Stats};
use bennett_front_tests::{
    CLANG_FLAGS, CLANG_O2_FLAGS, REGION_BUDGET, STACK_BYTES, entry, front, options, out_dir, root,
};
use bennett_ir::{Inst, ValidModule};
use num_complex::Complex64 as C;

// The deepest preparations here use eight Hadamards. Allow accumulated rounding
// in the gate operations and, for density matrices, the products of amplitudes.
const TOLERANCE: f64 = 64.0 * f64::EPSILON;
const S: f64 = std::f64::consts::FRAC_1_SQRT_2;
const UNBOUNDED: u64 = u64::MAX;
const FAULT_BITS: u32 = 5;

type Basis = Vec<u64>;
type State = BTreeMap<Basis, C>;

fn source(name: &str) -> PathBuf {
    root().join(format!("front/tests/handles/port_c_{name}.c"))
}

fn output(command: &mut Command) -> String {
    let result = command.output().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(result.status.success(), "{command:?}:\n{}", String::from_utf8_lossy(&result.stderr));
    String::from_utf8(result.stdout).expect("UTF-8 tool output")
}

fn modules(name: &str, tag: &str, extra: &[&str]) -> Vec<(&'static str, String, ValidModule)> {
    [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)]
        .into_iter()
        .map(|(level, flags)| {
            let bc = out_dir().join(format!("port_c_{name}_{tag}_{level}.bc"));
            let bn = bc.with_extension("bn");
            output(
                Command::new(front().with_file_name("bennett-cc"))
                    .args(flags)
                    .args(extra)
                    .arg("-o")
                    .arg(&bc)
                    .arg(source(name)),
            );
            output(
                Command::new(front())
                    .arg(bc)
                    .arg("-o")
                    .arg(&bn)
                    .arg(format!("--region-budget={REGION_BUDGET}"))
                    .arg(format!("--stack-bytes={STACK_BYTES}")),
            );
            let text = std::fs::read_to_string(bn).expect("device text");
            let module = bennett_ir::load(&text).expect("valid device program");
            (level, text, module)
        })
        .collect()
}

fn start<'m>(module: &'m ValidModule, name: &str, budget: u64, args: &[u64], seed: u64) -> Executor<'m> {
    let args: Vec<_> = [budget].into_iter().chain(args.iter().copied()).collect();
    let mut executor = Executor::new(module, entry(module, name), &args, options(seed))
        .unwrap_or_else(|e| panic!("{name}{args:?}: {e}"));
    executor.keep_apply_reports();
    executor
}

fn before_measurement(
    module: &ValidModule,
    name: &str,
    budget: u64,
    args: &[u64],
    seed: u64,
    ordinal: usize,
) -> (Snapshot, Stats, Vec<ApplyReport>) {
    let mut executor = start(module, name, budget, args, seed);
    let mut seen = 0;
    loop {
        let snapshot = executor.snapshot();
        let frame = snapshot.classical.frames.last().expect("live frame");
        if matches!(
            module.function(frame.func).block(frame.block).insts.get(frame.inst),
            Some(Inst::MeasureSlice { .. } | Inst::Measure { .. })
        ) {
            if seen == ordinal {
                return (snapshot, executor.stats(), executor.apply_reports().to_vec());
            }
            seen += 1;
        }
        assert_eq!(executor.step(), None, "@{name}{args:?}, before measurement {ordinal}");
    }
}

fn run_at(module: &ValidModule, name: &str, budget: u64, args: &[u64], seed: u64) -> (u128, Stats) {
    let mut executor = start(module, name, budget, args, seed);
    let Outcome::Returned(Some(value)) = executor.run() else {
        panic!("@{name}{args:?}, seed {seed}: {:?}", executor.outcome());
    };
    for report in executor.apply_reports() {
        assert_eq!(report.at_budget, 0, "@{name}{args:?}: {report:?}");
    }
    (value, executor.stats())
}

fn run(module: &ValidModule, name: &str, args: &[u64], seed: u64) -> (u128, Stats) {
    run_at(module, name, UNBOUNDED, args, seed)
}

fn rows(snapshot: &Snapshot, widths: &[u32]) -> Vec<(Basis, Basis, C)> {
    let quantum = &snapshot.quantum;
    assert!(quantum.cells.is_empty(), "ordinary C memory");
    let handles = &snapshot.classical.handles.1;
    assert_eq!(handles.iter().map(|entry| entry.2).collect::<Vec<_>>(), widths);
    let locations: Vec<Vec<_>> = handles
        .iter()
        .map(|&(_, register, width)| {
            let head = register & u64::from(u32::MAX);
            (0..u64::from(width))
                .map(|i| {
                    let wire = (head << 32) | i;
                    let (range, base) =
                        quantum.wires.iter().find(|(range, _)| range.contains(&wire)).expect("live wire");
                    let column_bit = base + (wire - range.start);
                    (column_bit as usize / u64::BITS as usize, 1 << (column_bit % u64::BITS as u64))
                })
                .collect()
        })
        .collect();

    quantum
        .amplitudes
        .iter()
        .map(|(basis, amp)| {
            let mut released = basis.clone();
            let live = locations
                .iter()
                .map(|bits| {
                    bits.iter()
                        .enumerate()
                        .map(|(i, &(col, mask))| {
                            released[col] &= !mask;
                            u64::from(basis[col] & mask != 0) << i
                        })
                        .sum()
                })
                .collect();
            (live, released, *amp)
        })
        .collect()
}

fn pure(snapshot: &Snapshot, widths: &[u32]) -> State {
    rows(snapshot, widths)
        .into_iter()
        .map(|(live, released, amp)| {
            assert!(released.iter().all(|&v| v == 0), "nonzero released qubits");
            (live, amp)
        })
        .collect()
}

fn density<K: Ord + Clone, H: Eq>(rows: &[(K, H, C)]) -> BTreeMap<(K, K), C> {
    let mut reduced = BTreeMap::new();
    for (left, hidden_left, a) in rows {
        for (right, hidden_right, b) in rows {
            if hidden_left == hidden_right {
                *reduced.entry((left.clone(), right.clone())).or_default() += a * b.conj();
            }
        }
    }
    reduced
}

fn assert_complex<K: Ord + std::fmt::Debug>(actual: &BTreeMap<K, C>, expected: &BTreeMap<K, C>, context: &str) {
    for key in actual.keys().chain(expected.keys()) {
        let a = actual.get(key).copied().unwrap_or_default();
        let b = expected.get(key).copied().unwrap_or_default();
        assert!((a - b).norm() <= TOLERANCE, "{context}: {key:?}: got {a}, expected {b}");
    }
}

fn assert_values(module: &ValidModule, name: &str, args: &[u64], seeds: std::ops::Range<u64>, values: &[u128]) {
    let found: std::collections::BTreeSet<_> = seeds.map(|seed| run(module, name, args, seed).0).collect();
    assert_eq!(found, values.iter().copied().collect(), "@{name}{args:?}");
}
