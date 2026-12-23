//! Private byte versions, retained through the inverse of the applied call.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use bennett_exec::{ApplyMemory, Wire};
use bennett_ir::{DataSegment, Fault, Predicate, Width};
use imbl::ordmap::{DiffItem, OrdMap};

use super::allowance::record;
use super::bits::{Bit, Circuit, Word, ZERO, constant, definite};
use super::merges::{Held, Merges, RoutesId, Value};
use super::truth::{Table, Tables, assigned};
use super::{ApplyInput, Argument, arithmetic};

pub(super) const DISPATCH_REQUIRED: &str = "private memory in the step machine";

/// How the private memory was used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryCounts {
    /// Load dispatches with more than one possible address.
    pub varying_loads: usize,
    /// Store dispatches with more than one possible address.
    pub varying_stores: usize,
    /// Sum of the in-bounds candidate span sizes, counting overlapping spans separately.
    pub candidate_bytes: usize,
    /// Toffolis for checking and comparing varying addresses, including their inverse. Choosing between the
    /// candidates' values is not counted: it happens where a value is read, if it is.
    pub address_toffolis: usize,
    /// Scratch wires retained by checking and comparing varying addresses.
    pub address_scratch_qubits: usize,
}

impl fmt::Display for MemoryCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} varying loads, {} varying stores, {} candidate bytes, {} address Toffolis, {} address scratch qubits",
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
    /// The inputs that fault, by the bit that is set for them. An input has at most one of these faults.
    pub(super) faults: Vec<(Bit, Fault)>,
    /// No address is valid: every input has one of the faults.
    pub(super) always_faults: bool,
}

impl<T> Access<T> {
    fn fixed(value: T) -> Self {
        Self { value, faults: Vec::new(), always_faults: false }
    }
}

struct AddressChoices<'a> {
    valid: Vec<(u64, &'a [u8])>,
    held: Vec<u64>,
    last_if_outside: Option<u64>,
}

/// The bytes some store reached, by address. A copy shares what the two have in common.
pub(super) type Bytes = OrdMap<u64, Value>;

#[derive(Clone)]
pub(super) struct Memory<'a> {
    base: Option<ApplyMemory<'a>>,
    declarations: &'a [DataSegment],
    /// The bytes of the inputs being stepped. The step machine puts each program point's here for its step.
    pub(super) bytes: Bytes,
    pub(super) merges: Merges,
    counts: MemoryCounts,
    proof: Option<AddressProof>,
}

impl<'a> Memory<'a> {
    pub(super) fn new(input: &ApplyInput<'a>) -> Self {
        Self {
            base: input.memory,
            declarations: &input.module.data,
            bytes: Bytes::new(),
            merges: Merges::default(),
            counts: MemoryCounts::default(),
            proof: AddressProof::new(register_wires(input.args)),
        }
    }

    /// Starts the private memory with `bytes` at their addresses (an apply's *in* fields with their qubits)
    /// in place of the memory at entry, and proves addresses over the `inputs` wires those bytes hold.
    pub(super) fn seed(&mut self, bytes: Vec<(u64, Byte)>, inputs: impl IntoIterator<Item = Wire>) {
        for (address, byte) in bytes {
            self.bytes.insert(address, Value::now(byte));
        }
        self.proof = AddressProof::new(inputs);
    }

    /// The current bits of each field `(address, bits)`, in order: the fields' values as the private memory
    /// holds them now. A byte no store reached is the memory's at entry, which holds no qubit in a block.
    pub(super) fn extract(&mut self, circuit: &mut Circuit, fields: &[(u64, usize)]) -> Word {
        let mut word = Word::new();
        for &(address, bits) in fields {
            for start in (0..bits).step_by(8) {
                #[cfg(test)]
                super::modular_loop::tests::record_exit_read();
                let byte = self.byte(address + (start / 8) as u64);
                for index in 0..(bits - start).min(8) {
                    let held = self.merges.bit(&byte, index);
                    word.push(self.merges.read(circuit, held));
                }
            }
        }
        word
    }

    /// The values `word` has on the inputs with `guard` set, if the gates can be replayed on every input.
    pub(super) fn possible(&mut self, circuit: &Circuit, word: &[Bit], guard: Bit) -> Option<BTreeSet<u128>> {
        match self.proof.as_mut()?.values_under(circuit, word, guard) {
            Ok(values) => values,
            Err(_) => Some(BTreeSet::new()),
        }
    }

    /// The inputs with `guard` set, if the gates can be replayed on every input.
    pub(super) fn inputs(&mut self, circuit: &Circuit, guard: Bit) -> Option<Table> {
        self.proof.as_mut()?.active(circuit, guard).unwrap_or_else(|_| Some(Table::default()))
    }

    /// The bits the replay writes for each gate.
    pub(super) fn replay_bits(&self) -> u64 {
        self.proof.as_ref().map_or(0, |_| record::<Table>(1))
    }

    pub(super) fn counts(&self) -> MemoryCounts {
        self.counts
    }

    pub(super) fn proof_copy_work(&self) -> usize {
        self.bytes.len() * 9
    }

    // A speculative exit uses arbitrary symbolic residue wires. Address replay
    // cannot evaluate those wires, so it may only use the symbolic address bounds.
    pub(super) fn fork_for_exit(&self) -> Self {
        Self { counts: MemoryCounts::default(), proof: None, ..self.clone() }
    }

    fn access(
        &mut self,
        circuit: &Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
    ) -> Result<(u64, &'a [u8]), AccessError> {
        let base = self.base.ok_or(AccessError::MissingMemory)?;
        let address = if let Some(address) = definite(address) {
            address as u64
        } else {
            self.proof.as_mut().ok_or(AccessError::Address)?.constant_under(circuit, address, guard)?
        };
        Ok((address, base.read(address, width).map_err(AccessError::Fault)?))
    }

    /// The value at `address` for the inputs with `guard` set.
    pub(super) fn load(
        &mut self,
        circuit: &mut Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
    ) -> Result<Access<Value>, AccessError> {
        match self.access(circuit, address, guard, width) {
            Ok((address, _)) => return Ok(Access::fixed(self.value(address, width))),
            Err(AccessError::Address) => {}
            Err(error) => return Err(error),
        }
        self.counts.varying_loads += 1;
        let choices = self.choices(circuit, address, guard, width)?;
        let gates = circuit.forward_len();
        let scratch = circuit.scratch_end();
        let faults = choices.status(circuit, address);
        let always_faults = choices.valid.is_empty();
        let mut candidates = Vec::new();
        let mut constants = BTreeMap::<u128, usize>::new();
        for (candidate, _) in choices.valid {
            let value = self.value(candidate, width);
            let constant = self.merges.constant(&value);
            if let Some(constant) = constant {
                *constants.entry(constant).or_default() += 1;
            }
            candidates.push((candidate, value, constant));
        }
        // An input with no other address has one that holds `rest`, so those addresses need no test.
        let common = constants.into_iter().max_by_key(|&(_, count)| count).map(|(constant, _)| constant);
        let (rest, others): (Vec<_>, Vec<_>) = match common {
            Some(_) => candidates.into_iter().partition(|(_, _, constant)| *constant == common),
            None => {
                let others = candidates.split_off(1.min(candidates.len()));
                (candidates, others)
            }
        };
        let value = match rest.into_iter().next() {
            None => Value::now(vec![ZERO; width.bits() as usize]),
            Some((_, rest, _)) => {
                let mut guards = vec![None];
                let mut values = vec![rest];
                for (candidate, value, _) in others {
                    guards.push(Some(address_equal(circuit, address, candidate)));
                    values.push(value);
                }
                let routes = self.merges.routes(guards);
                self.merges.merge(routes, values)
            }
        };
        self.account(circuit, scratch, gates);
        Ok(Access { value, faults, always_faults })
    }

    fn value(&self, address: u64, width: Width) -> Value {
        if width == Width::BYTE {
            return self.byte(address);
        }
        let bytes: Vec<_> = (0..width.bytes()).map(|offset| self.byte(address + offset)).collect();
        Value::new(bytes.iter().flat_map(|byte| self.merges.bits(byte)).take(width.bits() as usize))
    }

    /// Stores the bits of `value` for the inputs with `guard` set. Gives the bytes it may have changed, if there
    /// is more than one possible address.
    pub(super) fn store(
        &mut self,
        circuit: &mut Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
        mut value: Vec<Held>,
    ) -> Result<Access<Vec<u64>>, AccessError> {
        value.resize(width.bytes() as usize * 8, Held::Now(ZERO));
        let data = value.chunks(8).map(|bits| Value::new(bits.iter().copied()));
        match self.access(circuit, address, guard, width) {
            Ok((address, _)) => {
                self.bytes.extend((address..).zip(data));
                return Ok(Access::fixed(Vec::new()));
            }
            Err(AccessError::Address) => {}
            Err(error) => return Err(error),
        }
        self.counts.varying_stores += 1;
        let choices = self.choices(circuit, address, guard, width)?;
        let gates = circuit.forward_len();
        let scratch = circuit.scratch_end();
        let faults = choices.status(circuit, address);
        let always_faults = choices.valid.is_empty();
        let data: Vec<_> = data.collect();
        let candidates = choices.valid.len();
        let mut written = BTreeMap::<u64, Vec<(usize, Value)>>::new();
        let mut selected = Vec::new();
        for (index, (candidate, _)) in choices.valid.into_iter().enumerate() {
            selected.push(address_equal(circuit, address, candidate));
            for (address, byte) in (candidate..).zip(&data) {
                written.entry(address).or_default().push((index, byte.clone()));
            }
        }
        self.account(circuit, scratch, gates);
        let mut routes = BTreeMap::new();
        for (&address, writes) in &written {
            let (stores, mut values): (Vec<_>, Vec<_>) = writes.iter().cloned().unzip();
            // A byte that every candidate covers loses its old value.
            let keeps = stores.len() < candidates;
            if keeps {
                values.insert(0, self.byte(address));
            }
            let routes = *routes.entry(stores).or_insert_with_key(|stores| {
                let guards = stores.iter().map(|&store| Some(selected[store]));
                self.merges.routes(keeps.then_some(None).into_iter().chain(guards).collect())
            });
            let byte = self.merges.merge(routes, values);
            self.bytes.insert(address, byte);
        }
        Ok(Access { value: written.into_keys().collect(), faults, always_faults })
    }

    /// Chooses the values of the bytes at `addresses` now, as if they were read.
    pub(super) fn settle(&mut self, circuit: &mut Circuit, addresses: Vec<u64>) {
        for address in addresses {
            let byte = self.byte(address);
            let word = self.merges.word(circuit, &byte);
            self.bytes.insert(address, Value::now(word));
        }
    }

    /// The bytes of the inputs that come by `routes`, from those of each route.
    pub(super) fn merge(&mut self, routes: RoutesId, states: &[Bytes]) -> Bytes {
        let mut merged = states[0].clone();
        let changed: BTreeSet<u64> = states[1..]
            .iter()
            .flat_map(|state| states[0].diff(state))
            .map(|change| match change {
                DiffItem::Add(&address, _) | DiffItem::Remove(&address, _) => address,
                DiffItem::Update { new: (&address, _), .. } => address,
            })
            .collect();
        for address in changed {
            let values = states.iter().map(|state| self.byte_in(state, address)).collect();
            let value = self.merges.merge(routes, values);
            merged.insert(address, value);
        }
        merged
    }

    fn choices(
        &mut self,
        circuit: &Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
    ) -> Result<AddressChoices<'a>, AccessError> {
        let base = self.base.ok_or(AccessError::MissingMemory)?;
        let last = base.byte_len().checked_sub(width.bytes()).ok_or(AccessError::Fault(Fault::OutOfBounds))?;
        let (addresses, may_be_outside) = self.lookup_addresses(circuit, address, guard, width, last)?;
        if addresses.is_empty() {
            return Err(AccessError::Fault(Fault::OutOfBounds));
        }
        self.counts.candidate_bytes += addresses.len() * width.bytes() as usize;
        let mut choices =
            AddressChoices { valid: Vec::new(), held: Vec::new(), last_if_outside: may_be_outside.then_some(last) };
        for candidate in addresses {
            match base.read(candidate, width) {
                Ok(bytes) => {
                    if !self.declared(candidate, candidate + width.bytes()) {
                        return Err(AccessError::Address);
                    }
                    choices.valid.push((candidate, bytes));
                }
                Err(Fault::QubitMemoryAccess) => choices.held.push(candidate),
                Err(fault) => return Err(AccessError::Fault(fault)),
            }
        }
        if choices.valid.is_empty() && !may_be_outside {
            return Err(AccessError::Fault(Fault::QubitMemoryAccess));
        }
        Ok(choices)
    }

    fn declared(&self, first: u64, end: u64) -> bool {
        self.declarations.iter().any(|segment| first >= segment.address && end <= segment.address + segment.len())
    }

    fn lookup_addresses(
        &mut self,
        circuit: &Circuit,
        address: &[Bit],
        guard: Bit,
        width: Width,
        last: u64,
    ) -> Result<(Vec<u64>, bool), AccessError> {
        if let Some(proof) = &mut self.proof
            && let Some(values) = proof.values_under(circuit, address, guard)?
        {
            let addresses: Vec<_> = values.into_iter().map(|value| value as u64).collect();
            let outside = addresses.last().is_some_and(|&address| address > last);
            return Ok((addresses.into_iter().take_while(|&address| address <= last).collect(), outside));
        }
        // Known bits bound all possible addresses, including those on inactive inputs.
        let (fixed, mask) =
            address.iter().enumerate().fold((0u64, 0u64), |(fixed, mask), (index, bit)| match bit.literal() {
                Some(value) => (fixed | u64::from(value) << index, mask | 1 << index),
                None => (fixed, mask),
            });
        let maximum = fixed | !mask;
        let upper = maximum.min(last);
        if fixed > upper {
            return Ok((Vec::new(), true));
        }
        if !self.declared(fixed, upper + width.bytes()) {
            return Err(AccessError::Address);
        }
        Ok(((fixed..=upper).filter(|&candidate| candidate & mask == fixed).collect(), maximum > last))
    }

    fn byte(&self, address: u64) -> Value {
        self.byte_in(&self.bytes, address)
    }

    fn byte_in(&self, bytes: &Bytes, address: u64) -> Value {
        bytes.get(&address).cloned().unwrap_or_else(|| {
            let initial = self.base.and_then(|base| base.read(address, Width::BYTE).ok()).map_or(0, |bytes| bytes[0]);
            Value::now(constant(u128::from(initial), 8))
        })
    }

    fn account(&mut self, circuit: &Circuit, first: Option<Wire>, gates: usize) {
        self.counts.address_scratch_qubits +=
            first.zip(circuit.scratch_end()).map_or(0, |(first, end)| (end - first) as usize);
        let emitted = &circuit.forward_gates()[gates..];
        self.counts.address_toffolis += 2 * emitted.iter().filter(|gate| gate.controls.len() == 2).count();
    }
}

#[track_caller]
fn address_equal(circuit: &mut Circuit, address: &[Bit], candidate: u64) -> Bit {
    arithmetic::compare(circuit, Predicate::Eq, address, &constant(u128::from(candidate), address.len()))
}

impl AddressChoices<'_> {
    fn status(&self, circuit: &mut Circuit, address: &[Bit]) -> Vec<(Bit, Fault)> {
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
        [(outside, Fault::OutOfBounds), (held, Fault::QubitMemoryAccess)]
            .into_iter()
            .filter(|&(guard, _)| !guard.is_zero())
            .collect()
    }
}

/// The wires of the register arguments, in order (a wire may repeat).
pub(super) fn register_wires(args: &[Argument]) -> impl Iterator<Item = Wire> + '_ {
    args.iter().flat_map(|arg| match arg {
        Argument::Register(wires) => wires.clone(),
        Argument::Value(_) => 0..0,
    })
}

// Replay forward gates in parallel over every assignment of a small interface.
// This can prove an address constant only on the inputs executing its access.
#[derive(Clone)]
struct AddressProof {
    tables: Tables,
    read_gates: usize,
}

impl AddressProof {
    fn new(wires: impl IntoIterator<Item = Wire>) -> Option<Self> {
        Some(Self { tables: Tables::new(wires)?, read_gates: 0 })
    }

    fn active(&mut self, circuit: &Circuit, guard: Bit) -> Result<Option<Table>, AccessError> {
        if !circuit.fits() {
            return Ok(None);
        }
        for gate in &circuit.forward_gates()[self.read_gates..] {
            // Gate replay follows the physical operands and changes to those wires.
            self.tables.flip(gate.target, &gate.controls);
        }
        self.read_gates = circuit.forward_len();
        let (guard, assignments) = (self.tables.bit(guard), self.tables.assignments());
        let mask = std::array::from_fn(|word| guard[word] & assignments[word]);
        if mask == Table::default() {
            return Err(AccessError::Inactive);
        }
        Ok(Some(mask))
    }

    fn values_under(
        &mut self,
        circuit: &Circuit,
        word: &[Bit],
        guard: Bit,
    ) -> Result<Option<BTreeSet<u128>>, AccessError> {
        let Some(mask) = self.active(circuit, guard)? else { return Ok(None) };
        let tables: Vec<_> = word.iter().map(|&bit| self.tables.bit(bit)).collect();
        let mut values = BTreeSet::new();
        for assignment in assigned(&mask) {
            values.insert(tables.iter().enumerate().fold(0, |value, (bit, table)| {
                value | u128::from(table[assignment / 64] >> (assignment % 64) & 1) << bit
            }));
        }
        Ok(Some(values))
    }

    fn constant_under(&mut self, circuit: &Circuit, word: &[Bit], guard: Bit) -> Result<u64, AccessError> {
        let mask = self.active(circuit, guard)?.ok_or(AccessError::Address)?;
        word.iter().enumerate().try_fold(0, |acc, (bit, &value)| {
            let one = self.tables.known(value, mask).ok_or(AccessError::Address)?;
            Ok(acc | u64::from(one) << bit)
        })
    }
}
