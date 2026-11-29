//! The route that makes copies where execution reaches them (`docs/DESIGN.md`, "Copies made where execution
//! reaches them"): an apply whose copies would cost the planner more cells than the activation route can touch in
//! its budget runs its definite prefix,
//! then the step machine, making a copy of a called function when a call first enters it and checking a block
//! when it is first active. Each program runs on the simulator's direct evaluation and through the emitter's
//! circuit from the same start, and the states after the run must be equal, configuration by configuration.
//! Covered: a bytecode interpreter with a 64-case switch of which four cases run and cold cases calling a large
//! helper (its C source is `fixtures/interpreter.c`), at the largest step count an input used and one below, and
//! with the helper and the interpreter's cold blocks doubled; a switch on loaded bits with and without the
//! memory's replay over the inputs; a copy entered twice from one call site under enables; one indirect site
//! reached at different ticks with different targets; a called copy that switches, calls and carries hundreds of
//! cold blocks; three functions calling each other that no input recurses through; a stack allocation first met
//! in a called copy; a store to declared bytes under a qubit-dependent enable; refusals of a reached recursive
//! call, of a reached `retaddr` and of a two-address load outside declared data, and acceptance when the first
//! two are cold; a register-form apply with and without memory; a tie between the routes (the planner's); an
//! applied function without calls, planned at every budget; and the doubling call trees the planner once refused
//! for their size, at budgets of zero and 40.

use std::fmt::Write;
use std::time::Instant;

use bennett_emit::{ApplyInput, ApplyMode, CompiledApply, GateCompiler, ReachedCounts, compile_apply_with};
use bennett_exec::{BlockOp, Executor, Options, Outcome, Snapshot};
use bennett_ir::{Fault, ValidModule, load};

const MODES: [ApplyMode; 2] = [ApplyMode::Automatic, ApplyMode::StepMachine];
const PROGRAM_AT: u64 = 512;
const FIELDS_AT: u64 = 2048;
const IN: u64 = 1;
const OUT: u64 = 2;

/// A module whose `@main` applies `@f` to a block: register 1 is the in field at byte 0 (`in_bits` qubits in
/// superposition), register 2 the 8-bit out field at byte `out_at`, register 3 the fault register.
fn module(in_bits: u64, out_at: u64, data: &str, body: &str, helpers: &str, budget: u64) -> ValidModule {
    let fields = [(1, 0, in_bits, 0, IN), (2, 0, 8, out_at, OUT)];
    let words =
        fields.iter().flat_map(|&(h, low, bits, offset, dir)| [h, low, bits, offset, dir]).map(|w| format!("i64 {w}"));
    let image_len = out_at + 1;
    let hadamards: String = (0..in_bits).map(|bit| format!("    h %r1[{bit}]\n")).collect();
    let text = format!(
        "memory 65536\n{data}data {FIELDS_AT} = {}\napplied func @f(i64 %b) {{\n{body}\n}}\n{helpers}\n\
         func @main() -> i64 {{\nentry:\n    %r1 = qalloc i64 {in_bits}\n    %r2 = qalloc i64 8\n    \
         %r3 = qalloc i64 5\n{hadamards}    %fa = faddr @f\n    apply %fa budget {budget}, fault %r3, \
         image(1024, {image_len}), fields({FIELDS_AT}, 2), ctrl list(3072, 0)\n    ret 0\n}}\n",
        words.collect::<Vec<_>>().join(", ")
    );
    load(&text).unwrap_or_else(|error| panic!("{error}\n{text}"))
}

/// The direct run's outcome, state and largest step count.
fn direct(module: &ValidModule) -> (Outcome, Snapshot, Option<u64>) {
    let main = module.function_named("main").expect("main");
    let mut executor = Executor::new(module, main, &[], Options::default()).expect("start");
    executor.keep_apply_reports();
    let outcome = executor.run();
    let largest = executor.apply_reports().first().and_then(|report| report.largest);
    (outcome, executor.snapshot(), largest)
}

/// Gates by number of controls and scratch wires of a compiled circuit, with the route's counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Measured {
    gates: [usize; 3],
    scratch: u64,
    reached: Option<ReachedCounts>,
}

impl Measured {
    fn of(compiled: &CompiledApply) -> Self {
        let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(released)] = compiled.block.ops() else {
            panic!("one scratch lifetime");
        };
        assert_eq!(scratch, released);
        let mut native = [0; 3];
        for op in gates {
            let BlockOp::Gate(gate) = op else { panic!("gates between the scratch lifetime") };
            native[gate.controls.len()] += 1;
        }
        Self { gates: native, scratch: scratch.end - scratch.start, reached: compiled.reached }
    }

    fn counts(&self) -> ReachedCounts {
        self.reached.expect("the activation route")
    }
}

/// Runs `module` directly and through the emitter in both modes, requires equal outcomes and states, and
/// returns the direct state, the largest step count and the emitted circuit of each mode.
fn agree(module: &ValidModule, context: &str) -> (Snapshot, Option<u64>, Vec<Measured>) {
    let (expected, before, largest) = direct(module);
    let main = module.function_named("main").expect("main");
    let mut measured = Vec::new();
    for mode in MODES {
        let mut executor = Executor::new(module, main, &[], Options::default()).expect("start");
        let mut compiled = Vec::new();
        let started = Instant::now();
        let outcome = executor.run_emitted(&mut GateCompiler::new(mode, |_: &str, circuit: &CompiledApply| {
            compiled.push(Measured::of(circuit));
        }));
        let elapsed = started.elapsed();
        assert_eq!(outcome, expected, "{context}, {mode:?}: outcome");
        let after = executor.snapshot();
        assert_eq!(after.classical, before.classical, "{context}, {mode:?}: classical state");
        assert_eq!(after.quantum.amplitudes, before.quantum.amplitudes, "{context}, {mode:?}: amplitudes");
        let [one] = compiled.as_slice() else { panic!("{context}: one apply") };
        println!("{context}, {mode:?}: {:?} gates, scratch {}, {:?}; {elapsed:?}", one.gates, one.scratch, one.reached);
        measured.push(*one);
    }
    assert_eq!(measured[0], measured[1], "{context}: both modes take the same route");
    (before, largest, measured)
}

/// The fault codes of the direct run's final state (register 3).
fn faults(snapshot: &Snapshot) -> std::collections::BTreeSet<u64> {
    snapshot.quantum.amplitudes.iter().map(|(config, _)| config[2] & 31).collect()
}

/// The depth of the cold helper's call tree.
const HELPER_DEPTH: usize = 20;

/// `@big` is a doubling call tree `depth` levels deep: each level calls the next twice and the last adds one. Its
/// call paths charge the planner about `2^depth` copies, far more than the activation route can touch in the
/// tests' budgets, though no input calls it. One more level doubles it.
fn large_helper(depth: usize) -> String {
    let mut text = String::from("func @big(i8 %a) -> i8 {\nentry:\n    %r = call @t0(%a)\n    ret %r\n}\n");
    for level in 0..depth {
        let next = level + 1;
        writeln!(
            text,
            "func @t{level}(i8 %a) -> i8 {{\nentry:\n    %x = call @t{next}(%a)\n    %y = call @t{next}(%x)\n    ret %y\n}}"
        )
        .expect("write");
    }
    writeln!(text, "func @t{depth}(i8 %a) -> i8 {{\nentry:\n    %w = add i8 %a, 1\n    ret %w\n}}").expect("write");
    text
}

/// The bytecode interpreter of `fixtures/interpreter.c`: two bytes an instruction (opcode, argument) at
/// `PROGRAM_AT`, a switch over 64 opcodes. `HALT` (0) stores the accumulator, `ADDI` (1) adds its argument,
/// `BRX` (2) skips the next instruction when bit `argument` of the input is 1, `XORX` (3) adds the input
/// bitwise; every other opcode is cold and calls the large helper after `cold_len` additions.
fn interpreter(cold_len: usize) -> String {
    let mut body = String::from(
        "entry:
    %x = load i8 %b
    br loop(i64 0, i8 0)
loop(i64 %pc, i8 %acc):
    %pa = add i64 %pc, 512
    %op8 = load i8 %pa
    %aa = add i64 %pa, 1
    %arg = load i8 %aa
    %op = trunc i8 %op8 to i6
    %next = add i64 %pc, 2
    switch i6 %op, 0: halt, 1: addi, 2: brx, 3: xorx",
    );
    for case in 4..64 {
        write!(body, ", {case}: cold{case}").expect("write");
    }
    body.push_str(
        ", default: halt
halt:
    %o = add i64 %b, 1
    store i8 %acc, %o
    ret
addi:
    %sum = add i8 %acc, %arg
    br loop(%next, %sum)
brx:
    %shifted = lshr i8 %x, %arg
    %bit = trunc i8 %shifted to i1
    %skip = add i64 %pc, 4
    br %bit, loop(%skip, %acc), loop(%next, %acc)
xorx:
    %mixed = xor i8 %acc, %x
    br loop(%next, %mixed)",
    );
    for case in 4..64 {
        write!(body, "\ncold{case}:\n    %c{case}_0 = add i8 %acc, {case}").expect("write");
        for add in 1..cold_len {
            write!(body, "\n    %c{case}_{add} = add i8 %c{case}_{}, 1", add - 1).expect("write");
        }
        write!(body, "\n    %r{case} = call @big(%c{case}_{})\n    br loop(%next, %r{case})", cold_len - 1)
            .expect("write");
    }
    body
}

/// XORX; BRX 0; ADDI 5; BRX 1; ADDI 3; BRX 2; ADDI 7; HALT.
const PROGRAM: [u8; 16] = [3, 0, 2, 0, 1, 5, 2, 1, 1, 3, 2, 2, 1, 7, 0, 0];

fn program_data() -> String {
    let bytes = PROGRAM.iter().map(|byte| format!("i8 {byte}")).collect::<Vec<_>>().join(", ");
    format!("data {PROGRAM_AT} = {bytes}\n")
}

fn interpreted(x: u64) -> u64 {
    let mut acc = x;
    for (bit, add) in [(0, 5), (1, 3), (2, 7)] {
        if x >> bit & 1 == 0 {
            acc += add;
        }
    }
    acc & 0xff
}

/// (a): amplitudes equal to direct evaluation for every input at the largest step count an input used and one
/// below, scratch released at zero, and counts flat when the helper or the cold blocks of the interpreter
/// double.
#[test]
fn an_interpreter_with_cold_cases_runs_where_execution_reaches() {
    let data = program_data();
    let (_, _, largest) = direct(&module(3, 1, &data, &interpreter(2), &large_helper(HELPER_DEPTH), 1000));
    let largest = largest.expect("a step count");
    let mut baseline = None;
    for (helper, cold_len, label) in [
        (HELPER_DEPTH, 2, "interpreter"),
        (HELPER_DEPTH + 1, 2, "helper doubled"),
        (HELPER_DEPTH, 4, "cold blocks doubled"),
    ] {
        for budget in [largest, largest - 1] {
            let module = module(3, 1, &data, &interpreter(cold_len), &large_helper(helper), budget);
            let context = format!("{label}, B={budget}");
            let (state, _, measured) = agree(&module, &context);
            let counts = measured[0].counts();
            assert!(counts.route_cells > counts.route_bound, "{context}: {counts}");
            if budget == largest {
                assert_eq!(faults(&state), [0].into(), "{context}: every input returns");
                for (config, _) in &state.quantum.amplitudes {
                    assert_eq!(config[1], interpreted(config[0]), "{context}: x = {}", config[0]);
                }
            } else {
                assert!(faults(&state).contains(&Fault::Budget.code()), "{context}: the longest input faults");
            }
            // Only the reached blocks are checked and only reached copies made: none of the helper's.
            assert_eq!(counts.copies, 0, "{context}");
            assert_eq!(counts.peak_holding, Some(counts.peak_active), "{context}: every active point holds an input");
            assert_eq!(counts.holding, Some(counts.active), "{context}");
            assert!(counts.peak_active <= 8, "{context}: at most one point per input");
            let flat =
                (measured[0].gates, measured[0].scratch, ReachedCounts { route_cells: 0, route_bound: 0, ..counts });
            match &baseline {
                None if budget == largest => baseline = Some(flat),
                Some(expected) if budget == largest => assert_eq!(&flat, expected, "{context}: flat counts"),
                None | Some(_) => {}
            }
        }
    }
}

/// The selector of a switch is loaded from a table at an address that depends on one input bit, so where the
/// loaded bits differ they are fresh wires that the known bits do not constrain. `wide` puts the input in a
/// nine-qubit field, past the replay's eight inputs.
///
/// The cases store nothing: without the replay, a value written under an enable is no longer a literal, so a
/// store at an address computed after the switch is refused by name (a proved address bound).
fn table_switch(wide: bool, cases: &[u8]) -> ValidModule {
    let mut body = String::from(
        "entry:
    %x = load i8 %b
    %low = and i8 %x, 1
    %never = icmp eq i8 %low, 7
    br %never, cold, go
cold:
    %r = call @big(%x)
    br go
go:
    %index = zext i8 %low to i64
    %pa = add i64 %index, 512
    %sel8 = load i8 %pa
    %sel = trunc i8 %sel8 to i6
    switch i6 %sel",
    );
    for case in cases {
        write!(body, ", {case}: c{case}").expect("write");
    }
    body.push_str(", default: done");
    for case in cases {
        write!(body, "\nc{case}:\n    br done").expect("write");
    }
    body.push_str("\ndone:\n    ret");
    // A shallower helper still passes the bound with the replay, and keeps the planner's work small without it.
    module(if wide { 9 } else { 1 }, 2, "data 512 = i8 0, i8 63\n", &body, &large_helper(14), 100)
}

/// (c) With the replay, active points stay at most the two inputs and no comparison is written for a case no
/// input takes: the circuit equals the one for a switch that lists only the two taken cases. Without it (nine
/// inputs) the activation route's bound grows without limit, so the planner compiles the apply.
#[test]
fn replay_pruning_keeps_one_active_point_per_input() {
    let all: Vec<u8> = (0..64).collect();
    let (_, _, pruned) = agree(&table_switch(false, &all), "64 cases, one input bit");
    let (_, _, listed) = agree(&table_switch(false, &[0, 63]), "two cases, one input bit");
    let counts = pruned[0].counts();
    assert!(counts.peak_active <= 2, "{counts}");
    assert_eq!(counts.peak_holding, Some(counts.peak_active));
    assert_eq!(pruned[0].gates, listed[0].gates, "no gate for an untaken case");
    // Past eight input qubits there is no replay: the activation route's bound grows with 65^t (the switch's
    // edges) and passes any count, so the planner takes the apply, and agrees with direct evaluation.
    let (_, _, symbolic) = agree(&table_switch(true, &all), "64 cases, nine input bits");
    assert_eq!(symbolic[0].reached, None, "the planner");
}

/// (d) A copy entered twice from one call site in a loop, under enables (a qubit-dependent jump comes before
/// the loop): its second entry resets the slot its first entry wrote, as direct evaluation zeroes every slot at
/// each entry, and returns zero on the path that writes nothing. The validator's dominance rule means no
/// instruction can read a slot its own entry has not written, so this is the closest a valid program comes to
/// a stale read.
#[test]
fn a_second_entry_of_a_copy_reads_zero_in_a_slot_written_on_the_first() {
    let body = "entry:
    %x = load i8 %b
    %bit = trunc i8 %x to i1
    %never = icmp eq i8 %x, 9
    br %never, cold, start
cold:
    %r = call @big(%x)
    br start
start:
    br %bit, delay, loop(i1 1, i8 0)
delay:
    br loop(i1 1, i8 0)
loop(i1 %first, i8 %sum):
    %got = call @g(%first)
    %total = add i8 %sum, %got
    br %first, loop(i1 0, %total), done
done:
    %o = add i64 %b, 1
    store i8 %total, %o
    ret";
    let helpers = large_helper(HELPER_DEPTH)
        + "func @g(i1 %first) -> i8 {
entry:
    br %first, write, done(i8 0)
write:
    %t = add i8 0, 9
    br done(%t)
done(i8 %v):
    ret %v
}
";
    let (state, _, measured) = agree(&module(1, 1, "", body, &helpers, 100), "two entries");
    for (config, _) in &state.quantum.amplitudes {
        assert_eq!(config[1], 9, "the second entry reads zero");
    }
    let counts = measured[0].counts();
    assert_eq!(counts.copies, 1, "one copy of @g, entered twice");
    assert!(counts.slot_resets > 0, "{counts}");
}

/// (e) One indirect site reached by the two inputs at different ticks with different targets: both enter.
#[test]
fn an_indirect_site_keeps_every_target_reached_at_any_tick() {
    let body = "entry:
    %x = load i8 %b
    %bit = trunc i8 %x to i1
    %never = icmp eq i8 %x, 9
    br %never, cold, start
cold:
    %r = call @big(%x)
    br start
start:
    %fa = faddr @a
    %fb = faddr @b
    br %bit, late, call(%fa)
late:
    br call(%fb)
call(i64 %target):
    %got = call_indirect fn(i8) -> i8 %target(%x)
    %o = add i64 %b, 1
    store i8 %got, %o
    ret";
    let helpers = large_helper(HELPER_DEPTH)
        + "func @a(i8 %v) -> i8 {\nentry:\n    %w = add i8 %v, 40\n    ret %w\n}
func @b(i8 %v) -> i8 {\nentry:\n    %w = add i8 %v, 80\n    ret %w\n}\n";
    let (state, _, measured) = agree(&module(1, 1, "", body, &helpers, 100), "two targets");
    for (config, _) in &state.quantum.amplitudes {
        assert_eq!(config[1], if config[0] == 1 { 81 } else { 40 });
    }
    assert_eq!(measured[0].counts().copies, 2, "a copy of each target");
}

/// A stack allocation first met in a called copy, when the applied function allocates nothing: every copy has
/// stack slots on this route.
#[test]
fn a_child_allocation_runs_on_the_activation_route() {
    let body = "entry:
    %x = load i8 %b
    %never = icmp eq i8 %x, 9
    br %never, cold, start
cold:
    %r = call @big(%x)
    br start
start:
    %got = call @alloc(%x)
    %o = add i64 %b, 1
    store i8 %got, %o
    ret";
    let helpers = large_helper(HELPER_DEPTH)
        + "func @alloc(i8 %v) -> i8 {
entry:
    %p = alloca 16
    store i8 %v, %p
    %back = load i8 %p
    %w = add i8 %back, 3
    ret %w
}
";
    let (state, _, _) = agree(&module(2, 1, "", body, &helpers, 100), "child alloca");
    for (config, _) in &state.quantum.amplitudes {
        assert_eq!(config[1], config[0] + 3);
    }
}

/// A store to a declared byte under a qubit-dependent enable takes the selection path: no store is assumed to
/// have a definite address on this route.
#[test]
fn a_store_to_declared_bytes_under_an_enable_selects() {
    let body = "entry:
    %x = load i8 %b
    %bit = trunc i8 %x to i1
    %never = icmp eq i8 %x, 9
    br %never, cold, start
cold:
    %r = call @big(%x)
    br start
start:
    br %bit, one, zero
one:
    store i8 5, 600
    br done
zero:
    store i8 9, 601
    br done
done:
    %p = load i8 600
    %q = load i8 601
    %s = add i8 %p, %q
    %o = add i64 %b, 1
    store i8 %s, %o
    ret";
    let (state, _, _) =
        agree(&module(1, 1, "data 600 = i8 1, i8 2\n", body, &large_helper(HELPER_DEPTH), 100), "declared");
    for (config, _) in &state.quantum.amplitudes {
        assert_eq!(config[1], if config[0] == 1 { 7 } else { 10 });
    }
}

/// On the activation route a recursive call or a `retaddr` is refused by name when it is reached, and accepted
/// when no input reaches it. (A recursion the walk meets on a direct call path keeps the planner, which refuses
/// it when its analysis can reach it.)
#[test]
fn reached_recursion_and_retaddr_are_refused_by_name() {
    let helpers = large_helper(HELPER_DEPTH)
        + "func @again(i8 %v) -> i8 {\nentry:\n    %w = call @again(%v)\n    ret %w\n}
func @where() -> i64 {\nentry:\n    %a = retaddr 0\n    ret %a\n}\n";
    for (reached, call, operation, route) in [
        // Through a pointer, so the walk over direct call paths does not meet the recursion: it is the step
        // machine that reaches it, or not.
        ("%fa = faddr @again\n    %got = call_indirect fn(i8) -> i8 %fa(%x)", "call", "call", "recursive call frames"),
        ("%a = call @where()\n    %got = trunc i64 %a to i8", "retaddr", "retaddr", "applied call frames"),
    ] {
        for live in [true, false] {
            let condition = if live { "%always = icmp ne i8 %x, 9" } else { "%always = icmp eq i8 %x, 9" };
            let body = format!(
                "entry:
    %x = load i8 %b
    %never = icmp eq i8 %x, 9
    br %never, cold, start
cold:
    %r = call @big(%x)
    br start
start:
    {condition}
    br %always, use, skip
use:
    {reached}
    %o = add i64 %b, 1
    store i8 %got, %o
    br skip
skip:
    ret"
            );
            let module = module(1, 1, "", &body, &helpers, 100);
            if !live {
                agree(&module, &format!("cold {call}"));
                continue;
            }
            let main = module.function_named("main").expect("main");
            for mode in MODES {
                let mut executor = Executor::new(&module, main, &[], Options::default()).expect("start");
                let outcome = executor.run_emitted(&mut GateCompiler::new(mode, |_: &str, _: &CompiledApply| {}));
                let text = format!("{outcome:?}");
                assert!(text.contains(operation) && text.contains(route), "{call}, {mode:?}: {text}");
            }
        }
    }
}

/// The doubling call tree that planning once refused for its size: each internal function has two calls, a leaf
/// of 28 cells. At a budget of zero the activation route touches nothing, so every depth (8, 9, 12, 20, 32, and a
/// literal condition bypassing the depth-32 tree) takes it and gives the budget fault in three operations with
/// no copy. At a budget of 40 its one definite input enters at most 40 calls, 40 frames of at most the largest
/// function's cells: the depth-32 tree and its bypass take it, making at most one copy per step.
#[test]
fn doubling_call_trees_take_the_cheaper_route() {
    let tree = |depth: usize| {
        let mut source = String::from(
            "memory 1048576\nfunc @f() -> i1 {\nentry:\n    %r = call @level0(i64 0)\n    br %r, yes, no\n\
             yes:\n    %v = call @yes()\n    ret %v\nno:\n    ret 0\n}\nfunc @yes() -> i1 {\nentry:\n    ret 1\n}\n",
        );
        for level in 0..depth {
            let next = level + 1;
            write!(
                source,
                "func @level{level}(i64 %n) -> i1 {{\nentry:\n    %left = shl i64 %n, 1\n    %right = or i64 %left, 1\n    \
                 %a = call @level{next}(%left)\n    %b = call @level{next}(%right)\n    %v = xor i1 %a, %b\n    ret %v\n}}\n"
            )
            .expect("write");
        }
        write!(source, "func @level{depth}(i64 %n) -> i1 {{\nentry:\n").expect("write");
        let mut previous = "%n".to_owned();
        for shift in [32, 16, 8, 4, 2, 1] {
            write!(
                source,
                "    %h{shift} = lshr i64 {previous}, {shift}\n    %p{shift} = xor i64 {previous}, %h{shift}\n"
            )
            .expect("write");
            previous = format!("%p{shift}");
        }
        write!(source, "    %bit = trunc i64 {previous} to i1\n    ret %bit\n}}\n").expect("write");
        source
    };
    let mut rows = Vec::new();
    for depth in [8, 9, 12, 20, 32] {
        rows.push((format!("depth {depth}"), tree(depth), 0));
    }
    let bypass = tree(32).replace("entry:\n    %r =", "entry:\n    br 0, live, no\nlive:\n    %r =");
    rows.push(("depth 32, literal bypass".to_owned(), bypass.clone(), 0));
    rows.push(("depth 32".to_owned(), tree(32), 40));
    rows.push(("depth 32, literal bypass".to_owned(), bypass, 40));
    for (label, source, budget) in rows {
        let module = load(&source).expect("tree");
        let input = ApplyInput {
            module: &module,
            callee: module.function_named("f").expect("f"),
            args: &[],
            out: 0..1,
            fault: 1..6,
            budget,
            entry_fault: None,
            stack_available: 3000,
            memory: None,
            scratch_start: 6,
        };
        for mode in MODES {
            let started = Instant::now();
            let compiled = compile_apply_with(input.clone(), mode).expect("compiles");
            let label = format!("{label}, B={budget}");
            println!(
                "{label}, {mode:?}: {:?}, {} operations; {:?}",
                compiled.reached,
                compiled.block.ops().len(),
                started.elapsed()
            );
            let counts = compiled.reached.expect("the activation route");
            assert!(counts.route_cells > counts.route_bound, "{label}: the walk stops past the bound");
            if budget == 0 {
                assert_eq!(compiled.block.ops().len(), 3, "{label}");
                assert_eq!(
                    (counts.route_bound, counts.copies, counts.blocks_checked),
                    (0, 0, 0),
                    "{label}: nothing reached"
                );
            } else {
                assert!(counts.copies as u64 <= budget && counts.blocks_checked as u64 <= budget, "{label}: {counts}");
            }
        }
    }
}

/// The routes differ only in their copies of called functions: an applied function without calls, however
/// large, is planned at every budget, zero included.
#[test]
fn an_applied_function_without_calls_is_planned() {
    let mut source = String::from("memory 4096\nfunc @f() -> i8 {\nentry:\n    %v0 = add i8 0, 1\n");
    for add in 1..9000 {
        writeln!(source, "    %v{add} = add i8 %v{}, 1", add - 1).expect("write");
    }
    source.push_str("    ret %v8999\n}\n");
    let module = load(&source).expect("large root");
    let input = ApplyInput {
        module: &module,
        callee: module.function_named("f").expect("f"),
        args: &[],
        out: 0..8,
        fault: 8..13,
        budget: 0,
        entry_fault: None,
        stack_available: 3000,
        memory: None,
        scratch_start: 13,
    };
    for budget in [0, 10] {
        let compiled =
            compile_apply_with(ApplyInput { budget, ..input.clone() }, ApplyMode::Automatic).expect("planned");
        assert!(compiled.reached.is_none(), "B={budget}");
    }
}

/// A called copy reaching a qubit-dependent switch and a call of its own takes its edges from the terminator and
/// its call site from the instruction; its 400 cold blocks are never checked, and doubling them changes nothing.
#[test]
fn a_called_copy_switches_calls_and_checks_only_reached_blocks() {
    let child = |cold: usize| {
        let mut text = String::from(
            "func @h(i8 %v) -> i8 {
entry:
    %sel = and i8 %v, 3
    switch i8 %sel, 0: zero, 1: one, 2: two, 3: three, default: cold0
zero:
    ret 10
one:
    %k = call @k(%v)
    ret %k
two:
    ret 30
three:
    %w = add i8 %v, 40
    ret %w",
        );
        for block in 0..cold {
            write!(text, "\ncold{block}:\n    %c{block} = add i8 %v, {}\n    br cold{}", block % 128, block + 1)
                .expect("write");
        }
        write!(text, "\ncold{cold}:\n    %big = call @big(%v)\n    ret %big\n}}\n").expect("write");
        text + "func @k(i8 %v) -> i8 {\nentry:\n    %w = add i8 %v, 20\n    ret %w\n}\n"
    };
    let body = "entry:
    %x = load i8 %b
    %got = call @h(%x)
    %o = add i64 %b, 1
    store i8 %got, %o
    ret";
    let mut flat = None;
    for cold in [400, 800] {
        let helpers = large_helper(HELPER_DEPTH) + &child(cold);
        let (state, _, measured) = agree(&module(2, 1, "", body, &helpers, 100), &format!("{cold} cold blocks"));
        for (config, _) in &state.quantum.amplitudes {
            let expected = match config[0] {
                0 => 10,
                1 => 21,
                2 => 30,
                x => x + 40,
            };
            assert_eq!(config[1], expected);
        }
        let counts = measured[0].counts();
        assert_eq!(counts.copies, 2, "@h and @k");
        let result = (measured[0].gates, ReachedCounts { route_cells: 0, route_bound: 0, ..counts });
        assert_eq!(*flat.get_or_insert(result), result, "{cold} cold blocks: flat counts");
    }
}

/// Three functions that call each other, of about 2,000 cells each, which the planner's former size ledger
/// refused: a cycle has unboundedly many call paths, so the activation route takes the apply, and as no input
/// reaches a recursive call it equals direct evaluation with one copy of each function.
#[test]
fn a_cycle_of_calls_no_input_recurses_through_runs() {
    let mut helpers = String::new();
    for (name, others) in [("a", ["b", "c"]), ("b", ["a", "c"]), ("c", ["a", "b"])] {
        write!(helpers, "func @{name}(i8 %v, i8 %depth) -> i8 {{\nentry:\n    %w0 = add i8 %v, 1\n").expect("write");
        for add in 1..1000 {
            writeln!(helpers, "    %w{add} = add i8 %w{}, 1", add - 1).expect("write");
        }
        write!(
            helpers,
            "    %stop = icmp ne i8 %depth, 9
    br %stop, done, again
again:
    %next = add i8 %depth, 1
    %x = call @{}(%w999, %next)
    %y = call @{}(%x, %next)
    ret %y
done:
    ret %w999
}}
",
            others[0], others[1]
        )
        .expect("write");
    }
    let body = "entry:
    %x = load i8 %b
    %p = call @a(%x, i8 0)
    %q = call @b(%p, i8 0)
    %r = call @c(%q, i8 0)
    %o = add i64 %b, 1
    store i8 %r, %o
    ret";
    let (state, _, measured) = agree(&module(2, 1, "", body, &helpers, 4000), "a cycle of calls");
    for (config, _) in &state.quantum.amplitudes {
        assert_eq!(config[1], (config[0] + 3000) & 0xff);
    }
    let counts = measured[0].counts();
    assert_eq!((counts.route_cells, counts.copies), (u128::MAX, 3), "{counts}: unbounded");
}

/// A load whose enabled inputs take two addresses outside every declared segment is still refused by name on
/// this route (the next step's subject); with one address it is an ordinary access.
#[test]
fn a_two_address_load_outside_declared_data_is_refused_by_name() {
    for (offset, refused) in [("%x", true), ("0", false)] {
        let body = format!(
            "entry:
    %x = load i8 %b
    %never = icmp eq i8 %x, 9
    br %never, cold, start
cold:
    %r = call @big(%x)
    br start
start:
    %i = zext i8 {offset} to i64
    %a = add i64 %i, 4000
    %v = load i8 %a
    %o = add i64 %b, 1
    store i8 %v, %o
    ret"
        );
        let module = module(1, 1, "", &body, &large_helper(HELPER_DEPTH), 100);
        if !refused {
            agree(&module, "one address");
            continue;
        }
        let main = module.function_named("main").expect("main");
        for mode in MODES {
            let mut executor = Executor::new(&module, main, &[], Options::default()).expect("start");
            let outcome = executor.run_emitted(&mut GateCompiler::new(mode, |_: &str, _: &CompiledApply| {}));
            let text = format!("{outcome:?}");
            assert!(text.contains("a proved address bound within a declared memory region"), "{mode:?}: {text}");
        }
    }
}

/// The tie goes to the planner. With no input qubits there is one definite input, which enters at most `B`
/// calls in `B` steps: the activation route makes at most `B` frames of at most the largest function's cells.
/// `@g`, one block of 8,191 additions, is that function, of 16,383 cells, and the planner's only copy. So a budget
/// of zero takes the activation route, and one ties (planned), as does two.
#[test]
fn a_tie_between_the_routes_goes_to_the_planner() {
    let mut source = String::from("memory 4096\nfunc @f() -> i8 {\nentry:\n    call @g()\n    ret 7\n}\n");
    source.push_str("func @g() {\nentry:\n    %v0 = add i8 1, 1\n");
    for add in 1..8191 {
        writeln!(source, "    %v{add} = add i8 %v{}, 1", add - 1).expect("write");
    }
    source.push_str("    ret\n}\n");
    let module = load(&source).expect("module");
    for (budget, activation) in [(0, true), (1, false), (2, false)] {
        let input = ApplyInput {
            module: &module,
            callee: module.function_named("f").expect("f"),
            args: &[],
            out: 0..8,
            fault: 8..13,
            budget,
            entry_fault: None,
            stack_available: 3000,
            memory: None,
            scratch_start: 13,
        };
        let compiled = compile_apply_with(input, ApplyMode::Automatic).expect("compiles");
        println!("B={budget}: {:?}", compiled.reached);
        assert_eq!(compiled.reached.is_some(), activation, "B={budget}");
        if let Some(counts) = compiled.reached {
            assert_eq!((counts.route_cells, counts.route_bound), (16_383, 16_383 * u128::from(budget)), "B={budget}");
        }
    }
}

/// A register-form apply on the activation route has a replay over its argument qubits with memory or without:
/// it equals direct evaluation, counts the points holding an input and leaves the cold call unreached either way.
#[test]
fn a_register_form_apply_has_a_replay_with_or_without_memory() {
    let source = format!(
        "memory 4096\n{}func @f(i2 %x) -> i8 {{
entry:
    %never = icmp eq i2 %x, 2
    %low = trunc i2 %x to i1
    %both = and i1 %never, %low
    br %both, cold, start
cold:
    %big = call @big(i8 1)
    br start
start:
    br %low, odd, even
odd:
    ret 5
even:
    %w = zext i2 %x to i8
    ret %w
}}
func @main() {{
entry:
    %arg = qalloc 2
    h %arg[0]
    h %arg[1]
    %out = qalloc 8
    %fault = qalloc 5
    apply @f(%arg) -> %out, %fault budget 20
    ret
}}
",
        large_helper(HELPER_DEPTH)
    );
    let module = load(&source).expect("module");
    let main = module.function_named("main").expect("main");
    let mut direct = Executor::new(&module, main, &[], Options::default()).expect("direct");
    let expected = direct.run();
    assert_eq!(expected, Outcome::Returned(None));
    for mode in MODES {
        let mut executor = Executor::new(&module, main, &[], Options::default()).expect("emitted");
        let mut reached = None;
        let outcome = executor.run_emitted(&mut GateCompiler::new(mode, |_: &str, circuit: &CompiledApply| {
            reached = circuit.reached;
        }));
        assert_eq!(outcome, expected, "{mode:?}");
        assert_eq!(executor.snapshot().quantum.amplitudes, direct.snapshot().quantum.amplitudes, "{mode:?}");
        let counts = reached.expect("the activation route");
        println!("register form with memory, {mode:?}: {counts}");
        assert_eq!(counts.holding, Some(counts.active), "{mode:?}");
        assert_eq!(counts.copies, 0, "{mode:?}: the replay keeps the cold call unreached");
        let args = [bennett_emit::Argument::Register(0..2)];
        let input = ApplyInput {
            module: &module,
            callee: module.function_named("f").expect("f"),
            args: &args,
            out: 2..10,
            fault: 10..15,
            budget: 20,
            entry_fault: None,
            stack_available: 3000,
            memory: None,
            scratch_start: 15,
        };
        let counts = compile_apply_with(input, mode).expect("compiles").reached.expect("the activation route");
        println!("register form without memory, {mode:?}: {counts}");
        assert_eq!(counts.holding, Some(counts.active), "{mode:?}: a replay without memory");
        assert_eq!(counts.copies, 0, "{mode:?}");
    }
}
