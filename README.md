# bennett-core

One workspace for the Bennett toolchain. An ordinary function, with its loops, memory and library calls, becomes a
quantum operation on the qubits the program names ([what Bennett is for](docs/VISION.md)); the quantum operations are
a few external calls, the handle interface. Each piece of plumbing exists once, behind a module boundary.

The device program is the quantum circuit model driven by ordinary code: ordinary code issues `qalloc`, gates,
`measure` and `qfree` (the partial trace), and `apply` runs an ordinary function for each definite value of its
argument registers, within one step bound, XORing the result into a target register ([The model](docs/design/model.md#the-model)). Writes made inside an applied function are undone. Calls that must share writes belong in
one applied function.

| Module | What it is | State |
|---|---|---|
| `ir` | the device program: one data structure, one reader/writer, one validator | step 2 |
| `exec` | the classical controller and sparse simulator: forward, reverse (undo journal), applied functions by evaluation or emitted gates, qubits in memory | step 2 |
| `emit` | controlled gate lowering, circuit counts, and compilation of applied integer functions | M7 |
| `cli` | `bennett run`, `bennett check` | step 2 |
| `front` | `bennett-front` (C++, LLVM 18): bitcode to `ir` text; lowering of ordinary C, the handle interface's check and translation | step 3 |
| `opt` | optimiser and cost model | not started |
| `rt` | runtime bitcode: floating point (Berkeley SoftFloat 3e under the libgcc names), the complex helpers (libgcc 13.3.0), built with `front`; the C library (musl) with journalled files, input clock and entropy images | step 3 |

```sh
cargo test                                   # Rust + guard witnesses, in seconds; Python 3, no LLVM
cargo run -p bennett -- run examples/device/thesis.bn
cargo run -p bennett -- run examples/device/calls.bn --device count
cargo run -p bennett -- run examples/device/grover.bn --device qasm --qasm-output grover.qasm
front/test.sh                                # builds bennett-front, runs its tests (LLVM 18, clang 18, CMake)
```

Counting compiles supported applied integer functions into gates. It can use control gates for
qubit-dependent choices and loops with program-proved pass counts. Loads and stores at
definite addresses use a private byte map. Varying addresses use the same map for accesses
proved to fit in declared data regions. Memory and stack operations under qubit-dependent
control use the shared step machine. Run the same circuits on the
simulator with `bennett run --apply-circuit auto program.bn`. The simulator, counter and OpenQASM device accept
`--apply-circuit step-machine` to select general instruction dispatch when control depends on qubits.
The simulator defaults to direct evaluation. Either `--machine-meaning` or `--allow-region-faults`
lets a run continue after an `apply` faults for some argument values, with the fault code in its register.
The emitted subset and refusal routes are in [the emitter note](docs/design/emitter.md#gate-emitter) and [debts](docs/DEBTS.md#gate-emitter).

Use `--device qasm --qasm-output FILE` to write one run's quantum commands to a new OpenQASM 3 file.
The file appears after the trace has been written in full, including a final comment with the run's outcome.
Measurement outcomes come from the run's own simulation with `--seed`, as `--device simulator` samples
them; `--device count` instead takes synthetic bits, or with `--count-outcomes simulated` the outcomes of a
simulation it counts alongside. A circuit whose state the simulation cannot hold (more
than `--max-configurations`, by default 2^20) is refused unless `--qasm-outcomes synthetic` asks for the
counter's synthetic bits, with which an annotated outcome can have probability zero. A `release_zero` comment records the controller's
request and assumes a replay with those outcomes. The file records the quantum commands reached and omits the ordinary code between them.
See [the OpenQASM device](docs/design/emitter.md#openqasm-output).

Ordinary C goes in through `clang` and `bennett-front`:

```sh
clang -O0 -Xclang -disable-O0-optnone -gline-tables-only -Ifront/include -emit-llvm -c prog.c -o prog.bc
target/front/bennett-front prog.bc -o prog.bn --stack-bytes 65536
cargo run -p bennett -- run prog.bn
```

A unit of a program in the handle interface (`front/include/bq.h`, `docs/HANDLES.md`) goes through the driver
`bennett-cc` instead of `clang`. Its options are clang's. It includes the primitives' declarations file
(`front/include/bq-prefix.h`) by force, checks the unit's declarations and calls of the primitives before any
optimiser pass against a baseline that nothing of the user's or the host's reaches, and refuses a unit that breaks the header's
declaration rule by name, writing no bitcode ([the declaration check](docs/design/front.md#the-declaration-check)).
`bennett-front` then translates each call of the seven `bq_*` functions into one device instruction
([translating the handle interface](docs/design/front.md#translating-the-handle-interface)):

```sh
target/front/bennett-cc -O0 -Xclang -disable-O0-optnone -gline-tables-only -o prog.bc prog.c
target/front/bennett-front prog.bc -o prog.bn --stack-bytes 65536
cargo run -p bennett -- run prog.bn
```

For a program using the C library, build musl once and use its member resolver (LLVM/clang 18, GNU make,
Python 3; no network):

```sh
python3 rt/musl/build.py
python3 rt/musl/link.py prog.c -o prog.bn
cargo run -p bennett -- run prog.bn --entry __bennett_entry --budget 100000000
python3 rt/musl/test.py                 # library integration tests, separate from the fast suites
```

The startup enters musl's own start and exit code. Limits and options, including the arena size and the
explicit stderr fault, are in [rt/musl/README.md](rt/musl/README.md).

`bennett-front` runs its own O2 pipeline, so the input need not be optimised. It may come from clang's vectorisers:
vector values are split into their elements, and vector reductions are expanded first ([front-end note](docs/design/front.md#from-c-to-a-device-program-front)).
`float`, `double` and `long double` become calls of the floating-point runtime, `target/front/float-runtime.bc` by default
(`--float-runtime file.bc` takes any bitcode defining the libgcc soft-float names). Complex products and quotients
call libgcc's six self-contained helpers (including long-double division), from
`target/front/complex-runtime.bc` (`--complex-runtime file.bc`; source, licences and checks:
[rt/libgcc](rt/libgcc/README.md)).
`--stack-bytes` is the memory above static data, for the stack; the step bound `B` of each `apply` is the
program's own (`bq_apply`'s `budget`).
Constructors and destructors wrap `main` by default; `bennett-front --entry name` chooses another automatic
startup entry (use the same `bennett run --entry name`). A C runtime that references the standard init/fini
array bounds owns startup instead; the front supplies those arrays for it.

The current design and language guarantees are in the [design notes](docs/design/).
The text form of the device program is in `docs/SYNTAX.md`; `examples/device/` has one program per feature.

The [SQLite device experiment](corpora/sqlite-on-device/README.md#larger-sql-oracles) checks
unmodified SQLite as a SQL oracle: native truth tables, exact classical reversal, independent dense
amplitudes and Grover for LIKE, integer equality, text ordering, a two-condition WHERE and a range
aggregate. Larger sizes, measured limits and reproducible commands are recorded with the experiment.

C North Star ladder checks are in [corpora/northstar-ladder](corpora/northstar-ladder/README.md).
The C portion of rung 1 passes exhaustively on the declared Int8 functions, and rung 3 passes native
output, exact reset and deterministic tape replay. Rung 2's ten original cases pass native agreement and
byte-exact reversal at both compiler inputs, under the unchanged resource cap. An independent second
interpreter agreed on rungs 1 and 2 until 2026-11-17, when it was removed with the forms it modelled
([the dated debts](docs/records/2026-11-28-handoff.md#debts)). The experiment records the profile, complete domains and measurements.

Repository checks and the optional exact-revision pre-push hook: [docs/CHECKS.md](docs/CHECKS.md). The dated measurement and testing records are in [docs/records/README.md](docs/records/README.md). The current state and next steps are in [HANDOFF.md](HANDOFF.md). See the [decision index](docs/DECISIONS.md) and [debts](docs/DEBTS.md).
