//! Verify a modular recurrence from the values that cross the original edges.
//! Replay the small input domain without gates, preserving exponent projections
//! and replacing each reduced residue with a fresh, opaque word.

use std::collections::{BTreeMap, BTreeSet};

use bennett_exec::Wire;
use bennett_ir::{BinOp, BlockId, CastOp, Inst, Terminator, Width};

use super::bits::{Bit, Circuit, ONE, Word, ZERO, constant, definite};
use super::calls::Program;
use super::identity::same_word;
use super::memory::Memory;
use super::modular::{self, Factor};
use super::modular_loop::{Enable, Plan};
use super::modular_work::{Work, argument_bits, euclid_steps, instruction_cells, terminator_cells};
use super::symbolic::{Point, Step};
use super::{ApplyInput, arithmetic, shifts};

// Enumerating the input qubits is only for the proof. They remain qubits on
// the emitted circuit. The structural proof also serves wider exponents.

/// The shortest budget in which the proof can hold: the replay of exponent value 1 must square the base (a
/// product and its remainder), shift the exponent and reach the return, one step each.
pub(super) const RECURRENCE_STEPS: u64 = 4;

pub(super) struct Entry<'a> {
    slots: Vec<Word>,
    memory: Memory<'a>,
    exponent: Word,
}

impl<'a> Entry<'a> {
    pub(super) fn capture(
        input: &ApplyInput<'_>,
        program: &Program<'_>,
        slots: &[Word],
        memory: &Memory<'a>,
        block_inputs: &[Wire],
        work: &mut Work,
    ) -> Option<Self> {
        let ordered = |wires: &[Wire]| {
            let unique: BTreeSet<_> = wires.iter().copied().collect();
            (unique.len() == wires.len()).then(|| wires.iter().copied().map(Bit::input).collect::<Word>())
        };
        let exponent = if block_inputs.is_empty() {
            work.charge(input.args.len())?;
            let mut registers = input.args.iter().filter_map(|arg| match arg {
                super::Argument::Register(wires) => Some(wires),
                super::Argument::Value(_) => None,
            });
            let wires = registers.next()?;
            if registers.next().is_some() {
                return None;
            }
            wires.clone().map(Bit::input).collect()
        } else {
            ordered(block_inputs)?
        };
        let mut remainder = false;
        let mut shift = false;
        for frame in program.frames() {
            for block in &frame.module.function(frame.callee).blocks {
                work.charge(1 + block.insts.len())?;
                for inst in &block.insts {
                    remainder |= matches!(inst, Inst::Binary { op: BinOp::Urem, .. });
                    shift |= matches!(inst, Inst::Binary { op: BinOp::Lshr, .. });
                }
            }
        }
        if !(remainder && shift) {
            return None;
        }
        let state = state_cells(slots, memory)?;
        work.charge(state)?;
        // The proof replays each of the 2^k values of the k exponent qubits, and each replay copies the
        // state and visits at least one instruction or terminator. It refuses here when those replays
        // cannot all fit the allowance left.
        let values = u32::try_from(exponent.len()).ok().and_then(|bits| 1usize.checked_shl(bits))?;
        if !work.affords(values, state.checked_add(1)?) {
            return None;
        }
        Some(Self { slots: slots.to_vec(), memory: memory.fork_for_exit(), exponent })
    }

    pub(super) fn prove(self, input: &ApplyInput<'_>, program: &Program<'_>, work: &mut Work) -> Option<Plan> {
        let exponent = &self.exponent;
        let mut initial = None;
        let mut base = None;
        let mut modulus = None;
        let mut enables = [Some(Enable::Odd), Some(Enable::Even), Some(Enable::EveryPass)];
        let mut unchanged = None;
        let mut addresses = BTreeMap::new();

        // Each assignment supplies all the actually taken edges, including
        // entries and returns in different copies. Join the definite facts
        // across assignments and retain only the enable rules they all prove.
        for value in 0..1usize << exponent.len() {
            let reached = usize::BITS - value.leading_zeros();
            let reached_mask = (1 << reached) - 1;
            let mut replay = |trace: &mut Trace<'_>| {
                let output = self.trace(input, program, trace, &mut addresses, work)?;
                trace.finish(output)?;
                (trace.summary.squares == reached && trace.summary.shifts & reached_mask == reached_mask).then_some(())
            };
            let mut trace = Trace::new(exponent, value, input.scratch_start, FirstProduct::Square);
            if replay(&mut trace).is_none() {
                if !trace.ambiguous_first_product {
                    return None;
                }
                trace = Trace::new(exponent, value, input.scratch_start, FirstProduct::Update);
                replay(&mut trace)?;
            }
            let trace = trace.summary;
            agree(&mut base, trace.base)?;
            agree(&mut modulus, trace.modulus)?;
            agree(&mut initial, trace.initial)?;
            agree(&mut unchanged, trace.unchanged)?;
            for enable in &mut enables {
                if enable.is_some_and(|mode| mode.mask(value, reached_mask) != trace.updates) {
                    *enable = None;
                }
            }
            if enables.iter().all(Option::is_none) {
                return None;
            }
        }

        let (initial, modulus, mut factor) = (initial?, modulus?, base?);
        if initial >= u128::from(modulus) || unchanged.is_some_and(|value| value != initial) {
            return None;
        }
        let mut factors = Vec::new();
        for _ in exponent {
            work.charge(euclid_steps(modulus))?;
            factors.push(Factor::prove(factor, modulus)?);
            factor = factor.checked_mul(factor)? % u128::from(modulus);
        }
        Some(Plan::new(initial, modulus, self.exponent, factors, enables.into_iter().flatten().next()?))
    }

    fn trace(
        &self,
        input: &ApplyInput<'_>,
        program: &Program<'_>,
        trace: &mut Trace<'_>,
        addresses: &mut BTreeMap<Point, u128>,
        work: &mut Work,
    ) -> Option<Word> {
        work.charge(state_cells(&self.slots, &self.memory)?)?;
        let mut slots = self.slots.clone();
        let mut memory = self.memory.fork_for_exit();
        let mut circuit = Circuit::new(input.scratch_start);
        let mut point = Point::entry(BlockId(0));
        let mut seen = BTreeSet::new();
        for _ in 0..input.budget {
            work.charge(1)?;
            #[cfg(test)]
            super::modular_loop::tests::record_fact_visit();
            if !seen.insert((point, trace.summary.squares)) {
                return None;
            }
            let block = program.block(point);
            let next = point.next();
            let read = |operand| program.read(&slots, point, operand);
            let step = match block.insts.get(point.index) {
                Some(inst) => {
                    work.charge(instruction_cells(program, &slots, point, inst, false)?)?;
                    match inst {
                        Inst::Binary { op: BinOp::Mul, dst, lhs, rhs, width } => {
                            let left = trace.atom(read(lhs))?;
                            let right = trace.atom(read(rhs))?;
                            let word = trace.product(left, right, *width)?;
                            Step::Write(next, program.slot(point, *dst), word)
                        }
                        Inst::Binary { op: BinOp::Urem, dst, lhs, rhs, width } => {
                            let dividend = read(lhs);
                            let divisor = read(rhs);
                            let word = if let Some(product) = trace.product_marker(&dividend) {
                                let modulus = u64::try_from(definite(&divisor)?).ok()?;
                                trace.reduce(product, modulus, *width)?
                            } else {
                                trace.binary(&mut circuit, BinOp::Urem, read(lhs), read(rhs))?
                            };
                            Step::Write(next, program.slot(point, *dst), word)
                        }
                        Inst::Binary { op: BinOp::Lshr, dst, lhs, rhs, .. } => {
                            let word = read(lhs);
                            let amount = trace.number(&read(rhs))?;
                            if let Some(stage) = trace.exponent_stage(&word) {
                                trace.record_shift(stage, amount.min(word.len() as u128) as usize);
                                let shifted = shifts::fixed(BinOp::Lshr, &word, amount);
                                Step::Write(next, program.slot(point, *dst), shifted)
                            } else {
                                let shifted = shifts::fixed(BinOp::Lshr, &trace.concrete(word)?, amount);
                                Step::Write(next, program.slot(point, *dst), shifted)
                            }
                        }
                        Inst::Cast { op, dst, value, to, .. } => {
                            let mut word = read(value);
                            let bits = to.bits() as usize;
                            let exact = match op {
                                CastOp::Zext => true,
                                CastOp::Trunc => word[bits..].iter().all(|bit| bit.is_zero()),
                                CastOp::Sext => word.last()?.is_zero(),
                            };
                            if !exact {
                                word = trace.concrete(word)?;
                            }
                            let word = arithmetic::cast(*op, word, bits);
                            Step::Write(next, program.slot(point, *dst), word)
                        }
                        Inst::Select { dst, cond, if_true, if_false, .. } => {
                            let word = read(if trace.number(&read(cond))? != 0 { if_true } else { if_false });
                            Step::Write(next, program.slot(point, *dst), word)
                        }
                        Inst::Binary { op, dst, lhs, rhs, .. } => {
                            let word = trace.binary(&mut circuit, *op, read(lhs), read(rhs))?;
                            Step::Write(next, program.slot(point, *dst), word)
                        }
                        Inst::Compare { pred, dst, lhs, rhs, .. } => {
                            let left = trace.concrete(read(lhs))?;
                            let right = trace.concrete(read(rhs))?;
                            let bit = arithmetic::compare(&mut circuit, *pred, &left, &right);
                            Step::Write(next, program.slot(point, *dst), vec![bit])
                        }
                        Inst::Load { width, dst, address } => {
                            let address = read(address);
                            fixed_address(addresses, point, &address)?;
                            let access = memory.load(&mut circuit, &address, ONE, *width).ok()?;
                            Step::Write(next, program.slot(point, *dst), access.value)
                        }
                        Inst::Store { width, value, address } => {
                            let address = read(address);
                            fixed_address(addresses, point, &address)?;
                            memory.store(&mut circuit, &address, ONE, *width, read(value)).ok()?;
                            memory.commit(&mut circuit);
                            Step::Transfer(next, Vec::new())
                        }
                        Inst::Call { .. } | Inst::CallIndirect { .. } => {
                            program.resolved_child(point)?;
                            program.step(&mut circuit, &slots, point).ok()?
                        }
                        Inst::FuncAddr { .. } => program.step(&mut circuit, &slots, point).ok()?,
                        Inst::Alloca { .. }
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
                        | Inst::Apply { .. } => return None,
                    }
                }
                None => match &block.term {
                    Terminator::Return(value) if point.copy == 0 => {
                        // Each extracted or returned bit is read, placed in the result and compared
                        // with the residue: three cells per bit, one per byte read.
                        let (bytes, bits) = program.extraction_work(work)?;
                        let word = value.as_ref().map_or_else(Word::new, read);
                        let returned = bits.checked_add(word.len())?.checked_mul(3)?;
                        work.charge(bytes.checked_add(returned)?)?;
                        return Some(program.returned(word, &memory));
                    }
                    Terminator::Branch { cond, if_true, if_false } => {
                        work.charge(terminator_cells(program, &slots, point, &block.term)?)?;
                        Step::Jump(if trace.number(&read(cond))? != 0 { if_true } else { if_false })
                    }
                    Terminator::Switch { value, cases, default, .. } => {
                        work.charge(terminator_cells(program, &slots, point, &block.term)?)?;
                        let value = trace.number(&read(value))?;
                        Step::Jump(cases.iter().find(|case| case.value == value).map_or(default, |case| &case.target))
                    }
                    Terminator::Jump(target) => Step::Jump(target),
                    Terminator::Return(_) => {
                        work.charge(terminator_cells(program, &slots, point, &block.term)?)?;
                        program.step(&mut circuit, &slots, point).ok()?
                    }
                    Terminator::Exit(_) | Terminator::Fault(_) | Terminator::Longjmp { .. } => return None,
                },
            };
            if circuit.forward_len() != 0 {
                return None;
            }
            point = match step {
                Step::Write(next, dst, word) => {
                    slots[dst.index()] = word;
                    next
                }
                Step::Jump(target) => {
                    work.charge(argument_bits(program, &slots, point, &target.args)?)?;
                    program.jump(&mut slots, point, target)
                }
                Step::Transfer(next, writes) => {
                    for (dst, word) in writes {
                        slots[dst.index()] = word;
                    }
                    next
                }
                Step::Branch(..)
                | Step::Switch(..)
                | Step::Return(_)
                | Step::Indirect(..)
                | Step::CheckedTransfer(..)
                | Step::Fault(_)
                | Step::Inactive => return None,
            };
        }
        None
    }
}

fn agree<T: Copy + Eq>(joined: &mut Option<T>, incoming: Option<T>) -> Option<()> {
    if let Some(value) = incoming {
        if joined.is_some_and(|previous| previous != value) {
            return None;
        }
        *joined = Some(value);
    }
    Some(())
}

fn fixed_address(addresses: &mut BTreeMap<Point, u128>, point: Point, address: &[Bit]) -> Option<()> {
    let address = definite(address)?;
    (*addresses.entry(point).or_insert(address) == address).then_some(())
}

/// The cells of a copy of the replay state: each slot, each bit of its word, and the private bytes.
fn state_cells(slots: &[Word], memory: &Memory<'_>) -> Option<usize> {
    let bits = slots.iter().map(Vec::len).sum::<usize>();
    slots.len().checked_add(bits)?.checked_add(memory.proof_copy_work())
}

#[derive(Clone, Copy)]
enum Atom {
    Number(u128),
    Factor { stage: u32, value: u128 },
    Residue { version: Wire },
}

#[derive(Clone, Copy)]
struct Product {
    left: Atom,
    right: Atom,
    width: Width,
}

#[derive(Clone, Copy)]
enum Marker {
    Product(Product),
    Factor { stage: u32, value: u128 },
}

struct Residue {
    version: Wire,
    bits: Word,
}

#[derive(Clone, Copy)]
enum FirstProduct {
    Square,
    Update,
}

#[derive(Default)]
struct Summary {
    base: Option<u128>,
    modulus: Option<u64>,
    initial: Option<u128>,
    unchanged: Option<u128>,
    squares: u32,
    shifts: usize,
    updates: usize,
}

struct Trace<'a> {
    exponent: &'a [Bit],
    assignment: usize,
    next_marker: Wire,
    markers: BTreeMap<Wire, Marker>,
    residue: Option<Residue>,
    equal_product: FirstProduct,
    ambiguous_first_product: bool,
    // A stage-zero product can precede the square that identifies its base.
    first_product: Option<(u128, u128)>,
    summary: Summary,
}

impl<'a> Trace<'a> {
    fn new(exponent: &'a [Bit], assignment: usize, next_marker: Wire, equal_product: FirstProduct) -> Self {
        Self {
            exponent,
            assignment,
            next_marker,
            markers: BTreeMap::new(),
            residue: None,
            equal_product,
            ambiguous_first_product: false,
            first_product: None,
            summary: Summary::default(),
        }
    }

    fn marker(&self, word: &[Bit]) -> Option<Marker> {
        let (wire, false) = word.first()?.wire()? else { return None };
        self.markers.get(&wire).copied()
    }

    fn product_marker(&self, word: &[Bit]) -> Option<Product> {
        let Marker::Product(product) = self.marker(word)? else { return None };
        let (start, false) = word[0].wire()? else { return None };
        (word.len() == product.width.bits() as usize
            && word.iter().enumerate().all(|(index, bit)| bit.wire() == Some((start + index as Wire, false))))
        .then_some(product)
    }

    fn mark(&mut self, marker: Marker) -> Option<Bit> {
        let wire = self.next_marker;
        self.next_marker = wire.checked_add(1)?;
        self.markers.insert(wire, marker);
        Some(Bit::input(wire))
    }

    fn literal(&self, bit: Bit) -> Option<bool> {
        if let Some(value) = bit.literal() {
            return Some(value);
        }
        let (wire, inverted) = bit.wire()?;
        if let Some(marker) = self.markers.get(&wire) {
            let Marker::Factor { value, .. } = *marker else { return None };
            return Some((value & 1 != 0) ^ inverted);
        }
        let position = self.exponent.iter().position(|bit| bit.wire() == Some((wire, false)))?;
        Some((self.assignment >> position & 1 != 0) ^ inverted)
    }

    fn number(&self, word: &[Bit]) -> Option<u128> {
        word.iter()
            .enumerate()
            .try_fold(0, |number, (index, &bit)| Some(number | (u128::from(self.literal(bit)?) << index)))
    }

    fn atom(&self, word: Word) -> Option<Atom> {
        if let Some(residue) = &self.residue
            && same_padded(&residue.bits, &word)
        {
            return Some(Atom::Residue { version: residue.version });
        }
        let value = self.number(&word)?;
        if let Some(Marker::Factor { stage, value: original }) = self.marker(&word)
            && original == value
        {
            return Some(Atom::Factor { stage, value });
        }
        Some(Atom::Number(value))
    }

    fn concrete(&self, mut word: Word) -> Option<Word> {
        for bit in &mut word {
            *bit = Bit::Constant(self.literal(*bit)?);
        }
        Some(word)
    }

    fn binary(&self, circuit: &mut Circuit, op: BinOp, left: Word, right: Word) -> Option<Word> {
        arithmetic::fold_binary(circuit, op, &self.concrete(left)?, &self.concrete(right)?)
    }

    fn exponent_stage(&self, word: &[Bit]) -> Option<usize> {
        (0..self.exponent.len()).find(|&stage| same_padded(&self.exponent[stage..], word))
    }

    fn record_shift(&mut self, stage: usize, amount: usize) {
        let end = (stage + amount).min(self.exponent.len());
        self.summary.shifts |= ((1 << end) - 1) ^ ((1 << stage) - 1);
    }

    fn product(&mut self, left: Atom, right: Atom, width: Width) -> Option<Word> {
        let start = self.next_marker;
        let end = start.checked_add(Wire::from(width.bits()))?;
        self.markers.insert(start, Marker::Product(Product { left, right, width }));
        self.next_marker = end;
        Some((start..end).map(Bit::input).collect())
    }

    // Equal definite operands admit both stage-zero roles until one has
    // been used. The later uses of the two marked results and the return
    // certify which interpretation works.
    fn first_square(&mut self) -> bool {
        if self.summary.squares != 0 {
            return false;
        }
        if self.summary.updates != 0 {
            return true;
        }
        self.ambiguous_first_product = true;
        matches!(self.equal_product, FirstProduct::Square)
    }

    fn reduce(&mut self, product: Product, modulus: u64, width: Width) -> Option<Word> {
        let n = u128::from(modulus);
        if modulus < 2 || product.width != width || width.mask() < n - 1 {
            return None;
        }
        agree(&mut self.summary.modulus, Some(modulus))?;
        let square = match (product.left, product.right) {
            (Atom::Number(a), Atom::Number(b)) if a == b && self.first_square() => Some((0, a)),
            (Atom::Factor { stage, value }, Atom::Factor { stage: same, value: other })
                if stage == same && value == other =>
            {
                Some((stage, value))
            }
            (Atom::Number(_) | Atom::Factor { .. } | Atom::Residue { .. }, _) => None,
        };
        if let Some((stage, value)) = square {
            if stage != self.summary.squares || stage as usize >= self.exponent.len() {
                return None;
            }
            if stage == 0 {
                agree(&mut self.summary.base, Some(value))?;
            }
            let square = value.checked_mul(value)?;
            if square > width.mask() {
                return None;
            }
            self.summary.squares += 1;
            let value = square % n;
            let mut word = constant(value, width.bits() as usize);
            word[0] = self.mark(Marker::Factor { stage: stage + 1, value })?;
            return Some(word);
        }

        let (stage, factor) = match (product.left, product.right) {
            (Atom::Factor { stage, value }, Atom::Residue { version })
            | (Atom::Residue { version }, Atom::Factor { stage, value })
                if self.residue.as_ref().is_some_and(|residue| residue.version == version) =>
            {
                (stage, value)
            }
            (Atom::Factor { stage, value }, Atom::Number(initial))
            | (Atom::Number(initial), Atom::Factor { stage, value })
                if self.residue.is_none() =>
            {
                agree(&mut self.summary.initial, Some(initial))?;
                (stage, value)
            }
            (Atom::Number(a), Atom::Number(b)) if self.residue.is_none() => {
                self.first_product = Some((a, b));
                (0, a.max(b))
            }
            (Atom::Number(_) | Atom::Factor { .. } | Atom::Residue { .. }, _) => return None,
        };
        if stage as usize >= self.exponent.len()
            || self.summary.updates >> stage != 0
            || (n - 1).checked_mul(factor)? > width.mask()
        {
            return None;
        }
        self.summary.updates |= 1 << stage;
        let version = self.next_marker;
        let probe_end = version.checked_add(modular::width(modulus) as Wire)?;
        let probe = (version..probe_end).map(Bit::input).collect::<Word>();
        self.next_marker = probe_end;
        self.residue = Some(Residue { version, bits: probe.clone() });
        let mut word = probe;
        word.resize(width.bits() as usize, ZERO);
        Some(word)
    }

    fn finish(&mut self, output: Word) -> Option<()> {
        if let Some(residue) = &self.residue {
            // All bits of the return must carry the latest residue, padded
            // only with zeroes. In particular, this checks every block field.
            if !same_padded(&residue.bits, &output) {
                return None;
            }
        } else {
            let (low, high) = output.split_at(output.len().min(u128::BITS as usize));
            if high.iter().any(|bit| !bit.is_zero()) {
                return None;
            }
            self.summary.unchanged = Some(definite(low)?);
        }
        if let Some((left, right)) = self.first_product {
            let base = self.summary.base?;
            let initial = if left == base {
                right
            } else if right == base {
                left
            } else {
                return None;
            };
            agree(&mut self.summary.initial, Some(initial))?;
        }
        Some(())
    }
}

fn same_padded(value: &[Bit], padded: &[Bit]) -> bool {
    padded.len() >= value.len()
        && same_word(value, &padded[..value.len()])
        && padded[value.len()..].iter().all(|bit| bit.is_zero())
}
