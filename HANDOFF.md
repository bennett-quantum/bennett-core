# HANDOFF

## State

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

In the order the maintainer confirmed on 2026-12-22. See [the stop](docs/records/2026-11-29-stop.md)
and [the branches settled](docs/records/2026-11-30-settled-branches.md) for archived branch findings.

1. **Collatz:** saved decisions over the private block as a reviewed emitter step from the prototypes ([question 11](docs/records/2026-12-01-decisions.md#question-11)).
2. **SQLite in gates, step 1:** the audit's fixes with a proof-credit rule that keeps every call `main` compiles;
   then the scaling rows (16, 64, 512) on the reviewed step, and the [emitter note's later steps](docs/design/emitter.md#block-apply).
3. **The introductory documents,** written as a manual and not as a reference: a new `README.md`; `docs/MODEL.md`,
   the model from zero in two pages and the one place it is stated; `docs/ARCHITECTURE.md`, the path of a program
   from C to gates; `docs/GLOSSARY.md`; and the thirteen [disagreeing passages](docs/records/2026-12-01-contradictions.md)
   settled from the code and its tests.
4. **What the removal owes:** the two shapes' comparison programs; the restatement and ports of `o19-port4` with
   tests that check what they claim; the 157 class-P ports ([question 8](docs/records/2026-12-01-decisions.md#question-8)).
5. **Three decided changes:** strict mode at the handle `apply` ([question 7](docs/records/2026-12-01-decisions.md#question-7)), the device's memory size ([question 9](docs/records/2026-12-01-decisions.md#question-9),
   with the runtime's arena and stack), the notice ([question 12](docs/records/2026-12-01-decisions.md#question-12)).
6. **The proof plan for claim 12,** then the second paper ([question 3](docs/records/2026-12-01-decisions.md#question-3), [question 4](docs/records/2026-12-01-decisions.md#question-4) and [question 12](docs/records/2026-12-01-decisions.md#question-12)).
7. **Proofs on demand** in the emitter ([question 2](docs/records/2026-12-01-decisions.md#question-2)).
8. **The limits:** the constants table with its scanner gaps closed (S1–S7); outside the emitter, M1, B13, B16, the
   stand-in's `strtok_r` and the column bound (they passed review), then the memory allowance (B12) checked inside a
   gate too, without refusing a program `main` runs; the test tolerances, none wider than its derivation; the
   emitter's caps (B3 to B11) after [question 11](docs/records/2026-12-01-decisions.md#question-11), no row worse than `main`.
9. **[Front and runtime debts](docs/DEBTS.md)**, in their order.

## Open question

**Open, left by the maintainer until that step is built and measured:** the saved-decision width
analysis costs more than the emission it would replace in most measured cases (5.7 to 6.4 times on an OR
countdown, 23.5 at nine input qubits, up to 128 on Collatz at small remaining budgets; less only at long
budgets), so its cap (B6) and the work allowance (B8) cannot be replaced by "a proof spends at most the replaced
emission" without making rows worse. Keep a stated allowance for that one analysis (a definition the maintainer
accepts), emit both and keep the cheaper (about twice the time), or charge per input against a bound on the
saving (none written yet)?

## Where to look

- [The vision](docs/VISION.md).
- Design notes for the [front end](docs/design/front.md), [device and simulator](docs/design/device.md),
  [emitter](docs/design/emitter.md), [runtime](docs/design/runtime.md) and [model](docs/design/model.md).
- [Handle interface](docs/HANDLES.md), [device text form](docs/SYNTAX.md) and [checks](docs/CHECKS.md).
- [Decisions](docs/DECISIONS.md), [debts](docs/DEBTS.md) and [dated records](docs/records/README.md).
- [History](docs/history/), including the [October vision](docs/history/NorthStar.md).
