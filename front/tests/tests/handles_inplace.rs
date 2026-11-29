//! In-place updates of a register by a bijection, in the handle interface (`front/tests/handles/inplace.c`): the
//! updates of the marker interface's `inplace.rs`, each written as two applies of plain C functions, the update
//! into a fresh register and its inverse back into the old one, which is released at 0. On a uniform
//! superposition of every 8-bit x and y (and q, for a controlled update), just before the first measurement every
//! configuration holds exactly n = g(x0, y, q) as the native build computes it, with the start amplitude, the fault
//! register 0 and no release of a register that was not 0; the update followed by its inverse, both in place, gives
//! back x = x0. Compiled by `bennett-cc` and `bennett-front` at `-O0` and `-O2`, run on the device's direct
//! evaluation.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use bennett_exec::{Executor, Options, Outcome, Snapshot};
use bennett_front_tests::{
    CLANG_FLAGS, CLANG_O2_FLAGS, REGION_BUDGET, STACK_BYTES, entry, front, native_build, options, out_dir, root,
};
use bennett_ir::{Inst, ValidModule};
use num_complex::Complex64;

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];

/// The width of x, x0, y and of the register an update writes.
const BITS: u32 = u8::BITS;

/// The width of the byte swap's registers.
const WIDE_BITS: u32 = u16::BITS;

/// The fault register's width (`bq_fault_alloc`).
const FAULT_BITS: u32 = 5;

/// How far apart amplitudes may be after a few dozen gates.
const TOLERANCE: f64 = 1e-12;

fn source() -> PathBuf {
    root().join("front/tests/handles/inplace.c")
}

/// The device program at each level, compiled once per test process.
fn modules() -> &'static [(&'static str, ValidModule)] {
    static MODULES: OnceLock<Vec<(&'static str, ValidModule)>> = OnceLock::new();
    MODULES.get_or_init(|| LEVELS.into_iter().map(|(level, flags)| (level, compile(&source(), level, flags))).collect())
}

fn checked(command: &mut Command) {
    let output = command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"));
    assert!(output.status.success(), "{command:?}:\n{}", String::from_utf8_lossy(&output.stderr));
}

fn compile(source: &Path, level: &str, flags: &[&str]) -> ValidModule {
    let bitcode = out_dir().join(format!("handles_inplace_{level}.bc"));
    let device = out_dir().join(format!("handles_inplace_{level}.bn"));
    checked(Command::new(front().with_file_name("bennett-cc")).args(flags).arg("-o").arg(&bitcode).arg(source));
    checked(
        Command::new(front())
            .arg(&bitcode)
            .arg("-o")
            .arg(&device)
            .arg(format!("--region-budget={REGION_BUDGET}"))
            .arg(format!("--stack-bytes={STACK_BYTES}")),
    );
    let text = std::fs::read_to_string(&device).unwrap_or_else(|e| panic!("cannot read {device:?}: {e}"));
    bennett_ir::load(&text).unwrap_or_else(|e| panic!("{level}: invalid device program: {e}"))
}

/// The updates `inplace.c` lists.
fn updates() -> Vec<String> {
    let text = std::fs::read_to_string(source()).unwrap_or_else(|e| panic!("inplace.c: {e}"));
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("X(").and_then(|rest| rest.split(',').next()))
        .map(str::to_owned)
        .collect()
}

/// The native build's values for `name`: g(x, y, q) at index (q * 256 + y) * 256 + x, or the byte swap's for
/// every 16-bit x.
fn native(name: &str) -> Vec<u64> {
    static BUILD: OnceLock<PathBuf> = OnceLock::new();
    let executable = BUILD.get_or_init(|| native_build(&source(), "handles_inplace", &["-DNATIVE"]));
    let output = Command::new(executable).arg(name).output().unwrap_or_else(|e| panic!("native {name}: {e}"));
    assert!(output.status.success(), "native {name} failed");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.parse().unwrap_or_else(|e| panic!("native {name}: {line:?}: {e}")))
        .collect()
}

/// Options for a state of `configurations` basis configurations.
fn options_for(configurations: usize) -> Options {
    Options { max_configurations: Some(configurations), ..options(0) }
}

/// Runs `name` up to its first measurement and checks that no register was released while not 0 and that each
/// `apply` evaluated `inputs` inputs, none at its budget; then runs it to its end, which measures one configuration.
/// The state before the first measurement and the packed result. The state is read at each step only after the last
/// `apply` (a snapshot copies every configuration, and the measurements follow the applies).
fn around_first_measure(module: &ValidModule, name: &str, configurations: usize, applies: &[u64]) -> (Snapshot, u64) {
    let mut executor = Executor::new(module, entry(module, name), &[], options_for(configurations))
        .unwrap_or_else(|e| panic!("@{name}: {e}"));
    executor.keep_apply_reports();
    while executor.apply_reports().len() < applies.len() {
        if let Some(outcome) = executor.step() {
            panic!("@{name} ended ({outcome:?}) before its applies");
        }
    }
    loop {
        let snapshot = executor.snapshot();
        let frame = snapshot.classical.frames.last().unwrap_or_else(|| panic!("@{name}: no frame"));
        if matches!(
            module.function(frame.func).block(frame.block).insts.get(frame.inst),
            Some(Inst::MeasureSlice { .. })
        ) {
            let stats = executor.stats();
            assert_eq!(stats.nonzero_releases, 0, "@{name}: a register released while not 0");
            let inputs: Vec<u64> = executor
                .apply_reports()
                .iter()
                .map(|report| {
                    assert_eq!(report.at_budget, 0, "@{name}: {report:?}");
                    report.inputs
                })
                .collect();
            assert_eq!(inputs, applies, "@{name}: inputs of each apply");
            let Outcome::Returned(Some(packed)) = executor.run() else { panic!("@{name}: {:?}", executor.outcome()) };
            return (snapshot, packed as u64);
        }
        if let Some(outcome) = executor.step() {
            panic!("@{name} ended ({outcome:?}) before measuring");
        }
    }
}

/// The values of the live registers, in allocation order, and the amplitude of every basis configuration, after
/// checking that C memory holds no qubits, the live widths are `widths`, and no qubit outside them is 1.
fn live_state(snapshot: &Snapshot, widths: &[u32], name: &str) -> Vec<(Vec<u64>, Complex64)> {
    let quantum = &snapshot.quantum;
    assert!(quantum.cells.is_empty(), "@{name}: C memory holds no qubits");
    let live: Vec<u32> = snapshot.classical.handles.1.iter().map(|&(_, _, w)| w).collect();
    assert_eq!(live, widths, "@{name}: live registers");
    let bits: Vec<Vec<u64>> = snapshot
        .classical
        .handles
        .1
        .iter()
        .map(|&(_, register, width)| {
            let head = register & u64::from(u32::MAX);
            (0..u64::from(width))
                .map(|i| {
                    let wire = head << 32 | i;
                    let (wires, first) = quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("bound");
                    first + (wire - wires.start)
                })
                .collect()
        })
        .collect();
    quantum
        .amplitudes
        .iter()
        .map(|(config, amplitude)| {
            let mut rest = config.clone();
            let values = bits
                .iter()
                .map(|bits| {
                    let mut value = 0;
                    for (i, &bit) in bits.iter().enumerate() {
                        let word_bits = u64::from(u64::BITS);
                        let (word, mask) = (&mut rest[(bit / word_bits) as usize], 1u64 << (bit % word_bits));
                        if *word & mask != 0 {
                            value |= 1 << i;
                            *word &= !mask;
                        }
                    }
                    value
                })
                .collect();
            assert!(rest.iter().all(|&word| word == 0), "@{name}: a qubit outside the live registers is 1");
            (values, *amplitude)
        })
        .collect()
}

/// Every configuration present once, with amplitude 1/sqrt(count).
fn assert_uniform(state: &[(Vec<u64>, Complex64)], count: usize, name: &str) {
    assert_eq!(state.len(), count, "@{name}: configurations");
    let amplitude = Complex64::new(1.0 / (count as f64).sqrt(), 0.0);
    for (values, a) in state {
        assert!((a - amplitude).norm() <= TOLERANCE, "@{name}: amplitude {a} on {values:?}");
    }
}

/// A whole run's result, n | x0 << 8 | y << 16 | q << 24 | fault << 25, holds `expect(x0, y, q)` in n and no fault.
fn check_result(packed: u64, name: &str, expect: impl Fn(u64, u64, u64) -> u64) {
    let field = |at: u32, width: u32| packed >> at & ((1 << width) - 1);
    let (n, x0, y, q) = (field(0, BITS), field(BITS, BITS), field(2 * BITS, BITS), field(3 * BITS, 1));
    assert_eq!((n, field(3 * BITS + 1, FAULT_BITS)), (expect(x0, y, q), 0), "@{name}: {packed:#x}");
}

fn check_update(name: &str) {
    let controlled = name.starts_with("controlled");
    let inputs = 1usize << (2 * BITS + u32::from(controlled));
    let expected = native(name);
    assert_eq!(expected.len(), 2 << (2 * BITS), "native {name}");
    let g = |x0: u64, y: u64, q: u64| expected[((q << BITS | y) << BITS | x0) as usize];
    // The registers live before the first measurement: x0, y, q, fault, and the update's register n.
    let widths = [BITS, BITS, 1, FAULT_BITS, BITS];
    for (level, module) in modules() {
        let context = format!("{name} {level}");
        let (snapshot, packed) = around_first_measure(module, name, inputs, &[inputs as u64; 2]);
        let state = live_state(&snapshot, &widths, &context);
        assert_uniform(&state, inputs, &context);
        let mut starts = std::collections::BTreeSet::new();
        for (values, _) in &state {
            let &[x0, y, q, fault, n] = &values[..] else { unreachable!("five registers") };
            assert!(controlled || q == 0, "{context}: q is 0 unless the update is controlled");
            assert_eq!((n, fault), (g(x0, y, q), 0), "{context}: x0 = {x0}, y = {y}, q = {q}");
            starts.insert((x0, y, q));
        }
        assert_eq!(starts.len(), inputs, "{context}: every start value");
        check_result(packed, &context, g);

        let undone = format!("{name}_undone");
        let (snapshot, packed) = around_first_measure(module, &undone, inputs, &[inputs as u64; 4]);
        let state = live_state(&snapshot, &widths, &format!("{undone} {level}"));
        assert_uniform(&state, inputs, &format!("{undone} {level}"));
        for (values, _) in &state {
            let &[x0, y, q, fault, n] = &values[..] else { unreachable!("five registers") };
            assert_eq!((n, fault), (x0, 0), "{undone} {level}: y = {y}, q = {q}");
        }
        check_result(packed, &undone, |x0, _, _| x0);
    }
}

/// One test per update, so that they run in parallel; the list must be the one `inplace.c` has.
macro_rules! updates {
    ($($name:ident),* $(,)?) => {
        const NAMES: &[&str] = &[$(stringify!($name)),*];
        $(
            #[test]
            fn $name() {
                check_update(stringify!($name));
            }
        )*
    };
}

mod update {
    use super::check_update;

    updates!(
        add,
        sub,
        xor,
        not,
        negate,
        increment,
        times3,
        rotate,
        rotate3,
        composed,
        subtracted_from,
        controlled_add,
        controlled_composed,
        controlled_either,
    );

    #[test]
    fn every_update_of_inplace_c_is_tested() {
        assert_eq!(NAMES, super::updates().as_slice());
    }
}

/// A byte swap and a multiplication on a 16-bit register, every value of it in superposition, in place.
#[test]
fn a_byte_swap_is_inverted_at_sixteen_bits() {
    let inputs = 1usize << WIDE_BITS;
    let expected = native("swapped");
    assert_eq!(expected.len(), inputs, "native swapped");
    for (level, module) in modules() {
        let (snapshot, packed) = around_first_measure(module, "swapped", inputs, &[inputs as u64; 2]);
        let state = live_state(&snapshot, &[WIDE_BITS, FAULT_BITS, WIDE_BITS], &format!("swapped {level}"));
        assert_uniform(&state, inputs, &format!("swapped {level}"));
        for (values, _) in &state {
            let &[x0, fault, n] = &values[..] else { unreachable!("three registers") };
            assert_eq!((n, fault), (expected[x0 as usize], 0), "swapped {level}: x0 = {x0}");
        }
        let mask = (1 << WIDE_BITS) - 1;
        let (n, x0, fault) = (packed & mask, packed >> WIDE_BITS & mask, packed >> (2 * WIDE_BITS));
        assert_eq!((n, fault), (expected[x0 as usize], 0), "swapped {level}: the whole run");
    }
}
