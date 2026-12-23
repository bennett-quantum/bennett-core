//! Stream the commands of one device run as OpenQASM 3.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, Write};
use std::ops::Range;

use bennett_exec::{ClearByMeasurement, Device, GateOp, Outcome, RunError, SimulatedDevice, Wire};
use bennett_ir::{FixedGate, Gate, Rotation};
use rangemap::RangeMap;

/// The OpenQASM register that an allocation's wires became, and the allocation's first wire: wire `w`
/// is qubit `w - first` of `q<register>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Register {
    number: u64,
    first: Wire,
}

/// The live wires by allocation, as runs: a register costs one entry however many qubits it has.
type LiveWires = RangeMap<Wire, Register>;

/// Where the writer takes measurement outcomes.
pub(crate) enum Outcomes {
    /// The run's own simulation, which carries out every command before it is written.
    Simulated(Box<SimulatedDevice>),
    /// Seeded bits independent of the gates, for a circuit the simulation cannot hold.
    Synthetic(Box<dyn Iterator<Item = bool>>),
}

/// Writes each command and annotates each measurement with its outcome. With simulated outcomes the
/// simulation carries out each command first.
pub(crate) struct QasmDevice<W> {
    output: W,
    write_error: Cell<Option<io::Error>>,
    outcomes: Outcomes,
    wires: LiveWires,
    next_register: u64,
    /// The classical bit of the last clearing of each wire cleared so far, and how many bits there are.
    cleared: HashMap<Wire, u64>,
    clearings: u64,
}

impl<W: Write> QasmDevice<W> {
    pub(crate) fn new(mut output: W, seed: u64, outcomes: Outcomes) -> io::Result<Self> {
        writeln!(output, "OPENQASM 3.0;\ninclude \"stdgates.inc\";")?;
        match outcomes {
            Outcomes::Simulated(_) => writeln!(
                output,
                "// Bennett run; measurement outcomes sampled from the run's own simulation (seed {seed})."
            )?,
            Outcomes::Synthetic(_) => {
                writeln!(
                    output,
                    "// Bennett run; synthetic measurement outcomes (seed {seed}), not from a simulation."
                )?;
                writeln!(output, "// An annotated outcome can have probability zero.")?;
            }
        }
        writeln!(output, "// A release_zero request assumes a replay with the recorded outcomes.")?;
        Ok(Self {
            output,
            write_error: Cell::new(None),
            outcomes,
            wires: LiveWires::new(),
            next_register: 0,
            cleared: HashMap::new(),
            clearings: 0,
        })
    }

    /// The simulation, when it carries out the commands.
    fn simulation(&mut self) -> Option<&mut SimulatedDevice> {
        match &mut self.outcomes {
            Outcomes::Simulated(simulation) => Some(simulation),
            Outcomes::Synthetic(_) => None,
        }
    }

    // The device interface returns a static diagnostic. Keep the I/O cause for the CLI.
    pub(crate) fn take_write_error(&self) -> Option<io::Error> {
        self.write_error.take()
    }

    fn command(&mut self, emit: impl FnOnce(&mut W, &LiveWires) -> io::Result<()>) -> Result<(), RunError> {
        emit(&mut self.output, &self.wires).map_err(|error| {
            self.write_error.set(Some(error));
            RunError::Device("cannot write OpenQASM output")
        })
    }

    fn release(&mut self, wires: Range<Wire>, comment: &str, suffix: &str) -> Result<(), RunError> {
        if wires.is_empty() {
            return Ok(());
        }
        self.command(|output, live| {
            write!(output, "// {comment} ")?;
            write_runs(output, live, wires.clone())?;
            writeln!(output, "{suffix}")
        })?;
        self.wires.remove(wires);
        Ok(())
    }
}

impl<W: Write> Device for QasmDevice<W> {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        if wires.is_empty() {
            return Ok(());
        }
        if let Some(simulation) = self.simulation() {
            simulation.allocate(wires.clone())?;
        }
        let register = self.next_register;
        let next = register.checked_add(1).ok_or(RunError::Device("OpenQASM register numbers exhausted"))?;
        let first = wires.start;
        let width = wires.end - first;
        // OpenQASM declarations leave the initial state undefined. Allocation prepares zero.
        self.command(|output, _| writeln!(output, "qubit[{width}] q{register};\nreset q{register};"))?;
        // A device wire may be reused. Each QASM allocation has a fresh identity.
        self.wires.insert(wires, Register { number: register, first });
        self.next_register = next;
        Ok(())
    }

    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        if let Some(simulation) = self.simulation() {
            simulation.gate(gate)?;
        }
        self.command(|output, live| {
            for _ in gate.controls {
                write!(output, "ctrl @ ")?;
            }
            match gate.kind {
                Gate::Fixed(kind) => write!(output, "{} ", fixed_name(kind))?,
                // Debug formatting round-trips the finite binary64 angle, including signed zero.
                Gate::Rotate(axis, angle) => write!(output, "{}({angle:?}) ", rotation_name(axis))?,
            }
            write_operands(output, live, gate.controls.iter().copied().chain(std::iter::once(gate.target)))?;
            writeln!(output, ";")
        })
    }

    fn measure(&mut self, wire: Wire) -> Result<bool, RunError> {
        let bit = match &mut self.outcomes {
            Outcomes::Simulated(simulation) => simulation.measure(wire)?,
            Outcomes::Synthetic(bits) => bits.next().ok_or(RunError::Device("measurement source exhausted"))?,
        };
        self.write_measurement(wire, bit)?;
        Ok(bit)
    }

    /// One joint sample of all the ranges, as the simulator takes it, written one qubit at a time. Synthetic
    /// outcomes take one bit per qubit in the same order.
    fn measure_many(&mut self, ranges: &[Range<Wire>]) -> Result<Vec<u64>, RunError> {
        let words = match &mut self.outcomes {
            Outcomes::Simulated(simulation) => simulation.measure_many(ranges)?,
            Outcomes::Synthetic(bits) => ranges
                .iter()
                .map(|range| {
                    range.clone().enumerate().try_fold(0, |word, (bit, _)| {
                        let next = bits.next().ok_or(RunError::Device("measurement source exhausted"))?;
                        Ok(word | (u64::from(next) << bit))
                    })
                })
                .collect::<Result<_, RunError>>()?,
        };
        for (range, word) in ranges.iter().zip(&words) {
            for (bit, wire) in range.clone().enumerate() {
                self.write_measurement(wire, (word >> bit) & 1 == 1)?;
            }
        }
        Ok(words)
    }

    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        if let Some(simulation) = self.simulation() {
            simulation.discard(wires.clone())?;
        }
        self.release(wires, "discard", " (partial trace)")
    }

    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        if let Some(simulation) = self.simulation() {
            simulation.release_zero(wires.clone())?;
        }
        self.release(wires, "release_zero requested for", "")
    }

    /// OpenQASM 3 has measurements in the middle of a circuit and gates that depend on them.
    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        Some(self)
    }
}

/// The file says what to do for either outcome, so it does not say which one the simulation drew.
impl<W: Write> ClearByMeasurement for QasmDevice<W> {
    fn clear(&mut self, wire: Wire) -> Result<(), RunError> {
        if let Some(simulation) = self.simulation() {
            simulation.clear(wire)?;
        }
        let bit = self.clearings;
        self.command(|output, live| {
            let mut line = |before: &str, after: &str| {
                write!(output, "{before}")?;
                write_operands(output, live, [wire])?;
                writeln!(output, "{after}")
            };
            line("h ", ";")?;
            line(&format!("bit c{bit} = measure "), "; // clears a temporary qubit")?;
            line("reset ", ";")
        })?;
        self.cleared.insert(wire, bit);
        self.clearings += 1;
        Ok(())
    }

    fn correct_phase(&mut self, cleared: Wire, controls: &[Wire]) -> Result<(), RunError> {
        if let Some(simulation) = self.simulation() {
            simulation.correct_phase(cleared, controls)?;
        }
        let bit = *self.cleared.get(&cleared).ok_or(RunError::Device("correction without a clearing"))?;
        let gate = match controls.len() {
            // A global sign.
            0 => return Ok(()),
            1 => "z",
            2 => "cz",
            _ => return Err(RunError::Device("phase correction has more than two controls")),
        };
        self.command(|output, live| {
            write!(output, "if (c{bit}) {gate} ")?;
            write_operands(output, live, controls.iter().copied())?;
            writeln!(output, ";")
        })
    }
}

impl<W: Write> QasmDevice<W> {
    fn write_measurement(&mut self, wire: Wire, bit: bool) -> Result<(), RunError> {
        self.command(|output, live| {
            write!(output, "measure ")?;
            write_operands(output, live, [wire])?;
            writeln!(output, "; // outcome {}", u8::from(bit))
        })
    }
}

/// The gate's name in OpenQASM's `stdgates.inc`, spelled out here rather than taken from the device
/// language's own mnemonics, which name the same gates for another reader.
fn fixed_name(gate: FixedGate) -> &'static str {
    match gate {
        FixedGate::X => "x",
        FixedGate::Y => "y",
        FixedGate::H => "h",
        FixedGate::Z => "z",
        FixedGate::S => "s",
        FixedGate::Sdg => "sdg",
        FixedGate::T => "t",
        FixedGate::Tdg => "tdg",
    }
}

/// The rotation's name in `stdgates.inc`, whose `p(λ)` is `diag(1, e^{iλ})`, as the device's.
fn rotation_name(axis: Rotation) -> &'static str {
    match axis {
        Rotation::Rx => "rx",
        Rotation::Ry => "ry",
        Rotation::Rz => "rz",
        Rotation::P => "p",
    }
}

pub(crate) fn write_run_end(output: &mut impl Write, outcome: Outcome, run_status: u8) -> io::Result<()> {
    match outcome {
        Outcome::Returned(Some(value)) => writeln!(output, "// returned {value} (run status {run_status})"),
        Outcome::Returned(None) => writeln!(output, "// returned (run status {run_status})"),
        Outcome::Faulted(fault) => {
            writeln!(output, "// fault {fault} (code {}, run status {run_status})", fault.code())
        }
        Outcome::Stopped(error) => writeln!(output, "// stopped {error} (run status {run_status})"),
    }
}

/// Writes the live qubits among `wires`, in order, one run of consecutive qubits of a register at a
/// time: `q0[5]` for one qubit, OpenQASM 3's inclusive range `q0[0:999]` for more, so that the text grows
/// with the registers named, not with their widths.
fn write_runs(output: &mut impl Write, live: &LiveWires, wires: Range<Wire>) -> io::Result<()> {
    for (position, (run, &Register { number, first })) in live.overlapping(wires.clone()).enumerate() {
        if position > 0 {
            write!(output, ", ")?;
        }
        let low = run.start.max(wires.start) - first;
        let high = run.end.min(wires.end) - 1 - first;
        if low == high {
            write!(output, "q{number}[{low}]")?;
        } else {
            write!(output, "q{number}[{low}:{high}]")?;
        }
    }
    Ok(())
}

fn write_operands(output: &mut impl Write, live: &LiveWires, wires: impl IntoIterator<Item = Wire>) -> io::Result<()> {
    for (position, wire) in wires.into_iter().enumerate() {
        if position > 0 {
            write!(output, ", ")?;
        }
        let Register { number, first } = *live.get(&wire).expect("the device addresses live wires");
        write!(output, "q{number}[{}]", wire - first)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Releases that split registers and span two of them name exactly the qubits released, by their
    /// index in their own array.
    #[test]
    fn released_runs_are_named_by_their_indices_in_each_array() {
        let outcomes = Outcomes::Synthetic(Box::new(std::iter::repeat(false)));
        let mut device = QasmDevice::new(Vec::new(), 0, outcomes).expect("header");
        device.allocate(10..14).expect("q0: wires 10 to 13");
        device.allocate(14..17).expect("q1: wires 14 to 16");
        device.release_zero(10..11).expect("the first qubit of q0");
        device.discard(12..16).expect("the top two of q0 and the first two of q1");
        device.discard(11..12).expect("what is left of q0");
        device.release_zero(16..17).expect("what is left of q1");
        let text = String::from_utf8(device.output).expect("text");
        let comments: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("// discard ") || line.starts_with("// release_zero requested "))
            .collect();
        assert_eq!(
            comments,
            [
                "// release_zero requested for q0[0]",
                "// discard q0[2:3], q1[0:1] (partial trace)",
                "// discard q0[1] (partial trace)",
                "// release_zero requested for q1[2]",
            ]
        );
    }

    /// A correction depends on the last clearing of its wire. A global sign is not written.
    #[test]
    fn phase_corrections_name_the_bit_of_the_last_clearing_of_their_wire() {
        let outcomes = Outcomes::Synthetic(Box::new(std::iter::repeat(false)));
        let mut device = QasmDevice::new(Vec::new(), 0, outcomes).expect("header");
        device.allocate(10..14).expect("q0");
        for wire in [12, 13, 12] {
            device.clear(wire).expect("a clearing");
        }
        for (cleared, controls) in [(13, &[10, 11][..]), (12, &[11]), (12, &[])] {
            device.correct_phase(cleared, controls).expect("a correction");
        }
        assert!(device.correct_phase(10, &[11]).is_err(), "q0[0] was never cleared");
        assert!(device.correct_phase(12, &[10, 11, 13]).is_err(), "three controls");
        let text = String::from_utf8(device.output).expect("text");
        let commands: Vec<&str> =
            text.lines().filter(|line| line.starts_with("bit ") || line.starts_with("if ")).collect();
        assert_eq!(
            commands,
            [
                "bit c0 = measure q0[2]; // clears a temporary qubit",
                "bit c1 = measure q0[3]; // clears a temporary qubit",
                "bit c2 = measure q0[2]; // clears a temporary qubit",
                "if (c1) cz q0[0], q0[1];",
                "if (c2) z q0[1];",
            ]
        );
    }
}
