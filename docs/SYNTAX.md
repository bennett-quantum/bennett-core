# Text form

One statement per line; `;` starts a comment. The single reader is `bennett_ir::read`; the writer is
`bennett_ir::write`, and for any module read from text `read(write(m)) == m`.

## Grammar sketch

```
module     := { "memory" INT | "data" INT "=" item {"," item} | function }
item       := STRING | iN INT | iN @func | zero COUNT    ; bytes, integer, function address, zero bytes
function   := ["applied" | "primitive"] "func" @name "(" [param {"," param}] ")" ["->" type] "{" block {block} "}"
                                                         ; applied: an apply target, (i64 %block) and no result
param      := type %name
block      := label ":" {statement} terminator           ; a line ending in ":" is a label
label      := name ["(" param {"," param} ")"]           ; block parameters replace phi nodes
type       := iN | qN                                    ; iN: N from 1 to 128; qN: a register handle, N from 1 to 2^32 - 1

operand    := %name | INT          ; an INT takes its type from the instruction
typed      := %name | iN INT       ; in argument lists, a constant names its type
qubit      := %name ["[" INT "]"]  ; bare %q means %q[0]; the index is below the register's width
            | %name "[" %index "]"             ; the position an i64 computed at run time
            | INT "[" operand "]"              ; an i64 constant handle, the position an i64 value or constant
                                               ; %name: a qN register or an i64 handle ("Handles as integers")
            | "[" operand [":" INT] "]"        ; a bit of memory: bit INT of the integer at the i64 address

statement  := %d = BINOP iN operand, operand             ; add sub mul udiv sdiv urem srem and or xor shl lshr ashr
            | %d = icmp PRED iN operand, operand         ; eq ne ult ule ugt uge slt sle sgt sge
            | %d = select iN operand, operand, operand
            | %d = (zext | sext | trunc) iN operand to iM
            | %d = load iN operand                       ; address is i64
            | store iN operand, operand
            | %d = alloca operand
            | %d = stacksave                             ; the stack pointer, as an i64
            | stackrestore operand                       ; back to a saved stack pointer; else fault bad_stack_restore
            | [%d =] call @f(typed, ...)                  ; a qN argument passes the handle to a qN parameter
            | [%d =] call_indirect fn(type, ...) [-> type] operand(typed, ...)
            | %d = setjmp operand                        ; i32 0; writes a jump record at the i64 address
            | %d = retaddr N                             ; i64 code address the frame N levels down returns to
            | %d = faddr @f
            | effect operand                             ; one i8 to the console
            | %d = qalloc N                              ; N from 1 to 2^32 - 1
            | %d = qalloc i64 operand                    ; the width at run time; %d an i64 handle
            | %d = qwidth operand                        ; the i64 width the register's allocation was given
            | qfree operand                              ; the partial trace: the register dropped unexamined
            | GATE qubit [ctrl qubit {, qubit}]          ; x y h z s sdg t tdg
            | (rx | ry | rz | p)(ANGLE) qubit [ctrl ...] ; radians, any finite angle
            | (rx | ry | rz | p)(%a) qubit [ctrl ...]    ; the angle computed at run time: an i64, binary64 bits
            | gate(operand) qubit [ctrl ...]             ; the kind an i64 gate code ("Gate kinds at run time")
            | rotate(operand, operand) qubit [ctrl ...]  ; an i64 rotation code and an angle's binary64 bits
            | (gate(...) | rotate(...)) qubit ctrl list(operand, operand) ; the controls in memory ("Control lists")
            | %d = measure %r                            ; every qubit of the register: an iN, N at most 128
            | %d = measure iN "[" operand "]"            ; N bits from bit 0 of the integer at the i64 address
            | %d = measure i64 operand "[" operand, operand "]" ; a slice of a register ("Measuring a slice")
            | apply @f(typed, ...) -> %out, %fault budget operand  ; %fault: a register of 5 qubits or more
                                                                   ; meaning: docs/design/device.md, "apply"
            | apply operand budget operand, fault operand, image(operand, operand),
                    fields(operand, operand), ctrl list(operand, operand)  ; "Applying to a block"
terminator := br label[(typed, ...)]
            | br operand, target, target
            | switch iN operand, INT: target, ..., default: target
            | ret [operand]
            | exit typed                                 ; finish the whole run, even from a nested call
            | longjmp operand, operand                   ; jump record address (i64), i32 value
            | fault NAME                                 ; budget, unreachable, ... (bennett_ir::Fault; 5-bit codes)
```

The fixed gates act on the target where every control is 1, by these matrices in the basis `|0⟩, |1⟩`:
`x`, `y` and `z` are the Pauli matrices `[[0, 1], [1, 0]]`, `[[0, -i], [i, 0]]` and `diag(1, -1)`; `h` is
`(1/√2)[[1, 1], [1, -1]]`; `s` is `diag(1, i)` and `t` is `diag(1, e^{iπ/4})`; `sdg` and `tdg` are their
conjugate transposes. Each has its own name in OpenQASM's `stdgates.inc`. The counter counts each with at
most one control as one gate (one-qubit or two-qubit), and `x` with two controls as one Toffoli; any other
gate with `k` controls it counts as lowered to the target's ideal gate set, a ladder of Toffolis computing
the controls' AND into `k - 1` scratch wires, the gate under that one control, and the ladder undone
([What a device carries out](design/emitter.md#what-a-device-carries-out)): `y` with two controls is two Toffolis and one two-qubit
gate.
`rx`, `ry` and `rz` are the rotations `exp(-iθσ/2)` about X, Y and Z; `p` is the phase rotation
`diag(1, e^{iθ})`, applied where every control is 1 (a controlled `p` is a controlled phase, which a
controlled `rz` is not; [The model](design/model.md#the-model)).

Integers are decimal or `0x` hex and may be negative (two's complement at the type's width). An `ANGLE` is
a decimal literal that must be finite as an `f64`. A literal that overflows (`1e999`) is a read
error. In the other form the angle is the value of an `i64` slot, `%a`, read when the gate runs as the bits
of an IEEE 754 binary64 (as C's `double` is held in memory): an angle computed by the program. The validator
requires an `i64`; an angle that is not finite (an infinity or a NaN) is the fault `bad_angle` (18) when the
gate runs, before anything changes. Only a name is accepted there: `rz(1)` is the literal 1.0. The writer
prints each form as it was read, so `read(write(m)) == m`. Strings
accept `\n \t \r \0 \\ \" \xHH`. Names may be used before they are defined.

## Memory

`memory N` gives N bytes, all zero except the `data` segments. The stack grows down from the top and
may not reach below the highest data byte (`Module::static_end`, the largest `address + length` over all
segments, `zero` items included): each call reserves 8 bytes per slot of the callee's frame,
and `alloca` reserves its size (8-byte aligned). Running out is the fault `stack_overflow`.

## Data items

A `data ADDRESS = item, ...` line places its items one after another from ADDRESS. ADDRESS is an
unsigned integer (decimal or `0x` hex) from 0 to 2^64 - 1.

| Item | Bytes |
|---|---|
| `"..."` | the string's bytes, escapes decoded; `""` is no bytes |
| `iN INT` | the integer, little-endian, in N/8 bytes rounded up (`i1` takes one byte) |
| `iN @f` | the address of `@f`, little-endian in the same number of bytes |
| `zero COUNT` | COUNT bytes of value zero |

`zero COUNT`, precisely:

- `zero` is the lowercase word, recognised only where an item may start; it is not a type and not a
  reserved name elsewhere. COUNT follows it on the same line.
- COUNT is an unsigned integer from 0 to 2^64 - 1 = 18446744073709551615: decimal digits, or `0x`
  (lowercase x) followed by hex digits of either case; leading zeros are allowed. A minus sign (`-1`, also `-0`),
  a fraction, an exponent or a value above 2^64 - 1 is the read error `BadNumber`; a plus sign is not a character
  of the text form anywhere, so `+0` is `BadCharacter`. A missing COUNT, one
  that is not a number, or anything after it but `,` or the end of the line is `Unexpected`; so are `0X10`
  and a bare `0x`, which read as the number `0` followed by a word. `zero16`, without the space, is one word and
  reads as a bad type (`BadType`).
- `zero 0` is allowed and places no bytes, like `""`.
- A `zero` extent is static data like any other item: its bytes count towards the segment's length, the
  bounds and overlap checks, and `Module::static_end`, so the stack never uses them. Memory written as
  `zero N` and memory written as N `\0` bytes in a string are the same initial image with the same stack
  floor.
- The writer prints `zero` followed by COUNT in decimal and never merges or splits items, so reading and
  writing reproduce the items exactly.

The validator checks every segment: its items' lengths must add up to at most 2^64 - 1 bytes
(`DataTooLong`), `address + length` must not exceed the memory size (`DataOutOfBounds`, also when the
sum overflows), and no two segments may share a byte (`DataOverlap`; a segment of no bytes overlaps
nothing).

`bennett-front` writes every run of 16 or more zero bytes in an initializer as `zero N` and keeps shorter
runs inside the surrounding string (the reason is at `minZeroRun` in `front/src/lowering/Emit.cpp`).

## Annotated example

```
memory 64                                   ; 64 bytes; no data, so all of it is stack

func @main(i64 %n) -> i64 {                 ; one i64 parameter, one i64 result
entry:                                      ; the entry block takes no parameters
    %empty = icmp eq i64 %n, 0              ; the constant 0 is an i64, from the instruction
    br %empty, done(i64 0), loop(i64 0, i64 0)
loop(i64 %i, i64 %acc):                     ; block parameters, set by every branch here
    %acc.next = add i64 %acc, %i
    %i.next = add i64 %i, 1
    %again = icmp ult i64 %i.next, %n
    br %again, loop(%i.next, %acc.next), done(%acc.next)
done(i64 %sum):
    ret %sum
}
```

## Qubits in memory

A gate's qubit is a register qubit, `%q[3]`, or a bit of memory, `[%p:3]`: bit `3 % 8` of the byte at
`%p + 3 / 8`, so `[%p:BIT]` is bit BIT of the little-endian integer at `%p`, as `load` and `store` see it.
The address is an `i64` value or a constant (`[64:0]`); the bit is a decimal from 0 to 127; `[%p]` is
bit 0. One gate may mix them: `x [%p:1] ctrl %q[0], [16]`. A gate whose qubits are all qubits of named
registers (a slot, `%q[3]`) at literal positions below 2^32 is `bennett_ir::Inst::Gate`, as before; one with
a qubit in memory, a position given as an `i64` value, or a constant handle at any position (`x 1[0]`;
"Handles as integers") is `Inst::GateAt`, and the writer prints both in the same
form, so reading what it wrote gives the same instruction. A rotation by a run-time angle,
`rx|ry|rz|p(%a)`, is `Inst::RotateBy` with register and memory qubits alike. The validator reports a bit
from 128 (`MemoryBitOutOfRange`), the same address operand and bit twice in one gate
(`RepeatedMemoryQubit`; the same bit through different operands is the run-time fault `qubit_alias`),
and an address that is not an `i64`.

Ordinary code does not touch a byte that holds qubits: a `load`, `store`, `setjmp` or `longjmp` touching
one faults `qubit_memory_access`, inside an applied function too ([Qubits in memory](design/device.md#qubits-in-memory)).

Measuring all eight bits of a byte that holds qubits makes it ordinary memory again. A planned
instruction will drop the qubits in addressed bytes unexamined by partial trace, as `qfree`
does for registers.

## Handles as integers

Every successful allocation of a run, `qalloc N` and `qalloc i64` alike, is numbered: the `k`-th, counting
from 1, has the handle `k`, and no allocation of the run gets that number again, after its `qfree` too; 0 is
never a handle. `%h = qalloc i64 %w` takes its width at run time and gives the handle as an `i64`. It checks,
in this order, that `%w` is from 1 to 2^32 - 1 (else the fault `bad_width`, 20) and that the run has made
fewer than 2^64 - 1 allocations (else `out_of_handles`, 21).

A gate's target or control and `qfree` may name a register by an `i64` value holding its handle:
`x %h[3] ctrl %q[1], %h[%i]`, or by an `i64` constant handle: `x 1[3]` (a constant handle takes its
position in brackets, a constant or a value), `qfree 1`. A constant is read as a slot's value is, so a call
of the interface with constant operands is the one instruction, nothing prepared before it. A value that names no allocated register (released, never allocated, or 0) is
the fault `dangling_register` (9). A position may be an `i64` slot, `%r[%i]`, on a `qN` register or an
`i64` handle, and a literal position may be any integer from 0 to 2^64 - 1 (one from 2^32, past every
register's width, is held as an `i64` constant, `Place::Indexed`). A position at or past the register's width
is the fault `bad_range` (22): a run-time position, and a literal position on an `i64` handle, whose width
the validator cannot see (on a `qN` register the validator still reports a literal one, `QubitOutOfRange`).
A gate checks its target and then each control in order, the handle and then the position, and then that no
qubit is named twice (`qubit_alias`, 10); the first check that fails is the fault, before the gate acts. The
validator refuses two repetitions it can see in the text, and no other: the same `qN` register slot at the
same literal position (`RepeatedQubit`), and the same address operand at the same bit (`RepeatedMemoryQubit`).
Every other way of naming one qubit twice (through `i64` handles, run-time positions, two slots holding one
register, two addresses naming one byte) is the run-time `qubit_alias`.

`%w = qwidth %r` gives, as an `i64`, the width the allocation that made `%r` (a `qN` register, an `i64`
handle or an `i64` constant handle: `qwidth 1`) was given; a handle that names no register is `dangling_register`. It is a derived form: the program
could have kept the width it allocated with; it reads the handle table and does nothing to the qubits.
Inside an applied function it is a quantum instruction, `quantum_in_region` (8), like the other forms here.

Controls written in the instruction keep the device language's rule that a qubit appears once in a gate:
a control repeated is refused like the target among its controls, by the validator or at run time as above.
The handle interface's controls come as a list in memory (`docs/HANDLES.md`, 5.1 and 5.4), where a repeated
control means the same as once and only the target among the controls is `control_in_use` (`qubit_alias`):
that is the rule of `ctrl list(...)` ("Control lists"), not of written controls.

`measure` of a whole register, the register form of `apply` (`apply @f(...)`) and calls still take `qN`
registers. No instruction turns a `qN`
register into its integer or an integer into a `qN` register; both name registers by the one numbering, so a
program that counts its allocations knows the handle of each.

## Measuring a slice

`%d = measure i64 %r[LOW, BITS]` measures the slice of `BITS` qubits from position `LOW` (both `i64` values or
constants) of a `qN` register, an `i64` handle or an `i64` constant handle (`measure i64 1[0, 8]`), read least significant first and zero-extended to the
`i64` `%d` (`Inst::MeasureSlice`). The register stays allocated, and the measurement takes no handle. It
checks the handle (`dangling_register`) and then that `BITS` is from 1 to 64 and `LOW + BITS` at most the
width, computed without wrapping (`bad_range`), before anything changes; the validator checks only the
types, constants included. Inside an applied function it is `quantum_in_region` before either check. Its
meaning is the measurement of those qubits in the computational basis ([The model](design/model.md#the-model)). As
every measurement it ends reversal: a reversible run cannot step back over it.

## Gate kinds at run time

`gate(%k) qubit [ctrl ...]` applies the fixed gate whose code `%k` (an `i64` value or constant) holds, and
`rotate(%k, %a) qubit [ctrl ...]` the rotation whose code `%k` holds, by the angle whose binary64 bits `%a`
holds (an `i64` value, as for `rz(%a)`, or constant: `rotate(9, 4602678819172646912)` is `rx(0.5)`)
(`Inst::GateBy`). The codes are fixed numbers, the same in the C interface's header (`docs/HANDLES.md`, 5.1)
and the device (`bennett_ir::GATE_CODES`, `ROTATION_CODES`):

| Gate code | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|
| Gate | `x` | `y` | `z` | `h` | `s` | `sdg` | `t` | `tdg` |

| Rotation code | 9 | 10 | 11 | 12 |
|---|---|---|---|---|
| Rotation | `rx` | `ry` | `rz` | `p` |

Any other value of `%k`, a rotation code given to `gate` or a gate code given to `rotate` included, is the
fault `bad_gate` (23). The checks run in this order, the first that fails being the fault, before the gate
acts: the kind (`bad_gate`), for `rotate` the angle (`bad_angle`), then the qubits as for any gate (handle,
position, repetition; "Handles as integers"). Inside an applied function either form is `quantum_in_region`
(8) before any of these, as every quantum instruction. Each form means the gate with its definite kind
written out: `gate(4) %q[1]` is `h %q[1]`. The qubits are those of `GateAt`, in registers, by handles or in
memory; the controls are written in the instruction or read from memory ("Control lists").

## Control lists

`gate(%k) qubit ctrl list(%p, %n)` and `rotate(%k, %a) qubit ctrl list(%p, %n)` take their controls from
memory: `%n` entries of 16 bytes from the address `%p` (both `i64` values or constants), each the handle of a
register as a little-endian `u64` at offset 0 and a qubit position as a little-endian `u64` at offset 8 (the
C interface's control entry, `docs/HANDLES.md` 5.1; `bennett_ir::CONTROL_ENTRY_BYTES`, `Controls::List`). A
list is the only control of its instruction, and only `gate` and `rotate` take one. After the kind, the
angle and the target (handle, then position), the checks run in this order, the first that fails being the
fault, before the gate acts:

1. the `16 %n` bytes from `%p` are readable as ordinary memory: inside memory, the byte count computed as a
   mathematical integer, and none of them holding qubits (else `bad_argument`, 24); a list of no entry reads
   no byte, whatever `%p` is;
2. for each entry in list order, its handle names a register (`dangling_register`, 9) and its position is
   below the register's width (`bad_range`, 22);
3. the target is not among the controls (`qubit_alias`, 10, the interface's `control_in_use`).

A qubit listed twice is one control. Each form means the same gate with those definite controls written
out, each once. Undoing the gate does not read the list again: the gate journals the controls it read, and
undoing it applies the inverse gate under them, then turns any byte the gate made qubits back into ordinary
memory (the gate may have made a byte of its own list qubits).

## Applying to a block

`apply F budget B, fault R, image(P, S), fields(Q, M), ctrl list(C, N)` is the handle interface's `apply`,
every operand but `R` an `i64` value or constant, `R` a `qN` register, an `i64` handle or an `i64` constant
handle: `F` the address of an apply target (`faddr @f` of an `applied
func`), `B` the budget, `R` the fault register, `P`
and `S` the image's address and size in bytes, `Q` and `M` the field list's address and number of entries,
`C` and `N` the control list's. A field entry is 40 bytes of five little-endian `u64` values: the handle at
offset 0, the lowest qubit at 8, the number of qubits at 16, the byte offset in the block at 24, the direction
at 32 (1 in, 2 out; `bennett_ir::FIELD_ENTRY_BYTES`, `FIELD_IN`, `FIELD_OUT`). An apply target is a function
marked `applied func`, with one `i64` parameter, the block's address, and no result (else the validator's
`AppliedSignature`).

For each value of the in fields' qubits where every control is 1, the apply target runs for `B` steps on its
block: the image, with the in fields' values written into their bytes; then the out fields' bytes are XORed
into their qubits, or a fault code into the five low qubits of `R`. The checks, their order, the block's
placement and the meaning are in [`apply` to a block](design/device.md#apply-to-a-block). Inside an applied function it is
`quantum_in_region` before any check. The simulator evaluates it directly; the CLI's counter, OpenQASM writer
and `--apply-circuit` run the gate emitter's circuit for it.

## Registers are not integers

A register `%q` of type `qN` passed to a parameter of type `qN` passes the handle. Nowhere does a register stand
for an integer in ordinary code: a `call`, `call_indirect` or branch passing one to an `iN` parameter is a type
mismatch. Only `apply` reads its argument registers, for each definite value of them. `out` and `fault` may not
be among an `apply`'s arguments, nor be one register. A call can return a handle to its caller. Returning a register from the
selected entry ends the run successfully with no scalar host result. The CLI reports its declared width.

A register has from 1 to 2^32 - 1 qubits, as wide as a program needs: the simulator stores one wider than
64 qubits in several columns, and a register the host's memory cannot hold stops the run with the
simulator's `QubitStorage`, not a fault of the program; a run on an external device stores none. Two forms
read a whole register as an integer, so there its width is at most 128, the widest integer:

- `%d = measure %r` gives an `iN` of the register's width. A wider register is the validator's
  `MeasureTooWide`. To measure some of its qubits, measure slices of at most 64 of them
  (`measure i64 %r[LOW, BITS]`, "Measuring a slice").
- An `apply` argument register has the width of its `iN` parameter and `out` the width of the result, so a
  wider one is `RegionOperandTooWide`. For an argument, copy the qubits into a fresh register with
  controlled X gates (`x %c[i] ctrl %r[j]`),
  apply to it, undo the copy and `qfree` it. For the output, exchange the qubits with a fresh register (a
  swap: three controlled X per qubit), apply into it, exchange them back and `qfree` it, which is zero
  again: `apply` XORs into the qubits themselves, which a copy would not. The `fault` register has at
  least 5 qubits and may be of any width: the code goes into its low 5 bits.

Handles of any width pass through calls, block parameters and `ret` as before. To apply a function to
bits held at a memory address today, copy the bits into a register with controlled X gates, use
`apply`, then undo the copy. An argument form for bits at an address will expand into those steps
once C functions can take qubits through pointers.

Writes in an applied function are undone. Place calls that must share state inside one applied
function so they see each other's writes on its private copy of memory.

The gate compiler for `apply` covers a subset of integer instructions. It can use control
gates for qubit-dependent choices and loops with a proved pass count, or dispatch instructions
with a single clock for the rest of the apply. A `switch` needs a proved definite selector.
The counter uses the compiler automatically and the simulator accepts `--apply-circuit auto`.
See the [gate emitter](design/emitter.md#gate-emitter).

## Primitive addresses

`primitive func` defines a typed address entry containing one operation of the handle interface. A returning
entry has one instruction and returns its result, if any. It can contain `qalloc i64`, `qwidth`, `qfree`,
`measure i64` of a slice, a run-time gate or rotation with an indexed target and a control list, block
`apply`, or `effect`. A stopping entry has no result and contains only `exit`, `fault out_of_memory`,
or `fault bad_argument`.

A call to the entry substitutes the call operands and executes the operation in the caller's frame on that
step. The call names the result slot if it keeps the result. Indirect calls still check the signature first.
In a private run the operation gives the same fault as the direct instruction, even on the last available
step. A primitive address is distinct from an `applied func` address.

## Whole-run exit

`exit %status` or `exit i32 5` is a terminator. Its operand must be an integer; constants name their width
because the enclosing function need not return that type. When executed, its type must match the selected
entry function's result type exactly, otherwise the named fault is `exit_type_mismatch`. A void entry cannot
use `exit`. A successful exit has precisely the entry-return outcome, keeps output and memory, and is
journalled for reversal. Inside an applied function it always faults with `exit_in_region`, before checking
the entry type.

## Return addresses

`%r = retaddr N` has an `i64` result; `N` is a decimal constant up to 2^32 - 1. It gives the code address the
frame `N` levels below the current one returns to: `(f + 1) << 32 | p`, where `f` is the index of the caller's
function (so `f + 1` is its address) and `p` the position after the call in that function, counting from 0
every instruction and every terminator of its blocks in order (so `p` is at least 1). The outermost frame of the
run gives `0xFFFF_FFFF_0000_0000`, a level beyond it 0 ([Return addresses](design/device.md#return-addresses-__builtin_return_address)).

## Non-local jumps

`%r = setjmp %buf` has an `i32` result and an `i64` address; `longjmp %buf, %v` is a terminator with an `i64`
address and an `i32` value. `setjmp` writes 32 bytes at `%buf`, four little-endian 64-bit words: the frame's
depth from 0 (low 32 bits) and function index (high 32 bits); the `setjmp`'s block index (low) and instruction
index in the block (high); the frame's entry stack pointer; the stack pointer when `setjmp` ran. A record or
buffer outside memory is `out_of_bounds`; a record `longjmp` cannot match to a live frame and `setjmp` is
`bad_longjmp` ([Non-local jumps](design/device.md#non-local-jumps-setjmp-longjmp)). The value is passed as it is: C's rule that 0 becomes 1
is the front's.
