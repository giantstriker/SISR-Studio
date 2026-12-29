"""Exercise the editor in an isolated, hidden copy. Never launch the installer."""
import argparse
import hashlib
import json
import os
import re
import struct
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_appearance(out, scale):
    """Read actual rendered pixels. Also check the panel and the restarted app."""
    from PIL import Image
    colors = {'steam': (30, 148, 232), 'mist': (21, 137, 187), 'eclipse': (255, 160, 63)}
    for theme, rgb in colors.items():
        names = [theme+'-'+str(w)+kind for w in [1120,1400,1920] for kind in ('','-quick')]
        names.append(theme+'-panel')
        if theme == 'eclipse':
            names.append('reopened')
        for name in names:
            with Image.open(out / f'{name}.png') as frame:
                # Inner padding of the primary action, clear of text and corners.
                actual = frame.getpixel((frame.width-round(169*scale),round(71*scale)))[:3]
                assert max(abs(a-b) for a,b in zip(rgb,actual)) <= 6, (name,actual,rgb)
    with Image.open(out/'long-filename.png') as frame:
        # The focus hint must span the second toolbar row instead of being
        # clipped to the narrow filename field. Allow fractional DPI rounding.
        edges = [sum(frame.getpixel((x,y))[:3] == (102,192,244)
                     for x in range(round(235*scale), round(620*scale)))
                 for y in range(round(97*scale)-2,round(97*scale)+3)]
        assert max(edges) > 300*scale, edges


def verify(package, out, lang, scale, binary=None):
    # The Rust probe refuses to persist preferences outside this reserved directory.
    fixture = ROOT / 'examples/controller-test.vdf'
    out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix='sisr-ux-qa-') as tmp:
        folder = Path(tmp)
        checks = runpy.run_path(str(ROOT / 'tools/qa/verify-release.py'))
        with zipfile.ZipFile(package / checks['ZIP']) as z:
            checks['check_members'](z.namelist())
            z.extractall(folder)
        app = folder / checks['APP']
        if binary:
            shutil.copyfile(binary, app)
        exe = app.rename(folder / 'Steam Input Studio Rust.exe')
        sample = folder / 'controller-test.vdf'
        shutil.copyfile(fixture, sample)
        if lang == 'qa-QA':
            packs = folder / 'Languages'
            packs.mkdir(exist_ok=True)
            record = {'schema': 1, 'id': 'qa-QA', 'name': 'QA extended translations',
                      'fallback': 'en-US', 'strings': {
                          '主题': 'Appearance and application theme',
                          '重新载入布局': 'Reload the original layout from its saved file',
                          '应用到 Steam': 'Save the selected layout and request Steam to apply it'}}
            (packs / 'qa.json').write_text(json.dumps(record), encoding='utf-8')
        env = {k: v for k, v in os.environ.items() if
               not k.upper().startswith(('SISR_', 'STEAM', 'DOTNET_', 'COREHOST_', 'COMPLUS_'))}
        env['PATH'] = os.pathsep.join(str(Path(env['SYSTEMROOT']) / x) for x in ['System32', ''])
        env.update(SISR_QA_UX=tmp, SISR_QA_LANGUAGE=lang, SISR_QA_STRINGS='1',
                   SISR_QA_READ_USBIP='0', SISR_QA_SCALE=str(scale), RUST_BACKTRACE='1')
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        for run in ('first', 'reopen'):
            if run == 'reopen':
                env.update(SISR_QA_REOPEN='1')
            p = subprocess.run([exe, '--smoke', sample], env=env, cwd=folder, startupinfo=startup,
                               creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True, timeout=660)
            for path in folder.glob('*.png'):
                if not (out / path.name).exists():
                    shutil.copy2(path, out / path.name)
            if (folder/'native-panic.log').exists():
                shutil.copy2(folder/'native-panic.log',out/'native-panic.log')
            for path in folder.glob('qa-ui-*.json'):
                if not (out / path.name).exists():
                    shutil.copy2(path, out / path.name)
            (out / (run+'.log')).write_bytes(p.stdout + p.stderr)
            assert p.returncode == 0, (p.returncode, (p.stdout+p.stderr).decode('utf-8','replace')[:2500])
            assert digest(sample) == digest(fixture)
            settings = json.loads((folder / 'Data/settings.json').read_bytes())
            assert settings['UiTheme'] == 'eclipse'
            assert settings['UiHelpSeen'] is True
            assert not any(k in settings for k in ('GameMode','GamePanelBindings','LiveSync'))
        if lang == 'en-US':
            seen = dict(t.split('\t', 1) for t in json.loads((out/'qa-ui-strings.json').read_bytes()))
            missing = [s for s, t in seen.items() if re.search('[一-龥]', t.replace('背包', ''))]
            assert not missing, missing[:20]
        for width, height in ((1120, 720), (1400, 880), (1920, 1080)):
            for kind in ('', '-quick'):
                images = [out / f'{key}-{width}{kind}.png' for key in ('steam','mist','eclipse')]
                for path in images:
                    with path.open('rb') as image:
                        dims = struct.unpack('>II', image.read(24)[16:24])
                    expected = (round(width * float(scale)), round(height * float(scale)))
                    assert dims == expected, (path, dims, expected)
                assert len(set(map(digest, images))) == 3, f'Themes identical at {width} {kind}'
        for name in ('ds4-to-xbox','ds4-to-xbox-touch','ds4-to-xbox-touch-bound','ds4-to-xbox-quick','switch-to-ps','xbox-to-switch',
                     'edge-to-xbox','switch2-to-xbox',
                     'reopened','theme-focus','local-copy','steam-details','eclipse-panel','mist-help0',
                     'motion-idle','rumble','access','double-input','associations','steam-macro','conflict','long-filename','last-issue'):
            assert (out / (name+'.png')).is_file(), name
        assert digest(out/'ds4-to-xbox-touch.png') != digest(out/'ds4-to-xbox-touch-bound.png')
        check_appearance(out, float(scale))
        touch = folder / 'touch-output'
        pair = {k: digest(touch / k) for k in ('gamepad.vdf', '_studio_physical.vdf')}
        assert len(set(pair.values())) == 2
        result = dict(status='passed', sha256=digest(exe), captures=len(list(out.glob('*.png'))),
                      touch_binding=pair,
                      language=lang, scale=scale, original_preserved=True, restart=True)
        (out/'ux-check.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
        print(result, flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('dist', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--language', default='zh-CN')
    p.add_argument('--scale', default='1')
    p.add_argument('--binary', type=Path, help='Optional local development binary to exercise in the copy')
    args = p.parse_args()
    verify(args.dist, args.output, args.language, args.scale, args.binary)
