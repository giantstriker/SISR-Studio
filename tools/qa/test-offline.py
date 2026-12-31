"""Run the local Windows regression suites without installing a driver or editing Steam."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
QA = ROOT / 'tools/qa'
BUILD = ROOT / '.build'


def run(log, *args, limit=180, env=None, cwd=ROOT):
    result = subprocess.run(args, cwd=cwd, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, timeout=limit,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    log.write_bytes(result.stdout)
    text = result.stdout.decode('utf-8', 'replace')
    if result.returncode:
        raise RuntimeError(f'{log.name} exited {result.returncode}\n{text[-1800:]}')
    return text


def count(pattern, text):
    match = re.search(pattern, text, re.M)
    if not match or not int(match[1]):
        raise ValueError(f'Missing or empty test summary for {pattern}\n{text[-700:]}')
    return int(match[1])


def copy_test_program(out, log, debug):
    profile = 'debug' if debug else 'release'
    name = 'studio-debug' if debug else 'studio'
    if log is not None:
        cargo = log.read_text(encoding='utf-8-sig')
    else:
        switches = ['-DebugTests', '-Check'] if debug else ['-Tests']
        cargo = run(out/f'{profile}-build.log', 'pwsh.exe', '-NoProfile', '-File',
                    ROOT/'build-rust.ps1', *switches, limit=2700)
    # Only accept the exact test program identified by this successful build.
    pattern = rf'Running unittests src[\\/]main\.rs \((target[\\/]{profile}[\\/][^)\r\n]+)\)'
    match = re.search(pattern, cargo)
    if not match:
        raise ValueError(f'Missing {profile} cargo test path')
    harness = (ROOT/match[1]).resolve(strict=True)
    if (not harness.is_relative_to((ROOT/'target'/profile).resolve())
            or not re.fullmatch(r'sisr_studio-[0-9a-f]+\.exe', harness.name)):
        raise ValueError('Unexpected test program')
    sources = [ROOT/'Cargo.toml', ROOT/'Cargo.lock', ROOT/'build.rs', *(ROOT/'src').rglob('*')]
    if any(p.stat().st_mtime_ns > harness.stat().st_mtime_ns for p in sources if p.is_file()):
        raise ValueError(f'Sources changed since {profile} compilation. Rerun with fresh binaries.')
    result = cargo[match.end():].split('Running unittests', 1)[0]
    passed = count(r'test result: ok\. (\d+) passed; 0 failed;', result)
    shutil.copyfile(harness, out/f'{name}-tests.exe')
    return passed


def prepare(out, cargo_log, debug=False, debug_log=None):
    expected = {'studio': copy_test_program(out, cargo_log, False)}
    if debug or debug_log is not None:
        expected['studio-debug'] = copy_test_program(out, debug_log, True)
    rust = BUILD/'tools/rust'
    if not (rust/'bin/rustc.exe').is_file():
        compiler = run(out/'rustup.log', 'rustup', 'which', '--toolchain',
                       'stable-x86_64-pc-windows-gnu', 'rustc')
        rust = Path(compiler.strip()).parents[1]
    compiler_env = dict(os.environ)
    compiler_env['PATH'] = os.pathsep.join([str(rust/'bin'), str(BUILD/'tools/w64devkit/bin'),
                                            compiler_env['PATH']])
    parser_args = run(out/'json-args.log', 'pwsh', '-NoProfile', '-Command',
                      '. ./installer/json-args.ps1; Get-StudioJsonArgs $PWD.Path | ConvertTo-Json -Compress',
                      env=compiler_env)
    json_args = json.loads(parser_args.splitlines()[-1])
    for name, source in [('setup', 'installer/setup.rs'), ('uninstall', 'uninstaller/uninstall.rs')]:
        run(out/f'{name}-build.log', rust/'bin/rustc.exe', '--edition=2024', '-Dwarnings',
            '--test', *json_args, '-C', 'lto=thin', '--sysroot', rust, '-C', 'linker=rust-lld', '-C', 'linker-flavor=ld.lld',
            '-C', 'link-self-contained=yes', '-o', out/f'{name}-tests.exe', ROOT/source, env=compiler_env)
    # On Windows a child-only PATH does not select the initial executable.
    # Prefer the checkout's tools even when the invoking shell has no Go/GCC.
    gcc = BUILD/'tools/w64devkit/bin/gcc.exe'
    for level in (0, 2):
        run(out/f'gih-{level}-build.log', gcc if gcc.is_file() else 'gcc.exe',
            '-Wall', '-Wextra', '-Werror',
            f'-O{level}', '-DmainCRTStartup=main', '-D__int64=long long',
            'GIH/PolicyTests.c', '-o',
            out/f'gih-{level}.exe', env=compiler_env)
    run(out/'switcher-build.log', 'dotnet', 'build', QA/'switcher-tests/Recovery.csproj',
        '-c', 'Release', '-warnaserror')
    return expected


def relay_race(out, rounds):
    """Use the exact Go overlay maps staged by the publishing build."""
    go = BUILD/'rust-ui/go'
    stage = go/'sources'
    viiper = stage/'VIIPER'
    helper = ROOT/'tools/mapped-output'
    groups = [
        ('input', viiper, ['-run', '^TestStudioFirstInputReport$', './internal/server/api']),
        ('devices', viiper, ['./internal/studiofeedback', './device/ns2pro', './device/dualshock4',
                             './device/xbox360', './device/dualsense', './embedded']),
        ('relay', stage/'SISR', ['./input', './input/viiperdevice', './cli/cmd/sisr',
                                 './cmd/sisrcore', './event/handler/gamepadupdated',
                                 './event/handler/touchpadupdated', './event/handler/sensorupdated']),
        ('mapped', helper, ['.']),
    ]
    go_root = BUILD/'tools/go'
    path = [str(go_root/'bin'), str(BUILD/'tools/w64devkit/bin'), str(ROOT/'Engine'), os.environ['PATH']]
    env = dict(os.environ, GOROOT=str(go_root), GOPATH=str(BUILD/'go'),
               GOMODCACHE=str(BUILD/'go/pkg/mod'), GOCACHE=str(BUILD/'go-cache'),
               CGO_ENABLED='1', GOENV='off', GOPROXY='off', GOTOOLCHAIN='local',
               GOFLAGS='-buildvcs=false', PATH=os.pathsep.join(path))
    summary = {}
    for name, cwd, packages in groups:
        overlay = go/('mapped-overlay.json' if cwd == helper else 'overlay.json')
        files = json.loads(overlay.read_text(encoding='utf-8-sig'))['Replace']
        if not files or any(not Path(k).is_relative_to(stage) or not Path(v).is_file()
                            for k, v in files.items()):
            raise ValueError('Invalid Go overlay. Run build-rust.ps1 -Tests -Publish first.')
        for source in (ROOT/'relay/overlay').rglob('*.go'):
            key = str(stage/source.relative_to(ROOT/'relay/overlay'))
            if Path(files.get(key, '')) != source:
                raise ValueError(f'Outdated overlay for {source.name}')
        env['GOWORK'] = str((helper if cwd == helper else stage)/'go.work')
        log = run(out/f'{name}.jsonl', go_root/'bin/go.exe', 'test', f'-overlay={overlay}', '-tags=studio',
                  '-race', '-shuffle=on', '-json', '-timeout=20m', '-parallel=4', '-p=2',
                  f'-count={rounds}', *packages, cwd=cwd, env=env, limit=1500)
        tests = [json.loads(line) for line in log.splitlines() if line.startswith('{')]
        passed = sum(1 for t in tests if t.get('Test') and t['Action'] == 'pass')
        expected = len([package for package in packages if package.startswith('.')])
        completed = {t['Package'] for t in tests if t['Action'] == 'pass' and not t.get('Test')}
        skipped = sorted({t['Test'] for t in tests if t.get('Test') and t['Action'] == 'skip'})
        if len(completed) != expected or passed < rounds*expected or any(
                t['Action'] == 'fail' for t in tests):
            raise ValueError(f'Incomplete Go race checks in {name}')
        summary[name] = {'packages': len(completed), 'test_passes_including_subtests': passed,
                         'skipped_tests': skipped}
        print(f'{name} passed {passed} Go tests including subtests', flush=True)
    return summary


def exercise(index, out, expected, reference):
    directory = out/f'round-{index:02d}'
    directory.mkdir()
    threads = (1, 4, 8, 2)[(index-1) % 4]
    data = {'round': index, 'threads': threads}
    started = time.monotonic()
    parts = [*expected, 'setup', 'uninstall']
    for name in (parts if index % 2 else reversed(parts)):
        flags = [] if name in expected else ['--skip', 'usbip::registry_read_only']
        text = run(directory/f'{name}.log', out/f'{name}-tests.exe', *flags,
                   f'--test-threads={threads}')
        data[name] = count(r'test result: ok\. (\d+) passed; 0 failed;', text)
        if name in expected and data[name] != expected[name]:
            raise ValueError('Test count does not match the build')
    for level in (0, 2):
        run(directory/f'gih-{level}.log', out/f'gih-{level}.exe')
    data['gih_optimizations'] = [0, 2]
    text = run(directory/'switcher.log', 'dotnet', QA/'switcher-tests/bin/Release/net8.0-windows/Recovery.dll')
    data['switcher_checks'] = count(r'Switcher recovery passed (\d+) checks', text)
    text = run(directory/'steam.log', 'node', '--test', '--test-reporter=tap', QA/'test-steam-input.mjs')
    data['steam'] = count(r'^# pass (\d+)', text)
    text = run(directory/'schema-collector.log', 'node', '--test', '--test-reporter=tap',
               QA/'read-steam-schema.test.mjs')
    data['schema_collector'] = count(r'^# pass (\d+)', text)
    text = run(directory/'schema.log', sys.executable, '-B', '-m', 'unittest', 'discover',
               '-s', QA/'steam_schema')
    data['schema'] = count(r'Ran (\d+) tests?', text)
    text = run(directory/'qa.log', sys.executable, QA/'test_portable_qa.py')
    data['qa'] = count(r'Ran (\d+) tests?', text)
    if reference:
        run(directory/'portable.log', sys.executable, QA/'verify-portable.py', ROOT/'dist',
            directory/'portable', '--reference', reference, limit=360)
        info = json.loads((directory/'portable/portable-check.json').read_text(encoding='utf-8'))
        if info['status'] != 'passed' or info['exact_matches'] != info['reference_states']:
            raise ValueError('The current release differs from the UI baseline')
        data['portable'] = info
    data['seconds'] = round(time.monotonic()-started, 3)
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='New folder for test binaries and logs')
    parser.add_argument('--rounds', type=int, default=1)
    parser.add_argument('--cargo-log', type=Path, help='Reuse a recent build-rust.ps1 -Tests log')
    parser.add_argument('--debug', action='store_true', help='Also build and run the debug assertion suite each round')
    parser.add_argument('--debug-log', type=Path, help='Reuse a recent build-rust.ps1 -DebugTests log')
    parser.add_argument('--relay-race', action='store_true', help='Check staged Go packages with -race')
    parser.add_argument('--reference', type=Path, help='Additionally check dist and compare all reference PNGs')
    args = parser.parse_args()
    if args.rounds < 1 or not __debug__:
        parser.error('Use a positive round count and enable Python assertions')
    if os.name != 'nt':
        parser.error('Windows is required')
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    temp = out/'temp'
    temp.mkdir()
    os.environ.update(TMP=str(temp), TEMP=str(temp), PYTHONUTF8='1', SISR_QA_READ_USBIP='0',
                      DOTNET_CLI_TELEMETRY_OPTOUT='1')
    results = {'requested': args.rounds, 'status': 'running', 'rounds': []}
    report = out/'results.json'
    try:
        expected = prepare(out, args.cargo_log, args.debug, args.debug_log)
        results['expected'] = expected
        for index in range(1, args.rounds+1):
            data = exercise(index, out, expected, args.reference.resolve() if args.reference else None)
            results['rounds'].append(data)
            print(f"Round {index}/{args.rounds} passed in {data['seconds']}s", flush=True)
            report.write_text(json.dumps(results, indent=2), encoding='utf-8')
        if args.relay_race:
            results['relay'] = relay_race(out, args.rounds)
        results['status'] = 'passed'
    except BaseException:
        results['status'] = 'failed'
        raise
    finally:
        report.write_text(json.dumps(results, indent=2), encoding='utf-8')


if __name__ == '__main__':
    main()
