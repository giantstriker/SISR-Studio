"""Small, read-only Valve KeyValues reader for Input templates and a single-change diff.

No includes, substitutions or scripts. Keep duplicate groups, activators and
settings separate. No visits to userdata. Do not export account or binding data.
"""

import argparse
import hashlib
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

TOKEN = re.compile(
    r'(?P<space>\s+|//[^\r\n]*)|(?P<brace>[{}])|'
    r'"(?P<quoted>(?:\\.|[^"\\])*)"|(?P<plain>[^{}\s"]+)',
    re.DOTALL,
)
IDENTIFIER = re.compile('[a-z][a-z_0-9]{0,95}')
INTEGER = re.compile(r'-?\d{1,10}')


def read(path):
    raw = path.read_bytes()
    if raw[:2] in (b'\xff\xfe', b'\xfe\xff'):
        text = raw.decode('utf-16')
    else:
        text = raw.decode('utf-8-sig')
    return parse(text)


def parse(text):
    stack = [[]]
    key = None
    pos = 0
    while pos < len(text):
        tok = TOKEN.match(text, pos)
        if not tok:
            raise ValueError(f'Invalid VDF token at {pos}')
        pos = tok.end()
        if tok['space']:
            continue
        if tok['brace'] == '{':
            if key is None or len(stack) > 64:
                raise ValueError('Missing key or invalid depth')
            child = []
            stack[-1].append((key, child))
            stack.append(child)
            key = None
        elif tok['brace'] == '}':
            if key is not None or len(stack) < 2:
                raise ValueError('Unexpected end of object')
            stack.pop()
        else:
            name = tok['plain'] if tok['quoted'] is None else re.sub(r'\\(["\\])', r'\1', tok['quoted'])
            if key is None:
                key = name.casefold()
            else:
                stack[-1].append((key, name))
                key = None
    if key is not None or len(stack) != 1:
        raise ValueError('Incomplete VDF')
    return stack[0]


def objects(node, key):
    return [v for k, v in node if k == key and isinstance(v, list)]


def value(node, name):
    return next((v for k, v in node if k == name and isinstance(v, str)), '')


def root(rows):
    found = objects(rows, 'controller_mappings')
    if len(found) != 1:
        raise ValueError('Expected one controller_mappings root')
    return found[0]


def leaves(rows, path=()):
    seen = Counter()
    for key, child in rows:
        index = seen[key]
        seen[key] += 1
        parent = path + ((key, index),)
        if isinstance(child, list):
            yield from leaves(child, parent)
        else:
            yield parent, child


def delta(left, right):
    """Only disclose names and numeric changes in settings blocks."""
    first, second = [dict(leaves([('controller_mappings', root(x))])) for x in (left, right)]
    changes = []
    other = 0
    for path in sorted(set(first) | set(second)):
        a, b = first.get(path), second.get(path)
        if a == b:
            continue
        if (
            path[-2][0] != 'settings'
            or not IDENTIFIER.fullmatch(path[-1][0])
            or any(v is not None and not INTEGER.fullmatch(v) for v in (a, b))
        ):
            other += 1
            continue
        changes.append(
            {
                'key': path[-1][0],
                'path': '/'.join(
                    (k if IDENTIFIER.fullmatch(k) else 'entry') + '[' + str(i) + ']' for k, i in path
                ),
                'old': a,
                'new': b,
            }
        )
    return {
        'changes': changes,
        'other_changed_leaves': other,
        'one_numeric_setting_only': len(changes) == 1 and not other,
    }


def inspect_layout(rows):
    r = root(rows)
    device = value(r, 'controller_type').casefold()
    if not IDENTIFIER.fullmatch(device):
        device = 'unspecified'
    layout = {
        'controller_type': device,
        'pairs': set(),
        'inputs': set(),
        'parameters': set(),
        'bindings': set(),
        'metadata': set(),
        'activators': set(),
        'examples': set(),
    }
    used = defaultdict(set)
    for p in objects(r, 'preset'):
        for links in objects(p, 'group_source_bindings'):
            for gid, entry in links:
                if isinstance(entry, str) and entry.strip():
                    src = entry.strip().split()[0].casefold()
                    if IDENTIFIER.fullmatch(src):
                        used[gid].add(src)
    for g in objects(r, 'group'):
        mode = value(g, 'mode').casefold()
        if not IDENTIFIER.fullmatch(mode):
            continue
        for src in used.get(value(g, 'id'), ()):
            layout['pairs'].add((src, mode))
        for n in objects(g, 'inputs'):
            layout['inputs'].update(k for k, v in n if IDENTIFIER.fullmatch(k))
        for n in objects(g, 'settings'):
            layout['examples'].update((mode, k) for k, v in n if IDENTIFIER.fullmatch(k))
    for path, val in leaves(r):
        names = [k for k, _ in path]
        if len(names) > 1 and names[-2] == 'settings' and IDENTIFIER.fullmatch(names[-1]):
            location = 'activator' if 'activators' in names else names[0]
            if location in ('activator', 'group', 'settings', 'preset'):
                layout['parameters'].add((location, names[-1]))
        elif len(names) > 1 and names[-2:] == ['bindings', 'binding'] and val.strip():
            kind = val.strip().partition(',')[0].strip().split()
            if kind and IDENTIFIER.fullmatch(kind[0].casefold()):
                layout['bindings'].add(kind[0].casefold())
        if 'activators' in names and names.index('activators') + 1 < len(names):
            k = names[names.index('activators') + 1]
            if IDENTIFIER.fullmatch(k):
                layout['activators'].add(k)
        if len(names) == 1 and IDENTIFIER.fullmatch(names[0]):
            layout['metadata'].add(names[0])
    return {k: sorted(v) if isinstance(v, set) else v for k, v in layout.items()}


def templates(steam):
    base = steam / 'controller_base'
    entries = []
    skipped = []
    for file in sorted(list(base.glob('*.vdf')) + list((base / 'templates').glob('*.vdf'))):
        if file.is_symlink() or base.resolve() not in file.resolve().parents:
            continue
        name = file.relative_to(base).as_posix()
        try:
            data = inspect_layout(read(file))
        except (ValueError, OSError):
            skipped.append(name)
            continue
        entries.append(dict(file=name, sha256=hashlib.sha256(file.read_bytes()).hexdigest(), **data))
    return {'entries': entries, 'unread': skipped}


if __name__ == '__main__':
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('before', type=Path)
    ap.add_argument('after', type=Path)
    ap.add_argument('--single', action='store_true', help='Require exactly one numerical setting delta')
    args = ap.parse_args()
    result = delta(read(args.before), read(args.after))
    print(json.dumps(result, indent=2))
    if args.single and not result['one_numeric_setting_only']:
        raise SystemExit(2)
