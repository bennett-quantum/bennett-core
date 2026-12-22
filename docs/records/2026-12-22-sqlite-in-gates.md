# 2026-12-22 · SQLite in gates: the copy limit is gone

The gate emitter refused the query of Grover over SQLite (`examples/grover_sqlite.c`): it copies a function for each
call path and stopped at 16,384 slots and program points. That limit is gone. Calls are now copied in
[two ways](../design/emitter.md#two-ways-to-copy-calls), within an allowance that starts at what loading the module
wrote and doubles.

## The query over 16 rows

Clang `-O0`, budget 5,718 steps, four input qubits, six applies in the program:

| | |
|---|---:|
| Toffolis of one apply | 3,697,047 |
| Toffolis of one oracle call (two applies) | 7,394,094 |
| Scratch qubits of one apply | 1,226,145 |
| Peak qubits of the program | 1,226,160 |
| Ticks of the step machine | 3,031 |
| Compile time of one apply, on a busy machine | 20 to 30 s |
| Memory | 1.8 GB |

All six applies have the same counts. **These circuits have not been evaluated on their inputs.** That check
comes next, before 64 and 512 rows. About 14 s of each apply's time go to a second plan that only confirms
that copying on reach is cheaper.

## No measured count moved

Every circuit that the emitter's tests compile was recorded before and after, with its counts, its peak and a hash of
its gate list. Of 6,054 in both, 6,051 have the same gates and the other three the same counts and peak. Ten applies
that were refused for a recursive function no input reaches now compile. Eight records are gone with the tests of the
limit: six refusals, and two circuits of one gate each from
`indirect_targets_respect_the_call_copy_work_limit`, whose successor `an_indirect_site_can_have_any_number_of_targets`
compiles to the same gate.

The front suite passes as before (326 passed, 28 ignored). The 33 different circuits its programs compile, Grover, Shor,
Collatz and the thesis example among them, have the same gates before and after. So no measured row has more Toffolis,
scratch or peak qubits.

## Random programs

36,000 random programs with direct and indirect calls, loops, memory and faults, each compiled at five budgets in both
modes: 360,000 circuits. Each gave the state of direct evaluation on every input. Against the emitter before:

| | Circuits | Programs |
|---|---:|---:|
| Refused before, compiles now | 20 | |
| Same Toffolis and scratch | 326,496 | |
| No worse in either, better in one | 32,051 | |
| Fewer Toffolis, more scratch | 1,417 | 745 |
| More Toffolis | 16 | 5 |

The worst has 52 Toffolis for 24 and 30 scratch qubits for 12. The median of the scratch ratios in the fourth row is
1.06, and the largest is 4.8 (350 qubits for 73, with 894 Toffolis for 1,284). The generator is not in the tree.

What was tried for the last two rows:

- Planning the entered calls with the proofs of the full plan gave no dearer circuit in all 360,000. But those proofs
  also cover the calls no input enters. They wrote 18 times the allowance at the median and up to 3,536 times, and on
  the SQLite query they had not ended after 50 s. A cap at what the general return proofs wrote is too small: the
  median need is 4.8 times that.
- Dropping the edges no input takes from the second plan, and keeping an operand's bit whenever it is a literal, each
  made some circuits dearer.
- Preferring the plan whenever it was better in either count leaves 4 circuits in the fourth row instead of 1,417. It
  would also take a plan that saves one qubit for any number of Toffolis.

The cost is [a debt](../DEBTS.md#gate-emitter), pinned by a test.

## Mutation

`cargo mutants --in-diff` over the changed lines with the emitter's tests, before the landing: 215 mutants, first 133
caught, 16 timeouts, 22 not viable and 44 missed. The missed ones showed routes without a test: a call a construction
asks for, a plan that loses to copying on reach, a plan that wins after many ticks, a wide apply that only the planner
compiles, a switch with one edge taken, and the allowance's own arithmetic. The missed ones were run again with new
tests. That leaves 167 caught, 9 timeouts (endless loops), 16 missed, and one redundant match arm that was deleted. Of
the 16:

- Ten concern when the second plan is given up: its early stop once it is dearer, and the allowance for the calls it
  asks for. They bound the work; the choice between two finished circuits is tested.
- Three give the same circuit: a shortcut for slots that stay 0, an OR of disjoint bits as XOR, and an address without
  a target taken as a dispatch without targets.
- Two are an older comparison on a moved line, `budget > 2` against `>= 2`.
- One, `stops_with_arguments` taken as false, is an older rule that no test pins.
