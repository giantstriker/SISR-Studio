"""Produce a portable, static audit bundle. No account data is needed."""

import csv
import json
import re
import shutil
from collections import defaultdict

import audit
import vdf

DEVICES = {
    31: ('xbox360', 'Xbox 360'),
    32: ('xboxone', 'Xbox One / Series'),
    46: ('xbox-elite', 'Xbox Elite'),
    34: ('dualshock4', 'DualShock 4'),
    45: ('dualsense', 'DualSense'),
    48: ('dualsense-edge', 'DualSense Edge'),
    38: ('switch-pro', 'Switch Pro'),
    51: ('switch2-pro', 'Switch 2 Pro'),
    2: ('steam-controller', 'Steam Controller'),
    4: ('steam-deck', 'Steam Deck'),
    10: ('triton', 'Triton'),
}


def cell(content):
    if isinstance(content, (list, dict, tuple)):
        return json.dumps(content, ensure_ascii=False, separators=(',', ':'))
    if isinstance(content, str) and content.lstrip().startswith(('=', '+', '-', '@')):
        return "'" + content
    return content


class Bundle:
    def __init__(self, root):
        self.root = root

    def location(self, file):
        path = self.root / file
        if self.root.resolve() not in path.resolve().parents:
            raise ValueError('Unexpected output location')
        path.parent.mkdir(parents=True, exist_ok=True)
        return path

    def json(self, file, data):
        self.location(file).write_text(
            json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf-8'
        )

    def csv(self, file, rows, columns=None):
        rows = list(rows)
        fields = columns or list(dict.fromkeys(key for obj in rows for key in obj))
        with self.location(file).open('w', encoding='utf-8-sig', newline='') as fp:
            writer = csv.writer(fp)
            writer.writerow(fields)
            for obj in rows:
                writer.writerow([cell(obj.get(field)) for field in fields])

    def write(self, file, data):
        self.location(file).write_text(data, encoding='utf-8')


def raw_evidence(b, st):
    work = st.dir / 'single-field'
    if not work.exists():
        return {}
    paths = [work / (name + '.vdf') for name in ('before', '15-percent', 'reset')]
    original, edited, reset = map(vdf.read, paths)
    changes = vdf.delta(original, edited)
    undo = vdf.delta(edited, reset)
    restored = vdf.delta(original, reset)
    if (
        not changes['one_numeric_setting_only']
        or not undo['one_numeric_setting_only']
        or changes['changes'][0]['key'] != 'gyro_to_joystick_out_min'
        or changes['changes'][0]['new'] != '150'
        or undo['changes'][0]['new'] is not None
        or restored['changes']
        or restored['other_changed_leaves']
    ):
        raise ValueError('The synthetic gyro test altered unrelated data')
    # Only copy the built-in test case. It contains no user layout.
    for path in paths:
        if path.is_symlink() or 'F, 三, icon.png, extra' not in path.read_text('utf8'):
            raise ValueError('Expected the built-in single-field fixture')
        shutil.copyfile(path, b.location('vdf/' + path.name))
    result = {
        'source': 'generated Studio fixture',
        'new': changes,
        'reset': undo,
        'restored': restored,
        'verified_in_steam': False,
    }
    b.json('vdf/changes.json', result)
    return result


def input_inventory(v, ui, st):
    rows = []
    for i, token in sorted(v['inputs'].items()):
        if not i:
            continue
        rules = ui['inputs'].get(i, {})
        paths = st.inputs.get(token, set())
        if token.startswith('touch_menu_button_'):
            status = 'shared-menu'
        elif paths:
            status = 'listed'
        elif rules.get('duplicate'):
            status = 'source-alias'
        else:
            status = 'review'
        rows.append(
            {
                'id': i,
                'key': token,
                'aliases': v['input_aliases'].get(i, []),
                'rules': rules,
                'studio': sorted(paths),
                'status': status,
            }
        )
    return rows


def locales(b, data, ui):
    issues = []
    for code, col in [('zh-CN', 'zh'), ('en-US', 'en')]:
        pack = {}
        for kind in ('sources', 'modes'):
            for number, record in ui[kind].items():
                pack[f'{kind}.{number}'] = record.get(col)
        for group in ('commands', 'descriptors'):
            for x in data[group]:
                key = x['token']
                if x.get('scope'):
                    prefix = 'binding.'
                    known = next(
                        (
                            a.get('studio_label' if col == 'zh' else 'studio_english')
                            for a in x['targets']
                            if a.get('studio_label' if col == 'zh' else 'studio_english')
                        ),
                        None,
                    )
                else:
                    prefix = 'command.'
                    known = x['vdf_token']
                pack[prefix + key] = x[col] or None
                if not x[col]:
                    issues.append(
                        {
                            'language': code,
                            'token': key,
                            'client': '',
                            'alternative': known,
                            'issue': 'no-client-label',
                        }
                    )
                if re.fullmatch(r'KeyboardKey_F\d+', key) and x[col] and x[col] != x['vdf_token']:
                    issues.append(
                        {
                            'language': code,
                            'token': key,
                            'client': x[col],
                            'alternative': x['vdf_token'],
                            'issue': 'key-mismatch',
                        }
                    )
                for control in x.get('dialog_controls', []):
                    pack['dialog.' + control['token']] = control[col] or None
                options = x.get('choices', []) + [
                    opt for values in x.get('choices_by_device', {}).values() for opt in values
                ]
                for option in options:
                    pack['choice.' + option['token']] = option[col] or None
                if x.get('unit'):
                    pack['unit.' + x['unit']] = x['unit_label'][col] or None
        b.json('localization/' + code + '.json', dict(sorted(pack.items())))
    b.csv('localization/review.csv', issues, ['language', 'token', 'client', 'alternative', 'issue'])
    return issues


def devices(b, v, builtin, data):
    manifest = []
    for code, device in sorted(v['devices'].items()):
        filename, label = DEVICES.get(code, (f'type-{code}', device))
        raw = [x for x in data['runtime'] if x['type'] == code]
        templates = [x for x in builtin['entries'] if x['controller_type'] == device]
        seen = sorted({(x['source_id'], x['mode_id']) for x in raw})
        keys = sorted({r['setting_id'] for r in raw})
        rules = []
        for d in data['descriptors']:
            if d['devices'] and code not in d['devices']:
                continue
            if d['devices'] or d['choices_by_device']:
                branch = d['choices_by_device']
                choices = branch.get(code, branch.get(str(code), branch.get('default', [])))
                rules.append(
                    {
                        'scope': d['scope'],
                        'mode': d['mode_id'],
                        'id': d['setting_id'],
                        'variant': d['variant'],
                        'filter': d['devices'],
                        'sources': d['sources'],
                        'choice_values': [x['value'] for x in choices],
                    }
                )
        info = {
            'id': code,
            'label': label,
            'controller_type': device,
            'file': filename + '.json',
            'sampled_pairs': len(seen),
            'sampled_keys': len(keys),
            'templates': len(templates),
            'conditional_rules': len(rules),
            'hardware_verified': False,
        }
        manifest.append(info)
        b.json(
            'devices/' + filename + '.json',
            dict(
                **info,
                observed_pairs=seen,
                observed_ids=keys,
                template_modes=sorted({tuple(pair) for x in templates for pair in x['pairs']}),
                template_files=[x['file'] for x in templates],
                filters=rules,
                note='Type and template matches are not physical-device tests. A type token may have several IDs.',
            ),
        )
    b.csv('devices/index.csv', manifest)
    return manifest


def grouped_files(b, d, v, mat):
    for category, table in [('mode', 'modes'), ('activation', 'activators')]:
        for ident, token in sorted(v[table].items()):
            if not ident:
                continue
            if not re.fullmatch('[a-z0-9_]+', token):
                raise ValueError('Invalid behavior name')
            entries = [x for x in d if x['scope'] == category and x['mode_id'] == ident]
            content = {'id': ident, 'name': token, 'scope': category, 'definitions': entries}
            if category == 'mode':
                content['matrix'] = [x for x in mat if x['mode_id'] == ident]
                category_folder = 'virtual-menus' if ident in audit.MENUS else 'behaviors'
            else:
                category_folder = 'activators'
            b.json(category_folder + '/' + token + '.json', content)


def coverage(data, st):
    grouped = defaultdict(list)
    for sample in data['runtime']:
        if sample['activation_id'] == -1:
            group = ('mode', sample['mode_id'], sample['setting_id'], sample['source_id'])
        else:
            group = ('activation', sample['activation_id'], sample['setting_id'], -1)
        grouped[group].append(
            (
                sample['type'],
                sample['style'],
                sample['source_id'],
                sample['mode_id'],
                sample['minimum'],
                sample['maximum'],
                sample['default'],
            )
        )
    for d in data['descriptors']:
        for t in d['targets'] or [
            {'status': 'unrouted', 'source': '', 'source_id': -1, 'disk': False, 'readback': False}
        ]:
            samples = grouped.get((d['scope'], d['mode_id'], d['setting_id'], t['source_id']), [])
            yield {
                'setting_id': d['setting_id'],
                'vdf_key': d['key'],
                'name_zh': d['zh'] or t.get('studio_label'),
                'name_en': d['en'] or t.get('studio_english'),
                'name_source': 'client' if d['zh'] else 'studio',
                'scope': d['scope'],
                'source_id': t['source_id'],
                'source': t['source'],
                'mode_or_activator_id': d['mode_id'],
                'mode_or_activator': d['mode'],
                'variant': d['variant'],
                'status': t['status'],
                'observed_raw_schema': bool(samples),
                'native_type_style_source_mode_min_max_default': samples,
                'editable_control': t['readback'],
                'disk_save': t['disk'],
                'disk_readback': t['disk'],
                'in_memory_round_trip': t['readback'],
                'unset_disk_readback': t.get('reset', False),
                'steam_readback': 'untested',
                'hardware': 'untested',
                'token': d['token'],
                'type': d['kind'],
                'display': d['display'],
                'client_unit': d['unit'],
                'depends': d['when'],
                'device_filter': d['devices'],
                'source_filter': d['sources'],
                'studio_label': t.get('studio_label'),
                'studio_kind': t.get('control'),
                'studio_raw_range': t.get('studio_range'),
                'studio_display_range': t.get('studio_display'),
                'studio_unit': t.get('studio_unit'),
                'studio_divisor': t.get('display_divisor'),
                'studio_offset': t.get('display_offset'),
                'tested_values': t.get('tested_values'),
                'missing_choices': t.get('missing_choices'),
                'review': t.get('checks'),
            }


def write_bundle(b, v, info, ui, templates, st, out, baseline, changes):
    b.json('client/vocabulary.json', v)
    b.json('client/resources.json', info)
    b.json(
        'client/behavior-selectors.json', {'contexts': ui['context'], 'shared': ui['shared_menu_sources']}
    )
    b.json('client/builtin-templates.json', templates)
    b.json('settings.json', out['settings'])
    b.csv('settings.csv', out['settings'])
    b.csv('coverage.csv', coverage(out, st))
    b.csv('source-modes.csv', out['matrix'])
    b.csv('native.csv', out['runtime'])
    b.csv('commands/commands.csv', out['commands'])
    b.json('commands/definitions.json', out['commands'])
    form_rows = [
        dict(
            action_id=row['id'],
            command=row['vdf_token'],
            payload=row['parameter_check'],
            command_result=row['status'],
            steam_execution='untested',
            **field,
        )
        for row in out['commands']
        for field in row['dialog_controls']
    ]
    b.csv('commands/parameters.csv', form_rows)
    b.json('commands/input-slots.json', input_inventory(v, ui, st))
    b.json('commands/action-types.json', v['bindings'])
    b.json('virtual-menus/links.json', st.report['menus'])
    b.csv('studio/fields.csv', st.fields)
    b.json(
        'studio/special.json',
        {
            key: st.report.get(key)
            for key in [
                'retained',
                'cursor',
                'mask_pages',
                'menus',
                'sources',
                'commands',
                'special_disk_readback',
            ]
        },
    )
    b.csv('changes.csv', changes, ['group', 'location', 'key', 'previous', 'current', 'fixed'])
    grouped_files(b, out['descriptors'], v, out['matrix'])
    if baseline:
        b.csv('before/coverage.csv', coverage(baseline, None))
        b.csv('before/commands.csv', baseline['commands'])
        b.csv('before/source-modes.csv', baseline['matrix'])
        b.csv('before/native.csv', baseline['runtime'])
    return {
        'languages': locales(b, out, ui),
        'devices': devices(b, v, templates, out),
        'example': raw_evidence(b, st),
    }
