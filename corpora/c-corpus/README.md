# C corpus: does the C front end handle ordinary C correctly, or refuse it by name?

The question: three testers found silent miscompilations of ordinary C that the 15-program hand corpus missed. The
design rule is that `bennett-front` either handles a program correctly, refuses it by name, or the device program ends
in a named fault; never a silent wrong result, a crash or a hang. How true is that on a few thousand real self-checking
test programs, and why are programs refused?

Measured twice on 2026-11-13, a third time on 2026-11-15 after floating point, a fourth time on 2026-11-15
with the C library linked (musl 1.2.5, `rt/musl`), and a fifth time with the library linked at `b961292`, after
the 128-bit conversions and the complex helpers, and a sixth at `8bbb56c`, which returns a small aggregate as one
integer; and a seventh at `eeff78d` after jumps, return addresses, the tail-mark fix and over-aligned
variadics; and an eighth at `64571ac` after calls through another prototype, address gates and deferred
un-run checks; and a ninth at `1e06f2f`, after machine step e, with the file/clock runtime and libgcc
complex helpers. The newest measurements come first.
First at commit `4b65247` (tree clean when the binaries were copied): `bennett-front` and `bennett` were built
once (`cargo build --release`, `front/test.sh`, all tests passing), then copied to `.tmp/c-corpus/bin/`, and
only those copies were used. File and line references in the sections on the
first measurement are at `4b65247`. Then again for step 5, which widened the C the front handles, with the same
harness: at `b5ffb85` before the step, and at `b5ffb85` plus the step's changes (not yet committed; binaries
copied to `.tmp/c-corpus/s5-r5/bin/`). Its results follow the floating-point section.

## Method

**Corpora.**

- GCC 14.2.0 `gcc/testsuite/gcc.c-torture/execute`: the 1,656 top-level `*.c` files (the `ieee/` and `builtins/`
  subdirectories were not run). Each test calls `abort()` on a wrong result and exits 0 on success. GPL; kept under
  `.tmp/c-corpus/src/` only. Fetched with
  `git clone --depth 1 --branch releases/gcc-14.2.0 --filter=blob:none --sparse https://gcc.gnu.org/git/gcc.git gcc`
  then `git sparse-checkout set gcc/testsuite/gcc.c-torture/execute` (commit `04696df0`).
- c-testsuite (`https://github.com/c-testsuite/c-testsuite`, commit `5c727565`, `tests/single-exec`, 220 programs),
  reported separately. Its programs return 0 on success; their printed output is not compared.
- LLVM's `SingleSource/UnitTests` was not run.

**Per program** (`run-one.sh`, fanned out 8 wide by `run-all.sh` with `xargs -P`):

1. Native reference: `clang-18 -O0` and `clang-18 -O2`, each linked against the system C library and run. If clang
   cannot compile the program, the two levels disagree, or the program does not exit 0, it is **skipped** with that
   reason. Both builds get `-w`, downgrades for errors clang 18 makes of old-style C (implicit declarations, implicit
   int, int conversions, incompatible pointers), and the meaning-changing options from the test's own `dg-options` and
   `dg-additional-options` (`-std=gnu89`, `-fwrapv`, `-fgnu89-inline`, `-fno-strict-overflow`, ...). Other GCC
   options are ignored.
2. Device: the README's command (`clang -O0 -Xclang -disable-O0-optnone -gline-tables-only -emit-llvm`) with the
   same dialect options; `llvm-link-18 rt.bc --override prog.bc` (the whole runtime, the test's own definitions
   win); `bennett-front --stack-bytes 1048576`; `bennett check`; then
   `bennett run --budget 100000000`. A `main` with parameters gets `argc = 1, argv = 0` (38 GCC tests).
3. Every stage runs in `systemd-run --user --scope -p MemoryMax=2G -p MemorySwapMax=0`. The device run is bounded by
   its step budget (10^8 steps, about 1.7 s at the measured 6·10^7 steps/s). `bennett-front`, clang and the native
   binary have no step budget; they are bounded only by the memory cap. One native binary did hang, because of a
   harness bug that was then fixed (below). No time limits appear in the scripts.

**Runtime** (`rt.c`, written for this experiment, compiled with `-ffreestanding`). The device has no C library and
only two ways to end: return from `main`, or a named fault. `bennett-front` refuses calls to undefined functions, and
marker calls cannot be used for this because any function that calls a marker, directly or transitively, becomes a
control function. So:

| C | device, variant A | variant B |
|---|---|---|
| `abort()`, `exit(n != 0)` | fault `divide_by_zero` | fault `bad_indirect` |
| `exit(0)` | fault `bad_indirect` | fault `divide_by_zero` |
| return from `main` | `result: r`, compared as `r mod 256` | same |

Each run uses variant A. If it ends in `divide_by_zero` or `bad_indirect`, the program is rebuilt with variant B and run
again: if the fault kind swaps, the runtime raised it; if it stays the same, the program itself faulted. The faults
are forced through volatile globals so that LLVM cannot fold them away; if one did not fault, a loop would run into
the step budget instead. `memcpy memmove memset memcmp bcmp memchr strlen strcmp strncmp strcpy stpcpy strncpy
strcat strchr strrchr atoi abs labs llabs` are plain loops. `malloc`/`calloc`/`realloc` use a bump allocator over
1 MiB, and `free` does nothing. `printf` and the other stdio functions are deliberately left undefined, so they are
refused by name. Limits: `calloc` has no overflow check (see the refusal note below), and `realloc` copies up to n
bytes, not the old block's size. A harness self-test (`.tmp/c-corpus/selftest`) confirmed the classifications for
`wrong`, `exit(0)`, return 0 and `budget`.

**Classes.** **agrees**: the device ends in `exit(0)` or `main` returns a value ≡ 0 (mod 256). **refused**:
`bennett-front` exits 3 with `not handled yet: …`. **fault**: a named fault the program itself raised, or a named run
error. **wrong**: the device reaches `abort()`/`exit(≠0)`, or `main` returns a value ≢ 0. **crash**: `bennett-front`
exits other than 0 or 3, `bennett check` rejects its output, or `bennett run` exits other than 0, 1 or 2. **budget**:
the 10^8-step budget ran out. **skipped**: no native reference, as above.

## The three corpora at `1e06f2f`, with musl linked (2026-11-16, night)

The front, floating-point/complex runtimes and release executor were built from this checkout at
**`1e06f2f`**, then frozen with SHA256 hashes. Musl 1.2.5 was built locally with three jobs:
**1,345 C members, no assembly omitted**. The earlier fetched GCC `04696df0` and c-testsuite
`5c727565` sources and `results-64571ac` stayed read-only. Same flags, native `-O0`/`-O2` oracle,
stdout/status comparison, 1 MiB stack, 10^8-step budget and per-process 2 GiB/no-swap cap;
`ieee/` uses `EXTRA_FLAGS=-fno-inline`. `run-all.sh` ran the three corpora sequentially, each
inside `slot.sh heavy`, **three workers** maximum. No front or executor source was changed.

Wall times inside the heavy slot, excluding its queue: GCC **1,715.70 s**, c-testsuite **252.67 s**,
`ieee/` **74.57 s**. These are shared-machine elapsed times, not a throughput comparison with the
previous run. The documentation branch was subsequently rebased on `16f71a8` (HANDOFF-only updates;
identical implementation).

| outcome | GCC | c-testsuite | GCC `ieee/` |
|---|---:|---:|---:|
| agrees | 1574 | 219 | 64 |
| refused by name | 1 | 0 | 3 |
| named fault (native passed) | 0 | 0 | 0 |
| **wrong** | 0 | 0 | 0 |
| crash | 0 | 0 | 0 |
| budget | 0 | 1 | 0 |
| skipped | 81 | 0 | 1 |

All **1,944 programs** were compared by name with `results-64571ac` using `compare.py`, including
normalized reasons and steps. Exactly **six outcome changes**, all `unreachable` faults becoming
agreement; **every other outcome and normalized reason is unchanged**. The remaining refusals are
GCC `990413-2` (inline assembly) and `ieee/` `cdivchkf`, `cdivchkd`, `cdivchkld` (their own
`ilogb`/`ilogbl` constrained floating-point operations). c-testsuite `00040` still reaches the
100,000,000-step budget. There is no new wrong-result or crash witness.

| program | old fault steps | new agreeing steps | exercised route |
|---|---:|---:|---|
| GCC `fprintf-2` | 2,309 | 58,439 | temporary name, regular-file output and reopen |
| GCC `printf-2` | 2,292 | 59,082 | temporary name, stdout redirection to a file and reopen |
| GCC `user-printf` | 2,313 | 59,145 | temporary name and file-backed formatted output |
| GCC `loop-2f` | 2,075 | 35,286 | open `/dev/zero`; then the source returns on this 64-bit host |
| GCC `loop-2g` | 2,075 | 35,286 | open `/dev/zero`; then the source returns on this 64-bit host |
| c-testsuite `00187` | 2,278 | 103,398 | create/write/close/reopen/read `fred.txt`, including printed output |

Both native optimization levels pass each moved program and agree on stdout; the new device output
and masked exit status match. The loop cases do not measure their subsequent mapping/loop paths.

**The former stopping operation was measured on all six retained old programs**, using the current
executor and a scratch harness of its public Snapshot API. Each reproduces its old `unreachable`
and exact old step count. The final `__bennett_syscall` frame contains **228 (`clock_gettime`, clock
id 0)** for `fprintf-2`, `printf-2` and `user-printf`, and **2 (`open`)** for `loop-2f`, `loop-2g` and
`00187`. The old boundary traps on `open` and has no clock case. The new C runtime supplies the
arithmetic clock used by musl's temporary-name generation, the `readlink` probe's namespace errors,
and regular files/descriptors. The new stdout/status comparisons complete the evidence for each
change; this is a runtime change, with no corpus-specific patch.

**Cross-executor check:** every one of the **1,858 programs with numeric steps** was run in both
directions: old emitted program/current frozen executor, and new emitted program/old frozen executor.
All **3,716 replays** reproduce their originating run's outcome, exit status, console and exact step count.
Thus the executor changes between these commits account for none of the observed classical-program
outcome or step deltas; those changes are in the emitted programs and their linked runtimes.

### Device steps against `64571ac`

Unchanged outcomes with numeric steps (the six newly agreeing rows are separate):

| corpus | comparable | up | down | unchanged | median extra steps | median relative change |
|---|---:|---:|---:|---:|---:|---:|
| GCC | 1,569 | 1,568 | 1 | 0 | 8 | 0.3800% |
| c-testsuite | 219 | 218 | 0 | 1 | 21 | 1.0106% |
| `ieee/` | 64 | 64 | 0 | 0 | 8 | 0.3616% |

Together: **1,850 up, one down, one unchanged** across 1,852 pairs. The decrease is GCC `complex-5`,
3,305 → 3,258 (-47); the unchanged row is `00040` at its budget. Largest relative increase:
GCC `pr15262-1`, 2,286 → 28,731 (+26,445, +1,156.8241%). Largest absolute increase:
c-testsuite `00216`, 769,434 → 801,995 (+32,561, +4.2318%).

**Representative execution counts**, measured with the same current executor on old and new
programs: each per-function sum equals the uninstrumented step count, and every per-function delta
sums to the program delta. The ten profiles cover GCC `20000113-1`, `20000914-1`, `pr15262-1`,
`complex-5` and c-testsuite `00186`.

- `20000113-1` is 2,101 → 2,109: **+4 in `__init_libc`, +4 in `__libc_start_main`**; other
  count differences merely rename generated helpers and cancel. This is the startup dispatch
  overhead, with `main` unchanged.
- The allocation cases now execute musl's **mallocng** rather than `__simple_malloc`. The file runtime
  references `free`; that archive member needs `__malloc_context`, whose member also defines the
  strong `__libc_malloc_impl`, replacing lite_malloc's weak fallback (member symbol tables checked).
  In `pr15262-1`, **24,579 of the +26,445 steps are the runtime's `zero`**: mallocng's `MAP_FIXED`
  guard-page mapping clears 4 KiB, with the remaining allocator/bookkeeping deltas summing to **+1,866**.
  `alloc_group` adds 903, `enframe` 224 and `__malloc_alloc_meta` 124; `__simple_malloc` loses its
  old 80 steps. `20000914-1` similarly adds **26,322**, of which **24,579** is `zero`.
  This cost is not the corpus's own loop or file IO.
- `complex-5` decreases **55 steps in the complex division/helper bodies**, offset by **+8 startup**,
  exactly **-47** overall. The libgcc helper uses double-precision multiply/divide paths where the
  compiler-rt helper used single-precision ones; the retained profiles show the changed helper
  counts. Both emitted programs still pass the native oracle.

- c-testsuite `00186` increases **542**, 84,808 → 85,350. Its syscall sequence is unchanged
  (one ioctl, two writev, set_tid_address and exit_group). `vfprintf` adds 240, device dispatch 256;
  console `transfer` adds 1,038 while the old `write_console` loses 992. The remaining per-function
  deltas, including descriptor checks, sum to zero, giving exactly **542**.

These are measured representative attributions, not a claim of per-site attribution for every
changed step row. Complete per-program step differences remain in `*.cmp.tsv`.

Verification at the measured implementation: **`cargo test` 413 passed / 18 ignored**;
**`front/test.sh` 178 passed / 27 ignored**; clippy all targets with warnings denied, formatting and
the tree guards clean. The first front-check command received SIGTERM (143) without a failed
assertion; its log is retained, and a full warmed rerun restricted to three CPUs passed. All three
requested corpora ran; LLVM SingleSource, extended budgets and whole-corpus reversal were not run.
No new implementation, regression test, design choice or policy change was needed.

Results stay in the testing checkout's ignored **`.tmp/corpus-night/results-1e06f2f/`**:
frozen binaries/hashes, source hashes, full `{gcc,cts,ieee}/results.tsv`, retained native/device artifacts,
complete `*.cmp.tsv` comparisons, six fault-frame probes and ten function profiles (`diagnostics/`),
and all cross-executor replay logs (`replay-old-programs/`). The diagnostic/profiling batch took 84.40 s;
the 3,716 replays took 91.11 s (both inside a heavy slot). Build/check logs and scratch tools stay in
`.tmp/corpus-night/`. No large results or fetched sources are committed.

## Complex helpers switched to libgcc (2026-11-16)

The six helpers now come from unmodified GCC 13.3.0 libgcc, the release supplying the native
reference's static archive (`rt/libgcc/VENDOR.md`). Long-double division is self-contained;
its earlier `logbl` dependency is gone. The three GCC 14.2 `ieee/` programs still refuse on
the normal musl route at their own `ilogb`/`ilogbl` `FENV_ACCESS` operations. No corpus
aggregate is changed by claiming those as passes. An explicitly diagnostic run of the
original programs, with only those pragmas removed in scratch copies of musl's exponent
routines, passes all three with empty stdout/status 0: `cdivchkf` 7,045, `cdivchkd` 7,262,
`cdivchkld` 9,238 steps (`-fno-inline`, native `-O0`/`-O2` also pass). This fixes the
compiler-rt accuracy failure exposed by that diagnostic; production completion still
requires the constrained-operation fallback. Reproduction and precise limits:
`rt/libgcc/README.md`, `rt/libgcc/exact/corpus.py`.

## Three open cost debts, measured (2026-11-16)

No compiler/runtime behavior changed for this measurement and no wrong result was found. The long-double
bisection, full endpoint table and executed instruction accounting are in `rt/softfloat/README.md`.
The measurements here use the retained `64571ac` device texts and paired `eeff78d`/`64571ac` site profiles.
A fresh lowering at `9992a99` reproduces the five pointer-cost totals exactly. Native references are the
harness's clang 18 `-O0` and `-O2` executables; stdout is compared as bytes, not just exit status.

### c-testsuite `00040`: the budget measures a large search

With musl linked and the usual 1 MiB stack, the 8-queens program returns **0 after 489,693,622 steps**
with empty stdout, equal to both native builds. Budget **489,693,622 passes**; **489,693,621 faults**.
A first run at 10^9 and a separately instrumented run at the exact boundary agree on the total. The
older non-musl measurement of 489,692,701 is a different device program, not the current passing budget.

| counted work | instructions / steps |
|---|---:|
| whole native `-O2` process, mean of 5 | 391,839,420 |
| whole native `-O0` process, mean of 3 | 873,504,691 |
| device total | 489,693,622 |
| device `chk` | 476,365,846 (97.28%) |
| device `go` | 13,325,288 (2.72%) |
| everything else, including startup, allocation and exit | 2,488 |

Native counts are retired user-mode x86 instructions, `perf stat -e cpu_atom/instructions/u -x , -r N`,
pinned to one efficient core with `taskset -c 4` on a hybrid x86-64 laptop. No multiplexing (100% counter
running time); perf reports 0.00% relative variation at its displayed precision. They include loader and
libc, omit kernel instructions, and are not cycles. Device counts are successfully executed instructions
and terminators; they are not instructions used by the Rust simulator to execute them.

The device/native `-O2` ratio is **1.2497**, and against `-O0` **0.5606**. The search calls `chk`
**1,043,102 times** and enters `go` **118,969 times**. Each `chk` scans all eight board coordinates,
adding row, column and diagonal cells: **456.68 device steps per call on average**. The loop body is visited **8,344,816 times**, exactly eight per call,
with no lowering-generated extra search. Library/runtime work is only 2,488
steps; the budget exhaustion is the program's repeated board scan, with no anomalous library routine.

For context, the **16 largest completed programs by device steps** in GCC/c-testsuite at `64571ac`
were also measured with the same native `-O2` counter (three repeats each). Their ratios range
**0.5990–13.3496** (median **1.8678**): 1.2497 is ordinary in this measured sample.
This is not a native-instruction census of the whole corpus. The README pipeline keeps `noinline` where
native `-O2` does not, and native glibc may use vector/assembly string routines; these differences explain
why such ratios cannot by themselves diagnose a lowering fault or be read as simulation slowdown.

| program | device steps | native `-O2` instructions | ratio |
|---|---:|---:|---:|
| gcc `strncmp-1` | 34,165,339 | 3,166,554 | 10.7894 |
| gcc `vla-dealloc-1` | 20,002,081 | 24,676,920 | 0.8106 |
| gcc `20040811-1` | 20,002,081 | 24,676,918 | 0.8106 |
| gcc `pr43220` | 19,002,081 | 21,676,909 | 0.8766 |
| gcc `strcmp-1` | 12,610,651 | 1,693,236 | 7.4477 |
| gcc `memcpy-2` | 11,257,347 | 5,884,141 | 1.9132 |
| gcc `strcpy-1` | 10,735,772 | 5,891,024 | 1.8224 |
| gcc `memcpy-1` | 9,091,144 | 1,562,402 | 5.8187 |
| gcc `arith-rand-ll` | 4,052,427 | 3,322,525 | 1.2197 |
| gcc `pr91137` | 3,496,580 | 1,123,044 | 3.1135 |
| gcc `pr20621-1` | 2,361,399 | 176,889 | 13.3496 |
| cts `00041` | 1,639,509 | 2,737,137 | 0.5990 |
| gcc `pr28982b` | 1,586,831 | 178,416 | 8.8940 |
| gcc `pr51581-2` | 1,435,740 | 1,066,868 | 1.3458 |
| gcc `memset-1` | 1,393,212 | 677,642 | 2.0560 |
| gcc `pr51581-1` | 1,386,588 | 832,882 | 1.6648 |

### Full pointer-call checking: the worst five GCC relative increases

Ranked by `(new-old)/old`, unchanged successful outcomes only. Paired site-counter sums equal Stats and
the uninstrumented totals in every case. The table gives **extra executed instructions**, not static code
size. The branch column includes constant-condition `br 0, ...` dispatch; a one-target `br` counts as a jump.

| program | old → new steps | change | compare | branch | jump | binary | select |
|---|---:|---:|---:|---:|---:|---:|---:|
| `bcp-1` | 2,118 → 2,580 | +462 / 21.8130% | 146 | 123 | 22 | 55 | 116 |
| `20021118-2` | 2,301 → 2,432 | +131 / 5.6932% | 43 | 62 | 13 | 5 | 8 |
| `pr101188` | 2,083 → 2,166 | +83 / 3.9846% | 13 | 51 | 11 | 0 | 8 |
| `941014-2` | 2,277 → 2,353 | +76 / 3.3377% | 10 | 44 | 9 | 0 | 13 |
| `pr34768-2` | 2,066 → 2,133 | +67 / 3.2430% | 6 | 44 | 9 | 0 | 8 |

Each row sums to its step delta, with no increase in executed indirect calls. In `bcp-1`, **238** extra
steps are in `main`, **224** in musl; `20021118-2` has 36 in `t1`, 51 in `t2`, 44 in musl;
`pr101188` has 24 in `testfn`, 59 in musl; `941014-2` has 3 in `f`, 3 in `default_malloc`, 70 in startup/exit;
`pr34768-2` has all 67 in musl. The cause is target dispatch against address-taken functions with other
prototypes, plus control/select scaffolding that survives when emission folds an alias comparison to false.

**Per call, comparisons versus candidates.** `N × C/K` means N executed calls, C executed compare
instructions each, K distinct address-taken candidates tested by the lowered guard. K comes from the
front's `--emit-llvm` pointer comparisons (including constant expressions); C comes from executed device
sites. This excludes unexecuted constructor/destructor-array loops and signal dispatch, which have static
guards but no visits in these runs. It includes musl aliases which end up at constant function addresses,
and the guarded, eventually direct call of `libc_start_main_stage2`.

| program | application / allocator calls: N × C/K | startup/exit calls: N × C/K |
|---|---|---|
| `bcp-1` | 9 × 4/4; 3 × 14/14; 2 × 17/17 | 2 × 0/23; 1 × 18/18; 1 × 16/16; 6 × 0/17 |
| `20021118-2` | 2 × 9/9; 2 × 8/8; 1 × 7/7 | 2 × 0/7; 2 × 1/1; 6 × 0/3 |
| `pr101188` | 1 × 9/9; 1 × 2/2 | 2 × 0/8; 2 × 1/1; 6 × 0/5 |
| `941014-2` | 2 × 0/2 (`malloc` aliases) | 2 × 0/14; 2 × 5/5; 5 × 0/3 |
| `pr34768-2` | 1 × 0/0 (correctly typed `test` call) | 2 × 0/8; 2 × 3/3; 6 × 0/5 |

For example, `bcp-1`'s application calls test 112 candidates in 112 comparisons; the complete run visits
294 candidate checks but executes only 146 compares. Constant-address equality tests become literal 0
in the emitter, leaving `br 0` and chains such as `select i1 0, 1, 0` in the device text. Thus a call with
zero compare steps can still pay many dispatch steps. In `__init_libc`, two 23-candidate guards cost
48 extra steps with **zero** executed compares. This is missed by counting `icmp` alone.

**The two cheaper schemes are counting models, not implemented compilers.** Retain the full current
guard only for unprototyped (LLVM variadic-type) pointer calls, removing typed guards and doing no new
optimization: these runs retain only the guard on the `__stdio_exit` alias (18/4/6/0/6 extra steps).
The destructor-array unprototyped calls have zero visits; `941014-2` resolves stdio exit directly.
`linked.ll` records which calls are unprototyped before lowering, so the designation is not guessed from
the device's erased signature. This is the same kind of restricted policy as the handoff's earlier +11
experiment, with different candidate sets. It leaves typed calls through incompatible widths at
`bad_indirect` and is not full native ABI coverage.

The uniform-signature wrapper proposal can remove target comparisons. Its measurable payload is a
store plus load for every 64-bit argument/result word, and one extra call/return pair per surviving
indirect call if each wrapper calls its target. N/A/R below are executed indirect calls / supplied
argument words / declared result words, counted from the old device profiles. All those widths fit one
word in these five programs. Constant known direct calls (including stage2) are kept direct in this model.

| program | unprototyped-only: extra / modeled total steps | wrapper N/A/R | argument/result store+load steps: 2(A+R) | extra wrapper call+return: 2N |
|---|---:|---:|---:|---:|
| `bcp-1` | 18 / 2,136 | 23 / 10 / 15 | 50 | 46 |
| `20021118-2` | 4 / 2,305 | 14 / 12 / 1 | 26 | 28 |
| `pr101188` | 6 / 2,089 | 11 / 8 / 2 | 20 | 22 |
| `941014-2` | 0 / 2,277 | 10 / 7 / 3 | 20 | 20 |
| `pr34768-2` | 6 / 2,072 | 10 / 5 / 2 | 14 | 20 |

These wrapper columns are **traffic and call counts under an explicit model, not measured end-to-end
step totals or guaranteed savings**. They omit address arithmetic, register-image allocation, alignment,
argument/result casts, checks for undetermined ABI bits and effects of reoptimization. Unused result
transfers could disappear; some calls could fold to direct calls. A reusable image must also survive
nested/recursive calls. Today memory writes constrain coherent calls, so this model does not establish
that the proposed ABI is usable there. No policy is selected here.

### Reproducing the counting

`profile-counts.py after.profile.tsv --before before.profile.tsv --llvm lowered.ll` prints instruction
deltas by function and distinct static candidate groups. Without `--before` it reports absolute counts,
including indirect-call argument/result words. Its input TSV columns are `function`, `block`, `site`,
`count`, `operation`: sites are zero-based, with the terminator after the block's instructions. The
scratch corpus profiler samples the active function/block/site before `Executor::step`, increments only
when Stats.steps advances, and checks the sum against Stats. It is for these classical runs with no
world splits, quantum operations, reversal or region execution. Do not interpret static candidate groups
as executed calls: use the site counters and inspect the device text for folded alias tests. The script
reads the artifacts only; no front or executor change is required to analyze them.

## The three corpora at `64571ac`, with musl linked (2026-11-16)

Frozen front, floating-point/complex runtimes and release executor built at **`64571ac`**, with musl
1.2.5 built locally (1,345 C members). Same read-only sources, flags, native `-O0`/`-O2` oracle,
stdout/status comparison, 1 MiB stack and 10^8-step budget as `eeff78d`; `ieee/` again uses
`EXTRA_FLAGS=-fno-inline`. `run-all.sh` ran the corpora sequentially, **three workers** maximum.
Wall times: GCC **602.85 s**, c-testsuite **80.52 s**, `ieee/` **29.32 s**. These are shared-laptop
wall times with different worker counts, not a throughput comparison with the previous run.

| outcome | GCC | c-testsuite | GCC `ieee/` |
|---|---:|---:|---:|
| agrees | **1,569** | **218** | **64** |
| refused by name | 1 | 0 | 3 |
| named fault (native passed) | 5 | 1 | 0 |
| **wrong** | **0** | **0** | **0** |
| crash | 0 | 0 | 0 |
| budget | 0 | 1 | 0 |
| skipped | 81 | 0 | 1 |

All **1,944 programs** were compared by name with `results-eeff78d`, including normalized reasons and
steps (`compare.py`; only diagnostic source locations are omitted). Exactly two outcome changes:

| program | `eeff78d` | `64571ac` | measured reason |
|---|---|---|---|
| GCC `pr67037` | `bad_indirect`, 2,048 steps | agrees, 2,139 steps | the unprototyped pointer call passes an extra argument; the new call lowering drops it before calling the fixed-arity target |
| c-testsuite `00025` | refused at the mismatched `strlen` prototype | agrees, 2,084 steps | the program declares `int strlen(char *)`; lowering now accepts it, and optimization folds `main` to `ret 0` (no executed `strlen` remains) |

Both native builds pass; their retained new device programs return 0. The old fault/refusal artifacts,
new device programs and executed-site measurements are retained with the results. Every other outcome and normalized reason is
unchanged: GCC's inline assembly refusal and five file-system faults; c-testsuite's `fopen` fault and
8-queens budget; the three `ieee/` complex-division refusals under `FENV_ACCESS`. No new wrong-result or
crash witness was needed.

### Device steps against `eeff78d`

The following compares **unchanged outcomes with numeric steps**; the two newly agreeing programs above
are separate (one never ran before, the other previously stopped at a fault). Percentages are computed per
program as `100 * (new - old) / old`; the median includes the unchanged budget row.

| corpus | comparable | up | down | unchanged | median extra steps | median relative change | largest relative change |
|---|---:|---:|---:|---:|---:|---:|---|
| GCC | 1,573 | 1,573 | 0 | 0 | +43 | +2.0408% | `bcp-1`: 2,118 → 2,580, **+21.8130%** |
| c-testsuite | 219 | 218 | 0 | 1 | +30 | +1.4648% | `00189`: 4,946 → 5,103, **+3.1743%** |
| `ieee/` | 64 | 64 | 0 | 0 | +43 | +1.8150% | `fp-cmp-5`: 4,231 → 4,633, **+9.5013%** |

Together: **1,855 up, none down, one unchanged** (the 10^8-step budget of `00040`), median **+43 steps /
+2.0329%** across the 1,856 comparable programs. The largest absolute increase is c-testsuite `00186`:
83,962 → 84,808 (**+846**, +1.0076%), its twenty `sprintf`/`printf` iterations.

**Attribution was measured for every program with steps.** A second run used the frozen `eeff78d`
front and its compiler runtimes, the same musl sources/build, and the **current executor**. All 1,944
outcomes, normalized reasons and steps exactly reproduced `results-eeff78d`. Thus the executor's address
gates and deferred checks add no device instructions on these classical programs. The only production
front change between the measured commits is the prototype-call lowering (`329ef7a`).

For each of the **1,857 programs with numeric steps in both runs** (including `pr67037`'s old fault), a
scratch copy of the current executor counted successful instructions and terminators by function/block/site
before each step. Each counter sum was checked against Stats and both uninstrumented runs; each function
delta sums exactly to the program delta. All 3,714 profile outcomes match, and successful-run stdout matches
native byte for byte. Of these programs, **1,736 change only in musl startup/exit functions**; 121 also
change elsewhere. The full function attribution is retained per program, rather than inferred from names.

- The common **+30** is `__init_libc` +12, `exit` +9, `libc_exit_fini` +3, `libc_start_init` +3 and
  `libc_start_main_stage2` +3 (measured on GCC `20000121-1`). The common **+42** adds +14/+12/+4/+4/+6
  respectively and `__libc_start_main` +2 (`20000113-1`). The exact overhead varies with the module's
  address-taken functions and optimized dispatch; GCC has 558 rows at +42 and 745 at +43.
- **`bcp-1`, the largest relative increase:** all fourteen correctly typed calls through its volatile
  function-pointer tables still execute. `main` grows **57 → 295 steps (+238)**: +112 comparisons,
  +71 conditional branches, +41 binary operations and +14 jumps, with the same fourteen loads and
  indirect calls. Its larger address-taken set also raises musl dispatch by **224**: `__init_libc` +48,
  `__libc_start_main` +36, `exit` +54, fini +18, init +18 and stage2 +50. Together exactly **+462**.
  These are pointer-dispatch checks, including their effect on runtime calls, not extra floating-point work.
- **`00186`, the largest absolute increase:** `vfprintf` contributes **740** (+380 comparisons,
  +340 conditional branches, +20 jumps; its twenty indirect calls are unchanged); `__fwritex` adds 11,
  `close_file` 34 and startup/exit 61: exactly **846**. The twenty formatted-output iterations amplify
  dispatch in musl. **`00189`**, c-testsuite's largest relative case, adds 15 in `main`, 8 in `vfprintf`,
  11 in `__fwritex`, 56 in `close_file` and 67 in startup/exit: exactly **157**.
- **`fp-cmp-5`**, `ieee/`'s largest relative and absolute increase: `one_test` keeps the same 72 indirect
  calls, adding 144 comparisons, 144 conditional branches and 72 jumps (**+360**); startup/exit adds
  **42**: exactly **402**. Its floating-point helper bodies have unchanged executed counts.
- **`00040`'s unchanged budget is a cutoff, not unchanged work**: the new prefix executes 50 more
  instructions; `go` and `chk` each execute 25 fewer before both runs stop at 100,000,000 steps.
  Some individual function counts also decrease through optimization (`20210505-1`, `pr42614`,
  `00216`), but no completed program's total decreases.

The two outcome moves are distinguished from cost: the old `pr67037` still faults with the current
executor; the new dispatch recognizes `f` and drops its extra argument (the target body is unchanged).
`00025` is compilation acceptance followed by a folded check, not an executed `strlen` ABI test: its
emitted `main` is literally `ret 0`, with all 2,084 steps outside it.

Results stay in the testing checkout's ignored **`.tmp/corpus-2/results-64571ac/`**: frozen binaries and
hashes, source commit, complete `{gcc,cts,ieee}/results.tsv`, every native/device artifact, per-program
`*.cmp.tsv` comparisons and `*.attribution.tsv` executed-function deltas. The old-front replay and paired
site profiles are in **`.tmp/corpus-2/replay-eeff78d/`**; build/check logs and scratch profiling code are in
`.tmp/corpus-2/`. Baseline results and fetched sources were read-only throughout.

## The three corpora at `eeff78d`, with musl linked (2026-11-16)

Frozen copies of `bennett-front`, both compiler runtimes and the release executor built at `eeff78d`, with
musl 1.2.5 built locally from the same tree. The fetched sources and `results-8bbb56c` were read-only.
`run-all.sh` ran each corpus with four workers, `MUSL_LIBDIR` set, the default 10^8-step budget and 1 MiB
stack, and `EXTRA_FLAGS=-fno-inline` for `ieee/`. Wall times: GCC 486.69 s, c-testsuite 87.65 s, `ieee/`
16.88 s. Results, frozen binary hashes and complete per-program comparisons are retained under
`.tmp/front-test/results-eeff78d/`; `gcc-moved/` retains native/device outputs and programs for the eight
changed cases. `KEEP=0` on the whole run keeps each classification and all wrong/crash artifacts.

| outcome | GCC | c-testsuite | GCC `ieee/` |
|---|---:|---:|---:|
| agrees | **1,568** | **217** | **64** |
| refused by name | 1 | 1 | 3 |
| named fault (native passed) | 6 | 1 | 0 |
| **wrong** | **0** | **0** | **0** |
| crash | 0 | 0 | 0 |
| budget | 0 | 1 | 0 |
| skipped | 81 | 0 | 1 |

Compared **every program**, including reasons and steps, with `8bbb56c` using `compare.py old/results.tsv
new/results.tsv`; the comparison omits diagnostic source locations, which depend on the source root.
Exactly eight GCC programs move, all refused to agreeing, and their retained reruns reproduce each result
and step count:

| program | measured old refusal | measured new steps | what the accepted program tests |
|---|---|---:|---|
| `20030323-1` | `llvm.returnaddress` | 2,048 | compilation of 100 `retaddr`s; `main` is `ret 0`, none executed |
| `20030811-1` | `llvm.returnaddress` | 2,048 | compilation of 3 `retaddr`s; `main` is `ret 0`, none executed |
| `pr17377` | `llvm.returnaddress` | 2,149 | the executed return-address check (one site across repeated calls) |
| `20210505-1` | `longjmp` without a definition | 2,059 | library jump; generated program contains `setjmp` and `longjmp` |
| `pr56982` | `setjmp` without a definition | 2,074 | library jump; generated program contains `setjmp` and `longjmp` |
| `built-in-setjmp` | `llvm.eh.sjlj.longjmp` | 2,161 | built-in jump; generated program contains `setjmp` and `longjmp` |
| `pr84521` | `llvm.eh.sjlj.longjmp` | 2,122 | built-in jump; generated program contains `setjmp` and `longjmp` |
| `pr92904` | variadic argument aligned to more than 16 bytes | 67,967 | aligned variadic argument, now placed where clang reads it |

All other **1,648 GCC, 220 c-testsuite and 68 `ieee/` rows are unchanged**, including steps. Thus the tail
fix and the executor's mark/rewind, worlds and overlay changes introduce no measured corpus regression.
The remaining refusals/faults are the same: GCC inline assembly (`990413-2`), five file-system faults and
`pr67037`'s extra unprototyped argument; c-testsuite's mismatched `strlen` prototype, `fopen` fault and
8-queens step budget; the three complex-division `ieee/` programs under `FENV_ACCESS`.

## Independent by-value and variadic testing pass (2026-11-16)

At `eeff78d` (the tail-mark fix `cee23f8` and over-aligned variadics `eeff78d`),
`front/tests/tests/front_call_independent.rs` compares executed native C with the device:

- **3,240 exact result words**: 27 struct layouts spanning the ABI size boundaries and alignments 1 through
  16,384, eight inputs, direct/indirect/sibling/recursive calls and mutation of a local by-value copy, from
  `-O0`, `-O2` and `--taint-all`. Only initialized fields are read; no padding or signed-overflow oracle.
- **720 exact result words**: ten register prefixes, eight inputs, the same three lowering modes, baseline,
  `-mavx2` and `-mavx512f`. Mixed 32/64/256/4096-aligned structs, 16/32/64-byte vectors, `long double`,
  unsigned `__int128`, promoted floats and integers, an aligned named parameter, partial consumption followed
  by `va_copy`, and lists passed on. Native `-O0` and `-O2` agree; native AVX2 agrees too. This CPU lacks
  AVX512F, so AVX-512 device lowering is compared with the same C executed natively without AVX-512 instructions.
- **240 additional exact words** at 16,384-byte variadic alignment (LLVM's largest valid alignment), across
  the ten register prefixes, eight inputs and all three lowering modes.
- **96 controlled branches and amplitudes**: four by-value shapes, eight inputs in superposition, all three
  lowering modes; all accepted and equal to native values with the expected positive amplitudes.
- With musl built, **480 identical printed words** from the variadic matrix (six builds, 2,660,362 steps at
  `-O0`, 2,612,654 at `-O2`) and **12 identical stdout/status comparisons** passing a cursor on to
  `vprintf`/`vsnprintf` after aligned objects (41,802 steps at `-O0`, 41,792 at `-O2`; both taint modes and
  all three ISA settings). These two tests are ignored by default because they need the separate musl build.
- `musttail` with a by-value argument is refused by name.

No new wrong result. Sensitivity check: the same new by-value test against the saved `8bbb56c` front passes
all 960 `-O0` words of the then-24-shape matrix, then fails at `-O2` on the 17-byte struct, direct call,
input 0: device 0, native 6,046,364,335,294,611,224. The current front agrees on it. This is the already-fixed tail-mark bug, so its
regression runs normally. The sources are `front_call_independent.c`, `front_vararg_independent.c`,
`front_call_controlled.c` and `front_vararg_printf.c` in `front/tests/c/`. Run the extended musl checks with
`cargo test -p bennett-front-tests --test front_call_independent -- --include-ignored` after
`python3 rt/musl/build.py --jobs 3`.

## The programs that waited on calls through another prototype (2026-11-16)

After calls through a prototype that differs from the callee's definition were made to read what native
x86-64 reads ([Calls through a prototype](../../docs/design/front.md#calls-through-a-prototype)), only the two programs that waited on it were
run again, with `run-one.sh` (binaries built from the job's tree and copied), with musl linked (`MUSL_LIBDIR`)
and without the library (`rt.c`), and each also with `OPTNONE=1`:

| program | before (`a155611`) | with musl | without the library |
|---|---|---|---|
| `pr67037` (an unprototyped pointer call with an extra argument) | named fault `bad_indirect` | agrees (2,139 steps) | agrees (47 steps) |
| `00025` (`int strlen(char *)` against `size_t strlen(const char *)`) | refused: a call through a mismatched prototype | agrees (2,084 steps) | agrees (1 step) |

With `OPTNONE=1` all four agree. A sample of 43 other GCC programs with unprototyped declarations or
pointers (every eighth match of a `grep` for them; two more are skipped natively), with musl, against the
front at `a155611`: no outcome changed, and each takes 30 to 54 more steps, the comparisons that musl's
startup and exit now make at their calls through pointers.

## Independent prototype-call testing pass (2026-11-16)

Testing `329ef7a` on `aeaa0e4`, with clang 18 on x86-64 and executed native `-O0` and `-O2`
references: **no new wrong answer found**. No implementation changes.

- `front/tests/tests/proto_independent.rs`: **2,880 exact native/device result words**, 24 shapes,
  eight inputs, five call paths (cast, volatile pointer, table, unprototyped pointer and correctly typed
  control), from `-O0`, `-O2` and `--taint-all`. Includes 576 correctly typed controls, separate GP/SSE
  register sequences with both spilling, missing unread arguments, signed/unsigned 8/16/32/64/128-bit
  integers, by-value and memory results, `long double`, two-register and mixed-class results, packed
  floats, variadic/fixed calls both ways, recursion and a K&R definition. All native modes agree with
  the correctly typed control. The class-reordering shapes use pointers because direct same-size
  class swaps have the documented native optimisation disagreement.
- **72 coherent branch values and amplitudes** match native basis values, using a biased rotation,
  for integer narrowing, a two-register result and recursion. An unknown indirect table's effects are
  refused by name in all three modes, as ordinary indirect calls under qubit control are today.
- Additional generated probes: **367 native-stable sources, 1,101 device runs** across the three modes:
  988 matching results, 107 named faults, six named refusals; no wrong result or crash. Another 25 sources
  excluded for native optimisation disagreements. Includes every integer width and signedness, negative
  narrow extensions, stack arguments, five small-aggregate layouts at the GP/SSE register boundaries,
  8/16/32-byte vectors, aliases and memory-layout mismatches. Undetermined reads are checked only for
  a named stop; agreement of native builds alone does not establish that unset bits are determined.
- A **27-program sample**, 20 GCC and seven c-testsuite, all agrees with musl linked; native status and
  stdout checked at both optimisation levels. Includes `pr67037` (2,139 steps), `00025` (2,084),
  `pr92904`, `va-arg-1/10/23`, struct returns, jumps and floating-point programs. No whole corpus run.
- `rt/musl/tests/proto-independent.c`: libc result casts (`div`, `ldiv`, `strtol`), fixed prototypes
  calling `snprintf`/`printf`, and `qsort` callbacks exchanging pointers/integers or omitting an unread
  parameter. Native `-O0`/`-O2` both return 0 and print the same 74 bytes; both device builds agree.
  The separate musl suite passes all 37 checks (102.46 s, shared host).

The existing prototype matrix and named-refusal/fault tests also pass. These are sampled executed
witnesses, not a claim to have exhausted the call space. The conservative refusals documented above remain.

## The program that waited on over-aligned variadic arguments (2026-11-16)

After variadic arguments aligned to more than 16 bytes were placed where clang's `va_arg` reads them
([Variadic functions](../../docs/design/front.md#variadic-functions)), only GCC `pr92904` was run again, with `run-one.sh` (binaries built
from the job's tree and copied), with musl linked (`MUSL_LIBDIR`) and without the library (`rt.c`):

| program | before (`8bbb56c`) | with musl | without the library |
|---|---|---|---|
| `pr92904` | refused: a variadic argument aligned to more than 16 bytes | agrees (67,967 steps) | agrees (65,918 steps) |

The same with `OPTNONE=1`: agrees (without the library in 28,385 steps). Natively it passes at `-O0` and `-O2`.

## The programs that waited on the return address (2026-11-15)

After `llvm.returnaddress` became the device's `retaddr` ([Return addresses](../../docs/design/device.md#return-addresses-__builtin_return_address)), only the
three GCC programs refused on it were run again, with `run-one.sh` one at a time (binaries built from the job's
tree and copied), with musl linked (`MUSL_LIBDIR`) and without the library (`rt.c`):

| program | before | with musl | without the library |
|---|---|---|---|
| `20030323-1` | refused: `llvm.returnaddress` | agrees (2,048 steps) | agrees (1 step) |
| `20030811-1` | refused: `llvm.returnaddress` | agrees (2,048 steps) | agrees (1 step) |
| `pr17377` | refused: `llvm.returnaddress` | agrees (2,149 steps) | agrees, `exit(0)` (108 steps) |

The same with `OPTNONE=1`: all three agree (`pr17377` without the library in 13 steps: the front's optimiser
may inline a function clang -O0 marked `noinline` only because of `optnone`). The first two only need the
return address to compile (their functions are never called); `pr17377` checks that one site gives one address
across five calls. With nothing else changed, GCC with musl would be 1,567 agree and 2 refused (inline assembly
1, an over-aligned variadic argument 1).

## The programs that waited on `setjmp` and `longjmp` (2026-11-15)

After `setjmp` and `longjmp` became device instructions ([Non-local jumps](../../docs/design/device.md#non-local-jumps-setjmp-longjmp)), only the four
GCC programs refused on them were run again, with `run-one.sh` one at a time (binaries built from the job's
tree and copied), with musl linked (`MUSL_LIBDIR`) and without the library (`rt.c`):

| program | before (`8bbb56c`) | with musl | without the library |
|---|---|---|---|
| `20210505-1` | refused: `longjmp` has no definition | agrees (2,059 steps) | agrees (10 steps) |
| `pr56982` | refused: `_setjmp` (with musl: `setjmp`) has no definition | agrees (2,074 steps) | agrees, `exit(0)` (33 steps) |
| `built-in-setjmp` | refused: `llvm.eh.sjlj.longjmp` | agrees (2,161 steps) | agrees, `exit(0)` (130 steps) |
| `pr84521` | refused: `llvm.eh.sjlj.longjmp` | agrees (2,122 steps) | agrees (73 steps) |

The same with `OPTNONE=1` (the test's functions as clang -O0 wrote them): all four agree. With nothing else
changed, GCC with musl would be 1,564 agree and 5 refused (`llvm.returnaddress` 3, inline assembly 1, an
over-aligned variadic argument 1).

## The three corpora at `8bbb56c`, with the C library linked (2026-11-15)

Same method as the next section, at `8bbb56c`: `6418e6b` (fresh names and debug locations without rescanning) and
`8bbb56c` (an aggregate of at most 128 bits of integer and float fields is returned as one integer instead of
through memory; the always-inline of runtime routines that return an aggregate, `a9ce585`, removed) on top of
`b961292`. Wall time: GCC 267 s, c-testsuite 36 s, `ieee/` 13 s. Compared per program with `b961292`:

| outcome | GCC | c-testsuite | GCC `ieee/` |
|---|---:|---:|---:|
| agrees | **1,560** | **217** | **64** |
| refused by name | 9 | 1 | 3 |
| named fault (native passed) | 6 | 1 | 0 |
| **wrong** | **0** | **0** | **0** |
| crash | 0 | 0 | 0 |
| budget | 0 | 1 | 0 |
| skipped | 81 | 0 | 1 |

No program changed outcome or detail (the three `ieee/` refusals differ only in the exported tree's path), so the
per-reason table of the next section stands. Forty programs that agree both times changed step count:

- 25 GCC programs got cheaper, by 1 to 128 steps; the largest are `960512-1` (2,176 to 2,048), `pr85582-3`
  (2,275 to 2,149), `20030613-1` (2,101 to 2,048), `pr85582-2` (2,131 to 2,089).
- 15 got dearer, all of them programs using `long double` or formatting a floating-point value through musl's
  `printf`, plus `20070614-1` (`__mulsc3`, 3,662 to 3,672): GCC `960215-1` (3,673 to 4,052), `regstack-1`
  (3,954 to 4,354), `960513-1` (2,676 to 2,776), `20030914-1` (4,427 to 4,555), `struct-ret-1` (28,992 to
  29,610), `930513-1`, `920501-8`, `stdarg-2`; c-testsuite `00204` (1,062,821 to 1,089,594), `00174` (49,778 to
  50,744), `00195` (7,563 to 7,769), `00175` (23,518 to 23,638); `ieee/` `920810-1` (+9), `20010226-1` (+8).
  Several are now above their count before `a9ce585` (the run before the next section): `960215-1` 3,863,
  `regstack-1` 4,145, `struct-ret-1` 29,112, `00204` 1,068,923, `00174` 50,015. `20020413-1` is back at its
  count before `a9ce585` (3,298).

## The three corpora at `b961292`, with the C library linked (2026-11-15)

The method of "Results with the C library linked" below: the tree at `b961292` exported with `git archive`,
`bennett-front` with its float and complex runtimes and the release `bennett` copied from builds of the same
sources, the library built from the exported tree, 6 programs in parallel, `ieee/` with `EXTRA_FLAGS=-fno-inline`.
Wall time: GCC 372 s, c-testsuite 30 s, `ieee/` 10 s. Compared per program with the previous run: `72807c5`
plus the init/fini bounds change (`713d996`), before the front inlined runtime routines that return an
aggregate (`a9ce585`), the 128-bit conversions and the complex helpers (`cd2d920`):

| outcome | GCC | c-testsuite | GCC `ieee/` |
|---|---:|---:|---:|
| agrees | **1,560** (was 1,557) | **217** | **64** |
| refused by name | 9 (was 12) | 1 | 3 |
| named fault (native passed) | 6 | 1 | 0 |
| **wrong** | **0** | **0** | **0** |
| crash | 0 | 0 | 0 |
| budget | 0 | 1 | 0 |
| skipped | 81 | 0 | 1 |

Three programs changed outcome, all from refused to agrees: GCC `20070614-1` (`__mulsc3`, 3,662 steps) and
`complex-5` (`__divsc3`, 3,263 steps) through the complex helpers, and `pr49218` (`float` to `i128`, 2,233
steps) through the 128-bit conversions. Every other program has the same outcome and detail. Fifteen that agree
both times changed step count, all programs using `long double` or formatting a floating-point value through
musl's `printf` (which computes in `long double`): GCC `20020413-1`, `20030914-1`, `920501-8`, `930513-1`,
`960215-1`, `960513-1`, `regstack-1`, `stdarg-2`, `struct-ret-1`; c-testsuite `00174`, `00175`, `00195`,
`00204`; `ieee/` `20010226-1`, `920810-1` (largest: `00204` 1,068,923 to 1,062,821; `960215-1` 3,863 to 3,673).

What still does not run, per reason:

| corpus | refused or faulted | programs |
|---|---|---:|
| GCC | `llvm.returnaddress` (`20030323-1`, `20030811-1`, `pr17377`); agree since, run alone (section above) | 3 |
| GCC | `llvm.eh.sjlj.longjmp` (`built-in-setjmp`, `pr84521`); agree since, run alone (section above) | 2 |
| GCC | `longjmp` (`20210505-1`), `setjmp` (`pr56982`): musl's are x86-64 assembly, not built; agree since, run alone | 2 |
| GCC | inline assembly (`990413-2`) | 1 |
| GCC | a variadic argument aligned to more than 16 bytes (`pr92904`); agrees since, run alone (section above) | 1 |
| GCC | named fault `unreachable`: no file system (`printf-2`, `user-printf`, `fprintf-2`, `loop-2f`, `loop-2g`) | 5 |
| GCC | named fault `bad_indirect`: unprototyped call with an extra argument (`pr67037`); agrees since, run alone (section above) | 1 |
| c-testsuite | a call through a mismatched prototype of `strlen` (`00025`); agrees since, run alone (section above) | 1 |
| c-testsuite | named fault `unreachable`: `fopen` (`00187`) | 1 |
| c-testsuite | the 10^8-step budget (`00040`) | 1 |
| `ieee/` | `cdivchkf`, `cdivchkd`, `cdivchkld`: musl's `ilogb.c`, `ilogbl.c` under `FENV_ACCESS` | 3 |

The first pass of the GCC run reported `20070614-1` and `complex-5` as crashes ("cannot read the
complex-arithmetic runtime"): the front now loads `complex-runtime.bc` beside its binary, and it had not been
copied with the others. With it copied, those two were run again with the same binaries and library.

## The programs that waited on the complex helpers (2026-11-15)

After compiler-rt's complex multiply and divide helpers were vendored (since replaced by libgcc; `rt/libgcc`), only the programs
refused for want of them were run again, with `run-all.sh` on a directory holding just them, 3 at a time,
with musl linked (`MUSL_LIBDIR`) and without:

| program | before | with musl | without the library |
|---|---|---|---|
| GCC `20070614-1` | refused: `__mulsc3` | agrees (3,662 steps) | agrees (1,613 steps) |
| GCC `complex-5` | refused: `__divsc3` | agrees (3,263 steps) | agrees (1,222 steps) |
| `ieee/` `cdivchkf` | refused: `__divsc3` (with musl: at `ilogb`) | refused at musl's `ilogb.c` (`FENV_ACCESS`) | refused: `ilogb` has no definition |
| `ieee/` `cdivchkd`, `cdivchkld` | refused at musl's `ilogb.c`, `ilogbl.c` | unchanged | refused: `ilogb`, `ilogbl` have no definition |

The three `cdivchk` programs call `ilogb` themselves. Given a test-only `ilogb` computed from the bits, all
three abort on the device (status 134), as they do natively when built with `clang --rtlib=compiler-rt`:
compiler-rt's division misses their accuracy bound, libgcc's (the native reference here) meets it
(historical compiler-rt experiment; current libgcc results: `rt/libgcc/README.md`).

## Results with the C library linked (musl 1.2.5, 2026-11-15)

Each program is linked with the musl runtime (`rt/musl/link.py`: the program, musl's own startup and exit code,
the archive members a static linker would pull, and the device's system calls), run from
`__bennett_entry`, and compared with the native program on exit status **and standard output**. Native is
clang 18 with the system's glibc; its stdout goes to a file and its stdin is `/dev/null`, as the device's
console and empty stdin. Set `MUSL_LIBDIR` to a library built by `rt/musl/build.py` to select this mode in
`run-one.sh`; without it the harness is the one described below (`rt.c`, exit status only). In this mode a
program's own `abort()` or `exit(n)` reaches musl, so a failing self-check is a status other than 0 (abort's
is 134); variants A and B build the same program, so a fault the program raises is reported as a fault. Programs whose native stdout differs between `-O0` and
`-O2` are skipped (one GCC program). An "agrees" with output that differs from native is counted as wrong.

Method: the tree at `6da7ef6` exported with `git archive`, `bennett-front` and its float runtime and the
release `bennett` copied from builds of the same sources, the library built from the exported tree; 6
programs in parallel. The baseline is the same snapshot without the library. Wall time with the library:
GCC 321 s, c-testsuite 49 s, `ieee/` 14 s (baseline 276 s, 18 s, 8 s, measured before `zero N`). Two earlier
runs of this work, before it moved onto the constructor-order change and `zero N`, gave the same outcome and
detail for every program: one before the `fenv` change (which no corpus program uses) and one after it, whose
step counts are also unchanged now (its wall time was GCC 492 s, c-testsuite 66 s, `ieee/` 18 s). A run
after the init/fini bounds were kept undefined through the optimiser ([front-end note](../../docs/design/front.md#other-front-end-decisions)) gave the same
totals and the same refusal and fault detail (GCC 323 s, c-testsuite 53 s, `ieee/` 21 s); the one GCC program
with a constructor (`20001229-1`) and a musl `printf` hello world (3,718 steps) lower to the same device text
as before it.

| outcome | GCC: baseline | with musl | c-testsuite: baseline | with musl | GCC `ieee/`: baseline | with musl |
|---|---:|---:|---:|---:|---:|---:|
| agrees | 1,521 | **1,557** | 151 | **217** | 58 | **64** |
| refused by name | 52 | 12 | 68 | 1 | 9 | 3 |
| named fault (native passed) | 1 | 6 | 0 | 1 | 0 | 0 |
| **wrong** | **0** | **0** | **0** | **0** | **0** | **0** |
| crash | 1 | 0 | 0 | 0 | 0 | 0 |
| budget | 0 | 0 | 1 | 1 | 0 | 0 |
| skipped | 81 | 81 | 0 | 0 | 1 | 1 |

No program moved from agrees to anything else. GCC: 35 refusals now agree, 5 became named faults, 12 stay
refused, and the crash (`20051113-1`, LLVM's dead-store-elimination bug of cause 1) does not occur when musl's
string functions are linked in place of `rt.c`'s loops; it agrees. The musl startup and exit sequence adds
about 2,050 device steps to a program (median over the programs that agree both ways: 2,047 GCC, 2,047
c-testsuite, 2,041 `ieee/`).

**The prediction against the measurement**, per refusal reason of the baseline (the prediction was 44 of 53
GCC refusals removed, 66 of 68 on c-testsuite, all 9 on `ieee/`):

| corpus | baseline refusal | programs | with musl |
|---|---|---:|---|
| GCC | `printf` | 14 | agree |
| GCC | `sprintf` | 9 | agree |
| GCC | `sprintf` through a pointer (`930513-1`) | 1 | agrees |
| GCC | `vprintf` 2, `snprintf` 1, `puts` 2 | 5 | agree |
| GCC | `stdout` | 4 | 2 agree (`fprintf-1`, `vfprintf-1`); 2 named faults (`printf-2`, `user-printf` open a temporary file) |
| GCC | `stderr` (`gofast`) | 1 | agrees (it writes to it only when a check fails) |
| GCC | `open` (`loop-2f`, `loop-2g`: `/dev/zero`) | 2 | named faults: no file system |
| GCC | `fopen` (`fprintf-2`) | 1 | named fault: no file system |
| GCC | `pow`, `isprint`, `qsort` | 3 | agree |
| GCC | `__mulsc3` (`20070614-1`), `__divsc3` (`complex-5`) | 2 | refused: no definition (the open choice of where the complex helpers come from) |
| GCC | `longjmp` (`20210505-1`), `_setjmp` (`pr56982`, now refused at `setjmp`) | 2 | refused: musl's `setjmp` and `longjmp` are x86-64 assembly, not built |
| GCC | `llvm.returnaddress` 3, `llvm.eh.sjlj.longjmp` 2, inline assembly 1, `float` to `i128` 1, an over-aligned variadic argument 1 | 8 | refused, unchanged (not library calls) |
| c-testsuite | `printf` 42, `puts` 22, `sprintf` 1, `stdout` 1 | 66 | agree |
| c-testsuite | `fopen` (`00187`) | 1 | named fault: no file system |
| c-testsuite | `strlen` declared as `int strlen(char *)` (`00025`) | 1 | refused, unchanged: a call through a mismatched prototype |
| `ieee/` | `signal` (`fp-cmp-1`, `-2`, `-3`) | 3 | agree: the handler is installed and never raised |
| `ieee/` | `sqrt`, `sin`, `sprintf` | 3 | agree |
| `ieee/` | `ilogb` (`cdivchkd`), `ilogbl` (`cdivchkld`), `__divsc3` (`cdivchkf`) | 3 | refused at musl's `ilogb.c`: `#pragma STDC FENV_ACCESS ON` gives a constrained operation the front refuses; they also divide complex numbers |

So GCC: 40 of 52 refusals removed (35 agree, 5 named faults on files), against 44 predicted; the four the
prediction counted and the measurement does not are `__mulsc3`, `__divsc3`, `longjmp` and `_setjmp`.
c-testsuite: 67 of 68 removed (66 agree, 1 named fault), against 66 predicted. `ieee/`: 6 of 9, against 9
predicted; the three complex-division checks wait on `FENV_ACCESS` and the complex helpers.

**Named faults that remain, and what removes them.** File I/O (`open`, `fopen`, `freopen` of temporary files;
6 programs) traps by name: it needs a file model in the runtime. `pr67037` is the unprototyped call with an
extra argument described below (`bad_indirect`), as before. c-testsuite `00040` runs out of the 10^8-step
budget, as before.

**What the corpus run found before it was clean** (all fixed, each with a regression test; details in
`rt/musl/README.md`): musl's `malloc` trapped on its first call (a fixed `PROT_NONE` guard page); `abort`
trapped (musl's `raise` blocks the signal around `tkill`); reads of stdin through `readv` trapped; every
program that used `scanf` ended in `bad_indirect` at exit, a front bug: `scanf`'s alias made a variadic
function address-taken, and the front then lowered every call through an unprototyped pointer (musl's call
of each destructor) as a variadic call. The front now compares the pointer with each address-taken variadic
function at the call. A harness bug left `run-one.sh` without `here`, and two library build problems made a
fresh library resolve nothing (a stale symbol cache) or crash six concurrent links (one shared partial file).

## Results after floating point (2026-11-15)

`float`, `double` and `long double` now run as calls of Berkeley SoftFloat 3e (`rt/softfloat/README.md`,
[front-end note](../../docs/design/front.md#from-c-to-a-device-program-front)). Measured with the same harness, binaries built once from clean commits and copied: before at
`b875989` (it reproduces the step-5 numbers below exactly), after at `167bafe`. New in the harness:
`EXTRA_FLAGS` (options for every test of a corpus), a test's `.x` file may add `-fno-trapping-math`, and `KEEP=0`
deletes each program's outputs once its result line is written. GCC's `gcc.c-torture/execute/ieee/` directory
(68 programs, fetched with the same sparse checkout) is added as a floating-point corpus and run with
`EXTRA_FLAGS=-fno-inline`, as its `ieee.exp` does.

| outcome | GCC: before | after | GCC, `OPTNONE=1`: before | after | c-testsuite: before | after | GCC `ieee/`: before | after |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| agrees | 1,402 | **1,521** | 1,407 | **1,523** | 149 | **151** | 12 | **58** |
| refused by name | 172 | 53 | 168 | 52 | 70 | 68 | 55 | 9 |
| named fault (native passed) | 1 | 1 | 0 | 0 | 0 | 0 | 0 | 0 |
| **wrong** | **0** | **0** | **0** | **0** | **0** | **0** | **0** | **0** |
| crash | 1 | 1 | 1 | 1 | 0 | 0 | 0 | 0 |
| budget | 0 | 0 | 0 | 0 | 1 | 1 | 0 | 0 |
| skipped | 80 | 80 | 80 | 80 | 0 | 0 | 1 | 1 |

(The `OPTNONE=1` "before" column is the step-5 measurement, of the same code.) The crash, the named fault and
the budget case are the ones described below. GCC: 120 programs moved from refused to agrees, one from agrees to
refused, none in any other direction. Of the 120, 13 take fewer than 10 device steps, 44 take 10–99, 37 take
100–999, 25 take 10^3–10^5 and one (`pr28982b`) 1.6·10^6. `ieee/`: 46 moved from refused to agrees (5, 9, 17
and 15 in the same step ranges). The one that moved the other way, `990413-2`, uses x87 inline assembly
(`fpatan`, `fsqrt`) inside its own static `asin`. It agreed before only because LLVM took that function for the
C library's `asin` and folded the whole program away; once its signature is integers that no longer happens,
and the assembly is refused by name, as any non-empty assembly is.

**Where the 127 floating-point refusals of GCC went.** 119 agree. 8 are refused for another reason: 5 wait on
the C library (`sprintf` 3, `puts`, `pow`), 2 on the complex multiply and divide helpers `__mulsc3`/`__divsc3`
(libgcc names, but their Annex G recovery needs the C library's `logb` and `scalbn`), and 1 converts a `float`
to `__int128` (SoftFloat has no 128-bit integer conversions). c-testsuite: of 4, 2 agree and 2 wait on
`printf`. `ieee/`: of 50, 45 agree and 5 wait on the C library (`sqrt` called as a function under the default
`-fmath-errno`, `sin`, `ilogb`, `ilogbl`, `sprintf`); its other 4 refusals are `signal` (3) and `__divsc3`.
No refusal in any corpus is "floating point" in general.

**Wrong results during the work: none on the corpora.** The tests and one independent testing pass (by a
different model family, aimed only at wrong answers: differential runs against native on random operands for
every operation and conversion, and programs mixing floats with variadics, structs by value, unions, function
pointers, vectors, in-place updates and coherent regions) found two, both fixed with regression tests: an
out-of-range conversion of a `double` or `float` to `unsigned char` or `unsigned short` (1e10 gave 0xe400, native
0), and `fmin(+0, -0)`, which was -0 on the device and +0 natively. Both are cases where C leaves the result
open and the toolchain follows the native program.

### Refusal reasons after floating point (GCC, README pipeline, 53 refusals)

| count | family |
|---:|---|
| 44 | library not provided: `printf`-family 29 (`printf` 15, `sprintf` 9, `vprintf` 2, `snprintf`, `puts` 2), `stdout`/`stderr` 5, `open` 2, `pow`, `__mulsc3`, `__divsc3`, `fopen`, `qsort`, `isprint`, `longjmp`, `_setjmp` |
| 3 | `llvm.returnaddress` |
| 2 | `llvm.eh.sjlj.longjmp` |
| 1 | x87 inline assembly (`990413-2`) |
| 1 | a conversion from `float` to `i128` (`pr49218`) |
| 1 | a variadic argument aligned to more than 16 bytes (`pr92904`) |
| 1 | a call with variadic arguments through a pointer, where no variadic function is defined (`930513-1`) |

## Results after step 5

| outcome | GCC, README pipeline: before | after | GCC, `OPTNONE=1`: first | after | c-testsuite: before | after |
|---|---:|---:|---:|---:|---:|---:|
| agrees | 1,241 | **1,402** | 1,244 | **1,407** | 146 | **149** |
| refused by name | 334 | 172 | 331 | 168 | 73 | 70 |
| named fault (native passed) | 0 | 1 | 0 | 0 | 0 | 0 |
| **wrong** | **0** | **0** | **0** | **0** | **0** | **0** |
| crash | 1 | 1 | 1 | 1 | 0 | 0 |
| budget | 0 | 0 | 0 | 0 | 1 | 1 |
| skipped | 80 | 80 | 80 | 80 | 0 | 0 |

"Before" is `b5ffb85` (the same numbers as `4b65247`, except that one c-testsuite program, `00025`, moved from the
named fault `bad_indirect` to a refusal; for `OPTNONE=1` the column is the first measurement at `4b65247`). The
crash is still the LLVM 18 dead-store-elimination bug of cause 1, which `bennett-front` now reports by name
(exit status 2, "LLVM's optimiser crashed on this module"); the harness counts any exit status other than 3 as a
crash. The named fault is GCC `pr67037`: a call through an unprototyped (K&R) function pointer that passes an
argument its target does not take. Natively the extra argument is ignored; on the device the call's signature
does not match the target's, and the run ends in `bad_indirect`. It was a refusal before. With inlining
(`OPTNONE=1`) it agrees.

GCC, README pipeline: 161 programs moved from refused to agrees, one (`pr67037`) from refused to a named fault,
none in any other direction. Of the 161, 9 take fewer than 10 device steps (folded at compile time), 92 take
10–99, 39 take 100–999, 15 take 10^3–10^5 and 6 take more. By the refusal they had before: empty inline
assembly 56, variadic functions 36, aggregate values 17, intrinsics 17, vectors 13, integers wider than 64 bits
9, computed goto 7, constant expressions on addresses 6.

**Wrong results during the step.** The first re-run (variadic functions only) gave 6 wrong results, GCC
`va-arg-1`, `va-arg-2`, `va-arg-8`, `va-arg-9`, `va-arg-10`, `va-arg-23`, all from one cause: named parameters
beyond the registers (more than six, or a named struct passed in memory) take stack slots, the caller placed the
variadic arguments after them, but `va_start` pointed the `va_list` at the start of the stack arguments. Fixed
(`va_start` starts after the named parameters' stack bytes); `front/tests/c/variadic.c` checks 16 and 17 fail
on the old code. No later run had a wrong result.

### Refusal reasons after step 5 (GCC, README pipeline, 172 refusals)

| count | family |
|---:|---|
| 127 | floating point (`double` 58, FP constants 32, `float` 20, `x86_fp80` 11, conversions and `fcmp` 5, a variadic `<2 x float>` 1) |
| 37 | library not provided: `printf`-family 25 (`printf` 15, `sprintf` 6, `vprintf` 2, `snprintf`, `puts`), `stdout`/`stderr` 5, `open` 2, `fopen`, `qsort`, `isprint`, `longjmp`, `_setjmp` |
| 3 | `llvm.returnaddress` (GCC's `__builtin_return_address`) |
| 2 | `llvm.eh.sjlj.longjmp` |
| 1 | a `bitcast` left from a vector of doubles (`pr92618`) |
| 1 | a variadic argument aligned to more than 16 bytes (`pr92904`: natively the stack is 16-byte aligned at a call) |
| 1 | a call with variadic arguments through a pointer, where no variadic function is defined (`930513-1`: `sprintf` through a pointer) |

Outside floating point and the C library, 6 programs remain: GCC's return address (3), its `setjmp`/`longjmp`
builtins (2) and the over-aligned variadic argument. c-testsuite: 70 refusals: 64 library calls (`printf`, `puts`
and other stdio), 4 floating point, 1 call through a mismatched prototype (`00025`, cause 2 of the first
measurement) and 1 call of a library function through a pointer.

## Results at `4b65247` (first measurement)

### GCC torture `execute`, README pipeline (1,656 programs)

| outcome | count | % of all | % of not skipped |
|---|---:|---:|---:|
| agrees | 1,241 | 74.9 | 78.7 |
| refused by name | 334 | 20.2 | 21.2 |
| named fault or stop (native passed) | 0 | 0 | 0 |
| **wrong** | **0** | 0 | 0 |
| crash | 1 | 0.1 | 0.1 |
| budget | 0 | 0 | 0 |
| skipped | 80 | 4.8 | |

Skipped: 57 do not compile with clang 18 (GCC nested functions, variable-length arrays in structs, ...); 16 give
different results at native -O0 and -O2 (GCC-specific behaviour such as `__builtin_return_address`, `-finstrument-functions`,
`__builtin_*_chk`, or undefined behaviour); 7 fail natively even at both levels.

### GCC torture `execute`, plain `clang -O0` bitcode (`OPTNONE=1`, 1,656 programs)

The same pipeline, without `-Xclang -disable-O0-optnone`. I meant this as a configuration with less folding, but
`bennett-front` removes `optnone` and `noinline` together (`front/src/lowering/Normalise.cpp:29-31`). It therefore inlines and
folds *more* than with the README flags, which keep clang's `noinline` on every function. So this is an "inlining
allowed" configuration: a second, independent lowering of the same programs.

| outcome | count | % of not skipped |
|---|---:|---:|
| agrees | 1,244 | 78.9 |
| refused by name | 331 | 21.0 |
| named fault | 0 | 0 |
| **wrong** | **0** | 0 |
| crash | 1 (the same LLVM crash, `20051113-1`) | 0.1 |
| budget | 0 | 0 |
| skipped | 80 | |

Against the README configuration, 8 programs move from refused to agrees: after inlining, the floating-point,
vector or wide constant that was refused folds away. 5 move from agrees to refused: inlining exposes a constant
`icmp` on global addresses (3), `llvm.usub.sat`, or inline assembly. No program moves to wrong, fault or crash.

### c-testsuite (220 programs)

| outcome | count | % |
|---|---:|---:|
| agrees | 146 | 66.4 |
| refused by name | 72 | 32.7 |
| named fault (native passed) | 1 | 0.5 |
| **wrong** | **0** | 0 |
| crash | 0 | 0 |
| budget | 1 | 0.5 |
| skipped | 0 | 0 |

The budget case (`00040`, an 8-queens search) finishes with result 0 after 489,692,701 steps when it is given a
budget of 2·10^9: it **agrees**, and simply needs more than 10^8 steps. The fault (`00025`) is the mismatched-
prototype cause below. 65 of the 72 refusals are `printf` (41 of the 43 calls of a variadic function, and 22 calls
of `puts`, which LLVM makes from `printf("...\n")`) or other stdio.

### Refusal reasons at `4b65247`: the work list for step 5 (GCC, README pipeline, 334 refusals)

By family:

| count | family |
|---:|---|
| 101 | floating point (`double` 49, `float` 17, FP constants 15, `x86_fp80` 8, `<2 x float>` 6, `sitofp`/`uitofp`/`fcmp` 5, `{double,double}` 1) |
| 90 | variadic: definitions of variadic functions 66; calls of variadic functions 24 (13 are `printf`-family; the other 11 are calls of `open`, through function pointers, or through unprototyped K&R declarations, which clang emits as variadic calls) |
| 57 | inline assembly (56 of them are an empty `asm("" ...)`, used as an optimisation barrier) |
| 20 | aggregate values in registers: small structs returned or passed as `{ i64, i64 }` (10), `{ i64, i32 }` (4), `{ i64, i48 }`, `{ ptr, i64 }`, `{ i8, i64 }`, `{ i32, i64 }`; one `extractvalue`; one `zeroinitializer` constant |
| 17 | vector values (`<2 x i32>`, `<4 x i16>`, ..., `extractelement`/`insertelement`, vector constants): GCC vector extensions |
| 15 | other intrinsics: `llvm.prefetch` 6, `llvm.stacksave` 3, `llvm.returnaddress` 2, `llvm.eh.sjlj.longjmp` 2, `llvm.trap` 1, `llvm.bitreverse` 1 |
| 9 | integers wider than 64 bits (`i128` 5, `i65` 2, 72-bit constants from bit-field packing 2) |
| 8 | library not provided: `stdout`/`stderr` 3, `puts`, `longjmp`, `isprint`, `fopen`, `qsort` |
| 6 | computed goto (`indirectbr` 4, `blockaddress` 2) |
| 6 | overflow and saturating intrinsics: `llvm.smul.with.overflow` 3, `llvm.uadd.with.overflow` 2, `llvm.usub.sat` 1 |
| 5 | constant expressions on addresses: `ptrtoint` of a global truncated to `i32`/`i8` and added to (3), `icmp` of such (1), `ptrtoint(blockaddress)` (1) |

The full ranked list of normalised reasons comes from `python3 summarize.py <results.tsv>`.

Cheapest items for ordinary code, in my estimate: the overflow intrinsics (`umul/smul/uadd.with.overflow`: LLVM
creates them from ordinary overflow checks; this runtime's own `calloc` was refused for `count > SIZE_MAX / size`
until the check was removed), `llvm.prefetch` (a no-op), `llvm.stacksave`/`stackrestore`, aggregate values of
integers (registers holding structs), and calls through unprototyped declarations whose definition is visible.
The large families are floating point (101), variadic functions (90) and inline assembly (57).

## Every distinct crash and fault cause (first measurement)

**1. `bennett-front` segfaults in LLVM's dead-store elimination** (crash; GCC `20051113-1`; the same in the optnone
run). Reduced by hand (`reduced/dse-calloc-crash.c`, 7 lines): a module that defines `calloc` and a non-inlinable
`malloc`, and calls `memset` on the result of `malloc`. Expected: a device program, or a refusal by name. Observed: exit
139, stack in `llvm::DSEPass::run` → `MemorySSAUpdater::createMemoryAccessAfter`, the malloc + memset → calloc fold.
Stock `opt-18 -passes='default<O2>'` crashes on the same module (and on `llvm-reduce`'s 20-line reduction in
`.tmp/c-corpus/reduce/calloc/reduced.ll`). Cause: an upstream LLVM 18.1.3 bug, reached through
`bennett::optimise` (`front/src/lowering/Normalise.cpp`), not in Bennett's code (high confidence). Removing the `calloc`
definition, or only declaring it, makes it disappear. The trigger here is this experiment's runtime, which defines
`calloc`; a real program with its own allocator would hit it the same way. `bennett-front` has no guard, so it
crashes rather than refusing.

**2. A call through a mismatched prototype is not refused; the run ends in `bad_indirect`** (named fault;
c-testsuite `00025`, which declares `int strlen(char *)` against the runtime's `size_t strlen(const char *)`). Reduced
by hand: `reduced/mismatched-prototype.c` (`((int (*)(int))f)(5)` with `long f(long)`). Expected (by `front`'s own
code): `not handled yet: a call through a mismatched prototype of @f`. Observed: `bennett-front` writes
`call_indirect fn(i32) -> i32 1(i32 5)`, and the run ends in fault `bad_indirect`. Native x86-64 returns 0.
Cause: in `front/src/lowering/Emit.cpp` (call emission, around line 686), `CallBase::getCalledFunction()` returns null whenever
the call's function type differs from the callee's, so the `callee->getFunctionType() != call.getFunctionType()`
check under it can never be true. The call falls through to the indirect-call path, with the constant function
address as target (high confidence). The rule holds (the fault is named), but the intended refusal is dead code, and
the fault names a symptom (`bad_indirect`) rather than the cause. When the device widths of the two prototypes happen
to agree, the call runs, which is ABI-faithful.

**Wrong results: none**, in either corpus or either configuration.

**Named faults where native succeeded:** only the one above. No `out_of_bounds`, `stack_overflow`, `unreachable` or
`divide_by_zero` from a program itself.

## Measured facts (first measurement)

- At `4b65247`, GCC torture `execute` through the README pipeline: 1,241 agree, 334 refused by name, 1 crash (an upstream
  LLVM pass), 0 wrong, 0 named faults, 0 budget, 80 skipped.
- c-testsuite: 146 agree, 72 refused, 1 named fault (cause 2), 1 budget (agrees at 2·10^9 steps), 0 wrong, 0 crash.
- Inlining-allowed configuration (`OPTNONE=1`): 1,244 agree, 331 refused, 1 crash (the same), 0 wrong, 0 named faults;
  859 of the 1,244 agreeing programs take fewer than 10 steps.
- Device steps of the agreeing GCC programs: 368 of 1,241 take fewer than 10 steps (all of `main` was folded to
  `ret 0` or `exit(0)` at compile time), 634 take 10–99, 142 take 100–999, 74 take 10^3–10^5, and 18 take more. In
  c-testsuite, 127 of 146 take fewer than 10.
- No program hung or exhausted memory in `bennett-front` or `bennett`.

## Interpretation, and what would make these numbers misleading

- **Much of "agrees" tests LLVM, not `bennett-front`.** The pipeline runs LLVM's O2 inside `bennett-front`, and for
  30% of the agreeing GCC tests (86% in c-testsuite; 69% in the inlining configuration) the whole check folds away
  before lowering. Those programs show only that nothing was broken on the way. Short of changing the compiler,
  I found no way to switch off the O2 inside `bennett-front`, so the 873 agreeing GCC programs that run 10 or more
  steps are the real test of the lowering. That is far more than the 15-program hand corpus. I did not measure
  whether this corpus would have caught the three earlier silent errors: that needs the pre-fix commit `70cfd37`
  built, and this task did not rebuild. Only 9 of those 873 have struct, align, bitfield or init in their names.
- **Refusal hides behaviour.** 21% of GCC tests and 33% of c-testsuite tests never reach the device. Floating point,
  variadic functions and `printf` take out exactly the kind of code where wide values and struct passing go wrong.
  Bugs in those areas are untested until they are no longer refused.
- **The oracle is only the exit status.** A wrong value that the test does not check, or that the device happens to
  map to 0 mod 256, passes. c-testsuite's expected output is not compared (programs that print are refused anyway).
- **The runtime is mine.** A bug in `rt.c` would show up as a fault or wrong result, not hide one, except that `exit(0)`
  and `abort` are recognised by fault kind. The A/B swap makes misattribution need two coincident faults.
- **One target and one clang.** Native and device both go through LLVM 18, so a bug they share (as in cause 1) is
  invisible where it miscompiles instead of crashing. Tests are not compiled the way GCC's harness compiles them
  (only a whitelist of `dg-options` is honoured; GCC optimisation-level torture is not reproduced).
- **Harness fixes during the run** (each re-run in full or for the affected subset): linking only the runtime functions
  that were needed missed the calls LLVM creates later (`calloc`, `bcmp`), and so refused tests that were fine; the
  `dg-options { "-fwrapv" }` brace form and `dg-additional-options` (73 tests use `-std=gnu89`) were first ignored. The
  latter made `930529-1` loop forever natively at -O2 until it was killed by hand. The tables are from the corrected
  harness.

## Files

- `rt.c`: the runtime. `run-one.sh`: one program, prints one classified line. `run-all.sh <corpus dir> <work dir>
  [jobs]`: all top-level `*.c` of a directory, binaries from `<work dir>/../bin` (or `BIN`), `OPTNONE=1` for the stress
  configuration. `summarize.py <results.tsv>`: the tables. `reduced/`: the two hand-written reduced programs.
- Per-program outputs (logs, `.bn`, native binaries) are in `.tmp/c-corpus/<work dir>/out/<test>/`. The final GCC
  table is `.tmp/c-corpus/gcc/results-final.tsv` (the full run plus the option-fix rerun in `gcc-opts/`).

## Files and clocks: the six blocked programs (2026-11-16)

Only the six file-system faults recorded above were rerun, using the musl file/clock models
(`rt/musl/README.md`); no whole corpus was rerun. **All six agree with native on status and stdout**,
with no wrong result, crash or remaining fault in these cases. No additional clock-blocked program was
named in the recorded refusals; musl's temporary-name generation exercises the new clock route here.

| corpus | case | outcome | device steps |
|---|---|---|---:|
| GCC | `printf-2` | agrees, main returned 0 | 58,353 |
| GCC | `user-printf` | agrees, main returned 0 | 58,416 |
| GCC | `fprintf-2` | agrees, main returned 0 | 57,717 |
| GCC | `loop-2f` | agrees, main returned 0 | 35,235 |
| GCC | `loop-2g` | agrees, main returned 0 | 35,235 |
| c-testsuite | `00187` | agrees, main returned 0 | 102,998 |

Native references are clang 18 at `-O0` and `-O2` (same status/stdout), empty stdin and a fresh working
directory. Device: musl linked, 1 MiB stack, 100,000,000-step budget, the existing 2 GiB process cap,
clock start zero and empty entropy. The two loop programs read `/dev/zero`. Temporary-file contents
are checked by the programs themselves; generated native/device temporary names need not be equal.
Commands use the existing `run-one.sh` with `MUSL_LIBDIR`, `BIN`, `WORK`, `CLANG`, `STACK` and `BUDGET`,
one source at a time. GCC's `gcc_tmpnam.h` companion header is required alongside its three sources.
Scratch reports and device texts: `.tmp/files-corpus/` in the implementation checkout.

The first three completed cases (`00187`, `loop-2f`, `loop-2g`) were measured on the file implementation
before the temporary-name route was added; their retained device texts supply the steps above.
The final three were rerun at `9194605`, after discovering that musl's `tmpnam` probes candidate names
with `readlink`: missing paths now return `ENOENT`, existing non-symlinks `EINVAL` (also `readlinkat`).
Before that fix these three still faulted `unreachable` at 2,403 / 2,424 / 2,420 steps respectively.
The new native/undo temporary-file fixture passes at both optimization levels, including `tmpfile`.
The final three targeted cases used a build slot with the maintainer's explicit exception after the
shared heavy-slot wait; memory/step limits and `CARGO_BUILD_JOBS=2` stayed in force.

These are targeted outcomes, not newly measured totals for any whole corpus. The remaining Linux
filesystem/runtime debts and their removal routes are in [Debts](../../docs/DEBTS.md).
