"""Check the localized packaged frontend with a disposable profile and language packs."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CHECKS = runpy.run_path(str(HERE / 'verify-release.py'))


def validate(folder, output):
    exe = (folder / 'SISR Studio.exe').rename(folder / 'Steam Input Studio Rust.exe')
    packs = folder / 'Languages'
    packs.mkdir()
    example = {'schema': 1, 'id': 'qa-QA', 'name': 'My custom pack',
               'fallback': 'en-US', 'strings': {'应用设置': 'Test settings'}}
    (packs / 'tester.json').write_text(json.dumps(example, ensure_ascii=False), encoding='utf-8-sig')
    (packs / 'invalid.json').write_text('{"schema":1,"id":"bad"}', encoding='utf-8')
    (packs / 'broken.json').write_bytes(b'garbage')
    (packs / 'duplicate.json').write_text(json.dumps(dict(example, id='en-us')), encoding='utf-8')
    wrong = dict(example, id='qa-BAD', strings={'已识别 {0} 个布局文件': 'Missing placeholder'})
    (packs / 'unsafe.json').write_text(json.dumps(wrong), encoding='utf-8')
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(('SISR_QA_', 'DOTNET_', 'COREHOST_', 'COMPLUS_'))}
    env['PATH'] = os.pathsep.join(str(Path(env['SYSTEMROOT']) / x) for x in ['System32', ''])
    env.update(SISR_QA_LANGUAGE='en-US', SISR_QA_LANGUAGE_TEST='1', SISR_QA_STRINGS='1',
               SISR_QA_READ_USBIP='0')
    start = subprocess.STARTUPINFO()
    start.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    start.wShowWindow = subprocess.SW_HIDE
    original = (ROOT / 'examples/controller-test.vdf').read_bytes()
    fixture = folder / 'controller-test.vdf'
    fixture.write_bytes(original)
    p = subprocess.run([exe, '--smoke', fixture], env=env, cwd=folder, startupinfo=start,
                       creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True, timeout=240)
    if (folder / 'native-panic.log').exists():
        raise RuntimeError((folder / 'native-panic.log').read_text(encoding='utf-8')[-1200:])
    p.check_returncode()
    assert fixture.read_bytes() == original
    assert not (folder / 'Data/settings.json').exists()
    template = (packs / 'en-US.example.json').read_bytes()
    assert template == (ROOT / 'src/i18n/en-US.json').read_bytes()
    captions = json.loads((folder / 'qa-ui-strings.json').read_bytes())
    translations = dict(row.split('\t', 1) for row in captions)
    assert translations['应用设置'] == 'Settings'
    assert translations['游戏内浮窗'] == 'In-game panel'
    assert translations['返回游戏'] == 'Back to game'
    assert translations['保留全局输出并编辑'] == 'Edit with global output'
    assert translations['停止全局输出，改用游戏模式'] == 'Stop output and use game mode'
    assert translations['保存宏到布局'] == 'Save macro to layout'
    assert translations['鸣谢'] == 'Credits'
    assert translations['查看源码 ↗'] == 'Source ↗'
    assert translations['打开许可文件夹'] == 'Open licenses'
    assert translations['解锁 Steam 轮询率（实验性）'] == 'Unlock Steam polling rate (experimental)'
    assert translations['语言包目录'] == 'Language folder'
    assert translations['手柄'] == 'Gamepad'
    assert translations['移动至指定位置 (X, Y)'] == 'Move to (X, Y)'
    # This fixture includes a custom action set called 背包.
    assert '背包' in translations['切换到「背包」']
    misses = [k for k, v in translations.items() if re.search('[一-龥]', v.replace('背包', ''))]
    assert not misses, misses[:20]
    metrics = json.loads((folder / 'qa-ui-metrics.json').read_bytes())
    screens = {row[0] for row in metrics}
    assert len(screens) >= 80 and len(translations) >= 600
    for panel in ('game-panel', 'game-panel-choice', 'game-panel-pending',
                  'game-panel-quick', 'game-panel-macro'):
        assert f'{panel}.png' in screens, panel
        shutil.copyfile(folder / f'{panel}.png', output / f'{panel}.png')
    for name in ('custom-games-list', 'settings-zh', 'settings-en', 'settings-custom', 'settings-menu-custom', 'settings-minimum',
                 'quick-mouse-position-test', 'quick-mouse-delta-test', 'quick-mouse-input-test',
                 'motion-test', 'motion-sampling', 'motion-stopped', 'motion-minimum',
                 'credits-test', 'credits-minimum',
                 'minimum-macro-test', 'access-minimum', 'visual-tests/gyro-mouse'):
        shutil.copyfile(folder / f'{name}.png', output / f'{Path(name).name}.png')
    images = [(output / f'settings-{language}.png').read_bytes() for language in ['zh', 'en', 'custom']]
    assert len({sha256(image).digest() for image in images}) == 3
    return dict(english_screens=len(screens), audited_tiles=len(metrics),
                tested_translations=len(translations), untranslated_fixture_labels=misses,
                pack_keys=len(json.loads(template)['strings']), template_sha256=sha256(template).hexdigest(),
                fixture_preserved=True, language_switches=['zh-CN', 'en-US', 'qa-QA', 'en-US'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('release', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    release = args.release.resolve()
    artifact = CHECKS['check_portable'](release)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix='SISR Language QA ') as temp:
        folder = Path(temp)
        with zipfile.ZipFile(release / artifact['zip']) as archive:
            CHECKS['check_members'](archive.namelist())
            for name, entry in artifact['files'].items():
                assert sha256(archive.read(name)).hexdigest() == entry['sha256']
            archive.extractall(folder)
        result = validate(folder, output)
    result.update(status='passed', zip_sha256=artifact['sha256'])
    (output / 'localization.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(result)


if __name__ == '__main__':
    main()
