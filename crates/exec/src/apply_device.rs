//! Connect one applied call to a compiler and validate its circuit before issuing commands.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::ops::Range;

use bennett_ir::{BlockId, Fault, FixedGate, FuncId, Gate, ValidModule, Width};
use rand::Rng;

use crate::device::{BlockOp, Device, GateBlock, Wire};
use crate::executor::RunError;
use crate::quantum::QuantumState;

/// An argument resolved by the ordinary controller.
#[derive(Clone, Debug)]
pub enum Argument {
    /// A definite ordinary value.
    Value(u128),
    /// The wires holding the argument bits, least significant first.
    Register(Range<Wire>),
}

/// Borrowed ordinary memory at the call boundary. Holding a byte in qubits is
/// an access fault regardless of the byte's value.
#[derive(Clone, Copy)]
pub struct ApplyMemory<'a> {
    bytes: &'a [u8],
    held: &'a BTreeMap<u64, usize>,
}

impl<'a> ApplyMemory<'a> {
    /// The ordinary bytes and held byte addresses at the call boundary.
    pub fn new(bytes: &'a [u8], held: &'a BTreeMap<u64, usize>) -> Self {
        Self { bytes, held }
    }

    /// Size of the borrowed byte image.
    pub fn byte_len(self) -> u64 {
        self.bytes.len() as u64
    }

    /// Check bounds before checking occupancy and return the entry bytes.
    pub fn read(self, address: u64, width: Width) -> Result<&'a [u8], Fault> {
        let range = crate::memory::range(self.bytes.len(), address, width)?;
        if self.held.range(address..range.end as u64).next().is_some() {
            return Err(Fault::QubitMemoryAccess);
        }
        Ok(&self.bytes[range])
    }
}

impl fmt::Debug for ApplyMemory<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApplyMemory").field("bytes", &self.bytes.len()).field("held_bytes", &self.held.len()).finish()
    }
}

/// The resolved inputs and destinations of one applied function.
#[derive(Clone, Debug)]
pub struct ApplyInput<'a> {
    /// The validated module containing the function.
    pub module: &'a ValidModule,
    /// The function to apply.
    pub callee: FuncId,
    /// Arguments in parameter order.
    pub args: &'a [Argument],
    /// Result wires, least significant first.
    pub out: Range<Wire>,
    /// Fault-code wires, least significant first.
    pub fault: Range<Wire>,
    /// Steps available to the whole function.
    pub budget: u64,
    /// Any failure reserving the applied frame, before the first instruction.
    pub entry_fault: Option<Fault>,
    /// Stack bytes available below the applied entry frame, if it fit.
    pub stack_available: u64,
    /// The caller's memory at the call boundary, needed by loads and stores.
    pub memory: Option<ApplyMemory<'a>>,
    /// First free wire above all wires live on the device.
    pub scratch_start: Wire,
}

/// One field of an `apply` to a block, resolved to wires (`docs/HANDLES.md`, 6.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockField {
    /// The field's qubits, least significant first.
    pub wires: Range<Wire>,
    /// The address of the field's first byte; the field occupies `ceil(bits / 8)` bytes from it.
    pub address: u64,
}

impl BlockField {
    /// The number of bytes the field occupies.
    pub fn bytes(&self) -> u64 {
        (self.wires.end - self.wires.start).div_ceil(8)
    }
}

/// The resolved operands of one `apply` to a block whose checks passed (`docs/HANDLES.md`, 6.2 and 6.3): for
/// each value of the *in* fields' qubits, the device copies the image to `base`, writes the *in* fields into
/// their bytes and runs `callee(base)` for `budget` steps; after a return it XORs the *out* fields' bytes into
/// their qubits, after a fault its code into `fault`, on the basis configurations where every control is 1.
/// `memory` already holds the image at `base`, as every input's private memory starts.
#[derive(Clone, Debug)]
pub struct BlockApplyInput<'a> {
    /// The validated module containing the function.
    pub module: &'a ValidModule,
    /// The apply target: one `i64` parameter, the block's address, and no result.
    pub callee: FuncId,
    /// The block's address, fixed for every input by the device's placement rule.
    pub base: u64,
    /// The block's size in bytes, from `base`.
    pub size: u64,
    /// The *in* fields, in list order.
    pub ins: &'a [BlockField],
    /// The *out* fields, in list order.
    pub outs: &'a [BlockField],
    /// The control qubits: the map acts where every one is 1.
    pub controls: &'a [Wire],
    /// The fault register's five low qubits, least significant first.
    pub fault: Range<Wire>,
    /// Steps available to the whole applied function.
    pub budget: u64,
    /// A placement or setup failure, the result on every input (`out_of_memory`, `stack_overflow`).
    pub entry_fault: Option<Fault>,
    /// Stack bytes available below the applied entry frame, if it fit.
    pub stack_available: u64,
    /// The memory each input's run starts from: the caller's memory at the call with the image at `base`
    /// (the *in* fields' bytes are the emitter's to fill).
    pub memory: ApplyMemory<'a>,
    /// First free wire above all wires live on the device.
    pub scratch_start: Wire,
}

/// Stack bytes reserved by a frame with this many slots.
pub fn frame_bytes(slots: usize) -> Option<u64> {
    u64::try_from(slots).ok()?.checked_mul(crate::executor::SLOT_BYTES)
}

/// A reason gate compilation could not proceed. No device commands have been sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyError {
    /// The supplied argument or destination wire ranges do not match the interface.
    Interface,
    /// The circuit exhausted the wire address space.
    WireSpace,
    /// The instruction at the given program point needs a construction not implemented yet.
    Unsupported {
        /// Applied function.
        callee: FuncId,
        /// Block containing the instruction.
        block: BlockId,
        /// Zero-based instruction index, counting the terminator after the instructions.
        index: usize,
        /// Name of the operation.
        operation: &'static str,
        /// Construction needed to emit it.
        route: &'static str,
    },
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interface => f.write_str("invalid applied circuit interface"),
            Self::WireSpace => f.write_str("applied circuit exhausted the wire address space"),
            Self::Unsupported { callee, block, index, operation, route } => {
                write!(
                    f,
                    "cannot emit {operation} at function {}, block {}, instruction {index}: needs {route}",
                    callee.0, block.0
                )
            }
        }
    }
}

impl std::error::Error for ApplyError {}

/// Produces a complete X, CNOT and Toffoli circuit with a single private scratch lifetime.
pub trait ApplyCompiler {
    /// Whether the circuits may clear their scratch by measuring it. A run on a device that does not allow that is
    /// refused before it starts, and a circuit that does so although this says no is refused.
    fn clears_by_measurement(&self) -> bool {
        false
    }

    /// Compile one applied function. The circuit is checked before it can reach the device.
    fn compile(&mut self, input: ApplyInput<'_>) -> Result<GateBlock, RunError>;

    /// Compile one `apply` to a block. A compiler without this form refuses it by name, and the run stops.
    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let _ = input;
        Err(RunError::Device(
            "apply to a block is evaluated by the simulator only: this gate compiler does not compile it",
        ))
    }
}

impl<F> ApplyCompiler for F
where
    F: for<'a> FnMut(ApplyInput<'a>) -> Result<GateBlock, RunError>,
{
    fn compile(&mut self, input: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        self(input)
    }
}

/// A command in the circuit's dense local wire numbering. A missing control is the wire that is always 1.
enum Command {
    Flip { target: usize, controls: [usize; 2] },
    Clear { wire: usize },
    CorrectPhase { cleared: usize, controls: [usize; 2] },
}

pub(crate) struct AppliedCircuit {
    interface: Vec<Wire>,
    commands: Vec<Command>,
    scratch: usize,
}

impl AppliedCircuit {
    /// `clearing` says whether the compiler was asked to clear scratch by measuring it.
    pub(crate) fn check(input: &ApplyInput<'_>, block: &GateBlock, clearing: bool) -> Result<Self, RunError> {
        let mut interface: Vec<_> = input.out.clone().chain(input.fault.clone()).collect();
        for arg in input.args {
            if let Argument::Register(wires) = arg {
                interface.extend(wires.clone());
            }
        }
        Self::check_wires(interface, input.scratch_start, block, clearing)
    }

    /// [`AppliedCircuit::check`] for an `apply` to a block: its interface is the fields' qubits, the fault
    /// qubits and the controls.
    pub(crate) fn check_block(
        input: &BlockApplyInput<'_>,
        block: &GateBlock,
        clearing: bool,
    ) -> Result<Self, RunError> {
        let mut interface: Vec<_> = input.fault.clone().chain(input.controls.iter().copied()).collect();
        for field in input.ins.iter().chain(input.outs) {
            interface.extend(field.wires.clone());
        }
        Self::check_wires(interface, input.scratch_start, block, clearing)
    }

    fn check_wires(
        mut interface: Vec<Wire>,
        scratch_start: Wire,
        block: &GateBlock,
        clearing: bool,
    ) -> Result<Self, RunError> {
        let [BlockOp::Allocate(scratch), gates @ .., BlockOp::ReleaseZero(released)] = block.ops() else {
            return Err(RunError::Device("apply circuit needs one scratch lifetime"));
        };
        if scratch != released || scratch.start < scratch_start || scratch.end < scratch.start {
            return Err(RunError::Device("apply circuit has an invalid scratch lifetime"));
        }
        interface.sort_unstable();
        interface.dedup();
        let index: HashMap<_, _> = interface.iter().enumerate().map(|(index, &wire)| (wire, index)).collect();
        let scratch_count = usize::try_from(scratch.end - scratch.start)
            .map_err(|_| RunError::Device("apply circuit has too many wires"))?;
        let scratch_start = interface.len();
        let one = scratch_start
            .checked_add(scratch_count)
            .filter(|&index| index < usize::MAX)
            .ok_or(RunError::Device("apply circuit has too many wires"))?;
        let lookup = |wire| {
            if scratch.contains(&wire) {
                Ok(scratch_start + (wire - scratch.start) as usize)
            } else {
                index.get(&wire).copied().ok_or(RunError::Device("apply circuit names a wire outside its interface"))
            }
        };
        let operands = |wires: &[Wire], target: Option<usize>| {
            let mut found = [one; 2];
            for (i, &wire) in wires.iter().enumerate() {
                found[i] = lookup(wire)?;
                if Some(found[i]) == target || found[..i].contains(&found[i]) {
                    return Err(RunError::Device("apply circuit repeats a wire in one gate"));
                }
            }
            Ok(found)
        };
        // The scratch wires cleared by measurement and not used since: only these can still be corrected.
        let mut cleared = vec![false; one + 1];
        let mut commands = Vec::with_capacity(gates.len());
        for op in gates {
            if op.is_clearing() && !clearing {
                return Err(RunError::Device("apply circuit measures scratch, which its compiler was not asked to do"));
            }
            commands.push(match op {
                BlockOp::Gate(gate) => {
                    if gate.kind != Gate::Fixed(FixedGate::X) || gate.controls.len() > 2 {
                        return Err(RunError::Device("apply circuit requires X, CNOT and Toffoli gates"));
                    }
                    let target = lookup(gate.target)?;
                    let controls = operands(&gate.controls, Some(target))?;
                    for wire in [target, controls[0], controls[1]] {
                        cleared[wire] = false;
                    }
                    Command::Flip { target, controls }
                }
                BlockOp::Clear(wire) => {
                    if !scratch.contains(wire) {
                        return Err(RunError::Device("apply circuit measures a wire that is not its scratch"));
                    }
                    let wire = lookup(*wire)?;
                    cleared[wire] = true;
                    Command::Clear { wire }
                }
                BlockOp::CorrectPhase { cleared: wire, controls } => {
                    let wire = lookup(*wire)?;
                    if !cleared[wire] || controls.len() > 2 {
                        return Err(RunError::Device("apply circuit has an invalid phase correction"));
                    }
                    Command::CorrectPhase { cleared: wire, controls: operands(controls, Some(wire))? }
                }
                BlockOp::Allocate(_) | BlockOp::ReleaseZero(_) => {
                    return Err(RunError::Device("apply circuit needs one scratch lifetime"));
                }
            });
        }
        Ok(Self { interface, commands, scratch: scratch_count })
    }

    pub(crate) fn send(block: &GateBlock, device: &mut dyn Device) -> Result<(), RunError> {
        for op in block.ops() {
            op.send(device)?;
        }
        Ok(())
    }

    /// Returns the total input weight whose fault code was XORed into the destination: the weight of the
    /// configurations on which one of the `fault` wires (the five qubits of the code) changed. `clearing` gives the
    /// outcomes of the measurements that clear scratch.
    pub(crate) fn simulate(
        &self,
        state: &mut QuantumState,
        fault: Range<Wire>,
        clearing: &mut impl Rng,
    ) -> Result<Option<f64>, RunError> {
        let fault = fault
            .map(|wire| {
                self.interface
                    .binary_search(&wire)
                    .map_err(|_| RunError::Device("apply fault wire outside its interface"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        state.admit(self.scratch as u64)?;
        let bindings = self
            .interface
            .iter()
            .map(|&wire| state.device_wires.qubit(wire).ok_or(RunError::Device("apply wire is not allocated")))
            .collect::<Result<Vec<_>, _>>()?;
        let width = u64::BITS as usize;
        let one = bindings.len() + self.scratch;
        let mut wires = vec![0u64; one + 1];
        // A wire is measured once for the whole superposition: every batch of configurations sees the same outcomes.
        let clearings = self.commands.iter().filter(|command| matches!(command, Command::Clear { .. })).count();
        let outcomes: Vec<bool> = (0..clearings).map(|_| clearing.random()).collect();
        // All lanes of the last outcome of each cleared wire.
        let mut outcome = vec![0u64; if clearings == 0 { 0 } else { one }];
        let mut source = state.amplitudes().iter();
        let mut result = BTreeMap::new();
        let mut fault_weight = None;
        loop {
            let mut batch = source.by_ref().take(width).map(|(config, &amp)| (config.clone(), amp)).collect::<Vec<_>>();
            if batch.is_empty() {
                break;
            }
            wires.fill(0);
            wires[one] = u64::MAX >> (width - batch.len());
            for (lane, (config, _)) in batch.iter().enumerate() {
                for (word, &qubit) in wires.iter_mut().zip(&bindings) {
                    *word |= u64::from(qubit.is_set(config)) << lane;
                }
            }
            let before: Vec<u64> = fault.iter().map(|&index| wires[index]).collect();
            let mut outcomes = outcomes.iter();
            let mut negative = 0;
            // A native flip permutes definite inputs, so each bit in the word follows one input. Measuring a wire
            // after H with outcome 1 negates the inputs on which it holds 1.
            for command in &self.commands {
                match *command {
                    Command::Flip { target, controls: [a, b] } => wires[target] ^= wires[a] & wires[b],
                    Command::Clear { wire } => {
                        outcome[wire] = if *outcomes.next().expect("one per clearing") { u64::MAX } else { 0 };
                        negative ^= outcome[wire] & wires[wire];
                        wires[wire] = 0;
                    }
                    Command::CorrectPhase { cleared, controls: [a, b] } => {
                        negative ^= outcome[cleared] & wires[a] & wires[b];
                    }
                }
            }
            if wires[bindings.len()..one].iter().any(|&word| word != 0) {
                return Err(RunError::Device("apply circuit left nonzero scratch"));
            }
            if negative & wires[one] != 0 {
                return Err(RunError::Device("apply circuit left a sign after clearing scratch by measurement"));
            }
            let changed = fault.iter().zip(&before).fold(0, |lanes, (&index, &old)| lanes | (wires[index] ^ old));
            for (lane, (config, amplitude)) in batch.iter_mut().enumerate() {
                for (&word, &qubit) in wires.iter().zip(&bindings) {
                    qubit.assign(config, word >> lane & 1 != 0);
                }
                if changed >> lane & 1 != 0 {
                    *fault_weight.get_or_insert(0.0) += amplitude.norm_sqr();
                }
            }
            result.extend(batch);
        }
        state.replace_amplitudes(result);
        state.note_qubit_peak(self.scratch);
        Ok(fault_weight)
    }
}
