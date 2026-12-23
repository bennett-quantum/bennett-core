//! A circuit run bit by bit on every input at once.

use std::hash::{DefaultHasher, Hash, Hasher};

use bennett_exec::BlockOp;

use crate::capture::{Bits, Direct, Emitted};

/// Checks result, fault code, unchanged inputs and cleared scratch for every input, with a zero and with a
/// patterned destination.
pub fn check(emitted: &Emitted, direct: &Direct) -> Result<(), String> {
    // Alternate bits set: XOR into a destination that is not 0.
    for pattern in [0u64, 0x5555_5555_5555_5555] {
        run(emitted, direct, |index| pattern >> (index % 64) & 1 != 0)?;
    }
    Ok(())
}

fn run(emitted: &Emitted, direct: &Direct, old: impl Fn(usize) -> bool) -> Result<(), String> {
    let ops = emitted.compiled.block.ops();
    let interface = &emitted.interface;
    let scratch = emitted.scratch();
    let count = (interface.len() + scratch.end - scratch.start) as usize;
    let number = interface.numbering(scratch);
    let packs = direct.outputs.len().div_ceil(64);
    let mut wires = vec![0u64; count * packs];
    let inputs: Vec<usize> = interface.inputs.iter().flat_map(Clone::clone).map(&number).collect();
    let outputs: Vec<usize> = interface.outputs.iter().flat_map(Clone::clone).map(&number).collect();
    let mut expected = wires.clone();
    let set = |table: &mut [u64], wire: usize, case: usize, value: bool| {
        table[wire * packs + case / 64] |= u64::from(value) << (case % 64);
    };
    for (case, (input, output)) in direct.outputs.iter().enumerate() {
        for (&wire, &bit) in inputs.iter().zip(input) {
            set(&mut wires, wire, case, bit);
            set(&mut expected, wire, case, bit);
        }
        for (index, (&wire, &bit)) in outputs.iter().zip(output).enumerate() {
            set(&mut wires, wire, case, old(index));
            set(&mut expected, wire, case, old(index) ^ bit);
        }
    }
    for op in ops {
        if let BlockOp::Gate(gate) = op {
            let target = number(gate.target) * packs;
            for pack in 0..packs {
                let active = gate.controls.iter().fold(u64::MAX, |all, &c| all & wires[number(c) * packs + pack]);
                wires[target + pack] ^= active;
            }
        } else if let BlockOp::Allocate(range) | BlockOp::ReleaseZero(range) = op {
            let length = (range.end - range.start) as usize * packs;
            let start = if range.is_empty() { 0 } else { number(range.start) * packs };
            let range = start..start + length;
            if cases(&wires[range.clone()], packs, direct.outputs.len()).next().is_some() {
                return Err("scratch is not 0 when allocated or released".to_owned());
            }
            wires[range].fill(0);
        } else {
            return Err("not a gate, an allocation or a release".to_owned());
        }
    }
    let differences: Vec<u64> = wires.iter().zip(&expected).map(|(a, b)| a ^ b).collect();
    if let Some((wire, case)) = cases(&differences, packs, direct.outputs.len()).next() {
        let (input, output) = direct.outputs.iter().nth(case).expect("a case");
        return Err(format!("input {}: wire {wire} differs; expected output {}", text(input), text(output)));
    }
    Ok(())
}

/// A hash of the gate list with the wires numbered as in the check: equal for equal circuits on other wires.
pub fn fingerprint(emitted: &Emitted) -> u64 {
    let number = emitted.interface.numbering(emitted.scratch());
    let mut hasher = DefaultHasher::new();
    for op in emitted.compiled.block.ops() {
        if let BlockOp::Gate(gate) = op {
            number(gate.target).hash(&mut hasher);
            gate.controls.iter().map(|&wire| number(wire)).collect::<Vec<_>>().hash(&mut hasher);
        }
    }
    (emitted.scratch().end - emitted.scratch().start).hash(&mut hasher);
    hasher.finish()
}

/// The first set case of each wire that has one.
fn cases(table: &[u64], packs: usize, count: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
    table.chunks(packs).enumerate().filter_map(move |(wire, table)| {
        let case = (0..count).find(|case| table[case / 64] >> (case % 64) & 1 != 0)?;
        Some((wire, case))
    })
}

/// Bits with the highest first.
fn text(bits: &Bits) -> String {
    bits.iter().rev().map(|&bit| if bit { '1' } else { '0' }).collect()
}
