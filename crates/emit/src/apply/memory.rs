//! Private byte versions, retained through the inverse of the applied call.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use bennett_exec::{ApplyMemory, Wire};
use bennett_ir::{DataSegment, Fault, Predicate, Width};

use super::bits::{Bit, Circuit, ONE, Word, ZERO, constant, definite};
use super::identity::Identity;
use super::{ApplyInput, Argument, arithmetic};

pub(super) const DISPATCH_REQUIRED: &str = "private memory in the step machine";

/// Additional circuit resources used by the private byte map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryCounts {
    /// Scratch wires for accesses and versions retained through the inverse.
    pub retained_scratch_qubits: usize,
    /// X, CNOT and Toffoli gates for accesses and versions, including their inverse.
    pub gates: usize,
    /// Largest number of symbolic bits in the current byte versions at one time.
    pub peak_nonconstant_bits: usize,
    /// Load dispatches with more than one possible address.
    pub varying_loads: usize,
    /// Store dispatches with more than one possible address.
    pub varying_stores: usize,
    /// Sum of the in-bounds candidate span sizes, counting overlapping spans separately.
    pub candidate_bytes: usize,
    /// Toffolis for varying-address checks and selection, including their inverse.
    pub address_toffolis: usize,
    /// Scratch wires retained by varying-address checks and selection.
    pub address_scratch_qubits: usize,
}

impl fmt::Display for MemoryCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            concat!(
                "{} retained memory scratch qubits, {} memory gates, {} peak nonconstant memory bits, ",
                "{} varying loads, {} varying stores, {} candidate bytes, ",
                "{} address selection Toffolis, {} retained address selection scratch qubits"
            ),
            self.retained_scratch_qubits,
            self.gates,
            self.peak_nonconstant_bits,
            self.varying_loads,
            self.varying_stores,
            self.candidate_bytes,
            self.address_toffolis,
            self.address_scratch_qubits
        )
    }
}

pub(super) type Byte = [Bit; 8];

pub(super) enum AccessError {
    Inactive,
    MissingMemory,
    Address,
    Fault(Fault),
}

pub(super) struct Access<T> {
    pub(super) value: T,
    pub(super) succeeded: Bit,
    pub(super) faults: Vec<(Bit, Fault)>,
}

impl<T> Access<T> {
    fn fixed(value: T) -> Self {
        Self { value, succeeded: ONE, faults: Vec::new() }
    }
}

enum ResolvedAddress<'a> {
    Fixed(u64, &'a [u8]),
    Choices(AddressChoices<'a>),
}

struct AddressChoices<'a> {
    valid: Vec<(u64, &'a [u8])>,
    held: Vec<u64>,
    last_if_outside: Option<u64>,
}

struct ByteWrites {
    initial: u8,
    alternatives: Vec<(Bit, Byte)>,
    varying: bool,
}

pub(super) struct Memory<'a> {
    base: Option<ApplyMemory<'a>>,
    declarations: &'a [DataSegment],
    fixed_stores: bool,
    bytes: BTreeMap<u64, Byte>,
    counts: MemoryCounts,
    current_bits: usize,
    shared_version: u32,
    pending: BTreeMap<u64, ByteWrites>,
    proof: Option<AddressProof>,
    budget: u64,
}

impl<'a> Memory<'a> {
    pub(super) fn new(input: &ApplyInput<'a>, fixed_stores: bool) -> Self {
        Self {
            base: input.memory,
            declarations: &input.module.data,
            fixed_stores,
            bytes: BTreeMap::new(),
            counts: MemoryCounts::default(),
            current_bits: 0,
            shared_version: 0,
            pending: BTreeMap::new(),
            proof: input.memory.and_then(|_| AddressProof::new(register_wires(input.args))),
            budget: u64::MAX,
        }
    }

    /// Starts the private memory with `bytes` at their addresses (an apply's *in* fields with their qubits)
    /// in place of the memory at entry, and proves addresses over the `inputs` wires those bytes hold.
    pub(super) fn seed(&mut self, bytes: Vec<(u64, Byte)>, inputs: impl IntoIterator<Item = Wire>) {
        for (address, byte) in bytes {
            self.current_bits += symbolic_bits(&byte);
            if let Some(old) = self.bytes.insert(address, byte) {
                self.current_bits -= symbolic_bits(&old);
            }
        }
        self.counts.peak_nonconstant_bits = self.counts.peak_nonconstant_bits.max(self.current_bits);
        self.proof = self.base.and_then(|_| AddressProof::new(inputs));
    }

    /// The current bits of each field `(address, bits)`, in order: the fields' values as the private memory
    /// holds them now. A byte no store reached is the memory's at entry, which holds no qubit in a block.
    pub(super) fn extract(&self, fields: &[(u64, usize)]) -> Word {
        let mut word = Word::new();
        for &(address, bits) in fields {
            for start in (0..bits).step_by(8) {
                #[cfg(test)]
                super::modular_loop::tests::record_exit_read();
                let at = address + (start / 8) as u64;
                let initial = self.base.and_then(|base| base.read(at, Width::BYTE).ok()).map_or(0, |bytes| bytes[0]);
                word.extend(self.byte(at, initial).into_iter().take(bits - start));
            }
        }
        word
    }

    pub(super) fn counts(&self) -> MemoryCounts {
        self.counts
    }

    /// Readies the replay for the route that makes copies where execution reaches them, where it also decides
    /// dispatch edges: over the register form's argument `wires` if the memory has none (no memory), and
    /// without the gate count at which it otherwise stops proving.
    pub(super) fn replay_for_dispatch(&mut self, wires: Option<Vec<Wire>>) {
        if self.proof.is_none()
            && let Some(wires) = wires
        {
            self.proof = AddressProof::new(wires);
        }
        if let Some(proof) = &mut self.proof {
            proof.dispatch = dispatch_inputs(proof.inputs.len(), self.budget).is_some();
        }
    }

    /// Words the replay has computed: one per gate replayed per word of assignments.
    pub(super) fn replay_words(&self) -> usize {
        self.proof.as_ref().map_or(0, |proof| proof.words)
    }

    /// Whether some input `enabled` selects has `condition` 1, and whether some has it 0; `None` without a
    /// replay.
    pub(super) fn split(&mut self, circuit: &Circuit, enabled: Bit, condition: Bit) -> Option<(bool, bool)> {
        let proof = self.proof.as_mut().filter(|proof| proof.dispatch)?;
        let mask = match proof.active(circuit, enabled, usize::MAX) {
            Ok(Some(mask)) => mask,
            Ok(None) => return None,
            Err(_) => return Some((false, false)),
        };
        let (one, zero) = proof.polarities(condition, &mask);
        Some((one, zero))
    }

    /// Whether `enabled` is 1 on some input; `None` without a replay.
    pub(super) fn holds_input(&mut self, circuit: &Circuit, enabled: Bit) -> Option<bool> {
        self.split(circuit, ONE, enabled).map(|(one, _)| one)
    }

    /// The values `word` has on the inputs `enabled` selects (none if it selects none); `None` without a replay.
    pub(super) fn values_under(&mut self, circuit: &Circuit, word: &[Bit], enabled: Bit) -> Option<BTreeSet<u128>> {
        let proof = self.proof.as_mut().filter(|proof| proof.dispatch)?;
        match proof.values_under(circuit, word, enabled, usize::MAX) {
            Ok(values) => values,
            Err(_) => Some(BTreeSet::new()),
        }
    }

    pub(super) fn proof_copy_work(&self) -> usize {
        self.bytes.len() * 9
    }

    // A speculative exit uses arbitrary symbolic residue wires. Address replay
    // cannot evaluate those wires, so it may only use the symbolic address bounds.
    pub(super) fn fork_for_exit(&self) -> Self {
        debug_assert!(self.pending.is_empty());
        Self {
            base: self.base,
            declarations: self.declarations,
            fixed_stores: self.fixed_stores,
            bytes: self.bytes.clone(),
            counts: MemoryCounts::default(),
            current_bits: self.current_bits,
            shared_version: self.shared_version,
            pending: BTreeMap::new(),
            proof: None,
            budget: self.budget,
        }
    }

    pub(super) fn load(
        &mut self,
        circuit: &mut Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
    ) -> Result<Access<Word>, AccessError> {
        let choices = match self.resolve(circuit, address, guard, width)? {
            ResolvedAddress::Fixed(address, bytes) => return Ok(Access::fixed(self.word(address, bytes, width))),
            ResolvedAddress::Choices(choices) => choices,
        };
        self.counts.varying_loads += 1;
        let gates = circuit.forward_len();
        let scratch = circuit.scratch_end();
        let (succeeded, faults) = choices.status(circuit, address);
        let candidates: Vec<_> = choices
            .valid
            .into_iter()
            .map(|(candidate, bytes)| (candidate, self.word(candidate, bytes, width)))
            .collect();
        let mut copies = Vec::new();
        let word = if let Some((_, first)) = candidates.first() {
            first
                .iter()
                .enumerate()
                .map(|(index, &bit)| {
                    if bit.literal().is_some() && candidates.iter().all(|(_, word)| word[index].same_value(bit)) {
                        return bit;
                    }
                    let wire = circuit.fresh();
                    copies.push((index, wire));
                    circuit.value(wire)
                })
                .collect()
        } else {
            vec![ZERO; width.bits() as usize]
        };
        for (candidate, value) in candidates {
            if copies.iter().any(|&(index, _)| !value[index].is_zero()) {
                let selected = address_equal(circuit, address, candidate);
                for &(index, target) in &copies {
                    circuit.xor_into(target, value[index], selected);
                }
            }
        }
        self.account(circuit, scratch, gates, true);
        Ok(Access { value: word, succeeded, faults })
    }

    fn word(&self, address: u64, bytes: &[u8], width: Width) -> Word {
        bytes
            .iter()
            .enumerate()
            .flat_map(|(offset, &byte)| self.byte(address + offset as u64, byte))
            .take(width.bits() as usize)
            .collect()
    }

    pub(super) fn store(
        &mut self,
        circuit: &mut Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
        mut value: Word,
    ) -> Result<Access<()>, AccessError> {
        value.resize(width.bytes() as usize * 8, ZERO);
        let choices = match self.resolve(circuit, address, guard, width)? {
            ResolvedAddress::Fixed(address, bytes) => {
                self.queue(address, bytes, guard, &value, false);
                return Ok(Access::fixed(()));
            }
            ResolvedAddress::Choices(choices) => choices,
        };
        self.counts.varying_stores += 1;
        let gates = circuit.forward_len();
        let scratch = circuit.scratch_end();
        let (succeeded, faults) = choices.status(circuit, address);
        for (candidate, bytes) in choices.valid {
            let selected = address_equal(circuit, address, candidate);
            let selected = circuit.and(guard, selected);
            self.queue(candidate, bytes, selected, &value, true);
        }
        self.account(circuit, scratch, gates, true);
        Ok(Access { value: (), succeeded, faults })
    }

    fn resolve(
        &mut self,
        circuit: &Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
    ) -> Result<ResolvedAddress<'a>, AccessError> {
        let base = self.base.ok_or(AccessError::MissingMemory)?;
        let fixed = |address| {
            base.read(address, width).map(|bytes| ResolvedAddress::Fixed(address, bytes)).map_err(AccessError::Fault)
        };
        let known = KnownAddresses::new(address, guard);
        if known.free == 0 {
            return fixed(known.fixed);
        }
        let last = base.byte_len().checked_sub(width.bytes()).ok_or(AccessError::Fault(Fault::OutOfBounds))?;
        let count = known.count_through(last);
        if count == 0 {
            return Err(AccessError::Fault(Fault::OutOfBounds));
        }
        // Without replay we visit each matching in-bounds start and check its span, even if
        // all bytes are held or no comparison or result-copy gate is needed.
        let allowance = count.saturating_mul(2);
        if let Some(proof) = &mut self.proof
            && let Some(addresses) = proof.values_under(circuit, address, guard, allowance)?
        {
            if addresses.len() == 1 {
                return fixed(*addresses.first().expect("one replayed address") as u64);
            }
            return self.choices(base, addresses.into_iter().map(|address| address as u64), width, last);
        }
        self.choices(base, known.through(last), width, last)
    }

    fn choices(
        &mut self,
        base: ApplyMemory<'a>,
        addresses: impl IntoIterator<Item = u64>,
        width: Width,
        last: u64,
    ) -> Result<ResolvedAddress<'a>, AccessError> {
        let mut choices = AddressChoices { valid: Vec::new(), held: Vec::new(), last_if_outside: None };
        for candidate in addresses {
            if candidate > last {
                choices.last_if_outside = Some(last);
                break;
            }
            self.counts.candidate_bytes = self.counts.candidate_bytes.saturating_add(width.bytes() as usize);
            match base.read(candidate, width) {
                Ok(bytes) => choices.valid.push((candidate, bytes)),
                Err(Fault::QubitMemoryAccess) => choices.held.push(candidate),
                Err(fault) => return Err(AccessError::Fault(fault)),
            }
        }
        if choices.valid.is_empty() {
            if choices.held.is_empty() {
                return Err(AccessError::Fault(Fault::OutOfBounds));
            }
            if choices.last_if_outside.is_none() {
                return Err(AccessError::Fault(Fault::QubitMemoryAccess));
            }
        }
        Ok(ResolvedAddress::Choices(choices))
    }

    fn declared(&self, first: u64, end: u64) -> bool {
        self.declarations.iter().any(|segment| first >= segment.address && end <= segment.address + segment.len())
    }

    fn byte(&self, address: u64, initial: u8) -> Byte {
        self.bytes
            .get(&address)
            .copied()
            .unwrap_or_else(|| std::array::from_fn(|bit| Bit::Constant(initial >> bit & 1 != 0)))
    }

    fn queue(&mut self, address: u64, bytes: &[u8], guard: Bit, value: &[Bit], varying: bool) {
        if !guard.is_zero() {
            for (offset, (&data, &initial)) in value.as_chunks::<8>().0.iter().zip(bytes).enumerate() {
                let updates = self.pending.entry(address + offset as u64).or_insert_with(|| ByteWrites {
                    initial,
                    alternatives: Vec::new(),
                    varying: false,
                });
                updates.alternatives.push((guard, data));
                updates.varying |= varying;
            }
        }
    }

    // Reads see the pre-tick map. Each touched byte gets one version at commit.
    pub(super) fn commit(&mut self, circuit: &mut Circuit) {
        for (address, pending) in std::mem::take(&mut self.pending) {
            let gates = circuit.forward_len();
            let scratch = circuit.scratch_end();
            let old = self.byte(address, pending.initial);
            let new = match pending.alternatives.as_slice() {
                [(guard, value)] if guard.literal() == Some(true) => value.map(|bit| self.store_bit(circuit, bit)),
                [(guard, value)] => std::array::from_fn(|i| circuit.select(*guard, value[i], old[i])),
                alternatives => {
                    // The queued writes record whether any varying store reached the byte.
                    // Keep the existing circuit choice for fixed writes to table data.
                    let fixed_only = !pending.varying && (self.fixed_stores || !self.declared(address, address + 1));
                    if fixed_only && let Some(folded) = self.fold_literal_writes(circuit, &old, alternatives) {
                        folded
                    } else {
                        select_byte(circuit, old, alternatives)
                    }
                }
            };
            self.current_bits -= symbolic_bits(&old);
            self.current_bits += symbolic_bits(&new);
            self.bytes.insert(address, new);
            self.account(circuit, scratch, gates, pending.varying);
        }
        self.counts.peak_nonconstant_bits = self.counts.peak_nonconstant_bits.max(self.current_bits);
    }

    fn store_bit(&mut self, circuit: &mut Circuit, bit: Bit) -> Bit {
        if let Some(value) = bit.literal() {
            return Bit::Constant(value);
        }
        if let (Some((_, false)), Some(version)) = (bit.wire(), self.shared_version.checked_add(1)) {
            // Keep the identity of the omitted copy for guarded selection.
            self.shared_version = version;
            bit.stored(version)
        } else {
            circuit.retain_copy(bit)
        }
    }

    // For disjoint write guards, a literal bit changes precisely when one
    // of the active writes differs from the old bit.
    fn fold_literal_writes(&mut self, circuit: &mut Circuit, old: &Byte, alternatives: &[(Bit, Byte)]) -> Option<Byte> {
        let old = definite(old)?;
        let writes = alternatives
            .iter()
            .map(|(guard, byte)| Some((*guard, old ^ definite(byte)?)))
            .collect::<Option<Vec<_>>>()?;
        let mut parities: Vec<(bool, Vec<usize>, Bit)> = Vec::new();
        Some(std::array::from_fn(|index| {
            let mask = 1 << index;
            let initial = old & mask != 0;
            let changes = writes
                .iter()
                .enumerate()
                .filter_map(|(write, &(_, delta))| (delta & mask != 0).then_some(write))
                .collect::<Vec<_>>();
            if let Some((_, _, bit)) = parities.iter().find(|(old, writes, _)| *old == initial && *writes == changes) {
                return self.store_bit(circuit, *bit);
            }
            let bit = self.guard_parity(circuit, initial, changes.iter().map(|&write| writes[write].0));
            parities.push((initial, changes, bit));
            bit
        }))
    }

    fn guard_parity(&mut self, circuit: &mut Circuit, mut inverted: bool, guards: impl Iterator<Item = Bit>) -> Bit {
        let mut terms = BTreeMap::new();
        for guard in guards {
            let (source, polarity) = match guard.identity() {
                Identity::Literal(value) => {
                    inverted ^= value;
                    continue;
                }
                Identity::Source(source, polarity) => (source, polarity),
            };
            if let Some((previous, _)) = terms.remove(&source) {
                inverted ^= previous ^ polarity;
            } else {
                terms.insert(source, (polarity, guard));
            }
        }
        // Resolve identities for cancellation and keep the original wires for emission.
        let bits = terms
            .into_values()
            .map(|(_, guard)| {
                let (_, complement) = guard.wire().expect("a symbolic guard");
                inverted ^= complement;
                guard.with_flip(complement)
            })
            .collect::<Vec<_>>();
        if bits.len() > 1 {
            let target = circuit.fresh();
            circuit.xor_into(target, Bit::Constant(inverted), ONE);
            for source in bits {
                circuit.xor_into(target, source, ONE);
            }
            circuit.value(target)
        } else if let Some(&source) = bits.first() {
            if inverted { circuit.retain_copy(source.not()) } else { self.store_bit(circuit, source) }
        } else {
            Bit::Constant(inverted)
        }
    }

    fn account(&mut self, circuit: &Circuit, first: Option<Wire>, gates: usize, varying: bool) {
        let retained = first.zip(circuit.scratch_end()).map_or(0, |(first, end)| (end - first) as usize);
        let emitted = &circuit.forward_gates()[gates..];
        self.counts.retained_scratch_qubits += retained;
        self.counts.gates += 2 * emitted.len();
        if varying {
            self.counts.address_scratch_qubits += retained;
            self.counts.address_toffolis += 2 * emitted.iter().filter(|gate| gate.controls.len() == 2).count();
        }
    }
}

fn select_byte(circuit: &mut Circuit, old: Byte, alternatives: &[(Bit, Byte)]) -> Byte {
    // A definite input dispatches one instruction per tick and has one address.
    // Its write guards are therefore disjoint even when the byte spans overlap.
    let keep_old = alternatives.iter().fold(ZERO, |touched, (select, _)| circuit.xor(touched, *select)).not();
    std::array::from_fn(|index| {
        let first = if keep_old.is_zero() { alternatives[0].1[index] } else { old[index] };
        if alternatives.iter().all(|(_, value)| value[index].same_version(first)) {
            return first;
        }
        let wire = circuit.fresh();
        circuit.xor_into(wire, old[index], keep_old);
        for &(select, value) in alternatives {
            circuit.xor_into(wire, value[index], select);
        }
        circuit.value(wire)
    })
}

fn address_equal(circuit: &mut Circuit, address: &[Bit], candidate: u64) -> Bit {
    arithmetic::compare(circuit, Predicate::Eq, address, &constant(u128::from(candidate), address.len()))
}

impl AddressChoices<'_> {
    fn status(&self, circuit: &mut Circuit, address: &[Bit]) -> (Bit, Vec<(Bit, Fault)>) {
        let outside = self.last_if_outside.map_or(ZERO, |last| {
            arithmetic::compare(circuit, Predicate::Ugt, address, &constant(u128::from(last), address.len()))
        });
        let held = if self.valid.is_empty() {
            outside.not()
        } else {
            self.held.iter().fold(ZERO, |held, &candidate| {
                let selected = address_equal(circuit, address, candidate);
                circuit.xor(held, selected)
            })
        };
        let succeeded = if self.valid.is_empty() { ZERO } else { circuit.and(outside.not(), held.not()) };
        let faults = [(outside, Fault::OutOfBounds), (held, Fault::QubitMemoryAccess)]
            .into_iter()
            .filter(|&(guard, _)| !guard.is_zero())
            .collect();
        (succeeded, faults)
    }
}

/// The wires of the register arguments, in order (a wire may repeat).
pub(super) fn register_wires(args: &[Argument]) -> impl Iterator<Item = Wire> + '_ {
    args.iter().flat_map(|arg| match arg {
        Argument::Register(wires) => wires.clone(),
        Argument::Value(_) => 0..0,
    })
}

fn symbolic_bits(byte: &Byte) -> usize {
    byte.iter().filter(|bit| bit.wire().is_some()).count()
}

/// An envelope of addresses consistent with the known bits and this access's guard.
struct KnownAddresses {
    fixed: u64,
    free: u64,
}

impl KnownAddresses {
    fn new(address: &[Bit], guard: Bit) -> Self {
        let mut known = Self { fixed: 0, free: 0 };
        for (index, &bit) in address.iter().enumerate() {
            let value = bit.literal().or_else(|| {
                if bit.same_value(guard) {
                    Some(true)
                } else if bit.same_value(guard.not()) {
                    Some(false)
                } else {
                    None
                }
            });
            match value {
                Some(true) => known.fixed |= 1 << index,
                Some(false) => {}
                None => known.free |= 1 << index,
            }
        }
        known
    }

    /// Count matching starts at most `last` without enumerating them. At each bit where an
    /// address can first be smaller than `last`, every assignment of the remaining free bits fits.
    fn count_through(&self, last: u64) -> usize {
        if self.fixed > last {
            return 0;
        }
        if self.fixed | self.free <= last {
            return 1usize.checked_shl(self.free.count_ones()).unwrap_or(usize::MAX);
        }
        let mut count = 0u128;
        let mut lower_free = self.free.count_ones();
        for index in (0..u64::BITS).rev() {
            let bit = 1 << index;
            let free = self.free & bit != 0;
            lower_free -= u32::from(free);
            let fixed = self.fixed & bit != 0;
            let at_limit = last & bit != 0;
            if at_limit && !fixed {
                count += 1 << lower_free;
            }
            if !free && fixed != at_limit {
                return usize::try_from(count).unwrap_or(usize::MAX);
            }
        }
        usize::try_from(count + 1).unwrap_or(usize::MAX)
    }

    /// The compatible starts in order, including the first above `last` if there is one.
    fn through(&self, last: u64) -> impl Iterator<Item = u64> {
        std::iter::successors(Some(0u64), move |&subset| {
            (subset != self.free && self.fixed | subset <= last).then(|| subset.wrapping_sub(self.free) & self.free)
        })
        .map(move |subset| self.fixed | subset)
    }
}

/// The number of definite inputs when activation can replay every dispatch.
pub(super) fn replayed_inputs(wires: impl IntoIterator<Item = Wire>) -> Option<usize> {
    dispatch_inputs(distinct_inputs(wires)?.len(), u64::MAX)
}

fn distinct_inputs(wires: impl IntoIterator<Item = Wire>) -> Option<BTreeSet<Wire>> {
    let mut inputs = BTreeSet::new();
    for wire in wires {
        inputs.insert(wire);
        if inputs.len() >= usize::BITS as usize {
            // The assignment count cannot be represented.
            return None;
        }
    }
    Some(inputs)
}

fn dispatch_inputs(distinct: usize, budget: u64) -> Option<usize> {
    let assignments = 1usize << distinct;
    let packs = assignments.div_ceil(PACK_BITS);
    // Admit one word per input cell (one for an empty interface) and per available
    // step. The same decision is made before route selection and during emission.
    (packs <= distinct.max(1) && packs as u64 <= budget).then_some(assignments)
}

struct AddressProof {
    inputs: Vec<Wire>,
    assignments: usize,
    wires: BTreeMap<Wire, Vec<u64>>,
    mask: Vec<u64>,
    read_gates: usize,
    dispatch: bool,
    /// One per gate replayed per word of assignments.
    words: usize,
}

const PACK_BITS: usize = u64::BITS as usize;

impl AddressProof {
    fn new(wires: impl IntoIterator<Item = Wire>) -> Option<Self> {
        let inputs: Vec<_> = distinct_inputs(wires)?.into_iter().collect();
        Some(Self {
            assignments: 1usize << inputs.len(),
            inputs,
            wires: BTreeMap::new(),
            mask: Vec::new(),
            read_gates: 0,
            dispatch: false,
            words: 0,
        })
    }

    fn domain_word(assignments: usize) -> u64 {
        if assignments < PACK_BITS { (1 << assignments) - 1 } else { u64::MAX }
    }

    fn input_word(index: usize, pack: usize, domain: u64) -> u64 {
        if index < PACK_BITS.ilog2() as usize {
            // Repeated runs of 2^index zeroes followed by that many ones.
            let run = 1 << index;
            ((u64::MAX / ((1 << run) + 1)) << run) & domain
        } else if pack >> (index - PACK_BITS.ilog2() as usize) & 1 != 0 {
            domain
        } else {
            0
        }
    }

    fn value(&self, bit: Bit, pack: usize, domain: u64) -> u64 {
        let Some((wire, inverted)) = bit.wire() else {
            return if bit.is_one() { domain } else { 0 };
        };
        let value = self.wires.get(&wire).map_or_else(
            || self.inputs.binary_search(&wire).ok().map_or(0, |index| Self::input_word(index, pack, domain)),
            |values| values[pack],
        );
        value ^ if inverted { domain } else { 0 }
    }

    fn active(&mut self, circuit: &Circuit, guard: Bit, allowance: usize) -> Result<Option<Vec<u64>>, AccessError> {
        let packs = self.assignments.div_ceil(PACK_BITS);
        let replayed = &circuit.forward_gates()[self.read_gates..];
        // One word for the query's guard plus a word per new gate in each pack.
        if packs > allowance / replayed.len().saturating_add(1) {
            return Ok(None);
        }
        let domain = Self::domain_word(self.assignments);
        self.mask.resize(packs, 0);
        for gate in replayed {
            self.mask.fill(domain);
            for &wire in &gate.controls {
                if let Some(values) = self.wires.get(&wire) {
                    for (mask, &value) in self.mask.iter_mut().zip(values) {
                        *mask &= value;
                    }
                } else if let Ok(index) = self.inputs.binary_search(&wire) {
                    for (pack, mask) in self.mask.iter_mut().enumerate() {
                        *mask &= Self::input_word(index, pack, domain);
                    }
                } else {
                    self.mask.fill(0);
                    break;
                }
            }
            let values =
                self.wires.entry(gate.target).or_insert_with(|| match self.inputs.binary_search(&gate.target) {
                    Ok(index) => (0..packs).map(|pack| Self::input_word(index, pack, domain)).collect(),
                    Err(_) => vec![0; packs],
                });
            for (value, &toggles) in values.iter_mut().zip(&self.mask) {
                *value ^= toggles;
            }
        }
        self.words = self.words.saturating_add(replayed.len().saturating_mul(packs));
        self.read_gates = circuit.forward_len();
        let active: Vec<_> = (0..packs).map(|pack| self.value(guard, pack, domain)).collect();
        if active.iter().all(|&mask| mask == 0) {
            return Err(AccessError::Inactive);
        }
        Ok(Some(active))
    }

    fn polarities(&self, bit: Bit, mask: &[u64]) -> (bool, bool) {
        if let Some(value) = bit.literal() {
            return (value, !value);
        }
        let domain = Self::domain_word(self.assignments);
        let mut one = false;
        let mut zero = false;
        for (pack, &enabled) in mask.iter().enumerate() {
            let value = self.value(bit, pack, domain);
            one |= value & enabled != 0;
            zero |= !value & enabled != 0;
            if one && zero {
                break;
            }
        }
        (one, zero)
    }

    fn values_under(
        &mut self,
        circuit: &Circuit,
        word: &[Bit],
        guard: Bit,
        allowance: usize,
    ) -> Result<Option<BTreeSet<u128>>, AccessError> {
        let Some(mask) = self.active(circuit, guard, allowance)? else { return Ok(None) };
        let domain = Self::domain_word(self.assignments);
        let mut fixed = 0u128;
        let varying: Vec<_> = word
            .iter()
            .enumerate()
            .filter(|&(index, &bit)| match self.polarities(bit, &mask) {
                (true, true) => true,
                (one, _) => {
                    fixed |= u128::from(one) << index;
                    false
                }
            })
            .collect();
        if varying.is_empty() {
            return Ok(Some(BTreeSet::from([fixed])));
        }
        let mut found = BTreeSet::new();
        for (pack, mut enabled) in mask.into_iter().enumerate() {
            if enabled == 0 {
                continue;
            }
            let values: Vec<_> = varying.iter().map(|&(index, &bit)| (index, self.value(bit, pack, domain))).collect();
            while enabled != 0 {
                let assignment = 1u64 << enabled.trailing_zeros();
                let mut equivalent = enabled;
                let mut value = fixed;
                for &(bit, mask) in &values {
                    if mask & assignment != 0 {
                        value |= 1 << bit;
                        equivalent &= mask;
                    } else {
                        equivalent &= !mask;
                    }
                }
                found.insert(value);
                enabled &= !equivalent;
            }
        }
        Ok(Some(found))
    }
}
