# 2026-12-23 · Clearing temporary qubits by measuring them

## Clearing temporary qubits by measuring them

[The vision](../VISION.md) said that the compiler never adds a measurement the program did not ask for, as the
[decision of 2026-11-17](2026-11-17-resumption.md#resumed-on-2026-11-17) did. A circuit's temporary qubits can be cleared more
cheaply by measuring them than by running their computation backwards (C. Gidney, "Halving the cost of quantum
addition", Quantum 2, 74, 2018), so the maintainer was asked whether that is allowed. The answer:

> yes, allow measurements for temporary qubits only, as a feature flag. hardware vm suppliers must say if allowed or not

It is carried out as follows:

- The flag is off by default. With it off, every circuit, count, file and seeded result is what it was.
- Every device (the simulator, the counter, the OpenQASM writer, a supplier's back end) states whether it allows
  clearing by measurement. A device that says nothing does not compile.
- With the flag on and a device that says no, the run is refused by name before any gate. The compiler does not fall
  back to the dearer circuit.
- Only the compiler's own temporary qubits are measured, never a register of the program, a result, a fault register or a
  control.
- The outcomes of these measurements are random and independent of the state, so they reveal nothing. They are not among
  the program's measurements, and the program's own measurements give the same results for the same seed with the
  flag on and off.

Older records state the rule as it was on their date.
