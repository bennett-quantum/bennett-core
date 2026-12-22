# 2026-12-22 · Vision, order of work and question 11

## The vision

The maintainer approved [the vision](../VISION.md) as drafted, which answers [question 6](2026-12-01-decisions.md#question-6). Three of its choices
differ from the [October vision](../history/NorthStar.md):

- Grover over SQLite is counted in gates for a million rows beside the cost of an ordinary scan. October asked only
  for an honest cost at a large size.
- Julia is one of the languages that follow C, no longer the face of the project.
- Running whole programs backwards is no goal of its own.

## The order of work

The maintainer confirmed this order, which replaces the advisor's proposal of 2026-12-01: Collatz, then SQLite in
gates, then the rest in its earlier order ([Next steps](../../HANDOFF.md#next-steps)). Reason: programs run correctly in superposition, and what
they cost in gates is the open question. The one SQLite count so far is an archived branch's (16 rows, about 7.4 million
Toffolis per oracle call and 1.2 million qubits, [the settled branches](2026-11-30-settled-branches.md)); how it grows with the number of rows is not
measured.

## Question 11

[Question 11](2026-12-01-decisions.md#question-11) asked what limits the width analysis of saved decisions. The maintainer's answers:

- No magic numbers. A derived lower bound is the target ([the derivation](2026-12-22-width-floor.md)).
- The unit is bits written, with a gate charged at its record.
- No lookup tables: the emitter does not replace a program's own steps by a circuit for its table of values, even where
  that is far cheaper (148 Toffolis for this Collatz).

## A second host

The checks were run on a second machine: Linux 6.18, 64 hardware threads. Before any change `cargo test` had 915 passed,
0 failed, 17 ignored, and `front/test.sh` 325 passed, 1 failed, 27 ignored. The failure was the test's: Linux 6.19 moved
rename's ancestor check ahead of its trailing-slash check, and the device follows the newer order. The fixture now
translates the two rows that differ when the host's kernel is older.

Two things about running the checks:

- The test files that link musl each rebuild the library in `target/musl`, so two of them must not run at once in one
  checkout (19 false failures when they did).
- Without `strace`, `rt/musl/build.py` cannot tell what changed and rebuilds every member, about 14 seconds for each of
  those files.
