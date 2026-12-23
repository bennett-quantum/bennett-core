//! Which of the points where inputs wait is emitted next.

use std::collections::{BTreeMap, BTreeSet};

use bennett_ir::{BlockId, FuncId, Function, Inst, Operand, Slot, Target, Terminator};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::DfsPostOrder;

use super::bits::{Word, definite};
use super::calls::Program;
use super::frames::Frames;
use super::merges::Merges;
use super::symbolic::Point;

/// When the inputs at a point take their step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Schedule {
    /// All inputs step together, so inputs that took a different number of steps never meet.
    Clock,
    /// Only the inputs at the first point in the order of the loop nest step. The others wait, so inputs
    /// that parted meet again where their routes join.
    Joins,
    /// As `Joins`, but inputs that enter a loop, or start a pass, with different values of the parameters on which
    /// `Reads` depend stay apart, and those with the least values step first. An interpreter then runs each
    /// instruction of its program for the inputs that are at that instruction.
    Apart(Reads),
}

/// What in a loop should not depend on qubits because of the loop's parameters. Each includes the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Reads {
    /// The selectors of switches.
    Selectors,
    /// And the addresses of loads and stores.
    Addresses,
    /// And the conditions of branches.
    Conditions,
}

/// The function, the position of a block and an instruction there. For a loop around the point, the position of its
/// head and the values of the parameters that keep inputs apart, `None` for one that is not constant.
type Site = (FuncId, usize, usize, Vec<Option<u128>>);

/// The place of a point in the order of its schedule. The least is emitted next.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    /// The steps taken, on the clock.
    steps: u64,
    /// The call sites that led to the point, outermost first, and the point: a call comes before what follows it.
    path: Vec<Site>,
    copy: usize,
}

pub(super) struct Order {
    schedule: Schedule,
    layouts: BTreeMap<FuncId, Layout>,
}

/// The blocks of a function in the order of its loop nest.
struct Layout {
    positions: Vec<usize>,
    /// For each block, the heads of the loops around it, outermost first. A head is in its own loop.
    loops: Vec<Vec<usize>>,
    /// For each head of a loop, the parameters whose values keep inputs apart.
    apart: BTreeMap<usize, Vec<Slot>>,
}

impl Order {
    pub(super) fn new(schedule: Schedule) -> Self {
        Self { schedule, layouts: BTreeMap::new() }
    }

    /// The place of inputs that wait at `point` with `frames` after at least `steps` steps.
    pub(super) fn place(
        &mut self,
        (program, merges): (&Program<'_>, &Merges),
        point: Point,
        frames: &Frames,
        steps: u64,
    ) -> Place {
        match self.schedule {
            Schedule::Clock => {
                Place { steps, path: vec![(FuncId(0), point.block.index(), point.index, Vec::new())], copy: point.copy }
            }
            Schedule::Joins | Schedule::Apart(_) => {
                let mut path = Vec::new();
                let mut next = Some((point, frames));
                while let Some((point, frames)) = next {
                    let callee = program.copy(point.copy).frame.callee;
                    let layout = self.layout(program, point);
                    let block = point.block.index();
                    path.push((callee, layout.positions[block], point.index, Vec::new()));
                    path.extend(layout.loops[block].iter().rev().filter_map(|head| {
                        let values = layout.apart.get(head)?.iter().map(|&slot| merges.constant(frames.slot(slot)));
                        Some((callee, layout.positions[*head], 0, values.collect()))
                    }));
                    next = program.call_site(point.copy).zip(frames.caller());
                }
                path.reverse();
                Place { steps: 0, path, copy: point.copy }
            }
        }
    }

    /// The parameters whose values keep inputs apart in the loops around `point`, in its own frame.
    pub(super) fn around(&mut self, program: &Program<'_>, point: Point) -> Vec<Slot> {
        let layout = self.layout(program, point);
        layout.loops[point.block.index()].iter().filter_map(|head| layout.apart.get(head)).flatten().copied().collect()
    }

    /// The parameters of `block` whose values keep inputs apart, if a jump there from `point` starts the next pass of
    /// a loop.
    pub(super) fn apart(&mut self, program: &Program<'_>, point: Point, block: BlockId) -> &[Slot] {
        let layout = self.layout(program, point);
        if !layout.loops[point.block.index()].contains(&block.index()) {
            return &[];
        }
        layout.apart.get(&block.index()).map_or(&[], Vec::as_slice)
    }

    fn layout(&mut self, program: &Program<'_>, point: Point) -> &Layout {
        let schedule = self.schedule;
        let callee = program.copy(point.copy).frame.callee;
        self.layouts.entry(callee).or_insert_with(|| Layout::new(program.function(point), schedule))
    }
}

/// The passes of loops in the definite prefix.
#[derive(Default)]
pub(super) struct Passes {
    loops: BTreeMap<FuncId, Vec<Vec<usize>>>,
    /// The parameters of loops that depend on qubits now and were constant in an earlier pass of the same loop.
    pub(super) varied: BTreeSet<Slot>,
}

impl Passes {
    pub(super) fn jump(&mut self, program: &Program<'_>, slots: &mut [Word], point: Point, target: &Target) -> Point {
        let function = program.function(point);
        let params: Vec<_> =
            function.block(target.block).params.iter().map(|param| program.slot(point, param.slot)).collect();
        let is_constant = |slots: &[Word], slot: Slot| definite(&slots[slot.index()]).is_some();
        let before: Vec<_> = params.iter().map(|&slot| is_constant(slots, slot)).collect();
        let next = program.jump(slots, point, target);
        for (slot, was_constant) in params.into_iter().zip(before) {
            if is_constant(slots, slot) {
                self.varied.remove(&slot);
                continue;
            }
            let callee = program.copy(point.copy).frame.callee;
            let loops = self.loops.entry(callee).or_insert_with(|| positions(function).1);
            if !loops[point.block.index()].contains(&target.block.index()) {
                self.varied.remove(&slot);
            } else if was_constant {
                self.varied.insert(slot);
            }
        }
        next
    }
}

enum Part {
    /// A block and the heads of the loops around it.
    Block(NodeIndex, Vec<usize>),
    /// Blocks still to be ordered, without the heads of the loops around them.
    Blocks(Vec<NodeIndex>, Vec<usize>),
}

impl Layout {
    fn new(function: &Function, schedule: Schedule) -> Self {
        let (positions, loops) = positions(function);
        let mut apart = BTreeMap::new();
        if let Schedule::Apart(reads) = schedule {
            let heads: BTreeSet<_> = loops.iter().flatten().copied().collect();
            apart.extend(heads.into_iter().map(|head| (head, parameters(function, &loops, head, reads))));
            apart.retain(|_, slots| !slots.is_empty());
        }
        Self { positions, loops, apart }
    }
}

/// The parameters of the loop's `head` on which `reads` in the loop depend within one pass.
fn parameters(function: &Function, loops: &[Vec<usize>], head: usize, reads: Reads) -> Vec<Slot> {
    let mut sources = BTreeMap::<Slot, Vec<Slot>>::new();
    let mut pending = Vec::new();
    let slot = |operand: &Operand| match operand {
        Operand::Slot(slot) => Some(*slot),
        Operand::Const(_) => None,
    };
    for (block, _) in function.blocks.iter().zip(loops).filter(|(_, loops)| loops.contains(&head)) {
        for inst in &block.insts {
            if let Some(result) = inst.result() {
                inst.visit_uses(|used| sources.entry(result).or_default().push(used));
            }
            if let Inst::Load { address, .. } | Inst::Store { address, .. } = inst
                && reads >= Reads::Addresses
            {
                pending.extend(slot(address));
            }
        }
        match &block.term {
            Terminator::Switch { value, .. } => pending.extend(slot(value)),
            Terminator::Branch { cond, .. } if reads >= Reads::Conditions => pending.extend(slot(cond)),
            Terminator::Branch { .. }
            | Terminator::Jump(_)
            | Terminator::Return(_)
            | Terminator::Fault(_)
            | Terminator::Exit(_)
            | Terminator::Longjmp { .. } => {}
        }
        block.term.visit_targets(|target| {
            // The next pass has parameters of its own.
            if target.block.index() != head {
                for (param, value) in function.blocks[target.block.index()].params.iter().zip(&target.args) {
                    sources.entry(param.slot).or_default().extend(slot(value));
                }
            }
        });
    }
    let mut needed = BTreeSet::new();
    while let Some(slot) = pending.pop() {
        if needed.insert(slot) {
            pending.extend(sources.get(&slot).into_iter().flatten());
        }
    }
    function.blocks[head].params.iter().map(|param| param.slot).filter(|slot| needed.contains(slot)).collect()
}

/// The position of each block in a weak topological order (Bourdoncle, "Efficient chaotic iteration strategies with
/// widenings", 1993): an edge leads forward or back to the head of a loop around it, and a loop's blocks are
/// consecutive, so what follows a loop comes after all of it. With it, the heads of the loops around each block.
fn positions(function: &Function) -> (Vec<usize>, Vec<Vec<usize>>) {
    let mut graph = DiGraph::<(), ()>::new();
    let blocks: Vec<_> = function.blocks.iter().map(|_| graph.add_node(())).collect();
    for (&from, block) in blocks.iter().zip(&function.blocks) {
        block.term.visit_targets(|target| {
            graph.update_edge(from, blocks[target.block.index()], ());
        });
    }
    // The block by which a loop is entered finishes last in a depth-first search.
    let mut finished = vec![0; blocks.len()];
    let mut search = DfsPostOrder::new(&graph, blocks[0]);
    let mut count = 0;
    while let Some(block) = search.next(&graph) {
        count += 1;
        finished[block.index()] = count;
    }
    let mut positions = vec![0; blocks.len()];
    let mut next = 0;
    let mut around = vec![Vec::new(); positions.len()];
    let mut pending = vec![Part::Blocks(blocks, Vec::new())];
    while let Some(part) = pending.pop() {
        let (members, loops) = match part {
            Part::Block(block, loops) => {
                around[block.index()] = loops;
                positions[block.index()] = next;
                next += 1;
                continue;
            }
            Part::Blocks(members, loops) => (members, loops),
        };
        let inner = graph.filter_map(|block, ()| members.contains(&block).then_some(block), |_, ()| Some(()));
        // The last component in topological order comes first.
        for component in kosaraju_scc(&inner) {
            let mut component: Vec<_> = component.into_iter().map(|index| inner[index]).collect();
            let head = (0..component.len()).max_by_key(|&index| finished[component[index].index()]);
            let head = component.swap_remove(head.expect("a component has a block"));
            let mut loops = loops.clone();
            if !component.is_empty() || graph.contains_edge(head, head) {
                loops.push(head.index());
            }
            if !component.is_empty() {
                pending.push(Part::Blocks(component, loops.clone()));
            }
            pending.push(Part::Block(head, loops));
        }
    }
    (positions, around)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the blocks in their order.
    fn order(blocks: &str) -> String {
        let source = format!("memory 64\nfunc @f(i1 %x) {{\n{blocks}}}\n");
        let module = bennett_ir::load(&source).unwrap_or_else(|error| panic!("{error}\n{source}"));
        let function = module.function(module.function_named("f").expect("f"));
        let names: Vec<_> = blocks.lines().filter_map(|line| line.strip_suffix(':')).collect();
        let mut placed: Vec<_> = positions(function).0.into_iter().zip(names).collect();
        placed.sort_unstable();
        assert!(placed.iter().map(|&(position, _)| position).eq(0..function.blocks.len()));
        placed.into_iter().map(|(_, name)| name).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_block_comes_after_every_route_to_it() {
        // The join is written first and one route is longer.
        let blocks = "entry:\n    br %x, long, join\njoin:\n    ret\nlong:\n    br longer\nlonger:\n    br join\n";
        assert_eq!(order(blocks), "entry long longer join");
    }

    #[test]
    fn a_loop_is_finished_before_what_follows_it() {
        let blocks = "entry:\n    br outer\nafter:\n    ret\nouter:\n    br %x, inner, after\nlatch:\n    br outer
inner:\n    br %x, body, latch\nbody:\n    br inner\n";
        assert_eq!(order(blocks), "entry outer inner body latch after");
    }

    #[test]
    fn a_loop_with_two_entries_and_a_block_without_one_have_places() {
        let blocks = "entry:\n    br %x, left, right\nleft:\n    br %x, right, done\nright:\n    br left
nowhere:\n    br left\ndone:\n    ret\n";
        let order = order(blocks);
        let place = |name: &str| order.split(' ').position(|other| other == name).expect("a block");
        assert_eq!(place("left").abs_diff(place("right")), 1, "{order}");
        assert!(place("entry") < place("left") && place("nowhere") < place("left"), "{order}");
        assert_eq!(place("done"), 4, "{order}");
    }
}
