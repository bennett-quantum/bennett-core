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
         configurations of weight {weight} before it\n"
    );
    assert!(report.contains(&line), "{report}");
    let counts = format!(
        "\n  dropped by the simulator: 1 configurations of amplitude at most f64::EPSILON, weight {weight} in all\n"
    );
    assert!(report.contains(&counts), "{report}");
}
