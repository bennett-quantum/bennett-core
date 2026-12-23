#!/bin/sh
# Four repository checks plus the fast tree guards. A shared host may supply a build wrapper.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
python3 scripts/checks.py
run_build() {
  if [ -n "${BENNETT_BUILD_WRAPPER:-}" ]; then
    "$BENNETT_BUILD_WRAPPER" build "$@"
  else
    "$@"
  fi
}
run_build cargo test --locked
# The random-program tool is a workspace member outside the default members.
run_build cargo test --locked -p bennett-random
# The feature that keeps the source of each gate, which no other build turns on.
run_build cargo test --locked -p bennett-bench --features profile
run_build cargo clippy --locked -p bennett-bench --all-targets --features profile -- -D warnings
run_build cargo clippy --locked --all-targets -- -D warnings
# The front tests are a workspace member outside the default members; their lint needs no LLVM.
run_build cargo clippy --locked --workspace --all-targets -- -D warnings
run_build cargo clippy --workspace --lib -- -D warnings -D clippy::wildcard_enum_match_arm
cargo fmt --check
run_build front/test.sh
