//! Choose, before any proof, between planning every copy and making copies where execution reaches them, by
//! comparing the two routes' own counts in cells (a function's slots, instructions and terminators).
//!
//! The planner makes one copy of a function per call path and reads every cell of each copy, cold blocks
//! included. Before any copy is made, the size of that flat copy is a memoised sum over the call graph: `cells(f)`
//! is `f`'s own cells plus `cells` of the target of each of its direct call sites that planning can reach (up to
//! a block's first unconditional instruction fault). A cycle has unboundedly many call paths. Indirect sites are
//! left out of the comparison, because planning's facts narrow their targets; planning charges their copies
//! against the activation route's count as it adds them. The same sum over every site, an indirect one over each
//! function of its type, is every copy the planner could make: the allowance of its proofs of call results. The
//! sums are `u128` and saturate, so they cannot wrap.
//!
//! The activation route makes a copy when a call enters it. A run of a definite input of at most `B` steps
//! enters at most `B` calls. Where the memory's replay prunes every edge no input takes, each copy made is
//! entered by some input, so with `I` inputs at most `I * B` frames are made. Without a replay (past eight input
//! qubits) the points active at the `t`-th step are at most `d^t`, with `d` the most successors a point can have
//! (two for a branch, a switch's cases and default, the module's functions for an indirect call): at most
//! `sum_{t < B} d^t` frames. Each frame has at most the cells of the module's largest function. The applied
//! function's own frame is common to both routes. The planner wins a tie.

use std::collections::BTreeMap;

use bennett_ir::{FuncId, Inst, Terminator, ValidModule};

use super::calls::work;
use super::symbolic::before_instruction_fault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    /// Plan every copy before emission.
    Planned,
    /// Make copies where execution reaches them.
    Activation,
}

/// The two routes' counts for an apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Counts {
    /// Cells of the planner's copies of called functions along direct call paths (saturated for a cycle).
    pub(super) planned: u128,
    /// The most cells of frames the activation route can make in the apply's budget.
    pub(super) activation: u128,
}

impl Counts {
    pub(super) fn route(&self) -> Route {
        if self.planned > self.activation { Route::Activation } else { Route::Planned }
    }
}

/// Both routes' counts for an apply of `root` with `budget` steps and, where the memory's replay prunes the edges
/// no input takes, `inputs` definite inputs.
pub(super) fn counts(module: &ValidModule, root: FuncId, budget: u64, inputs: Option<usize>) -> Counts {
    let own = work(module.function(root)) as u128;
    // A saturated sum stays saturated: those call paths are unbounded.
    let flat = flat_cells(module, root, Sites::Direct);
    let planned = if flat == u128::MAX { flat } else { flat - own };
    Counts { planned, activation: frames(module, budget, inputs).saturating_mul(largest_function(module)) }
}

/// Which call sites a flat copy follows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sites {
    /// Direct calls only.
    Direct,
    /// Direct calls and each function of an indirect call's type: every copy the planner could make.
    All,
}

/// `cells(root)`: the cells of `root` and of one copy of each function per call path below it through `sites`.
pub(super) fn flat_cells(module: &ValidModule, root: FuncId, sites: Sites) -> u128 {
    let targets = |func| callees(module, func, sites);
    enum Visit {
        Open,
        Done(u128),
    }
    let mut visits: BTreeMap<FuncId, Visit> = BTreeMap::new();
    // Each entry: a function and its direct callees not yet summed.
    let mut stack = vec![(root, targets(root), work(module.function(root)) as u128)];
    visits.insert(root, Visit::Open);
    while let Some((_, callees, total)) = stack.last_mut() {
        let Some(callee) = callees.pop() else {
            let (func, _, total) = stack.pop().expect("the function being summed");
            visits.insert(func, Visit::Done(total));
            if let Some((_, _, parent)) = stack.last_mut() {
                *parent = parent.saturating_add(total);
            }
            continue;
        };
        match visits.get(&callee) {
            Some(Visit::Done(cells)) => *total = total.saturating_add(*cells),
            // A function on the current path: a cycle has unboundedly many call paths.
            Some(Visit::Open) => *total = u128::MAX,
            None => {
                visits.insert(callee, Visit::Open);
                stack.push((callee, targets(callee), work(module.function(callee)) as u128));
            }
        }
    }
    match visits.get(&root) {
        Some(Visit::Done(cells)) => *cells,
        Some(Visit::Open) | None => unreachable!("the root is summed last"),
    }
}

/// The most frames the activation route can make in `budget` steps.
fn frames(module: &ValidModule, budget: u64, inputs: Option<usize>) -> u128 {
    let budget = u128::from(budget);
    if let Some(inputs) = inputs {
        return budget.saturating_mul(inputs as u128);
    }
    let degree = degree(module);
    let mut frames = 0u128;
    let mut width = 1u128;
    let mut step = 0u128;
    while step < budget {
        if degree == 1 || width == u128::MAX {
            // Every later step has the same width.
            return frames.saturating_add(width.saturating_mul(budget - step));
        }
        frames = frames.saturating_add(width);
        width = width.saturating_mul(degree);
        step += 1;
    }
    frames
}

/// The most successors a point of `module` can have.
fn degree(module: &ValidModule) -> u128 {
    let mut degree = 1u128;
    for block in module.functions.iter().flat_map(|function| &function.blocks) {
        degree = degree.max(match &block.term {
            Terminator::Branch { .. } => 2,
            Terminator::Switch { cases, .. } => cases.len() as u128 + 1,
            Terminator::Jump(_)
            | Terminator::Return(_)
            | Terminator::Exit(_)
            | Terminator::Fault(_)
            | Terminator::Longjmp { .. } => 1,
        });
        if block.insts.iter().any(|inst| matches!(inst, Inst::CallIndirect { .. })) {
            degree = degree.max(module.functions.len() as u128);
        }
    }
    degree
}

fn largest_function(module: &ValidModule) -> u128 {
    module.functions.iter().map(work).max().unwrap_or(0) as u128
}

/// The targets of the call sites of `func` through `sites` that planning can reach, one per site and target; a
/// primitive, which faults when called, is never copied.
fn callees(module: &ValidModule, func: FuncId, sites: Sites) -> Vec<FuncId> {
    let mut targets = Vec::new();
    // As planning, only up to a block's first unconditional instruction fault.
    for inst in module.function(func).blocks.iter().flat_map(|block| before_instruction_fault(block).0) {
        match inst {
            Inst::Call { callee, .. } => targets.push(*callee),
            Inst::CallIndirect { signature, .. } if sites == Sites::All => targets.extend(
                (0..module.functions.len() as u32)
                    .map(FuncId)
                    .filter(|&candidate| module.function(candidate).has_signature(signature)),
            ),
            Inst::CallIndirect { .. }
            | Inst::Binary { .. }
            | Inst::Compare { .. }
            | Inst::Select { .. }
            | Inst::Cast { .. }
            | Inst::FuncAddr { .. }
            | Inst::Load { .. }
            | Inst::Store { .. }
            | Inst::Alloca { .. }
            | Inst::StackSave { .. }
            | Inst::StackRestore { .. }
            | Inst::Setjmp { .. }
            | Inst::ReturnAddress { .. }
            | Inst::Effect { .. }
            | Inst::Qalloc { .. }
            | Inst::QallocBy { .. }
            | Inst::Qwidth { .. }
            | Inst::Qfree { .. }
            | Inst::Gate { .. }
            | Inst::GateAt { .. }
            | Inst::RotateBy { .. }
            | Inst::GateBy { .. }
            | Inst::MeasureSlice { .. }
            | Inst::ApplyBlock { .. }
            | Inst::Measure { .. }
            | Inst::Apply { .. } => {}
        }
    }
    targets.retain(|&callee| module.function(callee).primitive_entry().is_none());
    targets
}
