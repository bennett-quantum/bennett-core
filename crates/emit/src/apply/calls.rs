//! Plan one copy per static call path before allocating any circuit wires.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

use bennett_exec::frame_bytes;
use bennett_ir::{Block, BlockId, Fault, FuncId, Function, Inst, Operand, Slot, Target, Terminator, Type, ValidModule};

use super::allowance::{self, Allowance, Stop};
use super::bits::{Bit, Circuit, ONE, Word, ZERO, constant, definite};
use super::definite::{CallProofs, EntryBytes, indirect_targets};
use super::memory::{AccessError, DISPATCH_REQUIRED, Memory};
use super::merges::Held;
use super::selectors::Selector;
use super::stack::{self, StackSlots};
use super::symbolic::{Frame, IndirectCall, Point, Step};
use super::{ApplyError, ApplyInput, Argument};

pub(super) struct Copy<'a> {
    pub(super) frame: Frame<'a>,
    slots: Range<usize>,
    available_stack: Option<u64>,
    stack: Option<StackSlots>,
    /// The point after the call, and the caller's slot for the result.
    pub(super) caller: Option<(Point, Option<Slot>)>,
    sites: BTreeMap<(BlockId, usize), Site<'a>>,
    /// The copies made on reach, by call site and function.
    children: Children,
    /// The entered copy this one was planned for.
    node: Option<usize>,
}

enum Site<'a> {
    Call(Child, &'a [Operand]),
    BadAddress,
    Indirect { target: &'a Operand, args: &'a [Operand], targets: Vec<(u64, Child)>, invalid_possible: bool },
}

/// What a call leads to. A call left out stays in the plan, so that leaving its copy out opens no construction
/// that the full plan refuses: it still counts as a target, and control gates ask for its copy.
#[derive(Clone, Copy)]
enum Child {
    Planned(Result<usize, Fault>),
    /// The plan is for entered calls, and no input enters this one.
    LeftOut(FuncId),
}

impl<'a> Site<'a> {
    fn new(
        targets: Vec<(u64, Child)>,
        args: &'a [Operand],
        target: Option<&'a Operand>,
        invalid_possible: bool,
    ) -> Self {
        match (targets.as_slice(), invalid_possible) {
            ([], _) => Self::BadAddress,
            ([(_, child)], false) => Self::Call(*child, args),
            ([_, _, ..], _) | ([_], true) => Self::Indirect {
                target: target.expect("an indirect call can have several addresses"),
                args,
                targets,
                invalid_possible,
            },
        }
    }
}

struct CallEntry {
    next: Point,
    writes: Vec<(Slot, Word)>,
    failed: Bit,
}

/// Where a call leads.
pub(super) enum Call<'a> {
    /// No input is there.
    None,
    Fault(Fault),
    /// Every input enters this copy with these arguments.
    One(usize, &'a [Operand]),
    Several(IndirectCall<'a>),
}

pub(super) struct Program<'a> {
    copies: Vec<Copy<'a>>,
    /// Slots of all copies, and the copies that have their words in the shared array.
    slot_count: usize,
    placed: usize,
    allowance: Rc<Allowance>,
    /// Present if copies are made where execution reaches them.
    reach: Option<Reach>,
    /// The cost of a finished circuit for the same apply (`CompiledApply::cost`).
    rival: Option<[usize; 2]>,
    /// Whether a construction that needs a call left out may ask for it.
    asks: bool,
    has_memory: bool,
    stack_floor: u64,
    /// For an apply to a block, its *out* fields `(address, bits)`: what a return of the applied function gives.
    extraction: Option<Vec<(u64, usize)>>,
    #[cfg(test)]
    pub(super) return_analysis_work: usize,
}

/// What copying on reach keeps between steps.
#[derive(Default)]
struct Reach {
    checked: BTreeSet<(FuncId, BlockId)>,
    charged_gates: usize,
}

/// The calls that some input enters, from a finished run that copied on reach: for each copy, the copy that each
/// call site and function lead to. The applied function is copy 0.
pub(super) struct Entered(Vec<Children>);

type Children = BTreeMap<(BlockId, usize, FuncId), usize>;

impl Entered {
    pub(super) fn child(&self, copy: usize, (block, index): (BlockId, usize), callee: FuncId) -> Option<usize> {
        self.0[copy].get(&(block, index, callee)).copied()
    }

    /// Adds the calls that `program`, a plan for these copies, left out at `point`.
    pub(super) fn add(&mut self, program: &Program<'_>, point: Point) {
        let copy = &program.copies[point.copy];
        let node = copy.node.expect("only a plan for entered copies leaves calls out");
        let children = match copy.sites.get(&(point.block, point.index)) {
            Some(Site::Call(child, _)) => vec![*child],
            Some(Site::Indirect { targets, .. }) => targets.iter().map(|&(_, child)| child).collect(),
            Some(Site::BadAddress) | None => Vec::new(),
        };
        for child in children {
            if let Child::LeftOut(callee) = child {
                let added = self.0.len();
                self.0.push(Children::new());
                self.0[node].insert((point.block, point.index, callee), added);
            }
        }
    }
}

impl<'a> Program<'a> {
    /// Plans every copy, or with `entered` those alone; `entry` is what the applied function's memory holds at
    /// entry, for its constants.
    pub(super) fn check(
        input: &ApplyInput<'a>,
        entry: &EntryBytes<'_>,
        allowance: Allowance,
        entered: Option<&Entered>,
    ) -> Result<(Self, Vec<Word>), Stop> {
        let args = arguments(input);
        let allowance = Rc::new(allowance);
        let mut proofs = CallProofs::new(input.module, Rc::clone(&allowance), entered);
        let node = entered.map(|_| 0);
        let known = args.iter().cloned().map(Some);
        let root = Frame::check(input.module, input.callee, known, &mut proofs, entry, node)?;
        let mut slots = root.initial(args);
        let mut program = Self {
            copies: vec![Copy {
                frame: root,
                slots: 0..slots.len(),
                available_stack: input.entry_fault.is_none().then_some(input.stack_available),
                stack: None,
                caller: None,
                sites: BTreeMap::new(),
                children: BTreeMap::new(),
                node,
            }],
            slot_count: slots.len(),
            placed: 1,
            allowance,
            reach: None,
            rival: None,
            asks: false,
            has_memory: false,
            stack_floor: input.module.static_end(),
            extraction: None,
            #[cfg(test)]
            return_analysis_work: 0,
        };

        let mut has_stack = false;
        let mut index = 0;
        while index < program.copies.len() {
            program.allowance.check()?;
            let func = program.copies[index].frame.callee;
            let source = input.module.function(func);
            program.has_memory |= source
                .blocks
                .iter()
                .flat_map(|block| &block.insts)
                .any(|inst| matches!(inst, Inst::Load { .. } | Inst::Store { .. }));
            has_stack |=
                source.blocks.iter().flat_map(|block| &block.insts).any(|inst| {
                    matches!(inst, Inst::Alloca { .. } | Inst::StackSave { .. } | Inst::StackRestore { .. })
                });
            for ((block, instruction), call) in program.copies[index].frame.take_calls() {
                let point = Point { copy: index, block, index: instruction };
                let operation = if call.target.is_some() { "call_indirect" } else { "call" };
                let mut targets = Vec::new();
                for &callee in &call.candidates {
                    let child = if let Some(entry) = input.module.function(callee).primitive_entry() {
                        Child::Planned(Err(entry.region_fault()))
                    } else {
                        let node = match entered.zip(program.copies[index].node) {
                            None => None,
                            Some((entered, node)) => match entered.child(node, (block, instruction), callee) {
                                None => {
                                    targets.push((callee.address(), Child::LeftOut(callee)));
                                    continue;
                                }
                                child => child,
                            },
                        };
                        program.refuse_recursion(point, callee, operation)?;
                        // Use the same facts as the caller's return query. They hold across
                        // visits to the site and can include identities local to its block.
                        let arguments = call.argument_facts.iter().cloned();
                        let frame =
                            Frame::check(input.module, callee, arguments, &mut proofs, &EntryBytes::default(), node)?;
                        program.allowance.check()?;
                        let copy = program.child(point, frame, call.dst);
                        program.copies[copy].node = node;
                        Child::Planned(Ok(copy))
                    };
                    targets.push((callee.address(), child));
                }
                let site = Site::new(targets, call.args, call.target, call.invalid_possible);
                program.copies[index].sites.insert((block, instruction), site);
            }
            index += 1;
        }
        program.allowance.check()?;
        program.place(&mut slots);
        if has_stack {
            program.has_memory = true;
            let entry = stack_entry(input)?;
            for (index, copy) in program.copies.iter_mut().enumerate() {
                copy.stack = Some(StackSlots::append(&mut slots, if index == 0 { entry } else { 0 }));
            }
        }
        #[cfg(test)]
        {
            program.return_analysis_work = proofs.returns.work;
        }
        Ok((program, slots))
    }

    /// Starts with the applied function alone. `arrive` copies the others where execution reaches them, with
    /// no constants proved for any of them.
    pub(super) fn on_reach(input: &ApplyInput<'a>, allowance: Allowance) -> Result<(Self, Vec<Word>), Stop> {
        let root = Frame::for_analysis(input.module, input.callee);
        let mut slots = root.initial(arguments(input));
        let root_slots = 0..slots.len();
        let stack = StackSlots::append(&mut slots, stack_entry(input)?);
        let program = Self {
            copies: vec![Copy {
                frame: root,
                slots: root_slots,
                available_stack: input.entry_fault.is_none().then_some(input.stack_available),
                stack: Some(stack),
                caller: None,
                sites: BTreeMap::new(),
                children: BTreeMap::new(),
                node: None,
            }],
            slot_count: slots.len(),
            placed: 1,
            allowance: Rc::new(allowance),
            reach: Some(Reach::default()),
            rival: None,
            asks: false,
            has_memory: true,
            stack_floor: input.module.static_end(),
            extraction: None,
            #[cfg(test)]
            return_analysis_work: 0,
        };
        Ok((program, slots))
    }

    pub(super) fn entered(self) -> Entered {
        Entered(self.copies.into_iter().map(|copy| copy.children).collect())
    }

    /// Stops the step machine once its circuit is dearer than one of this cost (`CompiledApply::cost`). With `asks`, a
    /// construction that needs a call left out stops too.
    pub(super) fn compete(&mut self, rival: [usize; 2], asks: bool) {
        self.rival = Some(rival);
        self.asks = asks;
    }

    pub(super) fn written(&self) -> u64 {
        self.allowance.written()
    }

    pub(super) fn asks(&self) -> bool {
        self.asks
    }

    pub(super) fn rival(&self) -> Option<[usize; 2]> {
        self.rival
    }

    pub(super) fn module(&self) -> &'a ValidModule {
        self.copies[0].frame.module
    }

    /// The circuit went back to its first `gates` gates, and the allowance to what was `written` for them.
    pub(super) fn rewound(&mut self, gates: usize, written: u64) {
        self.allowance.rewind(written);
        if let Some(reach) = &mut self.reach {
            reach.charged_gates = reach.charged_gates.min(gates);
        }
    }

    /// The call that entered `copy`.
    pub(super) fn call_site(&self, copy: usize) -> Option<Point> {
        self.copies[copy].caller.map(|(resume, _)| Point { index: resume.index - 1, ..resume })
    }

    pub(super) fn copies_on_reach(&self) -> bool {
        self.reach.is_some()
    }

    /// Prepares the step at `point` for the inputs with `guard` set: when copying on reach, checks a block on its
    /// first visit and gives a call site a copy of each function those inputs can enter. `target` is the address
    /// they call, at an indirect call (`indirect_target`).
    pub(super) fn arrive(
        &mut self,
        circuit: &Circuit,
        point: Point,
        memory: &mut Memory<'_>,
        guard: Bit,
        target: Option<Word>,
    ) -> Result<(), Stop> {
        let Some(reach) = &mut self.reach else { return Ok(()) };
        // The circuit holds each gate twice, forward and inverse. The replay writes a table for each.
        let gates = &circuit.forward_gates()[reach.charged_gates..];
        self.allowance.charge(gates.iter().map(|gate| 2 * allowance::gate(gate) + memory.replay_bits()).sum());
        self.allowance.charge(allowance::record::<(Point, Bit)>(1));
        self.allowance.check()?;
        reach.charged_gates = circuit.forward_len();
        let frame = &self.copies[point.copy].frame;
        // A refused block stays unchecked: the machine may be emitted again in another order.
        if !reach.checked.contains(&(frame.callee, point.block)) {
            frame.check_block(point.block)?;
            reach.checked.insert((frame.callee, point.block));
        }
        let module = frame.module;
        let (operation, args, target, dst, candidates, invalid_possible) =
            match self.block(point).insts.get(point.index) {
                Some(Inst::Call { callee, args, dst }) => ("call", args, None, *dst, BTreeSet::from([*callee]), false),
                Some(Inst::CallIndirect { signature, target: operand, args, dst }) => {
                    let address = target.expect("the address of an indirect call");
                    let (candidates, invalid) = match memory.possible(circuit, &address, guard) {
                        None => indirect_targets(module, signature, &address),
                        Some(values) => {
                            let named = values.iter().filter_map(|&value| {
                                let callee = module.function_at(u64::try_from(value).ok()?)?;
                                module.function(callee).has_signature(signature).then_some(callee)
                            });
                            let candidates: BTreeSet<_> = named.collect();
                            let invalid = candidates.len() < values.len();
                            (candidates, invalid)
                        }
                    };
                    ("call_indirect", args, Some(operand), *dst, candidates, invalid)
                }
                Some(_) | None => return Ok(()),
            };
        let mut targets = Vec::new();
        for callee in candidates {
            let child = if let Some(entry) = module.function(callee).primitive_entry() {
                Err(entry.region_fault())
            } else if let Some(&copy) = self.copies[point.copy].children.get(&(point.block, point.index, callee)) {
                Ok(copy)
            } else {
                self.refuse_recursion(point, callee, operation)?;
                let copy = self.child(point, Frame::for_analysis(module, callee), dst);
                self.copies[copy].stack = Some(StackSlots::at(&mut self.slot_count));
                self.copies[point.copy].children.insert((point.block, point.index, callee), copy);
                Ok(copy)
            };
            targets.push((callee.address(), Child::Planned(child)));
        }
        let site = Site::new(targets, args, target, invalid_possible);
        self.copies[point.copy].sites.insert((point.block, point.index), site);
        Ok(())
    }

    fn refuse_recursion(&self, at: Point, callee: FuncId, operation: &'static str) -> Result<(), ApplyError> {
        let mut ancestor = Some(at);
        while let Some(point) = ancestor {
            let copy = &self.copies[point.copy];
            if copy.frame.callee == callee {
                return Err(self.copies[at.copy].frame.error(at, operation, "recursive call frames"));
            }
            ancestor = copy.caller.map(|(resume, _)| resume);
        }
        Ok(())
    }

    /// Adds the copy that a call at `at` enters with `frame`.
    fn child(&mut self, at: Point, frame: Frame<'a>, dst: Option<Slot>) -> usize {
        let parent = &self.copies[at.copy];
        let function = frame.module.function(frame.callee);
        let count = function.slot_count();
        let available_stack = parent.available_stack.and_then(|bytes| bytes.checked_sub(frame_bytes(count)?));
        self.allowance.charge_words((0..count).map(|slot| frame.slot_width(Slot(slot as u32))).sum());
        let slots = self.slot_count..self.slot_count + count;
        self.slot_count = slots.end;
        let index = self.copies.len();
        self.copies.push(Copy {
            frame,
            slots,
            available_stack,
            stack: None,
            caller: Some((at.next(), dst)),
            sites: BTreeMap::new(),
            children: BTreeMap::new(),
            node: None,
        });
        index
    }

    /// Gives the copies made since the last time their words in the array of all slots. The step machine
    /// keeps its slots by program point instead.
    pub(super) fn place(&mut self, slots: &mut Vec<Word>) {
        for copy in &self.copies[self.placed..] {
            slots.extend(copy.frame.initial([]));
            if copy.stack.is_some() {
                StackSlots::append(slots, 0);
            }
        }
        self.placed = self.copies.len();
    }

    pub(super) fn copy(&self, index: usize) -> &Copy<'a> {
        &self.copies[index]
    }

    /// The slots of `copy` in the array of all slots, and its two stack slots there.
    pub(super) fn placement(&self, copy: usize) -> (Range<usize>, Option<StackSlots>) {
        (self.copies[copy].slots.clone(), self.copies[copy].stack)
    }

    /// The address operand of an indirect call at `point`, if calls are copied on reach.
    pub(super) fn indirect_target(&self, point: Point) -> Option<&'a Operand> {
        match self.block(point).insts.get(point.index) {
            Some(Inst::CallIndirect { target, .. }) if self.copies_on_reach() => Some(target),
            Some(_) | None => None,
        }
    }

    /// Makes a return of the applied function give the *out* fields `(address, bits)` of an apply to a block,
    /// read from the private memory at the return, in place of its (empty) result.
    pub(super) fn extract_at_return(&mut self, fields: Vec<(u64, usize)>) {
        self.extraction = Some(fields);
    }

    /// What a return of the applied function with the result `word` gives when `memory` is the private
    /// memory at that return: the result, or the *out* fields of an apply to a block.
    pub(super) fn returned(&self, circuit: &mut Circuit, word: Word, memory: &mut Memory<'_>) -> Word {
        match &self.extraction {
            None => word,
            Some(fields) => memory.extract(circuit, fields),
        }
    }

    /// Bytes read and bits constructed when the proof extracts the out fields.
    pub(super) fn extraction_work(&self, work: &mut super::modular_work::Work) -> Option<(usize, usize)> {
        let fields = self.extraction.as_deref().unwrap_or_default();
        work.charge(fields.len())?;
        fields.iter().try_fold((0usize, 0usize), |(bytes, bits), &(_, width)| {
            Some((bytes.checked_add(width.div_ceil(8))?, bits.checked_add(width)?))
        })
    }

    pub(super) fn has_calls(&self) -> bool {
        !self.copies[0].sites.is_empty()
    }

    pub(super) fn has_memory(&self) -> bool {
        self.has_memory
    }

    pub(super) fn has_dynamic_stack(&self) -> bool {
        self.copies[0].stack.is_some()
    }

    pub(super) fn frames(&self) -> impl Iterator<Item = &Frame<'a>> {
        self.copies.iter().map(|copy| &copy.frame)
    }

    pub(super) fn slot(&self, point: Point, slot: Slot) -> Slot {
        self.copies[point.copy].slot(slot)
    }

    pub(super) fn block(&self, point: Point) -> &'a Block {
        self.function(point).block(point.block)
    }

    pub(super) fn function(&self, point: Point) -> &'a Function {
        let frame = &self.copies[point.copy].frame;
        frame.module.function(frame.callee)
    }

    pub(super) fn direct_child(&self, point: Point) -> Option<Point> {
        if !matches!(self.block(point).insts.get(point.index), Some(Inst::Call { .. })) {
            return None;
        }
        self.resolved_child(point)
    }

    pub(super) fn resolved_child(&self, point: Point) -> Option<Point> {
        let Site::Call(Child::Planned(Ok(index)), _) =
            self.copies[point.copy].sites.get(&(point.block, point.index))?
        else {
            return None;
        };
        self.copies[*index].available_stack?;
        Some(Point { copy: *index, ..Point::entry(BlockId(0)) })
    }

    pub(super) fn resolved_child_slots(&self, point: Point) -> usize {
        self.resolved_child(point).map_or(0, |child| self.copies[child.copy].slots.len())
    }

    pub(super) fn resume(&self, point: Point) -> Option<Point> {
        self.copies[point.copy].caller.map(|(resume, _)| resume)
    }

    pub(super) fn read(&self, slots: &[Word], point: Point, operand: &Operand) -> Word {
        Frame::read(&slots[self.copies[point.copy].slots.clone()], operand)
    }

    pub(super) fn step(&self, circuit: &mut Circuit, slots: &[Word], point: Point) -> Result<Step<'a>, ApplyError> {
        self.step_narrow(circuit, slots, point, None)
    }

    pub(super) fn step_in(
        &self,
        circuit: &mut Circuit,
        slots: &[Word],
        point: Point,
        memory: &mut Memory<'_>,
        guard: Bit,
    ) -> Result<Step<'a>, ApplyError> {
        circuit.sources.step(self.block(point), point.index);
        let next = point.next();
        let copy = &self.copies[point.copy];
        let local = &slots[copy.slots.clone()];
        let read = |operand| copy.frame.operand(local, operand);
        let (operation, result) = match self.block(point).insts.get(point.index) {
            Some(Inst::Load { width, dst, address }) => (
                "load",
                memory.load(circuit, &read(address), guard, *width).map(|access| {
                    let dst = self.slot(point, *dst);
                    let word = memory.merges.word(circuit, &access.value);
                    if access.faults.is_empty() {
                        Step::Write(next, dst, word)
                    } else {
                        Step::CheckedTransfer(
                            next,
                            vec![(dst, word)],
                            succeeded(circuit, &access.faults),
                            access.faults,
                        )
                    }
                }),
            ),
            Some(Inst::Store { width, value, address }) => (
                "store",
                memory.store(circuit, &read(address), guard, *width, held(read(value))).map(|access| {
                    memory.settle(circuit, access.value);
                    if access.faults.is_empty() {
                        Step::Transfer(next, Vec::new())
                    } else {
                        Step::CheckedTransfer(next, Vec::new(), succeeded(circuit, &access.faults), access.faults)
                    }
                }),
            ),
            Some(Inst::Alloca { size, dst }) => {
                let stack = copy.stack.expect("planned stack slots");
                let current = &slots[stack.current.index()];
                let (top, failed) = stack::reserve(circuit, current, &read(size), self.stack_floor, true);
                let writes = vec![(stack.current, top.clone()), (copy.slot(*dst), top)];
                return Ok(Step::checked(next, writes, failed, Fault::StackOverflow));
            }
            Some(Inst::StackSave { dst }) => {
                let stack = copy.stack.expect("planned stack slots");
                return Ok(Step::Write(next, copy.slot(*dst), slots[stack.current.index()].clone()));
            }
            Some(Inst::StackRestore { pointer }) => {
                let stack = copy.stack.expect("planned stack slots");
                let pointer = read(pointer);
                let [current, top] = [stack.current, stack.top].map(|slot| &slots[slot.index()]);
                let failed = stack::bad_restore(circuit, current, top, &pointer);
                return Ok(Step::checked(next, vec![(stack.current, pointer)], failed, Fault::BadStackRestore));
            }
            Some(_) | None => return self.step(circuit, slots, point),
        };
        result.or_else(|error| {
            self.no_access(point, operation, error).map(|fault| fault.map_or(Step::Inactive, Step::Fault))
        })
    }

    /// What `error` means for the inputs at `point`: their fault, or None if there are no such inputs.
    pub(super) fn no_access(
        &self,
        point: Point,
        operation: &'static str,
        error: AccessError,
    ) -> Result<Option<Fault>, ApplyError> {
        let unsupported = |route| self.copies[point.copy].frame.error(point, operation, route);
        match error {
            AccessError::Inactive => Ok(None),
            AccessError::Fault(fault) => Ok(Some(fault)),
            AccessError::MissingMemory => Err(unsupported("the caller's memory")),
            AccessError::Address => Err(unsupported("a proved address bound within a declared memory region")),
        }
    }

    /// The step at `point` taken by every input at once, wanted or not. A load or store is taken only at a
    /// constant address that cannot fault; the error for any other sends the caller to the step machine.
    pub(super) fn step_for_all(
        &self,
        circuit: &mut Circuit,
        slots: &[Word],
        point: Point,
        memory: &mut Memory<'_>,
        width: Option<usize>,
    ) -> Result<Step<'a>, ApplyError> {
        let Some(Inst::Load { address, .. } | Inst::Store { address, .. }) = self.block(point).insts.get(point.index)
        else {
            return self.step_narrow(circuit, slots, point, width);
        };
        let copy = &self.copies[point.copy];
        if definite(&copy.frame.operand(&slots[copy.slots.clone()], address)).is_some() {
            let step = self.step_in(circuit, slots, point, memory, ONE)?;
            if !matches!(step, Step::Fault(_)) {
                return Ok(step);
            }
        }
        Err(copy.frame.error(point, "a load or store", DISPATCH_REQUIRED))
    }

    pub(super) fn step_narrow(
        &self,
        circuit: &mut Circuit,
        slots: &[Word],
        point: Point,
        width: Option<usize>,
    ) -> Result<Step<'a>, ApplyError> {
        self.step_with(circuit, slots, point, width, std::convert::identity)
    }

    pub(super) fn step_with(
        &self,
        circuit: &mut Circuit,
        slots: &[Word],
        point: Point,
        width: Option<usize>,
        resolve: impl Fn(Word) -> Word,
    ) -> Result<Step<'a>, ApplyError> {
        circuit.sources.step(self.block(point), point.index);
        let copy = &self.copies[point.copy];
        let local = &slots[copy.slots.clone()];
        let read = |operand: &Operand| resolve(copy.frame.operand(local, operand));
        if copy.sites.contains_key(&(point.block, point.index)) {
            return Ok(match self.call(point, read) {
                Call::None => Step::Inactive,
                Call::Fault(fault) => Step::Fault(fault),
                Call::One(child, args) => call_step(self.enter(circuit, slots, point, child, args)),
                Call::Several(_) => Step::Indirect,
            });
        }

        let block = self.block(point);
        if point.index == block.insts.len()
            && let Terminator::Return(value) = &block.term
            && let Some((resume, dst)) = copy.caller
        {
            let slot = dst.map(|slot| self.slot(resume, slot));
            let writes =
                slot.zip(value.as_ref()).into_iter().map(|(slot, arg)| (slot, Frame::read(local, arg))).collect();
            return Ok(Step::Transfer(resume, writes));
        }

        let step = copy.frame.step(circuit, read, point, width)?;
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
            | Step::Indirect
            | Step::Return(_)
            | Step::Transfer(..)
            | Step::Fault(_)
            | Step::Inactive => step,
        })
    }

    /// Where the call at `point` leads. `read` gives the address of an indirect call.
    pub(super) fn call(&self, point: Point, read: impl FnOnce(&Operand) -> Word) -> Call<'a> {
        let one = |child, args| match child {
            Child::Planned(Ok(copy)) => Call::One(copy, args),
            Child::Planned(Err(fault)) => Call::Fault(fault),
            Child::LeftOut(_) => Call::None,
        };
        match &self.copies[point.copy].sites[&(point.block, point.index)] {
            Site::Call(child, args) => one(*child, args),
            Site::BadAddress => Call::Fault(Fault::BadIndirect),
            Site::Indirect { target, args, targets, invalid_possible } => {
                let address = read(target);
                let facts = Selector::new(&address);
                let targets: Vec<_> =
                    targets.iter().filter(|&&(value, _)| facts.allows(u128::from(value))).copied().collect();
                let invalid_possible = *invalid_possible && !facts.covered_by(targets.len());
                match (targets.as_slice(), invalid_possible) {
                    ([], _) => Call::Fault(Fault::BadIndirect),
                    ([(_, child)], false) => one(*child, args),
                    _ => {
                        let targets = targets.into_iter().filter_map(|(value, child)| match child {
                            Child::Planned(target) => Some((value, target)),
                            Child::LeftOut(_) => None,
                        });
                        Call::Several(IndirectCall { address, args, targets: targets.collect(), invalid_possible })
                    }
                }
            }
        }
    }

    /// The stack pointer in the frame of `child`, called where it is `current`, and whether the frame does not fit.
    pub(super) fn reserve_frame(&self, circuit: &mut Circuit, child: usize, current: &[Bit]) -> (Word, Bit) {
        let size = frame_bytes(self.copies[child].slots.len()).expect("checked frame size");
        stack::reserve(circuit, current, &stack::word(size), self.stack_floor, false)
    }

    pub(super) fn frame_fits(&self, child: usize) -> bool {
        self.copies[child].available_stack.is_some()
    }

    pub(super) fn stack_floor(&self) -> u64 {
        self.stack_floor
    }

    fn enter(
        &self,
        circuit: &mut Circuit,
        slots: &[Word],
        point: Point,
        index: usize,
        args: &[Operand],
    ) -> Result<CallEntry, Fault> {
        let child = &self.copies[index];
        if !self.frame_fits(index) {
            return Err(Fault::StackOverflow);
        }
        let parent = &self.copies[point.copy];
        let local = &slots[parent.slots.clone()];
        let mut writes: Vec<_> = child
            .frame
            .initial(args.iter().map(|arg| Frame::read(local, arg)))
            .into_iter()
            .enumerate()
            .map(|(slot, word)| (child.slot(Slot(slot as u32)), word))
            // A slot that holds 0 for every input stays as it is.
            .filter(|(slot, word)| !(is_zero(word) && is_zero(&slots[slot.index()])))
            .collect();
        let next = Point { copy: index, ..Point::entry(BlockId(0)) };
        let mut failed = ZERO;
        if let (Some(parent_stack), Some(child_stack)) = (parent.stack, child.stack) {
            let (top, overflow) = self.reserve_frame(circuit, index, &slots[parent_stack.current.index()]);
            writes.push((child_stack.current, top.clone()));
            writes.push((child_stack.top, top));
            failed = overflow;
        }
        Ok(CallEntry { next, writes, failed })
    }

    pub(super) fn incoming(&self, slots: &[Word], point: Point, target: &Target) -> Vec<(Slot, Word)> {
        let copy = &self.copies[point.copy];
        copy.frame
            .incoming(&slots[copy.slots.clone()], target)
            .into_iter()
            .map(|(slot, word)| (copy.slot(slot), word))
            .collect()
    }

    pub(super) fn jump(&self, slots: &mut [Word], point: Point, target: &Target) -> Point {
        for (slot, word) in self.incoming(slots, point, target) {
            slots[slot.index()] = word;
        }
        Point { copy: point.copy, ..Point::entry(target.block) }
    }
}

fn call_step(entry: Result<CallEntry, Fault>) -> Step<'static> {
    entry.map_or_else(Step::Fault, |entry| Step::checked(entry.next, entry.writes, entry.failed, Fault::StackOverflow))
}

pub(super) fn arguments(input: &ApplyInput<'_>) -> Vec<Word> {
    input
        .module
        .function(input.callee)
        .params
        .iter()
        .zip(input.args)
        .map(|(param, arg)| match arg {
            Argument::Value(value) => {
                let Type::Int(width) = param.ty else { unreachable!("checked the argument type") };
                constant(*value, width.bits() as usize)
            }
            Argument::Register(wires) => wires.clone().map(Bit::input).collect(),
        })
        .collect()
}

/// The inputs with none of `faults`.
fn succeeded(circuit: &mut Circuit, faults: &[(Bit, Fault)]) -> Bit {
    faults.iter().fold(ONE, |succeeded, (failed, _)| circuit.and(succeeded, failed.not()))
}

pub(super) fn held(word: Word) -> Vec<Held> {
    word.into_iter().map(Held::Now).collect()
}

fn is_zero(word: &[Bit]) -> bool {
    word.iter().all(|bit| bit.is_zero())
}

fn stack_entry(input: &ApplyInput<'_>) -> Result<u64, ApplyError> {
    if input.entry_fault.is_some() {
        return Ok(0);
    }
    input.module.static_end().checked_add(input.stack_available).ok_or(ApplyError::Interface)
}

impl Copy<'_> {
    fn slot(&self, local: Slot) -> Slot {
        Slot((self.slots.start + local.index()) as u32)
    }
}
