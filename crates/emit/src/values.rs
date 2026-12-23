//! Which wires of a finished circuit of X, CNOT and Toffoli gates hold equal values, by numbering the values while the
//! gate list is read (`docs/design/emitter.md`, "Products that a wire already holds" and "Clearing by
//! measurement").

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;

use bennett_exec::{GateOp, RunError, Wire};

/// A function of the state at the start of the circuit, by number. Equal numbers are equal functions, so a wire that
/// holds [`ZERO`] holds 0 on every input. (Different numbers can be equal functions too.)
pub(crate) type Value = u32;

pub(crate) const ZERO: Value = 0;
const ONE: Value = 1;

/// The values seen so far: 0, 1, what each interface wire held at the start, and XORs of a value and a product of two.
struct Values {
    /// The XOR each value stands for, `None` for the others.
    xors: Vec<Option<[Value; 3]>>,
    numbers: HashMap<[Value; 3], Value>,
}

impl Values {
    fn push(&mut self, xor: Option<[Value; 3]>) -> Result<Value, RunError> {
        let value = Value::try_from(self.xors.len())
            .map_err(|_| RunError::Device("applied circuit has too many gates to number their values"))?;
        self.xors.push(xor);
        Ok(value)
    }

    /// The factors a product is numbered by: a value for itself, and a copy of a product for the product.
    fn factors(&self, [a, b]: [Value; 2]) -> [Value; 2] {
        match [a.min(b), a.max(b)] {
            [ONE, copied] => match self.xors[copied as usize] {
                Some([ZERO, a, b]) => [a, b],
                Some(_) | None => [ONE, copied],
            },
            [a, b] if a == b => self.factors([ONE, a]),
            factors => factors,
        }
    }

    /// `old` XOR the product of `factors`. The same product twice in a row cancels.
    fn xor(&mut self, old: Value, factors: [Value; 2]) -> Result<Value, RunError> {
        let [a, b] = self.factors(factors);
        match (old, a) {
            (_, ZERO) => return Ok(old),
            (ZERO, ONE) => return Ok(b),
            (_, ONE) if old == b => return Ok(ZERO),
            _ => {}
        }
        if let Some([before, c, d]) = self.xors[old as usize]
            && [a, b] == [c, d]
        {
            return Ok(before);
        }
        let xor = [old, a, b];
        if let Some(&value) = self.numbers.get(&xor) {
            return Ok(value);
        }
        let value = self.push(Some(xor))?;
        self.numbers.insert(xor, value);
        Ok(value)
    }
}

/// What the wires hold while the list is read: scratch, which starts at 0, by its place as far as a gate has used it,
/// and the interface by its name.
pub(crate) struct Wires {
    values: Values,
    scratch: Range<Wire>,
    inside: Vec<Value>,
    outside: HashMap<Wire, Value>,
}

/// One gate read: the value its target had and has, and the value of the product it adds, if that was seen before.
pub(crate) struct Written {
    pub(crate) old: Value,
    pub(crate) new: Value,
    pub(crate) product: Option<Value>,
}

impl Wires {
    pub(crate) fn new(scratch: Range<Wire>) -> Self {
        let values = Values { xors: vec![None; 2], numbers: HashMap::new() };
        Self { values, scratch, inside: Vec::new(), outside: HashMap::new() }
    }

    pub(crate) fn is_scratch(&self, wire: Wire) -> bool {
        self.scratch.contains(&wire)
    }

    fn value(&mut self, wire: Wire) -> Result<&mut Value, RunError> {
        if self.is_scratch(wire) {
            let place = (wire - self.scratch.start) as usize;
            if place >= self.inside.len() {
                self.inside.resize(place + 1, ZERO);
            }
            return Ok(&mut self.inside[place]);
        }
        Ok(match self.outside.entry(wire) {
            Entry::Occupied(value) => value.into_mut(),
            Entry::Vacant(place) => place.insert(self.values.push(None)?),
        })
    }

    /// Reads one X, CNOT or Toffoli gate.
    pub(crate) fn read(&mut self, gate: &GateOp) -> Result<Written, RunError> {
        let mut factors = [ONE; 2];
        for (factor, &wire) in factors.iter_mut().zip(&gate.controls) {
            *factor = *self.value(wire)?;
        }
        let old = *self.value(gate.target)?;
        let [a, b] = self.values.factors(factors);
        let product = match a {
            ZERO => Some(ZERO),
            ONE => Some(b),
            _ => self.values.numbers.get(&[ZERO, a, b]).copied(),
        };
        let new = self.values.xor(old, factors)?;
        *self.value(gate.target)? = new;
        Ok(Written { old, new, product })
    }
}
