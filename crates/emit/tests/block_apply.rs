//! The gate emitter's `apply` to a block (`docs/HANDLES.md`, section 6; `docs/design/emitter.md`, "`apply` to a
//! block"). Each device program runs twice from the same start: on the simulator's direct evaluation and
//! through the emitter's circuit (the executor's gate compiler path); the states after the `apply` must be the
//! same, configuration by configuration. In the small cases every value of every in field is present in the
//! state, with out, fault and control qubits in superposition too; the 72-qubit field is exercised one input
//! qubit at a time, each of its 72 positions. Covered: functions with control gates, the step machine and
//! private memory; budgets one below, at and one above the most steps an input used; the exact fault code of
//! each input (8, 19 to 24 and the faults of ordinary code) and unequal amplitudes on the fault qubits;
//! placement, setup and zero-budget results before any planning; fields wider than 64 and than 128 qubits,
//! several fields, shared in qubits and partial bytes; an out field in the fault register; the control list;
//! the checks of 6.2 and of the compiler's interface; a function pointer in the image; host memory bounded by
//! what the function uses; Shor for 15 against the register form's circuit.

use bennett_emit::{ApplyMode, CompiledApply, Construction, GateCompiler, MemoryCounts};
use bennett_exec::{BlockOp, Executor, Options, Outcome, Snapshot};
use bennett_ir::{Fault, ValidModule, load};

const MODES: [ApplyMode; 3] = [ApplyMode::Automatic, ApplyMode::Structured, ApplyMode::StepMachine];

/// A field entry: handle, lowest qubit, width, byte offset, direction (1 in, 2 out).
type Field = (u64, u64, u64, u64, u64);

const IN: u64 = 1;
const OUT: u64 = 2;

/// One `apply` to a block. Registers get handles 1, 2, ... in order; the fault register is the last one.
#[derive(Clone, Copy)]
struct Case<'a> {
    /// Widths of the registers before the fault register.
    registers: &'a [u64],
    /// Qubits `(handle, bit)` put into superposition before the `apply`.
    hadamards: &'a [(u64, u64)],
    image: &'a [u8],
    fields: &'a [Field],
    controls: &'a [(u64, u64)],
    /// The applied function's body; its parameter is `%b`, the block's address.
    body: &'a str,
    /// Further functions.
    helpers: &'a str,
    budget: u64,
    memory: u64,
}

const IMAGE_AT: u64 = 1024;
const FIELDS_AT: u64 = 2048;
const CONTROLS_AT: u64 = 3072;

impl Case<'_> {
    fn fault_handle(&self) -> u64 {
        self.registers.len() as u64 + 1
    }

    fn text(&self) -> String {
        let bytes = |values: &[u8]| values.iter().map(|byte| format!("i8 {byte}")).collect::<Vec<_>>().join(", ");
        let words = |values: Vec<u64>| values.iter().map(|word| format!("i64 {word}")).collect::<Vec<_>>().join(", ");
        let mut data = String::new();
        // Memory is zero outside data, so only an image with a nonzero byte needs one.
        if self.image.iter().any(|&byte| byte != 0) {
            data += &format!("data {IMAGE_AT} = {}\n", bytes(self.image));
        }
        if !self.fields.is_empty() {
            let entries = self.fields.iter().flat_map(|&(h, low, bits, offset, dir)| [h, low, bits, offset, dir]);
            data += &format!("data {FIELDS_AT} = {}\n", words(entries.collect()));
        }
        if !self.controls.is_empty() {
            data += &format!(
                "data {CONTROLS_AT} = {}\n",
                words(self.controls.iter().flat_map(|&(h, bit)| [h, bit]).collect())
            );
        }
        let mut main = String::new();
        for (index, width) in self.registers.iter().chain([&5]).enumerate() {
            main += &format!("    %r{} = qalloc i64 {width}\n", index + 1);
        }
        for (handle, bit) in self.hadamards {
            main += &format!("    h %r{handle}[{bit}]\n");
        }
        main += &format!(
            "    %fa = faddr @f\n    apply %fa budget {}, fault %r{}, image({IMAGE_AT}, {}), fields({FIELDS_AT}, {}), \
             ctrl list({CONTROLS_AT}, {})\n    ret 0\n",
            self.budget,
            self.fault_handle(),
            self.image.len(),
            self.fields.len(),
            self.controls.len(),
        );
        format!(
            "memory {}\n{data}applied func @f(i64 %b) {{\nentry:\n{}\n}}\n{}\nfunc @main() -> i64 {{\nentry:\n{main}}}\n",
            self.memory, self.body, self.helpers
        )
    }

    fn module(&self) -> ValidModule {
        let text = self.text();
        load(&text).unwrap_or_else(|error| panic!("{error}\n{text}"))
    }
}

/// The run of `@main` on the simulator's direct evaluation, with its step report.
fn direct(module: &ValidModule) -> (Outcome, Snapshot, Option<u64>) {
    let main = module.function_named("main").expect("main");
    let mut executor = Executor::new(module, main, &[], Options::default()).expect("start");
    executor.keep_apply_reports();
    let outcome = executor.run();
    let largest = executor.apply_reports().first().and_then(|report| report.largest);
    (outcome, executor.snapshot(), largest)
}

/// The run of `@main` through the emitter's circuit, with each compiled `apply`.
fn emitted(module: &ValidModule, mode: ApplyMode) -> (Outcome, Snapshot, Vec<(String, Measured)>) {
    emitted_from(module, "main", mode)
}

fn emitted_from(module: &ValidModule, entry: &str, mode: ApplyMode) -> (Outcome, Snapshot, Vec<(String, Measured)>) {
    let main = module.function_named(entry).expect("entry");
    let mut executor = Executor::new(module, main, &[], Options::default()).expect("start");
    let mut compiled = Vec::new();
    let outcome = executor.run_emitted(&mut GateCompiler::new(mode, |name: &str, circuit: &CompiledApply| {
        compiled.push((name.to_owned(), Measured::of(circuit)));
    }));
    (outcome, executor.snapshot(), compiled)
}

/// Native gates of a compiled circuit by number of controls, adjacent equal Toffolis cancelled, and its
/// scratch wires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Measured {
    gates: [usize; 3],
    scratch: u64,
    construction: Construction,
}

impl Measured {
    fn of(compiled: &CompiledApply) -> Self {
        let ops = compiled.block.ops();
        let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(released)] = ops else {
            panic!("one scratch lifetime");
        };
        assert_eq!(scratch, released);
        let mut kept: Vec<&BlockOp> = Vec::new();
        for op in gates {
            let toffoli = matches!(op, BlockOp::Gate(gate) if gate.controls.len() == 2);
            if toffoli && kept.last() == Some(&op) {
                kept.pop();
            } else {
                kept.push(op);
            }
        }
        let mut native = [0; 3];
        for op in kept {
            let BlockOp::Gate(gate) = op else { panic!("gates between the scratch lifetime") };
            native[gate.controls.len()] += 1;
        }
        Self { gates: native, scratch: scratch.end - scratch.start, construction: compiled.construction }
    }
}

/// Both runs end alike and leave the same state; returns the direct run's largest step count.
fn agree(case: &Case<'_>, mode: ApplyMode, context: &str) -> Option<u64> {
    let module = case.module();
    let (expected, before, largest) = direct(&module);
    let (actual, after, _) = emitted(&module, mode);
    assert_eq!(actual, expected, "{context}, {mode:?}: outcome");
    assert_eq!(after.classical, before.classical, "{context}, {mode:?}: classical state");
    assert_eq!(after.quantum.wires, before.quantum.wires, "{context}, {mode:?}: wires");
    assert_eq!(after.quantum.amplitudes, before.quantum.amplitudes, "{context}, {mode:?}: amplitudes");
    let main = module.function_named("main").expect("main");
    let mut clearing = Executor::new(&module, main, &[], Options::default()).expect("start");
    let outcome = clearing.run_emitted(&mut GateCompiler::quiet(mode).clearing_by_measurement());
    assert_eq!(outcome, expected, "{context}, {mode:?}: outcome when clearing by measurement");
    assert_eq!(clearing.snapshot(), after, "{context}, {mode:?}: state when clearing by measurement");
    largest
}

/// The value of the fault register on every configuration of the direct run's final state.
fn fault_values(case: &Case<'_>) -> std::collections::BTreeSet<u64> {
    let (outcome, snapshot, _) = direct(&case.module());
    assert_eq!(outcome, Outcome::Returned(Some(0)));
    let column = case.fault_handle() as usize - 1;
    snapshot.quantum.amplitudes.iter().map(|(config, _)| config[column] & 31).collect()
}

/// `(3 x + image[2]) mod 8` of the three-qubit in field at byte 0 into byte 1.
const AFFINE: &str = "    %x = load i8 %b
    %c2 = add i64 %b, 2
    %k = load i8 %c2
    %y0 = mul i8 %x, 3
    %y1 = add i8 %y0, %k
    %y = and i8 %y1, 7
    %o = add i64 %b, 1
    store i8 %y, %o
    ret";

fn affine<'a>(controls: &'a [(u64, u64)], hadamards: &'a [(u64, u64)]) -> Case<'a> {
    Case {
        registers: &[3, 3, 2],
        hadamards,
        image: &[5, 0, 7, 0],
        fields: &[(1, 0, 3, 0, IN), (2, 0, 3, 1, OUT)],
        controls,
        body: AFFINE,
        helpers: "",
        budget: 100,
        memory: 4096,
    }
}

const ALL_AFFINE: &[(u64, u64)] = &[(1, 0), (1, 1), (1, 2), (2, 1), (3, 0), (3, 1), (4, 2)];

#[test]
fn the_circuit_gives_the_direct_evaluation_on_every_input() {
    for mode in MODES {
        agree(&affine(&[], ALL_AFFINE), mode, "no controls");
        agree(&affine(&[(3, 0)], ALL_AFFINE), mode, "one control");
        agree(&affine(&[(3, 0), (3, 1)], ALL_AFFINE), mode, "two controls");
        // A control that is also an in qubit, and a control listed twice (one control).
        agree(&affine(&[(1, 2), (3, 1), (3, 1)], ALL_AFFINE), mode, "shared and repeated controls");
    }
}

#[test]
fn controls_leave_every_other_configuration_unchanged() {
    // With a control at 0 the state is unchanged; at 1 the function's value is XORed in.
    let module = affine(&[(3, 0)], &[(1, 0), (1, 1), (1, 2)]).module();
    let (_, snapshot, _) = emitted(&module, ApplyMode::Automatic);
    for (config, _) in &snapshot.quantum.amplitudes {
        assert_eq!(config[1], 0, "control 0: out unchanged in {config:?}");
    }
    let mut case = affine(&[(3, 0)], &[(1, 0), (1, 1), (1, 2)]);
    case.registers = &[3, 3, 2];
    let text = case.text().replace("    %fa = faddr", "    x %r3[0]\n    %fa = faddr");
    let module = load(&text).expect("module");
    let (_, snapshot, _) = emitted(&module, ApplyMode::Automatic);
    for (config, _) in &snapshot.quantum.amplitudes {
        assert_eq!(config[1], (3 * config[0] + 7) % 8, "control 1: {config:?}");
    }
}

/// A qubit-dependent loop: count `x` (four qubits) down to 0, adding 3 each pass, store the sum.
const LOOP: &str = "    %x = load i8 %b
    br loop(%x, i8 0)
loop(i8 %n, i8 %s):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    %s1 = add i8 %s, 3
    br loop(%n1, %s1)
out:
    %o = add i64 %b, 1
    store i8 %s, %o
    ret";

fn countdown(budget: u64) -> Case<'static> {
    Case {
        registers: &[4, 8],
        hadamards: &[(1, 0), (1, 1), (1, 2), (1, 3), (2, 0), (3, 4)],
        image: &[0, 0],
        fields: &[(1, 0, 4, 0, IN), (2, 0, 8, 1, OUT)],
        controls: &[],
        body: LOOP,
        helpers: "",
        budget,
        memory: 4096,
    }
}

#[test]
fn the_budget_edges_agree_at_the_measured_steps() {
    let measured = agree(&countdown(1000), ApplyMode::Automatic, "measuring").expect("a step count");
    for budget in [measured - 1, measured, measured + 1, 0, 1] {
        for mode in MODES {
            agree(&countdown(budget), mode, &format!("budget {budget}"));
        }
    }
    let code = Fault::Budget.code();
    assert!(fault_values(&countdown(measured - 1)).contains(&code), "one step less ends an input at the budget");
    assert!(!fault_values(&countdown(measured)).contains(&code), "the measured budget suffices");
}

/// The state of the countdown in the block itself: `n` in the in field's byte and the sum in byte 2, which
/// starts at 7. The exit overwrites the sum after reading it, which no other input may see.
const LOOP_IN_MEMORY: &str = "    %o = add i64 %b, 1
    %t = add i64 %b, 2
    br loop
loop:
    %n = load i8 %b
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    store i8 %n1, %b
    %s = load i8 %t
    %s1 = add i8 %s, %n
    store i8 %s1, %t
    br loop
out:
    %r = load i8 %t
    store i8 255, %t
    %r1 = xor i8 %r, 1
    store i8 %r1, %o
    ret";

/// The index of the first zero among four bytes, the last always zero: the address is the same constant on
/// every input in each pass.
const SCAN: &str = "    %o = add i64 %b, 4
    br loop(%b, i8 0)
loop(i64 %p, i8 %i):
    %v = load i8 %p
    %done = icmp eq i8 %v, 0
    br %done, out, next
next:
    %p1 = add i64 %p, 1
    %i1 = add i8 %i, 1
    br loop(%p1, %i1)
out:
    store i8 %i, %o
    ret";

/// The passes of a walk through a table in the image's data from the input to 0: the address depends on the input.
const CHASE: &str = "    %x = load i8 %b
    %o = add i64 %b, 1
    br loop(%x, i8 0)
loop(i8 %n, i8 %i):
    %done = icmp eq i8 %n, 0
    br %done, out, next
next:
    %w = zext i8 %n to i64
    %p = add i64 %w, 1026
    %m = load i8 %p
    %i1 = add i8 %i, 1
    br loop(%m, %i1)
out:
    store i8 %i, %o
    ret";

/// Steps 1,000 bytes at a time out of memory until it reads a 1. Only the input 1 finds one, in the first pass;
/// every other input leaves memory in the fourth step of a later pass, whichever budget is left then.
const LEAVE: &str = "    %o = add i64 %b, 1
    br loop(%b, i8 0)
loop(i64 %p, i8 %i):
    %v = load i8 %p
    %done = icmp eq i8 %v, 1
    br %done, out, next
next:
    %p1 = add i64 %p, 1000
    %i1 = add i8 %i, 1
    br loop(%p1, %i1)
out:
    store i8 %i, %o
    ret";

/// The countdown with a longer exit whose first access is outside memory.
const EXIT_OUTSIDE: &str = "    %x = load i8 %b
    br loop(%x)
loop(i8 %n):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    br loop(%n1)
out:
    %far = load i8 -1
    %o = add i64 %b, 1
    %a = add i8 %far, 1
    %c = add i8 %a, 1
    store i8 %c, %o
    ret";

/// Inputs 0 and 1 leave before the loop, by a route whose fifth step reads outside memory; the shortest way
/// through the loop takes five steps, so at that budget only the trace of the leaving route sees the fault.
const EARLY_EXIT_OUTSIDE: &str = "    %x = load i8 %b
    %o = add i64 %b, 1
    %z = icmp ugt i8 %x, 1
    br %z, loop(%x), early
early:
    %e1 = add i8 %x, 1
    %e2 = add i8 %e1, 1
    %e3 = add i8 %e2, 1
    %far = load i8 -1
    ret
loop(i8 %n):
    %done = icmp ult i8 %n, 2
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    br loop(%n1)
out:
    store i8 7, %o
    ret";

/// Inputs 0 and 1 leave before the loop and read outside memory; the address is the same constant on every input
/// that goes on, so a trace of those alone would not see the fault.
const EARLY_EXIT_VARYING: &str = "    %x = load i8 %b
    %o = add i64 %b, 1
    %z = icmp ugt i8 %x, 1
    br %z, loop(%x), early
early:
    %far = select i64 %z, 0, 1048576
    %p = add i64 %b, %far
    %v = load i8 %p
    store i8 %v, %o
    ret
loop(i8 %n):
    %done = icmp ult i8 %n, 2
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    br loop(%n1)
out:
    store i8 7, %o
    ret";

/// The countdown with a load whose address is a constant only because no pass gives `n` more than three bits.
const NARROW_ADDRESS: &str = "    %x = load i8 %b
    %t = add i64 %b, 2
    br loop(%x, i8 0)
loop(i8 %n, i8 %s):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    %high = lshr i8 %n1, 3
    %index = zext i8 %high to i64
    %p = add i64 %t, %index
    %v = load i8 %p
    %s1 = add i8 %s, %v
    br loop(%n1, %s1)
out:
    %o = add i64 %b, 1
    store i8 %s, %o
    ret";

/// The same countdown for the inputs above 1. The others leave early, by a route longer than the way to the load; for
/// the input 0 its address would not be the constant.
const EARLY_EXIT_NARROW_ADDRESS: &str = "    %x = load i8 %b
    %t = add i64 %b, 2
    %z = icmp ugt i8 %x, 1
    br %z, loop(%x, i8 0), early
early:
    %e1 = add i8 %x, 1
    %e2 = add i8 %e1, 1
    %e3 = add i8 %e2, 1
    %e4 = add i8 %e3, 1
    %e5 = add i8 %e4, 1
    %e6 = add i8 %e5, 1
    %e = add i64 %b, 1
    store i8 %e6, %e
    ret
loop(i8 %n, i8 %s):
    %done = icmp ult i8 %n, 2
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    %high = lshr i8 %n1, 3
    %index = zext i8 %high to i64
    %p = add i64 %t, %index
    %v = load i8 %p
    %s1 = add i8 %s, %v
    br loop(%n1, %s1)
out:
    %o = add i64 %b, 1
    store i8 %s, %o
    ret";

/// The same early exit without the read outside memory, and a loop that keeps its sum in the block.
const EARLY_EXIT: &str = "    %x = load i8 %b
    %o = add i64 %b, 1
    %t = add i64 %b, 2
    %z = icmp ugt i8 %x, 1
    br %z, loop, early
early:
    store i8 9, %o
    ret
loop:
    %n = load i8 %b
    %done = icmp ult i8 %n, 2
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    store i8 %n1, %b
    %s = load i8 %t
    %s1 = add i8 %s, %n
    store i8 %s1, %t
    br loop
out:
    %r = load i8 %t
    store i8 %r, %o
    ret";

/// A copied call before a loop of the applied function's own.
const LOOP_AFTER_CALL: &str = "    %x0 = load i8 %b
    %x = call @twice(%x0)
    store i8 %x, %b
    %o = add i64 %b, 1
    br loop(i8 0)
loop(i8 %i):
    %n = load i8 %b
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 2
    store i8 %n1, %b
    %i1 = add i8 %i, 1
    br loop(%i1)
out:
    store i8 %i, %o
    ret";
const TWICE: &str = "func @twice(i8 %x) -> i8 {
entry:
    %y = add i8 %x, %x
    ret %y
}";

/// A loop inside a copied call, with the block read before it and written after.
const LOOP_IN_CALL: &str = "    %x = load i8 %b
    %r = call @triangle(%x)
    %o = add i64 %b, 1
    store i8 %r, %o
    ret";
const TRIANGLE: &str = "func @triangle(i8 %x) -> i8 {
entry:
    br loop(%x, i8 0)
loop(i8 %n, i8 %s):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    %s1 = add i8 %s, %n
    br loop(%n1, %s1)
out:
    ret %s
}";

/// Counts up to 7 with the count in the block: the input 0 runs longest, not the largest input.
const COUNT_UP: &str = "    %o = add i64 %b, 1
    %t = add i64 %b, 2
    br loop
loop:
    %n = load i8 %b
    %done = icmp eq i8 %n, 7
    br %done, out, body
body:
    %n1 = add i8 %n, 1
    store i8 %n1, %b
    %s = load i8 %t
    %s1 = add i8 %s, 3
    store i8 %s1, %t
    br loop
out:
    %r = load i8 %t
    store i8 %r, %o
    ret";

/// The countdown with a division that fails in the pass where `n` is 2.
const DIVIDE: &str = "    %x = load i8 %b
    %o = add i64 %b, 1
    br loop(%x, i8 0)
loop(i8 %n, i8 %s):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %k = sub i8 %n, 2
    %q = udiv i8 12, %k
    %s1 = add i8 %s, %q
    %n1 = sub i8 %n, 1
    br loop(%n1, %s1)
out:
    store i8 %s, %o
    ret";

/// Loops over a block's bytes, and whether saved decisions take them when every input can finish.
fn memory_loops() -> [(&'static str, Case<'static>, bool); 15] {
    // Three input qubits and an output byte, two of the destination qubits in superposition.
    let sum = Case {
        registers: &[3, 8],
        hadamards: &[(1, 0), (1, 1), (1, 2), (2, 0), (3, 4)],
        image: &[0, 0, 7],
        fields: &[(1, 0, 3, 0, IN), (2, 0, 8, 1, OUT)],
        controls: &[],
        body: LOOP_IN_MEMORY,
        helpers: "",
        budget: 1000,
        memory: 4096,
    };
    let controlled = Case {
        registers: &[3, 8, 1],
        hadamards: &[(1, 0), (1, 1), (1, 2), (2, 0), (3, 0), (4, 4)],
        controls: &[(3, 0)],
        ..sum
    };
    let scan = Case {
        registers: &[2, 2, 2, 3],
        hadamards: &[(1, 0), (1, 1), (2, 0), (2, 1), (3, 0), (3, 1), (4, 1), (5, 2)],
        image: &[0; 5],
        fields: &[(1, 0, 2, 0, IN), (2, 0, 2, 1, IN), (3, 0, 2, 2, IN), (4, 0, 3, 4, OUT)],
        body: SCAN,
        ..sum
    };
    let leave = Case {
        registers: &[2, 8],
        hadamards: &[(1, 0), (1, 1), (2, 0)],
        image: &[0, 0],
        fields: &[(1, 0, 2, 0, IN), (2, 0, 8, 1, OUT)],
        body: LEAVE,
        ..sum
    };
    [
        ("sum in memory", sum, true),
        ("sum in memory, controlled", controlled, true),
        ("scan", scan, true),
        ("chase", Case { image: &[0, 0, 0, 3, 5, 6, 2, 1, 0, 4], body: CHASE, ..sum }, false),
        ("leave", leave, false),
        ("exit outside", Case { body: EXIT_OUTSIDE, ..sum }, false),
        ("count up", Case { body: COUNT_UP, ..sum }, true),
        ("divide", Case { body: DIVIDE, ..sum }, false),
        ("early exit", Case { body: EARLY_EXIT, ..sum }, true),
        ("early exit outside", Case { body: EARLY_EXIT_OUTSIDE, ..sum }, false),
        ("early exit varying", Case { body: EARLY_EXIT_VARYING, ..sum }, false),
        ("narrow address", Case { body: NARROW_ADDRESS, ..sum }, true),
        ("early exit, narrow address", Case { body: EARLY_EXIT_NARROW_ADDRESS, ..sum }, true),
        ("loop after a call", Case { body: LOOP_AFTER_CALL, helpers: TWICE, ..sum }, true),
        ("loop in a call", Case { body: LOOP_IN_CALL, helpers: TRIANGLE, ..sum }, true),
    ]
}

/// At every budget up to two past the longest run, a loop that loads and stores gives each input its result or
/// its fault code. The loop is emitted once per pass without guards when its addresses are constants that
/// cannot fault. Automatic mode takes the cheaper of that circuit and the step machine's.
#[test]
fn loops_over_the_private_block_agree_at_every_budget() {
    for (name, mut case, saved) in memory_loops() {
        let longest = agree(&case, ApplyMode::Automatic, name).expect("a step count");
        for budget in 1..=longest + 2 {
            case.budget = budget;
            let context = format!("{name}, budget {budget}");
            for mode in MODES {
                agree(&case, mode, &context);
            }
            let module = case.module();
            let measured = MODES.map(|mode| emitted(&module, mode).2[0].1);
            let [automatic, structured, machine] = measured;
            let costs = measured.map(|circuit| (circuit.gates[2], circuit.scratch));
            assert_eq!(costs[0], costs[1].min(costs[2]), "{context}: {measured:?}");
            if budget >= longest {
                println!("{context}: {automatic:?}, {structured:?}, {machine:?}");
                let construction = structured.construction;
                assert_eq!(
                    matches!(construction, Construction::SavedDecisions { .. }),
                    saved,
                    "{context}: {construction}"
                );
                assert_eq!(construction == machine.construction, !saved, "{context}: {construction}");
            }
        }
    }
}

/// Whatever the budget cuts off, the address stays a constant: the trace of the steps left after the last affordable
/// return keeps the results as narrow as the inputs still running need.
#[test]
fn an_address_constant_only_in_narrow_results_is_saved_at_every_budget() {
    // Three steps lead to the loop and its test takes two; the early exit returns after thirteen steps, and with
    // fewer its inputs are in the trace too.
    for (name, first) in [("narrow address", 5), ("early exit, narrow address", 13)] {
        let (_, mut case, _) = memory_loops().into_iter().find(|(other, ..)| *other == name).expect("a case");
        let longest = agree(&case, ApplyMode::Automatic, name).expect("a step count");
        for budget in first..=longest {
            case.budget = budget;
            let construction = emitted(&case.module(), ApplyMode::Structured).2[0].1.construction;
            let saved = matches!(construction, Construction::SavedDecisions { .. });
            assert!(saved, "{name}, budget {budget}: {construction}");
        }
    }
}

/// A loop with a pass count proved from the program keeps its control gates, in a copied call too.
#[test]
fn a_proved_pass_count_in_a_copied_call_keeps_control_gates() {
    let length = "func @length(i8 %x) -> i8 {
entry:
    %x7 = and i8 %x, 7
    br loop(%x7, i8 0)
loop(i8 %n, i8 %i):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = lshr i8 %n, 1
    %i1 = add i8 %i, 1
    br loop(%n1, %i1)
out:
    ret %i
}";
    // Nothing is stored after the call, so the control gates meet no access.
    let body = "    %x = load i8 %b
    %r = call @length(%x)
    ret";
    let (_, sum, _) = memory_loops()[0];
    let case = Case { body, helpers: length, ..sum };
    agree(&case, ApplyMode::Automatic, "length");
    let construction = emitted(&case.module(), ApplyMode::Structured).2[0].1.construction;
    assert!(matches!(construction, Construction::Controlled { .. }), "{construction}");
}

/// The report counts what the exits' own stores cost. The four exits store `x ^ 1` for a two-qubit `x`, each for one
/// `x`: for `x = 1` that is 0 and takes nothing. The others copy the inverted bit to a fresh wire by X, CNOT, X, each
/// again in the inverse, and the byte then holds two qubit values beside the two of the in field.
#[test]
fn the_memory_report_includes_the_exits_of_a_saved_loop() {
    let body = "    %x = load i8 %b
    %o = add i64 %b, 1
    br loop(%x)
loop(i8 %n):
    %done = icmp eq i8 %n, 0
    br %done, out, body
body:
    %n1 = sub i8 %n, 1
    br loop(%n1)
out:
    %r = xor i8 %x, 1
    store i8 %r, %o
    ret";
    let (_, sum, _) = memory_loops()[0];
    let case = Case {
        registers: &[2, 8],
        hadamards: &[(1, 0), (1, 1)],
        fields: &[(1, 0, 2, 0, IN), (2, 0, 8, 1, OUT)],
        body,
        ..sum
    };
    agree(&case, ApplyMode::Automatic, "exit stores");
    let module = case.module();
    let main = module.function_named("main").expect("main");
    let mut executor = Executor::new(&module, main, &[], Options::default()).expect("start");
    let mut reports = Vec::new();
    executor.run_emitted(&mut GateCompiler::new(ApplyMode::Structured, |_: &str, circuit: &CompiledApply| {
        reports.push((circuit.construction, circuit.memory));
    }));
    assert_eq!(reports, [(Construction::SavedDecisions { decisions: 4 }, MemoryCounts::default())]);
}

/// Each input that leaves memory gets that fault and never the budget's, once its budget reaches the access.
#[test]
fn a_loop_that_leaves_memory_reports_it_at_the_exact_step() {
    let (_, mut case, _) = memory_loops().into_iter().find(|(name, ..)| *name == "leave").expect("a case");
    let longest = agree(&case, ApplyMode::Automatic, "leave").expect("a step count");
    let codes = |case: &Case<'_>| {
        let (_, snapshot, _) = emitted(&case.module(), ApplyMode::Automatic);
        snapshot.quantum.amplitudes.iter().map(|(config, _)| config[2] & 31).collect::<std::collections::BTreeSet<_>>()
    };
    case.budget = longest;
    assert_eq!(codes(&case), [0, Fault::OutOfBounds.code()].into());
    case.budget = longest - 1;
    assert_eq!(codes(&case), [0, Fault::Budget.code()].into());
}

/// Each input selects one ending: a return or a named fault of ordinary code, or a quantum instruction.
const FAULTS: &str = "    %x = load i8 %b
    switch i8 %x, 0: ok, 1: oom, 2: width, 3: handles, 4: range, 5: gate, 6: argument, 7: quantum, \
    8: divide, 9: bounds, default: ok
ok:
    %o = add i64 %b, 1
    store i8 %x, %o
    ret
oom:
    fault out_of_memory
width:
    fault bad_width
handles:
    fault out_of_handles
range:
    fault bad_range
gate:
    fault bad_gate
argument:
    fault bad_argument
quantum:
    %q = qalloc i64 1
    ret
divide:
    %z = sub i8 %x, 8
    %d = udiv i8 %x, %z
    %o2 = add i64 %b, 1
    store i8 %d, %o2
    ret
bounds:
    %far = load i8 -1
    ret";

/// The code `FAULTS` gives input `x`.
fn fault_of(x: u64) -> u64 {
    let code = |fault: Fault| fault.code();
    match x {
        1 => code(Fault::OutOfMemory),
        2 => code(Fault::BadWidth),
        3 => code(Fault::OutOfHandles),
        4 => code(Fault::BadRange),
        5 => code(Fault::BadGate),
        6 => code(Fault::BadArgument),
        7 => code(Fault::QuantumInRegion),
        8 => code(Fault::DivideByZero),
        9 => code(Fault::OutOfBounds),
        _ => 0,
    }
}

#[test]
fn each_input_gets_its_fault_code() {
    // The fault register starts at 0, so the code XORed into it on each configuration is its value there.
    let case = Case {
        registers: &[4, 4],
        hadamards: &[(1, 0), (1, 1), (1, 2), (1, 3)],
        image: &[0, 0],
        fields: &[(1, 0, 4, 0, IN), (2, 0, 4, 1, OUT)],
        controls: &[],
        body: FAULTS,
        helpers: "",
        budget: 50,
        memory: 4096,
    };
    let column = case.fault_handle() as usize - 1;
    for mode in MODES {
        agree(&case, mode, "fault codes");
        let (_, snapshot, _) = emitted(&case.module(), mode);
        assert_eq!(snapshot.quantum.amplitudes.len(), 16, "{mode:?}");
        for (config, _) in &snapshot.quantum.amplitudes {
            let x = config[0];
            assert_eq!(config[column], fault_of(x), "{mode:?}: input {x}");
            let out = if fault_of(x) == 0 { x } else { 0 };
            assert_eq!(config[1], out, "{mode:?}: input {x}");
        }
    }
}

#[test]
fn fault_codes_are_xored_into_qubits_of_unequal_amplitudes() {
    // Two controls, and every fault qubit and the out qubit rotated by its own angle and phase: a code
    // written in place of another, or a fault left out, changes amplitudes.
    let case = Case {
        registers: &[4, 1, 2],
        hadamards: &[(1, 0), (1, 1), (1, 2), (1, 3), (3, 0), (3, 1)],
        image: &[0, 0],
        fields: &[(1, 0, 4, 0, IN), (2, 0, 1, 1, OUT)],
        controls: &[(3, 0), (3, 1)],
        body: FAULTS,
        helpers: "",
        budget: 50,
        memory: 4096,
    };
    let mut prepare = String::from("    ry(0.3) %r2[0]\n    p(0.6) %r2[0]\n");
    for k in 0..5 {
        prepare += &format!("    ry(0.{}) %r4[{k}]\n    p(0.{}) %r4[{k}]\n", k + 2, k + 3);
    }
    let text = case.text().replace("    %fa = faddr", &(prepare + "    %fa = faddr"));
    let module = load(&text).expect("module");
    let (expected, before, _) = direct(&module);
    assert_eq!(expected, Outcome::Returned(Some(0)));
    assert_eq!(before.quantum.amplitudes.len(), 4096);
    for mode in MODES {
        let (actual, after, _) = emitted(&module, mode);
        assert_eq!(actual, expected, "{mode:?}");
        assert_eq!(after.quantum.amplitudes, before.quantum.amplitudes, "{mode:?}");
    }
}

#[test]
fn placement_and_setup_failures_give_their_codes_on_every_input() {
    // A block that cannot be placed gives out_of_memory; one placed so low that the applied frame does
    // not fit below it gives stack_overflow; above that the function runs. The sizes sweep the boundaries.
    let mut endings = std::collections::BTreeSet::new();
    for size in (1700..2100).step_by(8).chain([4096, 1 << 20]) {
        let image = vec![0u8; size];
        let case = Case {
            registers: &[3, 3],
            hadamards: &[(1, 0), (1, 1), (1, 2), (3, 0)],
            image: &image,
            fields: &[(1, 0, 3, 0, IN), (2, 0, 3, 1, OUT)],
            controls: &[],
            body: AFFINE,
            helpers: "",
            budget: 100,
            memory: 4096,
        };
        let module = case.module();
        let (outcome, _, _) = direct(&module);
        if outcome != Outcome::Returned(Some(0)) {
            // An image outside memory is the check's bad_argument, before any placement.
            assert_eq!(outcome, Outcome::Faulted(Fault::BadArgument), "size {size}");
        } else {
            endings.extend(fault_values(&case));
        }
        for mode in MODES {
            agree(&case, mode, &format!("size {size}"));
        }
    }
    for fault in [Fault::OutOfMemory, Fault::StackOverflow] {
        let code = fault.code();
        assert!(endings.contains(&code) || endings.contains(&(code ^ 1)), "{fault:?} in {endings:?}");
    }
    assert!(endings.contains(&0) || endings.contains(&1), "some placements run: {endings:?}");
}

#[test]
fn a_failing_check_is_the_same_fault_before_anything_changes() {
    // Overlapping field bytes, an out qubit that is also an in qubit, a control on an out qubit.
    for fields in [
        &[(1, 0, 3, 0, IN), (2, 0, 3, 0, OUT)][..],
        &[(1, 0, 3, 0, IN), (1, 0, 3, 1, OUT)][..],
        &[(1, 0, 3, 0, IN), (2, 0, 3, 1, OUT), (9, 0, 1, 2, IN)][..],
    ] {
        let mut case = affine(&[], ALL_AFFINE);
        case.fields = fields;
        let (outcome, _, _) = direct(&case.module());
        assert_eq!(outcome, Outcome::Faulted(Fault::BadArgument));
        agree(&case, ApplyMode::Automatic, "a failing field check");
    }
    let mut case = affine(&[(2, 0)], ALL_AFFINE);
    case.fields = &[(1, 0, 3, 0, IN), (2, 0, 3, 1, OUT)];
    assert_eq!(direct(&case.module()).0, Outcome::Faulted(Fault::BadArgument));
    agree(&case, ApplyMode::Automatic, "a control on an out qubit");
}

/// Out = in XOR the image's word at 16, over 72 qubits (nine bytes), and a three-qubit out field that the
/// function writes with high bits set (reduced to its width).
const WIDE: &str = "    %lo = load i64 %b
    %b8 = add i64 %b, 8
    %hi = load i8 %b8
    %k16 = add i64 %b, 16
    %klo = load i64 %k16
    %k24 = add i64 %b, 24
    %khi = load i8 %k24
    %olo = xor i64 %lo, %klo
    %ohi = xor i8 %hi, %khi
    %o32 = add i64 %b, 32
    store i64 %olo, %o32
    %o40 = add i64 %b, 40
    store i8 %ohi, %o40
    %small = or i8 %hi, 248
    %o48 = add i64 %b, 48
    store i8 %small, %o48
    ret";

#[test]
fn fields_wider_than_64_qubits_and_partial_bytes() {
    let mut image = vec![0u8; 56];
    image[16..25].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 0x81]);
    // Every one of the 72 input positions on its own, with a qubit of the small out field and a fault qubit in
    // superposition. The wide out field starts at 0, so its matching out qubit ends as the input qubit XOR
    // the image's bit there: the two configurations of the input qubit give out qubits of opposite values,
    // and a missing flip shows on one of them (an out qubit in an equal superposition would hide it).
    for bit in 0..72 {
        let hadamards = [(1, bit), (3, bit % 3), (4, bit % 5)];
        let case = Case {
            registers: &[72, 72, 3],
            hadamards: &hadamards,
            image: &image,
            fields: &[(1, 0, 72, 0, IN), (2, 0, 72, 32, OUT), (3, 0, 3, 48, OUT)],
            controls: &[],
            body: WIDE,
            helpers: "",
            budget: 40,
            memory: 4096,
        };
        for mode in MODES {
            agree(&case, mode, &format!("wide fields, input qubit {bit}"));
        }
    }
}

/// Two in fields over overlapping qubits of one register (bits 0..4 at byte 0, bits 2..6 at byte 1), out
/// fields in two registers: their sum at byte 2, their product's low bits at byte 3.
const SHARED: &str = "    %a = load i8 %b
    %b1 = add i64 %b, 1
    %c = load i8 %b1
    %s = add i8 %a, %c
    %p = mul i8 %a, %c
    %b2 = add i64 %b, 2
    store i8 %s, %b2
    %b3 = add i64 %b, 3
    store i8 %p, %b3
    ret";

#[test]
fn several_fields_with_shared_in_qubits() {
    let case = Case {
        registers: &[6, 5, 3],
        hadamards: &[(1, 0), (1, 1), (1, 2), (1, 3), (1, 4), (1, 5), (2, 4), (3, 1), (4, 0)],
        image: &[0, 0, 0, 0],
        fields: &[(1, 0, 4, 0, IN), (1, 2, 4, 1, IN), (2, 0, 5, 2, OUT), (3, 0, 3, 3, OUT)],
        controls: &[(1, 5)],
        body: SHARED,
        helpers: "",
        budget: 30,
        memory: 4096,
    };
    for mode in MODES {
        agree(&case, mode, "shared in qubits");
    }
}

const POWMOD: &str = "func @powmod(i64 %base, i64 %exponent, i64 %modulus) -> i64 {
entry:
    %tobool.not7 = icmp eq i64 %exponent, 0
    br %tobool.not7, for.end(i64 1), for.body(i64 1, %base, %exponent)
for.body(i64 %result.010, i64 %base.addr.09, i64 %exponent.addr.08):
    %and = and i64 %exponent.addr.08, 1
    %tobool1.not = icmp eq i64 %and, 0
    br %tobool1.not, for.inc(%result.010), if.then
if.then:
    %mul = mul i64 %result.010, %base.addr.09
    %rem = urem i64 %mul, %modulus
    br for.inc(%rem)
for.inc(i64 %result.1):
    %shr = lshr i64 %exponent.addr.08, 1
    %mul2 = mul i64 %base.addr.09, %base.addr.09
    %rem3 = urem i64 %mul2, %modulus
    %tobool.not = icmp ult i64 %exponent.addr.08, 2
    br %tobool.not, for.end(%result.1), for.body(%result.1, %rem3, %shr)
for.end(i64 %result.0.lcssa):
    ret %result.0.lcssa
}";

/// Shor for 15's `modexp` (`examples/shor.c`): the block `{base, modulus, exponent, residue}` of
/// four `u64`, the exponent register (8 qubits) in, the residue register (8 qubits) out.
const MODEXP: &str = "    %base = load i64 %b
    %b8 = add i64 %b, 8
    %modulus = load i64 %b8
    %b16 = add i64 %b, 16
    %exponent = load i64 %b16
    %r = call @powmod(%base, %exponent, %modulus)
    %b24 = add i64 %b, 24
    store i64 %r, %b24
    ret";

fn shor(budget: u64) -> Case<'static> {
    Case {
        registers: &[8, 8],
        hadamards: &[(1, 0), (1, 1), (1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7)],
        image: &[7, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        fields: &[(1, 0, 8, 16, IN), (2, 0, 8, 24, OUT)],
        controls: &[],
        body: MODEXP,
        helpers: POWMOD,
        budget,
        memory: 65552,
    }
}

/// The register form's circuit for the same `powmod`: the fixture `apply @entry.apply(%exponent)`.
fn register_form() -> Measured {
    let module = load(include_str!("fixtures/shor_powmod_15.bn")).expect("fixture");
    let (_, _, compiled) = emitted_from(&module, "entry", ApplyMode::Automatic);
    compiled.into_iter().find(|(name, _)| name == "entry.apply").expect("the oracle").1
}

#[test]
fn shor_for_15_costs_what_the_register_form_costs() {
    let measured = agree(&shor(1000), ApplyMode::Automatic, "measuring Shor").expect("a step count");
    let mut block = None;
    for budget in [measured - 1, measured, measured + 1] {
        agree(&shor(budget), ApplyMode::Automatic, &format!("Shor, budget {budget}"));
        let (_, _, compiled) = emitted(&shor(budget).module(), ApplyMode::Automatic);
        let cost = compiled[0].1;
        println!("| Shor 15 block | budget {budget} | {:?} | scratch {} |", cost.gates, cost.scratch);
        if budget == measured {
            block = Some(cost);
        }
    }
    let register = register_form();
    let block = block.expect("measured");
    println!("| Shor 15 registers | {:?} | scratch {} |", register.gates, register.scratch);
    assert_eq!(register.gates[2], 1_388, "the register form's Toffolis");
    assert_eq!(block.gates[2], register.gates[2], "Toffolis");
    assert_eq!(block.scratch, register.scratch, "scratch");
}

/// The result is stored before a qubit-dependent choice between a return and a fault, with no memory access
/// after it: control gates, whose return reads the out field as the memory holds it at the choice.
const STORE_THEN_CHOOSE: &str = "    %x = load i8 %b
    %y = mul i8 %x, 5
    %o = add i64 %b, 1
    store i8 %y, %o
    %odd = and i8 %x, 1
    %wide = icmp ugt i8 %x, 5
    br %wide, high, low
high:
    %t = icmp eq i8 %odd, 1
    br %t, bad, done
low:
    ret
bad:
    fault bad_argument
done:
    ret";

#[test]
fn a_return_under_control_gates_reads_the_out_fields() {
    let case = Case {
        registers: &[3, 4],
        hadamards: &[(1, 0), (1, 1), (1, 2), (2, 3), (3, 2)],
        image: &[0, 0],
        fields: &[(1, 0, 3, 0, IN), (2, 0, 4, 1, OUT)],
        controls: &[],
        body: STORE_THEN_CHOOSE,
        helpers: "",
        budget: 20,
        memory: 4096,
    };
    for mode in MODES {
        agree(&case, mode, "store, then choose");
    }
    let (_, _, compiled) = emitted(&case.module(), ApplyMode::Structured);
    assert!(matches!(compiled[0].1.construction, Construction::Controlled { .. }), "{:?}", compiled[0].1);
}

/// Shor's block with a 129-qubit out field: `powmod` returns 257 for exponent 0 and the function writes the
/// result's low byte at byte 24 and its second byte at byte 40, the out field's bit 128. Only exponent 0 sets
/// that bit; the in-place proof's check of that exit compares every bit (bit 128 was once dropped).
#[test]
fn a_result_wider_than_128_qubits_keeps_its_high_bits() {
    let mut image = shor(110).image.to_vec();
    image.resize(41, 0);
    let powmod = POWMOD.replace("for.end(i64 1)", "for.end(i64 257)");
    let body = MODEXP.replace(
        "store i64 %r, %b24",
        "%low = trunc i64 %r to i8
    store i8 %low, %b24
    %high = lshr i64 %r, 8
    %highbyte = trunc i64 %high to i8
    %end = add i64 %b, 40
    store i8 %highbyte, %end",
    );
    let case = Case {
        registers: &[8, 129],
        image: &image,
        fields: &[(1, 0, 8, 16, IN), (2, 0, 129, 24, OUT)],
        body: &body,
        helpers: &powmod,
        ..shor(110)
    };
    agree(&case, ApplyMode::Automatic, "a 129-qubit result");
    let (_, snapshot, _) = emitted(&case.module(), ApplyMode::Automatic);
    let zero = snapshot.quantum.amplitudes.iter().find(|(config, _)| config[0] == 0).expect("exponent 0");
    assert_eq!(&zero.0[1..4], &[1, 0, 1], "exponent 0: bits 0 and 128 of the result");
}

/// An out field on bit 5 of a six-qubit fault register is a result, not a fault: the gate path counts a
/// fault only where one of the five qubits of the code changes, as the direct evaluation does.
#[test]
fn an_out_field_beside_the_fault_code_is_no_fault() {
    let case = Case {
        registers: &[],
        hadamards: &[],
        image: &[1],
        fields: &[(1, 5, 1, 0, OUT)],
        controls: &[],
        body: "    ret",
        helpers: "",
        budget: 1,
        memory: 4096,
    };
    let module = load(&case.text().replace("qalloc i64 5", "qalloc i64 6")).expect("module");
    let main = module.function_named("main").expect("main");
    for mode in [None, Some(ApplyMode::Automatic), Some(ApplyMode::StepMachine)] {
        let mut executor = Executor::new(&module, main, &[], Options::default()).expect("start");
        let outcome = match mode {
            None => executor.run(),
            Some(mode) => executor.run_emitted(&mut GateCompiler::quiet(mode)),
        };
        assert_eq!(outcome, Outcome::Returned(Some(0)), "{mode:?}");
        assert_eq!(executor.snapshot().quantum.amplitudes[0].0, [32], "{mode:?}");
        assert_eq!(executor.stats().region_faults, 0, "{mode:?}");
    }
}

/// A target the planner cannot copy (it calls itself) is not planned when the result is known without a
/// step of it: no placement (code 19), a frame that does not fit (3), or a budget of 0 (code 1).
#[test]
fn a_known_result_precedes_planning() {
    let recursive = "    call @f(%b)\n    ret";
    let case = |image: &'static [u8], budget| Case {
        registers: &[],
        hadamards: &[],
        image,
        fields: &[],
        controls: &[],
        body: recursive,
        helpers: "",
        budget,
        memory: 4096,
    };
    static LARGE: [u8; 3072] = [0; 3072];
    // A static byte at 3,500 leaves no room for 3,072 bytes below the stack.
    let placement = case(&LARGE, 1).text().replace("applied func", "data 3500 = i8 1\napplied func");
    for (text, code) in [(placement, Fault::OutOfMemory.code()), (case(&[0], 0).text(), Fault::Budget.code())] {
        let module = load(&text).expect("module");
        let (expected, before, _) = direct(&module);
        assert_eq!(expected, Outcome::Returned(Some(0)));
        assert_eq!(before.quantum.amplitudes[0].0, [code]);
        for mode in MODES {
            let (actual, after, _) = emitted(&module, mode);
            assert_eq!(actual, expected, "{mode:?}");
            assert_eq!(after.quantum.amplitudes, before.quantum.amplitudes, "{mode:?}");
        }
    }
}

/// The library's scalar adapter (`bq_w1` of `front/include/bq.h`): the function to apply is a pointer in the
/// image, loaded first and called through `call_indirect`. Other functions of the same type stand beside it, a
/// recursive one and many larger than the copy planner's allowance together: only the image's pointer can be
/// the target, because a load in the applied function's entry block before any store or call reads the image.
#[test]
fn a_function_pointer_in_the_image_is_one_call() {
    let mut helpers = String::from(
        "func @negate(i64 %a) -> i64 {\nentry:\n    %z = icmp eq i64 %a, 0\n    %r = zext i1 %z to i64\n    ret %r\n}
func @recursive(i64 %a) -> i64 {\nentry:\n    %n = call @recursive(%a)\n    ret %n\n}\n",
    );
    for k in 0..64 {
        helpers += &format!("func @other{k}(i64 %a) -> i64 {{\nentry:\n");
        for i in 0..300 {
            helpers += &format!("    %v{i} = add i64 %a, {i}\n");
        }
        helpers += "    ret %v299\n}\n";
    }
    let body = "    %g = load i64 %b
    %a0 = add i64 %b, 8
    %x = load i64 %a0
    %r = call_indirect fn(i64) -> i64 %g(%x)
    %out = add i64 %b, 16
    store i64 %r, %out
    ret";
    let text_with = |image: &[u8]| {
        Case {
            registers: &[1, 1],
            hadamards: &[(1, 0), (2, 0), (3, 1)],
            image,
            fields: &[(1, 0, 1, 8, IN), (2, 0, 1, 16, OUT)],
            controls: &[],
            body,
            helpers: &helpers,
            budget: 20,
            memory: 4096,
        }
        .text()
    };
    // The image holds the address of @negate (a function's index plus 1).
    let address = load(&text_with(&[0; 24])).expect("module").function_named("negate").expect("negate").address();
    let mut image = vec![0u8; 24];
    image[..8].copy_from_slice(&address.to_le_bytes());
    let module = load(&text_with(&image)).expect("module");
    let (expected, before, _) = direct(&module);
    assert_eq!(expected, Outcome::Returned(Some(0)));
    for mode in MODES {
        let (actual, after, compiled) = emitted(&module, mode);
        assert_eq!(actual, expected, "{mode:?}");
        assert_eq!(after.quantum.amplitudes, before.quantum.amplitudes, "{mode:?}");
        assert_eq!(compiled.len(), 1, "{mode:?}");
    }
}

/// A function pointer loaded after a jump is not one the planner knows (the entry-block rule covers loads before
/// any jump, store or call). With a recursive function of the pointer's type beside it, the calls are copied
/// where execution reaches them.
#[test]
fn a_pointer_loaded_after_a_jump_calls_its_function() {
    let identity = load(
        &Case {
            registers: &[8],
            hadamards: &[],
            image: &[0; 9],
            fields: &[(1, 0, 8, 8, OUT)],
            controls: &[],
            body: "    ret",
            helpers: "func @identity(i64 %a) -> i64 {\nentry:\n    ret %a\n}",
            budget: 12,
            memory: 4096,
        }
        .text(),
    )
    .expect("module")
    .function_named("identity")
    .expect("identity")
    .address();
    let mut image = vec![0u8; 9];
    image[..8].copy_from_slice(&identity.to_le_bytes());
    let helpers = "func @identity(i64 %a) -> i64 {\nentry:\n    ret %a\n}
func @recursive(i64 %a) -> i64 {\nentry:\n    %n = call @recursive(%a)\n    ret %n\n}";
    let load_and_call = "    %p = load i64 %b
    %v = call_indirect fn(i64) -> i64 %p(i64 7)
    %o = add i64 %b, 8
    %byte = trunc i64 %v to i8
    store i8 %byte, %o
    ret";
    for prefix in ["", "    br read\nread:\n"] {
        let body = format!("{prefix}{load_and_call}");
        let case = Case {
            registers: &[8],
            hadamards: &[],
            image: &image,
            fields: &[(1, 0, 8, 8, OUT)],
            controls: &[],
            body: &body,
            helpers,
            budget: 12,
            memory: 4096,
        };
        let module = case.module();
        let (expected, before, _) = direct(&module);
        assert_eq!(before.quantum.amplitudes[0].0[0], 7, "{prefix:?}");
        for mode in MODES {
            let (actual, after, _) = emitted(&module, mode);
            assert_eq!(actual, expected, "{prefix:?}, {mode:?}");
            assert_eq!(after.quantum.amplitudes, before.quantum.amplitudes, "{prefix:?}, {mode:?}");
        }
    }
}

/// The compiler's own interface checks: an unmarked function, and a control wire with no successor, are
/// refused by name, not compiled or a panic.
#[test]
fn the_compiler_refuses_an_unmarked_target_and_a_control_at_the_last_wire() {
    use bennett_emit::{ApplyError, ApplyMemory, BlockApplyInput, compile_block_apply};
    let held = Default::default();
    let bytes = [0u8; 128];
    for (text, controls, scratch_start) in [
        ("memory 128\nfunc @f(i64 %b) {\nentry:\n    ret\n}\n", &[][..], 5),
        ("memory 128\napplied func @f(i64 %b) {\nentry:\n    ret\n}\n", &[u64::MAX][..], u64::MAX),
    ] {
        let module = load(text).expect("module");
        let input = BlockApplyInput {
            module: &module,
            callee: module.function_named("f").expect("f"),
            base: 64,
            size: 1,
            ins: &[],
            outs: &[],
            controls,
            fault: 0..5,
            budget: 1,
            entry_fault: None,
            stack_available: 32,
            memory: ApplyMemory::new(&bytes, &held),
            scratch_start,
        };
        assert_eq!(compile_block_apply(input).map(|_| ()), Err(ApplyError::Interface), "{text}");
    }
}

#[path = "support/address_limit.rs"]
mod address_limit;

/// A result known before any step (a budget of 0, a failed setup) builds nothing for the in fields: with one
/// in field over every bit of a 512 KiB block, 4,194,304 qubits, the circuit is the code's X gates alone, under
/// the address-space limit (once, every input qubit took a symbolic bit and a wire number first).
#[test]
fn a_known_result_builds_nothing_for_a_wide_input() {
    address_limit::under_address_limit("a_known_result_builds_nothing_for_a_wide_input", || {
        use bennett_emit::{ApplyMemory, BlockApplyInput, BlockField, compile_block_apply};
        let size = address_limit::WIDE_IMAGE_BYTES;
        let module =
            load(&format!("memory {size}\napplied func @f(i64 %b) {{\nentry:\n    ret\n}}\n")).expect("module");
        let bytes = vec![0; size as usize];
        let held = Default::default();
        let bits = 8 * bytes.len() as u64;
        let fields = [BlockField { wires: 0..bits, address: 0 }];
        for (budget, entry_fault, code) in
            [(0, None, Fault::Budget), (5, Some(Fault::StackOverflow), Fault::StackOverflow)]
        {
            let input = BlockApplyInput {
                module: &module,
                callee: module.function_named("f").expect("f"),
                base: 0,
                size: bytes.len() as u64,
                ins: &fields,
                outs: &[],
                controls: &[],
                fault: bits..bits + 5,
                budget,
                entry_fault,
                stack_available: 0,
                memory: ApplyMemory::new(&bytes, &held),
                scratch_start: bits + 5,
            };
            let circuit = compile_block_apply(input).expect("compiled");
            // The scratch lifetime around one X per set bit of the code.
            assert_eq!(circuit.block.ops().len(), 2 + code.code().count_ones() as usize, "{code:?}");
        }
    });
}

/// A block of 512 KiB that the function never reads costs no host memory per byte: the image stays in the
/// device's memory and only the in fields' bytes become symbolic (once, every byte of the image took eight
/// symbolic bits, 575 MB for this program). The address-space limit excludes that expansion.
#[test]
fn an_unread_image_costs_no_memory_per_byte() {
    address_limit::under_address_limit("an_unread_image_costs_no_memory_per_byte", || {
        let case = Case {
            registers: &[1, 1],
            hadamards: &[(1, 0)],
            image: &[0],
            fields: &[(1, 0, 1, 0, IN), (2, 0, 1, 1, OUT)],
            controls: &[],
            body: "    ret",
            helpers: "",
            budget: 1,
            memory: 1 << 20,
        };
        let text = case.text().replace("image(1024, 1)", &format!("image(1024, {})", address_limit::WIDE_IMAGE_BYTES));
        let module = load(&text).expect("module");
        let (outcome, _, _) = emitted(&module, ApplyMode::Automatic);
        assert_eq!(outcome, Outcome::Returned(Some(0)));
    });
}

/// Shor for 15's `modexp` as clang -O2 compiles `examples/shor.c`: `powmod` inlined, so the loop is the
/// applied function's own and its exit stores the residue into the block before the return.
const MODEXP_INLINED: &str = "    %exponent = add i64 %b, 16
    %v = load i64 %exponent
    %modulus = add i64 %b, 8
    %v.1 = load i64 %modulus
    %tobool.not7.i = icmp eq i64 %v, 0
    br %tobool.not7.i, powmod.exit(i64 1), for.body.i.preheader
for.body.i.preheader:
    %v.2 = load i64 %b
    br for.body.i(i64 1, %v.2, %v)
for.body.i(i64 %result.010.i, i64 %base.addr.09.i, i64 %exponent.addr.08.i):
    %and.i = and i64 %exponent.addr.08.i, 1
    %tobool1.not.i = icmp eq i64 %and.i, 0
    br %tobool1.not.i, for.inc.i(%result.010.i), if.then.i
if.then.i:
    %mul.i = mul i64 %base.addr.09.i, %result.010.i
    %rem.i = urem i64 %mul.i, %v.1
    br for.inc.i(%rem.i)
for.inc.i(i64 %result.1.i):
    %shr.i = lshr i64 %exponent.addr.08.i, 1
    %mul2.i = mul i64 %base.addr.09.i, %base.addr.09.i
    %rem3.i = urem i64 %mul2.i, %v.1
    %tobool.not.i = icmp ult i64 %exponent.addr.08.i, 2
    br %tobool.not.i, powmod.exit(%result.1.i), for.body.i(%result.1.i, %rem3.i, %shr.i)
powmod.exit(i64 %result.0.lcssa.i):
    %residue = add i64 %b, 24
    store i64 %result.0.lcssa.i, %residue
    ret";

#[test]
fn shor_for_15_inlined_uses_the_in_place_circuit_at_its_measured_budget() {
    let case = |budget| Case { body: MODEXP_INLINED, helpers: "", ..shor(budget) };
    let measured = direct(&case(1000).module()).2.expect("a step count");
    assert_eq!(measured, 99);
    for budget in [measured - 1, measured, 100] {
        let case = case(budget);
        agree(&case, ApplyMode::Automatic, &format!("inlined Shor, budget {budget}"));
        let (_, state, compiled) = emitted(&case.module(), ApplyMode::Automatic);
        let cost = compiled[0].1;
        let faults = state
            .quantum
            .amplitudes
            .iter()
            .filter_map(|(values, _)| (values[2] != 0).then_some((values[0], values[2])))
            .collect::<Vec<_>>();
        if budget == measured - 1 {
            assert_eq!(faults, [(255, Fault::Budget.code())]);
            assert!(!matches!(cost.construction, Construction::ModularInPlace { .. }));
        } else {
            assert!(faults.is_empty());
            assert_eq!(cost.construction, Construction::ModularInPlace { passes: 8 });
            assert_eq!((cost.gates, cost.scratch), ([962, 3400, 1388], 16));
            if budget == measured {
                println!(
                    "| Shor 15 inlined block | budget {budget} | {:?} | scratch {} | {} |",
                    cost.gates, cost.scratch, cost.construction
                );
            }
        }
    }
}

const MOD5_LOOP: &str = r#"    %exp = load i2 %b
    %modptr = add i64 %b, 1
    %modulus = load i8 %modptr
    br loop(i8 1, i8 2, %exp)
loop(i8 %r, i8 %a, i2 %e):
    %empty = icmp eq i2 %e, 0
    br %empty, exit(%r), test
test:
    %odd = trunc i2 %e to i1
    br %odd, product, next(%r)
product:
    %full = mul i8 %r, %a
    %updated = urem i8 %full, %modulus
    br next(%updated)
next(i8 %residue):
    %square = mul i8 %a, %a
    %a1 = urem i8 %square, %modulus
    %e1 = lshr i2 %e, 1
    br loop(%residue, %a1, %e1)
exit(i8 %out):
    %outptr = add i64 %b, 2
    store i8 %out, %outptr
    ret"#;

fn mod5(body: &str) -> Case<'_> {
    Case {
        registers: &[2, 4],
        hadamards: &[(1, 0), (1, 1)],
        image: &[0, 5, 0, 0],
        fields: &[(1, 0, 2, 0, IN), (2, 0, 4, 2, OUT)],
        controls: &[],
        body,
        helpers: "",
        budget: 40,
        memory: 8192,
    }
}

fn mod5_outputs(case: &Case<'_>) -> (Measured, Vec<(u64, u64)>) {
    agree(case, ApplyMode::Automatic, "modular recurrence");
    agree(case, ApplyMode::Structured, "modular recurrence");
    let (_, state, compiled) = emitted(&case.module(), ApplyMode::Structured);
    let rows = state.quantum.amplitudes.iter().map(|(regs, _)| (regs[0], regs[1])).collect();
    (compiled[0].1, rows)
}

#[test]
fn modular_constructions_agree_with_direct_evaluation_for_every_input() {
    let even = MOD5_LOOP.replace("br %odd, product, next(%r)", "br %odd, next(%r), product");
    let controlled = Case {
        registers: &[3, 4],
        hadamards: &[(1, 0), (1, 1), (1, 2)],
        image: &[0, 0],
        fields: &[(1, 0, 3, 0, IN), (2, 0, 4, 1, OUT)],
        body: STORE_THEN_CHOOSE,
        ..mod5(MOD5_LOOP)
    };
    let register_shor = load(&format!(
        "{}\n{}",
        include_str!("fixtures/shor_powmod_15_inlined.bn"),
        r#"func @main() -> i64 {
entry:
    %exponent = qalloc 8
    %residue = qalloc 8
    %fault = qalloc 5
    h %exponent[0]
    h %exponent[1]
    h %exponent[2]
    h %exponent[3]
    h %exponent[4]
    h %exponent[5]
    h %exponent[6]
    h %exponent[7]
    apply @oracle(%exponent) -> %residue, %fault budget 100
    ret 0
}"#
    ))
    .expect("optimized register oracle");
    let block_shor = Case { body: MODEXP_INLINED, helpers: "", ..shor(99) };
    let fixtures = [
        (mod5(MOD5_LOOP).module(), 4, Construction::ModularInPlace { passes: 2 }),
        (mod5(&even).module(), 4, Construction::ModularInPlace { passes: 2 }),
        (controlled.module(), 8, Construction::Controlled { proved_passes: 0 }),
        (block_shor.module(), 256, Construction::ModularInPlace { passes: 8 }),
        (register_shor, 256, Construction::ModularInPlace { passes: 8 }),
    ];
    for (module, input_count, structured) in fixtures {
        let (expected, direct, _) = direct(&module);
        assert_eq!(expected, Outcome::Returned(Some(0)));
        assert_eq!(direct.quantum.amplitudes.len(), input_count);
        for mode in MODES {
            let (actual, emitted, compiled) = emitted(&module, mode);
            assert_eq!(actual, expected, "{input_count} inputs, {mode:?}");
            assert_eq!(emitted.classical, direct.classical);
            assert_eq!(emitted.quantum.wires, direct.quantum.wires);
            assert_eq!(emitted.quantum.amplitudes, direct.quantum.amplitudes);
            let construction = compiled[0].1.construction;
            match mode {
                ApplyMode::Automatic => {}
                ApplyMode::Structured => assert_eq!(construction, structured),
                ApplyMode::StepMachine | ApplyMode::OnReach => {
                    assert!(matches!(construction, Construction::StepMachine { .. }))
                }
            }
        }
    }
}

#[test]
fn modular_reduction_rejects_a_stale_residue() {
    let body = r#"    %exp = load i3 %b
    %modptr = add i64 %b, 1
    %modulus = load i8 %modptr
    %seven = icmp eq i3 %exp, 7
    br %seven, three, loop(i8 1, i8 2, %exp)
three:
    %first = mul i8 1, 2
    %r1 = urem i8 %first, %modulus
    %square0 = mul i8 2, 2
    %a1s = urem i8 %square0, %modulus
    %square1 = mul i8 %a1s, %a1s
    %a2s = urem i8 %square1, %modulus
    %p1 = mul i8 %r1, %a1s
    %p2 = mul i8 %r1, %a2s
    %r2 = urem i8 %p1, %modulus
    %r3 = urem i8 %p2, %modulus
    %square2 = mul i8 %a2s, %a2s
    %a3s = urem i8 %square2, %modulus
    %e1s = lshr i3 %exp, 1
    %e2s = lshr i3 %e1s, 1
    %e3s = lshr i3 %e2s, 1
    br exit(%r3)
loop(i8 %r, i8 %a, i3 %e):
    %empty = icmp eq i3 %e, 0
    br %empty, exit(%r), test
test:
    %odd = trunc i3 %e to i1
    br %odd, product, next(%r)
product:
    %full = mul i8 %r, %a
    %updated = urem i8 %full, %modulus
    br next(%updated)
next(i8 %residue):
    %square = mul i8 %a, %a
    %a1 = urem i8 %square, %modulus
    %e1 = lshr i3 %e, 1
    br loop(%residue, %a1, %e1)
exit(i8 %out):
    %outptr = add i64 %b, 2
    store i8 %out, %outptr
    ret"#;
    let case = Case {
        registers: &[3, 4],
        hadamards: &[(1, 0), (1, 1), (1, 2)],
        fields: &[(1, 0, 3, 0, IN), (2, 0, 4, 2, OUT)],
        image: &[0, 7, 0, 0],
        budget: 64,
        ..mod5(body)
    };
    let (cost, outputs) = mod5_outputs(&case);
    assert!(!matches!(cost.construction, Construction::ModularInPlace { .. }));
    assert_eq!(outputs, [(0, 1), (1, 2), (2, 4), (3, 1), (4, 2), (5, 4), (6, 1), (7, 4)]);

    let chained = body.replace(
        "    %p2 = mul i8 %r1, %a2s\n    %r2 = urem i8 %p1, %modulus",
        "    %r2 = urem i8 %p1, %modulus\n    %p2 = mul i8 %r2, %a2s",
    );
    let (cost, outputs) = mod5_outputs(&Case { body: &chained, ..case });
    assert_eq!(cost.construction, Construction::ModularInPlace { passes: 3 });
    assert_eq!(outputs[7], (7, 2));
}

#[test]
fn even_update_requires_a_reached_stage() {
    let body = MOD5_LOOP.replace("br %odd, product, next(%r)", "br %odd, next(%r), product");
    let (cost, outputs) = mod5_outputs(&mod5(&body));
    assert_eq!(cost.construction, Construction::ModularInPlace { passes: 2 });
    assert_eq!(outputs, [(0, 1), (1, 1), (2, 2), (3, 1)]);
}

#[test]
fn in_place_proof_checks_every_declared_output_bit() {
    for stored in [false, true] {
        let body = if stored {
            MOD5_LOOP.replace(
                "    ret",
                "    %second = add i64 %b, 3
    store i8 1, %second
    ret",
            )
        } else {
            MOD5_LOOP.to_owned()
        };
        let fields = [(1, 0, 2, 0, IN), (2, 0, 4, 2, OUT), (2, 4, 1, 3, OUT)];
        let case = Case { registers: &[2, 5], image: &[0, 5, 0, u8::from(!stored)], fields: &fields, ..mod5(&body) };
        let (cost, outputs) = mod5_outputs(&case);
        assert!(!matches!(cost.construction, Construction::ModularInPlace { .. }));
        assert_eq!(outputs, [(0, 17), (1, 18), (2, 20), (3, 19)]);
    }
}

#[test]
fn in_place_proof_joins_split_entries_and_two_updates_per_iteration() {
    let split = MOD5_LOOP.replacen(
        "    br loop(i8 1, i8 2, %exp)",
        "    %choose = trunc i2 %exp to i1
    br %choose, left, right
left:
    br loop(i8 1, i8 2, %exp)
right:
    br loop(i8 1, i8 2, %exp)",
        1,
    );
    let unrolled = MOD5_LOOP.replace(
        "    br loop(%residue, %a1, %e1)",
        r#"    %finished = icmp eq i2 %e1, 0
    br %finished, exit(%residue), second
second:
    %odd2 = trunc i2 %e1 to i1
    br %odd2, product2, next2(%residue)
product2:
    %full2 = mul i8 %residue, %a1
    %updated2 = urem i8 %full2, %modulus
    br next2(%updated2)
next2(i8 %residue2):
    %square2 = mul i8 %a1, %a1
    %a2 = urem i8 %square2, %modulus
    %e2 = lshr i2 %e, 2
    br loop(%residue2, %a2, %e2)"#,
    );
    for body in [MOD5_LOOP, &split, &unrolled] {
        let (cost, outputs) = mod5_outputs(&mod5(body));
        assert_eq!(cost.construction, Construction::ModularInPlace { passes: 2 });
        assert_eq!(outputs, [(0, 1), (1, 2), (2, 4), (3, 3)]);
    }

    let differing = split.replace("right:\n    br loop(i8 1, i8 2,", "right:\n    br loop(i8 1, i8 4,");
    let (cost, outputs) = mod5_outputs(&mod5(&differing));
    assert!(!matches!(cost.construction, Construction::ModularInPlace { .. }));
    assert_eq!(outputs, [(0, 1), (1, 2), (2, 1), (3, 3)]);
}

#[test]
fn in_place_xors_nonzero_destination_under_superposed_control() {
    let case = Case { registers: &[2, 4, 1], controls: &[(3, 0)], hadamards: &[(3, 0)], ..mod5(MOD5_LOOP) };
    let text = case.text().replace(
        "    %fa = faddr @f",
        "    x %r1[0]
    x %r1[1]
    x %r2[0]
    %fa = faddr @f",
    );
    let module = load(&text).expect("controlled example");
    let (outcome, expected, _) = direct(&module);
    let (emitted_outcome, actual, compiled) = emitted(&module, ApplyMode::Structured);
    assert_eq!(emitted_outcome, outcome);
    assert_eq!(outcome, Outcome::Returned(Some(0)));
    assert_eq!(expected.quantum.wires, actual.quantum.wires);
    assert_eq!(expected.quantum.amplitudes, actual.quantum.amplitudes);
    assert_eq!(compiled[0].1.construction, Construction::ModularInPlace { passes: 2 });
    let rows = &actual.quantum.amplitudes;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, [3, 1, 0, 0]);
    assert_eq!(rows[1].0, [3, 2, 1, 0]);
    assert_eq!(rows[0].1, rows[1].1);
    assert!((rows[0].1.re - std::f64::consts::FRAC_1_SQRT_2).abs() <= f64::EPSILON);
    assert_eq!(rows[0].1.im, 0.0);
}

#[test]
fn shor_for_15_inlined_registers_reach_the_in_place_cost() {
    use bennett_emit::{ApplyInput, Argument, compile_apply};

    let module = load(include_str!("fixtures/shor_powmod_15_inlined.bn")).expect("optimized register oracle");
    let input = ApplyInput {
        module: &module,
        callee: module.function_named("oracle").expect("oracle"),
        args: &[Argument::Register(0..8)],
        out: 8..16,
        fault: 16..21,
        budget: 100,
        entry_fault: None,
        stack_available: 65536,
        memory: None,
        scratch_start: 21,
    };
    let measured = Measured::of(&compile_apply(input.clone()).expect("register oracle circuit"));
    assert_eq!(measured.construction, Construction::ModularInPlace { passes: 8 });
    assert_eq!((measured.gates, measured.scratch), ([962, 3400, 1388], 16));
    let short = compile_apply(ApplyInput { budget: 96, ..input }).expect("short-budget register oracle");
    assert!(!matches!(short.construction, Construction::ModularInPlace { .. }));
}
