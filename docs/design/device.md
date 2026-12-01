# Device program, executor and simulator

- [The device program (`ir`)](#the-device-program-ir)
- [Running a program (`exec`)](#running-a-program-exec)
- [`apply`](#apply)
- [`apply` to a block](#apply-to-a-block)
- [Non-local jumps (`setjmp`, `longjmp`)](#non-local-jumps-setjmp-longjmp)
- [Return addresses (`__builtin_return_address`)](#return-addresses-__builtin_return_address)
- [Decided in code](#decided-in-code)
- [Releasing a register](#releasing-a-register)
- [The simulator's own stops and reports](#the-simulators-own-stops-and-reports)
- [Text form](#text-form)
- [Tests](#tests)
- [Not yet](#not-yet)

## The device program (`ir`)

A module is a list of functions, an initial memory image and a memory size.

- **Values** are integers of any width from 1 to 128 bits. A pointer is an integer address into one flat byte memory.
  A quantum register holds from 1 to 2^32 - 1 qubits (`crates/ir/src/types.rs`, `Qubits`); a qubit's
  index in it is a `u32`. Only the forms that read a whole register as an integer limit its width to the
  widest integer, 128: `measure` of the register (else `MeasureTooWide`) and the arguments and output of
  `apply` (else `RegionOperandTooWide`); a wider register is measured in slices of at most 64 qubits and
  applied to in parts copied into narrower registers with controlled X (`docs/SYNTAX.md`, "Registers are not
  integers"). Objects with more than 8
  bytes holding qubits are not built: only the marker interface, removed on 2026-12-01, wrote such objects.
  There are no floating-point values: floating point arrives as library code.
- **Functions** have typed parameters and at most one result. Bodies are basic blocks in SSA form with block
  parameters. Every name is resolved to a dense index when the module is loaded; nothing is looked up by name at
  run time.
- **Classical instructions:** constants; `add sub mul udiv sdiv urem srem and or xor shl lshr ashr`; `icmp`;
  `select`; `zext sext trunc`; `load` and `store` at a width, little-endian; `alloca` (frame lifetime, or until a
  `stackrestore` to a stack pointer `stacksave` gave, which is how a variable-length array in a loop is freed); direct `call`;
  **`call_indirect` through a function address** and `faddr @f` to take one; `ret`; `br`, conditional `br`, `switch`;
  `fault code`; `effect` (console byte output for now); `exit v` (a terminator finishing the whole run with the
  entry-return outcome, even from a nested call); `setjmp` and the terminator `longjmp` (non-local jumps, below).
- **Every operation is total.** A shift by at least the width gives 0. Division by zero, an out-of-bounds access, a
  bad indirect target, `unreachable` and an exhausted budget are *named faults*: part of the result, never a crash.
- **Quantum instructions**, issued by ordinary code: `qalloc w` and `qalloc i64 %w` (the width at run time),
  `qfree`, single-qubit gates
  (`x y h z s sdg t tdg rx ry rz p`, a rotation's angle a literal or an `i64` computed at run time,
  `Inst::RotateBy`) with an optional list of control qubits, each qubit in a register or at a
  bit of memory ("Qubits in memory", below), the gate or rotation whose kind is a code given at run time
  (`gate(%k)`, `rotate(%k, %a)`, `Inst::GateBy`; `docs/SYNTAX.md`, "Gate kinds at run time"), its
  controls written or read from a list in memory (`ctrl list(%p, %n)`, "Control lists" there),
  `measure` of a register or of bits at an address, and `apply`
  (below). Every allocation has a handle, its number among the run's allocations, from 1, never given again
  in the run. A register is named by a `qN` value, or by an `i64` value or constant holding its handle
  wherever a gate, a control or `qfree` names a register, with qubit positions given as literals or as `i64` values (`docs/SYNTAX.md`, "Handles as integers"). Each
  of these forms means the same as the form with that definite register and position written out; it adds the
  checks `bad_width`, `dangling_register` and `bad_range`, and a kind given as a code `bad_gate`, made from
  definite values before anything changes. `qwidth %r` gives the width of a register's allocation as an
  `i64`, a derived form: an ordinary value the program could have kept itself, read from the handle table,
  with nothing done to the qubits.

There is one instruction set for every tier. A tier is a way of running code, not a different language.

<a id="derived-forms"></a>

**Derived forms.** Some instructions are not among the model's primitives but are defined by a
straightforward expansion into ordinary code; none reads or acts on a qubit:

- `faddr @f` is the constant `f + 1` (a function's address). `call_indirect` compares its target with the
  address of each function of the expected signature and makes the direct `call` that matches; any other
  value is the fault `bad_indirect`.
- `stacksave` reads the stack pointer, an ordinary part of the machine state; `stackrestore` checks the value
  against the current frame's allocations (else `bad_stack_restore`) and writes it back.
- `retaddr N` reads the call position recorded in the frame `N` levels down, as a load from a call stack kept
  in memory would ("Return addresses").
- `setjmp` stores four words of ordinary machine state (frame depth and function, position, two stack pointers)
  into memory; `longjmp` checks them against the live frames (else `bad_longjmp`) and returns through the
  frames above, as a chain of returns would ("Non-local jumps").
- `exit v` is the stop of the run from any depth, with the outcome of a return from the entry; `effect` is
  console output and `fault NAME` a stop with a named fault, both ordinary code as they are.

## Running a program (`exec`)

- **Forward.** The executor counts one step per executed instruction and terminator. The program carries no
  metering code. A run may be given a step limit (`Options::budget`, `bennett run --budget`), a parameter of the
  run like its memory size.
- **Handles.** The executor keeps the allocation count and a table from each live handle to the simulator's
  register and its width (`crates/exec/src/handles.rs`); snapshots list the count and the whole table. A `qN`
  slot holds the allocation's number too, above the register's head column in its low 32 bits (no
  instruction reads a `qN` value), and every register operand is resolved through the table, so that both
  forms of `qalloc` are counted alike and a released register's value never names a later allocation. The
  simulator's own handle of a register (a column and a 32-bit count of the column's reuses, which wraps) is
  never read back from a slot. `qfree` retires the handle and
  journals the register and its width, so that undoing it restores the table entry; undoing an allocation
  takes the count back by one. Memory bytes that hold qubits ("Qubits in memory") are no allocations and take
  no handle.
- **Reverse.** In the simulator’s reversible mode each step appends to an undo journal exactly what it overwrites: the old value
  of a slot, the old bytes of a store, the predecessor of a control transfer, the stack pointer. Reversal pops
  the journal. A rotation by a computed angle is undone by the rotation by its negation, the angle read
  again from its slot, which holds the same value once every later step is undone. The journal is a few machine words per step and never holds a copy of the whole state. Console
  output goes to a tape and is unwound with it. Gates are undone by their inverses and an `apply` by applying
  it again; reversal past a measurement is refused with a named error.
- **Why reverse exists.** Keeping what each step overwrites makes a run on definite values reversible step by
  step. It is a cousin of the construction behind `apply`, not that construction: on qubits each step keeps the
  whole previous state, not only what it overwrote ([Why a device can carry it out](model.md#why-a-device-can-carry-it-out)). Un-running a whole
  program is worth having for its own sake, and "forward then back returns to the start" is one of the
  independent checks in the defence in depth: exactly in memory, slots, frames and output, and up to `f64`
  rounding in the amplitudes, since gates are undone by their inverses in floating point.
- **The simulator’s quantum state** stores basis configurations with nonzero amplitudes, using `f64`
  for each amplitude's real and imaginary parts. A stored configuration is a list of integers.
  A **column** is one position in that list holding up to 64 bits of a register. Wires allocated
  together (a register, or one allocation through the device interface) take consecutive columns, 64
  qubits each but the last, from the first column, the **head** of a register and the column its handle
  names: the first run of free columns long enough (`quantum.rs`, `reserve_columns`). The **wire table**
  (`wire_storage.rs`) says which wire names which bit of which column. It is a one-to-one map between
  the live wires and the bound bits, kept as runs of consecutive wires on consecutive bits, one per
  allocation less what releases took out, so it grows with allocations, not qubits. Every allocation and
  release goes through it, the controller's registers and the device interface's wire ranges alike, and
  a bit of a live column that no wire names is zero in every stored configuration, so a wire allocated
  again starts at 0. Snapshots list the wire table, so two states whose columns hold the same words but
  form different registers do not compare equal. `apply` reads and XORs a register of up to 128 qubits
  across its two columns. What an allocation adds (the column table, the wire table's masks of bound
  bits, the words of every configuration) is allocated fallibly before anything changes: a register whose
  columns the host cannot hold stops the run (`RunError::QubitStorage`), for one column as for many. The
  nodes of the ordered map that holds the configurations, and every other growth of the stored state (a
  gate's new configurations above all), are allocated infallibly: a host that cannot hold them ends the
  process with an allocation failure, no named stop ("Not yet"). A run on an external device stores no columns: the device receives each
  register as one range of wires. The simulator holds at most 2^32 - 1 qubits at once, what the counts
  in `Stats` hold; an allocation or an applied circuit's scratch beyond that stops the run
  (`RunError::QubitCount`), though each register may have up to 2^32 - 1 qubits. Columns for discarded
  qubits can remain alongside live columns. Tracing them out of the purification gives the live state.
- **The simulator’s `measure`** samples with a seeded generator and keeps only the configurations that agree with the outcome,
  rescaled. It names a register, or `N` bits at an address (`measure iN [ADDR]`, "Qubits in memory").
  The outcomes, in order, own the half-open intervals between the running sums of their weights, and the
  draw, in `[0, total)`, selects the one whose interval holds it (`quantum.rs`, `pick`). The simulator
  computes amplitudes in floating point, so an outcome of exact probability zero can still carry a
  computed weight. An outcome's interval is empty exactly when adding its weight leaves the rounded
  running sum unchanged; such an outcome is never returned. Any other is returned with the probability that
  the draw selects it: the fraction of the generator's values whose draw lies in its interval. That is about
  its weight, but an interval narrower than the step between consecutive draws can lie between two of them
  and then is never selected. The draw is the generator's uniform value times the total, which is
  faithful for the weights of a normalised state but not at the smallest scale of binary64 (two weights
  of the smallest positive value are not drawn equally often); no simulator state has such a total.
  A register of 65 to 128 qubits is sent to the device as two ranges of wires, measured in one draw.
- **Wires.** The controller names qubit `i` of the register whose head is column `c` by the wire
  `c * 2^32 + i`, so each register has a range of wires as long as the widest register; a device sees a
  register's allocation as one range of wires, whatever its width.

### What a device carries out

The executor's classical controller allocates zeroed wires (individually addressed qubits), issues named
gates with their target and controls, measures wires, discards them by partial trace or releases them
after clearing them to zero. It keeps track of wire identities, register handles and bytes holding qubits.
Measurement is the only operation that returns quantum data. The sparse simulator preserves its seeded
sampling of a whole set of bits in one draw. Each wire names a bit of a simulator column, so a measurement
or release can span columns or select part of one, and a release may name wires of several allocations.
A release is kept or removed whole, as `qfree` is ("Releasing a register"): if any of its bits is nonzero
in some stored configuration, all are kept, a column it names whole as an unnamed column, the bits it
names of another column moved to an unnamed column of their own; the remaining bits of a column stay live
where they are. Each such move needs a fresh column, also for a column whose named bits are zero when other
named bits are not, so a release of part of a column that is not zero can stop with the simulator's
`QubitStorage` (state unchanged) where the host cannot hold one more column. An empty range is a no-op for every command. A device can measure the individual qubits
in a set.

`Executor::run_on` runs the controller on a supplied device for modules without `apply`.
`Executor::run_on_with_apply` takes a gate compiler and invokes it when the controller reaches an
`apply`. `SimulatedDevice` is the sparse simulator behind the same device interface, sampling
measurements with a seeded generator as the simulator's own run does; a device that only records
commands forwards them to it and takes each measurement outcome from it. The simulator provides reversal, snapshots, configuration limits and release diagnostics.
Its default mode evaluates applied functions directly. Its gate mode runs the emitted X, CNOT and
Toffoli gates on batches of definite configurations, carrying each complex amplitude unchanged.
It verifies that scratch qubits (temporary circuit storage) are zero before installing the resulting state.
To report faulting applies and their weights, it sums the squared amplitudes of the input configurations
whose fault destination changed by XOR. Peak qubits include the circuit's private scratch
while the circuit runs.

## `apply`

`apply @f(args) -> out, fault budget B`. Each argument is an ordinary value or a register read as an integer;
`out` and `fault` are registers (`fault` at least 5 qubits wide) and may not appear among the arguments. The
function `@f` is the **applied function**; some fault and option names call it a *region*.

To pass bits from memory today, copy them into a register with controlled X gates, apply the
function, then undo those gates. Once C functions can take qubits through pointers, a derived
argument form will name bits at an address and expand into those steps.

`apply` must follow the rule for each instruction's step cost and effect in the [step specification](../APPLY-STEP.md).

**Meaning.** For each definite value `a` of the argument registers, run `@f(a)` for exactly `B` steps on a
private copy of memory as it stands, starting from a fresh frame above the caller's:

- if it has returned `r` by then: `out ^= r`, `fault` unchanged;
- if it has stopped with a named fault `c`, or has not finished (`c` is then `budget`): `fault ^= c`, `out`
  unchanged.

Then the private memory is discarded, undoing all writes. Calls that must share their writes run
inside one applied function. The arguments are unchanged, so on the arguments and the pair
(`out`, `fault`) `apply` is the unitary that takes `|a, y, z⟩` to `|a, y ⊕ r, z⟩` for the values `a` where `@f`
returns `r`, and to `|a, y, z ⊕ c⟩` where it ends with fault code `c`: a permutation of basis
configurations, which undoes itself when applied again with the same memory and the same `B`. Inside `@f` a
quantum instruction is the fault `quantum_in_region`, `effect` is `effect_in_region` and `exit` is
`exit_in_region`, each an ordinary stop of the run of `@f`. This is the lifted-oracle contract of the North
Star (§4.2).

The executor evaluates it directly (`crates/exec/src/region.rs`); that it does is a claim
about the tree, checked by its tests ("Tests"), among them an independent reference that carries out the
construction below on small functions. For each basis configuration of nonzero amplitude it runs `@f` on
that configuration's argument values, with an undo journal of its own, until it finishes or has taken `B`
steps (the next step is the fault `budget`; a run that finished earlier would only have idled), XORs the
result or fault code into that configuration's `out` or `fault`, and undoes the run. An `apply` is one step of
the run that executes it.

Control needs no special form at this level: `if (q) y = f(3)` is an `apply` whose argument is `q`.

**One bound for the whole applied function.** `budget B` is one bound on all the steps of `@f`, however its
loops and calls nest: a step of a loop inside a loop inside a callee counts against the same `B` as any other.
There is no bound per loop. `B` is an operand, so it may be an ordinary value computed at run time; like every
ordinary value it is definite when the `apply` executes, so the circuit a device runs for this `apply` (below)
is fixed before it starts. One clock covers all the steps.

## `apply` to a block

`apply F budget B, fault R, image(P, S), fields(Q, M), ctrl list(C, N)` (`Inst::ApplyBlock`,
`crates/exec/src/apply_block.rs`) is the handle interface's `apply` (`docs/HANDLES.md`, section 6), one
instruction whose every operand is a value given at run time: the function address `F`, the budget, the fault
register's handle, the image's address and size, the field list's address and count (40-byte entries of
6.1), the control list's (16-byte entries, "Control lists" in `docs/SYNTAX.md`). An *apply target* is a
function the device program marks `applied func`, with one `i64` parameter, the block's address, and no
result. `bennett-front` marks them from the compiled C signatures (D11; "Translating the handle interface"
in the [front-end note](front.md#translating-the-handle-interface)). The device does not recompute the set.

**Checks**, in the order of 6.2, from definite values, the first that fails ending the run with its fault
before anything changes: `F` an apply target (`bad_indirect`, the interface's `bad_function`); the fault
register's handle (`dangling_register`), its width at least 5 (`bad_range`); `1 <= S <=` the memory size and
`40 M`, `16 N` within 64 bits (`bad_argument`); the image's `S` bytes and the field list readable as ordinary
memory (`bad_argument`), then the control list (`bad_argument`, then each entry's handle and position);
each field in list order (`bad_argument` throughout): its direction 1 (in) or 2 (out), its handle, at least
one qubit, its slice inside its register, its bytes inside the block; then no two fields' bytes overlapping,
no qubit in two out fields, in an out and an in field, in a field and the fault register's five low qubits,
or in the controls and an out field or those fault qubits (`bad_argument`). Inside an applied function the
instruction is `quantum_in_region` before any of these.

**The function `G`** (6.3), as the simulator computes it:

- **Placement.** One base for the call: the highest multiple of 16 at which the block's `S` bytes end at or
  below the stack pointer at the call, at or above the stack floor (the first byte above static data). The
  rule reads `S`, the stack pointer and the stack floor; no other operand, not the budget, and no memory. If
  there is none, or a byte of that range holds qubits, `G` is `out_of_memory` for every input (the base does
  not move to avoid the qubits).
- **Snapshot.** The image and the field list are read once, at the call.
- **Setup**, for each input (the values of the in fields' qubits), not counted as steps: the image copied
  into the block, each in field's value written into its bytes, least significant byte first, the unused high
  bits of its last byte 0; the apply target entered with the block's address, its frames below the block. A
  frame that does not fit is `stack_overflow`.
- **Run** for `B` steps, as the device's other `apply` runs (budget, the fault codes of ordinary code).
- **Extraction**, not counted: after a return each out field's bytes, reduced to its width. The run is then
  undone and the block's bytes put back: nothing of it remains.

**Meaning** (6.4): on each basis configuration where every control qubit is 1, the out values of `G(x)` are
XORed into the out fields' qubits, or its fault code into the fault register's five low qubits; every other
configuration is unchanged. The map is a permutation of configurations, so amplitudes are carried along. A
fault of the applied function on some input is such a value, never a stop: the simulator's strict mode,
which stops at the register form when it faults for some argument values, does not apply to this form. An
input is a value of the in fields (6.1) on a configuration where every control is 1; each is evaluated once,
whatever the number of configurations that carry it, since `G` is a function of the input. A run asked for
step reports keeps one for the `apply` whose inputs are these distinct values: what a budget needs is the
largest count over the inputs, which the number of configurations carrying each does not change. A block
that cannot be placed ends each input's run before any step, a count of 0. Undoing the instruction runs it
again: the XOR is its own inverse.

The gate emitter compiles it ([`apply` to a block](emitter.md#block-apply)) and the executor
runs that circuit when it is given a gate compiler for both forms (`bennett_emit::GateCompiler`), as the CLI's
counter, OpenQASM writer and `--apply-circuit` are; a compiler without the form refuses it by name
(`RunError::Device`, "apply to a block is evaluated by the simulator only").

## Non-local jumps (`setjmp`, `longjmp`)

C's `setjmp` saves "the calling environment" and `longjmp` returns to it, from any depth. On a machine with
registers that environment is the callee-saved registers, the stack pointer and the return address, which is
what musl's x86-64 assembly saves. The device has no registers: a frame's state is its slots, its position
and the stack pointer, all in the executor. So the musl assembly is not the route, and no C routine can be:
`setjmp` must capture its caller's frame, and `longjmp` must discard frames, which no ordinary device
instruction can do. The device has one instruction and one terminator for it, as it has `exit` for leaving
from any depth:

- **`%r = setjmp %buf`** writes a 32-byte jump record at `%buf` (`docs/SYNTAX.md`): the frame's depth and
  function, the position of this `setjmp`, the frame's entry stack pointer and the current stack pointer; and
  gives the `i32` 0. The record is in program memory, so a `jmp_buf` can be copied like any other bytes, and it
  fits the smallest buffer C has for this, `__builtin_setjmp`'s five words.
- **`longjmp %buf, %v`** checks the record against the live frames: a frame of the run (inside an applied
  function: of its run) at that depth, of that function and entry stack pointer, a `setjmp` at that position,
  and a stack pointer within that frame's allocations, at or above where they stand now. Anything else is the
  named fault `bad_longjmp`, never a jump somewhere else: a jump to a function that has returned (undefined in
  C) faults unless another activation of the same function stands at the same depth and stack address, which is
  where native code would land too. Then it discards the frames above, sets the stack pointer back to where the
  `setjmp` left it (freeing what `alloca` and variable-length arrays took since, as native `longjmp` does), and
  resumes after the `setjmp`, which now gives `%v`.
- **Locals** follow from this: the frame resumes with its slots as they are, and memory as it is. An object in
  memory (every `volatile` local, every global) has its latest value, as C requires; a value the optimiser
  kept in a slot has its latest value too, which is one of the values C allows for a non-volatile local changed
  between `setjmp` and `longjmp` (indeterminate in C; natively it depends on register allocation, so tests
  observe only what C defines).
- **Un-run**: `setjmp` journals the bytes it overwrote and the result slot; `longjmp` journals every
  discarded frame (its position and entry stack pointer, two words), the target's old position, the stack
  pointer, the count and the result slot. The discarded frames' slots need no journal: nothing overwrites them
  before the jump is undone (every later write to them is journalled and undone first). So un-running through
  jumps restores the state exactly, checked step by step (`crates/exec/tests/setjmp.rs`).
- **In an applied function** a jump within it works for every argument value, the record living in the
  private memory; a jump to a frame outside it is `bad_longjmp` for every argument value.

The front (`Jumps.h`), after the optimiser, so that LLVM sees the C library's `returns_twice` calls as a native
compile does: calls of the undefined library functions `setjmp`, `_setjmp` become `setjmp`; `longjmp`,
`_longjmp`, `siglongjmp`, `__longjmp_chk` become `longjmp` with C's value (0 becomes 1); `sigsetjmp` and glibc's
`__sigsetjmp(buf, savemask)` become `setjmp`. The signal mask is state of the environment, so it lives in the
buffer and never in the frame's slots: after a jump the frame resumes with the slots of its latest visit of
that call, which may have been for another buffer, or with another `savemask`. Where some `savemask` is not
constant 0, every library `setjmp` and `sigsetjmp` writes, before the device `setjmp`, the buffer's flag word
(offset 64, where C libraries keep it: `savemask` not 0) and, when it is set, saves the mask into the buffer
with the C library's `__sigsetjmp_tail(buf, 0)`; every library `longjmp`, `siglongjmp` among them, restores the
mask from its own target with `__sigsetjmp_tail(buf, 1)` when that target's flag is set, and then jumps. A copied
buffer carries its mask with it, any number of buffers can share a call site, and the mask is restored before
the jump, as glibc does (musl restores it on arrival, finding the buffer through a register its assembly saved
in it). musl's own C is linked by `rt/musl/link.py`; without the library a mask-saving `sigsetjmp` is refused as
a call with no definition, and a program without one is lowered without the flag. The jump record itself is
the rest of the environment and is all in the buffer too. Whole-buffer copies and partial copies at the
64/72-byte record/mask boundaries agree with glibc in the retained O0/O2 matrix, including where native
musl differs. Partial copies inside the record remain a defect: copying bytes 0..16 changes the device
continuation but preserves glibc's, because the two layouts place it at different offsets. The ignored
witness and three-way native comparison are documented in `rt/musl/README.md`, "Copied jump buffers". clang's `__builtin_setjmp`/`__builtin_longjmp`
(`llvm.eh.sjlj.setjmp`/`longjmp`) become the same instructions with the value 1; the frame address clang stores
in the buffer, `llvm.frameaddress(0)`, is the stack pointer at the function's entry (a caller's frame address is
refused by name). The address of a library `setjmp` or `longjmp`, a call through another prototype and an
`invoke` are refused by name. The fault is `bad_longjmp` (16), a code of its own since the maintainer widened
fault codes to 5 bits on 2026-11-16; before, it shared `bad_indirect` (4) with `call_indirect`, because the
4-bit code space was full.

## Return addresses (`__builtin_return_address`)

What C observes of a return address (`llvm.returnaddress`) is an opaque code address: every call from one
site gives the same one, calls from different sites different ones, and it is not null for a frame that was
called; the number itself, and anything at a level above 0, is the machine's business (natively level 1 and
above follow the frame-pointer chain: with frame pointers omitted, clang 18 at -O2 on x86-64 reads another
word or crashes, and a sibling call skips a frame). The call site lives only in the executor's frames, so no
C routine and no rewrite in the front can give it; instrumenting every call to store its site in memory would
add a memory write to each, which the front refuses under a qubit, and still could not give level 1. The device has
one instruction that reads the frames:

- **`%r = retaddr N`** (an `i64`; `N` a constant) gives the code address that the frame `N` levels below the
  current one returns to: the address of the caller's function in the high 32 bits and, in the low 32, the
  position after the call in that function, counting every instruction and terminator in block order
  (`docs/SYNTAX.md`). So a code address is at least 2^32: never a function's address (its index plus 1) nor,
  below 4 GiB of memory, a data address; a call through it is `bad_indirect` and a load `out_of_bounds`, as
  calling or reading a native return address is undefined. Calls from one site give one address, from two
  sites two, for the same reason natively.
- **The outermost frame** of a run, which the executor entered and no device call did, gives
  `0xFFFF_FFFF_0000_0000`, a code address outside every function (natively it is inside the C library's
  startup, not null). With musl linked, `main` is called by musl's startup and has an ordinary return address.
  **A level beyond the outermost frame** gives 0 (natively unspecified; GCC's manual allows any value once
  the top of the stack is reached).
- **Levels above 0** follow the device's frames: the device has no frame pointers to lose and no tail calls,
  so level `N` is always the `N`-th caller, where native code gives that only with frame pointers kept and
  sibling calls off (the front's tests compare against such a native build). The meaning follows the optimised
  module, as natively: LLVM may inline a function not marked `noinline`, and then its return address is its
  caller's, on the device as natively.
- **Un-run**: `retaddr` changes nothing but its result slot, journalled like any value; un-running restores
  it exactly, and running again gives the same address, since the frames are restored too.
- **In an applied function** its frames sit on the run's own, so the applied function returns to its
  `apply` and a higher level reads the frames below. Those are the same for every argument value; the applied
  function's own frames may differ between argument values, and each run reads its own.
- **The journal-content observer** (`crates/exec/src/measure.rs`) does not credit a `retaddr` result as
  recomputable from live state, which keeps its counts an upper bound.

The front writes `retaddr N` for every `llvm.returnaddress(N)` in the default address space.

## Decided in code

- Memory: the stack grows down from the top; data starts at address 16; address 0 is never a function (a function's
  address is its index plus 1). A null dereference does not fault yet.

- `exit` takes a typed integer operand (`exit %v` or `exit i32 5`). The executor checks its type against the
  selected entry's result when the instruction executes, because entries are chosen at run time; a mismatch
  faults as `exit_type_mismatch` (14). Inside an applied function it faults first as `exit_in_region` (13).
  Success changes only the outcome, journals the same finish record as an outer return, and leaves active
  frames in place for reversal. C's `_Noreturn void __bennett_exit(int)` lowers to it; like
  `void __bennett_effect(char)`, it is an ordinary device call.
- Fault codes fit in 5 bits (`Fault::CODE_WIDTH`, widened from 4 on 2026-11-16, the maintainer's decision); a
  fault register is at least that wide, so every fault register of a program is a `q5` or wider. Twenty-two
  of the 31 nonzero codes are used: 1 to 10, 12 to 14, 16 to 18 (`bad_angle`, a rotation whose computed angle
  is not finite), 19 (`out_of_memory`, the C runtime's heap exhausted) and 20 to 24 (`bad_width`,
  `out_of_handles`, `bad_range`, `bad_gate`, `bad_argument`, the checks of the handle interface; `bad_argument` is
  raised by an unreadable control list, `ctrl list(...)`, and through `fault NAME`). 11 was `dirty_free` and 15
  `bad_rewind`, both removed on 2026-11-17. Those codes stay unused and the remaining codes keep their
  numbers because programs may have measured the old codes.
- `qfree` is the partial trace and never faults on what the register holds: a release of an allocated
  register succeeds in every quantum state ("Releasing a register", below). Its one check is the handle: a
  value that names no allocated register (released, never allocated, or 0) is `dangling_register`, before
  anything changes.
- `measure` reads a whole register, a slice of 1 to 64 qubits of one, or the `N` bits from bit 0 of the
  integer at an address.
- The simulator's own stops and reports (dropped amplitudes of rounding size, the configuration limit, the
  stop at an `apply` of the register form faulting for some argument values, amplitudes in snapshots, the report of nonzero
  releases) are listed below, "The simulator's own stops and reports".

### Qubits in memory

Gates take addresses, so a qubit can live at any bit of memory (`crates/exec/src/cells.rs`; the plain form kept
by the maintainer on 2026-11-17). Registers stay as they are, one way of naming qubits among others.

Qubits in memory are a **derived form**, defined by an expansion into `qalloc`, gates, `measure`, `qfree` and
ordinary code. The ordinary control code keeps a table from byte addresses to 8-qubit registers (the cells,
below), data of its own that no instruction of the program reads. Then:

- a gate at `[ADDR:BIT]` looks up the byte `ADDR + BIT / 8`; if it has no register yet, it allocates one
  (`qalloc`), applies `x` to each qubit whose bit is 1 in the byte (a definite value), stores 0 to the byte and
  enters the register in the table; then it applies the gate to qubit `BIT % 8` of that register;
- a `load`, a `store` or a jump record first looks its bytes up in the table and faults `qubit_memory_access`
  if one is there;
- `measure iN [ADDR]` copies the qubits of the cells among its `N` bits into a fresh register, one controlled
  `x` each, measures that register, releases it (it is then in a basis state, so the release is exact), and
  puts the result together with the memory's own bits.

The simulator does the same directly (`cells.rs`), reading its table only at the addresses an instruction
names.

- **Text** (`docs/SYNTAX.md`, "Qubits in memory"). A gate's qubit is `%r[i]` or `[ADDR:BIT]`: bit
  `BIT % 8` of the byte at `ADDR + BIT / 8`, that is bit `BIT` of the little-endian integer at `ADDR`, as
  `load` and `store` see it; `ADDR` is an `i64` value or constant, `BIT` below 128, `[ADDR]` is bit 0.
  Registers and memory mix in one gate. A qubit outside memory is `out_of_bounds`; the same qubit twice
  is `qubit_alias` (the validator reports the same address operand and bit twice); inside an applied
  function a gate is `quantum_in_region`.
- **What a qubit in memory is.** The memory of a basis configuration is the classical memory, except at the
  bytes that hold qubits, whose values are the configuration's. Such a byte is a **cell**: an 8-qubit
  register bound to the byte's address, part of the register table. The classical memory holds 0 under a
  cell. The first gate at a byte that is not a cell **promotes** it: a register is allocated, the byte's
  value XORed into it and the memory byte set to 0; the gate's journal record keeps the address and the old
  byte.
- **Which bytes hold qubits.** A byte holds qubits from the first gate that names any of its bits until that
  gate is undone, or until a `measure` at an address measures all eight of its bits: then it is ordinary
  memory again, holding the result (the maintainer's decision of 2026-11-17). Its qubits are in a definite
  state after that measurement, so the executor XORs the result out of them and releases them, which is
  exact. A byte measured in part keeps holding qubits. Today it stays that way even if its qubits
  become definite by other means or its stack frame returns. The planned device instruction
  will drop the qubits in the addressed bytes unexamined by partial trace, as `qfree` does for a
  register. A device tracks which bytes hold qubits in an ordinary table of addresses.
- **Ordinary code touching a byte that holds qubits faults `qubit_memory_access`** (code 17; the maintainer's
  decision of 2026-11-17, "yes, it should be a fault to read qubits"): a `load` or `store` any byte of which
  holds qubits, a `setjmp` record written over one, a `longjmp` record read from one. It faults in every
  configuration, whatever the qubits hold, before changing anything, so it is an ordinary fault of the run,
  as `out_of_bounds` is. The byte beside one that holds qubits is memory as before.
- **Inside `apply`** the applied function is ordinary code and the same rule holds: touching a byte that
  holds qubits faults, for each argument value, with the code XORed into the fault register (by default
  the simulator then stops at the `apply`, as for any fault for some argument values). To apply a function to
  qubits in memory, a program copies them into a fresh register with one controlled X per bit
  (`x %c[i] ctrl [ADDR:i]`), applies the function to the register, copies again to return the register to
  zero, and releases it: an expansion into gates, `apply` and `qfree`, used by the Grover test with x in
  memory (`crates/exec/tests/memory_qubits.rs`).
- **Undoing.** A gate at addresses is undone by its inverse, then by un-promoting the bytes it promoted:
  the old byte is XORed out of the register, the register un-allocated and the byte written back.
- **Measurement at an address** (the maintainer's decision of 2026-11-16): `%d = measure iN [ADDR]` reads
  the `N` bits from bit 0 of the integer at the `i64` address, little-endian, as `load iN` reads them, and
  gives an `iN`. The bits of bytes that hold qubits, and only those bits, are sampled jointly, in one draw
  (the same as measuring them one at a time, since those measurements commute, and as the expansion above),
  and the state collapses onto the values found: the other bits of a cell keep their superposition, and
  cells that are correlated stay correlated. The bits of other bytes are the memory's, with nothing to
  sample. Inside an applied function it faults `quantum_in_region`; reversal stops before it, also when no
  byte held qubits. An address whose `N` bits do not fit in memory faults `out_of_bounds`. Checked
  (`crates/exec/tests/measure_memory.rs`): outcomes, collapse and the bits left in superposition written out
  by hand. Grover with x in memory measured at its address gives the register form's answer for every seed
  (`memory_qubits.rs`).
- **A cell is a whole byte**, so a qubit in memory holds 8 qubits in the simulator, and the rule above is
  per byte (route: cells of single bits, if the count matters).
- **Checked.** Every step at qubits in memory is a bijection by brute force (`permutation_tests.rs`): gates
  that promote bytes at addresses that depend on an argument (in bounds, out of bounds, aliasing), `apply`
  beside cells, and a load, a store, a `setjmp` record and an applied function's load at a cell (each
  the fault), with an empty and a nonempty undo journal: 4,504 single steps (512 faulting).

## Releasing a register

`qfree %r` is the partial trace over `%r` (the maintainer's decision of 2026-11-17: "qfree can only mean
partial trace"): the register is dropped unexamined, whatever it holds, and its handle is dead from then on (a
later use faults `dangling_register`) and is never reused. A register that is not zero when it is released is
no fault of the program: `qfree` is the partial trace for every state of the register, and whether the register
was 0 is a property of the whole state (its nonzero part may have arbitrarily small weight), which the
instruction does not test. The
partial trace of a register entangled with others leaves them in a mixture; a program that wants the
interference back returns the register to zero first (uncomputes it), as the front does for every qubit
variable whose value it knows.

How the simulator stores the result (`crates/exec/src/quantum.rs`) is its own affair:

- `qfree` releases the register's wires, as a device client releases wires (one path, `quantum.rs`,
  `release`).
- If the register is zero in every stored configuration, its columns are removed.
- Otherwise its columns are kept, unnamed (their generation moves on, so no handle names them) and never
  reused. A register of several columns is kept or removed whole: if any of its columns is not zero, all
  are kept and all its qubits count as kept. Its columns are consecutive from its head, so undoing `qfree`
  brings back the same columns from the handle and the width alone.
  The stored state is then a **purification** of the state after the partial trace (a larger state whose
  partial trace over the kept columns is that state): what any later step of the program, a measurement
  included, can find out is the same either way.

Both are the partial trace exactly, as operations on the stored state. The amplitudes themselves are `f64`
values, with those of rounding size dropped after each gate ("The simulator's own stops and reports"), so what
is stored approximates that state as every state of the simulator does.

**The simulator's report.** `Stats::nonzero_releases` counts the executions of `qfree` whose register was not
zero in some stored configuration, and `Stats::nonzero_release_weight` sums the weight (squared amplitude) of
those configurations; `Stats::leftover_qubits` counts the qubits kept so. `bennett run` prints a line when the
count is not zero. No program can read any of it. A test may fail on it, as the front's tests do
(`front/tests/src/lib.rs`, `run`): it is a tool of the test, not a result of the program. Reversal takes a
kept register back, so undoing a release restores the stored state. Checked in `crates/exec/tests/release.rs`, each
expected state by hand: half of a Bell pair released (weight 1/2, the pair kept in its column), a release of
weight about 10^-12 reported as such, a stale handle, and a register returned to zero whose column goes.

## The simulator's own stops and reports

The executor is a simulator of the model, not a device. What it adds of its own is listed here; none of it is
part of the program's meaning, and none produces a value a program can read. Checked for each in the code:
no instruction reads `Stats`, a snapshot or a `RunError`; a stop ends the run; and inside an applied function
every quantum step faults `quantum_in_region` before any stop could arise, so no stop becomes a fault code
(`crates/exec/tests/strict.rs`, `no_stop_or_report_of_the_simulator_becomes_a_value_of_the_program`).

| What | Where | Why no program can read it |
|---|---|---|
| Amplitudes of magnitude at most `f64::EPSILON` are dropped after a gate (one unit of rounding, what cancellation leaves) | `quantum.rs`, `NEGLIGIBLE_AMPLITUDE` | A dropped configuration is never an outcome, and no instruction reads amplitudes. Each dropped amplitude is at most `f64::EPSILON` (weight about 5e-32); over many configurations and gates the losses add up with the other `f64` rounding, unbounded by that figure. The simulator counts what it drops (`Dropped`: the configurations of nonzero amplitude dropped and their summed weight, over the whole run, reversal included, in `Stats::dropped` and `bennett run --stats`, with `--reverse` after the reversal; a configuration cancelled to exactly zero is not counted, and one of nonzero amplitude is counted whatever its weight: when its weight underflows binary64 to zero, `Dropped::underflowed` counts it and the report says the weight is a lower bound), and each step report says what it had dropped before its `apply` (below): a budget measured on the simulator covers the configurations it kept. The state is approximate in `f64` throughout (the tests compare amplitudes and weights with hand-worked values to tolerances from 1e-9 to 1e-20, most at 1e-12): evidence, not proof |
| The limit on stored basis configurations | `Options::max_configurations`, `RunError::ConfigurationLimit` | A stop: the run ends with no result, the state as before the gate |
| At most 2^32 - 1 qubits held at once, what the counts in `Stats` hold | `RunError::QubitCount` | A stop before the allocation, the applied circuit, or the first of a gate's memory bytes to become qubits (all its new bytes are counted at once), the state as before the step; a device is not limited so |
| The host's memory for stored qubits | `RunError::QubitStorage` | A stop: an allocation whose columns (or the record of a release) the host cannot hold ends the run with no result, the state as before the step; on another host or a device the same program runs on. Other growth of the stored state is not a named stop ("Not yet") |
| The stop at an `apply` of the register form faulting for some values of its arguments (strict mode, below) | `RunError::RegionFault`, `region.rs` | A stop; an `apply` to a block never stops so, its faults are values in its fault register. With `allow_region_faults` the fault code is the program's, in its fault register: that is the meaning, not a report |
| Amplitudes, the register table and cells in snapshots, and the distance `bennett run --reverse` prints | `snapshot.rs`, `crates/cli/src/run.rs` | Data for tests and reports; no device observation, read by no instruction |
| The report of nonzero releases (count, weight, qubits kept) and the other counts of `Stats` | `executor.rs`, "Releasing a register" above | Read by tests and printed by `bennett run`, never by an instruction |
| The step report of each `apply` (below) | `apply_report.rs`, `Executor::apply_reports`, `bennett run --stats` | Read by tests and printed, never by an instruction; a program receives a budget taken from it only as an input of a later run |

The step limit of a whole run (`Options::budget`) is a parameter of the run, like its memory size: reaching it
ends the run with the fault `budget`, so a run given another limit is another run. Inside `apply`, `budget B` is the program's own bound, and its fault code is the program's.

<a id="the-step-report"></a>

**The step report** (a measuring run). A program takes the budget of an `apply` from a run that measured it,
not from a guess. A run asked for reports (`Executor::keep_apply_reports`, `bennett run --stats`) keeps one
for each `apply` it executes forward and the simulator evaluates directly (its default): the `apply`'s
position among all the `apply` instructions the run executed (from 1, those compiled to gates included), the
applied function, the value of its budget operand (the ceiling the measuring run gave it), the number of
inputs it evaluated (for the register form, the basis configurations of nonzero amplitude at the `apply`; for
`apply` to a block, the distinct values of its in fields among them where every control is 1, "`apply` to a
block"), the largest step count
of an input that returned or faulted, how many inputs the budget ended, and what the simulator had dropped in
the run when the `apply` read its inputs (`ApplyReport::dropped`, the count and weight of the table above;
`bennett run --stats` adds it to the line when it is not zero). The inputs are those of the configurations
the simulator kept: after `Ry(2^-54)` from 0 the ideal state has two configurations, the simulator keeps one,
and the report shows one input and one dropped configuration of weight about 2^-110
(`crates/exec/tests/apply_report.rs`, `crates/cli/tests/apply_report.rs`). The counts are the executor's
own accounting of each input's run, read where the run ends: a run that returned counts its steps; a run
that faulted counts the faulting step too, since it needs that step of budget to fault (an entry frame that
does not fit faults before any step, with 0); a run the budget ended, having taken every step the ceiling
allowed, has no count. An explicit `fault budget` is a fault of the program, not the end of the budget: it
has a count. What is guaranteed: a run that has returned or faulted stays so, so at the same `apply` with
the same state, any budget at least the largest count gives the same result on every input that returned
or faulted within the ceiling. Nothing is said about an input the ceiling ended: a larger budget can let it
return. The report covers those inputs, on that compilation. `bennett run --stats` prints one line per
report. An `apply` compiled to gates (`--apply-circuit`, the counter, the OpenQASM writer) is not evaluated
per input and has no report, but takes its position; undoing an `apply` adds none and takes its position
back, so the same `apply` executed again has the same position. A run not asked for reports keeps none.

<a id="strict-mode"></a>

**Strict mode** (the maintainer's decision of 2026-11-16): a check of the simulator that no device can make,
because it looks at every configuration, is a diagnostic, as a sanitizer's is, and strict mode, which makes it,
is the default. The one such check is the stop at an `apply` of the register form (`apply @f(...)`)
faulting for some values of its arguments. `apply` to a block never stops there: its faults are values in its
fault register in every mode, as the handle interface requires (`docs/HANDLES.md`, D10).
`allow_region_faults` (`--allow-region-faults`) and `Options::machine_meaning` (`--machine-meaning`) each turn
it off. Both options stay. In `crates/exec/tests/strict.rs`, an `apply` out of budget stops the run
in strict mode. With `machine_meaning` the outcome matches `allow_region_faults` seed by seed.

## Text form

Line-oriented and writable by hand, in the style of LLVM assembly. No hashes, no embedded JSON, no version
negotiation. The exact syntax is whatever the single reader in `ir` accepts; `examples/device/` shows it.

## Tests

- `examples/device/*.bn`: hand-written programs with expected results, including the thesis program and an interference
  test (apply the function twice, undo the rotation, measure 0 every time).
- **Reverse restores everything.** After forward-then-reverse the test harness compares full snapshots (memory,
  slots, stack, tape, amplitudes) that it took itself. The executor's own say-so is not the check.
- **`apply` is the permutation it claims.** For small widths, exhaustively over every argument value, every `out`
  value and every `fault` value, compare against evaluating the function directly.
- Random programs, forward and back.
- `cargo test` finishes in seconds. Throughput and journal bytes per step are *reported*, never gated on wall time.

The independent test helper `crates/exec/tests/compute_copy_reference/` executes the reversible construction
for small applied functions. Its state vector includes argument and target registers, a fixed machine encoding
(value slots, call frames with their entry stack pointers, the stack pointer, program counter, step count and
byte memory), and one full snapshot register per scheduled step. The number of frames is fixed before the
`apply` starts: one more than the longest call chain, or than `B` when a function can reach itself. Each step
XORs its ordinary update into its record and swaps the machine and record registers; the inverse swaps first
and XORs the same update. After exactly `B` steps, including idle steps after a return or fault, it XORs the
result or fault code into the targets and runs all inverse steps. Every machine and record bit must return
exactly. Its ordinary update is a second reading of the [step specification](../APPLY-STEP.md) and the stack rule
of `docs/SYNTAX.md` ("Memory"), written without the executor's code: integer operations at widths up to 64
bits (quotients and remainders with `divide_by_zero`, shifts by register amounts), comparisons, `select`, casts,
`faddr`, loads and stores, jumps, `switch`, direct and indirect calls with frames reserved below the stack
pointer (`stack_overflow` at entry or at a call, `bad_indirect`), returns, `alloca` (the floor compared with
the rounded pointer), `stacksave`, `stackrestore` (`bad_stack_restore`), explicit faults, `effect`, `exit`
and quantum instructions. Non-local jumps and `retaddr` are not yet in it. It shares the
public IR reader, not executor stepping code, and is not a circuit compiler.

Exact complex integer amplitudes with a common denominator of 8 check all 64 prepared configurations of the
argument, result and fault registers, including relative phases and superposed targets. They are compared with
the executor within `1e-14` per real or imaginary component. Hand-written cases, each with its results worked
by hand, cover arithmetic, private memory, calls, input-dependent loops and two nested loops, division and
bounds faults, `effect`/`exit`, a single budget exhausted only for some argument values, shift amounts at and
beyond the width, signed quotients and remainders, `or` and signed order, `switch`, frames that fit exactly
at the floor, overflow one call deeper and are released by each return, and stack reservations rounded
down, overflowing below the floor and restored to saved, unsaved and out-of-range pointers.
`crates/exec/tests/compute_copy_generated.rs` generates seeded applied functions of two 3-bit arguments over
these families, with helpers called directly and through addresses, stack reservations with stores and
restores, and memory sized so that frames overflow at entry or at a call. For each of the 64 argument values the reference's own run gives the step at which it
finishes; the executor is compared at budget zero, one step before, at and after each finish, and at a bound
beyond them, and the whole construction is compared on all inputs and on a superposition with phases. The test
also requires that the seeds reach a return and each fault the families can give. A longer sweep is ignored by
default. This is finite test evidence, not a proof for all device programs.

The same helper checks stores by exchange on explicit amplitudes. It runs the applied function into the spare
register, exchanges it with the target by three controlled X gates per bit, and clears the spare by X gates
for a known old value or by a second applied function for a recomputable old value. The tests compare the
joint amplitudes with the intended store and a zero spare, including a target byte at a definite address.
For a retained old value and for a fault inside an applied function, they compare every reduced density
matrix entry after releasing the spare and fault registers. Coherence survives between matching pairs of
released values, even between faulting inputs, and is lost between differing pairs, even when the spare is
zero.

The IR mnemonic tests (`crates/ir/tests/mnemonic_contract.rs`) specify all 36 words independently of
the production macro, check each reader variant and writer instruction against that specification,
and reject missing operands. Shared reader/writer swaps cannot hide behind a round trip. The explicit
macro-expansion mutation trials and their failing tests are recorded in `docs/RECORDS.md`, "IR and CLI mutation pass (2026-11-16)".

Independent machine-decision probes (`crates/exec/tests/machine_decisions/` and
`crates/ir/tests/machine_decisions.rs`) cover every integer measurement width, partial-cell complex
amplitudes at unaligned addresses, byte/end-overflow bounds, every fault code with dirty targets and all 256
single-bit jump-record corruptions, against expected values worked by hand.

## Not yet

The simulator's storage is a named stop only where an allocation adds columns or a release records what it keeps
("Running a program"). Elsewhere
it is allocated infallibly, and a host that cannot hold it ends the process with Rust's allocation failure
(exit status 134), no `RunError`: a gate's new configurations (`quantum.rs`, `apply_gate`), the ordered map's
nodes when an allocation rebuilds the configurations with more columns, the moved configurations of a release
kept in part, and the columns an undo regrows. Measured under a 192 MiB address-space limit: 16 Hadamard
gates, then an allocation of 20,000 to 21,880 qubits completes and one of 21,920 qubits or more stops by name
(`QubitStorage`), in `bennett run` and in the OpenQASM writer with simulated outcomes alike; a Hadamard on one
qubit of a 10,000-qubit register after the 16 ends both with an allocation failure in `apply_gate`. The
20,000-qubit allocation, run 400 times at limits within 16 KiB of its edge (about 177.6 MiB), each time either
completed or stopped by name. Route: build each new state with fallible reservations before it replaces the
old one, a stop naming the gate where the host cannot hold it, and a test hook for a host allocation refusal.
