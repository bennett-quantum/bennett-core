//! An apply to a block through the CLI (`fixtures/apply-block.bn`): the simulator gives `(x + 1) mod 4`
//! for `x = 2`, with a step report under `--stats`; the counting device, the OpenQASM writer and
//! `--apply-circuit auto` run the gate emitter's circuit for it and give the same result. A program that reads
//! its fault register goes on with the counter's simulated outcomes, where synthetic bits stop it.

use std::process::Command;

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

#[test]
fn count_outcomes_need_the_counter() {
    let output = bennett(&["--count-outcomes", "simulated", FIXTURE, "--arg", "0"]);
    assert!(!output.status.success());
    assert!(text(&output).contains("--count-outcomes requires --device count"), "{}", text(&output));
}
