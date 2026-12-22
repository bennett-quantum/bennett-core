//! Bound unsigned results by tracing all assignments of a small input register.

use std::collections::BTreeSet;

use bennett_ir::BlockId;

use super::ApplyInput;
use super::bits::{Bit, Circuit, ONE, Word, definite};
use super::calls::{Program, arguments};
use super::memory::Memory;
use super::ranges;
use super::symbolic::{Point, Step};

// This caps classical analysis work. If it is exceeded, no bounds from the
// partial analysis are used and the circuit is emitted at its original widths.
const MAX_INPUT_BITS: usize = 8;
pub(super) const MAX_ATTEMPTS: usize = 1 << 20;

#[derive(Default)]
pub(super) struct Bounds {
    pub(super) widths: Vec<Option<usize>>,
    // The last attempt made by any input, including a potentially faulting attempt.
    pub(super) last_attempt: Option<u64>,
}

/// Traces every input from the entry, where the private memory is `entry`.
pub(super) fn analyze(
    program: &Program<'_>,
    input: &ApplyInput<'_>,
    entry: &Memory<'_>,
    count: usize,
    limit: usize,
) -> Option<Bounds> {
    let args = arguments(input);
    // Enumerate the physical input qubits, including any overlapping argument slices.
    let wires = args
        .iter()
        .flatten()
        .copied()
        .chain(entry.bits())
        .filter_map(|bit| bit.wire().map(|(wire, _)| wire))
        .collect::<BTreeSet<_>>();
    if wires.len() > MAX_INPUT_BITS {
        return None;
    }
    let wires = wires.into_iter().collect::<Vec<_>>();
    let mut widths = vec![None::<usize>; count];
    let mut circuit = Circuit::new(input.scratch_start);
    let mut attempts = limit;
    let mut last_attempt = Some(0u64);
    for assignment in 0..1 << wires.len() {
        let value = |bit: Bit| match bit.wire() {
            None => bit,
            Some((wire, inverted)) => {
                let index = wires.binary_search(&wire).expect("input wire");
                Bit::Constant((assignment & (1 << index) != 0) ^ inverted)
            }
        };
        let args = args.iter().map(|word| word.iter().map(|&bit| value(bit)).collect::<Word>());
        let mut slots = program.root().initial(args);
        let mut memory = entry.assigned(value);
        slots.resize_with(count, Vec::new);
        let mut point = Point::entry(BlockId(0));
        let mut stopped = None;
        for spent in 0..input.budget {
            attempts = attempts.checked_sub(1)?;
            let step = program.step_in(&mut circuit, &slots, point, &mut memory, ONE).ok()?;
            memory.commit(&mut circuit);
            point = match step {
                Step::Write(next, dst, word) => {
                    let bits = ranges::bits(definite(&word)?);
                    let width = &mut widths[dst.index()];
                    *width = Some(width.map_or(bits, |previous| previous.max(bits)));
                    slots[dst.index()] = word;
                    next
                }
                Step::Jump(target) => program.jump(&mut slots, point, target),
                Step::Transfer(next, writes) => {
                    for (dst, word) in writes {
                        slots[dst.index()] = word;
                    }
                    next
                }
                Step::Return(_) | Step::Fault(_) => {
                    stopped = Some(spent + 1);
                    break;
                }
                Step::Branch(..)
                | Step::Switch(..)
                | Step::Indirect(..)
                | Step::CheckedTransfer(..)
                | Step::Inactive => return None,
            };
        }
        last_attempt = last_attempt.zip(stopped).map(|(previous, stopped)| previous.max(stopped));
    }
    Some(Bounds { widths, last_attempt })
}

#[cfg(test)]
mod tests {
    use bennett_exec::{Executor, Options, Outcome};
    use bennett_ir::load;

    use super::super::{ApplyInput, ApplyMode, Construction, compile_with_analysis_limit};

    #[test]
    fn unfinished_analysis_cannot_erase_a_late_inputs_high_bit() {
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
            // All earlier inputs return zero in seven steps. The trace of
            // input 255 runs out of analysis attempts while still waiting.
            let limit = 255 * 7 + 4;
            let compiled = compile_with_analysis_limit(input, ApplyMode::Automatic, limit)?;
            assert!(matches!(compiled.construction, Construction::SavedDecisions { .. }));
            Ok(compiled.block)
        };
        assert_eq!(emitted.run_emitted(&mut compile), expected);
    }
}
