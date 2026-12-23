//! `bennett-bench`: counts, checks and compares the circuits of a fixed set of applied C functions.
//!
//! `scripts/bench.py` builds the programs and runs this. Each program is run up to its first `apply` to a
//! block; that `apply` is compiled with the budget its longest input needs, and the circuit is run bit by bit
//! on every input against the device's direct evaluation.

mod capture;
mod check;
#[cfg(feature = "profile")]
mod profile;
mod table;

use std::path::PathBuf;
use std::process::ExitCode;

use bennett_emit::ApplyMode;
use clap::{Args, Parser, Subcommand};

use crate::capture::{Emitted, Given};
use crate::table::Row;

/// Count, check and compare the circuits of applied functions.
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compile the first apply of each device program and print a row of counts for it.
    Count(CountArgs),
    /// Say where the gates of a program's first apply come from, and where its inputs are in each round.
    #[cfg(feature = "profile")]
    Profile {
        /// A device program.
        file: PathBuf,
        /// How many rows to list in each table.
        #[arg(long, default_value_t = 25)]
        lines: usize,
        /// Write one row for each step of the machine to this file.
        #[arg(long)]
        steps: Option<PathBuf>,
    },
    /// Compare the rows of two builds and name each one that got worse. Exits with 1 if one did.
    Compare {
        /// Rows of the old build.
        old: PathBuf,
        /// Rows of the new build.
        new: PathBuf,
    },
}

#[derive(Args)]
struct CountArgs {
    /// Device programs.
    files: Vec<PathBuf>,
    /// Do not run the circuits on their inputs.
    #[arg(long)]
    unchecked: bool,
    /// How many applies of each program to compile and check.
    #[arg(long, default_value_t = 1)]
    applies: usize,
    /// Compile with the step machine even where a cheaper construction applies.
    #[arg(long)]
    step_machine: bool,
}

fn count(args: &CountArgs) -> Result<(), String> {
    let mode = if args.step_machine { ApplyMode::StepMachine } else { ApplyMode::Automatic };
    println!("{}", table::HEADER);
    for file in &args.files {
        let name = file.file_stem().ok_or("a program needs a name")?.to_string_lossy().into_owned();
        let module = capture::load(file)?;
        let named = |error: String| format!("{name}: {error}");
        let direct = capture::direct(&module, args.applies).map_err(named)?;
        let mut first: Option<(Given, u64)> = None;
        let mut position = 0;
        let mut keep = |emitted: Emitted, given: Given| {
            let direct = &direct[position];
            position += 1;
            let checked = if args.unchecked {
                "no".to_owned()
            } else {
                check::check(&emitted, direct).map_err(|e| format!("WRONG CIRCUIT: {e}"))?;
                format!("{} inputs", direct.outputs.len())
            };
            let seconds = emitted.finished.duration_since(emitted.started).as_secs_f64();
            let row = Row::new(name.clone(), direct.budget, &emitted, emitted.ticks(), seconds, checked);
            println!("{row}");
            let gates = check::fingerprint(&emitted);
            let Some((start, same)) = &first else {
                first = Some((given, gates));
                return Ok(());
            };
            let differ = start.differences(&given);
            eprintln!(
                "{name}, apply {position}: {} as the first; frame and budget {}; {} memory bytes differ{}",
                if gates == *same { "the same gates" } else { "OTHER GATES" },
                if start.same_frame(&given) { "the same" } else { "DIFFER" },
                differ.len(),
                differ.first().zip(differ.last()).map_or(String::new(), |(a, b)| format!(", from {a} to {b}")),
            );
            Ok(())
        };
        capture::emit(&module, &direct, mode, &mut keep).map_err(|error| format!("{name}: {error}"))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Count(args) => count(&args).map(|()| true),
        #[cfg(feature = "profile")]
        Command::Profile { file, lines, steps } => profile::profile(&file, lines, steps.as_deref()).map(|()| true),
        Command::Compare { old, new } => table::compare(&old, &new),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use bennett_emit::ApplyMode;
    use bennett_exec::{BlockOp, GateBlock, GateOp};
    use bennett_ir::{FixedGate, Gate};

    use crate::{capture, check};

    /// Two applies of y ^= (x < 4 ? 3 x : x / 0), so that half of the inputs fault.
    const PROGRAM: &str = "memory 4096
data 1024 = i8 0, i8 0
data 2048 = i64 1, i64 0, i64 3, i64 0, i64 1, i64 2, i64 0, i64 4, i64 1, i64 2
applied func @f(i64 %b) {
entry:
    %x = load i8 %b
    %small = icmp ult i8 %x, 4
    br %small, good, bad
good:
    %y = mul i8 %x, 3
    %o = add i64 %b, 1
    store i8 %y, %o
    ret
bad:
    %z = udiv i8 %x, 0
    %p = add i64 %b, 1
    store i8 %z, %p
    ret
}
func @main() -> i64 {
entry:
    %x = qalloc i64 3
    %y = qalloc i64 4
    %f = qalloc i64 5
    h %x[0]
    h %x[1]
    h %x[2]
    %fa = faddr @f
    apply %fa budget 18446744073709551615, fault %f, image(1024, 2), fields(2048, 2), ctrl list(3072, 0)
    apply %fa budget 18446744073709551615, fault %f, image(1024, 2), fields(2048, 2), ctrl list(3072, 0)
    ret 0
}
";

    fn emitted() -> (Vec<capture::Emitted>, Vec<capture::Direct>) {
        let module = bennett_ir::load(PROGRAM).unwrap_or_else(|error| panic!("{error}"));
        let direct = capture::direct(&module, 2).expect("direct evaluation");
        let mut circuits = Vec::new();
        capture::emit(&module, &direct, ApplyMode::Automatic, &mut |emitted, _| {
            circuits.push(emitted);
            Ok(())
        })
        .expect("circuits");
        (circuits, direct)
    }

    #[test]
    fn every_apply_is_checked_against_its_own_table() {
        let (circuits, direct) = emitted();
        assert_eq!((circuits.len(), direct.len()), (2, 2));
        for (circuit, direct) in circuits.iter().zip(&direct) {
            // Five steps after the entry for a small x: compare, branch, multiply, add, store, return, and the load.
            assert_eq!((direct.outputs.len(), direct.budget), (8, 7));
            for (input, output) in &direct.outputs {
                let value = |bits: &[bool]| bits.iter().rev().fold(0, |value, &bit| 2 * value + u64::from(bit));
                let (x, y, fault) = (value(input), value(&output[..4]), value(&output[4..]));
                // The second apply gives the same values although it finds the first one's in its registers.
                assert_eq!((y, fault), if x < 4 { (3 * x, 0) } else { (0, 2) }, "x = {x}");
            }
            check::check(circuit, direct).expect("the circuit is right");
        }
        assert_eq!(check::fingerprint(&circuits[0]), check::fingerprint(&circuits[1]));
    }

    #[test]
    fn a_changed_gate_is_found() {
        let (mut circuits, direct) = emitted();
        let (mut circuit, direct) = (circuits.remove(0), &direct[0]);
        let ops = circuit.compiled.block.ops().to_vec();
        let extra = |target, control| {
            BlockOp::Gate(GateOp { kind: Gate::Fixed(FixedGate::X), target, controls: vec![control] })
        };
        let input = circuit.interface.inputs[0].start;
        let [output, fault] = [0, 1].map(|field: usize| circuit.interface.outputs[field].start);
        let scratch = circuit.scratch().start;
        let same = check::fingerprint(&circuit);
        // A wrong result, fault code, input and scratch qubit, each on some inputs only.
        for (target, message) in
            [(output, "differs"), (fault, "differs"), (input, "differs"), (scratch, "scratch is not 0")]
        {
            let mut changed = ops.clone();
            changed.insert(changed.len() - 1, extra(target, if target == input { input + 1 } else { input }));
            circuit.compiled.block = GateBlock::from_ops("changed", changed);
            let error = check::check(&circuit, direct).expect_err("a wrong circuit");
            assert!(error.contains(message), "{error}");
            assert_ne!(check::fingerprint(&circuit), same);
        }
    }

    /// Every gate has a source, and each point is visited by the inputs that reach it.
    #[cfg(feature = "profile")]
    #[test]
    fn a_profile_covers_the_circuit() {
        let module = bennett_ir::load(PROGRAM).unwrap_or_else(|error| panic!("{error}"));
        let direct = capture::direct(&module, 1).expect("direct evaluation");
        capture::emit(&module, &direct, ApplyMode::StepMachine, &mut |emitted, _| {
            let kept = bennett_emit::take_profiles().pop().expect("a profile");
            let ops = emitted.compiled.block.ops();
            let gates: Vec<&GateOp> = ops.iter().filter_map(crate::profile::gate).collect();
            assert_eq!(kept.forward + kept.gates.len(), gates.len());
            let after = &kept.gates[kept.forward..];
            assert!(!after.is_empty() && after.iter().all(|source| source.work == "copy out"));
            let sets = crate::profile::who(&emitted, &direct[0], &kept, &gates);
            let visits =
                kept.visits.iter().zip(&sets).map(|(visit, set)| (visit.round, visit.block.0, visit.index, set[0]));
            // The load and the comparison are shared steps before the machine. An input is its place in the order of
            // the bits of x, lowest first, so x < 4 is every other one. The rest stop at the division.
            let expected =
                [(0, 0, 2, 0xff), (1, 1, 0, 0x55), (1, 2, 0, 0xaa), (2, 1, 1, 0x55), (3, 1, 2, 0x55), (4, 1, 3, 0x55)];
            assert_eq!(visits.collect::<Vec<_>>(), expected);
            Ok(())
        })
        .expect("a circuit");
    }
}
