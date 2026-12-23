# Gate emitter and counts

- [What a device carries out](#what-a-device-carries-out)
- [OpenQASM output](#openqasm-output)
- [Clearing by measurement](#clearing-by-measurement)
- [Gate emitter](#gate-emitter)

## What a device carries out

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

## OpenQASM output

`bennett run --device qasm --qasm-output FILE` streams the quantum commands of one execution to a
temporary file beside the requested path. The final comment gives the return and its scalar value
when present, or the fault or stop reason, along with the run status assigned to that controller
outcome. The terminal run summary, including the gate compiler's report of each `apply`, follows
publication and can independently affect the process exit status; a trace that is not published
leaves no such report. The counter and the simulator print each report as they compile the `apply`. The exporter publishes the completed trace without replacing an existing file. A rejected
start or a trace write error leaves the requested path untouched. The trace has the usual permissions
for a new file in its directory, including the process umask on Unix.

As with the counter, `apply` is compiled to gates. Both devices decompose gates beyond
the native controls described under [What a device carries out](#what-a-device-carries-out), so their one-qubit, two-qubit and Toffoli gate totals agree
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
([Running a program](device.md#running-a-program-exec), [design detail](../DEBTS.md#design-detail)). Synthetic outcomes need no simulation. Declared qubits accumulate over the run, so their total can exceed the counter's peak live qubits.

Each qubit measurement is a `measure` statement annotated with the bit the controller received.
The writer forwards every command, after the lowering, to a `SimulatedDevice` and takes the outcomes
from it (`--seed`, default 0), sampling a register's qubits jointly with one draw, as the simulator does.
Each annotated outcome has nonzero probability in the simulated state, up to the simulator's floating-point
rounding: an outcome of exact probability zero is returned only if its computed weight changes the running
sum of weights (the simulator's `measure`, [Running a program](device.md#running-a-program-exec)). A draw that equals a running sum takes the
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
given; the gate mode and the devices write the fault code and go on. `examples/device/fault.bn` with `--arg 5`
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

## Clearing by measurement

An option, off by default ([the decision](../records/2026-12-23-decisions.md#clearing-temporary-qubits-by-measuring-them)): `bennett run --clear-by-measurement`,
`GateCompiler::clearing_by_measurement` and `LowerControls::clearing_by_measurement`. A compiled circuit computes into
scratch, copies the result out and runs the computation backwards. With the option the Toffolis that return scratch to
zero are replaced by measurements of that scratch and gates that depend on the outcomes. The method is C. Jones's for one
Toffoli (Phys. Rev. A 87, 022328, 2013) and C. Gidney's for adders ("Halving the cost of quantum addition", Quantum 2, 74,
2018). Here a pass over the finished gate list applies it to every circuit (`crates/emit/src/clearing.rs`). Without the
option no circuit, count, file or seeded result changes.

**What is replaced.** A *run* on a scratch wire `w` is a stretch of the gate list in which gates write `w`, no gate reads it
(has it as a control), and after which `w` is 0 on every input. The gates of the run on other wires are free to do
anything. The first write becomes `clear w`: H on `w`, a measurement with outcome `m`, a reset to 0. Each write, in its
own place, becomes a correction that acts if `m` is 1: for `w ^= a b` the gate CZ on `a` and `b`, for `w ^= a` the gate Z on `a`,
and for `w ^= 1` a factor -1 of the whole state. Such factors are collected into at most one at the end of the run. They
need no gate, and the simulator applies them so that states can be compared exactly.

**Why the state is the same.** Write `CCX(a, b, w)` as `H(w) CCZ(a, b, w) H(w)`, likewise CNOT and X. Nothing else in the
run acts on `w`, so the inner H's cancel and the run is `H(w)`, then its other gates in order with CCZ, CZ and Z in place of
the writes, then `H(w)`. After the run the state is `|s>|0>`: `w` is 0 on every input, so it is a factor, whatever `s` is
and however the circuit's wires are entangled with the rest of the program. Before the last `H(w)` it is therefore
`|s>(|0> + |1>)/√2`. Measuring `w` there gives 0 or 1 with probability one half each and leaves `|s>` in both cases. All
gates of the run between the two H's are diagonal in `w`, so the measurement can be made before them: the outcomes and the
states are the same. Once `w` is known to be `m`, `CCZ(a, b, w)` is CZ on `a` and `b` if `m` is 1 and nothing otherwise, and so on
for CZ and Z. Hence the state after the run is `|s>|0>`, exactly today's, for both outcomes, and the outcome is a fair
coin that depends on nothing. Replacing one run changes no value of any wire after it, and a correction reads the wires
the replaced gate read. So the runs of other wires remain runs, and all are replaced one after another.

**How a run is found.** The pass assumes nothing about how the list was built. It numbers the functions of the initial
state that wires hold. Scratch starts at 0. A write gives its target the number of the triple (old number, the two controls'
numbers), except that the product written last, written again, gives back the number before it, and that a copy has the
number of what it copies. Equal numbers are therefore equal functions, and a wire with
the number of 0 holds 0 on every input. A run ends where a write gives a scratch wire that number and starts at the first write
after the wire was last read or last 0. The test is one-sided: a wire that is 0 for a reason the numbers do not show
keeps its gates. The interface (arguments, results, fault register, controls) is never cleared. A run without a Toffoli keeps its
gates too, since a measurement would save none.

It follows that a wire written many times and never read in between is cleared by one measurement, and that a wire updated in
place is cleared of its first writes and undone by gates before that. In a circuit that computes each scratch wire
once, the whole inverse costs no Toffoli.

**What a device must do.** `Device::clearing` has no default, so a back end that does not answer does not compile. `None` is no.
Yes is an implementation of `ClearByMeasurement`, with `clear` and `correct_phase`: the supplier promises that the
machine can measure one qubit in the middle of a circuit, inside a gate block, and apply a later Z or CZ of the same block or not,
depending on the outcome. If the option is on and the device says no, the run is refused by name before any command. The
compiler does not go back to the circuit without measurements. In a gate block the two are the commands
`BlockOp::Clear` and `BlockOp::CorrectPhase`; a correction names the wire whose last clearing it belongs to, and no gate uses that
wire in between.

- The **simulator** draws the outcomes from another stream of the seeded generator than the program's measurements. A clearing
  is not reported as a measurement, and the program's own measurements give the same results for the same seed with and
  without the option. In the gate mode a circuit still acts on definite inputs, now with a sign for each, and the run
  stops by name if a sign is left at the end. A clearing changes no state after the `apply`, so a reversible run undoes the
  `apply` as before.
- The **counter** reports the clearings (each an H, a measurement and a reset, counted nowhere else) and the conditional Z
  and CZ gates apart from the unconditional gates. The number of conditional gates is the most that can act. Each acts with
  probability one half, so half of them act on average. The H takes a layer like any gate, and the measurement and reset add none, like
  the program's measurements. A correction is in the layer after the latest of the H and its own operands and is
  counted as if it acted, so the depth is the worst case. Corrections of one clearing on different wires can share a layer.
- **OpenQASM** gets `h`, `bit cN = measure`, `reset`, and `if (cN) z` or `if (cN) cz` for each correction, so the file is right for
  either outcome and does not record one.
- The **lowering wrapper** clears the ladder of a gate with many controls the same way, which halves its Toffolis, and answers as
  the device behind it does.

**Tests.** `crates/emit/tests/clearing.rs` compares whole states, with phases and with a qubit of the rest of the program entangled
with the inputs, for 200 random circuits and outcomes that are all 0, all 1, a single 1 and random; the state vector there carries out each
H and projection as written and checks that each outcome has probability one half. Dropping any correction that matters
is seen. The bit runner that checks the emitter's circuits (`crates/emit/tests/support/bits.rs`) runs each of them a second
time with its scratch cleared by measurement and one sign for each input, with outcomes all 1 and random.

## Gate emitter

<a id="gate-emitter-details"></a>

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
inside an applied function. The [refusal table](../DEBTS.md#gate-emitter) gives the excluded
operations and the limits on calls. A jump reads all incoming values before assigning block
parameters. Entry stack overflow takes precedence over the budget test. Every successful instruction
or terminator costs one step. A reached `fault` writes its named code, `effect` gives
`effect_in_region` and `exit` gives `exit_in_region`. A reached quantum instruction, including a
nested `apply`, gives `quantum_in_region` before checking the register or address it names.
These attempts end the run for their enabled inputs before any side effect, with the same
budget check as other instructions.

Automatic mode first tries the in-place residue update described below, then control gates, then saved decisions. If one
of these applies, it also builds the [step machine](#a-state-for-each-program-point) and emits the circuit with fewer
Toffolis, then less scratch. (An in-place update against the step machine goes by the smaller product, as described
there.) The step machine is abandoned as soon as it is dearer. In the general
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

For a fixed factor `f` with `f(1 + 2^k) = 1 mod 2^w`, the low `w` bits of
`q = f x` solve `q = x − (q << k)` at that width. The low `k` bits forward from
`x`. Each subsequent bit reads the already produced shifted bit and the incoming
borrow. The borrow of one bit uses the majority of the complemented minuend bit,
the subtrahend bit and the incoming borrow. This nonlinear function needs one
Toffoli for independent inputs and the full adder reaches that count. The final
borrow is unused. When all input bits vary independently, the forward circuit uses
`w − k − 1` Toffolis and `w − k` scratch qubits. The emitter retains the lower
cost circuit if it improves one of Toffolis or scratch and stays within the other.

An exact quotient by a constant `2^j (1 + 2^k)` can use a fixed right shift and
this multiplication, with an arithmetic shift for a signed dividend. The exact
promise must come from the front end. For example, an exact signed i64 division by
24 uses a shift by 3 and the multiplication with `k = 1`. Its multiply uses 62
forward Toffolis and 124 including the whole apply's reversal.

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

For a signed quotient by a fixed divisor, the emitter divides the unsigned magnitudes and
restores the quotient's sign. With divisor magnitude `2^k d` and odd `d`, the quotient
gadget drops the low `k` magnitude bits before division and uses just the bit width of
`d` for the trial subtraction. A divisor magnitude of `2^k` needs no trial subtraction.
The maximum possible dividend magnitude bounds both the dividend bits read by the
gadget and the quotient width. Dividing by 1 forwards the dividend. Dividing by −1
uses two's complement negation at the declared width.

For signed remainder by a fixed power of two `2^k`, the low `k` bits come directly
from the dividend. Every higher bit is the conjunction of the dividend's sign and the
test that at least one of the low bits is set. This uses at most `2k − 1` Toffolis before
the whole apply's reversal when `k ≥ 1`, including the zero test's local reversal.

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
selector and call proofs, and modular exit replay use the same identities. Copied-call proofs
number the argument sources by first occurrence and translate the result's identities back to the caller's
bits. Gate operands retain their physical wire addresses.

Reversal ends the lifetime of temporary sources. Reusing a wire gives the new value a fresh identity.
The in-place multiplier exposes its changing residue as immutable bits after the last update.

**Private bytes.** The emitter borrows the caller's ordinary
bytes and held-byte addresses when it compiles an applied call. A sparse map holds the current
private value of each written byte, shared across copied calls. A load or store checks the full
span for bounds before checking whether any byte holds qubits. Access to a held byte faults
even if its qubits hold zero. Little-endian loads use the current private values for written
bytes and the caller's values for the rest. Stores zero the unused high bits in a partial byte.
A store to a definite address replaces the map's entry by the stored bits themselves, literals and complements
included, without a gate or a wire. A value already loaded still refers to its original bits: a wire that holds a
value keeps it until the inverse. The caller's memory stays intact.
A failed work-wire allocation prevents folding the affected gadget and fails circuit construction before
emission.
Calls and memory instructions use the same step budget.

A later qubit-dependent choice can use the ordinary control construction until it needs an access whose address
varies. In the step machine every program point has its own map ([below](#a-state-for-each-program-point)). The compiler
can prove an address definite on its dispatch guard by replaying the forward gates over at most eight distinct argument
qubits.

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

A load chooses among the valid candidates' bytes. Under the dispatch guard and after the
fault checks, the address is one of the valid candidates. A binary tree partitions those
candidates at the highest address bit that differs in each subtree. Bits shared by the
subtree are implied by membership. Candidates that supply the chosen default value need
no match wire, so the emitter visits only branches that lead to a used match.

At a fork with two used children, their matches are `p AND !b` and `p XOR (p AND !b)`
for parent match `p` and split bit `b`. With one used child the emitter computes
only that side's conjunction. The root match is true, so its split uses just the address
bit and its complement. With `B` two-child and `U` one-child forks below the root,
the decoder uses at most `B + U` forward Toffolis and `2B + U` scratch qubits.
An unpruned tree with `n ≥ 2` candidates uses at most `n − 2` forward Toffolis
and `2(n − 2)` scratch qubits. Zero or one candidate needs no decoder gates.
The enclosing apply reverses the gates to clear the decoder's scratch.

A store uses full candidate equalities. It gives each covered byte a choice between its
old value and the bytes stored there. If every candidate covers the byte, the old value
drops out. A choice emits its gates when something reads it.

The report includes the number of varying load and store dispatches, the sum of in-bounds
candidate span sizes, and the Toffolis and scratch of the address matches and fault conditions. The Toffolis include
the inverse.

**Private stack state.** Each copied frame has a stack pointer and a ceiling at the address just
below its slots. A call with a dynamic stack reserves its slots below the current caller pointer.
The caller keeps its own pointer while the callee runs. A return resumes the caller with that
pointer and shared private bytes. `alloca` subtracts the size and rounds down to an eight-byte
boundary. Underflow or crossing the floor gives `stack_overflow`. `stacksave` reads the pointer.
`stackrestore` accepts any address from the current pointer through the ceiling, inclusive, and
otherwise gives `bad_stack_restore`. A failed instruction keeps its first fault and does not write
a successor. These stack operations use the same tick as the rest of the applied function.

**Copied calls.** Each sequence of call sites has its own copy of the callee's slots and
program points. The copies are made in one of [two ways](#two-ways-to-copy-calls). The same site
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
still has those relationships and retains any candidates discovered on later visits. The planner refuses
recursion it finds reachable. A copied frame keeps the
caller's proved literal bits and equalities between argument bits across all visits to the call site.
Every call's return analysis and emitted copy use the same argument facts at the call site, including
calls whose results are discarded. The analysis keeps literals and argument-bit identities that agree
across the reachable normal returns of the possible targets. A target proved to stop with those arguments
contributes no normal continuation or return word. The analysis translates shared identities to the
caller's argument bits for operand evaluation. The call executes and charges its normal steps, including
any fault before a return. Proofs are cached by function and normalized argument facts. Active recursive
queries contribute an unknown return word.

When the first qubit-dependent jump is in a frame
entered by the definite prefix, the control construction can follow calls and returns under
the route guard. A return from a copied frame stops at the caller's continuation
until sibling routes have been lowered. If a copied program first branches on qubits
in the entry frame, or routes reach incompatible continuations, the emitter can use
the step machine. A copied fixed-charge loop can use the single-loop proof below.

The **step machine** carries one **dispatch bit** per possible program point, set for the
definite assignments that wait there for their next instruction or terminator. It evaluates the operation at one
point after another, and the dispatch bits guard the successor points. An assignment waits at one point only, so XOR
joins the dispatch bits of the edges into it. A returned or faulted assignment stops dispatching, and one that has no
step left gets the code `budget`. [Several orders](#which-point-is-emitted-next) of the points are tried.

#### A state for each program point

Until 2026-12-23 all points shared one word per slot and one version per byte, and each write selected between the old
and the new value under the dispatch bit. On the SQLite predicate over 16 rows those selects took 2,126,312 of
3,697,047 Toffolis, and most kept a value that nothing read again ([record](../records/2026-12-23-state.md)). Now each
point that some input may be at has its own **state**: the slots and the stack pointer of its frame and of the frames
that called it (`frames.rs`), the private bytes, and **facts**, bits with a value known there. States share what they
have in common. A step replaces entries of its own state. It needs no guard and no select, and a value that is only
moved (`br` arguments, a call's arguments, a return, casts, shifts by a constant, loads and stores at definite addresses)
needs no gate.

**Meeting.** Where several edges lead to one point, their states are **merged** (`merges.rs`). A slot or byte with the
same bits on all routes keeps them. Any other becomes a **deferred choice**: the values and the routes' dispatch bits
are recorded, and no gate is emitted. The first instruction that reads a bit of it emits the choice of that bit, once.
`select` and accesses at varying addresses give deferred choices too.

**The cost of a choice.** For routes with the disjoint guards $g_r$ and values $b_r$ the bit is $\bigoplus_r g_r b_r$.
Routes with the same source share one product: its guard is the XOR of theirs. A complement contributes only its guard,
and so does a literal one. If no route has a literal, one source is written without a product and the others change it,
since an input at the point takes exactly one route: $d$ different sources take $d-1$ Toffolis. With a literal they
take $d$. A product with the difference of two sources holds it on the wire of one of them, with a CNOT before the
Toffoli and one after. The XOR of a set of guards is computed once and kept, and the smaller of the set and its
complement is used.

**Facts.** After a branch on a bit, that bit is known on each side. After `icmp eq` against a literal in the
same block, so are the bits compared. The same holds after a case of a `switch`, for the address at an entered
`call_indirect`, and for the condition of a check that an input passed. A known bit is read as a literal. A merge
keeps the facts that all its routes share. In a choice, a route may use its own facts: if a source is known on some
route, the literal and the source can stand for each other there, whichever makes the choice cheaper. A bit
known on every route, with values that tell the routes apart, serves as the parity of guards it equals.

**Why it is right.** Take an input $x$ and its direct evaluation. Say that a value **holds** for $x$ if the gates emitted
for it, now or later, give what direct evaluation has for $x$. The claim is that between any two points emitted, if $x$
has neither returned nor faulted, exactly one waiting dispatch bit is 1 for $x$. It is that of the point direct
evaluation reaches in $s$ steps, where $s$ is how often a point where $x$ waited was emitted, and every value in that
point's state holds for $x$, as does every fact. The order of the points does not enter. Nothing is claimed about the states of other
points: their values are arbitrary for $x$.

1. *A step.* The gates of an operation are total: for operands that hold they give the right result, for any others they
   give some bits and return their work wires. Each result is a new value in the state of this point and of no other. So
   the claim passes to the next point, where the only change is the instruction's own. A branch or switch edge ANDs
   the dispatch bit with its condition, which holds for the inputs that are there, so exactly one edge keeps a 1. An
   input without a 1 here has none after it.
2. *A fault.* The failed condition holds, so $x$ leaves by the fault's guard or goes on, and not both. The outcome is
   written under that guard alone, whatever the state holds. Conditions are taken in the order in which direct
   evaluation tests them, each under what the earlier ones left. If every input at the point faults, the last condition
   is not computed and what is left takes its code.
3. *A meeting.* At most one route's guard is 1 for $x$. If one is, the choice gives that route's value, which
   holds. If none is, $x$ is not at this point.
4. *Reading late.* A deferred choice refers to guards and bits on wires. A wire that holds a value keeps it until the
   inverse starts: gates write only fresh wires, and the ones that hold a difference for a moment restore the wire
   before the next instruction's gates. So the choice gives the same bit whenever it is emitted. The choices it needs are
   emitted first, and a merge refers only to earlier ones.
5. *A value that is overwritten.* It leaves the state of the point, and steps read only their point's state. There is
   no rule that calls a value dead, so there is none to get wrong: a value that some route still needs is in that
   route's state, whatever other points did to theirs.
6. *Facts.* A fact is added on an edge only for inputs that take it, and a merge drops those that not all routes have.
   So replacing a bit by its known value changes it only for inputs that are elsewhere.
7. *Varying addresses.* An input whose access does not fault matches exactly one candidate address, so the choice between
   candidates is a meeting with the equalities as guards. The old value is the route of the inputs that match none of
   the candidates covering the byte. An input at another point can match any candidate, which changes only this state.
8. *The budget.* An input that returns or faults has its number of steps compared with the budget first. That is
   shown [below](#the-budget-without-a-clock).

A return reads its result from the state it returns from. The results are XORed into the output under the return's
guard, so arbitrary values of other inputs do not reach it. Then the inverse replays the gate list backwards.

A `switch` with one possible edge follows that edge directly. The call planner and
dispatcher skip case values that disagree with known selector bits or with the
polarity of bits that share a source. If the compatible cases cover every assignment to the selector's
distinct sources, they also skip the default. A switch with multiple possible edges uses
the step machine. Each remaining case compares the full selector with its case value
and combines the match with the dispatch bit at that point. Case values are distinct,
so XORing the matched dispatch bits out of the incoming dispatch bit gives the guard
for a default that remains possible. Without a default, the last case takes that guard and needs no
comparison. Each target reads its arguments from the same
state, including when several cases share a target. The whole switch costs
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
of 20. Both modes agree with direct evaluation on all 256 inputs. Each emits 6 one-qubit
gates, no two-qubit gate and 6 Toffolis. Peak use is 23 qubits, including 21 argument, result
and fault qubits. Run `front/test.sh --test emitted_indirect -- --nocapture` to reproduce the counts.

#### Which point is emitted next

Inputs that part take different numbers of steps and come to the same code at different times. The machine is emitted in
several orders (`order.rs`), and the circuit with fewer Toffolis, then less scratch, is kept.

- **On one clock** the inputs with the fewest steps go first, so all inputs take their $t$-th step in round $t$. Inputs
  meet only if they are at one point after the same number of steps. Otherwise the point is emitted once for each
  number.
- **Waiting at joins**, one point is emitted in a round: of those where an input waits, the first in the order of the
  code. That is a weak topological order of the blocks (Bourdoncle 1993): every edge leads forward or back to the head
  of a loop around it, and the blocks of a loop are consecutive. A callee's points come before what follows its call.
  So inputs that part at a branch wait for each other where the routes join, those that leave a loop early wait behind
  it, and inside a loop all are in the same pass.
- **Apart in loops**, inputs wait as before, but those with different constants in certain parameters of a loop's head do
  not meet inside that loop, and the least constants go first.

The last order is for interpreters. Take a loop that loads an instruction at a pointer and switches on it, with inputs
at two instructions. If they meet at the head, the pointer depends on qubits, and so does everything loaded through
it. Every pass then costs a choice of the instruction, of each operand and of each result. Kept apart, the inputs at
an instruction share its code with a constant pointer, and those that skipped part of the program meet the others where
the pointers agree. The parameters are those on which the selector of a switch in the loop depends within one pass. A
second circuit adds the addresses of its loads and stores, and a third the conditions of its branches.

A pointer can also be computed from qubits without a branch, as in `p + 2 * (a & 1)`. So when a pass ends and such a
parameter is not constant, its inputs are parted by its value: the replay or the cases below give the values, one comparison each marks
the inputs, and the last value needs none. In each part the parameter is the constant, and by the comparison every value
in the part's state still holds. This is done only if the parameter was constant in the pass before. A
parameter that depends on qubits when the loop is entered is data, and a part for each of its values would be a circuit for
each input, which is no way to compile a program. For the passes in the definite prefix `Passes` keeps which parameters were
constant.

Waiting is not always better. If each input has one long run of an inner loop, each in another pass of the outer loop,
then every pass is as long as its longest run, while on one clock the long runs overlap. The best order is a shortest
common supersequence of the inputs' paths, which is NP-hard to find for many inputs (Maier 1978).
[The record](../records/2026-12-23-schedule.md) compares the two with a lower bound.

With at most eight input qubits the gates are replayed on every input. A point, a branch, a switch edge or a call
target that no input takes is dropped, in every order and whether calls are planned or copied on reach. The only edge
left still tells its inputs what the condition was.

The replay also shows which bits have the same value for every input at a point. A step reads such a bit as a constant
(`Memory::read`), so an addition, a product or a test takes gates only for the bits that differ there. A
merge reads a route's bit as a constant if all inputs of that route agree on it. No other input can notice: the
gates of a step and the choice of a merge have a meaning only for the inputs at the point. This is the analysis of
**Widths** below without its trial emission: the tables are there already, one for each gate emitted.

With more input qubits there is no replay, and the machine follows **cases** instead (`cases.rs`). A program point has a
list of them, and every input there is in one. A bit has its value in each case, or is unknown there: that is its column.
Nothing is enumerated over the input qubits. The cases come from the program and its definite data:

- The machine starts with one case, in which the qubits are unknown. A step computes the columns of its
  wires by following its gates, as the replay does, so the instructions have no second meaning here.
- Where routes meet, the cases of all of them are listed, with the columns of the bits that the state there holds. Cases
  that agree in every column are one.
- A branch, a switch edge, a call target or a check drops the cases whose known values do not take it. A test of an
  unknown bit drops none, so both edges get all the cases.
- A merge that chooses by a word (a load by its address, a `select` by its condition) has in each case the value chosen
  there, if the word is known. If it is not, only what all choices agree on is known.

Points, constants, and the candidates of an address then follow as with the replay, from the cases in place of the inputs.
Each case also has the least and the most steps its inputs have taken, for the budget. The words of a case
belong together, and that is what ends a binary search: in each case the two ends are numbers, and the pass after the
last has no case left. No rule about halving is needed. An address computed from input qubits is unknown in
every case, and has only the bound its known bits give.

Choices that do not depend on each other multiply the cases, so what they write has a limit. The columns, two bits for each case,
may take as many bits as the module's instructions and the gates written so far. Past that, all cases at a point
become one, which keeps the values they agree on. So the cases write at most what the module and its circuit take, up to the one step
or meeting that passes the limit, and no number is chosen.

`ApplyMode::without_replay` compiles a small program in this way too, and `bennett-bench count --without-replay` prints its
counts. They show what a program gets when its input is wider.

A loop whose end the cases do not know is followed until the budget: on one clock that is at most one pass for each step, but waiting inputs can go
through nested loops once for each combination of passes. So neither order may write much more than the other needs.
The work, in bits written as [below](#two-ways-to-copy-calls), has a limit that starts at the size of the module's
instructions and doubles until one of the orders finishes; waiting is tried first at each size. If waiting finishes, the
clock is tried as well and stops as soon as it is dearer. If only the clock does, its circuit is kept: waiting wrote
more, and what is written is mostly gates. The three circuits that keep inputs apart are tried last,
under the limit reached by then, and stop as soon as they are dearer.

#### The budget without a clock

The steps left after the definite prefix are the budget $B$ of the machine, with the qubit-dependent jump, switch or
call target that starts it as the first of them. An input may return or fault in its step number $s+1$ only if $s<B$.
On one clock $s$ is the same number for all inputs at a point. Waiting inputs with different $s$ meet, but no wire ever
holds $s$ (`steps.rs`). A state carries the steps taken since the last meeting where the routes' numbers differed, that
meeting, and bounds on $s$. The bounds are the least and the most over the routes, and with a replay the least and
the most over the inputs that are there, which are counted.

1. If the least is $B$ or more, no input at the point has a step left. All get `budget` and nothing is emitted.
2. Before a return and before each fault, the inputs that take it are divided by the question whether $s\ge B$. Those
   for which it holds get `budget` instead. If the bounds decide it, it is a constant.
3. Otherwise some route changed the number. With $c$ steps since the meeting, $s\ge B$ holds if and only if
   the number at the meeting was at least $B-c$. This is asked of each route, and the answer is a choice between
   the routes' answers, made like any other choice of the meeting. Most are constants. Each question is answered
   once.

An input that is past the budget goes on until 1 or 2 stops it. That is late, but it changes nothing: until then only
fresh wires are written, no state of a point where others wait takes a value from it under their dispatch bits, and no
result or fault of it is recorded. When $s\ge B$ holds before a fault, direct evaluation has stopped the input
at or before this step, whatever the condition of the fault says. So where every input is shown to return
or fault in time, the budget costs no gate.

When control gates encounter a loop without a proved pass count, the compiler can try
**saved decisions**, bits recording whether each definite input is still running at each loop test.
The first qubit-dependent jump may be the loop test or a choice between entering the loop and
returning early. At the loop test, one route goes back to the test and the other returns from the
applied function. Both routes are straight sequences of integer operations, loads, stores,
unconditional jumps, and returns from already-entered copied calls. The integer operations are `add`, `sub`, `and`, `or`, `xor`,
`icmp`, `select`, `zext`, `sext`, `trunc`, `mul` with a literal operand, and shifts. The proof counts the steps on each route,
including conditional and unconditional jumps and each return. At each test, a return is considered only
if its whole exit route fits in the steps left. A saved decision prevents an earlier return
from contributing again. A still-running input with no remaining affordable return must
exhaust the budget, because the skipped instructions cannot fault. Compilation reports the
construction and its reason.

A saved loop loads and stores without guards. Each pass is emitted once for every input, and an input that has
returned gave its result from the memory of its own pass, so what later passes store no longer matters to it. An
exit route works on its own version of the memory, which the inputs still running never see. Every access must be
at an address that is constant when it is emitted (a loop counter is, since every running input is in the same
pass) and that cannot fault. The steps left after the last affordable return are traced for the same property,
since an input could otherwise leave memory there instead of reaching the budget. If any access fails this, the
gates emitted for the loop are dropped and the step machine takes it. A program that allocates stack bytes inside
the `apply` goes to the step machine directly. With memory and copied calls, control gates are tried first where
they are tried at all, so that no program that had them gets a dearer circuit.

**Widths.** With at most eight distinct input qubits (arguments, or the *in* fields of a block) the compiler evaluates a saved loop on every
input while it emits it. It keeps a truth table for each wire: the wire's value for each assignment of the inputs. Each
arithmetic operation and selection is first tried at its declared width, evaluating its gates and recording none. The
result's bits that are 0 for every input still running are then known, and the operation is emitted at the width that is
left, keeping the declared word width for later instructions. An input that has returned may find a wrong value there; nothing it
gave uses it. A loop test with one outcome for every running input needs no saved decision, and the loop ends when
no input is running.

There is no limit on steps. The work is counted in bits written, a gate at its record (`GateOp`, 48 bytes, and 8 for
each control). A table is written once for each gate tried and once for each gate emitted, and neither kind is more than the
gates of the loop at its declared widths, which the circuit without the analysis would hold twice, forward and inverse. So
the analysis writes no more than the emission it replaces if a table is no longer than a record: at most 384
assignments, which is eight qubits. With more input qubits the loop is emitted at its declared widths. The steps
traced after the last affordable return hold no gates of the circuit and are outside this count.
[The derivation](../records/2026-12-22-width-floor.md) and [what was measured](../records/2026-12-22-widths.md) are recorded.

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
| Step machine (1,145 ticks after 3 definite steps) | 13,698 | 34,573 | 13,194 | 6,999 | 7,009 |
| Saved decisions (128 decisions after 3 definite steps) | 6,256 | 28,232 | 11,326 | 5,938 | 7,275 |
| C Collatz, saved decisions (127 loop decisions at `B = 1,151`) | 11,008 | 28,705 | 11,256 | 5,903 | 7,680 |

Run `cargo test -p bennett-emit --test apply collatz_eight_bit_budget_sweep_and_counts -- --ignored --exact --nocapture`
to repeat the sweep and counts.

The C Collatz program uses an ordinary `unsigned` trajectory and returns zero for inputs
zero and one. The front emits a call to a helper that tests the initial value before its first
pass. Including the call and both returns, it takes five steps for inputs zero and one and
`7 + 9k` steps for `k` updates. The loop-carried value still fits in 14 bits. The front computes
the tripled value plus one before selecting the odd or even result, so that intermediate
needs at most 16 bits. The emitted circuit uses saved decisions and keeps one budget across
the wrapper and helper.

The C row is the function in the handle interface (`front/tests/handles/collatz.c`: `bq_apply` of a private block whose
in field is the 8-bit value and whose out field is the step count), with the same counts at both levels: the longest return takes 1,153 steps at `-O0` and 1,151 at `-O2`, and a budget one pass
beyond it gives the same gate list. The block costs nothing: its one load comes before the loop, and each exit
stores a count that is constant in its pass. Before 2026-12-22 it got the step machine, at 150,974 and 145,304
Toffolis and peaks of 62,193 and 60,879 qubits. The circuits agree with the device's direct evaluation of the
`apply`, amplitude by amplitude, and bit by bit on all 256 inputs with zero and patterned destinations, at 250
budgets at each level. Run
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
| Ordinary loop, 31 | Control gates | 392 | 432 | 192 | 117 | 457 |
| Ordinary loop, 31 | Step machine | 100 | 198 | 78 | 61 | 140 |
| Unequal routes, 3 | Control gates | 3 | 0 | 0 | 14 | 1 |
| Unequal routes, 3 | Step machine | 6 | 6 | 0 | 14 | 12 |
| 2-bit shift, 14 | Control gates | 44 | 14 | 20 | 26 | 58 |
| 2-bit shift, 14 | Step machine | 18 | 6 | 4 | 18 | 19 |
| 3-bit shift, 19 | Control gates | 104 | 30 | 46 | 41 | 102 |
| 3-bit shift, 19 | Step machine | 36 | 12 | 10 | 23 | 36 |
| 4-bit shift, 24 | Control gates | 164 | 52 | 79 | 59 | 133 |
| 4-bit shift, 24 | Step machine | 54 | 17 | 18 | 29 | 45 |
| 5-bit shift, 29 | Control gates | 248 | 80 | 121 | 82 | 197 |
| 5-bit shift, 29 | Step machine | 80 | 23 | 28 | 36 | 60 |
| 6-bit shift, 34 | Control gates | 336 | 114 | 169 | 108 | 241 |
| 6-bit shift, 34 | Step machine | 108 | 29 | 40 | 44 | 72 |
| 8-bit shift, 44 | Control gates | 532 | 200 | 284 | 169 | 338 |
| 8-bit shift, 44 | Step machine | 174 | 41 | 70 | 63 | 93 |
| Nested shifts, 53 | Control gates | 256 | 264 | 215 | 135 | 291 |
| Nested shifts, 53 | Step machine | 84 | 79 | 44 | 55 | 85 |
| Draining shifts, 85 | Control gates | 832 | 648 | 547 | 309 | 769 |
| Draining shifts, 85 | Step machine | 636 | 218 | 262 | 197 | 234 |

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
carry. The product uses `2(P + F + H)` Toffolis, or `4w² − 2w` for two words of width
`w ≥ 2` with a double-width result. The general remainder uses `6pm` for a dividend
with `p` possible significant bits and a divisor with `m`. A general unsigned quotient
uses `6pm − 2m` Toffolis. An eight-bit unsigned quotient at `B = 2` including its zero
test, output and fault XORs, and full reversal uses 2,331 two-qubit gates and 772 Toffolis
and peaks at 520 qubits. For independent `w`-bit signed operands, both trial widths
are `w`. The two input negations and one result negation add a total of
`6 max(2w − 3, 0)` Toffolis, including local reversal. The zero test for a divisor
of `m` distinct variable bits uses `2(m − 1)` for `m ≥ 1`. A known nonzero modulus
needs no zero-test gates, and a power-of-two modulus needs no reduction gates.

| Operand width `w` | Product, `4w² − 2w` | Remainder, `p = 2w, m = w` | Variable divisor zero test, `2(w − 1)` |
|---:|---:|---:|---:|
| 4 | 56 | 192 | 6 |
| 6 | 132 | 432 | 10 |
| 8 | 240 | 768 | 14 |
| 64 | 16,256 | 49,152 | 126 |

The carry of three bits is `a XOR (a XOR b) AND (a XOR c)`: one Toffoli on a new wire, with both differences
held on the wires of `b` and `c` meanwhile. The sum bit then takes the wire of the incoming carry, which nothing
else reads. So a sum or difference of two `w`-bit words uses `w − 1` Toffolis and `w` wires, and an ordered
comparison, which is a borrow chain, uses `w` and `w`. An equality uses `w − 1` Toffolis and at most `w` wires. These
are the least: `k` Toffolis compute polynomials of degree at most `k + 1` in the inputs (the degree bound of C. P. Schnorr, "The Multiplicative Complexity of Boolean Functions", AAECC-6, 1988), and the top bit of a sum has
degree `w`, a borrow out of `w` bits degree `w + 1`, and an equality of two words degree `w`.
Extended words repeat their top pair of bits: the carry and the sum stay the same from its
second place on, and a comparison skips all but its highest place.

A choice between two bits, `c ? y : n`, is `n XOR c AND (y XOR n)`: one Toffoli and one wire. The
difference `y XOR n` is held on the wire of `y` while the Toffoli reads it, and two CNOTs put it there and
take it away. One is the least: the choice is not an affine function of its three bits, and X and
CNOT alone compute only affine functions. An operand that is constant, or that is the condition or its complement, leaves an AND
or an OR, also one Toffoli.

For a variable shift of an independent `w`-bit word by a `w`-bit amount, a logical stage uses `w`
Toffolis. An arithmetic right stage uses `w − 1`.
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
`2((4w² − 2w) + 6(2w)w) = 32w² − 4w` Toffolis. At width two the modulus is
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
lowering. A circuit that is no worse in Toffolis and in scratch and better in one wins. The
interface stays the same, so a reduction in scratch also reduces the peak.
If one has fewer Toffolis and the other less scratch, the smaller product of Toffolis and peak
qubits (interface and scratch) wins. That product stands for the volume in space and time that
resource estimates compare, there in physical qubits and days ([Gidney and Ekerå, "How to factor
2048 bit RSA integers in 8 hours using 20 million noisy qubits"](https://arxiv.org/abs/1905.09749));
it contains no chosen factor. For the inlined Shor oracle for 15 it is 1,552 × 37 = 57,424 in place against
1,210 × 516 = 624,360 with control gates. When both counts tie, it requires fewer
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
compute, copy and reversal. The value proof uses the comparison described above.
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
interface on 2026-12-01. The handle form equals them: [Shor for 15 and 21 against the hand-built circuit](front.md#shor-baseline),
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

<a id="block-apply"></a>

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
The analysis keeps no other memory facts: a load after a jump, a store or a call is unknown to the planner. A
function pointer loaded there is resolved when the calls are copied on reach.
Words wider than 128 bits (out fields can be) are compared bit by bit, never as integers. Shor for 15's
`modexp` of `examples/shor.c`, written as a device program (the block `{base, modulus, exponent,
residue}`, the fixture's `powmod`), compiles at its measured budget of 100 steps to the register form's
circuit: 962 one-qubit gates, 3,236 CNOTs, 1,552 Toffolis, 16 scratch wires (37 qubits with its interface).
With one step less, an input ends at the budget, and the step machine's circuit has 63,184 Toffolis. With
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

The planner checks every instruction and terminator in every function copy it plans, including those in bypassed
blocks. Copying on reach checks a block when it is first reached. Planning follows each path until an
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
on, for programs that read their fault registers on purpose (`examples/device/fault.bn`). Programs from `front` are
always run with the stop in the tests. The stop is the simulator's ("The simulator's own stops and reports",
below); the program's meaning is the fault code in the register.

### Products that a wire already holds

A program computes the same thing in many places: every load decodes its address, and inputs that are apart compute the
same step twice. Each time the emitter takes a fresh wire and new Toffolis. The last step of the emission reads the finished gate
list and makes a CNOT of every Toffoli whose product another wire holds at that moment (`crates/emit/src/reuse.rs`): for
`t ^= a b` and a wire `h ≠ t` with `h = a b`, `t ^= h` does the same.

Which wires hold a product is read off the list by the numbering of values that the
[clearing by measurement](#clearing-by-measurement) uses (`crates/emit/src/values.rs`). It rests on structure, the same operation on operands with
the same numbers, and never on a table over the inputs, so it works for any number of input qubits. Equal numbers are equal
functions of the state at the start, for scratch that starts at 0. A wire that has been written again has another number, so a
product is copied only while it is there. No gate moves, no wire is added and every wire holds after every gate what it
held before, so the scratch, the peak and the proofs about the circuit stay. Toffolis can only go. The inverse half meets
the same values in reverse order and copies at least where the forward half did. It can find one more, for a product that a wire
got by another way later in the forward half. So twice the forward half is a bound on the cost, never too low. The depth can move either way, since a copy waits for the wire it
reads.

The step machine compares its schedules, and stops when it is dearer than a circuit that is there already, by the Toffolis that are
left after this step (`Holders::toffolis`, fed with the gates as they come). The products are not shared earlier, where the
wire of the copy could be saved too: most repeats read other wires with equal values, not the same wires.

### Where the gates come from

With the cargo feature `profile` the circuit keeps, for each gate, the program instruction being emitted and the line of
the compiler that asked for it (`apply/profile.rs`), and for each step of the step machine the program point, its guard
and the gates before it. `bennett-bench profile` prints them ([checks](../CHECKS.md)). A gate asked for by `merges.rs`
chooses between the values of inputs that met, and is counted at the instruction that reads the value. Without the
feature nothing is kept (`apply/unprofiled.rs`). The circuit is the same either way.

### Two ways to copy calls

A function can have far more call paths than its inputs take, and a proof can fail to rule them out. SQLite is the
case that matters: planning every path of one query does not end in any useful time, though a run enters few of
them. So an applied function that calls others is compiled in two ways, and the first to finish within the same
allowance decides what happens next.

- **The planner** makes one copy for each call path its proofs leave possible, before any gate. If it finishes, its
  circuit is the one emitted.
- **Copying on reach** builds the step machine from the applied function alone and copies a function when a
  dispatch bit first arrives at a call of it. It proves no constants. With at most eight argument qubits the replay
  drops the calls no input makes. With more it follows every edge the known bits allow. An instruction the emitter does not have, or a
  recursive call, is refused only when it is reached.

**The allowance** counts bits written: each gate at the size of its record, each word of a slot or of a proof at the
size of its bits' records, each entry of a replay table. It starts at the size of the module's instructions. Loading
the module has already written that much, so a smaller first attempt could not make the whole compilation
noticeably cheaper. It doubles when both ways have overrun it. If the cheaper way needs $W$ bits, attempts grow by a
factor $f$ and both ways run at each size, the last allowance is below $fW$ and the total is below
$2f^2W/(f-1)$. This is least at $f=2$, where it is $8W$. (If the first allowance is enough, the total is at most
twice that allowance.) So no program is refused for its size, and no number is chosen. (Each of the step machine's five attempts may use the whole
allowance, or the first would leave none for a cheaper one. That adds at most a factor of five for copying on reach.)

**The plan of the entered calls.** Copying on reach often finishes first on a small apply, with a circuit that lacks
what constants give: saved decisions, control gates, folded words. It also shows which calls some input enters. The
planner then plans those alone. A call no input enters keeps its place: it counts as a target of its site and
contributes no return to the proofs. Where a construction would pass such a call (control gates lower both sides of a
branch), its copy is added and the plan made again. These further plans share one more allowance. When it is used up,
the call refuses the construction instead.

The cheaper of the two circuits is emitted: fewer Toffolis, then less scratch. The plan is abandoned as soon as it is
dearer. Where the planner alone would have compiled the apply, one could prefer the plan on a mixed result, since it
is nearer to the planner's circuit. The emitter cannot tell when that is so without a chosen limit, and uses the one
order everywhere.

This is not always the circuit of the full plan. A call no input enters is taken never to return, which gives the
other calls sharper facts, and an operand proved equal to an argument is read from the argument's wires even where
its slot still holds a literal. That can cost gates ([the measurement](../records/2026-12-22-sqlite-in-gates.md),
[the debt](../DEBTS.md#gate-emitter)). On Grover over 16 SQLite rows the second plan takes about 14 s for each apply
and only confirms that copying on reach is cheaper.

**Refusals.** If the planner refuses, copying on reach runs without an allowance, and only if it refuses too is the
planner's error returned. If copying on reach refuses with at most eight argument qubits, some input reaches what was
refused, and that is final. With more, the planner runs without an allowance
([a debt](../DEBTS.md#gate-emitter)). An applied function that calls nothing is planned without one.
