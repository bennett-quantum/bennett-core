//! Which modules the old layer's classification runs on (`front/src/HandleProgram.h`, `runsQubitClassification`):
//! `bennett-front` skips it for a module from `bennett-cc` that uses no marker, and runs it as before for every
//! module that uses one, from `bennett-cc` or not. The check against mixing the two interfaces runs before that
//! choice, so a program that mixes them is refused whatever it is linked from. Each case at `-O0` and `-O2`.
use bennett_front_tests::{CLANG_FLAGS, CLANG_O2_FLAGS, front, out_dir, write_c};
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

fn front_of(input: &Path, name: &str) -> Output {
    output(
        Command::new(front())
            .arg(input)
            .arg("-o")
            .arg(out_dir().join(format!("{name}.bn")))
            .args(["--region-budget=64", "--stack-bytes=4096"]),
    )
}

fn assert_refused(result: &Output, status: i32, expected: &str, context: &str) {
    let text = stderr(result);
    assert_eq!(result.status.code(), Some(status), "{context}: {text}");
    assert!(text.contains(expected), "{context}: expected `{expected}` in: {text}");
}

/// A marker program passes `bennett-cc` and so carries its mark; the classification still runs on it. Witness: a
/// variadic argument that depends on a qubit, which only the classification refuses (`Classify.h`,
/// `refuseQubitArgumentsLoweredAway`); skipping it for every marked module would translate the call as ordinary.
#[test]
fn a_marker_program_from_the_driver_is_still_classified() {
    let source = write_c(
        "classified_marker_variadic",
        "void bennett_h(_Bool *qubit);\n\
         __attribute__((noinline)) unsigned first(unsigned x, ...) {\n\
         \x20 __builtin_va_list list; __builtin_va_start(list, x);\n\
         \x20 unsigned y = __builtin_va_arg(list, unsigned); __builtin_va_end(list); return x + y;\n\
         }\n\
         int main(void) { _Bool q = 0; bennett_h(&q); return (int)first(2, q); }\n",
    );
    for (level, flags) in LEVELS {
        let name = format!("classified_marker_variadic.{level}");
        let bitcode = driver_on(&source, &name, flags);
        assert_refused(
            &front_of(&bitcode, &name),
            NOT_BUILT,
            "a call with a variadic argument, which the front passes in memory, that depends on a qubit",
            &name,
        );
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
