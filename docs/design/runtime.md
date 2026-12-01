# C runtime and floating point

- [Floating-point lowering](#floating-point-lowering)
- [Run arguments at the musl boundary](#run-arguments-at-the-musl-boundary)
- [Files, clock and entropy at the musl boundary](#files-clock-and-entropy-at-the-musl-boundary)
- [Floating point (decided 2026-11-15)](#floating-point-decided-2026-11-15)
- [Floating-point tests](#floating-point-tests)
- [Not yet](#not-yet)

## Floating-point lowering

- **Floating point** (`SoftFloat.h`) is what LLVM's soft-float legalisation does for a machine without
  floating-point hardware, as a pass over LLVM IR: each `float`, `double` and `long double` (x87 80-bit)
  operation becomes a call of the compiler runtime-call interface, the libgcc names (`__adddf3`, `__ltsf2`,
  `__fixdfsi`, `__mulxf3`, `__extenddfxf2`, ...) and for the rest the C library names of LLVM's
  RuntimeLibcalls.def (`sqrt`, `fma`, `floor`, `fmin`, `sqrtl`, ...); comparisons follow
  `softenSetCCOperands`. The routines a program needs are linked from a runtime bitcode with LinkOnlyNeeded,
  renamed so that a program's own function of the same name is never redirected, and internal, so the
  optimiser inlines and folds them; then every floating-point type becomes the integer of its width
  (`x86_fp80` is `i80`), and the front checks with the data layout that no size, alignment or struct field
  offset moves. `fneg`, `fabs`, `copysign` and `is.fpclass` are bit operations (`is.fpclass` as LLVM's
  x86-64 back end expands it, mask by mask, so the class of a noncanonical long double is native's:
  `FpClass.h`); `fmuladd` is unfused, as x86-64 without FMA computes it natively; `fma` is fused.
- **Where C leaves a choice, the native program's** is taken: `fmin`/`fmax` are clang's x86-64 expansion
  (`isnan(x) ? y : y < x ? y : x`, so of two equal zeros the first), and under `FENV_ACCESS` glibc's, which
  the native program then calls; `fminl`/`fmaxl` are glibc's, which the native program calls; an out-of-range
  conversion to an integer goes through the integer LLVM's x86-64 back end converts to (SSE 32 or 64 bits,
  x87 16 or 64), so it gives what native code gives.
- **The floating-point environment** is the runtime's state, ordinary memory of the program, and it is x86's: two
  units, SSE for `float` and `double` and x87 for `long double` (as clang's x86-64 code computes them), each with
  its own rounding mode and six status flags (the five IEEE exceptions and x86's denormal operand), which every
  routine reads and raises in its unit as x86's instructions do. The guarantee covers the rounding modes and
  ISO C's five exceptions, exact and compared bit for bit with the hardware; the denormal-operand flag, an x86
  extension outside ISO C, is carried as well as measured and is outside the guarantee, with its known gaps named
  (glibc's software `fmal`). In a program that links `<fenv.h>` the front
  calls `__bennett_x87_swap` around each x87-unit routine; libgcc's soft-fp `_Float16`/`__bf16` conversions take
  SSE's mode and split their flags as libgcc raises them. The C library's `<fenv.h>` (`rt/musl/fenv.c`) does what
  glibc's does with the two units, through the runtime's `__bennett_fe*` functions. A constrained intrinsic
  (`#pragma STDC FENV_ACCESS ON`, `strictfp`) is lowered as its plain operation, whatever its rounding and
  exception arguments, since every routine reads the current mode: a static rounding argument is LLVM's promise
  that the current mode is that one. A signalling comparison (`fcmps`: `<` under `FENV_ACCESS`) also raises
  invalid for a quiet NaN. `llvm.get.rounding` (`FLT_ROUNDS`) reads x87's mode and `llvm.set.rounding` sets both.
  A plain operation after a change of mode without `FENV_ACCESS`, which C leaves undefined, rounds in the current
  mode, as the hardware does for every operation the compiler did not fold. Not carried, and a named fault in
  `fesetenv`: traps (an unmasked exception), x87 precision other than extended, flush-to-zero and
  denormals-are-zero, and reserved MXCSR bits. Memory effects that clang gave a strict function for the
  environment (`inaccessiblemem`) are widened to the runtime's globals, so the optimiser does not merge two calls
  across a change of mode. Cost: a program that never names a `<fenv.h>` function does not link it; the front
  then emits no swap, deletes every write to the flags and LLVM folds the modes to "to nearest", so its routines
  are those of a fixed environment and write no memory. In a program that reads the flags every routine writes
  them, so its floating point under a qubit branch or inside `apply` is refused by name as any memory-writing
  call there is.
- **The default runtime** is Berkeley SoftFloat 3e with the x86 SSE specialisation (`rt/softfloat`, measured
  in `rt/softfloat/README.md`); `long double` is computed at x87's full 64-bit precision. `--float-runtime`
  swaps the runtime at link time. Its global state is the floating-point environment (above). Runtime calls
  on constants are evaluated after the optimiser, so a rotation's angle may be a computed constant; not in a
  program that sets the mode or reads the flags, since LLVM's Evaluator would read their initial values.
- **Complex multiply and divide** (`Complex.h`): clang's calls of `__mulsc3`, `__divsc3`, `__muldc3`,
  `__divdc3`, `__mulxc3`, `__divxc3` go to libgcc's own sources (`rt/libgcc`, GCC 13.3.0 vendored unmodified,
  decided 2026-11-16), which are ordinary C on floating-point values: the helpers a program calls and does not
  define are linked from `complex-runtime.bc` before floating point is lowered, internal, and lowered with the
  program. `--complex-runtime` swaps them. All six are self-contained, including `__divxc3`; no C
  library is needed. Native references use the same libgcc release. Raw NaN-bit agreement remains a
  separate measurement from the non-NaN exactness guarantee (`rt/libgcc/README.md`).
- **Refused by name**: `frem` and the C library's functions (`sin`, `pow`, `strtod`, and `sqrt` under the
  default `-fmath-errno`, since errno is the C library's); operations on `__float128` (moving it is fine);
  conversions to and from integers wider than 128 bits; `powi` on `_Float16` and `__bf16` (natively the C
  library's `powf`); a strict function (`#pragma STDC FENV_ACCESS ON`) that holds any value of a 16-bit floating
  type, `_Float16` or `__bf16` (an operand, a result, a conversion, a reinterpretation or a move), one rule
  drawn by type, since there clang 18's x86-64 back end itself gives no determined result (the `_Float16` encoding
  for a `__bf16` result, most `__bf16` operations not compiled, results that differ between `-O0` and `-O2`: `fabs`
  of a signalling `_Float16` NaN, the sign of a `__bf16`); an operation whose result depends on the subnormal mode
  (arithmetic, comparison, conversion from floating point, every intrinsic but `fabs`, `copysign` and
  `is.fpclass`) in a function that promises a mode other than IEEE through `denormal-fp-math` or
  `denormal-fp-math-f32` (`-fdenormal-fp-math=preserve-sign`, `positive-zero`, `dynamic`), since SoftFloat
  keeps subnormals where the promised environment flushes them (`Denormal.h`); moves and those bit operations
  stay accepted. Route: flush-to-zero and denormals-are-zero in the runtime's state beside the rounding mode.
- **Beyond SoftFloat**: conversions to and from 128-bit integers follow libgcc's routines on x86-64 step for
  step, so out of range they give what the native program gives; `fmal`, which SoftFloat lacks for the
  80-bit format, is written over SoftFloat's primitives and rounded once by its own rounding, and agrees
  with glibc's; `_Float16` and `__bf16` are computed in `float` and rounded back after each operation, as
  LLVM's x86-64 back end computes them without half-precision hardware (`rt/softfloat/README.md`). A
  runtime routine that returns an aggregate returns it as one integer, so no result comes back through
  memory.

## Run arguments at the musl boundary

With musl linked, `main` receives the run's arguments as C strings: the strings after the first `--` of
`rt/musl/link.py`'s command line are `argv[1]`, `argv[2]`, ..., and `--argv0 S` replaces `argv[0]` (default
`prog`). They are the host's
exact bytes, so an empty string or bytes that are not UTF-8 arrive unchanged; a NUL cannot be one. `argv[argc]` is
a null pointer and the environment is empty, as before. The count and the strings, NUL-terminated and contiguous,
are writable data of the run image (`rt/musl/start.h`), the strings in an area whose size is a link parameter
(`--argument-bytes`, 4096 bytes by default): the strings with their NULs must fit, and a relink with other arguments
and the same area changes the image's data only, not one instruction, so an applied function given the same
inputs takes the same steps in both images. A caller that reads `argc` or `argv` can give it other inputs, and the
whole run's step count can differ, because start-up reads the strings. Being writable, neither value can be taken into code by an optimiser. Start-up builds the rest as
Linux lays out a new process's stack, in one array of pointers on its own frame, which lasts until exit: `argv`,
its null pointer, the environment's null pointer and the auxiliary vector, because musl's start-up finds the
environment at `argv + argc + 1` and reads the auxiliary words after it; the array takes `8 * (argc + 8)` bytes of
the stack. The arguments are part of the run input like the clock start and the entropy image: `link.py` writes
them into the same generated file, start-up reads only that data, and the same image gives the same run.
`link.py` receives each argument as one string of its own command line, so the host's limit of 128 KiB per string
bounds it as it bounds the native run (`--argv0=S` spends eight bytes of that on its option name); the host's limit
on the whole command line (about 2 MiB with the default stack limit) also counts `link.py`'s options and
environment, so the longest list `link.py` accepts is somewhat shorter than the longest native one. A program reads, for example, a measured
step budget with `strtoul(argv[1], ...)`. Changing an argument means relinking, as for the other images; passing
arguments to `bennett run` without relinking needs the separate image loader below.

## Files, clock and entropy at the musl boundary

`rt/musl/vfs.c`, `devices.c` and `models.c` carry the earlier workspace's ordinary C models
(`docs/SALVAGE.md`, section 1; provenance and retained licence: `rt/musl/CARRIED.md`). They run on
the device; they never call host files, host time or a host random generator. There is no executor
special case: namespace entries, inodes, sparse 4096-byte pages, open descriptions, shared offsets,
descriptor flags, cwd, umask, the clock's read count and entropy's byte position are ordinary memory.
A file's largest size is `LONG_MAX` bytes, as on tmpfs, and any write may reach it. As in Linux, a write's own
position (the descriptor's, or `pwrite`'s offset) plus its count beyond `LONG_MAX` is `EINVAL` first, even when the
write appends; a count of zero then returns 0; only after that does an appending write start at the file's size,
where it is shortened at the limit and `EFBIG` if it starts there. Stores and allocator changes are journalled by the existing machine. Un-running a read restores its
buffer and consumption position; un-running a write restores file bytes, length and offset.

A system call takes its scalar arguments as Linux does, each converted to the type the call declares before
the call looks at it (an `int` or `unsigned int` keeps its low 32 bits; `rt/musl/arguments.h`), and the
program's structures too: each input structure is copied whole into the
runtime's own memory before any value is checked, only the copy is checked, and each output is written once the
result is known, after the inputs are read and checked, so an output that aliases an input behaves as natively;
no entry reads a field of the program's structure in place. One helper copies in and one copies out
(`rt/musl/copy.h`). Device memory and a native address space are different spaces, so they agree on what is
readable only for live objects, null and the lowest addresses, and ranges Linux refuses whatever is mapped. As in
Linux a range is checked in two stages: where the call checks it, a range that wraps or ends above the top of the
user address space (2^47 − 4096 on x86-64; Linux's `access_ok`) is `EFAULT`; where bytes are touched, a range
starting below address 16 is `EFAULT` with nothing transferred, and any other byte is read or written, so one at
the end of device memory stops the run there with the named fault `out_of_bounds` (natively `EFAULT`; the runtime
does not know the memory size). A structure copy does both stages; a data buffer's first byte is checked only
where bytes move (none at the end of a file, for a directory or `/dev/null`), and one call transfers at most
Linux's `MAX_RW_COUNT` bytes. A position plus a count beyond `LONG_MAX` is `EINVAL`, as in Linux's
`rw_verify_area`: `read`, `write`, `pread` and `pwrite` check the whole count before they cap it; `readv` and
`writev` cap each length first and check the file's position plus the capped total. Each call checks in Linux's
order around these copies (`rt/musl/README.md`, "Structures in system calls", has the list); `readv` and `writev`
copy their array element by element, checking each length as it is copied, then every element's range before any
transfer, as Linux's import of a vector does, and keep the copies in their own frame, sized for the count. Route
for the named stop: the memory size given to the program. A path string is copied in the same way before the call
looks at it, byte by byte up to its NUL and at most `PATH_MAX` bytes (`ENAMETOOLONG` beyond, as Linux's `getname`).

The maintainer's 2026-11-16 decision fixes the inputs: unsigned 64-bit clock start (nanoseconds), and
an exact seeded entropy byte image. Reading the clock returns `(start + reads_so_far + slept) mod 2^64` and
increments the count once, where `slept` is the nanoseconds slept so far, and is left out for the CPU-time
clocks (natively a process's CPU time does not advance while it sleeps). The clock is not execution time: no
instruction or scheduler tick advances it. The clock ids accepted by the model share this counter.
Sleeping is the one other thing that moves it, as an expansion of that decision: `nanosleep`, `sleep`, `usleep`
and `clock_nanosleep` add the requested duration to `slept` (an absolute sleep what is left to its target,
nothing for one already reached) and return at once with nothing remaining. `slept` is ordinary memory like the read count, so undo restores it and
an `apply` discards it; no host time is read. A sleep that natively never ends (a positive wait on the process's
CPU-time clock; 2^64 nanoseconds or more) and one whose native result is the host's (the alarm clocks) are
refused by name; invalid arguments give Linux's errors in its order, the request copied in as every structure is
(above), so one past the end of device memory is the named stop `out_of_bounds` whatever its fields hold
(`rt/musl/README.md`, "Sleeping"). Timers (`alarm`, `setitimer`, `timer_*`, `timerfd`) are not implemented
and stop by name at run time; `timer_create` is the runtime's own stop (`rt/musl/timer.c`, an archive member in
place of musl's, which links thread code the front does not translate). Route: an expiry is a value of the same clock; a sleep or a clock read that carries the clock
past it makes the timer expire at that point. A signal timer delivers its signal there through the existing
delivery of self-sent signals; a `timerfd` becomes readable with its count of expirations and sends no signal. A
relative sleep interrupted by the signal returns `EINTR` with the remaining time, an absolute one `EINTR` with
that output untouched. That is what a native program sees whenever its timing is set by its sleeps rather than
by the speed of its computation. `clock_getres` reports one nanosecond and
consumes no read; invalid ids consume none. `gettimeofday` divides nanoseconds into seconds and
microseconds, `time` into seconds. Entropy is a finite tape shared by `getrandom`, `getentropy`,
`/dev/random` and `/dev/urandom`. Exhaustion is a named `unreachable` fault before any destination or
position changes; readv preflights the whole tape request. This is an input image, not a PRNG or a
claim of cryptographic entropy. The measurement seed remains independent.

`rt/musl/link.py --clock-start N --entropy-image bytes.bin --file-image files.json` supplies a run
image. The JSON maps canonical absolute regular-file names to hex bytes, with parent directories
created automatically. Defaults are clock zero, empty entropy, and no user files. Images currently
enter at link time; changing them requires relinking. They are inputs even if LLVM specialises a
constant load. A future separate image loader can preserve these semantics with a symbol/relocation
map and mutable input bindings; it needs no change to clock or file semantics. Initial file installation
is lazy at the first device syscall, guarded by ordinary memory, so constructors see the supplied files
and full reversal restores the reset image including its initialisation guard.

The VFS supplies open/openat/creat, close/dup, scalar and vectored IO, positional IO, seeks, stat,
fcntl descriptor/status flags, truncation, readlink/readlinkat errors for the present non-symlink
namespace, directories/cwd, rename/unlink, chmod/umask and sync over
memory. `/dev/null` and `/dev/zero` are present. Standard fd 0 is empty, fd 1 is the existing journalled
console, and fd 2 retains its explicit nonempty-write fault even through duplication. Closing a standard
fd makes its number reusable. There is no disk backend without a use for one; block devices, locks,
links/symlinks, directory enumeration and unmapped system calls remain named faults, with the route
for each in `HANDOFF.md`, "Debts". Metadata uses a model device/inode identity, root ownership and zero
timestamps, rather than borrowing host-dependent values. This does not implement all Linux filesystem
semantics; permissions, metadata and namespace lifetime debts are recorded there.

**Heap exhaustion is the fault `out_of_memory` (19), never a null result.** The arena (`--arena-bytes`) holds
the break, growing up, and anonymous mappings, growing down. A growth of the break or a fresh mapping it
cannot hold, a request larger than the whole arena included, calls `_Noreturn void
__bennett_out_of_memory(void)`, which the front lowers to the terminator `fault out_of_memory` (checked like
`__bennett_exit`: declared, no parameters, `noreturn`, no attribute that lets LLVM remove the call). Every
allocation of musl and of the file model ends in one of those two, so `malloc`, `calloc`, `realloc`,
`aligned_alloc`, `strdup`, stdio's buffers and a program's own `mmap` or `brk` never report exhaustion as
null or `ENOMEM`: a program's check of the result is never reached, so the device's finite arena cannot
send it down a path the native program does not take, other than ending with a resource fault. Like every
fault it ends the run at once: the console keeps the bytes written before it; stdio is not flushed and no
`atexit` handler runs. Requests musl rejects by arithmetic on the arguments alone, before any system call
(`malloc` of at least `SIZE_MAX/2 - 4096` bytes, an overflowing `calloc` or `reallocarray` product,
`aligned_alloc` beyond its limits, `mmap` of `PTRDIFF_MAX` bytes or more), stay null with `ENOMEM`, as
natively: they do not depend on the arena. A request below those limits that no real host could satisfy
either is the fault, since the device does not know the native host's limit. A failure of the remaining
heap may also leave partial state behind no longer: nothing runs after the fault.

For the smallest positive subnormal double, musl currently prints `0x1p-1074` with `printf("%a")`.
glibc prints `0x0.0000000000001p-1022`. Both spellings conform to C. Matching glibc through
musl's hexadecimal formatting path is a low-priority debt (`rt/musl/tests/printf_hex_float.rs`).

`rt/musl/test-devices.py` is separate from the fast suites. It compares determined file results with
native from the same byte image, clock conversion/wrap and tape consumption with an independent
native C arithmetic oracle, and runs each device fixture forward and back against the executor's entry
snapshot. Runtime-specific tests are compiled without vectorization.

## Floating point (decided 2026-11-15)

Decided by the maintainer on 2026-11-15: floating point is Berkeley SoftFloat 3e behind the compiler runtime-call
interface (the libgcc names), swappable at link time, for `float`, `double` and the x87 80-bit `long double`.
The reason: it covers `float` and the 80-bit format, it is a verified reference, and it needs no hand port. The
original Bennett.jl's branch-free routines are kept as a later, cheaper alternative for the optimiser, to be
checked bit for bit against SoftFloat. Mathematics functions (`sin`, `exp`, `pow`, ...) come from the C
library's own code; `sqrt`, `fma` and the other functions IEEE 754 defines exactly (rounding to an integer,
`lround`, `fmin`, ...) from SoftFloat, also when the program calls the C library's by name (`rt/musl/math.c`).

Non-NaN results agree bit for bit with the native x86-64 build. Two NaN results agree when each
carries the payload (the extra bits of a NaN) of an operand's NaN, quieted if needed, or of the
default NaN that an invalid operation produces. Their signs may differ. Including the default NaN
accounts for 1,476 of 164,096 `__divdc3` test cases that would otherwise disagree.
Measured against this machine's SSE
and x87 (`rt/softfloat/tests/softfloat.rs`): no other difference in any operation or conversion, NaN bits
included, except for out-of-range conversions, which C leaves undefined. Under each of the four rounding modes,
with the exception flags, the same holds (`rt/musl/tests/fenv.rs`): out of range a conversion raises
invalid as natively, and when two or more operands of `fma` are NaNs which comes back stays unspecified. `long double` encodings no arithmetic
produces (pseudo-denormals, unnormals, pseudo-infinities, pseudo-NaNs, written through memory) are read as x87
reads every operand: a pseudo-denormal as the denormal of the same value, the others as invalid operands
giving x87's indefinite (`rt/softfloat/README.md`, "Noncanonical long double operands"). Where the native
program calls software rather than x87 instructions (glibc's `fmal`, libgcc's truncations to `_Float16` and
`__bf16`), that software reads such encodings at face value, and the device differs there. glibc's `roundl`
and `roundevenl` are software too; the runtime's follow their bit operations on these encodings.
`powi(x, 1)` returns its argument's bits, noncanonical ones included, as libgcc's loop does
(`rt/softfloat/README.md`, "Independent conformance pass").

## Floating-point tests

Independent fp-front probes compare powi's extreme integer exponents, long-double rounding at each
binary point, and classification at all five widths against native `-O0` and `-O2` builds. Three
ignored minimal witnesses record lroundl/llroundl's unsupported-encoding differences and optimized
native bfloat signbit's incorrect zero. Input admission is also checked through stdin and files,
including preservation of an existing output on failure. Scope and counts: `rt/softfloat/README.md`,
"Independent fp-front follow-up".

## Not yet

Floating point: the strict 16-bit refusal is drawn on the function that holds the value after clang's inlining,
so a non-strict helper on `_Float16` or `__bf16` that clang inlines at `-O2` into a strict caller is refused
though native code computes it (an over-refusal, no wrong result: `rt/musl/tests/fenv.rs`,
`a_non_strict_half_helper_inlined_into_a_strict_caller_is_computed`, ignored). Route: check each operation in the
function it was written in, before the front's own inlining, from the debug location or a mark clang leaves.
