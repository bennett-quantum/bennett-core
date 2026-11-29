//! An apply to a block through the CLI (`fixtures/apply-block.bn`): the simulator gives `(x + 1) mod 4`
//! for `x = 2`, with a step report under `--stats`; the counting device, the OpenQASM writer and
//! `--apply-circuit auto` run the gate emitter's circuit for it and give the same result. A program that reads
//! its fault register goes on with the counter's simulated outcomes, where synthetic bits stop it. On a
//! superposed input (`fixtures/apply-block-coherent.bn`) the OpenQASM file, replayed, gives the simulator's
//! state, amplitude for amplitude, and its gates are the counter's.

#[path = "../../exec/tests/support/tolerance.rs"]
mod tolerance;

use std::collections::BTreeMap;
use std::process::Command;

use bennett_exec::{Executor, Options, Outcome};
use num_complex::Complex64;

const FIXTURE: &str = "tests/fixtures/apply-block.bn";

fn bennett(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_bennett"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("run")
        .args(args)
        .output()
        .expect("ran bennett")
}

#[test]
fn the_simulator_evaluates_it_and_reports_its_steps() {
    let output = bennett(&["--stats", FIXTURE, "--arg", "0"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = String::from_utf8(output.stdout).expect("text");
    assert!(report.starts_with("result: 3\n"), "{report}");
    assert!(
        report.contains("\n  apply 1 @inc budget 20: 1 inputs, largest step count 6, 0 at the budget\n"),
        "{report}"
    );
}

fn text(output: &std::process::Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

#[test]
fn the_counter_and_the_openqasm_writer_run_its_circuit() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("block-{}.qasm", std::process::id()));
    let target = path.to_str().expect("a UTF-8 path");
    for (device, args) in [
        ("count", vec!["--device", "count", "--count-outcomes", "simulated", FIXTURE]),
        ("qasm", vec!["--device", "qasm", "--qasm-output", target, FIXTURE]),
        ("apply-circuit", vec!["--apply-circuit", "auto", FIXTURE]),
    ] {
        let _ = std::fs::remove_file(&path);
        for check in ["0", "1"] {
            let mut args = args.clone();
            args.extend(["--arg", check]);
            let output = bennett(&args);
            let text = text(&output);
            assert!(output.status.success(), "{device}: {text}");
            assert!(text.contains("apply @inc uses definite control"), "{device}: {text}");
            assert!(text.contains("result: 3\n"), "{device}: {text}");
            let _ = std::fs::remove_file(&path);
        }
    }
    let output = bennett(&["--device", "count", "--count-outcomes", "simulated", FIXTURE, "--arg", "1"]);
    let text = text(&output);
    // The fault check measures the five fault qubits (all 0), then the result its two (3, lowest first).
    assert!(text.contains("measurement source: simulation (seed 0)\nmeasurement outcomes: 0000011\n"), "{text}");
    assert!(text.contains("Toffoli gates: 2\n"), "{text}");
}

#[test]
fn synthetic_bits_stop_a_program_that_reads_its_fault_register() {
    // Seed 0's synthetic bits begin with a 1, so the fault check reads a nonzero code and the program stops.
    let output = bennett(&["--device", "count", FIXTURE, "--arg", "1"]);
    let text = text(&output);
    assert!(text.contains("measurement source: synthetic bits (seed 0)"), "{text}");
    assert!(text.contains("result: 9\n"), "{text}");
}

/// The initial state is one basis configuration, so a limit of zero is refused before the run, by the
/// counter's simulation as by the OpenQASM writer's, even for a program without a gate
/// (`fixtures/startup.bn` returns 3).
#[test]
fn a_zero_configuration_limit_is_refused_before_the_run() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("zero-{}.qasm", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let target = path.to_str().expect("a UTF-8 path");
    for (device, args) in [
        ("count", vec!["--device", "count", "--count-outcomes", "simulated"]),
        ("qasm", vec!["--device", "qasm", "--qasm-output", target]),
    ] {
        let mut args = args.clone();
        args.extend(["tests/fixtures/startup.bn", "--max-configurations", "0"]);
        let output = bennett(&args);
        let text = text(&output);
        assert_eq!(output.status.code(), Some(2), "{device}: {text}");
        assert!(text.contains("would hold more than 0 basis configurations"), "{device}: {text}");
        assert!(!text.contains("result:"), "{device}: {text}");
        assert!(!path.exists(), "{device}");
    }
}

#[test]
fn count_outcomes_need_the_counter() {
    let output = bennett(&["--count-outcomes", "simulated", FIXTURE, "--arg", "0"]);
    assert!(!output.status.success());
    assert!(text(&output).contains("--count-outcomes requires --device count"), "{}", text(&output));
}

const COHERENT: &str = "tests/fixtures/apply-block-coherent.bn";

/// A replay of an OpenQASM file of the writer's statements: qubit declarations in order (qubit `i` of the
/// whole file is bit `i` of a basis configuration), `reset` of a register on the line after its declaration,
/// comments, and gates x, h, s, t under any number of `ctrl @`. A declaration leaves its qubits' state
/// unspecified: a register the next line does not reset starts at all ones, a definite state other than the
/// reset's zero, so a missing reset changes the replay. Any other reset sets qubits that may hold a value,
/// which the writer never emits: the replay refuses the file.
struct Replay {
    registers: Vec<(String, usize)>,
    state: BTreeMap<u128, Complex64>,
    gates: [u64; 3],
    rounding_gates: usize,
    peak: usize,
    depth: BTreeMap<usize, u64>,
}

impl Replay {
    fn run(lines: &[&str]) -> Result<Self, String> {
        let mut replay = Self {
            registers: Vec::new(),
            state: BTreeMap::from([(0, Complex64::new(1.0, 0.0))]),
            gates: [0; 3],
            rounding_gates: 0,
            peak: 0,
            depth: BTreeMap::new(),
        };
        // The register declared on the line before, the only one a reset may name.
        let mut fresh: Option<&str> = None;
        for &line in lines {
            let declared = fresh.take();
            if let Some(register) = line.strip_prefix("reset ") {
                if declared != Some(register.trim_end_matches(';')) {
                    return Err(format!("a reset of a register that may hold a value: {line}"));
                }
                continue;
            }
            if let Some(register) = declared {
                replay.start_unreset(register);
            }
            if line.is_empty() || line.starts_with("//") || line.starts_with("OPENQASM") || line.starts_with("include")
            {
                continue;
            }
            if let Some(declaration) = line.strip_prefix("qubit[") {
                let (width, name) = declaration.trim_end_matches(';').split_once("] ").expect("a declaration");
                replay.registers.push((name.to_owned(), width.parse().expect("a width")));
                replay.peak = replay.registers.iter().map(|(_, width)| width).sum();
                fresh = Some(name);
                continue;
            }
            replay.gate(line);
        }
        if let Some(register) = fresh {
            replay.start_unreset(register);
        }
        Ok(replay)
    }

    /// Sets every qubit of a register just declared and not reset to one: its start, uncounted.
    fn start_unreset(&mut self, register: &str) {
        let width = self.registers.iter().find(|(name, _)| name == register).expect("a declared register").1;
        let mask: u128 = (0..width).map(|index| 1u128 << self.qubit(&format!("{register}[{index}]"))).sum();
        self.state =
            std::mem::take(&mut self.state).into_iter().map(|(config, amplitude)| (config ^ mask, amplitude)).collect();
    }

    fn qubit(&self, operand: &str) -> usize {
        let (name, index) = operand.trim_end_matches(']').split_once('[').expect("an operand");
        let index: usize = index.parse().expect("an index");
        let mut offset = 0;
        for (register, width) in &self.registers {
            if register == name {
                assert!(index < *width, "{operand}");
                return offset + index;
            }
            offset += width;
        }
        panic!("undeclared register in {operand}")
    }

    fn gate(&mut self, line: &str) {
        let mut rest = line.trim_end_matches(';');
        let mut controls = 0;
        while let Some(inner) = rest.strip_prefix("ctrl @ ") {
            controls += 1;
            rest = inner;
        }
        let (name, operands) = rest.split_once(' ').expect("a gate and its operands");
        let qubits: Vec<usize> = operands.split(", ").map(|operand| self.qubit(operand)).collect();
        assert_eq!(qubits.len(), controls + 1, "{line}");
        let (&target, controls) = qubits.split_last().expect("a target");
        self.gates[controls.len()] += 1;
        self.rounding_gates += usize::from(matches!(name, "h" | "t"));
        let layer = 1 + qubits.iter().map(|qubit| self.depth.get(qubit).copied().unwrap_or(0)).max().expect("a qubit");
        self.depth.extend(qubits.iter().map(|&qubit| (qubit, layer)));
        let mask: u128 = controls.iter().map(|&qubit| 1u128 << qubit).sum();
        let bit = 1u128 << target;
        let half = Complex64::new(std::f64::consts::FRAC_1_SQRT_2, 0.0);
        let mut next: BTreeMap<u128, Complex64> = BTreeMap::new();
        for (&config, &amplitude) in &self.state {
            let mut add = |config: u128, amplitude: Complex64| *next.entry(config).or_default() += amplitude;
            if config & mask != mask {
                add(config, amplitude);
                continue;
            }
            let one = config & bit != 0;
            match name {
                "x" => add(config ^ bit, amplitude),
                "h" => {
                    add(config & !bit, amplitude * half);
                    add(config | bit, amplitude * if one { -half } else { half });
                }
                "s" if one => add(config, amplitude * Complex64::i()),
                "t" if one => add(config, amplitude * Complex64::from_polar(1.0, std::f64::consts::FRAC_PI_4)),
                "s" | "t" => add(config, amplitude),
                _ => panic!("a gate the replay does not know: {line}"),
            }
        }
        next.retain(|_, amplitude| *amplitude != Complex64::ZERO);
        self.state = next;
    }
}

/// The simulator's direct evaluation of the coherent fixture, as amplitudes over the file's qubits: the
/// registers x, o and the fault register are the file's first three, in allocation order; every other
/// qubit of the file (the circuit's scratch) is zero.
fn direct_evaluation() -> BTreeMap<u128, Complex64> {
    let source =
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(COHERENT)).expect("the fixture");
    let module = bennett_ir::load(&source).expect("a valid device program");
    let entry = module.function_named("main").expect("main");
    let mut simulator = Executor::new(&module, entry, &[], Options::default()).expect("starts");
    assert_eq!(simulator.run(), Outcome::Returned(Some(0)));
    let quantum = simulator.snapshot().quantum;
    let widths: Vec<u64> = quantum.wires.iter().map(|(wires, _)| wires.end - wires.start).collect();
    assert_eq!(widths, [2, 2, 5], "x, o and the fault register");
    let mut expected = BTreeMap::new();
    for (config, amplitude) in &quantum.amplitudes {
        let mut key = 0u128;
        let mut offset = 0;
        for (wires, bit) in &quantum.wires {
            for wire in 0..wires.end - wires.start {
                let global = bit + wire;
                let value = config[(global / 64) as usize] >> (global % 64) & 1;
                key |= u128::from(value) << (offset + wire);
            }
            offset += wires.end - wires.start;
        }
        expected.insert(key, *amplitude);
    }
    expected
}

fn largest_difference(left: &BTreeMap<u128, Complex64>, right: &BTreeMap<u128, Complex64>) -> f64 {
    let zero = Complex64::new(0.0, 0.0);
    left.keys()
        .chain(right.keys())
        .map(|key| (left.get(key).unwrap_or(&zero) - right.get(key).unwrap_or(&zero)).norm())
        .fold(0.0, f64::max)
}

/// The OpenQASM file of an apply to a block on a superposed input, replayed, gives the simulator's state:
/// four configurations of amplitude 1/2 with distinct phases, o = (x + 1) mod 4, faults and scratch zero.
/// Its gate counts, peak and depth are the counter's for the same run. Without the first gate that writes
/// the output register, the replay no longer gives that state.
#[test]
fn the_openqasm_file_replays_to_the_direct_evaluation() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("coherent-{}.qasm", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let target = path.to_str().expect("a UTF-8 path");
    let output = bennett(&["--device", "qasm", "--qasm-output", target, COHERENT]);
    assert!(output.status.success(), "{}", text(&output));
    let file = std::fs::read_to_string(&path).expect("the OpenQASM file");
    std::fs::remove_file(&path).expect("remove the OpenQASM file");
    let lines: Vec<&str> = file.lines().collect();

    let expected = direct_evaluation();
    assert_eq!(expected.len(), 4, "{expected:?}");
    let replay = Replay::run(&lines).expect("the writer's statements");
    assert_eq!(replay.registers.iter().map(|(_, width)| *width).take(3).collect::<Vec<_>>(), [2, 2, 5]);
    // The direct fixture prepares its two input qubits with two H gates and one T.
    let rounding_gates = replay.rounding_gates + 3;
    assert!(
        largest_difference(&replay.state, &expected) <= tolerance::amplitudes(rounding_gates),
        "{:?}\n{expected:?}",
        replay.state
    );
    assert_eq!(replay.gates, [8, 8, 2], "{file}");

    let counted = bennett(&["--device", "count", "--count-outcomes", "simulated", COHERENT]);
    let counted = text(&counted);
    let depth = replay.depth.values().max().expect("gates");
    let [one, two, toffoli] = replay.gates;
    let report = format!(
        "one-qubit gates: {one}\ntwo-qubit gates: {two}\nToffoli gates: {toffoli}\npeak qubits: {}\ndepth: {depth}\n",
        replay.peak
    );
    assert!(counted.contains(&report), "{report}\n{counted}");

    let output_register = &replay.registers[1].0;
    let writes_output =
        |line: &&str| line.rsplit(", ").next().is_some_and(|target| target.starts_with(&format!("{output_register}[")));
    let first = lines.iter().position(|line| !line.starts_with("qubit[") && writes_output(line)).expect("a gate on o");
    let mut mutated = lines.clone();
    mutated.remove(first);
    let without = Replay::run(&mutated).expect("the writer's statements");
    assert!(largest_difference(&without.state, &expected) > 0.1, "without {}", lines[first]);

    // A reset of the output register after the gates would erase the result: the replay refuses it.
    let reset = format!("reset {output_register};");
    let mut erased = lines.clone();
    erased.push(&reset);
    assert!(Replay::run(&erased).is_err(), "with {reset} appended");

    // Without the reset that prepares a register, the register may start nonzero: the replay starts it at
    // all ones and no longer gives the state, for every reset of the file, the output's first.
    let mut resets: Vec<usize> = (0..lines.len()).filter(|&index| lines[index].starts_with("reset ")).collect();
    assert_eq!(resets.len(), replay.registers.len(), "a reset after every declaration\n{file}");
    assert!(resets.iter().any(|&index| lines[index] == reset), "{file}");
    resets.sort_by_key(|&index| lines[index] != reset);
    for index in resets {
        let mut unprepared = lines.clone();
        unprepared.remove(index);
        let without = Replay::run(&unprepared).expect("the writer's statements");
        assert!(largest_difference(&without.state, &expected) > 0.1, "without {}", lines[index]);
    }
}
