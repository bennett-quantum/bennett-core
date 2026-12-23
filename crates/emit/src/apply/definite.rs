//! Prove constants for the operations that need them, independently of the step budget.

use std::collections::{BTreeMap, BTreeSet};

use std::ops::Range;

use bennett_exec::{ApplyMemory, Wire};
use bennett_ir::{BinOp, BlockId, FuncId, Inst, Operand, Signature, Slot, Terminator, ValidModule, Width};

use super::bits::{Bit, Circuit, Word, ZERO, constant, definite};
use super::identity::{Identity, same_word};
use super::selectors::Selector;
use super::switches::Edges;
use super::symbolic::{Frame, before_instruction_fault};
use super::{arithmetic, division, ranges};

mod results;
use results::ReturnWord;
pub(super) use results::{CallProofs, CallResult};

/// What the applied function's private memory holds at its entry that the analysis may read as constants: an
/// apply to a block's bytes outside its *in* fields, the image the device placed (none for the register form).
#[derive(Clone, Default)]
pub(super) struct EntryBytes<'a> {
    memory: Option<ApplyMemory<'a>>,
    block: Range<u64>,
    /// The *in* fields' bytes, which hold qubits.
    fields: Vec<Range<u64>>,
}

impl<'a> EntryBytes<'a> {
    pub(super) fn new(memory: ApplyMemory<'a>, block: Range<u64>, fields: Vec<Range<u64>>) -> Self {
        Self { memory: Some(memory), block, fields }
    }

    fn is_empty(&self) -> bool {
        self.memory.is_none()
    }

    /// The constant a load of `width` at `address` reads, if every byte it reads is a constant byte of the block.
    fn word(&self, address: u64, width: Width) -> Option<Word> {
        let memory = self.memory?;
        let end = address.checked_add(width.bytes())?;
        if address < self.block.start
            || end > self.block.end
            || self.fields.iter().any(|f| f.start < end && address < f.end)
        {
            return None;
        }
        let bytes = memory.read(address, width).ok()?;
        let value = bytes.iter().rev().fold(0u128, |value, &byte| value << 8 | u128::from(byte));
        Some(constant(value, width.bits() as usize))
    }
}

fn fold_inst(
    inst: &Inst,
    read: impl Fn(&Operand) -> Option<Word>,
    circuit: &mut Circuit,
    unknown: impl FnOnce() -> Word,
) -> Option<Word> {
    match inst {
        // Missing inputs can arrive on a later visit. An operation with known
        // operands that cannot be folded contributes an unknown value now.
        Inst::Binary { op, lhs, rhs, .. } => {
            let left = read(lhs)?;
            let right = read(rhs)?;
            Some(arithmetic::fold_binary(circuit, *op, &left, &right).unwrap_or_else(|| {
                let mut word = unknown();
                if *op == BinOp::Mul {
                    let width =
                        ranges::product_bits(ranges::unsigned_max(&left), ranges::unsigned_max(&right), word.len());
                    word[width..].fill(ZERO);
                } else if matches!(op, BinOp::Urem | BinOp::Srem) {
                    division::apply_remainder_facts(*op, &left, &right, &mut word);
                }
                word
            }))
        }
        Inst::Compare { pred, lhs, rhs, .. } => {
            Some(vec![arithmetic::compare(circuit, *pred, &read(lhs)?, &read(rhs)?)])
        }
        Inst::Cast { op, to, value, .. } => Some(arithmetic::cast(*op, read(value)?, to.bits() as usize)),
        Inst::Select { cond, if_true, if_false, .. } => {
            let condition = read(cond)?[0];
            if let Some(choice) = condition.literal() {
                read(if choice { if_true } else { if_false })
            } else {
                Some(
                    read(if_true)?
                        .into_iter()
                        .zip(read(if_false)?)
                        .map(|(yes, no)| circuit.select(condition, yes, no))
                        .collect(),
                )
            }
        }
        Inst::FuncAddr { func, .. } => Some(constant(u128::from(func.address()), u64::BITS as usize)),
        Inst::Call { .. } | Inst::CallIndirect { .. } => unreachable!("calls use the return proof"),
        Inst::Load { .. }
        | Inst::Alloca { .. }
        | Inst::StackSave { .. }
        | Inst::Setjmp { .. }
        | Inst::ReturnAddress { .. } => Some(unknown()),
        Inst::Store { .. } | Inst::StackRestore { .. } => None,
        Inst::Effect { .. }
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
        | Inst::Apply { .. } => unreachable!("checked the supported instructions"),
    }
}

pub(super) struct CallSite<'a> {
    pub(super) target: Option<&'a Operand>,
    pub(super) args: &'a [Operand],
    pub(super) argument_facts: Vec<Option<Word>>,
    pub(super) dst: Option<Slot>,
    pub(super) candidates: BTreeSet<FuncId>,
    pub(super) invalid_possible: bool,
}

type Calls<'a> = BTreeMap<(BlockId, usize), CallSite<'a>>;

fn record_call<'a, 'sites>(
    calls: &'sites mut Calls<'a>,
    at: (BlockId, usize),
    call: CallSite<'a>,
) -> &'sites CallSite<'a> {
    let site = calls.entry(at).or_insert_with(|| CallSite {
        target: call.target,
        args: call.args,
        argument_facts: Vec::new(),
        dst: call.dst,
        candidates: BTreeSet::new(),
        invalid_possible: false,
    });
    // Retain the possibilities from earlier visits as input facts change at joins.
    site.candidates.extend(call.candidates);
    site.invalid_possible |= call.invalid_possible;
    site.argument_facts = call.argument_facts;
    site
}

pub(super) fn indirect_targets(
    module: &ValidModule,
    signature: &Signature,
    address: &[Bit],
) -> (BTreeSet<FuncId>, bool) {
    if let Some(address) = definite(address) {
        let callee =
            module.function_at(address as u64).filter(|&callee| module.function(callee).has_signature(signature));
        return (callee.into_iter().collect(), callee.is_none());
    }

    let selector = Selector::new(address);
    let candidates: BTreeSet<_> = module
        .functions
        .iter()
        .enumerate()
        .filter_map(|(index, function)| {
            let callee = FuncId(index as u32);
            (function.has_signature(signature) && selector.allows(u128::from(callee.address()))).then_some(callee)
        })
        .collect();
    let invalid_possible = !selector.covered_by(candidates.len());
    (candidates, invalid_possible)
}

fn intersect_return(joined: &mut Option<ReturnWord>, word: ReturnWord) {
    if let Some(joined) = joined {
        for (old, bit) in joined.iter_mut().zip(word) {
            if !old.zip(bit).is_some_and(|(old, bit)| old.same_value(bit)) {
                *old = None;
            }
        }
    } else {
        *joined = Some(word);
    }
}

fn fold_call(
    slot: Option<Slot>,
    candidates: &BTreeSet<FuncId>,
    args: &[Option<Word>],
    mut call_result: impl FnMut(FuncId, &[Option<Word>]) -> CallResult,
    unknown_word: impl FnOnce(Slot) -> Word,
) -> Option<Option<Word>> {
    let mut returning = false;
    let mut joined = None;
    let unknown = slot.map(unknown_word);
    for &callee in candidates {
        let CallResult::Returns(mut word) = call_result(callee, args) else {
            continue;
        };
        returning = true;
        let Some(unknown) = &unknown else { continue };
        word.resize(unknown.len(), None);
        intersect_return(&mut joined, word);
    }
    returning.then(|| {
        joined.zip(unknown).map(|(proved, unknown)| {
            proved.into_iter().zip(unknown).map(|(bit, unknown)| bit.unwrap_or(unknown)).collect()
        })
    })
}

type ArgumentIdentities = Vec<Vec<Identity>>;

// Number the argument identities by their first occurrence. The reverse map
// translates the callee's argument identities back into the caller's word.
fn normalize_arguments(
    frame: &Frame<'_>,
    inputs: impl Iterator<Item = Option<Word>>,
) -> (ArgumentIdentities, Vec<Option<Bit>>) {
    let mut identities = BTreeMap::new();
    let mut sources = Vec::new();
    let words = frame
        .module
        .function(frame.callee)
        .params
        .iter()
        .zip(inputs)
        .map(|(parameter, input)| match input {
            Some(word) => word
                .into_iter()
                .map(|bit| match bit.identity() {
                    literal @ Identity::Literal(_) => literal,
                    Identity::Source(source, inverted) => {
                        let number = *identities.entry(source).or_insert_with(|| {
                            let number = sources.len() as Wire;
                            sources.push(Some(bit.with_flip(inverted)));
                            number
                        });
                        Identity::input(number, inverted)
                    }
                })
                .collect(),
            None => (0..frame.slot_width(parameter.slot))
                .map(|_| {
                    let number = sources.len() as Wire;
                    sources.push(None);
                    Identity::input(number, false)
                })
                .collect(),
        })
        .collect();
    (words, sources)
}

#[derive(Clone, Copy)]
struct ArgumentBit {
    slot: Slot,
    index: usize,
    inverted: bool,
}

/// What the analysis proved about one bit of a slot.
pub(super) enum Fact {
    Unknown,
    Literal(bool),
    /// The bit of the frame's argument slot at this index, or its complement.
    Argument(Slot, usize, bool),
}

#[derive(Default)]
pub(super) struct Constants<'a> {
    slots: Vec<Option<Word>>,
    argument_bits: Vec<ArgumentBit>,
    returned: Option<ReturnWord>,
    switches: Vec<Edges<'a>>,
    pub(super) calls: Calls<'a>,
    may_return: bool,
    /// Bits of the words the analysis wrote.
    written: usize,
}

impl<'a> Constants<'a> {
    /// What is proved about bit `index` of `slot`, wherever it is read.
    pub(super) fn fact(&self, slot: Slot, index: usize) -> Fact {
        match self
            .slots
            .get(slot.index())
            .and_then(Option::as_ref)
            .and_then(|word| word.get(index))
            .map(|bit| bit.identity())
        {
            None => Fact::Unknown,
            Some(Identity::Literal(value)) => Fact::Literal(value),
            // A current frame's immutable argument slots carry the physical bits for its abstract identities.
            Some(Identity::Source(source, inverted)) => source
                .argument_index()
                .and_then(|index| self.argument_bits.get(index))
                .map_or(Fact::Unknown, |argument| {
                    Fact::Argument(argument.slot, argument.index, inverted ^ argument.inverted)
                }),
        }
    }

    /// Whether anything is proved about some bit of `slot`.
    pub(super) fn knows(&self, slot: Slot) -> bool {
        self.slots.get(slot.index()).is_some_and(Option::is_some)
    }

    pub(super) fn project(&self, slots: &[Word], operand: &Operand, mut word: Word) -> Word {
        let Operand::Slot(slot) = operand else { return word };
        for (index, bit) in word.iter_mut().enumerate() {
            match self.fact(*slot, index) {
                Fact::Unknown => {}
                Fact::Literal(value) => *bit = Bit::Constant(value),
                Fact::Argument(slot, index, inverted) => *bit = slots[slot.index()][index].with_flip(inverted),
            }
        }
        word
    }

    /// The edges proved possible, if the frame was analysed.
    pub(super) fn switch_edges(&self, block: BlockId) -> Option<&Edges<'a>> {
        self.switches.get(block.index())
    }

    /// The constants of `frame` with its `inputs`; `entry` is what its memory holds at entry (the applied
    /// function's only; empty for a copied call).
    pub(super) fn for_emission(
        frame: &Frame<'a>,
        inputs: impl Iterator<Item = Option<Word>>,
        proofs: &mut CallProofs<'a, '_>,
        entry: &EntryBytes<'_>,
        node: Option<usize>,
    ) -> Self {
        let function = frame.module.function(frame.callee);
        let (inputs, _) = normalize_arguments(frame, inputs);
        let stopping_proof = proofs.returns.stopping_proof(frame.callee);
        let needs_analysis = function.blocks.iter().any(|block| {
            matches!(&block.term, Terminator::Switch { .. })
                || block.insts.iter().any(|inst| {
                    matches!(
                        inst,
                        Inst::Binary { op: BinOp::Shl | BinOp::Lshr | BinOp::Ashr, rhs: Operand::Slot(_), .. }
                            | Inst::Call { .. }
                            | Inst::CallIndirect { .. }
                            | Inst::Binary { op: BinOp::Mul, lhs: Operand::Slot(_), rhs: Operand::Slot(_), .. }
                            | Inst::Binary {
                                op: BinOp::Udiv | BinOp::Sdiv | BinOp::Urem | BinOp::Srem,
                                rhs: Operand::Slot(_),
                                ..
                            }
                    )
                })
        });
        // Emit a proved stopping copy with the same argument facts that
        // let its caller omit the continuation.
        let mut plan = if needs_analysis || proofs.stops_with_arguments(frame.callee, &inputs, node) {
            let plan = Self::solve(frame, &inputs, entry, |at, target, args| {
                proofs.call(frame.module, (node, at), target, args)
            });
            proofs.allowance.charge_words(plan.written);
            plan
        } else {
            Self::with_arguments(frame, &inputs)
        };
        if let Some(proof) = stopping_proof.as_deref() {
            // Keep the control constants behind the caller's non-return proof
            // alongside any additional facts proved for this copy's arguments.
            for (slot, fact) in plan.slots.iter_mut().zip(proof) {
                if fact.is_some() {
                    *slot = fact.clone();
                }
            }
        }
        plan
    }

    pub(super) fn written(&self) -> usize {
        self.written
    }

    pub(super) fn into_stopping_proof(mut self) -> Option<Vec<Option<Word>>> {
        if self.may_return {
            return None;
        }
        for slot in &mut self.slots {
            if slot.as_deref().and_then(definite).is_none() {
                *slot = None;
            }
        }
        Some(self.slots)
    }

    pub(super) fn analyze(
        frame: &Frame<'a>,
        inputs: impl Iterator<Item = Option<Word>>,
        call_result: impl FnMut((BlockId, usize), FuncId, &[Option<Word>]) -> CallResult,
    ) -> Self {
        let (inputs, _) = normalize_arguments(frame, inputs);
        Self::solve(frame, &inputs, &EntryBytes::default(), call_result)
    }

    fn with_arguments(frame: &Frame<'a>, inputs: &[Vec<Identity>]) -> Self {
        let function = frame.module.function(frame.callee);
        let mut slots = vec![None; function.slot_count()];
        let mut argument_bits = Vec::new();
        for (parameter, input) in function.params.iter().zip(inputs) {
            for (index, bit) in input.iter().enumerate() {
                if let Identity::Source(source, inverted) = *bit
                    && source.argument_index() == Some(argument_bits.len())
                {
                    argument_bits.push(ArgumentBit { slot: parameter.slot, index, inverted });
                }
            }
            slots[parameter.slot.index()] = Some(input.iter().map(|&identity| identity.argument_bit()).collect());
        }

        Self { slots, argument_bits, ..Self::default() }
    }

    fn solve(
        frame: &Frame<'a>,
        inputs: &[Vec<Identity>],
        entry: &EntryBytes<'_>,
        mut call_result: impl FnMut((BlockId, usize), FuncId, &[Option<Word>]) -> CallResult,
    ) -> Self {
        let function = frame.module.function(frame.callee);
        // A load in the entry block before any store or call reads the memory at entry, unless a jump can
        // enter that block again.
        let reentered = function.blocks.iter().any(|block| {
            let mut reenters = false;
            block.term.visit_targets(|target| reenters |= target.block == BlockId(0));
            reenters
        });
        let Self { mut slots, argument_bits, .. } = Self::with_arguments(frame, inputs);
        // Immutable argument bits keep their identities. Other unknown bits get distinct
        // slot identities at block boundaries, where different loop visits can meet.
        let argument_wires = argument_bits.len() as Wire;
        let slot_width = Wire::from(Width::MAX_BITS);
        let scratch = argument_wires + slot_width * slots.len() as Wire;
        let unknown_bit =
            |slot: Slot, index| Bit::input(argument_wires + slot_width * Wire::from(slot.0) + index as Wire);
        let unknown_word = |slot| (0..frame.slot_width(slot)).map(|index| unknown_bit(slot, index)).collect();
        // Entry reachability grows with the value facts. For example, a loop can
        // first deliver a constant condition and later make both outcomes possible.
        let mut reachable = vec![false; function.blocks.len()];
        let mut switches = vec![Edges::default(); function.blocks.len()];
        let mut calls = Calls::new();
        let mut may_return = false;
        let mut returned = None;
        let mut written = slots.iter().flatten().map(Vec::len).sum();
        reachable[0] = true;
        loop {
            let mut changed = false;
            for (index, block) in function.blocks.iter().enumerate() {
                if !reachable[index] {
                    continue;
                }
                let mut circuit = Circuit::new(scratch);
                let mut local = BTreeMap::new();
                let read = |local: &BTreeMap<Slot, Word>, operand: &Operand| match operand {
                    Operand::Const(value) => Some(constant(value.value(), value.width().bits() as usize)),
                    Operand::Slot(slot) => local.get(slot).or(slots[slot.index()].as_ref()).cloned(),
                };
                let (instructions, mut term) = before_instruction_fault(block);
                let mut at_entry = index == 0 && !reentered && !entry.is_empty();
                for (at, inst) in instructions.iter().enumerate() {
                    if at_entry
                        && let Inst::Load { width, dst, address } = inst
                        && let Some(address) = read(&local, address).as_deref().and_then(definite)
                        && let Some(word) = u64::try_from(address).ok().and_then(|a| entry.word(a, *width))
                    {
                        local.insert(*dst, word);
                        continue;
                    }
                    at_entry &= !matches!(inst, Inst::Store { .. } | Inst::Call { .. } | Inst::CallIndirect { .. });
                    let call = if let Inst::Call { callee, args, dst } = inst {
                        Some(CallSite {
                            target: None,
                            args,
                            argument_facts: Vec::new(),
                            dst: *dst,
                            candidates: BTreeSet::from([*callee]),
                            invalid_possible: false,
                        })
                    } else if let Inst::CallIndirect { signature, target, args, dst } = inst {
                        let Some(address) = read(&local, target) else {
                            // The address can acquire facts from a later predecessor.
                            term = None;
                            break;
                        };
                        let (candidates, invalid_possible) = indirect_targets(frame.module, signature, &address);
                        Some(CallSite {
                            target: Some(target),
                            args,
                            argument_facts: Vec::new(),
                            dst: *dst,
                            candidates,
                            invalid_possible,
                        })
                    } else {
                        None
                    };
                    if let Some(mut call) = call {
                        call.argument_facts = call.args.iter().map(|arg| read(&local, arg)).collect();
                        let at = (BlockId(index as u32), at);
                        let site = record_call(&mut calls, at, call);
                        let result = |target, args: &[_]| call_result(at, target, args);
                        let Some(word) =
                            fold_call(site.dst, &site.candidates, &site.argument_facts, result, unknown_word)
                        else {
                            term = None;
                            break;
                        };
                        if let Some((slot, word)) = site.dst.zip(word) {
                            local.insert(slot, word);
                        }
                        continue;
                    }
                    let Some(result) = inst.result() else { continue };
                    if let Some(word) = fold_inst(inst, |op| read(&local, op), &mut circuit, || unknown_word(result)) {
                        local.insert(result, word);
                    }
                }
                // Read every incoming word before joining any update into the slot facts.
                let mut incoming = Vec::new();
                let mut transfer = |target: &bennett_ir::Target| {
                    let reached = &mut reachable[target.block.index()];
                    changed |= !*reached;
                    *reached = true;
                    for (param, operand) in function.block(target.block).params.iter().zip(&target.args) {
                        if let Some(word) = read(&local, operand) {
                            incoming.push((param.slot, word));
                        }
                    }
                };
                if let Some(Terminator::Branch { cond, if_true, if_false }) = term {
                    if let Some(word) = read(&local, cond) {
                        match word[0].literal() {
                            Some(choice) => transfer(if choice { if_true } else { if_false }),
                            None => {
                                transfer(if_true);
                                transfer(if_false);
                            }
                        }
                    }
                } else if let Some(Terminator::Switch { value, cases, default, .. }) = term {
                    if let Some(word) = read(&local, value) {
                        let mut edges = Edges::new(cases, default);
                        edges.retain_possible(&word);
                        for case in &edges.cases {
                            transfer(&case.target);
                        }
                        if let Some(default) = edges.default {
                            transfer(default);
                        }
                        // Save the same edges for emission before the slot join
                        // forgets identities of locally computed selector bits.
                        switches[index] = edges;
                    }
                } else if let Some(term) = term {
                    // Non-local control is unsupported by emission. Treat it
                    // conservatively when summarizing potential callees.
                    may_return |= matches!(term, Terminator::Return(_) | Terminator::Longjmp { .. });
                    if let Terminator::Return(Some(value)) = term
                        && let Some(word) = read(&local, value)
                    {
                        let proof = word.into_iter().map(|bit| {
                            let identity = bit.identity();
                            match identity {
                                Identity::Literal(_) => Some(identity.argument_bit()),
                                Identity::Source(source, _) => source
                                    .argument_index()
                                    .filter(|&index| index < argument_bits.len())
                                    .map(|_| identity.argument_bit()),
                            }
                        });
                        intersect_return(&mut returned, proof.collect());
                    }
                    term.visit_targets(transfer);
                }
                for (slot, mut word) in local.into_iter().chain(incoming) {
                    // Once where it was computed and once in the frame.
                    written += 2 * word.len();
                    let old = &mut slots[slot.index()];
                    for (index, bit) in word.iter_mut().enumerate() {
                        let unknown = unknown_bit(slot, index);
                        let crosses_block = match bit.identity() {
                            Identity::Literal(_) => true,
                            Identity::Source(source, _) => {
                                source.argument_index().is_some_and(|index| index < argument_bits.len())
                            }
                        };
                        if !crosses_block || old.as_ref().is_some_and(|old| !old[index].same_value(*bit)) {
                            *bit = unknown;
                        } else {
                            *bit = bit.identity().argument_bit();
                        }
                    }
                    changed |= old.as_ref().is_none_or(|old| !same_word(old, &word));
                    *old = Some(word);
                }
            }
            if !changed {
                return Self { slots, argument_bits, returned, switches, calls, may_return, written };
            }
        }
    }
}
