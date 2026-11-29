//! Gate counts for Grover over 16, 64 and 512 SQLite rows at clang `-O0`. From the repository root:
//!
//! ```sh
//! front/test.sh --lib
//! SQLITE_DIR=<SQLite 3.54.1 amalgamation> cargo test --release -p bennett-emit --test sqlite_scale -- --ignored --nocapture
//! ```
//!
//! Set `SQLITE_ROWS` to one of the sizes to run it alone. Each row reports the Toffolis of one full phase oracle
//! (compute, Z, uncompute), the counted program's peak live qubits and total and mean wall time for compiling its
//! applies. If the oracle counts vary by iteration, the row lists them in execution order. The compiler's refusals include
//! the operation and its location. The counter supplies the fault-free bits and the marked ID as measurement
//! outcomes, so timing does not include simulation of the emitted circuit.

use std::env;
use std::fs;
use std::iter::repeat_n;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use bennett_emit::{ApplyMode, CountingDevice, LowerControls, compile_block_apply_with};
use bennett_exec::{
    ApplyCompiler, ApplyError, ApplyInput, BlockApplyInput, BlockOp, Executor, GateBlock, Options, Outcome, RunError,
};
use bennett_ir::{Const, Fault, Inst, Operand, ValidModule, Width, load, validate};

const SIZES: [usize; 3] = [16, 64, 512];
const BASE_ROWS: usize = 16;
const MARKED_ID: usize = BASE_ROWS - 1;
const ENTRY: &str = "__bennett_entry";
const QUERY: &str = "neutral_and_heavy";
/// The example applies the query once to compute the flag and again to uncompute it.
const APPLIES_PER_ORACLE: usize = 2;
/// The unmodified SQLite 3.54.1 sources, as pinned by `front/tests/tests/handles_sqlite.rs`.
const AMALGAMATION: [(&str, &str); 2] = [
    ("sqlite3.c", "0c657666d819f261cc4007526ad57e1669de9949df7a8ea847aa284a2bf0ee52"),
    ("sqlite3.h", "d6c84557261893439b341d2e6c35187ae3ea24fbfd843ad94616f72d89242b8c"),
];

fn run(command: &mut Command) -> String {
    let result = command.output().unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(result.status.success(), "{command:?}: {}\n{}", result.status, String::from_utf8_lossy(&result.stderr));
    String::from_utf8(result.stdout).expect("text output")
}

fn pinned_sqlite() -> PathBuf {
    let dir = PathBuf::from(env::var_os("SQLITE_DIR").expect("set SQLITE_DIR to the SQLite amalgamation directory"));
    for (name, expected) in AMALGAMATION {
        let checksum = run(Command::new("sha256sum").arg(dir.join(name)));
        assert_eq!(checksum.split_whitespace().next(), Some(expected), "{name}: expected SQLite 3.54.1");
    }
    dir
}

/// Retain the example's particle data and query. Extra rows are neutral with zero mass, so only the Higgs boson
/// matches at every size. Consecutive IDs fill the whole search register and size the SQLite primary-key tree.
fn source(rows: usize) -> String {
    let example = include_str!("../../../examples/handles/grover_sqlite.c");
    if rows == BASE_ROWS {
        return example.to_owned();
    }
    let (prefix, suffix) = example.split_once("#define ID_BITS 4").expect("the example's ID width");
    let example = format!("{prefix}#define ID_BITS {}{suffix}", rows.ilog2());
    let last = format!(" ({MARKED_ID}, 'Higgs boson', 0, 125250)");
    let (prefix, suffix) = example.split_once(&format!("{last};\";")).expect("the example's last row");
    let extra: String = (BASE_ROWS..rows).map(|id| format!(",\"\n    \" ({id}, 'particle {id}', 0, 0)")).collect();
    format!("{prefix}{last}{extra};\";{suffix}")
}

fn link(root: &Path, sqlite: &Path, rows: usize) -> ValidModule {
    let dir = root.join("target/sqlite-scale").join(std::process::id().to_string()).join(rows.to_string());
    fs::create_dir_all(&dir).expect("output directory");
    let c = dir.join("grover_sqlite.c");
    let ir = dir.join("grover_sqlite.bn");
    fs::write(&c, source(rows)).expect("generated C");
    run(Command::new("python3")
        .arg(root.join("rt/musl/link.py"))
        .arg(&c)
        .arg(sqlite.join("sqlite3.c"))
        .arg("-o")
        .arg(&ir)
        .args([
            "--clang-flag=-fno-discard-value-names",
            "--clang-flag=-DBQ_BUDGET_query=BQ_UNBOUNDED",
            "--clang-flag=-DSQLITE_THREADSAFE=0",
            "--clang-flag=-DSQLITE_OMIT_LOAD_EXTENSION",
            "--clang-flag=-w",
        ])
        .arg(format!("--clang-flag=-I{}", root.join("examples/handles").display()))
        .arg(format!("--clang-flag=-I{}", sqlite.display())));
    load(&fs::read_to_string(ir).expect("device program")).expect("valid device program")
}

fn measure_budget(module: &ValidModule, rows: usize) -> (u64, usize) {
    let entry = module.function_named(ENTRY).expect("entry");
    let query = module.function_named(QUERY).expect("query");
    let mut executor = Executor::new(module, entry, &[], Options::default()).expect("starts");
    executor.keep_apply_reports();
    let outcome = executor.run();
    // The measured ID can be either the marked row (status 0) or another row (status 1).
    assert!(
        matches!(outcome, Outcome::Returned(Some(0 | 1))),
        "N={rows}: measuring run {outcome:?}; {}",
        String::from_utf8_lossy(executor.tape())
    );
    assert_eq!(executor.stats().region_faults, 0, "N={rows}");
    let reports = executor.apply_reports();
    let mut budget = 0;
    for report in reports {
        assert_eq!(report.callee, query, "N={rows}: expected the query");
        assert_eq!((report.budget, report.at_budget, report.inputs), (u64::MAX, 0, rows as u64), "N={rows}");
        budget = budget.max(report.largest.expect("measured steps"));
    }
    assert!(!reports.is_empty() && reports.len().is_multiple_of(APPLIES_PER_ORACLE), "N={rows}: oracle pairs");
    (budget, reports.len())
}

/// Patch the query's constant budget in the linked program. This avoids compiling the amalgamation twice per size
/// and preserves the instructions whose steps were measured.
fn with_budget(module: ValidModule, budget: u64) -> ValidModule {
    let mut module = module.into_module();
    let unbounded = Operand::Const(Const::new(Width::WORD, u128::from(u64::MAX)).expect("unbounded budget"));
    let measured = Operand::Const(Const::new(Width::WORD, u128::from(budget)).expect("measured budget"));
    for inst in module.functions.iter_mut().flat_map(|f| &mut f.blocks).flat_map(|block| &mut block.insts) {
        if let Inst::ApplyBlock(apply) = inst {
            assert_eq!(apply.budget, unbounded, "the example's unbounded query budget");
            apply.budget = measured;
        }
    }
    validate(module).expect("valid device program with the measured budget")
}

#[derive(Default)]
struct TimedCompiler {
    elapsed: Duration,
    toffolis: Vec<usize>,
}

impl ApplyCompiler for TimedCompiler {
    fn compile(&mut self, _: ApplyInput<'_>) -> Result<GateBlock, RunError> {
        panic!("the SQLite query uses apply to a block");
    }

    fn compile_block(&mut self, input: BlockApplyInput<'_>) -> Result<GateBlock, RunError> {
        let start = Instant::now();
        let compiled = compile_block_apply_with(input, ApplyMode::Automatic);
        self.elapsed += start.elapsed();
        let block = compiled?.block;
        let toffolis = block.ops().iter().filter(|op| matches!(op, BlockOp::Gate(g) if g.controls.len() == 2)).count();
        self.toffolis.push(toffolis);
        Ok(block)
    }
}

fn count(module: &ValidModule, rows: usize, applies: usize) {
    // The example reads one fault code per apply and then the ID. All oracle calls precede the ID measurement.
    let bits = repeat_n(false, applies * Fault::CODE_WIDTH.bits() as usize)
        .chain((0..rows.ilog2()).map(|bit| (MARKED_ID >> bit) & 1 != 0));
    let mut device = LowerControls::new(CountingDevice::new(bits));
    let mut compiler = TimedCompiler::default();
    let entry = module.function_named(ENTRY).expect("entry");
    let run = Executor::run_on_with_apply(module, entry, &[], None, &mut device, &mut compiler).expect("starts");
    let seconds = compiler.elapsed.as_secs_f64();
    let next_apply = compiler.toffolis.len() + 1;
    match run.outcome {
        Outcome::Stopped(RunError::Apply(ApplyError::Unsupported { callee, block, index, operation, route })) => {
            let function = module.function(callee);
            println!(
                "N={rows}\trefused=apply {next_apply}: cannot emit {operation} at @{} %{} instruction {index}: needs {route}\tcompile_s={seconds:.3}",
                function.name,
                function.block(block).name
            );
        }
        Outcome::Stopped(RunError::Apply(error)) => {
            println!("N={rows}\trefused=apply {next_apply}: {error}\tcompile_s={seconds:.3}");
        }
        Outcome::Returned(Some(0)) => {
            assert_eq!(compiler.toffolis.len(), applies, "N={rows}");
            assert_eq!(
                device.inner().outcomes().len(),
                applies * Fault::CODE_WIDTH.bits() as usize + rows.ilog2() as usize
            );
            let per_oracle: Vec<usize> =
                compiler.toffolis.chunks_exact(APPLIES_PER_ORACLE).map(|pair| pair.iter().sum()).collect();
            let first = per_oracle[0];
            let toffolis = if per_oracle.iter().all(|&count| count == first) {
                first.to_string()
            } else {
                format!("{per_oracle:?}")
            };
            let peak = device.inner().counts().peak_qubits;
            let per_apply = seconds / applies as f64;
            println!(
                "N={rows}\ttoffolis_per_oracle={toffolis}\tpeak_qubits={peak}\tcompile_s={seconds:.3}\tcompile_s_per_apply={per_apply:.3}"
            );
        }
        other => panic!("N={rows}: counted run {other:?}; {}", String::from_utf8_lossy(&run.tape)),
    }
}

#[test]
#[ignore = "heavy: requires the LLVM 18 front build and the pinned SQLite amalgamation in SQLITE_DIR"]
fn sqlite_gate_scaling() {
    let selected = env::var("SQLITE_ROWS").ok().map(|rows| rows.parse::<usize>().expect("numeric SQLITE_ROWS"));
    assert!(selected.is_none_or(|rows| SIZES.contains(&rows)), "SQLITE_ROWS must be 16, 64 or 512");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sqlite = pinned_sqlite();
    let mut build = Command::new("python3");
    build.arg(root.join("rt/musl/build.py"));
    if let Some(jobs) = env::var_os("CARGO_BUILD_JOBS") {
        build.arg("--jobs").arg(jobs);
    }
    run(&mut build);

    for rows in SIZES.into_iter().filter(|&rows| selected.is_none_or(|size| size == rows)) {
        eprintln!("Linking Grover over {rows} SQLite rows");
        let module = link(&root, &sqlite, rows);
        let (budget, applies) = measure_budget(&module, rows);
        eprintln!("Counting {applies} applies with budget {budget} over {rows} SQLite rows");
        count(&with_budget(module, budget), rows, applies);
    }
}
