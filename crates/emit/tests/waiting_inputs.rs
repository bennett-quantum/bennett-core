//! Inputs that part and meet again after different numbers of steps (`docs/design/emitter.md`, "Which point is
//! emitted next"). Each program runs by direct evaluation and through its circuits from the same superposition, at
//! every budget up to two more than the longest input needs, so each input stops by itself, in time and too late.

use bennett_emit::{ApplyInput, ApplyMode, Argument, Construction, compile_apply_with};
use bennett_exec::{BlockOp, Executor, Options, Outcome};
use bennett_ir::{Fault, ValidModule, load};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

/// The rounds of the step machine for `@f` applied to one register.
fn rounds(source: &str, width: u64, budget: u64) -> u64 {
    let module = module(source, &[width as u32]);
    let out = width..width + 8;
    let fault = out.end..out.end + 5;
    let input = ApplyInput {
        module: &module,
        callee: module.function_named("f").expect("f"),
        args: &[Argument::Register(0..width)],
        out,
        scratch_start: fault.end,
        fault,
        budget,
        entry_fault: None,
        stack_available: 0,
        memory: None,
    };
    let compiled = compile_apply_with(input, ApplyMode::StepMachine).expect("a circuit");
    let Construction::StepMachine { ticks } = compiled.construction else { panic!("{}", compiled.construction) };
    ticks
}

/// `source` with `@main`, which applies `@f` to one register for each of `widths`, all in superposition.
fn module(source: &str, widths: &[u32]) -> ValidModule {
    let mut registers = String::new();
    for (index, width) in widths.iter().enumerate() {
        registers += &format!("    %x{index} = qalloc {width}\n");
        registers.extend((0..*width).map(|bit| format!("    h %x{index}[{bit}]\n")));
    }
    let args: Vec<_> = (0..widths.len()).map(|index| format!("%x{index}")).collect();
    let args = args.join(", ");
    let text = format!(
        "memory 65536\n{source}\nfunc @main(i64 %budget) {{\nentry:\n{registers}    %out = qalloc 8\n    \
         %fault = qalloc 5\n    apply @f({args}) -> %out, %fault budget %budget\n    ret\n}}\n"
    );
    load(&text).unwrap_or_else(|error| panic!("{error}\n{text}"))
}

/// The registers of every input, the output and the fault code, and the Toffolis of the circuit in the given mode.
fn run(module: &ValidModule, budget: u64, mode: Option<ApplyMode>) -> (Vec<Vec<u64>>, usize) {
    let main = module.function_named("main").expect("main");
    let options = Options { machine_meaning: true, ..Options::default() };
    let mut executor = Executor::new(module, main, &[budget], options).expect("start");
    let mut toffolis = 0;
    let outcome = match mode {
        None => executor.run(),
        Some(mode) => executor.run_emitted(&mut |input: ApplyInput<'_>| {
            let compiled = compile_apply_with(input, mode)?;
            let controls = |op: &BlockOp| matches!(op, BlockOp::Gate(gate) if gate.controls.len() == 2);
            toffolis = compiled.block.ops().iter().filter(|op| controls(op)).count();
            Ok(compiled.block)
        }),
    };
    assert_eq!(outcome, Outcome::Returned(None), "{mode:?}, B = {budget}");
    let states = executor.snapshot().quantum.amplitudes.into_iter().map(|(basis, _)| basis.to_vec()).collect();
    (states, toffolis)
}

/// Checks every input at every budget: it stops at the budget or gives `expected`. Returns the Toffolis of
/// the step machine's circuit at the largest budget.
fn check(source: &str, widths: &[u32], expected: impl Fn(&[u64]) -> Result<u64, Fault>) -> usize {
    let module = module(source, widths);
    let mut late = Vec::new();
    // Two more budgets after the first at which every input is in time.
    for budget in 0.. {
        let (direct, _) = run(&module, budget, None);
        assert_eq!(direct.len(), 1 << widths.iter().sum::<u32>());
        let mut stopped = 0;
        for state in &direct {
            let (input, outcome) = state.split_at(widths.len());
            if outcome == [0, Fault::Budget.code()] {
                stopped += 1;
            } else {
                let (out, fault) = expected(input).map_or_else(|fault| (0, fault.code()), |out| (out, 0));
                assert_eq!(outcome, [out, fault], "{input:?}, B = {budget}");
            }
        }
        let mut last = 0;
        for mode in [ApplyMode::Automatic, ApplyMode::OnReach, ApplyMode::StepMachine] {
            let (emitted, toffolis) = run(&module, budget, Some(mode));
            assert_eq!(emitted, direct, "{mode:?}, B = {budget}");
            last = toffolis;
        }
        late.push(stopped);
        if late.ends_with(&[0, 0, 0]) {
            late.dedup();
            assert!(late.len() > 3, "inputs need different numbers of steps: {late:?}");
            return last;
        }
    }
    unreachable!("every input stops")
}

/// Each pass takes 5 steps for a 0 bit and 8 for a 1 bit, so four passes end after 5 different numbers of steps.
const PASSES: &str = "func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    br head(%x, i3 4, %w)
head(i4 %rest, i3 %left, i8 %sum):
    %odd = trunc i4 %rest to i1
    br %odd, long, short
long:
    %a = mul i8 %sum, 3
    %b = add i8 %a, 7
    %c = xor i8 %b, 9
    br next(%c)
short:
    br next(%sum)
next(i8 %new):
    %shifted = lshr i4 %rest, 1
    %fewer = sub i3 %left, 1
    %more = icmp ne i3 %fewer, 0
    br %more, head(%shifted, %fewer, %new), done
done:
    ret %new
}";

/// Inputs that wait share the code of each pass. On one clock it is emitted again for each number of steps, which takes
/// more Toffolis.
#[test]
fn routes_of_different_length_meet_in_every_pass() {
    let toffolis = check(PASSES, &[4], |x| {
        Ok((0..4).fold(x[0], |sum, bit| if x[0] >> bit & 1 == 1 { ((sum * 3 + 7) & 255) ^ 9 } else { sum }))
    });
    assert_eq!(toffolis, 120);
}

/// Inputs below 2 have three 0 bits, so their product and sum are wires. The Toffolis left are the tests of the two
/// branches, twice each for their inverse, and one for the copy of the result.
#[test]
fn a_bit_that_is_the_same_for_every_input_at_a_point_is_a_constant() {
    let source = "func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    %small = icmp ult i4 %x, 2
    br %small, square, other
square:
    %s = mul i8 %w, %w
    %t = add i8 %s, %w
    br last(%t)
last(i8 %u):
    ret %u
other:
    %odd = trunc i4 %x to i1
    br %odd, done(i8 1), even
even:
    br next
next:
    br done(i8 0)
done(i8 %r):
    ret %r
}";
    let toffolis = check(source, &[4], |x| Ok(if x[0] < 2 { x[0] * x[0] + x[0] } else { x[0] & 1 }));
    assert_eq!(toffolis, 4 + 2 + 1);
}

/// A division by zero, a refused effect and a return follow a meeting of inputs with different numbers of steps.
#[test]
fn a_fault_after_a_meeting_comes_in_time_or_not_at_all() {
    let source = "func @f(i3 %x) -> i8 {
entry:
    %w = zext i3 %x to i8
    %low = trunc i3 %x to i1
    br %low, long, meet(i8 1)
long:
    %a = add i8 %w, 1
    %b = mul i8 %a, %w
    %c = xor i8 %b, 1
    br meet(%c)
meet(i8 %v):
    %d = and i8 %w, 6
    %q = udiv i8 40, %d
    %last = icmp uge i8 %w, 6
    br %last, stop, go
stop:
    effect 65
    br go
go:
    %r = add i8 %q, %v
    ret %r
}";
    check(source, &[3], |x| {
        let x = x[0];
        let v = if x & 1 == 1 { ((x + 1) * x) ^ 1 } else { 1 };
        match x & 6 {
            0 => Err(Fault::DivideByZero),
            6 => Err(Fault::EffectInRegion),
            d => Ok(40 / d + v),
        }
    });
}

/// The inner loop ends after a number of passes that depends on one register, the outer on the other, and memory
/// carries the sum.
#[test]
fn inputs_wait_for_each_other_after_each_loop() {
    let source = "func @f(i2 %x, i2 %y) -> i8 {
entry:
    store i8 1, 512
    br outer(%x)
outer(i2 %i):
    %again = icmp ne i2 %i, 0
    br %again, inner(%y), done
inner(i2 %j):
    %more = icmp ne i2 %j, 0
    br %more, body, leave
body:
    %old = load i8 512
    %k = zext i2 %j to i8
    %new = mul i8 %old, 3
    %sum = add i8 %new, %k
    store i8 %sum, 512
    %fewer = sub i2 %j, 1
    br inner(%fewer)
leave:
    %next = sub i2 %i, 1
    br outer(%next)
done:
    %r = load i8 512
    ret %r
}";
    check(source, &[2, 2], |input| {
        let (x, y) = (input[0], input[1]);
        Ok((0..x).flat_map(|_| (1..=y).rev()).fold(1, |sum, j| (sum * 3 + j) & 255))
    });
}

/// Both routes call the same function from different sites, and one of them calls it twice. A callee's points come
/// before what follows its call.
#[test]
fn callers_wait_for_their_callees() {
    let source = "func @f(i3 %x) -> i8 {
entry:
    %w = zext i3 %x to i8
    %low = trunc i3 %x to i1
    br %low, twice, once
twice:
    %a = call @g(%w)
    %b = call @g(%a)
    br meet(%b)
once:
    %c = call @g(%w)
    br meet(%c)
meet(i8 %v):
    %r = call @g(%v)
    ret %r
}
func @g(i8 %v) -> i8 {
entry:
    %bit = trunc i8 %v to i1
    br %bit, odd, even
odd:
    %t = mul i8 %v, 3
    %u = add i8 %t, 1
    ret %u
even:
    %h = lshr i8 %v, 1
    ret %h
}";
    let g = |v: u64| if v & 1 == 1 { (3 * v + 1) & 255 } else { v >> 1 };
    check(source, &[3], |x| {
        let calls = if x[0] & 1 == 1 { 3 } else { 2 };
        Ok((0..calls).fold(x[0], |value, _| g(value)))
    });
}

/// With nine input qubits nothing is replayed: whether an input has steps left is computed where routes meet.
#[test]
fn the_budget_is_computed_where_no_input_can_be_replayed() {
    let source = "func @f(i9 %x) -> i8 {
entry:
    %half = trunc i9 %x to i8
    br head(%x, i2 2, %half)
head(i9 %rest, i2 %left, i8 %sum):
    %odd = trunc i9 %rest to i1
    br %odd, long, next(%sum)
long:
    %a = xor i8 %sum, 85
    %b = add i8 %a, 1
    br next(%b)
next(i8 %new):
    %shifted = lshr i9 %rest, 8
    %fewer = sub i2 %left, 1
    %more = icmp ne i2 %fewer, 0
    br %more, head(%shifted, %fewer, %new), done
done:
    ret %new
}";
    check(source, &[9], |x| {
        let x = x[0];
        let passes = [x & 1, x >> 8].into_iter();
        Ok(passes.fold(x & 255, |sum, odd| if odd == 1 { ((sum ^ 85) + 1) & 255 } else { sum }))
    });
}

/// Each input has one long run of the inner loop, in a pass of the outer loop that no other input shares. Waiting makes
/// every pass as long as its longest run. On one clock the long runs overlap, and that circuit is kept.
#[test]
fn long_runs_in_different_passes_stay_on_one_clock() {
    let source = "func @f(i2 %x) -> i8 {
entry:
    %w = zext i2 %x to i8
    %more_runs = zext i2 %x to i3
    %long = add i3 %more_runs, 3
    %start = add i8 %w, 1
    br outer(i2 0, %start)
outer(i2 %i, i8 %a):
    %mine = icmp eq i2 %i, %x
    %runs = select i3 %mine, %long, 1
    br inner(%runs, %a)
inner(i3 %left, i8 %b):
    %c = mul i8 %b, 3
    %d = add i8 %c, 7
    %fewer = sub i3 %left, 1
    %more = icmp ne i3 %fewer, 0
    br %more, inner(%fewer, %d), next
next:
    %j = add i2 %i, 1
    %last = icmp eq i2 %j, 0
    br %last, done, outer(%j, %d)
done:
    %r = add i8 %d, %w
    ret %r
}";
    let toffolis = check(source, &[2], |x| Ok(((0..6 + x[0]).fold(x[0] + 1, |a, _| (a * 3 + 7) & 255) + x[0]) & 255));
    assert_eq!(toffolis, 116);
}

/// Only the copy out is dearer on one clock, where inputs return at two different steps and each group needs its own.
#[test]
fn a_result_is_copied_once_where_all_inputs_return_together() {
    let source = "func @f(i3 %x) -> i8 {
entry:
    %w = zext i3 %x to i8
    %low = trunc i3 %x to i1
    br %low, long, short
long:
    %a = xor i8 %w, 1
    br longer
longer:
    br meet
short:
    br meet
meet:
    ret %w
}";
    let module = module(source, &[3]);
    let (states, toffolis) = run(&module, 20, Some(ApplyMode::StepMachine));
    assert!(states.iter().all(|state| state[1..] == [state[0], 0]), "{states:?}");
    assert_eq!(toffolis, 0);
}

/// Without a replay nothing shows that these loops end, and waiting inputs would go through them once for each
/// combination of passes: hundreds of thousands. The work limit lets the clock finish.
#[test]
fn waiting_stops_where_it_has_no_bound_on_nested_loops() {
    let source = "func @f(i12 %x) -> i8 {
entry:
    br one(%x)
one(i12 %a):
    %a1 = add i12 %a, 5
    %ah = lshr i12 %a1, 3
    %a2 = xor i12 %ah, %a1
    %go0 = trunc i12 %ah to i1
    br %go0, two(%a2), done
two(i12 %b):
    %b1 = add i12 %b, 9
    %bh = lshr i12 %b1, 3
    %b2 = xor i12 %bh, %b1
    %go1 = trunc i12 %bh to i1
    br %go1, three(%b2), one(%b2)
three(i12 %c):
    %c1 = add i12 %c, 3
    %ch = lshr i12 %c1, 3
    %c2 = xor i12 %ch, %c1
    %go2 = trunc i12 %ch to i1
    br %go2, four(%c2), two(%c2)
four(i12 %d):
    %d1 = add i12 %d, 7
    %dh = lshr i12 %d1, 3
    %d2 = xor i12 %dh, %d1
    %go3 = trunc i12 %dh to i1
    br %go3, four(%d2), three(%d2)
done:
    ret 1
}";
    let budget = 240;
    assert!(rounds(source, 12, budget) < budget, "one round for each step");
}

/// The number of passes is the input itself. The replay shows when the last input is through, so the circuit has no pass
/// after that, and an ample budget is not asked about.
#[test]
fn a_loop_ends_with_its_last_input() {
    let source = "func @f(i3 %x) -> i8 {
entry:
    br head(%x, i8 1)
head(i3 %left, i8 %sum):
    %more = icmp ne i3 %left, 0
    br %more, body, done
body:
    %next = mul i8 %sum, 3
    %fewer = sub i3 %left, 1
    br head(%fewer, %next)
done:
    ret %sum
}";
    // One step before the loop, seven passes of five and three to leave. The first two are the same for all inputs.
    assert_eq!(rounds(source, 3, 1_000_000_000_000), 1 + 7 * 5 + 3 - 2);
}

/// Who takes the long side of the first branch takes the short side of the second, so no input takes both. The replay
/// counts each input's steps, and a budget that is just enough for all of them costs no gate.
#[test]
fn a_budget_that_is_enough_for_every_input_costs_nothing() {
    let source = "func @f(i3 %x) -> i8 {
entry:
    %w = zext i3 %x to i8
    %high = icmp uge i3 %x, 5
    br %high, long, middle(i8 1)
long:
    %a = mul i8 %w, %w
    %b = add i8 %a, 3
    %c = xor i8 %b, %w
    br middle(%c)
middle(i8 %v):
    %more = add i8 %w, 3
    %again = icmp uge i8 %more, 8
    br %again, end(%v), other
other:
    %d = add i8 %w, 9
    %e = xor i8 %d, 5
    br end(%e)
end(i8 %r):
    %p = mul i8 %r, %r
    ret %p
}";
    let module = module(source, &[3]);
    let stopped = |budget| {
        let (states, _) = run(&module, budget, None);
        states.iter().filter(|state| state[2] == Fault::Budget.code()).count()
    };
    let enough = (1..).find(|&budget| stopped(budget) == 0).expect("every input stops");
    let toffolis = |budget| run(&module, budget, Some(ApplyMode::StepMachine)).1;
    assert_eq!(toffolis(enough), toffolis(1_000_000));
}

/// An interpreter of a program of five instructions and a stop. `SKIP` leaves out the next one if the value is even.
const INTERPRETER: &str = r#"data 512 = "\x01\x00\x02\x01\x00\x03"
func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    br fetch(i64 512, %w)
fetch(i64 %at, i8 %value):
    %op = load i8 %at
    switch i8 %op, 0: add, 1: skip, 2: halve, default: stop
add:
    %sum = add i8 %value, 3
    br next(%at, %sum)
halve:
    %half = lshr i8 %value, 1
    br next(%at, %half)
skip:
    %odd = trunc i8 %value to i1
    %even = xor i1 %odd, 1
SKIP
next(i64 %from, i8 %new):
    %then = add i64 %from, 1
    br fetch(%then, %new)
stop:
    ret %value
}"#;

/// The instruction pointer depends on qubits after each `skip`, whether the program computes it or branches, and the two
/// routes of a branch can differ in length. The inputs at one instruction share its code, so all forms cost the same.
#[test]
fn an_interpreter_runs_each_instruction_once() {
    let forms = [
        "    %by = zext i1 %even to i64\n    %to = add i64 %at, %by\n    br next(%to, %value)",
        "    br %even, over, next(%at, %value)\nover:\n    %to = add i64 %at, 1\n    br next(%to, %value)",
        "    br %even, over, wait\nwait:\n    %a = xor i8 %value, 1\n    %b = xor i8 %a, 1\n    br next(%at, %b)\n\
         over:\n    %to = add i64 %at, 1\n    br next(%to, %value)",
    ];
    for form in forms {
        let toffolis = check(&INTERPRETER.replace("SKIP", form), &[4], |x| {
            let add_if_odd = |value: u64| if value & 1 == 1 { value + 3 } else { value };
            Ok(add_if_odd(add_if_odd(x[0]) >> 1))
        });
        assert_eq!(toffolis, 10, "{form}");
    }
}

/// A switch on a value that is data from the start. To part the inputs by it would list them.
#[test]
fn inputs_are_not_parted_by_the_data_of_a_loop() {
    let source = "func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    br head(%w, i8 0)
head(i8 %rest, i8 %count):
    %low = and i8 %rest, 3
    switch i8 %low, 0: quarter, 2: half, default: less
quarter:
    %zero = icmp eq i8 %rest, 0
    br %zero, done, shift
shift:
    %q = lshr i8 %rest, 2
    br next(%q)
half:
    %h = lshr i8 %rest, 1
    br next(%h)
less:
    %l = sub i8 %rest, 1
    br next(%l)
next(i8 %new):
    %more = add i8 %count, 1
    br head(%new, %more)
done:
    ret %count
}";
    let toffolis = check(source, &[4], |x| {
        let (mut rest, mut count) = (x[0], 0);
        while rest != 0 {
            rest = match rest & 3 {
                0 => rest >> 2,
                2 => rest >> 1,
                _ => rest - 1,
            };
            count += 1;
        }
        Ok(count)
    });
    // The circuit in which inputs wait at joins, and nothing keeps them apart.
    assert_eq!(toffolis, 89);
}

/// Interpreters of random programs, with jumps back, a jump through a table and a stack in memory: twelve instructions
/// at most, the instruction pointer and the stack pointer both constants that come to depend on qubits. For more programs
/// set `INTERPRETERS` to their number.
#[test]
fn random_interpreters_agree_with_direct_evaluation() {
    let count = std::env::var("INTERPRETERS").map_or(4, |count| count.parse().expect("a number of programs"));
    for seed in 0..count {
        let mut random = ChaCha8Rng::seed_from_u64(seed);
        let code: String = (0..8)
            .map(|_| format!("\\x{:02x}\\x{:02x}", random.random_range(0..8), random.random_range(0..8)))
            .collect();
        let table: String = (0..4).map(|_| format!("\\x{:02x}", 2 * random.random_range(0..9))).collect();
        let source = format!(
            r#"data 512 = "{code}\xff\x00"
data 544 = "{table}"
data 560 = zero 16
func @f(i4 %x) -> i8 {{
entry:
    %w = zext i4 %x to i8
    br fetch(i64 0, %w, i64 562, i8 0)
fetch(i64 %at, i8 %value, i64 %top, i8 %done):
    %place = add i64 %at, 512
    %op = load i8 %place
    %second = add i64 %place, 1
    %k = load i8 %second
    %odd = trunc i8 %value to i1
    switch i8 %op, 0: add, 1: skip, 2: halve, 3: back, 4: push, 5: pop, 6: table, 7: branch, default: stop
add:
    %sum = add i8 %value, %k
    br next(%at, %sum, %top)
skip:
    %one = zext i1 %odd to i64
    %by = shl i64 %one, 1
    %to = add i64 %at, %by
    br next(%to, %value, %top)
halve:
    %half = lshr i8 %value, 1
    %mixed = xor i8 %half, %k
    br next(%at, %mixed, %top)
back:
    %mask = and i64 %at, 6
    %target = select i64 %odd, %mask, %at
    %less = lshr i8 %value, 1
    br next(%target, %less, %top)
push:
    store i8 %value, %top
    %up = add i64 %top, 1
    br next(%at, %k, %up)
pop:
    %is_empty = icmp eq i64 %top, 560
    br %is_empty, next(%at, %value, %top), take
take:
    %down = sub i64 %top, 1
    %old = load i8 %down
    %both = xor i8 %old, %value
    br next(%at, %both, %down)
table:
    %low = and i8 %value, 3
    %wide = zext i8 %low to i64
    %entry_at = or i64 %wide, 544
    %entry = load i8 %entry_at
    %go = zext i8 %entry to i64
    br next(%go, %value, %top)
branch:
    br %odd, over, next(%at, %value, %top)
over:
    %far = add i64 %at, 2
    %flipped = xor i8 %value, 1
    br next(%far, %flipped, %top)
next(i64 %from, i8 %new, i64 %new_top):
    %then = add i64 %from, 2
    %in_code = icmp ule i64 %then, 16
    %end = select i64 %in_code, %then, 16
    %count = add i8 %done, 1
    %more = icmp ult i8 %count, 12
    br %more, fetch(%end, %new, %new_top, %count), late(%new)
late(i8 %left):
    ret %left
stop:
    ret %value
}}"#
        );
        let module = module(&source, &[4]);
        // Twelve instructions of at most 18 steps, and budgets that stop some of them.
        for budget in (seed % 45..200).step_by(45).chain([230]) {
            let (direct, _) = run(&module, budget, None);
            for mode in [ApplyMode::Automatic, ApplyMode::StepMachine] {
                let (emitted, _) = run(&module, budget, Some(mode));
                assert_eq!(emitted, direct, "seed {seed}, {mode:?}, B = {budget}\n{source}");
            }
        }
    }
}
