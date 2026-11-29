//! The step report of a measuring run (`docs/DESIGN.md`, "The step report"): for each `apply` the simulator
//! evaluates directly, its position among every `apply` the run executed, its function, its budget, the
//! inputs evaluated, the largest step count among inputs that returned or faulted (the faulting step
//! counted) and how many the budget ended. Checked against each input run on its own as the entry of a run,
//! whose step count the executor reports, and by replaying with the reported count as the budget.

#[path = "support/tolerance.rs"]
mod tolerance;

mod common;

use bennett_emit::{ApplyInput, ApplyMode, compile_apply_with};
use bennett_exec::{ApplyReport, Dropped, Executor, Options, Outcome};
use bennett_ir::{Fault, ValidModule};
use common::{bounded, executor, run};

/// Runs `main(args)` keeping the step reports.
fn reported<'m>(module: &'m ValidModule, args: &[u64], options: Options) -> (Outcome, Executor<'m>) {
    let mut executor = executor(module, "main", args, options);
    executor.keep_apply_reports();
    (executor.run(), executor)
}

/// `@count` counts down from its input and returns after a number of steps that grows with it; `@main`
/// applies it to a register of three qubits in uniform superposition, then to the register at 5, then with a
/// budget that only inputs below 4 meet.
const PROGRAM: &str = "memory 256
func @count(i3 %x) -> i3 {
entry:
    br loop(%x)
loop(i3 %n):
    %done = icmp eq i3 %n, 0
    br %done, out, next
next:
    %m = sub i3 %n, 1
    br loop(%m)
out:
    ret %x
}
func @main(i64 %b) -> i5 {
entry:
    %x = qalloc 3
    h %x
    h %x[1]
    h %x[2]
    %o = qalloc 3
    %f = qalloc 5
    apply @count(%x) -> %o, %f budget 100
    %y = qalloc 3
    x %y
    x %y[2]
    %p = qalloc 3
    apply @count(%y) -> %p, %f budget 100
    %q = qalloc 3
    apply @count(%x) -> %q, %f budget %b
    %m = measure %f
    ret %m
}";

/// The steps `@count(x)` takes when it is the entry of a run.
fn steps_alone(module: &bennett_ir::ValidModule, x: u64) -> u64 {
    let (outcome, executor) = run(module, "count", &[x], bounded());
    assert_eq!(outcome, Outcome::Returned(Some(u128::from(x))));
    executor.stats().steps
}

#[test]
fn each_apply_reports_its_inputs_and_their_largest_step_count() {
    let module = common::load(PROGRAM);
    let alone: Vec<u64> = (0..8).map(|x| steps_alone(&module, x)).collect();
    assert!(alone.windows(2).all(|pair| pair[0] < pair[1]), "{alone:?}");
    let count = module.function_named("count").expect("count");
    // A budget that inputs 0 to 3 meet and 4 to 7 do not.
    let budget = alone[3];
    let options = Options { allow_region_faults: true, ..bounded() };
    let (outcome, executor) = reported(&module, &[budget], options);
    assert!(matches!(outcome, Outcome::Returned(Some(_))), "{outcome:?}");
    let report = |position, budget, largest, at_budget| ApplyReport {
        position,
        callee: count,
        budget,
        inputs: 8,
        largest: Some(largest),
        at_budget,
        dropped: Dropped::default(),
    };
    assert_eq!(
        executor.apply_reports(),
        [report(1, 100, alone[7], 0), report(2, 100, alone[5], 0), report(3, budget, alone[3], 4)]
    );
    // Without asking for them, a run keeps none.
    assert_eq!(run(&module, "main", &[budget], options).1.apply_reports(), []);
}

/// `@f` faults on its third step for input 0 (a division by zero, or an explicit `fault budget`) and returns
/// on its second for input 1. A fault counts the step that faulted: the reported count, as the budget,
/// gives the same fault code, and one step less gives `budget`. An explicit `fault budget` is a fault the
/// budget did not cause: it has a count, and no input is at the budget.
#[test]
fn a_faulting_input_counts_its_faulting_step_and_an_explicit_budget_fault_is_a_fault() {
    for (fault, code) in [("udiv", Fault::DivideByZero), ("fault budget", Fault::Budget)] {
        let (body, end) = if fault == "udiv" {
            ("%a = add i8 1, 1\n    %z = udiv i8 %a, 0", "ret %x")
        } else {
            ("%a = add i8 1, 1", "fault budget")
        };
        let module = common::load(&format!(
            "memory 256
func @f(i1 %x) -> i1 {{
entry:
    br %x, done, zero
zero:
    {body}
    {end}
done:
    ret %x
}}
func @main(i64 %b) -> i5 {{
entry:
    %x = qalloc 1
    h %x
    %o = qalloc 1
    %f = qalloc 5
    apply @f(%x) -> %o, %f budget %b
    %m = measure %f
    ret %m
}}"
        ));
        let options = Options { allow_region_faults: true, seed: 1, ..bounded() };
        let (_, executor) = reported(&module, &[100], options);
        let [report] = executor.apply_reports() else { panic!("{fault}: one report") };
        // Input 0: the branch, the addition and the faulting step; input 1: the branch and the return.
        assert_eq!((report.largest, report.at_budget), (Some(3), 0), "{fault}");
        // Replayed on the input that faulted, with the reported count as the budget: the same code.
        let input = |budget: u64| {
            let text = at_zero(body, end);
            let module = common::load(&text);
            run(&module, "main", &[budget], options).0
        };
        assert_eq!(input(3), Outcome::Returned(Some(u128::from(code.code()))), "{fault}");
        assert_eq!(input(2), Outcome::Returned(Some(u128::from(Fault::Budget.code()))), "{fault}");
    }
}

/// The program of the test above with the register at 0 instead of in superposition.
fn at_zero(body: &str, end: &str) -> String {
    format!(
        "memory 256
func @f(i1 %x) -> i1 {{
entry:
    br %x, done, zero
zero:
    {body}
    {end}
done:
    ret %x
}}
func @main(i64 %b) -> i5 {{
entry:
    %x = qalloc 1
    %o = qalloc 1
    %f = qalloc 5
    apply @f(%x) -> %o, %f budget %b
    %m = measure %f
    ret %m
}}"
    )
}

/// A report's position counts every `apply` the run executed, those compiled to gates included: the first
/// `apply` runs compiled, the second evaluated directly, and its report is the second.
#[test]
fn a_reports_position_counts_compiled_applies_too() {
    let module = common::load(PROGRAM);
    let options = Options { allow_region_faults: true, ..bounded() };
    let mut executor = executor(&module, "main", &[1000], options);
    executor.keep_apply_reports();
    let mut compiler = |input: ApplyInput<'_>| Ok(compile_apply_with(input, ApplyMode::Automatic)?.block);
    while executor.apply_reports().is_empty() && executor.outcome().is_none() {
        // Compile the first `apply`, the seventh step, and evaluate the rest.
        let compiled_so_far = executor.stats().steps;
        if compiled_so_far < 7 {
            executor.step_emitted(&mut compiler);
        } else {
            executor.step();
        }
    }
    assert_eq!(executor.apply_reports()[0].position, 2, "{:?}", executor.apply_reports());
}

/// Undoing an `apply` runs it again, which adds no report.
#[test]
fn reversing_a_run_adds_no_report() {
    let module = common::load(PROGRAM);
    let options = Options { allow_region_faults: true, reversible: true, ..bounded() };
    let mut executor = common::executor(&module, "main", &[1000], options);
    executor.keep_apply_reports();
    while executor.step().is_none() {
        if executor.apply_reports().len() == 2 {
            break;
        }
    }
    let before = executor.apply_reports().to_vec();
    assert_eq!(before.len(), 2);
    while executor.step_back().expect("reversible") {}
    assert_eq!(executor.apply_reports(), before);
}

/// The bits of the angle 2^-54: `Ry` by it leaves an amplitude of about 2^-55 on 1, below `f64::EPSILON`.
const TINY_ANGLE_BITS: u64 = 0x3c90_0000_0000_0000;

/// The bits of the angle 2^-600: `Ry` by it leaves an amplitude of about 2^-601 on 1, whose square, about
/// 2^-1202, underflows binary64 to zero.
const UNDERFLOW_ANGLE_BITS: u64 = 0x1a70_0000_0000_0000;

/// A rotation by 0.5 leaves both amplitudes far above `f64::EPSILON`.
const HALF_ANGLE_BITS: u64 = 0x3fe0_0000_0000_0000;

/// One qubit rotated by `Ry(angle)` from 0, then an `apply` to a block whose one in field is that qubit.
fn rotated_block_apply(angle_bits: u64) -> String {
    format!(
        "memory 1024
data 64 = i64 1, i64 0, i64 1, i64 0, i64 1
applied func @visit(i64 %p) {{
entry:
    ret
}}
func @main() -> i64 {{
entry:
    %q = qalloc i64 1
    %e = qalloc i64 5
    rotate(10, {angle_bits}) %q[0] ctrl list(0,0)
    apply 1 budget 10, fault %e, image(0,1), fields(64,1), ctrl list(0,0)
    %v = measure i64 %e[0,5]
    ret %v
}}"
    )
}

/// The same rotation, then an `apply` of the register form to the qubit.
fn rotated_register_apply(angle_bits: u64) -> String {
    format!(
        "memory 256
func @same(i1 %x) -> i1 {{
entry:
    ret %x
}}
func @main() -> i5 {{
entry:
    %x = qalloc 1
    rotate(10, {angle_bits}) %x
    %o = qalloc 1
    %f = qalloc 5
    apply @same(%x) -> %o, %f budget 10
    %m = measure %f
    ret %m
}}"
    )
}

/// A measured budget covers the configurations the simulator kept, and the report says what it dropped.
/// After `Ry(2^-54)` the ideal state has two configurations, the second of weight sin(2^-55)^2, about
/// 2^-110; the simulator drops the second (its amplitude is at most `f64::EPSILON`), so the `apply` evaluates
/// one input, and its report and the run's counts show one dropped configuration of that weight. After
/// `Ry(2^-600)` the dropped configuration's weight underflows to zero and it is counted all the same. After
/// `Ry(0.5)` nothing is dropped and both inputs are evaluated.
#[test]
fn the_report_says_what_the_simulator_dropped_before_the_apply() {
    let tiny_weight = (2f64.powi(-55)).sin().powi(2);
    for (form, program) in [("block", rotated_block_apply as fn(u64) -> String), ("register", rotated_register_apply)] {
        let module = common::load(&program(TINY_ANGLE_BITS));
        let (outcome, executor) = reported(&module, &[], bounded());
        assert_eq!(outcome, Outcome::Returned(Some(0)), "{form}");
        let [report] = executor.apply_reports() else { panic!("{form}: one report") };
        assert_eq!((report.inputs, report.at_budget), (1, 0), "{form}: {report:?}");
        assert_eq!(report.dropped.configurations, 1, "{form}: {report:?}");
        assert!(
            (report.dropped.weight - tiny_weight).abs() <= tiny_weight * tolerance::operations(3),
            "{form}: {report:?}"
        );
        assert_eq!(report.dropped.underflowed, 0, "{form}: {report:?}");
        assert_eq!(executor.stats().dropped, report.dropped, "{form}: the run's count");

        // A dropped amplitude whose weight underflows is counted, its weight adding nothing.
        let module = common::load(&program(UNDERFLOW_ANGLE_BITS));
        let (_, executor) = reported(&module, &[], bounded());
        let [report] = executor.apply_reports() else { panic!("{form}: one report") };
        let underflowed = Dropped { configurations: 1, weight: 0.0, underflowed: 1 };
        assert_eq!((report.inputs, report.dropped), (1, underflowed), "{form}: {report:?}");
        assert_eq!(executor.stats().dropped, underflowed, "{form}: the run's count");

        let module = common::load(&program(HALF_ANGLE_BITS));
        let (_, executor) = reported(&module, &[], bounded());
        let [report] = executor.apply_reports() else { panic!("{form}: one report") };
        assert_eq!((report.inputs, report.dropped), (2, Dropped::default()), "{form}: {report:?}");
        assert_eq!(executor.stats().dropped, Dropped::default(), "{form}");
    }
}
