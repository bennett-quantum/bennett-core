//! The per-function mark of the declaration check (`docs/DESIGN.md`, "The declaration check", rules 6 and 7):
//! `bennett-cc` marks every function it defines in a unit that passed the check (`!bennett.cc` on the function),
//! and `bennett-front` refuses by name a program that uses the handle interface and holds a defined function
//! without the mark, however the unit reached the link: by hand, through a bitcode archive, or merged beforehand
//! into a module with checked functions. The front's own floating-point and complex runtimes are compiled through
//! `bennett-cc`, so every function they bring in is marked; a runtime given at link time without the mark is
//! refused for a program that uses the interface. A program whose units all came from `bennett-cc` and were linked
//! by hand still runs.
use bennett_exec::{Executor, Outcome};
use bennett_front_tests::{
    CLANG_FLAGS, CLANG_O2_FLAGS, clang, entry, float_runtime, front, options, out_dir, root, write_c,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The status of a refusal of input that breaks a rule (`misuse`), as `front/src/Diagnostic.h` gives it.
const REFUSED: i32 = 2;
/// The two optimisation levels, as the other front-end tests compile C.
const LEVELS: [(&str, &[&str]); 2] = [("O0", CLANG_FLAGS), ("O2", CLANG_O2_FLAGS)];
/// What every refusal of an unmarked function says.
const UNMARKED: &str = "lacks bennett-cc's mark";

fn driver() -> PathBuf {
    front().with_file_name("bennett-cc")
}

fn output(command: &mut Command) -> Output {
    command.output().unwrap_or_else(|e| panic!("cannot run {command:?}: {e}"))
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn succeeded(command: &mut Command) -> Output {
    let result = output(command);
    assert!(result.status.success(), "{command:?}: {}", stderr(&result));
    result
}

/// A C unit that includes `bq.h`, as a program in the handle interface does.
fn write_unit(name: &str, text: &str) -> PathBuf {
    write_c(name, &format!("#include \"bq.h\"\n{text}"))
}

/// `bennett-cc` on `source`: `<name>.cc.bc`, which must be written.
fn checked(source: &Path, name: &str, flags: &[&str]) -> PathBuf {
    let compiled = out_dir().join(format!("{name}.cc.bc"));
    succeeded(Command::new(driver()).args(flags).arg("-o").arg(&compiled).arg(source));
    compiled
}

/// Plain clang on `source`, with the header's folder on the include path: `<name>.plain.bc`.
fn plain(source: &Path, name: &str, flags: &[&str]) -> PathBuf {
    let compiled = out_dir().join(format!("{name}.plain.bc"));
    succeeded(
        Command::new(clang())
            .arg("-I")
            .arg(root().join("front/include"))
            .args(flags)
            .args(["-emit-llvm", "-c"])
            .arg(source)
            .arg("-o")
            .arg(&compiled),
    );
    compiled
}

/// `llvm-link` of `inputs` (with `extra` options first) into `<name>.linked.bc`.
fn link(inputs: &[&Path], extra: &[&str], name: &str) -> PathBuf {
    let linked = out_dir().join(format!("{name}.linked.bc"));
    succeeded(Command::new("llvm-link-18").args(extra).args(inputs).arg("-o").arg(&linked));
    linked
}

/// `bennett-front` on `input`, with `extra` options; the device program is `<name>.bn`, removed before the run.
fn front_of(input: &Path, name: &str, extra: &[&str]) -> (Output, PathBuf) {
    let program = out_dir().join(format!("{name}.bn"));
    let _ = std::fs::remove_file(&program);
    let result = output(
        Command::new(front())
            .arg(input)
            .arg("-o")
            .arg(&program)
            .args(["--region-budget=64", "--stack-bytes=4096"])
            .args(extra),
    );
    (result, program)
}

/// A refusal by `bennett-front` with status 2 that names `function` and says it lacks the mark, with no output.
fn assert_unmarked(input: &Path, name: &str, extra: &[&str], function: &str) -> String {
    let (result, program) = front_of(input, name, extra);
    let text = stderr(&result);
    assert_eq!(result.status.code(), Some(REFUSED), "{name}: {text}");
    assert!(text.contains(&format!("@{function}")) && text.contains(UNMARKED), "{name}: expected @{function}: {text}");
    assert!(!program.exists(), "{name}: a refused program has no output");
    text
}

/// `main` of the device program `bennett-front` writes for `input`, run: its outcome.
fn run_front(input: &Path, name: &str) -> Outcome {
    let (result, program) = front_of(input, name, &[]);
    assert!(result.status.success(), "{name}: {}", stderr(&result));
    let text = std::fs::read_to_string(&program).unwrap_or_else(|e| panic!("{name}: {e}"));
    let module = bennett_ir::load(&text).unwrap_or_else(|e| panic!("{name}: invalid device program: {e}"));
    let mut executor = Executor::new(&module, entry(&module, "main"), &[], options(0)).expect("starts");
    executor.run()
}

/// The definitions in a bitcode file's LLVM text that do not carry the mark.
fn unmarked_definitions(bitcode: &Path) -> Vec<String> {
    let text = String::from_utf8(succeeded(Command::new("llvm-dis-18").arg(bitcode).arg("-o").arg("-")).stdout)
        .expect("LLVM text");
    text.lines()
        .filter(|line| line.starts_with("define ") && !line.contains(" !bennett.cc !"))
        .map(String::from)
        .collect()
}

/// The audit's witness: a unit that declares `bq_alloc` `pure` is refused by `bennett-cc`; compiled by plain clang
/// and linked by hand with a unit that passed the check, in either order, the program is refused by name, naming
/// the unchecked `main`, where a mark per module let it through.
#[test]
fn the_pure_bq_alloc_witness_linked_by_hand_is_refused() {
    let rogue = write_unit(
        "unit_mark_rogue_pure",
        "bq_reg bq_alloc(uint64_t bits) __attribute__((pure));\nint main(void) { return bq_alloc(1).id != 0; }\n",
    );
    let seed = write_c("unit_mark_seed", "void checked_seed(void) {}\n");
    let flags = ["-O0", "-gline-tables-only"];
    let refused = output(
        Command::new(driver()).args(flags).arg("-o").arg(out_dir().join("unit_mark_rogue_pure.cc.bc")).arg(&rogue),
    );
    assert_eq!(refused.status.code(), Some(REFUSED), "{}", stderr(&refused));
    assert!(stderr(&refused).contains("let LLVM remove or move its calls"), "{}", stderr(&refused));
    let rogue = plain(&rogue, "unit_mark_rogue_pure", &flags);
    let seed = checked(&seed, "unit_mark_seed", &flags);
    for (order, inputs) in [("rogue_first", [&rogue, &seed]), ("seed_first", [&seed, &rogue])] {
        let name = format!("unit_mark_witness_{order}");
        let linked = link(&[inputs[0].as_path(), inputs[1].as_path()], &[], &name);
        let text = assert_unmarked(&linked, &name, &[], "main");
        assert!(text.contains("unit_mark_rogue_pure.c:"), "{name}: the refusal gives the unit: {text}");
    }
}

/// A checked program and a unit plain clang compiled, linked by hand: refused at both levels, naming the plain
/// unit's function, though that unit makes no call of the interface.
#[test]
fn a_plain_unit_linked_by_hand_is_refused() {
    let main = write_unit(
        "unit_mark_hand_main",
        "int plain_helper(void);\nint main(void) { bq_free(bq_alloc(1)); return plain_helper(); }\n",
    );
    let helper = write_c("unit_mark_hand_helper", "int plain_helper(void) { return 7; }\n");
    for (level, flags) in LEVELS {
        let name = format!("unit_mark_hand.{level}");
        let main = checked(&main, &format!("{name}.main"), flags);
        let helper = plain(&helper, &format!("{name}.helper"), flags);
        assert_unmarked(&link(&[&main, &helper], &[], &name), &name, &[], "plain_helper");
    }
}

/// A bitcode archive of a unit plain clang compiled, its member pulled in by `llvm-link --only-needed`: refused,
/// naming the member's function.
#[test]
fn a_hand_archive_member_is_refused() {
    let main = write_unit(
        "unit_mark_archive_main",
        "int archived(void);\nint main(void) { bq_free(bq_alloc(1)); return archived(); }\n",
    );
    let member =
        write_c("unit_mark_archive_member", "int archived(void) { return 7; }\nint unused(void) { return 8; }\n");
    let main = checked(&main, "unit_mark_archive_main", CLANG_FLAGS);
    let member = plain(&member, "unit_mark_archive_member", CLANG_FLAGS);
    let archive = out_dir().join("unit_mark_archive.a");
    let _ = std::fs::remove_file(&archive);
    succeeded(Command::new("llvm-ar-18").arg("rcs").arg(&archive).arg(&member));
    let linked = link(&[&main, &archive], &["--only-needed"], "unit_mark_archive");
    assert_unmarked(&linked, "unit_mark_archive", &[], "archived");
}

/// A module merged beforehand from a checked unit and a plain one keeps the checked unit's marks only: linked with
/// a checked program, the plain unit's function is refused by name.
#[test]
fn a_premerged_module_is_refused() {
    let main = write_unit(
        "unit_mark_merged_main",
        "int merged_plain(void);\nint main(void) { bq_free(bq_alloc(1)); return merged_plain(); }\n",
    );
    let seed = write_c("unit_mark_merged_seed", "int merged_seed(void) { return 1; }\n");
    let other = write_c("unit_mark_merged_plain", "int merged_plain(void) { return 7; }\n");
    let main = checked(&main, "unit_mark_merged_main", CLANG_FLAGS);
    let seed = checked(&seed, "unit_mark_merged_seed", CLANG_FLAGS);
    let other = plain(&other, "unit_mark_merged_plain", CLANG_FLAGS);
    let merged = link(&[&seed, &other], &[], "unit_mark_merged_member");
    assert_eq!(unmarked_definitions(&merged).len(), 1, "only the plain unit's function lacks the mark");
    assert_unmarked(&link(&[&main, &merged], &[], "unit_mark_merged"), "unit_mark_merged", &[], "merged_plain");
}

/// The module-wide named metadata `!bennett.cc` that `bennett-cc` once wrote is no evidence: LLVM text with it and
/// an unmarked `main` that uses the interface is refused by name.
#[test]
fn the_module_wide_mark_is_no_evidence() {
    let path = out_dir().join("unit_mark_named.ll");
    std::fs::write(
        &path,
        "declare i64 @bq_alloc(i64)\ndefine i32 @main() {\n  %r = call i64 @bq_alloc(i64 1)\n  ret i32 7\n}\n\
         !bennett.cc = !{!0}\n!0 = !{!\"passed the declaration check of bennett-cc\"}\n",
    )
    .expect("written");
    assert_unmarked(&path, "unit_mark_named", &[], "main");
}

/// Every function a checked unit defines carries the mark, the header's inline functions included, and a program
/// of two checked units linked by hand, in either order, runs at both levels.
#[test]
fn checked_units_linked_by_hand_run() {
    let main = write_unit(
        "unit_mark_two_main",
        "int checked_helper(void);\nint main(void) {\n  bq_reg r = bq_alloc(1);\n  \
         uint64_t m = bq_measure(r, 0, 1);\n  bq_free(r);\n  return checked_helper() + (int)m;\n}\n",
    );
    let helper = write_c("unit_mark_two_helper", "int checked_helper(void) { return 7; }\n");
    for (level, flags) in LEVELS {
        let name = format!("unit_mark_two.{level}");
        let main = checked(&main, &format!("{name}.main"), flags);
        let helper = checked(&helper, &format!("{name}.helper"), flags);
        assert_eq!(unmarked_definitions(&main), Vec::<String>::new(), "{name}");
        for (order, inputs) in [("main_first", [&main, &helper]), ("helper_first", [&helper, &main])] {
            let name = format!("{name}.{order}");
            let linked = link(&[inputs[0].as_path(), inputs[1].as_path()], &[], &name);
            assert_eq!(run_front(&linked, &name), Outcome::Returned(Some(7)), "{name}");
        }
    }
}

/// The front's own runtimes were compiled through `bennett-cc`: every function they define carries the mark.
#[test]
fn the_front_runtimes_are_marked() {
    for runtime in [float_runtime(), front().with_file_name("complex-runtime.bc")] {
        assert_eq!(unmarked_definitions(&runtime), Vec::<String>::new(), "{runtime:?}");
    }
}

/// A floating-point or complex runtime given at link time is held to the mark in a program that uses the
/// interface: one plain clang compiled is refused by name, naming its routine; the same program with the default
/// runtimes runs.
#[test]
fn an_unmarked_runtime_is_refused_for_a_handle_program() {
    let float =
        write_c("unit_mark_float_runtime", "double __adddf3(double a, double b) { (void)a; (void)b; return 7.0; }\n");
    let complex = write_c(
        "unit_mark_complex_runtime",
        "double _Complex __muldc3(double a, double b, double c, double d) {\n  (void)a; (void)b; (void)c; (void)d;\n  \
         double _Complex z;\n  __real__ z = 7; __imag__ z = 0;\n  return z;\n}\n",
    );
    let float = plain(&float, "unit_mark_float_runtime", &["-O2"]);
    let complex = plain(&complex, "unit_mark_complex_runtime", &["-O2"]);
    let program = write_unit(
        "unit_mark_runtimes",
        "volatile double a = 1.0, b = 2.0;\nvolatile double _Complex z = 1.0, w = 2.0;\n\
         int main(void) {\n  bq_free(bq_alloc(1));\n  double r = a + b;\n  double _Complex p = z * w;\n  \
         return (int)r + (int)__real__ p;\n}\n",
    );
    let program = checked(&program, "unit_mark_runtimes", CLANG_FLAGS);
    for (kind, runtime, routine) in [("float", &float, "__adddf3"), ("complex", &complex, "__muldc3")] {
        let name = format!("unit_mark_runtimes.{kind}");
        let option = format!("--{kind}-runtime={}", runtime.display());
        let text = assert_unmarked(&program, &name, &[&option], routine);
        assert!(text.contains("runtime"), "{name}: the refusal names the runtime: {text}");
    }
    assert_eq!(run_front(&program, "unit_mark_runtimes.default"), Outcome::Returned(Some(5)), "1 + 2 and 1 * 2");
}

/// Runtimes that call the handle interface themselves, for a program that does not call it.
const HANDLE_RUNTIMES: [(&str, &str, &str); 2] = [
    (
        "float",
        "__adddf3",
        "double __adddf3(double a, double b) {\n  (void)a; (void)b;\n  uint64_t id = bq_alloc(1).id;\n  \
         double r;\n  __builtin_memcpy(&r, &id, sizeof r);\n  return r;\n}\n",
    ),
    (
        "complex",
        "__muldc3",
        "double _Complex __muldc3(double a, double b, double c, double d) {\n  (void)a; (void)b; (void)c; (void)d;\n  \
         uint64_t id = bq_alloc(1).id;\n  double r;\n  __builtin_memcpy(&r, &id, sizeof r);\n  double _Complex z;\n  \
         __real__ z = r; __imag__ z = 0;\n  return z;\n}\n",
    ),
];

/// A program, compiled by plain clang, that calls no interface function and needs both runtimes' routines.
fn plain_float_program() -> PathBuf {
    let source = write_c(
        "unit_mark_plain_floats",
        "volatile double a = 1.0, b = 2.0;\nvolatile double _Complex z = 1.0, w = 2.0;\n\
         int main(void) {\n  double r = a + b;\n  double _Complex p = z * w;\n  \
         unsigned long long u, v;\n  __builtin_memcpy(&u, &r, 8);\n  __builtin_memcpy(&v, &__real__ p, 8);\n  \
         return (int)(u >> 52) + (int)(v >> 52);\n}\n",
    );
    plain(&source, "unit_mark_plain_floats", CLANG_FLAGS)
}

/// Whether the program uses the handle interface is decided on the module the front links, its runtimes included:
/// a floating-point or complex runtime compiled by plain clang whose routine calls `bq_alloc` declared `pure` (the
/// audit's witness declaration, which `bennett-cc` refuses), given beside a program that calls no interface
/// function, is refused by name, naming the routine and the runtime.
#[test]
fn an_unmarked_runtime_that_calls_the_interface_is_refused() {
    let program = plain_float_program();
    for (kind, routine, text) in HANDLE_RUNTIMES {
        let name = format!("unit_mark_handle_runtime.{kind}");
        let source = write_unit(
            &name,
            &format!("bq_reg bq_alloc(uint64_t bits) __attribute__((pure));\n#include <stdint.h>\n{text}"),
        );
        let runtime = plain(&source, &name, &["-O2"]);
        let option = format!("--{kind}-runtime={}", runtime.display());
        let refused = assert_unmarked(&program, &name, &[&option], routine);
        assert!(
            refused.contains(&format!("the {}", if kind == "float" { "floating-point" } else { "complex-arithmetic" }))
        );
        assert!(refused.contains("uses the handle interface (@bq_alloc)"), "{name}: {refused}");
    }
}

/// A runtime compiled by `bennett-cc` whose routine calls the interface makes the linked program one that uses it:
/// beside a program plain clang compiled, the program's own `main` is refused by name for lacking the mark.
#[test]
fn a_marked_runtime_that_calls_the_interface_holds_the_program_to_the_mark() {
    let program = plain_float_program();
    for (kind, _, text) in HANDLE_RUNTIMES {
        let name = format!("unit_mark_checked_handle_runtime.{kind}");
        let runtime = checked(&write_unit(&name, text), &name, &["-O2"]);
        assert_eq!(unmarked_definitions(&runtime), Vec::<String>::new(), "{name}");
        let option = format!("--{kind}-runtime={}", runtime.display());
        let refused = assert_unmarked(&program, &name, &[&option], "main");
        assert!(refused.contains("of the program"), "{name}: {refused}");
    }
    let (result, _) = front_of(&program, "unit_mark_plain_floats.default", &[]);
    assert!(result.status.success(), "with the default runtimes: {}", stderr(&result));
}
