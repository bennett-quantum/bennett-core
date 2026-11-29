//! Outer device-language reference from SYNTAX, DESIGN and APPLY-STEP.
//!
//! Classical control chooses instructions. Quantum instructions update a reduced density matrix
//! directly. The only inputs from a run under comparison are the outcomes chosen by its measurements.

mod apply_block;
mod cells;
mod integers;
mod nonlocal;
mod quantum;

use std::collections::{BTreeMap, BTreeSet};

use bennett_exec::{ApplyReport, Dropped};
use bennett_ir::{
    BlockId, BoundPrimitive, CastOp, Controls, Fault, FuncId, Gate, GateKind, Inst, MeasureSource, Operand, Qubit,
    Qubits, Slot, Target, Terminator, Type, ValidModule, gate_code, rotation_code,
};

use cells::little_endian;
use integers::{binary, compare, signed};
use quantum::Quantum;

pub use quantum::{Basis, Density, RegisterValue};

const SLOT_BYTES: u64 = 8;
const MIN_MEASUREMENT_PROBABILITY: f64 = 1e-22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Returned(Option<u128>),
    Faulted(Fault),
}

pub enum Measurement {
    Slot(Slot),
    DiscardedSlice { handle: u64, low: u64, bits: u64 },
}

pub enum Event {
    Ordinary,
    Allocated { id: u64, dst: Option<Slot>, width: Qubits },
    Released(u64),
    Measured { outcome: u128, probabilities: BTreeMap<u128, f64> },
}

#[derive(Clone)]
pub struct Frame {
    pub function: FuncId,
    pub block: BlockId,
    pub position: usize,
    pub slots: Vec<u128>,
    pub entry_stack: u64,
    stack_ceiling: u64,
    destination: Option<Slot>,
}

#[derive(Clone)]
struct AppliedContext<'a> {
    callers: &'a [Frame],
    cells: &'a BTreeMap<u64, usize>,
}

#[derive(Clone)]
pub struct Device<'m> {
    module: &'m ValidModule,
    entry: FuncId,
    budget: u64,
    applied: Option<AppliedContext<'m>>,
    pub frames: Vec<Frame>,
    pub stack: u64,
    pub memory: Vec<u8>,
    pub tape: Vec<u8>,
    pub steps: u64,
    pub finish: Option<Finish>,
    pub quantum: Quantum,
    pub apply_count: u64,
    pub apply_reports: Vec<(ApplyReport, bool)>,
    has_mixed_release: bool,
}

impl<'m> Device<'m> {
    pub fn new(module: &'m ValidModule, entry: FuncId, args: &[u128], budget: u64) -> Self {
        let mut memory = vec![0; module.memory_size as usize];
        for segment in &module.data {
            let start = segment.address as usize;
            let bytes = segment.encode();
            memory[start..start + bytes.len()].copy_from_slice(&bytes);
        }
        Self::start(module, entry, args, budget, module.memory_size, memory, None)
    }

    fn start(
        module: &'m ValidModule,
        entry: FuncId,
        args: &[u128],
        budget: u64,
        stack: u64,
        memory: Vec<u8>,
        applied: Option<AppliedContext<'m>>,
    ) -> Self {
        let mut device = Self {
            module,
            entry,
            budget,
            applied,
            frames: Vec::new(),
            stack,
            memory,
            tape: Vec::new(),
            steps: 0,
            finish: None,
            quantum: Quantum::new(),
            apply_count: 0,
            apply_reports: Vec::new(),
            has_mixed_release: false,
        };
        if let Err(fault) = device.enter(entry, args, None) {
            device.finish = Some(Finish::Faulted(fault));
        }
        device
    }

    pub fn set_allocation_count(&mut self, count: u64) {
        self.quantum.set_allocation_count(count);
    }

    pub fn slot_type(&self, function: FuncId, slot: Slot) -> Type {
        self.module.slot_type(function, slot)
    }

    pub fn frame(&self) -> &Frame {
        self.frames.last().expect("running frame")
    }

    fn instruction(&self) -> Option<&'m Inst> {
        let frame = self.frame();
        self.module.function(frame.function).block(frame.block).insts.get(frame.position)
    }

    pub fn next_measurement(&self) -> Option<Measurement> {
        if self.finish.is_some() || self.steps >= self.budget || self.applied.is_some() {
            return None;
        }
        let original = self.instruction()?;
        let bound = match original {
            Inst::Call { .. } | Inst::CallIndirect { .. } => {
                let (callee, args) = self.call_target(original).ok()?;
                let function = self.module.function(callee);
                Some(function.bind_primitive(args, original.result())?)
            }
            _ => None,
        };
        let inst = match &bound {
            Some(BoundPrimitive::Instruction(inst)) => inst,
            Some(BoundPrimitive::Stop(_)) => return None,
            None => original,
        };
        match inst {
            Inst::Measure { source, dst } => match *source {
                MeasureSource::Register(reg) => self.register(reg).ok().map(|_| Measurement::Slot(*dst)),
                MeasureSource::Memory { width, address } => {
                    self.memory_range(self.read_i64(address), width).ok().map(|_| Measurement::Slot(*dst))
                }
            },
            Inst::MeasureSlice { register, low, bits, .. } => {
                self.slice_range(*register, *low, *bits).ok()?;
                Some(original.result().map_or_else(
                    || Measurement::DiscardedSlice {
                        handle: self.read_i64(*register),
                        low: self.read_i64(*low),
                        bits: self.read_i64(*bits),
                    },
                    Measurement::Slot,
                ))
            }
            _ => None,
        }
    }

    pub fn step(&mut self, observed: Option<u128>) -> Event {
        assert!(self.finish.is_none());
        let result = if self.steps >= self.budget {
            Err(Fault::Budget)
        } else if let Some(inst) = self.instruction() {
            self.execute(inst, inst.result(), observed)
        } else {
            let frame = self.frame();
            let term = &self.module.function(frame.function).block(frame.block).term;
            self.terminate(term).map(|()| Event::Ordinary)
        };
        match result {
            Ok(event) => {
                self.steps += 1;
                event
            }
            Err(fault) => {
                self.finish = Some(Finish::Faulted(fault));
                Event::Ordinary
            }
        }
    }

    fn read(&self, operand: Operand) -> u128 {
        match operand {
            Operand::Slot(slot) => self.frame().slots[slot.index()],
            Operand::Const(value) => value.value(),
        }
    }

    fn read_i64(&self, operand: Operand) -> u64 {
        self.read(operand).try_into().expect("i64 operand")
    }

    fn operand_type(&self, operand: Operand) -> Type {
        match operand {
            Operand::Slot(slot) => self.module.slot_type(self.frame().function, slot),
            Operand::Const(value) => Type::Int(value.width()),
        }
    }

    fn put(&mut self, slot: Slot, value: u128) {
        self.frames.last_mut().expect("running frame").slots[slot.index()] = value;
    }

    fn advance(&mut self) {
        self.frames.last_mut().expect("running frame").position += 1;
    }

    fn enter(&mut self, function: FuncId, args: &[u128], destination: Option<Slot>) -> Result<(), Fault> {
        let callee = self.module.function(function);
        let stack_ceiling = self.lower_stack(callee.slot_count() as u64 * SLOT_BYTES, u64::MAX)?;
        let mut slots = vec![0; callee.slot_count()];
        for (parameter, &argument) in callee.params.iter().zip(args) {
            slots[parameter.slot.index()] = match parameter.ty {
                Type::Int(width) => argument & width.mask(),
                Type::Qreg(_) => argument,
            };
        }
        self.frames.push(Frame {
            function,
            block: BlockId(0),
            position: 0,
            slots,
            entry_stack: self.stack,
            stack_ceiling,
            destination,
        });
        self.stack = stack_ceiling;
        Ok(())
    }

    fn lower_stack(&self, bytes: u64, alignment_mask: u64) -> Result<u64, Fault> {
        self.stack
            .checked_sub(bytes)
            .map(|ptr| ptr & alignment_mask)
            .filter(|&ptr| ptr >= self.module.static_end())
            .ok_or(Fault::StackOverflow)
    }

    fn register(&self, slot: Slot) -> Result<usize, Fault> {
        self.register_operand(Operand::Slot(slot))
    }

    pub(super) fn register_operand(&self, register: Operand) -> Result<usize, Fault> {
        self.quantum.position(self.read_i64(register)).ok_or(Fault::DanglingRegister)
    }

    pub(super) fn qubit_operand(&self, register: Operand, position: u64) -> Result<(usize, u32), Fault> {
        let register = self.register_operand(register)?;
        let width = u64::from(self.quantum.live[register].1.count());
        if position >= width {
            return Err(Fault::BadRange);
        }
        Ok((register, position as u32))
    }

    pub(super) fn qubit_at(&self, slot: Slot, position: u64) -> Result<(usize, u32), Fault> {
        self.qubit_operand(Operand::Slot(slot), position)
    }

    fn qubit(&self, qubit: Qubit) -> Result<(usize, u32), Fault> {
        self.qubit_at(qubit.register, u64::from(qubit.bit))
    }

    fn slice_range(&self, register: Operand, low: Operand, bits: Operand) -> Result<(usize, u32, u32), Fault> {
        let reg = self.register_operand(register)?;
        let width = u64::from(self.quantum.live[reg].1.count());
        let low = self.read_i64(low);
        let bits = self.read_i64(bits);
        if !(1..=64).contains(&bits) {
            return Err(Fault::BadRange);
        }
        let end = low.checked_add(bits).ok_or(Fault::BadRange)?;
        if end > width {
            return Err(Fault::BadRange);
        }
        Ok((reg, low as u32, bits as u32))
    }

    fn measure(&mut self, observed: Option<u128>, read: impl Fn(&Basis) -> u128) -> (u128, Event) {
        let outcome = observed.expect("observation for reached measurement");
        let probabilities = self.quantum.probabilities(&read);
        let probability = probabilities.get(&outcome).copied().unwrap_or_default();
        assert!(
            probability > MIN_MEASUREMENT_PROBABILITY,
            "measurement at step {} chose {outcome} with probability {probability:.3e}; probabilities: {probabilities:?}",
            self.steps,
        );
        self.quantum.project(|basis| read(basis) == outcome, probability);
        (outcome, Event::Measured { outcome, probabilities })
    }

    fn execute(&mut self, inst: &Inst, dst: Option<Slot>, observed: Option<u128>) -> Result<Event, Fault> {
        let mut event = Event::Ordinary;
        let value = match *inst {
            Inst::Binary { op, width, lhs, rhs, .. } => Some(binary(op, width, self.read(lhs), self.read(rhs))?),
            Inst::Compare { pred, width, lhs, rhs, .. } => Some(compare(pred, width, self.read(lhs), self.read(rhs))),
            Inst::Select { cond, if_true, if_false, .. } => {
                Some(self.read(if self.read(cond) == 1 { if_true } else { if_false }))
            }
            Inst::Cast { op, from, to, value, .. } => {
                let value = self.read(value);
                let extended = if op == CastOp::Sext { signed(value, from) as u128 } else { value };
                Some(extended & to.mask())
            }
            Inst::Load { width, address, .. } => {
                let range = self.ordinary_range(address, width)?;
                Some(little_endian(&self.memory[range]) & width.mask())
            }
            Inst::Store { width, address, value } => {
                let range = self.ordinary_range(address, width)?;
                let bytes = (self.read(value) & width.mask()).to_le_bytes();
                let len = range.len();
                self.memory[range].copy_from_slice(&bytes[..len]);
                None
            }
            Inst::Alloca { size, .. } => {
                self.stack = self.lower_stack(self.read_i64(size), !7)?;
                Some(u128::from(self.stack))
            }
            Inst::StackSave { .. } => Some(u128::from(self.stack)),
            Inst::StackRestore { pointer } => {
                let restored = self.read_i64(pointer);
                if !(self.stack..=self.frame().stack_ceiling).contains(&restored) {
                    return Err(Fault::BadStackRestore);
                }
                self.stack = restored;
                None
            }
            Inst::FuncAddr { func, .. } => Some(u128::from(func.address())),
            Inst::Call { .. } | Inst::CallIndirect { .. } => {
                let (callee, args) = self.call_target(inst)?;
                let function = self.module.function(callee);
                if let Some(primitive) = function.bind_primitive(args, dst) {
                    return match primitive {
                        BoundPrimitive::Instruction(inst) => self.execute(&inst, dst, observed),
                        BoundPrimitive::Stop(term) => self.terminate(&term).map(|()| Event::Ordinary),
                    };
                }
                self.call(callee, args, dst)?;
                return Ok(event);
            }
            Inst::Effect { .. } if self.applied.is_some() => return Err(Fault::EffectInRegion),
            Inst::Effect { byte } => {
                self.tape.push(self.read(byte) as u8);
                None
            }
            Inst::Qalloc { .. }
            | Inst::QallocBy { .. }
            | Inst::Qwidth { .. }
            | Inst::Qfree { .. }
            | Inst::Gate { .. }
            | Inst::GateAt { .. }
            | Inst::RotateBy { .. }
            | Inst::GateBy { .. }
            | Inst::Measure { .. }
            | Inst::MeasureSlice { .. }
            | Inst::Apply { .. }
            | Inst::ApplyBlock { .. }
                if self.applied.is_some() =>
            {
                return Err(Fault::QuantumInRegion);
            }
            Inst::Qalloc { width, .. } => {
                let id = self.quantum.allocate(width)?;
                event = Event::Allocated { id, dst, width };
                Some(u128::from(id))
            }
            Inst::QallocBy { width, .. } => {
                let raw = self.read_i64(width);
                let width = u32::try_from(raw).ok().and_then(Qubits::new).ok_or(Fault::BadWidth)?;
                let id = self.quantum.allocate(width)?;
                event = Event::Allocated { id, dst, width };
                Some(u128::from(id))
            }
            Inst::Qwidth { register, .. } => {
                let position = self.register_operand(register)?;
                Some(u128::from(self.quantum.live[position].1.count()))
            }
            Inst::Qfree { register } => {
                let position = self.register_operand(register)?;
                let (id, _) = self.quantum.live[position];
                let nonzero =
                    self.quantum.density.keys().any(|(row, col)| row == col && row[position] != RegisterValue::from(0));
                if nonzero {
                    self.has_mixed_release = true;
                }
                self.quantum.release(position);
                event = Event::Released(id);
                None
            }
            Inst::Gate { gate, target, ref controls } => {
                let target = self.qubit(target)?;
                let controls = controls.iter().map(|&q| self.qubit(q)).collect::<Result<Vec<_>, _>>()?;
                let distinct: BTreeSet<_> = std::iter::once(target).chain(controls.iter().copied()).collect();
                if distinct.len() != controls.len() + 1 {
                    return Err(Fault::QubitAlias);
                }
                self.quantum.gate(gate, target, &controls);
                None
            }
            Inst::GateAt { gate, target, ref controls } => {
                self.gate_at(gate, target, controls)?;
                None
            }
            Inst::RotateBy { axis, angle, target, ref controls } => {
                let theta = f64::from_bits(self.read_i64(Operand::Slot(angle)));
                if !theta.is_finite() {
                    return Err(Fault::BadAngle);
                }
                self.gate_at(Gate::Rotate(axis, theta), target, controls)?;
                None
            }
            Inst::GateBy { kind, target, ref controls } => {
                let gate = match kind {
                    GateKind::Gate(code) => Gate::Fixed(gate_code(self.read_i64(code)).ok_or(Fault::BadGate)?),
                    GateKind::Rotation { code, angle } => {
                        let axis = rotation_code(self.read_i64(code)).ok_or(Fault::BadGate)?;
                        let theta = f64::from_bits(self.read_i64(angle));
                        if !theta.is_finite() {
                            return Err(Fault::BadAngle);
                        }
                        Gate::Rotate(axis, theta)
                    }
                };
                match controls {
                    Controls::Written(places) => self.gate_at(gate, target, places)?,
                    Controls::List { address, count } => self.gate_with_control_list(gate, target, *address, *count)?,
                }
                None
            }
            Inst::Measure { source, .. } => {
                let (outcome, measured) = match source {
                    MeasureSource::Register(slot) => {
                        let register = self.register(slot)?;
                        self.measure(observed, |basis| basis[register].integer())
                    }
                    MeasureSource::Memory { address, width } => self.measure_memory(address, width, observed)?,
                };
                event = measured;
                Some(outcome)
            }
            Inst::MeasureSlice { register, low, bits, .. } => {
                let (reg, low, bits) = self.slice_range(register, low, bits)?;
                let (outcome, measured) = self.measure(observed, |basis| u128::from(basis[reg].slice(low, bits)));
                event = measured;
                Some(outcome)
            }
            Inst::Apply { callee, ref args, out, fault, budget } => {
                self.apply(callee, args, out, fault, self.read_i64(budget))?;
                None
            }
            Inst::ApplyBlock(ref apply) => {
                self.apply_block(apply)?;
                None
            }
            Inst::ReturnAddress { level, .. } => Some(u128::from(self.return_address(level))),
            Inst::Setjmp { buffer, .. } => {
                self.save_jump_record(buffer)?;
                Some(0)
            }
        };
        if let Some((dst, value)) = dst.zip(value) {
            self.put(dst, value);
        }
        self.advance();
        Ok(event)
    }

    fn return_address(&self, level: u32) -> u64 {
        let suspended = self.applied.as_ref().map_or(&[][..], |context| context.callers);
        let mut frames = self.frames.iter().rev().chain(suspended.iter().rev()).skip(level as usize);
        if frames.next().is_none() {
            return 0;
        }
        let Some(caller) = frames.next() else {
            return 0xffff_ffff_0000_0000;
        };

        // Count the terminator of each preceding block as well as its instructions.
        let preceding: usize = self.module.function(caller.function).blocks[..caller.block.0 as usize]
            .iter()
            .map(|block| block.insts.len() + 1)
            .sum();
        let after_call = u32::try_from(preceding + caller.position + 1).expect("code position fits 32 bits");
        ((u64::from(caller.function.0) + 1) << 32) | u64::from(after_call)
    }

    fn call_target<'a>(&self, inst: &'a Inst) -> Result<(FuncId, &'a [Operand]), Fault> {
        match inst {
            Inst::Call { callee, args, .. } => Ok((*callee, args)),
            Inst::CallIndirect { signature, target, args, .. } => {
                let callee = self.module.function_at(self.read_i64(*target)).ok_or(Fault::BadIndirect)?;
                if !self.module.function(callee).has_signature(signature) {
                    return Err(Fault::BadIndirect);
                }
                Ok((callee, args))
            }
            _ => unreachable!("a call instruction"),
        }
    }

    fn call(&mut self, callee: FuncId, args: &[Operand], dst: Option<Slot>) -> Result<(), Fault> {
        let args: Vec<_> = args.iter().map(|&arg| self.read(arg)).collect();
        self.enter(callee, &args, dst)
    }

    fn jump(&mut self, target: &Target) {
        let args: Vec<_> = target.args.iter().map(|&op| self.read(op)).collect();
        let frame = self.frames.last_mut().expect("jump from a frame");
        let block = self.module.function(frame.function).block(target.block);
        for (param, argument) in block.params.iter().zip(args) {
            frame.slots[param.slot.index()] = argument;
        }
        frame.block = target.block;
        frame.position = 0;
    }

    fn terminate(&mut self, terminator: &Terminator) -> Result<(), Fault> {
        match terminator {
            Terminator::Jump(target) => self.jump(target),
            Terminator::Branch { cond, if_true, if_false } => {
                self.jump(if self.read(*cond) == 1 { if_true } else { if_false });
            }
            Terminator::Switch { value, cases, default, .. } => {
                let selector = self.read(*value);
                let target = cases.iter().find(|case| case.value == selector).map_or(default, |case| &case.target);
                self.jump(target);
            }
            Terminator::Return(operand) => {
                let value = operand.map(|op| self.read(op));
                if self.frames.len() == 1 {
                    let scalar = matches!(self.module.function(self.entry).result, Some(Type::Int(_)));
                    self.finish = Some(Finish::Returned(value.filter(|_| scalar)));
                } else {
                    let callee = self.frames.pop().expect("returning call");
                    self.stack = callee.entry_stack;
                    if let Some(dst) = callee.destination {
                        self.put(dst, value.expect("call result"));
                    }
                    self.advance();
                }
            }
            Terminator::Exit(_) if self.applied.is_some() => return Err(Fault::ExitInRegion),
            Terminator::Exit(operand) => {
                if Some(self.operand_type(*operand)) != self.module.function(self.entry).result {
                    return Err(Fault::ExitTypeMismatch);
                }
                self.finish = Some(Finish::Returned(Some(self.read(*operand))));
            }
            Terminator::Fault(fault) => return Err(*fault),
            Terminator::Longjmp { buffer, value } => self.resume_jump_record(*buffer, *value)?,
        }
        Ok(())
    }

    fn apply(&mut self, callee: FuncId, args: &[Operand], out: Slot, fault: Slot, budget: u64) -> Result<(), Fault> {
        let out = self.register(out)?;
        let fault = self.register(fault)?;
        // A register operand supplies its bits. An integer operand supplies the same word for every basis.
        let arguments = args
            .iter()
            .map(|&op| match (op, self.operand_type(op)) {
                (Operand::Slot(slot), Type::Qreg(_)) => self.register(slot).map(Ok),
                _ => Ok(Err(self.read(op))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        if out == fault || arguments.iter().any(|arg| *arg == Ok(out) || *arg == Ok(fault)) {
            return Err(Fault::QubitAlias);
        }
        let input = |basis: &Basis| {
            arguments
                .iter()
                .map(|arg| match *arg {
                    Ok(register) => basis[register].integer(),
                    Err(value) => value,
                })
                .collect::<Vec<_>>()
        };

        // Each definite evaluation starts with the same suspended caller frames and private bytes.
        let mut outputs = BTreeMap::new();
        for (row, col) in self.quantum.density.keys() {
            for basis in [row, col] {
                outputs.entry(input(basis)).or_insert_with_key(|args| self.private_run(callee, args, budget));
            }
        }
        let mut inputs = 0u64;
        let mut largest: Option<u64> = None;
        let mut at_budget = 0u64;
        for (row, col) in self.quantum.density.keys() {
            if row == col {
                inputs += 1;
                let (_, _, steps) = outputs[&input(row)];
                match steps {
                    Some(count) => largest = Some(largest.map_or(count, |best| best.max(count))),
                    None => at_budget += 1,
                }
            }
        }
        self.apply_count += 1;
        self.apply_reports.push((
            // The reference keeps exact amplitudes and drops nothing; `dropped` is not compared.
            ApplyReport {
                position: self.apply_count,
                callee,
                budget,
                inputs,
                largest,
                at_budget,
                dropped: Dropped::default(),
            },
            !self.has_mixed_release,
        ));
        self.quantum.permute(|mut basis| {
            let (value, code, _) = outputs[&input(&basis)];
            basis[out].xor_integer(value);
            basis[fault].xor_integer(code);
            basis
        });
        Ok(())
    }

    fn private_run(&self, callee: FuncId, args: &[u128], budget: u64) -> (u128, u128, Option<u64>) {
        let mut private = Device::start(
            self.module,
            callee,
            args,
            budget,
            self.stack,
            self.memory.clone(),
            Some(AppliedContext { callers: &self.frames, cells: &self.quantum.cells }),
        );
        if let Some(Finish::Faulted(fault)) = private.finish {
            return (0, u128::from(fault.code()), Some(0));
        }
        loop {
            if private.steps >= budget {
                return (0, u128::from(Fault::Budget.code()), None);
            }
            private.step(None);
            match private.finish {
                Some(Finish::Returned(Some(value))) => return (value, 0, Some(private.steps)),
                Some(Finish::Faulted(fault)) => return (0, u128::from(fault.code()), Some(private.steps + 1)),
                Some(Finish::Returned(None)) => panic!("apply requires an integer result"),
                None => {}
            }
        }
    }
}
