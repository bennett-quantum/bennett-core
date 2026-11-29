//! Work counts for the speculative parts of the modular proof.

use std::cell::Cell;
use std::fmt::Write;

use bennett_ir::load;

use crate::{ApplyInput, ApplyMode, Argument, Construction, compile_apply_with};

#[derive(Clone, Copy, Default)]
struct Work {
    attempts: usize,
    slot_words: usize,
    replay_gates: usize,
    fact_visits: usize,
    exit_reads: usize,
}

thread_local! {
    static WORK: Cell<Work> = const { Cell::new(Work { attempts: 0, slot_words: 0, replay_gates: 0, fact_visits: 0, exit_reads: 0 }) };
}

pub(super) fn record_attempt() {
    let work = WORK.get();
    WORK.set(Work { attempts: work.attempts + 1, ..work });
}

pub(super) fn record_slot_words(words: usize) {
    let work = WORK.get();
    WORK.set(Work { slot_words: work.slot_words + words, ..work });
}

pub(super) fn record_replay_gates(gates: usize) {
    let work = WORK.get();
    WORK.set(Work { replay_gates: work.replay_gates + gates, ..work });
}

pub(in crate::apply) fn record_fact_visit() {
    let work = WORK.get();
    WORK.set(Work { fact_visits: work.fact_visits + 1, ..work });
}

pub(in crate::apply) fn record_exit_read() {
    let work = WORK.get();
    WORK.set(Work { exit_reads: work.exit_reads + 1, ..work });
}

fn proof_work(source: &str, budget: u64) -> Work {
    let module = load(source).expect("valid work-count program");
    WORK.set(Work::default());
    let compiled = compile_apply_with(
        ApplyInput {
            module: &module,
            callee: module.function_named("f").expect("applied function"),
            args: &[Argument::Register(0..3)],
            out: 3..11,
            fault: 11..16,
            budget,
            entry_fault: None,
            stack_available: 4096,
            memory: None,
            scratch_start: 16,
        },
        ApplyMode::Automatic,
    )
    .expect("compile work-count program");
    assert_eq!(compiled.construction, Construction::Definite);
    WORK.get()
}

#[test]
fn modular_proof_skips_exit_work_before_the_loop_can_run() {
    let mut source = r#"
memory 8192
func @kernel(i3 %input) -> i8 {
entry:
    %none = icmp eq i3 %input, 0
    br %none, done(i8 1), body(i8 1, i8 7, %input)
body(i8 %old, i8 %base, i3 %count):
    %product = mul i8 %old, %base
    %next = urem i8 %product, 15
    br latch(%next)
latch(i8 %result):
    %left = lshr i3 %count, 1
    %square = mul i8 %base, %base
    %factor = urem i8 %square, 15
    %finished = icmp eq i3 %left, 0
    br %finished, done(%result), body(%result, %factor, %left)
done(i8 %value):
    ret %value
}
func @f(i3 %x) -> i8 {
entry:
    %residue = call @kernel(%x)
    %v0 = zext i8 %residue to i32
"#
    .to_owned();
    for power in 0..48 {
        writeln!(&mut source, "    %v{} = mul i32 %v{power}, %v{power}", power + 1).expect("append a square");
    }
    source.push_str("    %out = trunc i32 %v48 to i8\n    ret %out\n}\n");
    // The call and the entry comparison fit. The jump and returns do not.
    let work = proof_work(&source, 2);
    assert_eq!(work.replay_gates, 0);
}

#[test]
fn modular_proof_does_not_copy_slots_for_an_ordinary_countdown() {
    let mut source = "memory 8192\nfunc @f(i3 %x) -> i8 {\nentry:\n".to_owned();
    for index in 0..16 {
        writeln!(&mut source, "    %p{index} = zext i3 %x to i64").expect("append a slot");
    }
    source.push_str(
        r#"
    br check(i8 64)
check(i8 %left):
    %done = icmp eq i8 %left, 0
    br %done, finish, tick
tick:
    %next = sub i8 %left, 1
    br check(%next)
finish:
    %out = trunc i64 %p0 to i8
    ret %out
}
"#,
    );
    assert_eq!(proof_work(&source, 300).slot_words, 0);
}

#[test]
fn known_high_bit_in_a_wide_modular_loop_leaves_no_comparison_gates() {
    let compiled = definite_wide_loop();
    assert_eq!(compiled.definite_steps, 1161);
    assert_eq!(compiled.block.ops().len(), 3);
    assert!(matches!(
        compiled.block.ops(),
        [bennett_exec::BlockOp::Allocate(empty), bennett_exec::BlockOp::Gate(gate), bennett_exec::BlockOp::ReleaseZero(end)]
        if empty.is_empty() && empty == end && gate.target == 128 && gate.controls.is_empty()
    ));
}

fn definite_wide_loop() -> crate::CompiledApply {
    let module = load(
        r#"
memory 8192
func @f(i64 %lower, i63 %upper) -> i8 {
entry:
    %low = zext i64 %lower to i128
    %high = zext i63 %upper to i128
    %offset = shl i128 %high, 64
    %wide = or i128 %low, %offset
    %count = or i128 %wide, 170141183460469231731687303715884105728
    br check(i8 1, i8 2, %count)
check(i8 %residue, i8 %base, i128 %exponent):
    %more = icmp ne i128 %exponent, 0
    br %more, update, exit(%residue)
update:
    %product = mul i8 %residue, %base
    %next = urem i8 %product, 3
    br latch(%next)
latch(i8 %joined):
    %half = lshr i128 %exponent, 1
    %square = mul i8 %base, %base
    %factor = urem i8 %square, 3
    br check(%joined, %factor, %half)
exit(i8 %answer):
    ret %answer
}
"#,
    )
    .expect("wide definite loop");
    compile_apply_with(
        ApplyInput {
            module: &module,
            callee: module.function_named("f").expect("loop"),
            args: &[Argument::Register(0..64), Argument::Register(64..127)],
            out: 127..135,
            fault: 135..140,
            budget: 1161,
            entry_fault: None,
            stack_available: 4096,
            memory: None,
            scratch_start: 140,
        },
        ApplyMode::Automatic,
    )
    .expect("emit the definite loop")
}

#[test]
fn modular_proof_records_the_definite_loop_entry_once() {
    WORK.set(Work::default());
    let compiled = definite_wide_loop();
    assert_eq!(compiled.construction, Construction::Definite);
    let work = WORK.get();
    assert_eq!(work.slot_words, 18);
    assert_eq!(work.attempts, 0);
    assert_eq!(work.replay_gates, 0);
}

fn block_proof_work(out_bits: usize, budget: u64) -> (bool, Work) {
    use crate::apply::{
        bits::{Bit, ZERO},
        calls::Program,
        definite::EntryBytes,
        memory::Memory,
        modular_values::Entry,
        modular_work,
    };
    use bennett_exec::ApplyMemory;

    let module = load(
        r#"
memory 8192
applied func @f(i64 %p) {
entry:
    %x = load i2 %p
    br loop(i8 1, i8 2, %x)
loop(i8 %r, i8 %a, i2 %e):
    %empty = icmp eq i2 %e, 0
    br %empty, exit(%r), test
test:
    %odd = trunc i2 %e to i1
    br %odd, product, next(%r)
product:
    %full = mul i8 %a, %r
    %updated = urem i8 %full, 5
    br next(%updated)
next(i8 %residue):
    %square = mul i8 %a, %a
    %a1 = urem i8 %square, 5
    %e1 = lshr i2 %e, 1
    br loop(%residue, %a1, %e1)
exit(i8 %residue_out):
    %out = add i64 %p, 1
    store i8 %residue_out, %out
    ret
}
"#,
    )
    .expect("valid work-count program");
    let held = Default::default();
    let image = [0; 8192];
    let end = out_bits as u64 + 2;
    let input = ApplyInput {
        module: &module,
        callee: module.function_named("f").expect("applied function"),
        args: &[Argument::Value(0)],
        out: 2..end,
        fault: end..end + 5,
        budget,
        entry_fault: None,
        stack_available: 4096,
        memory: Some(ApplyMemory::new(&image, &held)),
        scratch_start: end + 5,
    };
    let (mut program, slots) = Program::check(&input, &EntryBytes::default()).expect("copy plan");
    program.extract_at_return(vec![(1, out_bits)]);
    let mut memory = Memory::new(&input, true);
    let mut byte = [ZERO; 8];
    byte[..2].copy_from_slice(&[Bit::input(0), Bit::input(1)]);
    memory.seed(vec![(0, byte)], [0, 1]);
    let mut allowance = modular_work::Work::default();
    let entry = Entry::capture(&input, &program, &slots, &memory, &[0, 1], &mut allowance).expect("recurrence");
    WORK.set(Work::default());
    let accepted = entry.prove(&input, &program, &mut allowance).is_some();
    (accepted, WORK.get())
}

#[test]
fn modular_proof_charges_the_complete_extraction_at_each_return() {
    let (narrow_ok, narrow) = block_proof_work(8, 100);
    let (wide_ok, wide) = block_proof_work(129, 100);
    let (large_budget_ok, large_budget) = block_proof_work(129, u64::MAX);
    assert!(narrow_ok && wide_ok && large_budget_ok);
    assert_eq!(narrow.exit_reads, 4);
    assert_eq!(wide.exit_reads, 4 * 17);
    assert!(narrow.fact_visits > 0);
    assert_eq!(narrow.fact_visits, wide.fact_visits);
    assert_eq!(wide.fact_visits, large_budget.fact_visits);
    assert_eq!(wide.exit_reads, large_budget.exit_reads);
}

#[test]
fn modular_proof_checks_the_allowance_before_reading_a_large_exit() {
    let (accepted, work) = block_proof_work(1 << 27, u64::MAX);
    assert!(!accepted);
    assert_eq!(work.exit_reads, 0);
}

#[test]
fn modular_discovery_debits_argument_and_parameter_visits() {
    use crate::apply::{
        calls::Program, definite::EntryBytes, memory::Memory, modular_values::Entry, modular_work, symbolic::Point,
    };
    use bennett_ir::BlockId;

    let mut params = String::from("i2 %input");
    let mut args = vec![Argument::Register(0..2)];
    for index in 0..4096 {
        write!(params, ", i1 %unused{index}").expect("parameter");
        args.push(Argument::Value(0));
    }
    params.push_str(", i8 %modulus");
    args.push(Argument::Value(5));
    let source = format!(
        r#"memory 8192
func @unused({params}) -> i8 {{
entry:
    ret 0
}}
func @loop({params}) -> i8 {{
entry:
    %none = icmp eq i2 %input, 0
    br %none, done(i8 1), body(i8 1, i8 2, %input)
body(i8 %old, i8 %base, i2 %count):
    %product = mul i8 %old, %base
    %next = urem i8 %product, %modulus
    br latch(%next)
latch(i8 %residue):
    %left = lshr i2 %count, 1
    %square = mul i8 %base, %base
    %factor = urem i8 %square, %modulus
    %finished = icmp eq i2 %left, 0
    br %finished, done(%residue), body(%residue, %factor, %left)
done(i8 %result):
    ret %result
}}
"#,
    );
    let module = load(&source).expect("many scalar parameters");
    let input = ApplyInput {
        module: &module,
        callee: module.function_named("unused").expect("no recurrence"),
        args: &args,
        out: 2..10,
        fault: 10..15,
        budget: 100,
        entry_fault: None,
        stack_available: 4096,
        memory: None,
        scratch_start: 15,
    };
    let (program, slots) = Program::check(&input, &EntryBytes::default()).expect("copy plan");
    let memory = Memory::new(&input, true);
    let mut allowance = modular_work::Work::with_limit(128);
    assert!(Entry::capture(&input, &program, &slots, &memory, &[], &mut allowance).is_none());
    let arguments_charged = allowance.charge(1).is_none();

    let input = ApplyInput { callee: module.function_named("loop").expect("recurrence"), ..input };
    let (program, _) = Program::check(&input, &EntryBytes::default()).expect("copy plan");
    let entry = Point::entry(BlockId(0));
    let parameters_charged =
        super::Shape::recognize(&program, entry, &mut modular_work::Work::with_limit(128)).is_none();
    assert!(super::Shape::recognize(&program, entry, &mut modular_work::Work::default()).is_some());
    assert_eq!((arguments_charged, parameters_charged), (true, true), "argument and parameter discovery work");
}

/// `Plan::gate_bound` against the gates `Plan::emit` adds and the copy of the residue out. The count
/// formulas are exact when given each addend's set bits (found here from the factor and its inverse); the
/// bound counts every addend as all `n` bits and stays at or above the emitted gates. No budget is
/// involved: the plan is built directly.
#[test]
fn modular_gate_count_matches_the_emitted_plan() {
    use super::{Enable, Plan, copy_gates, multiplication_gates};
    use crate::apply::Copies;
    use crate::apply::bits::{Bit, Circuit, ONE};
    use crate::apply::modular::{self, Factor};

    let mut checked = 0;
    for (modulus, base, initial) in [(15u64, 7u128, 1u128), (21, 2, 1), (17, 3, 5), (8, 3, 1), (35, 4, 9)] {
        let n = modular::width(modulus);
        for enable in [Enable::Odd, Enable::Even, Enable::EveryPass] {
            for controls in 0..3u64 {
                let passes = 3u64;
                let exponent = (0..passes).map(Bit::input).collect::<Vec<_>>();
                let control_bits = (passes..passes + controls).map(Bit::input).collect::<Vec<_>>();
                let out = passes + controls..passes + controls + n as u64;
                let fault = out.end..out.end + 5;
                let mut values = Vec::new();
                let mut factor = base;
                for _ in 0..passes {
                    values.push(factor as u64);
                    factor = factor * factor % u128::from(modulus);
                }
                let factors = values.iter().map(|&value| Factor::prove(value.into(), modulus).expect("unit")).collect();
                let plan = Plan::new(initial, modulus, exponent, factors, enable);

                let mut circuit = Circuit::new(fault.end);
                let residue = plan.emit(&mut circuit);
                Copies { returned: vec![(ONE, residue)], faulted: Vec::new() }.write(
                    &mut circuit,
                    out,
                    fault.clone(),
                    &control_bits,
                );
                let emitted = circuit.forward_len();

                let mut scan = Circuit::new(fault.end);
                let enables = plan.enables(&mut scan);
                let mut expected =
                    scan.forward_len() + initial.count_ones() as usize + copy_gates(n, controls as usize);
                for (&enabled, &value) in enables.iter().zip(&values) {
                    if enabled.is_zero() || value == 1 {
                        continue;
                    }
                    let inverse = (1..modulus).find(|&x| u128::from(value) * u128::from(x) % u128::from(modulus) == 1);
                    let inverse = u128::from(inverse.expect("inverse"));
                    let digit = |factor: u128, bit: usize| (factor << bit) % u128::from(modulus);
                    let addends = (0..n)
                        .map(|bit| digit(value.into(), bit))
                        .chain((0..n).map(|bit| (u128::from(modulus) - digit(inverse, bit)) % u128::from(modulus)))
                        .map(|addend| addend.count_ones() as usize)
                        .collect::<Vec<_>>();
                    expected += multiplication_gates(n, modulus, &addends, enabled);
                }
                assert_eq!(emitted, expected, "N={modulus}, base {base}, controls {controls}");
                assert!(plan.gate_bound(controls as usize) >= emitted, "N={modulus}, base {base}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 5 * 3 * 3);
}
