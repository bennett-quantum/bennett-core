# HANDOFF

## State

**2026-12-23 was a day of cheaper circuits.** The measure is SQLite in gates: one `apply` of the query of Grover over 16
rows. An oracle call is two such applies. The circuit is run on all 16 inputs and compared with direct evaluation.

| One `apply`, 16 rows, from the C sources | Toffolis | Scratch qubits |
|---|---:|---:|
| This morning, `af198bc` | 3,697,871 | 1,226,517 |
| Now, `eaa49b3` | 1,175 | 859 |

Which landing gave which part. Here the device program is kept as it was in the morning, so that only the emitter
changes; it ends at 1,675 where today's front end gives 1,175:

| Landing | Toffolis | Scratch |
|---|---:|---:|
| [A state for each program point](docs/records/2026-12-23-state.md), with three cheaper gadgets (`5096b42`) | 617,284 | 39,489 |
| [Short division by a constant](docs/records/2026-12-23-gates.md) (`ad9bf25`) | 44,912 | 11,193 |
| [Inputs wait for each other where routes join](docs/records/2026-12-23-schedule.md) (`c61dfa6`) | 21,243 | 8,284 |
| [Inputs with different loop constants stay apart](docs/records/2026-12-23-state.md#later-the-same-day-inputs-with-different-loop-constants-stay-apart) (`6a45329`) | 12,267 | 4,983 |
| [A bit that is the same for every input is a constant](docs/records/2026-12-23-schedule.md#second-step-known-bits) (`4d52ef9`) | 1,977 | 1,225 |
| [Loads share the tests of their addresses](docs/records/2026-12-23-gates.md#shared-matches-for-memory-loads) (`7bf7c95`) | 1,675 | 1,082 |

**These figures do not carry over to a large table.** The emitter runs every input at compile time (the *replay*) to
learn which program points are reached, which addresses occur and which bits are constant. That takes at most eight
input qubits. Over 64 rows, six qubits, the same fixed program takes 4,689 Toffolis and 2,498 scratch qubits, right
on all 64 inputs. Over 512 rows, nine qubits, the emitter on `main` refuses the query. The figure that speaks to a
million rows is the one without the replay, and `main` cannot produce it yet.

Two more things came in. [Temporary qubits may be cleared by measuring them](docs/records/2026-12-23-clearing.md),
with `--clear-by-measurement`, off by default. The [front end simplifies once
more](docs/records/2026-12-23-program.md) after its own lowerings, which shortens the longest run of the query from
5,718 steps to 3,709. The [scoreboard](docs/records/2026-12-23-measure.md#scoreboard) has all ten benchmark
programs.

**In flight when this was written, not on `main`:**

- *More than eight input qubits*: the step machine keeps a list of cases for each point instead of the replay, and
  `--without-replay` turns the replay off. Its author reports 2,222 Toffolis over 16 rows without the replay, 10,821 over 64 and
  114,787 over 512, before the shared address tests. Nobody else has checked these.
- *A repeated product becomes a CNOT*: a pass that copies a product a wire already holds instead of computing it again.

**Held back:** compiling the C units so that LLVM may inline their functions. It takes the 16 rows to 976 Toffolis,
but SQLite's stack from 126,784 to 276,224 bytes, so a program that returns today could stop with `stack_overflow`.
It is on the local branch `inline-units`, which is not pushed. [The
record](docs/records/2026-12-23-program.md#held-functions-that-llvm-may-inline) says what it needs first.

**Not finished:** the whole of `scripts/check.sh` has passed on `c61dfa6`. The landings after it passed the
benchmark and their authors' tests, and the full run on them was still going. Three mutation runs of changed lines
were still going too: the constants of loops (`6a45329`), the division (`151b2a2..ad9bf25`), and the benchmark and
random-program tools.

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

Item 1 is a proposal of 2026-12-23. The rest is in the order the maintainer confirmed on 2026-12-22; its first step,
Collatz, [is done](docs/records/2026-12-22-collatz.md), and its [width analysis](docs/records/2026-12-22-widths.md)
has a derived limit. See [the stop](docs/records/2026-11-29-stop.md) and [the branches
settled](docs/records/2026-11-30-settled-branches.md) for archived branch findings.

1. **Cheaper circuits, measured without the replay.** In this order:
   1. Read the verdicts of the unfinished runs above, and land the two steps in flight if they have not landed.
   2. Give every SQLite row in both forms, with and without the replay, at 16, 64 and 512 rows, and take the one without as
      the goal. Then [bound loops and addresses without the replay](docs/DEBTS.md#gate-emitter), from ranges, known bits and the bits of
      the input that an address is made of.
   3. Let values that are not live together [share a slot of the frame](docs/DEBTS.md#device-and-simulator). Then the inlining
      step can land.
   4. Decide for each loop, and not for all at once, whether inputs stay apart.
   5. Loads grow most with the table: share one address decoding between loads that run together. The [front end's
      record](docs/records/2026-12-23-program.md#tried-and-left-out) names 31 pairs of byte loads that are one 16-bit load.
   6. Derive a lower bound for the 64 and 512 rows, so that the figures have something to be compared with.
2. **The introductory documents,** written as a manual and not as a reference: a new `README.md`; `docs/MODEL.md`,
   the model from zero in two pages and the one place it is stated; `docs/ARCHITECTURE.md`, the path of a program
   from C to gates; `docs/GLOSSARY.md`; and the thirteen [disagreeing passages](docs/records/2026-12-01-contradictions.md)
   settled from the code and its tests.
3. **What the removal owes:** the two shapes' comparison programs; the restatement and ports of `o19-port4` with
   tests that check what they claim; the 157 class-P ports ([question 8](docs/records/2026-12-01-decisions.md#question-8)).
4. **Three decided changes:** strict mode at the handle `apply` ([question 7](docs/records/2026-12-01-decisions.md#question-7)), the device's memory size ([question 9](docs/records/2026-12-01-decisions.md#question-9),
   with the runtime's arena and stack), the notice ([question 12](docs/records/2026-12-01-decisions.md#question-12)).
5. **The proof plan for claim 12,** then the second paper ([question 3](docs/records/2026-12-01-decisions.md#question-3), [question 4](docs/records/2026-12-01-decisions.md#question-4) and [question 12](docs/records/2026-12-01-decisions.md#question-12)).
6. **Proofs on demand** in the emitter ([question 2](docs/records/2026-12-01-decisions.md#question-2)).
7. **The limits:** the constants table with its scanner gaps closed (S1–S7); outside the emitter, M1, B13, B16, the
   stand-in's `strtok_r` and the column bound (they passed review), then the memory allowance (B12) checked inside a
   gate too, without refusing a program `main` runs; the test tolerances, none wider than its derivation; the
   emitter's caps (B3 to B11) by [question 11's unit](docs/records/2026-12-22-decisions.md#question-11), no row worse than `main`.
8. **[Front and runtime debts](docs/DEBTS.md)**, in their order.

## Where to look

- [The vision](docs/VISION.md).
- Design notes for the [front end](docs/design/front.md), [device and simulator](docs/design/device.md),
  [emitter](docs/design/emitter.md), [runtime](docs/design/runtime.md) and [model](docs/design/model.md).
- [Handle interface](docs/HANDLES.md), [device text form](docs/SYNTAX.md) and [checks](docs/CHECKS.md).
- [Decisions](docs/DECISIONS.md), [debts](docs/DEBTS.md) and [dated records](docs/records/README.md).
- [History](docs/history/), including the [October vision](docs/history/NorthStar.md).
