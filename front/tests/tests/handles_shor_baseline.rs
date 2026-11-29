//! Shor for 15 and for 21 in the handle interface (`examples/handles/shor15.c`, `shor21.c`), compared with the
//! hand-built modular exponentiation (`crates/emit/tests/support/shor/baseline.rs`): the maintainer's benchmark of
//! textbook hand-built circuits, like for like. Each program is linked with musl at `-O0` and `-O2`; a measuring
//! build gives `modexp` an unbounded budget and the device's step report gives the most steps it used, and the
//! result build gives it that count (as `handles_device.rs` does).
//!
//! Two circuits are compared on the same program and the same registers: the gate emitter's circuit for the
//! applied `modexp`, and the hand-built circuit bound to the wires of the same `apply` (its exponent field, its
//! residue field, its fault register and the scratch above every live wire). For each:
//! - both circuits are checked bit by bit on all 256 exponents with a zero and a patterned destination (the
//!   preserved exponent, the XOR of the residue `BASE^e mod N`, the untouched fault bits, the cleared scratch);
//! - in the first attempt, just before the exponent register is measured, the state is compared amplitude by
//!   amplitude with the device's direct evaluation of the `apply`, and the exponent register's distribution with
//!   the exact Fourier sum computed here from the residues;
//! - the whole program runs on the counter alongside a simulation, every `apply` compiled, with the seeds of
//!   `TABLE` at `-O0` (both circuits) and the first of them at `-O2` (the emitted circuit): the two circuits print
//!   the same lines with the same seed, the last line factors N, and every measured `y` has nonzero exact
//!   probability;
//! - the counts form the asserted table `TABLE`: Toffolis, the isolated peak (eight exponent, eight output and
//!   five fault qubits plus the scratch, the old register form's layout), scratch, depth, and the whole runs'
//!   totals. A changed count fails; the emitted circuit must stay within twice the hand-built one in Toffolis and
//!   in the whole run's peak of live qubits.

#[path = "../../../crates/emit/tests/support/shor/baseline.rs"]
mod baseline;
#[allow(dead_code)] // The shared runner also provides sampling and destination exhaustion.
#[path = "../../../crates/emit/tests/support/bits.rs"]
mod bits;
#[allow(dead_code)] // The register-form harness binding is used by the old form's test only.
#[path = "../../../crates/emit/tests/support/shor/count.rs"]
mod count;

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use bennett_emit::{
    ApplyMode, BlockApplyInput, CompiledApply, Construction, CountingAlongside, Counts, LowerControls,
    compile_block_apply_with,
};
use bennett_exec::{
    ApplyCompiler, ApplyInput, BlockOp, Executor, GateBlock, GateOp, Options, Outcome, RunError, SimulatedDevice,
    Snapshot, Wire,
};
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, out_dir, root};
use bennett_ir::{Inst, Operand, ValidModule};
use num_complex::Complex64;

/// The exponent register's width in `shor.c`.
const EXPONENT_BITS: u64 = 8;
/// The output width of the hand-built circuit's isolated layout (the old register form's eight-bit result).
const RESULT_BITS: u64 = 8;
/// The fault register's qubits.
const FAULT_BITS: u64 = 5;
/// The isolated layout: exponent, output, fault, then scratch.
const INTERFACE: u64 = EXPONENT_BITS + RESULT_BITS + FAULT_BITS;
const SAMPLES: usize = 1 << EXPONENT_BITS;
const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
/// The seed of the first attempt's checks.
const SEED: u64 = 1;
/// A bound on the steps of a whole run, far above the programs' own.
const RUN_BUDGET: u64 = 2_000_000_000;
/// Amplitude and probability agreement, as the old form's test asked: both sides are sums of 256 terms in double
/// precision.
const TOLERANCE: f64 = 2e-14;

/// One `modexp` circuit counted alone, after the cancellation of adjacent identical Toffolis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Circuit {
    toffolis: u128,
    /// Peak live qubits in the isolated layout: 21 interface qubits plus scratch.
    isolated_peak: u64,
    scratch: u64,
    /// Depth in the isolated layout.
    depth: u128,
}

/// A whole run's one-qubit, two-qubit and Toffoli gates and its peak of live qubits.
type Totals = (u128, u128, u128, u64);

/// The program, N, its base, the residue width, the circuits (emitted, then hand-built, the same at both levels),
/// the seeds of the whole runs, and their totals per seed at `-O0` (emitted, then hand-built). At `-O2` the
/// emitted circuit's run with the first seed is counted too and gives the same totals.
struct Case {
    file: &'static str,
    modulus: u64,
    base: u64,
    width: u64,
    emitted: Circuit,
    hand: Circuit,
    seeds: &'static [u64],
    emitted_runs: &'static [Totals],
    hand_runs: &'static [Totals],
}

/// The benchmark (measured). The old register form's C rows were the same circuits: 1,552 Toffolis, isolated
/// peak 37, scratch 16, depth 3,695 (15) and 9,240, 40, 19, 22,459 (21); hand-built depths 4,015 and 24,059. Per
/// attempt a whole run costs 978 + 3,276 + 1,552 gates (15) and 5,138 + 19,085 + 9,240 (21) with the emitted
/// circuit, 978 + 3,596 + 1,552 and 5,138 + 20,685 + 9,240 with the hand-built one; the seeds take 1, 3 and 3
/// attempts (15) and 1 and 2 (21). Seeds are chosen for few attempts: each attempt keeps its released residue
/// register as columns, which multiplies the simulated configurations by 4 or 6.
const TABLE: [Case; 2] = [
    Case {
        file: "shor15.c",
        modulus: 15,
        base: 7,
        width: 4,
        emitted: Circuit { toffolis: 1_552, isolated_peak: 37, scratch: 16, depth: 3_695 },
        hand: Circuit { toffolis: 1_552, isolated_peak: 37, scratch: 16, depth: 4_015 },
        seeds: &[2, 1, 3],
        emitted_runs: &[(978, 3_276, 1_552, 33), (2_934, 9_828, 4_656, 33), (2_934, 9_828, 4_656, 33)],
        hand_runs: &[(978, 3_596, 1_552, 33), (2_934, 10_788, 4_656, 33), (2_934, 10_788, 4_656, 33)],
    },
    Case {
        file: "shor21.c",
        modulus: 21,
        base: 2,
        width: 5,
        emitted: Circuit { toffolis: 9_240, isolated_peak: 40, scratch: 19, depth: 22_459 },
        hand: Circuit { toffolis: 9_240, isolated_peak: 40, scratch: 19, depth: 24_059 },
        seeds: &[2, 1],
        emitted_runs: &[(5_138, 19_085, 9_240, 37), (10_276, 38_170, 18_480, 37)],
        hand_runs: &[(5_138, 20_685, 9_240, 37), (10_276, 41_370, 18_480, 37)],
    },
];

fn examples() -> PathBuf {
    root().join("examples/handles")
}

fn musl_built() {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let build = Command::new("python3").arg(root().join("rt/musl/build.py")).output().expect("musl build");
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    });
}

/// `source` linked with musl at `flags`, `modexp`'s budget `budget`: the device program.
fn link(source: &Path, name: &str, flags: &[&str], budget: &str) -> ValidModule {
    musl_built();
    let file = out_dir().join(format!("{name}.bn"));
    let mut command = Command::new("python3");
    command.arg(root().join("rt/musl/link.py")).arg(source).arg("-o").arg(&file);
    let include = format!("-I{}", examples().display());
    let define = format!("-DBQ_BUDGET_modexp={budget}");
    for flag in flags.iter().copied().chain([include.as_str(), define.as_str()]) {
        command.arg(format!("--clang-flag={flag}"));
    }
    let linked = command.output().expect("musl link");
    assert!(linked.status.success(), "{name}: {}", String::from_utf8_lossy(&linked.stderr));
    bennett_ir::load(&std::fs::read_to_string(&file).expect("device text")).expect("valid device program")
}

fn start(module: &ValidModule, seed: u64, peak: usize) -> Executor<'_> {
    let entry = module.function_named("__bennett_entry").expect("entry");
    let options = Options { budget: Some(RUN_BUDGET), max_configurations: Some(peak), seed, ..Options::default() };
    let mut executor = Executor::new(module, entry, &[], options).expect("starts");
    executor.keep_apply_reports();
    executor
}

/// The most steps the first `modexp` used in the measuring build, and its inputs (its first `apply` evaluates
/// every exponent).
fn measured_budget(module: &ValidModule) -> u64 {
    let mut executor = start(module, SEED, SAMPLES);
    while executor.apply_reports().is_empty() {
        assert_eq!(executor.step(), None, "the run reaches modexp");
    }
    let report = &executor.apply_reports()[0];
    assert_eq!((report.budget, report.inputs, report.at_budget), (u64::MAX, SAMPLES as u64, 0), "{report:?}");
    report.largest.expect("a count")
}

/// `BASE^e mod N` for every exponent, by repeated multiplication (independent of the C square-and-multiply).
fn modular_powers(base: u64, modulus: u64) -> Vec<u64> {
    let mut next = 1;
    (0..SAMPLES)
        .map(|_| {
            let residue = next;
            next = next * base % modulus;
            residue
        })
        .collect()
}

/// Each partial trace leaves at most `period` residue values in storage. Every old residue tuple can
/// accompany at most SAMPLES new exponents and `period` new residues during the next transform.
/// For a power-of-two period the bit reversal puts the residue's bits high. The Hadamards on the
/// low bits first reduce their uniform superposition to zero before the high bits spread, so the
/// current attempt needs at most SAMPLES configurations per old residue tuple.
fn configuration_peak(period: usize, attempts: u32) -> usize {
    SAMPLES * period.pow(attempts - u32::from(period.is_power_of_two()))
}

/// The exponent register's distribution after the inverse Fourier transform: residues are orthogonal, so the
/// Fourier amplitudes add only over exponents with equal residues.
fn exact_probabilities(residues: &[u64], modulus: u64) -> Vec<f64> {
    (0..SAMPLES)
        .map(|frequency| {
            let mut groups = vec![Complex64::default(); modulus as usize];
            for (exponent, &residue) in residues.iter().enumerate() {
                let phase = TAU * ((frequency * exponent) % SAMPLES) as f64 / SAMPLES as f64;
                groups[residue as usize] += Complex64::from_polar(1.0 / SAMPLES as f64, phase);
            }
            groups.iter().map(Complex64::norm_sqr).sum()
        })
        .collect()
}

/// The wires of one `apply` of `modexp`: exponent field, residue field, fault register, first scratch wire.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Interface {
    exponent: std::ops::Range<Wire>,
    residue: std::ops::Range<Wire>,
    fault: std::ops::Range<Wire>,
    scratch_start: Wire,
}

impl Interface {
    fn of(input: &BlockApplyInput<'_>) -> Self {
        let ([exponent], [residue]) = (input.ins, input.outs) else { panic!("one in field and one out field") };
        assert!(input.controls.is_empty(), "modexp is applied without controls");
        Self {
            exponent: exponent.wires.clone(),
            residue: residue.wires.clone(),
            fault: input.fault.clone(),
            scratch_start: input.scratch_start,
        }
    }

    /// The device wire of an isolated-layout wire.
    fn device(&self, wire: Wire) -> Wire {
        let width = self.residue.end - self.residue.start;
        match wire {
            w if w < EXPONENT_BITS => self.exponent.start + w,
            w if w < EXPONENT_BITS + width => self.residue.start + (w - EXPONENT_BITS),
            w if (EXPONENT_BITS + RESULT_BITS..INTERFACE).contains(&w) => {
                self.fault.start + (w - EXPONENT_BITS - RESULT_BITS)
            }
            w if w >= INTERFACE => self.scratch_start + (w - INTERFACE),
            w => panic!("isolated wire {w} is an unused output bit"),
        }
    }

    /// The isolated-layout wire of a device wire.
    fn isolated(&self, wire: Wire) -> Wire {
        if self.exponent.contains(&wire) {
            wire - self.exponent.start
        } else if self.residue.contains(&wire) {
            EXPONENT_BITS + (wire - self.residue.start)
        } else if self.fault.contains(&wire) {
            EXPONENT_BITS + RESULT_BITS + (wire - self.fault.start)
        } else if wire >= self.scratch_start {
            INTERFACE + (wire - self.scratch_start)
        } else {
            panic!("device wire {wire} is outside the apply's interface")
        }
    }
}

/// `block` with every wire mapped by `map`.
fn rewire(block: &GateBlock, map: impl Fn(Wire) -> Wire) -> GateBlock {
    GateBlock::from_ops(
        block.name(),
        block.ops().iter().map(|op| match op {
            BlockOp::Allocate(wires) => BlockOp::Allocate(map(wires.start)..map(wires.end - 1) + 1),
            BlockOp::ReleaseZero(wires) => BlockOp::ReleaseZero(map(wires.start)..map(wires.end - 1) + 1),
            BlockOp::Gate(gate) => BlockOp::Gate(GateOp {
                kind: gate.kind,
                target: map(gate.target),
                controls: gate.controls.iter().copied().map(&map).collect(),
            }),
        }),
    )
}

/// The `modexp` compiler under test: the gate emitter, or the hand-built circuit bound to the same wires. Keeps
/// each compiled circuit in the isolated layout, after the cancellation of adjacent identical Toffolis, with the
/// interface it was compiled for.
struct Oracle {
    hand: Option<GateBlock>,
    compiled: Vec<(GateBlock, Interface)>,
}

impl Oracle {
    fn emitted() -> Self {
        Self { hand: None, compiled: Vec::new() }
    }

    fn hand_built(base: u64, modulus: u64) -> Self {
        Self { hand: Some(baseline::powmod(base, modulus)), compiled: Vec::new() }
    }
}

impl ApplyCompiler for Oracle {
    fn compile(&mut self, _: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        Err(RunError::Device("Shor applies only to a block"))
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let interface = Interface::of(&input);
        let block = match &self.hand {
            Some(hand) => rewire(hand, |wire| interface.device(wire)),
            None => {
                let compiled: CompiledApply = compile_block_apply_with(input, ApplyMode::Automatic)?;
                assert_eq!(compiled.construction, Construction::ModularInPlace { passes: 8 }, "{}", compiled.reason);
                compiled.block
            }
        };
        let isolated = rewire(&block, |wire| interface.isolated(wire));
        self.compiled.push((count::cancel_adjacent_toffolis(&isolated), interface));
        Ok(block)
    }
}

/// The circuit's gates on all 256 exponents with a zero and a patterned destination of the residue and fault.
fn check_oracle(block: &GateBlock, residues: &[u64]) {
    let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(released)] = block.ops() else {
        panic!("{}: one scratch lifetime", block.name());
    };
    assert_eq!((scratch, scratch.start), (released, INTERFACE), "{}", block.name());
    let gates: Vec<GateOp> = gates
        .iter()
        .map(|op| match op {
            BlockOp::Gate(gate) => gate.clone(),
            BlockOp::Allocate(_) | BlockOp::ReleaseZero(_) => panic!("{}: a second scratch lifetime", block.name()),
        })
        .collect();
    let layout = bits::Layout {
        x: EXPONENT_BITS as usize,
        y: (INTERFACE - EXPONENT_BITS) as usize,
        scratch: (scratch.end - scratch.start) as usize,
    };
    let states = (0..SAMPLES as u128).flat_map(|x| [(x, 0), (x, 0x15a5)]);
    bits::check_states(&gates, layout, states, |x| u128::from(residues[x as usize]))
        .unwrap_or_else(|error| panic!("{}: {error}", block.name()));
}

/// The live registers `width` qubits wide in the snapshot (`handles_device.rs`, `registers_of_width`): the
/// distribution of the single such register's values.
fn register_distribution(snapshot: &Snapshot, width: u32) -> Vec<f64> {
    let quantum = &snapshot.quantum;
    let live: Vec<_> = snapshot.classical.handles.1.iter().filter(|&&(_, _, w)| w == width).collect();
    let &[&(_, register, _)] = live.as_slice() else { panic!("one live register of {width} qubits: {live:?}") };
    let head = register & u64::from(u32::MAX);
    let bit = |wire: u64| {
        let (wires, first) = quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("bound");
        first + (wire - wires.start)
    };
    let bits: Vec<u64> = (0..u64::from(width)).map(|i| bit(head << 32 | i)).collect();
    let mut distribution = vec![0.0; 1 << width];
    for (config, amplitude) in &quantum.amplitudes {
        let value: usize =
            bits.iter().enumerate().map(|(i, &b)| ((config[(b / 64) as usize] >> (b % 64) & 1) as usize) << i).sum();
        distribution[value] += amplitude.norm_sqr();
    }
    distribution
}

/// The first attempt of the result build three ways (the device's direct evaluation, the emitted circuit, the
/// hand-built circuit), each stopped just before the exponent register's measurement: the states agree, and the
/// exponent's distribution is the exact Fourier sum. Returns the two oracles with their compiled circuits.
fn first_attempt(module: &ValidModule, case: &Case, period: usize, exact: &[f64]) -> (Oracle, Oracle) {
    // The measurement is the first `measure` of eight qubits after the `apply`. A snapshot every step would copy
    // all of memory each time, so a first run notes the steps after the `apply` at which the configurations fell
    // (as a measurement of a register in a superposition makes them), up to the next `apply`, and the three runs
    // then read the instruction about to run only there.
    // The scout may reach preparation of the second attempt, with the first residue still stored.
    let mut scout = start(module, SEED, SAMPLES * period);
    let mut falls = Vec::new();
    while scout.apply_reports().len() < 2 {
        let (steps, configurations) = (scout.stats().steps, scout.stats().configurations);
        if scout.step().is_some() {
            break;
        }
        if !scout.apply_reports().is_empty() && scout.stats().configurations < configurations {
            falls.push(steps);
        }
    }
    let peak = configuration_peak(period, 1);
    let mut direct = start(module, SEED, peak);
    let mut emitted = start(module, SEED, peak);
    let mut hand = start(module, SEED, peak);
    let mut emitter = Oracle::emitted();
    let mut built = Oracle::hand_built(case.base, case.modulus);
    let mut snapshots = None;
    for fall in falls {
        while direct.stats().steps < fall {
            assert_eq!(direct.step(), None, "{}: the run reaches step {fall}", case.file);
            assert_eq!(emitted.step_emitted(&mut emitter), None, "{}", case.file);
            assert_eq!(hand.step_emitted(&mut built), None, "{}", case.file);
        }
        let at = direct.snapshot();
        let frame = at.classical.frames.last().expect("a frame");
        let next = module.function(frame.func).block(frame.block).insts.get(frame.inst);
        if matches!(next, Some(Inst::MeasureSlice { bits: Operand::Const(bits), .. }) if bits.value() == 8) {
            snapshots = Some([at, emitted.snapshot(), hand.snapshot()]);
            break;
        }
    }
    let steps = direct.stats().steps;
    let Some(snapshots) = snapshots else { panic!("{}: no measurement of the exponent register", case.file) };
    assert_eq!((emitter.compiled.len(), built.compiled.len()), (1, 1), "{}", case.file);
    assert_eq!(emitter.compiled[0].1, built.compiled[0].1, "{}: the same interface", case.file);
    let [direct_state, emitted_state, hand_state] = snapshots;
    for (label, state) in [("emitted", &emitted_state), ("hand-built", &hand_state)] {
        assert_eq!(
            state.classical, direct_state.classical,
            "{} {label}: ordinary state after {steps} steps",
            case.file
        );
        let error = state.quantum.distance(&direct_state.quantum).expect("same registers");
        assert!(error < TOLERANCE, "{} {label}: amplitude error {error:e}", case.file);
        let distribution = register_distribution(state, EXPONENT_BITS as u32);
        let distance = error;
        let error = distribution.iter().zip(exact).map(|(got, want)| (got - want).abs()).fold(0.0, f64::max);
        assert!(error < TOLERANCE, "{} {label}: distribution error {error:e}", case.file);
        println!("{} {label}: amplitude error {distance:e}, distribution error {error:e}", case.file);
    }
    (emitter, built)
}

/// A whole run with `seed` on the counter alongside a simulation, `modexp` compiled by `oracle`: the outcome, the
/// console, the totals and the number of compiled circuits.
fn counted(module: &ValidModule, seed: u64, peak: usize, mut oracle: Oracle) -> (Outcome, String, Counts, usize) {
    let entry = module.function_named("__bennett_entry").expect("entry");
    let simulation = SimulatedDevice::new(seed, Some(peak));
    let mut device = LowerControls::new(CountingAlongside::new(simulation));
    let run =
        Executor::run_on_with_apply(module, entry, &[], Some(RUN_BUDGET), &mut device, &mut oracle).expect("starts");
    let counts = device.inner().counts();
    (run.outcome, String::from_utf8_lossy(&run.tape).into_owned(), counts, oracle.compiled.len())
}

/// The printed lines of a run: it returns 0, the last line factors N, and every measured `y` has nonzero exact
/// probability. Returns the number of attempts.
fn check_console(case: &Case, outcome: Outcome, console: &str, exact: &[f64]) -> usize {
    assert_eq!(outcome, Outcome::Returned(Some(0)), "{console}");
    let lines: Vec<&str> = console.lines().collect();
    let last = lines.last().expect("a line");
    let factors: Vec<String> = [(3, 5), (5, 3), (3, 7), (7, 3)]
        .iter()
        .filter(|(p, q)| p * q == case.modulus)
        .map(|(p, q)| format!(" - {} = {p} x {q}", case.modulus))
        .collect();
    assert!(factors.iter().any(|f| last.ends_with(f.as_str())), "{console}");
    for line in &lines {
        let y: usize = line
            .split_once("y = ")
            .and_then(|(_, rest)| rest.split_once(',').map(|(y, _)| y.parse().expect("y")))
            .unwrap_or_else(|| panic!("{line}"));
        assert!(exact[y] > TOLERANCE, "{line}: y = {y} has no weight");
    }
    lines.len()
}

/// The oracle's first circuit counted alone.
fn circuit(oracle: &Oracle) -> Circuit {
    let block = &oracle.compiled[0].0;
    let BlockOp::Allocate(scratch) = &block.ops()[0] else { panic!("a scratch lifetime first") };
    let alone = count::isolated(block);
    Circuit {
        toffolis: alone.toffoli,
        isolated_peak: alone.peak_qubits,
        scratch: scratch.end - scratch.start,
        depth: alone.depth,
    }
}

/// The whole runs with `seeds`, `modexp` compiled by the emitter or bound to the hand-built circuit: their totals
/// and consoles, each console checked.
fn whole_runs(
    module: &ValidModule,
    case: &Case,
    seeds: &[u64],
    hand_built: bool,
    period: usize,
    exact: &[f64],
) -> (Vec<Totals>, Vec<String>) {
    seeds
        .iter()
        .enumerate()
        .map(|(index, &seed)| {
            let expected = case.emitted_runs[index];
            let attempts = u32::try_from(expected.2 / case.emitted.toffolis).expect("a number of attempts");
            let peak = configuration_peak(period, attempts);
            let oracle = if hand_built { Oracle::hand_built(case.base, case.modulus) } else { Oracle::emitted() };
            let (outcome, console, c, compiled) = counted(module, seed, peak, oracle);
            let printed_attempts = check_console(case, outcome, &console, exact);
            assert_eq!(compiled, printed_attempts, "{} seed {seed}: one modexp per attempt", case.file);
            assert_eq!(printed_attempts, attempts as usize, "{} seed {seed}: expected attempts", case.file);
            println!("{} seed {seed}, hand-built {hand_built}: {}", case.file, console.lines().last().expect("a line"));
            ((c.one_qubit, c.two_qubit, c.toffoli, c.peak_qubits), console)
        })
        .unzip()
}

fn compare(case: &Case) {
    let residues = modular_powers(case.base, case.modulus);
    // The first repeat of 1 is the period of the modular powers.
    let period = residues.iter().skip(1).position(|&residue| residue == 1).expect("a full period") + 1;
    let exact = exact_probabilities(&residues, case.modulus);
    let source = examples().join(case.file);
    let label = case.file.trim_end_matches(".c");
    let mut consoles = Vec::new();
    for (level, flags) in LEVELS {
        let measuring = link(&source, &format!("handles-shor-{label}-{level}-measure"), flags, "BQ_UNBOUNDED");
        let budget = measured_budget(&measuring);
        let module = link(&source, &format!("handles-shor-{label}-{level}-result"), flags, &budget.to_string());
        let (emitter, built) = first_attempt(&module, case, period, &exact);
        for oracle in [&emitter, &built] {
            check_oracle(&oracle.compiled[0].0, &residues);
        }
        let (emitted, hand) = (circuit(&emitter), circuit(&built));
        println!("{label} {level}: modexp budget {budget}\nemitted {emitted:?}\nhand-built {hand:?}");
        assert_eq!((emitted, hand), (case.emitted, case.hand), "{label} {level}: the benchmark's circuits");
        assert!(emitted.toffolis <= 2 * hand.toffolis, "{label} {level}: Toffolis {emitted:?} against {hand:?}");
        if level == "O0" {
            let (emitted_runs, emitted_consoles) = whole_runs(&module, case, case.seeds, false, period, &exact);
            let (hand_runs, hand_consoles) = whole_runs(&module, case, case.seeds, true, period, &exact);
            println!("{label} {level} whole runs: emitted {emitted_runs:?}, hand-built {hand_runs:?}");
            assert_eq!(emitted_consoles, hand_consoles, "{label}: the two circuits print the same, seed by seed");
            assert_eq!(
                (emitted_runs.as_slice(), hand_runs.as_slice()),
                (case.emitted_runs, case.hand_runs),
                "{label} {level}: the benchmark's whole runs"
            );
            for (e, h) in emitted_runs.iter().zip(&hand_runs) {
                assert!(e.3 <= 2 * h.3, "{label} {level}: whole-run peak {e:?} against {h:?}");
            }
            consoles = emitted_consoles;
        } else {
            let (runs, printed) = whole_runs(&module, case, &case.seeds[..1], false, period, &exact);
            assert_eq!((runs.as_slice(), &printed[..]), (&case.emitted_runs[..1], &consoles[..1]), "{label} {level}");
        }
    }
}

#[test]
fn shor_for_15_against_the_hand_built_circuit() {
    compare(&TABLE[0]);
}

#[test]
fn shor_for_21_against_the_hand_built_circuit() {
    compare(&TABLE[1]);
}

/// The hand-built rows follow from the textbook construction: per factor 2w modular additions of a constant
/// (five ripple additions of 2w Toffolis each, the constant loaded and cleared twice at four Toffolis per set
/// bit, and a controlled swap of w), doubled for the uncomputation; scratch 3w + 4 for the residue, sum, addend,
/// carry and sign flag.
#[test]
fn the_hand_built_rows_are_the_textbook_formula() {
    for case in &TABLE {
        let residues = modular_powers(case.base, case.modulus);
        let w = case.width;
        let forward: u64 = (0..EXPONENT_BITS)
            .map(|bit| residues[1 << bit])
            .filter(|&factor| factor != 1)
            .map(|factor| {
                let inverse = (1..case.modulus).find(|x| x * factor % case.modulus == 1).expect("invertible");
                let constant_bits: u64 = [factor, case.modulus - inverse]
                    .into_iter()
                    .flat_map(|multiplier| (0..w).map(move |bit| (multiplier << bit) % case.modulus))
                    .map(|constant| u64::from(constant.count_ones()))
                    .sum();
                20 * w * w + 4 * constant_bits + w
            })
            .sum();
        assert_eq!(case.hand.toffolis, u128::from(2 * forward), "N={}", case.modulus);
        assert_eq!(case.hand.scratch, 3 * w + 4, "N={}", case.modulus);
        assert_eq!(case.hand.isolated_peak, INTERFACE + case.hand.scratch, "N={}", case.modulus);
        let block = count::cancel_adjacent_toffolis(&baseline::powmod(case.base, case.modulus));
        check_oracle(&block, &residues);
        let alone = count::isolated(&block);
        assert_eq!(
            (alone.toffoli, alone.peak_qubits, alone.depth),
            (case.hand.toffolis, case.hand.isolated_peak, case.hand.depth)
        );
        // The whole run's peak: the exponent, residue and fault registers and the scratch.
        for run in case.hand_runs {
            assert_eq!(run.3, EXPONENT_BITS + w + FAULT_BITS + case.hand.scratch, "N={}", case.modulus);
        }
    }
}
