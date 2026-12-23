//! Clear a finished circuit's scratch by measuring it instead of undoing it with Toffolis
//! (`docs/design/emitter.md`, "Clearing by measurement").
//!
//! The pass reads the finished gate list and assumes nothing about how it was built. It looks for a *run*: writes to one
//! scratch wire, with no gate reading the wire from the first of them to the last, after which the wire holds 0 on every
//! input. It replaces the first write by a measurement and each write by its phase correction, in place.

use std::collections::HashMap;
use std::ops::Range;

use bennett_exec::{BlockOp, GateBlock, GateOp, RunError, Wire};
use bennett_ir::{FixedGate, Gate};

use crate::values::{Wires, ZERO};

const X: Gate = Gate::Fixed(FixedGate::X);

/// The first and last gate of each run in `gates` that holds a Toffoli, in the order of the first gates. Clearing a
/// run without one would add a measurement and save nothing.
fn runs(gates: &[GateOp], scratch: Range<Wire>) -> Result<Vec<(usize, usize)>, RunError> {
    let mut wires = Wires::new(scratch);
    // The first write of each wire since a gate last read it or it last held 0, and whether a Toffoli has written it
    // from then on.
    let mut open = HashMap::<Wire, (usize, bool)>::new();
    let mut runs = Vec::new();
    for (index, gate) in gates.iter().enumerate() {
        for wire in &gate.controls {
            open.remove(wire);
        }
        let toffoli = gate.controls.len() == 2;
        let run = open.entry(gate.target).or_insert((index, false));
        run.1 |= toffoli;
        if wires.read(gate)?.new == ZERO
            && let Some((first, true)) = open.remove(&gate.target)
            && wires.is_scratch(gate.target)
        {
            runs.push((first, index));
        }
    }
    runs.sort_unstable();
    Ok(runs)
}

/// `block`, a circuit of X, CNOT and Toffoli gates in one scratch lifetime, with its scratch cleared by measurement
/// wherever that saves a Toffoli.
pub fn clear_by_measurement(block: GateBlock) -> Result<GateBlock, RunError> {
    let name = block.name().to_owned();
    let mut ops = block.into_ops().into_iter();
    let (Some(BlockOp::Allocate(scratch)), Some(BlockOp::ReleaseZero(released))) = (ops.next(), ops.next_back()) else {
        return Err(RunError::Device("clearing by measurement needs one scratch lifetime"));
    };
    let gates = ops
        .map(|op| match op {
            BlockOp::Gate(gate) if gate.kind == X && gate.controls.len() <= 2 => Ok(gate),
            BlockOp::Gate(_)
            | BlockOp::Allocate(_)
            | BlockOp::Clear(_)
            | BlockOp::CorrectPhase { .. }
            | BlockOp::ReleaseZero(_) => {
                Err(RunError::Device("clearing by measurement needs X, CNOT and Toffoli gates in one scratch lifetime"))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut runs = runs(&gates, scratch.clone())?.into_iter().peekable();
    // The last gate of the run each wire is in, and whether its corrections so far leave a global sign.
    let mut open = HashMap::<Wire, (usize, bool)>::new();
    let mut out = Vec::with_capacity(gates.len() + 2);
    out.push(BlockOp::Allocate(scratch));
    for (index, GateOp { kind, target: cleared, controls }) in gates.into_iter().enumerate() {
        if let Some((_, last)) = runs.next_if(|&(first, _)| first == index) {
            out.push(BlockOp::Clear(cleared));
            open.insert(cleared, (last, false));
        }
        let Some((last, sign)) = open.get_mut(&cleared) else {
            out.push(BlockOp::Gate(GateOp { kind, target: cleared, controls }));
            continue;
        };
        *sign ^= controls.is_empty();
        let (ends, sign) = (*last == index, *sign);
        if !controls.is_empty() {
            out.push(BlockOp::CorrectPhase { cleared, controls });
        }
        if ends {
            open.remove(&cleared);
            if sign {
                out.push(BlockOp::CorrectPhase { cleared, controls: Vec::new() });
            }
        }
    }
    out.push(BlockOp::ReleaseZero(released));
    Ok(GateBlock::from_ops(name, out))
}
