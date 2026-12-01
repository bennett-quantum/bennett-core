# 2026-11-16 · Files, clocks, entropy and automatic checks

## Files, clocks and entropy: implementation and remaining debts (2026-11-16)

The carried `bennett-runtimes` VFS, syscall dispatch and clock/entropy models now run through musl on
this device (`rt/musl/vfs.c`, `devices.c`, `models.c`). No executor change. Inputs enter the run image
with `link.py --clock-start N --entropy-image bytes.bin --file-image files.json`; defaults zero/empty.
The clock is unsigned nanoseconds, start plus read count modulo 2^64. Entropy is the exact byte tape,
shared across getrandom/getentropy/random device files, with exhaustion before mutation. File image
installation, file state and both consumption counters are ordinary memory and reverse with the run.
`test-devices.py` compares determined native file results and an independent native clock/tape oracle,
including wrap, and checks exact reset after full executor reversal: all 16 O0/O2 runs pass (62.76 s).
Representative costs: files 75,617 steps / 1,558,865 journal bytes; constructor image 40,503 / 817,527;
clock and tape 30,758 / 670,118; exhausted empty tape 2,101 / 41,781 (a fully reversed named fault).
Existing musl integration tests pass (37 comparisons). The targeted GCC temporary-file cases exposed
`tmpnam`'s use of `readlink` to check a missing name; readlink/readlinkat now return ENOENT for a missing
path and EINVAL for a non-symlink. A native/undo temporary-file regression passes at 63,073 steps /
1,266,897 journal bytes, including anonymous tmpfile and its descriptor flags.
All six previously file-blocked corpus programs now agree with native (`experiments/c-corpus/README.md`):
GCC `printf-2` / `user-printf` / `fprintf-2` 58,353 / 58,416 / 57,717 steps at `9194605`; the earlier
file implementation already passed `loop-2f` / `loop-2g` at 35,235 each and c-testsuite `00187` at 102,998.
No whole corpus was rerun. Four checks pass after rebasing on `40c84d4`: cargo 306 tests, front 170,
clippy all targets with warnings denied, formatting clean.

Its independent testing pass (other model family, 2026-11-16) compared about 250 file, clock and entropy
calls with native glibc on ext4 and found 18 divergences, all in the file model; clock and entropy values
matched the decision in every probe. Wrong state: `rmdir(".")`/`rmdir("d/.")` removed the directory;
`rename(".", x)` moved it; `rename(d, "/")` and `rename(d, "..")` replaced the root; `rename(file, "new/")`
moved the file; `open(dir, O_RDONLY|O_TRUNC)` succeeded; a working directory removed and remade under its
name took relative creates into the new directory. Refused where Linux succeeds: `fsync` of a directory,
`O_ACCMODE` opens, `SEEK_DATA`/`SEEK_HOLE`, `fchdir` to a removed directory, the caller's CPU-time clock
ids, and partial vectored IO with a bad later element. Wrong error: unenforced `NAME_MAX`/`PATH_MAX`, and the
error order of `ftruncate`, `truncate`, `access`, `pread`/`pwrite`, `mkdir("file/")`, `open("missing/f/",
O_CREAT)` and renames onto `.`. All fixed; 8 self-checking witnesses (`rt/musl/tests/devices-regress/`)
return 0 natively, failed before, and un-run exactly from their end and three mid-run cuts. `test-devices.py`
24 passes (147.31 s); the fixtures cost up to 6% more steps (files 79,057 / 1,632,977 journal bytes).

Debts, with routes (the goal is not narrowed to the present surface):

- **Separate per-invocation inputs**: images are supplied while linking the run image. Add a symbol/relocation
  map plus an initial-memory loader, with mutable input bindings and before-optimisation preservation, to
  rebind images without relinking. Keep the same clock/tape semantics and reset tests.
- **File operations not carried**: locks, hard/symbolic links, directory enumeration, extended attributes,
  renameat/linkat variants, file-backed/shared mmap and other unmapped calls trap. Extend this boundary over
  ordinary memory and
  compare each operation and error path with native. A lock owner/table must be real state, not an accepted
  no-op; a directory iterator needs stable entries/cookies; symlinks need component-wise resolution.
  File mappings need inode-backed pages and address aliases with a journalled mapping table, checked by
  writing through each alias and through file descriptors before/after unmapping.
- **Namespace and metadata**: the model has root ownership, a fixed device identity, zero timestamps and
  no credential/ACL checks. Carry explicit credentials and metadata inputs, and update inode times from
  the input clock under a documented rule. The independent testing pass (`rt/musl/tests/devices-regress/`)
  fixed the ordering, dot-name, trailing-slash and working-directory lifetime results it found. Still open:
  a removed working or descriptor directory names nothing, so `.`/`..` relative to it give `ENOENT` where
  Linux still resolves them (route: resolve relative names from the inode, keeping a parent link per
  directory inode); directory sizes are 0 (ext4 reports blocks); there is no descriptor limit (natively
  `EMFILE` at `RLIMIT_NOFILE`, an environment input not yet modelled). Directory links, size, sparse
  pages, file modes/umask, append and descriptor offsets already have native comparisons.
- **Allocation exhaustion and reclamation**: allocations use the existing finite musl arena. VFS allocation
  failure is a named fault; syscall-wide ENOMEM rollback and reclaiming unlinked/closed names/inodes/open
  descriptions remain. Stage allocations before publication, maintain inode/description references, and
  compare failure state byte for byte. Full un-run already restores all allocation and filesystem state.
- **Block transport and sleeping**: the archive block backend is not carried without an image consumer;
  no block nodes claim to exist. Carry its preserved image/sparse sector overlay with an explicit input.
  nanosleep/timers still trap; define sleep against the input clock (whose advance is currently reads only)
  before adding it. No host time or random source is read by the device.
## Automatic checks (implementation)

The ten checks and test-writing rules are implemented in `docs/CHECKS.md`, [test-writing rules](../design/model.md#test-writing-rules),
`scripts/`, `.githooks/`, the IR tests and the front checks. `bennett.h` compiles as C++ with bool pointers.
The hook is opt-in (`git config --local core.hooksPath .githooks`), checks every pushed nondeleted SHA in
an isolated archive, and rejects incoming WIP ancestors on main. It runs all four repository checks.
The pin is LLVM/clang major 18, as before; patch releases are compatible. Attribute classification is
exhaustive for LLVM enum kinds and records conditional ABI handling. The clang 18.1.3 input envelope
now has an inventory at both optimisation levels (7,597 emitted modules, 43 enum kinds and 16 string keys),
including enum/string values and every observed
function/return/parameter placement on definitions, declarations and calls (`docs/CHECKS.md`,
"Measured attribute placements and native comparisons"; complete counts in `docs/attribute-inventory.tsv`).
String policies were reviewed against native comparisons within that envelope; this is not an exhaustive
claim about arbitrary strings or calling conventions.

Debts and their routes: (1) automated changed-line mutation generation is Rust-only (cargo-mutants);
C++/script changes currently use recorded seeded edits. Route: integrate an established C++/script
mutation engine with diff selection and the existing suites, then demonstrate surviving-defect rejection.
(2) Whole-step mutation and isolated cold pre-push builds do not have a seconds-long total-time guarantee;
work scales with diff size and compilation. Route: measure/cache exact dependency artifacts and select
proven relevant tests, retaining complete changed-line mutation scope; no timeout or percentage gate.
The default tests and small guard witnesses stay fast. (3) Remaining attribute debt: non-IEEE
`denormal-fp-math` and `denormal-fp-math-f32` were accepted and silently kept IEEE subnormals in SoftFloat;
native MXCSR DAZ/FTZ satisfies the promised preserve-sign environment and disagreed at both O0/O2 (two
witnesses in `front/tests/tests/attributes_independent.rs`, run and seen failing). Since
`wip/small-fixes`, an operation that reads the mode in such a function is refused by name
(`front/src/Denormal.cpp`; "What is still refused"); the witnesses expect the refusal. Route: the
floating-point environment through SoftFloat's state.
The observed ABI/reference/allocation/no-builtin/ordinary-FP comparisons otherwise agree (704 exact result
words and 32 allocation hashes at both levels combined); strict FP arithmetic is refused by name. Still unproved: attributes/values/placements outside the measured input
envelope, generated sources only constructed by ignored experiments, nondefault calling conventions
(`inreg`, `preallocated`, `inalloca` have zero measured occurrences), native AVX512 execution on this CPU,
and the floating-point environment (route: SoftFloat's state). Expand the inventory/native matrix
when these inputs are added. No second exhaustive enum-name allowlist is maintained.

The attribute-evidence step's required checks after rebasing on `d3880f6`: Rust 499 passed / 29 ignored,
front 210 passed / 36 ignored; root clippy, the workspace-library lint, formatting and tree guards pass.
The new test target also passes clippy separately. An extra front-wide all-targets clippy run exposes two
pre-existing `unwrap()` calls in `front/tests/tests/complex.rs` (archive/commutation paths), left unchanged;
that broader harness lint is not covered by the root's default-package all-targets command.

The changed-line mutation run on the job's own diff (`python3 scripts/mutate-diff.py 2142238` at `0e1b00d`, 2026-11-16):
22 mutants, 16 caught, 5 unviable, 0 timeouts, 1 missed: `crates/exec/src/measure.rs`, `live_sources`,
`Undo::Longjmp => shadow.len() - discarded` with `-` replaced by `/`. The line predates the job; it is in the
diff because the job named every alternative of that match. No test drove a `longjmp` undo through the
live-source scan. Since caught: `a_longjmp_result_witness_names_the_frames_left_after_the_jump`
(`crates/exec/tests/journal_content.rs`) fails on the mutant twice over, by a division by zero for a jump in
the frame and by naming call path 2 instead of 0 for a jump from a callee, and passes on the code. The
first attempt's unmutated baseline failed because the libgcc scripts read `target/front` directly instead of
following `BENNETT_FRONT` (fixed in `0e1b00d`).
