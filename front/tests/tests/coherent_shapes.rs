//! Compare the marker frontend's held-byte and inferred-control programs with explicit handle applies.

use std::f64::consts::FRAC_1_SQRT_2;
use std::fmt;
use std::process::Command;

use bennett_emit::{ApplyMode, CompiledApply, CountingAlongside, GateCompiler, LowerControls};
use bennett_exec::{BlockOp, Executor, Outcome, SimulatedDevice, Snapshot};
use bennett_front_tests::{
    CLANG_FLAGS, CLANG_O2_FLAGS, MAX_CONFIGURATIONS, REGION_BUDGET, RUN_BUDGET, STACK_BYTES, c_dir, column, entry,
    front, lower, options, out_dir, registers, root,
};
use bennett_ir::{Inst, ValidModule};
use num_complex::Complex64;

const SEED: u64 = 1;
// Allow rounding from two Hadamards and the subtraction used to compare amplitudes.
const TOLERANCE: f64 = 4.0 * f64::EPSILON;

struct Shape {
    entry: &'static str,
    callee: &'static str,
    inputs: &'static [&'static str],
    output: Option<&'static str>,
    // Returned values and their amplitudes, with real entries even and imaginary entries odd (the S on input 0).
    values: &'static [u64],
    magnitude: f64,
}

const SHAPES: [Shape; 2] = [
    Shape {
        entry: "held_store",
        callee: "store_value",
        inputs: &["q"],
        output: None,
        values: &[4, 7],
        magnitude: FRAC_1_SQRT_2,
    },
    Shape {
        entry: "inferred_control",
        callee: "flip_if_both",
        inputs: &["a", "b"],
        output: Some("target"),
        values: &[0, 1, 2, 7],
        magnitude: 0.5,
    },
];

fn compile_handles(tag: &str, flags: &[&str], budgets: [&str; SHAPES.len()]) -> ValidModule {
    let bc = out_dir().join(format!("coherent_shapes_handles_{tag}.bc"));
    let bn = bc.with_extension("bn");
    let checked = |command: &mut Command| {
        let output = command.output().unwrap_or_else(|e| panic!("{command:?}: {e}"));
        assert!(output.status.success(), "{command:?}: {}", String::from_utf8_lossy(&output.stderr));
    };
    checked(
        Command::new(front().with_file_name("bennett-cc"))
            .args(flags)
            .args(SHAPES.iter().zip(budgets).map(|(shape, budget)| format!("-DBQ_BUDGET_{}={budget}", shape.callee)))
            .arg("-o")
            .arg(&bc)
            .arg(root().join("front/tests/handles/coherent_shapes.c")),
    );
    checked(
        Command::new(front())
            .arg(&bc)
            .arg("-o")
            .arg(&bn)
            .arg(format!("--region-budget={REGION_BUDGET}"))
            .arg(format!("--stack-bytes={STACK_BYTES}")),
    );
    bennett_ir::load(&std::fs::read_to_string(&bn).expect("device text")).expect("valid device program")
}

fn direct<'m>(module: &'m ValidModule, shape: &Shape) -> Executor<'m> {
    let mut executor = Executor::new(module, entry(module, shape.entry), &[], options(SEED)).expect("starts");
    executor.keep_apply_reports();
    executor
}

fn before_measurement<'m>(
    module: &ValidModule,
    executor: &mut Executor<'m>,
    mut step: impl FnMut(&mut Executor<'m>) -> Option<Outcome>,
) -> Snapshot {
    loop {
        let snapshot = executor.snapshot();
        let frame = snapshot.classical.frames.last().expect("a frame");
        let next = module.function(frame.func).block(frame.block).insts.get(frame.inst);
        if matches!(next, Some(Inst::Measure { .. } | Inst::MeasureSlice { .. })) {
            return snapshot;
        }
        assert_eq!(step(executor), None, "reaches its first measurement");
    }
}

fn check_state(snapshot: &Snapshot, columns: &[usize], shape: &Shape) {
    let mut got = Vec::new();
    for (config, amplitude) in &snapshot.quantum.amplitudes {
        for (column, &value) in config.iter().enumerate() {
            if !columns.contains(&column) {
                assert_eq!(value, 0, "{}: auxiliary column {column} in {config:?}", shape.entry);
            }
        }
        for &column in &columns[..shape.inputs.len()] {
            assert!(config[column] <= 1, "{}: input qubit column {column} in {config:?}", shape.entry);
        }
        let packed = columns.iter().enumerate().map(|(bit, &column)| config[column] << bit).sum::<u64>();
        got.push((packed, *amplitude));
    }
    got.sort_by_key(|&(packed, _)| packed);
    assert_eq!(got.iter().map(|&(packed, _)| packed).collect::<Vec<_>>(), shape.values, "{}", shape.entry);
    for (packed, amplitude) in got {
        let want =
            if packed & 1 == 0 { Complex64::new(shape.magnitude, 0.0) } else { Complex64::new(0.0, shape.magnitude) };
        assert!((amplitude - want).norm() <= TOLERANCE, "{}: {packed} has {amplitude}, expected {want}", shape.entry);
    }
}

struct Counts {
    controller_steps: u64,
    applied_steps: u64,
    toffolis: u128,
    scratch: u64,
    peak: u64,
}

impl fmt::Display for Counts {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            output,
            "{} controller + {} applied steps, {} Toffolis, {} scratch, {} peak",
            self.controller_steps, self.applied_steps, self.toffolis, self.scratch, self.peak
        )
    }
}

fn check(module: &ValidModule, shape: &Shape, handles: bool) -> Counts {
    let mut executor = direct(module, shape);
    let snapshot = before_measurement(module, &mut executor, Executor::step);
    let cells = &snapshot.quantum.cells;
    let columns = if handles {
        assert!(cells.is_empty(), "{}: no quantum cells", shape.entry);
        let live = &snapshot.classical.handles.1;
        assert_eq!(live.len(), shape.inputs.len() + 2, "{}: inputs, output and one fault register", shape.entry);
        // All these registers are at most a byte wide and each occupies one column. The head column is the
        // low 32 bits of the simulator's register id.
        live[..live.len() - 1].iter().map(|&(_, register, _)| register as u32 as usize).collect()
    } else {
        let registers = registers(module, shape.entry);
        let mut columns: Vec<_> = shape.inputs.iter().map(|name| column(&registers, name)).collect();
        let output = if let Some(name) = shape.output {
            assert!(cells.is_empty(), "{}: the target is a register", shape.entry);
            column(&registers, name)
        } else {
            let [(_, held)] = cells.as_slice() else { panic!("a single held byte, got {cells:?}") };
            *held
        };
        columns.push(output);
        columns
    };
    check_state(&snapshot, &columns, shape);
    let check_result = |outcome| match outcome {
        Outcome::Returned(Some(value)) => {
            assert!(u64::try_from(value).is_ok_and(|value| shape.values.contains(&value)), "{}: {value}", shape.entry);
        }
        other => panic!("{}: {other:?}", shape.entry),
    };
    check_result(executor.run());
    let stats = executor.stats();
    assert_eq!(stats.region_faults, 0, "{}", shape.entry);
    assert_eq!(stats.memory_qubit_bytes, 0, "{}: measurement clears the cell", shape.entry);

    let mut emitted = direct(module, shape);
    let mut compiler = GateCompiler::quiet(ApplyMode::Automatic);
    let snapshot = before_measurement(module, &mut emitted, |executor| executor.step_emitted(&mut compiler));
    check_state(&snapshot, &columns, shape);

    let mut device = LowerControls::new(CountingAlongside::new(SimulatedDevice::new(SEED, Some(MAX_CONFIGURATIONS))));
    let mut scratch = 0;
    let mut compiler = GateCompiler::new(ApplyMode::Automatic, |_: &str, compiled: &CompiledApply| {
        // Each compiled block allocates and releases scratch around its gates.
        let mut live = 0;
        for op in compiled.block.ops() {
            match op {
                BlockOp::Allocate(wires) => {
                    live += wires.end - wires.start;
                    scratch = scratch.max(live);
                }
                BlockOp::ReleaseZero(wires) => live -= wires.end - wires.start,
                BlockOp::Gate(_) => {}
            }
        }
        assert_eq!(live, 0, "{}: scratch cleared", shape.entry);
    });
    let run = Executor::run_on_with_apply(
        module,
        entry(module, shape.entry),
        &[],
        Some(RUN_BUDGET),
        &mut device,
        &mut compiler,
    )
    .expect("counted run starts");
    check_result(run.outcome);
    let circuit = device.inner().counts();
    Counts {
        controller_steps: stats.steps,
        applied_steps: stats.region_steps,
        toffolis: circuit.toffoli,
        scratch,
        peak: circuit.peak_qubits,
    }
}

#[test]
fn marker_shapes_and_explicit_applies_have_the_same_coherent_results() {
    for (level, flags) in [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)] {
        let marker = lower(&c_dir().join("coherent_shapes.c"), &format!("coherent_shapes_marker_{level}"), flags, &[]);
        let measuring = compile_handles(&format!("{level}_measuring"), flags, ["BQ_UNBOUNDED"; SHAPES.len()]);
        let budgets = SHAPES.each_ref().map(|shape| {
            let mut executor = direct(&measuring, shape);
            assert!(matches!(executor.run(), Outcome::Returned(Some(_))), "{}", shape.entry);
            let [report] = executor.apply_reports() else { panic!("{}: one explicit apply", shape.entry) };
            assert_eq!((report.inputs, report.at_budget), (shape.values.len() as u64, 0), "{}", shape.entry);
            report.largest.expect("a measured budget").to_string()
        });
        let handles = compile_handles(level, flags, budgets.each_ref().map(String::as_str));
        for (shape, budget) in SHAPES.iter().zip(&budgets) {
            let old = check(&marker, shape, false);
            let new = check(&handles, shape, true);
            println!("{level} {} (explicit budget {budget}): {old} | {new}", shape.entry);
        }
    }
}
