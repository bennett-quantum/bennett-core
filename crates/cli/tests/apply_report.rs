//! The step report of each `apply` through the CLI: `bennett run --stats` prints, per `apply` the simulator
//! evaluates directly, its position, function, inputs, largest step count and the inputs at the budget
//! (`fixtures/apply-report.bn`).

use std::process::Command;

#[test]
fn run_with_stats_prints_one_report_line_per_apply() {
    let output = Command::new(env!("CARGO_BIN_EXE_bennett"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["run", "--stats", "--allow-region-faults", "tests/fixtures/apply-report.bn"])
        .output()
        .expect("ran bennett");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = String::from_utf8(output.stdout).expect("a text report");
    // Input 3 takes 1 + 4 * 3 + 2 + 1 steps: the first branch, four per pass, the last test and its branch,
    // and the return.
    assert!(
        report.contains("\n  apply 1 @count budget 100: 4 inputs, largest step count 16, 0 at the budget\n"),
        "{report}"
    );
    assert!(
        report.contains("\n  apply 2 @count budget 1: 4 inputs, largest step count none, 4 at the budget\n"),
        "{report}"
    );
}

/// What the simulator dropped before an `apply` is on its report line and in the run's counts
/// (`fixtures/dropped-before-apply.bn`): after `Ry(2^-54)` one configuration of weight about 2^-110.
#[test]
fn run_with_stats_says_what_the_simulator_dropped() {
    let output = Command::new(env!("CARGO_BIN_EXE_bennett"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["run", "--stats", "tests/fixtures/dropped-before-apply.bn"])
        .output()
        .expect("ran bennett");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = String::from_utf8(output.stdout).expect("a text report");
    let weight = format!("{:e}", 2f64.powi(-55).sin().powi(2));
    let line = format!(
        "\n  apply 1 @visit budget 10: 1 inputs, largest step count 1, 0 at the budget; the simulator had dropped 1 \
         configurations before it, weight {weight} in all\n"
    );
    assert!(report.contains(&line), "{report}");
    let counts = format!(
        "\n  dropped by the simulator: 1 configurations of amplitude at most f64::EPSILON, weight {weight} in all\n"
    );
    assert!(report.contains(&counts), "{report}");
}

/// With `--reverse` the count is the whole run's, the reversal included (`fixtures/dropped-reversed.bn`):
/// undoing `Ry(2^-54)` from the kept configuration leaves a second amplitude of about 2^-55, which the
/// simulator drops too, so two configurations are counted, not the forward run's one.
#[test]
fn run_with_stats_and_reverse_counts_what_the_reversal_dropped() {
    let output = Command::new(env!("CARGO_BIN_EXE_bennett"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["run", "--stats", "--reverse", "tests/fixtures/dropped-reversed.bn"])
        .output()
        .expect("ran bennett");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = String::from_utf8(output.stdout).expect("a text report");
    let weight = format!("{:e}", 2.0 * 2f64.powi(-55).sin().powi(2));
    let counts = format!(
        "\n  dropped by the simulator: 2 configurations of amplitude at most f64::EPSILON, weight {weight} in all\n"
    );
    assert!(report.contains(&counts), "{report}");
}

/// An amplitude whose square underflows binary64 is still counted, and the weight is said to be a lower
/// bound (`fixtures/dropped-underflow.bn`): after `Ry(2^-600)` the dropped amplitude is about 2^-601, its
/// weight about 2^-1202, below the smallest binary64.
#[test]
fn run_with_stats_counts_a_dropped_configuration_whose_weight_underflows() {
    let output = Command::new(env!("CARGO_BIN_EXE_bennett"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["run", "--stats", "tests/fixtures/dropped-underflow.bn"])
        .output()
        .expect("ran bennett");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report = String::from_utf8(output.stdout).expect("a text report");
    let bound = "weight at least 0e0 in all (1 of them too small for binary64, counted as 0)";
    let line = format!(
        "\n  apply 1 @visit budget 10: 1 inputs, largest step count 1, 0 at the budget; the simulator had dropped 1 \
         configurations before it, {bound}\n"
    );
    assert!(report.contains(&line), "{report}");
    let counts = format!("\n  dropped by the simulator: 1 configurations of amplitude at most f64::EPSILON, {bound}\n");
    assert!(report.contains(&counts), "{report}");
}
