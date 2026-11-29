//! Numerical comparisons shared by the integration tests. Counts come from the circuit fixture or
//! its independent replay. X, Y, Z and S (including controlled forms) permute or change signs of
//! the real and imaginary components exactly, so they add no rounding allowance.

#![allow(dead_code, reason = "each test binary uses a different subset")]

/// IEEE 754 binary64 round-to-nearest unit roundoff.
const UNIT_ROUNDOFF: f64 = f64::EPSILON / 2.0;

/// First-order rounding allowance for a short calculation on values of magnitude at most one.
/// Multiply by the scale of the quantity when the check requires relative accuracy.
pub const fn operations(count: usize) -> f64 {
    count as f64 * UNIT_ROUNDOFF
}

/// Rounding allowance for an amplitude after general two-by-two complex gates. Each real component
/// is a four-term dot product. Its four rounding units, with the conversion to complex norm and
/// provision for rounded matrix entries, give eight units per gate on a normalized state.
pub const fn amplitudes(gates: usize) -> f64 {
    const UNITS_PER_GATE: usize = 8;
    operations(UNITS_PER_GATE * gates)
}

/// Hadamard preparation on distinct zero qubits has one contributing input per output. Each factor
/// incurs one rounding of 1/sqrt(2) and one rounded multiplication. This is a relative allowance.
pub const fn hadamard_preparation(qubits: usize) -> f64 {
    operations(2 * qubits)
}

/// Allowance for a marginal or a reduced density matrix element. Products involve the error in
/// both amplitudes. Forming a complex product takes up to three dependent rounded operations per
/// component, and accumulating `terms` products takes up to `terms - 1` further additions.
pub const fn probabilities(gates: usize, terms: usize) -> f64 {
    2.0 * amplitudes(gates) + operations(3 + terms.saturating_sub(1))
}

/// One unit at the stand-in's six-decimal output precision (two half-unit errors when comparing
/// printed probabilities). The stand-in omits outcomes below half a unit.
pub const fn printed_probability() -> f64 {
    const DECIMAL_PLACES: u32 = 6;
    1.0 / 10_u32.pow(DECIMAL_PLACES) as f64
}

/// Exact binary64 residue for H on distinct zero qubits followed by their inverses. All prepared
/// amplitudes are equal. The inverse doubles one rounded product and cancels the other exactly.
pub fn hadamard_round_trip(qubits: usize) -> f64 {
    let h = std::f64::consts::FRAC_1_SQRT_2;
    let prepared = (0..qubits).fold(1.0, |amplitude, _| amplitude * h);
    let returned = (0..qubits).fold(prepared, |amplitude, _| 2.0 * (amplitude * h));
    (returned - 1.0).abs()
}
