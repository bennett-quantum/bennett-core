//! Clearing scratch by measurement (`docs/design/emitter.md`, "Clearing by measurement"): the state is the one the
//! undone circuit leaves, with its phases, for every outcome of the measurements.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use bennett_emit::{
    ApplyMode, CountingAlongside, CountingDevice, Counts, GateCompiler, LowerControls, clear_by_measurement,
};
use bennett_exec::{
    BlockOp, ClearByMeasurement, Device, Executor, GateBlock, GateOp, Options, Outcome, RunError, SimulatedDevice,
    StartError, Wire,
};
use bennett_ir::{FixedGate, Gate, ValidModule, load};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

type Amplitude = [f64; 2];

/// A state vector that carries out each command as written, H and projection included, with the outcomes of the
/// clearings given.
#[derive(Default)]
struct StateVector {
    places: HashMap<Wire, u32>,
    amplitudes: BTreeMap<u64, Amplitude>,
    /// The outcome of the n-th clearing is `forced[n % forced.len()]`.
    forced: Vec<bool>,
    clearings: usize,
    outcomes: HashMap<Wire, bool>,
}

impl StateVector {
    fn new(forced: Vec<bool>) -> Self {
        Self { amplitudes: BTreeMap::from([(0, [1.0, 0.0])]), forced, ..Self::default() }
    }

    fn mask(&self, wires: &[Wire]) -> u64 {
        wires.iter().map(|wire| 1 << self.places[wire]).sum()
    }

    /// Multiplies by `phase` where all of `wires` are 1.
    fn phase(&mut self, wires: &[Wire], [re, im]: Amplitude) {
        let mask = self.mask(wires);
        for (state, amplitude) in &mut self.amplitudes {
            if state & mask == mask {
                *amplitude = [amplitude[0] * re - amplitude[1] * im, amplitude[0] * im + amplitude[1] * re];
            }
        }
    }

    fn weight(&self) -> f64 {
        self.amplitudes.values().map(|[re, im]| re * re + im * im).sum()
    }

    /// The largest difference of an amplitude, phases included.
    fn distance(&self, other: &Self) -> f64 {
        let at = |state: &Self, key| state.amplitudes.get(key).copied().unwrap_or_default();
        self.amplitudes
            .keys()
            .chain(other.amplitudes.keys())
            .map(|key| {
                let ([a, b], [c, d]) = (at(self, key), at(other, key));
                (a - c).hypot(b - d)
            })
            .fold(0.0, f64::max)
    }
}

impl Device for StateVector {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        for wire in wires {
            let place = (0..64).find(|place| !self.places.values().any(|used| used == place)).expect("64 qubits");
            assert!(self.places.insert(wire, place).is_none(), "wire {wire} is live");
        }
        Ok(())
    }

    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        let (controls, target) = (self.mask(gate.controls), self.mask(&[gate.target]));
        let half = std::f64::consts::FRAC_1_SQRT_2;
        match gate.kind {
            Gate::Fixed(FixedGate::X) => {
                self.amplitudes = std::mem::take(&mut self.amplitudes)
                    .into_iter()
                    .map(|(state, amplitude)| {
                        (if state & controls == controls { state ^ target } else { state }, amplitude)
                    })
                    .collect();
            }
            Gate::Fixed(FixedGate::H) => {
                let mut next = BTreeMap::<u64, Amplitude>::new();
                for (state, [re, im]) in std::mem::take(&mut self.amplitudes) {
                    let sum = |next: &mut BTreeMap<u64, Amplitude>, key, factor: f64| {
                        let entry = next.entry(key).or_default();
                        *entry = [entry[0] + factor * re, entry[1] + factor * im];
                    };
                    if state & controls != controls {
                        sum(&mut next, state, 1.0);
                        continue;
                    }
                    sum(&mut next, state & !target, half);
                    sum(&mut next, state | target, if state & target == 0 { half } else { -half });
                }
                next.retain(|_, [re, im]| re.hypot(*im) > 1e-14);
                self.amplitudes = next;
            }
            Gate::Fixed(kind) => {
                let phase = match kind {
                    FixedGate::Z => [-1.0, 0.0],
                    FixedGate::S => [0.0, 1.0],
                    FixedGate::T => [half, half],
                    _ => panic!("no test uses {kind:?}"),
                };
                let wires: Vec<Wire> = gate.controls.iter().copied().chain([gate.target]).collect();
                self.phase(&wires, phase);
            }
            Gate::Rotate(..) => panic!("no test rotates"),
        }
        Ok(())
    }

    fn measure(&mut self, _: Wire) -> Result<bool, RunError> {
        panic!("a clearing is no measurement of the program")
    }

    fn discard(&mut self, _: Range<Wire>) -> Result<(), RunError> {
        panic!("the circuits discard nothing")
    }

    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        let mask = self.mask(&wires.clone().collect::<Vec<_>>());
        assert!(self.amplitudes.keys().all(|state| state & mask == 0), "released scratch holds 0");
        wires.for_each(|wire| assert!(self.places.remove(&wire).is_some()));
        Ok(())
    }

    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        Some(self)
    }
}

impl ClearByMeasurement for StateVector {
    fn clear(&mut self, wire: Wire) -> Result<(), RunError> {
        let h = GateOp { kind: Gate::Fixed(FixedGate::H), target: wire, controls: &[][..] };
        self.gate(h)?;
        let one = self.forced[self.clearings % self.forced.len()];
        self.clearings += 1;
        let mask = self.mask(&[wire]);
        let before = self.weight();
        self.amplitudes.retain(|state, _| (state & mask != 0) == one);
        // Both outcomes have probability one half whatever the state is, so the outcome reveals nothing.
        let probability = self.weight() / before;
        assert!((probability - 0.5).abs() < 1e-12, "outcome {one} has probability {probability}");
        let scale = probability.sqrt().recip();
        self.amplitudes = std::mem::take(&mut self.amplitudes)
            .into_iter()
            .map(|(state, [re, im])| (state & !mask, [re * scale, im * scale]))
            .collect();
        self.outcomes.insert(wire, one);
        Ok(())
    }

    fn correct_phase(&mut self, cleared: Wire, controls: &[Wire]) -> Result<(), RunError> {
        if self.outcomes[&cleared] {
            self.phase(controls, [-1.0, 0.0]);
        }
        Ok(())
    }
}

const X: Gate = Gate::Fixed(FixedGate::X);

fn x(target: Wire, controls: &[Wire]) -> GateOp {
    GateOp { kind: X, target, controls: controls.to_vec() }
}

const IN: Range<Wire> = 0..3;
const OUT: Range<Wire> = 3..5;
/// Entangled with the inputs and never touched by the circuit: the rest of the program.
const REST: Wire = 5;
const SCRATCH: Range<Wire> = 6..11;

fn block(gates: impl IntoIterator<Item = GateOp>) -> GateBlock {
    let ops = gates.into_iter().map(BlockOp::Gate);
    GateBlock::from_ops(
        "circuit",
        [BlockOp::Allocate(SCRATCH)].into_iter().chain(ops).chain([BlockOp::ReleaseZero(SCRATCH)]),
    )
}

/// The state after `block` acted on inputs, outputs and a spectator in an entangled state with complex phases.
fn after(block: &GateBlock, forced: Vec<bool>) -> StateVector {
    let mut state = StateVector::new(forced);
    state.allocate(0..REST + 1).expect("interface");
    let mut gate = |kind, target, controls: &[Wire]| {
        state.gate(GateOp { kind: Gate::Fixed(kind), target, controls }).expect("gate");
    };
    (0..REST).for_each(|wire| gate(FixedGate::H, wire, &[]));
    gate(FixedGate::T, 0, &[]);
    gate(FixedGate::S, 1, &[2]);
    gate(FixedGate::T, 2, &[0]);
    gate(FixedGate::T, 3, &[1]);
    gate(FixedGate::S, 4, &[]);
    gate(FixedGate::X, REST, &[0, 1]);
    gate(FixedGate::H, REST, &[2]);
    state.call(block).expect("circuit");
    state
}

/// Every outcome 0, every outcome 1, each single 1, and random outcomes.
fn patterns(clearings: usize, rng: &mut impl Rng) -> Vec<Vec<bool>> {
    let mut patterns = vec![vec![false; clearings.max(1)], vec![true; clearings.max(1)]];
    patterns.extend((0..clearings).map(|one| (0..clearings).map(|index| index == one).collect()));
    patterns.extend((0..4).map(|_| (0..clearings.max(1)).map(|_| rng.random()).collect()));
    patterns
}

/// A random computation that writes scratch in place and flips inputs for a while, a copy, and the inverse, with
/// local computations undone in between.
fn random_circuit(rng: &mut impl Rng) -> Vec<GateOp> {
    let mut wires: Vec<Wire> = IN.chain(SCRATCH).collect();
    let mut pick = |rng: &mut dyn rand::RngCore, count: usize, not: Option<Wire>| -> Vec<Wire> {
        for index in (1..wires.len()).rev() {
            wires.swap(index, rng.random_range(0..=index));
        }
        wires.iter().copied().filter(|&wire| Some(wire) != not).take(count).collect()
    };
    let mut gates = Vec::new();
    for _ in 0..rng.random_range(2..7) {
        let start = gates.len();
        for _ in 0..rng.random_range(1..4) {
            let target = rng.random_range(SCRATCH);
            let controls = rng.random_range(0..3);
            gates.push(x(target, &pick(rng, controls, Some(target))));
        }
        if rng.random_bool(0.3) {
            gates.insert(start, x(rng.random_range(IN), &[]));
        }
        if rng.random_bool(0.5) {
            let undo: Vec<_> = gates[start..].iter().rev().cloned().collect();
            let target = rng.random_range(SCRATCH);
            let source = pick(rng, 1, Some(target));
            // Undone exactly only if the copy changes no wire that the local computation used.
            if !undo.iter().any(|gate| gate.target == target || gate.controls.contains(&target)) {
                gates.push(x(target, &source));
                gates.extend(undo);
            }
        }
    }
    let inverse: Vec<_> = gates.iter().rev().cloned().collect();
    for target in OUT {
        gates.push(x(target, &pick(rng, 2, None)));
    }
    gates.extend(inverse);
    gates
}

fn clearings(block: &GateBlock) -> usize {
    block.ops().iter().filter(|op| matches!(op, BlockOp::Clear(_))).count()
}

fn toffolis(block: &GateBlock) -> usize {
    block.ops().iter().filter(|op| matches!(op, BlockOp::Gate(gate) if gate.controls.len() == 2)).count()
}

#[test]
fn the_state_is_the_undone_circuits_for_every_outcome() {
    let mut rng = ChaCha8Rng::seed_from_u64(1);
    let (mut measured, mut dropped) = (0, 0);
    for case in 0..200 {
        let undone = block(random_circuit(&mut rng));
        let cleared = clear_by_measurement(undone.clone()).expect("a compiled circuit's form");
        assert!(toffolis(&cleared) + clearings(&cleared) <= toffolis(&undone), "case {case}");
        measured += clearings(&cleared);
        let expected = after(&undone, vec![false]);
        for pattern in patterns(clearings(&cleared), &mut rng) {
            let actual = after(&cleared, pattern.clone());
            assert!(actual.distance(&expected) < 1e-12, "case {case}, outcomes {pattern:?}");
        }
        // Without any one correction, the outcomes that are all 1 leave a sign on some input.
        for (index, op) in cleared.ops().iter().enumerate() {
            let BlockOp::CorrectPhase { .. } = op else { continue };
            let mut ops = cleared.ops().to_vec();
            ops.remove(index);
            let wrong = after(&GateBlock::from_ops("wrong", ops), vec![true]);
            // Where the product is 0 on every input the correction does nothing.
            dropped += usize::from(wrong.distance(&expected) > 1e-3);
        }
    }
    assert!(measured > 300, "{measured} clearings");
    assert!(dropped > 300, "{dropped} corrections matter");
}

/// The gates of a cleared circuit, one word each.
fn sketch(gates: Vec<GateOp>) -> Vec<String> {
    let cleared = clear_by_measurement(block(gates)).expect("valid circuit");
    let ops = cleared.ops();
    ops[1..ops.len() - 1]
        .iter()
        .map(|op| match op {
            BlockOp::Gate(gate) => format!("x {} {:?}", gate.target, gate.controls),
            BlockOp::Clear(wire) => format!("clear {wire}"),
            BlockOp::CorrectPhase { cleared, controls } => format!("fix {cleared} {controls:?}"),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_run_needs_no_read_between_its_writes_and_a_wire_that_returns_to_zero() {
    let kept = |gates: &[GateOp]| gates.iter().map(|gate| format!("x {} {:?}", gate.target, gate.controls)).collect();
    // One clearing for all the writes, whatever their number and order of controls; an X leaves a global sign.
    let compute = [x(6, &[0, 1]), x(6, &[2]), x(6, &[]), x(3, &[6])];
    let all = [compute.to_vec(), vec![x(6, &[]), x(6, &[2]), x(6, &[1, 0])]].concat();
    let expected: Vec<String> = kept(&compute);
    let fixes = ["clear 6", "fix 6 [2]", "fix 6 [1, 0]", "fix 6 []"].map(str::to_owned);
    assert_eq!(sketch(all), [expected, fixes.to_vec()].concat());
    // The wire is read between the two writes that undo it: only the second write is a run.
    let read = [x(6, &[0, 1]), x(7, &[6, 2]), x(6, &[0]), x(3, &[6]), x(6, &[0]), x(4, &[6]), x(6, &[1, 0])];
    assert_eq!(sketch(read.to_vec())[6..], ["clear 6", "fix 6 [1, 0]"]);
    // A control changed since the write, so the wire does not return to zero.
    let changed = [x(6, &[0, 1]), x(3, &[6]), x(0, &[]), x(6, &[0, 1]), x(0, &[])];
    assert_eq!(sketch(changed.to_vec()), kept(&changed) as Vec<String>);
    // Changed and changed back.
    let restored = [x(6, &[0, 1]), x(3, &[6]), x(0, &[]), x(0, &[]), x(6, &[0, 1])];
    assert_eq!(sketch(restored.to_vec())[4..], ["clear 6", "fix 6 [0, 1]"]);
    // No Toffoli is saved, and an output is not scratch.
    for gates in [[x(6, &[0]), x(3, &[6]), x(6, &[0])], [x(3, &[0, 1]), x(6, &[]), x(3, &[0, 1])]] {
        assert_eq!(sketch(gates.to_vec()), kept(&gates) as Vec<String>);
    }
}

#[test]
fn only_a_circuit_in_one_scratch_lifetime_is_cleared() {
    let h = GateOp { kind: Gate::Fixed(FixedGate::H), target: 6, controls: vec![] };
    let twice = [BlockOp::Allocate(SCRATCH), BlockOp::Allocate(11..12), BlockOp::ReleaseZero(SCRATCH)];
    for wrong in [block([h]), block([x(6, &[0, 1, 2])]), GateBlock::from_ops("two", twice), GateBlock::new("none", [])]
    {
        assert!(matches!(clear_by_measurement(wrong), Err(RunError::Device(_))));
    }
}

/// Lowering a gate with many controls clears its ladder too, on the whole state and inside a block.
#[test]
fn lowered_controls_are_cleared_by_measurement() {
    let gate = |kind| GateOp { kind: Gate::Fixed(kind), target: 4, controls: vec![0, 1, 2, 3] };
    let program = GateBlock::new("controlled", [gate(FixedGate::H), gate(FixedGate::T)]);
    let mut prepare = Vec::new();
    for wire in 0..5 {
        prepare.push(GateOp { kind: Gate::Fixed(FixedGate::H), target: wire, controls: vec![] });
        prepare.push(GateOp { kind: Gate::Fixed(FixedGate::T), target: wire, controls: vec![] });
    }
    let run = |device: &mut dyn Device, as_block: bool| {
        device.allocate(0..5).expect("five qubits");
        prepare.iter().for_each(|gate| device.gate(gate.borrowed()).expect("prepared"));
        if as_block {
            device.repeat(&program, 2).expect("block");
        } else {
            (0..2).for_each(|_| program.ops().iter().for_each(|op| op.send(device).expect("gate")));
        }
    };
    let mut expected = StateVector::new(vec![false]);
    run(&mut expected, false);
    // Four gates with three rungs each.
    let forced = [vec![false], vec![true], vec![true, false, false], vec![false, true, true, false, true]];
    for (forced, as_block) in forced.into_iter().flat_map(|forced| [(forced.clone(), false), (forced, true)]) {
        let mut device = LowerControls::new(StateVector::new(forced)).clearing_by_measurement().expect("allowed");
        run(&mut device, as_block);
        assert_eq!(device.inner().clearings, 12);
        assert!(device.inner().distance(&expected) < 1e-12);
    }
    let count = |device: LowerControls<CountingDevice>| {
        let mut device = device;
        run(&mut device, true);
        device.inner().counts()
    };
    let undone = count(LowerControls::new(CountingDevice::default()));
    let cleared = count(LowerControls::new(CountingDevice::default()).clearing_by_measurement().expect("allowed"));
    assert_eq!((undone.toffoli, undone.clearings, undone.conditional_cz), (24, 0, 0));
    assert_eq!((cleared.toffoli, cleared.clearings, cleared.conditional_cz), (12, 12, 12));
}

/// A device that carries out gates and does not allow clearing by measurement.
#[derive(Default)]
struct NoClearing {
    commands: usize,
}

impl Device for NoClearing {
    fn allocate(&mut self, _: Range<Wire>) -> Result<(), RunError> {
        self.commands += 1;
        Ok(())
    }
    fn gate(&mut self, _: GateOp<&[Wire]>) -> Result<(), RunError> {
        self.commands += 1;
        Ok(())
    }
    fn measure(&mut self, _: Wire) -> Result<bool, RunError> {
        self.commands += 1;
        Ok(false)
    }
    fn discard(&mut self, _: Range<Wire>) -> Result<(), RunError> {
        self.commands += 1;
        Ok(())
    }
    fn release_zero(&mut self, _: Range<Wire>) -> Result<(), RunError> {
        self.commands += 1;
        Ok(())
    }
    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        None
    }
}

/// Two applies in superposition, three measurements and a branch on one of them.
fn program() -> ValidModule {
    load(
        "memory 1024
func @f(i4 %x) -> i4 {
entry:
    %square = mul i4 %x, %x
    %more = icmp ugt i4 %square, 5
    br %more, large, small
large:
    %shifted = add i4 %square, %x
    ret %shifted
small:
    ret %x
}
func @main() -> i64 {
entry:
    %x = qalloc 4
    h %x[0]
    h %x[1]
    h %x[2]
    h %x[3]
    %out = qalloc 4
    %fault = qalloc 5
    apply @f(%x) -> %out, %fault budget 20
    h %x[1]
    %low = measure i64 %out[0, 2]
    apply @f(%x) -> %out, %fault budget 20
    h %x[2]
    %high = measure i64 %out[0, 4]
    %rest = measure i64 %x[0, 4]
    %a = shl i64 %low, 8
    %b = shl i64 %high, 4
    %ab = or i64 %a, %b
    %all = or i64 %ab, %rest
    ret %all
}
",
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

const SEEDS: Range<u64> = 0..40;

fn compiler(clearing: bool) -> impl bennett_exec::ApplyCompiler {
    let compiler = GateCompiler::quiet(ApplyMode::Automatic);
    if clearing { compiler.clearing_by_measurement() } else { compiler }
}

/// The program's measurements give the same results for the same seed with and without clearing, on the simulator
/// and on a device behind the interface, and are the only ones reported.
#[test]
fn clearing_does_not_move_the_programs_measurements() {
    let module = program();
    let main = module.function_named("main").expect("main");
    let mut results = std::collections::BTreeSet::new();
    for seed in SEEDS {
        let simulated = |clearing| {
            let options = Options { seed, ..Options::default() };
            let mut executor = Executor::new(&module, main, &[], options).expect("start");
            let outcome = executor.run_emitted(&mut compiler(clearing));
            (outcome, executor.snapshot())
        };
        let device = |clearing| {
            let device = CountingAlongside::new(SimulatedDevice::new(seed, None));
            let mut device = LowerControls::new(device);
            if clearing {
                device = device.clearing_by_measurement().expect("allowed");
            }
            let run = Executor::run_on_with_apply(&module, main, &[], None, &mut device, &mut compiler(clearing));
            (run.expect("start").outcome, device.inner().outcomes().to_vec(), device.inner().counts())
        };
        let (expected, state) = simulated(false);
        assert_eq!(simulated(true), (expected, state), "seed {seed}");
        let (undone, bits, gates) = device(false);
        let (cleared, cleared_bits, clearing) = device(true);
        assert_eq!((undone, cleared), (expected, expected), "seed {seed}");
        assert_eq!((&cleared_bits, bits.len()), (&bits, 10), "seed {seed}");
        assert_eq!(gates.clearings, 0);
        assert!(clearing.clearings > 20 && clearing.toffoli < gates.toffoli, "{gates:?} {clearing:?}");
        // A summary of the block and the commands one by one give the same counts, depth included.
        let mut counter = LowerControls::new(CountingDevice::new(bits.into_iter()));
        let run = Executor::run_on_with_apply(&module, main, &[], None, &mut counter, &mut compiler(true));
        assert_eq!((run.expect("start").outcome, counter.inner().counts()), (expected, clearing));
        results.insert(format!("{expected:?}"));
    }
    assert!(results.len() > 10, "the seeds reach different results");
}

#[test]
fn a_run_with_clearings_is_undone() {
    let text = "memory 64
func @f(i4 %x) -> i4 {
entry:
    %y = mul i4 %x, %x
    ret %y
}
func @main() {
entry:
    %x = qalloc 4
    h %x[0]
    h %x[1]
    h %x[3]
    t %x[1]
    %out = qalloc 4
    %fault = qalloc 5
    apply @f(%x) -> %out, %fault budget 9
    h %x[0]
    apply @f(%x) -> %out, %fault budget 9
    ret
}
";
    let module = load(text).unwrap_or_else(|error| panic!("{error}"));
    let main = module.function_named("main").expect("main");
    let options = Options { reversible: true, seed: 5, ..Options::default() };
    let mut executor = Executor::new(&module, main, &[], options).expect("start");
    let entry = executor.snapshot();
    assert_eq!(executor.run_emitted(&mut compiler(true)), Outcome::Returned(None));
    executor.reverse().expect("a clearing does not stop reversal");
    let back = executor.snapshot();
    assert_eq!(back.classical, entry.classical);
    assert!(back.quantum.distance(&entry.quantum).expect("the same registers") < 1e-12);
}

#[test]
fn a_device_that_does_not_allow_it_is_refused_before_any_command() {
    let module = program();
    let main = module.function_named("main").expect("main");
    let mut device = NoClearing::default();
    let refused = Executor::run_on_with_apply(&module, main, &[], None, &mut device, &mut compiler(true));
    assert_eq!(refused.expect_err("refused"), StartError::ClearingNotAllowed);
    assert_eq!(device.commands, 0);
    Executor::run_on_with_apply(&module, main, &[], None, &mut device, &mut compiler(false))
        .expect("the undone circuit");
    assert!(device.commands > 0);
    assert!(matches!(
        LowerControls::new(NoClearing::default()).clearing_by_measurement(),
        Err(RunError::ClearingNotAllowed)
    ));
    let mut alongside = CountingAlongside::new(NoClearing::default());
    assert!(alongside.clearing().is_none());
    assert!(LowerControls::new(NoClearing::default()).clearing().is_none());
    // Sent by hand, the clearing itself is refused.
    for op in [BlockOp::Clear(0), BlockOp::CorrectPhase { cleared: 0, controls: vec![] }] {
        assert_eq!(op.send(&mut alongside), Err(RunError::ClearingNotAllowed));
    }
}

/// Runs `@f` on one qubit with a circuit made of `ops`, by a compiler that says it clears by measurement or one that
/// says nothing about it.
fn hand_made(ops: Vec<BlockOp>, clears: bool) -> Outcome {
    struct Fixed(Vec<BlockOp>);
    struct Silent(Fixed);
    impl bennett_exec::ApplyCompiler for Silent {
        fn compile(&mut self, input: bennett_exec::ApplyInput<'_>) -> Result<GateBlock, RunError> {
            self.0.compile(input)
        }
    }
    impl bennett_exec::ApplyCompiler for Fixed {
        fn clears_by_measurement(&self) -> bool {
            true
        }
        fn compile(&mut self, input: bennett_exec::ApplyInput<'_>) -> Result<GateBlock, RunError> {
            // Wire 0 is the argument, 1 the output, 10 and 11 scratch.
            let place = |wire: Wire| match wire {
                0 => match &input.args[0] {
                    bennett_exec::Argument::Register(wires) => wires.start,
                    bennett_exec::Argument::Value(_) => panic!("a register"),
                },
                1 => input.out.start,
                wire => input.scratch_start + (wire - 10),
            };
            let scratch = input.scratch_start..input.scratch_start + 2;
            let ops = self.0.iter().map(|op| match op {
                BlockOp::Gate(gate) => BlockOp::Gate(GateOp {
                    kind: gate.kind,
                    target: place(gate.target),
                    controls: gate.controls.iter().copied().map(place).collect(),
                }),
                BlockOp::Clear(wire) => BlockOp::Clear(place(*wire)),
                BlockOp::CorrectPhase { cleared, controls } => BlockOp::CorrectPhase {
                    cleared: place(*cleared),
                    controls: controls.iter().copied().map(place).collect(),
                },
                other => panic!("{other:?}"),
            });
            let lifetime = [BlockOp::Allocate(scratch.clone()), BlockOp::ReleaseZero(scratch)];
            let [allocate, release] = lifetime;
            Ok(GateBlock::from_ops("by hand", [allocate].into_iter().chain(ops).chain([release])))
        }
    }
    let module = load(
        "memory 64
func @f(i1 %x) -> i1 {
entry:
    ret %x
}
func @main() {
entry:
    %x = qalloc 1
    h %x[0]
    %out = qalloc 1
    %fault = qalloc 5
    apply @f(%x) -> %out, %fault budget 3
    ret
}
",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    // The outcomes of the first clearing differ between these seeds.
    let mut outcomes = (0..16).map(|seed| {
        let options = Options { seed, ..Options::default() };
        let main = module.function_named("main").expect("main");
        let mut executor = Executor::new(&module, main, &[], options).expect("start");
        let compiler = Fixed(ops.clone());
        if clears { executor.run_emitted(&mut { compiler }) } else { executor.run_emitted(&mut Silent(compiler)) }
    });
    let first = outcomes.next().expect("one run");
    outcomes.fold(first, |worst, outcome| if worst == Outcome::Returned(None) { outcome } else { worst })
}

/// The simulator refuses circuits that would measure what they may not, or leave a sign.
#[test]
fn the_simulator_checks_each_clearing() {
    let gate = |target, controls: &[Wire]| BlockOp::Gate(x(target, controls));
    let fix = |cleared, controls: &[Wire]| BlockOp::CorrectPhase { cleared, controls: controls.to_vec() };
    let copy = [gate(10, &[0]), gate(1, &[10])];
    let with = |rest: &[BlockOp]| [&copy[..], rest].concat();
    let right = with(&[BlockOp::Clear(10), fix(10, &[0])]);
    assert_eq!(hand_made(right.clone(), true), Outcome::Returned(None));
    // Two clearings open at once: each leaves a sign where the qubit is 1, and both signs together are none.
    let both = [gate(11, &[0]), BlockOp::Clear(10), BlockOp::Clear(11), fix(10, &[0]), fix(11, &[0])];
    assert_eq!(hand_made(with(&both), true), Outcome::Returned(None));
    let stopped = |ops: Vec<BlockOp>, clears, part: &str| {
        let Outcome::Stopped(error) = hand_made(ops, clears) else { panic!("not refused: {part}") };
        assert!(error.to_string().contains(part), "{error}");
    };
    stopped(right, false, "not asked to do");
    stopped(with(&[BlockOp::Clear(10)]), true, "left a sign");
    stopped(with(&[BlockOp::Clear(10), fix(10, &[0]), fix(10, &[])]), true, "left a sign");
    stopped(with(&[BlockOp::Clear(1), fix(1, &[0])]), true, "not its scratch");
    stopped(with(&[BlockOp::Clear(0)]), true, "not its scratch");
    stopped(with(&[fix(10, &[0]), gate(10, &[0])]), true, "invalid phase correction");
    let reused = [BlockOp::Clear(10), gate(11, &[10]), fix(10, &[0]), gate(11, &[10])];
    stopped(with(&reused), true, "invalid phase correction");
    stopped(with(&[BlockOp::Clear(10), fix(10, &[0, 0])]), true, "repeats a wire");
    stopped(with(&[BlockOp::Clear(10), fix(10, &[0, 1, 11])]), true, "invalid phase correction");
    let other = |kind| BlockOp::Gate(GateOp { kind: Gate::Fixed(kind), target: 11, controls: vec![0] });
    stopped(vec![other(FixedGate::Z)], true, "requires X, CNOT and Toffoli");
    stopped(vec![gate(11, &[0, 1, 10])], true, "requires X, CNOT and Toffoli");
}

/// The simulated device measures any qubit in the X basis, not only scratch of a compiled circuit: |+> gives 0 and
/// |-> gives 1, every time.
#[test]
fn the_simulated_device_measures_in_the_x_basis() {
    for seed in 0..20 {
        for minus in [false, true] {
            let mut device = SimulatedDevice::new(seed, None);
            device.allocate(0..2).expect("two qubits");
            let gate = |kind, target| GateOp { kind: Gate::Fixed(kind), target, controls: &[][..] };
            if minus {
                device.gate(gate(FixedGate::X, 0)).expect("x");
            }
            device.gate(gate(FixedGate::H, 0)).expect("h");
            // The sign of a correction shows on a qubit in |+>, turned back by H.
            device.gate(gate(FixedGate::H, 1)).expect("h");
            let clearing = device.clearing().expect("allowed");
            clearing.clear(0).expect("cleared");
            clearing.correct_phase(0, &[1]).expect("corrected");
            device.gate(gate(FixedGate::H, 1)).expect("h");
            assert_eq!(device.configurations(), 1);
            assert_eq!(device.measure(0), Ok(false));
            assert_eq!(device.measure(1), Ok(minus));
        }
    }
    let mut device = SimulatedDevice::new(0, None);
    device.allocate(0..1).expect("one qubit");
    let clearing = device.clearing().expect("allowed");
    assert!(clearing.correct_phase(0, &[]).is_err(), "nothing was cleared");
    assert!(clearing.clear(7).is_err(), "not allocated");
}

/// The layers of a clearing: the H is a gate on the cleared wire, and a correction follows it and its own operands.
/// Corrections of one clearing on different wires share a layer.
#[test]
fn a_correction_is_layered_after_its_measurement_and_its_operands() {
    let ops = [
        BlockOp::Allocate(4..6),
        BlockOp::Gate(x(4, &[0, 1])),
        BlockOp::Clear(4),
        BlockOp::CorrectPhase { cleared: 4, controls: vec![0, 1] },
        BlockOp::CorrectPhase { cleared: 4, controls: vec![2] },
        BlockOp::CorrectPhase { cleared: 4, controls: vec![] },
        BlockOp::Gate(x(5, &[2])),
        BlockOp::Gate(x(5, &[2])),
        BlockOp::ReleaseZero(4..6),
    ];
    let expected = Counts {
        two_qubit: 2,
        toffoli: 1,
        clearings: 1,
        conditional_z: 1,
        conditional_cz: 1,
        // Toffoli, H, Z, and the two CNOTs on the wire of the Z.
        depth: 5,
        peak_qubits: 6,
        zero_released_qubits: 2,
        ..Counts::default()
    };
    // Blocks that end in a clearing and one correction: X, H, then a CZ, a Z or a global sign, which is no gate.
    let ending = |controls: &[Wire]| {
        vec![
            BlockOp::Allocate(4..5),
            BlockOp::Gate(x(4, &[])),
            BlockOp::Clear(4),
            BlockOp::CorrectPhase { cleared: 4, controls: controls.to_vec() },
            BlockOp::ReleaseZero(4..5),
        ]
    };
    let short = |depth, conditional_z, conditional_cz| Counts {
        one_qubit: 1,
        clearings: 1,
        conditional_z,
        conditional_cz,
        depth,
        peak_qubits: 5,
        zero_released_qubits: 1,
        ..Counts::default()
    };
    let blocks = [
        (ops.to_vec(), expected),
        (ending(&[0, 1]), short(3, 0, 1)),
        (ending(&[0]), short(3, 1, 0)),
        (ending(&[]), short(2, 0, 0)),
    ];
    for (ops, expected) in blocks {
        let counted = |calls: u64, summarised: bool| {
            let mut device = CountingDevice::default();
            device.allocate(0..4).expect("inputs");
            if summarised {
                device.repeat(&GateBlock::from_ops("cleared", ops.clone()), calls).expect("counted");
            } else {
                (0..calls).flat_map(|_| &ops).for_each(|op| op.send(&mut device).expect("counted"));
            }
            device.counts()
        };
        assert_eq!(counted(1, false), expected);
        for calls in 1..4 {
            assert_eq!(counted(calls, true), counted(calls, false), "{calls} calls of {ops:?}");
        }
    }
    let mut unknown = CountingDevice::default();
    assert!(unknown.clear(0).is_err(), "not allocated");
    unknown.allocate(0..4).expect("inputs");
    assert!(unknown.correct_phase(0, &[1, 2, 3]).is_err(), "three controls");
}
