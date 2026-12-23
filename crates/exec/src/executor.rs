//! The executor's state, its construction, and the public stepping interface.

use bennett_ir::{BlockId, Fault, FuncId, Function, Module, Operand, Qubits, Slot, Type, ValidModule};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use thiserror::Error;

use crate::apply_device::{ApplyCompiler, ApplyError};
use crate::apply_report::ApplyReport;
use crate::device::Device;
use crate::device_io::DeviceContext;
use crate::handles::{self, Handles};
use crate::journal::{Journal, Undo};
use crate::measure::Collector;
use crate::memory::Memory;
use crate::quantum::{Dropped, QuantumState};
use crate::region::RegionCost;
use crate::snapshot::{ClassicalSnapshot, QuantumSnapshot, Snapshot};

/// How to run.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// The most steps the run may take; the next step faults with [`Fault::Budget`]. `None` is unbounded.
    pub budget: Option<u64>,
    /// The most basis configurations the quantum state may hold; a gate that would exceed it stops the run
    /// with [`RunError::ConfigurationLimit`]. `None` is unbounded. Each configuration costs memory and time
    /// in every later quantum step, and its count can double with every gate. This is a limit of the
    /// simulator, not part of the program's meaning, so it is not a fault.
    pub max_configurations: Option<usize>,
    /// The seed of the generator that `measure` samples with.
    pub seed: u64,
    /// Whether to keep the undo journal, so that the run can be reversed.
    pub reversible: bool,
    /// Whether an `apply` may fault for some values of its arguments and the run continue. By default
    /// (`false`) the first such `apply` stops the run with [`RunError::RegionFault`]: a program cannot detect
    /// a fault for only some argument values with certainty, and the other values continue with the
    /// interference gone, so a run that went on would look like a success. Set it for programs that inspect
    /// their fault registers on purpose. Either way the faults are counted in [`Stats`].
    pub allow_region_faults: bool,
    /// Whether to run the machine's meaning instead of the simulator's strict mode (the default,
    /// `docs/design/device.md`, "Strict mode"). Strict mode adds one diagnostic no device can make, as a sanitizer
    /// does: an `apply` faulting for only some argument values stops the run. On the machine the fault code
    /// is in the fault register, the program's to measure. Since `qfree` became the partial trace this does
    /// exactly what `allow_region_faults` does.
    pub machine_meaning: bool,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The entry returned, or `exit` finished the run. Only integer results carry a scalar value.
    Returned(Option<u128>),
    /// Execution stopped with a named fault. The state is as it was before the faulting step.
    Faulted(Fault),
    /// A device failed or the simulator stopped the run at one of its own limits or checks.
    /// On a simulator stop, the state is as it was before the step.
    Stopped(RunError),
}

/// A device command failure or a simulator stop. This ends the run without becoming a fault code
/// the program can read. Quantum steps inside an applied function fault `quantum_in_region` first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RunError {
    /// A device command failed.
    #[error("{0}")]
    Device(&'static str),
    /// A circuit clears scratch by measuring it, and the device does not allow that.
    #[error("this device does not allow clearing temporary qubits by measuring them")]
    ClearingNotAllowed,
    /// Gate compilation refused an applied function.
    #[error(transparent)]
    Apply(#[from] ApplyError),
    /// The host could not give the simulator memory to store qubits: a register being allocated, or the
    /// record of the qubits a release keeps. The state is as it was before the step. A limit of the host,
    /// not part of the program's meaning; a run on an external device names registers without storing them.
    #[error("the simulator cannot store {qubits} more qubits in the memory of this host")]
    QubitStorage {
        /// The qubits that could not be stored.
        qubits: u64,
    },
    /// An allocation, or an applied circuit's scratch, would raise the qubits the simulator holds at once
    /// above 2^32 - 1, what its counts in [`Stats`] hold. Each register may have up to 2^32 - 1 qubits; a
    /// run on an external device is not limited so. The state is as it was before the step.
    #[error("the simulator would hold {live} + {more} qubits at once; it counts at most 4294967295")]
    QubitCount {
        /// The qubits held before the step.
        live: u64,
        /// The qubits the step adds.
        more: u64,
    },
    /// A gate would raise the number of basis configurations above the run's limit.
    #[error("a gate would raise the number of basis configurations above the limit of {limit}")]
    ConfigurationLimit {
        /// The limit the run was given ([`Options::max_configurations`]).
        limit: usize,
    },
    /// An `apply` faulted for at least one value of its arguments, and the run does not allow region faults
    /// ([`Options::allow_region_faults`]). The simulator sees every configuration; a program could not.
    #[error("region fault: an apply faulted ({fault}) on {faulting} of {configurations} basis configurations")]
    RegionFault {
        /// The applied function.
        callee: FuncId,
        /// The fault of the first faulting configuration, in configuration order.
        fault: Fault,
        /// The number of basis configurations on which the function faulted.
        faulting: usize,
        /// The number of basis configurations it ran on.
        configurations: usize,
    },
}

/// Why a step did not complete: a fault of the program or a limit of the simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Halt {
    Fault(Fault),
    Stop(RunError),
}

impl From<Fault> for Halt {
    fn from(fault: Fault) -> Self {
        Halt::Fault(fault)
    }
}

impl From<RunError> for Halt {
    fn from(error: RunError) -> Self {
        Halt::Stop(error)
    }
}

/// Why a run could not start.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StartError {
    /// The requested entry function is not in the module.
    #[error("there is no entry function {0}")]
    InvalidEntry(u32),
    /// External devices need a lowering for every applied function.
    #[error("the controller was started without an apply gate compiler")]
    ApplyNotLowered,
    /// The compiler was asked to clear scratch by measuring it, and the device does not allow that.
    #[error("this device does not allow clearing temporary qubits by measuring them")]
    ClearingNotAllowed,
    /// The module's memory cannot be allocated on this host.
    #[error("cannot allocate {0} bytes of memory")]
    MemoryTooLarge(u64),
    /// The wrong number of entry arguments.
    #[error("@{function} takes {expected} arguments, {found} given")]
    ArgumentCount {
        /// The entry function.
        function: String,
        /// Its number of parameters.
        expected: usize,
        /// The number of arguments given.
        found: usize,
    },
    /// An entry parameter that is a register handle, which cannot be passed from outside.
    #[error("parameter {index} of @{function} is a register; an entry function takes integers")]
    RegisterParameter {
        /// The entry function.
        function: String,
        /// The parameter's position, from 0.
        index: usize,
    },
    /// An entry argument that does not fit its parameter.
    #[error("argument {index} ({value}) does not fit in {ty}")]
    ArgumentRange {
        /// The argument's position, from 0.
        index: usize,
        /// The value given.
        value: u64,
        /// The parameter type.
        ty: Type,
    },
}

/// Why a reverse step was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReverseError {
    /// The run was not started in reversible mode.
    #[error("the run keeps no journal; start it with `reversible` set")]
    NotReversible,
    /// The next step to undo is a measurement, which destroyed information.
    #[error("cannot reverse past a measurement")]
    PastMeasurement,
}

/// Counts reported after a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Steps taken by the run, not counting steps inside coherent regions.
    pub steps: u64,
    /// The run's step budget, if it has one.
    pub budget: Option<u64>,
    /// The run's limit on basis configurations, if it has one.
    pub max_configurations: Option<usize>,
    /// Steps taken inside coherent regions, summed over every basis configuration they ran on.
    pub region_steps: u64,
    /// What computing the coherent regions cost the executor: a report of the simulator, not part of the
    /// meaning.
    pub region_cost: RegionCost,
    /// Executions of `apply` (forward or, when reversing, backward) that faulted on at least one basis
    /// configuration. The configurations are those of nonzero amplitude: negligible ones are dropped.
    pub region_faults: u64,
    /// The weight (summed squared amplitude) of the faulting configurations, summed over those executions.
    pub region_fault_weight: f64,
    /// The largest weight of the faulting configurations in any one of those executions.
    pub region_fault_max_weight: f64,
    /// The size of the undo journal, in reversible mode.
    pub journal_bytes: Option<usize>,
    /// Memory bytes that hold qubits now (`docs/design/device.md`, "Qubits in memory"). Each is an 8-qubit
    /// register, counted in `live_qubits` too.
    pub memory_qubit_bytes: usize,
    /// Qubits allocated now, those left over included. The simulator keeps the total within a `u32`
    /// ([`RunError::QubitCount`]).
    pub live_qubits: u32,
    /// Qubits left over now: the columns the simulator keeps for registers released by `qfree` while not
    /// zero (`docs/design/device.md`, "Releasing a register"). A report of the simulator.
    pub leftover_qubits: u32,
    /// Executions of `qfree` (forward) whose register was not zero in some configuration of nonzero
    /// amplitude. A report of the simulator, which no program can read: the release is the partial trace
    /// either way, and a device could not tell (the nonzero part may have arbitrarily small weight).
    pub nonzero_releases: u64,
    /// The weight (summed squared amplitude) of the configurations where the released register was not zero,
    /// summed over those executions.
    pub nonzero_release_weight: f64,
    /// What the simulator dropped after gates in the whole run, reversal included: configurations whose
    /// nonzero amplitude was at most `f64::EPSILON`, and their weight (`docs/design/device.md`, "The simulator's
    /// own stops and reports"). A report of the simulator, which no program can read.
    pub dropped: Dropped,
    /// Peak allocated qubits, including scratch for simulated applied circuits.
    pub peak_live_qubits: u32,
    /// Basis configurations with nonzero amplitude now.
    pub configurations: usize,
    /// The most basis configurations at once.
    pub peak_configurations: usize,
}

/// One activation of a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frame {
    /// The function.
    pub func: FuncId,
    /// The block executing.
    pub block: BlockId,
    /// The next instruction in the block; the terminator's position is the block's instruction count.
    pub inst: usize,
    /// Where the frame's slots start in the executor's slot stack.
    pub base: usize,
    /// The stack pointer when the frame was entered, restored when it returns.
    pub entry_stack_pointer: u64,
}

/// Bytes of stack a frame reserves per slot. A slot holds a value of up to 128 bits, but nearly all are
/// 64 bits or less, so a slot is accounted as one 64-bit word.
pub(crate) const SLOT_BYTES: u64 = 8;

/// The classical result of a forward run on a device.
#[derive(Debug)]
pub struct DeviceRun {
    /// How the run ended.
    pub outcome: Outcome,
    /// Steps completed before the run ended.
    pub steps: u64,
    /// The console output.
    pub tape: Vec<u8>,
}

/// Executes a valid module, forward and, in reversible mode, backward.
pub struct Executor<'m> {
    pub(crate) module: &'m ValidModule,
    pub(crate) memory: Memory,
    /// The slots of every frame, each frame a contiguous window. Values above the live frames are dead.
    pub(crate) slots: Vec<u128>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) stack_pointer: u64,
    pub(crate) stack_floor: u64,
    pub(crate) tape: Vec<u8>,
    pub(crate) quantum: QuantumState,
    /// The handles the run has given and the registers they name.
    pub(crate) handles: Handles,
    pub(crate) journal: Option<Journal>,
    pub(crate) outcome: Option<Outcome>,
    pub(crate) steps: u64,
    pub(crate) budget: Option<u64>,
    pub(crate) max_configurations: Option<usize>,
    /// The depth of the frames belonging to whoever started the current run: 0 for the program, the
    /// caller's depth inside a coherent region.
    pub(crate) base_depth: usize,
    pub(crate) in_region: bool,
    /// What computing regions cost, and the most journal bytes the current region run held.
    pub(crate) region_cost: RegionCost,
    pub(crate) run_journal_peak: usize,
    /// A journal kept for reuse by coherent regions, which always run reversibly.
    pub(crate) spare_journal: Journal,
    /// A buffer for argument values, kept to avoid allocating per call.
    pub(crate) scratch: Vec<u128>,
    pub(crate) rng: ChaCha8Rng,
    /// Outcomes of clearing compiled circuits' scratch, apart from `rng` so that they move no measurement of the program.
    pub(crate) clearing_rng: ChaCha8Rng,
    pub(crate) region_steps: u64,
    /// One report per `apply` executed forward and evaluated directly (`apply_report`), kept only after
    /// [`Executor::keep_apply_reports`].
    pub(crate) apply_reports: Vec<ApplyReport>,
    /// Whether to keep the reports.
    pub(crate) keep_apply_reports: bool,
    /// The `apply` instructions executed forward so far, compiled or evaluated; undoing one takes one off.
    pub(crate) applies: u64,
    pub(crate) allow_region_faults: bool,
    pub(crate) region_faults: u64,
    pub(crate) region_fault_weight: f64,
    pub(crate) region_fault_max_weight: f64,
    /// The journal-content observer, when turned on. It only copies what steps already journalled.
    pub(crate) journal_measurement: Option<Collector>,
    /// Whether the run was started reversible, so that `step_back` may undo it.
    pub(crate) reversible: bool,
}

impl<'m> Executor<'m> {
    /// Prepares to run `entry` on `args`: memory holds the data image and the entry frame is pushed. If
    /// the entry frame does not fit on the stack the run has already faulted.
    pub fn new(module: &'m ValidModule, entry: FuncId, args: &[u64], options: Options) -> Result<Self, StartError> {
        Self::start(module, entry, args, options, true)
    }

    /// Runs the controller on a fresh device without a compiler for `apply`. The module must contain no `apply`.
    /// Wires still live when execution stops remain allocated on the device.
    pub fn run_on(
        module: &'m ValidModule,
        entry: FuncId,
        args: &[u64],
        budget: Option<u64>,
        device: &mut dyn Device,
    ) -> Result<DeviceRun, StartError> {
        if module
            .functions
            .iter()
            .flat_map(|f| &f.blocks)
            .flat_map(|b| &b.insts)
            .any(|inst| matches!(inst, bennett_ir::Inst::Apply { .. }))
        {
            return Err(StartError::ApplyNotLowered);
        }
        Self::run_on_device(module, entry, args, budget, device, None)
    }

    /// Runs the controller on a fresh device, using the compiler when execution reaches an `apply`.
    /// Wires still live when execution stops remain allocated on the device.
    pub fn run_on_with_apply(
        module: &'m ValidModule,
        entry: FuncId,
        args: &[u64],
        budget: Option<u64>,
        device: &mut dyn Device,
        compiler: &mut dyn ApplyCompiler,
    ) -> Result<DeviceRun, StartError> {
        if compiler.clears_by_measurement() && device.clearing().is_none() {
            return Err(StartError::ClearingNotAllowed);
        }
        Self::run_on_device(module, entry, args, budget, device, Some(compiler))
    }

    fn run_on_device<'device>(
        module: &'m ValidModule,
        entry: FuncId,
        args: &[u64],
        budget: Option<u64>,
        device: &'device mut dyn Device,
        compiler: Option<&'device mut dyn ApplyCompiler>,
    ) -> Result<DeviceRun, StartError> {
        let mut executor = Executor::start(module, entry, args, Options { budget, ..Options::default() }, false)?;
        let outcome = executor.run_with(&mut DeviceContext { external: Some(device), compiler, limit: None });
        Ok(DeviceRun { outcome, steps: executor.steps, tape: executor.tape })
    }

    fn start(
        module: &'m ValidModule,
        entry: FuncId,
        args: &[u64],
        options: Options,
        simulate: bool,
    ) -> Result<Self, StartError> {
        let function = module.functions.get(entry.index()).ok_or(StartError::InvalidEntry(entry.0))?;
        check_arguments(function, args)?;
        let mut executor = Executor {
            module,
            memory: initial_memory(module)?,
            slots: Vec::new(),
            frames: Vec::new(),
            stack_pointer: module.memory_size,
            stack_floor: module.static_end(),
            tape: Vec::new(),
            quantum: if simulate { QuantumState::default() } else { QuantumState::without_simulator() },
            handles: Handles::default(),
            journal: None,
            outcome: None,
            steps: 0,
            budget: options.budget,
            max_configurations: options.max_configurations,
            base_depth: 0,
            in_region: false,
            region_cost: RegionCost::default(),
            run_journal_peak: 0,
            spare_journal: Journal::default(),
            scratch: Vec::new(),
            rng: ChaCha8Rng::seed_from_u64(options.seed),
            clearing_rng: clearing_rng(options.seed),
            region_steps: 0,
            apply_reports: Vec::new(),
            keep_apply_reports: false,
            applies: 0,
            allow_region_faults: options.allow_region_faults || options.machine_meaning,
            region_faults: 0,
            region_fault_weight: 0.0,
            region_fault_max_weight: 0.0,
            journal_measurement: None,
            reversible: options.reversible,
        };
        let args: Vec<u128> = args.iter().map(|&arg| u128::from(arg)).collect();
        if let Err(fault) = executor.push_frame(entry, &args) {
            executor.outcome = Some(Outcome::Faulted(fault));
        }
        executor.journal = options.reversible.then(Journal::default);
        Ok(executor)
    }

    /// Executes one step, unless the run has ended; returns the outcome once it has.
    pub fn step(&mut self) -> Option<Outcome> {
        self.step_with(&mut DeviceContext { limit: self.max_configurations, ..DeviceContext::default() })
    }

    /// Executes one simulator step, compiling `apply` to gates with the machine's fault semantics.
    pub fn step_emitted(&mut self, compiler: &mut dyn ApplyCompiler) -> Option<Outcome> {
        self.step_with(&mut DeviceContext { external: None, compiler: Some(compiler), limit: self.max_configurations })
    }

    fn step_with(&mut self, context: &mut DeviceContext<'_>) -> Option<Outcome> {
        if self.outcome.is_some() {
            return self.outcome;
        }
        if self.budget_reached() {
            self.outcome = Some(Outcome::Faulted(Fault::Budget));
            return self.outcome;
        }
        let pending = self.measure_before_step();
        match self.execute(context) {
            Ok(()) => {
                if let Some(pending) = pending {
                    self.measure_after_step(pending);
                }
                self.steps += 1;
                if self.in_region {
                    let journal = self.journal.as_ref().map_or(0, Journal::bytes);
                    self.run_journal_peak = self.run_journal_peak.max(journal);
                }
            }
            Err(Halt::Fault(fault)) => self.outcome = Some(Outcome::Faulted(fault)),
            Err(Halt::Stop(error)) => self.outcome = Some(Outcome::Stopped(error)),
        }
        self.outcome
    }

    /// Whether the budget is spent: the steps taken reach it.
    pub(crate) fn budget_reached(&self) -> bool {
        self.budget.is_some_and(|budget| self.steps >= budget)
    }

    /// Steps until the run ends.
    pub fn run(&mut self) -> Outcome {
        self.run_with(&mut DeviceContext { limit: self.max_configurations, ..DeviceContext::default() })
    }

    /// Runs the simulator to completion, compiling `apply` to gates with the machine's fault semantics.
    pub fn run_emitted(&mut self, compiler: &mut dyn ApplyCompiler) -> Outcome {
        self.run_with(&mut DeviceContext { external: None, compiler: Some(compiler), limit: self.max_configurations })
    }

    fn run_with(&mut self, context: &mut DeviceContext<'_>) -> Outcome {
        loop {
            if let Some(outcome) = self.step_with(context) {
                return outcome;
            }
        }
    }

    /// Undoes the most recent step. A run that ended in a fault or was stopped at a limit is first returned
    /// to running, which changes nothing else; a run whose entry frame never fit has no frame and nothing to undo, so its
    /// fault is part of its entry state. Returns `false` when there is nothing left to undo.
    pub fn step_back(&mut self) -> Result<bool, ReverseError> {
        if !self.reversible {
            return Err(ReverseError::NotReversible);
        }
        let journal = self.journal.as_ref().ok_or(ReverseError::NotReversible)?;
        if matches!(self.outcome, Some(Outcome::Faulted(_) | Outcome::Stopped(_))) && !self.frames.is_empty() {
            self.outcome = None;
        }
        match journal.last() {
            None => Ok(false),
            Some(Undo::Measure) => Err(ReverseError::PastMeasurement),
            Some(_) => {
                self.undo_last();
                self.steps = self.steps.saturating_sub(1);
                Ok(true)
            }
        }
    }

    /// Undoes every step, back to the state `new` left; returns the number of steps undone.
    pub fn reverse(&mut self) -> Result<u64, ReverseError> {
        let mut undone = 0;
        while self.step_back()? {
            undone += 1;
        }
        Ok(undone)
    }

    /// How the run ended, or `None` while it is running.
    pub fn outcome(&self) -> Option<Outcome> {
        self.outcome
    }

    /// The console output so far.
    pub fn tape(&self) -> &[u8] {
        &self.tape
    }

    /// A simulator snapshot, for comparison by a test harness or a report.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            classical: ClassicalSnapshot {
                memory: self.memory.to_vec(),
                frames: self.frames.clone(),
                slots: self.slots[..self.live_top()].to_vec(),
                stack_pointer: self.stack_pointer,
                tape: self.tape.clone(),
                outcome: self.outcome,
                steps: self.steps,
                handles: self.handles.table(),
            },
            quantum: QuantumSnapshot::of(&self.quantum),
        }
    }

    /// Keeps a step report for each `apply` the run executes from now on and the simulator evaluates
    /// directly (`docs/design/device.md`, "The step report"). Without it the run keeps none.
    pub fn keep_apply_reports(&mut self) {
        self.keep_apply_reports = true;
    }

    /// The step reports kept, in the order the `apply` instructions executed; an `apply` compiled to gates
    /// (`--apply-circuit`, another device) has none but takes a position, and undoing an `apply` adds none.
    pub fn apply_reports(&self) -> &[ApplyReport] {
        &self.apply_reports
    }

    /// The counts of the run so far.
    pub fn stats(&self) -> Stats {
        Stats {
            steps: self.steps,
            budget: self.budget,
            max_configurations: self.max_configurations,
            region_steps: self.region_steps,
            region_cost: self.region_cost,
            region_faults: self.region_faults,
            region_fault_weight: self.region_fault_weight,
            region_fault_max_weight: self.region_fault_max_weight,
            journal_bytes: self.journal.as_ref().map(Journal::bytes),
            memory_qubit_bytes: self.quantum.cells().len(),
            live_qubits: counted(self.quantum.live_qubits()),
            leftover_qubits: counted(self.quantum.leftover_qubits()),
            nonzero_releases: self.quantum.nonzero_releases,
            nonzero_release_weight: self.quantum.nonzero_release_weight,
            dropped: self.quantum.dropped,
            peak_live_qubits: counted(self.quantum.peak_qubits()),
            configurations: self.quantum.configurations(),
            peak_configurations: self.quantum.peak_configurations(),
        }
    }

    pub(crate) fn function(&self, id: FuncId) -> &'m Function {
        let module: &'m Module = self.module;
        module.function(id)
    }

    pub(crate) fn top(&self) -> &Frame {
        self.frames.last().expect("a running executor has a frame")
    }

    pub(crate) fn top_mut(&mut self) -> &mut Frame {
        self.frames.last_mut().expect("a running executor has a frame")
    }

    /// The end of the live frames' slots.
    pub(crate) fn live_top(&self) -> usize {
        self.frames.last().map_or(0, |frame| frame.base + self.function(frame.func).slot_count())
    }

    pub(crate) fn slot(&self, slot: Slot) -> u128 {
        self.slots[self.top().base + slot.index()]
    }

    /// The handle, the allocation's number, of the register `slot` names: an `i64` slot holds it, a `qN` slot
    /// holds it above the register's head column ([`handles::register_value`]).
    pub(crate) fn handle_number(&self, slot: Slot) -> u64 {
        match self.slot_type(slot) {
            Type::Qreg(_) => handles::number_in(self.slot(slot)),
            Type::Int(_) => self.slot(slot) as u64,
        }
    }

    /// The handle an operand names: a slot's as [`Executor::handle_number`] reads it, or an `i64` constant.
    pub(crate) fn handle_of(&self, operand: &Operand) -> u64 {
        match operand {
            Operand::Slot(slot) => self.handle_number(*slot),
            Operand::Const(_) => self.read_word(operand),
        }
    }

    /// The register the handle in `slot` names: its head column and its width; `dangling_register` if the
    /// handle names no allocated register (released, or never allocated).
    pub(crate) fn register(&self, slot: Slot) -> Result<(usize, Qubits), Fault> {
        self.register_of(self.handle_number(slot))
    }

    /// The register `handle` names: its head column and its width; `dangling_register` if it names none.
    pub(crate) fn register_of(&self, handle: u64) -> Result<(usize, Qubits), Fault> {
        let entry = self.handles.get(handle)?;
        Ok((self.quantum.resolve(entry.register).expect("a live handle names a live register"), entry.qubits))
    }

    /// The value of an operand of 64 bits or fewer: an address, a size, a budget.
    pub(crate) fn read_word(&self, operand: &Operand) -> u64 {
        self.read(operand) as u64
    }

    pub(crate) fn read(&self, operand: &Operand) -> u128 {
        match *operand {
            Operand::Slot(slot) => self.slot(slot),
            Operand::Const(value) => value.value(),
        }
    }

    pub(crate) fn slot_type(&self, slot: Slot) -> Type {
        self.module.slot_type(self.top().func, slot)
    }

    /// Appends a record to the journal, if there is one.
    pub(crate) fn record(&mut self, undo: Undo) {
        if let Some(journal) = &mut self.journal {
            journal.push(undo);
        }
    }

    /// Appends a word to the journal, if there is one.
    pub(crate) fn record_word(&mut self, word: u128) {
        if let Some(journal) = &mut self.journal {
            journal.push_word(word);
        }
    }
}

/// A qubit total of the simulator as `Stats` reports it: `QubitCount` keeps every total within a `u32`.
fn counted(qubits: u64) -> u32 {
    u32::try_from(qubits).expect("the simulator admits at most u32::MAX qubits at once")
}

/// The generator of clearing outcomes: another stream of the generator that `seed` gives the program's measurements.
pub(crate) fn clearing_rng(seed: u64) -> ChaCha8Rng {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(1);
    rng
}

fn check_arguments(entry: &Function, args: &[u64]) -> Result<(), StartError> {
    if entry.params.len() != args.len() {
        let (expected, found) = (entry.params.len(), args.len());
        return Err(StartError::ArgumentCount { function: entry.name.clone(), expected, found });
    }
    for (index, (param, &value)) in entry.params.iter().zip(args).enumerate() {
        match param.ty {
            Type::Qreg(_) => return Err(StartError::RegisterParameter { function: entry.name.clone(), index }),
            Type::Int(width) if u128::from(value) > width.mask() => {
                return Err(StartError::ArgumentRange { index, value, ty: param.ty });
            }
            Type::Int(_) => {}
        }
    }
    Ok(())
}

fn initial_memory(module: &Module) -> Result<Memory, StartError> {
    let too_large = StartError::MemoryTooLarge(module.memory_size);
    let size = usize::try_from(module.memory_size).map_err(|_| too_large.clone())?;
    let mut memory = Vec::new();
    memory.try_reserve_exact(size).map_err(|_| too_large)?;
    memory.resize(size, 0);
    for segment in &module.data {
        // The validator placed every segment inside memory.
        let start = segment.address as usize;
        let bytes = segment.encode();
        memory[start..start + bytes.len()].copy_from_slice(&bytes);
    }
    Ok(Memory::new(memory))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reused_frame_reads_zero_before_definition() {
        let module = bennett_ir::load(
            r#"
memory 64
func @main() {
entry:
    call @callee()
    call @callee()
    ret
}
func @callee() {
entry:
    %local = shl i128 1, 100
    ret
}
"#,
        )
        .expect("valid program");
        let entry = module.function_named("main").expect("main");
        for reversible in [false, true] {
            let mut exec =
                Executor::new(&module, entry, &[], Options { reversible, ..Options::default() }).expect("entry fits");
            for _ in 0..4 {
                assert_eq!(exec.step(), None);
            }
            assert_eq!(exec.slot(Slot(0)), 0, "the second call starts before writing its local");

            if reversible {
                assert!(exec.step_back().expect("undo the second call"));
                assert!(exec.step_back().expect("undo the first return"));
                assert_eq!(exec.slot(Slot(0)), 1 << 100, "undo restores the first call's local");
            }
        }
    }
}
