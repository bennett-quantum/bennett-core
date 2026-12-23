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
    /// Compile without evaluating gates on every input, as for more than eight input qubits.
    #[arg(long)]
    without_replay: bool,
}

fn count(args: &CountArgs) -> Result<(), String> {
    let mode = if args.step_machine { ApplyMode::StepMachine } else { ApplyMode::Automatic };
    let options = if args.without_replay { mode.without_replay() } else { mode.into() };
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
        capture::emit(&module, &direct, options, &mut keep).map_err(|error| format!("{name}: {error}"))?;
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

    use crate::table::Row;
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

    /// One gate that flips `target` where every control is 1.
    fn flip(target: u64, controls: &[u64]) -> BlockOp {
        BlockOp::Gate(GateOp { kind: Gate::Fixed(FixedGate::X), target, controls: controls.to_vec() })
    }

    /// The program's circuits in one mode, with what the compiler was given.
    fn compiled(text: &str, count: usize, mode: ApplyMode) -> Result<Vec<Circuit>, String> {
        let module = bennett_ir::load(text).unwrap_or_else(|error| panic!("{error}"));
        let direct = capture::direct(&module, count)?;
        let mut circuits = Vec::new();
        capture::emit(&module, &direct, mode, &mut |emitted, given| {
            circuits.push((emitted, given));
            Ok(())
        })?;
        Ok(circuits.into_iter().zip(direct).collect())
    }

    type Circuit = ((capture::Emitted, capture::Given), capture::Direct);

    fn refusal(text: &str) -> String {
        compiled(text, 2, ApplyMode::Automatic).err().expect("a refusal")
    }

    #[test]
    fn a_row_counts_each_kind_of_gate_the_qubits_and_the_layers() {
        let (mut circuits, _) = emitted();
        let mut circuit = circuits.remove(0);
        let [a, b, c] = [0, 1, 2].map(|bit| circuit.interface.inputs[0].start + bit);
        let first = circuit.scratch().start;
        let (s, t) = (first, first + 1);
        let scratch = first..first + 2;
        let ops = [
            BlockOp::Allocate(scratch.clone()),
            flip(s, &[]),
            flip(a, &[]),
            flip(b, &[a]),
            flip(t, &[s]),
            flip(c, &[]),
            flip(c, &[s, t]),
            flip(c, &[a, b]),
            BlockOp::ReleaseZero(scratch),
        ];
        circuit.compiled.block = GateBlock::from_ops("counted", ops);
        // Three inputs, four result qubits, five for the fault code and two of scratch. The last gate shares only its
        // target with the one before it.
        let row = Row::new("p".to_owned(), 7, &circuit, 5, 0.25, "8 inputs".to_owned()).to_string();
        let construction = circuit.compiled.construction;
        assert_eq!(row, format!("p\t2\t2\t14\t4\t2\t3\t5\t7\t0.25\t{construction}\t8 inputs"));
    }

    #[test]
    fn inputs_past_the_first_word_and_other_destinations_are_checked() {
        let text = PROGRAM
            .replace("%x = qalloc i64 3", "%x = qalloc i64 7")
            .replace("i64 1, i64 0, i64 3, i64 0", "i64 1, i64 0, i64 7, i64 0")
            .replace("    h %x[2]\n", "    h %x[2]\n    h %x[3]\n    h %x[4]\n    h %x[5]\n    h %x[6]\n");
        let ((mut circuit, _), direct) = compiled(&text, 1, ApplyMode::Automatic).expect("a circuit").remove(0);
        assert_eq!(direct.outputs.len(), 128);
        check::check(&circuit, &direct).expect("the circuit is right");
        let ops = circuit.compiled.block.ops().to_vec();
        let input = circuit.interface.inputs[0].start;
        let output = circuit.interface.outputs[0].start;
        let mut error = |at: usize, op: BlockOp| {
            let mut changed = ops.clone();
            changed.insert(at, op);
            circuit.compiled.block = GateBlock::from_ops("changed", changed);
            check::check(&circuit, &direct).expect_err("a wrong circuit")
        };
        // Inputs are in the order of their lowest bit first, so only the second word of 64 cases has it set.
        assert_eq!(
            error(ops.len() - 1, flip(output + 1, &[input])),
            "input 0000001: wire 8 differs; expected output 000000011"
        );
        // This reads the result register, which the run that starts at 0 cannot see before the circuit writes it.
        assert_eq!(error(1, flip(output + 1, &[output])), "input 0000000: wire 8 differs; expected output 000000000");
    }

    #[test]
    fn the_destination_starts_at_zero_and_at_alternate_bits() {
        let (mut circuit, direct) = compiled(PROGRAM, 1, ApplyMode::Automatic).expect("a circuit").remove(0);
        let circuit = &mut circuit.0;
        let ops = circuit.compiled.block.ops().to_vec();
        let [result, fault] = [0, 1].map(|field: usize| circuit.interface.outputs[field].start);
        // Each error acts only on destinations that start so: bit 0 is 0; bit 0 is 1 and bit 1 is 0; bit 2 is 1.
        for error in [
            vec![flip(fault, &[]), flip(fault, &[result])],
            vec![flip(fault, &[result]), flip(fault, &[result, result + 1])],
            vec![flip(fault, &[result + 2])],
        ] {
            let mut changed = ops.clone();
            changed.splice(1..1, error);
            circuit.compiled.block = GateBlock::from_ops("changed", changed);
            check::check(circuit, &direct).expect_err("a wrong circuit");
        }
    }

    #[test]
    fn a_step_machine_reports_its_ticks_and_other_constructions_none() {
        // Without the branch on the input there is nothing to dispatch.
        let straight = PROGRAM.replace("br %small, good, bad", "br good");
        for (text, machine) in [(PROGRAM, true), (straight.as_str(), false)] {
            let circuits = compiled(text, 1, ApplyMode::Automatic).expect("a circuit");
            let ((circuit, _), direct) = &circuits[0];
            check::check(circuit, direct).expect("the circuit is right");
            let ticks = circuit.ticks();
            let expected =
                if machine { format!("step machine ({ticks} ticks)") } else { "definite control".to_owned() };
            assert_eq!((circuit.compiled.construction.to_string(), ticks), (expected, if machine { 5 } else { 0 }));
        }
    }

    #[test]
    fn what_two_applies_are_given_is_compared_byte_by_byte() {
        let second = PROGRAM.rfind("    apply").expect("the second apply");
        let text = format!("{}    store i8 5, 3500\n{}", &PROGRAM[..second], &PROGRAM[second..]);
        let mut circuits = compiled(&text, 2, ApplyMode::Automatic).expect("circuits");
        let ((_, later), _) = circuits.remove(1);
        let ((_, first), mut direct) = circuits.remove(0);
        assert!(first.same_frame(&later));
        assert_eq!((first.differences(&later), first.differences(&first)), (vec![3500], vec![]));
        // Another budget is another frame.
        direct.budget += 1;
        let module = bennett_ir::load(&text).expect("a program");
        capture::emit(&module, &[direct], ApplyMode::Automatic, &mut |_, given| {
            assert!(!first.same_frame(&given));
            Ok(())
        })
        .expect("a circuit");
    }

    #[test]
    fn programs_that_cannot_be_counted_are_refused() {
        let unbounded = "budget 18446744073709551615";
        assert_eq!(refusal(&PROGRAM.replace(unbounded, "budget 4")), "some input did not finish");
        assert_eq!(
            refusal(&PROGRAM.replace(unbounded, "budget 40")),
            "an apply without the constant budget BQ_UNBOUNDED"
        );
        assert_eq!(
            refusal(&PROGRAM.replace("    h %x[2]\n", "    h %x[2]\n    h %y[0]\n")),
            "the outputs before an apply must depend on its inputs only"
        );
        let without: String =
            PROGRAM.lines().filter(|line| !line.contains("apply ")).map(|line| format!("{line}\n")).collect();
        assert_eq!(refusal(&without), "the program has no apply");
        assert_eq!(refusal(&PROGRAM.replace("@main", "@other")), "no entry");
        // The entry the C runtime supplies comes before `main`.
        let both = PROGRAM.replace("@main", "@__bennett_entry") + "func @main() -> i64 {\nentry:\n    ret 0\n}\n";
        assert_eq!(compiled(&both, 2, ApplyMode::Automatic).expect("circuits").len(), 2);
        // Asked for more applies than there are, `direct` gives those there are and `emit` refuses.
        let module = bennett_ir::load(PROGRAM).expect("a program");
        let mut direct = capture::direct(&module, 5).expect("two applies");
        assert_eq!(direct.len(), 2);
        direct.push(capture::direct(&module, 1).expect("one apply").remove(0));
        let error = capture::emit(&module, &direct, ApplyMode::Automatic, &mut |_, _| Ok(())).expect_err("two applies");
        assert_eq!(error, "the program has only 2 applies to a block");
    }
}
