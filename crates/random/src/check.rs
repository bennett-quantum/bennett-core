//! Compile one program at several budgets and compare each circuit with direct evaluation on every input.

use std::cell::Cell;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

use bennett_emit::{ApplyMode, CompiledApply, Construction, compile_apply_with, compile_block_apply_with};
use bennett_exec::{
    ApplyCompiler, ApplyError, ApplyInput, Argument, BlockApplyInput, BlockOp, Executor, GateBlock, Options, Outcome,
    QuantumSnapshot, RunError, Wire,
};
use bennett_ir::{Fault, FixedGate, Gate, ValidModule};

use crate::generate::INPUT_QUBITS;

/// The steps of the run that measures a program. A program that loops longer is cut off here at every budget.
const CEILING: u64 = 72;

/// The modes every apply is compiled in.
pub const MODES: [ApplyMode; 2] = [ApplyMode::Automatic, ApplyMode::StepMachine];

thread_local! {
    static COMPILING: Cell<bool> = const { Cell::new(false) };
}

/// Whether this thread is inside the emitter, whose panics are findings and not the tool's own.
pub fn compiling() -> bool {
    COMPILING.get()
}

/// Where a circuit differs from direct evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The result wires, or the qubits of an *out* field.
    Result,
    /// The fault register.
    Fault,
    /// An argument, an *in* field or a control.
    Input,
    /// A scratch wire that is not zero again.
    Scratch,
}

/// The gates and scratch qubits of a circuit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Gates with no, one and two controls.
    pub gates: [u64; 3],
    /// Scratch qubits.
    pub scratch: u64,
}

/// What came of one circuit.
#[derive(Clone, Debug)]
pub enum Status {
    /// It agrees with direct evaluation on every input.
    Right(Counts, Construction),
    /// The emitter does not compile this program.
    Refused(String),
    /// The circuit is not what direct evaluation gives.
    Wrong(Part, String, Counts, Construction),
    /// The emitter panicked.
    Panicked(String),
}

/// One circuit of a program.
#[derive(Clone, Debug)]
pub struct Row {
    /// Steps given to the apply.
    pub budget: u64,
    /// The constructions allowed.
    pub mode: ApplyMode,
    /// The outcome of the check.
    pub status: Status,
}

/// The circuits of a program at one budget.
pub struct Checked {
    /// One row for each mode.
    pub rows: Vec<Row>,
    /// Inputs that ended with a result, with the fault `budget` and with another fault.
    pub ends: [usize; 3],
}

/// The wires of one resolved `apply`.
struct Interface {
    results: Vec<Wire>,
    fault: Vec<Wire>,
    inputs: Vec<Wire>,
    scratch_start: Wire,
}

/// Compiles the `apply` in every mode, checks each circuit and drops it. The run stops there.
struct Capture<'a, R> {
    direct: &'a QuantumSnapshot,
    budget: u64,
    replace: R,
    checked: Option<Checked>,
}

impl<R: Fn(&GateBlock) -> Option<GateBlock>> Capture<'_, R> {
    fn check_all(
        &mut self,
        interface: &Interface,
        compile: impl Fn(ApplyMode) -> Result<CompiledApply, ApplyError>,
    ) -> RunError {
        let truth = Truth::new(interface, self.direct);
        let rows = MODES
            .into_iter()
            .map(|mode| {
                COMPILING.set(true);
                let compiled = catch_unwind(AssertUnwindSafe(|| compile(mode)));
                COMPILING.set(false);
                let status = match compiled {
                    Err(panic) => {
                        let text = panic.downcast_ref::<String>().cloned();
                        Status::Panicked(
                            text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()))
                                .unwrap_or_else(|| "a panic without a message".to_owned()),
                        )
                    }
                    Ok(Err(error)) => Status::Refused(match error {
                        ApplyError::Unsupported { operation, route, .. } => format!("{operation}: needs {route}"),
                        error => error.to_string(),
                    }),
                    Ok(Ok(compiled)) => {
                        let block = (self.replace)(&compiled.block).unwrap_or(compiled.block);
                        match truth.check(&block, interface.scratch_start) {
                            Ok(()) => Status::Right(counts(&block), compiled.construction),
                            Err((part, text)) => Status::Wrong(part, text, counts(&block), compiled.construction),
                        }
                    }
                };
                Row { budget: self.budget, mode, status }
            })
            .collect();
        self.checked = Some(Checked { rows, ends: truth.ends() });
        RunError::Device("the circuits are checked")
    }
}

impl<R: Fn(&GateBlock) -> Option<GateBlock>> ApplyCompiler for Capture<'_, R> {
    fn compile(&mut self, input: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        let interface = Interface {
            results: input.out.clone().collect(),
            fault: input.fault.clone().collect(),
            inputs: input
                .args
                .iter()
                .flat_map(|arg| match arg {
                    Argument::Register(wires) => wires.clone(),
                    Argument::Value(_) => 0..0,
                })
                .collect(),
            scratch_start: input.scratch_start,
        };
        Err(self.check_all(&interface, |mode| compile_apply_with(input.clone(), mode)))
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let interface = Interface {
            results: input.outs.iter().flat_map(|field| field.wires.clone()).collect(),
            fault: input.fault.clone().collect(),
            inputs: input.ins.iter().flat_map(|field| field.wires.clone()).chain(input.controls.to_vec()).collect(),
            scratch_start: input.scratch_start,
        };
        Err(self.check_all(&interface, |mode| compile_block_apply_with(input.clone(), mode)))
    }
}

/// Inputs evaluated at once: every value of the inputs, with zero and with other destinations.
type Lanes = [u64; 8];
const LANES: usize = u64::BITS as usize * 8;
const HALF: usize = LANES / 2;

/// The states of the interface's wires before and after the `apply`, one state per lane.
struct Truth {
    wires: Vec<(Wire, Part)>,
    before: Vec<Lanes>,
    after: Vec<Lanes>,
    used: Lanes,
}

fn set(lanes: &mut Lanes, lane: usize, value: bool) {
    lanes[lane / 64] |= u64::from(value) << (lane % 64);
}

impl Truth {
    /// The final state of the direct run gives one configuration for each input. The destinations started
    /// at zero, so they hold what the circuit has to XOR into them.
    fn new(interface: &Interface, state: &QuantumSnapshot) -> Self {
        assert!(state.amplitudes.len() <= HALF, "at most {INPUT_QUBITS} input qubits");
        let parts =
            [(&interface.results, Part::Result), (&interface.fault, Part::Fault), (&interface.inputs, Part::Input)];
        let mut wires: Vec<(Wire, Part)> =
            parts.into_iter().flat_map(|(wires, part)| wires.iter().map(move |&wire| (wire, part))).collect();
        wires.sort_unstable_by_key(|&(wire, _)| wire);
        // An argument given twice and a field's qubit that is also a control are one wire.
        wires.dedup_by_key(|&mut (wire, _)| wire);
        let mut truth =
            Self { before: vec![[0; 8]; wires.len()], after: vec![[0; 8]; wires.len()], wires, used: [0; 8] };
        for lane in 0..state.amplitudes.len() {
            set(&mut truth.used, lane, true);
            set(&mut truth.used, HALF + lane, true);
        }
        for (index, &(wire, part)) in truth.wires.iter().enumerate() {
            let (run, first) = state.wires.iter().find(|(run, _)| run.contains(&wire)).expect("a live wire");
            let bit = first + (wire - run.start);
            for (lane, (config, _)) in state.amplitudes.iter().enumerate() {
                let value = config[(bit / 64) as usize] >> (bit % 64) & 1 == 1;
                // Every destination wire starts with its own mixture of zeros and ones.
                let start = part != Part::Input && (lane * 0x9e37 + index * 0x79b9).count_ones() % 2 == 1;
                for (lane, start) in
                    [(lane, part == Part::Input && value), (HALF + lane, start || part == Part::Input && value)]
                {
                    set(&mut truth.before[index], lane, start);
                    set(&mut truth.after[index], lane, if part == Part::Input { value } else { start ^ value });
                }
            }
        }
        truth
    }

    /// Run the circuit on every state.
    fn check(&self, block: &GateBlock, scratch_start: Wire) -> Result<(), (Part, String)> {
        let shape = |text: String| (Part::Scratch, text);
        let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(released)] = block.ops() else {
            return Err(shape("not one scratch lifetime".to_owned()));
        };
        if scratch != released || scratch.start < scratch_start {
            return Err(shape(format!("scratch {scratch:?}, released {released:?}")));
        }
        let index = |wire: Wire| {
            if scratch.contains(&wire) {
                return Ok(self.wires.len() + (wire - scratch.start) as usize);
            }
            self.wires
                .binary_search_by_key(&wire, |&(wire, _)| wire)
                .map_err(|_| shape(format!("a gate names wire {wire} outside the interface")))
        };
        let mut state = self.before.clone();
        state.resize(self.wires.len() + (scratch.end - scratch.start) as usize, [0; 8]);
        for op in gates {
            let BlockOp::Gate(gate) = op else { return Err(shape(format!("{op:?} is not a gate"))) };
            if gate.kind != Gate::Fixed(FixedGate::X) || gate.controls.len() > 2 {
                return Err(shape(format!("{gate:?} is not X, CNOT or Toffoli")));
            }
            let mut flip = [u64::MAX; 8];
            for (position, &control) in gate.controls.iter().enumerate() {
                if control == gate.target || gate.controls[..position].contains(&control) {
                    return Err(shape(format!("{gate:?} repeats a wire")));
                }
                let control = &state[index(control)?];
                flip.iter_mut().zip(control).for_each(|(flip, control)| *flip &= control);
            }
            state[index(gate.target)?].iter_mut().zip(flip).for_each(|(target, flip)| *target ^= flip);
        }
        for (position, actual) in state.iter().enumerate() {
            let expected = self.after.get(position).unwrap_or(&[0; 8]);
            let differs = |word: &usize| (actual[*word] ^ expected[*word]) & self.used[*word] != 0;
            let Some(word) = (0..8).find(differs) else { continue };
            let lane = word * 64 + ((actual[word] ^ expected[word]) & self.used[word]).trailing_zeros() as usize;
            let part = self.wires.get(position).map_or(Part::Scratch, |&(_, part)| part);
            let inputs: String = self
                .wires
                .iter()
                .zip(&self.before)
                .rev()
                .filter(|((_, part), _)| *part == Part::Input)
                .map(|(_, before)| if before[lane / 64] >> (lane % 64) & 1 == 1 { '1' } else { '0' })
                .collect();
            let within =
                |&(_, part): &(Wire, Part)| self.wires[..position].iter().filter(|&&(_, other)| other == part).count();
            let bit = self.wires.get(position).map_or_else(|| position - self.wires.len(), within);
            return Err((part, format!("bit {bit} differs for the input bits {inputs} (highest first)")));
        }
        Ok(())
    }
}

fn counts(block: &GateBlock) -> Counts {
    let mut counts = Counts::default();
    for op in block.ops() {
        if let BlockOp::Gate(gate) = op {
            counts.gates[gate.controls.len().min(2)] += 1;
        } else if let BlockOp::Allocate(Range { start, end }) = op {
            counts.scratch += end - start;
        }
    }
    counts
}

fn executor(module: &ValidModule, budget: u64) -> Result<Executor<'_>, String> {
    let main = module.function_named("main").ok_or("the program has no @main")?;
    let options = Options { machine_meaning: true, ..Options::default() };
    Executor::new(module, main, &[budget], options).map_err(|error| format!("@main cannot start: {error}"))
}

/// Budgets that cut every input off, some of them and none, from the program's own largest step count.
pub fn budgets(module: &ValidModule, number: u64) -> Result<Vec<u64>, String> {
    let mut run = executor(module, CEILING)?;
    run.keep_apply_reports();
    if !matches!(run.run(), Outcome::Returned(_)) {
        return Err(format!("@main ends with {:?}", run.outcome()));
    }
    let report = run.apply_reports().first().ok_or("@main reaches no apply")?;
    let mut budgets = if report.at_budget > 0 {
        vec![CEILING / 3, CEILING * 2 / 3, CEILING]
    } else {
        let largest = report.largest.unwrap_or(CEILING);
        let roomy = if largest < CEILING / 2 { largest + 9 } else { largest };
        vec![largest / 2, largest * 3 / 4, largest.saturating_sub(1), largest, roomy]
    };
    if number.is_multiple_of(3) {
        budgets.push(number / 3 % 17);
    }
    budgets.sort_unstable();
    budgets.dedup();
    Ok(budgets)
}

/// Compile the program's `apply` with this budget in every mode and check the circuits.
pub fn check(module: &ValidModule, budget: u64) -> Result<Checked, String> {
    check_with(module, budget, |_| None)
}

/// [`check`], with a chance to replace a circuit before it is checked.
pub fn check_with(
    module: &ValidModule,
    budget: u64,
    replace: impl Fn(&GateBlock) -> Option<GateBlock>,
) -> Result<Checked, String> {
    let mut direct = executor(module, budget)?;
    if !matches!(direct.run(), Outcome::Returned(_)) {
        return Err(format!("@main ends with {:?}", direct.outcome()));
    }
    let direct = direct.snapshot().quantum;
    let mut capture = Capture { direct: &direct, budget, replace, checked: None };
    executor(module, budget)?.run_emitted(&mut capture);
    capture.checked.ok_or_else(|| "no apply reached the compiler".to_owned())
}

impl Truth {
    fn ends(&self) -> [usize; 3] {
        let mut ends = [0; 3];
        for lane in (0..HALF).filter(|lane| self.used[lane / 64] >> (lane % 64) & 1 == 1) {
            let fault = self.wires.iter().zip(&self.after).filter(|((_, part), _)| *part == Part::Fault);
            let code: u64 =
                fault.enumerate().map(|(bit, (_, after))| (after[lane / 64] >> (lane % 64) & 1) << bit).sum();
            ends[if code == 0 {
                0
            } else if code == Fault::Budget.code() {
                1
            } else {
                2
            }] += 1;
        }
        ends
    }
}

#[cfg(test)]
mod tests {
    use bennett_exec::GateOp;

    use super::*;

    /// Returns, divides by zero and runs out of steps, each on some inputs.
    const PROGRAM: &str = "\
memory 1024
func @main(i64 %budget) {
entry:
    %x = qalloc 3
    h %x[0]
    h %x[1]
    h %x[2]
    %out = qalloc 4
    %fault = qalloc 5
    apply @f(%x) -> %out, %fault budget %budget
    ret
}
func @f(i3 %x) -> i4 {
entry:
    %w = zext i3 %x to i4
    %c = icmp ult i3 %x, 6
    br %c, short, long
short:
    %q = udiv i4 9, %w
    ret %q
long:
    %a = add i4 %w, 1
    %b = xor i4 %a, 5
    ret %b
}
";

    fn first(replace: impl Fn(&GateBlock) -> Option<GateBlock>) -> (Status, [usize; 3]) {
        let module = bennett_ir::load(PROGRAM).expect("a program");
        let mut checked = check_with(&module, 5, replace).expect("checked");
        (checked.rows.remove(0).status, checked.ends)
    }

    fn part(replace: impl Fn(&mut Vec<BlockOp>)) -> Option<Part> {
        let (status, _) = first(|block| {
            let mut ops = block.ops().to_vec();
            replace(&mut ops);
            Some(GateBlock::from_ops("changed", ops))
        });
        match status {
            Status::Wrong(part, ..) => Some(part),
            Status::Right(..) => None,
            other => panic!("{other:?}"),
        }
    }

    fn cnot(control: Wire, target: Wire) -> BlockOp {
        BlockOp::Gate(GateOp { kind: Gate::Fixed(FixedGate::X), target, controls: vec![control] })
    }

    /// The first wire of the program's `index`-th register: the argument, the result and the fault register.
    fn register(index: u64) -> Wire {
        index << u32::BITS
    }

    #[test]
    fn the_right_circuit_passes_and_the_ends_are_counted() {
        let (status, ends) = first(|_| None);
        assert!(matches!(status, Status::Right(..)), "{status:?}");
        assert_eq!(ends, [5, 2, 1]);
    }

    #[test]
    fn one_changed_gate_is_found_in_every_part() {
        let (Status::Right(counts, _), _) = first(|_| None) else { panic!("a right circuit") };
        let gates: u64 = counts.gates.iter().sum();
        // Both modes' circuits pass through here; the second can be the shorter one.
        let remove = |ops: &mut Vec<BlockOp>, index: usize| {
            if index + 1 < ops.len() {
                ops.remove(index);
            }
        };
        // Without one gate: the copy out gives a wrong result or fault, the others leave scratch behind too.
        let mut found: Vec<Part> = (1..=gates as usize).filter_map(|index| part(|ops| remove(ops, index))).collect();
        assert!(found.len() as u64 > gates / 2, "{} of {gates}", found.len());
        // One gate more, on an input.
        found.extend(part(|ops| ops.insert(1, cnot(register(0), register(0) + 1))));
        for expected in [Part::Result, Part::Fault, Part::Scratch, Part::Input] {
            assert!(found.contains(&expected), "{expected:?} not in {found:?}");
        }
    }

    #[test]
    fn destinations_that_start_at_one_are_checked() {
        // These read a destination, which is zero in a run that starts from zeros.
        assert_eq!(part(|ops| ops.insert(1, cnot(register(1), register(1) + 1))), Some(Part::Result));
        assert_eq!(part(|ops| ops.insert(1, cnot(register(2), register(2) + 1))), Some(Part::Fault));
    }

    #[test]
    fn a_broken_shape_is_refused() {
        assert!(part(|ops| drop(ops.pop())).is_some());
        assert!(part(|ops| ops.insert(1, cnot(register(0), register(7)))).is_some());
        assert!(part(|ops| ops.insert(1, cnot(register(0), register(0)))).is_some());
    }

    /// What the check says of the circuit after `replace`; it must be wrong.
    fn told(replace: impl Fn(&mut Vec<BlockOp>)) -> (Part, String) {
        let (status, _) = first(|block| {
            let mut ops = block.ops().to_vec();
            replace(&mut ops);
            Some(GateBlock::from_ops("changed", ops))
        });
        let Status::Wrong(part, text, ..) = status else { panic!("{status:?}") };
        (part, text)
    }

    fn gate(kind: FixedGate, controls: &[Wire], target: Wire) -> BlockOp {
        BlockOp::Gate(GateOp { kind: Gate::Fixed(kind), target, controls: controls.to_vec() })
    }

    #[test]
    fn a_wrong_circuit_is_reported_with_the_bit_and_the_first_input() {
        let (x, result, fault) = (register(0), register(1), register(2));
        // Every rule is broken after the circuit's own gates, so that nothing else goes wrong.
        let last = |op: BlockOp| told(|ops| ops.insert(ops.len() - 1, op.clone()));
        let says = |bit: u32, input: &str| format!("bit {bit} differs for the input bits {input} (highest first)");
        assert_eq!(last(gate(FixedGate::X, &[x + 2, x], result + 3)), (Part::Result, says(3, "101")));
        assert_eq!(last(gate(FixedGate::X, &[x + 1], fault + 4)), (Part::Fault, says(4, "010")));
        assert_eq!(last(gate(FixedGate::X, &[], x + 1)), (Part::Input, says(1, "000")));
        let (part, text) = told(|ops| {
            let BlockOp::Allocate(scratch) = ops[0].clone() else { panic!("scratch first") };
            ops.insert(ops.len() - 1, gate(FixedGate::X, &[x + 1, x], scratch.start + 1));
        });
        assert_eq!((part, text), (Part::Scratch, says(1, "011")));
    }

    #[test]
    fn each_broken_rule_of_the_shape_is_named() {
        let (x, result) = (register(0), register(1));
        let says = |replace: &dyn Fn(&mut Vec<BlockOp>), expected: &str| {
            let (part, text) = told(replace);
            assert_eq!(part, Part::Scratch, "{text}");
            assert!(text.contains(expected), "{text}");
        };
        let insert = |op: BlockOp| move |ops: &mut Vec<BlockOp>| ops.insert(1, op.clone());
        says(&insert(gate(FixedGate::Z, &[x], result)), "is not X, CNOT or Toffoli");
        says(&insert(gate(FixedGate::X, &[x, x + 1, x + 2], result)), "is not X, CNOT or Toffoli");
        says(&insert(gate(FixedGate::X, &[x, x], result)), "repeats a wire");
        says(&insert(gate(FixedGate::X, &[x, result], result)), "repeats a wire");
        says(&insert(gate(FixedGate::X, &[x, register(7)], result)), "outside the interface");
        says(&insert(gate(FixedGate::X, &[x], register(7))), "outside the interface");
        says(&insert(BlockOp::Allocate(register(8)..register(8) + 1)), "is not a gate");
        says(&|ops| drop(ops.remove(0)), "not one scratch lifetime");
        // Scratch that is not all released, and scratch over wires that are in use.
        let shift = |start: u64, end: u64| {
            move |ops: &mut Vec<BlockOp>| {
                let BlockOp::Allocate(scratch) = ops[0].clone() else { panic!("scratch first") };
                *ops.last_mut().expect("a release") = BlockOp::ReleaseZero(scratch.start..scratch.end + end);
                ops[0] = BlockOp::Allocate(scratch.start - start..scratch.end + end);
                if start > 0 {
                    *ops.last_mut().expect("a release") =
                        BlockOp::ReleaseZero(scratch.start - start..scratch.end + end);
                }
            }
        };
        says(&shift(1, 0), "released");
        says(&|ops| ops[0] = BlockOp::Allocate(register(9)..register(9) + 1), "released");
        // More scratch than the gates use is no error.
        assert_eq!(part(shift(0, 70)), None);
    }

    #[test]
    fn gates_and_scratch_are_counted_by_kind() {
        let ops = [
            BlockOp::Allocate(10..17),
            gate(FixedGate::X, &[], 0),
            gate(FixedGate::X, &[1], 0),
            gate(FixedGate::X, &[1], 0),
            gate(FixedGate::X, &[1, 2], 0),
            gate(FixedGate::X, &[1, 2], 0),
            gate(FixedGate::X, &[1, 2], 0),
            BlockOp::ReleaseZero(10..17),
        ];
        assert_eq!(counts(&GateBlock::from_ops("counted", ops)), Counts { gates: [1, 2, 3], scratch: 7 });
    }

    #[test]
    fn the_budgets_cut_off_all_some_and_no_inputs() {
        let module = |text: &str| bennett_ir::load(text).unwrap_or_else(|error| panic!("{error}"));
        let ends = |text: &str| {
            let module = module(text);
            budgets(&module, 1)
                .expect("budgets")
                .into_iter()
                .map(|budget| (budget, check(&module, budget).expect("checked").ends))
                .collect::<Vec<_>>()
        };
        assert_eq!(budgets(&module(PROGRAM), 1), Ok(vec![3, 4, 5, 6, 15]));
        assert_eq!(budgets(&module(PROGRAM), 36), Ok(vec![3, 4, 5, 6, 12, 15]));
        assert_eq!(ends(PROGRAM), [(3, [0, 8, 0]), (4, [0, 7, 1]), (5, [5, 2, 1]), (6, [7, 0, 1]), (15, [7, 0, 1])]);
        let endless = PROGRAM.replace("    ret %b\n", "    br long\n");
        assert_eq!(budgets(&module(&endless), 1), Ok(vec![24, 48, 72]));
        let without = PROGRAM.replace("    apply @f(%x) -> %out, %fault budget %budget\n", "");
        assert_eq!(budgets(&module(&without), 1), Err("@main reaches no apply".to_owned()));
        assert!(check(&module(&without), 9).is_err());
    }

    #[test]
    fn a_panic_and_a_refusal_of_the_emitter_are_told_apart() {
        let module = bennett_ir::load(PROGRAM).expect("a program");
        let mut direct = executor(&module, 9).expect("an executor");
        assert!(matches!(direct.run(), Outcome::Returned(_)));
        let direct = direct.snapshot().quantum;
        let interface = Interface {
            results: (register(1)..register(1) + 4).collect(),
            fault: (register(2)..register(2) + 5).collect(),
            inputs: (register(0)..register(0) + 3).collect(),
            scratch_start: register(3),
        };
        let mut capture = Capture { direct: &direct, budget: 9, replace: |_: &GateBlock| None, checked: None };
        assert!(!compiling());
        capture.check_all(&interface, |mode| {
            assert!(compiling());
            if mode == ApplyMode::Automatic { panic!("number {}", 7) } else { panic!("plain") }
        });
        assert!(!compiling());
        let rows = capture.checked.expect("rows").rows;
        let texts: Vec<String> = rows
            .into_iter()
            .map(|row| match row.status {
                Status::Panicked(text) => text,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(texts, ["number 7", "plain"]);
    }

    #[test]
    fn the_fields_and_the_controls_of_an_apply_to_a_block_are_checked() {
        let text = (0..200)
            .map(|number| crate::generate::program(5, number))
            .find(|text| text.contains("ctrl list(1400, 2)"))
            .expect("a program with two controls");
        let module = bennett_ir::load(&text).expect("a program");
        let budget = budgets(&module, 1).expect("budgets")[0];
        assert!(
            check(&module, budget).expect("checked").rows.iter().all(|row| matches!(row.status, Status::Right(..)))
        );
        // The control register is the last one before the fault register.
        let handles = text.lines().filter(|line| line.contains("= qalloc")).count() as u64;
        let control = register(handles - 2);
        let checked = check_with(&module, budget, |block| {
            let mut ops = block.ops().to_vec();
            ops.insert(ops.len() - 1, gate(FixedGate::X, &[], control));
            Some(GateBlock::from_ops("changed", ops))
        })
        .expect("checked");
        assert!(checked.rows.iter().all(|row| matches!(row.status, Status::Wrong(Part::Input, ..))), "{text}");
    }
}
