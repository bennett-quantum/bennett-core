//! Admission boundary table: the validator must check unreachable functions too.
use bennett_ir::{Expected, LoadError, Problem, Type, Width, load, read, write};

const WORD: Width = Width::WORD;
const I8: Width = Width::new(8).expect("a width");
const I16: Width = Width::new(16).expect("a width");
const I32: Width = Width::new(32).expect("a width");

fn program(body: &str) -> String {
    format!("memory 256\nfunc @subject() -> i8 {{\nentry:\n{body}\n}}\n")
}

#[test]
fn well_formed_programs_are_accepted() {
    for body in [
        "ret 0",
        "ret 255",
        "ret -128",
        "%v = add i8 0xff, 1\nret %v",
        "%v = add i128 340282366920938463463374607431768211455, 0\nret 0",
        "%q = qalloc 1\nqfree %q\nret 0",
        "%q = qalloc 64\nqfree %q\nret 0",
        "br done(i8 0)\ndone(i8 %x):\nret %x",
        "exit i8 0",
        "%q = qalloc 8\n%m = measure %q\nret %m",
        "%m = measure i8 [16]\nret %m",
        "%a = add i64 16, 0\n%m = measure i1 [%a]\n%w = zext i1 %m to i8\nret %w",
    ] {
        let text = program(body);
        load(&text).unwrap_or_else(|e| panic!("{body}: {e}"));
        let module = read(&text).expect("accepted text");
        assert_eq!(read(&write(&module)), Ok(module), "{body}");
    }
}

#[test]
fn malformed_programs_have_the_expected_validation_problem() {
    for (body, problem) in [
        ("ret", Problem::ReturnMismatch),
        ("br done()\ndone(i8 %x):\nret %x", Problem::ArgumentCount { expected: 1, found: 0 }),
        ("%v = zext i8 1 to i8\nret %v", Problem::CastWidths { op: "zext", from: 8, to: 8 }),
        ("%q = qalloc 1\nh %q[1]\nret 0", Problem::QubitOutOfRange { bit: 1, bits: 1 }),
        ("%q = qalloc 1\nx %q[0] ctrl %q[0]\nret 0", Problem::RepeatedQubit("q".into(), 0)),
        // `measure iN [ADDR]` takes an i64 address and gives an iN (2026-11-16).
        (
            "%a = add i32 16, 0\n%m = measure i8 [%a]\nret %m",
            Problem::TypeMismatch {
                operand: "`%a`".into(),
                expected: Expected::Type(Type::Int(WORD)),
                found: Type::Int(I32),
            },
        ),
        (
            "%m = measure i16 [16]\nret %m",
            Problem::TypeMismatch {
                operand: "`%m`".into(),
                expected: Expected::Type(Type::Int(I8)),
                found: Type::Int(I16),
            },
        ),
    ] {
        for prefix in ["", "func @main() -> i8 {\nentry:\nret 0\n}\n"] {
            let text = format!("{prefix}{}", program(body));
            match load(&text) {
                Err(LoadError::Invalid(errors)) => {
                    assert_eq!(errors.0.iter().map(|e| &e.problem).collect::<Vec<_>>(), [&problem], "{text}");
                }
                result => panic!("{text}: expected {problem:?}, got {result:?}"),
            }
        }
    }
}

#[test]
fn a_primitive_address_round_trips_and_requires_one_operation() {
    let text = "memory 256
primitive func @width(i64 %handle) -> i64 {
entry:
 %width = qwidth %handle
 ret %width
}
primitive func @stop() {
entry:
 fault bad_argument
}
";
    let module = read(text).expect("primitive entries parse");
    assert_eq!(read(&write(&module)), Ok(module));
    load(text).expect("valid primitive entries");

    for body in [
        "%width = qwidth %handle\nret %handle",
        "%width = qwidth %handle\n%again = qwidth %handle\nret %again",
        "%width = add i64 %handle, 0\nret %width",
        "fault unreachable",
    ] {
        let text = format!("memory 256\nprimitive func @invalid(i64 %handle) -> i64 {{\nentry:\n{body}\n}}");
        let Err(LoadError::Invalid(errors)) = load(&text) else {
            panic!("expected primitive body error for {body}");
        };
        assert_eq!(errors.0.iter().map(|error| &error.problem).collect::<Vec<_>>(), [&Problem::PrimitiveBody]);
    }
}
