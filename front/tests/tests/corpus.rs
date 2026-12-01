//! Ordinary scalar C functions (`front/tests/c/corpus.c`), lowered by bennett-front and checked on every
//! 8-bit input against the natively compiled function. This is evidence, not proof: a native build is a second
//! implementation of the same C, not a specification.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use bennett_exec::Outcome;
use bennett_front_tests::{CLANG_FLAGS, c_dir, corpus_names, lower, native_results, run};
use bennett_ir::{Fault, ValidModule};

/// Every 8-bit input.
const INPUTS: u64 = 256;

fn corpus() -> &'static ValidModule {
    static MODULE: OnceLock<ValidModule> = OnceLock::new();
    MODULE.get_or_init(|| lower(&c_dir().join("corpus.c"), "corpus", CLANG_FLAGS, &[]))
}

/// Each function's device result on every input: `Ok(value)` as an unsigned 32-bit value, or the fault.
fn device_results() -> &'static BTreeMap<String, Vec<Result<u64, Fault>>> {
    static RESULTS: OnceLock<BTreeMap<String, Vec<Result<u64, Fault>>>> = OnceLock::new();
    RESULTS.get_or_init(|| {
        let module = corpus();
        corpus_names()
            .into_iter()
            .map(|name| {
                let results = (0..INPUTS)
                    .map(|x| match run(module, &name, &[x], 0) {
                        Outcome::Returned(Some(value)) => Ok(value as u64),
                        Outcome::Faulted(fault) => Err(fault),
                        other => panic!("@{name}({x}): {other:?}"),
                    })
                    .collect();
                (name, results)
            })
            .collect()
    })
}

/// The only faults the corpus may have: division by zero, at 0, in the two dividing functions.
fn expected_fault(name: &str, x: u64) -> Option<Fault> {
    (name.ends_with("divide") && x == 0).then_some(Fault::DivideByZero)
}

#[test]
fn every_function_agrees_with_the_native_build_on_every_input() {
    let names = corpus_names();
    assert!(names.len() >= 15, "the corpus is listed: {names:?}");
    let mut compared = 0;
    for (name, results) in device_results() {
        for (x, result) in results.iter().enumerate() {
            assert_eq!(result.err(), expected_fault(name, x as u64), "@{name}({x})");
        }
        let inputs: Vec<u64> = (0..INPUTS).filter(|&x| results[x as usize].is_ok()).collect();
        let native = native_results(name, &inputs);
        assert_eq!(native.len(), inputs.len(), "{name}: native results");
        for (&x, expected) in inputs.iter().zip(native) {
            assert_eq!(results[x as usize], Ok(expected), "@{name}({x}) against the native build");
            compared += 1;
        }
    }
    assert_eq!(compared, names.len() as u64 * INPUTS - 2, "every input of every function but the two faults");
}
