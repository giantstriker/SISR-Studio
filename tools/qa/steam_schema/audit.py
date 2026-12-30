"""Correlate independent Studio UI, versioned Steam metadata and template evidence.

Join only by typed IDs/tokens and source. Never infer VDF field names from
translations, an adjacent row, or the numerical range of an unknown setting.
"""

import json
from collections import Counter, defaultdict

import command_forms

MODES = 'mode'
ACTS = 'activation'
MENUS = (11, 14, 19)
# These sources ordinarily share a Switches group or are special input
# devices. Generic fallback arrays are not proof of an editable selector.
SPECIAL_SOURCES = {5, 8, 9, 14, 15, 17, 18}
KEYS = ['source', 'mode', 'key', 'condition']
ACT_NAMES = {
    1: '普通按压',
    2: '软按压',
    3: '开始按压',
    4: '释放按压',
    5: '长按',
    6: '双击',
    7: '模拟输入',
    8: '组合键',
}
EXTRA_SCOPE = {98: '布局指针', 99: '布局指针', 114: '组合键', 129: '虚拟菜单引用', 130: '径向菜单中心'}
SUPPORT = {
    'disk': '控件及磁盘回读',
    'special': '专用控件回读',
    'retained': '仅原文件中可编辑',
    'excluded': '操作集层，范围外',
    'unknown': '仅见编号，字段待确认',
    'internal': '内部槽位，语义待确认',
    'unclassified': '未见界面定义',
    'gap': '待补入口',
    'partial': '部分覆盖',
    'failed': '回读异常',
    'unrouted': '未找到可比输入源',
    'found': '已检出',
    'pass': '已通过',
    'deferred': '设备或客户端限定',
}
LABELS = {
    0: '左触控板模式',
    1: '右触控板模式',
    37: '旧版轻点两次',
    72: '操作集层',
    98: '显示光标时切换操作集',
    99: '隐藏光标时切换操作集',
    114: '旧版组合键修饰键',
    129: '引用虚拟菜单',
    130: '径向菜单中央按钮',
    71: '未知设置 71',
}
STATUS_OK = {'special', 'disk', 'pass'}


def read(f):
    return json.loads(f.read_text('utf-8-sig'))


def ints(m):
    return {int(k): v for k, v in m.items()}


def normalize(ui):
    return {
        **ui,
        'command_forms': ints(ui.get('command_forms', {})),
        **{k: ints(ui[k]) for k in ('sources', 'modes', 'inputs')},
        'context': {k: ints(v) for k, v in ui['context'].items()},
    }


def sorted_set(items):
    return sorted(set(items))


def name(table, i):
    return table.get(i, {}).get('zh') or table.get(i, {}).get('token') or f'#{i}'


class Studio:
    def __init__(self, folder):
        self.dir = folder
        self.report = read(folder / 'studio-control-routes.json')
        self.fields = read(folder / 'studio-layout-fields.json')['fields']
        self.fixtures = (
            read(folder / 'studio-layout-fixtures.json')
            if (folder / 'studio-layout-fixtures.json').is_file()
            else {}
        )
        report = self.report
        if report.get('ms_enabled') is not False:
            raise ValueError('Use an isolated Studio instance with no active curve override')
        self.special_disk = report.get('special_disk_readback') is True
        self.routes = defaultdict(list)
        self.by_key = defaultdict(list)
        self.by_mode = defaultdict(set)
        self.selected = {}
        self.inputs = defaultdict(set)
        self.tags = {}
        self.special = defaultdict(dict)
        if len(self.fields) != len(report['fields']):
            raise ValueError("Mixed or incomplete Studio reports")
        for item, route in zip(self.fields, report['fields']):
            if any(item[k] != route[k] for k in KEYS) or item['zh'] != route['label']:
                raise ValueError('Mismatch between Studio controls and field matrix')
            result = route['result']
            mode = item['mode'].lower()
            source, key = item['source'], item['key']
            item.update(result)
            item['ok'] = bool(
                result.get('control')
                and item['tests'] > 0
                and len(result.get('verified_values', [])) >= item['tests']
                and not result.get('error')
            )
            self.routes[source, mode, key].append(item)
            self.by_key[key].append(item)
            self.by_mode[mode].add(source)
        for source in report['sources']:
            s = source['source']
            self.tags[s] = source['title']
            for mode in source['modes']:
                m = mode['mode'].lower()
                self.selected[s, m] = mode.get('selected') is True
                for key in mode.get('inputs', []):
                    if m != 'disabled':
                        self.inputs[key].add((s, m))
        for sub in report['mask_pages']:
            s, m = sub['source'], sub['mode'].lower()
            for key, count in sub['result'].items():
                if isinstance(count, int) and count > 0:
                    self.special[key][s, m] = count
        for m, row in report['menus'].items():
            if row.get('sizes'):
                self.special['touch_menu_button_count']['virtual', m] = len(row['sizes'])
            if row.get('center'):
                self.special['virtualmenu_center_bound']['virtual', m] = 1
            for s, ok in row.get('links', {}).items():
                self.selected[s, m] = ok
                if ok:
                    self.special['referenced_mode'][s, m] = 1
        for key, states in zip(
            ('action_set_trigger_cursor_show', 'action_set_trigger_cursor_hide'), report['cursor']
        ):
            if sorted(states) == [0, 1, 2]:
                self.special[key]['preset', 'cursor'] = len(states)
        self.cmd = defaultdict(list)
        for cmd in report['commands']:
            if cmd['round_trip']:
                words = cmd['command'].casefold().split()
                self.cmd[tuple(words[:2])].append(words[2:])

    def check(self, s, m, key, descriptor=None):
        if (s, m) in self.special.get(key, {}):
            return 'special', []
        fields = self.routes.get((s, m, key), [])
        if len(fields) > 1 and descriptor:
            for k, op, allowed in descriptor['when']:
                if k == 152 and op == 'in':
                    fields = [
                        f for f in fields if not f['condition'] or set(allowed) & set(f['condition'][1])
                    ]
        if fields:
            return ('disk' if all(f['ok'] for f in fields) else 'failed'), fields
        return 'gap', []


def matrix(v, ui, templates, native, studio):
    choices = defaultdict(set)
    for context, srcs in ui['context'].items():
        for s, modes in srcs.items():
            for m in modes:
                choices[s, m].add(context)
    shared = ui['shared_menu_sources']
    if not shared['review']:
        for s in shared['ids']:
            for m in MENUS:
                if s != shared['restricted_source'] or m == shared['only_mode']:
                    choices[s, m].add('existing-menu')
    # Additional action-specific paths are not global picker entries.
    for s, ms in {
        10: [25],
        16: [25],
        3: [26, 27],
        12: [26, 27],
        1: [27, 28],
        2: [27, 28],
        11: [27, 28],
    }.items():
        for m in ms:
            if m in ui['modes']:
                choices[s, m].add('game-action')
    srcid = {s: i for i, s in v['sources'].items()}
    modeid = {m: i for i, m in v['modes'].items()}
    for row in templates['entries']:
        for s, m in row['pairs']:
            if s in srcid and m in modeid:
                choices[srcid[s], modeid[m]].add('template')
    for _, _, s, m, _, _, _, _, _ in native:
        choices[s, m].add('sample')
    for s, m in studio.selected:
        if s in srcid and m in modeid:
            choices[srcid[s], modeid[m]].add('studio')
    result = []
    for (sid, mid), origins in sorted(choices.items()):
        s = v['sources'].get(sid, '')
        m = v['modes'].get(mid, '')
        ok = studio.selected.get((s, m))
        comparable = (sid not in SPECIAL_SOURCES or sid == 5 and mid in (16, 20)) and bool(s and m)
        if not comparable:
            state = 'deferred'
        elif ok is None:
            state = 'gap'
        elif not ok:
            state = 'failed'
        elif not origins - {'studio'}:
            state = 'studio-only'
        else:
            state = 'pass'
        evidence = sorted(origins - {'studio'})
        title = name(ui['modes'], mid)
        if mid in MENUS and evidence == ['existing-menu']:
            title = '引用已有' + title.removeprefix('创建')
        result.append(
            {
                'source_id': sid,
                'mode_id': mid,
                'source': s,
                'mode': m,
                'source_zh': name(ui['sources'], sid),
                'mode_zh': title,
                'evidence': evidence,
                'status': state,
                'studio': ok,
                'comparable': comparable,
                'verified_in_steam': False,
            }
        )
    return result


def facets(x, v, ui, studio, pairs):
    key = v['settings'].get(x['setting_id'])
    m = x['mode_id']
    active = x['scope'] == ACTS
    mode = v['activators' if active else 'modes'].get(m, '')
    if active:
        route = [(-1, 'activator')]
    elif m in MENUS:
        route = [(-1, 'virtual')]
    else:
        route = sorted(
            {
                (p['source_id'], p['source'])
                for p in pairs
                if p['mode_id'] == m
                and p['comparable']
                and (x['sources'] is None or p['source_id'] in x['sources'])
            }
        )
    for sid, s in route:
        status, fields = studio.check(s, mode, key, x)
        checks = []
        f = fields[0] if fields else {}
        values = sorted_set(i for field in fields for i in field.get('verified_values', []))
        if key == 'touch_menu_button_count':
            values = sorted(studio.report['menus'][mode].get('sizes', []))
        enums = x['choices'] + [opt for options in x['choices_by_device'].values() for opt in options]
        unavailable = sorted_set(q['value'] for q in enums if q['value'] not in values)
        if unavailable and status in STATUS_OK:
            if key == 'gyro_ratchet_button_requireany_or_all' and status == 'special':
                unavailable = [] if studio.special[key][s, mode] == 2 else unavailable
            if unavailable:
                checks.append('enum')
        if f:
            if (
                x['display'] is not None
                and f['kind'] == 'number'
                and any(abs(float(a) - b) > 1e-4 for a, b in zip(f['range'], x['display']))
            ):
                checks.append('display')
            if x['kind'] != f['kind']:
                checks.append('control-kind')
        if x.get('review'):
            checks.append('condition')
        item = {
            'source_id': sid,
            'source': s,
            'mode': mode,
            'key': key,
            'status': status,
            'checks': checks,
            'readback': status in STATUS_OK,
            'disk': status == 'disk' or (status == 'special' and studio.special_disk),
            'reset': bool(fields) and all(x.get('disk_reset') and x['ok'] for x in fields),
            'tested_values': values,
            'control': f.get('kind'),
            'studio_label': f.get('zh'),
            'studio_english': f.get('en'),
            'studio_range': f.get('raw_range'),
            'studio_display': f.get('range'),
            'studio_unit': f.get('unit'),
            'studio_condition': f.get('condition'),
            'display_divisor': f.get('display_divisor'),
            'display_offset': f.get('display_offset'),
            'missing_choices': unavailable,
        }
        yield item


def descriptors(v, ui, pairs, studio):
    out = []
    for x in ui['descriptors']:
        rows = list(facets(x, v, ui, studio, pairs))
        failed = [q for q in rows if not q['readback']]
        status = (
            'unrouted'
            if not rows
            else ('pass' if not failed else ('gap' if len(failed) == len(rows) else 'partial'))
        )
        m = x['mode_id']
        name_en = v['modes' if x['scope'] == MODES else 'activators'].get(m)
        name_zh = name(ui['modes'], m) if x['scope'] == MODES else ACT_NAMES.get(m, '')
        out.append(
            dict(
                **x,
                key=v['settings'].get(x['setting_id']),
                mode=name_en,
                mode_zh=name_zh,
                status=status,
                targets=rows,
                verified_in_steam=False,
            )
        )
    return out


def command_rows(v, ui, studio):
    result = []
    families = {
        'keyboard': 'key_press',
        'mouse': 'mouse_button',
        'gamepad': 'xinput_button',
        'action': 'controller_action',
    }
    for x in ui['targets'] + [dict(category='action', **q) for q in ui['commands']]:
        kind = x['category']
        k = x['id']
        token = v[kind].get(k)
        prefix = families[kind]
        if kind == 'mouse' and 'wheel' in x['flags']:
            prefix = 'mouse_wheel'
        aliases = v.get(kind + '_aliases', {}).get(k, [])
        rows = [
            (cmd, params)
            for cmd in [token] + aliases
            if cmd
            for params in studio.cmd.get((prefix, cmd.casefold()), [])
        ]
        status = 'pass' if rows else 'gap'
        if not token:
            status = 'unknown'
        if kind == 'action':
            if k in (25, 26, 27):
                status = 'excluded'
            elif 'na' in x['flags']:
                status = 'unavailable'
            elif k == 43:
                status = 'placeholder'
            elif rows and not command_forms.valid_variants(k, [args for _, args in rows]):
                status = 'partial'
        parameters = ui.get('command_forms', {}).get(k, []) if kind == 'action' else []
        if any(field.get('review') for field in parameters) and status == 'pass':
            status = 'review'
        result.append(
            dict(
                **x,
                prefix=prefix,
                vdf_token=token,
                aliases=aliases,
                status=status,
                dialog_controls=parameters,
                parameter_check='experimental'
                if kind == 'action' and k in (38, 39)
                else 'preserve-raw'
                if kind == 'action' and k == 23
                else 'local',
                tested=[' '.join([prefix, cmd, *args]) for cmd, args in rows],
                disk=bool(rows and studio.special_disk),
                verified_in_steam=False,
            )
        )
    return result


def lookup_counts(samples, v, descs, st):
    result = []
    definitions = defaultdict(list)
    for d in descs:
        definitions[d['scope'], d['mode_id'], d['setting_id']].append(d)
    for ty, style, s, m, a, number, lo, hi, default in samples:
        source, mode = v['sources'].get(s, ''), v['modes'].get(m, '')
        act = v['activators'].get(a, '')
        route = ('activator', act) if a >= 0 else (('virtual', mode) if m in MENUS else (source, mode))
        key = v['settings'].get(number)
        kind, parent = (ACTS, a) if a >= 0 else (MODES, m)
        candidates = definitions[kind, parent, number]
        visible = [
            x
            for x in candidates
            if (x['sources'] is None or s in x['sources']) and (not x['devices'] or ty in x['devices'])
        ]
        status, fields = st.check(*route, key)
        if not key:
            status = 'unknown'
        elif number == 72:
            status = 'excluded'
        elif number in EXTRA_SCOPE and key in st.special:
            status = 'special-path'
        elif status == 'gap':
            if key in st.report.get('preserve_only', ()):
                status = 'preserve-only'
            elif key in st.report['retained']:
                status = 'retained'
            elif key.startswith('test_param_'):
                status = 'internal'
            elif not visible:
                status = 'unclassified'
        ranges = sorted_set(tuple(f['raw_range']) for f in fields if f['kind'] == 'number')
        notes = []
        if lo > hi:
            notes.append('reversed-range')
        if not min(lo, hi) <= default <= max(lo, hi):
            notes.append('default-outside')
        if ranges and lo < hi and (lo, hi) not in ranges:
            notes.append('range')
        result.append(
            {
                'type': ty,
                'style': style,
                'source_id': s,
                'mode_id': m,
                'activation_id': a,
                'source': source,
                'mode': mode,
                'activation': act,
                'setting_id': number,
                'key': key,
                'minimum': lo,
                'maximum': hi,
                'default': default,
                'studio_ranges': ranges,
                'client_candidates': [d['token'] for d in visible],
                'status': status,
                'notes': notes,
                'verified_in_steam': False,
            }
        )
    return result


def setting_database(v, descs, runtime, st):
    numbers = set(v['settings']) | {x['setting_id'] for x in descs + runtime}
    out = []
    for number in sorted(numbers):
        key = v['settings'].get(number)
        variants = [d for d in descs if d['setting_id'] == number]
        related = [r for r in runtime if r['setting_id'] == number]
        tests = st.by_key.get(key, [])
        fallback = st.report['retained'].get(key)
        special = st.special.get(key, {})
        if number == 72:
            status = 'excluded'
        elif key is None:
            status = 'unknown'
        elif key in st.report.get('preserve_only', ()):
            status = 'preserve-only'
            fallback = None
        elif variants:
            passed = sum(d['status'] == 'pass' for d in variants)
            status = 'pass' if len(variants) == passed else 'partial' if tests or special else 'gap'
        elif tests:
            status = 'disk' if all(t['ok'] for t in tests) else 'failed'
        elif special:
            status = 'special'
        elif fallback:
            status = 'retained'
        elif key.startswith('test_param_'):
            status = 'internal'
        else:
            status = 'unclassified'
        labels = {}
        for lang in ('zh', 'en'):
            client = sorted_set(x[lang] for x in variants if x[lang])
            studio = sorted_set(x[lang] for x in tests if x[lang])
            other = (fallback or LABELS.get(number)) if lang == 'zh' else None
            origin = (
                'client'
                if client
                else 'studio'
                if studio or (other and fallback)
                else 'audit'
                if other
                else 'token'
            )
            labels[lang] = {'names': client or studio or [other or key or f'#{number}'], 'origin': origin}
        tested = sorted_set((f['source'], f['mode'].lower()) for f in tests if f['ok'])
        # Keep raw observations attached to their context. A min, max and
        # default from one activator must not leak into a different one.
        observations = [
            {
                key: r[key]
                for key in (
                    'type',
                    'style',
                    'source_id',
                    'mode_id',
                    'activation_id',
                    'minimum',
                    'maximum',
                    'default',
                )
            }
            for r in related
        ]
        scales = [
            {
                key: t.get(key)
                for key in (
                    'source',
                    'mode',
                    'kind',
                    'condition',
                    'raw_range',
                    'range',
                    'display_divisor',
                    'display_offset',
                    'unit',
                    'disk_reset',
                )
            }
            for t in tests
        ]
        out.append(
            {
                'setting_id': number,
                'key': key,
                'labels': labels,
                'name_zh': labels['zh']['names'][0],
                'name_en': labels['en']['names'][0],
                'variants': [(x['scope'], x['mode_id'], x['variant']) for x in variants],
                'modes': sorted_set(x['mode'] for x in variants if x['mode']),
                'kinds': sorted_set(x['kind'] for x in variants),
                'raw_definitions': sorted_set(
                    (x['minimum'], x['maximum'], x['default']) for x in related
                ),
                'runtime_count': len(related),
                'known_vdf': key is not None,
                'raw_observations_by_context': observations,
                'studio_scales': scales,
                'local_resets': sum(
                    len(x.get('verified_values', [])) for x in tests if x.get('disk_reset') and x['ok']
                ),
                'studio_paths': tested,
                'special_paths': sorted(special),
                'status': status,
                'raw_editor': bool(fallback),
                'local_tests': sum(len(x.get('verified_values', [])) for x in tests),
                'preserve_if_absent': True,
                'verified_in_steam': False,
            }
        )
    return out


def evidence(v, ui, builtin, samples, st):
    pairs = matrix(v, ui, builtin, samples, st)
    desc = descriptors(v, ui, pairs, st)
    runtime = lookup_counts(samples, v, desc, st)
    db = setting_database(v, desc, runtime, st)
    commands = command_rows(v, ui, st)
    return {
        'matrix': pairs,
        'descriptors': desc,
        'commands': commands,
        'runtime': runtime,
        'settings': db,
    }


def summary(out, st):
    d = out['descriptors']
    n = out['runtime']
    rows = [q for desc in d for q in desc['targets']]
    groups = [r for r in n if r['activation_id'] == -1]
    return {
        'settings': len(out['settings']),
        'known_vdf': sum(x['known_vdf'] for x in out['settings']),
        'ui_definitions': len(d),
        'ui_ids': len({x['setting_id'] for x in d}),
        'ui_pairs': len({(x['scope'], x['mode_id'], x['setting_id']) for x in d}),
        'ui_variants_with_all_paths': sum(x['status'] == 'pass' for x in d),
        'ui_editable_ids': len(
            {x['setting_id'] for x in out['settings'] if x['variants'] and x['status'] == 'pass'}
        ),
        'mode_tables': len({x['mode_id'] for x in d if x['scope'] == MODES}),
        'activation_tables': len({x['mode_id'] for x in d if x['scope'] == ACTS}),
        'raw_rows': len(n),
        'raw_ids': len({r['setting_id'] for r in n}),
        'raw_modes': len(groups),
        'raw_activations': len(n) - len(groups),
        'raw_mode_ids': len({q['setting_id'] for q in groups}),
        'raw_sources': len({(r['source_id'], r['mode_id']) for r in groups}),
        'counts': {
            group: dict(sorted(Counter(x['status'] for x in out[group]).items())) for group in out
        },
        'route_checks': len(rows),
        'route_ok': sum(r['readback'] for r in rows),
        'display_mismatches': sum('display' in x['checks'] for x in rows),
        'option_gaps': sum(bool(x['missing_choices']) for x in rows),
        'raw_range_mismatches': sum('range' in x['notes'] for x in n),
        'control_types_to_review': len(
            {
                (x['mode_id'], x['setting_id'])
                for x in d
                if any('control-kind' in t['checks'] for t in x['targets'])
            }
        ),
        'command_forms': sum(bool(x['dialog_controls']) for x in out['commands']),
        'command_fields': sum(len(x['dialog_controls']) for x in out['commands']),
        'studio_fields': len(st.fields),
        'studio_field_keys': len(st.by_key),
        'studio_writes': sum(len(f.get('verified_values', [])) for f in st.fields),
        'field_failures': sum(not f['ok'] for f in st.fields),
        'actual_reset_checks': sum(
            len(f.get('verified_values', [])) for f in st.fields if f['ok'] and f.get('disk_reset')
        ),
        'special_disk_readback': st.special_disk,
        'studio_commands': len(st.report['commands']),
        'studio_command_failures': sum(not r['round_trip'] for r in st.report['commands']),
        'studio_behavior_tests': sum('selected' in y for x in st.report['sources'] for y in x['modes']),
        'studio_fixture_tests': {
            k: st.fixtures.get(k) for k in ('total', 'exercised', 'edits', 'sets_skipped', 'parse_errors')
        },
        'steam_execution_verified': False,
    }


def changes(before, now):
    """Report missing paths, numerical differences and additions, including regressions."""
    rows = []

    def pairs(keys, old, new):
        def index(items):
            return {tuple(obj[k] for k in keys): obj for obj in items}

        left, right = index(old), index(new)
        for k in sorted(set(left) | set(right)):
            yield left.get(k), right.get(k)

    def add(group, location, key, previous, current, fixed=True):
        rows.append(
            {
                'group': group,
                'location': location,
                'key': key,
                'previous': previous,
                'current': current,
                'fixed': fixed,
            }
        )

    for a, b in pairs(('source_id', 'mode_id'), before['matrix'], now['matrix']):
        if not a or not b or a['status'] == b['status']:
            continue
        if a['status'] in ('gap', 'failed') or b['status'] in ('gap', 'failed'):
            add(
                '输入行为',
                b['source_zh'] + ' → ' + b['mode_zh'],
                b['source'] + '/' + b['mode'],
                a['status'],
                b['status'],
                b['status'] == 'pass',
            )
    for a, b in pairs(('category', 'id'), before['commands'], now['commands']):
        if not a or not b or a['status'] == b['status']:
            continue
        add(
            '指令',
            (b['zh'] or b['token']).replace(' %1$s°', '（可调角度）'),
            b['prefix'] + ' ' + str(b['vdf_token']),
            a['status'],
            b['status'],
            b['status'] == 'pass',
        )
    ranges = set()
    for a, b in pairs(
        (
            'type',
            'style',
            'source_id',
            'mode_id',
            'activation_id',
            'setting_id',
            'minimum',
            'maximum',
            'default',
        ),
        before['runtime'],
        now['runtime'],
    ):
        if (
            not a
            or not b
            or not a['studio_ranges']
            or not b['studio_ranges']
            or a['studio_ranges'] == b['studio_ranges']
        ):
            continue
        item = (
            b['activation'] or b['mode'],
            b['key'],
            str(a['studio_ranges'][0]),
            str(b['studio_ranges'][0]),
            'range' not in b['notes'],
        )
        ranges.add(item)
    for item in sorted(ranges):
        add('原始范围', *item)
    for a, b in pairs(
        ('scope', 'mode_id', 'setting_id', 'variant'), before['descriptors'], now['descriptors']
    ):
        if not a or not b:
            continue
        diff = Counter()
        for old, new in pairs(('source',), a['targets'], b['targets']):
            if old and new:
                if 'display' in old['checks'] and 'display' not in new['checks']:
                    diff['display'] += 1
                if old['status'] != new['status'] and new['readback']:
                    diff['path'] += 1
        if diff['display']:
            add(
                '显示单位',
                b['mode_zh'] + ' · ' + b['zh'],
                b['key'],
                '显示原始整数',
                str(b['display']) + ' ' + (b['unit_label']['zh'] or b['unit']),
            )
        if diff['path'] and b['devices']:
            add(
                '设备条件',
                b['mode_zh'] + ' · ' + b['zh'],
                b['key'],
                '缺少部分入口',
                str(diff['path']) + ' 个入口通过',
            )
    return rows
