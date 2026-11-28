//! The interface of an `apply` to a block (`docs/HANDLES.md`, section 6) and its private memory's start.

use std::ops::Range;

use bennett_exec::{BlockApplyInput, BlockField, Wire};
use bennett_ir::{Fault, Qubits, Type, Width};

use super::bits::{Bit, ZERO};
use super::memory::Byte;
use super::wires::Layout;
use super::{ApplyError, BlockParts};

/// The checks the emitter relies on: an apply target as the function, a fault register of at least five
/// qubits, fields inside the block whose bytes do not overlap, *out* field and fault qubits disjoint from
/// every other qubit of the call, and every interface wire below the scratch. The device makes the checks of
/// `docs/HANDLES.md` 6.2 before it resolves the call; these repeat the ones a circuit's meaning depends on.
pub(super) fn check(input: &BlockApplyInput<'_>) -> Result<(), ApplyError> {
    let function = input.module.functions.get(input.callee.index()).ok_or(ApplyError::Interface)?;
    let length = |range: &Range<Wire>| range.end.saturating_sub(range.start);
    if function.result.is_some()
        || !matches!(function.params.as_slice(), [param] if param.ty == Type::Int(Width::WORD))
        || !(u64::from(Fault::CODE_WIDTH.bits())..=u64::from(Qubits::MAX)).contains(&length(&input.fault))
    {
        return Err(ApplyError::Interface);
    }
    let end = input.base.checked_add(input.image.len() as u64).ok_or(ApplyError::Interface)?;
    if input.image.is_empty() || end > input.memory.byte_len() {
        return Err(ApplyError::Interface);
    }
    let fields = || input.ins.iter().chain(input.outs);
    let mut bytes = Vec::new();
    for field in fields() {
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
    let shared = || input.ins.iter().map(|field| field.wires.clone()).chain(input.controls.iter().map(|&w| w..w + 1));
    if overlapping(bytes)
        || overlapping(exclusive.clone())
        || shared().any(|wires| exclusive.iter().any(|other| wires.start < other.end && other.start < wires.end))
        || exclusive.iter().cloned().chain(shared()).any(|wires| wires.end > input.scratch_start)
    {
        return Err(ApplyError::Interface);
    }
    Ok(())
}

fn overlapping(mut ranges: Vec<Range<u64>>) -> bool {
    ranges.sort_unstable_by_key(|range| range.start);
    ranges.windows(2).any(|pair| pair[0].end > pair[1].start)
}

/// The block's start in local wires: the image's bytes with each *in* field's qubits in its bytes, least
/// significant first and the unused high bits of its last byte 0 (6.3, setup), the *out* fields to read at a
/// return, and the controls.
pub(super) fn parts(input: &BlockApplyInput<'_>, wires: &Layout) -> BlockParts {
    let mut seed: Vec<Byte> =
        input.image.iter().map(|&byte| std::array::from_fn(|bit| Bit::Constant(byte >> bit & 1 != 0))).collect();
    let mut inputs = Vec::new();
    for field in input.ins {
        let local = wires.local(field.wires.clone());
        let offset = (field.address - input.base) as usize;
        for byte in &mut seed[offset..offset + field.bytes() as usize] {
            *byte = [ZERO; 8];
        }
        for (k, wire) in local.enumerate() {
            seed[offset + k / 8][k % 8] = Bit::input(wire);
            inputs.push(wire);
        }
    }
    let extraction = input.outs.iter().map(|field: &BlockField| (field.address, width(field))).collect();
    let controls = input.controls.iter().map(|&wire| Bit::input(wires.local(wire..wire + 1).start)).collect();
    BlockParts { base: input.base, seed, inputs, extraction, controls }
}

fn width(field: &BlockField) -> usize {
    (field.wires.end - field.wires.start) as usize
}
