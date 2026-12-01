# 2026-11-16 and 17 · IR and CLI mutation pass

## IR and CLI mutation pass (2026-11-16)

**Defect:** an overflowing rotation angle can be read but cannot be read back after writing; the ignored
witness explicitly failed on the unchanged production code. Fixed later the same day: the reader refuses an
angle that is not finite as an `f64` (`docs/SYNTAX.md`), and the witness runs by default.

Production base `3418e51`, cargo-mutants 27.1.0; `crates/ir` excluding `fault.rs`, and `crates/cli`.
Added 21 ordinary tests and one ignored witness in `crates/ir/tests/mutation_contract.rs` and
`crates/cli/tests/mutation_contract.rs`, with a small CLI fixture. The original per-package screen gave
362 caught, 88 missed, 70 unviable and 5 timeouts. New tests caught 75 of those misses; the remaining
13 were checked against all default Rust packages, with two further diagnostic gaps caught: an alias
error must identify the uniquely duplicated register, rather than blame an unrelated one. These are
package-screen improvements, not a claim that all 77 were previously missed by the executor suite.

Final: **439 caught, 11 equivalent survivors, 0 unexplained survivors, 70 unviable,
5 timeouts**, 525 unique mutants. Repeated-stage trials are counted once by exact mutant name.
The timeouts are non-progress loops: the memory/data/function parsers made no-ops, `Cursor::eat`
always true, and its position update changed from addition to multiplication.

| File (under `crates/`) | Caught | Survived* | Equivalent | Timeout | Unviable |
|---|---:|---:|---:|---:|---:|
| `cli/src/main.rs` | 2 | 0 | 0 | 0 | 1 |
| `cli/src/run.rs` | 41 | 0 | 3 | 0 | 1 |
| `ir/src/lib.rs` | 0 | 0 | 0 | 0 | 1 |
| `ir/src/module.rs` | 59 | 0 | 1 | 0 | 5 |
| `ir/src/reader/cursor.rs` | 46 | 0 | 0 | 2 | 4 |
| `ir/src/reader/error.rs` | 8 | 0 | 1 | 0 | 1 |
| `ir/src/reader/lexer.rs` | 17 | 0 | 0 | 0 | 7 |
| `ir/src/reader/literal.rs` | 27 | 0 | 1 | 0 | 1 |
| `ir/src/reader/mod.rs` | 12 | 0 | 0 | 3 | 9 |
| `ir/src/reader/names.rs` | 12 | 0 | 0 | 0 | 0 |
| `ir/src/reader/statement.rs` | 45 | 0 | 0 | 0 | 24 |
| `ir/src/types.rs` | 20 | 0 | 0 | 0 | 2 |
| `ir/src/validate/error.rs` | 0 | 0 | 2 | 0 | 0 |
| `ir/src/validate/function.rs` | 99 | 0 | 1 | 0 | 10 |
| `ir/src/validate/mod.rs` | 17 | 0 | 0 | 0 | 4 |
| `ir/src/writer.rs` | 34 | 0 | 2 | 0 | 0 |
| `ir/src/ops.rs` (macro definitions) | 0 | 0 | 0 | 0 | 0 |
| **Total** | **439** | **0** | **11** | **5** | **70** |

*Survived excludes the separately classified equivalents. `ops.rs` yielded no generated candidates: the
tool does not expand its mnemonic macro. The explicit seeded expansion pass below closes the measured
gap for 19 semantic defects; it does not change this generated-mutation table. Neither set is a claim
of complete mutation coverage. `fault.rs` belongs to the separate executor mutation pass.

Reproduce the final test population and classifications from this test revision with:

```sh
for package in bennett-ir bennett; do
  CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=1 cargo mutants -p "$package" \
    --test-package "$package" --exclude crates/ir/src/fault.rs \
    --jobs 2 --jobserver-tasks 2 --timeout 60 \
    --output ".tmp/mutants-$package" \
    --cargo-arg=--config=profile.dev.package.bennett-exec.opt-level=1 \
    --cargo-arg=--config=profile.dev.debug=0
done
```

With the final tests, this per-package loop reproduces the table. Exit 2 is expected for the listed
equivalent survivors. For full-default-Rust qualification, select those exact names with `--re` and
use `--test-package bennett-ir --test-package bennett --test-package bennett-exec`, executor opt-level 3
and `--timeout 180`; the measured pass did so before classifying the remainder.

The measured pass screened each package separately at executor opt-level 1, rechecked its misses with
new tests, then qualified the remainder with all three default Rust packages at opt-level 3. Debug info
was off, test threads 1, two persistent mutation workers; initial/recheck test timeouts 60 seconds,
full qualification 180. The five timed-out mutants cannot advance their parser loops at either limit.

Every remaining survivor (locations refer to the unchanged production base):

- `crates/cli/src/run.rs:137:20: replace > with >= in <impl std::fmt::Display for Timed>::fmt`: Only an exact-zero elapsed duration changes rendering. Zero-duration throughput has no specified representation; execution, counters and every positive-duration report agree.
- `crates/cli/src/run.rs:50:62: replace < with <= in entry_arguments`: Only zero changes its sign flag. Both literal conversions produce the same canonical zero.
- `crates/cli/src/run.rs:65:37: replace | with ^ in report_outcome`: A canonical result has no bits above its width; the sign-extension bits and value bits are disjoint, so OR and XOR agree.
- `crates/ir/src/module.rs:250:26: replace | with ^ in code_address`: The shifted function address and the masked low-32-bit position have disjoint bits, so OR and XOR agree.
- `crates/ir/src/reader/error.rs:34:9: replace <impl fmt::Display for NameKind>::fmt -> fmt::Result with Ok(Default::default())`: Only the unspecified textual spelling of a name kind in a diagnostic disappears. Its structured kind, name, location and rejection are unchanged.
- `crates/ir/src/reader/literal.rs:28:17: replace match guard digits.bytes().all(|b| b.is_ascii_digit()) with true in parse_integer`: The public lexer forbids an initial plus sign; standard integer parsing still rejects fraction/exponent tokens. Removing the decimal digit guard changes no readable integer.
- `crates/ir/src/validate/error.rs:58:9: replace <impl fmt::Display for Location>::fmt -> fmt::Result with Ok(Default::default())`: Only unspecified diagnostic formatting changes; the structured location, problem and rejection remain identical.
- `crates/ir/src/validate/error.rs:87:9: replace <impl fmt::Display for Expected>::fmt -> fmt::Result with Ok(Default::default())`: Only unspecified diagnostic formatting changes; the structured expected type, problem and rejection remain identical.
- `crates/ir/src/validate/function.rs:452:17: delete match arm (Some(found @Type::Qreg(_)), Type::Int(width)) in Checker<'a>::call_arguments`: A wrong-width register still fails the ordinary integer-parameter check. The diagnostic gives the declared integer type rather than also listing its permitted register coercion; accepted calls are unchanged.
- `crates/ir/src/writer.rs:247:13: delete match arm b'\n' in write_string`: The fallback emits the same newline byte as a hexadecimal escape. SYNTAX permits both spellings.
- `crates/ir/src/writer.rs:248:13: delete match arm b'\t' in write_string`: The fallback emits the same tab byte as a hexadecimal escape. SYNTAX permits both spellings.

These equivalences use the documented acceptance/text contract; they do not pin unspecified diagnostic
prose or a zero-duration timing spelling. False diagnostic payloads are tested: the alias cases require
the actual duplicated register. The CLI byte-per-step check uses a two-step program, since dividing
and multiplying by one would otherwise agree. Numerical wall-clock throughput is not gated.

Validation: `cargo test` **313 passed / 20 ignored**, `cargo clippy --all-targets -- -D warnings` and
`cargo fmt --check` passed; `front/test.sh` **158 passed / 12 ignored**. The front result is retained
from the unchanged production/frontend source; subsequent changes only added or refined IR/CLI tests.
The ignored rotation witness was run explicitly and failed as expected. Region tests derive
`Fault::CODE_WIDTH`; the register-measure CLI fixture must migrate with the planned address form.

### Explicit macro-expansion seeds (2026-11-17)

Base `ed3f15b2f9ae30c20188110b041dd9f315621d50`. Each trial used a fresh scratch copy of that
revision, one defect at a time. The five `mnemonic_enum!` invocations in `ops.rs` were expanded manually
using the macro's own enum/`ALL`/`mnemonic`/`from_mnemonic` template; production source was never edited.
The unmodified expanded control passed **70 IR / 20 CLI tests**. The same control plus the new test
file passed **76 IR / 20 CLI tests**. The expansion is a control for these seeds, not a Rust compiler
expansion audit.

Before the new tests: **19 viable seeds, 10 caught / 9 missed**, no compile failures or timeouts.
After adding six tests in `crates/ir/tests/mnemonic_contract.rs`: **19 caught / 0 missed**. All nine
former misses were explicitly seen failing with the added tests. Both complete package suites ran
for every seed, using `--no-fail-fast` so a failing unit-test binary did not skip integration tests.
Every CLI run passed its 20 tests, before and after: the new catches below belong to IR. This is
package-level evidence, not a claim that the old executor suite missed all nine defects.

The added tests independently specify all 36 mnemonic-to-variant mappings and complete `ALL` lists;
assert typed reader instructions with unequal operands and nonzero angles; construct writer inputs
without reading the operation under test; retain two distinct gate controls; and reject malformed
operand arities. A consistent spelling swap can satisfy the former self-round-trip test, which
explains the missed swaps. Absent vocabulary/arity witnesses explain the other misses. The new
writer checks use literal expected text rather than the reader as their oracle.

New failing-test abbreviations (all in `mnemonic_contract.rs`):

- B: `binary_words_name_the_documented_operations`
- P: `predicate_words_name_the_documented_comparisons`
- C: `cast_words_name_the_documented_width_changes`
- F: `fixed_gate_words_name_the_documented_gates`
- R: `rotation_words_name_the_documented_axes_and_preserve_angles`
- A: `macro_named_instructions_require_the_documented_operands`

| Single seeded defect | Existing IR tests that failed before additions | Added IR tests observed failing |
|---|---|---|
| Expanded `BinOp::Lshr` / `Ashr`: swap `lshr` / `ashr` writer spellings | **missed** | B |
| Expanded `BinOp::ALL`: omit `Ashr` | **missed** | B |
| Expanded `BinOp::from_mnemonic("ashr")`: return `Lshr` | `ops::tests::mnemonics_round_trip` | B |
| Expanded `Predicate::Sgt` / `Sge`: swap `sgt` / `sge` spellings | **missed** | P |
| Expanded `Predicate::ALL`: omit `Sge` | **missed** | P |
| Expanded `Predicate::from_mnemonic("sge")`: return `Sgt` | **missed** | P |
| Expanded `CastOp::Sext` / `Trunc`: swap `sext` / `trunc` spellings | `a_handle_is_used_only_by_rewind`, `casts_and_ssa_have_strict_boundaries`, `examples_are_valid_and_survive_a_round_trip_through_the_writer` | C |
| Expanded `CastOp::ALL`: omit `Trunc` | `a_handle_is_used_only_by_rewind`, `casts_and_ssa_have_strict_boundaries`, `examples_are_valid_and_survive_a_round_trip_through_the_writer` | C |
| Expanded `CastOp::from_mnemonic("trunc")`: return `Sext` | `a_handle_is_used_only_by_rewind`, `casts_and_ssa_have_strict_boundaries`, `examples_are_valid_and_survive_a_round_trip_through_the_writer` | C |
| Expanded `FixedGate::T` / `Tdg`: swap `t` / `tdg` spellings | **missed** | F |
| Expanded `FixedGate::ALL`: omit `Tdg` | **missed** | F |
| Expanded `FixedGate::from_mnemonic("tdg")`: return `T` | `ops::tests::mnemonics_round_trip` | F |
| Expanded `Rotation::Ry` / `Rz`: swap `ry` / `rz` spellings | **missed** | R |
| Expanded `Rotation::ALL`: omit `Rz` | `gates_at_addresses_read_write_and_validate` | R |
| Expanded `Rotation::from_mnemonic("rz")`: return `Ry` | `gates_at_addresses_read_write_and_validate` | R |
| Binary writer: emit only mnemonic, width and lhs, omitting comma/rhs | `examples_are_valid_and_survive_a_round_trip_through_the_writer`, `measure_at_an_address_reads_writes_and_validates`, `well_formed_programs_are_accepted` | B |
| Binary reader: make comma/rhs optional, using lhs for a missing rhs | **missed** | A |
| Rotation writer: emit `0.0` instead of the stored angle | `every_readable_rotation_round_trips_even_when_validation_rejects_it`, `gates_at_addresses_read_write_and_validate` | R |
| Gate writer: iterate `controls.iter().take(0)` | `examples_are_valid_and_survive_a_round_trip_through_the_writer`, `gates_at_addresses_read_write_and_validate` | F, R |

For each expanded enum, the swap changes only the two explicit `mnemonic()` match-arm string
literals; the omission removes only the final element of `ALL`; the reader defect inserts an early
return for the named keyword and otherwise leaves lookup unchanged. The four other edits change only
the named reader/writer expression, retaining the unmodified expanded vocabulary. All seeds were
compiled and tested separately, never composed. The source under test was restored from the same
archive between trials. Reproduction outline, from the repository root:

```sh
repo=$PWD
mkdir -p "$repo/.tmp"
scratch=$(mktemp -d "$repo/.tmp/mnemonic-seed.XXXXXX")
git -C "$repo" archive ed3f15b2f9ae30c20188110b041dd9f315621d50 | tar -x -C "$scratch"
# Expand the five invocations using the mnemonic_enum template; run the unchanged control first.
# Apply exactly one edit from the table, then run both complete package suites:
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett-ir --no-fail-fast)
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett --no-fail-fast)
# Add only the new tests to this same seed and repeat both commands:
cp "$repo/crates/ir/tests/mnemonic_contract.rs" "$scratch/crates/ir/tests/"
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett-ir --no-fail-fast)
(cd "$scratch" && CARGO_BUILD_JOBS=3 cargo test -p bennett --no-fail-fast)
```

Measured with the default development profile, `CARGO_BUILD_JOBS=3`, headless environment and a
local temporary directory; each build/test held the shared build slot. No production code changed.
These 19 seeds do not enumerate every possible expansion or parser/writer defect; broader automatic
mutation of macro expansions remains a tooling debt, with explicit seeded trials as the current route.

Validation after rebasing on `eec811a`: `cargo test` **474 passed / 21 ignored**; `front/test.sh` **181 passed / 27 ignored**; `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` passed. The front also passed its C++ header and 88 LLVM-attribute checks.
