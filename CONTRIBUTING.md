# Contributing

## How a change lands

Fail fast, fail loud, merge quick.

- Make small commits, each revertable by itself. Run `scripts/land.sh`: it rebases on `main`, runs every check and
  pushes by fast-forward. There is no review before landing and no hosted service; the checks run on your machine.
- A bug may land if it is found quickly. A red `main` or a finding after landing is said at once, then fixed forward
  or reverted with `git revert`.
- A change that alters the result of a program stops until it is understood.
- For documentation, a code change edits the [design note](docs/design/) for its own part and adds a [dated record](docs/records/README.md) only.

## What a build needs

x86-64 Linux; the checks pass on Ubuntu 24.04 with its own packages:

- Rust 1.99.1 with Clippy and Rustfmt, selected by `rust-toolchain.toml`.
- Clang and LLVM 18 (`clang-18`, `llvm-18`, `llvm-18-dev`), CMake 3.28, Python 3.12, GNU Make and Binutils, glibc
  headers (`libc6-dev`).
- GCC 13.3.0 as the host's `gcc`. One default test (`rt/libgcc/tests/complex.rs`, through
  `rt/libgcc/exact/archive.py`) compares Bennett's complex-number helpers with the host's `libgcc.a`, which was
  built from that GCC source; another version fails that test and nothing else.

The C runtimes are vendored. Cargo downloads its dependencies.

## The checks

`scripts/check.sh` runs the tree guards and the four checks:

1. `cargo test --locked`, and the tests of the random-program tool (`-p bennett-random`)
2. `cargo clippy --locked --all-targets -- -D warnings` (and the two further Clippy runs in the script)
3. `cargo fmt --check`
4. `front/test.sh`

```sh
export CLANG=clang-18 LLVM_DIR="$(llvm-config-18 --cmakedir)"
scripts/check.sh
```
