#!/usr/bin/env python3
"""Compile one C program of one or more units and resolve musl archive members, then emit its device program.

Every unit, the program's and the runtime's own, is compiled with bennett-cc, which includes the declarations file
front/include/bq-prefix.h by force and makes the declaration check of docs/HANDLES.md, section 4; musl's members were
compiled with it by build.py. A unit that uses the handle interface includes bq.h itself.

The program's unit is C (.c), preprocessed C (.i), or LLVM IR (.ll, .bc), by the name it resolves to. A .i that
holds the declarations file (preprocessed from a unit that includes bq.h, or with `-include bq-prefix.h`) is compiled
as it is, as clang compiles one; any other .i is compiled as C, so that bennett-cc includes the declarations file
ahead of it (rt/musl/README.md says what a second preprocessing changes). Every function defined in a module linked,
archive members included, must carry bennett-cc's mark (`!bennett.cc`, on the function); a module with one that lacks
it is refused by name, so that a member compiled by another compiler, or merged beforehand from such a unit, and
supplied through --libdir is not linked unchecked."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# The files link.py writes beside its output's temporary folder, or in the --keep folder.
INTERMEDIATES = ["program.bc", "runtime.bc", "start.bc", "vfs.bc", "devices.bc", "models.bc", "inputs.c", "inputs.bc",
                 "linked.bc", "linked.ll"]
# A function definition in LLVM text, and the metadata bennett-cc attaches to every function it defines in a unit
# that passed its declaration check (front/src/UnitMark.h).
DEFINITION = re.compile(r'^define [^\n]*?(@(?:"[^"]*"|[^\s("]+))\(', re.M)
MARK = " !bennett.cc !"


def run(args, **kwargs):
    return subprocess.run([str(a) for a in args], check=True, **kwargs)


def unmarked(modules):
    """(module, function) for each module among `modules` (bitcode files) that defines a function without
    bennett-cc's mark, naming the first such function."""
    def lacks(module):
        text = run(["llvm-dis-18", module, "-o", "-"], capture_output=True, text=True).stdout
        for line in text.splitlines():
            if line.startswith("define ") and MARK not in line:
                return module, DEFINITION.match(line)[1]
        return None
    with ThreadPoolExecutor() as pool:
        return [found for found in pool.map(lacks, modules) if found is not None]


def main_parameters(ir):
    """The number of parameters of the external definition of main in a module's LLVM text, or None if it has none."""
    match = re.search(r"^define (?!(?:internal|private) )[^\n]* @main\(([^\n]*)\)", ir, re.M)
    if match is None:
        return None
    if "..." in match[1]:
        raise SystemExit("the program needs a defined nonvariadic int main")
    count = 0 if not match[1].strip() else len(match[1].split(","))
    if count > 3:
        raise SystemExit("main has more than three parameters")
    return count


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, usage="%(prog)s [options] source... -o OUTPUT [-- ARGUMENT ...]",
        epilog="run input: the strings after the first -- are main's argv[1], argv[2], ...")
    parser.add_argument("source", type=Path, nargs="+", help="the program's units")
    parser.add_argument("-o", required=True, type=Path)
    parser.add_argument("--libdir", type=Path, default=ROOT / "target/musl")
    parser.add_argument("--front", type=Path, default=ROOT / "target/front/bennett-front")
    parser.add_argument("--driver", type=Path, help="bennett-cc (default: beside --front)")
    parser.add_argument("--arena-bytes", type=int, default=1 << 20)
    parser.add_argument("--stack-bytes", type=int, default=1 << 20)
    parser.add_argument("--region-budget", type=int, default=100000)
    parser.add_argument("--clang-flag", action="append", default=[])
    parser.add_argument("--keep", type=Path, help="retain intermediate files in this directory")
    parser.add_argument("--clock-start", type=int, default=0, help="run input: initial unsigned nanoseconds")
    parser.add_argument("--entropy-image", type=Path, help="run input: exact entropy bytes (default empty)")
    parser.add_argument("--file-image", type=Path, help="run input: JSON mapping absolute file paths to hex bytes")
    parser.add_argument("--argv0", default="prog", metavar="STRING", help="run input: argv[0] (default prog)")
    parser.add_argument("--argument-bytes", type=int,
                        help="the size of the arguments' area: their bytes, each with its NUL, must fit (default:"
                             " exactly those bytes; give the same size to relinks whose code must not change)")
    # Each argument of main is a string of link.py's own command line, so the host limits it as natively.
    options, run_args = sys.argv[1:], []
    if "--" in options:
        split = options.index("--")
        options, run_args = options[:split], options[split + 1:]
    args = parser.parse_args(options)
    args.run_args = run_args
    if not 0 <= args.clock_start < 1 << 64:
        parser.error("--clock-start must fit in an unsigned 64-bit integer")
    lib = args.libdir.resolve()
    args.o = args.o.resolve()
    args.o.parent.mkdir(parents=True, exist_ok=True)
    driver = (args.driver or args.front.with_name("bennett-cc")).resolve()
    flags = json.loads((lib / "cflags.json").read_text())
    if args.arena_bytes < 4096 or args.arena_bytes % 4096:
        parser.error("--arena-bytes must be a positive whole number of 4096-byte pages")
    if not (lib / "index.tsv").exists():
        run(["python3", HERE / "resolve.py", lib / "members.txt", lib / "index.tsv"])
    temporary = tempfile.TemporaryDirectory(dir=args.o.parent) if args.keep is None else None
    scratch = Path(temporary.name) if temporary else args.keep.resolve()
    scratch.mkdir(parents=True, exist_ok=True)
    common = ["-O0", "-Xclang", "-disable-O0-optnone", "-gline-tables-only"]
    # bennett-cc takes clang's options, then `-o OUTPUT UNIT`; it adds -emit-llvm -c itself.
    def compile_unit(options, source, output):
        run([driver, *options, "-o", output, source])
    program = [scratch / f"program-{k}.bc" for k in range(len(args.source))]
    # link.py writes only its intermediate files (in the --keep folder or a temporary one), the links of a .i in a
    # temporary folder of its own, and the output, never an input: a unit that is one of those files is refused.
    written = {(scratch / name).resolve() for name in INTERMEDIATES} | {unit.resolve() for unit in program}
    resolved = [unit.resolve() for unit in args.source]
    for unit, source in zip(args.source, resolved):
        if source.suffix not in (".c", ".i", ".ll", ".bc"):
            parser.error(f"{unit}: a unit is C (.c), preprocessed C (.i) or LLVM IR (.ll, .bc)")
        if source in written | {args.o.resolve()}:
            parser.error(f"{unit}: a unit must not be the output or one of link.py's intermediate files")
    for source, output in zip(resolved, program):
        headers = ["-nostdinc", "-isystem", HERE / "include", "-isystem", lib / "sysroot/include"]
        with tempfile.TemporaryDirectory(dir=scratch) as aliases:
            language = []
            if source.suffix == ".i":
                # bennett-cc takes a C unit by the name .c, here a link in a folder of link.py's own. A .i that holds
                # the declarations file (its array of references, a name reserved to the implementation) is compiled
                # as it is, as preprocessed C; any other .i is compiled as C, so that bennett-cc includes the
                # declarations file ahead of it, and its text is preprocessed a second time (rt/musl/README.md).
                held = b"__bennett_references_" in source.read_bytes()
                alias = Path(aliases) / "unit.c"
                alias.symlink_to(source)
                language, headers, source = (["-x", "cpp-output"] if held else []), [], alias
            compile_unit([*common, *headers, *language, *args.clang_flag], source, output)
    # The program's units linked in the order given, as a native link of its objects resolves them. Start-up
    # passes the arguments of the main that wins the whole link, the library's members included: the one external
    # definition, not a unit's private function of that symbol name or a weak one that another definition
    # replaces. A first guess from the program's units is checked after each selection of members below.
    run(["llvm-link-18", *program, "-o", scratch / "program.bc"])
    ir = run(["llvm-dis-18", scratch / "program.bc", "-o", "-"], capture_output=True, text=True).stdout
    count = main_parameters(ir) or 0
    # Inputs are data in the run image, never host calls made by the device. Keep them separately
    # compilable: the linked C functions consume these bytes with ordinary journalled loads/stores.
    entropy = args.entropy_image.read_bytes() if args.entropy_image else b""
    files = json.loads(args.file_image.read_text()) if args.file_image else {}
    if not isinstance(files, dict):
        parser.error("--file-image must be an object mapping absolute paths to hex strings")
    contents = []
    for path, data in files.items():
        if not isinstance(path, str) or not path.startswith("/") or "\0" in path or path.endswith("/") or any(x in ("", ".", "..") for x in path[1:].split("/")):
            parser.error("file-image paths must be canonical absolute regular-file paths")
        try:
            contents.append((path, bytes.fromhex(data)))
        except (ValueError, TypeError):
            parser.error("file-image values must be hex strings")
    file_paths = {path for path, _ in contents}
    if file_paths & {"/dev", "/tmp", "/dev/null", "/dev/zero", "/dev/random", "/dev/urandom", "/dev/console"}:
        parser.error("file-image paths must not replace built-in namespace entries")
    if any(str(parent) in file_paths for path in file_paths for parent in Path(path).parents):
        parser.error("a file-image path cannot be another file's parent directory")
    def cbytes(data):
        return '"' + ''.join(f"\\x{x:02x}" for x in data) + '"'
    # The arguments are the host's exact bytes (os.fsencode undoes Python's decoding of non-UTF-8 bytes),
    # NUL-terminated and contiguous, as Linux lays them out; start.c builds argv from them (start.h).
    strings = [os.fsencode(text) for text in [args.argv0, *args.run_args]]
    if any(b"\0" in string for string in strings):
        parser.error("an argument cannot contain a NUL byte")
    argument_bytes = b"".join(string + b"\0" for string in strings)
    area = len(argument_bytes) if args.argument_bytes is None else args.argument_bytes
    if len(argument_bytes) > area:
        parser.error(f"the arguments need {len(argument_bytes)} bytes with their NULs; raise --argument-bytes")
    inputs_c = ['#include <stdint.h>', '#include <fcntl.h>', '#include <unistd.h>', '#include <sys/stat.h>',
                '#include "start.h"',
                f'const uint64_t __bennett_clock_start = {args.clock_start}ULL;',
                f'const uint64_t __bennett_entropy_size = {len(entropy)}ULL;',
                f'const unsigned char __bennett_entropy_image[] = {cbytes(entropy)};',
                f'size_t __bennett_argument_count = {len(strings)};',
                f'char __bennett_argument_bytes[{area}] = {cbytes(argument_bytes)};',
                'void __bennett_input_files(void) {']
    directories = {"/dev", "/tmp"}
    for path, data in contents:
        for directory in reversed(Path(path).parents):
            if str(directory) not in ("/", ".", "/dev") and str(directory) not in directories:
                inputs_c.append(f'if (mkdir({cbytes(str(directory).encode())}, 0755)) __builtin_trap();')
                directories.add(str(directory))
        inputs_c += ['{', f'int fd = open({cbytes(path.encode())}, O_CREAT|O_EXCL|O_WRONLY, 0644);',
                     f'if (fd < 0 || write(fd, {cbytes(data)}, {len(data)}) != {len(data)} || close(fd)) __builtin_trap();', '}']
    inputs_c.append('}')
    (scratch / "inputs.c").write_text('\n'.join(inputs_c))
    sources = [("runtime.c", "runtime.bc", [f"-DBENNETT_ARENA_BYTES={args.arena_bytes}"]),
               ("start.c", "start.bc", [f"-DMAIN_ARGS={count}"]),
               ("vfs.c", "vfs.bc", []), ("devices.c", "devices.bc", []), ("models.c", "models.bc", [])]
    for source, output, extra in sources:
        compile_unit([*flags, *common, *extra], HERE / source, scratch / output)
    compile_unit([*flags, *common, "-I", HERE], scratch / "inputs.c", scratch / "inputs.bc")
    # The program's units in the order given. Among weak definitions of one symbol the linker keeps the first, so
    # of the weak objects of bq.h (the scope list, the fault set) the first unit's definition is kept, as natively
    # with the objects in that order; the C library's and the device's units carry none, since they include only
    # the declarations file (docs/HANDLES.md, section 15, R4).
    inputs = [*(scratch / output for _, output, _ in sources), scratch / "program.bc", scratch / "inputs.bc"]
    roots, marked = [], set()
    for _ in range(16):
        selected = run(["python3", HERE / "resolve.py", lib / "members.txt", lib / "index.tsv", *inputs, *roots],
                       capture_output=True, text=True).stdout.splitlines()
        refused = unmarked([module for module in [*inputs, *selected] if module not in marked])
        if refused:
            module, function = refused[0]
            raise SystemExit(f"{module} lacks bennett-cc's mark (!bennett.cc) on its function {function}: that "
                             "function was not compiled by bennett-cc, or was merged in from a unit that was not, so "
                             "it has not passed the declaration check; rebuild the library with rt/musl/build.py, or "
                             "compile each of the member's units with bennett-cc")
        marked.update([*inputs, *selected])
        run(["llvm-link-18", *inputs, *selected, "-o", scratch / "linked.bc"])
        run(["llvm-dis-18", scratch / "linked.bc", "-o", scratch / "linked.ll"])
        winner = main_parameters((scratch / "linked.ll").read_text())
        if winner is None:
            raise SystemExit("the program needs a defined nonvariadic int main")
        if winner != count:
            # A member selected from the library defines the main that wins: start-up passes its parameters.
            count = winner
            compile_unit([*flags, *common, f"-DMAIN_ARGS={count}"], HERE / "start.c", scratch / "start.bc")
            continue
        run(["python3", HERE / "weak.py", scratch / "linked.ll", scratch / "linked.ll"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        run(["llvm-as-18", scratch / "linked.ll", "-o", scratch / "linked.bc"])
        result = subprocess.run([str(args.front.resolve()), str(scratch / "linked.bc"), "-o", str(args.o),
                                 "--stack-bytes", str(args.stack_bytes), "--region-budget", str(args.region_budget)],
                                capture_output=True, text=True)
        if result.returncode == 0:
            return
        missing = re.search(r"^not handled yet: a call to @([^,]+), which has no definition", result.stderr, re.M)
        index = (lib / "index.tsv").read_text()
        if missing and missing[1] not in roots and re.search(r"\t(?:strong|weak)\t" + re.escape(missing[1]) + r"$", index, re.M):
            roots += ["-u", missing[1]]
            continue
        raise SystemExit(result.stderr)
    raise SystemExit("library resolution did not settle after 16 rounds")


if __name__ == "__main__":
    main()
