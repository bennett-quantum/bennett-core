# What Bennett is for

**Any ordinary function can be a quantum operation.**

You write a function in an ordinary language. You say which qubits it acts on and how many steps it may take. Bennett
turns the whole function, with its loops, memory and library calls, into one quantum operation that is right for every
input in a superposition at once.

```c
static uint64_t is_marked(uint64_t x) { return (uint8_t)(167 * x + 13) == 0x5A; }

/* flag ^= is_marked(x), for every x in the superposition */
bq_apply_scoped_1(is_marked, BQ_BUDGET(is_marked), bq_fault(), bq_all(flag), bq_all(x));
```

Quantum programs are mostly written as circuits, gate by gate. The world's software is written as functions. Bennett is
the layer between the two, as LLVM is between programming languages and processors: language designers choose how quantum
code looks, and Bennett makes ordinary code run on qubits underneath.

## What we hold to

1. **The programmer says where qubits meet ordinary code.** The compiler never guesses.
2. **The applied code is not rewritten.** Build options may change and a runtime library may be supplied. The source stays as it is.
3. **Results are exact.** Each input gets the answer the ordinary program gives. An input that runs out of steps or
   divides by zero gets a named fault code, and the others still get their answers.
4. **Nothing hidden is left behind.** An applied function leaves only its result and its fault code. The compiler adds
   no measurement the program did not ask for, with one exception: behind a flag that is off by default, it may clear
   its own temporary qubits by measuring them, on a device that says it allows this.
5. **In the end nothing is refused unless physics forbids it.** A refusal today is a debt, listed with what would remove it.
6. **Correct first, then cheap.** Every cost is counted and reported, and we never narrow what can be run to make it cheaper.
7. **We build on LLVM and never fork it.** The device language is published once it stops changing, so that others can
   build their own compilers, simulators and hardware back ends for it.

## What we assume

Hardware with plentiful error-corrected qubits and gates that take about a nanosecond. Real software takes thousands to
billions of steps, and only such a machine can run it.

## How we will know

Three demonstrations define success. Each runs code whose authors never thought about qubits.

- **Search a database.** Grover's algorithm with a real SQL query on unmodified SQLite: checked on every row at small
  sizes, and counted in gates for a million rows beside the cost of an ordinary scan.
- **Search a kernel for a crash.** The arguments of Linux system calls held in superposition, and the kernel's own panic
  as the thing searched for.
- **Speed up a simulation.** Amplitude estimation on a Monte Carlo program in plain C, by someone who has never heard of
  a Toffoli gate.

C comes first. Rust, Julia and other languages that compile through LLVM follow. No dates are promised.

What works today and what comes next are in [HANDOFF.md](../HANDOFF.md).
