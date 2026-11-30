# Records

These are dated records of measurements, testing passes, fixes and decisions, moved here unchanged from the old `HANDOFF.md` (2026-11-18, and the whole file of 2026-11-28 on 2026-11-29); they are not the current state. The current state, the decisions in force, the debts and the open questions are in `HANDOFF.md`.
Part one holds the measurement and testing records, newest first. Part two holds the history of decisions, plans and questions: "HANDOFF" and "below" in the text of these records mean the old file, whose sections are part two.
A record says what was run when it was run; read the commit it names before relying on a number.

# Part one: measurement and testing records

## The branches settled on 2026-11-30

The run of 2026-11-30 brought each branch left by the stop to landing or archived it. Branch commits were
cherry-picked onto `main` at `7a48e4b8` (`cargo test` 915/0/17, `front/test.sh` 608/0/64). Archived branches are
under `refs/archive/2026-11-30/wip/<name>` at the tips the stop left; work written after them is kept outside the
tree. A branch with a finding open after its last fix round was archived, not patched further (the advisor's
decision of the day; `o19-port4` by the advisor's ruling). Counts are passed/failed/ignored.

**Landed** by tip with the four checks; at `7c98c3b4`: `cargo test` 915/0/17, `front/test.sh` 609/0/64.
- `79dcfec5`, `a923c856` (from `wip/o19-rtnext`): rename onto an ancestor directory answered as Linux v7.0 does
  (the old name over the new `EINVAL`, the new over the old `ENOTEMPTY`, after the lookups and `EBUSY`, before the
  trailing-slash `ENOTDIR` and the type checks). The case `rename-ancestor` of `rt/musl/tests/efault-path.c` has 30
  rows, removes its names at its start and end (two runs in a row pass natively and on the device), stays on one
  mount and has two shared-name-prefix rows. Before, 7 of the 30 rows differed from Linux. A review and its
  re-check found nothing open; `rt/musl/test.py` passed on the job's tip.
- `c2e61b24`, `14ef0945`, `7c98c3b4` (from `wip/o19-tbudget`, `-tcaps`, `-ttime`), test files and scripts only:
  whole-run step limits in the harnesses counted (the reported sum run checks its executed steps and its configured
  budget separately; reversal at the original interruption and two more exact boundaries; the widest runtime
  allocation's five instructions counted); the configuration peaks of the Shor and in-place tests computed from
  fixture widths, periods and attempts, address-space limits from the storage each witness excludes, the
  partial-write limit from the full trace size; the two wall-clock deadlines of the manual `rt/musl/test-sigjmp.py`
  comparison removed (its device step budget and stdout and status comparison kept). Each kind was checked by a
  hand mutation of the code under test (a step check, a configuration-limit comparison, a CLI return value): each
  changed test failed. Kept bare where a derived limit would check less: a frozen helper's 100,000-step default, a
  512-byte file cap, a 32 MiB ceiling, a 100,000-step loop guard. A second reading after two fix rounds found
  nothing. Landed without the tolerances branch, which they do not depend on.

**Archived.**
- `o19-sqlg1` (`0c03b612`) and `o19-sqlscale` (`aead0007`), SQLite in gates step 1 and its scaling harness. The
  fix round fixed the audit's F1 to F5 and F7 to F9 (each confirmed by a run in the re-check), but its F6 rule, a
  function's proof credited once, made the emitter refuse a nonrecursive indirect call that `main` and the step
  before the fix compile and run to 7: a helper asked twice for a pointer, with 0 and with 1, loses its known
  target on the second proof, and the caller becomes a possible target of itself ("call_indirect: recursive call
  frames"). A refusal where `main` gives the result, after the only re-check: archived. Measured on the fixed
  step, not a result: every count table equal to `main`; SQLite 16 rows at clang `-O0` in a release build, 241 s, 7,385,630
  Toffolis per oracle, peak 1,223,999 qubits. The design note and the audit are kept; the step is redone.
- `o19-limemit` (`a20947a5`): the emitter's seventeen charge weights replaced by counts of cells visited and gates
  emitted (B9), B10 by the construction's own count, B5, B7 and B11 derived. Every count table equal to `main`
  (2,456, 45, 8 and 28 rows) and a nine-qubit test improved (376 to 184 Toffolis), but with the eight-input cap
  gone a newly eligible in-place modular plan replaces a one-bit circuit of 0 Toffolis and 0 scratch qubits by one
  of 196 Toffolis and 10 scratch (a 16-product register case). The fix round fixed the review's other findings (a
  refusal of wire space where `main` succeeds, work and memory spent before the allowance check, a comment);
  comparing every candidate's counts fixed that case and made another worse (scratch 18 to 62). A row worse than
  `main`: archived, the work kept as two patches.
- `o19-limtools` (`7ae82ea9`): bare limits outside the emitter (M1 computed constants at their width; B13 the
  simulator's counts in 64 bits; B12 a memory allowance for the OpenQASM and counting simulations; B16 the argument
  area at link; B21 to B27 the native stand-in sized by the host). The first review's three defects were fixed (the
  allowance checked before an allocation; `strtok_r` in the stand-in; the 32-bit column number bounded and stopped
  by name); a full review found three more (state over the allowance after a partial discard and inside a gate;
  state changed after a column-number stop). The fix round fixed the discard, the column-number stop and a test,
  but its re-check showed that a gate can still exceed a lowered allowance and return success, and that the fix's
  reservation for the next gate refuses a program whose only remaining quantum operation is a measurement, which
  `main` and the branch before the fix run to status 0 under the same 80 MiB process limit. Archived, kept as 13
  patches; M1, B13, B16, the `strtok_r` fix and the column bound passed review.
- `o19-port4` (`d106d015`): handle-form ports of the in-place updates, Grover over C predicates and the journal
  checks, and the coherent class restated in `docs/HANDLES.md` 11.1. Two fix rounds answered most of the review
  (the journal checks name each run, the Grover test traces gates and applies, the lookup checker requires its
  apply, the match table corrected). The last re-check still found three tests that check less than they claim (a
  repeated lookup run passes, a live-copy result is accepted without its witness, the Grover trace misses gates on
  a shorter search), row 4 of 11.1 stating that the phase lands on the input alone when a superposed output also
  acquires it, and an existing test changed against the rule. No finding is about a compiler result; the rounds were
  spent. Kept as 6 patches. The corrected match: 322 old tests; 70 with a handle equal (57 full, 13 partial); 252
  with none (157 class P, 76 class I, 19 downgraded from claimed equals), replacing the stop's 308, 75 and 233.
  Raised for the maintainer: HANDOFF question 12 (a warning while claim 12 is open).
- `o19-shapes` (`6dd135ee`), the held byte and the inferred control each beside an explicit-apply program, on
  `o19-port4`: run for its numbers only (HANDOFF question 8 has the table) and archived with them.
- `o19-ttol` (`947edbad`), test tolerances derived from one support module. After two fix rounds a second reading
  still found tolerances wider than their derivations (two uniform preparations allowing errors above the scaled
  Hadamard bound; values from one product counted as several products; Hadamards of later iterations counted at
  the first checkpoint of Grover; an extra fault in compiled code raising the fault-weight allowance). Archived,
  kept as a patch.
- Archived by the advisor before the run: `o19-consts` (`5632814c`, the constants table), `o19-limemitb`
  (`5efbb361`), `o19-portp-a` (`fb67e314`) and `o19-portp-c` (`bf16afd9`). The `wip/` branches whose work is on
  `main` are no longer on the remote, which holds `main` and no `wip/` branch.

## The stop of 2026-11-29: the branches left, their checks and findings

The maintainer stopped the run of 27 to 29 November at 13:41 UTC: no new work, land what is left with its review and
the four checks, then one documents commit. Every job brought its work to a clean point, pushed its `wip/` branch
and ended. One step landed after the stop, the runtime's flag bits (`20506bba`, `4fb745f7`), re-checked before
landing. The rest stays on the branches below, none landed. "Checks" are the four checks unless named; counts are
passed/failed/ignored.

**SQLite in gates.**
- `wip/o19-sqlg1` `0c03b612`, step 1 of the design note: copies made where execution reaches them when planning
  would cost more. The planner's count is the flat copy size, a memoised sum over the call graph; the activation
  route's count is at most `I`·`B` frames with a replay over `I` definite inputs, and the sum over ticks of `d`^t
  past eight input qubits; the smaller wins, and `COPY_WORK_LIMIT` is gone. The proofs' allowance is the copy plan's
  cells summed over every call site. A direct recursion has an unbounded planner count, so it takes the activation
  route and is refused only when reached. Checks on `7abc5c26`: `cargo test` 930/0/17, `front/test.sh` 606/0/64;
  2,456 emitter rows (and six new), 45 OR, 8 C and 18 milestone rows equal the base; emitter-suite time unchanged
  (median 113.2 s base, 112.4 s step). Review round 1, DO NOT MERGE: F1 blocker (global slot numbers wrap past 32
  bits across many large copies), F2 (an empty success condition still dispatches), F3 (the last tick's indirect
  copies exceed the bound), F4 (a saturated count ties a finite one), F5 (the eight-wire cutoff selects the routing
  formula, and neither formula is the specified bound on total frames), F6 (proof credit for signature matches never
  called), F7 (pins that do not check the budget fault), F8 (no SQLite count test; at `-O0` the first apply compiled
  on the activation route with 3,031 ticks and the run reached its 2,700 s limit), F9 minor (direct recursion at
  `B` = 0 now a budget fault where the accepted table keeps the refusal). Fixes for F1 to F4, F6 and F7 are written
  with a regression test each and do not build yet (two type errors); they are kept outside the tree. Next: build
  them, the emitter suite and every count table (the F6 rule must keep the "multiple indirect targets" row at 80
  operations and 20 Toffolis), the four checks, a fix commit after `0c03b612`; F5 and F9 to the advisor; F8 needs a
  heavy test in `front/tests`.
- `wip/o19-sqlscale` `aead0007` (on step 1, before the audit's fixes): `crates/emit/tests/sqlite_scale.rs`, the
  pinned SQLite 3.54.1 at clang `-O0`, each apply's budget measured directly, gates counted with fault-free
  measurement bits. 16 rows: `B` = 5,718 over six applies, 7,383,678 Toffolis per oracle, peak 1,223,561 qubits,
  330.9 s of gate compilation in a debug build. 64 rows: `B` = 5,788 over 12 applies, counting interrupted. 512:
  not run. Next: the release-build run, the four checks, and the rows again on the reviewed step 1.

**Numeric limits** (the maintainer's rule of 2026-11-29). The inventory at `41b8a492` found in the tools 22
definitions, 7 derived values and 27 bare limits (5 refuse, 2 more in part, 11 fall back with a worse count, 8 fault
or stop, 3 change nothing; 4 leave with the old layer); a second reading added the front's 64-bit cap on computed
constants (M1), and a third search the linker's 16-round retry and the CLI's 64-bit entry-argument ceiling. In the
tests: 143 tolerance lines, mostly bare; 66 whole-run step budgets, mostly bare guards; 7 configuration caps (3
derived); 4 address-space caps; 3 timeouts; 65 coverage counts (not limits, the advisor's decision).
- `wip/o19-consts` `5632814c`: `docs/CONSTANTS.md` (40 definitions, 16 derived, 39 bare, each bare row with its
  route) and two checks in `scripts/checks.py`: every named numeric constant of the tools' sources has a row, and
  the bare rows only shrink against the merge base. `cargo test` 915/0/17, `scripts/checks.py` and its 40 tests pass;
  clippy, fmt and `front/test.sh` not run on the tip. Three review rounds; the third, MERGE AFTER FIXES: S1 two
  constants of one name in one file share a row; S2 whitespace inside quoted values is collapsed, so a changed
  Python limit passes and an accurate Rust row fails; S3 a comment opener inside a C++ string hides the constants
  after it; S4 arithmetic type aliases, string sizes and Python assignments under a module-level condition are
  skipped silently; S5 a reviewer's row for a computed constant is rejected; S6 a bitwise OR in a bare initializer
  splits the row; S7 a `const` integer return type reads as a missing constant. The round limit is reached, so the
  next step is a new one with these fixes and its review.
- `wip/o19-limtools` `af45f464..7ae82ea9`: M1 (a computed constant at its own width up to 128 bits); B13 (the
  simulator's qubit counts in 64 bits); B12 (`--memory-allowance`, the configuration limit from the columns stored,
  by default the least of the address-space limit, the cgroup's memory limit and the host's memory); B16 (the
  argument area computed at link unless `--argument-bytes`); B21 to B27 (the stand-in's state, blocks and stacks
  sized by the host or cited). 17 of 28 bare rows left by its count. Checks on `7abc5c26`: `cargo test` 924/0/17,
  `front/test.sh` 607/0/64, all three clippy runs and fmt; `rt/musl/test.py` not run. Review (unfinished): R1 an
  allocation can grow a stored configuration past the allowance and still write an OpenQASM trace (a 96-byte
  allowance, 1,024 qubits, status 0); R2 the stand-in's first allocation uses the caller's `strtok` state (the next
  token is lost); a 32-bit column identifier is left in the register and wire paths. M1, B13 and B16 passed source
  review. Next: both fixes with tests, the musl suite, a full review.
- `wip/o19-limemit` `a20947a5`, work in progress, checks not run: B9's seventeen charge weights replaced by cell
  counts under one unit written in `docs/DESIGN.md` ("one cell visited or one gate emitted"); B10's gate bound by
  the construction's own count (equal to the emitted gates on 45 plans); B5 and B7 derived from the allowances; B11
  derived from the loop's shape. B6 and B8 unchanged: measured, the saved-decision width analysis costs more than the
  emission it would replace in most cases (5.7 to 6.4 times on the OR countdown, 23.5 at nine input qubits, 1.15 to
  24 on a copied-call loop below `B` = 26, 1.5 to 128 on Collatz at small remaining budgets; 0.13 to 0.36 at long
  ones), so "a proof spends at most the replaced emission" would make rows worse (HANDOFF question 11). Next: pin
  the nine-qubit test against the base, the count tables, timing, the four checks.
- `wip/o19-limemitb` `5efbb361` (on step 1), work in progress: B3 and B4 by packed address replay, an allowance of
  two visits per compatible start in bounds, and selection over all private memory. 2,459 of 2,462 baseline rows
  equal; three enumerate four uniform addresses with gates, Toffolis, scratch and peak unchanged. Next: the dispatch
  interface shared with step 1, then the checks.
- Test harnesses, each with default `cargo test` 915/0/17 and the tree guards passing, the rest unfinished:
  `wip/o19-ttol` `947edbad` (75 bare tolerance rows in 39 test files derived from one support module; 68 deferred:
  48 in files of the budget job, 6 of the caps job, 14 in frozen tests); `wip/o19-tbudget` `ec1707be` (whole-run
  guards removed or derived, the measured mid-run cuts kept; `front/test.sh` stopped at 292/0/36); `wip/o19-tcaps`
  `bc5fcb58` (configuration and address caps derived; its claims overlap the budget job's); `wip/o19-ttime`
  `64493b52` (the two deadlines of `rt/musl/test-sigjmp.py` removed, the script being run by hand; `front/test.sh`
  stopped at 358/0/43). Next for each: the remaining checks and its hand mutations, then a review.

**The runtime.** `wip/o19-rtnext` `a45a4cf3`: step 2, rename onto an ancestor directory answered `ENOTEMPTY` as Linux
does. Its own case leaves a directory behind, so a second run fails (the defect step 1's fix removed from its own
test). Next: remove the directory at the case's start and end, two native runs in a row, the full checks and
`rt/musl/test.py`.

**Replacements for the old layer's removal.**
- `wip/o19-port4` `bee99f75..d106d015`: the independent journal check replays an apply to a block; the in-place
  updates and Grover over C predicates in handle form; the journal content of every handle-form program that
  applies; `docs/HANDLES.md` 11.1 restates the nine shapes of the coherent class, each with its handle test, proved
  under the claims' premises with claim 12 open. 308 old tests matched one by one: 75 with a handle equal, 233
  without. Checks on `7abc5c26`: `cargo test` 916/0/17, `front/test.sh` 627/0/66. Review, MERGE AFTER FIXES: R1 of
  the 233, 157 test an observable property (class P) and 76 the inference (class I); R2 the journal ports dropped
  their workload counts and omit a Grover search; R3 the Grover test does not check which predicate is applied; R4
  the independent lookup checker passes with no apply; R5 some claimed equals exercise other operations; R6 to R9
  rows of section 11.1 claim more than the claims give (claim 12, the kickback phase, conditions at release, the
  stored value); R10 an expected value computed by the code under test; R11 and R12 minor. Half the fix round is
  written outside the tree. Next: the fix round, then the review's re-check.
- `wip/o19-portp-a` `fb67e314` (61 class-P ports: 36 of coherence regressions, 25 of sealed operations) and
  `wip/o19-portp-c` `bf16afd9` (32): drafts never run. `wip/o19-portp-b` is at `b981696a`: its 64 drafts are kept
  outside the tree because they do not build yet. Next: build, run each against its old assertion, hand mutations,
  the four checks.
- `wip/o19-shapes` `6dd135ee` (on port4): the two forms without a handle equal, a held byte and an inferred control,
  each paired with an explicit-apply program at `-O0` and `-O2`; the table of steps, Toffolis, scratch and peak is
  not filled. Next: run it, then `docs/HANDLES.md` 11.2 and HANDOFF question 8.

**Saved decisions over the private block.** Three prototypes on `7abc5c26`, kept outside the repository, take the
handle-form Collatz from the step machine to saved decisions. All three reach, at `-O0` (`B` = 1,153) and `-O2` (`B` = 1,151),
20,252 Toffolis, scratch 15,306 and peak 15,327, the old register form's counts, against 150,974 and 145,304
Toffolis and peaks of 62,193 and 60,879 today; the first also its 127 saved decisions, 14,152 one-qubit and 36,875
two-qubit gates and depth 7,001. The first carries the block's bytes between loop decisions as known memory and passed every
distinct budget at both levels (250 per level, all 256 inputs against direct evaluation) and every count table
(2,456 emitter, 45 OR, 8 C rows and the milestone checks). The second promotes the block's fields at definite
addresses to registers; its tables were not checked. The third proves the bytes each fixed-charge route reads and
writes; 2,527 rows, its budget sweep interrupted. Next: a reviewed emitter step from the first.

**`wip/` branches whose work is on `main`.** `d17`, `device`, `docs`, `dropped`, `indirect`, `libcc`, `lint`,
`mrows`, `o2step`, `port1` to `port3`, `refforms`, `rtdebts`, `sqlfront`, `translate`, `tstcif`, `tstd17`,
`tsthermetic`, `tstmutants`, `tstruler` and `unitmark` (each `wip/o19-<name>`): every commit is on `main` by its
patch or by its subject; kept as the stop ordered.

## Classified instructions sealed for LLVM's passes (2026-11-19)
`docs/DESIGN.md`, "What LLVM's passes may not change". Measured on the commit that introduced it, on top of
`83dea21`, against the front of `83dea21` (its front sources are those of `814b6bf`). Inputs `prep n column` of
`entry`, flags of the project (`-O0 -Xclang -disable-O0-optnone`).

| Program | Native C | Before | After |
|---|---|---|---|
| a held read under `q &&` before a gate loop | 65,536 | `qubit_memory_access` | 65,536 |
| a held read whose result controls a gate loop | 65,536 | `qubit_memory_access` | 65,536 |
| a held read after a gate loop under the same qubit | 65,536 | `qubit_memory_access` | 65,536 |
| a held read guarding one gate | 65,536 | `qubit_memory_access` | 65,536 |
| `if (n) return n * held[0]` with `held[0]` holding qubits, `n = 0` | 1 | `qubit_memory_access` | 1 |
| two applied calls, one argument dropped by the optimiser | 19 | 3 | 19 |
| `f(q)` or `f(2)` chosen by an ordinary condition at the function's entry | 115 | 3 | refused by name |
| a held read under `q &&` that also prepares a gate loop's control | 65,536 | `qubit_memory_access` | refused by name (gate loop) |
| a qubit-dependent store and a store of 2 chosen by an ordinary condition | 2 | `qubit_memory_access` | `qubit_memory_access` (exchange placement) |

Tests: `front/tests/tests/sealed_operations.rs`, the un-ignored `both_qubit_dependent_calls_undo_their_writes`,
`removed_argument_keeps_the_call_applied` and `qubit_guard_short_circuits_the_global_load`. Over the whole front
suite no sealed instruction was removed or copied (the front would have refused it by name). Without
`noduplicate` on the sealed declarations, loop rotation copied a store that depends on a qubit in one generated
program (seed `0x87196caa251d0f43`, case 194, `--taint-all`); the attribute was decided on 2026-11-19 (it also
keeps a function with a sealed call from being inlined into several callers).

**SQLite stage 4** (`sqlite_applied.rs`, which prints these counts): 8 queries on 8 rows equal native, memory
unchanged, before and after. Control steps per query 989,201 before, 989,010 after. Applied steps, summed over
configurations, before and after: arith 41,735 and 41,711; like_name 49,937 and 49,977; like_note 71,759 and
71,919; scan 111,085, int_eq 38,009, text_order 43,213, two_where 43,308, range_agg 116,112 unchanged; in all
515,158 and 515,334 (+176, +0.03 %).

**Randomised differential**, 400 cases per seed (`BENNETT_RANDOM_CASES=400`, `long_randomized_differential`),
accepted and declined, no failure in any run:

| Seed | Before | After |
|---|---|---|
| `0x87196caa251d0f43` | 383 / 17 | 380 / 20 |
| `0x0b7e11a5d1ff0007` | 382 / 18 | 384 / 16 |

The first seed's three new refusals (cases 84, 260 and 398) are "an update of qubit variable holding ... which
neither XORs into it nor becomes straight-line code": a store into held bytes followed by an overwrite under a
qubit-dependent condition, which the optimiser merged into one store before and keeps as two now. The second
seed's two programs refused before with that message are accepted now and agree with native C.

## Code under a qubit: merged stores and updates in loops (2026-11-18)
**A store merged at a join (step 1).** Witness `merged_held_store_can_use_the_value_before_the_exchange`
(`front/tests/tests/qubit_differential.rs`), refused on the code before this step in all three modes, seen.
Cause, read in the IR after outlining: the region `if (!q) ... else { a ^= q; b += q; }` stores into `b`, so
`b` is held before it; LLVM merged the two stores to `a` into one store at the join, after the region, of a
value the region selects. The region is outlined into a function that loads the global `a` itself. The merged
store then starts the span of `a` just before it, after the region, and the control program applies the
outlined function where its value is stored, after the exchange that moved `a`'s bytes into its shadow: the
check that the memory a call reads is unchanged between the call and that point refused it, rightly, since the
applied function would then have read bytes holding qubits. Fix (`front/src/Outline.cpp`, `outlineAround`): an
outlined region reads `a` before the region and passes in its value because LLVM's
`isSafeToLoadUnconditionally` permits the read on every path and the front establishes that the bytes of `a`
are ordinary there. A companion test, `merged_held_store_read_by_a_helper_after_the_exchange_is_refused`,
puts the read of `a` in a helper the region calls and checks the named refusal in all three modes.
Documents: `docs/DESIGN.md`, "From C to a device program" (conditional jumps, joins and loops; the sentence
there that such code may not write memory was out of date), "Code under a qubit", "Applied calls".

When the front cannot establish that a fixed-address load reads ordinary bytes before the region, the load
stays in the applied function. The proof in `HeldBytes.h` checks globals for earlier exchanges and for stores
or quantum calls that may touch the same memory. It leaves other addresses and uncertain cases inside the
applied function. In accepted code, a read of bytes left holding qubits by an earlier call faults
`qubit_memory_access` inside the `apply` for each definite argument value that reaches it.

Capped run (`BENNETT_RANDOM_CASES=400`, seed `0x87196caa251d0f43`, `slot.sh heavy`), the same 400 cases on the
front before and after the step: accepted 330 → 332, declined 70 → 68, compared 2,164 → 2,172, wrong 0 → 0,
failures 1 → 0 (the one failure before was this refusal, which the recipe counts). Declines of "reads memory
that may change before its result is used" 2 → 0; of the update in a loop under a qubit-dependent value whose
old value would have to be kept 45 → 45.

**A nonzero release in a program marked clean.** The 15-minute run on `8cbccd1` (seed `0x87196caa251d0f43`,
index 3960, O0) found one: two regions under `q & 2` and `q & 5`, the first writing `cell0` (a loop of XORs) and
`cell1` (`^=`), the second XORing into both by values that do not read them; for the definite input 5 one
register of 8 qubits was released nonzero, with the warning that an overwrite of `cell1` keeps its old value, in
all three modes (seen). The generator's marking is right (DESIGN's accumulation rule), so the front was wrong.
Cause: LLVM forwarded the first region's value of `cell1` (a value selected at its join) to the second region's
read, so the second region writes `cell1 = c ? e ^ P : cell1` with `P` that value, not a load of `cell1`; that is
an overwrite whose old value must be cleared. It could have been, by computing it again: after the first region
`cell1` holds its known start XOR its field of the region's result. But the first region had two results, which
go through a shared fresh register and CNOTs, and after the CNOTs the front recorded `cell1`'s value as unknown;
with one result, XORed straight into the variable, the same value was already recorded. Fix
(`front/src/RegionResults.cpp`, `front/src/Taint.h`): after the pair of `apply`s around a shared register, each
variable whose start was known is recorded as holding start XOR its field (`bennett.holds`, a record for the
analysis that emits no code), so the later overwrite clears the old value by computing it again and keeps
nothing. Test: `later_region_xors_into_a_forwarded_merged_store` (the generated program as it was; one nonzero
release before the fix, none after, values equal to native C, in all three modes). The replay of index 3960
passes, its state check included. Capped run after the fix (400 cases, the same seed): accepted 332, declined
68, compared 2,172, failed 0, as before it (this case lies beyond the first 400).

**An update in a loop under a qubit-dependent value, old value known or recomputable (step 2).** Before, a
variable that code under a qubit with a loop read and overwrote, whose value before the code was neither known
nor only XORed into, was refused ("... which the loop does more with than XOR into it (its old value would have
to be kept: not built yet)"); the randomised test declined about 800 programs a seed with it. Now such a
variable is *exchanged* (`front/src/RegionResults.cpp`, `front/src/Control.cpp`, `exchangedStores`): the one
applied function of the code takes its old value as an argument and returns its final value in a word of its
own; the control program applies every exchanged variable's final value into a fresh register while all old
values are still in place (the code's other results first), exchanges each register with its variable by
CNOTs, and clears each register by the old value where it was known or by computing it again where it is a
value computed from registers unchanged since and not of the group (`recomputable`, the clearing the stores
under a qubit already use). The code's loops run inside the applied function under its one budget: one run of
the whole code per exchanged variable. Where the old value is neither, the front refuses by name with the
route (step 3). A second shape the tests met: LLVM keeps a loop's variables in registers through the loop and
stores them after it, so the loop writes nothing and a store after it may read a variable stored just before;
that read was refused ("... is used after the variable changed"), and is now computed again from registers
unchanged since (`ControlWriter::xorInto`, only when a read is stale). Tests (`qubit_differential.rs`,
`loop_overwrite_*`): an old value stored before the loop, returned by an applied call, written by earlier code
under a qubit (two exchanged variables beside an accumulator, so the group and its order are exercised), and
the promoted form; values equal to native C for every value of a three-qubit register in all three modes,
nothing released that is not 0, the state before measurement equal to the prediction (a Z on one qubit);
refused by name after a gate on the variable. Each failed on the code before (refused: four with the old
message, the promoted form with "used after the variable changed"). Documents: `docs/DESIGN.md`, "Code under a
qubit" (exchanged variables) and "Overwrites that keep the old value".

Capped run (400 cases, seed `0x87196caa251d0f43`): accepted 332 → 370, declined 68 → 30, compared 2,172 →
2,392, failed 0 → 0. Declines of the loop update 45 → 6, all now the case whose old value is neither known nor
computable again (step 3).

**A later overwrite of an exchanged value (found by the capped run of step 3 on the second seed, a defect of
step 2).** Generated case 253 of seed `0x0b7e11a5d1ff0007` (O2), refused before step 2, was accepted by it with
one register of 32 qubits released nonzero in a program marked clean: the first region exchanges `cell0`, whose
old value (`17 * q + 3`, stored before) it clears by computing it again, so `cell0` then holds the region's
final value, a function of that old value; LLVM forwards it to a second region that overwrites `cell0` (the
shape of the fix above), and clearing it there needs the old value computed again as well. `recomputable`
refused a computation that reads its own target's earlier value, although `collect` (with `knownLoads`), which
builds the clearing, computes such a read again from the value recorded for it. Fix (`front/src/Control.cpp`):
`recomputable` accepts a read whose variable has changed, or is the target, when the value recorded there can be
computed again in turn (guarded against cycles). Test: `later_region_overwrites_an_exchanged_value` (the
generated program; one nonzero release before, none after, values equal to native C, all three modes).

**The retained case (step 3).** Where an exchanged variable's old value is neither known nor computable again
(the variable was changed by a gate, or its old value was computed from a register that has changed since),
its fresh register is released as it is by `qfree`, the partial trace (the maintainer's decision to accept an
overwrite that cannot be erased and warn), with the warning naming the variable, the qubits kept each time the
store runs (one register of the variable's width, per executed overwrite) and the sentence that if the applied
function faults for some argument values, interference between those values and the rest can be lost when the
fault register is released. In one group some registers are cleared and others kept. Nothing about the loop
changes: the code is still one applied function under one budget. Tests (`qubit_differential.rs`,
`loop_overwrite_*keeps*`, each refused on the code of step 2): after a gate on the variable, all old values
different, equal in pairs, and one variable kept beside one cleared in the same loop; values equal to native C
for every value of a three-qubit register in all three modes, the warning and its count, exactly one release
that is not 0, of the variable's width, and the reduced state of the kept registers equal to the prediction
(coherence exactly between the values whose old values are equal, the preparation's phases included).
`region_whole.rs`'s refusal test of this shape is now `..._keeps_the_old_value` (old value 4 for every value of
`x`: nothing lost, one release of 8 qubits). Documents: `docs/DESIGN.md`, "Code under a qubit" no longer names
the case refused. Capped runs (400 cases each): seed `0x87196caa251d0f43` accepted 376, declined 24, compared
2,436, failed 0; seed `0x0b7e11a5d1ff0007` accepted 374, declined 26, compared 2,364, failed 0; no decline of
an update in a loop in either (the 6 left after step 2 on the first seed were recomputable, accepted since the
fix above).

Debts of these steps: each exchanged variable costs one run of the whole code (and one computation of its old
value to clear it), where one fresh register for all of them would cost one (route: one register of all
exchanged fields while they fit in 64 bits, each cleared by its old value shifted into its field); the
retained-state comparison of the randomised test (`qubit_differential/state.rs`) covers measured registers, not
bytes measured at an address, so the retained tests measure locals (route: count the cells' columns as outputs
there); a value LLVM forwards from one piece of code under a qubit to a later one is recomputed by the later
`apply` (the existing debt in DESIGN, "Code under a qubit"); a fixed-address read is made before the region only
for fixed offsets in globals whose bytes the front shows are ordinary there, so a merged store reading other
memory is still refused (route: the same proof for frames and heap objects).

**A read moved before the region of bytes that hold qubits (found by the testing pass `0e87e53`).** Witness
`held_pass::untaken_read_of_bytes_an_earlier_call_left_holding_qubits`: step 1 moved a load of a global before
the region on LLVM's address safety alone, but an earlier call had left the global's byte holding qubits, so the
moved load was the fault `qubit_memory_access` on every run although no prepared value reaches the read (all
three modes; the program agreed with native C with step 1's `Outline.cpp` replaced by the one before it). Fix
`58d6e4b` (`HeldBytes.h`, `keepOrdinaryLoads`): the load is moved only when the front shows the bytes are
ordinary there (described above); otherwise it stays in the applied function, where a read of held bytes faults
for the argument values that reach it only (a second test: 2 of 4 configurations). The witness passes in all
three modes with its state check.

## Randomised differential runs (2026-11-18)

The test `front/tests/tests/qubit_differential.rs` (generator in `qubit_differential/generator.rs`) writes small
seeded C programs in the class the front accepts and compares the device's result with native C for every
definite value of the prepared register and every result packet, at O0, O2 and with `--taint-all`. `663f78d`
added recipes for gate loops under a qubit-dependent condition with ordinary trip counts, calls with
qubit-dependent arguments to a function that writes memory the caller reads later (the front's warning
checked), calls that write memory under a qubit-dependent condition (the named refusal checked), results of
120 and 152 bits in four objects, an object written in two regions or before and inside one, the overwrite that
keeps its old value (its warning and exactly one nonzero release of that many qubits checked), and bytes measured
by the program and then used as ordinary memory. `8cbccd1` added the comparison of the quantum state before
measurement (`qubit_differential/state.rs`): each measurement of a second, validated copy of the program is
replaced by an exchange into a fresh register, and for every program marked clean the amplitudes must equal
2^(-k/2) times the preparation's phase at |v>|native result for v> for each of the 2^k definite values v, with
every other qubit 0 (tolerance 1e-12); recipes add a Z or S after the Hadamard gates, undo the preparation after
a clean computation (the register must return to 0 with certainty), and compare the reduced state of the
retained case (partial trace over the released qubits) with the prediction: coherence exactly between the
values whose old values are equal. `e4a1104` added eight recipes for updates in loops under a qubit-dependent
value (old value known, computable again, or kept). It still leaves out independent quantum inputs, large loop
counts, uncertain aliasing, variable offsets, memory copies and calls to outside code.
The default run takes a few seconds; the 15-minute run is ignored:

```sh
BENNETT_RANDOM_SEED=0x87196caa251d0f43 \
  cargo test -p bennett-front-tests --test qubit_differential long_randomized_differential -- --ignored --exact --nocapture
```

A run is clean when it shows no wrong result, no run-time error in an accepted program, no nonzero release
in a program marked clean and, since `8cbccd1`, no state that differs from the prediction. Runs of 15 minutes each on a shared machine (counts differ with load):

| Front | Generator | Seed | Generated | Accepted | Declined | Compared | Wrong | Refused where expected to lower |
|---|---|---|---:|---:|---:|---:|---:|---:|
| `cb4c315` | `18c1973` | `0x87196caa251d0f43` | 7,235 | 4,892 | 2,343 | 32,136 | 21 | (not checked) |
| `49e747f` | `18c1973` | `0x87196caa251d0f43` | 6,616 | 4,459 | 2,157 | 29,344 | 0 | (not checked) |
| `30b3149` | `18c1973` | `0x87196caa251d0f43` | 6,781 | 5,050 | 1,731 | 33,316 | 0 | (not checked) |
| `30b3149` | `18c1973` | `0x0b7e11a5d1ff0007` | 6,813 | 5,064 | 1,749 | 32,968 | 0 | (not checked) |
| `663f78d` | `663f78d` | `0x87196caa251d0f43` | 6,575 | 5,234 | 1,341 | 34,376 | 0 | 29 |
| `663f78d` | `663f78d` | `0x0b7e11a5d1ff0007` | 6,578 | 5,243 | 1,335 | 34,276 | 0 | 28 |

The widened generator makes its ignored long run fail on the last column, which counts refusals, not wrong
results.

With the state comparison (`8cbccd1`) and then the loop recipes (`e4a1104`); "State" counts state checks (of
them, with a phase in the preparation / returned to 0 / retained case), "Failed" every failure of any kind:

| Front | Generator | Seed | Generated | Accepted | Declined | Compared | State (phase / to 0 / retained) | Failed |
|---|---|---|---:|---:|---:|---:|---:|---:|
| `8cbccd1` | `8cbccd1` | `0x87196caa251d0f43` | 4,829 | 4,064 | 765 | 26,232 | 3,668 (801 / 267 / 535) | 20 |
| `8cbccd1` | `8cbccd1` | `0x0b7e11a5d1ff0007` | 5,230 | 4,423 | 807 | 28,320 | 4,016 (867 / 289 / 580) | 19 |
| `f1686e6` | `8cbccd1` | `0x87196caa251d0f43` | 5,764 | 4,880 | 884 | 31,344 | 4,417 (954 / 318 / 638) | 0 |
| `f1686e6` | `8cbccd1` | `0x0b7e11a5d1ff0007` | 4,690 | 4,001 | 689 | 25,696 | 3,611 (777 / 259 / 520) | 0 |
| `e4a1104` | `e4a1104` | `0x87196caa251d0f43` | 7,261 | 6,972 | 289 | 43,924 | 6,120 (2,101 / 279 / 837) | 0 |
| `e4a1104` | `e4a1104` | `0x0b7e11a5d1ff0007` | 7,832 | 7,515 | 317 | 47,168 | 6,639 (2,239 / 300 / 902) | 0 |
| `58d6e4b` | `e4a1104` | `0x87196caa251d0f43` | 8,297 | 7,965 | 332 | 50,056 | 6,999 (2,411 / 318 / 956) | 0 |
| `58d6e4b` | `e4a1104` | `0x0b7e11a5d1ff0007` | 8,620 | 8,267 | 353 | 51,948 | 7,305 (2,462 / 330 / 992) | 0 |

On `8cbccd1` the failures were the merged-store refusal (19 and 17) and three nonzero releases in programs
marked clean, one cause (fixed in `f1686e6`). On `e4a1104` and `58d6e4b` the loop recipes' programs were all
accepted (2,232 and 2,400; 2,544 and 2,640), each with its state check, and none declined. No run found a wrong
result, a run-time error or a state different from the prediction.

The shape behind the last column (refused where the rules accept it), witness
`merged_held_store_can_use_the_value_before_the_exchange`: `if (!q) a = 5; else { a ^= q; b += q; }` with `a`
and `b` globals. All 57 refusals counted there carried the message "a call that depends on a qubit and reads
memory that may change before its result is used" and came from the recipe that writes an object in two
regions. Accepted since; cause and fix in "Code under a qubit: merged stores and updates in loops
(2026-11-18)".

Debts, as a measure of what the front does not accept yet (declines in the run on `663f78d`, seed
`0x87196caa251d0f43`, then `0x0b7e11a5d1ff0007`; messages grouped over object, width and offset; most of the
second line is the generator's recipe that expects this refusal; the run on `58d6e4b` below):

| Decline (each begins `not handled yet:`) | Count |
|---|---:|
| an update of a qubit variable in a loop under a qubit-dependent condition, whose value before the loop is not known and which the loop does more with than XOR into it | 809, 795 |
| a call that may write memory, controlled by a value that depends on a qubit (a call that fills memory named at the call) | 470, 470 |
| a call that depends on a qubit and reads memory that may change before its result is used (the shape above included) | 42, 45 |
| an update of a qubit variable under a qubit-dependent condition that neither XORs into it nor becomes straight-line code | 18, 22 |
| a call that depends on a qubit, whose result is not used, to a function that may write memory | 2, 2 |
| an access through a pointer that may reach bytes while they hold qubits | 0, 1 |

In the run on `58d6e4b` (same grouping): a call that may write memory under a qubit-dependent condition 320,
333; an update under a qubit-dependent condition that neither XORs into the variable nor becomes straight-line
code 11, 18; a call whose result is not used to a function that may write memory 1, 1; an access through a
pointer that may reach held bytes 0, 1; an update in a loop 0, 0; a call reading memory that may change 0, 0.

The first row and the shape of the third are accepted since ("Code under a qubit: merged stores and updates in
loops (2026-11-18)"); the routes of the others are in `docs/DESIGN.md` ("Code under a qubit", "Applied calls",
"Memory written under a qubit") and in "Fixes after the randomised differential test (2026-11-18)".

## Fixes after the randomised differential test (2026-11-18)

The randomised differential test `front/tests/tests/qubit_differential.rs` (`18c1973`: seeded short C programs in
the accepted class, compared with native C for every definite value of the register, at O0, O2 and with
`--taint-all`) found 21 wrong results in accepted programs in a 15-minute run on `cb4c315`, all of one cause, and
left five ignored witnesses. Each was reproduced on the code before these fixes and each runs now in all three
modes. Documents: `docs/DESIGN.md`, "Code under a qubit" and "Applied calls".

- **A value selected where control flow joins was lost when code under a qubit was applied whole** (`if (q & 2)
  a = 2; if (q & 1) a += q;` gave 3 for `q = 1`, C 1; `if (!q) { a = 2; b += 3; } if (q) a = 4;` gave 2 for
  `q = 1`, C 4). Cause, in plain words: after the code's writes become one applied function, the front deletes
  what is left of the code unless a value it computes is used later; it looked only at values computed by
  instructions inside the code. A join where the code ends (an LLVM phi of the block after it) that selects by
  the edge the code left on, of constants or of values from before the code, is decided by the path the code
  took, but no instruction of the code computes it; the code was deleted and the join kept one of its incoming
  values for every input. Fix (`front/src/RegionResults.cpp`, `RegionWhole::removeStores`): such a join keeps
  the code's control flow, which is then outlined as any code whose value later code uses, the join a result
  of that function; a store LLVM moved to the join is then an ordinary store of that value. Tests: the two
  witnesses, now in all three modes, and `join_selects_the_value_of_the_path_taken` (constants, values from
  before the code, a merged store, a three-way join); three of its four shapes give wrong values on the old code.
- **A helper whose only memory is its own stack was refused as reading memory that may change, and as a second
  call that may write memory.** Cause: the checks asked whether the callee accesses memory at all, wider than
  the rule (the memory the call reads must be unchanged; two calls in one computation must not see each other's
  writes). Fix (`front/src/Aliasing.cpp`, `reachesOutsideFrames`; `front/src/Control.cpp`): a call reads and
  writes only memory its callees may reach outside their own frames; a local variable of a callee, written
  directly or by a helper it calls through a pointer, is none. A callee local whose address escapes still counts.
  Tests: the two witnesses, and `nested_private_frames_and_an_escaped_local` (the nested case is refused on the
  old code).
- **A call whose unused result LLVM removed got the generic message** ("used by ordinary code (measure it
  first)"). Cause: a call returning nothing has no value that depends on a qubit, so it reached the check for
  ordinary uses of its arguments. Fix (`front/src/Control.cpp`): such a call to an ordinary function that passes
  nothing by address gets the message for a call whose result is not used (one with a pointer argument may
  return its result through memory, `front/src/Abi.h`, and keeps the message it had).

Commits: `49e747f` (the join), `59644f6` (the helper's frame and the message).

Capped run of the long test after the fixes (`BENNETT_RANDOM_CASES=1600`, seed `0x87196caa251d0f43`, which covers
indices 697, 885, 905, 967, 1288 and 1550 of the 21): generated 1,600, accepted 1,196, declined 404, compared
8,084, wrong 0 (with the first fix alone: accepted 1,084, compared 7,296, wrong 0). The full 15-minute run
follows on `main`.

Debts: a join the code leaves for later code is computed again by a copy of the code in the `apply` that uses it
(the existing debt in DESIGN, "Code under a qubit", whose route covers it); the refusal of an unused call whose
callee writes only its own frame stays (applied, it would do nothing, as natively nothing observes those writes;
accepting it is a widening, not taken); a call that does read memory outside its frames is still refused when
any write may come between it and its use, whether or not the write can reach what it reads (route: compare the
call's reach (`Aliasing`) with each intervening write's). In the capped run 8 programs were still refused with
"reads memory that may change before its result is used"; in those looked at the call is an outlined region of
code under a qubit that reads global variables, not a helper: such a region now makes those reads where it is
("Code under a qubit: merged stores and updates in loops (2026-11-18)").

## Fixes after the last testing pass over held memory (2026-11-18)

The independent testing pass over the fixes above and rule A at memory as a whole (`d11c934`) left three ignored
witnesses in `front/tests/tests/held_regions_independent.rs`; each was reproduced, each fails on the code before
these fixes, and each passes now at O0, O2 and with `--taint-all` (the first runs with C's value, the other two
are refused by name, which their witnesses accept). Documents: `docs/DESIGN.md`, "Memory written under a qubit";
`docs/MARKERS.md`; `front/src/HeldBytes.h`, `front/src/Aliasing.h`.

- **An earlier straight store and a later region writing the same byte gave the earlier value** (C: `a = 5` then
  `if (r) { a = 7; b = 9; }` gives 7; the device gave 5). Cause: the region's writes were held first, and the
  straight store, held afterwards, opened a second shadow of the same byte whose span took the first shadow's
  start as an ordinary access; both shadows were exchanged into the byte at the end. Fix
  (`front/src/Outline.cpp`, `HeldBytes.cpp`): a store of a qubit-dependent value that runs before the first code
  under a qubit on every path and is in no loop (no qubit can control it) is held first, so the region's write is
  an access to the same shadow; and a span that meets another shadow's exchange of bytes it may hold, while they
  hold qubits, is refused by name with the route (one shadow from the earliest write). Tests in
  `memory_held.rs`: three shapes of earlier store and later region (C's values, nothing kept), and the order the
  front cannot give one shadow (an earlier store under an ordinary condition), refused; on the old code it gave
  wrong values.
- **A callee measuring a held global read the cleared byte** (0 for 5). Cause: the summary of what a function
  touches left out every marker call, `bennett_measure_bytes` included, which reads the memory it measures. Fix
  (`front/src/Aliasing.cpp`): that marker reaches the objects its address may point into, so the call is refused by
  name, asking for the measurement in the caller. Test: a measuring callee two calls down, refused (accepted and
  wrong on the old code); callees measuring another global, or the bytes after the caller measured them, still run.
- **A callee reading a saved copy of a `restrict` argument faulted `qubit_memory_access`.** Cause: a `restrict`
  argument was taken never to share bytes with a pointer the front cannot follow, even when a copy of its address
  escaped; a pointer loaded from where that copy was stored is based on the argument, and C allows it to reach the
  bytes. Fix: such a pointer may reach the argument's bytes exactly when its address escapes. Test: the copy read
  back in the same function, refused (accepted and faulting on the old code).

Debts found by this work, not fixed (diagnostics and refusals that may be over-cautious): the refusal of a
measuring callee reads "a call that may read or write memory of ..." and does not say that the callee measures
them; the refusals of a second shadow, of a measuring callee and of an escaped `restrict` copy are wider than
what is unsafe (the routes above, under "Next steps", step 4, item 3); the full front suite prints an unused
import warning in `front/tests/tests/thesis.rs`.

## Fixes after the testing pass over rule A in memory (2026-11-18)

The independent testing pass over rule A at memory (`22bd3bc`) left five ignored witnesses in
`front/tests/tests/held_span_independent.rs`; each was reproduced, each fails on the code before these fixes, and
each runs now at O0, O2 and with `--taint-all`. Documents: `docs/DESIGN.md`, "From C to a device program",
"Overwrites that keep the old value" and "Memory written under a qubit"; `front/src/HeldBytes.h`,
`front/src/Aliasing.h`.

- **A measured byte was still refused when the span had more bytes.** Cause: the span's state was one value for
  all its bytes, and a measurement of part of them set it to "holds qubits". Fix (`front/src/HeldBytes.cpp`): after
  the span ends the state names the bytes that still hold qubits; a measurement removes its bytes, and ordinary
  code may touch the measured ones. The witness ran its program with the helper that forbids a register released
  not 0, which this program releases (q keeps the value the measurement found): it uses the helper that reports it.
- **A span ended by a measurement on one path and by a return on another was refused.** Cause: where the paths
  join, "the shadow holds the bytes" met "the span has ended", a conflict that moving the start earlier cannot
  settle. Fix: outside code under a qubit, the span ends on the edges from the paths where the shadow still holds
  the bytes (the same exchange as before a return).
- **A callee reading a held global variable was accepted; the run faulted `qubit_memory_access`.** Cause: only a
  call's pointer arguments were checked. Fix (`front/src/Aliasing.cpp`): a call reaches what its arguments point to
  and what its callee and the functions it calls access; one that may reach the held bytes is refused by name,
  asking for the measurement.
- **Two pointer arguments given the same byte opened two spans over it; the run faulted.** Cause: one shadow per
  LLVM object, and objects were assumed never to share bytes. Fix: what each pointer may point to, from the calls of
  its function in the module (any address for a function the host may call). Two objects written under a qubit that
  may share bytes, or an access through another pointer that may reach held bytes, are refused by name with the
  route; a static function whose calls pass the same pointer for two arguments has them made one object (C's last
  write results), distinct objects and `restrict` arguments get one shadow each. The witness's function has external
  linkage, so the host may call it with two different pointers or the same one: it now expects the refusal, and the
  merged, distinct and `restrict` cases run.
- **An overwrite whose old value is a function of an unchanged register took the retained form** (8 qubits,
  interference lost). Cause: the dataflow's facts were "known ordinary value" or "unknown", so a variable holding a
  value computed from a qubit had no old value the front could use. Fix (`front/src/Taint.h`, `Control.cpp`): a third
  fact, the value stored whole; the overwrite applies that computation again into the variable (clearing it) when
  every register it reads is unchanged and its calls see the same memory, then the new value; a read of the old
  value in the new one (`if (r) a = 7`) is that computation, and with `--taint-all` a load that read a known value is
  given it. Tests: the witness (P(q=1) = 0 after the final H, nothing kept), the controlled overwrite (exact
  amplitudes), and one whose source register changed in between, which keeps the retained form and its 8 qubits.
- **Found on the way, older: a region writing two objects drove wrong bits** (`if (q) { a = 5; b = 7; }` from
  3 and 3 gave 7 and 7: a wrong ordinary result). Cause: the result word's fields drive only the bits a variable may
  hold, and that support left out the old value the shadow takes at the exchange and put a store into part of a
  shadow at bit 0 instead of at its bytes. Fix (`front/src/Taint.cpp`, `computeSupport`). Test:
  `two_objects_written_in_one_region_get_every_bit_of_their_change`.


## Corpus results and independent testing of calls (the end of "What works" in the old HANDOFF; 2026-11-18, with 2026-11-16 and 2026-11-17 results)

With musl linked, standard output and exit status compared with native (`experiments/c-corpus/README.md`):
GCC's C torture tests **1,574 agree, 1 refused by name**, 81 skipped;
c-testsuite **219 agree, 1 over the step budget**;
GCC's `ieee/` **64 agree, 3 refused**, 1 skipped; **none wrong or crashing** (`babaa5c`, 2026-11-18, the same
totals and the same named exceptions as at `1e06f2f` on 2026-11-16: GCC `990413-2` inline assembly, `ieee/`
`cdivchkf`, `cdivchkd`, `cdivchkld` constrained floating point, c-testsuite `00040` at the step budget, `ieee/`
`fp-cmp-7` skipped; wall times GCC 932 s, c-testsuite 150 s, `ieee/` 37 s). The per-program results of the
`1e06f2f` run were not kept, so the 2026-11-18 run was compared with it by totals and named exceptions only,
not program by program; its own per-program results are kept outside the repository as the next run's baseline.
At `1e06f2f`: all 1,944 programs compared by name with `64571ac`: exactly six `unreachable` faults become agreement
(GCC `fprintf-2`, `printf-2`, `user-printf`, `loop-2f`, `loop-2g`; c-testsuite `00187`); every other outcome
and normalized reason is unchanged. The file/clock runtime supplies the previously missing operations. The
old fault frames identify `clock_gettime` (228) in the three temporary-name programs and `open` (2) in
the other three. All 3,716 cross-executor replays (both directions for the 1,858 numeric programs) reproduce
outcome, status, console and exact steps; the executor changes cause none of these classical deltas.
The two loop cases open `/dev/zero` then return on this 64-bit host; their mapping/loop paths are not measured.
Three workers maximum, sequential runs under the shared heavy slot, musl linked, 1 MiB stack,
10^8-step budget, `ieee/` with `-fno-inline`; wall times GCC 1,715.70 s, c-testsuite 252.67 s, `ieee/` 74.57 s
(queue excluded; shared machine, not a throughput comparison). Unchanged-outcome numeric pairs:
1,850 up, one down (`complex-5`, 3,305 → 3,258), one unchanged (8-queens at the budget); medians extra steps /
relative increase: GCC 8 / 0.3800%, c-testsuite 21 / 1.0106%, `ieee/` 8 / 0.3616%.
Report and every moved case: `experiments/c-corpus/README.md`. Previous prototype-call
cost attribution and the `eeff78d` comparisons remain in the README's `64571ac` section. Without the library
an earlier snapshot gives 1,521 / 52 refused, 151 / 68, 58 / 9.

Independent testing of `cee23f8` and `eeff78d` (`front_call_independent.rs`): 3,240 exact native/device by-value
words over 27 layouts and direct/indirect/sibling/recursive/local-copy mutation paths; 720 mixed-vararg words
across baseline/AVX2/AVX512 and 240 more at 16,384-byte variadic alignment; 96 controlled branch values and
amplitudes; 480 musl-printed words and 12 forwarded `vprintf`/`vsnprintf` stdout/status comparisons.
`-O0`, `-O2`, `--taint-all`; all valid power-of-two by-value alignments through 16,384. No new wrong result;
`musttail` with a by-value argument is refused by name. The new test catches the old tail bug against the saved
`8bbb56c` front (17-byte struct at `-O2`: 0 versus native 6,046,364,335,294,611,224), and passes at `eeff78d`.
AVX512F is unavailable on this CPU: device AVX-512 lowering is compared with the same C executed natively without
AVX-512 instructions; native AVX2 is also executed. The two musl tests are ignored by default and were run
explicitly after the separate musl build.

## Fixes after the testing pass over rules B and C (2026-11-17)

The independent testing pass over rules B and C and the first part of rule A (`03ae832`, gpt-6.2-sol) left four
ignored witnesses in `front/tests/tests/rules_6b_independent.rs`, each reproduced and each failing on the code
before these fixes; all four run now. Documents: `docs/DESIGN.md`, "Code under a qubit".

- **A gate loop nested in another lost its zero-trip guard** (`entry(n = 0, m = 0)` faulted `budget` instead of
  returning). Cause: the guard was read from the loop's predecessor only. With a nested loop LLVM hoists the
  inner loop's guard into a preheader of the outer loop's own, which ends in an unconditional branch, and merges
  the outer loop's guard `n != 0` into the branch on the qubit one block above; the front found no test and
  entered the loop always, so with `n = 0` it ran through the counter's whole cycle. Fix
  (`front/src/Predicate.cpp`, `entryGuard`): the guard is the ordinary part of every conditional branch one of
  whose edges every path to the loop takes, from the loop's predecessor up to the branch that enters the code
  under the qubit.
- **The condition of a gate in a loop replayed the loop's ordinary passes** (`if (q) for (i < n) if (i ==
  site) x(y)` with budget 32 faulted from `n = 6, site = 5`). Cause: the condition was "the code reaches this
  gate", computed by a copy of the code that runs until its first visit to the gate, so through `site` passes of
  the loop. Nothing in such a loop depends on a qubit (anything that does is refused), so which gates act in
  which pass is decided by the loop's own ordinary code, which the control program runs anyway. Fix
  (`moveLoop`): one condition for the whole loop, "the code reaches the loop's header", whose copy returns
  before the first pass; its steps no longer grow with the trip count or the gate's position. One bound per
  `apply` as before; no bound, loop or counter added.
- **A known variable whose stores LLVM moved out of the loop got an applied copy of its own** (`b = 3 * b + d`
  in the loop that XORs into `a`: two applied copies of the loop). Cause: scalar promotion leaves `b` in a
  register through the loop and one store after it, in the block where the code ends; the front collected only
  stores inside the code, so the value left it and was computed again by the `apply` that stores it. Fix
  (`front/src/RegionResults.cpp`, `movedStores`): such a store is a write of the code when the block is entered
  from the code only and begins with it, the variable is not touched in the code and its value before is known;
  the value is a field of the same result, and the store goes. The acceptance fixture of rule B had the same
  defect (its counter `c` was computed by a separate copy): its smallest budget is now 151 steps, not 128, all
  three results under one pair of `apply`s.
- **Results wider than 64 bits were split into two applied functions.** Cause: the results were packed into
  64-bit words and the code copied once per word. Fix: one applied function, the word's number an ordinary
  argument (the question "Results of code under a qubit wider than one register" above).

Regression tests besides the four witnesses: `front/tests/tests/gate_loops.rs` (nested gate loops at every
pair of trip counts 0 to 2, and a gate at pass 199 of 200 under a budget of 16 steps, in O0, O2 and
`--taint-all`) and `front/tests/tests/region_whole.rs` (one pair for the fixture's three results; 64 + 32 + 16 + 8
bits of results from one loop, one applied function, values checked in all three modes); each fails on the
code before. Debt, in DESIGN: a value the code computes that later code uses other than by such a store (a plain
local assigned in the loop and used in arithmetic after it) is still computed again by a copy of the code in
the `apply` of its use; correct, one more run of the code.

## Applied calls (2026-11-17)

Step 6 of "Resumed on 2026-11-17", landed as `2464f38` (the rule, its refusals and the warning), `4b64089`
(the write summary computed once per module: the front on the SQLite module from 208.6 s to 40.2 s, output
byte-identical) and `767f853` (the SQLite acceptance). Documents: `docs/DESIGN.md`, "Applied calls";
`docs/MARKERS.md`, "Calls with qubit-dependent arguments".

- **The rule.** A call whose arguments depend on a qubit, to an ordinary function of the program (no quantum
  operation, directly or through anything it calls), is applied whole with one budget, whatever memory it
  writes, allocates or frees and whatever loops and calls it contains; its writes are undone when it ends and
  only its result survives. A console write or `exit` inside is `effect_in_region` or `exit_in_region` for the
  argument values that reach it (a musl `printf` of a line too; output left in musl's buffer is memory and is
  undone). Smallest budget for all eight values of the small fixture: 34,593 steps; at 34,592 only the value 2
  faults.
- **The warning.** Natively the writes would remain. The front warns, and still lowers the program, when the
  called function, or a function it calls directly, writes a global variable or memory passed to it by pointer
  that later code in the caller reads, directly or through a function it calls directly. Writes through other
  pointers and reads through indirect calls are not followed, so no warning proves nothing.
- **The rule is about calls.** With the project's clang flags (`-O0 -Xclang -disable-O0-optnone`) every call
  stays a call; IR compiled otherwise may arrive with a callee inlined, whose stores are then refused by name.
- **Acceptance: SQLite from C** (`experiments/sqlite-on-device`, stage 4; `front/tests/tests/sqlite_applied.rs`,
  ignored by default because it needs the SQLite sources):
  `SQLITE_DIR=<amalgamation directory> front/test.sh --test sqlite_applied -- --ignored --nocapture`.
  Each of the SQL oracle's eight queries is applied to a key that depends on a three-qubit register, on a
  database set up by ordinary code: right after each `apply`, exactly eight configurations of amplitude
  1/sqrt(8), each with the native result for its row and a zero fault register, and the whole classical
  memory, database included, unchanged; strict mode, budget 1,000,000 steps per `apply`, no warning. 84 s on
  the shared laptop with the musl archive and SQLite objects cached (builds 54 s, a cold build 151 s; the front
  26 s; each query 0.2 s). The Lua probe's C marker, refused before, now lowers and runs
  (`experiments/lua-probe/README.md`).
- **Debts.** A program linked with musl cannot hold quantum operations in `main`: musl's startup passes it by
  pointer, and the front's dispatch of indirect calls makes many musl functions call it, so the first refusal
  names the address of a musl function that "performs quantum operations"; the fixtures use an entry of their
  own and keep `main` ordinary. Route: classify control functions through indirect calls, or a startup that
  calls `main` directly. Nothing in the front checks that calls arrive as calls; proposed route: name an
  inlined callee from its debug location when a store it made is refused or kept in qubits, and mark calls in
  control functions `noinline` before the front's own optimiser. `cargo clippy -p bennett-front-tests
  --all-targets` reports two `unwrap` uses in `front/tests/tests/complex.rs` (outside the four checks). The
  fallback oracle's seven waiting acceptance tests stayed ignored then: each needed a write that survives or
  an erasure, rules B, C and A; since `f2d0212` only `user_write` waits.

**Independent testing pass** (`a0c0bc6`, gpt-6.2-sol; `front/tests/tests/applied_calls_independent.rs`,
fixtures `front/tests/c/applied/independent.c`, `rollback.c`): nine tests, every memory byte, the stack pointer,
the console tape and the register table compared around the `apply`. A recursive call with a variable-length
array in each frame, writing through a pointer to the caller's local and a global, and an internal `setjmp`
with a `longjmp` across recursive frames, agree with native for all eight argument values at O0, O2 and O0 with
`--taint-all`, the target starting nonzero. Nested loops in the applied call share one budget: the callee
alone takes 21, 58, 119, 204, 313, 446, 603, 784 steps for inputs 0 to 7, and with budget 313 exactly 5, 6 and
7 fault. musl's `realloc` and `free` of a caller's object and file writes, seeks and reads through a duplicated
descriptor are undone byte for byte, allocator and file model included, and later ordinary code sees the
original file and heap. Console output and `exit` give their faults per value with an empty tape; a load and a
store at a byte holding qubits give `qubit_memory_access` for the values that reach them. Three deliberately
wrong expectations each fail. The SQLite acceptance, run again on its own build: 64 comparisons pass. No wrong
result. Two defects of the diagnostics, each a witness in that file, fixed since (step 0 of "Next steps, in
order", 4):

- **The warning misses a caller-local variable read by a direct callee** (`r ^= put(v, &local)` then
  `get(&local)`: no warning). The write side keeps the local allocation (`front/src/Applied.cpp`, around line
  140); the direct callee's read keeps only globals and formal parameters (around lines 24 and 165).
- **`--taint-all` refuses a writing call combined with a pure call on an ordinary argument** (`r ^= bump(v) +
  score(n)`, lowered without the option to the native 46 and 47): the slice admits the pure call
  (`front/src/Control.cpp`, around line 493) and the count of qubit-dependent calls then includes it (around
  line 519), giving the refusal of two calls in one computation. Fixed: only calls that depend on a qubit
  count; and an ordinary call `--taint-all` moves into an applied function now runs before anything that depends
  on a qubit there. Without the second part the fix would have exposed a wrong result: in
  `r ^= bump(v) * 2 - peek(n)` the ordinary `peek` read the private copy after `bump` wrote it (14 instead of 15
  for v = 1; regression test `an_ordinary_reader_in_a_slice_does_not_see_the_applied_calls_writes`). The
  warning now also follows a later direct call given a pointer to the caller's local variable.

## Independent checks of apply, removal, front fixes and qfree (2026-11-17)

`current_model_independent.rs` checks one runtime budget across nested loops and a callee against
hand-counted costs (5, 12, 29, 56 steps), with complex amplitudes, correlated dirty targets and an untouched
reference register: 28 runs, 896 configuration amplitudes checked within 1e-12. Four deep-callee fault
cases check private memory and console isolation. Ordinary calls, stack changes, console effects, gates
at addresses and apply reverse to every saved predecessor; measurement refuses reversal for both address
and register forms. Sixteen seeded address-gate/measurement runs have the analytic value and phase.

IR tests reject obsolete instructions in unused functions and qubit arguments to direct and indirect
ordinary integer calls; writer and CLI checks cover the remaining forms. Front variants exercise four
save/jump spellings, five unused atomic/volatile effects and five stale gate controls, each at O0, O2 and
with `--taint-all`; a valid volatile-control case returns zero in 24 seeded executions. All 13 new tests
pass; no defect confirmed. This pass excludes `qfree` and ordinary accesses to qubit bytes. It is finite
test evidence, not a proof of the executor.

Checks on main at `40c2800`: `cargo test` 251 passed / 3 ignored; `front/test.sh` 222 passed /
26 ignored, with the C++ header and all 88 LLVM attribute kinds checked; clippy all targets with
warnings denied and formatting clean. All eight device examples also execute: seven deterministic
results match by hand; Grover completes at seed 0 (its distribution is checked by the existing tests).

The second pass (`33ebafa`) tests `qfree`, the fault `qubit_memory_access` and the simulator's stops: 16 tests,
expectations worked by hand. Reduced density matrices (computed by the test from the snapshot, not by the
executor) after releasing parts of Bell and phased GHZ states held in separate registers, after controlled
rotations down to a released weight of about 5e-31, after repeated releases and around an `apply` target agree
with hand calculation (`release_independent.rs`). Every integer width from 1 to 128 is loaded and stored at
every byte overlapping one that holds qubits and its neighbours, 8,064 cases (6,528 faults, each leaving the
whole state unchanged); faults inside `apply` per argument address XOR code 17 into a dirty fault register;
all 32 jump-record bytes, copying loops and a measured stack byte after its frame returned are covered
(`qubit_access_independent.rs`). The configuration limit and the stop at an `apply` faulting for some argument
values leave the state as before the step and let no later effect run; gates and measurements at addresses
inside an applied function give `quantum_in_region` (`simulator_stops_independent.rs`). No defect confirmed.
Checks on that commit: `cargo test` 269 passed / 3 ignored; `front/test.sh` 222 passed / 26 ignored; clippy
and formatting clean. Finite tests in `f64`, not a proof.

The reference that runs `apply` by the device's construction (`08d7016`, gpt-6.1-sol;
`crates/exec/tests/compute_copy_reference/`, `compute_copy.rs`) is a small interpreter of its own over the
public IR data, with its own arithmetic, byte memory, calls and fault codes, sharing no stepping code with the
executor. Its state vector holds explicit argument, `out`, `fault` and machine registers and one full record of
the previous machine state per scheduled step: each step XORs its update into its record and exchanges record
and machine, exactly `B` steps run forward (idle after a return or fault), the result or fault code is XORed
into the targets, and every inverse step runs; every machine and record bit must return exactly. Ten tests,
nine small functions, 83 function and budget comparisons over four argument values each: 5,312 configuration
images with exact complex coefficients (both signs and imaginary phases) agree with the executor within 1e-14
per component, and 332 separate evaluations for single argument values agree. Cases: wrapping arithmetic,
private byte writes and reads, a call, a loop with an argument-dependent trip count, two nested loops with
trip counts `x` and `x + 1`, division by zero after a private write, an out-of-range read, `effect` and `exit`
faults, and `B` as a run-time argument, one bound for the whole function (at `B = 5` the simple loop returns
for `x = 0` and runs out of budget for 1, 2 and 3). Four deliberately broken variants of the helper (inverse
exchange left out, one output bit wrong, an argument phase removed, the budget code missing) each fail their
test. It covers only its small instruction subset (no dynamic stack allocation, indirect calls, non-local
jumps or qubits in memory); extending it is the route to a second implementation. Finite test evidence, not a
proof.

## Independent testing of the SQL oracle, the checks, the entry-frame fix and the Lua probe (2026-11-17)

An Opus testing pass over four pieces sol built, looking for wrong results. Findings, each with a witness that
fails today:

- **The checks** (low), four gaps, each witness in `scripts/test_checks.py`:
  - the bare-time check read only `.py`/`.sh`/`.js`/`.ts` names, so an extensionless shell script (this tree's
    `.githooks/pre-push`) was never read. Fixed: scripts are also selected by their shebang line, and a
    shebang naming an interpreter the check has no scanner for is reported, not skipped; the witness is an
    ordinary test;
  - positional Python timeouts (`wait(30)`, `communicate(None, 30)`) were not flagged. Fixed: the positional
    duration of ten standard-library calls is checked (`POSITIONAL_TIMEOUTS` in `scripts/checks.py`); names
    whose positional argument is often not a duration (`dict.get`, `select`) stay keyword-only, a debt with
    the route of resolving the called object's type; the witness is an ordinary test;
  - a file that was not UTF-8 was not scanned for host paths. Fixed: every file is scanned, by bytes (as
    Latin-1, which keeps every ASCII byte) or decoded when it has a UTF-16/32 byte-order mark; the witness is
    an ordinary test, with a second for wide text and binary data. Not covered: UTF-16 without a byte-order
    mark;
  - an `amend!` subject (`git commit --fixup=amend:` or `reword:`) passed the WIP check on `main`. Fixed:
    `amend!` is refused like `fixup!` and `squash!`; the witness is an ordinary test.

  All four fixed on `wip/small-fixes`, one commit each; no witness is skipped any more. Every other claimed
  rejection was seeded and fails as documented (host paths, litter, symlinks, time literals, WIP ancestors, a
  bad non-HEAD revision, `_` and binding arms in the executor library, a removed attribute policy, clang 23 by
  `CLANG`, LLVM 23 by `LLVM_DIR`, the refused attributes). Not covered and not claimed: `matches!`/`if let`
  catch-alls, the experiment observers' standalone workspaces, a pushed revision that weakens its own
  `scripts/check.sh`.
- **The SQL oracle** (latent): the driver returns -1 for a key absent from the table, and the generated
  lookups truncated the result to one bit, which marked the row. No measured oracle reached it, because
  `scale.py` refused a truth table that was not all 0 or 1. Fixed on `wip/small-fixes`: the lookups of
  `scale.py`, `coherent.py` and `grover.py` mark a row exactly when the query returns 1 (`icmp eq i32 %v, 1`),
  the refusal is gone, and `edge/edge.py` runs all twelve edge queries, `abs_error`'s error row (-1) among
  them; with real SQLite all 61 edge checks pass, `abs_error` with six of eight rows marked (truncation marked
  seven). `an_absent_key_in_superposition_is_not_marked` (`front/tests/tests/sql_oracle_glue.rs`) fails on the
  truncating lookup (`experiments/sqlite-on-device/README.md`, "Independent testing pass"). The N=16 to 512
  scale runs were not rerun with the comparison (their tables have only 0 and 1, where both agree).
- **The Lua probe** (low): `%a` of a subnormal double is musl's spelling, not glibc's (question above;
  `front/tests/tests/printf_hex_float.rs`).

Found correct: the SQL oracle's marked sets, recomputed from the query semantics by host SQLite and by hand, at
every shape and size, and every device Grover amplitude at N=16 to 512 against a separate dense calculation; an
edge-row database (NULLs, duplicates, 64-bit bounds, collation, overflow, all and no rows), all 56 checks
(`experiments/sqlite-on-device/edge/`). The entry frame at every memory size around it, seven signatures, three
data layouts, four option sets, and with musl startup at every stack size near both edges, against the independent
reference interpreter of the time (removed on 2026-11-17) (`crates/exec/tests/entry_frame_boundary.rs`,
`front/tests/tests/entry_frame_musl.rs`). The Lua probe's three stages rerun, five more scripts (error messages,
format corners, garbage collection under pressure, integer/float edges, ordered tables) agreeing and reversing
exactly, a second predicate with three of eight marked, and every Grover amplitude against closed forms
(`experiments/lua-probe/README.md`, "Independent testing pass").

## Vendored musl authentication (2026-11-17)

The upstream musl 1.2.5 release's detached signature verifies with the maintainer key downloaded from
`https://musl.libc.org/musl.pub`: GnuPG `VALIDSIG` fingerprint
`836489290BB6B70F99FFDA0556BCDB593020450F`, identity `musl libc <musl@libc.org>`, signature dated
2024-03-01 02:08:50 UTC. Trust in the key's identity comes from upstream HTTPS, not a local web of trust.
The authenticated archive's SHA-256 is
`a9a118bbe84d8764da0ea0d28b3ab3fae8477fc7e4085d90102b8596fc7c75e4`.
All 2,697 vendored regular files, executable flags, entry types and 235 directories match; no extra or
missing entries. The former weak spot is closed. No vendor source changed; only plain downloads were made.

Exact authentication and content-comparison commands, from the repository root:

```sh
auth=$(mktemp -d)
curl --fail --location https://musl.libc.org/releases/musl-1.2.5.tar.gz -o "$auth/musl-1.2.5.tar.gz"
curl --fail --location https://musl.libc.org/releases/musl-1.2.5.tar.gz.asc -o "$auth/musl-1.2.5.tar.gz.asc"
curl --fail --location https://musl.libc.org/musl.pub -o "$auth/musl.pub"
mkdir -m 700 "$auth/gnupg"
gpg --homedir "$auth/gnupg" --batch --import "$auth/musl.pub"
gpg --homedir "$auth/gnupg" --batch --status-fd 1 --verify \
  "$auth/musl-1.2.5.tar.gz.asc" "$auth/musl-1.2.5.tar.gz"
sha256sum "$auth/musl-1.2.5.tar.gz"
tar -xzf "$auth/musl-1.2.5.tar.gz" -C "$auth"
diff --recursive --no-dereference "$auth/musl-1.2.5" rt/musl/musl-1.2.5
```

The additional entry-type/executable-flag comparison is reproduced in `rt/musl/VENDOR.md`.

## C North Star rungs 1–3 (measured 2026-11-16/17)

**Since 2026-11-17 the second implementation is gone**: the independently written reference interpreter
modelled `mark`, `rewind` and machine states in superposition and was removed with them, so rungs 1 and 2 are
checked on `bennett-exec` against native only; the "independent" figures below are the measurements of
2026-11-16/17. Debt: "Resumed on 2026-11-17".

`experiments/northstar-ladder/README.md`, `front/tests/tests/ladder.rs`: unchanged archived five Int8
functions and 258-line hashtable, provenance checked against pinned Git blobs. Rungs 1/3 measured at `5361c71`,
after the file-runtime rebase; rung 2 repeated on 2026-11-17 against production `bd2e384` with persistent
independent snapshots. **The C portion of all three rungs passes as worded.**

Scalar domain: 131,840 tuples per compiler input, no exclusions, native O2 and O0/UBSan agree. Across
clang O0/O2 and both production modes: 527,360 native comparisons, 263,680 exact resets, 9,320,952
forward steps, zero faults (118.233 s). The independently written reference interpreter added 263,680
native comparisons and reversals of its own runs, zero faults (1,278.459 s). These slow sweeps are
explicit experiments; two modes of one executor are not counted as two implementations.

The original table's basic/grow at n=0,1,7,64,1000 passes all 40 full i64 production comparisons, native
O2 versus O0/ASan/UBSan, 195 console bytes/status 0, and two exact full-memory resets. O0/O2:
804,215/803,622 steps, 15,994,967/16,000,182 journal bytes; both images 2,108,912 memory bytes.
The independent interpreter also completed all ten full native results from both inputs and reversed its
own runs byte-exactly, with production state/step comparisons at checkpoints, completion and reset.
Its isolated release process passes in 41.091 s under the unchanged 120 s / 1 GiB cap. Before the change,
a fresh profile attributed 68.76% of sampled CPU time to slot copying/iteration/clone, with a 1,024-record
history clone costing 9.301 ms versus 11.538 us for the current state. `rpds` persistent history, slots,
frames, tape and byte map plus standard `Rc` cold metadata close the gap; the sharing regression failed
on the old model. No executor disagreement was found. No input was sampled or removed.

Musl hello: 13 exact native bytes/status 0, three identical same-executor replays and four full resets
at each clang level. O0/O2: 3,379/2,917 steps, 68,371/58,357 journal bytes,
2,108,896/2,106,160 full reset memory bytes. No incorrect C result was observed. These fresh receipts
supersede the early pre-file-runtime numbers. The runner now accepts rung 2; future resource stops
remain UNMEASURED and nonzero.
Final repository checks after rebasing on `bd2e384`: cargo test 471 passed/20 ignored, full frontend
182 passed/26 ignored, clippy and formatting clean; workspace-library clippy, tree guards and exact
discovery of all five ignored acceptance stages also pass. The measured 118-second scalar sweep is explicit experiment work, keeping it out of
the ordinary frontend run without changing its domain or assertions.

## IR and CLI mutation pass (2026-11-16)

**Defect:** an overflowing rotation angle can be read but cannot be read back after writing; the ignored
witness explicitly failed on the unchanged production code. Fixed later the same day: the reader refuses an
angle that is not finite as an `f64` (`docs/SYNTAX.md`), and the witness runs by default.

Production base `3418e51`, cargo-mutants 27.1.0; `crates/ir` excluding `fault.rs`, and `crates/cli`.
Added 21 ordinary tests and one ignored witness in `crates/ir/tests/mutation_contract.rs` and
`crates/cli/tests/mutation_contract.rs`, with a small CLI fixture. The original per-package screen gave
362 caught, 88 missed, 70 unviable and 5 timeouts. New tests caught 75 of those misses; the remaining
13 were checked against all default Rust packages, with two further diagnostic gaps caught: an alias
error must identify the uniquely duplicated register, rather than blame an unrelated one. These are
package-screen improvements, not a claim that all 77 were previously missed by the executor suite.

Final: **439 caught, 11 equivalent survivors, 0 unexplained survivors, 70 unviable,
5 timeouts**, 525 unique mutants. Repeated-stage trials are counted once by exact mutant name.
The timeouts are non-progress loops: the memory/data/function parsers made no-ops, `Cursor::eat`
always true, and its position update changed from addition to multiplication.

| File (under `crates/`) | Caught | Survived* | Equivalent | Timeout | Unviable |
|---|---:|---:|---:|---:|---:|
| `cli/src/main.rs` | 2 | 0 | 0 | 0 | 1 |
| `cli/src/run.rs` | 41 | 0 | 3 | 0 | 1 |
| `ir/src/lib.rs` | 0 | 0 | 0 | 0 | 1 |
| `ir/src/module.rs` | 59 | 0 | 1 | 0 | 5 |
| `ir/src/reader/cursor.rs` | 46 | 0 | 0 | 2 | 4 |
| `ir/src/reader/error.rs` | 8 | 0 | 1 | 0 | 1 |
| `ir/src/reader/lexer.rs` | 17 | 0 | 0 | 0 | 7 |
| `ir/src/reader/literal.rs` | 27 | 0 | 1 | 0 | 1 |
| `ir/src/reader/mod.rs` | 12 | 0 | 0 | 3 | 9 |
| `ir/src/reader/names.rs` | 12 | 0 | 0 | 0 | 0 |
| `ir/src/reader/statement.rs` | 45 | 0 | 0 | 0 | 24 |
| `ir/src/types.rs` | 20 | 0 | 0 | 0 | 2 |
| `ir/src/validate/error.rs` | 0 | 0 | 2 | 0 | 0 |
| `ir/src/validate/function.rs` | 99 | 0 | 1 | 0 | 10 |
| `ir/src/validate/mod.rs` | 17 | 0 | 0 | 0 | 4 |
| `ir/src/writer.rs` | 34 | 0 | 2 | 0 | 0 |
| `ir/src/ops.rs` (macro definitions) | 0 | 0 | 0 | 0 | 0 |
| **Total** | **439** | **0** | **11** | **5** | **70** |

*Survived excludes the separately classified equivalents. `ops.rs` yielded no generated candidates: the
tool does not expand its mnemonic macro. The explicit seeded expansion pass below closes the measured
gap for 19 semantic defects; it does not change this generated-mutation table. Neither set is a claim
of complete mutation coverage. `fault.rs` belongs to the separate executor mutation pass.

Reproduce the final test population and classifications from this test revision with:

```sh
for package in bennett-ir bennett; do
  CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=1 cargo mutants -p "$package" \
    --test-package "$package" --exclude crates/ir/src/fault.rs \
    --jobs 2 --jobserver-tasks 2 --timeout 60 \
    --output ".tmp/mutants-$package" \
    --cargo-arg=--config=profile.dev.package.bennett-exec.opt-level=1 \
    --cargo-arg=--config=profile.dev.debug=0
done
```

With the final tests, this per-package loop reproduces the table. Exit 2 is expected for the listed
equivalent survivors. For full-default-Rust qualification, select those exact names with `--re` and
use `--test-package bennett-ir --test-package bennett --test-package bennett-exec`, executor opt-level 3
and `--timeout 180`; the measured pass did so before classifying the remainder.

The measured pass screened each package separately at executor opt-level 1, rechecked its misses with
new tests, then qualified the remainder with all three default Rust packages at opt-level 3. Debug info
was off, test threads 1, two persistent mutation workers; initial/recheck test timeouts 60 seconds,
full qualification 180. The five timed-out mutants cannot advance their parser loops at either limit.

Every remaining survivor (locations refer to the unchanged production base):

- `crates/cli/src/run.rs:137:20: replace > with >= in <impl std::fmt::Display for Timed>::fmt`: Only an exact-zero elapsed duration changes rendering. Zero-duration throughput has no specified representation; execution, counters and every positive-duration report agree.
- `crates/cli/src/run.rs:50:62: replace < with <= in entry_arguments`: Only zero changes its sign flag. Both literal conversions produce the same canonical zero.
- `crates/cli/src/run.rs:65:37: replace | with ^ in report_outcome`: A canonical result has no bits above its width; the sign-extension bits and value bits are disjoint, so OR and XOR agree.
- `crates/ir/src/module.rs:250:26: replace | with ^ in code_address`: The shifted function address and the masked low-32-bit position have disjoint bits, so OR and XOR agree.
- `crates/ir/src/reader/error.rs:34:9: replace <impl fmt::Display for NameKind>::fmt -> fmt::Result with Ok(Default::default())`: Only the unspecified textual spelling of a name kind in a diagnostic disappears. Its structured kind, name, location and rejection are unchanged.
- `crates/ir/src/reader/literal.rs:28:17: replace match guard digits.bytes().all(|b| b.is_ascii_digit()) with true in parse_integer`: The public lexer forbids an initial plus sign; standard integer parsing still rejects fraction/exponent tokens. Removing the decimal digit guard changes no readable integer.
- `crates/ir/src/validate/error.rs:58:9: replace <impl fmt::Display for Location>::fmt -> fmt::Result with Ok(Default::default())`: Only unspecified diagnostic formatting changes; the structured location, problem and rejection remain identical.
- `crates/ir/src/validate/error.rs:87:9: replace <impl fmt::Display for Expected>::fmt -> fmt::Result with Ok(Default::default())`: Only unspecified diagnostic formatting changes; the structured expected type, problem and rejection remain identical.
- `crates/ir/src/validate/function.rs:452:17: delete match arm (Some(found @Type::Qreg(_)), Type::Int(width)) in Checker<'a>::call_arguments`: A wrong-width register still fails the ordinary integer-parameter check. The diagnostic gives the declared integer type rather than also listing its permitted register coercion; accepted calls are unchanged.
- `crates/ir/src/writer.rs:247:13: delete match arm b'\n' in write_string`: The fallback emits the same newline byte as a hexadecimal escape. SYNTAX permits both spellings.
- `crates/ir/src/writer.rs:248:13: delete match arm b'\t' in write_string`: The fallback emits the same tab byte as a hexadecimal escape. SYNTAX permits both spellings.

These equivalences use the documented acceptance/text contract; they do not pin unspecified diagnostic
prose or a zero-duration timing spelling. False diagnostic payloads are tested: the alias cases require
the actual duplicated register. The CLI byte-per-step check uses a two-step program, since dividing
and multiplying by one would otherwise agree. Numerical wall-clock throughput is not gated.

Validation: `cargo test` **313 passed / 20 ignored**, `cargo clippy --all-targets -- -D warnings` and
`cargo fmt --check` passed; `front/test.sh` **158 passed / 12 ignored**. The front result is retained
from the unchanged production/frontend source; subsequent changes only added or refined IR/CLI tests.
The ignored rotation witness was run explicitly and failed as expected. Region tests derive
`Fault::CODE_WIDTH`; the register-measure CLI fixture must migrate with the planned address form.

### Explicit macro-expansion seeds (2026-11-17)

Base `ed3f15b2f9ae30c20188110b041dd9f315621d50`. Each trial used a fresh scratch copy of that
revision, one defect at a time. The five `mnemonic_enum!` invocations in `ops.rs` were expanded manually
using the macro's own enum/`ALL`/`mnemonic`/`from_mnemonic` template; production source was never edited.
The unmodified expanded control passed **70 IR / 20 CLI tests**. The same control plus the new test
file passed **76 IR / 20 CLI tests**. The expansion is a control for these seeds, not a Rust compiler
expansion audit.

Before the new tests: **19 viable seeds, 10 caught / 9 missed**, no compile failures or timeouts.
After adding six tests in `crates/ir/tests/mnemonic_contract.rs`: **19 caught / 0 missed**. All nine
former misses were explicitly seen failing with the added tests. Both complete package suites ran
for every seed, using `--no-fail-fast` so a failing unit-test binary did not skip integration tests.
Every CLI run passed its 20 tests, before and after: the new catches below belong to IR. This is
package-level evidence, not a claim that the old executor suite missed all nine defects.

The added tests independently specify all 36 mnemonic-to-variant mappings and complete `ALL` lists;
assert typed reader instructions with unequal operands and nonzero angles; construct writer inputs
without reading the operation under test; retain two distinct gate controls; and reject malformed
operand arities. A consistent spelling swap can satisfy the former self-round-trip test, which
explains the missed swaps. Absent vocabulary/arity witnesses explain the other misses. The new
writer checks use literal expected text rather than the reader as their oracle.

New failing-test abbreviations (all in `mnemonic_contract.rs`):

- B: `binary_words_name_the_documented_operations`
- P: `predicate_words_name_the_documented_comparisons`
- C: `cast_words_name_the_documented_width_changes`
- F: `fixed_gate_words_name_the_documented_gates`
- R: `rotation_words_name_the_documented_axes_and_preserve_angles`
- A: `macro_named_instructions_require_the_documented_operands`

| Single seeded defect | Existing IR tests that failed before additions | Added IR tests observed failing |
|---|---|---|
| Expanded `BinOp::Lshr` / `Ashr`: swap `lshr` / `ashr` writer spellings | **missed** | B |
| Expanded `BinOp::ALL`: omit `Ashr` | **missed** | B |
| Expanded `BinOp::from_mnemonic("ashr")`: return `Lshr` | `ops::tests::mnemonics_round_trip` | B |
| Expanded `Predicate::Sgt` / `Sge`: swap `sgt` / `sge` spellings | **missed** | P |
| Expanded `Predicate::ALL`: omit `Sge` | **missed** | P |
| Expanded `Predicate::from_mnemonic("sge")`: return `Sgt` | **missed** | P |
| Expanded `CastOp::Sext` / `Trunc`: swap `sext` / `trunc` spellings | `a_handle_is_used_only_by_rewind`, `casts_and_ssa_have_strict_boundaries`, `examples_are_valid_and_survive_a_round_trip_through_the_writer` | C |
| Expanded `CastOp::ALL`: omit `Trunc` | `a_handle_is_used_only_by_rewind`, `casts_and_ssa_have_strict_boundaries`, `examples_are_valid_and_survive_a_round_trip_through_the_writer` | C |
| Expanded `CastOp::from_mnemonic("trunc")`: return `Sext` | `a_handle_is_used_only_by_rewind`, `casts_and_ssa_have_strict_boundaries`, `examples_are_valid_and_survive_a_round_trip_through_the_writer` | C |
| Expanded `FixedGate::T` / `Tdg`: swap `t` / `tdg` spellings | **missed** | F |
| Expanded `FixedGate::ALL`: omit `Tdg` | **missed** | F |
| Expanded `FixedGate::from_mnemonic("tdg")`: return `T` | `ops::tests::mnemonics_round_trip` | F |
| Expanded `Rotation::Ry` / `Rz`: swap `ry` / `rz` spellings | **missed** | R |
| Expanded `Rotation::ALL`: omit `Rz` | `gates_at_addresses_read_write_and_validate` | R |
| Expanded `Rotation::from_mnemonic("rz")`: return `Ry` | `gates_at_addresses_read_write_and_validate` | R |
| Binary writer: emit only mnemonic, width and lhs, omitting comma/rhs | `examples_are_valid_and_survive_a_round_trip_through_the_writer`, `measure_at_an_address_reads_writes_and_validates`, `well_formed_programs_are_accepted` | B |
| Binary reader: make comma/rhs optional, using lhs for a missing rhs | **missed** | A |
| Rotation writer: emit `0.0` instead of the stored angle | `every_readable_rotation_round_trips_even_when_validation_rejects_it`, `gates_at_addresses_read_write_and_validate` | R |
| Gate writer: iterate `controls.iter().take(0)` | `examples_are_valid_and_survive_a_round_trip_through_the_writer`, `gates_at_addresses_read_write_and_validate` | F, R |

For each expanded enum, the swap changes only the two explicit `mnemonic()` match-arm string
literals; the omission removes only the final element of `ALL`; the reader defect inserts an early
return for the named keyword and otherwise leaves lookup unchanged. The four other edits change only
the named reader/writer expression, retaining the unmodified expanded vocabulary. All seeds were
compiled and tested separately, never composed. The source under test was restored from the same
archive between trials. Reproduction outline, from the repository root:

```sh
repo=$PWD
mkdir -p "$repo/.tmp"
scratch=$(mktemp -d "$repo/.tmp/mnemonic-seed.XXXXXX")
git -C "$repo" archive ed3f15b2f9ae30c20188110b041dd9f315621d50 | tar -x -C "$scratch"
# Expand the five invocations using the mnemonic_enum template; run the unchanged control first.
# Apply exactly one edit from the table, then run both complete package suites:
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett-ir --no-fail-fast)
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett --no-fail-fast)
# Add only the new tests to this same seed and repeat both commands:
cp "$repo/crates/ir/tests/mnemonic_contract.rs" "$scratch/crates/ir/tests/"
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett-ir --no-fail-fast)
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett --no-fail-fast)
```

Measured with the default development profile, `CARGO_BUILD_JOBS=3`, headless environment and a
local temporary directory; each build/test held the shared build slot. No production code changed.
These 19 seeds do not enumerate every possible expansion or parser/writer defect; broader automatic
mutation of macro expansions remains a tooling debt, with explicit seeded trials as the current route.

Validation after rebasing on `eec811a`: `cargo test` **474 passed / 21 ignored**; `front/test.sh` **181 passed / 27 ignored**; `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` passed. The front also passed its C++ header and 88 LLVM-attribute checks.

## Files, clocks and entropy: implementation and remaining debts (2026-11-16)

The carried `bennett-runtimes` VFS, syscall dispatch and clock/entropy models now run through musl on
this device (`rt/musl/vfs.c`, `devices.c`, `models.c`). No executor change. Inputs enter the run image
with `link.py --clock-start N --entropy-image bytes.bin --file-image files.json`; defaults zero/empty.
The clock is unsigned nanoseconds, start plus read count modulo 2^64. Entropy is the exact byte tape,
shared across getrandom/getentropy/random device files, with exhaustion before mutation. File image
installation, file state and both consumption counters are ordinary memory and reverse with the run.
`test-devices.py` compares determined native file results and an independent native clock/tape oracle,
including wrap, and checks exact reset after full executor reversal: all 16 O0/O2 runs pass (62.76 s).
Representative costs: files 75,617 steps / 1,558,865 journal bytes; constructor image 40,503 / 817,527;
clock and tape 30,758 / 670,118; exhausted empty tape 2,101 / 41,781 (a fully reversed named fault).
Existing musl integration tests pass (37 comparisons). The targeted GCC temporary-file cases exposed
`tmpnam`'s use of `readlink` to check a missing name; readlink/readlinkat now return ENOENT for a missing
path and EINVAL for a non-symlink. A native/undo temporary-file regression passes at 63,073 steps /
1,266,897 journal bytes, including anonymous tmpfile and its descriptor flags.
All six previously file-blocked corpus programs now agree with native (`experiments/c-corpus/README.md`):
GCC `printf-2` / `user-printf` / `fprintf-2` 58,353 / 58,416 / 57,717 steps at `9194605`; the earlier
file implementation already passed `loop-2f` / `loop-2g` at 35,235 each and c-testsuite `00187` at 102,998.
No whole corpus was rerun. Four checks pass after rebasing on `40c84d4`: cargo 306 tests, front 170,
clippy all targets with warnings denied, formatting clean.

Its independent testing pass (other model family, 2026-11-16) compared about 250 file, clock and entropy
calls with native glibc on ext4 and found 18 divergences, all in the file model; clock and entropy values
matched the decision in every probe. Wrong state: `rmdir(".")`/`rmdir("d/.")` removed the directory;
`rename(".", x)` moved it; `rename(d, "/")` and `rename(d, "..")` replaced the root; `rename(file, "new/")`
moved the file; `open(dir, O_RDONLY|O_TRUNC)` succeeded; a working directory removed and remade under its
name took relative creates into the new directory. Refused where Linux succeeds: `fsync` of a directory,
`O_ACCMODE` opens, `SEEK_DATA`/`SEEK_HOLE`, `fchdir` to a removed directory, the caller's CPU-time clock
ids, and partial vectored IO with a bad later element. Wrong error: unenforced `NAME_MAX`/`PATH_MAX`, and the
error order of `ftruncate`, `truncate`, `access`, `pread`/`pwrite`, `mkdir("file/")`, `open("missing/f/",
O_CREAT)` and renames onto `.`. All fixed; 8 self-checking witnesses (`rt/musl/tests/devices-regress/`)
return 0 natively, failed before, and un-run exactly from their end and three mid-run cuts. `test-devices.py`
24 passes (147.31 s); the fixtures cost up to 6% more steps (files 79,057 / 1,632,977 journal bytes).

Debts, with routes (the goal is not narrowed to the present surface):

- **Separate per-invocation inputs**: images are supplied while linking the run image. Add a symbol/relocation
  map plus an initial-memory loader, with mutable input bindings and before-optimisation preservation, to
  rebind images without relinking. Keep the same clock/tape semantics and reset tests.
- **File operations not carried**: locks, hard/symbolic links, directory enumeration, extended attributes,
  renameat/linkat variants, file-backed/shared mmap and other unmapped calls trap. Extend this boundary over
  ordinary memory and
  compare each operation and error path with native. A lock owner/table must be real state, not an accepted
  no-op; a directory iterator needs stable entries/cookies; symlinks need component-wise resolution.
  File mappings need inode-backed pages and address aliases with a journalled mapping table, checked by
  writing through each alias and through file descriptors before/after unmapping.
- **Namespace and metadata**: the model has root ownership, a fixed device identity, zero timestamps and
  no credential/ACL checks. Carry explicit credentials and metadata inputs, and update inode times from
  the input clock under a documented rule. The independent testing pass (`rt/musl/tests/devices-regress/`)
  fixed the ordering, dot-name, trailing-slash and working-directory lifetime results it found. Still open:
  a removed working or descriptor directory names nothing, so `.`/`..` relative to it give `ENOENT` where
  Linux still resolves them (route: resolve relative names from the inode, keeping a parent link per
  directory inode); directory sizes are 0 (ext4 reports blocks); there is no descriptor limit (natively
  `EMFILE` at `RLIMIT_NOFILE`, an environment input not yet modelled). Directory links, size, sparse
  pages, file modes/umask, append and descriptor offsets already have native comparisons.
- **Allocation exhaustion and reclamation**: allocations use the existing finite musl arena. VFS allocation
  failure is a named fault; syscall-wide ENOMEM rollback and reclaiming unlinked/closed names/inodes/open
  descriptions remain. Stage allocations before publication, maintain inode/description references, and
  compare failure state byte for byte. Full un-run already restores all allocation and filesystem state.
- **Block transport and sleeping**: the archive block backend is not carried without an image consumer;
  no block nodes claim to exist. Carry its preserved image/sparse sector overlay with an explicit input.
  nanosleep/timers still trap; define sleep against the input clock (whose advance is currently reads only)
  before adding it. No host time or random source is read by the device.
## Automatic checks (implementation)

The ten checks and test-writing rules are implemented in `docs/CHECKS.md`, `docs/DESIGN.md` ("Tests"),
`scripts/`, `.githooks/`, the IR tests and the front checks. `bennett.h` compiles as C++ with bool pointers.
The hook is opt-in (`git config --local core.hooksPath .githooks`), checks every pushed nondeleted SHA in
an isolated archive, and rejects incoming WIP ancestors on main. It runs all four repository checks.
The pin is LLVM/clang major 18, as before; patch releases are compatible. Attribute classification is
exhaustive for LLVM enum kinds and records conditional ABI handling. The clang 18.1.3 input envelope
now has an inventory at both optimisation levels (7,597 emitted modules, 43 enum kinds and 16 string keys),
including enum/string values and every observed
function/return/parameter placement on definitions, declarations and calls (`docs/CHECKS.md`,
"Measured attribute placements and native comparisons"; complete counts in `docs/attribute-inventory.tsv`).
String policies were reviewed against native comparisons within that envelope; this is not an exhaustive
claim about arbitrary strings or calling conventions.

Debts and their routes: (1) automated changed-line mutation generation is Rust-only (cargo-mutants);
C++/script changes currently use recorded seeded edits. Route: integrate an established C++/script
mutation engine with diff selection and the existing suites, then demonstrate surviving-defect rejection.
(2) Whole-step mutation and isolated cold pre-push builds do not have a seconds-long total-time guarantee;
work scales with diff size and compilation. Route: measure/cache exact dependency artifacts and select
proven relevant tests, retaining complete changed-line mutation scope; no timeout or percentage gate.
The default tests and small guard witnesses stay fast. (3) Remaining attribute debt: non-IEEE
`denormal-fp-math` and `denormal-fp-math-f32` were accepted and silently kept IEEE subnormals in SoftFloat;
native MXCSR DAZ/FTZ satisfies the promised preserve-sign environment and disagreed at both O0/O2 (two
witnesses in `front/tests/tests/attributes_independent.rs`, run and seen failing). Since
`wip/small-fixes`, an operation that reads the mode in such a function is refused by name
(`front/src/Denormal.cpp`; "What is still refused"); the witnesses expect the refusal. Route: the
floating-point environment through SoftFloat's state.
The observed ABI/reference/allocation/no-builtin/ordinary-FP comparisons otherwise agree (704 exact result
words and 32 allocation hashes at both levels combined); strict FP arithmetic is refused by name. Still unproved: attributes/values/placements outside the measured input
envelope, generated sources only constructed by ignored experiments, nondefault calling conventions
(`inreg`, `preallocated`, `inalloca` have zero measured occurrences), native AVX512 execution on this CPU,
and the floating-point environment (route: SoftFloat's state). Expand the inventory/native matrix
when these inputs are added. No second exhaustive enum-name allowlist is maintained.

The attribute-evidence step's required checks after rebasing on `d3880f6`: Rust 499 passed / 29 ignored,
front 210 passed / 36 ignored; root clippy, the workspace-library lint, formatting and tree guards pass.
The new test target also passes clippy separately. An extra front-wide all-targets clippy run exposes two
pre-existing `unwrap()` calls in `front/tests/tests/complex.rs` (archive/commutation paths), left unchanged;
that broader harness lint is not covered by the root's default-package all-targets command.

The changed-line mutation run on the job's own diff (`python3 scripts/mutate-diff.py 2142238` at `0e1b00d`, 2026-11-16):
22 mutants, 16 caught, 5 unviable, 0 timeouts, 1 missed: `crates/exec/src/measure.rs`, `live_sources`,
`Undo::Longjmp => shadow.len() - discarded` with `-` replaced by `/`. The line predates the job; it is in the
diff because the job named every alternative of that match. No test drove a `longjmp` undo through the
live-source scan. Since caught: `a_longjmp_result_witness_names_the_frames_left_after_the_jump`
(`crates/exec/tests/journal_content.rs`) fails on the mutant twice over, by a division by zero for a jump in
the frame and by naming call path 2 instead of 0 for a jump from a callee, and passes on the code. The
first attempt's unmutated baseline failed because the libgcc scripts read `target/front` directly instead of
following `BENNETT_FRONT` (fixed in `0e1b00d`).

## Known weak spots

- **Two findings of the front audit of 2026-11-17 on loops** (decided at about 15:35 UTC; step 4 of "Next
  steps"; code under a qubit without gates is one `apply` since rule B, so a loop whose trip count depends on a
  qubit never runs one `apply` per pass). (1)
  The front writes one `apply` per update of a qubit variable, so `for (i = 0; i < n; i++) y ^= f(q, i) & 1;`
  is `n` applications, each with its own budget and fault register, where one `apply` of the whole loop's XOR
  with one budget would do; a loop inside a function that only reads memory, called with arguments that depend
  on a qubit, already runs under one `apply` and one budget. With an ordinary, definite trip count this is
  harmless and may stay. (2) Gates in a loop under a qubit condition: done for an ordinary trip count since
  rule C (`if (q) for (i = 0; i < n; i++) bennett_x(&y);` is one controlled X per pass); a loop whose passes
  decide on qubit-dependent values carried between passes is still refused (the table route; question below).

- **Three wrong translations in the front, found by the front audit of 2026-11-17, fixed** (`8bff6a5`,
  `313386d`, `bc5b3cb`; each a case of `what_was_once_translated_wrongly_is_refused_by_name_in_every_mode` in
  `front/tests/tests/refusals.rs`, run at O0, O2 and with `--taint-all`, each seen accepted by the front before
  its fix). (1) A gate whose condition is a conjunction of single qubits took them as controls without the
  check that each was unchanged since it was read (`_Bool old = q; bennett_x(&q); if (old) bennett_x(&y);`
  gave y = 0, C gives 1): both paths now share one check and the program is refused at the read. (2) A
  qubit-dependent atomic update or volatile or atomic read whose result was unused vanished from the device
  program (`__atomic_fetch_add(&cell, (int)q, ...)` left cell 0): every qubit-dependent instruction other than a
  call that has an effect on memory is now refused by name. (3) A `setjmp` in a function with qubit variables:
  a `longjmp` resumes the function along no control-flow edge, so the qubit facts took a read after the
  `setjmp` for the first return's value (0 where C gives 1): refused by name at the `setjmp`. Debt with its
  route (`docs/DESIGN.md`, "Non-local jumps"): resumption edges from every later call and `longjmp` in the facts,
  the unchanged-between checks and the cycle test.

- Independent fp-front testing added two software-rounding witnesses: `lroundl` and `llroundl` on
  unsupported x87 exponent `0x3fff`/significand zero returned INT64_MIN on the device, versus glibc's 0,
  at both `-O0` and `-O2`. **Fixed on 2026-11-17:** the runtime's `lroundl` and `llroundl` follow glibc's
  software bit operations, and the front calls them for long double (`rt/softfloat/README.md`); both
  witnesses run by default and the 132 excluded tuples are compared (all agree).
  A third ignored witness records a native-reference divergence: LLVM 18's optimized bfloat signbit
  returns zero even for -1, while the device and native O0 return the correct 1. This is not evidence
  of an incorrect device sign bit. All three were explicitly run and failed; no production fix in
  this testing pass. The fast pipeline probes retain 4,224 exact powi results, 17,292 rounding
  results (17,028 before the lroundl fix, the rest excluded) and 2,430 classification results across both
  optimization levels, with only the precisely identified bfloat tuples excluded. File/stdin/output admission probes pass. Full scope, counts,
  reproduction and limits: `rt/softfloat/README.md`, "Independent fp-front follow-up".

- Independent conformance testing of the noncanonical x87/input fixes (`front/tests/tests/p0_independent.rs`):
  its five wrong results were fixed on 2026-11-17 and their witnesses run by default: `powi(x, 1)` returns
  noncanonical encodings unchanged, as libgcc does; `roundevenl` follows glibc's software bit operations on
  them (every sign and exponent compared natively); `is.fpclass` follows LLVM's x86-64 expansion mask by
  mask (`isfinite`/`isnan` at `-O0`; all 1,024 masks compared natively, `fp_class.rs`); and, beyond the
  pass's list, `roundl` follows glibc's software bit operations as `roundevenl` does. The documented half and
  bfloat software conversion differences have minimal ignored witnesses, run and observed failing.
  Exact coverage and excluded cases: `rt/softfloat/README.md`, "Independent conformance pass".
- Front input admission (`front/tests/tests/p0_invalid_input.rs`): since 2026-11-17 an ordinary parse
  failure is named "the input is not valid LLVM IR" after LLVM's diagnostic (status 2 as before), and an
  empty input is accepted as the empty module it is in LLVM (`llvm-as` and the verifier accept it; the
  testing pass's witness asked for a refusal, which no document requires), becoming an empty device
  program; a signal inside LLVM's reader (a 44-byte bitcode module with dangling subprogram type metadata
  made its metadata loader segfault) is caught and named the same way, status 2, no device program. A crash
  in the reader on valid input, an LLVM bug, would be named so too: the two cannot be told apart.

- The changed-line mutation scope preview can crash on a diff without generated workspace Rust
  mutants: `python3 scripts/mutate-diff.py origin/main --list` on the Lua probe reports
  `No mutants to filter` then `JSONDecodeError`, because cargo-mutants emits empty stdout.
  Route: handle that output before JSON parsing; standalone experiment workspaces still need their
  own mutation checks (`experiments/lua-probe/README.md`). No mutation pass is claimed for it.

- Removed on 2026-11-17: the fallback oracle compared the four `cells` bytes and the qubit variables only, so
  a stray write just past the array went unseen by both its native and device sides. The fixture's cells now
  lie in a twelve-byte image between guard bytes, and every native and device comparison takes the whole
  image; seeded stray writes before and past the cells are rejected on both sides
  (`front/tests/c/fallback_oracle/README.md`, "Guard bytes").

- A stale `setjmp` record (its frame returned) can match another activation of the same function at the same
  depth and stack address and jump into it (C leaves this undefined; decided 2026-11-16: today's behaviour kept).
  Route if it is ever to fault: an activation counter in the jump record.

- **A partial `sigjmp_buf` copy can select the wrong continuation** (native glibc and musl status 0,
  device 1, empty stdout, at both O0/O2): copying the first 16 bytes between two live savemask-0
  environments preserves the native target's instruction pointer at bytes 56..64, but replaces the
  device continuation at bytes 8..16. Ignored witness, explicitly seen failing:
  `a_partial_record_copy_preserves_the_glibc_continuation` in `front/tests/tests/sigjmp_copy.rs`;
  no production code changed. Route: preserve glibc's byte-level copy semantics in the lowered C
  environment separately from the device record, then enable the witness and sweep more prefix/suffix
  boundaries. The broader copied-buffer evidence hole is narrowed: 576 cases at each of O0/O2 compare
  the musl-linked device with native glibc and native musl (memcpy, struct assignment, two union paths,
  copies in pieces, record-only/record-plus-flag/mask-only partial copies, savemask 0/1/-7, original
  re-saved or not, original/copy targets and changed masks). All device stdout/status matches glibc,
  including the 94 O0 / 92 O2 cases where musl differs. Native musl changes 56 rows between levels;
  glibc and device are stable. Full reproduction and limitations: `rt/musl/README.md`, "Copied jump
  buffers"; retained heavy test and `rt/musl/test-sigjmp.py`. Returned-frame jumps are excluded, as decided.

- Return-address values at and beyond the outermost frame (`0xFFFF_FFFF_0000_0000`, then 0) are kept as they are
  (decided 2026-11-16); native gives other values there, so a program printing them differs from native.

- The exit status is not masked on the device (decided 2026-11-16); native masks it to 8 bits, so corpus
  comparisons compare the masked value.

- Debt: equal-priority constructor order across separately compiled objects follows a native build of the linked
  module, not separately linked objects (C leaves it unspecified). Route: lower startup per unit before linking.

- The `long double` increase is bisected to `8bbb56c`: packed `i80` results and changed round-pack inlining
  add 189/209/20,671 steps in `960215-1`/`regstack-1`/`00204` (normal add/sub probes +9/+10); this buys
  memory-free aggregate returns under qubit control (`rt/softfloat/README.md`).
- c-testsuite `00040` passes at exactly 489,693,622 steps with native output; 97.28% is its repeated `chk`
  board scan, versus 391,839,420 native `-O2` user instructions (1.2497x; `experiments/c-corpus/README.md`).
- A small aggregate result that contains a pointer is still returned through memory, so it is refused under qubit
  control at `-O2` (route: pack it too, after measuring what turning a pointer into an integer costs LLVM's alias
  analysis). A packed struct of 129 bits of bitfields becomes an `i136` and is refused (route: split memory
  operations LLVM widens past 128 bits before emission).

- Pointer-call checks: the worst five GCC increases are +462/+131/+83/+76/+67 steps, of which
  146/43/13/10/6 are compares; the rest is branch/select scaffolding, including folded constant-alias checks.
  `experiments/c-corpus/README.md` counts candidates per call and models unprototyped-only checks and uniform
  wrappers; neither cheaper policy is selected (typed mismatches lose coverage; wrappers write memory).

- The region budget counts device instructions, not the source-fixed unit the North Star asks for.
- A `_Bool` qubit costs 8 qubits.
- A qubit in memory is held as a whole byte, 8 qubits in the simulator (`docs/DESIGN.md`, "Qubits in memory";
  route: cells of single bits, if the count matters).
- Some acceptance decisions in the front rest on one LLVM pass proving an identity; when it cannot, the front
  refuses, which is safe but brittle.
- Variadic calls follow the x86-64 System V convention and clang's inline `va_arg`, for every alignment up to
  LLVM's limit of 2^14 bytes. Above it clang 18 itself writes invalid IR (a `byval` with `align 1048576`; the
  native build crashes). `bennett-front` names such input as not valid LLVM IR, with the verifier's finding and
  status 2 (`front/tests/tests/invalid_input.rs`); it aborted inside LLVM's bitcode reader before when the input
  carried debug info, since the reader verifies while upgrading debug info and stops with a fatal error. A
  fatal-error handler around reading now names the input instead.
- A struct passed by value from a call clang marked `tail` lost the stores that fill its copy once `byval` was
  dropped (a silent wrong result at `-O2` when the callee is not inlined; fixed with the over-aligned variadic
  work, `front/tests/c/byval_tail_call.c`). The front's other lowerings that pass a copy by address (the variadic
  area, values in memory) already cleared the mark.
- A function that uses `stackrestore` cannot run coherently yet.
- A null dereference does not fault.
- `bennett run --arg` refuses arguments for parameters wider than 64 bits (`Executor::new` takes `u64`).
- Floating point: which NaN comes back when several operands are NaNs is unspecified; a `volatile` vector is
  refused. `long double` encodings no arithmetic produces (pseudo-denormals, unnormals, pseudo-infinities,
  pseudo-NaNs) are read as x87 reads them in every operation since 2026-11-16, at 4 to 5 device steps per
  operand (+10.0% to +11.7% steps on the long-double tests, `rt/softfloat/README.md`); glibc's `fmal` and
  libgcc's truncations to `_Float16`/`__bf16`, software natively, read them at face value and still differ
  there (route if that matters: follow each routine's bit tests on such operands, as `roundl` and
  `roundevenl` now do). Where C
  leaves a result open (`fmin` of two zeros, out-of-range conversions) the device follows the native x86-64
  program, so a different native target would disagree there.
- The numbers in `docs/AUDITION.md` are each proposal's own and were not recomputed.
- The implementers' mutation checks found blind spots more than once (a Hadamard-prepared state hid a missing
  negation). A passing suite here is evidence, not proof.

# Part two: decisions, plans and questions, as the old HANDOFF had them

## Decisions the advisor took, 27 to 29 November

Each cheap to reverse and listed in `HANDOFF.md` for the maintainer to confirm or reverse; the newest first.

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
  emitted, written once in `docs/DESIGN.md`; the charge weights and the unchecked gate bound give way to the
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
  `docs/NorthStar.md` is not touched. Reason: nothing measured or tested may be lost by silence.
- **2026-11-28, cost rule.** "No measured table worse" means no row worse in Toffolis, scratch or peak qubits; more
  CNOTs or depth on a row that improves those is reported, not refused (`docs/DESIGN.md` names the resources).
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

## The HANDOFF of 2026-11-28 (through `6e608d2`), moved whole on 2026-11-29

The whole file as it stood before the update for milestone 1, unchanged except that its headings are one level
lower. Its decisions stay in force unless `HANDOFF.md`, "Decisions in force", names a later one; its debts, refusals and
known wrong results of the frozen marker layer are current until that layer is deleted; its landing lists and
review lists are history. Line numbers that other records cite ("HANDOFF 415") are this file's.


Updated on 2026-11-28 through `6e608d2`. Earlier measurements and decisions are in `docs/RECORDS.md`.

### The front end is being rebuilt on handles (2026-11-25)

**The maintainer accepted a new core design for the C front end on 2026-11-25.** Qubits live in the device and C holds
only *handles* to them. Every quantum operation is a call to an external function: allocate, release (the partial
trace), measure, gate, rotation, and `apply`, which names a plain C function and the registers it is applied to. The
front end translates each such call from the call's run-time operands and the device's register table and from
nothing else. It never asks whether a value, a store or a statement depends on a qubit. `docs/HANDLES.md` describes the design.

**How it is built.** `main` has `front/include/bq.h`, the native stand-in and the five programs in `examples/handles`
(the thesis program, Grover over a C predicate, Shor for 15 and for 21, Grover over SQLite). The `bennett-cc` driver
includes `bq-prefix.h` by force in every C unit. It compares the unit's primitive declarations and direct calls with a
driver-built baseline before any optimiser pass, refuses other globals with a primitive's name and removes effect
claims from calls through pointers. After optimising the checked unit, it checks name redirection and the shape of
calls and declarations. `bq.h` is a regular header a program includes where it needs it.

The device has D1–D3, D8 and D9 of `docs/HANDLES.md`. It allocates registers from 1 to 2^32 − 1 qubits wide at
run time and gives each a never-reused `i64` handle. Gates and release accept handles, and gates accept run-time
positions. The rotations `rx`, `ry`, `rz` and `p` accept run-time angles. The phase rotation `p` multiplies
the amplitude of `1` by `exp(i angle)` and leaves `0` unchanged. The fixed gate set includes Pauli `y`.

`bennett-front` still refuses programs that use the seven `bq_*` primitives. Translation waits for the width
query, slice measurement, run-time gate kinds and rotation axes, control lists and the handle form of `apply`.
The C library still needs to go through the checked driver. For the first milestone, the thesis program, Grover
over a C predicate and Shor for 15 must run on the device through the new path, with equal results at `-O0` and
`-O2` and the Toffoli and qubit counts the emitter already reaches. Then comes Grover over SQLite.

**The old layer is frozen: no more patches to code under a qubit (stopped on 2026-11-20).** The old layer is
everything the front decides by asking whether a value, a store or a statement *depends on a qubit*: conditions and
loops on a qubit in the control program, stores of qubit-dependent values into ordinary memory with the exchange the
front adds, expressions the front packages into functions it generates, and the classification of calls as applied.

Do not start, continue or land: the guards step (1c), placement P2 and P3, the register for a value with several
consumers, any further rule, allow-list entry or refusal in that part of `front/src`, or any fix for an entry under
"Known wrong results" below. Those entries stay as they are, with their ignored witnesses. The old layer stays
untouched beside the new path until the milestone programs and Grover over SQLite pass in the new form. Then it is
deleted from `main` in one commit, and this file names the last commit that contains it.

Why it was stopped: every step of 2026-11-18 and 2026-11-19 on this ground repaired the cases a review had found and the next review
found new ones. Refusals of generated programs rose from about 4% to about 11%, and thirteen known wrong results
remain. Ordering patch after patch there was a poor decision by the advisor; it should have been stopped at the
second round and taken as evidence about the design. The cause is not a list of missing cases. Whether a value depends
on a qubit is undecidable when taken by value, and when taken by the program text it is not something a C compiler
preserves: a compiler keeps what a program computes, not how it was written. A front end that rests on that question
has to defend it against every optimiser pass, one patch at a time.

The handle design never asks the question. Work outside the front end continues as before: the device program and the
executor, the gate emitter for applied functions, the OpenQASM output, the C library and floating point, and ordinary
C against native.

### State

The restart of Bennett in one workspace, grown from the thesis program outward: rotate a bit, let ordinary code depend on it,
measure. The earlier `bennett-*` repositories are a read-only archive. Vision: `docs/NorthStar.md`; working design: `docs/DESIGN.md`.
C with the marker interface (`docs/MARKERS.md`) goes through stock `clang` 18, then `bennett-front` (C++ over LLVM 18), which writes a
*device program* (`crates/ir`: ordinary code plus quantum instructions), which the *executor* (`crates/exec`) runs. The executor is a
simulator of the model in `docs/DESIGN.md`. One wire table tracks the simulator's live qubits for both the executor and
the device interface, which has a counter and an OpenQASM 3 writer.
The gate emitter compiles applied integer functions with one step budget for the whole `apply`.
Qubit-dependent choices and loops with a proved pass count can use control gates directly. The counting device uses the emitter, and the simulator offers it through
`--apply-circuit auto` or `--apply-circuit step-machine`. The default simulator evaluates applied functions
directly. The emitter can schedule a single loop through copied call frames with the shared budget. With up to
128 bits in an integer slot it handles bitwise OR, qubit-held shift amounts, unsigned multiplication, and
signed and unsigned quotient and remainder. A reached zero divisor writes `divide_by_zero` to the fault register.
Switches can dispatch on a qubit-held selector. Copied calls accept register types in their signatures. The emitter
uses private byte versions for loads and stores, including bounded addresses held in qubits, and schedules stack
operations and guarded accesses on the same budget. Reached `fault`, `effect`, `exit` and quantum instructions set
the corresponding fault code. The remaining refusals are listed below and in `docs/DESIGN.md`, "Not yet".

What works, one line each (the commit-by-commit table is in `docs/RECORDS.md`, part two):

- The device program (one data structure, reader, writer, validator), the executor with forward and reverse (undo journal) running, `apply`, gates, qubits in memory, and the CLI (`bennett run`, `bennett check`).
- The counter and OpenQASM writer start with one live wire range per register allocation regardless of width.
  The counter also tracks block scratch as ranges and counts peak qubits in 64 bits.
- The OpenQASM writer records its own simulated outcomes. With the same seed it follows `--device simulator --apply-circuit auto`, up to rounding. Runs that exceed `--max-configurations` need `--qasm-outcomes synthetic` to use seeded synthetic bits.
- Measurement uses half-open intervals over the computed weights and skips empty intervals.
- Emitted `apply` dispatches indirect calls among matching function addresses and writes `bad_indirect` for other targets.
- A private-memory wrapper modelling the handle form of `apply` matches the register form for identity, an 8-bit predicate and Shor for 15. Shor matches the hand-built circuit at 1,552 Toffolis and peak qubits of 37 in isolation and 47 in the harness (`docs/DESIGN.md`).
- Whole-register measurements and register-form `apply` inputs and results use `qN` registers and fit at most 128 bits. A non-finite rotation angle gives `bad_angle` (18).
- C front end: ordinary C including variadic calls, 128-bit integers, struct and vector values, intrinsics, computed goto, `setjmp`/`longjmp`, return addresses, constructors and destructors; Grover over a plain C predicate on 8 bits.
- Floating point: `float`, `double`, `long double` over Berkeley SoftFloat 3e (`rt/softfloat`), checked bit for bit against hardware; `_Float16`, `__bf16`, `fmal`, conversions to and from 128-bit integers; complex helpers from libgcc 13.3.0 (`rt/libgcc`).
- The floating-point environment keeps a rounding mode and exception flags for each of SSE (`float`, `double`) and x87 (`long double`). The rounding modes and five ISO C exceptions are exact. The x86 denormal-operand flag, which records subnormal inputs, is outside that guarantee.
- `lroundl` and `llroundl` raise `FE_INVALID` in SSE when a positive operand below 2^63 rounds up to it. The 1,728-case rounding table agrees with native on result bits and flags.
- C library: musl 1.2.5 vendored (`rt/musl`) at the system-call boundary, with its own startup and exit, journalled files, a run-input clock, an entropy image, signals a program sends itself.
- `nanosleep`, `sleep`, `usleep` and `clock_nanosleep` advance the run's clock and return immediately. CPU-time clocks omit elapsed sleep. Undo restores the slept-time counter and `apply` discards its private changes to it.
- Heap exhaustion gives `out_of_memory` (19) when the C runtime's arena cannot hold a request.
- A musl-linked program receives `argc` and `argv` from its run image. `rt/musl/link.py` sets them at link time.
- Real C programs against native, standard output and exit status (`experiments/c-corpus/README.md`): GCC torture tests 1,574 agree, 1 refused by name; c-testsuite 219 agree, 1 over the step budget; GCC `ieee/` 67 agree; none wrong or crashing.
- The independent device-language reference (`crates/exec/tests/device_reference`) compares results or named faults, steps, memory, output, live registers and held bytes, and classical frames at checkpoints. It compares reduced density matrices, which describe the state of the remaining qubits, and checks that each sampled outcome is possible and leaves the expected state. It covers wide registers, run-time rotations including `p`, handle allocation and release, run-time positions, and step-by-step undo.
- SQLite, unmodified, as a SQL oracle: run, reversed exactly, Grover amplitudes checked at N = 16 to 512; and applied from C to a key that depends on a qubit register (`experiments/sqlite-on-device`). Lua 5.4.9 through musl (`experiments/lua-probe`). C North Star rungs 1 to 3 pass (`experiments/northstar-ladder`).
- `apply` from the C marker interface: a call whose arguments depend on a qubit, to an ordinary function, is applied whole with one budget. Its writes are undone and only its result survives.
- Code under a qubit (code whose control flow or stored value depends on a qubit): code without gates writing qubit variables is one `apply` (rule B); a gate loop with an ordinary trip count stays a loop (rule C); stores into memory at a definite address keep their value in qubits at the bytes (rule A); an overwrite that cannot be erased is kept with a warning. Two default-family randomised runs against native C on `4cc6a0d` made 21,788 and 12,940 comparisons with no mismatch (`front/tests/tests/qubit_differential.rs`).
- Ten automatic checks and an opt-in pre-push hook (`docs/CHECKS.md`).
- `mark` and `rewind` are gone; `f81a70a` is the last commit that contains them.

#### Known wrong results on `main`

The ignored witnesses are in `front/tests/tests/coherence_regressions.rs` unless named otherwise.

- Merging ordinary and qubit-dependent stores at clang `-O2` makes both paths leave qubits in the byte. Native C returns 2 and the device faults with `qubit_memory_access` (`a_constant_store_selected_by_a_condition_keeps_the_byte_ordinary`).
- Folding an ordinary guard into a qubit-dependent condition makes the device enter a gate loop that C skips. The device never finishes the uncounted loop and issues 2^32 passes for the counted loop (`a_folded_guard_keeps_an_endless_loop_from_running`, `a_folded_guard_keeps_a_counted_loop_from_running`).
- A8. A copy of a stack local reads its shadow before any qubit-dependent write on that path and makes the caller's ordinary read fault (`an_ordinary_copy_of_an_unwritten_local_stays_ordinary`).
- A9. A write behind an ordinary condition counts even where the condition skips it, so a later copy reads the shadow and the caller's ordinary read faults (`a_write_behind_an_ordinary_condition_in_a_qubit_arm_does_not_hide_a_later_copy`).
- A10. A write after a measurement is used to place an earlier exchange whose opening load faults on held bytes (`a_write_after_a_measurement_does_not_place_the_earlier_exchange`).
- C1. Even when every path writes, opening an exchange faults if an earlier call left the bytes holding qubits (`a_store_into_bytes_an_earlier_call_left_holding_qubits_does_not_fault`).
- Computing one value in separate generated functions for two consumers can give them different frame addresses or different bytes of a local pointer (`one_call_feeding_two_consumers_gives_one_value_in_each_shape`, frame and pointer cases).
- A delayed applied call reads a live caller's local after a second helper writes it. Native C returns 1,541 and the device returns 2,569 (`a_call_reads_its_callers_local_before_a_later_write`).
- Two consumers apply the same generated function on opposite sides of a write to a live caller's local, so the second reads the changed value. Native C returns 771 and the device returns 1,795 (`two_consumers_keep_the_value_read_before_a_caller_local_changes`).
- Under `--taint-all`, `x ^= f(q)` with a known nonzero start uses different generated functions to compute and clear the value. The return-address witness leaves 7 in the cleared word (`a_known_nonzero_xor_start_clears_a_frame_dependent_value`).
- After clang `-O2`, a write through a `restrict` parameter or a `memcpy` from a qubit variable can still make a skipped guarded read fault (`a_write_through_restrict_preserves_a_later_read_guard`, `copying_from_a_qubit_variable_preserves_a_later_read_guard`).
- R12–R15. The keeping calls miss equal choices made by a structure copy, an equal-pointer join, a store through a pointer, or a helper storing in both arms. The join is folded before classification and a later applied call runs as ordinary code (`front/tests/tests/sealed_operations.rs`).
- S1. A program function named `bennett.exchange` or `bennett.holds.<n>` is mistaken for the front's own, crashing the front or dropping the call (`front/tests/tests/sealed_operations.rs`).

### How to check it

Run each in the foreground, from the repository root (`CARGO_BUILD_JOBS=3` on the shared laptop):

- On `5b65ac4`, `cargo test` passed 769 tests with 0 failures and 16 ignored. The ignored tests name their reasons, including heavy reference runs, generated runs and defect witnesses. The suite needs no LLVM. The optional OpenQASM syntax check was skipped because the pinned parser was unavailable.
- On `5b65ac4`, `front/test.sh` passed 505 tests with 0 failures and 58 ignored. The ignored tests name their reasons, including the fallback oracle's waiting test, the SQLite acceptance, North Star ladder runs, musl-linked checks that need `rt/musl/build.py` first, heavy runs and defect witnesses. The script requires LLVM 18, clang 18 and CMake. It also compiles the C++ header and classifies the 88 LLVM attribute kinds.
- `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` both passed on `5b65ac4`.
- `scripts/check.sh` runs all four plus the tree guards (`docs/CHECKS.md`).
- Randomised differential run, 15 minutes, ignored by default: `BENNETT_RANDOM_SEED=0x87196caa251d0f43 cargo test -p bennett-front-tests --test qubit_differential long_randomized_differential -- --ignored --exact --nocapture`.
- Applied SQLite, ignored (needs the SQLite sources): `SQLITE_DIR=<amalgamation directory> front/test.sh --test sqlite_applied -- --ignored --nocapture`.
- Library and corpus runs: `python3 rt/musl/build.py`, then `python3 rt/musl/test.py`; corpora in `experiments/c-corpus/README.md`.

### The model in ten lines

`docs/DESIGN.md`, "The model", has the definitions and the argument; in short:
1. A device program is ordinary code that issues the operations of the standard quantum circuit model, plus one construction, `apply`.
2. A qubit is a two-level system; a register is a numbered group of qubits read as an integer; a basis configuration is one definite value of every register; a state assigns each configuration an amplitude.
3. Ordinary code is integer arithmetic, memory, jumps, calls, console output and stop; every step is a total function of the machine state, with named faults (codes 1 to 31) where C would be undefined.
4. `qalloc` gives a fresh register of qubits, all 0; a gate is a unitary on the amplitudes, with control qubits; rotation angles are any finite `f64`, which a device with a finite gate set approximates.
5. `measure` turns qubits into an ordinary value; a gate or a measurement may name its qubit by an ordinary memory address (a derived form, defined by its expansion).
6. `qfree` of a live register outside `apply` is the partial trace: the register is dropped unexamined, whatever it holds, and the other qubits keep the state they have without it. An invalid handle gives `dangling_register` (9), and any `qfree` inside `apply` gives `quantum_in_region` (8).
7. Ordinary code never sees a qubit: a `load` or `store` of a byte that holds qubits is the named fault `qubit_memory_access` (code 17).
8. `apply @f(args) -> out, fault budget B` is the one bridge from qubits to ordinary code: for each definite value of the argument registers, run `@f` (ordinary code) for exactly `B` steps on a private copy of memory, XOR its result into `out` (or its fault code into `fault`), and discard the private memory.
9. `B` is one bound for the whole applied function, its loops and calls included; a device can carry it out by keeping each previous state, copying the result out and running the steps backwards (about `B + 1` steps forward plus the copy and the inverse steps).
10. Forms beyond these (`call_indirect`, `setjmp`, `longjmp`, `exit`, qubits in memory) are defined by a straightforward expansion into them; the compiler inserts no measurement the program did not write.

### Decisions in force

The newest decisions appear first.

- **2026-11-28, declaration baseline (advisor, cheap to reverse).** The driver compiles its own baseline using the
  declarations file by its own path, with an environment limited to `PATH`, `TMPDIR` and
  `CLANG_NO_DEFAULT_CONFIG=1`, and without configuration files, include paths or user content options. It
  forwards only code-generation options in the closed forms listed in one table. Each unit and its baseline
  are read in separate LLVM contexts. A unit that differs from the baseline is refused by name. The interface
  translation follows this step.
- **2026-11-28, forced declarations (advisor, cheap to reverse).** Force only `bq-prefix.h` into every C unit.
  Programs include `bq.h` as a regular header. It includes the prefix under its guard and keeps its own
  `<stdio.h>` and `<stdlib.h>` includes.
- **2026-11-27, primitive declarations and calls.** Before any optimiser pass, compare the compiled unit's primitive
  declarations and direct-call attributes with a baseline, refuse other globals
  with primitive names, and remove effect claims from pointer calls. Unused and type-only declarations that emit
  nothing are accepted. After optimisation, check name redirection and call and declaration shape. Only modules
  marked by the new driver get callable device addresses for primitives. Trust claims about a program's own
  functions as clang does. See section 4 of `docs/HANDLES.md` and "The declaration check" in `docs/DESIGN.md`.
- **2026-11-27, device operations.** Lower each interface call to one device instruction with run-time operands,
  including gate kind, rotation axis and angle, handle, position, control list and the applied function. A quantum
  operation inside an applied function gives code 8 before any other check. Use `y` as gate 2 and OpenQASM's `p`
  for the phase rotation, which multiplies the amplitude of `1` by `exp(i angle)` and leaves `0` unchanged.
- **2026-11-27, handles and layouts.** Number `i64` handles from 1 in successful allocation order and never reuse
  them. Widths and positions are run-time values. Slices consume no handle, `qwidth` queries a register's width,
  and control lists come from memory. A control entry is 16 bytes (handle, qubit). An `apply` field is 40 bytes
  (handle, lowest qubit, width, byte offset, direction 1 for input or 2 for output). Each member is a little-endian
  `u64`, aligned to 8 bytes. Use codes 20–24 (`bad_width`, `out_of_handles`, `bad_range`, `bad_gate`,
  `bad_argument`) and the widened meanings of 9 and 10 in `docs/HANDLES.md`.
- **2026-11-27, header names and checks.** Keep `bq_` and `BQ_`, linker names equal to the C identifiers, gate
  codes 1–8, rotation codes 9–12 and guard `BENNETT_BQ_H_INCLUDED`. `BQ_IN` and `BQ_OUT` check that the slice fits
  the member named. Keep one weak definition of the scope list for the whole program and check its merge with the
  linked C library.
- **2026-11-27, named stops and fault reporting.** The only primitives for named faults are `__bennett_out_of_memory` and
  `__bennett_bad_argument`, each with its own code inside `apply`. The scope list grows until allocation fails,
  and `bad_argument` covers a scalar slice over 64 qubits and an unmatched scope pop. Leave codes 25–31 free.
  On a fault, `bq_faults_check` reports on standard output and exits with status 4. Keep that output until the
  runtime supports standard error.
- **2026-11-27, block placement and budgets.** The device places the block from its size and the live stack and
  heap. Try the highest 16-byte-aligned start at which the block ends at or below the call's stack pointer. Keep
  link-time arguments and build definitions for `BQ_BUDGET(name)`. Decide whether to pass budgets as run
  arguments when the device reports steps per `apply`.
- **2026-11-27, musl allocation.** Requests musl can reject from their arguments alone return null with the native
  error. A request the arena cannot hold gives `out_of_memory` (19). Fix the reserved-name witnesses with the new
  driver.
- **2026-11-27, floating-point environment.** SSE and x87 carry separate modes and flags. Guarantee exact rounding
  modes and all five ISO C exceptions. Carry the denormal-operand flag outside that guarantee and document its
  gaps. Refuse a strict function that holds any 16-bit floating value by type. Keep the generic `fesetenv` stop
  until each unsupported setting has a name.
- **2026-11-27, wires and OpenQASM comments.** Keep the shared wire table for simulator register allocation and
  the device interface. Address the remaining storage debts there. Use ranges in OpenQASM discard and
  `release_zero` comments so even wide registers can be recorded without listing each qubit.
- **2026-11-27, emitter proofs.** Use one value identity across all proofs, including retained and complemented
  copies. Do this before further cost reductions and keep the three review cases as regression tests.
- **2026-11-27, native comparisons.** The native stand-in compares applied functions that compute on the block and
  ordinary memory, allocate successfully, produce results independent of numeric addresses, and return without
  calling an effect, exit or interface primitive, registering a handler or using buffered output. Keep generated
  comparisons in that class and the named stop for functions outside the stand-in's table of function entries,
  including native library functions such as `free`. Use the device as the reference from the first milestone.
- **2026-11-27, handle proofs.** Publish them as a second paper after the declaration check lands and after
  re-checking the width query, phase rotation, named stops, width checks, layouts and the declaration claim under
  linker names.

- **2026-11-25, the core of the C front end.** Qubits are handles, every quantum operation is an external call, and
  `apply` names a plain C function (the section at the top). `if (q) { ... }` and `y = q + 3` leave the language: the
  programmer names every point where qubits meet ordinary code. Shorter notation may be added in two ways only: a
  library in ordinary C that calls the interface, or a form expanded at source level, before any compiler pass, by a
  rule that looks at that form alone. A store that depends on a qubit still makes the bytes qubits (2026-11-17); it now
  happens in the private memory of an applied function, not in the control program's memory.
- **2026-11-25, the old layer.** Frozen now. Deleted from `main` in one commit once the milestone programs and Grover
  over SQLite pass in the new form. The device forms that served it (bytes holding qubits, gates and measurements at a
  memory address) stay in the device language.
- **2026-11-25, the interface before anything depends on it.** One revision of the header first: a query for a
  register's width, a phase rotation (so that a routine stays right when run under a control), control scopes that
  combine with the short forms for scalar functions, and a helper for fault registers. A step budget comes from a run
  that reports the steps used, not from a guessed constant.
- **2026-11-25, choices the proofs left open.** The private memory of an `apply` is placed before the input is
  written, at the same address for every input, aligned to 16 bytes. Addresses have one concrete 64-bit layout, and
  the loader's choices are fixed by the device. The builders of the scalar forms check explicitly that a slice has at
  most 64 qubits. Every implementation of `apply` returns its scratch qubits to 0. A quantum call inside an applied
  function has the device language's fault code 8 (one numbering). The control-scope library's failures (a pop
  without a push, overflow, no storage) are named stops of the run. musl takes its declarations of the output and exit
  primitives from the header. The claim that no program is refused for how it uses the interface is verified again
  with linker names in the first step's review.
- **2026-11-25, emitter choices ratified.** The five provisional choices stand, each widened only when a measured
  program needs it: the single-loop proof recognises one conditional test with straight continuing and exiting routes;
  the simulator evaluates applied functions directly by default and uses emitted gates with `--apply-circuit`;
  constant operands are proved conservatively; copying calls stops at 16,384 slots and program points with a refusal
  by name; width analysis traces at most eight argument qubits and 2^20 attempts, then falls back to full widths.
  The two limits are derived from the program's own work count when a measured program reaches them.

- **2026-11-20, sampling.** Each interval includes its lower endpoint and excludes its upper endpoint. Empty intervals are skipped.
- **2026-11-20, return addresses.** Keep the named `retaddr` refusal in emitted `apply` until it can read both suspended and copied call frames.
- **2026-11-20, wide registers.** Allow widths from 1 to 2^32 - 1 with the existing syntax. Refuse `measure` and `apply` operands wider than 128 qubits by name.
- **2026-11-20, addresses held in qubits.** Select immutable versions of private bytes under each candidate address's control.
- **2026-11-20, store cost.** Storing a value proved definite by the emitter's constant analysis costs no gates or qubits. Missing proofs can increase cost while preserving the result.

- **2026-11-19, D1.** A gate loop under a qubit-dependent condition is issued in full. A loop that continues indefinitely once entered continues indefinitely on the device. The front warns when LLVM finds no pass count.
- **2026-11-19, D2.** The language's meaning is guaranteed for C compiled with the project's flags. The front translates other IR as supplied.
- **2026-11-19, D3.** The device may omit a computation's fault on a path where nothing consumes its result.
- **2026-11-19, D4.** A value depends on a qubit at a place in the text if some path to that place computed the value from a qubit.

- **2026-11-18, proved loop counts.** The gate emitter may use a pass count proved from the program at any nesting depth. Within an applied function only one loop may use a count derived from `budget B`. An inner schedule may never be repeated for each outer slot using budget-derived counts.
- **2026-11-18, dropping bytes that hold qubits.** Add a device instruction that drops the bytes' qubits unexamined by partial trace, as `qfree` drops a register.
- **2026-11-18, rotation angles.** A rotation may take an ordinary value computed by the control program as its angle. Add this to the device language and C markers.
- **2026-11-18, in-place form.** The device language may add a form that replaces a register's value with `f` of it given the inverse `g`, after the unfused Shor program is measured. "in place is an extra form is fine; I would hope that optimising passes will get so good in future they find these opts themselves."
- **2026-11-18, wide registers and held objects.** The device language will allow registers wider than 64 qubits and objects that hold qubits over more than 8 bytes, before Shor above 64 bits.
- **2026-11-18, addressed arguments to `apply`.** When C functions can take qubits through pointers, add an argument form for bits at an address, defined by copying into a register, applying the function, then undoing the copy.
- **2026-11-18, the coherence guarantee.** The class may grow to include the named shapes covered by the state-comparing randomised test and may never shrink. Each shape is marked proved or tested only. "i prefer that proofs are additionally supplied for every added shape. This must be listed as future work. any shape admitted without proof must generate a warning or sth so we know it might become unsound (warning only in case of missing proof)"
- **2026-11-18, writes inside an applied call.** Undoing the writes is a permanent rule of the language. Write calls that must share state as one applied function.
- **2026-11-18, Shor benchmark.** Both Toffoli count and peak qubits must be within a factor of two of a textbook-class hand-built circuit using the same registers. Windowed circuits are the stretch target. "i hope once our optimisation passes get better we can automatically exploit measure reuse etc and actually match the textbooks"
- **2026-11-18, proof paper.** Publish it under `docs/` after marking the sections on removed machinery and settling the licence of its proof style file.
- **2026-11-18, gate loops with a carried value.** Build the table of control bits first for constant counts whose table fits in 64 bits. Then cover any ordinary count by recomputing the decision with one small `apply` per pass ("definitely exted to (b) as well").
- **2026-11-18, definite values from bytes holding qubits.** The front refuses ordinary reads and asks for a measurement written by the programmer.
- **2026-11-18, bytes an earlier call may have left holding qubits.** A new store under a qubit starts by reading the bytes as ordinary memory, which faults as `qubit_memory_access` if they still hold qubits.
- **2026-11-18, pointer arguments from the host.** Refuse by name where pointers to an externally callable function may alias bytes that hold qubits.
- **2026-11-18, applied-call diagnostics.** Keep the refusals for an unused result from a call that may write memory and for two such calls in one computation when one may write. Keep the warning at direct callees, extending it and building the per-call register route as programs need them.
- **2026-11-18, strict mode options.** Keep both `--machine-meaning` and `--allow-region-faults`.
- **2026-11-18, NaN payload agreement.** Two NaN results agree when each carries a NaN payload from an operand, quieted if needed, or from the default NaN. The signs may differ.
- **2026-11-18, hexadecimal printing.** Match glibc's `printf("%a")` for subnormal doubles. Low priority.
- **2026-11-18, fault codes.** Leave 11 and 15 unused and preserve existing numbers.
- **2026-11-18, names from removed machinery.** Rename the remaining names when changing that code for another reason.
- **2026-11-18, unlanded branches.** The advisor lists each and deletes those that only concern removed machinery.
- **2026-11-18, large files.** Split each only when it is next changed for another reason.
- **2026-11-18, pebbling repository.** Keep its history as it is.
- **2026-11-18, the next target.** The first gate-generation target is an ideal machine with one- and two-qubit gates and the Toffoli gate, qubits allocated and measured on demand; the benchmark is Shor's algorithm written as plain C, compared with hand-built circuits; loops come early.
- **2026-11-17, code under a qubit (about 15:35 UTC).** "I like the philosophy of Soeren Wilkening: 'everything is quantum: if it is in a classical config, and only classical stuff happens, we can approx it as classical. as soon as quantum touches it it becomes quantum' measurement is the antithesis of that philosophy." So: a store whose value or execution depends on a qubit makes the bytes hold qubits (the value is applied into a fresh register and exchanged with the bytes by gates; the register is cleared when its old content can be recomputed); an overwrite that cannot be erased is accepted, the old value kept in spare qubits released by `qfree`, with a warning and the count; measuring bytes at an address makes them ordinary memory again; the compiler inserts no measurement anywhere.
- **2026-11-17, loops under a qubit.** Code without gates whose control flow depends on a qubit is one `apply` with one budget. A loop containing gates keeps the ordinary trip count written in C. The front preserves the loop as written. The 2026-11-18 decision specifies when to compute a table of control bits and when to recompute a decision on each pass.
- **2026-11-17, memory written under `apply` (about 13:40 UTC).** "ok I accept rule 1 in the following sense: sqlite. I want to be able to apply sqlite. I understood that to be entirely possible by ensuring all memory allocs are *also* simulated and applied": writes made by code run under `apply` do not survive it, only the returned value does; the runtime (allocator, files, clock, entropy) is ordinary device code, so it is undone with the `apply`.
- **2026-11-17, step bounds.** "I 100% definitely require the capability to run unbounded classical loops depending on input under apply." Inside `apply` there is exactly one bound, `budget B`, for all its steps, loops, nested loops and calls included, never one per loop; `B` may be computed at run time. A fixed step bound outside `apply` is not a limitation to state ("same holds for normal computation").
- **2026-11-17, derived forms and angles.** "If the front emits more, that is also probably fine, as long as the map to 1-9 + apply is obvious, or straightforward." Rotations by any angle are in the gate set: "there really is no harm in arbitrary angles".
- **2026-11-17, goals, not started.** "a lean proof of the executor is a medium term goal"; "partial functions are probably fine in the standard way" (on each step being a total function of the machine state).
- **2026-11-17, the model.** `qfree` is the partial trace ("qfree can only mean partial trace. I don't see how measuring is stable here: what if nonzero has tiny prob?"); `mark` and `rewind` are removed (last commit with them `f81a70a`; their proved narrow static form, each mark paired with its rewind in the text, can come back later with its test attached); gates and measurements on memory bytes keep their plain form ("ok keep plain form"); ordinary code touching a byte that holds qubits is a named fault ("yes, it should be a fault to read qubits").
- **2026-11-16, `apply`, `qalloc` and `qfree` are not retired** until the maintainer decides otherwise: the forms may suit front ends for other LLVM languages.
- **2026-11-16, the coherent class** (updates guaranteed to stay coherent) is documented in `docs/DESIGN.md`, "What is promised about coherence", and may never shrink. The 2026-11-18 decisions specify how to grow it and the NaN payload rule.
- **2026-11-16, the device.** The clock is a start value given to the run plus the number of clock reads; entropy is a seeded byte image given to the run; both are inputs of the run. `measure iN [ADDR]` takes an address. Fault codes are 5 bits wide; every `longjmp` that finds no valid record is `bad_longjmp` (16); a record held in qubits that disagree stays a fault.
- **2026-11-16, C.** All six complex helpers come from libgcc (so the device equals the corpus's native reference); calls through function pointers keep the full check; a stale `setjmp` record keeps today's behaviour; a copied `sigjmp_buf` follows glibc; return-address values at and beyond the outermost frame stay as they are; the floating-point environment stays a named fault (rounding modes and flags become real through SoftFloat's state later); the exit status is not masked on the device; `front/include/bennett.h` is includable from C++.
- **2026-11-16, how work is done.** Ten automatic checks (`docs/CHECKS.md`) and test-writing rules (`docs/DESIGN.md`, "Tests").
- **2026-11-15, floating point is Berkeley SoftFloat 3e** behind the libgcc names, swappable at link time; Bennett.jl's branch-free routines stay a later cheaper alternative, to be checked bit for bit against it.
- **2026-11-15, the C runtime boundary.** Console output from C is `void __bennett_effect(char)` (an ordinary call); `exit v` ends the run from anywhere (`_Noreturn void __bennett_exit(int)`); the C library is musl 1.2.5 at the system-call boundary, anything not implemented traps by name. Zero-filled data is a compact `zero N` item in the text form.
- **2026-11-13.** Coverage must end at 100%: no refusals in the end unless physics forbids it, and then the reason is stated; a "not handled yet" is a debt. Classical results are exact; coherence is guaranteed for a documented class and for anything un-run, elsewhere unspecified with a warning. Channels (partial trace, measurement by effects, noise) belong to the finished Bennett and nothing built now may make them impossible to add. The North Star was reviewed (13 kept, 10 reworded, 3 struck: `docs/NorthStar.md`).

### Recent landings

The 27–28 November landings after `215060e` went through `6e608d2`.

- **Front end.** `bennett-cc` checks LLVM units before optimisation, then checks redirection and shape after it
  (`2b07c43`, `6a8dedb`). The forced prefix and isolated baseline close the gap where inputs read before the forced
  includes could affect both sides of the check (`037ea30`, `5b65ac4`). The attributed indirect call in
  `out_of_memory.rs` now faults with `out_of_memory`, and the ifunc is refused by kind. Removing effect claims in
  `bennett-front` kept the same step counts in the SQLite acceptance. In c-testsuite the outcomes stayed the
  same and one program took 30 more steps (`6f5476e`).
- **Device.** `p` runs in the executor and the OpenQASM writer (`6c54c57`, `0402ad9`). Integer handles, dynamic
  widths and positions landed with tests for handle validation and stale register slots (`883fe1a`, `7997ba1`,
  `72e705b`, `fac8831`). Brute-force step tests cover computed angles and `p`. The counter and OpenQASM writer
  track register allocations as runs, and the counter does the same for block scratch (`8dd6281` through
  `04c1f22`). Pauli `y` landed as a fixed gate with register and memory qubits, OpenQASM output and a check of
  its count with two controls (`c638b66`, `6e608d2`).
- **Emitter.** Proofs use one value identity for retained and complemented copies (`abe6971`, `92afd77`). The
  modular exit proof uses the entry test that was reached. When that proof first makes an in-place circuit
  eligible, the emitter compares the finished circuits and keeps the prior one on a tie or resource trade-off
  (`94e2468`, `305ffbb`, `70c315e`).
- **Runtime.** Sleeps advance the modeled clock, copy the entire request before validating its fields and leave
  a program's own `timer_create` callable (`4a18a56` through `2cfe590`). The rounding fix and directed comparisons
  cover `lroundl` and `llroundl` at the signed 64-bit boundary (`a6e07d3`, `e1c0f87`).
- **Testing.** Independent checks cover wide device states, computed rotations, sampling and wire reuse
  (`4963974`). The reference now covers wide registers and allocation stops (`b1b49e4`), and handles, positions
  and undo (`f51bb02`). The wide-register tests verify the child's address-space limit (`915be26`). Generated C
  units exercise the driver's call preservation and refusals at six optimisation levels, with 192 compilations
  by default and 1,152 in the sweep (`e9353b0`).
- **Floating-point and tooling checks.** Independent tests cover rounding modes, flags and the two floating-point
  units (`084993d`). The hand-built Shor counts are pinned at 1,552 Toffolis and peaks of 37 and 47 qubits for 15,
  and 9,240 Toffolis and peaks of 40 and 50 for 21 (`205721f`). The mutation runner preserves bytes and exit
  status and rejects non-finite JSON numbers (`a84aee4`).
- **Design record.** The maintainer's 27 November decisions are recorded here and in section 13 of
  `docs/HANDLES.md` (`1c0eb6c`).

Sixty-three commits landed after `0e947c1`, through `c63481a`. The additions are in "What works" above.

Twenty commits landed after `8554590`, through `7db3a1f`.

- Emitted `apply` handles `fault`, `effect`, `exit` and attempts at quantum instructions (`2e811e1`, `32931f1`, `8c03cda`). Copied call signatures support register types (`c7f0bcc`, `13c72ac`, `391b5da`).
- Private memory covers definite addresses (`f0caa7c`, `b2b4719`, `d1a1678`, `6275b57`), guarded accesses and stack operations (`14bf86e`, `18ebe0e`), and addresses held in qubits (`ebcfac1`, `7db3a1f`). The definite-address work also covers exhausted wire numbering and stores of proved constants.
- The independent `apply` reference adds OR, shifts, division and remainder, switches, direct and indirect calls, and stack operations. It agreed with the executor in 808,128 and 777,728 generated comparisons (`672d238`, `ae54f70`).
- OpenQASM records simulated outcomes, offers synthetic outcomes on request, checks the distinction between T and T-dagger, and prints the `apply` report after publishing the file (`bc8f8e2` through `514b63a`).

Since `814b6bf`:

- Gate loops under qubit-dependent conditions run ordinary code from an allow-list. The front refuses other operations by name, including held-byte loads and divisions without a nonzero proof, and warns where LLVM finds no pass count (`0c12459` through `e495eff`).
- The front checks that an added exchange runs only on paths with a qubit-dependent store and refuses placements by name when the check fails (`023fd0b` through `55a0730`).
- The gate emitter saves decisions for a single loop through copied calls, exercised by C Collatz (`83dea21` through `b7f9c82`).
- Shor period finding for 15 and 21 from plain C uses in-place modular multiplication and matches the hand-built Toffoli and peak qubit counts (tables in `docs/DESIGN.md`, `0b36920` through `3d230dd` and `7ba1c68` through `c7d8629`).
- `bennett run --device qasm --qasm-output FILE` writes OpenQASM 3 (`59c3739` through `fa8c4fb`).
- The randomised test has four opt-in families for calls that write globals, mixed stores, guarded loads, and gate loops with divisions or reads (`bc97141` through `810b786`, `3df7752` through `fc34628`).

Since `c5bd22a`:

- The emitter supports bitwise OR in applied functions (`f4b07e1`).
- Shift amounts can be held in qubits (`b90a6c1`, with review fixes in `2da8685`).
- The emitter supports quotient and signed remainder, with a named divide-by-zero fault (`b1e545f`, `2da8685` through `ba6a1df`).
- A switch can dispatch on a selector held in qubits (`a3aa23a` through `e1d5320`).
- Rules R1, R3 and M use one generated function for computing and clearing an evaluation, require the same stack pointer on replay, and refuse moving reads of return or frame addresses that would see a generated frame (`2800123` through `d34168f`).
- Rule O classifies before the optimiser and seals classified instructions for every pass. The dropped-argument witness now agrees with native C, and the merged-call case is refused by name (`84fd8d6` through `9be4544`).
- Placement P1 starts a held-byte exchange at the store that needs it or at the entry to code under a qubit that contains the store. It refuses placement unless every ordinary path writes every byte and the paths agree where they meet (`d001914`).

### Unlanded branches

- `wip/o19-device` has run-time gate kinds and rotation axes, slice measurement, the per-`apply` step report, `qwidth` and control lists. The steps are in review or need fixes.
- `wip/o19-copyin` copies system-call structures in and out whole and checks the count and offset for `pread` and `pwrite` in Linux's order. It passed review and is queued to land.
- `wip/o19-libcc` builds the C library through `bennett-cc` with the forced prefix and checks that linked units share one weak object. The fixes are under review.
- `wip/o19-reachbuild` holds the emitter's shared reachability and work accounting.
- `refs/archive/2026-11-28/wip/o19-emitdebts` (`2e12948`) holds withdrawn emitter work. Scheduling literal callees first increased compile work on unreachable code, and the separate proof-allowance fix introduced a new refusal and increased compile work.

#### Placement notes from the frozen layer

A rejected rule treated a call's result as chosen by qubits alone whenever its callee depended only on its arguments. It accepted a helper that XORed a value with its own copy and always returned zero.
The proof must establish what the callee computes. Functions marked `memory(none)` can legitimately read constant tables, so those reads must stay eligible. The rule needs independent review.

### Next steps

Read the section at the top first. Nothing in this list changes the old layer. The five lines run side by side.

1. **Front end.** Make the baseline's option reader skip the value of `--config`. Document that a quoted
   `bq.h` beside the unit or on a `-iquote` path wins, followed by the driver's folder and then user `-I`
   paths. Require the driver's mark on each function of a handle program once the checked C library build
   lands. Lower the calls as the remaining device forms land.
2. **Device.** Re-check and land run-time gate and rotation codes, slice measurement, the step report,
   `qwidth` and control lists. Then build the handle form of `apply` (D10–D14).
3. **Emitter.** Use one reachability and work account for proofs. Re-measure the modular-loop compile work and
   support the handle form of `apply` after the device implements it (D17).
4. **Runtime.** Land the structure copy-in and copy-out changes and their error-order tests. Build musl with the
   checked driver and verify the weak definitions across linked units on that path.
5. **Testing.** Extend the independent device reference to `y` and the remaining forms as they land. Compare the milestone
   programs at `-O0` and `-O2` and check the emitted counts once the handle calls are translated.

Not to be started: the former steps on ordinary guards (1c), placement P2 and P3, and the several-consumer register.

### What is refused, and what removes it

| Refused today | What removes it |
|---|---|
| Emitted `apply` using recursive calls or more than 16,384 copied slots and program points | Shared call frames and return positions |
| An indirect call in emitted `apply` whose address facts admit an impossible recursive target | Track sets of possible addresses at joins |
| `retaddr` inside emitted `apply` | Supply the suspended callers' return sites and derive return sites for copied calls |
| `setjmp` and `longjmp` inside emitted `apply` | Private memory and non-local control transfer |
| A varying-address load or store in emitted `apply` whose span cannot be proved to fit in a declared memory region | Prove the range or declare the full span |
| A whole-register measurement or an `apply` input or result wider than 128 qubits | Copy or exchange the needed qubits into a narrower register (`docs/SYNTAX.md`, "Registers are not integers") |
| Remaining runtime operations: locks, links, directory enumeration, block transport, permissions and metadata, image loader | The runtime debts below |
| A sleep that waits on the process CPU clock, a duration or target of 2^64 nanoseconds or more, or a valid sleep on an alarm clock | The process CPU clock never reaches a future target while sleeping. Larger values need a wider clock, and alarm sleeps need a model of wake-up support. See "Sleeping" in `rt/musl/README.md`. |
| Sleep requests that reach past the end of device memory | Give the runtime the device memory size so it can return `EFAULT` where the device currently stops with `out_of_bounds` |
| Timers (`alarm`, `setitimer`, `timer_*`, `timerfd`) | Record expirations on the run's clock, dispatch signals and track timerfd expiration counts (`docs/DESIGN.md`, "Files, clock and entropy at the musl boundary") |
| A call through another prototype where x86-64 does not determine what is read (upper half of a 32-bit value, a missing argument that is read, an integer from a floating-point register, a variadic floating-point argument without `%al`, a narrow argument not extended as the callee relies on); `musttail` with a by-value argument | Nothing: the native result is not determined (`docs/DESIGN.md`, "Calls through a prototype") |
| A qubit-dependent call of a function that uses `setjmp`; a `setjmp` in a function with qubit variables; a function that uses `stackrestore` run coherently | The front's own effect summary of `setjmp`; resumption edges from every later call and `longjmp` in its facts (`docs/DESIGN.md`, "Non-local jumps") |
| `__float128`; `powi` on `_Float16`/`__bf16`; a `volatile` vector | Wider operations and vector lowering |
| A strict function holding a `_Float16` or `__bf16` value | A determined native result across optimisation levels |
| `fesetenv` with unmasked exceptions, non-extended x87 precision, flush-to-zero, denormals-are-zero or reserved MXCSR bits | Carry the supported modes and traps in the runtime's environment, and continue to refuse reserved bits |
| A floating-point operation that reads the subnormal mode in a function promising a non-IEEE mode (`-fdenormal-fp-math=preserve-sign`, `positive-zero`, `dynamic`, or the `-f32` forms) | Carry the subnormal modes in the floating-point environment and compare with native code run under MXCSR DAZ/FTZ |
| Programs that use the seven `bq_*` primitives | Land the remaining device forms, then translate the calls in `bennett-front` |
| Stores into memory in code under a qubit that also has gates; a held object of more than 8 bytes; an access touching held bytes only in part; a position not constant outside code applied whole; an object the front cannot name (a pointer loaded from memory); qubit variables in structs, heap objects or passed to functions | Routes in `docs/DESIGN.md`, "Memory written under a qubit", and wider registers and held objects below |
| Pointers that may reach the same bytes as a held object (two objects written under a qubit that may share bytes; an ordinary access through another pointer; an escaped `restrict` copy); a call that may read or write held bytes, a callee that measures them included; a second shadow of bytes another write under a qubit still holds | A check of the addresses at run time choosing one shadow or two; ending the span before a call that only measures; one shadow from the earliest write. Today: a static function whose calls pass distinct objects, or `restrict` |
| A C memory access that the front must lower at a qubit-dependent address | Declare the region, then exchange the addressed element |
| A gate loop whose number of passes depends on a qubit, or whose passes decide on qubit-dependent values carried between them; a gate on what its condition reads | An ordinary trip count written in C, the forms for a carried value below, or one control qubit computed once and cleared by computing it again for a gate that leaves its condition unchanged (`docs/DESIGN.md`, "Code under a qubit") |
| An update of a qubit variable under a qubit-dependent condition that neither XORs into it nor becomes straight-line code | Routes in `docs/DESIGN.md`, "Code under a qubit" |
| A qubit-dependent value used by ordinary code or printed; ordinary code reading bytes that hold qubits | The programmer writes the measurement. For held bytes the front asks for `bennett_measure_bytes`. |
| Measurement under control | Channels |
| A call that fills memory named at the call, controlled by a qubit-dependent value; a qubit-dependent call whose result is unused to a function that may write memory; two such calls in one computation when one may write memory; a call that reads memory that may change before its result is used (when a write could reach it) | Nothing for the unused call (applied, it would do nothing); one register per call for two calls; compare the call's reach with each intervening write; none designed for a call that fills memory |
| An applied helper that reads its caller's return address (`moved_helper_observes_the_original_callers_return_address`) | Count call depth or make generated frames transparent to the read |
| Quantum operations in `main` of a program linked with musl | Classify control functions through indirect calls, or a startup that calls `main` directly |
| Non-empty inline assembly; code without source; integers wider than 128 bits | An emulator of the real machine, compiled as an ordinary program; a type legaliser for wide integers |

### Debts

- Call expansion has a fixed limit of 16,384 slots and program points, checked before emitting any gates for the `apply`. If a measured program reaches it, derive the limit from the program's own work count.
- In the step machine, copied call results still do not prove indirect addresses, switches or shift amounts. Memory-address and arithmetic proofs can use facts common to all normal returns.
- For saved decisions, the emitter traces at most eight argument qubits and 2^20 instruction or terminator attempts before falling back to full widths and the full remaining budget.
- Indirect-call return analysis is quadratic for distinct literal targets in straight-line code and visits calls
  behind a literal condition it could skip.
- When a proof first makes the in-place modular circuit eligible, the emitter can emit the ordinary candidate
  to its full budget. In two probes with unchanged circuit counts, compiling a three-pass mod-15 loop with
  budget 200 rose from 1.94 ms to 593 ms and a mod-(2^63 − 1) case from 1.10 ms to 774 ms. Paired suite timings were
  inconclusive. Re-measure on a quiet host. Use a scratch lower bound to skip an in-place candidate that cannot
  win, and stop emitting an ordinary candidate once its costs rule it out.
- A call can cost extra gates when it ignores a target address proved on its route. A stored exponent can select a more expensive in-place multiplier, and an impossible switch case can add gates to the following conditional.
- A discarded call can exhaust the proof allowance before a later switch and cause a refusal for unreachable recursion. One unproved store address disables guarded-write folding for every declared byte, including disjoint regions.
- Register-slice measurement is still in review.
- Simulator storage exhaustion gives a named stop when an allocation adds columns or a release records the
  qubits it keeps. A gate that adds configurations, ordered-map insertions while growing columns, moving configuration bits
  on a release and restoring columns on undo can abort on host allocation failure. Under a 192 MiB address-space
  limit, an extra Hadamard after 16 on a 10,000-qubit register ended with status 134. Use fallible reservations
  before replacing the state and reclaim unused column metadata after release. See "Not yet" in `docs/DESIGN.md`.
- The simulator's peak no longer counts a refused byte, but there is no test hook for a host allocation refusal. A device-interface release that finds any nonzero qubit can keep all the named wires and report more leftovers.
- Scaling a sampler draw can bias computed weights at the smallest floating-point scale, outside normalised simulator states.
- The native handle stand-in counts basic blocks, so device budgets still need the per-`apply` step report (D16 in `docs/HANDLES.md`). It runs on Linux x86-64, with AArch64 untested, and does not check the applied function's compiled signature.
- The driver's mark is per module. Linking a checked unit with an unchecked one keeps the mark, so the front
  cannot tell that the second unit skipped the check. Build the C library through the driver and require a mark
  per function on the handle path. Lowering `__bennett_bad_argument` to fault 24 and checking the merge of the scope
  list and fault set's weak definitions across linked units are pending.
- The front refuses programs that mix markers and handles. Clang can make a conforming
  `-fsanitize=undefined` unit differ from the baseline by removing `noreturn`. Clang can fold a call through a
  const pointer to a direct call that keeps a `const` or `pure` effect claim. The generated C tests keep a
  separate ignored witness for the three terminating primitives, where clang's folded calls omit `noreturn`
  at all six optimisation levels. Options such as `-MD` and `-save-temps` leave files in the driver's temporary
  folder.
- The measured cost of removing effect claims covers `bennett-front`. The corpora use clang, so the cost of the
  earlier removal in `bennett-cc` still needs a corpus measurement.
- Gate-loop divisor proofs over-refuse an odd multiple `column * k` tested nonzero (`gate_loop_divides_by_an_odd_multiple_tested_nonzero` is ignored).
- Gate-loop divisor proofs over-refuse `1u + (31u >> n)`.
- Exchange placement over-refuses the fallback oracle's bounded `memcpy` fixture (`docs/DESIGN.md`, "Not yet").
- Exchange placement over-refuses a second skipped-write span after a full measurement.
- P1 lost eleven acceptances and can over-refuse when LLVM moves a store after a loop. See `docs/DESIGN.md`, "Not yet".
- The P1 tests `seeded_short_loops_match_native_or_are_refused_by_name` and `later_region_overwrites_an_exchanged_value_is_refused` pass even if every case is accepted and agrees with C.
- The check for a removed classified instruction can fire inside the front's scratch function `bennett.evaluate`. It refuses `predgate` and `predtoggle`.
- A copy of a known constant under `--taint-all` can make the front emit an invalid device program, with `ret i8 7` where the reader expects the bare integer.
- Concurrent front-end tests can race while building musl in the same checkout. Rerun with `front/test.sh -- --test-threads=1`.
- Dropping bytes that hold qubits. Add the device instruction that drops their qubits unexamined by partial trace.
- Run-time rotation angles. C rotation markers still need an ordinary angle operand for the one-control-qubit Shor program.
- Wide registers and held objects. The front still needs more than 8 held bytes per object before Shor above 64 bits.
- In-place updates. The emitter recognises the modular loop used by Shor. Generalise the recognition and add the device form for a function and its inverse.
- Coherence guarantees. Keep the named shapes and their proved or tested-only status in `docs/DESIGN.md`. Make the front warn when a program uses a tested-only shape, and supply the missing proofs for gate loops, updates in loops, applied calls and overwrites that retain the old value.
- Proof paper. Mark the sections on removed machinery, settle the licence of the proof style file, then publish under `docs/`.
- Gate loops with a carried value. First build the table when the constant count gives at most 64 control bits across the gate sites. Then use one small `apply` per pass to recompute its decision for any ordinary count.
- Subnormal doubles with `printf("%a")`. Overlay musl's hexadecimal path in `fmt_fp` to match glibc's spelling, with the ignored witness in `front/tests/tests/printf_hex_float.rs`. Low priority.
- Old names. Rename the observer's API (`ApplyJournal::branches`, `BranchJournal`, `branches_total`, `branches_present`), the front's test helper `branches`, `Stats::leftover_qubits` and the wording in the experiments' READMEs, mostly in `experiments/journal-content`, when that code is next changed. Use names for runs, configurations and kept qubits.
- Large files. Split each only when it is next changed for another reason.
- Extend the independent device reference to the remaining handle forms as they land. The focused tests cover
  reversal, sampling boundaries and limits for the landed forms. Broader comparisons of emitted circuits and
  device output are still due. Rungs 1 and 2 and several tests lost the earlier reference when the machinery
  it modelled was removed.
- The independent step audit found two documentation gaps: `stackrestore` accepts an in-range pointer even if it was never saved, and the `apply` finite-state argument needs the bound on zero-slot call depth from `budget B`.
- The fallback oracle's `user_write` acceptance waits (a call that fills memory named at the call, under a qubit). Route: none designed.
- Rule A at memory, listed refusals above. Where LLVM bounds a 2- or 4-byte `memcpy` at 6, the extra bytes hold qubits with their old values. A store under a qubit faults as `qubit_memory_access` if its opening load touches bytes an earlier call left holding qubits.
- Cost of code under a qubit: each exchanged variable costs one run of the whole code (route: one register of all exchanged fields while they fit in 64 bits); a value LLVM forwards between pieces of code under a qubit, or a join the code leaves for later code, is computed again by the later `apply`; a fixed-address read is made before a region only for globals the front shows ordinary (route: the same proof for frames and heap).
- The retained-state comparison of the randomised test covers measured registers, not bytes measured at an address (route: count the cells' columns as outputs).
- Refusal messages wider than what is unsafe: a measuring callee, a second shadow and an escaped `restrict` copy; the message for a measuring callee does not say it measures.
- An overwrite of a qubit variable after its value became unknown takes the retained form where an in-place inverse would do (`if (r) y += 2`); route: invert the predicated store in place when the update is a bijection on a condition that does not read `y`.
- A `_Bool` qubit costs 8 qubits; a qubit in memory is a whole byte, 8 qubits (route: cells of single bits). The region budget counts device instructions, not a unit the source fixes. An aggregate with a pointer is returned through memory (refused under qubit control at `-O2`); a packed struct of 129 bits is an `i136` (refused).
- Floating point: the documented-half and bfloat software conversion differences have ignored witnesses (`rt/softfloat/README.md`); which NaN comes back when several operands are NaNs is unspecified; `long double` encodings no arithmetic produces are read as x87 reads them, costing about 10% more steps on the long-double tests; the grouped checks of `front/tests/tests/complex.rs` count any two NaNs as equal.
- Floating-point environment: `fesetenv` uses the generic `unreachable` fault for unsupported modes. The denormal-operand flag from glibc's software `fmal` is not reproduced in all cases. Inlining a non-strict 16-bit helper into a strict caller can cause a refusal at `-O2` (ignored witness in `front/tests/tests/fenv.rs`). Some corpus programs cost more steps, including `cdivchkld` (`50e3e9e`).
- Runtime debts include separate per-invocation inputs (a symbol and relocation map and initial-memory loader),
  file operations (locks, links, enumeration, extended attributes, `renameat`, `linkat` and file-backed mmap),
  namespace and metadata (root ownership, fixed device identity, zero timestamps, no credentials, no descriptor
  limit, a removed working directory names nothing), reclamation (stage allocations before publication and count
  references), block transport and timers. The route for timers is expiry on the run's clock. For requests that
  overrun device memory, the runtime needs the memory bound to return `EFAULT`.
- Some scalar system-call arguments with high bits set give `EBADF` or `EINVAL` where Linux takes the low
  `int` bits. On the device, floating-point formatting in `printf` and `open()` can exceed an 8 KiB stack.
- Path strings are still read in place. Copy them up to `PATH_MAX` with the same address checks as fixed-size
  requests. The copy-in branch also addresses vector lengths past `LONG_MAX` and wrapping vector element
  addresses. Its `clock_gettime` consumes a clock read on a refused output address, as Linux does.
- `setjmp`: a stale record can match another activation at the same depth (route: an activation counter); a partial `sigjmp_buf` copy can select the wrong continuation (ignored witness `a_partial_record_copy_preserves_the_glibc_continuation`; route: keep glibc's byte-level copy semantics in the lowered environment); equal-priority constructor order across separately compiled objects (route: lower startup per unit before linking); return-address values at the outermost frame differ from native.
- Applied calls: nothing in the front checks that calls arrive as calls (route: name an inlined callee from its debug location; mark calls in control functions `noinline` before the front's optimiser). When a program needs it, compute and clear one register per call for two calls in one computation, and extend the warning beyond direct callees.
- Smaller: a null dereference does not fault; `bennett run --arg` refuses parameters wider than 64 bits; native `-O2` and the device may disagree where C leaves a result open (`fmin` of two zeros).
- Checks: automatic changed-line mutation is Rust-only, so C++ and script changes use recorded seeded edits (route: an established C++/script mutation engine with diff selection); whole-step mutation and cold pre-push builds have no seconds-long guarantee (route: cache dependency artifacts, select proven relevant tests); attribute inventory covers the measured envelope only (`inreg`, `preallocated`, `inalloca` unmeasured; no AVX-512 on this CPU); `cargo clippy -p bennett-front-tests --all-targets` reports two `unwrap` uses in `front/tests/tests/complex.rs`; unused import warnings in `front/tests/tests/thesis.rs` and `front/tests/tests/held_regions_independent.rs`.
- The tests of `scripts/mutate-diff.py` should check that default mode executes the selected mutations.
- A passing suite is evidence, not proof (blind spots found by mutation checks more than once); the numbers in `docs/AUDITION.md` are each proposal's own and were not recomputed.

### Questions for the maintainer

None open.

### Which commits no independent check has covered

- `58d6e4b` (a fix in the frozen layer: only its own tests and the 15-minute randomised runs on it have covered it).
- `4084a08` independently checked the frame change `5fc7386` and the step-rule tests `90f7305` and `6155161`. `bfd2a0d` audited the reference commits `672d238` and `ae54f70` and added the live-memory and held-byte checks and six boundary tests.
- The device reference landed in `b4a88b1`, `8b5007d`, `6e9d11d` and `7229beb`, covering the outer language, qubits in memory, wide integers and return addresses, and non-local jumps. `af29c22` rejects all ten surviving mutations that exposed result-checking gaps. `cb22de2` received a separate review.
- The wide-register, storage and sampler changes have step reviews and fixes. Independent checks of wide
  registers, run-time angles, phase rotations, sampling and the landed handle forms are in `4963974`,
  `b1b49e4` and `f51bb02`.
- Independent reviews covered the 2026-11-20 emitter and OpenQASM changes and the new emitter steps: indirect dispatch, the handle-price loop and store work, countdown, copied-call results, remainder, guarded writes and the wide fault-register layout fix.
- The handle design and header had three review rounds each. Their final edits were read before landing. The
  replacement declaration check and isolated baseline each received an independent review and fixes.
- Heap exhaustion, run arguments and the floating-point environment had independent reviews. Independent
  floating-point tests landed in `084993d`, and the `lroundl` witness runs by default after `a6e07d3`.
  The final denormal-bit fixes and strict-type rule after the third floating-point review were read for landing
  and have had no further independent pass.
- Both 15-minute front-end differential runs on `7db3a1f` had zero failures. Seed `0x87196caa251d0f43` generated 2,973 cases, accepted 2,641, declined 332, made 16,344 comparisons and accepted 912 loop recipes. Seed `0x0b7e11a5d1ff0007` generated 2,728 cases, accepted 2,410, declined 318, made 14,724 comparisons and accepted 838 loop recipes.
- Independent review covered `506788f` through `28a1c00`. Its re-check covered the five fixes
  (`4b252c8`, `204b671`, `2eef510`, `23642c2`, `d30cc93`) and confirmed a test for each that failed before the fix.
- Independent review found no wrong values in `a800563`, `4370390`, `e34d256` or `e6cc49f`. Review and two re-checks covered `abd3c0d` through `6e5f755` and `ccb534b`.
- The two 15-minute front-end and direct-simulator differential runs on `945275c` had zero failures. Seed `0x87196caa251d0f43` generated 8,397 cases, accepted 8,061, declined 336, made 50,656 comparisons and 7,084 state checks, and accepted 2,568 loop recipes. Seed `0x0b7e11a5d1ff0007` generated 4,863 cases, accepted 4,664, declined 199, made 29,372 comparisons and 4,093 state checks, and accepted 1,488 loop recipes. The second run processed fewer cases on a shared machine.
- Independent checks have yet to cover the documents-only commits `babaa5c`, `fc33dc9`, `81a19f4`, `945275c` and the handoff updates, including this one. The emitter documents in `945275c` were reworded after an independent reading and checked against the code.
- The witness commits `9d67d30` and `96c0944` are test-only. The generator commits are also test-only and had their sensitivity shown on a deliberately changed scratch front.
- Everything else in code under a qubit has had an independent testing pass or the 15-minute randomised runs; the list, commit by commit, is in `docs/RECORDS.md`, part two ("The top of the old HANDOFF").

### Where the records are

- The [model paper](paper/README.md) records the circuit-model proofs and the earlier `mark` and `rewind` design.
- `docs/RECORDS.md`: dated measurements, testing passes and fixes (part one); the old plans, decisions and questions (part two).
- `docs/DESIGN.md` (the model, decisions in code, tests), `docs/SYNTAX.md` (text form), `docs/MARKERS.md` (marker calls), `docs/CHECKS.md` (automatic checks), `docs/NorthStar.md` and `docs/northstar-review.md` (vision and its review), `docs/AUDITION.md` (design audition), `docs/SALVAGE.md` (what the earlier workspace offers).
- Experiments: `experiments/c-corpus` (corpora), `sqlite-on-device`, `northstar-ladder`, `journal-content`, `lua-probe`, `libc-probe`; runtimes: `rt/musl`, `rt/softfloat`, `rt/libgcc` (each with a `README.md`).
- Git keeps everything removed; `f81a70a` is the last commit with `mark` and `rewind`.

## The top of the old HANDOFF (state on 2026-11-18, about 08:00 UTC)

State on 2026-11-18, about 08:00 UTC: **nothing of this work is running.** Resumed by the maintainer on
2026-11-17; see "Resumed on 2026-11-17" below before anything else. The tree implements the model stated in
`docs/DESIGN.md`, "The model": ordinary code; the quantum instructions it issues (`qalloc`, gates, `measure`, `qfree` as the partial trace), naming qubits in
registers or at memory addresses (a derived form, defined in DESIGN by its expansion), with the named fault
`qubit_memory_access` when ordinary code touches a byte that holds qubits; and `apply`, evaluated for each
definite value of its argument registers with one step bound `B` for the whole applied function. Steps 1 to 6
of the order below are done: the independent reference that runs `apply` by the device's construction
(`08d7016`), and applied calls from C (`2464f38`, `4b64089`, `767f853`), with SQLite queries applied to a
qubit-dependent key as their acceptance; an independent testing pass over applied calls (`a0c0bc6`) found no
wrong result and two defects of the front's diagnostics, since fixed. DESIGN's model sections
were read against the written account of the model by an independent reader and corrected where they said
more than the argument carries. Code under a qubit ("Next steps, in order", 4): the two diagnostic defects
are fixed; rule B is done (code without gates under a qubit that writes qubit variables is one `apply`); rule
C is done for a gate loop with an ordinary trip count, not for one deciding on values carried between passes
(a question below); rule A is done for the executor's part and for qubit variables in registers (an
overwrite that cannot be erased keeps the old value, with a warning), not for stores into memory, whose plan
is there, as is the plan for addresses that depend on a qubit. Rule A for stores into memory at a definite
address is done too (`docs/DESIGN.md`, "Memory written under a qubit"), with the programmer's measurement
`bennett_measure_bytes`; the fallback oracle's `store`, `memset`, `nested`, `memcpy` and `loop` fixtures agree
with native C in a harness that reads bytes holding qubits, and in the oracle itself (`f2d0212`), whose adapter
now reads them; the reference that runs `apply` by its construction checks stores by exchange (`f81f2b7`). An
independent testing pass over rules B and C and the first part of
rule A (`03ae832`) left four ignored witnesses in `front/tests/tests/rules_6b_independent.rs`, all fixed
since ("Fixes after the testing pass over rules B and C (2026-11-17)"): a gate loop's guard and its
condition, and one applied function for all results of code under a qubit, results wider than 64 bits and
stores LLVM moves out of the code included. The independent testing pass over rule A at memory (`22bd3bc`)
left five ignored witnesses in `front/tests/tests/held_span_independent.rs`, all fixed since, and a sixth
defect, older, was found and fixed on the way ("Fixes after the testing pass over rule A in memory
(2026-11-18)"). The last independent testing pass, over those fixes and rule A at memory as a whole
(`d11c934`), left three ignored witnesses in `front/tests/tests/held_regions_independent.rs`, all fixed since
("Fixes after the last testing pass over held memory (2026-11-18)"). A randomised differential test against
native C (`18c1973`, `front/tests/tests/qubit_differential.rs`) then found one cause of wrong results in
accepted programs, a value selected where control flow joins after code under a qubit, and three refusals or
messages wider than the rules, all fixed since ("Fixes after the randomised differential test (2026-11-18)").
The test was then widened to the shapes it had left out (`663f78d`), and its 15-minute runs on `main` with two
seeds found no wrong result, no run-time error and no nonzero release in a program marked clean, before and
after the widening; the one shape it found refused where the rules accept it, a store merged at a join, is
accepted since ("Code under a qubit: merged stores and updates in loops (2026-11-18)"). The test now also
compares the quantum state before measurement with the exact prediction (`8cbccd1`: amplitudes and phases of
every clean program, every other qubit back at 0, a register returned to 0 with certainty, the reduced state
of the retained case), which found one nonzero release in a clean program, fixed (`f1686e6`). An update in a
loop under a qubit-dependent value, the shape the test declined most often, is accepted since: cleared where
its old value is known or computable again, kept with a warning otherwise (`42076be`, `ddbae76`, `4e41238`).
An independent testing pass over these commits (`0e87e53`) found one run-time fault in an accepted program,
fixed (`58d6e4b`). The 15-minute runs, the C corpora and the commits no independent check has covered:
"Randomised differential runs (2026-11-18)".

Which commits of code under a qubit have had an independent testing pass:

- tested: `eae3a86`, `d65f156`, `6a0a47a` (by `03ae832`); `ed3cfaa`, `d3a1efe`, `231bea2`, `31246c1` (by
  `22bd3bc`); `7462959` (by `d11c934`); `8668d4a`, `cb4c315` (by `18c1973`, the randomised differential test);
  `49e747f`, `59644f6`, `30b3149` (by the 15-minute runs of `18c1973`'s generator on `30b3149` and of the widened
  generator `663f78d` on `663f78d`, two seeds each);
- `b452eb7`, `f1686e6`, `42076be`, `ddbae76`, `4e41238` (by the targeted testing pass `0e87e53` and by the
  15-minute runs of the generator with state checks and loop recipes, `e4a1104`, two seeds);
- generators, test-only, each with its sensitivity shown on a deliberately changed scratch front: `663f78d`,
  `8cbccd1` (state comparison), `e4a1104` (loop recipes);
- not covered by an independent check: the fix `58d6e4b` (covered only by its own tests and the 15-minute runs
  on it), `babaa5c` (HANDOFF only) and this HANDOFF commit. The next independent pass starts there.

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
  (the last marks a run still running as out of budget), the copy and their inverses (`docs/DESIGN.md`,
  "`apply`", with the hypotheses and the cost as an upper bound).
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
3. Done: `qfree` is the partial trace (`docs/DESIGN.md`, "Releasing a register"): no release faults; the
   simulator keeps a register released while not zero as an unnamed column, so the stored state stays the exact
   purification, and reports the count and weight of such releases, which no program can read. The fault
   `dirty_free` (code 11) is removed and its code stays unused. The front's tests read the report instead of the
   fault (their `run` fails a test on a nonzero release). Ordinary code that reads or writes a byte holding
   qubits (a `load`, a `store`, a jump record) faults `qubit_memory_access` (code 17), in every configuration,
   whatever the qubits hold, inside an applied function too (per argument value); the simulator's stop
   `SuperposedMemoryRead` and the reading of qubits in memory by applied functions are gone (`docs/DESIGN.md`,
   "Qubits in memory"). A program applies a function to qubits in memory by copying them into a register with
   controlled X gates first. The simulator's own stops and reports (amplitudes of rounding size dropped, the
   configuration limit, the stop at an `apply` faulting for some argument values, amplitudes in snapshots, the
   report of nonzero releases) are listed in one place in `docs/DESIGN.md` with why none gives a program a value:
   no instruction reads them, a stop ends the run, and inside an applied function every quantum step faults
   before a stop could arise (a test checks the last with the configuration limit set where it would bite).
4. Done: the documents say what the code does now; `docs/DESIGN.md` states the model, `apply`'s meaning, why a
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

## What this repository is

The restart of Bennett in one workspace, grown from the thesis program outward: rotate a bit, let ordinary code
depend on it, measure. The earlier `bennett-*` repositories are a read-only archive; this is the only place work
happens for now, as a trial of this way of working. Vision: `docs/NorthStar.md`. Working design: `docs/DESIGN.md`.

## What works, commit by commit (the old table, with the check counts of the time)

C with a few marker calls goes through stock `clang` 18, then `bennett-front`, then the executor.

| Commit | What it added |
|---|---|
| `3c7465d` | The device program (`crates/ir`), the executor with forward, un-run and coherent regions (`crates/exec`), the CLI |
| `66659f2` | Measurement on native SQLite: worst case against typical, and accesses whose address differs between rows |
| `70cfd37` | `front/`: C to a device program; the thesis program end to end |
| `4b65247` | Five miscompilations found by one testing pass, fixed; region faults are reported by name |
| `f36928f` | 1,876 real C test programs through the pipeline against native |
| `9ca6db3` | Controlled gates and in-place updates in C; Grover over a plain C predicate on 8 bits |
| `b5ffb85` | Three more refusals by name (mismatched prototype, an LLVM optimiser crash, a bit a type lacks) |
| `8dfc289` | Variadic calls, 128-bit integers, struct and vector values, intrinsics, computed goto |
| `b9f504d`..`167bafe` | `float`, `double`, `long double` over Berkeley SoftFloat 3e (`rt/softfloat`), checked bit for bit against the hardware; GCC's `ieee/` tests |
| `f51861b`..`40e7e26` | `experiments/libc-probe`: musl 1.2.5 and picolibc 1.8.12 as bitcode under the device, output and status compared with native |
| `60bd56b`, `2f11a5f`, `bc8661c` | The console reachable from C; the `exit` instruction; constructors and destructors run, or their linker arrays supplied (a silent wrong result the probe found) |
| `9e15ebf`, `4dfb423` | Large data strings read without recursion (the debug CLI overflowed its stack); musl 1.2.5 vendored unmodified (`rt/musl`), its 1,345 C files built to bitcode offline |
| `e13a6c8` | Constructors and destructors in the order the native link gives them; startup ownership decided after the optimiser |
| `4e34a3c` | Zero-filled data written as `zero N` in the text form (a musl-linked hello: 4.4 MB to 216 kB) |
| `d8050df`..`b464c0b` | The C library: musl 1.2.5 at the system-call boundary, running its own startup and exit; signals a program sends itself; stdin at end of file; an honest `fenv` |
| `663e9fb`..`caaac7a` | Conversions between floats and 128-bit integers, `fmal`, `_Float16` and `__bf16`, each bit for bit against native (`rt/softfloat/README.md`) |
| `9817fe0`, `c17bde9`, `08d7799` | Measurements: journal content in coherent regions; control schedules on the SQLite traces |
| `cd2d920` | The complex multiply and divide helpers: compiler-rt 18.1.8 vendored unmodified (since replaced by libgcc; `rt/libgcc`), linked by the front where a program calls them; bit for bit with the same helpers on the hardware, NaN bits aside |
| `31f5138` | `setjmp`/`longjmp` (library and built-in forms, `sigsetjmp` with musl): a device `setjmp` instruction and `longjmp` terminator, journalled (`docs/DESIGN.md`, "Non-local jumps") |
| `2bf0b69` | Return addresses: `%r = retaddr N` reads the device's frames (`docs/DESIGN.md`, "Return addresses"); GCC `20030323-1`, `20030811-1`, `pr17377` agree with native, with musl and without |
| `595339c` | `sigsetjmp`'s signal mask kept in the jump environment: the two wrong results of its testing pass fixed, checked against native on every small way to save, copy and jump |
| Lua probe | Unmodified Lua 5.4.9 through musl: seven native stdout/status comparisons and exact reversals; a Lua predicate under hand-written `apply`, dense-checked Grover at N=4/8 (`experiments/lua-probe`) |
| `c5085b4`..`ee41593` | The model of 2026-11-17: `apply` for each definite value of its arguments only; `mark`, `rewind` and what served them removed; `qfree` the partial trace with the simulator's report; the fault `qubit_memory_access`; the simulator's own stops named; three wrong translations of the front fixed |
| `2464f38`, `4b64089`, `767f853` | Applied calls: a call with qubit-dependent arguments to an ordinary function is applied whole with one budget, whatever memory it writes; SQLite queries with a key that depends on a three-qubit register, from C, agree with native SQLite ("Applied calls (2026-11-17)") |

Check it: `cargo test` (279 passed; 3 ignored, each naming its reason: heavy reference, generated or
hash-sample runs with their commands, witnesses of recorded defects and of questions awaiting the maintainer;
about 10 s, no LLVM needed) and `front/test.sh` (239 passed; 29 ignored by default, each naming its reason: the
fallback acceptance tests, waiting for rules B, C and A, the SQLite acceptance of applied calls (needs the
SQLite sources), two witnesses of the applied-call diagnostics' defects, the C North Star ladder runs and other explicit experiments,
musl-linked checks that need `rt/musl/build.py` first, heavy runs, and witnesses of recorded debts; needs LLVM 18, clang 18, CMake). `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` are clean.

## Decisions the maintainer took on 2026-11-13

- **North Star iteration 8**: 26 passages reviewed, 13 kept, 10 reworded, 3 struck (`docs/NorthStar.md`).
- **Coverage must end at 100%.** No refusals in the end unless physics forbids it, and then the reason is stated.
  A "not handled yet" is a debt.
- **What is promised about coherence** (`docs/DESIGN.md`): classical results are exact; coherence is
  guaranteed for a documented class of updates and for anything un-run; elsewhere it is unspecified and the
  toolchain warns; un-running after something changed what the region read or wrote is a warning, not a refusal.
- **The next extension**: a journalled machine with `mark` and `rewind`. Built from 2026-11-15, removed on
  2026-11-17 ("Resumed on 2026-11-17"); gates that take addresses stay.
- **Channels** (partial trace, measurement by effects, noise) belong to the finished Bennett, and nothing built
  now may make channels impossible to add. Since 2026-11-17 `qfree` is the partial trace.
- **Floating point is a low concern** (superseded on 2026-11-15, below). **The refused C library calls are a
  concern** and come first.

## Decision the maintainer took on 2026-11-15: floating point

- **Floating point is Berkeley SoftFloat 3e** behind the compiler runtime-call interface (the libgcc names),
  swappable at link time, for `float`, `double` and `long double` (x87 80-bit): it covers f32 and the 80-bit
  format, it is a verified reference, and it needs no hand port. Bennett.jl's branch-free routines are kept as
  a later, cheaper alternative for the optimiser, checked bit for bit against it (`docs/DESIGN.md`).

## Decisions the maintainer took on 2026-11-15: the C runtime boundary

- **Console output is reachable from C** as `void __bennett_effect(char)`, lowered to the existing journalled
  `effect`. It is an ordinary device call, not a quantum marker.
- **`exit v` ends the run from anywhere**, with the same outcome as an entry return; it is journalled in reversible
  execution and a named fault inside a coherent region. C calls `_Noreturn void __bennett_exit(int)`.
- **The C library is musl 1.2.5 at the system-call boundary**: one function taking a system-call number, implemented
  by device effects, an arena and `exit`; everything not implemented traps by name. Chosen over picolibc for scope,
  because the goal is unmodified real programs. No design audition: the two libraries gave matching outcomes in the
  probe (`experiments/libc-probe/README.md`).

## Next steps, in order

1. **The musl runtime is done** ("Stopped in flight"). Files, clocks and entropy now use the carried models
   (`rt/musl/README.md`, `docs/DESIGN.md`, "Files, clock and entropy at the musl boundary"). The remaining
   runtime debts and routes are listed below. `setjmp`/`longjmp` are done (`31f5138`).
2. **The two stopped measurements are done** ("Stopped in flight"). Journal content: a constant factor as far as
   copies, depth-one and unbounded common-producer chains go. The journal-assisted fitted slopes are
   0.308/0.033/0.331/0.347 words/step, with measured forward recomputation time. Remaining counts include
   producer-alignment restrictions, so this is not evidence of unavoidable linear information loss; guarded
   producer/call replay and global pebbling/cleanup costs remain open. Control schedules:
   exact structure costs about 1-5x a run on these traces, but only from observed runs.
   Independent check of both recomputation measurements (`b1454ec`, Opus) found every credited word
   sound and one completeness gap: a branch's cheap copy witness suppressed its chain context, so a
   common circuit was never tried for mixed-witness positions. **Fixed and remeasured** (`a74b3de`): context is now
   retained for every step word in raw mode, and the formerly ignored mixed-copy witness runs normally
   with both alignment keys checked. The corrected live slopes are 0.848/0.341/0.606/0.641 and tape slopes
   0.308/0.033/0.331/0.347 (binary search/hash/B-tree/writes), exactly the checker's independent rerun.
   All 428 copy/depth-one rows are unchanged. The fresh independent hand/random/C-lookup replay has no
   unsound credits or missed recoveries; the hook on/off step-by-step state and journal checks pass.
   README and `chains.tsv` now report the corrected retained tape, time costs and measured residuals.
   Linear growth remains a property of this common-circuit witness, not a lower bound on information loss.
   A global-write extension measured log/hash/B-tree insertion with the machinery removed on 2026-11-17 and
   `apply` drivers; its record is in `experiments/journal-content/README.md` and `global.tsv`.
3. **Independent checks are done** (step 5 of "Resumed on 2026-11-17"): the reference that runs `apply` by the
   device's construction (`08d7016`; "Independent checks of apply, removal, front fixes and qfree") is the start
   of a second implementation of the device language (the debt above).
4. **Applied calls are done** (step 6 of "Resumed on 2026-11-17"; "Applied calls (2026-11-17)" below): a call
   whose arguments depend on a qubit, to an ordinary function, is applied whole with one `budget`, whatever
   memory it writes and whatever loops and calls it contains; SQLite queries with a qubit-dependent key agree
   with native SQLite. **Next, code under a qubit that writes what later code reads** (the maintainer's decision
   of about 15:35 UTC, "Resumed on 2026-11-17"), by an Opus implementer, the plan first rewritten to follow that
   decision, then each a landable step with its tests and documents true in the same step, in this order:
   0. **Done:** the two defects of the diagnostics found by the testing pass over applied calls ("Applied calls
      (2026-11-17)", the end).
   1. **Done: rule B** (`docs/DESIGN.md`, "Code under a qubit"; `front/src/RegionResults.h`). Code without
      gates, written inline, whose control flow depends on a qubit and which writes qubit variables is one
      applied function with one budget for all of it (one `apply` for one result, a pair with CNOTs between them
      for several, one pair for each 64-bit register when the results are wider, all from the same applied
      function), when each variable it writes has a known value before it or is only XORed into; a store LLVM
      moves out of the code to where it ends counts as the code's write. Two nested
      loops whose trip counts depend on a three-qubit register agree with native C for all eight values at O0,
      O2 and with `--taint-all`; the smallest budget is 151 steps and 150 faults the longest runs only; the
      control program keeps no loop. A loop with an ordinary trip count keeps one small `apply` per pass, as
      decided. A variable of unknown value that such a loop reads and overwrites is exchanged (a store by
      exchange with the whole code as the stored function) and its fresh register cleared where its old value
      is known or can be computed again ("Code under a qubit: merged stores and updates in loops
      (2026-11-18)"), and where the old value is neither, the register keeps it and is released (the
      retained form, with its warning and count). Not built: a
      qubit-dependent value carried irreversibly around a loop of the control program (`y = g(y, q, i)` with
      an ordinary trip count), which the design note would merge into one `apply` too; it is refused today
      unless the update is an in-place bijection, and the retained form of step 3 will accept it pass by pass,
      keeping one old value per pass.
   2. **Rule C, partly done** (`docs/DESIGN.md`, "Code under a qubit", gate loops; `front/src/Predicate.h`).
      Done: a loop with gates and an ordinary trip count under a qubit condition (the note's case 1, the front
      audit's witness) stays the C's loop in the control program, entered under its ordinary guard (the
      ordinary part of every test on the way into it), its gates controlled by one condition, that the code
      reaches the loop, computed once before the loop and cleared after it by the same `apply`, which runs none
      of the loop's passes; no unrolling. A loop whose number of passes depends on a qubit (case 4) is
      refused, the message saying that the number of passes must be written as an ordinary value and that
      such a loop does not consume its loop variable; a gate on what the condition reads (case 5) is refused
      by name. **Not built: case 3**, a loop whose passes decide on qubit-dependent values carried from pass
      to pass: refused by name with the table route; why it is not built is a question below ("Questions for
      the maintainer"). Routes for case 5 (a body that changes the tested register but never whether the
      condition holds: one control qubit computed once, cleared by computing it again) are in DESIGN.
   3. **Rule A, partly done.** Done: the executor's part (a `measure` at an address measuring all eight bits of
      a byte makes it ordinary memory again, holding the result; `docs/DESIGN.md`, "Qubits in memory"), and the
      retained form for qubit variables in registers (an overwrite whose old value cannot be erased is
      exchanged into a fresh register released at once, with a warning giving the qubits kept per executed
      overwrite; `docs/DESIGN.md`, "Overwrites that keep the old value"): the fallback oracle's `outside_class`
      passes and is un-ignored (its inventory: 9 checked, 18 waiting by name). **Done since: stores into
      memory at a definite address** (`docs/DESIGN.md`, "Memory written under a qubit";
      `front/src/HeldBytes.h`): the bytes the stores may write (a global, memory a pointer argument points to,
      a local; constant offsets, or LLVM's bound on a position inside code applied whole) get a qubit variable
      of their width, at most 8 bytes, for a span: an ordinary load of their old value and an exchange by three
      CNOTs per bit on address-named bits start it (the shadow then holds a known value), every access in it
      goes to the shadow (so rule B, the in-place inverse and the retained form apply), and the same exchange
      ends it before each return and each measurement of the bytes. A local's stack bytes never hold qubits.
      The programmer's measurement is the marker `bennett_measure_bytes(address, bytes)`, which lowers to
      `measure iN [ADDR]` (`docs/MARKERS.md`); ordinary code reading such bytes is refused, asking for it.
      Fallback tests: `store`, `memset`, `nested`, `memcpy` and `loop` are lowered in all three modes and, with
      the driver measuring the cells (`-DMEASURED_CELLS`, the driver's only change), give native C's results
      for every definite input and its exact weights for all ten preparations in
      `front/tests/tests/memory_held.rs`, which reads bytes that hold qubits from their registers. They pass
      in the oracle itself too since `f2d0212`: its adapter decodes the whole image for each basis
      configuration from the snapshot's address table, and its driver measures the four result cells first
      (`front/tests/c/fallback_oracle/README.md`; the inventory checks 24 accepted fixture and mode
      combinations). `user_write` waits by decision (the route of a call that fills memory named at the
      call). Debts, each refused by name: a store into memory in code that also has
      gates (route: predication of whole stores into the shadow, as for qubit variables); pointers that may
      reach the same bytes as a span's object (a second object written under a qubit, an ordinary access
      through another pointer; route: a check of the addresses at run time choosing one shadow or two, not
      built; what removes it today is a static function whose calls pass distinct objects or the same pointer,
      or `restrict`); a call that may read or write the held bytes, a callee that measures them included
      (route: end the span before a call whose only access to the bytes is `bennett_measure_bytes`, not
      built; today the caller measures them first); a second shadow of bytes another write under a qubit still
      holds (an earlier store that does not run before the code under a qubit on every path, or that is in a
      loop; route: one shadow from the earliest write, not built); a `restrict` argument whose address
      escaped, while its bytes hold qubits, against any call or access that may follow escaped memory (route:
      follow which escaped copies a callee may load, not built); more than 8 bytes of
      one object (one shadow per 8 bytes); an access that touches the held bytes only in part; a position that
      is not constant outside code applied whole; an object the front cannot name (a pointer loaded from
      memory: step 4's region); a measurement of part of a local's held bytes. Not refused, documented: where
      LLVM's bound is wider than the C's writes (`memcpy` of 2 or 4 bytes is bounded at 6) the extra bytes hold
      qubits with their old values; the front assumes the bytes are ordinary where a span starts, so a second
      function's store under a qubit into bytes an earlier call left holding qubits is the fault
      `qubit_memory_access` (a question below). Found on the way, older than this work: after a qubit
      variable's value became unknown, `if (r) y += 2` is predicated as an overwrite and takes the retained
      form instead of the in-place inverse (route: invert the predicated store in place when the update is a
      bijection on a condition that does not read y).
   4. **Rule A at an address that depends on a qubit: plan** (not built). The region every possible target lies
      in is taken from the object the address is based on when its extent is known (a global, a fixed-size
      local), else refused with the route "declare the storage" (a marker naming a region: a language choice
      for the maintainer). The access is the exchange of one addressed element: `n ^= R[i]` (`apply`,
      arguments the index and the region, target a fresh `n`), `R[i] ^= n` (for each element `j` of the
      region and each bit, an X on the element's bit controlled by `n`'s bit and by "i == j", the latter as
      X-conjugated literal controls on the index's bits or computed by a decoder that returns its workspace to
      0), `n ^= R[i]` again; `n` then holds the old element and is cleared as at a definite address, else
      retained. The loop over the region's elements is a loop of the control program over the object's size,
      which the C states. Cost: on the order of the region's size times the element's width in gates per
      access, which is also a lower bound for coherent addressed exchange. The index must not lie in the
      region; an applied function cannot read qubit-held bytes, so the region is copied into registers by
      CNOTs around each `apply` that reads it (several registers past 64 bits, or the derived form asked
      about under "Questions for the maintainer").
   Route recorded, derived, not built: **k successive applied calls on memory kept in qubits** can run with
   nothing retained when the argument registers of all the calls are kept and the memory starts in a known
   definite state: the old memory before call j is computed again from the earlier calls' arguments. Cost
   k(k+1)/2 evaluations of the calls when done call by call, k when the sequence is one applied function.
   This is the route for a stateful library whose writes must survive.

   Then one independent testing pass over steps 1 to 3 (rules B and C and the first part of rule A: `03ae832`,
   its four defects fixed since; rule A at memory: `22bd3bc` and `d11c934`, their eight defects fixed since,
   the last three by commits no independent pass has tested), and the reference that runs `apply` by its
   construction extended with the exchange form of rule A (done, `f81f2b7`; `docs/DESIGN.md`, "Tests"): the
   exchange with each way of clearing the spare register on exact amplitudes, a byte at a definite address
   included, and for an old value kept and for a fault inside an applied function every entry of the reduced
   density matrix after the release; one ignored witness, the reference does not model the stack space
   available where an applied call starts (`crates/exec/tests/compute_copy/swap_in.rs`).
   No step inserts a measurement, bounds a loop on its own, or lets ordinary code act on a qubit outside
   `apply`; a choice that would is the maintainer's. The Boolean XOR on a quantum `_Bool` (`y ^= q && !r`, and
   `if (q) if (r) y ^= 1` at O0 and with `--taint-all`) already passes the fallback oracle (`coherent_xor`,
   `coherent_nested`).

5. **Floating point** is done over Berkeley SoftFloat 3e (decided 2026-11-15; `rt/softfloat/README.md`), the
   complex helpers over libgcc (`rt/libgcc/README.md`), including `__divxc3`. Left: `__float128` and
   constrained operations (`FENV_ACCESS`, including the corpus checks' own musl `ilogb`/`ilogbl`).
   Done on 2026-11-15: conversions to and from 128-bit integers (and `_BitInt` up to 128), `fmal` (over
   SoftFloat's primitives, rounding once), `_Float16` and `__bf16` (computed in `float` as the x86-64 back end
   does). Checked: every 16-bit input, all 2^32 `float` inputs of the conversions from `float`, 10^7 random
   operands per operation and 10^8 `fmal` triples against libgcc and glibc, 0 mismatches. The independent
   testing pass (`6873b1c`, sol) found no wrong number (123,368 `fmal` cases, 17,676 conversions, 46,640 device
   words; `ieee/` unchanged) but a cost regression from `a9ce585`, which always inlines runtime routines that
   return an aggregate: three `long double` to `__int128` conversions grow from 966 to 9,981 instructions and
   overflow a 64 KiB stack, and sixteen do not finish lowering in 120 s. Ignored witness in
   `front/tests/tests/float_independent.rs`. Fixed in `6418e6b` (fresh names without
   rescanning: lowering time linear in a function's size, output byte-identical) and `8bbb56c` (an aggregate of at
   most 128 bits of integer and float fields is returned as one integer, so the inlining is gone): 1/4/16/64
   conversion sites now take 879/897/969/1,257 lines (932/980/1,148/1,820 before `a9ce585`) and lower in about
   0.05 s; a controlled `fmal` at `-O2` lowers with no memory writes. Its testing pass (`8cea574`, sol: 4,224
   result words across layouts and separately optimised callers and callees, coherent and with musl) found no
   wrong answer. `powi` on the two
   short formats is refused by name (it calls `powf` natively). `setjmp`/`longjmp` are done (`31f5138`); then the
   remaining intrinsics.
6. **A SQL query as an oracle.** SQLite runs, reverses and acts as a checked N=4 coherent oracle
   (experiment above), and Grover passes N=4/8. The opt-in larger experiment now checks N=16/32/64/128/256
   for LIKE, integer equality, TEXT ordering, EXISTS with two WHERE conditions and a range aggregate:
   native forward, full byte-exact classical reversal, coherent output 0/1 against the independent
   dense matrices (and full reversal), and Grover with every amplitude checked. Per-mode steps,
   journal, wall time and peak RSS are in `experiments/sqlite-on-device/measurements.tsv`; commands
   and compact tables in its README. The original 256 KiB SQLite heap refuses N=128 at LIKE row24
   with `SQLITE_NOMEM` identically native/device (7,893,757 steps); N=128/256 pass with 1 MiB heap.
   The comparison of `apply` through marks with evaluation for each argument value (both since removed)
   also passed N=16/32/64. All five Grover shapes pass N=512;
   the full coherent checks there hit the declared 300 s process cap (LIKE during full
   reversal; other shapes during their second apply); aggregate classical reversal hits the 4 GiB address-space
   limit while building the undo journal (2,322,360 KiB peak RSS). These are shared-host experiment bounds,
   not physical qubit/RAM limits. The baseline sweep predates the atomic-rewind fixes; validation
   on the rebased executor passes all 57 checks: full N=16/32, every N=512 Grover shape, and both
   N=256 aggregate coherent reversals, with unchanged step/journal counters (separate table).
   The fast glue test exposed an entry-stack refusal panic; its minimal ignored witness is
   `sql_oracle_glue::an_entry_frame_that_does_not_fit_returns_stack_overflow`. The executor is not
   changed by this experiment. Larger process budgets remain unmeasured. Since applied calls (step 6 of
   "Resumed on 2026-11-17") the queries are also applied from C, with no hand-written device entry (stage 4).

## What the earlier workspace offers

- **The salvage survey** (`docs/SALVAGE.md`, ordered by the next step that would
  use each piece, with what was re-run and what was only read). The one direct code carry is for step 1:
  `bennett-runtimes`' clock and entropy models, file system and system-call dispatch now run in `rt/musl`
  (provenance: `CARRIED.md`), following the 2026-11-16 clock/tape input decision. Remaining runtime debts
  and their routes are below. For step 5,
  `bennett-arith`'s bitcode uses integers far wider than the device's 128 bits, so only its test oracles carry;
  Bennett.jl's branch-free routines remain the cheap port. For step 6 no lifted SQLite oracle ever existed; the
  measured findings and the acceptance shape carry. Steps 2 and 3 carry designs and test shapes, not code.

## Decisions the maintainer took on 2026-11-15: the two open choices

- **Zero-filled data in the text form: a compact `zero N` data item.** The text form is not frozen, the change is
  small, and the stack floor stays a stated fact instead of resting on a byte that looks meaningless. Built in
  `4e34a3c` (`docs/SYNTAX.md`, "Data items"): the front writes runs of 16 or more zero bytes as `zero N`;
  `Module::static_end` counts the extent. Measured against the front before the change: lowest stack address,
  memory size and initial image identical on 120 front-test programs and on every tenth GCC corpus program (154);
  the sample's text went from 648 MB to 2.3 MB, and a musl-linked `printf("hello %d\n", 42)` from 4.4 MB to
  214 kB, same output in the same 3,718 steps. Its independent testing pass (`60aafad`: 1,233 stack-floor
  comparisons, 135 generated globals at every run length 0..33, megabyte arrays, all against explicit zero bytes
  or native) found no wrong result; one wording mismatch in the grammar (`+0`) was corrected in `07fdea4`.
- **The complex-number helpers (`__mulsc3`, `__divsc3` and the double and long double versions): vendor
  compiler-rt's sources unmodified**, as SoftFloat was, after the musl runtime has landed so that any `logb` or
  `scalbn` they need comes from musl; checked bit for bit against native. Built in `cd2d920`: self-contained except the `long double` divide,
  which called `logbl` and `scalbnl` (and through musl's `ilogbl` a `FENV_ACCESS` pragma).
  **Superseded on 2026-11-16:** libgcc replaces all six; its `__divxc3` has no library dependency.

## Decisions the maintainer took on 2026-11-16

Every question in "Questions the maintainer answered on 2026-11-16 (kept for their detail)" is answered. The
labels in brackets are that section's. Four of these were changed or refined the same afternoon ([(1), W2], [W3],
[W1], [A1]): see the next section.

The machine (its decisions on `mark`, `rewind`, machine states in superposition and the call form went with
them on 2026-11-17; git has them):

- **Time and randomness on the device**: the clock is a start value given to the run plus the number of clock
  reads so far; entropy is a seeded byte image given to the run. Both are inputs of the run and journalled like
  any other state. This unblocks files and clocks (step 1).
- **`measure` takes an address** [M2]. Built: `%d = measure iN [ADDR]` reads the `N` bits from bit 0 of the
  integer at the address as a load does; the bits of bytes that hold qubits, only those, are sampled jointly
  and collapse; other bytes give the memory's bits (`docs/DESIGN.md`, "Qubits in memory";
  `crates/exec/tests/measure_memory.rs`, against the independent reference of the time). The register form stays while
  registers do.
- **Fault codes widen to 5 bits** [(2), "The fault code space is full"], now; an invalid jump record gets its own
  code. Built: `Fault::CODE_WIDTH` is 5, every fault register a `q5` (the front's included), and every
  `longjmp` that finds no valid record, also one held in qubits that disagree [M3], is `bad_longjmp` (16);
  `bad_indirect` (4) is a call target again.
- **A `longjmp` whose record is held in qubits that disagree** [M3] stays a fault; a debt.

C:

- **Complex division follows libgcc**: all six complex helpers come from libgcc (GPL with the GCC runtime library
  exception), replacing compiler-rt's, so that the device equals the corpus's native reference. This supersedes
  the 2026-11-15 choice of compiler-rt. Built from verified GCC 13.3.0 (`rt/libgcc`); all six,
  including `__divxc3`, are self-contained. See the measured state above.
- **Calls through function pointers keep the full check.**
- **A stale `setjmp` record** keeps today's behaviour, as a known weak spot.
- **A copied `sigjmp_buf` follows glibc.**
- **Return-address values** at and beyond the outermost frame: kept.
- **The floating-point environment** stays a named fault until the front's fallback is built; then rounding modes
  and flags become real through SoftFloat's state. (The fallback through marks was cancelled on 2026-11-17; the
  route through SoftFloat's state stands.)
- **The exit status is not masked on the device.**
- **Equal-priority constructor order across separately compiled objects** is a debt; route: lowering startup per
  unit before linking.
- **`front/include/bennett.h` is made includable from C++.**

How work is done:

- **Ten automatic checks are built**: mutation testing of the changed lines before a step lands; a test that
  clang and LLVM are the pinned versions; a table of well-formed and malformed device programs the validator
  must accept or reject; automatic discovery of the example programs; a classification of every LLVM attribute
  kind in the front; a pre-push check of the exact revision being pushed; a guard against host paths, logs and
  stray files in the tree; no work-in-progress commits on `main`; a lint against catch-all match arms in library
  code; a flag on bare time constants in scripts.
- **Test-writing rules** drawn from past findings go into `docs/DESIGN.md`, "Tests".
- **Order of the next work**: fix the two replay panics and the canceled-keeps refusal ("Known weak spots";
  done on 2026-11-16: a failed rewind is atomic on every path, compared on the whole machine in
  `crates/exec/src/atomic_rewind_tests.rs`, and keeps are refused by their net XOR);
  the decisions above that change the device program and the executor; the front's fallback (step 4); files and
  clocks; the checks; then growing the SQL oracle (a cost at a large size needs a cost model, a design question
  of its own).

## Decisions the maintainer took on 2026-11-16, in the afternoon

Taken after the design audition (its own section below) and on the three questions then open ("Questions the
maintainer answered on 2026-11-16, in the afternoon"). Where one changes a decision of the morning it says so,
and it is the later one that holds.

- **NaN payloads.** A result that differs from the native one only in which input NaN's payload it carries
  counts as agreement, compared by a rule that allows exactly this. The bit-for-bit debt is dropped.
- **The coherent class stays as documented for now.** A controlled in-place update of ordinary memory
  (`cells[0] += 2` under a qubit) is not added to the guaranteed class. Adding it waits for an oracle that
  compares phases as well as weights, because the class may never shrink. (The decision also placed such
  updates under marks, which were removed on 2026-11-17; the front refuses them.)

Its decisions on rewinds, machine states in superposition, time and the call form went with them on
2026-11-17. The stop of the run at an `apply` faulting for some argument values stays the simulator's default.
## Decision the maintainer took on 2026-11-16, in the evening

- **`apply`, `qalloc` and `qfree` are not retired** until the maintainer decides otherwise: the forms may suit
  front ends for other LLVM languages. They stay first-class forms of the device program, with their tests,
  examples and documentation, and the front may keep emitting them.

## Questions the maintainer answered on 2026-11-16 (kept for their detail)

- **Return addresses** (`2bf0b69`): the outermost frame gives `0xFFFF_FFFF_0000_0000` (natively an address in the C
  library's startup) and a level beyond it 0 (natively unspecified). Keep? Levels above 0 follow the device's
  frames, which natively needs frame pointers kept and sibling calls off (plain native `-O2` crashed at level 1).
- **Calls through another prototype** (`329ef7a`; its independent testing pass `4409160`, sol: 2,880 native
  comparisons, 72 coherent argument values, 1,101 further runs and 27 corpus programs, no wrong result): every call through a function pointer now compares its target with
  the address-taken functions the device would call wrongly (musl tests: 107 to 353 more steps, 0.06 % to 5 %, and
  5 % to 16 % more device code). Cheaper: compare only for unprototyped pointer calls (about 11 steps), leaving a
  typed pointer call to a function with other argument or result sizes a `bad_indirect` fault instead of agreeing
  with native. On the musl corpora (`64571ac`) every program that agrees takes more steps (median 2.0 % GCC, 1.5 %
  c-testsuite, 1.8 % `ieee/`; largest `bcp-1` +21.8 %), the dispatch in musl's own calls through pointers. Keep
  full coverage?
- **`setjmp`/`longjmp`.** (1) `docs/DESIGN.md` ("Non-local jumps") lets a stale jump record succeed when a later
  call of the same function sits at the same depth and stack address (C leaves it undefined; the testing pass's
  probe returned 77). Keep that, or fault by name? (2) Since `595339c` a copied `sigjmp_buf` carries its own saved
  mask and the mask is restored before the jump, as glibc (the native reference) does; musl's assembly restores
  from the original buffer, which differs only if the original is saved again after the copy. Keep glibc's?

- **Complex division: compiler-rt or libgcc?** compiler-rt's division (decided) fails GCC's three `cdivchk`
  accuracy checks natively, which pass with libgcc, the runtime of the corpus's native reference. When the
  `FENV_ACCESS` refusal goes they will be counted as wrong results. Keep compiler-rt and compare those against
  a `--rtlib=compiler-rt` native build, or vendor libgcc's division (GPL with the GCC runtime exception), or
  something else? (historical compiler-rt experiment, since superseded by the decision above and `rt/libgcc`.)

- **Floating-point environment**: keep the named fault for non-default rounding modes and flags, or make them real
  through SoftFloat's state? (The float runtime lets the optimiser delete its flags today.)
- **Exit status**: the device reports the full 32-bit `exit` value; a process status is its low 8 bits. The corpus
  harness compares modulo 256, the integration tests exactly. Mask at the boundary?
- **The fault code space is full**: `bad_rewind` took code 15, the last that fits `Fault::CODE_WIDTH` (4 bits;
  a fault register is at least that wide). An invalid jump record therefore shares `bad_indirect` (a control
  transfer through a value that names no valid target) instead of a `bad_longjmp` of its own. Widen the code
  to 5 bits (every fault register one qubit wider; about 24 hand-written programs allocate 4) and give it its
  own code, now or when the next fault comes?
- **Time and randomness on the device** (clock start value, entropy image): needed before the earlier workspace's
  clock and entropy models can be carried over (`docs/SALVAGE.md`).
- **Equal-priority constructor order across separately compiled objects** follows a native build of the linked
  module, not separately linked objects (C leaves it unspecified). Record as a debt, with the route of lowering
  startup per unit before linking?

## Questions for the maintainer, as they stood in the old HANDOFF


- **Which bytes hold qubits, for the fault `qubit_memory_access` (2026-11-17, step 3 of the work). ANSWERED
  at about 15:35 UTC:** measuring bytes at an address makes them ordinary memory again, holding the result
  ("i agree with the fable note. I like the philosophy of Soeren Wilkening: 'everything is quantum: if it is in a
  classical config, and only classical stuff happens, we can approx it as classical. as soon as quantum touches it
  it becomes quantum' measurement is the antithesis of that philosophy"; "Resumed on 2026-11-17"). **Built** (step 3 of
  "Next steps, in order", 4): a `measure` at an address that measures all eight bits of a byte makes it ordinary
  memory holding the result; a byte measured in part keeps holding qubits (`docs/DESIGN.md`, "Qubits in
  memory"). Still open: a release of qubits at an address without measuring, as `qfree` is for a register (a
  new instruction, so the maintainer's to decide).
- **Ordinary code that needs a definite value from bytes holding qubits (2026-11-17, taken by the advisor
  with the decision of about 15:35 UTC).** Where ordinary code needs such a value (console output, a jump in
  control code, the exit code), the front refuses and asks for a measurement the programmer writes; it does not
  insert one. Cheap to reverse; the alternative would be a measurement the compiler inserts, which the decision
  rules out for stores.
- **Where a span of memory written under a qubit starts, when an earlier call may have left the bytes holding
  qubits (2026-11-17, rule A at memory; taken, cheap to reverse).** The front reads the bytes' old value with an
  ordinary load where the span starts, so the shadow's value is known (the clean form). It cannot see across
  calls whether the bytes still hold qubits from an earlier call; if they do, that load is the named fault
  `qubit_memory_access`. Options: (a) as taken; (b) without the load, the exchange alone (correct whatever the
  bytes hold, but the old value is then unknown: overwrites keep it, with the warning, and rule B refuses loops
  that overwrite); (c) the control program keeps, in ordinary memory, a flag per object saying whether its bytes
  hold qubits, and the front writes both forms (no new instruction). Recommendation: (a) now, (c) when a program
  needs it.
- **A function the host may call, with pointer arguments, while memory holds qubits (2026-11-18, rule A at
  memory; taken, cheap to reverse).** The front cannot see the calls the host makes to a function with external
  linkage, so it treats such a function as callable with any pointers: two of its pointer arguments may name the
  same bytes, and either may name a global it reads. Where that could reach bytes holding qubits, the call, the
  access or the second object is refused by name with the route (`docs/DESIGN.md`, "Code under a qubit").
  Alternatives: (a) as taken; (b) treat the entry functions the tests and the host name as the only external
  callers, with the arguments they pass; (c) a check at run time of the addresses, choosing one shadow or two.
  Recommendation: (a) now, (c) when a program needs it.
- **The table of control bits for a gate loop whose passes decide on qubit-dependent values carried between
  passes (2026-11-17, rule C, not built; nothing taken).** `t = x; for (i = 0; i < n; i++) { if (t & 1)
  h(y); t = step(t); }` with `n` an ordinary run-time value. The decided form is one applied function
  returning a table of control bits for all passes, computed before the loop and cleared after it. Two
  things the C does not give: the table's width (one bit per pass and gate site, so as wide as `n`, a
  run-time value), and a way for the control program to name the table's bit for pass `i` (a register bit is
  named by a constant). Options, none of which adds a bound per loop: (a) build the table only when the trip
  count is a constant in the C of at most 64 passes times gate sites, the control program choosing the bit
  of pass `i` by comparing `i` with each constant index (code in proportion to the table, no new instruction);
  (b) for any `n`, one small `apply` per pass computing that pass's decision from `x` and `i` (it reruns the
  passes before it inside the applied function: about `n²/2` passes of work in all, each `apply` with its
  budget, allowed by the decision on loops with an ordinary trip count); (c) the table in qubit-held memory
  bytes indexed by an ordinary address, after rule A at addresses. Recommendation: (a) first (exact, cheap,
  covers loops LLVM did not unroll), then (b) for run-time counts. Today the loop is refused by name.
- **Results of code under a qubit wider than one register (2026-11-17, rule B; taken, cheap to reverse).** A
  register holds at most 64 qubits, and one `apply` writes one register. Taken: the code stays one applied
  function, which takes the number of a 64-bit result word as an ordinary argument and computes every word
  before choosing the one asked for (so each run takes the same steps); each word is one `apply` into its
  variable or one pair around a fresh register, all with the same budget. Cost: two runs of the whole code per
  register instead of two in all. Options: (a) as taken; (b) refuse results wider than 64 bits by name; (c) a
  register or an `apply` target wider than 64 qubits, a change of the device language. Recommendation: (a)
  until a program's cost shows otherwise, then (c).
- **Applied calls (2026-11-17, step 6; each taken, cheap to reverse).** A call with qubit-dependent arguments
  whose result is unused, to a function that may write memory: taken, refused by name (applied, it would do
  nothing; its writes are its purpose). Recommendation: keep. Two such calls in one computation when one may
  write memory: taken, refused by name (in one applied function the second would see the first's writes, while
  under the rule each starts from memory as it was). Route: one register per call, computed before and cleared
  after the computation that uses it. Recommendation: build it when a program needs it. The warning's reach:
  taken as written in "Applied calls (2026-11-17)"; no warning proves nothing. Recommendation: keep, extend if a
  real program misses it.
- **Applied functions and qubits in memory (2026-11-17).** Taken, per the orchestrator's brief: inside `apply`
  the rule is the same, so an applied function cannot read qubits in memory; before, each run saw its
  configuration's values. A program copies the qubits into a register with controlled X gates, applies, and
  copies back (an expansion into gates and `apply`; the Grover test with x in memory does this). Question: is
  a derived form wanted that names bits at addresses among an `apply`'s arguments, defined by that expansion?
  Recommendation: yes once C functions take qubits through pointers.
- **Names left from the removed machinery** (2026-11-17): the journal-content observer's public API still
  counts and lists `apply`'s runs as `branches` (`ApplyJournal::branches`, `BranchJournal`, `branches_total`,
  `branches_present`), as does the front's test helper `branches`; `Stats::leftover_qubits` counts the columns
  the simulator keeps after a nonzero release; and the experiments' READMEs (`experiments/journal-content`
  most) still say "worlds". Taken: unchanged for now (the rename touches the observer, its classifiers, their
  tests and the experiments' READMEs); `RunError::RegionFault`'s count is `faulting` and its message says basis
  configurations. "Region" stays in fault and option names (`quantum_in_region`, `--region-budget`,
  `allow_region_faults`); `docs/DESIGN.md` defines it as the applied function. Recommendation: rename to
  `runs` / `configurations` / `kept_qubits` in a step that touches the observer anyway.
- **Fault codes 15** (`bad_rewind`, removed) **and 11** (`dirty_free`, removed when `qfree` became the partial
  trace): taken, left unused rather than renumbering, since codes are stable and a program may have measured
  one; the new `qubit_memory_access` took 17. Recommendation: keep them unused.
- **`printf("%a")` of a subnormal double (2026-11-17, the Opus testing pass):** the device prints musl's
  normalised spelling (`0x1p-1074`), the native reference glibc's denormal one (`0x0.0000000000001p-1022`);
  musl also rounds `%.3a` of `0x1.fffffp-1023` to `0x2.000p-1023`. Equal values, both conforming C; a native
  musl build prints what the device prints. Taken: unchanged, witness ignored
  (`front/tests/tests/printf_hex_float.rs`). Recommendation: follow glibc, as for a copied `sigjmp_buf`,
  by an overlay of musl's hexadecimal branch of `fmt_fp`, low priority; or record musl's spelling as the
  device's and drop the witness.
- **Open; changed by the work of 2026-11-17:** with `qfree` the partial trace, the option for the machine's
  meaning distinguishes only the stop at an `apply` faulting for some argument values, so
  `Options::machine_meaning` (`bennett run --machine-meaning`) now does exactly what `allow_region_faults`
  (`--allow-region-faults`) does. Taken (easiest to reverse): both kept, documented as the same. Recommendation:
  keep one; `--allow-region-faults` says what it does, `--machine-meaning` says why.
- **The NaN payload rule and the default NaN** (e7). Taken: two NaN results agree when each carries the
  payload of one of the tuple's NaN operands or the default NaN's, the sign free. The default NaN is not an
  operand of the helper, but it is an operand of the inner operation whose operand order differs (an inner
  `0/0`); without it 1,476 of 164,096 `__divdc3` tuples fail. Recommendation: keep. The fast grouped checks
  of `front/tests/tests/complex.rs` still count any two NaNs as equal (looser than the rule); route: give
  their comparison the operands, as `compare.py` has them, and apply the same rule.

## Questions the maintainer answered on 2026-11-16, in the afternoon (kept for their detail)

Each recommendation was taken ("Decisions the maintainer took on 2026-11-16, in the afternoon").

- **NaN payloads of the complex helpers.** Over 2,532,864 inputs the device's libgcc helpers differ from the native
  archive in 50,952 results, all in which input NaN's payload the result carries; nothing else differs, and both
  x87 helpers match completely. Measured cause: native code generation commutes `fadd`/`fmul` operands, and SSE
  propagates its destination operand's NaN; run natively in LLVM's operand order, every bit matches the device
  (`rt/libgcc/README.md`); the independent testing pass showed the other half: the same IR with one fixed
  operand order per instruction reproduces the archive on every tuple, and the host's GCC rebuilds the
  archive's six members exactly from the vendored source (`exact/commute.py`, `exact/archive.py`).
  C does not promise which input NaN's payload a result carries. Accept payload
  differences of this kind as agreement? Recommendation: yes, compared by a rule that allows exactly this. Taken
  meanwhile (easiest to reverse): the bit-for-bit requirement stays, recorded as a debt with its route (preserve
  the archive's per-operation operand order through helper compilation and SoftFloat lowering).

- **Controlled updates of ordinary memory and the coherent class.** The fallback oracle's testing pass asks whether a
  controlled in-place update of ordinary memory (`cells[0] += 2` under a qubit, as in its `nested` and `loop`
  programs) belongs to the documented coherent class; `docs/DESIGN.md` and `docs/MARKERS.md` limit the class to
  qubit variables. If the class grows, the oracle's weight-only checks would also accept a fallback that
  collapses such updates, so its checks must grow with it. Recommendation: keep the class as documented.
  Taken meanwhile: as documented.

## What is still refused, and what removes it, as the old HANDOFF had it

| Refused today | What removes it |
|---|---|
| Remaining runtime operations (locks, links, directory enumeration, block transport, permissions/metadata, image loader and allocation exhaustion) | Runtime debts below; step 1 above |
| A call through another prototype where x86-64 does not determine what is read: the upper half of a 32-bit value, a missing argument that is read, an integer from a floating-point register, a variadic floating-point argument without `%al`, a narrow argument that is not the extension the callee relies on (named fault `unreachable` when the call runs); a direct call whose argument differs from its parameter only in register class (native -O0 and -O2 disagree) | Nothing to remove: the native result is not determined (`docs/DESIGN.md`, "Calls through a prototype"). Conservative, removable by a finer model where named: a variadic floating-point argument after an unread named one, a call whose result is used only by dead code before the optimiser, values in memory read at another place |
| A qubit-dependent call of a function that uses `setjmp` | The front's own effect summary of `setjmp` (writes only its buffer) when deciding what runs coherently (`docs/DESIGN.md`, "Non-local jumps") |
| `__float128`; `powi` on `_Float16`/`__bf16`; `#pragma STDC FENV_ACCESS` (with it musl's `ilogb`/`ilogbl` in the corpus accuracy checks; libgcc's `__divxc3` itself works); non-default rounding modes and floating-point flags | Step 5 above |
| A store into memory under qubit control outside a call; a value needed after it changed; qubit variables in structs, heap objects or passed to functions; gates in a loop under qubit control whose trip count depends on a qubit or whose passes decide on qubit-dependent values carried between them | A call with qubit-dependent arguments, whatever it writes, is applied whole since step 6 ("Applied calls (2026-11-17)"). Code without gates under a qubit that writes qubit variables of known value or XORs into them is one `apply` since rule B. Gates in a loop with an ordinary trip count are kept in the loop since rule C. For the rest, the decision of about 15:35 UTC ("Next steps, in order", 4): a gate loop deciding on values carried between passes (the table of control bits); stores that keep their value in qubits at the bytes written (an overwrite of a qubit variable that cannot be erased keeps its old value in qubits released by `qfree` since rule A's first part) |
| A qubit-dependent value used by ordinary code or printed; measurement under control | Channels |
| A qubit-dependent call, to a function that may write memory, whose result is unused; two such calls in one computation when one may write memory; quantum operations in `main` of a program linked with musl | "Applied calls (2026-11-17)": nothing to remove for the first (applied, it would do nothing); one register per call for the second; classifying control functions through indirect calls, or a startup that calls `main` directly, for the third |
| Non-empty inline assembly; code without source | An emulator of the real machine, compiled as an ordinary program |
| A floating-point operation that reads the subnormal mode (arithmetic, comparison, conversion from floating point, intrinsics other than `fabs`/`copysign`/`is.fpclass`) in a function promising a non-IEEE mode (`-fdenormal-fp-math=preserve-sign`, `positive-zero`, `dynamic`, or the `-f32` form); moves and sign/magnitude bit operations there are accepted | The floating-point environment carried through SoftFloat's state (flush inputs and outputs as the promised mode says), compared with native code run under MXCSR DAZ/FTZ |

## How work has been done here

- One goal at a time, from the centre outward; correct first, cheap second.
- Measure before deciding; find the fact that could sink the idea early.
- An implementer builds; one independent testing pass looks for wrong answers; findings are fixed and become
  regression tests; no repeated review rounds.
- Real design decisions are put to several independent designers and compared before the maintainer decides.
- Nothing private goes into the tree.
- Since 2026-11-15 (maintainer: land the work and push regularly): each job works in its own checkout of this
  repository, runs `cargo test`, clippy, fmt and `front/test.sh`, rebases on `main` and pushes each finished step
  to `main`; unfinished work goes to a `wip/` branch, never to `main`. A persistent advisor holds the picture and
  launches one job per goal; launches stop when the quota's pace is reached.
- Models in use for this work since 2026-11-17: implementers Claude Opus 5.5; independent tests, reviews and
  references gpt-6.2-sol (gpt-6.1-sol did the passes of 2026-11-17 until the evening); Muse as a reader.

