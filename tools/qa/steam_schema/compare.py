"""Compare two independently generated Steam Input audit directories.

Missing runtime observations are not removals. Static names, picker entries
and raw per-device numeric samples have different identities.
"""

import argparse
import csv
import json
from collections import defaultdict
from pathlib import Path


def encode(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':'))


def snapshot(version, tables, data):
    def index(items, keys, columns):
        rows = {}
        for item in items:
            k = '/'.join(str(item[key]) for key in keys)
            if k in rows:
                raise ValueError('Ambiguous compatibility identity ' + k)
            rows[k] = {column: item.get(column) for column in columns}
        return rows

    raw = defaultdict(set)
    for row in data['runtime']:
        if row['type'] < 0:
            continue
        k = '/'.join(
            str(row[key])
            for key in ('type', 'style', 'source_id', 'mode_id', 'activation_id', 'setting_id')
        )
        raw[k].add((row['minimum'], row['maximum'], row['default']))
    instance = {
        'vocabulary': {str(i): {'field': name} for i, name in tables['settings'].items()},
        'symbols': {
            name + '/' + str(i): {'token': s}
            for name, words in tables.items()
            if name != 'settings'
            for i, s in words.items()
        },
        'definitions': index(
            data['descriptors'],
            ('scope', 'mode_id', 'setting_id', 'variant'),
            (
                'token',
                'key',
                'zh',
                'en',
                'display',
                'unit',
                'inverted',
                'kind',
                'visualizer',
                'hidden_by_viz',
                'when',
                'sources',
                'devices',
                'choices',
                'choices_by_device',
                'review',
                'condition_hash',
            ),
        ),
        'matrix': index(
            [x for x in data['matrix'] if set(x['evidence']) - {'sample'}],
            ('source_id', 'mode_id'),
            ('source', 'mode', 'evidence'),
        ),
        'targets': index(
            data['commands'],
            ('category', 'id'),
            ('token', 'vdf_token', 'flags', 'zh', 'en', 'dialog_controls'),
        ),
        # Unknown IDs can be present only in the cached device sample (e.g. 71).
        # Losing the sample must not produce a removal from the Studio editor.
        'studio': index(
            [x for x in data['settings'] if x['known_vdf'] or x['variants']],
            ('setting_id',),
            ('status', 'studio_paths', 'special_paths', 'raw_editor'),
        ),
        'runtime': {k: sorted(samples) for k, samples in raw.items()},
    }
    for v in instance['matrix'].values():
        v['evidence'] = [x for x in v['evidence'] if x != 'sample']
    # Choice maps may use integer device IDs alongside the string "default".
    return json.loads(
        json.dumps({'format': 1, 'version': version, 'tables': instance}, ensure_ascii=False)
    )


def differences(old, new):
    if old.get('format') != 1 or new.get('format') != 1 or set(old['tables']) != set(new['tables']):
        raise ValueError('Incompatible schema formats')
    changes = []
    for kind in sorted(old['tables']):
        previous, current = old['tables'][kind], new['tables'][kind]
        for identity in sorted(set(previous) | set(current)):
            left = previous.get(identity)
            right = current.get(identity)
            if left == right:
                continue
            if left is None or right is None:
                reason = 'added' if right is not None else 'removed'
                if kind == 'runtime':
                    reason = 'observed' if right is not None else 'not_resampled'
                changes.append([kind, identity, reason, encode(left), encode(right)])
            elif kind == 'runtime':
                for k, label in enumerate(('min', 'max', 'default')):
                    if sorted(x[k] for x in left) != sorted(x[k] for x in right):
                        changes.append([kind, identity, label, encode(left), encode(right)])
                if changes and changes[-1][:2] == [kind, identity]:
                    continue
                changes.append([kind, identity, 'combination', encode(left), encode(right)])
            else:
                for field in sorted(set(left) | set(right)):
                    if left.get(field) != right.get(field):
                        changes.append(
                            [kind, identity, field, encode(left.get(field)), encode(right.get(field))]
                        )
    return changes


def open_baseline(folder):
    target = folder / 'compatibility' / 'snapshot.json' if folder.is_dir() else folder
    return json.loads(target.read_text('utf-8-sig'))


def write(out, rows):
    with out.open('x', encoding='utf-8-sig', newline='') as f:
        writer = csv.writer(f)
        writer.writerow(['table', 'stable_id', 'change', 'before', 'after'])
        writer.writerows(rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('previous', type=Path)
    parser.add_argument('new', type=Path)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    prev, cur = open_baseline(args.previous), open_baseline(args.new)
    rows = differences(prev, cur)
    write(args.report, rows)
    print(prev['version'], '->', cur['version'], len(rows), 'changes')
