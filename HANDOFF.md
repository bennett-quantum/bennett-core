# HANDOFF

Updated on 2026-12-01 with the maintainer's decisions of that day and nothing else: the old layer is deleted
first, then the repository is restructured in place ("Decisions in force", "Questions for the maintainer", "Next
steps"). No code has changed since `7c98c3b4` and nothing is running.

The state below is that of 2026-11-30 through `7c98c3b4`, after the run that settled the branches left when the maintainer stopped
the run of 27 to 29 November at 13:41 UTC ("stop new work; land what is left"): two steps landed, the rest is
archived. Nothing is running. The file of 2026-11-28 (through `6e608d2`) is kept whole in `docs/RECORDS.md`, part
two, "The HANDOFF of 2026-11-28": its older decisions, the refusals and debts of the frozen layer and the landing and
review lists are there. Each branch left by the stop, its checks and review findings, is in `docs/RECORDS.md`, part
one, "The stop of 2026-11-29"; what became of each, in "The branches settled on 2026-11-30". Measurements and
earlier decisions are in `docs/RECORDS.md`.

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
the device equal the native stand-in's distributions within 10^-6 at both levels (`f179146c`). Since `de0fccfc` the
handle form is compared with the hand-built circuit directly, at both levels: Shor for 15 equals it (1,552 Toffolis,
isolated peak 37, scratch 16; depth 3,695 against 4,015), and Shor for 21, now run on the device, too (9,240
Toffolis, isolated peak 40, scratch 19; depth 22,459 against 24,059; whole-run peak 37 for both).

**Grover over SQLite on the device** (`47db2c55`). The example and the pinned SQLite 3.54.1 amalgamation, two units
through `bennett-cc`, musl through the driver, SQLite's default Unix VFS and musl's allocator, at `-O0` and clang's
default `-O2`. One budget per `apply` for bind, step, read and reset with every call they make: `B` = 5,718 steps at
`-O0` and 6,432 at `-O2`; `B` passes with no fault, `B - 1` faults. At all six `apply`s of 16 inputs, ordinary memory
is restored byte for byte and the fault register holds 0 with certainty; the final distribution equals the
stand-in's within 10^-6 (ID 15 at 0.961319). Heavy tier, 2,101 s and 2.3 GB:
`SQLITE_DIR=<amalgamation directory> front/test.sh --test handles_sqlite -- --ignored`. A witness of the same shape
without SQLite runs in every test pass. This is the simulator's direct evaluation. SQLite in gates is not a result:
its step 1 was archived on 2026-11-30 (below), and the counts measured on it are an archived branch's, in
`docs/RECORDS.md`.

## The run stopped (2026-11-29), its branches settled (2026-11-30)

Landed in the stopped run after its documents commit `de5c9ec2`, each by its unit tip with the four checks: the
front tests clippy clean with `--all-targets`, and `scripts/check.sh` runs `cargo clippy --workspace --all-targets` (`41b8a492`);
Shor for 15 and 21 in handle form against the hand-built circuit, the factor of two asserted (`de0fccfc`); C Collatz
through the emitter in handle form, right at every budget, with a cost debt (question 11; `045d9724`); the
journal-content lookups in handle form, slopes equal to the old form's within 0.002 words per step (`7abc5c26`);
reductions in a floating-point runtime expanded before its own lowering, so no crash and a refusal by name with the
routine needed (`b981696a`); argument bits a system call does not define answered as Linux v7.0 answers them, for
`mmap`, `mprotect`, `open`, `fcntl`, `newfstatat` and `unlinkat` (`20506bba`, `4fb745f7`).

On 2026-11-30 the branches left by the stop were landed or archived. Landed, each with a review and its re-check,
by tip with the four checks (at `7c98c3b4`: `cargo test` 915/0/17, `front/test.sh` 609/0/64):
- Rename onto an ancestor directory answered as Linux v7.0 does: the old name over the new `EINVAL`, the new over the
  old `ENOTEMPTY`, after the lookups and `EBUSY`, before the trailing-slash `ENOTDIR` and the type checks; the case
  `rename-ancestor` has 30 rows, 7 of which differed from Linux before, and passes twice in a row (`79dcfec5`,
  `a923c856`).
- Test files and scripts only: the harnesses' whole-run step limits counted; the Shor and in-place configuration
  peaks computed from fixture widths, periods and attempts, the address-space limits from the storage each witness
  excludes, the partial-write limit from the full trace size; the two wall-clock deadlines of the manual
  `rt/musl/test-sigjmp.py` comparison removed (`c2e61b24`, `14ef0945`, `7c98c3b4`).

Archived under `refs/archive/2026-11-30/wip/` on the remote, the fix rounds kept outside the tree; each is redone
after the restructure ("Next steps"). The remote holds `main` and no `wip/` branch.
- SQLite in gates step 1 and its scaling harness (`o19-sqlg1`, `o19-sqlscale`): the fix round's rule crediting a
  function's proof once made the emitter refuse a nonrecursive indirect call that `main` compiles.
- The emitter's charge weights (`o19-limemit`): with the eight-input cap gone a newly eligible in-place modular plan
  replaced a one-bit circuit of 0 Toffolis and 0 scratch qubits by one of 196 and 10; the fix made another row worse.
- The bare limits outside the emitter (`o19-limtools`): after the fix round a gate can still exceed a lowered memory
  allowance and return success, and the fix's reservation refuses a program that `main` runs.
- The handle-form ports and the coherent class restated (`o19-port4`): after two fix rounds three tests still
  checked less than they claim and one row of the restatement misplaced a phase; no finding about a compiler result.
- The two shapes (`o19-shapes`): built on `o19-port4`, so run for their numbers only (question 8). The test
  tolerances (`o19-ttol`): after two fix rounds some were still wider than their derivations.
- Archived by the advisor before the run: the constants table (`o19-consts`), the second emitter-caps branch
  (`o19-limemitb`) and two drafts of class-P ports (`o19-portp-a`, `o19-portp-c`).

Three prototypes of saved decisions over the private block, kept outside the repository, reach the old form's
Collatz counts at both levels (20,252 Toffolis, peak 15,327, against 150,974 and 62,193 today); one checked every
count table. A reviewed step from it is the next step for the Collatz debt.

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
(`docs/HANDLES.md`, section 1). The milestone's condition for deleting it is met, and the maintainer
decided on 2026-12-01 that it is deleted first, before the restructure ("Next steps").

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

- On `7c98c3b4` with this file: `cargo test` 915 passed, 0 failed, 17 ignored; `front/test.sh` 609 passed, 0 failed,
  64 ignored; `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` and `scripts/checks.py` pass. Ignored
  tests name their reasons (heavy runs, defect witnesses, musl-linked checks after `rt/musl/build.py`).
  `front/test.sh` needs LLVM 18, clang 18 and CMake.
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

**Taken by the advisor from 27 to 30 November and confirmed by the maintainer on 2026-12-01,** except the order
of the old layer's removal, which the maintainer overturned.

- **2026-11-30, settling the stop's branches:** a branch with a finding open after its last fix round is archived,
  not patched further (`o19-port4` by the advisor's ruling); the test harnesses' limits landed without the
  tolerances, which they do not depend on. Reason: the stop allowed landing with review and checks, not new rounds.
- **2026-11-29, coverage counts are not limits:** seeds, samples and repetitions in tests stay named parameters,
  exhaustive where the domain is small; a statistical test states its false-failure probability and derives its
  counts from it. Confirmed (question 10).
- **2026-11-29, how bare limits are replaced:** refusals first, then fallbacks that change a count, then tests; one
  unit of emitter work is one cell visited or one gate emitted; copy planning compares a flat size summed over the
  call graph with at most `B` frames per input; the device's memory size is the maintainer's (question 9). Reason:
  each replacement must be a count the program or the specification gives.
- **2026-11-29, the old layer's removal:** replacements first, then one commit on the advisor's order; every device
  form stays; the coherent class is restated in handle form, not shrunk; the removal also waits on the Collatz count
  and on every unported old test being ported or matched. Reason: nothing measured or tested may be lost by silence.
  **Its order is overturned (2026-12-01):** the removal waits on nothing, and what it leaves behind is owed
  ("Next steps", 4 and 5).
- **2026-11-27 and 2026-11-28:** the cost rule (no row worse in Toffolis, scratch or peak qubits; more CNOTs or depth
  on a row that improves those is reported, not refused); the simulator's dropped amplitudes stated and counted in
  the step report; held bytes a proof premise of the block's placement, no new rule; the milestone's wording not
  narrowed (counts at both levels); landing by tip ("How to check it"); a mark on every function, none exempted; no
  cost claim for the controlled `p` until a phase-correct construction is stated; D17 built outside the emitter
  line's roles for that step only; the declaration baseline the driver's alone, only `bq-prefix.h` forced; no
  over-refusal step in the emitter before one account of reachability and work (the attempt is under
  `refs/archive/2026-11-28/wip/o19-reachbuild`); modular exits landed with their compile-work debt; sleeps copy the
  whole request before checking it; a program's claims on its own functions trusted as clang trusts them.

Each in full, with its reason: `docs/RECORDS.md`, part two, "Decisions the advisor took, 27 to 29 November"; the
one of 2026-11-30 in part one, "The branches settled on 2026-11-30".

**Taken within the run, cheap to reverse, not reversed:** the baseline is compiled beside every unit (no cache);
`returns_twice` stays on calls through pointers; the optimisation after the check is clang run again on the checked IR
with the user's options; the shape of the block `apply` instruction and its placement (`docs/DESIGN.md`, "`apply` to
a block"); the C library steps landed with one tooling defect open, fixed since (`link.py` never writes an input).

**The maintainer's.**

- **2026-12-01, the workflow: fail fast, fail loud, merge quick.** A change lands on `main` in small commits, each
  revertable by itself, as soon as the four checks pass on it; whoever wrote it pushes it. No review before
  landing: the diff is read after it is on `main`, and the long runs (the corpora, Grover over SQLite, the C
  library suite) check `main` afterwards. A bug may land if it is found quickly: a red `main` or a finding after
  landing is said at once and fixed forward or reverted with `git revert`, without rounds of patches. A changed
  result stops the work that caused it. The tree is restructured so that a revert is clean. This replaces the
  review of record before every landing and the landing by units of the runs of 15 to 30 November.
- **2026-12-01, the restructure.** The old layer is deleted first, commit by commit, and pinned beforehand under
  `refs/archive/2026-12-01/old-layer`. Then `bennett-core` is restructured in place in a fixed sequence: the layout
  (moves and build plumbing, no change of behaviour), then the documents; internal refactors follow as ordinary
  steps. One page of workflow, a landing script that runs the checks before `main` moves (no hosted service) and a
  pinned toolchain come into the tree. What the removal
  leaves behind is owed, not lost by silence: the 157 old tests of a property worth keeping, the Collatz count and
  the comparison programs for the two shapes without a handle form ("Next steps").
- **2026-12-01, the twelve questions:** answered, one left open ("Questions for the maintainer").
- **2026-11-29, the stop:** no new work; land what is left with its review and the four checks; the old layer stays.
- **2026-11-29, no bare numeric limits** (binding). Every fixed limit, threshold or cap in the tools is a definition
  with its reference or is derived in writing; a new bare limit is a review finding that stops a landing. The table
  that records them and its check did not land (archived). By that archived table's count at `b981696a`, 39 bare
  rows are in the tools: the emitter 13, the CLI and executor 4, the runtime's link and build scripts 6, the native
  stand-in 6, the front end and `bq.h` 3, the mutation script 2, the frozen layer 5; nothing landed since changes
  them. In the tests the inventory at `41b8a492` counted 143 tolerance lines, 66 whole-run step budgets, 7
  configuration caps (3 derived), 4 address-space caps and 3 timeouts. Since then the harnesses' whole-run step
  limits, configuration peaks, address-space limits and partial-write limit were counted or derived and two
  deadlines removed (`c2e61b24`, `14ef0945`, `7c98c3b4`), a few kept bare where a derived one would check less
  (`docs/RECORDS.md`); not recounted. The tolerance lines are unchanged.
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

The twelve questions of 2026-11-30 with the maintainer's answers of 2026-12-01. The numbers stay because other
sections cite them. Open: the second half of question 11.

1. **The advisor's decisions above:** confirmed, apart from the order of the old layer's removal, which is
   overturned ("Decisions in force").
2. **Rebuild the emitter's proofs to start on demand?** Yes, as the emitter's first large step after the
   restructure, planned together with untangling `crates/emit/src/apply`. Proofs would start from a consumer that
   is reached, with one scheduler, one copy ledger and an allowance per consumer; about 1,500 to 2,500 changed lines
   in 18 files. The full text, the prototype's measurements and the bearing of SQLite's route on the design:
   `docs/RECORDS.md`, part two, "Question 2 in full".
3. **The second paper** waits (question 4). The proofs of the handle additions were rewritten and verified (width
   query, phase rotation, named stops, bounds, a per-unit linker-name lemma for the declaration claim).
4. **Whole-front admission.** Claim 10 (no conforming unit is refused) is open: with `-fsanitize=unreachable` clang
   18 makes a conforming unit differ from the baseline. Claim 12 needs every addition to keep claims 1 to 11,
   admission through linking and lowering included. The five-part proof plan is carried out after the restructure;
   the paper is published after it.
5. **Two device additions of 2026-11-18,** never built (an instruction that drops bytes holding qubits by partial
   trace; an argument form of `apply` for bits at an address): withdrawn, to be reopened if another front end needs
   them.
6. **`docs/NorthStar.md`** stays as a dated historical document with a note at its top. A new short vision for the
   handle design is drafted by the advisor and approved by the maintainer, in the documents stage.
7. **Strict mode at a faulting handle `apply`:** strict mode stops there too, by default, as at the register form;
   the options that turn it off stay. To build; `docs/HANDLES.md`, D10, allows a diagnostic stop that says it is
   outside the meaning.
8. **The coherent class during the removal:** the class is restated in handle form; the two forms without a handle
   equal count as kept through explicit-apply programs; the 76 tests of the inference go with the layer. The two
   forms are a held byte (qubits in C memory after a store, row 5's form) and an inferred control. The archived
   `o19-shapes` set each beside an explicit-apply program; both forms agree before the first measurement at `-O0`
   and `-O2`, by direct evaluation and with emitted gates. Its numbers, old form / handle form, steps = controller +
   applied, summed over the inputs (from an archived branch, not in the tree):

   | Shape | Level | Returns | Budget | Steps | Toffolis | Scratch | Peak |
   |---|---|---|---|---|---|---|---|
   | Held byte | `-O0` | 4, 7 | 5 | 76 + 9 / 376 + 10 | 0 / 0 | 0 / 0 | 39 / 14 |
   | Held byte | `-O2` | 4, 7 | 5 | 76 + 7 / 60 + 10 | 0 / 0 | 0 / 0 | 39 / 14 |
   | Inferred control | `-O0` | 0, 1, 2, 7 | 7 | 38 + 3 / 575 + 28 | 1 / 2 | 0 / 1 | 39 / 9 |
   | Inferred control | `-O2` | 0, 1, 2, 7 | 7 | 38 + 3 / 103 + 28 | 1 / 2 | 0 / 1 | 39 / 9 |

   The archived match of the old tests counted 322: 70 with a handle equal (57 full, 13 partial) and 252 without,
   of which 157 test a property worth keeping (class P), 76 test the inference itself (class I) and 19 were
   downgraded from claimed equals. The comparison programs and the 157 are owed ("Next steps").
9. **The device's memory size** (B14, B15): one required input, the device's memory size, with the arena being what
   is left after static data and stack, in place of the two bare 1 MiB defaults. To build.
10. **Coverage counts outside the rule:** confirmed.
11. **The Collatz cost and the width analysis.** In handle form Collatz counts 150,974 Toffolis and a peak of 62,193
    qubits at `-O0` (145,304 and 60,879 at `-O2`), against the old form's 20,252 and 15,327; correct at every
    budget. The removal no longer waits on it; the prototypes above close it, as the first step after the
    restructure. **Open, left by the maintainer until that step is built and measured:** the saved-decision width
    analysis costs more than the emission it would replace in most measured cases (5.7 to 6.4 times on an OR
    countdown, 23.5 at nine input qubits, up to 128 on Collatz at small remaining budgets; less only at long
    budgets), so its cap (B6) and the work allowance (B8) cannot be replaced by "a proof spends at most the replaced
    emission" without making rows worse. Keep a stated allowance for that one analysis (a definition the maintainer
    accepts), emit both and keep the cheaper (about twice the time), or charge per input against a bound on the
    saving (none written yet)?
12. **A warning on a tested-only shape while claim 12 is open:** one notice per compilation, saying that the
    coherence guarantees rest on claim 12, which is not yet checked. It goes when claim 12 is checked (question 4),
    which is the next proof work. To build.

## Next steps

In order, by the maintainer's decisions of 2026-12-01. Steps 1 to 3 are the restructure; from step 4 the order is
the advisor's proposal, for the maintainer to confirm after step 3. Archived work is redone from its archived
branch and the fixes kept outside the tree. Each branch's findings: `docs/RECORDS.md`, "The stop of 2026-11-29" and
"The branches settled on 2026-11-30".

1. **The old layer's removal,** each commit landed when the four checks pass on it, the diff read and the heavy
   tier run afterwards; the layer is pinned under `refs/archive/2026-12-01/old-layer`. In order: `--region-budget` made optional;
   ordinary C no longer taken through the classification, with every changed step count of the suites and corpora
   reported; the declaration checks of the output, exit and out-of-memory primitives moved out of the layer's files;
   a marker program refused by name and the layer's tests and inputs deleted; the layer's source and its hooks in
   the shared code deleted (about 8,500 lines of `front/src`); `bennett.h` and `docs/MARKERS.md`, after the
   sections the handle design also relies on have moved. This file then names the last commit that contains the
   layer.
2. **The layout:** moves and build plumbing only, no change of behaviour: the front's source by part, tests beside
   what they test, one test-support crate, `experiments/` reduced to what the tests and the heavy tier read, one
   documented entry point for the checks, the landing script that runs them before `main` moves (no hosted
   service), a pinned toolchain.
3. **The documents:** an overview, the model stated once, one index of decisions, a glossary, one page of workflow,
   a new short vision (question 6), `docs/DESIGN.md` split by part, the records by date, this file reduced to the
   current state.
4. **Collatz:** saved decisions over the private block as a reviewed emitter step from the prototypes (question 11).
5. **What the removal owes:** the two shapes' comparison programs; the restatement and ports of `o19-port4` with
   tests that check what they claim; the 157 class-P ports (question 8).
6. **Three decided changes:** strict mode at the handle `apply` (question 7), the device's memory size (question 9,
   with the runtime's arena and stack), the notice (question 12).
7. **The proof plan for claim 12,** then the second paper (questions 3, 4 and 12).
8. **Proofs on demand** in the emitter (question 2).
9. **The limits:** the constants table with its scanner gaps closed (S1–S7); outside the emitter, M1, B13, B16, the
   stand-in's `strtok_r` and the column bound (they passed review), then the memory allowance (B12) checked inside a
   gate too, without refusing a program `main` runs; the test tolerances, none wider than its derivation; the
   emitter's caps (B3 to B11) after question 11, no row worse than `main`.
10. **SQLite in gates, step 1:** the audit's fixes with a proof-credit rule that keeps every call `main` compiles;
    then the scaling rows (16, 64, 512) on the reviewed step, and the design note's later steps.
11. **Front and runtime debts** below, in their order.

## Debts

Each with its route. `docs/DESIGN.md`, "Not yet", has the detail and the route of every entry marked †. The frozen
layer's debts and refusals (gate-loop divisors, exchange placement, P1, rule A, markers, held objects, applied calls
kept as calls, code under a qubit) are in the 2026-11-28 file in `docs/RECORDS.md` and go with the layer.

**Emitter.**
- † Refused inside emitted `apply`: recursion and more than 16,384 copied slots and program points, `retaddr`,
  `setjmp`/`longjmp`, a varying address with no proved bound, an impossible recursive target from joined address
  bits. Saved decisions trace at most eight argument qubits and 2^20 attempts; the modular value proof enumerates at
  most eight exponent qubits; the call planner knows the block's bytes only in the entry block. These limits are
  bare and the rule forbids them (the maintainer's decision above); the replacements written for them were archived
  (Next steps 9 and 10).
- Collatz in handle form takes the step machine, not saved decisions, since the emitter tries saved decisions only
  for an applied function without memory: 150,974 Toffolis against 20,252. Route: saved decisions over the
  private block, as the prototypes do (question 11).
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
- The simulator's live-qubit total is capped at 2^32 − 1 by its 32-bit counters, below what the device admits
  (route: 64-bit counts, written on the archived `o19-limtools` and passed review there; Next steps 9).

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
- `docs/DESIGN.md` (about line 1455) and `Reductions.h` say every floating-point reduction in a runtime is refused,
  but a one-lane `fmax`, `fmin`, `fmaximum` or `fminimum` leaves no operation and compiles: correct the wording.
- The native stand-in counts basic blocks, not device steps, runs on Linux x86-64 only and does not check the
  applied function's signature.
- `docs/HANDLES.md`, sections 5 to 7, against `main` (a reading of 2026-11-28): a budget suffices when every
  evaluated input finished, not one; the stand-in samples a released register and its rotations set the caller's
  floating-point flags; 6.3 must say the candidate is fixed, that a held byte there gives 19, and the premise above;
  the stand-in's limits (24 qubits, 1 MiB) and the fault summary's omissions; 5.6 omits the entry result type of
  `__bennett_exit` (257 with an `i32` entry, fault 14 with `i64`); 5.2 describes 24 too narrowly; the reports of
  disabled and invalid calls.
- Refused in ordinary C: calls through another prototype where x86-64 does not determine what is read (nothing: the
  native result is not determined), `musttail` with a by-value argument, `__float128`, `powi` on 16-bit floats, a
  `volatile` vector, non-empty inline assembly (an emulator of the real machine), integers over 128 bits (a type
  legaliser).

**Runtime** (`rt/musl/README.md`).
- Flags Linux defines that the model does not (`O_ASYNC`, `O_DIRECT`, `O_NOATIME`, `O_PATH`, `AT_EMPTY_PATH`,
  `PROT_EXEC`, the lock, owner, lease, pipe, seal, hint and delegation commands of `fcntl`) stop by name.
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
gate loops, updates in loops, applied calls and retained overwrites (questions 8 and 12). Old names
(`ApplyJournal::branches`, `BranchJournal`, `Stats::leftover_qubits`, the front's `branches`) and large files: each
when next changed. The model paper's `pf2.sty` has no redistribution licence. A passing suite is evidence, not proof.

## Which commits no independent check has covered

Every code step of the 27 to 29 November run had a review of record before it landed, and its fix rounds a
re-check; test-only steps landed on a read of their diff. The five commits landed on 2026-11-30 each had a review
and a re-check. Steps that landed with a finding open are named above (the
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
  under `refs/archive/2026-11-28/`, the branches archived on 2026-11-30 under `refs/archive/2026-11-30/wip/`.
