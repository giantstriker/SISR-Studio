"""Make a reproducible, offline audit from Steam resources and Studio QA output.

No Steam launch, editor automation, private layout discovery or account access.
Pass --cache for a versioned numeric export from read-steam-schema.mjs.
--before compares two Studio builds against the same Steam definitions.
--previous compares versioned snapshots of the Steam client itself.
"""

import argparse
import hashlib
import json
import os
import re
import tempfile
from collections import Counter
from pathlib import Path

import audit
import client
import compare
import inventory
import native
import vdf
import view


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as file:
        for data in iter(lambda: file.read(1024 * 1024), b''):
            digest.update(data)
    return digest.hexdigest()


def version_for(steam, requested):
    """Get the on-disk version resource without loading steam.exe."""
    detected = None
    exe = steam / 'steam.exe'
    if os.name == 'nt' and exe.exists():
        import ctypes as c
        from ctypes import wintypes as w

        lib = c.WinDLL('version', use_last_error=True, winmode=0x800)
        size = lib.GetFileVersionInfoSizeW(str(exe), None)
        if not 0 < size < 8 * 1024 * 1024:
            raise ValueError('No file version resource on Steam client')
        buffer = c.create_string_buffer(size)
        ptr = c.POINTER(w.DWORD)()
        length = w.UINT()
        if (
            not lib.GetFileVersionInfoW(str(exe), 0, size, buffer)
            or not lib.VerQueryValueW(buffer, '\\', c.byref(ptr), c.byref(length))
            or length.value < 16
            or ptr[0] != 0xFEEF04BD
        ):
            raise ValueError('Invalid file version resource on Steam client')
        detected = '.'.join(str(p) for n in ptr[2:4] for p in (n >> 16, n & 65535))
    if detected and requested and detected != requested:
        raise ValueError(f'Steam version changed. Expected {requested}, found {detected}.')
    version = detected or requested
    if not version or not re.fullmatch(r'\d+(\.\d+){3}', version):
        raise ValueError('Specify --version MAJOR.MINOR.BUILD.REVISION')
    return version


def destination(steam, output):
    where = output.resolve()
    if where == steam.resolve() or steam.resolve() in where.parents:
        raise ValueError('Use an output folder outside Steam')
    if where.exists() or output.is_symlink():
        raise FileExistsError(f'Choose a fresh output location: {output}')
    return where


def collect_inputs(args):
    version = version_for(args.steam, args.version)
    observations = native.read_cache(args.cache, version) if args.cache else set()
    samples, archive = native.observations(observations, args.csv)
    st = audit.Studio(args.studio)
    previous = audit.Studio(args.before) if args.before else None
    tables, files = native.read_tables(args.steam)
    text, loc, info = client.scan_resources(args.steam / 'steamui')
    ui = audit.normalize(client.data(text, loc))
    if not all(ui[key] for key in ('targets', 'commands', 'sources', 'modes', 'descriptors', 'context')):
        raise ValueError('Incomplete client resources. Recheck selector tables.')
    templates = vdf.templates(args.steam)
    if not templates['entries']:
        raise ValueError('No readable Input templates in controller_base')
    version_for(args.steam, version)
    source_hashes = {file: sha(args.steam / file) for file in files}
    if args.cache:
        source_hashes['native-schema'] = sha(args.cache)
    for i, csv in enumerate(args.csv):
        source_hashes[f'archive-{i}'] = sha(csv)
    for name, record in [('studio', st), ('before', previous)]:
        if record:
            for file in (
                'studio-control-routes.json',
                'studio-layout-fields.json',
                'studio-layout-fixtures.json',
            ):
                if (record.dir / file).is_file():
                    source_hashes[name + '/' + file] = sha(record.dir / file)
    info['inputs_sha256'] = source_hashes
    result = audit.evidence(tables, ui, templates, samples, st)
    base = audit.evidence(tables, ui, templates, samples, previous) if previous else None
    changes = audit.changes(base, result) if base else []
    summary = {
        'format': 1,
        'steam': version,
        'capture': archive,
        'client': {
            'tables': files,
            'js': info['scanned_js'],
            'root_js': info['root_js'],
            'templates': len(templates['entries']),
            'unread': templates['unread'],
            'devices': len(tables['devices']),
            'seen_types': sorted({row[0] for row in samples if row[0] >= 0}),
        },
        'after': audit.summary(result, st),
        'before': audit.summary(base, previous) if previous else None,
        'improvements': dict(sorted(Counter(x['group'] for x in changes if x['fixed']).items())),
        'scope': 'Local UI and VDF tests. No Steam apply, device simulation or action-set layers.',
    }
    return tables, info, ui, templates, st, result, base, changes, summary


def generate(args):
    target = destination(args.steam, args.output)
    tables, info, ui, templates, st, result, base, changes, summary = collect_inputs(args)
    snapshot = compare.snapshot(summary['steam'], tables, result)
    previous = compare.open_baseline(args.previous) if args.previous else None
    client_changes = compare.differences(previous, snapshot) if previous else []
    summary['previous_client'] = previous['version'] if previous else None
    summary['compatibility_changes'] = len(client_changes) if previous else None
    # Write only to a new directory. Errors leave existing reports intact.
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent, prefix='.schema-') as tmp:
        stage = Path(tmp) / 'bundle'
        b = inventory.Bundle(stage)
        details = inventory.write_bundle(b, tables, info, ui, templates, st, result, base, changes)
        details['unlisted'] = view.review_extras(tables, result)
        b.csv('commands/unlisted.csv', details['unlisted'], ['category', 'id', 'token', 'status'])
        b.json('compatibility/snapshot.json', snapshot)
        if previous:
            compare.write(b.location('compatibility/changes.csv'), client_changes)
        summary['translation_review'] = len(details['languages'])
        summary['single_change_check'] = bool(details['example'])
        summary['disk_routes'] = sum(x['disk'] for row in result['descriptors'] for x in row['targets'])
        summary['special_routes'] = sum(
            x['status'] == 'special' for row in result['descriptors'] for x in row['targets']
        )
        summary['memory_only'] = sum(
            x['readback'] and not x['disk'] for row in result['descriptors'] for x in row['targets']
        )
        summary['device_filters_to_review'] = sum(x['review'] for x in result['descriptors'])
        b.json('summary.json', summary)
        b.write('index.html', view.page(summary, result, details, changes))
        b.write('README.md', view.instructions(summary))
        manifest = {
            p.relative_to(stage).as_posix(): sha(p) for p in sorted(stage.rglob('*')) if p.is_file()
        }
        b.json('files.sha256.json', manifest)
        stage.rename(target)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--steam', required=True, type=Path, help='Steam installation folder')
    parser.add_argument('--version', help='Optional on Windows, required for offline snapshots')
    parser.add_argument('--studio', required=True, type=Path, help='SISR_QA_LAYOUT_REPORT output folder')
    parser.add_argument('--before', type=Path, help='Optional older Studio QA output, same format')
    parser.add_argument(
        '--cache', type=Path, help='Versioned native-*.json, never a private controller config'
    )
    parser.add_argument(
        '--csv', action='append', type=Path, default=[], help='Read-only legacy six-column catalog'
    )
    parser.add_argument(
        '--previous', type=Path, help='Earlier audit bundle or compatibility/snapshot.json'
    )
    parser.add_argument('--output', required=True, type=Path, help='New folder outside Steam')
    args = parser.parse_args()
    try:
        result = generate(args)
    except (OSError, KeyError, ValueError, IndexError) as err:
        parser.error(str(err))
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
