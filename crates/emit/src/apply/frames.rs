//! The slots of the inputs at one program point: those of its frame and of the calls that led there.

use std::rc::Rc;

use bennett_ir::Slot;

use super::bits::Word;
use super::calls::Program;
use super::cases::Cases;
use super::memory::Bytes;
use super::merges::{Facts, Merges, RoutesId, Value};
use super::steps::Steps;

/// What a step can read. It has a meaning only for the inputs at its point, so a step changes it without a guard.
#[derive(Clone)]
pub(super) struct State {
    pub(super) frames: Frames,
    pub(super) bytes: Bytes,
    pub(super) facts: Facts,
    pub(super) steps: Steps,
    /// Without a replay: what the inputs that wait here can hold.
    pub(super) cases: Option<Cases>,
}

/// The innermost frame. States share the frames they have in common.
#[derive(Clone)]
pub(super) struct Frames(Rc<Frame>);

#[derive(Clone)]
struct Frame {
    slots: Vec<Value>,
    /// The stack pointer now and at entry, if the program tracks it.
    stack: Option<[Value; 2]>,
    caller: Option<Frames>,
}

impl Frames {
    /// The frame of `copy` and its callers' from the array of all `slots`.
    pub(super) fn placed(program: &Program<'_>, slots: &[Word], copy: usize) -> Self {
        let now = |word: &Word| Value::now(word.iter().copied());
        let (range, stack) = program.placement(copy);
        let caller = program.copy(copy).caller.map(|(resume, _)| Self::placed(program, slots, resume.copy));
        Self(Rc::new(Frame {
            slots: slots[range].iter().map(now).collect(),
            stack: stack.map(|stack| [stack.current, stack.top].map(|slot| now(&slots[slot.index()]))),
            caller,
        }))
    }

    /// Enters a frame, with its stack pointer if the program tracks it.
    pub(super) fn enter(self, slots: Vec<Value>, stack: Option<Value>) -> Self {
        Self(Rc::new(Frame { slots, stack: stack.map(|top| [top.clone(), top]), caller: Some(self) }))
    }

    /// The values of all slots, and the stack pointers.
    pub(super) fn visit(&self, visit: &mut impl FnMut(&Value)) {
        let mut frame = Some(self);
        while let Some(Self(current)) = frame {
            current.slots.iter().chain(current.stack.iter().flatten()).for_each(&mut *visit);
            frame = current.caller.as_ref();
        }
    }

    pub(super) fn caller(&self) -> Option<&Self> {
        self.0.caller.as_ref()
    }

    pub(super) fn slot(&self, slot: Slot) -> &Value {
        &self.0.slots[slot.index()]
    }

    pub(super) fn set(&mut self, slot: Slot, value: Value) {
        Rc::make_mut(&mut self.0).slots[slot.index()] = value;
    }

    /// The stack pointer now and at entry.
    pub(super) fn stack(&self) -> Option<&[Value; 2]> {
        self.0.stack.as_ref()
    }

    pub(super) fn set_stack(&mut self, pointer: Value) {
        Rc::make_mut(&mut self.0).stack.as_mut().expect("a tracked stack pointer")[0] = pointer;
    }

    /// The frames of the inputs that come by `routes`, from those of each route. All are at one point, and a copy
    /// has one caller, so the frames are of the same copies.
    pub(super) fn merge(merges: &mut Merges, routes: RoutesId, states: &[Self]) -> Self {
        let first = &states[0];
        if states[1..].iter().all(|other| Rc::ptr_eq(&first.0, &other.0)) {
            return first.clone();
        }
        let mut merged = |value: &dyn Fn(&Frame) -> Value| {
            merges.merge(routes, states.iter().map(|state| value(&state.0)).collect())
        };
        let slots = (0..first.0.slots.len()).map(|slot| merged(&|frame| frame.slots[slot].clone())).collect();
        let stack =
            first.0.stack.is_some().then(|| {
                [0, 1].map(|index| merged(&|frame| frame.stack.as_ref().expect("the same copy")[index].clone()))
            });
        let callers: Option<Vec<_>> = states.iter().map(|state| state.0.caller.clone()).collect();
        let caller = callers.map(|callers| Self::merge(merges, routes, &callers));
        Self(Rc::new(Frame { slots, stack, caller }))
    }
}
