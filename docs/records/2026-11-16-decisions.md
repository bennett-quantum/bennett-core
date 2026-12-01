# 2026-11-16 · Maintainer decisions and answers

## Decisions the maintainer took on 2026-11-16

Every question in "Questions the maintainer answered on 2026-11-16 (kept for their detail)" is answered. The
labels in brackets are that section's. Four of these were changed or refined the same afternoon ([(1), W2], [W3],
[W1], [A1]): see the next section.

The machine (its decisions on `mark`, `rewind`, machine states in superposition and the call form went with
them on 2026-11-17; git has them):

- **Time and randomness on the device**: the clock is a start value given to the run plus the number of clock
  reads so far; entropy is a seeded byte image given to the run. Both are inputs of the run and journalled like
  any other state. This unblocks files and clocks (step 1).
- **`measure` takes an address** [M2]. Built: `%d = measure iN [ADDR]` reads the `N` bits from bit 0 of the
  integer at the address as a load does; the bits of bytes that hold qubits, only those, are sampled jointly
  and collapse; other bytes give the memory's bits ([Qubits in memory](../design/device.md#qubits-in-memory);
  `crates/exec/tests/measure_memory.rs`, against the independent reference of the time). The register form stays while
  registers do.
- **Fault codes widen to 5 bits** [(2), "The fault code space is full"], now; an invalid jump record gets its own
  code. Built: `Fault::CODE_WIDTH` is 5, every fault register a `q5` (the front's included), and every
  `longjmp` that finds no valid record, also one held in qubits that disagree [M3], is `bad_longjmp` (16);
  `bad_indirect` (4) is a call target again.
- **A `longjmp` whose record is held in qubits that disagree** [M3] stays a fault; a debt.

C:

- **Complex division follows libgcc**: all six complex helpers come from libgcc (GPL with the GCC runtime library
  exception), replacing compiler-rt's, so that the device equals the corpus's native reference. This supersedes
  the 2026-11-15 choice of compiler-rt. Built from verified GCC 13.3.0 (`rt/libgcc`); all six,
  including `__divxc3`, are self-contained. See the measured state above.
- **Calls through function pointers keep the full check.**
- **A stale `setjmp` record** keeps today's behaviour, as a known weak spot.
- **A copied `sigjmp_buf` follows glibc.**
- **Return-address values** at and beyond the outermost frame: kept.
- **The floating-point environment** stays a named fault until the front's fallback is built; then rounding modes
  and flags become real through SoftFloat's state. (The fallback through marks was cancelled on 2026-11-17; the
  route through SoftFloat's state stands.)
- **The exit status is not masked on the device.**
- **Equal-priority constructor order across separately compiled objects** is a debt; route: lowering startup per
  unit before linking.
- **`front/include/bennett.h` is made includable from C++.**

How work is done:

- **Ten automatic checks are built**: mutation testing of the changed lines before a step lands; a test that
  clang and LLVM are the pinned versions; a table of well-formed and malformed device programs the validator
  must accept or reject; automatic discovery of the example programs; a classification of every LLVM attribute
  kind in the front; a pre-push check of the exact revision being pushed; a guard against host paths, logs and
  stray files in the tree; no work-in-progress commits on `main`; a lint against catch-all match arms in library
  code; a flag on bare time constants in scripts.
- **Test-writing rules** drawn from past findings go into [Tests](../design/model.md#test-writing-rules).
- **Order of the next work**: fix the two replay panics and the canceled-keeps refusal ("Known weak spots";
  done on 2026-11-16: a failed rewind is atomic on every path, compared on the whole machine in
  `crates/exec/src/atomic_rewind_tests.rs`, and keeps are refused by their net XOR);
  the decisions above that change the device program and the executor; the front's fallback (step 4); files and
  clocks; the checks; then growing the SQL oracle (a cost at a large size needs a cost model, a design question
  of its own).

## Decisions the maintainer took on 2026-11-16, in the afternoon

Taken after the design audition (its own section below) and on the three questions then open ("Questions the
maintainer answered on 2026-11-16, in the afternoon"). Where one changes a decision of the morning it says so,
and it is the later one that holds.

- **NaN payloads.** A result that differs from the native one only in which input NaN's payload it carries
  counts as agreement, compared by a rule that allows exactly this. The bit-for-bit debt is dropped.
- **The coherent class stays as documented for now.** A controlled in-place update of ordinary memory
  (`cells[0] += 2` under a qubit) is not added to the guaranteed class. Adding it waits for an oracle that
  compares phases as well as weights, because the class may never shrink. (The decision also placed such
  updates under marks, which were removed on 2026-11-17; the front refuses them.)

Its decisions on rewinds, machine states in superposition, time and the call form went with them on
2026-11-17. The stop of the run at an `apply` faulting for some argument values stays the simulator's default.
## Decision the maintainer took on 2026-11-16, in the evening

- **`apply`, `qalloc` and `qfree` are not retired** until the maintainer decides otherwise: the forms may suit
  front ends for other LLVM languages. They stay first-class forms of the device program, with their tests,
  examples and documentation, and the front may keep emitting them.

## Questions the maintainer answered on 2026-11-16 (kept for their detail)

- **Return addresses** (`2bf0b69`): the outermost frame gives `0xFFFF_FFFF_0000_0000` (natively an address in the C
  library's startup) and a level beyond it 0 (natively unspecified). Keep? Levels above 0 follow the device's
  frames, which natively needs frame pointers kept and sibling calls off (plain native `-O2` crashed at level 1).
- **Calls through another prototype** (`329ef7a`; its independent testing pass `4409160`, sol: 2,880 native
  comparisons, 72 coherent argument values, 1,101 further runs and 27 corpus programs, no wrong result): every call through a function pointer now compares its target with
  the address-taken functions the device would call wrongly (musl tests: 107 to 353 more steps, 0.06 % to 5 %, and
  5 % to 16 % more device code). Cheaper: compare only for unprototyped pointer calls (about 11 steps), leaving a
  typed pointer call to a function with other argument or result sizes a `bad_indirect` fault instead of agreeing
  with native. On the musl corpora (`64571ac`) every program that agrees takes more steps (median 2.0 % GCC, 1.5 %
  c-testsuite, 1.8 % `ieee/`; largest `bcp-1` +21.8 %), the dispatch in musl's own calls through pointers. Keep
  full coverage?
- **`setjmp`/`longjmp`.** (1) [Non-local jumps](../design/device.md#non-local-jumps-setjmp-longjmp) lets a stale jump record succeed when a later
  call of the same function sits at the same depth and stack address (C leaves it undefined; the testing pass's
  probe returned 77). Keep that, or fault by name? (2) Since `595339c` a copied `sigjmp_buf` carries its own saved
  mask and the mask is restored before the jump, as glibc (the native reference) does; musl's assembly restores
  from the original buffer, which differs only if the original is saved again after the copy. Keep glibc's?

- **Complex division: compiler-rt or libgcc?** compiler-rt's division (decided) fails GCC's three `cdivchk`
  accuracy checks natively, which pass with libgcc, the runtime of the corpus's native reference. When the
  `FENV_ACCESS` refusal goes they will be counted as wrong results. Keep compiler-rt and compare those against
  a `--rtlib=compiler-rt` native build, or vendor libgcc's division (GPL with the GCC runtime exception), or
  something else? (historical compiler-rt experiment, since superseded by the decision above and `rt/libgcc`.)

- **Floating-point environment**: keep the named fault for non-default rounding modes and flags, or make them real
  through SoftFloat's state? (The float runtime lets the optimiser delete its flags today.)
- **Exit status**: the device reports the full 32-bit `exit` value; a process status is its low 8 bits. The corpus
  harness compares modulo 256, the integration tests exactly. Mask at the boundary?
- **The fault code space is full**: `bad_rewind` took code 15, the last that fits `Fault::CODE_WIDTH` (4 bits;
  a fault register is at least that wide). An invalid jump record therefore shares `bad_indirect` (a control
  transfer through a value that names no valid target) instead of a `bad_longjmp` of its own. Widen the code
  to 5 bits (every fault register one qubit wider; about 24 hand-written programs allocate 4) and give it its
  own code, now or when the next fault comes?
- **Time and randomness on the device** (clock start value, entropy image): needed before the earlier workspace's
  clock and entropy models can be carried over ([`docs/history/SALVAGE.md`](../history/SALVAGE.md)).
- **Equal-priority constructor order across separately compiled objects** follows a native build of the linked
  module, not separately linked objects (C leaves it unspecified). Record as a debt, with the route of lowering
  startup per unit before linking?

## Questions the maintainer answered on 2026-11-16, in the afternoon (kept for their detail)

Each recommendation was taken ("Decisions the maintainer took on 2026-11-16, in the afternoon").

- **NaN payloads of the complex helpers.** Over 2,532,864 inputs the device's libgcc helpers differ from the native
  archive in 50,952 results, all in which input NaN's payload the result carries; nothing else differs, and both
  x87 helpers match completely. Measured cause: native code generation commutes `fadd`/`fmul` operands, and SSE
  propagates its destination operand's NaN; run natively in LLVM's operand order, every bit matches the device
  (`rt/libgcc/README.md`); the independent testing pass showed the other half: the same IR with one fixed
  operand order per instruction reproduces the archive on every tuple, and the host's GCC rebuilds the
  archive's six members exactly from the vendored source (`exact/commute.py`, `exact/archive.py`).
  C does not promise which input NaN's payload a result carries. Accept payload
  differences of this kind as agreement? Recommendation: yes, compared by a rule that allows exactly this. Taken
  meanwhile (easiest to reverse): the bit-for-bit requirement stays, recorded as a debt with its route (preserve
  the archive's per-operation operand order through helper compilation and SoftFloat lowering).

- **Controlled updates of ordinary memory and the coherent class.** The fallback oracle's testing pass asks whether a
  controlled in-place update of ordinary memory (`cells[0] += 2` under a qubit, as in its `nested` and `loop`
  programs) belongs to the documented coherent class; [the earlier design](https://github.com/bennett-quantum/bennett-core/blob/8229a939/docs/DESIGN.md#what-is-promised-about-coherence) and [marker interface](https://github.com/bennett-quantum/bennett-core/blob/9e1da27d/docs/MARKERS.md) limit the class to
  qubit variables. If the class grows, the oracle's weight-only checks would also accept a fallback that
  collapses such updates, so its checks must grow with it. Recommendation: keep the class as documented.
  Taken meanwhile: as documented.
