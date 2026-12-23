#!/usr/bin/env python3
"""Count, check and compare the emitter's circuits for a fixed set of applied C functions.

    scripts/bench.py                         count every program, check its circuit on every input
    scripts/bench.py --against REVISION      count two builds of the emitter and name each row that got worse
    scripts/bench.py --only sort --only calls

The programs are those of crates/bench/programs, Shor for 15 and 21, and, with --sqlite DIR (the SQLite 3.54.1
amalgamation), Grover over 16 SQLite rows. Needs clang and LLVM as front/test.sh does (CLANG, LLVM_DIR).
--programs DIR takes device programs built before (*.bn) in place of the C sources: it needs no LLVM, and it
leaves out changes of the front end. Results go to target/bench."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def run(command, **options):
    return subprocess.run([str(part) for part in command], check=True, **options)


def build_front(root):
    build = root / "target/front"
    llvm = [f"-DLLVM_DIR={os.environ['LLVM_DIR']}"] if "LLVM_DIR" in os.environ else []
    run(["cmake", "-S", root / "front", "-B", build, *llvm], stdout=subprocess.DEVNULL)
    jobs = os.environ.get("CARGO_BUILD_JOBS", "2")
    run(["cmake", "--build", build, "--parallel", jobs], stdout=subprocess.DEVNULL)


def build_runtime(root):
    jobs = os.environ.get("CARGO_BUILD_JOBS", "2")
    run(["python3", root / "rt/musl/build.py", "--jobs", jobs], stdout=subprocess.DEVNULL)


def link(root, out, name, units, flags=()):
    """Compile and link one program with the front end and C runtime of `root`, as rt/musl/README.md says."""
    includes = [f"-I{root / 'examples'}", f"-I{ROOT / 'crates/bench/programs'}"]
    flags = ["-fno-discard-value-names", *includes, *flags]
    run(["python3", root / "rt/musl/link.py", *units, "-o", out / f"{name}.bn",
         *[f"--clang-flag={flag}" for flag in flags]], stdout=subprocess.DEVNULL)


def programs(root, options, out):
    """Build the device programs with the front end of `root`."""
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)
    unbounded = ["-DBQ_BUDGET_modexp=BQ_UNBOUNDED", "-DBQ_BUDGET_query=BQ_UNBOUNDED"]
    sources = sorted((ROOT / "crates/bench/programs").glob("*.c"))
    units = {source.stem: ([source], []) for source in sources}
    units |= {name: ([root / f"examples/{name}.c"], unbounded) for name in ["shor15", "shor21"]}
    if options.sqlite:
        sqlite = options.sqlite.resolve()
        flags = ["-DSQLITE_THREADSAFE=0", "-DSQLITE_OMIT_LOAD_EXTENSION", "-w", f"-I{sqlite}"]
        units["sqlite16"] = ([root / "examples/grover_sqlite.c", sqlite / "sqlite3.c"], [*unbounded, *flags])
    build_front(root)
    build_runtime(root)
    with ThreadPoolExecutor(max_workers=options.jobs) as pool:
        chosen = [(name, *unit) for name, unit in units.items() if wanted(options, name)]
        for job in [pool.submit(link, root, out, *unit) for unit in chosen]:
            job.result()
    return sorted(out.glob("*.bn"))


def wanted(options, name):
    return not options.only or name in options.only


def count(root, options, label):
    """Count with the emitter of `root`, one process per program, and return the file of rows."""
    out = ROOT / "target/bench" / label
    out.mkdir(parents=True, exist_ok=True)
    if options.programs:
        files = [file for file in sorted(options.programs.resolve().glob("*.bn")) if wanted(options, file.stem)]
    else:
        files = programs(root, options, out / "programs")
    # The benchmark itself is this tree's: another revision may have an older one, or none.
    bench = ROOT / "crates/bench"
    if root != ROOT:
        shutil.copytree(bench, root / "crates/bench", dirs_exist_ok=True)
        # Counting needs no profile, and the emitter of an older revision has no such feature.
        copied = root / "crates/bench/Cargo.toml"
        copied.write_text(copied.read_text().replace('["bennett-emit/profile"]', "[]"))
        manifest = root / "Cargo.toml"
        text = manifest.read_text()
        if '"crates/bench"' not in text:
            manifest.write_text(text.replace("members = [", 'members = [\n    "crates/bench",', 1))
    run(["cargo", "build", "--release", "--quiet", "--manifest-path", root / "Cargo.toml", "-p", "bennett-bench"])
    tool = root / "target/release/bennett-bench"
    extra = [name for name, on in [("--step-machine", options.step_machine), ("--unchecked", options.unchecked)] if on]

    def one(file):
        done = subprocess.run([str(tool), "count", *extra, str(file)], stdout=subprocess.PIPE, text=True)
        if done.returncode:
            print(f"{file.stem}: failed", file=sys.stderr)
        return done.returncode, done.stdout.splitlines()

    with ThreadPoolExecutor(max_workers=options.jobs) as pool:
        results = list(pool.map(one, files))
    rows = [line for _, lines in results for line in lines[1:]]
    table = out / "rows.tsv"
    table.write_text("\n".join([results[0][1][0], *rows]) + "\n")
    if any(code for code, _ in results):
        sys.exit(f"{label}: a program failed; the other rows are in {table}")
    return table


def show(table):
    lines = [line.split("\t") for line in table.read_text().splitlines()]
    widths = [max(len(line[column]) for line in lines) for column in range(len(lines[0]))]
    for line in lines:
        print("  ".join(cell.ljust(width) for cell, width in zip(line, widths)).rstrip())


def checkout(revision):
    """A clone of this repository at `revision` in target/bench, kept for the next run."""
    clone = ROOT / "target/bench/other"
    if not clone.exists():
        run(["git", "clone", "--quiet", "--shared", "--no-checkout", ROOT, clone])
    commit = run(["git", "-C", ROOT, "rev-parse", "--verify", f"{revision}^{{commit}}"], stdout=subprocess.PIPE,
                 text=True).stdout.strip()
    # The objects are shared with this repository, so the commit needs no fetch.
    run(["git", "-C", clone, "checkout", "--quiet", "--force", "--detach", commit])
    return clone


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--against", metavar="REVISION", help="compare this tree with another revision")
    parser.add_argument("--sqlite", metavar="DIR", type=Path, default=os.environ.get("SQLITE_DIR"),
                        help="the SQLite amalgamation (default: SQLITE_DIR)")
    parser.add_argument("--programs", metavar="DIR", type=Path, help="device programs built before")
    parser.add_argument("--only", metavar="NAME", action="append", help="one program; can be repeated")
    parser.add_argument("--step-machine", action="store_true", help="use the step machine for every program")
    parser.add_argument("--unchecked", action="store_true", help="do not run the circuits on their inputs")
    parser.add_argument("--jobs", type=int, default=3, help="programs counted at once (default: 3)")
    options = parser.parse_args()
    options.sqlite = Path(options.sqlite) if options.sqlite else None
    new = count(ROOT, options, "this")
    show(new)
    if options.against:
        old = count(checkout(options.against), options, "against")
        print(f"\nagainst {options.against}")
        tool = ROOT / "target/release/bennett-bench"
        sys.exit(subprocess.run([str(tool), "compare", str(old), str(new)]).returncode)


if __name__ == "__main__":
    main()
