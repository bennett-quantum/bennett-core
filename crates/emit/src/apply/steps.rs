//! How many steps the inputs at a point have taken, and which of them run out.
//!
//! The number is known where all inputs at the point took the same number. Where inputs with different numbers meet it
//! depends on the route, and only the question "have they taken as many as this?" is ever computed: a choice between
//! the answers of the routes, most of which are constants.

use std::collections::BTreeMap;

use super::bits::{Bit, Circuit, ONE, ZERO};
use super::merges::{Merges, RoutesId, Value};
use super::truth::{Table, assigned};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Steps {
    /// The meeting where the numbers last differed, by index.
    meeting: Option<usize>,
    /// The steps taken since then, by all inputs.
    since: u64,
    least: u64,
    most: u64,
}

impl Steps {
    pub(super) const NONE: Self = Self { meeting: None, since: 0, least: 0, most: 0 };

    pub(super) fn least(&self) -> u64 {
        self.least
    }

    /// Bounds the number by what is known otherwise.
    pub(super) fn bound(&mut self, [least, most]: [u64; 2]) {
        (self.least, self.most) = (self.least.max(least), self.most.min(most));
    }

    pub(super) fn next(&self) -> Self {
        Self { since: self.since + 1, least: self.least + 1, most: self.most + 1, ..self.clone() }
    }
}

struct Meeting {
    routes: RoutesId,
    steps: Vec<Steps>,
}

/// The number of steps of every input, as far as the gates are replayed.
pub(super) struct Taken(Vec<u64>);

#[derive(Default)]
pub(super) struct Meetings {
    meetings: Vec<Meeting>,
    /// Whether the inputs of a meeting had taken at least a number of steps when they met.
    answers: BTreeMap<(usize, u64), Bit>,
}

impl Meetings {
    /// The steps of the inputs that come by `routes`, from those of each route.
    pub(super) fn meet(&mut self, routes: RoutesId, steps: Vec<Steps>) -> Steps {
        let same = |other: &Steps| (other.meeting, other.since) == (steps[0].meeting, steps[0].since);
        let least = steps.iter().map(|steps| steps.least).min().expect("a route");
        let most = steps.iter().map(|steps| steps.most).max().expect("a route");
        if steps.iter().all(same) {
            return Steps { least, most, ..steps[0].clone() };
        }
        self.meetings.push(Meeting { routes, steps });
        Steps { meeting: Some(self.meetings.len() - 1), since: 0, least, most }
    }

    /// Whether an input with these `steps` has taken at least `limit`.
    pub(super) fn reached(&mut self, circuit: &mut Circuit, merges: &mut Merges, steps: &Steps, limit: u64) -> Bit {
        let Err(first) = self.known(steps, limit) else { return self.known(steps, limit).unwrap_or(ZERO) };
        // The routes of a meeting can come from earlier meetings, as deep as there are steps.
        let mut pending = vec![first];
        while let Some(&(index, limit)) = pending.last() {
            let waiting = pending.len();
            let Meeting { routes, steps } = &self.meetings[index];
            let mut answers = Vec::with_capacity(steps.len());
            for steps in steps {
                match self.known(steps, limit) {
                    Ok(answer) => answers.push(Value::now([answer])),
                    Err(question) => pending.push(question),
                }
            }
            if pending.len() == waiting {
                let answer = merges.merge(*routes, answers);
                let answer = merges.word(circuit, &answer)[0];
                self.answers.insert((index, limit), answer);
                pending.pop();
            }
        }
        self.answers[&first]
    }

    /// The answer, or the meeting and the limit there that decide it.
    fn known(&self, steps: &Steps, limit: u64) -> Result<Bit, (usize, u64)> {
        if steps.least >= limit {
            return Ok(ONE);
        }
        if steps.most < limit {
            return Ok(ZERO);
        }
        let meeting = steps.meeting.expect("a number of steps that differs between inputs");
        // Some input had fewer steps than the limit, so the limit is more than all have taken since.
        let question = (meeting, limit - steps.since);
        self.answers.get(&question).copied().ok_or(question)
    }
}

impl Taken {
    pub(super) fn new() -> Self {
        Self(Vec::new())
    }

    /// Bounds `steps` by what the inputs in `chosen` have taken, and counts their next step.
    pub(super) fn step(&mut self, steps: &mut Steps, chosen: &Table) {
        let (mut least, mut most) = (u64::MAX, 0);
        for assignment in assigned(chosen) {
            if self.0.len() <= assignment {
                self.0.resize(assignment + 1, 0);
            }
            least = least.min(self.0[assignment]);
            most = most.max(self.0[assignment]);
            self.0[assignment] += 1;
        }
        debug_assert!(steps.least <= least && most <= steps.most, "{steps:?} for {least} to {most}");
        (steps.least, steps.most) = (least, most);
    }
}
