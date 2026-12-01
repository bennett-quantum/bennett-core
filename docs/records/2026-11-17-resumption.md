# 2026-11-17 · Resumption

## Resumed on 2026-11-17

Work was stopped on the morning of 2026-11-17 because the maintainer wanted to understand the computational
model before deciding anything, and was concerned that it might be unphysical. A rigorous account of the model,
with proofs, was written that day. What it showed:

- Ordinary code that issues qubit allocation, gates with controls, measurement and partial trace is the
  standard quantum circuit model with classical control: the first `N` steps of a run, for any `N`, are a finite
  quantum circuit with its measurements deferred to the end.
- `apply @f(args) -> out, fault budget B`, defined for each definite value of the argument registers as running
  `@f` (ordinary code, no quantum instruction) for exactly `B` steps on a private copy of memory and XORing its
  result or fault code into a target it does not read, can be carried out by a device: each ordinary step is
  made reversible by keeping the whole previous state in a fresh record, the result is copied out by XOR, the
  inverse steps run, and the working memory and records return exactly. One `apply` costs `B + 1` steps forward
  (the last marks a run still running as out of budget), the copy and their inverses ([`apply`](../design/device.md#apply), with the hypotheses and the cost as an upper bound).
- `mark`/`rewind` is proved only in a narrow static form (each mark paired with its rewind in the program text,
  nothing allocated, released, measured or printed between). The form the executor runs, where run-time paths
  choose what a rewind undoes, is proved only under conditions and open in general, and several of the
  executor's rules for it decide by inspecting amplitudes, by comparing parts of a superposition with each other
  or by one counter for the whole run, which no device can do.
- A release that faults when its register is not zero is not something a device can decide reliably: a nonzero
  part may have arbitrarily small amplitude.

No lowering of a device program to a circuit exists in the tree yet: the executor is a simulator of the
model's rules, not a compiler to gates.

The maintainer's decisions of 2026-11-17:

- **`qfree` is partial trace**: the register is dropped unexamined; a released register that is not zero is not
  a fault of the program. ("qfree can only mean partial trace. I don't see how measuring is stable here: what if
  nonzero has tiny prob?")
- **`mark` and `rewind` are removed** from the language, the validator and the executor. The last commit that
  contains them is `f81a70a`; they can be recovered from it. The proved static form can come back later with its
  test attached.
- **Gates on memory bytes keep their plain form**: a gate or a measurement may name its qubit by an ordinary
  address. ("ok keep plain form")
- **Ordinary code that reads or writes a byte holding qubits is a named fault.** ("yes, it should be a fault to
  read qubits")

`apply`, `qalloc` and `qfree` stay ("Decision the maintainer took on 2026-11-16, in the evening"); `apply` is
the only bridge from qubits to ordinary code.

The maintainer's further points, about 13:00, 13:15, 13:40 and 15:35 UTC:

- **Memory written under `apply` (about 13:40 UTC).** The rule put to the maintainer: "memory writes made by code
  run under `apply` do not survive it; only the returned value does." The answer: "ok I accept rule 1 in the
  following sense: sqlite. I want to be able to apply sqlite. I understood that to be entirely possible by
  ensuring all memory allocs are *also* simulated and applied". The runtime already has the property: musl's
  allocator, the file model, the clock and the entropy image are ordinary device code over device memory, so under
  `apply` they run on its private memory and are undone with it.
- **Code under a qubit that writes what later code reads (about 15:35 UTC),** on a design note the advisor put
  to the maintainer: "i agree with the fable note. I like the philosophy of Soeren Wilkening: 'everything is
  quantum: if it is in a classical config, and only classical stuff happens, we can approx it as classical. as
  soon as quantum touches it it becomes quantum' measurement is the antithesis of that philosophy". Decided, in
  plain words:
  - A store written in a quantum function's own code, whose value or whether it runs depends on a qubit, makes
    the bytes it writes hold qubits and keeps the value in superposition there: the value is applied into a
    fresh register and exchanged with the target bytes by gates, and the register is cleared when its old
    content can be recomputed (it was known, is a function of registers that have not changed, or the update is
    invertible). The compiler inserts no measurement anywhere.
  - An overwrite whose old value cannot be erased is accepted: the old value is kept in spare qubits that are
    released by `qfree` (the partial trace), with a warning and the count of qubits kept.
  - Measuring bytes at an address makes them ordinary memory again, holding the result.
  - A loop with an ordinary, definite trip count may keep one small `apply` per pass (the front audit's finding
    of one `apply` per pass is harmless as witnessed). Code without gates whose control flow depends on a qubit
    is one `apply` with one budget, whether or not it assigns to qubit variables. The front never creates a
    loop, counter or bound that is not in the C.
  - A loop containing gates keeps a trip count that is an ordinary value written in the C; its ordinary part is
    one applied function returning a table of control bits for the gates, cleared afterwards by the same
    `apply`. No unrolling.

- **Goals, not started:** "a lean proof of the executor is a medium term goal"; and, on the requirement that each
  instruction's step is a total function of the machine state, "this is a followup lemma. partial functions are
  probably fine in the standard way." Meanwhile the executor's definition of `apply` and of each ordinary step
  is kept small and plain enough to be stated formally later.
- **Derived forms:** "If the front emits more, that is also probably fine, as long as the map to 1-9 + apply is
  obvious, or straightforward." A form beyond ordinary code, `qalloc`, gates, `measure`, `qfree` and `apply` is
  acceptable when it is defined by a straightforward expansion into them, and the documents define it by that
  expansion.
- **Arbitrary angles** are part of the gate set ("there really is no harm in arbitrary angles"); a device with
  a finite gate set approximates them.
- **Step bounds:** a fixed step bound outside `apply` is not a limitation to state ("same holds for normal
  computation"). Inside `apply` there is exactly one bound, `budget B`, on all the steps of the applied
  function, its loops, nested loops and calls included; never a bound per loop ("I 100% definitely require the
  capability to run unbounded classical loops depending on input under apply."). The bound may be a value
  computed at run time.

The order of the work:

1. Done: the executor computes `apply` by evaluation for each definite value of the arguments only; the mode
   switch, the comparison mode and the computation through marks are gone.
2. Done: `mark`/`rewind` left the reader, writer, validator, executor, CLI, examples, fixtures and tests, with
   what existed only for them: a call passing a qubit register to ordinary code outside `apply`; the call form
   returning a fault code; deadlines and clocks on marks; leftovers; the scheduling and joining of machine states
   in superposition; also the memory overlay, which existed only so that such machine states could share one
   base. Stepping an ordinary run backwards stays where it is exact (ordinary steps, gates, `apply`) and refuses at
   a measurement.
3. Done: `qfree` is the partial trace ([Releasing a register](../design/device.md#releasing-a-register)): no release faults; the
   simulator keeps a register released while not zero as an unnamed column, so the stored state stays the exact
   purification, and reports the count and weight of such releases, which no program can read. The fault
   `dirty_free` (code 11) is removed and its code stays unused. The front's tests read the report instead of the
   fault (their `run` fails a test on a nonzero release). Ordinary code that reads or writes a byte holding
   qubits (a `load`, a `store`, a jump record) faults `qubit_memory_access` (code 17), in every configuration,
   whatever the qubits hold, inside an applied function too (per argument value); the simulator's stop
   `SuperposedMemoryRead` and the reading of qubits in memory by applied functions are gone ([Qubits in memory](../design/device.md#qubits-in-memory)). A program applies a function to qubits in memory by copying them into a register with
   controlled X gates first. The simulator's own stops and reports (amplitudes of rounding size dropped, the
   configuration limit, the stop at an `apply` faulting for some argument values, amplitudes in snapshots, the
   report of nonzero releases) are listed in one place in [the device note](../design/device.md#the-simulators-own-stops-and-reports) with why none gives a program a value:
   no instruction reads them, a stop ends the run, and inside an applied function every quantum step faults
   before a stop could arise (a test checks the last with the configuration limit set where it would bite).
4. Done: the documents say what the code does now; [The model note](../design/model.md) states the model, `apply`'s meaning, why a
   device can carry it out and what it costs, and defines the derived forms (`call_indirect`, `stacksave`,
   `stackrestore`, `retaddr`, `setjmp`, `longjmp`, `exit`) and qubits in memory by their expansion. An
   independent reader (Muse) compared DESIGN's model sections with the written account of the model and flagged
   21 sentences as unsupported or imprecise; each was checked against that account, and DESIGN now says only
   what it and the code support (`5a4c4a2`): the construction keeps the whole previous state per step, not only
   what a step overwrote; `B` steps and one final step that marks a run still running as out of budget; the
   hypotheses in full; the cost as an upper bound; mixtures after a partial trace; the simulator's `f64`
   tolerance as it is.
5. Independent checks: an audit of the front against the model (done: three wrong translations fixed, "Known
   weak spots"; two findings on loops go to step 6), a testing pass over steps 1 and 2 (done, `214fa8f`: 13
   tests, no defect), a testing pass over step 3 (done, `33ebafa`: 16 tests, no defect; both in "Independent
   checks of apply, removal, front fixes and qfree"), and a small reference that runs `apply` literally by the
   device's construction (done, `08d7016`: 10 tests, agrees with the executor, same section).
6. Done (`2464f38`, `4b64089`, `767f853`; "Applied calls (2026-11-17)" below): the route that replaces the
   front's cancelled fallback: a call whose arguments depend on a qubit, to an ordinary function (no quantum
   operation, directly or through anything it calls), is applied whole with one `budget`, whatever memory it writes, allocates or frees and whatever loops
   and calls it contains; its writes are undone when it ends and only its result survives (a console write or
   `exit` inside is the named fault). Acceptance target: `apply` of a function running a SQLite query whose key
   depends on a small qubit register, on a database set up by ordinary code before the `apply`, each argument
   value compared with native SQLite: passed. Writes that must survive: "Next steps, in order", 4 (decided at
   about 15:35 UTC).

Debts opened by step 2 (removing `mark`, `rewind`, machine states in superposition and the call form):

- **A second implementation of the device language.** The independent reference interpreter modelled the
  removed machinery and went with it; the C rungs 1 and 2 (`experiments/northstar-ladder/`), the musl entry-frame
  edges and several executor tests lost it as a second executor and keep their native or hand-worked
  expectations. Route: an independent reference of the current language, grown from the reference that runs
  `apply` by its construction (step 5, `08d7016`; today a small ordinary subset: integer operations, byte loads
  and stores, fixed call frames, jumps and returns), instruction by instruction with small independent cases.
- **The fallback oracle's self-tests on a fallback-shaped `store`** (`front/tests/tests/fallback_oracle.rs`, module
  `seeded`) built the program with a call reading a register, which ordinary code may no longer do; they were
  removed, and come back with rules B, C and A ("Next steps, in order", 4), on a program the model expresses;
  applied calls (step 6) satisfy none of the fallback oracle's waiting acceptance tests.
  The self-tests on coherent programs and on applied regions stay.

Not to be landed: `wip/fallback-step3`, `wip/sol-mutants-machine` and `wip/sol-mutants-machine-partial`. They
build on what is being removed and are left where they are.

Not started: idiomatic modular quantum C with Shor's period finding as acceptance, Grover over a SQL query from
plain C, the floating-point environment.
