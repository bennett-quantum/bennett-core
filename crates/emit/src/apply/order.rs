//! Which of the points where inputs wait is emitted next.

use std::collections::BTreeMap;

use bennett_ir::{FuncId, Function};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::DfsPostOrder;

use super::calls::Program;
use super::symbolic::Point;

/// When the inputs at a point take their step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Schedule {
    /// All inputs step together, so inputs that took a different number of steps never meet.
    Clock,
    /// Only the inputs at the first point in the order of the loop nest step. The others wait, so inputs
    /// that parted meet again where their routes join.
    Joins,
}

/// The function, the position of its block and the instruction.
type Site = (FuncId, usize, usize);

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
    /// For each function, the position of each block.
    positions: BTreeMap<FuncId, Vec<usize>>,
}

impl Order {
    pub(super) fn new(schedule: Schedule) -> Self {
        Self { schedule, positions: BTreeMap::new() }
    }

    pub(super) fn place(&mut self, program: &Program<'_>, point: Point, steps: u64) -> Place {
        match self.schedule {
            Schedule::Clock => {
                Place { steps, path: vec![(FuncId(0), point.block.index(), point.index)], copy: point.copy }
            }
            Schedule::Joins => {
                let mut path = Vec::new();
                let mut next = Some(point);
                while let Some(point) = next {
                    let callee = program.copy(point.copy).frame.callee;
                    let positions = self.positions.entry(callee).or_insert_with(|| positions(program.function(point)));
                    path.push((callee, positions[point.block.index()], point.index));
                    next = program.call_site(point.copy);
                }
                path.reverse();
                Place { steps: 0, path, copy: point.copy }
            }
        }
    }
}

enum Part {
    Block(NodeIndex),
    /// Blocks still to be ordered, without the heads of the loops around them.
    Blocks(Vec<NodeIndex>),
}

/// The position of each block in a weak topological order (Bourdoncle, "Efficient chaotic iteration strategies with
/// widenings", 1993): an edge leads forward or back to the head of a loop around it, and a loop's blocks are
/// consecutive, so what follows a loop comes after all of it.
fn positions(function: &Function) -> Vec<usize> {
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
    let mut pending = vec![Part::Blocks(blocks)];
    while let Some(part) = pending.pop() {
        let members = match part {
            Part::Block(block) => {
                positions[block.index()] = next;
                next += 1;
                continue;
            }
            Part::Blocks(members) => members,
        };
        let inner = graph.filter_map(|block, ()| members.contains(&block).then_some(block), |_, ()| Some(()));
        // The last component in topological order comes first.
        for component in kosaraju_scc(&inner) {
            let mut component: Vec<_> = component.into_iter().map(|index| inner[index]).collect();
            let head = (0..component.len()).max_by_key(|&index| finished[component[index].index()]);
            let head = component.swap_remove(head.expect("a component has a block"));
            if !component.is_empty() {
                pending.push(Part::Blocks(component));
            }
            pending.push(Part::Block(head));
        }
    }
    positions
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
        let mut placed: Vec<_> = positions(function).into_iter().zip(names).collect();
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
