//! Clear a finished circuit's scratch by measuring it instead of undoing it with Toffolis
//! (`docs/design/emitter.md`, "Clearing by measurement").
//!
//! The pass reads the finished gate list and assumes nothing about how it was built. It looks for a *run*: writes to one
//! scratch wire, with no gate reading the wire from the first of them to the last, after which the wire holds 0 on every
//! input. It replaces the first write by a measurement and each write by its phase correction, in place.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;

use bennett_exec::{BlockOp, GateBlock, GateOp, RunError, Wire};
use bennett_ir::{FixedGate, Gate};

const X: Gate = Gate::Fixed(FixedGate::X);

/// A function of the state at the start of the circuit, by number. Equal numbers are equal functions, so a wire that
/// holds [`ZERO`] holds 0 on every input. (Different numbers can be equal functions too: then a wire is not cleared.)
type Value = u32;

const ZERO: Value = 0;
const ONE: Value = 1;

/// The values seen so far: 0, 1, what each interface wire held at the start, and XORs of a value and a product of two.
struct Values {
    /// The XOR each value stands for, `None` for the others.
    xors: Vec<Option<[Value; 3]>>,
    numbers: HashMap<[Value; 3], Value>,
}

impl Values {
    fn new() -> Self {
        Self { xors: vec![None; 2], numbers: HashMap::new() }
    }

    fn push(&mut self, xor: Option<[Value; 3]>) -> Result<Value, RunError> {
        let value = Value::try_from(self.xors.len())
            .map_err(|_| RunError::Device("applied circuit has too many gates to clear by measurement"))?;
        self.xors.push(xor);
        Ok(value)
    }

    /// `old` XOR the product of `a` and `b`. The same product twice in a row cancels.
    fn xor(&mut self, old: Value, a: Value, b: Value) -> Result<Value, RunError> {
        let (a, b) = (a.min(b), a.max(b));
        if let Some([before, c, d]) = self.xors[old as usize]
            && (a, b) == (c, d)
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

/// A wire while the list is read.
#[derive(Clone, Copy)]
struct State {
    value: Value,
    /// The first write since a gate last read the wire or it last held 0, and whether a Toffoli has written it from
    /// then on.
    run: Option<(usize, bool)>,
}

/// The wires while the list is read: scratch, which starts at 0, by its place, and the interface by its name.
struct Wires {
    scratch: Range<Wire>,
    inside: Vec<State>,
    outside: HashMap<Wire, State>,
}

impl Wires {
    fn state(&mut self, wire: Wire, values: &mut Values) -> Result<&mut State, RunError> {
        if self.scratch.contains(&wire) {
            return Ok(&mut self.inside[(wire - self.scratch.start) as usize]);
        }
        Ok(match self.outside.entry(wire) {
            Entry::Occupied(state) => state.into_mut(),
            Entry::Vacant(place) => place.insert(State { value: values.push(None)?, run: None }),
        })
    }
}

/// The first and last gate of each run in `gates` that holds a Toffoli, in the order of the first gates. Clearing a
/// run without one would add a measurement and save nothing.
fn runs(gates: &[GateOp], scratch: Range<Wire>) -> Result<Vec<(usize, usize)>, RunError> {
    let mut values = Values::new();
    let zero = State { value: ZERO, run: None };
    let inside = vec![zero; (scratch.end - scratch.start) as usize];
    let mut wires = Wires { scratch, inside, outside: HashMap::new() };
    let mut runs = Vec::new();
    for (index, gate) in gates.iter().enumerate() {
        let mut product = [ONE; 2];
        for (factor, &wire) in product.iter_mut().zip(&gate.controls) {
            let state = wires.state(wire, &mut values)?;
            state.run = None;
            *factor = state.value;
        }
        let old = wires.state(gate.target, &mut values)?.value;
        let value = values.xor(old, product[0], product[1])?;
        let state = wires.state(gate.target, &mut values)?;
        state.value = value;
        let (first, toffoli) = state.run.unwrap_or((index, false));
        state.run = Some((first, toffoli || gate.controls.len() == 2));
        if value == ZERO
            && let Some((first, true)) = state.run.take()
            && wires.scratch.contains(&gate.target)
        {
            runs.push((first, index));
        }
    }
    runs.sort_unstable();
    Ok(runs)
}

/// `block`, a circuit of X, CNOT and Toffoli gates in one scratch lifetime, with its scratch cleared by measurement
/// wherever that saves a Toffoli.
pub fn clear_by_measurement(block: GateBlock) -> Result<GateBlock, RunError> {
    let name = block.name().to_owned();
    let mut ops = block.into_ops().into_iter();
    let (Some(BlockOp::Allocate(scratch)), Some(BlockOp::ReleaseZero(released))) = (ops.next(), ops.next_back()) else {
        return Err(RunError::Device("clearing by measurement needs one scratch lifetime"));
    };
    let gates = ops
        .map(|op| match op {
            BlockOp::Gate(gate) if gate.kind == X && gate.controls.len() <= 2 => Ok(gate),
            BlockOp::Gate(_)
            | BlockOp::Allocate(_)
            | BlockOp::Clear(_)
            | BlockOp::CorrectPhase { .. }
            | BlockOp::ReleaseZero(_) => {
                Err(RunError::Device("clearing by measurement needs X, CNOT and Toffoli gates in one scratch lifetime"))
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut runs = runs(&gates, scratch.clone())?.into_iter().peekable();
    // The last gate of the run each wire is in, and whether its corrections so far leave a global sign.
    let mut open = HashMap::<Wire, (usize, bool)>::new();
    let mut out = Vec::with_capacity(gates.len() + 2);
    out.push(BlockOp::Allocate(scratch));
    for (index, GateOp { kind, target: cleared, controls }) in gates.into_iter().enumerate() {
        if let Some((_, last)) = runs.next_if(|&(first, _)| first == index) {
            out.push(BlockOp::Clear(cleared));
            open.insert(cleared, (last, false));
        }
        let Some((last, sign)) = open.get_mut(&cleared) else {
            out.push(BlockOp::Gate(GateOp { kind, target: cleared, controls }));
            continue;
        };
        *sign ^= controls.is_empty();
        let (ends, sign) = (*last == index, *sign);
        if !controls.is_empty() {
            out.push(BlockOp::CorrectPhase { cleared, controls });
        }
        if ends {
            open.remove(&cleared);
            if sign {
                out.push(BlockOp::CorrectPhase { cleared, controls: Vec::new() });
            }
        }
    }
    out.push(BlockOp::ReleaseZero(released));
    Ok(GateBlock::from_ops(name, out))
}
