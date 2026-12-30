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
    from PIL import Image, ImageChops
    with Image.open(out / 'layout-light.png') as frame:
        # Discover the swatches by color. Their widths depend on language.
        # A transparent label can still pass action and hit-testing checks.
        rgb_frame = frame.convert('RGB')
        for i, rgb in enumerate([(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255)]):
            diff = ImageChops.difference(rgb_frame, Image.new('RGB', frame.size, rgb))
            mask = diff.convert('L').point(lambda p: 255 if p < 3 else 0)
            if i == 3:
                # Other white elements are outside the last button. Only
                # inspect its row, immediately to the right of the blue tile.
                x = right + round(4 * scale)
                mask = mask.crop((x, top, min(x + round(130 * scale), frame.width), bottom))
            rect = mask.getbbox()
            assert rect, ('missing light preset', rgb)
            left, y, right, end = rect
            if i == 3:
                left, y, right, end = left+x, y+top, right+x, end+top
            top, bottom = y, end
            assert right-left >= 42*scale and bottom-top >= 26*scale, (rgb, rect)
            pad = round(4 * scale)
            label = rgb_frame.crop((left+pad, top+pad, right-pad, bottom-pad))
            ink = sum(min(c) > 150 if i == 2 else max(c) < 100 for c in label.getdata())
            assert ink > 5 * scale, ('invisible light preset text', rgb, ink)
    colors = {'steam': (30, 148, 232), 'mist': (21, 137, 187), 'eclipse': (255, 160, 63)}
    for theme, rgb in colors.items():
        names = [theme+'-'+str(w)+kind for w in [1120,1400,1920] for kind in ('','-quick')]
        names.append(theme+'-panel')
        if theme == 'eclipse':
            names.append('reopened')
        for name in names:
            with Image.open(out / f'{name}.png') as frame:
                # Sample 7 px into the left edge of the 126 px Apply button.
                actual = frame.getpixel((frame.width-round((12+126-7)*scale),round(71*scale)))[:3]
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
        zip_name, _ = checks['release_names'](package)
        with zipfile.ZipFile(package / zip_name) as z:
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
                   SISR_QA_READ_USBIP='0', SISR_QA_HINTS='1', SISR_QA_SCALE=str(scale), RUST_BACKTRACE='1')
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
            if (folder/'qa-hints.log').exists():
                shutil.copy2(folder/'qa-hints.log', out/'qa-hints.log')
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
            assert settings['ExtendedSequences'] is True
            unexpected = set(settings).intersection(
                ('GameMode', 'GamePanelBindings', 'LiveSync', 'ShieldMode', 'GihShieldEnabled'))
            assert not unexpected, f'UI test unexpectedly touched device settings {unexpected}'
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
                     'reopened','settings-hint','layout-hint','theme-focus','local-copy','steam-details','eclipse-panel','mist-help0',
                     'motion-idle','rumble','access','double-input','associations','steam-macro','conflict','long-filename','last-issue'):
            assert (out / (name+'.png')).is_file(), name
        for name in ('home', 'pair', 'areas', 'activate', 'alternate', 'shift-buttons', 'shift-key', 'shift-pull', 'shift-all', 'shift-min', 'shift-mist', 'shift-rebind', 'shift-mode', 'shift-setup-min',
                     'inline-region', 'inline-scroll', 'inline-pad', 'inline-trigger', 'inline-gyro', 'inline-ms', 'inline-min',
                     'shift-off', 'shift-mist-off', 'shift-mist-keys', 'shift-mist-modes', 'shift-keys-min', 'global', 'activator', 'trigger', 'travel', 'picker', 'gyro',
                     'stick', 'virtual-menu', 'links', 'shift', 'touch-menu', 'hotbar', 'icons', 'extra', 'light',
                     'camera-reset', 'camera-spin', 'camera-face', 'mouse-return'):
            assert (out / f'layout-{name}.png').is_file(), name
        for theme in ('steam', 'mist', 'eclipse'):
            assert (out / f'{theme}-layout.png').is_file(), theme
        assert digest(out/'ds4-to-xbox-touch.png') != digest(out/'ds4-to-xbox-touch-bound.png')
        check_appearance(out, float(scale))
        touch = folder / 'touch-output'
        pair = {k: digest(touch / k) for k in ('gamepad.vdf', '_studio_physical.vdf')}
        assert len(set(pair.values())) == 2
        hint_count = checks['check_ui_hints'](out/'qa-hints.log', (
            'field:position_x', 'field:teleport_start', 'field:ms_curve', 'field:adaptive_threshold'))
        result = dict(status='passed', sha256=digest(exe), captures=len(list(out.glob('*.png'))),
                      hint_controls=hint_count,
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
