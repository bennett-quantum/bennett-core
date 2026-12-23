//! Calls copied where execution reaches them (`docs/design/emitter.md`, "Two ways to copy calls"). Each program
//! runs by direct evaluation and through the circuit of each mode, from the same superposition, and the states
//! must be equal. `ApplyMode::OnReach` checks the circuit without a plan. The other modes check what they choose.

use std::fmt::Write;

use bennett_emit::{ApplyInput, ApplyMode, Argument, CompiledApply, Construction, compile_apply_with};
use bennett_exec::{BlockOp, Executor, Options, Outcome, RunError};
use bennett_ir::{Fault, ValidModule, load};

const MODES: [ApplyMode; 3] = [ApplyMode::Automatic, ApplyMode::StepMachine, ApplyMode::OnReach];

/// Toffolis and scratch.
fn cost(compiled: &CompiledApply) -> [usize; 2] {
    compiled.block.ops().iter().fold([0; 2], |[toffolis, scratch], op| match op {
        BlockOp::Gate(gate) => [toffolis + usize::from(gate.controls.len() == 2), scratch],
        BlockOp::Allocate(wires) => [toffolis, scratch + (wires.end - wires.start) as usize],
        BlockOp::Clear(_) | BlockOp::CorrectPhase { .. } | BlockOp::ReleaseZero(_) => [toffolis, scratch],
    })
}

/// `source` with `@main`, which applies `@f` to `width` qubits in superposition.
fn module(source: &str, width: u32) -> ValidModule {
    let hadamards: String = (0..width).map(|bit| format!("    h %x[{bit}]\n")).collect();
    let text = format!(
        "memory 65536\n{source}\nfunc @main(i64 %budget) {{\nentry:\n    %x = qalloc {width}\n{hadamards}    \
         %out = qalloc 8\n    %fault = qalloc 5\n    apply @f(%x) -> %out, %fault budget %budget\n    ret\n}}\n"
    );
    load(&text).unwrap_or_else(|error| panic!("{error}\n{text}"))
}

fn run(module: &ValidModule, budget: u64, mode: Option<ApplyMode>) -> (Outcome, Vec<Vec<u64>>, Vec<[usize; 2]>) {
    let main = module.function_named("main").expect("main");
    let options = Options { machine_meaning: true, ..Options::default() };
    let mut executor = Executor::new(module, main, &[budget], options).expect("start");
    let mut costs = Vec::new();
    let outcome = match mode {
        None => executor.run(),
        Some(mode) => executor.run_emitted(&mut |input: ApplyInput<'_>| {
            let compiled = compile_apply_with(input, mode)?;
            costs.push(cost(&compiled));
            Ok(compiled.block)
        }),
    };
    let states = executor.snapshot().quantum.amplitudes.into_iter().map(|(basis, _)| basis.to_vec()).collect();
    (outcome, states, costs)
}

/// Checks the result `expected(x)` of every input, or its fault, by direct evaluation and in every mode, and
/// returns the cost in each mode.
fn check(source: &str, width: u32, budget: u64, expected: impl Fn(u64) -> Result<u64, Fault>) -> Vec<[usize; 2]> {
    let module = module(source, width);
    let (outcome, direct, _) = run(&module, budget, None);
    assert_eq!(outcome, Outcome::Returned(None));
    assert_eq!(direct.len(), 1 << width);
    for state in &direct {
        let (out, fault) = expected(state[0]).map_or_else(|fault| (0, fault.code()), |out| (out, 0));
        assert_eq!(state[1..], [out, fault], "x = {}, B = {budget}", state[0]);
    }
    MODES
        .into_iter()
        .map(|mode| {
            let (outcome, states, costs) = run(&module, budget, Some(mode));
            assert_eq!(outcome, Outcome::Returned(None), "{mode:?}, B = {budget}");
            assert_eq!(states, direct, "{mode:?}, B = {budget}");
            costs[0]
        })
        .collect()
}

/// What control gates, saved decisions or an in-place loop make of each apply, if the planner finds one of them.
fn constructions(source: &str, width: u32, budget: u64) -> Vec<Construction> {
    let module = module(source, width);
    let mut constructions = Vec::new();
    let main = module.function_named("main").expect("main");
    let options = Options { machine_meaning: true, ..Options::default() };
    let outcome =
        Executor::new(&module, main, &[budget], options).expect("start").run_emitted(&mut |input: ApplyInput<'_>| {
            let compiled = compile_apply_with(input, ApplyMode::Structured)?;
            constructions.push(compiled.construction);
            Ok(compiled.block)
        });
    assert_eq!(outcome, Outcome::Returned(None));
    constructions
}

/// `@big` calls the next of 32 levels twice at each level, so it has more call paths than a planner can copy.
fn big() -> String {
    let mut text = String::from("func @big(i8 %a) -> i8 {\nentry:\n    %r = call @t0(%a)\n    ret %r\n}\n");
    for level in 0..32 {
        let next = level + 1;
        writeln!(
            text,
            "func @t{level}(i8 %a) -> i8 {{\nentry:\n    %x = call @t{next}(%a)\n    %y = call @t{next}(%x)\n    ret %y\n}}"
        )
        .expect("write");
    }
    text + "func @t32(i8 %a) -> i8 {\nentry:\n    %w = add i8 %a, 1\n    ret %w\n}\n"
}

/// `@f` for a 2-qubit input: `body` runs as `start` after a branch to `@big` that no input takes, which the
/// constant analysis cannot see.
fn beside_big(body: &str, helpers: &str) -> String {
    format!(
        "func @f(i2 %x) -> i8 {{
entry:
    %w = zext i2 %x to i8
    %low = trunc i2 %x to i1
    %square = mul i8 %w, %w
    %never = icmp eq i8 %square, 2
    br %never, cold, start
cold:
    %cold = call @big(%w)
    ret %cold
start:
{body}
}}
{helpers}{}",
        big()
    )
}

/// The planner must not lose the target of a pointer because its function was asked for another one before.
#[test]
fn a_helper_asked_for_two_pointers_keeps_both() {
    let source = "func @f(i2 %x) -> i8 {
entry:
    %p = call @pick(i1 0)
    %q = call @pick(i1 1)
    %unused = call_indirect fn(i2) -> i8 %p(%x)
    %r = call_indirect fn(i2) -> i8 %q(%x)
    ret %r
}
func @pick(i1 %second) -> i64 {
entry:
    %a = faddr @three
    %b = faddr @seven
    %p = select i64 %second, %b, %a
    ret %p
}
func @three(i2 %x) -> i8 {
entry:
    ret 3
}
func @seven(i2 %x) -> i8 {
entry:
    ret 7
}";
    let steps = 15;
    for budget in [0, steps - 1, steps] {
        check(source, 2, budget, |_| if budget == steps { Ok(7) } else { Err(Fault::Budget) });
    }
}

#[test]
fn a_call_tree_too_large_to_plan_runs_where_no_input_enters_it() {
    for budget in [0, 4, 5, 6, 7, 100] {
        check(&beside_big("    %r = add i8 %w, 5\n    ret %r", ""), 2, budget, |x| match budget {
            7.. => Ok(x + 5),
            _ => Err(Fault::Budget),
        });
    }
}

#[test]
fn a_call_tree_too_large_to_plan_can_be_entered() {
    for budget in [0, 1, 40] {
        let source = format!("func @f(i2 %x) -> i8 {{\nentry:\n    %r = call @big(i8 0)\n    ret %r\n}}\n{}", big());
        check(&source, 2, budget, |_| Err(Fault::Budget));
    }
}

/// The second entry of a copy finds the slots of the first set back to 0, and two inputs are in it at
/// different ticks.
#[test]
fn a_copy_can_be_entered_again() {
    let body = "    br %low, delay, loop(i2 0, i8 0)
delay:
    br loop(i2 0, i8 0)
loop(i2 %pass, i8 %sum):
    %got = call @g(%pass, %w)
    %total = add i8 %sum, %got
    %next = add i2 %pass, 1
    %more = icmp ult i2 %next, 3
    br %more, loop(%next, %total), done
done:
    ret %total";
    let helper = "func @g(i2 %pass, i8 %w) -> i8 {
entry:
    %first = icmp eq i2 %pass, 0
    br %first, write, done(i8 1)
write:
    %t = add i8 %w, 9
    br done(%t)
done(i8 %v):
    ret %v
}
";
    check(&beside_big(body, helper), 2, 100, |x| Ok(x + 11));
}

/// One indirect site reached by different inputs with different targets, in the same tick or in different ones,
/// with an address of no function, and with one that names a function of another type.
#[test]
fn an_indirect_site_finds_its_targets_at_each_visit() {
    let helpers = "func @a(i8 %v) -> i8 {\nentry:\n    %w = add i8 %v, 40\n    ret %w\n}
func @b(i8 %v) -> i8 {\nentry:\n    %w = add i8 %v, 80\n    ret %w\n}
func @other(i64 %v) -> i8 {\nentry:\n    ret 1\n}\n";
    for (late, bad) in [("late", None), ("call(%fb)", None), ("late", Some("%fo")), ("late", Some("i64 999"))] {
        let second = bad.unwrap_or("%fb");
        let body = format!(
            "    %fa = faddr @a
    %fb = faddr @b
    %fo = faddr @other
    br %low, {late}, call(%fa)
late:
    br call({second})
call(i64 %target):
    %got = call_indirect fn(i8) -> i8 %target(%w)
    ret %got"
        );
        check(&beside_big(&body, helpers), 2, 100, |x| match (x & 1, bad) {
            (0, _) => Ok(x + 40),
            (_, None) => Ok(x + 80),
            (_, Some(_)) => Err(Fault::BadIndirect),
        });
    }
}

/// Only the edges some input takes are followed, so a switch over many cases costs what one over those costs.
#[test]
fn a_switch_costs_only_the_cases_taken() {
    let switch = |cases: std::ops::Range<u32>, default: &str| {
        let list: Vec<_> = cases.clone().map(|case| format!("{case}: c{case}")).collect();
        let mut body = format!("    %s = mul i8 %w, 3\n    switch i8 %s, {}, default: {default}", list.join(", "));
        for case in cases {
            write!(body, "\nc{case}:\n    %r{case} = add i8 %w, {case}\n    ret %r{case}").expect("write");
        }
        body + "\nrest:\n    ret 77"
    };
    let full = check(&beside_big(&switch(0..10, "rest"), ""), 2, 100, |x| Ok(4 * x));
    let wide = check(&beside_big(&switch(0..100, "rest"), ""), 2, 100, |x| Ok(4 * x));
    assert_eq!(full[2], wide[2]);
    check(&beside_big(&switch(0..4, "rest"), ""), 2, 100, |x| Ok(if x < 2 { 4 * x } else { 77 }));
    check(&beside_big(&switch(1..2, "rest"), ""), 2, 100, |_| Ok(77));
}

#[test]
fn a_copy_keeps_its_own_stack() {
    let helpers = "func @alloc(i8 %v) -> i8 {
entry:
    %p = alloca 8
    store i8 %v, %p
    %other = call @fixed(i8 9)
    %back = load i8 %p
    %w = add i8 %back, 3
    ret %w
}
func @fixed(i8 %v) -> i8 {
entry:
    %p = alloca 16
    store i8 %v, %p
    ret %v
}
";
    let body = "    %r = call @alloc(%w)\n    ret %r";
    check(&beside_big(body, helpers), 2, 100, |x| Ok(x + 3));
    // An address that differs between inputs is known only inside declared data.
    let varying = helpers.replace("alloca 8", "alloca %size").replace(
        "    %p = alloca %size",
        "    %n = zext i8 %v to i64\n    %size = mul i64 %n, 8\n    %p = alloca %size",
    );
    for mode in MODES {
        let (outcome, _, _) = run(&module(&beside_big(body, &varying), 2), 100, Some(mode));
        assert!(format!("{outcome:?}").contains("a proved address bound"), "{mode:?}: {outcome:?}");
    }
    let deep = "func @alloc(i8 %v) -> i8 {
entry:
    %large = icmp eq i8 %v, 3
    %size = select i64 %large, 60000, 8
    %p = alloca %size
    %w = call @fixed(%v)
    ret %w
}
func @fixed(i8 %v) -> i8 {
entry:
    %p = alloca 8192
    store i8 %v, %p
    ret %v
}
";
    check(&beside_big("    %r = call @alloc(%w)\n    ret %r", deep), 2, 100, |x| {
        if x == 3 { Err(Fault::StackOverflow) } else { Ok(x) }
    });
}

/// A store may reach any declared byte, so an earlier one is not taken to be the only one.
#[test]
fn stores_under_a_choice_keep_the_other_inputs_bytes() {
    let body = "    %i = zext i2 %x to i64
    br %low, one, zero
one:
    store i8 5, 600
    br done
zero:
    %a = add i64 %i, 600
    store i8 9, %a
    br done
done:
    %p = load i8 600
    %q = load i8 602
    %s = add i8 %p, %q
    ret %s";
    let source = format!("data 600 = i8 1, i8 2, i8 3, i8 4\n{}", beside_big(body, ""));
    check(&source, 2, 100, |x| Ok([12, 8, 10, 8][x as usize]));
}

/// Faults of an instruction, of a called function and of the budget, some inputs each.
#[test]
fn faults_after_copies_on_reach_name_their_inputs() {
    let body = "    %r = call @divide(%w)
    ret %r";
    let helpers = "func @divide(i8 %v) -> i8 {
entry:
    %q = udiv i8 12, %v
    %three = icmp eq i8 %v, 3
    br %three, stop, done
stop:
    fault unreachable
done:
    ret %q
}
";
    let steps = 11;
    for budget in [steps - 1, steps] {
        check(&beside_big(body, helpers), 2, budget, |x| match x {
            0 => Err(Fault::DivideByZero),
            3 => Err(Fault::Unreachable),
            _ if budget < steps => Err(Fault::Budget),
            _ => Ok(12 / x),
        });
    }
}

/// Three functions that call each other: refused if an input recurses, compiled if none does.
#[test]
fn a_cycle_of_calls_is_refused_only_when_reached() {
    let source = |last: u32| {
        let mut text = format!(
            "func @f(i2 %x) -> i8 {{\nentry:\n    %w = zext i2 %x to i8\n    %r = call @a(%w, i8 {last})\n    ret %r\n}}\n"
        );
        for (name, next) in [("a", "b"), ("b", "c"), ("c", "a")] {
            write!(
                text,
                "func @{name}(i8 %v, i8 %left) -> i8 {{
entry:
    %n = add i8 %v, 1
    %square = mul i8 %v, %v
    %odd = icmp eq i8 %square, 2
    %end = icmp eq i8 %left, 0
    %stop = or i1 %odd, %end
    br %stop, done, again
again:
    %less = sub i8 %left, 1
    %y = call @{next}(%n, %less)
    ret %y
done:
    ret %n
}}
"
            )
            .expect("write");
        }
        text
    };
    check(&source(2), 2, 100, |x| Ok(x + 3));
    for mode in MODES {
        let (outcome, _, _) = run(&module(&source(3), 2), 100, Some(mode));
        let Outcome::Stopped(RunError::Apply(error)) = outcome else { panic!("{mode:?}: {outcome:?}") };
        assert!(format!("{error:?}").contains("recursive call frames"), "{mode:?}: {error:?}");
    }
}

/// An instruction the emitter does not have is refused where it is reached, and only there.
#[test]
fn an_unsupported_instruction_is_refused_only_when_reached() {
    let helper = "func @where() -> i64 {\nentry:\n    %a = retaddr 0\n    ret %a\n}\n";
    let body = |never: u32| {
        beside_big(
            &format!(
                "    %twice = mul i8 %w, 2
    %use = icmp eq i8 %twice, {never}
    br %use, reached, done
reached:
    %a = call @where()
    ret 1
done:
    ret %twice"
            ),
            helper,
        )
    };
    check(&body(3), 2, 100, |x| Ok(2 * x));
    for mode in MODES {
        let (outcome, _, _) = run(&module(&body(4), 2), 100, Some(mode));
        assert!(format!("{outcome:?}").contains("retaddr"), "{mode:?}: {outcome:?}");
    }
}

/// With nine input qubits nothing is replayed, and every edge the known bits allow is followed.
#[test]
fn wide_inputs_follow_every_possible_edge() {
    let source = format!(
        "func @f(i9 %x) -> i8 {{
entry:
    %low = trunc i9 %x to i2
    %half = trunc i9 %x to i8
    switch i2 %low, 0: zero, 1: one, default: rest
zero:
    %r = call @twice(%half)
    ret %r
one:
    %fa = faddr @twice
    %fb = faddr @plus
    %high = lshr i9 %x, 8
    %bit = trunc i9 %high to i1
    %p = select i64 %bit, %fa, %fb
    %s = call_indirect fn(i8) -> i8 %p(%half)
    ret %s
rest:
    ret 5
}}
func @twice(i8 %v) -> i8 {{\nentry:\n    %w = add i8 %v, %v\n    ret %w\n}}
func @plus(i8 %v) -> i8 {{\nentry:\n    %w = add i8 %v, 1\n    ret %w\n}}\n{}",
        big()
    );
    check(&source, 9, 20, |x| match x & 3 {
        0 => Ok((x * 2) & 255),
        1 if x >> 8 == 1 => Ok((x * 2) & 255),
        1 => Ok((x & 255) + 1),
        _ => Ok(5),
    });
}

/// Copying on reach finishes long before the plan of a function whose code is mostly bypassed. Its circuit is the
/// step machine's, so the plan of the entered calls must still find the saved decisions.
#[test]
fn the_plan_of_the_entered_calls_keeps_the_cheaper_construction() {
    let source = "func @f(i4 %x) -> i8 {
entry:
    %start = call @widen(%x)
    br loop(%start, i8 0)
loop(i8 %n, i8 %count):
    %done = icmp ule i8 %n, 2
    br %done, out, body
body:
    %less = sub i8 %n, 3
    %next = add i8 %count, 1
    br loop(%less, %next)
out:
    ret %count
}
func @widen(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    ret %w
}";
    let small = check(source, 4, 40, |x| Ok(x / 3));
    let source = source.replace("    %start = call", "    %bypass = call @constant()\n    br %bypass, cold, go\ncold:\n    %big = call @big(i8 1)\n    ret %big\ngo:\n    %start = call");
    let source = format!(
        "data 600 = i8 0\n{source}\nfunc @constant() -> i1 {{\nentry:\n    %b = load i8 600\n    %t = trunc i8 %b to i1\n    ret %t\n}}\n{}",
        big()
    );
    let large = check(&source, 4, 45, |x| Ok(x / 3));
    assert_eq!(small[0], large[0]);
    let constructions = constructions(&source, 4, 45);
    assert!(matches!(constructions[..], [Construction::SavedDecisions { .. }]), "{constructions:?}");
}

/// An apply without memory is replayed too, and its budget of 0 enters nothing.
#[test]
fn an_apply_without_memory_is_compiled() {
    let module = module(&beside_big("    ret %w", ""), 2);
    for (budget, faults) in [(0, true), (20, false)] {
        for mode in MODES {
            let input = ApplyInput {
                module: &module,
                callee: module.function_named("f").expect("f"),
                args: &[Argument::Register(0..2)],
                out: 2..10,
                fault: 10..15,
                budget,
                entry_fault: None,
                stack_available: 3000,
                memory: None,
                scratch_start: 15,
            };
            let compiled = compile_apply_with(input, mode).expect("compiles");
            assert_eq!(compiled.construction == Construction::Definite, faults, "{mode:?}, B = {budget}");
        }
    }
}

/// An input that enters `@wrapper` has its address, so it is known there that `%x` is below 2 and that `%same` is 0.
#[test]
fn the_address_of_an_entered_call_is_known_in_it() {
    let source = "func @f(i2 %x) -> i8 {
entry:
    %w = zext i2 %x to i8
    %wrapper = faddr @wrapper
    %low = icmp ult i8 %w, 2
    %address = select i64 %low, %wrapper, 0
    %r = call_indirect fn(i8, i8) -> i8 %address(i8 255, i8 2)
    %same = icmp eq i8 %w, %r
    ret 0
}
func @wrapper(i8 %a, i8 %b) -> i8 {
entry:
    %r = call @first(i8 3, i8 0)
    %unused = lshr i8 1, %b
    ret %r
}
func @first(i8 %a, i8 %b) -> i8 {
entry:
    ret %a
}";
    let costs = check(source, 2, 40, |x| if x < 2 { Ok(0) } else { Err(Fault::BadIndirect) });
    assert_eq!(costs, [[0, 0]; 3]);
}

/// The budget ends before the third call in `@walk`, so the plan of the entered calls proves that `@walk` never
/// returns and takes the result of the indirect call to be `@double`'s. It then reads the argument's wires where the
/// slot still holds literals. That cost 16 Toffolis when all inputs shared one word for a slot.
#[test]
fn facts_about_entered_calls_alone_cost_nothing() {
    let source = "func @f(i2 %x) -> i8 {
entry:
    %wide = zext i2 %x to i8
    %w = select i8 0, 0, %wide
    %double = faddr @double
    %walk = faddr @walk
    %low = icmp ult i8 %w, 2
    %address = select i64 %low, %double, %walk
    %r = call_indirect fn(i8, i8) -> i8 %address(%wide, i8 8)
    %small = icmp ult i8 %r, 5
    br %small, yes, no
yes:
    br join(i8 0)
no:
    br join(i8 0)
join(i8 %j):
    ret 0
}
func @double(i8 %a, i8 %b) -> i8 {
entry:
    %r = add i8 %a, %a
    ret %r
}
func @walk(i8 %a, i8 %b) -> i8 {
entry:
    %unused = faddr @pass
    %pass = faddr @pass
    %address = select i64 0, 0, %pass
    %first = call_indirect fn(i8, i8) -> i8 %address(i8 0, i8 0)
    %second = call @pass(%a, %b)
    %third = call @pass(i8 1, i8 0)
    ret 0
}
func @pass(i8 %a, i8 %b) -> i8 {
entry:
    %p = icmp ne i8 %a, %b
    %q = add i64 0, 600
    %r = load i8 0
    %s = add i8 0, 0
    %t = and i8 0, 0
    br loop(i8 0, i8 0)
loop(i8 %i, i8 %j):
    %done = icmp uge i8 %i, 1
    br %done, end, body
body:
    %u = shl i8 0, 0
    %v = add i8 0, 1
    br loop(i8 1, i8 0)
end:
    ret 0
}";
    let costs = check(source, 2, 40, |x| if x < 2 { Ok(0) } else { Err(Fault::Budget) });
    assert_eq!(costs, [[0, 0]; 3]);
}

/// Copying on reach asks the replay which addresses the inputs hold. One value makes a plain call, although the
/// address's bits vary for all it can prove from them.
#[test]
fn an_address_with_one_value_is_called_without_a_dispatch() {
    let program = |address: &str| {
        format!(
            "func @f(i2 %x) -> i8 {{
entry:
    %w = zext i2 %x to i64
    %square = mul i64 %w, %w
    %bit = and i64 %square, 2
    %a = faddr @one
    %same = add i64 %a, %bit
    %r = call_indirect fn(i2) -> i8 {address}(%x)
    ret %r
}}
func @one(i2 %x) -> i8 {{
entry:
    %w = zext i2 %x to i8
    ret %w
}}"
        )
    };
    let [direct, computed] = ["%a", "%same"].map(|address| check(&program(address), 2, 20, Ok));
    assert_eq!(direct[2], computed[2]);
}

/// Nine input qubits are too many to replay. Every route brings the same literal to the branch, so none reaches the
/// recursive call.
#[test]
fn a_wide_apply_does_not_reach_a_call_behind_a_literal() {
    let source = "func @f(i9 %x) -> i8 {
entry:
    %small = icmp ult i9 %x, 100
    br %small, early, rest
early:
    br check(i1 1)
rest:
    %odd = trunc i9 %x to i1
    br %odd, late, last
late:
    br check(i1 1)
last:
    %pause = add i8 1, 1
    br check(i1 1)
check(i1 %fine):
    br %fine, go, stop
stop:
    %r = call @again(i8 1)
    ret %r
go:
    %s = call @twice(i8 3)
    ret %s
}
func @twice(i8 %a) -> i8 {
entry:
    %b = call @once(%a)
    %c = call @once(%b)
    ret %c
}
func @once(i8 %a) -> i8 {
entry:
    %b = add i8 %a, %a
    ret %b
}
func @again(i8 %a) -> i8 {
entry:
    %r = call @again(%a)
    ret %r
}";
    let module = module(source, 9);
    let (outcome, direct, _) = run(&module, 40, None);
    assert_eq!(outcome, Outcome::Returned(None));
    assert!(direct.iter().all(|state| state[1..] == [12, 0]));
    for mode in MODES {
        let (outcome, states, _) = run(&module, 40, Some(mode));
        assert_eq!((outcome, states), (Outcome::Returned(None), direct.clone()), "{mode:?}");
    }
}

/// Control gates lower both sides of a branch, so they need a copy of the second call of `@leaf`, which no input
/// enters within the budget. The planner adds it.
#[test]
fn control_gates_ask_for_a_call_no_input_enters() {
    let source = "func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    %a = call @choose(i8 0, %w)
    %other = icmp ne i8 %w, 3
    br %other, yes, no
yes:
    br join(i8 0)
no:
    %b = call @choose(i8 3, i8 0)
    br join(i8 0)
join(i8 %j):
    ret 0
}
func @choose(i8 %a, i8 %b) -> i8 {
entry:
    %first = call @leaf(i8 1, i8 0)
    %other = icmp ne i8 %b, 3
    br %other, yes, no
yes:
    %p = and i8 0, 0
    br join(i8 0)
no:
    %q = icmp ult i8 0, 1
    %r = select i8 1, %b, 0
    %second = call @leaf(i8 255, %r)
    br join(i8 0)
join(i8 %j):
    ret 0
}
func @leaf(i8 %a, i8 %b) -> i8 {
entry:
    %p = and i8 %b, 1
    %q = zext i8 0 to i64
    %r = add i64 0, 600
    store i8 0, 0
    %s = load i8 0
    ret 0
}";
    let costs = check(source, 4, 17, |_| Err(Fault::Budget));
    assert_eq!(costs, [[6, 6]; 3]);
    let constructions = constructions(source, 4, 17);
    assert!(matches!(constructions[..], [Construction::Controlled { .. }]), "{constructions:?}");
}

/// The divisors are literals at the points where they are read, however many ticks lead there.
#[test]
fn divisions_by_literals_take_no_toffolis() {
    let source = "func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    %high = udiv i8 %w, 8
    %r = call @twice(%high, i8 2)
    ret 0
}
func @twice(i8 %a, i8 %b) -> i8 {
entry:
    %first = call @rest(%a, i8 0)
    %second = call @rest(%b, i8 1)
    ret 0
}
func @rest(i8 %a, i8 %b) -> i8 {
entry:
    %r = urem i8 1, %a
    %p = and i8 0, 3
    %q = zext i8 0 to i64
    %s = add i64 0, 600
    %t = load i8 0
    ret 0
}";
    let costs = check(source, 4, 40, |x| if x < 8 { Err(Fault::DivideByZero) } else { Ok(0) });
    assert_eq!(costs.iter().map(|cost| cost[0]).collect::<Vec<_>>(), [0; 3]);
}

/// Copying on reach drops the call no input enters and beats the plan.
#[test]
fn a_dearer_plan_loses() {
    let source = "func @f(i2 %x) -> i8 {
entry:
    %w = zext i2 %x to i8
    %shifted = lshr i8 %w, %w
    %some = icmp ugt i8 %shifted, 0
    br %some, yes, no
yes:
    %r = call @leaf(i8 0, i8 0)
    br join(i8 0)
no:
    br join(%w)
join(i8 %j):
    ret 0
}
func @leaf(i8 %a, i8 %b) -> i8 {
entry:
    br loop(i8 0, i8 0)
loop(i8 %i, i8 %s):
    ret 0
}";
    let costs = check(source, 2, 40, |_| Ok(0));
    assert_eq!(costs[0], costs[2]);
}

/// One case, or the default, taken by every input is a jump, although the selector's bits vary for all that the
/// gates show.
#[test]
fn a_switch_with_one_edge_taken_is_a_jump() {
    let program = |selector: &str| {
        format!(
            "func @f(i2 %x) -> i8 {{
entry:
    %w = zext i2 %x to i8
    %start = call @same(%w)
    %square = mul i8 %w, %w
    %half = lshr i8 %square, 1
    %both = and i8 %square, %half
    %zero = and i8 %both, 4
    %one = or i8 %zero, 1
    switch {selector}, 0: a, 4: b, 5: b, default: other
a:
    %r = add i8 %w, 5
    ret %r
b:
    ret 6
other:
    %s = add i8 %w, 7
    ret %s
}}
func @same(i8 %a) -> i8 {{
entry:
    ret %a
}}"
        )
    };
    for (computed, literal, result) in [("i8 %zero", "i8 0", 5), ("i8 %one", "i8 1", 7)] {
        let [computed, literal] =
            [computed, literal].map(|selector| check(&program(selector), 2, 20, |x| Ok(x + result)));
        assert_eq!(computed[2], literal[2]);
    }
}

/// An applied function that calls nothing is planned alone, and refused by name if it holds an instruction the
/// emitter does not have.
#[test]
fn an_unsupported_instruction_without_calls_is_refused() {
    let module = module("func @f(i2 %x) -> i8 {\nentry:\n    %a = retaddr 0\n    ret 0\n}", 2);
    for mode in MODES {
        let (outcome, ..) = run(&module, 20, Some(mode));
        assert!(format!("{outcome:?}").contains("retaddr"), "{mode:?}: {outcome:?}");
    }
}

/// The step machine is emitted in two orders, and each may use the whole allowance of copying on reach. If they shared it,
/// the first would leave none for the cheaper second.
#[test]
fn both_orders_of_the_points_get_the_whole_allowance() {
    let source = "func @f(i4 %x) -> i8 {
entry:
    %w = zext i4 %x to i8
    %r = call @g(%w)
    ret %r
}
func @g(i8 %v) -> i8 {
entry:
    %high = icmp sge i8 %v, 15
    br %high, yes, no
yes:
    %a = sext i1 %high to i4
    br meet(%v, %a)
no:
    %b = sext i8 %v to i32
    %c = add i32 %b, 15
    %d = zext i1 %high to i12
    %e = or i12 %d, 255
    %f = trunc i12 %e to i8
    %h = trunc i12 %d to i4
    br meet(%f, %h)
meet(i8 %m, i4 %n):
    %s = add i8 %m, %m
    %t = add i8 %m, %s
    ret 1
}";
    let costs = check(source, 4, 15, |_| Ok(1));
    assert_eq!(costs, [[12, 7]; 3]);
}

/// A callee entered through a constant address keeps its own stack pointer at entry, so that it can free what it
/// allocates.
#[test]
fn an_entered_callee_frees_its_own_allocation() {
    let source = "func @g(i2 %x) -> i8 {
entry:
    %before = stacksave
    %p = alloca 16
    %w = zext i2 %x to i8
    store i8 %w, %p
    %v = load i8 %p
    stackrestore %before
    ret %v
}
func @f(i2 %x) -> i8 {
entry:
    %to = faddr @g
    %r = call_indirect fn(i2) -> i8 %to(%x)
    ret %r
}";
    for cost in check(source, 2, 20, Ok) {
        assert_eq!(cost, [0, 0]);
    }
}
