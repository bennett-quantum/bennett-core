//! The counter on a register of the greatest width, 2^32 - 1 qubits, of which a gate uses one: allocated
//! directly, and as a block's scratch summarised once. Each test runs under an address-space limit far
//! below one host entry per qubit, in a child process of this binary unless the run is already under it.

use std::process::Command;

use bennett_emit::{CountingDevice, Counts, LowerControls};
use bennett_exec::{BlockOp, Device, GateBlock, GateOp};
use bennett_ir::{FixedGate, Gate};

/// The widest register's qubit count.
const WIDEST: u64 = u32::MAX as u64;

#[path = "support/address_limit.rs"]
mod address_limit;
use address_limit::{ADDRESS_SPACE, PARENT, address_space_limit, under_address_limit};

/// Allocate the widest register from wire 1, a Z on its first qubit, release it in zero.
fn ops() -> Vec<BlockOp> {
    let scratch = 1..1 + WIDEST;
    vec![
        BlockOp::Allocate(scratch.clone()),
        BlockOp::Gate(GateOp { kind: Gate::Fixed(FixedGate::Z), target: 1, controls: vec![] }),
        BlockOp::ReleaseZero(scratch),
    ]
}

/// One Z at depth 1, the register at the peak, all of it released in zero.
fn expected() -> Counts {
    Counts {
        one_qubit: 1,
        peak_qubits: WIDEST,
        depth: 1,
        zero_released_qubits: u128::from(WIDEST),
        ..Counts::default()
    }
}

#[test]
fn the_widest_register_is_counted_when_allocated_directly() {
    under_address_limit("the_widest_register_is_counted_when_allocated_directly", || {
        let mut device = LowerControls::new(CountingDevice::default());
        for op in ops() {
            op.send(&mut device).expect("counted");
        }
        assert_eq!(device.inner().counts(), expected());
    });
}

#[test]
fn the_widest_register_is_counted_as_block_scratch() {
    under_address_limit("the_widest_register_is_counted_as_block_scratch", || {
        let mut device = LowerControls::new(CountingDevice::default());
        let block = GateBlock::from_ops("the widest scratch", ops());
        device.call(&block).expect("counted once");
        device.repeat(&block, 3).expect("and three more times");
        // Each call's scratch starts at layer 0, so the depth stays 1.
        let four = Counts { one_qubit: 4, zero_released_qubits: 4 * u128::from(WIDEST), ..expected() };
        assert_eq!(device.inner().counts(), four);
    });
}

/// Two registers whose qubits together pass 2^32: the peak is the exact sum on every host, not one capped
/// at a 32-bit host's word.
#[test]
fn the_peak_of_two_wide_registers_is_their_sum() {
    under_address_limit("the_peak_of_two_wide_registers_is_their_sum", || {
        let mut device = CountingDevice::default();
        device.allocate(0..WIDEST).expect("the widest register");
        device.allocate(WIDEST..WIDEST + 3).expect("three more qubits");
        let peak: u64 = device.counts().peak_qubits;
        assert_eq!(peak, WIDEST + 3);
    });
}

/// The body of a test run through `under_address_limit` sees the limit.
#[test]
fn the_body_runs_under_the_limit() {
    under_address_limit("the_body_runs_under_the_limit", || {
        let limit = address_space_limit();
        assert!(limit.is_some_and(|limit| limit <= ADDRESS_SPACE), "address-space limit {limit:?}");
    });
}

/// A marker of an earlier way of starting the child, inherited from the environment of the whole run,
/// does not lift the limit (it once did: the body then ran with no limit at all).
#[test]
fn an_inherited_marker_does_not_lift_the_limit() {
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", "the_body_runs_under_the_limit", "--test-threads", "1"])
        .env("BENNETT_UNDER_LIMIT", "1")
        .env(PARENT, "1")
        .output()
        .expect("the test binary runs");
    assert!(
        output.status.success(),
        "with inherited markers: {:?}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
