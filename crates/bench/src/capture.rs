//! The first apply of a program: evaluated directly, and compiled.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::time::Instant;

use bennett_emit::{
    ApplyOptions, CompiledApply, Construction, CountingDevice, LowerControls, compile_block_apply_with,
};
use bennett_exec::{
    ApplyCompiler, ApplyInput, ApplyReport, BlockApplyInput, BlockField, BlockOp, Executor, GateBlock, Options,
    RunError, Snapshot, Wire,
};
use bennett_ir::{Const, FuncId, Inst, Operand, ValidModule, Width, load as load_text, validate};

/// The bits of the *in* fields, and those of the *out* fields followed by the fault code.
pub type Bits = Vec<bool>;

/// What the device's direct evaluation of the apply gives.
pub struct Direct {
    /// The steps of the longest input.
    pub budget: u64,
    /// The output of each input.
    pub outputs: BTreeMap<Bits, Bits>,
}

/// The wires an apply reads and writes, in field order.
#[derive(Clone, Default)]
pub struct Interface {
    /// The *in* fields.
    pub inputs: Vec<Range<Wire>>,
    /// The *out* fields, then the fault register.
    pub outputs: Vec<Range<Wire>>,
}

impl Interface {
    fn of(input: &BlockApplyInput<'_>) -> Self {
        let wires = |field: &BlockField| field.wires.clone();
        let outputs = input.outs.iter().map(wires).chain([input.fault.clone()]);
        Self { inputs: input.ins.iter().map(wires).collect(), outputs: outputs.collect() }
    }

    /// The number of its qubits.
    pub fn len(&self) -> u64 {
        self.inputs.iter().chain(&self.outputs).map(|wires| wires.end - wires.start).sum()
    }

    /// Numbers the interface's wires and then `scratch` from 0: device registers leave gaps between them.
    pub fn numbering(&self, scratch: Range<Wire>) -> impl Fn(Wire) -> usize {
        let mut start = 0;
        let mut ranges: Vec<(Range<Wire>, u64)> = Vec::new();
        for wires in self.inputs.iter().chain(&self.outputs).chain([&scratch]) {
            ranges.push((wires.clone(), start));
            start += wires.end - wires.start;
        }
        // Most gates act on scratch.
        ranges.reverse();
        move |wire| {
            let (wires, first) = ranges.iter().find(|(wires, _)| wires.contains(&wire)).expect("a wire of the apply");
            (first + (wire - wires.start)) as usize
        }
    }
}

/// The compiled apply.
pub struct Emitted {
    /// The circuit.
    pub compiled: CompiledApply,
    /// Its interface.
    pub interface: Interface,
    /// When the compilation started.
    pub started: Instant,
    /// When it finished.
    pub finished: Instant,
}

impl Emitted {
    /// The scratch wires: the emitter allocates them once.
    pub fn scratch(&self) -> Range<Wire> {
        let mut lifetimes = self
            .compiled
            .block
            .ops()
            .iter()
            .filter_map(|op| if let BlockOp::Allocate(wires) = op { Some(wires.clone()) } else { None });
        let first = lifetimes.next().unwrap_or(0..0);
        assert_eq!(lifetimes.next(), None, "one scratch lifetime");
        first
    }

    /// Instruction layers after the definite prefix, 0 for a construction without them.
    pub fn ticks(&self) -> u64 {
        match self.compiled.construction {
            Construction::StepMachine { ticks } => ticks,
            _ => 0,
        }
    }
}

pub fn load(path: &Path) -> Result<ValidModule, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    load_text(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The entry of a program: `main`, or the entry the C runtime supplies.
fn entry(module: &ValidModule) -> Result<FuncId, String> {
    module.function_named("__bennett_entry").or_else(|| module.function_named("main")).ok_or("no entry".to_owned())
}

/// What the compiler is given at one apply, besides its interface.
pub struct Given {
    base: u64,
    stack_available: u64,
    budget: u64,
    /// The memory, without the bytes that hold qubits.
    memory: Vec<Option<u8>>,
}

impl Given {
    fn of(input: &BlockApplyInput<'_>) -> Self {
        let byte = |address| input.memory.read(address, Width::BYTE).ok().map(|bytes| bytes[0]);
        Self {
            base: input.base,
            stack_available: input.stack_available,
            budget: input.budget,
            memory: (0..input.memory.byte_len()).map(byte).collect(),
        }
    }

    /// Whether the block is at the same place with the same limits.
    pub fn same_frame(&self, other: &Self) -> bool {
        (self.base, self.stack_available, self.budget) == (other.base, other.stack_available, other.budget)
    }

    /// The addresses whose bytes differ.
    pub fn differences(&self, other: &Self) -> Vec<usize> {
        let differ = |&address: &usize| self.memory.get(address) != other.memory.get(address);
        (0..self.memory.len().max(other.memory.len())).filter(differ).collect()
    }
}

/// Shows applies to `visit` as the program reaches them, in place of compiling them.
struct Applies<'a> {
    visit: &'a mut dyn FnMut(BlockApplyInput<'_>) -> Result<(), String>,
    left: usize,
    error: Option<String>,
}

impl ApplyCompiler for Applies<'_> {
    fn compile(&mut self, _: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        Err(RunError::Device("the benchmark compiles applies to a block"))
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let scratch = input.scratch_start..input.scratch_start;
        self.error = (self.visit)(input).err();
        self.left -= 1;
        if self.error.is_some() || self.left == 0 {
            return Err(RunError::Device("no further apply is wanted"));
        }
        Ok(GateBlock::from_ops("unused", [BlockOp::Allocate(scratch.clone()), BlockOp::ReleaseZero(scratch)]))
    }
}

/// Runs a program on a device that only counts and measures 0 everywhere, up to its `count`-th apply. What an
/// apply is given does not depend on the quantum state, only on the outcomes measured before it.
fn visit(
    module: &ValidModule,
    count: usize,
    visit: &mut dyn FnMut(BlockApplyInput<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let mut applies = Applies { visit, left: count, error: None };
    let mut device = LowerControls::new(CountingDevice::default());
    Executor::run_on_with_apply(module, entry(module)?, &[], None, &mut device, &mut applies)
        .map_err(|error| error.to_string())?;
    match applies {
        Applies { error: Some(error), .. } => Err(error),
        Applies { left: 0, .. } => Ok(()),
        Applies { left, .. } => Err(format!("the program has only {} applies to a block", count - left)),
    }
}

fn bits(snapshot: &Snapshot, config: &[u64], fields: &[Range<Wire>]) -> Result<Bits, String> {
    let column = |wire: Wire| {
        let (bound, first) = snapshot.quantum.wires.iter().find(|(wires, _)| wires.contains(&wire))?;
        Some(first + (wire - bound.start))
    };
    fields
        .iter()
        .flat_map(Clone::clone)
        .map(|wire| column(wire).ok_or("a wire of the apply is not allocated"))
        .map(|bit| bit.map(|bit| config[(bit / 64) as usize] >> (bit % 64) & 1 != 0).map_err(str::to_owned))
        .collect()
}

/// Runs a program and gives `visit` each apply's step: its number, the state before it and the state after.
fn applies(module: &ValidModule, count: usize) -> Result<Vec<(Snapshot, Snapshot, ApplyReport)>, String> {
    let start = || {
        let mut executor = Executor::new(module, entry(module)?, &[], Options::default()).map_err(|e| e.to_string())?;
        executor.keep_apply_reports();
        Ok::<_, String>(executor)
    };
    // The first run finds the steps, the second stops before each.
    let (mut executor, mut steps, mut step) = (start()?, Vec::new(), 0u64);
    while steps.len() < count {
        let ended = executor.step();
        if executor.apply_reports().len() > steps.len() {
            steps.push(step);
        }
        if ended.is_some() {
            break;
        }
        step += 1;
    }
    let (mut executor, mut step, mut states) = (start()?, 0, Vec::new());
    for (index, &at) in steps.iter().enumerate() {
        while step < at {
            executor.step();
            step += 1;
        }
        let before = executor.snapshot();
        executor.step();
        step += 1;
        states.push((before, executor.snapshot(), executor.apply_reports()[index]));
    }
    Ok(states)
}

/// Evaluates the first `count` applies directly on every input the program gives them.
pub fn direct(module: &ValidModule, count: usize) -> Result<Vec<Direct>, String> {
    let states = applies(module, count)?;
    if states.is_empty() {
        return Err("the program has no apply".to_owned());
    }
    let mut interfaces = Vec::new();
    visit(module, states.len(), &mut |input| {
        interfaces.push(Interface::of(&input));
        Ok(())
    })?;
    let values = |snapshot: &Snapshot, interface: &Interface| {
        let mut values = BTreeMap::new();
        for (config, _) in &snapshot.quantum.amplitudes {
            let input = bits(snapshot, config, &interface.inputs)?;
            let output = bits(snapshot, config, &interface.outputs)?;
            if values.insert(input, output.clone()).is_some_and(|old| old != output) {
                return Err("the outputs before an apply must depend on its inputs only".to_owned());
            }
        }
        Ok(values)
    };
    let one = |((before, after, report), interface): (&(Snapshot, Snapshot, ApplyReport), &Interface)| {
        if report.at_budget != 0 {
            return Err("some input did not finish".to_owned());
        }
        let (before, mut outputs) = (values(before, interface)?, values(after, interface)?);
        for (input, output) in &mut outputs {
            let old = before.get(input).ok_or("an apply changed its input")?;
            output.iter_mut().zip(old).for_each(|(new, old)| *new ^= old);
        }
        Ok(Direct { budget: report.largest.ok_or("no input finished")?, outputs })
    };
    states.iter().zip(&interfaces).map(one).collect()
}

/// The program with the measured budget in place of an unbounded one. Building it again with that budget
/// would change nothing else.
fn with_budget(module: &ValidModule, budget: u64) -> Result<ValidModule, String> {
    let mut module = module.clone().into_module();
    let word = |value: u64| Operand::Const(Const::new(Width::WORD, u128::from(value)).expect("a word"));
    for inst in module.functions.iter_mut().flat_map(|f| &mut f.blocks).flat_map(|block| &mut block.insts) {
        if let Inst::ApplyBlock(apply) = inst {
            if apply.budget != word(u64::MAX) {
                return Err("an apply without the constant budget BQ_UNBOUNDED".to_owned());
            }
            apply.budget = word(budget);
        }
    }
    validate(module).map_err(|error| error.to_string())
}

/// Compiles the applies `direct` holds, each with the budget of the longest input of all, and gives them to
/// `visit` in order.
pub fn emit(
    module: &ValidModule,
    direct: &[Direct],
    options: impl Into<ApplyOptions>,
    keep: &mut dyn FnMut(Emitted, Given) -> Result<(), String>,
) -> Result<(), String> {
    let options = options.into();
    let module = with_budget(module, direct.iter().map(|direct| direct.budget).max().unwrap_or(0))?;
    visit(&module, direct.len(), &mut |input| {
        let (interface, given) = (Interface::of(&input), Given::of(&input));
        let started = Instant::now();
        let compiled = compile_block_apply_with(input, options).map_err(|error| error.to_string())?;
        keep(Emitted { compiled, interface, started, finished: Instant::now() }, given)
    })
}
