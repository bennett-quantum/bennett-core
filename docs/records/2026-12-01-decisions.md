# 2026-12-01 · Maintainer decisions and answers

## Decisions in force

The newest first. Decisions before 2026-11-25 stand as the 2026-11-28 file lists them ([the 2026-11-28 handoff](2026-11-28-handoff.md)); those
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
  ([Next steps](2026-12-01-removal.md#next-steps), 4 and 5).
- **2026-11-27 and 2026-11-28:** the cost rule (no row worse in Toffolis, scratch or peak qubits; more CNOTs or depth
  on a row that improves those is reported, not refused); the simulator's dropped amplitudes stated and counted in
  the step report; held bytes a proof premise of the block's placement, no new rule; the milestone's wording not
  narrowed (counts at both levels); landing by tip ("How to check it"); a mark on every function, none exempted; no
  cost claim for the controlled `p` until a phase-correct construction is stated; D17 built outside the emitter
  line's roles for that step only; the declaration baseline the driver's alone, only `bq-prefix.h` forced; no
  over-refusal step in the emitter before one account of reachability and work (the attempt is under
  `refs/archive/2026-11-28/wip/o19-reachbuild`); modular exits landed with their compile-work debt; sleeps copy the
  whole request before checking it; a program's claims on its own functions trusted as clang trusts them.

Each in full, with its reason: [Decisions the advisor took, 27 to 29 November](2026-11-29-advisor-decisions.md#decisions-the-advisor-took-27-to-29-november); the
one of 2026-11-30 in [The branches settled on 2026-11-30](2026-11-30-settled-branches.md#the-branches-settled-on-2026-11-30).

**Taken within the run, cheap to reverse, not reversed:** the baseline is compiled beside every unit (no cache);
`returns_twice` stays on calls through pointers; the optimisation after the check is clang run again on the checked IR
with the user's options; the shape of the block `apply` instruction and its placement ([`apply` to a block](../design/device.md#apply-to-a-block)); the C library steps landed with one tooling defect open, fixed since (`link.py` never writes an input).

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
  the comparison programs for the two shapes without a handle form ([Next steps](2026-12-01-removal.md#next-steps)).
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
  ([the settled-branches record](2026-11-30-settled-branches.md)); not recounted. The tolerance lines are unchanged.
- **2026-11-27, the eighteen choices of the handle interface**, none open: names and codes, handles and layouts,
  device operations, named stops and fault reporting, block placement and budgets, musl allocation, the
  floating-point environment, wires and OpenQASM comments, one value identity in the emitter's proofs, the native
  comparison class, the second paper after re-checking. Full text: `docs/HANDLES.md`, section 13, and [the 2026-11-28 handoff](2026-11-28-handoff.md#decisions-in-force).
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

1. <a id="question-1"></a>**The advisor's decisions above:** confirmed, apart from the order of the old layer's removal, which is
   overturned ("Decisions in force").
2. <a id="question-2"></a>**Rebuild the emitter's proofs to start on demand?** Yes, as the emitter's first large step after the
   restructure, planned together with untangling `crates/emit/src/apply`. Proofs would start from a consumer that
   is reached, with one scheduler, one copy ledger and an allowance per consumer; about 1,500 to 2,500 changed lines
   in 18 files. The full text, the prototype's measurements and the bearing of SQLite's route on the design:
   [Question 2 in full](2026-11-29-advisor-decisions.md#question-2-in-full-as-of-2026-11-29).
3. <a id="question-3"></a>**The second paper** waits (question 4). The proofs of the handle additions were rewritten and verified (width
   query, phase rotation, named stops, bounds, a per-unit linker-name lemma for the declaration claim).
4. <a id="question-4"></a>**Whole-front admission.** Claim 10 (no conforming unit is refused) is open: with `-fsanitize=unreachable` clang
   18 makes a conforming unit differ from the baseline. Claim 12 needs every addition to keep claims 1 to 11,
   admission through linking and lowering included. The five-part proof plan is carried out after the restructure;
   the paper is published after it.
5. <a id="question-5"></a>**Two device additions of 2026-11-18,** never built (an instruction that drops bytes holding qubits by partial
   trace; an argument form of `apply` for bits at an address): withdrawn, to be reopened if another front end needs
   them.
6. <a id="question-6"></a>**[`docs/history/NorthStar.md`](../history/NorthStar.md)** stays as a dated historical document with a note at its top. A new short vision for the
   handle design is drafted by the advisor and approved by the maintainer, in the documents stage.
7. <a id="question-7"></a>**Strict mode at a faulting handle `apply`:** strict mode stops there too, by default, as at the register form;
   the options that turn it off stay. To build; `docs/HANDLES.md`, D10, allows a diagnostic stop that says it is
   outside the meaning.
8. <a id="question-8"></a>**The coherent class during the removal:** the class is restated in handle form; the two forms without a handle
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
   downgraded from claimed equals. The comparison programs and the 157 are owed ([Next steps](2026-12-01-removal.md#next-steps)).
9. <a id="question-9"></a>**The device's memory size** (B14, B15): one required input, the device's memory size, with the arena being what
   is left after static data and stack, in place of the two bare 1 MiB defaults. To build.
10. <a id="question-10"></a>**Coverage counts outside the rule:** confirmed.
11. <a id="question-11"></a>**The Collatz cost and the width analysis.** In handle form Collatz counts 150,974 Toffolis and a peak of 62,193
    qubits at `-O0` (145,304 and 60,879 at `-O2`), against the old form's 20,252 and 15,327; correct at every
    budget. The removal no longer waits on it; the [prototypes in the dated handoff](2026-12-01-removal.md#the-run-stopped-2026-11-29-its-branches-settled-2026-11-30) close it, as the first step after the
    restructure. **Open, left by the maintainer until that step is built and measured:** the saved-decision width
    analysis costs more than the emission it would replace in most measured cases (5.7 to 6.4 times on an OR
    countdown, 23.5 at nine input qubits, up to 128 on Collatz at small remaining budgets; less only at long
    budgets), so its cap (B6) and the work allowance (B8) cannot be replaced by "a proof spends at most the replaced
    emission" without making rows worse. Keep a stated allowance for that one analysis (a definition the maintainer
    accepts), emit both and keep the cheaper (about twice the time), or charge per input against a bound on the
    saving (none written yet)?
12. <a id="question-12"></a>**A warning on a tested-only shape while claim 12 is open:** one notice per compilation, saying that the
    coherence guarantees rest on claim 12, which is not yet checked. It goes when claim 12 is checked (question 4),
    which is the next proof work. To build.
