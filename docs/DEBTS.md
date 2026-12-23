# Debts

Each with its route. [Design detail](#design-detail) has the detail and the route of every entry marked †. The old
layer's debts and refusals went with it.

**Left by the old layer's removal (2026-12-01).**
- The old tests of a property worth keeping (157 by the archived match), the two shapes' comparison programs and
  the coherent class restated with tests: [What is promised about coherence](design/model.md#what-is-promised-about-coherence) now lists only the shapes the handle interface provides
  and marks the others as owed ([Next steps](../HANDOFF.md#next-steps), 3).
- A 1-byte `memset` of a variable value became one store only as a side effect of the old classification; it is now
  a one-pass loop (GCC `memset-2`, +0.8% steps, same result). Route: lower small fixed-size `memset`, `memcpy` and
  `memmove` as plain stores in the shared lowering.
- `rt/musl`'s relinked-arguments test lost the half that checked steps inside an `apply`. Route: a handle-form
  version.
- The corpus run through musl links from a library a concurrent check can rebuild under it (29 false link crashes,
  all agreeing when run again). Route: a copy of the library per run.
- Kept though their stated reason was the old layer, because removing them changes device programs:
  `removeUnreadFlags`, `foldConstantCalls`, `promoteLocals`, `simplifyDeep`; and a few test-harness helpers with
  few or no callers (`is_fault_register`, `is_front_register`, `branches`).

**Emitter.**
- † Refused inside emitted `apply`: recursion that some input reaches, `retaddr`, `setjmp`/`longjmp`, a varying
  address with no proved bound. An address proof replays at most eight argument qubits; the modular value proof
  enumerates at most eight exponent qubits. These limits are
  bare and the rule forbids them ([the maintainer's decision](DECISIONS.md)); the replacements written for them were archived
  ([Next steps](../HANDOFF.md#next-steps), 1 and 7).
- Saved decisions take one loop whose body has no choice in it and whose addresses are constants in each pass. Any other
  loop without a proved pass count takes the step machine.
- Copied call results do not prove indirect addresses, switches or shift amounts in the step machine. Return
  analysis is quadratic for distinct literal indirect targets and visits calls behind a literal condition; a
  discarded call can exhaust the proof allowance and cause a refusal; one unproved store address disables
  guarded-write folding for every declared byte. Route: proofs on demand ([question 2](records/2026-12-01-decisions.md#question-2)).
- When a proof first makes the in-place circuit eligible, the ordinary candidate is still emitted to its full budget
  (1.94 → 593 ms and 1.10 → 774 ms on two probes, counts unchanged). Route: re-measure on a quiet host; a scratch
  lower bound skips a candidate that cannot win.
- A register-form `apply` whose result is already fixed (entry fault, budget 0) still goes through call planning and
  can be refused. Route: take the known result first, as the block form does.
- Extra gates where a call ignores a target address proved on its route, a stored exponent selects a dearer
  multiplier, or an impossible switch case adds to the next conditional. In-place updates beyond the modular loop
  need a device form for a function and its inverse. No cost claim for the controlled `p` ([decision](DECISIONS.md)).
- [Clearing by measurement](design/emitter.md#clearing-by-measurement) (off by default): the emitter chooses its construction and schedule by
  the cost without the option, a cleared wire stays allocated to the end of the circuit, conditional corrections on the same
  qubits are not merged, and the depth takes a measurement to be instant. Routes: cost the schedules with the option; hand cleared
  wires back inside the block; collect the corrections of a run by their operands; a latency stated by the device.
- [A product that a wire already holds](design/emitter.md#products-that-a-wire-already-holds) is copied into a wire of its own, and the depth can rise.
  Route: read the wire that holds it, which needs it to stay untouched as long, and so the choice before scratch is assigned.

**Device and simulator.**
- A released register's qubits stay in the state as columns, so each Shor attempt multiplies the configurations by
  4 (4,096 at the third; the test allows 2^16). Route: none designed yet.
- † Storage outside an allocation's columns and a release's record is allocated infallibly (status 134 measured);
  no test hook for a host allocation refusal; a release that finds a nonzero qubit keeps all named wires. Sampler
  scaling can bias weights at the smallest floating-point scale, outside normalised states.
- Primitives through pointers: the emitter's test covers the named stops only, and the reference shares
  `bind_primitive` with the executor. Route: tests for codes 7, 8 and 13; an independent binding in the reference.
- A whole-register measurement or a register-form `apply` operand over 128 qubits is refused (route: slice
  measurement, or a copy into a narrower register). † `out_of_handles` is tested by the device only.
- The simulator's live-qubit total is capped at 2^32 − 1 by its 32-bit counters, below what the device admits
  (route: 64-bit counts, written on the archived `o19-limtools` and passed review there; [Next steps](../HANDOFF.md#next-steps), 7).

**Front (handle path) and driver.**
- † The mark says where a function was compiled, not that nobody forged it in hand-written IR. † Refused by name: a
  conforming unit under `-fsanitize=unreachable` (claim 10's witness), a `const` pointer to a `const` or `pure`
  primitive, an option the baseline table lacks where it marks a call; a `const` pointer to one of the three
  terminating primitives, at every level, since clang's folded call omits `noreturn` (ignored witness). † A pass plugin runs after the check; `-MD` and
  `-save-temps` leave files in the driver's temporary folder.
- A `-I` folder from a clang configuration file comes before the driver's folder, so its `bq.h` is found where
  [the declaration check](design/front.md#the-declaration-check) and `Driver.cpp` say a user's `-I` copy never is; the separate-options test checks listed entries
  only. `usesHandleInterface` (`front/src/handles/Primitives.cpp`) has no caller.
- The cost of removing effect claims in `bennett-cc` lacks a corpus measurement (the corpora compile with clang).
- [the front-end note](design/front.md#from-c-to-a-device-program-front) and `Reductions.h` say every floating-point reduction in a runtime is refused,
  but a one-lane `fmax`, `fmin`, `fmaximum` or `fminimum` leaves no operation and compiles: correct the wording.
- The native stand-in counts basic blocks, not device steps, runs on Linux x86-64 only and does not check the
  applied function's signature.
- `docs/HANDLES.md`, sections 5 to 7, against `main` (a reading of 2026-11-28): a budget suffices when every
  evaluated input finished, not one; the stand-in samples a released register and its rotations set the caller's
  floating-point flags; 6.3 must say the candidate is fixed, that a held byte there gives 19, and the premise above;
  the stand-in's limits (24 qubits, 1 MiB) and the fault summary's omissions; 5.6 omits the entry result type of
  `__bennett_exit` (257 with an `i32` entry, fault 14 with `i64`); 5.2 describes 24 too narrowly; the reports of
  disabled and invalid calls.
- Refused in ordinary C: calls through another prototype where x86-64 does not determine what is read (nothing: the
  native result is not determined), `musttail` with a by-value argument, `__float128`, `powi` on 16-bit floats, a
  `volatile` vector, non-empty inline assembly (an emulator of the real machine), integers over 128 bits (a type
  legaliser).

**Runtime** (`rt/musl/README.md`).
- Flags Linux defines that the model does not (`O_ASYNC`, `O_DIRECT`, `O_NOATIME`, `O_PATH`, `AT_EMPTY_PATH`,
  `PROT_EXEC`, the lock, owner, lease, pipe, seal, hint and delegation commands of `fcntl`) stop by name.
- A request past the end of device memory stops with `out_of_bounds` where Linux gives `EFAULT` (route: the runtime
  learns the memory size); floating-point `printf` and `open()` do not fit an 8 KiB stack.
- Not modelled: locks, links, directory enumeration, extended attributes, `renameat`, `linkat`, file-backed `mmap`,
  block transport, permissions and metadata, a per-invocation image loader, reclamation; timers (route: expiry on
  the run's clock); sleeps on the process CPU clock, of 2^64 ns or more, or on an alarm clock.
- Each argument taken as its declared type costs about 20 steps per system call (an empty `main`: 2,163 → 2,229).
- `setjmp`: a stale record can match another activation at the same depth (an activation counter); a partial
  `sigjmp_buf` copy can choose the wrong continuation (ignored witness); equal-priority constructors across
  separately compiled objects; return addresses at the outermost frame.

**Floating point.** Half and bfloat conversion differences (ignored witnesses); which NaN returns from several is
unspecified; non-canonical `long double` encodings cost about 10% more steps; `fesetenv` uses the generic
`unreachable` stop for unsupported modes; glibc's software `fmal` denormal-operand flag is not always reproduced; a
non-strict 16-bit helper inlined into a strict caller can be refused at `-O2`; `printf("%a")` of subnormal doubles.

**Checks and documents.** Changed-line mutation is Rust-only, and whole-step mutation and cold pre-push builds have
no seconds-long guarantee; the attribute inventory covers the measured envelope only. [The device](design/device.md) and [model](design/model.md) notes:
`stackrestore` accepts an in-range pointer never saved, and the `apply` finite-state argument needs the bound on
zero-slot call depth from `B`. Coherence: the front should warn on a tested-only shape, and proofs are missing for
gate loops, updates in loops, applied calls and retained overwrites ([question 8](records/2026-12-01-decisions.md#question-8) and [question 12](records/2026-12-01-decisions.md#question-12)). Old names
(`ApplyJournal::branches`, `BranchJournal`, `Stats::leftover_qubits`, the front's `branches`) and large files: each
when next changed. The model paper's `pf2.sty` has no redistribution licence. A passing suite is evidence, not proof.

## Design detail

### Front end

The handle interface's front end ([The declaration check](design/front.md#the-declaration-check)):

- **`out_of_handles` is not tested through C.** It needs 2^64 - 1 allocations; the device's own tests cover the
  check. Route: none needed beyond the device's.
- **The mark says where a function was compiled, not that nobody forged it.** LLVM text written by hand can attach
  `!bennett.cc` to a function. The mark guards against a unit that skipped the driver by accident (a link by hand,
  an archive, a premerged module), not against IR made to pass. Route, if needed: `bennett-front` takes the program's
  units itself and runs the driver's check on each before it links them.
- **`-fsanitize=undefined` can refuse a conforming unit.** With `-fsanitize=unreachable`, clang 18 removes
  `noreturn` from a primitive's declaration where it emits a call of it, so a unit that does not call every
  noreturn primitive the baseline calls differs from the baseline (rule 3) and is refused by name. The device has no
  run-time library for the sanitizer. Route, if needed: a baseline per set of primitives the unit calls.
- **A `const` or `pure` pointer declared `const` is refused** (rule 4): clang folds its calls into direct calls that
  carry the claim before any pass, and in the unit's IR they cannot be told from calls through a redeclaration.
  Route: write the pointer without `const` (it is then a call through a pointer, whose claim is removed).
- **The table of the baseline's options is short.** A unit compiled with a code-generation option the table does not
  name, and for which clang puts something on a primitive's declaration or call, is refused by name (the refusal
  lists the withheld options). Measured and added on 2026-11-28: `-O4`, `-pg` and seven x86 target features
  (`-mavx2`, `-msse4.2`, `-mfma`, `-mbmi2`, `-maes`, `-mpopcnt`, `-mno-avx`); every other `-m` feature option,
  and the options of other targets, are still refused where they put something on a call. Route: add the option to
  `front/src/driver/BaselineOptions.cpp` once a measured program needs it, after checking that it reads no file and
  defines no macro of its own choosing.
- **A pass plugin runs in the optimisation after the check** (`-fpass-plugin=`, in the user's options or a
  configuration file): the optimiser is trusted, and a plugin is code the user adds to it, which can remove a call
  as a compiler of the user's own could. Not measured. Route, if needed: refuse plugin options for the
  optimisation run by name.
- **Options that write files beside the output** (`-MD`, `-save-temps`) write them beside the driver's temporary
  files, where they stay (measured for `-MD`: two `.d` files in the temporary folder). Route: pass the user's
  output name to clang for those, if a build needs them.

### Gate emitter

- **Fewer address gates can select a schedule with more scratch.** After the shared load decoder,
  random seed 12, program 152 at budget 48 uses 424 Toffolis and 134 scratch qubits, against 426 and
  130 on `9f71dde`, in Automatic and StepMachine modes. The decoder changed the winning schedule
  from 31 ticks to 49. Both circuits agree with direct evaluation on every input. The counts are in
  the [gates record](records/2026-12-23-gates.md#shared-matches-for-memory-loads).
- **A small apply with calls can cost more than the plan of every call gave** ([two ways to copy
  calls](design/emitter.md#two-ways-to-copy-calls)). When copying on reach finishes before the planner, only the calls
  some input enters are planned. A call no input enters is taken never to return, so another result is proved equal to
  argument bits and read from their wires, where its slot still holds literals. Measured on 2026-12-22, before each
  program point had its own state: 16 of 360,000 random circuits had more Toffolis, at worst 52 for 24. The witness then,
  `facts_about_entered_calls_alone_cost_nothing` in `crates/emit/tests/copies_on_reach.rs`, takes no Toffoli now. Not
  measured again. Route if it still happens: choose for each operand bit between the slot and the argument by what the
  gate that reads it costs.
- **A shorter path can make a circuit dearer.** A change of the front after which no input takes more steps must not make
  any circuit dearer. It did, for the benchmark's interpreter `switch`
  ([the record](records/2026-12-23-program.md#one-row-is-dearer)): inputs that met with different constants in a loop's
  program pointer were merged. The step machine's third order, which keeps such inputs apart, repaired that row (3,432
  Toffolis, now 120). The property itself is neither proved nor tested on other programs.
- **Inputs are kept apart in every loop of a program or in none.** The step machine's [third
  order](design/emitter.md#which-point-is-emitted-next) helps in an interpreter's loop and can cost in another loop of
  the same program, so one circuit cannot have both. In one form of the SQLite predicate from the front end it lost to
  the clock for the whole program (measured before the machine read known bits). Route: decide for each loop, by the cost of its own passes.
- **With nine or more argument qubits, a call that copying on reach refuses is planned without an allowance.** Nothing
  is replayed there, so the refusal does not show that an input reaches it. A very large call tree can then exhaust
  the host's memory before it is refused. Not seen in a program. Route: replay more qubits, or let the two ways
  continue from what the refused one found.
- **With nine or more input qubits an address computed from them has no known values.** The step machine follows
  [cases](design/emitter.md#which-point-is-emitted-next) there: words that the program chooses among its constants and its
  definite data have their values, so a query over 512 rows of SQLite is a circuit now. But a word computed from
  the input is unknown in every case. `table[x & 15]` compiles only if the known bits of its address stay inside a declared
  region, and `search`, `switch` and `calls` of the benchmark are refused when their replay is turned off. Route: split a case by
  the addresses whose candidates the load pays for in any circuit.
- **The cases know less than the replay.** Without its replay the SQLite predicate over 16 rows and Collatz over eight bits take more
  Toffolis ([the record](records/2026-12-23-schedule.md#with-the-replay-and-without-it)). A column holds the
  value of a bit in a case and nothing about how input bits hang together, and the widths of a saved loop still come from the
  replay alone. Goal: both figures agree, so that the replay is a check and no source. Route: compare the two point by
  point, and take the widths from the cases.
- **Following the cases costs a column for each gate.** Over many rows the list of cases is about as long as the table, so the
  work grows with rows times gates. Past the [limit](design/emitter.md#which-point-is-emitted-next) all cases become one, and then
  addresses are unknown and the program is refused. Route: a load sets the columns of its result by the word, without following
  its gates.
- **The modular value proof enumerates up to eight independent exponent qubits.** Wider inputs, or
  recurrences that cannot be followed with exact value transfers and fixed-address memory operations,
  use the existing lowering. Route: reuse common facts along edges without enumerating the entire
  exponent domain.

| Refused inside emitted `apply` | Construction needed |
|---|---|
| A call that recurses for some input | Shared call frames and return positions |
| With nine or more argument qubits, a recursive call that neither the known bits nor the cases rule out | Cases for words computed from the input |
| `retaddr` | Pass the suspended callers' return sites in one field of the apply input and derive the applied function's return sites from its copied calls |
| Varying-address `load` or `store` without a proved bound within a declared memory region | Prove the range or declare its full span |
| `setjmp`, `longjmp` | Private memory and non-local control transfer |

### Device and simulator

The simulator's storage is a named stop only where an allocation adds columns or a release records what it keeps
([Running a program](design/device.md#running-a-program-exec)). Elsewhere
it is allocated infallibly, and a host that cannot hold it ends the process with Rust's allocation failure
(exit status 134), no `RunError`: a gate's new configurations (`quantum.rs`, `apply_gate`), the ordered map's
nodes when an allocation rebuilds the configurations with more columns, the moved configurations of a release
kept in part, and the columns an undo regrows. Measured under a 192 MiB address-space limit: 16 Hadamard
gates, then an allocation of 20,000 to 21,880 qubits completes and one of 21,920 qubits or more stops by name
(`QubitStorage`), in `bennett run` and in the OpenQASM writer with simulated outcomes alike; a Hadamard on one
qubit of a 10,000-qubit register after the 16 ends both with an allocation failure in `apply_gate`. The
20,000-qubit allocation, run 400 times at limits within 16 KiB of its edge (about 177.6 MiB), each time either
completed or stopped by name. Route: build each new state with fallible reservations before it replaces the
old one, a stop naming the gate where the host cannot hold it, and a test hook for a host allocation refusal.
- **A frame has a slot for every value of its function.** Each takes 8 bytes of stack, also where two values are never
  live together, so a function that LLVM inlines costs its callers stack: SQLite over 16 or 64 rows ran in 176,768 bytes
  before 2026-12-23, runs in 126,784 since, and would need 276,224 if the units were compiled without clang's `noinline`
  marks, which `-O0` puts on every function. A program near its stack limit would then stop with `stack_overflow` where it
  returns today, so the front leaves the marks. Without them SQLite over 16 rows takes 1,276 Toffolis instead of 1,497 (measured
  at 34058a7, every input run at compile time). Route: values share a slot when they are not live together, in the frame layout that
  `crates/ir`, `crates/exec` and `crates/emit` agree on.

### Floating point

Floating point: the strict 16-bit refusal is drawn on the function that holds the value after clang's inlining,
so a non-strict helper on `_Float16` or `__bf16` that clang inlines at `-O2` into a strict caller is refused
though native code computes it (an over-refusal, no wrong result: `rt/musl/tests/fenv.rs`,
`a_non_strict_half_helper_inlined_into_a_strict_caller_is_computed`, ignored). Route: check each operation in the
function it was written in, before the front's own inlining, from the debug location or a mark clang leaves.

### Other work

The optimiser, lowering the full device language to gates, certificates, target descriptions and a binary
format.
