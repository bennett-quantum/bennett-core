//! Integer vector reductions (`front/src/Passes.h`, `scalariseSealed`): C whose loops clang `-O2`'s vectorisers turn into a vector
//! accumulator ended by `llvm.vector.reduce.*` gives the native results, at `-O0` and at `-O2` with the vectorisers
//! on, as clang's default `-O2` compiles (the SQLite amalgamation's checksum is the first such loop met).
use bennett_exec::Outcome;
use bennett_front_tests::{CLANG_FLAGS, c_dir, clang, lower, native_build, out_dir, run};
use std::process::Command;

/// clang's default `-O2`, with its vectorisers, and the tests' debug and name options.
const VECTORISED_O2: &[&str] = &["-O2", "-gline-tables-only", "-fno-discard-value-names"];

/// The reductions the loops of `vector_reductions.c` become at `-O2`, each of which must be in the input.
const REDUCTIONS: [&str; 7] = ["add", "xor", "and", "or", "mul", "smax", "umin"];

/// `(seed, count)` pairs: counts below, at and above the vector width, odd ones for the remainder loop, and the
/// array's capacity.
const INPUTS: [(u64, u64); 9] =
    [(1, 0), (2, 1), (3, 3), (4, 4), (5, 5), (6, 17), (7, 64), (0x9e37_79b9_7f4a_7c15, 299), (u64::MAX, 300)];

fn native_results() -> Vec<u64> {
    let source = c_dir().join("vector_reductions.c");
    let executable = native_build(&source, "vector_reductions", &["-DNATIVE"]);
    let args: Vec<String> = INPUTS.iter().flat_map(|(seed, count)| [seed.to_string(), count.to_string()]).collect();
    let output = Command::new(&executable).args(&args).output().unwrap_or_else(|e| panic!("{executable:?}: {e}"));
    assert!(output.status.success(), "the native build failed: {output:?}");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.parse().unwrap_or_else(|e| panic!("native output {line:?}: {e}")))
        .collect()
}

/// The `-O2` input carries every reduction, so the test cannot pass by clang no longer vectorising.
#[test]
fn the_vectorised_input_has_every_reduction() {
    let source = c_dir().join("vector_reductions.c");
    let text = out_dir().join("vector_reductions.vectorised.ll");
    let compiled = Command::new(clang())
        .args(VECTORISED_O2)
        .args(["-S", "-emit-llvm"])
        .arg(&source)
        .arg("-o")
        .arg(&text)
        .output()
        .unwrap_or_else(|e| panic!("clang: {e}"));
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let text = std::fs::read_to_string(&text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
    for kind in REDUCTIONS {
        assert!(text.contains(&format!("@llvm.vector.reduce.{kind}.")), "no llvm.vector.reduce.{kind} in the input");
    }
    assert!(
        text.contains("insertelement <4 x i32>"),
        "the checksum's accumulator is no longer seeded by insertelement"
    );
}

#[test]
fn vector_reductions_give_the_native_results() {
    let native = native_results();
    assert_eq!(native.len(), INPUTS.len());
    let source = c_dir().join("vector_reductions.c");
    for (level, flags) in [("O0", CLANG_FLAGS), ("O2", VECTORISED_O2)] {
        let name = format!("vector_reductions.{level}");
        let module = lower(&source, &name, flags, &[]);
        for (&(seed, count), &expected) in INPUTS.iter().zip(&native) {
            let outcome = run(&module, "entry", &[seed, count], 0);
            assert_eq!(outcome, Outcome::Returned(Some(u128::from(expected))), "{name}: entry({seed}, {count})");
        }
    }
}
