//! Rows of counts, as tab-separated text.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use bennett_exec::BlockOp;

use crate::capture::Emitted;

/// The columns.
pub const HEADER: &str =
    "program\ttoffolis\tscratch\tpeak\tdepth\tcnot\tx\tticks\tbudget\tseconds\tconstruction\tchecked";

/// The counts in the order in which circuits are compared: the first that differs decides.
const COSTS: [&str; 6] = ["toffolis", "scratch", "peak", "depth", "cnot", "x"];

/// The counts of one circuit.
pub struct Row {
    /// The program.
    pub name: String,
    costs: [u64; 6],
    ticks: u64,
    budget: u64,
    seconds: f64,
    construction: String,
    checked: String,
}

impl Row {
    /// Counts the gates of a circuit.
    pub fn new(name: String, budget: u64, emitted: &Emitted, ticks: u64, seconds: f64, checked: String) -> Self {
        let interface = emitted.interface.len();
        let number = emitted.interface.numbering(emitted.scratch());
        let (mut gates, mut scratch, mut depth) = ([0u64; 3], 0, 0);
        let mut layers = vec![0u64; interface as usize];
        for op in emitted.compiled.block.ops() {
            if let BlockOp::Gate(gate) = op {
                gates[gate.controls.len()] += 1;
                let wires = || gate.controls.iter().chain([&gate.target]).map(|&wire| number(wire));
                let layer = 1 + wires().map(|wire| layers[wire]).max().unwrap_or(0);
                wires().for_each(|wire| layers[wire] = layer);
                depth = depth.max(layer);
            } else if let BlockOp::Allocate(wires) = op {
                scratch += wires.end - wires.start;
                layers.resize((interface + scratch) as usize, 0);
            }
        }
        let [x, cnot, toffolis] = gates;
        Self {
            name,
            costs: [toffolis, scratch, scratch + interface, depth, cnot, x],
            ticks,
            budget,
            seconds,
            construction: emitted.compiled.construction.to_string(),
            checked,
        }
    }

    fn parse(line: &str) -> Option<Self> {
        let cells: Vec<&str> = line.split('\t').collect();
        let [name, costs @ .., ticks, budget, seconds, construction, checked] = cells.as_slice() else { return None };
        let costs: Vec<u64> = costs.iter().map(|cost| cost.parse()).collect::<Result<_, _>>().ok()?;
        Some(Self {
            name: (*name).to_owned(),
            costs: costs.try_into().ok()?,
            ticks: ticks.parse().ok()?,
            budget: budget.parse().ok()?,
            seconds: seconds.parse().ok()?,
            construction: (*construction).to_owned(),
            checked: (*checked).to_owned(),
        })
    }
}

impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\t", self.name)?;
        self.costs.iter().try_for_each(|cost| write!(f, "{cost}\t"))?;
        let Self { ticks, budget, seconds, construction, checked, .. } = self;
        write!(f, "{ticks}\t{budget}\t{seconds:.2}\t{construction}\t{checked}")
    }
}

fn read(path: &Path) -> Result<BTreeMap<String, Row>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .filter(|line| !line.is_empty() && *line != HEADER)
        .map(|line| Row::parse(line).map(|row| (row.name.clone(), row)).ok_or_else(|| format!("not a row: {line}")))
        .collect()
}

/// Prints how each row changed. The result is whether no row got worse in Toffolis, scratch or peak qubits,
/// and none is missing.
pub fn compare(old: &Path, new: &Path) -> Result<bool, String> {
    let (old, new) = (read(old)?, read(new)?);
    let mut worse = Vec::new();
    println!("{:<14} {:>12} {:>12} {:>8}  {:>10} {:>10} {:>8}", "program", "toffolis", "new", "", "scratch", "new", "");
    for (name, before) in &old {
        let Some(after) = new.get(name) else {
            worse.push(format!("{name}: missing"));
            continue;
        };
        let change = |index: usize| {
            let (old, new) = (before.costs[index], after.costs[index]);
            if old == new { "same".to_owned() } else { format!("{:+.1}%", 100.0 * (new as f64 / old as f64 - 1.0)) }
        };
        let [old_toffolis, old_scratch, ..] = before.costs;
        let [new_toffolis, new_scratch, ..] = after.costs;
        println!(
            "{name:<14} {old_toffolis:>12} {new_toffolis:>12} {:>8}  {old_scratch:>10} {new_scratch:>10} {:>8}",
            change(0),
            change(1)
        );
        if before.budget != after.budget {
            println!("{:<14} longest input {} steps, now {}", "", before.budget, after.budget);
        }
        for (index, cost) in COSTS.iter().enumerate() {
            let (old, new) = (before.costs[index], after.costs[index]);
            if new > old {
                let line = format!("{name}: {cost} {old} -> {new} ({})", change(index));
                if index < 3 { worse.push(line) } else { println!("{:<14} more {line}", "") }
            }
        }
    }
    for name in new.keys().filter(|name| !old.contains_key(*name)) {
        println!("{name:<14} new");
    }
    for line in &worse {
        println!("WORSE {line}");
    }
    if worse.is_empty() {
        println!("No row is worse in Toffolis, scratch or peak qubits.");
    }
    Ok(worse.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(name: &str, lines: &[&str]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("bennett-bench-{}-{name}.tsv", std::process::id()));
        std::fs::write(&path, format!("{HEADER}\n{}\n", lines.join("\n"))).expect("a table");
        path
    }

    #[test]
    fn only_toffolis_scratch_peak_and_missing_rows_are_worse() {
        let row = "sort\t10\t20\t30\t40\t50\t60\t7\t8\t0.10\tstep machine (7 ticks)\t4 inputs";
        assert_eq!(Row::parse(row).expect("a row").to_string(), row);
        let old = rows("old", &[row]);
        for (new, good) in [
            (row.to_owned(), true),
            (row.replace("\t40\t50\t60", "\t41\t51\t61"), true),
            (row.replace("\t10\t20", "\t9\t20"), true),
            (row.replace("\t10\t20", "\t11\t20"), false),
            (row.replace("\t20\t30", "\t21\t30"), false),
            (row.replace("\t30\t40", "\t31\t40"), false),
            (row.replace("sort", "other"), false),
        ] {
            let table = rows("new", &[&new]);
            assert_eq!(compare(&old, &table), Ok(good), "{new}");
            std::fs::remove_file(table).expect("the table is there");
        }
        std::fs::remove_file(old).expect("the table is there");
    }
}
