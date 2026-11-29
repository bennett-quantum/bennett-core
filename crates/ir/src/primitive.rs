//! Address entries for operations of the handle interface.

use crate::{Block, BlockApply, Controls, Fault, Function, GateKind, Inst, Operand, Place, Slot, Terminator};

/// The single operation an address entry issues at the call site.
#[derive(Clone, Copy)]
pub enum PrimitiveEntry<'a> {
    /// Runs the instruction in the caller's state.
    Instruction(&'a Inst),
    /// Stops the run with its status.
    Exit(Operand),
    /// Stops the run with a named fault.
    Fault(Fault),
}

/// The operation with its operands bound to call-site values or slots.
pub enum BoundPrimitive {
    /// A returning operation. The caller may discard its result.
    Instruction(Inst),
    /// A terminal operation.
    Stop(Terminator),
}

impl Function {
    /// The body of a primitive address entry, checked by the validator.
    pub fn primitive_entry(&self) -> Option<PrimitiveEntry<'_>> {
        if !self.primitive {
            return None;
        }
        let [Block { insts, term, .. }] = self.blocks.as_slice() else { return None };
        match (insts.as_slice(), term) {
            ([], Terminator::Exit(value)) if self.result.is_none() => Some(PrimitiveEntry::Exit(*value)),
            ([], Terminator::Fault(fault @ (Fault::OutOfMemory | Fault::BadArgument))) if self.result.is_none() => {
                Some(PrimitiveEntry::Fault(*fault))
            }
            ([inst], Terminator::Return(value)) => {
                let matches_result = *value == inst.result().map(Operand::Slot);
                let supported = matches!(
                    inst,
                    Inst::Effect { .. }
                        | Inst::QallocBy { .. }
                        | Inst::Qwidth { .. }
                        | Inst::Qfree { .. }
                        | Inst::MeasureSlice { .. }
                        | Inst::GateBy { target: Place::Indexed { .. }, controls: Controls::List { .. }, .. }
                        | Inst::ApplyBlock(_)
                );
                (matches_result && supported).then_some(PrimitiveEntry::Instruction(inst))
            }
            _ => None,
        }
    }

    /// Substitutes the caller's operands for the primitive entry's parameters. A discarded result has no
    /// caller slot, so the instruction's result field is then a placeholder.
    pub fn bind_primitive(&self, args: &[Operand], dst: Option<Slot>) -> Option<BoundPrimitive> {
        let bind = |op| match op {
            Operand::Slot(slot) => {
                let index = self.params.iter().position(|p| p.slot == slot).expect("primitive operand is a parameter");
                args[index]
            }
            Operand::Const(_) => op,
        };
        let dst = dst.unwrap_or(Slot(0));
        Some(match self.primitive_entry()? {
            PrimitiveEntry::Exit(value) => BoundPrimitive::Stop(Terminator::Exit(bind(value))),
            PrimitiveEntry::Fault(fault) => BoundPrimitive::Stop(Terminator::Fault(fault)),
            PrimitiveEntry::Instruction(inst) => BoundPrimitive::Instruction(match *inst {
                Inst::Effect { byte } => Inst::Effect { byte: bind(byte) },
                Inst::QallocBy { width, .. } => Inst::QallocBy { dst, width: bind(width) },
                Inst::Qwidth { register, .. } => Inst::Qwidth { dst, register: bind(register) },
                Inst::Qfree { register } => Inst::Qfree { register: bind(register) },
                Inst::MeasureSlice { register, low, bits, .. } => {
                    Inst::MeasureSlice { dst, register: bind(register), low: bind(low), bits: bind(bits) }
                }
                Inst::GateBy {
                    kind,
                    target: Place::Indexed { register, index },
                    controls: Controls::List { address, count },
                } => Inst::GateBy {
                    kind: match kind {
                        GateKind::Gate(code) => GateKind::Gate(bind(code)),
                        GateKind::Rotation { code, angle } => {
                            GateKind::Rotation { code: bind(code), angle: bind(angle) }
                        }
                    },
                    target: Place::Indexed { register: bind(register), index: bind(index) },
                    controls: Controls::List { address: bind(address), count: bind(count) },
                },
                Inst::ApplyBlock(ref apply) => BoundPrimitive::apply_block(apply, bind),
                Inst::Binary { .. }
                | Inst::Compare { .. }
                | Inst::Select { .. }
                | Inst::Cast { .. }
                | Inst::Load { .. }
                | Inst::Store { .. }
                | Inst::Alloca { .. }
                | Inst::StackSave { .. }
                | Inst::StackRestore { .. }
                | Inst::Setjmp { .. }
                | Inst::ReturnAddress { .. }
                | Inst::Call { .. }
                | Inst::CallIndirect { .. }
                | Inst::FuncAddr { .. }
                | Inst::Qalloc { .. }
                | Inst::Gate { .. }
                | Inst::GateAt { .. }
                | Inst::RotateBy { .. }
                | Inst::GateBy { .. }
                | Inst::Measure { .. }
                | Inst::Apply { .. } => unreachable!("primitive instructions are validated"),
            }),
        })
    }
}

impl BoundPrimitive {
    fn apply_block(apply: &BlockApply, bind: impl Fn(Operand) -> Operand) -> Inst {
        let BlockApply { function, budget, fault, image, size, fields, field_count, controls, control_count } = *apply;
        Inst::ApplyBlock(Box::new(BlockApply {
            function: bind(function),
            budget: bind(budget),
            fault: bind(fault),
            image: bind(image),
            size: bind(size),
            fields: bind(fields),
            field_count: bind(field_count),
            controls: bind(controls),
            control_count: bind(control_count),
        }))
    }
}

impl PrimitiveEntry<'_> {
    /// The fault a reached call issues in an applied function, irrespective of its operands.
    pub fn region_fault(self) -> Fault {
        match self {
            Self::Instruction(Inst::Effect { .. }) => Fault::EffectInRegion,
            Self::Instruction(_) => Fault::QuantumInRegion,
            Self::Exit(_) => Fault::ExitInRegion,
            Self::Fault(fault) => fault,
        }
    }
}
