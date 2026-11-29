//! The workloads of the journal-content measurement in the handle interface besides the lookups: every program of
//! these tests that applies ordinary code with `bq_apply`, and the hand-written device examples that apply. The
//! marker form's measurement ran the old form's coherent programs (`journal_content.rs`, `journal_check.rs`); these
//! are their handle-form counterparts and the handle-form programs added since: the thesis program, Grover over a C
//! predicate, kickback with and without its uncompute, the applied-call programs, a gate loop with a carried value,
//! the superposed-input rows (the corpus, floats, aggregates, by-value calls, mismatched prototypes; not
//! `double_folded`, whose apply the compiler folds away). Not the in-place updates (`inplace.c`): their applies run
//! on 2^16 and 2^17 inputs, and classifying that many runs with chains took 11 GB at 2^16 (measured 2026-11-29),
//! more than a test may take on the shared machine. Each program is compiled at `-O0` with every step budget
//! unbounded (the measuring build of `docs/HANDLES.md`, section 7), so that each run ends as the C function does.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use bennett_front_tests::{CLANG_FLAGS, REGION_BUDGET, STACK_BYTES, c_dir, corpus_names, front, out_dir, root};
use bennett_ir::ValidModule;

/// One program and the entry calls measured on it.
pub struct Program {
    pub group: &'static str,
    pub name: String,
    pub module: ValidModule,
    pub runs: Vec<(String, Vec<u64>)>,
}

fn handles() -> PathBuf {
    root().join("front/tests/handles")
}

fn checked(command: &mut Command) {
    let output = command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"));
    assert!(output.status.success(), "{command:?}:\n{}", String::from_utf8_lossy(&output.stderr));
}

fn load(path: &Path) -> ValidModule {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path:?}: {e}"));
    bennett_ir::load(&text).unwrap_or_else(|e| panic!("{path:?}: invalid device program: {e}"))
}

/// `source` through `bennett-cc` and `bennett-front` at `-O0` with `flags`, no library linked.
pub fn compile(source: &Path, tag: &str, flags: &[&str]) -> ValidModule {
    let bitcode = out_dir().join(format!("{tag}.bc"));
    let device = out_dir().join(format!("{tag}.bn"));
    checked(
        Command::new(front().with_file_name("bennett-cc"))
            .args(CLANG_FLAGS)
            .args(flags)
            .arg("-o")
            .arg(&bitcode)
            .arg(source),
    );
    checked(
        Command::new(front())
            .arg(&bitcode)
            .arg("-o")
            .arg(&device)
            .arg(format!("--region-budget={REGION_BUDGET}"))
            .arg(format!("--stack-bytes={STACK_BYTES}")),
    );
    load(&device)
}

fn musl_built() {
    static BUILD: Once = Once::new();
    BUILD.call_once(|| checked(Command::new("python3").arg(root().join("rt/musl/build.py"))));
}

/// The step budget names `source` uses (`BQ_BUDGET(name)`), each defined as `BQ_UNBOUNDED`.
fn unbounded_budgets(source: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(source).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    let mut names: Vec<&str> = text
        .split("BQ_BUDGET(")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .filter(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    names.sort_unstable();
    names.dedup();
    names.into_iter().map(|name| format!("-DBQ_BUDGET_{name}=BQ_UNBOUNDED")).collect()
}

/// `source` linked with musl by `rt/musl/link.py` at `-O0` with `defines` and every budget unbounded.
fn link(source: &Path, tag: &str, defines: &[&str]) -> ValidModule {
    musl_built();
    let device = out_dir().join(format!("{tag}.bn"));
    let mut command = Command::new("python3");
    command.arg(root().join("rt/musl/link.py")).arg(source).arg("-o").arg(&device);
    let include = format!("-I{}", root().join("examples/handles").display());
    let budgets = unbounded_budgets(source);
    let flags = CLANG_FLAGS.iter().copied().chain([include.as_str()]).chain(defines.iter().copied());
    for flag in flags.chain(budgets.iter().map(String::as_str)) {
        command.arg(format!("--clang-flag={flag}"));
    }
    checked(&mut command);
    load(&device)
}

fn calls(names: impl IntoIterator<Item = String>) -> Vec<(String, Vec<u64>)> {
    names.into_iter().map(|name| (name, Vec::new())).collect()
}

/// The entries a fixture defines with `macro_name(ID)` lines: `prefix` followed by each ID, no arguments.
fn defined(fixture: &str, macro_name: &str, prefix: &str) -> Vec<(String, Vec<u64>)> {
    let text = std::fs::read_to_string(handles().join(fixture)).unwrap_or_else(|e| panic!("{fixture}: {e}"));
    let open = format!("{macro_name}(");
    let ids: Vec<String> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix(open.as_str()).and_then(|rest| rest.strip_suffix(')')))
        .map(|id| format!("{prefix}{id}"))
        .collect();
    assert!(!ids.is_empty(), "{fixture}: no {macro_name} lines");
    calls(ids)
}

/// The superposed-input rows: no library linked.
fn superposed() -> Vec<Program> {
    let include_c = format!("-I{}", c_dir().display());
    // Key 0, as the lookups: any key gives every input.
    let corpus = corpus_names().into_iter().map(|name| (format!("superposed_{name}"), vec![0])).collect();
    let mut float =
        calls(["double_ratio", "long_double_ratio", "leftovers_ratio", "boundaries_ratio"].map(str::to_owned));
    float.push(("double_scaled".to_owned(), vec![1.0f64.to_bits()]));
    let mut aggregates = calls(["small_results_ratio".to_owned()]);
    aggregates.extend(defined("superposed_aggregates.c", "ABI_SHAPE_ENTRY", "abi_shape_"));
    [
        ("superposed_corpus", vec![include_c.as_str()], corpus),
        ("superposed_float", vec!["-ffp-contract=off"], float),
        ("superposed_aggregates", vec![], aggregates),
        ("superposed_byval", vec![], defined("superposed_byval.c", "BYVAL_ENTRY", "byval_shape_")),
        ("superposed_proto", vec!["-w"], defined("superposed_proto.c", "PROTO_ENTRY", "proto_shape_")),
    ]
    .into_iter()
    .map(|(name, flags, runs)| {
        let module = compile(&handles().join(format!("{name}.c")), &format!("handles_journal_{name}"), &flags);
        Program { group: "superposed", name: name.to_owned(), module, runs }
    })
    .collect()
}

/// The programs linked with musl, each run from its entry.
fn linked() -> Vec<Program> {
    let examples = root().join("examples/handles");
    let applied = handles().join("applied");
    [
        (examples.join("thesis.c"), "thesis", &[][..]),
        (examples.join("grover_predicate.c"), "grover_predicate", &[]),
        (applied.join("kickback.c"), "kickback", &[]),
        (applied.join("kickback.c"), "kickback_kept", &["-DKEEP_HIT"]),
        (applied.join("independent.c"), "independent", &[]),
        (applied.join("work.c"), "work", &[]),
        (applied.join("rollback.c"), "rollback", &[]),
        (applied.join("speak.c"), "speak", &[]),
        (applied.join("carried.c"), "carried", &[]),
    ]
    .into_iter()
    .map(|(source, name, defines)| Program {
        group: "linked",
        name: name.to_owned(),
        module: link(&source, &format!("handles_journal_{name}"), defines),
        runs: vec![("__bennett_entry".to_owned(), Vec::new())],
    })
    .collect()
}

/// The hand-written device examples that apply, as the marker form's measurement ran them.
fn examples() -> Vec<Program> {
    [
        ("thesis", vec![("main", vec![]), ("entangled", vec![])]),
        ("grover", vec![("searched", vec![2])]),
        ("fault", vec![("main", vec![4])]),
    ]
    .into_iter()
    .map(|(example, runs)| Program {
        group: "examples",
        name: format!("{example}.bn"),
        module: load(&root().join(format!("examples/{example}.bn"))),
        runs: runs.into_iter().map(|(name, args)| (name.to_owned(), args)).collect(),
    })
    .collect()
}

/// Every workload, in a fixed order.
pub fn programs() -> Vec<Program> {
    let mut programs = superposed();
    programs.extend(linked());
    programs.extend(examples());
    programs
}
