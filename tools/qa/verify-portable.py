"""Runtime smoke test of the extracted ZIP, with the Windows system path only."""
import argparse
from collections import Counter
from pathlib import Path
import runpy
import subprocess
import json
import os
from hashlib import sha256
import tempfile
import zipfile
from shutil import copyfile

scripts = Path(__file__).resolve().parent
base = scripts.parents[1]
ui = runpy.run_path(str(scripts/'compare-ui.py'))
release_checks = runpy.run_path(str(scripts/'verify-release.py'))


def check_game_panel(folder):
    """Check the real application captures, including the modal layering."""
    from PIL import Image
    frames = {}
    for suffix in ('', '-quick', '-macro', '-choice', '-pending'):
        with Image.open(folder / f'game-panel{suffix}.png') as frame:
            assert frame.size == (1400, 880), (suffix, frame.size)
            frames[suffix] = frame.convert('RGB')
    accent = (26, 159, 255)
    # Use the padding rather than text or controller glyphs.
    for name in ('', '-quick'):
        assert frames[name].getpixel((290, 0)) == accent
        assert frames[name].getpixel((1, 95)) == accent
        assert frames[name].getpixel((1152, 22)) == (35, 40, 50)
    # The press tabs sit below the shared mode shift controls.
    assert frames['-quick'].getpixel((985, 202)) == accent
    assert frames[''].getpixel((985, 202)) != accent
    for name in ('-choice', '-pending'):
        assert frames[name].getpixel((290, 0)) != accent
        assert frames[name].getpixel((474, 319)) == accent
    # Keep global is the primary, non-destructive option in the choice prompt.
    assert frames['-choice'].getpixel((612, 536))[2] > 190
    assert frames['-choice'].getpixel((927, 536)) == (61, 68, 80)
    assert frames['-pending'].getpixel((927, 536))[2] > 190
    assert frames['-pending'].getpixel((612, 536)) == (24, 33, 45)
    assert frames['-macro'].getpixel((290, 0)) != accent
    assert frames['-macro'].getpixel((975, 418)) == (25, 37, 49)
    assert len({sha256(f.tobytes()).digest() for f in frames.values()}) == len(frames)
    return len(frames)


def check_face_glyphs(frame, model):
    # The PS prefix and colored background can both render while a glyph
    # itself is blank. Check ink inside each face position, excluding borders
    # and the prefix, in the fixed 1400 x 880 packaged renderer fixture.
    assert model in range(1, 7)
    def mark(x, y):
        cells = frame.crop((x, y, x+18, y+16)).convert('RGB')
        return sum(min(p) >= 130 for p in cells.getdata()) >= 5

    if model in (1,3,6):
        assert mark(472 if model == 1 else 437,825), f'Missing Xbox/NS output glyph, model {model}'
        return
    for i in range(4 if model == 2 else 1):
        assert mark(442+82*i,825), f'Missing PS output glyph {i}, model {model}'
        if model == 2:
            assert mark(341+58*i,789), f'Missing PS physical glyph {i}'


def stick_results(stick):
    # A repeated test must not be counted as coverage of a different controller,
    # zoom, game, or draft state. Check each run's matching analog pass too.
    lines = stick.splitlines()
    runs = [i for i, line in enumerate(lines) if 'highlight_samples=' in line]
    required = [
        f'{view} skin={skin} game={game} draft={draft} clicks=60 rejected=28 highlight_samples=30 PASS'
        for view, draft in (('1400x880 scale=1', 'false'), ('1400x880 scale=1', 'true'),
                            ('1120x720 scale=1.25', 'false'))
        for skin in range(3) for game in ('false', 'true')
    ]
    assert Counter(lines[i] for i in runs) == Counter(required), 'Incomplete stick matrix'
    analog = 'analog_samples=10 angles + travel + L3/R3 + recenter PASS'
    assert lines.count(analog) == len(runs) and all(i+1 < len(lines) and lines[i+1] == analog for i in runs)
    assert 'Studio layout settings PASS' in lines
    assert lines.count('System/camera 19 commands + six activators + four mapping panels + byte-exact undo PASS') == 1, 'Missing mapping UI checks'
    assert 'VDF 8 directional bindings + byte-exact undo PASS' in lines
    assert lines.count('Extended delays + limits + manual recovery + undo + stale selection PASS') == 1, 'Missing extended macro checks'
    assert lines.count('SDL queue + KBM-only + Steam slot + quick PASS') == 1, 'Missing per-route checks'
    assert lines.count('Output replay 6 models x 3 physical skins + short tap + keyboard + mouse PASS') == 1, 'Missing virtual output replay'
    assert 'All 8 bindings active and undo PASS' in lines
    assert lines.count('gyro unavailable -> available -> disconnected: 3 skins PASS') == 3
    return {'output_replays': 18, 'sdl_queue': True, 'kbm_only': True, 'steam_slot_replay': True, 'extended_macro_checks': True, 'system_camera_commands': 19, 'quick_press_types': 6, 'mapping_panels': 4,
            'stick_combinations': len(runs), 'analog_samples': len(runs)*10,
            'stick_pointer_clicks': len(runs)*60+16, 'stick_rejected': len(runs)*28,
            'stick_color_samples': len(runs)*30}


def verify(dist, out, rendered, reference):
    if reference is not None and reference.resolve() == rendered.resolve():
        raise ValueError('Refusing to overwrite UI references')
    artifact = release_checks['check_portable'](dist, require_staging=True)
    release = dist/release_checks['ZIP']
    files = artifact['files']
    results = {'zip_sha256': artifact['sha256'], 'setup_sha256': artifact['setup_sha256'],
               'package_files': len(files), 'reference_states': 0, 'ui_comparison': 'skipped-no-reference'}
    env = os.environ.copy()
    env['SISR_QA_HINTS'] = '1'
    env['PATH'] = os.pathsep.join(str(Path(env['SYSTEMROOT']) / folder) for folder in ['System32',''])
    for k in list(env):
        if k.upper().startswith(('DOTNET_', 'COREHOST_', 'COMPLUS_')):
            env.pop(k)
    fixture=base/'examples'/'controller-test.vdf'
    assert fixture.is_file()
    with tempfile.TemporaryDirectory(prefix='SISR Studio package ') as dirname:
        folder=Path(dirname)
        with zipfile.ZipFile(release) as z:
            release_checks['check_members'](z.namelist())
            for name, entry in files.items():
                assert sha256(z.read(name)).hexdigest() == entry['sha256'], name
            z.extractall(folder)
        exe=folder/'SISR Studio.exe'
        expected_exe = files[exe.name]['sha256']
        assert sha256(exe.read_bytes()).hexdigest() == expected_exe
        # Never run background QA under a live Studio / lease-owner name.
        # The read-only shortcut probe also expects a recognized title.
        exe = exe.rename(folder / 'Steam Input Studio Rust.exe')
        assert sha256(exe.read_bytes()).hexdigest() == expected_exe
        # Read-only discovery must leave existing preferences unchanged.
        legacy = {
            folder/'Data'/'controller-access.json': b'["HID\\\\LEGACY_TEST_ONLY"]',
        }
        (folder/'Data').mkdir(exist_ok=True)
        for path, payload in legacy.items():
            path.write_bytes(payload)
        snapshot_files = []
        for current, name in enumerate(['1797918368045','2026-12-22_14-00-00.046']):
            backup=folder/'Backups'/name
            (backup/'42').mkdir(parents=True)
            # Live layout migration must leave historical snapshot filenames intact.
            layout = backup/'42'/('sample__PS.vdf' if current else 'sample__PS4.vdf')
            copyfile(fixture,layout)
            snapshot_files.append(layout)
            meta={'account':'100','format':1,'source':'SteamInputStudio-Rust','files':1}
            if current: meta.update(created_ms=1797918368046,source='SISR Studio')
            (backup/'meta.json').write_text(json.dumps(meta),encoding='utf-8')
        # Newer deleted and legacy entries must never push the manual entries out.
        for category, flag, count in [('Deleted','deleted',2),('NonStandard','legacy',8)]:
            for index in range(count):
                stamp=1797918368050+index+(10 if flag=='legacy' else 0)
                backup=folder/'Backups'/category/str(stamp)
                (backup/'42').mkdir(parents=True)
                layout=backup/'42'/f'{category}-{index}.vdf'
                copyfile(fixture,layout)
                snapshot_files.append(layout)
                meta={'account':'100','format':1,'source':'SISR Studio','files':1,'created_ms':stamp,flag:True}
                (backup/'meta.json').write_text(json.dumps(meta),encoding='utf-8')
        for opt in [['--probe'],['--smoke',str(fixture),'--check-backup-ui']]:
            si = subprocess.STARTUPINFO()
            si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
            si.wShowWindow = subprocess.SW_HIDE
            ret = subprocess.run([str(exe)]+opt, cwd=folder, env=env, startupinfo=si, capture_output=True, timeout=120 if opt[0]=="--smoke" else 45)
            results[opt[0]]=ret.returncode
            panic=folder/'native-panic.log'
            if panic.exists(): raise RuntimeError(panic.read_text(encoding='utf-8'))
            if ret.returncode: print(ret.stderr[-400:],ret.stdout[-300:],sorted([(x.stat().st_mtime,x.name) for x in folder.rglob("*.png")])[-3:])
            ret.check_returncode()
        hints = folder/'qa-hints.log'
        results['hint_controls'] = release_checks['check_ui_hints'](hints, (
            'applyfile', 'reveal', 'revealbackup', 'openlayoutdir', 'import', 'create',
            'trash', 'confirmdelete', 'field:gyro_speed_deadzone', 'field:position_x'))
        copyfile(hints, out/'qa-hints.log')
        assert sha256(exe.read_bytes()).hexdigest() == expected_exe
        results['isolated_qa_process'] = True
        for path, payload in legacy.items():
            assert path.read_bytes() == payload, path.name
        for layout in snapshot_files:
            assert list(layout.parent.glob('*.vdf')) == [layout], layout.name
            assert layout.read_bytes() == fixture.read_bytes(), layout.name
        probe=(folder/'probe.txt').read_text(encoding='utf-8')
        assert probe.startswith('Ok('), 'SDL probe did not complete'
        backends=('GIH',)
        reported=next((line for line in probe.splitlines() if line.startswith(backends)), None)
        assert reported, 'Missing controller-access backend in probe'
        results['access_backend']=next(mode for mode in backends if reported.startswith(mode))
        results['legacy_access_files_unchanged'] = True
        # --probe records discovery only. An unavailable controller is not a loopback test.
        results['hardware_loopback_tested'] = False
        copyfile(folder/'probe.txt',out/'probe.txt')
        stick=(folder/'stick-check.txt').read_text(encoding='utf-8')
        results.update(stick_results(stick))
        for item in ('game-panel.png', 'game-panel-choice.png', 'game-panel-pending.png',
                     'game-panel-quick.png', 'game-panel-macro.png',
                     'signal-row.png', 'access-minimum.png', 'stick-ready.png', 'stick-analog.png',
                     'minimum-dpi-test.png', 'minimum-dialog-test.png', 'stick-check.txt',
                     'minimum-system-test.png', 'minimum-macro-test.png',
                     'extended-macro-test.png', 'extended-recovery-test.png',
                     'quick-numpad-test.png', 'selected-system-test.png',
                     'quick-mouse-position-test.png', 'quick-mouse-delta-test.png',
                     'quick-mouse-input-test.png', 'minimum-mouse-test.png',
                     'stick-test.png', 'quick-gyro-test.png', 'rumble-test.png',
                     'motion-test.png', 'motion-sampling.png', 'motion-stopped.png', 'motion-minimum.png',
                     'credits-test.png', 'credits-minimum.png',
                     'psmodels-test.png', 'nsmodels-test.png', 'macro-test.png'):
            copyfile(folder/item, out/item)
        results['game_panel_views'] = check_game_panel(folder)
        fresh = folder/'visual-tests'
        # Include both long-delay states in fresh full-frame comparisons while
        # retaining compatibility with reference sets predating the feature.
        for suffix,name in [('macro','macro-extended'),('recovery','macro-recovery')]:
            copyfile(folder/f'extended-{suffix}-test.png', fresh/f'{name}.png')
        images = ui['check_captures'](fresh)
        # Test the rendered surface, not only the input state. Probe the left,
        # right and whole-pad regions in the 1400x880 portable test fixture.
        from PIL import Image
        # Crops exclude legends, axes and the changing control bar. Stopping
        # must freeze the rendered traces. Idle must never invent a signal.
        traces = {(255, 99, 117), (54, 219, 165), (87, 158, 255)}
        with Image.open(out/'motion-test.png') as idle, Image.open(out/'motion-sampling.png') as active, Image.open(out/'motion-stopped.png') as stopped:
            for rect in [(272, 207, 1048, 452), (272, 551, 1048, 794)]:
                frame = active.crop(rect).convert('RGB')
                assert traces <= set(frame.getdata()), 'Missing motion axis'
                assert not traces & set(idle.crop(rect).convert('RGB').getdata()), 'Fabricated idle motion'
                assert stopped.crop(rect).convert('RGB').tobytes() == frame.tobytes(), 'Stop changed the sampled trace'
            assert active.convert('RGB').getpixel((600, 845)) == (14, 20, 27), 'Motion graph overlaps footer'
            assert active.convert('RGB').getpixel((1150, 845)) == (14, 20, 27), 'Report rate overlaps footer'
            assert sum(min(c)>155 for c in active.crop((1100,260,1370,510)).convert('RGB').getdata()) > 3000, 'Missing controller preview'
        results['motion_monitor'] = True
        # One source button per project. Both scales must have the active
        # sidebar marker and all five distinct, visible source buttons.
        for filename, scale in [('credits-test.png', 1.0), ('credits-minimum.png', 1.25)]:
            with Image.open(out/filename) as credits:
                page = credits.convert('RGB')
                assert page.getpixel((round(2*scale), round(407*scale))) == (26, 159, 255)
                source_color = (38, 61, 80)
                # A vertical scan through the padding avoids the translated labels.
                # The two upstream projects share a row. Three more links follow.
                mid = (page.width / scale + 189) / 2
                right = mid + min(1000, page.width / scale - 229) / 2
                for x, expected in [(mid - 28, 1), (right - 22, 4)]:
                    rows = [page.getpixel((round(x*scale), y)) == source_color
                            for y in range(round(115*scale), page.height-round(29*scale))]
                    assert sum(on and not prev for prev, on in zip([False]+rows, rows)) == expected, filename
        results['credits'] = True
        for model in range(1, 7):
            with Image.open(fresh/f'signals-{model}.png') as sent:
                colors = set(sent.crop((300, 818, 1390, 848)).convert('RGB').getdata())
                assert {(74,57,26),(28,69,67),(54,44,87)} <= colors, f'Missing gamepad/keyboard/mouse output for model {model}'
                physical = set(sent.crop((300, 782, 1390, 812)).convert('RGB').getdata())
                assert (33,68,99) in physical and (74,57,26) not in physical, 'Physical / virtual presentation mixed'
                check_face_glyphs(sent,model)
        results['pad_face_glyphs'] = True
        for name in ('kbm','quick','steam'):
            with Image.open(fresh/f'signals-{name}.png') as frame:
                colors=set(frame.crop((300,818,960 if name=='quick' else 1390,848)).convert('RGB').getdata())
                kbm={(28,69,67),(54,44,87)}
                assert (kbm<=colors)==(name!='steam'), f'Wrong keyboard/mouse route: {name}'
                if name=='kbm':
                    assert (74,57,26) not in colors, 'Fabricated USB button on keyboard-only route'
                elif name=='quick':
                    assert (74,57,26) in colors, 'Quick pane hid controller output'
                else:
                    assert not kbm & colors, 'Keyboard/mouse falsely displayed on Steam-only route'
        with Image.open(fresh/'signals-overflow.png') as more, Image.open(fresh/'signals-quick.png') as quick:
            from PIL import ImageChops
            region=(510,500,960,805)
            changed=ImageChops.difference(more.crop(region).convert('RGB'),quick.crop(region).convert('RGB'))
            assert sum(max(p)>10 for p in changed.getdata())>8000, 'Incomplete hidden-controls hover'
            results['signal_overflow_hover']=True
        for state in ('contact', 'click', 'dual'):
            with Image.open(folder/'visual-tests'/f'touch-{state}.png') as frame:
                # The shifted stick occupies a row beneath the pad in this fixture.
                # Check each surface independently, away from borders and touch dots.
                expected = (18,167,251) if state == 'click' else (34,87,117)
                for part, box, color in (
                    ('left', (520,312,570,346), expected),
                    ('right', (585,312,635,346), expected if state == 'dual' else (12,19,28)),
                    ('whole', (520,357,634,374), expected),
                    ('preview', (993,240,1102,291), expected),
                ):
                    patch = frame.crop(box).convert('RGB')
                    filled = sum(pixel == color for pixel in patch.getdata())
                    assert filled >= patch.width * patch.height * 0.8, (state, part, filled)
        results['touch_feedback'] = ['contact', 'click', 'dual']
        # Never compare stale output files left by an earlier run.
        if reference is not None:
            results.update(ui['compare'](reference, fresh, out/'UI.csv'))
        rendered.mkdir(exist_ok=True, parents=True)
        for p in images.values():
            copyfile(p, rendered/p.name)
        results['rendered_states'] = len(images)
        results['system_path_only'] = True
        results['exported_fixture_copies'] = len(list((folder/'Exports').glob('*.vdf')))
        assert results['exported_fixture_copies'] == 1
    return results


def main():
    if not __debug__:
        raise RuntimeError('Run without -O')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('dist', nargs='?', type=Path, default=base/'dist')
    parser.add_argument('output', nargs='?', type=Path)
    parser.add_argument('--reference', type=Path, help='Require an explicit directory of reference PNGs')
    parser.add_argument('--review-differences', action='store_true',
                        help='Write pixel differences for manual review instead of failing on them')
    args = parser.parse_args()
    reference = args.reference
    if reference is None and (base/'verification'/'reference').is_dir():
        reference = base/'verification'/'reference'
    if reference is not None and not reference.is_dir():
        parser.error(f'No reference folder at {reference}')
    if args.review_differences and reference is None:
        parser.error('--review-differences requires references')
    out = (args.output or base/'verification'/'rust').resolve()
    rendered = out/'rendered' if args.output else base/'verification'/'rendered'
    out.mkdir(parents=True, exist_ok=True)
    report = out/'portable-check.json'
    report.write_text('{"status":"running"}', encoding='utf-8')
    try:
        results = verify(args.dist.resolve(), out, rendered, reference)
    except Exception as error:
        report.write_text(json.dumps({'status':'failed', 'error':str(error)}), encoding='utf-8')
        raise
    changed = bool(results.get('changed_states'))
    results['status'] = ('review' if args.review_differences else 'failed') if changed else 'passed'
    report.write_text(json.dumps(results, indent=2), encoding='utf-8')
    print(results)
    if changed and not args.review_differences:
        raise SystemExit(f'UI changed. Review {out/"UI.csv"}')


if __name__ == '__main__':
    main()
