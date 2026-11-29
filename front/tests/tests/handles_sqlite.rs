//! Grover over SQLite on the device (`examples/handles/grover_sqlite.c`): the example and the pinned SQLite 3.54.1
//! amalgamation, two units, linked with musl by `rt/musl/link.py` through `bennett-cc` and `bennett-front`, with the
//! default Unix VFS and the normal allocator, run on the simulator's direct evaluation at `-O0` and at clang's default
//! `-O2` (vectorisers on). The amalgamation takes minutes to build, so that test is in the heavy tier (ignored, with
//! `SQLITE_DIR`); the same checks run by default on a witness of the same shape without SQLite
//! (`front/tests/handles/query_grover.c` and `query_witness.c`: a heap table, a statement reached through a table of
//! function pointers in ordinary memory, a vectorised checksum and a floating-point comparison inside `apply`).
//!
//! Each program at each level, as `docs/HANDLES.md`, section 7 says: a measuring build with its one budget
//! unbounded gives the most steps an input of any `apply` used (D16), `B`; the result build with `B` prints what the
//! measuring build prints, seed by seed, with no input of any `apply` at the budget and no fault; a build with `B - 1`
//! ends an input at the budget and the run counts faults of nonzero weight. One budget covers the whole applied call
//! (bind, step, read, reset and every call they make). On the result build, at every `apply`, ordinary memory after the
//! step is byte for byte what it was before, and the fault register it was given holds 0 with certainty; after the
//! first `apply` the ID register and the flag hold, for every one of the 16 IDs with amplitude 1/4, the flag the native
//! query gives that ID (truth for all 16). Just before the final measurement of the ID register its distribution is
//! the native stand-in's within 10^-6, and the line printed is the stand-in's. Both levels print the same.
use bennett_exec::{Executor, Options, Outcome, Snapshot};
use bennett_front_tests::{CLANG_FLAGS, clang, out_dir, root};
use bennett_ir::{Inst, Operand};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

/// clang's default `-O2`, vectorisers on, with the tests' debug and name options.
const VECTORISED_O2: &[&str] = &["-O2", "-gline-tables-only", "-fno-discard-value-names"];
const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", VECTORISED_O2)];
const SEEDS: [u64; 3] = [1, 2, 3];
/// The width of the ID register and the number of rows: 16 IDs.
const ID_BITS: u32 = 4;
/// The width of a fault register (`BQ_FAULT_BITS` of `bq.h`).
const FAULT_BITS: u32 = 5;
/// A bound on the steps of a whole run, far above the programs' (measured with seed 1: 935,062 control steps for SQLite
/// at `-O2`).
const RUN_BUDGET: u64 = 2_000_000_000;
/// As `handles_device.rs`: the stand-in prints six decimals and leaves out outcomes below 5 10^-7.
const TOLERANCE: f64 = 1e-6;
/// Basis configurations: the ID register, the flag and the fault registers hold at most 16 at once.
const MAX_CONFIGURATIONS: usize = 1 << 12;
/// The stand-in's coverage instrumentation, which its step count needs (`front/tests/handles/standin.c`).
const COVERAGE: &str = "-fsanitize-coverage=trace-pc-guard,pc-table,no-prune";
/// SQLite's configuration in every build here, native and on the device, as `handles_native.rs` builds it.
const SQLITE_OPTIONS: &[&str] = &["-DSQLITE_THREADSAFE=0", "-DSQLITE_OMIT_LOAD_EXTENSION", "-w"];
/// The SHA-256 of the unmodified SQLite 3.54.1 amalgamation (`experiments/sqlite-on-device/build.sh`).
const SQLITE_SHA256: [(&str, &str); 2] = [
    ("sqlite3.c", "0c657666d819f261cc4007526ad57e1669de9949df7a8ea847aa284a2bf0ee52"),
    ("sqlite3.h", "d6c84557261893439b341d2e6c35187ae3ea24fbfd843ad94616f72d89242b8c"),
];

/// A Grover search over a query: the units, their include folders and options, and the IDs the query matches.
struct Query {
    label: &'static str,
    units: Vec<PathBuf>,
    includes: Vec<PathBuf>,
    options: Vec<String>,
    matching: Vec<u64>,
}

fn musl_built() {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let build = Command::new("python3").arg(root().join("rt/musl/build.py")).output().expect("musl build");
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    });
}

/// The query's units linked with musl at `flags`, the budget `query` set to `budget`: the device program.
fn link(query: &Query, level: &str, flags: &[&str], budget: &str, build: &str) -> bennett_ir::ValidModule {
    musl_built();
    let file = out_dir().join(format!("handles-sqlite-{}-{level}-{build}.bn", query.label));
    let mut command = Command::new("python3");
    command.arg(root().join("rt/musl/link.py")).args(&query.units).arg("-o").arg(&file);
    let includes = query.includes.iter().map(|i| format!("-I{}", i.display()));
    let flags = flags.iter().map(|&f| f.to_owned()).chain(includes).chain(query.options.iter().cloned());
    for flag in flags.chain([format!("-DBQ_BUDGET_query={budget}")]) {
        command.arg(format!("--clang-flag={flag}"));
    }
    let linked = command.output().expect("musl link");
    assert!(linked.status.success(), "{} {level} {build}: {}", query.label, String::from_utf8_lossy(&linked.stderr));
    bennett_ir::load(&std::fs::read_to_string(&file).expect("device text")).expect("valid device program")
}

/// The joint probabilities of the values of several registers, in handle order.
type Distribution = BTreeMap<Vec<u64>, f64>;

/// One `apply` as the device reports it (D16) and as the replay saw it.
#[derive(Debug, Clone, PartialEq)]
struct Apply {
    budget: u64,
    inputs: u64,
    largest: Option<u64>,
    at_budget: u64,
    /// Whether all of ordinary memory after the `apply` step equals what it was before (`None`: not checked).
    memory_kept: Option<bool>,
    /// The distribution of the newest fault register after the step (`None`: not checked).
    fault: Option<BTreeMap<u64, f64>>,
}

/// One run.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    outcome: Outcome,
    console: String,
    region_faults: u64,
    applies: Vec<Apply>,
    /// After the first `apply`: the joint distribution of the ID register and the flag.
    first: Option<Distribution>,
    /// Just before the final measurement of the ID register: its distribution.
    last: Option<BTreeMap<u64, f64>>,
}

/// The joint distribution of the live registers `width` qubits wide in the snapshot, in handle order (as in
/// `handles_device.rs`: a handle names its register's head column `c` in its low 32 bits, qubit `i` is the wire
/// `c * 2^32 + i`, and the wire table gives each wire's bit of the configurations).
fn registers(snapshot: &Snapshot, widths: &[u32]) -> Distribution {
    let quantum = &snapshot.quantum;
    let live = snapshot.classical.handles.1.iter().filter(|&&(_, _, w)| widths.contains(&w));
    let bits: Vec<Vec<u64>> = live
        .map(|&(_, register, width)| {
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
        *distribution.entry(bits.iter().map(value).collect()).or_insert(0.0) += amplitude.norm_sqr();
    }
    distribution
}

/// The distribution of the newest live register `width` qubits wide.
fn newest(snapshot: &Snapshot, width: u32) -> BTreeMap<u64, f64> {
    let joint = registers(snapshot, &[width]);
    let mut single = BTreeMap::new();
    for (values, p) in joint {
        *single.entry(*values.last().expect("a register")).or_insert(0.0) += p;
    }
    single
}

fn same_distribution<K: Ord>(got: &BTreeMap<K, f64>, want: &BTreeMap<K, f64>) -> bool {
    let p = |map: &BTreeMap<K, f64>, k: &K| map.get(k).copied().unwrap_or(0.0);
    got.keys().chain(want.keys()).all(|k| (p(got, k) - p(want, k)).abs() <= TOLERANCE)
}

/// The run with `seed`. With `check`, also a replay with the same seed, which repeats the run exactly: a snapshot
/// just before and just after every `apply` step (memory, the newest fault register, after the first the ID register
/// and the flag), and just before the first step after the last `apply` that reduces the stored configurations,
/// where the next instruction must be the measurement of the ID register. `faults` lets an `apply` fault for some
/// inputs and the run go on (the build with one step less).
fn run(module: &bennett_ir::ValidModule, seed: u64, check: bool, faults: bool) -> Run {
    let entry = module.function_named("__bennett_entry").expect("entry");
    let options = Options {
        budget: Some(RUN_BUDGET),
        max_configurations: Some(MAX_CONFIGURATIONS),
        seed,
        allow_region_faults: faults,
        ..Options::default()
    };
    let start = || {
        let mut executor = Executor::new(module, entry, &[], options).expect("starts");
        executor.keep_apply_reports();
        executor
    };
    let mut executor = start();
    let (mut apply_steps, mut reducing) = (Vec::new(), Vec::new());
    let outcome = loop {
        let (steps, configurations, reports) =
            (executor.stats().steps, executor.stats().configurations, executor.apply_reports().len());
        let ended = executor.step();
        if executor.apply_reports().len() > reports {
            apply_steps.push(steps);
            reducing.clear();
        } else if reports > 0 && executor.stats().configurations < configurations {
            reducing.push(steps);
        }
        if let Some(outcome) = ended {
            break outcome;
        }
    };
    let mut applies: Vec<Apply> = executor
        .apply_reports()
        .iter()
        .map(|r| Apply {
            budget: r.budget,
            inputs: r.inputs,
            largest: r.largest,
            at_budget: r.at_budget,
            memory_kept: None,
            fault: None,
        })
        .collect();
    let console = String::from_utf8_lossy(executor.tape()).into_owned();
    let region_faults = executor.stats().region_faults;
    let (mut first, mut last) = (None, None);
    if check {
        let mut replay = start();
        let advance = |replay: &mut Executor<'_>, to: u64| {
            while replay.stats().steps < to {
                assert!(replay.step().is_none(), "the replay ends before step {to}");
            }
        };
        assert_eq!(apply_steps.len(), applies.len());
        for (k, &at) in apply_steps.iter().enumerate() {
            advance(&mut replay, at);
            let before = replay.snapshot().classical.memory;
            assert!(replay.step().is_none(), "the run ends at an apply");
            let after = replay.snapshot();
            applies[k].memory_kept = Some(after.classical.memory == before);
            applies[k].fault = Some(newest(&after, FAULT_BITS));
            if k == 0 {
                first = Some(registers(&after, &[ID_BITS, 1]));
            }
        }
        for at in reducing {
            advance(&mut replay, at);
            let snapshot = replay.snapshot();
            let frame = snapshot.classical.frames.last().expect("a frame");
            let next = module.function(frame.func).block(frame.block).insts.get(frame.inst);
            if let Some(Inst::MeasureSlice { bits: Operand::Const(bits), .. }) = next
                && bits.value() == u128::from(ID_BITS)
            {
                last = Some(newest(&snapshot, ID_BITS));
                break;
            }
        }
    }
    Run { outcome, console, region_faults, applies, first, last }
}

/// What the native stand-in gives: its output line and the ID register's table at the final measurement.
struct Native {
    line: String,
    table: BTreeMap<u64, f64>,
}

/// The native stand-in of the query, every budget unbounded.
fn standin(query: &Query) -> PathBuf {
    let executable = out_dir().join(format!("handles-sqlite-standin-{}", query.label));
    let mut command = Command::new(clang());
    command.args(["-std=gnu11", "-O2", COVERAGE]).arg(format!("-I{}", root().join("front/include").display()));
    command.args(query.includes.iter().map(|i| format!("-I{}", i.display()))).args(&query.options);
    command
        .arg("-DBQ_BUDGET_query=BQ_UNBOUNDED")
        .args(&query.units)
        .arg(handles_dir().join("standin.c"))
        .args(["-lm", "-o"])
        .arg(&executable);
    let built = command.output().expect("clang");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    executable
}

/// The stand-in's run with `seed`, probability tables printed (`BQ_PROBS`).
fn native_run(executable: &Path, seed: u64) -> Native {
    let ran = Command::new(executable).env("BQ_SEED", seed.to_string()).env("BQ_PROBS", "1").output().expect("run");
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    let stdout = String::from_utf8_lossy(&ran.stdout).into_owned();
    let parse = |entry: &str| -> (u64, f64) {
        let (y, p) = entry.split_once(':').unwrap_or_else(|| panic!("{entry}"));
        (y.parse().expect("outcome"), p.parse().expect("probability"))
    };
    let tables: Vec<BTreeMap<u64, f64>> = stdout
        .lines()
        .filter_map(|l| l.strip_prefix("P[measure ")?.split_once("]:"))
        .map(|(_, entries)| entries.split_whitespace().map(parse).collect())
        .collect();
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.starts_with("P[")).collect();
    let [line] = lines.as_slice() else { panic!("one result line: {stdout}") };
    // The search register's table is the last before the line: the fault checks' tables come before.
    Native { line: format!("{line}\n"), table: tables.last().expect("a table").clone() }
}

/// The query at one level: measured, built with the count `B`, built with `B - 1`; the result runs with every seed
/// and their checks. Returns the result runs and `B`.
fn measured_runs(query: &Query, level: &str, flags: &[&str]) -> (Vec<Run>, u64) {
    let label = query.label;
    let unbounded = u64::MAX;
    let measuring = link(query, level, flags, "BQ_UNBOUNDED", "measure");
    let runs: Vec<Run> = SEEDS.iter().map(|&seed| run(&measuring, seed, false, false)).collect();
    let mut most = 0;
    for apply in runs.iter().flat_map(|r| &r.applies) {
        assert_eq!((apply.budget, apply.at_budget), (unbounded, 0), "{label} {level}: {apply:?}");
        assert_eq!(apply.inputs, 1 << ID_BITS, "{label} {level}: {apply:?}");
        most = most.max(apply.largest.expect("a count"));
    }
    let result = link(query, level, flags, &most.to_string(), "result");
    let results: Vec<Run> = SEEDS.iter().map(|&seed| run(&result, seed, true, false)).collect();
    let mut truth = Distribution::new();
    for id in 0..1u64 << ID_BITS {
        truth.insert(vec![id, u64::from(query.matching.contains(&id))], 1.0 / f64::from(1u32 << ID_BITS));
    }
    for (seed, (got, measured)) in SEEDS.iter().zip(results.iter().zip(&runs)) {
        let context = format!("{label} {level} seed {seed}");
        assert_eq!((&got.outcome, &got.console), (&measured.outcome, &measured.console), "{context}: B changes it");
        assert_eq!(got.region_faults, 0, "{context}");
        assert_eq!(got.applies.len(), measured.applies.len(), "{context}");
        for apply in &got.applies {
            assert_eq!((apply.budget, apply.inputs, apply.at_budget), (most, 1 << ID_BITS, 0), "{context}: {apply:?}");
            assert_eq!(apply.memory_kept, Some(true), "{context}: ordinary memory changed at an apply");
            let zero = BTreeMap::from([(0, 1.0)]);
            assert!(same_distribution(apply.fault.as_ref().expect("read"), &zero), "{context}: {apply:?}");
        }
        let first = got.first.as_ref().expect("the first apply");
        assert!(same_distribution(first, &truth), "{context}: the flag after the first apply: {first:?}");
    }
    let short = link(query, level, flags, &(most - 1).to_string(), "short");
    let got = run(&short, SEEDS[0], false, true);
    let first = got.applies.first().unwrap_or_else(|| panic!("{label} {level}: {got:?}"));
    assert_eq!(first.budget, most - 1, "{label} {level}");
    assert!(first.at_budget > 0, "{label} {level}: B - 1 ends no input at the budget: {got:?}");
    assert!(got.region_faults > 0, "{label} {level}: B - 1 counts no fault: {got:?}");
    (results, most)
}

/// The query at both levels against the stand-in. Returns `B` per level.
fn grover_over(query: &Query) -> Vec<(&'static str, u64)> {
    let executable = standin(query);
    let natives: Vec<Native> = SEEDS.iter().map(|&seed| native_run(&executable, seed)).collect();
    // One level after the other: each SQLite link takes minutes and most of a core's memory share.
    let levels: Vec<(Vec<Run>, u64)> = LEVELS.iter().map(|(level, flags)| measured_runs(query, level, flags)).collect();
    for ((level, _), (runs, _)) in LEVELS.iter().zip(&levels) {
        for ((seed, run), native) in SEEDS.iter().zip(runs).zip(&natives) {
            let context = format!("{} {level} seed {seed}", query.label);
            assert_eq!(run.outcome, Outcome::Returned(Some(0)), "{context}: {run:?}");
            assert_eq!(run.console, native.line, "{context}");
            let last = run.last.as_ref().unwrap_or_else(|| panic!("{context}: no final distribution"));
            assert!(same_distribution(last, &native.table), "{context}: {last:?}\n{:?}", native.table);
        }
    }
    for (seed, (a, b)) in SEEDS.iter().zip(levels[0].0.iter().zip(&levels[1].0)) {
        assert_eq!((&a.outcome, &a.console), (&b.outcome, &b.console), "{} seed {seed}: -O0 and -O2", query.label);
    }
    LEVELS.iter().zip(&levels).map(|((level, _), (_, most))| (*level, *most)).collect()
}

fn handles_dir() -> PathBuf {
    root().join("front/tests/handles")
}

/// The default witness: the checks on a query of SQLite's shape without SQLite (ID 11 matches).
#[test]
fn grover_over_a_query_of_sqlites_shape_runs_on_the_device() {
    let query = Query {
        label: "witness",
        units: vec![handles_dir().join("query_grover.c"), handles_dir().join("query_witness.c")],
        includes: vec![handles_dir(), root().join("examples/handles")],
        options: Vec::new(),
        matching: vec![11],
    };
    let budgets = grover_over(&query);
    eprintln!("witness: one budget per apply, measured: {budgets:?}");
}

fn pinned_sqlite() -> PathBuf {
    let sqlite =
        PathBuf::from(std::env::var("SQLITE_DIR").expect("set SQLITE_DIR to the SQLite amalgamation directory"));
    for (file, expected) in SQLITE_SHA256 {
        let sum = Command::new("sha256sum").arg(sqlite.join(file)).output().expect("sha256sum");
        let text = String::from_utf8_lossy(&sum.stdout);
        assert_eq!(text.split_whitespace().next(), Some(expected), "{file}: not the unmodified SQLite 3.54.1");
    }
    sqlite
}

/// Grover over SQLite: the example and the amalgamation (ID 15, the Higgs boson, matches).
#[test]
#[ignore = "heavy: needs the SQLite 3.54.1 amalgamation and minutes; run: SQLITE_DIR=<dir> front/test.sh --test \
            handles_sqlite -- --ignored --nocapture"]
fn grover_over_sqlite_runs_on_the_device() {
    let sqlite = pinned_sqlite();
    let query = Query {
        label: "sqlite",
        units: vec![root().join("examples/handles/grover_sqlite.c"), sqlite.join("sqlite3.c")],
        includes: vec![root().join("examples/handles"), sqlite.clone()],
        options: SQLITE_OPTIONS.iter().map(|&o| o.to_owned()).collect(),
        matching: vec![15],
    };
    let budgets = grover_over(&query);
    eprintln!("sqlite: one budget per apply, measured: {budgets:?}");
}
