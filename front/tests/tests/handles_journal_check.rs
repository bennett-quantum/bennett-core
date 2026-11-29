//! Sensitivity check for JC-1 (use sets for live-source intersection) on the workloads of the handle interface's
//! journal-content measurement: the lookups (`front/tests/handles/lookups.c`) and everything else that applies
//! (`handles_journal/workloads.rs`). The marker form's check (`journal_check.rs`) ran the same classification over
//! the old form's programs.

use bennett_exec::{Executor, Options, Outcome, WordWitness, classify};
use bennett_front_tests::{entry, options, root};
use bennett_ir::ValidModule;

#[path = "handles_journal/workloads.rs"]
mod workloads;

/// The lookups of `lookups.c` and the repetition counts they are measured at.
const LOOKUPS: [&str; 4] = ["jc_binary_search", "jc_hash_lookup", "jc_btree_lookup", "jc_write_lookup"];
const REPS: [u64; 4] = [1, 2, 4, 8];

/// Every 8-bit input: the runs of one lookup's `apply`.
const INPUTS: usize = 256;

fn lookups() -> ValidModule {
    workloads::compile(&root().join("front/tests/handles/lookups.c"), "handles_journal_check_lookups", &[])
}

fn check(module: &ValidModule, name: &str, args: &[u64]) -> usize {
    let options = Options { budget: None, allow_region_faults: true, ..options(0) };
    let mut executor = Executor::new(module, entry(module, name), args, options).expect("starts");
    executor.measure_journal_content(true);
    assert!(matches!(executor.run(), Outcome::Returned(_)), "@{name}{args:?}");
    let mut measurement = executor.take_journal_measurement().expect("on");
    assert!(!measurement.applies.is_empty(), "@{name}{args:?}: an apply");
    let before = classify(&measurement);
    // Canonicalize the observer's *copied* metadata; neither executor nor classifier is changed.
    let mut unsorted = 0;
    for word in measurement
        .applies
        .iter_mut()
        .flat_map(|a| &mut a.branches)
        .flat_map(|b| &mut b.entries)
        .flat_map(|r| &mut r.words)
    {
        if let WordWitness::LiveCopy(sources) = &mut word.witness {
            unsorted += usize::from(sources.windows(2).any(|pair| pair[0] > pair[1]));
            sources.sort_unstable();
            sources.dedup();
        }
    }
    let after = classify(&measurement);
    let mut changes = 0;
    for (apply, (before, after)) in before.iter().zip(&after).enumerate() {
        for (alignment, (old, new)) in
            [(&before.site_count, &after.site_count), (&before.call_path, &after.call_path)].into_iter().enumerate()
        {
            for (old, new) in old.iter().zip(new) {
                if old != new {
                    println!("changed {name}{args:?} apply={apply} alignment={alignment} {old:?} -> {:?}", new.class);
                    changes += 1;
                }
            }
        }
    }
    println!("checked {name}{args:?}: unsorted={unsorted}, changed={changes}");
    changes
}

#[test]
#[ignore = "full workload sensitivity check; minutes and musl linked, run single-threaded with --nocapture"]
fn canonical_live_source_sets_on_published_workloads() {
    let mut changed = 0;
    let mut runs = 0;
    let module = lookups();
    for lookup in LOOKUPS {
        for reps in REPS {
            changed += check(&module, &format!("superposed_{lookup}"), &[0, reps]);
            runs += 1;
        }
    }
    for program in workloads::programs() {
        println!("program {} {}", program.group, program.name);
        for (name, args) in &program.runs {
            changed += check(&program.module, name, args);
            runs += 1;
        }
    }
    println!("total runs={runs}, changed aligned positions={changed} (A+B)");
}

/// The README's max-journal-words/step slope for the B-tree (once printed as 1.28; 1.2746 rounds to 1.27), from the
/// handle form's lookups. Recompute from exact aggregate step counts, then round once, to check that displayed number.
#[test]
fn documented_btree_slope_uses_full_precision_before_rounding() {
    let module = lookups();
    let mut points = Vec::new();
    for reps in REPS {
        let mut executor = Executor::new(&module, entry(&module, "superposed_jc_btree_lookup"), &[0, reps], options(0))
            .expect("starts");
        executor.measure_journal_content(false);
        assert!(matches!(executor.run(), Outcome::Returned(_)));
        let measurement = executor.take_journal_measurement().expect("on");
        let [apply] = &measurement.applies[..] else { panic!("one apply") };
        let runs = &apply.branches;
        assert_eq!(runs.len(), INPUTS);
        let total_steps = runs.iter().map(|b| b.steps).sum::<u64>();
        let max_words = runs.iter().map(|b| b.words).max().expect("runs");
        println!("B-tree reps={reps}: total_steps={total_steps}, runs={INPUTS}, max_words={max_words}");
        points.push((total_steps as f64 / INPUTS as f64, max_words as f64));
    }
    // Uncentred least squares, independent of the measurement's centred implementation.
    let n = points.len() as f64;
    let sx = points.iter().map(|p| p.0).sum::<f64>();
    let sy = points.iter().map(|p| p.1).sum::<f64>();
    let sxx = points.iter().map(|p| p.0 * p.0).sum::<f64>();
    let sxy = points.iter().map(|p| p.0 * p.1).sum::<f64>();
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    println!("B-tree slope={slope:.12}");
    let published = include_str!("../../../experiments/journal-content/README.md")
        .lines()
        .find(|line| line.starts_with("| B-tree |") && line.split('|').count() == 9)
        .expect("B-tree slope row")
        .split('|')
        .nth(2)
        .expect("max words/step")
        .trim();
    assert_eq!(format!("{slope:.2}"), published, "README's displayed B-tree max words/step");
}
