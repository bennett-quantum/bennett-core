# C front end and driver

- [From C to a device program (`front`)](#from-c-to-a-device-program-front)
- [The declaration check](#the-declaration-check)
- [Translating the handle interface](#translating-the-handle-interface)
- [Front end](#front-end)
- [Not yet](#not-yet)

## From C to a device program (`front`)

`front` is the only module that links LLVM. It reads the bitcode stock `clang` emits, runs LLVM's own pipeline
(without vectorisers), and writes the text form; the reader and validator in `ir` check what it wrote. Input
LLVM's reader cannot parse, stops on or crashes on (damaged metadata), or its verifier rejects, is named "the input
is not valid LLVM IR" with status 2, and no device program is written; an empty file is LLVM's empty module and
gives an empty device program (`front/src/lowering/main.cpp`, `readInput`).

Quantum C uses the handle interface, designed in `docs/HANDLES.md`: its declaration check is "The declaration
check" below and its translation "Translating the handle interface". Every other program is ordinary C, which the
front lowers as the rest of this section says. The marker interface of the front's first months (qubit variables
named by the addresses given to `bennett_h` and the other markers, with code that depends on a qubit outlined and
applied by the front) was removed on 2026-12-01; a program that uses one of its functions is refused by name
(`front/src/handles/HandleProgram.cpp`, `refuseMarkers`). `docs/RECORDS.md` and git keep its design and measurements.

Ordinary C that the device program has no instruction for is rewritten into what it has, with LLVM's own passes
and utilities where they exist (`Abi.h`, `Normalise.h`):

- **Variadic functions** emulate the x86-64 System V convention in memory, because clang has already lowered
  `va_arg` inline against it. A variadic function takes one more parameter, an area the caller fills: a register
  save area followed by the stack arguments, each argument placed where the psABI puts it, counting the
  registers of the named arguments. Putting everything on the stack is not enough: clang passes a
  16-byte-aligned struct that fits in two registers as two plain `i64`s and reads it back at a 16-byte boundary
  from the stack. Where LLVM's backend and the psABI disagree (an `i128` when one register is left) the front
  follows the psABI, which is what the callee's `va_arg` reads. An argument aligned to more than 16 bytes (a
  struct with `aligned(32)`, a 32- or 64-byte vector) is read at the next multiple of its alignment in memory,
  not in the area, so the area is aligned to its widest argument and the argument placed at that boundary.
  A 16-byte vector takes one vector register; a wider one, passed directly under AVX, goes to the stack.
- **Calls through a prototype that differs from the callee's definition** (an unprototyped K&R call, a
  library function redeclared with another type, a cast function pointer) read what a native x86-64 call
  reads (`lowerMismatchedCalls`, before the variadic lowering). Each side's values are laid out in registers
  and 8-byte stack slots as the convention places them, with the bits each one sets as clang 18 sets and
  relies on them (measured at -O0 and -O2): a caller extends an argument narrower than 32 bits that has
  `signext`/`zeroext` to 32 bits and nothing else, so the upper half of an `int` is not set; a callee
  extends no result. The call becomes a call with the callee's own prototype that gives each parameter the
  bits of the register or slot it reads: extra arguments are dropped, a narrower read takes the low bits, a
  pointer and an integer exchange their 64 bits, a 128-bit integer is two registers, a variadic callee gets
  the caller's later arguments as its variadic ones, and an argument the callee never reads (only kept in a
  stack slot) may be missing. Where a side would read bits the other does not set (the upper half of a
  32-bit value, a missing argument that is read, a result that is not returned, a floating-point register
  for an integer, a variadic floating-point argument from a call that does not set `%al`, a value passed
  in memory against another, a result in memory on one side only), the convention determines nothing and a
  direct call is refused by name. So is a direct call whose argument is a floating-point value of the size
  of an integer parameter or the reverse: native clang -O2 passes it as a cast (InstCombine), -O0 in a
  register of the other class, and the two native builds disagree. A callee relies on the extension of a
  narrow argument (at -O2 it uses the 32-bit register as it is; at -O0 it extends again), so where the
  callee's extension differs from the caller's the 32 bits are checked when the call runs, and a value that
  is not the extension of its low bits stops with the named fault `unreachable`. A call through a pointer
  compares the pointer with each function whose address is taken and that the device call would not reach
  as the native call does: a match is called as above, or, where nothing is determined and the device call
  would run, stops with `unreachable`; any other target keeps the device's own check (`bad_indirect`). The
  comparisons cost calls through correctly typed pointers too: on the musl tests 107 to 353 steps (0.06% to
  5%) and 5% to 16% more device code (`docs/RECORDS.md`, "Known weak spots").
- **Aggregate results of at most 128 bits of integer and floating-point fields** (`{ i64, i64 }`, how
  clang returns a small struct in two registers; SoftFloat's `extFloat80_t`) come back as one integer, the
  fields side by side, so code under a condition on a qubit can call such a function. **Other aggregate and vector
  results, and vector parameters**, go through memory: a result address, or the address of a copy.
  **Vector values** are split into their elements by LLVM's Scalarizer; a bitcast between a vector and an
  integer goes through memory first. A **vector reduction** (`llvm.vector.reduce.*`), which clang `-O2`'s loop
  vectoriser writes for a loop that accumulates (a checksum: a `<4 x i32>` accumulator started by `insertelement`,
  ended by `llvm.vector.reduce.add`) and `__builtin_reduce_*` writes at any length (`<3 x i8>`), becomes scalar
  operations on its elements in element order, before floating-point values are lowered (which would take it for
  an element-wise operation; `front/src/lowering/Reductions.h`). Integer add, mul, and, or and xor are the binary
  operation; smax, smin, umax and umin a comparison and a select. fadd and fmul start from their start operand,
  `((start + e0) + e1) + ...`: the order of an ordered reduction, and one of the orders a reduction with `reassoc`
  allows, which may round otherwise than a native build's tree of shuffles. fmax and fmin become `maxnum` and
  `minnum` (a quiet NaN element is ignored), fmaximum and fminimum `maximum` and `minimum` (a NaN propagates, -0 is
  below +0), each lowered as the [floating-point section](runtime.md#floating-point-lowering) says. A reduction over a vector of scalable length is
  refused by name. The expansion runs again on the floating-point runtime, for the reductions a runtime given with
  `--float-runtime` brings: once the runtime is linked and before its own lowering, which, like the program's, would
  take a reduction for an element-wise operation. An integer reduction there then computes as any integer code; a
  floating-point one leaves a floating-point operation, which a runtime cannot compute for itself, and is refused by
  name with the routine it would need, as any floating-point operation in a runtime is. Before this, such input was
  refused at the `insertelement`, or the front crashed on a floating-point maximum (in a runtime too, where a
  two-float sum was refused as a reduction over a vector of scalable length). Tests
  (`front/tests/tests/vector_reductions.rs`), at `-O0` and at clang's default `-O2`, equal to native, the `-O2`
  input checked to carry each reduction: the loops' seven integer reductions over run-time trip counts; the builtins
  at 3, 5 and 7 lanes of signed and unsigned 8-, 16-, 32- and 64-bit integers; float and double maxima and minima at
  3, 4, 5 and 7 lanes with a NaN lane; float sums and double products, ordered and with `reassoc`, over small
  integers (exact in every order: at most 16 factors of at most 9/2); `fmaximum` and `fminimum` from LLVM IR with
  NaNs and signed zeros; a float `!=` through a runtime of the test's own whose `__nesf2` sums four byte differences
  with a reduction; refusals naming `fmaxf` and `__addsf3` for runtimes whose `__nesf2` takes a two-float maximum
  (from C) and an ordered two-float sum (from LLVM IR). Not built: a `bool` vector, which clang reduces through a
  bitcast of `<3 x i1>` to `i3`, is refused by name at its `insertelement`. Measured with an earlier form of the
  expansion (LLVM's ExpandReductions just before the Scalarizer, which covered the power-of-two integer reductions
  SQLite has): Grover over SQLite with the amalgamation at clang's default `-O2` links (457 s wall, 674 MiB peak
  resident memory) and prints the native result with seed 1.
- **Computed goto** numbers the blocks whose address is taken and makes each `indirectbr` a `switch`, as
  LLVM's IndirectBrExpand does. **Empty inline assembly** (an optimisation barrier) is removed, its outputs
  set as the operand constraints say; any other assembly is refused.
- **Intrinsics**: LLVM's IntrinsicLowering and memory-intrinsic expansion where they exist; overflow-checking
  and saturating arithmetic by their definition in twice the width; `trap` is the fault `unreachable`.
  `stacksave` and `stackrestore` are the device program's own instructions. `load.relative`, which clang's
  optimiser makes of a table of pointers to constants in position-independent code (a `static const char *const`
  table, `bq_fault_name` of `bq.h`), is written out after the last LLVM pass by its definition, `p + sext(load i32
  (p + off))` (`RelativeLoads.h`; test `front/tests/tests/relative_loads.rs`).
- **Constant expressions** over addresses are evaluated once every global is placed.

Two things the first C programs taught:

- An unused dependence does not exist. LLVM deletes a dead value, which is the same thing as uncomputing it, so a
  dirty discard needs a *variable* that outlives the computation.
- "The operands are still there" is not enough to uncompute; they must be unchanged. A value read from a qubit
  before a gate and used after it cannot be uncomputed, and is refused.

## The declaration check

The handle interface (`docs/HANDLES.md`, section 4) rests on one premise: every call of a primitive runs and reaches
that primitive. The check covers the three ways a program can break it through what it says about a primitive:
putting something else in the primitive's place (a definition, alias, ifunc, variable or rename), telling LLVM a
fact about a primitive or a call of one that the declarations file does not state (then LLVM may remove, merge, move or
speculate the call), and calling it with another type or calling convention. A claim the program makes about its
own function is the program's statement and is trusted, as native clang trusts it: a GNU `const` function that
applies a gate is a false claim, undefined behaviour in C as natively, and at `-O2` clang deletes its unused call
and the gate with it (test `a_claim_on_the_programs_own_function_is_trusted`). The check looks at declarations, globals and calls alone, never at what a value depends on, and it is made where clang has
written everything a unit says and no pass has yet acted on it. The eleven primitives are the seven `bq_*`
functions and the four effect primitives, known by their linker names (`front/src/handles/Primitives.h`).

The driver `bennett-cc [clang options] -o OUTPUT UNIT` (`front/src/driver/Driver.cpp`) follows these rules for one unit:

1. **What is compiled.** A C unit is compiled by clang 18 with the user's options at the requested level and
   `-Xclang -disable-llvm-passes`, with the *declarations file* `front/include/bq-prefix.h` included by force,
   first, and the header's folder as the first `-I` folder, before the user's own. So `#include "bq.h"` finds a
   `bq.h` of the unit's own beside it or in one of its `-iquote` folders, which the quoted search reads before
   every `-I` folder, and otherwise the driver's header; a `bq.h` in one of the user's `-I` or `-isystem` folders
   is not found, by `#include "bq.h"` or by `#include <bq.h>` (measured). The driver's header then does not include
   the declarations file again, and a unit's own `bq.h` changes no call, since the declarations file is already
   in. The declarations file is the only file included by force, in
   every unit, the C library's included. It includes nothing, so no search path, overlay or header of the user's or
   the host's is read before it; it is written only with keywords, names reserved to the implementation (the
   struct tags `__bennett_reg`, `__bennett_bit`, `__bennett_field`, the compiler's `__UINT64_TYPE__`) and the
   primitives' names, each in parentheses (`void (bq_free)(struct __bennett_reg);`), so that a function-like macro
   of a primitive's name does not expand there; the handle's member `id` is kept from macros by `push_macro`. It
   ends with one internal `used` array of the eleven primitives' addresses in table order. `bq.h` is an ordinary
   header that a program includes where it chooses: it includes the declarations file under that file's guard (so
   it also works without the driver, as for the native stand-in), its own `<stdio.h>` and `<stdlib.h>`, and
   defines the public names of the types (`typedef struct __bennett_reg bq_reg;`) and the libraries. A unit's own
   feature macros (`#define _GNU_SOURCE` before its includes) and its own declarations of library functions are
   therefore as natively. The variables that rewrite clang's command line (`CCC_OVERRIDE_OPTIONS`; `CL` and `_CL_`
   in clang-cl mode) are cleared for the unit and its optimisation; everything else of the user's command and
   environment stays with the unit, configuration files included, which clang places before the command line, so
   they cannot remove the driver's own options (test `no_configuration_file_removes_the_drivers_options`).
   The *baseline* `front/include/bq-baseline.c`, one function calling each primitive once, is compiled at the same
   time (not cached: it costs one clang run of a small file in parallel) by the driver alone: the declarations
   file by the driver's own path, every pass off, `--no-default-config`, `-nostdinc`, an environment of `PATH`,
   `TMPDIR` and `CLANG_NO_DEFAULT_CONFIG=1` only, and of the user's options only those of one table of
   code-generation kinds (`front/src/driver/BaselineOptions.cpp`: the optimisation level, the target and its features,
   floating-point, builtin, exception, character-signedness, position-independence, stack, sanitizer, profiling
   and debug options): the options for which clang puts attributes or metadata on the primitives' declarations
   and calls, each reading no file and defining no macro of its own choosing. Nothing the user or the host
   controls reaches the baseline. No string of the user's reaches the baseline's command line in a form clang reads
   further: an entry is a fixed spelling, or a fixed spelling joined to a value of a closed form (letters, digits
   and `_ . , + -`; for the target, a triple whose architecture LLVM knows), forwarded in the joined spelling
   (`-target T` becomes `--target=T`). A value of another form is not forwarded. The closed form is what keeps a
   response file out: clang expands an argument `@file` into options wherever it stands, and its driver hands an
   option's value on to its front end as an argument of its own, where an `@` value is expanded too (measured on
   the previous step: `-target @file` gave the baseline the file's `-include` of a claim, and the unit with both
   calls deleted at `-O2` was accepted; and `--target=@file` makes the front end of the unit's own compile read the
   file). The values clang's driver reads after an option are withheld with it and never matched as options, so
   `-Xclang -O2` and `--config -O2` give the baseline nothing (test `a_response_file_never_reaches_the_baseline`,
   which puts `@file` after and into every entry of the table). Which options those are is in
   `front/src/driver/SeparateOptions.def`, generated by `front/src/driver/separate-options.py` from the records LLVM's
   `llvm-tblgen` reads in clang 18.1.3's option table: those of the driver's default mode, the mode `bennett-cc`
   runs, whose kind takes separate values (test `the_separate_options_are_those_clang_reads`, which gives clang
   each entry's values and an argument after them). A spelling of another mode is not listed, since the default
   mode refuses it or reads it as one of its own options (`-Fo` of clang-cl, `-load` of clang's front end). An option outside the
   table is withheld from it; if the unit then differs from the baseline in a declaration or a call, rules 2 to 4
   refuse it by name, and the refusal (of each of rules 2 to 4, a definition or other redirection by rule 2
   included) lists the withheld options and says that one of them, a configuration file or an environment variable
   may be the cause. So soundness does not depend on the table being complete; the table
   decides how much is accepted and grows from measured programs (test `options_outside_the_table_stay_with_the_unit`:
   a language standard, warnings, macros, include paths and an included file change nothing and are accepted; a
   target feature through `-Xclang` is refused, naming it). Measured on 2026-11-28 for every member of the class
   (test `nothing_the_user_or_the_host_controls_reaches_the_baseline`), each of which `bennett-cc` accepted before
   with both calls of a `const`-claimed `bq_width` deleted at `-O2`, because the claim reached the unit and the
   baseline alike: a precompiled header (`-include-pch`), a `--config` file and a default configuration file, an
   overlay (`-ivfsoverlay`) over the declarations file or over `bq.h`, a header that shadows `<stdint.h>` through
   `-I` or `CPATH`, and a `-D` that makes a keyword carry the claim (`-Dlong=__attribute__((const)) long`). Each is
   now refused at `-O0` and `-O2`: by rule 3 where the claim comes before the declarations file, by rule 4 where it
   comes after it; `CCC_OVERRIDE_OPTIONS` is cleared, and both calls stay. A macro the user defines before the
   declarations file (`-D`, `-imacros`) reaches the unit only: an object-like rename of a primitive is refused by
   rule 2, naming the symbol; a function-like macro of a primitive's name and a macro of an ordinary name change
   only the program's own text (test `the_users_macros_cannot_change_the_baseline`). Reason for the array:
   clang emits a declaration only where something uses it and fixes its symbol at that first use, so the array
   makes every declaration appear in every unit, fixed before any of the unit's own text.
2. **Names.** The linker name is the IR name without a leading byte 1, with the target's global prefix, as LLVM's
   Mangler computes it. Entry `k` of the array must have primitive `k`'s linker name (a macro such as
   `-Dbq_free=other` is refused here, naming the symbol), and no other global may have that linker name: a
   definition, an alias, an ifunc, a variable or a global named by an assembler label `"\01..."` is refused by its
   kind. In C, `static int x __asm__("bq_alloc")` turns the declared function into the variable, and the array
   then points at it.
3. **Equality.** Entry `k`'s declaration must equal the baseline's: the line the LLVM 18 assembly writer prints,
   with the function attributes written out instead of the group's number, and the metadata attachments other
   than `!dbg`, each as text through every node it reaches. The unit and the baseline are read into LLVM contexts
   of their own: in one context the second module's copy of a named structure type is renamed (`.0`), and a
   declaration names that type on targets that return or pass a handle in memory (i386's
   `sret(%struct.__bennett_reg)`, sparc64's returned `%struct.__bennett_reg`), so with one context every unit for
   those targets was refused. Types are therefore compared by name and body (the printed line is followed by the
   body of each named structure type its type and attributes name), and attributes in rule 4 as written (test
   `targets_that_name_the_handle_type_are_accepted`). That covers type, linkage,
   visibility, DLL storage, calling convention, `unnamed_addr`, every attribute, section, partition, comdat,
   alignment, collector, prefix and prologue data and personality. Options that add attributes (`optsize`,
   `minsize`, `"no-builtins"`, `!kcfi_type`, ...) agree by construction, since the baseline has the same options.
4. **Direct calls.** Each call whose callee is that declaration must have the declaration's function type and
   calling convention, the baseline call's result and parameter attributes, the baseline call's function
   attributes plus at most `strictfp`, `nomerge`, `noinline` and `alwaysinline` (from `#pragma STDC FENV_ACCESS`,
   `[[clang::nomerge]]`, `[[clang::noinline]]`, `[[clang::always_inline]]`: statements about the caller), metadata
   only `!dbg` and `!llvm.access.group` (a loop pragma: the program's claim about its own loop), and no operand
   bundle. A redeclaration after the array leaves the declaration as the declarations file's but puts its own
   attributes on the calls (measured with clang 18 for 23 kinds of redeclaration, among them `const`, `pure`,
   `noreturn`, `weak`, `visibility`, `section` and `#pragma weak`): `__attribute__((const)) uint64_t bq_width(bq_reg);` gives `call @bq_width ... memory(none)`, and an
   assembler label of another type or with `ms_abi` gives a call of the declaration through that type or
   convention. A `const` pointer variable initialised with a primitive is folded by clang into a direct call that
   carries the pointer's `const` or `pure` even with every pass off, so it is refused here. A redeclaration that replaces the declaration
   as a whole, a definition, an alias or an ifunc of a primitive's name, is refused by rule 2, which runs first;
   any other that did change the emitted declaration would differ from the baseline's and be refused by rule 3,
   since the baseline reads none of the unit's text.
5. **Calls through a pointer: a removal, not a refusal.** Every call whose callee is not a function (a pointer,
   inline assembly, an alias, an ifunc) loses every attribute that is neither ABI nor a limit on the optimiser nor
   `noreturn`/`nounwind`, and every metadata attachment other than `!dbg` (`front/src/handles/Claims.h`). ABI: `zeroext`,
   `signext`, `inreg`, `byval`, `byref`, `sret`, `inalloca`, `preallocated`, `elementtype`, `nest`, `swiftself`,
   `swiftasync`, `swifterror`, `alignstack`, and `align` on a parameter with one of those. Limits: `strictfp`,
   `nomerge`, `noinline`, `nobuiltin`, `convergent`, `noduplicate`, `returns_twice`, `cold`, `hot`. The kinds are
   classified in one switch over LLVM 18's attribute kinds and one over its fixed metadata kinds, both without a
   default and compiled with `-Werror=switch`, so a kind a later LLVM adds stops the build; string attributes and
   metadata kinds registered by name are removed. An attribute or attachment only gives the optimiser permission,
   so removing it never changes what a defined program does. clang 18 does write such claims: a pointer variable
   declared `const` or `pure` puts `nounwind willreturn memory(none)` or `memory(read)` on the calls through it,
   and plain `clang -O2` then deletes a measurement made through it. `noreturn` stays: a `noreturn` pointer that
   reaches a primitive which returns is a call through a mismatched prototype and faults `unreachable` after it.
   The cost, measured for the front's removal, which applies to every module (one binary with and without it,
   2026-11-27): on c-testsuite with musl linked, outcomes unchanged (219 agree, one over the step budget), 219 of 220
   programs with equal device steps and one with 30 more (`00187`, 103,494 to 103,524); on the SQLite acceptance,
   equal steps in every query. The removal inside `bennett-cc` was not measured on a corpus: the corpora are
   compiled by clang, not by the driver.
6. **Then.** The array goes (and the declarations only it used), clang optimises the same module with the same
   options (`clang <options> -x ir`, so the passes are those clang chooses for them; measured: the result is
   plain clang's up to value names on three of `examples/*.c` under six option sets), and the result is
   checked again, for redirection by kind and shape only: each call of a primitive's declaration has its type and
   calling convention, and the declaration keeps its type, linkage and convention. Whatever the optimiser added is
   trusted. Every function the output defines carries the driver's mark, the function metadata `!bennett.cc`
   (`front/src/handles/UnitMark.h`), and the output is bitcode or, for an output named `*.ll`, LLVM text. The mark is per
   function because `llvm-link` keeps each function's metadata with the function: in a linked program, a function
   has the mark exactly when it came from a unit the driver checked (or, written by hand in LLVM text, claims it).
   A refused unit writes nothing and stops with status 2 (an earlier output of that name is removed); a unit clang
   refuses stops with clang's status; no temporary file is left.
7. **LLVM IR and the front.** A `.ll` or `.bc` unit that LLVM's reader cannot parse, stops on or crashes on, or that
   its verifier rejects, is refused by name with status 2, as `bennett-front` refuses it. A valid one gets rules 2
   to 6 without the array (the global named after a
   primitive, if any, is entry `k`). `bennett-front` (`front/src/handles/HandleProgram.h`) first removes the claims of
   every call through a pointer in every module (rule 5, sound for all), checks redirection and shape (rule 6),
   and refuses by name a module that uses one of the seven interface functions and defines a function without the
   mark, naming that function ("lacks bennett-cc's mark ... compile each unit with bennett-cc, then link"). That
   covers every way an unchecked unit reaches the link: a link by hand, a bitcode archive's member, a module merged
   beforehand from a checked unit and an unchecked one (`front/tests/tests/unit_mark.rs`, with the `pure`
   `bq_alloc` witness that the driver refuses and that a mark per module let through). A named metadata node
   `!bennett.cc` for the whole module is no evidence: `llvm-link` keeps it if any one unit had it. The front's
   floating-point and complex runtimes, which it links after this check, are compiled through `bennett-cc` when
   the front is built (`front/CMakeLists.txt`), so each of their functions carries the mark. Whether a program uses
   the interface is decided on what the front links (`LinkedMarks`), as each runtime is read and again once both
   are linked, so that a runtime given with `--float-runtime` or `--complex-runtime` that calls the interface
   counts: then a function without the mark in the input or in either runtime is refused by name, naming it and its
   module. No runtime function is exempt. A program that does not use the interface is not held to the mark:
   ordinary C may be compiled by clang alone. In a module whose every defined function
   has the mark, a primitive whose address the program takes gets a callable device address entry,
   `primitive func @<name>.address`, with the primitive's signature and operation. A call through `void (*)(char)`
   to the output primitive issues `effect` with its byte at the call step. In any other module a call of an effect
   primitive through a pointer is refused by name (`front/tests/tests/device.rs`); the declarations of the effect
   primitives are checked in every module (`front/src/handles/Primitives.h`, `checkEffectDeclarations`).

What clang 18 does with a rename after the array, pinned by tests: `#pragma redefine_extname`, `#pragma weak` and a
`weak` redeclaration leave the IR as it was (calls stay on the external `@bq_free`), and an assembler label after
the first use is clang's own error. A declaration nothing uses, one that appears only in a type (an unevaluated
array bound, an initializer a later one overrides) and an unused assembler label emit nothing and are accepted; a
label that names the same primitive with the same type makes the declarations file's call and is accepted.

Tests (`front/tests/tests/handles_front.rs`): every refusal of a C program at `-O0` and `-O2` with no output
written; the rename facts above; the claims through pointers, where plain `clang -O2` deletes both measurements and
`bennett-cc` keeps both; calls through pointers run on the device (a `const` pointer to the out-of-memory stop
faults `out_of_memory`, output and exit through pointers print and exit, an unrelated `noreturn` callback of the
output primitive's type runs, a `byval` callback is untouched); the conforming program under 30 option sets on x86-64 (19 elsewhere; `-pg` by the driver alone) and
with the context attributes of rule 4; LLVM IR units, invalid LLVM IR and each branch of rule 3 alone; the
user's macros against the baseline; every member of the class above, the cleared command-line variables, the
configuration files that try to remove the driver's options, options outside the table, a response file after and
inside every entry of the table, and a definition by `-include` (its refusal lists the withheld options); the
targets that name the handle type in a declaration (accepted; a claim and a changed structure body refused); a unit that defines
the declarations file's guard (refused, naming it); a claim on the program's own function (trusted); the optimiser's `!noalias`
after inlining a `restrict` parameter (trusted); the front's checks on LLVM text; clang found on `PATH`; no
temporary file left. Lane 17's two witnesses in `front/tests/tests/out_of_memory.rs` pass: an indirect call to the
out-of-memory stop marked `nounwind willreturn memory(none)` now faults on the device, and an ifunc of that name is
refused as an ifunc.

## Translating the handle interface

After the declaration check, `bennett-front` translates a program of the handle interface (`docs/HANDLES.md`,
sections 5, 6 and 14) with nothing but rule R: each call of an interface function becomes exactly one device
instruction, whose operands are the call's operands, written as the writer writes any value (a slot, or a constant:
a handle, a code, an angle's binary64 bits, an address). Nothing asks where an operand came from or what a value
depends on, and the front end issues no check of its own: every check, and its order, is the device's, made when the
instruction runs (`front/src/handles/HandleCalls.h`).

| Call | Device instruction (`docs/SYNTAX.md`) |
|---|---|
| `bq_alloc(bits)` | `%h = qalloc i64 bits` |
| `bq_free(r)` | `qfree r` |
| `bq_width(r)` | `%w = qwidth r` |
| `bq_measure(r, low, bits)` | `%v = measure i64 r[low, bits]` |
| `bq_gate(kind, r, bit, c, n)` | `gate(kind) r[bit] ctrl list(c, n)` |
| `bq_rotate(kind, theta, r, bit, c, n)` | `rotate(kind, theta) r[bit] ctrl list(c, n)` |
| `bq_apply(f, B, e, p, s, q, m, c, n)` | `apply f budget B, fault e, image(p, s), fields(q, m), ctrl list(c, n)` |
| `__bennett_bad_argument()` | `fault bad_argument` |
| `__bennett_out_of_memory()` | `fault out_of_memory` |

A handle is the one `i64` member of `bq_reg`, which x86-64 passes and returns in one register, so a call's handle
operand is that integer. The angle is the `double`'s bits after floating-point values become integers (as every
`double` of a program does). A call through a pointer reaches the primitive's device function `<name>.address`
("The declaration check", rule 7). A matching call substitutes its operands into the one operation and executes
it at the call position without a call frame. Output and exit use `effect` and `exit`.

**Apply targets.** Right after the check, on the module as compiled and before any lowering, every defined
function whose type is one pointer parameter and no result is marked an apply target (D11): `void a(void *)` and
`void b(int *)` are, `void c(uint64_t)` is not, though its device signature is the same. No primitive is one: the
primitives are declarations, and none of their device functions has that type. The writer prints a marked function
as `applied func`; it stays an ordinary function too, callable directly and through a pointer. A function of the C
library with that type (`free`) is an apply target like any other. The device checks the function operand of
`apply` against the marks (`bad_indirect`) in the same step as the in-region test.

**Inside an applied function** an interface call is the same one instruction, and the device gives
`quantum_in_region` (8) before the operation checks any operand (D14). The two named stops give their own codes,
24 and 19. Output and exit give 7 and 13. An indirect call checks the address and signature before issuing the
primitive. The last available private step can issue any of these faults.

The rest of the pipeline is the one every C program takes. Until 2026-12-01 a program from `bennett-cc` that used
no marker skipped the marker interface's classification, which every other module ran: measured on Grover over
SQLite (the example linked with the amalgamation and musl at `-O0`, 5.8 MiB of bitcode, the same input both times),
the front took 382 s wall and 367 MiB peak resident memory with the classification and 63 s and 230 MiB without,
and the two device programs differed only where the optimiser kept one more 4-byte constant table. The
classification was removed with the marker interface; no module runs it.

Tests (`front/tests/tests/handles_translate.rs`): one C program of 86 cases through `bennett-cc` and
`bennett-front` four ways, at `-O0` and `-O2`, with the operands of the calls under test written as constants and
passed through `volatile` objects (run-time values at both levels); the four device programs give each case's one
outcome on three seeds: a result, or the first failing check's fault in the order of `docs/HANDLES.md`, section 5
(every check of every primitive but `out_of_handles`, each field check of 6.2, list order, the angle before the
handle, the kind before everything), the applied function's codes in its fault register (1, 2, 7, 8, 13, 19, 24),
and the marks: constant operands at `-O2` (a constant handle, function address and angle among them), slots in the
run-time form, `applied func` on exactly the nine functions of type one pointer parameter and no result (`void *`
and `int *` parameters alike) and on no other (`int64_t (int64_t)`, `void (uint64_t)`, `main`, the helpers). One program of one call of each kind
has exactly one interface instruction per call at both levels. The conforming program of `handles_front.rs` runs
under every option of the baseline's table.

**The milestone programs on the device** (`front/tests/tests/handles_device.rs`). The thesis program, Grover over a
C predicate and Shor for 15 (`examples/*.c`) are linked with musl by `rt/musl/link.py`, every unit through
`bennett-cc`, and run on the simulator, at `-O0` and `-O2`, with three seeds. Each is built twice, as section 7 of
`docs/HANDLES.md` says: a measuring build with every budget unbounded, whose step report (D16) gives the most steps
each `apply` used, and a result build with those counts, which prints what the measuring build prints, seed by seed;
with one step less, an input of that `apply` ends at the budget. Both levels print the same with every seed. What
they print is in the stand-in's comparison class: the thesis program's eight shots each measure `q = 0, r = 1` or
`q = 1, r = 0`; Grover prints the stand-in's line, `iterations 12, measured 235, is_marked = 1`; each `y` Shor
measures has nonzero probability in the stand-in's table for its exponent register, and the last line is `15 = 3 x 5`. The
distributions themselves are compared as well, since a wrong oracle can print lines of that class (a period-2 oracle
for Shor gives `y` = 0 or 128, and both factor 15): just before the first measurement after each `apply` of the
measured register's width, the test reads the probabilities of that register's values from the simulator's state (a
snapshot of a replay with the same seed, taken only before the steps that reduce the stored configurations; the
register's head column from its handle, its qubits through the wire table) and compares them with the stand-in's
table within 10^-6, the stand-in printing six decimals: Shor's exponent register in every attempt with 1/4 each on
0, 64, 128 and 192; Grover's search register with the stand-in's table (235 with probability 0.999947); the thesis
program's `q` and `r` jointly, 1/2 each on `q = 0, r = 1` and `q = 1, r = 0`, in every shot, where the stand-in
gives `q` 1/2 each and `r` the negation of the `q` it measured with certainty. The test runs Shor with a period-2
oracle (base 4 in the applied function) and asserts that the printed checks pass and the distribution check fails.
The budgets measured on the device, at `-O0` and `-O2`: `negate` 17 and 17 steps, `is_marked` 21 and 21, `modexp`
100 and 99 (the stand-in counts its own steps, `docs/HANDLES.md`, section 7).

**Their counts.** The result builds also run on the counter with every `apply` compiled by the gate emitter. Each
program measures its fault register after every `apply` (`bq_faults_check`); with the counter's default synthetic
bits that measurement can read a nonzero code, and then the program ends at that check, returning 4, after
the `apply` before it and whatever the program printed until then. At seed 0 each program ends at its first
check, before any result, after 8 gates for the thesis program, 575 for Grover and 5,758 for Shor at `-O0`; at
seed 7 the thesis program prints its first shot and ends at its second check, after 16 gates. Whether and where
the synthetic bits stop a program depends on the seed, so the test counts alongside a simulation (`--count-outcomes simulated`, `CountingAlongside`), whose outcomes are
the state's: each program runs to its end with the output checks of the simulator's runs, and the test asserts
the counts below and each seed's printed result. Measured, the same at `-O0` and `-O2` with every seed:

| Program | Each `apply`'s circuit | Whole run |
|---|---|---|
| Thesis program (`negate`, 8 shots) | definite, 0 Toffolis, 1 scratch qubit | 40 one-qubit, 24 two-qubit, 0 Toffolis, peak 8 qubits |
| Grover over a C predicate (`is_marked`, 12 iterations) | definite, 156 Toffolis, 175 scratch qubits | 682 one-qubit, 4,680 two-qubit, 2,016 Toffolis, peak 189 qubits |
| Shor for 15 (`modexp`, 3, 1 and 3 attempts with seeds 1, 2 and 3) | in place, 1,552 Toffolis, 16 scratch qubits | per attempt 978 one-qubit, 3,276 two-qubit, 1,552 Toffolis; peak 33 qubits |

At both levels Shor's `modexp` has the register form's in-place cost. At `-O2` clang inlines
`powmod` into `modexp`. The proof follows the block's fixed address through the loads of the base and
modulus, then the carried values through the loop and the store into the output field. At the measured
99 steps every exponent completes. At 98, exponent 255 still returns the budget fault. At both 99 and
100 steps, seed 2 factors 15 into 3 and 5 on the first attempt and gives the counts above. The register
form compiled at `-O2` needs 100 steps for every exponent to complete. At that budget its in-place
circuit is 962 one-qubit gates, 3,236 two-qubit gates and 1,552 Toffolis, with 16 scratch qubits.
It peaks at 37 qubits in isolation and 47 in the Fourier harness. The value proof selects it over
control gates because Toffolis fall from 3,144 to 1,552 and scratch qubits from 496 to 16.
CNOTs rise from 518 to 3,236 and isolated depth from 3,194 to 3,695.
At budget 96 the step machine still handles the budget faults.

<a id="shor-baseline"></a>

**Shor for 15 and 21 against the hand-built circuit** (`front/tests/tests/handles_shor_baseline.rs`). The
benchmark of textbook hand-built circuits, like for like, in the handle interface: `shor15.c` and `shor21.c` at
`-O0` and `-O2` with their measured budgets (100 steps for each at `-O0`, 99 at `-O2`), and two circuits for the one `apply` of
`modexp`: the gate emitter's, and the hand-built modular exponentiation (`crates/emit/tests/support/shor/baseline.rs`:
controlled modular multiplications from ripple-carry modular additions of constants) bound to the same exponent
field, residue field, fault register and scratch. Both are checked bit by bit on all 256 exponents with a zero and
a patterned destination; in the first attempt, just before the exponent register is measured, each state equals
the device's direct evaluation within 2 10^-14 (measured: 0 and at most 1.7 10^-16) and the exponent's distribution the exact Fourier sum. The whole
program then runs on the counter alongside a simulation with each circuit, and the two print the same lines seed
by seed. The test asserts the table; a changed count fails, and the emitted circuit must stay within twice the
hand-built one in Toffolis and in the whole run's peak. The circuits are counted alone in the old register form's
layout (eight exponent, eight output and five fault qubits, then scratch), after the cancellation of adjacent
identical Toffolis, and are the same at both levels:

| N, base | Circuit | Toffolis | Isolated peak | Scratch | Depth | Whole run per attempt (one-qubit, two-qubit, Toffolis) | Whole-run peak |
|---|---|---:|---:|---:|---:|---|---:|
| 15, 7 | emitted, in place | 1,552 | 37 | 16 | 3,695 | 978, 3,276, 1,552 | 33 |
| 15, 7 | hand-built | 1,552 | 37 | 16 | 4,015 | 978, 3,596, 1,552 | 33 |
| 21, 2 | emitted, in place | 9,240 | 40 | 19 | 22,459 | 5,138, 19,085, 9,240 | 37 |
| 21, 2 | hand-built | 9,240 | 40 | 19 | 24,059 | 5,138, 20,685, 9,240 | 37 |

The emitted circuits are the register form's rows above: the handle form loses nothing. The whole-run peak is the
exponent, residue and fault registers and the scratch. Run
`front/test.sh --test handles_shor_baseline -- --nocapture` to repeat the comparison.

**Grover over SQLite on the device** (`front/tests/tests/handles_sqlite.rs`). The example
(`examples/grover_sqlite.c`) and the pinned SQLite 3.54.1 amalgamation (its SHA-256 checked) are two units
of one link by `rt/musl/link.py`, every unit through `bennett-cc`, with SQLite's default Unix VFS, musl's normal
allocator and `SQLITE_THREADSAFE=0`, `SQLITE_OMIT_LOAD_EXTENSION`, at `-O0` and at clang's default `-O2` (its
vectorisers on), the two levels one after the other. As for the milestone programs, a measuring build with the one
budget `query` unbounded gives `B`, the most steps an input of any `apply` used, bind, step, read and reset and every
call they make together; the result build with `B` prints what the measuring build prints with three seeds, with no
input of any `apply` at the budget and no fault counted; a build with `B - 1` ends an input of the first `apply` at
the budget and counts faults. On the result build, at every `apply` (six per run, 16 inputs each), a replay with the
same seed checks that all of ordinary memory after the `apply` step equals what it was before, byte for byte, and
that the fault register given to it holds 0 with certainty; after the first, the ID register and the flag hold each
of the 16 IDs with probability 1/16 and the flag the query gives it (only ID 15, the Higgs boson, matches). Just
before the final measurement of the ID register its distribution equals the native stand-in's within 10^-6, and
the line printed is the stand-in's, seed by seed, at both levels. Measured: `B` = 5,718 steps at `-O0` and 6,432 at
`-O2`; the whole test took 2,101 s wall and 2.3 GB peak resident memory. It needs the amalgamation and half an
hour, so it is in the heavy tier (`SQLITE_DIR=<dir> front/test.sh --test handles_sqlite -- --ignored`). The
default run makes the same checks on a witness of the same shape without SQLite (`front/tests/handles/query_grover.c` and
`query_witness.c`, two units: a table of 16 rows on the heap, a statement whose bind, step, read and reset are
reached through a table of function pointers in ordinary memory, a checksum that clang `-O2` vectorises into a
reduction, a floating-point comparison; only ID 11 matches), `B` = 327 at `-O0` and 282 at `-O2`, in about
3.5 minutes; with the truth table changed to ID 12 the test fails at the first `apply`.

The simulator holds a released register's qubits as unnamed columns (the partial trace kept exactly), so a register
released while entangled keeps its values in the state: Shor for 15 releases its residue register (4 values) in
every attempt, and the number of basis configurations grows fourfold per attempt: at most 256 in the first, 4,096
measured in the third. The test allows 2^16, five attempts; its seeds need at most three.

## Front end

- Funnel shifts and byte swaps are lowered after the front's own analyses (it inverts them), and a funnel
  shift is lowered without a shift by the full width, which is poison in LLVM: the front runs LLVM's
  simplifier on lowered code to prove things.
- The front's tests run the executor optimised (`[profile.dev.package.bennett-exec]`): they enumerate
  2^16 argument values per program.
- `alloca` results are 8-byte aligned; `front` makes a wider alignment by allocating more and rounding up. A
  `byval` parameter is copied by the callee on entry. Initialisers are written byte for byte at any width.
- The front collects `llvm.global_ctors`/`llvm.global_dtors` and explicit `.init_array[.N]`/`.fini_array[.N]`
  contributions into arrays in the order a native static link of the same module gives: LLVM emits globals in
  module order, the special arrays' entries (stable-sorted by priority, clamped to 65535) into the section named
  by their priority, an `llvm.used` (`retain`) object into a section of its own and any other object into the
  section of its name; GNU ld places numbered sections by priority, ties by name, then the plain sections in input
  order. Same-priority order is unspecified in C, and `llvm-link` (like LTO) moves the special arrays first, so a
  linked module can order ties differently from separately compiled objects. References to any of
  `__init_array_start/end` or `__fini_array_start/end` that survive the front's optimiser give C startup ownership
  of both arrays: the front defines their bounds, including empty arrays, and C calls them. The optimiser sees the
  bounds as a native compile does, as undefined linker symbols; the front defines them only after it, as the
  linker does. So a reference cannot vanish because a read of the array was folded into a direct call (there is
  nothing to fold), only with code that is dead or a value that is unused. Otherwise it wraps
  `--entry` (default `main`; give the run the same entry, `bennett run --entry`), calls constructors first and destructors after a normal return, in reverse array
  order. Recursive entry calls call the original body. `exit` does no automatic cleanup: the C library must run
  its exit sequence first. Associated-data constructor records, `!associated` section objects, address-taken or
  over-aligned section objects/bounds, nonnumeric section suffixes, old `.ctors`/`.dtors`, `.preinit_array`, and
  `.init`/`.fini` code sections are refused by name; they need linker semantics not supplied here. A missing
  automatic entry is refused rather than dropping startup.

## Not yet

The handle interface's front end ("The declaration check" above):

- **`out_of_handles` is not tested through C.** It needs 2^64 - 1 allocations; the device's own tests cover the
  check. Route: none needed beyond the device's.
- **The mark says where a function was compiled, not that nobody forged it.** LLVM text written by hand can attach
  `!bennett.cc` to a function. The mark guards against a unit that skipped the driver by accident (a link by hand,
  an archive, a premerged module), not against IR made to pass. Route, if needed: `bennett-front` takes the program's
  units itself and runs the driver's check on each before it links them.
- **`-fsanitize=undefined` can refuse a conforming unit.** With `-fsanitize=unreachable`, clang 18 removes
  `noreturn` from a primitive's declaration where it emits a call of it, so a unit that does not call every
  noreturn primitive the baseline calls differs from the baseline (rule 3) and is refused by name. The device has no
  run-time library for the sanitizer. Route, if needed: a baseline per set of primitives the unit calls.
- **A `const` or `pure` pointer declared `const` is refused** (rule 4): clang folds its calls into direct calls that
  carry the claim before any pass, and in the unit's IR they cannot be told from calls through a redeclaration.
  Route: write the pointer without `const` (it is then a call through a pointer, whose claim is removed).
- **The table of the baseline's options is short.** A unit compiled with a code-generation option the table does not
  name, and for which clang puts something on a primitive's declaration or call, is refused by name (the refusal
  lists the withheld options). Measured and added on 2026-11-28: `-O4`, `-pg` and seven x86 target features
  (`-mavx2`, `-msse4.2`, `-mfma`, `-mbmi2`, `-maes`, `-mpopcnt`, `-mno-avx`); every other `-m` feature option,
  and the options of other targets, are still refused where they put something on a call. Route: add the option to
  `front/src/driver/BaselineOptions.cpp` once a measured program needs it, after checking that it reads no file and
  defines no macro of its own choosing.
- **A pass plugin runs in the optimisation after the check** (`-fpass-plugin=`, in the user's options or a
  configuration file): the optimiser is trusted, and a plugin is code the user adds to it, which can remove a call
  as a compiler of the user's own could. Not measured. Route, if needed: refuse plugin options for the
  optimisation run by name.
- **Options that write files beside the output** (`-MD`, `-save-temps`) write them beside the driver's temporary
  files, where they stay (measured for `-MD`: two `.d` files in the temporary folder). Route: pass the user's
  output name to clang for those, if a build needs them.
