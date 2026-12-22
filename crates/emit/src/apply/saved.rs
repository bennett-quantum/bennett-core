//! Prove a single fixed-charge loop, possibly preceded by an early exit.

use std::collections::BTreeSet;

use bennett_ir::{BinOp, Fault, Inst, Operand, Target, Terminator};

use super::bits::{Bit, Circuit, ONE, Word, ZERO};
use super::calls::Program;
use super::memory::Memory;
use super::symbolic::{Point, Step};
use super::{ApplyError, Copies};

struct Path<'a> {
    start: &'a Target,
    charge: u64,
    // The next conditional jump, or None for an applied return.
    next_test: Option<Point>,
}

struct Test<'a> {
    point: Point,
    cond: &'a Operand,
    exit_when_true: bool,
    continuing: Path<'a>,
    exiting: Path<'a>,
}

pub(super) struct Loop<'a> {
    entry: Option<Test<'a>>,
    body: Test<'a>,
}

impl<'a> Loop<'a> {
    /// The loop whose test is the choice at `start`. It may load and store: [`Self::run`] refuses an access
    /// that is not at a constant address.
    pub(super) fn prove(program: &Program<'a>, start: Point) -> Option<Self> {
        let entry = Test::prove(program, start)?;
        let next = entry.continuing.next_test?;
        if next == start {
            return Some(Self { entry: None, body: entry });
        }
        // Both exits go straight to the applied return. The entry test
        // cannot be revisited by this loop or by a caller continuation.
        let body = Test::prove(program, next)?;
        (body.continuing.next_test == Some(next)).then_some(Self { entry: Some(entry), body })
    }

    /// Emits the loop. Each pass runs once for every input, so its loads and stores need no guard: an input
    /// that has returned gave its result from the memory of its own pass and never reads this one again.
    pub(super) fn run(
        &self,
        circuit: &mut Circuit,
        program: &Program<'a>,
        memory: &mut Memory<'_>,
        slots: &mut [Word],
        mut remaining: u64,
    ) -> Result<(Copies, u64), ApplyError> {
        let mut active = ONE;
        let mut copies = Copies::default();
        let mut decisions = 0;

        if let Some(entry) = &self.entry {
            let exit = circuit.known(entry.exit(program, slots), ONE);
            active = exit.not();
            let after_entry =
                remaining.checked_sub(entry.continuing.charge).filter(|&left| left >= self.body.exiting.charge);
            let stuck = match after_entry {
                _ if remaining < entry.exiting.charge => ONE,
                None => active,
                Some(_) => ZERO,
            };
            self.exhausts(entry, circuit, (program, memory), slots, stuck, remaining)?;
            if remaining >= entry.exiting.charge {
                entry.record(circuit, (program, memory), slots, exit, &mut copies)?;
            } else {
                copies.faulted.push((exit, Fault::Budget));
            }
            let Some(after_entry) = after_entry.filter(|_| !active.is_zero()) else {
                copies.faulted.push((active, Fault::Budget));
                return Ok((copies, decisions));
            };
            entry.continuing.follow(circuit, (program, memory), slots, entry.point, active, u64::MAX)?;
            remaining = after_entry;
        }

        while remaining >= self.body.exiting.charge && !active.is_zero() {
            let exit = circuit.known(self.body.exit(program, slots), active);
            let returning = circuit.and(active, exit);
            self.body.record(circuit, (program, memory), slots, returning, &mut copies)?;
            active = circuit.and(active, exit.not());
            decisions += 1;
            let Some(after_continue) = remaining.checked_sub(self.body.continuing.charge) else {
                break;
            };
            if after_continue < self.body.exiting.charge || active.is_zero() {
                break;
            }
            // Unselected inputs can run this total computation speculatively.
            // Only enabled inputs can contribute to a return or fault.
            self.body.continuing.follow(circuit, (program, memory), slots, self.body.point, active, u64::MAX)?;
            remaining = after_continue;
        }
        // No more returns fit, so active inputs can only exhaust the budget.
        self.exhausts(&self.body, circuit, (program, memory), slots, active, remaining)?;
        copies.faulted.push((active, Fault::Budget));
        Ok((copies, decisions))
    }

    /// Proves that the inputs with `stuck` set, which are at `test` and cannot return within `remaining` steps,
    /// stop at the budget and not at an access: every access within those steps, whichever way each test goes,
    /// is at a constant address that cannot fault. The gates of the trace are dropped.
    fn exhausts<'t>(
        &'t self,
        mut test: &'t Test<'a>,
        circuit: &mut Circuit,
        (program, memory): (&Program<'a>, &Memory<'_>),
        slots: &[Word],
        stuck: Bit,
        mut remaining: u64,
    ) -> Result<(), ApplyError> {
        if stuck.is_zero() || !program.has_memory() {
            return Ok(());
        }
        let checkpoint = circuit.checkpoint();
        let (mut slots, mut memory) = (slots.to_vec(), memory.fork_for_exit());
        while remaining > 0 {
            let mut exit = (slots.clone(), memory.fork_for_exit());
            test.exiting.follow(circuit, (program, &mut exit.1), &mut exit.0, test.point, stuck, remaining)?;
            test.continuing.follow(circuit, (program, &mut memory), &mut slots, test.point, stuck, remaining)?;
            remaining = remaining.saturating_sub(test.continuing.charge);
            test = &self.body;
        }
        circuit.rewind(checkpoint);
        Ok(())
    }
}

impl<'a> Test<'a> {
    fn prove(program: &Program<'a>, point: Point) -> Option<Self> {
        let block = program.block(point);
        let Terminator::Branch { cond, if_true, if_false } = &block.term else {
            return None;
        };
        if point.index != block.insts.len() {
            return None;
        }
        let yes = Path::prove(program, point, if_true)?;
        let no = Path::prove(program, point, if_false)?;
        let (exit_when_true, continuing, exiting) = match (yes.next_test, no.next_test) {
            (None, Some(_)) => (true, no, yes),
            (Some(_), None) => (false, yes, no),
            (Some(_), Some(_)) | (None, None) => return None,
        };
        Some(Self { point, cond, exit_when_true, continuing, exiting })
    }

    fn exit(&self, program: &Program<'a>, slots: &[Word]) -> Bit {
        let condition = program.read(slots, self.point, self.cond)[0];
        if self.exit_when_true { condition } else { condition.not() }
    }

    // The exit works on its own copies of the slots and of the memory: other inputs continue from these.
    fn record(
        &self,
        circuit: &mut Circuit,
        (program, memory): (&Program<'a>, &mut Memory<'_>),
        slots: &[Word],
        returning: Bit,
        copies: &mut Copies,
    ) -> Result<(), ApplyError> {
        if !returning.is_zero() {
            let mut exit = memory.fork_for_exit();
            let word = self
                .exiting
                .follow(circuit, (program, &mut exit), &mut slots.to_vec(), self.point, returning, u64::MAX)?
                .expect("proved an exit to the applied return");
            copies.returned.push((returning, program.returned(word, &exit)));
            memory.count_exit(&exit);
        }
        Ok(())
    }
}

impl<'a> Path<'a> {
    fn prove(program: &Program<'a>, test: Point, start: &'a Target) -> Option<Self> {
        let mut charge = 1; // the conditional jump
        let mut seen = BTreeSet::new();
        let mut point = Point { block: start.block, index: 0, ..test };
        let next_test = loop {
            if !seen.insert(point) {
                return None;
            }
            let block = program.block(point);
            if let Some(inst) = block.insts.get(point.index) {
                if !total(inst) {
                    return None;
                }
                charge += 1;
                point = point.next();
                continue;
            }
            match &block.term {
                Terminator::Branch { .. } => break Some(point),
                Terminator::Jump(target) => point = Point { block: target.block, index: 0, ..point },
                Terminator::Return(_) => {
                    let Some(resume) = program.resume(point) else {
                        charge += 1;
                        break None;
                    };
                    point = resume;
                }
                Terminator::Switch { .. } | Terminator::Exit(_) | Terminator::Longjmp { .. } | Terminator::Fault(_) => {
                    return None;
                }
            }
            charge += 1;
        };
        Some(Self { start, charge, next_test })
    }

    // Takes at most `steps` steps of the path, the conditional jump included. A result is as wide as the inputs
    // with `running` set need: the others have returned and never use it.
    fn follow(
        &self,
        circuit: &mut Circuit,
        (program, memory): (&Program<'a>, &mut Memory<'_>),
        slots: &mut [Word],
        test: Point,
        running: Bit,
        steps: u64,
    ) -> Result<Option<Word>, ApplyError> {
        let mut point = program.jump(slots, test, self.start);
        for _ in 1..steps.min(self.charge) {
            let mut width = None;
            if let Some(Inst::Binary { .. } | Inst::Select { .. }) = program.block(point).insts.get(point.index) {
                width = circuit.width(running, |circuit| match program.step_narrow(circuit, slots, point, None) {
                    Ok(Step::Write(_, _, word)) => word,
                    _ => unreachable!("proved a total operation"),
                });
            }
            point = match program.step_for_all(circuit, slots, point, memory, width)? {
                Step::Write(next, dst, word) => {
                    slots[dst.index()] = word;
                    next
                }
                Step::Jump(target) => program.jump(slots, point, target),
                Step::Transfer(next, writes) => {
                    for (slot, word) in writes {
                        slots[slot.index()] = word;
                    }
                    next
                }
                Step::Return(word) => return Ok(Some(word)),
                Step::Branch(..)
                | Step::Switch(..)
                | Step::Indirect(..)
                | Step::Fault(_)
                | Step::CheckedTransfer(..)
                | Step::Inactive => {
                    unreachable!("proved a total straight path")
                }
            };
        }
        Ok(None)
    }
}

fn total(inst: &Inst) -> bool {
    match inst {
        Inst::Binary { op, lhs, rhs, .. } => match op {
            BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Lshr | BinOp::Ashr => {
                true
            }
            BinOp::Mul => matches!(lhs, Operand::Const(_)) || matches!(rhs, Operand::Const(_)),
            BinOp::Udiv | BinOp::Sdiv | BinOp::Urem | BinOp::Srem => false,
        },
        Inst::Compare { .. } | Inst::Select { .. } | Inst::Cast { .. } => true,
        // Checked where the access is emitted, with its address at hand.
        Inst::Load { .. } | Inst::Store { .. } => true,
        Inst::Alloca { .. }
        | Inst::StackSave { .. }
        | Inst::StackRestore { .. }
        | Inst::Setjmp { .. }
        | Inst::ReturnAddress { .. }
        | Inst::Call { .. }
        | Inst::CallIndirect { .. }
        | Inst::FuncAddr { .. }
        | Inst::Effect { .. }
        | Inst::Qalloc { .. }
        | Inst::QallocBy { .. }
        | Inst::Qwidth { .. }
        | Inst::Qfree { .. }
        | Inst::Gate { .. }
        | Inst::GateAt { .. }
        | Inst::RotateBy { .. }
        | Inst::GateBy { .. }
        | Inst::MeasureSlice { .. }
        | Inst::ApplyBlock { .. }
        | Inst::Measure { .. }
        | Inst::Apply { .. } => false,
    }
}

#[cfg(test)]
mod tests {
    use bennett_exec::{Executor, Options, Outcome};
    use bennett_ir::load;

    use super::super::{ApplyInput, Construction, compile_apply};

    /// Every input but 255 returns 0 in the first pass; 255 returns 128 in the second.
    #[test]
    fn one_late_input_keeps_the_high_bit_of_its_result() {
        let module = load(
            r#"
memory 1024
func @main() -> i8 {
entry:
    %x = qalloc 8
    %out = qalloc 8
    %fault = qalloc 5
    x %x[0]
    x %x[1]
    x %x[2]
    x %x[3]
    x %x[4]
    x %x[5]
    x %x[6]
    x %x[7]
    apply @f(%x) -> %out, %fault budget 9
    %value = measure %out
    ret %value
}
func @f(i8 %x) -> i8 {
entry:
    %value = call @leaf(%x)
    ret %value
}
func @leaf(i8 %x) -> i8 {
entry:
    %rare = icmp eq i8 %x, 255
    br test(%rare)
test(i1 %again):
    br %again, wait, finish
wait:
    br test(i1 0)
finish:
    %answer = select i8 %rare, 128, 0
    ret %answer
}
"#,
        )
        .expect("valid program");
        let main = module.function_named("main").expect("entry");
        let mut direct = Executor::new(&module, main, &[], Options::default()).expect("direct run");
        let expected = direct.run();
        assert_eq!(expected, Outcome::Returned(Some(128)));

        let mut emitted = Executor::new(&module, main, &[], Options::default()).expect("gate run");
        let mut compile = |input: ApplyInput<'_>| {
            let compiled = compile_apply(input)?;
            assert!(matches!(compiled.construction, Construction::SavedDecisions { .. }));
            Ok(compiled.block)
        };
        assert_eq!(emitted.run_emitted(&mut compile), expected);
    }
}
