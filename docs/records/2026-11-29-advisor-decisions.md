# 2026-11-27 to 29 · Advisor decisions and proofs on demand

## Decisions the advisor took, 27 to 29 November

Each cheap to reverse and listed in [the December 1 decisions record](2026-12-01-decisions.md#decisions-in-force) for the maintainer to confirm or reverse; the newest first.

- **2026-11-29, coverage counts are not limits.** Seeds, random-program counts, samples and repetitions in tests stay
  named test parameters, outside the rule on numeric limits: exhaustive where the domain is small (the 256 inputs of
  an 8-bit argument follow from its width), and a statistical test states its false-failure probability and derives
  its counts from it. Reason: reaching one checks fewer cases and changes no result of the tools. Awaiting the
  maintainer.
- **2026-11-29, how the bare limits are replaced.** In order: refusals, then fallbacks that change a count, then
  tests. Copy planning: the size of the flat copy is computed before any copy, by a memoised sum over the call graph
  in arithmetic that cannot wrap; a run of at most `B` steps enters at most `B` calls, so the activation route never
  needs more than `B` frames per input; the smaller count wins, with no host-memory stop as the answer. A proof
  prefers an a-priori lower bound of the emission it replaces and says where it must emit and count instead. The
  choice over declared memory replaces the address refusal. One unit of emitter work is one cell visited or one gate
  emitted, written once in [the emitter note](../design/emitter.md); the charge weights and the unchecked gate bound give way to the
  constructions' own counts. A test that pins a construction states the `B` it holds for, and every changed row is
  reported. The device's memory size (B14, B15) is the maintainer's. Reason: each replacement must be a count the
  program or a specification gives.
- **2026-11-29, the removal waits** on the Collatz count in handle form (saved decisions over the private block) and
  on every unported old test being ported or matched test by test, with the restated class reviewed. Reason: the
  removal must not lose a measured row or a tested property.
- **2026-11-29, removing the old layer.** Replacements first, then one commit, landed on the advisor's order only.
  Every device instruction form stays; `crates/emit/tests/fixtures/shor_powmod_15.bn` stays as a frozen fixture;
  the coherent class is restated shape by shape in handle form and does not shrink without the maintainer; ordinary
  C from plain clang stays accepted; primitives through pointers only where the mark is (widening that is the
  maintainer's); the old marker names get a refusal by name; `--region-budget` goes with the commit;
  [`docs/history/NorthStar.md`](../history/NorthStar.md) is not touched. Reason: nothing measured or tested may be lost by silence.
- **2026-11-28, cost rule.** "No measured table worse" means no row worse in Toffolis, scratch or peak qubits; more
  CNOTs or depth on a row that improves those is reported, not refused ([the emitter note](../design/emitter.md) names the resources).
  Reason: those are the costs the emitter orders by, and the benchmark is stated in Toffolis. The row it admitted:
  register form at `-O2`, `B` = 100: Toffolis 3,144 → 1,552, scratch 496 → 16, CNOTs 518 → 3,236, depth 3,194 → 3,695.
- **2026-11-28, the simulator's dropped amplitudes.** A document statement and a count, not a change of the model:
  the step report says how many configurations and how much weight the simulator dropped (`df1beb4e`, `e8a1cddf`),
  and a budget measured from it covers the kept configurations, never all inputs. Reason: the model is the ideal
  device; a binary64 simulator cannot tell an amplitude of 2^-54 from the residue of a cancellation.
- **2026-11-28, held bytes and the block's placement.** A proof premise, "every byte of every candidate block is
  ordinary", guaranteed for handle-only modules and discharged when the old layer goes; no new placement rule.
  Reason: held bytes exist only in the frozen layer and a program mixing the interfaces is refused.
- **2026-11-28, the milestone's wording is not narrowed.** "The counts the emitter already reaches" was read at both
  levels; the `-O2` count became a designed step (a note first, no further recognised loop shape, `noinline` in the
  program not a route), and the private block was taken as an object the emitter knows. Reason: a count that moves
  with the optimisation level is not a property of the program. Result: 1,552 at `-O2`.
- **2026-11-28, landing by tip.** See "How to check it". Reason: at about 40 minutes per commit the landing queue was
  the run's limit.
- **2026-11-28, a mark on every function.** `bennett-cc` marks each function it defines; the front refuses an
  unmarked function in a program that uses the interface, the runtimes included and none exempted. Reason: a
  module-wide mark survived linking with an unchecked unit (seven routes found); the evidence travels with the code.
- **2026-11-28, phase rotation cost.** No cost claim for the controlled `p` until a phase-correct construction is
  stated; the finite-set synthesis theorem the claims use assumes determinant one.
- **2026-11-28, one step outside the emitter line's roles.** The block form of `apply` in the emitter, counter and
  OpenQASM writer (D17) was built by another implementer than the emitter line's for that step only, every step
  reviewed and every fix round re-checked. Reason: otherwise the milestone's last piece would have waited a day.
- **2026-11-28, the declaration baseline is the driver's alone.** The forced prefix by the driver's own path, a
  cleared environment, no configuration files, include paths or content options; only code-generation options from
  one table; a unit that then differs is refused by name. Only `bq-prefix.h` is forced into every unit; `bq.h` is an
  ordinary header that includes it and keeps `<stdio.h>` and `<stdlib.h>`. Reason: whatever clang reads before or
  instead of the forced files reached header, unit and baseline alike; soundness must not rest on a complete list.
- **2026-11-28, no emitter over-refusal step before one account of reachability and work.** Three steps in a row
  moved proof work or the proof allowance elsewhere; the shared account built next was stopped after three review
  rounds (`refs/archive/2026-11-28/wip/o19-reachbuild`). Its successor, proofs on demand, is a question below.
- **2026-11-28, modular exits landed with a compile-work debt** (see "Debts"). Reason: no wrong result and no count
  increase; compile time is a debt, not a stop.
- **2026-11-28, sleeps by a change of construction.** One helper copies a whole request out of the program's memory
  before any field is checked, as Linux copies the structure first, in place of a fourth fix round. Reason: three
  rounds had found faults of one kind (which part of a request is readable).
- **2026-11-27, claims on a program's own functions.** A `const` or `pure` the program puts on its own function that
  calls a primitive is trusted as clang trusts it; claims on primitives and their direct calls are checked and those
  on calls through pointers removed. Reason: a rule over such functions would make the front ask what a function
  does, the question the handle design never asks; a false claim is undefined in GNU C natively too.

## Question 2 in full, as of 2026-11-29

HANDOFF question 2, "Rebuild the emitter's proofs to start on demand?", as it stood before the stop's
documents commit shortened it:

Proofs would start from a consumer that is reached (call planning, successor choice, loops, byte merges), with one
scheduler, one copy ledger reserved before a child request and an allowance per consumer. It would close the quadratic
literal-indirect summaries, calls behind false conditions, the discarded call's allowance refusal and guarded-write
folding across disjoint bytes; not the copy limit, the saved-decision limit, general in-place updates or full
ordinary-candidate emission. Size: about 1,500 to 2,500 changed lines in 18 files, migrated with `main` as a
comparator. A prototype of the call-planning part: 122 replay tests pass, 1,132 of 1,133 rows of proof-work counters
improve and none gets worse; literal-indirect lookups at 64, 256 and 1,024 sites fall from 2,144, 33,152 and 525,824
to 64, 256 and 1,024; median compile time 958 → 904 ms on a loaded host. The prototype of the control and loop part
did not finish. The advisor's view: not before milestone 1, which is now reached. It matters for SQLite in gates,
whose interpreter copy exceeds the copy limit this rebuild keeps. The design for SQLite in gates needs no rebuild for
its first three steps (copies made where execution reaches them, replay-proved address sets outside declared data, the
first count); its later step that does is the one with entry facts over all ordinary memory and indirect targets by
value (13, 6 and 65 candidates at the pager, cache and B-tree sites become one each). On SQLite's route two of the
rebuild's rules fail, the whole-frame reservation taken independently of the budget and the refusal of recursion even
at `B` = 0, since the limit is crossed and a recursive call refused only where execution reaches them. So a rebuild
would charge the cells execution reaches and start its ledger at that first step's copy on reach: one copy planner,
not two.
