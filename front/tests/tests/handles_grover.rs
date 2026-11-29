//! Grover search over ordinary C predicates in the handle interface (`front/tests/handles/grover.c`), the port of the
//! marker interface's `grover.rs`: the state just before measurement against sin((2k + 1)θ) for several iteration
//! counts, at `-O0` and `-O2`; the measured frequency of solutions over seeds; the predicate as the applied ordinary
//! function of each `apply`; and the gate emitter's circuit for the predicate against the device's direct
//! evaluation, step by step through a search. Budgets as in `handles_device.rs`: a measuring build gives the
//! predicate's budget name an unbounded value, the step report gives the most steps its applies used, and the result
//! build gives the name that count.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use bennett_emit::{ApplyMode, GateCompiler};
use bennett_exec::{Executor, Outcome, Snapshot};
use bennett_front_tests::{
    CLANG_FLAGS, CLANG_O2_FLAGS, REGION_BUDGET, STACK_BYTES, entry, front, native_build, options, out_dir, root,
};
use bennett_ir::{Inst, ValidModule};

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];

/// The search register's width and the search space.
const BITS: u32 = u8::BITS;
const N: usize = 1 << BITS;

/// The fault register's width (`bq_fault_alloc`).
const FAULT_BITS: u32 = 5;

/// How far an amplitude may be from the formula: rounding after a few hundred gates.
const TOLERANCE: f64 = 1e-9;

/// Runs per measured frequency.
const RUNS: u64 = 200;

/// How many standard deviations of the binomial count a measured frequency may be off.
const DEVIATIONS: f64 = 5.0;

/// The searches, with the predicate each applies.
const SEARCHES: [(&str, &str); 2] =
    [("search_one_solution", "one_solution_of"), ("search_digit_sum_12", "digit_sum_12_of")];

fn source() -> PathBuf {
    root().join("front/tests/handles/grover.c")
}

fn checked(command: &mut Command) {
    let output = command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"));
    assert!(output.status.success(), "{command:?}:\n{}", String::from_utf8_lossy(&output.stderr));
}

/// `grover.c` at `flags` with the predicate's budget `budget` (a C expression).
fn compile(tag: &str, flags: &[&str], budget: &str) -> ValidModule {
    let bitcode = out_dir().join(format!("handles_grover_{tag}.bc"));
    let device = out_dir().join(format!("handles_grover_{tag}.bn"));
    checked(
        Command::new(front().with_file_name("bennett-cc"))
            .args(flags)
            .arg(format!("-DBQ_BUDGET_predicate={budget}"))
            .arg("-o")
            .arg(&bitcode)
            .arg(source()),
    );
    checked(
        Command::new(front())
            .arg(&bitcode)
            .arg("-o")
            .arg(&device)
            .arg(format!("--region-budget={REGION_BUDGET}"))
            .arg(format!("--stack-bytes={STACK_BYTES}")),
    );
    let text = std::fs::read_to_string(&device).unwrap_or_else(|e| panic!("cannot read {device:?}: {e}"));
    bennett_ir::load(&text).unwrap_or_else(|e| panic!("{tag}: invalid device program: {e}"))
}

/// The measuring build at each level: the predicate's budget unbounded.
fn measuring() -> &'static [(&'static str, ValidModule)] {
    static MODULES: OnceLock<Vec<(&'static str, ValidModule)>> = OnceLock::new();
    MODULES.get_or_init(|| {
        LEVELS
            .into_iter()
            .map(|(level, flags)| (level, compile(&format!("{level}_measuring"), flags, "BQ_UNBOUNDED")))
            .collect()
    })
}

fn measuring_at(level: &str) -> &'static ValidModule {
    &measuring().iter().find(|(l, _)| *l == level).unwrap_or_else(|| panic!("no level {level}")).1
}

/// The values of predicate `which` (0: one_solution, 1: digit_sum_12) for every x, from the native build.
fn predicate(which: usize) -> Vec<bool> {
    static TABLE: OnceLock<Vec<[bool; 2]>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let executable = native_build(&source(), "handles_grover", &["-DNATIVE"]);
        let output = Command::new(&executable).output().unwrap_or_else(|e| panic!("native grover: {e}"));
        assert!(output.status.success(), "native grover failed");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| {
                let mut fields = line.split(' ').map(|f| f == "1");
                [fields.next().unwrap_or(false), fields.next().unwrap_or(false)]
            })
            .collect()
    });
    assert_eq!(table.len(), N);
    table.iter().map(|row| row[which]).collect()
}

/// sin²((2k + 1)θ) with sin θ = √(M/N).
fn success(solutions: usize, iterations: u64) -> f64 {
    let theta = (solutions as f64 / N as f64).sqrt().asin();
    ((2 * iterations + 1) as f64 * theta).sin().powi(2)
}

fn executor<'m>(module: &'m ValidModule, search: &str, iterations: u64, seed: u64) -> Executor<'m> {
    let mut executor = Executor::new(module, entry(module, search), &[iterations], options(seed))
        .unwrap_or_else(|e| panic!("@{search}: {e}"));
    executor.keep_apply_reports();
    executor
}

fn at_measurement(module: &ValidModule, snapshot: &Snapshot) -> bool {
    let frame = snapshot.classical.frames.last().expect("a frame");
    matches!(module.function(frame.func).block(frame.block).insts.get(frame.inst), Some(Inst::MeasureSlice { .. }))
}

/// The value of each live register (x, flag, fault) in one basis configuration.
fn registers(snapshot: &Snapshot, config: &[u64]) -> Vec<u64> {
    let quantum = &snapshot.quantum;
    let word_bits = u64::from(u64::BITS);
    snapshot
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
                    let bit = first + (wire - wires.start);
                    (config[(bit / word_bits) as usize] >> (bit % word_bits) & 1) << i
                })
                .sum()
        })
        .collect()
}

/// The state just before the first measurement after `iterations` iterations: every solution has amplitude
/// sin((2k + 1)θ)/√M and every other value cos((2k + 1)θ)/√(N - M), the flag and the fault register 0; each of the
/// `iterations` applies evaluated the predicate on all N inputs.
fn check_state(module: &ValidModule, search: &str, solutions: &[bool], iterations: u64) -> f64 {
    let m = solutions.iter().filter(|&&s| s).count();
    let angle = (2 * iterations + 1) as f64 * (m as f64 / N as f64).sqrt().asin();
    let mut executor = executor(module, search, iterations, 0);
    let snapshot = loop {
        let snapshot = executor.snapshot();
        if at_measurement(module, &snapshot) {
            break snapshot;
        }
        assert_eq!(executor.step(), None, "@{search}({iterations}) reaches its measurement");
    };
    let inputs: Vec<u64> = executor.apply_reports().iter().map(|r| r.inputs).collect();
    assert_eq!(inputs, vec![N as u64; iterations as usize], "@{search}({iterations}): one apply per iteration");
    let widths: Vec<u32> = snapshot.classical.handles.1.iter().map(|&(_, _, w)| w).collect();
    assert_eq!(widths, [BITS, 1, FAULT_BITS], "@{search}: x, flag, fault");
    let mut probability = 0.0;
    let mut total = 0.0;
    for (config, amplitude) in &snapshot.quantum.amplitudes {
        let [x, flag, fault] = registers(&snapshot, config)[..] else { unreachable!("three registers") };
        assert_eq!((flag, fault), (0, 0), "@{search}({iterations}): x = {x}");
        let solution = solutions[x as usize];
        let expected = if solution { angle.sin() / (m as f64).sqrt() } else { angle.cos() / ((N - m) as f64).sqrt() };
        assert!(
            (amplitude.re - expected).abs() <= TOLERANCE && amplitude.im.abs() <= TOLERANCE,
            "@{search}({iterations}): x = {x} has {amplitude}, not {expected}"
        );
        total += amplitude.norm_sqr();
        if solution {
            probability += amplitude.norm_sqr();
        }
    }
    // A value whose amplitude is 0 is not in the state; the ones that are carry all the probability.
    assert!((total - 1.0).abs() <= TOLERANCE, "@{search}({iterations}): {total}");
    assert!((probability - success(m, iterations)).abs() <= TOLERANCE, "@{search}({iterations}): {probability}");
    probability
}

fn check_search(search: &str, which: usize, iteration_counts: &[u64], measured: u64) {
    let solutions = predicate(which);
    let m = solutions.iter().filter(|&&s| s).count();
    for (_, module) in measuring() {
        for &iterations in iteration_counts {
            check_state(module, search, &solutions, iterations);
        }
    }
    // Measured: the frequency of solutions over seeds, against the formula.
    let module = measuring_at("O0");
    let p = success(m, measured);
    let found = (0..RUNS)
        .filter(|&seed| match executor(module, search, measured, seed).run() {
            Outcome::Returned(Some(packed)) => {
                assert_eq!(packed >> BITS, 0, "@{search}({measured}), seed {seed}: a fault");
                solutions[(packed & ((1 << BITS) - 1)) as usize]
            }
            other => panic!("@{search}({measured}), seed {seed}: {other:?}"),
        })
        .count();
    let allowed = DEVIATIONS * (p * (1.0 - p) * RUNS as f64).sqrt() + 1.0;
    assert!(
        (found as f64 - p * RUNS as f64).abs() <= allowed,
        "@{search}({measured}): {found} of {RUNS} found a solution, expected {p} of them"
    );
}

#[test]
fn grover_finds_the_one_solution_of_an_ordinary_predicate() {
    assert_eq!(predicate(0).iter().filter(|&&s| s).count(), 1);
    // The optimum for M = 1 is about π/4 √N ≈ 12 iterations.
    // Six give about 0.53: the frequency then shows a wrong count of iterations or a wrong phase.
    check_search("search_one_solution", 0, &[0, 1, 2, 6, 12], 6);
}

#[test]
fn grover_finds_one_of_several_solutions_of_an_ordinary_predicate() {
    let m = predicate(1).iter().filter(|&&s| s).count();
    assert!(m > 4, "{m} solutions");
    check_search("search_digit_sum_12", 1, &[0, 1, 2, 3, 5], 1);
}

/// The predicate runs as an ordinary function: the function each search applies, run as an ordinary function,
/// computes the predicate on every x, as the native build does.
#[test]
fn the_predicate_is_an_applied_ordinary_function() {
    let module = measuring_at("O0");
    for (which, (_, function)) in SEARCHES.into_iter().enumerate() {
        let solutions = predicate(which);
        for (x, &solution) in solutions.iter().enumerate() {
            let mut executor = Executor::new(module, entry(module, function), &[x as u64], options(0)).expect("starts");
            assert_eq!(executor.run(), Outcome::Returned(Some(u128::from(solution))), "@{function}({x})");
        }
    }
}

/// The digit-sum search with the predicate compiled to gates by the emitter: after every `apply` and before the
/// measurement the state equals the direct evaluation's, the classical state too, and no register was released
/// while not 0 before the measurement.
#[test]
fn emitted_grover_matches_direct_evaluation_for_the_digit_sum_predicate() {
    let iterations = 2;
    let (search, _) = SEARCHES[1];
    // The measuring run's most steps for the predicate's applies is the result build's budget.
    let mut measuring = executor(measuring_at("O0"), search, iterations, 0);
    assert!(matches!(measuring.run(), Outcome::Returned(Some(_))));
    let budget = measuring.apply_reports().iter().filter_map(|r| r.largest).max().expect("a measured apply");
    let module = compile("O0_result", CLANG_FLAGS, &budget.to_string());
    let mut direct = executor(&module, search, iterations, 0);
    let mut emitted = executor(&module, search, iterations, 0);
    let mut compiler = GateCompiler::quiet(ApplyMode::Automatic);
    let mut applies = 0;
    loop {
        let before = direct.snapshot();
        let frame = before.classical.frames.last().expect("active frame");
        let next = module.function(frame.func).block(frame.block).insts.get(frame.inst);
        if matches!(next, Some(Inst::MeasureSlice { .. })) {
            assert!(before.quantum.distance(&emitted.snapshot().quantum).expect("same live registers") <= TOLERANCE);
            assert_eq!(emitted.stats().nonzero_releases, 0, "no release of a register that was not 0 before measuring");
        }
        let expected = direct.step();
        assert_eq!(emitted.step_emitted(&mut compiler), expected);
        if matches!(next, Some(Inst::ApplyBlock { .. })) {
            applies += 1;
            let (expected, actual) = (direct.snapshot(), emitted.snapshot());
            assert_eq!(expected.classical, actual.classical, "apply {applies}");
            assert!(
                expected.quantum.distance(&actual.quantum).expect("same live registers") <= TOLERANCE,
                "apply {applies}"
            );
        }
        if let Some(outcome) = expected {
            assert!(matches!(outcome, Outcome::Returned(Some(_))), "{outcome:?}");
            break;
        }
    }
    assert_eq!(applies, iterations, "one apply per iteration");
    // After the measurement x is released holding the measured value, on both runs alike.
    assert_eq!(emitted.stats().nonzero_release_weight, direct.stats().nonzero_release_weight);
}
