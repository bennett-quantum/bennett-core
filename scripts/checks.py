#!/usr/bin/env python3
"""Fast tree checks. No hit-count thresholds or per-file exemptions; the one recorded list is the bare rows of
docs/CONSTANTS.md, which may only shrink."""
import ast
import os
from pathlib import Path
import re
import subprocess
import sys


def files(root):
    manifest = os.environ.get('BENNETT_CHECK_MANIFEST')
    if manifest:
        return [Path(name) for name in Path(manifest).read_text().splitlines()]
    names = subprocess.check_output(
        ['git', '-C', str(root), 'ls-files', '-z', '--cached', '--others', '--exclude-standard']
    ).decode().split('\0')
    return sorted({Path(name) for name in names if name})


def hygiene(root, names):
    issues = []
    litter = re.compile(
        r'(^|/)(?:__pycache__|\.tmp|\.beads|node_modules|target)(?:/|$)'
        r'|\.(?:pyc|pyo|log|bak|orig|rej|swp|o|bc|a|so|tar|gz|zip)$'
        r'|(?:^|/)(?:PROGRESS|TRANSCRIPT|LAST-RUN)(?:\.[^/]*)?$'
        r'|\.lock$|~$', re.I)
    for name in names:
        path = root / name
        if litter.search(name.as_posix()) and name.name != 'Cargo.lock':
            issues.append(f'{name}: stray generated/session file')
        if path.is_symlink():
            target = os.readlink(path)
            if os.path.isabs(target) or '..' in Path(target).parts:
                issues.append(f'{name}: nonlocal symlink')
            continue
        if not path.is_file():
            continue  # a tracked deletion in a working-tree check
        for n, line in enumerate(text_lines(path.read_bytes()), 1):
            if HOST_PATH.search(line):
                issues.append(f'{name}:{n}: host-specific path')
    return issues


HOST_PATH = re.compile(r'/(?:home|Users)/[A-Za-z0-9_.-]+|[A-Za-z]:\\Users\\[^\\\s]+')
# Byte-order marks of the encodings in which ASCII characters are not single bytes.
WIDE_BOMS = [(b'\xff\xfe\x00\x00', 'utf-32'), (b'\x00\x00\xfe\xff', 'utf-32'), (b'\xff\xfe', 'utf-16'),
             (b'\xfe\xff', 'utf-16')]


def text_lines(data):
    """Lines of a file (split at newlines) as text, whatever its bytes: no file is skipped for its encoding.

    UTF-16/32 with a byte-order mark is decoded; every other file is read byte for byte as Latin-1, which
    keeps each ASCII byte (all a host path pattern matches) whatever the encoding or binary content around it.
    """
    for bom, encoding in WIDE_BOMS:
        if data.startswith(bom):
            return data.decode(encoding, errors='replace').split('\n')
    return data.decode('latin-1').split('\n')


def literal(node):
    return isinstance(node, ast.Constant) and isinstance(node.value, (int, float)) or (
        isinstance(node, (ast.UnaryOp, ast.BinOp)) and any(literal(c) for c in ast.iter_child_nodes(node)))


SUFFIX_LANGUAGES = {'.py': 'python', '.sh': 'shell', '.js': 'javascript', '.ts': 'javascript'}
# Interpreter names on a shebang line, matched whole after any directory and an `env` launcher.
SHEBANG_LANGUAGES = [(re.compile(r'python[0-9.]*'), 'python'), (re.compile(r'(?:ba|da|k|z|a)?sh'), 'shell'),
                     (re.compile(r'node|deno|bun|ts-node'), 'javascript')]


# Python calls whose duration may be passed by position, with that argument's index: `time.sleep(secs)`,
# `Popen.wait(timeout)`, `Popen.communicate(input, timeout)`, `Thread.join(timeout)`,
# `Lock.acquire(blocking, timeout)`, `socket.settimeout(value)`, `asyncio.wait_for(aw, timeout)`,
# `signal.alarm(seconds)`, `socket.create_connection(address, timeout)`, `urlopen(url, data, timeout)`.
# Names whose positional argument is often something else (`dict.get`, `select`) are keyword-only here.
POSITIONAL_TIMEOUTS = {'sleep': 0, 'wait': 0, 'communicate': 1, 'join': 0, 'acquire': 1, 'settimeout': 0,
                       'wait_for': 1, 'alarm': 0, 'create_connection': 1, 'urlopen': 2}


def script_language(path):
    """The scanner for a script, by extension or else by its shebang line; None for other files.

    An unknown shebang interpreter is returned as ('unknown', interpreter) so it is reported, not skipped.
    """
    if path.suffix in SUFFIX_LANGUAGES:
        return SUFFIX_LANGUAGES[path.suffix]
    with path.open('rb') as handle:
        first = handle.readline()
    # `#![` opens a Rust inner attribute, not an interpreter line.
    if not first.startswith(b'#!') or first.startswith(b'#!['):
        return None
    words = first[2:].decode(errors='replace').split()
    if words and Path(words[0]).name == 'env':
        words = [word for word in words[1:] if not word.startswith('-') and '=' not in word]
    interpreter = Path(words[0]).name if words else ''
    for pattern, language in SHEBANG_LANGUAGES:
        if pattern.fullmatch(interpreter):
            return language
    return ('unknown', interpreter)


def bare_times(root, names):
    issues = []
    for name in names:
        path = root / name
        if path.is_symlink() or not path.is_file():
            continue
        language = script_language(path)
        if language is None:
            continue
        if isinstance(language, tuple):
            issues.append(f'{name}:1: script for interpreter {language[1]!r} has no bare-time scanner; add one')
            continue
        text = path.read_text()
        if language == 'python':
            tree = ast.parse(text, filename=str(name))
            for node in ast.walk(tree):
                if not isinstance(node, ast.Call):
                    continue
                func = node.func
                called = func.attr if isinstance(func, ast.Attribute) else getattr(func, 'id', None)
                position = POSITIONAL_TIMEOUTS.get(called)
                args = ([node.args[position]] if position is not None and len(node.args) > position else []) + [
                    kw.value for kw in node.keywords if kw.arg == 'timeout']
                if any(literal(arg) for arg in args):
                    issues.append(f'{name}:{node.lineno}: bare time constant; name it with its unit and purpose')
        else:
            # Keep physical newlines for diagnostics, but accept shell line continuations.
            source = '\n'.join('' if line.lstrip().startswith(('#', '//')) else line
                               for line in text.splitlines())
            space = r'(?:[ \t]|\\\r?\n)+'
            pattern = (r'\b(?:timeout|sleep)' + space + r'(?:--?[^ \t\n]+' + space + r')*'
                       r'[\'\"]?[+-]?(?:\d|\.\d)|'
                       r'\bset(?:Timeout|Interval)\s*\([^,]*,\s*(?:\d|\.\d)')
            for match in re.finditer(pattern, source):
                n = source.count('\n', 0, match.start()) + 1
                issues.append(f'{name}:{n}: bare time constant; name it with its unit and purpose')

    return issues


# ---- Named numeric constants: docs/CONSTANTS.md --------------------------------------------------------

CONSTANTS_TABLE = Path('docs/CONSTANTS.md')
# The tool sources whose named numeric constants need a row (docs/CONSTANTS.md, "Scope"). Test code is outside
# it: files named `test*` or `*_tests.rs`, directories named `tests`, and Rust `#[cfg(test)]` items. The native
# stand-in lives under front/tests but is the runtime the handle tests run on, so it is named here as a tool.
CONSTANT_SOURCES = ['crates/*/src/**', 'front/src/**', 'front/include/**', 'rt/musl/*', 'rt/musl/overlay/**',
                    'rt/musl/include/**', 'rt/softfloat/*', 'rt/libgcc/config/**', 'scripts/*',
                    'front/tests/handles/standin.c']
CONSTANT_LANGUAGES = {'.rs': 'rust', '.py': 'python'} | dict.fromkeys(['.c', '.h', '.cpp', '.hpp', '.def', '.inc'], 'c')
CLASSES = ('definition', 'derived', 'bare')


def glob(pattern):
    """A path pattern as a regular expression: `**` crosses directories, `*` stays inside one."""
    return re.compile('.*'.join('[^/]*'.join(map(re.escape, part.split('*'))) for part in pattern.split('**')))


def constant_language(name):
    """The constant scanner for a tracked path in the table's scope, or None."""
    posix = name.as_posix()
    if name.suffix not in CONSTANT_LANGUAGES or not any(glob(pattern).fullmatch(posix) for pattern in CONSTANT_SOURCES):
        return None
    named = posix in CONSTANT_SOURCES
    if not named and (name.name.startswith('test') or name.name.endswith('_tests.rs') or 'tests' in name.parts[:-1]):
        return None
    return CONSTANT_LANGUAGES[name.suffix]


def blank(text, pattern):
    """`text` with every match of `pattern` (comments, strings) turned into spaces, newlines and offsets kept."""
    return pattern.sub(lambda m: re.sub(r'[^\n]', ' ', m.group()), text)


def uncommented(text, pattern):
    """`text` with the comments among the matches of `pattern` turned into spaces and its literals kept, offsets
    kept: the source a value is read from."""
    return pattern.sub(lambda m: re.sub(r'[^\n]', ' ', m.group()) if m.group().startswith(('//', '/*'))
                       else m.group(), text)


RUST_NOISE = re.compile(r'//[^\n]*|/\*(?:[^*]|\*(?!/))*\*/|\bb?r(#*)".*?"\1'
                        r'|b?"(?:[^"\\]|\\.)*"|b?\'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\\'\n])\'', re.S)
C_NOISE = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:[^"\\\n]|\\.)*"|\'(?:[^\'\\\n]|\\.)+\'', re.S)
NUMBER = re.compile(r'(?<![\w.])(?:0[xX][0-9a-fA-F_\']+|0[bB][01_\']+|\d[\d_\']*(?:\.\d[\d_\']*)?(?:[eE][-+]?\d+)?|\.\d+(?:[eE][-+]?\d+)?)'
                    r'(?:[ui](?:8|16|32|64|128|size)|f32|f64|[uUlLfF]+)?(?![\w.])')
RUST_NUMERIC_TYPE = re.compile(r'\b(?:[ui](?:8|16|32|64|128|size)|f32|f64)\b')


def matching(text, start):
    """The offset just after the bracket that closes the one at `start` (any of `([{`)."""
    depth = 0
    for index in range(start, len(text)):
        if text[index] in '([{':
            depth += 1
        elif text[index] in ')]}':
            depth -= 1
            if depth == 0:
                return index + 1
    return len(text)


def until(text, start, stops):
    """The offset of the first character of `stops` at bracket depth 0 from `start`, or the end of `text`."""
    index = start
    while index < len(text) and text[index] not in stops:
        index = matching(text, index) if text[index] in '([{' else index + 1
    return index


def normal(text, literals=None):
    """Source text with its whitespace runs outside literals (matches of `literals` that are not comments) made
    single spaces: how a value is compared with its row."""
    parts, at = [], 0
    for match in (literals.finditer(text) if literals else ()):
        if not match.group().startswith(('//', '/*')):
            parts += [re.sub(r'\s+', ' ', text[at:match.start()]), match.group()]
            at = match.end()
    parts.append(re.sub(r'\s+', ' ', text[at:]))
    return ''.join(parts).strip()


def rust_items(text, name, test_modules):
    """(offset, name, type, value) of every `const`/`static` item and `type` alias outside test items, found in
    blanked source, the value read from the source with its literals; the files of `#[cfg(test)] mod x;`
    declarations are added to `test_modules`."""
    code, plain = blank(text, RUST_NOISE), uncommented(text, RUST_NOISE)
    for cfg in reversed(list(re.finditer(r'#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]', code))):
        at, path = cfg.end(), None
        while attribute := re.compile(r'\s*#\s*\[').match(code, at):
            end = matching(code, attribute.end() - 1)
            given = re.match(r'#\s*\[\s*path\s*=\s*"([^"]*)"', text[attribute.start():end].strip())
            path = given.group(1) if given else path
            at = end
        module = re.compile(r'\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;').match(code, at)
        if module:
            here = name.parent if path or name.name in ('mod.rs', 'lib.rs', 'main.rs') else name.parent / name.stem
            test_modules.update([here / path] if path else [here / f'{module.group(1)}.rs',
                                                            here / module.group(1) / 'mod.rs'])
            end = module.end()
        else:
            end = until(code, at, ';{')
            end = matching(code, end) if end < len(code) and code[end] == '{' else end + 1
        code = code[:cfg.start()] + re.sub(r'[^\n]', ' ', code[cfg.start():end]) + code[end:]
    items = []
    for item in re.finditer(r'\b(const|static|type)\s+(?:mut\s+)?([A-Za-z_]\w*)\s*(:|=)', code):
        kind, key = item.group(1), item.group(2)
        if kind == 'type':
            if item.group(3) == '=':
                end = until(code, item.end(), ';')
                items.append((item.start(), key, None, code[item.end():end], code[item.end():end]))
            continue
        equals = until(code, item.end(), '=;')
        if key == '_' or item.group(3) != ':' or equals >= len(code) or code[equals] != '=':
            continue
        end = until(code, equals + 1, ';')
        items.append((item.start(), key, code[item.end():equals], code[equals + 1:end], plain[equals + 1:end]))
    return code, items


def rust_constants(code, items, aliases):
    """(line, name, value) of every item with a numeric type (a primitive or an alias of one) or a numeric
    initializer."""
    for at, key, kind, value, source in items:
        if kind is not None and (RUST_NUMERIC_TYPE.search(kind) or aliases & set(re.findall(r'\w+', kind))
                                 or NUMBER.search(value)):
            yield code.count('\n', 0, at) + 1, key, normal(source, RUST_NOISE)


def rust_aliases(itemsets):
    """The names of `type` aliases of numeric types, to a fixed point (an alias of an alias)."""
    aliases, changed = set(), True
    while changed:
        changed = False
        for items in itemsets:
            for _, key, kind, value, _ in items:
                if kind is None and key not in aliases and (
                        RUST_NUMERIC_TYPE.fullmatch(value.strip()) or value.strip() in aliases):
                    aliases.add(key)
                    changed = True
    return aliases


# The words of an arithmetic C or C++ type, beside every `*_t` name.
C_TYPE_WORDS = {'unsigned', 'signed', 'int', 'long', 'short', 'char', 'bool', 'float', 'double', 'complex', '_Complex',
                'auto', 'size_t', 'const', 'constexpr', 'static', 'inline', 'extern', 'volatile', 'std'}
UPPER = re.compile(r'[A-Z_][A-Z0-9_]*')


def c_constant(expression, known):
    """Whether a C or C++ expression is a numeric constant expression: numbers and character literals,
    macro-style (upper-case) names, constants named anywhere in the scanned tree (`known`), type names, `sizeof`,
    casts and calls, joined by operators; no member access, statement or string."""
    if re.search(r'->|[\w)\]]\s*\.\s*[A-Za-z_]|[;"]', expression):
        return False
    rest = NUMBER.sub(' 0 ', expression)
    words = [(word.group(), word.end()) for word in re.finditer(r'[A-Za-z_]\w*', rest)]
    if not all(UPPER.fullmatch(word) or word in C_TYPE_WORDS or word.endswith('_t') or word in known
               or re.compile(r'\s*\(').match(rest, end) for word, end in words):
        return False
    return bool(NUMBER.search(expression)) or any(UPPER.fullmatch(word) or word in known or word == 'sizeof'
                                                  for word, _ in words)


def c_function_braces(code):
    """(open, close) of every brace pair that is a function body or a statement block (where a `const` variable
    may take a value computed at run time), as opposed to a namespace, a class, an enumeration or an
    initializer."""
    pairs, stack, boundary = [], [], 0
    for index, char in enumerate(code):
        if char == '{':
            before = code[boundary:index].rstrip()  # the head since the last `;`, `{` or `}`
            if re.search(r'(?:^|\W)(?:namespace(?:\s+[\w:]+)?|extern\s*"\s*")$', before) or re.search(
                    r'\b(?:struct|class|union|enum)\b[^;{}()=]*$', before):
                kind = 'scope'
            elif re.search(r'\)\s*(?:(?:const|noexcept|override|final|mutable|volatile|&&?|->[^;{}=]*?)\s*)*$',
                           before) or re.search(r'\b(?:else|do|try)$', before):
                kind = 'function'  # a function body (after `)` and its qualifiers) or a statement block
            elif re.search(r'(?:[=,(\[{<>]|\breturn|\w)$', before):
                kind = 'initializer'
            else:
                kind = 'function'  # a block after a label or a statement
            stack.append((index, kind))
        elif char == '}' and stack:
            start, kind = stack.pop()
            if kind == 'function' and not any(kind == 'function' for _, kind in stack):
                pairs.append((start, index))
        if char in ';{}':
            boundary = index + 1
    return pairs


def c_constants(text, known=frozenset()):
    """(line, name, value) of object-like `#define`s with a numeric constant body, `const` and `constexpr`
    variables of arithmetic type and explicit enumerators. Outside a function every arithmetic `const` or
    `constexpr` variable is one, as is every arithmetic `constexpr` inside one; a `const` variable inside a
    function is one when its initializer is a numeric constant expression. `known` holds the names of
    constants found elsewhere (an included header)."""
    noise = C_NOISE
    code = blank(text, re.compile(noise.pattern.replace(r'|"(?:[^"\\\n]|\\.)*"|\'(?:[^\'\\\n]|\\.)+\'', ''), re.S))
    code = re.sub(r'"(?:[^"\\\n]|\\.)*"', lambda m: '"' + ' ' * (len(m.group()) - 2) + '"', code)
    code = re.sub(r"'(?:[^'\\\n]|\\.)+'", lambda m: '0' + ' ' * (len(m.group()) - 1), code)  # a character is a number
    plain = uncommented(text, noise)
    found, known = {}, set(known)
    functions = c_function_braces(code)
    # Type names: the arithmetic words, `*_t` names and this file's typedefs of arithmetic types.
    types = set(C_TYPE_WORDS)
    for typedef in re.finditer(r'\btypedef\s+([^;{}()]*?)\b([A-Za-z_]\w*)\s*;', code):
        if all(word in types or word.endswith('_t') for word in re.findall(r'\w+', typedef.group(1))):
            types.add(typedef.group(2))
    # A declaration starts a line or follows `;`, `{` or `}`.
    declaration = re.compile(r'(?:^|(?<=[;{}]))[ \t]*((?:(?:[A-Za-z_]\w*|std\s*::\s*\w+)\s+)+?)([A-Za-z_]\w*)\s*'
                             r'(?:\[[^\]]*\]\s*)*(=|\{|\()', re.M)
    while True:
        before = len(found)
        for define in re.finditer(r'^[ \t]*#[ \t]*define[ \t]+([A-Za-z_]\w*)(?![\w(])((?:[^\n\\]|\\\n|\\)*)', code, re.M):
            if c_constant(define.group(2), known):
                found.setdefault(define.start(1), (define.group(1), define.start(2), define.end(2)))
        for match in declaration.finditer(code):
            words = re.findall(r'\w+', match.group(1))
            if not ({'const', 'constexpr'} & set(words)) or not all(
                    word in types or word.endswith('_t') for word in words):
                continue
            local = any(start < match.start(2) < end for start, end in functions)
            at, key, opener, start = match.start(2), match.group(2), match.group(3), match.end()
            while True:
                if opener == '=':
                    end = until(code, start, ',;')
                    value_end = end
                else:
                    end = matching(code, start - 1)
                    value_end = end - 1
                    if not re.compile(r'\s*[,;]').match(code, end):
                        break  # a function, not a variable
                value = code[start:value_end]
                if '"' not in value and (not local or 'constexpr' in words or c_constant(value, known)
                                         or not value.strip()):
                    found.setdefault(at, (key, start, value_end))
                following = re.compile(r'\s*,\s*([A-Za-z_]\w*)\s*(?:\[[^\]]*\]\s*)*(=|\{|\()').match(code, end)
                if not following:
                    break
                at, key, opener, start = following.start(1), following.group(1), following.group(2), following.end()
        for enum in re.finditer(r'\benum\b[^{;()]*\{', code):
            at, end = enum.end(), matching(code, enum.end() - 1) - 1
            while at < end:
                stop = min(until(code, at, ','), end)
                entry = re.compile(r'\s*([A-Za-z_]\w*)\s*=').match(code, at, stop)
                if entry:
                    found.setdefault(entry.start(1), (entry.group(1), entry.end(), stop))
                at = stop + 1
        known |= {key for key, _, _ in found.values()}
        if len(found) == before:
            break
    return [(code.count('\n', 0, at) + 1, key, normal(plain[start:end], noise))
            for at, (key, start, end) in sorted(found.items())]


# Calls of these builtins on numbers give numbers.
PYTHON_NUMERIC_CALLS = {'min', 'max', 'int', 'float', 'abs', 'round', 'pow'}


def python_numeric(node, known):
    if isinstance(node, ast.Constant):
        return isinstance(node.value, (int, float)) and not isinstance(node.value, bool)
    if isinstance(node, ast.Name):
        return node.id in known
    if isinstance(node, ast.UnaryOp):
        return python_numeric(node.operand, known)
    if isinstance(node, ast.BinOp):
        sides = [node.left, node.right]
        return any(python_numeric(side, known) for side in sides) and all(
            python_numeric(side, known) or isinstance(side, (ast.Name, ast.Attribute)) for side in sides)
    if isinstance(node, ast.Call):
        return (isinstance(node.func, ast.Name) and node.func.id in PYTHON_NUMERIC_CALLS and bool(node.args)
                and all(python_numeric(arg, known) for arg in node.args) and not node.keywords)
    if isinstance(node, ast.IfExp):
        return python_numeric(node.body, known) and python_numeric(node.orelse, known)
    return False


def python_pairs(target, value):
    """(name node, value node) of an assignment, element by element through tuples and lists on both sides."""
    if isinstance(target, (ast.Tuple, ast.List)) and isinstance(value, (ast.Tuple, ast.List)) and len(
            target.elts) == len(value.elts) and not any(isinstance(e, ast.Starred) for e in target.elts + value.elts):
        for inner, part in zip(target.elts, value.elts):
            yield from python_pairs(inner, part)
    else:
        yield target, value


def python_constants(text, name):
    """(line, name, value) of every module-level assignment of a numeric expression (numbers, earlier module
    constants, arithmetic, conditional expressions, `min`, `max` and the like over them), element by element
    through tuples and lists."""
    known = set()
    for node in ast.parse(text, filename=str(name)).body:
        targets = node.targets if isinstance(node, ast.Assign) else [node.target] if isinstance(node, ast.AnnAssign) else []
        value = getattr(node, 'value', None)
        if value is None:
            continue
        for target in targets:
            for key, part in python_pairs(target, value):
                if isinstance(key, ast.Name) and python_numeric(part, known):
                    known.add(key.id)
                    yield node.lineno, key.id, normal(ast.get_source_segment(text, part) or '')


def named_constants(root, names):
    """{(path, name): [(line, value), ...]} for every named numeric constant of the tool sources in scope; a name
    defined twice in one file (in two scopes) has both definitions."""
    found, test_modules, rust, c_sources = {}, set(), [], []
    for name in names:
        language = constant_language(name)
        path = root / name
        if language is None or path.is_symlink() or not path.is_file():
            continue
        text = path.read_text(errors='replace')
        if language == 'rust':
            rust.append((name, *rust_items(text, name, test_modules)))
        elif language == 'c':
            c_sources.append((name, text))
        else:
            for line, key, value in python_constants(text, name):
                found.setdefault((name, key), []).append((line, value))
    # C and C++ constants may be named by other files (an included header): rescan with every name found so far
    # until no file finds more.
    known, results = set(), {}
    while True:
        results = {name: c_constants(text, known) for name, text in c_sources}
        more = known | {key for found_here in results.values() for _, key, _ in found_here}
        if more == known:
            break
        known = more
    for name, found_here in results.items():
        for line, key, value in found_here:
            found.setdefault((name, key), []).append((line, value))
    tests = {Path(os.path.normpath(module)) for module in test_modules}
    rust = [entry for entry in rust if Path(os.path.normpath(entry[0])) not in tests]
    aliases = rust_aliases([items for _, _, items in rust])
    for name, code, items in rust:
        for line, key, value in rust_constants(code, items, aliases):
            found.setdefault((name, key), []).append((line, value))
    return found

def table_rows(text):
    """The rows of the constants table: (line, id, names, places, value, class, problems)."""
    rows = []
    for n, line in enumerate(text.splitlines(), 1):
        if not re.match(r'\|\s*[A-Z]+[0-9]+\s*\|', line):
            continue
        cells = [cell.strip() for cell in line.strip().strip('|').split('|')]
        problems = [] if len(cells) == 6 else [f'{len(cells)} cells, not 6 (id, names, places, value, class, reason)']
        cells += [''] * (6 - len(cells))
        inline = cells[1] in ('—', '-')
        names = [] if inline else re.findall(r'`([^`]*)`', cells[1])
        places = re.findall(r'`([^`]+)`', cells[2])
        if not inline and not names:
            problems.append('no names (write `—` for an inline literal)')
        problems += [f'{key!r} is not one constant name; list constants one by one' for key in names
                     if not re.fullmatch(r'[A-Za-z_]\w*', key)]
        if not places:
            problems.append('no places')
        if cells[4] not in CLASSES:
            problems.append(f'class {cells[4]!r} is not one of {", ".join(CLASSES)}')
        if not cells[5]:
            problems.append('no reference, derivation or route')
        value = re.fullmatch(r'`([^`]*)`', cells[3])
        if cells[4] == 'bare' and names and (len(names) != 1 or len(places) != 1 or not value):
            problems.append('a bare row names one constant, its defining file as the one place and its value as '
                            'written in the source, in backticks (name use places in the reason)')
        rows.append((n, cells[0], names, places, normal(value.group(1)) if value else cells[3], cells[4], problems))
    return rows


def bare_atoms(rows):
    """The recorded bare list: each named bare constant with its file and value, and each place of an inline
    bare row with the row's id."""
    atoms = set()
    for _, ident, names, places, value, cls, _ in rows:
        if cls == 'bare':
            atoms |= {('constant', place, key, value) for key in names for place in places} if names else {
                ('inline', ident, place) for place in places}
    return atoms


def describe(atom):
    return f'{atom[2]} = {atom[3]} in {atom[1]}' if atom[0] == 'constant' else f'inline row {atom[1]} in {atom[2]}'


def constants(root, names, base):
    """Problems of the constants table against the tool sources and against `base`, the table to compare its
    bare rows with ('' when there is none to compare with, None when no base revision was found)."""
    table = root / CONSTANTS_TABLE
    if not table.is_file():
        return [f'{CONSTANTS_TABLE}: missing; every named numeric constant of the tools needs a row']
    rows = table_rows(table.read_text())
    found = named_constants(root, names)
    tracked = {name.as_posix() for name in names}
    issues, seen = [], set()
    for n, ident, keys, places, value, cls, problems in rows:
        issues += [f'{CONSTANTS_TABLE}:{n}: row {ident}: {problem}' for problem in problems]
        if ident in seen:
            issues.append(f'{CONSTANTS_TABLE}:{n}: row {ident}: the id is used twice')
        seen.add(ident)
        issues += [f'{CONSTANTS_TABLE}:{n}: row {ident}: {place} is not a file of the tree'
                   for place in places if place not in tracked]
        for key in keys:
            if not any(path.as_posix() in places and constant == key for path, constant in found):
                issues.append(f'{CONSTANTS_TABLE}:{n}: row {ident}: {key} is not a named numeric constant of '
                              + ', '.join(places))
        if cls == 'bare' and len(keys) == 1 and len(places) == 1 and (Path(places[0]), keys[0]) in found:
            written = [source for _, source in found[Path(places[0]), keys[0]]]
            if value not in written:
                issues.append(f'{CONSTANTS_TABLE}:{n}: row {ident}: the value is `{value}`, the source has '
                              + ', '.join(f'`{source}`' for source in written))
    for (path, key), definitions in sorted(found.items()):
        covering = [(cls, value) for _, _, keys, places, value, cls, _ in rows
                    if path.as_posix() in places and key in keys]
        for line, source in definitions:
            if not covering:
                issues.append(f'{path}:{line}: named numeric constant {key} has no row in {CONSTANTS_TABLE}')
            elif len(definitions) > 1 and all(cls == 'bare' and value != source for cls, value in covering):
                # Another definition of a bare name in the same file (another scope) is another constant.
                issues.append(f'{path}:{line}: named numeric constant {key} = {source} has no row of its own in '
                              f'{CONSTANTS_TABLE}')
    if base is None:
        issues.append(f'{CONSTANTS_TABLE}: no base revision to compare the bare rows with (or several commits '
                      'introduce the table); fetch origin/main or set BENNETT_CHECK_BASE to a commit')
    elif base:  # '': the change that adds the table has nothing to compare with
        lines = {ident: n for n, ident, *_ in rows}
        where = {atom: lines[ident] for n, ident, names, places, value, cls, _ in rows
                 for atom in bare_atoms([(n, ident, names, places, value, cls, [])])}
        for atom in sorted(bare_atoms(rows) - bare_atoms(table_rows(base))):
            issues.append(f'{CONSTANTS_TABLE}:{where[atom]}: the bare list gains {describe(atom)}, which the base '
                          'revision does not list; the bare list may only shrink')
    return issues


def git_output(root, *args):
    result = subprocess.run(['git', '-C', str(root), *args], capture_output=True, text=True)
    return result.stdout if result.returncode == 0 else None


def recorded_table(root, base, tip, working=False):
    """The table that `tip` must not add bare rows to: the one at `base`; when `base` has none, the one of the
    commit after it that introduces the table (has it while none of its parents has, merges included), or ''
    when that commit is `tip` itself or none introduces it. For a working tree (`working`), changes on top of an
    introducing `tip` are compared with its table. None when `base` is not a commit or several commits
    introduce the table.
    """
    if git_output(root, 'cat-file', '-e', f'{base}^{{commit}}') is None:
        return None
    path = CONSTANTS_TABLE.as_posix()
    shown = git_output(root, 'show', f'{base}:{path}')
    if shown is not None:
        return shown
    has = lambda commit: git_output(root, 'cat-file', '-e', f'{commit}:{path}') is not None
    introducers = []
    for line in (git_output(root, 'rev-list', '--parents', f'{base}..{tip}') or '').splitlines():
        commit, *parents = line.split()
        if has(commit) and not any(has(parent) for parent in parents):
            introducers.append(commit)
    if len(introducers) > 1:
        return None
    tip_commit = (git_output(root, 'rev-parse', f'{tip}^{{commit}}') or '').strip()
    if not introducers or (introducers[0] == tip_commit and not working):
        return ''
    return git_output(root, 'show', f'{introducers[0]}:{path}')


def base_table(root):
    """The table to compare this working tree's bare rows with (`recorded_table` of HEAD), or None without a base.

    BENNETT_CHECK_BASE_TABLE names a file holding it (the push hook's archive, which has no history). Otherwise the
    base is BENNETT_CHECK_BASE or the merge base of HEAD with origin/main.
    """
    given = os.environ.get('BENNETT_CHECK_BASE_TABLE')
    if given is not None:
        return Path(given).read_text() if given and Path(given).is_file() else None
    base = os.environ.get('BENNETT_CHECK_BASE') or (
        git_output(root, 'merge-base', 'HEAD', 'refs/remotes/origin/main') or '').strip()
    return recorded_table(root, base, 'HEAD', working=True) if base else None

def main():
    root = Path(__file__).resolve().parent.parent
    names = files(root)
    if not names:
        raise SystemExit('no source files discovered')
    issues = hygiene(root, names) + bare_times(root, names) + constants(root, names, base_table(root))
    for issue in issues:
        print(issue, file=sys.stderr)
    print(f'tree checks: {len(names)} files, {len(issues)} problems')
    return bool(issues)


if __name__ == '__main__':
    sys.exit(main())
