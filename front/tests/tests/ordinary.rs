//! Ordinary C that the device program has no instruction for, lowered by the front end: each program
//! (`front/tests/c`) checks its own results and returns 0 or the number of the first check that failed,
//! natively and on the device, from unoptimised and from optimised clang output.

use bennett_exec::Outcome;
use bennett_ir::Fault;
use bennett_testkit::{
    CLANG_FLAGS, CLANG_O2_FLAGS, assert_agrees_with_native, c_dir, exit_status, lower, run, run_with_stats, write_c,
};

#[test]
fn variadic_functions_read_their_arguments_where_a_native_call_puts_them() {
    assert_agrees_with_native("variadic", 0);
}

#[test]
fn empty_inline_assembly_is_an_optimisation_barrier_and_nothing_else() {
    assert_agrees_with_native("empty_asm", 0);
}

#[test]
fn structs_returned_in_registers_come_back_field_by_field() {
    assert_agrees_with_native("struct_results", 0);
}

#[test]
fn intrinsics_compute_what_the_native_build_computes() {
    assert_agrees_with_native("intrinsics", 0);
}

/// `__builtin_trap()` stops the program with the named fault `unreachable`.
#[test]
fn a_trap_is_a_named_fault() {
    let source =
        write_c("trap", "volatile int n = 3;\nint main(void) {\n  if (n == 3) __builtin_trap();\n  return n;\n}\n");
    for flags in [CLANG_FLAGS, CLANG_O2_FLAGS] {
        let module = lower(&source, "trap", flags, &[]);
        assert_eq!(run(&module, "main", &[], 0), Outcome::Faulted(Fault::Unreachable), "{flags:?}");
    }
}

#[test]
fn computed_goto_jumps_through_tables_of_label_addresses() {
    assert_agrees_with_native("computed_goto", 0);
}

#[test]
fn integers_wider_than_sixty_four_bits_compute_what_the_native_build_computes() {
    assert_agrees_with_native("wide_integers", 0);
}

#[test]
fn vectors_compute_element_by_element_what_the_native_build_computes() {
    assert_agrees_with_native("vectors", 0);
}

#[test]
fn constant_expressions_on_addresses_are_evaluated_where_the_globals_are() {
    assert_agrees_with_native("constant_expressions", 0);
}

#[test]
fn variable_length_arrays_in_loops_free_their_stack_each_pass() {
    assert_agrees_with_native("vla_loop", 0);
}

#[test]
fn a_one_element_vector_constant_is_the_integer_it_holds() {
    assert_agrees_with_native("vector_of_address", 0);
}

#[test]
fn structs_of_floats_reach_a_variadic_function_in_vector_registers_and_on_the_stack() {
    assert_agrees_with_native("variadic_floats", 0);
}

/// GCC `pr92904`: arguments aligned to more than 16 bytes, and vectors, sit where clang's `va_arg` rounds to.
#[test]
fn variadic_arguments_aligned_beyond_16_bytes_are_read_at_their_alignment() {
    assert_agrees_with_native("variadic_aligned", 0);
}

/// With AVX the 32- and 64-byte vectors are passed as vectors, not through memory: a variadic one still goes on
/// the stack at its own alignment. The program checks itself, so no native build (it may lack AVX-512) is needed.
#[test]
fn variadic_vectors_under_avx_go_on_the_stack_at_their_alignment() {
    let source = c_dir().join("variadic_aligned.c");
    for (level, flags) in [("o0", CLANG_FLAGS), ("o2", CLANG_O2_FLAGS)] {
        for avx in ["-mavx2", "-mavx512f"] {
            let clang_flags: Vec<&str> = flags.iter().copied().chain([avx, "-Wno-psabi"]).collect();
            let module = lower(&source, &format!("variadic_aligned.{level}{avx}"), &clang_flags, &[]);
            let context = format!("variadic_aligned.c {clang_flags:?}");
            assert_eq!(exit_status(run(&module, "main", &[], 0), &context), 0, "{context}");
        }
    }
}

#[test]
fn blocks_of_memory_are_set_copied_and_moved_byte_for_byte() {
    assert_agrees_with_native("memory_blocks", 0);
}

/// The steps of `body`, a function of the address of 256 bytes, at `-O0`.
fn steps_of(name: &str, body: &str) -> u64 {
    let text = format!(
        "static unsigned char bytes[256];\nvolatile int n = 3;\n\
         static __attribute__((noinline)) void work(unsigned char *p) {{ {body} }}\n\
         int main(void) {{ work(bytes + n); return 0; }}\n"
    );
    let module = lower(&write_c(name, &text), name, CLANG_FLAGS, &[]);
    let (outcome, stats) = run_with_stats(&module, "main", &[], 0);
    assert_eq!(exit_status(outcome, name), 0);
    stats.steps
}

/// A constant size is done in words of 16, 8, 4, 2 and 1 bytes: beyond the steps of a one-byte block, an address and a
/// store for each further word, and for a copy two addresses, a load and a store.
#[test]
fn a_block_of_known_size_takes_steps_by_the_word() {
    let set = |bytes: u32| steps_of(&format!("block_set{bytes}"), &format!("__builtin_memset(p, 0, {bytes});"));
    let byte = set(1);
    assert_eq!([16, 17, 31, 32, 64].map(|bytes| set(bytes) - byte), [0, 2, 8, 2, 6]);
    let copy = |bytes: u32| steps_of(&format!("block_copy{bytes}"), &format!("__builtin_memcpy(p, p + 128, {bytes});"));
    let byte = copy(1);
    assert_eq!([16, 17, 32].map(|bytes| copy(bytes) - byte), [0, 4, 4]);
}

/// A function's locals are one allocation, and the address of each is computed before the loops that use it: a turn of a
/// loop over the second of two arrays takes as many steps as one over an only array.
#[test]
fn a_loop_over_a_local_does_not_compute_its_address_again() {
    let turn = |name: &str, arrays: &str| {
        let steps = |more: u32| {
            let body = format!("volatile unsigned char {arrays}; for (int i = 0; i < n + {more}; i++) b[i] = p[i];");
            steps_of(&format!("{name}{more}"), &body)
        };
        steps(1) - steps(0)
    };
    assert_eq!(turn("locals_two", "a[16] = {1}, b[16]"), turn("locals_one", "b[16]"));
}

/// A call through a pointer compares it with every function of another prototype whose address is taken. The device
/// knows the addresses, so that is one `switch`, however many there are.
#[test]
fn a_call_through_a_pointer_takes_as_many_steps_with_many_other_prototypes_as_with_few() {
    let steps = |others: usize| {
        let functions: String =
            (0..others).map(|k| format!("static void other{k}(int a, int b) {{ n += a * {k} + b; }}\n")).collect();
        let table: String = (0..others).map(|k| format!("(any)other{k}, ")).collect();
        let text = format!(
            "typedef void (*any)(void);\nvolatile int n = 1;\nstatic int same(int a) {{ return a + n; }}\n{functions}\
             any table[] = {{ {table}(any)same }};\n\
             int main(void) {{ return ((int (*)(int))table[n * {others}])(4) - 5; }}\n"
        );
        let name = format!("many_prototypes{others}");
        let module = lower(&write_c(&name, &text), &name, CLANG_FLAGS, &[]);
        let (outcome, stats) = run_with_stats(&module, "main", &[], 0);
        assert_eq!(exit_status(outcome, &name), 0);
        stats.steps
    };
    assert_eq!(steps(40), steps(4));
}

/// A trap keeps its branch through the simplifiers that run after the lowerings, for an input that comes to it.
#[test]
fn a_trap_behind_a_branch_stops_only_the_inputs_that_come_to_it() {
    let source = write_c(
        "trap_branch",
        "int main(int n) {\n  if (n & 8) __builtin_trap();\n  if (n == 5) __builtin_trap();\n  return n + 1;\n}\n",
    );
    for flags in [CLANG_FLAGS, CLANG_O2_FLAGS] {
        let module = lower(&source, "trap_branch", flags, &[]);
        for n in 0..16u64 {
            let want = if n & 8 != 0 || n == 5 {
                Outcome::Faulted(Fault::Unreachable)
            } else {
                Outcome::Returned(Some(u128::from(n) + 1))
            };
            assert_eq!(run(&module, "main", &[n], 0), want, "{n} {flags:?}");
        }
    }
}
