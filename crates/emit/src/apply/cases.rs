//! What the inputs at a program point can hold, as a list of cases.
//!
//! Every input at the point is in one of the cases, and a column gives a bit's value in each case, where it is
//! known. Bits of one case belong together: two words that were chosen together keep their relation. The cases come
//! from the program and its definite data: a meeting joins those of its routes and drops repetitions. Input qubits
//! are not enumerated, so their number does not matter.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use bennett_exec::Wire;
use imbl::OrdMap;

use super::bits::{Bit, Circuit};
use super::merges::{Held, Merges, Value};

/// One bit per case.
type Set = Vec<u64>;

fn all(count: usize) -> Set {
    (0..count.div_ceil(64)).map(|word| u64::MAX >> (64 - (count - 64 * word).min(64))).collect()
}

fn members(set: &[u64]) -> impl Iterator<Item = usize> {
    set.iter()
        .enumerate()
        .flat_map(|(word, &bits)| (0..64).filter(move |bit| bits >> bit & 1 != 0).map(move |bit| 64 * word + bit))
}

/// The value of a bit in each case, where it is known.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Column {
    zero: Set,
    one: Set,
}

impl Column {
    fn unknown(count: usize) -> Self {
        let none = vec![0; count.div_ceil(64)];
        Self { zero: none.clone(), one: none }
    }

    fn constant(value: bool, count: usize) -> Self {
        let none = vec![0; count.div_ceil(64)];
        if value { Self { zero: none, one: all(count) } } else { Self { zero: all(count), one: none } }
    }

    fn with_flip(self, flip: bool) -> Self {
        if flip { Self { zero: self.one, one: self.zero } } else { self }
    }

    fn says_nothing(&self) -> bool {
        self.zero.iter().chain(&self.one).all(|&word| word == 0)
    }

    fn at(&self, case: usize) -> Option<bool> {
        let is = |set: &Set| set[case / 64] >> (case % 64) & 1 != 0;
        if is(&self.one) { Some(true) } else { is(&self.zero).then_some(false) }
    }

    fn set(&mut self, case: usize, value: bool) {
        let set = if value { &mut self.one } else { &mut self.zero };
        set[case / 64] |= 1 << (case % 64);
    }

    /// Adds what `other` knows of the same bit.
    fn learn(&mut self, other: &Self) {
        for (mine, theirs) in [(&mut self.zero, &other.zero), (&mut self.one, &other.one)] {
            for (mine, theirs) in mine.iter_mut().zip(theirs) {
                *mine |= theirs;
            }
        }
    }

    fn and(&mut self, other: &Self) {
        for (mine, theirs) in self.zero.iter_mut().zip(&other.zero) {
            *mine |= theirs;
        }
        for (mine, theirs) in self.one.iter_mut().zip(&other.one) {
            *mine &= theirs;
        }
    }

    fn xor(&mut self, other: &Self) {
        for word in 0..self.zero.len() {
            let (zero, one) = (self.zero[word], self.one[word]);
            self.zero[word] = zero & other.zero[word] | one & other.one[word];
            self.one[word] = zero & other.one[word] | one & other.zero[word];
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Wire(Wire),
    /// A bit of a merge.
    Merged(u32, u32),
}

/// The cases of the inputs at one program point.
#[derive(Clone, Debug)]
pub(super) struct Cases {
    count: usize,
    /// The cases some input here can be in.
    here: Set,
    columns: OrdMap<Key, Rc<Column>>,
    /// The least and the most steps that an input of each case had taken when the cases last met.
    taken: Rc<[[u64; 2]]>,
    since: u64,
    /// The bits their last meeting wrote.
    written: u64,
}

impl Default for Cases {
    fn default() -> Self {
        Self { count: 1, here: all(1), columns: OrdMap::new(), taken: [[0, 0]].into(), since: 0, written: 0 }
    }
}

impl Cases {
    /// The bits written where these cases met.
    pub(super) fn written(&self) -> u64 {
        self.written
    }

    /// Makes one case of all, which keeps what they agree on.
    pub(super) fn forget(&mut self) {
        let agreed =
            |(&key, column): (&Key, &Rc<Column>)| Some((key, Rc::new(Column::constant(self.agreed(column)?, 1))));
        let columns = self.columns.iter().filter_map(agreed).collect();
        *self = Self { columns, taken: [self.steps()].into(), ..Self::default() };
    }

    pub(super) fn nobody(&self) -> bool {
        self.here.iter().all(|&word| word == 0)
    }

    /// The cases after a step.
    pub(super) fn next(&self) -> Self {
        Self { since: self.since + 1, written: 0, ..self.clone() }
    }

    /// The least and the most steps an input here has taken.
    pub(super) fn steps(&self) -> [u64; 2] {
        let taken = members(&self.here).map(|case| self.taken[case]);
        let both = taken.reduce(|[least, most], [low, high]| [least.min(low), most.max(high)]);
        both.expect("some case").map(|steps| steps + self.since)
    }

    /// The bits that can have a column where the inputs of several routes meet, in the merges `merged`.
    pub(super) fn names(merges: &Merges, routes: &[Self], merged: std::ops::Range<usize>) -> HashSet<Name> {
        let mut names = HashSet::new();
        for (merge, index) in merged.flat_map(|merge| {
            let merge = merge as u32;
            (0..merges.width(&Value::Merged(merge)) as u32).map(move |index| (merge, index))
        }) {
            names.insert(Name(Key::Merged(merge, index)));
        }
        for key in routes.iter().flat_map(|route| route.columns.keys()) {
            names.extend(match *key {
                Key::Wire(_) => Some(Name(*key)),
                Key::Merged(merge, index) => Name::of(merges.bit(&Value::Merged(merge), index as usize)),
            });
        }
        names
    }

    /// The value of a bit that is known and the same in every case here.
    fn agreed(&self, column: &Column) -> Option<bool> {
        let all = |set: &Set| self.here.iter().zip(set).all(|(here, set)| here & !set == 0);
        if all(&column.one) { Some(true) } else { all(&column.zero).then_some(false) }
    }

    fn held(&self, merges: &Merges, held: Held) -> Column {
        match held {
            Held::Now(bit) => match (bit.literal(), bit.wire()) {
                (Some(value), _) => Column::constant(value, self.count),
                (None, Some((wire, inverted))) => self.wire(merges, wire).with_flip(inverted),
                (None, None) => unreachable!("a bit without a wire is a constant"),
            },
            Held::Later { merge, index, inverted } => self
                .columns
                .get(&Key::Merged(merge, index))
                .map_or_else(|| Column::unknown(self.count), |column| (**column).clone().with_flip(inverted)),
        }
    }

    /// The column of a wire that was there before the step. Its merge's column also holds.
    fn wire(&self, merges: &Merges, wire: Wire) -> Column {
        let own = self.columns.get(&Key::Wire(wire));
        let mut column = own.map_or_else(|| Column::unknown(self.count), |column| (**column).clone());
        for &(merge, index, inverted) in merges.names(wire) {
            if let Some(merged) = self.columns.get(&Key::Merged(merge, index)) {
                column.learn(&(**merged).clone().with_flip(inverted));
            }
        }
        column
    }

    /// The cases of the inputs that come by several routes. `merged` are the merges of the meeting, and `live` are
    /// the bits the state there holds.
    pub(super) fn meet(
        merges: &mut Merges,
        routes: &[Self],
        known: impl Fn(usize, Bit) -> Bit,
        merged: std::ops::Range<usize>,
        live: &BTreeSet<Name>,
    ) -> Self {
        let from: Vec<Vec<usize>> = routes.iter().map(|route| members(&route.here).collect()).collect();
        let count: usize = from.iter().map(Vec::len).sum();
        let mut columns = BTreeMap::new();
        for &Name(key) in live {
            let mut column = Column::unknown(count);
            let mut start = 0;
            for (index, (route, cases)) in routes.iter().zip(&from).enumerate() {
                let there = match key {
                    Key::Merged(merge, bit) if merged.contains(&(merge as usize)) => {
                        let held = merges.bit(&merges.values(merge)[index], bit as usize);
                        let held = match held {
                            Held::Now(bit) => Held::Now(known(index, bit)),
                            Held::Later { .. } => held,
                        };
                        let column = route.held(merges, held);
                        if let Some(value) = route.agreed(&column) {
                            merges.learn((merge, bit), index, value);
                        }
                        column
                    }
                    Key::Merged(..) => route
                        .columns
                        .get(&key)
                        .map_or_else(|| Column::unknown(route.count), |column| (**column).clone()),
                    Key::Wire(wire) => route.wire(merges, wire),
                };
                for (at, &case) in cases.iter().enumerate() {
                    if let Some(value) = there.at(case) {
                        column.set(start + at, value);
                    }
                }
                start += cases.len();
            }
            if !column.says_nothing() {
                columns.insert(key, column);
            }
        }
        // Cases that agree in every column are one.
        let mut class = vec![0u32; count];
        let mut classes = 1;
        for column in columns.values() {
            let mut split = HashMap::new();
            for (case, class) in class.iter_mut().enumerate() {
                let next = split.len() as u32;
                *class = *split.entry((*class, column.at(case))).or_insert(next);
            }
            classes = split.len();
        }
        let mut first = vec![usize::MAX; classes];
        for (case, &class) in class.iter().enumerate().rev() {
            first[class as usize] = case;
        }
        let mut taken = vec![[u64::MAX, 0]; classes];
        let routes = routes.iter().zip(&from);
        let steps = routes.flat_map(|(route, cases)| cases.iter().map(|&case| (route.taken[case], route.since)));
        for (&class, ([low, high], since)) in class.iter().zip(steps) {
            let [least, most] = &mut taken[class as usize];
            *least = low.saturating_add(since).min(*least);
            *most = high.saturating_add(since).max(*most);
        }
        let written = 2 * (count * live.len() + classes * columns.len()) as u64;
        let columns = columns
            .into_iter()
            .map(|(key, column)| {
                let mut kept = Column::unknown(classes);
                for (case, &from) in first.iter().enumerate() {
                    if let Some(value) = column.at(from) {
                        kept.set(case, value);
                    }
                }
                (key, Rc::new(kept))
            })
            .collect();
        Self { count: classes, here: all(classes), columns, taken: taken.into(), since: 0, written }
    }
}

/// A bit a state holds, as its column is named.
#[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Name(Key);

impl Name {
    pub(super) fn of(held: Held) -> Option<Self> {
        match held {
            Held::Now(bit) if bit.literal().is_some() => None,
            Held::Now(bit) => bit.wire().map(|(wire, _)| Self(Key::Wire(wire))),
            Held::Later { merge, index, .. } => Some(Self(Key::Merged(merge, index))),
        }
    }
}

/// The gates of one step, followed in each case.
#[derive(Clone, Default)]
pub(super) struct Step {
    /// The first wire the step can compute into. Those from here on held 0 before.
    start: Wire,
    read_gates: usize,
    wires: BTreeMap<Wire, Column>,
    /// Wires from `start` on that hold a bit of a merge. Like those before, they keep their value.
    merged: BTreeSet<Wire>,
    written: u64,
}

impl Step {
    /// Starts a step for the inputs with `enabled` set.
    pub(super) fn new(circuit: &Circuit, cases: &Cases, enabled: Bit) -> Self {
        let mut wires = BTreeMap::new();
        if let (None, Some((wire, inverted))) = (enabled.literal(), enabled.wire()) {
            wires.insert(wire, Column::constant(!inverted, cases.count));
        }
        Self {
            start: circuit.scratch_end().unwrap_or(Wire::MAX),
            read_gates: circuit.forward_len(),
            wires,
            ..Self::default()
        }
    }

    /// The bits written to follow its gates.
    pub(super) fn written(&self) -> u64 {
        self.written
    }

    fn follow(&mut self, circuit: &Circuit, merges: &Merges, cases: &Cases) {
        // A gate can change a value for a moment, and another one restores it: a difference is computed on one of its
        // terms (`Circuit::with_difference`). Following both would lose what is known of the value where their controls
        // are unknown.
        let mut kept = BTreeMap::new();
        for gate in &circuit.forward_gates()[self.read_gates..] {
            let keeps = gate.target < self.start || self.merged.contains(&gate.target);
            if keeps && !kept.contains_key(&gate.target) {
                kept.insert(gate.target, self.entry(merges, cases, gate.target).clone());
                self.written += 2 * cases.count as u64;
            }
            let mut toggles = Column::constant(true, cases.count);
            for &control in &gate.controls {
                toggles.and(self.entry(merges, cases, control));
            }
            self.entry(merges, cases, gate.target).xor(&toggles);
            self.written += 2 * cases.count as u64;
        }
        for (wire, column) in kept {
            self.wires.insert(wire, column);
        }
        self.read_gates = circuit.forward_len();
    }

    fn entry(&mut self, merges: &Merges, cases: &Cases, wire: Wire) -> &mut Column {
        match self.wires.entry(wire) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                self.written += 2 * cases.count as u64;
                entry.insert(if wire >= self.start {
                    Column::constant(false, cases.count)
                } else {
                    cases.wire(merges, wire)
                })
            }
        }
    }

    fn column(&mut self, circuit: &Circuit, merges: &Merges, cases: &Cases, held: Held) -> Column {
        self.follow(circuit, merges, cases);
        match held {
            Held::Now(bit) if bit.literal().is_none() => {
                let (wire, inverted) = bit.wire().expect("a bit that is no constant");
                self.entry(merges, cases, wire).clone().with_flip(inverted)
            }
            Held::Now(_) | Held::Later { .. } => cases.held(merges, held),
        }
    }

    /// Reads a held bit, and keeps what is known of it for its wire.
    pub(super) fn read(&mut self, circuit: &mut Circuit, merges: &mut Merges, cases: &Cases, held: Held) -> Bit {
        let before = matches!(held, Held::Later { .. }).then(|| cases.held(merges, held));
        // A merged bit that is known costs no choice.
        if let Some(value) = before.as_ref().and_then(|column| cases.agreed(column)) {
            return Bit::Constant(value);
        }
        let bit = merges.read(circuit, held);
        if let (Some(column), None, Some((wire, inverted))) = (before, bit.literal(), bit.wire()) {
            self.follow(circuit, merges, cases);
            self.entry(merges, cases, wire).learn(&column.with_flip(inverted));
            self.merged.insert(wire);
        }
        self.known(circuit, merges, cases, bit)
    }

    /// `bit`, or its value if it is the same in every case here.
    pub(super) fn known(&mut self, circuit: &Circuit, merges: &Merges, cases: &Cases, bit: Bit) -> Bit {
        if bit.literal().is_some() {
            return bit;
        }
        let column = self.column(circuit, merges, cases, Held::Now(bit));
        cases.agreed(&column).map_or(bit, Bit::Constant)
    }

    /// Keeps the columns of the bits of `value` that this step computed.
    pub(super) fn keep(&mut self, circuit: &Circuit, merges: &Merges, cases: &mut Cases, value: &Value) {
        for held in merges.bits(value) {
            if let Held::Now(bit) = held
                && bit.literal().is_none()
                && let Some((wire, _)) = bit.wire()
                && wire >= self.start
            {
                self.follow(circuit, merges, cases);
                let column = self.entry(merges, cases, wire);
                if !column.says_nothing() {
                    let column = Rc::new(column.clone());
                    cases.columns.insert(Key::Wire(wire), column);
                }
            }
        }
    }

    /// The word's value in each case, where it is known.
    fn word(&mut self, circuit: &Circuit, merges: &Merges, cases: &Cases, word: &[Bit]) -> Vec<Option<u128>> {
        if word.len() > 128 {
            return vec![None; cases.count];
        }
        let columns: Vec<_> = word.iter().map(|&bit| self.column(circuit, merges, cases, Held::Now(bit))).collect();
        (0..cases.count)
            .map(|case| {
                let bits = columns.iter().enumerate();
                bits.map(|(index, column)| Some(u128::from(column.at(case)?) << index))
                    .try_fold(0, |value, bit| Some(value | bit?))
            })
            .collect()
    }

    /// The values the word can have here, if they are known.
    pub(super) fn values(
        &mut self,
        circuit: &Circuit,
        merges: &Merges,
        cases: &Cases,
        word: &[Bit],
    ) -> Option<BTreeSet<u128>> {
        let values = self.word(circuit, merges, cases, word);
        members(&cases.here).map(|case| values[case]).collect()
    }

    /// Leaves the cases where the word can have a value that `keep` allows.
    pub(super) fn restrict(
        &mut self,
        circuit: &Circuit,
        merges: &Merges,
        cases: &mut Cases,
        word: &[Bit],
        keep: impl Fn(u128) -> bool,
    ) {
        for (case, value) in self.word(circuit, merges, cases, word).into_iter().enumerate() {
            if value.is_some_and(|value| !keep(value)) {
                cases.here[case / 64] &= !(1 << (case % 64));
            }
        }
    }

    /// Keeps the columns of a merge that chooses `routes[value]` among its values by the value of `selector`.
    pub(super) fn chosen(
        &mut self,
        circuit: &Circuit,
        merges: &Merges,
        cases: &mut Cases,
        selector: &[Bit],
        routes: &BTreeMap<u128, usize>,
        merged: &Value,
    ) {
        let &Value::Merged(merge) = merged else { return };
        let taken: Vec<_> = self
            .word(circuit, merges, cases, selector)
            .into_iter()
            .map(|value| value.and_then(|value| routes.get(&value).copied()))
            .collect();
        for index in 0..merges.width(merged) {
            let columns: Vec<_> = merges
                .values(merge)
                .iter()
                .map(|value| self.column(circuit, merges, cases, merges.bit(value, index)))
                .collect();
            let mut column = Column::unknown(cases.count);
            for (case, &route) in taken.iter().enumerate() {
                let value = match route {
                    Some(route) => columns[route].at(case),
                    None => {
                        let first = columns[0].at(case);
                        first.filter(|_| columns[1..].iter().all(|other| other.at(case) == first))
                    }
                };
                if let Some(value) = value {
                    column.set(case, value);
                }
            }
            if !column.says_nothing() {
                cases.columns.insert(Key::Merged(merge, index as u32), Rc::new(column));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cases where each entry gives the values of wires 0, 1 and so on, after the given numbers of steps.
    fn cases(values: &[(&[Option<bool>], [u64; 2])]) -> Cases {
        let mut cases = Cases { count: values.len(), here: all(values.len()), ..Cases::default() };
        cases.taken = values.iter().map(|&(_, taken)| taken).collect();
        for wire in 0..values[0].0.len() {
            let mut column = Column::unknown(values.len());
            for (case, (values, _)) in values.iter().enumerate() {
                if let Some(value) = values[wire] {
                    column.set(case, value);
                }
            }
            cases.columns.insert(Key::Wire(wire as Wire), Rc::new(column));
        }
        cases
    }

    fn at(cases: &Cases, wire: Wire) -> Vec<Option<bool>> {
        let column = cases.columns.get(&Key::Wire(wire));
        (0..cases.count).map(|case| column.and_then(|column| column.at(case))).collect()
    }

    const NO: Option<bool> = Some(false);
    const YES: Option<bool> = Some(true);

    #[test]
    fn cases_that_agree_in_what_is_live_are_one_where_routes_meet() {
        let mut left = cases(&[(&[NO, YES, NO], [3, 5]), (&[YES, NO, NO], [1, 1]), (&[YES, YES, NO], [0, 9])]);
        // No input is in the last case any more.
        left.here = vec![0b011];
        let right = cases(&[(&[YES, NO, YES], [7, 7]), (&[None, NO, YES], [2, 2])]).next();
        let live = [0, 1].map(|wire| Name(Key::Wire(wire))).into();
        let met = Cases::meet(&mut Merges::new(None), &[left, right], |_, bit| bit, 0..0, &live);
        assert_eq!((at(&met, 0), at(&met, 1)), (vec![NO, YES, None], vec![YES, NO, NO]));
        assert_eq!(at(&met, 2), [None; 3], "a wire that is not live");
        assert_eq!(*met.taken, [[3, 5], [1, 8], [3, 3]]);
        assert_eq!((met.steps(), met.next().steps()), ([1, 8], [2, 9]));
        // Two columns of the four cases that came, and of the three that are left.
        assert_eq!((met.written(), met.next().written()), (2 * 2 * (4 + 3), 0));
    }

    /// The difference of a known and an unknown bit is computed on the known one, and undone.
    #[test]
    fn a_value_is_still_known_after_a_difference_was_computed_on_it() {
        let cases = cases(&[(&[YES, None, None], [0, 0]), (&[YES, None, None], [1, 1])]);
        let (mut circuit, merges) = (Circuit::new(3), Merges::new(None));
        let mut step = Step::new(&circuit, &cases, Bit::Constant(true));
        circuit.with_difference(Bit::input(0), Bit::input(1), |circuit, differ| {
            circuit.and(differ, Bit::input(2));
        });
        assert_eq!(circuit.forward_gates().iter().filter(|gate| gate.target == 0).count(), 2);
        let mut known = |wire| step.known(&circuit, &merges, &cases, Bit::input(wire)).literal();
        assert_eq!([0, 1, 3].map(&mut known), [YES, None, None]);
    }

    #[test]
    fn one_case_keeps_what_all_that_are_here_agree_on() {
        let mut cases =
            cases(&[(&[NO, YES, None], [3, 5]), (&[YES, YES, YES], [1, 1]), (&[YES, NO, YES], [0, 9])]).next();
        cases.here = vec![0b011];
        cases.forget();
        assert_eq!((cases.count, cases.nobody(), cases.steps()), (1, false, [2, 6]));
        assert_eq!([0, 1, 2].map(|wire| at(&cases, wire)), [[None], [YES], [None]]);
        assert_eq!(cases.columns.len(), 1, "a column that says nothing");
    }
}
