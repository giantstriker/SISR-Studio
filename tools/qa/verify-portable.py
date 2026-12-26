"""Runtime smoke test of the extracted ZIP, with the Windows system path only."""
from pathlib import Path
import subprocess
import json
import os
from hashlib import sha256
import tempfile
import zipfile
from shutil import copyfile
import sys

scripts = Path(__file__).resolve().parent
base = scripts.parents[1]
if not __debug__: raise RuntimeError("Run without -O")
# Optional positional paths let QA verify an isolated build without changing dist/.
dist = Path(sys.argv[1]).resolve() if len(sys.argv)>1 else base/'dist'
out = Path(sys.argv[2]).resolve() if len(sys.argv)>2 else base/'verification'/'rust'
out.mkdir(parents=True,exist_ok=True)
rendered = out/'rendered' if len(sys.argv)>2 else base/'verification'/'rendered'
release = dist/'SISR-Studio-Portable-win-x64.zip'
portable = dist/'SISR-Studio-Portable'
assert portable.is_dir()
files = {p.relative_to(portable).as_posix(): sha256(p.read_bytes()).hexdigest()
         for p in portable.rglob('*') if p.is_file()}
assert {'SISR Studio.exe','GIH.Mapped.exe','GIH.Switch.exe','Uninstall.exe',
        'Engine/sisrcore.dll','Engine/SDL3.dll','Engine/StudioPads.dll'} <= files.keys()
payload = release.read_bytes()
setup = (dist/'SISR-Studio-Setup-win-x64.exe').read_bytes()
assert setup[-16:-8] == b'SISRPAYL' and setup[int.from_bytes(setup[-8:],"little"):-16] == payload
digest = sha256(payload).hexdigest()
del setup, payload
env = os.environ.copy()
env['PATH'] = os.pathsep.join(str(Path(env['SYSTEMROOT']) / folder) for folder in ['System32',''])
for k in list(env):
    if k.upper().startswith(('DOTNET_', 'COREHOST_', 'COMPLUS_')):
        env.pop(k)
fixture=base/'examples'/'controller-test.vdf'
assert fixture.is_file()
results={}
with tempfile.TemporaryDirectory(prefix='SISR Studio package ') as dirname:
    folder=Path(dirname)
    with zipfile.ZipFile(release) as z:
        names = [item.filename for item in z.infolist() if not item.is_dir()]
        assert len(names)==len(set(n.casefold() for n in names)) and set(names)==set(files)
        assert {n for n in names if n.casefold().startswith('drivers/')} == {
            'Drivers/USBip-0.9.8.1-x64.exe','Drivers/HidHide-1.5.230-x64.exe'}
        for n in names:
            assert sha256(z.read(n)).hexdigest()==files[n], n
        assert z.read('Licenses/USBip.txt') == (base/'tools/installer/USBip.txt').read_bytes()
        assert not any(n.lower().endswith(('.sys', '.inf', '.cat')) for n in z.namelist())
        for f in z.namelist():
            assert (folder/f).resolve().is_relative_to(folder.resolve())
        z.extractall(folder)
    exe=folder/'SISR Studio.exe'
    assert sha256(exe.read_bytes()).hexdigest()==files[exe.name]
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
    for path, payload in legacy.items():
        assert path.read_bytes() == payload, path.name
    for layout in snapshot_files:
        assert list(layout.parent.glob('*.vdf')) == [layout], layout.name
        assert layout.read_bytes() == fixture.read_bytes(), layout.name
    probe=(folder/'probe.txt').read_text(encoding='utf-8')
    backends=('GIH',)
    reported=next((line for line in probe.splitlines() if line.startswith(backends)), None)
    assert reported, 'Missing controller-access backend in probe'
    results['access_backend']=next(mode for mode in backends if reported.startswith(mode))
    results['legacy_access_files_unchanged'] = True
    copyfile(folder/'probe.txt',out/'probe.txt')
    stick=(folder/'stick-check.txt').read_text(encoding='utf-8')
    runs=[line for line in stick.splitlines() if 'highlight_samples=' in line]
    assert len(runs)==18 and all(line.endswith('clicks=60 rejected=28 highlight_samples=30 PASS') for line in runs)
    assert sum('scale=1.25' in line for line in runs)==6
    assert sum('draft=true' in line for line in runs)==6
    assert 'Steam native layout entry PASS' in stick
    assert 'VDF 8 directional bindings + byte-exact undo PASS' in stick and 'All 8 bindings active and undo PASS' in stick
    assert stick.count('analog_samples=10')==18
    results['analog_samples']=180
    results['stick_pointer_clicks']=len(runs)*60+16
    results['stick_rejected']=len(runs)*28
    assert stick.count("gyro unavailable -> available -> disconnected: 3 skins PASS")==3
    results['stick_color_samples']=len(runs)*30
    for item in ['signal-row.png','access-minimum.png','stick-ready.png','stick-analog.png','minimum-dpi-test.png','minimum-dialog-test.png','stick-check.txt','stick-test.png','quick-gyro-test.png']:
        copyfile(folder/item,out/item)
    images=list((folder/'visual-tests').glob('*.png'))
    references={p.name
                for p in (base/'verification'/'reference').glob('*.png') if not p.stem.startswith('editor-')}
    assert {'running-games','gamepad-access','backup-live-menu','backup-snapshot-menu','backup-sections','backup-panes','switch-error'} <= {img.stem for img in images}
    assert {'set-row-menu','layout-delete-menu','backup-delete-confirm','quick-stick-behaviors','quick-touch-behaviors','quick-touch-radial'} <= {img.stem for img in images}
    assert {'touch-contact','touch-click','touch-dual','gyro-picker'} <= {img.stem for img in images}
    # Test the rendered surface, not only the input state. Probe the left,
    # right and whole-pad regions in the 1400x880 portable test fixture.
    from PIL import Image
    for state in ('contact', 'click', 'dual'):
        with Image.open(folder/'visual-tests'/f'touch-{state}.png') as frame:
            def rgb(x,y):
                return frame.getpixel((x,y))[:3]
            expected = (18,167,251) if state == 'click' else (34,87,117)
            assert rgb(524,380) == rgb(526,405) == rgb(1000,220) == expected, state
            assert (rgb(620,380) == expected) == (state == 'dual'), state
    assert not any(img.stem.startswith("editor-") for img in images)
    assert len(images) >= 56
    if references: assert references.issubset({p.name for p in images}) and len(references)==46
    rendered.mkdir(exist_ok=True)
    for p in images: copyfile(p,rendered/p.name)
    results['zip_sha256']=digest
    results['reference_states']=len(references)
    results['system_path_only']=True
    results['exported_fixture_copies']=len(list((folder/'Exports').glob('*.vdf')))
    assert results['exported_fixture_copies']==1
results['rendered_states']=len(images)
if references and len(sys.argv)<=2: subprocess.run([sys.executable,str(scripts/'compare-ui.py')],cwd=base,check=True)
(out/'portable-check.json').write_text(json.dumps(results,indent=2),encoding='utf-8')
print(results)
