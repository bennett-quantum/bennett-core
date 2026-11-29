#!/usr/bin/env python3
"""Executed defect witnesses for the fast checks and exact-revision push hook."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import unittest.mock

import checks

ROOT = Path(__file__).resolve().parent.parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


push = module('push', ROOT / 'scripts/pre-push.py')


class Checks(unittest.TestCase):
    def setUp(self):
        (ROOT / '.tmp').mkdir(exist_ok=True)
        self.tmp = tempfile.TemporaryDirectory(dir=ROOT / '.tmp')
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def test_hygiene_rejects_host_paths_and_litter(self):
        for name in ['session.log', 'PROGRESS.md', 'cache.pyc', '.tmp/stray.rs']:
            self.assertTrue(checks.hygiene(self.root, [Path(name)]), name)
        path = self.root / 'source.rs'
        path.write_text('const PATH: &str = "' + '/ho' + 'me/example/private";')
        self.assertIn('host-specific path', checks.hygiene(self.root, [Path('source.rs')])[0])
        path.write_text('ordinary source')
        self.assertEqual(checks.hygiene(self.root, [Path('source.rs')]), [])
        # Cargo.lock is source; unrelated lock files are litter.
        self.assertEqual(checks.hygiene(self.root, [Path('Cargo.lock')]), [])
        self.assertTrue(checks.hygiene(self.root, [Path('session.lock')]))

    def test_bare_times_reject_literals_and_accept_named_units(self):
        for name, bad, good in [
            ('run.sh', 'timeout 60 ./program\nsleep .5\ntimeout \\\n  2 ./program\n', 'timeout "$RUN_SECONDS" ./program\n'),
            ('run.py', 'import time\ntime.sleep(2)\nf(timeout=3 * 10)\n',
             'import time\ntime.sleep(WAIT_SECONDS)\nf(timeout=RUN_SECONDS)\n'),
        ]:
            (self.root / name).write_text(bad)
            self.assertEqual(len(checks.bare_times(self.root, [Path(name)])), 3 if name.endswith(".sh") else 2)
            (self.root / name).write_text(good)
            self.assertEqual(checks.bare_times(self.root, [Path(name)]), [])

    def test_bare_times_reads_extensionless_shell_scripts(self):
        # .githooks/pre-push is such a script in this tree; a literal there must be flagged like one in run.sh.
        (self.root / '.githooks').mkdir()
        hook = self.root / '.githooks/pre-push'
        hook.write_text('#!/bin/sh\nsleep 5\n')
        self.assertEqual(len(checks.bare_times(self.root, [Path('.githooks/pre-push')])), 1)

    def test_bare_times_selects_scripts_by_shebang(self):
        for name, text, found in [
            ('tool', '#!/usr/bin/env python3\nimport time\ntime.sleep(2)\n', 'bare time constant'),
            ('tool.in', '#!/usr/bin/env -S VAR=1 bash -e\ntimeout 9 ./x\n', 'bare time constant'),
            ('tool', '#! /usr/bin/perl\nsleep 5;\n', "interpreter 'perl' has no bare-time scanner"),
        ]:
            (self.root / name).write_text(text)
            self.assertIn(found, ' '.join(checks.bare_times(self.root, [Path(name)])), text)
        # A Rust inner attribute, ordinary text and binary data are not scripts.
        for text in [b'#![deny(warnings)]\nfn sleep(_: u8) {}\n', b'sleep 5\n', b'\x7fELF\xff\x00']:
            (self.root / 'lib').write_bytes(text)
            self.assertEqual(checks.bare_times(self.root, [Path('lib')]), [], text)

    def test_bare_times_flags_positional_timeouts(self):
        # Popen.wait(timeout) and Popen.communicate(input, timeout) take the timeout positionally.
        (self.root / 'run.py').write_text('import subprocess\np = subprocess.Popen(["x"])\np.wait(30)\np.communicate(None, 30)\n')
        self.assertEqual(len(checks.bare_times(self.root, [Path('run.py')])), 2)
        (self.root / 'run.py').write_text('worker.join(5)\nlock.acquire(True, -1 + 3)\nsignal.alarm(2)\n')
        self.assertEqual(len(checks.bare_times(self.root, [Path('run.py')])), 3)
        # Other positions, named durations and non-duration uses of the same names pass.
        (self.root / 'run.py').write_text(
            'p.communicate(b"30")\np.wait(timeout=RUN_SECONDS)\n", ".join(parts)\nlock.acquire(1)\nd.get(k, 0)\n')
        self.assertEqual(checks.bare_times(self.root, [Path('run.py')]), [])

    HEADER = '| ID | Names | Places | Value | Class | Reference, derivation or route |\n|---|---|---|---|---|---|\n'

    def table(self, *rows):
        """Rows (id, names, place, class[, value]); a value defaults to `1`."""
        return self.HEADER + ''.join(f'| {row[0]} | {row[1]} | `{row[2]}` | `{row[4] if len(row) > 4 else 1}` | '
                                     f'{row[3]} | why |\n' for row in rows)

    def constants_tree(self, source, *rows, other=None):
        """A tree with Rust tool sources (lib.rs, and other.rs if given) and a constants table; its file names."""
        (self.root / 'crates/tool/src').mkdir(parents=True, exist_ok=True)
        (self.root / 'docs').mkdir(exist_ok=True)
        (self.root / 'crates/tool/src/lib.rs').write_text(source)
        names = [Path('crates/tool/src/lib.rs'), Path('docs/CONSTANTS.md')]
        if other is not None:
            (self.root / 'crates/tool/src/other.rs').write_text(other)
            names.append(Path('crates/tool/src/other.rs'))
        (self.root / 'docs/CONSTANTS.md').write_text(self.table(*rows))
        return names

    LIB, OTHER = 'crates/tool/src/lib.rs', 'crates/tool/src/other.rs'

    def test_constants_reject_a_new_bare_constant(self):
        base = self.table(('B1', '`OLD_CAP`', self.LIB, 'bare', '8'))
        source = 'const OLD_CAP: usize = 8;\nconst NEW_CAP: usize = 64;\n'
        names = self.constants_tree(source, ('B1', '`OLD_CAP`', self.LIB, 'bare', '8'),
                                    ('B2', '`NEW_CAP`', self.LIB, 'bare', '64'))
        self.assertEqual(checks.constants(self.root, names, base), [
            f'{checks.CONSTANTS_TABLE}:4: the bare list gains NEW_CAP = 64 in {self.LIB}, which the base revision '
            'does not list; the bare list may only shrink'])
        # One bare row names one constant in its one defining file.
        names = self.constants_tree(source, ('B1', '`OLD_CAP`, `NEW_CAP`', self.LIB, 'bare', '8'))
        self.assertIn('a bare row names one constant', ' '.join(checks.constants(self.root, names, base)))
        # The same constant as a definition passes.
        names = self.constants_tree(source, ('B1', '`OLD_CAP`', self.LIB, 'bare', '8'),
                                    ('D1', '`NEW_CAP`', self.LIB, 'definition'))
        self.assertEqual(checks.constants(self.root, names, base), [])

    def test_constants_bind_a_bare_name_to_its_file(self):
        # A second definition of a bare name in another file is a new bare constant, whichever way it is listed.
        base = self.table(('B1', '`OLD_CAP`', self.LIB, 'bare', '8'))
        source, other = 'const OLD_CAP: usize = 8;\n', 'pub const OLD_CAP: usize = 7;\n'
        names = self.constants_tree(source, ('B1', '`OLD_CAP`', self.LIB, 'bare', '8'),
                                    ('B2', '`OLD_CAP`', self.OTHER, 'bare', '7'), other=other)
        self.assertIn(f'gains OLD_CAP = 7 in {self.OTHER}', ' '.join(checks.constants(self.root, names, base)))
        names = self.constants_tree(source, ('B1', '`OLD_CAP`', self.LIB, 'bare', '8'), other=other)
        self.assertIn(f'{self.OTHER}:1: named numeric constant OLD_CAP has no row',
                      ' '.join(checks.constants(self.root, names, base)))
        # A use place may not stand in the places of a bare row; the reason names it.
        (self.root / 'docs/CONSTANTS.md').write_text(
            self.HEADER + f'| B1 | `OLD_CAP` | `{self.LIB}`, `{self.OTHER}` | `8` | bare | why |\n')
        self.assertIn('a bare row names one constant', ' '.join(checks.constants(self.root, names, base)))

    def test_constants_compare_bare_values(self):
        base = self.table(('B1', '`OLD_CAP`', self.LIB, 'bare', '8'))
        names = self.constants_tree('const OLD_CAP: usize = 4 * 2;\n', ('B1', '`OLD_CAP`', self.LIB, 'bare', '8'))
        self.assertEqual(checks.constants(self.root, names, base),
                         [f'{checks.CONSTANTS_TABLE}:3: row B1: the value is `8`, the source has `4 * 2`'])
        names = self.constants_tree('const OLD_CAP: usize = 4 * 2;\n', ('B1', '`OLD_CAP`', self.LIB, 'bare', '4 * 2'))
        self.assertIn('gains OLD_CAP = 4 * 2', ' '.join(checks.constants(self.root, names, base)))

    def test_constants_accept_a_removed_bare_row(self):
        base = self.table(('B1', '`OLD_CAP`', self.LIB, 'bare', '8'), ('B2', '—', self.LIB, 'bare'))
        names = self.constants_tree('fn f() {}\n', ('B2', '—', self.LIB, 'bare'))
        self.assertEqual(checks.constants(self.root, names, base), [])
        # A bare row turned into a derived one passes too; an inline bare row may not gain a place.
        names = self.constants_tree('const OLD_CAP: usize = 8;\n', ('V1', '`OLD_CAP`', self.LIB, 'derived'))
        self.assertEqual(checks.constants(self.root, names, base), [])
        names = self.constants_tree('fn f() {}\n', ('B2', '—', self.OTHER, 'bare'), other='fn g() {}\n')
        self.assertIn(f'gains inline row B2 in {self.OTHER}', ' '.join(checks.constants(self.root, names, base)))

    def test_constants_reject_unlisted_and_stale_rows(self):
        names = self.constants_tree('pub const LISTED: u64 = 16;\npub(crate) static UNLISTED: u32 = 3;\n',
                                    ('D1', '`LISTED`', self.LIB, 'definition'))
        self.assertEqual(checks.constants(self.root, names, ''),
                         [f'{self.LIB}:2: named numeric constant UNLISTED has no row in {checks.CONSTANTS_TABLE}'])
        # A row for a constant that is gone, or for a file the tree lacks, is stale.
        names = self.constants_tree('fn f() {}\n', ('D1', '`LISTED`', self.LIB, 'definition'),
                                    ('D2', '—', 'crates/gone.rs', 'definition'))
        issues = ' '.join(checks.constants(self.root, names, ''))
        self.assertIn('LISTED is not a named numeric constant', issues)
        self.assertIn('crates/gone.rs is not a file of the tree', issues)
        # The right name in the wrong file covers nothing.
        names = self.constants_tree('const NEW: u8 = 2;\n', ('D1', '`NEW`', self.OTHER, 'definition'), other='')
        issues = ' '.join(checks.constants(self.root, names, ''))
        self.assertIn('NEW has no row', issues)
        self.assertIn('NEW is not a named numeric constant', issues)
        # No base, a bad class and a name pattern are problems too; so is a missing table.
        self.assertIn('no base revision', ' '.join(checks.constants(self.root, names, None)))
        names = self.constants_tree('const A_X: u8 = 2;\n', ('D1', '`A_X`', self.LIB, 'limit'))
        self.assertIn("class 'limit'", ' '.join(checks.constants(self.root, names, '')))
        names = self.constants_tree('const A_X: u8 = 2;\nconst A_Y: u8 = 3;\n', ('D1', '`A_*`', self.LIB, 'definition'))
        issues = ' '.join(checks.constants(self.root, names, ''))
        self.assertIn('list constants one by one', issues)
        self.assertIn('A_Y has no row', issues)
        (self.root / 'docs/CONSTANTS.md').unlink()
        self.assertIn('missing', checks.constants(self.root, names, '')[0])

    def rust(self, text, name='crates/t/src/lib.rs', aliases=None):
        modules = set()
        code, items = checks.rust_items(text, Path(name), modules)
        aliases = checks.rust_aliases([items]) if aliases is None else aliases
        return [key for _, key, _ in checks.rust_constants(code, items, aliases)], modules

    def test_rust_scanner_finds_numbers_by_type_and_skips_test_code(self):
        found, modules = self.rust(
            'const A: usize = 1 << 20; // const B: u8 = 2;\nconst S: &str = "7";\nstatic C: [u64; 2] = [3, 4];\n'
            'const W: Width = Width(5);\nconst G: Gate = Gate::X;\npub(super) const T: u32 = u64::BITS;\n'
            'type MyInt = u32;\ntype Wide = MyInt;\nconst ALIAS_CAP: Wide = OTHER_CAP;\n'
            '#[cfg(test)]\nmod tests {\n    const D: u8 = 9;\n    const E: &str = "}";\n}\n'
            'const AFTER: f64 = 0.5;\n#[cfg(test)]\n#[path = "x_check.rs"]\nmod x;\n')
        self.assertEqual(found, ['A', 'C', 'W', 'T', 'ALIAS_CAP', 'AFTER'])
        self.assertEqual(modules, {Path('crates/t/src/x_check.rs')})
        values = [value for *_, value in checks.rust_constants(*checks.rust_items(
            'const A: usize = 16 *\n    1024;\n', Path('a.rs'), set()), set())]
        self.assertEqual(values, ['16 * 1024'])

    def test_c_scanner_finds_constants_by_kind(self):
        c = ('#define LIMIT (1u << 16) /* bytes */\n#define F(x) (x + 1)\n#define DOUBLE(X) ((X) * 2)\n'
             '#define NAME "9"\n#define CALL main()\n#define CARRIED (FE_INVALID | FE_INEXACT)\n'
             '#define FORWARD __FLT_MANT_DIG__\n#define GUARD_H\n#define CAP (sizeof(unsigned))\n#define LETTER \'A\'\n'
             '#define MASK 0b101\nconstexpr unsigned bits = 8;\nconstexpr uint64_t area = bits * bits + LIMIT;\n'
             'constexpr int fromName = OLD_CAP;\nconstexpr int braceInit{8};\nconstexpr int parenInit(8);\n'
             'constexpr int empty{};\nconstexpr int twice(int x) { return 2 * x; }\nstatic const int member = 44;\n'
             'const unsigned fileScope = computed();\nconstexpr auto autoCap = 16;\n'
             'typedef double complex amp;\nconst amp w = cexp(I * M_PI / 4);\n'
             'const double h = 1 / sqrt(2), z = 3;\nenum { K = 4, L, M = K + 1, N = offsetof(struct s, f) };\n'
             'enum Kind { Plain, Other };\nvoid f(const Foo &a, bool b = 1) const;\nconst char *text = "12";\n'
             'namespace {\nconst unsigned inNamespace = 2;\n}\nstruct S {\n  static const int inClass = 3;\n};\n'
             'unsigned g(const Storage &storage) const {\n  const unsigned bytes = storage.bits / 8;\n'
             '  const int lowerExpr = someConst + 1;\n  const int local = 8;\n  const int fromKnown = bits;\n'
             '  if (bytes) {\n    const unsigned nested = bytes - 1;\n  }\n  return bytes;\n}\n')
        self.assertEqual([key for _, key, _ in checks.c_constants(c)],
                         ['LIMIT', 'CARRIED', 'FORWARD', 'CAP', 'LETTER', 'MASK', 'bits', 'area', 'fromName',
                          'braceInit', 'parenInit', 'empty', 'member', 'fileScope', 'autoCap', 'w', 'h', 'z', 'K', 'M',
                          'N', 'inNamespace', 'inClass', 'local', 'fromKnown'])
        # The value is the source's, with its character literal, without the comment.
        self.assertEqual(checks.c_constants('#define STANDIN_GUARD (1u << 16)   /* below it */\n#define Q \'"\'\n'),
                         [(1, 'STANDIN_GUARD', '(1u << 16)'), (2, 'Q', "\'\"\'")])
        # A constant of an included header names a constant of the file that includes it.
        self.assertEqual([key for _, key, _ in checks.c_constants(
            'void f() {\n  const int scanLimit = wordBytes;\n}\n', {'wordBytes'})], ['scanLimit'])

    def test_constants_follow_names_across_files(self):
        (self.root / 'front/include').mkdir(parents=True)
        (self.root / 'front/src').mkdir(parents=True)
        (self.root / 'docs').mkdir()
        (self.root / 'front/include/config.hpp').write_text('constexpr int wordBytes = 8;\n')
        (self.root / 'front/src/scan.cpp').write_text(
            '#include "config.hpp"\nint f() {\n  const int scanLimit = wordBytes;\n  return scanLimit;\n}\n')
        names = [Path('front/include/config.hpp'), Path('front/src/scan.cpp'), Path('docs/CONSTANTS.md')]
        (self.root / 'docs/CONSTANTS.md').write_text(self.table(('D1', '`wordBytes`', 'front/include/config.hpp',
                                                                 'definition')))
        self.assertEqual(checks.constants(self.root, names, ''),
                         [f'front/src/scan.cpp:3: named numeric constant scanLimit has no row in {checks.CONSTANTS_TABLE}'])

    def test_constants_tell_same_name_definitions_in_one_file_apart(self):
        source = 'const CAP: usize = 8;\nmod retry {\n    pub const CAP: usize = 3;\n}\n'
        base = self.table(('B1', '`CAP`', self.LIB, 'bare', '8'))
        names = self.constants_tree(source, ('B1', '`CAP`', self.LIB, 'bare', '8'))
        self.assertEqual(checks.constants(self.root, names, base), [
            f'{self.LIB}:3: named numeric constant CAP = 3 has no row of its own in {checks.CONSTANTS_TABLE}'])
        names = self.constants_tree(source, ('B1', '`CAP`', self.LIB, 'bare', '8'), ('B2', '`CAP`', self.LIB, 'bare', '3'))
        self.assertIn(f'gains CAP = 3 in {self.LIB}', ' '.join(checks.constants(self.root, names, base)))
        # A change of only the second definition is seen too.
        base = self.table(('B1', '`CAP`', self.LIB, 'bare', '8'), ('B2', '`CAP`', self.LIB, 'bare', '3'))
        names = self.constants_tree(source.replace('3', '4'), ('B1', '`CAP`', self.LIB, 'bare', '8'),
                                    ('B2', '`CAP`', self.LIB, 'bare', '3'))
        issues = ' '.join(checks.constants(self.root, names, base))
        self.assertIn('row B2: the value is `3`, the source has `8`, `4`', issues)
        self.assertIn('CAP = 4 has no row of its own', issues)

    def test_rust_values_keep_their_literals(self):
        base = self.table(('B1', '`CAP`', self.LIB, 'bare', 'b"abcd".len()'))
        names = self.constants_tree('const CAP: usize = b"abcd".len();\n', ('B1', '`CAP`', self.LIB, 'bare',
                                                                           'b"abcd".len()'))
        self.assertEqual(checks.constants(self.root, names, base), [])
        names = self.constants_tree('const CAP: usize = b"x".len();\n', ('B1', '`CAP`', self.LIB, 'bare',
                                                                        'b"abcd".len()'))
        self.assertIn('the source has `b"x".len()`', ' '.join(checks.constants(self.root, names, base)))
        # Spaces inside a literal are part of the value; outside it they are not.
        self.assertEqual([value for *_, value in checks.rust_constants(*checks.rust_items(
            'const A: usize =  b"a  b".len()  *\n 2;\n', Path('a.rs'), set()), set())], ['b"a  b".len() * 2'])

    def test_python_scanner_finds_module_constants(self):
        found = list(checks.python_constants(
            'A = 2\nB = A * 3\nC = True\nD = "4"\nE, F = 1, A\nG = min(16, B)\nH = OLD\nI = A\n'
            'J: int = 5\ndef f():\n    K = 5\nREADY: int = 8 if True else 4\nL, (M, N) = [3, (7, 9)]\n'
            'O = 8 if True else "x"\n', 'tool.py'))
        self.assertEqual([(line, key) for line, key, _ in found],
                         [(1, 'A'), (2, 'B'), (5, 'E'), (5, 'F'), (6, 'G'), (8, 'I'), (9, 'J'), (12, 'READY'),
                          (13, 'L'), (13, 'M'), (13, 'N')])

    def test_constant_sources_exclude_test_code(self):
        for name, language in [('crates/x/src/a.rs', 'rust'), ('crates/x/src/a_tests.rs', None),
                               ('crates/x/tests/a.rs', None), ('scripts/test_checks.py', None),
                               ('rt/musl/test-sigjmp.py', None), ('rt/musl/test.py', None),
                               ('front/tests/handles/standin.c', 'c'), ('front/tests/handles/limits.c', None),
                               ('rt/musl/musl-1.2.5/include/elf.h', None), ('front/src/Emit.cpp', 'c')]:
            self.assertEqual(checks.constant_language(Path(name)), language, name)

    def test_constants_table_of_this_tree_is_complete(self):
        table = (ROOT / checks.CONSTANTS_TABLE).read_text()
        self.assertEqual(checks.constants(ROOT, checks.files(ROOT), table), [])

    def constants_repo(self):
        """Commits c0 (no table), c1 (adds the table, one bare row) and c2 (adds a second bare row), with the real
        tree check as the check command; origin/main at c0."""
        base = self.init_repo()
        (self.root / 'scripts/check.sh').write_text('set -eu\npython3 scripts/checks.py\n')
        (self.root / 'scripts/checks.py').write_text((ROOT / 'scripts/checks.py').read_text())
        (self.root / 'crates/t/src').mkdir(parents=True)
        (self.root / 'docs').mkdir()
        (self.root / 'crates/t/src/lib.rs').write_text('const OLD_CAP: usize = 8;\n')
        (self.root / 'subject').unlink()
        c0 = self.commit('Base without the table')
        self.git('update-ref', 'refs/remotes/origin/main', c0)
        (self.root / 'docs/CONSTANTS.md').write_text(self.table(('B1', '`OLD_CAP`', 'crates/t/src/lib.rs', 'bare', '8')))
        c1 = self.commit('Add the table')
        (self.root / 'crates/t/src/lib.rs').write_text('const OLD_CAP: usize = 8;\nconst NEW_CAP: usize = 64;\n')
        (self.root / 'docs/CONSTANTS.md').write_text(self.table(
            ('B1', '`OLD_CAP`', 'crates/t/src/lib.rs', 'bare', '8'), ('B2', '`NEW_CAP`', 'crates/t/src/lib.rs', 'bare', '64')))
        c2 = self.commit('Add a bare constant')
        return base, c0, c1, c2

    def test_constants_base_is_the_adding_commit_when_the_base_has_no_table(self):
        _, c0, c1, c2 = self.constants_repo()
        table_c1 = self.git('show', f'{c1}:docs/CONSTANTS.md') + '\n'
        self.assertEqual(checks.recorded_table(self.root, c0, c1), '')
        self.assertEqual(checks.recorded_table(self.root, c0, c2), table_c1)
        self.assertEqual(checks.recorded_table(self.root, c1, c2), table_c1)
        self.assertIsNone(checks.recorded_table(self.root, '0' * 40, c2))
        environment = {key: value for key, value in os.environ.items() if not key.startswith('BENNETT_CHECK_BASE')}
        with unittest.mock.patch.dict(os.environ, environment, clear=True):
            self.assertEqual(checks.base_table(self.root), table_c1)  # HEAD is c2
        for value, expected in [('bogus', None), (c0, table_c1)]:
            with unittest.mock.patch.dict(os.environ, environment | {'BENNETT_CHECK_BASE': value}, clear=True):
                self.assertEqual(checks.base_table(self.root), expected, value)
        (self.root / '.tmp').mkdir()
        given = self.root / '.tmp/base.md'
        given.write_text('| B1 |')
        for value, expected in [('', None), (str(self.root / '.tmp/absent'), None), (str(given), '| B1 |')]:
            with unittest.mock.patch.dict(os.environ, {'BENNETT_CHECK_BASE_TABLE': value}):
                self.assertEqual(checks.base_table(self.root), expected)

    def test_push_hook_ratchets_stacked_commits_and_ignores_the_callers_base(self):
        _, c0, c1, c2 = self.constants_repo()
        environment = {key: value for key, value in os.environ.items() if not key.startswith('BENNETT_CHECK')}
        def pushes(sha, extra=()):
            with unittest.mock.patch.dict(os.environ, environment | dict(extra), clear=True):
                try:
                    push.main(self.root, [f'HEAD {sha} refs/heads/topic {c0}'])
                except (RuntimeError, subprocess.CalledProcessError):
                    return False
                return True
        self.assertTrue(pushes(c1))  # the commit that adds the table
        self.assertFalse(pushes(c2))  # stacked on it before it lands
        self.git('update-ref', 'refs/remotes/origin/main', c1)
        self.assertFalse(pushes(c2))
        for base in [c2, c0, 'bogus']:
            self.assertFalse(pushes(c2, {'BENNETT_CHECK_BASE': base}), base)
        self.assertTrue(pushes(c1))
        self.git('update-ref', '-d', 'refs/remotes/origin/main')
        with self.assertRaisesRegex(RuntimeError, 'no base revision'):
            with unittest.mock.patch.dict(os.environ, environment, clear=True):
                push.main(self.root, [f'HEAD {c1} refs/heads/topic {c0}'])

    def test_constants_base_is_a_merge_that_introduces_the_table(self):
        c0 = self.init_repo()
        (self.root / 'scripts/check.sh').write_text('set -eu\npython3 scripts/checks.py\n')
        (self.root / 'scripts/checks.py').write_text((ROOT / 'scripts/checks.py').read_text())
        (self.root / 'crates/t/src').mkdir(parents=True)
        (self.root / 'crates/t/src/lib.rs').write_text('const OLD: usize = 8;\n')
        (self.root / 'subject').unlink()
        c0 = self.commit('Base')
        self.git('update-ref', 'refs/remotes/origin/main', c0)
        self.git('switch', '-qc', 'side')
        (self.root / 'side').touch()
        self.commit('Side change')
        self.git('switch', '-q', 'main')
        (self.root / 'main').touch()
        self.commit('Main change')
        self.git('merge', '--quiet', '--no-commit', 'side')
        (self.root / 'docs').mkdir()
        (self.root / 'docs/CONSTANTS.md').write_text(self.table(('B1', '`OLD`', 'crates/t/src/lib.rs', 'bare', '8')))
        merge = self.commit('Integrate side and introduce the table')
        with (self.root / 'crates/t/src/lib.rs').open('a') as source:
            source.write('const NEW: usize = 2;\n')
        with (self.root / 'docs/CONSTANTS.md').open('a') as table:
            table.write('| B2 | `NEW` | `crates/t/src/lib.rs` | `2` | bare | why |\n')
        tip = self.commit('Add another bare limit')
        recorded = self.git('show', f'{merge}:docs/CONSTANTS.md') + '\n'
        self.assertEqual(checks.recorded_table(self.root, c0, tip), recorded)
        self.assertEqual(checks.recorded_table(self.root, c0, merge), '')
        environment = {key: value for key, value in os.environ.items() if not key.startswith('BENNETT_CHECK')}
        with unittest.mock.patch.dict(os.environ, environment, clear=True):
            with self.assertRaises(subprocess.CalledProcessError):
                push.main(self.root, [f'HEAD {tip} refs/heads/topic {c0}'])
            push.main(self.root, [f'HEAD {merge} refs/heads/topic {c0}'])
            # A working tree on top of the introducing commit is compared with its table.
            self.git('checkout', '-q', '--detach', merge)
            self.assertEqual(checks.base_table(self.root), recorded)
            self.git('show', f'{tip}:docs/CONSTANTS.md')
            (self.root / 'docs/CONSTANTS.md').write_text(self.git('show', f'{tip}:docs/CONSTANTS.md') + '\n')
            (self.root / 'crates/t/src/lib.rs').write_text(self.git('show', f'{tip}:crates/t/src/lib.rs') + '\n')
            names = [Path('crates/t/src/lib.rs'), Path('docs/CONSTANTS.md')]
            self.assertIn('gains NEW = 2', ' '.join(checks.constants(self.root, names, checks.base_table(self.root))))
        # Two commits that each introduce the table leave no base to compare with.
        self.git('checkout', '-q', '--force', '-b', 'other', c0)
        (self.root / 'docs').mkdir(exist_ok=True)
        (self.root / 'docs/CONSTANTS.md').write_text(self.table(('D1', '`OLD`', 'crates/t/src/lib.rs', 'definition')))
        self.commit('Introduce the table again')
        self.git('merge', '--quiet', '-X', 'ours', '-m', 'Join both', tip)
        self.assertIsNone(checks.recorded_table(self.root, c0, 'HEAD'))

    def test_hygiene_reads_files_that_are_not_utf8(self):
        # One Latin-1 byte must not hide a home path in the rest of a text file.
        (self.root / 'notes.txt').write_bytes(b'caf\xe9 /ho' b'me/example/private\n')
        self.assertIn('host-specific path', ' '.join(checks.hygiene(self.root, [Path('notes.txt')])))

    def test_hygiene_reads_wide_text_and_binary_data(self):
        home = '/ho' 'me/example/private'
        for data in [('first\n' + home).encode('utf-16'), ('x\n' + home).encode('utf-32'),
                     b'\x7fELF\x00\xff\xfe\n\x85' + home.encode() + b'\x00']:
            (self.root / 'blob').write_bytes(data)
            self.assertEqual(checks.hygiene(self.root, [Path('blob')]), ['blob:2: host-specific path'], data)
        (self.root / 'blob').write_bytes(b'\xff\xfe\x00\x00\x00\xd8')
        self.assertEqual(checks.hygiene(self.root, [Path('blob')]), [])

    def test_amend_subject_is_rejected_on_main(self):
        base = self.init_repo()
        (self.root / 'note').write_text('amended')
        self.commit('amend! Accepted base')
        tip = self.git('rev-parse', 'HEAD')
        self.assertEqual(len(push.wip_commits(self.root, tip, base)), 1)
        with self.assertRaisesRegex(RuntimeError, 'unfinished commits'):
            push.main(self.root, [f'HEAD {tip} refs/heads/main {base}'])
        # git itself writes the subject: commit --fixup=amend: and --fixup=reword:.
        self.git('-c', 'core.editor=true', 'commit', '-q', '--allow-empty', '--fixup=reword:' + base)
        self.assertEqual(len(push.wip_commits(self.root, self.git('rev-parse', 'HEAD'), base)), 2)

    def git(self, *args):
        return push.git(self.root, *args)

    def init_repo(self):
        self.git('init', '-q', '-b', 'main')
        self.git('config', 'core.hooksPath', '/dev/null')
        self.git('config', 'commit.gpgsign', 'false')
        self.git('config', 'user.name', 'Check fixture')
        self.git('config', 'user.email', 'fixture@example.invalid')
        (self.root / '.gitignore').write_text('.tmp/\n')
        (self.root / 'scripts').mkdir()
        # An intentionally tiny test command proves which source the real archiver supplies.
        (self.root / 'scripts/check.sh').write_text('set -eu\ngrep -qx good subject\n')
        (self.root / 'subject').write_text('good\n')
        accepted = self.commit('Accepted base')
        # The push hook needs a base revision: the fixture's `main` as fetched.
        self.git('update-ref', 'refs/remotes/origin/main', accepted)
        return accepted

    def commit(self, subject):
        self.git('add', '.')
        self.git('commit', '-qm', subject)
        return self.git('rev-parse', 'HEAD')

    def test_exact_revision_rejects_bad_non_head_despite_clean_head(self):
        good = self.init_repo()
        (self.root / 'subject').write_text('bad\n')
        bad = self.commit('Introduce seeded defect')
        self.git('checkout', '-q', '--detach', good)
        # A dirty file, cached artifacts, and HEAD cannot repair the pushed revision.
        (self.root / 'subject').write_text('good\n')
        with self.assertRaises(subprocess.CalledProcessError):
            push.main(self.root, [f'refs/heads/other {bad} refs/heads/topic {good}'])
        push.main(self.root, [f'HEAD {good} refs/heads/topic {bad}'])

    def test_exact_revision_passes_good_sha_despite_dirty_bad_checkout(self):
        good = self.init_repo()
        (self.root / 'subject').write_text('bad\n')
        push.main(self.root, [f'HEAD {good} refs/heads/topic {"0" * 40}'])
        # Branch deletion does not run the checks.
        push.main(self.root, [f'(delete) {"0" * 40} refs/heads/topic {good}'])

    def test_wip_ancestor_is_rejected_on_main_but_allowed_on_topic(self):
        base = self.init_repo()
        (self.root / 'note').write_text('unfinished')
        wip = self.commit('WIP: seeded unfinished ancestor')
        (self.root / 'note').write_text('finished tip')
        tip = self.commit('Finish tip')
        self.assertEqual(len(push.wip_commits(self.root, tip, base)), 1)
        self.assertIn(wip[:7], push.wip_commits(self.root, tip, '0' * 40)[0])
        with self.assertRaisesRegex(RuntimeError, 'unfinished commits'):
            push.main(self.root, [f'HEAD {tip} refs/heads/main {base}'])
        push.main(self.root, [f'HEAD {tip} refs/heads/wip/checks {base}'])
        self.assertEqual(push.wip_commits(self.root, base, '0' * 40), [])

    def mutation_step(self, file, before, after):
        self.init_repo()
        path = self.root / file
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(before if isinstance(before, bytes) else before.encode())
        base = self.commit('Add mutation fixture')
        path.write_bytes(after if isinstance(after, bytes) else after.encode())
        self.commit('Change mutation fixture')
        return base

    def run_mutation(self, base, *flags, listing=b'', diagnostic='', status=0, package_dir='.',
                     metadata_output=None, metadata_status=0, mutation_status=0):
        # Run the CLI on a real Git diff with a fake Cargo so these tests need no mutation tool or builds.
        bin_dir = self.root / '.tmp/bin'
        bin_dir.mkdir(parents=True, exist_ok=True)
        cargo = bin_dir / 'cargo'
        self.cargo_invocations = bin_dir / 'invocations'
        self.cargo_invocations.write_text('')
        metadata = {'workspace_default_members': ['fixture'], 'packages': [
            {'id': 'fixture', 'name': 'fixture',
             'manifest_path': str(self.root / package_dir / 'Cargo.toml')}]}
        if metadata_output is None:
            metadata_output = json.dumps(metadata)
        if isinstance(metadata_output, str):
            metadata_output = metadata_output.encode()
        if isinstance(listing, str):
            listing = listing.encode()
        cargo.write_text(
            '#!/usr/bin/env python3\n'
            'import json, sys\n'
            f'with open({str(self.cargo_invocations)!r}, "a") as invocations:\n'
            '    invocations.write(json.dumps(sys.argv[1:]) + "\\n")\n'
            'if sys.argv[1] == "metadata":\n'
            f'    sys.stdout.buffer.write({metadata_output!r})\n'
            f'    sys.exit({metadata_status})\n'
            'elif sys.argv[1] == "mutants" and sys.argv[-2:] == ["--list", "--json"]:\n'
            f'    sys.stdout.buffer.write({listing!r})\n'
            f'    sys.stderr.write({diagnostic!r})\n'
            f'    sys.exit({status})\n'
            'elif sys.argv[1] == "mutants":\n'
            f'    sys.exit({mutation_status})\n'
            'else:\n'
            '    sys.exit("unexpected cargo invocation: " + repr(sys.argv[1:]))\n')
        cargo.chmod(0o755)
        env = os.environ | {'PATH': os.pathsep.join([str(bin_dir), os.environ['PATH']]),
                            'BENNETT_FRONT': str(self.root / 'missing-front')}
        return subprocess.run(
            [sys.executable, str(ROOT / 'scripts/mutate-diff.py'), base, *flags],
            cwd=self.root, env=env, encoding='utf-8', errors='surrogateescape', capture_output=True)

    def mutant_invocations(self):
        commands = [json.loads(row) for row in self.cargo_invocations.read_text().splitlines()]
        return [command for command in commands if command[0] == 'mutants']

    def assert_empty_mutation_set(self, result, diagnostic=''):
        self.assertEqual(result.returncode, 1, result)
        self.assertEqual(result.stderr, diagnostic +
                         'no generated Rust mutants in this diff: record explicit seeded edits for unsupported changes\n')
        self.assertNotIn('changed-line mutants selected', result.stdout)
        [preview] = self.mutant_invocations()
        self.assertEqual(preview[-2:], ['--list', '--json'])

    def test_mutation_docs_only_rejects_blank_listing(self):
        base = self.mutation_step('README.md', 'Before\n', 'After\n')
        diagnostic = ' INFO Diff changes no Rust source files\n'
        for flags in [('--list',), ()]:
            with self.subTest(flags=flags):
                self.assert_empty_mutation_set(
                    self.run_mutation(base, *flags, diagnostic=diagnostic), diagnostic)

    def test_mutation_rust_comment_only_rejects_empty_array(self):
        source = 'pub fn increment(x: u32) -> u32 { x + 1 }\n'
        base = self.mutation_step('src/lib.rs', source, '// Increment an integer.\n' + source)
        for flags in [('--list',), ()]:
            with self.subTest(flags=flags):
                self.assert_empty_mutation_set(self.run_mutation(base, *flags, listing='[]\n'))

    def test_mutation_empty_front_harness_diff_does_not_require_front_build(self):
        base = self.mutation_step('front/tests/tests/smoke.rs', '#[test]\nfn smoke() {}\n',
                                  '#[test]\nfn smoke() { assert_eq!(1 + 1, 2); }\n')
        self.assert_empty_mutation_set(self.run_mutation(base, listing='[]\n', package_dir='front/tests'))

    def test_mutation_lists_candidates_for_changed_rust_code(self):
        base = self.mutation_step('src/lib.rs', 'pub fn f(x: u32) -> u32 { x + 1 }\n',
                                  'pub fn f(x: u32) -> u32 { x + 2 }\n')
        candidate = {'file': 'src/lib.rs', 'replacement': '-'}
        result = self.run_mutation(base, '--list', listing=json.dumps([candidate]))
        self.assertEqual(result.returncode, 0, result)
        self.assertEqual(result.stderr, '')
        self.assertIn('1 changed-line mutants selected\n', result.stdout)
        self.assertIn(str(candidate), result.stdout)

    def test_mutation_preserves_tool_failure(self):
        base = self.mutation_step('src/lib.rs', 'pub fn f() {}\n', 'pub fn g() {}\n')
        diagnostic = 'Error: failed to parse input diff\n'
        for flags in [('--list',), ()]:
            with self.subTest(flags=flags):
                result = self.run_mutation(base, *flags, status=2, diagnostic=diagnostic)
                self.assertEqual(result.returncode, 2, result)
                self.assertIn(diagnostic, result.stderr)
                self.assertIn('cargo mutants --list --json failed (exit 2)', result.stderr)
                self.assertNotIn('no generated Rust mutants', result.stderr)
                self.assertNotIn('Traceback', result.stderr)

    def test_mutation_rejects_invalid_list_output(self):
        base = self.mutation_step('src/lib.rs', 'pub fn f() {}\n', 'pub fn g() {}\n')
        for listing, message in [('invalid JSON', 'returned invalid JSON'), ('{}', 'expected a JSON array')]:
            with self.subTest(listing=listing):
                result = self.run_mutation(base, '--list', listing=listing)
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(message, result.stderr)
                self.assertNotIn('no generated Rust mutants', result.stderr)
                self.assertNotIn('Traceback', result.stderr)

    def test_mutation_passes_git_diff_as_bytes(self):
        base = self.mutation_step('src/lib.rs', b'// caf\xe9\nfn f() {}\n', b'// caf\xe9\nfn g() {}\n')
        result = self.run_mutation(base, '--list', listing='[{"file": "src/lib.rs"}]')
        self.assertEqual(result.returncode, 0, result)
        [preview] = self.mutant_invocations()
        patch = Path(preview[preview.index('--in-diff') + 1])
        expected = subprocess.check_output(['git', 'diff', '--no-ext-diff', '--no-renames', base, 'HEAD'],
                                           cwd=self.root)
        self.assertIn(b'caf\xe9', expected)
        self.assertEqual(patch.read_bytes(), expected)

    def test_mutation_selects_changed_package_with_non_ascii_path(self):
        directory = 'craté'
        base = self.mutation_step(f'{directory}/src/lib.rs', 'fn f() {}\n', 'fn g() {}\n')
        metadata = {'workspace_default_members': [], 'packages': [
            {'id': 'fixture', 'name': 'fixture',
             'manifest_path': str(self.root / directory / 'Cargo.toml')}]}
        result = self.run_mutation(base, '--list', listing='[{}]', metadata_output=json.dumps(metadata))
        self.assertEqual(result.returncode, 0, result)
        [preview] = self.mutant_invocations()
        self.assertEqual(preview[-4:], ['--test-package', 'fixture', '--list', '--json'])

    def test_mutation_preserves_failed_preview_bytes_and_status(self):
        base = self.mutation_step('src/lib.rs', 'fn f() {}\n', 'fn g() {}\n')
        result = self.run_mutation(base, listing=b'bad byte \xff\n', status=23)
        self.assertEqual(result.returncode, 23, result)
        self.assertIn(b'bad byte \xff\n', result.stderr.encode('utf-8', 'surrogateescape'))
        self.assertIn('cargo mutants --list --json failed (exit 23)', result.stderr)
        self.assertNotIn('Traceback', result.stderr)
        self.assertEqual(len(self.mutant_invocations()), 1)

    def test_mutation_rejects_non_utf8_json(self):
        base = self.mutation_step('src/lib.rs', 'fn f() {}\n', 'fn g() {}\n')
        for options, command in [({'listing': b'["\xff"]'}, 'cargo mutants --list --json'),
                                 ({'metadata_output': b'{"name":"\xff"}'}, 'cargo metadata')]:
            with self.subTest(command=command):
                result = self.run_mutation(base, '--list', **options)
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(f'{command} returned invalid JSON', result.stderr)
                self.assertNotIn('Traceback', result.stderr)

    def test_mutation_rejects_nonfinite_json_numbers(self):
        base = self.mutation_step('src/lib.rs', 'fn f() {}\n', 'fn g() {}\n')
        metadata = '{{"workspace_default_members": [], "packages": [], "extra": {}}}'
        for number in ['NaN', 'Infinity', '-Infinity', '1e1000', '-1e1000']:
            for options, command in [({'listing': f'[{number}]'}, 'cargo mutants --list --json'),
                                     ({'metadata_output': metadata.format(number)}, 'cargo metadata')]:
                with self.subTest(number=number, command=command):
                    result = self.run_mutation(base, '--list', **options)
                    self.assertEqual(result.returncode, 1, result)
                    self.assertIn(f'{command} returned invalid JSON', result.stderr)
                    self.assertNotIn('Traceback', result.stderr)

    def test_mutation_preserves_metadata_and_git_failure_status(self):
        base = self.mutation_step('src/lib.rs', 'fn f() {}\n', 'fn g() {}\n')
        result = self.run_mutation(base, metadata_output=b'metadata failed \xfe\n', metadata_status=47)
        self.assertEqual(result.returncode, 47, result)
        self.assertIn(b'metadata failed \xfe\n', result.stderr.encode('utf-8', 'surrogateescape'))
        self.assertNotIn('Traceback', result.stderr)
        self.assertEqual(self.mutant_invocations(), [])
        result = self.run_mutation('missing-base')
        self.assertEqual(result.returncode, 128, result)
        self.assertIn('missing-base', result.stderr)
        self.assertNotIn('Traceback', result.stderr)

    def test_mutation_default_runs_the_previewed_selection(self):
        base = self.mutation_step('src/lib.rs', 'fn f() {}\n', 'fn g() {}\n')
        listing = '[{"file": "src/lib.rs", "replacement": "()"}]'
        result = self.run_mutation(base, '--list', listing=listing, mutation_status=4)
        self.assertEqual(result.returncode, 0, result)
        [preview] = self.mutant_invocations()
        self.assertEqual(preview[-2:], ['--list', '--json'])

        result = self.run_mutation(base, listing=listing, mutation_status=4)
        self.assertEqual(result.returncode, 4, result)
        self.assertIn('1 changed-line mutants selected', result.stdout)
        self.assertEqual(self.mutant_invocations(), [preview, preview[:-2]])


if __name__ == '__main__':
    unittest.main()
