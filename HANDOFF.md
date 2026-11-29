# HANDOFF

Updated on 2026-11-29 through `444ce29a`. The previous file (2026-11-28, through `6e608d2`) is kept whole in
`docs/RECORDS.md`, part two, "The HANDOFF of 2026-11-28": its older decisions, the refusals and debts of the frozen
layer and the landing and review lists are there. Measurements and earlier decisions are in `docs/RECORDS.md`.

## Milestone 1 is reached (2026-11-29)

The maintainer's first milestone: the thesis program, Grover over a C predicate and Shor for 15 run on the device
through the handle interface, with equal results at `-O0` and `-O2` and the Toffoli and qubit counts the emitter
reaches. Then Grover over SQLite. Both hold on `main` since `c68a2bae`. The programs are in `examples/handles`, the
tests in `front/tests/tests/handles_device.rs` and `handles_sqlite.rs`, the tables in `docs/DESIGN.md`, "Translating
the handle interface".

Counted with every `apply` compiled to gates by the emitter and the run carried to its end alongside a simulation
(seeds 1 to 3). `-O0` and `-O2` agree on every row, seed by seed, in counts and console output:

| Program | Each `apply` | Whole run | Result |
|---|---|---|---|
| Thesis program, 8 shots | 0 Toffolis, 1 scratch qubit | 40 one-qubit, 24 two-qubit, 0 Toffolis; peak 8 qubits | every shot `q != r` |
| Grover over a C predicate, 12 iterations | 156 Toffolis, 175 scratch qubits | 682 one-qubit, 4,680 two-qubit, 2,016 Toffolis; peak 189 | measures 235, marked |
| Shor for 15, 1 to 3 attempts | in place, 1,552 Toffolis, 16 scratch qubits | per attempt 978 one-qubit, 3,276 two-qubit, 1,552 Toffolis; peak 33 | 15 = 3 × 5 |

Shor's 1,552 Toffolis equal the hand-built circuit's. The register form counted the same at `-O0` (peaks 37 and 47
with its harness); at `-O2` it reached 1,552 only once the value proof landed (`408c5f25`, `c68a2bae`). The results on
the device equal the native stand-in's distributions within 10^-6 at both levels (`f179146c`).

**Grover over SQLite on the device** (`47db2c55`). The example and the pinned SQLite 3.54.1 amalgamation, two units
through `bennett-cc`, musl through the driver, SQLite's default Unix VFS and musl's allocator, at `-O0` and clang's
default `-O2`. One budget per `apply` for bind, step, read and reset with every call they make: `B` = 5,718 steps at
`-O0` and 6,432 at `-O2`; `B` passes with no fault, `B - 1` faults. At all six `apply`s of 16 inputs, ordinary memory
is restored byte for byte and the fault register holds 0 with certainty; the final distribution equals the
stand-in's within 10^-6 (ID 15 at 0.961319). Heavy tier, 2,101 s and 2.3 GB:
`SQLITE_DIR=<amalgamation directory> front/test.sh --test handles_sqlite -- --ignored`. A witness of the same shape
without SQLite runs in every test pass. This is the simulator's direct evaluation; SQLite in gates is a next step.

## State

Bennett restarted in one workspace, grown from the thesis program outward: rotate a bit, let ordinary code depend on
it, measure. The earlier `bennett-*` repositories are a read-only archive. Vision: `docs/NorthStar.md`; working
design: `docs/DESIGN.md`; the C interface: `docs/HANDLES.md`.

**The front end is on handles (accepted 2026-11-25).** Qubits live in the device and C holds only `i64` handles to
them. Every quantum operation is a call of an external function (`front/include/bq.h`): allocate, release (the
partial trace), measure, gate, rotation, width query, and `apply`, which names a plain C function and the qubits it
is applied to. The front translates each call into one device instruction from its run-time operands and never
asks whether a value depends on a qubit. `bennett-cc` checks every C unit's primitive declarations and calls against
a baseline of its own before any optimiser pass, and marks every function it compiles; `bennett-front` refuses by
name a handle program with an unmarked function (`7db177fd`, `24508405`). The C library and the front's runtimes go
through `bennett-cc`.

**The old layer is frozen (2026-11-20).** The marker interface (`front/include/bennett.h`, `docs/MARKERS.md`) and
everything the front decides by asking whether a value, store or statement depends on a qubit stay untouched beside
the new path: no rule, refusal or fix there, and the known wrong results below keep their ignored witnesses. Why:
that property is undecidable by value and not preserved by a C compiler by text, so each review found new cases
(`docs/HANDLES.md`, section 1). The milestone's condition for deleting it is met; it goes in one commit after the
replacements in "Next steps", on the advisor's order.

Pipeline: C through `bennett-cc` (clang 18), then `bennett-front` (C++ over LLVM 18), which writes a device program
(`crates/ir`), which the executor (`crates/exec`) runs: a simulator of the model below, with forward and reverse
running. The counter and the OpenQASM 3 writer use the gate emitter (`crates/emit`), which compiles both forms of
`apply`, one step budget for the whole applied run. What works, briefly:

- Device: registers of 1 to 2^32 − 1 qubits by never-reused handles, run-time positions, gate kinds, rotation axes
  and angles (`rx`, `ry`, `rz`, `p`), Pauli `y`, control lists from memory, slice measurement, `qwidth`, `apply` to a
  block (`0f168c2e`), a per-`apply` step report that also says what the simulator dropped (`df1beb4e`), interface
  primitives through pointers faulting at the call step (`acc3ae9a`).
- Emitter: integer code up to 128 bits including division, OR, qubit-held shifts, switches, copied calls, private
  memory and addresses held in qubits; in-place modular multiplication proved from the values a loop carries.
- C: ordinary C including variadic calls, 128-bit integers, vectors and their reductions, `setjmp`/`longjmp`;
  floating point over SoftFloat 3e with SSE and x87 environments; musl 1.2.5 at the system-call boundary with
  structures and path strings copied in whole and arguments taken as their declared types.
- Corpora against native: GCC torture 1,574 agree (1 refused by name), c-testsuite 219 (1 over the step budget),
  GCC `ieee/` 67; SQLite and Lua run unmodified; North Star rungs 1 to 3 pass.
- An independent device-language reference covers every handle form (`ccafe8cf`); ten automatic checks
  (`docs/CHECKS.md`).

### Known wrong results on `main` (all in the frozen layer)

Witnesses are ignored tests in `front/tests/tests/coherence_regressions.rs` unless named; `docs/HANDLES.md`, claim 11,
says why the handle interface has no counterpart of each. Full text: the 2026-11-28 file in `docs/RECORDS.md`.

- Merged ordinary and qubit-dependent stores at `-O2` (`a_constant_store_selected_by_a_condition_keeps_the_byte_ordinary`).
- A folded ordinary guard makes the device enter a gate loop C skips (`a_folded_guard_keeps_*`, two witnesses).
- A8, A9, A10, C1: copies, writes behind conditions and exchanges that read a shadow or held bytes and fault.
- One value computed in two generated functions differs between its consumers; a delayed applied call reads a
  caller's local after a later write (two witnesses); `x ^= f(q)` under `--taint-all` leaves 7 in a cleared word.
- After `-O2`, a write through `restrict` or a `memcpy` from a qubit variable makes a skipped guarded read fault.
- R12–R15, S1 (`front/tests/tests/sealed_operations.rs`): equal choices folded before classification; a program
  function named like the front's own.

## How to check it

From the repository root, in the foreground (`CARGO_BUILD_JOBS=3` on the shared laptop):

- On `444ce29a` with this file: `cargo test` 915 passed, 0 failed, 17 ignored; `front/test.sh` 600 passed, 0
  failed, 62 ignored; `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` pass. Ignored tests name
  their reasons (heavy runs, defect witnesses, musl-linked checks after `rt/musl/build.py`). `front/test.sh` needs
  LLVM 18, clang 18 and CMake.
- `scripts/check.sh` runs all four plus the tree guards (`docs/CHECKS.md`).
- Heavy tier: Grover over SQLite above; `python3 rt/musl/build.py`, then `python3 rt/musl/test.py`; the corpora in
  `experiments/c-corpus/README.md`; the 15-minute randomised run of the frozen layer,
  `BENNETT_RANDOM_SEED=0x87196caa251d0f43 cargo test -p bennett-front-tests --test qubit_differential long_randomized_differential -- --ignored --exact --nocapture`.
- Since 2026-11-28 18:50 UTC a landed unit's commits land together and the four checks run on its last commit:
  every tip on `main` passed them, the commits below a tip were not each checked.

## The model in ten lines

`docs/DESIGN.md`, "The model", has the definitions and the argument; in short:
1. A device program is ordinary code that issues the operations of the standard quantum circuit model, plus one construction, `apply`.
2. A qubit is a two-level system; a register is a numbered group of qubits read as an integer; a basis configuration is one definite value of every register; a state assigns each configuration an amplitude.
3. Ordinary code is integer arithmetic, memory, jumps, calls, console output and stop; every step is a total function of the machine state, with named faults (codes 1 to 31) where C would be undefined.
4. `qalloc` gives a fresh register of qubits, all 0; a gate is a unitary on the amplitudes, with control qubits; rotation angles are any finite `f64`, which a device with a finite gate set approximates.
5. `measure` turns qubits into an ordinary value; a gate or a measurement may name its qubit by an ordinary memory address (a derived form, defined by its expansion).
6. `qfree` of a live register outside `apply` is the partial trace: the register is dropped unexamined, whatever it holds, and the other qubits keep the state they have without it. An invalid handle gives `dangling_register` (9), and any `qfree` inside `apply` gives `quantum_in_region` (8).
7. Ordinary code never sees a qubit: a `load` or `store` of a byte that holds qubits is the named fault `qubit_memory_access` (code 17).
8. `apply @f(args) -> out, fault budget B` is the one bridge from qubits to ordinary code: for each definite value of the argument registers, run `@f` (ordinary code) for exactly `B` steps on a private copy of memory, XOR its result into `out` (or its fault code into `fault`), and discard the private memory. The handle form names a C function, a block of memory and the fields of its inputs and outputs (`docs/DESIGN.md`, "`apply` to a block").
9. `B` is one bound for the whole applied function, its loops and calls included; a device can carry it out by keeping each previous state, copying the result out and running the steps backwards (about `B + 1` steps forward plus the copy and the inverse steps).
10. Forms beyond these (`call_indirect`, `setjmp`, `longjmp`, `exit`, qubits in memory) are defined by a straightforward expansion into them; the compiler inserts no measurement the program did not write.

## Decisions in force

The newest first. Decisions before 2026-11-25 stand as the 2026-11-28 file lists them (`docs/RECORDS.md`); those
about code under a qubit (D1–D4 of 2026-11-19, several of 2026-11-17 and 2026-11-18) become history with the old
layer's removal.

**Taken by the advisor during the run of 27 to 29 November: advisor's decisions, cheap to reverse, listed for the
maintainer to confirm or reverse.**

- **2026-11-29, the old layer's removal:** replacements first, then one commit on the advisor's order; every device
  form stays; the coherent class is restated in handle form, not shrunk. Reason: nothing tested may be lost by silence.
- **2026-11-28, cost rule:** no row worse in Toffolis, scratch or peak qubits; more CNOTs or depth on a row that
  improves those is reported, not refused. Reason: those are the costs the emitter orders by and the benchmark names.
- **2026-11-28, dropped amplitudes:** stated and counted in the step report, not a change of the model. Reason: a
  binary64 simulator cannot tell an amplitude of 2^-54 from the residue of a cancellation.
- **2026-11-28, held bytes and the block's placement:** a proof premise (every byte of every candidate block is
  ordinary), no new placement rule. Reason: held bytes exist only in the frozen layer.
- **2026-11-28, the milestone's wording is not narrowed:** counts at both levels, the `-O2` count by a designed step
  that treats the block as an object the emitter knows. Reason: a count that moves with the level is not the program's.
- **2026-11-28, landing by tip** ("How to check it"). Reason: at about 40 minutes a commit the queue limited the run.
- **2026-11-28, a mark on every function,** the runtimes included and none exempted. Reason: a module-wide mark
  survived linking with an unchecked unit (seven routes found).
- **2026-11-28, no cost claim for the controlled `p`** until a phase-correct construction is stated. Reason: the
  finite-set synthesis theorem the claims use assumes determinant one.
- **2026-11-28, D17 built outside the emitter line's usual roles,** for that step only, every step reviewed and every
  fix re-checked. Reason: the milestone's last piece would otherwise have waited a day.
- **2026-11-28, the declaration baseline is the driver's alone;** only `bq-prefix.h` is forced, `bq.h` is an ordinary
  header. Reason: what clang reads before the forced files reached unit and baseline alike; no list may carry soundness.
- **2026-11-28, no emitter over-refusal step before one account of reachability and work;** the shared account was
  stopped after three rounds (`refs/archive/2026-11-28/wip/o19-reachbuild`). Reason: each fix moved work elsewhere.
- **2026-11-28, modular exits landed with their compile-work debt.** Reason: no wrong result and no count increase.
- **2026-11-28, sleeps copy the whole request before checking it,** in place of a fourth fix round. Reason: three
  rounds found faults of one kind.
- **2026-11-27, a program's claims on its own functions are trusted as clang trusts them.** Reason: a rule over them
  would make the front ask what a function does, the question the handle design never asks.

Each in full, with its details: `docs/RECORDS.md`, part two, "Decisions the advisor took, 27 to 29 November".

**Taken within the run, cheap to reverse, not reversed:** the baseline is compiled beside every unit (no cache);
`returns_twice` stays on calls through pointers; the optimisation after the check is clang run again on the checked IR
with the user's options; the shape of the block `apply` instruction and its placement (`docs/DESIGN.md`, "`apply` to
a block"); the C library steps landed with one tooling defect open, fixed since (`link.py` never writes an input).

**The maintainer's.**

- **2026-11-27, the eighteen choices of the handle interface**, none open: names and codes, handles and layouts,
  device operations, named stops and fault reporting, block placement and budgets, musl allocation, the
  floating-point environment, wires and OpenQASM comments, one value identity in the emitter's proofs, the native
  comparison class, the second paper after re-checking. Full text: `docs/HANDLES.md`, section 13, and the 2026-11-28
  file in `docs/RECORDS.md`.
- **2026-11-25, the core of the C front end.** Qubits are handles, every quantum operation is an external call, and
  `apply` names a plain C function. `if (q) { ... }` and `y = q + 3` leave the language. Shorter notation only as a
  library in ordinary C or a form expanded at source level by a rule that looks at that form alone. A store that
  depends on a qubit still makes the bytes qubits, now in an applied function's private memory.
- **2026-11-25, the old layer.** Frozen; deleted from `main` in one commit once the milestone programs and Grover over
  SQLite pass in the new form; this file then names the last commit that contains it. The device forms that served it
  stay in the device language.
- **2026-11-25, the interface first; the proofs' open choices; the emitter's five provisional choices ratified**,
  each limit derived from the program's own work count when a measured program reaches it.
- **2026-11-18, the Shor benchmark.** Toffoli count and peak qubits within a factor of two of a textbook-class
  hand-built circuit on the same registers; windowed circuits the stretch target.
- **2026-11-16 and 2026-11-17.** `apply`, `qalloc` and `qfree` are not retired; `qfree` is the partial trace; one
  budget per `apply`, never per loop; the coherent class may never shrink; the compiler inserts no measurement.

## Questions for the maintainer

1. **The advisor's decisions above:** confirm or reverse each.
2. **Rebuild the emitter's proofs to start on demand?** Proofs would start from a consumer that is reached (call
   planning, successor choice, loops, byte merges), with one scheduler, one copy ledger reserved before a child
   request and an allowance per consumer. It would close the quadratic literal-indirect summaries, calls behind false
   conditions, the discarded call's allowance refusal and guarded-write folding across disjoint bytes; not the copy
   limit, the saved-decision limit, general in-place updates or full ordinary-candidate emission. Size: about 1,500 to
   2,500 changed lines in 18 files, migrated with `main` as a comparator. A prototype of the call-planning part:
   122 replay tests pass, 1,132 of 1,133 rows of proof-work counters improve and none gets worse; literal-indirect lookups at 64,
   256 and 1,024 sites fall from 2,144, 33,152 and 525,824 to 64, 256 and 1,024; median compile time 958 → 904 ms
   on a loaded host. The prototype of the control and loop part did not finish. The advisor's view: not before
   milestone 1, which is now reached. It matters for SQLite in gates, whose interpreter copy exceeds the copy limit
   this rebuild keeps. The design for SQLite in gates needs no rebuild for its first three steps (copies made where
   execution reaches them, replay-proved address sets outside declared data, the first count); its later step that
   does is the one with entry facts over all ordinary memory and indirect targets by value (13, 6 and 65 candidates
   at the pager, cache and B-tree sites become one each). On SQLite's route two of the rebuild's rules fail, the
   whole-frame reservation taken independently of the budget and the refusal of recursion even at `B` = 0, since
   the limit is crossed and a recursive call refused only where execution reaches them. So a rebuild would charge
   the cells execution reaches and start its ledger at that first step's copy on reach: one copy planner, not two.
3. **The second paper.** The proofs of the handle additions were rewritten and verified (width query, phase
   rotation, named stops, bounds, a per-unit linker-name lemma for the declaration claim); publishing is yours.
   Still open in it: whole-front admission (question 4).
4. **Whole-front admission.** Claim 10 (no conforming unit is refused) is open: with `-fsanitize=unreachable` clang
   18 makes a conforming unit differ from the baseline. Claim 12 needs every addition to keep claims 1 to 11,
   admission through linking and lowering included; a five-part proof plan exists. Should the paper wait for it?
5. **Two device additions, not scheduled:** an instruction that drops bytes holding qubits by partial trace, and an
   argument form of `apply` for bits at an address (both 2026-11-18). The layer that motivated them is to go: build
   later, or withdraw?
6. **`docs/NorthStar.md`** still states the inferred design in three places. Rewrite it for handles?
7. **Strict mode at a faulting handle `apply`.** The register form stops the run in strict mode when it faults for
   some input; the block form never stops, it records the fault count and weight (`docs/DESIGN.md`, "`apply` to a
   block"). Should strict mode stop there too?
8. **The coherent class during the removal.** `docs/HANDLES.md` section 11.1 restates the nine computations for
   handles under the claims' premises. Section 11.2 compares two marker programs with explicit applies. The first
   stores `2 + q` coherently and measures the value from a byte in the marker program and from an output register
   in the handle program. The second flips a target when both inputs are 1, with a predicate the marker compiler
   infers and the handle program supplies as an applied function. The fixtures are in place to check the results
   and amplitudes and measure the costs. Does this restatement satisfy the guarantee for the removal?

## Next steps

In order; nothing here changes the old layer before its removal.

1. **The queue has landed.** P1, the first ports, the superposed-input harness and the milestone table's whole runs
   asserted row by row at `-O2` and `-O0` are on `main` (`2c3eda02`, `b14d74bb`, `9a53e391`, `95517673`,
   `444ce29a`: the Shor support beside the emitter tests, the applied-call programs, kickback, `args-apply.c`, a gate
   loop with a carried value through `bq_push`/`bq_pop`, ordinary functions applied over all inputs in superposition).
   Next: the SQLite heavy tier again on the tip, by a second runner.
2. **Replacements, then the removal.** P2: Shor for 15 and for 21 counted in handle form and compared with the
   hand-built baseline. P3: C Collatz counted, a journal-content lookups program with its remeasure, the nine shapes
   of the coherent class restated. Then the removal commit on `wip/o19-remove-old` (pinned first under
   `refs/archive/<date>/old-layer`; about 8,500 lines of `front/src`, `bennett.h`, `docs/MARKERS.md` and 25 test
   files), reviewed, the four checks and the heavy tier on its tip; it lands on the advisor's order only.
3. **SQLite in gates** (emitter, a note before each step): the copy limit on `sqlite3VdbeExec` (9,027 slots and
   15,898 program points at `-O0`, 22,974 and 41,094 at `-O2`, against 16,384) and indirect targets through ordinary
   memory; then the private-memory and floating-point costs, measured.
4. **Front.** Floating-point reductions inside a runtime given with `--float-runtime` (a crash and a wrong
   diagnostic today); the lint cleanup of the front tests; the corrections of `docs/HANDLES.md` under "Debts".
5. **Runtime.** The next debt of "Runtime" below, in its order.

## Debts

Each with its route. `docs/DESIGN.md`, "Not yet", has the detail and the route of every entry marked †. The frozen
layer's debts and refusals (gate-loop divisors, exchange placement, P1, rule A, markers, held objects, applied calls
kept as calls, code under a qubit) are in the 2026-11-28 file in `docs/RECORDS.md` and go with the layer.

**Emitter.**
- † Refused inside emitted `apply`: recursion and more than 16,384 copied slots and program points, `retaddr`,
  `setjmp`/`longjmp`, a varying address with no proved bound, an impossible recursive target from joined address
  bits. Saved decisions trace at most eight argument qubits and 2^20 attempts; the modular value proof enumerates at
  most eight exponent qubits; the call planner knows the block's bytes only in the entry block. Fixed limits are
  derived from the program's work count when a measured program reaches them.
- Copied call results do not prove indirect addresses, switches or shift amounts in the step machine. Return
  analysis is quadratic for distinct literal indirect targets and visits calls behind a literal condition; a
  discarded call can exhaust the proof allowance and cause a refusal; one unproved store address disables
  guarded-write folding for every declared byte. Route: proofs on demand (question 2).
- When a proof first makes the in-place circuit eligible, the ordinary candidate is still emitted to its full budget
  (1.94 → 593 ms and 1.10 → 774 ms on two probes, counts unchanged). Route: re-measure on a quiet host; a scratch
  lower bound skips a candidate that cannot win.
- A register-form `apply` whose result is already fixed (entry fault, budget 0) still goes through call planning and
  can be refused. Route: take the known result first, as the block form does.
- Extra gates where a call ignores a target address proved on its route, a stored exponent selects a dearer
  multiplier, or an impossible switch case adds to the next conditional. In-place updates beyond the modular loop
  need a device form for a function and its inverse. No cost claim for the controlled `p` (decision above).

**Device and simulator.**
- A released register's qubits stay in the state as columns, so each Shor attempt multiplies the configurations by
  4 (4,096 at the third; the test allows 2^16). Route: none designed yet.
- † Storage outside an allocation's columns and a release's record is allocated infallibly (status 134 measured);
  no test hook for a host allocation refusal; a release that finds a nonzero qubit keeps all named wires. Sampler
  scaling can bias weights at the smallest floating-point scale, outside normalised states.
- Primitives through pointers: the emitter's test covers the named stops only, and the reference shares
  `bind_primitive` with the executor. Route: tests for codes 7, 8 and 13; an independent binding in the reference.
- A whole-register measurement or a register-form `apply` operand over 128 qubits is refused (route: slice
  measurement, or a copy into a narrower register). † `out_of_handles` is tested by the device only.

**Front (handle path) and driver.**
- † The mark says where a function was compiled, not that nobody forged it in hand-written IR. † Refused by name: a
  conforming unit under `-fsanitize=unreachable` (claim 10's witness), a `const` pointer to a `const` or `pure`
  primitive, an option the baseline table lacks where it marks a call; a `const` pointer to one of the three
  terminating primitives, at every level, since clang's folded call omits `noreturn` (ignored witness). † A pass plugin runs after the check; `-MD` and
  `-save-temps` leave files in the driver's temporary folder.
- A `-I` folder from a clang configuration file comes before the driver's folder, so its `bq.h` is found where
  `docs/DESIGN.md` and `Driver.cpp` say a user's `-I` copy never is; the separate-options test checks listed entries
  only. `usesHandleInterface` (`front/src/Primitives.cpp`) has no caller.
- The cost of removing effect claims in `bennett-cc` lacks a corpus measurement (the corpora compile with clang).
- Floating-point reductions inside a runtime given with `--float-runtime`: a two-float maximum crashes the front and a
  fixed two-float sum gets a "scalable length" diagnostic. Route: the program's expansion and soft-float lowering, or
  a refusal by name.
- The native stand-in counts basic blocks, not device steps, runs on Linux x86-64 only and does not check the
  applied function's signature.
- `docs/HANDLES.md`, sections 5 to 7, against `main` (a reading of 2026-11-28): a budget suffices when every
  evaluated input finished, not one; the stand-in samples a released register and its rotations set the caller's
  floating-point flags; 6.3 must say the candidate is fixed, that a held byte there gives 19, and the premise above;
  the stand-in's limits (24 qubits, 1 MiB) and the fault summary's omissions; 5.6 omits the entry result type of
  `__bennett_exit` (257 with an `i32` entry, fault 14 with `i64`); 5.2 describes 24 too narrowly; the reports of
  disabled and invalid calls.
- Lint: `cargo clippy -p bennett-front-tests --all-targets` fails on `unwrap` calls in `fp_class.rs` (12) and
  `complex.rs` (2), with warnings in `syscall_efault_independent.rs`, `qubit_differential.rs` and `handles_front.rs`
  and unused imports in `thesis.rs` and `held_regions_independent.rs`.
- Refused in ordinary C: calls through another prototype where x86-64 does not determine what is read (nothing: the
  native result is not determined), `musttail` with a by-value argument, `__float128`, `powi` on 16-bit floats, a
  `volatile` vector, non-empty inline assembly (an emulator of the real machine), integers over 128 bits (a type
  legaliser).

**Runtime** (`rt/musl/README.md`).
- Rename of a file onto its own ancestor directory answers `EISDIR` or `ENOTDIR` where Linux answers `ENOTEMPTY`.
- Unknown protection bits of `mmap` and `mprotect`, and unknown flags of `open`, `fcntl`, `newfstatat` and
  `unlinkat`, stop by name where Linux answers `EINVAL`.
- A request past the end of device memory stops with `out_of_bounds` where Linux gives `EFAULT` (route: the runtime
  learns the memory size); floating-point `printf` and `open()` do not fit an 8 KiB stack.
- Not modelled: locks, links, directory enumeration, extended attributes, `renameat`, `linkat`, file-backed `mmap`,
  block transport, permissions and metadata, a per-invocation image loader, reclamation; timers (route: expiry on
  the run's clock); sleeps on the process CPU clock, of 2^64 ns or more, or on an alarm clock.
- Each argument taken as its declared type costs about 20 steps per system call (an empty `main`: 2,163 → 2,229).
- `setjmp`: a stale record can match another activation at the same depth (an activation counter); a partial
  `sigjmp_buf` copy can choose the wrong continuation (ignored witness); equal-priority constructors across
  separately compiled objects; return addresses at the outermost frame.

**Floating point.** Half and bfloat conversion differences (ignored witnesses); which NaN returns from several is
unspecified; non-canonical `long double` encodings cost about 10% more steps; `fesetenv` uses the generic
`unreachable` stop for unsupported modes; glibc's software `fmal` denormal-operand flag is not always reproduced; a
non-strict 16-bit helper inlined into a strict caller can be refused at `-O2`; `printf("%a")` of subnormal doubles.

**Checks and documents.** Changed-line mutation is Rust-only, and whole-step mutation and cold pre-push builds have
no seconds-long guarantee; the attribute inventory covers the measured envelope only. `docs/DESIGN.md`:
`stackrestore` accepts an in-range pointer never saved, and the `apply` finite-state argument needs the bound on
zero-slot call depth from `B`. Coherence: the front should warn on a tested-only shape, and proofs are missing for
gate loops, updates in loops, applied calls and retained overwrites (question 8). Old names
(`ApplyJournal::branches`, `BranchJournal`, `Stats::leftover_qubits`, the front's `branches`) and large files: each
when next changed. The model paper's `pf2.sty` has no redistribution licence. A passing suite is evidence, not proof.

## Which commits no independent check has covered

Every code step of the 27 to 29 November run had a review of record before it landed, and its fix rounds a
re-check; test-only steps landed on a read of their diff. Steps that landed with a finding open are named above (the
modular exits' compile work, the reductions inside a floating-point runtime). Not independently checked: the documents-only commits,
this one included, and `58d6e4b` in the frozen layer. The list commit by commit up to 2026-11-28 is in the 2026-11-28
file in `docs/RECORDS.md`.

## Where the records are

- `docs/RECORDS.md`: dated measurements, testing passes and fixes (part one); earlier plans, decisions and questions,
  and the whole HANDOFF of 2026-11-28 (part two).
- `docs/HANDLES.md` (the C interface, its claims and what the device and runtime must provide), `docs/DESIGN.md` (the
  model, decisions in code, tests, "Not yet"), `docs/SYNTAX.md` (text form), `docs/MARKERS.md` (the frozen marker
  interface), `docs/CHECKS.md`, `docs/NorthStar.md` and `docs/northstar-review.md`, `docs/AUDITION.md`,
  `docs/SALVAGE.md`; the [model paper](docs/paper/README.md).
- Experiments: `experiments/c-corpus`, `sqlite-on-device`, `northstar-ladder`, `journal-content`, `lua-probe`,
  `libc-probe`; runtimes: `rt/musl`, `rt/softfloat`, `rt/libgcc` (each with a `README.md`).
- Git keeps everything removed; `f81a70a` is the last commit with `mark` and `rewind`; withdrawn emitter work is
  under `refs/archive/2026-11-28/`.
