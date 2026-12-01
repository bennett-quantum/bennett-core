//! The device calls of ordinary C: console output and the end of the run.
use bennett_exec::{Executor, Outcome};
use bennett_front_tests::{CLANG_FLAGS, c_dir, entry, lower, lower_text, options, write_c};
use bennett_ir::Fault;

#[test]
fn c_console_bytes_are_preserved() {
    let module = lower(&c_dir().join("console.c"), "console", CLANG_FLAGS, &[]);
    let mut executor = Executor::new(&module, entry(&module, "main"), &[], options(0)).expect("starts");
    assert_eq!(executor.run(), Outcome::Returned(Some(7)));
    assert_eq!(executor.tape(), b"hi\n\0\xff");
}

#[test]
fn console_declarations_are_checked_before_optimisation() {
    for (name, declaration) in [
        ("width", "void __bennett_effect(int);"),
        ("result", "int __bennett_effect(char);"),
        ("vararg", "void __bennett_effect(char, ...);"),
        ("defined", "void __bennett_effect(char c) {}"),
    ] {
        let tag = format!("console_bad_{name}");
        let source = write_c(
            &tag,
            &format!(
                "{declaration}\n__typeof__(&__bennett_effect) volatile keep = &__bennett_effect;\nint main(void) {{ return 0; }}"
            ),
        );
        let error = lower_text(&source, &tag, CLANG_FLAGS, &[]).expect_err("must refuse");
        assert!(error.starts_with("error:") && error.contains("@__bennett_effect"), "{error}");
    }
}

#[test]
fn console_attributes_cannot_hide_effects() {
    let path = bennett_front_tests::out_dir().join("console_pure.ll");
    std::fs::write(&path, "declare void @__bennett_effect(i8) memory(none)\ndefine i32 @main() {\n call void @__bennett_effect(i8 1)\n ret i32 0\n}\n").expect("write IR");
    let error = lower_text(&path, "console_pure", CLANG_FLAGS, &[]).expect_err("must refuse");
    assert!(error.contains("attributes that let LLVM remove or move its calls"), "{error}");
}

#[test]
fn c_exit_ends_nested_calls_and_loops() {
    let module = lower(&c_dir().join("exit.c"), "exit", CLANG_FLAGS, &[]);
    for (name, expected) in [("from_nested", b"n".as_slice()), ("from_loop", b"0123".as_slice())] {
        for status in [0, 37, 255, u64::from(u32::MAX)] {
            let mut executor = Executor::new(&module, entry(&module, name), &[status], options(0)).expect("starts");
            assert_eq!(executor.run(), Outcome::Returned(Some(u128::from(status))));
            assert_eq!(executor.tape(), expected);
        }
    }
}

#[test]
fn exit_declarations_require_noreturn_void_int() {
    for (name, declaration) in [
        ("width", "_Noreturn void __bennett_exit(char);"),
        ("result", "_Noreturn int __bennett_exit(int);"),
        ("vararg", "_Noreturn void __bennett_exit(int, ...);"),
        ("returns", "void __bennett_exit(int);"),
        ("defined", "_Noreturn void __bennett_exit(int x) { for (;;) {} }"),
    ] {
        let tag = format!("exit_bad_{name}");
        let source = write_c(
            &tag,
            &format!(
                "{declaration}\n__typeof__(&__bennett_exit) volatile keep = &__bennett_exit;\nint main(void) {{ return 0; }}"
            ),
        );
        let error = lower_text(&source, &tag, CLANG_FLAGS, &[]).expect_err("must refuse");
        assert!(error.starts_with("error:") && error.contains("@__bennett_exit"), "{error}");
    }
}

#[test]
fn c_exit_into_an_entry_that_does_not_return_int_faults_by_name() {
    // The status is an `int`; a `long` or `void` entry is not silently widened to fit.
    for (tag, declaration) in [("exit_entry_long", "long f(void)"), ("exit_entry_void", "void f(void)")] {
        let source =
            write_c(tag, &format!("_Noreturn void __bennett_exit(int);\n{declaration} {{ __bennett_exit(5); }}\n"));
        let module = lower(&source, tag, CLANG_FLAGS, &["--entry=f"]);
        let mut executor = Executor::new(&module, entry(&module, "f"), &[], options(0)).expect("starts");
        assert_eq!(executor.run(), Outcome::Faulted(Fault::ExitTypeMismatch), "{tag}");
        assert_eq!(executor.tape(), b"", "{tag}");
    }
}

#[test]
fn device_calls_through_function_pointers_are_refused_not_miscompiled() {
    // The calls are recognised by name at direct call sites; taking the address must not
    // quietly turn into a call of some other function (or of nothing).
    for (tag, text) in [
        (
            "effect_fnptr",
            "void __bennett_effect(char);\n_Noreturn void __bennett_exit(int);\nvoid (*volatile p)(char) = __bennett_effect;\nint main(void) { p('x'); return 4; }",
        ),
        (
            "exit_fnptr",
            "void __bennett_effect(char);\n_Noreturn void __bennett_exit(int);\nvoid (*volatile p)(int) = __bennett_exit;\nint main(void) { __bennett_effect('a'); p(9); }",
        ),
        (
            "effect_address_only",
            "void __bennett_effect(char);\n_Noreturn void __bennett_exit(int);\nvoid (*volatile keep)(char) = __bennett_effect;\nint main(void) { return keep != 0; }",
        ),
    ] {
        let source = write_c(tag, text);
        let error = lower_text(&source, tag, CLANG_FLAGS, &[]).expect_err("must refuse");
        assert!(error.contains("not handled yet"), "{tag}: {error}");
    }
}
