//! Every choice over a few routes and values, on every input that takes a route.

use bennett_exec::Wire;

use super::bits::{Bit, Circuit, ONE, ZERO};
use super::merges::{Facts, Held, Merges, Value};
use super::replay::Replay;
use super::truth::{Table, Tables};

/// The guards of three routes and two other bits.
const GUARDS: [Wire; 3] = [0, 1, 2];
const A: Wire = 3;
const B: Wire = 4;
const INPUTS: Wire = 5;

fn bit(wire: Wire) -> Bit {
    Bit::input(wire)
}

fn one(value: Bit) -> Value {
    Value::now([value])
}

/// The tables after the circuit's gates. The inputs must have their first values again.
fn replay(circuit: &Circuit) -> Tables {
    let start = Tables::new(0..INPUTS).expect("few inputs");
    let mut tables = start.clone();
    for gate in circuit.forward_gates() {
        tables.flip(gate.target, &gate.controls);
    }
    for wire in 0..INPUTS {
        assert_eq!(tables.bit(bit(wire)), start.bit(bit(wire)), "input wire {wire}");
    }
    tables
}

fn toffolis(circuit: &Circuit) -> usize {
    circuit.forward_gates().iter().filter(|gate| gate.controls.len() == 2).count()
}

fn only(tables: &Tables, chosen: Table, condition: Bit) -> Table {
    let holds = tables.bit(condition);
    std::array::from_fn(|word| chosen[word] & holds[word])
}

/// The assignments that take each route: its guard is 1 and the others are 0. With no first guard, no guard is 1 there.
fn takers(tables: &Tables, absent: bool) -> [Table; 3] {
    std::array::from_fn(|route| {
        (0..3).fold(tables.assignments(), |chosen, other| {
            let guard = bit(GUARDS[other]);
            only(tables, chosen, if other == route && !(absent && route == 0) { guard } else { guard.not() })
        })
    })
}

fn all<const N: usize, T: Copy>(choices: &[T]) -> impl Iterator<Item = [T; N]> {
    (0..choices.len().pow(N as u32))
        .map(|index| std::array::from_fn(|place| choices[index / choices.len().pow(place as u32) % choices.len()]))
}

#[test]
fn a_choice_gives_each_route_its_value_for_one_toffoli_per_further_source() {
    let pool = [ZERO, ONE, bit(A), bit(A).not(), bit(B), bit(B).not(), bit(GUARDS[1]), bit(GUARDS[2]).not()];
    for absent in [false, true] {
        for values in all::<3, _>(&pool) {
            let context = format!("{values:?}, absent {absent}");
            let mut circuit = Circuit::new(INPUTS);
            let mut merges = Merges::default();
            let guards = GUARDS.iter().enumerate().map(|(route, &guard)| (route > 0 || !absent).then(|| bit(guard)));
            let routes = merges.routes(guards.collect());
            let merged = merges.merge(routes, values.map(one).into());
            assert_eq!(circuit.forward_len(), 0, "{context}: nothing has read it");
            let held = merges.bit(&merged, 0);
            let chosen = merges.read(&mut circuit, held);
            let gates = circuit.forward_len();
            assert!(merges.read(&mut circuit, held.with_flip(true)).same_value(chosen.not()), "{context}");
            assert_eq!(circuit.forward_len(), gates, "{context}: chosen once");

            let tables = replay(&circuit);
            for (value, takers) in values.into_iter().zip(takers(&tables, absent)) {
                let (found, expected) = (tables.bit(chosen), tables.bit(value));
                assert!((0..takers.len()).all(|word| (found[word] ^ expected[word]) & takers[word] == 0), "{context}");
            }
            // A guard is a literal on every route.
            let has = |wire| values.iter().any(|value| value.wire().is_some_and(|(held, _)| held == wire));
            let sources = usize::from(has(A)) + usize::from(has(B));
            let literals = values.iter().any(|value| value.wire().is_none_or(|(held, _)| held < A));
            assert!(toffolis(&circuit) <= sources - usize::from(!literals), "{context}: {}", toffolis(&circuit));
        }
    }
}

#[test]
fn a_choice_with_facts_is_right_where_they_hold_and_never_dearer() {
    let pool = [ZERO, ONE, bit(A), bit(A).not(), bit(B)];
    let mut cheaper = 0;
    for values in all::<3, _>(&pool) {
        let choose = |known: [Option<bool>; 3]| {
            let mut circuit = Circuit::new(INPUTS);
            let mut merges = Merges::default();
            let facts = known.map(|value| {
                let mut facts = Facts::default();
                if let Some(value) = value {
                    facts.assume(bit(A), value);
                }
                facts
            });
            let routes = merges.routes_with(GUARDS.map(|guard| Some(bit(guard))).into(), facts.into());
            let merged = merges.merge(routes, values.map(one).into());
            let held = merges.bit(&merged, 0);
            let chosen = merges.read(&mut circuit, held);
            (circuit, chosen)
        };
        let plain = toffolis(&choose([None; 3]).0);
        for known in all::<3, _>(&[None, Some(false), Some(true)]) {
            let context = format!("{values:?}, A known as {known:?}");
            let (circuit, chosen) = choose(known);
            let tables = replay(&circuit);
            for ((value, known), takers) in values.into_iter().zip(known).zip(takers(&tables, false)) {
                let takers = known.map_or(takers, |known| only(&tables, takers, bit(A).with_flip(!known)));
                let (found, expected) = (tables.bit(chosen), tables.bit(value));
                assert!((0..takers.len()).all(|word| (found[word] ^ expected[word]) & takers[word] == 0), "{context}");
            }
            assert!(toffolis(&circuit) <= plain, "{context}: {} against {plain}", toffolis(&circuit));
            cheaper += usize::from(toffolis(&circuit) < plain);
        }
    }
    assert!(cheaper > 0);
}

#[test]
fn a_known_bit_that_tells_the_routes_apart_needs_no_gate() {
    let facts = [false, true, true].map(|value| {
        let mut facts = Facts::default();
        facts.assume(bit(A).not(), value);
        facts
    });
    let mut circuit = Circuit::new(INPUTS);
    let mut merges = Merges::default();
    let routes = merges.routes_with(GUARDS.map(|guard| Some(bit(guard))).into(), facts.into());
    for (values, expected) in [([ONE, ZERO, ZERO], bit(A)), ([ZERO, ONE, ONE], bit(A).not())] {
        let merged = merges.merge(routes, values.map(one).into());
        let held = merges.bit(&merged, 0);
        assert!(merges.read(&mut circuit, held).same_value(expected));
    }
    assert_eq!(circuit.forward_len(), 0);
}

#[test]
fn only_facts_of_all_routes_survive_a_meeting() {
    let facts = [(true, true), (true, false)].map(|(a, b)| {
        let mut facts = Facts::default();
        facts.assume(bit(A), a);
        facts.assume(bit(B), b);
        facts
    });
    let mut more = facts[0].clone();
    more.assume_word(&[bit(GUARDS[0]), bit(GUARDS[1]).not()], 0b01);
    for routes in
        [[facts[0].clone(), facts[1].clone(), more.clone()], [more.clone(), facts[1].clone(), facts[0].clone()]]
    {
        let common = Facts::common(&routes);
        assert!(common.apply(bit(A)).is_one());
        assert!(common.apply(bit(A).not()).is_zero());
        for wire in [B, GUARDS[0], GUARDS[1]] {
            assert!(common.apply(bit(wire)).same_value(bit(wire)), "wire {wire}");
        }
    }
    assert!(more.apply(bit(GUARDS[0])).is_one());
    assert!(more.apply(bit(GUARDS[1])).is_one());
}

/// Whichever of two nested merges is read first, and whatever gates come between.
#[test]
fn a_late_choice_gives_the_same_value() {
    for inner_first in [false, true] {
        let mut circuit = Circuit::new(INPUTS);
        let mut merges = Merges::default();
        let inner_routes = merges.routes(vec![None, Some(bit(GUARDS[1]))]);
        let inner = merges.merge(inner_routes, vec![one(bit(A)), one(bit(B).not())]);
        let flipped = Value::new([merges.bit(&inner, 0).with_flip(true)]);
        let outer_routes = merges.routes(vec![None, Some(bit(GUARDS[2]))]);
        let outer = merges.merge(outer_routes, vec![flipped, one(ONE)]);
        assert!(merges.merge(outer_routes, vec![outer.clone(), outer.clone()]) == outer);
        assert!(merges.constant(&outer).is_none());
        if inner_first {
            merges.word(&mut circuit, &inner);
        }
        circuit.and(bit(A), bit(B));
        let found = merges.word(&mut circuit, &outer)[0];
        assert!(matches!(merges.bit(&outer, 0), Held::Now(_)));
        let tables = replay(&circuit);
        let [found, one, two, a, b] =
            [found, bit(GUARDS[1]), bit(GUARDS[2]), bit(A), bit(B)].map(|bit| tables.bit(bit)[0]);
        let expected = two | !(one & !b | !one & a);
        assert_eq!((found ^ expected) & tables.assignments()[0], 0, "inner first: {inner_first}");
    }
}

/// `B` is 0 on the second route, where its guard makes it so. The replay sees it, and nothing is left to choose.
#[test]
fn a_replay_gives_the_constants_of_a_route() {
    for (inputs, expected) in [(None, 1), (Replay::new(0..INPUTS), 0)] {
        let mut circuit = Circuit::new(INPUTS);
        let zero_there = circuit.and(bit(B), bit(GUARDS[1]).not());
        let before = toffolis(&circuit);
        let mut merges = Merges::new(inputs);
        let routes = merges.routes(vec![Some(bit(GUARDS[0])), Some(bit(GUARDS[1]))]);
        let merged = merges.merge(routes, vec![one(ZERO), one(zero_there)]);
        let read = merges.word(&mut circuit, &merged)[0];
        assert_eq!(toffolis(&circuit) - before, expected);
        assert_eq!(read.is_zero(), expected == 0);
    }
}
