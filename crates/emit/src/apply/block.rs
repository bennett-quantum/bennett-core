//! The interface of an `apply` to a block (`docs/HANDLES.md`, section 6) and its private memory's start.

use std::ops::Range;

use bennett_exec::{BlockApplyInput, BlockField, Wire};
use bennett_ir::{Fault, Qubits, Type, Width};

use super::bits::{Bit, ZERO};
use super::definite::EntryBytes;
use super::memory::Byte;
use super::wires::Layout;
use super::{ApplyError, BlockParts};

/// The checks the emitter relies on: an apply target as the function, a fault register of at least five
/// qubits, a block inside memory, fields inside the block whose bytes do not overlap, *out* field and fault
/// qubits disjoint from every other qubit of the call, and every interface wire below the scratch. The device
/// makes the checks of `docs/HANDLES.md` 6.2 before it resolves the call; these repeat the ones a circuit's
/// meaning depends on.
pub(super) fn check(input: &BlockApplyInput<'_>) -> Result<(), ApplyError> {
    let function = input.module.functions.get(input.callee.index()).ok_or(ApplyError::Interface)?;
    let length = |range: &Range<Wire>| range.end.saturating_sub(range.start);
    if !function.applied
        || function.result.is_some()
        || !matches!(function.params.as_slice(), [param] if param.ty == Type::Int(Width::WORD))
        || !(u64::from(Fault::CODE_WIDTH.bits())..=u64::from(Qubits::MAX)).contains(&length(&input.fault))
    {
        return Err(ApplyError::Interface);
    }
    let end = input.base.checked_add(input.size).ok_or(ApplyError::Interface)?;
    if input.size == 0 || end > input.memory.byte_len() {
        return Err(ApplyError::Interface);
    }
    let mut bytes = Vec::new();
    for field in input.ins.iter().chain(input.outs) {
        let first = field.address;
        if field.wires.end <= field.wires.start
            || first < input.base
            || first.checked_add(field.bytes()).is_none_or(|last| last > end)
        {
            return Err(ApplyError::Interface);
        }
        bytes.push(first..first + field.bytes());
    }
    // The exclusive wires (out fields and fault) are disjoint from each other and from every other wire.
    let mut exclusive: Vec<Range<Wire>> = input.outs.iter().map(|field| field.wires.clone()).collect();
    exclusive.push(input.fault.clone());
    let mut shared: Vec<Range<Wire>> = input.ins.iter().map(|field| field.wires.clone()).collect();
    for &control in input.controls {
        shared.push(control..control.checked_add(1).ok_or(ApplyError::Interface)?);
    }
    if overlapping(bytes)
        || overlapping(exclusive.clone())
        || shared.iter().any(|wires| exclusive.iter().any(|other| wires.start < other.end && other.start < wires.end))
        || exclusive.iter().chain(&shared).any(|wires| wires.end > input.scratch_start)
    {
        return Err(ApplyError::Interface);
    }
    Ok(())
}

fn overlapping(mut ranges: Vec<Range<u64>>) -> bool {
    ranges.sort_unstable_by_key(|range| range.start);
    ranges.windows(2).any(|pair| pair[0].end > pair[1].start)
}

/// The block's start in local wires: each *in* field's qubits in its bytes, least significant first and the
/// unused high bits of its last byte 0 (6.3, setup; the device's memory already holds the image), the *out*
/// fields to read at a return, and the controls. Only the in fields' bytes are made symbolic: the other bytes
/// of the block are the image's, read from memory where an access reaches them.
pub(super) fn parts<'a>(input: &BlockApplyInput<'a>, wires: &Layout) -> (BlockParts, EntryBytes<'a>) {
    let mut seed: Vec<(u64, Byte)> = Vec::new();
    let mut inputs = Vec::new();
    for field in input.ins {
        let local = wires.local(field.wires.clone());
        let first = seed.len();
        seed.extend((0..field.bytes()).map(|offset| (field.address + offset, [ZERO; 8])));
        for (k, wire) in local.enumerate() {
            seed[first + k / 8].1[k % 8] = Bit::input(wire);
            inputs.push(wire);
        }
    }
    let extraction = input.outs.iter().map(|field: &BlockField| (field.address, width(field))).collect();
    let controls = controls(input, wires);
    let fields = input.ins.iter().map(|field| field.address..field.address + field.bytes()).collect();
    let entry = EntryBytes::new(input.memory, input.base..input.base + input.size, fields);
    (BlockParts { seed, inputs, extraction, controls }, entry)
}

/// The control qubits in local wires.
pub(super) fn controls(input: &BlockApplyInput<'_>, wires: &Layout) -> Vec<Bit> {
    input.controls.iter().map(|&wire| Bit::input(wires.local(wire..wire + 1).start)).collect()
}

fn width(field: &BlockField) -> usize {
    (field.wires.end - field.wires.start) as usize
}
