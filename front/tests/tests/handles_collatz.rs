//! Collatz through the gate emitter in the handle interface (`front/tests/handles/collatz.c`): the step count of
//! an 8-bit value applied (`bq_apply`, private block) to a register in uniform superposition, compiled by
//! `bennett-cc` and `bennett-front` at `-O0` and `-O2`. At each budget the test checks the emitted circuit three
//! ways:
//! - the state after the `apply`, amplitude by amplitude, against the device's direct evaluation of it;
//! - bit by bit on all 256 inputs with a zero and a patterned destination (the preserved input, the XOR of the
//!   step count or the budget's fault code, the cleared scratch), against the outputs the direct evaluation gave;
//! - its construction, asserted as it is today: the step machine (definite control for a budget that ends every
//!   input before its first choice). The old form's program (an applied call of the
//!   marker interface, `emitted_collatz.rs`) got saved decisions; the emitter takes saved decisions only for an
//!   applied function without memory, and an `apply` to a block always has memory (the block). That is a cost
//!   debt, not a wrong result: the circuits agree with the direct evaluation on every input. A change of the
//!   construction fails here, so that the test is updated with the new row.
//!
//! The budgets are measured, not guessed: `collatz_one` applies the function to one definite value with an
//! unbounded budget, and the device's step report gives that input's step count.

#[path = "../../../crates/exec/tests/support/tolerance.rs"]
mod tolerance;

#[allow(dead_code)] // The shared runner also provides sampling and destination exhaustion.
#[path = "../../../crates/emit/tests/support/bits.rs"]
mod bits;

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;
use std::process::Command;

use bennett_emit::{
    ApplyMode, BlockApplyInput, CompiledApply, Construction, CountingDevice, Counts, compile_block_apply_with,
};
use bennett_exec::{
    ApplyCompiler, ApplyInput, BlockOp, Device, Executor, GateBlock, GateOp, Options, Outcome, RunError, Snapshot, Wire,
};
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, REGION_BUDGET, STACK_BYTES, front, out_dir, root};
use bennett_ir::{Fault, ValidModule};

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
const INPUT_BITS: u64 = 8;
const INPUTS: u64 = 1 << INPUT_BITS;
const OUTPUT_BITS: u64 = 8;
const FAULT_BITS: u64 = Fault::CODE_WIDTH.bits() as u64;
/// The isolated layout: input, output, fault, then scratch.
const INTERFACE: u64 = INPUT_BITS + OUTPUT_BITS + FAULT_BITS;

/// Per level: the longest return in steps, and the circuit's one-qubit, two-qubit and Toffoli gates, peak qubits
/// (with the 21 interface qubits) and depth at that budget (measured).
const LONGEST: [(&str, u64, [u128; 5]); 2] = [
    ("O0", 1_153, [7_720, 136_223, 150_974, 62_193, 99_217]),
    ("O2", 1_151, [8_224, 133_355, 145_304, 60_879, 99_089]),
];

/// Compiles `collatz.c` through `bennett-cc` and `bennett-front` at one level.
fn compile(level: &str, flags: &[&str]) -> ValidModule {
    let source = root().join("front/tests/handles/collatz.c");
    let tag = format!("handles_collatz_{level}");
    let bitcode = out_dir().join(format!("{tag}.bc"));
    let device = out_dir().join(format!("{tag}.bn"));
    let run = |command: &mut Command| {
        let output = command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"));
        assert!(output.status.success(), "{command:?}:\n{}", String::from_utf8_lossy(&output.stderr));
    };
    run(Command::new(front().with_file_name("bennett-cc")).args(flags).arg("-o").arg(&bitcode).arg(source));
    run(Command::new(front())
        .arg(&bitcode)
        .arg("-o")
        .arg(&device)
        .arg(format!("--region-budget={REGION_BUDGET}"))
        .arg(format!("--stack-bytes={STACK_BYTES}")));
    load(&device, &tag)
}

fn load(device: &Path, tag: &str) -> ValidModule {
    let text = std::fs::read_to_string(device).unwrap_or_else(|e| panic!("cannot read {device:?}: {e}"));
    bennett_ir::load(&text).unwrap_or_else(|e| panic!("{tag}: invalid device program: {e}"))
}

fn start<'m>(module: &'m ValidModule, name: &str, args: &[u64]) -> Executor<'m> {
    let entry = module.function_named(name).unwrap_or_else(|| panic!("@{name}"));
    let mut executor = Executor::new(module, entry, args, Options::default()).expect("starts");
    executor.keep_apply_reports();
    executor
}

/// The steps the applied function takes on the definite input `x`, from the device's step report.
fn steps_of(module: &ValidModule, x: u64) -> u64 {
    let mut executor = start(module, "collatz_one", &[x, u64::MAX]);
    assert_eq!(executor.run(), Outcome::Returned(Some(0)), "x = {x}");
    let [report] = executor.apply_reports() else { panic!("one apply") };
    assert_eq!((report.inputs, report.at_budget), (1, 0), "x = {x}: {report:?}");
    report.largest.expect("a count")
}

/// The wires of the `apply`: input field, output field, fault register, first scratch wire.
#[derive(Clone, Debug)]
struct Interface {
    input: Range<Wire>,
    output: Range<Wire>,
    fault: Range<Wire>,
    scratch_start: Wire,
}

impl Interface {
    /// The isolated-layout wires of a scratch range (an empty one starts the isolated scratch).
    fn isolated_range(&self, wires: &Range<Wire>) -> Range<Wire> {
        if wires.is_empty() {
            INTERFACE..INTERFACE
        } else {
            self.isolated(wires.start)..self.isolated(wires.end - 1) + 1
        }
    }

    /// The isolated-layout wire of a device wire.
    fn isolated(&self, wire: Wire) -> Wire {
        if self.input.contains(&wire) {
            wire - self.input.start
        } else if self.output.contains(&wire) {
            INPUT_BITS + (wire - self.output.start)
        } else if self.fault.contains(&wire) {
            INPUT_BITS + OUTPUT_BITS + (wire - self.fault.start)
        } else if wire >= self.scratch_start {
            INTERFACE + (wire - self.scratch_start)
        } else {
            panic!("device wire {wire} is outside the apply's interface")
        }
    }
}

/// The gate emitter, keeping the circuit it compiled and the interface it compiled for.
#[derive(Default)]
struct Capture {
    compiled: Vec<(CompiledApply, Interface)>,
}

impl ApplyCompiler for Capture {
    fn compile(&mut self, _: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        Err(RunError::Device("collatz applies only to a block"))
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let ([input_field], [output_field]) = (input.ins, input.outs) else { panic!("one in and one out field") };
        let interface = Interface {
            input: input_field.wires.clone(),
            output: output_field.wires.clone(),
            fault: input.fault.clone(),
            scratch_start: input.scratch_start,
        };
        let compiled = compile_block_apply_with(input, ApplyMode::Automatic)?;
        let block = compiled.block.clone();
        self.compiled.push((compiled, interface));
        Ok(block)
    }
}

/// The value of `wires` in one basis configuration of the snapshot.
fn value(snapshot: &Snapshot, config: &[u64], wires: &Range<Wire>) -> u128 {
    let column = |wire: Wire| {
        let (bound, first) = snapshot.quantum.wires.iter().find(|(w, _)| w.contains(&wire)).expect("bound wire");
        first + (wire - bound.start)
    };
    wires
        .clone()
        .enumerate()
        .map(|(i, wire)| u128::from(config[(column(wire) / 64) as usize] >> (column(wire) % 64) & 1) << i)
        .sum()
}

/// The circuit at `budget` on all 256 inputs: against the direct evaluation, then bit by bit. Returns it in the
/// isolated layout.
fn check_budget(module: &ValidModule, budget: u64) -> (CompiledApply, GateBlock) {
    let mut direct = start(module, "collatz_superposed", &[budget]);
    let mut emitted = start(module, "collatz_superposed", &[budget]);
    let mut capture = Capture::default();
    assert_eq!(direct.run(), Outcome::Returned(Some(0)), "B={budget}");
    assert_eq!(emitted.run_emitted(&mut capture), Outcome::Returned(Some(0)), "B={budget}");
    let (expected, actual) = (direct.snapshot(), emitted.snapshot());
    let error = actual.quantum.distance(&expected.quantum).expect("same registers");
    // The circuit implements a basis permutation on the same prepared inputs.
    assert_eq!(error, 0.0, "B={budget}: amplitude error {error:e}");
    let [(compiled, interface)] = <[_; 1]>::try_from(capture.compiled).expect("one compiled apply");
    assert!(
        // Definite only for a budget that ends every input before its first qubit-dependent choice.
        matches!(compiled.construction, Construction::StepMachine { .. } | Construction::Definite),
        "B={budget}: {}: {}",
        compiled.construction,
        compiled.reason
    );
    // The outputs of the direct evaluation, per input: the step count, or the budget's fault code above it.
    let mut outputs = vec![None; INPUTS as usize];
    let weight = 1.0 / INPUTS as f64;
    let relative_error = 2.0 * tolerance::hadamard_preparation(INPUT_BITS as usize) + tolerance::operations(1);
    for (config, amplitude) in &expected.quantum.amplitudes {
        assert!((amplitude.norm_sqr() - weight).abs() <= weight * relative_error, "B={budget}: {config:?} {amplitude}");
        let x = value(&expected, config, &interface.input) as usize;
        let y = value(&expected, config, &interface.output) | value(&expected, config, &interface.fault) << OUTPUT_BITS;
        assert!(outputs[x].replace(y).is_none(), "B={budget}: input {x} twice");
    }
    let outputs: Vec<u128> = outputs.into_iter().map(|y| y.expect("every input")).collect();
    let block = compiled.block.clone();
    let isolated = GateBlock::from_ops(
        block.name(),
        block.ops().iter().map(|op| match op {
            BlockOp::Allocate(w) => BlockOp::Allocate(interface.isolated_range(w)),
            BlockOp::ReleaseZero(w) => BlockOp::ReleaseZero(interface.isolated_range(w)),
            BlockOp::Gate(gate) => BlockOp::Gate(GateOp {
                kind: gate.kind,
                target: interface.isolated(gate.target),
                controls: gate.controls.iter().map(|&w| interface.isolated(w)).collect(),
            }),
        }),
    );
    let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(released)] = isolated.ops() else {
        panic!("B={budget}: one scratch lifetime");
    };
    assert_eq!((scratch, scratch.start), (released, INTERFACE), "B={budget}");
    let gates: Vec<GateOp> = gates
        .iter()
        .map(|op| match op {
            BlockOp::Gate(gate) => gate.clone(),
            BlockOp::Allocate(_) | BlockOp::ReleaseZero(_) => panic!("B={budget}: a second scratch lifetime"),
        })
        .collect();
    let layout = bits::Layout {
        x: INPUT_BITS as usize,
        y: (OUTPUT_BITS + FAULT_BITS) as usize,
        scratch: (scratch.end - scratch.start) as usize,
    };
    let states = (0..u128::from(INPUTS)).flat_map(|x| [(x, 0), (x, 0x15a5)]);
    bits::check_states(&gates, layout, states, |x| outputs[x as usize]).unwrap_or_else(|e| panic!("B={budget}: {e}"));
    (compiled, isolated)
}

/// The circuit alone in the isolated layout: gates, peak qubits (21 interface qubits and the scratch) and depth.
fn counts(isolated: &GateBlock) -> Counts {
    let mut counter = CountingDevice::default();
    counter.allocate(0..INTERFACE).expect("interface");
    counter.call(isolated).expect("native gates");
    counter.counts()
}

/// Around the return of input 2 (one budget short of it, at it, one over it), at both levels: the emitted
/// circuit agrees with the direct evaluation on every input.
#[test]
fn collatz_in_handle_form_agrees_with_direct_evaluation() {
    for (level, flags) in LEVELS {
        let module = compile(level, flags);
        let steps = steps_of(&module, 2);
        for budget in [steps - 1, steps, steps + 1] {
            let (compiled, _) = check_budget(&module, budget);
            println!("{level} B={budget}: {}", compiled.construction);
            assert!(matches!(compiled.construction, Construction::StepMachine { .. }), "{level} B={budget}");
        }
    }
}

/// Every distinct return budget: one short of, at, and one over each input's return, and zero, and one update
/// beyond the longest return; at the longest return the counts are asserted (`LONGEST`). The old form's row at its
/// longest return (`B = 1,150`, saved decisions): 14,152 one-qubit, 36,875 two-qubit, 20,252 Toffolis, peak 15,327,
/// depth 7,001. A step machine's circuit grows with the budget, so the old check that a budget one update beyond
/// the last return gives the same circuit does not hold and is replaced by the check of that budget's circuit.
#[test]
#[ignore = "sweeps all distinct return budgets over all 256 inputs at both levels"]
fn collatz_in_handle_form_budget_sweep_and_counts() {
    for (level, flags) in LEVELS {
        let module = compile(level, flags);
        let steps: Vec<u64> = (0..INPUTS).map(|x| steps_of(&module, x)).collect();
        let longest = *steps.iter().max().expect("inputs");
        // One update: 2 takes one, 4 two.
        let update = steps[4] - steps[2];
        let budgets: BTreeSet<u64> = steps.iter().flat_map(|&s| [s - 1, s, s + 1]).chain([0]).collect();
        println!("{level}: {} budgets, longest return {longest} steps, one update {update} steps", budgets.len());
        let (compiled, isolated) = check_budget(&module, longest);
        let c = counts(&isolated);
        println!("{level} B={longest}, {}: {c:?}", compiled.construction);
        let row = [c.one_qubit, c.two_qubit, c.toffoli, u128::from(c.peak_qubits), c.depth];
        let expected = LONGEST.iter().find(|(l, ..)| *l == level).expect("a row");
        assert_eq!((longest, row), (expected.1, expected.2), "{level}: the counts at the longest return");
        for budget in budgets.into_iter().chain([longest + update]).filter(|&b| b != longest) {
            check_budget(&module, budget);
        }
    }
}
