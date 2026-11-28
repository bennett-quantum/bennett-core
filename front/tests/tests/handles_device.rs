//! The milestone programs of the handle interface on the device (`examples/handles/`: the thesis program, Grover
//! over a C predicate, Shor for 15), each linked with musl by `rt/musl/link.py` through `bennett-cc` and
//! `bennett-front` and run by the simulator, at `-O0` and `-O2`. As natively (`handles_native.rs`), a measuring build
//! gives every budget name its own unbounded value, the device's step report (`docs/HANDLES.md`, section 7, D16)
//! gives the most steps each `apply` used, and the result build gives each name that count: the result runs print
//! what the measuring runs print, seed by seed; one step less ends an input at the budget. Both levels print the same, seed by seed, and what they print is in the native stand-in's
//! comparison class (`docs/HANDLES.md`, section 7): the same result lines where the stand-in's are certain, and
//! outcomes the stand-in gives a nonzero probability where they are random. Since a wrong oracle can print lines of
//! that class, the distributions are compared too: just before the first measurement after each `apply` of the
//! measured register's width, the probabilities of that register's values are read from the simulator's state and
//! compared with the stand-in's table (`same_distribution`). Every `apply` of these programs runs on
//! the simulator's direct evaluation; the counter refuses `apply` to a block by name until the gate emitter takes
//! it (D17), and its synthetic bits for the fault register end each program at its first fault check, so the
//! Toffoli and qubit counts are not measured here.
use bennett_exec::{Executor, Options, Outcome, Snapshot};
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, clang, out_dir, root};
use bennett_ir::{Inst, Operand};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Once, OnceLock};

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
const SEEDS: [u64; 3] = [1, 2, 3];
/// A bound on the steps of a whole run, far above the programs' (measured with seed 1: at most 70,822 steps, Grover at
/// `-O0`; Shor's three attempts 62,868).
const RUN_BUDGET: u64 = 2_000_000_000;
/// How far a probability read from the device may lie from the stand-in's: the stand-in prints six decimals and
/// leaves out outcomes below 5 10^-7, so each printed or missing value is within 5 10^-7 of its own probability.
const TOLERANCE: f64 = 1e-6;
/// Basis configurations. The simulator keeps a released register's qubits as unnamed columns (the partial trace),
/// so Shor's residue register, released entangled with the exponent register in each attempt, multiplies the
/// configurations by its 4 values per attempt: at most 256 in the first attempt, 4^(k-1) 256 in attempt k
/// (measured: 4,096 in the third). This allows five attempts; the seeds below need at most three.
const MAX_CONFIGURATIONS: usize = 1 << 16;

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

/// `source` linked with musl at `flags` with the budget definitions `budgets`: the device program.
fn link(source: &Path, name: &str, flags: &[&str], budgets: &[(&str, String)]) -> bennett_ir::ValidModule {
    musl_built();
    let file = out_dir().join(format!("{name}.bn"));
    let mut command = Command::new("python3");
    command.arg(root().join("rt/musl/link.py")).arg(source).arg("-o").arg(&file);
    let include = format!("-I{}", examples().display());
    let defines: Vec<String> = budgets.iter().map(|(n, v)| format!("-DBQ_BUDGET_{n}={v}")).collect();
    for flag in flags.iter().copied().chain([include.as_str()]).chain(defines.iter().map(String::as_str)) {
        command.arg(format!("--clang-flag={flag}"));
    }
    let linked = command.output().expect("musl link");
    assert!(linked.status.success(), "{name}: {}", String::from_utf8_lossy(&linked.stderr));
    bennett_ir::load(&std::fs::read_to_string(&file).expect("device text")).expect("valid device program")
}

/// The joint probabilities of the values of several registers, in handle order.
type Distribution = BTreeMap<Vec<u64>, f64>;

/// One run: the outcome, the console, per `apply` (budget, inputs, largest count, inputs at the budget), and the
/// distributions read before measurements (`run`).
#[derive(Debug, Clone, PartialEq)]
struct Run {
    outcome: Outcome,
    console: String,
    applies: Vec<(u64, u64, Option<u64>, u64)>,
    before: Vec<Distribution>,
}

/// The run with `seed`; with `observe`, a width, also the distributions read before measurements: just before the
/// first `measure` of that many qubits (a constant count) after each `apply`, the joint distribution of the live
/// registers that wide, from the simulator's state.
///
/// A snapshot at every step would copy all of memory each time, so the run is made twice with the same seed, which
/// repeats it exactly. The first run notes each step after the first `apply` that reduces the stored configurations,
/// as the measurement of a register in a superposition does; the second takes a snapshot just before those steps
/// only and reads the distribution where the next instruction is such a `measure`. A measurement of a register
/// with a certain value reduces nothing and is not read, so a program that measures one where the stand-in's
/// table has several outcomes gives fewer distributions than measurements.
fn run(module: &bennett_ir::ValidModule, seed: u64, observe: Option<u32>) -> Run {
    let entry = module.function_named("__bennett_entry").expect("entry");
    let options =
        Options { budget: Some(RUN_BUDGET), max_configurations: Some(MAX_CONFIGURATIONS), seed, ..Options::default() };
    let start = || {
        let mut executor = Executor::new(module, entry, &[], options).expect("starts");
        executor.keep_apply_reports();
        executor
    };
    let mut executor = start();
    let mut reducing = Vec::new();
    let outcome = loop {
        let (steps, configurations) = (executor.stats().steps, executor.stats().configurations);
        let ended = executor.step();
        if observe.is_some() && !executor.apply_reports().is_empty() && executor.stats().configurations < configurations
        {
            reducing.push(steps);
        }
        if let Some(outcome) = ended {
            break outcome;
        }
    };
    let applies = executor.apply_reports().iter().map(|r| (r.budget, r.inputs, r.largest, r.at_budget)).collect();
    let console = String::from_utf8_lossy(executor.tape()).into_owned();
    let mut before = Vec::new();
    if let Some(width) = observe {
        let mut replay = start();
        // The number of `apply` reports when the last distribution was read.
        let mut read_at = 0;
        for steps in reducing {
            while replay.stats().steps < steps {
                assert!(replay.step().is_none(), "the replay ends before step {steps}");
            }
            if replay.apply_reports().len() == read_at {
                continue;
            }
            let snapshot = replay.snapshot();
            let frame = snapshot.classical.frames.last().expect("a frame");
            let next = module.function(frame.func).block(frame.block).insts.get(frame.inst);
            if let Some(Inst::MeasureSlice { bits: Operand::Const(bits), .. }) = next
                && bits.value() == u128::from(width)
            {
                before.push(registers_of_width(&snapshot, width));
                read_at = replay.apply_reports().len();
            }
        }
    }
    Run { outcome, console, applies, before }
}

/// The joint distribution of the live registers `width` qubits wide in the snapshot, in handle order: the sum of
/// the squared magnitudes of the amplitudes of the configurations that hold each tuple of values. A handle names its
/// register's head column `c` in its low 32 bits, the register's qubit `i` is the wire `c * 2^32 + i`, and the wire
/// table gives each wire's bit of the configurations (`docs/DESIGN.md`, "Running a program").
fn registers_of_width(snapshot: &Snapshot, width: u32) -> Distribution {
    let quantum = &snapshot.quantum;
    let live = snapshot.classical.handles.1.iter().filter(|&&(_, _, w)| w == width);
    let registers: Vec<Vec<u64>> = live
        .map(|&(_, register, _)| {
            let head = register & u64::from(u32::MAX);
            let bit = |wire: u64| {
                let (wires, first) = quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("bound");
                first + (wire - wires.start)
            };
            (0..u64::from(width)).map(|i| bit(head << 32 | i)).collect()
        })
        .collect();
    let mut distribution = Distribution::new();
    for (config, amplitude) in &quantum.amplitudes {
        let value = |bits: &Vec<u64>| -> u64 {
            bits.iter().enumerate().map(|(i, &b)| (config[(b / 64) as usize] >> (b % 64) & 1) << i).sum()
        };
        *distribution.entry(registers.iter().map(value).collect()).or_insert(0.0) += amplitude.norm_sqr();
    }
    distribution
}

/// Whether two distributions give every outcome the same probability within `TOLERANCE` (a missing outcome has 0).
fn same_distribution<K: Ord>(got: &BTreeMap<K, f64>, want: &BTreeMap<K, f64>) -> bool {
    let p = |map: &BTreeMap<K, f64>, k: &K| map.get(k).copied().unwrap_or(0.0);
    got.keys().chain(want.keys()).all(|k| (p(got, k) - p(want, k)).abs() <= TOLERANCE)
}

/// A distribution of one register, keyed by its value.
fn single(distribution: &Distribution) -> BTreeMap<u64, f64> {
    let value = |values: &[u64]| -> u64 {
        let [value] = values.try_into().expect("one register");
        value
    };
    distribution.iter().map(|(values, &p)| (value(values), p)).collect()
}

/// The program at one level: measured, built with the counts, run with every seed; the result runs (asserted equal
/// to the measuring runs) and the largest count per budget name. Checks that one step less ends an input at the
/// budget.
fn measured_runs(source: &Path, budgets: &[&str], width: u32, level: &str, flags: &[&str]) -> (Vec<Run>, Vec<u64>) {
    let label = source.file_stem().expect("name").to_string_lossy().into_owned();
    let mark = |i: usize| u64::MAX - i as u64;
    let measuring: Vec<(&str, String)> =
        budgets.iter().enumerate().map(|(i, name)| (*name, format!("(BQ_UNBOUNDED-{i})"))).collect();
    let module = link(source, &format!("handles-device-{label}-{level}-measure"), flags, &measuring);
    let runs: Vec<Run> = SEEDS.iter().map(|&seed| run(&module, seed, None)).collect();
    let mut most = vec![0u64; budgets.len()];
    for apply in runs.iter().flat_map(|r| &r.applies) {
        let (budget, inputs, largest, at_budget) = *apply;
        let i = (0..budgets.len()).find(|&i| budget == mark(i)).unwrap_or_else(|| panic!("{label}: {apply:?}"));
        assert_eq!(at_budget, 0, "{label} {level}: an unbounded apply reached its budget: {apply:?}");
        assert!(inputs >= 1, "{label} {level}: {apply:?}");
        most[i] = most[i].max(largest.expect("a count"));
    }
    let defined = |counts: &[u64]| -> Vec<(&str, String)> {
        budgets.iter().zip(counts).map(|(name, steps)| (*name, steps.to_string())).collect()
    };
    let result = link(source, &format!("handles-device-{label}-{level}-result"), flags, &defined(&most));
    let results: Vec<Run> = SEEDS.iter().map(|&seed| run(&result, seed, Some(width))).collect();
    for (seed, (got, measuring)) in SEEDS.iter().zip(results.iter().zip(&runs)) {
        assert_eq!(
            (&got.outcome, &got.console),
            (&measuring.outcome, &measuring.console),
            "{label} {level} seed {seed}: the measured budgets change the result"
        );
        let inputs = |r: &Run| r.applies.iter().map(|a| (a.1, a.3)).collect::<Vec<_>>();
        assert_eq!(inputs(got), inputs(measuring), "{label} {level} seed {seed}");
    }
    // One step less: some input of an apply with that budget ends at the budget (the program reads the fault only
    // with the probability of those inputs, so its output is not asserted).
    for i in 0..budgets.len() {
        let mut short = most.clone();
        short[i] -= 1;
        let module = link(source, &format!("handles-device-{label}-{level}-short{i}"), flags, &defined(&short));
        let got = run(&module, SEEDS[0], None);
        let first = got.applies.iter().find(|a| a.0 == short[i]).unwrap_or_else(|| panic!("{label} {level}: {got:?}"));
        assert!(first.3 > 0, "{label} {level}: one step less ends no input at the budget: {got:?}");
    }
    (results, most)
}

/// The program at both levels; the two print the same with every seed. Returns the runs of both levels, the
/// distributions read before measurements of `width` qubits.
fn on_the_device(file: &str, budgets: &[&str], width: u32) -> Vec<Run> {
    let source = examples().join(file);
    let levels: Vec<(Vec<Run>, Vec<u64>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = LEVELS
            .iter()
            .map(|(level, flags)| {
                let source = &source;
                scope.spawn(move || measured_runs(source, budgets, width, level, flags))
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("level")).collect()
    });
    for (seed, (a, b)) in SEEDS.iter().zip(levels[0].0.iter().zip(&levels[1].0)) {
        assert_eq!((&a.outcome, &a.console), (&b.outcome, &b.console), "{file} seed {seed}: -O0 and -O2 differ");
    }
    levels.into_iter().flat_map(|(runs, _)| runs).collect()
}

/// The native stand-in's run of `file` with `seed` (every budget unbounded): standard output, probability tables
/// included (`BQ_PROBS`), and status.
fn standin(file: &str, budgets: &[&str], seed: u64) -> (String, i32) {
    let label = file.trim_end_matches(".c");
    let executable = out_dir().join(format!("handles-device-standin-{label}"));
    let include = root().join("front/include");
    let mut command = Command::new(clang());
    command
        .args(["-std=gnu11", "-O2", "-fsanitize-coverage=trace-pc-guard,pc-table,no-prune"])
        .arg(format!("-I{}", include.display()))
        .arg(format!("-I{}", examples().display()))
        .args(budgets.iter().map(|n| format!("-DBQ_BUDGET_{n}=BQ_UNBOUNDED")))
        .arg(examples().join(file))
        .arg(root().join("front/tests/handles/standin.c"))
        .args(["-lm", "-o"])
        .arg(&executable);
    let built = command.output().expect("clang");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let ran = Command::new(&executable).env("BQ_SEED", seed.to_string()).env("BQ_PROBS", "1").output().expect("run");
    (String::from_utf8_lossy(&ran.stdout).into_owned(), ran.status.code().expect("status"))
}

/// The probability tables `P[measure k]: y:p ...` of the stand-in's output, in order.
fn tables(stdout: &str) -> Vec<BTreeMap<u64, f64>> {
    let parse = |entry: &str| -> (u64, f64) {
        let (y, p) = entry.split_once(':').unwrap_or_else(|| panic!("{entry}"));
        (y.parse().expect("outcome"), p.parse().expect("probability"))
    };
    let rows = stdout.lines().filter_map(|l| l.strip_prefix("P[measure ")?.split_once("]:"));
    rows.map(|(_, entries)| entries.split_whitespace().map(parse).collect()).collect()
}

fn results(stdout: &str) -> Vec<&str> {
    stdout.lines().filter(|l| !l.starts_with("P[")).collect()
}

#[test]
fn the_thesis_program_runs_on_the_device() {
    let budgets = ["negate"];
    let (native, status) = standin("thesis.c", &budgets, SEEDS[0]);
    assert_eq!(status, 0);
    let correlated = |line: &str| line.ends_with("q = 0, r = 1") || line.ends_with("q = 1, r = 0");
    let shots = results(&native);
    assert!(shots.iter().all(|l| correlated(l)), "{native}");
    // Each shot measures the fault register, then q (1/2 each), then r: certainly the negation of the q measured.
    let found = tables(&native);
    assert_eq!(found.len(), 3 * shots.len(), "{native}");
    for (shot, triple) in shots.iter().zip(found.chunks(3)) {
        let r: u64 = shot.rsplit_once("r = ").and_then(|(_, r)| r.parse().ok()).expect("r");
        assert!(same_distribution(&triple[1], &BTreeMap::from([(0, 0.5), (1, 0.5)])), "{native}");
        assert!(same_distribution(&triple[2], &BTreeMap::from([(r, 1.0)])), "{native}");
    }
    let entangled = Distribution::from([(vec![0, 1], 0.5), (vec![1, 0], 0.5)]);
    for run in on_the_device("thesis.c", &budgets, 1) {
        assert_eq!(run.outcome, Outcome::Returned(Some(0)), "{run:?}");
        let lines = results(&run.console);
        assert_eq!(lines.len(), 8, "{run:?}");
        for (k, line) in lines.iter().enumerate() {
            assert!(line.starts_with(&format!("shot {k}: ")) && correlated(line), "{run:?}");
        }
        assert_eq!(run.applies.len(), 8, "{run:?}");
        assert!(run.applies.iter().all(|a| a.1 == 2), "{run:?}");
        // Before each shot's first measurement of one qubit, q and r jointly.
        assert_eq!(run.before.len(), 8, "{run:?}");
        assert!(run.before.iter().all(|d| same_distribution(d, &entangled)), "{:?}", run.before);
    }
}

#[test]
fn grover_over_a_c_predicate_runs_on_the_device() {
    let budgets = ["is_marked"];
    let (native, status) = standin("grover_predicate.c", &budgets, SEEDS[0]);
    assert_eq!(status, 0);
    let expected = results(&native);
    assert_eq!(expected, ["iterations 12, measured 235, is_marked = 1"]);
    // The search register's table, the last measurement.
    let found = tables(&native);
    let search = found.last().expect("a table");
    assert!(search.get(&235).is_some_and(|&p| p > 0.9999), "{native}");
    for run in on_the_device("grover_predicate.c", &budgets, 8) {
        assert_eq!(run.outcome, Outcome::Returned(Some(0)), "{run:?}");
        assert_eq!(results(&run.console), expected, "{run:?}");
        assert_eq!(run.applies.len(), 12, "{run:?}");
        assert!(run.applies.iter().all(|a| a.1 == 256), "{run:?}");
        assert_eq!(run.before.len(), 1, "{run:?}");
        assert!(same_distribution(&single(&run.before[0]), search), "{:?}\n{search:?}", run.before);
    }
}

/// Shor's printed checks on one run: the last line factors 15, every measured `y` has nonzero probability in the
/// stand-in's table `exponent`, one `apply` of 256 inputs per attempt.
fn check_shor_lines(run: &Run, exponent: &BTreeMap<u64, f64>) {
    assert_eq!(run.outcome, Outcome::Returned(Some(0)), "{run:?}");
    let lines = results(&run.console);
    let last = lines.last().expect("a line");
    assert!(last.ends_with(" - 15 = 3 x 5") || last.ends_with(" - 15 = 5 x 3"), "{run:?}");
    for line in &lines {
        let y: u64 = line
            .split_once("y = ")
            .and_then(|(_, rest)| rest.split_once(',').map(|(y, _)| y.parse().expect("y")))
            .unwrap_or_else(|| panic!("{line}"));
        assert!(exponent.get(&y).is_some_and(|&p| p > 0.0), "{line}: the stand-in gives y = {y} no weight");
    }
    assert_eq!(run.applies.len(), lines.len(), "{run:?}");
    assert!(run.applies.iter().all(|a| a.1 == 256), "{run:?}");
}

/// Whether the exponent register's distribution before each attempt's measurement is the stand-in's table.
fn shor_distribution_is(run: &Run, exponent: &BTreeMap<u64, f64>) -> bool {
    run.before.len() == results(&run.console).len()
        && run.before.iter().all(|d| same_distribution(&single(d), exponent))
}

/// The stand-in's table for Shor's exponent register in the first attempt: 1/4 each on 0, 64, 128, 192 (period 4).
/// Built once: the two Shor tests would otherwise write the same stand-in executable at once.
fn shor_exponent_table() -> &'static BTreeMap<u64, f64> {
    static TABLE: OnceLock<BTreeMap<u64, f64>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let (native, status) = standin("shor15.c", &["modexp"], SEEDS[0]);
        assert_eq!(status, 0);
        // Every attempt measures the fault register, then the exponent register: the second table of each pair.
        let found = tables(&native);
        assert!(found.len() >= 2, "{native}");
        let period_4 = BTreeMap::from([(0, 0.25), (64, 0.25), (128, 0.25), (192, 0.25)]);
        assert!(same_distribution(&found[1], &period_4), "{native}");
        found[1].clone()
    })
}

#[test]
fn shor_for_15_runs_on_the_device() {
    let exponent = shor_exponent_table();
    for run in on_the_device("shor15.c", &["modexp"], 8) {
        check_shor_lines(&run, exponent);
        assert!(shor_distribution_is(&run, exponent), "{:?}\n{exponent:?}", run.before);
    }
}

/// A period-2 oracle (the applied function computes 4^e mod 15) passes the printed checks, since `y` = 0 or 128
/// also factors 15; the distribution check rejects it.
#[test]
fn the_shor_check_rejects_a_period_2_oracle() {
    let exponent = shor_exponent_table();
    let program = std::fs::read_to_string(examples().join("shor.c")).expect("shor.c");
    let line = "m->residue = powmod(m->base, m->exponent, m->modulus);";
    assert_eq!(program.matches(line).count(), 1);
    let mutant = program.replace(line, "m->residue = powmod(4, m->exponent, m->modulus);");
    let source = out_dir().join("handles-device-shor-period2.c");
    std::fs::write(&source, format!("#define N_TO_FACTOR 15\n#define BASE 7\n{mutant}")).expect("write");
    let module = link(&source, "handles-device-shor-period2", CLANG_FLAGS, &[("modexp", "BQ_UNBOUNDED".into())]);
    let got = run(&module, SEEDS[0], Some(8));
    check_shor_lines(&got, exponent);
    assert!(!shor_distribution_is(&got, exponent), "{got:?}");
    let period_2 = BTreeMap::from([(0, 0.5), (128, 0.5)]);
    assert!(got.before.iter().all(|d| same_distribution(&single(d), &period_2)), "{:?}", got.before);
}
