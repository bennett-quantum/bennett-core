# 2026-12-22 · A floor for the width analysis of saved decisions

The maintainer's answer to [question 11](2026-12-01-decisions.md#question-11): no magic numbers; derive a theoretical lower bound as the target. A
subagent derived it. What is left to choose is under "What cannot be derived".

Base: commit `c00252e`. Program: `collatz.c` in handle form, `-O2`, 8-bit input. **P** = proved, **M** = measured,
**C** = conjectured. `N = 2^n` is the number of assignments of the `n` input qubits.

**Result.** The two constants can go. If the analysis evaluates each emitted gate on all `N` inputs at once, instead
of tracing one input at a time, then "a proof spends at most the replaced emission" holds for every program and every
budget whenever `N` is at most the size in bits of the emitter's gate record. Today's record gives `n ≤ 8`, so 8
is derived, and the 2^20 step limit is not needed. One definition is left for the maintainer (part 3).

## 1. Toffolis

**Contract assumed.** An analysis gives each emitted word of each pass a width such that the word is right, in every
bit a later operation reads, on every input still running. Inputs that have returned do not matter.

**Lemma (P, with two provisos).** Neither the Toffoli count nor the total size of the gate records rises when a width
falls or a pass is dropped. Each gadget's cost is a sum over bit positions, and replacing an operand wire by 0 moves a
position's Toffolis only down: AND 1→0, adder 2→1→0, select 2→1→0, comparison with a constant 1→0. The same cases hold
for the records of all its gates. Provisos: a select does not hold one wire in both operands and narrow only one of them;
and, for the records only, narrowing does not add inversions (X gates) to later operations. No Toffoli violation in 5,000
random pairs of width tables, and no rise in X, CNOT or Toffoli in any circuit of part 3 (M).

**Floor F (P, given the lemma).** F is the emission at the exact smallest widths of each pass. Every analysis within
the contract gives at least F, and saves at most `T0 − F`, where `T0` is the count without analysis. For Collatz, a pass
with value width `m`, product and sum width `a ≥ m + 2` and result width `s` costs `2(3m + a + 2s − 6)`. F comes from a
count model that reproduces exactly the 14 recorded counts (M).

| B | T0 | Today T | F | T / F | Most any widths save | Today saves | F, AND-minimal gadgets |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 26 | 252 | 222 | 200 | 1.11 | 52 | 30 | 144 |
| 50 | 636 | 474 | 412 | 1.15 | 224 | 162 | 292 |
| 100 | 2,568 | 1,332 | 1,104 | 1.21 | 1,464 | 1,236 | 768 |
| 200 | 6,594 | 3,292 | 2,636 | 1.25 | 3,958 | 3,302 | 1,818 |
| 400 | 14,646 | 6,812 | 5,658 | 1.20 | 8,988 | 7,834 | 3,878 |
| 800 | 31,116 | 14,012 | 12,240 | 1.14 | 18,876 | 17,104 | 8,356 |
| 1,151 | 45,390 | 20,252 | 15,274 | **1.33** | 30,116 | 25,138 | 10,382 |

- **Where the 1.33 is.** With one width per slot for the whole loop, taken as the largest value written, 20,252 is
  optimal: ratio 1.00 (P: such a width is at least the true maximum). Widths per pass give 16,286 (M, emitted and
  checked on all 256 inputs). Not computing product and sum bits the select drops gives 15,274 (count model only).
- **Beyond widths.** The last column gives each operation of each pass its own gadget with the fewest ANDs (P for that
  restricted form: a circuit with `t` ANDs has degree at most `t + 1` and at most `t` outputs independent modulo affine
  functions; the independence for `3v` was computed for 3 to 14 bits). The adder in
  `3v`, the select and the two decision ANDs each use about twice their minimum.
- **Before the analysis runs.** `T0` costs one emission (0.12 to 11 ms). F has no useful bound from the text alone: no
  input need reach the second pass, so only the entry test's 12 Toffolis are certain. Tracing any subset of the inputs
  gives a valid lower bound on F (P, by the lemma). At B = 1,151 the first 32 inputs give 9,064, or 59% of F.

**Any circuit at all.** The proved floor is weak: 7 Toffolis (8 at B = 800), from algebraic degree 8 and output rank.
But an exact analysis has evaluated the whole function, so a table circuit is available. Splitting the input 4 + 4,
any function from 8 bits to `k` bits takes at most `44 + 15k` Toffolis (P, by construction). For Collatz it takes **89,
97, 119, 134, 148, 157 and 148** at the seven budgets, with a peak of 44 qubits (M, all inputs, two destinations). So
at B = 1,151 today's circuit is 137 times a known circuit. At B = 26 and 50 the table needs more CNOTs (713 against
391, 969 against 852). Its depth was not measured.

## 2. Work

**Black box (P).** Let the analyser only query `state → next state, word written`. If some width is below its declared
width, it must query every distinct state reached within B. Otherwise an adversary changes the unqueried state's step
to write a full-width word; every answer given stays the same, and the output is wrong. A randomised analysis right with
probability 2/3 on every program needs a third as many queries. The applied function never overwrites its input byte,
so all reached states differ, and today's trace makes exactly this many queries: **ratio 1.00 in steps**.

**With the program text.** Liveness removes the input byte. Slicing removes the update count, which no test reads.
The same argument on the smaller state then gives (P in that model, which hides what the loop body computes):

| B | Today, steps | Distinct live states | Distinct control states | Today / last | Gates replaced |
|---:|---:|---:|---:|---:|---:|
| 26 | 6,607 | 6,337 | 4,474 | 1.5 | 833 |
| 50 | 12,634 | 10,975 | 5,134 | 2.5 | 2,134 |
| 100 | 24,723 | 17,564 | 5,664 | 4.4 | 8,834 |
| 200 | 44,623 | 26,161 | 6,097 | 7.3 | 23,052 |
| 400 | 66,990 | 36,911 | 6,247 | 10.7 | 51,499 |
| 800 | 94,528 | 51,106 | 6,292 | 15.0 | 109,708 |
| 1,151 | 105,607 | 56,011 | 6,376 | 16.6 | 160,195 |

The last state column gives one width per slot; widths per pass need the live states.

**Full knowledge of the text.** For one fixed program only the trivial bound is provable (read the text, write the
answer). For the class of programs, exact widths are NP-hard: a loop body can evaluate a formula into a slot, whose
width is 1 exactly if the formula is satisfiable. Under the strong exponential time hypothesis, no exact analysis runs
in `2^((1−ε)n)` times a polynomial (conditional). So no exact method can be promised that avoids the factor `2^n`.

**Time.** Model floor for the full-state count: eight 32-bit lanes, three vector operations per cycle, 4.5 GHz (typical,
not verified on this machine) give 1.0 µs at B = 1,151 and 0.06 µs at B = 26. Today takes 83 ms and 4.7 ms (M), about
80,000 times as long. This floor ignores all interpretation, so it does not promise that factor. A demonstrated
figure: evaluating the replaced circuit's whole forward half on all 256 inputs takes 447 µs at B = 1,151 and 0.7 µs at
B = 26 (M). That is 186 and 6,700 times faster than today's trace, and yields every bit of every pass.

**Why question 11's test failed.** Today's trace takes about 0.8 µs per step because each step runs the symbolic
emitter. The count alone also fails: at B = 26 and 50 even the smallest state count exceeds the gates replaced, so no
state-by-state analysis can pass if a step is charged like a gate (P in the model above).

## 3. Stopping rule

Let `R(g)` be the bits of the emitter's record of gate `g`: `8 · (size_of::<GateOp>() + controls · size_of::<Wire>())`,
today 384, 448 and 512 for X, CNOT and Toffoli. Charge both sides in **bits written**. For each pass:

1. Emit the pass at its declared widths from the exact state so far (the *trial*). For each trial gate, compute the
   truth table of its target over all `N` inputs: `N` bits.
2. Read off the exact widths on the running inputs. Drop the trial, emit the pass at those widths, and hand the result
   bits' truth tables to the next pass.
3. Stop when no input is running, or when the budget affords no further return.

**Admit the analysis when `N ≤ 8 · size_of::<GateOp>()`; otherwise emit at declared widths.**

**Theorem (P, given the lemma).** The analysis then writes no more bits than the emission it replaces. It writes
`Σ (R(g) + N)` over trial gates. The replaced circuit holds each of those gates twice, forward and inverse, so it writes
at least `2 Σ R(g)`, and by the lemma its records are no smaller than the trial's. The first is at most the second when `N` is at most the mean record, which is at least 384 bits.
`B` cancels, so no step limit is needed. `n = 9` would need a mean of 512 bits, that is, only Toffolis.

**No existing circuit gets costlier.**
- P (given the lemma), for Toffolis: every case admitted today has `n ≤ 8` and stays admitted. Its widths per pass are
  at most today's widths per slot, and its last pass is no later. Above `n = 8` nothing changes.
- M: a prototype gives 216, 440, 1,176, 2,792, 5,992, 12,884 and 16,286 Toffolis at the seven budgets. At all 1,147
  budgets from 14 to 1,160 it is right on all 256 inputs and no higher than today in X, CNOT, Toffoli, peak or depth.
- M: in the 427 analysed compilations to saved decisions that the emitter's own tests make, it is never higher in X, CNOT,
  Toffoli or scratch, and lower in Toffolis on 154. The front's other tests were not run.
- M: whole compilation, in ms (minimum of 15, busy machine):

| B | 26 | 50 | 100 | 200 | 400 | 800 | 1,151 |
|---|---:|---:|---:|---:|---:|---:|---:|
| No analysis | 0.12 | 0.21 | 0.51 | 1.7 | 2.7 | 7.2 | 11.0 |
| Prototype | 0.16 | 0.36 | 0.61 | 1.7 | 2.5 | 6.1 | 8.3 |
| Today | 4.9 | 9.8 | 19.5 | 35.5 | 60.9 | 88.6 | 88.5 |

The prototype works per instruction and evaluates some gates up to three times, so it writes more than the rule's
scheme. The scheme itself is not implemented, and its bit count was not measured.

### What cannot be derived

- **The unit.** Charging a truth-table bit like a gate-record bit is a definition. Charging a gate as one cell and 64
  table bits as one cell would give `N ≤ 64`, refuse `n = 7` and 8, and lose all seven rows. Wall time would admit more
  inputs but make circuits depend on the machine. The limit also follows the record: below 32 bytes, `n = 8` is lost.
- **An exchange rate, if today's tracer stays.** Steps per saved Toffoli have no derivable value. Keeping the seven rows
  needs at least 221 (B = 26), and keeping every budget of the sweep at least 1,589 (B = 25: 6,354 steps for 4
  Toffolis). No fixed rate keeps every possible circuit, since the saving can stay at a few Toffolis while `N · B` grows.
  "Steps at most `N` times Toffolis saved" keeps the seven rows but loses 15 budgets between 17 and 34.

**The maintainer has to choose:**
1. Is "bits written, a gate charged at its record" the unit? The factor 1 is the existing rule for proofs.
2. May the emitter use the table circuit when an exact analysis has finished? It is far cheaper in Toffolis here, but it
   replaces the program's own structure and only exists for small `n`.

## Reproduction

The subagent's scripts and prototype are not in the tree. The advisor ran them a second time on the same commit: the
tables of counts, the state counts, the table circuits (checked on all 256 inputs) and the prototype's seven rows came out
the same. The sweep of 1,147 budgets and the 427 compilations were run once. The proofs were read, not checked by machine.
