//! The device program: modules, functions, blocks and instructions.

use crate::{
    BinOp, BlockId, CastOp, Const, Fault, FuncId, Gate, Operand, Predicate, Qubits, Rotation, Slot, Type, Width,
};

/// A device program: functions, an initial memory image and a memory size.
///
/// Memory is one flat little-endian byte array. Static data sits at the addresses its segments name;
/// the stack starts at the top of memory and grows down, and may not reach below [`Module::static_end`].
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// The size of memory in bytes.
    pub memory_size: u64,
    /// The initial contents of memory; every other byte starts at zero.
    pub data: Vec<DataSegment>,
    /// The functions, indexed by [`FuncId`].
    pub functions: Vec<Function>,
}

impl Module {
    /// The function with the given index.
    pub fn function(&self, id: FuncId) -> &Function {
        &self.functions[id.index()]
    }

    /// The function with the given name. A linear search, meant for choosing an entry point.
    pub fn function_named(&self, name: &str) -> Option<FuncId> {
        let index = self.functions.iter().position(|f| f.name == name)?;
        u32::try_from(index).ok().map(FuncId)
    }

    /// The function whose address is `address`, if there is one.
    pub fn function_at(&self, address: u64) -> Option<FuncId> {
        let index = address.checked_sub(1)?;
        let id = FuncId(u32::try_from(index).ok()?);
        (id.index() < self.functions.len()).then_some(id)
    }

    /// The first address above all static data, `zero` items included: the lowest address the stack may
    /// use.
    pub fn static_end(&self) -> u64 {
        self.data.iter().map(|s| s.address.saturating_add(s.len())).max().unwrap_or(0)
    }
}

impl FuncId {
    /// The function's address as a value. Addresses start at 1, so that 0 is never a function.
    pub fn address(self) -> u64 {
        u64::from(self.0) + 1
    }
}

/// Bytes placed in memory before execution starts.
#[derive(Clone, Debug, PartialEq)]
pub struct DataSegment {
    /// The address of the first byte.
    pub address: u64,
    /// The contents, laid out one after another.
    pub items: Vec<DataItem>,
}

impl DataSegment {
    /// The number of bytes the segment occupies, or `u64::MAX` if that does not fit (the validator rejects
    /// such a segment).
    pub fn len(&self) -> u64 {
        self.checked_len().unwrap_or(u64::MAX)
    }

    /// The number of bytes the segment occupies, if it fits in a `u64`.
    pub fn checked_len(&self) -> Option<u64> {
        self.items.iter().try_fold(0u64, |len, item| len.checked_add(item.len()))
    }

    /// Whether the segment occupies no bytes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The segment's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for item in &self.items {
            item.encode(&mut bytes);
        }
        bytes
    }
}

/// One item of a data segment.
#[derive(Clone, Debug, PartialEq)]
pub enum DataItem {
    /// Raw bytes, written as a string.
    Bytes(Vec<u8>),
    /// An integer, little-endian in its width's bytes.
    Int(Const),
    /// The address of a function, little-endian in the width's bytes.
    FuncAddr {
        /// The width the address is stored at.
        width: Width,
        /// The function.
        func: FuncId,
    },
    /// This many zero bytes. They occupy memory like any other item, so they count towards
    /// [`Module::static_end`] and the stack may not use them.
    Zero(u64),
}

impl DataItem {
    /// The number of bytes the item occupies.
    pub fn len(&self) -> u64 {
        match self {
            DataItem::Bytes(bytes) => bytes.len() as u64,
            DataItem::Int(value) => value.width().bytes(),
            DataItem::FuncAddr { width, .. } => width.bytes(),
            DataItem::Zero(len) => *len,
        }
    }

    /// Whether the item occupies no bytes.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let (width, value) = match self {
            DataItem::Bytes(bytes) => return out.extend_from_slice(bytes),
            DataItem::Zero(len) => {
                let len = usize::try_from(*len).expect("a zero item longer than the address space");
                return out.resize(out.len() + len, 0);
            }
            DataItem::Int(value) => (value.width(), value.value()),
            DataItem::FuncAddr { width, func } => (*width, u128::from(func.address())),
        };
        let bytes = value.to_le_bytes();
        out.extend_from_slice(&bytes[..width.bytes() as usize]);
    }
}

/// A function: typed parameters, at most one result, and a body of blocks in SSA form.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    /// The name, without the `@`.
    pub name: String,
    /// The parameters, in order.
    pub params: Vec<Param>,
    /// The result type, if the function returns a value.
    pub result: Option<Type>,
    /// The body; block 0 is the entry and takes no parameters.
    pub blocks: Vec<Block>,
    /// The name of each slot, without the `%`, indexed by [`Slot`]. The length is the frame size.
    pub slot_names: Vec<String>,
    /// Whether the function is an *apply target* (`applied func`): one the program may name as the function
    /// operand of [`Inst::ApplyBlock`]. The front end records the set from the compiled C signatures
    /// (`docs/HANDLES.md`, D11); the validator requires one `i64` parameter, the block's address, and no
    /// result.
    pub applied: bool,
    /// Calls at this address issue the single operation in its body, without entering a frame.
    pub primitive: bool,
}

impl Function {
    /// The number of slots in the function's frame.
    pub fn slot_count(&self) -> usize {
        self.slot_names.len()
    }

    /// The block with the given index.
    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[id.index()]
    }

    /// The code address of the position after instruction `inst` of `block` in this function, `func`: what a
    /// call there returns to (`retaddr`). See [`code_address`].
    pub fn code_address_after(&self, func: FuncId, block: BlockId, inst: usize) -> u64 {
        let before: usize = self.blocks[..block.index()].iter().map(|b| b.insts.len() + 1).sum();
        code_address(func, (before + inst + 1) as u64)
    }

    /// Whether the function's parameter and result types are exactly `signature`.
    pub fn has_signature(&self, signature: &Signature) -> bool {
        self.result == signature.result
            && self.params.len() == signature.params.len()
            && self.params.iter().zip(&signature.params).all(|(p, ty)| p.ty == *ty)
    }
}

/// A typed slot that receives a value on entry: a function or block parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    /// The slot receiving the value.
    pub slot: Slot,
    /// The type of the value.
    pub ty: Type,
}

/// Parameter and result types, as named by `call_indirect`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// The parameter types.
    pub params: Vec<Type>,
    /// The result type, if any.
    pub result: Option<Type>,
}

/// A basic block: parameters, straight-line instructions and one terminator.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The label.
    pub name: String,
    /// Block parameters, assigned by the branch that enters the block.
    pub params: Vec<Param>,
    /// The instructions, in order.
    pub insts: Vec<Inst>,
    /// The instruction that leaves the block.
    pub term: Terminator,
}

/// One qubit of a quantum register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Qubit {
    /// The slot holding the register handle: a `qN` register, or an `i64` handle (`docs/SYNTAX.md`,
    /// "Handles as integers").
    pub register: Slot,
    /// The qubit's index in the register, from 0 (least significant).
    pub bit: u32,
}

/// Where a qubit of a gate lives: in a register, or at a bit of memory (`docs/design/device.md`, "Qubits in
/// memory").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A qubit of a register.
    Register(Qubit),
    /// Bit `bit % 8` of the memory byte at `address + bit / 8`: bit `bit` of the little-endian integer at
    /// `address`, as `load` and `store` read and write it.
    Memory {
        /// The `i64` address.
        address: Operand,
        /// The bit, below [`MEMORY_QUBIT_BITS`].
        bit: u8,
    },
    /// `register[index]` with the position given as an `i64` value: qubit `index` of the register named by
    /// `register` (a `qN` register, an `i64` handle, or an `i64` constant handle); an index at or past the
    /// register's width is the fault `bad_range`. The reader gives this form for a run-time position
    /// (`%r[%i]`), for a literal position from 2^32 (`%r[4294967296]`), which no register reaches, and for
    /// a constant handle at any position (`1[0]`, `1[%i]`); a literal below 2^32 on a named register is a
    /// [`Place::Register`].
    Indexed {
        /// The register: a slot holding a `qN` register or an `i64` handle, or an `i64` constant handle.
        register: Operand,
        /// The qubit's position: an `i64` slot, or a constant (from 2^32 on a named register, any on a
        /// constant handle).
        index: Operand,
    },
}

/// A memory qubit's bit index is below this: the widest integer a value holds.
pub const MEMORY_QUBIT_BITS: u8 = 128;

/// The bytes a `setjmp` writes at its buffer: four little-endian 64-bit words, the target frame's depth
/// (low half) and function (high half), the `setjmp`'s block (low half) and instruction index (high half),
/// the frame's entry stack pointer, and the stack pointer when `setjmp` ran. It fits the smallest buffer
/// C provides for this, the five words of `__builtin_setjmp`.
pub const JUMP_RECORD_BYTES: u64 = 32;

/// The code address of position `offset` in function `func`: the function's address in the high 32 bits and
/// the offset in the low 32, where positions count every instruction and terminator in block order. It is at
/// least 2^32, so never a function's address, and never the address of memory below 4 GiB. A function has
/// fewer than 2^32 positions and a module fewer than 2^32 - 1 functions: more would need more memory than a
/// host has.
pub fn code_address(func: FuncId, offset: u64) -> u64 {
    func.address() << 32 | (offset & u64::from(u32::MAX))
}

/// What `retaddr` gives for the outermost frame of a run, which the executor entered and no device call
/// did: a code address outside every function (its high half names no function).
pub const ENTRY_RETURN_ADDRESS: u64 = 0xFFFF_FFFF_0000_0000;

/// A non-terminating instruction.
#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    /// `dst = op width lhs, rhs`.
    Binary {
        /// The operation.
        op: BinOp,
        /// The width of operands and result.
        width: Width,
        /// The result.
        dst: Slot,
        /// The left operand.
        lhs: Operand,
        /// The right operand.
        rhs: Operand,
    },
    /// `dst = icmp pred width lhs, rhs`, an `i1`.
    Compare {
        /// The comparison.
        pred: Predicate,
        /// The width of the operands.
        width: Width,
        /// The `i1` result.
        dst: Slot,
        /// The left operand.
        lhs: Operand,
        /// The right operand.
        rhs: Operand,
    },
    /// `dst = select width cond, if_true, if_false`.
    Select {
        /// The width of the choices and result.
        width: Width,
        /// The result.
        dst: Slot,
        /// The `i1` condition.
        cond: Operand,
        /// The result when `cond` is 1.
        if_true: Operand,
        /// The result when `cond` is 0.
        if_false: Operand,
    },
    /// `dst = op from value to to`.
    Cast {
        /// The kind of conversion.
        op: CastOp,
        /// The operand width.
        from: Width,
        /// The result width.
        to: Width,
        /// The result.
        dst: Slot,
        /// The operand.
        value: Operand,
    },
    /// `dst = load width address`: little-endian, `width.bytes()` bytes.
    Load {
        /// The width of the loaded value.
        width: Width,
        /// The result.
        dst: Slot,
        /// The `i64` address.
        address: Operand,
    },
    /// `store width value, address`: little-endian, `width.bytes()` bytes.
    Store {
        /// The width of the stored value.
        width: Width,
        /// The value.
        value: Operand,
        /// The `i64` address.
        address: Operand,
    },
    /// `dst = alloca size`: reserves `size` bytes of stack, 8-byte aligned, until the function returns.
    Alloca {
        /// The `i64` address of the reserved bytes.
        dst: Slot,
        /// The `i64` number of bytes.
        size: Operand,
    },
    /// `dst = stacksave`: the stack pointer, for a later `stackrestore`.
    StackSave {
        /// The `i64` stack pointer.
        dst: Slot,
    },
    /// `stackrestore pointer`: frees what `alloca` reserved since `pointer` was saved, by setting the
    /// stack pointer back to it. `pointer` must be at or above the stack pointer and within the current
    /// frame's allocations; otherwise the fault `bad_stack_restore`.
    StackRestore {
        /// The `i64` stack pointer, as `stacksave` gave it.
        pointer: Operand,
    },
    /// `dst = setjmp buffer`: writes a jump record of [`JUMP_RECORD_BYTES`] bytes at `buffer` naming this
    /// instruction in the current frame, and gives the `i32` 0. A later `longjmp` through the record
    /// resumes here, giving its value instead. See `docs/design/device.md`.
    Setjmp {
        /// The `i32` result: 0, or the value of the `longjmp` that resumed here.
        dst: Slot,
        /// The `i64` address of the record.
        buffer: Operand,
    },
    /// `dst = retaddr level`: the `i64` code address a call returns to ([`code_address`]), for the frame
    /// `level` frames below the current one (0: the current frame's own return). The outermost frame of the
    /// run gives [`ENTRY_RETURN_ADDRESS`], and a level beyond it 0. Reads only the frames. See
    /// `docs/design/device.md`, "Return addresses".
    ReturnAddress {
        /// The `i64` code address.
        dst: Slot,
        /// How many frames to go down, a constant.
        level: u32,
    },
    /// `[dst =] call @callee(args)`.
    Call {
        /// The function called.
        callee: FuncId,
        /// The arguments.
        args: Vec<Operand>,
        /// The result; allowed only when the callee returns a value, which may be ignored.
        dst: Option<Slot>,
    },
    /// `[dst =] call_indirect fn(params) [-> result] target(args)`.
    CallIndirect {
        /// The signature the target must have.
        signature: Signature,
        /// The `i64` function address.
        target: Operand,
        /// The arguments.
        args: Vec<Operand>,
        /// The result; allowed only when the signature has one.
        dst: Option<Slot>,
    },
    /// `dst = faddr @func`, an `i64`.
    FuncAddr {
        /// The address.
        dst: Slot,
        /// The function.
        func: FuncId,
    },
    /// `effect byte`: writes an `i8` to the console.
    Effect {
        /// The `i8` byte.
        byte: Operand,
    },
    /// `dst = qalloc bits`: a fresh register of `width` qubits, all |0⟩.
    Qalloc {
        /// The register handle.
        dst: Slot,
        /// The number of qubits.
        width: Qubits,
    },
    /// `dst = qalloc i64 width`: a fresh register of `width` qubits, all |0⟩, the width given at run time;
    /// `dst` is its `i64` handle, the number of the allocation. A width outside 1 to 2^32 - 1 is the fault
    /// `bad_width`; an allocation after 2^64 - 1 of them is `out_of_handles`.
    QallocBy {
        /// The `i64` handle.
        dst: Slot,
        /// The `i64` number of qubits.
        width: Operand,
    },
    /// `dst = qwidth register`: the `i64` width of the register (a `qN` register, an `i64` handle or an
    /// `i64` constant handle), the width its allocation was given; a handle that names no register is
    /// `dangling_register`. It reads the handle table only and does not act on the qubits.
    Qwidth {
        /// The `i64` width.
        dst: Slot,
        /// The register: a slot, or an `i64` constant handle.
        register: Operand,
    },
    /// `qfree register`: drops the register by partial trace, whatever it holds. The register is a `qN`
    /// register, an `i64` handle or an `i64` constant handle; a handle that names no allocated register is
    /// `dangling_register`.
    Qfree {
        /// The register: a slot, or an `i64` constant handle.
        register: Operand,
    },
    /// `gate target [ctrl controls]`: a single-qubit gate, applied where every control is 1.
    Gate {
        /// The gate.
        gate: Gate,
        /// The qubit acted on.
        target: Qubit,
        /// The control qubits.
        controls: Vec<Qubit>,
    },
    /// `gate target [ctrl controls]` with at least one qubit in memory or at a position given as an `i64`
    /// value, a slot or a constant from 2^32, or of a constant handle at any position ([`Place::Indexed`]): as
    /// `Gate`. A gate whose qubits are all of named registers (slots) at literal positions below 2^32 is
    /// always written as `Gate`.
    GateAt {
        /// The gate.
        gate: Gate,
        /// The qubit acted on.
        target: Place,
        /// The control qubits.
        controls: Vec<Place>,
    },
    /// `rx(%angle) target [ctrl controls]` (or `ry`, `rz`, `p`): a rotation by an angle computed at run time,
    /// the `i64` in `angle` read as the bits of an IEEE 754 binary64; an angle that is not finite is the
    /// fault `bad_angle`. Its qubits are in registers or in memory, as `GateAt`'s.
    RotateBy {
        /// The axis, or the phase rotation.
        axis: Rotation,
        /// The `i64` slot holding the angle's binary64 bits, in radians.
        angle: Slot,
        /// The qubit acted on.
        target: Place,
        /// The control qubits.
        controls: Vec<Place>,
    },
    /// `gate(code) target [ctrl controls]` or `rotate(code, angle) target [ctrl controls]`: a gate whose kind
    /// is an `i64` code given at run time ([`crate::GATE_CODES`], [`crate::ROTATION_CODES`]), one instruction
    /// for one gate call of the handle interface. A code outside its set is the fault `bad_gate`, checked
    /// first, then a rotation's angle (`bad_angle`), then the qubits as for `GateAt`, whose qubits it takes.
    /// Its controls are written in the instruction or read from a list in memory ([`Controls::List`]).
    GateBy {
        /// The kind.
        kind: GateKind,
        /// The qubit acted on.
        target: Place,
        /// The control qubits.
        controls: Controls,
    },
    /// `dst = measure register` or `dst = measure iN [address]`: samples the qubits' value and collapses
    /// the state.
    Measure {
        /// The measured value, an integer of the register's width or of `N`.
        dst: Slot,
        /// The qubits measured.
        source: MeasureSource,
    },
    /// `dst = measure i64 register[low, bits]`: measures the `bits` qubits from position `low` of the register
    /// (a `qN` register, an `i64` handle or an `i64` constant handle) in the computational basis, read least significant first and
    /// zero-extended to the `i64` `dst`; the register stays allocated and no handle is taken. A handle that
    /// names no register is `dangling_register`; then `bits` outside 1 to 64, or `low + bits` past the width,
    /// is `bad_range`.
    MeasureSlice {
        /// The measured value, an `i64`.
        dst: Slot,
        /// The register: a slot holding a `qN` register or an `i64` handle, or an `i64` constant handle.
        register: Operand,
        /// The `i64` lowest position.
        low: Operand,
        /// The `i64` number of qubits.
        bits: Operand,
    },
    /// `apply function budget b, fault register, image(address, size), fields(address, count), ctrl
    /// list(address, count)`: the handle interface's `apply` (`docs/SYNTAX.md`, "Applying to a block"), every
    /// operand a value given at run time. For each definite value of its *in* fields where every control is
    /// 1, the apply target at the address `function` runs for `budget` steps on a private copy of the machine,
    /// its block holding the image and the *in* fields; the *out* fields' bytes are XORed into their qubits,
    /// or a fault code into the five low qubits of the fault register.
    ApplyBlock(Box<BlockApply>),
    /// `apply @callee(args) -> out, fault budget b`: runs `callee` coherently, on each basis
    /// configuration separately. See `docs/design/device.md`.
    Apply {
        /// The function run coherently.
        callee: FuncId,
        /// The arguments: integers, or register handles read as integers.
        args: Vec<Operand>,
        /// The register the result is XORed into.
        out: Slot,
        /// The register a fault code is XORed into.
        fault: Slot,
        /// The `i64` step budget of each run of the callee.
        budget: Operand,
    },
}

/// The kind of an [`Inst::GateBy`], given at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateKind {
    /// `gate(code)`: an `i64` gate code.
    Gate(Operand),
    /// `rotate(code, angle)`: an `i64` rotation code and the angle's binary64 bits as an `i64` (a slot, as
    /// for `RotateBy`, or a constant).
    Rotation {
        /// The rotation code.
        code: Operand,
        /// The angle's binary64 bits, an `i64` value or constant.
        angle: Operand,
    },
}

/// The controls of an [`Inst::GateBy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Controls {
    /// Written in the instruction, as for `GateAt`.
    Written(Vec<Place>),
    /// `list(address, count)`: `count` entries of [`CONTROL_ENTRY_BYTES`] bytes from the `i64` `address`, each a
    /// little-endian `u64` handle at offset 0 and a `u64` qubit position at offset 8 (the C interface's control
    /// entry, `docs/HANDLES.md` 5.1). The list must be readable as ordinary memory (else `bad_argument`), then
    /// each entry's handle names a register (`dangling_register`) and its position is below the width
    /// (`bad_range`), in list order; a qubit listed twice is one control; the target among them is
    /// `qubit_alias`.
    List {
        /// The `i64` address of the first entry.
        address: Operand,
        /// The `i64` number of entries.
        count: Operand,
    },
}

/// The bytes of one entry of a control list: the handle at offset 0, the position at offset 8.
pub const CONTROL_ENTRY_BYTES: u64 = 16;

/// The operands of an [`Inst::ApplyBlock`], each a value given at run time (`docs/SYNTAX.md`, "Applying to
/// a block").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockApply {
    /// The `i64` function address of an apply target.
    pub function: Operand,
    /// The `i64` step budget.
    pub budget: Operand,
    /// The fault register: a slot holding a `qN` register or an `i64` handle, or an `i64` constant handle.
    pub fault: Operand,
    /// The `i64` address of the image.
    pub image: Operand,
    /// The `i64` size of the image and the block, in bytes.
    pub size: Operand,
    /// The `i64` address of the field list.
    pub fields: Operand,
    /// The `i64` number of fields.
    pub field_count: Operand,
    /// The `i64` address of the control list.
    pub controls: Operand,
    /// The `i64` number of controls.
    pub control_count: Operand,
}

/// The bytes of one entry of a field list of [`Inst::ApplyBlock`] (`docs/HANDLES.md` 6.1): five little-endian
/// `u64` values, the handle at offset 0, the lowest qubit at 8, the width at 16, the byte offset in the block
/// at 24 and the direction at 32 ([`FIELD_IN`] or [`FIELD_OUT`]).
pub const FIELD_ENTRY_BYTES: u64 = 40;

/// The direction of a field whose qubits are written into the block before the applied function runs.
pub const FIELD_IN: u64 = 1;

/// The direction of a field whose bytes are XORed into its qubits after the applied function returns.
pub const FIELD_OUT: u64 = 2;

/// What a `measure` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureSource {
    /// Every qubit of a register, by its handle.
    Register(Slot),
    /// The `width` bits from bit 0 of the integer at this `i64` address, little-endian, as `load` sees them
    /// (`docs/design/device.md`, "Qubits in memory"): qubits where the bytes hold qubits, else the memory's bits.
    Memory {
        /// The number of bits, and the result's width.
        width: Width,
        /// The address.
        address: Operand,
    },
}

impl Inst {
    /// The slot the instruction defines, if any.
    pub fn result(&self) -> Option<Slot> {
        match self {
            Inst::Binary { dst, .. }
            | Inst::Compare { dst, .. }
            | Inst::Select { dst, .. }
            | Inst::Cast { dst, .. }
            | Inst::Load { dst, .. }
            | Inst::Alloca { dst, .. }
            | Inst::StackSave { dst }
            | Inst::ReturnAddress { dst, .. }
            | Inst::Setjmp { dst, .. }
            | Inst::FuncAddr { dst, .. }
            | Inst::Qalloc { dst, .. }
            | Inst::QallocBy { dst, .. }
            | Inst::Qwidth { dst, .. }
            | Inst::Measure { dst, .. }
            | Inst::MeasureSlice { dst, .. } => Some(*dst),
            Inst::Call { dst, .. } | Inst::CallIndirect { dst, .. } => *dst,
            Inst::Store { .. }
            | Inst::StackRestore { .. }
            | Inst::Effect { .. }
            | Inst::Qfree { .. }
            | Inst::Gate { .. }
            | Inst::GateAt { .. }
            | Inst::RotateBy { .. }
            | Inst::GateBy { .. }
            | Inst::Apply { .. }
            | Inst::ApplyBlock { .. } => None,
        }
    }

    /// Calls `visit` with every slot the instruction reads.
    pub fn visit_uses(&self, mut visit: impl FnMut(Slot)) {
        let mut operand = |op: &Operand| {
            if let Operand::Slot(slot) = op {
                visit(*slot);
            }
        };
        match self {
            Inst::Binary { lhs, rhs, .. } | Inst::Compare { lhs, rhs, .. } => {
                operand(lhs);
                operand(rhs);
            }
            Inst::Select { cond, if_true, if_false, .. } => {
                operand(cond);
                operand(if_true);
                operand(if_false);
            }
            Inst::Cast { value, .. } => operand(value),
            Inst::Load { address, .. } => operand(address),
            Inst::Store { value, address, .. } => {
                operand(value);
                operand(address);
            }
            Inst::Alloca { size, .. } => operand(size),
            Inst::StackRestore { pointer } => operand(pointer),
            Inst::Setjmp { buffer, .. } => operand(buffer),
            Inst::Call { args, .. } => args.iter().for_each(operand),
            Inst::CallIndirect { target, args, .. } => {
                operand(target);
                args.iter().for_each(operand);
            }
            Inst::Effect { byte } | Inst::QallocBy { width: byte, .. } => operand(byte),
            Inst::FuncAddr { .. } | Inst::Qalloc { .. } | Inst::StackSave { .. } | Inst::ReturnAddress { .. } => {}
            Inst::Qfree { register } | Inst::Qwidth { register, .. } => operand(register),
            Inst::Measure { source: MeasureSource::Register(register), .. } => operand(&Operand::Slot(*register)),
            Inst::Measure { source: MeasureSource::Memory { address, .. }, .. } => operand(address),
            Inst::MeasureSlice { register, low, bits, .. } => {
                operand(register);
                operand(low);
                operand(bits);
            }
            Inst::Gate { target, controls, .. } => {
                operand(&Operand::Slot(target.register));
                controls.iter().for_each(|c| operand(&Operand::Slot(c.register)));
            }
            Inst::RotateBy { angle, target, controls, .. } => {
                operand(&Operand::Slot(*angle));
                for place in std::iter::once(target).chain(controls) {
                    match place {
                        Place::Register(qubit) => operand(&Operand::Slot(qubit.register)),
                        Place::Memory { address, .. } => operand(address),
                        Place::Indexed { register, index } => {
                            operand(register);
                            operand(index);
                        }
                    }
                }
            }
            Inst::GateBy { kind, target, controls } => {
                match kind {
                    GateKind::Gate(code) => operand(code),
                    GateKind::Rotation { code, angle } => {
                        operand(code);
                        operand(angle);
                    }
                }
                let written: &[Place] = match controls {
                    Controls::Written(places) => places,
                    Controls::List { address, count } => {
                        operand(address);
                        operand(count);
                        &[]
                    }
                };
                for place in std::iter::once(target).chain(written) {
                    match place {
                        Place::Register(qubit) => operand(&Operand::Slot(qubit.register)),
                        Place::Memory { address, .. } => operand(address),
                        Place::Indexed { register, index } => {
                            operand(register);
                            operand(index);
                        }
                    }
                }
            }
            Inst::GateAt { target, controls, .. } => {
                for place in std::iter::once(target).chain(controls) {
                    match place {
                        Place::Register(qubit) => operand(&Operand::Slot(qubit.register)),
                        Place::Memory { address, .. } => operand(address),
                        Place::Indexed { register, index } => {
                            operand(register);
                            operand(index);
                        }
                    }
                }
            }
            Inst::Apply { args, out, fault, budget, .. } => {
                args.iter().for_each(&mut operand);
                operand(&Operand::Slot(*out));
                operand(&Operand::Slot(*fault));
                operand(budget);
            }
            Inst::ApplyBlock(apply) => {
                let BlockApply { function, budget, fault, image, size, fields, field_count, controls, control_count } =
                    &**apply;
                [function, budget, fault, image, size, fields, field_count, controls, control_count]
                    .into_iter()
                    .for_each(&mut operand);
            }
        }
    }
}

/// A branch target: a block and the values for its parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// The block entered.
    pub block: BlockId,
    /// One value per block parameter.
    pub args: Vec<Operand>,
}

/// One arm of a `switch`.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchCase {
    /// The value selecting this arm, canonical at the switch's width.
    pub value: u128,
    /// Where control goes.
    pub target: Target,
}

/// The instruction that ends a block.
#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    /// `br target`.
    Jump(Target),
    /// `br cond, if_true, if_false`.
    Branch {
        /// The `i1` condition.
        cond: Operand,
        /// Taken when `cond` is 1.
        if_true: Target,
        /// Taken when `cond` is 0.
        if_false: Target,
    },
    /// `switch width value, case: target, ..., default: target`.
    Switch {
        /// The width of the value.
        width: Width,
        /// The value switched on.
        value: Operand,
        /// The arms, with distinct values.
        cases: Vec<SwitchCase>,
        /// Taken when no arm matches.
        default: Target,
    },
    /// `ret [value]`.
    Return(Option<Operand>),
    /// `exit value`: finishes the whole run as an entry return, even from a nested call.
    Exit(Operand),
    /// `longjmp buffer, value`: resumes the frame and `setjmp` named by the jump record at `buffer`,
    /// discarding the frames above it, with the `i32` `value` as the `setjmp`'s result.
    Longjmp {
        /// The `i64` address of the jump record.
        buffer: Operand,
        /// The `i32` result the `setjmp` gives.
        value: Operand,
    },
    /// `fault name`: ends execution with the named fault.
    Fault(Fault),
}

impl Terminator {
    /// Calls `visit` with every branch target.
    pub fn visit_targets<'a>(&'a self, mut visit: impl FnMut(&'a Target)) {
        match self {
            Terminator::Jump(target) => visit(target),
            Terminator::Branch { if_true, if_false, .. } => {
                visit(if_true);
                visit(if_false);
            }
            Terminator::Switch { cases, default, .. } => {
                cases.iter().for_each(|case| visit(&case.target));
                visit(default);
            }
            Terminator::Return(_) | Terminator::Exit(_) | Terminator::Longjmp { .. } | Terminator::Fault(_) => {}
        }
    }

    /// Calls `visit` with every branch target, mutably.
    pub fn visit_targets_mut(&mut self, mut visit: impl FnMut(&mut Target)) {
        match self {
            Terminator::Jump(target) => visit(target),
            Terminator::Branch { if_true, if_false, .. } => {
                visit(if_true);
                visit(if_false);
            }
            Terminator::Switch { cases, default, .. } => {
                cases.iter_mut().for_each(|case| visit(&mut case.target));
                visit(default);
            }
            Terminator::Return(_) | Terminator::Exit(_) | Terminator::Longjmp { .. } | Terminator::Fault(_) => {}
        }
    }

    /// Calls `visit` with every slot the terminator reads, including branch arguments.
    pub fn visit_uses(&self, mut visit: impl FnMut(Slot)) {
        let mut operand = |op: &Operand| {
            if let Operand::Slot(slot) = op {
                visit(*slot);
            }
        };
        match self {
            Terminator::Branch { cond, .. } => operand(cond),
            Terminator::Switch { value, .. } => operand(value),
            Terminator::Return(Some(value)) | Terminator::Exit(value) => operand(value),
            Terminator::Longjmp { buffer, value } => {
                operand(buffer);
                operand(value);
            }
            Terminator::Jump(_) | Terminator::Return(None) | Terminator::Fault(_) => {}
        }
        self.visit_targets(|target| target.args.iter().for_each(&mut operand));
    }
}
