//! Little-endian words whose bits are constants or qubit values.

use std::ops::Range;
use std::panic::Location;

use bennett_exec::{BlockOp, GateBlock, GateOp, Wire};
use bennett_ir::{FixedGate, Gate};

use crate::reuse::Holders;

use super::ApplyError;

pub(super) use super::identity::Bit;
use super::identity::{Generation, Identity};
use super::profile::{Mark, Sources};
use super::truth::Tables;

pub(super) const ZERO: Bit = Bit::Constant(false);
pub(super) const ONE: Bit = Bit::Constant(true);
const X: Gate = Gate::Fixed(FixedGate::X);

pub(super) type Word = Vec<Bit>;

/// The word of `width` bits holding `value`, 0 above bit 127.
pub(super) fn constant(value: u128, width: usize) -> Word {
    (0..width).map(|bit| Bit::Constant(bit < u128::BITS as usize && value >> bit & 1 != 0)).collect()
}

/// The value of a word whose bits are all constants and which fits 128 bits (an apply to a block's out
/// fields can be wider: such a word has no value here).
pub(super) fn definite(word: &[Bit]) -> Option<u128> {
    if word.len() > u128::BITS as usize {
        return None;
    }
    word.iter().enumerate().try_fold(0, |value, (index, bit)| bit.literal().map(|set| value | u128::from(set) << index))
}

/// The symbolic bits left in the XOR of `bits` after equal and opposite ones cancel, and whether to
/// complement their XOR.
pub(super) fn distinct_terms(bits: &[Bit]) -> (Vec<Bit>, bool) {
    let mut terms = Vec::<Bit>::new();
    let mut inverted = false;
    for &bit in bits {
        if let Some(value) = bit.literal() {
            inverted ^= value;
        } else if let Some(index) = terms.iter().position(|term| term.same_value(bit) || term.same_value(bit.not())) {
            inverted ^= !terms.remove(index).same_value(bit);
        } else {
            terms.push(bit);
        }
    }
    (terms, inverted)
}

pub(super) struct Circuit {
    start: Wire,
    next: Option<Wire>,
    peak: Option<Wire>,
    gates: Vec<GateOp>,
    // Where the gates come from.
    pub(super) sources: Sources,
    generation: Generation,
    // The wires' values for every assignment of the inputs, from `evaluate` on.
    tables: Option<Tables>,
    // A trial evaluates its gates and records none.
    trial: bool,
}

#[derive(Clone)]
pub(super) struct Checkpoint {
    next: Option<Wire>,
    peak: Option<Wire>,
    gates: usize,
    sources: Mark,
}

impl Circuit {
    pub(super) fn new(start: Wire) -> Self {
        Self {
            start,
            next: Some(start),
            peak: Some(start),
            gates: Vec::new(),
            sources: Sources::default(),
            generation: Generation::next(),
            tables: None,
            trial: false,
        }
    }

    pub(super) fn fresh(&mut self) -> Wire {
        // A range ending at MAX is valid. Allocating MAX itself would need an end past it.
        let wire = self.next.unwrap_or(Wire::MAX);
        self.next = wire.checked_add(1);
        self.peak = self.peak.zip(self.next).map(|(peak, next)| peak.max(next));
        wire
    }

    // Publish a newly computed immutable wire in the current allocation lifetime.
    pub(super) fn value(&self, wire: Wire) -> Bit {
        Bit::produced(wire, self.generation)
    }

    #[track_caller]
    fn flip(&mut self, target: Wire, controls: Vec<Wire>) {
        // A failed allocation gives a placeholder wire, which has no table.
        if self.fits()
            && let Some(tables) = &mut self.tables
        {
            tables.flip(target, &controls);
        }
        if !self.trial {
            self.gates.push(GateOp { kind: X, target, controls });
            self.sources.push(Location::caller());
        }
    }

    /// Evaluates the gates so far, and from now on each new one, for every assignment of `inputs`. Does
    /// nothing if there are too many of them.
    pub(super) fn evaluate(&mut self, inputs: impl IntoIterator<Item = Wire>) {
        self.tables = Tables::new(inputs);
        if let Some(tables) = &mut self.tables {
            for gate in &self.gates {
                tables.flip(gate.target, &gate.controls);
            }
        }
    }

    pub(super) fn stop_evaluating(&mut self) {
        if let Some(tables) = self.tables.take() {
            debug_assert!(!self.fits() || tables.are_after(&self.gates));
        }
    }

    /// `bit`, or its value if that is known to be the same for every input with `running` set.
    pub(super) fn known(&self, bit: Bit, running: Bit) -> Bit {
        let value = self.tables.as_ref().and_then(|tables| tables.known(bit, tables.bit(running)));
        value.map_or(bit, Bit::Constant)
    }

    /// The bits that hold the word `emit` gives for every input with `running` set, if the gates are being
    /// evaluated. Nothing is emitted.
    pub(super) fn width(&mut self, running: Bit, emit: impl FnOnce(&mut Self) -> Word) -> Option<usize> {
        self.tables.as_ref()?;
        let checkpoint = self.checkpoint();
        self.trial = true;
        let word = emit(self);
        self.trial = false;
        let width = self.fits().then(|| {
            word.iter().rposition(|&bit| !self.known(bit, running).is_zero()).map_or(0, |highest| highest + 1)
        });
        self.rewind(checkpoint);
        width
    }

    pub(super) fn checkpoint(&self) -> Checkpoint {
        Checkpoint { next: self.next, peak: self.peak, gates: self.gates.len(), sources: self.sources.mark() }
    }

    // The in-place update uses the saved allocator state without copying the
    // already emitted prefix. Its gates start a separate suffix.
    pub(super) fn suffix(&self, checkpoint: &Checkpoint) -> Self {
        Self {
            start: self.start,
            next: checkpoint.next,
            peak: checkpoint.peak,
            gates: Vec::new(),
            sources: Sources::default(),
            generation: Generation::next(),
            tables: None,
            trial: false,
        }
    }

    /// Takes the gates since `checkpoint` out and rewinds to it. `replace_after` puts them back.
    pub(super) fn detach(&mut self, checkpoint: &Checkpoint) -> Self {
        let taken = Self {
            next: self.next,
            peak: self.peak,
            gates: self.gates.split_off(checkpoint.gates),
            sources: self.sources.split_off(checkpoint.sources),
            ..self.suffix(checkpoint)
        };
        self.rewind(checkpoint.clone());
        taken
    }

    pub(super) fn replace_after(&mut self, checkpoint: Checkpoint, mut suffix: Self) {
        self.gates.truncate(checkpoint.gates);
        self.gates.append(&mut suffix.gates);
        std::mem::swap(&mut self.gates, &mut suffix.gates);
        self.sources.truncate(checkpoint.sources);
        self.sources.append(&mut suffix.sources);
        std::mem::swap(&mut self.sources, &mut suffix.sources);
        *self = suffix;
    }

    pub(super) fn rewind(&mut self, checkpoint: Checkpoint) {
        self.next = checkpoint.next;
        self.peak = checkpoint.peak;
        self.gates.truncate(checkpoint.gates);
        self.sources.truncate(checkpoint.sources);
        self.release();
        self.generation = Generation::next();
    }

    #[track_caller]
    pub(super) fn xor_into(&mut self, target: Wire, value: Bit, enabled: Bit) {
        let mut controls = Vec::new();
        for bit in [value, enabled] {
            match bit.literal() {
                Some(false) => return,
                Some(true) => continue,
                None => {}
            }
            // Deduplicate operands of this physical gate, including the
            // mutable work wires of an in-place update.
            let (wire, inverted) = bit.wire().expect("a nonliteral control has a wire");
            if controls.contains(&(wire, !inverted)) {
                return;
            }
            if !controls.contains(&(wire, inverted)) {
                controls.push((wire, inverted));
            }
        }
        for &(wire, inverted) in &controls {
            if inverted {
                self.flip(wire, Vec::new());
            }
        }
        self.flip(target, controls.iter().map(|&(wire, _)| wire).collect());
        for &(wire, inverted) in controls.iter().rev() {
            if inverted {
                self.flip(wire, Vec::new());
            }
        }
    }

    #[track_caller]
    pub(super) fn and(&mut self, left: Bit, right: Bit) -> Bit {
        if left.same_value(right.not()) || left.is_zero() || right.is_zero() {
            return ZERO;
        }
        if left.is_one() || left.same_value(right) {
            return right;
        }
        if right.is_one() {
            return left;
        }
        let wire = self.fresh();
        self.xor_into(wire, left, right);
        self.value(wire)
    }

    #[track_caller]
    pub(super) fn xor(&mut self, left: Bit, right: Bit) -> Bit {
        let (terms, inverted) = distinct_terms(&[left, right]);
        match terms.as_slice() {
            [] => Bit::Constant(inverted),
            &[bit] => bit.with_flip(inverted),
            terms => {
                let wire = self.fresh();
                self.xor_onto(self.value(wire), terms).with_flip(inverted)
            }
        }
    }

    /// The XOR of `held` and `terms` on the wire of `held`, whose old value nothing reads again.
    #[track_caller]
    pub(super) fn xor_onto(&mut self, held: Bit, terms: &[Bit]) -> Bit {
        let (target, mut inverted) = held.wire().expect("a held bit has a wire");
        for bit in terms {
            let (control, complement) = bit.wire().expect("a symbolic bit has a wire");
            self.flip(target, vec![control]);
            inverted ^= complement;
        }
        Bit::produced(target, Generation::next()).with_flip(inverted)
    }

    #[track_caller]
    pub(super) fn select(&mut self, condition: Bit, yes: Bit, no: Bit) -> Bit {
        if condition.is_one() || yes.same_value(no) {
            return yes;
        }
        if condition.is_zero() {
            return no;
        }
        match (yes.literal(), no.literal()) {
            (Some(false), _) => self.and(condition.not(), no),
            (Some(true), _) => self.and(condition.not(), no.not()).not(),
            (_, Some(false)) => self.and(condition, yes),
            (_, Some(true)) => self.and(condition, yes.not()).not(),
            (None, None) if yes.same_value(no.not()) => self.xor(no, condition),
            // An operand that is the condition itself is read only where its value is known.
            (None, None) if yes.same_value(condition) => self.select(condition, ONE, no),
            (None, None) if yes.same_value(condition.not()) => self.select(condition, ZERO, no),
            (None, None) if no.same_value(condition) => self.select(condition, yes, ZERO),
            (None, None) if no.same_value(condition.not()) => self.select(condition, yes, ONE),
            (None, None) => {
                // `no XOR condition AND (yes XOR no)`
                let wire = self.fresh();
                self.with_difference(yes, no, |circuit, different| circuit.xor_into(wire, different, condition));
                self.xor_into(wire, no, ONE);
                self.value(wire)
            }
        }
    }

    /// Emits `emit` with the XOR of two symbolic bits of different sources, held on the wire of `held`
    /// meanwhile. `emit` may not use that wire otherwise.
    pub(super) fn with_difference(&mut self, held: Bit, other: Bit, emit: impl FnOnce(&mut Self, Bit)) {
        let (target, held_inverted) = held.wire().expect("a symbolic bit has a wire");
        let (control, other_inverted) = other.wire().expect("a symbolic bit has a wire");
        self.flip(target, vec![control]);
        emit(self, Bit::produced(target, Generation::next()).with_flip(held_inverted ^ other_inverted));
        self.flip(target, vec![control]);
    }

    /// Emits `emit` with the AND of `bits`, computed into fresh wires that are cleared again afterwards, so
    /// the conjunction leaves no scratch behind wherever it is used. Constant operands take no wires: with
    /// one symbolic operand, or none, no gate is added.
    #[track_caller]
    pub(super) fn under_all(&mut self, bits: &[Bit], emit: impl FnOnce(&mut Self, Bit)) {
        let mut computed = Vec::new();
        let mut all = ONE;
        for &bit in bits {
            all = if all.is_zero() || bit.is_zero() {
                ZERO
            } else if all.is_one() || all.same_value(bit) {
                bit
            } else if bit.is_one() {
                all
            } else {
                let wire = self.fresh();
                self.xor_into(wire, all, bit);
                computed.push((wire, all, bit));
                self.value(wire)
            };
        }
        emit(self, all);
        for (wire, left, right) in computed.into_iter().rev() {
            self.xor_into(wire, left, right);
        }
    }

    #[track_caller]
    pub(super) fn copy(&mut self, target: Range<Wire>, word: &[Bit], enabled: Bit) {
        for (wire, &bit) in target.zip(word) {
            self.xor_into(wire, bit, enabled);
        }
    }

    #[cfg(test)]
    #[track_caller]
    pub(super) fn retain_copy(&mut self, bit: Bit) -> Bit {
        let wire = self.fresh();
        self.xor_into(wire, bit, ONE);
        bit.copied(wire, self.generation)
    }

    // Reserve the result before computing, then clear and reuse all later wires.
    pub(super) fn clean_word(&mut self, width: usize, compute: impl FnOnce(&mut Self) -> Word) -> Word {
        let checkpoint = self.checkpoint();
        // The reservation counts toward the peak only if the result needs wires.
        self.next = self.next.and_then(|next| next.checked_add(width as Wire));
        let temporary = self.next;
        let start = self.forward_len();
        let mut computed = compute(self);
        computed.resize(width, ZERO);
        // Failed allocations use a placeholder wire. Equality involving it
        // cannot prove that the speculative computation is safe to erase.
        if self.peak.is_none() {
            return computed;
        }
        if let Some(value) = definite(&computed) {
            self.rewind(checkpoint);
            return constant(value, width);
        }
        let Some((first, temporary)) = checkpoint.next.zip(temporary) else {
            self.peak = None;
            return computed;
        };
        self.peak = self.peak.map(|peak| peak.max(temporary));
        let end = self.forward_len();
        let result_generation = Generation::next();
        let result = (first..temporary)
            .zip(computed)
            .map(|(wire, value)| match value.identity() {
                Identity::Literal(literal) => Bit::Constant(literal),
                Identity::Source(source, _) => {
                    self.xor_into(wire, value, ONE);
                    // Only a copy of a source that predates this computation
                    // survives its local reversal.
                    if source.precedes(first) {
                        value.copied(wire, result_generation)
                    } else {
                        Bit::produced(wire, result_generation)
                    }
                }
            })
            .collect();
        for index in (start..end).rev() {
            self.gates.push(self.gates[index].clone());
            self.sources.repeat(index);
        }
        self.next = Some(temporary);
        self.release();
        self.generation = result_generation;
        result
    }

    // The free wires hold 0 again.
    fn release(&mut self) {
        if let (Some(tables), Some(next)) = (&mut self.tables, self.next) {
            tables.release(next);
        }
    }

    pub(super) fn fits(&self) -> bool {
        self.peak.is_some()
    }

    pub(super) fn scratch_end(&self) -> Option<Wire> {
        self.next
    }

    /// To read this circuit's gates from the first on.
    pub(super) fn holders(&self) -> Holders {
        Holders::new(self.start..Wire::MAX)
    }

    pub(super) fn forward_gates(&self) -> &[GateOp] {
        &self.gates
    }

    pub(super) fn before(&self, checkpoint: &Checkpoint) -> &[GateOp] {
        &self.gates[..checkpoint.gates]
    }

    pub(super) fn forward_len(&self) -> usize {
        self.gates.len()
    }

    pub(super) fn fits_at(&self, start: Wire) -> bool {
        self.peak.is_some_and(|end| start.checked_add(end - self.start).is_some())
    }

    /// The number of wires before the scratch wires.
    pub(super) fn interface(&self) -> Wire {
        self.start
    }

    pub(super) fn peak_scratch(&self) -> Option<Wire> {
        self.peak.map(|end| end - self.start)
    }

    pub(super) fn finish(self, forward_len: usize, name: &str) -> Result<GateBlock, ApplyError> {
        self.finish_placed(forward_len, name, std::convert::identity)
    }

    pub(super) fn finish_placed(
        mut self,
        forward_len: usize,
        name: &str,
        place: impl Fn(Wire) -> Wire,
    ) -> Result<GateBlock, ApplyError> {
        let scratch = place(self.start)..place(self.peak.ok_or(ApplyError::WireSpace)?);
        for gate in &mut self.gates {
            gate.target = place(gate.target);
            for control in &mut gate.controls {
                *control = place(*control);
            }
        }
        self.sources.finish(forward_len, &place);
        self.gates.reserve(forward_len);
        for index in (0..forward_len).rev() {
            self.gates.push(self.gates[index].clone());
        }
        let ops = [BlockOp::Allocate(scratch.clone())]
            .into_iter()
            .chain(self.gates.into_iter().map(BlockOp::Gate))
            .chain([BlockOp::ReleaseZero(scratch)]);
        Ok(GateBlock::from_ops(name, ops))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::gadget_tests::check;

    #[test]
    fn a_choice_between_two_bits_takes_one_toffoli_and_one_wire() {
        // Every polarity of three bits, each on its own wire or on the wire of an earlier one.
        for wires in [[0, 1, 2], [0, 0, 1], [0, 1, 0], [0, 1, 1], [0, 0, 0]] {
            let args = wires.into_iter().max().expect("three bits") as usize + 1;
            for flips in 0..8 {
                let bits: [Bit; 3] = std::array::from_fn(|i| Bit::input(wires[i]).with_flip(flips >> i & 1 != 0));
                let mut circuit = Circuit::new(args as Wire);
                let result = vec![circuit.select(bits[0], bits[1], bits[2])];
                let scratch = circuit.peak_scratch().expect("few wires");
                let [yes_known, no_known, opposite] =
                    [wires[0] == wires[1], wires[0] == wires[2], wires[1] == wires[2]];
                let toffolis = usize::from(!opposite && !(yes_known && no_known));
                assert!(scratch <= 1, "{wires:?} {flips}");
                let cnots = circuit.forward_gates().iter().filter(|gate| gate.controls.len() == 1).count();
                let expected = match (yes_known || no_known, opposite) {
                    (true, _) => 0,
                    (false, true) => 2,
                    (false, false) => 3,
                };
                assert!(cnots <= expected, "{wires:?} {flips}: {cnots} CNOTs");
                let block = circuit.finish(0, "select").expect("valid gadget wires");
                for values in 0..1u128 << args {
                    let value = |i: usize| values >> wires[i] & 1 ^ flips >> i & 1;
                    let expected = if value(0) == 1 { value(1) } else { value(2) };
                    check(&block, &result, &[(args, values)], expected, toffolis);
                }
            }
        }
    }
}
