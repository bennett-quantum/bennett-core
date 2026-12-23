//! Compile an ordinary applied function to a reversible compute, copy and undo circuit.

mod adders;
mod allowance;
mod arithmetic;
mod bits;
mod block;
mod calls;
mod cases;
mod choice;
mod controls;
mod definite;
mod division;
mod flow;
mod frames;
#[cfg(test)]
mod gadget_tests;
mod identity;
mod machine;
mod memory;
mod merges;
#[cfg(test)]
mod merges_tests;
mod modular;
mod modular_loop;
mod modular_values;
mod modular_work;
mod order;
mod products;
#[cfg_attr(not(feature = "profile"), path = "unprofiled.rs")]
mod profile;
mod ranges;
mod replay;
mod returns;
mod saved;
mod selectors;
mod shifts;
mod stack;
mod steps;
mod switches;
mod symbolic;
mod truth;
mod wires;

use std::fmt;
use std::ops::Range;

use bennett_exec::{BlockOp, Device, GateBlock, RunError, Wire};
use bennett_ir::{BlockId, Fault, Inst, Qubits, Type, Width};

use self::allowance::{Allowance, Stop};
use self::bits::{Bit, Circuit, ONE, Word, constant};
use self::calls::Program;
use self::definite::EntryBytes;
use self::memory::{Byte, DISPATCH_REQUIRED, Memory};
use self::symbolic::{Point, Status, Step};
use self::truth::Tables;
use self::wires::Layout;

use crate::clearing::clear_by_measurement;

pub use bennett_exec::{ApplyError, ApplyInput, ApplyMemory, Argument, BlockApplyInput, BlockField};
pub use memory::MemoryCounts;
#[cfg(feature = "profile")]
pub use profile::{Profile, Source, Visit, take_profiles};

/// The control construction selected for one applied function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construction {
    /// The next instruction was definite until the return or fault.
    Definite,
    /// Qubit-dependent choices control gates directly, without instruction dispatch.
    Controlled {
        /// Number of emitted body passes for loops with program-proved counts.
        proved_passes: usize,
    },
    /// A proved residue update reuses the same word for each pass.
    ModularInPlace {
        /// Passes permitted by the width of the exponent.
        passes: usize,
    },
    /// Qubit-dependent control required instruction dispatch.
    StepMachine {
        /// Rounds after the definite prefix, including the attempt that triggered dispatch. All inputs take a step
        /// in a round if they share a clock, and the inputs at one point if they wait for each other.
        ticks: u64,
    },
    /// A proof covered the first outcome of one loop and no instruction dispatch is needed.
    SavedDecisions {
        /// Number of decisions about whether to continue.
        decisions: u64,
    },
}

impl fmt::Display for Construction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Definite => f.write_str("definite control"),
            Self::Controlled { proved_passes } => write!(f, "control gates ({proved_passes} proved loop passes)"),
            Self::ModularInPlace { passes } => {
                write!(f, "in-place modular multiplication ({passes} proved loop passes)")
            }
            Self::StepMachine { ticks } => write!(f, "step machine ({ticks} ticks)"),
            Self::SavedDecisions { decisions } => write!(f, "saved decisions ({decisions} decisions)"),
        }
    }
}

/// Which constructions the compiler may consider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApplyMode {
    /// Emit the cheapest circuit: that of the structured constructions or that of the step machine.
    #[default]
    Automatic,
    /// Use an in-place update, control gates or saved decisions wherever one is proved, even if the step machine is
    /// cheaper.
    Structured,
    /// Use the step machine at the first qubit-dependent jump, even for a proved loop.
    StepMachine,
    /// Use the step machine, and copy a called function only where execution reaches the call, with no
    /// constants proved for it. The other modes fall back to this when planning every copy costs more.
    OnReach,
}

impl ApplyMode {
    /// This choice without evaluating the gates on every input, which a compilation otherwise does with at most eight
    /// input qubits. The circuit is then what the same program gives with more of them.
    pub fn without_replay(self) -> ApplyOptions {
        ApplyOptions { mode: self, replay: false }
    }
}

/// How to compile an `apply`. An [`ApplyMode`] alone allows the replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyOptions {
    /// The constructions the compiler may consider.
    pub mode: ApplyMode,
    /// Evaluate the gates on every input while they are emitted, if there are at most eight input qubits.
    pub replay: bool,
}

impl From<ApplyMode> for ApplyOptions {
    fn from(mode: ApplyMode) -> Self {
        Self { mode, replay: true }
    }
}

/// Gates and the instruction charges of the construction.
#[derive(Debug)]
pub struct CompiledApply {
    /// Compute, copy and undo, including the scratch lifetime.
    pub block: GateBlock,
    /// Number of successful steps executed before return, fault or dynamic control.
    pub definite_steps: u64,
    /// Control construction used for the circuit.
    pub construction: Construction,
    /// Why the compiler selected this construction.
    pub reason: &'static str,
    /// Costs of the private memory versions in this call.
    pub memory: MemoryCounts,
}

impl Construction {
    fn is_structured(self) -> bool {
        match self {
            Self::ModularInPlace { .. } | Self::Controlled { .. } | Self::SavedDecisions { .. } => true,
            Self::Definite | Self::StepMachine { .. } => false,
        }
    }
}

impl CompiledApply {
    /// Toffolis, then scratch qubits: the order in which circuits are compared.
    fn cost(&self) -> [usize; 2] {
        self.block.ops().iter().fold([0, 0], |[toffolis, scratch], op| match op {
            BlockOp::Gate(gate) => [toffolis + usize::from(gate.controls.len() == 2), scratch],
            BlockOp::Allocate(wires) => [toffolis, scratch + (wires.end - wires.start) as usize],
            BlockOp::Clear(_) | BlockOp::CorrectPhase { .. } | BlockOp::ReleaseZero(_) => [toffolis, scratch],
        })
    }

    /// Whether this circuit is the one to use of two for the same apply, with `interface` wires besides scratch.
    fn beats(&self, other: &Self, interface: Wire) -> bool {
        let (new, old) = (self.cost(), other.cost());
        match self.construction {
            Construction::ModularInPlace { .. } => {
                let wide = |cost: [usize; 2]| cost.map(|count| count as u128);
                choice::smaller_volume(wide(new), wide(old), interface)
            }
            Construction::Definite
            | Construction::Controlled { .. }
            | Construction::StepMachine { .. }
            | Construction::SavedDecisions { .. } => new <= old,
        }
    }

    /// The same circuit with its scratch cleared by measurement wherever that saves a Toffoli
    /// (`docs/design/emitter.md`, "Clearing by measurement"). Only a device that allows it can run the result.
    pub fn clear_by_measurement(self) -> Result<Self, RunError> {
        Ok(Self { block: clear_by_measurement(self.block)?, ..self })
    }

    /// Issue the entire circuit using the device commands directly.
    pub fn send(&self, device: &mut dyn Device) -> Result<(), RunError> {
        for op in self.block.ops() {
            op.send(device)?;
        }
        Ok(())
    }
}

fn check_interface(input: &ApplyInput<'_>) -> Result<(), ApplyError> {
    let function = input.module.functions.get(input.callee.index()).ok_or(ApplyError::Interface)?;
    let Some(Type::Int(result)) = function.result else { return Err(ApplyError::Interface) };
    let length = |range: &Range<Wire>| range.end.saturating_sub(range.start);
    let disjoint = |a: &Range<Wire>, b: &Range<Wire>| a.end <= b.start || b.end <= a.start;
    // Arguments and the result are integers, so their registers have at most 128 qubits; the fault
    // register has from 5 qubits to the widest register.
    let max_qubits = u64::from(Width::MAX_BITS);
    if length(&input.out) != u64::from(result.bits())
        || length(&input.out) > max_qubits
        || !(u64::from(Fault::CODE_WIDTH.bits())..=u64::from(Qubits::MAX)).contains(&length(&input.fault))
        || !disjoint(&input.out, &input.fault)
        || input.out.end.max(input.fault.end) > input.scratch_start
        || input.args.len() != function.params.len()
    {
        return Err(ApplyError::Interface);
    }
    for (arg, param) in input.args.iter().zip(&function.params) {
        let Type::Int(width) = param.ty else { return Err(ApplyError::Interface) };
        if let Argument::Register(wires) = arg
            && (length(wires) != u64::from(width.bits())
                || length(wires) > max_qubits
                || wires.end > input.scratch_start
                || !disjoint(wires, &input.out)
                || !disjoint(wires, &input.fault))
        {
            return Err(ApplyError::Interface);
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Copies {
    returned: Vec<(Bit, Word)>,
    faulted: Vec<(Bit, Fault)>,
}

impl Copies {
    /// The copy between compute and undo: each result into `out`, each fault code into `fault`, where every
    /// one of `controls` is 1 (an apply to a block's control list; none for the register form, which adds no
    /// gate). The conjunctions are computed and cleared within the copy.
    fn write(self, circuit: &mut Circuit, out: Range<Wire>, fault: Range<Wire>, controls: &[Bit]) {
        circuit.sources.work("copy out");
        circuit.under_all(controls, |circuit, all| {
            for (enabled, value) in self.returned {
                circuit.under_all(&[enabled, all], |circuit, enabled| circuit.copy(out.clone(), &value, enabled));
            }
            for (enabled, code) in self.faulted {
                let word = constant(u128::from(code.code()), Fault::CODE_WIDTH.bits() as usize);
                circuit.under_all(&[enabled, all], |circuit, enabled| circuit.copy(fault.clone(), &word, enabled));
            }
        });
    }
}

/// What only an apply to a block adds to an applied call, in local wires.
#[derive(Clone)]
struct BlockParts {
    /// The *in* fields' bytes with their qubits, at their addresses.
    seed: Vec<(u64, Byte)>,
    /// The *in* fields' wires.
    inputs: Vec<Wire>,
    /// The *out* fields `(address, bits)`, in list order: what a return gives.
    extraction: Vec<(u64, usize)>,
    controls: Vec<Bit>,
}

const MODULAR_REASON: &str = "a proved modular residue update with a whole-function budget";

/// Try proved in-place updates and structured control before instruction dispatch.
pub fn compile_apply(input: ApplyInput<'_>) -> Result<CompiledApply, ApplyError> {
    compile_apply_with(input, ApplyMode::Automatic)
}

/// Compile an applied function with the requested choice of control constructions.
pub fn compile_apply_with(
    input: ApplyInput<'_>,
    options: impl Into<ApplyOptions>,
) -> Result<CompiledApply, ApplyError> {
    check_interface(&input)?;
    let wires = Layout::new(&input);
    let args = wires.arguments(input.args);
    let input = ApplyInput {
        args: &args,
        out: wires.local(input.out.clone()),
        fault: wires.local(input.fault.clone()),
        scratch_start: wires.scratch_start(),
        ..input
    };
    compile_local(input, &wires, options.into(), None, &EntryBytes::default())
}

/// Compile an `apply` to a block (`docs/HANDLES.md`, section 6), trying the same constructions as
/// [`compile_apply`].
pub fn compile_block_apply(input: BlockApplyInput<'_>) -> Result<CompiledApply, ApplyError> {
    compile_block_apply_with(input, ApplyMode::Automatic)
}

/// Compile an `apply` to a block with the requested choice of control constructions: the applied function
/// runs on its block's address, its private memory starts with the image and the *in* fields' qubits in their
/// bytes, a return gives the *out* fields' bytes, and every copy out is controlled by the control list.
pub fn compile_block_apply_with(
    input: BlockApplyInput<'_>,
    options: impl Into<ApplyOptions>,
) -> Result<CompiledApply, ApplyError> {
    block::check(&input)?;
    // The out fields come first, in list order, so that the copy writes one contiguous local range.
    let mut ordered: Vec<Range<Wire>> = input.outs.iter().map(|field| field.wires.clone()).collect();
    let out_bits = ordered.iter().map(|wires| wires.end - wires.start).sum::<Wire>();
    ordered.push(input.fault.clone());
    let merged = input
        .ins
        .iter()
        .map(|field| field.wires.clone())
        .chain(input.controls.iter().map(|&wire| wire..wire + 1))
        .collect();
    let wires = Layout::ordered(&ordered, merged, input.scratch_start);
    // A failed placement or setup, then a budget of no steps, gives its code on every input before any
    // instruction of the applied function: nothing of it is planned, and no in field's bits are built.
    if let Some(code) = input.entry_fault.or((input.budget == 0).then_some(Fault::Budget)) {
        let controls = block::controls(&input, &wires);
        let mut circuit = Circuit::new(wires.scratch_start());
        let fault = wires.local(input.fault.clone());
        Copies { returned: Vec::new(), faulted: vec![(ONE, code)] }.write(&mut circuit, 0..out_bits, fault, &controls);
        return Ok(CompiledApply {
            block: wires.finish(circuit, 0, &input.module.function(input.callee).name)?,
            definite_steps: 0,
            construction: Construction::Definite,
            reason: "control stays definite",
            memory: MemoryCounts::default(),
        });
    }
    let (parts, entry) = block::parts(&input, &wires);
    let args = [Argument::Value(u128::from(input.base))];
    let local = ApplyInput {
        module: input.module,
        callee: input.callee,
        args: &args,
        out: 0..out_bits,
        fault: wires.local(input.fault.clone()),
        budget: input.budget,
        entry_fault: input.entry_fault,
        stack_available: input.stack_available,
        memory: Some(input.memory),
        scratch_start: wires.scratch_start(),
    };
    compile_local(local, &wires, options.into(), Some(parts), &entry)
}

/// Compile an applied call whose wires are already local to `wires`; `entry` is what the applied function's
/// memory holds at entry, for the constants of its planning.
fn compile_local(
    input: ApplyInput<'_>,
    wires: &Layout,
    ApplyOptions { mode, replay }: ApplyOptions,
    block: Option<BlockParts>,
    entry: &EntryBytes<'_>,
) -> Result<CompiledApply, ApplyError> {
    let emit = |input, wires, mode, block, program: &mut _, slots| {
        emit(input, wires, ApplyOptions { mode, replay }, block, program, slots)
    };
    let planned = |limit| {
        let plan = |mode, rival| {
            let (mut program, slots) = Program::check(&input, entry, Allowance::new(limit), None)?;
            if let Some(rival) = rival {
                program.compete(rival, false);
            }
            emit(input.clone(), wires, mode, block.clone(), &mut program, slots)
        };
        let compiled = plan(mode, None)?;
        if mode != ApplyMode::Automatic || !compiled.construction.is_structured() {
            return Ok(compiled);
        }
        match plan(ApplyMode::StepMachine, Some(compiled.cost())) {
            Ok(machine) if !compiled.beats(&machine, input.scratch_start) => Ok(machine),
            Ok(_) | Err(_) => Ok(compiled),
        }
    };
    let on_reach = |limit| {
        let (mut program, slots) = Program::on_reach(&input, Allowance::new(limit))?;
        let compiled = emit(input.clone(), wires, ApplyMode::OnReach, block.clone(), &mut program, slots)?;
        if mode == ApplyMode::OnReach {
            return Ok(compiled);
        }
        // Now that the calls some input enters are known, those alone can be planned. A construction can ask for
        // further calls; the plans made for that share one more allowance.
        let reached = compiled.cost();
        let mut entered = program.entered();
        let mut left = limit.unwrap_or(0);
        let replanned = loop {
            let plan = Program::check(&input, entry, Allowance::new(None), Some(&entered));
            let (mut program, slots) = match plan {
                Ok(plan) => plan,
                Err(stop) => break Err(stop),
            };
            program.compete(reached, left > 0);
            match emit(input.clone(), wires, mode, block.clone(), &mut program, slots) {
                Err(Stop::LeftOut(point)) => {
                    entered.add(&program, point);
                    left = left.saturating_sub(program.written());
                }
                result => break result,
            }
        };
        match replanned {
            Ok(planned) if mode == ApplyMode::Structured && planned.construction.is_structured() => Ok(planned),
            Ok(planned) if planned.beats(&compiled, input.scratch_start) => Ok(planned),
            Ok(_) | Err(_) => Ok(compiled),
        }
    };
    let unlimited = |stop| match stop {
        Stop::Refused(error) => error,
        Stop::Spent | Stop::LeftOut(_) => unreachable!("there was no limit, and every call was planned"),
    };
    if mode == ApplyMode::OnReach {
        return on_reach(None).map_err(unlimited);
    }
    let calls = |inst: &Inst| matches!(inst, Inst::Call { .. } | Inst::CallIndirect { .. });
    if !input.module.function(input.callee).blocks.iter().flat_map(|block| &block.insts).any(calls) {
        return planned(None).map_err(unlimited);
    }
    // Loading the module has already written this much. Doubling keeps the two routes within eight times what the
    // cheaper one needs, the least any factor gives (`docs/design/emitter.md`, "Two ways to copy calls").
    let mut limit = allowance::loaded(input.module);
    let few_inputs = match &block {
        Some(block) => Tables::new(block.inputs.iter().copied()),
        None => Tables::new(memory::register_wires(input.args)),
    }
    .is_some();
    loop {
        match planned(Some(limit)) {
            Err(Stop::Spent) => {}
            Err(Stop::Refused(error @ ApplyError::Unsupported { .. })) => return on_reach(None).map_err(|_| error),
            result => return result.map_err(unlimited),
        }
        match on_reach(Some(limit)) {
            Err(Stop::Spent) => limit = limit.saturating_mul(2),
            // With a replay some input needs what was refused, and a plan would need it too.
            Err(Stop::Refused(error)) if replay && few_inputs => return Err(error),
            Err(Stop::Refused(_)) => return planned(None).map_err(unlimited),
            Err(stop @ Stop::LeftOut(_)) => return Err(unlimited(stop)),
            Ok(compiled) => return Ok(compiled),
        }
    }
}

fn emit(
    input: ApplyInput<'_>,
    wires: &Layout,
    ApplyOptions { mode, replay }: ApplyOptions,
    block: Option<BlockParts>,
    program: &mut Program<'_>,
    mut slots: Vec<Word>,
) -> Result<CompiledApply, Stop> {
    let controls = block.as_ref().map_or_else(Vec::new, |block| block.controls.clone());
    let mut modular_work = modular_work::Work::default();
    let try_modular = matches!(mode, ApplyMode::Automatic | ApplyMode::Structured)
        && !program.has_dynamic_stack()
        && (block.as_ref().is_some_and(|block| !block.inputs.is_empty())
            || (modular_work.charge(input.args.len()).is_some()
                && input.args.iter().any(|arg| matches!(arg, Argument::Register(_)))));
    let finish = |circuit: &mut Circuit, copies: Copies| {
        copies.write(circuit, input.out.clone(), input.fault.clone(), &controls);
    };
    let mut circuit = Circuit::new(input.scratch_start);
    let mut memory = Memory::new(&input);
    let mut block_inputs = Vec::new();
    if let Some(BlockParts { seed, inputs, extraction, .. }) = block {
        memory.seed(seed, inputs.iter().copied());
        program.extract_at_return(extraction);
        block_inputs = inputs;
    }
    if !replay {
        memory.merges.replay = None;
    }
    let values_checkpoint = circuit.checkpoint();
    // The proof follows every exponent.
    let values_entry = if replay && try_modular && input.entry_fault.is_none() && input.budget > 2 {
        modular_values::Entry::capture(&input, program, &slots, &memory, &block_inputs, &mut modular_work)
    } else {
        None
    };
    let initial_memory_counts = memory.counts();
    let mut try_values = false;
    let mut status = match input.entry_fault {
        Some(fault) => Status::Faulted(fault),
        None => Status::Running(Point::entry(BlockId(0))),
    };
    let mut spent = 0;
    let mut passes = order::Passes::default();
    let mut candidate = None;
    let mut alternative = None;
    let lowered = loop {
        match status {
            Status::Returned(word) => {
                break Ok((
                    Copies { returned: vec![(ONE, word)], faulted: Vec::new() },
                    Construction::Definite,
                    "control stays definite",
                ));
            }
            Status::Faulted(code) => {
                break Ok((
                    Copies { returned: Vec::new(), faulted: vec![(ONE, code)] },
                    Construction::Definite,
                    "control stays definite",
                ));
            }
            Status::Running(_) if spent == input.budget => status = Status::Faulted(Fault::Budget),
            Status::Running(point) => {
                let entry = if try_modular && candidate.is_none() && input.budget - spent > 2 {
                    modular_loop::Candidate::remember(program, &slots, point, spent, &circuit, &mut modular_work)
                } else {
                    None
                };
                let target = program.indirect_target(point).map(|target| program.read(&slots, point, target));
                program.arrive(&circuit, point, &mut memory, ONE, target)?;
                program.place(&mut slots);
                let step = program.step_in(&mut circuit, &slots, point, &mut memory, ONE)?;
                if let Some(entry) = entry {
                    candidate = entry.after_entry_test(&step);
                }
                status = match step {
                    Step::Write(next, dst, word) => {
                        slots[dst.index()] = word;
                        Status::Running(next)
                    }
                    Step::Jump(target) => Status::Running(passes.jump(program, &mut slots, point, target)),
                    Step::Transfer(next, writes) => {
                        for (slot, word) in writes {
                            slots[slot.index()] = word;
                        }
                        Status::Running(next)
                    }
                    Step::CheckedTransfer(next, writes, succeeded, faults) => {
                        // The attempt has been emitted. Only successful inputs
                        // move to the next instruction and spend one step.
                        for (slot, word) in writes {
                            slots[slot.index()] = word;
                        }
                        let remaining = input.budget - spent - 1;
                        let (mut copies, ticks) = machine::run(
                            &mut circuit,
                            program,
                            &mut memory,
                            &machine::Start {
                                slots: &slots,
                                varied: &passes.varied,
                                point: next,
                                enabled: succeeded,
                                remaining,
                            },
                            &finish,
                        )?;
                        copies.faulted.extend(faults);
                        break Ok((
                            copies,
                            Construction::StepMachine { ticks: ticks + 1 },
                            "qubit-dependent instruction fault",
                        ));
                    }
                    Step::Fault(fault) => {
                        status = Status::Faulted(fault);
                        continue;
                    }
                    Step::Switch(..) | Step::Indirect => {
                        let refusal = if matches!(step, Step::Switch(..)) {
                            try_values = true;
                            controls::Refusal::MultiwayDispatch
                        } else {
                            controls::Refusal::IndirectDispatch
                        };
                        let remaining = input.budget - spent;
                        let (copies, ticks) = machine::run(
                            &mut circuit,
                            program,
                            &mut memory,
                            &machine::Start { slots: &slots, varied: &passes.varied, point, enabled: ONE, remaining },
                            &finish,
                        )?;
                        break Ok((copies, Construction::StepMachine { ticks }, refusal.reason()));
                    }
                    Step::Branch(..) => {
                        let remaining = input.budget - spent;
                        if let Some(candidate) = candidate.take()
                            && let Some((plan, checkpoint)) =
                                candidate.prove(&input, program, &memory, &mut modular_work)
                        {
                            if plan.skipped_empty_exit {
                                alternative = Some((plan, checkpoint, memory.counts()));
                            } else if modular_work.charge(plan.gate_bound(controls.len())).is_some() {
                                let mut in_place = circuit.suffix(&checkpoint);
                                let residue = plan.emit(&mut in_place);
                                if wires.fits(&in_place) {
                                    circuit.replace_after(checkpoint, in_place);
                                    break Ok((
                                        Copies { returned: vec![(ONE, residue)], faulted: Vec::new() },
                                        Construction::ModularInPlace { passes: plan.passes() },
                                        MODULAR_REASON,
                                    ));
                                }
                            }
                        }
                        try_values = true;
                        let reason = match mode {
                            ApplyMode::Automatic | ApplyMode::Structured => {
                                // Preserve the cheaper fixed-charge schedule for covered copied loops.
                                let has_calls = program.has_calls();
                                let can_save = !program.has_dynamic_stack();
                                // With memory, control gates come first where they are tried at all.
                                let save_first = has_calls && (!program.has_memory() || point.copy == 0);
                                let mut saved =
                                    if save_first && can_save { saved::Loop::prove(program, point) } else { None };
                                let reason = if saved.is_some() {
                                    "one proved loop with fixed continuation and exit charges"
                                } else if has_calls && point.copy == 0 {
                                    // Keep the established construction when the first dynamic
                                    // choice is in the applied entry.
                                    "copied calls use the shared step machine"
                                } else {
                                    let checkpoint = circuit.checkpoint();
                                    let reason =
                                        match controls::run(&mut circuit, program, &memory, &slots, point, remaining) {
                                            Ok((copies, proved_passes)) => {
                                                break Ok((
                                                    copies,
                                                    Construction::Controlled { proved_passes },
                                                    "qubit-dependent choices use controls within the shared budget",
                                                ));
                                            }
                                            Err(controls::Failure::Control(refusal)) => {
                                                if can_save && refusal == controls::Refusal::UnprovedLoop {
                                                    saved = saved::Loop::prove(program, point);
                                                }
                                                refusal.reason()
                                            }
                                            // Recheck the access against the exact shared clock.
                                            Err(controls::Failure::Lowering(ApplyError::Unsupported {
                                                route: DISPATCH_REQUIRED,
                                                ..
                                            })) => {
                                                if can_save {
                                                    saved = saved::Loop::prove(program, point);
                                                }
                                                DISPATCH_REQUIRED
                                            }
                                            Err(controls::Failure::Lowering(error)) => break Err(error.into()),
                                            Err(controls::Failure::LeftOut(point)) => break Err(Stop::LeftOut(point)),
                                        };
                                    circuit.rewind(checkpoint);
                                    reason
                                };
                                if let Some(plan) = saved {
                                    let checkpoint = circuit.checkpoint();
                                    let mut loop_memory = memory.clone();
                                    if replay {
                                        let registers = memory::register_wires(input.args);
                                        circuit.evaluate(registers.chain(block_inputs.iter().copied()));
                                    }
                                    let run = plan.run(
                                        &mut circuit,
                                        program,
                                        &mut loop_memory,
                                        &mut slots.clone(),
                                        remaining,
                                    );
                                    circuit.stop_evaluating();
                                    match run {
                                        Ok((copies, decisions)) => {
                                            memory = loop_memory;
                                            break Ok((
                                                copies,
                                                Construction::SavedDecisions { decisions },
                                                "one proved loop with fixed continuation and exit charges",
                                            ));
                                        }
                                        // An access whose address depends on the input needs the shared clock.
                                        Err(ApplyError::Unsupported { route: DISPATCH_REQUIRED, .. }) => {
                                            circuit.rewind(checkpoint);
                                        }
                                        Err(error) => break Err(error.into()),
                                    }
                                }
                                reason
                            }
                            ApplyMode::StepMachine => "step machine requested for a qubit-dependent jump",
                            ApplyMode::OnReach => "calls copied where execution reaches them",
                        };
                        break machine::run(
                            &mut circuit,
                            program,
                            &mut memory,
                            &machine::Start { slots: &slots, varied: &passes.varied, point, enabled: ONE, remaining },
                            &finish,
                        )
                        .map(|(copies, ticks)| (copies, Construction::StepMachine { ticks }, reason));
                    }
                    Step::Return(word) => Status::Returned(program.returned(&mut circuit, word, &mut memory)),
                    Step::Inactive => unreachable!("the definite prefix is active"),
                };
                if let Status::Running(next) = status
                    && candidate.as_ref().is_some_and(|candidate| candidate.exited(next))
                {
                    candidate = None;
                }
                spent += 1;
            }
        }
    };
    let mut lowered = lowered.and_then(|(copies, construction, reason)| {
        let forward = circuit.forward_len();
        finish(&mut circuit, copies);
        if !wires.fits(&circuit) {
            return Err(ApplyError::WireSpace.into());
        }
        Ok((forward, construction, reason, memory.counts()))
    });
    if let Some((plan, checkpoint, memory_counts)) = alternative
        && modular_work.charge(plan.gate_bound(controls.len())).is_some()
    {
        let mut proposed = circuit.suffix(&checkpoint);
        let residue = plan.emit(&mut proposed);
        let forward = proposed.forward_len();
        Copies { returned: vec![(ONE, residue)], faulted: Vec::new() }.write(
            &mut proposed,
            input.out.clone(),
            input.fault.clone(),
            &controls,
        );
        if wires.fits(&proposed) {
            let prefix = circuit.before(&checkpoint);
            let wins = match &lowered {
                Ok((_, construction, ..)) if mode == ApplyMode::Structured && !construction.is_structured() => true,
                Ok((original_forward, ..)) => {
                    choice::cheaper(&proposed, prefix, forward, &circuit, *original_forward, &mut modular_work)
                }
                Err(_) => true,
            };
            if wins {
                let forward = prefix.len() + forward;
                circuit.replace_after(checkpoint, proposed);
                let construction = Construction::ModularInPlace { passes: plan.passes() };
                lowered = Ok((forward, construction, MODULAR_REASON, memory_counts));
            }
        }
    }
    if try_values
        && let Some(plan) = values_entry.and_then(|entry| entry.prove(&input, program, &mut modular_work))
        && modular_work.charge(plan.gate_bound(controls.len())).is_some()
    {
        let mut proposed = circuit.suffix(&values_checkpoint);
        let residue = plan.emit(&mut proposed);
        let forward = proposed.forward_len();
        Copies { returned: vec![(ONE, residue)], faulted: Vec::new() }.write(
            &mut proposed,
            input.out,
            input.fault,
            &controls,
        );
        if wires.fits(&proposed) {
            let wins = match &lowered {
                Ok((_, construction, ..)) if mode == ApplyMode::Structured && !construction.is_structured() => true,
                Ok((original_forward, ..)) => {
                    choice::cheaper_modular(&proposed, forward, &circuit, *original_forward, &mut modular_work)
                }
                Err(_) => true,
            };
            if wins {
                circuit.replace_after(values_checkpoint, proposed);
                let construction = Construction::ModularInPlace { passes: plan.passes() };
                lowered = Ok((forward, construction, MODULAR_REASON, initial_memory_counts));
            }
        }
    }
    let (forward, construction, reason, memory) = lowered?;
    Ok(CompiledApply {
        block: wires.finish(circuit, forward, &input.module.function(input.callee).name)?,
        definite_steps: spent,
        construction,
        reason,
        memory,
    })
}
