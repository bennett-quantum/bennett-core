//! Values that differ between inputs which meet, chosen only once something reads them.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use bennett_exec::Wire;
use imbl::ordmap::{DiffItem, OrdMap};

use super::bits::{Bit, Circuit, ONE, Word, ZERO};
use super::identity::{Identity, Source};
use super::replay::Replay;

/// A bit of a program point's state. It has a meaning only for the inputs at that point.
#[derive(Clone, Copy, Debug)]
pub(super) enum Held {
    Now(Bit),
    /// Bit `index` of a merge that nothing has read yet.
    Later {
        merge: u32,
        index: u32,
        inverted: bool,
    },
}

impl Held {
    pub(super) fn with_flip(self, flip: bool) -> Self {
        match self {
            Self::Now(bit) => Self::Now(bit.with_flip(flip)),
            Self::Later { merge, index, inverted } => Self::Later { merge, index, inverted: inverted ^ flip },
        }
    }

    pub(super) fn same_value(self, other: Self) -> bool {
        match (self, other) {
            (Self::Now(left), Self::Now(right)) => left.same_value(right),
            (
                Self::Later { merge, index, inverted },
                Self::Later { merge: other, index: other_index, inverted: flipped },
            ) => (merge, index, inverted) == (other, other_index, flipped),
            (Self::Now(_), Self::Later { .. }) | (Self::Later { .. }, Self::Now(_)) => false,
        }
    }

    pub(super) fn literal(self) -> Option<bool> {
        match self {
            Self::Now(bit) => bit.literal(),
            Self::Later { .. } => None,
        }
    }
}

/// A slot's word or a byte of memory.
#[derive(Clone)]
pub(super) enum Value {
    Bits(Rc<[Held]>),
    /// All bits of a merge, in order.
    Merged(u32),
}

impl Value {
    pub(super) fn new(bits: impl IntoIterator<Item = Held>) -> Self {
        Self::Bits(bits.into_iter().collect())
    }

    pub(super) fn now(bits: impl IntoIterator<Item = Bit>) -> Self {
        Self::new(bits.into_iter().map(Held::Now))
    }
}

/// Whether two values are one object. Different objects can hold equal bits (`Merges::equal`).
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bits(left), Self::Bits(right)) => Rc::ptr_eq(left, right),
            (Self::Merged(left), Self::Merged(right)) => left == right,
            (Self::Bits(_), Self::Merged(_)) | (Self::Merged(_), Self::Bits(_)) => false,
        }
    }
}

/// Bits that are known where they are read, because the inputs there took a branch or passed a check.
#[derive(Clone, Default)]
pub(super) struct Facts(OrdMap<Source, Known>);

#[derive(Clone, Copy)]
struct Known {
    /// The source as a gate reads it.
    bit: Bit,
    value: bool,
}

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl Facts {
    pub(super) fn assume(&mut self, bit: Bit, value: bool) {
        if let Identity::Source(source, inverted) = bit.identity() {
            self.0.insert(source, Known { bit: bit.with_flip(inverted), value: value ^ inverted });
        }
    }

    pub(super) fn assume_word(&mut self, word: &[Bit], value: u128) {
        for (index, &bit) in word.iter().enumerate() {
            self.assume(bit, value >> index & 1 != 0);
        }
    }

    pub(super) fn apply(&self, bit: Bit) -> Bit {
        match bit.identity() {
            Identity::Source(source, inverted) => {
                self.0.get(&source).map_or(bit, |known| Bit::Constant(known.value ^ inverted))
            }
            Identity::Literal(_) => bit,
        }
    }

    /// The sources of which not the same is known on all `routes`.
    fn different(routes: &[Self]) -> BTreeSet<Source> {
        let changes = routes[1..].iter().flat_map(|other| routes[0].0.diff(&other.0));
        changes
            .map(|change| match change {
                DiffItem::Add(&source, _) | DiffItem::Remove(&source, _) => source,
                DiffItem::Update { old: (&source, _), .. } => source,
            })
            .collect()
    }

    /// What is known on every one of several routes.
    pub(super) fn common(routes: &[Self]) -> Self {
        let mut common = routes[0].clone();
        for source in Self::different(routes) {
            common.0.remove(&source);
        }
        common
    }

    /// The bits known on every one of `routes`, by the routes where they are 1: the earliest for each.
    fn telling(routes: &[Self]) -> BTreeMap<Vec<usize>, Bit> {
        let mut telling = BTreeMap::new();
        for source in Self::different(routes) {
            let known: Option<Vec<Known>> = routes.iter().map(|facts| facts.0.get(&source).copied()).collect();
            let Some(known) = known else { continue };
            for flip in [false, true] {
                let ones = (0..known.len()).filter(|&route| known[route].value != flip).collect();
                telling.entry(ones).or_insert(known[0].bit.with_flip(flip));
            }
        }
        telling
    }
}

/// The routes by which inputs reach one place: each input that is there took exactly one of them.
#[derive(Clone)]
struct Routes {
    /// The bit that is set for the inputs of a route. The first can be absent: it is then the route of
    /// every input that takes none of the others.
    guards: Vec<Option<Bit>>,
    /// What is known on each route, if anything was collected.
    facts: Vec<Facts>,
    /// Bits that tell routes apart (`Facts::telling`), once they are needed.
    telling: Option<BTreeMap<Vec<usize>, Bit>>,
    /// The parities of guards computed so far.
    parities: BTreeMap<Vec<usize>, Bit>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct RoutesId(u32);

#[derive(Clone)]
struct Merge {
    routes: RoutesId,
    /// The value on each route.
    values: Box<[Value]>,
    width: usize,
    /// Bits, by index and route, that have the same value for every input of the route.
    known: BTreeMap<(u32, usize), bool>,
    /// The bits read so far.
    chosen: BTreeMap<u32, Bit>,
}

#[derive(Clone, Default)]
pub(super) struct Merges {
    pub(super) replay: Option<Replay>,
    routes: Vec<Routes>,
    merges: Vec<Merge>,
    /// The merged bits that a wire holds, and whether complemented.
    names: BTreeMap<Wire, Vec<(u32, u32, bool)>>,
}

impl Merges {
    pub(super) fn new(replay: Option<Replay>) -> Self {
        Self { replay, ..Self::default() }
    }

    pub(super) fn routes(&mut self, guards: Vec<Option<Bit>>) -> RoutesId {
        self.routes_with(guards, Vec::new())
    }

    pub(super) fn routes_with(&mut self, guards: Vec<Option<Bit>>, facts: Vec<Facts>) -> RoutesId {
        debug_assert!(guards.iter().skip(1).all(Option::is_some));
        let id = RoutesId(u32::try_from(self.routes.len()).expect("fewer than 2^32 meetings"));
        self.routes.push(Routes { guards, facts, telling: None, parities: BTreeMap::new() });
        id
    }

    /// The value of the inputs that come by `routes`, with `values` in the order of the routes.
    pub(super) fn merge(&mut self, routes: RoutesId, values: Vec<Value>) -> Value {
        debug_assert_eq!(values.len(), self.routes[routes.0 as usize].guards.len());
        let first = &values[0];
        if values[1..].iter().all(|value| self.equal(first, value)) {
            return first.clone();
        }
        let id = u32::try_from(self.merges.len()).expect("fewer than 2^32 merges");
        let width = self.width(first);
        debug_assert!(values.iter().all(|value| self.width(value) == width));
        self.merges.push(Merge {
            routes,
            values: values.into(),
            width,
            known: BTreeMap::new(),
            chosen: BTreeMap::new(),
        });
        Value::Merged(id)
    }

    pub(super) fn len(&self) -> usize {
        self.merges.len()
    }

    /// The value on each route of a merge.
    pub(super) fn values(&self, merge: u32) -> &[Value] {
        &self.merges[merge as usize].values
    }

    /// Notes that a bit of a merge has the same `value` for every input that comes by `route`.
    pub(super) fn learn(&mut self, (merge, index): (u32, u32), route: usize, value: bool) {
        self.merges[merge as usize].known.insert((index, route), value);
    }

    pub(super) fn names(&self, wire: Wire) -> &[(u32, u32, bool)] {
        self.names.get(&wire).map_or(&[], Vec::as_slice)
    }

    pub(super) fn width(&self, value: &Value) -> usize {
        match value {
            Value::Bits(bits) => bits.len(),
            &Value::Merged(merge) => self.merges[merge as usize].width,
        }
    }

    pub(super) fn bit(&self, value: &Value, index: usize) -> Held {
        match value {
            Value::Bits(bits) => self.resolve(bits[index]),
            &Value::Merged(merge) => self.resolve(Held::Later { merge, index: index as u32, inverted: false }),
        }
    }

    pub(super) fn bits(&self, value: &Value) -> impl Iterator<Item = Held> {
        (0..self.width(value)).map(|index| self.bit(value, index))
    }

    /// The value of a word whose bits are all known constants.
    pub(super) fn constant(&self, value: &Value) -> Option<u128> {
        self.bits(value).enumerate().try_fold(0, |word, (index, bit)| Some(word | u128::from(bit.literal()?) << index))
    }

    fn resolve(&self, held: Held) -> Held {
        match held {
            Held::Now(_) => held,
            Held::Later { merge, index, inverted } => {
                self.merges[merge as usize].chosen.get(&index).map_or(held, |bit| Held::Now(bit.with_flip(inverted)))
            }
        }
    }

    fn equal(&self, left: &Value, right: &Value) -> bool {
        left == right || self.bits(left).zip(self.bits(right)).all(|(left, right)| left.same_value(right))
    }

    pub(super) fn word(&mut self, circuit: &mut Circuit, value: &Value) -> Word {
        (0..self.width(value)).map(|index| self.read(circuit, self.bit(value, index))).collect()
    }

    /// The bit itself. The first read of a merged bit emits its choice.
    pub(super) fn read(&mut self, circuit: &mut Circuit, held: Held) -> Bit {
        let (merge, index, inverted) = match self.resolve(held) {
            Held::Now(bit) => return bit,
            Held::Later { merge, index, inverted } => (merge, index, inverted),
        };
        // A merge can hold bits of earlier merges, as deep as there are ticks.
        let mut pending = vec![(merge, index)];
        while let Some(&(merge, index)) = pending.last() {
            let waiting = pending.len();
            let Merge { routes, values, known, chosen, .. } = &self.merges[merge as usize];
            if chosen.contains_key(&index) {
                pending.pop();
                continue;
            }
            let mut bits = Vec::with_capacity(values.len());
            let known: Vec<_> = (0..values.len()).map(|route| known.get(&(index, route)).copied()).collect();
            for (value, known) in values.iter().zip(&known) {
                match (self.bit(value, index as usize), known) {
                    (Held::Now(bit), _) => bits.push(bit),
                    (Held::Later { .. }, &Some(value)) => bits.push(Bit::Constant(value)),
                    (Held::Later { merge, index, .. }, None) => pending.push((merge, index)),
                }
            }
            if pending.len() == waiting {
                let bit = self.routes[routes.0 as usize].choose(circuit, &bits, &known, self.replay.as_mut());
                self.merges[merge as usize].chosen.insert(index, bit);
                if let (None, Some((wire, inverted))) = (bit.literal(), bit.wire()) {
                    self.names.entry(wire).or_default().push((merge, index, inverted));
                }
                pending.pop();
            }
        }
        self.merges[merge as usize].chosen[&index].with_flip(inverted)
    }
}

/// A choice as a sum: the parity of the guards of the routes in `odd` and, for each source, its product with the
/// parity of the guards of its routes. A complement is the source and one more guard.
struct Terms {
    odd: Vec<usize>,
    sources: BTreeMap<Source, (Bit, Vec<usize>)>,
    literals: bool,
}

impl Terms {
    fn new(bits: &[Bit]) -> Self {
        let mut terms = Self { odd: Vec::new(), sources: BTreeMap::new(), literals: false };
        for (route, &bit) in bits.iter().enumerate() {
            let odd = match bit.identity() {
                Identity::Literal(value) => {
                    terms.literals = true;
                    value
                }
                Identity::Source(source, inverted) => {
                    let entry = terms.sources.entry(source);
                    entry.or_insert_with(|| (bit.with_flip(inverted), Vec::new())).1.push(route);
                    inverted
                }
            };
            if odd {
                terms.odd.push(route);
            }
        }
        terms
    }

    fn products(&self) -> usize {
        self.sources.len() - usize::from(!self.literals)
    }
}

impl Routes {
    /// `bits[route]` for the inputs of each route, and anything for an input that takes none of them. It takes
    /// one Toffoli for each different qubit value after the first, or for each one if some route has a literal.
    fn choose(
        &mut self,
        circuit: &mut Circuit,
        bits: &[Bit],
        constants: &[Option<bool>],
        mut replay: Option<&mut Replay>,
    ) -> Bit {
        if bits[1..].iter().all(|bit| bit.same_value(bits[0])) {
            return bits[0];
        }
        // Where a route knows a bit, a constant or a source known there can stand for it. The cheapest of these
        // choices counts, and the first of them, so that a value keeps its source where it can.
        let known: Vec<_> = bits
            .iter()
            .enumerate()
            .map(|(route, &bit)| {
                let bit = constants[route].map_or_else(|| self.known(route, bit), Bit::Constant);
                match (&mut replay, self.guards[route]) {
                    (Some(replay), Some(guard)) => replay.known(circuit, bit, guard),
                    (_, _) => bit,
                }
            })
            .collect();
        let plain = Terms::new(bits);
        let through: Vec<_> = plain.sources.values().map(|&(source, _)| self.through(source, bits, &known)).collect();
        let choices = [plain].into_iter().chain(through.iter().chain([&known]).map(|bits| Terms::new(bits)));
        let Terms { odd, sources, literals } = choices.min_by_key(Terms::products).expect("several choices");
        if sources.is_empty() {
            if self.telling.is_none() {
                self.telling = Some(if self.facts.is_empty() { BTreeMap::new() } else { Facts::telling(&self.facts) });
            }
            if let Some(&bit) = self.telling.as_ref().and_then(|telling| telling.get(&odd)) {
                return bit;
            }
        }
        let mut sources: Vec<(Bit, Vec<usize>)> = sources.into_values().collect();
        // Without a literal, one source needs no product: it is there unless another route changes it. The one
        // with the most routes leaves the smallest parities to compute.
        let base = if literals {
            None
        } else {
            let most = (0..sources.len()).max_by_key(|&index| sources[index].1.len());
            most.map(|index| sources.swap_remove(index).0)
        };
        if sources.is_empty() {
            let odd = self.parity(circuit, odd);
            return base.map_or(odd, |base| circuit.xor(base, odd));
        }
        if let ([(source, routes)], [], None) = (sources.as_slice(), odd.as_slice(), base) {
            let guard = self.parity(circuit, routes.clone());
            return circuit.and(guard, *source);
        }
        let target = circuit.fresh();
        if let Some(base) = base {
            circuit.xor_into(target, base, ONE);
        }
        for (source, routes) in sources {
            let guard = self.parity(circuit, routes);
            change(circuit, target, guard, source, base.unwrap_or(ZERO));
        }
        let (terms, complement) = self.smaller(odd);
        for term in terms {
            circuit.xor_into(target, self.guards[term].expect("only the first guard is absent"), ONE);
        }
        circuit.value(target).with_flip(complement)
    }

    /// The bits, with `source` or its complement for each known one on a route that also knows `source`.
    fn through(&self, source: Bit, bits: &[Bit], known: &[Bit]) -> Vec<Bit> {
        let routes = bits.iter().zip(known).enumerate();
        routes
            .map(|(route, (&bit, known))| match (known.literal(), self.known(route, source).literal()) {
                (Some(value), Some(there)) => source.with_flip(value != there),
                _ => bit,
            })
            .collect()
    }

    /// `bit`, or its value on the inputs of `route` if a guard or a fact gives it: exactly one guard is set there.
    fn known(&self, route: usize, bit: Bit) -> Bit {
        let bit = self.facts.get(route).map_or(bit, |facts| facts.apply(bit));
        for (other, guard) in self.guards.iter().enumerate() {
            let Some(guard) = *guard else { continue };
            if bit.same_value(guard) {
                return Bit::Constant(other == route);
            }
            if bit.same_value(guard.not()) {
                return Bit::Constant(other != route);
            }
        }
        bit
    }

    /// Guards with the same parity as those of `routes`, up to a complement: their own or all the others.
    fn smaller(&self, routes: Vec<usize>) -> (Vec<usize>, bool) {
        let complement = match self.guards[0] {
            Some(_) => 2 * routes.len() > self.guards.len(),
            None => routes.first() == Some(&0),
        };
        if complement {
            ((0..self.guards.len()).filter(|route| !routes.contains(route)).collect(), true)
        } else {
            (routes, false)
        }
    }

    /// Whether an input takes one of `routes` (in increasing order).
    fn parity(&mut self, circuit: &mut Circuit, routes: Vec<usize>) -> Bit {
        let (routes, complement) = self.smaller(routes);
        let guard = |route: usize| self.guards[route].expect("only the first guard is absent");
        let bit = match routes.as_slice() {
            [] => ZERO,
            &[route] => guard(route),
            routes => match self.parities.get(routes) {
                Some(&bit) => bit,
                None => {
                    let target = circuit.fresh();
                    for &route in routes {
                        circuit.xor_into(target, guard(route), ONE);
                    }
                    let bit = circuit.value(target);
                    self.parities.insert(routes.to_vec(), bit);
                    bit
                }
            },
        };
        bit.with_flip(complement)
    }
}

/// Changes `target` from `old` to `new` where `guard` is set, for one Toffoli.
fn change(circuit: &mut Circuit, target: Wire, guard: Bit, new: Bit, old: Bit) {
    let new = if new.same_value(guard) {
        ONE
    } else if new.same_value(guard.not()) {
        ZERO
    } else {
        new
    };
    if new.literal().is_none() && old.literal().is_none() {
        circuit.with_difference(new, old, |circuit, different| circuit.xor_into(target, different, guard));
    } else if old.literal().is_none() {
        circuit.xor_into(target, old.with_flip(new.is_one()), guard);
    } else {
        circuit.xor_into(target, new.with_flip(old.is_one()), guard);
    }
}
