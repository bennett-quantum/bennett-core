//! Which modules the old layer's classification runs on (`front/src/HandleProgram.h`, `runsQubitClassification`):
//! `bennett-front` skips it for a module from `bennett-cc` that uses no marker, and runs it as before for every
//! module that uses one, from `bennett-cc` or not, and for every input without the mark, whatever runtime the front
//! links into it. The check against mixing the two interfaces runs before that choice, so a program that mixes them
//! is refused whatever it is linked from. `--report-classification` says which way the front went. Each case at
//! `-O0` and `-O2`.
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, clang, float_runtime, front, out_dir, write_c};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
/// The status of a refusal of input that breaks a rule (`misuse`), as `front/src/Diagnostic.h` gives it.
const REFUSED: i32 = 2;
/// The status of a refusal of a program the front does not build yet (`notHandled`).
const NOT_BUILT: i32 = 3;

fn output(command: &mut Command) -> Output {
    command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"))
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `bennett-cc` on `source`: `<name>.cc.bc`; the unit must pass.
fn driver_on(source: &Path, name: &str, flags: &[&str]) -> PathBuf {
    let compiled = out_dir().join(format!("{name}.cc.bc"));
    let _ = std::fs::remove_file(&compiled);
    let result =
        output(Command::new(front().with_file_name("bennett-cc")).args(flags).arg("-o").arg(&compiled).arg(source));
    assert!(result.status.success(), "{name}: {}", stderr(&result));
    compiled
}

/// `bennett-front` on `input` with `extra` options, saying which way the classification went.
fn front_with(input: &Path, name: &str, extra: &[&str]) -> Output {
    output(
        Command::new(front())
            .arg(input)
            .arg("-o")
            .arg(out_dir().join(format!("{name}.bn")))
            .args(["--region-budget=64", "--stack-bytes=4096", "--report-classification"])
            .args(extra),
    )
}

fn front_of(input: &Path, name: &str) -> Output {
    front_with(input, name, &[])
}

/// The marker program of the variadic case: a variadic argument that depends on a qubit, which only the
/// classification refuses (`Classify.h`, `refuseQubitArgumentsLoweredAway`), and a `double` operation, so that the
/// front links its floating-point runtime.
const MARKER_VARIADIC: &str = "void bennett_h(_Bool *qubit);\n\
     __attribute__((noinline)) unsigned first(unsigned x, ...) {\n\
     \x20 __builtin_va_list list; __builtin_va_start(list, x);\n\
     \x20 unsigned y = __builtin_va_arg(list, unsigned); __builtin_va_end(list); return x + y;\n\
     }\n\
     int main(void) { volatile double d = 1.5; d = d * 3.0; _Bool q = 0; bennett_h(&q);\n\
     \x20 return (int)first(2, q) + (int)d; }\n";
const VARIADIC_REFUSAL: &str =
    "a call with a variadic argument, which the front passes in memory, that depends on a qubit";

fn assert_refused(result: &Output, status: i32, expected: &str, context: &str) {
    let text = stderr(result);
    assert_eq!(result.status.code(), Some(status), "{context}: {text}");
    assert!(text.contains(expected), "{context}: expected `{expected}` in: {text}");
}

/// A marker program passes `bennett-cc` and so carries its mark; the classification still runs on it, and refuses
/// the variadic argument; skipping it for every marked module would translate the call as ordinary.
#[test]
fn a_marker_program_from_the_driver_is_still_classified() {
    let source = write_c("classified_marker_variadic", MARKER_VARIADIC);
    for (level, flags) in LEVELS {
        let name = format!("classified_marker_variadic.{level}");
        let bitcode = driver_on(&source, &name, flags);
        let result = front_of(&bitcode, &name);
        assert_refused(&result, NOT_BUILT, VARIADIC_REFUSAL, &name);
        assert!(stderr(&result).contains("classification: runs\n"), "{name}: {}", stderr(&result));
    }
}

/// A program of the handle interface from `bennett-cc` skips the classification, so that its cost (minutes on Grover
/// over SQLite) cannot come back unseen.
#[test]
fn a_handle_program_from_the_driver_skips_the_classification() {
    let source = write_c(
        "classified_handles_only",
        "#include \"bq.h\"\nint main(void) { bq_reg r = bq_alloc(1); bq_x(r, 0); int v = (int)bq_measure(r, 0, 1);\n\
         \x20 bq_free(r); volatile double d = 2.5; return v + (int)(d * 2.0); }\n",
    );
    for (level, flags) in LEVELS {
        let name = format!("classified_handles_only.{level}");
        let bitcode = driver_on(&source, &name, flags);
        let result = front_of(&bitcode, &name);
        assert!(result.status.success(), "{name}: {}", stderr(&result));
        assert_eq!(stderr(&result), "classification: skipped\n", "{name}");
    }
}

/// The mark is read on the input as given, before the front links its runtimes: a floating-point runtime whose
/// every function carries the mark (here the stock runtime, compiled through `bennett-cc`, linked with a unit from
/// `bennett-cc`) does not let an input compiled by clang alone, with no marker and a `double` operation that links
/// the runtime, skip the classification.
#[test]
fn a_marked_runtime_does_not_mark_the_input() {
    let unit = write_c("classified_runtime_unit", "int classified_runtime_unit(void) { return 0; }\n");
    let marked_unit = driver_on(&unit, "classified_runtime_unit", CLANG_FLAGS);
    let runtime = out_dir().join("classified_marked_runtime.bc");
    let link = output(Command::new("llvm-link-18").arg(float_runtime()).arg(&marked_unit).arg("-o").arg(&runtime));
    assert!(link.status.success(), "{}", stderr(&link));
    let text = output(Command::new("llvm-dis-18").arg(&runtime).arg("-o").arg("-"));
    let text = String::from_utf8_lossy(&text.stdout);
    let definitions: Vec<&str> = text.lines().filter(|line| line.starts_with("define ")).collect();
    assert!(
        !definitions.is_empty() && definitions.iter().all(|line| line.contains(" !bennett.cc !")),
        "every function of the runtime carries the mark"
    );
    let source = write_c(
        "classified_unmarked_double",
        "double sum(double a, double b) { return a + b; }\n\
         int main(void) { volatile double a = 1.5, b = 2.0; return (int)sum(a, b); }\n",
    );
    let runtime = runtime.to_str().expect("a UTF-8 path").to_owned();
    for (level, flags) in LEVELS {
        let name = format!("classified_unmarked_double.{level}");
        let bitcode = out_dir().join(format!("{name}.bc"));
        let compiled =
            output(Command::new(clang()).args(flags).args(["-emit-llvm", "-c"]).arg(&source).arg("-o").arg(&bitcode));
        assert!(compiled.status.success(), "{name}: {}", stderr(&compiled));
        let emitted = out_dir().join(format!("{name}.ll"));
        let emitted_arg = emitted.to_str().expect("a UTF-8 path").to_owned();
        let result = front_with(&bitcode, &name, &["--float-runtime", &runtime, "--emit-llvm", &emitted_arg]);
        assert!(result.status.success(), "{name}: {}", stderr(&result));
        let lowered = std::fs::read_to_string(&emitted).unwrap_or_else(|e| panic!("{emitted:?}: {e}"));
        assert!(
            lowered.lines().any(|line| line.starts_with("define ") && line.contains(" !bennett.cc !")),
            "{name}: a marked function of the runtime reached the module"
        );
        assert_eq!(stderr(&result), "classification: runs\n", "{name}");
    }
}

/// A program linked from a unit of the handle interface and a unit of the marker interface, both through
/// `bennett-cc`, is refused by name: the mixing check sees the linked module before the classification is chosen.
#[test]
fn a_program_linked_from_marker_and_handle_units_is_refused() {
    let handles = write_c(
        "classified_mixed_handles",
        "#include \"bq.h\"\nint markers(void);\nint main(void) { bq_free(bq_alloc(1)); return markers(); }\n",
    );
    let markers = write_c(
        "classified_mixed_markers",
        "void bennett_h(_Bool *qubit);\nint markers(void) { _Bool q = 0; bennett_h(&q); return q; }\n",
    );
    for (level, flags) in LEVELS {
        let name = format!("classified_mixed.{level}");
        let units = [
            driver_on(&handles, &format!("{name}.handles"), flags),
            driver_on(&markers, &format!("{name}.markers"), flags),
        ];
        let linked = out_dir().join(format!("{name}.linked.bc"));
        let link = output(Command::new("llvm-link-18").args(&units).arg("-o").arg(&linked));
        assert!(link.status.success(), "{name}: {}", stderr(&link));
        assert_refused(
            &front_of(&linked, &name),
            REFUSED,
            "the program uses both the marker interface (@bennett_h",
            &name,
        );
    }
}
