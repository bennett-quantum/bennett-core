//! Random device programs. A seed and a program number give the same text on every build and machine.

use std::fmt::Write;

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

/// Bytes of device memory; an access from here on is out of bounds.
const MEMORY: u32 = 4096;
/// The declared bytes programs load and store, also at addresses that depend on the input.
const TABLE: u32 = 512;
const TABLE_BYTES: u32 = 16;
/// Addresses of functions with one signature, for calls through a table.
const TARGETS: u32 = 800;
const TARGET_COUNT: u32 = 4;
/// The width of a parameter that is an address, with at least `POINTED` bytes there.
const POINTER: u32 = 64;
const POINTED: u32 = 2;
/// The image, field list and control list of an `apply` to a block.
const IMAGE: u32 = 1024;
const FIELDS: u32 = 1100;
const CONTROLS: u32 = 1400;
/// The most qubits a program puts into superposition: arguments, *in* fields and controls together.
pub const INPUT_QUBITS: u32 = 8;

/// The parameters and the result of a called function.
#[derive(Clone, PartialEq)]
struct Signature {
    params: Vec<u32>,
    result: u32,
}

/// How often each kind of statement is drawn, in percent. The rest is arithmetic.
#[derive(Clone, Copy)]
struct Flavour {
    call: u32,
    indirect: u32,
    memory: u32,
    branch: u32,
    switch: u32,
    repeat: u32,
}

/// A mixture, loops, choices without calls, one loop, and calls: the emitter has a construction for each.
const FLAVOURS: [Flavour; 5] = [
    Flavour { call: 12, indirect: 6, memory: 18, branch: 20, switch: 6, repeat: 16 },
    Flavour { call: 5, indirect: 2, memory: 14, branch: 10, switch: 3, repeat: 36 },
    Flavour { call: 0, indirect: 0, memory: 14, branch: 40, switch: 10, repeat: 4 },
    Flavour { call: 0, indirect: 0, memory: 12, branch: 0, switch: 0, repeat: 40 },
    Flavour { call: 26, indirect: 14, memory: 10, branch: 14, switch: 4, repeat: 8 },
];

struct Value {
    name: String,
    width: u32,
}

/// What a function does when it returns.
#[derive(Clone)]
enum Return {
    /// Give an integer of this width.
    Integer(u32),
    /// Store to the *out* fields, `(byte offset in the block, bits)`.
    Fields(Vec<(u32, u32)>),
}

/// One function while its text is written. A block is always open between statements.
struct Body<'a> {
    rng: &'a mut ChaCha8Rng,
    text: String,
    names: u32,
    values: Vec<Value>,
    /// The functions this one may call: `@g{index}`, all numbered above its own, so nothing recurses.
    callees: Vec<(usize, Signature)>,
    /// The signature of the functions in the table at [`TARGETS`], if this function may call through it.
    table: Option<Signature>,
    returns: Return,
    flavour: Flavour,
    /// Addresses of private bytes: `(pointer, bytes)` of each `alloca` and of the block.
    private: Vec<(String, u32)>,
    /// Statements left, which bounds the size of the text.
    fuel: u32,
}

/// The program with this number.
pub fn program(seed: u64, number: u64) -> String {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(number);
    if rng.random_range(0..100u32) < 6 {
        return modular_program(&mut rng);
    }
    let flavour = FLAVOURS[below(&mut rng, FLAVOURS.len())];
    let signatures: Vec<Signature> = (0..rng.random_range(1..=2u32))
        .map(|_| Signature {
            params: (0..rng.random_range(1..=2u32)).map(|_| pick(&mut rng, &[8, 8, 8, 8, 4, 3, 16, POINTER])).collect(),
            result: pick(&mut rng, &[8, 8, 8, 4, 1, 16]),
        })
        .collect();
    let count = if flavour.call == 0 { 0 } else { rng.random_range(1..=5u32) as usize };
    let callees: Vec<(usize, Signature)> =
        (1..=count).map(|index| (index, signatures[below(&mut rng, signatures.len())].clone())).collect();
    let bytes: Vec<String> =
        (0..TABLE_BYTES).map(|_| format!("i8 {}", pick(&mut rng, &[0, 0, 1, 2, 3, 5, 7, 9, 128, 200, 255]))).collect();
    let mut text = format!("memory {MEMORY}\ndata {TABLE} = {}\n", bytes.join(", "));
    if let Some((_, first)) = callees.first() {
        let same: Vec<usize> = callees.iter().filter(|(_, other)| other == first).map(|&(index, _)| index).collect();
        let entries: Vec<String> =
            (0..TARGET_COUNT).map(|_| format!("i64 @g{}", same[below(&mut rng, same.len())])).collect();
        let _ = writeln!(text, "data {TARGETS} = {}", entries.join(", "));
    }
    text += &if rng.random_range(0..5u32) < 3 {
        register_form(&mut rng, &callees, flavour)
    } else {
        block_form(&mut rng, &callees, flavour)
    };
    for (index, signature) in &callees {
        let later = callees.iter().filter(|(other, _)| other > index).cloned().collect();
        let mut body = Body::new(&mut rng, later, Return::Integer(signature.result), flavour);
        let mut params = Vec::new();
        for &width in &signature.params {
            let name = body.name();
            params.push(format!("i{width} {name}"));
            if width == POINTER {
                body.define(8, format_args!("load i8 {name}"));
                body.private.push((name, POINTED));
            } else {
                body.values.push(Value { name, width });
            }
        }
        let code = body.function(1, 1..=4);
        let _ = write!(text, "func @g{index}({}) -> i{} {{\n{code}}}\n", params.join(", "), signature.result);
    }
    text
}

/// `apply @f(registers and constants) -> %out, %fault`.
fn register_form(rng: &mut ChaCha8Rng, callees: &[(usize, Signature)], flavour: Flavour) -> String {
    let result = pick(rng, &[8, 8, 8, 4, 1, 12, 16]);
    let widths = split(rng, 3);
    let fault = pick(rng, &[5, 5, 5, 7]);
    let mut main = held_byte(rng);
    let mut args = Vec::new();
    let mut params = Vec::new();
    for (index, &width) in widths.iter().enumerate() {
        let _ = writeln!(main, "    %r{index} = qalloc {width}");
        for bit in 0..width {
            let _ = writeln!(main, "    h %r{index}[{bit}]");
        }
        args.push(format!("%r{index}"));
        params.push(width);
    }
    if rng.random_range(0..4u32) == 0 {
        args.push(format!("i8 {}", pick(rng, &[0, 1, 3, 5, 200])));
        params.push(8);
    }
    if rng.random_range(0..8u32) == 0 {
        args.push("%r0".to_owned());
        params.push(widths[0]);
    }
    let mut body = Body::new(rng, callees.to_vec(), Return::Integer(result), flavour);
    body.table = callees.first().map(|(_, signature)| signature.clone());
    let mut names = Vec::new();
    for width in params {
        let name = body.name();
        names.push(format!("i{width} {name}"));
        body.values.push(Value { name, width });
    }
    let code = body.function(2, 1..=5);
    format!(
        "func @main(i64 %budget) {{\nentry:\n{main}    %out = qalloc {result}\n    %fault = qalloc {fault}\n    \
         apply @f({}) -> %out, %fault budget %budget\n    ret\n}}\nfunc @f({}) -> i{result} {{\n{code}}}\n",
        args.join(", "),
        names.join(", ")
    )
}

/// `apply` to a block with *in* and *out* fields and a control list, the form C programs use.
fn block_form(rng: &mut ChaCha8Rng, callees: &[(usize, Signature)], flavour: Flavour) -> String {
    let widths = split(rng, 3);
    let controls = rng.random_range(0..=2u32).min(INPUT_QUBITS - widths.iter().sum::<u32>());
    let mut main = held_byte(rng);
    let mut words = Vec::new();
    let mut handle = 0;
    let mut offset = 0;
    let mut fields = Vec::new();
    for &width in &widths {
        handle += 1;
        // A field can be a slice of a wider register.
        let low = pick(rng, &[0, 0, 0, 2]);
        let _ = writeln!(main, "    %r{handle} = qalloc i64 {}", low + width);
        for bit in low..low + width {
            let _ = writeln!(main, "    h %r{handle}[{bit}]");
        }
        words.extend([handle, low, width, offset, 1]);
        fields.push((offset, width));
        offset += pick(rng, &[1, 1, 2, 4]).max(width.div_ceil(8));
    }
    let mut outs = Vec::new();
    for _ in 0..rng.random_range(1..=2u32) {
        handle += 1;
        let width = pick(rng, &[8, 8, 4, 1, 12, 16]);
        let _ = writeln!(main, "    %r{handle} = qalloc i64 {width}");
        words.extend([handle, 0, width, offset, 2]);
        outs.push((offset, width));
        offset += width.div_ceil(8) + pick(rng, &[0, 0, 1]);
    }
    let size = offset + pick(rng, &[0, 0, 3]);
    let mut list = Vec::new();
    if controls > 0 {
        handle += 1;
        let _ = writeln!(main, "    %r{handle} = qalloc i64 {controls}");
        for bit in 0..controls {
            let _ = writeln!(main, "    h %r{handle}[{bit}]");
            list.extend([handle, bit]);
        }
    }
    // A qubit of an in field may be a control as well.
    if rng.random_range(0..6u32) == 0 {
        list.extend([1, words[1]]);
    }
    let join = |values: &[u32], width: u32| {
        values.iter().map(|value| format!("i{width} {value}")).collect::<Vec<_>>().join(", ")
    };
    let image: Vec<u32> = (0..size).map(|_| pick(rng, &[0, 0, 1, 7, 90, 255])).collect();
    let mut data = format!("data {IMAGE} = {}\ndata {FIELDS} = {}\n", join(&image, 8), join(&words, 64));
    if !list.is_empty() {
        let _ = writeln!(data, "data {CONTROLS} = {}", join(&list, 64));
    }
    let entries = (fields.len() + outs.len(), list.len() / 2);
    let mut body = Body::new(rng, callees.to_vec(), Return::Fields(outs), flavour);
    body.table = callees.first().map(|(_, signature)| signature.clone());
    body.private.push(("%b".to_owned(), size));
    for (offset, width) in fields {
        let address = body.at("%b", offset);
        body.define(width, format_args!("load i{width} {address}"));
    }
    let code = body.function(2, 1..=5);
    format!(
        "{data}func @main(i64 %budget) {{\nentry:\n{main}    %fault = qalloc 5\n    %fa = faddr @f\n    \
         apply %fa budget %budget, fault %fault, image({IMAGE}, {size}), fields({FIELDS}, {}), \
         ctrl list({CONTROLS}, {})\n    ret\n}}\napplied func @f(i64 %b) {{\n{code}}}\n",
        entries.0, entries.1
    )
}

/// Now and then a byte of the table holds a qubit at the call: ordinary code that touches it faults.
fn held_byte(rng: &mut ChaCha8Rng) -> String {
    if rng.random_range(0..40u32) != 0 {
        return String::new();
    }
    format!("    x [{}:0]\n", TABLE + rng.random_range(0..TABLE_BYTES))
}

/// Modular exponentiation of a constant by the input, for which the emitter has an in-place construction. Most
/// draws are cases where that circuit is the cheaper one: some passes, an update under a condition, a start that is
/// not 0. Six passes fit in the steps of a measuring run.
fn modular_program(rng: &mut ChaCha8Rng) -> String {
    let bits = pick(rng, &[2, 3, 4, 5, 5, 6, 6, 6]);
    let [width, modulus] = [[8, 15], [8, 13], [8, 13], [8, 9], [8, 9], [16, 21], [16, 35], [8, 21]][below(rng, 8)];
    let base = pick(rng, &[2, 4, 7, 8, 11, 11]);
    let start = pick(rng, &[1, 1, 1, 1, 2, 2, 0]);
    let step = |target: &str, left: &str, right: &str| {
        format!("    %{target}w = mul i{width} {left}, {right}\n    %{target} = urem i{width} %{target}w, {modulus}\n")
    };
    let update = step("reduced", "%old", "%base");
    let square = step("factor", "%base", "%base");
    let body = match rng.random_range(0..7u32) {
        0 => format!("{update}    br latch(%reduced)\n"),
        1..=3 => format!(
            "    %low = trunc i{bits} %x to i1\n    br %low, update, latch(%old)\nupdate:\n{update}    br latch(%reduced)\n"
        ),
        _ => format!(
            "    %low = trunc i{bits} %x to i1\n    br %low, latch(%old), update\nupdate:\n{update}    br latch(%reduced)\n"
        ),
    };
    let first = format!("i{width} {start}, i{width} {base}, %exponent");
    let head = format!("head(i{width} %old, i{width} %base, i{bits} %x):\n");
    let latch = format!("latch(i{width} %current):\n    %next = lshr i{bits} %x, 1\n{square}");
    let code = if rng.random_range(0..2u32) == 0 {
        format!(
            "    %empty = icmp eq i{bits} %exponent, 0\n    br %empty, finish(i{width} {start}), head({first})\n{head}{body}\
             {latch}    %last = icmp ult i{bits} %x, 2\n    br %last, finish(%current), head(%current, %factor, %next)\n"
        )
    } else {
        format!(
            "    br head({first})\n{head}    %empty = icmp eq i{bits} %x, 0\n    br %empty, finish(%old), pass\npass:\n\
             {body}{latch}    br head(%current, %factor, %next)\n"
        )
    };
    let hadamards: String = (0..bits).map(|bit| format!("    h %r[{bit}]\n")).collect();
    format!(
        "memory {MEMORY}\nfunc @main(i64 %budget) {{\nentry:\n    %r = qalloc {bits}\n{hadamards}    \
         %out = qalloc {width}\n    %fault = qalloc 5\n    apply @f(%r) -> %out, %fault budget %budget\n    ret\n}}\n\
         func @f(i{bits} %exponent) -> i{width} {{\nentry:\n{code}finish(i{width} %residue):\n    ret %residue\n}}\n"
    )
}

/// Widths of one to `most` inputs, together at most [`INPUT_QUBITS`] and seldom under three.
fn split(rng: &mut ChaCha8Rng, most: u32) -> Vec<u32> {
    let mut left = pick(rng, &[2, 3, 4, 5, 5, 6, 6, 7, INPUT_QUBITS, INPUT_QUBITS]);
    let mut widths = Vec::new();
    while left > 0 {
        let width = if widths.len() as u32 + 1 == most { left } else { rng.random_range(1..=left) };
        widths.push(width);
        left -= width;
    }
    widths
}

fn pick(rng: &mut ChaCha8Rng, choices: &[u32]) -> u32 {
    choices[below(rng, choices.len())]
}

/// An index below `len`, drawn as a `u32` so that the host's word size does not matter.
fn below(rng: &mut ChaCha8Rng, len: usize) -> usize {
    rng.random_range(0..len as u32) as usize
}

impl<'a> Body<'a> {
    fn new(rng: &'a mut ChaCha8Rng, callees: Vec<(usize, Signature)>, returns: Return, flavour: Flavour) -> Self {
        Self {
            rng,
            text: String::new(),
            names: 0,
            values: Vec::new(),
            callees,
            table: None,
            returns,
            flavour,
            private: Vec::new(),
            fuel: 14,
        }
    }

    /// The blocks of the function: statements nested `depth` deep, then a return.
    fn function(mut self, depth: u32, statements: std::ops::RangeInclusive<u32>) -> String {
        if self.chance(15) {
            let bytes = pick(self.rng, &[4, 8]);
            let pointer = self.define_hidden(format_args!("alloca {bytes}"));
            self.private.push((pointer, bytes));
        }
        if self.chance(60) {
            self.spread();
        }
        // Most functions choose or loop at once, so that inputs part early.
        let loops_only = self.flavour.branch == 0 && self.flavour.repeat > 0;
        if loops_only || self.chance(60) {
            self.control(depth);
        }
        // The construction for a single loop needs a function that does little else.
        if loops_only && self.chance(70) {
            self.flavour.repeat = 0;
        }
        let count = self.rng.random_range(statements);
        self.statements(depth, count);
        self.give_back();
        format!("entry:\n{}", self.text)
    }

    fn name(&mut self) -> String {
        self.names += 1;
        format!("%v{}", self.names)
    }

    fn chance(&mut self, percent: u32) -> bool {
        self.rng.random_range(0..100u32) < percent
    }

    fn line(&mut self, line: std::fmt::Arguments<'_>) {
        let _ = writeln!(self.text, "    {line}");
    }

    /// A new name for `right`, not offered to later statements.
    fn define_hidden(&mut self, right: std::fmt::Arguments<'_>) -> String {
        let name = self.name();
        self.line(format_args!("{name} = {right}"));
        name
    }

    /// A new name for `right`, which later statements may use.
    fn define(&mut self, width: u32, right: std::fmt::Arguments<'_>) -> String {
        let name = self.define_hidden(right);
        self.values.push(Value { name: name.clone(), width });
        name
    }

    /// Any value in scope, later ones more often.
    fn any(&mut self) -> (String, u32) {
        let count = self.values.len();
        let mut index = below(self.rng, count).max(below(self.rng, count));
        // Conditions are many and carry little: mostly draw again, among the inputs too.
        if self.values[index].width == 1 && self.chance(75) {
            index = below(self.rng, count);
        }
        (self.values[index].name.clone(), self.values[index].width)
    }

    fn constant(&mut self, width: u32) -> String {
        let value = pick(self.rng, &[0, 1, 1, 2, 3, 4, 5, 7, 8, 15, 77, 128, 170, 255]);
        (u128::from(value) & ((1u128 << width) - 1)).to_string()
    }

    /// A value of this width that is not a literal, through a cast if the one drawn has another width.
    fn varying(&mut self, width: u32) -> String {
        let same: Vec<String> =
            self.values.iter().filter(|value| value.width == width).map(|value| value.name.clone()).collect();
        if !same.is_empty() && self.chance(85) {
            let index = below(self.rng, same.len()).max(below(self.rng, same.len()));
            return same[index].clone();
        }
        let (name, from) = self.any();
        self.cast(&name, from, width)
    }

    fn cast(&mut self, name: &str, from: u32, width: u32) -> String {
        match from.cmp(&width) {
            std::cmp::Ordering::Equal => name.to_owned(),
            std::cmp::Ordering::Greater => self.define(width, format_args!("trunc i{from} {name} to i{width}")),
            std::cmp::Ordering::Less => {
                let cast = if self.chance(75) { "zext" } else { "sext" };
                self.define(width, format_args!("{cast} i{from} {name} to i{width}"))
            }
        }
    }

    /// The newest value that is not a condition, so that what was just computed goes on into the result.
    fn latest(&mut self, width: u32) -> String {
        let newest =
            self.values.iter().rev().find(|value| value.width > 1).map(|value| (value.name.clone(), value.width));
        match newest {
            Some((name, from)) if self.chance(75) => self.cast(&name, from, width),
            _ => self.varying(width),
        }
    }

    /// Values over the whole range of a byte: the inputs are narrow, and small numbers reach few cases.
    fn spread(&mut self) {
        for _ in 0..self.rng.random_range(1..=2u32) {
            let value = self.varying(8);
            let factor = pick(self.rng, &[37, 85, 171, 205]);
            let value = self.define_hidden(format_args!("mul i8 {value}, {factor}"));
            let offset = pick(self.rng, &[0, 1, 90, 128, 200]);
            self.define(8, format_args!("add i8 {value}, {offset}"));
        }
    }

    /// An operand of this width: usually a value, sometimes a literal.
    fn operand(&mut self, width: u32) -> String {
        if self.chance(28) { self.constant(width) } else { self.varying(width) }
    }

    /// An operand to combine with `left`, itself only now and then.
    fn other(&mut self, width: u32, left: &str) -> String {
        let operand = self.operand(width);
        if operand == left && self.chance(85) { self.constant(width) } else { operand }
    }

    /// An operand that names its type, as argument lists write it.
    fn typed(&mut self, width: u32) -> String {
        let operand = self.operand(width);
        if operand.starts_with('%') { operand } else { format!("i{width} {operand}") }
    }

    fn condition(&mut self) -> String {
        let (name, width) = self.any();
        if width == 1 && self.chance(70) {
            return name;
        }
        let relation = ["eq", "ne", "ult", "ugt", "ule", "uge", "slt", "sge"][below(self.rng, 8)];
        let right = if self.chance(60) { self.constant(width) } else { self.other(width, &name) };
        self.define(1, format_args!("icmp {relation} i{width} {name}, {right}"))
    }

    fn label(&mut self) -> String {
        self.names += 1;
        format!("b{}", self.names)
    }

    fn open(&mut self, label: &str, params: &[(&str, u32)]) {
        let params: Vec<String> = params.iter().map(|(name, width)| format!("i{width} {name}")).collect();
        let _ = if params.is_empty() {
            writeln!(self.text, "{label}:")
        } else {
            writeln!(self.text, "{label}({}):", params.join(", "))
        };
    }

    /// Several values in one, so that a wrong one shows.
    fn combined(&mut self, width: u32) -> String {
        let mut value = self.latest(width);
        for _ in 0..self.rng.random_range(0..=2u32) {
            let more = self.varying(width);
            if more != value {
                let operation = ["xor", "xor", "add"][below(self.rng, 3)];
                value = self.define_hidden(format_args!("{operation} i{width} {value}, {more}"));
            }
        }
        value
    }

    /// End the open block with a return.
    fn give_back(&mut self) {
        match self.returns.clone() {
            Return::Integer(width) => {
                let value = if self.chance(5) { self.constant(width) } else { self.combined(width) };
                self.line(format_args!("ret {value}"));
            }
            Return::Fields(fields) => {
                for (offset, width) in fields {
                    if self.chance(90) {
                        let value = self.combined(width);
                        let address = self.at("%b", offset);
                        self.line(format_args!("store i{width} {value}, {address}"));
                    }
                }
                self.line(format_args!("ret"));
            }
        }
    }

    /// End the open block without going on: a return, or now and then a named fault.
    fn stop(&mut self) {
        match self.rng.random_range(0..24u32) {
            0..12 => self.give_back(),
            12..16 => self.line(format_args!("fault unreachable")),
            16 => self.line(format_args!("fault out_of_memory")),
            17 => {
                self.line(format_args!("effect 65"));
                self.give_back();
            }
            18 => {
                self.define_hidden(format_args!("alloca {MEMORY}"));
                self.give_back();
            }
            19 => {
                self.line(format_args!("stackrestore 8"));
                self.give_back();
            }
            20 => self.line(format_args!("exit i8 3")),
            _ => {
                let width = pick(self.rng, &[8, 16]);
                let address = MEMORY - pick(self.rng, &[0, 1]) * (width / 8 - 1);
                self.define(width, format_args!("load i{width} {address}"));
                self.give_back();
            }
        }
    }

    fn statements(&mut self, depth: u32, count: u32) {
        for _ in 0..count {
            if self.fuel == 0 {
                return;
            }
            self.fuel -= 1;
            let Flavour { call, indirect, memory, branch, switch, repeat } = self.flavour;
            let control = branch + switch + repeat;
            let mut draw = self.rng.random_range(0..100u32);
            // Whether the draw falls into the next part of the scale, `share` long.
            let mut falls = |share: u32| {
                let hit = draw < share;
                draw = if hit { u32::MAX } else { draw - share.min(draw) };
                hit
            };
            let (call, indirect, memory, control) = (falls(call), falls(indirect), falls(memory), falls(control));
            if call && !self.callees.is_empty() {
                self.call();
            } else if indirect && !self.callees.is_empty() {
                self.call_indirect();
            } else if memory {
                self.memory();
            } else if control && depth > 0 {
                self.control(depth);
            } else {
                self.arithmetic();
            }
        }
    }

    /// A choice or a loop, as often as the flavour has it.
    fn control(&mut self, depth: u32) {
        let Flavour { branch, switch, repeat, .. } = self.flavour;
        if branch + switch + repeat == 0 {
            return self.arithmetic();
        }
        let draw = self.rng.random_range(0..branch + switch + repeat);
        if draw < branch {
            self.branch(depth - 1);
        } else if draw < branch + switch {
            self.switch(depth - 1);
        } else {
            self.repeat(depth - 1);
        }
    }

    fn arithmetic(&mut self) {
        let width = pick(self.rng, &[8, 8, 8, 8, 8, 8, 4, 4, 3, 16, 12, 1, 32, 64]);
        let left = if self.chance(45) { self.latest(width) } else { self.varying(width) };
        // Products and quotients of wide words would be most of the gates.
        match self.rng.random_range(0..if width > 16 { 54 } else { 100u32 }) {
            0..54 => {
                let operation = ["add", "sub", "and", "or", "xor", "add"][below(self.rng, 6)];
                let right = self.other(width, &left);
                self.define(width, format_args!("{operation} i{width} {left}, {right}"));
            }
            54..62 => {
                let right = self.other(width, &left);
                self.define(width, format_args!("mul i{width} {left}, {right}"));
            }
            62..76 => {
                let operation = ["shl", "lshr", "ashr"][below(self.rng, 3)];
                let right = if self.chance(35) {
                    self.rng.random_range(0..width).to_string()
                } else {
                    self.other(width, &left)
                };
                self.define(width, format_args!("{operation} i{width} {left}, {right}"));
            }
            76..86 => {
                let operation = ["udiv", "urem", "sdiv", "srem"][below(self.rng, 4)];
                let right = self.other(width, &left);
                self.define(width, format_args!("{operation} i{width} {left}, {right}"));
            }
            _ => {
                let condition = self.condition();
                let right = self.other(width, &left);
                self.define(width, format_args!("select i{width} {condition}, {left}, {right}"));
            }
        }
    }

    fn arguments(&mut self, signature: &Signature) -> String {
        let args: Vec<String> = signature
            .params
            .iter()
            .map(|&width| if width == POINTER { self.pointer() } else { self.typed(width) })
            .collect();
        args.join(", ")
    }

    /// An address to pass: in the table, perhaps depending on the input, or in private bytes.
    fn pointer(&mut self) -> String {
        if !self.private.is_empty() && self.chance(40) {
            let (pointer, size) = self.private[below(self.rng, self.private.len())].clone();
            if size >= POINTED {
                let offset = self.rng.random_range(0..=size - POINTED);
                return self.at(&pointer, offset);
            }
        }
        if self.chance(50) { self.table_address(POINTED) } else { format!("i64 {TABLE}") }
    }

    fn call(&mut self) {
        let (index, signature) = self.callees[below(self.rng, self.callees.len())].clone();
        let args = self.arguments(&signature);
        self.define(signature.result, format_args!("call @g{index}({args})"));
    }

    /// A call through one of two addresses, now and then through an address of no function, or through the
    /// table of functions at an index from the input.
    fn call_indirect(&mut self) {
        if let Some(signature) = self.table.clone()
            && self.chance(40)
        {
            let index = self.varying(8);
            let index = self.define_hidden(format_args!("and i8 {index}, {}", TARGET_COUNT - 1));
            let index = self.define_hidden(format_args!("zext i8 {index} to i64"));
            let index = self.define_hidden(format_args!("shl i64 {index}, 3"));
            let address = self.define_hidden(format_args!("add i64 {index}, {TARGETS}"));
            let target = self.define_hidden(format_args!("load i64 {address}"));
            self.call_through(&target, &signature);
            return;
        }
        let (first, signature) = self.callees[below(self.rng, self.callees.len())].clone();
        let same: Vec<usize> =
            self.callees.iter().filter(|(_, other)| *other == signature).map(|&(index, _)| index).collect();
        let second = same[below(self.rng, same.len())];
        let condition = self.condition();
        let first = self.define_hidden(format_args!("faddr @g{first}"));
        let second = if self.chance(8) { "0".to_owned() } else { self.define_hidden(format_args!("faddr @g{second}")) };
        let target = self.define_hidden(format_args!("select i64 {condition}, {first}, {second}"));
        self.call_through(&target, &signature);
    }

    fn call_through(&mut self, target: &str, signature: &Signature) {
        let params: Vec<String> = signature.params.iter().map(|width| format!("i{width}")).collect();
        let args = self.arguments(signature);
        self.define(
            signature.result,
            format_args!("call_indirect fn({}) -> i{} {target}({args})", params.join(", "), signature.result),
        );
    }

    /// The address `offset` bytes past `pointer`.
    fn at(&mut self, pointer: &str, offset: u32) -> String {
        if offset == 0 { pointer.to_owned() } else { self.define_hidden(format_args!("add i64 {pointer}, {offset}")) }
    }

    /// Loads and stores of one to four bytes in the table, an `alloca` or the block, which may overlap.
    fn memory(&mut self) {
        if self.chance(12) {
            return self.scoped_stack();
        }
        for _ in 0..self.rng.random_range(1..=2u32) {
            let width = pick(self.rng, &[8, 8, 8, 8, 16, 16, 4, 12, 32]);
            let bytes = width.div_ceil(8);
            let address = if !self.private.is_empty() && self.chance(50) {
                let (pointer, size) = self.private[below(self.rng, self.private.len())].clone();
                if bytes > size {
                    continue;
                }
                let offset = self.rng.random_range(0..=size - bytes);
                self.at(&pointer, offset)
            } else if self.chance(45) {
                (TABLE + self.rng.random_range(0..=TABLE_BYTES - bytes)).to_string()
            } else {
                self.table_address(bytes)
            };
            if self.chance(50) {
                let value = if self.chance(60) { self.latest(width) } else { self.operand(width) };
                self.line(format_args!("store i{width} {value}, {address}"));
            } else {
                self.define(width, format_args!("load i{width} {address}"));
            }
        }
    }

    /// Stack bytes taken, used and given back, as a variable-length array in a loop does.
    fn scoped_stack(&mut self) {
        let saved = self.define_hidden(format_args!("stacksave"));
        let bytes = pick(self.rng, &[1, 4, 16]);
        let pointer = self.define_hidden(format_args!("alloca {bytes}"));
        let value = self.varying(8);
        self.line(format_args!("store i8 {value}, {pointer}"));
        self.define(8, format_args!("load i8 {pointer}"));
        self.line(format_args!("stackrestore {saved}"));
    }

    /// An address in the table that depends on a value: masked and scaled, or one of two.
    fn table_address(&mut self, bytes: u32) -> String {
        if self.chance(25) {
            let condition = self.condition();
            // One of the two can lie outside memory: a fault on the inputs that take it.
            if self.chance(15) {
                let first = TABLE + self.rng.random_range(0..=TABLE_BYTES - bytes);
                return self.define_hidden(format_args!("select i64 {condition}, {first}, {MEMORY}"));
            }
            let [first, second] = [0; 2].map(|_: u32| TABLE + self.rng.random_range(0..=TABLE_BYTES - bytes));
            return self.define_hidden(format_args!("select i64 {condition}, {first}, {second}"));
        }
        let value = self.varying(8);
        let mask = pick(self.rng, &[1, 3, 3, 7]);
        let masked = self.define_hidden(format_args!("and i8 {value}, {mask}"));
        let mut index = self.define_hidden(format_args!("zext i8 {masked} to i64"));
        let mut reach = mask + bytes;
        if self.chance(35) && mask * 2 + bytes <= TABLE_BYTES {
            index = self.define_hidden(format_args!("shl i64 {index}, 1"));
            reach = mask * 2 + bytes;
        }
        let base = TABLE + self.rng.random_range(0..=TABLE_BYTES - reach);
        self.define_hidden(format_args!("add i64 {index}, {base}"))
    }

    /// The statements of one arm, whose values end with it. Gives the arguments for the join.
    fn arm(&mut self, depth: u32, params: &[u32]) -> String {
        let (values, private) = (self.values.len(), self.private.len());
        let count = self.rng.random_range(0..=3u32);
        self.statements(depth, count);
        let args: Vec<String> = params
            .iter()
            .map(
                |&width| {
                    if self.chance(12) { format!("i{width} {}", self.constant(width)) } else { self.latest(width) }
                },
            )
            .collect();
        self.values.truncate(values);
        self.private.truncate(private);
        args.join(", ")
    }

    /// An arm that ends the function.
    fn stopping_arm(&mut self, depth: u32) {
        let values = self.values.len();
        let count = self.rng.random_range(0..=2u32);
        self.statements(depth, count);
        self.stop();
        self.values.truncate(values);
    }

    fn join(&mut self, label: &str, params: &[u32]) {
        let params: Vec<(String, u32)> = params.iter().map(|&width| (self.name(), width)).collect();
        let named: Vec<(&str, u32)> = params.iter().map(|(name, width)| (name.as_str(), *width)).collect();
        self.open(label, &named);
        self.values.extend(params.into_iter().map(|(name, width)| Value { name, width }));
    }

    fn join_params(&mut self) -> Vec<u32> {
        (0..self.rng.random_range(1..=2u32)).map(|_| pick(self.rng, &[8, 8, 4, 16])).collect()
    }

    fn branch(&mut self, depth: u32) {
        let condition = self.condition();
        let [yes, no, join] = [0; 3].map(|_: u32| self.label());
        let params = self.join_params();
        self.line(format_args!("br {condition}, {yes}, {no}"));
        self.open(&yes, &[]);
        if self.chance(22) {
            self.stopping_arm(depth);
        } else {
            let args = self.arm(depth, &params);
            self.line(format_args!("br {join}({args})"));
        }
        self.open(&no, &[]);
        let args = self.arm(depth, &params);
        self.line(format_args!("br {join}({args})"));
        self.join(&join, &params);
    }

    fn switch(&mut self, depth: u32) {
        let width = pick(self.rng, &[2, 3, 4, 8]);
        let selector = self.varying(width);
        let params = self.join_params();
        let join = self.label();
        let labels: Vec<String> = (0..self.rng.random_range(2..=4u32)).map(|_| self.label()).collect();
        let mut cases = String::new();
        let mut used = Vec::new();
        for _ in 0..self.rng.random_range(1..=4u32) {
            let case = self.rng.random_range(0..1u32 << width.min(3));
            if !used.contains(&case) {
                used.push(case);
                let _ = write!(cases, "{case}: {}, ", labels[below(self.rng, labels.len())]);
            }
        }
        self.line(format_args!("switch i{width} {selector}, {cases}default: {}", labels[0]));
        for (index, label) in labels.iter().enumerate() {
            self.open(label, &[]);
            // The first arm always joins, so that the statements after the switch can be reached.
            if index > 0 && self.chance(20) {
                self.stopping_arm(depth);
            } else {
                let args = self.arm(depth, &params);
                self.line(format_args!("br {join}({args})"));
            }
        }
        self.join(&join, &params);
    }

    /// The number of passes of a loop, small or from the input, and whether it is at most 7.
    fn limit(&mut self, width: u32) -> (String, bool) {
        match self.rng.random_range(0..10u32) {
            0..3 => (self.rng.random_range(1..=3u32).to_string(), true),
            3..9 => {
                let value = self.varying(width);
                let mask = pick(self.rng, &[1, 3, 3, 7]);
                (self.define(width, format_args!("and i{width} {value}, {mask}")), true)
            }
            _ => (self.varying(width), false),
        }
    }

    /// The table's element at the loop's counter, which is below 7: an array read or written pass by pass.
    fn scan(&mut self, counter: &str, width: u32) {
        let mut index = self.define_hidden(format_args!("zext i{width} {counter} to i64"));
        let wide = self.chance(40);
        if wide {
            index = self.define_hidden(format_args!("shl i64 {index}, 1"));
        }
        let element = if wide { 16 } else { 8 };
        let address = self.define_hidden(format_args!("add i64 {index}, {TABLE}"));
        if self.chance(65) {
            self.define(element, format_args!("load i{element} {address}"));
        } else {
            let value = self.operand(element);
            self.line(format_args!("store i{element} {value}, {address}"));
        }
    }

    fn repeat(&mut self, depth: u32) {
        let width = pick(self.rng, &[8, 8, 4]);
        let carried = pick(self.rng, &[8, 8, 4, 16]);
        let [head, body, done] = [0; 3].map(|_: u32| self.label());
        let [counter, value] = [0; 2].map(|_: u32| self.name());
        let start = self.typed(carried);
        match self.rng.random_range(0..10u32) {
            // Test before the pass: a counter against a limit, or a word shifted until it is zero.
            kind @ 0..7 => {
                let shifts = kind == 0;
                let (limit, short) = if shifts { ("0".to_owned(), false) } else { self.limit(width) };
                let first = if shifts { self.varying(width) } else { format!("i{width} 0") };
                self.line(format_args!("br {head}({first}, {start})"));
                self.open(&head, &[(&counter, width), (&value, carried)]);
                let values = self.values.len();
                self.values.push(Value { name: counter.clone(), width });
                self.values.push(Value { name: value, width: carried });
                let relation = if shifts { "eq" } else { "uge" };
                let end = self.define_hidden(format_args!("icmp {relation} i{width} {counter}, {limit}"));
                self.line(format_args!("br {end}, {done}, {body}"));
                self.open(&body, &[]);
                if short && self.chance(35) {
                    self.scan(&counter, width);
                }
                let next = self.arm(depth, &[carried]);
                if self.chance(18) {
                    let leave = self.condition();
                    let on = self.label();
                    self.line(format_args!("br {leave}, {done}, {on}"));
                    self.open(&on, &[]);
                }
                self.values.truncate(values + 2);
                let operation = if shifts { "lshr" } else { "add" };
                let counter = self.define_hidden(format_args!("{operation} i{width} {counter}, 1"));
                self.line(format_args!("br {head}({counter}, {next})"));
                self.open(&done, &[]);
            }
            // Test after the pass, counting down.
            _ => {
                let (limit, _) = self.limit(width);
                let first = if limit.starts_with('%') { limit } else { format!("i{width} {limit}") };
                self.line(format_args!("br {body}({first}, {start})"));
                self.open(&body, &[(&counter, width), (&value, carried)]);
                let values = self.values.len();
                self.values.push(Value { name: counter.clone(), width });
                self.values.push(Value { name: value, width: carried });
                let next = self.arm(depth, &[carried]);
                let left = self.define_hidden(format_args!("sub i{width} {counter}, 1"));
                let more = self.define_hidden(format_args!("icmp sgt i{width} {left}, 0"));
                self.line(format_args!("br {more}, {body}({left}, {next}), {done}({next})"));
                self.values.truncate(values);
                self.join(&done, &[carried]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use rand::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    use super::{Body, FLAVOURS, Return, Value, modular_program, program, split};
    use crate::check::{Status, budgets, check};

    #[test]
    fn a_program_depends_on_its_seed_and_number_alone() {
        let forward: Vec<String> = (0..50).map(|number| program(3, number)).collect();
        for number in (0..50).rev() {
            assert_eq!(program(3, number), forward[number as usize]);
        }
        assert!((0..50).all(|number| program(4, number) != forward[number as usize]));
        assert!(forward.windows(2).all(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn every_program_loads_and_all_of_the_language_named_in_the_note_occurs() {
        let texts: Vec<String> = (0..800).map(|number| program(5, number)).collect();
        for (number, text) in texts.iter().enumerate() {
            if let Err(error) = bennett_ir::load(text) {
                panic!("number {number}: {error}\n{text}");
            }
        }
        let all = [
            "= call @g",
            "call_indirect",
            "switch",
            "select",
            "mul",
            "udiv",
            "urem",
            "sdiv",
            "srem",
            "shl",
            "lshr",
            "ashr",
            "zext",
            "sext",
            "trunc",
            "= load i16",
            "= load i12",
            "store i32",
            "store i4",
            "= alloca 8",
            "fault unreachable",
            "effect",
            "exit",
            "stackrestore 8",
            "stacksave",
            "x [",
            "apply @f",
            "apply %fa",
            "ctrl list(1400, 0)",
            "ctrl list(1400, 1)",
            "ctrl list(1400, 2)",
            "data 800",
            "= load i64",
            "i64 %v",
            "latch",
        ];
        for word in all {
            assert!(texts.iter().any(|text| text.contains(word)), "no program has `{word}`");
        }
    }

    /// A generator that stops drawing a construction leaves its errors unseen, with every run still green.
    #[test]
    fn every_construction_wins_somewhere_and_no_program_is_refused() {
        let mut wins = BTreeMap::new();
        let mut cut = [0; 3];
        // The numbers after the first few are the first of seed 1 at which the rarer constructions win. After a change
        // of the generator, take new ones from the file of `run --seed 1 --out`; if there are none, it is a worse one.
        for number in (0..6).chain([40, 52, 180]) {
            let module = bennett_ir::load(&program(1, number)).expect("a program");
            for budget in budgets(&module, number).expect("budgets") {
                let checked = check(&module, budget).expect("checked");
                cut.iter_mut().zip(checked.ends).for_each(|(total, ends)| *total += ends);
                let Status::Right(_, construction) = checked.rows[0].status else { panic!("{:?}", checked.rows[0]) };
                let text = construction.to_string();
                *wins.entry(text.split(" (").next().expect("a name").to_owned()).or_insert(0) += 1;
            }
        }
        for name in
            ["definite control", "control gates", "saved decisions", "in-place modular multiplication", "step machine"]
        {
            assert!(wins.contains_key(name), "{name} not in {wins:?}");
        }
        // Results, budgets that end inputs and other faults each have a good share.
        let all: usize = cut.iter().sum();
        assert!(cut.iter().all(|&part| part * 50 > all), "{cut:?}");
    }

    /// The texts one kind of statement gives in 300 draws, after a value of 8 and one of 3 bits.
    fn drawn(statement: impl Fn(&mut Body<'_>)) -> Vec<String> {
        let one = |number| {
            let mut rng = ChaCha8Rng::seed_from_u64(9);
            rng.set_stream(number);
            let mut body = Body::new(&mut rng, Vec::new(), Return::Integer(8), FLAVOURS[2]);
            body.values = [("%a", 8), ("%b", 3)].map(|(name, width)| Value { name: name.to_owned(), width }).into();
            statement(&mut body);
            body.text
        };
        (0..300).map(one).collect()
    }

    /// Each kind of statement has all its forms, in at least 1 of 100 draws. A form that is no longer drawn hides the
    /// errors of its circuits, and a run says nothing of it.
    #[test]
    fn each_kind_of_statement_is_drawn_in_all_its_forms() {
        let has = |texts: &[String], forms: &[&[&str]]| {
            for form in forms {
                let count = texts.iter().filter(|text| form.iter().all(|word| text.contains(word))).count();
                assert!(count >= 3, "{count} of 300 with {form:?}, as in\n{}", texts[0]);
            }
        };
        has(&drawn(|body| body.branch(0)), &[&["br %"], &["br %", "    br b4("], &["fault unreachable"]]);
        has(&drawn(|body| body.switch(0)), &[&["switch i8", "0: "], &["switch i3", "1: "], &["2: "], &["3: "]]);
        has(
            &drawn(|body| body.repeat(0)),
            &[&["icmp uge", "add i"], &["icmp eq", "lshr"], &["icmp sgt", "sub i"], &["zext i8", "i64 %"]],
        );
        has(
            &drawn(|body| body.scan("%a", 8)),
            &[&["load i8"], &["load i16", "shl i64"], &["store i8"], &["store i16"]],
        );
        has(&drawn(|body| body.spread()), &[&["mul i8", "add i8"]]);
        has(
            &drawn(|body| body.stop()),
            &[
                &["fault unreachable"],
                &["fault out_of_memory"],
                &["effect 65"],
                &["alloca 4096"],
                &["stackrestore 8"],
                &["exit i8 3"],
                &["load i16"],
                &["load i8"],
            ],
        );
        let plain =
            drawn(|body| body.stop()).iter().filter(|text| text.contains("ret ") && !text.contains("= load")).count();
        assert!(plain > 100, "{plain} of 300 only return");
        has(
            &drawn(|body| body.arithmetic()),
            &[
                &["= add"],
                &["= sub"],
                &["= and"],
                &["= or"],
                &["= xor"],
                &["= mul"],
                &["= shl"],
                &["= lshr"],
                &["= ashr"],
            ],
        );
        has(&drawn(|body| body.arithmetic()), &[&["= udiv"], &["= urem"], &["= sdiv"], &["= srem"], &["= select"]]);
        // The passes of a loop: a small number, a part of the input, or all of it.
        let limits = drawn(|body| {
            let (limit, short) = body.limit(8);
            body.text += &format!("{limit} {short}");
        });
        has(&limits, &[&["1 true"], &["2 true"], &["3 true"], &["and i8", "true"], &["false"]]);
        let params = drawn(|body| body.text = format!("{:?}", body.join_params()));
        has(&params, &[&["[8]"], &["[4]"], &["[16]"], &["[8, 8]"], &["[4, 16]"]]);
        let widths = drawn(|body| body.text = format!("{:?} {}", split(body.rng, 3), body.names));
        has(&widths, &[&["[8] "], &["[2] "], &["[1, "], &[", 1] "], &["[2, 3"]]);
        let modular = drawn(|body| body.text = modular_program(body.rng));
        has(
            &modular,
            &[&["br %low, update, latch"], &["br %low, latch(%old), update"], &["br %empty, finish(%old), pass"]],
        );
        assert!(modular.iter().filter(|text| !text.contains("%low")).count() >= 6);
    }
}
