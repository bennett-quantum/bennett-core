//! Copies made where execution reaches them: the activation route for an apply whose copies would cost the
//! planner more cells than this route can touch in the apply's budget (`route.rs`).
//!
//! No constant proof runs, for the applied function or for any copy. Only the definite prefix runs, then the
//! step machine from the first qubit-dependent jump. A copy of a called function is made the first time one of
//! its call sites keeps it under an enable that is not zero, and a block is checked the first time it is
//! active. The registers are a map from slot to word: a slot absent from it has never held anything but zero.
//! Each entry of a copy writes its parameters and, under the entry enable, zero to every slot of the copy the
//! map holds, as direct evaluation zeroes every slot at each entry. Where the memory has a replay over the
//! definite inputs (at most eight input qubits, with or without memory), the replay decides each dispatch edge
//! before any of its gates is written, so every active point holds at least one definite input.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;

use bennett_exec::frame_bytes;
use bennett_ir::{BlockId, Fault, FuncId, Inst, Operand, Slot, Target, Terminator, ValidModule};

use super::bits::{Bit, Circuit, ONE, Word, ZERO, constant};
use super::calls::{CallEntry, StackWords, arguments, call_step, memory_step};
use super::machine::{self, Steps};
use super::memory::{Memory, MemoryCounts, register_wires};
use super::route::Counts;
use super::selectors::Selector;
use super::stack::{self, StackSlots};
use super::symbolic::{Frame, IndirectCall, Point, Status, Step};
use super::wires::Layout;
use super::{ApplyError, ApplyInput, BlockParts, CompiledApply, Construction, Copies};

const REASON: &str = "copies made where execution reaches them";

/// What the activation route did, for an apply that took it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReachedCounts {
    /// Cells (slots, instructions and terminators) of the planner's copies along direct call paths; `u128::MAX`
    /// where they are unbounded (a cycle).
    pub route_cells: u128,
    /// The most cells of frames this route can make in the apply's budget (`route.rs`).
    pub route_bound: u128,
    /// Copies of called functions made.
    pub copies: usize,
    /// Blocks checked before their first step.
    pub blocks_checked: usize,
    /// Register updates.
    pub slot_writes: usize,
    /// Slots set to zero at the entry of a copy.
    pub slot_resets: usize,
    /// Most points active at the start of a step machine tick.
    pub peak_active: usize,
    /// Points active at the start of each tick, summed over the ticks.
    pub active: usize,
    /// Most active points holding a definite input at the start of a tick, where the replay can tell.
    pub peak_holding: Option<usize>,
    /// Active points holding a definite input, summed over the ticks, where the replay can tell.
    pub holding: Option<usize>,
    /// Words the memory's replay computed.
    pub replay_words: usize,
}

impl fmt::Display for ReachedCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let optional = |value: Option<usize>| value.map_or_else(|| "unknown".to_owned(), |value| value.to_string());
        let cells = |value: u128| if value == u128::MAX { "unbounded".to_owned() } else { value.to_string() };
        write!(
            f,
            "{} route cells against a bound of {}, {} copies, {} blocks checked, {} slot writes, {} slot resets, \
             active points peak {} sum {}, holding an input peak {} sum {}, {} replay words",
            cells(self.route_cells),
            cells(self.route_bound),
            self.copies,
            self.blocks_checked,
            self.slot_writes,
            self.slot_resets,
            self.peak_active,
            self.active,
            optional(self.peak_holding),
            optional(self.holding),
            self.replay_words
        )
    }
}

/// The targets a call site can have: each function's address with its function.
struct Universe {
    targets: BTreeMap<u64, FuncId>,
    /// An indirect site, whose address can name no function of its type.
    indirect: bool,
}

struct ReachedCopy<'a> {
    frame: Frame<'a>,
    slots: Range<usize>,
    stack: StackSlots,
    available_stack: Option<u64>,
    caller: Option<(Point, Option<Slot>)>,
    sites: BTreeMap<(BlockId, usize), Universe>,
    children: BTreeMap<(BlockId, usize, FuncId), usize>,
}

impl ReachedCopy<'_> {
    fn slot(&self, local: Slot) -> Slot {
        Slot((self.slots.start + local.index()) as u32)
    }
}

pub(super) struct Reached<'a> {
    module: &'a ValidModule,
    copies: Vec<ReachedCopy<'a>>,
    /// Words of slots of all copies by their global number; an absent slot holds zero.
    registers: BTreeMap<Slot, Word>,
    /// The copy owning each range of global slots, by its first slot.
    owners: BTreeMap<usize, usize>,
    next_slot: usize,
    stack_floor: u64,
    extraction: Option<Vec<(u64, usize)>>,
    checked: BTreeSet<(FuncId, BlockId)>,
    counts: ReachedCounts,
}

impl<'a> Reached<'a> {
    fn new(input: &ApplyInput<'a>, route: Counts) -> Result<Self, ApplyError> {
        let stack_floor = input.module.static_end();
        let mut program = Self {
            module: input.module,
            copies: Vec::new(),
            registers: BTreeMap::new(),
            owners: BTreeMap::new(),
            next_slot: 0,
            stack_floor,
            extraction: None,
            checked: BTreeSet::new(),
            counts: ReachedCounts {
                route_cells: route.planned,
                route_bound: route.activation,
                ..ReachedCounts::default()
            },
        };
        let available = input.entry_fault.is_none().then_some(input.stack_available);
        let root = program.make(input.callee, available, None);
        let entry = if input.entry_fault.is_some() {
            0
        } else {
            stack_floor.checked_add(input.stack_available).ok_or(ApplyError::Interface)?
        };
        let copy = &program.copies[root];
        let mut writes: Vec<_> = input
            .module
            .function(input.callee)
            .params
            .iter()
            .zip(arguments(input))
            .map(|(param, word)| (copy.slot(param.slot), word))
            .collect();
        writes.extend([(copy.stack.current, stack::word(entry)), (copy.stack.top, stack::word(entry))]);
        for (slot, word) in writes {
            program.set(slot, word);
        }
        Ok(program)
    }

    /// Makes a copy of `func`, its slots numbered after every earlier copy's.
    fn make(&mut self, func: FuncId, available_stack: Option<u64>, caller: Option<(Point, Option<Slot>)>) -> usize {
        let frame = Frame::for_analysis(self.module, func);
        let count = self.module.function(func).slot_count();
        let start = self.next_slot;
        let current = Slot((start + count) as u32);
        self.next_slot = start + count + 2;
        let index = self.copies.len();
        self.owners.insert(start, index);
        self.copies.push(ReachedCopy {
            frame,
            slots: start..start + count,
            stack: StackSlots { current, top: Slot(current.0 + 1) },
            available_stack,
            caller,
            sites: BTreeMap::new(),
            children: BTreeMap::new(),
        });
        index
    }

    fn width(&self, slot: Slot) -> usize {
        let (_, &owner) = self.owners.range(..=slot.index()).next_back().expect("a slot of a copy");
        let copy = &self.copies[owner];
        if copy.slots.contains(&slot.index()) {
            copy.frame.slot_width(Slot((slot.index() - copy.slots.start) as u32))
        } else {
            u64::BITS as usize
        }
    }

    fn word(&self, slot: Slot) -> Word {
        self.registers.get(&slot).cloned().unwrap_or_else(|| vec![ZERO; self.width(slot)])
    }

    fn set(&mut self, slot: Slot, word: Word) {
        self.counts.slot_writes += 1;
        if word.iter().all(|bit| bit.is_zero()) {
            self.registers.remove(&slot);
        } else {
            self.registers.insert(slot, word);
        }
    }

    fn read(&self, copy: usize, operand: &Operand) -> Word {
        match operand {
            Operand::Const(value) => constant(value.value(), value.width().bits() as usize),
            Operand::Slot(slot) => self.word(self.copies[copy].slot(*slot)),
        }
    }

    fn jump(&mut self, point: Point, target: &Target) -> Point {
        for (slot, word) in self.incoming(point, target) {
            self.set(slot, word);
        }
        Point { copy: point.copy, ..Point::entry(target.block) }
    }

    fn check(&mut self, point: Point) -> Result<(), ApplyError> {
        let frame = &self.copies[point.copy].frame;
        if self.checked.insert((frame.callee, point.block)) {
            self.counts.blocks_checked += 1;
            frame.check_block(point.block)?;
        }
        Ok(())
    }

    /// The copy of `callee` a call at `point` enters, made on its first entry; a reached recursive call is
    /// refused by name, as in planning.
    fn child(&mut self, point: Point, callee: FuncId, operation: &'static str) -> Result<usize, ApplyError> {
        let key = (point.block, point.index, callee);
        if let Some(&index) = self.copies[point.copy].children.get(&key) {
            return Ok(index);
        }
        let parent = &self.copies[point.copy];
        let mut ancestor = Some(point);
        while let Some(at) = ancestor {
            let copy = &self.copies[at.copy];
            if copy.frame.callee == callee {
                return Err(parent.frame.error(point, operation, "recursive call frames"));
            }
            ancestor = copy.caller.map(|(resume, _)| resume);
        }
        let dst = match self.module.function(parent.frame.callee).block(point.block).insts.get(point.index) {
            Some(Inst::Call { dst, .. } | Inst::CallIndirect { dst, .. }) => *dst,
            Some(_) | None => unreachable!("a call site"),
        };
        let caller = Some((point.next(), dst.map(|slot| parent.slot(slot))));
        let function = self.module.function(callee);
        let available = parent.available_stack.and_then(|bytes| bytes.checked_sub(frame_bytes(function.slot_count())?));
        let index = self.make(callee, available, caller);
        self.counts.copies += 1;
        self.copies[point.copy].children.insert(key, index);
        Ok(index)
    }

    /// The step of the call at `point` under `guard`.
    fn call(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        memory: &mut Memory<'_>,
        guard: Bit,
    ) -> Result<Step<'a>, ApplyError> {
        let module = self.module;
        let inst = &module.function(self.copies[point.copy].frame.callee).block(point.block).insts[point.index];
        let (operation, target, args) = match inst {
            Inst::Call { args, .. } => ("call", None, args.as_slice()),
            Inst::CallIndirect { target, args, .. } => ("call_indirect", Some(target), args.as_slice()),
            Inst::Binary { .. }
            | Inst::Compare { .. }
            | Inst::Select { .. }
            | Inst::Cast { .. }
            | Inst::FuncAddr { .. }
            | Inst::Load { .. }
            | Inst::Store { .. }
            | Inst::Alloca { .. }
            | Inst::StackSave { .. }
            | Inst::StackRestore { .. }
            | Inst::Setjmp { .. }
            | Inst::ReturnAddress { .. }
            | Inst::Effect { .. }
            | Inst::Qalloc { .. }
            | Inst::QallocBy { .. }
            | Inst::Qwidth { .. }
            | Inst::Qfree { .. }
            | Inst::Gate { .. }
            | Inst::GateAt { .. }
            | Inst::RotateBy { .. }
            | Inst::GateBy { .. }
            | Inst::MeasureSlice { .. }
            | Inst::ApplyBlock { .. }
            | Inst::Measure { .. }
            | Inst::Apply { .. } => unreachable!("a call site"),
        };
        let universe =
            self.copies[point.copy].sites.entry((point.block, point.index)).or_insert_with(|| universe(module, inst));
        let indirect = universe.indirect;
        // The targets some enabled input can take, and whether an enabled input can have an address that names
        // none of them.
        let (kept, invalid_possible, address) = match target {
            None => (universe.targets.values().copied().collect::<Vec<_>>(), false, Word::new()),
            Some(target) => {
                let address = self.read(point.copy, target);
                let universe = &self.copies[point.copy].sites[&(point.block, point.index)];
                match memory.values_under(circuit, &address, guard) {
                    Some(values) if values.is_empty() => return Ok(Step::Inactive),
                    Some(values) => {
                        let named = |value: &u128| u64::try_from(*value).ok().and_then(|a| universe.targets.get(&a));
                        let kept: BTreeSet<FuncId> = values.iter().filter_map(named).copied().collect();
                        let invalid = values.iter().any(|value| named(value).is_none());
                        (kept.into_iter().collect(), invalid, address)
                    }
                    None => {
                        let facts = Selector::new(&address);
                        let kept: Vec<FuncId> = universe
                            .targets
                            .iter()
                            .filter(|&(&value, _)| facts.allows(u128::from(value)))
                            .map(|(_, &func)| func)
                            .collect();
                        let invalid = indirect && !facts.covered_by(kept.len());
                        (kept, invalid, address)
                    }
                }
            }
        };
        let mut targets = Vec::new();
        for callee in kept {
            let target = match module.function(callee).primitive_entry() {
                Some(entry) => Err(entry.region_fault()),
                None => Ok(self.child(point, callee, operation)?),
            };
            targets.push((callee.address(), target));
        }
        Ok(match targets.as_slice() {
            [] => Step::Fault(Fault::BadIndirect),
            [(_, target)] if !invalid_possible => call_step(self.enter(circuit, point, *target, args)),
            [_, ..] => Step::Indirect(IndirectCall { address, args, targets, invalid_possible }),
        })
    }
}

/// Every target a call site can have: its callee, or each function of its type for an indirect call.
fn universe(module: &ValidModule, inst: &Inst) -> Universe {
    match inst {
        Inst::CallIndirect { signature, .. } => Universe {
            targets: (0..module.functions.len() as u32)
                .map(FuncId)
                .filter(|&func| module.function(func).has_signature(signature))
                .map(|func| (func.address(), func))
                .collect(),
            indirect: true,
        },
        Inst::Call { callee, .. } => {
            Universe { targets: BTreeMap::from([(callee.address(), *callee)]), indirect: false }
        }
        Inst::Binary { .. }
        | Inst::Compare { .. }
        | Inst::Select { .. }
        | Inst::Cast { .. }
        | Inst::FuncAddr { .. }
        | Inst::Load { .. }
        | Inst::Store { .. }
        | Inst::Alloca { .. }
        | Inst::StackSave { .. }
        | Inst::StackRestore { .. }
        | Inst::Setjmp { .. }
        | Inst::ReturnAddress { .. }
        | Inst::Effect { .. }
        | Inst::Qalloc { .. }
        | Inst::QallocBy { .. }
        | Inst::Qwidth { .. }
        | Inst::Qfree { .. }
        | Inst::Gate { .. }
        | Inst::GateAt { .. }
        | Inst::RotateBy { .. }
        | Inst::GateBy { .. }
        | Inst::MeasureSlice { .. }
        | Inst::ApplyBlock { .. }
        | Inst::Measure { .. }
        | Inst::Apply { .. } => unreachable!("a call site"),
    }
}

impl<'a> Steps<'a> for Reached<'a> {
    fn step_in(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        memory: &mut Memory<'_>,
        guard: Bit,
    ) -> Result<Step<'a>, ApplyError> {
        self.check(point)?;
        let module = self.module;
        let copy = &self.copies[point.copy];
        let block = module.function(copy.frame.callee).block(point.block);
        let inst = block.insts.get(point.index);
        if matches!(inst, Some(Inst::Call { .. } | Inst::CallIndirect { .. })) {
            return self.call(circuit, point, memory, guard);
        }
        if inst.is_none()
            && let Terminator::Return(value) = &block.term
            && let Some((resume, dst)) = copy.caller
        {
            let writes =
                dst.zip(value.as_ref()).into_iter().map(|(slot, arg)| (slot, self.read(point.copy, arg))).collect();
            return Ok(Step::Transfer(resume, writes));
        }
        let (current, top) = (self.word(copy.stack.current), self.word(copy.stack.top));
        let stack = Some(StackWords { slots: copy.stack, current: &current, top: &top, floor: self.stack_floor });
        let read = |operand: &Operand| self.read(point.copy, operand);
        match memory_step(circuit, inst, (point, guard), memory, read, |slot| copy.slot(slot), stack) {
            Some(Ok(step)) => return Ok(step),
            Some(Err((operation, route))) => return Err(copy.frame.error(point, operation, route)),
            None => {}
        }
        let step = copy.frame.step(circuit, read, point, &[])?;
        Ok(match step {
            Step::Write(next, dst, word) => Step::Write(next, copy.slot(dst), word),
            Step::CheckedTransfer(next, writes, succeeded, faults) => Step::CheckedTransfer(
                next,
                writes.into_iter().map(|(slot, word)| (copy.slot(slot), word)).collect(),
                succeeded,
                faults,
            ),
            Step::Jump(_)
            | Step::Branch(..)
            | Step::Switch(..)
            | Step::Indirect(..)
            | Step::Return(_)
            | Step::Transfer(..)
            | Step::Fault(_)
            | Step::Inactive => step,
        })
    }

    fn enter(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        target: Result<usize, Fault>,
        args: &[Operand],
    ) -> Result<CallEntry, Fault> {
        let index = target?;
        let child = &self.copies[index];
        child.available_stack.ok_or(Fault::StackOverflow)?;
        let function = self.module.function(child.frame.callee);
        let mut writes: Vec<_> = function
            .params
            .iter()
            .zip(args)
            .map(|(param, arg)| (child.slot(param.slot), self.read(point.copy, arg)))
            .collect();
        let parameters: BTreeSet<Slot> = writes.iter().map(|&(slot, _)| slot).collect();
        // Direct evaluation zeroes every slot at each entry: reset each slot this copy has written.
        let first = Slot(child.slots.start as u32);
        let end = Slot(child.slots.end as u32);
        let resets: Vec<_> = self
            .registers
            .range(first..end)
            .filter(|(slot, _)| !parameters.contains(slot))
            .map(|(&slot, word)| (slot, vec![ZERO; word.len()]))
            .collect();
        let size = frame_bytes(child.slots.len()).expect("checked frame size");
        let (child_stack, parent_stack) = (child.stack, self.copies[point.copy].stack);
        let (top, overflow) =
            stack::reserve(circuit, &self.word(parent_stack.current), &stack::word(size), self.stack_floor, false);
        self.counts.slot_resets += resets.len();
        writes.extend(resets);
        writes.push((child_stack.current, top.clone()));
        writes.push((child_stack.top, top));
        Ok(CallEntry { next: Point { copy: index, ..Point::entry(BlockId(0)) }, writes, failed: overflow })
    }

    fn incoming(&self, point: Point, target: &Target) -> Vec<(Slot, Word)> {
        let copy = &self.copies[point.copy];
        copy.frame
            .incoming_with(|operand| self.read(point.copy, operand), target)
            .into_iter()
            .map(|(slot, word)| (copy.slot(slot), word))
            .collect()
    }

    fn update(&mut self, circuit: &mut Circuit, dst: Slot, alternatives: Vec<(Bit, Word)>) {
        let mut word = self.word(dst);
        for (enabled, update) in alternatives {
            for (old, value) in word.iter_mut().zip(update) {
                *old = circuit.select(enabled, value, *old);
            }
        }
        self.set(dst, word);
    }

    fn returned(&self, word: Word, memory: &Memory<'_>) -> Word {
        match &self.extraction {
            None => word,
            Some(fields) => memory.extract(fields),
        }
    }

    fn prunes(&self) -> bool {
        true
    }

    fn observe(&mut self, active: usize, holding: Option<usize>) {
        let counts = &mut self.counts;
        counts.peak_active = counts.peak_active.max(active);
        counts.active += active;
        counts.peak_holding = holding.map(|holding| counts.peak_holding.unwrap_or(0).max(holding));
        counts.holding = holding.map(|holding| counts.holding.unwrap_or(0) + holding);
    }
}

/// Compiles an applied call on the activation route: the definite prefix, then the step machine.
pub(super) fn compile(
    input: ApplyInput<'_>,
    wires: &Layout,
    block: Option<BlockParts>,
    route: Counts,
) -> Result<CompiledApply, ApplyError> {
    let controls = block.as_ref().map_or_else(Vec::new, |block| block.controls.clone());
    let mut program = Reached::new(&input, route)?;
    let mut circuit = Circuit::new(input.scratch_start);
    // No fixed-store assumption: writes to declared bytes take the selection path.
    let mut memory = Memory::new(&input, false);
    // An apply to a block replays over its in fields' wires (from `seed`), the register form over its argument
    // registers, with memory or without.
    let registers: Option<Vec<_>> = if let Some(BlockParts { seed, inputs, extraction, .. }) = block {
        memory.seed(seed, inputs.iter().copied());
        program.extraction = Some(extraction);
        None
    } else {
        Some(register_wires(input.args).collect())
    };
    memory.replay_for_dispatch(registers);
    let mut status = match input.entry_fault {
        Some(fault) => Status::Faulted(fault),
        None => Status::Running(Point::entry(BlockId(0))),
    };
    let mut spent = 0;
    let (copies, construction, reason) = loop {
        match status {
            Status::Returned(word) => {
                break (Copies { returned: vec![(ONE, word)], faulted: Vec::new() }, Construction::Definite, REASON);
            }
            Status::Faulted(code) => {
                break (Copies { returned: Vec::new(), faulted: vec![(ONE, code)] }, Construction::Definite, REASON);
            }
            Status::Running(_) if spent == input.budget => status = Status::Faulted(Fault::Budget),
            Status::Running(point) => {
                let step = program.step_in(&mut circuit, point, &mut memory, ONE)?;
                memory.commit(&mut circuit);
                status = match step {
                    Step::Write(next, dst, word) => {
                        program.set(dst, word);
                        Status::Running(next)
                    }
                    Step::Jump(target) => Status::Running(program.jump(point, target)),
                    Step::Transfer(next, writes) => {
                        for (slot, word) in writes {
                            program.set(slot, word);
                        }
                        Status::Running(next)
                    }
                    Step::CheckedTransfer(next, writes, succeeded, faults) => {
                        // Only successful inputs move to the next instruction and spend one step.
                        for (slot, word) in writes {
                            program.set(slot, word);
                        }
                        let remaining = input.budget - spent - 1;
                        let (mut copies, ticks) =
                            machine::run(&mut circuit, &mut program, &mut memory, (next, succeeded), remaining)?;
                        copies.faulted.extend(faults);
                        break (copies, Construction::StepMachine { ticks: ticks + 1 }, REASON);
                    }
                    Step::Fault(fault) => {
                        status = Status::Faulted(fault);
                        continue;
                    }
                    Step::Branch(..) | Step::Switch(..) | Step::Indirect(..) => {
                        let remaining = input.budget - spent;
                        let (copies, ticks) =
                            machine::run(&mut circuit, &mut program, &mut memory, (point, ONE), remaining)?;
                        break (copies, Construction::StepMachine { ticks }, REASON);
                    }
                    Step::Return(word) => Status::Returned(program.returned(word, &memory)),
                    Step::Inactive => unreachable!("the definite prefix is active"),
                };
                spent += 1;
            }
        }
    };
    let forward = circuit.forward_len();
    copies.write(&mut circuit, input.out.clone(), input.fault.clone(), &controls);
    if !wires.fits(&circuit) {
        return Err(ApplyError::WireSpace);
    }
    program.counts.replay_words = memory.replay_words();
    let memory_counts: MemoryCounts = memory.counts();
    Ok(CompiledApply {
        block: wires.finish(circuit, forward, &input.module.function(input.callee).name)?,
        definite_steps: spent,
        construction,
        reason,
        memory: memory_counts,
        reached: Some(program.counts),
    })
}
