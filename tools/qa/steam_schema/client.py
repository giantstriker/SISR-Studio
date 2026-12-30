"""Index the installed Steam UI resources as text. No client code is evaluated.

The UI exposes behavior definitions and conditional descriptors separately
from the native cached min/max tables. Retain all variants of a repeated key.
"""

import hashlib
import json
import re
from collections import Counter

import command_forms

NAME = r'[\w$]+'
NUMS = r'-?\d+(?:\.\d+)?'
TOKEN = r'[A-Za-z0-9_]+'
QUOTED = re.compile(r'''(?:\x60(?:\\.|[^\x60\\])*\x60|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')''', re.DOTALL)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def matching(text, start):
    """Find the end of a balanced data initializer, skipping quoted text."""
    left = text[start]
    right = {'(': ')', '{': '}', '[': ']'}[left]
    depth, index = 0, start
    while index < len(text):
        c = text[index]
        if c in '"\x60\'':
            match = QUOTED.match(text, index)
            if not match:
                raise ValueError("Unclosed resource string")
            index = match.end()
            continue
        if c == left:
            depth += 1
        if c == right:
            depth -= 1
            if depth == 0:
                return index
        index += 1
    raise ValueError("Unclosed data initializer")


def split(text):
    start = i = 0
    while i < len(text):
        c = text[i]
        if c in '"\x60\'':
            m = QUOTED.match(text, i)
            if not m:
                raise ValueError("Invalid string")
            i = m.end()
        elif c in '([{':
            i = matching(text, i) + 1
        else:
            if c == ',':
                yield text[start:i].strip()
                start = i + 1
            i += 1
    if text[start:].strip():
        yield text[start:].strip()


def inside(text, marker, left='={'):
    p = text.index(marker)
    start = text.rfind(left, 0, p) + len(left) - 1
    if start < len(left) - 1 or not (start < p < (end := matching(text, start))):
        raise ValueError(f'Client table changed near {marker}')
    return text[start + 1 : end]


def scan_resources(folder):
    modules = []
    languages = {}
    info = {}
    for p in sorted(folder.rglob('*.js')):
        if not p.is_file() or p.is_symlink():
            continue
        raw = p.read_bytes()
        info[p.relative_to(folder).as_posix()] = digest(raw)
        if b'k_EInputSource_Gyros' in raw and b'FullPress_StartDelay' in raw:
            modules.append((p.name, raw.decode('utf8')))
        elif (
            b'ControllerBinding_DPadLayout:' in raw
            or b'ControllerBinding_GyroVerticalHorizontalRatio:' in raw
        ):
            t = raw.decode('utf8')
            for locale, marker, fallback in [
                ('zh-CN', '摇杆最小输出值', '关闭'),
                ('en-US', 'Minimum Joystick Output', 'Close'),
            ]:
                if '\x60' + marker + '\x60' in t or (
                    '\x60' + fallback + '\x60' in t[:64] and locale not in languages
                ):
                    languages[locale] = (p.name, t)
    if len(modules) != 1 or set(languages) != {'zh-CN', 'en-US'}:
        raise ValueError(
            f'Client UI changed. Definition chunks: {len(modules)}, locales: {list(languages)}'
        )

    def lookup(blob):
        symbols = {
            k: v.replace(r'\n', '\n').replace('\\\x60', '\x60')
            for k, v in re.findall(r'(?<![\w$])([\w$]+)=\x60((?:\\.|[^\x60\\])*)\x60', blob)
        }
        for key, raw in re.findall(r'(?<![\w$])([\w$]+)=("(?:\\.|[^"\\])*")', blob):
            try:
                symbols[key] = json.loads(raw)
            except ValueError:
                continue
        names = re.findall(
            r'\b((?:Controller\w*|Unit|KeyboardKey|Gamepad\w*|MouseButton|MouseWheel|MouseKey)_\w+):([\w$]+)(?=[,}])',
            blob,
        )
        out = {k: symbols[v] for k, v in names if v in symbols}
        literals = re.findall(
            r'\b((?:Controller\w*|Unit|KeyboardKey|Gamepad\w*|MouseKey|MouseButton|MouseWheel)_\w+):\x60((?:\\.|[^\x60\\])*)\x60',
            blob,
        )
        out.update({key: s.replace(r'\n', '\n').replace('\\\x60', '\x60') for key, s in literals})
        return out

    dictionary = {code: lookup(value) for code, (_, value) in languages.items()}
    evidence = {
        'scanned_js': len(info),
        'root_js': sum('/' not in x for x in info),
        'definitions': modules[0][0],
        'localizations': {k: v[0] for k, v in languages.items()},
        'files': info,
    }
    return modules[0][1], dictionary, evidence


def tag(raw):
    return raw.strip(' \x60"\'')


def labels(locales, name):
    return {'zh': locales['zh-CN'].get(name, ''), 'en': locales['en-US'].get(name, '')}


def properties(text):
    if not (text.startswith('{') and text.endswith('}')):
        raise ValueError('Expected a property block')
    return {k: v for k, v in (item.split(':', 1) for item in split(text[1:-1]) if ':' in item)}


def values(text):
    if not re.fullmatch(r'\[(?:-?\d+,)*-?\d+\]', text):
        raise ValueError("Unexpected value list")
    return list(map(int, text[1:-1].split(',')))


def choices(body, loc):
    items = []
    for part in split(body):
        d = properties(part)
        if 'value' not in d or 'id' not in d or not re.fullmatch(r'-?\d+', d['value']):
            raise ValueError("Unsupported enum item")
        key = tag(d['id'])
        items.append(
            {'value': int(d['value']), 'token': key, **labels(loc, 'ControllerSettingValue_' + key)}
        )
    return items


def enums(text, loc):
    """Resolve simple choice arrays and the device-dependent picker, without JS evaluation."""
    out = {}
    for m in re.finditer(r'([\w$]+)=\[(?=\{id:\x60[\w$]+\x60,value:-?\d+)', text):
        start = m.end() - 1
        inner = text[start + 1 : matching(text, start)]
        try:
            out[m[1]] = choices(inner, loc)
        except ValueError:
            continue
    dynamic = {}
    for m in re.finditer(
        r'function ([\w$]+)\(\w+,\w+\)\{return ([\w$]+)\(\w+\)\}function \2\(\w+\)\{switch\(\w+\)\{((?:case .{1,900}?))\}return ([\w$]+)\}',
        text,
    ):
        if m[4] not in out:
            continue
        options = {'default': out[m[4]]}
        for chunk, name in re.findall(r'((?:case \d+:)+)return ([\w$]+)', m[3]):
            if name in out:
                for number in re.findall(r'\d+', chunk):
                    options[int(number)] = out[name]
        dynamic[m[1]] = options
    return out, dynamic


def source_masks(text):
    """Recover positive, union and complement input source masks."""
    masks = {}
    for name, expr in re.findall(r'\b(k_EInputSource_\w+)=([^][;]+?)\]=\x60k_EInputSource_\w+\x60', text):
        if re.fullmatch(r'\d+', expr):
            masks[name] = int(expr)
        elif re.fullmatch(r'1<<\d+', expr):
            masks[name] = 1 << int(expr.split('<<')[1])
        else:
            names = re.findall(r'k_EInputSource_\w+', expr)
            if not names or not all(e in masks for e in names):
                continue
            if expr.startswith('~(') and len(names) == 2 and '&' in expr:
                masks[name] = ~(masks[names[0]] & masks[names[1]])
            elif '|' in expr:
                masks[name] = 0
                for e in names:
                    masks[name] |= masks[e]
    if not all(
        'k_EInputSource_' + n in masks for n in ['Analog', 'Digital', 'Trackpads', 'Gyros', 'Joysticks']
    ):
        raise ValueError('Source definitions changed')
    return masks


def contextual_tables(text):
    # Three side-by-side lists feed the non-legacy, simple and full views.
    pat = re.compile(
        r'(?<![\w$])([\w$]+)=\{0:void 0,1:(?:void 0|\[[\d,]+\]),(?:\d+:(?:void 0|\[[\d,]+\]),?){10,}\}'
    )
    tables = list(pat.finditer(text))
    if len(tables) != 3:
        raise ValueError("Unable to determine source/mode context tables")
    # Verify the actual branch order as well as the order of declarations.
    after = text[tables[-1].end() : tables[-1].end() + 2500]
    refs = [after.find(m[1] + '[') for m in tables]
    if refs != sorted(refs) or min(refs) < 0:
        raise ValueError("Source/mode selector changed; re-check condition order")
    contexts = {}
    for title, m in zip(('game', 'simple', 'regular'), tables):
        contexts[title] = {int(src): values(v) for src, v in re.findall(r'(\d+):(\[[\d,]+\])', m[0])}
    return contexts


def named_items(text, category, loc):
    found = {}
    for key, token in re.findall(
        r'(\d+):\{id:\x60#ControllerConfigurator_' + category + r'_(\w+)\x60', text
    ):
        full = 'ControllerConfigurator_' + category + '_' + token
        pair = labels(loc, full + '_Title')
        if not any(pair.values()):
            pair = labels(loc, full)
        found[int(key)] = {'token': token, **pair}
    return found


def guard(outer, masks, gyro_devices, predicates):
    """Decode source gates, value dependencies, bit selectors and type allow-lists.

    Recognizers apply only after validating the helper's body. An unrecognized
    filter is retained as opaque; never equate an unknown rule with always on.
    """
    require, devices, allowed = [], [], None
    result = {'sources': allowed, 'devices': devices, 'when': require, 'review': False}
    if not outer:
        return result
    name, tail = outer.split('(', 1)
    args = list(split(tail[:-1])) if tail else []
    body = predicates.get(name, '')
    result['condition_hash'] = digest(body.encode())[:16]

    def condition(key, sign, vals):
        require.append([int(key), sign, vals])

    def source(expr, negative=False):
        nonlocal allowed
        token = expr.split('.')[-1]
        if token not in masks:
            result['review'] = True
            return
        allowed = [s for s in range(1, 31) if bool(masks[token] & 1 << s) != negative]
        result['sources'] = allowed

    if args and args[0].startswith('[{eControllerSetting:') and 'rgValues' in body:
        invert = '?void 0:' in body
        for rec in split(args[0][1:-1]):
            props = properties(rec)
            condition(
                props['eControllerSetting'], 'not-group' if invert else 'in', values(props['rgValues'])
            )
    elif len(args) == 3 and 'int_value' in body and '1<<' in body:
        source(args[2])
        condition(args[0], 'in', values(args[1]))
    elif args and 'k_EInputSource_' in args[0] and '1<<' in body:
        source(args[0], '?void 0:' in body)
        if '&&' in body:
            condition(157, 'bits-at-least', [1 if '&&!' in body else 2])
    elif args and '.some(' in body:
        if args[0].startswith('['):
            devices.extend(values(args[0]))
        elif gyro_devices and args[0].endswith('()'):
            devices.extend(gyro_devices)
        else:
            result['review'] = True
    elif 'eControllerSetting:' in body:
        m = re.search(r'eControllerSetting:(\d+),rgValues:(\[[\d,]+\])', body)
        sub = re.search(r'return ([\w$]+)\(', body)
        if m and sub and sub[1] in predicates:
            condition(m[1], 'not-in' if '?void 0:' in predicates[sub[1]] else 'in', values(m[2]))
        else:
            result['review'] = True
    elif 'k_EInputSource_Gyros' in body or ('161,' in body and '&&' in body):
        source('k_EInputSource_Gyros')
        devices.extend(gyro_devices)
        if '&&! ' in body or '&&!' in body or '161,' in body:
            condition(157, 'bits-at-least', [1])
        if '161,' in body:
            condition(161, 'not-in', [0])
        if '(3,' in body:
            condition(3, 'not-in', [0])
    elif '[154]' in body:
        condition(157, 'zero-or-disabled', [154])
    elif re.search(r'=>[\w$]+\(\w\)\?', body):
        condition(157, 'bits-at-least', [1 if '?void 0:' in body else 2])
    else:
        result['review'] = True
    if result['review']:
        result['unresolved_filter'] = name
    return result


def helper_rules(text):
    # Only parse the small declarative section before the bindings table.
    section = text[text.index('id:\x60RadialWithOverlap\x60') : text.index('id:\x60DPadLayout\x60')]
    rules = {}
    for m in re.finditer(r'function ([\w$]+)\([^()]*\)\{', section):
        rules[m[1]] = section[m.end() : matching(section, m.end() - 1)]
    candidates = [values(a[6:]) for a in rules.values() if re.fullmatch(r'return\[(?:\d+,){3,}\d+\]', a)]
    if len(candidates) != 1:
        raise ValueError('Ambiguous client device filters')
    return rules, candidates[0]


def descriptors(text, loc):
    masks = source_masks(text)
    predicates, gyro_devices = helper_rules(text)
    pre = text[
        text.index('id:\x60#ControllerActionKey_Change_Preset\x60') : text.index('id:\x60DPadLayout\x60')
    ]
    fixed, dynamic = enums(pre, loc)
    output = []
    for scope, anchor in [('mode', 'DPadLayout'), ('activation', 'FullPress_StartDelay')]:
        blob = inside(text, 'id:\x60' + anchor + '\x60')
        for entry in split(blob):
            mode, array = entry.split(':', 1)
            if not mode.isdigit() or not array.startswith('['):
                raise ValueError("Unexpected Steam parameter table")
            seen = Counter()
            for cell in split(array[1:-1]):
                start = cell.index('{key:')
                d = properties(cell[start : matching(cell, start) + 1])
                key = int(d['key'])
                token = tag(d['id'])
                filters = guard(cell[:start], masks, gyro_devices, predicates)
                if d.get('choices'):
                    name = d['choices']
                    if name.startswith('['):
                        options = choices(name[1:-1], loc)
                    else:
                        options = fixed.get(name, [])
                    kind = 'choice'
                    forks = dynamic.get(name, {})
                    if not options and not forks:
                        filters['review'] = True
                        filters['unresolved_choices'] = name
                else:
                    kind = 'toggle' if d.get('toggle') == '!0' else 'mask' if key == 157 else 'number'
                    options, forks = [], {}
                suffix = tag(d.get('valueSuffixToken', '')).lstrip('#')
                display = None
                if 'humanDisplayMin' in d and 'humanDisplayMax' in d:
                    display = [float(d['humanDisplayMin']), float(d['humanDisplayMax'])]
                out = dict(
                    scope=scope,
                    mode_id=int(mode),
                    setting_id=key,
                    variant=seen[key],
                    token=token,
                    kind=kind,
                    section=tag(d.get('sectionId', '')),
                    display=display,
                    unit=suffix,
                    unit_label=labels(loc, suffix),
                    inverted=d.get('invertSlider') == '!0',
                    visualizer=tag(d.get('visualizerType', '')),
                    hidden_by_viz=d.get('hiddenByViz') == '!0',
                    choices=options,
                    choices_by_device=forks,
                    **labels(loc, 'ControllerBinding_' + token),
                    **filters,
                )
                output.append(out)
                seen[key] += 1
    return output


def commands(text, loc):
    commands = []
    for cell in split(inside(text, 'id:\x60#ControllerActionKey_Change_Preset\x60', '=[')):
        item = properties(cell)
        token = tag(item['id']).lstrip('#')
        flags = sorted(k for k, v in item.items() if v == '!0')
        commands.append(dict(id=int(item['key']), token=token, flags=flags, **labels(loc, token)))
    return commands


def inputs(text, loc):
    segment = inside(text, 'id:\x60Dpad_N\x60,mode_filter:')
    output = {}
    for block in split(segment):
        key, cell = block.split(':', 1)
        if not key.isdigit() or not cell.startswith('{'):
            continue
        data = properties(cell)
        if 'id' not in data:
            continue
        token = tag(data['id'])
        row = {
            'token': token,
            **labels(loc, 'ControllerConfigurator_Input_' + token),
            'duplicate': data.get('dupe') == '!0',
            'caps': sorted(set(re.findall(r'ATTRIBCAP_([A-Z_]+)', data.get('caps_filter', '')))),
            'filtered_by_controller': bool(data.get('controller_filter')),
        }
        for gate in ['source_filter', 'mode_filter']:
            row[gate] = sorted(set(re.findall(r'k_EInput(?:Source|Mode)_(\w+)', data.get(gate, ''))))
        output[int(key)] = row
    return output


def data(text, loc):
    return {
        'targets': targets(text, loc),
        'shared_menu_sources': menu_sources(text),
        'command_forms': command_forms.parse(text, loc),
        'sources': named_items(text, 'Source', loc),
        'modes': named_items(text, 'SourceMode', loc),
        'descriptors': descriptors(text, loc),
        'context': contextual_tables(text),
        'commands': commands(text, loc),
        'inputs': inputs(text, loc),
    }


def targets(text, loc):
    """Direct binding targets are separate from the mode parameter tables."""
    out = []
    for group, marker in [
        ('keyboard', 'KeyboardKey_A'),
        ('mouse', 'MouseKey_Button_Left'),
        ('gamepad', 'GamepadKey_LeftBumper'),
    ]:
        table = inside(text, 'id:\x60#' + marker + '\x60', '=[')
        for cell in split(table):
            item = properties(cell)
            token = tag(item['id']).lstrip('#')
            if not re.fullmatch(r'[\w]+Key_\w+', token):
                raise ValueError('Unknown binding target')
            out.append(
                dict(
                    category=group,
                    id=int(item['key']),
                    token=token,
                    flags=sorted(k for k, v in item.items() if v == '!0'),
                    **labels(loc, token),
                )
            )
    if len(out) != len({(x['category'], x['id']) for x in out}):
        raise ValueError('Ambiguous output ID')
    return out


def menu_sources(text):
    """Identify the existing shared menu picker, independent of new mode creation."""
    # Minified names may change. Refuse to infer links after a selector redesign.
    result = re.search(
        r'\.find\(\w+=>\w+\.key==129\)\?\.int_value.{0,90}?==(\d+)&&\w+\.mode!=(\d+)&&'
        r'\w+!=\w+\.modeid;if\(\w+!=1&&\w+&&!\w+\)',
        text,
    )
    if not result:
        return {'review': True, 'ids': []}
    gate = re.search(
        r'return ([\w$]+)\(\w+\)&&\w+\?\.forEach', text[max(0, result.start() - 350) : result.start()]
    )
    if not gate:
        return {'review': True, 'ids': []}
    fn = re.search(
        r'function ' + re.escape(gate[1]) + r'\(\w+\)\{switch\(\w+\)\{((?:case \d+:)+)return!0;', text
    )
    if not fn:
        return {'review': True, 'ids': []}
    return {
        'review': False,
        'ids': sorted(int(n) for n in re.findall(r'case (\d+)', fn[1])),
        'restricted_source': int(result[1]),
        'only_mode': int(result[2]),
    }
