//! The `run` command: many programs over several threads, a summary and one line for each circuit.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufWriter, Write as _};
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::Instant;

use bennett_emit::{ApplyMode, Construction};
use bennett_exec::GateBlock;

use crate::check::{Checked, Counts, Status, budgets, check, check_with};
use crate::generate::program;

/// Failing programs printed in full.
const SHOWN: usize = 3;

/// What one program gave.
struct Done {
    number: u64,
    text: String,
    circuits: Result<Vec<Checked>, String>,
}

fn examine(seed: u64, number: u64) -> Done {
    let text = program(seed, number);
    let circuits = bennett_ir::load(&text)
        .map_err(|error| error.to_string())
        .and_then(|module| budgets(&module, number)?.into_iter().map(|budget| check(&module, budget)).collect());
    Done { number, text, circuits }
}

/// What a file says of a circuit after its key: the status, the counts, and the construction or the reason.
fn line(status: &Status) -> String {
    let (word, counts, last) = match status {
        Status::Right(counts, construction) => ("ok", *counts, construction.to_string()),
        Status::Refused(reason) => ("refused", Counts::default(), reason.clone()),
        Status::Wrong(_, _, counts, construction) => ("wrong", *counts, construction.to_string()),
        Status::Panicked(text) => ("panic", Counts::default(), text.lines().next().unwrap_or_default().to_owned()),
    };
    let [x, cnot, toffoli] = counts.gates;
    format!("{word}\t{x}\t{cnot}\t{toffoli}\t{}\t{last}", counts.scratch)
}

/// The `check` command: one line for each circuit of one program, the budget and the mode as its key.
pub fn one(text: &str, number: u64, budget: Option<u64>) -> Result<bool, String> {
    one_with(text, number, budget, |_| None)
}

fn one_with(
    text: &str,
    number: u64,
    budget: Option<u64>,
    replace: impl Fn(&GateBlock) -> Option<GateBlock>,
) -> Result<bool, String> {
    let module = bennett_ir::load(text).map_err(|error| error.to_string())?;
    let chosen = budget.map_or_else(|| budgets(&module, number), |budget| Ok(vec![budget]))?;
    let mut good = true;
    for budget in chosen {
        for row in check_with(&module, budget, &replace)?.rows {
            println!("{budget}.{:?}\t{}", row.mode, line(&row.status));
            if let Status::Wrong(part, text, ..) = &row.status {
                println!("  {part:?} {text}");
            }
            good &= matches!(row.status, Status::Right(..) | Status::Refused(_));
        }
    }
    Ok(good)
}

/// The construction without its numbers, from its own description, so that a new construction needs no change here.
fn family(construction: Construction) -> String {
    let text = construction.to_string();
    text.split(" (").next().unwrap_or(&text).to_owned()
}

/// Check the programs with these numbers. Gives whether every circuit was right.
pub fn run(seed: u64, numbers: Range<u64>, out: Option<&Path>, jobs: Option<usize>) -> Result<bool, String> {
    let started = Instant::now();
    let jobs = jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from).min(4)).max(1);
    let count = numbers.end - numbers.start;
    let next = AtomicU64::new(numbers.start);
    let mut file = match out {
        Some(path) => Some(BufWriter::new(File::create(path).map_err(|error| format!("{}: {error}", path.display()))?)),
        None => None,
    };
    let mut write = |text: &str| match &mut file {
        Some(file) => file.write_all(text.as_bytes()).map_err(|error| format!("writing the circuits: {error}")),
        None => Ok(()),
    };
    write(&format!("# bennett-random seed {seed} programs {numbers:?}\n"))?;
    let mut hasher = DefaultHasher::new();
    let mut summary = Summary::default();
    let (sender, results) = sync_channel(jobs);
    std::thread::scope(|scope| -> Result<(), String> {
        for _ in 0..jobs {
            let (sender, next) = (sender.clone(), &next);
            scope.spawn(move || {
                loop {
                    let number = next.fetch_add(1, Ordering::Relaxed);
                    if number >= numbers.end || sender.send(examine(seed, number)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        // Dropped with this closure, so that after an error no thread waits to send.
        let results = results;
        // The lines go out in the programs' order; a program waits here only for slower ones before it.
        let mut waiting = BTreeMap::new();
        for number in numbers.clone() {
            let one = loop {
                if let Some(one) = waiting.remove(&number) {
                    break one;
                }
                let one = results.recv().map_err(|_| "a thread ended early".to_owned())?;
                waiting.insert(one.number, one);
            };
            one.text.hash(&mut hasher);
            write(&summary.add(seed, &one))?;
        }
        Ok(())
    })?;
    // Two files are comparable only if they describe the same programs.
    write(&format!("# end {:016x}\n", hasher.finish()))?;
    if let Some(file) = &mut file {
        file.flush().map_err(|error| format!("writing the circuits: {error}"))?;
    }
    summary.print(seed, count, started);
    Ok(summary.bad == 0)
}

#[derive(Default)]
struct Summary {
    circuits: usize,
    refused: BTreeMap<String, usize>,
    /// For each mode, the circuits of each construction.
    families: [BTreeMap<String, usize>; 2],
    /// Step machines of automatic mode, and those whose budget ended some inputs and not others.
    machines: [usize; 2],
    ends: [usize; 3],
    /// Programs with a wrong circuit or a panic, and the first few of them in full.
    bad: usize,
    shown: Vec<String>,
}

impl Summary {
    fn add(&mut self, seed: u64, one: &Done) -> String {
        let mut lines = String::new();
        let circuits = match &one.circuits {
            Ok(circuits) => circuits,
            Err(error) => {
                self.fail(format!("BAD PROGRAM --seed {seed} --number {}: {error}\n{}", one.number, one.text));
                return lines;
            }
        };
        let mut bad = Vec::new();
        for checked in circuits {
            for (total, ends) in self.ends.iter_mut().zip(checked.ends) {
                *total += ends;
            }
            for row in &checked.rows {
                self.circuits += 1;
                let key = format!("{seed}.{}.{}.{:?}", one.number, row.budget, row.mode);
                match &row.status {
                    Status::Right(_, construction) => {
                        let name = family(*construction);
                        let automatic = row.mode == ApplyMode::Automatic;
                        if automatic && name == "step machine" {
                            self.machines[0] += 1;
                            self.machines[1] +=
                                usize::from(checked.ends[1] > 0 && checked.ends[0] + checked.ends[2] > 0);
                        }
                        *self.families[usize::from(!automatic)].entry(name).or_default() += 1;
                    }
                    Status::Refused(reason) => *self.refused.entry(reason.clone()).or_default() += 1,
                    Status::Wrong(part, text, _, construction) => {
                        bad.push(format!("WRONG {key}: {part:?} {text}; {construction}"));
                    }
                    Status::Panicked(text) => bad.push(format!("PANIC {key}: {text}")),
                }
                let _ = writeln!(&mut lines, "{key}\t{}", line(&row.status));
            }
        }
        if !bad.is_empty() {
            self.fail(format!("{}\n--seed {seed} --number {}\n{}", bad.join("\n"), one.number, one.text));
        }
        lines
    }

    fn fail(&mut self, text: String) {
        self.bad += 1;
        if self.shown.len() < SHOWN {
            self.shown.push(text);
        }
    }

    fn print(&self, seed: u64, count: u64, started: Instant) {
        let percent = |part: usize, whole: usize| 100.0 * part as f64 / whole.max(1) as f64;
        let refused: usize = self.refused.values().sum();
        println!(
            "seed {seed}: {count} programs, {} circuits in {:.1} s; {refused} refused ({:.1}%)",
            self.circuits,
            started.elapsed().as_secs_f64(),
            percent(refused, self.circuits)
        );
        for (mode, families) in ["automatic", "step machine"].into_iter().zip(&self.families) {
            let whole = families.values().sum();
            let shares: Vec<String> = families
                .iter()
                .map(|(name, &number)| format!("{name} {number} ({:.1}%)", percent(number, whole)))
                .collect();
            println!("  mode {mode}: {}", shares.join(", "));
        }
        println!(
            "  budget ends some inputs and not others in {:.1}% of automatic mode's step machines",
            percent(self.machines[1], self.machines[0])
        );
        let inputs = self.ends.iter().sum();
        println!(
            "  inputs: {:.1}% return, {:.1}% end at the budget, {:.1}% take another fault",
            percent(self.ends[0], inputs),
            percent(self.ends[1], inputs),
            percent(self.ends[2], inputs)
        );
        for (reason, number) in &self.refused {
            println!("  refused {number}: {reason}");
        }
        for text in &self.shown {
            println!("\n{text}");
        }
        if self.bad == 0 {
            println!("  no wrong circuit");
        } else {
            println!("\n{} PROGRAMS FAILED", self.bad);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use bennett_emit::Construction;
    use bennett_exec::GateBlock;

    use super::{Done, Summary, one, one_with, run};
    use crate::check::{Checked, Counts, MODES, Part, Row, Status};
    use crate::generate::program;

    #[test]
    fn a_short_run_finds_no_wrong_circuit_and_writes_comparable_files() {
        let path = |name: &str| std::env::temp_dir().join(format!("bennett-random-{}-{name}", std::process::id()));
        let (first, second) = (path("first"), path("second"));
        // The number of threads changes nothing in the file.
        assert_eq!(run(1, 0..8, Some(&first), Some(4)), Ok(true));
        assert_eq!(run(1, 0..8, Some(&second), Some(1)), Ok(true));
        let texts = [&first, &second].map(|path| std::fs::read_to_string(path).expect("written"));
        assert_eq!(crate::compare::compare(&first, &second), Ok(true));
        for path in [first, second] {
            std::fs::remove_file(path).expect("removed");
        }
        assert_eq!(texts[0], texts[1]);
        assert!(texts[0].contains("step machine (") && texts[0].contains("definite control"));
    }

    fn counted(toffolis: u64) -> Counts {
        Counts { gates: [1, 2, toffolis], scratch: 9 }
    }

    /// One program with these circuits at budget 5, the first of each pair in automatic mode.
    fn done(number: u64, ends: [usize; 3], rows: &[[Status; 2]]) -> Done {
        let circuits = rows
            .iter()
            .map(|pair| {
                let rows = MODES.into_iter().zip(pair.clone());
                Checked { rows: rows.map(|(mode, status)| Row { budget: 5, mode, status }).collect(), ends }
            })
            .collect();
        Done { number, text: format!("program {number}"), circuits: Ok(circuits) }
    }

    fn right(construction: Construction) -> Status {
        Status::Right(counted(3), construction)
    }

    #[test]
    fn a_wrong_circuit_a_panic_and_a_bad_program_make_a_run_fail() {
        let good = || right(Construction::Definite);
        let wrong = Status::Wrong(Part::Fault, "bit 1".to_owned(), counted(4), Construction::Definite);
        let refused = Status::Refused("mul: needs a route".to_owned());
        let mut summary = Summary::default();
        let lines = summary.add(3, &done(7, [1, 1, 0], &[[good(), refused]]));
        assert_eq!(
            lines,
            "3.7.5.Automatic\tok\t1\t2\t3\t9\tdefinite control\n\
             3.7.5.StepMachine\trefused\t0\t0\t0\t0\tmul: needs a route\n"
        );
        assert_eq!((summary.bad, summary.circuits, summary.shown.len()), (0, 2, 0));
        assert_eq!(summary.refused.values().sum::<usize>(), 1);
        let lines = summary.add(3, &done(8, [1, 0, 0], &[[wrong.clone(), good()], [good(), wrong]]));
        assert!(lines.starts_with("3.8.5.Automatic\twrong\t1\t2\t4\t9\tdefinite control\n"), "{lines}");
        // Two wrong circuits of one program are one failure.
        assert_eq!((summary.bad, summary.circuits), (1, 6));
        assert!(summary.shown[0].starts_with("WRONG 3.8.5.Automatic: Fault bit 1"), "{}", summary.shown[0]);
        assert!(summary.shown[0].ends_with("--seed 3 --number 8\nprogram 8"), "{}", summary.shown[0]);
        let lines = summary.add(3, &done(9, [1, 0, 0], &[[good(), Status::Panicked("why\nwhere".to_owned())]]));
        assert!(lines.ends_with("3.9.5.StepMachine\tpanic\t0\t0\t0\t0\twhy\n"), "{lines}");
        let broken = Done { number: 10, text: "program 10".to_owned(), circuits: Err("does not load".to_owned()) };
        assert_eq!(summary.add(3, &broken), "");
        assert_eq!((summary.bad, summary.shown.len()), (3, 3));
        // The later failures are counted and not printed.
        summary.add(3, &broken);
        assert_eq!((summary.bad, summary.shown.len()), (4, 3));
    }

    #[test]
    fn constructions_and_cut_off_inputs_are_counted() {
        let machine = || right(Construction::StepMachine { ticks: 4 });
        let mut summary = Summary::default();
        for ends in [[3, 1, 0], [0, 1, 3], [4, 0, 0], [0, 4, 0]] {
            summary.add(1, &done(0, ends, &[[machine(), machine()]]));
        }
        summary.add(1, &done(0, [1, 1, 0], &[[right(Construction::ModularInPlace { passes: 4 }), machine()]]));
        assert_eq!((summary.machines, summary.ends), ([4, 2], [8, 7, 3]));
        assert_eq!(summary.families[0]["step machine"], 4);
        assert_eq!(summary.families[0]["in-place modular multiplication"], 1);
        assert_eq!(summary.families[1]["step machine"], 5);
    }

    #[test]
    fn one_program_is_checked_at_its_budgets_or_at_the_given_one() {
        let text = program(1, 0);
        assert_eq!(one(&text, 0, None), Ok(true));
        assert_eq!(one(&text, 0, Some(9)), Ok(true));
        assert!(one("no program", 0, None).is_err());
        // One wrong circuit among right ones, the first or the last, makes the answer false.
        for wrong in [0, 1] {
            let seen = Cell::new(0);
            let replace = |_: &GateBlock| {
                seen.set(seen.get() + 1);
                (seen.get() == wrong + 1).then(|| GateBlock::from_ops("empty", []))
            };
            assert_eq!(one_with(&text, 0, Some(9), replace), Ok(false));
            assert_eq!(seen.get(), 2);
        }
    }
}
