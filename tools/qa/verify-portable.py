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
out = base / 'verification' / 'rust'
report = json.loads((out/'artifacts.json').read_text(encoding='utf-8'))
release = base / 'releases' / 'packages' / report['zip']
if not __debug__: raise RuntimeError("Run without -O")
assert sha256(release.read_bytes()).hexdigest()==report['sha256']
env = os.environ.copy()
env['PATH'] = os.pathsep.join(str(Path(env['SYSTEMROOT']) / folder) for folder in ['System32',''])
for k in list(env):
    if k.upper().startswith(('DOTNET_', 'COREHOST_', 'COMPLUS_')):
        env.pop(k)
fixture=base/'examples'/'controller-test.vdf'
assert fixture.is_file()
results={}
with tempfile.TemporaryDirectory(prefix='Steam Input Studio Rust package ') as dirname:
    folder=Path(dirname)
    with zipfile.ZipFile(release) as z:
        assert set(z.namelist()) == set(report['files'])
        for f in z.namelist():
            assert (folder/f).resolve().is_relative_to(folder.resolve())
        z.extractall(folder)
    exe=folder/'SteamInputStudio.exe'
    assert sha256(exe.read_bytes()).hexdigest()==report['files'][exe.name]['sha256']
    for opt in [['--probe'],['--smoke',str(fixture)]]:
        si = subprocess.STARTUPINFO()
        si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = subprocess.SW_HIDE
        ret = subprocess.run([str(exe)]+opt, cwd=folder, env=env, startupinfo=si, capture_output=True, timeout=45)
        results[opt[0]]=ret.returncode
        panic=folder/'native-panic.log'
        if panic.exists(): raise RuntimeError(panic.read_text(encoding='utf-8'))
        ret.check_returncode()
    copyfile(folder/'probe.txt',out/'probe.txt')
    stick=(folder/'stick-check.txt').read_text(encoding='utf-8')
    runs=[line for line in stick.splitlines() if 'highlight_samples=' in line]
    assert len(runs)==18 and all(line.endswith('clicks=20 highlight_samples=30 PASS') for line in runs)
    assert sum('scale=1.25' in line for line in runs)==6
    assert sum('draft=true' in line for line in runs)==6
    assert 'Advanced editor direction clicks=8 PASS' in stick
    assert 'VDF 8 directional bindings + byte-exact undo PASS' in stick and 'All 8 bindings active and undo PASS' in stick
    results['stick_pointer_clicks']=len(runs)*20+8
    results['stick_color_samples']=len(runs)*30
    for item in ['minimum-dpi-test.png','minimum-dialog-test.png','stick-check.txt','stick-test.png','quick-gyro-test.png']:
        copyfile(folder/item,out/item)
    images=list((folder/'visual-tests').glob('*.png'))
    references={p.name for p in (base/'verification'/'reference').glob('*.png')}
    assert len(images) >= 54
    if references: assert references.issubset({p.name for p in images}) and len(references)==54
    (base/'verification'/'rendered').mkdir(exist_ok=True)
    for p in images: copyfile(p,base/'verification'/'rendered'/p.name)
    results['zip_sha256']=report['sha256']
    results['reference_states']=len(references)
    results['system_path_only']=True
    results['exported_fixture_copies']=len(list((folder/'Exports').glob('*.vdf')))
    assert results['exported_fixture_copies']==1
results['rendered_states']=len(images)
if references: subprocess.run([sys.executable,str(scripts/'compare-ui.py')],cwd=base,check=True)
(out/'portable-check.json').write_text(json.dumps(results,indent=2),encoding='utf-8')
print(results)
