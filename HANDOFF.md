# HANDOFF

## State

**2026-12-23 was a day of cheaper circuits.** The measure is SQLite in gates: one `apply` of the query of Grover
over 16 rows, compiled from the C sources of the tree. An oracle call is two such applies. The code of the day ends
at `32422ae`. Every circuit named here was run on every input and compared with direct evaluation.

| After | Landing | Toffolis | Scratch qubits |
|---|---|---:|---:|
| `37864fa` | None yet: the start of the day | 3,697,871 | 1,226,517 |
| `5096b42` | [A state for each program point](docs/records/2026-12-23-state.md), and three cheaper gadgets | 617,284 | 39,489 |
| `c61dfa6` | [Short division by a constant](docs/records/2026-12-23-gates.md); [inputs wait for each other where routes join](docs/records/2026-12-23-schedule.md) | 21,243 | 8,284 |
| `8d852dc` | [The front end simplifies once more](docs/records/2026-12-23-program.md) after its own lowerings | 21,223 | 8,274 |
| `6a45329` | [Inputs with different loop constants stay apart](docs/records/2026-12-23-state.md#later-the-same-day-inputs-with-different-loop-constants-stay-apart) | 12,257 | 4,978 |
| `34058a7` | [A bit that is the same for every input is a constant](docs/records/2026-12-23-schedule.md#second-step-known-bits) | 1,497 | 1,012 |
| `eaa49b3` | [Loads share the tests of their addresses](docs/records/2026-12-23-gates.md#shared-matches-for-memory-loads) | 1,175 | 859 |
| `70d4f3a` | [A product that a wire already holds is copied](docs/records/2026-12-23-clearing.md#products-that-a-wire-already-holds) | 967 | 859 |
| `32422ae` | [Cases for more than eight input qubits](docs/records/2026-12-23-schedule.md#third-step-more-than-eight-input-qubits) | 967 | 859 |

**What the figures rest on.** Up to eight input qubits the emitter runs every input at compile time (the *replay*)
to learn which program points are reached, which addresses occur and which bits are constant. That is impossible for
a million rows. Above eight qubits it follows [cases](docs/design/emitter.md#which-point-is-emitted-next) from the
program and its data instead, and `bennett-bench count --without-replay` makes it do so for small programs too.
Toffolis / scratch qubits:

| SQLite, one `apply` | With the replay | Without it |
|---|---:|---:|
| 16 rows, from the C sources | 967 / 859 | 1,083 / 964 |
| 16 rows, fixed program | 1,417 / 1,082 | 1,529 / 1,183 |
| 64 rows, fixed program | 3,813 / 2,498 | 3,893 / 2,599 |
| 512 rows, fixed program | not possible | 12,099 / 11,084 |

The two rows for 16 differ only in the program: the first is compiled with today's front end, the second is a device
program linked in the morning and kept, so that it shows the emitter alone. The figures for the fixed programs, the
512 rows among them, are the [schedule record's](docs/records/2026-12-23-schedule.md#with-the-replay-and-without-it)
own: its author checked them on every input, and nobody has repeated the 512 rows or the column without the replay
for them. Without the replay the benchmark's `search`, `switch` and `calls` are refused, because their addresses are
computed from the input, and Collatz takes 30,686 Toffolis instead of 11,256. The same record says what a million
rows still need.

Also new: [temporary qubits may be cleared by measuring them](docs/records/2026-12-23-clearing.md), with
`--clear-by-measurement`, off by default. The [scoreboard](docs/records/2026-12-23-measure.md#scoreboard) has all
ten benchmark programs.

**Not finished:**

- **The full check.** `34058a7` is the last head on which all of `scripts/check.sh` passed. The run on `70d4f3a`,
  with every landing but the cases, started at 13:36, and one on `32422ae` follows. Neither had given a verdict when
  this was written. The benchmark passed on both.
- **Inlining, held back.** The local branch `step2`, not pushed, compiles the C units so that LLVM may inline their
  functions. Before products were copied it took the 16 rows from 1,175 Toffolis to 976. But SQLite's stack grows
  from 126,784 to 276,224 bytes, and a test that returns today then stops with `stack_overflow`. [The
  record](docs/records/2026-12-23-program.md#held-functions-that-llvm-may-inline) says what it needs.
- **Mutation runs of changed lines.** Two were stopped unfinished to free the machine: the division
  (`151b2a2..ad9bf25`), over the whole workspace, after 76 minutes, and the second run of clearing by measurement,
  at 57 of 71 mutants. The run of the loop constants (`6a45329`) had judged 29 of 53 when its record was written.
  The known bits, the cases and the copied products have had none.
- **The front suite on the cases.** Their author did not run `front/test.sh` on the final version. The full check
  does.

### How to measure

- **Benchmark:** `scripts/bench.py --against REVISION` counts ten programs with two builds, runs each circuit on every
  input and names each row that got worse. `--sqlite DIR` adds the SQLite row and takes the SQLite 3.54.1 amalgamation;
  `--programs DIR` takes linked device programs and needs no LLVM.
- **Profiler:** `cargo run --release -p bennett-bench --features profile -- profile FILE.bn` says which instructions
  and which program points the Toffolis go to, and how many inputs are at each point.
- **Random programs:** `cargo run --release -p bennett-random -- run --seed 1 --count 5000 --out new.tsv` checks some 43,000
  circuits on every input in about a minute, and `bennett-random compare old.tsv new.tsv` compares two builds. Take a new
  seed each time. They hardly reach the order for loop constants.

[Checks](docs/CHECKS.md) has the details of all three.

### Before this day

On 2026-12-01 the old layer was removed, the tree was laid out by part and the documents were sorted; `main` was
`3399d320` when that ended. The [removal record](docs/records/2026-12-01-removal.md#state) names the last commits
and the archive pin, and [Contributing](CONTRIBUTING.md) says how a change lands. Nothing is running.

What Bennett is for is in [the vision](docs/VISION.md), approved on 2026-12-22 with [the order of work](docs/records/2026-12-22-decisions.md#the-order-of-work) below.

One part of the December work is not done: the documents a newcomer reads first. `README.md` still has a table of
steps and module states from before the removal, there is no single statement of the model, and thirteen pairs of
passages [disagree](docs/records/2026-12-01-contradictions.md).

**The front end is on handles (accepted 2026-11-25).** Qubits live in the device and C holds only `i64` handles to
them. Every quantum operation is a call of an external function (`front/include/bq.h`): allocate, release (the
partial trace), measure, gate, rotation, width query, and `apply`, which names a plain C function and the qubits it
is applied to. The front translates each call into one device instruction from its run-time operands and never
asks whether a value depends on a qubit. `bennett-cc` checks every C unit's primitive declarations and calls against
a baseline of its own before any optimiser pass, and marks every function it compiles; `bennett-front` refuses by
name a handle program with an unmarked function (`7db177fd`, `24508405`). The C library and the front's runtimes go
through `bennett-cc`.

On `3399d320`, `cargo test` had 915 passed, 0 failed and 17 ignored. `front/test.sh` had 326 passed,
0 failed and 27 ignored.

## Next steps

Items 1 to 4 are a proposal of 2026-12-23. The rest is in the order the maintainer confirmed on 2026-12-22; its first step,
Collatz, [is done](docs/records/2026-12-22-collatz.md), and its [width analysis](docs/records/2026-12-22-widths.md)
has a derived limit. See [the stop](docs/records/2026-11-29-stop.md) and [the branches
settled](docs/records/2026-11-30-settled-branches.md) for archived branch findings.

1. **The verdict of the full check** above, if it is still open. If it is red, find the landing after `34058a7` that
   did it.
2. **The corpora on the final commit:** the C torture corpus and the others in `corpora`. Their last records are
   from November, before every change of this day.
3. **Two questions for the maintainer:**
   - Do figures that depend on the replay count toward the headline, or only those without it?
   - Should `step2` be merged although it needs more stack?
4. **Cheaper circuits.** In this order:
   1. Close the gap between the two columns above, and compute the values of [addresses made from the
      input](docs/DEBTS.md#gate-emitter), so that no benchmark program is refused without the replay.
   2. Let values that are not live together [share a slot of the frame](docs/DEBTS.md#device-and-simulator). Then
      `step2` needs no more stack.
   3. Loads grow most with the table: share one address decoding between loads that run together. The [front end's
      record](docs/records/2026-12-23-program.md#tried-and-left-out) names 31 pairs of byte loads that are one
      16-bit load.
   4. Decide for each loop, and not for all at once, whether inputs stay apart.
   5. Derive a lower bound for the 64 and 512 rows, so that the figures have something to be compared with.
5. **The introductory documents,** written as a manual and not as a reference: a new `README.md`; `docs/MODEL.md`,
   the model from zero in two pages and the one place it is stated; `docs/ARCHITECTURE.md`, the path of a program
   from C to gates; `docs/GLOSSARY.md`; and the thirteen [disagreeing passages](docs/records/2026-12-01-contradictions.md)
   settled from the code and its tests.
6. **What the removal owes:** the two shapes' comparison programs; the restatement and ports of `o19-port4` with
   tests that check what they claim; the 157 class-P ports ([question 8](docs/records/2026-12-01-decisions.md#question-8)).
7. **Three decided changes:** strict mode at the handle `apply` ([question 7](docs/records/2026-12-01-decisions.md#question-7)), the device's memory size ([question 9](docs/records/2026-12-01-decisions.md#question-9),
   with the runtime's arena and stack), the notice ([question 12](docs/records/2026-12-01-decisions.md#question-12)).
8. **The proof plan for claim 12,** then the second paper ([question 3](docs/records/2026-12-01-decisions.md#question-3), [question 4](docs/records/2026-12-01-decisions.md#question-4) and [question 12](docs/records/2026-12-01-decisions.md#question-12)).
9. **Proofs on demand** in the emitter ([question 2](docs/records/2026-12-01-decisions.md#question-2)).
10. **The limits:** the constants table with its scanner gaps closed (S1–S7); outside the emitter, M1, B13, B16, the
   stand-in's `strtok_r` and the column bound (they passed review), then the memory allowance (B12) checked inside a
   gate too, without refusing a program `main` runs; the test tolerances, none wider than its derivation; the
   emitter's caps (B3 to B11) by [question 11's unit](docs/records/2026-12-22-decisions.md#question-11), no row worse than `main`.
11. **[Front and runtime debts](docs/DEBTS.md)**, in their order.

## Where to look

- [The vision](docs/VISION.md).
- Design notes for the [front end](docs/design/front.md), [device and simulator](docs/design/device.md),
  [emitter](docs/design/emitter.md), [runtime](docs/design/runtime.md) and [model](docs/design/model.md).
- [Handle interface](docs/HANDLES.md), [device text form](docs/SYNTAX.md) and [checks](docs/CHECKS.md).
- [Decisions](docs/DECISIONS.md), [debts](docs/DEBTS.md) and [dated records](docs/records/README.md).
- [History](docs/history/), including the [October vision](docs/history/NorthStar.md).
