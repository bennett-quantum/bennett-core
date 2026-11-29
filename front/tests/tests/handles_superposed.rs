//! Handle-interface port of the superposed-input harness: every corpus function (`front/tests/c/corpus.c`)
//! and the floating-point, aggregate, by-value and mismatched-prototype rows, each called from an applied
//! function (`bq_apply`, private block) on a superposed input register, compiled by `bennett-cc` and
//! `bennett-front` at `-O0` and `-O2`, run on the device's direct evaluation, and compared amplitude by
//! amplitude against the natively compiled C over every input in the superposition.

#[path = "../../../crates/exec/tests/support/tolerance.rs"]
mod tolerance;

use std::path::{Path, PathBuf};
use std::process::Command;

use bennett_exec::{Executor, Outcome, Snapshot};
use bennett_front_tests::{
    CLANG_FLAGS, CLANG_O2_FLAGS, REGION_BUDGET, STACK_BYTES, c_dir, corpus_names, entry, front, native_build_with,
    native_results, options, out_dir, root, run_with_stats,
};
use bennett_ir::{Fault, Inst, ValidModule};
use num_complex::Complex64;

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
const CORPUS_INPUTS: u64 = 256;
const CORPUS_KEYS: [u64; 2] = [0, 5];
const CORPUS_SEEDS: u64 = 4;

fn handles_dir() -> PathBuf {
    root().join("front/tests/handles")
}

fn checked_output(command: &mut Command) -> String {
    let output = command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"));
    assert!(output.status.success(), "{command:?}:\n{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("tool output is UTF-8")
}

/// Compiles `source` through `bennett-cc` and `bennett-front` at `-O0` and `-O2` with `extra_flags`.
fn compile_handle(source: &Path, name: &str, extra_flags: &[&str]) -> Vec<(&'static str, ValidModule)> {
    LEVELS
        .into_iter()
        .map(|(level, flags)| {
            let tag = format!("handles_superposed_{name}_{level}");
            let bitcode = out_dir().join(format!("{tag}.bc"));
            let device = out_dir().join(format!("{tag}.bn"));
            checked_output(
                Command::new(front().with_file_name("bennett-cc"))
                    .args(flags)
                    .args(extra_flags)
                    .arg("-o")
                    .arg(&bitcode)
                    .arg(source),
            );
            checked_output(
                Command::new(front())
                    .arg(&bitcode)
                    .arg("-o")
                    .arg(&device)
                    .arg(format!("--region-budget={REGION_BUDGET}"))
                    .arg(format!("--stack-bytes={STACK_BYTES}")),
            );
            let text = std::fs::read_to_string(&device).unwrap_or_else(|e| panic!("cannot read {device:?}: {e}"));
            let module = bennett_ir::load(&text).unwrap_or_else(|e| panic!("{tag}: invalid device program: {e}"));
            (level, module)
        })
        .collect()
}

/// Builds `source` natively at `-O0` and `-O2` with `-DNATIVE` and returns both executables.
fn native_pair(source: &Path, name: &str, extra_flags: &[&str], libs: &[&str]) -> (PathBuf, PathBuf) {
    let build = |level: &str| {
        let mut flags = vec![level, "-DNATIVE"];
        flags.extend_from_slice(extra_flags);
        native_build_with(source, &format!("handles_superposed_{name}_native_{level}"), &flags, libs)
    };
    (build("-O0"), build("-O2"))
}

/// Runs both native builds with `arg`, asserts `-O0` and `-O2` agree, and returns the output lines.
fn native_lines(pair: &(PathBuf, PathBuf), arg: &str, context: &str) -> Vec<String> {
    let a = checked_output(Command::new(&pair.0).arg(arg));
    let b = checked_output(Command::new(&pair.1).arg(arg));
    assert_eq!(a, b, "{context}: native -O0 and -O2 disagree");
    a.lines().map(str::to_owned).collect()
}

/// Runs `func_name(args)` up to, not including, its first handle measurement (`MeasureSlice`), checking
/// that no released register carried a nonzero amplitude before that point and that `bq_apply` evaluated
/// the expected input counts with zero budget overflows.
fn state_before_first_measure(
    module: &ValidModule,
    func_name: &str,
    args: &[u64],
    expected_apply_inputs: &[u64],
    context: &str,
) -> Snapshot {
    let mut executor =
        Executor::new(module, entry(module, func_name), args, options(0)).unwrap_or_else(|e| panic!("{context}: {e}"));
    executor.keep_apply_reports();
    loop {
        let snapshot = executor.snapshot();
        let frame = snapshot.classical.frames.last().unwrap_or_else(|| panic!("{context}: no frame"));
        let block = module.function(frame.func).block(frame.block);
        if matches!(block.insts.get(frame.inst), Some(Inst::MeasureSlice { .. })) {
            let stats = executor.stats();
            assert_eq!(
                stats.nonzero_releases, 0,
                "{context}: a released register was not zero (weight {:e})",
                stats.nonzero_release_weight
            );
            let inputs: Vec<u64> = executor
                .apply_reports()
                .iter()
                .map(|r| {
                    assert_eq!(r.at_budget, 0, "{context}: apply reached budget: {r:?}");
                    r.inputs
                })
                .collect();
            assert_eq!(inputs, expected_apply_inputs, "{context}: apply input counts");
            return snapshot;
        }
        if let Some(outcome) = executor.step() {
            panic!("{context} ended ({outcome:?}) before measuring anything");
        }
    }
}

/// Reads the values of every live handle (in allocation order) and the exact complex amplitude for every
/// basis configuration in `snapshot`, asserting that C memory holds no qubits and that every bit outside
/// the live handles (including any released register) is zero.
fn live_state(snapshot: &Snapshot, expected_widths: &[u32], context: &str) -> Vec<(Vec<u64>, Complex64)> {
    let quantum = &snapshot.quantum;
    assert!(quantum.cells.is_empty(), "{context}: C memory must hold no qubits");
    let widths: Vec<u32> = snapshot.classical.handles.1.iter().map(|&(_, _, w)| w).collect();
    assert_eq!(widths, expected_widths, "{context}: live handle widths");
    let ranges: Vec<Vec<u64>> = snapshot
        .classical
        .handles
        .1
        .iter()
        .map(|&(_, register, width)| {
            let head = register & u64::from(u32::MAX);
            (0..u64::from(width))
                .map(|i| {
                    let wire = (head << 32) | i;
                    let (wires, first) =
                        quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("bound wire");
                    first + (wire - wires.start)
                })
                .collect()
        })
        .collect();
    let mut entries: Vec<(Vec<u64>, Complex64)> = quantum
        .amplitudes
        .iter()
        .map(|(config, amplitude)| {
            let mut leftover = config.clone();
            let values: Vec<u64> = ranges
                .iter()
                .map(|bits| {
                    let mut value = 0u64;
                    for (i, &b) in bits.iter().enumerate() {
                        let word = &mut leftover[(b / 64) as usize];
                        let mask = 1u64 << (b % 64);
                        if *word & mask != 0 {
                            value |= 1u64 << i;
                            *word &= !mask;
                        }
                    }
                    value
                })
                .collect();
            assert!(
                leftover.iter().all(|&word| word == 0),
                "{context}: nonzero bits outside live handles: {leftover:?}"
            );
            (values, *amplitude)
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// Compares basis values exactly and amplitudes within preparation roundoff.
fn assert_amplitudes(actual: &[(Vec<u64>, Complex64)], mut expected: Vec<(Vec<u64>, Complex64)>, context: &str) {
    // Each H or Ry in these preparations doubles the support, and the later gates
    // and applied functions are permutations or exact sign changes.
    let bound = tolerance::amplitudes(expected.len().ilog2() as usize);
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(actual.len(), expected.len(), "{context}: configuration count");
    for ((got_vals, got_amp), (want_vals, want_amp)) in actual.iter().zip(&expected) {
        assert_eq!(got_vals, want_vals, "{context}: register values");
        assert!(
            (*got_amp - *want_amp).norm() <= bound,
            "{context}: values {want_vals:?}: got amplitude {got_amp}, expected {want_amp}"
        );
    }
}

/// Checks that a full run of `func_name(args)` through measurement and release returns cleanly.
fn assert_completes(module: &ValidModule, func_name: &str, args: &[u64], context: &str) {
    let (outcome, _) = run_with_stats(module, func_name, args, 0);
    assert!(matches!(outcome, Outcome::Returned(Some(_))), "{context}: full run ended with {outcome:?}");
}

fn corpus_mask(key: u64) -> u64 {
    (key * 37 + 11) & 0xff
}

fn corpus_expected_fault(name: &str, x: u64) -> Option<Fault> {
    (name.ends_with("divide") && x == 0).then_some(Fault::DivideByZero)
}

#[test]
fn corpus_functions_applied_to_superposed_inputs_match_native_amplitudes() {
    let names = corpus_names();
    assert!(names.len() >= 15, "expected at least 15 corpus functions: {names:?}");
    let expected_by_name: Vec<(String, Vec<Result<u64, Fault>>)> = names
        .iter()
        .map(|name| {
            let valid_inputs: Vec<u64> =
                (0..CORPUS_INPUTS).filter(|&x| corpus_expected_fault(name, x).is_none()).collect();
            let native = native_results(name, &valid_inputs);
            assert_eq!(native.len(), valid_inputs.len(), "{name}: native result count");
            let mut results = vec![Err(Fault::DivideByZero); CORPUS_INPUTS as usize];
            for (&x, y) in valid_inputs.iter().zip(native) {
                results[x as usize] = Ok(y);
            }
            for x in 0..CORPUS_INPUTS {
                if let Some(fault) = corpus_expected_fault(name, x) {
                    results[x as usize] = Err(fault);
                }
            }
            (name.clone(), results)
        })
        .collect();

    let include_c = format!("-I{}", c_dir().display());
    let modules = compile_handle(&handles_dir().join("superposed_corpus.c"), "corpus", &[&include_c]);
    let amp = Complex64::new(1.0 / 16.0, 0.0);

    for (level, module) in &modules {
        for (name, expected_results) in &expected_by_name {
            let func = format!("superposed_{name}");
            for key in CORPUS_KEYS {
                let mask = corpus_mask(key);
                let context = format!("corpus {name} key={key} {level}");
                let snapshot = state_before_first_measure(module, &func, &[key], &[CORPUS_INPUTS], &context);
                let actual = live_state(&snapshot, &[8, 32, 5], &context);
                let expected: Vec<(Vec<u64>, Complex64)> = (0..CORPUS_INPUTS)
                    .map(|q| {
                        let x = q ^ mask;
                        let (out, code) = match expected_results[x as usize] {
                            Ok(y) => (y, 0),
                            Err(fault) => (0, fault.code()),
                        };
                        (vec![q, out, code], amp)
                    })
                    .collect();
                assert_amplitudes(&actual, expected, &context);

                for seed in 0..CORPUS_SEEDS {
                    let (outcome, _) = run_with_stats(module, &func, &[key], seed);
                    match outcome {
                        Outcome::Returned(Some(packed)) => {
                            let packed = packed as u64;
                            let code = packed >> 40;
                            let x = (packed >> 32) & 0xff;
                            let y = packed & 0xffff_ffff;
                            match expected_results[x as usize] {
                                Ok(want) => assert_eq!((code, y), (0, want), "{context} seed={seed} x={x}"),
                                Err(fault) => {
                                    assert_eq!((code, y), (fault.code(), 0), "{context} seed={seed} x={x}");
                                }
                            }
                        }
                        other => panic!("{context} seed={seed}: {other:?}"),
                    }
                }
            }
        }
    }
}

#[test]
fn floats_applied_to_superposed_inputs_match_native_amplitudes() {
    let source = handles_dir().join("superposed_float.c");
    let native = native_pair(&source, "float", &["-ffp-contract=off"], &["-lm"]);
    let parse_rows = |arg: &str, count: usize, cols: usize| -> Vec<Vec<u64>> {
        let lines = native_lines(&native, arg, arg);
        assert_eq!(lines.len(), count, "{arg}: expected {count} inputs");
        lines
            .iter()
            .map(|line| {
                let values: Vec<u64> =
                    line.split_whitespace().map(|w| w.parse().expect("native unsigned word")).collect();
                assert_eq!(values.len(), cols, "{arg}: {line:?}");
                values
            })
            .collect()
    };
    let scaled_want = parse_rows("scaled", 4, 2);
    let double_ratio_want = parse_rows("double_ratio", 16, 2);
    let long_double_want = parse_rows("long_double", 16, 3);
    let leftovers_want = parse_rows("leftovers", 16, 3);
    let boundaries_want = parse_rows("boundaries", 16, 3);

    let modules = compile_handle(&source, "float", &["-ffp-contract=off"]);
    let half = Complex64::new(std::f64::consts::FRAC_1_SQRT_2, 0.0);
    let quarter = Complex64::new(0.25, 0.0);

    for (level, module) in &modules {
        // 1. Doubles: controlled apply on [3.7, -0.0, 1e308, +inf].
        for row in &scaled_want {
            let (xbits, y) = (row[0], row[1]);
            let context = format!("double_scaled({xbits:#x}) {level}");
            let snapshot = state_before_first_measure(module, "double_scaled", &[xbits], &[1], &context);
            let actual = live_state(&snapshot, &[1, 64, 5], &context);
            assert_amplitudes(&actual, vec![(vec![0, 0, 0], half), (vec![1, y, 0], half)], &context);
            assert_completes(module, "double_scaled", &[xbits], &context);
        }

        // 2. Doubles: superposed ratio and controlled X from double comparison.
        {
            let context = format!("double_ratio {level}");
            let snapshot = state_before_first_measure(module, "double_ratio", &[], &[16, 16], &context);
            let actual = live_state(&snapshot, &[4, 64, 1, 5, 5], &context);
            let expected: Vec<_> = double_ratio_want
                .iter()
                .enumerate()
                .map(|(k, row)| (vec![k as u64, row[0], row[1], 0, 0], quarter))
                .collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, "double_ratio", &[], &context);
        }

        // 3. Doubles: folded rotation angle RY(half_angle(1.0)).
        {
            let context = format!("double_folded {level}");
            let snapshot = state_before_first_measure(module, "double_folded", &[], &[], &context);
            let actual = live_state(&snapshot, &[1], &context);
            let expected =
                vec![(vec![0], Complex64::new(0.25_f64.cos(), 0.0)), (vec![1], Complex64::new(0.25_f64.sin(), 0.0))];
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, "double_folded", &[], &context);
        }

        // 4. Long double: superposed ratio and comparison.
        {
            let context = format!("long_double_ratio {level}");
            let snapshot = state_before_first_measure(module, "long_double_ratio", &[], &[16, 16], &context);
            let actual = live_state(&snapshot, &[4, 64, 16, 1, 5, 5], &context);
            let expected: Vec<_> = long_double_want
                .iter()
                .enumerate()
                .map(|(k, row)| (vec![k as u64, row[0], row[1], row[2], 0, 0], quarter))
                .collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, "long_double_ratio", &[], &context);
        }

        // 5. Leftovers: fmal, __int128 <-> double, _Float16 / __bf16.
        {
            let context = format!("leftovers_ratio {level}");
            let snapshot = state_before_first_measure(module, "leftovers_ratio", &[], &[16], &context);
            let actual = live_state(&snapshot, &[4, 64, 64, 64, 5], &context);
            let expected: Vec<_> = leftovers_want
                .iter()
                .enumerate()
                .map(|(k, row)| (vec![k as u64, row[0], row[1], row[2], 0], quarter))
                .collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, "leftovers_ratio", &[], &context);
        }

        // 6. Correlated cancellation and rounding boundaries.
        {
            let context = format!("boundaries_ratio {level}");
            let snapshot = state_before_first_measure(module, "boundaries_ratio", &[], &[16], &context);
            let actual = live_state(&snapshot, &[4, 64, 64, 64, 5], &context);
            let expected: Vec<_> = boundaries_want
                .iter()
                .enumerate()
                .map(|(k, row)| (vec![k as u64, row[0], row[1], row[2], 0], quarter))
                .collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, "boundaries_ratio", &[], &context);
        }
    }
}

#[test]
fn aggregates_applied_to_superposed_inputs_match_native_amplitudes_and_phases() {
    let source = handles_dir().join("superposed_aggregates.c");
    let native = native_pair(&source, "aggregates", &[], &[]);

    let small_want: Vec<(u64, u64)> = native_lines(&native, "small", "small_results")
        .iter()
        .map(|line| {
            let mut words = line.split_whitespace().map(|w| w.parse::<u64>().expect("native word"));
            (words.next().expect("first"), words.next().expect("second"))
        })
        .collect();
    assert_eq!(small_want.len(), 16);

    let shape_wants: Vec<Vec<(u64, u64)>> = (0..8)
        .map(|shape| {
            let arg = format!("shape{shape}");
            let rows: Vec<(u64, u64)> = native_lines(&native, &arg, &arg)
                .iter()
                .map(|line| {
                    let mut words = line.split_whitespace().map(|w| w.parse::<u64>().expect("native word"));
                    (words.next().expect("y"), words.next().expect("parity"))
                })
                .collect();
            assert_eq!(rows.len(), 8);
            rows
        })
        .collect();

    let modules = compile_handle(&source, "aggregates", &[]);
    let quarter = Complex64::new(0.25, 0.0);

    for (level, module) in &modules {
        // Small struct results: pair and mixed.
        {
            let context = format!("small_results_ratio {level}");
            let snapshot = state_before_first_measure(module, "small_results_ratio", &[], &[16], &context);
            let actual = live_state(&snapshot, &[4, 64, 64, 5], &context);
            let expected: Vec<_> =
                small_want.iter().enumerate().map(|(k, &(f, s))| (vec![k as u64, f, s, 0], quarter)).collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, "small_results_ratio", &[], &context);
        }

        // All eight ABI aggregate shapes (including shapes 6 and 7 at -O2) with phase kickback.
        for (shape, rows) in shape_wants.iter().enumerate() {
            let func = format!("abi_shape_{shape}");
            let context = format!("{func} {level}");
            let snapshot = state_before_first_measure(module, &func, &[], &[4, 8, 8], &context);
            let actual = live_state(&snapshot, &[3, 64, 1, 5, 5, 5], &context);
            let mut expected = Vec::with_capacity(16);
            for (k, &(y, parity)) in rows.iter().enumerate() {
                for phase in 0..2u64 {
                    let sign = if (phase & parity) != 0 { -1.0 } else { 1.0 };
                    expected.push((vec![k as u64, y, phase, 0, 0, 0], Complex64::new(sign * 0.25, 0.0)));
                }
            }
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, &func, &[], &context);
        }
    }
}

#[test]
fn by_value_calls_applied_to_superposed_inputs_match_native_amplitudes() {
    let source = handles_dir().join("superposed_byval.c");
    let native = native_pair(&source, "byval", &[], &[]);
    let shape_wants: Vec<Vec<u64>> = (0..4)
        .map(|shape| {
            let rows: Vec<u64> = native_lines(&native, &shape.to_string(), &format!("byval_shape_{shape}"))
                .iter()
                .map(|line| line.parse().expect("native word"))
                .collect();
            assert_eq!(rows.len(), 8);
            rows
        })
        .collect();

    let modules = compile_handle(&source, "byval", &[]);
    let amp = Complex64::new(1.0 / 8.0_f64.sqrt(), 0.0);

    for (level, module) in &modules {
        for (shape, rows) in shape_wants.iter().enumerate() {
            let func = format!("byval_shape_{shape}");
            let context = format!("{func} {level}");
            let snapshot = state_before_first_measure(module, &func, &[], &[8], &context);
            let actual = live_state(&snapshot, &[3, 8, 5], &context);
            let expected: Vec<_> = rows.iter().enumerate().map(|(k, &y)| (vec![k as u64, y, 0], amp)).collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, &func, &[], &context);
        }
    }
}

#[test]
fn mismatched_prototypes_applied_to_superposed_inputs_match_native_amplitudes() {
    let source = handles_dir().join("superposed_proto.c");
    let native = native_pair(&source, "proto", &["-w"], &[]);
    let shape_wants: Vec<Vec<u64>> = (0..4)
        .map(|shape| {
            let rows: Vec<u64> = native_lines(&native, &shape.to_string(), &format!("proto_shape_{shape}"))
                .iter()
                .map(|line| line.parse().expect("native word"))
                .collect();
            assert_eq!(rows.len(), 8);
            rows
        })
        .collect();

    let modules = compile_handle(&source, "proto", &["-w"]);

    for (level, module) in &modules {
        for (shape, rows) in shape_wants.iter().enumerate() {
            let func = format!("proto_shape_{shape}");
            let context = format!("{func} {level}");
            let snapshot = state_before_first_measure(module, &func, &[], &[8], &context);
            let actual = live_state(&snapshot, &[3, 32, 5], &context);
            let expected: Vec<_> = rows
                .iter()
                .enumerate()
                .map(|(k, &y)| {
                    let amp = if k & 1 == 0 { 0.3_f64.cos() } else { 0.3_f64.sin() } / 2.0;
                    (vec![k as u64, y, 0], Complex64::new(amp, 0.0))
                })
                .collect();
            assert_amplitudes(&actual, expected, &context);
            assert_completes(module, &func, &[], &context);
        }
    }
}
