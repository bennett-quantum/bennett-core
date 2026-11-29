//! Applied functions in the handle interface, on the device: ordinary C applied with `bq_apply` to a register in
//! superposition, linked with musl by `rt/musl/link.py` through `bennett-cc` and `bennett-front`, run by the
//! simulator at `-O0` and `-O2` (`docs/HANDLES.md`, section 6). The programs are in `front/tests/handles/applied/`.
//!
//! Each test reads the simulator's state just before and just after an `apply` and checks, for every value of the
//! input register, the out register and the fault register against a native run of the same C function on that
//! value (a fresh process per value) or against the value computed here, and that the control program's memory,
//! stack pointer and console are the same after the `apply` as before it: the applied function's writes, its heap,
//! files, buffered output and global writes included, were made on a private copy and did not survive. Budgets are
//! measured as in `handles_device.rs`: a measuring build gives each budget name its own unbounded value, the step
//! report gives the most steps each `apply` used, and the result build gives each name that count.
use bennett_exec::{Executor, Options, Outcome, Snapshot, Stats};
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, native_build, out_dir, root};
use bennett_ir::ValidModule;
use num_complex::Complex64;
use std::collections::BTreeMap;
use std::f64::consts::FRAC_1_SQRT_2;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
const SEEDS: [u64; 3] = [1, 2, 3];
/// A bound on the steps of a whole run, far above the programs' own.
const RUN_BUDGET: u64 = 2_000_000_000;
/// How far an amplitude read from the simulator may lie from the one computed here, after a few dozen gates.
const TOLERANCE: f64 = 1e-12;
/// The input register of the programs: three qubits, all eight values with amplitude 1/sqrt(8).
const VALUES: u64 = 8;
/// The fault code of an input that ran out of its budget, as `bq.h` numbers it.
const BUDGET_FAULT: u64 = 1;
/// The fault codes of console output and exit inside an applied function.
const EFFECT_FAULT: u64 = 7;
const EXIT_FAULT: u64 = 13;

fn programs() -> PathBuf {
    root().join("front/tests/handles/applied")
}

fn musl_built() {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| {
        let build = Command::new("python3").arg(root().join("rt/musl/build.py")).output().expect("musl build");
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    });
}

/// The program `file` linked with musl at `flags`, with the extra clang options `defines`, the run arguments
/// `arguments` and, if given, an argument area of `area` bytes (`--argument-bytes`; by default `link.py` sizes it
/// from the arguments): the device program and its text.
fn link_text(
    file: &str,
    name: &str,
    flags: &[&str],
    defines: &[String],
    arguments: &[&str],
    area: Option<usize>,
) -> String {
    musl_built();
    let output = out_dir().join(format!("{name}.bn"));
    let mut command = Command::new("python3");
    command.arg(root().join("rt/musl/link.py")).arg(programs().join(file)).arg("-o").arg(&output);
    for flag in flags.iter().copied().chain(defines.iter().map(String::as_str)) {
        command.arg(format!("--clang-flag={flag}"));
    }
    if let Some(area) = area {
        command.arg(format!("--argument-bytes={area}"));
    }
    command.arg("--").args(arguments);
    let linked = command.output().expect("musl link");
    assert!(linked.status.success(), "{name}: {}", String::from_utf8_lossy(&linked.stderr));
    std::fs::read_to_string(&output).expect("device text")
}

fn link(file: &str, name: &str, flags: &[&str], defines: &[String]) -> ValidModule {
    bennett_ir::load(&link_text(file, name, flags, defines, &[], None)).expect("valid device program")
}

/// `-DBQ_BUDGET_<name>=<value>` for each budget.
fn budget_defines(budgets: &[(&str, String)]) -> Vec<String> {
    budgets.iter().map(|(name, value)| format!("-DBQ_BUDGET_{name}={value}")).collect()
}

fn executor(module: &ValidModule, seed: u64) -> Executor<'_> {
    let entry = module.function_named("__bennett_entry").expect("entry");
    let options = Options { budget: Some(RUN_BUDGET), seed, ..Options::default() };
    let mut executor = Executor::new(module, entry, &[], options).expect("starts");
    executor.keep_apply_reports();
    executor
}

/// One run: its outcome, console, per `apply` (budget, inputs, largest count, inputs at the budget), the step count
/// just before each `apply` and the run's counts.
#[derive(Debug)]
struct Run {
    outcome: Outcome,
    console: String,
    applies: Vec<(u64, u64, Option<u64>, u64)>,
    apply_steps: Vec<u64>,
    stats: Stats,
}

fn run(module: &ValidModule, seed: u64) -> Run {
    let mut executor = executor(module, seed);
    let mut apply_steps = Vec::new();
    let outcome = loop {
        let (steps, applies) = (executor.stats().steps, executor.apply_reports().len());
        let ended = executor.step();
        if executor.apply_reports().len() > applies {
            apply_steps.push(steps);
        }
        if let Some(outcome) = ended {
            break outcome;
        }
    };
    let applies = executor.apply_reports().iter().map(|r| (r.budget, r.inputs, r.largest, r.at_budget)).collect();
    let console = String::from_utf8_lossy(executor.tape()).into_owned();
    Run { outcome, console, applies, apply_steps, stats: executor.stats() }
}

/// The states just before and just after the `k`-th `apply` (from 1) of the run with `seed`. The run is made
/// again with the same seed, which repeats it exactly, up to the step of that `apply`.
fn around_apply(module: &ValidModule, seed: u64, k: usize) -> (Snapshot, Snapshot) {
    let steps = run(module, seed).apply_steps[k - 1];
    let mut replay = executor(module, seed);
    while replay.stats().steps < steps {
        assert!(replay.step().is_none(), "the replay ends before step {steps}");
    }
    let before = replay.snapshot();
    assert!(replay.step().is_none(), "the run ends at its apply");
    assert_eq!(replay.apply_reports().len(), k, "the step at {steps} is the apply");
    (before, replay.snapshot())
}

/// Each basis configuration of the snapshot as the values of the live registers, in handle order, with its
/// amplitude; and the live handles. A handle names its register's head column `c` in its low 32 bits, the
/// register's qubit `i` is the wire `c * 2^32 + i`, and the wire table gives each wire's bit of the configurations
/// (`docs/DESIGN.md`, "Running a program"). Two configurations with the same values would mean qubits outside the
/// live registers, which none of these programs leaves.
fn register_values(snapshot: &Snapshot) -> (Vec<u64>, BTreeMap<Vec<u64>, Complex64>) {
    let quantum = &snapshot.quantum;
    let live = &snapshot.classical.handles.1;
    let bits: Vec<Vec<u64>> = live
        .iter()
        .map(|&(_, register, width)| {
            let head = register & u64::from(u32::MAX);
            let bit = |wire: u64| {
                let (wires, first) = quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("bound");
                first + (wire - wires.start)
            };
            (0..u64::from(width)).map(|i| bit(head << 32 | i)).collect()
        })
        .collect();
    let mut values = BTreeMap::new();
    for (config, amplitude) in &quantum.amplitudes {
        let value = |bits: &Vec<u64>| -> u64 {
            bits.iter().enumerate().map(|(i, &b)| (config[(b / 64) as usize] >> (b % 64) & 1) << i).sum()
        };
        let key: Vec<u64> = bits.iter().map(value).collect();
        assert!(values.insert(key.clone(), *amplitude).is_none(), "two configurations hold {key:?}");
    }
    (live.iter().map(|&(handle, _, _)| handle).collect(), values)
}

/// The ordinary state the `apply` must leave as it was: memory, stack pointer, console and frames.
fn assert_ordinary_state_kept(before: &Snapshot, after: &Snapshot, context: &str) {
    let (a, b) = (&before.classical, &after.classical);
    assert_eq!(a.memory.len(), b.memory.len(), "{context}: memory size");
    let changed = a.memory.iter().zip(&b.memory).position(|(x, y)| x != y);
    assert_eq!(changed, None, "{context}: the apply left a write in memory");
    assert_eq!(a.stack_pointer, b.stack_pointer, "{context}: stack pointer");
    assert_eq!(a.tape, b.tape, "{context}: console");
    assert_eq!(a.frames.len(), b.frames.len(), "{context}: frames");
    assert_eq!(a.handles, b.handles, "{context}: registers");
}

/// The register at `input` holds each of the eight values with amplitude 1/sqrt(8) before the `apply`; after it,
/// for each value `v`, the register at `out` holds its old value XOR `expected(v)`'s result and the register at
/// `fault` its fault code (an `Err`), the other registers and every amplitude unchanged.
fn assert_applied(
    before: &Snapshot,
    after: &Snapshot,
    (input, out, fault): (usize, usize, usize),
    expected: &dyn Fn(u64) -> Result<u64, u64>,
    context: &str,
) {
    assert_ordinary_state_kept(before, after, context);
    let (handles, old) = register_values(before);
    let (same, new) = register_values(after);
    assert_eq!(handles, same, "{context}");
    assert_eq!(old.len() as u64, VALUES, "{context}: {old:?}");
    assert_eq!(new.len() as u64, VALUES, "{context}: {new:?}");
    let uniform = Complex64::new(1.0 / (VALUES as f64).sqrt(), 0.0);
    let mut inputs: Vec<u64> = old.keys().map(|config| config[input]).collect();
    inputs.sort_unstable();
    assert_eq!(inputs, (0..VALUES).collect::<Vec<_>>(), "{context}: the input register");
    for (config, amplitude) in &old {
        assert!((amplitude - uniform).norm() < TOLERANCE, "{context}: {config:?} {amplitude}");
        assert_eq!(config[fault], 0, "{context}: a fresh fault register");
        let mut wanted = config.clone();
        match expected(config[input]) {
            Ok(result) => wanted[out] ^= result,
            Err(code) => wanted[fault] = code,
        }
        let got = new.get(&wanted).unwrap_or_else(|| panic!("{context}: no {wanted:?} after the apply: {new:?}"));
        assert!((got - amplitude).norm() < TOLERANCE, "{context}: {wanted:?} {got} against {amplitude}");
    }
}

/// The program measured: a measuring build (the `i`-th name defined as `BQ_UNBOUNDED - i`) run with the first
/// seed, and the largest count of each name over its applies. No input reaches the ceiling.
fn measure(file: &str, label: &str, budgets: &[&str], flags: &[&str], extra: &[String]) -> (Run, Vec<u64>) {
    let mark = |i: usize| u64::MAX - i as u64;
    let measuring: Vec<(&str, String)> =
        budgets.iter().enumerate().map(|(i, name)| (*name, format!("(BQ_UNBOUNDED-{i})"))).collect();
    let mut defines = budget_defines(&measuring);
    defines.extend_from_slice(extra);
    let module = link(file, &format!("handles-applied-{label}-measure"), flags, &defines);
    let measured = run(&module, SEEDS[0]);
    let mut most = vec![0u64; budgets.len()];
    for apply in &measured.applies {
        let (budget, inputs, largest, at_budget) = *apply;
        let i = (0..budgets.len()).find(|&i| budget == mark(i)).unwrap_or_else(|| panic!("{label}: {apply:?}"));
        assert_eq!(at_budget, 0, "{label}: an unbounded apply reached its ceiling: {apply:?}");
        assert!(inputs >= 1, "{label}: {apply:?}");
        most[i] = most[i].max(largest.expect("a count"));
    }
    (measured, most)
}

/// The result build of `file` with `counts` for `budgets`.
fn built(file: &str, label: &str, budgets: &[&str], counts: &[u64], flags: &[&str], extra: &[String]) -> ValidModule {
    let defined: Vec<(&str, String)> = budgets.iter().zip(counts).map(|(n, c)| (*n, c.to_string())).collect();
    let mut defines = budget_defines(&defined);
    defines.extend_from_slice(extra);
    link(file, &format!("handles-applied-{label}"), flags, &defines)
}

/// Runs `check` for each level, in parallel.
fn at_both_levels(check: impl Fn(&str, &[&str]) + Sync) {
    std::thread::scope(|scope| {
        let check = &check;
        let threads: Vec<_> = LEVELS.iter().map(|&(level, flags)| scope.spawn(move || check(level, flags))).collect();
        for thread in threads {
            thread.join().expect("level");
        }
    });
}

/// The native results of `source` (built with `-DNATIVE`) for each input value, each from a fresh process in an
/// empty directory of its own (the programs create files in their working directory): the words of its output.
fn native_words(source: &Path, name: &str) -> Vec<Vec<u64>> {
    let executable = native_build(source, name, &["-DNATIVE"]);
    (0..VALUES)
        .map(|v| {
            let dir = out_dir().join(format!("{name}.native-run-{v}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("native run directory");
            let output = Command::new(&executable).arg(v.to_string()).current_dir(&dir).output().expect("native run");
            assert!(output.status.success(), "native {name}({v}): {output:?}");
            let text = String::from_utf8(output.stdout).expect("native output");
            text.split_whitespace().map(|w| w.parse().expect("native result")).collect()
        })
        .collect()
}

fn native_results(file: &str, name: &str) -> Vec<u64> {
    native_words(&programs().join(file), name).into_iter().map(|words| words[0]).collect()
}

/// The value printed after `prefix` and before the next comma or the end of the line.
fn printed(line: &str, prefix: &str) -> u64 {
    let rest = line.split_once(prefix).unwrap_or_else(|| panic!("no {prefix:?} in {line:?}")).1;
    rest.split([',', ':', ')', ' ', '\n']).next().expect("a value").parse().unwrap_or_else(|_| panic!("{line:?}"))
}

/// The old test `applied_calls::a_call_that_allocates_writes_files_and_loops_is_applied_whole_and_matches_native_for_each_value`
/// and `::a_budget_too_small_for_some_values_faults_those_values_only`, in handle form (`work.c`). At the measured
/// budget every value's result is native's and nothing survives the apply; one step less ends some values, not all,
/// at the budget, with their result register untouched, and the others keep their native result.
#[test]
fn a_function_that_allocates_writes_files_and_loops_is_applied_whole_and_matches_native_for_each_value() {
    let native = native_results("work.c", "handles-applied-work");
    at_both_levels(|level, flags| {
        let label = format!("work-{level}");
        let (measured, counts) = measure("work.c", &label, &["work"], flags, &[]);
        let module = built("work.c", &label, &["work"], &counts, flags, &[]);
        let (before, after) = around_apply(&module, SEEDS[0], 1);
        assert_applied(&before, &after, (0, 1, 2), &|v| Ok(native[v as usize]), &label);
        for seed in SEEDS {
            let got = run(&module, seed);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
            let v = printed(&got.console, "work(");
            assert_eq!(got.console, format!("work({v}) = {}\n", native[v as usize]), "{label}");
            assert_eq!(got.applies, [(counts[0], VALUES, Some(counts[0]), 0)], "{label}");
            if seed == SEEDS[0] {
                assert_eq!(got.console, measured.console, "{label}: the measured budget changes the result");
            }
        }

        // One step less: the values that needed every step end at the budget, the others do not.
        let short = built("work.c", &format!("{label}-short"), &["work"], &[counts[0] - 1], flags, &[]);
        let (before, after) = around_apply(&short, SEEDS[0], 1);
        let (_, state) = register_values(&after);
        let faulted: Vec<u64> = state.keys().filter(|c| c[2] != 0).map(|c| c[0]).collect();
        assert!(!faulted.is_empty() && (faulted.len() as u64) < VALUES, "{label}: {faulted:?}");
        let expected = |v: u64| if faulted.contains(&v) { Err(BUDGET_FAULT) } else { Ok(native[v as usize]) };
        assert_applied(&before, &after, (0, 1, 2), &expected, &format!("{label} short"));
        let got = run(&short, SEEDS[0]);
        assert_eq!(got.applies[0].3, faulted.len() as u64, "{label}: {got:?}");
        // The simulator's report, which no program can read: one apply faulted, with the weight of those values.
        let weight = faulted.len() as f64 / VALUES as f64;
        assert_eq!(got.stats.region_faults, 1, "{label}: {:?}", got.stats);
        assert!((got.stats.region_fault_weight - weight).abs() < TOLERANCE, "{label}: {:?}", got.stats);
        // The program reads the fault register before anything else: it prints the fault and ends with status 4,
        // or, when the measurement gives 0, a native result.
        for seed in SEEDS {
            let got = run(&short, seed);
            match got.outcome {
                Outcome::Returned(Some(4)) => assert_eq!(got.console, "fault budget in work\n", "{label}"),
                Outcome::Returned(Some(0)) => {
                    let v = printed(&got.console, "work(");
                    assert!(!faulted.contains(&v), "{label}: {got:?}");
                    assert_eq!(got.console, format!("work({v}) = {}\n", native[v as usize]), "{label}");
                }
                other => panic!("{label}: {other:?}"),
            }
        }
    });
}

/// The old test `applied_calls::apply_restores_an_existing_heap_object_file_and_shared_offset`, in handle form
/// (`rollback.c`): the caller's heap object and descriptor, passed to the applied function in the block's image,
/// are reallocated, freed, duplicated, written and closed inside the apply, and are intact after it.
#[test]
fn apply_restores_an_existing_heap_object_file_and_shared_offset() {
    let native = native_results("rollback.c", "handles-applied-rollback");
    at_both_levels(|level, flags| {
        let label = format!("rollback-{level}");
        let (_, counts) = measure("rollback.c", &label, &["exchange"], flags, &[]);
        let module = built("rollback.c", &label, &["exchange"], &counts, flags, &[]);
        let (before, after) = around_apply(&module, SEEDS[0], 1);
        assert_applied(&before, &after, (0, 1, 2), &|v| Ok(native[v as usize]), &label);
        for seed in SEEDS {
            let got = run(&module, seed);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
            let v = printed(&got.console, "exchange(");
            assert_eq!(got.console, format!("exchange({v}) = {}, verify 0\n", native[v as usize]), "{label}");
        }
    });
}

/// The old test `applied_calls::printf_of_a_line_inside_an_applied_call_faults_and_buffered_output_is_undone`, in
/// handle form (`speak.c`): `printf` of a line inside an applied function is `effect_in_apply` for every value and
/// writes nothing; without a newline the output stays in musl's buffer, which the apply discards.
#[test]
fn printf_of_a_line_inside_an_applied_function_faults_and_buffered_output_is_discarded() {
    at_both_levels(|level, flags| {
        let label = format!("speak-{level}");
        let budgets = ["line", "partial"];
        let (_, counts) = measure("speak.c", &label, &budgets, flags, &[]);
        let module = built("speak.c", &label, &budgets, &counts, flags, &[]);
        // Registers: v, r (line's), s (partial's), then the apply's fault register.
        let (before, after) = around_apply(&module, SEEDS[0], 1);
        assert!(before.classical.tape.is_empty(), "{label}");
        assert_applied(&before, &after, (0, 1, 3), &|_| Err(EFFECT_FAULT), &format!("{label} line"));
        let (before, after) = around_apply(&module, SEEDS[0], 2);
        assert_eq!(String::from_utf8_lossy(&before.classical.tape), "line: effect_in_apply\n", "{label}");
        assert_applied(&before, &after, (0, 2, 3), &|v| Ok(5 * v), &format!("{label} partial"));
        for seed in SEEDS {
            let got = run(&module, seed);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
            let v = printed(&got.console, "partial(");
            assert_eq!(got.console, format!("line: effect_in_apply\npartial({v}) = {}, r = 0\n", 5 * v), "{label}");
        }
    });
}

/// The old tests of `applied_calls_independent`, in handle form (`independent.c`): recursion with variable-length
/// frames and writes to a caller's local and a global (`recursive_stack_pointer_and_global_writes_are_private`), a
/// non-local jump across live recursive frames (`a_non_local_jump_with_live_recursive_frames_matches_native`),
/// nested loops under one budget (`nested_loops_share_one_budget_with_an_independent_cutoff_for_each_value`), and
/// console output and exit for some inputs only (`console_and_exit_fault_for_each_value_without_escaping_the_apply`).
#[test]
fn recursion_jumps_nested_loops_and_faults_inside_an_apply_match_native_for_each_value() {
    let native = native_words(&programs().join("independent.c"), "handles-applied-independent");
    let column = |k: usize| -> Vec<u64> { native.iter().map(|words| words[k]).collect() };
    let (recursive, jump, nested) = (column(0), column(1), column(2));
    let budgets = ["recursive", "jump", "nested", "speak", "exit"];
    at_both_levels(|level, flags| {
        let label = format!("independent-{level}");
        let (measured, counts) = measure("independent.c", &label, &budgets, flags, &[]);
        // Applies 3 to 10 have the definite inputs 0 to 7: the count of each value of nested_work on its own.
        let per_value: Vec<u64> = measured.applies[2..10].iter().map(|a| a.2.expect("a count")).collect();
        assert!(per_value.windows(2).all(|pair| pair[0] < pair[1]), "{label}: {per_value:?}");
        assert_eq!(counts[2], per_value[7], "{label}: the uniform apply's largest count is the largest value's");

        let module = built("independent.c", &label, &budgets, &counts, flags, &[]);
        let applied = |k: usize, expected: &dyn Fn(u64) -> Result<u64, u64>, what: &str| {
            let (before, after) = around_apply(&module, SEEDS[0], k);
            assert_applied(&before, &after, (0, 1, 2), expected, &format!("{label} {what}"));
        };
        applied(1, &|v| Ok(recursive[v as usize]), "recursive");
        applied(2, &|v| Ok(jump[v as usize]), "jump");
        applied(11, &|v| Ok(nested[v as usize]), "nested");
        applied(12, &|v| if v < 2 { Err(EFFECT_FAULT) } else { Ok(19 + v) }, "speak");
        applied(13, &|v| if v < 2 { Err(EXIT_FAULT) } else { Ok(19 + v) }, "exit");
        for seed in SEEDS {
            let got = run(&module, seed);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
            let lines: Vec<&str> = got.console.lines().collect();
            assert_eq!(lines.len(), 14, "{label}: {got:?}");
            let v = printed(lines[0], "recursive v ");
            assert_eq!(lines[0], format!("recursive v {v}: none, r {}", 0x173 ^ recursive[v as usize]), "{label}");
            assert_eq!(lines[1], "cell 23, counter 11", "{label}: the private writes survived");
            let v = printed(lines[2], "jump v ");
            assert_eq!(lines[2], format!("jump v {v}: none, r {}", jump[v as usize]), "{label}");
            for k in 0..8 {
                assert_eq!(lines[3 + k], format!("nested v {k}: none, r {}", nested[k]), "{label}");
            }
        }

        // The budget of value 4 alone: values 5 to 7 end at it, in the definite applies and in the uniform one.
        let mut short = counts.clone();
        short[2] = per_value[4];
        let module = built("independent.c", &format!("{label}-short"), &budgets, &short, flags, &[]);
        let got = run(&module, SEEDS[0]);
        let at_budget: Vec<u64> = got.applies[2..11].iter().map(|a| a.3).collect();
        assert_eq!(at_budget, [0, 0, 0, 0, 0, 1, 1, 1, 3], "{label}: {got:?}");
        let (before, after) = around_apply(&module, SEEDS[0], 11);
        let expected = |v: u64| if v > 4 { Err(BUDGET_FAULT) } else { Ok(nested[v as usize]) };
        assert_applied(&before, &after, (0, 1, 2), &expected, &format!("{label} nested short"));
        println!("{label}: nested_work counts {per_value:?}; at the count of 4, values 5 to 7 end at the budget");
    });
}

/// The old test `thesis::kickback_computes_and_uncomputes_in_the_device_program` and
/// `::without_the_uncomputation_the_release_is_reported_and_the_interference_is_gone`, in handle form
/// (`kickback.c`): compute into a fresh qubit, Z, uncompute; the phase kicked back onto b turns it into 1 on every
/// run. Without the uncompute, the release of the entangled qubit is reported with weight 1/2 and b measures 0 or 1.
#[test]
fn kickback_computes_and_uncomputes_with_two_applies() {
    const RUNS: u64 = 64;
    at_both_levels(|level, flags| {
        let label = format!("kickback-{level}");
        let (_, counts) = measure("kickback.c", &label, &["hit"], flags, &[]);
        let module = built("kickback.c", &label, &["hit"], &counts, flags, &[]);
        // Registers b, hit, then the fault registers. After the compute, hit = b; after the uncompute, hit = 0 and
        // b = 1 carries the phase -1.
        let half = Complex64::new(FRAC_1_SQRT_2, 0.0);
        let (_, computed) = around_apply(&module, SEEDS[0], 1);
        let (_, state) = register_values(&computed);
        assert_eq!(state.len(), 2, "{label}: {state:?}");
        for b in 0..2 {
            let config = state.keys().find(|c| c[0] == b).expect("b");
            assert_eq!(config[1], b, "{label}: hit after the compute");
            assert!((state[config] - half).norm() < TOLERANCE, "{label}: {state:?}");
        }
        let (_, cleared) = around_apply(&module, SEEDS[0], 2);
        let (_, state) = register_values(&cleared);
        assert_eq!(state.len(), 2, "{label}: {state:?}");
        for (config, amplitude) in &state {
            assert_eq!(config[1..], [0, 0, 0], "{label}: hit and the fault registers after the uncompute");
            let sign = if config[0] == 1 { -1.0 } else { 1.0 };
            assert!((amplitude - sign * half).norm() < TOLERANCE, "{label}: {state:?}");
        }
        for seed in 0..RUNS {
            let got = run(&module, seed);
            assert_eq!((&got.outcome, got.console.as_str()), (&Outcome::Returned(Some(0)), "b = 1\n"), "{label}");
            assert_eq!(got.stats.nonzero_releases, 0, "{label}: hit was released holding a value");
            assert_eq!(got.applies.iter().map(|a| a.1).collect::<Vec<_>>(), [2, 2], "{label}");
        }

        let keep = ["-DKEEP_HIT".to_string()];
        let (_, counts) = measure("kickback.c", &format!("{label}-kept"), &["hit"], flags, &keep);
        let kept = built("kickback.c", &format!("{label}-kept"), &["hit"], &counts, flags, &keep);
        let mut ones = 0;
        for seed in 0..RUNS {
            let got = run(&kept, seed);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label} kept: {got:?}");
            ones += u64::from(got.console == "b = 1\n");
            assert!(got.console == "b = 0\n" || got.console == "b = 1\n", "{label} kept: {got:?}");
            assert_eq!(got.stats.nonzero_releases, 1, "{label} kept, seed {seed}");
            assert!((got.stats.nonzero_release_weight - 0.5).abs() < TOLERANCE, "{label} kept: {:?}", got.stats);
        }
        // 64 fair draws: both values occur (each missing has probability 2^-64).
        assert!(ones > 0 && ones < RUNS, "{label} kept: {ones} of {RUNS}");
    });
}

/// The lines of a device program other than data items: its memory size and every function's text.
fn code_lines(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.starts_with("data ")).collect()
}

/// Collatz steps from `start`, at most 200, as `args_apply.c` counts them.
fn collatz_steps(start: u64) -> u64 {
    let (mut n, mut steps) = (start, 0);
    while n != 1 && steps < 200 {
        n = if n % 2 == 1 { 3 * n + 1 } else { n / 2 };
        steps += 1;
    }
    steps
}

/// The old check `relinked_images` of `rt/musl/test.py` on `rt/musl/tests/args-apply.c`, in handle form
/// (`args_apply.c`): relinking with other run arguments, in count and in length, changes the device program's data
/// only; main sees each set of arguments; the apply in the same run takes the same steps for each set, and gives
/// every row its Collatz step count.
#[test]
fn relinking_with_other_arguments_changes_only_the_data_and_not_the_applied_steps() {
    let sets: [&[&str]; 2] = [&["1000"], &["77", "a longer second argument", ""]];
    // One argument area for both links, so that the code may stay the same: the bytes of the longer set with
    // `link.py`'s default `argv[0]`, `prog`, each string with its NUL.
    let area = sets.iter().map(|set| ["prog"].iter().chain(set.iter()).map(|text| text.len() + 1).sum()).max();
    at_both_levels(|level, flags| {
        let label = format!("args-{level}");
        let measuring = budget_defines(&[("search", "BQ_UNBOUNDED".into())]);
        let text =
            link_text("args_apply.c", &format!("handles-applied-{label}-measure"), flags, &measuring, sets[0], area);
        let measured = run(&bennett_ir::load(&text).expect("valid"), SEEDS[0]);
        let count = measured.applies[0].2.expect("a count");
        let defined = budget_defines(&[("search", count.to_string())]);
        let texts: Vec<String> = sets
            .iter()
            .enumerate()
            .map(|(i, set)| {
                link_text("args_apply.c", &format!("handles-applied-{label}-{i}"), flags, &defined, set, area)
            })
            .collect();
        assert_eq!(code_lines(&texts[0]), code_lines(&texts[1]), "{label}: the relink changed the code");
        let mut reports = Vec::new();
        for (text, set) in texts.iter().zip(sets) {
            let module = bennett_ir::load(text).expect("valid");
            let got = run(&module, SEEDS[0]);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
            let first = format!("budget {}\n", set[0]);
            assert!(got.console.starts_with(&first), "{label}: {got:?}");
            let row = printed(&got.console, "search(");
            assert!(got.console.ends_with(&format!("search({row}) = {}\n", collatz_steps(row + 3))), "{label}");
            let (before, after) = around_apply(&module, SEEDS[0], 1);
            assert_applied(&before, &after, (0, 1, 2), &|row| Ok(collatz_steps(row + 3)), &label);
            reports.push(got.applies);
        }
        assert_eq!(reports[0], [(count, VALUES, Some(count), 0)], "{label}");
        assert_eq!(reports[0], reports[1], "{label}: the applied steps differ between the argument sets");
    });
}

/// The amplitudes cos(k theta / 2), sin(k theta / 2) of a qubit rotated k times by `ry(theta)` from 0.
fn rotated(k: u64) -> [f64; 2] {
    let half = k as f64 * 0.3 / 2.0;
    [half.cos(), half.sin()]
}

/// The passes, among the first `n`, whose carried value t is odd, with t = x + 1 at the first pass and the
/// Collatz step between passes, as `carried.c` computes it.
fn odd_passes(x: u64, n: u64) -> u64 {
    let mut t = x + 1;
    let mut odd = 0;
    for _ in 0..n {
        odd += t & 1;
        t = if t % 2 == 1 { 3 * t + 1 } else { t / 2 };
    }
    odd
}

/// A gate loop with a carried value (the decision of 2026-11-18) in handle form (`carried.c`): a table of control
/// bits computed by one apply and cleared by the same apply, and a decision recomputed by one small apply per pass
/// for an ordinary count, each pass a `bq_push` of the decision qubit, the gate and a `bq_pop`. After the last apply,
/// for every x, each target holds the rotation by the number of passes whose carried value is odd, every other
/// register holds 0, and no register the program releases holds a value.
#[test]
fn a_gate_loop_with_a_carried_value_is_a_table_or_a_recomputed_decision_under_a_control_scope() {
    const TABLE_PASSES: u64 = 6;
    const PASSES: u64 = 9;
    let budgets = ["table", "decision"];
    at_both_levels(|level, flags| {
        let label = format!("carried-{level}");
        let (_, counts) = measure("carried.c", &label, &budgets, flags, &[]);
        let module = built("carried.c", &label, &budgets, &counts, flags, &[]);
        let got = run(&module, SEEDS[0]);
        assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
        assert_eq!(got.applies.len() as u64, 2 + 2 * PASSES, "{label}: {got:?}");
        assert!(got.applies.iter().all(|a| a.1 == VALUES && a.3 == 0), "{label}: {got:?}");
        assert_eq!(got.stats.nonzero_releases, 0, "{label}: a released register held a value");
        let (_, after) = around_apply(&module, SEEDS[0], got.applies.len());
        let (handles, state) = register_values(&after);
        assert_eq!(handles[..3], [1, 2, 3], "{label}: x, y_table, y_recompute");
        let mut found = 0;
        for x in 0..VALUES {
            let table = rotated(odd_passes(x, TABLE_PASSES));
            let recompute = rotated(odd_passes(x, PASSES));
            for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let want = table[a as usize] * recompute[b as usize] / (VALUES as f64).sqrt();
                let mut config = vec![0; handles.len()];
                config[..3].copy_from_slice(&[x, a, b]);
                let got = state.get(&config).copied().unwrap_or_default();
                assert!((got - Complex64::new(want, 0.0)).norm() < TOLERANCE, "{label}: {config:?} {got} {want}");
                found += usize::from(want.abs() > TOLERANCE);
            }
        }
        assert_eq!(state.len(), found, "{label}: configurations beyond x and the targets: {state:?}");
        for seed in SEEDS {
            let got = run(&module, seed);
            assert_eq!(got.outcome, Outcome::Returned(Some(0)), "{label}: {got:?}");
            let x = printed(&got.console, "x ");
            let line = got.console.trim_end();
            for (prefix, passes) in [("table ", TABLE_PASSES), ("recompute ", PASSES)] {
                let bit = printed(line, prefix) as usize;
                assert!(rotated(odd_passes(x, passes))[bit].abs() > TOLERANCE, "{label}: {line}");
            }
        }
    });
}
