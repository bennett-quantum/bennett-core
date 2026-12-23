//! `bennett-random`: random device programs that check the gate emitter's circuits against direct evaluation,
//! and compare the circuits of two builds (`docs/CHECKS.md`, "Random programs").

mod check;
mod compare;
mod generate;
mod reduce;
mod run;

use std::io::{read_to_string, stdin};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(name = "bennett-random", about = "Check and compare the gate emitter's circuits on random programs")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate programs, compile each at several budgets and check every circuit on every input.
    Run {
        /// Seed of the programs.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        /// Number of programs, from `--first` on.
        #[arg(long, default_value_t = 5000)]
        count: u64,
        /// Write one line for each circuit to this file.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Number of the first program.
        #[arg(long, default_value_t = 0)]
        first: u64,
        /// Threads; by default as many as the host offers, at most 4.
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Compare the files two builds wrote for the same programs.
    Compare {
        /// The file of the older build.
        old: PathBuf,
        /// The file of the newer build.
        new: PathBuf,
    },
    /// Print one program.
    Show {
        /// Seed of the programs.
        #[arg(long)]
        seed: u64,
        /// The program's number.
        #[arg(long)]
        number: u64,
    },
    /// Check one program and print a line for each circuit.
    Check {
        #[command(flatten)]
        program: Program,
        /// Only this budget.
        #[arg(long)]
        budget: Option<u64>,
    },
    /// Shrink a program with a wrong circuit or a panic, or one another build compiles to fewer Toffolis.
    Reduce {
        #[command(flatten)]
        program: Program,
        /// The `bennett-random` of the other build: keep what this build makes dearer or refuses.
        #[arg(long)]
        against: Option<PathBuf>,
    },
}

/// One program: a generated one, or a file with a `@main(i64 %budget)` that reaches one `apply`.
#[derive(Args)]
struct Program {
    /// Seed of the generated program.
    #[arg(long, requires = "number")]
    seed: Option<u64>,
    /// Number of the generated program.
    #[arg(long, requires = "seed")]
    number: Option<u64>,
    /// A file instead; `-` is standard input.
    #[arg(conflicts_with = "seed", required_unless_present = "seed")]
    file: Option<PathBuf>,
}

impl Program {
    /// The text and the number, which chooses one of the budgets.
    fn text(&self) -> Result<(String, u64), String> {
        if let (Some(seed), Some(number)) = (self.seed, self.number) {
            return Ok((generate::program(seed, number), number));
        }
        let path = self.file.as_deref().ok_or("no program named")?;
        let text = if path.as_os_str() == "-" { read_to_string(stdin()) } else { std::fs::read_to_string(path) };
        text.map(|text| (text, 0)).map_err(|error| format!("{}: {error}", path.display()))
    }
}

fn main() -> ExitCode {
    let command = Cli::parse().command;
    // A panic of the emitter is a finding, reported with its program.
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !check::compiling() {
            default(info);
        }
    }));
    let done = match command {
        Command::Run { seed, count, first, out, jobs } => run::run(seed, first..first + count, out.as_deref(), jobs),
        Command::Compare { old, new } => compare::compare(&old, &new),
        Command::Show { seed, number } => {
            print!("{}", generate::program(seed, number));
            Ok(true)
        }
        Command::Check { program, budget } => program.text().and_then(|(text, number)| run::one(&text, number, budget)),
        Command::Reduce { program, against } => {
            program.text().and_then(|(text, number)| reduce::reduce(&text, number, against.as_deref()))
        }
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("bennett-random: {error}");
            ExitCode::from(2)
        }
    }
}
