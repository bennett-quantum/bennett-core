//! The gate emitter's `apply` to a block (`docs/HANDLES.md`, section 6; `docs/DESIGN.md`, "`apply` to a
//! block"). Each device program runs twice from the same start: on the simulator's direct evaluation and
//! through the emitter's circuit (the executor's gate compiler path); the states after the `apply` must be the
//! same, configuration by configuration, with every input of every in field present in the state, out,
//! fault and control qubits in superposition too. Covered: functions with control gates, the step machine and
//! private memory; budgets one below, at and one above the most steps an input used; the fault codes 8 and 19
//! to 24 and the faults of ordinary code; placement and setup failures; fields wider than 64 qubits, several
//! fields, shared in qubits and partial bytes; the control list; the checks of 6.2; Shor for 15 against the
//! register form's circuit.

use bennett_emit::{ApplyMode, CompiledApply, Construction, GateCompiler};
use bennett_exec::{BlockOp, Executor, Options, Outcome, Snapshot};
use bennett_ir::{Fault, ValidModule, load};

const MODES: [ApplyMode; 2] = [ApplyMode::Automatic, ApplyMode::StepMachine];

/// A field entry: handle, lowest qubit, width, byte offset, direction (1 in, 2 out).
type Field = (u64, u64, u64, u64, u64);

const IN: u64 = 1;
const OUT: u64 = 2;

/// One `apply` to a block. Registers get handles 1, 2, ... in order; the fault register is the last one.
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

#[test]
fn faults_on_some_inputs_are_values_in_the_fault_register() {
    let case = Case {
        registers: &[4, 4],
        hadamards: &[(1, 0), (1, 1), (1, 2), (1, 3), (3, 0), (3, 3)],
        image: &[0, 0],
        fields: &[(1, 0, 4, 0, IN), (2, 0, 4, 1, OUT)],
        controls: &[],
        body: FAULTS,
        helpers: "",
        budget: 50,
        memory: 4096,
    };
    for mode in MODES {
        agree(&case, mode, "fault codes");
    }
    let found = fault_values(&case);
    for fault in [
        Fault::OutOfMemory,
        Fault::BadWidth,
        Fault::OutOfHandles,
        Fault::BadRange,
        Fault::BadGate,
        Fault::BadArgument,
        Fault::QuantumInRegion,
        Fault::DivideByZero,
        Fault::OutOfBounds,
    ] {
        // The fault qubits started in superposition on bits 0 and 3: the code is XORed into each.
        let code = fault.code();
        assert!(found.contains(&code) || found.contains(&(code ^ 1)), "{fault:?} in {found:?}");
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
    let case = Case {
        registers: &[72, 72, 3],
        hadamards: &[(1, 0), (1, 63), (1, 64), (1, 71), (2, 5), (2, 70), (3, 2), (4, 1)],
        image: &image,
        fields: &[(1, 0, 72, 0, IN), (2, 0, 72, 32, OUT), (3, 0, 3, 48, OUT)],
        controls: &[],
        body: WIDE,
        helpers: "",
        budget: 40,
        memory: 4096,
    };
    for mode in MODES {
        agree(&case, mode, "wide fields");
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

/// Shor for 15's `modexp` (`examples/handles/shor.c`): the block `{base, modulus, exponent, residue}` of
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
    assert_eq!(register.gates[2], 1_552, "the register form's Toffolis");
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
    let (_, _, compiled) = emitted(&case.module(), ApplyMode::Automatic);
    assert!(matches!(compiled[0].1.construction, Construction::Controlled { .. }), "{:?}", compiled[0].1);
}
