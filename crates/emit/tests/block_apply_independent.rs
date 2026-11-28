//! Exercise the executor's block gate compiler against direct evaluation and the handle interface.

use std::fmt::Write;

use bennett_emit::{ApplyError, ApplyMode, Construction, CountingDevice, GateCompiler};
use bennett_exec::{ApplyReport, Device, Executor, Options, Outcome, RunError, Snapshot};
use bennett_ir::{Fault, ValidModule, load};

const MODES: [ApplyMode; 2] = [ApplyMode::Automatic, ApplyMode::StepMachine];
const CALL: &str = "apply %f budget 64, fault %e, image(128, 32), fields(160, 0), ctrl list(400, 0)";
const REGISTERS: &str = "
    %q = qalloc 12
    %r = qalloc 8
    %e = qalloc 7
    %c = qalloc 2";

fn words(address: u64, entries: impl IntoIterator<Item = u64>) -> String {
    let words: Vec<_> = entries.into_iter().map(|value| format!("i64 {value}")).collect();
    format!("data {address} = {}", words.join(", "))
}

fn block_program(data: &str, body: &str, setup: &str, call: &str) -> (ValidModule, usize) {
    let source = format!(
        "memory 512
{data}
applied func @block(i64 %p) {{
entry:
    {body}
}}
func @unmarked(i64 %p) {{
entry:
    ret
}}
func @main() {{
entry:
    {setup}
    %f = faddr @block
    {call}
    ret
}}"
    );
    let steps = setup.lines().filter(|line| !line.trim().is_empty()).count() + 1;
    (load(&source).unwrap_or_else(|err| panic!("{err}\n{source}")), steps)
}

fn paused(module: &ValidModule, steps: usize) -> Executor<'_> {
    let options = Options { reversible: true, budget: Some(500), max_configurations: Some(1024), ..Options::default() };
    let mut executor =
        Executor::new(module, module.function_named("main").expect("main"), &[], options).expect("start");
    executor.keep_apply_reports();
    for _ in 0..steps {
        assert_eq!(executor.step(), None, "preparation step");
    }
    executor
}

fn assert_state(actual: &Snapshot, expected: &Snapshot, context: &str) {
    assert_eq!(actual.classical, expected.classical, "{context}: classical state");
    let distance = actual.quantum.distance(&expected.quantum);
    assert!(distance.is_some_and(|d| d <= 1e-9), "{context}: quantum state distance {distance:?}");
}

fn compare(module: &ValidModule, steps: usize, context: &str) -> (Snapshot, Snapshot, ApplyReport) {
    let mut direct = paused(module, steps);
    let before = direct.snapshot();
    assert_eq!(direct.step(), None, "{context}: direct apply");
    let expected = direct.snapshot();
    let [report] = direct.apply_reports() else { panic!("{context}: expected one direct report") };
    let report = *report;
    let mut unchanged = before.classical.clone();
    unchanged.steps += 1;
    // Applying advances the control program by one instruction.
    unchanged.frames.last_mut().expect("caller frame").inst += 1;
    assert_eq!(expected.classical, unchanged, "{context}: private changes escaped");
    for mode in MODES {
        let mut emitted = paused(module, steps);
        let mut compiled_calls = 0;
        let mut compiler = GateCompiler::new(mode, |_: &str, _: &bennett_emit::CompiledApply| compiled_calls += 1);
        assert_eq!(emitted.step_emitted(&mut compiler), None, "{context}, {mode:?}: emitted apply");
        assert_eq!(compiled_calls, 1, "{context}, {mode:?}: compiler called");
        assert!(emitted.apply_reports().is_empty(), "{context}, {mode:?}: evaluated directly");
        assert_state(&emitted.snapshot(), &expected, &format!("{context}, {mode:?}"));
        assert!(emitted.step_back().expect("undo emitted apply"));
        assert_state(&emitted.snapshot(), &before, &format!("{context}, {mode:?}: undo"));
    }
    (before, expected, report)
}

fn basis_flips(setup: &mut String, register: &str, value: u64) {
    for bit in 0..u64::BITS {
        if value >> bit & 1 != 0 {
            writeln!(setup, "    x %{register}[{bit}]").expect("write gate");
        }
    }
}

#[test]
fn basis_fields_replace_image_bits_and_xor_into_ordered_slices() {
    // A repeated input qubit is written at two offsets. The partial bytes in the image start full of ones.
    // The out fields are listed in reverse wire order and leave both neighboring qubits untouched.
    let data = format!(
        "data 12 = i8 91\ndata 128 = i64 0x8d00ffff47ffff00\n{}",
        words(160, [2, 5, 3, 6, 2, 1, 2, 3, 1, 1, 2, 1, 4, 4, 2, 1, 3, 1, 2, 1])
    );
    let body = "
    %a = add i64 %p, 1
    %b = add i64 %p, 2
    %c = add i64 %p, 3
    %d = add i64 %p, 4
    %f = add i64 %p, 6
    %x = load i8 %a
    %y = load i8 %b
    %salt = load i8 %c
    %v = add i8 %x, %salt
    %w = xor i8 %v, %y
    store i8 %w, %d
    store i8 %v, %f
    store i8 %w, 12
    store i8 0, 131
    ret";
    let call = CALL.replace("fields(160, 0)", "fields(160, 4)");
    for x in 0..8 {
        for old in [0, 0b1011_0111] {
            let mut setup = format!("{REGISTERS}\n");
            basis_flips(&mut setup, "q", (x << 2) | 1);
            basis_flips(&mut setup, "r", old);
            basis_flips(&mut setup, "e", 0x65);
            let (module, steps) = block_program(&data, body, &setup, &call);
            let context = format!("input {x}, destination {old:#04x}");
            let (_, result, _) = compare(&module, steps, &context);
            let value = x + 0x47;
            let mixed = value ^ ((x >> 1) & 1);
            let output = old ^ ((value & 7) << 5) ^ ((mixed & 15) << 1);
            let config = [(x << 2) | 1, output, 0x65, 0];
            assert_eq!(result.quantum.amplitudes.len(), 1, "{context}");
            assert_eq!(result.quantum.amplitude(&config).re, 1.0, "{context}: {config:?}");
        }
    }
}

#[test]
fn phase_bearing_shared_inputs_and_controls_gate_both_results() {
    let data = format!(
        "data 128 = i16 0x9afc\n{}\n{}",
        words(160, [1, 2, 2, 0, 1, 2, 1, 4, 1, 2]),
        words(288, [1, 2, 4, 1, 4, 1])
    );
    let body = "
    %v = load i8 %p
    %a = add i64 %p, 1
    %is_fault = icmp eq i8 %v, 3
    br %is_fault, fails, returns
fails:
    store i8 15, %a
    fault bad_argument
returns:
    ret";
    let setup = format!(
        "{REGISTERS}
    h %q[2]
    s %q[2]
    ry(0.83) %q[3]
    h %c[1]
    t %c[1]
    h %r[2]
    x %r[4]
    x %e[3]
    x %e[6]"
    );
    let call = CALL.replace("fields(160, 0), ctrl list(400, 0)", "fields(160, 2), ctrl list(288, 3)");
    let (module, steps) = block_program(&data, body, &setup, &call);
    let (before, after, report) = compare(&module, steps, "controlled return and fault");
    assert_eq!(report.inputs, 2);
    assert_eq!(report.largest, Some(6));
    assert_eq!(after.quantum.amplitudes.len(), before.quantum.amplitudes.len());
    for (config, amplitude) in &before.quantum.amplitudes {
        let mut target = config.clone();
        if config[0] & 4 != 0 && config[3] & 2 != 0 {
            if config[0] & 8 == 0 {
                target[1] ^= 10 << 1; // The return extracts the original image byte.
            } else {
                target[2] ^= 24; // A fault after a store leaves the out slice untouched.
            }
        }
        assert!((after.quantum.amplitude(&target) - amplitude).norm() <= 1e-9, "{config:?} -> {target:?}");
    }
}

#[test]
fn fields_cross_word_boundaries_and_zero_the_partial_byte() {
    let data = format!(
        "data 128 = i72 0xffffffffffffffffff\n{}",
        words(160, [1, 3, 67, 0, 1, 2, 4, 67, 9, 2, 3, 5, 1, 18, 2])
    );
    let body = "
    %dst = add i64 %p, 9
    %flag = add i64 %p, 18
    %x = load i72 %p
    %high = lshr i72 %x, 67
    %clean = icmp eq i72 %high, 0
    %byte = zext i1 %clean to i8
    store i72 %x, %dst
    store i8 %byte, %flag
    ret";
    let setup = "
    %q = qalloc 70
    %r = qalloc 72
    %e = qalloc 6
    x %q[3]
    h %q[69]
    s %q[69]
    x %r[69]
    x %r[71]";
    let call = CALL.replace("fields(160, 0)", "fields(160, 3)");
    let (module, steps) = block_program(&data, body, setup, &call);
    let (before, after, _) = compare(&module, steps, "67-bit fields");
    for (config, amplitude) in &before.quantum.amplitudes {
        let mut target = config.clone();
        target[2] ^= 1 << 4;
        target[3] ^= (config[1] >> 5) << 6;
        target[4] ^= 1 << 5; // The fault register's sixth qubit is legal as an out field.
        assert!((after.quantum.amplitude(&target) - amplitude).norm() <= 1e-9, "{config:?} -> {target:?}");
    }
}

#[test]
fn one_budget_counts_the_loop_each_callee_and_all_returns() {
    let data = words(160, [1, 0, 2, 0, 1, 2, 0, 8, 1, 2]);
    let body = "    %n = load i8 %p
    %value = call @outer(%n)
    %result = add i64 %p, 1
    store i8 %value, %result
    ret
}
func @outer(i8 %n) -> i8 {
entry:
    br loop(%n, i8 17)
loop(i8 %left, i8 %acc):
    %done = icmp eq i8 %left, 0
    br %done, finished, again
again:
    %next = call @inner(%acc)
    %remaining = sub i8 %left, 1
    br loop(%remaining, %next)
finished:
    ret %acc
}
func @inner(i8 %x) -> i8 {
entry:
    %y = xor i8 %x, 42
    ret %y";
    let setup = format!("{REGISTERS}\n    h %q[0]\n    h %q[1]\n    s %q[1]\n    x %r[0]\n    x %e[5]");
    // Entry (5), outer's entry and last check/return (4), seven steps per iteration.
    let bound = 9 + 7 * 3;
    for budget in [0, bound - 1, bound, bound + 1, 100] {
        let call = CALL.replace("budget 64", &format!("budget {budget}")).replace("fields(160, 0)", "fields(160, 2)");
        let (module, steps) = block_program(&data, body, &setup, &call);
        let (before, after, report) = compare(&module, steps, &format!("budget {budget}"));
        assert_eq!(report.inputs, 4);
        assert_eq!(
            (report.largest, report.at_budget),
            match budget {
                0 => (None, 4),
                b if b < bound => (Some(bound - 7), 1),
                _ => (Some(bound), 0),
            },
        );
        for (config, amplitude) in &before.quantum.amplitudes {
            let mut target = config.clone();
            if 9 + 7 * config[0] > budget {
                target[2] ^= 1;
            } else {
                target[1] ^= 17 ^ (42 * (config[0] & 1));
            }
            assert!(
                (after.quantum.amplitude(&target) - amplitude).norm() <= 1e-9,
                "B={budget}: {config:?} -> {target:?}"
            );
        }
    }
}

#[test]
fn setup_faults_precede_budget_and_do_not_move_the_block() {
    for (size, prep, budget, code) in [
        (65, "", 0, 19),
        (65, "", 2, 19),
        (64, "", 0, 6),
        (64, "", 2, 6),
        (49, "", 0, 6),
        (48, "h [72]", 0, 19),
        (48, "h [72]", 2, 19),
        (48, "", 0, 1),
        (48, "", 1, 0),
    ] {
        let source = format!(
            "memory 96
data 0 = zero 16
applied func @block(i64 %p) {{
entry:
    ret
}}
func @main() {{
entry:
    %e = qalloc 6
    h %e[0]
    x %e[5]
    {prep}
    %f = faddr @block
    apply %f budget {budget}, fault %e, image(0, {size}), fields(0, 0), ctrl list(0, 0)
    ret
}}"
        );
        // The caller has two 8-byte slots, so its stack ends at 80. The only size-64 base is
        // 16, leaving no room for the callee's argument. The size-48 base is 32.
        let module = load(&source).expect("placement program");
        let (before, after, _) =
            compare(&module, 4 + usize::from(!prep.is_empty()), &format!("size {size}, {prep}, B={budget}"));
        for (config, amplitude) in &before.quantum.amplitudes {
            let mut target = config.clone();
            target[0] ^= code;
            assert!(
                (after.quantum.amplitude(&target) - amplitude).norm() <= 1e-9,
                "size {size}, B={budget}: code {code}"
            );
        }
    }
}

#[test]
fn reached_primitives_fault_on_the_last_step_before_checking_operands() {
    let calls = [
        ("%w = qalloc i64 0", 8),
        ("qfree 0", 8),
        ("%w = qwidth 0", 8),
        ("%m = measure i64 0[0, 0]", 8),
        ("gate(0) 0[0] ctrl list(512, 1)", 8),
        ("rotate(0, 0) 0[0] ctrl list(512, 1)", 8),
        ("apply 0 budget 0, fault 0, image(0, 0), fields(0, 0), ctrl list(0, 0)", 8),
        ("effect 42", 7),
        ("exit i8 42", 13),
        ("fault out_of_memory", 19),
        // The IR can name these codes explicitly even when the C interface raises them via checks.
        ("fault bad_width", 20),
        ("fault out_of_handles", 21),
        ("fault bad_range", 22),
        ("fault bad_gate", 23),
        ("fault bad_argument", 24),
    ];
    let setup = format!("{REGISTERS}\n    h %q[0]\n    s %q[0]\n    x %e[0]\n    x %e[3]\n    x %e[6]\n    x %r[0]");
    for (inst, code) in calls {
        let term = if inst.starts_with("fault ") || inst.starts_with("exit ") { "" } else { "\n    ret" };
        let body = format!(
            "%x = load i1 %p
    store i8 1, 128
    br %x, stops, returns
stops:
    {inst}{term}
returns:
    ret"
        );
        for budget in [3, 4, 5] {
            let call =
                CALL.replace("budget 64", &format!("budget {budget}")).replace("fields(160, 0)", "fields(160, 1)");
            let data = words(160, [1, 0, 1, 0, 1]);
            let (module, steps) = block_program(&data, &body, &setup, &call);
            let (before, after, _) = compare(&module, steps, &format!("{inst}, B={budget}"));
            for (config, amplitude) in &before.quantum.amplitudes {
                let mut target = config.clone();
                target[2] ^= if budget == 3 {
                    1
                } else if config[0] == 1 {
                    code
                } else {
                    0
                };
                assert!(
                    (after.quantum.amplitude(&target) - amplitude).norm() <= 1e-9,
                    "{inst}, B={budget}: {config:?}"
                );
            }
        }
    }
}

fn assert_failed_step(module: &ValidModule, steps: usize, expected: Outcome, context: &str, direct: bool) {
    for mode in MODES {
        let mut executor = paused(module, steps);
        let mut before = executor.snapshot();
        let mut compiler = GateCompiler::new(mode, |_: &str, _: &bennett_emit::CompiledApply| {
            panic!("{context}: a rejected step produced a circuit");
        });
        assert_eq!(executor.step_emitted(&mut compiler), Some(expected), "{context}, {mode:?}");
        assert!(executor.apply_reports().is_empty(), "{context}: failed step reported an apply");
        before.classical.outcome = Some(expected);
        assert_eq!(executor.snapshot(), before, "{context}: failed step changed state");
    }
    if direct {
        let mut executor = paused(module, steps);
        let mut before = executor.snapshot();
        assert_eq!(executor.step(), Some(expected), "{context}: direct");
        before.classical.outcome = Some(expected);
        assert_eq!(executor.snapshot(), before, "{context}: failed step changed state");
    }
}

#[test]
fn block_validation_rejects_each_bad_operand_before_changing_state() {
    let setup = format!("{REGISTERS}\n    %short = qalloc 4\n    h %q[0]\n    h %e[0]\n    s %e[0]");
    let cases = [
        ("function before fault handle", CALL.replace("%f", "0").replace("%e", "0"), Fault::BadIndirect),
        ("same signature without apply marker", CALL.replace("%f", "2"), Fault::BadIndirect),
        ("fault handle before size", CALL.replace("%e", "0").replace("128, 32", "128, 0"), Fault::DanglingRegister),
        ("four fault qubits before image", CALL.replace("%e", "%short").replace("128, 32", "512, 32"), Fault::BadRange),
        ("size zero", CALL.replace("128, 32", "128, 0"), Fault::BadArgument),
        ("size one beyond memory", CALL.replace("128, 32", "0, 513"), Fault::BadArgument),
        ("image past last byte", CALL.replace("128, 32", "481, 32"), Fault::BadArgument),
        ("field bytes overflow", CALL.replace("160, 0", "0, 461168601842738791"), Fault::BadArgument),
        ("control bytes overflow", CALL.replace("400, 0", "0, 1152921504606846976"), Fault::BadArgument),
        ("field list one byte off end", CALL.replace("160, 0", "473, 1"), Fault::BadArgument),
        ("control list one byte off end", CALL.replace("400, 0", "497, 1"), Fault::BadArgument),
        (
            "image before bad control handle",
            CALL.replace("128, 32", "481, 32").replace("400, 0", "400, 1"),
            Fault::BadArgument,
        ),
        (
            "field list before bad control handle",
            CALL.replace("160, 0", "473, 1").replace("400, 0", "400, 1"),
            Fault::BadArgument,
        ),
        (
            "control handle before fields",
            CALL.replace("160, 0", "160, 1").replace("400, 0", "400, 1"),
            Fault::DanglingRegister,
        ),
        ("control position at width", CALL.replace("400, 0", "416, 1"), Fault::BadRange),
    ];
    let data = format!("{}\n{}", words(160, [1, 0, 1, 0, 0]), words(400, [0, 0, 4, 2]));
    for (label, call, fault) in cases {
        let (module, steps) = block_program(&data, "ret", &setup, &call);
        assert_failed_step(&module, steps, Outcome::Faulted(fault), label, true);
    }
    for (label, prep, call) in [
        ("held image byte", "h [159]", CALL.to_owned()),
        ("held field byte", "h [199]", CALL.replace("160, 0", "160, 1")),
        ("held control byte", "h [415]", CALL.replace("400, 0", "400, 1")),
    ] {
        let (module, steps) = block_program(&data, "ret", &format!("{setup}\n    {prep}"), &call);
        assert_failed_step(&module, steps, Outcome::Faulted(Fault::BadArgument), label, true);
    }
}

#[test]
fn block_validation_rejects_bad_fields_and_exclusive_qubit_aliases() {
    let setup = format!("{REGISTERS}\n    h %q[0]\n    h %r[0]\n    h %e[0]\n    t %e[0]");
    let input = [1, 10, 2, 0, 1];
    let output = [2, 0, 1, 31, 2];
    let cases = [
        ("direction zero", [1, 10, 2, 0, 0], output, [4, 1]),
        ("direction after last", [1, 10, 2, 0, 3], output, [4, 1]),
        ("field handle", [5, 10, 2, 0, 1], output, [4, 1]),
        ("field width zero", [1, 10, 0, 0, 1], output, [4, 1]),
        ("slice one past register", [1, 10, 3, 0, 1], output, [4, 1]),
        ("slice wraps", [1, u64::MAX, 2, 0, 1], output, [4, 1]),
        ("last partial byte past image", [1, 0, 9, 31, 1], output, [4, 1]),
        ("byte offset wraps", [1, 0, 9, u64::MAX, 1], output, [4, 1]),
        ("overlapping bytes", [1, 0, 9, 30, 1], output, [4, 1]),
        ("repeated out qubit", [2, 0, 1, 0, 2], output, [4, 1]),
        ("in/out shared qubit", [2, 0, 1, 0, 1], output, [4, 1]),
        ("in overlaps fault low bits", [3, 4, 1, 0, 1], output, [4, 1]),
        ("out overlaps fault low bits", input, [3, 4, 1, 31, 2], [4, 1]),
        ("control overlaps fault low bits", input, output, [3, 4]),
        ("control overlaps out field", input, output, [2, 0]),
    ];
    let call = CALL.replace("160, 0", "160, 2").replace("400, 0", "400, 1");
    for (label, a, b, control) in cases {
        let data = format!("{}\n{}", words(160, a.into_iter().chain(b)), words(400, control));
        let (module, steps) = block_program(&data, "ret", &setup, &call);
        assert_failed_step(&module, steps, Outcome::Faulted(Fault::BadArgument), label, true);
    }
    let adjacent = format!("{}\n{}", words(160, input.into_iter().chain(output)), words(400, [3, 5]));
    let (module, steps) = block_program(&adjacent, "ret", &setup, &call);
    compare(&module, steps, "fields at their upper edges, control above the fault bits");
}

#[test]
fn bad_width_range_and_kind_follow_the_handle_checks_order() {
    let setup = format!("{REGISTERS}\n    h %q[0]\n    s %q[0]\n    h %e[0]\n    %wide = qalloc 65");
    for (inst, fault) in [
        ("%bad = qalloc i64 0", Fault::BadWidth),
        ("%bad = qalloc i64 4294967296", Fault::BadWidth),
        ("%bad = measure i64 1[12, 1]", Fault::BadRange),
        ("%bad = measure i64 1[0, 0]", Fault::BadRange),
        ("%bad = measure i64 5[0, 65]", Fault::BadRange),
        ("gate(1) 1[12] ctrl list(512, 1)", Fault::BadRange),
        ("gate(0) 0[12] ctrl list(512, 1)", Fault::BadGate),
        ("gate(9) 0[12] ctrl list(512, 1)", Fault::BadGate),
        ("rotate(8, 0) 0[12] ctrl list(512, 1)", Fault::BadGate),
        ("rotate(13, 0) 0[12] ctrl list(512, 1)", Fault::BadGate),
        ("rotate(9, 0x7ff8000000000000) 0[12] ctrl list(512, 1)", Fault::BadAngle),
        ("gate(1) 1[11] ctrl list(497, 1)", Fault::BadArgument),
        ("gate(1) 1[11] ctrl list(400, 1)", Fault::QubitAlias),
        ("rotate(9, 0) 1[11] ctrl list(416, 1)", Fault::BadRange),
    ] {
        let (module, steps) = block_program(&words(400, [1, 11, 4, 2]), "ret", &setup, inst);
        assert_failed_step(&module, steps, Outcome::Faulted(fault), inst, true);
    }
    for width in [1, u32::MAX] {
        let module = load(&format!(
            "memory 64
func @main() -> i64 {{
entry:
    %r = qalloc i64 {width}
    x %r[{}]
    %w = qwidth %r
    ret %w
}}",
            width - 1
        ))
        .expect("valid allocation width edges");
        let mut device = CountingDevice::default();
        let run = Executor::run_on(&module, module.function_named("main").expect("main"), &[], Some(8), &mut device)
            .expect("start allocation edge");
        assert_eq!(run.outcome, Outcome::Returned(Some(u128::from(width))));
        assert_eq!(device.counts().peak_qubits, u64::from(width));
    }
}

#[test]
fn a_varying_address_in_the_block_is_refused_by_name() {
    let data = format!("data 128 = i32 0x00a2b000\n{}", words(160, [1, 0, 1, 0, 1, 2, 0, 8, 3, 2]));
    let body = "
    %index = load i8 %p
    %wide = zext i8 %index to i64
    %start = add i64 %p, 1
    %addr = add i64 %start, %wide
    %value = load i8 %addr
    %dst = add i64 %p, 3
    store i8 %value, %dst
    ret";
    let setup = format!("{REGISTERS}\n    h %q[0]\n    s %q[0]");
    let call = CALL.replace("160, 0", "160, 2");
    let (module, steps) = block_program(&data, body, &setup, &call);
    let mut direct = paused(&module, steps);
    let before = direct.snapshot();
    assert_eq!(direct.step(), None);
    for (config, amplitude) in &before.quantum.amplitudes {
        let mut target = config.clone();
        target[1] = if config[0] == 0 { 0xb0 } else { 0xa2 };
        assert!((direct.snapshot().quantum.amplitude(&target) - amplitude).norm() <= 1e-9);
    }
    let error = ApplyError::Unsupported {
        callee: module.function_named("block").expect("block"),
        block: bennett_ir::BlockId(0),
        index: 4,
        operation: "load",
        route: "a proved address bound within a declared memory region",
    };
    assert_failed_step(&module, steps, Outcome::Stopped(RunError::Apply(error)), "varying block address", false);
}

#[test]
fn shor_block_keeps_the_measured_circuit_counts() {
    let shor = include_str!("fixtures/shor_powmod_15.bn");
    let data = format!("{}\n{}", words(128, [7, 15, 0, 0]), words(160, [1, 0, 8, 16, 1, 2, 0, 8, 24, 2]));
    for (budget, toffolis) in [(99, 74_162), (100, 1552), (101, 1552)] {
        let source = format!(
            "{shor}
{data}
applied func @block(i64 %p) {{
entry:
    %base = load i64 %p
    %modulus_addr = add i64 %p, 8
    %modulus = load i64 %modulus_addr
    %exponent_addr = add i64 %p, 16
    %exponent = load i64 %exponent_addr
    %residue = call @powmod(%base, %exponent, %modulus)
    %residue_addr = add i64 %p, 24
    store i64 %residue, %residue_addr
    ret
}}
func @main() {{
entry:
    %x = qalloc 8
    %out = qalloc 8
    %fault = qalloc 5
    %extra1 = qalloc 5
    %extra2 = qalloc 5
    %f = faddr @block
    apply %f budget {budget}, fault %fault, image(128, 32), fields(160, 2), ctrl list(0, 0)
    ret
}}"
        );
        let module = load(&source).expect("block Shor oracle");
        let mut device = CountingDevice::default();
        let mut compiler =
            GateCompiler::new(ApplyMode::Automatic, |name: &str, emitted: &bennett_emit::CompiledApply| {
                assert_eq!(name, "block");
                let mut isolated = CountingDevice::default();
                for (column, width) in [(0, 8), (1, 8), (2, 5)] {
                    let start = column << 32;
                    isolated.allocate(start..start + width).expect("allocate oracle interface");
                }
                emitted.send(&mut isolated).expect("count isolated circuit");
                let counts = isolated.counts();
                assert_eq!(counts.toffoli, toffolis, "B={budget}");
                if budget >= 100 {
                    assert_eq!(emitted.construction, Construction::ModularInPlace { passes: 8 });
                    assert_eq!(
                        (
                            counts.one_qubit,
                            counts.two_qubit,
                            counts.peak_qubits,
                            counts.zero_released_qubits,
                            counts.depth
                        ),
                        (962, 3236, 37, 16, 3695),
                        "B={budget}",
                    );
                }
            });
        let run = Executor::run_on_with_apply(
            &module,
            module.function_named("main").expect("main"),
            &[],
            Some(32),
            &mut device,
            &mut compiler,
        )
        .expect("start counting Shor");
        assert_eq!(run.outcome, Outcome::Returned(None));
        let counts = device.counts();
        assert_eq!(counts.toffoli, toffolis, "B={budget}: harness");
        if budget >= 100 {
            assert_eq!(counts.peak_qubits, 47, "B={budget}: harness");
        }
    }
}
