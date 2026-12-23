//! Check the work wires at the end of one native gadget, before undo of the applied function.

use bennett_exec::{BlockOp, GateBlock};

use super::bits::Word;

/// Checks the value of `result` and the number of Toffolis of a gadget that clears its work wires.
pub(super) fn check(block: &GateBlock, result: &Word, inputs: &[(usize, u128)], expected: u128, toffolis: usize) {
    let work_start = result.iter().filter_map(|bit| bit.wire()).map(|(wire, _)| wire as usize + 1).max().unwrap_or(0);
    let (found, measured, wires) = simulate(block, result, inputs);
    assert_eq!((found, measured), (expected, toffolis));
    let args = inputs.iter().map(|&(width, _)| width).sum::<usize>();
    assert!(wires[work_start.max(args)..].iter().all(|&bit| !bit), "gadget work wires must return to zero");
}

/// The value of `result` on `inputs` and the number of Toffolis.
pub(super) fn run(block: &GateBlock, result: &Word, inputs: &[(usize, u128)]) -> (u128, usize) {
    let (found, toffolis, _) = simulate(block, result, inputs);
    (found, toffolis)
}

fn simulate(block: &GateBlock, result: &Word, inputs: &[(usize, u128)]) -> (u128, usize, Vec<bool>) {
    let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(_)] = block.ops() else {
        panic!("expected one scratch range");
    };
    let measured = gates.iter().filter(|op| matches!(op, BlockOp::Gate(gate) if gate.controls.len() == 2)).count();

    let mut wires = vec![false; scratch.end as usize];
    let args =
        inputs.iter().flat_map(|&(width, value)| (0..width).map(move |i| value >> i & 1 != 0)).collect::<Vec<_>>();
    assert_eq!(scratch.start as usize, args.len());
    wires[..args.len()].copy_from_slice(&args);
    for op in gates {
        let BlockOp::Gate(gate) = op else {
            panic!("unexpected allocation");
        };
        if gate.controls.iter().all(|&control| wires[control as usize]) {
            wires[gate.target as usize] ^= true;
        }
    }
    let found = result.iter().enumerate().fold(0, |value, (i, bit)| {
        let actual = match bit.wire() {
            None => bit.literal().expect("a literal bit"),
            Some((wire, inverted)) => wires[wire as usize] ^ inverted,
        };
        value | (u128::from(actual) << i)
    });
    assert_eq!(&wires[..args.len()], &args);
    (found, measured, wires)
}
