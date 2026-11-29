//! Computed constants wider than 64 bits (`ModuleWriter::constantValue` in `front/src/Emit.cpp`). The device's
//! integers go to 128 bits (`docs/SYNTAX.md`), and a constant expression over an address may be that wide: clang
//! folds most such constants, but one over a global's address stays an expression until the front end places the
//! global. Before, the front end evaluated these in 64 bits and refused wider ones, both as an operand ("not handled
//! yet: the constant ...") and as an initializer ("not a value known before the program runs").
use bennett_exec::Outcome;
use bennett_front_tests::{CLANG_FLAGS, lower, out_dir, run};

/// Two to the 64th, the lowest value with a bit above the low 64.
const HIGH: u128 = 1 << 64;

#[test]
fn a_computed_constant_wider_than_64_bits_is_an_operand_and_an_initializer() {
    let name = "wide_constants";
    let source = out_dir().join(format!("{name}.ll"));
    std::fs::write(
        &source,
        "target triple = \"x86_64-unknown-linux-gnu\"
@g = global i64 7, align 8
@wide = global i128 add (i128 ptrtoint (ptr @g to i128), i128 18446744073709551616), align 16
@flipped = global i128 xor (i128 ptrtoint (ptr @g to i128), i128 -1), align 16
define i128 @main(i32 %which) {
entry:
  %address = zext i64 ptrtoint (ptr @g to i64) to i128
  %stored = load volatile i128, ptr @wide, align 16
  %stored_flipped = load volatile i128, ptr @flipped, align 16
  switch i32 %which, label %other [ i32 0, label %computed
                                    i32 1, label %initialized
                                    i32 2, label %computed_flipped
                                    i32 3, label %initialized_flipped ]
computed:
  ret i128 add (i128 ptrtoint (ptr @g to i128), i128 18446744073709551616)
initialized:
  ret i128 %stored
computed_flipped:
  ret i128 xor (i128 ptrtoint (ptr @g to i128), i128 -1)
initialized_flipped:
  ret i128 %stored_flipped
other:
  ret i128 %address
}
",
    )
    .expect("write IR");
    let module = lower(&source, name, CLANG_FLAGS, &[]);
    let Outcome::Returned(Some(address)) = run(&module, "main", &[4], 0) else { panic!("no address") };
    assert!(address != 0 && address < HIGH, "the address of @g is a nonzero 64-bit value: {address}");
    for (which, expected) in [(0, HIGH + address), (1, HIGH + address), (2, !address), (3, !address)] {
        assert_eq!(run(&module, "main", &[which], 0), Outcome::Returned(Some(expected)), "case {which}");
    }
}
