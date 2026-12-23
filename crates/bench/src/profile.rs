//! Where the gates of a circuit come from, and where its inputs are in each round of the step machine.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use bennett_emit::{ApplyMode, Profile, Source, Visit, take_profiles};
use bennett_exec::{BlockOp, GateOp};
use bennett_ir::ValidModule;

use crate::capture::{self, Direct, Emitted};

/// Toffolis, CNOTs and X gates.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Gates([usize; 3]);

impl Gates {
    fn add(&mut self, gate: &GateOp, times: usize) {
        self.0[2 - gate.controls.len()] += times;
    }
}

/// Prints the profile of the first apply of a program.
pub fn profile(file: &Path, lines: usize, steps: Option<&Path>) -> Result<(), String> {
    let module = capture::load(file)?;
    let direct = capture::direct(&module, 1)?;
    capture::emit(&module, &direct, ApplyMode::Automatic, &mut |emitted, _| {
        let gates: Vec<&GateOp> = emitted.compiled.block.ops().iter().filter_map(gate).collect();
        let fits = |profile: &Profile| profile.forward + profile.gates.len() == gates.len();
        let kept = take_profiles().into_iter().rfind(fits).ok_or("no profile fits the circuit")?;
        println!("{}: {}", file.display(), emitted.compiled.construction);
        sources(&kept, &gates, lines);
        if !kept.visits.is_empty() {
            points(&kept, &module, &gates, lines);
            let sets = who(&emitted, &direct[0], &kept, &gates);
            visits(&kept, &sets, direct[0].outputs.len());
            if let Some(path) = steps {
                std::fs::write(path, table(&kept, &module, &gates, &sets)).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    })
}

pub fn gate(op: &BlockOp) -> Option<&GateOp> {
    if let BlockOp::Gate(gate) = op { Some(gate) } else { None }
}

fn percent(part: usize, whole: usize) -> f64 {
    100.0 * part as f64 / whole.max(1) as f64
}

/// Whether a gate chooses between the values of inputs that met. The rest is the step's own work.
fn chooses(source: &Source) -> bool {
    source.line.file().ends_with("merges.rs")
}

fn sources(profile: &Profile, gates: &[&GateOp], lines: usize) {
    let mut by_work: BTreeMap<_, [Gates; 2]> = BTreeMap::new();
    let mut by_line: BTreeMap<_, Gates> = BTreeMap::new();
    for (index, (source, gate)) in profile.gates.iter().zip(gates).enumerate() {
        let times = if index < profile.forward { 2 } else { 1 };
        by_work.entry(source.work).or_default()[usize::from(chooses(source))].add(gate, times);
        let line = (source.work, source.line.file(), source.line.line());
        by_line.entry(line).or_default().add(gate, times);
    }
    let sums = |[own, chosen]: &[Gates; 2]| (own.0[0], chosen.0[0], own.0[0] + chosen.0[0]);
    let total: usize = by_work.values().map(|gates| sums(gates).2).sum();
    let chosen: usize = by_work.values().map(|gates| sums(gates).1).sum();
    println!("\n{total} Toffolis, compute and undo together. {chosen} choose between the values of inputs that met:");
    println!("an instruction that reads such a value pays for the choice.");
    println!("{:>10} {:>6} {:>10} {:>10}  instruction", "Toffolis", "", "own", "choices");
    let mut rows: Vec<_> = by_work.iter().map(|(work, gates)| (sums(gates), work)).collect();
    rows.sort_by_key(|((_, _, toffolis), _)| std::cmp::Reverse(*toffolis));
    for ((own, choices, toffolis), work) in rows {
        println!("{toffolis:>10} {:>5.1}% {own:>10} {choices:>10}  {work}", percent(toffolis, total));
    }
    println!("\nBy the line of the compiler that asked for the gate");
    let mut rows: Vec<_> = by_line.into_iter().collect();
    rows.sort_by_key(|(_, gates)| std::cmp::Reverse(*gates));
    for ((work, file, line), Gates([toffolis, ..])) in rows.into_iter().take(lines) {
        let file = file.rsplit("apply/").next().unwrap_or(file);
        println!("{toffolis:>10} {:>5.1}%  {work:<14} {file}:{line}", percent(toffolis, total));
    }
}

/// The Toffolis of each visit, compute and undo together: its own, and those that choose values.
fn costs(profile: &Profile, gates: &[&GateOp]) -> Vec<[usize; 2]> {
    let ends = profile.visits.iter().skip(1).map(|visit| visit.gates).chain([profile.forward]);
    let cost = |(visit, end): (&Visit, usize)| {
        let mut cost = [0; 2];
        for (source, gate) in profile.gates[visit.gates..end].iter().zip(&gates[visit.gates..end]) {
            if gate.controls.len() == 2 {
                cost[usize::from(chooses(source))] += 2;
            }
        }
        cost
    };
    profile.visits.iter().zip(ends).map(cost).collect()
}

fn place(module: &ValidModule, visit: &Visit) -> String {
    let function = module.function(visit.function);
    let block = function.block(visit.block);
    let what = block.insts.get(visit.index).map_or("end of block".to_owned(), |inst| format!("{inst:?}"));
    let what: String = what.chars().take(100).collect();
    format!("@{} %{} {}: {what}", function.name, block.name, visit.index)
}

/// The program points that cost most, over all rounds and copies.
fn points(profile: &Profile, module: &ValidModule, gates: &[&GateOp], lines: usize) {
    let mut by_point: BTreeMap<_, ([usize; 2], usize, &Visit)> = BTreeMap::new();
    for (visit, [own, choices]) in profile.visits.iter().zip(costs(profile, gates)) {
        let entry = by_point.entry((visit.function, visit.block, visit.index)).or_insert(([0; 2], 0, visit));
        entry.0[0] += own;
        entry.0[1] += choices;
        entry.1 += 1;
    }
    println!("\nThe program points that cost most, without the steps that all inputs share before the machine starts");
    println!("{:>10} {:>10} {:>10} {:>7}  point", "Toffolis", "own", "choices", "visits");
    let mut rows: Vec<_> = by_point.into_values().collect();
    rows.sort_by_key(|([own, choices], ..)| std::cmp::Reverse(own + choices));
    for ([own, choices], visits, visit) in rows.into_iter().take(lines) {
        println!("{:>10} {own:>10} {choices:>10} {visits:>7}  {}", own + choices, place(module, visit));
    }
}

/// The inputs that make each visit, one bit each: the forward gates replayed on every input.
pub fn who(emitted: &Emitted, direct: &Direct, profile: &Profile, gates: &[&GateOp]) -> Vec<Vec<u64>> {
    let interface = &emitted.interface;
    let scratch = emitted.scratch();
    let inputs = direct.outputs.len();
    let packs = inputs.div_ceil(64);
    let mut wires = vec![0u64; (interface.len() + scratch.end - scratch.start) as usize * packs];
    let number = interface.numbering(scratch);
    for (case, input) in direct.outputs.keys().enumerate() {
        for (wire, &bit) in interface.inputs.iter().flat_map(Clone::clone).zip(input) {
            wires[number(wire) * packs + case / 64] |= u64::from(bit) << (case % 64);
        }
    }
    let all = |pack: usize| u64::MAX >> (64 - (inputs - 64 * pack).min(64));
    let mut sets: Vec<Vec<u64>> = Vec::new();
    let mut run = 0;
    for visit in &profile.visits {
        for gate in &gates[run..visit.gates] {
            for pack in 0..packs {
                let active = gate.controls.iter().fold(u64::MAX, |on, &wire| on & wires[number(wire) * packs + pack]);
                wires[number(gate.target) * packs + pack] ^= active;
            }
        }
        run = visit.gates;
        let word = |pack: usize| match visit.enabled {
            Ok((wire, inverted)) => wires[number(wire) * packs + pack] ^ if inverted { u64::MAX } else { 0 },
            Err(on) => u64::MAX * u64::from(on),
        };
        sets.push((0..packs).map(|pack| word(pack) & all(pack)).collect());
    }
    sets
}

fn size(set: &[u64]) -> usize {
    set.iter().map(|word| word.count_ones() as usize).sum()
}

fn visits(profile: &Profile, sets: &[Vec<u64>], inputs: usize) {
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    let mut most: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for (visit, set) in profile.visits.iter().zip(sets) {
        *sizes.entry(size(set)).or_default() += 1;
        let counts = most.entry((visit.copy, visit.block, visit.index)).or_insert_with(|| vec![0; inputs]);
        (0..inputs).for_each(|input| counts[input] += (set[input / 64] >> (input % 64) & 1) as usize);
    }
    let floor: usize = most.values().map(|counts| counts.iter().copied().max().unwrap_or(0)).sum();
    let rounds = profile.visits.last().map_or(0, |visit| visit.round + 1);
    println!("\n{} active points in {rounds} rounds, at {} different points", profile.visits.len(), most.len());
    println!("{floor} is the sum over points of the most visits by one input");
    println!("Active points by the number of inputs there:");
    for (inputs, points) in sizes {
        println!("{points:>10} {:>5.1}%  {inputs}", percent(points, profile.visits.len()));
    }
}

/// One row for each visit.
fn table(profile: &Profile, module: &ValidModule, gates: &[&GateOp], sets: &[Vec<u64>]) -> String {
    let mut text = "round\tinputs\town\tchoices\tcopy\tpoint\n".to_owned();
    for ((visit, [own, choices]), set) in profile.visits.iter().zip(costs(profile, gates)).zip(sets) {
        let place = place(module, visit);
        writeln!(text, "{}\t{}\t{own}\t{choices}\t{}\t{place}", visit.round, size(set), visit.copy).expect("text");
    }
    text
}
