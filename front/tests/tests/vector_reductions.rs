//! Vector reductions (`front/src/lowering/Reductions.h`): C whose loops clang `-O2`'s vectorisers turn into a vector
//! accumulator ended by `llvm.vector.reduce.*`, and the `__builtin_reduce_*` builtins at 3, 5 and 7 lanes of 8- to
//! 64-bit integers and of floating-point values, give the native results, at `-O0` and at `-O2` with the
//! vectorisers on, as clang's default `-O2` compiles (the SQLite amalgamation's checksum is the first such loop met);
//! so do `fmaximum` and `fminimum` from LLVM IR, with NaNs and signed zeros. A floating-point runtime's reductions
//! are expanded too: an integer one gives the native result, a floating-point one is refused by name.
use bennett_exec::Outcome;
use bennett_front_tests::{CLANG_FLAGS, c_dir, clang, lower, lower_text, native_build, out_dir, run};
use std::process::Command;

/// clang's default `-O2`, with its vectorisers, and the tests' debug and name options.
const VECTORISED_O2: &[&str] = &["-O2", "-gline-tables-only", "-fno-discard-value-names"];

/// Reductions `vector_reductions.c` becomes at `-O2`, each of which must be in the input: every integer kind, at
/// 3, 5 and 7 lanes among them, and every floating-point kind clang writes from C, ordered and with `reassoc`.
const REDUCTIONS: [&str; 18] = [
    "call i32 @llvm.vector.reduce.add.v4i32(",
    "call i8 @llvm.vector.reduce.add.v3i8(",
    "call i16 @llvm.vector.reduce.mul.v5i16(",
    "call i64 @llvm.vector.reduce.and.v7i64(",
    "call i32 @llvm.vector.reduce.or.v3i32(",
    "call i8 @llvm.vector.reduce.xor.v7i8(",
    "call i64 @llvm.vector.reduce.smax.v5i64(",
    "call i16 @llvm.vector.reduce.smin.v7i16(",
    "call i8 @llvm.vector.reduce.umax.v5i8(",
    "call i32 @llvm.vector.reduce.umin.v7i32(",
    "call float @llvm.vector.reduce.fmax.v3f32(",
    "call double @llvm.vector.reduce.fmin.v7f64(",
    "call float @llvm.vector.reduce.fadd.v4f32(",
    "call reassoc float @llvm.vector.reduce.fadd.v4f32(",
    "call double @llvm.vector.reduce.fmul.v2f64(",
    "call reassoc double @llvm.vector.reduce.fmul.v2f64(",
    "call float @llvm.vector.reduce.fmax.v4f32(",
    "call double @llvm.vector.reduce.fmax.v5f64(",
];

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
    for call in REDUCTIONS {
        assert!(text.contains(call), "no `{call}` in the input");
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

/// Bits of doubles: 1, 2, 3, a quiet NaN, +0, -0, -infinity.
const ONE: u64 = 0x3ff0_0000_0000_0000;
const TWO: u64 = 0x4000_0000_0000_0000;
const THREE: u64 = 0x4008_0000_0000_0000;
const NAN: u64 = 0x7ff8_0000_0000_0000;
const PLUS_ZERO: u64 = 0;
const MINUS_ZERO: u64 = 0x8000_0000_0000_0000;
const MINUS_INFINITY: u64 = 0xfff0_0000_0000_0000;

/// `fmaximum` and `fminimum` over `<3 x double>` from LLVM IR: a NaN in any lane propagates, -0 is below +0.
#[test]
fn fmaximum_and_fminimum_give_the_native_results() {
    let triples: [[u64; 3]; 7] = [
        [ONE, TWO, THREE],
        [NAN, ONE, TWO],
        [ONE, NAN, TWO],
        [ONE, TWO, NAN],
        [MINUS_ZERO, PLUS_ZERO, MINUS_INFINITY],
        [PLUS_ZERO, MINUS_ZERO, MINUS_ZERO],
        [MINUS_INFINITY, THREE, MINUS_ZERO],
    ];
    let source = c_dir().join("vector_reductions_nan.ll");
    let driver = c_dir().join("vector_reductions_nan.c");
    let driver = driver.to_str().expect("a UTF-8 path");
    let executable = native_build(&source, "vector_reductions_nan", &["-Wno-override-module", driver]);
    let args: Vec<String> = triples.iter().flatten().map(u64::to_string).collect();
    let output = Command::new(&executable).args(&args).output().unwrap_or_else(|e| panic!("{executable:?}: {e}"));
    assert!(output.status.success(), "the native build failed: {output:?}");
    let native: Vec<u64> =
        String::from_utf8_lossy(&output.stdout).lines().map(|l| l.parse().expect("a number")).collect();
    assert_eq!(native.len(), triples.len());
    for (level, flags) in [("O0", CLANG_FLAGS), ("O2", VECTORISED_O2)] {
        let name = format!("vector_reductions_nan.{level}");
        let module = lower(&source, &name, flags, &[]);
        for (triple, &expected) in triples.iter().zip(&native) {
            let outcome = run(&module, "entry", triple, 0);
            assert_eq!(outcome, Outcome::Returned(Some(u128::from(expected))), "{name}: entry{triple:x?}");
        }
    }
}

/// A floating-point runtime given with `--float-runtime` whose `__nesf2` uses a four-lane integer reduction: the
/// front expands the reductions the runtime brings, and `a != b` gives the native result.
#[test]
fn a_runtimes_own_reductions_are_expanded() {
    let runtime = runtime_at_o2("vector_reductions_runtime", "call i32 @llvm.vector.reduce.add.v4i32(");
    // 1 and 2, 1 and 1, a NaN twice, +0 and -0, 1.5 and -1.5.
    let pairs: [[u64; 2]; 5] = [
        [0x3f80_0000, 0x4000_0000],
        [0x3f80_0000, 0x3f80_0000],
        [0x7fc0_0000, 0x7fc0_0000],
        [0, 0x8000_0000],
        [0x3fc0_0000, 0xbfc0_0000],
    ];
    let source = c_dir().join("vector_reductions_caller.c");
    let executable = native_build(&source, "vector_reductions_caller", &["-DNATIVE"]);
    let args: Vec<String> = pairs.iter().flatten().map(u64::to_string).collect();
    let output = Command::new(&executable).args(&args).output().unwrap_or_else(|e| panic!("{executable:?}: {e}"));
    assert!(output.status.success(), "the native build failed: {output:?}");
    let native: Vec<u128> =
        String::from_utf8_lossy(&output.stdout).lines().map(|l| l.parse().expect("a number")).collect();
    assert_eq!(native, [1, 0, 1, 0, 1]);
    let runtime = runtime.to_str().expect("a UTF-8 path");
    for (level, flags) in [("O0", CLANG_FLAGS), ("O2", VECTORISED_O2)] {
        let name = format!("vector_reductions_caller.{level}");
        let module = lower(&source, &name, flags, &["--float-runtime", runtime]);
        for (pair, &expected) in pairs.iter().zip(&native) {
            let outcome = run(&module, "entry", pair, 0);
            assert_eq!(outcome, Outcome::Returned(Some(expected)), "{name}: entry{pair:x?}");
        }
    }
}

/// A floating-point runtime's floating-point reductions: the maximum of two floats from C at `-O2`
/// (`llvm.vector.reduce.fmax.v2f32`) and an ordered sum over `<2 x float>` from LLVM IR are expanded as the
/// program's are, and the runtime's own lowering then refuses the floating-point operation the expansion leaves by
/// name, as it refuses any in a runtime, for the program at `-O0` and at `-O2`. Before, the front crashed on the
/// maximum and refused the sum as a reduction over a vector of scalable length.
#[test]
fn a_runtimes_floating_point_reductions_are_refused_by_name() {
    let maximum = runtime_at_o2("vector_reductions_runtime_fmax", "call float @llvm.vector.reduce.fmax.v2f32(");
    let sum = c_dir().join("vector_reductions_runtime_fadd.ll");
    let source = c_dir().join("vector_reductions_caller.c");
    for (kind, runtime, routine) in [("fmax", maximum, "@fmaxf"), ("fadd", sum, "@__addsf3")] {
        let runtime = runtime.to_str().expect("a UTF-8 path");
        for (level, flags) in [("O0", CLANG_FLAGS), ("O2", VECTORISED_O2)] {
            let name = format!("vector_reductions_caller_{kind}.{level}");
            let refusal = lower_text(&source, &name, flags, &["--float-runtime", runtime])
                .expect_err("a floating-point operation in the runtime is refused");
            let expected = format!(
                "not handled yet: an operation in the floating-point runtime that needs {routine} (the runtime must \
                 be integer code)"
            );
            assert!(refusal.contains(&expected), "{name}: {refusal}");
        }
    }
}

/// `{name}.c` of the C tests compiled at clang's `-O2` to LLVM text, which must contain `call`: a runtime for
/// `--float-runtime`.
fn runtime_at_o2(name: &str, call: &str) -> std::path::PathBuf {
    let runtime = out_dir().join(format!("{name}.ll"));
    let compiled = Command::new(clang())
        .args(["-O2", "-S", "-emit-llvm"])
        .arg(c_dir().join(format!("{name}.c")))
        .arg("-o")
        .arg(&runtime)
        .output()
        .unwrap_or_else(|e| panic!("clang: {e}"));
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let text = std::fs::read_to_string(&runtime).unwrap_or_else(|e| panic!("{runtime:?}: {e}"));
    assert!(text.contains(call), "{name}: the runtime has no reduction");
    runtime
}
