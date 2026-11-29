//! The journal-content measurement (`experiments/journal-content/README.md`) on the lookups in the handle
//! interface: memory-heavy lookups over 1,024 keys (`front/tests/handles/lookups.c`), each applied (`bq_apply`,
//! private block) to an 8-bit register in uniform superposition, compiled by `bennett-cc` and `bennett-front` at
//! `-O0`. The journal of the applied function's run for each value of the register is classified as the same for
//! every value, recoverable from live state, recomputed in one operation, or irreducible, under two alignments.
//!
//! The tables come from one command, which prints them as tab-separated lines starting with `table`:
//! `front/test.sh --test handles_journal_content -- --include-ignored --nocapture --test-threads=1`.
//! The old form's measurement (`journal_content.rs`) ran the same lookups through an applied call of the marker
//! interface; the classification here is the same code over the handle form's journals. The ignored
//! `journal_content_of_everything_else_that_runs_coherently` measures every other program of these tests that
//! applies (`handles_journal/workloads.rs`) the same way.

use std::collections::BTreeMap;
use std::process::Command;
use std::sync::OnceLock;

use bennett_exec::{
    ApplyClassification, ClassifiedPosition, Executor, JournalMeasurement, Options, Outcome, Snapshot, Undo, WordClass,
    WordRole, classify, classify_with_chains, classify_with_recompute,
};
use bennett_front_tests::{entry, native_build, options, root};
use bennett_ir::ValidModule;

#[path = "handles_journal/workloads.rs"]
mod workloads;

/// The lookups of `lookups.c`, each applied to all 256 values of x.
const LOOKUPS: [&str; 4] = ["jc_binary_search", "jc_hash_lookup", "jc_btree_lookup", "jc_write_lookup"];

/// The repetition counts the native build prints and the slopes are fitted over.
const REPS: [u64; 4] = [1, 2, 4, 8];

/// Every 8-bit input.
const INPUTS: usize = 256;

/// The key the wrappers XOR x with; any key gives all 256 inputs.
const KEY: u64 = 0;

/// The mask `lookups.c` computes from the key.
fn mask(key: u64) -> u64 {
    (key * 37 + 11) & 0xff
}

fn lookups_source() -> std::path::PathBuf {
    root().join("front/tests/handles/lookups.c")
}

fn lookups_module() -> &'static ValidModule {
    static MODULE: OnceLock<ValidModule> = OnceLock::new();
    MODULE.get_or_init(|| workloads::compile(&lookups_source(), "handles_lookups", &[]))
}

/// The native results: `native[(x, reps)]` = [binary search, hash, B-tree, write].
fn native() -> &'static BTreeMap<(u64, u64), [u64; 4]> {
    static NATIVE: OnceLock<BTreeMap<(u64, u64), [u64; 4]>> = OnceLock::new();
    NATIVE.get_or_init(|| {
        let executable = native_build(&lookups_source(), "handles_lookups", &["-DNATIVE"]);
        let output = Command::new(&executable).output().unwrap_or_else(|e| panic!("cannot run {executable:?}: {e}"));
        assert!(output.status.success(), "the native lookups failed");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| {
                let fields: Vec<u64> =
                    line.split(' ').map(|f| f.parse().unwrap_or_else(|e| panic!("{line:?}: {e}"))).collect();
                ((fields[0], fields[1]), [fields[2], fields[3], fields[4], fields[5]])
            })
            .collect()
    })
}

fn start<'m>(module: &'m ValidModule, lookup: &str, reps: u64, options: Options) -> Executor<'m> {
    let name = format!("superposed_{lookup}");
    let entry = module.function_named(&name).unwrap_or_else(|| panic!("@{name}"));
    Executor::new(module, entry, &[KEY, reps], options).unwrap_or_else(|e| panic!("@{name}: {e}"))
}

/// Runs the lookup's program to the end with the measurement on and raw records kept: one `apply`, one run of the
/// applied function for each of the 256 values of the register, each returning.
fn measure(lookup: &str, reps: u64) -> JournalMeasurement {
    let mut executor = start(lookups_module(), lookup, reps, options(0));
    executor.measure_journal_content(true);
    let outcome = executor.run();
    assert!(matches!(outcome, Outcome::Returned(Some(_))), "{lookup}({reps}): {outcome:?}");
    let measurement = executor.take_journal_measurement().unwrap_or_else(|| panic!("{lookup}: the measurement is on"));
    assert_eq!(measurement.applies.len(), 1, "{lookup}({reps}): one apply");
    let apply = &measurement.applies[0];
    assert_eq!(apply.branches.len(), INPUTS, "{lookup}({reps}): one run per value of the register");
    assert!(apply.branches.iter().all(|b| b.outcome == Outcome::Returned(None)), "{lookup}({reps})");
    measurement
}

/// What the tests keep of one measured lookup run: its classification summaries.
struct LookupRun {
    summaries: [Summary; 4],
}

fn lookup_run(lookup: &str, reps: u64, chains: bool) -> LookupRun {
    let measurement = measure(lookup, reps);
    let mut summaries = summaries(&measurement, chains);
    name_blockers(lookups_module(), &mut summaries);
    assert_refinement(&summaries);
    LookupRun { summaries }
}

/// The measured runs of every lookup at every repetition count, made once per test process.
fn lookup_runs() -> &'static BTreeMap<(&'static str, u64), LookupRun> {
    static RUNS: OnceLock<BTreeMap<(&'static str, u64), LookupRun>> = OnceLock::new();
    RUNS.get_or_init(|| {
        LOOKUPS
            .into_iter()
            .flat_map(|lookup| REPS.map(|reps| (lookup, reps)))
            .map(|(lookup, reps)| ((lookup, reps), lookup_run(lookup, reps, false)))
            .collect()
    })
}

/// The value of the live register `width` qubits wide (one per width here) in one basis configuration.
fn register(snapshot: &Snapshot, config: &[u64], width: u32) -> u64 {
    let quantum = &snapshot.quantum;
    let live: Vec<_> = snapshot.classical.handles.1.iter().filter(|&&(_, _, w)| w == width).collect();
    let &[&(_, register, _)] = live.as_slice() else { panic!("one live register of {width} qubits: {live:?}") };
    let head = register & u64::from(u32::MAX);
    (0..u64::from(width))
        .map(|i| {
            let wire = head << 32 | i;
            let (wires, first) = quantum.wires.iter().find(|(wires, _)| wires.contains(&wire)).expect("bound");
            let bit = first + (wire - wires.start);
            (config[(bit / 64) as usize] >> (bit % 64) & 1) << i
        })
        .sum()
}

/// Just after the `apply`, every value of the register holds the native result for its x in `out`, with equal
/// probability; whole runs, which measure one value, return it too.
#[test]
fn every_lookup_agrees_with_the_native_build_on_every_input() {
    let module = lookups_module();
    for lookup in LOOKUPS {
        let which = LOOKUPS.iter().position(|l| *l == lookup).expect("a lookup");
        for reps in REPS {
            let mut executor = start(module, lookup, reps, options(0));
            executor.keep_apply_reports();
            while executor.apply_reports().is_empty() {
                assert_eq!(executor.step(), None, "{lookup}({reps}) reaches its apply");
            }
            let [report] = executor.apply_reports() else { panic!("one apply") };
            assert_eq!((report.inputs, report.at_budget), (INPUTS as u64, 0), "{lookup}({reps}): {report:?}");
            let state = executor.snapshot();
            let mut seen = vec![false; INPUTS];
            for (config, amplitude) in &state.quantum.amplitudes {
                assert!((amplitude.norm_sqr() - 1.0 / INPUTS as f64).abs() < 1e-12, "{lookup}({reps})");
                let x = register(&state, config, 8) ^ mask(KEY);
                assert!(!std::mem::replace(&mut seen[x as usize], true), "{lookup}({reps}): x = {x} twice");
                assert_eq!(register(&state, config, 32), native()[&(x, reps)][which], "{lookup}({reps}): x = {x}");
                assert_eq!(register(&state, config, 5), 0, "{lookup}({reps}): x = {x} faulted");
            }
            assert!(seen.iter().all(|&s| s), "{lookup}({reps}): every input");
            for seed in 0..2 {
                let Outcome::Returned(Some(packed)) = start(module, lookup, reps, options(seed)).run() else {
                    panic!("{lookup}({reps}) seed {seed}")
                };
                let (code, x, y) = ((packed >> 40) as u64, (packed >> 32 & 0xff) as u64, (packed & 0xffff_ffff) as u64);
                assert_eq!((code, y), (0, native()[&(x, reps)][which]), "{lookup}({reps}) seed {seed}: x = {x}");
            }
        }
    }
}

/// Counts by class (same, recoverable, irreducible, recomputed): of positions, and of word instances (one per
/// run of the applied function that journalled the position).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Tally {
    positions: [u64; 4],
    instances: [u64; 4],
    /// Positions present in only some runs.
    partial: u64,
    /// Irreducible positions whose value is the same in every run that has them: all they hold is
    /// which runs reached them (control history).
    control: u64,
    instructions: u64,
    recovered_instances: u64,
    max_instructions: u64,
    max_depth: u64,
    individually_recovered: u64,
}

impl Tally {
    fn add(&mut self, position: &ClassifiedPosition) {
        let class = match position.class {
            WordClass::Same => 0,
            WordClass::Recoverable => 1,
            WordClass::Irreducible => 2,
            WordClass::Recomputed => 3,
        };
        if let Some(chain) = &position.chain {
            if chain.recovered {
                self.instructions += chain.instructions * position.instances as u64;
                self.recovered_instances += position.instances as u64;
                self.max_instructions = self.max_instructions.max(chain.instructions);
                self.max_depth = self.max_depth.max(chain.depth);
            } else if chain.individually_recovered {
                self.individually_recovered += 1;
            }
        }
        self.positions[class] += 1;
        self.instances[class] += position.instances as u64;
        self.partial += u64::from(position.branches_present < position.branches_total);
        self.control += u64::from(position.class == WordClass::Irreducible && position.same_where_present);
    }

    fn total_positions(&self) -> u64 {
        self.positions.iter().sum()
    }

    fn total_instances(&self) -> u64 {
        self.instances.iter().sum()
    }
}

/// What one run journalled in its coherent regions, and how it classifies.
#[derive(Debug, Default)]
struct Summary {
    applies: u64,
    /// Runs of the applied function, one per value of its in fields.
    runs: u64,
    /// Steps over every run of every apply.
    steps: u64,
    /// Journal words over every run of every apply.
    words: u64,
    /// The longest run's journal of each apply, summed over applies: what a machine keeping each
    /// run's whole journal in superposition holds, in words.
    max_words: u64,
    /// By alignment (0 = A, 1 = B): everything.
    all: [Tally; 2],
    /// By alignment and record kind/word role.
    by_role: [BTreeMap<String, Tally>; 2],
    blockers: [BTreeMap<String, u64>; 2],
}

fn role_name(kind: Undo, role: WordRole) -> String {
    let role = match role {
        WordRole::CallParam(_) => "param".to_owned(),
        WordRole::CallSlot(_) => "slot".to_owned(),
        WordRole::JumpParam(_) => "param".to_owned(),
        other => format!("{other:?}"),
    };
    format!("{kind:?}/{role}")
}

fn summarize(measurement: &JournalMeasurement, classes: &[ApplyClassification]) -> Summary {
    let mut summary = Summary::default();
    for (apply, classified) in measurement.applies.iter().zip(classes) {
        summary.applies += 1;
        summary.runs += apply.branches.len() as u64;
        summary.steps += apply.branches.iter().map(|b| b.steps).sum::<u64>();
        summary.words += apply.branches.iter().map(|b| b.words as u64).sum::<u64>();
        summary.max_words += apply.branches.iter().map(|b| b.words as u64).max().unwrap_or(0);
        for (alignment, positions) in [&classified.site_count, &classified.call_path].into_iter().enumerate() {
            // Every word instance of every run's journal is in exactly one position.
            let instances: usize = positions.iter().map(|p| p.instances).sum();
            assert_eq!(instances, apply.branches.iter().map(|b| b.words).sum::<usize>(), "alignment {alignment}");
            for position in positions {
                if position.class == WordClass::Irreducible
                    && let Some(chain) = &position.chain
                {
                    for blocker in &chain.blockers {
                        *summary.blockers[alignment]
                            .entry(format!(
                                "{}/{}: {blocker}",
                                position.site.func.0,
                                role_name(position.kind, position.role)
                            ))
                            .or_default() += 1;
                    }
                }
                summary.all[alignment].add(position);
                summary.by_role[alignment].entry(role_name(position.kind, position.role)).or_default().add(position);
            }
        }
    }
    summary
}

fn assert_refinement(summaries: &[Summary; 4]) {
    for alignment in 0..2 {
        for mode in 2..4 {
            let (old, new) = (summaries[1].all[alignment], summaries[mode].all[alignment]);
            assert_eq!(old.positions[0..2], new.positions[0..2]);
            assert!(new.positions[2] <= old.positions[2]);
            assert_eq!(old.positions[2] + old.positions[3], new.positions[2] + new.positions[3]);
        }
        let (copy, recompute) = (summaries[0].all[alignment], summaries[1].all[alignment]);
        for counts in [(copy.positions, recompute.positions), (copy.instances, recompute.instances)] {
            assert_eq!(counts.0[0..2], counts.1[0..2], "same and copy witnesses retain priority");
            assert_eq!(counts.0[2], counts.1[2] + counts.1[3], "only irreducible words can become recomputed");
        }
    }
}

fn summaries(measurement: &JournalMeasurement, chains: bool) -> [Summary; 4] {
    let deep = if chains { classify_with_chains(measurement, false) } else { classify_with_recompute(measurement) };
    let tape = if chains { classify_with_chains(measurement, true) } else { classify_with_recompute(measurement) };
    [
        summarize(measurement, &classify(measurement)),
        summarize(measurement, &classify_with_recompute(measurement)),
        summarize(measurement, &deep),
        summarize(measurement, &tape),
    ]
}

// Names are resolved from measured function/slot IDs, not inferred from C source.
fn name_blockers(module: &ValidModule, summaries: &mut [Summary; 4]) {
    for summary in summaries {
        for blockers in &mut summary.blockers {
            *blockers = std::mem::take(blockers)
                .into_iter()
                .map(|(label, count)| {
                    let (root, reason) = label.split_once('/').expect("root function/role");
                    let func: usize = root.parse().expect("function ID");
                    let mut label = format!("{}/{}", module.functions[func].name, reason);
                    if let Some((prefix, origin)) = label.split_once("missing-origin f") {
                        let (func, slot) = origin.split_once(" slot").expect("origin IDs");
                        let func: usize = func.parse().expect("origin function");
                        let slot: usize = slot.parse().expect("origin slot");
                        label = format!(
                            "{prefix}missing-origin @{}/%{}",
                            module.functions[func].name, module.functions[func].slot_names[slot]
                        );
                    }
                    (label, count)
                })
                .collect();
        }
    }
}

const MODES: [&str; 4] = ["", "recompute-", "chain-", "tape-"];

const ALIGNMENTS: [&str; 2] = ["A", "B"];

fn percent(part: u64, whole: u64) -> String {
    if whole == 0 { "-".to_owned() } else { format!("{:.1}", 100.0 * part as f64 / whole as f64) }
}

/// One line per alignment: the headline columns of the README's first table.
fn print_summary(mode: &str, group: &str, label: &str, summary: &Summary) {
    for (alignment, tally) in summary.all.iter().enumerate() {
        println!(
            "table\t{mode}workload\t{group}\t{label}\t{}\t{}\t{}\t{:.1}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            ALIGNMENTS[alignment],
            summary.applies,
            summary.runs,
            summary.steps as f64 / summary.runs.max(1) as f64,
            summary.max_words,
            tally.total_positions(),
            tally.positions[0],
            tally.positions[1],
            tally.positions[2],
            tally.partial,
            tally.control,
            percent(tally.instances[2], tally.total_instances()),
            percent(tally.positions[2], summary.max_words),
            percent(tally.instances[0], tally.total_instances()),
            percent(tally.instances[0] + tally.instances[1], tally.total_instances()),
            tally.positions[3],
            percent(tally.instances[3], tally.total_instances()),
        );
        if mode == "chain-" || mode == "tape-" {
            println!(
                "table\t{mode}time\t{group}\t{label}\t{}\t{}\t{}\t{:.3}\t{}\t{}\t{}\t{:.6}",
                ALIGNMENTS[alignment],
                tally.instructions,
                tally.recovered_instances,
                tally.instructions as f64 / tally.recovered_instances.max(1) as f64,
                tally.max_instructions,
                tally.max_depth,
                tally.individually_recovered,
                tally.instructions as f64 / summary.runs.max(1) as f64
            );
            for (blocker, count) in &summary.blockers[alignment] {
                println!("table\t{mode}blocker\t{group}\t{label}\t{}\t{count}\t{blocker}", ALIGNMENTS[alignment]);
            }
        }
    }
}

fn print_header() {
    println!(
        "table\tworkload\tgroup\tworkload\talignment\tapplies\truns\tsteps/run\tmax words/run\tpositions\t\
         same\trecoverable\tirreducible\tpartial\tirreducible, control only\tirreducible % of words\tirreducible positions % of max \
         words/run\tsame % of words\tsame+recoverable % of words\trecomputed\trecomputed % of words"
    );
}

fn print_roles(mode: &str, group: &str, roles: &[BTreeMap<String, Tally>; 2]) {
    println!(
        "table\trole\tgroup\talignment\tkind/word\tinstances\tsame %\trecoverable %\tirreducible %\tpositions\t\
         irreducible positions\tirreducible positions, control only\trecomputed positions\trecomputed %"
    );
    for (alignment, by_role) in roles.iter().enumerate() {
        for (role, tally) in by_role {
            let total = tally.total_instances();
            println!(
                "table\t{mode}role\t{group}\t{}\t{role}\t{total}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                ALIGNMENTS[alignment],
                percent(tally.instances[0], total),
                percent(tally.instances[1], total),
                percent(tally.instances[2], total),
                tally.total_positions(),
                tally.positions[2],
                tally.control,
                tally.positions[3],
                percent(tally.instances[3], total),
            );
        }
    }
}

fn merge_roles(into: &mut [BTreeMap<String, Tally>; 2], from: &[BTreeMap<String, Tally>; 2]) {
    for (into, from) in into.iter_mut().zip(from) {
        for (role, tally) in from {
            let entry = into.entry(role.clone()).or_default();
            for class in 0..4 {
                entry.positions[class] += tally.positions[class];
                entry.instances[class] += tally.instances[class];
            }
            entry.partial += tally.partial;
            entry.control += tally.control;
        }
    }
}

/// The least-squares slope of `ys` against `xs`.
fn slope(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len() as f64;
    let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
    let covariance: f64 = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let variance: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
    covariance / variance
}

fn print_lookup_tables(runs: &BTreeMap<(&str, u64), LookupRun>, modes: std::ops::Range<usize>) {
    print_header();
    for mode_index in modes {
        let mode = MODES[mode_index];
        let mut roles: [BTreeMap<String, Tally>; 2] = Default::default();
        let mut slopes = Vec::new();
        for lookup in LOOKUPS {
            let name = format!("coherent_{lookup}");
            let mut steps = Vec::new();
            let mut max_words = Vec::new();
            let mut time: [Vec<f64>; 2] = Default::default();
            let mut irreducible: [Vec<f64>; 2] = Default::default();
            let mut by_role: [BTreeMap<String, Vec<f64>>; 2] = Default::default();
            for (point, reps) in REPS.into_iter().enumerate() {
                let summary = &runs[&(lookup, reps)].summaries[mode_index];
                assert_eq!((summary.applies, summary.runs), (1, INPUTS as u64), "{name}({reps})");
                print_summary(mode, "lookups", &format!("{lookup} reps={reps}"), summary);
                merge_roles(&mut roles, &summary.by_role);
                steps.push(summary.steps as f64 / summary.runs as f64);
                max_words.push(summary.max_words as f64);
                for alignment in 0..2 {
                    time[alignment].push(summary.all[alignment].instructions as f64 / summary.runs as f64);
                    irreducible[alignment].push(summary.all[alignment].positions[2] as f64);
                    for (role, tally) in &summary.by_role[alignment] {
                        let series = by_role[alignment].entry(role.clone()).or_insert_with(|| vec![0.0; REPS.len()]);
                        series[point] = tally.positions[2] as f64;
                    }
                }
            }
            for alignment in 0..2 {
                if mode_index >= 2 {
                    println!(
                        "table\t{mode}time-slope\t{lookup}\t{}\t{:.6}",
                        ALIGNMENTS[alignment],
                        slope(&steps, &time[alignment])
                    );
                }
                let roles: Vec<String> = by_role[alignment]
                    .iter()
                    .map(|(role, series)| format!("{role}={:.3}", slope(&steps, series)))
                    .collect();
                slopes.push(format!(
                    "table\t{mode}slope\t{lookup}\t{}\t{:.3}\t{:.3}\t{}",
                    ALIGNMENTS[alignment],
                    slope(&steps, &max_words),
                    slope(&steps, &irreducible[alignment]),
                    roles.join(" "),
                ));
            }
        }
        print_roles(mode, "lookups", &roles);
        println!(
            "table\tslope\tworkload\talignment\tmax words per step\tirreducible positions per step\t\
         irreducible positions per step, by kind/word"
        );
        for line in slopes {
            println!("{line}");
        }
    }
}

/// The lookups at every repetition count: the per-workload table, the per-kind table, and slopes of journal words
/// and irreducible positions against steps per value of the register.
#[test]
fn journal_content_of_the_lookups() {
    print_lookup_tables(lookup_runs(), 0..2);
}

#[test]
#[ignore = "unbounded chains and their time price; run with --include-ignored"]
fn journal_content_of_chains() {
    let runs = LOOKUPS
        .into_iter()
        .flat_map(|lookup| REPS.map(|reps| (lookup, reps)))
        .map(|(lookup, reps)| ((lookup, reps), lookup_run(lookup, reps, true)))
        .collect();
    print_lookup_tables(&runs, 2..4);
}

/// Runs `name(args)` to the end with the measurement on and raw records kept, every step budget unbounded. Region
/// faults are allowed: a device example that reads its fault register runs on (`fault.bn`), as in the marker form.
fn measure_run(module: &ValidModule, name: &str, args: &[u64]) -> JournalMeasurement {
    let options = Options { budget: None, allow_region_faults: true, ..options(0) };
    let mut executor =
        Executor::new(module, entry(module, name), args, options).unwrap_or_else(|e| panic!("@{name}: {e}"));
    executor.measure_journal_content(true);
    let outcome = executor.run();
    assert!(matches!(outcome, Outcome::Returned(_)), "@{name}{args:?}: {outcome:?}");
    executor.take_journal_measurement().unwrap_or_else(|| panic!("@{name}: the measurement is on"))
}

/// Every program of these tests that applies ordinary code with `bq_apply` besides the lookups, and the
/// hand-written device examples that apply (`handles_journal/workloads.rs`): each run's applies, classified in the
/// four modes, refinement asserted, the per-workload and per-kind tables printed. Minutes: the musl-linked programs
/// are linked first.
#[test]
#[ignore = "the full measurement: minutes, and musl is built and linked; run it with --include-ignored"]
fn journal_content_of_everything_else_that_runs_coherently() {
    print_header();
    let mut roles: [[BTreeMap<String, Tally>; 2]; 4] = Default::default();
    let mut runs = 0;
    for program in &workloads::programs() {
        for (name, args) in &program.runs {
            let measurement = measure_run(&program.module, name, args);
            let mut summaries = summaries(&measurement, true);
            name_blockers(&program.module, &mut summaries);
            assert_refinement(&summaries);
            for (mode_index, summary) in summaries.iter().enumerate() {
                assert!(summary.applies > 0, "{} @{name}: an apply", program.name);
                print_summary(MODES[mode_index], program.group, &format!("{} {name}", program.name), summary);
                merge_roles(&mut roles[mode_index], &summary.by_role);
            }
            runs += 1;
        }
    }
    for (mode, roles) in MODES.iter().zip(&roles) {
        print_roles(mode, "rest", roles);
    }
    println!("table\truns\t{runs}");
}
