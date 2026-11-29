//! Copied call paths, their continuations and their shared budget.

use std::fmt::Write;

use bennett_ir::Fault;

use super::{
    ApplyError, ApplyInput, ApplyMode, Argument, Construction, CountingDevice, Device, Executor, Options, Outcome,
    RunError, apply_input, compare_controls, compile_apply_with, control_example, load,
};

#[test]
fn saved_loop_after_a_copied_call_and_early_exit_shares_one_budget() {
    let module = control_example(
        r#"
memory 1024
func @f(i3 %x) -> i8 {
entry:
    %r = call @count(%x)
    %result = add i8 %r, 4
    ret %result
}
func @count(i3 %x) -> i8 {
entry:
    %large = icmp ugt i3 %x, 1
    br %large, loop(%x, i8 0), finish(i8 0)
loop(i3 %remaining, i8 %n):
    %next = sub i3 %remaining, 1
    %inc = add i8 %n, 1
    %more = icmp ugt i3 %next, 1
    br %more, loop(%next, %inc), finish(%inc)
finish(i8 %out):
    ret %out
}
"#,
        3,
        "",
    );
    for budget in 0..=31 {
        let (construction, _) = compare_controls(&module, budget, ApplyMode::Automatic, |x| {
            let passes = x.saturating_sub(1);
            if budget < 6 + 4 * passes { (0, 1) } else { (4 + passes, 0) }
        });
        if budget >= 3 {
            assert!(matches!(construction, Construction::SavedDecisions { .. }), "{construction}, B={budget}");
        }
    }
}

#[test]
fn copied_arguments_keep_proved_high_bits() {
    let module = control_example(
        r#"
memory 4096
func @f(i1 %x) -> i8 {
entry:
    %wide = zext i1 %x to i64
    %result = call @relay(%wide)
    ret %result
}
func @relay(i64 %wide) -> i8 {
entry:
    %high = lshr i64 %wide, 1
    %base = faddr @leaf
    %address = add i64 %base, %high
    %result = call_indirect fn(i64) -> i8 %address(%wide)
    ret %result
}
func @leaf(i64 %wide) -> i8 {
entry:
    %low = trunc i64 %wide to i8
    %result = add i8 %low, 7
    ret %result
}
"#,
        1,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in 0..=12 {
            compare_controls(&module, budget, mode, |x| if budget < 11 { (0, 1) } else { (7 + x, 0) });
        }
    }
}

#[test]
fn bypassed_indirect_calls_do_not_copy_recursive_targets() {
    for condition in ["1", "%same"] {
        let source = format!(
            r#"
memory 4096
func @f(i1 %x) -> i8 {{
entry:
    br %x, choose, early
choose:
    %same = icmp eq i1 %x, %x
    br {condition}, done, cold
cold:
    %address = faddr @leaf
    %result = call_indirect fn() -> i8 %address()
    ret %result
early:
    ret 7
done:
    ret 8
}}
func @leaf() -> i8 {{
entry:
    %again = call @leaf()
    ret %again
}}
"#
        );
        let module = control_example(&source, 1, "");
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            for budget in 0..=6 {
                compare_controls(&module, budget, mode, |x| if budget < 2 + 2 * x { (0, 1) } else { (7 + x, 0) });
            }
        }
    }
}

#[test]
fn two_call_sites_keep_distinct_continuations() {
    let module = control_example(
        r#"
memory 1024
func @f(i3 %x) -> i8 {
entry:
    %odd = trunc i3 %x to i1
    br %odd, left, right
left:
    %l = call @leaf(%x)
    %a = add i8 %l, 1
    ret %a
right:
    %addr = faddr @leaf
    %r = call @invoke(%addr, %x)
    %b = add i8 %r, 2
    ret %b
}
func @invoke(i64 %addr, i3 %x) -> i8 {
entry:
    %value = call_indirect fn(i3) -> i8 %addr(%x)
    ret %value
}
func @leaf(i3 %x) -> i8 {
entry:
    %value = zext i3 %x to i8
    ret %value
}
"#,
        3,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in 0..=11 {
            compare_controls(&module, budget, mode, |x| {
                let (steps, offset) = if x & 1 == 1 { (7, 1) } else { (10, 2) };
                if budget < steps { (0, 1) } else { (x + offset, 0) }
            });
        }
    }
}

#[test]
fn two_calls_at_one_site_share_the_clock_and_refresh_the_frame() {
    let module = control_example(
        r#"
memory 1024
func @f(i3 %x) -> i8 {
entry:
    br again(%x, i2 0)
again(i3 %arg, i2 %count):
    %value = call @update(%arg)
    %next = add i2 %count, 1
    %done = icmp eq i2 %next, 2
    br %done, finish, again(%value, %next)
finish:
    %out = zext i3 %value to i8
    ret %out
}
func @update(i3 %x) -> i3 {
entry:
    %odd = trunc i3 %x to i1
    br %odd, odd, even
odd:
    %plus_two = add i3 %x, 2
    ret %plus_two
even:
    %plus_one = add i3 %x, 1
    ret %plus_one
}
"#,
        3,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in [0, 8, 18, 19, 20] {
            let (construction, _) =
                compare_controls(
                    &module,
                    budget,
                    mode,
                    |x| {
                        if budget < 19 { (0, 1) } else { ((x + 3 + (x & 1)) & 7, 0) }
                    },
                );
            if budget >= 19 {
                match mode {
                    ApplyMode::Automatic => assert_eq!(construction, Construction::Controlled { proved_passes: 0 }),
                    ApplyMode::StepMachine => assert!(matches!(construction, Construction::StepMachine { .. })),
                }
            }
        }
    }
}

#[test]
fn frame_reservation_distinguishes_seven_and_eight_stack_bytes() {
    for (function, available, budget, out, fault) in [
        ("    %value = add i8 3, 4\n    ret %value", 7, 0, 0, 6),
        ("    %value = add i8 3, 4\n    ret %value", 8, 0, 0, 1),
        ("    %value = call @leaf(i8 7)\n    ret %value", 15, 0, 0, 1),
        ("    %value = call @leaf(i8 7)\n    ret %value", 15, 1, 0, 6),
        ("    %value = call @leaf(i8 7)\n    ret %value", 16, 2, 0, 1),
        ("    %value = call @leaf(i8 7)\n    ret %value", 16, 3, 7, 0),
        ("    call @noop()\n    ret 7", 0, 3, 7, 0),
        ("    %value = call_indirect fn(i8) -> i8 0(i8 7)\n    ret %value", 8, 1, 0, 4),
        ("    %addr = faddr @leaf\n    %value = call_indirect fn(i1) -> i8 %addr(i1 0)\n    ret %value", 16, 2, 0, 4),
    ] {
        let memory = 25 + available; // The caller uses 24 bytes and the static floor is one.
        let module = load(&format!(
            r#"
memory {memory}
data 0 = i8 0
func @f() -> i8 {{
entry:
{function}
}}
func @leaf(i8 %value) -> i8 {{
entry:
    ret %value
}}
func @noop() {{
entry:
    ret
}}
func @main(i64 %budget) {{
entry:
    %out = qalloc 8
    %fault = qalloc 5
    apply @f() -> %out, %fault budget %budget
    ret
}}
"#
        ))
        .expect("valid call example");
        let entry = module.function_named("main").expect("main");
        let options = Options { machine_meaning: true, ..Options::default() };
        let mut direct = Executor::new(&module, entry, &[budget], options).expect("direct run");
        assert_eq!(direct.run(), Outcome::Returned(None));
        let state = direct.snapshot();
        assert_eq!(state.quantum.amplitudes[0].0, [out, fault], "{function}, {available} bytes, B={budget}");
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            let mut emitted = Executor::new(&module, entry, &[budget], options).expect("gate run");
            let mut compile = |input: ApplyInput<'_>| Ok(compile_apply_with(input, mode)?.block);
            assert_eq!(emitted.run_emitted(&mut compile), Outcome::Returned(None));
            assert_eq!(emitted.snapshot(), state, "{function}, {available} bytes, B={budget}, {mode:?}");
        }
    }
}

#[test]
fn a_grandchild_reserves_stack_below_its_parent() {
    for memory in [40, 48] {
        let module = load(&format!(
            r#"
memory {memory}
func @main(i64 %budget) {{
entry:
    %out = qalloc 8
    %fault = qalloc 5
    apply @f() -> %out, %fault budget %budget
    ret
}}
func @f() -> i8 {{
entry:
    %result = call @middle()
    ret %result
}}
func @middle() -> i8 {{
entry:
    %result = call @leaf(i8 7)
    ret %result
}}
func @leaf(i8 %value) -> i8 {{
entry:
    ret %value
}}
"#
        ))
        .expect("valid nested calls");
        let entry = module.function_named("main").expect("main function");
        let options = Options { machine_meaning: true, ..Options::default() };
        for budget in 0..=6 {
            // Main reserves 24 bytes. Each of f, middle and leaf reserves eight more.
            // The grandchild first attempts to enter at budget two.
            let expected = if memory == 40 && budget >= 2 {
                [0, 6]
            } else if budget < 5 {
                [0, 1]
            } else {
                [7, 0]
            };
            let mut direct = Executor::new(&module, entry, &[budget], options).expect("direct run");
            assert_eq!(direct.run(), Outcome::Returned(None));
            let state = direct.snapshot();
            assert_eq!(state.quantum.amplitudes[0].0, expected, "{memory} bytes, B={budget}");
            for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
                let mut emitted = Executor::new(&module, entry, &[budget], options).expect("gate run");
                let mut compile = |input: ApplyInput<'_>| Ok(compile_apply_with(input, mode)?.block);
                assert_eq!(emitted.run_emitted(&mut compile), Outcome::Returned(None));
                let actual = emitted.snapshot();
                assert_eq!(actual.quantum.amplitudes[0].0, expected, "{memory} bytes, B={budget}, {mode:?}");
                assert_eq!(actual, state);
            }
        }
    }
}

#[test]
fn indirect_dispatch_selects_a_signature_and_checks_only_that_frames_space() {
    for memory in [64, 72] {
        let source = format!(
            r#"
memory {memory}
func @wrong_signature() -> i1 {{
entry:
    ret 0
}}
func @small() -> i8 {{
entry:
    ret 9
}}
func @large() -> i8 {{
entry:
    %value = add i8 3, 4
    ret %value
}}
func @f(i2 %x) -> i8 {{
entry:
    %address = zext i2 %x to i64
    %result = call_indirect fn() -> i8 %address()
    ret %result
}}
"#
        );
        let module = control_example(&source, 2, "");
        // Five controller slots and three applied slots use 64 bytes.
        // The small target needs zero more bytes and the large one needs eight.
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            for budget in 0..=6 {
                compare_controls(&module, budget, mode, |address| match (budget, address) {
                    (0..=1, _) => (0, 1),
                    (_, 0..=1) => (0, 4),
                    (_, 3) if memory == 64 => (0, 6),
                    (4.., 2) => (9, 0),
                    (5.., 3) => (7, 0),
                    _ => (0, 1),
                });
            }
            let compiled = compile_apply_with(apply_input(&module, &[Argument::Register(0..2)], 2, 2), mode)
                .expect("emit the indirect attempt");
            assert_eq!(compiled.construction, Construction::StepMachine { ticks: 1 });
            let mut device = CountingDevice::default();
            let interface = 2 + 8 + 5;
            device.allocate(0..interface).expect("allocate interface");
            compiled.send(&mut device).expect("count the attempt");
            let counts = device.counts();
            // Two equality tests of a two-bit word need one Toffoli each.
            // Their XOR gives the unmatched guard. Uncomputation doubles the Toffolis.
            let targets = 2;
            assert_eq!(counts.toffoli, 2 * targets);
            assert_eq!(counts.peak_qubits, interface + targets as u64 + 1);
        }
    }
}

#[test]
fn indirect_address_aliases_exclude_an_incompatible_recursive_target() {
    let module = control_example(
        r#"
memory 512
func @first(i8 %arg) -> i8 {
entry:
    %answer = add i8 %arg, 1
    ret %answer
}
func @second(i8 %arg) -> i8 {
entry:
    %answer = xor i8 %arg, 6
    ret %answer
}
func @never(i8 %arg) -> i8 {
entry:
    %answer = call @never(%arg)
    ret %answer
}
func @f(i1 %x) -> i8 {
entry:
    %first = faddr @first
    %second = faddr @second
    %address = select i64 %x, %first, %second
    %arg = zext i1 %x to i8
    %result = call_indirect fn(i8) -> i8 %address(%arg)
    ret %result
}
"#,
        1,
        "",
    );
    // Addresses 1 and 2 use the same low two bits with opposite polarities.
    // Address 3 agrees with the constant bits and violates that relation.
    for budget in 0..=9 {
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            compare_controls(&module, budget, mode, |x| {
                if budget < 8 {
                    (0, 1)
                } else if x == 0 {
                    (6, 0)
                } else {
                    (2, 0)
                }
            });
        }
    }
}

#[test]
fn an_indirect_site_with_no_compatible_target_faults_at_its_attempt() {
    let module = control_example(
        r#"
memory 512
func @wrong_signature() -> i1 {
entry:
    ret 1
}
func @outside_address_range() -> i8 {
entry:
    ret 7
}
func @f(i1 %x) -> i8 {
entry:
    %address = zext i1 %x to i64
    %result = call_indirect fn() -> i8 %address()
    ret %result
}
"#,
        1,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in [1, 2, 3] {
            compare_controls(&module, budget, mode, |_| {
                let fault = if budget < 2 { Fault::Budget } else { Fault::BadIndirect };
                (0, fault.code())
            });
        }
    }
}

#[test]
fn a_guarded_indirect_call_with_one_candidate_shares_the_budget() {
    let module = control_example(
        r#"
memory 512
func @only_target() -> i8 {
entry:
    ret 19
}
func @f(i2 %x) -> i8 {
entry:
    %high = lshr i2 %x, 1
    %address = zext i2 %high to i64
    %odd = trunc i2 %x to i1
    br %odd, invoke, skip
invoke:
    %result = call_indirect fn() -> i8 %address()
    ret %result
skip:
    ret 31
}
"#,
        2,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in [2, 3, 4, 5, 6, 7, 8] {
            compare_controls(&module, budget, mode, |x| match x {
                0 | 2 if budget >= 5 => (31, 0),
                1 if budget >= 5 => (0, Fault::BadIndirect.code()),
                3 if budget >= 7 => (19, 0),
                _ => (0, Fault::Budget.code()),
            });
        }
    }
}

#[test]
fn computed_address_aliases_exclude_an_impossible_recursive_target() {
    let module = control_example(
        r#"
memory 512
func @one() -> i8 {
entry:
    ret 7
}
func @two() -> i8 {
entry:
    ret 9
}
func @never() -> i8 {
entry:
    %r = call @never()
    ret %r
}
func @f(i2 %x) -> i8 {
entry:
    %both = icmp eq i2 %x, 3
    %address = select i64 %both, 1, 2
    %result = call_indirect fn() -> i8 %address()
    ret %result
}
"#,
        2,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in 0..=6 {
            compare_controls(&module, budget, mode, |x| {
                if budget < 5 { (0, Fault::Budget.code()) } else { (if x == 3 { 7 } else { 9 }, 0) }
            });
        }
    }
}

#[test]
fn a_call_that_cannot_match_leaves_same_block_and_successor_calls_dead() {
    for continuation in ["", "br later\nlater:"] {
        let module = control_example(
            &format!(
                r#"
memory 512
func @f(i1 %x) -> i8 {{
entry:
    %address = zext i1 %x to i64
    call_indirect fn() %address()
    {continuation}
    %result = call @f(%x)
    ret %result
}}
"#
            ),
            1,
            "",
        );
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            for budget in 0..=3 {
                compare_controls(&module, budget, mode, |_| {
                    (0, if budget < 2 { Fault::Budget } else { Fault::BadIndirect }.code())
                });
            }
        }
    }
}

#[test]
fn a_callee_that_cannot_return_preserves_each_call_step() {
    for (call, extra, fault_at) in [
        ("call @make()", "", 2),
        ("%address = faddr @make\n    call_indirect fn() -> q1 %address()", "", 3),
        ("call @middle()", "func @middle() {\nentry:\n    call @make()\n    ret\n}", 3),
    ] {
        let module = control_example(
            &format!(
                r#"
memory 512
func @f(i1 %x) -> i8 {{
entry:
    {call}
    call @f(%x)
    ret 0
}}
func @make() -> q1 {{
entry:
    %register = qalloc 1
    ret %register
}}
{extra}
"#
            ),
            1,
            "",
        );
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            for budget in 0..=fault_at + 1 {
                compare_controls(&module, budget, mode, |_| {
                    (0, if budget < fault_at { Fault::Budget } else { Fault::QuantumInRegion }.code())
                });
            }
        }
    }
}

#[test]
fn a_live_predecessor_keeps_the_continuation_of_a_stopping_call() {
    let module = control_example(
        r#"
memory 512
func @f(i1 %x) -> i8 {
entry:
    br %x, stop, join
stop:
    %address = zext i1 %x to i64
    call_indirect fn() %address()
    br join
join:
    %result = call @relay()
    ret %result
}
func @relay() -> i8 {
entry:
    %result = call @leaf()
    ret %result
}
func @leaf() -> i8 {
entry:
    ret 29
}
"#,
        1,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in 0..=7 {
            compare_controls(&module, budget, mode, |x| match x {
                0 if budget >= 6 => (29, 0),
                1 if budget >= 3 => (0, Fault::BadIndirect.code()),
                _ => (0, Fault::Budget.code()),
            });
        }
    }
}

#[test]
fn an_indirect_call_with_a_returning_target_keeps_its_continuation() {
    let module = control_example(
        r#"
memory 512
func @stop() -> i8 {
entry:
    %register = qalloc 1
    ret 0
}
func @relay() -> i8 {
entry:
    %result = call @leaf()
    ret %result
}
func @f(i1 %x) -> i8 {
entry:
    %address = select i64 %x, 1, 2
    %first = call_indirect fn() -> i8 %address()
    %second = call @leaf()
    %result = add i8 %first, %second
    ret %result
}
func @leaf() -> i8 {
entry:
    ret 12
}
"#,
        1,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in 0..=10 {
            compare_controls(&module, budget, mode, |x| match x {
                0 if budget >= 9 => (24, 0),
                1 if budget >= 3 => (0, Fault::QuantumInRegion.code()),
                _ => (0, Fault::Budget.code()),
            });
        }
    }
}

#[test]
fn a_guarded_nonreturning_call_uses_the_planners_control_facts() {
    let module = control_example(
        r#"
memory 512
func @f(i2 %x) -> i8 {
entry:
    %high = lshr i2 %x, 1
    %go = trunc i2 %high to i1
    br %go, invoke, skip
invoke:
    call @stop(%x)
    %r = call @leaf()
    ret %r
skip:
    ret 17
}
func @stop(i2 %x) {
entry:
    %low = trunc i2 %x to i1
    %hi = lshr i2 %x, 1
    %high = trunc i2 %hi to i1
    br %low, arm(i1 1), faulted
arm(i1 %yes):
    br %high, decide, faulted
decide:
    br %yes, faulted, impossible
faulted:
    fault unreachable
impossible:
    ret
}
func @leaf() -> i8 {
entry:
    ret 41
}
"#,
        2,
        "",
    );
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in [8, 9, 12, 14] {
            compare_controls(&module, budget, mode, |x| match x {
                0 | 1 => (17, 0),
                2 if budget >= 9 => (0, Fault::Unreachable.code()),
                3 if budget >= 11 => (0, Fault::Unreachable.code()),
                _ => (0, Fault::Budget.code()),
            });
        }
    }
}

#[test]
fn two_literal_loop_addresses_can_require_an_unreachable_recursive_copy() {
    let module = control_example(
        r#"
memory 512
func @one() -> i8 {
entry:
    ret 7
}
func @two() -> i8 {
entry:
    ret 9
}
func @never() -> i8 {
entry:
    %r = call @never()
    ret %r
}
func @f(i1 %x) -> i8 {
entry:
    br loop(i64 1, i1 0)
loop(i64 %address, i1 %last):
    %r = call_indirect fn() -> i8 %address()
    br %last, done, loop(i64 2, i1 1)
done:
    ret %r
}
"#,
        1,
        "",
    );
    let entry = module.function_named("main").expect("control entry");
    let options = Options { machine_meaning: true, ..Options::default() };
    let budget = 8;
    let mut direct = Executor::new(&module, entry, &[budget], options).expect("direct run");
    assert_eq!(direct.run(), Outcome::Returned(None));
    for (basis, _) in direct.snapshot().quantum.amplitudes {
        assert_eq!(basis, [basis[0], basis[0] & 1, 4 ^ 9, 16]);
    }
    let recursive = module.function_named("never").expect("recursive function");
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        let mut emit = Executor::new(&module, entry, &[budget], options).expect("emitted run");
        let result = emit.run_emitted(&mut |input: ApplyInput<'_>| Ok(compile_apply_with(input, mode)?.block));
        assert!(
            matches!(
                result,
                Outcome::Stopped(RunError::Apply(ApplyError::Unsupported {
                    callee,
                    operation: "call",
                    route: "recursive call frames",
                    ..
                })) if callee == recursive
            ),
            "{mode:?}: {result:?}",
        );
    }
}

/// Copies of an indirect call's targets are charged against the cells the activation route can touch in the
/// apply's budget, and planning passing them takes that route instead of a refusal for size. At a budget of zero
/// that route touches nothing: 16,381 or 16,382 one-cell targets both give the budget fault with no copy.
#[test]
fn indirect_targets_beyond_the_activation_bound_take_that_route() {
    let mut source = String::from(
        r#"
memory 512
func @f(i64 %address) -> i8 {
entry:
    call_indirect fn() %address()
    ret 7
}
"#,
    );
    for target in 0..16_381 {
        writeln!(
            source,
            "func @target{target}() {{
entry:
    ret
}}"
        )
        .expect("write target");
    }
    for extra in [false, true] {
        if extra {
            source.push_str(
                "func @extra() {
entry:
    ret
}
",
            );
        }
        let module = load(&source).expect("valid indirect call with many targets");
        let input = apply_input(&module, &[Argument::Register(0..64)], 64, 0);
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            let compiled = compile_apply_with(input.clone(), mode).expect("a budget fault");
            assert_eq!(compiled.construction, Construction::Definite, "{mode:?}");
            let counts = compiled.reached.expect("the activation route");
            assert_eq!((counts.route_cells, counts.route_bound, counts.copies), (0, 0, 0), "{extra}, {mode:?}");
        }
    }
}

#[test]
fn an_indirect_target_reserves_space_below_the_current_stack_pointer() {
    let module = control_example(
        r#"
memory 120
func @small() -> i8 {
entry:
    ret 9
}
func @large() -> i8 {
entry:
    %value = add i8 3, 4
    ret %value
}
func @f(i2 %x) -> i8 {
entry:
    %high = lshr i2 %x, 1
    %lowered = trunc i2 %high to i1
    %size = select i64 %lowered, 16, 0
    %p = alloca %size
    %low = trunc i2 %x to i1
    %address = select i64 %low, 2, 1
    %result = call_indirect fn() -> i8 %address()
    ret %result
}
"#,
        2,
        "",
    );
    // The controller and applied frame leave 16 bytes. An allocation of
    // all 16 bytes still allows the zero-slot callee, while the larger
    // callee needs another eight bytes below the current pointer.
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in [6, 7, 8, 9, 10] {
            compare_controls(&module, budget, mode, |x| match x {
                0 | 2 if budget >= 9 => (9, 0),
                1 if budget >= 10 => (7, 0),
                3 if budget >= 7 => (0, Fault::StackOverflow.code()),
                _ => (0, Fault::Budget.code()),
            });
        }
    }
}

/// The doubling tree of 14 levels: each internal level calls the next twice.
fn doubling_tree(levels: usize) -> String {
    let mut tree = String::new();
    for level in 0..levels {
        writeln!(tree, "func @level{level}() {{\nentry:").expect("write string");
        if level + 1 != levels {
            let next = level + 1;
            writeln!(tree, "    call @level{next}()\n    call @level{next}()").expect("write string");
        }
        tree.push_str("    ret\n}\n");
    }
    tree
}

/// A recursion through a pointer keeps the planner, which refuses it before any gate at every budget. A direct
/// recursion has unboundedly many call paths, so it takes the activation route: at a budget of zero no call is
/// reached and the apply gives the budget fault of direct evaluation; at 40 the first step reaches the call and
/// it is refused, before any gate.
#[test]
fn call_refusals_precede_every_gate_of_the_apply() {
    for (body, operation, route, refused_at_zero) in [
        ("%r = call @f(%x)", "call", "recursive call frames", false),
        (
            "%addr = faddr @f\n    %r = call_indirect fn(i1) -> i8 %addr(%x)",
            "call_indirect",
            "recursive call frames",
            true,
        ),
        (
            "%addr = zext i1 %x to i64\n    %r = call_indirect fn(i1) -> i8 %addr(%x)",
            "call_indirect",
            "recursive call frames",
            true,
        ),
    ] {
        let source = format!("memory 4096\nfunc @f(i1 %x) -> i8 {{\nentry:\n    {body}\n    ret %r\n}}\n");
        let module = control_example(&source, 1, "");
        let entry = module.function_named("main").expect("main");
        for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
            for budget in [0, 40] {
                if budget == 0 && !refused_at_zero {
                    compare_controls(&module, budget, mode, |_| (0, Fault::Budget.code()));
                    continue;
                }
                let mut device = CountingDevice::default();
                let mut compile = |input: ApplyInput<'_>| Ok(compile_apply_with(input, mode)?.block);
                let run = Executor::run_on_with_apply(&module, entry, &[budget], None, &mut device, &mut compile)
                    .expect("call refusal is a run outcome");
                assert!(
                    matches!(run.outcome, Outcome::Stopped(RunError::Apply(ApplyError::Unsupported {
                        operation: actual_operation, route: actual_route, ..
                    })) if actual_operation == operation && actual_route == route),
                    "{body}, {mode:?}, B={budget}: {:?}",
                    run.outcome
                );
                let counts = device.counts();
                assert_eq!((counts.one_qubit, counts.two_qubit, counts.toffoli, counts.peak_qubits), (4, 1, 0, 15));
                assert_eq!(counts.zero_released_qubits, 0);
            }
        }
    }
}

/// The calls among the first `budget` steps of the applied function `@f` of the doubling tree: `call @level0`,
/// `add`, `ret`, where a level below the last is `call`, its child, `call`, its child, `ret`.
fn calls_within(levels: usize, budget: u64) -> u64 {
    fn level(at: usize, levels: usize, steps: &mut Vec<bool>) {
        if at + 1 != levels {
            for _ in 0..2 {
                steps.push(true);
                level(at + 1, levels, steps);
            }
        }
        steps.push(false);
    }
    let mut steps = vec![true];
    level(0, levels, &mut steps);
    steps.extend([false, false]);
    steps.iter().take(budget as usize).filter(|&&call| call).count() as u64
}

/// A tree whose copies the planner once refused for their size at every budget. Its 16,383 copies cost far more
/// cells than the activation route can touch in 40 steps (none at zero), so copies are now
/// made where execution reaches them: the budget fault equals direct evaluation, with one copy per call
/// executed (none at a budget of zero).
#[test]
fn a_call_tree_beyond_the_activation_bound_runs_where_execution_reaches() {
    let source = format!(
        "memory 4096\nfunc @f(i1 %x) -> i8 {{\nentry:\n    call @level0()\n    %r = add i8 1, 2\n    ret %r\n}}\n{}",
        doubling_tree(14)
    );
    let module = control_example(&source, 1, "");
    for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
        for budget in [0, 40] {
            compare_controls(&module, budget, mode, |_| (0, Fault::Budget.code()));
            let args = [Argument::Register(0..1)];
            let compiled = compile_apply_with(apply_input(&module, &args, 1, budget), mode).expect("a budget fault");
            let counts = compiled.reached.expect("the activation route");
            println!("depth-14 tree, {mode:?}, B={budget}: {counts}");
            assert_eq!(counts.copies as u64, calls_within(14, budget), "{mode:?}, B={budget}");
        }
    }
}
