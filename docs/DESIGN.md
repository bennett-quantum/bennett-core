# Design note

This note records the current implementation, the language's guarantees and the questions
still open. Explain design changes in the commit.

## Principles

1. **Centre outward.** The first program that must run end to end is the thesis itself: rotate a bit, let ordinary
   code depend on it, measure. Everything grows by making that ordinary code more real.
2. **Correct first, cheap second.** Where the toolchain does not know something it takes the expensive correct route
   and reports the cost. It never needs an exact analysis to be correct. In the end nothing is refused: coverage is
   total unless physics forbids it, and then the reason is stated. A "not handled yet" is a debt, acceptable only
   because it beats a wrong answer; misuse of the interface may be refused with a clear error.
3. **One of each.** One definition of the device program, one reader, one validator, one executor. A module that needs
   another module's internals is a sign the boundary is wrong.
4. **Look first for what would sink us.** The nightmare is to build for a long time and then find that one
   overlooked fact of physics, semantics or compiler theory invalidates the vision. Exponentials lurk everywhere.
   Each candidate for that fact gets the cheapest experiment that could expose it, as early as possible.
5. **Defence in depth.** No single check is trusted. Exhaustive basis-state checks, forward-then-back, comparison
   with a native build, and proof each catch what the others miss.
6. **Semantics and cost are separate.** What an `apply` *means* is defined for each definite value of its
   arguments. How much a circuit for it *costs* belongs to the optimiser, which must show it implements the same
   permutation.

## The model

The [model paper](paper/README.md) gives the mathematical background and marks the earlier `mark` and `rewind` design.

The device program is ordinary code that issues the operations of the standard quantum circuit model, plus one
construction of its own, `apply`. Terms used below:

- A **qubit** is a two-level system with basis states 0 and 1; a **register** is a numbered group of qubits read
  as an integer, little-endian. A **basis configuration** is one definite value of every register. A pure
  quantum state assigns each configuration a complex **amplitude**, and the probability of a measurement outcome
  is the sum of the squared magnitudes of the amplitudes that give it. After a partial trace (`qfree`, below)
  the remaining registers are in general in a **mixture** (a density operator), which no single assignment of
  amplitudes describes; it is the partial trace of a pure state of a larger set of qubits (a
  **purification**), and that is how the simulator stores it ("Releasing a register").
- A **gate** is a unitary (a norm-preserving linear map) on the amplitudes; a gate that permutes basis
  configurations is a classical reversible gate.
- A **step** is one executed instruction or terminator of the device program. A **terminator** ends a
  block of instructions by transferring control or finishing the current call or run.
- A **named fault** is a way for ordinary code to end: a code from 1 to 31 (`crates/ir/src/fault.rs`), part of
  the result, never a crash.

The model has three parts.

1. **Ordinary code**: integer arithmetic, memory, jumps, calls, console output, stop. Every operation is a
   total function of the machine state (named values stored in **slots**, active calls stored in **frames**,
   the **stack pointer** below which the stack grows, the current position, memory and output), with
   named faults where C would be undefined. Ordinary code is defined on definite values: outside `apply` it
   holds them; under `apply` it runs for each definite value of the arguments, and a device carries all of
   those runs at once on qubits ("Why a device can carry it out", below).
2. **Quantum instructions issued by ordinary code**: `qalloc` (a fresh register, all qubits 0), gates with
   control qubits, `measure` (the outcome becomes an ordinary value), and `qfree`, which is the **partial
   trace**: the register is dropped unexamined, whatever it holds, and the other qubits are left in the state
   they have without it (a mixture, if they were entangled with it: their interference with it is gone). A
   gate or a measurement may name a qubit by an ordinary address ("Qubits in memory", a derived form).
   A measurement may read a **slice** of a register, the `bits` qubits from position `low`
   (`measure i64 %r[low, bits]`, 1 to 64 qubits): with `Π_t` the projector onto the basis configurations in
   which the slice reads `t`, outcome `t` has probability `tr(Π_t ρ Π_t)` and leaves the state
   `Π_t ρ Π_t / tr(Π_t ρ Π_t)`; the register stays allocated. It gives the same outcome and state as copying
   the slice into a fresh register with controlled X, measuring that, undoing the copy and releasing it,
   except that this temporary register is no allocation of the program: it takes no handle and the
   allocation count does not change.
   Ordinary code never sees a qubit: a register is not an integer (`docs/SYNTAX.md`), and a `load` or `store`
   touching a byte that holds qubits is the named fault `qubit_memory_access`.
3. **`apply @f(args) -> out, fault budget B`**, the one bridge from qubits to ordinary code: `@f` is ordinary
   code. For each definite value of the argument registers, run `@f` for exactly `B` steps (a run that has
   finished stays finished) on a private copy of memory, XOR the result into `out`, or the fault code into
   `fault` if it faulted or had not finished, and discard the private memory ("`apply`", below).

Parts 1 and 2 alone are the circuit model with classical control: a run issues allocations, gates,
measurements and partial traces, each chosen by ordinary code from the measurement outcomes before it, and its
first `N` steps, for any `N`, are equivalent to a finite quantum circuit whose measurements are deferred to its
end.
Part 3 is not covered by that equivalence; why a device can carry it out is argued separately ("`apply`").

The gates with an angle θ are the rotations `rx`, `ry`, `rz`, `exp(-iθσ/2)` about the X, Y or Z axis, and the
phase rotation `p`, `diag(1, e^{iθ})` (OpenQASM 3's `p`). Alone, `p(θ)` is `rz(θ)` times the global phase
`e^{iθ/2}`, which no measurement sees; under a control that phase is relative, so a controlled `p` is a
controlled phase and a controlled `rz` is not. A routine written with `p` therefore stays right when it is run
under a control. Each acts where every control is 1, like every gate.
Rotations accept any angle: a finite `f64` literal, or an ordinary value computed by the control program, an
`i64` read as the bits of a binary64 when the gate runs (`docs/SYNTAX.md`), as the one-control-qubit Shor
program needs; an angle that is not finite is the fault `bad_angle`. A device with a finite gate set approximates rotations.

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
  whole previous state, not only what it overwrote ("Why a device can carry it out", below). Un-running a whole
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

The target is an ideal logical quantum computer with one- and two-qubit gates, Toffoli gates and on-demand
allocation and measurement. The wrapper forwards gates with zero or one control and X with two controls.
For any other gate with `k` controls, it uses `k - 1` scratch wires. A ladder of Toffolis computes the AND
of the controls into the last scratch wire. The wrapper applies the gate with that one control, reverses the
ladder and releases the scratch in zero. The named gate and its rotation angle pass through unchanged.

The benchmark is Shor's algorithm in plain C. Compare with a textbook-class hand-built circuit
using the same registers. Both Toffoli count and peak qubits must be within a factor of two.
Windowed circuits are a stretch target. Report the remaining factor against them. The long-term
optimiser goal is to discover opportunities such as reusing a qubit after measuring it and
match the textbook circuits.

A caller can define a named gate block once and call or repeat it through the device interface.
The default expands its operations. The counting device caches one summary per immutable block
definition, multiplies its gate totals by the repetition count and composes its gate layers using the
dependencies on the incoming wire layers. The lowering wrapper forwards native blocks unchanged
and reuses an expanded definition while its scratch wires remain available. Caches drop obsolete
definitions when preparing another block. Block scratch is allocated and
released inside one call, so repetition keeps the peak of a single call at the same starting allocation.

`bennett run --device count` reports gate totals, peak allocated qubits including scratch, and depth.
A gate's layer is one plus the latest layer on any of its wires. Allocation starts a fresh wire at layer
zero. Measurements contribute no gate layers. By default the CLI takes synthetic measurement bits from a
seeded generator (`--seed`, default 0) and prints the source and the consumed bits in order. Counts describe
the execution for those bits, so a program whose control reads a measurement (a C program reading its fault
register after an `apply`, say) can follow another execution than the circuit's, or stop where it would not.
`--count-outcomes simulated` counts alongside a simulation instead (`bennett_emit::CountingAlongside` over
`SimulatedDevice`): the simulation carries out every counted command and gives each measurement its sampled
outcome, as the OpenQASM writer's simulated outcomes do, with the same configuration limit
(`--max-configurations`, by default 2^20; beyond it, or below the initial state's one configuration, the run is
refused by name, naming `--count-outcomes synthetic`). A command is counted once the simulation has carried it out,
gate by gate inside a block, so a run the simulation stops (an allocation it cannot store, say) is counted up to
where it stopped.
The library counter also accepts a fixed sequence or a source that always gives zero.
The counter and the lowering wrapper keep the live wires as runs, one entry per allocation however
wide, and a layer only for the wires a gate has acted on; a block's summary keeps its scratch the same
way. So a register of 2^32 - 1 qubits that uses a few of them is counted in a few megabytes, allocated
directly or as a block's scratch (`crates/cli/tests/wide_registers.rs` and
`crates/emit/tests/wide_scratch.rs` run them under a 192 MiB address-space limit). The peak is counted
in 64 bits on every host.

| Example | One-qubit gates | Two-qubit gates | Toffolis | Peak qubits | Depth |
|---|---:|---:|---:|---:|---:|
| `calls.bn` | 0 | 0 | 0 | 0 | 0 |
| `exit.bn` | 1 | 0 | 0 | 1 | 1 |
| `retaddr.bn` | 0 | 0 | 0 | 0 | 0 |
| `setjmp.bn` | 0 | 0 | 0 | 0 | 0 |
| `sum.bn --arg 10` | 0 | 0 | 0 | 0 | 0 |

These are the examples without `apply`. Each uses the default entry and seed.

The test tool in `crates/emit/tests/support/bits.rs` runs gate lists of X, CNOT and Toffoli on 64
definite inputs at a time. It checks that a circuit preserves its input register, XORs a Rust
reference result into the output register, and clears scratch. The checks exhaust small registers
and sample larger registers with a fixed seed.

#### OpenQASM output

`bennett run --device qasm --qasm-output FILE` streams the quantum commands of one execution to a
temporary file beside the requested path. The final comment gives the return and its scalar value
when present, or the fault or stop reason, along with the run status assigned to that controller
outcome. The terminal run summary, including the gate compiler's report of each `apply`, follows
publication and can independently affect the process exit status; a trace that is not published
leaves no such report. The counter and the simulator print each report as they compile the `apply`. The exporter publishes the completed trace without replacing an existing file. A rejected
start or a trace write error leaves the requested path untouched. The trace has the usual permissions
for a new file in its directory, including the process umask on Unix.

As with the counter, `apply` is compiled to gates. Both devices decompose gates beyond
the native controls described above, so their one-qubit, two-qubit and Toffoli gate totals agree
for the same measurement outcomes.
The file expands gate blocks at each call. Gates use `stdgates.inc` with `ctrl @` for each control,
in control-then-target order; the phase rotation is its `p`, whose `p(λ)` is `diag(1, e^{iλ})` as the device's.
The rotation angles round-trip to the exact finite `f64` angles used by the run: a literal, or for a
rotation by a computed angle the value that run computed (the file records the run, not the program).

Each device allocation declares a fresh qubit array and resets it to zero, including allocations of
scratch. OpenQASM declarations leave the initial state undefined. The reset implements the allocation
and contributes no gates. [OpenQASM qubit declarations](https://openqasm.com/versions/3.0/language/types.html#qubits)

A `qfree` drops a register by partial trace. The file marks its qubits with a `discard` comment and
leaves them declared and idle. Ignoring those qubits gives the state of the remaining qubits after the
partial trace. The file marks the controller's requests to release wires in zero with `release_zero`
comments. Both comments name each run of consecutive qubits of an array once: `q0[5]` for one qubit,
OpenQASM 3's inclusive range `q0[0:999]` for more. With the live wires kept as runs, one entry per
allocation, a file's size and the writer's own memory grow with the qubits a run names, not with the
width of its registers. With simulated outcomes (the default) the simulation's storage still grows with
the width: an allocation whose columns the host cannot hold stops the run by name, as in `bennett run`.
What is promised is that and no more: where the simulation grows otherwise, a gate that adds
configurations above all, a host that cannot hold the growth ends the writer with an allocation failure
("Running a program", "Not yet"). Synthetic outcomes need no simulation. Declared qubits accumulate over the run, so their total can exceed the counter's peak live qubits.

Each qubit measurement is a `measure` statement annotated with the bit the controller received.
The writer forwards every command, after the lowering, to a `SimulatedDevice` and takes the outcomes
from it (`--seed`, default 0), sampling a register's qubits jointly with one draw, as the simulator does.
Each annotated outcome has nonzero probability in the simulated state, up to the simulator's floating-point
rounding: an outcome of exact probability zero is returned only if its computed weight changes the running
sum of weights (the simulator's `measure`, "Running a program"). A draw that equals a running sum takes the
next outcome whose interval is not empty, so an outcome whose weight leaves the sum unchanged is never taken
(`a_draw_on_a_rounded_boundary_selects_only_possible_outcomes` in `crates/cli/tests/qasm_device.rs`), but one
whose weight is entirely rounding error and still advances the sum can be.

Like the counter, the writer compiles every `apply` to gates, as the simulator's gate mode
(`--apply-circuit auto`) does, and takes the same draws for the same seed. So the OpenQASM run has the
outcomes, result and stop of `--device simulator --apply-circuit auto` with that seed, unless rounding in the
amplitudes moves a draw across the boundary between two outcomes. An `apply` the gate compiler refuses stops
both with status 2, and the trace is published with the stop. The simulator's default direct evaluation runs
such an `apply`. It also stops, with a region fault (status 1, a diagnostic only a simulator can make), at an
`apply` of the register form that faults for some argument value (an `apply` to a block never stops so), unless `--machine-meaning` or `--allow-region-faults` is
given; the gate mode and the devices write the fault code and go on. `examples/fault.bn` with `--arg 5`
returns 261 in the OpenQASM run, in the gate mode and under either option, and stops in the default.
A `release_zero` request the simulated state does not satisfy stops the run. The simulation holds at
most `--max-configurations` basis configurations, by default 2^20 (the state before any gate holds one);
a run whose state needs more is refused by name with no trace published, and the message names
`--qasm-outcomes synthetic`. With that
option the writer takes the counter's seeded synthetic bits instead and simulates nothing; an annotated
outcome can then have probability zero. The file's header comment says which kind of outcomes it carries.
The counter keeps its synthetic bits unless `--count-outcomes simulated` is given, so by default, where
control depends on a measurement, its counts can describe another execution.
The file follows the ordinary control decisions taken for the recorded outcomes and omits the ordinary
control program. A `release_zero` request assumes a replay with the recorded outcomes. Running the
file may produce different measurements while still issuing the recorded sequence of gates. The writer
spells each gate with its name in `stdgates.inc` from its own table.

The CLI test independently recounts gate statements and compares them with `--device count`.
It also reads back the one-qubit gates of a file around T and T-dagger and requires each recorded
outcome to have probability one there, which an exchange of the two names fails, and requires both
measurements of a Bell pair to agree under every seed it tries. The
syntax test uses `python3` on `PATH` and version 1.0.1 of the reference parser. It reports a skip if
the interpreter, pinned parser or parser runtime is unavailable. Install `openqasm3[parser]==1.0.1`
in a virtual environment and put its `bin` directory on `PATH` to run the parser check.
[Python OpenQASM reference parser](https://pypi.org/project/openqasm3/1.0.1/)

### `apply`

`apply @f(args) -> out, fault budget B`. Each argument is an ordinary value or a register read as an integer;
`out` and `fault` are registers (`fault` at least 5 qubits wide) and may not appear among the arguments. The
function `@f` is the **applied function**; some fault and option names call it a *region*.

To pass bits from memory today, copy them into a register with controlled X gates, apply the
function, then undo those gates. Once C functions can take qubits through pointers, a derived
argument form will name bits at an address and expand into those steps.

`apply` must follow the rule for each instruction's step cost and effect in the [step specification](APPLY-STEP.md).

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

**Why a device can carry it out.** Write the state of a run of `@f` as a string of `s` bits: its slots,
frames, stack pointer, position, memory, and whether it is running, has returned a result or has stopped with
a fault code. `s` is fixed before the `apply` starts: memory has the module's size, frames and stack live in it
(a call that does not fit is the fault `stack_overflow`), and console output and `exit` fault inside, so there
is no output to hold. One step of ordinary code is a function from that string to the next; a device
evaluates it with classical reversible gates, as a circuit defined on every string of `s` bits, strings no run
reaches included; a run that has returned or faulted stays as it is. The function is in general not
invertible (a store overwrites a byte). So each step gets its own fresh **record** of `s` qubits, 0 at the
start: the step XORs the next state into its record, then exchanges record and working state, so that the
working state holds the next state and the record the whole previous one. That is a permutation of all basis
states, records that are not 0 included, and on a fresh record it does exactly the ordinary step. (The undo
journal of "Running a program" keeps only what a step overwrote; that is enough on one definite run, but it is
not this construction, and nothing here shows that it would do on qubits.) For each `apply`:

1. a working register holds the run's state: memory as it stands, a fresh frame for `@f`, the run marked as
   running; every record is 0 (the arguments stay in their registers, and the steps read them there);
2. the `B` steps run forward, each with its own record, then one final step with its own record, which marks a
   run still running as out of budget and leaves any other state as it is;
3. the result, or the fault code, is copied into `out` or `fault` by XOR;
4. the inverse of every step of 2 runs, in reverse order.

For each definite value of the arguments, the steps of 2 take the working register and the records from their
start, one basis state, to one basis state; step 3 changes only the targets, which the steps of 2 and 4
neither write nor use as controls; so step 4 takes working register and records back exactly to their start.
That start is the same basis state whatever the arguments hold, so at the end working register and records are
not entangled with anything and are released without effect. By linearity, on any superposition of arguments
and targets, with any other registers beside them, the result is the unitary of "Meaning" above. The
hypotheses, and what in the tree they rest on:

- *`@f` is ordinary code*: a quantum instruction, `effect` or `exit` reached inside faults before it acts
  (`crates/exec/src/forward.rs`). So each step is a function of the run's definite state alone, and with its
  record a classical reversible circuit, taking basis states to basis states; the permutation comes from the
  record, not from the faults.
- *The start is one basis state, the same for every argument value*: the part of memory accessible to the
  applied function is definite. The validator refuses a register where an integer is expected
  (`docs/SYNTAX.md`, "Registers are not integers"), a `load` or `store` at a byte that holds qubits faults
  `qubit_memory_access`, and a measurement's outcome is a definite value. The fresh frame, the position and
  the records do not depend on the arguments.
- *The targets are untouched by the steps of 2 and 4*, neither written nor read: `@f` can name no register,
  works on a private copy of memory in which touching a byte that holds qubits faults, and the copy of step 3
  is the only operation on `out` and `fault`. The tree enforces that they are distinct registers: the
  validator refuses `out` or `fault` among the arguments, or `out` equal to `fault`, and the executor faults
  `qubit_alias` when two handles name one register.
- *The outcome after `B` steps is a total function of the arguments and of the definite state before the
  `apply`* (its memory, and the caller's frames, which `retaddr` can read): every operation is total and every
  failure a named fault ("The device program"), and a run not finished after `B` steps gives `budget`.

**Cost.** On a device one `apply` is the `B + 1` steps of 2, the copy of 3 and the inverses of 4. Each step is
one circuit computing the next state from the whole state, the choice of instruction included, so its size
depends on that circuit and on `s`, not on what one run happens to touch (a step that can load at an address
depending on the arguments must reach every byte). With `B + 1` records of `s` qubits beside the working
state, all returned to 0, that is at most a constant times `B` times (the size of the step circuit plus `s`)
gates. These are upper bounds for this construction; nothing here says a cheaper circuit cannot exist. The
executor's step counts (`Stats`, `RegionCost`) count instructions, not gates; they are not a cost on a device.

**Gate emitter.** A **program point** identifies a function copy (the applied entry or the function
at a particular sequence of call sites), a block, and the index of its instruction or terminator.
In the **definite prefix**, all definite argument assignments still running share one next point.
The slot values there can still depend on qubits. A **proved constant** bit has the same value
for every assignment reaching its point on every visit. The compiler can use a proved constant
condition to select a jump even if other assignments have a different value in that slot.
The compiler represents each bit as a constant, a qubit's value or its complement. It computes
new bits by reversible gates into scratch qubits.

The emitter's full instruction subset is `add`, `sub`, `mul`, `and`, `or`, `xor`,
`udiv`, `sdiv`, `urem`, `srem`, `shl`, `lshr`, `ashr`, `icmp`, `select`, `zext`, `sext`, `trunc`,
`faddr`, unconditional and conditional `br`, `switch`, `ret`,
and direct `call` and `call_indirect` as described under "Copied calls" below. The emitter supports
`load` and `store` at proved definite addresses, including addresses proved definite under a
dispatch guard. It also supports `alloca`, `stacksave`, `stackrestore`, `fault`, `effect` and `exit`
inside an applied function. The [refusal table](#not-yet) gives the excluded
operations and the limits on calls. A jump reads all incoming values before assigning block
parameters. Entry stack overflow takes precedence over the budget test. Every successful instruction
or terminator costs one step. A reached `fault` writes its named code, `effect` gives
`effect_in_region` and `exit` gives `exit_in_region`. A reached quantum instruction, including a
nested `apply`, gives `quantum_in_region` before checking the register or address it names.
These attempts end the run for their enabled inputs before any side effect, with the same
budget check as other instructions.

Automatic mode first tries the in-place residue update described below. In the general
construction a qubit-dependent conditional jump can use **control gates**. A **guard** is a bit
that is one exactly on the definite argument assignments that take a route. The compiler combines
the incoming guard with the condition or its complement to form the two new guards. Each controls
the gates for its route, and the route's slot values are meaningful only where its guard is one.
When the conditional tests an integer slot against a literal with `eq` or `ne` in the same block,
the compiler records the tested bits' values for the equal route. A retained copy is a wire whose
value is known to equal its source bit. Facts use the underlying source wire and account for
polarity when recording or reading a value. Literals already have a definite value. Ordinary
conditional jumps transfer their original bits, including when they assign block parameters.
Instructions use the recorded values on their route. At a join the compiler reuses a bit
if it can prove agreement with both incoming values under their respective guards. Otherwise it
selects the value of the enabled route.
Wire facts survive the join when both routes agree on them.
The compiler emits the continuation once. Its analysis looks for the nearest common continuation of the routes
to a return or explicit stop, using only the selected target of each literal conditional or switch. If both
routes could emit shared code before reaching a common stop, the compiler uses the step machine, which
represents each assignment's current point with qubits. This covers short-circuit tests whose early returns bypass
the shared code. A loop whose test stays definite can use control gates for a choice in its body.

The compiler accumulates guarded returns and faults from different routes or steps. For each
definite assignment, exactly one outcome guard is one. The circuit XORs that result or fault code
into its destination, then reverses the computation and releases the scratch in zero.

At a join the compiler keeps the smallest and largest possible step counts. If it can
still charge the next instruction at the largest count, every enabled input may attempt it.
If even the smallest count has spent the budget, all enabled inputs get `budget`. If
the counts straddle the next attempt, the compiler abandons the control gates and uses
the step machine for the qubit-dependent part of the whole function. This preserves the
first return or fault for each input. Gates from the abandoned construction are removed
before compilation continues.

A **proved pass count** comes from the program. For a test of whether a block parameter
is zero, the compiler checks that every route from the nonzero outcome back to the test
passes a logical right shift by one of that pass's parameter. The proof stops each route
at an unconditional instruction fault. A word of width `w` must then be zero after at most
`w` passes. Each emitted pass uses one control formed by
combining the previous pass's running inputs with the new test. The test may also sit at
the end of a pass, compare the old unsigned word with two and pass its shift by one back
to the body. The compiler checks that another edge cannot replace the word before the
body reaches that test again. On a proved shift-loop exit, the compiler substitutes literal zeros
for the drained word before assigning the exit arguments. A later outer pass
that receives this zero skips the drained inner loop's body. Exits are collected at the
shared continuation, which is subject to the same budget check as any join. Proved
counts can nest. A loop with a qubit-dependent exit and no such proof uses the step
machine or the single-loop construction below. A route still cycling without a program
proof at the budget boundary also uses the step machine, so an enclosing proved loop
cannot copy a schedule whose length comes from the budget.

**Unsigned value bounds.** A word's maximum is obtained by treating every bit not
proved zero as one. Zero extension keeps its added bits definite. For a product
the emitter caps the working width at the bit length of the product of the
operand bounds, or the declared width if that bound overflows. Bits above the working
width are represented as literal zero and allocate no qubits. The operand analysis keeps
these high zeros for later proofs without generating the product gates.

**Comparisons.** A pair of known unequal bits decides equality immediately. In an
ordered comparison, a known difference also decides all the lower positions. The
emitter starts the comparison at that difference and uses only the higher bits
that can override it. Signed comparisons reverse the ordering at the sign bit.
A comparison proved constant emits no gates and needs no temporary qubits.

**Products of qubit-held words.** Each bit pair contributes one AND to the column
of its two indices' sum. A half adder reduces two column bits and a full adder reduces
three, keeping the sum bit in that column and passing the carry to the next column.
Only the declared low bits matter. The gadget reserves its result, computes the
product, copies it to the result and reverses the computation. Its work wires return
to zero and can be reused by the next gadget. The full `apply` also reverses this gadget
when clearing the result.

**Variable shifts.** For each power of two `d` below the word width, the amount's
corresponding bit chooses between shifting by `d` and leaving the word alone. Arithmetic
right shifts fill with the sign bit. A comparison using all amount bits clears the result
when the amount is at least the word's width, including for arithmetic right shift.
A proved constant amount is wired directly, with no shift gates.

**Division and remainder.** Read the dividend from high bit to low bit. Each new bit
doubles the current remainder and adds the bit. A trial subtraction, with one extra
high bit, selects the difference when the candidate is at least the divisor. The
previous remainder is below a nonzero divisor, so one subtraction suffices for the new
remainder to stay below it. Each decision to subtract also gives one quotient bit, from
most significant to least significant. A quotient needs just the comparison on its last
trial because no later trial reads the residue. For signed operations, the circuit first
forms the unsigned magnitudes using conditional two's complement negation. It negates
the quotient if the signs differ, or negates the remainder if the dividend was negative.
The result uses the declared width, so the signed minimum divided by minus one wraps
back to the signed minimum.

For unsigned remainder, a known modulus makes
bits above its maximum residue definite zero. A power-of-two modulus takes only the
low bits. When the dividend's upper bound equals a known modulus, the comparison
with that value selects zero on equality and leaves the other values unchanged.
The general gadget copies its result and reverses the work, including on inputs
with divisor zero.

A separate zero test makes each reached division or remainder fault with
`divide_by_zero` for exactly those inputs. A failed input writes only the fault code and
stops before any later instruction. A successful attempt costs one step. A qubit-dependent zero
test in the definite prefix records the fault under the zero-test guard and starts the step machine
at the next point for the successful inputs, with one step spent.
On a controlled route it records the fault under the route guard AND the zero test, then
continues on that route with its guard narrowed to the successful inputs. In the step machine
itself only the successful inputs receive a successor and the result write.

**Value identity.** The emitter represents an immutable bit by a literal or by its source and polarity.
Unconditional retained copies preserve the original identity, including copies of complemented copies.
An unconditional result copy preserves its source identity when the source survives local reversal.
Restoring division gives its trial-subtraction copies fresh identities, even when copying literals, to keep
the trial gate sequence fixed.

A fact on a control route can resolve an identity to a literal for the inputs taking that route. Arithmetic, route joins,
selector and call proofs, write guards and modular exit replay use the same identities. Copied-call proofs
number the argument sources by first occurrence and translate the result's identities back to the caller's
bits. Gate operands retain their physical wire addresses. A private write also keeps a version for guarded
byte selection.

Reversal ends the lifetime of temporary sources. Reusing a wire gives the new value a fresh identity.
The in-place multiplier exposes its changing residue as immutable bits after the last update.

**Private byte versions.** The emitter borrows the caller's ordinary
bytes and held-byte addresses when it compiles an applied call. A sparse map holds the current
private value of each written byte, shared across copied calls. A load or store checks the full
span for bounds before checking whether any byte holds qubits. Access to a held byte faults
even if its qubits hold zero. Little-endian loads use the current private values for written
bytes and the caller's values for the rest. Stores zero the unused high bits in a partial byte.
An unconditional write to a definite address records literal values and shares a
plain immutable wire without gates or scratch. Each shared bit keeps the identity
of its byte version for guarded selection. This preserves the same equality of
versions that separate retained copies would have, so a merge cannot introduce
negative controls by conflating two copies. An inverted source uses the retained
copy into a fresh positive wire. Plain stores use a retained copy once the 32-bit version counter fills.
An overwrite replaces the map entry, so a value already loaded still refers to
its original bits. The caller's memory stays intact.
A failed work-wire allocation prevents folding the affected gadget and fails circuit construction before
emission.
Calls and memory instructions use the same step budget.

For each call the compiler reports the retained memory scratch qubits, the memory gates including the
inverse, and the peak number of positions in current byte versions that refer to qubits. Several
positions can refer to the same qubit. A later qubit-dependent choice can use the ordinary control
construction until it needs a memory or stack operation. The step machine performs the
accesses within the remaining whole-function budget. Loads and stores check the pre-tick map.
Each successful store selects its bytes under its dispatch guard after all accesses in that tick
have read. The guards are disjoint, so each input sees just its own store.

When only fixed-address stores can reach a byte, the emitter can fold simultaneous
literal writes. For each bit it starts with the old literal value and XORs the guards
of writes that change that bit. Disjoint guards make this the selected value on each
input. A single positive guard can be used directly as the byte's new bit, with a
separate byte-version identity. Guards cancel by their canonical source and polarity.
Bits with the same old value and writes share one parity computation. Symbolic byte
values use ordinary selection. Any unproved store address disables folding for all
declared bytes, including those in a disjoint declared region.

Earlier versions are available to reverse the call. The compiler can prove an
address definite on its dispatch guard by replaying forward gates over at most eight distinct argument qubits and at most $2^{20}$ gates.

**Constant values and remainder bounds.** The emitter proves a literal zero, a zero shifted
by a qubit-dependent amount, and `(x*x) XOR x` on one bit. A remainder by a known
nonzero divisor has magnitude at most the smaller of the dividend's maximum
magnitude and the divisor magnitude minus one. A zero bound produces literal
zero before memory lowering. A dividend whose magnitude is always less than the
divisor's magnitude supplies its own remainder. A nonzero signed remainder takes
the dividend's sign. The emitter extends the result above its proved width. Both arithmetic analysis and gate
emission use the bounds. A zero divisor still faults at the instruction.

**Varying addresses.** A `data` segment declares a region for varying-address accesses.
For small argument interfaces, the emitter replays every assignment allowed by the dispatch guard.
The fallback interval from known address bits covers every configuration.
Each non-faulting candidate span must fit entirely in a declared segment. An unproved bound
is refused at the attempted instruction. The executor's bounds
and held-byte checks still determine faults, in that order.

The equality to a candidate address selects the bytes for that candidate. A load copies selected
bits from the pre-tick map into a fresh word, leaving equal constant bits as literals. A store
queues each candidate under its address equality and dispatch guard. Several candidate spans
can cover the same byte. The tick combines their writes into one new version, keeping the old
value for inputs that did not write. The controls are disjoint because a definite input executes
one instruction per tick and has one address. Every version stays available through the inverse.

The report includes the number of varying load and store dispatches, the sum of in-bounds
candidate span sizes, and the Toffolis and retained scratch from address selection. The latter
include fault conditions, controlled copies and the cost of combining writes at a byte touched
by a varying store. The gate counts include the inverse.

**Private stack state.** Each copied frame has a stack pointer and a ceiling at the address just
below its slots. A call with a dynamic stack reserves its slots below the current caller pointer.
The caller keeps its own pointer while the callee runs. A return resumes the caller with that
pointer and shared private bytes. `alloca` subtracts the size and rounds down to an eight-byte
boundary. Underflow or crossing the floor gives `stack_overflow`. `stacksave` reads the pointer.
`stackrestore` accepts any address from the current pointer through the ceiling, inclusive, and
otherwise gives `bad_stack_restore`. A failed instruction keeps its first fault and does not write
a successor. These stack operations use the same tick as the rest of the applied function.

**Copied calls.** Each sequence of call sites has its own copy of the callee's slots and
program points. Before building gates, the compiler counts one unit for each slot, instruction
and terminator in the entry and each copy, including those in bypassed blocks. The same site
can run repeatedly using its copy. A successful call charges one step, reserves eight bytes per
slot below the caller, zeros the new frame and assigns the
arguments. A return charges one step, writes the result to the caller and continues
after that site. A copied call may take or return a register, represented in its frame by
a 64-bit handle. The applied entry itself takes and returns integers. A reached
instruction that allocates a register or operates on its qubits gives `quantum_in_region`.
Calls and returns use the same budget as the applied entry.
An address with no target of the required signature gives `bad_indirect` before the callee
frame check. A failed frame reservation gives `stack_overflow`. The budget is checked before
the call attempt, and the entry frame check comes before the first budget check.

The planner creates copies only for sites the entry analysis can reach. An indirect site
with one proved definite address uses the same copy construction. For a qubit-dependent address,
the planner copies each function whose signature matches and whose address agrees with the proved
constant bits and shared qubit values. It selects candidates while the local instruction analysis
still has those relationships and retains any candidates discovered on later visits. The emitter refuses
reachable recursion and copy expansions above the limit before issuing gates. A copied frame keeps the
caller's proved literal bits and equalities between argument bits across all visits to the call site.
Every call's return analysis and emitted copy use the same argument facts at the call site, including
calls whose results are discarded. The analysis keeps literals and argument-bit identities that agree
across the reachable normal returns of the possible targets. A target proved to stop with those arguments
contributes no normal continuation or return word. The analysis translates shared identities to the
caller's argument bits for operand evaluation. The call executes and charges its normal steps, including
any fault before a return. Proofs are cached by function and normalized argument facts. Active recursive
queries and queries that exceed the proof-work allowance contribute an unknown return word.

When the first qubit-dependent jump is in a frame
entered by the definite prefix, the control construction can follow calls and returns under
the route guard. A return from a copied frame stops at the caller's continuation
until sibling routes have been lowered. If a copied program first branches on qubits
in the entry frame, or routes reach incompatible continuations, the emitter can use
the step machine. A copied fixed-charge loop can use the single-loop proof below.

The **step machine** carries one **dispatch bit** per possible program point, set for the
definite assignments whose next instruction or terminator is there. In one **tick** it evaluates
the operation at each such point once from the slot values at the start of the tick. The
dispatch bits guard the writes and successor points. Only after all reads does the machine
install the new slot values and dispatch bits. Incoming edges to a point are mutually exclusive
per assignment, so XOR joins their dispatch bits. A returned or faulted assignment stops
dispatching. At the budget boundary each still-running assignment gets the code `budget`.

A `switch` with one possible edge follows that edge directly. The call planner and
dispatcher skip case values that disagree with known selector bits or with the
polarity of bits that share a source. If the compatible cases cover every assignment to the selector's
distinct sources, they also skip the default. A switch with multiple possible edges uses
the step machine. Each remaining case compares the full selector with its case value
and combines the match with the dispatch bit at that point. Case values are distinct,
so XORing the matched dispatch bits out of the incoming dispatch bit gives the guard
for a default that remains possible. Each target reads its arguments from the same
pre-tick frame, including when several cases share a target. The whole switch costs
one step.

A qubit-dependent `call_indirect` uses the same instruction dispatch. The address is compared with
each compatible target. A matched input enters that target's copied frame if it fits below the
current stack pointer, or gives `stack_overflow`. If the possible targets leave any addresses
unmatched, the compiler XORs the match guards out of the incoming dispatch bit and records
`bad_indirect` under the leftover guard. With no compatible target, the call faults immediately.
One compatible target uses a direct transfer when its address is the only possible value.
Only successful calls advance with the next tick. A two-bit selector with two signature-compatible
addresses and two unmatched addresses needs two Toffolis to compare the addresses, a third scratch
bit for their XOR, and two inverse Toffolis to clear the work.

The C function-pointer test dispatches between two predicates on an eight-bit input. The
front lowers the ordinary C function and a device-program harness applies it with a budget
of 20. Both modes agree with direct evaluation on all 256 inputs. Each emits 70 one-qubit
gates, 6 two-qubit gates and 58 Toffolis. Peak use is 47 qubits, including 21 argument, result
and fault qubits. Run `front/test.sh --test emitted_indirect -- --nocapture` to reproduce the counts.

Dispatch uses the steps left after the definite prefix, with the first qubit-dependent jump,
switch or call target counting as the first tick when it triggers dispatch. All loops share that budget.
Nesting adds possible points to a tick. When no possible point remains, dispatch stops early.

When control gates encounter a loop without a proved pass count, the compiler can try
**saved decisions**, bits recording whether each definite input is still running at each loop test.
The first qubit-dependent jump may be the loop test or a choice between entering the loop and
returning early. At the loop test, one route goes back to the test and the other returns from the
applied function. Both routes are straight sequences of integer operations, unconditional jumps,
and returns from already-entered copied calls. The integer operations are `add`, `sub`, `and`, `or`, `xor`,
`icmp`, `select`, `zext`, `sext`, `trunc`, `mul` with a literal operand, and shifts. The proof counts the steps on each route,
including conditional and unconditional jumps and each return. At each test, a return is considered only
if its whole exit route fits in the steps left. A saved decision prevents an earlier return
from contributing again. A still-running input with no remaining affordable return must
exhaust the budget, because the skipped instructions cannot fault. Compilation reports the
construction and its reason.

For saved decisions, the compiler can enumerate all definite values of at most eight distinct
argument qubits and trace the instructions under the whole function's budget. This gives
an upper bound on the unsigned value written to each result slot. For low-bit arithmetic and
selections the compiler omits gates for bits proved zero, while keeping the declared word width
for later instructions. When every input stops, the schedule ends at the last reached return or
fault attempt. The analysis has a work limit. Above eight argument qubits, or if the trace would
exceed that limit, the compiler uses the original widths and the full remaining budget.

A pass count proved from the program may be used at any nesting depth. For example, a
logical right shift of a `w`-bit loop variable by one on each pass makes it zero after at most
`w` passes. The whole applied function still uses `budget B` to determine whether it runs
out of steps. The emitter may derive a pass count from that budget for one loop only.
It may never repeat a budget-derived inner schedule for each budget-derived outer slot.

The 8-bit Collatz test uses a 14-bit trajectory word and an 8-bit update count. It returns
after `5 + 9k` steps for `k` updates. The maximum trajectory value is 13,120 and the longest
terminating input takes 127 updates. Zero never returns. The bit-level runner checked all 256
inputs at 253 distinct budgets, including immediately before, at and after each terminating
input's return. It checked both zero and patterned destinations, unchanged inputs, and zero
scratch. The hand-written program's rows use `B = 1,148`. Counts include the forward gates, the
output and fault XORs, and all inverse gates. Peak includes the 21 input, output and fault qubits.
Depth counts layers of gates on disjoint qubits.

| Construction | One-qubit gates | Two-qubit gates | Toffolis | Peak qubits | Depth |
|---|---:|---:|---:|---:|---:|
| Step machine (1,145 ticks after 3 definite steps) | 8,410 | 53,269 | 65,688 | 26,888 | 44,745 |
| Saved decisions (128 decisions after 3 definite steps) | 7,136 | 28,513 | 19,258 | 14,330 | 3,729 |
| C Collatz, saved decisions (127 loop decisions at `B = 1,150`) | 14,152 | 36,875 | 20,252 | 15,327 | 7,001 |

Run `cargo test -p bennett-emit --test apply collatz_eight_bit_budget_sweep_and_counts -- --ignored --exact --nocapture`
to repeat the sweep and counts.

The C Collatz program uses an ordinary `unsigned` trajectory and returns zero for inputs
zero and one. The front emits a call to a helper that tests the initial value before its first
pass. Including the call and both returns, it takes five steps for inputs zero and one and
`7 + 9k` steps for `k` updates. The loop-carried value still fits in 14 bits. The front computes
the tripled value plus one before selecting the odd or even result, so that intermediate
needs at most 16 bits. The emitted circuit uses saved decisions and keeps one budget across
the wrapper and helper.

The C row was measured on the marker interface's form of the program (`emitted_collatz.rs`, against the executor
on all 256 inputs at 250 distinct budgets, including immediately before, at, and after every return cutoff; a
budget one full pass beyond the last return produced the same gate list). That form and its test were removed with
the marker interface on 2026-12-01; the handle form below is the one that runs now.

The same function in the handle interface (`front/tests/handles/collatz.c`: `bq_apply` of a private block whose
in field is the 8-bit value and whose out field is the step count) gets the step machine, not saved decisions: the
emitter tries saved decisions only for an applied function without memory, and an `apply` to a block always has
memory, the block. That is a cost debt, not a wrong result. At `-O0` the longest return takes 1,153 steps and the
circuit at that budget is 7,720 one-qubit, 136,223 two-qubit and 150,974 Toffoli gates, peak 62,193 qubits, depth
99,217; at `-O2` 1,151 steps and 8,224, 133,355, 145,304, peak 60,879, depth 99,089. A step machine grows with the
budget, so the old check of a budget one pass beyond the last return is a check of that budget's circuit. The
circuits agree with the device's direct evaluation of the `apply`, amplitude by amplitude, and bit by bit on all
256 inputs with zero and patterned destinations, at 250 budgets at each level. Run
`front/test.sh --test handles_collatz -- --include-ignored --nocapture`.

The next counts use the same convention and include the argument, eight result and five fault
qubits in the peak. The ordinary loop adds the three-bit input on odd inputs and subtracts it
on even inputs, three times. The unequal routes reach a shared return after two or three steps.
The shift loops return the bit length of the input, taking `4 + 5k` steps for `k` passes.
One nested example shifts a two-bit word and reloads the three-bit inner input in each outer
pass. The draining example instead carries the final value of its six-bit inner word across
passes of a six-bit outer loop. It emits at most six body passes for each loop. Each measurement
uses a budget that allows every input to return.

| Example and budget | Construction | One-qubit gates | Two-qubit gates | Toffolis | Peak qubits | Depth |
|---|---|---:|---:|---:|---:|---:|
| Ordinary loop, 31 | Control gates | 948 | 104 | 612 | 170 | 1,265 |
| Ordinary loop, 31 | Step machine | 460 | 326 | 354 | 181 | 639 |
| Unequal routes, 3 | Control gates | 3 | 0 | 0 | 14 | 1 |
| Unequal routes, 3 | Step machine | 6 | 6 | 0 | 14 | 12 |
| 2-bit shift, 14 | Control gates | 44 | 10 | 22 | 26 | 52 |
| 2-bit shift, 14 | Step machine | 78 | 19 | 53 | 35 | 81 |
| 3-bit shift, 19 | Control gates | 108 | 18 | 56 | 42 | 104 |
| 3-bit shift, 19 | Step machine | 134 | 49 | 132 | 62 | 165 |
| 4-bit shift, 24 | Control gates | 172 | 28 | 103 | 60 | 147 |
| 4-bit shift, 24 | Step machine | 190 | 95 | 242 | 99 | 273 |
| 5-bit shift, 29 | Control gates | 260 | 40 | 165 | 83 | 227 |
| 5-bit shift, 29 | Step machine | 254 | 157 | 383 | 146 | 405 |
| 6-bit shift, 34 | Control gates | 352 | 54 | 239 | 109 | 289 |
| 6-bit shift, 34 | Step machine | 326 | 235 | 555 | 203 | 561 |
| 8-bit shift, 44 | Control gates | 556 | 88 | 424 | 170 | 434 |
| 8-bit shift, 44 | Step machine | 494 | 439 | 992 | 347 | 945 |
| Nested shifts, 53 | Control gates | 288 | 106 | 357 | 139 | 405 |
| Nested shifts, 53 | Step machine | 1,468 | 2,810 | 5,169 | 1,675 | 1,527 |
| Draining shifts, 85 | Control gates | 868 | 248 | 847 | 310 | 1,039 |
| Draining shifts, 85 | Step machine | 4,744 | 9,342 | 18,285 | 5,614 | 4,939 |

Run `cargo test -p bennett-emit --test apply controlled_apply -- --nocapture` for the counts and
boundary checks. The simulator compares amplitudes with direct evaluation at the return
boundaries for shift widths 2 through 6 and for the nested example. The bit-level runner
checks every 8-bit input at budgets 0 through 45, with zero and patterned destinations, and
all 4,096 inputs to the 12-bit draining example at budget 85, with patterned destinations.
For 8, 9 and 10 short-circuit pairs with early returns, automatic mode emits the same
gate lists as forced dispatch, with 3,343, 4,544 and 5,999 gates respectively.
The literal-switch loop test selects the default edge back to an unchanged word.
Nonzero inputs exhaust the budget in both modes because that edge never shifts the word.

**Arithmetic counts.** The table counts native Toffolis for each gadget, including
the reversal that clears its own work wires after copying the result. An `or`
of two words with distinct variable bits uses one Toffoli per bit pair by
complementing the inputs and result of an AND. For a product
of two words with distinct variable bits, `P` counts bit pairs in the retained columns,
`F` counts full adders that produce a carry and `H` counts half adders that produce a
carry. The product uses `2(P + 2F + H)` Toffolis, or `6w² − 6w` for two words of width
`w ≥ 2` with a double-width result. The general remainder uses `6pm` for a dividend
with `p` possible significant bits and a divisor with `m`. A general unsigned quotient
uses `6pm − 2m` Toffolis. An eight-bit unsigned quotient at `B = 2` including its zero
test, output and fault XORs, and full reversal uses 2,331 two-qubit gates and 772 Toffolis
and peaks at 520 qubits. For independent `w`-bit signed operands, both trial widths
are `w`. The two input negations and one result negation add a total of
`6 max(2w − 3, 0)` Toffolis, including local reversal. The zero test for a divisor
of `m` distinct variable bits uses `2(m − 1)` for `m ≥ 1`. A known nonzero modulus
needs no zero-test gates, and a power-of-two modulus needs no reduction gates.

| Operand width `w` | Product, `6w² − 6w` | Remainder, `p = 2w, m = w` | Variable divisor zero test, `2(w − 1)` |
|---:|---:|---:|---:|
| 4 | 72 | 192 | 6 |
| 6 | 180 | 432 | 10 |
| 8 | 336 | 768 | 14 |
| 64 | 24,192 | 49,152 | 126 |

For a variable shift of an independent `w`-bit word by a `w`-bit amount, a logical stage
at distance `d` uses `2w − d` Toffolis. An arithmetic right stage uses `2(w − 1)`.
If `t` is the number of trailing zero bits of `w`, the range comparison uses `w − t − 1`
Toffolis, and clearing an out-of-range result uses `w`. The gadget doubles the sum of
these costs to clear its work wires after copying the result.

A switch at the start of dispatch with `k` explicit cases and a selector made of `w`
distinct variable bits uses `k(w − 1)` Toffolis for the case matches. The default guard
uses XOR gates. With separate targets that return constants, the complete circuit
uses `2k(w − 1)` Toffolis, including reversal.

The C Grover test uses the ordinary predicate that sums the decimal digits of an 8-bit
input and checks for 12. At `B = 40` and two Grover iterations, the emitted gates and direct
evaluation give the same amplitudes after each `apply` and before measurement. They also
give the same measured result with the same seed. Each emitted circuit releases its
scratch in zero.

The complete `mulmod` applies a double-width product followed by remainder with
modulus `2^w − 3` held in an ordinary value. Both modes emit the same gate list at
`B = 7`. For `3 ≤ w ≤ 64`, reversing both gadgets after copying the result gives
`2((6w² − 6w) + 6(2w)w) = 36w² − 12w` Toffolis. At width two the modulus is
one, so the remainder takes no gates and the complete circuit uses 24 Toffolis
for the product and its reversal. Peak qubits include both inputs, the output and
the fault register.

| Operand width `w` | One-qubit gates | Two-qubit gates | Toffolis | Peak qubits | Depth |
|---:|---:|---:|---:|---:|---:|
| 2 | 0 | 24 | 24 | 23 | 34 |
| 3 | 440 | 765 | 288 | 165 | 440 |
| 4 | 780 | 1,436 | 528 | 282 | 754 |
| 6 | 1,748 | 3,402 | 1,224 | 612 | 1,622 |
| 8 | 3,100 | 6,200 | 2,208 | 1,070 | 2,814 |
| 64 | 196,860 | 422,336 | 146,688 | 65,862 | 166,110 |

Run `cargo test -p bennett-emit --test apply controlled_apply::mulmod -- --nocapture`
to repeat the measurements. At widths 4, 6 and 8 the simulator compares exact
amplitudes with direct evaluation at budgets 6, 7 and 8. The bit-level runner checks
all operand pairs at widths 2, 3, 4, 6 and 8, and 128 sampled pairs and five corner pairs at
width 64. It checks unchanged inputs, XOR into the two destinations, and zero scratch.

**In-place modular multiplication.** The compiler can reuse a residue word in a
single shift loop. It recognises an unsigned product followed by a remainder,
including a direct helper that returns that pair of operations. The loop carries
the remainder back as its next residue. A conditional update can use the low
exponent bit and pass the old residue through the other route. The exponent shifts
right by one each pass, and the base is squared and reduced by the same modulus.
The test can sit before the body or at its end.

For up to eight independent input qubits carrying the exponent, the compiler can
prove the recurrence over every definite input. It follows the copied calls and
returns and transfers the values on each feasible edge, including distinct entries
to the loop and iterations with multiple updates. The block form supplies the
private object's fixed base and its input bytes at entry. Loads and stores must
use addresses fixed at their sites. The proof carries the private byte versions
through those accesses and joins the definite initial residue, base and modulus
across the reached routes.

The proof follows preserved projections of the exponent and checks the exact
products and squarings. Each stage takes the factor carried by the preceding
modular square, even when successive factors have the same numerical value.
When the first definite product could be either a square or a residue update,
the proof checks its role against the subsequent uses and the complete return.
A pending product records the factor stage and the residue version read at
multiplication. Its reduction can advance only that same residue version. A
product using the definite initial residue must be reduced before any update.
The observed updates occur in stage order, at most once per exponent bit.
For every input the scheduled enable must match an update the program reaches
and takes. An even update needs a nonzero remaining exponent as well as a clear
low bit. Every instruction and terminator in a complete return counts against
the original budget. After each update the proof tracks a fresh set of opaque
residue bits. Their last version must match all returned bits in order, including
every output field and any untouched image bytes. A return that reaches no
update must give the same initial residue. The proof requires exact conversions,
a nonfaulting route, and an inverse for each scheduled multiplier.

The compiler charges a fixed allowance per applied call, independent of its
step budget, for fact visits, copied slots and byte versions, factor checks,
return steps, the bytes read and bits built or compared, and the gates built or
scanned. The new proof compares the completed circuit with the existing
lowering. It requires no increase in Toffolis, scratch or peak qubits. The
interface stays the same, so a reduction in scratch also reduces the peak.
It prefers a reduction in Toffolis or scratch. When both tie, it requires fewer
one- and two-qubit gates in total and no increase in isolated depth. The
allowance also covers a replay with the other role for an ambiguous initial
product. Exhausting it keeps the existing lowering.

The structural proof also serves wider exponents and exponents already combined
with constants. It checks the data flow before allocating the residue. The product has one
use. The old residue can feed the update, pass through the skipped route or leave
the loop before another update. The initial residue must be a known value below the
known modulus, which fits in 64 bits. The remainder preserves that bound. The
compiler checks the widths of the products, squarings and output conversions.
When checking a route, the compiler records the comparison value for that edge
before it transfers any block arguments. Each multiplier must have a computed
and verified modular inverse. An upper bound on the full route length, including
calls, returns, branches and exits, must fit the applied function's single budget.
The shift gives the pass count independently of that budget. Any failed proof
leaves the existing compilation and fault behaviour in use.

Ordinary emission finds the first qubit-dependent jump and supplies the
number of successful steps before it. A resolved indirect call can enter the
definite prefix just like a direct call. The compiler recognises the loop shape
before saving its entry slots and circuit position. It keeps that entry while
control stays inside the loop and tries the proof at the first qubit-dependent
jump. Control that reaches the loop exit with every jump definite keeps ordinary
emission. Both constructions use temporary wire identities. The compiler merges
overlapping or adjacent interface ranges and maps each resulting span with one
offset. Overlapping arguments keep sharing the same wires, and layout storage
depends on the number of spans. Only the selected block's scratch range must fit
the caller's wire placement. The compiler charges the
entry and the longest loop route before trying an exit. It requires a successful replay
of the zero-exponent exit when the original entry comparison can take it.
When that comparison excludes zero and skipping its exit is needed for the proof, automatic
emission also tries the prior control construction. For this structural candidate the comparison
requires an improvement in at least one counted resource, with Toffolis, scratch, peak qubits,
one- and two-qubit gates and isolated depth all equal or lower. It counts the complete
compute, copy and reversal. The value proof uses the Toffoli and scratch priorities described above.
Each exit replay stops at its remaining budget. The replays use the initial residue or fresh
symbolic residue bits. Inside the loop frame it follows only lossless conversions
and unconditional transfers, since it has replaced the loop's computation.
After a return to a caller it has the caller's suspended state, including the
private byte versions, and can follow memory accesses. A successful replay
must end with the same residue bits in the output. A possible fault, unresolved
choice or unknown result keeps ordinary emission. The replay charges every step
against the original budget. It can elide a proved store and load on the way
out because only the result and fault are visible after the call. Functions
using dynamic stack operations keep ordinary emission.

For an `n`-bit residue the gates accumulate the modular product in an `n + 1`-bit
temporary word by adding one constant per set residue bit under the update control.
Each modular addition subtracts the
modulus, restores it when the subtraction is negative, and clears that decision.
A controlled exchange puts the new value in the residue. Subtracting the product
of the new residue and the inverse multiplier clears the old value from the
temporary word. The controls leave the residue unchanged on an unused update.
The temporary and adder work qubits return to zero on each pass. At the end the
oracle XORs the residue into the target and reverses the computation to release
its work qubits.

Run `cargo test -p bennett-emit modular` for the gadget and the proof and fallback checks.

**Period finding from C.** The C square-and-multiply function receives the whole
eight-bit exponent register in one `apply` with `B = 96`. The compiler schedules
eight controlled passes using the same residue word through the copied call.
The test requires this in-place construction and checks the amplitudes immediately
after the oracle against direct evaluation, then runs Fourier gates in device IR
before the measurement written in C. The exponent probabilities agree with the exact
Fourier sum to within `5.6e-16` for 15 and `2.5e-16` for 21.

The hand-built oracle uses ripple-carry modular additions of constants to multiply
in place under each exponent bit. The adder omits the unused top carry. The inverse
multiplier clears the multiplication's temporary word. The oracle copies its residue
by XOR and reverses the computation. The bit-level test checks both circuits on all
256 exponents with zero and patterned destinations. It checks the preserved exponent,
the XOR of the expected residue, the fault bits, and the cleared scratch.

Gate counts and depth cover the exponentiation. Both gate lists use the same
cancellation of adjacent identical Toffolis and count a Toffoli as one native gate.
The isolated peak includes eight exponent, eight output and five fault qubits,
including the output's high zero bits. Scratch is the peak beyond those 21 qubits.
The harness peak is measured by running each oracle inside the same C harness with
the Fourier gates. It includes two further five-qubit fault registers that remain
live across the exponentiation.

| Modulus and base | Oracle construction | Toffolis | Isolated peak qubits | Scratch | Harness peak qubits | Oracle depth |
|---|---|---:|---:|---:|---:|---:|
| 15, base 7 | C, in-place updates | 1,552 | 37 | 16 | 47 | 3,695 |
| 15, base 7 | Hand-built, controlled modular multiplications | 1,552 | 37 | 16 | 47 | 4,015 |
| 21, base 2 | C, in-place updates | 9,240 | 40 | 19 | 50 | 22,459 |
| 21, base 2 | Hand-built, controlled modular multiplications | 9,240 | 40 | 19 | 50 | 24,059 |

Both C oracles match the hand-built Toffoli counts and full harness peaks. Before
the in-place update, the C oracles used 3,228 and 18,999 Toffolis and peaked at
543 and 763 qubits in the harness. They retained intermediate products, remainders
and guards across passes. The in-place construction reuses the residue and the
accumulator and adder work qubits. The benchmark enforces the factor-of-two limit
on both the Toffoli count and the full harness peak.

The C rows were measured on the marker interface's form of the program (`emitted_shor.rs`), removed with that
interface on 2026-12-01. The handle form equals them: "Shor for 15 and 21 against the hand-built circuit" below,
`front/test.sh --test handles_shor_baseline -- --nocapture`.

**Private-block argument passing.** The emitter test models the scalar form
in `docs/HANDLES.md`, sections 6 and 8.3. It compares the register form with a
scalar wrapper that passes the same eight input and output bits through private
memory. It uses the front's lowered exponentiation for 15, an eight-bit
identity and the eight-bit predicate `x == 42`. An image containing the scalar
function pointer and two zeroed 64-bit members is copied into a block at address
16. An input byte overwrites the low byte of the second member. The wrapper loads
the pointer and the full 64-bit argument, calls the function through the pointer,
and stores the 64-bit result in the third member. The output is its low byte.

The fixture assumes successful placement and field checks. The chosen block is
free and outside the heap and live stack, with the same address for every input
and budget. The field widths, offsets and directions are fixed in the program. Today's register-form `apply` charges six instructions to copy
the image, one to write the input, one to enter the wrapper and one to load the
output. The handle device does the setup and extraction outside the budget and
passes the block address in the entry state. The model also charges a return to
pass the extracted byte to today's XOR destination. The budget includes the
wrapper body and the adapter to the same eight-bit function. The exponentiation
has 96 steps available in each case plus the model's wrapper and adapter charges.

Both circuit lists use the adjacent Toffoli cancellation above. An operation is
a gate, scratch allocation or scratch release. The isolated interface holds
21 qubits. The Shor harness peak is counted with the same register allocations
as the period-finding test. The Fourier gates only use the live exponent
register. For every row the test compares all 256 inputs with the executor and
checks both zero and patterned XOR destinations and zeroed scratch.

| Function | Input form | Construction | One-qubit | Two-qubit | Toffolis | Isolated peak | Harness peak | Operations | Inputs agreed |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|
| Identity | Registers | Definite | 0 | 8 | 0 | 21 | — | 10 | 256/256 |
| Identity | Private block | Definite | 0 | 40 | 0 | 37 | — | 42 | 256/256 |
| Predicate | Registers | Definite | 20 | 1 | 14 | 28 | — | 37 | 256/256 |
| Predicate | Private block | Definite | 20 | 19 | 14 | 37 | — | 55 | 256/256 |
| Shor 15, base 7 | Registers | In-place, eight passes | 962 | 3,236 | 1,552 | 37 | 47 | 5,752 | 256/256 |
| Shor 15, base 7 | Private block | Step machine, 99 ticks | 98,796 | 186,069 | 86,810 | 7,875 | 7,885 | 371,677 | 256/256 |

At baseline, the direct-call and definite indirect-call variants reproduced
the register counts for identity and predicate. The private block stores eight nonconstant
input bits and eight identity or one predicate result bits. Each stored bit
accounts for one retained qubit and two CNOTs including the inverse. Both
loads of field values reuse the stored bit references, and all image values
are definite. The stores account for all 16 qubits and 32 CNOTs added to
identity and all nine qubits and 18 CNOTs added to predicate.

In the baseline Shor fixture a direct call through the adapter also reproduces
the register counts. A definite indirect call without memory leaves the in-place
construction and emits 1,306 one-qubit gates, 570 two-qubit gates and 3,228
Toffolis, with a peak of 533 qubits (543 in the harness) and 5,106 operations.
The in-place proof follows direct calls and lossless conversions. The
indirect call and its address instruction lie outside that proof. The block
also stores its result after the input-dependent loop, which requires the
step machine. To separate dispatch from the wrapper, forcing the register
form to use the step machine at the same 99 ticks uses 98,796 one-qubit gates,
183,785 CNOTs and 82,280 Toffolis. It peaks at 6,741 isolated qubits and
6,751 in the harness, with 364,863 operations. Thus 80,728 of the extra
85,258 Toffolis already occur in register-only dispatch. At the usual budget
of 96 the forced register form emits 93 ticks and uses 74,228 Toffolis.

Against the matched dispatch run, the wrapper adds 2,284 CNOTs, 4,530
Toffolis and 1,134 peak qubits. These counts include dispatch through the
wrapper's returns and the guarded result stores. The memory counters attribute
234 retained qubits and 1,360 gates, including the inverse, to fixed-address
memory. The eight input copies account for eight of those qubits and 16 of
those gates. The remaining memory cost comes from guarded writes to the
result, attempted on different return ticks.

After extending the modular proof through the wrapper, the register rows stay
at the counts above. The private-block measurements in automatic mode are:

| Function | Construction | One-qubit | Two-qubit | Toffolis | Isolated peak | Harness peak | Operations | Inputs agreed |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Identity | Definite | 0 | 40 | 0 | 37 | — | 42 | 256/256 |
| Predicate | Definite | 20 | 19 | 14 | 37 | — | 55 | 256/256 |
| Shor 15, base 7 | In-place, eight passes | 962 | 3,252 | 1,552 | 45 | 55 | 5,768 | 256/256 |

At that step, Shor's definite indirect call without the block matched the
register form. The block retained eight input copies, accounting for all 16 additional CNOTs
and eight additional qubits. The benchmark checks the Toffoli count and both
peaks against twice the hand-built circuit's counts.

Sharing source bits for unconditional stores removes the remaining copies.
The private-block and register forms now have the same counts in automatic mode.

| Function | Construction | One-qubit | Two-qubit | Toffolis | Isolated peak | Harness peak | Operations | Inputs agreed |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Identity | Definite | 0 | 8 | 0 | 21 | — | 10 | 256/256 |
| Predicate | Definite | 20 | 1 | 14 | 28 | — | 37 | 256/256 |
| Shor 15, base 7 | In-place, eight passes | 962 | 3,236 | 1,552 | 37 | 47 | 5,752 | 256/256 |

Run `cargo test -p bennett-emit --test handle_price -- --nocapture` to repeat
the measurements.

**`apply` to a block** (`compile_block_apply`, `crates/emit/src/apply/block.rs`) is compiled by the same
constructions, with one budget for the whole applied function. The device resolves the instruction's operands
after its checks (`bennett_exec::BlockApplyInput`): the block's base and size, each field's qubits and the
address of its first byte, the control qubits, the five low fault qubits, and a placement or setup failure as
the result on every input; while it compiles, its memory holds the image in the block, as every input's run
starts (the bytes are put back after). The applied function's one argument is the base, a definite value. Its
private memory is that memory with each *in* field's qubits in its bytes, least significant first, the unused
high bits 0: only those bytes become symbolic, so an image costs the emitter host memory only where an
instruction reaches it. Setup and extraction take no steps. A return of the applied function gives the *out*
fields' bits as the private memory holds them at that return, whichever construction reaches it, and the copy
XORs them into the *out* fields' qubits, which the wire layout places first, in list order; a fault code goes
into the fault qubits. Each copy is enabled where every control is 1: the controls' AND is computed into fresh
wires inside the copy and cleared there, so an `apply` without controls gets the gates of the register form and
the compute and undo halves never depend on the controls. A result known before any step (a failed placement
or setup, then a budget of 0) is copied under the controls without planning the function. In fields take part
in the address proofs as argument registers do. A load in the applied function's entry block before any store
or call (the block not entered again) reads the memory at entry, so the call planner's constants take the
image's bytes outside the in fields: a function pointer in the image, as the library's scalar forms pass the
function they apply (`bq_w1` in `front/include/bq.h`), is one call, not a copy of every function of its type.
The analysis keeps no other memory facts: a load after a jump, a store or a call is unknown to the planner
(a debt in "Not yet").
Words wider than 128 bits (out fields can be) are compared bit by bit, never as integers. Shor for 15's
`modexp` of `examples/handles/shor.c`, written as a device program (the block `{base, modulus, exponent,
residue}`, the fixture's `powmod`), compiles at its measured budget of 100 steps to the register form's
circuit: 962 one-qubit gates, 3,236 CNOTs, 1,552 Toffolis, 16 scratch wires (37 qubits with its interface).
With one step less, an input ends at the budget, and the step machine's circuit has 74,162 Toffolis. With
`powmod` inlined at clang `-O2`, the value proof gives the same in-place counts at the finishing budget of 99 steps.
At 98 steps the step machine gives the budget fault for exponent 255. Tests
(`crates/emit/tests/block_apply.rs`) compare the simulator's direct evaluation with this circuit on the
executor's gate compiler path, state against state: in the small cases with every value of every in field
present and out, fault and control qubits in superposition (unequal amplitudes and phases on the fault qubits
in one), and the 72-qubit field one input position at a time, each of the 72. They cover control gates, the
step machine and private memory, budgets one below, at and one above the measured steps, the exact fault code
of each input (8, 19 to 24 and the faults of ordinary code), placement, setup and zero-budget results, fields
over 64 and over 128 qubits, partial bytes, shared *in* qubits, an out field in the fault register's sixth
qubit (a result, not a fault), controls, the checks of 6.2 and the compiler's own interface checks (an
unmarked function, a control at the last wire), a function pointer in the image beside a recursive function of
its type, and a 512 KiB image under a 192 MiB address-space limit. A varying address inside the block is
refused by name, as for any memory outside declared data ("a proved address bound within a declared memory
region"): a cost and coverage debt.

The counting and OpenQASM devices use the compiler for each `apply` they reach. Pass
`--apply-circuit auto` to run the same gates on the simulator, or `--apply-circuit step-machine`
to select instruction dispatch whenever control depends on qubits. These modes implement the
machine's fault semantics, writing fault codes into the program's register. The reference
simulator run is `bennett run --machine-meaning` with its default direct evaluation.

Before consulting the budget, the emitter checks every instruction and terminator in every
planned function copy, including those in bypassed blocks. Planning follows each path until an
unconditional instruction fault or a call with no possible returning target. The emitter summarizes
possible returns with unconstrained function arguments. It schedules direct callees before their
callers and propagates newly found returns to dependent summaries. A copied frame retains the control
facts from a summary used to rule out its return, including when the frame would otherwise skip the
constant analysis. A call at the stopping point stays in the plan. It can fault there or enter a copied frame that
will fault or exhaust the budget. In that frame, each attempted instruction uses the same budget as
the call that entered it. Other live predecessors can still reach a shared continuation.

A proved shift amount uses fixed wiring and a proved switch selector follows one target. A qubit-held amount
uses the shift circuit. A switch with several possible edges uses step machine dispatch.

Each function copy has one word of facts per slot, shared across blocks and visits. Within
a block, an operand can use the word just computed there. An absent word means its facts
are pending. The first word supplies the initial facts. When words meet, matching constants
and matching argument bits survive. Conflicts and other computed qubit bits become unknown bits
identified by slot and bit index. The analysis starts at the entry and follows the selected
edge when a conditional jump or switch folds to a constant. For a qubit-held condition it
follows both edges. For a qubit-held switch selector it follows the cases and default its
bit facts permit. It waits for operands whose facts are pending. Reachability can grow as
more facts arrive, including on later loop visits. Dispatch starts with the possible switch edges
and indirect targets recorded by the analysis. It reads the selector or address for the current
visit and combines each match with the incoming dispatch bit.
Refusals for given arguments apply at every budget, including zero.

The controller resolves the targets and arguments first, keeping dangling and aliased
handles as enclosing faults. It checks entry frame space, then builds and validates the
whole circuit before sending an allocation or gate for that `apply`. A compiler refusal stops
the enclosing run and leaves the result and fault registers as supplied. An unsupported-operation
error identifies the function, operation, block and instruction index, and the construction needed.
Other compiler errors report an invalid circuit interface or exhausted wire address space.

**Faults for some argument values.** With a fault register that starts at 0, measuring it afterwards finds a
fault with probability equal to the total weight of the faulting configurations, and the state collapses onto
the outcome found; nothing in the program learns more than that one measurement shows. The executor sees every
configuration.
It counts each `apply` execution that faulted for some configuration of nonzero amplitude, with their weight,
in the run statistics. By default such an `apply` of the register form stops the run (an `apply` to a block
writes its fault codes in its fault register in every mode) with the run error `region fault`, leaving the
state as it was before the `apply`. Either `--allow-region-faults` or `--machine-meaning` lets the run go
on, for programs that read their fault registers on purpose (`examples/fault.bn`). Programs from `front` are
always run with the stop in the tests. The stop is the simulator's ("The simulator's own stops and reports",
below); the program's meaning is the fault code in the register.

### `apply` to a block

`apply F budget B, fault R, image(P, S), fields(Q, M), ctrl list(C, N)` (`Inst::ApplyBlock`,
`crates/exec/src/apply_block.rs`) is the handle interface's `apply` (`docs/HANDLES.md`, section 6), one
instruction whose every operand is a value given at run time: the function address `F`, the budget, the fault
register's handle, the image's address and size, the field list's address and count (40-byte entries of
6.1), the control list's (16-byte entries, "Control lists" in `docs/SYNTAX.md`). An *apply target* is a
function the device program marks `applied func`, with one `i64` parameter, the block's address, and no
result. `bennett-front` marks them from the compiled C signatures (D11; "Translating the handle interface"
below). The device does not recompute the set.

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

The gate emitter compiles it ("`apply` to a block" under the emitter's measurements above) and the executor
runs that circuit when it is given a gate compiler for both forms (`bennett_emit::GateCompiler`), as the CLI's
counter, OpenQASM writer and `--apply-circuit` are; a compiler without the form refuses it by name
(`RunError::Device`, "apply to a block is evaluated by the simulator only").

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
  below +0), each lowered as the floating-point section says. A reduction over a vector of scalable length is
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
   plain clang's up to value names on three of `examples/handles` under six option sets), and the result is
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
C predicate and Shor for 15 (`examples/handles/`) are linked with musl by `rt/musl/link.py`, every unit through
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
(`examples/handles/grover_sqlite.c`) and the pinned SQLite 3.54.1 amalgamation (its SHA-256 checked) are two units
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

**Strict mode** (the maintainer's decision of 2026-11-16): a check of the simulator that no device can make,
because it looks at every configuration, is a diagnostic, as a sanitizer's is, and strict mode, which makes it,
is the default. The one such check is the stop at an `apply` of the register form (`apply @f(...)`)
faulting for some values of its arguments. `apply` to a block never stops there: its faults are values in its
fault register in every mode, as the handle interface requires (`docs/HANDLES.md`, D10).
`allow_region_faults` (`--allow-region-faults`) and `Options::machine_meaning` (`--machine-meaning`) each turn
it off. Both options stay. In `crates/exec/tests/strict.rs`, an `apply` out of budget stops the run
in strict mode. With `machine_meaning` the outcome matches `allow_region_faults` seed by seed.

## What is promised about coherence

The guarantee for ordinary code that depends on qubits was set on 2026-11-13 and widened on
2026-11-18. **Coherence** is the ability of amplitudes of different basis configurations to
interfere. Keeping a record of an old value can prevent interference between configurations
with different old values.

1. **Classical results are exact.** If the state was classical before, the C code runs, and you measure, you get
   what the C program says. By linearity the same holds for each definite value of a superposition measured at
   once. For the device program this is what `apply` means ("`apply`"); that the front lowers C to a device
   program with the C program's meaning is the toolchain's own claim, checked against native builds
   ("From C to a device program"), not something the argument for `apply` shows.
2. **Coherence is guaranteed for the shapes listed below.** The class may grow and may never shrink.
   Name each added shape and mark every shape **proved** or **tested only**. The front must warn
   when a program uses a tested-only shape. Supplying the missing proofs remains future work.
3. **Everywhere else, how much coherence survives is unspecified.** The toolchain may keep more or less of what
   was overwritten as it sees fit. Leaving it entangled is not a bug and not refused; the toolchain warns.
4. **Un-running code after something changed what it read or wrote** is likewise not refused. The result is
   unspecified and the toolchain warns.

| Shape | Status | Guarantee |
|---|---|---|
| Gates | Proved | A gate is unitary and retains no record. |
| `apply`: the result XORed into the out register | Proved | XOR with a definite result is reversible, and `apply` clears its scratch. |
| A computation run and then reversed with everything it read unchanged | Proved | The inverse operations undo the forward operations. |

These guarantees cover successful operations. Releasing a fault register can also remove
interference between inputs that fault and those that succeed.

Until 2026-12-01 the class also held the shapes the marker interface's front made of code that depends on a qubit:
in-place bijections, stores at a definite address whose old value is known or can be recomputed (both proved), gate
loops and updates inside loops under a qubit, applied calls with qubit-dependent arguments and overwrites that keep
the old value (tested only, by the randomised state comparisons recorded in `docs/RECORDS.md`, "Randomised
differential runs"). They went with that interface. Their restatement in the handle interface is owed
(`HANDOFF.md`, "Next steps").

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
musl's hexadecimal formatting path is a low-priority debt (`front/tests/tests/printf_hex_float.rs`).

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
and x87 (`front/tests/tests/softfloat.rs`): no other difference in any operation or conversion, NaN bits
included, except for out-of-range conversions, which C leaves undefined. Under each of the four rounding modes,
with the exception flags, the same holds (`front/tests/tests/fenv.rs`): out of range a conversion raises
invalid as natively, and when two or more operands of `fma` are NaNs which comes back stays unspecified. `long double` encodings no arithmetic
produces (pseudo-denormals, unnormals, pseudo-infinities, pseudo-NaNs, written through memory) are read as x87
reads every operand: a pseudo-denormal as the denormal of the same value, the others as invalid operands
giving x87's indefinite (`rt/softfloat/README.md`, "Noncanonical long double operands"). Where the native
program calls software rather than x87 instructions (glibc's `fmal`, libgcc's truncations to `_Float16` and
`__bf16`), that software reads such encodings at face value, and the device differs there. glibc's `roundl`
and `roundevenl` are software too; the runtime's follow their bit operations on these encodings.
`powi(x, 1)` returns its argument's bits, noncanonical ones included, as libgcc's loop does
(`rt/softfloat/README.md`, "Independent conformance pass").

## Text form

Line-oriented and writable by hand, in the style of LLVM assembly. No hashes, no embedded JSON, no version
negotiation. The exact syntax is whatever the single reader in `ir` accepts; `examples/` shows it.

## Tests

- `examples/*.bn`: hand-written programs with expected results, including the thesis program and an interference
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
exactly. Its ordinary update is a second reading of the [step specification](APPLY-STEP.md) and the stack rule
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

Independent fp-front probes compare powi's extreme integer exponents, long-double rounding at each
binary point, and classification at all five widths against native `-O0` and `-O2` builds. Three
ignored minimal witnesses record lroundl/llroundl's unsupported-encoding differences and optimized
native bfloat signbit's incorrect zero. Input admission is also checked through stdin and files,
including preservation of an existing output on failure. Scope and counts: `rt/softfloat/README.md`,
"Independent fp-front follow-up".

Tests constrain behavior, with witnesses that would fail for the intended defect:

- Derive small expected results independently, by hand, a dense calculation, an exact arithmetic oracle,
  or native execution. Reusing the implementation's classifier, allocator, or producer as the oracle
  only checks agreement with itself. Corrupt the purportedly verified input and require rejection.
- Exercise admitted syntax end to end. Parsing, a variant name in a test, or one successful execution
  does not prove the operation's result, refusal, or fault. Compare the complete expected outcome and
  exact error kind, including unused functions and unreachable blocks when the contract covers them.
- Vary every operand that should affect an answer. Include unequal, nonzero values and dirty output
  and fault registers; repeated XOR can hide a wrong fault through cancellation. Prove that a seeded
  defect is observable before trusting a test. Mutate changed Rust lines before a step lands, separately
  from the fast suite (`docs/CHECKS.md`); retain regressions for real survivors.
- At each reversible step compare complete independently captured state: memory, slots, frames, stack,
  tape and amplitudes. Test forward/reverse/forward, nested `apply`, faults and failed rollback;
  final return values alone miss corrupted state. Compare an applied function over every small input,
  dirty output and fault value with direct evaluation and an independent state oracle.
- Permute function and block order for semantic analyses; repeat calls and vary call paths. An analysis
  must not inherit an answer from whichever function or predecessor happened to be visited first.
- Exhaust small finite domains. At boundaries use below/at/above cases, zero and empty input, extreme
  widths and alignment, aliasing, repeated uses, nested control flow and resource exhaustion. An empty
  discovered test set or all-skipped run is not evidence of success. Large generated and corpus sweeps
  stay separate from the seconds-long suite, with a small executed regression retained for each finding.
- Check numerical boundaries against exact arithmetic or native bits, including signed zero, NaNs in
  every operand position, infinities, subnormals, rounding ties and directed modes. An ulp tolerance can
  hide a wrong rounding side. For numeric conversions/comparisons include values equal as f64 but
  unequal exactly, including neighboring integers beyond 2^53. State any allowed NaN or phase equivalence.
- Generate ABI matrices across scalar widths, vector shapes, mixed and homogeneous aggregates,
  alignment, by-value copies and variadic/direct/indirect/prototype-mismatch calls. Compare actual
  native bytes, statuses and output, with the pinned compiler; a hand-maintained list of familiar types
  missed entire classes. Verify that input/output or argument aliases cannot silently change meaning.
- For a checker, test both false acceptance and false rejection: broken certificates, stale artifacts,
  a different pushed revision, malformed/empty maps, and adversarial tokens where lexical checks are
  appropriate. A passing old log is never a check of new source. Keep documented numbers reproducible
  from result data; distinguish skipped, refused, faulting, crashing and wrong-result runs.
- Scale at least one parser/search witness beyond the usual small fixture when investigating recursion,
  stack or asymptotic cost. Report throughput, work and memory separately from correctness; do not gate
  correctness on noisy wall time. A measurement must exercise the path whose cost it claims.

The ten automatic checks, their entry points, seeded witnesses, pin scope, and hook installation are in
`docs/CHECKS.md`. Each uses exact expectations or source/compiler discovery, without a maintained
example list, allowed-hit count, mutation percentage, or performance threshold. Gaps stay explicit debts.

## Not yet

The optimiser, lowering the full device language to gates, certificates, target descriptions and a binary
format.

The handle interface's front end ("The declaration check" above):

- **The call planner knows the image's bytes only in the applied function's entry block**, before its first
  jump, store or call. A function pointer loaded from the image after an unconditional jump, or after a store to
  another byte, is unknown to the planner, which then plans every function of its type and refuses the `apply`
  by name if one of them cannot be copied (witness: `a_pointer_loaded_after_a_jump_is_refused_by_name` in
  `crates/emit/tests/block_apply.rs`, with a recursive function of the pointer's type beside it, "recursive call
  frames"; the simulator gives 7). Route: memory facts in the constant analysis along control flow, the image's
  known bytes carried across edges, met at joins and removed by any store or call that may change them.
- **The modular value proof enumerates up to eight independent exponent qubits.** Wider inputs, or
  recurrences that cannot be followed with exact value transfers and fixed-address memory operations,
  use the existing lowering. Route: reuse common facts along edges without enumerating the entire
  exponent domain.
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

| Refused inside emitted `apply` | Construction needed |
|---|---|
| A reachable direct or indirect call candidate that recurses or raises the copy total above 16,384 slots and program points | Shared call frames and return positions |
| An indirect call whose joined address bits admit an impossible recursive target, for example addresses 1 and 2 held in a loop parameter | Track sets of possible addresses at joins if a measured program needs the precision |
| `retaddr` | Pass the suspended callers' return sites in one field of the apply input and derive the applied function's return sites from its copied calls |
| Varying-address `load` or `store` without a proved bound within a declared memory region | Prove the range or declare its full span |
| `setjmp`, `longjmp` | Private memory and non-local control transfer |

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


Floating point: the strict 16-bit refusal is drawn on the function that holds the value after clang's inlining,
so a non-strict helper on `_Float16` or `__bf16` that clang inlines at `-O2` into a strict caller is refused
though native code computes it (an over-refusal, no wrong result: `front/tests/tests/fenv.rs`,
`a_non_strict_half_helper_inlined_into_a_strict_caller_is_computed`, ignored). Route: check each operation in the
function it was written in, before the front's own inlining, from the debug location or a mark clang leaves.

## Open questions

- **Budget unit.** Steps should be counted in something the source fixes (executed instructions of the normalised
  LLVM bitcode), so that a better lowering never changes which inputs fault. How the plugin tells the executor which
  instructions count is undecided.
- **The adjoint of an applied computation that is not its own inverse.** Gates under qubit control and
  bijective in-place updates are done (above) without one.
- **Reversing ordinary code later.** A narrow static form of `mark` and `rewind`, with each mark
  paired with its rewind in the text, has a proof and may be added with its check
  (`HANDOFF.md`, "Decisions in force"). A program that needs to reverse gates writes the
  forward and inverse sequences explicitly.
- **Channels.** A dirty discard is the partial trace, measurement is described by effects, noise by channels; the
  finished Bennett covers them (maintainer, 2026-11-13). This step has unitaries, measurement and the partial
  trace (`qfree`, since 2026-11-17), the simulator keeping a purification. Nothing in
  the device program should make channels impossible to add.
- **Exact amplitudes** for the permutation tier.
- **Integers wider than 128 bits.** The device program has integers up to 128 bits (decided 2026-11-13: Rust's
  `u128` gives their semantics; splitting them in the front would need a type legaliser, which LLVM has only in
  SelectionDAG). Wider ones are refused by name.
