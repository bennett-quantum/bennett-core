# 2026-11-30 · Branches settled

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
